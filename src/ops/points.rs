//! Point operators: clouds of up to millions of points that stay on the graphics card.
//! Most operators are one WGSL program run once per point; see `crate::points` for how those are put together.
use super::*;
use crate::data::*;
use crate::engine::Engine;
use crate::graph::NodeId;
use crate::points::{Attr, BUILTIN, Head, Job, MAX, NEAR, Points, check_name};
use bytemuck::cast_slice;
use glam::{Mat4, Vec3};
use std::collections::VecDeque;
mod ideas;

const F: Family = Family::Points;
type R<T> = Result<T, String>;

// ---------- helpers ----------
fn done(cx: &mut Cx, p: Points) -> Res { let t = match p.exact { Some(n) => format!("{n} points"), None => format!("up to {} points", p.cap) }; let own: Vec<_> = p.attrs.iter().filter(|a| !BUILTIN.iter().any(|b| b.0 == a.name)).map(|a| a.name.as_str()).collect(); cx.info(if own.is_empty() { t } else { format!("{t}\nalso has: {}", own.join(", ")) }); Ok(Out::Points(Arc::new(p))) }
fn input(cx: &Cx, i: usize) -> R<Arc<Points>> { cx.pts(i).cloned().ok_or_else(|| format!("connect points to input {}", i + 1)) }
fn head(cx: &Cx) -> Head { Head { time: cx.e.abs_time as f32, frame: cx.e.abs_frame as f32, dt: cx.e.dt.clamp(0.0, 0.1), ..Default::default() } }
fn job<'a>(cx: &Cx, a: Option<&'a Points>, code: impl Into<String>) -> Job<'a> { let (block, vals) = super::image::param_block(cx); Job { a, code: code.into(), block, vals, head: head(cx), ..Default::default() } }
fn total(cx: &Cx, n: &str) -> R<u32> { let v = cx.v(n).num().max(0.0); if v > MAX as f64 { Err(format!("{v} points is more than the limit of {MAX}")) } else { Ok(v as u32) } }
fn product(v: &[u32]) -> R<u32> { let n = v.iter().fold(1u64, |a, b| a.saturating_mul(*b as u64)); if n > MAX as u64 { Err(format!("that makes {n} points and the limit is {MAX}")) } else { Ok(n as u32) } }
fn fresh<'a>(cx: &Cx, n: u32, code: impl Into<String>) -> R<Job<'a>> { let c = cx.e.gpu.send(cast_slice(&[n, 0, 0, 0]))?; Ok(Job { size: Some((n, c, Some(n))), ..job(cx, None, code) }) }
/// What a text parameter such as "pos", "color.rgb" or "heat" refers to.
struct Spec { name: String, comps: Vec<usize>, w: u32 }
fn spec(p: &Points, s: &str) -> R<Spec> {
    let s = s.trim(); if s.is_empty() { return Err("name an attribute, such as pos, pos.y or color".into()); }
    let (n, c) = s.split_once('.').map_or((s, ""), |(a, b)| (a, b)); let w = p.width(n).ok_or_else(|| p.unknown(n))?;
    let comps: Vec<usize> = if c.is_empty() { (0..w as usize).collect() } else { c.chars().map(|c| "xyzw".find(c).or_else(|| "rgba".find(c)).filter(|i| *i < w as usize).ok_or_else(|| format!("'{n}' has {w} number{}, so '.{c}' does not exist", if w == 1 { "" } else { "s" }))).collect::<R<_>>()? };
    if comps.len() > 4 { return Err(format!("'{s}' names more than four numbers")); }
    Ok(Spec { name: n.into(), comps, w })
}
impl Spec {
    fn part(&self, i: usize, from: &str) -> String { if self.w == 1 { from.into() } else { format!("{from}[{}]", self.comps[i]) } }
    /// `fn NAME() -> vec4f`, unused numbers 0. `from` is where the attribute is read.
    fn get(&self, name: &str, from: &str) -> String { let from = format!("{from}{}", self.name); let v: Vec<_> = (0..4).map(|i| if i < self.comps.len() { self.part(i, &from) } else { "0.0".into() }).collect(); format!("fn {name}() -> vec4f {{ return vec4f({}); }}\n", v.join(", ")) }
    fn get_at(&self, name: &str, side: &str) -> String { let from = format!("{side}_{}(i)", self.name); let v: Vec<_> = (0..4).map(|i| if i < self.comps.len() { self.part(i, &from) } else { "0.0".into() }).collect(); format!("fn {name}(i: u32) -> vec4f {{ return vec4f({}); }}\n", v.join(", ")) }
    fn set(&self) -> String { let t = format!("pt.{}", self.name); format!("fn set_(v: vec4f) {{ {} }}\n", (0..self.comps.len()).map(|i| format!("{} = v[{i}];", self.part(i, &t))).collect::<Vec<_>>().join(" ")) }
    /// Getter and setter for the attribute the program changes.
    fn both(&self) -> String { format!("{}{}const N_ = {}u;\n", self.get("get_", "pt."), self.set(), self.comps.len()) }
}
/// Where to write a result: an existing attribute, or a new one as wide as `w`.
fn place(p: &Points, s: &str, w: u32, new: &mut Vec<(String, u32)>) -> R<Spec> {
    let n = s.trim(); if n.contains('.') || p.width(n).is_some() || n.is_empty() { return spec(p, n); }
    check_name(n)?; new.push((n.into(), w)); Ok(Spec { name: n.into(), comps: (0..w as usize).collect(), w })
}
/// Two values joined the way a "mode" menu says: set, add, multiply.
const JOIN: &str = "fn join_(old: vec4f, v: vec4f, how: f32) -> vec4f { if (how < 0.5) { return v; } if (how < 1.5) { return old + v; } return old * v; }\n";
fn filter(cx: &mut Cx, code: impl Into<String>) -> Res { let a = input(cx, 0)?; let j = job(cx, Some(&a), code); let p = cx.e.gpu.job(j)?; done(cx, p) }
/// Filter over the attribute named by the `attr` parameter.
fn on_attr(cx: &mut Cx, code: &str) -> Res { let a = input(cx, 0)?; let s = spec(&a, &cx.s("attr"))?; let j = job(cx, Some(&a), format!("{}{JOIN}{code}", s.both())); let p = cx.e.gpu.job(j)?; done(cx, p) }

