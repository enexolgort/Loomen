//! Mesh operators: generators, modifiers, simulations and conversions, all on the CPU.
use super::*;
use crate::data::*;
use crate::noise::fbm;
use crate::py::{self, V, hash01};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::f32::consts::{PI, TAU};
/// Second batch of mesh operators, registered through `mesh_more`.
#[path = "mesh_extra/mod.rs"] pub(super) mod extra;

const M: Family = Family::Mesh;
type R<T> = Result<T, String>;
/// Ceiling on generated points and on polygons, so that a stray slider cannot exhaust memory.
const CAP: usize = 2_000_000;

fn cap(n: usize) -> R<()> { if n > CAP { Err(format!("this would create {n} elements; the limit is {CAP}")) } else { Ok(()) } }
/// Overflow-safe product for cap checks.
fn mul(v: &[usize]) -> usize { v.iter().fold(1usize, |a, b| a.saturating_mul(*b)) }
fn rnd(seed: f32, i: usize, k: usize) -> f32 { hash01(seed as f64 * 131.7 + i as f64 * 7.013 + k as f64 * 0.377 + 0.5) as f32 }
fn n_(cx: &Cx, n: &str, lo: i32) -> usize { cx.i(n).max(lo) as usize }
fn key(p: Vec3) -> (i64, i64, i64) { ((p.x as f64 * 2e4).round() as i64, (p.y as f64 * 2e4).round() as i64, (p.z as f64 * 2e4).round() as i64) }
/// For every point, the first point sharing its position.
fn weld(m: &Mesh) -> Vec<u32> { let mut h = HashMap::new(); m.pts.iter().enumerate().map(|(i, p)| *h.entry(key(p.p)).or_insert(i as u32)).collect() }
fn flip(m: &mut Mesh) { for p in m.prims.iter_mut().filter(|p| p.closed) { p.v.reverse(); } for p in m.pts.iter_mut() { p.n = -p.n; } }
/// Signed volume measured from the centroid: positive when polygons face outward.
fn volume(m: &Mesh) -> f32 {
    let c = m.pts.iter().map(|p| p.p).sum::<Vec3>() / m.pts.len().max(1) as f32;
    m.prims.iter().filter(|p| p.closed).map(|p| (2..p.v.len()).map(|i| { let q = |k: usize| m.pts[p.v[k] as usize].p - c; q(0).dot(q(i - 1).cross(q(i))) }).sum::<f32>()).sum::<f32>() / 6.0
}
fn input(cx: &Cx, i: usize) -> R<Mesh> { cx.mesh(i).map(|m| (**m).clone()).ok_or_else(|| "connect a mesh".into()) }
/// Final checks shared by all operators: size, indices, and finite numbers.
fn done(cx: &mut Cx, mut m: Mesh) -> Res {
    cap(m.pts.len())?; cap(m.prims.len())?;
    let n = m.pts.len() as u32;
    m.prims.retain(|p| !p.v.is_empty() && p.v.iter().all(|i| *i < n));
    let mut bad = 0;
    for p in m.pts.iter_mut() {
        if !p.p.is_finite() || p.p.abs().max_element() > 1e9 { p.p = Vec3::ZERO; bad += 1; }
        if !p.n.is_finite() { p.n = Vec3::Z; } if !p.uv.is_finite() { p.uv = Vec2::ZERO; } if !p.c.is_finite() { p.c = Vec4::ONE; } if !p.size.is_finite() { p.size = 1.0; }
    }
    if !m.vel.is_empty() { m.vel.resize(m.pts.len(), Vec3::ZERO); }
    cx.info(format!("{} points, {} primitives{}", m.pts.len(), m.prims.len(), if bad > 0 { format!("\n{bad} points were not finite and moved to 0") } else { String::new() }));
    Ok(Out::Mesh(Arc::new(m)))
}

// ---------- surface building ----------
/// Quad sheet over (0..1, 0..1). The front faces along dP/du x dP/dv. Collapsed edges become triangles.
fn sheet(m: &mut Mesh, nu: usize, nv: usize, f: impl Fn(f32, f32) -> (Vec3, Vec3)) {
    let k = m.pts.len() as u32; let w = nu as u32 + 1;
    for j in 0..=nv { for i in 0..=nu { let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32); let (p, n) = f(u, v); m.pt(p, n, Vec2::new(u, v)); } }
    for j in 0..nv as u32 { for i in 0..nu as u32 { let a = k + j * w + i; face(m, &[a, a + 1, a + w + 1, a + w]); } }
}
/// Add a polygon, skipping consecutive corners in the same place.
fn face(m: &mut Mesh, v: &[u32]) {
    let mut o: Vec<u32> = Vec::with_capacity(v.len());
    for i in v { if o.last().is_none_or(|l| key(m.pts[*l as usize].p) != key(m.pts[*i as usize].p)) { o.push(*i); } }
    while o.len() > 1 && key(m.pts[o[0] as usize].p) == key(m.pts[*o.last().unwrap() as usize].p) { o.pop(); }
    if o.len() > 2 { m.poly(&o); }
}
/// A flat polygon from ring positions; `n` is its facing direction.
fn cap_face(m: &mut Mesh, ring: &[Vec3], n: Vec3, uv: impl Fn(usize) -> Vec2) {
    let v: Vec<u32> = ring.iter().enumerate().map(|(i, p)| m.pt(*p, n, uv(i))).collect();
    let good = { let p = Prim { v: v.clone(), closed: true }; m.face_normal(&p).dot(n) >= 0.0 };
    if good { face(m, &v); } else { face(m, &v.into_iter().rev().collect::<Vec<_>>()); }
}
fn disc_uv(i: usize, n: usize) -> Vec2 { let a = i as f32 / n as f32 * TAU; Vec2::new(0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()) }
fn box_(s: Vec3, d: [usize; 3]) -> Mesh {
    let mut m = Mesh::default();
    for (n, r, u) in [(Vec3::X, Vec3::NEG_Z, Vec3::Y), (Vec3::NEG_X, Vec3::Z, Vec3::Y), (Vec3::Y, Vec3::X, Vec3::NEG_Z), (Vec3::NEG_Y, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::X, Vec3::Y), (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y)] {
        let dv = |a: Vec3| d[if a.x != 0.0 { 0 } else if a.y != 0.0 { 1 } else { 2 }];
        sheet(&mut m, dv(r), dv(u), |x, y| ((n * 0.5 + r * (x - 0.5) + u * (y - 0.5)) * s, n));
    }
    m
}
fn round(a: f32, t: f32) -> Vec3 { Vec3::new(a.sin() * t.cos(), t.sin(), a.cos() * t.cos()) }
fn sphere_uv(r: Vec3, cols: usize, rows: usize) -> Mesh { let mut m = Mesh::default(); sheet(&mut m, cols, rows, |u, v| { let n = round(u * TAU, (v - 0.5) * PI); (n * r, (n / r.max(Vec3::splat(1e-6))).normalize_or(n)) }); m }
fn sph_uv(n: Vec3) -> Vec2 { Vec2::new((n.x.atan2(n.z) / TAU).rem_euclid(1.0), n.y.clamp(-1.0, 1.0).asin() / PI + 0.5) }
/// Faces of a convex solid centred on the origin, given only its corners.
fn hull(v: &[Vec3]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![]; let mut seen = HashSet::new();
    for a in 0..v.len() { for b in a + 1..v.len() { for c in b + 1..v.len() {
        let mut n = (v[b] - v[a]).cross(v[c] - v[a]).normalize_or_zero(); if n == Vec3::ZERO { continue; }
        if n.dot(v[a]) < 0.0 { n = -n; }
        let d = n.dot(v[a]);
        if v.iter().any(|p| n.dot(*p) > d + 1e-4) { continue; }
        let mut f: Vec<u32> = (0..v.len() as u32).filter(|i| n.dot(v[*i as usize]) > d - 1e-4).collect();
        if !seen.insert(f.clone()) { continue; }
        let ctr = f.iter().map(|i| v[*i as usize]).sum::<Vec3>() / f.len() as f32; let x = (v[f[0] as usize] - ctr).normalize(); let y = n.cross(x);
        f.sort_by(|p, q| { let g = |i: u32| { let e = v[i as usize] - ctr; e.dot(y).atan2(e.dot(x)) }; g(*p).total_cmp(&g(*q)) });
        out.push(f);
    } } }
    out
}
fn solid(kind: &str) -> Vec<Vec3> {
    let g = (1.0 + 5f32.sqrt()) / 2.0; let mut v = vec![];
    match kind {
        "tetrahedron" => v = vec![Vec3::new(1., 1., 1.), Vec3::new(-1., -1., 1.), Vec3::new(-1., 1., -1.), Vec3::new(1., -1., -1.)],
        "octahedron" => for a in [Vec3::X, Vec3::Y, Vec3::Z] { v.extend([a, -a]); },
        "cube" => for i in 0..8 { v.push(Vec3::new((i & 1) as f32 * 2.0 - 1.0, (i >> 1 & 1) as f32 * 2.0 - 1.0, (i >> 2) as f32 * 2.0 - 1.0)); },
        "dodecahedron" => { v = solid("cube"); for s in [-1.0, 1.0] { for t in [-1.0, 1.0] { let (a, b) = (s / g, t * g); v.extend([Vec3::new(0., a, b), Vec3::new(a, b, 0.), Vec3::new(b, 0., a)]); } } return v.into_iter().map(|p| p.normalize()).collect(); }
        _ => for s in [-1.0, 1.0] { for t in [-1.0, 1.0] { let (a, b) = (s, t * g); v.extend([Vec3::new(0., a, b), Vec3::new(a, b, 0.), Vec3::new(b, 0., a)]); } },
    }
    v.into_iter().map(|p| p.normalize()).collect()
}
fn ico(level: usize) -> Mesh {
    let mut v = solid("icosahedron"); let mut f: Vec<[u32; 3]> = hull(&v).iter().map(|t| [t[0], t[1], t[2]]).collect();
    for _ in 0..level {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new(); let mut nf = Vec::with_capacity(f.len() * 4);
        for [a, b, c] in f { let mut e = |x: u32, y: u32| *mid.entry((x.min(y), x.max(y))).or_insert_with(|| { v.push(((v[x as usize] + v[y as usize]) * 0.5).normalize()); v.len() as u32 - 1 }); let (p, q, r) = (e(a, b), e(b, c), e(c, a)); nf.extend([[a, p, r], [p, b, q], [r, q, c], [p, q, r]]); }
        f = nf;
    }
    let mut m = Mesh::default(); for p in v { m.pt(p, p, sph_uv(p)); } for t in f { m.poly(&t); } m
}
fn torus(r: f32, t: f32, cols: usize, rows: usize) -> Mesh { let mut m = Mesh::default(); sheet(&mut m, cols, rows, |u, v| { let (a, b) = (u * TAU, v * TAU); let n = round(a, b); (Vec3::new(a.sin(), 0.0, a.cos()) * r + n * t, n) }); m }
fn tube(r0: f32, r1: f32, h: f32, cols: usize, rows: usize, caps: bool) -> Mesh {
    let mut m = Mesh::default(); let sl = (r0 - r1) / h.abs().max(1e-6);
    sheet(&mut m, cols, rows, |u, v| { let a = u * TAU; let r = r0 + (r1 - r0) * v; (Vec3::new(a.sin() * r, (v - 0.5) * h, a.cos() * r), Vec3::new(a.sin(), sl, a.cos()).normalize()) });
    if caps { for (r, y, n) in [(r0, -0.5, Vec3::NEG_Y), (r1, 0.5, Vec3::Y)] { if r > 1e-6 { let ring: Vec<Vec3> = (0..cols).map(|i| { let a = i as f32 / cols as f32 * TAU; Vec3::new(a.sin() * r, y * h, a.cos() * r) }).collect(); cap_face(&mut m, &ring, n, |i| disc_uv(i, cols)); } } }
    m
}
fn axis(m: &mut Mesh, a: &str) { let q = match a { "x" => Quat::from_rotation_z(-PI / 2.0), "z" => Quat::from_rotation_x(PI / 2.0), _ => return }; m.transform(Mat4::from_quat(q)); }

fn g_box(cx: &mut Cx) -> Res { let d = [n_(cx, "dx", 1), n_(cx, "dy", 1), n_(cx, "dz", 1)]; cap(mul(&[d[0] + 1, d[1] + 1]).saturating_add(mul(&[d[1] + 1, d[2] + 1])).saturating_add(mul(&[d[0] + 1, d[2] + 1])).saturating_mul(2))?; let mut m = box_(cx.v3("size").abs() * cx.f("scale").abs(), d); offset(cx, &mut m); done(cx, m) }
fn offset(cx: &Cx, m: &mut Mesh) { let t = cx.v3("t"); for p in m.pts.iter_mut() { p.p += t; } }
fn g_sphere(cx: &mut Cx) -> Res {
    let r = cx.v3("rad").abs(); let mut m = if cx.m("kind") == "ico" { let l = n_(cx, "level", 0); if l > 7 { return Err("detail is limited to 7".into()); } let mut m = ico(l); for p in m.pts.iter_mut() { p.n = (p.p / r.max(Vec3::splat(1e-6))).normalize_or(p.n); p.p *= r; } m } else { let (c, w) = (n_(cx, "cols", 3), n_(cx, "rows", 2)); cap(mul(&[c + 1, w + 1]))?; sphere_uv(r, c, w) };
    m.compact(); // a loose point at each pole would be drawn as a dot
    offset(cx, &mut m); done(cx, m)
}
fn g_grid(cx: &mut Cx) -> Res {
    let (c, r) = (n_(cx, "cols", 1), n_(cx, "rows", 1)); cap(mul(&[c + 1, r + 1]))?; let (w, h) = (cx.f("sizex"), cx.f("sizey"));
    let mut m = Mesh::default(); match cx.m("plane") { "xz" => sheet(&mut m, c, r, |u, v| (Vec3::new((u - 0.5) * w, 0.0, (0.5 - v) * h), Vec3::Y)), "yz" => sheet(&mut m, c, r, |u, v| (Vec3::new(0.0, (v - 0.5) * h, (0.5 - u) * w), Vec3::X)), _ => sheet(&mut m, c, r, |u, v| (Vec3::new((u - 0.5) * w, (v - 0.5) * h, 0.0), Vec3::Z)) }
    match cx.m("as") { "points" => m.prims.clear(), "rows" => { m.prims.clear(); for j in 0..=r { m.line((0..=c).map(|i| (j * (c + 1) + i) as u32).collect()); } } _ => {} }
    offset(cx, &mut m); done(cx, m)
}
fn g_torus(cx: &mut Cx) -> Res { let (c, r) = (n_(cx, "cols", 3), n_(cx, "rows", 3)); cap(mul(&[c + 1, r + 1]))?; let mut m = torus(cx.f("radius"), cx.f("thick").abs(), c, r); axis(&mut m, cx.m("axis")); offset(cx, &mut m); done(cx, m) }
fn g_tube(cx: &mut Cx) -> Res { let (c, r) = (n_(cx, "cols", 3), n_(cx, "rows", 1)); cap(mul(&[c + 1, r + 1]))?; let mut m = tube(cx.f("bottom").abs(), cx.f("top").abs(), cx.f("height").abs(), c, r, cx.b("caps")); axis(&mut m, cx.m("axis")); offset(cx, &mut m); done(cx, m) }
fn g_circle(cx: &mut Cx) -> Res {
    let n = n_(cx, "divs", 3); cap(n)?; let (rx, ry) = (cx.f("radx"), cx.f("rady")); let arc = cx.f("arc").clamp(0.0, 360.0); let whole = arc >= 360.0; let mut m = Mesh::default(); let k = if whole { n } else { n + 1 };
    let mut v: Vec<u32> = (0..k).map(|i| { let a = (i as f32 / n as f32 * arc + cx.f("start")).to_radians(); let q = Vec2::new(a.cos(), a.sin()); m.pt(Vec3::new(q.x * rx, q.y * ry, 0.0), Vec3::Z, q * 0.5 + 0.5) }).collect();
    if cx.m("as") == "outline" { if whole { v.push(v[0]); } m.line(v); } else if cx.m("as") == "points" { } else { if !whole { v.push(m.pt(Vec3::ZERO, Vec3::Z, Vec2::splat(0.5))); } m.poly(&v); }
    offset(cx, &mut m); done(cx, m)
}
fn g_rect(cx: &mut Cx) -> Res {
    let s = Vec2::new(cx.f("sizex"), cx.f("sizey")).abs() * 0.5; let r = cx.f("round").clamp(0.0, s.x.min(s.y)); let k = if r > 0.0 { n_(cx, "divs", 1).min(256) } else { 0 }; let mut m = Mesh::default(); let mut v = vec![];
    for (c, sg) in [Vec2::new(1., 1.), Vec2::new(-1., 1.), Vec2::new(-1., -1.), Vec2::new(1., -1.)].into_iter().enumerate() { for i in 0..=k { let a = (c as f32 + i as f32 / k.max(1) as f32) * PI / 2.0; let q = sg * (s - r) + Vec2::new(a.cos(), a.sin()) * r; v.push(m.pt(q.extend(0.0), Vec3::Z, q / s.max(Vec2::splat(1e-6)) * 0.5 + 0.5)); } }
    if cx.m("as") == "outline" { v.push(v[0]); m.line(v); } else { m.poly(&v); }
    offset(cx, &mut m); done(cx, m)
}
fn g_line(cx: &mut Cx) -> Res { let n = n_(cx, "points", 2); cap(n)?; let (a, b) = (cx.v3("a"), cx.v3("b")); let mut m = Mesh::default(); let v: Vec<u32> = (0..n).map(|i| { let t = i as f32 / (n - 1) as f32; m.pt(a.lerp(b, t), Vec3::Z, Vec2::new(t, 0.0)) }).collect(); if cx.b("connect") { m.line(v); } done(cx, m) }
fn g_super(cx: &mut Cx) -> Res {
    let (c, r) = (n_(cx, "cols", 3), n_(cx, "rows", 2)); cap(mul(&[c + 1, r + 1]))?; let (e1, e2) = (cx.f("ev").clamp(0.05, 8.0), cx.f("eh").clamp(0.05, 8.0)); let s = cx.v3("rad").abs();
    // Snap values that should be zero: a tiny cosine to a small power is far from zero.
    let pw = |x: f32, e: f32| if x.abs() < 1e-6 { 0.0 } else { x.signum() * x.abs().powf(e) }; let mut m = Mesh::default();
    sheet(&mut m, c, r, |u, v| { let (a, t) = (u * TAU, (v - 0.5) * PI); (Vec3::new(pw(t.cos(), e1) * pw(a.sin(), e2), pw(t.sin(), e1), pw(t.cos(), e1) * pw(a.cos(), e2)) * s, round(a, t)) });
    m.smooth(); m.compact(); offset(cx, &mut m); done(cx, m)
}
fn g_helix(cx: &mut Cx) -> Res { let n = n_(cx, "points", 2); cap(n)?; let (r0, r1, h, t) = (cx.f("r0"), cx.f("r1"), cx.f("height"), cx.f("turns")); let mut m = Mesh::default(); let v = (0..n).map(|i| { let k = i as f32 / (n - 1) as f32; let a = k * t * TAU; let r = r0 + (r1 - r0) * k; m.pt(Vec3::new(a.sin() * r, (k - 0.5) * h, a.cos() * r), Vec3::new(a.sin(), 0.0, a.cos()), Vec2::new(k, 0.0)) }).collect(); m.line(v); done(cx, m) }
fn platonic(kind: &str, r: f32) -> Mesh { let v = solid(kind); let mut m = Mesh::default(); for f in hull(&v) { let n = f.iter().map(|i| v[*i as usize]).sum::<Vec3>().normalize(); let k = f.len(); let ids: Vec<u32> = f.iter().enumerate().map(|(i, j)| m.pt(v[*j as usize] * r, n, disc_uv(i, k))).collect(); m.poly(&ids); } m }
fn g_platonic(cx: &mut Cx) -> Res { let mut m = platonic(cx.m("kind"), cx.f("radius")); offset(cx, &mut m); done(cx, m) }

