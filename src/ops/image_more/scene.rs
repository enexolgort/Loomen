//! Operators around the 3D renderer: passes of an existing render, occlusion, panoramas, cube maps and a few materials.
use super::*;
use crate::engine::Engine;
use crate::graph::NodeId;
use crate::render::{Inst, Light, Obj, Scene, look_at, orbit, perspective};
use glam::{Mat4, Vec3, Vec4};

const M: Family = Family::Material;

// ----- drawing helpers -----
fn draw(cx: &mut Cx, s: &Scene, w: u32, h: u32, aa: bool, fin: bool) -> Img {
    let f = TextureFormat::Rgba16Float; let t = if fin { out_tex(cx, w, h, f) } else { Arc::new(cx.e.gpu.texture(w, h, f)) };
    let mut r = cx.e.render.take().ok_or("renderer is busy")?; let res = r.draw(&mut cx.e.gpu, s, &t, aa); cx.e.render = Some(r); res?; Ok(t)
}
fn all_vals(e: &mut Engine, id: NodeId) -> Result<Vec<Value>, String> { (0..e.g.get(id).map_or(0, |n| n.params.len())).map(|i| e.param(id, i)).collect() }
/// The Render operator named by the `render` parameter, and its size.
fn render_of(cx: &mut Cx) -> Result<(NodeId, Vec<Value>, (u32, u32)), String> {
    let t = cx.target("render").ok_or("choose a Render operator")?; let n = cx.e.g.get(t).ok_or("choose a Render operator")?;
    if n.ty.ty != "render" { return Err(format!("'{}' is not a Render operator", cx.s("render"))); }
    let ty = n.ty; let vals = all_vals(cx.e, t)?; let c = Cx { e: &mut *cx.e, id: t, vals, ins: &[], ty }; let (w, h, _) = target_size(&c); let vals = c.vals; let m = cx.e.gpu.limit(); Ok((t, vals, (w.min(m), h.min(m))))
}
/// Build that render's scene again with some of its parameters replaced.
fn scene_of(cx: &mut Cx, t: NodeId, mut vals: Vec<Value>, set: &[(&str, String)], aspect: f32) -> Result<Scene, String> {
    let n = cx.e.g.get(t).ok_or("the Render operator is gone")?; let ty = n.ty;
    for (k, v) in set { if let Some(i) = n.params.iter().position(|p| p.def.name == *k) { vals[i] = Value::Str(v.clone()); } }
    let mut c = Cx { e: &mut *cx.e, id: t, vals, ins: &[], ty }; super::super::comp::build_scene(&mut c, aspect)
}
fn material_param(cx: &mut Cx) -> Result<Option<Arc<Material>>, String> {
    if cx.s("material").is_empty() { return Ok(None); }
    match cx.refer("material") { Out::Material(m) => Ok(Some(m)), _ => Err(format!("'{}' is not a material", cx.s("material"))) }
}
fn render_pass(cx: &mut Cx) -> Res {
    let (t, vals, b) = render_of(cx)?; let (w, h, _) = size_like(cx, b); let out = cx.s("output"); let mut set = vec![];
    if out != "same" { set.push(("output", out)); } for k in ["geometry", "camera", "lights"] { let v = cx.s(k); if !v.trim().is_empty() { set.push((k, v)); } }
    let mat = material_param(cx)?; let mut s = scene_of(cx, t, vals, &set, w as f32 / h as f32)?;
    if let Some(m) = mat { for o in &mut s.objs { o.mat = m.clone(); } } if cx.b("clear") { s.bg = Vec4::ZERO; }
    let aa = cx.b("aa"); draw(cx, &s, w, h, aa, true).map(Out::Image)
}
fn depth_image(cx: &mut Cx) -> Res {
    let (t, vals, b) = render_of(cx)?; let d = size_like(cx, b); let mut s = scene_of(cx, t, vals, &[("output", "depth".into())], d.0 as f32 / d.1 as f32)?; s.bg = Vec4::ZERO;
    let z = draw(cx, &s, d.0, d.1, false, false)?;
    let (mut lo, mut hi) = (cx.f("near"), cx.f("far"));
    if cx.b("autorange") {
        // The nearest and farthest corners of everything in view are close enough and need no read-back.
        (lo, hi) = (f32::MAX, f32::MIN);
        for o in &s.objs { if o.mesh.pts.is_empty() { continue; } let (a, b) = o.mesh.bounds(); for i in &o.inst { let m = s.cam.view * Mat4::from_cols_array_2d(&i.m); for k in 0..8 { let z = -m.transform_point3(Vec3::new(if k & 1 == 0 { a.x } else { b.x }, if k & 2 == 0 { a.y } else { b.y }, if k & 4 == 0 { a.z } else { b.z })).z; if z.is_finite() { lo = lo.min(z); hi = hi.max(z); } } } }
        lo = lo.max(0.0); if hi <= lo { hi = lo + 1.0; }
        cx.info(format!("from {lo:.2} to {hi:.2}"));
    }
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let c = textureLoad(in0, vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res), 0); if (p.units > 0.5) { return vec4f(vec3f(select(p.empty, c.r, c.a > 0.5)), 1.0); } let r = p.hi_ - p.lo_; var v = clamp((c.r - p.lo_) / select(r, 1e-6, abs(r) < 1e-6), 0.0, 1.0); v = select(1.0, v, c.a > 0.5); return vec4f(vec3f(select(v, 1.0 - v, p.nearbright > 0.5)), 1.0); }", &[("lo_", lo), ("hi_", hi)], [Some(&z), None, None, None, None], d, (0, 1), true).map(Out::Image)
}
fn ssao(cx: &mut Cx) -> Res {
    let (t, vals, b) = render_of(cx)?; let src = cx.img(0).cloned(); let d = size_like(cx, src.as_ref().map_or(b, |s| (s.w, s.h)));
    let k = if cx.b("fast") { 2 } else { 1 }; let (w, h) = ((d.0 / k).max(1), (d.1 / k).max(1)); let asp = b.0 as f32 / b.1 as f32;
    let mut s = scene_of(cx, t, vals, &[("output", "position".into())], asp)?; s.bg = Vec4::ZERO; let pos = draw(cx, &s, w, h, false, false)?; s.mode = 2; let nrm = draw(cx, &s, w, h, false, false)?;
    let vp = (s.cam.proj * s.cam.view).to_cols_array(); let names: Vec<String> = (0..16).map(|i| format!("m{i}_")).collect(); let z = s.cam.view.inverse().z_axis;
    let mut ex: Vec<(&str, f32)> = names.iter().map(|n| n.as_str()).zip(vp).collect(); ex.extend([("ex_", s.cam.eye.x), ("ey_", s.cam.eye.y), ("ez_", s.cam.eye.z), ("zx_", z.x), ("zy_", z.y), ("zz_", z.z)]);
    let f8 = TextureFormat::Rgba16Float;
    let ao = pass(cx, "fn at(t: texture_2d<f32>, q: vec2f) -> vec4f { return textureLoad(t, clamp(vec2i(vec2f(q.x, 1.0 - q.y) * u.res), vec2i(0), vec2i(u.res) - 1), 0); }
fn px_(uv: vec2f) -> vec4f { let c = at(in0, uv); if (c.a < 0.5) { return vec4f(1.0); } let n = normalize(at(in1, uv).xyz * 2.0 - 1.0 + vec3f(0.0, 0.0, 1e-6)); let vp = mat4x4f(p.m0_, p.m1_, p.m2_, p.m3_, p.m4_, p.m5_, p.m6_, p.m7_, p.m8_, p.m9_, p.m10_, p.m11_, p.m12_, p.m13_, p.m14_, p.m15_); let eye = vec3f(p.ex_, p.ey_, p.ez_); let back = vec3f(p.zx_, p.zy_, p.zz_);
  let r = max(p.radius, 1e-4); let k = i32(clamp(p.samples, 1.0, 64.0)); var o = 0.0; let cell = floor(uv * u.res);
  for (var i = 0; i < k; i++) { let h = hash3(vec3f(cell, f32(i))); let z = h.x * 2.0 - 1.0; let a = h.y * TAU; var dir = vec3f(sqrt(max(1.0 - z * z, 0.0)) * vec2f(cos(a), sin(a)), z); if (dot(dir, n) < 0.0) { dir = -dir; } let e = h.z; let q = c.xyz + n * p.bias * r + dir * r * (0.05 + 0.95 * e * e); let s = vp * vec4f(q, 1.0); if (s.w <= 0.0) { continue; } let v = s.xy / s.w * 0.5 + 0.5; if (any(v < vec2f(0.0)) || any(v > vec2f(1.0))) { continue; }
    let hit = at(in0, v); if (hit.a < 0.5) { continue; } let gap = dot(hit.xyz - q, back); if (gap > p.bias * r * 0.5) { o += 1.0 - smoothstep(r, r * 2.0, gap); } }
  return vec4f(vec3f(1.0 - o / f32(k)), 1.0); }", &ex, [Some(&pos), Some(&nrm), None, None, None], (w, h, f8), (0, 3), false)?;
    let soft = pass(cx, "fn px_(uv: vec2f) -> vec4f { let q = vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res); let c = textureLoad(in1, q, 0); var s = 0.0; var w = 0.0; for (var y = -3; y <= 3; y++) { for (var x = -3; x <= 3; x++) { let o = clamp(q + vec2i(x, y), vec2i(0), vec2i(u.res) - 1); let b = textureLoad(in1, o, 0); let g = step(distance(b.xyz, c.xyz), max(p.radius, 1e-4)) * step(abs(b.a - c.a), 0.5) + 1e-4; s += textureLoad(in0, o, 0).r * g; w += g; } } return vec4f(vec3f(s / w), 1.0); }", &[], [Some(&ao), Some(&pos), None, None, None], (w, h, f8), (1, 3), false)?;
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let a = pow(clamp(t0(uv).r, 0.0, 1.0), max(p.power, 0.0)); let k = mix(vec3f(p.shader, p.shadeg, p.shadeb), vec3f(1.0), mix(1.0, a, p.strength)); if (u.size[1].z < 0.5 || p.only > 0.5) { return vec4f(k, 1.0); } let c = t1(uv); return vec4f(c.rgb * k, c.a); }", &[], [Some(&soft), src.as_deref(), None, None, None], d, (2, 3), true).map(Out::Image)
}
fn light(d: Vec3, k: Vec3) -> Light { Light { pos: [0.0; 4], dir: d.extend(0.0).to_array(), color: k.extend(1.0).to_array(), extra: [0.0; 4] } }
fn render_simple(cx: &mut Cx) -> Res {
    let mesh = cx.mesh(0).cloned().ok_or("connect a mesh")?; let (w, h, _) = target_size(cx); let m = cx.e.gpu.limit(); let (w, h) = (w.min(m), h.min(m));
    let mat = material_param(cx)?.unwrap_or_default();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN); for p in mesh.pts.iter().filter(|p| p.p.is_finite()) { lo = lo.min(p.p); hi = hi.max(p.p); }
    let (c, r) = if lo.x <= hi.x { ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).clamp(1e-3, 1e6)) } else { (Vec3::ZERO, 1.0) };
    let asp = w as f32 / h as f32; let dist = cx.f("distance").max(0.01); let (to, dist) = if cx.b("frame") { (c, r / 22.5f32.to_radians().sin() / asp.min(1.0) * dist) } else { (Vec3::ZERO, 3.0 * dist) };
    let cam = orbit(cx.f("yaw").to_radians(), cx.f("pitch").clamp(-89.9, 89.9).to_radians(), dist, to + cx.v2("shift").extend(0.0) * r, asp);
    let (a, b) = (cx.f("lightyaw").to_radians(), cx.f("lightpitch").to_radians()); let dir = -Vec3::new(a.sin() * b.cos(), b.sin(), a.cos() * b.cos()); let col = cx.color("light").truncate();
    let mode = ["color", "depth", "normal", "position", "uv"].iter().position(|o| *o == cx.m("output")).unwrap_or(0) as u32;
    let s = Scene { env: None, objs: vec![Obj { cloud: None, mesh, mat, inst: vec![Inst { m: Mat4::IDENTITY.to_cols_array_2d(), c: [1.0; 4] }] }], cam, lights: vec![light(dir, col), light(-dir, col * 0.12)], ambient: Vec3::splat(cx.f("ambient")), fog: Vec4::ZERO, bg: cx.color("bg"), mode, shadow: None, overlay_wire: cx.b("wires") };
    let aa = cx.b("aa"); draw(cx, &s, w, h, aa, true).map(Out::Image)
}

