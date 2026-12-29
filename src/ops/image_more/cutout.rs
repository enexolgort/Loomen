//! Cutting things out of their background: against a learned empty view, or by recognising people.
//! Both find a rough outline first; `finish` then follows the real edges and takes the old background's colour out of them.
use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};
#[path = "net.rs"] pub(super) mod net;

const F16: TextureFormat = TextureFormat::Rgba16Float;
type Pic = Arc<Tex>;

pub(super) fn register(v: &mut Vec<OpDef>) {
    v.extend([
        def(I, "remove_background", "Key", "Cuts out whatever stands in front of a still background. Press Learn and step out of the view until it is done. Or connect a picture of the empty background to input 2.", remove_background).ins(1, 2).always().pulse("learn", "Learn background").pulse("forget", "Forget").f("wait", "Seconds to step out", 3.0, 0.0, 10.0).int("frames", "Frames to learn", 30, 1, 240).f("threshold", "Threshold", 0.1, 0.0, 1.0).f("edge", "Edge softness", 0.08, 0.0, 0.5).f("smooth_", "Smoothing", 5.0, 0.0, 40.0).f("shadows", "Ignore shadows", 0.4, 0.0, 1.0).f("adapt", "Follow light changes", 0.05, 0.0, 1.0).f("steady", "Steadiness", 0.5, 0.0, 1.0).menu("show", "Show", "cutout mask").tog("invert", "Keep background instead", false).common(),
        def(I, "person_cutout", "Key", "Cuts people out of a camera picture, a film or a photo. No empty view or green wall needed. It works on this computer and sends nothing anywhere.", person_cutout).ins(1, 1).always().f("grow", "Shrink or grow", 0.0, -1.0, 1.0).f("edge", "Edge softness", 0.08, 0.0, 0.5).f("smooth_", "Smoothing", 5.0, 0.0, 40.0).f("steady", "Steadiness", 0.5, 0.0, 1.0).menu("show", "Show", "cutout mask").tog("invert", "Keep background instead", false).common(),
    ]);
}

// ----- shared: from a rough outline to a clean cutout -----
/// What the last frame looked like, to calm flicker where nothing moves.
#[derive(Default)] struct Calm { shown: Option<Pic>, pic: Option<Pic> }
/// A copy of our own: cameras and films draw every new picture into the same texture.
fn snap(cx: &mut Cx, t: &Pic) -> Pic { let c = Arc::new(cx.e.gpu.texture(t.w, t.h, t.fmt)); cx.e.gpu.copy(t, &c); c }
/// The outline is worked out on a picture about 360 lines high.
fn small(t: &Tex) -> Dim { let k = (t.h.min(t.w) as f32 / 360.0).max(1.0); (((t.w as f32 / k).round() as u32).max(1), ((t.h as f32 / k).round() as u32).max(1), F16) }

/// Evens out a rough outline: noise is averaged along the shapes of the picture, then small holes are filled and specks removed.
fn tidy(cx: &mut Cx, t: &Pic, mut m: Pic) -> Img {
    if cx.f("smooth_") <= 0.0 { return Ok(m); }
    let d = small(t);
    for k in 0..4 { m = pass(cx, EVEN, &[], [Some(t), None, None, None, Some(&m)], d, (k, 4), false)?; }
    for k in 0..2 { m = pass(cx, SPECKS, &[], [None, None, None, None, Some(&m)], d, (k, 2), false)?; }
    Ok(m)
}
/// `back` is the known background with its brightness correction, if there is one.
fn finish(cx: &mut Cx, t: &Pic, m: &Pic, back: Option<(&Pic, &Pic)>, calm: &mut Calm) -> Res {
    let full = (t.w, t.h, F16); let known = back.is_some() as u8 as f32;
    let mut o = pass(cx, EDGES, &[("known_", known)], [Some(t), back.map(|b| &**b.0), Some(m), back.map(|b| &**b.1), None], full, (0, 1), false)?;
    let k = cx.f("steady").clamp(0.0, 1.0); let same = |a: &Option<Pic>| a.clone().filter(|a| (a.w, a.h) == (t.w, t.h));
    if k > 0.0 && let (Some(a), Some(b)) = (same(&calm.shown), same(&calm.pic)) {
        let k = (k * 0.92).powf((cx.e.dt * 60.0).clamp(0.1, 4.0)); o = pass(cx, STEADY, &[("keep_", k)], [Some(&o), Some(&a), Some(t), Some(&b), None], full, (0, 1), false)?;
    }
    (calm.shown, calm.pic) = if k > 0.0 { (Some(o.clone()), Some(snap(cx, t))) } else { (None, None) }; let d = target_size(cx);
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let q = t0(uv); let c = t1(uv); var k = q.a; if (p.invert > 0.5) { k = 1.0 - k; } if (p.show > 0.5) { return vec4f(k, k, k, 1.0); } if (p.invert > 0.5) { return c * k; } return vec4f(q.rgb, c.a) * k; }", &[], [Some(&o), Some(t), None, None, None], d, (0, 1), true).map(Out::Image)
}
/// Averages with neighbours of a similar colour, each pass reaching twice as far.
const EVEN: &str = "fn px_(uv: vec2f) -> vec4f { let c = t0(uv).rgb; let r = px() * exp2(u.pass_) * p.smooth_ / 5.0; var s = tp(uv).r; var w = 1.0; for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let o = vec2f(f32(x), f32(y)); if (x == 0 && y == 0) { continue; } let q = uv + o * r; let e = t0(q).rgb - c; let g = exp(-dot(o, o) * 0.35 - min(dot(e, e), 100.0) * 60.0); s += tp(q).r * g; w += g; } } return vec4f(s / w, 0.0, 0.0, 1.0); }";
/// A pixel is a hole when a short walk meets the shape in every direction, and a speck when it meets background in every direction.
const SPECKS: &str = "fn px_(uv: vec2f) -> vec4f { let v = tp(uv).r; let fill = u.pass_ < 0.5; if ((v > 0.5) == fill) { return vec4f(v, 0.0, 0.0, 1.0); } let far = p.smooth_ * 5.0 / 720.0; let one = vec2f(1.0 / aspect(), 1.0) * far;
  for (var i = 0; i < 8; i++) { let a = f32(i) * TAU / 8.0; let dir = vec2f(cos(a), sin(a)) * one; var met = false; for (var j = 1; j <= 10; j++) { let q = uv + dir * f32(j) / 10.0; if (any(q < vec2f(0.0)) || any(q > vec2f(1.0))) { met = !fill; break; } if ((tp(q).r > 0.5) == fill) { met = true; break; } } if (!met) { return vec4f(v, 0.0, 0.0, 1.0); } }
  return vec4f(select(0.0, 1.0, fill), 0.0, 0.0, 1.0); }";
