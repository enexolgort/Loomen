//! More image and material operators: filters, layering, analysis over many passes, frame history.
use super::image::{MAIN, PRELUDE, format, out_tex, param_block, run_shader, sh, target_size};
use super::*;
use crate::data::*;
use crate::gpu::Uniform;
use std::collections::VecDeque;
use wgpu::TextureFormat;
mod cpu;
mod scene;

const I: Family = Family::Image;
type Dim = (u32, u32, TextureFormat);
type Img = Result<Arc<Tex>, String>;

/// One full-screen pass with this operator's parameters plus `extra` uniforms. `fin` reuses last frame's output texture.
fn pass(cx: &mut Cx, body: &str, extra: &[(&str, f32)], ins: [Option<&Tex>; 5], d: Dim, step: (u32, u32), fin: bool) -> Img {
    let (mut block, own) = param_block(cx);
    let mut vals: Vec<f32> = extra.iter().map(|e| e.1).collect();
    if !extra.is_empty() { block = block.replacen("struct P { ", &format!("struct P {{ {}", extra.iter().map(|e| format!("{}: f32, ", e.0)).collect::<String>()), 1); }
    vals.extend(own); while vals.len() % 4 != 0 { vals.push(0.0); }
    let t = if fin { out_tex(cx, d.0, d.1, d.2) } else { Arc::new(cx.e.gpu.texture(d.0, d.1, d.2)) };
    let u = Uniform { pass: step.0 as f32, passes: step.1 as f32, ..cx.uniform() };
    cx.e.gpu.pass(&format!("{PRELUDE}{block}{body}{MAIN}"), &vals, ins, u, &t)?;
    Ok(t)
}
/// Like `target_size`, but "auto" follows the given size instead of the first input.
fn size_like(cx: &Cx, b: (u32, u32)) -> Dim {
    let (w, h) = match cx.m("res") { "custom" => (cx.i("resw").max(1) as u32, cx.i("resh").max(1) as u32), "half" => (b.0 / 2, b.1 / 2), "quarter" => (b.0 / 4, b.1 / 4), "double" => (b.0.saturating_mul(2), b.1.saturating_mul(2)), _ => b };
    let m = cx.e.gpu.limit(); (w.clamp(1, m), h.clamp(1, m), format(cx.m("format")))
}
fn input(cx: &Cx) -> Img { cx.img(0).cloned().ok_or_else(|| "connect an image".into()) }

// ----- analysis -----
/// Folds one axis: `axis` 0 collapses columns to one row, 1 collapses rows to one column. `how`: 0 average, 1 sum, 2 minimum, 3 maximum.
const FOLD: &str = "fn px_(uv: vec2f) -> vec4f { let d = vec2i(textureDimensions(in0)); let q = vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res); let n = select(d.x, d.y, p.axis_ < 0.5); let k = i32(p.how_); var r = vec4f(0.0);
  for (var i = 0; i < n; i++) { let c = textureLoad(in0, select(vec2i(i, q.y), vec2i(q.x, i), p.axis_ < 0.5), 0); if (i == 0) { r = c; } else if (k < 2) { r += c; } else if (k == 2) { r = min(r, c); } else { r = max(r, c); } }
  return select(r, r / f32(n), k == 0); }";
fn fold(cx: &mut Cx, t: &Arc<Tex>, axis: u32, how: usize, fin: bool) -> Img {
    let (w, h) = if axis == 0 { (t.w, 1) } else { (1, t.h) };
    pass(cx, FOLD, &[("axis_", axis as f32), ("how_", how as f32)], [Some(t), None, None, None, None], (w, h, TextureFormat::Rgba32Float), (0, 1), fin)
}
fn analyze(cx: &mut Cx) -> Res {
    let t = input(cx)?;
    let how = ["average", "sum", "minimum", "maximum"].iter().position(|m| *m == cx.m("find")).unwrap_or(0);
    Ok(Out::Image(match cx.m("over") { "each-column" => fold(cx, &t, 0, how, true)?, "each-row" => fold(cx, &t, 1, how, true)?, _ => { let a = fold(cx, &t, 0, how, false)?; fold(cx, &a, 1, how, true)? } }))
}
fn auto_level(cx: &mut Cx) -> Res {
    let t = input(cx)?; let d = target_size(cx);
    let a = fold(cx, &t, 0, 2, false)?; let lo = fold(cx, &a, 1, 2, false)?; let a = fold(cx, &t, 0, 3, false)?; let hi = fold(cx, &a, 1, 3, false)?;
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); var a = t1(uv).rgb; var b = t2(uv).rgb; if (p.each < 0.5) { a = vec3f(min(a.r, min(a.g, a.b))); b = vec3f(max(b.r, max(b.g, b.b))); } let r = select(vec3f(1.0), (c.rgb - a) / max(b - a, vec3f(1e-6)), b - a > vec3f(1e-6)); let o = p.low + r * (p.high - p.low); return vec4f(mix(c.rgb, select(c.rgb, o, b - a > vec3f(1e-6)), p.amount), c.a); }", &[], [Some(&t), Some(&lo), Some(&hi), None, None], d, (0, 1), true).map(Out::Image)
}

// ----- filters needing more than a fixed shader -----
fn numbers(s: &str) -> Vec<f32> { s.split(|c: char| c.is_whitespace() || c == ',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap_or(f32::NAN)).collect() }
fn convolve(cx: &mut Cx) -> Res {
    let t = input(cx)?;
    let rows: Vec<Vec<f32>> = if cx.s("table").is_empty() { cx.s("weights").split(['/', ';', '\n']).map(numbers).collect() } else { cx.refer_data("table").ok_or("'Weights from' is not a Data operator")?.grid().iter().map(|r| if r.len() == 1 { numbers(&r[0]) } else { r.iter().map(|c| c.trim().parse().unwrap_or(f32::NAN)).collect() }).collect() };
    let rows: Vec<Vec<f32>> = rows.into_iter().filter(|r| !r.is_empty()).collect();
    let (h, w) = (rows.len(), rows.iter().map(|r| r.len()).max().unwrap_or(0));
    if w == 0 { return Err("the weights are empty; write rows of numbers such as 0 -1 0 / -1 5 -1 / 0 -1 0".into()); }
    if w > 25 || h > 25 { return Err(format!("{w} x {h} weights are too many (at most 25 x 25)")); }
    if rows.iter().flatten().any(|v| !v.is_finite()) { return Err("every weight must be a number".into()); }
    let sum: f32 = rows.iter().flatten().sum();
    let k = if cx.b("normalize") && sum.abs() > 1e-6 { 1.0 / sum } else { 1.0 };
    let px: Vec<[f32; 4]> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| [rows[y].get(x).copied().unwrap_or(0.0) * k, 0.0, 0.0, 1.0]).collect();
    let kt = cx.e.gpu.upload_f32(w as u32, h as u32, &px); let d = target_size(cx);
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let n = vec2i(textureDimensions(in1)); var s = vec4f(0.0); for (var y = 0; y < n.y; y++) { for (var x = 0; x < n.x; x++) { let o = vec2f(vec2i(x - n.x / 2, n.y / 2 - y)) * p.spread; s += t0(uv + o * px()) * textureLoad(in1, vec2i(x, y), 0).r; } } let c = t0(uv); let r = vec4f(s.rgb + p.offset, select(c.a, s.a, p.withalpha > 0.5)); return mix(c, r, p.amount); }", &[], [Some(&t), Some(&kt), None, None, None], d, (0, 1), true).map(Out::Image)
}
fn morphology(cx: &mut Cx) -> Res {
    let r = cx.f("radius").clamp(0.0, 64.0); let two = matches!(cx.m("kind"), "open" | "close");
    let n = (r / 3.0).ceil().max(1.0) as u32;
    run_shader(cx, "fn px_(uv: vec2f) -> vec4f { let k = i32(p.kind); let half_ = u.pass_ < u.passes * 0.5; let grow = (k == 0) || (k == 2 && !half_) || (k == 3 && half_); let n = select(u.passes, u.passes * 0.5, k > 1); let s = clamp(p.radius, 0.0, 64.0) / n; var r = tp(uv); 
  for (var y = -3; y <= 3; y++) { for (var x = -3; x <= 3; x++) { let o = vec2f(f32(x), f32(y)); let far = select(max(abs(o.x), abs(o.y)) > s + 0.01, length(o) > s + 0.3, p.shape < 0.5); if (far) { continue; } let c = tp(uv + o * px()); if (grow) { r = max(r, c); } else { r = min(r, c); } } } return r; }", if two { n * 2 } else { n })
}
/// Distance to the edge of a shape, by jump flooding: rg holds the nearest filled pixel, ba the nearest empty one.
fn distance(cx: &mut Cx) -> Res {
    let t = input(cx)?; let (w, h, f) = target_size(cx); let d32 = (w, h, TextureFormat::Rgba32Float);
    let mut acc = pass(cx, "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let v = select(luma(c.rgb), c.a, p.channel > 0.5); let q = floor(vec2f(uv.x, 1.0 - uv.y) * u.res); let no = vec2f(-1.0); return select(vec4f(no, q), vec4f(q, no), v >= p.level); }", &[], [Some(&t), None, None, None, None], d32, (0, 1), false)?;
    let mut s = w.max(h).next_power_of_two() / 2;
    loop {
        s = s.max(1);
        acc = pass(cx, "fn px_(uv: vec2f) -> vec4f { let q = vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res); let m = vec2i(u.res); var a = vec2f(-1.0); var b = a; var da = 1e20; var db = 1e20;
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let o = q + vec2i(x, y) * i32(p.step_); if (any(o < vec2i(0)) || any(o >= m)) { continue; } let c = textureLoad(in0, o, 0);
    if (c.x >= 0.0) { let e = c.xy - vec2f(q); let l = dot(e, e); if (l < da) { da = l; a = c.xy; } } if (c.z >= 0.0) { let e = c.zw - vec2f(q); let l = dot(e, e); if (l < db) { db = l; b = c.zw; } } } } return vec4f(a, b); }", &[("step_", s as f32)], [Some(&acc), None, None, None, None], d32, (0, 1), false)?;
        if s == 1 { break; } s /= 2;
    }
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let q = floor(vec2f(uv.x, 1.0 - uv.y) * u.res); let c = textureLoad(in0, vec2i(q), 0); let far = 1e6; let o = select(far, length(c.xy - q), c.x >= 0.0); let i = select(far, length(c.zw - q), c.z >= 0.0); let r = max(p.range, 1e-3); let k = i32(p.show); var v = 0.0;
  if (k == 0) { v = clamp(1.0 - o / r, 0.0, 1.0); } else if (k == 1) { v = select(0.0, clamp(i / r, 0.0, 1.0), o < 0.5); } else if (k == 2) { v = clamp(0.5 + select(-o, i, o < 0.5) / r * 0.5, 0.0, 1.0); } else { v = min(select(o, -i, o < 0.5), 1e4); } return vec4f(vec3f(v), 1.0); }", &[], [Some(&acc), None, None, None, None], (w, h, f), (0, 1), true).map(Out::Image)
}
fn pack(cx: &mut Cx) -> Res {
    let t = input(cx)?; let un = cx.m("mode") == "unpack";
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let c = textureLoad(in0, vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res), 0); let r = p.hi - p.lo;
  if (p.mode > 0.5) { let b = floor(c.rgb * 255.0 + 0.5); return vec4f(vec3f((b.r * 65536.0 + b.g * 256.0 + b.b) / 16777215.0 * r + p.lo), 1.0); }
  var s = luma(c.rgb); if (p.channel > 0.5) { s = c[i32(p.channel) - 1]; } let v = u32(clamp((s - p.lo) / select(r, 1e-6, abs(r) < 1e-6), 0.0, 1.0) * 16777215.0);
  return vec4f(f32(v >> 16u), f32((v >> 8u) & 255u), f32(v & 255u), 255.0) / 255.0; }", &[], [Some(&t), None, None, None, None], (t.w, t.h, if un { TextureFormat::Rgba32Float } else { TextureFormat::Rgba8Unorm }), (0, 1), true).map(Out::Image)
}
/// Four one-line formulas. Everything the user types becomes the body of a small WGSL function.
fn expression(cx: &mut Cx) -> Res {
    let mut fns = String::new(); let mut lines = vec![];
    let args = "r: f32, g: f32, b: f32, a: f32, r2: f32, g2: f32, b2: f32, a2: f32, x: f32, y: f32, time: f32";
    for n in ["red", "green", "blue", "alpha"] {
        let e = cx.s(n); if e.trim().is_empty() { return Err(format!("{n}: write a formula, for example r * 2")); }
        if e.contains([';', '{', '}', '\n']) || e.contains("//") || e.contains("/*") { return Err(format!("{n}: write one formula, without ; {{ }} or comments")); }
        lines.push(n); fns += &format!("fn {n}_f({args}) -> f32 {{ return f32(\n{e}\n); }}\n");
    }
    let start = PRELUDE.lines().count() + param_block(cx).0.lines().count();
    let c = "(a.r, a.g, a.b, a.a, b.r, b.g, b.b, b.a, uv.x, uv.y, u.time)";
    let body = format!("{fns}fn px_(uv: vec2f) -> vec4f {{ let a = t0(uv); let b = t1(uv); return vec4f(red_f{c}, green_f{c}, blue_f{c}, alpha_f{c}); }}");
    run_shader(cx, &body, 1).map_err(|e| {
        // Each formula sits alone on the middle line of its three-line function.
        let at = e.split_once("wgsl:").and_then(|x| x.1.split(':').next()).and_then(|n| n.trim().parse::<usize>().ok()).and_then(|n| n.checked_sub(start + 1)).map(|n| n / 3);
        let why = e.lines().next().unwrap_or("").trim().trim_start_matches("Shader '' parsing error:").trim_start_matches("error:").trim().to_string();
        match at.and_then(|k| lines.get(k)) { Some(n) => format!("{n}: {why}"), None => e }
    })
}