// ---------- text ----------
fn area2(c: &[Vec2]) -> f32 { (0..c.len()).map(|i| c[i].perp_dot(c[(i + 1) % c.len()])).sum() }
fn inside(c: &[Vec2], p: Vec2) -> bool { let mut r = false; for i in 0..c.len() { let (a, b) = (c[i], c[(i + 1) % c.len()]); if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { r = !r; } } r }
fn crosses(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool { let s = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p); s(a, b, c) * s(a, b, d) < 0.0 && s(c, d, a) * s(c, d, b) < 0.0 }
/// Flatten a glyph into closed contours in font units.
fn contours(o: &ab_glyph::Outline, steps: usize) -> Vec<Vec<Vec2>> {
    use ab_glyph::OutlineCurve as C; let v = |p: &ab_glyph::Point| Vec2::new(p.x, p.y);
    let (mut out, mut cur): (Vec<Vec<Vec2>>, Vec<Vec2>) = (vec![], vec![]); let mut end = Vec2::NAN;
    for c in &o.curves {
        let (a, pts): (Vec2, Vec<Vec2>) = match c { C::Line(a, b) => (v(a), vec![v(b)]),
            C::Quad(a, b, c) => { let (a, b, c) = (v(a), v(b), v(c)); (a, (1..=steps).map(|i| { let t = i as f32 / steps as f32; a.lerp(b, t).lerp(b.lerp(c, t), t) }).collect()) }
            C::Cubic(a, b, c, d) => { let (a, b, c, d) = (v(a), v(b), v(c), v(d)); (a, (1..=steps).map(|i| { let t = i as f32 / steps as f32; let (p, q, r) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t)); p.lerp(q, t).lerp(q.lerp(r, t), t) }).collect()) } };
        if (a - end).length() > 0.01 || end.is_nan() { if cur.len() > 2 { out.push(std::mem::take(&mut cur)); } cur.clear(); cur.push(a); }
        end = *pts.last().unwrap(); cur.extend(pts);
    }
    if cur.len() > 2 { out.push(cur); }
    for c in out.iter_mut() { c.dedup_by(|a, b| (*a - *b).length() < 0.01); if c.len() > 1 && (c[0] - *c.last().unwrap()).length() < 0.01 { c.pop(); } }
    out.retain(|c| c.len() > 2 && area2(c).abs() > 1e-3); out
}
/// Fill contours (outer rings with holes), optionally as a solid of depth `d`.
fn fill(m: &mut Mesh, mut cs: Vec<Vec<Vec2>>, d: f32, uv: &dyn Fn(Vec2) -> Vec2) {
    let depth: Vec<usize> = (0..cs.len()).map(|i| (0..cs.len()).filter(|j| *j != i && inside(&cs[*j], cs[i][0])).count()).collect();
    for (c, k) in cs.iter_mut().zip(&depth) { if (area2(c) > 0.0) != (k % 2 == 0) { c.reverse(); } }
    for i in (0..cs.len()).filter(|i| depth[*i] % 2 == 0) {
        let mut holes: Vec<&Vec<Vec2>> = (0..cs.len()).filter(|j| depth[*j] == depth[i] + 1 && inside(&cs[i], cs[*j][0])).map(|j| &cs[j]).collect();
        let mx = |h: &[Vec2]| h.iter().map(|p| p.x).fold(f32::MIN, f32::max); holes.sort_by(|a, b| mx(b).total_cmp(&mx(a)));
        // Points of the ring plus each hole; the bridged polygon refers to them by index.
        let mut pts = cs[i].clone(); let mut poly: Vec<u32> = (0..pts.len() as u32).collect(); let mut rings = vec![(0, pts.len())];
        let mut edges: Vec<(Vec2, Vec2)> = std::iter::once(&cs[i]).chain(holes.iter().copied()).flat_map(|c| (0..c.len()).map(move |k| (c[k], c[(k + 1) % c.len()]))).collect();
        for h in holes {
            let k0 = pts.len(); let s = (0..h.len()).max_by(|a, b| h[*a].x.total_cmp(&h[*b].x)).unwrap(); let q = h[s];
            let mut cand: Vec<usize> = (0..poly.len()).collect(); cand.sort_by(|a, b| (pts[poly[*a] as usize] - q).length_squared().total_cmp(&(pts[poly[*b] as usize] - q).length_squared()));
            let at = cand.iter().copied().find(|c| { let p = pts[poly[*c] as usize]; 
                // The bridge must leave through the inside of that corner.
                let n = poly.len(); let (a, b) = (pts[poly[(c + n - 1) % n] as usize], pts[poly[(c + 1) % n] as usize]); let (l, r) = ((p - a).perp_dot(q - a) > 0.0, (b - p).perp_dot(q - p) > 0.0); let convex = (p - a).perp_dot(b - p) >= 0.0;
                (if convex { l && r } else { l || r }) && !edges.iter().any(|(a, b)| crosses(p, q, *a, *b)) }).unwrap_or(cand[0]);
            edges.push((pts[poly[at] as usize], q)); pts.extend(h);
            let mut ins: Vec<u32> = (0..=h.len()).map(|t| (k0 + (s + t) % h.len()) as u32).collect(); ins.push(poly[at]); poly.splice(at + 1..at + 1, ins); rings.push((k0, h.len()));
        }
        let mut tmp = Mesh::default(); for p in &pts { tmp.pt(p.extend(0.0), Vec3::Z, Vec2::ZERO); }
        let mut tri = vec![]; crate::render::triangulate(&tmp, &Prim { v: poly, closed: true }, &mut tri);
        tri = tri.chunks_exact(3).filter(|t| { let p = |i: usize| pts[t[i] as usize]; (p(1) - p(0)).perp_dot(p(2) - p(0)) > 0.0 }).flatten().copied().collect();
        let front = m.pts.len() as u32; for p in &pts { m.pt(p.extend(d * 0.5), Vec3::Z, uv(*p)); } for t in tri.chunks_exact(3) { m.poly(&[t[0] + front, t[1] + front, t[2] + front]); }
        if d > 0.0 {
            let back = m.pts.len() as u32; for p in &pts { m.pt(p.extend(-d * 0.5), Vec3::NEG_Z, uv(*p)); } for t in tri.chunks_exact(3) { m.poly(&[t[2] + back, t[1] + back, t[0] + back]); }
            for (o, n) in rings { for k in 0..n { let (a, b) = (pts[o + k], pts[o + (k + 1) % n]); let e = (b - a).normalize_or_zero(); let nn = Vec3::new(e.y, -e.x, 0.0); let s = m.pts.len() as u32; for (p, z, u) in [(a, -d, 0.0), (b, -d, 1.0), (b, d, 1.0), (a, d, 0.0)] { m.pt(p.extend(z * 0.5), nn, Vec2::new(u, (z > 0.0) as u8 as f32)); } m.poly(&[s, s + 1, s + 2, s + 3]); } }
        }
    }
}
struct TextOpt<'a> { size: f32, depth: f32, steps: usize, align: &'a str, tracking: f32, leading: f32, outline: bool }
fn text_mesh(t: &str, font: &ab_glyph::FontArc, o: &TextOpt) -> Mesh {
    use ab_glyph::Font; let em = font.height_unscaled().max(1.0); let k = o.size / em; let lines: Vec<&str> = t.split('\n').collect(); let mut m = Mesh::default(); let mut all: Vec<Vec<Vec<Vec2>>> = vec![];
    let lh = o.size * o.leading; let y0 = (lines.len() as f32 - 1.0) * lh * 0.5 - (font.ascent_unscaled() + font.descent_unscaled()) * 0.5 * k;
    for (li, l) in lines.iter().enumerate() {
        let (mut x, mut prev, mut row) = (0.0, None, vec![]);
        for c in l.chars() { let g = font.glyph_id(c); if let Some(p) = prev { x += font.kern_unscaled(p, g) * k; } if let Some(ol) = font.outline(g) { row.push((x, contours(&ol, o.steps))); } x += font.h_advance_unscaled(g) * k + o.tracking; prev = Some(g); }
        let sh = match o.align { "left" => 0.0, "right" => -x, _ => -x * 0.5 };
        for (gx, cs) in row { all.push(cs.into_iter().map(|c| c.into_iter().map(|p| p * k + Vec2::new(gx + sh, y0 - li as f32 * lh)).collect()).collect()); }
    }
    let (lo, hi) = all.iter().flatten().flatten().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p))); let uv = move |p: Vec2| (p - lo) / (hi - lo).max(Vec2::splat(1e-6));
    for cs in all { if o.outline { for c in cs { let mut v: Vec<u32> = c.iter().map(|p| m.pt(p.extend(0.0), Vec3::Z, uv(*p))).collect(); v.push(v[0]); m.line(v); } } else { fill(&mut m, cs, o.depth, &uv); } }
    m
}
fn g_text(cx: &mut Cx) -> Res {
    use ab_glyph::FontArc; let t = cx.s("text").replace("\\n", "\n"); if t.chars().count() > 2000 { return Err("text is limited to 2000 characters".into()); }
    let path = cx.s("font"); let font = if path.is_empty() { FontArc::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).map_err(|e| e.to_string())? } else { let f = cx.e.file(&path); FontArc::try_from_vec(std::fs::read(&f).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))? };
    let o = TextOpt { size: cx.f("size").max(1e-4), depth: cx.f("depth").max(0.0), steps: n_(cx, "detail", 1).min(32), align: cx.m("align"), tracking: cx.f("tracking"), leading: cx.f("leading"), outline: cx.m("as") == "outline" };
    let m = text_mesh(&t, &font, &o); done(cx, m)
}

