//! 3D positions and chains, files, and values read from the rest of the project.
use super::*;
use crate::graph::{Kind, NodeId, ROOT, Value};
use crate::io::RATE;
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::io::Write;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Rotation as the x, y, z degrees that `matrix` expects.
fn degrees(q: Quat) -> Vec3 { let (z, y, x) = q.to_euler(EulerRot::ZYX); let v = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees()); if v.is_finite() { v } else { Vec3::ZERO } }
fn rotation(r: Vec3) -> Quat { Quat::from_euler(EulerRot::ZYX, r.z.to_radians(), r.y.to_radians(), r.x.to_radians()) }
fn parts(m: Mat4) -> (Vec3, Vec3, Vec3) { let (s, r, t) = m.to_scale_rotation_translation(); (t, degrees(r.normalize()), s) }
fn invert(m: Mat4) -> Result<Mat4, String> { let i = m.inverse(); if i.is_finite() && m.determinant().abs() > 1e-20 { Ok(i) } else { Err("a scale of zero cannot be undone".into()) } }

fn angle(cx: &mut Cx) -> Res {
    #[derive(Default)] struct A { v: HashMap<String, (f32, f32)> }
    let s = need(cx, 0)?; let mut st: Box<A> = cx.take(); if !live(&s) { st.v.clear(); } let turn = |k: &str| match k { "radians" => TAU, "turns" => 1.0, _ => 360.0 }; let (a, b, cont) = (cx.m("from").to_string(), cx.m("to").to_string(), cx.b("continuous"));
    let (qa, qb) = (a == "quaternion", b == "quaternion"); let mut o = Signal { rate: s.rate, sliced: s.sliced, ch: vec![] }; let need_n = |n: usize, what: &str| if s.ch.is_empty() || !s.ch.len().is_multiple_of(n) { Err(format!("{what} need {n} channels each; the input has {}", s.ch.len())) } else { Ok(()) };
    if qa || qb {
        let k = if qa { 4 } else { 3 }; need_n(k, if qa { "quaternions" } else { "rotations" })?;
        for g in s.ch.chunks(k) { let v: Vec<Vec<f32>> = (0..s.len()).map(|i| { let q = if qa { let q = Quat::from_xyzw(at(&g[0].v, i), at(&g[1].v, i), at(&g[2].v, i), at(&g[3].v, i)); if q.is_finite() && q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY } } else { let f = 360.0 / turn(&a); let r = Vec3::new(at(&g[0].v, i), at(&g[1].v, i), at(&g[2].v, i)) * f; if r.is_finite() { rotation(r) } else { Quat::IDENTITY } };
                if qb { let q = if q.w < 0.0 { -q } else { q }; vec![q.x, q.y, q.z, q.w] } else { (degrees(q) * (turn(&b) / 360.0)).to_array().to_vec() } }).collect();
            for (j, n) in if qb { &["qx", "qy", "qz", "qw"][..] } else { &["rx", "ry", "rz"] }.iter().enumerate() { o.push(*n, v.iter().map(|v| v[j]).collect()); } } o.dedup();
    } else { let f = turn(&b) / turn(&a); for c in &s.ch { o.push(c.name.clone(), c.v.iter().map(|v| v * f).collect()); } }
    // Continuous: whole turns are added so crossing 180 degrees does not jump.
    if cont && !qb { let t = turn(&b); for c in &mut o.ch { for v in &mut c.v { if !v.is_finite() { *v = 0.0; } let e = st.v.entry(c.name.clone()).or_insert((*v, 0.0)); e.1 -= ((*v - e.0) / t).round() * t; e.0 = *v; *v += e.1; } } st.v.retain(|k, _| o.get(k).is_some()); } else { st.v.clear(); }
    cx.put(st); ok(o)
}
fn transform(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let mut m = matrix(cx.v3("t"), cx.v3("r"), cx.v3("s") * cx.f("scale")); if let Some(w) = cx.sig(1) { let g = |n: &str, d: f32| w.val(n).filter(|v| v.is_finite()).unwrap_or(d); let v = |p: &str, d: f32| Vec3::new(g(&format!("{p}x"), d), g(&format!("{p}y"), d), g(&format!("{p}z"), d)); m = matrix(v("t", 0.0), v("r", 0.0), v("s", 1.0)) * m; }
    if cx.b("inverse") { m = invert(m)?; } let dir = cx.m("treat") == "directions"; let mut o = (*s).clone(); let n = s.len(); for c in &mut o.ch { let l = c.v.last().copied().unwrap_or(0.0); c.v.resize(n, l); }
    let turn = Triple::named(&s, ["rx", "ry", "rz"]); let t = Triple::named(&s, XYZ[0]).or_else(|| Triple::named(&s, XYZ[1])).or_else(|| if turn.is_none() { Some(Triple::find(&s, &[])) } else { None });
    if let Some(t) = t { for i in 0..n { let p = t.get(&s, i); t.set(&mut o, i, if dir { m.transform_vector3(p) } else { m.transform_point3(p) }); } }
    if let Some(t) = turn { let r = m.to_scale_rotation_translation().1.normalize(); if r.is_finite() { for i in 0..n { let q = rotation(t.get(&s, i)); t.set(&mut o, i, degrees(r * q)); } } } ok(o)
}
fn object(cx: &mut Cx) -> Res {
    let pick = |cx: &Cx, n: &str| -> Result<Option<NodeId>, String> { if cx.s(n).trim().is_empty() { return Ok(None); } let t = cx.target(n).ok_or_else(|| format!("no component called '{}'", cx.s(n)))?; if cx.e.g.get(t).is_some_and(|n| n.is_comp()) { Ok(Some(t)) } else { Err(format!("'{}' is not a 3D component", cx.s(n))) } };
    let a = pick(cx, "op")?.ok_or("choose a 3D component")?; let b = pick(cx, "from")?; let ma = comp::world_matrix(cx.e, a); let mb = match b { Some(b) => comp::world_matrix(cx.e, b), None => Mat4::IDENTITY }; let (t, r, s) = parts(invert(mb)? * ma); let d = (ma.w_axis - mb.w_axis).truncate(); let u = t.normalize_or_zero(); let mut o = Signal::new(fps(cx.e));
    let mut add = |on: bool, n: [&str; 3], v: Vec3| if on { for (n, v) in n.into_iter().zip(v.to_array()) { o.push(n, vec![v]); } }; add(cx.b("pos"), ["tx", "ty", "tz"], t); add(cx.b("rot"), ["rx", "ry", "rz"], r); add(cx.b("size"), ["sx", "sy", "sz"], s); add(cx.b("dir"), ["dx", "dy", "dz"], u);
    if cx.b("dist") { o.push("distance", vec![d.length()]); } if cx.b("bearing") { o.push("angle", vec![if u == Vec3::ZERO { 0.0 } else { u.angle_between(Vec3::NEG_Z).to_degrees() }]); } ok(o)
}
/// Joints of a chain of equal rules: `len[i]` is the length of bone i. The bend goes towards `pole`.
pub fn solve_chain(root: Vec3, target: Vec3, len: &[f32], pole: Vec3) -> Vec<Vec3> {
    let n = len.len(); let total: f32 = len.iter().sum(); let to = target - root; let d = to.length(); let u = to.normalize_or(Vec3::Y); let side = pole - u * pole.dot(u); let side = side.try_normalize().unwrap_or_else(|| u.any_orthonormal_vector());
    let mut p = vec![root]; for l in len { p.push(p[p.len() - 1] + u * *l); } if d >= total || n == 1 { return p; }
    if n == 2 { let (a, b) = (len[0], len[1]); let d = d.max((a - b).abs()).max(1e-6); let x = (a * a - b * b + d * d) / (2.0 * d); let h = (a * a - x * x).max(0.0).sqrt(); p[1] = root + u * x + side * h; p[2] = p[1] + (root + u * d - p[1]).normalize_or(u) * b; return p; }
    // Start from an arc on the pole's side, then pull the ends into place from both directions in turn.
    for (i, q) in p.iter_mut().enumerate() { let t = i as f32 / n as f32; *q = root + u * d * t + side * (t * PI).sin() * total * 0.5; }
    for _ in 0..200 { p[n] = target; for i in (0..n).rev() { p[i] = p[i + 1] + (p[i] - p[i + 1]).normalize_or(-u) * len[i]; } p[0] = root; for i in 0..n { p[i + 1] = p[i] + (p[i + 1] - p[i]).normalize_or(u) * len[i]; } if p[n].distance(target) < total * 1e-5 { break; } } p
}
fn inverse_kin(cx: &mut Cx) -> Res {
    let n = cx.i("bones").clamp(1, 64) as usize; let taper = cx.f("taper").clamp(0.01, 10.0); let l = cx.f("length").clamp(1e-4, 1e5); let len: Vec<f32> = (0..n).map(|i| (l * taper.powi(i as i32)).clamp(1e-4, 1e6)).collect(); let lim = |v: Vec3| v.clamp(Vec3::splat(-1e6), Vec3::splat(1e6));
    let to = if let Some(s) = cx.sig(0) { Triple::find(s, &XYZ).get(s, s.len().saturating_sub(1)) } else if cx.s("target").trim().is_empty() { cx.v3("goal") } else { let t = cx.target("target").ok_or("target not found")?; comp::world_matrix(cx.e, t).w_axis.truncate() };
    let (root, pole) = (lim(cx.v3("root")), cx.v3("bend")); let p = solve_chain(root, lim(to), &len, pole); let miss = p[n].distance(lim(to)); cx.info(if miss < len.iter().sum::<f32>() * 0.001 { "reaches the target".into() } else { format!("misses the target by {miss:.3}") });
    let rows: Vec<[f32; 7]> = (0..n).map(|i| { let r = degrees(Quat::from_rotation_arc(Vec3::Y, (p[i + 1] - p[i]).normalize_or(Vec3::Y))); [p[i].x, p[i].y, p[i].z, r.x, r.y, r.z, len[i]] }).collect(); let mut o = Signal::new(fps(cx.e)); let names = ["tx", "ty", "tz", "rx", "ry", "rz", "length"];
    if cx.m("layout") == "channels" { for (i, r) in rows.iter().enumerate() { for (n, v) in names.iter().zip(r) { o.push(format!("{n}{}", i + 1), vec![*v]); } } for (n, v) in ["endx", "endy", "endz"].iter().zip(p[n].to_array()) { o.push(*n, vec![v]); } } else { for (k, n) in names.iter().enumerate() { o.push(*n, rows.iter().map(|r| r[k]).collect()); } } ok(o)
}

