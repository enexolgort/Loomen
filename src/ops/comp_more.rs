//! More component operators: linked objects and surroundings here, then 3D files, physics and widgets in their own files.
use super::comp::{linked, local, nothing, world, world_matrix};
use super::*;
use crate::data::*;
use crate::engine::Engine;
use crate::graph::NodeId;
use crate::render::{Camera, Env, Inst, Obj, look_at};
use glam::{Mat4, Quat, Vec3};
pub mod gltf;
pub mod physics;
pub mod widgets;

const C: Family = Family::Component;

// ---------- objects placed by other objects ----------
pub(super) type Trs = (Vec3, Quat, Vec3);
/// Scale, rotation and position of a matrix. A flattened axis has no direction, so the result is made safe to use.
pub(super) fn parts(m: Mat4) -> Trs {
    let (s, r, t) = m.to_scale_rotation_translation();
    (if s.is_finite() { s } else { Vec3::ONE }, if r.is_finite() && r.length_squared() > 1e-6 { r.normalize() } else { Quat::IDENTITY }, if t.is_finite() { t } else { Vec3::ZERO })
}
/// Rotation in degrees, in the order the Rotate parameters use.
pub(super) fn degrees(r: Quat) -> [f32; 3] { let (z, y, x) = r.to_euler(glam::EulerRot::ZYX); [x.to_degrees(), y.to_degrees(), z.to_degrees()] }
/// Turn that points the local direction `axis` along `dir`, keeping up as far up as possible.
fn aim(axis: Vec3, dir: Vec3) -> Quat { parts(look_at(Vec3::ZERO, dir, Vec3::Y).inverse()).1 * Quat::from_rotation_arc(axis, Vec3::NEG_Z) }
fn axis_of(s: &str) -> Vec3 { match s { "x" => Vec3::X, "y" => Vec3::Y, "z" => Vec3::Z, "-x" => Vec3::NEG_X, "-y" => Vec3::NEG_Y, _ => Vec3::NEG_Z } }
/// Transform a component has before its links act: its own, inside its parent link or the components around it.
pub(super) fn plain(e: &mut Engine, id: NodeId, depth: usize) -> Mat4 { let up = linked(e, id, "parent").or(e.g.get(id).map(|n| n.parent)).unwrap_or(crate::graph::ROOT); world(e, up, depth + 1) * local(e, id) }

