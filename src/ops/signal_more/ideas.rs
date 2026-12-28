//! Things that move by themselves: physics, bodies, sky and weather, crowds, and chance. Plus two helpers that fix timing.
use super::*;

fn single(cx: &Cx, v: &[(&str, f32)]) -> Res { ok(Signal::single(fps(cx.e), v.iter().map(|(n, x)| (n.to_string(), *x)))) }
fn bell(t: f32, at: f32, width: f32) -> f32 { (-((t - at) / width).powi(2)).exp() }
/// A press of the button, or a rising edge on input 1.
#[derive(Default)] struct Go { p: Option<f32>, on: bool }
impl Go { fn hit(&mut self, cx: &Cx, n: &str) -> bool { let h = high(cx, 0); let a = pressed(&mut self.p, cx.f(n)); rose(&mut self.on, h) | a } }
/// Seconds on the chosen clock, and beats per second.
fn tempo(cx: &Cx) -> (f64, f64) { let e = &cx.e; let bpm = if cx.f("bpm") > 0.0 { cx.f("bpm") as f64 } else { e.g.timeline.bpm }; (if cx.m("clock") == "timeline" { e.seconds() } else { e.abs_time }, bpm.clamp(0.0, 1e5) / 60.0) }

// ----- physics -----
type Arms = [[f64; 2]; 4];
/// Turning speed and acceleration of a chain of `n` equal weights on arms of length `l`, hanging from each other.
fn swing(s: &Arms, n: usize, l: &[f64; 4], g: f64) -> Arms {
    let mut m = [[0.0; 5]; 4];
    for i in 0..n { m[i][4] = -((n - i) as f64) * g * s[i][0].sin(); for j in 0..n { let k = (n - i.max(j)) as f64 * l[j]; let d = s[i][0] - s[j][0]; m[i][j] = k * d.cos(); m[i][4] -= k * d.sin() * s[j][1] * s[j][1]; } }
    for i in 0..n { let p = (i..n).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap_or(i); m.swap(i, p); for r in i + 1..n { let f = m[r][i] / m[i][i]; for c in i..5 { m[r][c] -= f * m[i][c]; } } }
    let mut o = Arms::default(); for i in (0..n).rev() { let x = m[i][4] - (i + 1..n).map(|j| m[i][j] * o[j][1]).sum::<f64>(); o[i] = [s[i][1], x / m[i][i]]; } o
}
fn swing_step(s: &mut Arms, n: usize, l: &[f64; 4], g: f64, h: f64) {
    let add = |s: &Arms, d: &Arms, h: f64| -> Arms { std::array::from_fn(|i| [s[i][0] + d[i][0] * h, s[i][1] + d[i][1] * h]) };
    let a = swing(s, n, l, g); let b = swing(&add(s, &a, h / 2.0), n, l, g); let c = swing(&add(s, &b, h / 2.0), n, l, g); let d = swing(&add(s, &c, h), n, l, g);
    *s = std::array::from_fn(|i| std::array::from_fn(|k| s[i][k] + (a[i][k] + 2.0 * b[i][k] + 2.0 * c[i][k] + d[i][k]) * h / 6.0));
}
fn pendulum(cx: &mut Cx) -> Res {
    #[derive(Default)] struct P { s: Option<(usize, Arms)>, reset: Option<f32>, push: Go, wait: f64 }
    let mut st: Box<P> = cx.take(); let n = cx.i("arms").clamp(1, 4) as usize; let len = cx.f("length").clamp(0.02, 1e3) as f64; let taper = cx.f("taper").clamp(0.2, 5.0) as f64; let l: [f64; 4] = std::array::from_fn(|i| (len * taper.powi(i as i32)).max(0.02));
    let g = cx.f("gravity").clamp(0.0, 200.0) as f64; let start = (cx.f("angle").clamp(-360.0, 360.0) as f64).to_radians(); let again = pressed(&mut st.reset, cx.f("reset"));
    let (_, mut s) = st.s.filter(|s| s.0 == n && !again).unwrap_or((n, [[start, 0.0]; 4])); if st.push.hit(cx, "kick") { s[0][1] += (cx.f("push").clamp(-3600.0, 3600.0) as f64).to_radians(); }
    // Short arms in strong gravity swing faster, so they need finer steps.
    let short = l[..n].iter().copied().fold(f64::MAX, f64::min); let h = (1.0 / 480.0f64).min(0.06 / (g / short).sqrt().max(1e-9)); let calm = (-(cx.f("friction").clamp(0.0, 1e3) as f64) * h).exp(); st.wait = (st.wait + cx.e.dt as f64).min(0.25);
    while st.wait >= h { st.wait -= h; swing_step(&mut s, n, &l, g, h); for a in &mut s[..n] { a[1] = (a[1] * calm).clamp(-400.0, 400.0); if a[0].abs() > 1e4 { a[0] %= std::f64::consts::TAU; } } if s.iter().flatten().any(|v| !v.is_finite()) { s = [[start, 0.0]; 4]; } }
    st.s = Some((n, s)); cx.put(st); let mut p = [0.0; 2]; let mut v = vec![]; for i in 0..n { p[0] += l[i] * s[i][0].sin(); p[1] -= l[i] * s[i][0].cos(); for (k, x) in [("x", p[0]), ("y", p[1]), ("angle", s[i][0].to_degrees())] { v.push((format!("{k}{}", i + 1), x as f32)); } }
    ok(Signal::single(fps(cx.e), [("x".to_string(), p[0] as f32), ("y".to_string(), p[1] as f32)].into_iter().chain(v)))
}
/// Falls for `dt` seconds from height `h` at speed `v`. Returns the hardest landing, if any.
fn fall(h: &mut f64, v: &mut f64, g: f64, bounce: f64, still: f64, dt: f64) -> Option<f64> {
    let (mut left, mut hit) = (dt, None); if *h <= 0.0 && *v <= 0.0 { *h = 0.0; *v = 0.0; return None; }
    for _ in 0..64 { let speed = (*v * *v + 2.0 * g * *h).sqrt(); let t = if g > 0.0 { (*v + speed) / g } else if *v < 0.0 { *h / -*v } else { f64::MAX };
        if t > left { *h = (*h + *v * left - 0.5 * g * left * left).max(0.0); *v -= g * left; return hit; }
        left -= t; *h = 0.0; hit = Some(speed.max(hit.unwrap_or(0.0))); *v = speed * bounce; if *v <= still { *v = 0.0; return hit; } }
    // More landings than anyone could see in one frame: it lies still.
    *v = 0.0; hit
}
fn bouncing_ball(cx: &mut Cx) -> Res {
    #[derive(Default)] struct B { s: Option<[f64; 2]>, go: Go, rest: f32, since: f32, force: f32 }
    let mut st: Box<B> = cx.take(); let top = cx.f("height").clamp(0.0, 1e4) as f64; let g = cx.f("gravity").clamp(0.0, 1e4) as f64; let full = (2.0 * g * top).sqrt(); let dt = cx.e.dt; let again = cx.f("again"); let lying = st.s.is_some_and(|s| s == [0.0; 2]);
    st.rest = if lying { st.rest + dt } else { 0.0 }; let first = st.s.is_none(); if st.go.hit(cx, "drop") || (lying && again > 0.0 && st.rest >= again) { st.s = None; }
    let fresh = st.s.is_none(); let [mut h, mut v] = st.s.unwrap_or([top, 0.0]); st.since = (st.since + dt).min(1e6); if first { st.since = 1e6; }
    let hit = if fresh { None } else { fall(&mut h, &mut v, g, cx.f("bounce").clamp(0.0, 1.0) as f64, full * 0.03, dt as f64) }; let force = hit.map_or(0.0, |x| if full > 0.0 { (x / full).min(1.0) as f32 } else { 0.0 }); if hit.is_some() { st.since = 0.0; st.force = force; } st.s = Some([h, v]);
    // Flat just after landing, long while fast. The width keeps the volume the same.
    let flat = st.force * (-st.since / 0.05).exp(); let fast = if full > 0.0 { (v.abs() / full).min(1.0) as f32 } else { 0.0 }; let y = (1.0 + cx.f("squash").clamp(0.0, 1.0) * (fast * fast * 0.5 * (1.0 - flat) - flat * 0.8)).max(0.1); let down = (h <= 0.0 && v == 0.0) as u8 as f32; cx.put(st);
    single(cx, &[("height", h as f32), ("speed", v as f32), ("hit", hit.is_some() as u8 as f32), ("force", force), ("tall", y), ("wide", y.sqrt().recip()), ("resting", down)])
}