// ---------- files ----------
fn parse_obj(s: &str) -> R<Mesh> {
    let (mut p, mut t, mut n): (Vec<(Vec3, Vec4)>, Vec<Vec2>, Vec<Vec3>) = (vec![], vec![], vec![]); let mut m = Mesh::default(); let mut map: HashMap<[i64; 3], u32> = HashMap::new(); let mut had_n = true;
    for (ln, l) in s.lines().enumerate() {
        let mut w = l.split_whitespace(); let Some(k) = w.next() else { continue }; let bad = |x: &str| format!("line {}: {x}", ln + 1);
        let nums = |w: std::str::SplitWhitespace| -> R<Vec<f32>> { w.take_while(|x| !x.starts_with('#')).map(|x| x.parse::<f32>().map_err(|_| bad(&format!("'{x}' is not a number")))).collect() };
        match k {
            "v" => { let v = nums(w)?; if v.len() < 3 { return Err(bad("a vertex needs 3 numbers")); } p.push((Vec3::new(v[0], v[1], v[2]), if v.len() >= 6 { Vec4::new(v[3], v[4], v[5], 1.0) } else { Vec4::ONE })); cap(p.len())?; }
            "vt" => { let v = nums(w)?; t.push(Vec2::new(v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0))); }
            "vn" => { let v = nums(w)?; if v.len() < 3 { return Err(bad("a normal needs 3 numbers")); } n.push(Vec3::new(v[0], v[1], v[2]).normalize_or_zero()); }
            "f" | "l" | "p" => {
                let mut ix = vec![];
                for c in w.take_while(|x| !x.starts_with('#')) {
                    let mut r = [-1i64; 3];
                    for (j, x) in c.split('/').take(3).enumerate() { if x.is_empty() { continue; } let len = [p.len(), t.len(), n.len()][j] as i64; let i: i64 = x.parse().map_err(|_| bad(&format!("bad index '{c}'")))?; let i = if i < 0 { len + i } else { i - 1 }; if i < 0 || i >= len { return Err(bad(&format!("index '{c}' points to nothing"))); } r[j] = i; }
                    if r[0] < 0 { return Err(bad("missing vertex index")); } if r[2] < 0 && k == "f" { had_n = false; }
                    ix.push(*map.entry(r).or_insert_with(|| { let (q, c) = p[r[0] as usize]; m.pts.push(Point { p: q, c, n: if r[2] >= 0 { n[r[2] as usize] } else { Vec3::Z }, uv: if r[1] >= 0 { t[r[1] as usize] } else { Vec2::ZERO }, size: 1.0 }); m.pts.len() as u32 - 1 }));
                }
                if k == "f" { if ix.len() < 3 { return Err(bad("a face needs 3 corners")); } m.poly(&ix); } else if k == "l" && ix.len() > 1 { m.line(ix); }
                cap(m.pts.len())?; cap(m.prims.len())?;
            }
            _ => {}
        }
    }
    if m.pts.is_empty() { for (q, c) in p { m.pts.push(Point { p: q, c, ..Default::default() }); } }
    if m.pts.is_empty() { return Err("no geometry found in this file".into()); }
    if !had_n { m.smooth(); } Ok(m)
}
fn parse_stl(b: &[u8]) -> R<Mesh> {
    let mut m = Mesh::default(); let tri = |m: &mut Mesh, v: [Vec3; 3]| { let n = (v[1] - v[0]).cross(v[2] - v[0]).normalize_or(Vec3::Z); let i = v.map(|p| m.pt(p, n, Vec2::ZERO)); m.poly(&i); };
    let cnt = if b.len() >= 84 { u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize } else { 0 };
    if cnt > 0 && 84 + mul(&[cnt, 50]) == b.len() || (cnt > 0 && !b.starts_with(b"solid")) {
        cap(mul(&[cnt, 3]))?; if b.len() < 84 + cnt * 50 { return Err("the file is cut short".into()); }
        for t in b[84..].chunks_exact(50).take(cnt) { let f = |o: usize| f32::from_le_bytes(t[o..o + 4].try_into().unwrap()); tri(&mut m, std::array::from_fn(|i| Vec3::new(f(12 + i * 12), f(16 + i * 12), f(20 + i * 12)))); }
    } else {
        let s = String::from_utf8_lossy(b); let mut v = vec![];
        for (ln, l) in s.lines().enumerate() { if let Some(r) = l.trim().strip_prefix("vertex") { let q: Vec<f32> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect(); if q.len() != 3 { return Err(format!("line {}: bad vertex", ln + 1)); } v.push(Vec3::new(q[0], q[1], q[2])); cap(v.len())?; } }
        for t in v.chunks_exact(3) { tri(&mut m, [t[0], t[1], t[2]]); }
    }
    if m.prims.is_empty() { Err("no triangles found in this file".into()) } else { Ok(m) }
}
fn to_obj(m: &Mesh) -> String {
    use std::fmt::Write; let mut s = String::from("# LoomenDesigner\n");
    for p in &m.pts { let _ = writeln!(s, "v {} {} {} {} {} {}", p.p.x, p.p.y, p.p.z, p.c.x, p.c.y, p.c.z); } for p in &m.pts { let _ = writeln!(s, "vt {} {}", p.uv.x, p.uv.y); } for p in &m.pts { let _ = writeln!(s, "vn {} {} {}", p.n.x, p.n.y, p.n.z); }
    for p in &m.prims { let f = p.closed && p.v.len() > 2; s.push(if f { 'f' } else { 'l' }); for i in &p.v { let i = i + 1; let _ = if f { write!(s, " {i}/{i}/{i}") } else { write!(s, " {i}") }; } s.push('\n'); } s
}
fn file_in(cx: &mut Cx) -> Res {
    let p = cx.s("file"); if p.trim().is_empty() { return Err("choose an OBJ or STL file".into()); } let f = cx.e.file(&p); let e = |x: String| format!("{p}: {x}");
    if std::fs::metadata(&f).map_err(|x| e(x.to_string()))?.len() > 512 << 20 { return Err(e("file is larger than 512 MB".into())); }
    let b = std::fs::read(&f).map_err(|x| e(x.to_string()))?; let ext = f.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
    let mut m = match ext.as_str() { "stl" => parse_stl(&b), "obj" => parse_obj(&String::from_utf8_lossy(&b)), x => Err(format!("'{x}' files are not supported (use OBJ or STL)")) }.map_err(e)?;
    if cx.b("fit") { let (a, b) = m.bounds(); let k = 2.0 / (b - a).max_element().max(1e-9); let c = (a + b) * 0.5; for p in m.pts.iter_mut() { p.p = (p.p - c) * k; } } done(cx, m)
}
#[derive(Default)] struct Pulse { last: Option<f32> }
/// True when a pulse parameter fired since the previous cook. The first cook only takes note.
fn fired(st: &mut Pulse, v: f32) -> bool { let f = st.last.is_some_and(|l| l != v); st.last = Some(v); f }
fn file_out(cx: &mut Cx) -> Res {
    let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let mut st: Box<Pulse> = cx.take(); let go = fired(&mut st, cx.f("write")); cx.put(st);
    if go { let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a file name".into()); } let f = cx.e.file(&p); std::fs::write(&f, to_obj(&m)).map_err(|e| format!("{p}: {e}"))?; cx.info(format!("saved {}", f.display())); } Ok(Out::Mesh(m))
}

// ---------- modifiers ----------
fn xform(cx: &Cx) -> Mat4 { matrix(cx.v3("t"), cx.v3("r"), cx.v3("s") * cx.f("scale")) }
/// Like `Mesh::transform`, but keeps faces outward under mirroring and survives zero scale.
fn apply(m: &mut Mesh, x: Mat4) { let det = x.determinant(); if det.abs() > 1e-12 { m.transform(x); if det < 0.0 { for p in m.prims.iter_mut().filter(|p| p.closed) { p.v.reverse(); } } } else { for p in m.pts.iter_mut() { p.p = x.transform_point3(p.p); } } }
fn o_transform(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; let pv = cx.v3("p"); let x = Mat4::from_translation(pv) * xform(cx) * Mat4::from_translation(-pv); apply(&mut m, x); done(cx, m) }
fn o_merge(cx: &mut Cx) -> Res { let mut m = Mesh::default(); for i in 0..cx.ins.len() { if let Some(o) = cx.mesh(i) { cap(m.pts.len() + o.pts.len())?; m.append(o); } } done(cx, m) }
fn o_noise(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let (per, amp, oct, g) = (cx.f("period").abs().max(1e-4), cx.f("amp"), cx.i("octaves"), cx.f("gain")); let o = cx.v3("t") + Vec3::splat(cx.f("seed") * 13.7); let z = cx.e.abs_time as f32 * cx.f("speed"); let along = cx.m("mode") == "normal";
    for p in m.pts.iter_mut() { let q = p.p / per + o; let f = |k: f32| fbm(q.x + k, q.y + z, q.z + k * 1.7, oct, g) * amp; p.p += if along { p.n * f(0.0) } else { Vec3::new(f(0.0), f(31.4), f(67.1)) }; }
    m.smooth(); done(cx, m)
}
fn o_copy(cx: &mut Cx) -> Res {
    let a = cx.mesh(0).cloned().ok_or("connect a mesh to copy")?; let mut m = Mesh::default();
    if let Some(b) = cx.mesh(1).cloned() {
        cap(mul(&[a.pts.len(), b.pts.len()]))?; cap(mul(&[a.prims.len(), b.prims.len().max(b.pts.len())]))?; let base = xform(cx); let (al, sz) = (cx.b("align"), cx.b("bysize"));
        for q in &b.pts { let r = if al { Quat::from_rotation_arc(Vec3::Z, q.n.normalize_or(Vec3::Z)) } else { Quat::IDENTITY }; let mut c = (*a).clone(); apply(&mut c, Mat4::from_scale_rotation_translation(Vec3::splat(if sz { q.size } else { 1.0 }), r, q.p) * base); for p in c.pts.iter_mut() { p.c *= q.c; } m.append(&c); }
    } else { let n = n_(cx, "count", 0); cap(mul(&[a.pts.len(), n]))?; cap(mul(&[a.prims.len(), n]))?; let step = xform(cx); let mut x = Mat4::IDENTITY; for _ in 0..n { let mut c = (*a).clone(); apply(&mut c, x); m.append(&c); x = step * x; if !x.is_finite() { break; } } }
    done(cx, m)
}
fn unique(m: &Mesh) -> Mesh { let mut o = Mesh::default(); for p in &m.prims { let n = m.face_normal(p).normalize_or(Vec3::Z); let v: Vec<u32> = p.v.iter().map(|i| { let q = m.pts[*i as usize]; o.pts.push(if p.closed { Point { n, ..q } } else { q }); o.pts.len() as u32 - 1 }).collect(); o.prims.push(Prim { v, closed: p.closed }); } o }
fn fuse(m: &mut Mesh) { let w = weld(m); for p in m.prims.iter_mut() { for i in p.v.iter_mut() { *i = w[*i as usize]; } p.v.dedup(); if p.closed && p.v.len() > 1 && p.v.first() == p.v.last() { p.v.pop(); } } m.prims.retain(|p| p.v.len() > if p.closed { 2 } else { 1 }); m.compact(); }
fn o_facet(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; match cx.m("mode") { "smooth" => m.smooth(), "weld" => { fuse(&mut m); m.smooth(); } "keep" => {} _ => { cap(m.prims.iter().map(|p| p.v.len()).sum())?; m = unique(&m); } } if cx.b("reverse") { flip(&mut m); } done(cx, m) }
/// Edge -> faces using it, on welded points.
fn edges(m: &Mesh, w: &[u32]) -> HashMap<(u32, u32), Vec<usize>> { let mut e: HashMap<_, Vec<usize>> = HashMap::new(); for (f, p) in m.prims.iter().enumerate().filter(|p| p.1.closed) { for i in 0..p.v.len() { let (a, b) = (w[p.v[i] as usize], w[p.v[(i + 1) % p.v.len()] as usize]); if a != b { e.entry((a.min(b), a.max(b))).or_default().push(f); } } } e }
fn subdivide(m: &Mesh, smooth: bool) -> Mesh {
    let w = weld(m); let es = edges(m, &w); let at = |i: u32| m.pts[i as usize].p; let ctr: Vec<Vec3> = m.prims.iter().map(|p| p.v.iter().map(|i| at(*i)).sum::<Vec3>() / p.v.len().max(1) as f32).collect();
    let ep: HashMap<(u32, u32), Vec3> = es.iter().map(|(k, f)| { let mid = (at(k.0) + at(k.1)) * 0.5; (*k, if smooth && f.len() == 2 { (at(k.0) + at(k.1) + ctr[f[0]] + ctr[f[1]]) * 0.25 } else { mid }) }).collect();
    // Per welded vertex: face centres, edge midpoints, boundary midpoints.
    let mut acc: HashMap<u32, (Vec3, f32, Vec3, f32, Vec3, u32)> = HashMap::new();
    if smooth { for (f, p) in m.prims.iter().enumerate().filter(|p| p.1.closed) { for i in &p.v { let a = acc.entry(w[*i as usize]).or_default(); a.0 += ctr[f]; a.1 += 1.0; } }
        for (k, f) in &es { let mid = (at(k.0) + at(k.1)) * 0.5; for v in [k.0, k.1] { let a = acc.entry(v).or_default(); a.2 += mid; a.3 += 1.0; if f.len() != 2 { a.4 += mid; a.5 += 1; } } } }
    let vp = |v: u32| { let p = at(v); let Some(a) = acc.get(&v) else { return p }; if a.5 == 2 { (a.4 + p * 6.0) / 8.0 } else if a.5 > 0 || a.1 < 1.0 || a.3 < 1.0 { p } else { let n = a.3; (a.0 / a.1 + a.2 / n * 2.0 + p * (n - 3.0)) / n } };
    let mut o = Mesh::default(); let mut ids: HashMap<(u64, [u32; 2]), u32> = HashMap::new();
    let mut put = |o: &mut Mesh, k: u64, q: Point| *ids.entry((k, [(q.uv.x * 4096.0).round() as i32 as u32, (q.uv.y * 4096.0).round() as i32 as u32])).or_insert_with(|| { o.pts.push(q); o.pts.len() as u32 - 1 });
    let avg = |a: &Point, b: &Point| Point { p: (a.p + b.p) * 0.5, n: (a.n + b.n).normalize_or(a.n), uv: (a.uv + b.uv) * 0.5, c: (a.c + b.c) * 0.5, size: (a.size + b.size) * 0.5 };
    for (f, p) in m.prims.iter().enumerate() {
        let c: Vec<Point> = p.v.iter().map(|i| m.pts[*i as usize]).collect(); let n = c.len();
        if !p.closed { let mut v = vec![]; for i in 0..n { o.pts.push(c[i]); v.push(o.pts.len() as u32 - 1); if i + 1 < n { o.pts.push(avg(&c[i], &c[i + 1])); v.push(o.pts.len() as u32 - 1); } } o.line(v); continue; }
        if n < 3 { continue; }
        let k = 1.0 / n as f32; let mid = Point { p: ctr[f], n: c.iter().map(|q| q.n).sum::<Vec3>().normalize_or(Vec3::Z), uv: c.iter().map(|q| q.uv).sum::<Vec2>() * k, c: c.iter().map(|q| q.c).sum::<Vec4>() * k, size: c.iter().map(|q| q.size).sum::<f32>() * k };
        let fi = put(&mut o, 1 << 62 | f as u64, mid);
        let ei: Vec<u32> = (0..n).map(|i| { let (a, b) = (w[p.v[i] as usize], w[p.v[(i + 1) % n] as usize]); let e = (a.min(b), a.max(b)); let q = avg(&c[i], &c[(i + 1) % n]); put(&mut o, 1 << 63 | (e.0 as u64) << 31 | e.1 as u64, Point { p: ep.get(&e).copied().unwrap_or(q.p), ..q }) }).collect();
        for i in 0..n { let v = w[p.v[i] as usize]; let vi = put(&mut o, v as u64, Point { p: vp(v), ..c[i] }); o.poly(&[vi, ei[i], fi, ei[(i + n - 1) % n]]); }
    }
    o
}
fn o_subdivide(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; let l = n_(cx, "levels", 0).min(8); let c: usize = m.prims.iter().map(|p| p.v.len()).sum(); cap(mul(&[c, 4usize.pow(l.saturating_sub(1) as u32)]))?; let s = cx.m("mode") == "smooth"; for _ in 0..l { m = subdivide(&m, s); } if l > 0 && s { m.smooth(); } done(cx, m) }

fn extrude(m: &Mesh, d: f32, inset: f32, each: bool, back: bool, dir: Option<Vec3>) -> Mesh {
    let mut o = Mesh::default(); let k = |n: Vec3| dir.unwrap_or(n) * d; let wall = |o: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, e: Vec3| { let n = (b - a).cross(e - a).normalize_or((c - b).cross(e - b).normalize_or(Vec3::Z)); let s = [(a, 0., 0.), (b, 1., 0.), (c, 1., 1.), (e, 0., 1.)].map(|(p, u, v)| o.pt(p, n, Vec2::new(u, v))); face(o, &s); };
    for p in m.prims.iter().filter(|p| !p.closed) { let dv = k(Vec3::Z); for w in p.v.windows(2) { let (a, b) = (m.pts[w[0] as usize].p, m.pts[w[1] as usize].p); wall(&mut o, a, b, b + dv, a + dv); } }
    if each {
        for p in m.prims.iter().filter(|p| p.closed) {
            let n = m.face_normal(p).normalize_or(Vec3::Z); let ctr = p.v.iter().map(|i| m.pts[*i as usize].p).sum::<Vec3>() / p.v.len() as f32; let old: Vec<Point> = p.v.iter().map(|i| m.pts[*i as usize]).collect(); let l = old.len();
            let new: Vec<Vec3> = old.iter().map(|q| q.p.lerp(ctr, inset) + k(n)).collect(); let v: Vec<u32> = old.iter().zip(&new).map(|(q, r)| { o.pts.push(Point { p: *r, n, ..*q }); o.pts.len() as u32 - 1 }).collect(); face(&mut o, &v);
            for i in 0..l { let j = (i + 1) % l; wall(&mut o, old[i].p, old[j].p, new[j], new[i]); }
            if back { let v: Vec<u32> = old.iter().rev().map(|q| { o.pts.push(Point { n: -n, ..*q }); o.pts.len() as u32 - 1 }).collect(); face(&mut o, &v); }
        }
    } else {
        let mut s = m.clone(); s.smooth(); let w = weld(m); let es = edges(m, &w); let rim = es.values().any(|f| f.len() == 1); let nw = |i: u32| m.pts[i as usize].p + k(s.pts[i as usize].n);
        let off = o.pts.len() as u32; for (i, q) in m.pts.iter().enumerate() { o.pts.push(Point { p: nw(i as u32), n: s.pts[i].n, ..*q }); }
        let b0 = o.pts.len() as u32; if rim && back { for (i, q) in m.pts.iter().enumerate() { o.pts.push(Point { n: -s.pts[i].n, ..*q }); } }
        for p in m.prims.iter().filter(|p| p.closed) {
            o.prims.push(Prim { v: p.v.iter().map(|i| i + off).collect(), closed: true }); if rim && back { o.prims.push(Prim { v: p.v.iter().rev().map(|i| i + b0).collect(), closed: true }); }
            for i in 0..p.v.len() { let (a, b) = (p.v[i], p.v[(i + 1) % p.v.len()]); let (x, y) = (w[a as usize], w[b as usize]); if es.get(&(x.min(y), x.max(y))).is_some_and(|f| f.len() == 1) { wall(&mut o, m.pts[a as usize].p, m.pts[b as usize].p, nw(b), nw(a)); } }
        }
    }
    if d < 0.0 { flip(&mut o); } o
}
fn o_extrude(cx: &mut Cx) -> Res { let m = input(cx, 0)?; cap(mul(&[m.prims.iter().map(|p| p.v.len()).sum(), 6]))?; let dir = match cx.m("direction") { "normal" => None, _ => Some(cx.v3("d").normalize_or(Vec3::Z)) }; let o = extrude(&m, cx.f("distance"), cx.f("inset").clamp(0.0, 0.999), cx.b("each"), cx.b("back"), dir); done(cx, o) }

/// Each primitive as positions in order; polygons repeat their first corner. Loose points form one line.
fn paths(m: &Mesh) -> Vec<(Vec<Point>, bool)> {
    let v: Vec<_> = m.prims.iter().filter(|p| p.v.len() > 1).map(|p| { let mut q: Vec<Point> = p.v.iter().map(|i| m.pts[*i as usize]).collect(); let ring = p.closed || (q.len() > 3 && key(q[0].p) == key(q[q.len() - 1].p)); if p.closed { q.push(q[0]); } (q, ring) }).collect();
    if v.is_empty() && m.pts.len() > 1 { vec![(m.pts.clone(), false)] } else { v }
}
fn mixp(a: &Point, b: &Point, t: f32) -> Point { Point { p: a.p.lerp(b.p, t), n: a.n.lerp(b.n, t).normalize_or(a.n), uv: a.uv.lerp(b.uv, t), c: a.c.lerp(b.c, t), size: a.size + (b.size - a.size) * t } }
fn lengths(q: &[Point]) -> Vec<f32> { let mut l = 0.0; let mut v = vec![0.0]; for w in q.windows(2) { l += (w[1].p - w[0].p).length(); v.push(l); } v }
/// Point at distance `d` along a path.
fn along(q: &[Point], l: &[f32], d: f32) -> Point { let i = l.partition_point(|x| *x <= d).clamp(1, q.len() - 1); let s = l[i] - l[i - 1]; mixp(&q[i - 1], &q[i], if s > 0.0 { ((d - l[i - 1]) / s).clamp(0.0, 1.0) } else { 0.0 }) }
fn even(q: &[Point], n: usize) -> Vec<Point> { let l = lengths(q); let t = *l.last().unwrap(); (0..n).map(|i| along(q, &l, t * i as f32 / (n.max(2) - 1) as f32)).collect() }
/// Join equally long rows of points into a surface.
fn loft(o: &mut Mesh, rows: &[Vec<Vec3>]) { let (nv, nu) = (rows.len(), rows.first().map_or(0, |r| r.len())); if nv < 2 || nu < 2 { return; } sheet(o, nu - 1, nv - 1, |u, v| (rows[(v * (nv - 1) as f32).round() as usize][(u * (nu - 1) as f32).round() as usize], Vec3::Z)); }
fn o_revolve(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; let n = n_(cx, "divs", 3); let ang = cx.f("angle").clamp(-360.0, 360.0).to_radians(); let ps = paths(&m); cap(mul(&[ps.iter().map(|p| p.0.len()).sum(), n + 1]))?; let ax = match cx.m("axis") { "x" => Vec3::X, "z" => Vec3::Z, _ => Vec3::Y }; let mut o = Mesh::default();
    for (q, _) in ps { let mut s = Mesh::default(); let rows: Vec<Vec<Vec3>> = q.iter().map(|p| (0..=n).map(|i| Quat::from_axis_angle(ax, if i == n && ang.abs() >= TAU - 1e-5 { 0.0 } else { ang * i as f32 / n as f32 }) * p.p).collect()).collect(); loft(&mut s, &rows); s.smooth(); if volume(&s) < 0.0 { flip(&mut s); } o.append(&s); }
    if cx.b("reverse") { flip(&mut o); } done(cx, o)
}
struct Sweep { radius: f32, twist: f32, taper: f32, caps: bool }
fn sweep(m: &Mesh, prof: &[(Vec<Vec3>, bool)], o: &Sweep) -> R<Mesh> {
    let mut out = Mesh::default(); let ps = paths(m); cap(mul(&[ps.iter().map(|p| p.0.len()).sum(), prof.iter().map(|p| p.0.len()).sum()]))?;
    for (mut q, ring) in ps {
        q.dedup_by(|a, b| key(a.p) == key(b.p)); let n = q.len(); if n < 2 { continue; }
        let tan = |i: usize| { let (a, b) = if ring { (q[if i == 0 { n - 2 } else { i - 1 }].p, q[if i == n - 1 { 1 } else { i + 1 }].p) } else { (q[i.saturating_sub(1)].p, q[(i + 1).min(n - 1)].p) }; (b - a).normalize_or(Vec3::Z) };
        let mut t0 = tan(0); let up = if t0.y.abs() > 0.99 { Vec3::X } else { Vec3::Y }; let mut x = up.cross(t0).normalize_or(Vec3::X); let mut fr = vec![];
        for i in 0..n { let t = tan(i); if t.dot(t0) > -0.9999 { x = Quat::from_rotation_arc(t0, t) * x; } x = (x - t * x.dot(t)).normalize_or(t.any_orthonormal_vector()); fr.push((x, t.cross(x), t)); t0 = t; }
        // Spread the leftover roll so that closed paths meet cleanly.
        let roll = if ring { let (a, b) = (fr[0], fr[n - 1]); a.0.dot(b.1).atan2(a.0.dot(b.0)) } else { 0.0 };
        for (pr, pc) in prof {
            let rows: Vec<Vec<Vec3>> = (0..n).map(|i| { let k = i as f32 / (n - 1) as f32; let (sn, c) = (roll * k + o.twist.to_radians() * k).sin_cos(); let (x, y) = (fr[i].0 * c + fr[i].1 * sn, fr[i].1 * c - fr[i].0 * sn); let r = o.radius * q[i].size * (1.0 + (o.taper - 1.0) * k); pr.iter().map(|p| q[i].p + (x * p.x + y * p.y + fr[i].2 * p.z) * r).collect() }).collect();
            let k = out.pts.len(); let mut s = Mesh::default(); loft(&mut s, &rows); s.smooth(); for (i, p) in s.pts.iter_mut().enumerate() { p.c = q[(i / pr.len()).min(n - 1)].c; }
            if *pc && o.caps && !ring { let l = pr.len() - 1; cap_face(&mut s, &rows[0][..l], -fr[0].2, |i| disc_uv(i, l)); cap_face(&mut s, &rows[n - 1][..l], fr[n - 1].2, |i| disc_uv(i, l)); }
            let _ = k; out.append(&s);
        }
    }
    Ok(out)
}
fn round_profile(n: usize) -> Vec<(Vec<Vec3>, bool)> { vec![((0..=n).map(|i| { let a = (i % n) as f32 / n as f32 * TAU; Vec3::new(a.cos(), a.sin(), 0.0) }).collect(), true)] }
fn o_sweep(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; let prof = match cx.mesh(1) { Some(p) => paths(p).into_iter().map(|(q, r)| { let mut v: Vec<Vec3> = q.iter().map(|p| p.p).collect(); let a: Vec<Vec2> = v.iter().map(|p| p.truncate()).collect(); if r && area2(&a) < 0.0 { v.reverse(); } (v, r) }).collect(), None => round_profile(n_(cx, "divs", 3).min(512)) };
    let o = sweep(&m, &prof, &Sweep { radius: cx.f("radius"), twist: cx.f("twist"), taper: cx.f("taper"), caps: cx.b("caps") })?; done(cx, o)
}
fn o_skin(cx: &mut Cx) -> Res {
    let mut ps: Vec<(Vec<Point>, bool)> = vec![]; for i in 0..cx.ins.len() { if let Some(m) = cx.mesh(i) { ps.extend(paths(m)); } } if ps.len() < 2 { return Err("needs at least two lines or outlines".into()); }
    let n = n_(cx, "divs", 2); cap(mul(&[ps.len(), n]))?; let mut rows: Vec<Vec<Vec3>> = ps.iter().map(|p| even(&p.0, n).iter().map(|p| p.p).collect()).collect(); let caps = cx.b("caps") && ps.iter().all(|p| p.1) && !cx.b("loop"); if cx.b("loop") { rows.push(rows[0].clone()); }
    let mut o = Mesh::default(); loft(&mut o, &rows); o.smooth(); if ps.iter().all(|p| p.1) && volume(&o) < 0.0 { flip(&mut o); }
    if caps && n > 3 { let c = |r: &Vec<Vec3>| r.iter().sum::<Vec3>() / r.len() as f32; let l = rows.len() - 1; let (a, b) = (c(&rows[0]) - c(&rows[1]), c(&rows[l]) - c(&rows[l - 1])); cap_face(&mut o, &rows[0][..n - 1], a.normalize_or(Vec3::NEG_Y), |i| disc_uv(i, n - 1)); cap_face(&mut o, &rows[l][..n - 1], b.normalize_or(Vec3::Y), |i| disc_uv(i, n - 1)); }
    if cx.b("reverse") { flip(&mut o); } done(cx, o)
}
fn o_twist(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let (lo, hi) = m.bounds(); let ax = match cx.m("axis") { "x" => 0, "z" => 2, _ => 1 }; let (st, a) = (cx.f("strength"), (cx.f("angle")).to_radians()); let kind = cx.m("kind"); let len = (hi[ax] - lo[ax]).max(1e-6); let c = (lo + hi) * 0.5;
    // Rotate components so that the working axis is always y.
    let to = |v: Vec3| match ax { 0 => Vec3::new(v.z, v.x, v.y), 2 => Vec3::new(v.y, v.z, v.x), _ => v }; let from = |v: Vec3| match ax { 0 => Vec3::new(v.y, v.z, v.x), 2 => Vec3::new(v.z, v.x, v.y), _ => v };
    for p in m.pts.iter_mut() { let mut q = to(p.p - c); let k = q.y / len + 0.5;
        match kind { "bend" => { if a.abs() > 1e-4 { let r = len / a; let t = (k - 0.5) * a; let x = r - q.x; q.x = r - x * t.cos(); q.y = x * t.sin(); } } "taper" => { let s = 1.0 + (st - 1.0) * k; q.x *= s; q.z *= s; } "squash" => { let s = 1.0 + (st - 1.0) * (1.0 - (2.0 * k - 1.0).powi(2)); q.x *= s; q.z *= s; } _ => { let r = Quat::from_rotation_y(a * k); q = r * q; } }
        p.p = from(q) + c; }
    m.smooth(); done(cx, m)
}
fn o_mirror(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; cap(m.pts.len() * 2)?; let a = match cx.m("axis") { "y" => 1, "z" => 2, _ => 0 }; let o = cx.f("origin"); let mut c = m.clone(); let mut s = Vec3::ONE; s[a] = -1.0; let mut t = Vec3::ZERO; t[a] = 2.0 * o; apply(&mut c, Mat4::from_scale_rotation_translation(s, Quat::IDENTITY, t)); if cx.b("keep") { m.append(&c); } else { m = c; } if cx.b("weld") { fuse(&mut m); m.smooth(); } done(cx, m) }
fn clip(m: &Mesh, n: Vec3, d: f32) -> Mesh {
    let h: Vec<f32> = m.pts.iter().map(|p| p.p.dot(n) - d).collect(); let mut o = Mesh { pts: m.pts.clone(), prims: vec![], vel: m.vel.clone() }; let mut cut: HashMap<(u32, u32), u32> = HashMap::new(); let mut used = vec![false; m.pts.len()];
    for p in &m.prims {
        for i in &p.v { used[*i as usize] = true; } let l = p.v.len(); let mut runs: Vec<Vec<u32>> = vec![vec![]];
        for i in 0..if p.closed { l } else { l.max(1) } { let a = p.v[i]; let ha = h[a as usize]; if ha >= 0.0 { runs.last_mut().unwrap().push(a); } if !p.closed && i + 1 == l { break; } let b = p.v[(i + 1) % l]; let hb = h[b as usize];
            if (ha >= 0.0) != (hb >= 0.0) { let k = *cut.entry((a.min(b), a.max(b))).or_insert_with(|| { o.pts.push(mixp(&m.pts[a as usize], &m.pts[b as usize], ha / (ha - hb))); o.pts.len() as u32 - 1 }); runs.last_mut().unwrap().push(k); if !p.closed && ha >= 0.0 { runs.push(vec![]); } } }
        for r in runs { if r.len() > if p.closed { 2 } else { 1 } { o.prims.push(Prim { v: r, closed: p.closed }); } }
    }
    if !o.vel.is_empty() { o.vel.resize(o.pts.len(), Vec3::ZERO); }
    let loose: Vec<Point> = (0..m.pts.len()).filter(|i| !used[*i] && h[*i] >= 0.0).map(|i| m.pts[i]).collect(); o.compact(); o.pts.extend(loose); if !o.vel.is_empty() { o.vel.resize(o.pts.len(), Vec3::ZERO); } o
}
fn o_clip(cx: &mut Cx) -> Res { let m = input(cx, 0)?; let n = cx.v3("n").normalize_or(Vec3::Y) * if cx.b("other") { -1.0 } else { 1.0 }; let d = cx.f("distance") * if cx.b("other") { -1.0 } else { 1.0 }; let o = clip(&m, n, d); done(cx, o) }

// ---------- per-point scripting ----------
#[derive(Default)] struct Script { src: String, m: Option<py::Module> }
/// Compile `def f(i, n, x, y, z, nx, ny, nz, u, v, t)` once and call it for each element.
fn per_point(cx: &mut Cx, body: &str, items: &[Point]) -> R<Vec<V>> {
    if items.len() > 200_000 { return Err("expressions are limited to 200000 elements".into()); }
    let mut st: Box<Script> = cx.take(); let id = cx.id; let t = cx.e.abs_time;
    let r = (|| { let mut h = crate::engine::HostCx { e: cx.e, me: id }; if st.m.is_none() || st.src != body { st.m = None; let p = py::parse(&format!("def f(i, n, x, y, z, nx, ny, nz, u, v, t): return ({body})")).map_err(|e| e.trim_start_matches("line 1: ").to_string())?; st.m = Some(py::exec(&p, &mut h)?); st.src = body.into(); }
        let n = items.len() as i64; let f = |x: f32| V::Num(x as f64); let start = std::time::Instant::now(); let mut out = Vec::with_capacity(items.len());
        for (i, p) in items.iter().enumerate() { if i % 256 == 0 && start.elapsed().as_secs_f32() > 3.0 { return Err("expression is too slow for this many points".to_string()); } out.push(py::call(st.m.as_ref().unwrap(), "f", &[V::Int(i as i64), V::Int(n), f(p.p.x), f(p.p.y), f(p.p.z), f(p.n.x), f(p.n.y), f(p.n.z), f(p.uv.x), f(p.uv.y), V::Num(t)], &mut h).map_err(|e| e.trim_start_matches("line 1: ").to_string())?); } Ok(out) })();
    cx.put(st); r
}
fn vnum(v: &V) -> Option<f32> { match v { V::Num(n) => Some(*n as f32), V::Int(n) => Some(*n as f32), V::Bool(b) => Some(*b as u8 as f32), _ => None } }
fn vlist(v: &V) -> Option<Vec<V>> { match v { V::List(l) => Some(l.borrow().clone()), V::Tuple(t) => Some(t.to_vec()), _ => None } }
fn o_point(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let col = cx.s("color"); let or = |s: String, d: &str| if s.trim().is_empty() { d.to_string() } else { s }; let body = format!("({}), ({}), ({}), ({}), ({})", or(cx.s("px"), "x"), or(cx.s("py"), "y"), or(cx.s("pz"), "z"), or(cx.s("size"), "None"), or(col, "None"));
    let r = per_point(cx, &body, &m.pts)?;
    for (p, v) in m.pts.iter_mut().zip(r) { let v = vlist(&v).filter(|v| v.len() == 5).ok_or("each expression must give one value")?; let g = |i: usize| vnum(&v[i]).ok_or("position expressions must give numbers"); p.p = Vec3::new(g(0)?, g(1)?, g(2)?); if let Some(s) = vnum(&v[3]) { p.size = s; } if let Some(c) = vlist(&v[4]) { for (k, x) in c.iter().take(4).enumerate() { p.c[k] = vnum(x).ok_or("color must be numbers (r, g, b)")?; } } }
    if cx.b("normals") { m.smooth(); } done(cx, m)
}
fn o_delete(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let prims = cx.m("what") == "primitives"; let el: Vec<Point> = if prims { m.prims.iter().map(|p| Point { p: p.v.iter().map(|i| m.pts[*i as usize].p).sum::<Vec3>() / p.v.len().max(1) as f32, n: m.face_normal(p).normalize_or(Vec3::Z), ..Default::default() }).collect() } else { m.pts.clone() };
    let hit: Vec<bool> = match cx.m("by") { "random" => { let (s, k) = (cx.f("seed"), cx.f("amount")); (0..el.len()).map(|i| rnd(s, i, 3) < k).collect() } "box" => { let (c, s) = (cx.v3("c"), cx.v3("size").abs() * 0.5); el.iter().map(|p| (p.p - c).abs().cmple(s).all()).collect() }
        "expression" => per_point(cx, &cx.s("expr"), &el)?.iter().map(|v| vnum(v).map(|x| x != 0.0).ok_or("the expression must give true or false")).collect::<Result<_, _>>()?, _ => { let (a, b, s) = (cx.i("start"), cx.i("end"), cx.i("step").max(1)); (0..el.len() as i32).map(|i| i >= a && i <= b && (i - a) % s == 0).collect() } };
    let keep = cx.b("keep"); let gone = |i: usize| hit[i] != keep;
    if prims { let mut i = 0; m.prims.retain(|_| { i += 1; !gone(i - 1) }); m.compact(); } else {
        let mut map = vec![u32::MAX; m.pts.len()]; let (mut pts, mut vel) = (vec![], vec![]); for i in 0..m.pts.len() { if !gone(i) { map[i] = pts.len() as u32; pts.push(m.pts[i]); if let Some(v) = m.vel.get(i) { vel.push(*v); } } }
        for p in m.prims.iter_mut() { p.v = p.v.iter().map(|i| map[*i as usize]).filter(|i| *i != u32::MAX).collect(); } m.prims.retain(|p| p.v.len() > if p.closed { 2 } else { 1 }); m.pts = pts; m.vel = vel; }
    done(cx, m)
}
fn o_sort(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let by = cx.m("by"); let (s, o) = (cx.f("seed"), cx.v3("o")); let val = |i: usize, p: Vec3| match by { "x" => p.x, "y" => p.y, "z" => p.z, "random" => rnd(s, i, 9), "distance" => p.distance(o), _ => i as f32 }; let rev = cx.b("reverse");
    let mut ix: Vec<usize> = (0..m.pts.len()).collect(); ix.sort_by(|a, b| { let c = val(*a, m.pts[*a].p).total_cmp(&val(*b, m.pts[*b].p)); if rev { c.reverse() } else { c } }); let mut inv = vec![0u32; ix.len()]; for (n, o) in ix.iter().enumerate() { inv[*o] = n as u32; }
    m.pts = ix.iter().map(|i| m.pts[*i]).collect(); if !m.vel.is_empty() { m.vel = ix.iter().map(|i| m.vel.get(*i).copied().unwrap_or_default()).collect(); } for p in m.prims.iter_mut() { for i in p.v.iter_mut() { *i = inv[*i as usize]; } }
    let mut ps: Vec<(f32, Prim)> = m.prims.iter().enumerate().map(|(i, p)| (val(i, p.v.iter().map(|k| m.pts[*k as usize].p).sum::<Vec3>() / p.v.len().max(1) as f32), p.clone())).collect(); ps.sort_by(|a, b| if rev { b.0.total_cmp(&a.0) } else { a.0.total_cmp(&b.0) }); m.prims = ps.into_iter().map(|p| p.1).collect(); done(cx, m)
}
fn o_resample(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; let mut o = Mesh::default(); let by = cx.m("by") == "length"; let (c, l) = (n_(cx, "count", 1), cx.f("length").max(1e-5)); let mut tot = 0;
    for (p, (q, _)) in m.prims.iter().filter(|p| p.v.len() > 1).zip(paths(&m)) { let t = *lengths(&q).last().unwrap(); let n = if by { ((t / l).ceil() as usize).max(1) } else { c }; tot += n + 1; cap(tot)?; let mut v: Vec<u32> = even(&q, n + 1).into_iter().map(|p| { o.pts.push(p); o.pts.len() as u32 - 1 }).collect(); if p.closed { o.pts.pop(); v.pop(); } o.prims.push(Prim { closed: p.closed && v.len() > 2, v }); } done(cx, o)
}
fn o_carve(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; let (a, b) = (cx.f("start").clamp(0.0, 1.0), cx.f("end").clamp(0.0, 1.0)); let (a, b) = (a.min(b), a.max(b)); if a <= 0.0 && b >= 1.0 { return done(cx, m); } let mut o = Mesh::default(); if b - a < 1e-6 { return done(cx, o); }
    for (q, _) in paths(&m) { let l = lengths(&q); let t = *l.last().unwrap(); let (s, e) = (a * t, b * t); let mut v = vec![along(&q, &l, s)]; v.extend(q.iter().zip(&l).filter(|(_, d)| **d > s && **d < e).map(|(p, _)| *p)); v.push(along(&q, &l, e)); let k = o.pts.len() as u32; let n = v.len() as u32; o.pts.extend(v); o.line((k..k + n).collect()); } done(cx, o)
}
fn tris(m: &Mesh) -> Vec<u32> { let mut t = vec![]; for p in m.prims.iter().filter(|p| p.closed) { crate::render::triangulate(m, p, &mut t); } t }
fn o_scatter(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; let n = n_(cx, "count", 0); cap(n)?; let s = cx.f("seed"); let t = tris(&m); let mut sum = 0.0f64; let cum: Vec<f64> = t.chunks_exact(3).map(|t| { let p = |i: usize| m.pts[t[i] as usize].p; let a = (p(1) - p(0)).cross(p(2) - p(0)).length() as f64; if a.is_finite() { sum += a; } sum }).collect(); if sum <= 0.0 { return Err("there is no surface to scatter on".into()); }
    let mut o = Mesh::default(); let (lo, hi) = (cx.f("smin"), cx.f("smax"));
    for i in 0..n { let k = cum.partition_point(|c| *c <= rnd(s, i, 0) as f64 * sum).min(cum.len() - 1); let (mut u, mut v) = (rnd(s, i, 1), rnd(s, i, 2)); if u + v > 1.0 { u = 1.0 - u; v = 1.0 - v; } let p = |j: usize| m.pts[t[k * 3 + j] as usize]; let (a, b, c) = (p(0), p(1), p(2)); let w = 1.0 - u - v; o.pts.push(Point { p: a.p * w + b.p * u + c.p * v, n: (a.n * w + b.n * u + c.n * v).normalize_or(Vec3::Z), uv: a.uv * w + b.uv * u + c.uv * v, c: a.c * w + b.c * u + c.c * v, size: lo + (hi - lo) * rnd(s, i, 4) }); } done(cx, o)
}
/// Surface where the summed fields of `balls` (centre, radius) equal `level`, by marching tetrahedra.
fn blobs(balls: &[(Vec3, f32)], res: usize, level: f32) -> Mesh {
    let mut m = Mesh::default(); let balls: Vec<_> = balls.iter().filter(|b| b.1 > 1e-5 && b.0.is_finite()).copied().collect(); if balls.is_empty() { return m; }
    let (lo, hi) = balls.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), (c, r)| (a.min(*c - *r), b.max(*c + *r))); let h = (hi - lo).max_element() / res as f32; let d = ((hi - lo) / h).ceil().as_uvec3() + 3; let o = lo - h * 1.01; let (nx, ny) = (d.x as usize, d.y as usize); let nz = d.z as usize; let mut f = vec![-level; nx * ny * nz];
    // Each ball touches only the cells within its radius.
    for (c, r) in &balls { let a = ((*c - *r - o) / h).floor().max(Vec3::ZERO).as_uvec3(); let b = ((*c + *r - o) / h).ceil().as_uvec3().min(d - 1); for z in a.z..=b.z { for y in a.y..=b.y { for x in a.x..=b.x { let q = (o + Vec3::new(x as f32, y as f32, z as f32) * h - *c).length_squared() / (r * r); if q < 1.0 { f[x as usize + nx * (y as usize + ny * z as usize)] += (1.0 - q).powi(3); } } } } }
    let grad = |p: Vec3| -balls.iter().map(|(c, r)| { let e = p - *c; let q = e.length_squared() / (r * r); if q < 1.0 { e * (-6.0 * (1.0 - q).powi(2) / (r * r)) } else { Vec3::ZERO } }).sum::<Vec3>();
    let pos = |i: usize| o + Vec3::new((i % nx) as f32, (i / nx % ny) as f32, (i / nx / ny) as f32) * h; let mut map: HashMap<(usize, usize), u32> = HashMap::new();
    const T: [[usize; 4]; 6] = [[0, 1, 3, 7], [0, 3, 2, 7], [0, 2, 6, 7], [0, 6, 4, 7], [0, 4, 5, 7], [0, 5, 1, 7]];
    for z in 0..nz - 1 { for y in 0..ny - 1 { for x in 0..nx - 1 {
        let c: [usize; 8] = std::array::from_fn(|k| x + (k & 1) + nx * (y + (k >> 1 & 1) + ny * (z + (k >> 2)))); let s = c.iter().filter(|i| f[**i] > 0.0).count(); if s == 0 || s == 8 { continue; }
        for t in T { let v = t.map(|k| c[k]); let (i, e): (Vec<usize>, Vec<usize>) = v.iter().partition(|k| f[**k] > 0.0); if i.is_empty() || e.is_empty() { continue; }
            let mut cut = |a: usize, b: usize| *map.entry((a.min(b), a.max(b))).or_insert_with(|| { let p = pos(a).lerp(pos(b), (f[a] / (f[a] - f[b])).clamp(0.02, 0.98)); let n = grad(p).normalize_or(Vec3::Y); m.pt(p, n, sph_uv(n)) });
            let q: Vec<u32> = match (i.len(), e.len()) { (1, _) => e.iter().map(|b| cut(i[0], *b)).collect(), (_, 1) => i.iter().map(|a| cut(*a, e[0])).collect(), _ => vec![cut(i[0], e[0]), cut(i[0], e[1]), cut(i[1], e[1]), cut(i[1], e[0])] };
            let out = e.iter().map(|k| pos(*k)).sum::<Vec3>() / e.len() as f32 - i.iter().map(|k| pos(*k)).sum::<Vec3>() / i.len() as f32; let fwd = m.face_normal(&Prim { v: q.clone(), closed: true }).dot(out) >= 0.0; if fwd { m.poly(&q); } else { m.poly(&q.into_iter().rev().collect::<Vec<_>>()); } }
    } } }
    m
}
fn o_blobs(cx: &mut Cx) -> Res {
    let r = cx.f("radius").abs(); let balls: Vec<(Vec3, f32)> = if let Some(m) = cx.mesh(0) { if m.pts.len() > 5000 { return Err("at most 5000 points can drive the blobs".into()); } m.pts.iter().map(|p| (p.p, r * p.size.abs())).collect() } else { let (n, s, k, t) = (n_(cx, "count", 0).min(500), cx.f("seed"), cx.f("spread"), cx.e.abs_time as f32 * cx.f("speed")); (0..n).map(|i| { let g = |a: usize| (t * (0.4 + rnd(s, i, a)) + rnd(s, i, a + 3) * TAU).sin() * k; (Vec3::new(g(0), g(1), g(2)), r * (0.6 + 0.8 * rnd(s, i, 7))) }).collect() };
    let m = blobs(&balls, n_(cx, "res", 4).min(128), cx.f("level").clamp(0.01, 2.0)); done(cx, m)
}
fn o_lsystem(cx: &mut Cx) -> Res {
    let (ax, rules, ang) = match cx.m("preset") { "bush" => ("F".into(), "F=FF+[+F-F-F]-[-F+F+F]".to_string(), 22.5), "fern" => ("X".into(), "X=F+[[X]-X]-F[-FX]+X; F=FF".into(), 25.0), "tree" => ("A".into(), "A=[&FA]////[&FA]////[&FA]; F=FF".into(), 28.0), "dragon" => ("FX".into(), "X=X+YF+; Y=-FX-Y".into(), 90.0), "snowflake" => ("F--F--F".into(), "F=F+F--F+F".into(), 60.0), "hilbert" => ("A".into(), "A=+BF-AFA-FB+; B=-AF+BFB+FA-".into(), 90.0), _ => (cx.s("axiom"), cx.s("rules"), cx.f("angle")) };
    let mut map: HashMap<char, String> = HashMap::new(); for r in rules.split([';', '\n']).map(str::trim).filter(|r| !r.is_empty()) { let (a, b) = r.split_once('=').ok_or_else(|| format!("rule '{r}' needs the form A=B"))?; let mut c = a.trim().chars(); let (Some(k), None) = (c.next(), c.next()) else { return Err(format!("the left side of '{r}' must be one letter")) }; map.insert(k, b.trim().into()); }
    let mut s: String = ax; for _ in 0..n_(cx, "iterations", 0).min(20) { let mut o = String::with_capacity(s.len() * 2); for c in s.chars() { match map.get(&c) { Some(r) => o.push_str(r), None => o.push(c) } if o.len() > CAP { return Err("the system grew too large; lower the iterations".into()); } } s = o; }
    let (step, a, jit, seed, thin) = (cx.f("step"), ang.to_radians(), cx.f("jitter").to_radians(), cx.f("seed"), cx.f("taper")); let (mut p, mut q, mut w) = (Vec3::ZERO, Quat::IDENTITY, 1.0f32); let mut stack = vec![]; let mut m = Mesh::default(); let mut cur = vec![m.pt(p, Vec3::Z, Vec2::ZERO)];
    fn end(m: &mut Mesh, c: &mut Vec<u32>) { if c.len() > 1 { m.line(std::mem::take(c)); } else { c.clear(); } }
    for (i, c) in s.chars().enumerate() { let an = a + if jit != 0.0 { (rnd(seed, i, 5) - 0.5) * 2.0 * jit } else { 0.0 };
        match c { 'F' | 'G' | 'f' => { p += q * Vec3::Y * step; let k = m.pt(p, q * Vec3::Z, Vec2::ZERO); m.pts[k as usize].size = w; if c == 'f' { end(&mut m, &mut cur); } cur.push(k); } '+' => q *= Quat::from_rotation_z(an), '-' => q *= Quat::from_rotation_z(-an), '&' => q *= Quat::from_rotation_x(an), '^' => q *= Quat::from_rotation_x(-an), '/' => q *= Quat::from_rotation_y(an), '\\' => q *= Quat::from_rotation_y(-an), '|' => q *= Quat::from_rotation_z(PI),
            '[' => { stack.push((p, q, w, *cur.last().unwrap_or(&0))); w *= thin; } ']' => if let Some(t) = stack.pop() { end(&mut m, &mut cur); (p, q, w) = (t.0, t.1, t.2); cur.push(t.3); }, _ => {} } if i % 64 == 0 { q = q.normalize(); } }
    end(&mut m, &mut cur); let (lo, hi) = m.bounds(); for p in m.pts.iter_mut() { p.uv = ((p.p - lo) / (hi - lo).max(Vec3::splat(1e-6))).truncate(); } if cx.b("fit") { let k = 2.0 / (hi - lo).max_element().max(1e-6); let c = (lo + hi) * 0.5; for p in m.pts.iter_mut() { p.p = (p.p - c) * k; } } m.compact(); done(cx, m)
}
fn o_convert(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; let mut o = Mesh { pts: m.pts.clone(), prims: vec![], vel: m.vel.clone() }; let to = cx.m("to");
    match to { "points" => {} "fill" => o.prims = m.prims.iter().filter_map(|p| { let mut v = p.v.clone(); if v.len() > 1 && key(m.pts[v[0] as usize].p) == key(m.pts[*v.last().unwrap() as usize].p) { v.pop(); } (v.len() > 2).then_some(Prim { v, closed: true }) }).collect(), "triangles" => { for t in tris(&m).chunks_exact(3) { o.poly(t); } o.prims.extend(m.prims.iter().filter(|p| !p.closed).cloned()); }
        _ => { let w = weld(&m); let e = edges(&m, &w); let mut es: Vec<(u32, u32)> = e.iter().filter(|(_, f)| to != "border" || f.len() == 1).map(|x| *x.0).collect(); es.sort_unstable(); for (a, b) in es { o.line(vec![a, b]); } o.prims.extend(m.prims.iter().filter(|p| !p.closed).cloned()); } }
    if to == "tubes" { o = sweep(&o, &round_profile(n_(cx, "divs", 3).min(64)), &Sweep { radius: cx.f("radius"), twist: 0.0, taper: 1.0, caps: true })?; } else if to != "points" { o.compact(); } done(cx, o)
}
fn o_uv(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; let (lo, hi) = m.bounds(); let s = (hi - lo).max(Vec3::splat(1e-6)); let c = (lo + hi) * 0.5; let k = cx.m("mode"); let ax = cx.m("axis"); let (sc, of) = (cx.v2("scale"), cx.v2("off")); for p in m.pts.iter_mut() { let q = (p.p - lo) / s; let d = (p.p - c).normalize_or(Vec3::Y); let u = match k { "sphere" => sph_uv(d), "cylinder" => Vec2::new(sph_uv(d).x, q.y), "box" => { let a = p.n.abs(); if a.x >= a.y && a.x >= a.z { Vec2::new(q.z, q.y) } else if a.y >= a.z { Vec2::new(q.x, q.z) } else { Vec2::new(q.x, q.y) } } _ => match ax { "x" => Vec2::new(q.z, q.y), "y" => Vec2::new(q.x, q.z), _ => Vec2::new(q.x, q.y) } }; p.uv = u * sc + of; } done(cx, m) }
fn o_color(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; let (lo, hi) = m.bounds(); let s = (hi - lo).max(Vec3::splat(1e-6)); let k = cx.m("mode"); let (a, b, sd) = (cx.color("a"), cx.color("b"), cx.f("seed")); let mulp = cx.b("multiply"); for (i, p) in m.pts.iter_mut().enumerate() { let q = (p.p - lo) / s; let c = match k { "gradient-x" => a.lerp(b, q.x), "gradient-y" => a.lerp(b, q.y), "gradient-z" => a.lerp(b, q.z), "position" => q.extend(1.0), "normal" => (p.n * 0.5 + 0.5).extend(1.0), "random" => a.lerp(b, rnd(sd, i, 1)), "noise" => a.lerp(b, (fbm(p.p.x * 2.0 + sd, p.p.y * 2.0, p.p.z * 2.0, 3, 0.5) + 0.5).clamp(0.0, 1.0)), _ => a }; p.c = if mulp { p.c * c } else { c }; } done(cx, m) }
fn relax(m: &mut Mesh, it: usize, k: f32, pin: bool) {
    let w = weld(m); let mut nb: BTreeMap<u32, HashSet<u32>> = BTreeMap::new(); let mut fixed = HashSet::new(); for ((a, b), f) in edges(m, &w) { nb.entry(a).or_default().insert(b); nb.entry(b).or_default().insert(a); if pin && f.len() == 1 { fixed.extend([a, b]); } }
    for p in m.prims.iter().filter(|p| !p.closed) { for e in p.v.windows(2) { let (a, b) = (w[e[0] as usize], w[e[1] as usize]); if a != b { nb.entry(a).or_default().insert(b); nb.entry(b).or_default().insert(a); } } if pin && let (Some(a), Some(b)) = (p.v.first(), p.v.last()) { fixed.extend([w[*a as usize], w[*b as usize]]); } }
    let nb: Vec<(u32, Vec<u32>)> = nb.into_iter().filter(|(i, _)| !fixed.contains(i)).map(|(i, s)| { let mut v: Vec<u32> = s.into_iter().collect(); v.sort_unstable(); (i, v) }).collect(); let mut p: Vec<Vec3> = m.pts.iter().map(|p| p.p).collect();
    for _ in 0..it { let n: Vec<Vec3> = nb.iter().map(|(i, v)| p[*i as usize].lerp(v.iter().map(|j| p[*j as usize]).sum::<Vec3>() / v.len() as f32, k)).collect(); for ((i, _), q) in nb.iter().zip(n) { p[*i as usize] = q; } } for (i, q) in m.pts.iter_mut().enumerate() { q.p = p[w[i] as usize]; }
}
fn o_relax(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; relax(&mut m, n_(cx, "iterations", 0).min(200), cx.f("strength").clamp(0.0, 1.0), cx.b("pin")); m.smooth(); done(cx, m) }
fn o_bounds(cx: &mut Cx) -> Res { let (lo, hi) = cx.mesh(0).ok_or("connect a mesh")?.bounds(); let mut m = box_((hi - lo).max(Vec3::ZERO) + cx.f("pad") * 2.0, [1; 3]); let c = (lo + hi) * 0.5; for p in m.pts.iter_mut() { p.p += c; } if cx.b("lines") { let w = weld(&m); let mut e: Vec<_> = edges(&m, &w).into_keys().collect(); e.sort_unstable(); m.prims.clear(); for (a, b) in e { m.line(vec![a, b]); } m.compact(); } let r = done(cx, m); let s = hi - lo; cx.info(format!("size {:.3} {:.3} {:.3}\ncenter {:.3} {:.3} {:.3}", s.x, s.y, s.z, c.x, c.y, c.z)); r }
fn o_near(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; if m.pts.len() > 100_000 { return Err("at most 100000 points can be connected".into()); } let r = cx.f("distance").max(1e-4); let mx = n_(cx, "most", 1).min(64); let cell = |p: Vec3| (p / r).floor().clamp(Vec3::splat(-1e9), Vec3::splat(1e9)).as_ivec3(); let mut h: HashMap<glam::IVec3, Vec<u32>> = HashMap::new(); for (i, p) in m.pts.iter().enumerate() { h.entry(cell(p.p)).or_default().push(i as u32); }
    let mut o = Mesh { pts: m.pts.clone(), ..Default::default() }; let mut cnt = vec![0; m.pts.len()]; let fade = cx.b("fade"); let mut tested = 0u64;
    for i in 0..m.pts.len() { let p = m.pts[i].p; let c = cell(p); let mut near = vec![]; for x in -1..=1 { for y in -1..=1 { for z in -1..=1 { if let Some(v) = h.get(&(c + glam::IVec3::new(x, y, z))) { tested += v.len() as u64; for j in v { if *j as usize > i { let d = m.pts[*j as usize].p.distance(p); if d <= r { near.push((d, *j)); } } } } } } } if tested > 60_000_000 { return Err("too many points lie close together; lower the distance".into()); }
        near.sort_by(|a, b| a.0.total_cmp(&b.0)); for (d, j) in near { if cnt[i] >= mx { break; } if cnt[j as usize] >= mx { continue; } cnt[i] += 1; cnt[j as usize] += 1; if fade { let k = 1.0 - d / r; let v = [i, j as usize].map(|q| { let mut q = m.pts[q]; q.c *= k; o.pts.push(q); o.pts.len() as u32 - 1 }); o.line(v.to_vec()); } else { o.line(vec![i as u32, j]); } } cap(o.prims.len())?; }
    if !cx.b("points") { o.compact(); } else if !fade { let k = o.pts.len() as u32; if k > 0 { o.pts.extend(m.pts.iter().copied()); } } done(cx, o)
}

