//! Things that flow: smoke, a water surface and wet paint.
use super::*;

// ----- smoke -----
/// The two wandering jets used when no picture is connected. `emit` gives a colour and, in alpha, how strongly it enters.
const JETS: &str = "
fn jet(q: vec2f, k: f32) -> f32 { let s = k * 2.0 - 1.0; let c = vec2f(aspect() * 0.5 + s * (min(aspect(), 1.6) * 0.27 + 0.03 * sin(p.clock_ * 0.7 + k * 2.0)), 0.07); let d = (q * vec2f(aspect(), 1.0) - c) / 0.04; return exp(-dot(d, d)); }
fn emit(q: vec2f, s: vec4f) -> vec4f { if (p.own_ < 0.5) { return vec4f(pure(s), power(s)); } let a = jet(q, 0.0); let b = jet(q, 1.0); return vec4f((firstc() * a + secondc() * b) / max(a + b, 1e-4), clamp(a + b, 0.0, 1.0)); }
fn firstc() -> vec3f { return vec3f(p.firstr, p.firstg, p.firstb); }
fn secondc() -> vec3f { return vec3f(p.secondr, p.secondg, p.secondb); }
";
/// Velocity in picture heights per second in rg, pressure in b, divergence in a.
const AIR: &str = "
fn vel(q: vec2f) -> vec2f { return tp(q).xy; }
fn curl(q: vec2f) -> f32 { let d = px(); return (vel(q + vec2f(d.x, 0.0)).y - vel(q - vec2f(d.x, 0.0)).y - vel(q + vec2f(0.0, d.y)).x + vel(q - vec2f(0.0, d.y)).x) * 0.5; }
fn hill(q: vec2f) -> f32 { return perlin(vec3f(q * 5.0, p.clock_ * 0.6)); }
fn px_(uv: vec2f) -> vec4f { let d = px(); let dt = p.dt_; let sq = vec2f(aspect(), 1.0); var v = tp(uv - vel(uv) / sq * dt).xy * exp(-dt * 0.35);
  let ink = t0(uv).a; v.y += p.rise * ink * dt * 1.6;
  let w = curl(uv); let g = vec2f(abs(curl(uv + vec2f(d.x, 0.0))) - abs(curl(uv - vec2f(d.x, 0.0))), abs(curl(uv + vec2f(0.0, d.y))) - abs(curl(uv - vec2f(0.0, d.y)))); let n = g / (length(g) + 1e-4); v += vec2f(n.y, -n.x) * w * p.swirl * dt * 14.0;
  if (p.rough > 0.0) { let q = uv * sq; let h = hill(q); v += vec2f(hill(q + vec2f(0.0, 0.02)) - h, h - hill(q + vec2f(0.02, 0.0))) / 0.02 * p.rough * dt * 1.1 * min(ink * 2.0, 1.0); }
  let s = ok(t1(uv)); let e = emit(uv, s);
  if (p.own_ > 0.5) { let a = jet(uv, 0.0) - jet(uv, 1.0); v += (vec2f(a * (0.95 + 0.4 * sin(p.clock_ * 0.9)) + e.a * 0.45 * sin(p.clock_ * 2.3), e.a * 0.85) - v * e.a) * min(dt * 16.0, 1.0); }
  v += vec2f(p.pushx, p.pushy) * e.a * dt * 5.0;
  // A moving outline drags the air along: how fast it moves follows from how the brightness changes on a slope.
  if (p.first_ > 0.5 && p.own_ < 0.5) { let now = power(s); let was = power(ok(t3(uv))); let k = d * 1.5; let gr = vec2f(power(ok(t1(uv + vec2f(k.x, 0.0)))) - power(ok(t1(uv - vec2f(k.x, 0.0)))), power(ok(t1(uv + vec2f(0.0, k.y)))) - power(ok(t1(uv - vec2f(0.0, k.y))))) / (2.0 * k.y);
    let m = -(now - was) / p.span_ * gr / (dot(gr, gr) + 4.0); v += clamp(m, vec2f(-3.0), vec2f(3.0)) * p.stir * clamp(abs(now - was) * 6.0, 0.0, 1.0); }
  let wall = select(0.0, smoothstep(0.3, 0.7, power(ok(t2(uv)))), p.walls_ > 0.5);
  return within(vec4f(v * (1.0 - wall), tp(uv).b, 0.0), 4.0); }";