// ----- bodies and crowds -----
/// Electric trace of one beat, `t` seconds from its peak. `k` shortens the slow waves when the heart is fast.
fn trace(t: f32, k: f32) -> f32 { 0.12 * bell(t, -0.17 * k, 0.035 * k) - 0.12 * bell(t, -0.035 * k, 0.014) + bell(t, 0.0, 0.017) - 0.22 * bell(t, 0.036 * k, 0.015) + 0.26 * bell(t, 0.29 * k, 0.06 * k) }
/// The squeeze of the heart: a strong beat and a softer one after it.
fn squeeze(t: f32, k: f32) -> f32 { bell(t, 0.09 * k, 0.06 * k) + 0.55 * bell(t, 0.36 * k, 0.085 * k) }
fn heartbeat(cx: &mut Cx) -> Res {
    #[derive(Default)] struct H { p: f64, n: u32, begun: bool }
    let mut st: Box<H> = cx.take(); let x = cx.sig(0).map_or(0.0, |s| s.last(0)); let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 }; let rate = lerp(cx.f("rate").clamp(1.0, 300.0), cx.f("excited").clamp(1.0, 300.0), x);
    // A calm heart speeds up while breathing in; on top of that no two beats are equal.
    let breath = (cx.e.abs_time / 4.3).fract() as f32 * TAU; let odd = hash01(st.n as f64 * 1.37 + cx.f("seed") as f64 * 7.77) as f32 * 2.0 - 1.0; let v = cx.f("variation").clamp(0.0, 1.0) * (1.0 - 0.7 * x); let bpm = rate * (1.0 + v * 0.5 * (0.6 * breath.sin() + 0.4 * odd));
    let first = !std::mem::replace(&mut st.begun, true); if !first { st.p += cx.e.dt as f64 * bpm as f64 / 60.0; } let beat = st.p >= 1.0; if beat { st.n = st.n.wrapping_add(1); st.p = st.p.fract(); }
    let len = 60.0 / bpm; let k = len.clamp(0.1, 1.2).sqrt(); let t = st.p as f32 * len; let v = [("pulse", (squeeze(t, k) + squeeze(t - len, k)).min(1.0)), ("trace", trace(t, k) + trace(t - len, k)), ("beat", beat as u8 as f32), ("bpm", bpm), ("ramp", st.p as f32)]; cx.put(st); single(cx, &v)
}
fn fireflies(cx: &mut Cx) -> Res {
    #[derive(Default)] struct F { v: Vec<f64>, go: Go, n: u32 }
    let mut st: Box<F> = cx.take(); let n = cx.i("count").clamp(1, 1000) as usize; let seed = cx.f("seed") as f64; let tau = std::f64::consts::TAU; if st.go.hit(cx, "scatter") { st.v.clear(); st.n = st.n.wrapping_add(1); }
    let salt = seed * 31.7 + st.n as f64 * 1009.0; st.v.truncate(n); for i in st.v.len()..n { st.v.push(hash01(i as f64 * 1.013 + salt)); }
    let rate = cx.f("rate").clamp(0.0, 20.0) as f64; let spread = cx.f("spread").clamp(0.0, 1.0) as f64; let pull = cx.f("sync").clamp(0.0, 2.0) as f64 * rate * 0.5; let near = cx.m("follow") == "neighbours"; let own: Vec<f64> = (0..n).map(|i| rate * (1.0 + spread * (hash01(i as f64 * 2.071 + seed * 13.3) * 2.0 - 1.0))).collect();
    // The middle of all of them on the circle: its direction is the common moment, its length how much they agree.
    let mean = |v: &[f64]| { let (s, c) = v.iter().map(|p| (p * tau).sin_cos()).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1)); (s / n as f64, c / n as f64) };
    let dt = (cx.e.dt as f64).min(0.25); let steps = (dt * (rate + pull * tau) / 0.1).ceil().clamp(1.0, 400.0); let h = dt / steps;
    for _ in 0..steps as usize { let (s, c) = mean(&st.v); let old = near.then(|| st.v.clone()); for (i, p) in st.v.iter_mut().enumerate() { let d = match &old { Some(o) => ((o[(i + n - 1) % n] - *p) * tau).sin() + ((o[(i + 1) % n] - *p) * tau).sin(), None => { let (a, b) = (*p * tau).sin_cos(); s * b - c * a } }; *p = (*p + (own[i] + pull * d) * h).rem_euclid(1.0); } }
    let flash = cx.f("flash").clamp(0.01, 1.0); let glow = |p: f64| { let q = p as f32 / flash; if q < 0.15 { smooth(q / 0.15) } else { (1.0 - (q - 0.15) / 0.85).max(0.0).powi(2) } }; let (s, c) = mean(&st.v); let agree = (s * s + c * c).sqrt() as f32; let mut o = Signal::new(fps(cx.e));
    if cx.m("layout") == "samples" { o.push("light", st.v.iter().map(|p| glow(*p)).collect()); o.push("phase", st.v.iter().map(|p| *p as f32).collect()); o.push("together", vec![agree; n]); } else { for (i, p) in st.v.iter().enumerate() { o.push(format!("light{}", i + 1), vec![glow(*p)]); } o.push("together", vec![agree]); }
    cx.info(format!("{:.0}% together", agree * 100.0)); cx.put(st); ok(o)
}

