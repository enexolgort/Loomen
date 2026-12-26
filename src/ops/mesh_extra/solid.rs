//! Solids: boolean operations, fracture, convex hulls, closing holes.
use super::*;
use std::time::Instant;

// ---------- boolean ----------
/// Everything below works in a unit-sized frame; two places closer than WELD are one, and a corner within ON of a plane lies on it.
const ON: f64 = 5e-7;
const WELD: f64 = 3e-6;
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Bool { Union, Subtract, Intersect }
#[derive(Clone, Copy)] struct Corner { p: DVec3, q: Point }
fn between(a: &Corner, b: &Corner, t: f64) -> Corner { Corner { p: a.p + (b.p - a.p) * t, q: mixp(&a.q, &b.q, t as f32) } }
struct Side { m: Mesh, /// Three point numbers per triangle, and the polygon each came from.
    t: Vec<u32>, from: Vec<u32>, tree: Tree }
impl Side {
    fn new(m: &Mesh, c: DVec3, s: f64, shift: DVec3) -> Side {
        let mut m = Mesh { pts: m.pts.clone(), prims: m.prims.iter().filter(|p| p.closed && p.v.len() > 2).cloned().collect(), vel: vec![] }; if volume(&m) < 0.0 { flip(&mut m); }
        let (mut t, mut from) = (vec![], vec![]); for (i, p) in m.prims.iter().enumerate() { crate::render::triangulate(&m, p, &mut t); from.resize(t.len() / 3, i as u32); }
        let tr = t.chunks_exact(3).map(|t| [0, 1, 2].map(|k| (d3(m.pts[t[k] as usize].p) - c) / s + shift)).collect(); Side { tree: Tree::new(tr), m, t, from }
    }
    fn normal(&self, i: usize) -> DVec3 { let [a, b, c] = self.tree.t[i]; (b - a).cross(c - a).normalize_or_zero() }
    fn corners(&self, i: usize) -> Vec<Corner> { (0..3).map(|k| Corner { p: self.tree.t[i][k], q: self.m.pts[self.t[i * 3 + k] as usize] }).collect() }
    /// Holes in this mesh, as a count of unmatched edges.
    fn gaps(&self) -> usize { let mut w = Welder::new(WELD); let mut id = HashMap::new(); for (i, t) in self.t.chunks_exact(3).enumerate() { for k in 0..3 { id.entry(t[k]).or_insert_with(|| w.get(self.tree.t[i][k])); } } let last = self.t.iter().copied().collect::<Vec<_>>(); loose(last.chunks_exact(3).map(|t| t.iter().map(|i| id[i]).collect())).len() }
}
/// Where the plane (n, d) crosses a convex outline: the two far ends along `dir`.
fn crossing(poly: &[DVec3], n: DVec3, d: f64, dir: DVec3) -> Option<(DVec3, DVec3)> {
    let mut r: Option<((f64, DVec3), (f64, DVec3))> = None; let mut add = |p: DVec3| { let k = p.dot(dir); r = Some(match r { None => ((k, p), (k, p)), Some((a, b)) => (if k < a.0 { (k, p) } else { a }, if k > b.0 { (k, p) } else { b }) }); };
    for i in 0..poly.len() { let (a, b) = (poly[i], poly[(i + 1) % poly.len()]); let (x, y) = (n.dot(a) - d, n.dot(b) - d); if x.abs() <= ON { add(a); } else if y.abs() > ON && (x > 0.0) != (y > 0.0) { add(a + (b - a) * (x / (x - y))); } } r.map(|(a, b)| (a.1, b.1))
}
/// The part of segment `s` lying within triangle `t`, whose plane it runs in.
fn within(s: (DVec3, DVec3), t: &[DVec3; 3], n: DVec3) -> Option<(DVec3, DVec3)> {
    let (mut a, mut b) = (0.0f64, 1.0f64); let l = (s.1 - s.0).length(); if l < WELD { return None; }
    for i in 0..3 { let m = n.cross(t[(i + 1) % 3] - t[i]).normalize_or_zero(); let (x, y) = (m.dot(s.0 - t[i]) + ON, m.dot(s.1 - t[i]) + ON); if x < 0.0 && y < 0.0 { return None; } if x < 0.0 { a = a.max(x / (x - y)); } else if y < 0.0 { b = b.min(x / (x - y)); } }
    ((b - a) * l > WELD).then(|| (s.0 + (s.1 - s.0) * a, s.0 + (s.1 - s.0) * b))
}
fn cut(p: &[Corner], n: DVec3, d: f64) -> (Vec<Corner>, Vec<Corner>) {
    let h: Vec<f64> = p.iter().map(|c| { let x = n.dot(c.p) - d; if x.abs() <= ON { 0.0 } else { x } }).collect(); let (mut f, mut b) = (vec![], vec![]);
    for i in 0..p.len() { let j = (i + 1) % p.len(); if h[i] >= 0.0 { f.push(p[i]); } if h[i] <= 0.0 { b.push(p[i]); } if h[i] * h[j] < 0.0 { let c = between(&p[i], &p[j], h[i] / (h[i] - h[j])); f.push(c); b.push(c); } }
    let any = |s: f64| h.iter().any(|x| x * s > 0.0); if !any(1.0) { f.clear(); } if !any(-1.0) { b.clear(); } (f, b)
}
/// How a piece of one surface lies towards the other solid.
#[derive(Clone, Copy, PartialEq)] enum Place { Out, In, Same, Opposite }
/// Pairs of triangle `i` of `a` with the triangles of `b`: those crossing it, and those in its plane.
fn meets(a: &Side, b: &Side, i: usize, buf: &mut Vec<u32>) -> (Vec<u32>, Vec<u32>) {
    let t = &a.tree.t[i]; let n = a.normal(i); let (mut cross, mut flat) = (vec![], vec![]); if n == DVec3::ZERO { return (cross, flat); }
    buf.clear(); b.tree.touching(t[0].min(t[1]).min(t[2]) - WELD, t[0].max(t[1]).max(t[2]) + WELD, buf); buf.sort_unstable();
    for k in buf.iter() { let u = &b.tree.t[*k as usize]; let m = b.normal(*k as usize); if m == DVec3::ZERO { continue; } let x = t.map(|p| m.dot(p - u[0])); let y = u.map(|p| n.dot(p - t[0])); let apart = |v: [f64; 3]| v.iter().all(|x| *x > ON) || v.iter().all(|x| *x < -ON); if apart(x) || apart(y) { continue; } if x.iter().all(|x| x.abs() <= ON) || y.iter().all(|y| y.abs() <= ON) { flat.push(*k); } else { cross.push(*k); } }
    (cross, flat)
}
/// Cut the surface of `a` along `b` and place every piece. Whole polygons come back as their number.
fn sort_out(a: &Side, b: &Side, start: Instant) -> R<Vec<(Vec<Corner>, u32, bool, Place)>> {
    let nt = a.from.len(); let mut out = vec![]; let mut free: Vec<bool> = vec![false; nt]; let mut buf = vec![];
    for i in 0..nt {
        if i % 64 == 0 && start.elapsed().as_secs_f32() > 4.0 { return Err("these meshes are too detailed to combine in a reasonable time; simplify them first".into()); }
        let (cross, flat) = meets(a, b, i, &mut buf); if cross.is_empty() && flat.is_empty() { free[i] = true; continue; }
        let n = a.normal(i); if n == DVec3::ZERO { continue; } let mut work = vec![(a.corners(i), 0usize)]; let mut whole = true;
        while let Some((p, mut k)) = work.pop() {
            let ps: Vec<DVec3> = p.iter().map(|c| c.p).collect(); let mut halves = None;
            while k < cross.len() { let u = &b.tree.t[cross[k] as usize]; let m = b.normal(cross[k] as usize); let d = m.dot(u[0]); k += 1; if let Some(s) = crossing(&ps, m, d, n.cross(m).normalize_or_zero()) && within(s, u, m).is_some() { let (f, g) = cut(&p, m, d); if f.len() > 2 && g.len() > 2 { halves = Some((f, g)); break; } } }
            if let Some((f, g)) = halves { whole = false; work.push((f, k)); work.push((g, k)); if out.len() + work.len() > CAP { return Err("the result would be too detailed".into()); } continue; }
            let c = ps.iter().sum::<DVec3>() / ps.len() as f64;
            let on = flat.iter().find(|k| { let u = &b.tree.t[**k as usize]; let m = b.normal(**k as usize); m.dot(c - u[0]).abs() < ON * 4.0 && (0..3).all(|j| m.cross(u[(j + 1) % 3] - u[j]).normalize_or_zero().dot(c - u[j]) > -ON) });
            let pl = match on { Some(k) => if b.normal(*k as usize).dot(n) > 0.0 { Place::Same } else { Place::Opposite }, None => if b.tree.inside(c) { Place::In } else { Place::Out } };
            out.push((p, a.from[i], whole, pl));
        }
    }
    // Triangles that touch nothing share their neighbours' answer, so one test per connected patch is enough.
    let bits = |p: Vec3| (p + 0.0).to_array().map(f32::to_bits); let mut edge: HashMap<[[u32; 3]; 2], Vec<usize>> = HashMap::new();
    for i in (0..nt).filter(|i| free[*i]) { for k in 0..3 { let e = [0, 1].map(|j| bits(a.m.pts[a.t[i * 3 + (k + j) % 3] as usize].p)); edge.entry(if e[0] < e[1] { e } else { [e[1], e[0]] }).or_default().push(i); } }
    let mut nb: Vec<Vec<usize>> = vec![vec![]; nt]; for v in edge.values() { for w in v.windows(2) { nb[w[0]].push(w[1]); nb[w[1]].push(w[0]); } }
    for i in 0..nt { if !free[i] { continue; } let [x, y, z] = a.tree.t[i]; let pl = if b.tree.inside((x + y + z) / 3.0) { Place::In } else { Place::Out }; let mut st = vec![i]; free[i] = false; while let Some(j) = st.pop() { out.push((a.corners(j), a.from[j], true, pl)); for k in &nb[j] { if free[*k] { free[*k] = false; st.push(*k); } } } }
    Ok(out)
}
fn attempt(a: &Side, b: &Side, op: Bool, start: Instant) -> R<(Vec<Vec<Corner>>, bool)> {
    let mut polys: Vec<Vec<Corner>> = vec![];
    for (s, o, first) in [(a, b, true), (b, a, false)] {
        let pieces = sort_out(s, o, start)?; let keep = |p: Place| match (op, first) { (Bool::Union, true) => matches!(p, Place::Out | Place::Same), (Bool::Union, false) => p == Place::Out, (Bool::Intersect, true) => matches!(p, Place::In | Place::Same), (Bool::Intersect, false) => p == Place::In, (Bool::Subtract, true) => matches!(p, Place::Out | Place::Opposite), (Bool::Subtract, false) => p == Place::In }; let back = op == Bool::Subtract && !first;
        // A polygon that survives uncut goes out in one piece.
        let mut good = vec![true; s.m.prims.len()]; for (_, f, w, p) in &pieces { if !*w || !keep(*p) { good[*f as usize] = false; } } let mut done = vec![false; good.len()]; let mut at: HashMap<u32, DVec3> = HashMap::new(); for (i, k) in s.t.iter().enumerate() { at.insert(*k, s.tree.t[i / 3][i % 3]); }
        for (p, f, _, pl) in pieces { if !keep(pl) { continue; } let f = f as usize; let mut v = if good[f] { if done[f] { continue; } done[f] = true; match s.m.prims[f].v.iter().map(|i| at.get(i).map(|p| Corner { p: *p, q: s.m.pts[*i as usize] })).collect::<Option<Vec<_>>>() { Some(v) => v, None => p } } else { p }; if back { v.reverse(); for c in v.iter_mut() { c.q.n = -c.q.n; } } polys.push(v); }
    }
    let ok = mend(&mut polys); Ok((polys, ok))
}
/// Weld corners and insert those lying on a neighbour's edge. True when the result is watertight.
fn mend(polys: &mut Vec<Vec<Corner>>) -> bool {
    let mut w = Welder::new(WELD); let mut ids: Vec<Vec<u32>> = polys.iter().map(|p| p.iter().map(|c| w.get(c.p)).collect()).collect();
    for _ in 0..4 {
        for (p, v) in polys.iter_mut().zip(ids.iter_mut()) { let mut i = 0; while v.len() > 1 && i < v.len() { if v[i] == v[(i + 1) % v.len()] { v.remove(i); p.remove(i); } else { i += 1; } } }
        let mut k = 0; polys.retain(|_| { k += 1; ids[k - 1].len() > 2 }); ids.retain(|v| v.len() > 2);
        let l = loose(ids.iter().cloned()); if l.is_empty() { break; }
        let open: HashSet<(u32, u32)> = l.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).collect(); let mut ends: Vec<u32> = l.iter().flat_map(|e| [e.0, e.1]).collect(); ends.sort_unstable(); ends.dedup(); ends.sort_by(|a, b| w.p[*a as usize].x.total_cmp(&w.p[*b as usize].x)); let mut hit = false;
        for (p, v) in polys.iter_mut().zip(ids.iter_mut()) { let mut i = 0; while i < v.len() { let j = (i + 1) % v.len(); let (a, b) = (v[i], v[j]); if open.contains(&(a, b)) {
            let (x, y) = (w.p[a as usize], w.p[b as usize]); let s = y - x; let l2 = s.length_squared(); let from = ends.partition_point(|e| w.p[*e as usize].x < x.x.min(y.x) - WELD * 2.0);
            let mut on: Vec<(f64, u32)> = ends[from..].iter().take_while(|e| w.p[**e as usize].x <= x.x.max(y.x) + WELD * 2.0).filter(|e| **e != a && **e != b).filter_map(|e| { let q = w.p[*e as usize]; let t = (q - x).dot(s) / l2; (t > 0.0 && t < 1.0 && (x + s * t).distance(q) < WELD * 2.0).then_some((t, *e)) }).collect(); on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (ca, cb) = (p[i], p[j]); for (n, (t, e)) in on.iter().enumerate() { let mut c = between(&ca, &cb, *t); c.p = w.p[*e as usize]; p.insert(i + 1 + n, c); v.insert(i + 1 + n, *e); hit = true; } i += on.len(); } i += 1; } }
        if !hit { break; }
    }
    for (p, v) in polys.iter_mut().zip(&ids) { for (c, i) in p.iter_mut().zip(v) { c.p = w.p[*i as usize]; } }
    loose(ids.iter().cloned()).is_empty()
}
fn frame(a: &Mesh, b: &Mesh) -> (DVec3, f64) { let ((l, h), (m, i)) = (a.bounds(), b.bounds()); let (lo, hi) = if a.pts.is_empty() { (m, i) } else if b.pts.is_empty() { (l, h) } else { (l.min(m), h.max(i)) }; (d3(lo + hi) * 0.5, (d3(hi) - d3(lo)).max_element().max(1e-9)) }
/// Combine two closed solids. The flag tells whether the result is watertight.
pub fn boolean(a: &Mesh, b: &Mesh, op: Bool) -> R<(Mesh, bool)> {
    let (c, s) = frame(a, b); let start = Instant::now(); let x = Side::new(a, c, s, DVec3::ZERO); let mut y = Side::new(b, c, s, DVec3::ZERO);
    for (k, side) in [(1, &x), (2, &y)] { if side.gaps() > 0 { return Err(format!("input {k} is not a closed solid; close it with cap_holes or extrude")); } }
    // Awkward alignments can defeat the arithmetic. A nudge far too small to see gets past them.
    let mut best = None; for k in 0..4 { if k > 0 { let j = |i: f64| ((k as f64 * 1.7 + i) * 12.9898).sin() * 1.5e-5; y = Side::new(b, c, s, DVec3::new(j(1.0), j(2.0), j(3.0))); } let (p, ok) = attempt(&x, &y, op, start)?; if ok || best.is_none() { best = Some((p, ok)); } if ok { break; } }
    let (polys, ok) = best.unwrap(); let mut o = Mesh::default(); let mut ids: HashMap<([u32; 3], [i32; 5], [u32; 4]), u32> = HashMap::new(); let r = |x: f32| (x * 4096.0).round() as i32;
    for p in polys { let v: Vec<u32> = p.iter().map(|q| { let pos = (q.p * s + c).as_vec3() + 0.0; let k = (pos.to_array().map(f32::to_bits), [r(q.q.n.x), r(q.q.n.y), r(q.q.n.z), r(q.q.uv.x), r(q.q.uv.y)], q.q.c.to_array().map(f32::to_bits)); *ids.entry(k).or_insert_with(|| { o.pts.push(Point { p: pos, ..q.q }); o.pts.len() as u32 - 1 }) }).collect(); o.poly(&v); }
    Ok((o, ok))
}
/// Lines where two surfaces pass through each other. The surfaces may be open.
fn seam(a: &Mesh, b: &Mesh) -> R<Mesh> {
    let (c, s) = frame(a, b); let (x, y) = (Side::new(a, c, s, DVec3::ZERO), Side::new(b, c, s, DVec3::ZERO)); let mut w = Welder::new(WELD); let mut segs = vec![]; let mut buf = vec![]; let start = Instant::now();
    for i in 0..x.from.len() { if i % 64 == 0 && start.elapsed().as_secs_f32() > 4.0 { return Err("these meshes are too detailed; simplify them first".into()); } let n = x.normal(i); for k in meets(&x, &y, i, &mut buf).0 { let u = &y.tree.t[k as usize]; let m = y.normal(k as usize); if let Some(q) = crossing(&x.tree.t[i], m, m.dot(u[0]), n.cross(m).normalize_or_zero()) && let Some(q) = within(q, u, m) { segs.push((w.get(q.0), w.get(q.1))); } } }
    let mut o = Mesh::default(); for (r, ring) in chain(&segs) { let mut v: Vec<u32> = r.iter().map(|i| o.pt((w.p[*i as usize] * s + c).as_vec3(), Vec3::Z, Vec2::ZERO)).collect(); if ring { v.push(v[0]); } o.line(v); } Ok(o)
}
fn o_boolean(cx: &mut Cx) -> Res {
    let (a, b) = (input(cx, 0)?, input(cx, 1)?); let op = match cx.m("operation") { "union" => Bool::Union, "subtract" => Bool::Subtract, "intersect" => Bool::Intersect, _ => { let m = seam(&a, &b)?; return done(cx, m); } };
    let (m, ok) = boolean(&a, &b, op)?; let r = done(cx, m); note(cx, r, if ok { "" } else { "the result has small gaps; try moving one input slightly" })
}