// ----- lines of a mesh -----
/// Every line and outline as points with running length. `loops` marks closed ones.
struct Lines { pts: Vec<Vec3>, len: Vec<f32>, start: Vec<usize>, closed: Vec<bool> }
fn lines(m: &Mesh, only: Option<usize>) -> Lines {
    let mut l = Lines { pts: vec![], len: vec![], start: vec![], closed: vec![] }; let mut run = 0.0;
    let mut add = |v: &mut dyn Iterator<Item = Vec3>, closed: bool| { let k = l.pts.len(); for p in v.filter(|p| p.is_finite()) { if l.pts.len() > k { run += p.distance(l.pts[l.pts.len() - 1]); } l.pts.push(p); l.len.push(run); } if closed && l.pts.len() > k + 1 { let p = l.pts[k]; run += p.distance(l.pts[l.pts.len() - 1]); l.pts.push(p); l.len.push(run); } if l.pts.len() > k { l.start.push(k); l.closed.push(closed); } };
    let get = |i: &u32| m.pts.get(*i as usize).map(|p| p.p); if m.prims.is_empty() { add(&mut m.pts.iter().map(|p| p.p), false); } for (i, p) in m.prims.iter().enumerate() { if only.is_none_or(|k| k == i) { add(&mut p.v.iter().filter_map(get), p.closed); } } l
}
impl Lines {
    fn total(&self) -> f32 { self.len.last().copied().unwrap_or(0.0) }
    /// Point at length `x`, and the direction of travel there.
    fn at(&self, x: f32) -> (Vec3, Vec3) { let n = self.pts.len(); if n == 1 { return (self.pts[0], Vec3::NEG_Z); } let mut i = self.len.partition_point(|l| *l <= x).clamp(1, n - 1); while i < n - 1 && self.len[i] == self.len[i - 1] { i += 1; } let (a, b) = (self.pts[i - 1], self.pts[i]); let d = self.len[i] - self.len[i - 1]; if d <= 0.0 { return (b, (b - a).normalize_or(Vec3::NEG_Z)); } (a.lerp(b, ((x - self.len[i - 1]) / d).clamp(0.0, 1.0)), (b - a) / d) }
}
fn path(cx: &mut Cx) -> Res {
    let m = cx.mesh(0).cloned().ok_or("connect a mesh with a line")?; let k = m.prims.len(); let l = lines(&m, Some(cx.i("line").clamp(0, k.saturating_sub(1) as i32) as usize)); if l.pts.is_empty() { return Err("the mesh has no line to follow".into()); }
    let n = cx.i("count").clamp(1, 100_000) as usize; let closed = l.closed[0]; let (p, sp, total) = (cx.f("position"), cx.f("span"), l.total()); let wrap = closed || cx.b("loop"); let face = cx.m("face").to_string(); let mut v = vec![]; let div = if closed && sp.abs() >= 1.0 { n } else { (n - 1).max(1) } as f32;
    for i in 0..n { let u = p + sp * i as f32 / div; let u = if wrap && !(0.0..=1.0).contains(&u) { u.rem_euclid(1.0) } else { u.clamp(0.0, 1.0) }; let (q, d) = l.at(u * total); let look = Quat::from_mat4(&crate::render::look_at(Vec3::ZERO, d, Vec3::Y).inverse());
        let r = look * match face.as_str() { "x" => Quat::from_rotation_y(PI * 0.5), "y" => Quat::from_rotation_x(-PI * 0.5), "z" => Quat::from_rotation_y(PI), _ => Quat::IDENTITY }; let r = degrees(r); v.push([q.x, q.y, q.z, r.x, r.y, r.z]); }
    let mut o = Signal::new(fps(cx.e)); for (k, n) in ["tx", "ty", "tz", "rx", "ry", "rz"].iter().enumerate() { if k < 3 || face != "off" { o.push(*n, v.iter().map(|v| v[k]).collect()); } } ok(o)
}
fn scan(cx: &mut Cx) -> Res {
    #[derive(Default)] struct Sc { m: Option<Arc<Mesh>>, l: Option<Lines>, fit: bool, p: f64, last: Option<i64> }
    let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let mut st: Box<Sc> = cx.take(); let fit = cx.b("fit"); if st.fit != fit || !st.m.as_ref().is_some_and(|o| Arc::ptr_eq(o, &m)) { let mut l = lines(&m, None); if fit { l.fit(); } st.fit = fit; st.l = Some(l); st.m = Some(m); }
    let now = (cx.e.abs_time * RATE as f64 + 1e-6).floor() as i64; let n = match st.last { Some(l) if l <= now && now - l <= RATE as i64 / 4 => now - l, _ => ((cx.e.dt * RATE) as i64).clamp(0, RATE as i64 / 4) } as usize; st.last = Some(now);
    let hz = cx.f("freq").clamp(0.0, 20_000.0) as f64; let g = cx.f("gain"); let mut v = [vec![0.0; n], vec![0.0; n], vec![0.0; n]]; let mut p = st.p; if let Some(l) = st.l.as_ref().filter(|l| !l.pts.is_empty()) { let t = l.total(); for i in 0..n { let q = l.at(p as f32 * t).0 * g; for (v, x) in v.iter_mut().zip(q.to_array()) { v[i] = x; } p = (p + hz / RATE as f64).fract(); } } st.p = p; cx.put(st);
    let [x, y, z] = v; let mut o = Signal { rate: RATE, sliced: true, ch: vec![] }; o.push("left", x); o.push("right", y); if cx.b("depth") { o.push("depth", z); } ok(o)
}
impl Lines { /// Center on the origin and scale to -1..1.
    fn fit(&mut self) { let (a, b) = self.pts.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p))); if a.x > b.x { return; } let (c, r) = ((a + b) * 0.5, ((b - a).max_element() * 0.5).max(1e-9)); for p in &mut self.pts { *p = (*p - c) / r; } for l in &mut self.len { *l /= r; } } }

