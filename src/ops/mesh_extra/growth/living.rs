//! Things that grow: roots, shells, supershapes and coral.
use super::*;

// ---------- roots ----------
#[derive(Clone)] struct Twig { p: Vec3, up: u32, /// Round in which it appeared.
    born: u32, kids: u32, /// Share of the thickness, 1 at the base.
    w: f32 }
struct Soil { step: f32, crowd: f32, pull: f32, wiggle: f32, seed: f32, reach: bool }
const TWIGS: usize = 12_000;
/// Marks a twig that ends exactly on a goal, so that smoothing leaves it there even when others branch off it.
const PINNED: u32 = 9;
/// Every goal draws the nearest twig towards it until the twig arrives. Parents always come before children.
fn colonise(starts: &[Vec3], goals: &[Vec3], o: &Soil) -> Vec<Twig> {
    let mut v: Vec<Twig> = starts.iter().map(|p| Twig { p: *p, up: u32::MAX, born: 0, kids: 0, w: 0.0 }).collect(); let mut live: Vec<(Vec3, f32, u32)> = goals.iter().map(|g| (*g, f32::MAX, 0)).collect(); let mut new = 0; let mut sum: Vec<Vec3> = vec![];
    for round in 1..4000u32 {
        for g in live.iter_mut() { for (i, t) in v.iter().enumerate().skip(new) { let d = t.p.distance_squared(g.0); if d < g.1 { g.1 = d; g.2 = i as u32; } } } new = v.len(); let mut ends = vec![];
        live.retain(|g| { let there = g.1 <= o.crowd * o.crowd; if there && o.reach && g.1 > 1e-10 { ends.push((g.0, g.2)); } !there });
        sum.clear(); sum.resize(new, Vec3::ZERO); for g in &live { sum[g.2 as usize] += (g.0 - v[g.2 as usize].p).normalize_or_zero(); }
        for (i, s) in sum.iter().enumerate() { if *s == Vec3::ZERO || v.len() >= TWIGS { continue; } let k = v.len(); let j = Vec3::new(rnd(o.seed, k, 0), rnd(o.seed, k, 1), rnd(o.seed, k, 2)) * 2.0 - 1.0; let d = (s.normalize_or_zero() + Vec3::NEG_Y * o.pull + j * o.wiggle).normalize_or(Vec3::NEG_Y); let p = v[i].p + d * o.step; v[i].kids += 1; v.push(Twig { p, up: i as u32, born: round, kids: 0, w: 0.0 }); }
        // A twig pulled equally from several sides can stall; after a few tries its goals are given up, or joined straight away.
        live.retain(|g| { let stuck = v[g.2 as usize].kids > 4; if stuck && o.reach { ends.push((g.0, g.2)); } !stuck });
        for (p, up) in ends { if v.len() < TWIGS { v.push(Twig { p, up, born: round, kids: PINNED, w: 0.0 }); } }
        if v.len() == new || v.len() >= TWIGS { break; }
    }
    v
}
#[derive(Default)] struct Roots { k: Vec<f32>, shape: String, a: [Option<Arc<Mesh>>; 2], v: Vec<Twig>, /// Runs of twigs, each starting at its fork.
    runs: Vec<Vec<u32>>, last: u32 }
