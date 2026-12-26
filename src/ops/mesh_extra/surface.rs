//! Changing how a surface is built: reduction, refinement, duals, triangulating points, implicit surfaces, projecting onto other meshes.
use super::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

// ---------- reduction ----------
/// Squared distance to a set of planes, as a symmetric 4x4 matrix.
#[derive(Clone, Copy, Default)] struct Quad([f64; 10]);
impl Quad {
    fn plane(n: DVec3, d: f64, w: f64) -> Quad { let (a, b, c) = (n.x, n.y, n.z); Quad([a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d].map(|x| x * w)) }
    fn add(&mut self, o: &Quad) { for (a, b) in self.0.iter_mut().zip(o.0) { *a += b; } }
    fn at(&self, p: DVec3) -> f64 { let q = &self.0; let (x, y, z) = (p.x, p.y, p.z); (q[0] * x * x + q[4] * y * y + q[7] * z * z + 2.0 * (q[1] * x * y + q[2] * x * z + q[5] * y * z + q[3] * x + q[6] * y + q[8] * z) + q[9]).max(0.0) }
    fn best(&self) -> Option<DVec3> { let q = &self.0; let m = glam::DMat3::from_cols(DVec3::new(q[0], q[1], q[2]), DVec3::new(q[1], q[4], q[5]), DVec3::new(q[2], q[5], q[7])); let t = q[0] + q[4] + q[7]; (m.determinant().abs() > 1e-6 * t * t * t).then(|| m.inverse() * -DVec3::new(q[3], q[6], q[8])).filter(|p| p.is_finite()) }
}
#[derive(PartialEq)] struct Cost(f64); impl Eq for Cost {} impl PartialOrd for Cost { fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) } } impl Ord for Cost { fn cmp(&self, o: &Self) -> std::cmp::Ordering { self.0.total_cmp(&o.0) } }
/// Collapse the least noticeable edges until `goal` triangles remain.
fn reduce(m: &Mesh, goal: usize, pin: bool) -> R<Mesh> {
    let w = weld(m); let t = tris(m); if t.len() / 3 > 400_000 { return Err("at most 400000 triangles can be reduced".into()); } let (lo, hi) = m.bounds(); let s = d3(hi - lo).max_element().max(1e-9); let c = d3(lo);
    let mut p: Vec<DVec3> = m.pts.iter().map(|p| (d3(p.p) - c) / s).collect(); let mut a: Vec<Point> = m.pts.clone(); let mut f: Vec<[u32; 3]> = t.chunks_exact(3).map(|t| [w[t[0] as usize], w[t[1] as usize], w[t[2] as usize]]).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).collect();
    let mut of: Vec<Vec<u32>> = vec![vec![]; p.len()]; let mut q = vec![Quad::default(); p.len()]; let mut count: HashMap<(u32, u32), u32> = HashMap::new();
    for (i, t) in f.iter().enumerate() { let v = t.map(|k| p[k as usize]); let n = (v[1] - v[0]).cross(v[2] - v[0]); let area = n.length(); let n = n.normalize_or_zero(); let k = Quad::plane(n, -n.dot(v[0]), area); for j in 0..3 { of[t[j] as usize].push(i as u32); q[t[j] as usize].add(&k); let (x, y) = (t[j], t[(j + 1) % 3]); *count.entry((x.min(y), x.max(y))).or_default() += 1; } }
    // Borders get upright walls that make leaving them expensive.
    let mut rim = vec![false; p.len()]; for t in &f { let v = t.map(|k| p[k as usize]); let n = (v[1] - v[0]).cross(v[2] - v[0]).normalize_or_zero(); for j in 0..3 { let (x, y) = (t[j], t[(j + 1) % 3]); if count[&(x.min(y), x.max(y))] == 1 { let e = v[(j + 1) % 3] - v[j]; let k = e.cross(n).normalize_or_zero(); let k = Quad::plane(k, -k.dot(v[j]), e.length_squared() * 20.0); for i in [x, y] { q[i as usize].add(&k); rim[i as usize] = true; } } } }
    let place = |p: &[DVec3], q: &[Quad], x: u32, y: u32, rim: &[bool]| -> (f64, DVec3) { let (i, j) = (x as usize, y as usize); let mut k = q[i]; k.add(&q[j]); let mut c = vec![p[i], p[j], (p[i] + p[j]) * 0.5]; if pin && rim[i] != rim[j] { c = vec![if rim[i] { p[i] } else { p[j] }]; } else if let Some(b) = k.best() && b.distance((p[i] + p[j]) * 0.5) < p[i].distance(p[j]) * 2.0 { c.push(b); } let l = p[i].distance_squared(p[j]) * 1e-9; c.into_iter().map(|c| (k.at(c) + l, c)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap() };
    let mut ver = vec![0u32; p.len()]; let mut heap = BinaryHeap::new(); let mut es: Vec<(u32, u32)> = count.keys().copied().collect(); es.sort_unstable(); for (x, y) in es { if pin && rim[x as usize] && rim[y as usize] { continue; } heap.push(Reverse((Cost(place(&p, &q, x, y, &rim).0), x, y, 0u32))); }
    let mut live = f.len(); let mut dead = vec![false; f.len()];
    while live > goal { let Some(Reverse((_, x, y, v))) = heap.pop() else { break }; let (i, j) = (x as usize, y as usize); if v != ver[i] + ver[j] || of[i].is_empty() || of[j].is_empty() { continue; }
        let (_, to) = place(&p, &q, x, y, &rim); let ring = |k: usize| -> HashSet<u32> { of[k].iter().flat_map(|t| f[*t as usize]).filter(|v| *v as usize != k).collect() }; let (rx, ry) = (ring(i), ring(j)); let shared: Vec<u32> = of[i].iter().copied().filter(|t| f[*t as usize].contains(&y)).collect();
        // Only collapse where the surface stays a surface, and no triangle turns over.
        if shared.is_empty() || rx.intersection(&ry).count() != shared.len() || (rim[i] && rim[j] && shared.len() != 1) || (shared.len() == 2 && rx.union(&ry).count() <= 4) { continue; }
        let turns = [(i, y), (j, x)].iter().any(|(k, o)| of[*k].iter().any(|t| { let t = f[*t as usize]; if t.contains(o) { return false; } let a = t.map(|v| p[v as usize]); let b = t.map(|v| if v as usize == *k { to } else { p[v as usize] }); let (n, m) = ((a[1] - a[0]).cross(a[2] - a[0]), (b[1] - b[0]).cross(b[2] - b[0])); n.dot(m) <= 0.2 * n.length() * m.length() })); if turns { continue; }
        let l = p[i].distance_squared(p[j]); let k = if l > 0.0 { ((to - p[i]).dot(p[j] - p[i]) / l).clamp(0.0, 1.0) as f32 } else { 0.0 }; a[i] = mixp(&a[i], &a[j], k); p[i] = to; let qj = q[j]; q[i].add(&qj); rim[i] |= rim[j];
        for t in shared { dead[t as usize] = true; live -= 1; for v in f[t as usize] { of[v as usize].retain(|k| *k != t); } } for t in std::mem::take(&mut of[j]) { for v in f[t as usize].iter_mut() { if *v == y { *v = x; } } of[i].push(t); } ver[i] += 1; ver[j] += 1;
        let mut nb: Vec<u32> = of[i].iter().flat_map(|t| f[*t as usize]).filter(|v| *v != x).collect(); nb.sort_unstable(); nb.dedup(); for n in nb { if pin && rim[i] && rim[n as usize] { continue; } heap.push(Reverse((Cost(place(&p, &q, x, n, &rim).0), x, n, ver[i] + ver[n as usize]))); } }
    for (a, p) in a.iter_mut().zip(&p) { a.p = (*p * s + c).as_vec3(); } let mut o = Mesh { pts: a, prims: f.iter().zip(&dead).filter(|(_, d)| !**d).map(|(t, _)| Prim { v: t.to_vec(), closed: true }).collect(), vel: vec![] }; for l in m.prims.iter().filter(|p| !p.closed) { let v = l.v.iter().map(|i| { o.pts.push(m.pts[*i as usize]); o.pts.len() as u32 - 1 }).collect(); o.line(v); } o.compact(); o.smooth(); Ok(o)
}
fn o_reduce(cx: &mut Cx) -> Res { let m = input(cx, 0)?; let n = tris(&m).len() / 3; let goal = if cx.m("by") == "count" { n_(cx, "count", 0) } else { (n as f32 * cx.f("keep").clamp(0.0, 1.0)).round() as usize }; let mut o = reduce(&m, goal, cx.b("pin"))?; if cx.b("flat") { o = unique(&o); } let r = done(cx, o); note(cx, r, &format!("from {n} triangles")) }