// ----- sky and weather -----
/// Days from 1970-01-01 to a date of the common calendar.
fn days(y: i64, m: i64, d: i64) -> i64 { let y = if m <= 2 { y - 1 } else { y }; let c = y.div_euclid(400); let q = y - c * 400; let n = (153 * ((m + 9) % 12) + 2) / 5 + d - 1; c * 146097 + q * 365 + q / 4 - q / 100 + n - 719468 }
/// Height and compass direction of the sun and the moon in degrees, and the moon's phase (0 new, 0.5 full).
/// `t` is seconds since 1970 in universal time. Good to a fraction of a degree for centuries around now.
fn sky(t: f64, lat: f64, lon: f64) -> ([f64; 2], [f64; 2], f64) {
    let d = t / 86400.0 - 10957.5; let r = |a: f64, b: f64| (a + (b * d) % 360.0).to_radians(); let (g, m, e, f) = (r(357.529, 0.98560028), r(134.963, 13.064993), r(297.850, 12.190749), r(93.272, 13.229350)); let tilt = 23.439f64.to_radians();
    let sun = r(280.459, 0.98564736) + (1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians(); let moon = r(218.316, 13.176396) + (6.289 * m.sin() + 1.274 * (2.0 * e - m).sin() + 0.658 * (2.0 * e).sin() - 0.186 * g.sin()).to_radians(); let up = (5.128 * f.sin()).to_radians();
    let (sp, cp) = lat.to_radians().sin_cos();
    let see = |l: f64, b: f64| { let ra = (l.sin() * tilt.cos() - b.tan() * tilt.sin()).atan2(l.cos()); let (sd, cd) = (b.sin() * tilt.cos() + b.cos() * tilt.sin() * l.sin()).clamp(-1.0, 1.0).asin().sin_cos(); let (sh, ch) = (r(280.46061837, 360.98564736629) + lon.to_radians() - ra).sin_cos(); [(sp * sd + cp * cd * ch).clamp(-1.0, 1.0).asin().to_degrees(), (-cd * sh).atan2(cp * sd - sp * cd * ch).to_degrees().rem_euclid(360.0)] };
    // The moon is near enough that standing on the surface, not in the centre, lowers it a little.
    let mut mo = see(moon, up); mo[0] -= 0.95 * mo[0].to_radians().cos(); (see(sun, 0.0), mo, ((moon - sun) / std::f64::consts::TAU).rem_euclid(1.0))
}
fn sun_and_moon(cx: &mut Cx) -> Res {
    let t = if cx.m("when") == "now" { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) } else { days(cx.i("year").clamp(1, 9999) as i64, cx.i("month").clamp(1, 12) as i64, cx.i("day").clamp(1, 31) as i64) as f64 * 86400.0 + (cx.f("hour").clamp(-1e5, 1e5) - cx.f("zone").clamp(-24.0, 24.0)) as f64 * 3600.0 };
    let t = t + cx.e.abs_time * cx.f("speed").clamp(-1e4, 1e4) as f64 * 3600.0; let (s, m, p) = sky(t, cx.f("lat").clamp(-90.0, 90.0) as f64, cx.f("lon").clamp(-360.0, 360.0) as f64); let h = s[0] as f32; let phase = p as f32;
    let name = ["new moon", "waxing crescent", "first quarter", "waxing moon", "full moon", "waning moon", "last quarter", "waning crescent"][(p * 8.0 + 0.5) as usize % 8]; cx.info(format!("sun {h:.0} degrees, {name}"));
    // The two rotations make a light, which shines along its -Z, come from the sun with north at -Z.
    single(cx, &[("sun_height", h), ("sun_compass", s[1] as f32), ("daylight", smooth((h + 8.0) / 20.0)), ("golden", bell(h, 2.0, 5.0)), ("sun_rx", -h), ("sun_ry", (180.0 - s[1]) as f32), ("moon_height", m[0] as f32), ("moon_compass", m[1] as f32), ("moon_phase", phase), ("moon_lit", (1.0 - (phase * TAU).cos()) * 0.5)])
}
fn weather(cx: &mut Cx) -> Res {
    #[derive(Default)] struct W { n: u32, wait: f32, age: f32, near: f32, due: Vec<(f32, f32)>, begun: bool }
    let mut st: Box<W> = cx.take(); let t = cx.e.abs_time; let seed = (cx.f("seed").clamp(-1e4, 1e4) * 7.31) as f64; let slow = t / cx.f("change").clamp(0.1, 1e6) as f64; let n = |p: f64, k: f32| (crate::noise::noise3((p % 1e5) as f32 + 0.37, seed as f32 + 0.13, k) * 1.6).clamp(-1.0, 1.0);
    // One slow number, how bad it is, drives everything, so that the parts agree with each other.
    let bad = (cx.f("storm").clamp(0.0, 1.0) * 1.2 - 0.1 + 0.55 * n(slow, 0.5)).clamp(0.0, 1.0); let cloud = smooth((bad - 0.05) / 0.6); let rain = smooth((bad - 0.45) / 0.45); let gust = n(t / 2.7, 11.5) * 0.6 + n(t / 0.9, 23.5) * 0.4; let wind = ((0.08 + 0.72 * bad * bad + 0.12 * n(slow * 3.0, 31.5)) * (1.0 + cx.f("gusts").clamp(0.0, 1.0) * gust)).clamp(0.0, 1.0);
    let warm = (0.62 + 0.3 * n(slow * 0.6, 41.5) - 0.3 * rain - 0.1 * wind).clamp(0.0, 1.0); let from = (n(slow * 0.5, 51.5) * 200.0 + 200.0).rem_euclid(360.0);
    if !st.begun { st.begun = true; st.age = 1e6; } st.age = (st.age + cx.e.dt).min(1e6); st.wait = (st.wait + cx.e.dt).min(0.25); let mut boom = 0f32; for d in &mut st.due { d.0 -= cx.e.dt; if d.0 <= 0.0 { boom = boom.max(d.1); } } st.due.retain(|d| d.0 > 0.0);
    // Lightning is drawn sixty times a second whatever the frame rate. Thunder follows after its way through the air.
    let odds = cx.f("lightning").clamp(0.0, 10.0) * smooth((bad - 0.65) / 0.35) / 60.0; while st.wait >= 1.0 / 60.0 { st.wait -= 1.0 / 60.0; st.n = st.n.wrapping_add(1); let r = |k: f64| hash01(st.n as f64 * 1.001 + seed * 977.0 + k * 1e7) as f32; if st.age > 0.35 && r(1.0) < odds { let near = r(2.0); st.age = 0.0; st.near = near; if st.due.len() < 32 { st.due.push((lerp(5.0, 0.4, near), lerp(0.25, 1.0, near))); } } }
    let a = st.age; let flash = [(0.0, 1.0), (0.09, 0.5), (0.17, 0.8)].iter().filter(|s| a >= s.0).map(|s| s.1 * (-(a - s.0) / 0.05).exp()).fold(0.0, f32::max) * lerp(0.4, 1.0, st.near); cx.put(st);
    cx.info(if bad > 0.75 { "storm" } else if rain > 0.15 { "rain" } else if cloud > 0.6 { "cloudy" } else if cloud > 0.2 { "some clouds" } else { "clear" }.into());
    single(cx, &[("badness", bad), ("cloud", cloud), ("rain", rain), ("wind", wind), ("wind_from", from), ("warmth", warm), ("lightning", if flash < 1e-4 { 0.0 } else { flash }), ("thunder", boom)])
}