fn arrange(s: &mut Roots) {
    let v = &mut s.v; let n = v.len(); let mut leaf = vec![true; n]; for t in v.iter() { if t.up != u32::MAX { leaf[t.up as usize] = false; } }
    for i in (0..n).rev() { if leaf[i] { v[i].w = 1.0; } let (w, u) = (v[i].w, v[i].up); if u != u32::MAX { v[u as usize].w += w; } }
    let mut heavy = vec![u32::MAX; n]; for i in 0..n { let u = v[i].up; if u != u32::MAX && (heavy[u as usize] == u32::MAX || v[heavy[u as usize] as usize].w < v[i].w) { heavy[u as usize] = i as u32; } }
    for _ in 0..3 { let p: Vec<Vec3> = v.iter().map(|t| t.p).collect(); for i in 0..n { if v[i].up != u32::MAX && heavy[i] != u32::MAX && v[i].kids < PINNED { v[i].p = p[i].lerp((p[v[i].up as usize] + p[heavy[i] as usize]) * 0.5, 0.5); } } }
    // Cross-sections add up where branches meet, a little more than in water pipes.
    let most = v.iter().map(|t| t.w).fold(1.0, f32::max); for t in v.iter_mut() { t.w = (t.w / most).powf(1.0 / 2.2); }
    s.runs.clear(); for i in 0..n { let u = v[i].up; if u != u32::MAX && heavy[u as usize] == i as u32 && v[u as usize].up != u32::MAX { continue; } let mut r = if u == u32::MAX { continue } else { vec![u, i as u32] }; let mut c = i; while heavy[c] != u32::MAX { c = heavy[c] as usize; r.push(c as u32); } s.runs.push(r); }
    s.last = v.iter().map(|t| t.born).max().unwrap_or(0);
}
fn places(m: &Mesh, most: usize) -> Vec<Vec3> { let k = m.pts.len().div_ceil(most.max(1)).max(1); m.pts.iter().step_by(k).map(|p| p.p).filter(|p| p.is_finite()).collect() }
fn g_roots(cx: &mut Cx) -> Res {
    let shape = cx.m("shape").to_string(); let (half, start) = (cx.v3("size").abs() * 0.5, cx.v3("start")); let n = n_(cx, "count", 1).min(5000); let a = [cx.mesh(0).cloned(), cx.mesh(1).cloned()];
    let want = vec![half.x, half.y, half.z, start.x, start.y, start.z, n as f32, cx.f("step"), cx.f("crowd"), cx.f("pull"), cx.f("wiggle"), cx.f("seed")]; let mut s: Box<Roots> = cx.take();
    let same = |x: &Option<Arc<Mesh>>, y: &Option<Arc<Mesh>>| match (x, y) { (Some(x), Some(y)) => Arc::ptr_eq(x, y), (None, None) => true, _ => false };
    if s.k != want || s.shape != shape || !same(&a[0], &s.a[0]) || !same(&a[1], &s.a[1]) {
        let seed = cx.f("seed"); let reach = a[0].is_some(); let goals = match &a[0] { Some(m) => places(m, 5000), None => (0..n).map(|i| { let r = |k| rnd(seed, i, k); let t = r(1) * TAU; half * match shape.as_str() { "box" => Vec3::new(r(0), r(1), r(2)) * 2.0 - 1.0, "disc" => { let e = r(0).sqrt(); Vec3::new(t.cos() * e, 0.0, t.sin() * e) } "ball" => { let y = r(0) * 2.0 - 1.0; let e = (1.0 - y * y).max(0.0).sqrt(); Vec3::new(t.cos() * e, y, t.sin() * e) * r(2).cbrt() } _ => { let k = r(2).cbrt(); let e = r(0).sqrt() * k; Vec3::new(t.cos() * e, 1.0 - 2.0 * k, t.sin() * e) } } }).collect() };
        let starts = match &a[1] { Some(m) => places(m, 200), None => vec![start] }; if starts.is_empty() || goals.is_empty() { cx.put(s); return done(cx, Mesh::default()); }
        // Steps too small for the distance would never arrive.
        let (lo, hi) = starts.iter().chain(&goals).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p))); let step = cx.f("step").max((hi - lo).max_element() / 250.0).max(1e-4);
        let o = Soil { step, crowd: cx.f("crowd").max(step), pull: cx.f("pull").clamp(-3.0, 3.0), wiggle: cx.f("wiggle").clamp(0.0, 1.5), seed, reach }; s.v = colonise(&starts, &goals, &o); arrange(&mut s); s.k = want; s.shape = shape; s.a = a;
    }
    let (tip, base, sides) = (cx.f("tip").abs(), cx.f("thick").abs(), n_(cx, "sides", 3).min(32)); let g = cx.f("grow").clamp(0.0, 1.0) * s.last as f32; let (cb, ct) = (cx.color("base"), cx.color("ends")); let tubes = cx.m("as") == "tubes"; let mut m = Mesh::default();
    let r = |i: u32| { let t = &s.v[i as usize]; let old = ((g - t.born as f32) / (s.last as f32 - t.born as f32).max(1.0)).clamp(0.0, 1.0); tip + (base - tip) * t.w * if g >= s.last as f32 { 1.0 } else { old } };
    for run in &s.runs {
        let mut q: Vec<(Vec3, f32, Vec4)> = vec![]; for (k, i) in run.iter().enumerate() { let t = &s.v[*i as usize]; let part = g - t.born as f32 + 1.0; let mut p = t.p; if k > 0 { if part <= 0.0 { break; } p = q[k - 1].0.lerp(p, part.min(1.0)); } let side = k == 0 && t.up != u32::MAX; let w = if side { s.v[run[1] as usize].w } else { t.w }; q.push((p, if side { r(run[1]).min(r(*i)) } else { r(*i) }, ct.lerp(cb, w.clamp(0.0, 1.0)))); if part < 1.0 { break; } }
        q.dedup_by(|a, b| key(a.0) == key(b.0)); if q.len() < 2 { continue; }
        if tubes { cap(m.pts.len() + mul(&[q.len() + 2, sides + 1]))?; let p: Vec<Vec3> = q.iter().map(|q| q.0).collect(); pipe(&mut m, &p, false, sides, |i| q[i].1, |i| q[i].2); }
        else { let l = q.len() - 1; let v = q.iter().enumerate().map(|(i, q)| { let k = m.pt(q.0, Vec3::Z, Vec2::new(i as f32 / l as f32, 0.0)); m.pts[k as usize].c = q.2; m.pts[k as usize].size = q.1; k }).collect(); m.line(v); }
    }
    let full = s.v.len() >= TWIGS; let forks = s.runs.len(); cx.put(s); offset(cx, &mut m); let r = done(cx, m); note(cx, r, &format!("{forks} branches{}", if full { ", stopped at the limit; use longer steps" } else { "" }))
}