/// Near the outline each pixel is explained as a mix of a colour from inside the shape and one from outside. The amount of the inside colour is
/// how solid the pixel is, and the outside colour is taken out of it. Gives the plain colour of the shape and that amount.
const EDGES: &str = "fn m(q: vec2f) -> f32 { return smoothstep(0.25, 0.75, t2(q).r); }
fn at(i: i32, n: f32) -> vec2f { let a = f32(i) * 2.39996; return vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / n); }
fn px_(uv: vec2f) -> vec4f {
  let c4 = t0(uv); let c = clamp(c4.rgb, vec3f(0.0), vec3f(8.0)); let one = vec2f(1.0 / aspect(), 1.0) / 720.0; let band = one * (3.0 + p.edge * 90.0); let own = m(uv);
  var lo = own; var hi = own; for (var i = 0; i < 12; i++) { let v = m(uv + at(i, 12.0) * band); lo = min(lo, v); hi = max(hi, v); }
  if (lo > 0.9) { return vec4f(c4.rgb, 1.0); } if (hi < 0.1) { return vec4f(c4.rgb, 0.0); }
  var fs = array<vec3f, 10>(); var bs = array<vec3f, 10>(); var nf = 0; var nb = 0; var soft = own; let turn = hash3(vec3f(floor(uv * u.res), 3.0)).x * TAU;
  let known = p.known_ > 0.5; if (known) { bs[0] = min(t1(uv).rgb * t3(vec2f(0.5)).rgb, vec3f(1.0)); nb = 1; }
  for (var i = 0; i < 40; i++) { let q = uv + rot(at(i, 40.0), turn) * band * 2.2; if (any(q < vec2f(0.0)) || any(q > vec2f(1.0))) { continue; } let v = m(q); if (i < 8) { soft += v; }
    if (v > 0.9 && nf < 10) { fs[nf] = clamp(t0(q).rgb, vec3f(0.0), vec3f(8.0)); nf++; } else if (v < 0.1 && nb < 10 && !known) { bs[nb] = clamp(t0(q).rgb, vec3f(0.0), vec3f(8.0)); nb++; } }
  soft /= 9.0; if (nf == 0) { return vec4f(c4.rgb, smoothstep(0.3, 0.9, soft)); } if (nb == 0) { return vec4f(c4.rgb, smoothstep(0.1, 0.7, soft)); }
  var sw = 0.02; var sa = soft * sw; var sf = c * sw; var sb = vec3f(0.0); var w0 = 1e-6;
  for (var i = 0; i < nf; i++) { for (var j = 0; j < nb; j++) { let d = fs[i] - bs[j]; let dd = dot(d, d); let a = clamp(dot(c - bs[j], d) / max(dd, 1e-5), 0.0, 1.0); let e = c - mix(bs[j], fs[i], a); let w = exp(-dot(e, e) * 400.0 - (a - soft) * (a - soft) * 2.5) * dd / (dd + 0.01); sw += w; sa += a * w; sf += fs[i] * w; sb += bs[j] * w; w0 += w; } }
  let a = clamp(sa / sw, 0.0, 1.0); let f = sf / sw; let b = sb / w0; let inside = (c - (1.0 - a) * b) / max(a, 0.05); let clean = clamp(inside, min(c, f), max(c, f));
  return vec4f(mix(f, clean, smoothstep(0.0, 0.3, a)), smoothstep(0.04, 0.96, a)); }";