// ---------- refinement ----------
/// Split long edges at their middle until none exceeds `l`. Neighbours always agree on where.
fn refine(m: &Mesh, l: f32, most: usize) -> R<Mesh> {
    let mut o = Mesh { pts: m.pts.clone(), prims: vec![], vel: vec![] }; let mut t: Vec<[u32; 3]> = tris(m).chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect(); let avg = |a: &Point, b: &Point| Point { p: (a.p + b.p) * 0.5, n: (a.n + b.n).normalize_or(a.n), uv: (a.uv + b.uv) * 0.5, c: (a.c + b.c) * 0.5, size: (a.size + b.size) * 0.5 };
    for _ in 0..most { let mut mid: HashMap<(u32, u32), u32> = HashMap::new(); let mut n = Vec::with_capacity(t.len()); let mut any = false;
        for v in &t { let e: [Option<u32>; 3] = std::array::from_fn(|i| { let (a, b) = (v[i], v[(i + 1) % 3]); if o.pts[a as usize].p.distance(o.pts[b as usize].p) <= l { return None; } Some(*mid.entry((a.min(b), a.max(b))).or_insert_with(|| { let q = avg(&o.pts[a as usize], &o.pts[b as usize]); o.pts.push(q); o.pts.len() as u32 - 1 })) }); let [a, b, c] = *v;
            match e { [None, None, None] => { n.push(*v); continue; } [Some(x), Some(y), Some(z)] => n.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]), _ => { let r = (0..3).find(|i| e[*i].is_some() && e[(*i + 2) % 3].is_none()).unwrap(); let (a, b, c) = (v[r], v[(r + 1) % 3], v[(r + 2) % 3]); let x = e[r].unwrap(); match e[(r + 1) % 3] { None => n.extend([[a, x, c], [x, b, c]]), Some(y) => n.extend([[x, b, y], [a, x, y], [a, y, c]]) } } } any = true; }
        t = n; cap(t.len())?; cap(o.pts.len())?; if !any { break; } }
    for v in t { o.poly(&v); }
    for p in m.prims.iter().filter(|p| !p.closed) { let mut v = vec![]; for (j, i) in p.v.iter().enumerate() { if j > 0 { let (a, b) = (m.pts[p.v[j - 1] as usize], m.pts[*i as usize]); let n = ((a.p.distance(b.p) / l).ceil() as usize).clamp(1, 1 << most.min(20)); cap(o.pts.len() + n)?; for k in 1..n { o.pts.push(mixp(&a, &b, k as f32 / n as f32)); v.push(o.pts.len() as u32 - 1); } } v.push(*i); } o.line(v); }
    o.compact(); Ok(o)
}
fn o_refine(cx: &mut Cx) -> Res { let m = input(cx, 0)?; let o = refine(&m, cx.f("length").max(1e-5), n_(cx, "passes", 0).min(20))?; done(cx, o) }
/// Swap faces and corners: each face becomes a point, each corner a face.
fn dual(m: &Mesh) -> Mesh {
    let w = weld(m); let mut o = Mesh::default(); let mut nx: BTreeMap<u32, HashMap<u32, (u32, u32)>> = BTreeMap::new(); let mut at: HashMap<u32, usize> = HashMap::new();
    for p in m.prims.iter().filter(|p| p.closed) { let mut v: Vec<u32> = p.v.iter().map(|i| w[*i as usize]).collect(); v.dedup(); if v.len() > 1 && v[0] == v[v.len() - 1] { v.pop(); } let n = v.len(); if n < 3 { continue; } let q = |i: &u32| m.pts[*i as usize]; let k = 1.0 / n as f32; o.pts.push(Point { p: centre(m, p), n: m.face_normal(p).normalize_or(Vec3::Z), uv: p.v.iter().map(|i| q(i).uv).sum::<Vec2>() / p.v.len() as f32, c: v.iter().map(|i| q(i).c).sum::<Vec4>() * k, size: q(&v[0]).size }); let f = o.pts.len() as u32 - 1;
        // Around a corner, faces are linked by the edges they share.
        for i in 0..n { at.insert(v[i], i); nx.entry(v[i]).or_default().insert(v[(i + 1) % n], (v[(i + n - 1) % n], f)); } }
    for r in nx.values() { let Some(s) = r.keys().min().copied() else { continue }; let mut v = vec![]; let mut e = s; while let Some((n, f)) = r.get(&e) { v.push(*f); e = *n; if e == s || v.len() > r.len() { break; } } if e == s && v.len() == r.len() && v.len() > 2 { o.poly(&v); } } o.compact(); o
}
fn o_dual(cx: &mut Cx) -> Res { let m = input(cx, 0)?; let mut o = dual(&m); if cx.b("flat") { o = unique(&o); } else { o.smooth(); } done(cx, o) }