// ---------- seashell ----------
struct Shell { turns: f32, grow: f32, tall: f32, wide: f32, full: f32, ribs: f32, rib: f32, knobs: f32, thick: f32 }
fn seashell(o: &Shell, along: usize, around: usize) -> Mesh {
    let r = (o.grow - 1.0) / (o.grow + 1.0) * o.full; // at 1 each turn of a flat coil just touches the one before
    let skin = |u: f32, v: f32, k: f32| -> Vec3 {
        let a = o.turns * TAU * u; let s = if u <= 0.0 { 0.0 } else { o.grow.powf(o.turns * (u - 1.0)) }; let b = v * TAU; let wave = (a * o.ribs).cos(); let knob = o.knobs * (wave * 0.5 + 0.5).powi(3) * (((b - 0.9).cos() - 1.0) * 12.0).exp();
        let e = r * (1.0 + o.rib * wave * 0.5 + knob - k * 0.9); let (x, y) = (1.0 + e * b.cos(), e * b.sin() * o.wide - o.tall); Vec3::new(a.cos() * x, y, a.sin() * x) * s
    };
    let layer = |k: f32| { let mut m = Mesh::default(); sheet(&mut m, around, along, |v, u| (skin(u, if v >= 1.0 { 0.0 } else { v }, k), Vec3::Y)); m.smooth(); m };
    let mut m = layer(0.0); if o.thick > 0.004 {
        let mut i = layer(o.thick); flip(&mut i); m.append(&i); let k = m.pts.len() as u32; let t = (skin(1.0, 0.0, 0.0) - skin(0.999, 0.0, 0.0)).normalize_or(Vec3::Z);
        for v in 0..=around { let q = v as f32 / around as f32; for d in [0.0, o.thick] { m.pt(skin(1.0, if v == around { 0.0 } else { q }, d), t, Vec2::new(q, 1.0)); } } for v in 0..around as u32 { let a = k + v * 2; face(&mut m, &[a, a + 2, a + 3, a + 1]); }
    } m.compact(); m // the collapsed ring at the tip would be drawn as dots
}
fn g_shell(cx: &mut Cx) -> Res {
    let (al, ar) = (n_(cx, "along", 4).min(400), n_(cx, "around", 4).min(400)); let turns = cx.f("turns").clamp(0.2, 30.0); let rows = ((turns * al as f32).ceil() as usize).max(4); cap(mul(&[rows + 1, ar + 1, 2]))?;
    let o = Shell { turns, grow: cx.f("grow").clamp(1.02, 20.0), tall: cx.f("tall").clamp(-20.0, 20.0), wide: cx.f("wide").clamp(0.05, 20.0), full: cx.f("full").clamp(0.05, 5.0), ribs: cx.f("ribs").round().clamp(0.0, al as f32 / 4.0), rib: cx.f("rib").clamp(0.0, 1.0), knobs: cx.f("knobs").clamp(0.0, 5.0), thick: cx.f("thick").clamp(0.0, 0.9) };
    let mut m = seashell(&o, rows, ar); let (a, b) = (cx.color("low"), cx.color("high")); let bands = cx.f("bands").clamp(-1000.0, 1000.0);
    for p in m.pts.iter_mut() { let (u, v) = (p.uv.y * turns, p.uv.x * TAU); let k = fbm(v.cos() * 0.9, v.sin() * 0.9, u * 1.3, 3, 0.5); let w = ((u * bands + k * 2.2) * TAU).sin(); p.c = a.lerp(b, if bands == 0.0 { 0.0 } else { smoothstep(w * 1.2 + 0.35) }); }
    fit(&mut m, cx.f("size")); offset(cx, &mut m); done(cx, m)
}