// ----- values from the project -----
fn panels(cx: &mut Cx) -> Res {
    const W: [&str; 4] = ["button", "slider", "knob", "xypad"]; let base = cx.base(); let mut todo = cx.e.g.matches(base, &cx.s("panels")); if todo.is_empty() { return Err(format!("no panel called '{}'", cx.s("panels"))); } todo.reverse(); let mut seen = std::collections::HashSet::new(); let mut o = Signal::new(fps(cx.e)); let state = cx.b("state");
    while let Some(i) = todo.pop() { if !seen.insert(i) || seen.len() > 20_000 { continue; } let Some(n) = cx.e.g.get(i) else { continue }; if !n.is_comp() { continue; } let name = n.name.clone(); if !W.contains(&n.ty.ty) { if cx.b("deep") { todo.extend(n.children.iter().rev()); } continue; }
        if let Out::Signal(s) = cx.e.output(i, 0) { for (k, c) in s.ch.iter().enumerate() { if c.name == "state" && !state { continue; } o.push(if c.name == "value" { name.clone() } else { format!("{name}_{}", c.name) }, vec![s.last(k)]); } } }
    if o.ch.is_empty() { return Err("no buttons, sliders, knobs or pads found there".into()); } o.dedup(); ok(o)
}
fn parameters(cx: &mut Cx) -> Res {
    let (ops, pat, both) = (cx.s("ops"), cx.s("params"), cx.m("names") == "operator-parameter"); if ops.trim().is_empty() { return Err("choose an operator".into()); } let base = cx.base(); let me = cx.id; let ids: Vec<NodeId> = cx.e.g.matches(base, &ops).into_iter().filter(|i| *i != me && *i != ROOT).collect(); if ids.is_empty() { return Err(format!("no operator called '{ops}'")); }
    let mut o = Signal::new(fps(cx.e)); for id in ids { let Some(n) = cx.e.g.get(id) else { continue }; let name = n.name.clone(); let want: Vec<_> = n.params.iter().enumerate().filter(|(_, p)| glob_any(&pat, &p.def.name)).map(|(i, p)| (i, p.def.clone())).collect();
        for (i, d) in want { if o.ch.len() >= 4096 { break; } let v = match (&d.kind, cx.e.param(id, i).map_err(|e| format!("{name}: {e}"))?) { (Kind::Str | Kind::File | Kind::Op, _) => continue, (Kind::Menu(m), Value::Str(s)) => m.iter().position(|x| *x == s).unwrap_or(0) as f32, (_, v) => v.num() as f32 }; o.push(if both { format!("{name}_{}", d.name) } else { d.name.clone() }, vec![v]); } }
    if o.ch.is_empty() { return Err(format!("no number parameter matches '{pat}'")); } o.dedup(); ok(o)
}
/// Memory this program uses, in megabytes, where the system tells.
fn memory() -> Option<f32> { let s = std::fs::read_to_string("/proc/self/status").ok()?; s.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?.parse::<f32>().ok().map(|k| k / 1024.0) }
fn perform(cx: &mut Cx) -> Res {
    #[derive(Default)] struct P { mem: Option<f32>, at: f64, worst: VecDeque<f32> }
    let mut st: Box<P> = cx.take(); let e = &cx.e; if st.at == 0.0 || (e.abs_time - st.at).abs() > 0.5 { st.mem = memory(); st.at = e.abs_time.max(1e-9); } st.worst.push_back(e.dt * 1000.0); if st.worst.len() > 60 { st.worst.pop_front(); }
    let live = e.rt.values(); let (ms, bad) = live.fold((0.0, 0), |a, r| (a.0 + if r.cooked + 1 >= e.tick { r.ms } else { 0.0 }, a.1 + r.err.is_some() as i32)); let mut v = vec![("fps", e.fps), ("frame_ms", e.dt * 1000.0), ("worst_ms", st.worst.iter().copied().fold(0.0, f32::max)), ("cook_ms", ms), ("operators", e.g.nodes.len().saturating_sub(1) as f32), ("errors", bad as f32), ("uptime", e.started.elapsed().as_secs_f32())]; if let Some(m) = st.mem { v.push(("memory_mb", m)); }
    let r = fps(cx.e); cx.put(st); ok(Signal::single(r, v.into_iter().map(|(n, x)| (n.to_string(), x))))
}
fn feedback(cx: &mut Cx) -> Res {
    #[derive(Default)] struct F { p: Option<f32>, begun: bool }
    if cx.s("target").trim().is_empty() { return Err("choose the operator to read from the previous frame".into()); } let t = cx.target("target").ok_or_else(|| format!("no operator called '{}'", cx.s("target")))?; let start = cx.sig(0).cloned().unwrap_or_default(); let mut st: Box<F> = cx.take(); let first = !std::mem::replace(&mut st.begun, true); let reset = pressed(&mut st.p, cx.f("reset")) || high(cx, 1) || first; cx.put(st);
    // The target has not cooked yet this frame, so its stored result is the previous one. Queueing it makes sure it cooks even if nobody else looks.
    let me = cx.id; if !cx.e.feedback.contains(&(me, t)) { cx.e.feedback.push((me, t)); } if reset { return Ok(Out::Signal(start)); }
    let from = if cx.e.g.get(t).is_some_and(|n| n.is_comp()) { cx.e.g.ports(t, "out").first().copied().unwrap_or(t) } else { t }; match cx.e.rt.get(&from).map(|r| &r.out) { Some(Out::Signal(s)) => Ok(Out::Signal(s.clone())), None | Some(Out::None) => Ok(Out::Signal(start)), _ => Err("the target is not a signal".into()) }
}

