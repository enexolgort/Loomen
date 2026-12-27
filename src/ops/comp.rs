//! Components: containers, 3D objects, materials and panels, plus everything needed to turn them into a renderable scene.
use super::*;
use crate::data::*;
use crate::engine::Engine;
use crate::graph::{NodeId, ROOT};
use crate::points::Cloud;
use crate::render::{Camera, Inst, Light, Obj, Scene, look_at, ortho, perspective};
use glam::{Mat4, Vec3, Vec4};

const C: Family = Family::Component;
const M: Family = Family::Material;
const SCENE_SRC: &str = include_str!("../shaders/scene.wgsl");
const OBJECTS: [&str; 13] = ["geometry", "camera", "light", "null_object", "geometry_file", "geometry_body", "camera_blend", "blend_object", "constraint", "path_follower", "reach_chain", "force", "force_impulse"];
const PANELS: [&str; 7 + super::comp_more::widgets::KINDS.len()] = { let mut a = ["panel"; 7 + super::comp_more::widgets::KINDS.len()]; let old = ["panel", "button", "slider", "knob", "xypad", "label", "field"]; let mut i = 0; while i < a.len() { a[i] = if i < 7 { old[i] } else { super::comp_more::widgets::KINDS[i - 7] }; i += 1; } a };
const MAX_REPLICAS: usize = 500;
const MAX_INSTANCES: usize = 1_000_000;

pub(super) fn nothing(_: &mut Cx) -> Res { Ok(Out::None) }

// ---------- transforms ----------
fn is_object(e: &Engine, id: NodeId) -> bool { e.g.get(id).is_some_and(|n| OBJECTS.contains(&n.ty.ty)) }
/// Operator named by a path parameter of a component: looked up beside it, then inside it.
pub(super) fn linked(e: &mut Engine, id: NodeId, param: &str) -> Option<NodeId> {
    let p = e.pstr(id, param);
    let base = e.g.get(id)?.parent;
    e.g.resolve(base, &p).or_else(|| e.g.resolve(id, &p)).filter(|t| *t != id)
}
pub(super) fn local(e: &mut Engine, id: NodeId) -> Mat4 { let k = e.pnum(id, "scale"); matrix(e.pvec(id, "t"), e.pvec(id, "r"), e.pvec(id, "s") * k) }
/// Full transform of a component: its own, then its `parent` link or the components around it.
pub fn world_matrix(e: &mut Engine, id: NodeId) -> Mat4 { world(e, id, 0) }
pub(super) fn world(e: &mut Engine, id: NodeId, depth: usize) -> Mat4 {
    let Some(n) = e.g.get(id) else { return Mat4::IDENTITY };
    let outer = n.parent;
    // Parent links can form a loop; give up quietly rather than recurse forever.
    if id == ROOT || depth > 64 { return Mat4::IDENTITY; }
    if !is_object(e, id) { return world(e, outer, depth + 1); }
    let up = match linked(e, id, "parent") { Some(p) => p, None => outer };
    let m = match super::comp_more::placed(e, id, depth) { Some(m) => m, None => world(e, up, depth + 1) * local(e, id) };
    let Some(t) = linked(e, id, "lookat") else { return m };
    let (to, from) = (world(e, t, depth + 1).w_axis.truncate(), m.w_axis.truncate());
    if (to - from).length_squared() < 1e-10 { return m; }
    let (s, _, _) = m.to_scale_rotation_translation();
    look_at(from, to, Vec3::Y).inverse() * Mat4::from_scale(s)
}

// ---------- cameras and lights ----------
pub fn camera_of(e: &mut Engine, id: NodeId, aspect: f32) -> Result<Camera, String> {
    let n = e.g.get(id).ok_or("camera no longer exists")?;
    if n.ty.ty == "camera_blend" { return super::comp_more::blended_camera(e, id, aspect); }
    if n.ty.ty != "camera" { return Err(format!("{} is not a camera", n.name)); }
    let (_, r, eye) = world_matrix(e, id).to_scale_rotation_translation();
    let near = e.pnum(id, "near").max(1e-4);
    let far = e.pnum(id, "far").max(near * 1.01);
    let proj = if e.pnum(id, "ortho") > 0.5 { let w = e.pnum(id, "width").max(1e-4); ortho(w, w / aspect.max(1e-4), near, far) } else { perspective(e.pnum(id, "fov").clamp(1.0, 175.0).to_radians(), aspect.max(1e-4), near, far) };
    Ok(Camera { view: Mat4::from_rotation_translation(r.normalize(), eye).inverse(), proj, eye })
}
fn light_of(e: &mut Engine, id: NodeId) -> Light {
    let m = world_matrix(e, id);
    let kind = match e.pstr(id, "kind").as_str() { "directional" => 0.0, "spot" => 2.0, _ => 1.0 };
    let dir = (-m.z_axis.truncate()).normalize_or(Vec3::NEG_Z);
    let outer = (e.pnum(id, "cone") * 0.5).clamp(0.5, 89.0);
    let inner = outer * (1.0 - e.pnum(id, "soft").clamp(0.0, 1.0)) - 0.01;
    let d = e.pnum(id, "dimmer");
    Light { pos: m.w_axis.truncate().extend(kind).to_array(), dir: dir.extend(0.0).to_array(), color: [e.pnum(id, "colorr") * d, e.pnum(id, "colorg") * d, e.pnum(id, "colorb") * d, 1.0], extra: [e.pnum(id, "range").max(0.0), outer.to_radians().cos(), inner.to_radians().cos(), 0.0] }
}