/// World transform of the objects that are placed by something other than their own parameters.
pub(super) fn placed(e: &mut Engine, id: NodeId, depth: usize) -> Option<Mat4> {
    match e.g.get(id)?.ty.ty {
        "geometry_body" => physics::placed(e, id),
        "camera_blend" => { let (a, b, k) = camera_pair(e, id)?; let (a, b) = (parts(world(e, a, depth + 1)), parts(world(e, b, depth + 1))); Some(mix(&[(a, 1.0 - k), (b, k)])) }
        "blend_object" => {
            let mut v = vec![];
            for k in ["1", "2", "3", "4"] { let w = e.pnum(id, &format!("weight{k}")).max(0.0); if let Some(t) = linked(e, id, &format!("object{k}")) { v.push((parts(world(e, t, depth + 1)), w)); } }
            let own = local(e, id); if v.iter().map(|x| x.1).sum::<f32>() > 1e-6 { Some(mix(&v) * own) } else { None }
        }
        "constraint" => {
            let (s, mut r, mut t) = parts(plain(e, id, depth));
            if let Some(a) = linked(e, id, "place") { let to = parts(world(e, a, depth + 1)).2 + e.pvec(id, "offset"); let k = e.pnum(id, "place_amount").clamp(0.0, 1.0); for (i, n) in ["follow_x", "follow_y", "follow_z"].into_iter().enumerate() { if e.pnum(id, n) > 0.5 { t[i] += (to[i] - t[i]) * k; } } }
            if let Some(a) = linked(e, id, "turn") { let to = parts(world(e, a, depth + 1)).1; let k = e.pnum(id, "turn_amount").clamp(0.0, 1.0); r = r.slerp(to, k).normalize(); }
            if let Some(a) = linked(e, id, "aim") { let d = parts(world(e, a, depth + 1)).2 - t; let k = e.pnum(id, "aim_amount").clamp(0.0, 1.0); let ax = axis_of(&e.pstr(id, "aim_axis")); if d.length_squared() > 1e-10 { r = r.slerp(aim(ax, d), k).normalize(); } }
            Some(Mat4::from_scale_rotation_translation(s, r, t))
        }
        "path_follower" => {
            let p = linked(e, id, "path")?; let line = route(e, p, id)?; let base = world(e, p, depth + 1); let own = local(e, id);
            let (at, dir) = along(&line, e.pnum(id, "position"), e.pnum(id, "loop") > 0.5)?;
            let (at, dir) = (base.transform_point3(at), base.transform_vector3(dir)); let r = if e.pnum(id, "orient") > 0.5 && dir.length_squared() > 1e-12 { let a = axis_of(&e.pstr(id, "forward")); aim(a, dir) } else { Quat::IDENTITY };
            Some(Mat4::from_rotation_translation(r, at) * own)
        }
        _ => None,
    }
}
/// Weighted average of transforms. Weights need not add up to one.
fn mix(v: &[(Trs, f32)]) -> Mat4 {
    let sum = v.iter().map(|x| x.1).sum::<f32>().max(1e-9); let first = v.first().map_or(Quat::IDENTITY, |x| x.0.1);
    let (mut s, mut t, mut q) = (Vec3::ZERO, Vec3::ZERO, glam::Vec4::ZERO);
    for ((a, r, p), w) in v { let w = w / sum; s += *a * w; t += *p * w; let r = glam::Vec4::from(*r); q += if r.dot(first.into()) < 0.0 { -r } else { r } * w; }
    // Two transforms get the even turning speed of a slerp; more use the average direction.
    let r = if let [(a, _), (b, w)] = v { a.1.slerp(b.1, w / sum) } else { Quat::from_vec4(q) };
    Mat4::from_scale_rotation_translation(s, if r.length_squared() > 1e-8 { r.normalize() } else { first }, t)
}
fn camera_pair(e: &mut Engine, id: NodeId) -> Option<(NodeId, NodeId, f32)> {
    let (base, pat) = (e.g.get(id)?.parent, e.pstr(id, "cameras")); let v: Vec<NodeId> = e.g.matches(base, &pat).into_iter().filter(|c| e.g.get(*c).is_some_and(|n| n.ty.ty == "camera")).collect(); let n = v.len(); if n == 0 { return None; }
    let p = e.pnum(id, "position"); let p = if e.pnum(id, "loop") > 0.5 { p.rem_euclid(n as f32) } else { p.clamp(0.0, (n - 1) as f32) }; let i = (p.floor() as usize).min(n - 1); let f = (p - i as f32).clamp(0.0, 1.0);
    Some((v[i], v[(i + 1) % n], if e.pnum(id, "ease") > 0.5 { f * f * (3.0 - 2.0 * f) } else { f }))
}
pub(super) fn blended_camera(e: &mut Engine, id: NodeId, aspect: f32) -> Result<Camera, String> {
    let (a, b, k) = camera_pair(e, id).ok_or_else(|| { let p = e.pstr(id, "cameras"); format!("no cameras match '{p}'") })?;
    let ortho = |e: &mut Engine, i| e.pnum(i, "ortho") > 0.5; let near = if k < 0.5 { a } else { b }; let same = ortho(e, a) == ortho(e, b);
    let mut l = [0.0; 4]; for (v, n) in l.iter_mut().zip(["fov", "near", "far", "width"]) { let (x, y) = (e.pnum(a, n), e.pnum(b, n)); *v = if same { x + (y - x) * k } else { e.pnum(near, n) }; }
    let (_, r, eye) = parts(world_matrix(e, id)); let (n, f) = (l[1].max(1e-4), l[2].max(l[1].max(1e-4) * 1.01)); let asp = aspect.max(1e-4);
    let proj = if ortho(e, near) { let w = l[3].max(1e-4); crate::render::ortho(w, w / asp, n, f) } else { crate::render::perspective(l[0].clamp(1.0, 175.0).to_radians(), asp, n, f) };
    Ok(Camera { view: Mat4::from_rotation_translation(r, eye).inverse(), proj, eye })
}
fn camera_blend(cx: &mut Cx) -> Res { let id = cx.id; blended_camera(cx.e, id, 1.0).map(|_| Out::None) }
/// Corner points of the chosen line of a mesh operator or of what a geometry draws. A closed one ends where it began.
fn route(e: &mut Engine, id: NodeId, me: NodeId) -> Option<Vec<Vec3>> {
    let m = match e.output(id, 0) { Out::Mesh(m) => m, _ => super::comp::drawn(e, id).into_iter().next()? }; let n = e.pnum(me, "line").max(0.0) as usize;
    let lines: Vec<&Prim> = m.prims.iter().filter(|p| p.v.len() > 1).collect();
    let v: Vec<Vec3> = if lines.is_empty() { m.pts.iter().map(|p| p.p).collect() } else { let p = lines[n % lines.len()]; p.v.iter().chain(p.v.first().filter(|_| p.closed)).filter_map(|i| m.pts.get(*i as usize)).map(|p| p.p).collect() };
    let v: Vec<Vec3> = v.into_iter().filter(|p| p.is_finite()).collect(); if v.is_empty() { None } else { Some(v) }
}
/// Place and direction at the fraction `u` of the length of a line.
fn along(v: &[Vec3], u: f32, wrap: bool) -> Option<(Vec3, Vec3)> {
    let total: f32 = v.windows(2).map(|w| w[0].distance(w[1])).sum(); if v.len() < 2 || total <= 0.0 { return v.first().map(|p| (*p, Vec3::ZERO)); }
    let u = if !wrap { u.clamp(0.0, 1.0) } else { u.rem_euclid(1.0) }; let mut left = u * total; let mut last = None;
    for w in v.windows(2) { let l = w[0].distance(w[1]); if l <= 0.0 { continue; } let d = (w[1] - w[0]) / l; if left <= l { return Some((w[0] + d * left, d)); } left -= l; last = Some((w[1], d)); }
    last
}
fn path_follower(cx: &mut Cx) -> Res {
    let id = cx.id; if cx.s("path").trim().is_empty() { return Err("choose a mesh with a line to follow".into()); }
    let p = linked(cx.e, id, "path").ok_or_else(|| format!("no operator called '{}'", cx.s("path")))?; route(cx.e, p, id).map(|_| Out::None).ok_or_else(|| format!("'{}' has no points to follow", cx.s("path")))
}