// ---------- triangulating points ----------
/// Triangles whose circumcircles hold no other point, counter-clockwise.
fn delaunay(p: &[Vec2]) -> Vec<[u32; 3]> {
    let (lo, hi) = p.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), q| (a.min(*q), b.max(*q))); let s = (hi - lo).max_element() as f64; if p.len() < 3 || s <= 0.0 { return vec![]; } let n = p.len();
    // A minute shake settles points that lie on one circle, as in a grid.
    let mut q: Vec<glam::DVec2> = p.iter().enumerate().map(|(i, v)| (v.as_dvec2() - lo.as_dvec2()) / s + glam::DVec2::new(rnd(7.0, i, 1) as f64 - 0.5, rnd(7.0, i, 2) as f64 - 0.5) * 2e-7).collect(); q.extend([glam::DVec2::new(-3e3, -1e3), glam::DVec2::new(3e3, -1e3), glam::DVec2::new(0.5, 4e3)]);
    let mut ix: Vec<u32> = (0..n as u32).collect(); ix.sort_by(|a, b| q[*a as usize].x.total_cmp(&q[*b as usize].x)); struct T { v: [u32; 3], c: glam::DVec2, r: f64 } let make = |v: [u32; 3]| { let [a, b, c] = v.map(|i| q[i as usize]); let (b, c) = (b - a, c - a); let d = 2.0 * b.perp_dot(c); let u = glam::DVec2::new(c.y * b.length_squared() - b.y * c.length_squared(), b.x * c.length_squared() - c.x * b.length_squared()) / d; T { v, c: a + u, r: u.length_squared() } };
    let mut open = vec![make([n as u32, n as u32 + 1, n as u32 + 2])]; let mut done = vec![];
    for i in ix { let c = q[i as usize]; let mut rim: Vec<(u32, u32)> = vec![]; let mut k = 0; while k < open.len() { let t = &open[k]; let dx = c.x - t.c.x; if dx > 0.0 && dx * dx > t.r { done.push(open.swap_remove(k).v); } else if c.distance_squared(t.c) < t.r { let v = open.swap_remove(k).v; for j in 0..3 { let e = (v[j], v[(j + 1) % 3]); if let Some(x) = rim.iter().position(|r| *r == (e.1, e.0)) { rim.swap_remove(x); } else { rim.push(e); } } } else { k += 1; } } for (a, b) in rim { if (q[b as usize] - q[a as usize]).perp_dot(c - q[a as usize]) != 0.0 { open.push(make([a, b, i])); } } }
    done.extend(open.into_iter().map(|t| t.v)); done.retain(|t| t.iter().all(|i| (*i as usize) < n) && { let [a, b, c] = t.map(|i| p[i as usize].as_dvec2()); (b - a).perp_dot(c - a) > s * s * 1e-7 }); done
}
fn o_delaunay(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; if m.pts.len() > 50_000 { return Err("at most 50000 points can be connected".into()); } let k = cx.m("plane"); let flat = |p: Vec3| match k { "xz" => Vec2::new(p.x, -p.z), "yz" => Vec2::new(-p.z, p.y), _ => p.truncate() }; let mut seen = HashSet::new(); let mut o = Mesh { pts: m.pts.iter().filter(|p| seen.insert(key(flat(p.p).extend(0.0)))).copied().collect(), ..Default::default() }; let q: Vec<Vec2> = o.pts.iter().map(|p| flat(p.p)).collect(); let far = cx.f("longest");
    let t = delaunay(&q); if t.is_empty() { return Err("needs three points or more that are not in one line".into()); } for v in t { if far <= 0.0 || (0..3).all(|i| q[v[i] as usize].distance(q[v[(i + 1) % 3] as usize]) <= far) { o.poly(&v); } } let (lo, hi) = q.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), q| (a.min(*q), b.max(*q))); for (p, q) in o.pts.iter_mut().zip(&q) { p.uv = (*q - lo) / (hi - lo).max(Vec2::splat(1e-6)); } o.smooth(); done(cx, o)
}