// ---------- geometry ----------
pub(super) fn drawn(e: &mut Engine, id: NodeId) -> Vec<Arc<Mesh>> {
    let kids = e.g.get(id).map_or(vec![], |n| n.children.clone());
    let mut ids: Vec<NodeId> = kids.iter().copied().filter(|k| e.g.get(*k).is_some_and(|n| n.family() == Family::Mesh && n.display)).collect();
    if ids.is_empty() { ids.extend(e.g.ports(id, "out").into_iter().find(|p| e.g.get(*p).is_some_and(|n| n.family() == Family::Mesh))); }
    ids.into_iter().filter_map(|i| if let Out::Mesh(m) = e.output(i, 0) { Some(m) } else { None }).collect()
}
/// Displayed Points operators inside a geometry, or its Points output.
fn drawn_points(e: &mut Engine, id: NodeId) -> Vec<NodeId> {
    let Some(n) = e.g.get(id) else { return vec![] };
    let is = |k: &NodeId, f: Family| e.g.get(*k).is_some_and(|n| n.family() == f);
    let shown: Vec<NodeId> = n.children.iter().copied().filter(|k| e.g.get(*k).is_some_and(|n| n.display && matches!(n.family(), Family::Mesh | Family::Points))).collect();
    if shown.is_empty() { return e.g.ports(id, "out").into_iter().find(|p| is(p, Family::Points)).into_iter().collect(); }
    shown.into_iter().filter(|k| is(k, Family::Points)).collect()
}
fn unlit() -> Arc<Material> { Arc::new(Material { kind: MatKind::Flat, color: Vec4::ONE, ..Default::default() }) }
/// The points of an operator, placed by `world`.
fn cloud(e: &mut Engine, id: NodeId, world: Mat4) -> Option<Cloud> {
    let Out::Points(pts) = e.output(id, 0) else { return None };
    let (ver, now) = (e.version(id, 0), e.offline);
    let (c, h) = e.gpu.bounds(id as u64, ver, &pts, now);
    let h = world.x_axis.truncate().abs() * h.x + world.y_axis.truncate().abs() * h.y + world.z_axis.truncate().abs() * h.z;
    Some(Cloud { pts, world, look: None, sprite: false, bounds: (world.transform_point3(c), h) })
}
/// What the viewer's framing depends on besides the operator itself: points move their bounds late.
pub fn framing(e: &mut Engine, id: NodeId, o: &Out) -> u64 {
    let Out::Points(p) = o else { return 0 };
    let (ver, now) = (e.version(id, 0), e.offline); let (c, h) = e.gpu.bounds(id as u64, ver, p, now);
    crate::gpu::hash([c.x, c.y, c.z, h.x, h.y, h.z].map(f32::to_bits))
}
pub(super) fn instances(e: &mut Engine, id: NodeId) -> Option<Vec<Inst>> {
    let src = linked(e, id, "instances")?;
    let names: Vec<String> = ["tx", "ty", "tz", "rx", "ry", "rz", "sx", "sy", "sz", "r", "g", "b", "a"].iter().map(|k| e.pstr(id, &format!("i_{k}"))).collect();
    let target = linked(e, id, "i_lookat").map(|t| world_matrix(e, t).w_axis.truncate());
    // Column `k` of the source, one value per instance.
    let (n, cols): (usize, Vec<Option<Vec<f32>>>) = match e.output(src, 0) {
        Out::Signal(s) => (s.len(), names.iter().map(|n| s.get(n).map(|c| c.v.clone())).collect()),
        Out::Data(t) => { let g = t.grid(); let head = g.first()?.clone(); (g.len() - 1, names.iter().map(|n| head.iter().position(|h| h == n).map(|c| g[1..].iter().map(|r| r.get(c).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)).collect())).collect()) }
        Out::Mesh(m) => { let f = |g: fn(&Point) -> f32| Some(m.pts.iter().map(g).collect::<Vec<f32>>()); (m.pts.len(), vec![f(|p| p.p.x), f(|p| p.p.y), f(|p| p.p.z), None, None, None, f(|p| p.size), f(|p| p.size), f(|p| p.size), f(|p| p.c.x), f(|p| p.c.y), f(|p| p.c.z), f(|p| p.c.w)]) }
        _ => return Some(vec![]),
    };
    let at = |k: usize, i: usize, d: f32| cols[k].as_ref().and_then(|c| c.get(i)).copied().unwrap_or(d);
    Some((0..n.min(MAX_INSTANCES)).map(|i| {
        let t = Vec3::new(at(0, i, 0.0), at(1, i, 0.0), at(2, i, 0.0));
        // A lone sx channel scales uniformly.
        let sx = at(6, i, 1.0); let s = Vec3::new(sx, at(7, i, if cols[7].is_none() && cols[8].is_none() { sx } else { 1.0 }), at(8, i, if cols[7].is_none() && cols[8].is_none() { sx } else { 1.0 }));
        let r = Vec3::new(at(3, i, 0.0), at(4, i, 0.0), at(5, i, 0.0));
        let m = match target { Some(to) if (to - t).length_squared() > 1e-10 => look_at(t, to, Vec3::Y).inverse() * matrix(Vec3::ZERO, r, s), _ => matrix(t, r, s) };
        Inst { m: m.to_cols_array_2d(), c: [at(9, i, 1.0), at(10, i, 1.0), at(11, i, 1.0), at(12, i, 1.0)] }
    }).collect())
}
pub(super) fn material_of(e: &mut Engine, id: NodeId) -> Arc<Material> {
    match linked(e, id, "material").map(|t| e.output(t, 0)) { Some(Out::Material(m)) => m, _ => Arc::new(Material::default()) }
}
/// Components with something of their own to show in 3D.
pub fn draws(ty: &str) -> bool { matches!(ty, "geometry" | "geometry_file" | "geometry_body") }
/// Everything a geometry draws, placed by `m`. Geometry nested inside it comes along.
pub(super) fn collect(e: &mut Engine, id: NodeId, m: Option<Mat4>, seen: &mut std::collections::HashSet<NodeId>, out: &mut Vec<Obj>) {
    let Some(n) = e.g.get(id) else { return };
    let (ty, kids, bypass) = (n.ty.ty, n.children.clone(), n.bypass);
    if bypass || !n.is_comp() || !seen.insert(id) { return; }
    if ty == "geometry" {
        if e.pnum(id, "render") < 0.5 { return; }
        let w = m.unwrap_or_else(|| world_matrix(e, id));
        let mat = material_of(e, id);
        let inst: Vec<Inst> = match instances(e, id) {
            Some(v) => v.into_iter().map(|i| Inst { m: (w * Mat4::from_cols_array_2d(&i.m)).to_cols_array_2d(), c: i.c }).collect(),
            None => vec![Inst { m: w.to_cols_array_2d(), c: [1.0; 4] }],
        };
        let spots = linked(e, id, "instances").and_then(|s| cloud(e, s, w));
        let look = linked(e, id, "i_lookat").map(|t| world_matrix(e, t).w_axis.truncate());
        for mesh in drawn(e, id) {
            let cloud = spots.clone().map(|c| { let (a, b) = mesh.bounds(); let k = w.x_axis.truncate().length(); Cloud { bounds: (c.bounds.0, c.bounds.1 + a.abs().max(b.abs()).length() * k), look, ..c } });
            out.push(Obj { mesh, mat: mat.clone(), inst: if cloud.is_some() { vec![] } else { inst.clone() }, cloud });
        }
        let dots = drawn_points(e, id);
        if !dots.is_empty() {
            // Points without a material of their own look best unlit.
            let mat = if linked(e, id, "material").is_some() { mat } else { unlit() };
            let places = if spots.is_some() { vec![w] } else { inst.iter().map(|i| Mat4::from_cols_array_2d(&i.m)).take(256).collect() };
            for p in dots { for m in &places { if let Some(c) = cloud(e, p, *m) { out.push(Obj { mesh: crate::points::dot(), mat: mat.clone(), inst: vec![], cloud: Some(Cloud { sprite: true, ..c }) }); } } }
        }
    }
    else if draws(ty) { super::comp_more::draw(e, id, m, out); }
    for k in kids { if e.g.get(k).is_some_and(|c| c.is_comp()) { let km = match m { Some(m) if is_object(e, k) => Some(m * local(e, k)), m => m }; collect(e, k, km, seen, out); } }
}
/// Sphere around everything in the scene.
pub fn scene_bounds(objs: &[Obj]) -> (Vec3, f32) {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for o in objs {
        if let Some(c) = &o.cloud { let (p, r) = c.bounds; if p.is_finite() && r.is_finite() { lo = lo.min(p - r); hi = hi.max(p + r); } continue; }
        if o.mesh.pts.is_empty() { continue; }
        let (a, b) = o.mesh.bounds();
        let (c, r) = ((a + b) * 0.5, (b - a).length() * 0.5);
        for i in &o.inst {
            let m = Mat4::from_cols_array_2d(&i.m);
            let p = m.transform_point3(c);
            let k = m.x_axis.truncate().length().max(m.y_axis.truncate().length()).max(m.z_axis.truncate().length());
            if p.is_finite() && k.is_finite() { lo = lo.min(p - r * k); hi = hi.max(p + r * k); }
        }
    }
    if lo.x > hi.x { (Vec3::ZERO, 1.0) } else { ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(1e-3)) }
}
fn shadow_for(l: &Light, objs: &[Obj]) -> (Mat4, f32) {
    let (c, r) = scene_bounds(objs);
    let dir = Vec4::from_array(l.dir).truncate();
    if l.pos[3] < 0.5 { let eye = c - dir * r * 2.0; return (ortho(r * 2.0, r * 2.0, r * 0.5, r * 3.5) * look_at(eye, c, Vec3::Y), r * 0.003); }
    let eye = Vec4::from_array(l.pos).truncate();
    let d = (c - eye).length();
    let half = l.extra[1].clamp(-1.0, 1.0).acos();
    let near = (d - r).max(d * 0.02).max(0.02);
    (perspective((half * 2.0 + 0.02).min(3.0), 1.0, near, (d + r).max(near * 1.1)) * look_at(eye, eye + dir, Vec3::Y), d * half.tan() * 0.003)
}
fn headlight(cam: &Camera) -> Vec<Light> {
    let inv = cam.view.inverse();
    let f = -inv.z_axis.truncate();
    let key = (f - inv.y_axis.truncate() * 0.5 + inv.x_axis.truncate() * 0.4).normalize_or(f);
    [(key, 0.9), (-key, 0.12)].map(|(d, k)| Light { pos: [0.0; 4], dir: d.extend(0.0).to_array(), color: [k, k, k, 1.0], extra: [0.0; 4] }).to_vec()
}
pub fn build_scene(cx: &mut Cx, aspect: f32) -> Result<Scene, String> {
    let base = cx.base();
    let (gp, cp, lp) = (cx.s("geometry"), cx.s("camera"), cx.s("lights"));
    let (bg, ambient, fc, fog) = (cx.color("bg"), cx.color("ambient"), cx.color("fogcolor"), cx.f("fog").max(0.0));
    let mode = ["color", "depth", "normal", "position", "uv"].iter().position(|m| *m == cx.m("output")).unwrap_or(0) as u32;
    let overlay_wire = cx.b("wires");
    let e = &mut *cx.e;
    let cam_id = e.g.matches(base, &cp).into_iter().next().ok_or_else(|| if cp.trim().is_empty() { "choose a camera".to_string() } else { format!("no camera called '{cp}'") })?;
    let cam = camera_of(e, cam_id, aspect)?;
    let mut objs = vec![];
    let mut seen = Default::default();
    for g in e.g.matches(base, &gp) { collect(e, g, None, &mut seen, &mut objs); }
    let mut lights = vec![];
    let mut shadow = None;
    let ids = e.g.matches(base, &lp);
    let any = ids.iter().any(|i| e.g.get(*i).is_some_and(|n| n.ty.ty == "light" || n.ty.ty.starts_with("light_")));
    let (fill, env) = super::comp_more::surroundings(e, &ids);
    for i in ids {
        if lights.len() == 8 { break; }
        if e.g.get(i).is_none_or(|n| n.ty.ty != "light" || n.bypass) { continue; }
        let mut l = light_of(e, i);
        if shadow.is_none() && mode == 0 && l.pos[3] != 1.0 && e.pnum(i, "shadow") > 0.5 { l.extra[3] = 1.0; shadow = Some(shadow_for(&l, &objs)); }
        lights.push(l);
    }
    // A scene nobody lit yet still has to be visible.
    if !any { lights = headlight(&cam); }
    if let (Some((v, Some(pic))), 0) = (&env, mode) { super::comp_more::sky(&cam, v, pic, &mut objs); }
    let env = env.map(|e| e.0);
    Ok(Scene { env, objs, cam, lights, ambient: ambient.truncate() + fill, fog: fc.truncate().extend(fog), bg, mode, shadow, overlay_wire })
}
/// Scene for the viewer of a mesh operator or a geometry component, without the component's own transform.
/// Middle of the objects and the distance from which an orbiting camera sees all of them, as large as possible.
pub fn fit_view(objs: &[Obj], yaw: f32, pitch: f32, aspect: f32) -> (Vec3, f32) {
    let mut v: Vec<Vec3> = vec![]; let mut corners = |m: Mat4, a: Vec3, b: Vec3| for i in 0..8 { let p = m.transform_point3(Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z })); if p.is_finite() { v.push(p); } };
    for o in objs {
        if let Some(c) = &o.cloud { corners(Mat4::IDENTITY, c.bounds.0 - c.bounds.1, c.bounds.0 + c.bounds.1); continue; }
        if o.mesh.pts.is_empty() { continue; } let (a, b) = o.mesh.bounds(); for i in o.inst.iter().step_by((o.inst.len() / 2000).max(1)) { corners(Mat4::from_cols_array_2d(&i.m), a, b); }
    }
    let (lo, hi) = v.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p))); if v.is_empty() { return (Vec3::ZERO, 3.0); }
    let c = (lo + hi) * 0.5; let f = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()); let r = Vec3::Y.cross(f).normalize_or(Vec3::X); let u = f.cross(r); let t = 22.5f32.to_radians().tan();
    let d = v.iter().map(|p| { let q = *p - c; (q.dot(r).abs() / (t * aspect)).max(q.dot(u).abs() / t) + q.dot(f) }).fold(0.0, f32::max); (c, (d * 1.12).max(0.01))
}
pub fn preview_scene(e: &mut Engine, id: NodeId, cam: Camera) -> Option<Scene> {
    let mut objs = vec![];
    if draws(e.g.get(id)?.ty.ty) { collect(e, id, Some(Mat4::IDENTITY), &mut Default::default(), &mut objs); }
    else if let Out::Mesh(mesh) = e.output(id, 0) { objs.push(Obj { mesh, mat: Arc::new(Material::default()), inst: vec![Inst { m: Mat4::IDENTITY.to_cols_array_2d(), c: [1.0; 4] }], cloud: None }); }
    else if let Some(c) = cloud(e, id, Mat4::IDENTITY) { objs.push(Obj { mesh: crate::points::dot(), mat: unlit(), inst: vec![], cloud: Some(Cloud { sprite: true, ..c }) }); }
    else { return None; }
    let lights = headlight(&cam);
    Some(Scene { env: None, objs, cam, lights, ambient: Vec3::splat(0.18), fog: Vec4::ZERO, bg: Vec4::ZERO, mode: 0, shadow: None, overlay_wire: false })
}
pub fn material_scene(mat: Arc<Material>, aspect: f32) -> Scene {
    static S: OnceLock<Arc<Mesh>> = OnceLock::new();
    let mesh = S.get_or_init(|| {
        let (w, h) = (48u32, 24u32); let mut m = Mesh::default();
        for y in 0..=h { for x in 0..=w { let (u, v) = (x as f32 / w as f32, y as f32 / h as f32); let (a, b) = (u * std::f32::consts::TAU, v * std::f32::consts::PI); let n = Vec3::new(b.sin() * a.sin(), -b.cos(), b.sin() * a.cos()); m.pt(n, n, glam::Vec2::new(u, v)); } }
        for y in 0..h { for x in 0..w { let i = y * (w + 1) + x; m.poly(&[i, i + 1, i + w + 2, i + w + 1]); } }
        Arc::new(m)
    }).clone();
    let cam = crate::render::orbit(0.4, 0.3, 3.2, Vec3::ZERO, aspect);
    let lights = headlight(&cam);
    Scene { env: None, objs: vec![Obj { mesh, mat, inst: vec![Inst { m: Mat4::IDENTITY.to_cols_array_2d(), c: [1.0; 4] }], cloud: None }], cam, lights, ambient: Vec3::splat(0.15), fog: Vec4::ZERO, bg: Vec4::ZERO, mode: 0, shadow: None, overlay_wire: false }
}

