//! Things that are built: famous surfaces, cells, crystals, mazes, chains and knitting.
use super::*;

// ---------- famous surfaces ----------
/// Position on a surface for u and v from 0 to 1. `k` is the number of twists, `mix` morphs the catenoid.
fn famous(kind: &str, u: f64, v: f64, k: f64, mix: f64) -> DVec3 {
    use std::f64::consts::{PI, TAU};
    match kind {
        "klein_bottle" => {
            let (a, b) = (u * PI, v * TAU); let ((s, c), (sv, cv)) = (a.sin_cos(), b.sin_cos()); let p = |n: i32| c.powi(n);
            DVec3::new(-2.0 / 15.0 * c * (3.0 * cv - 30.0 * s + 90.0 * p(4) * s - 60.0 * p(6) * s + 5.0 * c * cv * s), 1.0 / 15.0 * s * (3.0 * cv - 3.0 * p(2) * cv - 48.0 * p(4) * cv + 48.0 * p(6) * cv - 60.0 * s + 5.0 * c * cv * s - 5.0 * p(3) * cv * s - 80.0 * p(5) * cv * s + 80.0 * p(7) * cv * s), 2.0 / 15.0 * (3.0 + 5.0 * c * s) * sv)
        }
        "klein_eight" => { let (a, b) = (u * TAU, v * TAU); let (s, c) = (a * k * 0.5).sin_cos(); let r = 2.0 + c * b.sin() - s * (2.0 * b).sin(); DVec3::new(r * a.cos(), s * b.sin() + c * (2.0 * b).sin(), r * a.sin()) }
        "boy" => {
            // A complex number inside the unit circle maps to the surface.
            let (r, a) = (v, u * TAU); let z = |n: i32| (r.powi(n) * (a * n as f64).cos(), r.powi(n) * (a * n as f64).sin()); let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0); let q = 5f64.sqrt(); let (z1, z3, z5, z6) = (z(1), z(3), z(5), z(6));
            let d = (z6.0 + q * z3.0 - 1.0, z6.1 + q * z3.1); let l = (d.0 * d.0 + d.1 * d.1).max(1e-12); let inv = (d.0 / l, -d.1 / l); let g = DVec3::new(-1.5 * mul((z1.0 - z5.0, z1.1 - z5.1), inv).1, mul((1.0 + z6.0, z6.1), inv).1 - 0.5, -1.5 * mul((z1.0 + z5.0, z1.1 + z5.1), inv).0); g / g.length_squared().max(1e-12)
        }
        "enneper" => { let (r, a) = (v * 1.3, u * TAU); let n = k + 1.0; let m = 2.0 * k + 1.0; DVec3::new(r * a.cos() - r.powf(m) / m * (m * a).cos(), 2.0 / n * r.powf(n) * (n * a).cos(), r * a.sin() + r.powf(m) / m * (m * a).sin()) }
        "catenoid" => { let (a, b) = ((u - 0.5) * TAU * if mix > 0.0 { k.max(1.0) } else { 1.0 }, (v - 0.5) * 3.0); let (s, c) = (mix * PI * 0.5).sin_cos(); DVec3::new(c * b.cosh() * a.cos() + s * b.sinh() * a.sin(), c * b + s * a, c * b.cosh() * a.sin() - s * b.sinh() * a.cos()) }
        "dini" => { let (a, b) = (u * TAU * (k + 1.0), 0.03 + v * 1.9); DVec3::new(a.cos() * b.sin(), b.cos() + (b * 0.5).tan().ln() + 0.2 * a, a.sin() * b.sin()) }
        "breather" => {
            // With 3/5 the surface closes after five turns.
            let (g, w) = (0.8f64, 0.6f64); let (a, b) = ((u - 0.5) * 11.0, (v - 0.5) * TAU * 5.0); let (ch, sh) = ((g * a).cosh(), (g * a).sinh()); let (s, c) = (w * b).sin_cos(); let d = g * ((w * ch).powi(2) + (g * s).powi(2)); let e = 2.0 * w * ch / d;
            DVec3::new(-a + 2.0 * w * w * ch * sh / d, e * (-w * b.cos() * c - b.sin() * s), e * (-w * b.sin() * c + b.cos() * s))
        }
        _ => { let (a, w) = (u * TAU, (v - 0.5) * 0.9); let (s, c) = (a * k * 0.5).sin_cos(); DVec3::new((1.0 + w * c) * a.sin(), w * s, (1.0 + w * c) * a.cos()) }
    }
}
fn strange(kind: &str, k: f64, mix: f64, part: f64, nu: usize, nv: usize) -> Mesh {
    let f = |u: f64, v: f64| famous(kind, u, v, k, mix);
    // Slopes measured right at the point: a one-sided surface has no single outside, so shared normals would cancel out.
    let nrm = |u: f64, v: f64| { let e = 1e-5; (f(u + e, v) - f(u - e, v)).cross(f(u, v + e) - f(u, v - e)) };
    let mut m = Mesh::default(); sheet(&mut m, nu, nv, |x, y| { let (u, v) = (x as f64 * part, y as f64); let mut n = nrm(u, v); if n.length() < 1e-13 { n = nrm(u, v + (0.5 - v) * 0.004); } let p = f(u, v); (p.as_vec3(), n.normalize_or(DVec3::Y).as_vec3()) }); for p in m.pts.iter_mut() { p.uv.x *= part as f32; } m
}
fn g_strange(cx: &mut Cx) -> Res {
    let kind = cx.m("kind"); let (c, r) = (n_(cx, "cols", 3), n_(cx, "rows", 1).saturating_mul(if kind == "breather" { 4 } else { 1 })); cap(mul(&[c + 1, r + 1]))?; let k = cx.i("twists").clamp(0, 60) as f64; let k = if kind == "enneper" { k.clamp(1.0, 12.0) } else { k }; let mix = cx.f("mix").clamp(0.0, 1.0) as f64; let part = cx.f("part").clamp(0.0, 1.0) as f64; if part == 0.0 { return done(cx, Mesh::default()); }
    // The full surface sets the size, so that it does not swell while it unrolls.
    let (lo, hi) = (0..=80).flat_map(|i| (0..=40).map(move |j| (i as f64 / 80.0, j as f64 / 40.0))).map(|(u, v)| famous(kind, u, v, k, mix)).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p))); let s = cx.f("size") / ((hi - lo).max_element() as f32).max(1e-9); let mid = ((lo + hi) * 0.5).as_vec3();
    let mut m = strange(kind, k, mix, part, c, r); let (a, b) = (cx.color("low"), cx.color("high")); for p in m.pts.iter_mut() { p.p = (p.p - mid) * s; p.c = a.lerp(b, (p.uv.x * TAU).cos() * -0.5 + 0.5); } if s < 0.0 { flip(&mut m); } m.compact(); offset(cx, &mut m); done(cx, m)
}