/// Joints of a chain of equal bones from the origin towards `to`, bending towards `pole`. Out of reach it stretches straight.
fn reach(n: usize, bone: f32, to: Vec3, pole: Vec3) -> Vec<Vec3> {
    let total = bone * n as f32; let d = to.length(); let dir = to.normalize_or(Vec3::Y);
    if d >= total * 0.9999 || n == 1 { return (0..=n).map(|i| dir * bone * i as f32).collect(); }
    let side = (pole - dir * pole.dot(dir)).try_normalize().unwrap_or_else(|| dir.any_orthonormal_vector());
    // Start on an arc bent to the wanted side, then pull both ends into place in turns.
    let mut v: Vec<Vec3> = (0..=n).map(|i| { let u = i as f32 / n as f32; dir * d * u + side * (std::f32::consts::PI * u).sin() * (total - d).max(bone * 0.1) }).collect();
    for _ in 0..64 {
        v[n] = to; for i in (0..n).rev() { let q = (v[i] - v[i + 1]).normalize_or(side); v[i] = v[i + 1] + q * bone; }
        v[0] = Vec3::ZERO; for i in 0..n { let q = (v[i + 1] - v[i]).normalize_or(side); v[i + 1] = v[i] + q * bone; }
        if v[n].distance_squared(to) < (bone * 1e-4).powi(2) { break; }
    }
    v
}
fn reach_chain(cx: &mut Cx) -> Res {
    let id = cx.id; let t = linked(cx.e, id, "target").ok_or("choose a target object")?; let (_, _, from) = parts(world_matrix(cx.e, id)); let to = parts(world_matrix(cx.e, t)).2 - from;
    let pole = match linked(cx.e, id, "bend") { Some(p) => parts(world_matrix(cx.e, p)).2 - from, None => world_matrix(cx.e, id).transform_vector3(Vec3::Z) };
    let n = cx.i("bones").clamp(1, 200) as usize; let bone = (cx.f("length") / n as f32).max(1e-4); let v = reach(n, bone, to, pole); let mid = cx.m("place") == "middle";
    let mut ch: Vec<Vec<f32>> = vec![vec![]; 9]; let mut r = Quat::IDENTITY; let mut before = Vec3::Y;
    // Each bone turns from the one before it, so the chain never twists suddenly.
    for w in v.windows(2) { let d = (w[1] - w[0]).normalize_or(before); r = (Quat::from_rotation_arc(before, d) * r).normalize(); before = d; let p = from + if mid { (w[0] + w[1]) * 0.5 } else { w[0] }; for (c, x) in ch.iter_mut().zip(p.to_array().into_iter().chain(degrees(r)).chain([1.0, bone, 1.0])) { c.push(x); } }
    let mut s = Signal::new(60.0); for (n, c) in ["tx", "ty", "tz", "rx", "ry", "rz", "sx", "sy", "sz"].into_iter().zip(ch) { s.push(n, c); }
    cx.info(if to.length() > bone * n as f32 { "the target is out of reach".into() } else { String::new() }); Ok(Out::Signal(Arc::new(s)))
}

// ---------- what components draw ----------
/// Things drawn by components other than Geometry. `m` replaces the component's own place in previews.
pub(super) fn draw(e: &mut Engine, id: NodeId, m: Option<Mat4>, out: &mut Vec<Obj>) {
    if e.pnum(id, "render") < 0.5 { return; }
    match e.g.get(id).map(|n| n.ty.ty) { Some("geometry_file") => gltf::draw(e, id, m, out), Some("geometry_body") => physics::draw(e, id, out), _ => {} }
}