// ---------- materials ----------
fn material(cx: &mut Cx) -> Res {
    let kind = match cx.ty.ty { "flat" | "point_sprite" => MatKind::Flat, "pbr" => MatKind::Pbr, "toon" => MatKind::Toon, "wireframe_material" => MatKind::Wire, "normals_material" => MatKind::Normals, "shader_material" => MatKind::Custom, _ => MatKind::Phong };
    let has = |cx: &Cx, n: &str| cx.node().param(n).is_some();
    let num = |cx: &Cx, n: &str, d: f32| if has(cx, n) { cx.f(n) } else { d };
    let mut maps = [None, None];
    for (slot, n) in maps.iter_mut().zip(["map", "env"]) {
        if !has(cx, n) || cx.s(n).is_empty() { continue; }
        *slot = Some(cx.refer_img(n).ok_or_else(|| format!("'{}' is not an image", cx.s(n)))?);
    }
    let [map, env] = maps;
    let code = if kind == MatKind::Custom { shader_code(cx)? } else { String::new() };
    let d = Material::default();
    Ok(Out::Material(Arc::new(Material {
        kind, color: if has(cx, "colorr") { cx.color("color") } else { Vec4::ONE }, specular: if has(cx, "specr") { cx.color("spec").truncate() } else { d.specular }, emit: if has(cx, "emitr") { cx.color("emit").truncate() } else { Vec3::ZERO },
        rough: num(cx, "rough", 0.5), metal: num(cx, "metal", 0.0), shininess: num(cx, "shine", 32.0), rim: num(cx, "rim", 0.0), map, env, code,
        user: if kind == MatKind::Custom { Vec4::new(cx.f("value0"), cx.f("value1"), cx.f("value2"), 0.0) } else { Vec4::new(0.0, 0.0, 0.0, num(cx, "size", 0.0)) },
        additive: num(cx, "additive", 0.0) > 0.5 || num(cx, "brightest", 0.0) > 0.5, brightest: num(cx, "brightest", 0.0) > 0.5, two_sided: num(cx, "twosided", 1.0) > 0.5, wire_width: num(cx, "width", 1.5),
    })))
}
/// Compile here, so mistakes show on the material itself with the user's own line numbers.
fn shader_code(cx: &mut Cx) -> Result<String, String> {
    let code = cx.node().text.clone();
    if !code.contains("fn material") { return Err("define: fn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f { ... }".into()); }
    let off = SCENE_SRC.split("//USER").next().unwrap().lines().count();
    let full = SCENE_SRC.replace("//USER", &code).replace("//CALL", "out = material(f, n, v, out);");
    cx.e.gpu.module(&full).map_err(|e| super::image::shift_lines(&e, off))?;
    Ok(code)
}
pub const MATERIAL_TEMPLATE: &str = "// Colours the surface of 3D geometry. Runs once per pixel, on the GPU.
// f.world  position in the world      f.uv  texture coordinates      f.c  point colour
// n        surface normal             v     direction to the camera  base  colour so far
// M.user.x, .y, .z   this node's Value parameters. For animation, set one to
//                    the expression  absTime.seconds
// textureSample(color_map, smp, f.uv)  samples the Color map