// ----- rhythm and chance -----
fn polyrhythm(cx: &mut Cx) -> Res {
    let text = cx.s("counts"); let mut c: Vec<i64> = vec![]; for w in text.split([' ', ',', ':', '/']).filter(|w| !w.is_empty()) { match w.parse::<i64>() { Ok(n) if (1..=256).contains(&n) => if !c.contains(&n) { c.push(n); }, _ => return Err(format!("'{w}' is not a count from 1 to 256; write counts like 3 4 5")) } } if c.is_empty() { return Err("write counts like 3 4 5".into()); } c.truncate(64);
    let mut st: Box<HashMap<i64, i64>> = cx.take(); let (t, bps) = tempo(cx); let p = t * bps / cx.f("beats").clamp(0.01, 1e4) as f64 + cx.f("phase").clamp(-1e4, 1e4) as f64; let fade = cx.f("fade").clamp(0.0, 1.0); let mut o = Signal::new(fps(cx.e)); let (mut hits, mut trig, mut ramp, mut glow) = (0, vec![], vec![], vec![]);
    for n in &c { let x = p * *n as f64 + 1e-6; let k = x.floor(); let go = st.insert(*n, k as i64) != Some(k as i64); let r = (x - k) as f32; hits += go as i32; trig.push(go as u8 as f32); ramp.push(r); glow.push(if fade > 0.0 { (1.0 - r / fade).max(0.0).powi(2) } else { go as u8 as f32 }); }
    st.retain(|n, _| c.contains(n)); cx.put(st); for (on, tail, v) in [(cx.b("trigs"), "_trig", trig), (cx.b("levels"), "_level", glow), (cx.b("ramps"), "_ramp", ramp)] { if on { for (n, v) in c.iter().zip(v) { o.push(format!("n{n}{tail}"), vec![v]); } } }
    o.push("together", vec![hits as f32]); o.push("bar", vec![(p + 1e-9).rem_euclid(1.0) as f32]); ok(o)
}
/// States and where each may go: `name: next weight, next weight`. A state without a line of its own is an ending.
fn chances(text: &str) -> Result<Vec<(String, Vec<(usize, f64)>)>, String> {
    let mut v: Vec<(String, Vec<(usize, f64)>)> = vec![]; let lines: Vec<(&str, &str)> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split_once(':').map(|(a, b)| (a.trim(), b.trim())).filter(|l| !l.0.is_empty()).ok_or_else(|| format!("write each state as name: next chance, next chance, not '{l}'"))).collect::<Result<_, _>>()?;
    for (n, _) in &lines { if v.iter().any(|s| s.0 == *n) { return Err(format!("'{n}' is there twice")); } v.push((n.to_string(), vec![])); }
    for (i, (_, l)) in lines.iter().enumerate() { for w in l.split(',').map(str::trim).filter(|w| !w.is_empty()) { let (n, c) = match w.rsplit_once(char::is_whitespace) { Some((n, c)) => (n.trim(), c.parse::<f64>().ok().filter(|c| c.is_finite() && *c >= 0.0).ok_or_else(|| format!("'{c}' is not a chance; write a number after '{n}'"))?), None => (w, 1.0) }; let k = v.iter().position(|s| s.0 == n).unwrap_or_else(|| { v.push((n.to_string(), vec![])); v.len() - 1 }); v[i].1.push((k, c)); } }
    if v.is_empty() { return Err("write states like calm: calm 3, storm 1".into()); } if v.len() > 256 { return Err("256 states at most".into()); } Ok(v)
}
fn markov(cx: &mut Cx) -> Res {
    #[derive(Default)] struct M { now: Option<String>, level: HashMap<String, f32>, t: f32, len: f32, age: f32, n: u32, on: bool, p: Option<f32> }
    let s = chances(&cx.node().text)?; let mut st: Box<M> = cx.take(); let seed = cx.f("seed") as f64; let dt = cx.e.dt; if pressed(&mut st.p, cx.f("restart")) { st.now = None; st.n = 0; } let at = |n: &Option<String>| n.as_ref().and_then(|n| s.iter().position(|s| s.0 == *n));
    let (every, vary) = (cx.f("every").clamp(0.01, 1e6), cx.f("vary").clamp(0.0, 0.95)); let long = |n: u32| every * (1.0 + vary * (hash01(n as f64 * 3.11 + seed * 5.3) as f32 * 2.0 - 1.0)); let old = at(&st.now); let mut k = old.unwrap_or(0); let mut jumps = 0; if old.is_none() { st.t = 0.0; st.age = 0.0; st.len = long(st.n); } else { st.age += dt; }
    if let Some(i) = cx.sig(0) { if let Some(c) = i.ch.first() { for v in &c.v { if rose(&mut st.on, *v > 0.5) { jumps += 1; } } } } else if old.is_some() { st.t += dt; }
    if old.is_none() { jumps = 0; } let mut left = 1000; loop { if jumps > 0 { jumps -= 1; } else if cx.sig(0).is_none() && st.t >= st.len { st.t -= st.len; } else { break; } left -= 1; if left == 0 { st.t = 0.0; break; }
        st.n = st.n.wrapping_add(1); st.len = long(st.n); let next = &s[k].1; let sum: f64 = next.iter().map(|n| n.1).sum(); if sum > 0.0 { let mut r = hash01(st.n as f64 * 1.37 + seed * 7.77) * sum; let mut to = k; for (i, c) in next { if *c > 0.0 { to = *i; if r < *c { break; } r -= c; } } k = to; } }
    let moved = old.is_some_and(|o| o != k); if moved { st.age = 0.0; } st.now = Some(s[k].0.clone()); let fade = cx.f("fade").max(0.0); let d = if fade > 0.0 { dt / fade } else { 1.0 }; let first = old.is_none(); let mut o = Signal::new(fps(cx.e));
    for (i, (n, _)) in s.iter().enumerate() { let to = (i == k) as u8 as f32; let l = st.level.entry(n.clone()).or_insert(to); *l = if first { to } else { *l + (to - *l).clamp(-d, d) }; o.push(n.clone(), vec![*l]); }
    st.level.retain(|n, _| s.iter().any(|s| s.0 == *n)); o.push("state", vec![k as f32]); o.push("changed", vec![moved as u8 as f32]); o.push("age", vec![st.age]); o.dedup(); cx.info(s[k].0.clone()); cx.put(st); ok(o)
}