// ---------- supershape ----------
/// Distance from the middle at an angle: one formula for circles, polygons, stars and petals.
fn superformula(a: f32, m: f32, n: [f32; 3]) -> f32 { let (s, c) = (m * a / 4.0).sin_cos(); let q = (c.abs() as f64).powf(n[1] as f64) + (s.abs() as f64).powf(n[2] as f64); let r = q.powf(-1.0 / n[0] as f64); if r.is_finite() { r.min(1e4) as f32 } else { 1e4 } }
fn g_supershape(cx: &mut Cx) -> Res {
    let (c, r) = (n_(cx, "cols", 3), n_(cx, "rows", 2)); cap(mul(&[c + 1, r + 1]))?; let hard = |x: f32| if x.abs() < 0.05 { 0.05f32.copysign(x) } else { x.clamp(-200.0, 200.0) }; let set = |k: &str| (cx.f(&format!("m{k}")).clamp(-500.0, 500.0), [hard(cx.f(&format!("n{k}1"))), cx.f(&format!("n{k}2")).clamp(0.0, 200.0), cx.f(&format!("n{k}3")).clamp(0.0, 200.0)]); let (h, v) = (set("h"), set("v")); let ball = cx.f("ball").clamp(0.0, 1.0);
    // Tables per column and row. Angles run from -180 to 180 so that the seam always meets, whatever the number of corners.
    let hs: Vec<(Vec2, f32)> = (0..=c).map(|i| { let a = (i as f32 / c as f32 - 0.5) * TAU; let e = if i == c { -PI } else { a }; (Vec2::new(e.sin(), e.cos()), superformula(a, h.0, h.1)) }).collect();
    let vs: Vec<(Vec2, f32)> = (0..=r).map(|j| { let a = (j as f32 / r as f32 - 0.5) * PI; (if j == 0 || j == r { Vec2::new(0.0, a.signum()) } else { Vec2::new(a.cos(), a.sin()) }, superformula(a, v.0, v.1)) }).collect();
    let top = |t: &[(Vec2, f32)]| t.iter().map(|x| x.1).fold(1e-9, f32::max); let (kh, kv) = (top(&hs), top(&vs)); let mut m = Mesh::default();
    sheet(&mut m, c, r, |x, y| { let (a, ra) = hs[(x * c as f32).round() as usize]; let (b, rb) = vs[(y * r as f32).round() as usize]; let (ra, rb) = (ra / kh, rb / kv); let p = Vec3::new(a.x * ra * b.x * rb, b.y * rb, a.y * ra * b.x * rb); (p.lerp(Vec3::new(a.x * b.x, b.y, a.y * b.x), ball), Vec3::new(a.x * b.x, b.y, a.y * b.x)) });
    fit(&mut m, 2.0); let far = m.pts.iter().map(|p| p.p.length()).fold(1e-9, f32::max); let (lo, hi) = (cx.color("low"), cx.color("high")); for p in m.pts.iter_mut() { p.c = lo.lerp(hi, smoothstep(p.p.length() / far)); }
    let old: Vec<Vec3> = m.pts.iter().map(|p| p.n).collect(); m.smooth(); for (p, o) in m.pts.iter_mut().zip(old) { if p.n.length_squared() < 0.5 { p.n = o; } } m.compact(); let s = cx.v3("rad"); apply(&mut m, Mat4::from_scale(s)); for p in m.pts.iter_mut() { p.n = p.n.normalize_or(Vec3::Y); } offset(cx, &mut m); done(cx, m)
}

// ---------- coral ----------
/// A closed line that lengthens while its points keep their distance, so it has to fold. Lengths are in units of the point spacing.
#[derive(Default)] struct Coral { k: Vec<f32>, p: Vec<Vec2>, /// Where each point stood in the last stored layer.
    from: Vec<u32>, layers: Vec<(Vec<Vec2>, Vec<u32>)>, step: usize, dice: usize, full: bool, /// The finished shape and the settings it belongs to.
    done: Option<(Vec<Value>, Out)> }