fn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f {
  let bands = 0.5 + 0.5 * sin(f.world.y * 20.0 + M.user.x * 4.0);
  let rim = pow(1.0 - max(dot(n, v), 0.0), 2.0);
  let light = 0.3 + 0.7 * max(dot(n, normalize(vec3f(0.4, 0.8, 0.6))), 0.0);
  let col = mix(vec3f(0.05, 0.25, 0.35), vec3f(0.95, 0.6, 0.35), bands) * light + rim * vec3f(0.3, 0.5, 0.8);
  return vec4f(col * base.rgb, base.a);
}
";

// ---------- panels ----------
#[derive(Default)] struct Seed(Option<[f32; 2]>);
/// Panel components keep their live value in `Rt::panel`; the Value parameter seeds it and re-seeds it when edited.
pub(super) fn seed(cx: &mut Cx, v: [f32; 2]) -> [f32; 3] {
    let mut st: Box<Seed> = cx.take();
    let id = cx.id;
    let p = &mut cx.e.rt.entry(id).or_default().panel;
    if st.0 != Some(v) { p[0] = v[0]; p[1] = v[1]; if cx.ty.ty == "button" { p[2] = v[0]; } st.0 = Some(v); }
    let p = *p;
    cx.put(st); p
}
pub(super) fn sig(v: Vec<(&str, f32)>) -> Res { Ok(Out::Signal(Arc::new(Signal::single(60.0, v.into_iter().map(|(n, v)| (n.to_string(), v)))))) }
fn button(cx: &mut Cx) -> Res { let v = (cx.f("value") > 0.5) as u8 as f32; let p = seed(cx, [v, 0.0]); sig(vec![("value", (p[2] > 0.5) as u8 as f32)]) }
fn unit(v: f32, lo: f32, hi: f32) -> f32 { if hi == lo { 0.0 } else { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) } }
fn slider(cx: &mut Cx) -> Res {
    let (lo, hi) = (cx.f("min"), cx.f("max"));
    let u = unit(cx.f("value"), lo, hi); let p = seed(cx, [u, 0.0]);
    let mut v = lo + (hi - lo) * p[0].clamp(0.0, 1.0);
    if cx.b("whole") { v = v.round(); }
    sig(vec![("value", v), ("state", (p[2] > 0.5) as u8 as f32)])
}
fn xypad(cx: &mut Cx) -> Res { let v = [cx.f("valuex").clamp(0.0, 1.0), cx.f("valuey").clamp(0.0, 1.0)]; let p = seed(cx, v); sig(vec![("u", p[0]), ("v", p[1]), ("state", (p[2] > 0.5) as u8 as f32)]) }
fn field(cx: &mut Cx) -> Res { Ok(Out::Data(Arc::new(Table::from_text(cx.node().text.clone())))) }