// ----- layers -----
const PLACE: &str = "
// Where `uv` falls inside a layer covering `frac` of the picture; z is the coverage of its edge.
fn place(uv: vec2f, frac: vec2f, at: vec2f, ang: f32) -> vec3f { let a = vec2f(aspect(), 1.0); let f = max(abs(frac), vec2f(1e-5)); let q = rot((uv - 0.5 - at) * a, -radians(ang)) / a / f; let e = clamp((0.5 - abs(q)) * f * u.res + 0.5, vec2f(0.0), vec2f(1.0)); return vec3f(q + 0.5, e.x * e.y); }
fn fit(sz: vec2f, k: i32) -> vec2f { let f = sz / u.res; if (k == 0) { return f / max(f.x, f.y); } if (k == 1) { return f / min(f.x, f.y); } if (k == 2) { return vec2f(1.0); } return f; }
fn blend(a: vec4f, b: vec4f, k: i32) -> vec4f { if (k == 0) { return a + b * (1.0 - a.a); } if (k == 1) { return vec4f(a.rgb + b.rgb, max(a.a, b.a)); } let s = unpre(a).rgb; let d = unpre(b).rgb; var c = s * d; if (k == 3) { c = 1.0 - (1.0 - s) * (1.0 - d); } else if (k == 4) { c = max(s, d); } else if (k == 5) { c = min(s, d); } else if (k == 6) { c = abs(s - d); }
  return vec4f(c * a.a * b.a + a.rgb * (1.0 - b.a) + b.rgb * (1.0 - a.a), a.a + b.a - a.a * b.a); }
";
const BLENDS: &str = "over add multiply screen lighten darken difference";
fn layer(cx: &mut Cx) -> Res {
    let (a, b) = (input(cx)?, cx.img(1).cloned());
    let d = match &b { Some(b) => size_like(cx, (b.w, b.h)), None => target_size(cx) };
    pass(cx, &format!("{PLACE}fn px_(uv: vec2f) -> vec4f {{ let f = fit(u.size[0].xy, i32(p.fit_)) * vec2f(p.sx, p.sy) * p.scale; let j = vec2f(f32(p.alignx == 2.0) - f32(p.alignx == 1.0), f32(p.aligny == 1.0) - f32(p.aligny == 2.0)) * (1.0 - f) * 0.5; let q = place(uv, f, j + t_(), p.angle); return blend(t0(q.xy) * q.z * p.opacity, t1(uv), i32(p.operation)); }}"), &[], [Some(&a), b.as_deref(), None, None, None], d, (0, 1), true).map(Out::Image)
}
const LAYERS: usize = 8;
fn layer_mix(cx: &mut Cx) -> Res {
    let ins: Vec<(usize, Arc<Tex>)> = (0..LAYERS).filter_map(|i| cx.img(i).cloned().map(|t| (i, t))).collect();
    if ins.is_empty() { return Err("connect at least one image".into()); }
    let d = target_size(cx); let n = ins.len() as u32;
    let body = format!("{PLACE}fn px_(uv: vec2f) -> vec4f {{ let q = place(uv, fit(u.size[0].xy, i32(p.fit_)) * p.lay_scale, vec2f(p.lay_x, p.lay_y), p.lay_angle); let b = select(t1(uv), vec4f(p.bgr, p.bgg, p.bgb, 1.0) * p.bga, u.pass_ < 0.5); return blend(t0(q.xy) * q.z * p.lay_opacity, b, i32(p.lay_blend)); }}");
    let mut acc: Option<Arc<Tex>> = None;
    for (k, (i, t)) in ins.iter().rev().enumerate() {
        let g = |s: &str| cx.f(&format!("{s}{}", i + 1)); let bl = BLENDS.split(' ').position(|b| b == cx.m(&format!("blend{}", i + 1))).unwrap_or(0) as f32;
        let ex = [("lay_opacity", g("opacity")), ("lay_x", g("x")), ("lay_y", g("y")), ("lay_scale", g("scale")), ("lay_angle", g("angle")), ("lay_blend", bl)];
        acc = Some(pass(cx, &body, &ex, [Some(t), acc.as_deref(), None, None, None], d, (k as u32, n), k as u32 + 1 == n)?);
    }
    Ok(Out::Image(acc.unwrap()))
}