// ---------- cells ----------
/// The part of a convex outline with n·p <= d.
fn trim(p: &[Vec2], n: Vec2, d: f32) -> Vec<Vec2> { let mut o = Vec::with_capacity(p.len() + 1); for i in 0..p.len() { let (a, b) = (p[i], p[(i + 1) % p.len()]); let (x, y) = (n.dot(a) - d, n.dot(b) - d); if x <= 0.0 { o.push(a); } if (x < 0.0 && y > 0.0) || (x > 0.0 && y < 0.0) { o.push(a + (b - a) * (x / (x - y))); } } o }
/// Convex outline moved inwards by `r`.
fn shrink(p: &[Vec2], r: f32) -> Vec<Vec2> { let mut o = p.to_vec(); for i in 0..p.len() { let (a, b) = (p[i], p[(i + 1) % p.len()]); let e = (b - a).normalize_or_zero(); if e == Vec2::ZERO { continue; } let n = Vec2::new(e.y, -e.x); o = trim(&o, n, n.dot(a) - r); } o.dedup_by(|a, b| a.distance(*b) < 1e-5); while o.len() > 1 && o[0].distance(o[o.len() - 1]) < 1e-5 { o.pop(); } o }
/// The region around every site that is closer to it than to any other. Outlines run counterclockwise.
fn cells(s: &[Vec2], frame: &[Vec2]) -> Vec<Vec<Vec2>> {
    let n = s.len(); if n == 0 { return vec![]; } let (lo, hi) = s.iter().chain(frame).fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p))); let e = (hi - lo).max(Vec2::splat(1e-6)); let g = (e.x * e.y / n as f32).sqrt().max(e.max_element() / 400.0) * 1.2; let (w, h) = ((e.x / g) as i32 + 1, (e.y / g) as i32 + 1);
    let at = |p: Vec2| { let q = (p - lo) / g; ((q.x as i32).clamp(0, w - 1), (q.y as i32).clamp(0, h - 1)) }; let mut b: Vec<Vec<u32>> = vec![vec![]; (w * h) as usize]; for (i, p) in s.iter().enumerate() { let c = at(*p); b[(c.1 * w + c.0) as usize].push(i as u32); }
    (0..n).map(|i| { let p = s[i]; let c = at(p); let mut o = frame.to_vec();
        for r in 0..w.max(h) {
            // Rings of buckets outwards, until nothing further away can still cut.
            let far = o.iter().map(|q| q.distance(p)).fold(0.0, f32::max); if o.len() < 3 || (r - 1) as f32 * g > far * 2.0 { break; }
            for y in (c.1 - r).max(0)..=(c.1 + r).min(h - 1) { let edge = (y - c.1).abs() == r; let mut x = c.0 - r; while x <= c.0 + r { if x >= 0 && x < w { for j in &b[(y * w + x) as usize] { let q = s[*j as usize]; let d = q - p; let l = d.length(); if *j as usize == i { continue; } if l < 1e-6 { if (*j as usize) < i { o.clear(); } continue; } if l < far * 2.0 { let k = d / l; o = trim(&o, k, k.dot((p + q) * 0.5)); } } } x += if edge { 1 } else { (r * 2).max(1) }; } }
        } if o.len() < 3 || area2(&o) < 1e-9 { o.clear(); } o }).collect()
}
fn middle_of(p: &[Vec2]) -> Vec2 { let a = area2(p); if a.abs() < 1e-12 { return p.iter().sum::<Vec2>() / p.len().max(1) as f32; } let o = p[0]; (0..p.len()).map(|i| { let (x, y) = (p[i] - o, p[(i + 1) % p.len()] - o); (x + y) * x.perp_dot(y) }).sum::<Vec2>() / (3.0 * a) + o }
/// Outline of a convex polygon grown by a disc of radius `r`: positions as (corner, direction), so that other radii reuse them.
fn rounded(p: &[Vec2], k: usize) -> Vec<(Vec2, Vec2)> { let n = p.len(); let nn = |i: usize| { let e = (p[(i + 1) % n] - p[i % n]).normalize_or_zero(); Vec2::new(e.y, -e.x) }; let mut o = vec![]; for i in 0..n { let (a, b) = (nn(i + n - 1), nn(i)); let t = a.perp_dot(b).atan2(a.dot(b)); for j in 0..=k { let d = if j == 0 { a } else if j == k { b } else { Vec2::from_angle(t * j as f32 / k as f32).rotate(a) }; o.push((p[i], d)); } } o }
fn g_cells(cx: &mut Cx) -> Res {
    let half = Vec2::new(cx.f("sizex"), cx.f("sizey")).abs().clamp(Vec2::splat(1e-3), Vec2::splat(1e5)) * 0.5; let (seed, n) = (cx.f("seed"), n_(cx, "count", 1).min(5000)); let disc = cx.m("frame") == "disc"; let how = cx.m("as").to_string(); let honey = cx.m("kind") == "honeycomb";
    let frame: Vec<Vec2> = if disc { ring(96, |a| Vec2::from_angle(a) * half) } else { vec![-half, Vec2::new(half.x, -half.y), half, Vec2::new(-half.x, half.y)] };
    let mut s: Vec<Vec2> = if let Some(m) = cx.mesh(0) { places(m, 5000) } else if honey {
        let w = (half.x * half.y * 4.0 / n as f32 * 2.0 / 3f32.sqrt()).sqrt().max(half.max_element() / 200.0); let h = w * 3f32.sqrt() * 0.5; let (a, b) = ((half.x / w) as i32 + 2, (half.y / h) as i32 + 2); (-b..=b).flat_map(|y| (-a..=a).map(move |x| Vec2::new((x as f32 + if y & 1 == 0 { 0.0 } else { 0.5 }) * w, y as f32 * h))).filter(|p| p.abs().cmple(half + w * 0.4).all()).collect()
    } else { (0..n).map(|i| Vec2::new(rnd(seed, i, 0), rnd(seed, i, 1)) * 2.0 - 1.0).map(|p| if disc { let r = (p.x * 0.5 + 0.5).sqrt(); Vec2::from_angle(p.y * PI) * r * half } else { p * half }).collect() };
    let flow = cx.f("flow") * TAU; let gap0 = (half.x * half.y * 4.0 / s.len().max(1) as f32).sqrt(); let mut c = cells(&s, &frame);
    if !honey { for _ in 0..n_(cx, "even", 0).min(30) { for (p, c) in s.iter_mut().zip(&c) { if c.len() > 2 { *p = middle_of(c); } } c = cells(&s, &frame); } }
    let drift = cx.f("drift").clamp(0.0, 5.0); if drift > 0.0 { for (i, p) in s.iter_mut().enumerate() { *p += Vec2::from_angle(flow + rnd(seed, i, 5) * TAU) * drift * gap0 * 0.4; } c = cells(&s, &frame); }
    let (gap, round, soft, depth, vary) = (cx.f("gap").max(0.0) * 0.5, cx.f("round").clamp(0.0, 1.0), cx.f("soft").clamp(0.0, 1.0), cx.f("depth").abs(), cx.f("vary").clamp(0.0, 1.0)); let (lo, hi) = (cx.color("low"), cx.color("high")); let mut m = Mesh::default(); let mut shown = 0;
    let uv = |p: Vec2| ((p / half) * 0.5 + 0.5).clamp(Vec2::ZERO, Vec2::ONE);
    for (i, c) in c.iter().enumerate() {
        if c.len() < 3 { continue; } let c = shrink(c, gap); if c.len() < 3 || area2(&c) < 1e-8 { continue; } let mid = middle_of(&c); let wide = (0..c.len()).map(|i| { let (a, b) = (c[i], c[(i + 1) % c.len()]); (b - a).normalize_or_zero().perp_dot(mid - a) }).fold(f32::MAX, f32::min).max(0.0);
        let mut r = wide * round * 0.98; let mut q = if r > 1e-5 { shrink(&c, r) } else { c.clone() }; if q.len() < 3 { r = 0.0; q = c; } if q.len() < 3 { continue; } shown += 1;
        let col = lo.lerp(hi, rnd(seed, i, 8)); let at = m.pts.len(); let k = if r > 0.0 { 6 } else { 1 }; let o = rounded(&q, k); let l = o.len();
        if how == "solid" && depth > 0.0 {
            let top = depth * (1.0 - vary * rnd(seed, i, 6)) - depth * 0.5; let b = (r * soft).min((top + depth * 0.5) * 0.9); let steps = if b > 1e-5 { 4 } else { 0 }; let mut rows = vec![(r, -depth * 0.5, 0.0)]; for s in 0..=steps { let a = s as f32 / steps.max(1) as f32 * PI * 0.5; rows.push((r - b * (1.0 - a.cos()), top - b + b * a.sin(), a)); } if rows[1].1 - rows[0].1 < 1e-5 { continue; }
            for (r, z, a) in &rows { for j in 0..=l { let (p, d) = o[j % l]; let p = p + d * *r; m.pt(p.extend(*z), (d * a.cos()).extend(a.sin()), uv(p)); } }
            let w = l as u32 + 1; for y in 0..rows.len() as u32 - 1 { for x in 0..l as u32 { let a = at as u32 + y * w + x; face(&mut m, &[a, a + 1, a + w + 1, a + w]); } }
            for (row, n) in [(0, Vec3::NEG_Z), (rows.len() - 1, Vec3::Z)] { let e: Vec<Vec3> = (0..l).map(|j| m.pts[at + row * (l + 1) + j].p).collect(); cap_face(&mut m, &e, n, |j| uv(e[j].truncate())); }
        } else { let mut v: Vec<u32> = o.iter().map(|(p, d)| *p + *d * r).map(|p| m.pt(p.extend(0.0), Vec3::Z, uv(p))).collect(); if how == "lines" { v.dedup_by(|a, b| key(m.pts[*a as usize].p) == key(m.pts[*b as usize].p)); v.push(v[0]); m.line(v); } else { face(&mut m, &v); } }
        for p in &mut m.pts[at..] { p.c = col; } cap(m.pts.len())?;
    }
    m.compact(); offset(cx, &mut m); let r = done(cx, m); note(cx, r, &format!("{shown} cells"))
}
fn ring(n: usize, f: impl Fn(f32) -> Vec2) -> Vec<Vec2> { (0..n).map(|i| f(i as f32 / n as f32 * TAU)).collect() }
fn places(m: &Mesh, most: usize) -> Vec<Vec2> { let k = m.pts.len().div_ceil(most).max(1); m.pts.iter().step_by(k).map(|p| p.p.truncate()).filter(|p| p.is_finite()).collect() }