// ---------- simulations and history ----------
#[derive(Default)] struct Trail { h: VecDeque<Arc<Mesh>>, reset: f32 }
fn o_trail(cx: &mut Cx) -> Res {
    let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let n = n_(cx, "frames", 2).min(2000); cap(mul(&[n, m.pts.len()]))?; let mut st: Box<Trail> = cx.take(); if st.reset != cx.f("reset") || st.h.back().is_some_and(|b| b.pts.len() != m.pts.len()) { st.h.clear(); st.reset = cx.f("reset"); } st.h.push_back(m.clone()); while st.h.len() > n { st.h.pop_front(); }
    let k = st.h.len(); let mut o = Mesh::default(); let fade = cx.b("fade"); if k > 1 { for i in 0..m.pts.len() { let s = o.pts.len() as u32; for (j, h) in st.h.iter().enumerate() { let mut p = h.pts[i]; if fade { p.c *= j as f32 / (k - 1) as f32; } o.pts.push(p); } o.line((s..s + k as u32).collect()); } } cx.put(st); done(cx, o)
}
#[derive(Clone, Copy)] struct Part { p: Vec3, v: Vec3, age: f32, life: f32, c: Vec4, s: f32 }
#[derive(Default)] struct Emit { v: Vec<Part>, due: f32, n: usize, key: Option<(f32, f32)>, t: f32 }
fn o_particles(cx: &mut Cx) -> Res {
    let mut st: Box<Emit> = cx.take(); let sd = cx.f("seed"); let k = (cx.f("reset"), sd); if st.key != Some(k) { *st = Emit { key: Some(k), ..Default::default() }; }
    let dt = cx.e.dt.clamp(0.0, 0.1) * cx.f("rate"); let src = cx.mesh(0).filter(|m| !m.pts.is_empty()).cloned(); let most = n_(cx, "most", 0).min(200_000); let (o, size) = (cx.v3("t"), cx.v3("size")); let (vel, spread, life, lv) = (cx.v3("v"), cx.f("spread"), cx.f("life").max(0.01), cx.f("lifevar").clamp(0.0, 1.0)); let along = cx.f("along");
    st.t += dt; st.due += cx.f("birth").max(0.0) * dt; let birth = (st.due.min(1e6) as usize).min(most.saturating_sub(st.v.len())); st.due = st.due.fract();
    for j in 0..birth { let i = st.n; st.n += 1; let r = |k: usize| rnd(sd, i, k) - 0.5; let mut q = Part { p: o + Vec3::new(r(0), r(1), r(2)) * size, v: Vec3::ZERO, age: dt * j as f32 / birth as f32, life: life * (1.0 - lv * rnd(sd, i, 6)), c: Vec4::ONE, s: 1.0 }; let mut n = Vec3::ZERO; if let Some(m) = &src { let s = m.pts[((rnd(sd, i, 7) * m.pts.len() as f32) as usize).min(m.pts.len() - 1)]; q.p += s.p; q.c = s.c; q.s = s.size; n = s.n; } q.v = vel + n * along + Vec3::new(r(3), r(4), r(5)) * 2.0 * spread; st.v.push(q); }
    let (g, drag, wind, turb, tp, floor, fy, bo) = (cx.v3("g"), (-cx.f("drag").max(0.0) * dt).exp(), cx.v3("w"), cx.f("turb"), cx.f("tperiod").max(0.01), cx.b("floor"), cx.f("floory"), cx.f("bounce")); let t = st.t;
    for p in st.v.iter_mut() { p.age += dt; let mut a = g; if turb != 0.0 { let q = p.p / tp; a += Vec3::new(fbm(q.x, q.y, q.z + t, 2, 0.5), fbm(q.x + 31.0, q.y, q.z + t, 2, 0.5), fbm(q.x, q.y + 57.0, q.z + t, 2, 0.5)) * turb * 4.0; } p.v = wind + (p.v + a * dt - wind) * drag; p.p += p.v * dt; if floor && p.p.y < fy { p.p.y = fy + (fy - p.p.y) * bo.clamp(0.0, 1.0); p.v.y = p.v.y.abs() * bo; p.v.x *= 0.98; p.v.z *= 0.98; } }
    st.v.retain(|p| p.age < p.life && p.p.is_finite() && p.p.abs().max_element() < 1e6); let (a, b, sz) = (cx.color("a"), cx.color("b"), cx.f("psize")); let grow = cx.f("shrink"); let mut m = Mesh::default(); for p in &st.v { let k = p.age / p.life; let mut c = a.lerp(b, k) * p.c; c.w = c.w.clamp(0.0, 1.0); m.pts.push(Point { p: p.p, n: p.v.normalize_or(Vec3::Y), uv: Vec2::new(k, 0.0), c, size: sz * p.s * (1.0 - grow * k).max(0.0) }); m.vel.push(p.v); } cx.put(st); done(cx, m)
}
#[derive(Default)] struct Cloth { p: Vec<Vec3>, o: Vec<Vec3>, sp: Vec<(u32, u32, f32)>, w: Vec<u32>, pin: Vec<bool>, key: Option<(usize, usize, f32, String)>, t: f32, base: Mesh }
fn o_cloth(cx: &mut Cx) -> Res {
    let mut st: Box<Cloth> = cx.take(); let src = match cx.mesh(0) { Some(m) => (**m).clone(), None => { let mut m = Mesh::default(); sheet(&mut m, 24, 24, |u, v| (Vec3::new((u - 0.5) * 2.0, (v - 0.5) * 2.0, 0.0), Vec3::Z)); m } }; if src.pts.len() > 40_000 { cx.put(st); return Err("cloth is limited to 40000 points".into()); } if src.pts.is_empty() { cx.put(st); return done(cx, src); }
    let k = (src.pts.len(), src.prims.len(), cx.f("reset"), cx.m("pins").to_string());
    if st.key.as_ref() != Some(&k) { let w = weld(&src); let mut e: HashSet<(u32, u32)> = edges(&src, &w).into_keys().collect(); for p in &src.prims { let n = p.v.len(); if p.closed && n == 4 { for (a, b) in [(0, 2), (1, 3)] { let (a, b) = (w[p.v[a] as usize], w[p.v[b] as usize]); if a != b { e.insert((a.min(b), a.max(b))); } } } if !p.closed { for q in p.v.windows(2) { let (a, b) = (w[q[0] as usize], w[q[1] as usize]); if a != b { e.insert((a.min(b), a.max(b))); } } } }
        let mut e: Vec<_> = e.into_iter().collect(); e.sort_unstable(); let p: Vec<Vec3> = src.pts.iter().map(|p| p.p).collect(); let (lo, hi) = src.bounds(); let tol = (hi - lo).max_element() * 0.01 + 1e-5; let pin = p.iter().map(|q| match k.3.as_str() { "top" => q.y > hi.y - tol, "corners" => q.y > hi.y - tol && (q.x < lo.x + tol || q.x > hi.x - tol), "left" => q.x < lo.x + tol, _ => false }).collect(); *st = Cloth { sp: e.iter().map(|(a, b)| (*a, *b, p[*a as usize].distance(p[*b as usize]))).collect(), o: p.clone(), p, w, pin, key: Some(k), t: 0.0, base: src.clone() }; }
    let dt = cx.e.dt.clamp(0.0, 1.0 / 30.0); st.t += dt; let (g, wd, damp, stiff, it) = (cx.v3("g"), cx.v3("w"), 1.0 - cx.f("damping").clamp(0.0, 1.0) * 0.1, cx.f("stiff").clamp(0.0, 1.0), n_(cx, "iterations", 1).min(100)); let gust = cx.f("gust"); let c = &mut *st;
    for i in 0..c.p.len() { let q = c.p[i]; if c.w[i] as usize != i { continue; } if c.pin[i] { c.p[i] = src.pts[i].p; c.o[i] = c.p[i]; continue; } let n = 1.0 + gust * 2.0 * fbm(q.x * 0.7 + c.t, q.y * 0.7, q.z * 0.7 + c.t * 0.6, 2, 0.5); c.p[i] = q + (q - c.o[i]) * damp + (g + wd * n) * dt * dt; c.o[i] = q; if !c.p[i].is_finite() { c.p[i] = c.base.pts[i].p; c.o[i] = c.p[i]; } }
    for _ in 0..it { for (a, b, l) in &c.sp { let (a, b) = (*a as usize, *b as usize); let d = c.p[b] - c.p[a]; let e = d.length(); if e < 1e-9 { continue; } let k = d * ((e - l) / e * stiff); match (c.pin[a], c.pin[b]) { (true, true) => {} (true, _) => c.p[b] -= k, (_, true) => c.p[a] += k, _ => { c.p[a] += k * 0.5; c.p[b] -= k * 0.5; } } } } if cx.b("floor") { let y = cx.f("floory"); for (p, o) in c.p.iter_mut().zip(c.o.iter_mut()) { if p.y < y { p.y = y; *o = o.lerp(*p, 0.5); } } }
    let mut m = src; for (i, p) in m.pts.iter_mut().enumerate() { p.p = c.p[c.w[i] as usize]; } m.smooth(); cx.put(st); done(cx, m)
}

