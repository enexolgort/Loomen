//! Following hands: `hand_tracking` turns a camera picture into channels, `draw_hands` shows what was found.
use super::hand_finder::{Finder, Hand, POINTS, Photo};
use super::*;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

const HELP: &str = "Finds up to two hands in a camera picture, a film or a photo, and follows them. Everything happens on this computer: no picture is kept or sent anywhere.\n\nx and y are the middle of the palm. They go from -0.5 to 0.5 with 0 in the middle of the picture and y upwards, the same numbers that Center of a circle and Translate of a picture use. index_x, index_y, thumb_x and thumb_y are the fingertips. pinch is 1 when thumb and index finger touch, open is 0 for a fist and 1 for a flat hand. size is the length of the palm in picture heights and grows as the hand comes closer. angle is 0 with the fingers up and grows as the hand turns to the left. right is 1 for a right hand and 0 for a left hand. seen fades between 0 and 1. The second hand has the same names with a 2 at the end, such as x2.\n\nWithout a hand the last values stay. Before the first hand, an open hand in the middle is reported with seen at 0.";
pub(super) fn register(v: &mut Vec<OpDef>) {
    v.extend([
        def(Family::Signal, "hand_tracking", "Devices", HELP, hand_tracking).ins(0, 1).takes(I).gives(Family::Signal).always().int("hands", "Hands to look for", 1, 1, 2).tog("mirror", "Mirror (for a webcam)", false).f("smooth_", "Smoothing", 0.5, 0.0, 1.0).f("sure", "How sure to be", 0.5, 0.1, 0.95).menu("lost", "Without a hand", "stay go-to-middle").tog("points", "Add all 21 points", false),
        def(I, "draw_hands", "Generate", "Draws the hands that Hand tracking has found, on a clear background. Turn on 'Add all 21 points' there to see every finger. Lay it over the camera picture with Composite, and leave Mirror off so that both fit.", draw_hands).ins(1, 1).takes(Family::Signal).gives(I).f("line", "Line width", 0.008, 0.0, 0.05).f("dot", "Dot size", 0.014, 0.0, 0.1).color("first", "First hand", [1.0, 0.75, 0.4, 1.0]).color("second", "Second hand", [0.45, 0.8, 0.85, 1.0]).common(),
    ]);
}

// ----- steady when still, quick when moving -----
/// Low values of `amount` follow at once, high values calm more. Slow movements are averaged over a longer time than fast ones, so a hand
/// that is held still does not tremble and a hand that moves does not lag.
#[derive(Clone)] struct Calm { at: [[f32; 3]; POINTS], speed: [[f32; 3]; POINTS], from: [[f32; 3]; POINTS] }
/// How much of the way to go in `dt` seconds when changes faster than `hz` are smoothed away.
fn part(hz: f32, dt: f32) -> f32 { let x = std::f32::consts::TAU * hz * dt; x / (1.0 + x) }
impl Calm {
    fn new(p: &[[f32; 3]; POINTS]) -> Calm { Calm { at: *p, speed: [[0.0; 3]; POINTS], from: *p } }
    fn follow(&mut self, to: &[[f32; 3]; POINTS], amount: f32, dt: f32) {
        if dt <= 0.0 { return; } let amount = amount.clamp(0.0, 1.0); if amount <= 0.0 { *self = Calm::new(to); return; }
        let mut quick = [0.0; POINTS]; let k = part(1.5, dt);
        for i in 0..POINTS { for c in 0..3 { self.speed[i][c] += ((to[i][c] - self.from[i][c]) / dt - self.speed[i][c]) * k; } quick[i] = self.speed[i][0].hypot(self.speed[i][1]); } self.from = *to;
        let all = (0..2).map(|c| (self.speed.iter().map(|s| s[c]).sum::<f32>() / POINTS as f32).powi(2)).sum::<f32>().sqrt(); let (slow, gain) = (10.0 * 0.05f32.powf(amount), 14.0 * (1.0 - 0.6 * amount));
        for i in 0..POINTS { let k = part(slow + gain * quick[i].max(all), dt); for c in 0..3 { self.at[i][c] += (to[i][c] - self.at[i][c]) * k; } }
    }
}

// ----- one hand over time -----
/// An open hand in the middle, for the time before any hand was seen.
const REST: [[f32; 2]; POINTS] = [[0.0, -0.13], [-0.065, -0.1], [-0.115, -0.05], [-0.15, -0.005], [-0.18, 0.035], [-0.05, 0.05], [-0.065, 0.12], [-0.073, 0.165], [-0.08, 0.205], [0.0, 0.06], [0.0, 0.14], [0.0, 0.19], [0.0, 0.235], [0.042, 0.045], [0.052, 0.115], [0.058, 0.16], [0.063, 0.2], [0.08, 0.02], [0.103, 0.07], [0.117, 0.105], [0.13, 0.135]];
struct Shown { at: [[f32; 3]; POINTS], calm: Option<Calm>, /// What is left of the jump to a hand that came back somewhere else.
    gap: [[f32; 3]; POINTS], ever: bool, seen: f32, right: f32 }