// ---------- fracture ----------
/// Box cut down to the region nearest to seed `i`.
fn cell(seeds: &[DVec3], i: usize, lo: DVec3, hi: DVec3) -> Vec<Vec<DVec3>> {
    let (c, s) = ((lo + hi) * 0.5, hi - lo); let b = box_(Vec3::ONE, [1; 3]); let mut f: Vec<Vec<DVec3>> = b.prims.iter().map(|p| p.v.iter().map(|k| d3(b.pts[*k as usize].p) * s + c).collect()).collect(); let eps = s.max_element() * 1e-9;
    let mut near: Vec<(f64, usize)> = (0..seeds.len()).filter(|j| *j != i).map(|j| (seeds[i].distance(seeds[j]), j)).collect(); near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (dist, j) in near {
        let far = f.iter().flatten().map(|p| p.distance(seeds[i])).fold(0.0, f64::max); if dist > far * 2.0 { break; } if dist < eps { continue; }
        let n = (seeds[j] - seeds[i]) / dist; let d = n.dot((seeds[i] + seeds[j]) * 0.5); let mut rim: Vec<DVec3> = vec![]; let mut g = vec![];
        for p in &f { let mut q = vec![]; for k in 0..p.len() { let (a, b) = (p[k], p[(k + 1) % p.len()]); let (x, y) = (n.dot(a) - d, n.dot(b) - d); if x <= eps { q.push(a); if x >= -eps { rim.push(a); } } if (x > eps && y < -eps) || (x < -eps && y > eps) { let c = a + (b - a) * (x / (x - y)); q.push(c); rim.push(c); } } if q.len() > 2 && !q.iter().all(|p| (n.dot(*p) - d).abs() <= eps) { g.push(q); } }
        if rim.len() > 2 { let m = rim.iter().sum::<DVec3>() / rim.len() as f64; let x = n.any_orthonormal_vector(); let y = n.cross(x); rim.sort_by(|a, b| { let k = |p: &DVec3| (*p - m).dot(y).atan2((*p - m).dot(x)); k(a).total_cmp(&k(b)) }); rim.dedup_by(|a, b| a.distance(*b) < eps * 4.0); if rim.len() > 2 && rim[0].distance(rim[rim.len() - 1]) < eps * 4.0 { rim.pop(); } if rim.len() > 2 { g.push(rim); } } f = g; if f.len() < 4 { return vec![]; }
    }
    f
}
fn fracture(m: &Mesh, seeds: &[DVec3], inside: Vec4, apart: f32, gap: f32) -> R<(Mesh, usize, bool)> {
    let (lo, hi) = m.bounds(); let mid = (lo + hi) * 0.5; let pad = (hi - lo).max_element().max(1e-6) * 0.01; let start = Instant::now(); let (mut o, mut n, mut ok) = (Mesh::default(), 0, true);
    for i in 0..seeds.len() {
        if start.elapsed().as_secs_f32() > 4.0 { return Err("this takes too long; use fewer pieces or a simpler mesh".into()); }
        let mut c = Mesh::default(); for f in cell(seeds, i, d3(lo - pad), d3(hi + pad)) { let k: Vec<Vec3> = f.iter().map(|p| p.as_vec3()).collect(); let nn = (k[1] - k[0]).cross(k[2] - k[0]).normalize_or(Vec3::Z); let (x, y) = (nn.any_orthonormal_vector(), nn.cross(nn.any_orthonormal_vector())); let v: Vec<u32> = k.iter().map(|p| c.pt(*p, nn, Vec2::new(p.dot(x), p.dot(y)))).collect(); c.poly(&v); } if c.prims.is_empty() { continue; } for p in c.pts.iter_mut() { p.c = inside; }
        let (mut p, good) = boolean(m, &c, Bool::Intersect)?; ok &= good; if p.prims.is_empty() { continue; } n += 1; let (a, b) = p.bounds(); let c = (a + b) * 0.5; for q in p.pts.iter_mut() { q.p = c + (q.p - c) * (1.0 - gap) + (c - mid) * apart; } o.append(&p); cap(o.pts.len())?;
    }
    Ok((o, n, ok))
}
fn o_fracture(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; if Side::new(&m, DVec3::ZERO, 1.0, DVec3::ZERO).from.is_empty() { return Err("there is no solid to break".into()); } let (lo, hi) = m.bounds(); let s = cx.f("seed");
    let seeds: Vec<DVec3> = match cx.mesh(1) { Some(p) => p.pts.iter().take(200).map(|p| d3(p.p)).collect(), None => (0..n_(cx, "pieces", 1).min(200)).map(|i| d3(lo + (hi - lo) * Vec3::new(rnd(s, i, 0), rnd(s, i, 1), rnd(s, i, 2)))).collect() }; if seeds.is_empty() { return done(cx, m); }
    let (o, n, ok) = fracture(&m, &seeds, cx.color("inside"), cx.f("apart"), cx.f("gap").clamp(0.0, 0.99))?; let r = done(cx, o); note(cx, r, &format!("{n} pieces{}", if ok { "" } else { ", some with small gaps" }))
}