// ----- panoramas -----
/// Directions: a panorama is centred on -z with +y up, as environment maps are. Cube faces: right, left, top, bottom, front, back.
const SPHERE: &str = "
fn face_f(i: i32) -> vec3f { if (i == 0) { return vec3f(1.0, 0.0, 0.0); } if (i == 1) { return vec3f(-1.0, 0.0, 0.0); } if (i == 2) { return vec3f(0.0, 1.0, 0.0); } if (i == 3) { return vec3f(0.0, -1.0, 0.0); } if (i == 4) { return vec3f(0.0, 0.0, -1.0); } return vec3f(0.0, 0.0, 1.0); }
fn face_u(i: i32) -> vec3f { if (i == 2) { return vec3f(0.0, 0.0, 1.0); } if (i == 3) { return vec3f(0.0, 0.0, -1.0); } return vec3f(0.0, 1.0, 0.0); }
fn face_of(d: vec3f) -> i32 { let a = abs(d); if (a.x >= a.y && a.x >= a.z) { return select(1, 0, d.x > 0.0); } if (a.y >= a.z) { return select(3, 2, d.y > 0.0); } return select(5, 4, d.z < 0.0); }
fn face_uv(d: vec3f, i: i32) -> vec2f { let f = face_f(i); let up = face_u(i); return vec2f(dot(d, cross(f, up)), dot(d, up)) / max(dot(d, f), 1e-6) * 0.5 + 0.5; }
fn face_dir(q: vec2f, i: i32) -> vec3f { let f = face_f(i); let up = face_u(i); let s = q * 2.0 - 1.0; return normalize(f + cross(f, up) * s.x + up * s.y); }
// Cells of the cross layout, counted from the bottom left of a 4 by 3 grid.
fn cross_at(i: i32) -> vec2f { if (i == 0) { return vec2f(2.0, 1.0); } if (i == 1) { return vec2f(0.0, 1.0); } if (i == 2) { return vec2f(1.0, 2.0); } if (i == 3) { return vec2f(1.0, 0.0); } if (i == 4) { return vec2f(1.0, 1.0); } return vec2f(3.0, 1.0); }
// Kinds: 0 panorama, 1 fisheye, 2 view, 3 mirror ball, 4 cube cross, 5 cube strip.
fn to_dir(uv: vec2f, k: i32, fov: f32, asp: f32) -> vec4f {
  if (k == 0) { let a = (uv.x - 0.5) * TAU; let b = (uv.y - 0.5) * PI; return vec4f(sin(a) * cos(b), sin(b), -cos(a) * cos(b), 1.0); }
  if (k > 3) { let g = select(vec2f(4.0, 3.0), vec2f(6.0, 1.0), k == 5) * uv; let c = floor(g); for (var i = 0; i < 6; i++) { let at = select(cross_at(i), vec2f(f32(i), 0.0), k == 5); if (all(at == c)) { return vec4f(face_dir(g - c, i), 1.0); } } return vec4f(0.0, 0.0, -1.0, 0.0); }
  if (k == 2) { let q = (uv - 0.5) * 2.0 * vec2f(asp, 1.0) * tan(radians(min(fov, 175.0)) * 0.5); return vec4f(normalize(vec3f(q, -1.0)), 1.0); }
  let q = (uv - 0.5) * 2.0 * vec2f(asp, 1.0) / min(asp, 1.0); let r = length(q); if (r > 1.0) { return vec4f(0.0, 0.0, -1.0, 0.0); }
  if (k == 3) { let n = vec3f(q, sqrt(max(1.0 - r * r, 0.0))); return vec4f(reflect(vec3f(0.0, 0.0, -1.0), n), 1.0); }
  let t = r * radians(fov) * 0.5; return vec4f(q / max(r, 1e-6) * sin(t), -cos(t), 1.0); }