// ---------- making points ----------
fn g_grid(cx: &mut Cx) -> Res { let d = ["cols", "rows", "layers"].map(|n| cx.i(n).max(1) as u32); let n = product(&d)?; let j = fresh(cx, n, "fn point(i: u32) {
  let n = vec3u(max(vec3f(p.cols, p.rows, p.layers), vec3f(1.0))); let c = vec3f(vec3u(i % n.x, (i / n.x) % n.y, i / (n.x * n.y))); let d = max(vec3f(n) - 1.0, vec3f(1.0));
  let t = select(c / d, vec3f(0.5), n == vec3u(1u)); let q = (t - 0.5) * size_() + (rnd3(i, u32(p.seed)) - 0.5) * p.jitter * size_() / d;
  pt.uv = t.xy;
  if (p.plane < 0.5) { pt.pos = q; pt.normal = vec3f(0.0, 0.0, 1.0); } else if (p.plane < 1.5) { pt.pos = vec3f(q.x, q.z, -q.y); pt.normal = vec3f(0.0, 1.0, 0.0); } else { pt.pos = vec3f(q.z, q.y, -q.x); pt.normal = vec3f(1.0, 0.0, 0.0); }
}")?; let p = cx.e.gpu.job(j)?; done(cx, p) }
fn shape(cx: &mut Cx, code: &str) -> Res { let n = total(cx, "count")?; let j = fresh(cx, n, code)?; let p = cx.e.gpu.job(j)?; done(cx, p) }
fn g_sphere(cx: &mut Cx) -> Res { shape(cx, "fn point(i: u32) {
  let n = max(f32(u.cap), 1.0); var d: vec3f; var k = 1.0; let s = u32(p.seed);
  if (p.kind < 0.5) { let y = 1.0 - (f32(i) + 0.5) / n * 2.0; let r = sqrt(max(0.0, 1.0 - y * y)); let a = TAU * fract(f32(i) * 0.6180339 + f32(i / 4096u) * 0.0); d = vec3f(cos(a) * r, y, sin(a) * r); } else { d = dir3(i, s); }
  if (p.kind > 1.5) { k = pow(rnd(i, s + 9u), 1.0 / 3.0); }
  pt.pos = d * k * rad_(); pt.normal = unit(d / max(abs(rad_()), vec3f(1e-6)), d); pt.uv = vec2f(atan2(d.x, d.z) / TAU + 0.5, asin(clamp(d.y, -1.0, 1.0)) / PI + 0.5);
}") }
fn g_box(cx: &mut Cx) -> Res { shape(cx, "fn point(i: u32) {
  let s = u32(p.seed); let r = rnd3(i, s) - 0.5; let e = abs(size_()); pt.uv = r.xy + 0.5;
  if (p.kind < 0.5) { pt.pos = r * size_(); pt.normal = unit(r, vec3f(0.0, 1.0, 0.0)); }
  else { let a = vec3f(e.y * e.z, e.x * e.z, e.x * e.y); let t = rnd(i, s + 5u) * max(a.x + a.y + a.z, 1e-12); let side = select(-1.0, 1.0, rnd(i, s + 6u) > 0.5); var n = vec3f(0.0, 0.0, side); if (t < a.x) { n = vec3f(side, 0.0, 0.0); } else if (t < a.x + a.y) { n = vec3f(0.0, side, 0.0); } pt.normal = n; pt.pos = mix(r, n * 0.5, abs(n)) * size_(); }
}") }
fn g_circle(cx: &mut Cx) -> Res { shape(cx, "fn point(i: u32) {
  let n = f32(u.cap); let s = u32(p.seed); let arc = p.arc / 360.0; var a: f32; var r = 1.0;
  if (p.kind < 0.5) { a = f32(i) / max(select(n - 1.0, n, abs(arc) > 0.99999), 1.0) * arc; }
  else { let k = p.inner * p.inner; if (p.kind < 1.5) { a = fract(f32(i) * 0.6180339) * arc; r = sqrt(mix(k, 1.0, (f32(i) + 0.5) / n)); } else { a = rnd(i, s) * arc; r = sqrt(mix(k, 1.0, rnd(i, s + 1u))); } }
  let d = vec2f(cos(a * TAU), sin(a * TAU)); pt.pos = vec3f(d * r * p.radius, 0.0); pt.uv = vec2f(a, r); pt.normal = vec3f(0.0, 0.0, 1.0);
}") }
fn g_line(cx: &mut Cx) -> Res { shape(cx, "fn point(i: u32) {
  let t = (f32(i) + (rnd(i, u32(p.seed)) - 0.5) * p.jitter) / max(f32(u.cap) - 1.0, 1.0); pt.pos = mix(a_(), b_(), t); pt.uv = vec2f(t, 0.0); pt.normal = unit(b_() - a_(), vec3f(1.0, 0.0, 0.0));
}") }
fn g_spiral(cx: &mut Cx) -> Res { shape(cx, "fn point(i: u32) {
  let t = f32(i) / max(f32(u.cap) - 1.0, 1.0); let a = t * p.turns * TAU; let r = mix(p.start, p.end, t); let d = vec3f(cos(a), 0.0, -sin(a)); pt.pos = d * r + vec3f(0.0, (t - 0.5) * p.height, 0.0); pt.uv = vec2f(t, 0.0); pt.normal = d;
}") }
fn g_torus(cx: &mut Cx) -> Res { shape(cx, "fn point(i: u32) {
  let s = u32(p.seed); let n = max(f32(u.cap), 1.0); var a = (f32(i) + 0.5) / n; var b = fract(f32(i) * 0.6180339); var k = 1.0;
  if (p.kind > 0.5) { a = rnd(i, s); b = rnd(i, s + 1u); } if (p.kind > 1.5) { k = sqrt(rnd(i, s + 2u)); }
  let o = vec3f(cos(a * TAU), 0.0, -sin(a * TAU)); let d = o * cos(b * TAU) + vec3f(0.0, sin(b * TAU), 0.0); pt.pos = o * p.radius + d * p.tube * k; pt.normal = d; pt.uv = vec2f(a, b);
}") }

// ---------- to and from other families ----------
#[derive(Default)] struct Sent { mesh: Option<Arc<Mesh>>, kind: String, p: Option<Points>, tri: Option<Arc<wgpu::Buffer>>, n: u32 }
fn from_mesh(cx: &mut Cx) -> Res {
    let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let kind = cx.s("spots"); let mut st: Box<Sent> = cx.take();
    if kind == "surface" {
        // Triangles with their running area go to the GPU once per mesh.
        if st.kind != kind || !st.mesh.as_ref().is_some_and(|x| Arc::ptr_eq(x, &m)) {
            let mut ix = vec![]; for q in m.prims.iter().filter(|p| p.closed) { crate::render::triangulate(&m, q, &mut ix); }
            let mut v: Vec<f32> = Vec::with_capacity(ix.len() * 12); let mut sum = 0.0f64;
            for t in ix.chunks_exact(3) { let q = [0, 1, 2].map(|k| m.pts[t[k] as usize]); let a = (q[1].p - q[0].p).cross(q[2].p - q[0].p).length() * 0.5; if !a.is_finite() || a <= 0.0 { continue; } sum += a as f64; for (k, q) in q.iter().enumerate() { v.extend(q.p.to_array()); v.push(if k == 0 { sum as f32 } else { 0.0 }); v.extend(q.n.to_array()); v.push(0.0); v.extend(q.c.to_array()); v.extend(q.uv.to_array()); v.extend([0.0; 2]); } }
            *st = Sent { mesh: Some(m.clone()), kind, n: (v.len() / 48) as u32, tri: Some(cx.e.gpu.send(cast_slice(&v))?), p: None };
        }
        let (tri, k) = (st.tri.clone().unwrap(), st.n); cx.put(st); if k == 0 { return Err("this mesh has no faces to spread points on".into()); }
        let n = total(cx, "count")?; let mut j = fresh(cx, n, "fn area_(t: u32) -> f32 { return tri_[t * 12u].w; }
fn point(i: u32) {
  let s = u32(p.seed); let want = rnd(i, s) * area_(u.b - 1u); var lo = 0u; var hi = u.b - 1u;
  while (lo < hi) { let m = (lo + hi) / 2u; if (area_(m) < want) { lo = m + 1u; } else { hi = m; } }
  var a = rnd(i, s + 1u); var b = rnd(i, s + 2u); if (a + b > 1.0) { a = 1.0 - a; b = 1.0 - b; } let w = vec3f(1.0 - a - b, a, b); let k = lo * 12u;
  pt.pos = tri_[k].xyz * w.x + tri_[k + 4u].xyz * w.y + tri_[k + 8u].xyz * w.z; pt.normal = unit(tri_[k + 1u].xyz * w.x + tri_[k + 5u].xyz * w.y + tri_[k + 9u].xyz * w.z, vec3f(0.0, 1.0, 0.0));
  pt.color = tri_[k + 2u] * w.x + tri_[k + 6u] * w.y + tri_[k + 10u] * w.z; pt.uv = tri_[k + 3u].xy * w.x + tri_[k + 7u].xy * w.y + tri_[k + 11u].xy * w.z;
}")?; j.bufs = vec![("tri_", "read", "array<vec4f>", &tri)]; j.head.b = k; let p = cx.e.gpu.job(j)?; return done(cx, p);
    }
    if st.kind != kind || st.p.is_none() || !st.mesh.as_ref().is_some_and(|x| Arc::ptr_eq(x, &m)) {
        let q = &m.pts; let f3 = |f: fn(&Point) -> Vec3| q.iter().flat_map(|p| f(p).to_array()).collect::<Vec<f32>>();
        let mut v = vec![("pos", 3, f3(|p| p.p)), ("normal", 3, f3(|p| p.n)), ("uv", 2, q.iter().flat_map(|p| p.uv.to_array()).collect())];
        if q.iter().any(|p| p.c != glam::Vec4::ONE) { v.push(("color", 4, q.iter().flat_map(|p| p.c.to_array()).collect())); } if q.iter().any(|p| p.size != 1.0) { v.push(("size", 1, q.iter().map(|p| p.size).collect())); } if !m.vel.is_empty() { v.push(("vel", 3, m.vel.iter().flat_map(|p| p.to_array()).collect())); }
        *st = Sent { mesh: Some(m.clone()), kind, p: Some(cx.e.gpu.points_from(q.len(), v)?), ..Default::default() };
    }
    let p = st.p.clone().unwrap(); cx.put(st); done(cx, p)
}
fn to_mesh(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let most = total(cx, "most")?; let g = &mut cx.e.gpu; let mut get = |n: &str| if a.get(n).is_some() { g.read_attr(&a, n, most).map(Some) } else { Ok(None) };
    let (p, n, uv, c, s, v) = (get("pos")?, get("normal")?, get("uv")?, get("color")?, get("size")?, get("vel")?); let k = g.count_of(&a)?.min(most) as usize;
    let v3 = |v: &Option<Vec<f32>>, i: usize, d: Vec3| v.as_ref().map_or(d, |v| Vec3::from_slice(&v[i * 3..]));
    let mut m = Mesh { pts: (0..k).map(|i| Point { p: v3(&p, i, Vec3::ZERO), n: v3(&n, i, Vec3::Z), uv: uv.as_ref().map_or(glam::Vec2::ZERO, |v| glam::Vec2::from_slice(&v[i * 2..])), c: c.as_ref().map_or(glam::Vec4::ONE, |v| glam::Vec4::from_slice(&v[i * 4..])), size: s.as_ref().map_or(1.0, |v| v[i]) }).collect(), vel: if v.is_some() { (0..k).map(|i| v3(&v, i, Vec3::ZERO)).collect() } else { vec![] }, ..Default::default() };
    let l = match cx.m("join") { "line" => k, "lines" => cx.i("length").max(2) as usize, _ => 0 }; if l > 1 { let mut i = 0; while i < k { let e = (i + l).min(k); if e - i > 1 { m.line((i as u32..e as u32).collect()); } i = e; } }
    cx.info(format!("{k} points")); Ok(Out::Mesh(Arc::new(m)))
}
/// Which attribute and number a channel or column name stands for.
fn slot(n: &str) -> Option<(&'static str, u32, usize)> {
    Some(match n { "x" | "tx" | "pos_x" => ("pos", 3, 0), "y" | "ty" | "pos_y" => ("pos", 3, 1), "z" | "tz" | "pos_z" => ("pos", 3, 2), "vx" | "vel_x" => ("vel", 3, 0), "vy" | "vel_y" => ("vel", 3, 1), "vz" | "vel_z" => ("vel", 3, 2), "nx" | "normal_x" => ("normal", 3, 0), "ny" | "normal_y" => ("normal", 3, 1), "nz" | "normal_z" => ("normal", 3, 2),
        "r" | "color_r" => ("color", 4, 0), "g" | "color_g" => ("color", 4, 1), "b" | "color_b" => ("color", 4, 2), "a" | "color_a" => ("color", 4, 3), "u" | "uv_x" => ("uv", 2, 0), "v" | "uv_y" => ("uv", 2, 1), "rx" => ("rot", 3, 0), "ry" => ("rot", 3, 1), "rz" => ("rot", 3, 2), "sx" => ("scale", 3, 0), "sy" => ("scale", 3, 1), "sz" => ("scale", 3, 2), "size" => ("size", 1, 0), "id" => ("id", 1, 0), "age" => ("age", 1, 0), _ => return None })
}
/// Columns of numbers become attributes; names that mean nothing special become attributes of their own.
fn from_columns(cx: &mut Cx, n: usize, cols: Vec<(String, Vec<f32>)>) -> Res {
    if n > MAX as usize { return Err(format!("{n} points is more than the limit of {MAX}")); }
    let mut v: Vec<(String, u32, Vec<f32>)> = vec![];
    for (name, c) in cols {
        let clean: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect(); if clean.is_empty() { continue; }
        let (a, w, k) = match slot(&clean) { Some((a, w, k)) => (a.to_string(), w, k), None => { check_name(&clean)?; (clean, 1, 0) } };
        let i = match v.iter().position(|x| x.0 == a) { Some(i) => i, None => { v.push((a.clone(), w, vec![if matches!(a.as_str(), "color" | "scale") { 1.0 } else { 0.0 }; n * w as usize])); v.len() - 1 } };
        for (j, x) in c.iter().take(n).enumerate() { v[i].2[j * w as usize + k] = *x; }
    }
    let p = cx.e.gpu.points_from(n, v.iter_mut().map(|(a, w, d)| (a.as_str(), *w, std::mem::take(d))).collect())?; done(cx, p)
}
fn from_signal(cx: &mut Cx) -> Res { let s = cx.sig(0).cloned().ok_or("connect a signal")?; let cols = s.ch.iter().map(|c| (c.name.clone(), c.v.clone())).collect(); from_columns(cx, s.len(), cols) }
fn from_data(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect a table")?; if t.is_text { return Err("this needs a table with named columns, not plain text".into()); }
    let Some(h) = t.rows.first() else { return from_columns(cx, 0, vec![]) }; let n = t.rows.len() - 1;
    let cols = h.iter().enumerate().map(|(k, name)| (name.clone(), t.rows[1..].iter().map(|r| r.get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)).collect())).collect(); from_columns(cx, n, cols)
}
/// Read the attributes listed in `attrs`, one named column per number.
fn columns(cx: &mut Cx) -> R<Vec<(String, Vec<f32>)>> {
    let a = input(cx, 0)?; let most = total(cx, "most")?; let list = cx.s("attrs"); let mut o = vec![];
    for n in list.split([' ', ',']).filter(|s| !s.is_empty()) {
        let s = spec(&a, n)?; let v = cx.e.gpu.read_attr(&a, &s.name, most)?;
        for c in &s.comps { let name = match (s.name.as_str(), c) { ("pos", c) => ["tx", "ty", "tz"][*c].into(), ("vel", c) => ["vx", "vy", "vz"][*c].into(), ("normal", c) => ["nx", "ny", "nz"][*c].into(), ("color", c) => ["r", "g", "b", "a"][*c].into(), ("uv", c) => ["u", "v"][*c].into(), ("rot", c) if s.w == 3 => ["rx", "ry", "rz"][*c].into(), ("scale", c) if s.w == 3 => ["sx", "sy", "sz"][*c].into(), (n, _) if s.w == 1 => n.to_string(), (n, c) => format!("{n}_{}", ["x", "y", "z", "w"][*c]) }; o.push((name, v.iter().skip(*c).step_by(s.w as usize).copied().collect())); }
    }
    Ok(o)
}
fn to_signal(cx: &mut Cx) -> Res { let mut s = Signal::new(60.0); for (n, v) in columns(cx)? { s.push(n, v); } s.dedup(); Ok(Out::Signal(Arc::new(s))) }
fn to_data(cx: &mut Cx) -> Res { let c = columns(cx)?; let n = c.first().map_or(0, |c| c.1.len()); let mut rows = vec![c.iter().map(|c| c.0.clone()).collect::<Vec<_>>()]; rows.extend((0..n).map(|i| c.iter().map(|c| format!("{}", c.1[i])).collect())); Ok(Out::Data(Arc::new(Table::from_rows(rows)))) }
fn from_image(cx: &mut Cx) -> Res {
    let t = cx.img(0).cloned().ok_or("connect an image")?; let w = cx.i("cols").max(1) as u32; let h = match cx.i("rows") { r if r > 0 => r as u32, _ => ((w as f32 * t.h as f32 / t.w as f32).round() as u32).max(1) }; let n = product(&[w, h])?;
    let mut j = fresh(cx, n, "fn point(i: u32) {
  let g = vec2f(f32(u.b), f32(u.c)); let uv = (vec2f(f32(i % u.b), f32(i / u.b)) + 0.5) / g; let c = img(uv); let col = vec4f(c.rgb / max(c.a, 1e-5), c.a); let l = dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722));
  pt.uv = uv; pt.pos = vec3f((uv - 0.5) * vec2f(p.width, p.width * p.aspect_), l * p.depth); if (p.takes > 0.5) { pt.pos = c.xyz; } if (p.color > 0.5) { pt.color = col; }
}".replace("p.aspect_", &format!("{:?}", t.h as f32 / t.w.max(1) as f32)))?; j.tex = vec![("img", t)]; j.head.b = w; j.head.c = h; let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn to_image(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let s = spec(&a, &cx.s("attr"))?; let w = match cx.i("cols") { c if c > 0 => c as u32, _ => (a.cap as f64).sqrt().ceil().max(1.0) as u32 }; let h = a.cap.div_ceil(w).max(1); let m = cx.e.gpu.limit(); if w > m || h > m { return Err(format!("the picture would be {w} x {h} and the limit is {m}")); }
    let t = super::image::out_tex(cx, w, h, wgpu::TextureFormat::Rgba32Float); let half = t.fmt != wgpu::TextureFormat::Rgba32Float; let row = (w * if half { 8 } else { 16 }).next_multiple_of(256); let b = cx.e.gpu.store(row as u64 * h as u64)?; cx.e.gpu.fill(&b, row / 4 * h, 0)?;
    let save = if half { "let k = (i / u.b) * u.c + (i % u.b) * 2u; o_[k] = pack2x16float(v.xy); o_[k + 1u] = pack2x16float(v.zw);" } else { "let k = (i / u.b) * u.c + (i % u.b) * 4u; for (var c = 0u; c < 4u; c++) { o_[k + c] = bitcast<u32>(v[c]); }" };
    let mut j = job(cx, Some(&a), format!("{}fn point(i: u32) {{ var v = get_(); if ({}u < 4u) {{ v.w = 1.0; }} {save} }}", s.get("get_", "pt."), s.comps.len())); j.bufs = vec![("o_", "read_write", "array<u32>", &b)]; j.head.b = w; j.head.c = row / 4; cx.e.gpu.job(j)?;
    cx.e.gpu.buffer_to_tex(&b, row, &t); Ok(Out::Image(t))
}

// ---------- changing attributes ----------
fn o_noise(cx: &mut Cx) -> Res { on_attr(cx, "fn point(i: u32) {
  var q = (pt.pos + off_()) / max(abs(p.period), 1e-4) + p.seed * 17.31; let t = u.time * p.speed; var n = vec3f(0.0); var k = 1.0; var sum = 0.0;
  if (!fin3(q)) { return; }
  for (var o = 0u; o < u32(clamp(p.octaves, 1.0, 8.0)); o++) { if (p.kind < 0.5) { n += field(q, t).v * k; } else if (p.kind < 1.5) { n += curl(q, t) * k; } else { n += (rnd3(u32(pt.id), u32(p.seed) + o) * 2.0 - 1.0) * k; } sum += k; k *= p.rough; q = q * 2.0 + 5.3; }
  let v = vec4f(n / max(sum, 1e-6), 0.0) * p.amp; let old = get_(); var r = old + v; if (p.mode > 1.5) { r = v; } else if (p.mode > 0.5) { r = old * (1.0 + v); } set_(r);
}") }
fn mats(cx: &Cx, m: &[Mat4]) -> R<Arc<wgpu::Buffer>> { let v: Vec<f32> = m.iter().flat_map(|m| m.to_cols_array()).collect(); cx.e.gpu.send(cast_slice(&v)) }
/// Matrix of the shared transform parameters around the pivot.
fn xform(cx: &Cx) -> Mat4 { let p = cx.v3("p"); Mat4::from_translation(p) * matrix(cx.v3("t"), cx.v3("r"), cx.v3("s") * cx.f("scale")) * Mat4::from_translation(-p) }
fn o_transform(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let m = xform(cx); let mut n = m.inverse().transpose(); if !n.is_finite() { n = Mat4::IDENTITY; } let b = mats(cx, &[m, n])?; let k = cx.v3("s").max_element() * cx.f("scale");
    let mut code = String::from("fn point(i: u32) { pt.pos = (m_[0] * vec4f(pt.pos, 1.0)).xyz;"); if a.get("normal").is_some() { code += " pt.normal = unit((m_[1] * vec4f(pt.normal, 0.0)).xyz, pt.normal);"; } if a.get("vel").is_some() && cx.b("turnvel") { code += " pt.vel = (m_[0] * vec4f(pt.vel, 0.0)).xyz;"; } if cx.b("sizes") { code += &format!(" pt.size *= {:?};", if k.is_finite() { k } else { 1.0 }); }
    let mut j = job(cx, Some(&a), code + " }"); j.bufs = vec![("m_", "read", "array<mat4x4f>", &b)]; let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_math(cx: &mut Cx) -> Res { on_attr(cx, "fn point(i: u32) {
  let a = get_(); let b = value_(); var r = a; switch (i32(p.operation)) {
    case 0 { r = a + b; } case 1 { r = a - b; } case 2 { r = a * b; } case 3 { r = select(a / b, vec4f(0.0), b == vec4f(0.0)); } case 4 { r = b; } case 5 { r = min(a, b); } case 6 { r = max(a, b); }
    case 7 { r = sign(a) * pow(abs(a), b); } case 8 { r = select(a - floor(a / b) * b, vec4f(0.0), b == vec4f(0.0)); } default { }
  } set_(mix(a, r, p.blend));
}") }
fn o_function(cx: &mut Cx) -> Res { on_attr(cx, "fn point(i: u32) {
  let a = get_() * p.pre + p.shift; var r = a; switch (i32(p.function)) {
    case 0 { r = unit4_(a); } case 1 { r = vec4f(length(a)); } case 2 { r = abs(a); } case 3 { r = -a; } case 4 { r = sin(a); } case 5 { r = cos(a); } case 6 { r = tan(a); } case 7 { r = asin(clamp(a, vec4f(-1.0), vec4f(1.0))); } case 8 { r = acos(clamp(a, vec4f(-1.0), vec4f(1.0))); } case 9 { r = atan(a); }
    case 10 { r = sqrt(max(a, vec4f(0.0))); } case 11 { r = a * a; } case 12 { r = exp(min(a, vec4f(80.0))); } case 13 { r = log(max(a, vec4f(1e-30))); } case 14 { r = floor(a); } case 15 { r = ceil(a); } case 16 { r = round(a); } case 17 { r = fract(a); } case 18 { r = sign(a); } default { r = select(1.0 / a, vec4f(0.0), a == vec4f(0.0)); }
  } set_(r * p.post);
}
fn unit4_(v: vec4f) -> vec4f { let l = length(v); if (l > 1e-12 && fin(l)) { return v / l; } return vec4f(0.0); }") }
fn o_limit(cx: &mut Cx) -> Res { on_attr(cx, "fn point(i: u32) {
  let a = get_(); let lo = vec4f(min(p.lo, p.hi)); let w = vec4f(abs(p.hi - p.lo)); var r = a;
  if (p.mode < 0.5) { r = clamp(a, lo, lo + w); } else if (p.mode < 1.5) { r = lo + select(fract((a - lo) / w) * w, vec4f(0.0), w == vec4f(0.0)); } else if (p.mode < 2.5) { let t = (a - lo) / max(w, vec4f(1e-20)); r = lo + (1.0 - abs(fract(t * 0.5) * 2.0 - 1.0)) * w; }
  else { let l = length(a); if (l > p.hi) { r = a / l * p.hi; } if (l < p.lo && l > 1e-12) { r = a / l * p.lo; } }
  set_(r);
}") }
fn o_quantize(cx: &mut Cx) -> Res { on_attr(cx, "fn point(i: u32) {
  let a = get_(); if (p.step <= 0.0) { return; } let k = (a - p.offset) / p.step; var r = round(k); if (p.round > 1.5) { r = ceil(k); } else if (p.round > 0.5) { r = floor(k); } set_(mix(a, r * p.step + p.offset, p.blend));
}") }
fn o_remap(cx: &mut Cx) -> Res { on_attr(cx, "fn point(i: u32) {
  let a = get_(); let w = p.fromhi - p.fromlo; var t = select((a - p.fromlo) / w, vec4f(0.0), w == 0.0); if (p.clamp > 0.5) { t = clamp(t, vec4f(0.0), vec4f(1.0)); } if (p.curve != 1.0) { t = sign(t) * pow(abs(t), vec4f(max(p.curve, 0.001))); } set_(p.tolo + t * (p.tohi - p.tolo));
}") }
fn o_pattern(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let s = spec(&a, &cx.s("attr"))?; let over = cx.s("over"); let by = if over.trim().is_empty() { "fn by_() -> f32 { return f32(at_) / max(f32(cnt_[0]) - 1.0, 1.0); }\n".to_string() } else { format!("{}fn by_() -> f32 {{ return v_().x; }}\n", spec(&a, &over)?.get("v_", "pt.")) };
    let j = job(cx, Some(&a), format!("var<private> at_: u32;\n{}{JOIN}{by}{}", s.both(), "fn point(i: u32) {
  at_ = i; let t = by_() * p.cycles + p.phase + vec4f(0.0, 1.0, 2.0, 3.0) * p.spread; let f = fract(t); var r = f;
  switch (i32(p.shape)) { case 0 { r = f; } case 1 { r = sin(t * TAU); } case 2 { r = 1.0 - abs(f * 2.0 - 1.0); } case 3 { r = step(vec4f(0.5), f); } case 4 { r = t; } default { r = vec4f(rnd3(i, u32(p.seed)), rnd(i, u32(p.seed) + 3u)); } }
  set_(join_(get_(), r * p.amp + p.offset, p.mode));
}")); let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_combine(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let b = cx.pts(1).cloned(); let (sa, sb) = (spec(&a, &cx.s("a"))?, spec(b.as_deref().unwrap_or(&a), &cx.s("b"))?); let single = matches!(cx.m("operation"), "distance" | "dot"); let mut new = vec![]; let to = cx.s("to"); let w = if single { 1 } else { sa.comps.len() as u32 };
    let t = if to.trim().is_empty() { spec(&a, &cx.s("a"))? } else { place(&a, &to, w, &mut new)? };
    // One number against several counts for all of them.
    let spread = |s: &Spec| if s.comps.len() == 1 { ".xxxx" } else { "" };
    let mut j = job(cx, Some(&a), format!("{}{}{}{}", sa.get("x_", "pt."), if b.is_some() { sb.get_at("y_", "b") } else { sb.get("yy_", "pt.") + "fn y_(i: u32) -> vec4f { return yy_(); }\n" }, t.set(), "fn point(i: u32) {
  let a = x_()AA; IFB let b = y_(i)BB; var r = a; switch (i32(p.operation)) {
    case 0 { r = a + b; } case 1 { r = a - b; } case 2 { r = a * b; } case 3 { r = select(a / b, vec4f(0.0), b == vec4f(0.0)); } case 4 { r = mix(a, b, p.mix); } case 5 { r = min(a, b); } case 6 { r = max(a, b); } case 7 { r = vec4f(distance(x_(), y_(i))); } case 8 { r = vec4f(dot(x_(), y_(i))); } case 9 { r = vec4f(cross(a.xyz, b.xyz), 0.0); } default { r = b; }
  } set_(r * p.gain);
}".replace("AA", spread(&sa)).replace("BB", spread(&sb)).replace("IFB", if b.is_some() { "if (i >= b_count()) { return; }" } else { "" }))); j.b = b.as_deref(); j.new = new;
    let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_color(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mode = cx.s("mode"); let by = if mode == "constant" { "fn v_() -> vec4f { return vec4f(0.0); }\n".into() } else { spec(&a, &cx.s("by"))?.get("vv_", "pt.") + &format!("fn v_() -> vec4f {{ {} }}\n", if spec(&a, &cx.s("by"))?.comps.len() > 1 { "return vec4f(length(vv_()));" } else { "return vv_();" }) };
    let j = job(cx, Some(&a), format!("{by}{}", "fn point(i: u32) {
  let w = p.hi - p.lo; let t = select(clamp((v_().x - p.lo) / w, 0.0, 1.0), 0.0, w == 0.0); var c = a_(); if (p.mode < 0.5) { c = mix(a_(), b_(), t); } else if (p.mode < 1.5) { c = vec4f(hsv2rgb(vec3f(p.hue + t * p.range, p.saturation, 1.0)), 1.0); }
  if (p.multiply > 0.5) { c *= pt.color; } pt.color = c;
}")); let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_lookup(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; if cx.s("image").is_empty() { return Err("choose an image to read from".into()); } let t = cx.refer_img("image").ok_or_else(|| format!("'{}' is not an image", cx.s("image")))?; let mut new = vec![]; let s = place(&a, &cx.s("attr"), 4, &mut new)?;
    let at = match cx.m("at") { "uv" => "fn at_() -> vec2f { return pt.uv; }\n".to_string(), "xy" => "fn at_() -> vec2f { return pt.pos.xy / max(abs(p.area), 1e-6) + 0.5; }\n".into(), "xz" => "fn at_() -> vec2f { return vec2f(pt.pos.x, -pt.pos.z) / max(abs(p.area), 1e-6) + 0.5; }\n".into(), _ => spec(&a, &cx.s("by"))?.get("v_", "pt.") + "fn at_() -> vec2f { return vec2f((v_().x - p.lo) / select(p.hi - p.lo, 1.0, p.hi == p.lo), 0.5); }\n" };
    let mut j = job(cx, Some(&a), format!("{}{JOIN}{at}{}", s.both(), "fn point(i: u32) {
  var q = at_(); if (p.repeat > 0.5) { q = fract(q); } var c = img(q); if (p.unmultiply > 0.5) { c = vec4f(c.rgb / max(c.a, 1e-5), c.a); } if (N_ == 1u) { c = vec4f(dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722))); }
  set_(join_(get_(), c * p.amount + p.offset, p.mode));
}")); j.tex = vec![("img", t)]; j.new = new; let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_attribute(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mut new = vec![]; let n = cx.s("name"); let w = cx.i("width").clamp(1, 4) as u32; let known = a.get(&n).is_some(); let s = place(&a, &n, w, &mut new)?; if known && cx.b("keep") { return done(cx, (*a).clone()); }
    let mut j = job(cx, Some(&a), format!("{}fn point(i: u32) {{ set_(value_() + (vec4f(rnd3(i, u32(p.seed)), rnd(i, u32(p.seed) + 3u)) * 2.0 - 1.0) * p.vary); }}", s.set())); j.new = new; let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_attributes(cx: &mut Cx) -> Res {
    let mut p = (*input(cx, 0)?).clone(); let words = |s: String| s.split([' ', ',']).filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
    let (remove, keep) = (words(cx.s("remove")), words(cx.s("keep"))); let (from, to) = (cx.s("from").trim().to_string(), cx.s("to").trim().to_string());
    if !from.is_empty() && !to.is_empty() {
        let w = p.width(&from).ok_or_else(|| p.unknown(&from))?; check_name(&to)?; if let Some(b) = BUILTIN.iter().find(|b| b.0 == to) && b.1 != w { return Err(format!("'{to}' holds {} numbers and '{from}' holds {w}", b.1)); }
        let j = Job { a: Some(&p), new: vec![], code: format!("fn point(i: u32) {{ pt.{from} = a_{from}(i); }}"), ..Default::default() }; let src = match p.get(&from) { Some(a) => a.clone(), None => cx.e.gpu.job(j)?.get(&from).cloned().ok_or("nothing to copy")? };
        if cx.m("how") == "rename" { p.attrs.retain(|a| a.name != from); } p.set(Attr { name: to, ..src });
    }
    for n in &remove { if p.width(n).is_none() { return Err(p.unknown(n)); } } p.attrs.retain(|a| !remove.contains(&a.name) && (keep.is_empty() || keep.contains(&a.name))); done(cx, p)
}
fn o_twist(cx: &mut Cx) -> Res { filter(cx, "// Everything happens in a frame whose y is the chosen axis.
fn in_(q: vec3f) -> vec3f { if (p.axis < 0.5) { return q; } if (p.axis < 1.5) { return q.yxz * vec3f(-1.0, 1.0, 1.0); } return q.xzy * vec3f(1.0, 1.0, -1.0); }
fn out_(q: vec3f) -> vec3f { if (p.axis < 0.5) { return q; } if (p.axis < 1.5) { return vec3f(q.y, -q.x, q.z); } return vec3f(q.x, -q.z, q.y); }
fn turn_(q: vec2f, a: f32) -> vec2f { let c = cos(a); let s = sin(a); return vec2f(q.x * c + q.y * s, q.y * c - q.x * s); }
fn point(i: u32) {
  var q = in_(pt.pos - c_()); var n = in_(pt.normal); let k = radians(p.amount);
  if (p.kind < 0.5) { let a = q.y * k; let t = turn_(q.xz, a); q = vec3f(t.x, q.y, t.y); let m = turn_(n.xz, a); n = vec3f(m.x, n.y, m.y); }
  else if (p.kind < 1.5) { if (abs(k) > 1e-5) { let a = q.y * k; let r = 1.0 / k; q = vec3f(r - (r - q.x) * cos(a), (r - q.x) * sin(a), q.z); let m = turn_(n.xy, a); n = vec3f(m, n.z); } }
  else { let s = max(1.0 + q.y * p.amount * 0.01, 0.0); q = vec3f(q.x * s, q.y, q.z * s); }
  pt.pos = out_(q) + c_(); pt.normal = out_(n);
}") }
fn o_aim(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let dir = if cx.m("toward") == "point" { "fn d_() -> vec3f { return t_() - pt.pos; }\n".to_string() } else { let n = cx.s("attr"); let s = spec(&a, &n)?; if s.comps.len() != 3 { return Err(format!("'{n}' is not a direction: it needs three numbers")); } s.get("v_", "pt.") + "fn d_() -> vec3f { return v_().xyz; }\n" };
    let mut j = job(cx, Some(&a), format!("{dir}{}", "fn point(i: u32) {
  let f = unit(d_(), vec3f(0.0, 0.0, 1.0)); let up = select(vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.0, 1.0), abs(f.y) > 0.999); let s = normalize(cross(up, f)); let v = cross(f, s);
  var x = s; var y = v; var z = f; if (p.axis > 1.5) { x = f; y = v; z = -s; } else if (p.axis > 0.5) { x = s; y = f; z = -v; }
  pt.rot = degrees(vec3f(atan2(y.z, z.z), asin(clamp(-x.z, -1.0, 1.0)), atan2(x.y, x.x)));
}")); j.new = vec![("rot".into(), 3)]; let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_blend(cx: &mut Cx) -> Res {
    let (a, b) = (input(cx, 0)?, input(cx, 1)?); let mut set = String::new();
    for n in ["pos", "vel", "color", "size", "normal", "uv"].iter().filter(|n| a.get(n).is_some() || b.get(n).is_some()) { set += &format!(" pt.{n} = mix(pt.{n}, b_{n}(k), t);"); }
    for x in a.attrs.iter().filter(|x| !BUILTIN.iter().any(|b| b.0 == x.name) && b.get(&x.name).is_some_and(|y| y.w == x.w)) { set += &format!(" pt.{0} = mix(pt.{0}, b_{0}(k), t);", x.name); }
    let mut j = job(cx, Some(&a), format!("fn point(i: u32) {{ let n = b_count(); if (n == 0u) {{ return; }} let k = i % n; var t = clamp(p.blend * (1.0 + p.stagger) - rnd(i, u32(p.seed)) * p.stagger, 0.0, 1.0); if (p.ease > 0.5) {{ t = t * t * (3.0 - 2.0 * t); }}{set} }}")); j.b = Some(&b); let p = cx.e.gpu.job(j)?; done(cx, p)
}

// ---------- which points, and in what order ----------
fn o_delete(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let test = match cx.m("by") { "value" => { let s = spec(&a, &cx.s("attr"))?; format!("{}fn hit_(i: u32) -> bool {{ let v = {}; return v >= p.lo && v <= p.hi; }}\n", s.get("v_", "pt."), if s.comps.len() == 1 { "v_().x" } else { "length(v_())" }) }
        "random" => "fn hit_(i: u32) -> bool { return rnd(u32(pt.id), u32(p.seed)) < p.fraction; }\n".into(), "range" => "fn hit_(i: u32) -> bool { return f32(i) >= p.start && f32(i) < p.start + p.count; }\n".into(), "every" => "fn hit_(i: u32) -> bool { return i % u32(max(p.every, 1.0)) == u32(max(p.start, 0.0)) % u32(max(p.every, 1.0)); }\n".into(),
        "sphere" => "fn hit_(i: u32) -> bool { return length((pt.pos - c_()) / max(abs(size_()) * 0.5, vec3f(1e-9))) <= 1.0; }\n".into(), "box" => "fn hit_(i: u32) -> bool { return all(abs(pt.pos - c_()) <= abs(size_()) * 0.5); }\n".into(), _ => "fn hit_(i: u32) -> bool { return !fin3(pt.pos); }\n".to_string() };
    let g = &mut cx.e.gpu; let f = g.store((a.cap as u64 + 1) * 4)?; g.fill(&f, a.cap + 1, 0)?;
    let mut j = job(cx, Some(&a), format!("{test}fn point(i: u32) {{ if (hit_(i) == (p.keep > 0.5)) {{ f_[i] = 1u; }} }}")); j.bufs = vec![("f_", "read_write", "array<u32>", &f)]; cx.e.gpu.job(j)?;
    let p = cx.e.gpu.compact(&a, &f)?; done(cx, p)
}
fn o_merge(cx: &mut Cx) -> Res { let v: Vec<Arc<Points>> = (0..cx.ins.len()).filter_map(|i| cx.pts(i).cloned()).collect(); if v.is_empty() { return Err("connect points".into()); } let r: Vec<&Points> = v.iter().map(|p| &**p).collect(); let k = cx.b("ids"); let p = cx.e.gpu.merge(&r, k)?; done(cx, p) }
fn o_copy(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mut set = String::from("fn point(i: u32) { let n = max(a_count(), 1u); let s = i % n; let k = i / n;"); let copies = "pt.pos = (m_[k] * vec4f(a_pos(s), 1.0)).xyz; pt.normal = unit((m_[k] * vec4f(a_normal(s), 0.0)).xyz, vec3f(0.0, 0.0, 1.0)); pt.size = a_size(s) * pow(max(p.scale, 0.0), f32(k)); pt.color = a_color(s);";
    let extra: Vec<(String, u32)> = a.attrs.iter().filter(|x| !matches!(x.name.as_str(), "pos" | "normal" | "size" | "color" | "id" | "copy")).map(|x| (x.name.clone(), x.w)).collect();
    for (n, _) in &extra { set += &format!(" pt.{n} = a_{n}(s);"); }
    let mut new = extra; new.push(("copy".into(), 1)); set += " pt.copy = f32(k);";
    if let Some(b) = cx.pts(1).cloned() {
        let cap = product(&[a.cap, b.cap])?; let n = cx.e.gpu.count_expr("a * b", &a, &b)?; let turn = b.get("rot").is_some_and(|r| r.w == 3);
        set += &format!(" let q = a_pos(s) * b_size(k); pt.pos = b_pos(k) + {}; pt.normal = {}; pt.size = a_size(s) * b_size(k); pt.color = a_color(s) * b_color(k); }}\n", if turn { "turn_(q, b_rot(k))" } else { "q" }, if turn { "turn_(a_normal(s), b_rot(k))" } else { "a_normal(s)" });
        if turn { set += "fn turn_(q: vec3f, r: vec3f) -> vec3f { let e = radians(r); let c = cos(e); let s = sin(e); let a = vec3f(q.x, q.y * c.x - q.z * s.x, q.y * s.x + q.z * c.x); let b = vec3f(a.x * c.y + a.z * s.y, a.y, a.z * c.y - a.x * s.y); return vec3f(b.x * c.z - b.y * s.z, b.x * s.z + b.y * c.z, b.z); }\n"; }
        let mut j = job(cx, Some(&a), set); j.b = Some(&b); j.new = new; j.size = Some((cap, n, a.exact.zip(b.exact).map(|(a, b)| a * b))); let p = cx.e.gpu.job(j)?; return done(cx, p);
    }
    let k = cx.i("count").max(0) as u32; let cap = product(&[a.cap, k])?; if k > 100_000 { return Err("that is more than 100000 copies: connect points to the second input instead".into()); } let one = xform(cx); let mut m = Mat4::IDENTITY; let v: Vec<Mat4> = (0..k).map(|_| { let r = m; m *= one; r }).collect(); let b = mats(cx, &v)?; let n = cx.e.gpu.count_expr(&format!("a * {k}u"), &a, &a)?;
    let mut j = job(cx, Some(&a), format!("{set} {copies} }}")); j.new = new; j.bufs = vec![("m_", "read", "array<mat4x4f>", &b)]; j.size = Some((cap, n, a.exact.map(|a| a * k))); let p = cx.e.gpu.job(j)?; done(cx, p)
}
fn o_sort(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mut at = cx.v3("t"); if !cx.s("target").is_empty() { let t = cx.target("target").ok_or_else(|| format!("no operator called '{}'", cx.s("target")))?; at = super::comp::world_matrix(cx.e, t).w_axis.truncate(); }
    let key = match cx.m("by") { "value" => { let s = spec(&a, &cx.s("attr"))?; format!("{}fn k_(i: u32) -> f32 {{ return {}; }}\n", s.get("v_", "pt."), if s.comps.len() == 1 { "v_().x" } else { "length(v_())" }) } "distance" => format!("fn k_(i: u32) -> f32 {{ return distance(pt.pos, vec3f({:?}, {:?}, {:?})); }}\n", at.x, at.y, at.z), "random" => "fn k_(i: u32) -> f32 { return rnd(i, u32(p.seed)); }\n".into(), _ => "fn k_(i: u32) -> f32 { return -f32(i); }\n".to_string() };
    let g = &mut cx.e.gpu; let k = g.store(a.cap as u64 * 4)?; g.fill(&k, a.cap, u32::MAX)?;
    let mut j = job(cx, Some(&a), format!("{key}fn point(i: u32) {{ var b = bitcast<u32>(k_(i) + 0.0); b ^= select(0x80000000u, 0xffffffffu, b > 0x7fffffffu); if (p.descending > 0.5) {{ b = ~b; }} key_[i] = min(b, 0xfffffffeu); }}")); j.bufs = vec![("key_", "read_write", "array<u32>", &k)]; cx.e.gpu.job(j)?;
    let ix = cx.e.gpu.sort(&k, a.cap, 32)?; let p = cx.e.gpu.gather(&a, &ix, a.cap, a.count.clone(), a.exact)?; done(cx, p)
}
fn o_analyze(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let s = spec(&a, &cx.s("attr"))?; let now = cx.m("wait") == "exact" || cx.e.offline; let (id, ver) = (cx.id as u64 | 1 << 40, cx.e.abs_frame); let v = cx.e.gpu.stats(id ^ crate::gpu::hash(&s.name) << 41, ver, &a, &s.name, now)?; let n = v[12]; let mut o = vec![("count".to_string(), n)];
    for c in &s.comps { let t = if s.w == 1 { String::new() } else { format!("_{}", ["x", "y", "z", "w"][*c]) }; for (k, x) in [("min", v[*c]), ("max", v[4 + c]), ("average", if n > 0.0 { v[8 + c] / n } else { 0.0 }), ("sum", v[8 + c])] { o.push((format!("{k}{t}"), x)); } }
    Ok(Out::Signal(Arc::new(Signal::single(60.0, o))))
}

// ---------- over time ----------
#[derive(Default)] struct Past { v: VecDeque<Arc<Points>>, reset: f32 }
fn o_feedback(cx: &mut Cx) -> Res {
    let mut st: Box<Past> = cx.take(); if cx.f("reset") != st.reset || cx.e.abs_frame <= 1 { st.v.clear(); } st.reset = cx.f("reset"); let o = st.v.front().cloned(); cx.put(st); let id = cx.id;
    let t = cx.target("target").ok_or("choose the operator to feed back")?; cx.e.feedback.push((id, t)); o.or_else(|| cx.pts(0).cloned()).map(Out::Points).ok_or_else(|| "connect starting points".into())
}
/// Keep the target's result for the next frame. Points never change once made, so holding on to them is enough.
pub fn store_feedback(e: &mut Engine, id: NodeId, p: Arc<Points>) { let r = e.rt.entry(id).or_default(); let mut st = r.state.take().and_then(|b| b.downcast::<Past>().ok()).unwrap_or_default(); st.v.clear(); st.v.push_back(p); r.state = Some(st); }
fn o_cache(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mut st: Box<Past> = cx.take(); if cx.f("reset") != st.reset { st.v.clear(); st.reset = cx.f("reset"); } let n = cx.i("frames").clamp(1, 600) as usize; if cx.b("record") || st.v.is_empty() { st.v.push_back(a); } while st.v.len() > n { st.v.pop_front(); }
    let k = (st.v.len() as i32 - 1 - cx.i("index").max(0)).max(0) as usize; let o = st.v[k].clone(); cx.put(st); done(cx, (*o).clone())
}
fn o_trail(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let n = cx.i("frames").clamp(1, 500) as u32; let cap = product(&[a.cap, n])?; let mut st: Box<Past> = cx.take();
    let fits = st.v.back().is_none_or(|b| b.cap == a.cap && b.attrs.iter().map(|x| (&x.name, x.w)).eq(a.attrs.iter().map(|x| (&x.name, x.w)))); if cx.f("reset") != st.reset || !fits { st.v.clear(); st.reset = cx.f("reset"); }
    st.v.push_front(a.clone()); st.v.truncate(n as usize); let steady = st.v.iter().all(|p| p.exact == Some(p.cap)); let v = st.v.clone(); cx.put(st);
    if !steady { // The points come and go, so each past frame is appended whole.
        let r: Vec<Points> = v.iter().enumerate().map(|(k, p)| { let mut j = job(cx, Some(p), TRAIL.replace("SAVE", "")); j.head.b = k as u32; j.head.c = n; j.new = vec![("trail".into(), 1)]; cx.e.gpu.job(j) }).collect::<R<_>>()?; let r: Vec<&Points> = r.iter().collect(); let p = cx.e.gpu.merge(&r, true)?; return done(cx, p); }
    // Every point's past lies side by side, newest first, ready to be joined into lines.
    let mut names: Vec<(String, u32)> = a.attrs.iter().map(|x| (x.name.clone(), x.w)).collect(); for (n, w) in [("pos", 3), ("color", 4), ("size", 1), ("id", 1), ("trail", 1)] { if !names.iter().any(|x| x.0 == n) { names.push((n.into(), w)); } }
    let mut o = Points { cap, exact: Some(cap), count: cx.e.gpu.send(cast_slice(&[cap, 0, 0, 0]))?, attrs: vec![] }; for (n, w) in &names { let b = cx.e.gpu.store(cap as u64 * *w as u64 * 4)?; o.attrs.push(Attr { name: n.clone(), w: *w, buf: b }); }
    for x in &o.attrs { for k in 0..n { let p = &v[(k as usize).min(v.len() - 1)]; let save = if x.w == 1 { format!("o_[i * u.c + u.b] = pt.{};", x.name) } else { format!("for (var q = 0u; q < {0}u; q++) {{ o_[(i * u.c + u.b) * {0}u + q] = pt.{1}[q]; }}", x.w, x.name) };
        // Only the attribute being stored is worth computing.
        let code = match x.name.as_str() { "color" | "size" | "trail" => TRAIL.replace("SAVE", &save), n => format!("fn point(i: u32) {{ {} }}", save.replace(&format!("pt.{n}"), &format!("a_{n}(i)"))) };
        let mut j = job(cx, Some(p), code); j.head.b = k; j.head.c = n; j.new = vec![("trail".into(), 1)]; j.bufs = vec![("o_", "read_write", "array<f32>", &x.buf)]; cx.e.gpu.job(j)?; } }
    done(cx, o)
}
const TRAIL: &str = "fn point(i: u32) { let t = f32(u.b) / max(f32(u.c) - 1.0, 1.0); pt.trail = t; pt.color.a *= 1.0 - p.fade * t; pt.size *= 1.0 - p.shrink * t; SAVE }";
#[derive(Default)] struct Sim { p: Option<Points>, due: f64, born: u64, reset: Option<(f32, f32, u32)> }
fn fresh_sim(cx: &Cx, st: &mut Sim, cap: u32, seed: f32) { let k = (cx.f("reset"), seed, cap); if st.reset != Some(k) { *st = Sim { reset: Some(k), ..Default::default() }; } }
/// Seconds to advance, honouring the operator's time scale.
fn step(cx: &Cx) -> f32 { cx.e.dt.clamp(0.0, 0.1) * cx.f("rate").max(0.0) }
fn o_particles(cx: &mut Cx) -> Res {
    let from = cx.pts(0).cloned(); let cap = total(cx, "most")?.max(1); let mut st: Box<Sim> = cx.take(); fresh_sim(cx, &mut st, cap, cx.f("seed")); let dt = step(cx);
    st.due += cx.f("birth").max(0.0) as f64 * dt as f64; if st.born == 0 { st.due += cx.f("burst").max(0.0) as f64; } let k = (st.due.floor() as u64).min(cap as u64) as u32; st.due = if st.due > cap as f64 { 0.0 } else { st.due.fract() };
    let first = (st.born % cap as u64) as u32; let serial = (st.born % (1 << 24)) as u32; st.born += k as u64;
    let count = match &st.p { Some(p) => p.count.clone(), None => cx.e.gpu.send(cast_slice(&[cap, 0, 0, 0]))? };
    let mut j = job(cx, st.p.as_ref(), PARTICLES.replace("EMIT", if from.is_none() { "" } else if from.as_ref().unwrap().cap == 0 { "pt.life = 0.0; return;" } else { "let n = b_count(); if (n == 0u) { pt.life = 0.0; pt.age = 1.0; return; } let k = min(u32(rnd(s, sd + 7u) * f32(n)), n - 1u); q += b_pos(k); v += b_vel(k) * p.inherit; nm = b_normal(k); pt.color = b_color(k); pt.size = b_size(k);" }));
    j.size = Some((cap, count, Some(cap))); j.b = from.as_deref(); j.head.dt = dt; j.head.pass = k; j.head.b = first; j.head.c = serial; j.new = vec![("life".into(), 1)];
    let r = cx.e.gpu.job(j); let p = match r { Ok(p) => p, Err(e) => { cx.put(st); return Err(e); } }; st.p = Some(p.clone()); cx.put(st);
    let g = &mut cx.e.gpu; let f = g.store((cap as u64 + 1) * 4)?; g.fill(&f, cap + 1, 0)?; let mut j = job(cx, Some(&p), "fn point(i: u32) { if (pt.age < pt.life && fin3(pt.pos)) { f_[i] = 1u; } }"); j.bufs = vec![("f_", "read_write", "array<u32>", &f)]; cx.e.gpu.job(j)?;
    let p = cx.e.gpu.compact(&p, &f)?; let j = job(cx, Some(&p), "fn point(i: u32) { let k = clamp(pt.age / max(pt.life, 1e-6), 0.0, 1.0); pt.color *= mix(a_(), b_(), k); pt.size *= max(1.0 - p.shrink * k, 0.0); pt.normal = unit(pt.vel, pt.normal); }"); let p = cx.e.gpu.job(j)?; done(cx, p)
}
const PARTICLES: &str = "
fn birth_(i: u32, slot: u32) {
  let s = u.c + slot; let sd = u32(p.seed) * 31u; pt.color = vec4f(1.0); pt.size = 1.0; var nm = vec3f(0.0, 1.0, 0.0);
  var q = t_(); if (p.shape < 0.5) { q += (rnd3(s, sd) - 0.5) * size_(); } else if (p.shape < 1.5) { q += ball3(s, sd) * size_() * 0.5; } else { let a = rnd(s, sd) * TAU; q += vec3f(cos(a), 0.0, sin(a)) * size_() * 0.5; }
  var v = v_(); EMIT
  pt.normal = nm; pt.vel = v + nm * p.along + ball3(s, sd + 3u) * p.spread; pt.pos = q; pt.id = f32(s % 16777216u); pt.life = max(p.life, 0.001) * (1.0 - p.lifevar * rnd(s, sd + 5u));
  // Spread births over the frame so fast streams do not clump.
  pt.age = u.dt * f32(slot) / f32(max(u.pass_, 1u)); pt.pos += pt.vel * pt.age;
}
fn point(i: u32) {
  let slot = (i + u.cap - u.b) % u.cap; if (slot < u.pass_) { birth_(i, slot); return; }
  if (pt.age >= pt.life) { return; }
  let dt = u.dt; pt.age += dt; var acc = g_();
  if (p.turb != 0.0) { acc += curl(pt.pos / max(p.tperiod, 0.001), u.time * p.tspeed) * p.turb; }
  if (p.pull != 0.0 || p.swirl != 0.0) { let d = c_() - pt.pos; let l = max(length(d), 0.05); acc += d / l * p.pull + unit(cross(vec3f(0.0, 1.0, 0.0), d), vec3f(0.0)) * p.swirl; }
  pt.vel = w_() + (pt.vel + acc * dt - w_()) * exp(-max(p.drag, 0.0) * dt); pt.pos += pt.vel * dt;
  if (p.floor > 0.5 && pt.pos.y < p.floory) { pt.pos.y = p.floory; hit_(vec3f(0.0, 1.0, 0.0)); }
  if (p.ball > 0.5) { let d = pt.pos - o_(); let l = length(d); if (l < p.radius) { let n = unit(d, vec3f(0.0, 1.0, 0.0)); pt.pos = o_() + n * p.radius; hit_(n); } }
}
fn hit_(n: vec3f) { let k = dot(pt.vel, n); if (k < 0.0) { let along = pt.vel - n * k; pt.vel = along * (1.0 - clamp(p.friction, 0.0, 1.0)) - n * k * clamp(p.bounce, 0.0, 1.0); } if (p.die > 0.5) { pt.life = 0.0; } }
";
fn o_force(cx: &mut Cx) -> Res { let a = input(cx, 0)?; let s = spec(&a, cx.m("to"))?; let j = job(cx, Some(&a), format!("{}{}", s.both(), "fn point(i: u32) {
  let d = t_() - pt.pos; let l = length(d); let ax = unit(d_(), vec3f(0.0, 1.0, 0.0)); var f = vec3f(0.0);
  if (p.kind < 0.5) { f = unit(d, vec3f(0.0)); } else if (p.kind < 1.5) { f = unit(cross(ax, -d), vec3f(0.0)); } else if (p.kind < 2.5) { f = ax; } else { f = curl(pt.pos / max(p.radius, 0.001), u.time * 0.3); }
  var k = p.strength; if (p.falloff > 0.5 && p.kind < 2.5) { let x = l / max(p.radius, 1e-6); if (p.falloff < 1.5) { k *= max(1.0 - x, 0.0); } else { k /= 1.0 + x * x; } }
  if (fin3(f)) { set_(get_() + vec4f(f * k * u.dt, 0.0)); }
}")); let p = cx.e.gpu.job(j)?; done(cx, p) }
fn o_move(cx: &mut Cx) -> Res { let a = input(cx, 0)?; let mut j = job(cx, Some(&a), "fn point(i: u32) {
  pt.vel = (pt.vel + g_() * u.dt) * exp(-max(p.drag, 0.0) * u.dt); let l = length(pt.vel); if (p.top > 0.0 && l > p.top) { pt.vel *= p.top / l; } pt.pos += pt.vel * u.dt; pt.age += u.dt;
  if (p.edges > 0.5) { let h = max(abs(size_()) * 0.5, vec3f(1e-6)); let q = pt.pos - c_(); if (p.edges < 1.5) { let over = abs(q) > h; pt.pos = c_() + clamp(q, -h, h); pt.vel = select(pt.vel, -sign(q) * abs(pt.vel) * p.bounce, over); } else { pt.pos = c_() + (fract(q / (h * 2.0) + 0.5) - 0.5) * h * 2.0; } }
}"); j.head.dt = step(cx); let p = cx.e.gpu.job(j)?; done(cx, p) }

// ---------- neighbours ----------
/// Per-point program that can look around: `near_(i, position, most)` calls `each_` for every neighbour.
fn near(cx: &mut Cx, a: &Points, code: String, new: Vec<(String, u32)>) -> R<Points> {
    let r = cx.f("radius").max(1e-5); let g = &mut cx.e.gpu; let c = g.cells(a, r)?; let most = cx.i("most").clamp(1, 256) as u64;
    // Bound the work of one frame so a bad radius slows down rather than hangs the machine.
    let most = most.min((3_000_000_000 / (a.cap.max(1) as u64 * 27)).max(1)) as u32;
    let mut j = job(cx, Some(a), format!("{NEAR}{}", code.replace("MOST", &format!("{most}u")))); j.head.b = r.to_bits(); j.head.c = c.mask; j.head.dt = if cx.node().param("rate").is_some() { step(cx) } else { j.head.dt }; j.new = new; j.bufs = vec![("cells_", "read", "array<vec4u>", &c.list), ("starts_", "read", "array<u32>", &c.start)]; cx.e.gpu.job(j)
}
fn o_neighbors(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let avg = cx.s("smooth"); let (sum, fin) = if avg.trim().is_empty() { (String::new(), String::new()) } else { let s = spec(&a, &avg)?; (format!("{}{}var<private> sum_: vec4f;\n", s.both(), s.get_at("other_", "a")), "set_(mix(get_(), (sum_ + get_()) / (n_ + 1.0), p.amount));".into()) }; let add = if sum.is_empty() { "" } else { "sum_ += other_(j) * w;" };
    let p = near(cx, &a, format!("{sum}var<private> n_: f32; var<private> best_: f32; var<private> dense_: f32;
fn each_(j: u32, r: vec3f, l: f32, w: f32) {{ n_ += w; best_ = min(best_, l); let k = 1.0 - l / p.radius; dense_ += k * k * w; {add} }}
fn point(i: u32) {{ best_ = p.radius; near_(i, pt.pos, MOST); pt.near = n_; pt.nearest = best_; pt.density = dense_; {fin} }}"), vec![("near".into(), 1), ("nearest".into(), 1), ("density".into(), 1)])?; done(cx, p)
}
fn o_relax(cx: &mut Cx) -> Res {
    let mut p = (*input(cx, 0)?).clone(); for _ in 0..cx.i("steps").clamp(0, 50) { p = near(cx, &p, "var<private> push_: vec3f; var<private> n_: f32; var<private> me_: u32;
fn each_(j: u32, r: vec3f, l: f32, w: f32) { push_ += select(dir3(min(me_, j), 3u) * select(-1.0, 1.0, me_ < j), r / max(l, 1e-12), l > 1e-9) * (p.radius - l) * w; n_ += w; }
fn point(i: u32) { me_ = i; near_(i, pt.pos, MOST); if (n_ > 0.0) { pt.pos += push_ / n_ * p.strength; } }".into(), vec![])?; } done(cx, p)
}
fn o_flock(cx: &mut Cx) -> Res {
    let a = input(cx, 0)?; let mut st: Box<Sim> = cx.take(); fresh_sim(cx, &mut st, a.cap, 0.0); let p = match st.p.take() { Some(p) if p.exact == a.exact => p, _ => { let j = job(cx, Some(&a), "fn point(i: u32) { pt.vel += dir3(i, 5u) * p.slow; }"); match cx.e.gpu.job(j) { Ok(p) => p, Err(e) => { cx.put(st); return Err(e); } } } };
    let r = near(cx, &p, "var<private> n_: f32; var<private> away_: vec3f; var<private> way_: vec3f; var<private> mid_: vec3f;
fn each_(j: u32, r: vec3f, l: f32, w: f32) { n_ += w; let near = p.radius * p.close; if (l < near) { away_ += r / max(l, 1e-5) * (1.0 - l / max(near, 1e-6)) * w; } way_ += a_vel(j) * w; mid_ -= r * w; }
fn point(i: u32) {
  near_(i, pt.pos, MOST); let dt = u.dt; var acc = vec3f(0.0);
  if (n_ > 0.0) { acc = away_ * p.separate + (way_ / n_ - pt.vel) * p.align + mid_ / n_ / p.radius * p.cohere; }
  if (p.wander != 0.0) { acc += curl(pt.pos / max(p.radius * 3.0, 1e-3), u.time * 0.4) * p.wander; }
  let q = pt.pos - c_(); let h = max(abs(size_()) * 0.5, vec3f(1e-3)); acc -= sign(q) * max(abs(q) - h, vec3f(0.0)) * p.home;
  pt.vel += acc * dt; let l = length(pt.vel); let hi = max(p.fast, p.slow); pt.vel = unit(pt.vel, dir3(i, u32(u.frame))) * clamp(l, min(p.slow, hi), hi); pt.pos += pt.vel * dt; pt.normal = unit(pt.vel, pt.normal); pt.age += dt;
}".into(), vec![]); match r { Ok(p) => { st.p = Some(p.clone()); cx.put(st); done(cx, p) } Err(e) => { cx.put(st); Err(e) } }
}

// ---------- write your own ----------
pub const TEMPLATE: &str = "// Runs once for every point, on the GPU. It recompiles as you type.
// pt.pos  pt.vel  pt.color  pt.size  pt.normal  pt.uv  pt.id  pt.age   this point
// pt.heat          an attribute of your own: list it under New attributes, as heat:1
// a_pos(k) b_pos(k)   any point of input 1 or 2       a_count() b_count()
// p.name           this node's parameters (add your own with '+ Parameter')
// u.time u.dt u.frame   clock       u.pass_   which pass this is
// img(uv)          the Image parameter's picture
// helpers: rnd(i, k) rnd3(i, k) dir3(i, k) perlin(vec3f) curl(vec3f, t) hsv2rgb(vec3f)

fn point(i: u32) {
  let wave = sin(length(pt.pos.xz) * 6.0 - u.time * 3.0);
  pt.pos.y += wave * 0.1;
  pt.color = vec4f(hsv2rgb(vec3f(0.55 + wave * 0.1, 0.7, 1.0)), 1.0);
}
";
fn o_shader(cx: &mut Cx) -> Res {
    let src = cx.s("source"); let code = if src.is_empty() { cx.node().text.clone() } else { cx.refer_data("source").ok_or_else(|| format!("'{src}' is not a Data operator"))?.to_text() };
    if !code.contains("fn point") { return Err("define: fn point(i: u32) { ... }".into()); }
    let mut new = vec![]; for w in cx.s("attrs").split([' ', ',']).filter(|s| !s.is_empty()) { let (n, k) = w.split_once(':').unwrap_or((w, "1")); check_name(n)?; let k: u32 = k.parse().ok().filter(|k| (1..=4).contains(k)).ok_or_else(|| format!("write new attributes as name:size with a size from 1 to 4, not '{w}'"))?; new.push((n.to_string(), k)); }
    let tex = if cx.s("image").is_empty() { cx.e.gpu.black.clone() } else { cx.refer_img("image").ok_or_else(|| format!("'{}' is not an image", cx.s("image")))? }; let b = cx.pts(1).cloned();
    let mut p = match cx.pts(0) { Some(a) => (**a).clone(), None => { let n = total(cx, "count")?; Points { cap: n, exact: Some(n), count: cx.e.gpu.send(cast_slice(&[n, 0, 0, 0]))?, attrs: vec![] } } };
    for k in 0..cx.i("passes").clamp(1, 64) as u32 { let mut j = job(cx, Some(&p), code.clone()); j.b = b.as_deref(); j.new = new.clone(); j.head.pass = k; j.tex = vec![("img", tex.clone())]; p = cx.e.gpu.job(j)?; }
    done(cx, p)
}

fn named(mut d: OpDef, l: &str) -> OpDef { d.label = l.into(); d }
impl OpDef {
    fn on(self, a: &str) -> Self { self.str("attr", "Attribute", a) }
    fn mode(self) -> Self { self.menu("mode", "Combine", "set add multiply") }
    fn near(self, r: f32) -> Self { self.f("radius", "Radius", r, 0.001, 2.0).int("most", "Checks per cell", 32, 1, 256) }
}
pub fn register(v: &mut Vec<OpDef>) { ideas::register(v);
    let (g, k, m, t, s, n) = ("Generate", "Convert", "Attributes", "Filter", "Simulate", "Neighbors"); let d = |ty, group, help, cook| def(F, ty, group, help, cook); let one = |ty, group, help, cook| def(F, ty, group, help, cook).ins(1, 1);
    let gen_ = |ty, help, cook, n: i32| def(F, ty, "Generate", help, cook).int("count", "Points", n, 0, 1_000_000);
    v.extend([
        d("grid_points", g, "A flat or solid grid of points.", g_grid).menu("plane", "Plane", "xy xz yz").int("cols", "Columns", 100, 1, 1000).int("rows", "Rows", 100, 1, 1000).int("layers", "Layers", 1, 1, 200).vec("size", "Size", "xyz", &[2.0], 0.0, 10.0).f("jitter", "Jitter", 0.0, 0.0, 1.0).int("seed", "Seed", 1, 0, 100),
        gen_("sphere_points", "Points on or in a sphere.", g_sphere, 10000).menu("kind", "Fill", "even surface volume").vec("rad", "Radius", "xyz", &[1.0], 0.0, 5.0).int("seed", "Seed", 1, 0, 100),
        gen_("box_points", "Random points in a box or on its faces.", g_box, 10000).menu("kind", "Fill", "volume surface").vec("size", "Size", "xyz", &[2.0], 0.0, 10.0).int("seed", "Seed", 1, 0, 100),
        gen_("circle_points", "Points on a ring, an arc or a disc.", g_circle, 1000).menu("kind", "Fill", "ring disc scattered").f("radius", "Radius", 1.0, 0.0, 5.0).f("inner", "Hole", 0.0, 0.0, 1.0).f("arc", "Arc", 360.0, 0.0, 360.0).int("seed", "Seed", 1, 0, 100),
        gen_("line_points", "Points along a straight line.", g_line, 1000).vec("a", "From", "xyz", &[-1.0, 0.0, 0.0], -5.0, 5.0).vec("b", "To", "xyz", &[1.0, 0.0, 0.0], -5.0, 5.0).f("jitter", "Jitter", 0.0, 0.0, 1.0).int("seed", "Seed", 1, 0, 100),
        gen_("spiral_points", "Points along a spiral or a helix.", g_spiral, 2000).f("turns", "Turns", 5.0, 0.0, 50.0).f("start", "Start radius", 0.2, 0.0, 5.0).f("end", "End radius", 1.0, 0.0, 5.0).f("height", "Height", 1.0, -5.0, 5.0),
        gen_("torus_points", "Points on or in a ring-shaped tube.", g_torus, 10000).menu("kind", "Fill", "even surface volume").f("radius", "Radius", 1.0, 0.0, 5.0).f("tube", "Tube radius", 0.35, 0.0, 2.0).int("seed", "Seed", 1, 0, 100),
        named(one("mesh_to_points", k, "Turns a mesh into points: its corners, or points spread over its faces.", from_mesh).takes(Family::Mesh), "Mesh to points").menu("spots", "Points at", "corners surface").int("count", "Points on faces", 20000, 0, 1_000_000).int("seed", "Seed", 1, 0, 100),
        named(one("signal_to_points", k, "Each sample becomes a point. Channels tx ty tz, vx.., nx.., r g b a, size; other names become attributes.", from_signal).takes(Family::Signal), "Signal to points"),
        named(one("data_to_points", k, "Each table row becomes a point. The first row names the columns: x y z, r g b a, size...", from_data).takes(Family::Data), "Data to points"),
        named(one("image_to_points", k, "Each pixel becomes a point, pushed forward by its brightness.", from_image).takes(Family::Image), "Image to points").int("cols", "Columns", 256, 1, 2048).int("rows", "Rows (0 = keep shape)", 0, 0, 2048).f("width", "Width", 3.0, 0.0, 10.0).f("depth", "Depth", 0.5, -3.0, 3.0).tog("color", "Take color", true).tog("takes", "Colors are positions", false),
        named(def(Family::Mesh, "points_to_mesh", k, "Brings points back as a mesh, loose or joined into lines. Waits for the graphics card.", to_mesh).ins(1, 1).takes(F), "Points to mesh").menu("join", "Join", "points line lines").int("length", "Points per line", 16, 2, 200).int("most", "At most", 100000, 0, 1_000_000),
        named(def(Family::Signal, "points_to_signal", k, "Reads attributes back as channels. Waits for the graphics card.", to_signal).ins(1, 1).takes(F), "Points to signal").str("attrs", "Attributes", "pos").int("most", "At most", 10000, 0, 1_000_000),
        named(def(Family::Data, "points_to_data", k, "Lists attributes in a table. Waits for the graphics card.", to_data).ins(1, 1).takes(F), "Points to data").str("attrs", "Attributes", "pos").int("most", "At most", 100, 0, 10000),
        named(def(Family::Image, "points_to_image", k, "Stores an attribute as pixels, one point each.", to_image).ins(1, 1).takes(F), "Points to image").on("pos").int("cols", "Width (0 = square)", 0, 0, 4096),
        named(def(Family::Signal, "analyze_points", k, "Counts points and measures an attribute: lowest, highest, average and sum.", o_analyze).ins(1, 1).takes(F).always(), "Analyze points").on("pos").menu("wait", "Result", "late exact"),
        one("noise_points", t, "Moves points, or changes any attribute, with smooth, swirling or random noise.", o_noise).always().on("pos").menu("kind", "Type", "smooth swirl random").menu("mode", "Combine", "add multiply set").f("amp", "Amount", 0.2, 0.0, 2.0).f("period", "Period", 0.8, 0.01, 5.0).f("speed", "Speed", 0.3, 0.0, 5.0).int("octaves", "Octaves", 2, 1, 8).f("rough", "Roughness", 0.5, 0.0, 1.0).vec("off", "Offset", "xyz", &[0.0], -10.0, 10.0).int("seed", "Seed", 1, 0, 100),
        one("transform_points", t, "Moves, turns and scales points around a pivot.", o_transform).xf().vec("p", "Pivot", "xyz", &[0.0], -5.0, 5.0).tog("turnvel", "Transform velocity", true).tog("sizes", "Scale point size", false),
        one("twist_points", t, "Twists, bends or tapers along an axis.", o_twist).menu("kind", "Type", "twist bend taper").menu("axis", "Axis", "y x z").f("amount", "Amount per unit", 60.0, -360.0, 360.0).vec("c", "Center", "xyz", &[0.0], -5.0, 5.0),
        d("blend_points", t, "Morphs from the first points to the second.", o_blend).ins(2, 2).f("blend", "Blend", 0.5, 0.0, 1.0).f("stagger", "Stagger", 0.0, 0.0, 5.0).tog("ease", "Ease", true).int("seed", "Seed", 1, 0, 100),
        one("delete_points", t, "Removes points by value, chance, number or place.", o_delete).menu("by", "Where", "value random range every sphere box broken").on("pos.y").f("lo", "From", 0.0, -5.0, 5.0).f("hi", "To", 1000.0, -5.0, 5.0).f("fraction", "Chance", 0.5, 0.0, 1.0).int("start", "First", 0, 0, 100000).int("count", "How many", 100, 0, 100000).int("every", "Every", 2, 1, 100).vec("c", "Center", "xyz", &[0.0], -5.0, 5.0).vec("size", "Size", "xyz", &[1.0], 0.0, 10.0).int("seed", "Seed", 1, 0, 100).tog("keep", "Keep these instead", false),
        d("merge_points", t, "Puts several sets of points together.", o_merge).ins(1, 16).tog("ids", "Keep ids", false),
        d("copy_points", t, "Repeats the points, each copy moved further, or places one copy on every point of the second input.", o_copy).ins(1, 2).int("count", "Copies", 3, 0, 100).xf().vec("p", "Pivot", "xyz", &[0.0], -5.0, 5.0),
        one("sort_points", t, "Changes the order: by value, by distance, shuffled or reversed. Sort by distance to a camera to draw transparent points correctly.", o_sort).menu("by", "By", "value distance random reverse").on("pos.x").tog("descending", "Highest first", false).vec("t", "From", "xyz", &[0.0], -5.0, 5.0).op("target", "From object").int("seed", "Seed", 1, 0, 100),
        one("color_points", m, "Colors points: one color, a blend of two, or the rainbow, following any attribute.", o_color).menu("mode", "Mode", "blend rainbow constant").str("by", "Follow", "pos.y").f("lo", "From", -1.0, -5.0, 5.0).f("hi", "To", 1.0, -5.0, 5.0).color("a", "First color", [0.1, 0.3, 0.9, 1.0]).color("b", "Second color", [1.0, 0.6, 0.3, 1.0]).f("hue", "Start hue", 0.0, 0.0, 1.0).f("range", "Hue range", 0.8, -1.0, 1.0).f("saturation", "Saturation", 0.7, 0.0, 1.0).tog("multiply", "Multiply", false),
        one("lookup_points", m, "Reads an image at every point and puts the result in an attribute.", o_lookup).op("image", "Image").on("color").menu("at", "Read at", "uv xy xz value").str("by", "Value", "pos.y").f("lo", "From", -1.0, -5.0, 5.0).f("hi", "To", 1.0, -5.0, 5.0).f("area", "Image size", 2.0, 0.01, 10.0).tog("repeat", "Repeat", false).tog("unmultiply", "Undo alpha", true).mode().f("amount", "Amount", 1.0, -2.0, 2.0).f("offset", "Offset", 0.0, -1.0, 1.0),
        one("attribute_points", m, "Adds an attribute, or sets one everywhere.", o_attribute).str("name", "Name", "heat").int("width", "Numbers", 1, 1, 4).vec("value", "Value", "xyzw", &[0.0], -1.0, 1.0).f("vary", "Random variation", 0.0, 0.0, 2.0).int("seed", "Seed", 1, 0, 100).tog("keep", "Only if missing", false),
        one("attributes_points", m, "Copies, renames and removes attributes.", o_attributes).str("from", "Take", "").menu("how", "And", "copy rename").str("to", "To", "").str("remove", "Remove", "").str("keep", "Keep only", ""),
        one("math_points", m, "Combines an attribute with a value.", o_math).on("pos").menu("operation", "Operation", "add subtract multiply divide set minimum maximum power modulo").vec("value", "Value", "xyzw", &[0.0], -2.0, 2.0).f("blend", "Blend", 1.0, 0.0, 1.0),
        d("combine_points", m, "Combines two attributes, of the same points or of a second input.", o_combine).ins(1, 2).str("a", "First", "pos").menu("operation", "Operation", "add subtract multiply divide mix minimum maximum distance dot cross copy").str("b", "Second", "normal").f("mix", "Mix", 0.5, 0.0, 1.0).f("gain", "Gain", 1.0, -2.0, 2.0).str("to", "Into (empty = first)", ""),
        one("function_points", m, "Runs an attribute through a function: normalize, sine, square root...", o_function).on("pos").menu("function", "Function", "normalize length absolute negate sine cosine tangent arcsine arccosine arctangent root square exponent logarithm floor ceiling round fraction sign invert").f("pre", "Multiply before", 1.0, -10.0, 10.0).f("shift", "Add before", 0.0, -5.0, 5.0).f("post", "Multiply after", 1.0, -10.0, 10.0),
        one("limit_points", m, "Keeps an attribute inside a range by stopping, wrapping or folding, or limits its length.", o_limit).on("pos").menu("mode", "Mode", "clamp wrap mirror length").f("lo", "From", -0.5, -5.0, 5.0).f("hi", "To", 0.5, -5.0, 5.0),
        one("quantize_points", m, "Snaps an attribute to steps.", o_quantize).on("pos").f("step", "Step", 0.1, 0.0, 1.0).f("offset", "Offset", 0.0, -1.0, 1.0).menu("round", "Round", "nearest down up").f("blend", "Blend", 1.0, 0.0, 1.0),
        one("remap_points", m, "Stretches an attribute from one range to another.", o_remap).on("size").f("fromlo", "From low", 0.0, -5.0, 5.0).f("fromhi", "From high", 1.0, -5.0, 5.0).f("tolo", "To low", 0.0, -5.0, 5.0).f("tohi", "To high", 1.0, -5.0, 5.0).tog("clamp", "Stay in range", false).f("curve", "Curve", 1.0, 0.1, 5.0),
        one("pattern_points", m, "Writes a wave, a ramp or random values along the points.", o_pattern).on("size").menu("shape", "Shape", "ramp sine triangle square line random").str("over", "Along (empty = order)", "").f("cycles", "Cycles", 1.0, 0.0, 20.0).f("phase", "Phase", 0.0, 0.0, 1.0).f("spread", "Shift per number", 0.0, 0.0, 1.0).f("amp", "Amount", 1.0, -5.0, 5.0).f("offset", "Offset", 0.0, -5.0, 5.0).mode().int("seed", "Seed", 1, 0, 100),
        one("aim_points", m, "Turns copies of a mesh placed on the points toward their motion, their normal or a spot.", o_aim).menu("toward", "Toward", "attribute point").on("normal").vec("t", "Spot", "xyz", &[0.0], -5.0, 5.0).menu("axis", "Pointing axis", "z y x"),
        d("particles_points", s, "Up to millions of particles: birth, life, wind, turbulence and collisions. Emits from the input's points when connected.", o_particles).ins(0, 1).always().f("birth", "Births per second", 20000.0, 0.0, 200000.0).f("burst", "Burst at start", 0.0, 0.0, 100000.0).f("life", "Life (s)", 3.0, 0.0, 20.0).f("lifevar", "Life variation", 0.5, 0.0, 1.0).int("most", "Most particles", 100000, 1, 1_000_000).int("seed", "Seed", 1, 0, 100).f("rate", "Time scale", 1.0, 0.0, 4.0).pulse("reset", "Reset")
            .page("Emitter").menu("shape", "Shape", "box ball ring").vec("t", "Position", "xyz", &[0.0], -5.0, 5.0).vec("size", "Size", "xyz", &[0.2], 0.0, 5.0).vec("v", "Velocity", "xyz", &[0.0, 1.5, 0.0], -5.0, 5.0).f("spread", "Spread", 0.4, 0.0, 5.0).f("along", "Along normals", 0.0, -5.0, 5.0).f("inherit", "Take velocity", 1.0, -2.0, 2.0)
            .page("Forces").vec("g", "Gravity", "xyz", &[0.0], -10.0, 10.0).vec("w", "Wind", "xyz", &[0.0], -5.0, 5.0).f("drag", "Drag", 0.3, 0.0, 5.0).f("turb", "Turbulence", 1.0, 0.0, 10.0).f("tperiod", "Turbulence size", 0.7, 0.01, 5.0).f("tspeed", "Turbulence speed", 0.5, 0.0, 5.0).vec("c", "Attractor", "xyz", &[0.0], -5.0, 5.0).f("pull", "Pull", 0.0, -10.0, 10.0).f("swirl", "Swirl", 0.0, -10.0, 10.0)
            .page("Collide").tog("floor", "Floor", false).f("floory", "Floor height", -1.0, -5.0, 5.0).tog("ball", "Sphere", false).vec("o", "Sphere position", "xyz", &[0.0], -5.0, 5.0).f("radius", "Sphere radius", 0.5, 0.0, 5.0).f("bounce", "Bounce", 0.4, 0.0, 1.0).f("friction", "Friction", 0.1, 0.0, 1.0).tog("die", "Die on contact", false)
            .page("Look").color("a", "Color at birth", [1.0; 4]).color("b", "Color at death", [1.0, 1.0, 1.0, 0.0]).f("shrink", "Shrink with age", 0.5, 0.0, 1.0),
        one("force_points", s, "Pushes velocity toward a spot, around an axis, along a line or through turbulence. Use it in a Feedback loop with Move.", o_force).always().menu("kind", "Type", "attract orbit wind turbulence").vec("t", "Center", "xyz", &[0.0], -5.0, 5.0).vec("d", "Axis", "xyz", &[0.0, 1.0, 0.0], -1.0, 1.0).f("strength", "Strength", 1.0, -10.0, 10.0).f("radius", "Radius", 1.0, 0.01, 10.0).menu("falloff", "Weaker with distance", "none linear smooth").menu("to", "Change", "vel pos"),
        one("move_points", s, "Advances points by their velocity. Use it in a Feedback loop.", o_move).always().f("rate", "Time scale", 1.0, 0.0, 4.0).vec("g", "Gravity", "xyz", &[0.0], -10.0, 10.0).f("drag", "Drag", 0.0, 0.0, 5.0).f("top", "Top speed (0 = none)", 0.0, 0.0, 10.0).menu("edges", "At the edges", "free bounce wrap").vec("c", "Center", "xyz", &[0.0], -5.0, 5.0).vec("size", "Size", "xyz", &[4.0], 0.0, 20.0).f("bounce", "Bounce", 0.8, 0.0, 1.0),
        one("feedback_points", s, "Last frame's result of another operator, for simulations that build on themselves.", o_feedback).always().no_follow().op("target", "From").pulse("reset", "Reset"),
        one("trail_points", s, "Leaves copies of past positions behind each point. The 'trail' attribute runs from 0, now, to 1.", o_trail).always().int("frames", "Length", 16, 1, 120).f("fade", "Fade", 1.0, 0.0, 1.0).f("shrink", "Shrink", 0.5, 0.0, 1.0).pulse("reset", "Reset"),
        one("cache_points", s, "Remembers past frames and shows one of them. Turn Record off to freeze.", o_cache).always().int("frames", "Remember", 30, 1, 240).int("index", "Frames ago", 0, 0, 239).tog("record", "Record", true).pulse("reset", "Reset"),
        one("neighbors_points", n, "Looks around each point: 'near' counts neighbors, 'nearest' is the closest distance, 'density' how crowded it is.", o_neighbors).near(0.1).str("smooth", "Average attribute", "").f("amount", "Average amount", 1.0, 0.0, 1.0),
        one("relax_points", n, "Pushes points apart until they are evenly spread.", o_relax).near(0.1).f("strength", "Strength", 0.5, 0.0, 1.0).int("steps", "Steps", 4, 0, 50),
        one("flock_points", n, "Makes points move together like birds or fish.", o_flock).always().near(0.25).f("rate", "Time scale", 1.0, 0.0, 4.0).f("separate", "Keep apart", 3.0, 0.0, 20.0).f("close", "Apart distance", 0.4, 0.0, 1.0).f("align", "Same direction", 1.5, 0.0, 20.0).f("cohere", "Stay together", 1.0, 0.0, 20.0).f("wander", "Wander", 0.3, 0.0, 10.0).f("slow", "Lowest speed", 0.3, 0.0, 5.0).f("fast", "Top speed", 1.0, 0.0, 10.0).vec("c", "Home", "xyz", &[0.0], -5.0, 5.0).vec("size", "Home size", "xyz", &[3.0], 0.0, 20.0).f("home", "Return home", 2.0, 0.0, 20.0).pulse("reset", "Reset"),
        d("shader_points", "Code", "Write your own program for points in WGSL.", o_shader).ins(0, 2).always().text(TEMPLATE).int("count", "Points without input", 10000, 0, 1_000_000).str("attrs", "New attributes", "").op("image", "Image").op("source", "Code from").int("passes", "Passes", 1, 1, 64),
    ]);
    plumbing(v, F, ["null_points", "switch_points", "select_points", "in_points", "out_points"]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::ROOT;
    fn eng() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("GPU")); e.offline = true; e }
    fn run(e: &mut Engine, s: &str) { e.run(ROOT, &format!("root = op('/')\n{s}")).unwrap(); }
    fn id(e: &Engine, n: &str) -> NodeId { e.g.resolve(ROOT, n).unwrap_or_else(|| panic!("no {n}")) }
    fn cook(e: &mut Engine, n: &str) -> Arc<Points> { let i = id(e, n); let o = e.output(i, 0); assert_eq!(e.error(i), None, "{n}"); let Out::Points(p) = o else { panic!("{n} gave no points") }; p }
    fn val(e: &mut Engine, n: &str, a: &str) -> Vec<f32> { let p = cook(e, n); e.gpu.read_attr(&p, a, MAX).unwrap() }
    fn count(e: &mut Engine, n: &str) -> u32 { let p = cook(e, n); e.gpu.count_of(&p).unwrap() }
    fn tick(e: &mut Engine, n: &str, frames: usize) { let i = id(e, n); for _ in 0..frames { e.finish(); e.step(1.0 / 60.0); e.output(i, 0); assert_eq!(e.error(i), None); } }
    fn v3(v: &[f32]) -> Vec<Vec3> { v.chunks(3).map(Vec3::from_slice).collect() }
    fn close(a: &[f32], b: &[f32]) { assert_eq!(a.len(), b.len(), "{a:?} {b:?}"); for (x, y) in a.iter().zip(b) { assert!((x - y).abs() < 1e-3 * y.abs().max(1.0), "{a:?} is not {b:?}"); } }
    fn lcg(s: &mut u32) -> u32 { *s = s.wrapping_mul(1664525).wrapping_add(1013904223); *s >> 4 }

    #[test] fn every_points_op_cooks() {
        let mut e = eng(); run(&mut e, "root.create('sphere_points','src', count=500)\nroot.create('line_points','few', count=7)\nroot.create('box','m')\nroot.create('noise_image','i', resw=32, resh=32)\nroot.create('wave','w')\nroot.create('table','t', text='x\\ty\\theat\\n1\\t2\\t3\\n4\\t5\\t6')\nroot.create('sphere_points','none', count=0)");
        let all: Vec<_> = super::super::all().iter().filter(|d| d.family == F || d.in_family == Some(F)).collect(); assert!(all.len() > 45);
        let mut bad = vec![];
        // Normal input, no points at all, and nothing connected.
        for (round, src) in [(0, "src"), (1, "none"), (2, "")] { for d in &all {
            let n = e.g.create(ROOT, d.ty, None, [0.0; 2]).unwrap();
            for (k, v) in [("op", src), ("image", "i"), ("target", src)] { if e.g.nodes[&n].param(k).is_some() { e.g.get_mut(n).unwrap().set(k, Value::Str(v.into())); } }
            let from = match d.in_family.unwrap_or(F) { Family::Mesh => "m", Family::Image => "i", Family::Signal => "w", Family::Data => "t", _ => src };
            if round < 2 { let f = id(&e, from); for s in 0..d.max_in.min(2) { let f = if s == 1 && round == 0 { id(&e, "few") } else { f }; e.g.connect(f, 0, n, s).unwrap(); } }
            for _ in 0..2 { e.step(1.0 / 60.0); let o = e.output(n, 0); if let Some(x) = e.error(n) { if round == 0 || (round == 1 && d.max_in > 0) { bad.push(format!("{} round {round}: {x}", d.ty)); } } else if let Out::Points(p) = o { let k = e.gpu.count_of(&p).unwrap(); if k > p.cap { bad.push(format!("{}: {k} of {}", d.ty, p.cap)); } let v = e.gpu.read_attr(&p, "pos", MAX).unwrap(); if v.iter().any(|v| !v.is_finite()) { bad.push(format!("{}: not finite", d.ty)); } } e.finish(); }
        } }
        assert!(bad.is_empty(), "{}", bad.join("\n---\n"));
    }
    #[test] fn building_blocks() {
        let mut e = eng(); let g = &mut e.gpu; let mut s = 7;
        for n in [1u32, 2, 63, 64, 65, 129, 4097, 70_000] {
            let v: Vec<u32> = (0..n).map(|_| lcg(&mut s) % 5).collect(); let b = g.send(cast_slice(&v)).unwrap(); g.scan(&b, n).unwrap(); let r: Vec<u32> = bytemuck::pod_collect_to_vec(&g.fetch(&b, n as u64 * 4).unwrap());
            let mut t = 0; for (i, x) in v.iter().enumerate() { assert_eq!(r[i], t, "scan of {n} at {i}"); t += x; }
            let v: Vec<u32> = (0..n).map(|_| lcg(&mut s) % 1000 * 4_000_000).collect(); let b = g.send(cast_slice(&v)).unwrap(); let o = g.sort(&b, n, 32).unwrap(); let r: Vec<u32> = bytemuck::pod_collect_to_vec(&g.fetch(&o, n as u64 * 4).unwrap());
            let mut want: Vec<u32> = (0..n).collect(); want.sort_by_key(|i| v[*i as usize]); assert_eq!(r, want, "sort of {n}");
        }
        for n in [1u32, 63, 64, 65, 4096, 5000, 300_000] { let v: Vec<f32> = (0..n * 3).map(|i| if i == 1 { -7.0 } else { (i % 3) as f32 + (i / 3 == n - 1) as u8 as f32 }).collect(); let p = g.points_from(n as usize, vec![("pos", 3, v)]).unwrap(); let s = g.stats(n as u64, 1, &p, "pos", true).unwrap(); assert_eq!((s[1], s[4], s[6], s[8], s[12]), (-7.0, 1.0, 3.0, 1.0, n as f32), "{n}"); }
        for bad in ["", "1a", "loop", "a b", "é", "a__b"] { assert!(check_name(bad).is_err(), "{bad}"); }
    }
    #[test] fn generators() {
        let mut e = eng(); run(&mut e, "root.create('grid_points','g', cols=3, rows=2, layers=2, sizex=4, sizey=2, sizez=6)\nroot.create('sphere_points','s', count=5000)\nroot.create('sphere_points','v', count=5000, kind='volume')\nroot.create('box_points','b', count=3000, kind='surface', sizex=1)\nroot.create('circle_points','c', count=4)\nroot.create('line_points','l', count=3)\nroot.create('torus_points','t', count=2000)");
        close(&val(&mut e, "g", "pos")[..12], &[-2.0, -1.0, -3.0, 0.0, -1.0, -3.0, 2.0, -1.0, -3.0, -2.0, 1.0, -3.0]); assert_eq!(count(&mut e, "g"), 12);
        let s = v3(&val(&mut e, "s", "pos")); assert!(s.iter().all(|p| (p.length() - 1.0).abs() < 1e-3)); assert!((s.iter().sum::<Vec3>() / 5000.0).length() < 0.02);
        let v = v3(&val(&mut e, "v", "pos")); let inner = v.iter().filter(|p| p.length() < 0.5).count(); assert!(v.iter().all(|p| p.length() < 1.001) && (450..800).contains(&inner), "{inner}");
        for p in v3(&val(&mut e, "b", "pos")) { let q = p.abs() / Vec3::new(0.5, 1.0, 1.0); assert!((q.max_element() - 1.0).abs() < 1e-4, "{p}"); }
        close(&val(&mut e, "c", "pos"), &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0, 0.0]); close(&val(&mut e, "l", "pos"), &[-1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        for p in v3(&val(&mut e, "t", "pos")) { let r = (glam::Vec2::new(p.x, p.z).length() - 1.0).hypot(p.y); assert!((r - 0.35).abs() < 1e-3); }
        run(&mut e, "op('s').par.count = 99000000"); e.step(0.01); let i = id(&e, "s"); e.output(i, 0); assert!(e.error(i).unwrap().contains("limit"), "{:?}", e.error(i));
    }
    #[test] fn attributes_are_shared() {
        let mut e = eng(); run(&mut e, "a = root.create('grid_points','a', cols=4, rows=4)\nb = root.create('color_points','b', mode='constant', ar=0.5, ag=0.25, ab=0)\nb.connect(a)");
        let (a, b) = (cook(&mut e, "a"), cook(&mut e, "b")); assert!(Arc::ptr_eq(&a.get("pos").unwrap().buf, &b.get("pos").unwrap().buf)); assert!(a.get("color").is_none()); close(&val(&mut e, "b", "color")[..4], &[0.5, 0.25, 0.0, 1.0]);
    }
    #[test] fn conversions() {
        let mut e = eng(); run(&mut e, "root.create('table','t', text='x\\ty\\tz\\tr\\theat\\n1\\t2\\t3\\t0.5\\t7\\n4\\t5\\t6\\t1\\t8')\np = root.create('data_to_points','p')\np.connect(op('t'))\ns = root.create('points_to_signal','s', attrs='pos.y heat color')\ns.connect(p)\nq = root.create('signal_to_points','q')\nq.connect(s)\nd = root.create('points_to_data','d', attrs='pos heat')\nd.connect(p)\nm = root.create('points_to_mesh','m', join='line')\nm.connect(p)\nk = root.create('mesh_to_points','k')\nk.connect(m)\nbx = root.create('box','bx')\nf = root.create('mesh_to_points','f', spots='surface', count=3000)\nf.connect(bx)\ni = root.create('points_to_image','i', cols=2)\ni.connect(p)\nj = root.create('image_to_points','j', cols=2, rows=1, takes=1, color=0)\nj.connect(i)");
        close(&val(&mut e, "p", "pos"), &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]); close(&val(&mut e, "p", "color"), &[0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let i = id(&e, "s"); let Out::Signal(s) = e.output(i, 0) else { panic!("{:?}", e.error(i)) }; assert_eq!(s.ch.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["ty", "heat", "r", "g", "b", "a"]); assert_eq!(s.ch[1].v, [7.0, 8.0]);
        close(&val(&mut e, "q", "heat"), &[7.0, 8.0]); close(&val(&mut e, "q", "pos"), &[0.0, 2.0, 0.0, 0.0, 5.0, 0.0]);
        let i = id(&e, "d"); let Out::Data(t) = e.output(i, 0) else { panic!() }; assert_eq!(t.rows, [["tx", "ty", "tz", "heat"], ["1", "2", "3", "7"], ["4", "5", "6", "8"]]);
        let i = id(&e, "m"); let Out::Mesh(m) = e.output(i, 0) else { panic!() }; assert_eq!((m.pts.len(), m.prims.len(), m.pts[1].p), (2, 1, Vec3::new(4.0, 5.0, 6.0))); close(&val(&mut e, "k", "pos"), &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let f = v3(&val(&mut e, "f", "pos")); let top = f.iter().map(|p| p.abs().max_element()).fold(0.0, f32::max); assert!(f.iter().all(|p| (p.abs().max_element() - top).abs() < 1e-3)); let n = f.iter().filter(|p| (p.y - top).abs() < 1e-3).count(); assert!((400..600).contains(&n), "{n} of 3000 on one face");
        close(&val(&mut e, "j", "pos"), &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        run(&mut e, "z = root.create('analyze_points','z', attr='pos')\nz.connect(op('p'))"); let i = id(&e, "z"); let Out::Signal(s) = e.output(i, 0) else { panic!() }; assert_eq!((s.val("count"), s.val("min_x"), s.val("max_z"), s.val("average_y"), s.val("sum_x")), (Some(2.0), Some(1.0), Some(6.0), Some(3.5), Some(5.0)));
    }
    #[test] fn arithmetic() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=5, ax=0, bx=4)
root.create('math_points', 'm', attr='pos.y', operation='set', valuex=3).connect(op('a'))
root.create('remap_points', 'r', attr='pos.x', fromlo=0, fromhi=4, tolo=10, tohi=20).connect(op('a'))
root.create('limit_points', 'l', attr='pos.x', lo=1, hi=3).connect(op('a'))
root.create('limit_points', 'lw', attr='pos.x', lo=0, hi=2.5, mode='wrap').connect(op('a'))
root.create('quantize_points', 'q', attr='pos.x', step=2, round='down').connect(op('a'))
root.create('function_points', 'f', attr='pos', function='normalize').connect(op('a'))
root.create('pattern_points', 'w', attr='size').connect(op('a'))
root.create('attribute_points', 'h', name='heat', width=2, valuex=5, valuey=6).connect(op('a'))
root.create('combine_points', 'c', a='pos', b='pos', operation='dot', to='d2').connect(op('m'))
root.create('combine_points', 'c2', a='pos', b='size', operation='multiply').connect(op('w'))
root.create('attributes_points', 'n', to='cold', how='rename').connect(op('h'))
op('n').par['from'] = 'heat'
root.create('transform_points', 't', tx=1, rz=90, scale=2).connect(op('a'))
root.create('color_points', 'k', by='pos.x', lo=0, hi=4, ar=0, br=1).connect(op('a'))");
        let xs = |v: Vec<f32>| v.iter().step_by(3).copied().collect::<Vec<_>>();
        close(&val(&mut e, "m", "pos")[..6], &[0.0, 3.0, 0.0, 1.0, 3.0, 0.0]); close(&xs(val(&mut e, "r", "pos")), &[10.0, 12.5, 15.0, 17.5, 20.0]); close(&xs(val(&mut e, "l", "pos")), &[1.0, 1.0, 2.0, 3.0, 3.0]); close(&xs(val(&mut e, "lw", "pos")), &[0.0, 1.0, 2.0, 0.5, 1.5]); close(&xs(val(&mut e, "q", "pos")), &[0.0, 0.0, 2.0, 2.0, 4.0]); close(&xs(val(&mut e, "f", "pos")), &[0.0, 1.0, 1.0, 1.0, 1.0]);
        let w = val(&mut e, "w", "size"); close(&w[..4], &[0.0, 0.25, 0.5, 0.75]); close(&val(&mut e, "h", "heat")[..4], &[5.0, 6.0, 5.0, 6.0]); close(&val(&mut e, "c", "d2"), &[9.0, 10.0, 13.0, 18.0, 25.0]); close(&xs(val(&mut e, "c2", "pos"))[..4], &[0.0, 0.25, 1.0, 2.25]);
        let n = cook(&mut e, "n"); assert!(n.get("heat").is_none() && n.get("cold").is_some_and(|a| a.w == 2)); close(&val(&mut e, "t", "pos")[3..6], &[1.0, 2.0, 0.0]); close(&val(&mut e, "k", "color").iter().step_by(4).copied().collect::<Vec<_>>(), &[0.0, 0.25, 0.5, 0.75, 1.0]);
        run(&mut e, "op('m').par.attr = 'hot'"); e.step(0.01); let i = id(&e, "m"); e.output(i, 0); assert!(e.error(i).unwrap().contains("no attribute 'hot'")); run(&mut e, "op('m').par.attr = 'pos.w'"); e.step(0.01); e.output(i, 0); assert!(e.error(i).unwrap().contains("3 numbers"), "{:?}", e.error(i));
    }
    #[test] fn shapes_bend_and_blend() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=3, ax=1, ay=0, bx=1, by=2)\nt = root.create('twist_points','t', amount=90)\nt.connect(a)\nb = root.create('twist_points','b', kind='bend', amount=90)\nb.connect(a)\nc = root.create('line_points','c', count=3, ax=3, ay=0, bx=3, by=2)\nm = root.create('blend_points','m', blend=0.5)\nm.connect(a,0)\nm.connect(c,1)\nn = root.create('noise_points','n', amp=0)\nn.connect(a)\nv = root.create('noise_points','v', amp=0.5)\nv.connect(root.create('grid_points','g'))");
        let t = v3(&val(&mut e, "t", "pos")); for (a, b) in t.iter().zip([Vec3::X, Vec3::new(0.0, 1.0, -1.0), Vec3::new(-1.0, 2.0, 0.0)]) { assert!((a - b).length() < 1e-4, "{a} is not {b}"); }
        let b = v3(&val(&mut e, "b", "pos")); let r = 2.0 / std::f32::consts::PI; for p in b { assert!((glam::Vec2::new(p.x - r, p.y).length() - (r - 1.0).abs()).abs() < 1e-4, "{p}"); }
        close(&val(&mut e, "m", "pos"), &[2.0, 0.0, 0.0, 2.0, 1.0, 0.0, 2.0, 2.0, 0.0]); close(&val(&mut e, "n", "pos"), &val(&mut e, "a", "pos"));
        let (g, v) = (v3(&val(&mut e, "g", "pos")), v3(&val(&mut e, "v", "pos"))); let d: Vec<f32> = g.iter().zip(&v).map(|(a, b)| (*a - *b).length()).collect(); let (hi, mean) = (d.iter().cloned().fold(0.0, f32::max), d.iter().sum::<f32>() / d.len() as f32); assert!(hi < 0.9 && mean > 0.05, "{hi} {mean}"); let step = v.windows(2).map(|w| (w[0].z - w[1].z).abs()).enumerate().filter(|(i, _)| i % 100 != 99).map(|x| x.1).fold(0.0, f32::max); assert!(step < 0.2, "noise jumps by {step}");
    }
    #[test] fn choosing_and_ordering() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=1000, ax=0, bx=999)
d = root.create('delete_points','d', attr='pos.x', lo=100, hi=898.5)
d.connect(a)
k = root.create('delete_points','k', by='every', every=10, keep=1)
k.connect(a)
r = root.create('delete_points','r', by='random', fraction=0.3)
r.connect(a)
dd = root.create('delete_points','dd', by='range', start=0, count=50)
dd.connect(d)
m = root.create('merge_points','m')
m.connect(d,0)
m.connect(k,1)
s = root.create('sort_points','s', attr='pos.x', descending=1)
s.connect(m)
z = root.create('sort_points','z', by='random')
z.connect(a)
f = root.create('sort_points','f', by='distance', tx=500)
f.connect(a)
c = root.create('copy_points','c', count=3, ty=2)
c.connect(k)
t = root.create('line_points','t', count=2, ay=10, by=10)
c2 = root.create('copy_points','c2')
c2.connect(d,0)
c2.connect(t,1)
sw = root.create('switch_points','sw', index=1)
sw.connect(a,0)
sw.connect(k,1)");
        assert_eq!(count(&mut e, "d"), 201); let x: Vec<f32> = val(&mut e, "d", "pos").iter().step_by(3).copied().collect(); assert!((x[99] - 99.0).abs() < 0.01 && (x[100] - 899.0).abs() < 0.01); assert_eq!(val(&mut e, "d", "id")[100], 899.0);
        assert_eq!((count(&mut e, "k"), count(&mut e, "dd"), count(&mut e, "m"), count(&mut e, "c"), count(&mut e, "c2"), count(&mut e, "sw")), (100, 151, 301, 300, 402, 100)); let r = count(&mut e, "r"); assert!((640..760).contains(&r), "{r}");
        let s: Vec<f32> = val(&mut e, "s", "pos").iter().step_by(3).copied().collect(); assert!(s.len() == 301 && s.windows(2).all(|w| w[0] >= w[1]) && s[0] > 998.0, "{:?}", &s[..5]);
        let mut z: Vec<f32> = val(&mut e, "z", "id"); assert!(z.windows(2).filter(|w| w[0] < w[1]).count() < 700); z.sort_by(f32::total_cmp); assert!(z.iter().enumerate().all(|(i, v)| *v == i as f32)); assert!((val(&mut e, "f", "pos")[0] - 500.0).abs() < 0.01);
        let c = v3(&val(&mut e, "c", "pos")); assert!((c[100].y - 2.0).abs() < 1e-4 && (c[299].y - 4.0).abs() < 1e-4 && (c[299].x - 990.0).abs() < 0.01); let c2 = v3(&val(&mut e, "c2", "pos")); assert!((c2[201] - Vec3::new(1.0, 10.0, 0.0)).length() < 1e-3, "{}", c2[201]);
        assert_eq!(match e.eval(ROOT, "op('d').numPoints").unwrap() { crate::py::V::Int(n) => n, _ => 0 }, 201);
    }
    #[test] fn neighbours_match_a_plain_count() {
        let mut e = eng(); run(&mut e, "a = root.create('box_points','a', count=3000)\nn = root.create('neighbors_points','n', radius=0.2, most=256)\nn.connect(a)\nr = root.create('relax_points','r', radius=0.2, steps=15, strength=1)\nr.connect(a)\nm = root.create('neighbors_points','m', radius=0.2, most=256)\nm.connect(r)");
        let p = v3(&val(&mut e, "a", "pos")); let (n, d) = (val(&mut e, "n", "near"), val(&mut e, "n", "nearest"));
        for i in (0..3000).step_by(37) { let l: Vec<f32> = (0..3000).filter(|j| *j != i).map(|j| p[i].distance(p[j])).collect(); assert_eq!(n[i] as usize, l.iter().filter(|x| **x < 0.2).count(), "point {i}"); assert!((d[i] - l.iter().cloned().fold(0.2, f32::min)).abs() < 1e-4); }
        let mean = |v: Vec<f32>| v.iter().sum::<f32>() / v.len() as f32; let (a, b) = (mean(d), mean(val(&mut e, "m", "nearest"))); assert!(b > a * 1.25, "{a} then {b}");
        // Every point on the same spot must neither hang nor blow up.
        run(&mut e, "z = root.create('line_points','z', count=100000, ax=0, bx=0)\nq = root.create('relax_points','q')\nq.connect(z)"); assert!(val(&mut e, "q", "pos").iter().all(|v| v.is_finite()));
    }
    #[test] fn particles_live_and_die() {
        let mut e = eng(); run(&mut e, "p = root.create('particles_points','p', birth=6000, life=0.5, lifevar=0, most=20000, turb=0, drag=0, spread=0, vy=0, gy=-10, sizex=0, sizey=0, sizez=0, shrink=0)");
        tick(&mut e, "p", 12); let n = count(&mut e, "p"); assert!((1150..=1200).contains(&n), "{n} after 0.2 s");
        let (y, a) = (v3(&val(&mut e, "p", "pos")), val(&mut e, "p", "age")); for (p, a) in y.iter().zip(&a) { assert!((p.y + 5.0 * a * a).abs() < 0.1 * a.max(0.05) * 2.0, "{p} at age {a}"); }
        tick(&mut e, "p", 48); let n = count(&mut e, "p"); assert!((2800..=3100).contains(&n), "steady at {n}"); let mut ids = val(&mut e, "p", "id"); ids.sort_by(f32::total_cmp); assert!(ids.windows(2).all(|w| w[1] > w[0]), "every particle has its own id");
        run(&mut e, "op('p').par.floor = 1\nop('p').par.floory = -0.5\nop('p').par.bounce = 0"); tick(&mut e, "p", 40); let low = v3(&val(&mut e, "p", "pos")).iter().map(|p| p.y).fold(0.0, f32::min); assert!((low + 0.5).abs() < 1e-3, "{low}");
        // A full buffer replaces the oldest instead of growing.
        run(&mut e, "op('p').par.most = 1000"); tick(&mut e, "p", 30); let n = count(&mut e, "p"); assert_eq!(n, 1000); run(&mut e, "op('p').par.birth = 0"); tick(&mut e, "p", 40); assert_eq!(count(&mut e, "p"), 0);
        run(&mut e, "s = root.create('line_points','s', count=2, ax=5, bx=5)\nq = root.create('particles_points','q', birth=0, burst=100, sizex=0, sizey=0, sizez=0)\nq.connect(s)"); tick(&mut e, "q", 2); assert!(count(&mut e, "q") == 100 && v3(&val(&mut e, "q", "pos")).iter().all(|p| (p.x - 5.0).abs() < 0.2));
    }
    #[test] fn loops_trails_and_flocks() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=10)\na2 = root.create('attribute_points','a2', name='vel', width=3, valuex=0, valuey=60)\na2.connect(a)\nf = root.create('feedback_points','f', target='m')\nf.connect(a2)\nm = root.create('move_points','m')\nm.connect(f)\nt = root.create('trail_points','t', frames=4)\nt.connect(m)\nc = root.create('cache_points','c', frames=5, index=2)\nc.connect(m)\nl = root.create('delete_points','l', by='range', start=0, count=4)\nl.connect(m)\nt2 = root.create('trail_points','t2', frames=3)\nt2.connect(l)\ng = root.create('null_points','g')\ng.connect(t)");
        for _ in 0..6 { e.step(1.0 / 60.0); for n in ["t", "c", "t2"] { cook(&mut e, n); } e.finish(); }
        let now = val(&mut e, "m", "pos")[1]; assert!(now > 4.5, "{now}"); let t = v3(&val(&mut e, "t", "pos")); assert_eq!(t.len(), 40); for (k, p) in t[4..8].iter().enumerate() { assert!((p.y - (now - k as f32)).abs() < 1e-3 && (p.x - t[4].x).abs() < 1e-5, "{p}"); } close(&val(&mut e, "t", "trail")[..4], &[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!((val(&mut e, "c", "pos")[1] - (now - 2.0)).abs() < 1e-3); assert_eq!(count(&mut e, "t2"), 18);
        run(&mut e, "b = root.create('box_points','b', count=2000)\nk = root.create('flock_points','k', slow=0.5, fast=1, align=20, wander=0, separate=0, cohere=0, radius=0.6)\nk.connect(b)"); tick(&mut e, "k", 1); let order = |v: Vec<Vec3>| v.iter().map(|v| v.normalize_or_zero()).sum::<Vec3>().length() / v.len() as f32; let a = order(v3(&val(&mut e, "k", "vel"))); tick(&mut e, "k", 60); let v = v3(&val(&mut e, "k", "vel")); assert!(v.iter().all(|v| (0.49..1.01).contains(&v.length()))); let b = order(v); assert!(b > a + 0.2, "{a} then {b}");
    }
    #[test] fn own_shader() {
        let mut e = eng(); run(&mut e, "a = root.create('line_points','a', count=4, ax=0, bx=3)\ns = root.create('shader_points','s', attrs='heat:1 dir:3')\ns.connect(a)\ns.addParameter('push')\ns.par.push = 2\ns.text = 'fn point(i: u32) {\\n  // pt.nothing here\\n  pt.heat = pt.pos.x * p.push;\\n  pt.dir[1] = 4.0; pt.pos = a_pos(a_count() - 1u - i);\\n}'");
        close(&val(&mut e, "s", "heat"), &[0.0, 2.0, 4.0, 6.0]); close(&val(&mut e, "s", "dir")[..3], &[0.0, 4.0, 0.0]); close(&val(&mut e, "s", "pos")[..3], &[3.0, 0.0, 0.0]); let i = id(&e, "s");
        for (code, want) in [("fn point(i: u32) {\n  let a = 1.0;\n  pt.pos.x = nope;\n}", "line 3"), ("fn point(i: u32) {\n  pt.warmth = 1.0;\n}", "no attribute 'warmth'"), ("fn point(i: u32) {\n  pt.pos = 1.0;\n}", "2 │ │   pt.pos"), ("nothing", "define"), ("fn point(", "line 2")] { e.g.get_mut(i).unwrap().text = code.into(); e.step(0.01); e.output(i, 0); let m = e.error(i).unwrap_or("no error"); assert!(m.contains(want), "{code}\n gave {m}"); }
        let t = e.gpu.black.clone(); let _ = t; e.g.get_mut(i).unwrap().text = TEMPLATE.into(); tick(&mut e, "s", 2); let i = id(&e, "a"); assert!(matches!(e.output(i, 0), Out::Points(_)));
    }
    #[test] fn draws_in_a_scene() {
        let mut e = eng(); run(&mut e, "g = root.create('geometry','g')\ns = g.create('sphere_points','s', count=20000)\nc = g.create('color_points','c', mode='constant', ar=1, ag=0, ab=0)\nc.connect(s)\ns.display = 0\nc.display = 1\nroot.create('camera','camera1')\nroot.create('render','r', resw=96, resh=64)");
        let shot = |e: &mut Engine| { e.step(1.0 / 60.0); let r = id(e, "r"); let Out::Image(t) = e.output(r, 0) else { panic!("{:?}", e.error(r)) }; assert_eq!(e.error(r), None); let p = e.gpu.read(&t).unwrap(); e.finish(); p };
        let lit = |p: &[[f32; 4]]| p.iter().filter(|c| c[3] > 0.5).count(); run(&mut e, "op('r').par.geometry = 'g'\nop('r').par.camera = 'camera1'");
        let p = shot(&mut e); let n = lit(&p); let mid = p[32 * 96 + 48]; assert!((600..1300).contains(&n), "{n} pixels"); assert!(mid[0] > 0.5 && mid[1] < 0.05, "{mid:?}"); assert!(p[0][3] < 0.01);
        run(&mut e, "root.create('point_sprite','ps', size=0.3)\nop('g').par.material = 'ps'"); let big = lit(&shot(&mut e)); assert!(big > n + 100, "{n} then {big}");
        // Two points place two copies of a box.
        run(&mut e, "g2 = root.create('geometry','g2', instances='two', scale=0.5)\ng2.create('box','b')\nroot.create('line_points','two', count=2, ax=-2, bx=2)\nop('r').par.geometry = 'g2'"); let two = shot(&mut e); let l = lit(&two); assert!(l > 100 && two[32 * 96 + 48][3] < 0.01, "{l}"); run(&mut e, "op('two').par.count = 1"); let one = lit(&shot(&mut e)); assert!((one as f32) < l as f32 * 0.7 && one > 30, "{l} then {one}");
        // `aim` turns the copies.
        run(&mut e, "op('two').par.ax = 0\nop('g2').op('b').par.sizez = 6\nq = root.create('aim_points','q', toward='point', tx=9)\nq.connect(op('two'))\nop('g2').par.instances = 'q'"); let i = id(&e, "g2"); assert!(e.g.resolve(i, "b").unwrap() > 0); let p = shot(&mut e); let row = (0..96).filter(|x| p[32 * 96 + x][3] > 0.5).count(); let col = (0..64).filter(|y| p[y * 96 + 48][3] > 0.5).count(); assert!(row > col + 15, "{row} wide, {col} high");
        // Viewers frame the points themselves.
        let n = e.g.resolve(ROOT, "g/s").unwrap(); let s = super::super::comp::preview_scene(&mut e, n, crate::render::orbit(0.3, 0.3, 4.0, Vec3::ZERO, 1.0)).unwrap(); let (c, r) = super::super::comp::scene_bounds(&s.objs); assert!(c.length() < 0.1 && r > 1.0 && r < 2.0, "{c} {r}");
    }
    #[test] fn broken_numbers_do_no_harm() {
        let mut e = eng(); run(&mut e, "a = root.create('sphere_points','a', count=300)\ns = root.create('shader_points','s')\ns.connect(a)\ns.text = 'fn point(i: u32) { if (i % 3u == 0u) { pt.pos = vec3f(bitcast<f32>(0x7fc00000u + u.pass_)); } }'\nd = root.create('delete_points','d', by='broken')\nd.connect(s)");
        assert_eq!(count(&mut e, "d"), 200);
        for t in ["relax_points", "flock_points", "neighbors_points", "noise_points", "sort_points", "analyze_points", "force_points", "limit_points"] { let n = e.g.create(ROOT, t, None, [0.0; 2]).unwrap(); let s = id(&e, "s"); e.g.connect(s, 0, n, 0).unwrap(); e.step(0.01); e.output(n, 0); assert_eq!(e.error(n), None, "{t}"); }
        let i = id(&e, "analyze_points1"); let Out::Signal(s) = e.output(i, 0) else { panic!() }; assert_eq!(s.val("count"), Some(200.0));
    }
    #[test] fn late_answers_arrive() {
        let mut e = eng(); e.offline = false; run(&mut e, "root.create('line_points','a', count=10)\nz = root.create('analyze_points','z', attr='pos.x')\nz.connect(op('a'))"); let z = id(&e, "z");
        let read = |e: &mut Engine| { e.step(1.0 / 60.0); let Out::Signal(s) = e.output(z, 0) else { panic!("{:?}", e.error(z)) }; e.finish(); s.val("max_x").unwrap() };
        assert_eq!(read(&mut e), 1.0); run(&mut e, "op('a').par.bx = 5"); let mut n = 0; while read(&mut e) != 5.0 { n += 1; assert!(n < 500, "never updated"); std::thread::sleep(std::time::Duration::from_millis(2)); }
        assert!(e.gpu.store(1 << 50).unwrap_err().contains("limit is"));
    }
    /// Milliseconds per operator at a million points: cargo test --release speed -- --ignored --nocapture
    #[test] #[ignore] fn speed() {
        let mut e = eng(); run(&mut e, "root.create('sphere_points','a', count=1000000, kind='volume')\nroot.create('camera','camera1')\ng = root.create('geometry','g')\ng.create('sphere_points','s', count=1000000)\nroot.create('render','r', geometry='g', camera='camera1')\np = root.create('particles_points','particles', most=1000000, burst=1000000, birth=0, life=100)\nroot.create('noise_points','noise').connect(op('a'))\nroot.create('color_points','color').connect(op('a'))\nroot.create('sort_points','sort').connect(op('a'))\nroot.create('delete_points','delete').connect(op('a'))\nroot.create('neighbors_points','neighbors', radius=0.02).connect(op('a'))\nroot.create('flock_points','flock', radius=0.02).connect(op('a'))");
        for n in ["noise", "color", "sort", "delete", "particles", "neighbors", "flock", "r"] {
            let i = id(&e, n); let mut t = std::time::Instant::now(); for k in 0..23 { if k == 3 { t = std::time::Instant::now(); } e.step(1.0 / 60.0); e.cook(i); if let Some(x) = e.g.get_mut(i) { x.touched += 1; } e.finish(); e.gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap(); }
            println!("{n:<10} {:.2} ms", t.elapsed().as_secs_f32() * 50.0); assert_eq!(e.error(i), None);
        }
        // The parts they are made of.
        let p = cook(&mut e, "a"); let g = &mut e.gpu; let f = g.store(4_000_004).unwrap(); let ix = g.store(4_000_000).unwrap();
        let mut time = |n: &str, f: &mut dyn FnMut(&mut crate::gpu::Gpu)| { let mut t = std::time::Instant::now(); for k in 0..23 { if k == 3 { t = std::time::Instant::now(); } f(g); g.flush(); g.pts.end_frame(); g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap(); } println!("  {n:<10} {:.2} ms", t.elapsed().as_secs_f32() * 50.0); };
        time("fill", &mut |g| g.fill(&f, 1_000_001, 1).unwrap()); time("scan", &mut |g| g.scan(&f, 1_000_001).unwrap()); time("fill ix", &mut |g| g.fill(&ix, 1_000_000, 5).unwrap());
        time("gather", &mut |g| { g.gather(&p, &ix, 1_000_000, p.count.clone(), p.exact).unwrap(); }); let c = crate::points::Cloud { pts: p.clone(), world: Mat4::IDENTITY, look: None, sprite: true, bounds: Default::default() }; time("instances", &mut |g| { g.instances(&c).unwrap(); }); time("bounds", &mut |g| { g.stats(1 << 50, 1, &p, "pos", true).unwrap(); });
        time("sort 4 bit", &mut |g| { g.sort(&ix, 1_000_000, 4).unwrap(); });
    }
}
