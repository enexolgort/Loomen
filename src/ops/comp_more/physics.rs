//! Rigid bodies: balls, boxes and a floor, solved in small fixed steps so the same start always gives the same motion.
use super::*;
use glam::Mat3;

#[derive(Clone, Copy, PartialEq, Debug)] pub enum Shape { Ball, Box, Floor }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Kind { Moving, Fixed, Driven }
#[derive(Clone, Debug)]
pub struct Body { pub shape: Shape, pub kind: Kind, pub pos: Vec3, pub rot: Quat, pub vel: Vec3, pub spin: Vec3, /// Half size of a box; a ball's radius in x.
    pub half: Vec3, pub mass: f32, pub bounce: f32, pub grip: f32, /// Speed of the hardest hit since the last read.
    pub hit: f32 }
impl Body {
    pub fn new(shape: Shape, half: Vec3, pos: Vec3) -> Body { Body { shape, kind: Kind::Moving, pos, rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO, half: half.max(Vec3::splat(0.002)), mass: 1.0, bounce: 0.0, grip: 0.5, hit: 0.0 } }
    fn free(&self) -> bool { self.kind == Kind::Moving && self.shape != Shape::Floor }
    fn inv_mass(&self) -> f32 { if self.free() { 1.0 / self.mass.clamp(1e-3, 1e6) } else { 0.0 } }
    fn inv_inertia(&self) -> Mat3 {
        if !self.free() { return Mat3::ZERO; } let (k, h) = (self.inv_mass(), self.half);
        let d = match self.shape { Shape::Ball => Vec3::splat(2.5 / (h.x * h.x)), _ => 3.0 / Vec3::new(h.y * h.y + h.z * h.z, h.x * h.x + h.z * h.z, h.x * h.x + h.y * h.y) } * k;
        let r = Mat3::from_quat(self.rot); r * Mat3::from_diagonal(d) * r.transpose()
    }
    fn reach(&self) -> Vec3 { match self.shape { Shape::Ball => Vec3::splat(self.half.x), _ => { let r = Mat3::from_quat(self.rot); r.x_axis.abs() * self.half.x + r.y_axis.abs() * self.half.y + r.z_axis.abs() * self.half.z } } }
}
/// A touching point: anchors on both bodies in their own space, gap, and the impulses that carry over between steps.
#[derive(Clone, Copy, Debug)] struct Touch { la: Vec3, lb: Vec3, ra: Vec3, rb: Vec3, gap: f32, adj: f32, push: f32, rub: [f32; 2], most: f32, speed: f32 }
#[derive(Clone, Debug)] struct Pair { a: usize, b: usize, n: Vec3, t: [Vec3; 2], grip: f32, bounce: f32, pts: Vec<Touch> }
#[derive(Clone, Copy, Debug)] pub struct Force { pub how: How, pub at: Vec3, pub dir: Vec3, pub power: f32, pub range: f32 }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum How { Push, Pull, Swirl, Slow }
pub struct World { pub bodies: Vec<Body>, pairs: Vec<Pair>, pub gravity: Vec3, pub forces: Vec<Force>, pub drag: f32, pub detail: usize }
const MARGIN: f32 = 0.02;