// ---------- convex hull ----------
/// Smallest convex solid around the points, as triangles over a subset of them.
fn quickhull(p: &[DVec3]) -> R<Vec<[u32; 3]>> {
    let flat = || "the points all lie in one plane; a solid needs depth".to_string(); if p.len() < 4 { return Err("needs at least four points".into()); }
    let (lo, hi) = p.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), q| (a.min(*q), b.max(*q))); let size = (hi - lo).max_element(); let eps = size * 1e-7; let far = |f: &dyn Fn(&DVec3) -> f64| (0..p.len()).max_by(|a, b| f(&p[*a]).total_cmp(&f(&p[*b]))).unwrap();
    let ax = if hi.x - lo.x == size { DVec3::X } else if hi.y - lo.y == size { DVec3::Y } else { DVec3::Z }; let a = far(&|q| -q.dot(ax)); let b = far(&|q| q.distance_squared(p[a])); let e = (p[b] - p[a]).normalize_or_zero(); let c = far(&|q| (*q - p[a]).cross(e).length_squared()); let n = (p[b] - p[a]).cross(p[c] - p[a]).normalize_or_zero(); let d = far(&|q| (*q - p[a]).dot(n).abs()); if n == DVec3::ZERO || (p[d] - p[a]).dot(n).abs() <= eps { return Err(flat()); }
    let s = if (p[d] - p[a]).dot(n) > 0.0 { [a, c, b, d] } else { [a, b, c, d] }.map(|i| i as u32);
    struct F { v: [u32; 3], n: DVec3, d: f64, out: Vec<u32>, live: bool } let mut fs: Vec<F> = vec![]; let mut by: HashMap<(u32, u32), usize> = HashMap::new();
    fn add(p: &[DVec3], fs: &mut Vec<F>, by: &mut HashMap<(u32, u32), usize>, v: [u32; 3]) { let q = v.map(|i| p[i as usize]); let n = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or_zero(); for i in 0..3 { by.insert((v[i], v[(i + 1) % 3]), fs.len()); } fs.push(F { v, n, d: n.dot(q[0]), out: vec![], live: true }); }
    for v in [[s[0], s[1], s[2]], [s[0], s[3], s[1]], [s[1], s[3], s[2]], [s[2], s[3], s[0]]] { add(p, &mut fs, &mut by, v); }
    let give = |fs: &mut Vec<F>, from: usize, i: u32| { let q = p[i as usize]; if let Some(f) = fs[from..].iter_mut().find(|f| f.n.dot(q) - f.d > eps) { f.out.push(i); } }; for i in 0..p.len() as u32 { give(&mut fs, 0, i); }
    let start = Instant::now(); let mut work: Vec<usize> = (0..4).collect();
    while let Some(k) = work.pop() {
        if !fs[k].live || fs[k].out.is_empty() { continue; } if start.elapsed().as_secs_f32() > 4.0 { return Err("too many points; thin them out first".into()); }
        let top = *fs[k].out.iter().max_by(|a, b| fs[k].n.dot(p[**a as usize]).total_cmp(&fs[k].n.dot(p[**b as usize]))).unwrap(); let q = p[top as usize]; let mut st = vec![k]; let mut dead = vec![k]; fs[k].live = false; let mut rim = vec![];
        while let Some(j) = st.pop() { let v = fs[j].v; for i in 0..3 { let e = (v[i], v[(i + 1) % 3]); let Some(o) = by.get(&(e.1, e.0)).copied() else { continue }; if !fs[o].live { continue; } if fs[o].n.dot(q) - fs[o].d > eps * 0.5 { fs[o].live = false; dead.push(o); st.push(o); } else { rim.push((e, o)); } } }
        let n0 = fs.len(); let lost: Vec<u32> = dead.iter().flat_map(|j| std::mem::take(&mut fs[*j].out)).filter(|i| *i != top).collect(); for (e, o) in rim { if fs[o].live { add(p, &mut fs, &mut by, [e.0, e.1, top]); } } for i in lost { give(&mut fs, n0, i); } work.extend(n0..fs.len());
    }
    Ok(fs.into_iter().filter(|f| f.live).map(|f| f.v).collect())
}
fn hull_mesh(m: &Mesh, flat: bool) -> R<Mesh> { let w = weld(m); let ix: Vec<u32> = (0..m.pts.len() as u32).filter(|i| w[*i as usize] == *i).collect(); let p: Vec<DVec3> = ix.iter().map(|i| d3(m.pts[*i as usize].p)).collect(); let mut o = Mesh { pts: ix.iter().map(|i| m.pts[*i as usize]).collect(), ..Default::default() }; for t in quickhull(&p)? { o.poly(&t); } o.compact(); if flat { o = unique(&o); } else { o.smooth(); } Ok(o) }
fn o_hull(cx: &mut Cx) -> Res { let mut a = Mesh::default(); for i in 0..cx.ins.len() { if let Some(m) = cx.mesh(i) { a.append(m); } } let m = hull_mesh(&a, cx.b("flat"))?; done(cx, m) }