// ---------- conversions ----------
fn from_signal(cx: &mut Cx) -> Res { let s = cx.sig(0).cloned().ok_or("connect a signal")?; let n = s.len(); cap(n)?; let ch = |names: &[&str], d: usize| names.iter().find_map(|n| s.get(n)).or_else(|| if d < 3 && !["tx", "ty", "tz", "x", "y", "z"].iter().any(|n| s.get(n).is_some()) { s.ch.get(d) } else { None }); let (x, y, z) = (ch(&["tx", "x"], 0), ch(&["ty", "y"], 1), ch(&["tz", "z"], 2)); let extra = ["r", "g", "b", "a"].map(|c| ch(&[c], 9)); let sz = ch(&["size", "scale", "sx"], 9); let g = |c: &Option<&Chan>, i: usize, d: f32| c.and_then(|c| c.v.get(i)).copied().unwrap_or(d); let mut m = Mesh::default();
    if s.ch.len() == 1 && y.is_none() { for i in 0..n { m.pt(Vec3::new((i as f32 / (n.max(2) - 1) as f32 - 0.5) * 2.0, g(&s.ch.first(), i, 0.0), 0.0), Vec3::Z, Vec2::new(i as f32 / n as f32, 0.0)); } } else { for i in 0..n { let k = m.pt(Vec3::new(g(&x, i, 0.0), g(&y, i, 0.0), g(&z, i, 0.0)), Vec3::Z, Vec2::new(i as f32 / n as f32, 0.0)); let p = &mut m.pts[k as usize]; for j in 0..4 { p.c[j] = g(&extra[j], i, 1.0); } p.size = g(&sz, i, 1.0); } }
    if cx.m("as") != "points" && n > 1 { let mut v: Vec<u32> = (0..n as u32).collect(); if cx.m("as") == "loop" { v.push(0); } m.line(v); } done(cx, m) }