// ---------- light from all around ----------
const SKY: &str = "
struct U { a: vec4f, res: vec4f, size: array<vec4f, 5> }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<uniform> p: vec4f;
@group(0) @binding(2) var held: sampler;
@group(0) @binding(3) var wrap: sampler;
@group(0) @binding(4) var pic: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f { return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0); }
const PI = 3.14159265;
fn dir(v: vec2f) -> vec3f { let a = (v.x - 0.5) * 2.0 * PI; let b = v.y * PI; return vec3f(sin(a) * sin(b), cos(b), -cos(a) * sin(b)); }
fn look(d: vec3f) -> vec3f { return textureSampleLevel(pic, wrap, vec2f(atan2(d.x, -d.z) / (2.0 * PI) + 0.5, clamp(acos(clamp(d.y, -1.0, 1.0)) / PI, 0.01, 0.99)), 0.0).rgb; }
fn safe(c: vec3f) -> vec3f { return min(max(c, vec3f(0.0)), vec3f(1000.0)); }
@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
  let uv = at.xy / u.res.xy; var sum = vec3f(0.0); var w = 0.0;
  if (p.x < 0.5) {
    let n = vec2i(clamp(ceil(u.size[0].xy / u.res.xy * 0.5), vec2f(1.0), vec2f(16.0)));
    for (var y = 0; y < n.y; y++) { for (var x = 0; x < n.x; x++) { sum += safe(textureSampleLevel(pic, held, (floor(at.xy) + (vec2f(vec2i(x, y)) + 0.5) / vec2f(n)) / u.res.xy, 0.0).rgb); } }
    return vec4f(sum / f32(n.x * n.y), 1.0);
  }
  let n = dir(uv); let side = normalize(cross(select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(n.y) > 0.9), n)); let up = cross(n, side);
  if (p.x < 1.5) {
    let a = p.y * p.y;
    for (var i = 0u; i < 128u; i++) {
      let r = f32(reverseBits(i)) * 2.3283064e-10; let f = (f32(i) + 0.5) / 128.0 * 2.0 * PI; let c = sqrt((1.0 - r) / (1.0 + (a * a - 1.0) * r)); let s = sqrt(max(1.0 - c * c, 0.0));
      let h = side * cos(f) * s + up * sin(f) * s + n * c; let l = 2.0 * dot(n, h) * h - n; let k = dot(n, l);
      if (k > 0.0) { sum += look(l) * k; w += k; }
    }
    return vec4f(sum / max(w, 1e-4), 1.0);
  }
  for (var y = 0; y < 32; y++) { for (var x = 0; x < 64; x++) { let v = (vec2f(f32(x), f32(y)) + 0.5) / vec2f(64.0, 32.0); let l = dir(v); let k = max(dot(n, l), 0.0) * sin(v.y * PI); if (k > 0.0) { sum += textureSampleLevel(pic, held, v, 0.0).rgb * k; w += k; } } }
  return vec4f(sum / max(w, 1e-4), 1.0);
}";
const MIPS: u32 = 6;
#[derive(Default)] struct SkyState { of: u64, maps: Option<(Arc<Tex>, Arc<Tex>)> }
/// Blurred copies of an all-around picture: one per roughness, and one for matt surfaces.
fn sky_maps(e: &mut Engine, pic: &Arc<Tex>) -> Result<(Arc<Tex>, Arc<Tex>), String> {
    use wgpu::*; let fmt = TextureFormat::Rgba16Float; let g = &mut e.gpu; let small = g.texture(128, 64, fmt); g.pass(SKY, &[0.0; 4], [Some(pic), None, None, None, None], Default::default(), &small)?;
    let tex = g.device.create_texture(&TextureDescriptor { label: Some("reflections"), size: Extent3d { width: 512, height: 256, depth_or_array_layers: 1 }, mip_level_count: MIPS, sample_count: 1, dimension: TextureDimension::D2, format: fmt, usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT, view_formats: &[] });
    for l in 0..MIPS { let t = Tex { tex: tex.clone(), view: tex.create_view(&TextureViewDescriptor { base_mip_level: l, mip_level_count: Some(1), ..Default::default() }), w: 512 >> l, h: 256 >> l, fmt }; g.pass(SKY, &[(l > 0) as u8 as f32, l as f32 / (MIPS - 1) as f32, 0.0, 0.0], [Some(if l == 0 { pic } else { &small }), None, None, None, None], Default::default(), &t)?; }
    let soft = g.texture(32, 16, fmt); g.pass(SKY, &[2.0, 0.0, 0.0, 0.0], [Some(&small), None, None, None, None], Default::default(), &soft)?;
    let view = tex.create_view(&Default::default()); Ok((Arc::new(Tex { tex, view, w: 512, h: 256, fmt }), Arc::new(soft)))
}
fn sky_of(e: &mut Engine, id: NodeId) -> Result<(Env, Option<Arc<Tex>>), String> {
    let path = e.pstr(id, "image"); if path.trim().is_empty() { return Err("choose an all-around (equirectangular) image".into()); }
    let t = linked(e, id, "image").ok_or_else(|| format!("no operator called '{path}'"))?; let Out::Image(pic) = e.output(t, 0) else { return Err(format!("'{path}' has no picture yet")) };
    let of = e.version(t, 0); let mut st: Box<SkyState> = e.rt.entry(id).or_default().state.take().and_then(|s| s.downcast().ok()).unwrap_or_default();
    if st.of != of || st.maps.is_none() { st.maps = Some(sky_maps(e, &pic)?); st.of = of; }
    let (glossy, soft) = st.maps.clone().unwrap(); e.rt.entry(id).or_default().state = Some(st);
    let d = e.pnum(id, "dimmer").max(0.0); let turn = e.pnum(id, "turn") / 360.0;
    Ok((Env { glossy, soft, k: [e.pnum(id, "colorr") * d, e.pnum(id, "colorg") * d, e.pnum(id, "colorb") * d, turn.fract()] }, (e.pnum(id, "background") > 0.5).then_some(pic)))
}
fn light_environment(cx: &mut Cx) -> Res { let id = cx.id; sky_of(cx.e, id).map(|_| Out::None) }
/// Even light, and the first working environment (with its picture when that should show), among the lights of a scene.
pub(super) fn surroundings(e: &mut Engine, ids: &[NodeId]) -> (Vec3, Option<(Env, Option<Arc<Tex>>)>) {
    let (mut fill, mut env) = (Vec3::ZERO, None);
    for i in ids { match e.g.get(*i).filter(|n| !n.bypass).map(|n| n.ty.ty) {
        Some("light_ambient") => fill += Vec3::new(e.pnum(*i, "colorr"), e.pnum(*i, "colorg"), e.pnum(*i, "colorb")) * e.pnum(*i, "dimmer").max(0.0),
        Some("light_environment") if env.is_none() => { e.cook(*i); env = sky_of(e, *i).ok(); } _ => {} } }
    (fill, env)
}
/// Put the surroundings behind everything: the inside of a big ball around the camera.
pub(super) fn sky(cam: &Camera, env: &Env, pic: &Arc<Tex>, objs: &mut Vec<Obj>) {
    static BALL: OnceLock<Arc<Mesh>> = OnceLock::new();
    let mesh = BALL.get_or_init(|| { let (w, h) = (96u32, 48u32); let mut m = Mesh::default(); for y in 0..=h { for x in 0..=w { let (u, v) = (x as f32 / w as f32, y as f32 / h as f32); let (a, b) = ((u - 0.5) * std::f32::consts::TAU, v * std::f32::consts::PI); let d = Vec3::new(a.sin() * b.sin(), b.cos(), -a.cos() * b.sin()); m.pt(d, -d, glam::Vec2::new(u, 1.0 - v)); } } for y in 0..h { for x in 0..w { let i = y * (w + 1) + x; m.poly(&[i, i + 1, i + w + 2, i + w + 1]); } } Arc::new(m) }).clone();
    // The ball reaches nearly to the far limit, read back from the projection.
    let (a, b) = (cam.proj.z_axis.z, cam.proj.w_axis.z); let far = if cam.proj.w_axis.w > 0.5 { (b - 1.0) / a } else { b / (a + 1.0) }; let r = if far.is_finite() && far.abs() > 1e-3 { far.abs() * 0.95 } else { 100.0 };
    let m = Mat4::from_translation(cam.eye) * Mat4::from_rotation_y(env.k[3] * std::f32::consts::TAU) * Mat4::from_scale(Vec3::splat(r)); let [x, y, z, _] = env.k;
    objs.push(Obj { cloud: None, mesh, mat: Arc::new(Material { kind: MatKind::Flat, color: glam::Vec4::ONE, map: Some(pic.clone()), ..Default::default() }), inst: vec![Inst { m: m.to_cols_array_2d(), c: [x, y, z, 1.0] }] });
}