// ---------- crystals ----------
struct Gem { sides: usize, r: f32, len: f32, tip: f32, rough: f32, both: bool }
/// A solid bounded by planes, standing on the origin along +Z. Its faces are flat because each one is cut out of its plane.
fn gem(o: &Gem, seed: f32, i: usize) -> Vec<(Vec<Vec3>, Vec3)> {
    let (r, l) = (o.r as f64, o.len as f64); let tip = (o.tip as f64 * l).clamp(l * 1e-3, l * if o.both { 0.49 } else { 0.95 }); let mut pl: Vec<(DVec3, f64)> = vec![]; let j = |k| rnd(seed, i, k) as f64 * o.rough as f64;
    for s in 0..o.sides { let a = (s as f64 + (j(20 + s) - o.rough as f64 * 0.5) * 0.5) / o.sides as f64 * std::f64::consts::TAU; let d = DVec3::new(a.cos(), a.sin(), 0.0); pl.push((d, r * (1.0 - 0.45 * j(40 + s)))); let n = (d * tip + DVec3::Z * r).normalize(); pl.push((n, n.z * (l - tip * 0.6 * j(60 + s)))); if o.both { let n = (d * tip - DVec3::Z * r).normalize(); pl.push((n, -n.z * tip * 0.6 * j(80 + s))); } }
    if !o.both { pl.push((DVec3::NEG_Z, 0.0)); } let big = (r + l) * 8.0; let mut w = Welder::new((r + l) * 2e-5); let mut out = vec![];
    for (a, (n, d)) in pl.iter().enumerate() {
        let x = n.any_orthonormal_vector() * big; let y = n.cross(x); let c = *n * *d; let mut p = vec![c - x - y, c + x - y, c + x + y, c - x + y];
        for (b, (m, e)) in pl.iter().enumerate() { if a == b { continue; } if n.dot(*m) > 1.0 - 1e-9 { if *e < *d || (*e == *d && b < a) { p.clear(); } continue; } let mut q = Vec::with_capacity(p.len() + 1); for i in 0..p.len() { let (s, t) = (p[i], p[(i + 1) % p.len()]); let (u, v) = (m.dot(s) - e, m.dot(t) - e); if u <= 0.0 { q.push(s); } if (u < 0.0 && v > 0.0) || (u > 0.0 && v < 0.0) { q.push(s + (t - s) * (u / (u - v))); } } p = q; if p.len() < 3 { break; } }
        let mut v: Vec<u32> = p.iter().map(|p| w.get(*p)).collect(); v.dedup(); while v.len() > 1 && v[0] == v[v.len() - 1] { v.pop(); } if v.len() > 2 { out.push((v.iter().map(|i| w.p[*i as usize].as_vec3()).collect(), n.as_vec3())); }
    } out
}
fn g_crystal(cx: &mut Cx) -> Res {
    let seed = cx.f("seed"); let (len, thick, vary, spread) = (cx.f("length").abs().clamp(1e-3, 1e5), cx.f("thick").abs().clamp(1e-3, 1e5), cx.f("vary").clamp(0.0, 0.95), cx.f("spread").clamp(0.0, 180.0).to_radians()); let (sides, tip, rough, both) = (n_(cx, "sides", 3).min(16), cx.f("tip").clamp(0.01, 0.95), cx.f("rough").clamp(0.0, 1.0), cx.b("both")); let (lo, hi) = (cx.color("low"), cx.color("high"));
    // Place, direction and size of each crystal: on the points of the input, else fanned out from the middle.
    let spots: Vec<(Vec3, Vec3, f32)> = match cx.mesh(0) { Some(m) => { if m.pts.len() > 20_000 { return Err("at most 20000 points can carry crystals; use fewer".into()); } m.pts.iter().filter(|p| p.p.is_finite()).enumerate().map(|(i, p)| { let q = Vec3::new(rnd(seed, i, 1), rnd(seed, i, 2), rnd(seed, i, 3)) * 2.0 - 1.0; (p.p, (p.n.normalize_or(Vec3::Y) + q * spread / PI).normalize_or(Vec3::Y), p.size.abs().min(1e3)) }).collect() }
        None => { let n = n_(cx, "count", 0).min(5000); (0..n).map(|i| { let k = (i as f32 + 0.35 * rnd(seed, i, 1)) / n as f32; let a = i as f32 * 2.39996 + rnd(seed, i, 2) * 0.8; let t = k.sqrt() * spread; let d = Vec3::new(t.sin() * a.cos(), t.cos(), t.sin() * a.sin()); (Vec3::new(d.x, 0.0, d.z) * thick * k.sqrt() * (n as f32).sqrt() * 0.45, d, 1.0 - 0.45 * k) }).collect() } };
    cap(mul(&[spots.len(), sides * 18]))?; let mut m = Mesh::default();
    for (i, (p, d, s)) in spots.iter().enumerate() {
        let f = |k| 1.0 - vary * rnd(seed, i, k); let l = len * s * f(4); let g = Gem { sides, r: (thick * s * f(5)).max(1e-5), len: l.max(1e-5), tip, rough, both }; let turn = Quat::from_rotation_arc(Vec3::Z, *d) * Quat::from_rotation_z(rnd(seed, i, 6) * TAU);
        for (v, n) in gem(&g, seed, i) { let x = n.any_orthonormal_vector(); let y = n.cross(x); let e = (g.r * 2.0).max(g.len) * 2.0; let ids: Vec<u32> = v.iter().map(|q| { let k = m.pt(*p + turn * *q, turn * n, Vec2::new(q.dot(x), q.dot(y)) / e + 0.5); m.pts[k as usize].c = lo.lerp(hi, smoothstep(q.z / g.len)); k }).collect(); m.poly(&ids); }
    }
    for p in m.pts.iter_mut() { p.uv = p.uv.clamp(Vec2::ZERO, Vec2::ONE); } offset(cx, &mut m); done(cx, m)
}

