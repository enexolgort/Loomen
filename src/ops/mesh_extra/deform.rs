//! Moving points: fitting, bending space, cages, bones, morphing.
use super::*;

/// Where a box side sits: low edge, middle or high edge.
fn edge(k: &str, lo: f32, hi: f32) -> Option<f32> { match k { "low" => Some(lo), "middle" => Some((lo + hi) * 0.5), "high" => Some(hi), _ => None } }
fn o_align(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let (lo, hi) = m.bounds(); let (a, b) = match cx.mesh(1) { Some(r) => r.bounds(), None => (Vec3::ZERO, Vec3::ZERO) }; let mut t = cx.v3("t");
    for (i, c) in ["x", "y", "z"].iter().enumerate() { if let Some(from) = edge(cx.m(&format!("{c}from")), lo[i], hi[i]) { let to = edge(cx.m(&format!("{c}to")), a[i], b[i]).unwrap_or(from); t[i] += to - from; } } for p in m.pts.iter_mut() { p.p += t; } done(cx, m)
}
fn fit(m: &mut Mesh, a: Vec3, b: Vec3, mode: &str) {
    let (lo, hi) = m.bounds(); let s = hi - lo; let w = (b - a).abs(); let k = Vec3::from_array([0, 1, 2].map(|i| if s[i] > 1e-9 { w[i] / s[i] } else { f32::NAN })); let v: Vec<f32> = k.to_array().into_iter().filter(|x| x.is_finite()).collect(); let one = v.iter().copied().fold(f32::NAN, |a, b| if mode == "fill" { a.max(b) } else { a.min(b) }); let k = if mode == "stretch" { k.map(|x| if x.is_finite() { x } else { 1.0 }) } else { Vec3::splat(if one.is_finite() { one } else { 1.0 }) };
    let c = (lo + hi) * 0.5; apply(m, Mat4::from_translation((a + b) * 0.5) * Mat4::from_scale(k) * Mat4::from_translation(-c));
}
fn o_fit(cx: &mut Cx) -> Res { let mut m = input(cx, 0)?; let (a, b) = match cx.mesh(1) { Some(r) => r.bounds(), None => { let (c, s) = (cx.v3("t"), cx.v3("size").abs() * 0.5); (c - s, c + s) } }; fit(&mut m, a, b, cx.m("mode")); done(cx, m) }
fn o_limit(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let (a, b) = (cx.v3("lo"), cx.v3("hi")); let (a, b) = (a.min(b), a.max(b)); let s = (b - a).max(Vec3::splat(1e-6)); let k = cx.m("mode"); let r = cx.f("snap").max(0.0);
    for p in m.pts.iter_mut() { p.p = match k { "wrap" => { let q = (p.p - a) / s; a + (q - q.floor()) * s } "bounce" => { let q = (p.p - a) / s * 0.5; a + (1.0 - ((q - q.floor()) * 2.0 - 1.0).abs()) * s } _ => p.p.clamp(a, b) }; if r > 0.0 { p.p = (p.p / r).round() * r; } } if cx.b("normals") { m.smooth(); } done(cx, m)
}
fn o_deform(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let (lo, hi) = m.bounds(); let c = (lo + hi) * 0.5 + cx.v3("t"); let half = ((hi - lo) * 0.5).max(Vec3::splat(1e-6)); let y = axis_of(cx.m("axis")); let x = if y == Vec3::X { Vec3::Y } else { Vec3::X }; let (kind, a, per, ph) = (cx.m("kind"), cx.f("amount"), cx.f("length").abs().max(1e-4), cx.f("phase")); let len = half.dot(y); let r = half.max_element();
    for p in m.pts.iter_mut() { let q = p.p - c; let h = q.dot(y); let side = q - y * h; let q = match kind { "wave" => q + y * a * ((q.dot(x) / per + ph) * TAU).sin(), "ripple" => q + y * a * ((side.length() / per - ph) * TAU).sin(), "spherify" => q.lerp(q.normalize_or_zero() * r, a), "bulge" => { let k = (1.0 - (h / len).powi(2)).max(0.0); q + side * a * k } "inflate" => q + p.n * a, "swirl" => { let k = side.length() / r; Quat::from_axis_angle(y, a * TAU * (1.0 - k).max(0.0)) * q } _ => q + x * a * h }; p.p = c + q; } m.smooth(); done(cx, m)
}
// ---------- cage ----------
fn cage(lo: Vec3, hi: Vec3, d: [usize; 3]) -> Mesh {
    let mut m = Mesh::default(); for z in 0..d[2] { for y in 0..d[1] { for x in 0..d[0] { let u = Vec3::new(x as f32 / (d[0] - 1) as f32, y as f32 / (d[1] - 1) as f32, z as f32 / (d[2] - 1) as f32); m.pt(lo + (hi - lo) * u, (u - 0.5).normalize_or(Vec3::Z), u.truncate()); } } } let id = |x: usize, y: usize, z: usize| (x + d[0] * (y + d[1] * z)) as u32;
    for z in 0..d[2] { for y in 0..d[1] { m.line((0..d[0]).map(|x| id(x, y, z)).collect()); } } for z in 0..d[2] { for x in 0..d[0] { m.line((0..d[1]).map(|y| id(x, y, z)).collect()); } } for y in 0..d[1] { for x in 0..d[0] { m.line((0..d[2]).map(|z| id(x, y, z)).collect()); } } m
}
fn dims(cx: &Cx) -> [usize; 3] { ["dx", "dy", "dz"].map(|n| n_(cx, n, 2).min(24)) }
fn o_cage(cx: &mut Cx) -> Res { let (lo, hi) = match cx.mesh(0) { Some(m) => m.bounds(), None => (Vec3::NEG_ONE, Vec3::ONE) }; let p = cx.f("pad"); let m = cage(lo - p, hi + p, dims(cx)); done(cx, m) }
/// Influence of control point `i` of `n` at `t`: straight between neighbours, or Bernstein over all.
fn influence(n: usize, t: f32, smooth: bool) -> Vec<f32> { if !smooth { let x = t.clamp(0.0, 1.0) * (n - 1) as f32; let k = (x as usize).min(n - 2); let mut v = vec![0.0; n]; let f = t * (n - 1) as f32 - k as f32; v[k] = 1.0 - f; v[k + 1] = f; v } else { let mut v = vec![1.0f32]; for _ in 1..n { let mut w = vec![0.0; v.len() + 1]; for (i, x) in v.iter().enumerate() { w[i] += x * (1.0 - t); w[i + 1] += x * t; } v = w; } v } }
fn lattice(m: &mut Mesh, c: &Mesh, lo: Vec3, hi: Vec3, d: [usize; 3], smooth: bool) { let s = (hi - lo).map(|x| if x.abs() < 1e-9 { 1.0 } else { x }); for p in m.pts.iter_mut() { let u = (p.p - lo) / s; let w = [0, 1, 2].map(|i| influence(d[i], if smooth { u[i].clamp(0.0, 1.0) } else { u[i] }, smooth)); let mut q = Vec3::ZERO; for z in 0..d[2] { for y in 0..d[1] { let k = w[1][y] * w[2][z]; if k == 0.0 { continue; } for x in 0..d[0] { q += c.pts[x + d[0] * (y + d[1] * z)].p * (w[0][x] * k); } } } p.p = q; } }
fn o_lattice(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let c = cx.mesh(1).cloned().ok_or("connect a cage, moved by any operator")?; let d = dims(cx); if c.pts.len() != mul(&d) { return Err(format!("the cage has {} points but {} x {} x {} are expected; use the divisions of the cage operator", c.pts.len(), d[0], d[1], d[2])); }
    let (lo, hi) = match cx.mesh(2) { Some(r) => r.bounds(), None => m.bounds() }; cap(mul(&[m.pts.len(), if cx.m("mode") == "smooth" { mul(&d) / 64 } else { 1 }]))?; lattice(&mut m, &c, lo, hi, d, cx.m("mode") == "smooth"); m.smooth(); done(cx, m)
}
fn o_magnet(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let (c, r, a) = (cx.v3("t"), cx.f("radius").max(1e-5), cx.f("amount")); let kind = cx.m("effect"); let mv = cx.v3("m"); let col = cx.color("tint"); let t = cx.mesh(1).cloned().map(|mut p| { Arc::make_mut(&mut p).prims.clear(); Target::new(p) });
    for p in m.pts.iter_mut() { let (at, reach) = match &t { Some(t) => match t.tree.nearest(d3(p.p), r as f64) { Some((_, i, w)) => { let q = t.at(i, w); (q.p, r) } None => continue }, None => (c, r) }; let e = at - p.p; let d = e.length(); if d >= reach { continue; } let k = smoothstep(1.0 - d / reach); let kk = k * a; match kind { "push" => p.p -= e.normalize_or(-p.n) * kk * reach, "move" => p.p += mv * kk, "scale" => p.size *= 1.0 + kk, _ => p.p += e * kk.clamp(-10.0, 1.0) } p.c = p.c.lerp(col, k * col.w); }
    if kind != "scale" { m.smooth(); } done(cx, m)
}
fn fractal(m: &Mesh, levels: usize, amp: f32, rough: f32, seed: f32) -> R<Mesh> {
    let mut m = m.clone(); let mut a = amp; for l in 0..levels { cap(mul(&[m.prims.iter().map(|p| p.v.len()).sum(), 2]))?; let old: HashSet<_> = m.pts.iter().map(|p| key(p.p)).collect(); m = subdivide(&m, false); m.smooth(); for p in m.pts.iter_mut() { let k = key(p.p); if old.contains(&k) { continue; } let r = hash01(k.0 as f64 * 0.7131 + k.1 as f64 * 1.3177 + k.2 as f64 * 2.7193 + seed as f64 * 91.7 + l as f64 * 17.3) as f32 * 2.0 - 1.0; p.p += p.n * r * a; } a *= rough; } m.smooth(); Ok(m)
}
fn o_fractal(cx: &mut Cx) -> Res { let m = input(cx, 0)?; let mut o = fractal(&m, n_(cx, "levels", 0).min(8), cx.f("amount"), cx.f("rough"), cx.f("seed"))?; if cx.b("flat") { o = unique(&o); } done(cx, o) }
fn o_each(cx: &mut Cx) -> Res {
    let m = input(cx, 0)?; cap(m.prims.iter().map(|p| p.v.len()).sum())?; let mut o = unique(&m); let (lo, hi) = m.bounds(); let c = (lo + hi) * 0.5; let x = xform(cx); let (out, push, var, seed, tumble) = (cx.f("explode"), cx.f("push"), cx.f("vary").clamp(0.0, 1.0), cx.f("seed"), cx.f("tumble").to_radians()); let own = cx.m("space") == "face";
    for (i, p) in o.prims.iter().enumerate() { if p.v.is_empty() { continue; } let pc = centre(&o, p); let n = if p.closed { o.face_normal(p).normalize_or(Vec3::Z) } else { Vec3::Z }; let k = 1.0 - var * rnd(seed, i, 0); let spin = Quat::from_axis_angle(Vec3::new(rnd(seed, i, 1) - 0.5, rnd(seed, i, 2) - 0.5, rnd(seed, i, 3) - 0.5).normalize_or(Vec3::X), tumble * rnd(seed, i, 4)); let f = if own { Quat::from_rotation_arc(Vec3::Z, n) } else { Quat::IDENTITY };
        let a = Mat4::from_translation(pc + ((pc - c) * out + n * push) * k) * Mat4::from_quat(spin * f) * x * Mat4::from_quat(f.inverse()) * Mat4::from_translation(-pc); let nm = glam::Mat3::from_mat4(a); let turn = nm.determinant().abs() > 1e-12; let nm = if turn { nm.inverse().transpose() } else { glam::Mat3::IDENTITY }; for j in &p.v { let q = &mut o.pts[*j as usize]; q.p = a.transform_point3(q.p); q.n = (nm * q.n).normalize_or(q.n); } } done(cx, o)
}
fn o_attribute(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let v = Vec4::new(cx.f("vx"), cx.f("vy"), cx.f("vz"), cx.f("vw")); let what = cx.m("what"); let mode = cx.m("mode"); let vary = cx.f("vary"); let seed = cx.f("seed"); let mix = |a: Vec4, i: usize| { let v = v + if vary != 0.0 { Vec4::from_array([0, 1, 2, 3].map(|k| rnd(seed, i, k) * 2.0 - 1.0)) * vary } else { Vec4::ZERO }; match mode { "add" => a + v, "multiply" => a * v, _ => v } };
    if what == "velocity" { m.vel.resize(m.pts.len(), Vec3::ZERO); for (i, x) in m.vel.iter_mut().enumerate() { *x = mix(x.extend(0.0), i).truncate(); } } else { for (i, p) in m.pts.iter_mut().enumerate() { match what { "normal" => p.n = mix(p.n.extend(0.0), i).truncate().normalize_or(p.n), "uv" => p.uv = mix(p.uv.extend(0.0).extend(0.0), i).truncate().truncate(), "size" => p.size = mix(Vec4::splat(p.size), i).x, "alpha" => p.c.w = mix(Vec4::splat(p.c.w), i).x, _ => p.c = mix(p.c, i) } } } done(cx, m)
}
fn o_blend(cx: &mut Cx) -> Res {
    let v: Vec<Arc<Mesh>> = (0..cx.ins.len()).filter_map(|i| cx.mesh(i).cloned()).collect(); let Some(a) = v.first() else { return Err("connect the shapes to blend".into()) }; let n = v.len(); let other = v.iter().any(|m| m.pts.len() != a.pts.len());
    // Shapes with other point counts are read at the matching fraction of their list.
    let at = |k: usize, i: usize, of: usize| -> Option<&Point> { let m = &v[k]; if m.pts.len() == of { m.pts.get(i) } else { m.pts.get(i * m.pts.len() / of.max(1)) } }; let mut m;
    if cx.m("mode") == "weights" { m = (**a).clone(); let w: Vec<f32> = (1..8).map(|i| cx.f(&format!("w{}", i + 1))).collect(); let of = m.pts.len(); for (i, p) in m.pts.iter_mut().enumerate() { let b = a.pts[i]; for k in 1..n.min(8) { if w[k - 1] != 0.0 && let Some(q) = at(k, i, of) { let s = w[k - 1]; p.p += (q.p - b.p) * s; p.c += (q.c - b.c) * s; p.uv += (q.uv - b.uv) * s; p.size += (q.size - b.size) * s; } } } }
    else { let x = cx.f("index"); let x = if cx.b("loop") { x.rem_euclid(n as f32) } else { x.clamp(0.0, (n - 1) as f32) }; let k = (x as usize).min(n - 1); let t = x - k as f32; let t = if cx.b("ease") { smoothstep(t) } else { t }; let j = (k + 1) % n; m = (*v[k]).clone(); if t > 0.0 { let of = m.pts.len(); for (i, p) in m.pts.iter_mut().enumerate() { if let Some(q) = at(j, i, of) { *p = mixp(p, q, t); } } } }
    if cx.b("normals") { m.smooth(); } let r = done(cx, m); note(cx, r, if other { "the shapes have different point counts; matched by position in the list" } else { "" })
}
/// Straight pieces of every line, start and end.
fn bones(m: &Mesh) -> Vec<(Vec3, Vec3)> { m.prims.iter().flat_map(|p| p.v.windows(2).map(|w| (m.pts[w[0] as usize].p, m.pts[w[1] as usize].p))).collect() }
fn bend(m: &mut Mesh, a: &[(Vec3, Vec3)], b: &[(Vec3, Vec3)], sharp: f32, stretch: bool) {
    let x: Vec<(Quat, f32)> = a.iter().zip(b).map(|(a, b)| { let (u, v) = (a.1 - a.0, b.1 - b.0); (if u.length() > 1e-9 && v.length() > 1e-9 { Quat::from_rotation_arc(u.normalize(), v.normalize()) } else { Quat::IDENTITY }, if stretch && u.length() > 1e-9 { v.length() / u.length() } else { 1.0 }) }).collect();
    for p in m.pts.iter_mut() { let d: Vec<f32> = a.iter().map(|(s, e)| { let u = *e - *s; let t = ((p.p - *s).dot(u) / u.length_squared().max(1e-12)).clamp(0.0, 1.0); (*s + u * t).distance(p.p).max(1e-5) }).collect(); let near = d.iter().copied().fold(f32::MAX, f32::min); let (mut q, mut n, mut sum) = (Vec3::ZERO, Vec3::ZERO, 0.0); for i in 0..a.len() { let w = (near / d[i]).powf(sharp); if w < 1e-3 { continue; } let u = (a[i].1 - a[i].0).normalize_or_zero(); let r = p.p - a[i].0; let r = r + u * (r.dot(u) * (x[i].1 - 1.0)); q += (b[i].0 + x[i].0 * r) * w; n += x[i].0 * p.n * w; sum += w; } if sum > 0.0 { p.p = q / sum; p.n = n.normalize_or(p.n); } }
}
fn o_bones(cx: &mut Cx) -> Res {
    let mut m = input(cx, 0)?; let get = |i: usize| cx.mesh(i).map(|m| bones(m)).unwrap_or_default(); let (a, b) = (get(1), get(2)); if a.is_empty() { return Err("input 2 needs lines: the bones at rest".into()); } if a.len() != b.len() { return Err(format!("input 2 has {} bones and input 3 has {}; they must be the same lines, at rest and posed", a.len(), b.len())); } if mul(&[a.len(), m.pts.len()]) > 20_000_000 { return Err("too many bones for this many points".into()); } bend(&mut m, &a, &b, cx.f("sharp").clamp(0.1, 64.0), cx.b("stretch")); done(cx, m)
}
/// Area, volume and the other totals of a mesh.
fn measures(m: &Mesh) -> Vec<(&'static str, f32)> {
    let area = m.prims.iter().filter(|p| p.closed).map(|p| m.face_normal(p).length() * 0.5).sum(); let len = m.prims.iter().filter(|p| !p.closed).flat_map(|p| p.v.windows(2)).map(|w| m.pts[w[0] as usize].p.distance(m.pts[w[1] as usize].p)).sum(); let w = weld(m); let open = loose(m.prims.iter().filter(|p| p.closed).map(|p| p.v.iter().map(|i| w[*i as usize]).collect())).len(); let (lo, hi) = m.bounds(); let (s, c) = (hi - lo, (lo + hi) * 0.5);
    vec![("points", m.pts.len() as f32), ("primitives", m.prims.len() as f32), ("area", area), ("volume", if open == 0 { volume(m) } else { 0.0 }), ("length", len), ("open_edges", open as f32), ("size_x", s.x), ("size_y", s.y), ("size_z", s.z), ("center_x", c.x), ("center_y", c.y), ("center_z", c.z)]
}
fn o_measure(cx: &mut Cx) -> Res { let m = cx.mesh(0).ok_or("connect a mesh")?; let v = measures(m); Ok(Out::Signal(Arc::new(Signal::single(60.0, v.into_iter().map(|(n, v)| (n.to_string(), if v.is_finite() { v } else { 0.0 })))))) }