/// Holds on to the last result where the picture stands still.
const STEADY: &str = "fn px_(uv: vec2f) -> vec4f { let n = t0(uv); let o = t1(uv); var e = vec3f(0.0); for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let q = uv + vec2f(f32(x), f32(y)) * 1.5 * px(); e += t2(q).rgb - t3(q).rgb; } } e = clamp(e / 9.0, vec3f(-1.0), vec3f(1.0)); let k = p.keep_ * exp(-dot(e, e) * 1200.0); return vec4f(n.rgb, mix(n.a, o.a, k)); }";

// ----- against a learned background -----
#[derive(Default)] struct Plate { back: Option<Pic>, seen: u32, learn: Option<f32>, forget: Option<f32>, left: u32, wait: f32, calm: Calm }
/// Difference from a learned empty background. Without one on input 2, *Learn* averages the next frames of the picture.
fn remove_background(cx: &mut Cx) -> Res {
    let t = input(cx)?; let clean = cx.img(1).cloned(); let mut st: Box<Plate> = cx.take(); let (full, one) = ((t.w, t.h, F16), (0, 1));
    let (learn, forget) = (cx.f("learn"), cx.f("forget"));
    if st.forget.replace(forget).is_some_and(|o| o != forget) || st.back.as_ref().is_some_and(|b| (b.w, b.h) != (t.w, t.h)) { *st = Plate { learn: st.learn, forget: st.forget, ..Default::default() }; }
    if st.learn.replace(learn).is_some_and(|o| o != learn) { st.left = cx.i("frames").clamp(1, 240) as u32; st.seen = 0; st.wait = cx.f("wait").clamp(0.0, 60.0); }
    let r = (|| {
        let waiting = st.left > 0 && st.wait > 0.0; if waiting { st.wait -= cx.e.dt; }
        if clean.is_none() && st.left > 0 && !waiting {
            // Red, green and blue hold the average, alpha how much a pixel flickers around it.
            let k = 1.0 / (st.seen + 1) as f32; let old = st.back.clone().filter(|_| st.seen > 0);
            st.back = Some(pass(cx, "fn px_(uv: vec2f) -> vec4f { let o = t1(uv); let c = clamp(t0(uv).rgb, vec3f(0.0), vec3f(8.0)); let d = c - o.rgb; if (p.part_ >= 1.0) { return vec4f(c, 0.0); } return vec4f(o.rgb + d * p.part_, (1.0 - p.part_) * (o.a + p.part_ * dot(d, d) / 3.0)); }", &[("part_", k)], [Some(&t), old.as_deref(), None, None, None], full, one, false)?); st.seen += 1; st.left -= 1; st.calm = Calm::default();
        }
        let Some(b) = clean.clone().or_else(|| st.back.clone()) else { cx.info(if waiting { format!("step out of the view: learning starts in {:.0} s", st.wait.max(0.0).ceil()) } else { "no background yet: press Learn and step out of the view".into() }); return Ok(Out::Image(t.clone())) };
        cx.info(if clean.is_some() { "background from input 2".into() } else if waiting { format!("step out of the view: learning starts in {:.0} s", st.wait.max(0.0).ceil()) } else if st.left > 0 { format!("learning: {} frames left", st.left) } else { "background learned".to_string() });
        // Cameras change brightness by themselves. Most of the picture is background, so the most common change is the camera's.
        let votes = pass(cx, &format!("{LIGHT}{VOTES}"), &[], [Some(&t), Some(&b), None, None, None], (64, 1, F16), one, false)?;
        let light = pass(cx, &format!("{LIGHT}{AGREED}"), &[], [Some(&t), Some(&b), Some(&votes), None, None], (1, 1, F16), one, false)?;
        let mut m = pass(cx, DIFFERENT, &[("flicker_", clean.is_none() as u8 as f32)], [Some(&t), Some(&b), None, Some(&light), None], small(&t), one, false)?;
        if clean.is_none() && st.left == 0 && cx.f("adapt") > 0.0 {
            // Follow slow changes in parts of the room, but only where nothing stands in front.
            let k = 1.0 - (-cx.e.dt * cx.f("adapt")).exp();
            st.back = Some(pass(cx, "fn px_(uv: vec2f) -> vec4f { let b = t1(uv); let g = max(t3(vec2f(0.5)).rgb, vec3f(0.1)); var far = 0.0; for (var i = 0; i < 9; i++) { far = max(far, t2(uv + vec2f(f32(i % 3) - 1.0, f32(i / 3) - 1.0) * 6.0 * px()).r); } return vec4f(mix(b.rgb, clamp(t0(uv).rgb, vec3f(0.0), vec3f(8.0)) / g, p.part_ * (1.0 - smoothstep(0.15, 0.35, far))), b.a); }", &[("part_", k)], [Some(&t), Some(&b), Some(&m), Some(&light), None], full, one, false)?);
        }
        m = tidy(cx, &t, m)?; finish(cx, &t, &m, Some((&b, &light)), &mut st.calm)
    })();
    cx.put(st); r
}
const LIGHT: &str = "fn spot(i: i32) -> vec2f { return (vec2f(f32(i % 32), f32(i / 32)) + 0.5) / vec2f(32.0, 18.0); }
fn mean0(q: vec2f) -> vec3f { let o = px0() * 1.5; return (t0(q + o).rgb + t0(q - o).rgb + t0(q + vec2f(o.x, -o.y)).rgb + t0(q + vec2f(-o.x, o.y)).rgb) * 0.25; }
fn mean1(q: vec2f) -> vec3f { let o = px0() * 1.5; return (t1(q + o).rgb + t1(q - o).rgb + t1(q + vec2f(o.x, -o.y)).rgb + t1(q + vec2f(-o.x, o.y)).rgb) * 0.25; }
fn px0() -> vec2f { return 1.0 / u.size[0].xy; }
fn usable(a: vec3f, b: vec3f) -> bool { return all(a < vec3f(0.96)) && all(b < vec3f(0.96)) && luma(a) > 0.03 && luma(b) > 0.05; }
";
/// How many spots of the picture agree with each of 64 changes in brightness, from 0.4 to 2.3 times.
const VOTES: &str = "fn px_(uv: vec2f) -> vec4f { let g = (uv.x - 0.5) * 2.4; var s = 0.0; var n = 1.0; for (var i = 0; i < 576; i++) { let a = mean0(spot(i)); let b = mean1(spot(i)); if (!usable(a, b)) { continue; } let e = (log2(luma(a) / luma(b)) - g) / 0.05; s += exp(-e * e); n += 1.0; } return vec4f(s / n * exp(-g * g * 0.3), 0.0, 0.0, 1.0); }";
const AGREED: &str = "fn px_(uv: vec2f) -> vec4f { var best = 0.0; var g = 0.0; for (var i = 0; i < 64; i++) { let x = (f32(i) + 0.5) / 64.0; let v = t2(vec2f(x, 0.5)).r; if (v > best) { best = v; g = (x - 0.5) * 2.4; } } if (best < 0.08) { return vec4f(1.0); }
  var s = vec3f(0.0); var w = 1e-6; for (var i = 0; i < 576; i++) { let a = mean0(spot(i)); let b = mean1(spot(i)); if (!usable(a, b)) { continue; } let e = (log2(luma(a) / luma(b)) - g) / 0.05; let k = exp(-e * e); s += clamp(a / max(b, vec3f(0.02)), vec3f(0.3), vec3f(3.0)) * k; w += k; } return vec4f(s / w, 1.0); }";