// ---------- closing and joining borders ----------
fn cap_holes(m: &mut Mesh, fan: bool, most: usize, push: f32) -> usize {
    let bs: Vec<Vec<u32>> = borders(m).into_iter().filter(|b| b.len() <= most).collect(); let n = bs.len();
    for b in bs { let ring: Vec<Point> = b.iter().rev().map(|i| m.pts[*i as usize]).collect(); let tmp = Mesh { pts: ring.clone(), ..Default::default() }; let nn = tmp.face_normal(&Prim { v: (0..ring.len() as u32).collect(), closed: true }).normalize_or(Vec3::Z); let c = ring.iter().map(|p| p.p).sum::<Vec3>() / ring.len() as f32; let (x, y) = (nn.any_orthonormal_vector(), nn.cross(nn.any_orthonormal_vector())); let r = ring.iter().map(|p| p.p.distance(c)).fold(1e-6, f32::max); let uv = |p: Vec3| Vec2::new((p - c).dot(x), (p - c).dot(y)) / r * 0.5 + 0.5;
        let k = m.pts.len() as u32; let l = ring.len() as u32; for p in &ring { m.pts.push(Point { n: nn, uv: uv(p.p), ..*p }); } if fan { let mut mid = ring.iter().fold(Vec4::ZERO, |a, p| a + p.c); mid /= l as f32; m.pts.push(Point { p: c + nn * push, n: nn, uv: Vec2::splat(0.5), c: mid, size: ring[0].size }); for i in 0..l { m.poly(&[k + i, k + (i + 1) % l, k + l]); } } else { m.prims.push(Prim { v: (k..k + l).collect(), closed: true }); } }
    if !m.vel.is_empty() { m.vel.resize(m.pts.len(), Vec3::ZERO); } n
}
fn o_cap(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; let most = match n_(cx, "largest", 0) { 0 => usize::MAX, n => n }; let n = cap_holes(&mut m, cx.m("style") == "center", most, cx.f("push")); if n > 0 && cx.b("smooth") { m.smooth(); } let r = done(cx, m); note(cx, r, &if n == 0 { "no open borders found".to_string() } else { format!("{n} borders closed") }) }
/// Triangles between two rings. `a` is walked forward and `b` alongside it.
fn zip_rings(o: &mut Mesh, a: &[u32], b: &[u32]) {
    let p = |o: &Mesh, i: u32| o.pts[i as usize].p; let (na, nb) = (a.len(), b.len()); let c = |v: &[u32], o: &Mesh| v.iter().map(|i| p(o, *i)).sum::<Vec3>() / v.len() as f32; let shift = c(a, o) - c(b, o);
    // Start where both rings run closest to each other, judged on a sample of places.
    let s = (0..nb).min_by(|x, y| { let k = |s: usize| (0..8).map(|t| (p(o, a[t * na / 8]) - p(o, b[(s + t * nb / 8) % nb]) - shift).length_squared()).sum::<f32>(); k(*x).total_cmp(&k(*y)) }).unwrap_or(0); let (mut i, mut j) = (0, 0);
    while i < na || j < nb { let (x, y) = (a[i % na], b[(s + j) % nb]); let (x1, y1) = (a[(i + 1) % na], b[(s + j + 1) % nb]); let step = if i == na { false } else if j == nb { true } else { let (q, r) = ((i + 1) as f32 / na as f32, (j + 1) as f32 / nb as f32); if (q - r).abs() < 0.25 / na.max(nb) as f32 { (p(o, x1) - p(o, y)).length() <= (p(o, y1) - p(o, x)).length() } else { q < r } }; if step { o.poly(&[x, x1, y]); i += 1; } else { o.poly(&[x, y1, y]); j += 1; } }
}
fn bridge(a: &Mesh, b: Option<&Mesh>) -> R<Mesh> {
    let mut o = a.clone(); let bs = borders(a); let (x, y) = match b { None => { if bs.len() < 2 { return Err("needs two open borders; connect a second mesh or open this one".into()); } let mut it = bs.into_iter(); (it.next().unwrap(), it.next().unwrap()) } Some(b) => { let mut b = b.clone(); let x = bs.into_iter().next().ok_or("input 1 has no open border")?; let mut y = borders(&b).into_iter().next().ok_or("input 2 has no open border")?;
        // Rings of one tunnel run opposite ways. If these do not, the second mesh faces the wrong way.
        let area = |m: &Mesh, r: &[u32]| m.face_normal(&Prim { v: r.to_vec(), closed: true }); if area(a, &x).dot(area(&b, &y)) > 0.0 { flip(&mut b); y.reverse(); } let k = o.pts.len() as u32; o.append(&b); (x, y.iter().map(|i| i + k).collect()) } };
    let mut dup = |v: Vec<u32>| -> Vec<u32> { v.into_iter().map(|i| { let p = o.pts[i as usize]; o.pts.push(p); o.pts.len() as u32 - 1 }).collect() }; let (x, y) = (dup(x.into_iter().rev().collect()), dup(y)); let k = o.prims.len(); zip_rings(&mut o, &x, &y);
    let mut s = Mesh { pts: o.pts.clone(), prims: o.prims[k..].to_vec(), vel: vec![] }; s.smooth(); for i in x.iter().chain(&y) { o.pts[*i as usize].n = s.pts[*i as usize].n; } if !o.vel.is_empty() { o.vel.resize(o.pts.len(), Vec3::ZERO); } Ok(o)
}
fn o_bridge(cx: &mut Cx) -> Res { let a = input(cx, 0)?; let b = cx.mesh(1).cloned(); let m = bridge(&a, b.as_deref())?; done(cx, m) }
fn stitch(m: &mut Mesh, r: f32) -> usize {
    let w = weld(m); let e = loose(m.prims.iter().filter(|p| p.closed).map(|p| p.v.iter().map(|i| w[*i as usize]).collect())); let near: HashSet<(u32, u32)> = e.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).collect(); let mut ids: Vec<u32> = e.iter().flat_map(|e| [e.0, e.1]).collect(); ids.sort_unstable(); ids.dedup();
    let q = |i: u32| m.pts[i as usize].p; let t = Tree::new(ids.iter().map(|i| [d3(q(*i)); 3]).collect()); let mut pairs = vec![]; let mut buf = vec![];
    for (k, i) in ids.iter().enumerate() { buf.clear(); let p = d3(q(*i)); t.touching(p - r as f64, p + r as f64, &mut buf); if buf.len() > 2000 { continue; } for j in &buf { let o = ids[*j as usize]; if *j as usize > k && !near.contains(&(*i, o)) { let d = q(*i).distance(q(o)); if d <= r { pairs.push((d, *i, o)); } } } }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))); let mut used = HashSet::new(); let mut to: HashMap<u32, Vec3> = HashMap::new(); for (_, a, b) in pairs { if used.contains(&a) || used.contains(&b) { continue; } used.extend([a, b]); let c = (q(a) + q(b)) * 0.5; to.insert(a, c); to.insert(b, c); }
    for (i, p) in m.pts.iter_mut().enumerate() { if let Some(c) = to.get(&w[i]) { p.p = *c; } } used.len() / 2
}
fn o_stitch(cx: &mut Cx) -> Res { let mut m = Mesh::default(); for i in 0..cx.ins.len() { if let Some(o) = cx.mesh(i) { cap(m.pts.len() + o.pts.len())?; m.append(o); } } let n = stitch(&mut m, cx.f("distance").max(0.0)); if cx.b("smooth") { m.smooth(); } let r = done(cx, m); note(cx, r, &format!("{n} pairs of border points joined")) }