pub fn panel_image(e: &mut Engine, id: NodeId) -> Option<Arc<Tex>> {
    e.g.get(id)?.param("image")?;
    let t = linked(e, id, "image")?;
    if let Out::Image(i) = e.output(t, 0) { Some(i) } else { None }
}
/// One thing to draw and interact with. Coordinates are pixels, y down, relative to the outermost panel.
#[derive(Clone, Debug)]
pub struct PanelItem {
    pub id: NodeId, pub kind: &'static str, pub rect: [f32; 4], pub label: String,
    pub bg: [f32; 4], pub fg: [f32; 4], pub radius: f32, pub font: f32,
    /// Live u, v, pressed (write back to `Rt::panel`).
    pub value: [f32; 3],
    /// Text to display: the formatted value, or a field's contents (write back to `Node::text`).
    pub text: String,
    pub vertical: bool, pub toggle: bool, pub image: Option<Arc<Tex>>,
    /// What the newer widgets need on top.
    pub more: super::comp_more::widgets::More,
}
/// Buttons, sliders, panels and the like: things drawn as controls instead of as their output.
pub fn is_panel(e: &Engine, id: NodeId) -> bool { panel_kind(e, id).is_some() }
pub(super) fn panel_type(ty: &str) -> bool { PANELS.contains(&ty) }
fn panel_kind(e: &Engine, id: NodeId) -> Option<&'static str> { let t = e.g.get(id)?.ty.ty; PANELS.iter().copied().find(|p| *p == t) }
/// Flatten a panel (or a lone widget) into draw order: parents before children.
pub fn panel_layout(e: &mut Engine, id: NodeId) -> Vec<PanelItem> { let mut v = vec![]; lay(e, id, [0.0, 0.0], None, 0, &mut v); v }
fn lay(e: &mut Engine, id: NodeId, at: [f32; 2], size: Option<[f32; 2]>, depth: usize, out: &mut Vec<PanelItem>) {
    let Some(kind) = panel_kind(e, id) else { return };
    if depth > 32 || out.len() > 5000 || e.pnum(id, "show") < 0.5 { return; }
    let o = e.output(id, 0);
    // Values are seeded while cooking; an Out operator inside may have bypassed that.
    if e.g.ports(id, "out").first().is_some() { e.cook(id); }
    let [w, h] = size.unwrap_or_else(|| [0.0; 2]);
    let (w, h) = (if w > 0.0 { w } else { e.pnum(id, "w").max(1.0) }, if h > 0.0 { h } else { e.pnum(id, "h").max(1.0) });
    let col = |e: &mut Engine, g: &str| ["r", "g", "b", "a"].map(|c| e.pnum(id, &format!("{g}{c}")));
    let text = match (kind, &o) { ("field", _) => e.g.nodes[&id].text.clone(), ("slider" | "knob", Out::Signal(s)) => crate::graph::fmt_num((s.val("value").unwrap_or(0.0) as f64 * 1000.0).round() / 1000.0), _ => String::new() };
    let more = super::comp_more::widgets::more(e, id, kind, &o);
    let item = PanelItem { more, id, kind, rect: [at[0], at[1], w, h], label: e.pstr(id, "label"), bg: col(e, "bg"), fg: col(e, "fg"), radius: e.pnum(id, "radius").max(0.0), font: e.pnum(id, "font").max(1.0), value: e.rt.get(&id).map_or([0.0; 3], |r| r.panel), text, vertical: e.pstr(id, "direction") == "vertical", toggle: e.pstr(id, "mode") == "toggle", image: panel_image(e, id) };
    out.push(item);
    if let Some(v) = super::comp_more::widgets::inside(e, id, kind, [w, h]) { for (k, r) in v { lay(e, k, [at[0] + r[0], at[1] + r[1]], Some([r[2], r[3]]), depth + 1, out); } return; }
    if kind != "panel" { return; }
    let mut kids: Vec<NodeId> = e.g.nodes[&id].children.iter().copied().filter(|k| panel_kind(e, *k).is_some()).collect();
    kids.retain(|k| e.pnum(*k, "show") > 0.5);
    let key = |e: &Engine, k: &NodeId| { let n = &e.g.nodes[k]; (n.pos[1], n.pos[0]) };
    kids.sort_by(|a, b| { let (a, b) = (key(e, a), key(e, b)); a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)) });
    let (gap, pad) = (e.pnum(id, "gap").max(0.0), e.pnum(id, "pad").max(0.0));
    let n = kids.len().max(1) as f32;
    let (iw, ih) = ((w - pad * 2.0).max(1.0), (h - pad * 2.0).max(1.0));
    let mode = e.pstr(id, "layout");
    let (cols, rows) = match mode.as_str() { "row" => (n, 1.0), "column" => (1.0, n), _ => { let c = e.pnum(id, "cols").floor(); let c = if c < 1.0 { n.sqrt().ceil() } else { c }; (c, (n / c).ceil()) } };
    let (cw, ch) = (((iw - gap * (cols - 1.0)) / cols).max(1.0), ((ih - gap * (rows - 1.0)) / rows).max(1.0));
    for (i, k) in kids.into_iter().enumerate() {
        if mode == "none" { let p = [at[0] + pad + e.pnum(k, "x"), at[1] + pad + e.pnum(k, "y")]; lay(e, k, p, None, depth + 1, out); continue; }
        let (c, r) = ((i as f32) % cols, (i as f32 / cols).floor());
        lay(e, k, [at[0] + pad + c * (cw + gap), at[1] + pad + r * (ch + gap)], Some([cw, ch]), depth + 1, out);
    }
}

// ---------- replicator ----------
#[derive(Default)] struct Repl { again: Option<f64>, killed: Vec<NodeId> }
fn replicate(cx: &mut Cx) -> Res {
    let mut st: Box<Repl> = cx.take();
    let again = cx.v("recreate").num();
    let fresh = st.again.is_some_and(|a| a != again); st.again = Some(again);
    let r = replicate_with(cx, &mut st, fresh); cx.put(st); r.map(|_| Out::None)
}
fn replicate_with(cx: &mut Cx, st: &mut Repl, fresh: bool) -> Result<(), String> {
    let id = cx.id;
    let path = cx.s("template"); if path.is_empty() { return Err("choose a template to copy".into()); }
    let src = cx.target("template").or_else(|| cx.e.g.resolve(id, &path)).ok_or_else(|| format!("no operator called '{path}'"))?;
    let dest = if cx.m("place") == "beside" { cx.base() } else { id };
    let mut c = dest; while c != ROOT { if c == src { return Err("the template contains its own copies".into()); } c = cx.e.g.get(c).map_or(ROOT, |n| n.parent); }
    if src == ROOT { return Err("the root cannot be copied".into()); }
    let prefix = crate::graph::Graph::clean_name(&cx.s("prefix"));
    let names: Vec<String> = if cx.m("method") == "table" {
        let t = cx.refer_data("table").ok_or("choose a table")?;
        t.grid().iter().skip(cx.b("header") as usize).filter_map(|r| r.first()).filter(|n| !n.trim().is_empty()).map(|n| format!("{prefix}{}", crate::graph::Graph::clean_name(n.trim()))).collect()
    } else { (1..=cx.i("count").max(0)).map(|i| format!("{prefix}{i}")).collect() };
    let asked = names.len();
    let mut wanted = vec![]; for n in names.into_iter().take(MAX_REPLICAS) { if !wanted.contains(&n) { wanted.push(n); } }
    let tag = format!("copy made by {}", cx.node().name);
    let kids = cx.e.g.nodes[&dest].children.clone();
    st.killed.retain(|k| kids.contains(k));
    let mut have = std::collections::HashSet::new();
    for k in kids {
        let n = &cx.e.g.nodes[&k];
        if n.comment != tag || st.killed.contains(&k) { continue; }
        if fresh || !wanted.contains(&n.name) {
            // Deletion is deferred to the end of the frame: the operator may be cooking right now.
            cx.e.g.rename(k, "removed1"); st.killed.push(k); cx.e.run(id, &format!("op({k}).destroy()"))?;
        } else { have.insert(n.name.clone()); }
    }
    if have.len() < wanted.len() {
        let data = cx.e.g.copy(&[src]);
        let (at, cols, gap) = (cx.e.g.nodes[&src].pos, cx.i("cols").max(1) as usize, [cx.f("gapx"), cx.f("gapy")]);
        for (i, n) in wanted.iter().enumerate() {
            if have.contains(n) { continue; }
            if cx.e.g.nodes[&dest].children.iter().any(|k| cx.e.g.nodes[k].name == *n) { return Err(format!("the name '{n}' is already used")); }
            let k = *cx.e.g.paste(dest, &data, [0.0; 2])?.first().ok_or("the template could not be copied")?;
            cx.e.g.rename(k, n);
            let node = cx.e.g.get_mut(k).unwrap();
            node.comment = tag.clone(); node.pos = [at[0] + (i % cols) as f32 * gap[0], at[1] + (i / cols + 1) as f32 * gap[1]];
        }
    }
    cx.info(format!("{} copies", wanted.len()));
    if asked > MAX_REPLICAS { return Err(format!("limited to {MAX_REPLICAS} copies")); }
    Ok(())
}