const NEW_PT: u32 = u32::MAX;
impl Coral {
    fn start(k: Vec<f32>, r: f32, seed: f32) -> Coral { let n = ((r * TAU) as usize).clamp(8, 400); let p = (0..n).map(|i| { let a = i as f32 / n as f32 * TAU; Vec2::from_angle(-a) * r * (1.0 + 0.1 * (rnd(seed, i, 7) - 0.5)) }).collect(); let mut s = Coral { k, p, ..Default::default() }; s.store(); s }
    fn store(&mut self) { let f = std::mem::take(&mut self.from); self.layers.push((self.p.clone(), f)); self.from = (0..self.p.len() as u32).collect(); }
    /// `near` is the wished distance between folds, `rate` the share of points splitting per step, `room` the radius of the dish (0 = none).
    fn grow(&mut self, near: f32, rate: f32, room: f32, seed: f32, most: usize) {
        let p = &self.p; let n = p.len(); let cell = |q: Vec2| ((q.x / near).floor() as i32, (q.y / near).floor() as i32); let mut order: Vec<((i32, i32), u32)> = p.iter().enumerate().map(|(i, q)| (cell(*q), i as u32)).collect(); order.sort_unstable();
        let mut move_ = vec![Vec2::ZERO; n];
        for i in 0..n {
            let q = p[i]; let (a, b) = (p[(i + n - 1) % n], p[(i + 1) % n]); let mut f = ((a + b) * 0.5 - q) * 0.35; for e in [a, b] { let d = e - q; let l = d.length(); f += d.normalize_or_zero() * (l - 1.0) * 0.3; }
            let (cx, cy) = cell(q); for x in cx - 1..=cx + 1 { let s = order.partition_point(|o| o.0 < (x, cy - 1)); for (c, j) in &order[s..] { if *c > (x, cy + 1) { break; } let j = *j as usize; let gap = i.abs_diff(j); if gap.min(n - gap) < 2 { continue; } let d = q - p[j]; let l = d.length(); if l < near { f += d.normalize_or(Vec2::X) * (1.0 - l / near) * 0.45; } } }
            if room > 0.0 { let l = q.length(); if l > room { f -= q / l * (l - room) * 0.6; } } move_[i] = f.clamp_length_max(0.22);
        }
        for (q, f) in self.p.iter_mut().zip(move_) { *q += f; }
        // Split long pieces, and a few at random to keep it growing. New points go behind point i, so point 0 stays first.
        let (mut o, mut from) = (Vec::with_capacity(n + 32), Vec::with_capacity(n + 32)); let mut room_left = most.saturating_sub(n); self.full = room_left == 0;
        for i in 0..n { let (a, b) = (self.p[i], self.p[(i + 1) % n]); o.push(a); from.push(self.from[i]); self.dice += 1; let l = a.distance(b); if room_left > 0 && (l > 1.6 || (l > 0.5 && rnd(seed, self.dice, 3) < rate)) { o.push((a + b) * 0.5); from.push(NEW_PT); room_left -= 1; } }
        self.p = o; self.from = from; self.step += 1;
    }
}
/// Join the layers into a wall; pieces that split on the way up become fans.
fn tower(l: &[(Vec<Vec2>, Vec<u32>)], scale: f32, high: impl Fn(usize) -> f32) -> Mesh {
    let mut m = Mesh::default(); let top = (l.len().max(2) - 1) as f32; let mut below = 0u32;
    for (k, (p, from)) in l.iter().enumerate() {
        let at = m.pts.len() as u32; let n = p.len(); for i in 0..=n { let q = p[i % n] * scale; m.pt(Vec3::new(q.x, high(k), q.y), Vec3::Y, Vec2::new(i as f32 / n as f32, k as f32 / top)); }
        if k > 0 { let mut i = 0; let mut a = 0u32; while i < n { let mut j = i + 1; while j < n && from[j] == NEW_PT { j += 1; } let mid = i + (j - i) / 2; m.poly(&[below + a, below + a + 1, at + mid as u32]); for t in i..j { m.poly(&[if t < mid { below + a } else { below + a + 1 }, at + t as u32 + 1, at + t as u32]); } i = j; a += 1; } }
        below = at;
    } m.smooth(); m
}
fn g_coral(cx: &mut Cx) -> Res {
    let goal = n_(cx, "steps", 0).min(5000); let fine = cx.f("fine").max(1e-3); let near = cx.f("near").clamp(1.2, 8.0); let (rate, room, seed) = (cx.f("rate").clamp(0.0, 0.5), cx.f("room").max(0.0) / fine, cx.f("seed")); let start = (cx.f("start").abs() / fine).clamp(1.5, 60.0); let most = n_(cx, "most", 10).min(6000); let every = n_(cx, "every", 1);
    let k = vec![fine, near, rate, room, seed, start, most as f32, every as f32]; let mut s: Box<Coral> = cx.take(); if s.k != k || s.step > goal { *s = Coral::start(k, start, seed); }
    if let Some((v, o)) = &s.done && *v == cx.vals { let o = o.clone(); cx.put(s); return Ok(o); }
    // A long growth is spread over several frames, which also shows it growing.
    let mut work = 150_000usize; while s.step < goal && work > 0 && !(s.full && s.step > 0 && s.layers.len() > 600) { s.grow(near, rate, if room > 0.0 { room.max(start) } else { 0.0 }, seed, most); if s.step % every == 0 && s.layers.len() <= 600 { s.store(); } work = work.saturating_sub(s.p.len() + 20); }
    let (h, a, b) = (cx.f("height"), cx.color("low"), cx.color("high")); let mut m = Mesh::default(); let n = s.p.len();
    match cx.m("as") {
        "tower" => { let part = s.step % every != 0; if part { s.store(); } cap(s.layers.iter().map(|l| l.0.len() * 2).sum())?; let last = s.layers.len() - 1; let full = (goal as f32 / every as f32).max(1e-3); let y = |k: usize| (if part && k == last { s.step as f32 / every as f32 } else { k as f32 }) / full * h - h * 0.5; if last > 0 { m = tower(&s.layers, fine, y); } if part { let (_, f) = s.layers.pop().unwrap(); s.from = f; } }
        "wall" => { for i in 0..=n { let q = s.p[i % n] * fine; for v in [0.0, 1.0] { m.pt(Vec3::new(q.x, (v - 0.5) * h, q.y), Vec3::X, Vec2::new(i as f32 / n as f32, v)); } } for i in 0..n as u32 { let a = i * 2; face(&mut m, &[a, a + 2, a + 3, a + 1]); } m.smooth(); }
        _ => { let mut v: Vec<u32> = s.p.iter().enumerate().map(|(i, q)| m.pt(Vec3::new(q.x, 0.0, q.y) * fine, Vec3::Y, Vec2::new(i as f32 / n as f32, 0.0))).collect(); v.push(v[0]); m.line(v); }
    }
    let line = cx.m("as") == "line"; let far = m.pts.iter().map(|p| p.p.length()).fold(1e-9, f32::max); for p in m.pts.iter_mut() { p.c = a.lerp(b, if line { p.p.length() / far } else { p.uv.y }); }
    let (at, full) = (s.step, s.full); let ready = at >= goal || (full && s.layers.len() > 600); offset(cx, &mut m); let r = done(cx, m); s.done = r.as_ref().ok().filter(|_| ready).map(|o| (cx.vals.clone(), o.clone())); cx.put(s); note(cx, r, &format!("{at} of {goal} steps, {n} points around{}", if full { "\nat its largest number of points" } else { "" }))
}