fn from_dir(d: vec3f, k: i32, fov: f32, sz: vec2f) -> vec3f { let asp = sz.x / sz.y;
  if (k == 0) { return vec3f(atan2(d.x, -d.z) / TAU + 0.5, asin(clamp(d.y, -1.0, 1.0)) / PI + 0.5, 1.0); }
  if (k > 3) { let g = select(vec2f(4.0, 3.0), vec2f(6.0, 1.0), k == 5); let i = face_of(d); let e = 0.5 * g / sz; let q = clamp(face_uv(d, i), e, 1.0 - e); return vec3f((select(cross_at(i), vec2f(f32(i), 0.0), k == 5) + q) / g, 1.0); }
  if (k == 2) { if (d.z > -1e-4) { return vec3f(0.0); } let q = d.xy / -d.z / tan(radians(min(fov, 175.0)) * 0.5) / vec2f(asp, 1.0); return vec3f(q * 0.5 + 0.5, f32(all(abs(q) <= vec2f(1.0)))); }
  var q = vec2f(0.0); if (k == 3) { q = normalize(d + vec3f(0.0, 0.0, 1.0 + 1e-5)).xy; } else { let r = acos(clamp(-d.z, -1.0, 1.0)) / max(radians(fov) * 0.5, 1e-4); if (r > 1.0) { return vec3f(0.0); } q = d.xy / max(length(d.xy), 1e-6) * r; }
  return vec3f(q * min(asp, 1.0) / vec2f(asp, 1.0) * 0.5 + 0.5, 1.0); }