// ---------- maze ----------
struct Maze { c: usize, r: usize, right: Vec<bool>, down: Vec<bool> }
impl Maze {
    /// Digs from a random dug cell into a fresh neighbour until all are joined. `fork` picks older cells more often, which gives many short dead ends.
    fn dig(c: usize, r: usize, fork: f32, loops: f32, seed: f32) -> Maze {
        let mut m = Maze { c, r, right: vec![false; c * r], down: vec![false; c * r] }; let mut seen = vec![false; c * r]; let mut live = vec![0usize]; seen[0] = true; let mut t = 0; let mut dice = || { t += 1; rnd(seed, t, 1) };
        while !live.is_empty() { let k = if dice() < fork { ((dice() * live.len() as f32) as usize).min(live.len() - 1) } else { live.len() - 1 }; let i = live[k]; let free: Vec<usize> = m.sides(i).into_iter().flatten().filter(|j| !seen[*j]).collect(); if free.is_empty() { live.remove(k); continue; } let j = free[((dice() * free.len() as f32) as usize).min(free.len() - 1)]; m.open(i, j); seen[j] = true; live.push(j); }
        for i in 0..c * r { if dice() < loops && i % c + 1 < c { m.right[i] = true; } if dice() < loops && i / c + 1 < r { m.down[i] = true; } } m
    }
    fn sides(&self, i: usize) -> [Option<usize>; 4] { let (x, y) = (i % self.c, i / self.c); [(x > 0).then(|| i - 1), (x + 1 < self.c).then(|| i + 1), (y > 0).then(|| i - self.c), (y + 1 < self.r).then(|| i + self.c)] }
    fn open(&mut self, i: usize, j: usize) { let (a, b) = (i.min(j), i.max(j)); if b == a + 1 { self.right[a] = true; } else { self.down[a] = true; } }
    fn joined(&self, i: usize, j: usize) -> bool { let (a, b) = (i.min(j), i.max(j)); if b == a + 1 { self.right[a] } else { self.down[a] } }
    /// Steps from the entrance, and the cell each one was entered from.
    fn walk(&self) -> (Vec<u32>, Vec<usize>) { let n = self.c * self.r; let (mut d, mut from) = (vec![u32::MAX; n], vec![0; n]); let mut q = VecDeque::from([0]); d[0] = 0; while let Some(i) = q.pop_front() { for j in self.sides(i).into_iter().flatten() { if d[j] == u32::MAX && self.joined(i, j) { d[j] = d[i] + 1; from[j] = i; q.push_back(j); } } } (d, from) }
    fn way_out(&self) -> Vec<usize> { let (_, from) = self.walk(); let mut v = vec![self.c * self.r - 1]; while *v.last().unwrap() != 0 { v.push(from[*v.last().unwrap()]); } v.reverse(); v }
    /// On a grid where even lines are walls and odd lines are passages: is this spot built up?
    fn wall(&self, x: i32, y: i32, gates: bool) -> bool {
        let (w, h) = (self.c as i32 * 2 + 1, self.r as i32 * 2 + 1); if x < 0 || y < 0 || x >= w || y >= h { return false; } if gates && ((x, y) == (1, 0) || (x, y) == (w - 2, h - 1)) { return false; } if x == 0 || y == 0 || x == w - 1 || y == h - 1 { return true; }
        match (x & 1, y & 1) { (0, 0) => true, (1, 1) => false, (0, _) => !self.right[((y / 2) * self.c as i32 + x / 2 - 1) as usize], _ => !self.down[((y / 2 - 1) * self.c as i32 + x / 2) as usize] }
    }
}
fn g_maze(cx: &mut Cx) -> Res {
    let (c, r) = (n_(cx, "cols", 1).min(150), n_(cx, "rows", 1).min(150)); let mz = Maze::dig(c, r, cx.f("fork").clamp(0.0, 1.0), cx.f("loops").clamp(0.0, 1.0), cx.f("seed")); let (w, d, h) = (cx.f("sizex").abs().max(1e-3), cx.f("sizey").abs().max(1e-3), cx.f("height").abs().max(1e-4)); let th = cx.f("wall").clamp(0.02, 0.95); let gates = cx.b("gates");
    let (pw, pd) = (w / (c as f32 + th), d / (r as f32 + th)); let line = |i: i32, p: f32, s: f32| { (i / 2) as f32 * p + if i & 1 == 1 { th * p } else { 0.0 } - s * 0.5 }; let (lo, hi) = (cx.color("low"), cx.color("high")); let (far, _) = mz.walk(); let most = far.iter().copied().max().unwrap_or(1).max(1) as f32; let mut m = Mesh::default(); let flat = cx.m("plane") == "xy";
    let cell = |i: usize| Vec2::new((((i % c) as f32) + 0.5 + th * 0.5) * pw - w * 0.5, ((i / c) as f32 + 0.5 + th * 0.5) * pd - d * 0.5); let tint = |t: f32| lo.lerp(hi, t.clamp(0.0, 1.0));
    match cx.m("as") {
        "walls" => for y in 0..r as i32 * 2 + 1 { for x in 0..c as i32 * 2 + 1 {
            if !mz.wall(x, y, gates) { continue; } let (x0, x1, y0, y1) = (line(x, pw, w), line(x + 1, pw, w), line(y, pd, d), line(y + 1, pd, d)); let at = m.pts.len();
            let mut quad = |v: [Vec3; 4], n: Vec3, side: bool| { let k = v.map(|p| m.pt(p, n, if side { Vec2::new(if n.x != 0.0 { p.y / d } else { p.x / w } + 0.5, p.z / h) } else { Vec2::new(p.x / w, p.y / d) + 0.5 })); m.poly(&k); }; let p = Vec3::new;
            quad([p(x0, y0, h), p(x1, y0, h), p(x1, y1, h), p(x0, y1, h)], Vec3::Z, false); quad([p(x0, y1, 0.0), p(x1, y1, 0.0), p(x1, y0, 0.0), p(x0, y0, 0.0)], Vec3::NEG_Z, false);
            if !mz.wall(x + 1, y, gates) { quad([p(x1, y0, 0.0), p(x1, y1, 0.0), p(x1, y1, h), p(x1, y0, h)], Vec3::X, true); } if !mz.wall(x - 1, y, gates) { quad([p(x0, y1, 0.0), p(x0, y0, 0.0), p(x0, y0, h), p(x0, y1, h)], Vec3::NEG_X, true); }
            if !mz.wall(x, y + 1, gates) { quad([p(x1, y1, 0.0), p(x0, y1, 0.0), p(x0, y1, h), p(x1, y1, h)], Vec3::Y, true); } if !mz.wall(x, y - 1, gates) { quad([p(x0, y0, 0.0), p(x1, y0, 0.0), p(x1, y0, h), p(x0, y0, h)], Vec3::NEG_Y, true); }
            // Tinted by how far one has to walk from the entrance to stand next to it.
            let (mut s, mut n) = (0.0, 0.0); for a in [-1, 0] { for b in [-1, 0] { let (i, j) = ((x + a).div_euclid(2), (y + b).div_euclid(2)); if i >= 0 && j >= 0 && i < c as i32 && j < r as i32 { s += far[(j * c as i32 + i) as usize] as f32; n += 1.0; } } } let q = tint(s / f32::max(n, 1.0) / most); for p in &mut m.pts[at..] { p.c = q; }
        } },
        "passages" => { for i in 0..c * r { let p = cell(i); let k = m.pt(p.extend(0.0), Vec3::Z, p / Vec2::new(w, d) + 0.5) as usize; m.pts[k].c = tint(far[i] as f32 / most); } let segs: Vec<(u32, u32)> = (0..c * r).flat_map(|i| [i + 1, i + c].into_iter().filter(move |j| *j < c * r && (*j == i + c || *j % c > 0)).map(move |j| (i, j))).filter(|(i, j)| mz.joined(*i, *j)).map(|(i, j)| (i as u32, j as u32)).collect(); for (mut v, loop_) in chain(&segs) { if loop_ { v.push(v[0]); } m.line(v); } }
        _ => { let mut v: Vec<Vec2> = mz.way_out().into_iter().map(cell).collect(); if gates { let (a, b) = (v[0], v[v.len() - 1]); v.insert(0, Vec2::new(a.x, -d * 0.5)); v.push(Vec2::new(b.x, d * 0.5)); } if v.len() > 1 { let l = v.len() - 1; let k = v.iter().enumerate().map(|(i, p)| { let t = i as f32 / l as f32; let k = m.pt(p.extend(0.0), Vec3::Z, Vec2::new(t, 0.0)); m.pts[k as usize].c = tint(t); k }).collect(); m.line(k); } }
    }
    if !flat { for p in m.pts.iter_mut() { p.p = Vec3::new(p.p.x, p.p.z, -p.p.y); p.n = Vec3::new(p.n.x, p.n.z, -p.n.y); } } offset(cx, &mut m); done(cx, m)
}