fn from_data(cx: &mut Cx) -> Res { let t = cx.data(0).cloned().ok_or("connect a table")?; let rows = t.grid(); cap(rows.len())?; let head = rows.first().is_some_and(|r| r.iter().any(|c| c.trim().parse::<f32>().is_err())); let col = |n: &[&str], d: Option<usize>| if head { rows[0].iter().position(|c| n.contains(&c.trim().to_lowercase().as_str())) } else { d }; let ix = [col(&["x", "tx"], Some(0)), col(&["y", "ty"], Some(1)), col(&["z", "tz"], Some(2))]; if head && ix.iter().all(|i| i.is_none()) { return Err("the table needs x, y and z columns".into()); } let ex = [col(&["r"], None), col(&["g"], None), col(&["b"], None), col(&["size"], None), col(&["line", "group"], None)]; let mut m = Mesh::default(); let mut lines: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for r in rows.iter().skip(head as usize) { let g = |i: Option<usize>, d: f32| i.and_then(|i| r.get(i)).and_then(|c| c.trim().parse::<f32>().ok()).unwrap_or(d); let k = m.pt(Vec3::new(g(ix[0], 0.0), g(ix[1], 0.0), g(ix[2], 0.0)), Vec3::Z, Vec2::ZERO); let p = &mut m.pts[k as usize]; p.c = Vec4::new(g(ex[0], 1.0), g(ex[1], 1.0), g(ex[2], 1.0), 1.0); p.size = g(ex[3], 1.0); lines.entry(ex[4].and_then(|i| r.get(i)).cloned().unwrap_or_default()).or_default().push(k); } if cx.m("as") == "line" { for v in lines.into_values() { if v.len() > 1 { m.line(v); } } } done(cx, m) }
fn from_image(cx: &mut Cx) -> Res { let t = cx.img(0).cloned().ok_or("connect an image")?; let (c, r) = (n_(cx, "cols", 1), n_(cx, "rows", 1)); cap(mul(&[c + 1, r + 1]))?; let px = cx.e.gpu.read(&t)?; let at = |u: f32, v: f32| { let x = ((u * t.w as f32) as usize).min(t.w as usize - 1); let y = (((1.0 - v) * t.h as f32) as usize).min(t.h as usize - 1); px[y * t.w as usize + x] }; let (h, w) = (cx.f("height"), cx.f("width")); let d = w * t.h as f32 / t.w as f32; let mut m = Mesh::default(); let flat = cx.m("plane") == "xz"; let lum = |c: [f32; 4]| { let l = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722; if l.is_finite() { l } else { 0.0 } };
    sheet(&mut m, c, r, |u, v| { let z = lum(at(u, v)) * h; if flat { (Vec3::new((u - 0.5) * w, z, (0.5 - v) * d), Vec3::Y) } else { (Vec3::new((u - 0.5) * w, (v - 0.5) * d, z), Vec3::Z) } }); if cx.b("color") { for p in m.pts.iter_mut() { let c = at(p.uv.x, p.uv.y); p.c = Vec4::new(c[0], c[1], c[2], 1.0); } } m.smooth(); if cx.b("points") { m.prims.clear(); } done(cx, m) }