const NEAR: &str = "
fn nb(i: vec2i, o: vec2i, c: vec4f) -> vec4f { let j = i + o; if (all(j >= vec2i(0)) && all(j < vec2i(u.res))) { return textureLoad(prev, j, 0); } if (p.edges < 0.5) { return vec4f(-c.xy, c.zw); } return vec4f(c.xy, 0.0, 0.0); }
";
const DIVERGE: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i); let d = 0.5 * (nb(i, vec2i(1, 0), c).x - nb(i, vec2i(-1, 0), c).x + nb(i, vec2i(0, -1), c).y - nb(i, vec2i(0, 1), c).y); return vec4f(c.xyz, d); }";
const PRESS: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i); return vec4f(c.xy, clamp((nb(i, vec2i(1, 0), c).z + nb(i, vec2i(-1, 0), c).z + nb(i, vec2i(0, 1), c).z + nb(i, vec2i(0, -1), c).z - c.w) * 0.25, -100.0, 100.0), c.w); }";
const RELEASE: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i); return within(vec4f(c.xy - 0.5 * vec2f(nb(i, vec2i(1, 0), c).z - nb(i, vec2i(-1, 0), c).z, nb(i, vec2i(0, -1), c).z - nb(i, vec2i(0, 1), c).z), c.z, 0.0), 100.0); }";
/// The dye rides on the air. A cubic lookup, held between its neighbours, keeps fine threads that plain sampling would blur away.
const DYE: &str = "
fn cubic(q: vec2f) -> vec4f { let x = q * u.res - 0.5; let f = fract(x); let b = (floor(x) + 0.5) * px(); let d = px(); let w0 = f * (-0.5 + f * (1.0 - 0.5 * f)); let w1 = 1.0 + f * f * (-2.5 + 1.5 * f); let w2 = f * (0.5 + f * (2.0 - 1.5 * f)); let w3 = f * f * (-0.5 + 0.5 * f); let m = w1 + w2; let c = b + d * w2 / m; let a = b - d; let e = b + 2.0 * d;
  let r = tp(vec2f(c.x, a.y)) * m.x * w0.y + tp(vec2f(a.x, c.y)) * w0.x * m.y + tp(c) * m.x * m.y + tp(vec2f(e.x, c.y)) * w3.x * m.y + tp(vec2f(c.x, e.y)) * m.x * w3.y; let k = m.x * w0.y + w0.x * m.y + m.x * m.y + w3.x * m.y + m.x * w3.y;
  let n0 = tp(b); let n1 = tp(b + vec2f(d.x, 0.0)); let n2 = tp(b + vec2f(0.0, d.y)); let n3 = tp(b + d); return clamp(r / k, min(min(n0, n1), min(n2, n3)), max(max(n0, n1), max(n2, n3))); }
fn px_(uv: vec2f) -> vec4f { let dt = p.dt_; let q = uv - t0(uv).xy / vec2f(aspect(), 1.0) * dt; var c = cubic(q); if (p.edges > 0.5 && (any(q < vec2f(0.0)) || any(q > vec2f(1.0)))) { c = vec4f(0.0); } c *= exp(-dt * 3.0 / max(p.life, 0.05));
  let e = emit(uv, ok(t1(uv))); let k = e.a * (1.0 - exp(-dt * p.amount * 8.0)); c = c * (1.0 - k) + vec4f(e.rgb, 1.0) * k; if (p.walls_ > 0.5) { c *= 1.0 - smoothstep(0.3, 0.7, power(ok(t2(uv)))); } return ok(c); }";
