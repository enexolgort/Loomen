//! Grown and built shapes: roots, shells, coral, crystals, cells, mazes, chains and knitting.
use super::*;
mod living;
mod built;

pub fn register(v: &mut Vec<OpDef>) { living::register(v); built::register(v); }

/// A generator in the usual group.
fn maker(ty: &'static str, h: &'static str, f: CookFn) -> OpDef { def(M, ty, "Generate", h, f) }
fn middle(o: OpDef) -> OpDef { o.vec("t", "Center", "xyz", &[0.0], -5.0, 5.0) }
/// Scale and move so that the longest side is `s` and the middle is the origin.
fn fit(m: &mut Mesh, s: f32) { let (a, b) = m.bounds(); let k = s / (b - a).max_element().max(1e-9); let c = (a + b) * 0.5; for p in m.pts.iter_mut() { p.p = (p.p - c) * k; } }
/// A round pipe along a path, with its own thickness and color at every step. Closed at the ends, or into a loop.
fn pipe(m: &mut Mesh, q: &[Vec3], ring: bool, sides: usize, r: impl Fn(usize) -> f32, c: impl Fn(usize) -> Vec4) {
    let n = q.len(); if n < 2 { return; } let rows = if ring { n + 1 } else { n }; let k0 = m.pts.len();
    let tan = |i: usize| (if ring { q[(i + 1) % n] - q[(i + n - 1) % n] } else { q[(i + 1).min(n - 1)] - q[i.saturating_sub(1)] }).normalize_or_zero();
    let mut t0 = tan(0).normalize_or(Vec3::Z); let mut x = t0.any_orthonormal_vector(); let mut fr = Vec::with_capacity(rows);
    for i in 0..rows { let t = tan(i % n).normalize_or(t0); if t.dot(t0) > -0.9999 { x = Quat::from_rotation_arc(t0, t) * x; } x = (x - t * x.dot(t)).normalize_or(t.any_orthonormal_vector()); fr.push((x, t.cross(x), t)); t0 = t; }
    // Spread the leftover roll so that loops meet cleanly.
    let roll = if ring { let (a, b) = (fr[0], fr[rows - 1]); a.0.dot(b.1).atan2(a.0.dot(b.0)) } else { 0.0 }; let w = sides + 1;
    for (i, (x, y, _)) in fr.iter().enumerate() { let j = i % n; let v = i as f32 / (rows - 1) as f32; for s in 0..w { let a = (s % sides) as f32 / sides as f32 * TAU + roll * v; let d = *x * a.cos() + *y * a.sin(); let p = if i == n { m.pts[k0 + s].p } else { q[j] + d * r(j) }; let k = m.pt(p, d, Vec2::new(s as f32 / sides as f32, v)) as usize; m.pts[k].c = c(j); } }
    for i in 0..rows - 1 { for s in 0..sides { let a = (k0 + i * w + s) as u32; let w = w as u32; face(m, &[a, a + 1, a + w + 1, a + w]); } }
    if !ring { for (i, s) in [(0, -1.0), (n - 1, 1.0)] { let e: Vec<Vec3> = (0..sides).map(|s| m.pts[k0 + i * w + s].p).collect(); let k = m.pts.len(); cap_face(m, &e, fr[i].2 * s, |i| disc_uv(i, sides)); for p in &mut m.pts[k..] { p.c = c(i); } } }
}

#[cfg(test)] mod tests {
    use super::{testing::*, *};
    use crate::graph::ROOT;
    const NEW: [&str; 10] = ["roots", "seashell", "supershape", "coral", "strange_surface", "voronoi_mesh", "crystal", "maze", "chain", "knit"];
    #[test] fn pipes() {
        let q: Vec<Vec3> = (0..30).map(|i| { let a = i as f32 / 30.0 * TAU; Vec3::new(a.cos(), a.sin(), (a * 2.0).sin() * 0.4) }).collect();
        for ring in [true, false] { let mut m = Mesh::default(); pipe(&mut m, &q, ring, 8, |_| 0.1, |_| Vec4::ONE); closed(&m, "pipe"); normals_agree(&m, "pipe"); assert_eq!(euler(&m), if ring { 0 } else { 2 }); }
    }
    /// Every number at both ends of its slider and far beyond, and every menu choice: quick, finite, no panic.
    #[test] fn extremes() {
        let mut e = engine(); let mut defs = vec![]; register(&mut defs); assert_eq!(defs.iter().map(|d| d.ty).collect::<HashSet<_>>(), NEW.into_iter().collect());
        for d in &defs {
            for p in &d.params { let vals: Vec<Value> = match &p.kind { Kind::Float { min, max } => [*min, *max, -1e6, 1e6].map(|x| Value::Num(x as f64)).to_vec(), Kind::Int { min, max } => [*min, *max, -100_000, i32::MAX].map(|x| Value::Num(x as f64)).to_vec(), Kind::Menu(m) => m.iter().map(|s| Value::Str(s.clone())).collect(), Kind::Toggle => vec![Value::Num(0.0), Value::Num(1.0)], _ => vec![] };
                for (k, v) in vals.into_iter().enumerate() {
                    let i = e.g.create(ROOT, d.ty, None, [0.0; 2]).unwrap(); let s = format!("{} {} = {}", d.ty, p.name, v.text()); e.g.get_mut(i).unwrap().set(&p.name, v); e.tick += 1; let t = std::time::Instant::now(); let o = e.cook(i); assert!(t.elapsed().as_secs_f32() < 4.0, "{s}: {:?}", t.elapsed());
                    match o { Out::Mesh(m) => { check(&m, &s); assert!(m.pts.iter().all(|p| (p.n.length() - 1.0).abs() < 1e-2), "{s}: normal length"); } _ => assert!(e.error(i).is_some_and(|x| !x.is_empty()), "{s}") } if k < 2 { assert!(e.error(i).is_none(), "{s}: {:?}", e.error(i)); }
                    e.g.delete(i);
                } }
        }
    }
    #[test] fn repeatable_and_seeded() {
        for ty in ["roots", "coral", "voronoi_mesh", "crystal", "maze"] {
            let mut e = engine(); run(&mut e, &format!("add('{ty}', 'a')\nadd('{ty}', 'b')\nc = add('{ty}', 'c')\nc.seed = 5")); for _ in 0..30 { e.step(1.0 / 60.0); }
            let [a, b, c] = ["a", "b", "c"].map(|n| get(&mut e, n).pts.iter().map(|p| p.p).collect::<Vec<_>>()); assert!(a == b, "{ty} differs between two runs"); assert!(a != c, "{ty} ignores the seed");
        }
    }
    #[test] fn texture_coordinates() { let mut e = engine(); for ty in NEW { run(&mut e, &format!("add('{ty}', 'x_{ty}')")); let m = get(&mut e, &format!("x_{ty}")); assert!(m.pts.iter().all(|p| p.uv.cmpge(Vec2::splat(-1e-4)).all() && p.uv.cmple(Vec2::splat(1.0001)).all()), "{ty}: uv"); let mut c = (*m).clone(); c.compact(); assert_eq!(c.pts.len(), m.pts.len(), "{ty} has loose points, drawn as dots"); let (a, b) = m.bounds(); assert!((b - a).max_element() > 0.8 && (b - a).max_element() < 4.5, "{ty}: size {}", b - a); } }
}