/// Distance from the background, where 0.5 is the threshold. A pixel that only got darker counts as a shadow.
const DIFFERENT: &str = "fn px_(uv: vec2f) -> vec4f { let g = t3(vec2f(0.5)).rgb; var c = vec3f(0.0); var b = vec3f(0.0); var lo = vec3f(9.0); var hi = vec3f(0.0); var f = 0.0;
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let q = uv + vec2f(f32(x), f32(y)) * px(); let w = f32((2 - abs(x)) * (2 - abs(y))) / 16.0; let k = t1(q); let r = clamp(k.rgb * g, vec3f(0.0), vec3f(1.0)); c += clamp(t0(q).rgb, vec3f(0.0), vec3f(1.0)) * w; b += r * w; lo = min(lo, r); hi = max(hi, r); f += k.a * w; } }
  let s = clamp(dot(c, b) / max(dot(b, b), 1e-4), 1.0 - 0.75 * p.shadows, 1.0); let far = length(c - s * b) * 1.3 + (1.0 - s) * length(b) * 0.15;
  let slack = 0.15 * length(hi - lo) + p.flicker_ * min(sqrt(max(f, 0.0)), 0.1); return vec4f(clamp((far - slack) / (2.0 * max(p.threshold, 1e-3)), 0.0, 1.0), 0.0, 0.0, 1.0); }";