fn smoke(cx: &mut Cx) -> Res {
    tame(cx); let (src, wall) = (cx.img(0).cloned(), cx.img(1).cloned()); let lines = match cx.m("detail") { "low" => 270, "high" => 1080, _ => 540 }; let sizes = [grid(cx, 180), grid(cx, lines)];
    world(cx, &sizes, true, |cx, st, _| {
        let n = st.ticks(cx, 60.0, 4); let air = format!("{JETS}{AIR}"); let dye = format!("{JETS}{DYE}"); let [d, r] = [DIVERGE, RELEASE].map(|b| format!("{NEAR}{b}")); let press = format!("{NEAR}{PRESS}");
        for k in 0..n {
            let had = st.seen.is_some(); let ex = [("dt_", 1.0 / 60.0), ("clock_", (st.clock % 10_000.0) as f32), ("own_", src.is_none() as u8 as f32), ("walls_", wall.is_some() as u8 as f32), ("first_", (k == 0 && had) as u8 as f32), ("span_", span(cx).max(1.0 / 240.0))];
            let [a, c] = &mut st.f[..] else { unreachable!() };
            a.step(cx, &air, &ex, [Some(&c.now), src.as_deref(), wall.as_deref(), st.seen.as_deref()], (k, n))?; a.step(cx, &d, &ex, [None; 4], (0, 1))?;
            for i in 0..18 { a.step(cx, &press, &ex, [None; 4], (i, 18))?; } a.step(cx, &r, &ex, [None; 4], (0, 1))?;
            c.step(cx, &dye, &ex, [Some(&a.now), src.as_deref(), wall.as_deref(), None], (k, n))?;
        }
        if n > 0 { st.see(cx, src.as_ref()); }
        show(cx, "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let k = p.bright; return vec4f(c.rgb * k, clamp(c.a * max(k, 1.0), 0.0, 1.0)); }", &[], [Some(&st.f[1].now), None, None, None])
    })
}

// ----- water -----
/// Height in r, its speed in g. Heights are in picture heights.
const WAVES: &str = "
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i).xy; let e = at(i + vec2i(1, 0)).xy + at(i - vec2i(1, 0)).xy + at(i + vec2i(0, 1)).xy + at(i - vec2i(0, 1)).xy; let g = at(i + vec2i(1, 1)).xy + at(i - vec2i(1, 1)).xy + at(i + vec2i(1, -1)).xy + at(i + vec2i(-1, 1)).xy; let lap = (4.0 * e + g - 20.0 * c) / 6.0;
  let dt = p.dt_; let sq = vec2f(aspect(), 1.0); var h = c.x; var v = c.y + p.k_ * p.k_ * dt * lap.x + lap.y * 0.02;
  if (p.has_ > 0.5) { let now = power(ok(t0(uv))); var f = now * 0.8; if (p.beat > 0.0) { f *= sin(p.clock_ * TAU * p.beat) * 1.5; } v -= f * p.push * dt; if (u.pass_ < 0.5 && p.first_ > 0.5) { v -= (now - power(ok(t1(uv)))) * p.push * 0.12; } }
  if (u.pass_ < 0.5) { for (var k = 0; k < 8; k++) { let d = hash3(vec3f(p.seed_, f32(k), 5.0)); if (d.z > p.rain * p.span_ / 8.0) { continue; } let o = hash3(vec3f(p.seed_, f32(k), 9.0)); let q = length((uv - d.xy) * sq) / (p.drop * (0.6 + 0.8 * o.x)); v -= (1.0 - q * q) * exp(-q * q) * 1.1 * (0.5 + o.y); } }
  var loss = p.calm; if (p.edges > 0.5) { let m = min(min(uv.x, 1.0 - uv.x) * sq.x, min(uv.y, 1.0 - uv.y)); let k = clamp(1.0 - m / 0.08, 0.0, 1.0); loss += k * k * 40.0; }
  v *= exp(-dt * loss); h = (h + v * dt) * exp(-dt * (0.15 + loss * 0.1)); return within(vec4f(h, v, 0.0, 1.0), 2.0); }";