pub fn register(v: &mut Vec<OpDef>) {
    let d = |ty, g, h, f: CookFn| def(M, ty, g, h, f); let (m, c) = ("Modify", "Combine"); let cd = |o: OpDef| o.int("dx", "Points X", 3, 2, 10).int("dy", "Points Y", 3, 2, 10).int("dz", "Points Z", 3, 2, 10); let mut w = d("blend_shapes", c, "Morphs between shapes, one after the other or by separate weights.", o_blend).ins(1, 16).menu("mode", "Mode", "sequence weights").f("index", "Position in sequence", 0.5, 0.0, 15.0).tog("loop", "Loop", false).tog("ease", "Ease in and out", false); for i in 2..=8 { w = w.f(&format!("w{i}"), &format!("Weight {i}"), 0.0, -1.0, 1.0); }
    v.extend([
        d("align_mesh", m, "Lines up a side or the middle with the origin, or with input 2.", o_align).ins(1, 2).menu("xfrom", "X: bring", "middle low high none").menu("xto", "X: to", "middle low high").menu("yfrom", "Y: bring", "low middle high none").menu("yto", "Y: to", "high middle low").menu("zfrom", "Z: bring", "middle low high none").menu("zto", "Z: to", "middle low high").vec("t", "Then move", "xyz", &[0.0], -5.0, 5.0),
        d("fit_mesh", m, "Scales and centers to fill a box, or the box around input 2.", o_fit).ins(1, 2).menu("mode", "Mode", "inside fill stretch").vec("size", "Box size", "xyz", &[2.0], 0.0, 10.0).vec("t", "Box center", "xyz", &[0.0], -5.0, 5.0),
        d("limit_mesh", m, "Keeps points within a box, or snaps them to steps.", o_limit).ins(1, 1).menu("mode", "Beyond the box", "clamp wrap bounce").vec("lo", "Lowest", "xyz", &[-0.7], -5.0, 5.0).vec("hi", "Highest", "xyz", &[0.7], -5.0, 5.0).f("snap", "Snap to steps (0 = off)", 0.0, 0.0, 1.0).tog("normals", "Recompute normals", true),
        d("deform", m, "Shears, waves, ripples, rounds, bulges, inflates or swirls a shape.", o_deform).ins(1, 1).menu("kind", "Type", "shear wave ripple spherify bulge inflate swirl").menu("axis", "Axis", "y x z").f("amount", "Amount", 0.3, -2.0, 2.0).f("length", "Wave length", 1.0, 0.05, 5.0).f("phase", "Phase", 0.0, 0.0, 1.0).vec("t", "Center offset", "xyz", &[0.0], -5.0, 5.0),
        cd(d("cage", "Generate", "A box of control points around a mesh, for the lattice operator.", o_cage).ins(0, 1)).f("pad", "Padding", 0.0, 0.0, 1.0),
        cd(d("lattice", c, "Bends input 1 by a moved cage (input 2). Input 3 is the cage at rest, if padded.", o_lattice).ins(2, 3)).menu("mode", "Mode", "smooth linear"),
        d("magnet", m, "Pulls, pushes, moves or resizes points near a place, or near the points of input 2.", o_magnet).ins(1, 2).menu("effect", "Effect", "pull push move scale").f("amount", "Amount", 0.5, -2.0, 2.0).f("radius", "Radius", 1.0, 0.0, 5.0).vec("t", "Center", "xyz", &[0.0, 1.0, 0.0], -5.0, 5.0).vec("m", "Move by", "xyz", &[0.0, 0.5, 0.0], -2.0, 2.0).color("tint", "Tint", [1.0, 0.5, 0.3, 0.0]),
        d("fractal", m, "Splits faces again and again, roughening them like rock.", o_fractal).ins(1, 1).int("levels", "Levels", 3, 0, 5).f("amount", "Amount", 0.15, 0.0, 2.0).f("rough", "Roughness", 0.5, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).tog("flat", "Flat shading", false),
        d("primitive_transform", m, "Moves each face or line on its own: explode, tumble, shrink.", o_each).ins(1, 1).f("explode", "Explode", 0.3, 0.0, 3.0).f("push", "Along normal", 0.0, -2.0, 2.0).f("tumble", "Tumble", 0.0, 0.0, 720.0).f("vary", "Variation", 0.0, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).menu("space", "Transform in", "face world").page("Transform").xf(),
        d("attribute", m, "Sets, adds to or multiplies a property of every point.", o_attribute).ins(1, 1).menu("what", "Property", "color alpha size normal uv velocity").menu("mode", "Mode", "set add multiply").vec("v", "Value", "xyzw", &[1.0], -1.0, 1.0).f("vary", "Random variation", 0.0, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0),
        w.tog("normals", "Recompute normals", true),
        d("bone_deform", c, "Bends input 1 so it follows bones: input 2 holds lines at rest, input 3 the same lines posed.", o_bones).ins(3, 3).f("sharp", "Joint sharpness", 6.0, 1.0, 20.0).tog("stretch", "Stretch with bones", true),
        def(Family::Signal, "measure", "Convert", "Area, volume, size and counts of a mesh as channels.", o_measure).ins(1, 1).takes(M),
    ]);
}

