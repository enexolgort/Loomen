//! Mesh operators, second batch. This file holds what they share: a triangle tree, point welding, chaining and border walking.
use super::*;
use glam::DVec3;
mod solid;
mod surface;
mod deform;
mod lines;
mod shapes;

mod growth;
pub fn register(v: &mut Vec<OpDef>) { growth::register(v); shapes::register(v); deform::register(v); surface::register(v); solid::register(v); lines::register(v); }
/// Operators whose defaults rightly refuse a sphere joined with a line, for the test that cooks everything.
#[cfg(test)] pub(super) const PICKY: &[&str] = &["boolean", "bridge", "cap_holes", "lattice", "ray_project", "creep", "object_merge", "bone_deform", "delaunay"];

/// Add a remark below the usual point count.
fn note(cx: &mut Cx, r: Res, s: &str) -> Res { let id = cx.id; if r.is_ok() && !s.is_empty() { let i = &mut cx.e.rt.entry(id).or_default().info; i.push('\n'); i.push_str(s); } r }
/// Result of a time-dependent operator that is standing still, so that it need not be rebuilt each frame.
#[derive(Default)] struct Still { k: Vec<Value>, o: Out }
fn still(cx: &mut Cx) -> Option<Res> { let s: Box<Still> = cx.take(); let r = (s.k == cx.vals && !s.k.is_empty()).then(|| Ok(s.o.clone())); cx.put(s); r }
fn keep_still(cx: &mut Cx, r: &Res) { if let Ok(o) = r { let k = cx.vals.clone(); cx.put(Box::new(Still { k, o: o.clone() })); } }
fn d3(p: Vec3) -> DVec3 { p.as_dvec3() }
fn smoothstep(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn axis_of(s: &str) -> Vec3 { match s { "x" => Vec3::X, "z" => Vec3::Z, _ => Vec3::Y } }
fn centre(m: &Mesh, p: &Prim) -> Vec3 { p.v.iter().map(|i| m.pts[*i as usize].p).sum::<Vec3>() / p.v.len().max(1) as f32 }
/// Weighted mix of three points.
fn mix3(a: &Point, b: &Point, c: &Point, w: [f32; 3]) -> Point {
    Point { p: a.p * w[0] + b.p * w[1] + c.p * w[2], n: (a.n * w[0] + b.n * w[1] + c.n * w[2]).normalize_or(a.n), uv: a.uv * w[0] + b.uv * w[1] + c.uv * w[2], c: a.c * w[0] + b.c * w[1] + c.c * w[2], size: a.size * w[0] + b.size * w[1] + c.size * w[2] }
}

// ---------- triangle tree ----------
struct Branch { lo: DVec3, hi: DVec3, /// Leaf: first item and count. Inner: right child and 0; the left child follows directly.
    a: u32, n: u32 }
struct Tree { t: Vec<[DVec3; 3]>, ix: Vec<u32>, b: Vec<Branch> }
impl Tree {
    fn new(t: Vec<[DVec3; 3]>) -> Tree {
        let mut s = Tree { ix: (0..t.len() as u32).collect(), b: vec![], t }; if s.t.is_empty() { return s; }
        let mid: Vec<DVec3> = s.t.iter().map(|t| (t[0] + t[1] + t[2]) / 3.0).collect(); let n = s.ix.len(); s.split(0, n, &mid); s
    }
    fn split(&mut self, a: usize, b: usize, mid: &[DVec3]) {
        let (mut lo, mut hi, mut cl, mut ch) = (DVec3::MAX, DVec3::MIN, DVec3::MAX, DVec3::MIN);
        for i in &self.ix[a..b] { for p in self.t[*i as usize] { lo = lo.min(p); hi = hi.max(p); } let c = mid[*i as usize]; cl = cl.min(c); ch = ch.max(c); }
        let k = self.b.len(); self.b.push(Branch { lo, hi, a: a as u32, n: (b - a) as u32 }); if b - a <= 4 { return; }
        let e = ch - cl; let ax = if e.x >= e.y && e.x >= e.z { 0 } else if e.y >= e.z { 1 } else { 2 }; let m = (a + b) / 2;
        self.ix[a..b].select_nth_unstable_by(m - a, |x, y| mid[*x as usize][ax].total_cmp(&mid[*y as usize][ax]));
        self.split(a, m, mid); self.b[k].a = self.b.len() as u32; self.b[k].n = 0; self.split(m, b, mid);
    }
    /// Triangles whose boxes touch the given box.
    fn touching(&self, lo: DVec3, hi: DVec3, out: &mut Vec<u32>) {
        let mut st = if self.b.is_empty() { vec![] } else { vec![0usize] };
        while let Some(k) = st.pop() { let b = &self.b[k]; if b.lo.cmpgt(hi).any() || b.hi.cmplt(lo).any() { continue; } if b.n > 0 { for i in &self.ix[b.a as usize..(b.a + b.n) as usize] { let t = &self.t[*i as usize]; if !(t[0].min(t[1]).min(t[2]).cmpgt(hi).any() || t[0].max(t[1]).max(t[2]).cmplt(lo).any()) { out.push(*i); } } } else { st.push(b.a as usize); st.push(k + 1); } }
    }
    /// Every crossing of the line from `o` along `d`, as distance, triangle, u and v.
    fn hits(&self, o: DVec3, d: DVec3, mut f: impl FnMut(f64, u32, f64, f64)) {
        let inv = d.recip(); let mut st = if self.b.is_empty() { vec![] } else { vec![0usize] };
        while let Some(k) = st.pop() {
            let b = &self.b[k]; let pad = (b.hi - b.lo).max_element() * 1e-9; let (x, y) = ((b.lo - pad - o) * inv, (b.hi + pad - o) * inv); let (n, r) = (x.min(y).max_element(), x.max(y).min_element()); if r < n.max(0.0) { continue; }
            if b.n == 0 { st.push(b.a as usize); st.push(k + 1); continue; }
            for i in &self.ix[b.a as usize..(b.a + b.n) as usize] { let [p, q, r] = self.t[*i as usize]; let (e, g) = (q - p, r - p); let h = d.cross(g); let det = e.dot(h); if det == 0.0 { continue; } let s = o - p; let u = s.dot(h) / det; let w = s.cross(e); let v = d.dot(w) / det; let t = g.dot(w) / det; if t > 0.0 && u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 { f(t, *i, u, v); } }
        }
    }
    fn first(&self, o: DVec3, d: DVec3) -> Option<(f64, u32, [f32; 3])> { let mut r: Option<(f64, u32, [f32; 3])> = None; self.hits(o, d, |t, i, u, v| if r.is_none_or(|r| t < r.0) { r = Some((t, i, [(1.0 - u - v) as f32, u as f32, v as f32])); }); r }
    /// Is `p` within the closed surface? Counts signed crossings; unlucky directions through an edge are retried.
    fn inside(&self, p: DVec3) -> bool {
        let mut w = 0i32;
        for k in 0..12 {
            let d = DVec3::new(0.5377 + k as f64 * 0.311, 0.8339 - k as f64 * 0.173, -0.2259 + k as f64 * 0.417).normalize(); w = 0; let mut bad = false;
            self.hits(p, d, |_, i, u, v| { let [a, b, c] = self.t[i as usize]; let n = (b - a).cross(c - a); let s = d.dot(n); if u < 1e-7 || v < 1e-7 || u + v > 1.0 - 1e-7 || s.abs() < 1e-7 * n.length() { bad = true; } w += if s > 0.0 { 1 } else { -1 }; });
            if !bad { break; }
        }
        w > 0
    }
    /// Closest place on any triangle within `r`: distance, triangle, weights.
    fn nearest(&self, p: DVec3, r: f64) -> Option<(f64, u32, [f32; 3])> {
        let mut best = r * r; let mut out = None; let away = |b: &Branch| (b.lo - p).max(p - b.hi).max(DVec3::ZERO).length_squared(); let mut st = if self.b.is_empty() { vec![] } else { vec![(away(&self.b[0]), 0usize)] };
        while let Some((d, k)) = st.pop() {
            if d > best { continue; } let b = &self.b[k];
            if b.n == 0 { let (l, r) = (k + 1, b.a as usize); let (x, y) = ((away(&self.b[l]), l), (away(&self.b[r]), r)); if x.0 < y.0 { st.extend([y, x]); } else { st.extend([x, y]); } continue; }
            for i in &self.ix[b.a as usize..(b.a + b.n) as usize] { let t = &self.t[*i as usize]; let w = closest(t, p); let q = (t[0] * w[0] + t[1] * w[1] + t[2] * w[2]).distance_squared(p); if q <= best { best = q; out = Some((q.sqrt(), *i, w.map(|x| x as f32))); } }
        }
        out
    }
}
/// Weights of the place on a triangle closest to `p`: inside, else on the nearest edge.
fn closest(t: &[DVec3; 3], p: DVec3) -> [f64; 3] {
    let (e, g, q) = (t[1] - t[0], t[2] - t[0], p - t[0]); let (a, b, c, d, f) = (e.dot(e), e.dot(g), g.dot(g), q.dot(e), q.dot(g)); let det = a * c - b * b;
    if det > a * c * 1e-14 { let (u, v) = ((c * d - b * f) / det, (a * f - b * d) / det); if u >= 0.0 && v >= 0.0 && u + v <= 1.0 { return [1.0 - u - v, u, v]; } }
    let mut r = ([1.0, 0.0, 0.0], f64::MAX); for i in 0..3 { let j = (i + 1) % 3; let s = t[j] - t[i]; let l = s.length_squared(); let k = if l > 0.0 { ((p - t[i]).dot(s) / l).clamp(0.0, 1.0) } else { 0.0 }; let q = (t[i] + s * k).distance_squared(p); if q < r.1 { let mut w = [0.0; 3]; w[i] = 1.0 - k; w[j] += k; r = (w, q); } } r.0
}
/// A mesh ready for closest-place and ray queries. Without polygons, its points are used instead.
struct Target { m: Arc<Mesh>, ix: Vec<u32>, tree: Tree, solid: bool }
impl Target {
    fn new(m: Arc<Mesh>) -> Target { let mut ix = tris(&m); let solid = !ix.is_empty(); if !solid { ix = (0..m.pts.len() as u32).flat_map(|i| [i; 3]).collect(); } let t = ix.chunks_exact(3).map(|t| [0, 1, 2].map(|k| d3(m.pts[t[k] as usize].p))).collect(); Target { ix, tree: Tree::new(t), solid, m } }
    fn at(&self, i: u32, w: [f32; 3]) -> Point { let k = i as usize * 3; let p = |j: usize| &self.m.pts[self.ix[k + j] as usize]; mix3(p(0), p(1), p(2), w) }
    /// Facing direction of a triangle.
    fn normal(&self, i: u32) -> Vec3 { let [a, b, c] = self.tree.t[i as usize]; (b - a).cross(c - a).normalize_or_zero().as_vec3() }
}

// ---------- welding and walking ----------
/// Gives places within `tol` of each other the same number.
struct Welder { tol: f64, h: HashMap<[i64; 3], Vec<u32>>, p: Vec<DVec3> }
impl Welder {
    fn new(tol: f64) -> Self { Welder { tol, h: HashMap::new(), p: vec![] } }
    fn get(&mut self, p: DVec3) -> u32 {
        let c = p / (self.tol * 2.0); let k = |o: DVec3| (c + o * 0.5).floor().to_array().map(|x| x as i64); let mut seen = vec![];
        for x in [-1.0, 1.0] { for y in [-1.0, 1.0] { for z in [-1.0, 1.0] { let q = k(DVec3::new(x, y, z)); if seen.contains(&q) { continue; } seen.push(q); if let Some(v) = self.h.get(&q) { for i in v { if self.p[*i as usize].distance(p) <= self.tol { return *i; } } } } } }
        let i = self.p.len() as u32; self.p.push(p); self.h.entry(k(DVec3::ZERO)).or_default().push(i); i
    }
}
/// Directed edges without an equal number of opposite partners.
fn loose(polys: impl Iterator<Item = Vec<u32>>) -> Vec<(u32, u32)> {
    let mut e: HashMap<(u32, u32), i32> = HashMap::new(); for p in polys { for i in 0..p.len() { let (a, b) = (p[i], p[(i + 1) % p.len()]); if a < b { *e.entry((a, b)).or_default() += 1; } else if b < a { *e.entry((b, a)).or_default() -= 1; } } }
    let mut v: Vec<(u32, u32)> = e.into_iter().flat_map(|((a, b), n)| std::iter::repeat_n(if n > 0 { (a, b) } else { (b, a) }, n.unsigned_abs() as usize)).collect(); v.sort_unstable(); v
}
/// Follow directed segments end to end. Returns runs, and whether each comes back to its start.
fn follow(segs: &[(u32, u32)]) -> Vec<(Vec<u32>, bool)> {
    let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new(); let mut into: HashMap<u32, i32> = HashMap::new(); for (a, b) in segs { next.entry(*a).or_default().push(*b); *into.entry(*b).or_default() += 1; }
    let mut starts: Vec<u32> = next.iter().flat_map(|(a, v)| std::iter::repeat_n(*a, (v.len() as i32 - into.get(a).copied().unwrap_or(0)).max(0) as usize)).collect(); starts.extend(next.keys().copied().collect::<Vec<_>>()); let mut out = vec![];
    for s in starts { while next.get(&s).is_some_and(|v| !v.is_empty()) { let mut run = vec![s]; let mut c = s; let mut ring = false; while let Some(n) = next.get_mut(&c).and_then(|v| v.pop()) { if n == s { ring = true; break; } run.push(n); c = n; } out.push((run, ring)); } } out
}
/// The same for segments without direction.
fn chain(segs: &[(u32, u32)]) -> Vec<(Vec<u32>, bool)> {
    let mut nb: BTreeMap<u32, Vec<u32>> = BTreeMap::new(); let mut seen = HashSet::new(); for (a, b) in segs { if a != b && seen.insert((*a.min(b), *a.max(b))) { nb.entry(*a).or_default().push(*b); nb.entry(*b).or_default().push(*a); } }
    let mut starts: Vec<u32> = nb.iter().filter(|(_, v)| v.len() != 2).map(|(k, _)| *k).collect(); starts.extend(nb.keys().copied().collect::<Vec<_>>()); let stop: HashSet<u32> = nb.iter().filter(|(_, v)| v.len() > 2).map(|(k, _)| *k).collect(); let mut out = vec![];
    for s in starts { loop { let mut run = vec![s]; let mut c = s; let mut ring = false; while let Some(n) = nb.get_mut(&c).and_then(|v| v.pop()) { nb.get_mut(&n).unwrap().retain(|x| *x != c); if n == s { ring = true; break; } run.push(n); c = n; if stop.contains(&n) { break; } } if run.len() < 2 { break; } out.push((run, ring)); } } out
}
/// Open borders as closed loops of point numbers, running the way the existing faces do.
fn borders(m: &Mesh) -> Vec<Vec<u32>> { let w = weld(m); let e = loose(m.prims.iter().filter(|p| p.closed).map(|p| p.v.iter().map(|i| w[*i as usize]).collect())); follow(&e).into_iter().filter(|(r, c)| *c && r.len() > 2).map(|r| r.0).collect() }

#[cfg(test)] mod testing {
    use super::*;
    use crate::{engine::Engine, gpu::Gpu, graph::ROOT};
    pub fn check(m: &Mesh, n: &str) { for p in &m.prims { assert!(p.v.iter().all(|i| (*i as usize) < m.pts.len()), "{n}: index"); } for p in &m.pts { assert!(p.p.is_finite() && p.n.is_finite() && p.uv.is_finite() && p.c.is_finite(), "{n}: not finite"); } }
    /// Watertight, consistently wound, and facing outward.
    pub fn closed(m: &Mesh, n: &str) { check(m, n); let w = weld(m); let l = loose(m.prims.iter().filter(|p| p.closed).map(|p| p.v.iter().map(|i| w[*i as usize]).collect())); assert!(l.is_empty(), "{n}: {} open edges of {} faces", l.len(), m.prims.len()); assert!(volume(m) > 0.0, "{n}: inside out"); }
    pub fn normals_agree(m: &Mesh, n: &str) { for p in m.prims.iter().filter(|p| p.closed) { let f = m.face_normal(p); if f.length() < 1e-7 { continue; } for i in &p.v { assert!(f.normalize().dot(m.pts[*i as usize].n) > -1e-3, "{n}: a normal points inward"); } } }
    pub fn euler(m: &Mesh) -> i64 { let w = weld(m); let v: HashSet<u32> = m.prims.iter().flat_map(|p| p.v.iter().map(|i| w[*i as usize])).collect(); v.len() as i64 - edges(m, &w).len() as i64 + m.prims.len() as i64 }
    pub fn near(a: f32, b: f32, e: f32, n: &str) { assert!((a - b).abs() <= e, "{n}: {a}, expected {b}"); }
    pub fn moved(mut m: Mesh, p: Vec3, r: Vec3) -> Mesh { apply(&mut m, matrix(p, r, Vec3::ONE)); m }
    pub fn engine() -> Engine { Engine::new(Gpu::headless().expect("gpu")) }
    /// Run a script and return the mesh of the operator called `name`.
    pub fn get(e: &mut Engine, name: &str) -> Arc<Mesh> { let i = e.g.resolve(ROOT, name).unwrap(); let o = e.cook(i); assert!(e.error(i).is_none(), "{name}: {:?}", e.error(i)); let Out::Mesh(m) = o else { panic!("{name}: no mesh") }; check(&m, name); m }
    pub fn run(e: &mut Engine, s: &str) { e.run(ROOT, &format!("def add(t, n, a='', b='', c=''):\n    o = root.create(t, n)\n    i = 0\n    for k in [a, b, c]:\n        if k: o.connect(op(k), i)\n        i += 1\n    return o.par\n{s}")).unwrap(); e.step(1.0 / 60.0); }
    #[test] fn tree_queries_match_brute_force() {
        let m = sphere_uv(Vec3::new(1.0, 1.5, 0.7), 24, 16); let t = Target::new(Arc::new(m)); let mut inside = 0;
        for i in 0..200 { let p = Vec3::new(rnd(1.0, i, 0), rnd(1.0, i, 1), rnd(1.0, i, 2)) * 4.0 - 2.0; let (d, _, _) = t.tree.nearest(d3(p), f64::MAX).unwrap(); let b = t.tree.t.iter().map(|t| { let w = closest(t, d3(p)); (t[0] * w[0] + t[1] * w[1] + t[2] * w[2]).distance(d3(p)) }).fold(f64::MAX, f64::min); assert!((d - b).abs() < 1e-9);
            let r = (p / Vec3::new(1.0, 1.5, 0.7)).length(); if !(0.95..=1.0).contains(&r) { assert_eq!(t.tree.inside(d3(p)), r < 1.0, "{p}"); inside += (r < 1.0) as i32; } }
        assert!(inside > 5); let h = t.tree.first(DVec3::new(0.01, 0.02, 5.0), DVec3::NEG_Z).unwrap(); assert!((h.0 - 4.3).abs() < 0.02);
    }
    /// Every pairing of good and awkward inputs, and every menu choice, must give a mesh or an error, quickly.
    #[test] fn awkward_inputs() {
        let mut e = engine(); let mk = |e: &mut Engine, t: &str| e.g.create(ROOT, t, None, [0.0; 2]).unwrap(); let bad = mk(&mut e, "script_mesh"); e.g.get_mut(bad).unwrap().text = "def mesh(p): return [(0,0,0),(0,0,0),(1e30,0,0),(float('nan'),1,2),(1,0,0)], [[0,1,2],[0,0,0],[0,1,2,3],[0,4,3]], [[0,1],[3]]".into(); let src = [mk(&mut e, "sphere"), mk(&mut e, "torus"), mk(&mut e, "line"), mk(&mut e, "circle_mesh"), mk(&mut e, "merge_mesh"), bad, mk(&mut e, "cage")];
        let mut defs = vec![]; register(&mut defs); for d in defs.iter().filter(|d| d.max_in > 1 && d.in_family.is_none()) { let i = mk(&mut e, d.ty); let menus: Vec<(String, Vec<String>)> = d.params.iter().filter_map(|p| if let Kind::Menu(m) = &p.kind { Some((p.name.clone(), m.clone())) } else { None }).collect(); let most = menus.first().map_or(1, |m| m.1.len());
            for k in 0..most { if let Some((n, m)) = menus.first() { e.g.get_mut(i).unwrap().set(n, Value::Str(m[k].clone())); } for (x, a) in src.iter().enumerate() { for (y, b) in src.iter().enumerate() { let _ = e.g.connect(*a, 0, i, 0); let _ = e.g.connect(*b, 0, i, 1); if d.max_in > 2 { let _ = e.g.connect(src[(x + y) % src.len()], 0, i, 2); } e.tick += 1; let t = std::time::Instant::now(); if let Out::Mesh(m) = e.cook(i) { check(&m, d.ty); } assert!(t.elapsed().as_secs_f32() < 5.5, "{} {k} {x} {y}: {:?}", d.ty, t.elapsed()); } } } }
    }
    #[test] fn chains() { let r = chain(&[(1, 2), (3, 2), (3, 1), (7, 8), (8, 9)]); assert_eq!(r.len(), 2); assert!(r.iter().any(|r| r.1 && r.0.len() == 3) && r.iter().any(|r| !r.1 && r.0.len() == 3)); let t = tube(1.0, 1.0, 1.0, 8, 1, false); let b = borders(&t); assert_eq!(b.iter().map(|b| b.len()).collect::<Vec<_>>(), [8, 8]); assert!(borders(&box_(Vec3::ONE, [2; 3])).is_empty()); }
}