pub fn register(v: &mut Vec<OpDef>) {
    let d = |ty, g, h, f: CookFn| def(M, ty, g, h, f); let c = "Combine";
    v.extend([
        d("boolean", c, "Adds, subtracts or intersects two closed solids, or draws the line where they meet.", o_boolean).ins(2, 2).menu("operation", "Operation", "subtract union intersect seam"),
        d("fracture", "Modify", "Breaks a closed solid into pieces. Points of a second input choose where.", o_fracture).ins(1, 2).int("pieces", "Pieces", 12, 1, 100).f("seed", "Seed", 1.0, 0.0, 100.0).f("apart", "Move apart", 0.2, 0.0, 2.0).f("gap", "Shrink pieces", 0.0, 0.0, 1.0).color("inside", "Inside color", [1.0, 0.6, 0.35, 1.0]),
        d("convex_hull", c, "Shrink-wraps everything in the smallest solid without dents.", o_hull).ins(1, 16).tog("flat", "Flat shading", true),
        d("cap_holes", "Modify", "Closes open borders with new faces.", o_cap).ins(1, 1).menu("style", "Style", "flat center").f("push", "Push center out", 0.0, -2.0, 2.0).int("largest", "Largest border (0 = any)", 0, 0, 200).tog("smooth", "Smooth shading", false),
        d("bridge", c, "Builds a tunnel between two open borders, of one mesh or of two.", o_bridge).ins(1, 2),
        d("stitch", c, "Joins meshes by pulling nearby border points together.", o_stitch).ins(1, 16).f("distance", "Distance", 0.05, 0.0, 1.0).tog("smooth", "Smooth shading", true),
    ]);
}