// ---------- implicit surfaces ----------
/// Surface between grid places below zero (inside) and above it, by cutting each cell into six tetrahedra.
pub fn surface_of(f: &[f32], d: [usize; 3], pos: &dyn Fn(usize, usize, usize) -> Vec3) -> R<Mesh> {
    let id = |x: usize, y: usize, z: usize| x + d[0] * (y + d[1] * z); let at = |i: usize| pos(i % d[0], i / d[0] % d[1], i / d[0] / d[1]); let mut m = Mesh::default(); let mut map: HashMap<(usize, usize), u32> = HashMap::new(); const PATHS: [[usize; 2]; 6] = [[1, 3], [3, 2], [2, 6], [6, 4], [4, 5], [5, 1]];
    for z in 0..d[2] - 1 { for y in 0..d[1] - 1 { for x in 0..d[0] - 1 { let c: [usize; 8] = std::array::from_fn(|k| id(x + (k & 1), y + (k >> 1 & 1), z + (k >> 2))); let s = c.iter().filter(|i| f[**i] < 0.0).count(); if s == 0 || s == 8 { continue; } cap(m.prims.len())?;
        for [a, b] in PATHS { let v = [c[0], c[a], c[b], c[7]]; let mask = (0..4).fold(0, |k, i| k | ((f[v[i]] < 0.0) as usize) << i); if mask == 0 || mask == 15 { continue; } let mut e = |i: usize, j: usize| { let (i, j) = (v[i].min(v[j]), v[i].max(v[j])); *map.entry((i, j)).or_insert_with(|| m.pt(at(i).lerp(at(j), (f[i] / (f[i] - f[j])).clamp(0.01, 0.99)), Vec3::Y, Vec2::ZERO)) };
            // Written for an inside corner 0; other cases follow by even permutations and by turning the face around.
            let q: Vec<u32> = match mask { 1 | 14 => vec![e(0, 1), e(0, 2), e(0, 3)], 2 | 13 => vec![e(1, 0), e(1, 3), e(1, 2)], 4 | 11 => vec![e(2, 0), e(2, 1), e(2, 3)], 8 | 7 => vec![e(3, 0), e(3, 2), e(3, 1)], 3 | 12 => vec![e(0, 2), e(0, 3), e(1, 3), e(1, 2)], 5 | 10 => vec![e(0, 3), e(0, 1), e(2, 1), e(2, 3)], _ => vec![e(0, 1), e(0, 2), e(3, 2), e(3, 1)] };
            if matches!(mask, 1 | 2 | 4 | 8 | 3 | 5 | 9) { m.poly(&q); } else { m.poly(&q.into_iter().rev().collect::<Vec<_>>()); } } } } }
    Ok(m)
}
fn field(kind: &str, p: Vec3, t: f32) -> f32 {
    let gy = |p: Vec3| { let (s, c) = (p.map(f32::sin), p.map(f32::cos)); s.x * c.y + s.y * c.z + s.z * c.x };
    match kind { "gyroid" => gy(p * 4.0 + t), "lattice" => { let c = (p * 4.0 + t).map(f32::cos); -(c.x + c.y + c.z) } "torus" => Vec2::new(p.x.hypot(p.z) - 0.65, p.y).length() - 0.28, "capsule" => (p - Vec3::Y * p.y.clamp(-0.45, 0.45)).length() - 0.4, "heart" => { let q = p * 1.35; let a = q.x * q.x + 2.25 * q.z * q.z + q.y * q.y - 1.0; a * a * a - q.x * q.x * q.y.powi(3) - 0.1125 * q.z * q.z * q.y.powi(3) }
        "pebble" => p.length() - 0.7 - 0.25 * fbm(p.x * 1.5, p.y * 1.5 + t, p.z * 1.5, 3, 0.5), "star" => { let a = p.abs(); a.map(|x| x.max(1e-9).powf(0.75)).element_sum() - 0.9 } _ => p.length() - 0.8 }
}
fn o_iso(cx: &mut Cx) -> Res {
    let n = n_(cx, "res", 4).min(160); let kind = cx.m("shape").to_string(); let rest = kind != "expression" && (cx.f("speed") == 0.0 || !matches!(kind.as_str(), "gyroid" | "lattice" | "pebble")); if rest && let Some(r) = still(cx) { return r; } let half = (cx.v3("size").abs() * 0.5).clamp(Vec3::splat(1e-3), Vec3::splat(1e5)); let h = half.max_element() * 2.0 / n as f32; let d = [0, 1, 2].map(|i| ((half[i] * 2.0 / h).round() as usize).max(1) + 1); let step = half * 2.0 / Vec3::from_array(d.map(|x| (x - 1) as f32)); let pos = |x: usize, y: usize, z: usize| -half + Vec3::new(x as f32, y as f32, z as f32) * step; let total = mul(&d); let (lv, th, t) = (cx.f("level"), cx.f("shell"), cx.e.abs_time as f32 * cx.f("speed"));
    let place = |i: usize| pos(i % d[0], i / d[0] % d[1], i / d[0] / d[1]); let mut f: Vec<f32> = if kind == "expression" { if total > 200_000 { return Err("expressions allow a resolution of about 57; lower it".into()); } let it: Vec<Point> = (0..total).map(|i| Point { p: place(i), ..Default::default() }).collect(); per_point(cx, &cx.s("expr"), &it)?.iter().map(|v| vnum(v).ok_or("the expression must give a number")).collect::<Result<_, _>>()? } else { (0..total).map(|i| field(&kind, place(i), t)).collect() };
    for v in f.iter_mut() { *v = if v.is_finite() { *v - lv } else { 1.0 }; if th > 0.0 { *v = v.abs() - th; } } if cx.b("closed") { for (i, v) in f.iter_mut().enumerate() { let (x, y, z) = (i % d[0], i / d[0] % d[1], i / d[0] / d[1]); if x == 0 || y == 0 || z == 0 || x + 1 == d[0] || y + 1 == d[1] || z + 1 == d[2] { *v = v.max(1e-3); } } }
    let mut m = surface_of(&f, d, &pos)?; m.smooth(); for p in m.pts.iter_mut() { p.uv = sph_uv(p.p.normalize_or(Vec3::Y)); } let r = done(cx, m); if rest { keep_still(cx, &r); } r
}