const WATER: &str = "
fn hgt(q: vec2f) -> f32 { return t0(q).r; }
fn px_(uv: vec2f) -> vec4f { let n = u.size[0].xy; let d = 1.0 / n; let c = hgt(uv); let r = hgt(uv + vec2f(d.x, 0.0)); let l = hgt(uv - vec2f(d.x, 0.0)); let t = hgt(uv + vec2f(0.0, d.y)); let b = hgt(uv - vec2f(0.0, d.y));
  if (p.show > 1.5) { return vec4f(clamp(vec2f(r - l, t - b) * n.y * p.relief * 0.5, vec2f(-4.0), vec2f(4.0)), 0.0, 1.0); } if (p.show > 0.5) { return vec4f(vec3f(0.5 + c * 12.0 * p.relief), 1.0); }
  let s = vec2f(r - l, t - b) * 0.5 * n.y * p.relief; let bend = (r + l + t + b - 4.0 * c) * n.y * n.y * p.relief; let q = uv - s * p.depth * 0.12 / vec2f(aspect(), 1.0); let light = clamp(1.0 - bend * p.depth * 0.022, 0.35, 3.0);
  var col = mix(vec3f(p.deepr, p.deepg, p.deepb), vec3f(p.shallowr, p.shallowg, p.shallowb), clamp(0.45 + perlin(vec3f(q * vec2f(aspect(), 1.0) * 1.7, 3.0)) * 0.5 + c * 8.0, 0.0, 1.0)); if (p.floor_ > 0.5) { let f = ok(t1(mirror(q))); col = f.rgb * mix(vec3f(1.0), vec3f(p.shallowr, p.shallowg, p.shallowb), 0.25); }
  let m = normalize(vec3f(-s, 1.0)); let a = radians(p.lightdir); let lamp = normalize(vec3f(cos(a) * 0.6, sin(a) * 0.6, 1.0)); let half_ = normalize(lamp + vec3f(0.0, 0.0, 1.0)); let spec = pow(max(dot(m, half_), 0.0), 180.0); let sky = pow(1.0 - m.z, 1.5) * (0.6 + 0.4 * m.y);
  return vec4f(col * mix(1.0, light, 0.8) + vec3f(0.75, 0.9, 1.0) * (spec * p.shine + sky * p.shine * 0.35), 1.0); }";
fn water(cx: &mut Cx) -> Res {
    tame(cx); let (src, floor) = (cx.img(0).cloned(), cx.img(1).cloned()); let lines = match cx.m("detail") { "low" => 160, "high" => 480, _ => 280 }; let g = grid(cx, lines);
    world(cx, &[g], true, |cx, st, _| {
        // Waves may cross about half a cell per step. Where that would take too many steps they slow down instead of blowing up.
        let (dt, k) = (span(cx), cx.f("speed") * g.1 as f32); let n = ((dt * k / 0.55).ceil() as u32).clamp(1, 40); let sub = (dt / n as f32).min(0.55 / k.max(1e-3)); let seed = st.seed();
        if dt > 0.0 { for i in 0..n {
            let ex = [("dt_", sub), ("k_", k), ("span_", dt), ("clock_", (st.clock % 3600.0) as f32), ("seed_", seed), ("has_", src.is_some() as u8 as f32), ("first_", st.seen.is_some() as u8 as f32)];
            st.f[0].step(cx, WAVES, &ex, [src.as_deref(), st.seen.as_deref(), None, None], (i, n))?;
        } st.see(cx, src.as_ref()); }
        show(cx, WATER, &[("floor_", floor.is_some() as u8 as f32)], [Some(&st.f[0].now), floor.as_deref(), None, None])
    })
}

// ----- wet paint -----
/// Wet layer: pigment (as what it absorbs) in rgb, water in a. Dry layer: pigment in rgb, height of the paper in a.
const PAINT: &str = "
fn settle(c: vec4f) -> vec3f { if (c.a < 0.003) { return c.rgb; } return c.rgb * (1.0 - exp(-p.dt_ * (0.25 + 2.5 * max(1.0 - c.a * 4.0, 0.0)))); }
";
const DRY: &str = "
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i); if (p.fresh_ > 0.5) { let q = vec2f(i); return vec4f(0.0, 0.0, 0.0, clamp(0.5 + 0.45 * perlin(vec3f(q * 0.31, 1.0)) + 0.5 * perlin(vec3f(q * 0.07, 7.0)), 0.0, 1.0)); }
  let w = textureLoad(in0, i, 0); let fade = select(1.0, exp(-p.dt_ * 3.0 / max(p.keep, 0.1)), p.keep > 0.0); return vec4f(min((c.rgb + settle(w)) * fade, vec3f(6.0)), c.a); }";