// ---------- chain ----------
/// One link lying in the xy plane, long side along x.
fn link(len: f32, wide: f32, wire: f32, steps: usize, sides: usize) -> Mesh {
    let r = (wide * 0.5 - wire).max(1e-5); let s = (len * 0.5 - wire - r).max(0.0); let k = steps.max(2); let mut q = vec![]; for (a0, x) in [(-PI * 0.5, s), (PI * 0.5, -s)] { for i in 0..=k { let a = a0 + i as f32 / k as f32 * PI; q.push(Vec3::new(x + a.cos() * r, a.sin() * r, 0.0)); } } if s < 1e-5 { q.remove(k); q.pop(); }
    let mut m = Mesh::default(); pipe(&mut m, &q, true, sides, |_| wire, |_| Vec4::ONE); m
}
fn g_chain(cx: &mut Cx) -> Res {
    let own = cx.mesh(0).is_none(); let ps: Vec<(Vec<Point>, bool)> = match cx.mesh(0) { Some(m) => { let v = paths(m); let open: Vec<bool> = m.prims.iter().filter(|p| p.v.len() > 1).map(|p| !p.closed).collect(); let any = open.iter().any(|x| *x); v.into_iter().enumerate().filter(|(i, _)| !any || open.get(*i).copied().unwrap_or(true)).map(|x| x.1).collect() }
        None => { let (w, s) = (cx.f("wide"), cx.f("sag")); vec![((0..=80).map(|i| { let t = i as f32 / 40.0 - 1.0; Point { p: Vec3::new(t * w * 0.5, s * (((t * 1.6).cosh() - 1.0) / (1.6f32.cosh() - 1.0) - 0.5), 0.0), ..Default::default() } }).collect(), false)] } };
    let len = cx.f("length").abs().max(1e-3); let wide = (cx.f("across").abs() * len).clamp(len * 0.05, len); let wire = (cx.f("wire").abs() * len).clamp(len * 0.005, wide * 0.24); let pitch = len - wire * 4.0; // the next wire rests against the inside of this one
    let (steps, sides) = (n_(cx, "steps", 2).min(64), n_(cx, "sides", 3).min(32)); let l = link(len, wide, wire, steps, sides); let (a, b) = (cx.color("low"), cx.color("high")); let (roll, twist) = (cx.f("turn").to_radians(), cx.f("twist").to_radians());
    let count = |t: f32, ring: bool| { let k = (t as f64 / pitch as f64 - 0.01).ceil().min(1e9) as usize; if ring { k.div_ceil(2).max(1) * 2 } else { k.max(1) } }; let mut m = Mesh::default(); let mut all = 0;
    for (q, closed) in ps {
        let ls = lengths(&q); let t = *ls.last().unwrap(); if !t.is_finite() || t < pitch * 0.5 { continue; } let n = count(t, closed); all += n; cap(mul(&[all, l.pts.len()]))?; let d = t / n as f32; let ends: Vec<Vec3> = (0..=n).map(|i| along(&q, &ls, d * i as f32).p).collect();
        // Carry the sideways direction along without spinning; each link turns a quarter against the last.
        let mut t0 = (ends[1] - ends[0]).normalize_or(Vec3::X); let mut x = (if t0.y.abs() < 0.99 { Vec3::Y } else { Vec3::Z }).cross(t0).normalize_or(Vec3::Z);
        for i in 0..n { let t = (ends[i + 1] - ends[i]).normalize_or(t0); if t.dot(t0) > -0.9999 { x = Quat::from_rotation_arc(t0, t) * x; } x = (x - t * x.dot(t)).normalize_or(t.any_orthonormal_vector()); t0 = t; let k = i as f32 / (n.max(2) - 1) as f32; let y = Quat::from_axis_angle(t, roll + twist * k + if i & 1 == 1 { PI * 0.5 } else { 0.0 }) * x; let mut c = l.clone(); c.transform(Mat4::from_cols(t.extend(0.0), y.extend(0.0), t.cross(y).extend(0.0), ((ends[i] + ends[i + 1]) * 0.5).extend(1.0))); for p in c.pts.iter_mut() { p.c = a.lerp(b, k); } m.append(&c); }
    }
    if all == 0 && !own { let r = done(cx, m); return note(cx, r, "the lines are shorter than one link"); } offset(cx, &mut m); let r = done(cx, m); note(cx, r, &format!("{all} links"))
}