// ----- by recognising people -----
/// A picture on its way to the network: first copied off the graphics card, then sent to the worker.
struct Job { pic: Pic, buf: wgpu::Buffer, ready: Receiver<bool>, sent: bool }
struct Worker { to: Sender<Vec<f32>>, from: Receiver<(Result<Vec<f32>, String>, f32)> }
#[derive(Default)] struct Person { wide: bool, worker: Option<Worker>, jobs: VecDeque<Job>, last: Vec<u8>, shown: Option<(Pic, Pic)>, vals: Vec<Value>, ms: f32, calm: Calm }
/// The networks live in the program; see assets/models. One is made for wide pictures, one for square and tall ones.
fn worker(wide: bool) -> Result<Worker, String> {
    let ((to, jobs), (done, from)) = (channel::<Vec<f32>>(), channel());
    std::thread::Builder::new().name("person cutout".into()).spawn(move || {
        let (file, (w, h)): (&[u8], _) = if wide { (include_bytes!("../../../assets/models/person_wide.onnx"), size(true)) } else { (include_bytes!("../../../assets/models/person_square.onnx"), size(false)) };
        let net = net::Net::load(file, w as usize, h as usize);
        while let Ok(rgb) = jobs.recv() { let at = std::time::Instant::now(); let r = net.as_ref().map(|n| n.run(rgb)).map_err(|e| e.clone()); if done.send((r, at.elapsed().as_secs_f32() * 1000.0)).is_err() { return; } }
    }).map_err(|e| format!("could not start the person finder: {e}"))?;
    Ok(Worker { to, from })
}
fn size(wide: bool) -> (u32, u32) { (256, if wide { 144 } else { 256 }) }
/// The network runs beside the drawing, so a frame never waits for it. Each outline is shown with the picture it was made from,
/// so the result is a frame or two late but always fits. Without a window (rendering to a file) it does wait, and is exact.
fn person_cutout(cx: &mut Cx) -> Res {
    let t = input(cx)?; let mut st: Box<Person> = cx.take(); let wide = t.w * 3 > t.h * 4; let (w, h) = size(wide); let exact = cx.e.offline;
    let r = (|| {
        if st.worker.is_none() || st.wide != wide { *st = Person { wide, worker: Some(worker(wide)?), ..Default::default() }; }
        if st.jobs.len() < 3 {
            let s = pass(cx, "fn px_(uv: vec2f) -> vec4f { var c = vec3f(0.0); for (var y = -2; y <= 2; y++) { for (var x = -2; x <= 2; x++) { c += clamp(t0(uv + vec2f(f32(x), f32(y)) * 0.2 * px()).rgb, vec3f(0.0), vec3f(1.0)); } } return vec4f(c / 25.0, 1.0); }", &[], [Some(&t), None, None, None, None], (w, h, TextureFormat::Rgba8Unorm), (0, 1), false)?;
            let g = &mut cx.e.gpu; let buf = g.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (w * h * 4) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            g.enc().copy_texture_to_buffer(s.tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None } }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
            g.flush(); let (tell, ready) = channel(); buf.map_async(wgpu::MapMode::Read, .., move |r| { let _ = tell.send(r.is_ok()); });
            st.jobs.push_back(Job { pic: snap(cx, &t), buf, ready, sent: false });
        }
        let mut news = false; let Person { worker: Some(k), jobs, last, shown, ms, .. } = &mut *st else { return Err("the person finder is not running".into()) };
        cx.e.gpu.device.poll(if exact { wgpu::PollType::wait_indefinitely() } else { wgpu::PollType::Poll }).map_err(|e| e.to_string())?;
        let mut i = jobs.iter().filter(|j| j.sent).count();
        while let Some(j) = jobs.get_mut(i) {
            match j.ready.try_recv() { Ok(true) => {} Ok(false) => return Err("the graphics card did not hand over the picture".into()), Err(_) => break }
            let px = j.buf.get_mapped_range(..).map_err(|e| format!("{e:?}"))?;
            // Cameras are often slower than the screen: a picture seen before needs no new outline.
            if last[..] == px[..] { drop(px); jobs.remove(i); continue; }
            *last = px.to_vec(); drop(px); let rgb = (0..3).flat_map(|c| last.chunks_exact(4).map(move |p| p[c] as f32 / 255.0)).collect(); k.to.send(rgb).map_err(|_| "the person finder stopped")?; j.sent = true; i += 1;
        }
        while jobs.front().is_some_and(|j| j.sent) {
            let got = if exact { k.from.recv().map_err(|_| true) } else { k.from.try_recv().map_err(|e| e == std::sync::mpsc::TryRecvError::Disconnected) };
            let (r, took) = match got { Ok(x) => x, Err(true) => return Err("the person finder stopped".into()), Err(false) => break };
            let v = r?; let px: Vec<[f32; 4]> = v.iter().map(|v| [*v, 0.0, 0.0, 1.0]).collect(); let m = cx.e.gpu.upload_f32(w, h, &px); *ms = if *ms > 0.0 { *ms * 0.9 + took * 0.1 } else { took }; news = true; *shown = Some((jobs.pop_front().unwrap().pic, Arc::new(m)));
        }
        let Some((pic, m)) = st.shown.clone() else { cx.info("looking for people".into()); let d = target_size(cx); return pass(cx, "fn px_(uv: vec2f) -> vec4f { return vec4f(0.0); }", &[], [None; 5], d, (0, 1), true).map(Out::Image) };
        cx.info(format!("finding people takes {:.0} ms per picture", st.ms));
        let vals = cx.vals.clone(); if !news && vals == st.vals && let Some(Out::Image(o)) = cx.e.rt.get(&cx.id).map(|r| r.out.clone()) { return Ok(Out::Image(o)); }
        if vals != st.vals { st.calm = Calm::default(); st.vals = vals; } let m = if cx.f("grow").abs() > 1e-3 { pass(cx, GROW, &[], [None, None, None, None, Some(&m)], small(&pic), (0, 1), false)? } else { m };
        let m = tidy(cx, &pic, m)?; finish(cx, &pic, &m, None, &mut st.calm)
    })();
    if r.is_err() { *st = Person::default(); }
    cx.put(st); r
}
/// The largest or smallest value within up to 40 of 720 lines.
const GROW: &str = "fn px_(uv: vec2f) -> vec4f { var v = tp(uv).r; let r = vec2f(1.0 / aspect(), 1.0) * abs(p.grow) * 40.0 / 720.0; for (var i = 0; i < 32; i++) { let a = f32(i) * 2.39996; let q = tp(uv + vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / 32.0) * r).r; if (p.grow > 0.0) { v = max(v, q); } else { v = min(v, q); } } return vec4f(v, 0.0, 0.0, 1.0); }";