";
const KINDS: &str = "fisheye view mirror-ball cube-cross cube-strip";
fn sphere(body: &str) -> &'static str { Box::leak(format!("{SPHERE}{body}").into_boxed_str()) }
/// Lay six square faces out as one picture, two passes of three faces each.
fn assemble(cx: &mut Cx, f: &[Option<Arc<Tex>>], d: Dim) -> Img {
    let body = format!("{SPHERE}fn px_(uv: vec2f) -> vec4f {{ var k = i32(p.layout_); if (k > 0) {{ k += 3; }} let d = to_dir(uv, k, 90.0, 1.0); let i = face_of(d.xyz); let j = i - i32(u.pass_) * 3; var r = tp(uv) * step(0.5, u.pass_); if (d.a < 0.5 || j < 0 || j > 2) {{ return r; }} let e = 0.5 / u.size[j].xy; let q = clamp(face_uv(d.xyz, i), e, 1.0 - e); if (j == 0) {{ return t0(q); }} if (j == 1) {{ return t1(q); }} return t2(q); }}");
    let g = |i: usize| f.get(i).and_then(|t| t.as_deref());
    let a = pass(cx, &body, &[], [g(0), g(1), g(2), None, None], d, (0, 2), false)?;
    pass(cx, &body, &[], [g(3), g(4), g(5), None, Some(&a)], d, (1, 2), true)
}
fn cube_size(cx: &Cx, face: u32) -> Dim { let (a, b) = match cx.m("layout_") { "cube-cross" => (4, 3), "cube-strip" => (6, 1), _ => (4, 2) }; size_like(cx, (face.saturating_mul(a), face.saturating_mul(b))) }
fn cube_map(cx: &mut Cx) -> Res {
    let f: Vec<Option<Arc<Tex>>> = (0..6).map(|i| cx.img(i).cloned()).collect(); let n = f.iter().flatten().map(|t| t.w.max(t.h)).max().ok_or("connect up to six images: right, left, top, bottom, front, back")?;
    let d = cube_size(cx, n); assemble(cx, &f, d).map(Out::Image)
}
fn render_panorama(cx: &mut Cx) -> Res {
    let (t, vals, _) = render_of(cx)?; let n = cx.i("face").clamp(16, 2048) as u32; let mut s = scene_of(cx, t, vals, &[], 1.0)?;
    let at = if cx.b("fromcamera") { s.cam.eye } else { Vec3::ZERO } + cx.v3("t"); if !at.is_finite() { return Err("the position is not a number".into()); }
    s.cam.proj = perspective(90f32.to_radians(), 1.0, cx.f("near").max(1e-4), cx.f("far").max(cx.f("near") + 1.0)); s.cam.eye = at; let aa = cx.b("aa"); let mut f = vec![];
    for (d, up) in [(Vec3::X, Vec3::Y), (Vec3::NEG_X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::NEG_Y, Vec3::NEG_Z), (Vec3::NEG_Z, Vec3::Y), (Vec3::Z, Vec3::Y)] { s.cam.view = look_at(at, at + d, up); f.push(Some(draw(cx, &s, n, n, aa, false)?)); }
    let d = cube_size(cx, n); assemble(cx, &f, d).map(Out::Image)
}