// ---------- knit ----------
/// The yarn of one row. Every full turn of `t` is one stitch; rows stand ROW apart, and yarn up to 1.5 thick clears itself.
const ROW: f32 = 4.0;
fn stitch(t: f32) -> Vec3 { Vec3::new(t + 1.5 * (2.0 * t).sin(), -3.5 * t.cos(), 1.2 * (2.0 * t).cos()) }
fn g_knit(cx: &mut Cx) -> Res {
    let (c, r, k) = (n_(cx, "cols", 1), n_(cx, "rows", 1), n_(cx, "steps", 6).min(64)); let (plies, sides) = (n_(cx, "plies", 1).min(6), n_(cx, "sides", 3).min(24)); cap(mul(&[c, r, k + 1, plies, sides + 1]))?; let yarn = cx.f("thick").clamp(0.02, 1.0) * 0.74; let turn = cx.f("around").clamp(0.0, 360.0).to_radians(); let whole = turn >= TAU - 1e-4 && c > 2; let twist = cx.f("ply").clamp(-20.0, 20.0).round(); let stripe = n_(cx, "stripes", 0); let (a, b) = (cx.color("low"), cx.color("high"));
    let n = c * k + if whole { 0 } else { 1 }; let wide = c as f32 * TAU; let bent = turn > 1e-3; let rad = wide / turn.max(1e-3); let tall = (r - 1) as f32 * ROW; let bend = |p: Vec3| if bent { let g = p.x / rad; Vec3::new(g.sin() * (rad + p.z), p.y, g.cos() * (rad + p.z) - if whole { 0.0 } else { rad }) } else { p };
    // Thinner strands wound around the middle of the yarn: together they stay within its thickness.
    let thin = if plies == 1 { yarn } else { yarn / (1.0 + 1.0 / (PI / plies as f32).sin()) }; let out = yarn - thin; let mut m = Mesh::default();
    for y in 0..r { let col = if stripe > 0 && (y / stripe) % 2 == 1 { b } else { a }; let base = Vec3::new(0.0, y as f32 * ROW - tall * 0.5, 0.0); let at = |i: f32| bend(stitch(i / k as f32 * TAU) - Vec3::X * wide * 0.5 + base);
        for s in 0..plies { let q: Vec<Vec3> = (0..n).map(|i| { let i = i as f32; let p = at(i); if plies == 1 { return p; } let t = (at(i + 0.1) - at(i - 0.1)).normalize_or(Vec3::X); let g = p.x / rad; let z = if bent { Vec3::new((g).sin(), 0.0, g.cos()) } else { Vec3::Z }; let x = (z - t * z.dot(t)).normalize_or(t.any_orthonormal_vector()); let (sn, cs) = (i / k as f32 * TAU * twist + s as f32 / plies as f32 * TAU).sin_cos(); p + (x * cs + t.cross(x) * sn) * out }).collect(); pipe(&mut m, &q, whole, sides, |_| thin, |_| col); } }
    let k = cx.f("size") / if bent { (rad * 2.0).max(tall + 7.0) } else { wide.max(tall + 7.0) }; for p in m.pts.iter_mut() { p.p *= k; } if k < 0.0 { flip(&mut m); } offset(cx, &mut m); done(cx, m)
}