// ---------- animation with its own clock ----------
#[derive(Default)] struct Player { t: f64, dir: f64, cue: Option<f64>, at: u64, done: bool }
pub(super) fn animation_time(e: &mut Engine, id: NodeId) -> Option<f32> { e.cook(id); e.rt.get(&id)?.state.as_ref()?.downcast_ref::<Player>().map(|p| p.t as f32) }
/// Move an animation's clock, for the curve editor.
pub fn animation_seek(e: &mut Engine, id: NodeId, t: f32) { if let Some(p) = e.rt.get_mut(&id).and_then(|r| r.state.as_mut()).and_then(|s| s.downcast_mut::<Player>()) { p.t = t.max(0.0) as f64; p.done = false; } }
fn animation(cx: &mut Cx) -> Res {
    use super::signal as sg; let k = sg::parse_keys(&cx.node().text); if k.is_empty() { return Err("no keys yet: press E to open the curve editor".into()); }
    let end = k.iter().map(|k| k.t).fold(0.0, f32::max) as f64; let mut p: Box<Player> = cx.take(); if p.dir == 0.0 { p.dir = 1.0; p.t = cx.f("start") as f64; }
    let cue = cx.v("cue").num(); if p.cue.is_some_and(|c| c != cue) { p.t = cx.f("start") as f64; p.dir = 1.0; p.done = false; } else if cx.b("play") && p.at != 0 { p.t += cx.e.dt as f64 * cx.f("speed") as f64 * p.dir * (cx.e.abs_frame != p.at) as u8 as f64; }
    p.cue = Some(cue); p.at = cx.e.abs_frame.max(1); if !p.t.is_finite() { p.t = 0.0; }
    match cx.m("extend") {
        "loop" if end > 0.0 => p.t = p.t.rem_euclid(end),
        "mirror" if end > 0.0 => { let m = p.t.rem_euclid(end * 2.0); if m > end { p.t = end * 2.0 - m; p.dir = -p.dir; } else { p.t = m; } }
        _ => { let (a, b) = (0.0, end); p.done = (p.t >= b && cx.f("speed") >= 0.0) || (p.t <= a && cx.f("speed") < 0.0); p.t = p.t.clamp(a, b); } }
    let t = p.t as f32; let mut s = Signal::single(60.0, sg::key_channels(&k).into_iter().map(|n| { let v = sg::eval_keys(&k, &n, t); (n, v) }));
    if cx.b("extras") { for (n, v) in [("play_time", t), ("play_fraction", if end > 0.0 { (p.t / end) as f32 } else { 0.0 }), ("play_done", p.done as u8 as f32)] { s.push(n, vec![v]); } s.dedup(); }
    cx.put(p); Ok(Out::Signal(Arc::new(s)))
}