// ---------- using another mesh ----------
fn o_ray(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let t = Target::new(cx.mesh(1).cloned().ok_or("connect a mesh to project onto")?); if !t.solid { return Err("the second input has no faces to land on".into()); } let mode = cx.m("mode"); let dir = cx.v3("d").normalize_or(Vec3::NEG_Y); let (lift, k, both) = (cx.f("lift"), cx.f("mix"), cx.b("both")); let mut miss = vec![];
    for (i, p) in m.pts.iter_mut().enumerate() { let hit = if mode == "nearest" { t.tree.nearest(d3(p.p), f64::MAX) } else { let d = d3(if mode == "normal" { p.n } else { dir }).normalize_or_zero(); if d == DVec3::ZERO { None } else { let o = d3(p.p) - d * 1e-7; let a = t.tree.first(o, d); let b = if both { t.tree.first(d3(p.p) + d * 1e-7, -d) } else { None }; match (a, b) { (Some(a), Some(b)) => Some(if b.0 < a.0 { b } else { a }), (a, b) => a.or(b) } } };
        if let Some((_, i, w)) = hit { let q = t.at(i, w); let n = t.normal(i); p.p = p.p.lerp(q.p + n * lift, k); if cx.b("color") { p.c = q.c; } if cx.b("normals") { p.n = n; } } else { miss.push(i as u32); } }
    let n = miss.len(); if !cx.b("keep") && n > 0 { let gone: HashSet<u32> = miss.into_iter().collect(); let loose = m.prims.is_empty(); if loose { let mut i = 0; m.pts.retain(|_| { i += 1; !gone.contains(&(i - 1)) }); } else { m.prims.retain(|p| !p.v.iter().any(|i| gone.contains(i))); m.compact(); } } let r = done(cx, m); note(cx, r, &if n > 0 { format!("{n} points missed") } else { String::new() })
}
fn o_transfer(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let t = Target::new(cx.mesh(1).cloned().ok_or("connect a mesh to read from")?); let (r, soft) = (cx.f("reach").max(0.0), cx.f("soft").clamp(0.0, 1.0)); let far = if r > 0.0 { r as f64 } else { f64::MAX }; let (c, u, n, s) = (cx.b("color"), cx.b("uv"), cx.b("normal"), cx.b("size"));
    for p in m.pts.iter_mut() { if let Some((d, i, w)) = t.tree.nearest(d3(p.p), far) { let q = t.at(i, w); let k = if r > 0.0 && soft > 0.0 { smoothstep((1.0 - d as f32 / r) / soft) } else { 1.0 }; if c { p.c = p.c.lerp(q.c, k); } if u { p.uv = p.uv.lerp(q.uv, k); } if n { p.n = p.n.lerp(q.n, k).normalize_or(q.n); } if s { p.size += (q.size - p.size) * k; } } } done(cx, m)
}
/// Lay the first mesh onto the second, reading its x and y as texture coordinates there.
fn o_creep(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let t = Target::new(cx.mesh(1).cloned().ok_or("connect a surface to lie on")?); if !t.solid { return Err("the second input has no faces to lie on".into()); } let flat = Tree::new(t.ix.chunks_exact(3).map(|k| [0, 1, 2].map(|j| t.m.pts[k[j] as usize].uv.extend(0.0).as_dvec3())).collect()); let (lo, hi) = m.bounds(); let s = (hi - lo).max(Vec3::splat(1e-6)); let (a, b, deep) = (cx.v2("start"), cx.v2("end"), cx.f("depth"));
    for p in m.pts.iter_mut() { let q = (p.p - lo) / s; let mut u = a + (b - a) * q.truncate(); if cx.b("wrap") { u = u.map(|x| if (0.0..=1.0).contains(&x) { x } else { x.rem_euclid(1.0) }); } if let Some((_, i, w)) = flat.nearest(u.extend(0.0).as_dvec3(), f64::MAX) { let q = t.at(i, w); p.p = q.p + q.n * (p.p.z - lo.z) * deep; p.n = q.n; } } m.smooth(); done(cx, m)
}
fn o_lod(cx: &mut Cx) -> Res {
    let n = cx.ins.iter().rposition(|i| matches!(i, Out::Mesh(_))).map_or(0, |i| i + 1); if n == 0 { return Ok(Out::None); } let id = match cx.target("camera") { Some(i) => i, None if cx.s("camera").trim().is_empty() => return Ok(cx.ins[0].clone()), None => return Err(format!("no operator called '{}'", cx.s("camera"))) };
    let base = cx.base(); let eye = crate::ops::comp::world_matrix(cx.e, id).w_axis.truncate(); let at = crate::ops::comp::world_matrix(cx.e, base).transform_point3(cx.v3("t")); let d = eye.distance(at); let (f, g) = (cx.f("first").max(1e-4), cx.f("factor").max(1.01)); let k = if d < f { 0 } else { (((d / f).ln() / g.ln()).floor() as usize + 1).min(n - 1) }; cx.info(format!("distance {d:.2}, showing input {}", k + 1)); Ok(cx.ins[k].clone())
}
fn o_object(cx: &mut Cx) -> Res {
    let base = cx.base(); let pat = cx.s("from"); if pat.trim().is_empty() { return Err("choose the operators or geometry components to bring in".into()); } let ids: Vec<_> = cx.e.g.matches(base, &pat).into_iter().filter(|i| *i != cx.id).collect(); if ids.is_empty() { return Err(format!("nothing is called '{pat}'")); }
    let home = if cx.b("relative") { let w = crate::ops::comp::world_matrix(cx.e, base); if w.determinant().abs() > 1e-12 { w.inverse() } else { Mat4::IDENTITY } } else { Mat4::IDENTITY }; let place = cx.m("place") == "world"; let mut o = Mesh::default(); let mut n = 0;
    for id in ids { let Some(k) = cx.e.g.get(id) else { continue }; let (comp, kids, up) = (k.is_comp(), k.children.clone(), k.parent); let (from, src) = if comp { let v: Vec<_> = kids.into_iter().filter(|k| *k != cx.id && cx.e.g.get(*k).is_some_and(|n| n.family() == Family::Mesh && n.display)).collect(); (id, if v.is_empty() { vec![id] } else { v }) } else { (up, vec![id]) }; let x = if place { home * crate::ops::comp::world_matrix(cx.e, from) } else { Mat4::IDENTITY }; for s in src { if let Out::Mesh(m) = cx.e.output(s, 0) { let mut m = (*m).clone(); apply(&mut m, x); cap(o.pts.len() + m.pts.len())?; o.append(&m); n += 1; } } }
    if n == 0 { return Err(format!("'{pat}' holds no mesh")); } let r = done(cx, o); note(cx, r, &format!("{n} meshes"))
}
#[derive(Default)] struct Past { h: VecDeque<Arc<Mesh>>, last: u64, reset: f32 }
fn o_cache(cx: &mut Cx) -> Res {
    let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let n = n_(cx, "frames", 1).min(3600); let mut st: Box<Past> = cx.take(); if st.reset != cx.f("reset") { st.h.clear(); st.reset = cx.f("reset"); } let f = cx.e.abs_frame + 1; if cx.b("record") && st.last != f { st.last = f; st.h.push_back(m.clone()); let mut sum: usize = st.h.iter().map(|m| m.pts.len()).sum(); while st.h.len() > n || (sum > CAP * 4 && st.h.len() > 1) { sum -= st.h.pop_front().map_or(0, |m| m.pts.len()); } } let k = st.h.len(); let back = cx.f("back").max(0.0) as usize; let o = if k == 0 { m } else { st.h[k - 1 - back.min(k - 1)].clone() }; cx.info(format!("{k} of {n} frames kept")); cx.put(st); Ok(Out::Mesh(o))
}