const WET: &str = "
// The share of the water in `a` that moves on to `b`. A dry neighbour holds it back until there is enough, which gives a blot its firm rim.
fn share(a: vec4f, b: vec4f, ha: f32, hb: f32) -> f32 { if (a.a < 1e-3 || (b.a < 0.02 && a.a < (0.03 + 0.3 * hb) * (0.25 + p.rim))) { return 0.0; } return clamp((a.a - b.a + (ha - hb) * p.fibre * 0.25) / a.a, 0.0, 1.0) * p.flow_; }
// Where the water falls away steeply, at the rim, paint drifts outwards a little faster than the water. It gathers there, because it cannot go on.
fn drift(a: vec4f, b: vec4f, s: f32) -> f32 { return min(s + p.rim * 0.05 * clamp((a.a - b.a) * 2.5 / max(a.a, 1e-3) - 0.4, 0.0, 1.0) * f32(b.a > 0.02), 0.25); }
fn hg(i: vec2i) -> f32 { return textureLoad(in0, clamp(i, vec2i(0), vec2i(u.res) - 1), 0).a; }
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i); let h = hg(i); let own = vec4f(c.rgb - settle(c), c.a); var r = own; var lone = 0.0; let m = vec2i(u.res);
  for (var k = 0; k < 4; k++) { let o = i + select(select(vec2i(0, 1), vec2i(0, -1), k == 1), select(vec2i(1, 0), vec2i(-1, 0), k == 3), k > 1); if (any(o < vec2i(0)) || any(o >= m)) { continue; } let b = textureLoad(prev, o, 0); let g = hg(o); let sb = share(b, c, g, h); let sc = share(c, b, h, g); r += vec4f((b.rgb - settle(b)) * drift(b, c, sb), b.a * sb) - vec4f(own.rgb * drift(c, b, sc), own.a * sc); lone += f32(b.a < 0.02) * 0.25; }
  r.a = max(r.a - p.dt_ * (0.06 + 0.25 * lone + r.a * 0.3) * 1.6 / max(p.wet, 0.1), 0.0);
  let sq = vec2f(aspect(), 1.0); var ink = vec4f(0.0);
  if (p.own_ < 0.5) { let s = ok(t1(uv)); ink = vec4f(pure(s), power(s)); }
  if (p.drops > 0.0) { let t = p.clock_ * p.drops; let n = floor(t); let d = hash3(vec3f(n, 3.0, 1.0)); let e = hash3(vec3f(n, 8.0, 2.0)); let q = (uv - (0.08 + 0.84 * d.xy)) * sq; let rad = p.size * (0.35 + e.x) * (1.0 + 0.5 * perlin(vec3f(q * 9.0, n))); let k = smoothstep(rad, rad * 0.7, length(q)) * step(t - n, max(p.drops * 0.12, 0.05));
    if (k > ink.a) { var a = vec3f(p.ar, p.ag, p.ab); if (e.y > 0.66) { a = vec3f(p.br, p.bg, p.bb); } else if (e.y > 0.33) { a = vec3f(p.cr, p.cg, p.cb); } ink = vec4f(a, k); } }
  r += vec4f(-log(clamp(ink.rgb, vec3f(0.03), vec3f(1.0))) * p.strength, 1.0) * ink.a * p.dt_ * 7.0; return min(ok(r), vec4f(4.0, 4.0, 4.0, 1.5)); }";
fn wet_paint(cx: &mut Cx) -> Res {
    tame(cx); let src = cx.img(0).cloned(); let lines = match cx.m("detail") { "low" => 240, "high" => 720, _ => 420 }; let g = grid(cx, lines);
    world(cx, &[g, g], true, |cx, st, fresh| {
        // Water crosses more cells of a finer grid, so it also takes more steps there.
        let rate = 60.0 * (lines as f32 / 210.0); let n = st.ticks(cx, rate, 16); let flow = cx.f("spread") * 0.24; let clock = (st.clock % 10_000.0) as f32;
        let ex = |f: bool| [("dt_", 1.0 / rate), ("fresh_", f as u8 as f32), ("own_", src.is_none() as u8 as f32), ("clock_", clock), ("flow_", flow)]; let [w, d] = &mut st.f[..] else { unreachable!() }; let (dry, wet) = (format!("{PAINT}{DRY}"), format!("{PAINT}{WET}"));
        if fresh { d.step(cx, &dry, &ex(true), [Some(&w.now), None, None, None], (0, 1))?; }
        for k in 0..n { let e = ex(false); let old = w.now.clone(); w.step(cx, &wet, &e, [Some(&d.now), src.as_deref(), None, None], (k, n))?; d.step(cx, &dry, &e, [Some(&old), None, None, None], (k, n))?; }
        show(cx, "fn px_(uv: vec2f) -> vec4f { let w = t0(uv); let d = t1(uv); let q = uv * vec2f(aspect(), 1.0); let e = 0.7 / u.size[1].xy; let g = (t1(uv + e).a - t1(uv - e).a) * 0.16 * p.fibre + perlin(vec3f(q * 160.0, 2.0)) * 0.025; let ink = (d.rgb * (0.8 + 0.4 * d.a) + w.rgb); let k = exp(-ink); return vec4f(vec3f(p.paperr, p.paperg, p.paperb) * k * (1.0 + g) * (1.0 - 0.06 * smoothstep(0.02, 0.3, w.a)), 1.0); }", &[], [Some(&w.now), Some(&d.now), None, None])
    })
}

