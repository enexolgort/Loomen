//! More point operators: gravity between points, springs, lightning, threads between neighbours and even spacing.
use super::*;

/// A pulse parameter that fired since the last cook. A freshly loaded project never fires.
fn fired(old: &mut Option<f64>, v: f64) -> bool { old.replace(v).is_some_and(|o| o != v) }

// ---------- gravity ----------
/// Shared by the start and the steps. A fixed sample of the points, spread over all of them, stands for the whole
/// cloud, so the work grows with the number of points and not with its square. `u.b` samples, `u.c` heavy cores.
const PULL: &str = "
fn pick_(k: u32, n: u32) -> u32 { return min(u32((f32(k) + rnd(k, 91u)) * f32(n) / f32(u.b)), n - 1u); }
fn core_() -> f32 { return select(0.0, clamp(p.core, 0.0, 1.0), u.c > 0u); }
fn acc_(q: vec3f) -> vec3f {
  let n = max(a_count(), 1u); let s = max(p.soft, 0.001); var f = vec3f(0.0);
  for (var k = 0u; k < u.b; k++) { let g = a_pos(pick_(k, n)); if (fin3(g)) { let d = g - q; let l = dot(d, d) + s * s; f += d / (l * sqrt(l)); } }
  f *= (1.0 - core_()) / f32(u.b);
  for (var k = 0u; k < min(u.c, n); k++) { let g = a_pos(k); if (fin3(g)) { let d = g - q; let l = dot(d, d) + s * s; f += d / (l * sqrt(l)) * core_() / f32(u.c); } }
  return f * p.pull;
}
";
/// The built-in starting clouds. The first points are the heavy cores.
const STARS: &str = "fn tilt_(q: vec3f, a: f32, b: f32) -> vec3f { let r = vec3f(q.x, q.y * cos(a) - q.z * sin(a), q.y * sin(a) + q.z * cos(a)); return vec3f(r.x * cos(b) - r.y * sin(b), r.x * sin(b) + r.y * cos(b), r.z); }
fn point(i: u32) {
  let s = u32(p.seed); let two = p.start < 0.5; let side = i % 2u; let a = rnd(i, s) * TAU; let h = rnd(i, s + 1u); var q: vec3f; var c = vec3f(0.0); pt.vel = vec3f(0.0);
  if (p.start > 1.5) { q = ball3(i, s) * 1.3; } else { let r = 0.015 + (1.0 - 0.15 * f32(u32(two) * side)) * pow(h, 0.75); q = vec3f(cos(a) * r, (rnd(i, s + 2u) - 0.5) * 0.06, sin(a) * r); if (i < u.c) { q = vec3f(0.0); } }
  pt.color = mix(vec4f(1.0, 0.78, 0.5, 1.0), vec4f(0.4, 0.6, 1.0, 1.0), smoothstep(0.1, 0.9, select(h, length(q), p.start > 1.5)));
  if (two) { let d = select(-1.0, 1.0, side == 1u); q = tilt_(q, 0.35 + f32(side) * 0.7, d * 0.3); c = vec3f(d * 1.25, d * 0.15, 0.0); pt.vel = vec3f(-d * 0.16, 0.0, d * 0.2) * sqrt(max(p.pull, 0.0)); if (side == 1u) { pt.color = mix(vec4f(1.0, 0.85, 0.7, 1.0), vec4f(1.0, 0.35, 0.45, 1.0), smoothstep(0.1, 0.9, h)); } }
  pt.pos = q + c; pt.normal = vec3f(0.0, 1.0, 0.0); if (two) { pt.normal = tilt_(pt.normal, 0.35 + f32(side) * 0.7, select(-0.3, 0.3, side == 1u)); } if (i < u.c) { pt.size = 4.0; pt.color = vec4f(1.0, 0.95, 0.85, 1.0); }
}";
/// Speed that keeps each point circling: exactly what its own pull asks for.
const SPIN: &str = "fn point(i: u32) {
  if (i < u.c || !fin3(pt.pos)) { return; } let n = max(a_count(), 1u); var c = vec3f(0.0); var ax = vec3f(0.0, 1.0, 0.0);
  if (u.c == 2u) { c = a_pos(i % 2u); ax = pt.normal; } else if (u.c == 1u) { c = a_pos(0u); } else { var m = 0.0; for (var k = 0u; k < u.b; k++) { let g = a_pos(pick_(k, n)); if (fin3(g)) { c += g; m += 1.0; } } c /= max(m, 1.0); }
  let r = pt.pos - c; let w = r - ax * dot(r, ax); pt.vel += unit(cross(ax, w), vec3f(0.0)) * sqrt(max(-dot(acc_(pt.pos), w), 0.0)) * p.spin;
}";
const FALL: &str = "fn point(i: u32) {
  if (!fin3(pt.pos)) { return; } let v = (pt.vel + acc_(pt.pos) * u.dt) * exp(-max(p.drag, 0.0) * u.dt); let q = pt.pos + v * u.dt; if (fin3(v) && fin3(q)) { pt.vel = v; pt.pos = q; pt.age += u.dt; }
}";
fn gravity(cx: &mut Cx) -> Res {
    let from = cx.pts(0).cloned(); let cap = match &from { Some(p) => p.cap, None => total(cx, "count")? }; let steps = cx.i("steps").clamp(1, 16) as u32;
    // Bound the work of one frame, so a large cloud gets a coarser pull instead of hanging the machine.
    let want = cx.i("pullers").clamp(1, 8192) as u32; let k = want.min((1_500_000_000 / (cap.max(1) as u64 * steps as u64)).max(1) as u32).min(cap.max(1));
    let cores = if from.is_some() { 0 } else { match cx.m("start") { "galaxies" => 2, "disc" => 1, _ => 0 } };
    let mut st: Box<Sim> = cx.take(); let kind = if from.is_some() { 9.0 } else { ["galaxies", "disc", "ball"].iter().position(|m| *m == cx.m("start")).unwrap_or(0) as f32 }; fresh_sim(cx, &mut st, cap, cx.f("seed") * 16.0 + kind);
    let r = (|| -> R<Points> {
        let mut p = match st.p.take() { Some(p) => p, None => {
            let p = match &from { Some(a) => (**a).clone(), None => { let mut j = fresh(cx, cap, STARS)?; j.head.c = cores; cx.e.gpu.job(j)? } };
            let mut j = job(cx, Some(&p), format!("{PULL}{SPIN}")); j.head.b = k; j.head.c = cores; cx.e.gpu.job(j)?
        } };
        let dt = step(cx) / steps as f32; if dt > 0.0 { for _ in 0..steps { let mut j = job(cx, Some(&p), format!("{PULL}{FALL}")); j.head.b = k; j.head.c = cores; j.head.dt = dt; p = cx.e.gpu.job(j)?; } } Ok(p)
    })();
    if let Ok(p) = &r { st.p = Some(p.clone()); } cx.put(st); done(cx, r?)
}