// ----- frame history -----
#[derive(Default)] struct Past { t: VecDeque<Arc<Tex>>, dim: (u32, u32), clear: f32 }
/// Record the current input, newest first, at the chosen share of its size.
fn remember(cx: &mut Cx, t: &Arc<Tex>, st: &mut Past) -> Result<(), String> {
    let n = cx.i("frames").clamp(2, 120) as usize; let q = match cx.m("quality") { "full" => 1, "quarter" => 4, _ => 2 };
    let dim = ((t.w / q).max(1), (t.h / q).max(1)); let clear = cx.f("clear");
    if st.dim != dim || st.clear != clear { *st = Past { dim, clear, ..Default::default() }; }
    let c = if st.t.len() >= n { st.t.truncate(n); st.t.pop_back() } else { None };
    let c = c.filter(|c| c.fmt == t.fmt).unwrap_or_else(|| Arc::new(cx.e.gpu.texture(dim.0, dim.1, t.fmt)));
    if q == 1 { cx.e.gpu.copy(t, &c); } else { let u = cx.uniform(); cx.e.gpu.pass(&format!("{PRELUDE}fn px_(uv: vec2f) -> vec4f {{ let d = 0.25 * px(); return (t0(uv + d) + t0(uv - d) + t0(uv + vec2f(d.x, -d.y)) + t0(uv + vec2f(-d.x, d.y))) * 0.25; }}{MAIN}"), &[], [Some(t), None, None, None, None], u, &c)?; }
    st.t.push_front(c); Ok(())
}
/// Combine every remembered frame, three per pass.
fn over_time(cx: &mut Cx, body: &str) -> Res {
    let t = input(cx)?; let map = cx.img(1).cloned();
    if cx.ty.ty == "time_displace" && cx.m("map") == "image" && map.is_none() { return Err("connect a delay map to input 2, or choose another Map".into()); }
    let mut st: Box<Past> = cx.take(); let r = remember(cx, &t, &mut st).and_then(|_| {
        let (w, h, f) = target_size(cx); let m = st.t.len(); let n = m.div_ceil(3); let mut acc: Option<Arc<Tex>> = None;
        for k in 0..n {
            let g = |i: usize| st.t.get(k * 3 + i).map(|a| &**a); let ex = [("first_", (k * 3) as f32), ("have_", m as f32)];
            let last = k + 1 == n; acc = Some(pass(cx, body, &ex, [map.as_deref(), g(0), g(1), g(2), acc.as_deref()], (w, h, if last { f } else { TextureFormat::Rgba16Float }), (k as u32, n as u32), last)?);
        }
        acc.map(Out::Image).ok_or_else(|| "nothing recorded yet".into())
    });
    cx.put(st); r
}
fn time_displace(cx: &mut Cx) -> Res { over_time(cx, "fn px_(uv: vec2f) -> vec4f { var m = uv.y; let k = i32(p.map); if (k == 1) { m = uv.x; } else if (k == 2) { m = length((uv - 0.5) * vec2f(aspect(), 1.0)) / length(vec2f(aspect(), 1.0) * 0.5); } else if (k == 3) { m = luma(t0(uv).rgb); } if (p.invert > 0.5) { m = 1.0 - m; }
  let d = min(clamp(m * p.amount, 0.0, 1.0) * (min(p.frames, 120.0) - 1.0), p.have_ - 1.0) - p.first_; let w = max(1.0 - abs(d - vec3f(0.0, 1.0, 2.0)), vec3f(0.0)); return select(vec4f(0.0), tp(uv), u.pass_ > 0.5) + t1(uv) * w.x + t2(uv) * w.y + t3(uv) * w.z; }") }
fn frame_blend(cx: &mut Cx) -> Res { over_time(cx, "fn px_(uv: vec2f) -> vec4f { let k = i32(p.kind); let n = p.have_ - p.first_; var r = tp(uv); let a = array<vec4f, 3>(t1(uv), t2(uv), t3(uv)); if (u.pass_ < 0.5) { r = select(a[0], vec4f(0.0), k == 0); }
  for (var i = 0; i < 3; i++) { if (f32(i) >= n) { break; } var c = a[0]; if (i == 1) { c = a[1]; } else if (i == 2) { c = a[2]; } if (k == 0) { r += c / p.have_; } else if (k == 1) { r = max(r, c); } else { r = min(r, c); } } return r; }") }

// ----- motion -----
#[derive(Default)] struct Motion { prev: Vec<Arc<Tex>>, flow: Option<Arc<Tex>> }
/// Coarse-to-fine Lucas-Kanade between the last two frames. Flow is kept in fractions of the picture.
fn optical_flow(cx: &mut Cx) -> Res {
    let t = input(cx)?; let f16 = TextureFormat::Rgba16Float;
    let w = match cx.m("quality") { "low" => 128, "high" => 512, _ => 256 }.min(t.w.max(8)); let h = ((w as f32 * t.h as f32 / t.w as f32) as u32).clamp(1, 1024);
    let mut st: Box<Motion> = cx.take();
    let r = (|| {
        let mut pyr: Vec<Arc<Tex>> = vec![]; let (mut a, mut b) = (w, h); let mut src = t.clone();
        loop {
            // The first level averages a patch of the source so that fine detail does not alias.
            src = pass(cx, "fn px_(uv: vec2f) -> vec4f { var s = 0.0; for (var y = 0; y < 4; y++) { for (var x = 0; x < 4; x++) { let c = t0(uv + (vec2f(f32(x), f32(y)) - 1.5) * 0.25 * px()).rgb; s += luma(clamp(c, vec3f(0.0), vec3f(8.0))); } } return vec4f(vec3f(s / 16.0), 1.0); }", &[], [Some(&src), None, None, None, None], (a, b, f16), (0, 1), false)?;
            pyr.push(src.clone()); if a.min(b) < 16 || pyr.len() == 6 { break; } a /= 2; b /= 2;
        }
        if st.prev.len() != pyr.len() || st.prev[0].w != pyr[0].w || st.prev[0].h != pyr[0].h { *st = Motion { prev: pyr.clone(), flow: None }; }
        let mut flow: Option<Arc<Tex>> = None;
        for (now, old) in pyr.iter().zip(&st.prev).rev() { for k in 0..3 {
            flow = Some(pass(cx, "fn l(q: vec2f) -> f32 { return t1(q).r; }
fn px_(uv: vec2f) -> vec4f { let d = px(); var f = vec2f(0.0); if (p.have_ > 0.5) { f = tp(uv).rg; if (u.pass_ < 0.5) { f = (f * 2.0 + tp(uv + vec2f(d.x, 0.0)).rg + tp(uv - vec2f(d.x, 0.0)).rg + tp(uv + vec2f(0.0, d.y)).rg + tp(uv - vec2f(0.0, d.y)).rg) / 6.0; } }
  var xx = 2e-4; var yy = 2e-4; var xy = 0.0; var b = vec2f(0.0);
  for (var y = -2; y <= 2; y++) { for (var x = -2; x <= 2; x++) { let o = vec2f(f32(x), f32(y)); let q = uv + o * d; if (any(q < vec2f(0.0)) || any(q > vec2f(1.0))) { continue; } let w = exp(-dot(o, o) * 0.2); let s = q - f; let g = vec2f(l(s + vec2f(d.x, 0.0)) - l(s - vec2f(d.x, 0.0)), l(s + vec2f(0.0, d.y)) - l(s - vec2f(0.0, d.y))) * 0.5; let e = l(s) - t0(q).r; xx += g.x * g.x * w; yy += g.y * g.y * w; xy += g.x * g.y * w; b += g * e * w; } }
  let det = max(xx * yy - xy * xy, 1e-12); let v = clamp(vec2f(yy * b.x - xy * b.y, xx * b.y - xy * b.x) / det, vec2f(-2.0), vec2f(2.0)); return vec4f(clamp(f + v * d, vec2f(-1.0), vec2f(1.0)), 0.0, 1.0); }", &[("have_", flow.is_some() as u8 as f32)], [Some(now), Some(old), None, None, flow.as_deref()], (now.w, now.h, f16), (k, 3), false)?);
        } }
        st.prev = pyr;
        let old = st.flow.take().or(flow.clone());
        let s = pass(cx, "fn px_(uv: vec2f) -> vec4f { return mix(t0(uv), t1(uv), clamp(p.steady, 0.0, 0.99)); }", &[], [flow.as_deref(), old.as_deref(), None, None, None], (w, h, f16), (0, 1), false)?;
        st.flow = Some(s.clone()); let d = target_size(cx);
        pass(cx, "fn px_(uv: vec2f) -> vec4f { let f = t0(uv).rg; let m = length(f * vec2f(aspect(), 1.0)); let v = f * p.strength * step(p.threshold, m); if (p.show > 0.5) { return vec4f(hsv2rgb(vec3f(atan2(v.y, v.x * aspect()) / TAU + 0.5, 1.0, clamp(length(v) * 4.0, 0.0, 1.0))), 1.0); } return vec4f(v + p.offset, 0.0, 1.0); }", &[], [Some(&s), None, None, None, None], d, (0, 1), true).map(Out::Image)
    })();
    cx.put(st); r
}

pub fn register(v: &mut Vec<OpDef>) {
    let (g, a, c, d, k, s) = ("Generate", "Adjust", "Combine", "Distort", "Key", "Source & Output");
    let ops = vec![
        def(I, "analyze_image", s, "Finds the average, sum, darkest or brightest value of a picture, or of each row or column.", analyze).ins(1, 1).menu("find", "Find", "average sum minimum maximum").menu("over", "Over", "whole each-row each-column"),
        def(I, "auto_level", a, "Stretches the picture so its darkest and brightest values fill the whole range.", auto_level).ins(1, 1).f("amount", "Amount", 1.0, 0.0, 1.0).f("low", "Output low", 0.0, 0.0, 1.0).f("high", "Output high", 1.0, 0.0, 1.0).tog("each", "Each colour separately", false).common(),
        sh("antialias", a, "Smooths jagged edges.", (1, 1), "fn l(q: vec2f) -> f32 { let c = t0(q); return luma(c.rgb) + c.a * 0.5; }
fn px_(uv: vec2f) -> vec4f { let d = px(); let c = t0(uv); let a = l(uv + vec2f(-d.x, d.y)); let b = l(uv + vec2f(0.0, d.y)); let e = l(uv + d); let f = l(uv - vec2f(d.x, 0.0)); let g = l(uv + vec2f(d.x, 0.0)); let h = l(uv - d); let i = l(uv - vec2f(0.0, d.y)); let j = l(uv + vec2f(d.x, -d.y)); let m = l(uv);
  let hi = max(m, max(max(b, i), max(f, g))); let lo = min(m, min(min(b, i), min(f, g))); if (hi - lo < max(p.threshold, 1e-4)) { return c; }
  let s = vec2f(e + 2.0 * g + j - a - 2.0 * f - h, a + 2.0 * b + e - h - 2.0 * i - j); let n = vec2f(-s.y, s.x) / max(length(s), 1e-5) * step(1e-5, length(s)) * d * p.reach;
  let r = (c * 2.0 + t0(uv + n * 0.5) + t0(uv - n * 0.5) + t0(uv + n) + t0(uv - n)) / 6.0; return mix(c, r, p.amount); }").f("amount", "Amount", 1.0, 0.0, 1.0).f("threshold", "Edge threshold", 0.05, 0.0, 0.5).f("reach", "Reach", 1.5, 0.5, 4.0),
        def(I, "convolve", a, "Filters with your own grid of weights, written here or taken from a table.", convolve).ins(1, 1).str("weights", "Weights", "0 -1 0 / -1 5 -1 / 0 -1 0").op("table", "Weights from").tog("normalize", "Normalize", false).f("spread", "Spacing", 1.0, 1.0, 8.0).f("offset", "Offset", 0.0, -1.0, 1.0).f("amount", "Amount", 1.0, 0.0, 1.0).tog("withalpha", "Filter alpha", false).common(),
        sh("rgb_to_hsv", a, "Stores hue, saturation and value in red, green and blue.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = unpre(t0(uv)); return vec4f(rgb2hsv(c.rgb), c.a); }"),
        sh("hsv_to_rgb", a, "Reads red, green and blue as hue, saturation and value, and makes the colour.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); return pre(vec4f(hsv2rgb(c.rgb), c.a)); }"),
        def(I, "expression_image", a, "Computes each channel with a one-line formula. Use r g b a, r2 g2 b2 a2 of input 2, x y (0 to 1), time and p.value0 to p.value3.", expression).ins(0, 2).always().str("red", "Red", "r").str("green", "Green", "g").str("blue", "Blue", "b").str("alpha", "Alpha", "1").vec("value", "Values", "0123", &[0.0], 0.0, 1.0).common(),
        sh("luma_level", a, "Levels applied to brightness only, keeping hue and saturation.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let q = unpre(t0(uv)); let l = max(luma(q.rgb), 0.0); var n = clamp((l - p.black) / max(p.white - p.black, 1e-5), 0.0, 1e4); n = pow(n, 1.0 / max(p.gamma, 1e-3)); n = max(((n - 0.5) * p.contrast + 0.5) * p.bright, 0.0); n = mix(n, max(1.0 - n, 0.0), p.invert); let k = select(vec3f(n), q.rgb * (n / max(l, 1e-5)), l > 1e-5); return pre(vec4f(k, q.a)); }").f("black", "Black level", 0.0, 0.0, 1.0).f("white", "White level", 1.0, 0.0, 1.0).f("gamma", "Gamma", 1.0, 0.1, 4.0).f("contrast", "Contrast", 1.0, 0.0, 4.0).f("bright", "Brightness", 1.0, 0.0, 4.0).f("invert", "Invert", 0.0, 0.0, 1.0),
        sh("luma_blur", a, "Blurs each spot by the brightness of input 2 (or of the picture itself), for focus effects.", (1, 2), "fn px_(uv: vec2f) -> vec4f { var m = t0(uv); if (u.size[1].z > 0.5) { m = t1(uv); } let r = clamp(mix(p.dark, p.light, clamp(luma(m.rgb), 0.0, 1.0)), 0.0, 200.0); if (r < 0.3) { return t0(uv); } var s = t0(uv); let j = hash3(vec3f(floor(uv * u.res), 3.0)).x * TAU * p.jitter; for (var i = 1; i < 72; i++) { let t = sqrt(f32(i) / 71.0) * r; let a = f32(i) * 2.3999632 + j; s += t0(uv + vec2f(cos(a), sin(a)) * t * px()); } return s / 72.0; }").f("dark", "Size where dark", 0.0, 0.0, 60.0).f("light", "Size where bright", 20.0, 0.0, 60.0).f("jitter", "Grain", 0.0, 0.0, 1.0),
        sh("color_grade", a, "Colour correction for shadows, midtones and highlights, with temperature and saturation.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let q = unpre(t0(uv)); var c = max(q.rgb, vec3f(0.0)); c *= vec3f(1.0 + p.temp * 0.3, 1.0 + p.green * 0.3, 1.0 - p.temp * 0.3); c = c * gain_() + lift_() * (1.0 - clamp(c, vec3f(0.0), vec3f(1.0))); c = pow(max(c, vec3f(0.0)), 1.0 / max(mid_(), vec3f(0.01))); let l = luma(c); return pre(vec4f(max(mix(vec3f(l), c, p.sat), vec3f(0.0)), q.a)); }").vec("lift", "Shadows", "rgb", &[0.0], -0.5, 0.5).vec("mid", "Midtones", "rgb", &[1.0], 0.2, 3.0).vec("gain", "Highlights", "rgb", &[1.0], 0.0, 3.0).f("temp", "Temperature", 0.0, -1.0, 1.0).f("green", "Green tint", 0.0, -1.0, 1.0).f("sat", "Saturation", 1.0, 0.0, 3.0),
        sh("median", a, "Removes specks by taking the middle value of each neighbourhood.", (1, 1), "fn px_(uv: vec2f) -> vec4f { var v = array<vec4f, 9>(); for (var i = 0; i < 9; i++) { v[i] = tp(uv + vec2f(f32(i % 3) - 1.0, f32(i / 3) - 1.0) * p.radius * px()); }
  for (var i = 0; i < 5; i++) { for (var j = i + 1; j < 9; j++) { let lo = min(v[i], v[j]); v[j] = max(v[i], v[j]); v[i] = lo; } } return mix(tp(uv), v[4], p.amount); }").f("radius", "Radius", 1.0, 0.5, 3.0).f("amount", "Amount", 1.0, 0.0, 1.0).passes(2),
        sh("denoise", a, "Smooths flat areas while keeping edges sharp.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let r = max(p.radius, 0.0) / 4.0; let k = 1.0 / (2.0 * max(p.tolerance * p.tolerance, 1e-6)); var s = c; var w = 1.0; for (var y = -4; y <= 4; y++) { for (var x = -4; x <= 4; x++) { let o = vec2f(f32(x), f32(y)); let q = t0(uv + o * r * px()); let e = q - c; let g = exp(-dot(o, o) * 0.12 - min(dot(e, e), 100.0) * k); s += q * g; w += g; } } return s / w; }").f("radius", "Radius", 4.0, 0.0, 20.0).f("tolerance", "Tolerance", 0.1, 0.01, 1.0),
        sh("oil_paint", a, "Painterly patches with crisp borders.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let n = i32(clamp(p.radius, 1.0, 10.0)); let c = f32((n + 1) * (n + 1)); var best = 1e20; var r = vec4f(0.0); for (var k = 0; k < 4; k++) { let g = vec2f(f32(k % 2) * 2.0 - 1.0, f32(k / 2) * 2.0 - 1.0); var m = vec4f(0.0); var q = 0.0; for (var y = 0; y <= n; y++) { for (var x = 0; x <= n; x++) { let s = t0(uv + g * vec2f(f32(x), f32(y)) * px()); m += s; q += dot(s.rgb, s.rgb); } } m /= c; let e = q / c - dot(m.rgb, m.rgb); if (e < best) { best = e; r = m; } } return r; }").int("radius", "Brush size", 5, 1, 10),
        def(I, "morphology", a, "Grows or shrinks bright areas, or cleans up small holes and specks.", morphology).ins(1, 1).menu("kind", "Do", "grow shrink open close").f("radius", "Radius", 4.0, 0.0, 64.0).menu("shape", "Shape", "round square").common(),
        def(I, "distance_image", a, "Measures how far each pixel is from the edge of a shape, for glows and outlines.", distance).ins(1, 1).menu("channel", "Shape from", "luminance alpha").f("level", "Threshold", 0.5, 0.0, 1.0).menu("show", "Show", "outside inside both pixels").f("range", "Range in pixels", 64.0, 1.0, 512.0).common(),
        sh("halftone", a, "Printed dots, in one ink or in four rotated colour screens.", (1, 1), "fn dots(uv: vec2f, deg: f32, ink: i32) -> f32 { let s = max(p.size, 2.0); let a = radians(deg + p.angle); let q = rot(uv * u.res, a) / s; let c = floor(q) + 0.5; let g = t0(clamp(rot(c * s, -a) / u.res, vec2f(0.0), vec2f(1.0))); let v = clamp(g.rgb + 1.0 - g.a, vec3f(0.0), vec3f(1.0)); let kk = 1.0 - max(v.r, max(v.g, v.b)); var t = 1.0 - luma(v); if (ink < 3) { t = (1.0 - v[max(ink, 0)] - kk) / max(1.0 - kk, 1e-4); } else if (ink == 3) { t = kk; } let r = sqrt(clamp(t, 0.0, 1.0)) * 0.72; let w = 0.75 / s; return (1.0 - smoothstep(r - w, r + w, length(q - c))) * step(0.004, t); }
fn px_(uv: vec2f) -> vec4f { if (p.inks < 0.5) { return mix(pre(paper_()), pre(ink_()), dots(uv, 45.0, 4)); } let k = dots(uv, 45.0, 3); let c = vec3f(dots(uv, 15.0, 0), dots(uv, 75.0, 1), dots(uv, 0.0, 2)); return vec4f(p.paperr, p.paperg, p.paperb, 1.0) * vec4f((1.0 - c) * (1.0 - k), 1.0); }").menu("inks", "Inks", "one four").f("size", "Dot spacing", 10.0, 2.0, 64.0).f("angle", "Rotate", 0.0, -90.0, 90.0).color("ink", "Ink", [0.05, 0.05, 0.08, 1.0]).color("paper", "Paper", [1.0, 0.98, 0.94, 1.0]),
        sh("dither", a, "Turns shades into fine patterns of two colours, or of a few colour steps.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let s = max(p.size, 1.0); let q = floor(vec2f(uv.x, 1.0 - uv.y) * u.res / s); let c = t0((vec2f(q.x, u.res.y / s - q.y) + vec2f(0.5, -0.5)) * s / u.res); var t = 0.0; let k = i32(p.pattern); let i = vec2u(q);
  if (k == 0) { var b = 0u; let x = i.x ^ i.y; for (var j = 0u; j < 3u; j++) { b |= (((x >> j) & 1u) << (5u - 2u * j)) | (((i.y >> j) & 1u) << (4u - 2u * j)); } t = (f32(b) + 0.5) / 64.0; } else if (k == 1) { t = hash3(vec3f(q, 7.0)).x; } else if (k == 2) { t = (f32((i.x + i.y) % 6u) + 0.5) / 6.0; } else { t = fract(52.9829189 * fract(dot(q, vec2f(0.06711056, 0.00583715)))); }
  if (p.colors < 0.5) { let l = clamp(luma(c.rgb) * p.bright, 0.0, 1.0); return mix(pre(dark_()), pre(light_()), step(t, l) * step(1e-4, l)); } let n = max(p.steps - 1.0, 1.0); return vec4f(floor(clamp(c.rgb * p.bright, vec3f(0.0), vec3f(1.0)) * n + min(t, 0.999)) / n, c.a); }").menu("pattern", "Pattern", "ordered noise lines fine").menu("colors", "Colors", "two steps").int("steps", "Steps", 3, 2, 16).f("size", "Pixel size", 2.0, 1.0, 16.0).f("bright", "Brightness", 1.0, 0.0, 4.0).color("dark", "Dark", [0.06, 0.06, 0.1, 1.0]).color("light", "Light", [0.9, 0.95, 0.85, 1.0]),
        sh("light_rays", a, "Beams spreading from a point through the bright parts.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = vec2f(p.cx, p.cy) + 0.5; let st = (uv - c) * p.length_ / 64.0; let j = hash3(vec3f(floor(uv * u.res), 1.0)).x; var s = vec3f(0.0); var w = 1.0; var n = 0.0; for (var i = 0; i < 64; i++) { let q = t0(uv - st * (f32(i) + j)); s += q.rgb * smoothstep(p.threshold, p.threshold + 0.15, max(q.r, max(q.g, q.b))) * w; n += w; w *= p.decay; } let b = t0(uv); let r = s / n * p.strength * vec3f(p.tintr, p.tintg, p.tintb); return vec4f(b.rgb * p.keep + r, max(b.a * p.keep, clamp(max(r.r, max(r.g, r.b)), 0.0, 1.0))); }").vec("c", "Center", "xy", &[0.0], -0.5, 0.5).f("length_", "Length", 0.6, 0.0, 1.0).f("decay", "Falloff", 0.97, 0.8, 1.0).f("threshold", "Threshold", 0.5, 0.0, 1.0).f("strength", "Strength", 1.5, 0.0, 8.0).f("keep", "Keep source", 1.0, 0.0, 1.0).color("tint", "Tint", [1.0; 4]),
        sh("drop_shadow", a, "A soft shadow behind anything with transparency.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let k = i32(u.pass_); if (k < 2) { var s = 0.0; var w = 0.0; let dir = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), k == 0); for (var i = -16; i <= 16; i++) { let g = exp(-f32(i * i) / 90.0); let q = uv + dir * f32(i) / 16.0 * p.blur * px(); if (all(clamp(q, vec2f(0.0), vec2f(1.0)) == q)) { s += tp(q).a * g; } w += g; } return vec4f(0.0, 0.0, 0.0, s / w); } let q = uv - vec2f(p.offx, p.offy); var a = tp(q).a * f32(all(clamp(q, vec2f(0.0), vec2f(1.0)) == q)); a = clamp(a * (1.0 + p.spread * 4.0), 0.0, 1.0); let c = t0(uv); let r = pre(color_()) * a * (1.0 - c.a); return r + c * f32(p.only < 0.5); }").vec("off", "Offset", "xy", &[0.02, -0.02], -0.2, 0.2).f("blur", "Softness", 12.0, 0.0, 100.0).f("spread", "Spread", 0.0, 0.0, 1.0).color("color", "Color", [0.0, 0.0, 0.0, 0.7]).tog("only", "Shadow only", false).passes(3),
        def(I, "pack_image", a, "Stores one precise channel in the colours of an 8-bit picture, and reads it back.", pack).ins(1, 1).menu("mode", "Mode", "pack unpack").menu("channel", "Channel", "luminance red green blue alpha").f("lo", "Range low", 0.0, -10.0, 10.0).f("hi", "Range high", 1.0, -10.0, 10.0),

        sh("voronoi_image", g, "Random cells: coloured, sampled from an input, or outlined.", (0, 1), "fn site(c: vec2f) -> vec2f { let h = hash3(vec3f(c, p.seed)); return vec2f(0.5) + (h.xy - 0.5) * p.jitter + sin(u.time * p.speed * (0.5 + h.z) + h.xy * TAU) * 0.2 * min(p.speed, 1.0); }
fn px_(uv: vec2f) -> vec4f { let a = vec2f(aspect(), 1.0); let n = max(p.count, 1.0); let q = (uv - 0.5) * a * n; let i = floor(q); let f = fract(q); var best = 1e9; var at = vec2f(0.0); var v = vec2f(0.0); for (var y = -2; y <= 2; y++) { for (var x = -2; x <= 2; x++) { let o = vec2f(f32(x), f32(y)); let r = o + site(i + o) - f; let l = dot(r, r); if (l < best) { best = l; at = o; v = r; } } }
  var e = 9.0; for (var y = -2; y <= 2; y++) { for (var x = -2; x <= 2; x++) { let o = at + vec2f(f32(x), f32(y)); let r = o + site(i + o) - f; let m = r - v; if (dot(m, m) > 1e-6) { e = min(e, dot((v + r) * 0.5, normalize(m))); } } }
  let h = hash3(vec3f(i + at, p.seed + 11.0)); var c = vec4f(hsv2rgb(vec3f(fract(p.hue + (h.x - 0.5) * p.vary), p.sat, 0.45 + 0.55 * h.y)), 1.0); let k = i32(p.fill); if (k == 1) { c = t0((i + f + v) / n / a + 0.5); } else if (k == 2) { c = vec4f(vec3f(sqrt(best)), 1.0); } else if (k == 3) { c = vec4f(vec3f(e * 2.0), 1.0); }
  let w = n / u.res.y; let b = pre(line_()) * (1.0 - smoothstep(p.border - w, p.border + w, e)) * step(1e-4, p.border); return b + c * (1.0 - b.a); }").menu("fill", "Fill", "colors image distance edges").f("count", "Cells", 8.0, 1.0, 64.0).f("jitter", "Irregularity", 1.0, 0.0, 1.0).f("speed", "Speed", 0.0, 0.0, 4.0).f("seed", "Seed", 1.0, 0.0, 100.0).f("hue", "Hue", 0.55, 0.0, 1.0).f("vary", "Hue variety", 0.3, 0.0, 1.0).f("sat", "Saturation", 0.6, 0.0, 1.0).f("border", "Border width", 0.04, 0.0, 0.5).color("line", "Border", [0.03, 0.03, 0.05, 1.0]),

        def(I, "layer", c, "Places input 1 on top of input 2, fitted, moved, turned and blended.", layer).ins(1, 2).menu("fit_", "Fit", "inside fill stretch original").menu("alignx", "Align across", "center left right").menu("aligny", "Align up", "center top bottom").vec("t", "Translate", "xy", &[0.0], -1.0, 1.0).f("angle", "Rotate", 0.0, -180.0, 180.0).vec("s", "Scale", "xy", &[1.0], 0.0, 4.0).f("scale", "Uniform scale", 1.0, 0.0, 4.0).menu("operation", "Operation", BLENDS).f("opacity", "Opacity", 1.0, 0.0, 1.0).common(),
        { let mut o = def(I, "layer_mix", c, "Mixes up to eight images, each with its own opacity, place and blending. The first input is on top.", layer_mix).ins(1, LAYERS).menu("fit_", "Fit", "inside fill stretch original").color("bg", "Background", [0.0; 4]);
          for (i, pg) in ["Layer 1", "Layer 2", "Layer 3", "Layer 4", "Layer 5", "Layer 6", "Layer 7", "Layer 8"].into_iter().enumerate() { let n = |s: &str| format!("{s}{}", i + 1); o = o.page(pg).f(&n("opacity"), "Opacity", 1.0, 0.0, 1.0).f(&n("x"), "X", 0.0, -1.0, 1.0).f(&n("y"), "Y", 0.0, -1.0, 1.0).f(&n("scale"), "Scale", 1.0, 0.0, 4.0).f(&n("angle"), "Rotate", 0.0, -180.0, 180.0).menu(&n("blend"), "Blend", BLENDS); } o.common() },
        def(I, "time_displace", c, "Shows different moments in different places: each spot is delayed by a map or a slope.", time_displace).ins(1, 2).always().menu("map", "Delay by", "vertical horizontal radial image").int("frames", "Frames kept", 30, 2, 120).f("amount", "Amount", 1.0, 0.0, 1.0).tog("invert", "Invert", false).menu("quality", "Memory", "half full quarter").pulse("clear", "Forget frames").common(),
        def(I, "frame_blend", c, "Averages the last frames, or keeps their brightest or darkest values.", frame_blend).ins(1, 1).always().menu("kind", "Keep", "average brightest darkest").int("frames", "Frames kept", 8, 2, 120).menu("quality", "Memory", "half full quarter").pulse("clear", "Forget frames").common(),

        sh("glitch", d, "Shifted blocks, split colours and dropped lines that change over time.", (1, 1), "fn h(a: f32, b: f32) -> vec3f { return hash3(vec3f(a, b, p.seed * 13.0)); }
fn px_(uv: vec2f) -> vec4f { let t = floor(u.time * max(p.rate, 0.0)); var q = uv; for (var i = 1; i <= 3; i++) { let k = h(floor(uv.y * p.blocks * f32(i) * 0.7), t + f32(i) * 100.0); q.x += (k.x - 0.5) * p.shift * step(k.y, p.amount * 0.5); } let s = p.split * p.amount * (h(t, 5.0).x + 0.2); let a = t0x(q + vec2f(s, 0.0), 2.0); let b = t0x(q, 2.0); let c = t0x(q - vec2f(s, 0.0), 2.0); let n = h(floor(uv.y * u.res.y * 0.5), t + 900.0); let g = step(n.x, p.lines * p.amount * 0.2); return vec4f(mix(vec3f(a.r, b.g, c.b), vec3f(n.y) * b.a, g), max(b.a, max(a.a, c.a))); }").f("amount", "Amount", 0.5, 0.0, 1.0).f("shift", "Block shift", 0.2, 0.0, 1.0).f("blocks", "Blocks", 12.0, 1.0, 80.0).f("split", "Color split", 0.02, 0.0, 0.2).f("lines", "Broken lines", 0.2, 0.0, 1.0).f("rate", "Changes per second", 8.0, 0.0, 60.0).f("seed", "Seed", 1.0, 0.0, 100.0),
        sh("seamless", d, "Blends the borders so the picture repeats without a visible seam.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let e = min(uv, 1.0 - uv); let w = max(p.width, 1e-3); let m = 1.0 - smoothstep(vec2f(0.0), vec2f(w), e); let sx = vec2f(fract(uv.x + 0.5), uv.y); let sy = vec2f(uv.x, fract(uv.y + 0.5)); let a = mix(t0(uv), t0(sx), m.x); let b = mix(t0(sy), t0(fract(uv + 0.5)), m.x); return mix(a, b, m.y); }").f("width", "Blend width", 0.2, 0.01, 0.5),
        sh("point_transform_image", d, "Moves, turns and scales positions stored as x, y, z in red, green and blue.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); var q = c.rgb * s_() * p.scale; let a = radians(r_()); let yz = rot(q.yz, a.x); q = vec3f(q.x, yz); let zx = rot(q.zx, a.y); q = vec3f(zx.y, q.y, zx.x); let xy = rot(q.xy, a.z); q = vec3f(xy, q.z); if (p.normals < 0.5) { q += t_(); } else { q = q / max(length(q), 1e-6); } return vec4f(select(c.rgb, q, c.a > 0.0 || p.empty > 0.5), c.a); }").xf().tog("normals", "Directions, not positions", false).tog("empty", "Also where alpha is 0", false),

        sh("rgb_key", k, "Selects or removes pixels whose red, green and blue lie inside chosen ranges.", (1, 2), "fn px_(uv: vec2f) -> vec4f { let s = t0(uv); let c = unpre(s).rgb; let w = max(p.soft, 1e-4); let m = smoothstep(low_() - w, low_(), c) * (1.0 - smoothstep(high_(), high_() + w, c)); var k = m.r * m.g * m.b; if (p.keep < 0.5) { k = 1.0 - k; } if (p.show > 0.5) { return vec4f(vec3f(k), 1.0); } let o = s * k; return o + t1(uv) * (1.0 - o.a); }").vec("low", "Low", "rgb", &[0.0, 0.5, 0.0], 0.0, 1.0).vec("high", "High", "rgb", &[0.4, 1.0, 0.4], 0.0, 1.0).f("soft", "Softness", 0.05, 0.0, 0.5).menu("keep", "Inside range", "remove keep").tog("show", "Show matte", false),
        def(I, "remove_background", k, "Cuts out whatever stands in front of a still background. Clear the view, press Learn, then step in. Or connect a picture of the empty background to input 2.", remove_background).ins(1, 2).always().pulse("learn", "Learn background").pulse("forget", "Forget").int("frames", "Frames to learn", 30, 1, 240).f("threshold", "Threshold", 0.1, 0.0, 1.0).f("edge", "Edge softness", 0.08, 0.0, 0.5).f("smooth_", "Smoothing", 5.0, 0.0, 40.0).f("shadows", "Ignore shadows", 0.4, 0.0, 1.0).f("adapt", "Follow light changes", 0.0, 0.0, 1.0).menu("show", "Show", "cutout mask").tog("invert", "Keep background instead", false).common(),
        def(I, "optical_flow", k, "Measures how the picture moves between frames: red is sideways, green is up. Feed it to Displace.", optical_flow).ins(1, 1).always().menu("quality", "Detail", "medium low high").f("strength", "Strength", 10.0, 0.0, 50.0).f("threshold", "Ignore below", 0.0005, 0.0, 0.02).f("steady", "Smoothing", 0.3, 0.0, 0.95).f("offset", "Offset", 0.5, 0.0, 1.0).menu("show", "Show", "vectors colors").common(),
    ];
    for o in ops { v.push(if o.shader.is_empty() { o } else { o.common() }); }
    cpu::register(v); scene::register(v);
}

// ----- background removal -----
#[derive(Default)] struct Plate { back: Option<Arc<Tex>>, seen: u32, learn: Option<f32>, forget: Option<f32>, left: u32 }
/// Difference from a learned empty background. Without one on input 2, *Learn* averages the next frames of the picture.
fn remove_background(cx: &mut Cx) -> Res {
    let t = input(cx)?; let clean = cx.img(1).cloned(); let mut st: Box<Plate> = cx.take(); let f16 = TextureFormat::Rgba16Float;
    let (learn, forget) = (cx.f("learn"), cx.f("forget"));
    if st.forget.replace(forget).is_some_and(|o| o != forget) || st.back.as_ref().is_some_and(|b| (b.w, b.h) != (t.w, t.h)) { st.back = None; st.left = 0; }
    if st.learn.replace(learn).is_some_and(|o| o != learn) { st.left = cx.i("frames").clamp(1, 240) as u32; st.seen = 0; }
    let r = (|| {
        if clean.is_none() && st.left > 0 {
            let k = 1.0 / (st.seen + 1) as f32; let old = st.back.clone().filter(|_| st.seen > 0);
            st.back = Some(pass(cx, "fn px_(uv: vec2f) -> vec4f { return vec4f(mix(t1(uv).rgb, t0(uv).rgb, p.part_), 1.0); }", &[("part_", k)], [Some(&t), old.as_deref(), None, None, None], (t.w, t.h, f16), (0, 1), false)?); st.seen += 1; st.left -= 1;
        } else if clean.is_none() && cx.f("adapt") > 0.0 && let Some(b) = st.back.clone() {
            // Follow slow changes of light, but only where nothing stands in front.
            let k = 1.0 - (-cx.e.dt * cx.f("adapt")).exp();
            st.back = Some(pass(cx, &format!("{DIFFERENT}fn px_(uv: vec2f) -> vec4f {{ let b = t1(uv); let d = different(t0(uv).rgb, b.rgb); return vec4f(mix(b.rgb, t0(uv).rgb, p.part_ * (1.0 - smoothstep(p.threshold * 0.5, p.threshold, d))), 1.0); }}"), &[("part_", k)], [Some(&t), Some(&b), None, None, None], (t.w, t.h, f16), (0, 1), false)?);
        }
        let Some(b) = clean.clone().or_else(|| st.back.clone()) else { cx.info("no background yet: clear the view and press Learn".into()); return Ok(Out::Image(t.clone())) };
        cx.info(if clean.is_some() { "background from input 2".into() } else if st.left > 0 { format!("learning: {} frames left", st.left) } else { "background learned".to_string() });
        let ins = |m: Option<&Arc<Tex>>| [Some(t.clone()), Some(b.clone()), m.cloned()]; let mut m: Option<Arc<Tex>> = None;
        for k in 0..3u32 { let i = ins(None); m = Some(pass(cx, &format!("{DIFFERENT}{MASK}"), &[], [i[0].as_deref(), i[1].as_deref(), None, None, m.as_deref()], (t.w, t.h, f16), (k, 3), false)?); }
        let i = ins(m.as_ref()); let d = target_size(cx);
        pass(cx, "fn px_(uv: vec2f) -> vec4f { var k = smoothstep(p.threshold, p.threshold + p.edge + 0.001, t2(uv).r); if (p.invert > 0.5) { k = 1.0 - k; } if (p.show > 0.5) { return vec4f(k, k, k, 1.0); } return t0(uv) * k; }", &[], [i[0].as_deref(), i[1].as_deref(), i[2].as_deref(), None, None], d, (0, 1), true).map(Out::Image)
    })();
    cx.put(st); r
}
/// Colour counts more than brightness, so that soft shadows stay part of the background.
const DIFFERENT: &str = "fn different(a: vec3f, b: vec3f) -> f32 { let x = clamp(a, vec3f(0.0), vec3f(8.0)); let y = clamp(b, vec3f(0.0), vec3f(8.0)); let la = luma(x); let lb = luma(y); return length((x - la) - (y - lb)) * 1.6 + abs(la - lb) * (1.0 - 0.8 * p.shadows); }
";
/// Three passes: difference, then a blur along each axis.
const MASK: &str = "fn px_(uv: vec2f) -> vec4f { let k = i32(u.pass_); if (k == 0) { return vec4f(different(t0(uv).rgb, t1(uv).rgb), 0.0, 0.0, 1.0); } let dir = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), k == 1); var s = 0.0; var w = 0.0; for (var i = -8; i <= 8; i++) { let x = f32(i) / 8.0; let g = exp(-x * x * 3.0); s += tp(clamp(uv + dir * x * p.smooth_ * px(), vec2f(0.0), vec2f(1.0))).r * g; w += g; } return vec4f(s / w, 0.0, 0.0, 1.0); }";

#[cfg(test)]
mod tests {
    use crate::{data::*, engine::*, gpu::Gpu, graph::*, ops};
    pub fn eng() -> Engine { let mut e = Engine::new(Gpu::headless().expect("GPU")); e.offline = true; e }
    pub fn add(e: &mut Engine, ty: &str, set: &[(&str, f64)], ins: &[NodeId]) -> NodeId {
        let id = e.g.create(ROOT, ty, None, [0.0; 2]).unwrap(); for (k, v) in set { assert!(e.g.nodes.get_mut(&id).unwrap().set(k, Value::Num(*v)), "{ty}.{k}"); }
        for (i, s) in ins.iter().enumerate() { e.g.connect(*s, 0, id, i).unwrap(); } id
    }
    pub fn text(e: &mut Engine, id: NodeId, k: &str, v: &str) { let p = e.g.nodes.get_mut(&id).unwrap().param_mut(k).unwrap(); if let Kind::Menu(o) = &p.def.kind { assert!(o.iter().any(|x| x == v), "{k}: {v}"); } p.value = Value::Str(v.into()); }
    pub fn look(e: &mut Engine, id: NodeId) -> Out { e.step(1.0 / 60.0); let o = e.output(id, 0); e.finish(); o }
    pub fn pixels(e: &mut Engine, id: NodeId) -> Vec<[f32; 4]> { let o = look(e, id); assert_eq!(e.error(id), None); let Out::Image(t) = o else { panic!("no image") }; e.gpu.read(&t).unwrap() }
    const SM: [(&str, f64); 2] = [("resw", 32.0), ("resh", 32.0)];
    fn flat(e: &mut Engine, r: f64, g: f64, b: f64, a: f64) -> NodeId { add(e, "constant_image", &[("colorr", r), ("colorg", g), ("colorb", b), ("colora", a), SM[0], SM[1]], &[]) }
    fn ramp(e: &mut Engine) -> NodeId { let i = add(e, "expression_image", &SM, &[]); for (k, v) in [("red", "x"), ("green", "y"), ("blue", "0")] { text(e, i, k, v); } i }
    fn near(a: [f32; 4], b: [f32; 4], t: f32) { assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= t), "{a:?} is not {b:?}"); }

    #[test] fn all_new_operators_survive() {
        let mut e = eng(); let mut nan = vec![[f32::NAN, f32::INFINITY, -1e30, 1.0]; 64]; nan[9] = [0.5; 4];
        let old = ["select_image", "null_image"];
        for d in ops::all().iter().skip_while(|d| d.ty != "analyze_image").take_while(|d| d.ty != "line_material") {
            let id = add(&mut e, d.ty, &[], &[]); look(&mut e, id);
            if d.in_family.is_some() || d.max_in == 0 || d.family != Family::Image || old.contains(&d.ty) { continue; }
            // Hostile pixels: not numbers, infinite, enormous.
            let s = add(&mut e, "script_image", &[], &[]); look(&mut e, s); let t = e.gpu.upload_f32(8, 8, &nan); let r = e.rt.get_mut(&s).unwrap(); r.out = Out::Image(std::sync::Arc::new(t)); r.ver += 1;
            e.g.nodes.get_mut(&s).unwrap().bypass = true; let n = add(&mut e, "null_image", &[], &[s]); e.g.connect(n, 0, id, 0).unwrap(); look(&mut e, id);
            let c = flat(&mut e, 0.5, 0.2, 0.1, 1.0); for i in 0..d.max_in { e.g.connect(c, 0, id, i).unwrap(); } for _ in 0..3 { look(&mut e, id); }
            for x in [id, s, n, c] { e.g.delete(x); }
        }
    }
    #[test] fn analysis() {
        let mut e = eng(); let r = ramp(&mut e); let a = add(&mut e, "analyze_image", &[], &[r]);
        near(pixels(&mut e, a)[0], [0.5, 0.5, 0.0, 1.0], 1e-3); text(&mut e, a, "find", "maximum"); near(pixels(&mut e, a)[0], [31.5 / 32.0, 31.5 / 32.0, 0.0, 1.0], 1e-3);
        text(&mut e, a, "find", "sum"); near(pixels(&mut e, a)[0], [512.0, 512.0, 0.0, 1024.0], 0.5); text(&mut e, a, "find", "minimum"); text(&mut e, a, "over", "each-row"); let p = pixels(&mut e, a); assert_eq!(p.len(), 32); near(p[0], [0.5 / 32.0, 31.5 / 32.0, 0.0, 1.0], 1e-3);
        text(&mut e, a, "over", "each-column"); let p = pixels(&mut e, a); near(p[31], [31.5 / 32.0, 0.5 / 32.0, 0.0, 1.0], 1e-3);
        let l = add(&mut e, "level", &[("low", 0.4), ("high", 0.6)], &[r]); let k = add(&mut e, "auto_level", &[("each", 1.0)], &[l]); let p = pixels(&mut e, k); near(p[0], [0.0, 1.0, 0.4, 1.0], 0.01); near(p[1023], [1.0, 0.0, 0.4, 1.0], 0.01);
    }
    #[test] fn colour_maths() {
        let mut e = eng(); let c = flat(&mut e, 0.2, 0.6, 0.4, 1.0); let h = add(&mut e, "rgb_to_hsv", &[], &[c]); near(pixels(&mut e, h)[5], [0.4167, 0.6667, 0.6, 1.0], 2e-3); let b = add(&mut e, "hsv_to_rgb", &[], &[h]); near(pixels(&mut e, b)[5], [0.2, 0.6, 0.4, 1.0], 3e-3);
        let l = add(&mut e, "luma_level", &[("bright", 0.5)], &[c]); near(pixels(&mut e, l)[5], [0.1, 0.3, 0.2, 1.0], 2e-3);
        let g = add(&mut e, "color_grade", &[], &[c]); near(pixels(&mut e, g)[5], [0.2, 0.6, 0.4, 1.0], 2e-3);
        let k = add(&mut e, "rgb_key", &[], &[c]); near(pixels(&mut e, k)[5], [0.0; 4], 1e-3); text(&mut e, k, "keep", "keep"); near(pixels(&mut e, k)[5], [0.2, 0.6, 0.4, 1.0], 2e-3);
        let x = add(&mut e, "expression_image", &[("value0", 0.25)], &[c, h]); for (n, v) in [("red", "r * 2"), ("green", "max(g2, 0.1)"), ("blue", "p.value0"), ("alpha", "a")] { text(&mut e, x, n, v); } near(pixels(&mut e, x)[5], [0.4, 0.6667, 0.25, 1.0], 2e-3);
        text(&mut e, x, "blue", "nope + 1"); look(&mut e, x); assert!(e.error(x).unwrap().starts_with("blue:"), "{:?}", e.error(x)); text(&mut e, x, "blue", "1; }"); look(&mut e, x); assert!(e.error(x).is_some());
        let r = ramp(&mut e); let q = add(&mut e, "pack_image", &[], &[r]); text(&mut e, q, "channel", "red"); let w = add(&mut e, "pack_image", &[], &[q]); text(&mut e, w, "mode", "unpack"); let (a, b) = (pixels(&mut e, r), pixels(&mut e, w)); for (a, b) in a.iter().zip(&b) { assert!((a[0] - b[0]).abs() < 1e-6, "{a:?} {b:?}"); }
        let p = add(&mut e, "point_transform_image", &[("tx", 1.0), ("rz", 90.0), ("scale", 2.0)], &[c]); near(pixels(&mut e, p)[0], [1.0 - 1.2, 0.4, 0.8, 1.0], 5e-3);
        let m = ops::matrix(glam::Vec3::X, glam::Vec3::new(20.0, 40.0, 70.0), glam::Vec3::ONE).transform_point3(glam::Vec3::new(0.2, 0.6, 0.4)); let p = add(&mut e, "point_transform_image", &[("tx", 1.0), ("rx", 20.0), ("ry", 40.0), ("rz", 70.0)], &[c]); near(pixels(&mut e, p)[0], [m.x, m.y, m.z, 1.0], 3e-3);
    }
    #[test] fn filters() {
        let mut e = eng(); let r = ramp(&mut e); let src = pixels(&mut e, r);
        let c = add(&mut e, "convolve", &[], &[r]); text(&mut e, c, "weights", "0 0 0 / 0 0 1 / 0 0 0"); let p = pixels(&mut e, c); near(p[5 * 32 + 7], src[5 * 32 + 8], 1e-3); text(&mut e, c, "weights", "0 1 0 / 0 0 0 / 0 0 0"); let p = pixels(&mut e, c); near(p[5 * 32 + 7], src[4 * 32 + 7], 1e-3); text(&mut e, c, "weights", "1 x"); look(&mut e, c); assert!(e.error(c).is_some());
        // A lone bright pixel: median removes it, grow makes a disc, open removes it.
        let s = add(&mut e, "script_image", &[], &[]); e.g.nodes.get_mut(&s).unwrap().text = "def cook(inputs):\n    return [[1 if x == 16 and y == 16 else 0 for x in range(33)] for y in range(33)]".into();
        let lit = |p: &[[f32; 4]]| p.iter().filter(|p| p[0] > 0.5).count();
        let m = add(&mut e, "median", &[], &[s]); assert_eq!(lit(&pixels(&mut e, m)), 0);
        let g = add(&mut e, "morphology", &[("radius", 6.0)], &[s]); let p = pixels(&mut e, g); assert!((90..=140).contains(&lit(&p)), "{}", lit(&p)); assert!(p[16 * 33 + 10][0] > 0.5 && p[16 * 33 + 8][0] < 0.5);
        let k = add(&mut e, "morphology", &[("radius", 6.0)], &[g]); text(&mut e, k, "kind", "shrink"); let n = lit(&pixels(&mut e, k)); assert!((1..=5).contains(&n), "{n}"); let o = add(&mut e, "morphology", &[("radius", 2.0)], &[s]); text(&mut e, o, "kind", "open"); assert_eq!(lit(&pixels(&mut e, o)), 0); text(&mut e, o, "kind", "close"); assert_eq!(lit(&pixels(&mut e, o)), 1);
        let d = add(&mut e, "distance_image", &[], &[s]); text(&mut e, d, "show", "pixels"); let p = pixels(&mut e, d); for (x, y) in [(0usize, 0usize), (16, 3), (30, 20), (16, 17)] { let w = ((x as f32 - 16.0).powi(2) + (y as f32 - 16.0).powi(2)).sqrt(); assert!((p[y * 33 + x][0] - w).abs() < 0.02, "{} {w}", p[y * 33 + x][0]); } assert_eq!(p[16 * 33 + 16][0], -1.0);
        // Flat pictures pass through every smoothing filter unchanged.
        let c = flat(&mut e, 0.3, 0.5, 0.7, 1.0); for ty in ["antialias", "luma_blur", "denoise", "oil_paint", "median", "morphology", "seamless", "convolve"] { let n = add(&mut e, ty, &[], &[c]); near(pixels(&mut e, n)[16 * 32 + 16], [0.3, 0.5, 0.7, 1.0], 4e-3); }
        let n = add(&mut e, "auto_level", &[("each", 1.0)], &[c]); near(pixels(&mut e, n)[9], [0.3, 0.5, 0.7, 1.0], 4e-3);
        let q = add(&mut e, "seamless", &[], &[r]); let p = pixels(&mut e, q); assert!((p[16 * 32][0] - p[16 * 32 + 31][0]).abs() < 0.08, "{:?} {:?}", p[16 * 32], p[16 * 32 + 31]);
        let g = flat(&mut e, 0.5, 0.5, 0.5, 1.0); let d = add(&mut e, "dither", &[("size", 1.0), ("darkr", 0.0), ("lightr", 1.0)], &[g]); let p = pixels(&mut e, d); let n = lit(&p); assert_eq!(n, 512); let h = add(&mut e, "halftone", &[("inkr", 0.0), ("size", 8.0)], &[g]); let p = pixels(&mut e, h); let m = p.iter().map(|p| p[0]).sum::<f32>() / 1024.0; assert!((0.2..0.7).contains(&m), "{m}");
    }
    #[test] fn layers() {
        let mut e = eng(); let red = add(&mut e, "constant_image", &[("colorg", 0.0), ("colorb", 0.0), ("resw", 16.0), ("resh", 32.0)], &[]); let blue = add(&mut e, "constant_image", &[("colorr", 0.0), ("colorg", 0.0), ("resw", 64.0), ("resh", 32.0)], &[]);
        let l = add(&mut e, "layer", &[], &[red, blue]); let p = pixels(&mut e, l); assert_eq!(p.len(), 64 * 32); assert_eq!(p.iter().filter(|p| p[0] > 0.9).count(), 16 * 32); near(p[32], [1.0, 0.0, 0.0, 1.0], 0.0); near(p[2], [0.0, 0.0, 1.0, 1.0], 0.0);
        text(&mut e, l, "alignx", "left"); near(pixels(&mut e, l)[2], [1.0, 0.0, 0.0, 1.0], 1e-3); text(&mut e, l, "fit_", "fill"); assert!(pixels(&mut e, l).iter().all(|p| p[0] > 0.9));
        let m = add(&mut e, "layer_mix", &[("scale1", 0.5), ("opacity1", 0.5), ("x1", 0.25), ("resw", 32.0), ("resh", 32.0)], &[red, blue]); text(&mut e, m, "res", "custom"); text(&mut e, m, "fit_", "stretch"); let p = pixels(&mut e, m); near(p[16 * 32 + 24], [0.5, 0.0, 0.5, 1.0], 2e-3); near(p[16 * 32 + 4], [0.0, 0.0, 1.0, 1.0], 1e-3);
        let t = flat(&mut e, 1.0, 1.0, 1.0, 0.0); let s = add(&mut e, "drop_shadow", &[], &[t]); near(pixels(&mut e, s)[40], [0.0; 4], 1e-4);
    }
    #[test] fn history() {
        let mut e = eng(); let x = add(&mut e, "expression_image", &SM, &[]); let t = add(&mut e, "time_displace", &[("frames", 9.0)], &[x]); let b = add(&mut e, "frame_blend", &[("frames", 4.0)], &[x]); for n in [t, b] { text(&mut e, n, "quality", "full"); }
        let mut last = vec![]; for k in 0..12 { text(&mut e, x, "red", &format!("{k}.0")); e.step(1.0 / 60.0); last = [t, b].map(|n| { let Out::Image(t) = e.output(n, 0) else { panic!("{:?}", e.error(n)) }; e.gpu.read(&t).unwrap() }).to_vec(); e.finish(); }
        // Frame 11 at the bottom, eight frames older at the top.
        assert!((last[0][31 * 32][0] - 10.875).abs() < 0.02 && (last[0][0][0] - 3.125).abs() < 0.02, "{} {}", last[0][31 * 32][0], last[0][0][0]); assert!((last[1][7][0] - 9.5).abs() < 0.01, "{}", last[1][7][0]);
        text(&mut e, b, "kind", "darkest"); assert!((pixels(&mut e, b)[0][0] - 9.0).abs() < 0.01);
    }
    #[test] fn background_removal() {
        let mut e = eng(); let wall = ramp(&mut e); let man = add(&mut e, "circle_image", &[("resw", 32.0), ("resh", 32.0)], &[]); let c = add(&mut e, "composite", &[("opacity", 1.0)], &[man, wall]); let cam = add(&mut e, "switch_image", &[], &[wall, c]);
        let k = add(&mut e, "remove_background", &[("frames", 3.0), ("smooth_", 0.0)], &[cam]); let p = pixels(&mut e, k); assert!(p[0][3] > 0.99, "everything shows before learning"); e.pulse(k, "learn"); for _ in 0..4 { pixels(&mut e, k); }
        let p = pixels(&mut e, k); assert!(p.iter().all(|p| p[3] < 0.01), "an empty room is cut away"); e.g.nodes.get_mut(&cam).unwrap().set("index", Value::Num(1.0));
        let p = pixels(&mut e, k); near(p[16 * 32 + 16], [1.0; 4], 0.01); assert!(p[33][3] < 0.01); text(&mut e, k, "show", "mask"); near(pixels(&mut e, k)[33], [0.0, 0.0, 0.0, 1.0], 0.01); text(&mut e, k, "show", "cutout");
        e.pulse(k, "forget"); assert!(pixels(&mut e, k)[33][3] > 0.99); e.g.connect(wall, 0, k, 1).unwrap(); let p = pixels(&mut e, k); assert!(p[33][3] < 0.01 && p[16 * 32 + 16][3] > 0.99, "a clean picture on input 2 works too");
    }
    #[test] fn flow_measures_a_shift() {
        let mut e = eng(); let n = add(&mut e, "noise_image", &[("speed", 0.0), ("resw", 256.0), ("resh", 256.0)], &[]); let t = add(&mut e, "transform_image", &[], &[n]); text(&mut e, t, "extend", "mirror"); let f = add(&mut e, "optical_flow", &[("strength", 1.0), ("steady", 0.0), ("offset", 0.0), ("threshold", 0.0)], &[t]);
        near(pixels(&mut e, f)[128 * 256 + 128], [0.0, 0.0, 0.0, 1.0], 1e-4); for (k, v) in [("tx", 0.03), ("ty", -0.02)] { e.g.nodes.get_mut(&t).unwrap().set(k, Value::Num(v)); }
        let p = pixels(&mut e, f); let mut v: Vec<[f32; 2]> = (60..200).flat_map(|y| (60..200).map(move |x| (x, y))).map(|(x, y)| [p[y * 256 + x][0], p[y * 256 + x][1]]).collect(); let mut mid = |k: usize| { v.sort_by(|a, b| a[k].total_cmp(&b[k])); v[v.len() / 2][k] }; let (x, y) = (mid(0), mid(1)); assert!((x - 0.03).abs() < 0.004 && (y + 0.02).abs() < 0.004, "{x} {y}");
    }
    #[test] fn panoramas() {
        let mut e = eng(); let cols = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 0.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]]; let f: Vec<NodeId> = cols.iter().map(|c| flat(&mut e, c[0], c[1], c[2], 1.0)).collect();
        let c = add(&mut e, "cube_map", &[], &f); let p = pixels(&mut e, c); assert_eq!(p.len(), 128 * 64); let at = |p: &[[f32; 4]], w: usize, h: usize, u: f32, v: f32| p[((1.0 - v) * h as f32) as usize * w + (u * w as f32) as usize]; let rgb = |i: usize| [cols[i][0] as f32, cols[i][1] as f32, cols[i][2] as f32, 1.0];
        for (i, u, v) in [(0, 0.75, 0.5), (1, 0.25, 0.5), (2, 0.5, 0.98), (3, 0.5, 0.02), (4, 0.5, 0.5), (5, 0.99, 0.5)] { near(at(&p, 128, 64, u, v), rgb(i), 1e-3); }
        // Through an unfolded cube and back gives the same panorama.
        for k in ["cube-cross", "cube-strip"] { let a = add(&mut e, "cube_map", &[], &f); text(&mut e, a, "layout_", k); let b = add(&mut e, "projection", &[("resw", 128.0), ("resh", 64.0)], &[a]); text(&mut e, b, "source", k); text(&mut e, b, "into", "panorama"); text(&mut e, b, "res", "custom"); let q = pixels(&mut e, b); let bad = p.iter().zip(&q).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| (a - b).abs() > 0.02)).count(); assert!(bad < 40, "{k}: {bad}"); }
        // Every projection survives a round trip where it can see.
        let r = ramp(&mut e); let r = { let b = add(&mut e, "fit_image", &[("resw", 256.0), ("resh", 128.0)], &[r]); text(&mut e, b, "res", "custom"); text(&mut e, b, "mode_", "stretch"); b }; let src = pixels(&mut e, r);
        for (k, fov) in [("fisheye", 180.0), ("view", 100.0), ("mirror-ball", 90.0)] { let a = add(&mut e, "projection", &[("fovout", fov), ("resw", 256.0), ("resh", 256.0)], &[r]); text(&mut e, a, "into", k); text(&mut e, a, "res", "custom"); let b = add(&mut e, "projection", &[("fovin", fov), ("resw", 256.0), ("resh", 128.0)], &[a]); text(&mut e, b, "source", k); text(&mut e, b, "into", "panorama"); text(&mut e, b, "res", "custom"); let q = pixels(&mut e, b); near(at(&q, 256, 128, 0.55, 0.6), at(&src, 256, 128, 0.55, 0.6), 0.015); }
        let t = add(&mut e, "projection", &[("yaw", 90.0)], &[c]); near(at(&pixels(&mut e, t), 128, 64, 0.5, 0.5), rgb(0), 1e-3); let t = add(&mut e, "projection", &[("pitch", 90.0)], &[c]); near(at(&pixels(&mut e, t), 128, 64, 0.5, 0.5), rgb(2), 1e-3);
    }
    #[test] fn scenes() {
        let mut e = eng();
        e.run(ROOT, "r=op('/')\ng=r.create('geometry','geometry1')\ng.create('box','b')\nc=r.create('camera','camera1',tz=5)\nv=r.create('render','r',resw=64,resh=64)").unwrap_or_else(|x| panic!("{x}"));
        let r = e.g.resolve(ROOT, "r").unwrap(); let base = pixels(&mut e, r); let mid = 32 * 64 + 32; assert!(base[mid][3] > 0.9 && base[0][3] == 0.0);
        let d = add(&mut e, "depth_image", &[("units", 1.0)], &[]); text(&mut e, d, "render", "r"); let p = pixels(&mut e, d); assert!((p[mid][0] - 4.5).abs() < 0.02 && p[0][0] == 1000.0, "{:?}", p[mid]); e.g.nodes.get_mut(&d).unwrap().set("units", Value::Num(0.0)); let p = pixels(&mut e, d); assert!(p[mid][0] < 0.01 && p[0][0] == 1.0, "{:?}", p[mid]);
        let q = add(&mut e, "render_pass", &[], &[]); text(&mut e, q, "render", "r"); assert_eq!(pixels(&mut e, q)[mid], base[mid]); text(&mut e, q, "output", "normal"); near(pixels(&mut e, q)[mid], [0.5, 0.5, 1.0, 1.0], 2e-3); text(&mut e, q, "output", "same"); text(&mut e, q, "geometry", "nothing*"); assert_eq!(pixels(&mut e, q)[mid][3], 0.0);
        text(&mut e, q, "geometry", ""); let m = add(&mut e, "depth_material", &[("start", 4.0), ("end", 5.0)], &[]); text(&mut e, q, "material", "depth_material1"); near(pixels(&mut e, q)[mid], [0.5, 0.5, 0.5, 1.0], 0.02); let _ = m;
        let l = add(&mut e, "line_material", &[], &[]); text(&mut e, q, "material", "line_material1"); let n = pixels(&mut e, q).iter().filter(|p| p[3] > 0.3).count(); assert!(n > 60 && n < 1500, "{n}"); e.g.nodes.get_mut(&l).unwrap().set("dashes", Value::Num(6.0)); let k = pixels(&mut e, q).iter().filter(|p| p[3] > 0.3).count(); assert!(k < n * 3 / 4 && k > n / 4, "{k} of {n}");
        // A wall behind the box is hidden by a holdout box, whatever the drawing order.
        e.run(ROOT, "w=op('/').create('geometry','geometry2',tz=-3,scale=8)\nw.create('box','b')\nop('/').create('holdout_material','h')").unwrap(); let far = pixels(&mut e, r)[0]; assert!(far[3] > 0.9);
        for g in ["geometry1", "geometry2"] { let i = e.g.resolve(ROOT, g).unwrap(); text(&mut e, i, "material", if g == "geometry1" { "h" } else { "" }); } e.g.nodes.get_mut(&e.g.resolve(ROOT, "geometry2").unwrap()).unwrap().set("tz", Value::Num(-9.0));
        let p = pixels(&mut e, r); assert_eq!(p[mid], [0.0; 4]); assert!(p[8 * 64 + 8][3] > 0.9, "{:?}", p[8 * 64 + 8]);
        // Panorama: the box sits straight ahead, and nothing behind.
        e.g.delete(e.g.resolve(ROOT, "geometry2").unwrap()); let i = e.g.resolve(ROOT, "geometry1").unwrap(); text(&mut e, i, "material", ""); let p = add(&mut e, "render_panorama", &[("face", 64.0)], &[]); text(&mut e, p, "render", "r"); let q = pixels(&mut e, p); assert_eq!(q.len(), 256 * 128); assert!(q[64 * 256 + 128][3] > 0.9 && q[64 * 256 + 2][3] == 0.0 && q[64 * 256 + 64][3] == 0.0);
        text(&mut e, p, "render", "camera1"); look(&mut e, p); assert!(e.error(p).unwrap().contains("not a Render"));
    }
    #[test] fn occlusion_darkens_corners() {
        let mut e = eng();
        e.run(ROOT, "r=op('/')\ng=r.create('geometry','geometry1',scale=4,sy=0.05,ty=-0.6)\ng.create('box','b')\nh=r.create('geometry','geometry2')\nh.create('box','b')\nc=r.create('camera','camera1',tz=5,ty=2.5,rx=-26)\nv=r.create('render','r',resw=128,resh=128)").unwrap();
        let s = add(&mut e, "ssao", &[], &[]); text(&mut e, s, "render", "r"); let p = pixels(&mut e, s); assert_eq!(p.len(), 128 * 128); assert_eq!(p[0][0], 1.0); let dark = p.iter().map(|p| p[0]).fold(1.0, f32::min); assert!(dark < 0.75, "{dark}"); let open = p.iter().filter(|p| p[0] > 0.93).count(); assert!(open > p.len() / 2, "{open}");
        let r = e.g.resolve(ROOT, "r").unwrap(); let c = pixels(&mut e, r); e.g.connect(r, 0, s, 0).unwrap(); let q = pixels(&mut e, s); assert!(q.iter().zip(&c).all(|(a, b)| a[0] <= b[0] + 1e-3 && a[3] == b[3]));
    }
    #[test] fn mesh_straight_to_picture() {
        let mut e = eng(); let b = e.g.create(ROOT, "box", None, [0.0; 2]).unwrap(); let r = add(&mut e, "render_simple", &[("resw", 64.0), ("resh", 32.0)], &[b]); let p = pixels(&mut e, r); assert_eq!(p.len(), 64 * 32); assert!(p[16 * 64 + 32][3] > 0.9 && p[0][3] == 0.0); for x in 0..64 { assert_eq!(p[x][3], 0.0, "the mesh fits"); }
        add(&mut e, "depth_material", &[("nearg", 0.0), ("start", 100.0), ("end", 101.0)], &[]); text(&mut e, r, "material", "depth_material1"); near(pixels(&mut e, r)[16 * 64 + 32], [1.0, 0.0, 1.0, 1.0], 1e-3);
    }
    #[test] fn materials_travel_through_components() {
        let mut e = eng(); let m = add(&mut e, "flat", &[("colorg", 0.0)], &[]); let n = add(&mut e, "null_material", &[], &[m]); let c = e.g.collapse(&[n]).unwrap(); assert_eq!(e.g.max_inputs(c), 1); e.g.create(c, "out_material", None, [900.0, 0.0]).unwrap(); let o = e.g.ports(c, "out")[0]; e.g.connect(n, 0, o, 0).unwrap();
        assert_eq!(e.g.out_family(c, 0), Some(Family::Material)); let Out::Material(k) = look(&mut e, c) else { panic!("{:?}", e.error(o)) }; assert_eq!(k.color.y, 0.0);
    }
}