pub fn register(v: &mut Vec<OpDef>) {
    let d = |ty, g, h, f: CookFn| def(M, ty, g, h, f); let (g, m, c) = ("Generate", "Modify", "Combine");
    v.extend([
        d("isosurface", g, "The surface where a formula crosses a value: ready-made shapes, or your own of x, y, z and t.", o_iso).always().menu("shape", "Shape", "gyroid lattice sphere torus capsule heart pebble star expression").str("expr", "Expression (inside below 0)", "sqrt(x*x + y*y + z*z) - 0.7 + 0.1 * sin(8 * y + t)").vec("size", "Region", "xyz", &[2.0], 0.1, 10.0).int("res", "Resolution", 40, 4, 160).f("level", "Level", 0.0, -1.0, 1.0).f("shell", "Shell thickness (0 = solid)", 0.0, 0.0, 1.0).f("speed", "Speed", 0.0, 0.0, 4.0).tog("closed", "Close at the region's edge", true),
        d("polyreduce", m, "Removes detail while keeping the shape.", o_reduce).ins(1, 1).menu("by", "By", "share count").f("keep", "Share to keep", 0.3, 0.0, 1.0).int("count", "Triangles", 200, 0, 5000).tog("pin", "Hold borders", false).tog("flat", "Flat shading", false),
        d("refine", m, "Splits long edges until none is longer than the limit.", o_refine).ins(1, 1).f("length", "Longest edge", 0.2, 0.01, 2.0).int("passes", "Most passes", 6, 0, 12),
        d("dual", m, "Swaps faces and corners: triangles turn into honeycombs.", o_dual).ins(1, 1).tog("flat", "Flat shading", false),
        d("delaunay", m, "Connects loose points into a sheet of well-shaped triangles.", o_delaunay).ins(1, 1).menu("plane", "Seen along", "xy xz yz").f("longest", "Longest edge (0 = any)", 0.0, 0.0, 5.0),
        d("ray_project", c, "Drops the points of input 1 onto the surface of input 2.", o_ray).ins(2, 2).menu("mode", "Along", "nearest direction normal").vec("d", "Direction", "xyz", &[0.0, -1.0, 0.0], -1.0, 1.0).tog("both", "Look both ways", false).f("lift", "Lift off surface", 0.0, -1.0, 1.0).f("mix", "Amount", 1.0, 0.0, 1.0).tog("color", "Take color", false).tog("normals", "Take normals", true).tog("keep", "Keep points that miss", true),
        d("attribute_transfer", c, "Copies color and more from the nearest place on input 2.", o_transfer).ins(2, 2).f("reach", "Reach (0 = any)", 0.0, 0.0, 5.0).f("soft", "Soft edge", 0.5, 0.0, 1.0).tog("color", "Color", true).tog("uv", "Texture coordinates", false).tog("normal", "Normal", false).tog("size", "Point size", false),
        d("creep", c, "Lays input 1 flat onto the skin of input 2, following its texture coordinates.", o_creep).ins(2, 2).vec("start", "Start", "xy", &[0.25, 0.25], 0.0, 1.0).vec("end", "End", "xy", &[0.75, 0.75], 0.0, 1.0).f("depth", "Height scale", 1.0, -2.0, 2.0).tog("wrap", "Wrap around", true),
        d("lod", "Utility", "Picks an input by distance to a camera: the nearest view gets input 1.", o_lod).ins(1, 16).always().op("camera", "Camera").f("first", "First switch at", 5.0, 0.0, 50.0).f("factor", "Then every times", 2.0, 1.0, 4.0).vec("t", "Center", "xyz", &[0.0], -5.0, 5.0),
        d("object_merge", c, "Brings in meshes from elsewhere, placed as they stand in the scene. Patterns such as geo* work.", o_object).always().op("from", "From").menu("place", "Position", "world local").tog("relative", "Relative to this component", true),
        d("cache_mesh", "Simulate", "Remembers recent shapes and shows one from the past.", o_cache).ins(1, 1).always().int("frames", "Frames kept", 120, 1, 1000).int("back", "Frames back", 30, 0, 1000).tog("record", "Record", true).pulse("reset", "Clear"),
    ]);
}