// ---------- springs ----------
#[derive(Default)] struct Wobble { p: Option<Points>, reset: Option<f64>, kick: Option<f64>, kicks: u32 }
fn spring(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mut st: Box<Wobble> = cx.take(); let again = fired(&mut st.reset, cx.v("reset").num()); if again || st.p.as_ref().is_some_and(|p| p.cap != a.cap) { st.p = None; }
    let kick = fired(&mut st.kick, cx.v("kick").num()); st.kicks += kick as u32;
    // The exact motion of a damped spring over one frame: it cannot blow up, however stiff or slow.
    let code = if st.p.is_none() { "fn point(i: u32) { pt.pos = pt.pos; pt.vel = vec3f(0.0); }" } else { "fn point(i: u32) {
  let t = pt.pos + curl(pt.pos / max(p.period, 0.01), u.time * p.speed) * p.breeze; if (!fin3(t)) { pt.vel = vec3f(0.0); return; }
  var x = b_pos(i) - t; var v = b_vel(i); if (i >= b_count() || !fin3(x) || !fin3(v)) { x = vec3f(0.0); v = x; }
  if (u.b > 0u) { v += (unit(pt.pos - c_(), dir3(i, 3u)) * 0.6 + ball3(i, u.b + 40u)) * p.power; }
  let w = TAU * max(p.freq, 0.02) * exp2((rnd(i, 17u) - 0.5) * 2.0 * p.vary); let z = clamp(p.damp, 0.0, 0.999); let f = w * sqrt(1.0 - z * z); let e = exp(-z * w * u.dt); let s = sin(f * u.dt); let c = cos(f * u.dt);
  let y = e * (x * c + (v + x * z * w) / f * s); v = e * (v * c - (x * w * w + v * z * w) / f * s); var q = t + y;
  if (p.ball > 0.5) { let d = q - c_(); let l = length(d); if (l < p.radius) { let n = unit(d, vec3f(0.0, 1.0, 0.0)); q = c_() + n * p.radius; v -= n * min(dot(v, n), 0.0); } }
  pt.pos = q; pt.vel = v;
}" };
    let r = { let mut j = job(cx, Some(&a), code); j.b = st.p.as_ref(); j.head.dt = step(cx); j.head.b = if kick { st.kicks } else { 0 }; cx.e.gpu.job(j) };
    if let Ok(p) = &r { st.p = Some(p.clone()); } cx.put(st); done(cx, r?)
}