pub fn register(v: &mut Vec<OpDef>) {
    let g = "Generate"; let det = "medium low high";
    v.extend([
        def(I, "smoke", g, "Coloured smoke or ink that swirls like the real thing. Connect a picture and its bright parts give off smoke in their own colours; bright parts of input 2 are walls.", smoke).ins(0, 2).always().f("amount", "Amount of smoke", 1.0, 0.0, 5.0).f("life", "Lasts (seconds)", 8.0, 0.1, 60.0).f("rise", "Rises", 0.35, -3.0, 3.0).f("swirl", "Swirls", 0.4, 0.0, 2.0).f("rough", "Turbulence", 0.8, 0.0, 3.0).f("stir", "Dragged by movement", 1.0, 0.0, 3.0).vec("push", "Blow", "xy", &[0.0], -3.0, 3.0).menu("edges", "Edges", "closed open").f("bright", "Brightness", 1.6, 0.0, 5.0).color("first", "Left jet", [1.0, 0.32, 0.12, 1.0]).color("second", "Right jet", [0.12, 0.4, 1.0, 1.0]).menu("detail", "Detail", det).pulse("reset", "Reset").common(),
        def(I, "water_surface", g, "A pool of water. Bright spots and moving shapes in input 1 make ripples that bounce off the edges; a picture in input 2 lies on the bottom.", water).ins(0, 2).always().f("rain", "Rain (drops per second)", 4.0, 0.0, 60.0).f("drop", "Drop size", 0.026, 0.008, 0.2).f("push", "Push of the picture", 1.0, 0.0, 5.0).f("beat", "Bright spots bob (times per second)", 1.5, 0.0, 10.0).f("speed", "Wave speed (heights per second)", 0.35, 0.02, 2.0).f("calm", "Calms down", 0.5, 0.0, 10.0).menu("edges", "Edges", "bounce fade").menu("show", "Show", "water height slopes").f("relief", "Wave height", 1.0, 0.0, 5.0).f("depth", "Depth", 0.6, 0.0, 3.0).f("shine", "Shine", 0.8, 0.0, 3.0).f("lightdir", "Light from (degrees)", 120.0, -180.0, 180.0).color("deep", "Deep water", [0.0, 0.09, 0.2, 1.0]).color("shallow", "Shallow water", [0.05, 0.5, 0.58, 1.0]).menu("detail", "Detail", det).pulse("reset", "Reset").common(),
        def(I, "wet_paint", g, "Watercolour on paper: paint runs, mixes, dries with dark rims and slowly makes room for more. Bright parts of the input are the brush, in their own colour.", wet_paint).ins(0, 1).always().f("drops", "Drops by themselves (per second)", 1.2, 0.0, 10.0).f("size", "Drop size", 0.13, 0.01, 0.6).f("strength", "Strength of the paint", 0.7, 0.0, 3.0).f("spread", "Runs", 0.8, 0.0, 1.0).f("wet", "Stays wet (seconds)", 3.0, 0.2, 30.0).f("rim", "Firm rims", 0.6, 0.0, 1.0).f("fibre", "Paper texture", 0.6, 0.0, 2.0).f("keep", "Fades after (seconds, 0 = never)", 40.0, 0.0, 600.0).color("a", "Paint 1", [0.1, 0.28, 0.72, 1.0]).color("b", "Paint 2", [0.9, 0.3, 0.35, 1.0]).color("c", "Paint 3", [0.98, 0.72, 0.2, 1.0]).color("paper", "Paper", [0.96, 0.94, 0.89, 1.0]).menu("detail", "Detail", det).pulse("reset", "Reset").common(),
    ]);
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{add, eng, text};
    use super::super::tests::{after, disc, set, small, sum};
    #[test] fn smoke_rises_from_the_picture_and_stops_at_walls() {
        let mut e = eng(); let s = disc(&mut e, 0.0, -0.3, 0.08); let n = small(&mut e, "smoke", &[("rise", 1.5), ("rough", 0.0)], &[s]); let top = |p: &[[f32; 4]]| sum(&p[..96 * 20]);
        let p = after(&mut e, n, 1, 1.0 / 60.0); assert_eq!(top(&p), 0.0); let p = after(&mut e, n, 120, 1.0 / 60.0); let free = top(&p); assert!(free > 20.0, "{free}"); assert!(p.iter().flatten().all(|v| *v <= 16.0));
        let w = add(&mut e, "rectangle_image", &[("sizex", 1.0), ("sizey", 0.1), ("resw", 96.0), ("resh", 54.0)], &[]); let n = small(&mut e, "smoke", &[("rise", 1.5), ("rough", 0.0)], &[s, w]); let held = top(&after(&mut e, n, 120, 1.0 / 60.0)); assert!(held < free * 0.1, "{held} of {free}");
        // Left alone, it thins out.
        set(&mut e, s, "radx", 0.0); set(&mut e, s, "rady", 0.0); set(&mut e, n, "amount", 0.0); set(&mut e, n, "life", 0.3); assert!(sum(&after(&mut e, n, 90, 1.0 / 60.0)) < 1.0);
    }
    #[test] fn ripples_travel_at_their_speed_and_calm_down() {
        // The first frame drops a disc in; the ring reaches a place 0.3 heights away after about 0.6 seconds, at any frame rate.
        for fps in [30, 60] { let mut e = eng(); let s = disc(&mut e, 0.0, 0.0, 0.06); let n = small(&mut e, "water_surface", &[("rain", 0.0), ("beat", 4.0), ("speed", 0.5), ("calm", 0.3)], &[s]); text(&mut e, n, "show", "height"); let dt = 1.0 / fps as f64;
            let at = |p: &[[f32; 4]]| (20..34).map(|y| (p[y * 96 + 48 + 25][0] - 0.5).abs()).fold(0.0, f32::max); let a = at(&after(&mut e, n, fps * 3 / 10, dt)); let b = (0..fps).map(|_| at(&after(&mut e, n, 1, dt))).fold(0.0, f32::max); assert!(a < b * 0.1 && b > 0.005, "{fps}: {a} {b}");
            set(&mut e, n, "push", 0.0); set(&mut e, n, "calm", 5.0); let c = after(&mut e, n, fps * 4, dt); assert!(c.iter().all(|p| (p[0] - 0.5).abs() < 0.005), "calm again"); }
    }
    #[test] fn paint_spreads_dries_and_stays() {
        let mut e = eng(); let s = disc(&mut e, 0.0, 0.0, 0.1); for (k, v) in [("fillg", 0.2), ("fillb", 0.2)] { set(&mut e, s, k, v); } let n = small(&mut e, "wet_paint", &[("drops", 0.0), ("keep", 0.0), ("wet", 4.0)], &[s]);
        let p = after(&mut e, n, 30, 1.0 / 60.0); let mid = p[27 * 96 + 48]; assert!(mid[0] > mid[1] * 1.5, "red paint: {mid:?}"); let dark = |p: &[[f32; 4]]| p.iter().filter(|c| c[1] < 0.8).count(); let small_ = dark(&p);
        set(&mut e, s, "radx", 0.0); set(&mut e, s, "rady", 0.0); let a = after(&mut e, n, 1200, 1.0 / 60.0); assert!(dark(&a) > small_ * 11 / 10, "{} {small_}", dark(&a)); let b = after(&mut e, n, 60, 1.0 / 60.0); assert!(super::super::tests::gap(&a, &b) < 0.01, "dry paint stays put");
    }
}