#[cfg(test)] mod tests {
    use super::{testing::*, *};
    #[test] fn reduction_keeps_the_shape() {
        for (n, m, x) in [("sphere", sphere_uv(Vec3::ONE, 32, 24), 2), ("ico", ico(3), 2), ("torus", torus(1.0, 0.4, 32, 16), 0), ("box", box_(Vec3::ONE, [6; 3]), 2)] { let t = tris(&m).len() / 3; for k in [0.5, 0.2] { let goal = (t as f32 * k) as usize; let o = reduce(&m, goal, false).unwrap(); closed(&o, n); assert!(o.prims.len() <= goal && o.prims.len() + 3 > goal, "{n}: {} for {goal}", o.prims.len()); assert_eq!(euler(&o), x, "{n}"); near(volume(&o) / volume(&m), 1.0, 0.05, n); } }
        let b = reduce(&box_(Vec3::ONE, [6; 3]), 12, false).unwrap(); closed(&b, "box"); assert_eq!(b.prims.len(), 12); near(volume(&b), 1.0, 1e-3, "box to twelve"); let z = reduce(&ico(2), 0, false).unwrap(); closed(&z, "to nothing"); assert!(z.prims.len() >= 4);
        let mut g = Mesh::default(); sheet(&mut g, 10, 10, |u, v| (Vec3::new(u, v, 0.0), Vec3::Z)); let o = reduce(&g, 2, false).unwrap(); near(o.prims.iter().map(|p| o.face_normal(p).z * 0.5).sum(), 1.0, 1e-3, "sheet area"); assert!(o.prims.len() < 12, "{}", o.prims.len()); let o = reduce(&g, 40, true).unwrap(); assert_eq!(borders(&o)[0].len(), 40);
    }
    #[test] fn refinement() { let m = box_(Vec3::new(1.0, 2.0, 0.3), [1; 3]); let o = refine(&m, 0.25, 12).unwrap(); closed(&o, "refine"); assert_eq!(euler(&o), 2); near(volume(&o), 0.6, 1e-4, "refine"); for p in &o.prims { for i in 0..3 { assert!(o.pts[p.v[i] as usize].p.distance(o.pts[p.v[(i + 1) % 3] as usize].p) <= 0.2501); } } let mut l = Mesh::default(); let v = (0..3).map(|i| l.pt(Vec3::X * i as f32, Vec3::Z, Vec2::ZERO)).collect(); l.line(v); let o = refine(&l, 0.3, 12).unwrap(); assert_eq!(o.prims[0].v.len(), 9); for w in o.prims[0].v.windows(2) { near(o.pts[w[1] as usize].p.x - o.pts[w[0] as usize].p.x, 0.25, 1e-5, "even"); } }
    #[test] fn duals() { let m = platonic("cube", 1.0); let o = dual(&m); closed(&o, "octahedron"); assert_eq!((o.pts.len(), o.prims.len()), (6, 8)); let o = dual(&ico(2)); closed(&o, "honeycomb"); assert_eq!(euler(&o), 2); assert_eq!(o.prims.iter().filter(|p| p.v.len() == 5).count(), 12); assert!(o.prims.iter().all(|p| matches!(p.v.len(), 5 | 6))); assert_eq!(euler(&dual(&torus(1.0, 0.3, 12, 8))), 0); }
    #[test] fn delaunay_is_correct() {
        let p: Vec<Vec2> = (0..300).map(|i| Vec2::new(rnd(1.0, i, 0), rnd(1.0, i, 1)) * 3.0).collect(); let t = delaunay(&p); let e: HashSet<(u32, u32)> = t.iter().flat_map(|t| (0..3).map(|i| (t[i].min(t[(i + 1) % 3]), t[i].max(t[(i + 1) % 3])))).collect(); assert_eq!(p.len() as i64 - e.len() as i64 + t.len() as i64, 1);
        for v in &t { let [a, b, c] = v.map(|i| p[i as usize].as_dvec2()); assert!((b - a).perp_dot(c - a) > 0.0); for (i, q) in p.iter().enumerate() { if v.contains(&(i as u32)) { continue; } let [x, y, z] = [a, b, c].map(|k| k - q.as_dvec2()); let det = x.length_squared() * y.perp_dot(z) + y.length_squared() * z.perp_dot(x) + z.length_squared() * x.perp_dot(y); assert!(det < 1e-5, "a point lies within a circle"); } }
        let g: Vec<Vec2> = (0..100).map(|i| Vec2::new((i % 10) as f32, (i / 10) as f32)).collect(); let t = delaunay(&g); assert_eq!(t.len(), 162); near(t.iter().map(|t| { let p = |i: usize| g[t[i] as usize]; (p(1) - p(0)).perp_dot(p(2) - p(0)) * 0.5 }).sum(), 81.0, 1e-3, "grid area"); assert!(delaunay(&[Vec2::ZERO; 5]).is_empty()); assert!(delaunay(&[Vec2::ZERO, Vec2::X, Vec2::X * 2.0]).is_empty());
    }
    #[test] fn isosurfaces() {
        let d = [31; 3]; let pos = |x: usize, y: usize, z: usize| Vec3::new(x as f32, y as f32, z as f32) / 15.0 - 1.0; let f: Vec<f32> = (0..31 * 31 * 31).map(|i| field("sphere", pos(i % 31, i / 31 % 31, i / 961), 0.0)).collect(); let m = surface_of(&f, d, &pos).unwrap(); closed(&m, "sphere"); assert_eq!(euler(&m), 2); near(volume(&m), 4.0 / 3.0 * PI * 0.512, 0.02, "sphere volume"); for p in &m.pts { near(p.p.length(), 0.8, 0.005, "radius"); }
        let mut e = engine(); run(&mut e, "for s in ['gyroid','lattice','torus','capsule','heart','pebble','star','expression']:\n    p = add('isosurface', s)\n    p.shape = s\nadd('isosurface', 'shell').shape = 'sphere'\nop('shell').par.shell = 0.1"); for s in ["gyroid", "lattice", "torus", "capsule", "heart", "pebble", "star", "expression", "shell"] { let m = get(&mut e, s); closed(&m, s); let bad = m.prims.iter().filter(|p| { let n = m.face_normal(p); p.v.iter().any(|i| n.dot(m.pts[*i as usize].n) < -1e-6) }).count(); assert!(bad * 50 < m.prims.len(), "{s}: {bad} of {} faces against their normals", m.prims.len()); assert!(m.prims.len() > 100, "{s}"); } assert_eq!(euler(&get(&mut e, "torus")), 0); assert_eq!(euler(&get(&mut e, "shell")), 4);
    }
    #[test] fn projecting() {
        let mut e = engine(); run(&mut e, "s = add('sphere', 's')\ng = add('grid', 'g')\ng.plane = 'xz'\ng.ty = 2\nr = add('ray_project', 'r', 'g', 's')\nr.mode = 'direction'\nr.lift = 0.1\nk = add('ray_project', 'k', 'g', 's')\nk.mode = 'direction'\nk.keep = 0\nn = add('ray_project', 'n', 'g', 's')\nc = add('color_mesh', 'c', 's')\nc.mode = 'gradient-y'\nt = add('attribute_transfer', 't', 'g', 'c')\nt.size = 1\ng2 = add('grid', 'g2')\nw = add('creep', 'w', 'g2', 's')");
        let r = get(&mut e, "r"); for p in &r.pts { if p.p.y > -1.0 && p.p.y < 1.99 { near(p.p.length(), 1.1, 0.03, "lifted"); } else { near(p.p.y, 2.0, 1e-5, "missed"); assert!(p.p.x.hypot(p.p.z) > 0.95); } } let k = get(&mut e, "k"); assert!(k.prims.len() < 100 && k.prims.len() > 40 && k.pts.iter().all(|p| p.p.length() < 1.01)); for p in &get(&mut e, "n").pts { near(p.p.length(), 1.0, 0.03, "nearest"); }
        assert!(get(&mut e, "t").pts.iter().all(|p| p.c.z > 0.6), "top of the sphere has the second color"); let w = get(&mut e, "w"); for p in &w.pts { near(p.p.length(), 1.0, 0.03, "creep"); } let (a, b) = w.bounds(); near(a.x, -1.0, 0.03, "from the left"); near(b.x, 1.0, 0.03, "to the right"); assert!(b.z < 0.01, "around the back"); near(b.y, 0.707, 0.03, "height"); near(a.y, -0.707, 0.03, "height");
    }
    #[test] fn objects_levels_and_history() {
        let mut e = engine(); run(&mut e, "g = root.create('geometry','geo1')\ng.par.tx = 3\ng.create('box','box1')\nh = root.create('geometry','geo2')\nh.par.sx = 2\nh.create('box','box1')\nm = add('object_merge','m')\nm['from'] = 'geo*'\nm2 = add('object_merge','m2')\nm2['from'] = 'geo1/box1'\nc = root.create('camera','cam')\nb = add('box','b')\ns = add('sphere','s')\nl = add('lod','l','b','s')\nl.camera = 'cam'\nx = add('transform_mesh','x','b')\nx.tx.expr = 'absTime.frame'\nd = add('cache_mesh','d','x')\nd.back = 3");
        let m = get(&mut e, "m"); let (a, b) = m.bounds(); assert_eq!(m.prims.len(), 12); near(a.x, -1.0, 1e-5, "scaled box"); near(b.x, 3.5, 1e-5, "moved box"); near(get(&mut e, "m2").bounds().0.x, 2.5, 1e-5, "by path"); assert_eq!(get(&mut e, "l").prims.len(), 512); run(&mut e, "op('cam').par.tz = 2"); assert_eq!(get(&mut e, "l").prims.len(), 6);
        for _ in 0..6 { e.step(1.0 / 60.0); get(&mut e, "d"); e.finish(); } let (x, d) = (get(&mut e, "x"), get(&mut e, "d")); near(x.bounds().0.x - d.bounds().0.x, 3.0, 1e-4, "three frames late");
    }
}