// ---------- lightning ----------
const BOLT: &str = "
// Kinks at every size: straight pieces between random corners, each layer finer and smaller.
fn jag_(h: u32, t: f32) -> vec3f { var v = vec3f(0.0); var k = 1.0; var f = 3.0; for (var o = 0u; o < 7u; o++) { let x = t * f + rnd(o, h); let c = floor(x); let s = h + o * 7919u; v += mix(rnd3(u32(c), s) - 0.5, rnd3(u32(c) + 1u, s) - 0.5, x - c) * k; k *= 0.55; f *= 2.0; } return v; }
struct Arm { o: vec3f, d: vec3f, h: u32, main: bool }
fn on_(m: Arm, t: f32) -> vec3f { let l = length(m.d); let e = smoothstep(0.0, 0.1, t) * select(1.0, smoothstep(0.0, 0.1, 1.0 - t), m.main); let n = unit(m.d, vec3f(0.0, 1.0, 0.0)); var j = jag_(m.h, t); j -= n * dot(j, n) * 0.7; return m.o + m.d * t + j * e * l * p.rough; }
fn point(i: u32) {
  let arms = u.c; let t = f32(i % u.b) / max(f32(u.b) - 1.0, 1.0); let bolt = i / (u.b * arms); let me = (i / u.b) % arms;
  let time = u.time * max(p.rate, 0.0) + rnd(bolt, 5u) * f32(bolt > 0u && p.rate > 0.0); let strike = u32(max(floor(time), 0.0)); let ph = fract(time) * f32(p.rate > 0.0); let h = pcg(pcg(strike) ^ pcg(u32(p.seed) * 977u + bolt * 131u));
  // Climb from this fork to the trunk, then walk back out along it.
  var way = array<u32, 12>(); var n = 0u; var k = me; while (k > 0u && n < 12u) { way[n] = k; n++; let r = rnd(k, h + 1u); k = u32(r * r * f32(k)); }
  var m = Arm(a_(), b_() - a_(), h, true); var bright = 1.0;
  for (var q = n; q > 0u; q--) {
    let id = way[q - 1u]; let r = rnd3(id, h + 2u); let at = mix(0.08, 0.85, r.x); let l = length(m.d); let fwd = unit(m.d, vec3f(0.0, -1.0, 0.0)); let o = dir3(id, h + 3u); let side = unit(o - fwd * dot(o, fwd), vec3f(1.0, 0.0, 0.0)); let g = radians(clamp(p.angle, 0.0, 170.0)) * mix(0.6, 1.25, r.y);
    m = Arm(on_(m, at), (fwd * cos(g) + side * sin(g)) * l * p.reach * mix(0.5, 1.1, r.z) * (1.0 - at * 0.4), pcg(h ^ pcg(id + 900u)), false); bright *= 0.62;
  }
  // Short forks carry as many points as long ones, so they are dimmed to look equally bright along their length.
  if (!m.main) { bright *= clamp(length(m.d) / max(distance(a_(), b_()), 1e-6) * 2.0, 0.05, 1.0); }
  // A flash, a weaker second one, then the glow dies away.
  let flash = max(exp(-ph * 6.0), 0.75 * exp(-abs(ph - 0.3) * 14.0)); let end = select(1.0 - 0.8 * t, 1.0, m.main); let lit = mix(1.0, flash, clamp(p.fade, 0.0, 1.0));
  pt.pos = on_(m, t); pt.normal = unit(m.d, vec3f(0.0, 1.0, 0.0)); pt.uv = vec2f(t, f32(me) / f32(arms)); pt.size = select(mix(0.5, 1.0, bright) * end, 1.5, m.main); pt.color = color_(); pt.color.a *= bright * end * lit; pt.branch = f32(me); pt.lit = lit;
}";
fn lightning(cx: &mut Cx) -> Res {
    let (d, arms) = (cx.i("detail").clamp(2, 5000) as u32, cx.i("forks").clamp(0, 500) as u32 + 1); let n = product(&[d, arms, cx.i("bolts").clamp(0, 100) as u32])?;
    let mut j = fresh(cx, n, BOLT)?; j.head.b = d; j.head.c = arms; j.new = vec![("branch".into(), 1), ("lit".into(), 1)]; let p = cx.e.gpu.job(j)?; done(cx, p)
}