/// Gap and direction (from a to b) with world points on both surfaces.
type Hit = (Vec3, Vec3, f32);
fn floor_hits(b: &Body, y: f32) -> Vec<Hit> {
    if b.shape == Shape::Ball { let p = b.pos - Vec3::Y * b.half.x; return if p.y - y < MARGIN { vec![(Vec3::new(p.x, y, p.z), p, p.y - y)] } else { vec![] }; }
    let mut v: Vec<Hit> = (0..8).map(|i| { let s = |k: i32| if i >> k & 1 == 1 { 1.0 } else { -1.0 }; let p = b.pos + b.rot * (b.half * Vec3::new(s(0), s(1), s(2))); (Vec3::new(p.x, y, p.z), p, p.y - y) }).filter(|h| h.2 < MARGIN).collect();
    v.sort_by(|a, b| a.2.total_cmp(&b.2)); v.truncate(4); v
}
fn ball_box(ball: &Body, bx: &Body) -> Option<(Vec3, Hit)> {
    let l = bx.rot.inverse() * (ball.pos - bx.pos); let c = l.clamp(-bx.half, bx.half); let d = l - c; let len = d.length(); let r = ball.half.x;
    // The direction goes from the box to the ball.
    let (n, on, gap) = if len > 1e-6 { (d / len, c, len - r) } else { let room = bx.half - l.abs(); let k = if room.x <= room.y && room.x <= room.z { 0 } else if room.y <= room.z { 1 } else { 2 }; let mut n = Vec3::ZERO; n[k] = if l[k] < 0.0 { -1.0 } else { 1.0 }; let mut on = l; on[k] = bx.half[k] * n[k]; (n, on, -room[k] - r) };
    if gap > MARGIN { return None; } let n = bx.rot * n; Some((n, (bx.pos + bx.rot * on, ball.pos - n * r, gap)))
}
fn box_box(a: &Body, b: &Body) -> Option<(Vec3, Vec<Hit>)> {
    let (ma, mb) = (Mat3::from_quat(a.rot), Mat3::from_quat(b.rot)); let d = b.pos - a.pos;
    let gap = |n: Vec3| { let e = |m: &Mat3, h: Vec3| (m.x_axis.dot(n) * h.x).abs() + (m.y_axis.dot(n) * h.y).abs() + (m.z_axis.dot(n) * h.z).abs(); d.dot(n).abs() - e(&ma, a.half) - e(&mb, b.half) };
    let best = |m: &Mat3| (0..3).map(|i| (i, gap(m.col(i)))).max_by(|x, y| x.1.total_cmp(&y.1).then(y.0.cmp(&x.0))).unwrap();
    let (fa, fb) = (best(&ma), best(&mb)); if fa.1 > MARGIN || fb.1 > MARGIN { return None; }
    let mut edge: Option<(usize, usize, f32, Vec3)> = None;
    for i in 0..3 { for j in 0..3 { let x = ma.col(i).cross(mb.col(j)); if x.length_squared() < 1e-4 { continue; } let n = x.normalize(); let g = gap(n); if g > MARGIN { return None; } if edge.is_none_or(|e| g > e.2) { edge = Some((i, j, g, if n.dot(d) < 0.0 { -n } else { n })); } } }
    // Faces give several points and rest quietly, so an edge must be clearly better to win.
    let size = a.half.min_element().min(b.half.min_element()); let face = fa.1.max(fb.1);
    if let Some((i, j, g, n)) = edge && g > face + 0.05 * size {
        let mut p = a.pos; for k in 0..3 { if k != i { p += ma.col(k) * a.half[k] * if ma.col(k).dot(n) > 0.0 { 1.0 } else { -1.0 }; } }
        let mut q = b.pos; for k in 0..3 { if k != j { q += mb.col(k) * b.half[k] * if mb.col(k).dot(n) > 0.0 { -1.0 } else { 1.0 }; } }
        let (u, v, w) = (ma.col(i), mb.col(j), p - q); let (uv, uw, vw) = (u.dot(v), u.dot(w), v.dot(w)); let k = (1.0 - uv * uv).max(1e-6);
        let s = ((uv * vw - uw) / k).clamp(-a.half[i], a.half[i]); let t = ((vw - uv * uw) / k).clamp(-b.half[j], b.half[j]); return Some((n, vec![(p + u * s, q + v * t, g)]));
    }
    // Clip the facing side of one box against the sides of the other's.
    let swap = fb.1 > fa.1 + 0.02 * size; let (r, mr, o, mo, i) = if swap { (b, &mb, a, &ma, fb.0) } else { (a, &ma, b, &mb, fa.0) };
    let to = o.pos - r.pos; let n = if mr.col(i).dot(to) < 0.0 { -mr.col(i) } else { mr.col(i) };
    let k = (0..3).max_by(|x, y| mo.col(*x).dot(n).abs().total_cmp(&mo.col(*y).dot(n).abs()).then(y.cmp(x))).unwrap(); let s = if mo.col(k).dot(n) > 0.0 { -1.0 } else { 1.0 };
    let (u, v) = ((k + 1) % 3, (k + 2) % 3); let c = o.pos + mo.col(k) * o.half[k] * s;
    let mut poly: Vec<Vec3> = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].iter().map(|(x, y)| c + mo.col(u) * o.half[u] * *x + mo.col(v) * o.half[v] * *y).collect();
    for ax in [(i + 1) % 3, (i + 2) % 3] { for sg in [1.0, -1.0] {
        let m = mr.col(ax) * sg; let lim = m.dot(r.pos) + r.half[ax]; let mut out = vec![];
        for q in 0..poly.len() { let (p0, p1) = (poly[q], poly[(q + 1) % poly.len()]); let (d0, d1) = (p0.dot(m) - lim, p1.dot(m) - lim); if d0 <= 0.0 { out.push(p0); } if (d0 < 0.0 && d1 > 0.0) || (d0 > 0.0 && d1 < 0.0) { out.push(p0 + (p1 - p0) * (d0 / (d0 - d1))); } }
        poly = out; } }
    let top = n.dot(r.pos) + r.half[i];
    let mut v: Vec<Hit> = poly.into_iter().filter_map(|p| { let g = p.dot(n) - top; (g < MARGIN).then_some(if swap { (p, p - n * g, g) } else { (p - n * g, p, g) }) }).collect();
    if v.len() > 4 { v = widest(v, n); }
    if v.is_empty() { None } else { Some((if swap { -n } else { n }, v)) }
}
/// Four points that hold up a surface about as well as all of them.
fn widest(v: Vec<Hit>, n: Vec3) -> Vec<Hit> {
    let pick = |f: &dyn Fn(&Hit) -> f32| (0..v.len()).max_by(|a, b| f(&v[*a]).total_cmp(&f(&v[*b])).then(b.cmp(a))).unwrap();
    let a = pick(&|h| -h.2); let pa = v[a].0; let b = pick(&|h| h.0.distance_squared(pa)); let pb = v[b].0; let area = |h: &Hit| (pb - pa).cross(h.0 - pa).dot(n);
    let c = pick(&area); let d = pick(&|h| -area(h)); let mut k = vec![a, b, c, d]; k.sort(); k.dedup(); k.into_iter().map(|i| v[i]).collect()
}

/// Acceleration of a body from gravity and the force fields around it.
fn pull(gravity: Vec3, forces: &[Force], b: &Body) -> Vec3 {
    let mut a = gravity;
    for f in forces { let d = f.at - b.pos; let l = d.length(); let w = if f.range > 0.0 { (1.0 - l / f.range).max(0.0) } else { 1.0 } * f.power; if w == 0.0 { continue; }
        a += match f.how { How::Push => f.dir * w, How::Pull => d.normalize_or_zero() * w, How::Swirl => f.dir.cross(-d).normalize_or_zero() * w, How::Slow => -b.vel * w.clamp(0.0, 60.0) }; }
    a
}