pub fn register(v: &mut Vec<OpDef>) {
    v.extend([
        middle(maker("strange_surface", "Famous mathematical surfaces: the one-sided Moebius strip, Klein bottles and their relatives.", g_strange).menu("kind", "Surface", "moebius klein_bottle klein_eight boy enneper catenoid dini breather").f("size", "Size", 2.0, 0.0, 10.0).int("twists", "Twists (where it has any)", 1, 0, 12).f("mix", "Catenoid into helicoid", 0.0, 0.0, 1.0).f("part", "Unrolled", 1.0, 0.0, 1.0).int("cols", "Columns", 200, 3, 600).int("rows", "Rows", 60, 1, 300).color("low", "First color", [0.25, 0.4, 1.0, 1.0]).color("high", "Second color", [1.0, 0.45, 0.55, 1.0])),
        middle(maker("voronoi_mesh", "Splits an area into cells like cracked mud, pebbles or a honeycomb. Connect points to place the cells yourself.", g_cells).ins(0, 1).menu("kind", "Pattern", "random honeycomb").menu("frame", "Outline", "rectangle disc").vec("size", "Size", "xy", &[2.0], 0.1, 10.0).int("count", "Cells", 90, 1, 2000).int("even", "Even out", 2, 0, 20).f("gap", "Gap", 0.03, 0.0, 0.3).f("round", "Round corners", 0.45, 0.0, 1.0).f("soft", "Soft top edge", 0.5, 0.0, 1.0).f("depth", "Depth", 0.3, 0.0, 2.0).f("vary", "Uneven depth", 0.4, 0.0, 1.0).f("drift", "Wander", 0.0, 0.0, 1.0).f("flow", "Wander position (turns)", 0.0, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).menu("as", "Create", "solid flat lines").color("low", "First color", [0.2, 0.42, 0.5, 1.0]).color("high", "Second color", [0.85, 0.92, 0.8, 1.0])),
        middle(maker("crystal", "A cluster of pointed crystals with flat faces. Connect points, for example from Scatter, to grow one on each.", g_crystal).ins(0, 1).int("count", "Crystals", 22, 0, 500).f("length", "Length", 1.4, 0.05, 5.0).f("thick", "Radius", 0.17, 0.01, 1.0).f("vary", "Uneven sizes", 0.5, 0.0, 0.95).f("spread", "Spread", 75.0, 0.0, 180.0).int("sides", "Sides", 6, 3, 12).f("tip", "Length of the point", 0.25, 0.01, 0.95).f("rough", "Irregular facets", 0.6, 0.0, 1.0).tog("both", "Pointed at both ends", false).f("seed", "Seed", 1.0, 0.0, 100.0).color("low", "Color at the base", [0.93, 0.9, 1.0, 1.0]).color("high", "Color at the tip", [0.45, 0.2, 0.85, 1.0])),
        middle(maker("maze", "A maze with exactly one way through. Creates the walls, all its passages, or the way out as a line.", g_maze).menu("as", "Create", "walls passages way_out").int("cols", "Columns", 16, 1, 100).int("rows", "Rows", 16, 1, 100).vec("size", "Size", "xy", &[2.0], 0.1, 20.0).f("height", "Wall height", 0.14, 0.0, 2.0).f("wall", "Wall thickness", 0.25, 0.02, 0.95).f("fork", "Short dead ends", 0.1, 0.0, 1.0).f("loops", "Missing walls", 0.0, 0.0, 1.0).tog("gates", "Entrance and exit", true).menu("plane", "Plane", "xz xy").f("seed", "Seed", 1.0, 0.0, 100.0).color("low", "Color at the entrance", [0.2, 0.75, 0.75, 1.0]).color("high", "Color far away", [0.95, 0.35, 0.6, 1.0])),
        middle(maker("chain", "Chain links hung in a curve, or laid along the lines of the input.", g_chain).ins(0, 1).f("length", "Link length", 0.26, 0.02, 1.0).f("across", "Link width (part of length)", 0.68, 0.1, 1.0).f("wire", "Wire radius (part of length)", 0.09, 0.01, 0.24).f("turn", "Turn", 45.0, -180.0, 180.0).f("twist", "Twist along the chain", 0.0, -720.0, 720.0).f("wide", "Span without input", 2.6, 0.1, 10.0).f("sag", "Sag without input", 1.0, -5.0, 5.0).int("steps", "Roundness", 10, 2, 32).int("sides", "Wire sides", 12, 3, 32).color("low", "First color", [0.85, 0.87, 0.92, 1.0]).color("high", "Last color", [0.85, 0.87, 0.92, 1.0])),
        middle(maker("knit", "Knitted fabric with every loop of yarn in place, flat or as a tube.", g_knit).int("cols", "Stitches", 14, 1, 80).int("rows", "Rows", 17, 1, 80).f("size", "Size", 2.0, 0.0, 10.0).f("thick", "Yarn thickness", 0.95, 0.05, 1.0).int("plies", "Strands in the yarn", 3, 1, 6).f("ply", "Winding per stitch", 3.0, -8.0, 8.0).f("around", "Bent around (degrees)", 0.0, 0.0, 360.0).int("stripes", "Rows per stripe (0 = none)", 3, 0, 20).int("steps", "Steps per stitch", 28, 6, 64).int("sides", "Yarn sides", 6, 3, 24).color("low", "Yarn color", [0.85, 0.25, 0.25, 1.0]).color("high", "Stripe color", [0.97, 0.92, 0.82, 1.0])),
    ]);
}