pub fn register(v: &mut Vec<OpDef>) {
    v.extend([
        middle(maker("roots", "Grows roots, veins or a tree that branch out until they have filled a space. Connect points to make them grow to those points, and a second input to choose where they start.", g_roots).ins(0, 2).menu("shape", "Fill a", "cone ball box disc").vec("size", "Size of the space", "xyz", &[2.0], 0.0, 10.0).int("count", "Tips to reach", 500, 1, 5000).vec("start", "Start", "xyz", &[0.0, 1.0, 0.0], -5.0, 5.0).f("grow", "Grown so far", 1.0, 0.0, 1.0).f("step", "Step length", 0.05, 0.01, 0.5).f("crowd", "Space between branches", 0.08, 0.01, 0.5).f("wiggle", "Wiggle", 0.35, 0.0, 1.5).f("pull", "Pull down", 0.15, -1.0, 1.0).f("thick", "Radius at the start", 0.07, 0.0, 0.5).f("tip", "Radius at the tips", 0.005, 0.0, 0.1).int("sides", "Tube sides", 7, 3, 32).f("seed", "Seed", 1.0, 0.0, 100.0).menu("as", "Create", "tubes lines").color("base", "Color at the start", [0.55, 0.36, 0.26, 1.0]).color("ends", "Color at the tips", [1.0, 0.86, 0.62, 1.0])),
        middle(maker("seashell", "A coiled shell with stripes, from a flat ammonite to a tall spire.", g_shell).f("size", "Size", 2.0, 0.0, 10.0).f("turns", "Turns", 7.0, 0.2, 15.0).f("grow", "Growth per turn", 1.75, 1.05, 5.0).f("tall", "Height of the spire", 1.5, 0.0, 6.0).f("full", "Fullness", 1.35, 0.2, 3.0).f("wide", "Stretch of the opening", 1.5, 0.2, 4.0).int("ribs", "Ribs per turn", 11, 0, 40).f("rib", "Rib depth", 0.12, 0.0, 1.0).f("knobs", "Knobs", 0.3, 0.0, 2.0).f("thick", "Shell thickness", 0.08, 0.0, 0.9).f("bands", "Stripes per turn", 3.0, 0.0, 20.0).color("low", "Shell color", [0.97, 0.9, 0.8, 1.0]).color("high", "Stripe color", [0.62, 0.3, 0.2, 1.0]).int("along", "Steps per turn", 72, 4, 200).int("around", "Steps around", 36, 4, 200)),
        middle(maker("supershape", "One formula for countless bodies: flowers, sea urchins, stars, pillows. Move the numbers to morph between them.", g_supershape).vec("rad", "Radius", "xyz", &[1.0], 0.0, 5.0).f("mh", "Corners around", 10.0, 0.0, 30.0).f("nh1", "Swell around", 2.0, 0.05, 10.0).f("nh2", "Shape around A", 6.0, 0.0, 10.0).f("nh3", "Shape around B", 6.0, 0.0, 10.0).f("mv", "Corners up and down", 4.0, 0.0, 30.0).f("nv1", "Swell up and down", 3.0, 0.05, 10.0).f("nv2", "Shape up and down A", 4.0, 0.0, 10.0).f("nv3", "Shape up and down B", 4.0, 0.0, 10.0).f("ball", "Blend to a ball", 0.0, 0.0, 1.0).int("cols", "Columns", 180, 3, 400).int("rows", "Rows", 90, 2, 200).color("low", "Inner color", [0.35, 0.12, 0.5, 1.0]).color("high", "Outer color", [1.0, 0.62, 0.45, 1.0])),
        middle(maker("coral", "A ring that keeps growing and has to fold, without ever touching itself. Stacks into ruffled coral, or draws the winding line.", g_coral).always().menu("as", "Create", "tower wall line").int("steps", "Growth steps", 260, 0, 2000).f("rate", "Growth speed", 0.012, 0.0, 0.1).f("height", "Height", 1.3, 0.0, 5.0).f("start", "Radius at the start", 0.16, 0.0, 1.0).f("room", "Largest radius (0 = free)", 0.0, 0.0, 3.0).f("near", "Space between folds", 3.2, 1.2, 8.0).f("fine", "Point spacing", 0.035, 0.005, 0.2).int("every", "Steps per layer", 4, 1, 50).int("most", "Most points around", 2500, 10, 6000).f("seed", "Seed", 1.0, 0.0, 100.0).color("low", "Color at the bottom", [0.75, 0.16, 0.3, 1.0]).color("high", "Color at the top", [1.0, 0.72, 0.58, 1.0])),
    ]);
}