impl World {
    pub fn new() -> World { World { bodies: vec![], pairs: vec![], gravity: Vec3::new(0.0, -9.81, 0.0), forces: vec![], drag: 0.0, detail: 8 } }
    fn find(&self) -> Vec<Pair> {
        let b = &self.bodies; let mut order: Vec<(f32, f32, usize)> = vec![]; let mut out = vec![]; let mut add = |i: usize, j: usize, n: Vec3, v: Vec<Hit>| {
            if v.is_empty() { return; } let (a, c) = (&b[i], &b[j]); let t0 = n.any_orthonormal_vector(); let (ia, ic) = (a.rot.inverse(), c.rot.inverse());
            let pts = v.into_iter().map(|(p, q, gap)| Touch { la: ia * (p - a.pos), lb: ic * (q - c.pos), ra: p - a.pos, rb: q - c.pos, gap, adj: gap - (q - p).dot(n), push: 0.0, rub: [0.0; 2], most: 0.0, speed: 0.0 }).collect();
            out.push(Pair { a: i, b: j, n, t: [t0, n.cross(t0)], grip: (a.grip * c.grip).max(0.0).sqrt(), bounce: a.bounce.max(c.bounce).clamp(0.0, 1.0), pts }); };
        for (i, x) in b.iter().enumerate() { if x.shape == Shape::Floor { for (j, y) in b.iter().enumerate() { if y.free() { add(i, j, Vec3::Y, floor_hits(y, x.pos.y)); } } } else { let r = x.reach().x + MARGIN; order.push((x.pos.x - r, x.pos.x + r, i)); } }
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        for (k, (_, hi, i)) in order.iter().enumerate() { for (lo, _, j) in &order[k + 1..] { if lo > hi { break; }
            let (i, j) = (*i.min(j), *i.max(j)); let (x, y) = (&b[i], &b[j]); if !x.free() && !y.free() { continue; } let (r, d) = (x.reach() + y.reach() + MARGIN, (x.pos - y.pos).abs()); if d.y > r.y || d.z > r.z { continue; }
            match (x.shape, y.shape) {
                (Shape::Ball, Shape::Ball) => { let d = y.pos - x.pos; let l = d.length(); let g = l - x.half.x - y.half.x; if g < MARGIN { let n = if l > 1e-6 { d / l } else { Vec3::Y }; add(i, j, n, vec![(x.pos + n * x.half.x, y.pos - n * y.half.x, g)]); } }
                (Shape::Ball, _) => if let Some((n, h)) = ball_box(x, y) { add(i, j, -n, vec![(h.1, h.0, h.2)]); },
                (_, Shape::Ball) => if let Some((n, h)) = ball_box(y, x) { add(i, j, n, vec![h]); },
                _ => if let Some((n, v)) = box_box(x, y) { add(i, j, n, v); } } } }
        out.sort_by_key(|p| (p.a, p.b)); out
    }
    /// Advance by one fixed step.
    pub fn step(&mut self, dt: f32) {
        let mut pairs = self.find(); if !dt.is_finite() || dt <= 0.0 { return; }
        // Touching points that were there a moment ago keep their impulses: this is what lets piles settle.
        for p in pairs.iter_mut() { if let Ok(k) = self.pairs.binary_search_by_key(&(p.a, p.b), |q| (q.a, q.b)) { let old = &self.pairs[k]; if old.n.dot(p.n) < 0.9 { continue; } let tol = (self.bodies[p.b].half.min_element() * 0.3).powi(2).max(1e-6); let mut used = [false; 8];
            for t in p.pts.iter_mut() { let near = old.pts.iter().enumerate().filter(|(i, _)| *i < 8 && !used[*i]).map(|(i, o)| (i, o.lb.distance_squared(t.lb))).min_by(|a, b| a.1.total_cmp(&b.1)); if let Some((i, d)) = near && d < tol { used[i] = true; let o = &old.pts[i]; t.push = o.push; let w = old.t[0] * o.rub[0] + old.t[1] * o.rub[1]; t.rub = [w.dot(p.t[0]), w.dot(p.t[1])]; } } } }
        let b = &mut self.bodies; let im: Vec<f32> = b.iter().map(|b| b.inv_mass()).collect(); let ii: Vec<Mat3> = b.iter().map(|b| b.inv_inertia()).collect();
        let rel = |b: &[Body], p: &Pair, t: &Touch| b[p.b].vel + b[p.b].spin.cross(t.rb) - b[p.a].vel - b[p.a].spin.cross(t.ra);
        let push = |b: &mut [Body], p: &Pair, t: &Touch, j: Vec3| { b[p.a].vel -= j * im[p.a]; b[p.a].spin -= ii[p.a] * t.ra.cross(j); b[p.b].vel += j * im[p.b]; b[p.b].spin += ii[p.b] * t.rb.cross(j); };
        let weight = |p: &Pair, t: &Touch, d: Vec3| { let (x, y) = (t.ra.cross(d), t.rb.cross(d)); let k = im[p.a] + im[p.b] + x.dot(ii[p.a] * x) + y.dot(ii[p.b] * y); if k > 0.0 { 1.0 / k } else { 0.0 } };
        for p in pairs.iter_mut() { let q = p.clone(); for t in p.pts.iter_mut() { t.speed = rel(b, &q, t).dot(q.n); } }
        let n = self.detail.clamp(1, 64); let h = dt / n as f32; let accel: Vec<Vec3> = b.iter().map(|x| pull(self.gravity, &self.forces, x)).collect();
        // A stiff but damped spring pushes overlapping bodies apart without launching them.
        let hz = (0.25 / h).min(30.0); let om = std::f32::consts::TAU * hz; let zeta = 10.0; let (a1, a2) = (2.0 * zeta + h * om, h * om * (2.0 * zeta + h * om)); let a3 = 1.0 / (1.0 + a2); let soft = (om / a1, a2 * a3, a3);
        for _ in 0..n {
            for (i, x) in b.iter_mut().enumerate() { if im[i] > 0.0 { x.vel = (x.vel + accel[i] * h) / (1.0 + self.drag * h); x.spin /= 1.0 + (self.drag + 0.02) * h; } }
            for p in &pairs { for t in &p.pts { push(b, p, t, p.n * t.push + p.t[0] * t.rub[0] + p.t[1] * t.rub[1]); } }
            for relax in [false, true] {
                for p in pairs.iter_mut() { let q = Pair { pts: vec![], ..p.clone() };
                    for t in p.pts.iter_mut() {
                        let gap = (b[q.b].pos + b[q.b].rot * t.lb - b[q.a].pos - b[q.a].rot * t.la).dot(q.n) + t.adj;
                        let (bias, ms, is) = if gap > 0.0 { (gap / h, 1.0, 0.0) } else if relax { (0.0, 1.0, 0.0) } else { ((soft.0 * gap).max(-4.0), soft.1, soft.2) };
                        let v = rel(b, &q, t).dot(q.n); let new = (t.push - weight(&q, t, q.n) * ms * (v + bias) - is * t.push).max(0.0); let d = new - t.push; t.push = new; t.most = t.most.max(new); push(b, &q, t, q.n * d);
                    }
                    for t in p.pts.iter_mut() { let v = rel(b, &q, t); let old = t.rub; let mut w = [0.0; 2]; for k in 0..2 { w[k] = old[k] - weight(&q, t, q.t[k]) * v.dot(q.t[k]); } let l = (w[0] * w[0] + w[1] * w[1]).sqrt(); let lim = q.grip * t.push; if l > lim { let s = lim / l.max(1e-12); w = [w[0] * s, w[1] * s]; } t.rub = w; push(b, &q, t, q.t[0] * (w[0] - old[0]) + q.t[1] * (w[1] - old[1])); }
                }
                if !relax { for (i, x) in b.iter_mut().enumerate() { if im[i] == 0.0 && x.kind != Kind::Driven { continue; } x.pos += x.vel * h; let s = x.spin * h; x.rot = (Quat::from_scaled_axis(s) * x.rot).normalize(); } }
            }
        }
        for p in pairs.iter_mut() { let q = Pair { pts: vec![], ..p.clone() }; for t in p.pts.iter_mut() {
            if t.most <= 0.0 { continue; } if t.speed < -0.2 { for k in [q.a, q.b] { b[k].hit = b[k].hit.max(-t.speed); } }
            if q.bounce > 0.0 && t.speed < -0.5 { let v = rel(b, &q, t).dot(q.n); let new = (t.push - weight(&q, t, q.n) * (v + q.bounce * t.speed)).max(0.0); let d = new - t.push; t.push = new; push(b, &q, t, q.n * d); } } }
        // Nothing may ever become infinite, whatever forces are asked for.
        for x in b.iter_mut() { x.vel = x.vel.clamp_length_max(500.0); x.spin = x.spin.clamp_length_max(200.0); if !(x.pos.is_finite() && x.vel.is_finite() && x.spin.is_finite() && x.rot.is_finite()) { x.pos = Vec3::ZERO; x.vel = Vec3::ZERO; x.spin = Vec3::ZERO; x.rot = Quat::IDENTITY; } }
        self.pairs = pairs;
    }
}