fn named(mut d: OpDef, l: &str) -> OpDef { d.label = l.into(); d }
pub fn register(v: &mut Vec<OpDef>) {
    let axes = "-z x y z -x -y";
    v.extend([
        named(def(C, "light_ambient", "3D", "Even light from everywhere, so that shadows are never fully black. A Render operator picks it up from its Lights list.", nothing).color("color", "Color", [1.0; 4]).f("dimmer", "Intensity", 0.2, 0.0, 2.0), "Ambient light"),
        named(def(C, "light_environment", "3D", "Lights and reflects the scene with an all-around (equirectangular) image. A Render operator uses the first one in its Lights list.", light_environment).op("image", "Image").color("color", "Tint", [1.0; 4]).f("dimmer", "Intensity", 1.0, 0.0, 4.0).f("turn", "Turn", 0.0, -180.0, 180.0).tog("background", "Show behind the scene", false), "Environment light"),
        def(C, "camera_blend", "3D", "Moves smoothly between cameras: position 0 is the first, 1 the second, 1.5 halfway to the third.", camera_blend).str("cameras", "Cameras", "camera*").f("position", "Position", 0.0, 0.0, 4.0).tog("ease", "Slow at each camera", true).tog("loop", "Back to the first after the last", false),
        def(C, "blend_object", "3D", "An invisible object placed between up to four others, by weight. Its own transform is added on top.", nothing).object().page("Blend").op("object1", "Object 1").f("weight1", "Weight 1", 1.0, 0.0, 1.0).op("object2", "Object 2").f("weight2", "Weight 2", 1.0, 0.0, 1.0).op("object3", "Object 3").f("weight3", "Weight 3", 0.0, 0.0, 1.0).op("object4", "Object 4").f("weight4", "Weight 4", 0.0, 0.0, 1.0),
        def(C, "constraint", "3D", "An invisible object that copies the place or rotation of others, or keeps pointing at one. Make it the parent of what should follow.", nothing).object()
            .page("Constrain").op("place", "Stay at").f("place_amount", "Amount", 1.0, 0.0, 1.0).tog("follow_x", "Follow in X", true).tog("follow_y", "Follow in Y", true).tog("follow_z", "Follow in Z", true).vec("offset", "Offset", "xyz", &[0.0], -5.0, 5.0).op("turn", "Turn like").f("turn_amount", "Amount", 1.0, 0.0, 1.0).op("aim", "Point at").f("aim_amount", "Amount", 1.0, 0.0, 1.0).menu("aim_axis", "Pointing side", axes),
        def(C, "path_follower", "3D", "An invisible object that travels along a line of a mesh. Make it the parent of what should ride along, or a camera's.", path_follower).xf().page("Path").op("path", "Line mesh").int("line", "Which line", 0, 0, 20).f("position", "Position", 0.0, 0.0, 1.0).tog("loop", "Start over past the end", true).tog("orient", "Turn with the line", true).menu("forward", "Forward side", axes),
        def(C, "reach_chain", "3D", "Bends a chain of equal bones from its own place to a target. Gives one sample per bone, ready for a Geometry's instances (bones point along Y).", reach_chain).gives(Family::Signal).always().object().page("Chain").op("target", "Target").op("bend", "Bend towards").int("bones", "Bones", 2, 1, 32).f("length", "Total length", 2.0, 0.01, 10.0).menu("place", "Origin of each bone", "middle start"),
        def(C, "animation", "Time", "Animation curves that play on their own: start, pause, repeat and restart without the timeline.", animation).gives(Family::Signal).active().text("# channel,seconds,value,interp\nchan1,0,0,smooth\nchan1,2,1,smooth\nchan1,4,0,smooth\n").tog("play", "Play", true).pulse("cue", "Restart").f("start", "Start at", 0.0, 0.0, 10.0).f("speed", "Speed", 1.0, -2.0, 4.0).menu("extend", "At the end", "loop hold mirror").tog("extras", "Add time channels", false),
        def(C, "annotation", "Network", "A titled frame behind the operators, to group and explain them. Dragging its title moves what lies on it.", nothing).str("title", "Title", "Note").str("note", "Text", "").color("tint", "Color", [0.35, 0.55, 0.75, 0.25]).f("size", "Text size", 13.0, 8.0, 48.0).tog("carry", "Move what lies on it", true),
    ]);
    gltf::register(v); physics::register(v); widgets::register(v);
}

#[cfg(test)]
mod tests {
    use super::*; use crate::graph::ROOT;
    fn engine() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")); e.offline = true; e }
    fn add(e: &mut Engine, p: NodeId, ty: &str, n: &str) -> NodeId { e.g.create(p, ty, Some(n), [0.0, e.g.nodes.len() as f32]).unwrap() }
    fn set(e: &mut Engine, id: NodeId, v: &[(&str, f64)]) { for (n, v) in v { assert!(e.g.get_mut(id).unwrap().set(n, Value::Num(*v)), "no parameter {n}"); } }
    fn txt(e: &mut Engine, id: NodeId, v: &[(&str, &str)]) { for (n, v) in v { assert!(e.g.get_mut(id).unwrap().set(n, Value::Str(v.to_string())), "no parameter {n}"); } }
    fn at(e: &mut Engine, id: NodeId) -> Vec3 { world_matrix(e, id).w_axis.truncate() }
    fn near(a: Vec3, b: Vec3) { assert!(a.distance(b) < 1e-3, "{a} is not {b}"); }
    fn sig(e: &mut Engine, id: NodeId) -> Arc<Signal> { let o = e.output(id, 0); assert_eq!(e.error(id), None); let Out::Signal(s) = o else { panic!() }; s }
    fn null(e: &mut Engine, n: &str, x: f64, y: f64, z: f64) -> NodeId { let i = add(e, ROOT, "null_object", n); set(e, i, &[("tx", x), ("ty", y), ("tz", z)]); i }
    fn mine() -> Vec<&'static OpDef> { let mut v = vec![]; register(&mut v); let n: Vec<&str> = v.iter().map(|d| d.ty).collect(); all().iter().filter(|d| n.contains(&d.ty)).collect() }