impl Default for Shown { fn default() -> Self { Shown { at: REST.map(|p| [p[0] - 0.0144, p[1] - 0.009, 0.0]), calm: None, gap: [[0.0; 3]; POINTS], ever: false, seen: 0.0, right: 1.0 } } }
impl Shown {
    fn step(&mut self, hand: Option<&Hand>, amount: f32, home: bool, dt: f32) {
        self.seen = if hand.is_some() { (self.seen + dt / 0.15).min(1.0) } else { (self.seen - dt / 0.35).max(0.0) };
        let Some(h) = hand else { self.calm = None; if home && self.ever { let (m, _) = self.palm(); let k = 1.0 - (-dt / 0.7).exp(); for p in &mut self.at { p[0] -= m[0] * k; p[1] -= m[1] * k; } } return };
        self.right = h.right;
        match &mut self.calm { Some(c) => c.follow(&h.at, amount, dt), None => { self.calm = Some(Calm::new(&h.at)); for i in 0..POINTS { for c in 0..3 { self.gap[i][c] = if self.ever { self.at[i][c] - h.at[i][c] } else { 0.0 }; } } } }
        self.ever = true; let keep = (-dt / 0.08).exp(); let c = self.calm.as_ref().unwrap(); for i in 0..POINTS { for k in 0..3 { self.gap[i][k] *= keep; self.at[i][k] = c.at[i][k] + self.gap[i][k]; } }
    }
    fn far(&self, a: usize, b: usize) -> f32 { let (a, b) = (self.at[a], self.at[b]); ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() }
    /// Middle and size. Seen from the side a palm is narrow but still long, so the larger measure counts.
    fn palm(&self) -> ([f32; 2], f32) { let m = [0, 5, 9, 13, 17].iter().fold([0.0; 2], |a, i| [a[0] + self.at[*i][0] / 5.0, a[1] + self.at[*i][1] / 5.0]); (m, self.far(0, 9).max(self.far(5, 17) * 1.2)) }
    /// A bent finger is much shorter from root to tip than along its bones.
    fn open(&self) -> f32 { let s: f32 = [5, 9, 13, 17].iter().map(|r| self.far(*r, r + 3) / (self.far(*r, r + 1) + self.far(r + 1, r + 2) + self.far(r + 2, r + 3)).max(1e-6)).sum::<f32>() / 4.0; ((s - 0.45) / 0.5).clamp(0.0, 1.0) }
    fn channels(&self, o: &mut Vec<(String, f32)>, tail: &str, aspect: f32, mirror: bool, points: bool) {
        let fx = if mirror { -1.0 } else { 1.0 } / aspect.max(1e-3); let (m, size) = self.palm(); let up = [(self.at[9][0] - self.at[0][0]) * if mirror { -1.0 } else { 1.0 }, self.at[9][1] - self.at[0][1]];
        let pinch = ((0.65 - self.far(4, 8) / size.max(1e-6)) / 0.4).clamp(0.0, 1.0); let mut a = |n: &str, v: f32| o.push((format!("{n}{tail}"), if v.is_finite() { v } else { 0.0 }));
        a("seen", self.seen * self.seen * (3.0 - 2.0 * self.seen)); a("x", m[0] * fx); a("y", m[1]); a("index_x", self.at[8][0] * fx); a("index_y", self.at[8][1]); a("thumb_x", self.at[4][0] * fx); a("thumb_y", self.at[4][1]);
        a("pinch", pinch); a("open", self.open()); a("size", size); a("angle", (-up[0]).atan2(up[1]).to_degrees()); a("right", self.right);
        if points { for (i, p) in self.at.iter().enumerate() { let n = name(i); a(&format!("{n}_x"), p[0] * fx); a(&format!("{n}_y"), p[1]); } }
    }
}
/// `wrist`, then `thumb1` to `thumb4`, `index1` to `index4` and so on; 4 is the tip.
fn name(i: usize) -> String { if i == 0 { "wrist".into() } else { format!("{}{}", ["thumb", "index", "middle", "ring", "little"][(i - 1) / 4], (i - 1) % 4 + 1) } }

// ----- the operator -----
/// A picture on its way to the finder: first copied off the graphics card, then sent on.
struct Job { buf: wgpu::Buffer, ready: Receiver<bool>, size: (u32, u32), sent: bool }
struct Ask { im: Photo, most: usize, least: f32 }
type Reply = (Result<[Option<Hand>; 2], String>, f32);
struct Worker { to: Sender<Ask>, from: Receiver<Reply> }
#[derive(Default)] struct Tracking { worker: Option<Worker>, jobs: VecDeque<Job>, /// The last picture that was looked at, and how.
    last: (Vec<u8>, usize, f32), hands: [Option<Hand>; 2], shown: [Shown; 2], ms: f32, aspect: f32, looked: bool }