#[cfg(test)] mod tests {
    use super::{testing::*, *};
    #[test] fn roots_reach_every_point() {
        let mut e = engine(); run(&mut e, "s = add('sphere', 's')\ns.cols = 12\ns.rows = 8\nadd('roots', 'r', 's')\nl = add('roots', 'l', 's')\nl.as = 'lines'\nadd('roots', 'd')\nh = add('roots', 'h')\nh.grow = 0.5\nz = add('roots', 'z')\nz.grow = 0");
        let (s, l) = (get(&mut e, "s"), get(&mut e, "l")); for p in &s.pts { assert!(l.pts.iter().any(|q| q.p.distance(p.p) < 1e-3), "{} was not reached", p.p); } let r = get(&mut e, "r"); closed(&r, "roots");
        let d = get(&mut e, "d"); closed(&d, "roots in a cone"); assert!(d.pts.len() < 120_000, "{}", d.pts.len()); let h = get(&mut e, "h"); closed(&h, "half grown"); assert!(volume(&h) < volume(&d) * 0.7 && h.pts.len() > 100); assert!(get(&mut e, "z").pts.is_empty());
    }
    #[test] fn roots_join_up() {
        let goals: Vec<Vec3> = (0..200).map(|i| Vec3::new(rnd(1.0, i, 0), rnd(1.0, i, 1), rnd(1.0, i, 2)) * 2.0 - 1.0).collect(); let v = colonise(&[Vec3::ZERO], &goals, &Soil { step: 0.05, crowd: 0.08, pull: 0.0, wiggle: 0.3, seed: 1.0, reach: false });
        for (i, t) in v.iter().enumerate().skip(1) { assert!((t.up as usize) < i && t.born > v[t.up as usize].born); assert!(t.p.distance(v[t.up as usize].p) < 0.051); } let ok = goals.iter().filter(|g| v.iter().any(|t| t.p.distance(**g) < 0.081)).count(); assert!(ok >= 195, "{ok} of 200");
    }
    #[test] fn shells() {
        let o = |tall, thick, ribs| Shell { turns: 4.0, grow: 2.0, tall, wide: 1.2, full: 1.1, ribs, rib: 0.2, knobs: 0.3, thick }; for (t, r) in [(0.0, 0.0), (2.0, 9.0)] { let m = seashell(&o(t, 0.1, r), 160, 24); closed(&m, "shell"); let m = seashell(&o(t, 0.0, r), 160, 24); check(&m, "thin shell"); assert_eq!(borders(&m).len(), 1, "one opening"); }
        // Without ribs a turn is an exact enlarged copy of the one before.
        let s = Shell { ribs: 0.0, rib: 0.0, knobs: 0.0, ..o(1.0, 0.0, 0.0) }; let m = seashell(&s, 160, 24); let far = |v: f32| m.pts.iter().filter(|p| p.uv.y == v).map(|p| p.p.length()).fold(0.0, f32::max); near(far(1.0) / far(0.75), 2.0, 1e-3, "growth");
    }
    #[test] fn supershapes() {
        near(superformula(0.7, 0.0, [1.0; 3]), 1.0, 1e-6, "circle"); let mut e = engine(); run(&mut e, "add('supershape', 'a')\nb = add('supershape', 'b')\nb.ball = 1\nb.rady = 2\nc = add('supershape', 'c')\nc.mh = 5\nc.nh1 = 0.3\nc.nh2 = 1\nc.nh3 = 2");
        for n in ["a", "b", "c"] { let m = get(&mut e, n); closed(&m, n); assert_eq!(euler(&m), 2, "{n}"); } let b = get(&mut e, "b"); near(volume(&b), 4.0 / 3.0 * PI * 2.0, 0.02, "ellipsoid"); let mut d = (*b).clone(); d.compact(); assert_eq!(d.pts.len(), b.pts.len());
    }
    #[test] fn coral_never_touches_itself() {
        for (rate, room) in [(0.012, 0.0), (0.05, 14.0), (0.5, 0.0)] {
            let mut s = Coral::start(vec![], 4.5, 1.0); let n0 = s.p.len(); for i in 0..220 { s.grow(2.6, rate, room, 1.0, 1500); if i % 4 == 3 { s.store(); } } let p = &s.p; let n = p.len(); assert!(n > n0 * 3, "{n} points"); let mut bad = 0;
            for i in 0..n { for j in i + 2..n { if i == 0 && j == n - 1 { continue; } bad += crosses(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) as usize; } } assert_eq!(bad, 0, "rate {rate}: the line crosses itself");
            let t = tower(&s.layers, 1.0, |k| k as f32); check(&t, "tower"); let b = borders(&t); assert_eq!(b.len(), 2, "the wall has gaps"); let c = t.prims.iter().map(|q| { let c = centre(&t, q); t.face_normal(q).dot(Vec3::new(c.x, 0.0, c.z)) }).sum::<f32>(); assert!(c > 0.0, "inside out");
        }
    }
    #[test] fn finished_coral_is_not_built_again() {
        let mut e = engine(); run(&mut e, "a = add('coral', 'a')\na.steps = 30"); for _ in 0..20 { e.step(1.0 / 60.0); get(&mut e, "a"); } let a = get(&mut e, "a"); e.step(1.0 / 60.0); assert!(Arc::ptr_eq(&a, &get(&mut e, "a")));
        run(&mut e, "op('a').par.steps = 40"); e.step(1.0 / 60.0); let b = get(&mut e, "a"); assert!(b.pts.len() > a.pts.len(), "it still answers to its settings");
    }
    #[test] fn coral_grows_step_by_step() {
        let mut e = engine(); run(&mut e, "a = add('coral', 'a')\na.steps = 90\nb = add('coral', 'b')\nb.steps = 30\nw = add('coral', 'w')\nw.as = 'wall'\nl = add('coral', 'l')\nl.as = 'line'\nl.steps = 0"); for _ in 0..5 { e.step(0.016); } for k in [31, 50, 90] { run(&mut e, &format!("op('b').par.steps = {k}")); get(&mut e, "b"); } let (a, b) = (get(&mut e, "a"), get(&mut e, "b"));
        assert!(a.pts.iter().map(|p| p.p).eq(b.pts.iter().map(|p| p.p)), "growing in parts must end in the same shape"); near(a.bounds().1.y, 0.65, 1e-4, "height"); let w = get(&mut e, "w"); let c = w.prims.iter().map(|q| { let c = centre(&w, q); w.face_normal(q).dot(Vec3::new(c.x, 0.0, c.z)) }).sum::<f32>(); assert!(c > 0.0, "wall inside out"); assert_eq!(get(&mut e, "l").prims.len(), 1);
    }
}