#[cfg(test)] mod tests {
    use super::{testing::*, *};
    #[test] fn placing() {
        let mut e = engine(); run(&mut e, "b = add('box', 'b')\nb.tx = 3\nb.ty = 1\nadd('align_mesh', 'a', 'b')\ns = add('sphere', 's')\nadd('align_mesh', 'on', 'b', 's')\nf = add('fit_mesh', 'f', 'b')\nf.sizex = 4\ng = add('fit_mesh', 'g', 'b', 's')\ng.mode = 'stretch'\nl = add('limit_mesh', 'l', 's')\nw = add('limit_mesh', 'w', 's')\nw.mode = 'wrap'");
        let (a, b) = get(&mut e, "a").bounds(); assert!(a.distance(Vec3::new(-0.5, 0.0, -0.5)) < 1e-5 && b.distance(Vec3::new(0.5, 1.0, 0.5)) < 1e-5); near(get(&mut e, "on").bounds().0.y, 1.0, 1e-5, "stands on the sphere"); let (a, b) = get(&mut e, "f").bounds(); assert!(a.distance(Vec3::NEG_ONE) < 1e-5 && b.distance(Vec3::ONE) < 1e-5); let g = get(&mut e, "g"); let (a, b) = g.bounds(); assert!(a.distance(Vec3::NEG_ONE) < 1e-5 && b.distance(Vec3::ONE) < 1e-5); closed(&g, "fit"); for n in ["l", "w"] { let (a, b) = get(&mut e, n).bounds(); assert!(a.min_element() >= -0.70001 && b.max_element() <= 0.70001, "{n}"); }
    }
    #[test] fn deforming() {
        let mut e = engine(); run(&mut e, "add('sphere', 's')\nfor k in ['shear','wave','ripple','spherify','bulge','inflate','swirl']:\n    p = add('deform', k, 's')\n    p.kind = k\nb = add('box', 'b')\nb.dx = 4\nr = add('deform', 'round', 'b')\nr.kind = 'spherify'\nr.amount = 1\nm = add('magnet', 'm', 's')\nm.radius = 0.8\nf = add('fractal', 'f', 'b')\nx = add('primitive_transform', 'x', 'b')\nx.explode = 0\nx.push = 0.5\nx.scale = 0.5\na = add('attribute', 'a', 'b')\na.what = 'size'\na.vx = 2\na.mode = 'multiply'");
        let v = volume(&get(&mut e, "s")); for k in ["shear", "wave", "ripple", "spherify", "bulge", "inflate", "swirl"] { let m = get(&mut e, k); closed(&m, k); if k == "shear" { near(volume(&m), v, 1e-3, "shearing keeps volume"); } } assert!(volume(&get(&mut e, "inflate")) > v * 1.8); for p in &get(&mut e, "round").pts { near(p.p.length(), 0.5, 1e-4, "spherify"); }
        let (s, m) = (get(&mut e, "s"), get(&mut e, "m")); for (a, b) in s.pts.iter().zip(&m.pts) { if a.p.distance(Vec3::Y) > 0.81 { assert_eq!(a.p, b.p); } else { assert!(b.p.distance(Vec3::Y) <= a.p.distance(Vec3::Y) + 1e-6); } } let f = get(&mut e, "f"); closed(&f, "fractal"); assert!(f.bounds().1.x > 0.505); let x = get(&mut e, "x"); let (a, b) = x.bounds(); near(b.y, 1.0, 1e-5, "pushed"); near(a.y, -1.0, 1e-5, "pushed"); let area: f32 = x.prims.iter().map(|p| x.face_normal(p).length() * 0.5).sum(); near(area, 1.5, 1e-4, "half size, quarter area"); assert!(get(&mut e, "a").pts.iter().all(|p| p.size == 2.0));
    }
    #[test] fn cages() {
        let mut e = engine(); run(&mut e, "add('sphere', 's')\nadd('cage', 'c', 's')\nfor k in ['smooth','linear']:\n    p = add('lattice', k, 's', 'c')\n    p.mode = k\nt = add('transform_mesh', 't', 'c')\nt.tx = 1\nt.sy = 2\nl = add('lattice', 'l', 's', 't')\nq = add('cage', 'q')\nq.dx = 2\nadd('lattice', 'bad', 's', 'q')");
        let s = get(&mut e, "s"); for k in ["smooth", "linear"] { for (a, b) in s.pts.iter().zip(&get(&mut e, k).pts) { assert!(a.p.distance(b.p) < 1e-5, "{k}: a cage at rest changes nothing"); } } for (a, b) in s.pts.iter().zip(&get(&mut e, "l").pts) { assert!((a.p * Vec3::new(1.0, 2.0, 1.0) + Vec3::X).distance(b.p) < 1e-5); } let i = e.g.resolve(crate::graph::ROOT, "bad").unwrap(); e.cook(i); assert!(e.error(i).unwrap().contains("18 points"));
        for n in 2..6 { for t in [0.0, 0.3, 1.0] { for s in [false, true] { near(influence(n, t, s).iter().sum(), 1.0, 1e-5, "weights"); } } }
    }
    #[test] fn morphing() {
        let mut e = engine(); run(&mut e, "a = add('box', 'a')\nb = add('box', 'b')\nb.tx = 2\nc = add('sphere', 'c')\nx = add('blend_shapes', 'x', 'a', 'b')\nx.index = 0.25\ny = add('blend_shapes', 'y', 'a', 'b')\ny.mode = 'weights'\ny.w2 = 2\nadd('blend_shapes', 'z', 'c', 'a')");
        near(get(&mut e, "x").bounds().0.x, 0.0, 1e-5, "quarter way"); near(get(&mut e, "y").bounds().0.x, 3.5, 1e-5, "beyond"); assert_eq!(get(&mut e, "z").pts.len(), get(&mut e, "c").pts.len());
    }
    #[test] fn bones_carry_points() {
        let mut m = tube(0.2, 0.2, 2.0, 12, 20, true); let rest = [(Vec3::NEG_Y, Vec3::ZERO), (Vec3::ZERO, Vec3::Y)]; let old = m.clone(); bend(&mut m, &rest, &rest, 6.0, true); for (a, b) in m.pts.iter().zip(&old.pts) { assert!(a.p.distance(b.p) < 1e-5); }
        let pose = [(Vec3::NEG_Y, Vec3::ZERO), (Vec3::ZERO, Vec3::X)]; bend(&mut m, &rest, &pose, 6.0, true); closed(&m, "elbow"); let turn = Quat::from_rotation_z(-PI / 2.0); for (a, b) in m.pts.iter().zip(&old.pts) { if b.p.y > 0.9 { assert!(a.p.distance(turn * b.p) < 0.01, "the tip turns with its bone"); } if b.p.y < -0.9 { assert!(a.p.distance(b.p) < 0.01, "the base stays"); } } let mut l = old.clone(); bend(&mut l, &rest, &[(Vec3::NEG_Y, Vec3::ZERO), (Vec3::ZERO, Vec3::Y * 2.0)], 12.0, true); near(l.bounds().1.y, 2.0, 0.02, "stretched");
    }
    #[test] fn measuring() { let v = measures(&box_(Vec3::new(1.0, 2.0, 3.0), [2; 3])); let g = |n: &str| v.iter().find(|x| x.0 == n).unwrap().1; near(g("area"), 22.0, 1e-3, "area"); near(g("volume"), 6.0, 1e-3, "volume"); assert_eq!((g("open_edges"), g("size_z")), (0.0, 3.0)); let t = measures(&tube(1.0, 1.0, 1.0, 8, 1, false)); assert_eq!(t.iter().find(|x| x.0 == "open_edges").unwrap().1, 16.0); }
}