#[cfg(test)] mod tests {
    use super::{testing::*, *};
    #[test] fn surfaces() {
        for k in ["moebius", "klein_bottle", "klein_eight", "boy", "enneper", "catenoid", "dini", "breather"] { let fine = if k == "breather" { (480, 640) } else { (120, 40) }; let m = strange(k, 1.0, 0.0, 1.0, fine.0, fine.1); check(&m, k); let mut bad = 0; for p in &m.prims { let f = m.face_normal(p).normalize_or_zero(); if f != Vec3::ZERO && p.v.iter().any(|i| f.dot(m.pts[*i as usize].n) < 0.2) { bad += 1; } } // Dini's surface and the breather have sharp folds, where a thin line of faces rightly has two directions.
            assert!(bad * 30 < m.prims.len(), "{k}: {bad} faces of {} with a wrong normal", m.prims.len()); }
        // One edge and one side: following the border passes through the whole of it.
        let mut m = strange("moebius", 1.0, 0.0, 1.0, 60, 4); let (a, b) = (m.pts[0], m.pts[60 + 61 * 4]); assert!(a.p.distance(b.p) < 1e-5 && a.n.dot(b.n) < -0.99, "a half turn joins opposite sides"); fuse(&mut m); let w = weld(&m); let open: Vec<(u32, u32)> = edges(&m, &w).into_iter().filter(|e| e.1.len() == 1).map(|e| e.0).collect(); let c = chain(&open); assert_eq!((c.len(), c[0].1, open.len()), (1, true, 120));
        for (k, x) in [("klein_bottle", 0), ("klein_eight", 0)] { let m = strange(k, 1.0, 0.0, 1.0, 64, 32); let w = weld(&m); /* four faces meet where the eight passes through itself */ assert!(edges(&m, &w).values().all(|f| f.len() % 2 == 0), "{k} has a border"); assert_eq!(euler(&m), x, "{k}"); }
    }
    #[test] fn cells_share_the_area() {
        let f = [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::ONE, Vec2::new(-1.0, 1.0)]; let s: Vec<Vec2> = (0..400).map(|i| Vec2::new(rnd(2.0, i, 0), rnd(2.0, i, 1).powi(4)) * 2.0 - 1.0).collect(); let c = cells(&s, &f); near(c.iter().map(|c| area2(c) * 0.5).sum(), 4.0, 1e-3, "area");
        for i in 0..500 { let p = Vec2::new(rnd(3.0, i, 0), rnd(3.0, i, 1)) * 2.0 - 1.0; let j = (0..400).min_by(|a, b| s[*a].distance(p).total_cmp(&s[*b].distance(p))).unwrap(); let c = &c[j]; assert!((0..c.len()).all(|k| (c[(k + 1) % c.len()] - c[k]).perp_dot(p - c[k]) > -1e-4), "{p} is not in the cell of its nearest site"); }
        let mut e = engine(); run(&mut e, "add('voronoi_mesh', 'a')\nb = add('voronoi_mesh', 'b')\nb.gap = 0\nb.round = 0\nb.vary = 0\nc = add('voronoi_mesh', 'c')\nc.kind = 'honeycomb'\nc.frame = 'disc'\nc.round = 0\nl = add('voronoi_mesh', 'l')\nl.as = 'lines'\nd = add('voronoi_mesh', 'd')\nd.gap = 0\nd.round = 0\nd.as = 'flat'\nadd('sphere', 's')\nadd('voronoi_mesh', 'p', 's')");
        for n in ["a", "b", "c", "p"] { let m = get(&mut e, n); closed(&m, n); normals_agree(&m, n); } let b = get(&mut e, "b"); near(volume(&b), 4.0 * 0.3, 2e-3, "volume without gaps"); let a = get(&mut e, "a"); assert!(volume(&a) < 1.0); let c = get(&mut e, "c"); assert!(c.prims.iter().filter(|p| p.v.len() == 6).count() > 80); assert_eq!(get(&mut e, "l").prims.len(), 90); assert_eq!(get(&mut e, "d").prims.len(), 90);
    }
    #[test] fn crystals() {
        for i in 0..60 { for both in [false, true] { let g = gem(&Gem { sides: 3 + i % 8, r: 0.2, len: 1.0, tip: 0.05 + 0.9 * rnd(1.0, i, 0), rough: i as f32 / 60.0, both }, 1.0, i); let mut m = Mesh::default(); for (v, n) in &g { let k: Vec<u32> = v.iter().map(|p| m.pt(*p, *n, Vec2::ZERO)).collect(); m.poly(&k); } closed(&m, "gem"); normals_agree(&m, "gem"); assert_eq!(euler(&m), 2, "gem {i}"); for (v, n) in &g { let d = v[0].dot(*n); assert!(v.iter().all(|p| (p.dot(*n) - d).abs() < 1e-4), "a facet is not flat"); } } }
        let mut e = engine(); run(&mut e, "add('sphere', 's')\nadd('crystal', 'c')\nadd('crystal', 'o', 's')"); let c = get(&mut e, "c"); closed(&c, "cluster"); let (c, s) = (get(&mut e, "o"), get(&mut e, "s")); let far = c.pts.iter().filter(|p| p.p.length() > 1.2).count(); assert!(far * 3 > c.pts.len(), "crystals should point out of the sphere"); assert!(c.prims.len() > s.pts.len() * 8);
    }
    #[test] fn mazes() {
        for (c, r, f) in [(1, 1, 0.0), (12, 7, 0.0), (20, 20, 0.5), (9, 1, 1.0)] {
            let m = Maze::dig(c, r, f, 0.0, 3.0); let n = m.right.iter().chain(&m.down).filter(|x| **x).count(); assert_eq!(n, c * r - 1, "one way between any two cells"); assert!(m.walk().0.iter().all(|d| *d != u32::MAX), "every cell can be reached"); let w = m.way_out(); assert_eq!((w[0], w[w.len() - 1]), (0, c * r - 1)); assert!(w.windows(2).all(|p| m.joined(p[0], p[1])));
        }
        let mut e = engine(); run(&mut e, "add('maze', 'a')\nb = add('maze', 'b')\nb.loops = 0.6\nb.gates = 0\np = add('maze', 'p')\np.as = 'passages'\nw = add('maze', 'w')\nw.as = 'way_out'\nw.plane = 'xy'"); for n in ["a", "b"] { let m = get(&mut e, n); closed(&m, n); normals_agree(&m, n); } let (a, b) = get(&mut e, "a").bounds(); near(b.x - a.x, 2.0, 1e-4, "width"); near(b.y - a.y, 0.14, 1e-5, "height");
        let p = get(&mut e, "p"); assert_eq!((p.pts.len(), p.prims.iter().map(|l| l.v.len() - 1).sum::<usize>()), (256, 255)); let w = get(&mut e, "w"); assert_eq!(w.prims.len(), 1); near(w.bounds().1.y - w.bounds().0.y, 2.0, 1e-4, "from gate to gate");
    }
    /// Smallest distance between the middles of two wires, from rings of `sides` + 1 points.
    fn wires(m: &Mesh, sides: usize) -> Vec<Vec3> { m.pts.chunks(sides + 1).map(|c| c[..sides].iter().map(|p| p.p).sum::<Vec3>() / sides as f32).collect() }
    #[test] fn chains_interlock_without_touching() {
        let mut e = engine(); run(&mut e, "l = add('line', 'l')\nl.ax = 0\nl.ay = 0\nl.az = 0\nl.bx = 3\nl.by = 0\nl.bz = 0\nc = add('chain', 'c', 'l')\nc.length = 0.3\nc.wire = 0.1\nc.across = 0.7\nr = add('circle_mesh', 'r')\nr.as = 'outline'\nadd('chain', 'o', 'r')\nadd('chain', 'h')"); let c = get(&mut e, "c"); closed(&c, "chain"); normals_agree(&c, "chain"); let l = link(0.3, 0.21, 0.03, 10, 12); assert_eq!(euler(&l), 0); let k = l.pts.len(); assert_eq!(c.pts.len() % k, 0); let n = c.pts.len() / k; near(n as f32, 3.0 / 0.18, 1.0, "links");
        let mid: Vec<Vec<Vec3>> = c.pts.chunks(k).map(|c| wires(&Mesh { pts: c.to_vec(), ..Default::default() }, 12)).collect(); for w in mid.windows(2) { let d = w[0].iter().flat_map(|a| w[1].iter().map(move |b| a.distance(*b))).fold(f32::MAX, f32::min); assert!(d > 0.056 && d < 0.08, "neighbouring wires are {d} apart, they are 0.06 thick"); }
        // The middle of the first link's hole is crossed by the second.
        let (a, b) = (&mid[0], &mid[1]); let (ma, mb) = (a.iter().map(|p| p.x).fold(f32::MIN, f32::max), b.iter().map(|p| p.x).fold(f32::MAX, f32::min)); assert!(ma > mb + 0.03, "links must overlap to hold"); let o = get(&mut e, "o"); assert_eq!(o.pts.len() / link(0.26, 0.18, 0.02, 10, 12).pts.len() % 2, 0); closed(&get(&mut e, "h"), "garland");
    }
    #[test] fn yarn_clears_itself() {
        let p: Vec<Vec3> = (0..600).map(|i| stitch(i as f32 / 200.0 * TAU)).collect(); let d = p[200..400].iter().flat_map(|a| p.iter().map(move |b| a.distance(*b + Vec3::Y * ROW))).fold(f32::MAX, f32::min); assert!(d > 1.48, "rows are {d} apart");
        let mut e = engine(); run(&mut e, "add('knit', 'a')\nb = add('knit', 'b')\nb.around = 360\nb.plies = 1\nc = add('knit', 'c')\nc.around = 180"); for (n, x) in [("a", 2 * 17 * 3), ("b", 0), ("c", 2 * 17 * 3)] { let m = get(&mut e, n); closed(&m, n); assert_eq!(euler(&m), x, "{n}"); }
    }
}