const SCRIPT: &str = "# Return points and polygons. Points are (x, y, z) or (x, y, z, r, g, b).
# A third list, if given, holds open lines.
def mesh(points):
    pts = []
    polys = []
    for i in range(12):
        a = i / 12 * 6.28318
        pts.append((math.cos(a), math.sin(a), 0.3 * math.sin(a * 3 + absTime.seconds)))
    polys.append(list(range(12)))
    return pts, polys
";
fn o_script(cx: &mut Cx) -> Res {
    let ins: Vec<V> = cx.mesh(0).map(|m| m.pts.iter().take(100_000).map(|p| V::Tuple(std::rc::Rc::new(vec![V::Num(p.p.x as f64), V::Num(p.p.y as f64), V::Num(p.p.z as f64)]))).collect()).unwrap_or_default(); let id = cx.id; let r = cx.e.callback(id, "mesh", &[py::list(ins)])?.ok_or("define: def mesh(points): return points, polygons")?; let r = vlist(&r).filter(|r| !r.is_empty()).ok_or("mesh() must return points, polygons")?; let mut m = Mesh::default();
    for (i, p) in vlist(&r[0]).ok_or("points must be a list")?.iter().enumerate() { let v: Option<Vec<f32>> = vlist(p).and_then(|v| v.iter().map(vnum).collect()); let v = v.filter(|v| v.len() >= 3).ok_or_else(|| format!("point {i} needs three numbers"))?; let k = m.pt(Vec3::new(v[0], v[1], v[2]), Vec3::Z, Vec2::ZERO); if v.len() >= 6 { m.pts[k as usize].c = Vec4::new(v[3], v[4], v[5], 1.0); } } cap(m.pts.len())?; let n = m.pts.len() as f32;
    for (k, closed) in [(1, true), (2, false)] { let Some(l) = r.get(k).filter(|v| !matches!(v, V::None)) else { continue }; for (i, p) in vlist(l).ok_or("polygons must be a list")?.iter().enumerate() { let v: Option<Vec<f32>> = vlist(p).and_then(|v| v.iter().map(vnum).collect()); let v = v.ok_or_else(|| format!("polygon {i} must be a list of point numbers"))?; if v.iter().any(|x| *x < 0.0 || *x >= n) { return Err(format!("polygon {i} refers to a missing point")); } if v.len() > if closed { 2 } else { 1 } { m.prims.push(Prim { v: v.iter().map(|x| *x as u32).collect(), closed }); } } }
    m.smooth(); done(cx, m)
}