// ---------- threads between neighbours ----------
const LINKS: u32 = 8;
fn link(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let (k, m) = (cx.i("links").clamp(1, LINKS as i32) as u32, cx.i("dots").clamp(2, 200) as u32); let cap = product(&[a.cap, k, m])?;
    // First each point notes its nearest later neighbours, so that no pair is drawn twice.
    let r = cx.f("radius").max(1e-5); let g = &mut cx.e.gpu; let to = g.store(a.cap as u64 * k as u64 * 4)?; g.fill(&to, a.cap * k, u32::MAX)?; let c = g.cells(&a, r)?;
    let most = (cx.i("most").clamp(1, 256) as u64).min((3_000_000_000 / (a.cap.max(1) as u64 * 27)).max(1));
    let mut j = job(cx, Some(&a), format!("{NEAR}var<private> me_: u32; var<private> d_: array<f32, {k}>; var<private> i_: array<u32, {k}>;
fn each_(j: u32, r: vec3f, l: f32, w: f32) {{ if (j <= me_) {{ return; }} var d = l; var o = j; for (var q = 0u; q < {k}u; q++) {{ if (d < d_[q]) {{ let x = d_[q]; let y = i_[q]; d_[q] = d; i_[q] = o; d = x; o = y; }} }} }}
fn point(i: u32) {{ me_ = i; for (var q = 0u; q < {k}u; q++) {{ d_[q] = 1e30; i_[q] = 0xffffffffu; }} near_(i, pt.pos, {most}u); for (var q = 0u; q < {k}u; q++) {{ to_[i * {k}u + q] = i_[q]; }} }}")); j.head.b = r.to_bits(); j.head.c = c.mask; j.bufs = vec![("cells_", "read", "array<vec4u>", &c.list), ("starts_", "read", "array<u32>", &c.start), ("to_", "read_write", "array<u32>", &to)]; cx.e.gpu.job(j)?;
    let n = cx.e.gpu.count_expr(&format!("a * {}u", k * m), &a, &a)?; let f = cx.e.gpu.store((cap as u64 + 1) * 4)?; cx.e.gpu.fill(&f, cap + 1, 0)?;
    let mut j = job(cx, Some(&a), format!("fn point(i: u32) {{
  let s = i / {}u; let o = to_[i / {m}u]; if (o == 0xffffffffu) {{ return; }} f_[i] = 1u; let t = f32(i % {m}u) / {:?}; let x = a_pos(s); let y = a_pos(o); let l = distance(x, y);
  let near = clamp(1.0 - l / max(p.radius, 1e-5), 0.0, 1.0); pt.pos = mix(x, y, t) - vec3f(0.0, p.sag * l * 4.0 * t * (1.0 - t), 0.0); pt.color = mix(a_color(s), a_color(o), t); pt.color.a *= p.strength * mix(1.0, near, p.fade); pt.size = mix(a_size(s), a_size(o), t) * p.dot; pt.normal = unit(y - x, vec3f(0.0, 0.0, 1.0)); pt.uv = vec2f(t, near); pt.link = t; }}", k * m, (m - 1) as f32)); j.size = Some((cap, n, a.exact.map(|n| n * k * m))); j.new = vec![("link".into(), 1)]; j.bufs = vec![("to_", "read", "array<u32>", &to), ("f_", "read_write", "array<u32>", &f)];
    let p = cx.e.gpu.job(j)?; let p = cx.e.gpu.compact(&p, &f)?; let p = if cx.b("points") { cx.e.gpu.merge(&[&p, &a], false)? } else { p }; done(cx, p)
}

// ---------- even spacing ----------
fn settle(cx: &mut Cx, a: &Points, r: f32) -> R<Points> {
    const PASSES: u32 = 40;
    // Points claim their place in a random order that never changes: whoever comes first within reach stays. Many
    // passes settle this in parallel. Crowded places are only sampled at first; the later rounds, with fewer points
    // left, look at everyone. The order is salted, or a cloud made with the same seed would queue up by place, and
    // whatever a slow queue leaves undecided at the end is settled at random (`u.frame`).
    let first = (4_000_000_000u64 / (a.cap as u64 * 27 * 4)).clamp(4, 256); let order = match cx.m("keep") { "big" => "-a_size(i)", "small" => "a_size(i)", _ => "0.0" };
    let code = format!("{NEAR}var<private> me_: u32; var<private> my_: f32; var<private> wait_: bool; var<private> lost_: bool;
fn order_(i: u32) -> f32 {{ if (u.frame > 0.5) {{ return rnd(u32(max(a_id(i), 0.0)), u32(p.seed) * 31u + 7717u); }} return {order}; }}
fn each_(j: u32, r: vec3f, l: f32, w: f32) {{ if (lost_) {{ return; }} let s = atomicLoad(&s_[j]); if (s == 1u) {{ lost_ = true; }} else if (s == 0u) {{ let o = order_(j); if (o < my_ || (o == my_ && j < me_)) {{ wait_ = true; }} }} }}
fn point(i: u32) {{ if (atomicLoad(&s_[i]) != 0u) {{ return; }} if (!fin3(pt.pos)) {{ atomicStore(&s_[i], 2u); return; }} me_ = i; my_ = order_(i); near_(i, pt.pos, u.pass_); if (lost_) {{ atomicStore(&s_[i], 2u); }} else if (!wait_) {{ atomicStore(&s_[i], 1u); }} }}");
    let mut p = a.clone(); let mut most = first; let rounds = if first < 256 { 5 } else { 3 }; let random = cx.m("keep") == "random";
    for round in 1..=rounds {
        let g = &mut cx.e.gpu; let c = g.cells(&p, r)?; let s = g.store((p.cap as u64 + 1) * 4)?; g.fill(&s, p.cap + 1, 0)?;
        for k in 0..if random { 20 } else { PASSES + 20 } { let mut j = job(cx, Some(&p), code.clone()); j.head.frame = (random || (k >= PASSES && round == rounds)) as u8 as f32; j.head.b = r.to_bits(); j.head.c = c.mask; j.head.pass = most as u32; j.bufs = vec![("cells_", "read", "array<vec4u>", &c.list), ("starts_", "read", "array<u32>", &c.start), ("s_", "read_write", "array<atomic<u32>>", &s)]; cx.e.gpu.job(j)?; }
        let f = cx.e.gpu.store((p.cap as u64 + 1) * 4)?; cx.e.gpu.fill(&f, p.cap + 1, 0)?; let mut j = job(cx, Some(&p), "fn point(i: u32) { if (s_[i] == 1u || (s_[i] == 0u && u.b == 0u)) { f_[i] = 1u; } }"); j.head.b = (round == rounds) as u32; j.bufs = vec![("s_", "read", "array<u32>", &s), ("f_", "read_write", "array<u32>", &f)]; cx.e.gpu.job(j)?;
        p = cx.e.gpu.compact(&p, &f)?; most = (most * 4).min(256);
    }
    Ok(p)
}
fn thin(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let r = cx.f("radius"); if r <= 0.0 || a.cap == 0 { return done(cx, (*a).clone()); }
    let mut j = job(cx, Some(&a), "fn point(i: u32) { pt.slot9 = f32(i); }"); j.new = vec![("slot9".into(), 1)]; let all = cx.e.gpu.job(j)?; let kept = settle(cx, &all, r)?;
    // In a crowd a point may push others out and then lose its own place. Whoever has room again gets a second chance.
    let g = &mut cx.e.gpu; let c = g.cells(&kept, r)?; let f = g.store((a.cap as u64 + 1) * 4)?; g.fill(&f, a.cap + 1, 0)?;
    let mut j = job(cx, Some(&all), format!("{NEAR}var<private> lost_: bool;\nfn each_(j: u32, r: vec3f, l: f32, w: f32) {{ lost_ = true; }}\nfn point(i: u32) {{ if (!fin3(pt.pos)) {{ return; }} near_(0xffffffffu, pt.pos, 256u); if (!lost_) {{ f_[i] = 1u; }} }}")); j.head.b = r.to_bits(); j.head.c = c.mask; j.bufs = vec![("cells_", "read", "array<vec4u>", &c.list), ("starts_", "read", "array<u32>", &c.start), ("f_", "read_write", "array<u32>", &f)]; cx.e.gpu.job(j)?;
    let free = cx.e.gpu.compact(&all, &f)?; let more = settle(cx, &free, r)?;
    let f = cx.e.gpu.store((a.cap as u64 + 1) * 4)?; cx.e.gpu.fill(&f, a.cap + 1, 0)?; for p in [&kept, &more] { let mut j = job(cx, Some(p), "fn point(i: u32) { f_[u32(pt.slot9)] = 1u; }"); j.bufs = vec![("f_", "read_write", "array<u32>", &f)]; cx.e.gpu.job(j)?; }
    let p = cx.e.gpu.compact(&a, &f)?; done(cx, p)
}

pub fn register(v: &mut Vec<OpDef>) {
    let (g, s, n) = ("Generate", "Simulate", "Neighbors"); let d = |ty, group, help, cook| def(F, ty, group, help, cook);
    v.extend([
        d("lightning_points", g, "Forked lightning between two places, striking again and again. Draw it with a small additive Point sprite, or join it into lines with Points to mesh.", lightning).always().vec("a", "From", "xyz", &[0.0, 1.2, 0.0], -5.0, 5.0).vec("b", "To", "xyz", &[0.0, -1.2, 0.0], -5.0, 5.0).int("bolts", "Bolts", 1, 0, 20).int("forks", "Forks", 24, 0, 200).f("angle", "Fork angle", 38.0, 0.0, 120.0).f("reach", "Fork length", 0.5, 0.0, 1.0).f("rough", "Jaggedness", 0.3, 0.0, 1.0).int("detail", "Points per branch", 500, 2, 5000).f("rate", "Strikes per second (0 = still)", 1.5, 0.0, 20.0).f("fade", "Flicker", 0.8, 0.0, 1.0).color("color", "Color", [0.65, 0.75, 1.0, 1.0]).int("seed", "Seed", 1, 0, 100),
        d("gravity_points", s, "Stars that pull on each other: colliding galaxies, or whatever points you connect. Spin keeps them circling instead of falling together.", gravity).ins(0, 1).always().menu("start", "Start without input", "galaxies disc ball").int("count", "Points without input", 30000, 0, 200_000).f("pull", "Gravity", 1.0, 0.0, 5.0).f("spin", "Starting spin", 1.0, -2.0, 2.0).f("core", "Mass of the cores", 0.6, 0.0, 1.0).f("soft", "Softness up close", 0.08, 0.001, 0.5).f("drag", "Drag", 0.0, 0.0, 2.0).f("rate", "Time scale", 1.0, 0.0, 4.0).int("pullers", "Points that pull", 512, 1, 8192).int("steps", "Steps per frame", 2, 1, 16).int("seed", "Seed", 1, 0, 100).pulse("reset", "Reset"),
        d("spring_points", s, "Hangs every point on a spring at its place, so the cloud lags, wobbles and swings back like jelly. Move the input, kick it, or push a ball through it.", spring).ins(1, 1).always().f("freq", "Wobbles per second", 1.5, 0.02, 10.0).f("damp", "Damping", 0.12, 0.0, 1.0).f("vary", "Variation", 0.4, 0.0, 2.0).f("breeze", "Breeze", 0.15, 0.0, 1.0).f("period", "Breeze size", 1.0, 0.01, 5.0).f("speed", "Breeze speed", 0.6, 0.0, 5.0).pulse("kick", "Kick").f("power", "Kick strength", 3.0, 0.0, 20.0).tog("ball", "Pushing ball", false).vec("c", "Ball and kick center", "xyz", &[0.0], -5.0, 5.0).f("radius", "Ball radius", 0.5, 0.0, 5.0).f("rate", "Time scale", 1.0, 0.0, 4.0).pulse("reset", "Reset"),
        d("link_points", n, "Draws dotted threads between points that are close together, like a constellation or a web.", link).ins(1, 1).f("radius", "Reach", 0.3, 0.001, 2.0).int("links", "Threads per point", 3, 1, LINKS as i32).int("dots", "Dots per thread", 24, 2, 200).f("dot", "Dot size", 0.35, 0.0, 1.0).f("strength", "Strength", 0.7, 0.0, 1.0).f("fade", "Fade with distance", 0.7, 0.0, 1.0).f("sag", "Sag", 0.0, -1.0, 1.0).tog("points", "Show the points too", true).int("most", "Checks per cell", 32, 1, 256),
        d("thin_points", n, "Removes points that stand too close together, so those left are evenly spaced on any shape. Good for placing trees, stones or dots.", thin).ins(1, 1).f("radius", "Smallest distance", 0.1, 0.0, 2.0).menu("keep", "Keep first", "random big small").int("seed", "Seed", 1, 0, 100),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::ROOT;
    fn eng() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("GPU")); e.offline = true; e }
    fn run(e: &mut Engine, s: &str) { e.run(ROOT, &format!("root = op('/')\n{s}")).unwrap(); }
    fn id(e: &Engine, n: &str) -> NodeId { e.g.resolve(ROOT, n).unwrap() }
    fn cook(e: &mut Engine, n: &str) -> Arc<Points> { let i = id(e, n); let o = e.output(i, 0); assert_eq!(e.error(i), None, "{n}"); let Out::Points(p) = o else { panic!("{n} gave no points") }; p }
    fn val(e: &mut Engine, n: &str, a: &str) -> Vec<f32> { let p = cook(e, n); e.gpu.read_attr(&p, a, MAX).unwrap() }
    fn v3(e: &mut Engine, n: &str, a: &str) -> Vec<Vec3> { val(e, n, a).chunks(3).map(Vec3::from_slice).collect() }
    fn tick(e: &mut Engine, n: &str, k: usize) { for _ in 0..k { e.finish(); e.step(1.0 / 60.0); cook(e, n); } }
    fn nearest(p: &[Vec3], i: usize) -> f32 { p.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, q)| q.distance(p[i])).fold(f32::MAX, f32::min) }

    #[test] fn two_stars_orbit() {
        // Two equal stars of total mass 1 at distance 2: each circles at radius 1 with speed sqrt(1/8), once in 17.8 seconds.
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=2)\ng = root.create('gravity_points','g', soft=0.001, steps=8)\ng.connect(a)"); tick(&mut e, "g", 1); let v = v3(&mut e, "g", "vel"); assert!((v[0].length() - 0.3536).abs() < 0.01 && (v[0] + v[1]).length() < 1e-3, "{v:?}");
        for _ in 0..9 { tick(&mut e, "g", 60); let p = v3(&mut e, "g", "pos"); assert!((p[0].length() - 1.0).abs() < 0.03 && (p[0] + p[1]).length() < 1e-2, "{p:?}"); } assert!(v3(&mut e, "g", "pos")[0].x > 0.98, "half a turn after 9 s");
        run(&mut e, "op('g').par.spin = 0\nop('g').par.reset = 1"); tick(&mut e, "g", 30); assert!(v3(&mut e, "g", "pos")[0].length() < 0.99, "falls without spin");
    }
    #[test] fn galaxies_hold_together() {
        let mut e = eng(); run(&mut e, "root.create('gravity_points','g', count=4000)"); for s in ["disc", "ball", "galaxies"] { run(&mut e, &format!("op('g').par.start = '{s}'")); tick(&mut e, "g", 120); let p = v3(&mut e, "g", "pos"); assert_eq!(p.len(), 4000); let near = p.iter().filter(|p| p.length() < 4.0).count(); assert!(near > 3800, "{s}: {near} stay"); }
        for (k, s) in ["pull=5, soft=0, steps=16, rate=4", "count=0", "count=1", "core=0, pullers=1", "core=1, spin=-2, drag=2"].iter().enumerate() { let x = &format!("x{k}"); run(&mut e, &format!("root.create('gravity_points','{x}', {s})")); tick(&mut e, x, 20); assert!(val(&mut e, x, "pos").iter().all(|v| v.is_finite()), "{s}"); }
    }
    #[test] fn springs_come_back() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=50)\nt = root.create('transform_points','t')\nt.connect(a)\ns = root.create('spring_points','s', breeze=0, freq=1, vary=0, damp=0.1)\ns.connect(t)"); tick(&mut e, "s", 5); assert!(v3(&mut e, "s", "pos").iter().zip(v3(&mut e, "a", "pos")).all(|(a, b)| (*a - b).length() < 1e-4));
        // A sudden jump: half a second later the swing has passed the new place, much later it rests there.
        run(&mut e, "op('t').par.ty = 1"); tick(&mut e, "s", 1); assert!(v3(&mut e, "s", "pos")[0].y < 0.1); tick(&mut e, "s", 29); let y = v3(&mut e, "s", "pos")[0].y; assert!((1.6..1.85).contains(&y), "{y}"); tick(&mut e, "s", 900); assert!((v3(&mut e, "s", "pos")[0].y - 1.0).abs() < 0.01);
        e.pulse(id(&e, "s"), "kick"); tick(&mut e, "s", 6); assert!(v3(&mut e, "s", "vel").iter().all(|v| v.length() > 0.2)); run(&mut e, "op('s').par.ball = 1\nop('s').par.cy = 1\nop('s').par.radius = 0.4"); tick(&mut e, "s", 200); assert!(v3(&mut e, "s", "pos").iter().all(|p| (*p - Vec3::Y).length() > 0.399));
        run(&mut e, "op('s').par.freq = 1000\nop('s').par.damp = 5\nop('s').par.vary = 2\nop('s').par.breeze = 1\nop('s').par.period = 0"); tick(&mut e, "s", 30); assert!(v3(&mut e, "s", "pos").iter().all(|p| p.is_finite() && p.length() < 5.0)); run(&mut e, "op('a').par.count = 80"); tick(&mut e, "s", 2); assert_eq!(v3(&mut e, "s", "pos").len(), 80);
    }
    #[test] fn bolts_reach_their_target() {
        let mut e = eng(); run(&mut e, "root.create('lightning_points','l', forks=5, detail=100, rate=2, ax=-1, ay=2, bx=1, by=0)"); tick(&mut e, "l", 1); let p = v3(&mut e, "l", "pos"); assert_eq!(p.len(), 600); assert!((p[0] - Vec3::new(-1.0, 2.0, 0.0)).length() < 1e-4 && (p[99] - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-4);
        // The trunk is kinked, every fork grows out of another branch, and no branch is torn.
        let bend = p[..100].iter().map(|q| (*q - Vec3::Y).reject_from_normalized(Vec3::new(1.0, -1.0, 0.0).normalize()).length()).fold(0.0, f32::max); assert!((0.03..1.0).contains(&bend), "{bend}"); for b in 1..6 { let d = (0..600).filter(|i| i / 100 != b).map(|i| p[i].distance(p[b * 100])).fold(f32::MAX, f32::min); assert!(d < 0.05, "fork {b} starts {d} away"); } for b in p.chunks(100) { assert!(b.windows(2).all(|w| w[0].distance(w[1]) < 0.2)); }
        tick(&mut e, "l", 5); assert_eq!(v3(&mut e, "l", "pos"), p, "one strike keeps its shape"); tick(&mut e, "l", 40); assert_ne!(v3(&mut e, "l", "pos"), p);
        for (k, s) in ["bolts=0", "forks=500, detail=2, angle=500, reach=5, rough=9", "bx=0, by=1.2, bz=0", "rate=0, fade=1", "detail=2, forks=0, rate=1000"].iter().enumerate() { let x = &format!("x{k}"); run(&mut e, &format!("root.create('lightning_points','{x}', {s})")); tick(&mut e, x, 3); assert!(val(&mut e, x, "pos").iter().chain(&val(&mut e, x, "color")).all(|v| v.is_finite()), "{s}"); }
    }
    #[test] fn threads_join_neighbours() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=5, ax=0, bx=4)\nl = root.create('link_points','l', radius=1.2, dots=3, points=0)\nl.connect(a)"); let p = v3(&mut e, "l", "pos"); let mut x: Vec<f32> = p.iter().map(|p| p.x).collect(); x.sort_by(f32::total_cmp); assert_eq!(x, [0.0, 0.5, 1.0, 1.0, 1.5, 2.0, 2.0, 2.5, 3.0, 3.0, 3.5, 4.0]); assert_eq!(&val(&mut e, "l", "link")[..3], &[0.0, 0.5, 1.0]);
        run(&mut e, "op('l').par.points = 1"); e.step(0.01); assert_eq!(v3(&mut e, "l", "pos").len(), 17); run(&mut e, "op('l').par.radius = 0.5"); e.step(0.01); assert_eq!(v3(&mut e, "l", "pos").len(), 5);
        // Never more threads from a point than asked for, and none longer than the reach.
        run(&mut e, "b = root.create('box_points','b', count=2000)\nm = root.create('link_points','m', radius=0.4, links=2, dots=2, points=0)\nm.connect(b)"); let p = v3(&mut e, "m", "pos"); assert!(p.len() > 7000 && p.len() <= 8000, "{}", p.len()); assert!(p.chunks(2).all(|c| c[0].distance(c[1]) < 0.4001));
        run(&mut e, "op('b').par.count = 1000000"); e.step(0.01); let i = id(&e, "m"); run(&mut e, "op('m').par.dots = 200"); e.output(i, 0); assert!(e.error(i).unwrap().contains("limit"));
    }
    #[test] fn missing_inputs_seeds_and_reset() {
        let mut e = eng(); for t in ["spring_points", "link_points", "thin_points"] { run(&mut e, &format!("root.create('{t}','n_{t}')")); let i = id(&e, &format!("n_{t}")); e.output(i, 0); assert!(e.error(i).is_some_and(|m| m.contains("input")), "{t}: {:?}", e.error(i)); }
        run(&mut e, "root.create('gravity_points','g', count=1000)\nroot.create('gravity_points','h', count=1000)\nroot.create('gravity_points','o', count=1000, seed=2)\nroot.create('lightning_points','l')\nroot.create('lightning_points','m')\nroot.create('lightning_points','n', seed=2)");
        e.step(1.0 / 60.0); let first = v3(&mut e, "g", "pos"); assert_eq!(first, v3(&mut e, "h", "pos")); assert_ne!(first, v3(&mut e, "o", "pos")); let l = v3(&mut e, "l", "pos"); assert_eq!(l, v3(&mut e, "m", "pos")); assert_ne!(l, v3(&mut e, "n", "pos"));
        tick(&mut e, "g", 20); assert_ne!(first, v3(&mut e, "g", "pos")); let g = id(&e, "g"); e.pulse(g, "reset"); tick(&mut e, "g", 1); assert_eq!(first, v3(&mut e, "g", "pos"));
        run(&mut e, "a = root.create('line_points','a', count=9)\ns = root.create('spring_points','s')\ns.connect(a)"); tick(&mut e, "s", 40); let i = id(&e, "s"); e.pulse(i, "reset"); tick(&mut e, "s", 1); assert_eq!(v3(&mut e, "s", "pos"), v3(&mut e, "a", "pos"));
    }
    /// Milliseconds per frame at large sizes: tests.bin ideas::tests::speed --ignored --nocapture
    #[test] #[ignore] fn speed() {
        let mut e = eng(); run(&mut e, "root.create('box_points','a', count=100000)\nroot.create('gravity_points','gravity')\nroot.create('gravity_points','gravity_most', count=200000, pullers=8192, steps=16)\nroot.create('lightning_points','lightning')\nroot.create('spring_points','spring').connect(op('a'))\nroot.create('link_points','link', radius=0.05).connect(op('a'))\nroot.create('thin_points','thin').connect(op('a'))");
        for n in ["gravity", "gravity_most", "lightning", "spring", "link", "thin"] { let i = id(&e, n); let mut t = std::time::Instant::now(); for k in 0..13 { if k == 3 { t = std::time::Instant::now(); } e.step(1.0 / 60.0); e.g.get_mut(i).unwrap().touched += 1; e.cook(i); assert_eq!(e.error(i), None); e.finish(); e.gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap(); } println!("{n:<14} {:.1} ms", t.elapsed().as_secs_f32() * 100.0); }
    }
    #[test] fn thinning_leaves_even_gaps() {
        let mut e = eng(); run(&mut e, "a = root.create('sphere_points','a', count=8000, kind='surface')\nt = root.create('thin_points','t', radius=0.15)\nt.connect(a)"); let (a, t) = (v3(&mut e, "a", "pos"), v3(&mut e, "t", "pos")); assert!((300..=389).contains(&t.len()), "{} left; random packing fills at most 54.7 % of the sphere, 389 points", t.len()); for i in 0..t.len() { assert!(nearest(&t, i) >= 0.1499); } for q in a.iter().step_by(11) { assert!(t.iter().any(|p| p.distance(*q) <= 0.1501), "a gap at {q}"); }
        let again = v3(&mut e, "t", "pos"); assert_eq!(again, t); run(&mut e, "op('t').par.seed = 2"); e.step(0.01); assert_ne!(v3(&mut e, "t", "pos"), t); run(&mut e, "op('t').par.radius = 0"); e.step(0.01); assert_eq!(v3(&mut e, "t", "pos").len(), 8000);
        // Far too many points for one look, and all on one spot.
        run(&mut e, "b = root.create('box_points','b', count=200000, sizex=1, sizey=1, sizez=1)\nu = root.create('thin_points','u', radius=0.25)\nu.connect(b)\nz = root.create('line_points','z', count=50000, ax=0, bx=0)\nw = root.create('thin_points','w')\nw.connect(z)"); let u = v3(&mut e, "u", "pos"); let b = v3(&mut e, "b", "pos"); let gaps = b.iter().filter(|q| !u.iter().any(|p| p.distance(**q) <= 0.2501)).count(); assert!(gaps < 200 && u.len() > 60, "{} left, {gaps} of 200000 have room", u.len()); for i in 0..u.len() { assert!(nearest(&u, i) >= 0.2499); } assert_eq!(v3(&mut e, "w", "pos").len(), 1);
        run(&mut e, "c = root.create('pattern_points','c')\nc.connect(op('a'))\nk = root.create('thin_points','k', radius=9, keep='big')\nk.connect(c)\nh = root.create('pattern_points','h', over='pos.y')\nh.connect(op('a'))\nm = root.create('thin_points','m', radius=0.15, keep='big')\nm.connect(h)"); let m = v3(&mut e, "m", "pos"); assert!((300..=645).contains(&m.len()), "sorted by place: {}", m.len()); for i in 0..m.len() { assert!(nearest(&m, i) >= 0.1499); } for q in a.iter().step_by(11) { assert!(m.iter().any(|p| p.distance(*q) <= 0.1501), "a gap at {q}"); } assert!((val(&mut e, "k", "size")[0] - val(&mut e, "c", "size").iter().cloned().fold(0.0, f32::max)).abs() < 1e-6);
    }
}