// ----- timing helpers -----
fn snap_to_beat(cx: &mut Cx) -> Res {
    #[derive(Default)] struct B { k: Option<i64>, held: f32, raw: f32, armed: f32, on: bool }
    let s = need(cx, 0)?; let n = s.len().max(1); let (now, bps) = tempo(cx); let every = cx.f("every").clamp(0.01, 1e4) as f64; let late = cx.f("late").clamp(0.0, 1.0) as f64; let trig = cx.m("treat") == "triggers"; let one = 1.0 / s.rate.max(1.0) as f64; let start = if s.sliced { now - (n - 1) as f64 * one } else if n > 1 { 0.0 } else { now }; let mut i = 0;
    stateful(cx, false, |b: &mut B, x, _| {
        let p = (start + (i % n) as f64 * one) * bps / every + 1e-6; i += 1; let k = p.floor() as i64; let first = b.k.is_none(); let beat = b.k != Some(k); b.k = Some(k); let just = (p - p.floor()) * every < late;
        if !trig { let new = x != b.raw; b.raw = x; if first || beat || (new && just) { b.held = x; } return b.held; }
        if rose(&mut b.on, x > 0.5) { b.armed = x; } if b.armed > 0.0 && ((beat && !first) || just) { std::mem::take(&mut b.armed) } else { 0.0 }
    })
}
fn predict(cx: &mut Cx) -> Res {
    #[derive(Default)] struct P { s: Option<[f64; 3]> }
    let (ahead, soft, most, bend) = (cx.f("ahead").clamp(0.0, 10.0) as f64, cx.f("smooth").clamp(0.0, 10.0) as f64, cx.f("most").max(0.0), cx.m("assume") == "bend");
    // Smoothing two or three times over tells the value, its speed and its bend without storing any history.
    stateful(cx, false, |p: &mut P, x, dt| {
        let dt = (dt as f64).max(1e-6); let a = if soft > 0.0 { 1.0 - (-dt / soft).exp() } else { 1.0 }.clamp(1e-9, 0.9); let b = 1.0 - a; let s = p.s.get_or_insert([x as f64; 3]); let mut v = x as f64; for s in s.iter_mut() { *s += (v - *s) * a; v = *s; } let [q, r, u] = *s; let m = ahead / dt;
        let y = if bend { 3.0 * (q - r) + u + a / (2.0 * b * b) * ((6.0 - 5.0 * a) * q - 2.0 * (5.0 - 4.0 * a) * r + (4.0 - 3.0 * a) * u) * m + 0.5 * (a / b).powi(2) * (q - 2.0 * r + u) * m * m } else { 2.0 * q - r + a / b * (q - r) * m } as f32; if most > 0.0 { y.clamp(x - most, x + most) } else { y }
    })
}