impl OpDef {
    pub(super) fn object(self) -> Self { self.xf().page("Relations").op("parent", "Parent").op("lookat", "Look at") }
    /// Placement and colours every panel component shares.
    pub(super) fn panel_page(self, w: f32, h: f32, bg: [f32; 4]) -> Self {
        self.page("Panel").f("x", "X", 0.0, 0.0, 1920.0).f("y", "Y", 0.0, 0.0, 1080.0).f("w", "Width", w, 1.0, 1920.0).f("h", "Height", h, 1.0, 1080.0).tog("show", "Visible", true).f("radius", "Corner radius", 8.0, 0.0, 60.0).f("font", "Text size", 14.0, 6.0, 96.0).color("bg", "Background", bg).color("fg", "Foreground", [0.92, 0.95, 0.97, 1.0])
    }
    pub(super) fn instancing(self) -> Self { self.page("Instances").op("instances", "Instance from").str("i_tx", "Translate X", "tx").str("i_ty", "Translate Y", "ty").str("i_tz", "Translate Z", "tz").str("i_rx", "Rotate X", "rx").str("i_ry", "Rotate Y", "ry").str("i_rz", "Rotate Z", "rz").str("i_sx", "Scale X", "sx").str("i_sy", "Scale Y", "sy").str("i_sz", "Scale Z", "sz").str("i_r", "Red", "r").str("i_g", "Green", "g").str("i_b", "Blue", "b").str("i_a", "Alpha", "a").op("i_lookat", "Look at") }
    fn maps(self) -> Self { self.page("Maps").op("map", "Color map").op("env", "Environment map") }
    fn surface(self) -> Self { self.page("Options").tog("additive", "Additive", false).tog("brightest", "Keep brightest", false).tog("twosided", "Two sided", true) }
}