// ---------- operators ----------
const MAX_BODIES: usize = 3000;
const MAX_STEPS: usize = 8;
/// One copy of a body component: where it starts, and how its drawing sits on the solid.
struct Spec { key: (NodeId, usize), body: Body, scale: Vec3, center: Vec3, color: [f32; 4] }
/// Where the world last put the copies of a body component.
#[derive(Default)] struct Poses { tick: u64, at: Vec<Inst> }
#[derive(Default)] struct Sim { world: Option<World>, keys: Vec<(NodeId, usize)>, left: f64, reset: Option<f64>, moved: bool, kicks: std::collections::HashMap<NodeId, f64> }

fn starts(e: &mut Engine, id: NodeId) -> Vec<Inst> {
    let m = plain(e, id, 0);
    match super::super::comp::instances(e, id) { Some(v) => v.into_iter().map(|i| Inst { m: (m * Mat4::from_cols_array_2d(&i.m)).to_cols_array_2d(), c: i.c }).collect(), None => vec![Inst { m: m.to_cols_array_2d(), c: [1.0; 4] }] }
}
fn specs(e: &mut Engine, id: NodeId, room: usize) -> Vec<Spec> {
    let shape = if e.pstr(id, "shape") == "ball" { Shape::Ball } else { Shape::Box }; let kind = match e.pstr(id, "kind").as_str() { "fixed" => Kind::Fixed, "driven" => Kind::Driven, _ => Kind::Moving };
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN); if e.pnum(id, "fit") > 0.5 { for m in super::super::comp::drawn(e, id) { if !m.pts.is_empty() { let (a, b) = m.bounds(); lo = lo.min(a); hi = hi.max(b); } } }
    let (center, half) = if lo.x <= hi.x && lo.is_finite() && hi.is_finite() { ((lo + hi) * 0.5, (hi - lo) * 0.5) } else { (Vec3::ZERO, e.pvec(id, "size").abs() * 0.5) };
    let (mass, bounce, grip, vel, spin) = (e.pnum(id, "mass"), e.pnum(id, "bounce").clamp(0.0, 1.0), e.pnum(id, "grip").max(0.0), e.pvec(id, "vel"), e.pvec(id, "spin"));
    starts(e, id).into_iter().take(room).enumerate().map(|(i, s)| {
        let m = Mat4::from_cols_array_2d(&s.m); let (scale, rot, pos) = parts(m); let h = half * scale.abs(); let h = if shape == Shape::Ball { Vec3::splat(h.max_element()) } else { h };
        let mut body = Body::new(shape, h.min(Vec3::splat(1e4)), pos + rot * (center * scale)); body.rot = rot; body.kind = kind; body.mass = mass; body.bounce = bounce; body.grip = grip; body.vel = if kind == Kind::Moving { vel } else { Vec3::ZERO }; body.spin = if kind == Kind::Moving { spin * std::f32::consts::PI / 180.0 } else { Vec3::ZERO };
        Spec { key: (id, i), body, scale, center, color: s.c }
    }).collect()
}
fn field(e: &mut Engine, id: NodeId) -> (Vec3, Vec3, f32, f32) { let m = world_matrix(e, id); (parts(m).2, (parts(m).1 * e.pvec(id, "dir")).normalize_or(Vec3::Y), e.pnum(id, "strength"), e.pnum(id, "range").max(0.0)) }
fn physics_world(cx: &mut Cx) -> Res {
    let (base, pb, pf) = (cx.base(), cx.s("bodies"), cx.s("forces")); let mut st: Box<Sim> = cx.take(); let mut list: Vec<Spec> = vec![]; let mut over = false;
    for id in cx.e.g.matches(base, &pb) { if cx.e.g.get(id).is_some_and(|n| n.ty.ty == "geometry_body" && !n.bypass) { let room = MAX_BODIES - list.len(); let v = specs(cx.e, id, room + 1); over |= v.len() > room; list.extend(v.into_iter().take(room)); } }
    let reset = cx.v("reset").num(); let again = st.reset.is_some_and(|r| r != reset); st.reset = Some(reset);
    let mut w = st.world.take().filter(|_| !again).unwrap_or_else(World::new); if again { st.moved = false; st.keys.clear(); st.left = 0.0; }
    w.gravity = cx.v3("gravity"); w.drag = cx.f("drag").max(0.0); w.detail = cx.i("detail").clamp(1, 32) as usize;
    // Bodies already under way keep going when others are added, removed or edited.
    let keys: Vec<_> = list.iter().map(|s| s.key).collect(); let old: std::collections::HashMap<_, _> = st.keys.iter().copied().enumerate().map(|(i, k)| (k, i)).collect(); let low = cx.b("recycle").then(|| cx.f("recycle_y"));
    let mut bodies: Vec<Body> = list.iter().map(|s| { let mut b = s.body.clone(); if st.moved && b.kind != Kind::Fixed && let Some(o) = old.get(&s.key).and_then(|i| w.bodies.get(*i)) && (b.kind == Kind::Driven || low.is_none_or(|y| o.pos.y >= y)) { b.pos = o.pos; b.rot = o.rot; if b.kind == Kind::Moving { b.vel = o.vel; b.spin = o.spin; } b.hit = o.hit; } b }).collect();
    if cx.b("floor") { let mut f = Body::new(Shape::Floor, Vec3::ONE, Vec3::Y * cx.f("floor_y")); f.kind = Kind::Fixed; f.bounce = cx.f("floor_bounce"); f.grip = cx.f("floor_grip").max(0.0); bodies.push(f); }
    if keys != st.keys || bodies.len() != w.bodies.len() { w.pairs.clear(); } st.keys = keys; w.bodies = bodies; w.forces.clear(); let mut kicks = vec![];
    for id in cx.e.g.matches(base, &pf) { match cx.e.g.get(id).filter(|n| !n.bypass).map(|n| n.ty.ty) {
        Some("force") => { let (at, dir, power, range) = field(cx.e, id); let how = match cx.e.pstr(id, "how").as_str() { "pull" => How::Pull, "swirl" => How::Swirl, "slow" => How::Slow, _ => How::Push }; if cx.e.pnum(id, "on") > 0.5 { w.forces.push(Force { how, at, dir, power, range }); } }
        Some("force_impulse") => { let go = cx.e.pval(id, "go").map_or(0.0, |v| v.num()); if st.kicks.insert(id, go).is_some_and(|k| k != go) { let burst = cx.e.pstr(id, "how") == "burst"; kicks.push((burst, field(cx.e, id))); } } _ => {} } }
    let step = 1.0 / cx.f("rate").clamp(10.0, 480.0) as f64; let mut n = 0;
    if cx.b("run") { st.left += (cx.e.dt as f64 * cx.f("speed").clamp(0.0, 20.0) as f64).clamp(0.0, 10.0); n = ((st.left + 1e-6) / step) as usize; st.left = (st.left - n as f64 * step).max(0.0); if !cx.e.offline { n = n.min(MAX_STEPS); } }
    for (burst, (at, dir, power, range)) in kicks { for b in w.bodies.iter_mut().filter(|b| b.free()) { let d = b.pos - at; let k = if range > 0.0 { (1.0 - d.length() / range).max(0.0) } else { 1.0 } * power * b.inv_mass(); b.vel += if burst { d.normalize_or(Vec3::Y) } else { dir } * k; } }
    if n > 0 {
        let t = n as f32 * step as f32;
        for (b, s) in w.bodies.iter_mut().zip(&list) { b.hit = 0.0; if b.kind == Kind::Driven { b.vel = (s.body.pos - b.pos) / t; let q = s.body.rot * b.rot.inverse(); b.spin = if q.w < 0.0 { -q } else { q }.to_scaled_axis() / t; } }
        for _ in 0..n { w.step(step as f32); } st.moved = true;
    } else if !st.moved { for (b, s) in w.bodies.iter_mut().zip(&list) { b.pos = s.body.pos; b.rot = s.body.rot; } }
    let mut ch = vec![vec![]; 14]; let mut poses: std::collections::BTreeMap<NodeId, Vec<Inst>> = Default::default();
    for (b, s) in w.bodies.iter().zip(&list) {
        for (c, x) in ch.iter_mut().zip(b.pos.to_array().into_iter().chain(degrees(b.rot)).chain((b.half * 2.0).to_array()).chain(b.vel.to_array()).chain([b.vel.length(), b.hit])) { c.push(x); }
        poses.entry(s.key.0).or_default().push(Inst { m: (Mat4::from_rotation_translation(b.rot, b.pos) * Mat4::from_scale(s.scale) * Mat4::from_translation(-s.center)).to_cols_array_2d(), c: s.color });
    }
    let tick = cx.e.tick; for (id, at) in poses { cx.e.rt.entry(id).or_default().state = Some(Box::new(Poses { tick, at })); }
    let touching: usize = w.pairs.iter().filter(|p| p.pts.iter().any(|t| t.push > 0.0)).count(); cx.info(format!("{} bodies, {touching} touching pairs", list.len())); st.world = Some(w); cx.put(st);
    if over { return Err(format!("limited to {MAX_BODIES} bodies")); } if list.is_empty() { return Err(format!("no body components match '{pb}'")); }
    let mut s = Signal::new(60.0); for (n, c) in ["tx", "ty", "tz", "rx", "ry", "rz", "sx", "sy", "sz", "vx", "vy", "vz", "speed", "hit"].into_iter().zip(ch) { s.push(n, c); } Ok(Out::Signal(Arc::new(s)))
}
fn poses(e: &Engine, id: NodeId) -> Option<&Vec<Inst>> { e.rt.get(&id)?.state.as_ref()?.downcast_ref::<Poses>().filter(|p| p.tick + 2 >= e.tick && !p.at.is_empty()).map(|p| &p.at) }
/// A lone body carries along whatever is inside it or has it as parent.
pub(super) fn placed(e: &mut Engine, id: NodeId) -> Option<Mat4> { poses(e, id).filter(|p| p.len() == 1).map(|p| Mat4::from_cols_array_2d(&p[0].m)) }
pub(super) fn draw(e: &mut Engine, id: NodeId, out: &mut Vec<Obj>) {
    let inst = match poses(e, id) { Some(p) => p.clone(), None => starts(e, id) }; let mat = super::super::comp::material_of(e, id);
    for mesh in super::super::comp::drawn(e, id) { out.push(Obj { mesh, mat: mat.clone(), inst: inst.clone(), cloud: None }); }
}