// ----- files -----
type Load = Result<Vec<Chan>, String>;
fn load(p: &std::path::Path, head: &str) -> Load {
    let e = |e: std::io::Error| format!("{}: {e}", p.display()); let m = std::fs::metadata(p).map_err(e)?; if !m.is_file() { return Err(format!("{} is not a file", p.display())); } if m.len() > 64 << 20 { return Err(format!("{} is larger than 64 MB", p.display())); }
    let s = String::from_utf8_lossy(&std::fs::read(p).map_err(e)?).into_owned(); let s = s.trim_start_matches('\u{feff}'); let g = if s.lines().next().is_some_and(|l| !l.contains([',', '\t']) && l.contains(';')) { Table::parse(&s.replace(';', "\t")).rows } else { Table::parse(s).rows }; let g: Vec<_> = g.into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let num = |c: &str| c.trim().parse::<f32>().ok().filter(|v| v.is_finite()); let first = g.first().ok_or_else(|| format!("{} is empty", p.display()))?; let head = match head { "yes" => true, "no" => false, _ => first.iter().any(|c| !c.trim().is_empty() && num(c).is_none()) }; let w = g.iter().map(|r| r.len()).max().unwrap_or(0); let rows = &g[head as usize..]; if rows.is_empty() { return Err(format!("{} has names but no numbers", p.display())); } room(rows.len(), w)?;
    Ok((0..w).map(|c| Chan { name: first.get(c).filter(|n| head && !n.trim().is_empty()).map_or(format!("chan{}", c + 1), |n| n.trim().to_string()), v: rows.iter().map(|r| r.get(c).and_then(|x| num(x)).unwrap_or(0.0)).collect() }).collect())
}
fn file_in(cx: &mut Cx) -> Res {
    #[derive(Default)] struct F { key: String, rx: Option<Receiver<Load>>, got: Option<Result<Arc<Signal>, String>>, p: Option<f32> }
    let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a file".into()); } let mut st: Box<F> = cx.take(); let head = cx.m("names").to_string(); let f = cx.e.file(&p); let key = format!("{head}\n{}", f.display()); let again = pressed(&mut st.p, cx.f("reload"));
    if st.key != key { st.got = None; } if st.key != key || again { st.key = key; let (tx, rx) = channel(); std::thread::spawn(move || { let _ = tx.send(load(&f, &head)); }); st.rx = Some(rx); }
    // Offline renders wait for the file; live ones keep drawing.
    if let Some(rx) = &st.rx { let r = if cx.e.offline { rx.recv().ok() } else { match rx.try_recv() { Ok(r) => Some(r), Err(std::sync::mpsc::TryRecvError::Empty) => None, Err(_) => Some(Err("the file could not be read".into())) } }; if let Some(r) = r { st.rx = None; st.got = Some(r.map(|ch| { let mut s = Signal { ch, ..Default::default() }; s.dedup(); Arc::new(s) })); } }
    let busy = st.rx.is_some(); let rate = if cx.f("rate") > 0.0 { cx.f("rate") } else { fps(cx.e) }; let r = match &mut st.got { None => Ok(Arc::new(Signal::new(rate))), Some(Ok(s)) => { if s.rate != rate { let mut n = (**s).clone(); n.rate = rate; *s = Arc::new(n); } Ok(s.clone()) } Some(Err(e)) => Err(e.clone()) }; cx.put(st); if let Ok(s) = &r { cx.info(if busy { "loading".into() } else { format!("{} channels, {} samples", s.ch.len(), s.len()) }); } r.map(Out::Signal)
}
/// A file being written on its own thread. Dropping the sender finishes it.
struct Job { tx: Option<Sender<String>>, err: Arc<Mutex<Option<String>>>, h: Option<std::thread::JoinHandle<()>> }
impl Job {
    fn start(p: std::path::PathBuf) -> Job {
        let (tx, rx) = channel::<String>(); let err = Arc::new(Mutex::new(None)); let e = err.clone();
        let h = std::thread::spawn(move || { let go = || -> std::io::Result<()> { let mut f = std::io::BufWriter::new(std::fs::File::create(&p)?); while let Ok(l) = rx.recv() { f.write_all(l.as_bytes())?; while let Ok(l) = rx.try_recv() { f.write_all(l.as_bytes())?; } f.flush()?; } f.flush() }; if let Err(x) = go() && let Ok(mut e) = e.lock() { *e = Some(format!("{}: {x}", p.display())); } });
        Job { tx: Some(tx), err, h: Some(h) }
    }
    fn send(&self, s: String) { if let Some(t) = &self.tx { let _ = t.send(s); } }
    fn done(&mut self) -> bool { self.h.as_ref().is_none_or(|h| h.is_finished()) }
    fn finish(&mut self, wait: bool) { self.tx = None; if wait && let Some(h) = self.h.take() { let _ = h.join(); } }
}
fn cells(v: impl Iterator<Item = String>, sep: char) -> String { let mut s = v.map(|c| if c.contains([sep, '\n', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c }).collect::<Vec<_>>().join(&sep.to_string()); s.push('\n'); s }
fn file_out(cx: &mut Cx) -> Res {
    #[derive(Default)] struct F { p: Option<f32>, log: Option<(Job, Vec<String>, f64, u64)>, old: Vec<Job>, err: Option<String> }
    let s = need(cx, 0)?; let mut st: Box<F> = cx.take(); let name = cx.s("file"); let sep = if name.trim().to_lowercase().ends_with(".tsv") || name.trim().to_lowercase().ends_with(".txt") { '\t' } else { ',' }; let wait = cx.e.offline; let (save, rec) = (pressed(&mut st.p, cx.f("save")), cx.b("record")); let missing = name.trim().is_empty();
    if save { st.err = None; if missing { st.err = Some("choose a file".into()); } else if st.log.is_some() { st.err = Some("stop recording before saving the curve".into()); } else { let mut j = Job::start(cx.e.file(&name)); let c = s.clone(); let n = c.len(); let mut b = cells(c.ch.iter().map(|c| c.name.clone()), sep); for i in 0..n { b += &cells(c.ch.iter().map(|c| at(&c.v, i).to_string()), sep); } j.send(b); j.finish(wait); st.old.push(j); cx.info(format!("saved {n} samples to {name}")); } }
    if rec && missing { st.err = Some("choose a file".into()); } else if rec {
        if st.log.is_none() { st.err = None; let j = Job::start(cx.e.file(&name)); let names: Vec<String> = s.ch.iter().map(|c| c.name.clone()).collect(); j.send(cells(std::iter::once("seconds".to_string()).chain(names.iter().cloned()), sep)); st.log = Some((j, names, 0.0, 0)); }
        // Columns stay as they were when recording began; a channel that disappears reads 0.
        let mut n = 0; if let Some((j, names, t, k)) = &mut st.log { j.send(cells(std::iter::once(format!("{t:.4}")).chain(names.iter().map(|n| s.val(n).filter(|v| v.is_finite()).unwrap_or(0.0).to_string())), sep)); *t += cx.e.dt as f64; *k += 1; n = *k; } cx.info(format!("recording: {n} lines"));
    } else if let Some((mut j, _, _, n)) = st.log.take() { j.finish(wait); st.old.push(j); cx.info(format!("recorded {n} lines to {name}")); }
    let mut e = None; let mut look = |j: &mut Job| { let done = j.done(); if let Ok(x) = j.err.lock() && x.is_some() { e = x.clone(); } !done }; st.old.retain_mut(&mut look); if let Some(l) = &mut st.log { look(&mut l.0); } if e.is_some() { st.err = e; } let err = st.err.clone(); cx.put(st); if let Some(e) = err { return Err(e); } Ok(Out::Signal(s))
}

pub fn register(v: &mut Vec<OpDef>) {
    let (d, c, k, f, r) = ("3D", "Channels", "Convert", "Files", "Project"); let o = |ty, grp, help, f: CookFn| def(S, ty, grp, help, f); const A: &str = "degrees radians turns quaternion"; const Q: &str = "radians degrees turns quaternion";
    v.extend([
        o("angle_signal", d, "Converts rotations between degrees, radians, turns and quaternions.", angle).ins(1, 1).always().menu("from", "From", A).menu("to", "To", Q).tog("continuous", "No jumps at half a turn", false),
        o("transform_signal", d, "Moves, turns and scales positions held in x, y, z channels. Input 2 adds a second transform.", transform).ins(1, 2).xf().menu("treat", "Channels are", "points directions").tog("inverse", "Undo instead", false),
        o("object_signal", d, "Position, rotation and distance of a 3D component, seen from another.", object).always().op("op", "Object").op("from", "Seen from (empty = world)").tog("pos", "Position", true).tog("rot", "Rotation", true).tog("size", "Scale", false).tog("dist", "Distance", true).tog("dir", "Direction", false).tog("bearing", "Angle off its view", false),
        o("inverse_kin", d, "Bends a chain of bones so that its end reaches a target. Bones point along Y.", inverse_kin).ins(0, 1).always().int("bones", "Bones", 2, 1, 32).f("length", "Bone length", 1.0, 0.01, 5.0).f("taper", "Next bone length", 1.0, 0.5, 1.5).vec("root", "Root", "xyz", &[0.0], -5.0, 5.0).vec("goal", "Target", "xyz", &[1.0, 1.0, 0.0], -5.0, 5.0).op("target", "Target object").vec("bend", "Bend towards", "xyz", &[0.0, 0.0, 1.0], -1.0, 1.0).menu("layout", "Output", "samples channels"),
        o("path_signal", d, "Positions and headings along a line of a mesh, for cameras and rows of objects.", path).ins(1, 1).takes(Family::Mesh).f("position", "Position", 0.0, 0.0, 1.0).int("count", "Places", 1, 1, 1000).f("span", "Spread over", 1.0, 0.0, 1.0).int("line", "Line", 0, 0, 100).tog("loop", "Loop", false).menu("face", "Forward axis", "-z x y z off"),
        o("scan_signal", k, "Traces the lines of a mesh as stereo sound, to draw it on an oscilloscope.", scan).ins(1, 1).takes(Family::Mesh).always().f("freq", "Drawings per second", 50.0, 1.0, 500.0).f("gain", "Gain", 0.5, 0.0, 1.0).tog("fit", "Fit to size", true).tog("depth", "Add depth", false),
        o("panel_signal", r, "The values of all buttons, sliders, knobs and pads in a panel.", panels).always().str("panels", "Panels", "*").tog("deep", "Look inside", true).tog("state", "Pressed state too", false),
        o("parameter_signal", r, "Parameters of other operators as channels. Menus give their position in the list.", parameters).always().no_follow().op("ops", "Operators").str("params", "Parameters", "*").menu("names", "Name channels", "parameter operator-parameter"),
        o("perform_signal", r, "Frame rate, frame time, memory and errors of the running project.", perform).always(),
        o("feedback_signal", c, "What another signal was one frame ago, to build loops. Input 1 is the start; input 2 restarts.", feedback).ins(0, 2).always().no_follow().op("target", "Target").pulse("reset", "Reset"),
        o("file_in_signal", f, "Reads channels from a table file: one column per channel, one line per sample.", file_in).always().file("file", "File").menu("names", "First line is names", "auto yes no").f("rate", "Samples per second (0 = timeline)", 0.0, 0.0, 240.0).pulse("reload", "Reload"),
        o("file_out_signal", f, "Saves a curve to a table file, or records live values line by line. Replaces the file.", file_out).ins(1, 1).active().file("file", "File").tog("record", "Record", false).pulse("save", "Save curve"),
    ]);
}