pub fn register(v: &mut Vec<OpDef>) {
    let widget = |ty, help, cook| def(C, ty, "Panel", help, cook).gives(Family::Signal).always();
    let base = [0.13, 0.17, 0.22, 0.85];
    let mat = |ty, help| def(M, ty, "Material", help, material);
    v.extend([
        def(C, "container", "Network", "Groups operators. In and Out operators inside become its connectors.", nothing),
        def(C, "geometry", "3D", "A 3D object. Draws the displayed meshes and points inside it, once or many times.", nothing).object().page("Render").op("material", "Material").tog("render", "Render", true)
            .instancing(),
        def(C, "camera", "3D", "The viewpoint for a Render operator.", nothing).vec("t", "Translate", "xyz", &[0.0, 0.0, 5.0], -10.0, 10.0).vec("r", "Rotate", "xyz", &[0.0], -180.0, 180.0).vec("s", "Scale", "xyz", &[1.0], 0.0, 5.0).f("scale", "Uniform scale", 1.0, 0.0, 5.0).page("Relations").op("parent", "Parent").op("lookat", "Look at").page("Lens").f("fov", "Field of view", 45.0, 5.0, 150.0).f("near", "Near", 0.05, 0.001, 1.0).f("far", "Far", 500.0, 1.0, 5000.0).tog("ortho", "Orthographic", false).f("width", "Ortho width", 5.0, 0.1, 50.0),
        def(C, "light", "3D", "Lights the scene: a point, a distant sun or a spot that can cast shadows. Shines along its -Z axis.", nothing).vec("t", "Translate", "xyz", &[2.0, 3.0, 4.0], -10.0, 10.0).vec("r", "Rotate", "xyz", &[-30.0, 27.0, 0.0], -180.0, 180.0).vec("s", "Scale", "xyz", &[1.0], 0.0, 5.0).f("scale", "Uniform scale", 1.0, 0.0, 5.0).page("Relations").op("parent", "Parent").op("lookat", "Look at").page("Light").menu("kind", "Type", "point directional spot").color("color", "Color", [1.0; 4]).f("dimmer", "Intensity", 1.0, 0.0, 5.0).f("range", "Range (0 = endless)", 0.0, 0.0, 50.0).f("cone", "Cone angle", 60.0, 1.0, 170.0).f("soft", "Cone softness", 0.3, 0.0, 1.0).tog("shadow", "Cast shadows", false),
        def(C, "null_object", "3D", "An invisible transform. Use it as a parent or a target.", nothing).object(),
        def(C, "panel", "Panel", "A surface holding buttons, sliders and other panels, with automatic layout.", nothing).always().menu("layout", "Layout", "none row column grid").int("cols", "Grid columns (0 = auto)", 0, 0, 12).f("gap", "Gap", 8.0, 0.0, 64.0).f("pad", "Padding", 8.0, 0.0, 64.0).op("image", "Background image").str("label", "Title", "").panel_page(400.0, 300.0, [0.06, 0.08, 0.11, 0.8]),
        widget("button", "A push button or an on/off switch.", button).menu("mode", "Mode", "momentary toggle").str("label", "Label", "Button").tog("value", "Value", false).panel_page(120.0, 40.0, base),
        widget("slider", "A slider with a range.", slider).menu("direction", "Direction", "horizontal vertical").str("label", "Label", "Slider").f("value", "Value", 0.0, 0.0, 1.0).f("min", "Minimum", 0.0, -10.0, 10.0).f("max", "Maximum", 1.0, -10.0, 10.0).tog("whole", "Whole numbers", false).panel_page(200.0, 36.0, base),
        widget("knob", "A rotary control with a range.", slider).str("label", "Label", "Knob").f("value", "Value", 0.0, 0.0, 1.0).f("min", "Minimum", 0.0, -10.0, 10.0).f("max", "Maximum", 1.0, -10.0, 10.0).tog("whole", "Whole numbers", false).panel_page(72.0, 84.0, base),
        widget("xypad", "A two-dimensional pad.", xypad).str("label", "Label", "").vec("value", "Value", "xy", &[0.5], 0.0, 1.0).panel_page(200.0, 200.0, base),
        def(C, "label", "Panel", "A line of text.", nothing).str("label", "Text", "Label").panel_page(120.0, 28.0, [0.0; 4]),
        def(C, "field", "Panel", "A box to type into. Its text comes out as data.", field).gives(Family::Data).str("label", "Hint", "").panel_page(200.0, 32.0, base),
        def(C, "window", "Output", "Shows an image or a panel in its own window, for performances and extra screens.", nothing).op("op", "Show").str("title", "Title", "LoomenDesigner").tog("open", "Open", false).int("width", "Width", 1280, 64, 7680).int("height", "Height", 720, 64, 4320).tog("borderless", "Borderless", false).tog("fullscreen", "Fullscreen", false),
        def(C, "replicator", "Network", "Makes copies of an operator, one per number or table row. Copies find their number with me.digits.", replicate).active().op("template", "Template").menu("method", "Copies from", "count table").int("count", "Count", 3, 0, 50).op("table", "Table").tog("header", "Skip first row", true).str("prefix", "Name prefix", "item").menu("place", "Place", "inside beside").int("cols", "Columns", 4, 1, 20).vec("gap", "Spacing", "xy", &[180.0, 140.0], 50.0, 500.0).pulse("recreate", "Rebuild all"),
    ]);
    plumbing(v, M, ["null_material", "switch_material", "select_material", "", ""]);
    let white = [1.0; 4]; let grey = [0.8, 0.8, 0.8, 1.0];
    v.extend([
        mat("flat", "Plain colour, unaffected by light.").color("color", "Color", white).maps().surface(),
        mat("phong", "Classic shading with a soft highlight.").color("color", "Color", grey).color("spec", "Highlight", [0.3, 0.3, 0.3, 1.0]).f("shine", "Shininess", 32.0, 1.0, 256.0).color("emit", "Glow", [0.0, 0.0, 0.0, 1.0]).f("rim", "Rim light", 0.0, 0.0, 2.0).maps().surface(),
        mat("pbr", "Physically based: from rough plaster to polished metal.").color("color", "Color", grey).f("rough", "Roughness", 0.4, 0.0, 1.0).f("metal", "Metalness", 0.0, 0.0, 1.0).color("emit", "Glow", [0.0, 0.0, 0.0, 1.0]).f("rim", "Rim light", 0.0, 0.0, 2.0).maps().surface(),
        mat("toon", "Flat bands of light, like a drawing.").color("color", "Color", grey).color("spec", "Highlight", [0.5, 0.5, 0.5, 1.0]).color("emit", "Glow", [0.0, 0.0, 0.0, 1.0]).f("rim", "Rim light", 0.0, 0.0, 2.0).maps().surface(),
        mat("wireframe_material", "Draws only the edges.").color("color", "Color", white).f("width", "Line width", 1.5, 1.0, 20.0).surface(),
        mat("point_sprite", "For particles and point clouds: soft dots, or an image on each point.").color("color", "Color", white).f("size", "Point size", 0.05, 0.001, 1.0).op("map", "Sprite image").surface(),
        mat("normals_material", "Shows surface directions as colours.").surface(),
        mat("shader_material", "Write your own surface shader in WGSL.").text(MATERIAL_TEMPLATE).color("color", "Color", white).vec("value", "Values", "012", &[0.0], 0.0, 1.0).maps().surface(),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Value;
    fn engine() -> Engine { Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")) }
    fn add(e: &mut Engine, p: NodeId, ty: &str, n: &str) -> NodeId { e.g.create(p, ty, Some(n), [0.0, e.g.nodes.len() as f32]).unwrap() }
    fn set(e: &mut Engine, id: NodeId, n: &str, v: f64) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Num(v)), "no parameter {n}"); }
    fn txt(e: &mut Engine, id: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Str(v.into())), "no parameter {n}"); }
    /// A cube in front of a camera, rendered to 96 x 64.
    fn scene(e: &mut Engine) -> (NodeId, NodeId, NodeId) {
        let g = add(e, ROOT, "geometry", "geometry1"); add(e, g, "box", "box1");
        let c = add(e, ROOT, "camera", "camera1"); let r = add(e, ROOT, "render", "render1");
        set(e, r, "resw", 96.0); set(e, r, "resh", 64.0); (g, c, r)
    }
    fn shot(e: &mut Engine, r: NodeId) -> Vec<[f32; 4]> { e.step(1.0 / 60.0); let o = e.output(r, 0); assert_eq!(e.error(r), None); let Out::Image(t) = o else { panic!("no picture") }; let p = e.gpu.read(&t).unwrap(); e.finish(); p }
    fn filled(p: &[[f32; 4]]) -> usize { p.iter().filter(|c| c[3] > 0.5).count() }
    fn near(a: Vec3, b: Vec3) { assert!((a - b).length() < 1e-4, "{a} is not {b}"); }

    #[test] fn matrices_compose() {
        let mut e = engine();
        let a = add(&mut e, ROOT, "null_object", "a"); set(&mut e, a, "tx", 1.0); set(&mut e, a, "ry", 90.0);
        let b = add(&mut e, ROOT, "geometry", "b"); set(&mut e, b, "tz", 2.0); txt(&mut e, b, "parent", "a");
        near(world_matrix(&mut e, b).w_axis.truncate(), Vec3::new(3.0, 0.0, 0.0));
        let c = add(&mut e, b, "geometry", "c"); set(&mut e, c, "ty", 1.0); near(world_matrix(&mut e, c).w_axis.truncate(), Vec3::new(3.0, 1.0, 0.0));
        txt(&mut e, a, "parent", "b"); assert!(world_matrix(&mut e, b).is_finite());
        let cam = add(&mut e, ROOT, "camera", "cam"); let t = add(&mut e, ROOT, "null_object", "t"); set(&mut e, t, "tx", 5.0); set(&mut e, cam, "tz", 0.0); txt(&mut e, cam, "lookat", "t");
        near(-world_matrix(&mut e, cam).z_axis.truncate(), Vec3::X);
    }
    #[test] fn renders_and_instances() {
        let mut e = engine(); let (g, _, r) = scene(&mut e);
        let one = filled(&shot(&mut e, r)); assert!(one > 100 && one < 3000, "{one}");
        let s = add(&mut e, ROOT, "table", "at"); e.g.get_mut(s).unwrap().text = "tx\n-1.2\n0\n1.2".into(); txt(&mut e, g, "instances", "at");
        let many = filled(&shot(&mut e, r)); assert!(many as f32 > one as f32 * 2.3, "{one} then {many}");
        let t = add(&mut e, ROOT, "table", "tab"); e.g.get_mut(t).unwrap().text = "tx\tsx\tr\tg\tb\n0\t0.5\t1\t0\t0".into(); txt(&mut e, g, "instances", "tab");
        let p = shot(&mut e, r); let small = filled(&p); assert!(small > 10 && (small as f32) < one as f32 * 0.45, "{small}"); let mid = p[32 * 96 + 48]; assert!(mid[0] > mid[1] * 3.0, "{mid:?}");
        let k = add(&mut e, ROOT, "constant_signal", "chans"); txt(&mut e, k, "name0", "sx"); set(&mut e, k, "value0", 0.5); txt(&mut e, g, "instances", "chans");
        let half = filled(&shot(&mut e, r)); assert!(half > 10 && (half as f32) < one as f32 * 0.45, "{half}");
        set(&mut e, g, "render", 0.0); assert_eq!(filled(&shot(&mut e, r)), 0);
        txt(&mut e, r, "camera", "nope"); e.step(0.01); e.output(r, 0); assert!(e.error(r).unwrap().contains("nope"));
    }
    #[test] fn shadows_darken() {
        for kind in ["directional", "spot"] {
            let mut e = engine(); let (g, c, r) = scene(&mut e); set(&mut e, g, "scale", 0.5); set(&mut e, g, "tz", 1.0);
            let wall = add(&mut e, ROOT, "geometry", "geometry2"); add(&mut e, wall, "box", "box1"); set(&mut e, wall, "sx", 6.0); set(&mut e, wall, "sy", 6.0); set(&mut e, wall, "sz", 0.1);
            set(&mut e, c, "tz", 6.0);
            let l = add(&mut e, ROOT, "light", "light1"); txt(&mut e, l, "kind", kind); txt(&mut e, l, "lookat", "geometry1"); set(&mut e, l, "ty", 2.0); set(&mut e, l, "tx", 2.0);
            let sum = |p: &[[f32; 4]]| p.iter().map(|c| c[0]).sum::<f32>();
            let a = sum(&shot(&mut e, r)); set(&mut e, l, "shadow", 1.0); let b = sum(&shot(&mut e, r)); assert!(b < a * 0.99 && b > a * 0.5, "{kind}: {a} then {b}");
        }
    }
    #[test] fn materials() {
        let mut e = engine(); let (g, _, r) = scene(&mut e);
        let mut looks = vec![];
        for (i, t) in ["flat", "phong", "pbr", "toon", "wireframe_material", "point_sprite", "normals_material", "shader_material"].into_iter().enumerate() {
            let m = add(&mut e, ROOT, t, &format!("m{i}")); txt(&mut e, g, "material", &format!("m{i}")); let p = shot(&mut e, r); assert_eq!(e.error(m), None, "{t}"); assert!(p.iter().any(|c| c[3] > 0.1), "{t} drew nothing");
            looks.push(p[32 * 96 + 48]);
            if let Out::Material(k) = e.output(m, 0) { let t = Arc::new(e.gpu.texture(32, 32, wgpu::TextureFormat::Rgba16Float)); let s = material_scene(k, 1.0); let mut rn = e.render.take().unwrap(); rn.draw(&mut e.gpu, &s, &t, true).unwrap(); e.render = Some(rn); assert!(filled(&e.gpu.read(&t).unwrap()) > 0 || i == 4); }
        }
        assert_ne!(looks[0], looks[1]); assert_ne!(looks[6], looks[7]);
        let m = e.g.resolve(ROOT, "m7").unwrap(); e.g.get_mut(m).unwrap().text = "\nfn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f {\n  return nonsense;\n}".into();
        e.step(0.01); e.output(m, 0); let er = e.error(m).unwrap().to_string(); assert!(er.contains("line 3") && er.contains("nonsense"), "{er}");
        let p = e.g.resolve(ROOT, "m1").unwrap(); txt(&mut e, p, "map", "geometry1"); e.step(0.01); e.output(p, 0); assert!(e.error(p).unwrap().contains("not an image"));
    }
    #[test] fn previews() {
        let mut e = engine(); let (g, ..) = scene(&mut e); let b = e.g.resolve(g, "box1").unwrap(); let cam = crate::render::orbit(0.3, 0.3, 4.0, Vec3::ZERO, 1.0);
        set(&mut e, g, "tx", 50.0);
        for i in [g, b] { let s = preview_scene(&mut e, i, cam.clone()).unwrap(); assert_eq!(s.objs.len(), 1); assert!(scene_bounds(&s.objs).0.length() < 0.01); }
        assert!(preview_scene(&mut e, ROOT, cam).is_none());
    }
    #[test] fn panels() {
        let mut e = engine(); let p = add(&mut e, ROOT, "panel", "p"); txt(&mut e, p, "layout", "row"); set(&mut e, p, "gap", 10.0); set(&mut e, p, "pad", 5.0);
        let s = add(&mut e, p, "slider", "s"); set(&mut e, s, "min", 10.0); set(&mut e, s, "max", 20.0); set(&mut e, s, "value", 15.0); let b = add(&mut e, p, "button", "b"); let f = add(&mut e, p, "field", "f"); e.g.get_mut(f).unwrap().text = "hey".into();
        let v = panel_layout(&mut e, p); assert_eq!(v.iter().map(|i| i.id).collect::<Vec<_>>(), [p, s, b, f]);
        assert_eq!(v[1].rect[0], 5.0); assert!((v[2].rect[0] - v[1].rect[0] - v[1].rect[2] - 10.0).abs() < 1e-3); assert!((v[3].rect[0] + v[3].rect[2] - 395.0).abs() < 1e-2);
        assert_eq!(v[1].text, "15"); assert_eq!(v[3].text, "hey");
        e.rt.get_mut(&s).unwrap().panel[0] = 1.0; e.tick += 1; let Out::Signal(o) = e.output(s, 0) else { panic!() }; assert_eq!(o.val("value"), Some(20.0));
        set(&mut e, s, "value", 10.0); e.tick += 1; let Out::Signal(o) = e.output(s, 0) else { panic!() }; assert_eq!(o.val("value"), Some(10.0));
        set(&mut e, b, "show", 0.0); e.tick += 1; assert_eq!(panel_layout(&mut e, p).len(), 3); txt(&mut e, p, "layout", "none"); set(&mut e, s, "x", 40.0); e.tick += 1; assert_eq!(panel_layout(&mut e, p)[1].rect[0], 45.0);
    }
    #[test] fn replicas() {
        let mut e = engine(); let t = add(&mut e, ROOT, "container", "proto"); add(&mut e, t, "text", "x"); let r = add(&mut e, ROOT, "replicator", "r"); txt(&mut e, r, "template", "proto");
        let names = |e: &Engine| { let mut v: Vec<String> = e.g.nodes[&r].children.iter().map(|c| e.g.nodes[c].name.clone()).collect(); v.sort(); v };
        let go = |e: &mut Engine| { e.step(0.01); e.finish(); assert_eq!(e.error(r), None); };
        go(&mut e); assert_eq!(names(&e), ["item1", "item2", "item3"]); assert!(e.g.resolve(ROOT, "r/item2/x").is_some()); go(&mut e); assert_eq!(names(&e).len(), 3);
        set(&mut e, r, "count", 1.0); go(&mut e); assert_eq!(names(&e), ["item1"]);
        let old = e.g.resolve(ROOT, "r/item1"); e.pulse(r, "recreate"); go(&mut e); assert_eq!(names(&e), ["item1"]); assert_ne!(e.g.resolve(ROOT, "r/item1"), old);
        let tb = add(&mut e, ROOT, "table", "tb"); e.g.get_mut(tb).unwrap().text = "name\nred\nblue".into(); txt(&mut e, r, "method", "table"); txt(&mut e, r, "table", "tb"); txt(&mut e, r, "prefix", "c_"); go(&mut e); assert_eq!(names(&e), ["c_blue", "c_red"]);
        txt(&mut e, r, "template", "/"); e.step(0.01); assert!(e.error(r).is_some());
    }
}