    #[test] fn everything_cooks_with_defaults_and_odd_values() {
        let mut e = engine(); let names: std::collections::HashSet<_> = all().iter().map(|d| d.ty).collect(); assert_eq!(names.len(), all().len(), "names are unique"); let mut ids = vec![]; for d in mine() { ids.push(e.g.create(ROOT, d.ty, None, [0.0; 2]).unwrap()); } let c = add(&mut e, ROOT, "camera", "camera1"); let _ = c;
        for round in 0..4 { for i in &ids { for k in 0..e.g.nodes[i].params.len() { let p = &mut e.g.get_mut(*i).unwrap().params[k]; if let Value::Num(_) = p.value { p.value = Value::Num([p.def.default.num(), -1e9, 1e9, f64::NAN][round]); } } } for _ in 0..2 { e.step(1.0 / 60.0); for i in &ids { e.output(*i, 0); world_matrix(&mut e, *i); super::super::comp::panel_layout(&mut e, *i); super::super::comp::preview_scene(&mut e, *i, crate::render::orbit(0.0, 0.0, 3.0, Vec3::ZERO, 1.0)); } e.finish(); } }
        for d in mine() { assert!(d.help.ends_with('.') && !d.params.iter().any(|p| p.label.is_empty()), "{}", d.ty); }
    }
    #[test] fn cameras_blend() {
        let mut e = engine(); for (n, x, fov) in [("camera1", 0.0, 40.0), ("camera2", 4.0, 60.0), ("camera3", 4.0, 60.0)] { let c = add(&mut e, ROOT, "camera", n); set(&mut e, c, &[("tx", x), ("tz", 0.0), ("fov", fov), ("ry", if n == "camera3" { 90.0 } else { 0.0 })]); } let b = add(&mut e, ROOT, "camera_blend", "mix");
        set(&mut e, b, &[("position", 0.5)]); near(at(&mut e, b), Vec3::X * 2.0); let c = super::super::comp::camera_of(&mut e, b, 1.0).unwrap(); near(c.eye, Vec3::X * 2.0); assert!((c.proj.y_axis.y - 1.0 / 25f32.to_radians().tan()).abs() < 1e-3); set(&mut e, b, &[("position", 1.5)]); near(-world_matrix(&mut e, b).z_axis.truncate(), Vec3::new(-0.70711, 0.0, -0.70711)); set(&mut e, b, &[("position", 9.0)]); near(at(&mut e, b), Vec3::X * 4.0); set(&mut e, b, &[("position", 2.5), ("loop", 1.0)]); near(at(&mut e, b), Vec3::X * 2.0);
        txt(&mut e, b, &[("cameras", "none*")]); assert!(super::super::comp::camera_of(&mut e, b, 1.0).is_err());
    }
    #[test] fn objects_follow_each_other() {
        let mut e = engine(); null(&mut e, "a", 0.0, 0.0, 0.0); let b = null(&mut e, "b", 4.0, 2.0, 0.0); let m = add(&mut e, ROOT, "blend_object", "m"); txt(&mut e, m, &[("object1", "a"), ("object2", "b")]); near(at(&mut e, m), Vec3::new(2.0, 1.0, 0.0)); set(&mut e, m, &[("weight1", 0.25), ("weight2", 0.75), ("ty", 1.0)]); near(at(&mut e, m), Vec3::new(3.0, 2.5, 0.0));
        let c = add(&mut e, ROOT, "constraint", "c"); set(&mut e, c, &[("ty", 5.0)]); txt(&mut e, c, &[("place", "b")]); set(&mut e, c, &[("follow_y", 0.0), ("offsetz", 1.0)]); near(at(&mut e, c), Vec3::new(4.0, 5.0, 1.0)); set(&mut e, c, &[("place_amount", 0.5)]); near(at(&mut e, c), Vec3::new(2.0, 5.0, 0.5));
        txt(&mut e, c, &[("place", ""), ("aim", "b"), ("aim_axis", "x")]); near(world_matrix(&mut e, c).x_axis.truncate(), Vec3::new(4.0, -3.0, 0.0) / 5.0); set(&mut e, b, &[("rz", 90.0)]); txt(&mut e, c, &[("aim", ""), ("turn", "b")]); near(world_matrix(&mut e, c).x_axis.truncate(), Vec3::Y); set(&mut e, c, &[("turn_amount", 0.5)]); near(world_matrix(&mut e, c).x_axis.truncate(), Vec3::new(0.70711, 0.70711, 0.0));
        txt(&mut e, b, &[("parent", "c")]); assert!(world_matrix(&mut e, c).is_finite(), "a loop of links ends quietly");
    }
    #[test] fn paths_are_followed_evenly() {
        let v = [Vec3::ZERO, Vec3::X, Vec3::X, Vec3::new(1.0, 3.0, 0.0)]; let (p, d) = along(&v, 0.625, false).unwrap(); near(p, Vec3::new(1.0, 1.5, 0.0)); near(d, Vec3::Y); near(along(&v, 7.0, false).unwrap().0, v[3]); near(along(&v, -0.25, true).unwrap().0, Vec3::new(1.0, 2.0, 0.0)); assert!(along(&[], 0.5, true).is_none());
        let mut e = engine(); let g = add(&mut e, ROOT, "geometry", "g"); set(&mut e, g, &[("tz", 2.0)]); let l = add(&mut e, g, "line", "l"); let Out::Mesh(m) = e.output(l, 0) else { panic!() }; let (a, b) = (m.pts[0].p, m.pts[m.pts.len() - 1].p); let f = add(&mut e, ROOT, "path_follower", "f"); txt(&mut e, f, &[("path", "g/l")]); set(&mut e, f, &[("position", 0.25), ("loop", 0.0)]); near(at(&mut e, f), a.lerp(b, 0.25) + Vec3::Z * 2.0); near(-world_matrix(&mut e, f).z_axis.truncate(), (b - a).normalize()); e.step(0.01); e.output(f, 0); assert_eq!(e.error(f), None); txt(&mut e, f, &[("path", "g")]); near(at(&mut e, f), a.lerp(b, 0.25) + Vec3::Z * 2.0);
    }
    #[test] fn chains_reach_their_target() {
        for n in [2, 3, 8] { let bone = 2.0 / n as f32; for to in [Vec3::new(1.0, 0.5, 0.2), Vec3::new(0.1, 0.0, 0.0), Vec3::Y * 1.99] { let v = reach(n, bone, to, Vec3::Z); assert!(v[n].distance(to) < 0.01 && v[0].length() < 1e-5, "{n} bones to {to}: {}", v[n]); for w in v.windows(2) { assert!((w[0].distance(w[1]) - bone).abs() < 1e-3); } } } let v = reach(2, 1.0, Vec3::X, Vec3::Y); assert!(v[1].y > 0.5, "bends to the wanted side: {}", v[1]); near(reach(3, 1.0, Vec3::X * 9.0, Vec3::Y)[3], Vec3::X * 3.0);
        let mut e = engine(); null(&mut e, "t", 0.0, 9.0, 0.0); let c = add(&mut e, ROOT, "reach_chain", "c"); txt(&mut e, c, &[("target", "t")]); set(&mut e, c, &[("tx", 0.0)]); let s = sig(&mut e, c); assert_eq!(s.len(), 2); assert_eq!(s.get("ty").unwrap().v, [0.5, 1.5]); assert_eq!(s.val("sy"), Some(1.0));
    }
    #[test] fn degrees_match_the_rotate_parameters() { for r in [Vec3::new(10.0, 20.0, 30.0), Vec3::new(-80.0, 45.0, 170.0), Vec3::new(0.0, 90.0, 0.0)] { let m = matrix(Vec3::ZERO, r, Vec3::ONE); let d = degrees(parts(m).1); assert!(matrix(Vec3::ZERO, d.into(), Vec3::ONE).abs_diff_eq(m, 1e-3), "{r}"); } }
    #[test] fn animation_has_its_own_clock() {
        let mut e = engine(); e.playing = false; let a = add(&mut e, ROOT, "animation", "a"); e.g.get_mut(a).unwrap().text = "x,0,0,linear\nx,2,2,linear".into(); let go = |e: &mut Engine, n: usize| for _ in 0..n { e.step(0.1); e.finish(); }; let x = |e: &mut Engine| sig(e, a).val("x").unwrap(); go(&mut e, 11); assert!((x(&mut e) - 1.0).abs() < 1e-3, "{}", x(&mut e)); go(&mut e, 15); assert!((x(&mut e) - 0.5).abs() < 1e-3);
        set(&mut e, a, &[("play", 0.0)]); go(&mut e, 5); assert!((x(&mut e) - 0.5).abs() < 1e-3); e.pulse(a, "cue"); go(&mut e, 1); assert_eq!(x(&mut e), 0.0); set(&mut e, a, &[("play", 1.0), ("extras", 1.0)]); txt(&mut e, a, &[("extend", "mirror")]); go(&mut e, 25); assert!((x(&mut e) - 1.5).abs() < 1e-3, "{}", x(&mut e)); txt(&mut e, a, &[("extend", "hold")]); go(&mut e, 40); assert_eq!(x(&mut e), 0.0, "still running backwards after a mirror"); e.pulse(a, "cue"); go(&mut e, 40); assert_eq!((x(&mut e), sig(&mut e, a).val("play_done")), (2.0, Some(1.0)));
        animation_seek(&mut e, a, 0.5); assert_eq!(crate::ops::signal::keyframe_time(&mut e, a, &[]), Some(0.5));
    }
    #[test] fn surroundings_light_the_scene() {
        let mut e = engine(); let g = add(&mut e, ROOT, "geometry", "geometry1"); add(&mut e, g, "box", "b"); let m = add(&mut e, ROOT, "pbr", "m"); set(&mut e, m, &[("rough", 1.0), ("colorr", 1.0), ("colorg", 1.0), ("colorb", 1.0)]); txt(&mut e, g, &[("material", "m")]); add(&mut e, ROOT, "camera", "camera1"); let r = add(&mut e, ROOT, "render", "render1"); set(&mut e, r, &[("resw", 64.0), ("resh", 64.0)]);
        for n in ["ambientr", "ambientg", "ambientb"] { set(&mut e, r, &[(n, 0.0)]); } let shot = |e: &mut Engine| { e.step(0.01); let o = e.output(r, 0); assert_eq!(e.error(r), None); let Out::Image(t) = o else { panic!() }; let p = e.gpu.read(&t).unwrap(); e.finish(); p }; let mid = 32 * 64 + 32;
        let a = add(&mut e, ROOT, "light_ambient", "light1"); set(&mut e, a, &[("dimmer", 0.5), ("colorb", 0.0)]); let c = shot(&mut e)[mid]; assert!((c[0] - 0.5).abs() < 0.01 && c[2] < 0.01, "{c:?}"); e.g.get_mut(a).unwrap().bypass = true;
        // White all around gives a white box, evenly.
        let w = add(&mut e, ROOT, "constant_image", "white"); let l = add(&mut e, ROOT, "light_environment", "light2"); txt(&mut e, l, &[("image", "white")]); let c = shot(&mut e)[mid]; assert_eq!(e.error(l), None); assert!(c[0] > 0.85 && c[0] < 1.1 && (c[0] - c[2]).abs() < 0.01, "{c:?}"); let _ = w;
        // Light only from the camera's side (+Z, the outer quarters of the image), then turned to the back.
        let s = add(&mut e, ROOT, "shader", "sky"); e.g.get_mut(s).unwrap().text = "fn image(uv: vec2f) -> vec4f { return vec4f(vec3f(step(0.25, abs(uv.x - 0.5))), 1.0); }".into(); set(&mut e, s, &[("resw", 256.0), ("resh", 128.0)]); txt(&mut e, l, &[("image", "sky")]); let front = shot(&mut e); assert_eq!(e.error(s), None); set(&mut e, l, &[("turn", 180.0)]); let back = shot(&mut e); assert!(front[mid][0] > 0.8 && back[mid][0] < 0.15, "{:?} {:?}", front[mid], back[mid]);
        // Seen behind the box: the camera looks to -Z.
        assert!(front[0][3] < 0.01); set(&mut e, l, &[("background", 1.0)]); let p = shot(&mut e); assert!(p[2][0] > 0.9 && p[2][3] > 0.99, "{:?}", p[2]); set(&mut e, l, &[("turn", 0.0)]); let p = shot(&mut e); assert!(p[2][0] < 0.1 && p[2][3] > 0.99, "{:?}", p[2]);
        // Mirrors show it, rough surfaces blur it.
        set(&mut e, m, &[("rough", 0.0), ("metal", 1.0)]); let c = shot(&mut e)[mid]; assert!(c[0] > 0.8, "{c:?}");
    }
}