impl OpDef { fn bars(self) -> Self { self.f("bpm", "BPM (0 = timeline)", 0.0, 0.0, 240.0).menu("clock", "Clock", "absolute timeline") } }
pub fn register(v: &mut Vec<OpDef>) {
    let (g, t, r) = ("Generate", "Time", "Rhythm"); let o = |ty, grp, help, f: CookFn| def(S, ty, grp, help, f).always();
    v.extend([
        o("pendulum", g, "A weight swinging on an arm, or several hanging from each other, which tumble in ways nobody can foresee. x and y follow the end; input 1 pushes.", pendulum).ins(0, 1).int("arms", "Arms", 2, 1, 4).f("length", "Arm length", 1.0, 0.1, 5.0).f("taper", "Next arm length", 1.0, 0.5, 2.0).f("angle", "Start angle (degrees)", 120.0, -180.0, 180.0).f("gravity", "Gravity", 9.8, 0.0, 30.0).f("friction", "Friction", 0.0, 0.0, 2.0).f("push", "Push (degrees per second)", 180.0, -720.0, 720.0).pulse("kick", "Push now").pulse("reset", "Restart"),
        o("bouncing_ball", g, "A ball that drops and bounces until it lies still, with a trigger for every landing. Use tall and wide to squash a picture or object. Input 1 drops it again.", bouncing_ball).ins(0, 1).f("height", "Drop height", 1.0, 0.0, 5.0).f("gravity", "Gravity", 5.0, 0.0, 30.0).f("bounce", "Bounciness", 0.8, 0.0, 1.0).f("squash", "Squash and stretch", 0.5, 0.0, 1.0).f("again", "Drop again after (seconds, 0 = never)", 1.0, 0.0, 10.0).pulse("drop", "Drop now"),
        o("heartbeat", g, "A living heart: a soft double pulse to scale or light things with, and the trace of a heart monitor. Input 1, from 0 to 1, excites it.", heartbeat).ins(0, 1).f("rate", "Calm (beats per minute)", 66.0, 30.0, 200.0).f("excited", "Excited (beats per minute)", 140.0, 30.0, 200.0).f("variation", "Irregular", 0.15, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0),
        o("fireflies", g, "Many lights that blink on their own and slowly fall into step, like fireflies in a tree. A trigger on input 1 scatters them.", fireflies).ins(0, 1).int("count", "Lights", 24, 1, 500).f("rate", "Blinks per second", 0.8, 0.0, 5.0).f("spread", "Difference between them", 0.04, 0.0, 1.0).f("sync", "Pull together", 0.25, 0.0, 1.0).menu("follow", "Each one follows", "everyone neighbours").f("flash", "Flash length (part of a blink)", 0.5, 0.01, 1.0).menu("layout", "Output", "channels samples").f("seed", "Seed", 1.0, 0.0, 100.0).pulse("scatter", "Scatter"),
        o("sun_and_moon", t, "Where the sun and the moon stand at any place and time, how light it is, and the phase of the moon. Set a light's rotation to sun_rx and sun_ry to get real sunlight.", sun_and_moon).f("lat", "Latitude (north is positive)", 51.5, -90.0, 90.0).f("lon", "Longitude (east is positive)", 0.0, -180.0, 180.0).menu("when", "Time", "now set").int("year", "Year", 2026, 1900, 2100).int("month", "Month", 6, 1, 12).int("day", "Day", 21, 1, 31).f("hour", "Hour", 12.0, 0.0, 24.0).f("zone", "Clock is ahead of UTC by (hours)", 0.0, -12.0, 14.0).f("speed", "Run ahead (hours per second)", 0.0, 0.0, 24.0),
        o("weather_signal", g, "Weather that slowly changes its mind: cloud, rain, wind, warmth, lightning, and thunder a moment later. Everything fits together, to give a scene a mood.", weather).f("change", "Seconds between moods", 20.0, 1.0, 600.0).f("storm", "Calm to stormy", 0.4, 0.0, 1.0).f("gusts", "Gusts", 0.5, 0.0, 1.0).f("lightning", "Lightning per second", 0.5, 0.0, 5.0).f("seed", "Seed", 1.0, 0.0, 100.0),
        o("polyrhythm", r, "Several counts sharing one bar, such as 3 against 4. Each count gets a trigger, a fading level and a ramp; together tells how many hit at once.", polyrhythm).str("counts", "Counts", "3 4 5").f("beats", "Bar length (beats)", 4.0, 0.25, 32.0).f("fade", "Fade (part of a step)", 0.8, 0.0, 1.0).f("phase", "Start in the bar", 0.0, 0.0, 1.0).tog("trigs", "Triggers", true).tog("levels", "Levels", true).tog("ramps", "Ramps", true).page("Clock").bars(),
        o("markov_signal", r, "Wanders between states you name, with your own chances for what comes next. Each state fades in and out as a channel. Input 1, if connected, decides when to move on.", markov).ins(0, 1).text("# state: next chance, next chance\ncalm: calm 2, rising 3\nrising: storm 2, calm 1\nstorm: storm 1, falling 3\nfalling: calm 3, rising 1\n").f("every", "Seconds per step", 2.0, 0.1, 30.0).f("vary", "Uneven steps", 0.3, 0.0, 0.95).f("fade", "Fade (seconds)", 0.5, 0.0, 5.0).f("seed", "Seed", 1.0, 0.0, 100.0).pulse("restart", "Restart"),
        o("snap_to_beat", r, "Holds changes back until the next beat, so whatever you press or play lands in time.", snap_to_beat).ins(1, 1).menu("treat", "Channels are", "values triggers").f("every", "Every (beats)", 1.0, 0.25, 16.0).f("late", "Still in time when late by (beats)", 0.1, 0.0, 0.5).page("Clock").bars(),
        o("predict_signal", t, "Guesses where a value will be in a moment, to hide the delay of cameras, trackers and sensors.", predict).ins(1, 1).f("ahead", "Look ahead (seconds)", 0.1, 0.0, 1.0).f("smooth", "Smoothing (seconds)", 0.05, 0.0, 1.0).menu("assume", "Assume it keeps its", "speed bend").f("most", "Most change (0 = any)", 0.0, 0.0, 5.0),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NodeId, ROOT, Value};
    fn eng() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("GPU")); e.offline = true; e }
    fn num(e: &mut Engine, i: NodeId, n: &str, v: f32) { assert!(e.g.get_mut(i).unwrap().set(n, Value::Num(v as f64)), "{n}"); }
    fn txt(e: &mut Engine, i: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(i).unwrap().set(n, Value::Str(v.into())), "{n}"); }
    fn add(e: &mut Engine, ty: &str, p: &[(&str, f32)], ins: &[NodeId]) -> NodeId { let i = e.g.create(ROOT, ty, None, [0.0; 2]).unwrap(); for (n, v) in p { num(e, i, n, *v); } for (k, s) in ins.iter().enumerate() { e.g.connect(*s, 0, i, k).unwrap(); } i }
    fn tick(e: &mut Engine, i: NodeId) -> Arc<Signal> { e.step(1.0 / 60.0); let s = match e.output(i, 0) { Out::Signal(s) => s, _ => panic!("{:?}", e.error(i)) }; assert_eq!(e.error(i), None); e.finish(); s }
    fn runs(e: &mut Engine, i: NodeId, n: usize, c: &str) -> Vec<f32> { (0..n).map(|_| tick(e, i).val(c).unwrap_or_else(|| panic!("no {c}"))).collect() }
    fn most(v: &[f32]) -> f32 { v.iter().copied().fold(f32::MIN, f32::max) }
    fn least(v: &[f32]) -> f32 { v.iter().copied().fold(f32::MAX, f32::min) }

    #[test] fn pendulum_keeps_its_energy() {
        for n in 1..=4 { let l = [1.0, 0.8, 0.6, 0.5]; let mut s: Arms = [[2.0, 0.0]; 4]; let energy = |s: &Arms| { let (mut e, mut v, mut y) = (0.0, [0.0; 2], 0.0); for i in 0..n { v[0] += l[i] * s[i][1] * s[i][0].cos(); v[1] += l[i] * s[i][1] * s[i][0].sin(); y -= l[i] * s[i][0].cos(); e += 0.5 * (v[0] * v[0] + v[1] * v[1]) + 9.8 * y; } e }; let a = energy(&s); for _ in 0..480 * 20 { swing_step(&mut s, n, &l, 9.8, 1.0 / 480.0); } assert!((energy(&s) - a).abs() < 0.1, "{n} arms: {a} became {}", energy(&s)); }
        // A small swing of one metre takes two seconds.
        let mut e = eng(); let p = add(&mut e, "pendulum", &[("arms", 1.0), ("angle", 5.0)], &[]); let v = runs(&mut e, p, 1200, "x"); let ups = v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count(); assert!((9..=11).contains(&ups), "{ups}");
        num(&mut e, p, "friction", 2.0); runs(&mut e, p, 900, "x"); let s = tick(&mut e, p); assert!(s.val("x").unwrap().abs() < 1e-3 && (s.val("y").unwrap() + 1.0).abs() < 1e-3); e.pulse(p, "kick"); assert!(most(&runs(&mut e, p, 30, "x")) > 0.2);
    }
    #[test] fn ball_lands_and_rests() {
        // From 1 high with gravity 2 the first landing is after exactly one second.
        let (mut h, mut v) = (1.0, 0.0); assert_eq!(fall(&mut h, &mut v, 2.0, 0.5, 0.0, 0.999), None); let f = fall(&mut h, &mut v, 2.0, 0.5, 0.0, 0.001 + 0.5).unwrap(); assert!((f - 2.0).abs() < 1e-9 && (h - 0.25).abs() < 1e-6, "{f} {h}");
        let mut e = eng(); let b = add(&mut e, "bouncing_ball", &[("again", 0.0)], &[]); let mut hits = vec![]; for _ in 0..1200 { let s = tick(&mut e, b); let g = |n: &str| s.val(n).unwrap(); assert!(g("height") >= 0.0 && g("tall") > 0.0 && (g("tall") * g("wide").powi(2) - 1.0).abs() < 1e-3); if g("hit") > 0.0 { hits.push(g("force")); } } assert!(hits.len() > 5 && (hits[0] - 1.0).abs() < 1e-3 && hits.windows(2).all(|w| w[1] < w[0]), "{hits:?}"); assert_eq!(tick(&mut e, b).val("resting"), Some(1.0));
        num(&mut e, b, "again", 0.5); assert_eq!(most(&runs(&mut e, b, 60, "height")), 1.0); num(&mut e, b, "bounce", 1.0); e.pulse(b, "drop"); runs(&mut e, b, 600, "height"); assert!(most(&runs(&mut e, b, 200, "height")) > 0.98, "never gets tired");
    }
    #[test] fn heart_rate() {
        let mut e = eng(); let k = add(&mut e, "constant_signal", &[("value0", 0.0)], &[]); let h = add(&mut e, "heartbeat", &[("rate", 60.0), ("excited", 120.0)], &[k]); let n: f32 = runs(&mut e, h, 3600, "beat").iter().sum(); assert!((57.0..=63.0).contains(&n), "{n}"); num(&mut e, k, "value0", 1.0); let n: f32 = runs(&mut e, h, 3600, "beat").iter().sum(); assert!((116.0..=124.0).contains(&n), "{n}");
        let v = runs(&mut e, h, 300, "trace"); assert!(most(&v) > 0.8 && most(&v) < 1.1 && least(&v) < -0.05); let v = runs(&mut e, h, 300, "pulse"); assert!(most(&v) > 0.9 && least(&v) < 0.1 && v.windows(2).all(|w| (w[1] - w[0]).abs() < 0.5), "smooth enough to scale with");
    }
    #[test] fn fireflies_agree() {
        for f in ["everyone", "neighbours"] { let mut e = eng(); let l = add(&mut e, "fireflies", &[], &[]); txt(&mut e, l, "follow", f); let a = tick(&mut e, l).val("together").unwrap(); let b = runs(&mut e, l, 2400, "together")[2399]; if f == "everyone" { assert!(a < 0.5 && b > 0.9, "{a} {b}"); e.pulse(l, "scatter"); assert!(tick(&mut e, l).val("together").unwrap() < 0.6); } num(&mut e, l, "sync", 0.0); let v = runs(&mut e, l, 2400, "together"); assert!(least(&v) < 0.5, "drift apart when nothing pulls"); }
        let mut e = eng(); let l = add(&mut e, "fireflies", &[("count", 7.0)], &[]); assert_eq!(tick(&mut e, l).ch.len(), 8); txt(&mut e, l, "layout", "samples"); let s = tick(&mut e, l); assert_eq!((s.ch.len(), s.len()), (3, 7));
    }
    #[test] fn sky_is_right() {
        let at = |y, m, d, h: f64| days(y, m, d) as f64 * 86400.0 + h * 3600.0; assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(1969, 12, 31)), (0, 11017, -1));
        let (s, _, _) = sky(at(2024, 6, 20, 12.03), 51.48, 0.0); assert!((s[0] - 61.96).abs() < 0.1 && (s[1] - 180.0).abs() < 1.5, "solstice noon {s:?}"); let (s, _, _) = sky(at(2024, 3, 20, 6.1), 0.0, 0.0); assert!(s[0].abs() < 1.5 && (s[1] - 90.0).abs() < 1.0, "equinox sunrise in the east {s:?}");
        let (s, m, p) = sky(at(2024, 4, 8, 18.3), 25.3, -104.1); assert!((s[0] - m[0]).abs() < 0.7 && (s[1] - m[1]).abs() < 2.0 && !(0.01..0.99).contains(&p), "total eclipse in Mexico {s:?} {m:?} {p}"); assert!((sky(at(2024, 6, 22, 1.13), 0.0, 0.0).2 - 0.5).abs() < 0.01, "full moon");
        let mut e = eng(); let n = add(&mut e, "sun_and_moon", &[("hour", 17.0)], &[]); txt(&mut e, n, "when", "set"); let s = tick(&mut e, n); let g = |n: &str| s.val(n).unwrap() as f64; let m = matrix(glam::Vec3::ZERO, glam::vec3(g("sun_rx") as f32, g("sun_ry") as f32, 0.0), glam::Vec3::ONE); let d = m.transform_vector3(glam::Vec3::NEG_Z); let (h, c) = (g("sun_height").to_radians(), g("sun_compass").to_radians()); let from = glam::vec3((h.cos() * c.sin()) as f32, h.sin() as f32, (-h.cos() * c.cos()) as f32); assert!((d + from).length() < 1e-3 && g("daylight") == 1.0, "light travels away from the sun");
        num(&mut e, n, "hour", 0.0); assert_eq!(tick(&mut e, n).val("daylight"), Some(0.0)); num(&mut e, n, "lat", 80.0); assert!(tick(&mut e, n).val("daylight").unwrap() > 0.9, "midnight sun");
    }
    #[test] fn weather_fits_together() {
        let mut e = eng(); let w = add(&mut e, "weather_signal", &[("change", 5.0), ("storm", 1.0), ("lightning", 2.0)], &[]); let (mut flashes, mut booms, mut was) = (0, 0, 0.0); for _ in 0..3600 { let s = tick(&mut e, w); let g = |n: &str| s.val(n).unwrap(); assert!(s.ch.iter().filter(|c| c.name != "wind_from").all(|c| (0.0..=1.0).contains(&c.v[0]))); assert!(g("rain") <= g("cloud") + 1e-6, "no rain from a clear sky"); if g("lightning") > 0.3 && was < 0.01 { flashes += 1; } was = g("lightning"); booms += (g("thunder") > 0.0) as i32; } assert!(flashes > 5 && (flashes - booms).abs() <= 6, "{flashes} {booms}");
        num(&mut e, w, "storm", 0.0); runs(&mut e, w, 400, "rain"); assert!(most(&runs(&mut e, w, 1200, "lightning")) == 0.0); num(&mut e, w, "storm", 0.5); let v = runs(&mut e, w, 6000, "cloud"); assert!(most(&v) - least(&v) > 0.5, "the default changes");
    }
    #[test] fn counts_share_a_bar() {
        // 4 beats at 120 make a bar of two seconds.
        let mut e = eng(); let p = add(&mut e, "polyrhythm", &[("bpm", 120.0)], &[]); tick(&mut e, p); let (mut n, mut all) = ([0.0; 3], 0); for _ in 0..1200 { let s = tick(&mut e, p); for (n, c) in n.iter_mut().zip(["n3_trig", "n4_trig", "n5_trig"]) { *n += s.val(c).unwrap(); } all += (s.val("together") == Some(3.0)) as i32; } assert_eq!((n, all), ([30.0, 40.0, 50.0], 10));
        txt(&mut e, p, "counts", "3 x"); e.step(0.1); e.output(p, 0); assert!(e.error(p).is_some_and(|x| x.contains("'x'"))); txt(&mut e, p, "counts", ""); e.step(0.1); e.output(p, 0); assert!(e.error(p).is_some());
    }
    #[test] fn states_follow_their_chances() {
        let mut e = eng(); let m = add(&mut e, "markov_signal", &[("every", 0.05), ("vary", 0.0), ("fade", 0.0)], &[]); e.g.get_mut(m).unwrap().text = "a: b\nb: a 3, c 1\nc: a\n".into(); let mut n = [0; 3]; let mut was = 0; for _ in 0..12000 { let s = tick(&mut e, m); let k = s.val("state").unwrap() as usize; assert_eq!(s.ch[..3].iter().map(|c| c.v[0]).sum::<f32>(), 1.0); if s.val("changed") == Some(1.0) { assert!(k != was); n[k] += 1; } was = k; } assert!(n[0] > 1500 && (n[2] as f32 / n[1] as f32 - 0.25).abs() < 0.04, "{n:?}");
        e.g.get_mut(m).unwrap().text = "a: end\n".into(); runs(&mut e, m, 60, "state"); assert_eq!(tick(&mut e, m).val("end"), Some(1.0), "a state without a line is an ending"); assert!(chances("a b").is_err() && chances("a: b x").is_err() && chances("").is_err() && chances("a: b\na: c").is_err());
        let k = add(&mut e, "constant_signal", &[("value0", 0.0)], &[]); let m = add(&mut e, "markov_signal", &[("fade", 0.0)], &[k]); e.g.get_mut(m).unwrap().text = "a: b\nb: a\n".into(); assert_eq!(most(&runs(&mut e, m, 300, "state")), 0.0, "waits for the trigger"); num(&mut e, k, "value0", 1.0); assert_eq!(tick(&mut e, m).val("state"), Some(1.0)); assert_eq!(least(&runs(&mut e, m, 60, "state")), 1.0);
    }
    #[test] fn lands_on_the_beat() {
        // One beat is 30 frames. Frame counting starts with the first step.
        let mut e = eng(); let k = add(&mut e, "constant_signal", &[("value0", 0.0)], &[]); let t = add(&mut e, "snap_to_beat", &[("bpm", 120.0)], &[k]); let v = add(&mut e, "snap_to_beat", &[("bpm", 120.0)], &[k]); txt(&mut e, t, "treat", "triggers"); let mut hits = vec![]; let mut moves = vec![]; let mut last = 0.0;
        for f in 0..200 { if f == 40 { num(&mut e, k, "value0", 1.0); } if f == 45 { num(&mut e, k, "value0", 0.0); } if f == 121 { num(&mut e, k, "value0", 1.0); } e.step(1.0 / 60.0); let at = (e.abs_time * 60.0).round() as i64; let get = |e: &mut Engine, i| match e.output(i, 0) { Out::Signal(s) => s.last(0), _ => panic!() }; if get(&mut e, t) > 0.0 { hits.push(at); } let x = get(&mut e, v); if x != last { moves.push(at); last = x; } e.finish(); }
        assert!(hits.len() == 2 && hits[0] == 60 && (120..124).contains(&hits[1]), "a short press waits, a slightly late one passes: {hits:?}"); assert!(moves.len() == 1 && (120..124).contains(&moves[0]), "{moves:?}");
    }
    #[test] fn sees_ahead() {
        let mut e = eng(); let l = add(&mut e, "lfo", &[("freq", 0.5)], &[]); for bend in ["speed", "bend"] { let p = add(&mut e, "predict_signal", &[], &[l]); txt(&mut e, p, "assume", bend); let (mut a, mut b) = (vec![], vec![]); for _ in 0..400 { e.step(1.0 / 60.0); for (i, v) in [(l, &mut a), (p, &mut b)] { let Out::Signal(s) = e.output(i, 0) else { panic!() }; v.push(s.last(0)); } e.finish(); } let miss = |v: &[f32]| (100..390).map(|i| (v[i] - a[i + 6]).abs()).fold(0.0, f32::max); assert!(miss(&b) < miss(&a) * 0.5, "{bend}: {} against {}", miss(&b), miss(&a)); }
        let k = add(&mut e, "constant_signal", &[("value0", 0.0)], &[]); let p = add(&mut e, "predict_signal", &[("most", 0.2), ("ahead", 1.0)], &[k]); tick(&mut e, p); num(&mut e, k, "value0", 1.0); assert!((tick(&mut e, p).last(0) - 1.0).abs() < 0.201); runs(&mut e, p, 120, "chan1"); assert!((tick(&mut e, p).last(0) - 1.0).abs() < 1e-3, "settles");
    }
    #[test] fn missing_inputs_are_named() { let mut e = eng(); for t in ["snap_to_beat", "predict_signal"] { let i = add(&mut e, t, &[], &[]); e.step(0.1); e.output(i, 0); assert!(e.error(i).is_some(), "{t}"); } }
}
