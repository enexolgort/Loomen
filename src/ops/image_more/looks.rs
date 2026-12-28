//! Image operators: new pictures and new ways to change them.
use super::*;

// ----- letters -----
#[derive(Default)] struct Letters { key: (String, String, u32), atlas: Option<Arc<Tex>>, ramp: Option<Arc<Tex>>, cell: (u32, u32), count: usize }
const COLS: u32 = 16;
/// Draws every letter once into a sheet, and works out which letter stands for which brightness from the ink it uses.
fn letter_sheet(cx: &mut Cx, key: &(String, String, u32)) -> Result<Letters, String> {
    use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
    let mut set: Vec<char> = vec![]; for c in key.0.chars() { if !c.is_control() && !set.contains(&c) && set.len() < 96 { set.push(c); } }
    if set.is_empty() { return Err("Letters: write at least one letter".into()); }
    let font = if key.1.is_empty() { FontArc::try_from_slice(epaint_default_fonts::HACK_REGULAR).unwrap() } else { let f = cx.e.file(&key.1); FontArc::try_from_vec(std::fs::read(&f).map_err(|e| format!("{}: {e}", key.1))?).map_err(|e| format!("{}: {e}", key.1))? };
    let ch = key.2; let sf = font.as_scaled(PxScale::from(ch as f32));
    let cw = (set.iter().map(|c| sf.h_advance(sf.glyph_id(*c))).fold(1.0, f32::max).round() as u32).clamp(1, ch * 2);
    let (w, h) = (cw * COLS, ch * (set.len() as u32).div_ceil(COLS)); let mut px = vec![0u8; (w * h * 4) as usize]; let mut ink = vec![0f32; set.len()];
    for (k, c) in set.iter().enumerate() {
        let g = sf.glyph_id(*c); let x = (cw as f32 - sf.h_advance(g)) * 0.5; let (ox, oy) = (k as u32 % COLS * cw, k as u32 / COLS * ch);
        let Some(o) = sf.outline_glyph(g.with_scale_and_position(sf.scale(), ab_glyph::point(x, sf.ascent()))) else { continue }; let b = o.px_bounds();
        o.draw(|gx, gy, v| { let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32); if x < 0 || y < 0 || x >= cw as i32 || y >= ch as i32 { return; } let v = v.clamp(0.0, 1.0); ink[k] += v; let i = ((oy + y as u32) * w + ox + x as u32) as usize * 4; px[i..i + 4].fill((v * 255.0 + 0.5) as u8); });
    }
    let (lo, hi) = ink.iter().fold((f32::MAX, 0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
    let ramp: Vec<[f32; 4]> = (0..256).map(|i| { let want = lo + (hi - lo) * i as f32 / 255.0; let k = (0..ink.len()).min_by(|a, b| (ink[*a] - want).abs().total_cmp(&(ink[*b] - want).abs())).unwrap(); [k as f32, 0.0, 0.0, 1.0] }).collect();
    let t = cx.e.gpu.texture(w, h, TextureFormat::Rgba8Unorm); cx.e.gpu.upload(&t, &px);
    Ok(Letters { key: key.clone(), atlas: Some(Arc::new(t)), ramp: Some(Arc::new(cx.e.gpu.upload_f32(256, 1, &ramp))), cell: (cw, ch), count: set.len() })
}
fn ascii_image(cx: &mut Cx) -> Res {
    let t = input(cx)?; let d = target_size(cx); let key = (cx.s("letters").to_string(), cx.s("font").to_string(), cx.i("size").clamp(4, 200) as u32);
    let mut st: Box<Letters> = cx.take();
    if st.count == 0 || st.key != key { match letter_sheet(cx, &key) { Ok(s) => *st = s, Err(e) => { cx.put(st); return Err(e); } } }
    let r = pass(cx, "fn px_(uv: vec2f) -> vec4f { let q = vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res); let cell = vec2i(i32(p.cw_), i32(p.ch_)); let k = q / cell; var c = vec4f(0.0);
  for (var i = 0; i < 16; i++) { let o = (vec2f(f32(i % 4), f32(i / 4)) + 0.5) / 4.0; let s = (vec2f(k) + o) * vec2f(cell) / u.res; c += t0(vec2f(s.x, 1.0 - s.y)); } c = clamp(c / 16.0, vec4f(0.0), vec4f(1.0));
  var v = clamp((pow(luma(c.rgb), 0.75) - 0.5) * p.contrast + 0.5 + p.bright, 0.0, 1.0); if (p.darkink > 0.5) { v = 1.0 - v; }
  let n = i32(textureLoad(in2, vec2i(i32(v * 255.0 + 0.5), 0), 0).r + 0.5); let g = textureLoad(in1, vec2i(n % 16, n / 16) * cell + q % cell, 0).r;
  // The letters already darken by leaving paper bare, so their own colour is lifted.
  var ink = pre(ink_()); if (p.colors < 0.5) { let m = max(max(c.r, c.g), max(c.b, 1e-4)); ink = vec4f(c.rgb * mix(1.0, 1.0 / m, p.lift * smoothstep(0.0, 0.08, m)), 1.0) * smoothstep(0.0, 0.02, c.a); }
  return ink * g + pre(paper_()) * (1.0 - g * ink.a); }", &[("cw_", st.cell.0 as f32), ("ch_", st.cell.1 as f32)], [Some(&t), st.atlas.as_deref(), st.ramp.as_deref(), None, None], d, (0, 1), true);
    cx.put(st); r.map(Out::Image)
}

// ----- height lines -----
fn contour_lines(cx: &mut Cx) -> Res {
    let t = input(cx)?; let d = target_size(cx); let f = (d.0, d.1, TextureFormat::Rgba32Float);
    // Brightness is smoothed in full precision first: the lines follow its slope, and coarse steps would make them ragged.
    let soft = "fn px_(uv: vec2f) -> vec4f { let r = clamp(p.soften, 0.0, 60.0); let dir = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), p.axis_ < 0.5) * px() * r / 6.0; var s = 0.0; var w = 0.0; for (var i = -12; i <= 12; i++) { let g = exp(-f32(i * i) / 60.0); let c = t0(uv + dir * f32(i)); var v = c.r; if (p.axis_ < 0.5) { v = clamp(luma(c.rgb), -100.0, 100.0); } s += v * g; w += g; } return vec4f(vec3f(s / w), 1.0); }";
    let a = pass(cx, soft, &[("axis_", 0.0)], [Some(&t), None, None, None, None], f, (0, 1), false)?; let h = pass(cx, soft, &[("axis_", 1.0)], [Some(&a), None, None, None, None], f, (0, 1), false)?;
    pass(cx, "fn at(q: vec2f) -> f32 { return t0(q).r * p.count - p.shift; }
fn px_(uv: vec2f) -> vec4f { let d = px(); let v = at(uv); let g = length(vec2f(at(uv + vec2f(d.x, 0.0)) - at(uv - vec2f(d.x, 0.0)), at(uv + vec2f(0.0, d.y)) - at(uv - vec2f(0.0, d.y)))) * 0.5;
  let n = floor(v + 0.5); let e = max(i32(p.every), 1); let main_ = e > 1 && ((i32(n) + i32(round(p.shift))) % e + e) % e == 0; let w = p.width * select(1.0, p.bold, main_);
  // On flat ground there is no line to draw; where lines crowd closer than two pixels they fade into an even tone.
  var k = clamp(w * 0.5 + 0.5 - abs(v - n) / max(g, 1e-6), 0.0, 1.0) * smoothstep(2e-5, 2e-4, g) * min(w, 1.0); k = mix(k, clamp(w * g, 0.0, 1.0), smoothstep(0.35, 0.6, g));
  let src = t1(uv); let s = clamp(floor(v + p.shift) / max(p.count, 1.0), 0.0, 1.0); var b = vec4f(0.0); if (p.under < 0.5) { b = mix(pre(low_()), pre(high_()), s); } else if (p.under < 1.5) { b = src; }
  let l = pre(line_()) * k; return l + b * (1.0 - l.a); }", &[], [Some(&h), Some(&t), None, None, None], d, (0, 1), true).map(Out::Image)
}

// ----- sorting -----
/// Pixel state while sorting: r = where its streak starts, g = what it is sorted by, b = where its colour comes from.
const SORT: &str = "
fn vert() -> bool { return p.toward > 1.5; }
fn dim() -> i32 { return select(i32(u.res.x), i32(u.res.y), vert()); }
fn at(i: i32, row: i32) -> vec2i { return select(vec2i(i, row), vec2i(row, i), vert()); }
// Every row is cut into blocks at its own offset, so that long streaks do not end in one straight line.
fn off(row: i32) -> i32 { return i32(hash3(vec3f(f32(row), 3.0, floor(p.seed))).x * 0.999 * p.block_); }
fn src(i: i32, row: i32) -> vec4f { return t1((vec2f(at(i, row)) + 0.5) * vec2f(1.0, 1.0) / u.res * vec2f(1.0, -1.0) + vec2f(0.0, 1.0)); }
fn lum(i: i32, row: i32) -> f32 { return clamp(luma(src(i, row).rgb), -1e3, 1e3); }
fn inside(i: i32, row: i32) -> bool { let v = lum(i, row); return v >= p.low && v <= p.high; }
fn px_(uv: vec2f) -> vec4f { let q = vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res); let i = select(q.x, q.y, vert()); let row = select(q.y, q.x, vert());
  if (p.job_ < 0.5) { let c = src(i, row); let h = rgb2hsv(clamp(c.rgb, vec3f(0.0), vec3f(1e3))); var v = lum(i, row); if (p.by > 1.5) { v = h.y; } else if (p.by > 0.5) { v = h.x; } if (p.toward == 1.0 || p.toward == 3.0) { v = -v; }
    let joined = i > 0 && (i + off(row)) % i32(p.block_) != 0 && inside(i, row) && inside(i - 1, row); return vec4f(f32(select(i, i - 1, joined)), v, f32(i), 1.0); }
  let me = textureLoad(in0, q, 0);
  if (p.job_ < 1.5) { return vec4f(textureLoad(in0, at(i32(me.r), row), 0).r, me.gba); }
  if (p.job_ < 2.5) { let o = off(row); let j = ((i + o) ^ i32(p.flip_)) - o; if (j < 0 || j >= dim()) { return me; } let it = textureLoad(in0, at(j, row), 0); let less = it.r < me.r || (it.r == me.r && it.g < me.g); let more = it.r > me.r || (it.r == me.r && it.g > me.g); if (select(more, less, j > i)) { return it; } return me; }
  return mix(t1(uv), src(i32(me.b), row), p.amount); }";
fn pixel_sort(cx: &mut Cx) -> Res {
    let t = input(cx)?; let d = target_size(cx); let f = (d.0, d.1, TextureFormat::Rgba32Float);
    let bits = cx.m("longest").parse::<u32>().unwrap_or(256).ilog2().min(if matches!(cx.m("toward"), "right" | "left") { d.0 } else { d.1 }.next_power_of_two().ilog2() + 1);
    // First find where each streak starts, by following links twice as far each time. Then a sorting network whose
    // comparisons all point the same way, so that the missing pixels past the borders never have to exist.
    let mut jobs = vec![(0, 0)]; jobs.extend((0..bits).map(|_| (1, 0)));
    for k in 1..=bits { jobs.push((2, (1 << k) - 1)); jobs.extend((0..k - 1).rev().map(|j| (2, 1 << j))); }
    let (block, own) = param_block(cx); let src = format!("{PRELUDE}{}{SORT}{MAIN}", block.replacen("struct P { ", "struct P { job_: f32, flip_: f32, block_: f32, ", 1));
    let two = [cx.e.gpu.texture(f.0, f.1, f.2), cx.e.gpu.texture(f.0, f.1, f.2)]; let out = out_tex(cx, d.0, d.1, d.2); let n = jobs.len(); let u = cx.uniform();
    jobs.push((3, 0));
    for (k, (job, flip)) in jobs.into_iter().enumerate() {
        let mut vals = vec![job as f32, flip as f32, (1u32 << bits) as f32]; vals.extend(&own); while vals.len() % 4 != 0 { vals.push(0.0); }
        let from = (k > 0).then(|| &two[(k + 1) % 2]); cx.e.gpu.pass(&src, &vals, [from, Some(&t), None, None, None], u, if k == n { &out } else { &two[k % 2] })?;
    }
    Ok(Out::Image(out))
}

// ----- one shader each -----
const TRUCHET: &str = "
fn band(under: vec4f, d: f32, w: f32, aa: f32, ink: vec4f) -> vec4f { let g = w + p.gap; let cut = 1.0 - smoothstep(g - aa, g + aa, d); let a = (1.0 - smoothstep(w - aa, w + aa, d)) * step(1e-3, w); let s = clamp(d / max(w, 1e-3), 0.0, 1.0); let c = vec4f(ink.rgb * (1.0 - p.round_ * s * s), ink.a); let base = mix(under, pre(bg_()), cut); return c * a + base * (1.0 - c.a * a); }
fn px_(uv: vec2f) -> vec4f { let n = max(p.count, 0.5); let q = rot((uv - 0.5) * vec2f(aspect(), 1.0), radians(p.angle)) * n; let c = floor(q); let aa = 0.7 * n / u.res.y; let h = hash3(vec3f(c, p.seed)); let g = hash3(vec3f(c, p.seed + 71.0));
  // Each tile waits its own time, then makes a quarter turn.
  let t = u.time * p.speed * (0.5 + g.x) * 0.5 + g.y * 9.0; let turn = floor(t) + smoothstep(0.92, 1.0, fract(t)); let f = rot(fract(q) - 0.5, (floor(h.x * 4.0) + select(0.0, turn, p.speed > 0.0)) * PI * 0.5);
  var w = p.width * 0.5; var ink = vec4f(0.0); let m = 0.5 + 0.5 * sin(perlin(vec3f(q * 0.22, p.seed + 0.5 + u.time * p.speed * 0.1)) * 5.0 + 0.6); ink = mix(pre(one_()), pre(two_()), smoothstep(0.15, 0.85, m));
  if (u.size[0].z > 0.5) { var s = vec4f(0.0);
    // Averaged over part of a tile, so that small details do not cut the bands to pieces.
    for (var i = 0; i < 24; i++) { let k = f32(i) * 2.3999632; s += clamp(t0(uv + vec2f(cos(k) / aspect(), sin(k)) * sqrt((f32(i) + 0.5) / 24.0) * 0.4 / n), vec4f(0.0), vec4f(1.0)) / 24.0; } w *= mix(1.0, mix(0.12, 1.3, sqrt(luma(s.rgb))), p.follow); if (p.tint > 0.5) { ink = vec4f(s.rgb, s.a); } }
  var r = pre(bg_());
  if (h.y < p.cross_) { r = band(r, abs(f.x), w, aa, ink); return band(r, abs(f.y), w, aa, ink); }
  r = band(r, abs(length(f - vec2f(0.5)) - 0.5), w, aa, ink); return band(r, abs(length(f + vec2f(0.5)) - 0.5), w, aa, ink); }";
const HATCH: &str = "
fn tone(q: vec2f) -> f32 { let c = t0(q); return luma(clamp(c.rgb + 1.0 - c.a, vec3f(0.0), vec3f(1.0))); }
fn px_(uv: vec2f) -> vec4f { let s = max(p.spacing, 1.5); let dark = clamp((1.0 - tone(uv)) * p.dark, 0.0, 1.0); let aa = 0.7 / s; let turn = array<f32, 4>(0.0, 90.0, 47.0, -42.0); var bare = 1.0;
  for (var k = 0; k < 4; k++) { let need = clamp((dark - 0.12 - f32(k) * 0.2) / 0.4, 0.0, 1.0); if (need <= 0.0) { break; }
    let z = f32(k) * 13.7 + p.seed * 3.1; var q = rot(uv * u.res, radians(p.angle + turn[k])) / s; q.y += perlin(vec3f(q * 0.045, z)) * p.wobble * 2.5; let row = floor(q.y);
    // Pressure rises and falls along every stroke, and thin strokes break off.
    let press = perlin(vec3f(q.x * 0.11 + row * 5.37, row * 0.713 + 0.31, z)); let w = 0.31 * p.width * sqrt(need) * (1.0 + press * p.rough) - 0.12 * p.rough * (1.0 - need);
    bare *= 1.0 - 0.9 * (1.0 - smoothstep(w - aa, w + aa, abs(q.y - row - 0.5))) * smoothstep(0.0, aa, w); }
  if (p.outline > 0.0) { let d = px() * max(s * 0.2, 1.0); let gx = tone(uv + vec2f(d.x, 0.0)) - tone(uv - vec2f(d.x, 0.0)); let gy = tone(uv + vec2f(0.0, d.y)) - tone(uv - vec2f(0.0, d.y)); bare *= 1.0 - p.outline * smoothstep(0.12, 0.4, length(vec2f(gx, gy))); }
  var ink = pre(ink_()); if (p.colors > 0.5) { let c = clamp(unpre(t0(uv)).rgb, vec3f(0.0), vec3f(1.0)); ink = vec4f(c * 0.8, 1.0); } let a = 1.0 - bare; return ink * a + pre(paper_()) * (1.0 - a * ink.a); }";
const TV: &str = "
fn px_(uv: vec2f) -> vec4f { var q = uv * 2.0 - 1.0; q *= 1.0 + p.curve * 0.22 * q.yx * q.yx; let o = q; q = q * 0.5 + 0.5; let n = max(p.lines, 1.0); let row = floor(q.y * n);
  // The picture is pulled sideways line by line, more so in a band that wanders down.
  let h = hash3(vec3f(row, u.frame, 5.0)); let bar = fract(q.y + u.time * p.roll * 0.12); let pull = exp(-pow((bar - 0.5) * 14.0, 2.0)) * step(1e-4, p.roll); q.x += ((h.x - 0.5) * 0.006 + sin(q.y * 9.0 + u.time * 3.0) * 0.0015 + pull * (0.012 + (h.y - 0.5) * 0.02)) * p.wobble;
  let y = mix(q.y, (row + 0.5) / n, 0.5 * p.scan); let c = t0(vec2f(q.x, y)).rgb;
  // Colour was sent with less detail than brightness: it smears to the right.
  var wide = vec3f(0.0); var w = 0.0; for (var i = 0; i < 10; i++) { let g = 1.0 - f32(i) * 0.09; wide += t0(vec2f(q.x - (f32(i) - 2.0) * p.bleed * 0.002, y)).rgb * g; w += g; } wide /= w;
  var r = vec3f(luma(c)) + wide - luma(wide); r += luma(t0(vec2f(q.x - 0.035, y)).rgb) * p.ghost * 0.5; r = clamp(r, vec3f(0.0), vec3f(20.0));
  var glow = vec3f(0.0); for (var i = 0; i < 20; i++) { let a = f32(i) * 2.3999632; glow += t0(q + vec2f(cos(a) / aspect(), sin(a)) * sqrt((f32(i) + 0.5) / 20.0) * 0.035).rgb; } glow = clamp(glow / 20.0, vec3f(0.0), vec3f(20.0));
  // Bright lines are thicker. Lines too fine for the output are left out instead of making moire.
  let l = clamp(luma(r), 0.0, 1.0); let e = abs(fract(q.y * n) - 0.5) * 2.0; let fine = clamp(u.res.y / n - 1.6, 0.0, 1.0); r *= 1.0 - p.scan * fine * smoothstep(mix(0.1, 0.6, l), mix(0.9, 1.3, l), e);
  let s = i32(uv.x * u.res.x / max(p.dot_, 1.0)) % 3; let m = vec3f(f32(s == 0), f32(s == 1), f32(s == 2)); r *= mix(vec3f(1.0), m * 1.9 + 0.35, p.stripes);
  r += glow * p.glow * 0.7; r = r * p.bright + (h.z - 0.5) * p.snow * 0.15 + (hash3(vec3f(floor(uv * u.res / 2.0), u.frame)).x - 0.5) * p.snow; r *= 1.0 + pull * 0.25 * min(p.wobble, 1.0);
  let b = abs(o); r *= 1.0 - p.shade * smoothstep(0.3, 1.5, length(o)); let k = max(b - 0.93, vec2f(0.0)); let edge = 0.07 - length(k); let aa = 3.0 / u.res.y; let tube = select(1.0, smoothstep(-aa, aa, edge), p.curve > 0.0);
  return vec4f(max(r, vec3f(0.0)) * tube, 1.0); }";
const WEAVE: &str = "
fn md(a: f32, b: f32) -> f32 { return a - b * floor(a / b); }
// True where the upright thread lies on top.
fn up(c: vec2f) -> bool { let k = i32(p.pattern); if (k == 1) { return md(c.x - c.y, 4.0) < 2.0; } if (k == 2) { return md(c.x + c.y * 2.0, 5.0) < 1.0; } if (k == 3) { return md(floor(c.x / 2.0) + floor(c.y / 2.0), 2.0) < 1.0; } return md(c.x + c.y, 2.0) < 1.0; }
fn col(c: vec2f, v: bool, g: vec2f) -> vec3f { var r = select(across_(), upright_(), v); if (u.size[0].z > 0.5) { let s = t0(clamp((c + 0.5) / g, vec2f(0.0), vec2f(1.0))); r = clamp(s.rgb, vec3f(0.0), vec3f(8.0)); } return r * (1.0 + (hash3(vec3f(select(c.y, c.x, v), f32(v) * 7.0, 2.0)).x - 0.5) * p.uneven); }
fn thread(c: vec2f, f: vec2f, v: bool, g: vec2f) -> vec3f { let a = select(f.y, f.x, v); let l = select(f.x, f.y, v); let w = p.width * 0.5; let s = clamp(abs(a) / max(w, 1e-3), 0.0, 1.0); let id = select(c.y, c.x, v); let along = l + select(c.x, c.y, v);
  let twist = 0.5 + 0.5 * sin((a / max(w, 1e-3) * 1.1 + along * 3.0) * TAU + hash3(vec3f(id, f32(v), 9.0)).y * TAU); return col(c, v, g) * (1.0 - p.round_ * 0.75 * s * s) * (1.0 - p.fibre * 0.45 * twist); }
fn px_(uv: vec2f) -> vec4f { let n = max(p.count, 1.0); let g = vec2f(max(round(n * aspect()), 1.0), round(n)); let q = uv * g; let c = min(floor(q), g - 1.0); let f = q - c - 0.5; let v = up(c); let cell = u.res.y / g.y; let aa = 0.7 / cell; let w = p.width * 0.5;
  let a = abs(select(f.y, f.x, v)); let l = select(f.x, f.y, v); let o = abs(l); let st = select(vec2f(1.0, 0.0), vec2f(0.0, 1.0), v) * sign(l + 1e-5);
  // A thread dips where it goes under its neighbour, and stays high where it passes over several.
  let dips = up(c + st) != v; let dip = select(0.0, smoothstep(0.12, 0.55, o), dips); let top = thread(c, f, v, g) * (1.0 - p.round_ * 0.65 * dip) * (1.0 + 0.6 * p.round_); let low = thread(c, f, !v, g) * (1.0 - 0.6 * p.round_) ;
  let inlow = 1.0 - smoothstep(w - aa, w + aa, o); let intop = 1.0 - smoothstep(w - aa, w + aa, a); let r = mix(mix(pre(gap_()), vec4f(low, 1.0), inlow), vec4f(top, 1.0), intop);
  // Threads finer than about two pixels turn into their average colour.
  let flat_ = vec4f(mix(col(c, v, g), top, 0.3), 1.0); return mix(flat_, r, smoothstep(1.5, 3.5, cell)); }";
const CAUSTICS: &str = "
fn px_(uv: vec2f) -> vec4f { let q = (uv - 0.5) * vec2f(aspect(), 1.0) * max(p.count, 0.01) * 2.2; let t = u.time * p.speed; var g = vec2f(0.0); var xx = 0.0; var yy = 0.0; var xy = 0.0;
  // Ripples in many directions. Their curvature says how strongly the surface gathers or spreads the light below it.
  let z = q + 0.55 * vec2f(sin(q.y * 0.7 + t * 0.31 + p.seed), sin(q.x * 0.8 - t * 0.27 + p.seed * 1.7));
  for (var i = 0; i < 18; i++) { let h = hash3(vec3f(f32(i), p.seed, 4.0)); let a = f32(i) * 2.3999632 + h.x; let k = 0.8 + f32(i) * 0.17; let d = vec2f(cos(a), sin(a)); let f = dot(d, z) * k + t * sqrt(k) * 1.2 + h.y * TAU; let s = sin(f); g += d * cos(f) / k; xx -= d.x * d.x * s; yy -= d.y * d.y * s; xy -= d.x * d.y * s; }
  let e = p.focus * 0.42 * (1.0 + vec3f(-0.06, 0.0, 0.06) * p.fringe); let det = abs(1.0 + e * (xx + yy) + e * e * (xx * yy - xy * xy)); let l = pow(clamp(1.0 / (det + 0.06 + p.soften), vec3f(0.0), vec3f(12.0)) * 0.36, vec3f(1.5));
  let deep = 0.5 + 0.5 * perlin(vec3f(q * 0.18, 7.5 + t * 0.05)); var b = mix(deep_(), shallow_(), clamp(0.25 + 0.6 * deep, 0.0, 1.0)); var al = 1.0;
  if (u.size[0].z > 0.5) { let s = t0(uv + g / vec2f(aspect(), 1.0) * 0.006 * p.bend); b = s.rgb * mix(vec3f(1.0), b * 1.6, p.tint); al = s.a; return vec4f(b * (0.55 + light_() * l * p.bright * 0.9), al); }
  return vec4f(b * 0.75 + light_() * (b * 0.6 + 0.22) * l * p.bright, 1.0); }";
const GUILLOCHE: &str = "
fn px_(uv: vec2f) -> vec4f { let strip = p.shape > 0.5; let size = max(p.size, 0.01); let q = rot((uv - 0.5) * vec2f(aspect(), 1.0) * 2.0, radians(p.angle)) / size; let rings = i32(clamp(p.rings, 1.0, 8.0)); let lines = i32(clamp(p.lines, 1.0, 48.0)); let rn = f32(rings); let amp = max(p.depth, 0.0) * 0.6 / rn; let most = max(1.0, 0.18 + 0.82 * (rn - 0.45) / rn + amp);
  // Scaled so that the outermost loops end at the chosen size.
  let one = u.res.y * 0.5 * size / most;
  var s = atan2(q.y, q.x); var v = length(q) * most; var m = max(v, 1e-3); if (strip) { s = q.x * PI * 0.5; v = q.y * most * 0.5 + 0.59; m = 2.0 * most / PI; } let vs_ = select(1.0, 2.0, strip); let c = clamp(t0(uv), vec4f(0.0), vec4f(1.0)); var w = p.width; if (u.size[0].z > 0.5) { w *= mix(1.0, (1.0 - luma(c.rgb + 1.0 - c.a)) * 2.6, p.follow); }
  var a = 0.0; var ringat = 0.0;
  for (var j = 0; j < rings; j++) { let mid = 0.18 + 0.82 * (f32(j) + 0.55) / rn; if (abs(v - mid) > amp + 4.0 * (p.width + 1.0) / one) { continue; } let n = round(p.petals + f32(j) * p.more); let dir = select(-1.0, 1.0, j % 2 == 0); let k = round(p.weave_);
    for (var i = 0; i < lines; i++) { let ph = f32(i) / f32(lines) * TAU; let x = n * s + ph + u.time * p.speed * dir; let y = k * n * s - ph * 2.0; let r = mid + amp * (0.68 * cos(x) + 0.32 * cos(y)); let dr = -amp * n * (0.68 * sin(x) + 0.32 * k * sin(y));
      let d = abs(v - r) * vs_ / sqrt(1.0 + pow(dr * vs_ / m, 2.0)) * one; let o = clamp(w * 0.5 + 0.5 - d, 0.0, 1.0) * min(w, 1.0); if (o > a) { a = o; ringat = f32(j); } } }
  let ink = mix(pre(one_()), pre(two_()), clamp(0.5 + 0.5 * cos((v * 1.4 + ringat * 0.35 + 0.15) * PI), 0.0, 1.0)) * a; return ink + pre(paper_()) * (1.0 - ink.a); }";
const PALETTE: &str = "
fn px_(uv: vec2f) -> vec4f { let c = unpre(t0(uv)); var v = luma(c.rgb); if (p.read > 0.5) { v = rgb2hsv(max(c.rgb, vec3f(0.0))).x; } v = clamp(v, -1e3, 1e3); if (p.steps > 0.5) { let n = floor(p.steps); v = (min(floor(clamp(v, 0.0, 1.0) * n), n - 1.0) + 0.5) / n; }
  let t = v * p.cycles + p.shift + u.time * p.speed; var r = clamp(vec3f(p.middle) + p.swing * cos(TAU * (t * rate_() + phase_())), vec3f(0.0), vec3f(1.0)); r *= mix(1.0, smoothstep(0.0, 0.35, v), p.dark); return pre(vec4f(mix(c.rgb, r, p.amount), c.a)); }";

pub fn register(v: &mut Vec<OpDef>) {
    let (g, a, d) = ("Generate", "Adjust", "Distort"); let dark = [0.02, 0.02, 0.04, 1.0]; let paper = [0.96, 0.94, 0.88, 1.0];
    // A colour without its opacity, for places where it would mean nothing.
    fn rgb(o: OpDef, n: &str, l: &str, c: [f32; 3]) -> OpDef { let mut o = o.color(n, l, [c[0], c[1], c[2], 1.0]); o.params.pop(); o }
    let ops = vec![
        def(I, "ascii_image", a, "Rebuilds the picture out of letters. Type the letters to use in any order: the ones with more ink are placed where it is brighter.", ascii_image).ins(1, 1).str("letters", "Letters", " .:-=+*oxS#%@").int("size", "Letter height (pixels)", 14, 5, 100).f("contrast", "Contrast", 1.2, 0.0, 4.0).f("bright", "Brightness", 0.0, -1.0, 1.0).tog("darkink", "More ink where dark", false).file("font", "Font file").page("Color").menu("colors", "Letter colour", "from-picture one-colour").f("lift", "Brighten letters", 0.7, 0.0, 1.0).color("ink", "One colour", [0.45, 1.0, 0.6, 1.0]).color("paper", "Paper", dark),
        sh("truchet", g, "A woven maze of curved bands, made of square tiles turned at random. Connect a picture and the bands grow thicker where it is bright.", (0, 1), TRUCHET).f("count", "Tiles from top to bottom", 9.0, 1.0, 60.0).f("width", "Band width", 0.36, 0.02, 0.8).f("gap", "Gap at crossings", 0.07, 0.0, 0.3).f("cross_", "Straight crossings", 0.3, 0.0, 1.0).f("round_", "Roundness", 0.55, 0.0, 1.0).f("angle", "Rotate", 0.0, -180.0, 180.0).f("speed", "Turning speed", 0.3, 0.0, 4.0).int("seed", "Seed", 1, 0, 1000).page("Color").color("one", "Bands 1", [1.0, 0.62, 0.28, 1.0]).color("two", "Bands 2", [0.2, 0.62, 0.78, 1.0]).color("bg", "Background", [0.04, 0.05, 0.09, 1.0]).f("follow", "Picture sets the width", 1.0, 0.0, 1.0).tog("tint", "Colours from the picture", false),
        def(I, "contour_lines", a, "Draws height lines like on a hiking map, taking bright as high. Animate Shift to make the lines flow.", contour_lines).ins(1, 1).f("count", "Lines", 14.0, 1.0, 80.0).f("shift", "Shift", 0.0, -10.0, 10.0).f("width", "Line width (pixels)", 1.3, 0.2, 10.0).int("every", "Bold line every", 5, 1, 20).f("bold", "Bold width", 2.0, 1.0, 5.0).f("soften", "Smooth (pixels)", 6.0, 0.0, 60.0).page("Color").menu("under", "Below the lines", "height-colours picture nothing").color("line", "Lines", [0.99, 0.93, 0.8, 1.0]).color("low", "Low ground", [0.03, 0.1, 0.17, 1.0]).color("high", "High ground", [0.75, 0.36, 0.22, 1.0]),
        sh("crosshatch", a, "Redraws the picture with pen strokes, crossing more of them where it is darker.", (1, 1), HATCH).f("spacing", "Stroke spacing (pixels)", 7.0, 2.0, 40.0).f("width", "Stroke width", 0.8, 0.1, 1.5).f("dark", "Darkness", 1.0, 0.0, 3.0).f("wobble", "Unsteady hand", 0.5, 0.0, 3.0).f("rough", "Uneven pressure", 0.6, 0.0, 1.0).f("outline", "Outlines", 0.6, 0.0, 1.0).f("angle", "Rotate", 35.0, -180.0, 180.0).int("seed", "Seed", 1, 0, 1000).page("Color").menu("colors", "Ink", "one-colour from-picture").color("ink", "One colour", [0.09, 0.1, 0.18, 1.0]).color("paper", "Paper", paper),
        sh("old_tv", a, "Shows the picture on an old television: curved glass, visible lines, smeared colours and a little snow.", (1, 1), TV).f("curve", "Curved glass", 0.4, 0.0, 1.0).f("lines", "Line count", 200.0, 20.0, 600.0).f("scan", "Line strength", 0.6, 0.0, 1.0).f("stripes", "Colour stripes", 0.35, 0.0, 1.0).f("dot_", "Stripe width (pixels)", 1.0, 1.0, 8.0).f("bleed", "Colour smear", 2.0, 0.0, 10.0).f("ghost", "Ghost image", 0.1, 0.0, 1.0).f("glow", "Glow", 0.5, 0.0, 2.0).f("snow", "Snow", 0.08, 0.0, 1.0).f("wobble", "Unsteady lines", 0.4, 0.0, 5.0).f("roll", "Rolling band", 0.6, 0.0, 5.0).f("shade", "Dark corners", 0.4, 0.0, 1.0).f("bright", "Brightness", 1.25, 0.0, 4.0),
        def(I, "pixel_sort", d, "Sorts the pixels of each row or column by brightness, melting the picture into streaks. Only pixels within the chosen brightness range move.", pixel_sort).ins(1, 1).menu("toward", "Bright end", "right left down up").f("low", "Darkest sorted", 0.12, 0.0, 1.0).f("high", "Brightest sorted", 0.9, 0.0, 1.0).menu("longest", "Longest streak (pixels)", "256 32 64 128 512 1024").menu("by", "Sort by", "brightness hue saturation").f("amount", "Amount", 1.0, 0.0, 1.0).int("seed", "Seed", 1, 0, 1000),
        { let o = sh("weave", a, "Weaves the picture as cloth, one thread colour at a time. Without a picture it makes plain two-colour fabric.", (0, 1), WEAVE).f("count", "Threads from top to bottom", 60.0, 2.0, 300.0).menu("pattern", "Weave", "plain twill satin basket").f("width", "Thread width", 0.92, 0.1, 1.0).f("round_", "Roundness", 0.6, 0.0, 1.0).f("fibre", "Twisted fibres", 0.4, 0.0, 1.0).f("uneven", "Uneven threads", 0.25, 0.0, 1.0).page("Color"); rgb(rgb(o, "upright", "Upright threads", [0.16, 0.27, 0.46]), "across", "Threads across", [0.85, 0.8, 0.7]).color("gap", "Between threads", [0.03, 0.03, 0.04, 1.0]) },
        { let o = sh("caustics", g, "The dancing net of light at the bottom of a pool. Connect a picture to put it under water.", (0, 1), CAUSTICS).f("count", "Pattern density", 5.0, 0.5, 20.0).f("focus", "Water depth", 1.1, 0.0, 3.0).f("speed", "Speed", 0.7, 0.0, 5.0).f("bright", "Light", 1.0, 0.0, 4.0).f("soften", "Softness", 0.1, 0.0, 1.0).f("fringe", "Rainbow edges", 0.7, 0.0, 3.0).f("bend", "Bend the picture", 1.0, 0.0, 5.0).f("tint", "Tint the picture", 0.6, 0.0, 1.0).int("seed", "Seed", 1, 0, 1000).page("Color"); rgb(rgb(rgb(o, "light", "Light", [0.95, 1.0, 0.92]), "shallow", "Shallow water", [0.12, 0.62, 0.7]), "deep", "Deep water", [0.02, 0.2, 0.42]) },
        sh("guilloche", g, "Fine looping line work like on banknotes and certificates. Connect a picture and the lines thicken where it is dark, as in an engraving.", (0, 1), GUILLOCHE).menu("shape", "Shape", "rosette strip").f("size", "Size", 0.95, 0.1, 4.0).int("rings", "Rings", 3, 1, 8).int("lines", "Lines per ring", 12, 1, 48).int("petals", "Petals", 8, 1, 60).int("more", "More petals per ring", 4, 0, 20).int("weave_", "Inner loops", 3, 1, 9).f("depth", "Overlap", 0.9, 0.0, 3.0).f("width", "Line width (pixels)", 1.1, 0.2, 6.0).f("angle", "Rotate", 0.0, -180.0, 180.0).f("speed", "Speed", 0.2, -3.0, 3.0).f("follow", "Picture sets the width", 1.0, 0.0, 1.0).page("Color").color("one", "Ink 1", [0.05, 0.36, 0.3, 1.0]).color("two", "Ink 2", [0.55, 0.16, 0.3, 1.0]).color("paper", "Paper", paper),
        sh("cosine_palette", a, "Colours a picture by its brightness with an endless, smooth palette. Turn the three Colour offsets to find new palettes, or give it a speed.", (1, 1), PALETTE).menu("read", "Colour by", "brightness hue").f("cycles", "Repeats", 1.0, 0.0, 10.0).f("shift", "Shift", 0.0, 0.0, 1.0).f("speed", "Speed", 0.0, -2.0, 2.0).vec("phase", "Colour offsets", "rgb", &[0.5, 0.6, 0.72], 0.0, 1.0).vec("rate", "Colour rates", "rgb", &[1.0], 0.0, 4.0).f("middle", "Middle", 0.5, 0.0, 1.0).f("swing", "Vividness", 0.5, 0.0, 1.0).f("dark", "Keep darks dark", 0.0, 0.0, 1.0).int("steps", "Steps (0 is smooth)", 0, 0, 32).f("amount", "Amount", 1.0, 0.0, 1.0),
    ];
    v.extend(ops.into_iter().map(|o| o.common()));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add, eng, look, pixels, text};
    use crate::{engine::*, graph::*};
    const NAMES: [&str; 10] = ["ascii_image", "truchet", "contour_lines", "crosshatch", "old_tv", "pixel_sort", "weave", "caustics", "guilloche", "cosine_palette"];
    const NEEDS: [&str; 6] = ["ascii_image", "contour_lines", "crosshatch", "old_tv", "pixel_sort", "cosine_palette"];
    fn formula(e: &mut Engine, w: f64, h: f64, r: &str, g: &str, b: &str) -> NodeId { let i = add(e, "expression_image", &[("resw", w), ("resh", h)], &[]); for (k, v) in [("red", r), ("green", g), ("blue", b)] { text(e, i, k, v); } text(e, i, "format", "32-bit"); i }
    fn grey(e: &mut Engine, w: f64, h: f64, v: &str) -> NodeId { formula(e, w, h, v, v, v) }
    fn set(e: &mut Engine, id: NodeId, k: &str, v: f64) { assert!(e.g.nodes.get_mut(&id).unwrap().set(k, Value::Num(v)), "{k}"); }
    fn mean(p: &[[f32; 4]]) -> f32 { p.iter().map(|c| (c[0] + c[1] + c[2]) / 3.0).sum::<f32>() / p.len() as f32 }
    fn sane(ty: &str, what: &str, p: &[[f32; 4]]) { assert!(p.iter().flatten().all(|v| v.is_finite() && (-1.0..200.0).contains(v)), "{ty} {what}"); }

    #[test] fn missing_pictures_are_reported() {
        let mut e = eng(); for ty in NAMES { let n = add(&mut e, ty, &[("resw", 64.0), ("resh", 64.0)], &[]); look(&mut e, n); assert_eq!(e.error(n).is_some(), NEEDS.contains(&ty), "{ty}: {:?}", e.error(n)); }
    }
    /// Every number at both ends, and every menu choice, with and without a picture that has very bright and transparent parts.
    #[test] fn extremes_stay_finite() {
        let mut e = eng(); let src = formula(&mut e, 48.0, 32.0, "x * 40.0 - 1.0", "y", "x * y"); text(&mut e, src, "alpha", "step(0.3, y)");
        for ty in NAMES { for wired in [true, false] {
            if !wired && NEEDS.contains(&ty) { continue; }
            let n = add(&mut e, ty, &[("resw", 48.0), ("resh", 32.0)], if wired { std::slice::from_ref(&src) } else { &[] }); let p = pixels(&mut e, n); assert_eq!(p.len(), 48 * 32); sane(ty, "default", &p);
            let ps: Vec<(String, Kind, Value)> = e.g.nodes[&n].params.iter().map(|p| (p.def.name.to_string(), p.def.kind.clone(), p.value.clone())).filter(|p| !["res", "resw", "resh", "format"].contains(&p.0.as_str())).collect();
            let ends = |k: &Kind| match k { Kind::Float { min, max } => Some((*min as f64, *max as f64)), Kind::Int { min, max } => Some((*min as f64, *max as f64)), Kind::Toggle => Some((0.0, 1.0)), _ => None };
            for (k, kind, was) in &ps {
                if let Some((lo, hi)) = ends(kind) { for v in [lo, hi, lo - 50.0, hi * 10.0 + 50.0] { set(&mut e, n, k, v); let p = pixels(&mut e, n); assert!(p.iter().flatten().all(|v| v.is_finite()), "{ty}.{k} = {v}"); } }
                if let Kind::Menu(o) = kind { for m in o { text(&mut e, n, k, m); sane(ty, m, &pixels(&mut e, n)); } }
                e.g.nodes.get_mut(&n).unwrap().set(k, was.clone());
            }
            for hi in [false, true] { for (k, kind, _) in &ps { if let Some((a, b)) = ends(kind) { set(&mut e, n, k, if hi { b } else { a }); } } let p = pixels(&mut e, n); assert!(p.iter().flatten().all(|v| v.is_finite()), "{ty} all {hi}"); }
            for (w, h) in [(1.0, 1.0), (1.0, 40.0), (40.0, 1.0)] { text(&mut e, n, "res", "custom"); set(&mut e, n, "resw", w); set(&mut e, n, "resh", h); let p = pixels(&mut e, n); assert!(p.iter().flatten().all(|v| v.is_finite()), "{ty} at {w} x {h}"); }
        } }
    }
    #[test] fn letters_follow_brightness() {
        let mut e = eng(); let r = grey(&mut e, 256.0, 64.0, "x"); let a = add(&mut e, "ascii_image", &[("size", 16.0), ("contrast", 1.0), ("paperr", 0.0), ("paperg", 0.0), ("paperb", 0.0), ("inkr", 1.0), ("inkg", 1.0), ("inkb", 1.0)], &[r]); text(&mut e, a, "colors", "one-colour");
        let part = |p: &[[f32; 4]], k: usize| { let v: Vec<[f32; 4]> = p.iter().enumerate().filter(|(i, _)| i % 256 / 64 == k).map(|(_, c)| *c).collect(); mean(&v) };
        let p = pixels(&mut e, a); let m: Vec<f32> = (0..4).map(|k| part(&p, k)).collect(); assert!(m[0] < m[1] && m[1] < m[2] && m[2] < m[3], "{m:?}"); assert!(p[32 * 256 + 2][0] == 0.0, "black is a space");
        // The order in which the letters are typed does not matter.
        text(&mut e, a, "letters", "@%#Sxo*+=-:. "); assert_eq!(pixels(&mut e, a), p);
        set(&mut e, a, "darkink", 1.0); let q = pixels(&mut e, a); assert!(part(&q, 0) > part(&q, 3) + 0.1);
        text(&mut e, a, "letters", ""); look(&mut e, a); assert!(e.error(a).unwrap().contains("at least one letter")); text(&mut e, a, "letters", "#"); pixels(&mut e, a);
        text(&mut e, a, "font", "/nowhere/font.ttf"); look(&mut e, a); assert!(e.error(a).unwrap().contains("/nowhere/font.ttf"));
    }
    #[test] fn contours_sit_on_their_heights() {
        let mut e = eng(); let r = grey(&mut e, 200.0, 20.0, "x"); let c = add(&mut e, "contour_lines", &[("count", 5.0), ("every", 1.0), ("soften", 0.0), ("width", 2.0), ("liner", 1.0), ("lineg", 1.0), ("lineb", 1.0)], &[r]); text(&mut e, c, "under", "nothing");
        let p = pixels(&mut e, c); let row = &p[10 * 200..11 * 200]; let lit: Vec<usize> = (3..197).filter(|x| row[*x][3] > 0.6).collect(); assert!(lit.iter().all(|x| (*x as i32 + 20) % 40 >= 18 && (*x as i32 + 20) % 40 <= 22 || (*x as i32) % 40 <= 2 || (*x as i32) % 40 >= 38), "{lit:?}"); for k in 1..5 { assert!(lit.iter().any(|x| x.abs_diff(k * 40) <= 1), "{k}: {lit:?}"); }
        set(&mut e, c, "shift", 0.5); let q = pixels(&mut e, c); assert!(q[10 * 200 + 60][3] > 0.6 && q[10 * 200 + 80][3] < 0.1, "shifting moves the lines");
        let f = grey(&mut e, 32.0, 32.0, "0.4"); let c = add(&mut e, "contour_lines", &[("count", 5.0)], &[f]); text(&mut e, c, "under", "nothing"); assert!(pixels(&mut e, c).iter().all(|p| p[3] < 0.01), "no lines on flat ground");
    }
    #[test] fn sorting_is_a_real_sort() {
        // Noise 300 wide, all of it in range: every block of a row must come out in order, with the same pixels as before.
        let mut e = eng(); let r = formula(&mut e, 300.0, 40.0, "fract(sin(floor(x * 300.0) * 12.99 + floor(y * 40.0) * 78.2) * 437.5)", "x", "y"); let src = pixels(&mut e, r); let s = add(&mut e, "pixel_sort", &[("low", 0.0), ("high", 1.0)], &[r]); text(&mut e, s, "longest", "1024"); text(&mut e, s, "format", "32-bit");
        let lum = |c: &[f32; 4]| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        for (dir, sign) in [("right", 1.0), ("left", -1.0)] {
            text(&mut e, s, "toward", dir); let p = pixels(&mut e, s); let mut breaks = 0;
            for y in 0..40 { let (a, b) = (&src[y * 300..(y + 1) * 300], &p[y * 300..(y + 1) * 300]); breaks += b.windows(2).filter(|w| (lum(&w[1]) - lum(&w[0])) * sign < -1e-4).count(); let k = |r: &[[f32; 4]]| { let mut v: Vec<u32> = r.iter().map(|c| (c[1] * 300.0) as u32).collect(); v.sort(); v }; assert_eq!(k(a), k(b), "row {y} keeps its pixels"); }
            assert!(breaks <= 40, "at most one seam a row: {breaks}");
        }
        text(&mut e, s, "toward", "down"); let p = pixels(&mut e, s); let breaks: usize = (0..300).map(|x| (1..40).filter(|y| lum(&p[y * 300 + x]) < lum(&p[(y - 1) * 300 + x]) - 1e-4).count()).sum(); assert!(breaks <= 300, "{breaks}");
        // Nothing in range: nothing moves.
        set(&mut e, s, "low", 1.0); set(&mut e, s, "high", 1.0); let p = pixels(&mut e, s); assert!(p.iter().zip(&src).all(|(a, b)| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4));
    }
    #[test] fn pictures_steer_the_tone() {
        let mut e = eng(); let (b, w) = (grey(&mut e, 160.0, 160.0, "0.1"), grey(&mut e, 160.0, 160.0, "0.95")); let mut m = |ty: &str| { let v: Vec<f32> = [b, w].iter().map(|s| { let n = add(&mut e, ty, &[], &[*s]); mean(&pixels(&mut e, n)) }).collect(); (v[0], v[1]) };
        for ty in ["ascii_image", "truchet", "crosshatch", "old_tv", "weave", "caustics", "guilloche"] { let (d, l) = m(ty); assert!(l > d + 0.05, "{ty}: dark {d}, light {l}"); }
        let (_, l) = m("crosshatch"); assert!(l > 0.88, "white stays paper: {l}");
    }
    #[test] fn palettes_repeat() {
        let mut e = eng(); let r = grey(&mut e, 64.0, 4.0, "x"); let c = add(&mut e, "cosine_palette", &[], &[r]); let a = pixels(&mut e, c); set(&mut e, c, "shift", 1.0); let b = pixels(&mut e, c); assert!(a.iter().zip(&b).all(|(a, b)| (0..4).all(|i| (a[i] - b[i]).abs() < 0.01)), "a whole turn is the same palette");
        set(&mut e, c, "steps", 4.0); let p = pixels(&mut e, c); let mut n = 1; for w in p[..64].windows(2) { n += (w[0] != w[1]) as i32; } assert_eq!(n, 4); set(&mut e, c, "amount", 0.0); let p = pixels(&mut e, c); assert!((p[32][0] - 0.508).abs() < 0.01);
    }
}