#[cfg(test)]
mod tests {
    use super::super::tests::{add, eng, pixels, text};
    use crate::{data::{Out, Tex}, engine::*, graph::*};
    /// A room with a striped rug and a lamp, and someone in front of it. Value 0: where they stand. Value 1: brightness of the camera.
    /// Value 2: grain. Value 3: how dark a soft shadow lies beside them. `last` picks the output.
    const ROOM: &str = "
fn wall(q: vec2f) -> vec3f { var c = mix(vec3f(0.62, 0.57, 0.5), vec3f(0.42, 0.45, 0.5), q.x) + perlin(vec3f(q * 9.0, 1.0)) * 0.06; if (q.y < 0.22) { c = mix(vec3f(0.35, 0.22, 0.16), vec3f(0.6, 0.5, 0.4), step(0.5, fract(q.x * 14.0 + q.y * 3.0))); } if (length((q - vec2f(1.5, 0.75)) * vec2f(1.0, 0.7)) < 0.09) { c = vec3f(0.9, 0.85, 0.6); } return c; }
fn cover(d: f32) -> f32 { return clamp(0.5 - d * u.res.y / 2.5, 0.0, 1.0); }
fn who(q: vec2f) -> vec4f { let o = q - vec2f(p.value0, 0.0); let head = length((o - vec2f(0.0, 0.68)) * vec2f(1.15, 0.9)) - 0.12; let hair = length(o - vec2f(0.0, 0.74)) - 0.125; let body = max(length((o - vec2f(0.0, 0.1)) * vec2f(1.0, 0.62)) - 0.26, -1.0); let k = clamp(dot(o - vec2f(0.2, 0.3), vec2f(0.17, 0.3)) / 0.1189, 0.0, 1.0); let arm = length(o - vec2f(0.2, 0.3) - vec2f(0.17, 0.3) * k) - 0.035;
  let a = cover(min(min(head, hair), min(body, arm))); var c = vec3f(0.16, 0.25, 0.55) + 0.08 * step(0.5, fract(o.y * 16.0)); if (hair < 0.0) { c = vec3f(0.12, 0.08, 0.06); } if (head < 0.0 && o.y < 0.74) { c = vec3f(0.85, 0.62, 0.5); } if (arm < 0.0 && body > 0.0) { c = vec3f(0.8, 0.58, 0.47); } return vec4f(c, a); }
fn camera(uv: vec2f) -> vec4f { let q = uv * vec2f(aspect(), 1.0); let w = who(q); let s = 1.0 - p.value3 * smoothstep(0.14, -0.05, length((q - vec2f(p.value0 + 0.35, 0.35)) * vec2f(1.0, 0.6)) - 0.2); var c = mix(wall(q) * s, w.rgb, w.a) * p.value1; let n = hash3(vec3f(floor(uv * u.res), u.frame)) + hash3(vec3f(floor(uv * u.res) + 5000.0, u.frame)) - 1.0; c += n * p.value2 * 2.45; return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)), 1.0); }
fn truth(uv: vec2f) -> vec4f { let w = who(uv * vec2f(aspect(), 1.0)); return vec4f(w.rgb * p.value1 * w.a, w.a); }
";
    struct Room { e: Engine, cam: NodeId, truth: NodeId }
    impl Room {
        fn new(w: f64, h: f64) -> Room {
            let mut e = eng(); let mut make = |last: &str| { let n = add(&mut e, "shader", &[("resw", w), ("resh", h), ("value0", -3.0), ("value1", 1.0)], &[]); text(&mut e, n, "res", "custom"); e.g.nodes.get_mut(&n).unwrap().text = format!("{ROOM}fn image(uv: vec2f) -> vec4f {{ return {last}(uv); }} // {}", "u.time"); n };
            let (cam, truth) = (make("camera"), make("truth")); Room { e, cam, truth }
        }
        fn set(&mut self, k: &str, v: f64) { for n in [self.cam, self.truth] { self.e.g.nodes.get_mut(&n).unwrap().set(k, Value::Num(v)); } }
        /// Average error of the outline, share of clearly wrong pixels, and average colour error along the outline.
        fn score(&mut self, n: NodeId) -> [f32; 3] {
            let (a, b) = (pixels(&mut self.e, n), pixels(&mut self.e, self.truth)); let c = a.len() as f32; let (mut s, mut bad, mut col, mut edge) = (0.0, 0.0, 0.0, 0.0);
            for (a, b) in a.iter().zip(&b) { let d = (a[3] - b[3]).abs(); s += d / c; if d > 0.5 { bad += 1.0 / c; } if b[3] > 0.02 && b[3] < 0.98 { edge += 1.0; col += (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>() / 3.0; } }
            [s, bad, col / f32::max(edge, 1.0)]
        }
    }
        fn learned(r: &mut Room, set: &[(&str, f64)]) -> NodeId { let k = add(&mut r.e, "remove_background", &[("wait", 0.0)], &[r.cam]); for (n, v) in set { r.e.g.nodes.get_mut(&k).unwrap().set(n, Value::Num(*v)); } pixels(&mut r.e, k); r.e.pulse(k, "learn"); for _ in 0..31 { pixels(&mut r.e, k); } k }
    #[test] fn background_with_grain_light_and_shadow() {
        let mut r = Room::new(1280.0, 720.0); r.set("value2", 0.03); let k = learned(&mut r, &[]); let s = r.score(k); assert!(s[0] < 1e-4, "an empty room is cut away: {s:?}");
        r.set("value0", 0.8); for (light, shadow) in [(1.0, 0.0), (1.3, 0.0), (0.7, 0.0), (1.0, 0.35), (0.8, 0.35)] { r.set("value1", light); r.set("value3", shadow); for _ in 0..3 { pixels(&mut r.e, k); } let s = r.score(k); assert!(s[0] < 0.005 && s[1] < 0.001 && s[2] < 0.08, "light {light}, shadow {shadow}: {s:?}"); }
        // Somewhere else on the next frame: nothing stays behind.
        r.set("value0", 1.2); let s = r.score(k); assert!(s[1] < 0.002, "{s:?}");
    }
    #[test] fn steadiness_calms_the_outline() {
        let mut r = Room::new(640.0, 360.0); r.set("value2", 0.05); let mut flicker = |steady: f64| { r.set("value0", -3.0); let k = learned(&mut r, &[("steady", steady)]); r.set("value0", 0.8); for _ in 0..12 { pixels(&mut r.e, k); } let mut old = pixels(&mut r.e, k); let mut s = 0.0; for _ in 0..5 { let p = pixels(&mut r.e, k); s += p.iter().zip(&old).map(|(a, b)| (a[3] - b[3]).abs()).sum::<f32>(); old = p; } s };
        let (a, b) = (flicker(0.0), flicker(0.8)); assert!(b < a * 0.6, "{a} {b}");
    }
    #[test] fn learning_waits_for_you_to_leave() {
        let mut r = Room::new(64.0, 36.0); let k = add(&mut r.e, "remove_background", &[("wait", 0.5), ("frames", 2.0)], &[r.cam]); r.set("value0", 0.8); pixels(&mut r.e, k); r.e.pulse(k, "learn"); for _ in 0..20 { pixels(&mut r.e, k); } assert!(r.e.rt[&k].info.contains("step out"), "{}", r.e.rt[&k].info);
        r.set("value0", -3.0); for _ in 0..20 { pixels(&mut r.e, k); } assert_eq!(r.e.rt[&k].info, "background learned"); assert!(pixels(&mut r.e, k).iter().all(|p| p[3] < 0.01));
    }
    const REFERENCE: [(usize, usize, f32); 12] = [(110, 40, 1.00000), (20, 20, 0.00000), (212, 0, 0.26323), (82, 25, 0.67818), (144, 60, 0.15337), (90, 75, 0.78747), (70, 83, 0.85329), (58, 91, 0.28922), (138, 95, 0.77123), (50, 105, 0.17657), (152, 116, 0.43741), (24, 135, 0.16739)];
    const PHOTO: &[u8] = include_bytes!("../../../assets/models/test_person.jpg");
    fn photo() -> image::RgbaImage { image::load_from_memory(PHOTO).unwrap().to_rgba8() }
    /// Numbers from another program (tract) running the same network on the same picture.
    #[test] fn network_matches_a_reference() {
        let im = photo(); let rgb: Vec<f32> = (0..3).flat_map(|c| { let im = &im; (0..144 * 256).map(move |i| im.get_pixel(i % 256 * 2, i / 256 * 2)[c] as f32 / 255.0) }).collect();
        let v = super::net::Net::load(include_bytes!("../../../assets/models/person_wide.onnx"), 256, 144).unwrap().run(rgb); assert_eq!(v.len(), 256 * 144);
        for (x, y, want) in REFERENCE { let got = v[y * 256 + x]; assert!((got - want).abs() < 2e-3, "{x} {y}: {got} is not {want}"); }
        assert!(super::net::Net::load(&include_bytes!("../../../assets/models/person_square.onnx")[..90000], 256, 256).is_err()); assert!(super::net::Net::load(b"hello", 1, 1).is_err());
    }
    /// A source that draws every picture into the same texture, as the camera does.
    fn feed(e: &mut Engine, s: NodeId, t: &std::sync::Arc<Tex>, im: &image::RgbaImage) { e.gpu.upload(t, im.as_raw()); let r = e.rt.get_mut(&s).unwrap(); r.out = Out::Image(t.clone()); r.ver += 1; }
    fn source(e: &mut Engine) -> (NodeId, NodeId) { let s = add(e, "constant_image", &[], &[]); super::super::tests::look(e, s); (s, add(e, "null_image", &[], &[s])) }
    fn check(p: &[[f32; 4]], flip: bool) {
        let at = |x: usize, y: usize| p[y * 512 + if flip { 511 - x } else { x }][3];
        for (x, y) in [(220, 80), (220, 150), (200, 260), (300, 270)] { assert!(at(x, y) > 0.95, "inside {x} {y}: {}", at(x, y)); } for (x, y) in [(20, 20), (60, 120), (400, 40), (480, 200), (360, 120)] { assert!(at(x, y) < 0.05, "outside {x} {y}: {}", at(x, y)); }
    }
    #[test] fn finds_a_person_in_a_photo() {
        let mut e = eng(); let (s, n) = source(&mut e); let t = std::sync::Arc::new(e.gpu.texture(512, 288, wgpu::TextureFormat::Rgba8Unorm)); let im = photo(); let back = image::imageops::flip_horizontal(&im);
        feed(&mut e, s, &t, &im); let k = add(&mut e, "person_cutout", &[], &[n]); check(&pixels(&mut e, k), false);
        // The other way round on the very next frame.
        feed(&mut e, s, &t, &back); check(&pixels(&mut e, k), true); let a: f32 = pixels(&mut e, k).iter().map(|p| p[3]).sum();
        e.g.nodes.get_mut(&k).unwrap().set("grow", Value::Num(0.5)); let b: f32 = pixels(&mut e, k).iter().map(|p| p[3]).sum(); e.g.nodes.get_mut(&k).unwrap().set("grow", Value::Num(-0.5)); let c: f32 = pixels(&mut e, k).iter().map(|p| p[3]).sum(); assert!(b > a * 1.03 && c < a * 0.97, "{c} {a} {b}");
        e.g.nodes.get_mut(&k).unwrap().set("grow", Value::Num(0.0)); e.g.nodes.get_mut(&k).unwrap().set("invert", Value::Num(1.0)); text(&mut e, k, "show", "mask"); let p = pixels(&mut e, k); assert!(p[20 * 512 + 20][0] > 0.95 && p[150 * 512 + 291][0] < 0.05 && p[0][3] == 1.0);
    }
    /// With a window the frame does not wait: the outline arrives later, together with the picture it belongs to.
    #[test] fn live_cutouts_do_not_wait() {
        let mut e = eng(); e.offline = false; let (s, n) = source(&mut e); let t = std::sync::Arc::new(e.gpu.texture(512, 288, wgpu::TextureFormat::Rgba8Unorm)); let im = photo(); let back = image::imageops::flip_horizontal(&im);
        feed(&mut e, s, &t, &im); let k = add(&mut e, "person_cutout", &[], &[n]); assert!(pixels(&mut e, k).iter().all(|p| p[3] == 0.0), "nothing is shown before the first outline"); let clear = |p: &[[f32; 4]]| p.iter().all(|p| p[3] == 0.0);
        let mut seen = [false; 2]; for i in 0..400 { let p = pixels(&mut e, k); if !clear(&p) { let flip = p[80 * 512 + 100][3] < 0.5 && p[80 * 512 + 291][3] > 0.95 && p[80 * 512 + 200][3] < 0.05; check(&p, flip); seen[flip as usize] = true; } if seen[0] && i % 2 == 0 { feed(&mut e, s, &t, &back); } if seen == [true; 2] { return; } std::thread::sleep(std::time::Duration::from_millis(10)); } panic!("{seen:?} {:?}", e.error(k));
    }
}