#[cfg(test)] mod tests {
    use super::{testing::*, *};
    fn solid(a: &Mesh, b: &Mesh, op: Bool, n: &str) -> f32 { let (m, ok) = boolean(a, b, op).unwrap(); assert!(ok, "{n}: gaps reported"); if m.prims.is_empty() { return 0.0; } closed(&m, n); normals_agree(&m, n); volume(&m) }
    #[test] fn boxes_combine_exactly() {
        let a = box_(Vec3::ONE, [2, 3, 1]); // offset, volume of the overlap
        for (p, k) in [(Vec3::splat(0.5), 0.125), (Vec3::new(0.5, 0.0, 0.0), 0.5), (Vec3::new(0.5, 0.25, 0.0), 0.375), (Vec3::ZERO, 1.0), (Vec3::X, 0.0), (Vec3::X * 3.0, 0.0)] { let b = moved(box_(Vec3::ONE, [1, 2, 2]), p, Vec3::ZERO);
            near(solid(&a, &b, Bool::Union, &format!("union {p}")), 2.0 - k, 1e-3, "union"); near(solid(&a, &b, Bool::Intersect, &format!("intersect {p}")), k, 1e-3, "intersect"); near(solid(&a, &b, Bool::Subtract, &format!("subtract {p}")), 1.0 - k, 1e-3, "subtract"); }
        let hole = moved(box_(Vec3::new(0.4, 0.4, 2.0), [1; 3]), Vec3::ZERO, Vec3::ZERO); let (m, _) = boolean(&a, &hole, Bool::Subtract).unwrap(); near(volume(&m), 1.0 - 0.16, 1e-3, "hole"); closed(&m, "hole"); let c = box_(Vec3::splat(0.5), [1; 3]); near(solid(&a, &c, Bool::Subtract, "cavity"), 0.875, 1e-3, "cavity"); near(solid(&a, &c, Bool::Union, "swallowed"), 1.0, 1e-3, "swallowed");
        let bounds = boolean(&a, &moved(c, Vec3::X * 0.5, Vec3::ZERO), Bool::Union).unwrap().0.bounds(); assert!((bounds.1.x - 0.75).abs() < 1e-6 && (bounds.0.x + 0.5).abs() < 1e-6);
    }
    #[test] fn round_shapes_combine() {
        let shapes = [("sphere", sphere_uv(Vec3::ONE, 24, 16)), ("ico", ico(2)), ("torus", torus(0.9, 0.35, 24, 12)), ("tube", tube(0.6, 0.4, 2.2, 20, 3, true)), ("box", box_(Vec3::splat(1.4), [3; 3]))];
        for (i, (n, a)) in shapes.iter().enumerate() { for (j, (o, b)) in shapes.iter().enumerate() { let k = i * 5 + j; let b = moved(b.clone(), Vec3::new(rnd(1.0, k, 0), rnd(1.0, k, 1), rnd(1.0, k, 2)) * 0.8 - 0.4, if k % 3 == 0 { Vec3::ZERO } else { Vec3::new(rnd(2.0, k, 0), rnd(2.0, k, 1), 0.3) * 180.0 }); let (va, vb) = (volume(a), volume(&b)); let t = |x: &str| format!("{n} {x} {o}");
            let (u, x, s) = (solid(a, &b, Bool::Union, &t("union")), solid(a, &b, Bool::Intersect, &t("intersect")), solid(a, &b, Bool::Subtract, &t("subtract"))); near(u + x, va + vb, 0.003, &t("+")); near(s + x, va, 0.003, &t("-")); assert!(x > 0.0 && u > va.max(vb)); } }
        // Exactly aligned copies, the worst case for the arithmetic.
        let s = sphere_uv(Vec3::ONE, 16, 12); near(solid(&s, &s, Bool::Union, "same"), volume(&s), 1e-3, "same"); near(solid(&s, &moved(s.clone(), Vec3::X * 0.5, Vec3::ZERO), Bool::Union, "slid"), volume(&s) * 2.0 - solid(&s, &moved(s.clone(), Vec3::X * 0.5, Vec3::ZERO), Bool::Intersect, "slid"), 2e-3, "slid");
    }
    #[test] fn boolean_refuses_open_meshes_and_draws_seams() {
        let s = sphere_uv(Vec3::ONE, 32, 16); let mut g = Mesh::default(); sheet(&mut g, 4, 4, |u, v| (Vec3::new(u * 4.0 - 2.0, v * 4.0 - 2.0, 0.1), Vec3::Z)); assert!(boolean(&s, &g, Bool::Union).unwrap_err().contains("input 2")); let l = seam(&s, &g).unwrap(); assert_eq!(l.prims.len(), 1); let r = (1.0f32 - 0.01).sqrt(); for p in &l.pts { near(p.p.z, 0.1, 1e-4, "seam plane"); near(p.p.truncate().length(), r, 0.03, "seam radius"); } assert_eq!(l.prims[0].v[0], *l.prims[0].v.last().unwrap());
        let e = Mesh::default(); near(solid(&s, &e, Bool::Subtract, "nothing"), volume(&s), 1e-4, "nothing"); assert_eq!(solid(&e, &e, Bool::Union, "empty"), 0.0);
    }
    #[test] fn fracture_keeps_the_volume() {
        for (n, m) in [("box", box_(Vec3::new(1.0, 2.0, 1.0), [1; 3])), ("sphere", sphere_uv(Vec3::ONE, 16, 10)), ("torus", torus(1.0, 0.4, 16, 10))] { let (lo, hi) = m.bounds(); let seeds: Vec<DVec3> = (0..10).map(|i| d3(lo + (hi - lo) * Vec3::new(rnd(3.0, i, 0), rnd(3.0, i, 1), rnd(3.0, i, 2)))).collect(); let (o, k, ok) = fracture(&m, &seeds, Vec4::ONE, 0.0, 0.0).unwrap(); assert!(ok && k >= 9, "{n}: {k} pieces"); closed(&o, n); near(volume(&o), volume(&m), 0.003, n); let b = o.bounds(); assert!(b.0.distance(lo) < 1e-4 && b.1.distance(hi) < 1e-4); let far = fracture(&m, &seeds, Vec4::ONE, 1.0, 0.1).unwrap().0; closed(&far, n); let b = far.bounds(); assert!((b.1 - b.0).length() > (hi - lo).length() * 1.1); }
    }
    #[test] fn hulls() {
        let c = hull_mesh(&box_(Vec3::ONE, [4; 3]), true).unwrap(); closed(&c, "cube hull"); near(volume(&c), 1.0, 1e-4, "cube hull"); assert_eq!(euler(&c), 2);
        let mut m = Mesh::default(); for i in 0..3000 { m.pt(Vec3::new(rnd(1.0, i, 0), rnd(1.0, i, 1), rnd(1.0, i, 2)) * 2.0 - 1.0, Vec3::Z, Vec2::ZERO); } let h = hull_mesh(&m, false).unwrap(); closed(&h, "cloud"); assert_eq!(euler(&h), 2); for p in &h.prims { let n = h.face_normal(p).normalize(); let d = n.dot(h.pts[p.v[0] as usize].p); assert!(m.pts.iter().all(|q| n.dot(q.p) < d + 1e-4)); } let s = ico(3); let h = hull_mesh(&s, false).unwrap(); closed(&h, "sphere hull"); near(volume(&h), volume(&s), 0.01, "sphere hull"); let t = hull_mesh(&torus(1.0, 0.3, 24, 12), true).unwrap(); closed(&t, "torus hull"); assert!(volume(&t) > volume(&torus(1.0, 0.3, 24, 12)));
        let mut f = Mesh::default(); sheet(&mut f, 3, 3, |u, v| (Vec3::new(u, v, 0.0), Vec3::Z)); assert!(hull_mesh(&f, true).unwrap_err().contains("plane")); assert!(hull_mesh(&Mesh::default(), true).is_err());
    }
    #[test] fn borders_close() {
        for fan in [false, true] { let mut t = tube(1.0, 0.7, 1.0, 12, 2, false); assert_eq!(cap_holes(&mut t, fan, usize::MAX, 0.0), 2); closed(&t, "capped tube"); assert_eq!(euler(&t), 2); let mut h = clip(&sphere_uv(Vec3::ONE, 20, 12), Vec3::Y, 0.1); assert_eq!(cap_holes(&mut h, fan, usize::MAX, 0.0), 1); closed(&h, "capped dome"); assert_eq!(cap_holes(&mut h, fan, 99, 0.0), 0); }
        let mut t = tube(1.0, 1.0, 1.0, 12, 1, false); assert_eq!(cap_holes(&mut t, false, 5, 0.0), 0);
        let a = clip(&sphere_uv(Vec3::ONE, 20, 12), Vec3::NEG_Y, 0.2); let b = moved(clip(&ico(3), Vec3::Y, 0.3), Vec3::Y * 1.5, Vec3::ZERO); let m = bridge(&a, Some(&b)).unwrap(); closed(&m, "bridge"); assert_eq!(euler(&m), 2); assert!(volume(&m) > 4.0, "{}", volume(&m)); let (mut a, b) = (tube(0.5, 0.5, 1.0, 9, 1, false), tube(1.0, 1.0, 1.0, 14, 1, false)); flip(&mut a); a.append(&b); assert!(bridge(&box_(Vec3::ONE, [1; 3]), None).is_err()); let t = tube(0.5, 1.0, 1.0, 9, 3, false); let m = bridge(&t, None).unwrap(); closed(&m, "bridge to itself"); assert_eq!(euler(&m), 0);
        let mut g = Mesh::default(); sheet(&mut g, 4, 4, |u, v| (Vec3::new(u, v, 0.0), Vec3::Z)); let mut two = g.clone(); two.append(&moved(g.clone(), Vec3::X * 1.02, Vec3::ZERO)); assert_eq!(stitch(&mut two, 0.05), 5); assert_eq!(borders(&two).len(), 1); near(two.pts.iter().filter(|p| (p.p.x - 1.01).abs() < 1e-4).count() as f32, 10.0, 0.0, "seam");
    }
}