fn worker() -> Result<Worker, String> {
    let ((to, jobs), (done, from)) = (channel::<Ask>(), channel());
    std::thread::Builder::new().name("hand finder".into()).spawn(move || {
        let mut f = Finder::new(); while let Ok(a) = jobs.recv() { let at = std::time::Instant::now(); let r = f.as_mut().map(|f| f.find(&a.im, a.most, a.least)).map_err(|e| e.clone()); if done.send((r, at.elapsed().as_secs_f32() * 1000.0)).is_err() { return; } }
    }).map_err(|e| format!("could not start the hand finder: {e}"))?;
    Ok(Worker { to, from })
}
/// Pictures are looked at with at most this many pixels on the long side.
const LONG: u32 = 768;
/// Sends the picture off and collects what is ready. A frame never waits for this, except when rendering to a file, where the result is exact.
fn exchange(cx: &mut Cx, st: &mut Tracking, t: &Arc<Tex>, most: usize, least: f32) -> Result<(), String> {
    let exact = cx.e.offline; if st.worker.is_none() { st.worker = Some(worker()?); }
    if st.jobs.len() < 2 {
        let k = (t.w.max(t.h) as f32 / LONG as f32).max(1.0); let (w, h) = (((t.w as f32 / k).round() as u32).max(1), ((t.h as f32 / k).round() as u32).max(1)); let row = (w * 4).next_multiple_of(256);
        let s = pass(cx, "fn px_(uv: vec2f) -> vec4f { var c = vec3f(0.0); for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { c += clamp(t0(uv + vec2f(f32(x), f32(y)) * px() / 3.0).rgb, vec3f(0.0), vec3f(1.0)); } } return vec4f(c / 9.0, 1.0); }", &[], [Some(t), None, None, None, None], (w, h, TextureFormat::Rgba8Unorm), (0, 1), false)?;
        let g = &mut cx.e.gpu; let buf = g.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        g.enc().copy_texture_to_buffer(s.tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        g.flush(); let (tell, ready) = channel(); buf.map_async(wgpu::MapMode::Read, .., move |r| { let _ = tell.send(r.is_ok()); }); st.jobs.push_back(Job { buf, ready, size: (w, h), sent: false });
    }
    cx.e.gpu.device.poll(if exact { wgpu::PollType::wait_indefinitely() } else { wgpu::PollType::Poll }).map_err(|e| e.to_string())?;
    let Tracking { worker: Some(k), jobs, last, .. } = st else { return Err("the hand finder is not running".into()) }; let mut i = jobs.iter().filter(|j| j.sent).count();
    while let Some(j) = jobs.get_mut(i) {
        match j.ready.try_recv() { Ok(true) => {} Ok(false) => return Err("the graphics card did not hand over the picture".into()), Err(_) => break }
        let (w, h) = (j.size.0 as usize, j.size.1 as usize); let raw = j.buf.get_mapped_range(..).map_err(|e| format!("{e:?}"))?; let px: Vec<u8> = raw.chunks_exact((w * 4).next_multiple_of(256)).flat_map(|r| &r[..w * 4]).copied().collect(); drop(raw);
        // Cameras are often slower than the screen: a picture seen before brings nothing new.
        if last.0 == px && (last.1, last.2) == (most, least) { jobs.remove(i); continue; }
        *last = (px.clone(), most, least); k.to.send(Ask { im: Photo { w, h, px }, most, least }).map_err(|_| "the hand finder stopped")?; j.sent = true; i += 1;
    }
    while st.jobs.front().is_some_and(|j| j.sent) {
        let from = &st.worker.as_ref().ok_or("the hand finder is not running")?.from; let got = if exact { from.recv().map_err(|_| TryRecvError::Disconnected) } else { from.try_recv() };
        let (r, took) = match got { Ok(x) => x, Err(TryRecvError::Disconnected) => return Err("the hand finder stopped".into()), Err(TryRecvError::Empty) => break };
        let j = st.jobs.pop_front().unwrap(); st.hands = r?; st.aspect = j.size.0 as f32 / j.size.1 as f32; st.ms = if st.looked { st.ms * 0.9 + took * 0.1 } else { took }; st.looked = true;
    } Ok(())
}
fn hand_tracking(cx: &mut Cx) -> Res {
    let mut st: Box<Tracking> = cx.take(); let most = cx.i("hands").clamp(1, 2) as usize; let least = cx.f("sure").clamp(0.05, 0.99);
    match cx.img(0).cloned() {
        Some(t) => { if let Err(e) = exchange(cx, &mut st, &t, most, least) { *st = Tracking::default(); cx.put(st); return Err(e); }
            let n = st.hands.iter().take(most).flatten().count(); let sure = st.hands.iter().flatten().map(|h| h.sure).fold(0.0, f32::max); cx.info(if !st.looked { "looking for hands".into() } else { format!("{}\nlooking takes {:.0} ms per picture", match n { 0 => "no hand in sight".into(), 1 => format!("1 hand, {:.0}% sure", sure * 100.0), n => format!("{n} hands") }, st.ms) }); }
        // A camera that is off is no reason to stop everything that listens here.
        None => { st.hands = [None, None]; st.jobs.clear(); st.worker = None; st.last.0.clear(); cx.info("no picture: connect a camera that is turned on, a film or a photo".into()); }
    }
    let aspect = if st.aspect > 0.0 { st.aspect } else { 16.0 / 9.0 }; let (amount, home, mirror, points, dt) = (cx.f("smooth_"), cx.m("lost") == "go-to-middle", cx.b("mirror"), cx.b("points"), cx.e.dt); let mut o = vec![];
    let Tracking { hands, shown, .. } = &mut *st; for (i, (s, h)) in shown.iter_mut().zip(hands.iter()).take(most).enumerate() { s.step(h.as_ref(), amount, home, dt); s.channels(&mut o, if i == 0 { "" } else { "2" }, aspect, mirror, points); }
    cx.put(st); Ok(Out::Signal(Arc::new(Signal::single(cx.e.g.timeline.fps as f32, o))))
}

// ----- drawing -----
fn draw_hands(cx: &mut Cx) -> Res {
    let s = cx.sig(0).cloned().ok_or("connect Hand tracking")?; if s.val("index_x").is_none() { return Err("the input is not from Hand tracking".into()); }
    let mut v = vec![]; let names: Vec<String> = (0..2).flat_map(|h| (0..POINTS).flat_map(move |i| ["x", "y"].map(|c| format!("h{h}p{i}{c}_"))).chain([format!("h{h}seen_")])).collect();
    for tail in ["", "2"] {
        // Without all points, the palm stands in for them and only thumb and index finger are drawn.
        let get = |n: String| s.val(&format!("{n}{tail}")); for i in 0..POINTS { for c in ["x", "y"] { v.push(get(format!("{}_{c}", name(i))).or_else(|| match i { 4 => get(format!("thumb_{c}")), 8 => get(format!("index_{c}")), _ => None }).or_else(|| get(c.into())).unwrap_or(0.0)); } } v.push(get("seen".into()).unwrap_or(0.0));
    }
    let extra: Vec<(&str, f32)> = names.iter().map(|n| n.as_str()).zip(v).collect(); let list = |h: usize| (0..POINTS).map(|i| format!("vec2f(p.h{h}p{i}x_, p.h{h}p{i}y_)")).collect::<Vec<_>>().join(", ");
    let body = format!("fn hand_(q: vec2f, at: array<vec2f, 21>, seen: f32, c: vec4f) -> vec4f {{ if (seen <= 0.0) {{ return vec4f(0.0); }} var a = at; var d = 9.0; let k = vec2f(aspect(), 1.0);
  var from_ = array<i32, 21>(0, 1, 2, 3, 0, 5, 6, 7, 5, 9, 10, 11, 9, 13, 14, 15, 13, 0, 17, 18, 19); var to_ = array<i32, 21>(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 17, 18, 19, 20);
  for (var i = 0; i < 21; i++) {{ let s = a[from_[i]] * k; let e = a[to_[i]] * k - s; let o = q - s; if (p.line > 0.0) {{ d = min(d, length(o - e * clamp(dot(o, e) / max(dot(e, e), 1e-9), 0.0, 1.0)) - p.line * 0.5); }} if (p.dot > 0.0) {{ d = min(d, length(o) - p.dot * 0.5); d = min(d, length(q - a[to_[i]] * k) - p.dot * 0.5); }} }}
  let w = 0.75 / u.res.y; return vec4f(c.rgb, 1.0) * c.a * seen * (1.0 - smoothstep(-w, w, d)); }}
fn px_(uv: vec2f) -> vec4f {{ let q = (uv - 0.5) * vec2f(aspect(), 1.0); let a = hand_(q, array<vec2f, 21>({}), p.h0seen_, first_()); let b = hand_(q, array<vec2f, 21>({}), p.h1seen_, second_()); return a + b * (1.0 - a.a); }}", list(0), list(1));
    let d = target_size(cx); pass(cx, &body, &extra, [None; 5], d, (0, 1), true).map(Out::Image)
}

#[cfg(test)] mod tests;