// ----- materials -----
fn surface(cx: &Cx, kind: MatKind, code: &str) -> Material { Material { kind, color: cx.color("near"), specular: cx.color("far").truncate(), code: code.into(), user: Vec4::new(cx.f("start"), cx.f("end"), 0.0, 0.0), ..Default::default() } }
fn depth_material(cx: &mut Cx) -> Res {
    let mut m = surface(cx, MatKind::Custom, "fn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f { let z = -(S.view * vec4f(f.world, 1.0)).z; let r = M.user.y - M.user.x; let t = pow(clamp((z - M.user.x) / select(r, 1e-6, abs(r) < 1e-6), 0.0, 1.0), max(M.user.z, 0.01)); return vec4f(mix(M.color.rgb, M.spec.rgb, t), base.a); }");
    m.user.z = cx.f("curve"); Ok(Out::Material(Arc::new(m)))
}
fn holdout(_: &mut Cx) -> Res { Ok(Out::Material(Arc::new(Material { kind: MatKind::Custom, color: Vec4::ONE, code: crate::render::HOLDOUT.into(), ..Default::default() }))) }
fn line_material(cx: &mut Cx) -> Res {
    // f.uv.x runs from 0 to 1 along each segment. Neighbouring faces draw a shared edge in both directions, so the dashes are symmetric.
    let mut m = surface(cx, MatKind::Wire, "fn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f { let k = floor(M.user.z); if (k > 0.5 && f.sprite < 0.5 && abs(fract(f.uv.x * k) - 0.5) * 2.0 > fract(M.user.z)) { discard; } let z = -(S.view * vec4f(f.world, 1.0)).z; let r = M.user.y - M.user.x; let t = clamp((z - M.user.x) / select(r, 1e-6, abs(r) < 1e-6), 0.0, 1.0); return vec4f(mix(M.color.rgb, M.spec.rgb, t) * f.c.rgb, base.a); }");
    m.wire_width = cx.f("width").clamp(1.0, 200.0); m.additive = cx.b("additive"); m.user.z = cx.i("dashes").clamp(0, 1000) as f32 + cx.f("dash").clamp(0.01, 0.99); Ok(Out::Material(Arc::new(m)))
}