pub fn register(v: &mut Vec<OpDef>) {
    let field = |ty, help, how| def(C, ty, "Physics", help, nothing).object().page("Force").menu("how", "Kind", how).vec("dir", "Direction", "xyz", &[0.0, 1.0, 0.0], -1.0, 1.0).f("strength", "Strength", 5.0, -50.0, 50.0).f("range", "Range (0 = everywhere)", 0.0, 0.0, 50.0);
    v.extend([
        def(C, "physics_world", "Physics", "Makes body components fall, bounce and pile up. Gives one sample per body, which can also place instances.", physics_world).gives(Family::Signal).active()
            .str("bodies", "Bodies", "geometry_body*").str("forces", "Forces", "force*").tog("run", "Run", true).pulse("reset", "Back to the start").vec("gravity", "Gravity", "xyz", &[0.0, -9.81, 0.0], -20.0, 20.0).tog("floor", "Floor", true).f("floor_y", "Floor height", 0.0, -10.0, 10.0).f("floor_bounce", "Floor bounce", 0.0, 0.0, 1.0).f("floor_grip", "Floor grip", 0.6, 0.0, 2.0)
            .page("Details").f("speed", "Speed", 1.0, 0.0, 4.0).f("drag", "Air drag", 0.05, 0.0, 5.0).tog("recycle", "Restart fallen bodies", false).f("recycle_y", "Below height", -10.0, -100.0, 0.0).int("rate", "Steps per second", 60, 30, 240).int("detail", "Accuracy", 8, 1, 32),
        def(C, "geometry_body", "Physics", "A 3D object that a physics world moves. Draws the meshes inside it, once or many times.", nothing).object().page("Body").menu("kind", "Behaviour", "moving fixed driven").menu("shape", "Shape", "box ball").tog("fit", "Size from the mesh", true).vec("size", "Size", "xyz", &[1.0], 0.0, 10.0).f("mass", "Mass", 1.0, 0.01, 100.0).f("bounce", "Bounce", 0.2, 0.0, 1.0).f("grip", "Grip", 0.6, 0.0, 2.0).vec("vel", "Start velocity", "xyz", &[0.0], -10.0, 10.0).vec("spin", "Start spin", "xyz", &[0.0], -360.0, 360.0)
            .page("Render").op("material", "Material").tog("render", "Render", true).instancing(),
        field("force", "Pushes the bodies of a physics world all the time: a wind, a magnet, a whirl or thick air.", "push pull swirl slow").tog("on", "On", true),
        field("force_impulse", "Gives the bodies of a physics world one sudden kick each time it is pulsed. Heavy bodies move less.", "burst push").pulse("go", "Kick"),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn floor() -> Body { let mut f = Body::new(Shape::Floor, Vec3::ONE, Vec3::ZERO); f.kind = Kind::Fixed; f.grip = 0.6; f }
    fn world(v: Vec<Body>) -> World { let mut w = World::new(); w.bodies = v; w.bodies.push(floor()); w }
    fn cube(p: Vec3) -> Body { let mut b = Body::new(Shape::Box, Vec3::splat(0.5), p); b.grip = 0.6; b }
    fn run(w: &mut World, secs: f32) { for _ in 0..(secs * 60.0) as usize { w.step(1.0 / 60.0); } }

    #[test] fn falls_like_real_things() {
        let mut w = world(vec![Body::new(Shape::Ball, Vec3::splat(0.5), Vec3::Y * 100.0)]); run(&mut w, 2.0); let d = 100.0 - w.bodies[0].pos.y; assert!((d - 0.5 * 9.81 * 4.0).abs() < 0.1, "{d}");
    }
    #[test] fn comes_to_rest_on_the_floor() {
        for s in [Shape::Ball, Shape::Box] { let mut b = cube(Vec3::Y * 1.5); b.shape = s; let mut w = world(vec![b]); run(&mut w, 4.0); let b = &w.bodies[0]; assert!((b.pos.y - 0.5).abs() < 0.01, "{s:?} {}", b.pos); assert!(b.vel.length() < 0.01 && b.spin.length() < 0.01, "{s:?} {} {}", b.vel, b.spin); }
        // A tilted box falls flat.
        let mut b = cube(Vec3::Y * 2.0); b.rot = Quat::from_euler(glam::EulerRot::XYZ, 0.5, 0.3, 0.4); let mut w = world(vec![b]); run(&mut w, 8.0); assert!((w.bodies[0].pos.y - 0.5).abs() < 0.01, "{}", w.bodies[0].pos.y); assert!(w.bodies[0].vel.length() < 0.02);
    }
    #[test] fn bounces_to_the_right_height() {
        for e in [0.0f32, 0.5, 0.8, 1.0] {
            let mut b = Body::new(Shape::Ball, Vec3::splat(0.25), Vec3::Y * 2.25); b.bounce = e; let mut w = world(vec![b]); let mut hit = false; let mut top = 0f32; for _ in 0..240 { w.step(1.0 / 60.0); let b = &w.bodies[0]; if b.hit > 1.0 { hit = true; } if hit && b.vel.y >= 0.0 { top = top.max(b.pos.y - 0.25); } if hit && b.vel.y < 0.0 && top > 0.05 { break; } }
            let want = 2.0 * e * e; assert!((top - want).abs() < 0.12 * want + 0.02, "bounce {e}: rose to {top}, expected {want}");
        }
    }
    #[test] fn grip_stops_a_slide_and_ice_does_not() {
        let mut stop = vec![]; for g in [0.0, 0.5] { let mut b = cube(Vec3::Y * 0.5); b.grip = g; b.vel = Vec3::X * 3.0; let mut w = world(vec![b]); w.bodies[1].grip = g; run(&mut w, 2.0); stop.push(w.bodies[0].pos.x); } assert!((stop[0] - 6.0).abs() < 0.1, "{stop:?}"); let want = 9.0 / (2.0 * 0.5 * 9.81); assert!((stop[1] - want).abs() < 0.12, "{stop:?} expected {want}");
    }
    #[test] fn a_tower_stands() {
        let mut w = world((0..10).map(|i| cube(Vec3::new(0.0, 0.5 + i as f32 * 1.001, 0.0))).collect()); run(&mut w, 12.0);
        for (i, b) in w.bodies[..10].iter().enumerate() { assert!((b.pos.y - 0.5 - i as f32).abs() < 0.05, "box {i} at {}", b.pos); assert!(b.pos.x.abs() < 0.03 && b.pos.z.abs() < 0.03, "box {i} drifted to {}", b.pos); assert!(b.vel.length() < 0.02, "box {i} moves at {}", b.vel); }
    }
    #[test] fn a_pyramid_stands_and_nothing_sinks_in() {
        let mut v = vec![]; for r in 0..6 { for c in 0..6 - r { v.push(cube(Vec3::new(c as f32 * 1.05 + r as f32 * 0.525, 0.5 + r as f32, 0.0))); } } let n = v.len(); let top = v[n - 1].pos; let mut w = world(v); run(&mut w, 8.0); assert!(w.bodies[n - 1].pos.distance(top) < 0.1, "{}", w.bodies[n - 1].pos);
        let mut v = vec![]; for i in 0..60 { let f = i as f32; let mut b = if i % 2 == 0 { cube(Vec3::ZERO) } else { Body::new(Shape::Ball, Vec3::splat(0.4), Vec3::ZERO) }; b.pos = Vec3::new((f * 1.7).sin() * 1.2, 1.0 + f * 0.8, (f * 2.3).cos() * 1.2); b.rot = Quat::from_rotation_x(f); v.push(b); } let mut w = world(v); run(&mut w, 15.0);
        assert!(w.bodies.iter().all(|b| b.pos.is_finite() && b.pos.y > -0.05)); let deep = w.pairs.iter().flat_map(|p| &p.pts).map(|t| t.gap).fold(0f32, f32::min); assert!(deep > -0.05, "{deep}"); // Balls may roll on for ever on an endless floor; boxes must lie still.
        let fast = w.bodies.iter().filter(|b| b.shape == Shape::Box).map(|b| b.vel.length()).fold(0f32, f32::max); assert!(fast < 1.0, "{fast}");
    }
    #[test] fn same_start_same_end() {
        let go = || { let mut v: Vec<Body> = (0..40).map(|i| { let mut b = cube(Vec3::new((i % 3) as f32 * 0.9, 1.0 + i as f32 * 0.7, (i % 2) as f32 * 0.8)); b.rot = Quat::from_rotation_z(i as f32); b.bounce = 0.4; b }).collect(); v[3].shape = Shape::Ball; let mut w = world(v); run(&mut w, 6.0); w.bodies.iter().flat_map(|b| b.pos.to_array().into_iter().chain(b.rot.to_array())).map(f32::to_bits).collect::<Vec<_>>() }; assert_eq!(go(), go());
    }
    #[test] fn collisions_pass_motion_on() {
        let mut a = Body::new(Shape::Ball, Vec3::splat(0.5), Vec3::new(0.0, 5.0, 0.0)); a.bounce = 1.0; let mut b = a.clone(); a.vel = Vec3::X * 2.0; b.pos.x = 2.0; let mut w = world(vec![a, b]); w.gravity = Vec3::ZERO; run(&mut w, 2.0); assert!(w.bodies[0].vel.length() < 0.05 && (w.bodies[1].vel.x - 2.0).abs() < 0.05, "{} {}", w.bodies[0].vel, w.bodies[1].vel);
        let mut heavy = cube(Vec3::new(0.0, 5.0, 0.0)); heavy.mass = 1e9; heavy.vel = Vec3::X; let mut w = world(vec![heavy, cube(Vec3::new(2.0, 5.0, 0.0))]); w.gravity = Vec3::ZERO; run(&mut w, 3.0); assert!(w.bodies[1].vel.x > 0.9 && w.bodies[1].pos.x > w.bodies[0].pos.x + 0.98);
    }
    #[test] fn forces_and_odd_numbers() {
        let one = |how, at, dir| { let mut w = world(vec![cube(Vec3::Y * 5.0)]); w.gravity = Vec3::ZERO; w.forces = vec![Force { how, at, dir, power: 2.0, range: 0.0 }]; if how == How::Slow { w.bodies[0].vel = Vec3::X; } run(&mut w, 1.0); w.bodies[0].vel }; assert!((one(How::Push, Vec3::ZERO, Vec3::X).x - 2.0).abs() < 0.05); assert!(one(How::Pull, Vec3::new(9.0, 5.0, 0.0), Vec3::Y).x > 1.5); let v = one(How::Swirl, Vec3::new(3.0, 5.0, 0.0), Vec3::Y); assert!(v.z.abs() > 1.5 && v.x.abs() < 1.0, "{v}"); assert!(one(How::Slow, Vec3::ZERO, Vec3::Y).x < 0.2);
        let mut w = world(vec![cube(Vec3::Y), cube(Vec3::Y), Body::new(Shape::Ball, Vec3::ZERO, Vec3::Y)]); w.gravity = Vec3::splat(1e30); w.bodies[0].mass = 0.0; w.bodies[1].half = Vec3::splat(1e4); run(&mut w, 0.5); w.gravity = Vec3::splat(f32::NAN); run(&mut w, 0.2); assert!(w.bodies.iter().all(|b| b.pos.is_finite() && b.rot.is_finite()));
    }

    use crate::engine::Engine; use crate::graph::ROOT;
    fn engine() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")); e.offline = true; e }
    fn add(e: &mut Engine, p: NodeId, ty: &str, n: &str) -> NodeId { e.g.create(p, ty, Some(n), [0.0; 2]).unwrap() }
    fn set(e: &mut Engine, id: NodeId, n: &str, v: f64) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Num(v)), "no parameter {n}"); }
    fn txt(e: &mut Engine, id: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Str(v.into())), "no parameter {n}"); }
    fn sig(e: &mut Engine, id: NodeId) -> Arc<Signal> { let o = e.output(id, 0); assert_eq!(e.error(id), None); let Out::Signal(s) = o else { panic!() }; s }
    fn go(e: &mut Engine, n: usize) { for _ in 0..n { e.step(1.0 / 60.0); e.finish(); } }
    #[test] fn bodies_in_a_project() {
        let mut e = engine(); let w = add(&mut e, ROOT, "physics_world", "world"); e.step(0.0); assert!(e.error(w).unwrap().contains("no body")); let b = add(&mut e, ROOT, "geometry_body", "geometry_body1"); add(&mut e, b, "box", "box1"); set(&mut e, b, "ty", 3.0); set(&mut e, b, "scale", 2.0);
        let n = add(&mut e, ROOT, "null_object", "rider"); txt(&mut e, n, "parent", "geometry_body1"); go(&mut e, 240); let s = sig(&mut e, w); assert!((s.val("ty").unwrap() - 1.0).abs() < 0.02, "{:?}", s.val("ty")); assert!((s.val("sx").unwrap() - 2.0).abs() < 1e-3); assert!((world_matrix(&mut e, n).w_axis.y - 1.0).abs() < 0.02, "things attached to a body ride along");
        let mut o = vec![]; super::super::super::comp::collect(&mut e, b, None, &mut Default::default(), &mut o); assert_eq!(o.len(), 1); assert!((o[0].inst[0].m[3][1] - 1.0).abs() < 0.02);
        // Many copies, reset, and pausing.
        let t = add(&mut e, ROOT, "table", "at"); e.g.get_mut(t).unwrap().text = "tx\tty\n-3\t0\n0\t1\n3\t2".into(); txt(&mut e, b, "instances", "at"); go(&mut e, 1); e.pulse(w, "reset"); go(&mut e, 200); let s = sig(&mut e, w); assert_eq!(s.len(), 3); for i in 0..3 { assert!((s.get("ty").unwrap().v[i] - 1.0).abs() < 0.05, "{:?}", s.get("ty")); }
        set(&mut e, w, "run", 0.0); e.pulse(w, "reset"); go(&mut e, 5); let s = sig(&mut e, w); assert_eq!(s.get("ty").unwrap().v, [3.0, 5.0, 7.0]); go(&mut e, 5); assert_eq!(sig(&mut e, w).get("ty").unwrap().v, [3.0, 5.0, 7.0]);
        // A kick.
        let k = add(&mut e, ROOT, "force_impulse", "force1"); txt(&mut e, k, "how", "push"); set(&mut e, w, "run", 1.0); go(&mut e, 200); let y = sig(&mut e, w).get("ty").unwrap().v[1]; e.pulse(k, "go"); go(&mut e, 10); assert!(sig(&mut e, w).get("ty").unwrap().v[1] > y + 0.3);
    }
    #[test] fn a_driven_body_pushes_others() {
        let mut e = engine(); let w = add(&mut e, ROOT, "physics_world", "world"); let a = add(&mut e, ROOT, "geometry_body", "geometry_body1"); add(&mut e, a, "box", "b"); txt(&mut e, a, "kind", "driven"); set(&mut e, a, "ty", 0.5); let b = add(&mut e, ROOT, "geometry_body", "geometry_body2"); add(&mut e, b, "box", "b"); set(&mut e, b, "ty", 0.5); set(&mut e, b, "tx", 1.5);
        for i in 0..120 { set(&mut e, a, "tx", i as f64 / 60.0); go(&mut e, 1); } let s = sig(&mut e, w); let x = &s.get("tx").unwrap().v; assert!((x[0] - 119.0 / 60.0).abs() < 0.02, "{x:?}"); assert!(x[1] > x[0] + 0.95, "{x:?}");
    }
}