pub fn register(v: &mut Vec<OpDef>) {
    plumbing(v, M, ["null_mesh", "switch_mesh", "select_mesh", "in_mesh", "out_mesh"]);
    let d = |ty, g, h, f: CookFn| def(M, ty, g, h, f); let (g, m, c, s, k) = ("Generate", "Modify", "Combine", "Simulate", "Convert & Files");
    let at = |o: OpDef| o.vec("t", "Center", "xyz", &[0.0], -5.0, 5.0);
    v.extend([
        at(d("box", g, "A box, with optional divisions.", g_box).vec("size", "Size", "xyz", &[1.0], 0.0, 5.0).f("scale", "Uniform scale", 1.0, 0.0, 5.0).int("dx", "Divisions X", 1, 1, 50).int("dy", "Divisions Y", 1, 1, 50).int("dz", "Divisions Z", 1, 1, 50)),
        at(d("sphere", g, "A sphere from rows and columns, or from evenly sized triangles.", g_sphere).menu("kind", "Type", "uv ico").vec("rad", "Radius", "xyz", &[1.0], 0.0, 5.0).int("cols", "Columns", 32, 3, 200).int("rows", "Rows", 16, 2, 100).int("level", "Ico detail", 3, 0, 7)),
        at(d("grid", g, "A flat grid.", g_grid).vec("size", "Size", "xy", &[2.0], 0.0, 10.0).int("cols", "Columns", 10, 1, 200).int("rows", "Rows", 10, 1, 200).menu("plane", "Plane", "xy xz yz").menu("as", "Create", "polygons points rows")),
        at(d("torus", g, "A ring.", g_torus).f("radius", "Radius", 1.0, 0.0, 5.0).f("thick", "Thickness", 0.35, 0.0, 2.0).int("cols", "Columns", 48, 3, 200).int("rows", "Rows", 24, 3, 100).menu("axis", "Axis", "y x z")),
        at(d("tube", g, "A cylinder, cone or open pipe.", g_tube).f("bottom", "Bottom radius", 0.5, 0.0, 5.0).f("top", "Top radius", 0.5, 0.0, 5.0).f("height", "Height", 2.0, 0.0, 10.0).int("cols", "Columns", 32, 3, 200).int("rows", "Rows", 1, 1, 100).tog("caps", "Caps", true).menu("axis", "Axis", "y x z")),
        at(d("circle_mesh", g, "A disc, arc or ring outline.", g_circle).vec("rad", "Radius", "xy", &[1.0], 0.0, 5.0).int("divs", "Divisions", 40, 3, 200).f("arc", "Arc", 360.0, 0.0, 360.0).f("start", "Start angle", 0.0, -180.0, 180.0).menu("as", "Create", "polygon outline points")),
        at(d("rectangle_mesh", g, "A rectangle with optional round corners.", g_rect).vec("size", "Size", "xy", &[1.6, 1.0], 0.0, 5.0).f("round", "Corner radius", 0.0, 0.0, 1.0).int("divs", "Corner detail", 8, 1, 64).menu("as", "Create", "polygon outline")),
        d("line", g, "A straight line of points.", g_line).vec("a", "Start", "xyz", &[-1.0, 0.0, 0.0], -5.0, 5.0).vec("b", "End", "xyz", &[1.0, 0.0, 0.0], -5.0, 5.0).int("points", "Points", 20, 2, 1000).tog("connect", "Connected", true),
        at(d("superquad", g, "Blends between box, sphere, cylinder and diamond shapes.", g_super).vec("rad", "Radius", "xyz", &[1.0], 0.0, 5.0).f("ev", "Vertical shape", 0.3, 0.05, 4.0).f("eh", "Horizontal shape", 0.3, 0.05, 4.0).int("cols", "Columns", 48, 3, 200).int("rows", "Rows", 24, 2, 100)),
        d("helix", g, "A spiral line.", g_helix).f("r0", "Bottom radius", 0.7, 0.0, 5.0).f("r1", "Top radius", 0.7, 0.0, 5.0).f("height", "Height", 2.0, 0.0, 10.0).f("turns", "Turns", 5.0, 0.0, 30.0).int("points", "Points", 200, 2, 2000),
        at(d("platonic", g, "The five regular solids.", g_platonic).menu("kind", "Solid", "icosahedron dodecahedron octahedron cube tetrahedron").f("radius", "Radius", 1.0, 0.0, 5.0)),
        d("text_mesh", g, "Text as geometry, flat or solid.", g_text).str("text", "Text", "hello").f("size", "Size", 0.6, 0.0, 5.0).f("depth", "Depth", 0.15, 0.0, 2.0).menu("as", "Create", "filled outline").menu("align", "Align", "center left right").f("tracking", "Letter spacing", 0.0, -0.5, 1.0).f("leading", "Line spacing", 1.0, 0.5, 3.0).int("detail", "Curve detail", 5, 1, 32).file("font", "Font file"),
        d("metaballs", g, "Blobs that melt together. Points of the input become balls.", o_blobs).ins(0, 1).always().int("count", "Balls", 8, 1, 100).f("radius", "Radius", 0.8, 0.0, 3.0).f("spread", "Spread", 0.8, 0.0, 3.0).f("speed", "Speed", 0.6, 0.0, 4.0).f("level", "Threshold", 0.2, 0.01, 1.0).int("res", "Resolution", 32, 4, 128).f("seed", "Seed", 1.0, 0.0, 100.0),
        d("lsystem", g, "Grows plants and fractals from rewriting rules. F draws, + - & ^ / \\ turn, [ ] branch.", o_lsystem).menu("preset", "Preset", "fern bush tree dragon snowflake hilbert custom").str("axiom", "Axiom", "F").str("rules", "Rules", "F=F[+F]F[-F]F").f("angle", "Angle", 25.0, 0.0, 180.0).int("iterations", "Iterations", 4, 0, 12).f("step", "Step", 0.1, 0.0, 1.0).f("jitter", "Angle jitter", 0.0, 0.0, 45.0).f("taper", "Branch taper", 0.8, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).tog("fit", "Fit to view", true),

        d("transform_mesh", m, "Moves, rotates and scales.", o_transform).ins(1, 1).xf().vec("p", "Pivot", "xyz", &[0.0], -5.0, 5.0),
        d("noise_mesh", m, "Displaces points with animated noise.", o_noise).ins(1, 1).always().menu("mode", "Displace", "normal xyz").f("amp", "Amplitude", 0.3, 0.0, 2.0).f("period", "Period", 0.8, 0.01, 5.0).int("octaves", "Octaves", 2, 1, 8).f("gain", "Octave gain", 0.5, 0.0, 1.0).f("speed", "Speed", 0.3, 0.0, 4.0).vec("t", "Offset", "xyz", &[0.0], -5.0, 5.0).f("seed", "Seed", 1.0, 0.0, 100.0),
        d("facet", m, "Hard or soft shading, welding, and reversing.", o_facet).ins(1, 1).menu("mode", "Normals", "flat smooth weld keep").tog("reverse", "Reverse faces", false),
        d("subdivide", m, "Splits each face in four, rounding if wanted.", o_subdivide).ins(1, 1).int("levels", "Levels", 1, 0, 5).menu("mode", "Mode", "smooth linear"),
        d("extrude", m, "Gives faces thickness.", o_extrude).ins(1, 1).f("distance", "Distance", 0.3, -2.0, 2.0).f("inset", "Inset (separate faces)", 0.0, 0.0, 1.0).tog("each", "Separate faces", false).tog("back", "Close the back", true).menu("direction", "Direction", "normal vector").vec("d", "Vector", "xyz", &[0.0, 0.0, 1.0], -1.0, 1.0),
        d("revolve", m, "Spins a line around an axis.", o_revolve).ins(1, 1).menu("axis", "Axis", "y x z").f("angle", "Angle", 360.0, -360.0, 360.0).int("divs", "Divisions", 32, 3, 200).tog("reverse", "Reverse faces", false),
        d("sweep", m, "Runs a cross-section along a path. Without a second input it makes a round pipe.", o_sweep).ins(1, 2).f("radius", "Radius", 0.08, 0.0, 2.0).int("divs", "Pipe sides", 10, 3, 64).f("twist", "Twist", 0.0, -720.0, 720.0).f("taper", "End scale", 1.0, 0.0, 2.0).tog("caps", "Caps", true),
        d("twist", m, "Twists, bends, tapers or squashes along an axis.", o_twist).ins(1, 1).menu("kind", "Type", "twist bend taper squash").menu("axis", "Axis", "y x z").f("angle", "Angle", 90.0, -360.0, 360.0).f("strength", "Strength", 0.5, 0.0, 3.0),
        d("mirror_mesh", m, "Adds a mirrored copy.", o_mirror).ins(1, 1).menu("axis", "Axis", "x y z").f("origin", "Position", 0.0, -5.0, 5.0).tog("keep", "Keep original", true).tog("weld", "Weld seam", false),
        d("clip", m, "Cuts away everything on one side of a plane.", o_clip).ins(1, 1).vec("n", "Direction", "xyz", &[0.0, 1.0, 0.0], -1.0, 1.0).f("distance", "Distance", 0.0, -5.0, 5.0).tog("other", "Keep other side", false),
        d("delete", m, "Removes points or primitives by range, chance, region or expression.", o_delete).ins(1, 1).menu("what", "Remove", "points primitives").menu("by", "Chosen by", "range random box expression").int("start", "First", 0, 0, 1000).int("end", "Last", 0, 0, 1000).int("step", "Every", 1, 1, 20).f("amount", "Chance", 0.5, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).vec("c", "Box center", "xyz", &[0.0], -5.0, 5.0).vec("size", "Box size", "xyz", &[1.0], 0.0, 5.0).str("expr", "Expression", "i % 2 == 0").tog("keep", "Keep chosen instead", false),
        d("sort_mesh", m, "Reorders points and primitives.", o_sort).ins(1, 1).menu("by", "Sort by", "x y z distance random none").vec("o", "Distance from", "xyz", &[0.0], -5.0, 5.0).f("seed", "Seed", 1.0, 0.0, 100.0).tog("reverse", "Reverse", false),
        d("resample_mesh", m, "Spaces points evenly along lines and outlines.", o_resample).ins(1, 1).menu("by", "By", "count length").int("count", "Segments", 50, 1, 1000).f("length", "Segment length", 0.1, 0.001, 1.0),
        d("carve", m, "Keeps part of each line, to draw it on over time.", o_carve).ins(1, 1).f("start", "Start", 0.0, 0.0, 1.0).f("end", "End", 0.5, 0.0, 1.0),
        d("relax", m, "Smooths bumps by averaging neighbours.", o_relax).ins(1, 1).int("iterations", "Iterations", 5, 0, 50).f("strength", "Strength", 0.5, 0.0, 1.0).tog("pin", "Hold borders", true),
        d("uv_project", m, "Assigns texture coordinates.", o_uv).ins(1, 1).menu("mode", "Projection", "plane sphere cylinder box").menu("axis", "Plane axis", "z x y").vec("scale", "Scale", "xy", &[1.0], 0.0, 8.0).vec("off", "Offset", "xy", &[0.0], -1.0, 1.0),
        d("color_mesh", m, "Colours points.", o_color).ins(1, 1).menu("mode", "Mode", "constant gradient-x gradient-y gradient-z position normal random noise").color("a", "Color A", [1.0, 0.45, 0.3, 1.0]).color("b", "Color B", [0.25, 0.4, 0.9, 1.0]).f("seed", "Seed", 1.0, 0.0, 100.0).tog("multiply", "Multiply existing", false),
        d("point_expression", m, "Moves points by expressions. Available: i n x y z nx ny nz u v t.", o_point).ins(1, 1).always().str("px", "X", "x").str("py", "Y", "y + 0.2 * sin(x * 4 + t)").str("pz", "Z", "z").str("size", "Size", "").str("color", "Color (r, g, b)", "").tog("normals", "Recompute normals", true),

        d("merge_mesh", c, "Joins any number of meshes.", o_merge).ins(0, 16),
        d("copy", c, "Repeats input 1 on every point of input 2, or a number of times with a growing transform.", o_copy).ins(1, 2).int("count", "Copies", 5, 0, 100).xf().tog("align", "Align to normals", true).tog("bysize", "Scale by point size", true),
        d("skin", c, "Stretches a surface across lines or outlines.", o_skin).ins(1, 16).int("divs", "Points across", 40, 2, 500).tog("loop", "Close loop", false).tog("caps", "Caps", false).tog("reverse", "Reverse faces", false),
        d("scatter", c, "Sprinkles points evenly over a surface.", o_scatter).ins(1, 1).int("count", "Points", 500, 0, 10000).f("seed", "Seed", 1.0, 0.0, 100.0).f("smin", "Smallest size", 1.0, 0.0, 2.0).f("smax", "Largest size", 1.0, 0.0, 2.0),
        d("connect_near", c, "Draws lines between points close to each other.", o_near).ins(1, 1).f("distance", "Distance", 0.3, 0.0, 3.0).int("most", "Most per point", 6, 1, 64).tog("fade", "Fade with distance", false).tog("points", "Keep points", false),
        d("bounds", c, "The box around a mesh.", o_bounds).ins(1, 1).f("pad", "Padding", 0.0, 0.0, 1.0).tog("lines", "As lines", true),

        d("particles", s, "Emits moving points. Emits from the input's points when connected.", o_particles).ins(0, 1).always().f("birth", "Births per second", 300.0, 0.0, 5000.0).f("life", "Life (s)", 3.0, 0.0, 20.0).f("lifevar", "Life variation", 0.3, 0.0, 1.0).int("most", "Most particles", 10000, 0, 200000).f("seed", "Seed", 1.0, 0.0, 100.0).f("rate", "Time scale", 1.0, 0.0, 4.0).pulse("reset", "Reset").vec("t", "Emitter", "xyz", &[0.0], -5.0, 5.0).vec("size", "Emitter size", "xyz", &[0.2], 0.0, 5.0).vec("v", "Velocity", "xyz", &[0.0, 2.0, 0.0], -5.0, 5.0).f("spread", "Spread", 0.5, 0.0, 5.0).f("along", "Along normals", 0.0, -5.0, 5.0)
            .page("Forces").vec("g", "Gravity", "xyz", &[0.0, -1.5, 0.0], -10.0, 10.0).f("drag", "Drag", 0.2, 0.0, 5.0).vec("w", "Wind", "xyz", &[0.0], -5.0, 5.0).f("turb", "Turbulence", 0.5, 0.0, 5.0).f("tperiod", "Turbulence size", 0.8, 0.01, 5.0).tog("floor", "Floor", false).f("floory", "Floor height", -1.0, -5.0, 5.0).f("bounce", "Bounce", 0.5, 0.0, 1.0).page("Look").f("psize", "Size", 0.05, 0.0, 1.0).f("shrink", "Shrink with age", 0.5, 0.0, 1.0).color("a", "Birth color", [1.0, 0.85, 0.5, 1.0]).color("b", "Death color", [0.9, 0.2, 0.4, 0.0]),
        d("cloth", s, "Hangs a mesh like fabric, with wind.", o_cloth).ins(0, 1).always().menu("pins", "Pinned", "top corners left none").f("stiff", "Stiffness", 0.9, 0.0, 1.0).int("iterations", "Iterations", 12, 1, 60).f("damping", "Damping", 0.1, 0.0, 1.0).vec("g", "Gravity", "xyz", &[0.0, -4.0, 0.0], -10.0, 10.0).vec("w", "Wind", "xyz", &[0.0, 0.0, 1.0], -10.0, 10.0).f("gust", "Gusts", 1.0, 0.0, 4.0).tog("floor", "Floor", false).f("floory", "Floor height", -1.5, -5.0, 5.0).pulse("reset", "Reset"),
        d("trail_mesh", s, "Draws the recent path of every point.", o_trail).ins(1, 1).always().int("frames", "Length (frames)", 60, 2, 1000).tog("fade", "Fade out", true).pulse("reset", "Reset"),

        d("convert", k, "Turns polygons into lines, pipes, points or triangles.", o_convert).ins(1, 1).menu("to", "Into", "lines tubes points triangles fill border").f("radius", "Pipe radius", 0.02, 0.0, 0.5).int("divs", "Pipe sides", 6, 3, 32),
        d("signal_to_mesh", k, "Samples become points: channels tx ty tz, r g b, size.", from_signal).ins(1, 1).takes(Family::Signal).menu("as", "Create", "line points loop"),
        d("data_to_mesh", k, "Table rows become points: columns x y z, r g b, size, group.", from_data).ins(1, 1).takes(Family::Data).menu("as", "Create", "points line"),
        d("image_to_mesh", k, "Brightness becomes height.", from_image).ins(1, 1).takes(Family::Image).int("cols", "Columns", 100, 1, 500).int("rows", "Rows", 60, 1, 500).f("width", "Width", 3.0, 0.0, 10.0).f("height", "Height", 0.6, -3.0, 3.0).menu("plane", "Plane", "xz xy").tog("color", "Take color", true).tog("points", "Points only", false),
        d("script_mesh", k, "Builds geometry with a script.", o_script).ins(0, 1).always().text(SCRIPT),
        d("mesh_file_in", k, "Loads an OBJ or STL file.", file_in).file("file", "File").tog("fit", "Fit to view", true).pulse("reload", "Reload"),
        d("mesh_file_out", k, "Saves an OBJ file when pulsed.", file_out).ins(1, 1).active().file("file", "File").pulse("write", "Save"),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Engine, gpu::Gpu, graph::ROOT};
    fn check(m: &Mesh, n: &str) { for p in &m.prims { assert!(p.v.iter().all(|i| (*i as usize) < m.pts.len()), "{n}: index"); } for p in &m.pts { assert!(p.p.is_finite() && p.n.is_finite() && p.uv.is_finite() && p.c.is_finite(), "{n}: not finite"); } }
    /// Every edge must be shared by exactly two faces running opposite ways.
    fn closed(m: &Mesh, n: &str) { check(m, n); let w = weld(m); let mut e: HashMap<(u32, u32), i32> = HashMap::new(); for p in m.prims.iter().filter(|p| p.closed) { for i in 0..p.v.len() { let (a, b) = (w[p.v[i] as usize], w[p.v[(i + 1) % p.v.len()] as usize]); if a != b { *e.entry((a, b)).or_default() += 1; } } } for ((a, b), c) in &e { assert_eq!(e.get(&(*b, *a)), Some(c), "{n}: open or inconsistent edge"); } assert!(volume(m) > 0.0, "{n}: inside out"); }
    fn euler(m: &Mesh) -> i64 { let w = weld(m); let v: HashSet<u32> = m.prims.iter().flat_map(|p| p.v.iter().map(|i| w[*i as usize])).collect(); v.len() as i64 - edges(m, &w).len() as i64 + m.prims.len() as i64 }
    fn normals_agree(m: &Mesh, n: &str) { for p in m.prims.iter().filter(|p| p.closed) { let f = m.face_normal(p); for i in &p.v { assert!(f.dot(m.pts[*i as usize].n) > -1e-6, "{n}: normal points inward"); } } }
    #[test] fn solids() {
        for (n, m, x) in [("box", box_(Vec3::ONE, [2, 3, 4]), 2), ("sphere", sphere_uv(Vec3::new(1., 2., 1.), 12, 8), 2), ("ico", ico(2), 2), ("torus", torus(1.0, 0.3, 12, 8), 0), ("tube", tube(0.5, 0.3, 1.0, 9, 2, true), 2), ("cone", tube(0.5, 0.0, 1.0, 9, 2, true), 2)] { closed(&m, n); normals_agree(&m, n); assert_eq!(euler(&m), x, "{n}"); for p in &m.pts { assert!(p.uv.cmpge(Vec2::ZERO).all() && p.uv.cmple(Vec2::ONE).all(), "{n}: uv"); } }
        assert!((volume(&box_(Vec3::ONE, [1; 3])) - 1.0).abs() < 1e-4);
        for (k, f, c) in [("tetrahedron", 4, 3), ("cube", 6, 4), ("octahedron", 8, 3), ("dodecahedron", 12, 5), ("icosahedron", 20, 3)] { let m = platonic(k, 1.0); closed(&m, k); assert_eq!(m.prims.len(), f, "{k}"); assert!(m.prims.iter().all(|p| p.v.len() == c)); }
        let b = blobs(&[(Vec3::ZERO, 1.0), (Vec3::X * 0.7, 0.8)], 20, 0.2); closed(&b, "blobs"); assert_eq!(euler(&b), 2);
    }
    #[test] fn subdivision() { let m = box_(Vec3::ONE, [1; 3]); let s = subdivide(&m, true); closed(&s, "subdivide"); assert_eq!(s.prims.len(), 24); assert_eq!(weld(&s).iter().collect::<HashSet<_>>().len(), 26); assert!(volume(&s) < 1.0); let l = subdivide(&m, false); assert!((volume(&l) - 1.0).abs() < 1e-4); let s2 = subdivide(&s, true); assert_eq!((s2.prims.len(), euler(&s2)), (96, 2)); }
    #[test] fn extrusion_and_sweep() {
        let mut g = Mesh::default(); sheet(&mut g, 3, 2, |u, v| (Vec3::new(u, v, 0.0), Vec3::Z)); for d in [0.5, -0.5] { let e = extrude(&g, d, 0.0, false, true, None); closed(&e, "extrude"); assert!((volume(&e) - 0.5).abs() < 1e-3); } closed(&extrude(&g, 0.5, 0.3, true, true, None), "extrude each"); assert_eq!(extrude(&box_(Vec3::ONE, [1; 3]), 0.1, 0.0, false, true, None).prims.len(), 6);
        let mut l = Mesh::default(); let v = (0..20).map(|i| { let a = i as f32 * 0.4; l.pt(Vec3::new(a.sin(), a * 0.3, a.cos()), Vec3::Z, Vec2::ZERO) }).collect(); l.line(v); let o = Sweep { radius: 0.05, twist: 0.0, taper: 1.0, caps: true }; closed(&sweep(&l, &round_profile(8), &o).unwrap(), "sweep");
        let mut c = Mesh::default(); let v: Vec<u32> = (0..12).map(|i| { let a = i as f32 / 12.0 * TAU; c.pt(Vec3::new(a.cos(), a.sin(), 0.0), Vec3::Z, Vec2::ZERO) }).collect(); c.poly(&v); let r = sweep(&c, &round_profile(8), &o).unwrap(); closed(&r, "closed sweep"); assert_eq!(euler(&r), 0);
    }
    #[test] fn letters() {
        let f = ab_glyph::FontArc::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap(); let o = |depth, t: &str| text_mesh(t, &f, &TextOpt { size: 1.0, depth, steps: 5, align: "center", tracking: 0.0, leading: 1.0, outline: false });
        // The filled area must match the contours' own area, with holes subtracted.
        for ch in ["o", "8", "B", "A", "i", "%", "&", "@", "g", "é"] { let m = o(0.0, ch); check(&m, ch); let a: f32 = m.prims.iter().map(|p| m.face_normal(p).z * 0.5).sum(); use ab_glyph::Font; let ol = f.outline(f.glyph_id(ch.chars().next().unwrap())).unwrap(); let k = 1.0 / f.height_unscaled(); let want = contours(&ol, 5).iter().map(|c| area2(c)).sum::<f32>().abs() * 0.5 * k * k; assert!((a - want).abs() < want * 0.01, "{ch}: {a} vs {want}"); closed(&o(0.2, ch), ch); }
    }
    #[test] fn files() {
        let m = box_(Vec3::ONE, [2, 1, 1]); let r = parse_obj(&to_obj(&m)).unwrap(); assert_eq!((r.pts.len(), r.prims.len()), (m.pts.len(), m.prims.len())); closed(&r, "obj"); assert!((volume(&r) - 1.0).abs() < 1e-3);
        for bad in ["", "v 1 2", "v a b c", "f 1 2 3", "v 0 0 0\nf 1 2 9", "v 0 0 0\nf 0 0 0", "v 0 0 0\nf 1/ 1"] { assert!(parse_obj(bad).is_err(), "{bad:?}"); } assert!(parse_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1").is_ok());
        assert!(parse_stl(b"").is_err()); assert!(parse_stl(&[0xff; 90]).is_err()); assert!(parse_stl(b"solid x\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\n").is_ok()); let mut b = vec![0u8; 84 + 50]; b[80] = 1; assert!(parse_stl(&b).is_ok()); b.truncate(100); assert!(parse_stl(&b).is_err());
    }
    #[test] fn cutting() { let c = clip(&box_(Vec3::ONE, [2; 3]), Vec3::Y, 0.2); check(&c, "clip"); let (a, b) = c.bounds(); assert!((a.y - 0.2).abs() < 1e-5 && (b.y - 0.5).abs() < 1e-5); assert!(clip(&c, Vec3::Y, 9.0).pts.is_empty()); let mut m = sphere_uv(Vec3::ONE, 12, 8); relax(&mut m, 5, 0.5, true); check(&m, "relax"); assert!(volume(&m) < 4.0); }

    fn engine() -> Engine { Engine::new(Gpu::headless().expect("gpu")) }
    fn mesh_of(e: &mut Engine, i: u32) -> Option<Arc<Mesh>> { if let Out::Mesh(m) = e.cook(i) { Some(m) } else { None } }
    /// Cook every operator with its defaults, then with extreme numbers and awkward inputs.
    #[test] fn every_operator_cooks() {
        let mut e = engine(); let ops: Vec<&OpDef> = all().iter().filter(|o| o.family == M && o.in_family.is_none()).collect(); assert!(ops.len() >= 40);
        let mk = |e: &mut Engine, t: &str| e.g.create(ROOT, t, None, [0.0; 2]).unwrap(); let good = mk(&mut e, "sphere"); let line = mk(&mut e, "line"); let empty = mk(&mut e, "merge_mesh"); let bad = mk(&mut e, "script_mesh"); e.g.get_mut(bad).unwrap().text = "def mesh(p): return [(0,0,0),(0,0,0),(1e30,0,0),(float('nan'),1,2)], [[0,1,2],[0,0,0],[0,1,2,3]], [[0,1]]".into();
        let mut ids = vec![]; for o in &ops { let i = mk(&mut e, o.ty); if o.max_in > 0 { let _ = e.g.connect(good, 0, i, 0); if o.max_in > 1 { e.g.connect(line, 0, i, 1).unwrap(); } } ids.push((o, i)); }
        for _ in 0..3 { e.step(1.0 / 60.0); for (o, i) in &ids { let m = mesh_of(&mut e, *i); if !matches!(o.ty, "select_mesh" | "mesh_file_in" | "gltf_mesh" | "in_mesh") && !extra::PICKY.contains(&o.ty) { assert!(e.error(*i).is_none(), "{}: {:?}", o.ty, e.error(*i)); } if let Some(m) = m { check(&m, o.ty); } } e.finish(); }
        for src in [line, empty, bad] { for (o, i) in &ids { if o.max_in > 0 && *i != src { e.g.connect(src, 0, *i, 0).unwrap(); } } e.step(0.02); for (o, i) in &ids { if let Some(m) = mesh_of(&mut e, *i) { check(&m, o.ty); } } }
        // One parameter at a time, far outside its range: an error is fine, a panic or runaway is not.
        for (o, i) in &ids { if o.max_in > 0 { e.g.connect(good, 0, *i, 0).unwrap(); } for (k, p) in o.params.iter().enumerate() { let vals: Vec<Value> = match &p.kind { Kind::Menu(m) => m.iter().map(|m| Value::Str(m.clone())).collect(), Kind::Str | Kind::File | Kind::Op => vec![Value::Str("((".into()), Value::Str(String::new())], Kind::Pulse => continue, _ => vec![Value::Num(0.0), Value::Num(-1e6), Value::Num(1e9)] };
            for v in vals { e.g.get_mut(*i).unwrap().params[k].value = v.clone(); e.tick += 1; let t = std::time::Instant::now(); if let Some(m) = mesh_of(&mut e, *i) { check(&m, o.ty); } assert!(t.elapsed().as_secs_f32() < 6.0, "{} {} = {v:?} took {:?}", o.ty, p.name, t.elapsed()); } e.g.get_mut(*i).unwrap().params[k].value = p.default.clone(); } }
    }
    #[test] fn behaviours() {
        let mut e = engine(); let run = |e: &mut Engine, s: &str| e.run(ROOT, s).unwrap();
        run(&mut e, "b = root.create('box','b')\nc = root.create('copy','c', count=4)\nc.par.tx = 2\nc.connect(b)\nx = root.create('point_expression','x', px='i', py='n', pz='0')\nx.connect(root.create('line','l', points=5))\nd = root.create('delete','d', by='expression', expr='i % 2 == 0')\nd.connect(op('l'))\ns = root.create('scatter','s', count=300)\ns.connect(b)\np = root.create('particles','p')\nw = root.create('cloth','w')\nh = root.create('image_to_mesh','h', cols=4, rows=4)\nh.connect(root.create('constant_image','ci'))\nt = root.create('data_to_mesh','t')");
        let g = |e: &mut Engine, n: &str| { let i = e.g.resolve(ROOT, n).unwrap(); mesh_of(e, i).unwrap_or_else(|| panic!("{n}: {:?}", e.error(i))) };
        let c = g(&mut e, "c"); assert_eq!(c.prims.len(), 24); assert!((c.bounds().1.x - 6.5).abs() < 1e-4); let x = g(&mut e, "x"); assert_eq!(x.pts[3].p, Vec3::new(3.0, 5.0, 0.0)); assert_eq!(g(&mut e, "d").pts.len(), 2);
        let s = g(&mut e, "s"); assert_eq!(s.pts.len(), 300); assert!(s.pts.iter().all(|p| (p.p.abs().max_element() - 0.5).abs() < 1e-4)); let h = g(&mut e, "h"); assert!((h.bounds().1.y - 0.6).abs() < 0.01);
        for _ in 0..60 { e.step(1.0 / 60.0); g(&mut e, "p"); g(&mut e, "w"); e.finish(); } let a = g(&mut e, "p"); assert!(a.pts.len() > 250 && a.pts.len() <= 310, "{}", a.pts.len()); let w = g(&mut e, "w"); assert!((w.bounds().1.y - 1.0).abs() < 1e-3); assert!(w.bounds().1.z > 0.05, "wind moves the cloth"); assert!(w.pts.iter().all(|p| p.p.length() < 4.0));
        let pi = e.g.resolve(ROOT, "p").unwrap(); e.pulse(pi, "reset"); for _ in 0..60 { e.step(1.0 / 60.0); g(&mut e, "p"); } let b = g(&mut e, "p"); assert_eq!(a.pts.len(), b.pts.len()); assert!(a.pts.iter().zip(&b.pts).all(|(p, q)| p.p.distance(q.p) < 1e-3), "same seed, same motion");
    }
    #[test] fn uses_every_point() {
        for ty in ["sphere", "box", "torus", "tube", "superquad", "circle_mesh", "rectangle_mesh", "platonic"] { let mut e = engine(); e.run(ROOT, &format!("op('/').create('{ty}', 'x')")).unwrap(); let id = e.g.resolve(ROOT, "/x").unwrap(); e.step(0.016); let Out::Mesh(m) = e.output(id, 0) else { panic!("{ty}: {:?}", e.error(id)) }; let mut c = (*m).clone(); c.compact(); assert_eq!(c.pts.len(), m.pts.len(), "{ty} has loose points, drawn as dots"); }
    }
}