pub fn register(v: &mut Vec<OpDef>) {
    let (d, s) = ("Distort", "Source & Output"); let white = [1.0; 4]; let black = [0.0, 0.0, 0.0, 1.0];
    v.extend([
        def(I, "render_simple", s, "Turns a mesh and a material straight into a picture, with its own camera and light.", render_simple).ins(1, 1).takes(Family::Mesh).op("material", "Material").menu("output", "Output", "color depth normal position uv").f("yaw", "Orbit", 25.0, -180.0, 180.0).f("pitch", "Height angle", 20.0, -89.0, 89.0).f("distance", "Distance", 1.1, 0.1, 5.0).vec("shift", "Look at", "xy", &[0.0], -2.0, 2.0).tog("frame", "Fit to the mesh", true).tog("aa", "Antialias", true).tog("wires", "Show wireframe", false).page("Light").f("lightyaw", "Light around", -30.0, -180.0, 180.0).f("lightpitch", "Light height", 40.0, -90.0, 90.0).color("light", "Light", white).f("ambient", "Ambient light", 0.18, 0.0, 1.0).color("bg", "Background", [0.0; 4]).common(),
        def(I, "render_pass", s, "Draws the scene of a Render operator again with another output, camera, choice of objects or material.", render_pass).always().no_follow().op("render", "Render").menu("output", "Output", "same color depth normal position uv").str("geometry", "Only these objects", "").str("camera", "Other camera", "").str("lights", "Other lights", "").op("material", "Material for everything").tog("clear", "Transparent background", false).tog("aa", "Antialias", true).common(),
        def(I, "depth_image", s, "Shows how far everything is in the scene of a Render operator.", depth_image).always().no_follow().op("render", "Render").tog("autorange", "Find the range", true).f("near", "Near", 0.0, 0.0, 20.0).f("far", "Far", 10.0, 0.0, 100.0).tog("nearbright", "Near is bright", false).tog("units", "Real distances", false).f("empty", "Distance of nothing", 1000.0, 0.0, 10000.0).common(),
        def(I, "ssao", "Adjust", "Darkens corners and contact areas of a Render operator's picture. Connect that picture, or get the shading alone.", ssao).ins(0, 1).always().no_follow().op("render", "Render").f("radius", "Radius", 0.4, 0.01, 3.0).f("strength", "Strength", 1.0, 0.0, 1.0).f("power", "Contrast", 1.5, 0.1, 6.0).f("bias", "Ignore small gaps", 0.05, 0.0, 0.5).int("samples", "Samples", 24, 4, 64).color("shade", "Shade", black).tog("only", "Shading only", false).tog("fast", "Half resolution", false).common(),
        def(I, "render_panorama", s, "Draws the scene of a Render operator in every direction from one point, for reflections and domes.", render_panorama).always().no_follow().op("render", "Render").menu("layout_", "Layout", "panorama cube-cross cube-strip").tog("fromcamera", "From the camera", true).vec("t", "Move", "xyz", &[0.0], -5.0, 5.0).int("face", "Face size", 256, 16, 2048).f("near", "Near", 0.05, 0.001, 1.0).f("far", "Far", 500.0, 10.0, 2000.0).tog("aa", "Antialias", true).common(),
        def(I, "cube_map", "Combine", "Joins six square pictures (right, left, top, bottom, front, back) into a panorama or an unfolded cube.", cube_map).ins(1, 6).menu("layout_", "Layout", "panorama cube-cross cube-strip").common(),
        { let mut o = sh("projection", d, "Converts between panorama, fisheye, flat view, mirror ball and cube pictures, with a turn in between.", (1, 1), ""); o.shader = sphere("fn out_kind(k: i32) -> i32 { if (k == 0) { return 2; } if (k == 1) { return 0; } if (k == 2) { return 1; } return k; }\nfn px_(uv: vec2f) -> vec4f { let d = to_dir(uv, out_kind(i32(p.into)), p.fovout, aspect()); if (d.a < 0.5) { return vec4f(0.0); } var v = d.xyz; let xy = rot(v.xy, radians(-p.roll)); v = vec3f(xy, v.z); let yz = rot(v.yz, radians(p.pitch)); v = vec3f(v.x, yz); let xz = rot(v.xz, radians(p.yaw)); v = vec3f(xz.x, v.y, xz.y); let q = from_dir(v, i32(p.source), p.fovin, u.size[0].xy); return t0(q.xy) * q.z; }"); o }.menu("source", "From", Box::leak(format!("panorama {KINDS}").into_boxed_str())).menu("into", "To", Box::leak(format!("view panorama {KINDS}").replace("fisheye view", "fisheye").into_boxed_str())).f("fovin", "Input field of view", 180.0, 10.0, 360.0).f("fovout", "Output field of view", 90.0, 10.0, 360.0).f("yaw", "Turn", 0.0, -180.0, 180.0).f("pitch", "Tilt", 0.0, -90.0, 90.0).f("roll", "Roll", 0.0, -180.0, 180.0).common(),
        def(M, "in_material", "Utility", "An input connector of the surrounding component. Its own input is the fallback.", pass_through).ins(0, 1),
        def(M, "out_material", "Utility", "An output connector of the surrounding component.", pass_through).ins(1, 1),
        def(M, "depth_material", "Material", "Colours a surface by its distance from the camera.", depth_material).color("near", "Near", white).color("far", "Far", black).f("start", "Near distance", 1.0, 0.0, 20.0).f("end", "Far distance", 10.0, 0.0, 100.0).f("curve", "Curve", 1.0, 0.1, 4.0),
        def(M, "holdout_material", "Material", "Invisible, but hides whatever is behind it.", holdout),
        def(M, "line_material", "Material", "Draws lines and edges with dashes, a width, and colours that change with distance.", line_material).color("near", "Near", white).color("far", "Far", [0.2, 0.4, 0.8, 1.0]).f("start", "Near distance", 1.0, 0.0, 20.0).f("end", "Far distance", 10.0, 0.0, 100.0).f("width", "Line width", 2.0, 1.0, 20.0).int("dashes", "Dashes per segment", 0, 0, 50).f("dash", "Dash length", 0.5, 0.05, 0.95).tog("additive", "Additive", false),
    ]);
}
