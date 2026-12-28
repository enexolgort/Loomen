//! Image operators that work on the processor: blob tracking, spectrum, scripts and network video.
use super::*;
use crate::engine::HostCx;
use crate::py::V;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

fn finite(v: f32) -> f32 { if v.is_finite() { v.clamp(-1e6, 1e6) } else { 0.0 } }

// ----- blobs -----
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Blob { id: u32, u: f32, v: f32, w: f32, h: f32, area: f32 }
#[derive(Default)] struct Blobs { now: Vec<Blob>, lost: Vec<(Blob, u32)>, next: u32 }
/// Connected areas (touching sides or corners) of a mask, largest first. Rows run top to bottom.
fn find_blobs(mask: &mut [bool], w: usize, h: usize, min_area: f32) -> Vec<Blob> {
    let mut out = vec![]; let mut stack = vec![];
    for s in 0..mask.len() {
        if !mask[s] { continue; }
        mask[s] = false; stack.push(s);
        let (mut n, mut x0, mut x1, mut y0, mut y1) = (0usize, w, 0, h, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w); n += 1; x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y);
            for b in y.saturating_sub(1)..(y + 2).min(h) { for a in x.saturating_sub(1)..(x + 2).min(w) { let j = b * w + a; if mask[j] { mask[j] = false; stack.push(j); } } }
        }
        let area = n as f32 / (w * h) as f32; if area < min_area { continue; }
        out.push(Blob { id: 0, u: (x0 + x1 + 1) as f32 * 0.5 / w as f32, v: 1.0 - (y0 + y1 + 1) as f32 * 0.5 / h as f32, w: (x1 + 1 - x0) as f32 / w as f32, h: (y1 + 1 - y0) as f32 / h as f32, area });
    }
    out.sort_by(|a, b| b.area.total_cmp(&a.area)); out
}
impl Blobs {
    /// Give each blob the number of the nearest one seen before; unmatched ones get a new number.
    fn track(&mut self, mut found: Vec<Blob>, reach: f32, keep: u32) {
        let mut old: Vec<(Blob, u32)> = self.now.iter().map(|b| (*b, 0)).chain(self.lost.iter().copied()).collect();
        let mut pairs: Vec<(f32, usize, usize)> = found.iter().enumerate().flat_map(|(i, f)| old.iter().enumerate().map(move |(j, o)| ((f.u - o.0.u).hypot(f.v - o.0.v), i, j))).filter(|p| p.0 <= reach).collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = vec![false; old.len()];
        for (_, i, j) in pairs { if found[i].id == 0 && !used[j] { found[i].id = old[j].0.id; used[j] = true; } }
        for f in found.iter_mut().filter(|f| f.id == 0) { self.next += 1; f.id = self.next; }
        let mut k = 0; old.retain(|_| { k += 1; !used[k - 1] });
        self.lost = old.into_iter().map(|(b, a)| (b, a + 1)).filter(|o| o.1 <= keep).take(256).collect(); self.now = found;
    }
}
fn blob_track(cx: &mut Cx) -> Res {
    let t = input(cx)?; let w = (cx.i("detail").clamp(16, 640) as u32).min(t.w); let h = ((w as f32 * t.h as f32 / t.w as f32).round() as u32).clamp(1, 1024);
    let small = pass(cx, "fn px_(uv: vec2f) -> vec4f { var s = vec4f(0.0); for (var y = 0; y < 4; y++) { for (var x = 0; x < 4; x++) { s += t0(uv + (vec2f(f32(x), f32(y)) - 1.5) * 0.25 * px()); } } s /= 16.0; var v = luma(s.rgb); if (p.channel > 0.5) { v = s[i32(p.channel) - 1]; } let k = (v >= p.level) != (p.invert > 0.5); return vec4f(vec3f(f32(k)), 1.0); }", &[], [Some(&t), None, None, None, None], (w, h, TextureFormat::Rgba8Unorm), (0, 1), false)?;
    let mut mask: Vec<bool> = cx.e.gpu.read(&small)?.iter().map(|p| p[0] > 0.5).collect();
    let mut found = find_blobs(&mut mask, w as usize, h as usize, cx.f("smallest").max(0.0)); let big = cx.f("largest"); found.retain(|b| b.area <= big);
    found.truncate(cx.i("most").clamp(1, 64) as usize);
    let mut st: Box<Blobs> = cx.take(); st.track(found, cx.f("reach").max(0.0), cx.i("patience").clamp(0, 600) as u32);
    let px: Vec<[f32; 4]> = if st.now.is_empty() { vec![[-9.0, -9.0, 0.0, 0.0]] } else { st.now.iter().map(|b| [b.u, b.v, b.w, b.h]).collect() };
    let n = st.now.len(); cx.put(st); cx.info(format!("{n} blobs"));
    let boxes = cx.e.gpu.upload_f32(px.len() as u32, 1, &px); let d = target_size(cx);
    pass(cx, "fn px_(uv: vec2f) -> vec4f { let n = i32(textureDimensions(in1).x); var e = 0.0; for (var i = 0; i < n; i++) { let b = textureLoad(in1, vec2i(i, 0), 0); let q = (abs(uv - b.xy) - b.zw * 0.5) * u.res; let k = max(q.x, q.y); if (abs(k) <= p.width * 0.5 && b.z > 0.0) { e = 1.0; } if (p.cross > 0.5 && b.z > 0.0) { let c = abs(uv - b.xy) * u.res; if (min(c.x, c.y) <= p.width * 0.5 && max(c.x, c.y) < 8.0) { e = 1.0; } } } let c = pre(box_()) * e; return c + t0(uv) * p.keep * (1.0 - c.a); }", &[], [Some(&t), Some(&boxes), None, None, None], d, (0, 1), true).map(Out::Image)
}
fn blobs_data(cx: &mut Cx) -> Res {
    let t = cx.target("blobs").ok_or("choose a Blob track operator")?;
    if cx.e.g.get(t).is_none_or(|n| n.ty.ty != "blob_track") { return Err(format!("'{}' is not a Blob track operator", cx.s("blobs"))); }
    cx.e.output(t, 0);
    if let Some(e) = cx.e.error(t) { return Err(format!("blob track: {e}")); }
    let mut rows: Vec<Vec<String>> = vec![["id", "u", "v", "width", "height", "area"].map(String::from).to_vec()];
    if let Some(b) = cx.e.rt.get(&t).and_then(|r| r.state.as_ref()).and_then(|s| s.downcast_ref::<Blobs>()) { rows.extend(b.now.iter().map(|b| [b.id as f32, b.u, b.v, b.w, b.h, b.area].iter().map(|v| crate::graph::fmt_num((*v as f64 * 1e5).round() / 1e5)).collect())); }
    Ok(Out::Data(Arc::new(Table::from_rows(rows))))
}

// ----- spectrum -----
type C32 = rustfft::num_complex::Complex<f32>;
fn fft2(px: &mut [C32], w: usize, h: usize, inverse: bool) {
    let mut p = rustfft::FftPlanner::new(); let mut go = |v: &mut [C32], n: usize| if inverse { p.plan_fft_inverse(n) } else { p.plan_fft_forward(n) }.process(v);
    go(px, w);
    let mut t: Vec<C32> = (0..w * h).map(|i| px[(i % h) * w + i / h]).collect(); go(&mut t, h);
    for (i, v) in t.into_iter().enumerate() { px[(i % h) * w + i / h] = v; }
}
fn spectrum(cx: &mut Cx) -> Res {
    let t = input(cx)?; let inv = cx.m("mode") == "inverse"; let most = cx.i("size").clamp(8, 1024) as u32;
    let k = (most as f32 / t.w.max(t.h) as f32).min(1.0);
    let (w, h) = (((t.w as f32 * k).round() as u32).max(1), ((t.h as f32 * k).round() as u32).max(1));
    if inv && k < 1.0 { return Err(format!("the spectrum is {} x {}; raise Largest side to at least {}", t.w, t.h, t.w.max(t.h))); }
    let src = if (w, h) == (t.w, t.h) { t } else { pass(cx, "fn px_(uv: vec2f) -> vec4f { var s = vec4f(0.0); for (var i = 0; i < 16; i++) { s += t0(uv + (vec2f(f32(i % 4), f32(i / 4)) - 1.5) * 0.25 * px()); } return s / 16.0; }", &[], [Some(&t), None, None, None, None], (w, h, TextureFormat::Rgba32Float), (0, 1), false)? };
    let px = cx.e.gpu.read(&src)?; let (w, h) = (w as usize, h as usize);
    // Zero frequency sits in the middle of the picture.
    let mid = |i: usize, back: bool| { let (x, y) = (i % w, i / w); let (a, b) = if back { (w - w / 2, h - h / 2) } else { (w / 2, h / 2) }; (y + b) % h * w + (x + a) % w };
    let mut c: Vec<C32> = if inv { let mut c = vec![C32::default(); w * h]; for (i, p) in px.iter().enumerate() { c[mid(i, true)] = C32::new(finite(p[0]), finite(p[1])); } c } else { px.iter().map(|p| C32::new(finite(p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722), 0.0)).collect() };
    fft2(&mut c, w, h, inv);
    let mut out = vec![[0.0, 0.0, 0.0, 1.0]; w * h]; let n = 1.0 / (w * h) as f32; let gain = cx.f("gain").max(0.0); let view = cx.m("mode") == "view";
    for (i, v) in c.iter().enumerate() {
        if inv { out[i] = [v.re, v.re, v.re, 1.0]; continue; }
        let v = v * n; let o = &mut out[mid(i, false)];
        *o = if view { let m = (1.0 + v.norm() * gain * 1000.0).ln() / 6.9; [m, m, m, 1.0] } else { [v.re, v.im, 0.0, 1.0] };
    }
    Ok(Out::Image(Arc::new(cx.e.gpu.upload_f32(w as u32, h as u32, &out))))
}

// ----- scripts -----
pub const SCRIPT: &str = "# Return the picture as a list of rows, top row first.
# A pixel is a brightness, or (red, green, blue), or (red, green, blue, alpha).
# inputs holds the connected operators, for example inputs[0].sample(u=0.5, v=0.5)

def cook(inputs):
    size = 24
    rows = []
    for y in range(size):
        row = []
        for x in range(size):
            row.append((x / size, y / size, 0.5 + 0.5 * math.sin(absTime.seconds)))
        rows.append(row)
    return rows
";
fn script_image(cx: &mut Cx) -> Res {
    let id = cx.id; let ins: Vec<V> = cx.e.wires(id).into_iter().map(|w| w.map_or(V::None, |w| V::Obj("op", w.node, "".into()))).collect();
    let v = cx.e.callback(id, "cook", &[crate::py::list(ins)])?.ok_or("define: def cook(inputs): ...")?;
    let list = |v: &V| match v { V::List(l) => Some(l.borrow().clone()), V::Tuple(t) => Some(t.to_vec()), _ => None };
    let rows = list(&v).filter(|r| !r.is_empty()).ok_or("cook must return a list of rows")?;
    let mut host = HostCx { e: cx.e, me: id }; let mut all = vec![]; let mut w = 0;
    if rows.len() > 1024 { return Err("the picture is taller than 1024 pixels".into()); }
    for (y, r) in rows.iter().enumerate() {
        let r = list(r).ok_or_else(|| format!("row {y} is not a list"))?; if r.len() > 1024 { return Err("the picture is wider than 1024 pixels".into()); }
        let mut line = Vec::with_capacity(r.len());
        for (x, p) in r.iter().enumerate() {
            let mut n = |v: &V| host.to_num(v).map(|v| finite(v as f32)).map_err(|e| format!("row {y}, pixel {x}: {e}"));
            line.push(match list(p) {
                None => { let k = n(p)?; [k, k, k, 1.0] }
                Some(c) if c.len() == 3 || c.len() == 4 => { let a = if c.len() == 4 { n(&c[3])? } else { 1.0 }; [n(&c[0])? * a, n(&c[1])? * a, n(&c[2])? * a, a] }
                Some(c) => return Err(format!("row {y}, pixel {x}: expected 3 or 4 values, got {}", c.len())),
            });
        }
        w = w.max(line.len()); all.push(line);
    }
    if w == 0 { return Err("the rows are empty".into()); }
    let px: Vec<[f32; 4]> = all.iter().flat_map(|l| (0..w).map(|x| l.get(x).copied().unwrap_or([0.0; 4]))).collect();
    Ok(Out::Image(Arc::new(cx.e.gpu.upload_f32(w as u32, all.len() as u32, &px))))
}

// ----- network video -----
type Note = Arc<Mutex<String>>;
fn note(n: &Note, s: String) { if let Ok(mut n) = n.lock() { *n = s; } }
fn stream_url(s: &str) -> Result<String, String> {
    let s = s.trim(); if s.is_empty() { return Err("type a stream address, for example srt://192.168.1.20:9000".into()); }
    let k = s.split_once("://").map(|k| k.0.to_lowercase()).unwrap_or_default();
    if !matches!(k.as_str(), "rtsp" | "rtsps" | "rtmp" | "rtmps" | "srt" | "udp" | "tcp" | "rtp" | "http" | "https") { return Err("the address must start with rtsp://, rtmp://, srt://, udp://, tcp://, rtp://, http:// or https://".into()); }
    if s.chars().any(|c| c.is_control()) { return Err("the address contains unusable characters".into()); }
    Ok(s.into())
}
fn spawn(c: &mut Command) -> Result<Child, String> { c.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "ffmpeg is not installed".into() } else { format!("ffmpeg: {e}") }) }
/// Remember ffmpeg's newest message.
fn listen(c: &mut Child) -> Note { let n: Note = Default::default(); let k = n.clone(); if let Some(e) = c.stderr.take() { std::thread::spawn(move || { let r = std::io::BufReader::new(e); for l in std::io::BufRead::lines(r).map_while(Result::ok) { if !l.trim().is_empty() { note(&k, l.trim().chars().take(300).collect()); } } }); } n }
struct StreamIn { child: Child, slot: Arc<Mutex<Option<Vec<u8>>>>, said: Note, w: u32, h: u32 }
impl Drop for StreamIn { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }
impl StreamIn {
    fn open(url: &str, w: u32, h: u32) -> Result<StreamIn, String> {
        let mut c = Command::new("ffmpeg"); c.args(["-v", "error", "-nostdin", "-fflags", "nobuffer", "-flags", "low_delay"]);
        if url.starts_with("rtsp") { c.args(["-rtsp_transport", "tcp"]); }
        c.args(["-i", url, "-map", "0:v:0", "-vf", &format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"), "-f", "rawvideo", "-pix_fmt", "rgb0", "-"]);
        let mut child = spawn(c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
        let said = listen(&mut child); let mut out = child.stdout.take().ok_or("ffmpeg gave no picture")?;
        let slot: Arc<Mutex<Option<Vec<u8>>>> = Default::default(); let k = slot.clone(); let n = w as usize * h as usize * 4;
        std::thread::spawn(move || loop { let mut b = vec![0u8; n]; if out.read_exact(&mut b).is_err() { break; } for p in b.chunks_exact_mut(4) { p[3] = 255; } if let Ok(mut s) = k.lock() { *s = Some(b); } });
        Ok(StreamIn { child, slot, said, w, h })
    }
}
#[derive(Default)] struct Watch { key: String, s: Option<StreamIn>, tex: Option<Arc<Tex>>, retry: Option<Instant>, why: String }
fn stream_in(cx: &mut Cx) -> Res {
    if !cx.b("on") { cx.put(Box::new(Watch::default())); return Err("the stream is off (turn on 'Active')".into()); }
    let url = stream_url(&cx.s("url"))?; let (w, h, _) = target_size(cx); let (w, h) = (w.min(4096), h.min(4096));
    let mut st: Box<Watch> = cx.take(); let key = format!("{url}|{w}|{h}|{}", cx.f("reconnect"));
    if st.key != key { *st = Watch { key, ..Default::default() }; }
    if let Some(s) = &mut st.s && let Ok(Some(_)) = s.child.try_wait() { let m = s.said.lock().map(|m| m.clone()).unwrap_or_default(); st.why = if m.is_empty() { "the stream ended".into() } else { m }; st.s = None; st.retry = Some(Instant::now() + Duration::from_secs(2)); }
    if st.s.is_none() && st.retry.is_none_or(|t| Instant::now() >= t) { match StreamIn::open(&url, w, h) { Ok(s) => st.s = Some(s), Err(e) => { st.why = e; st.retry = Some(Instant::now() + Duration::from_secs(5)); } } }
    let new = st.s.as_ref().and_then(|s| Some((s.slot.lock().ok()?.take()?, s.w, s.h)));
    if let Some((px, w, h)) = new { let t = match st.tex.take() { Some(t) if Arc::strong_count(&t) <= 2 && (t.w, t.h) == (w, h) => t, _ => Arc::new(cx.e.gpu.texture(w, h, TextureFormat::Rgba8Unorm)) }; cx.e.gpu.upload(&t, &px); st.tex = Some(t); st.why.clear(); }
    cx.info(if st.tex.is_some() && st.why.is_empty() { format!("receiving {w} x {h}") } else { "connecting".into() });
    let r = if !st.why.is_empty() { Err(format!("{} (trying again)", st.why)) } else { st.tex.clone().map(Out::Image).ok_or_else(|| "waiting for the stream".into()) };
    cx.put(st); r
}
struct StreamOut { tx: Option<SyncSender<Vec<u8>>>, said: Note, done: Receiver<()>, kill: Arc<Mutex<Child>>, w: u32, h: u32, acc: f64, sent: u64, dropped: u64 }
impl Drop for StreamOut { fn drop(&mut self) { self.tx = None; if self.done.recv_timeout(Duration::from_millis(300)).is_err() && let Ok(mut c) = self.kill.lock() { let _ = c.kill(); let _ = c.wait(); } } }
impl StreamOut {
    fn open(url: &str, w: u32, h: u32, fps: f32, kbps: i32) -> Result<StreamOut, String> {
        let fmt = match url.split(':').next().unwrap_or("").to_lowercase().as_str() { "rtsp" | "rtsps" => "rtsp", "rtmp" | "rtmps" => "flv", "rtp" => "rtp_mpegts", "http" | "https" | "srt" | "udp" | "tcp" => "mpegts", _ => return Err("this kind of address cannot be sent to".into()) };
        let g = (fps.round() as i32).max(1).to_string(); let rate = format!("{kbps}k");
        let mut c = Command::new("ffmpeg"); c.args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &format!("{fps}"), "-i", "-", "-an", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-pix_fmt", "yuv420p", "-g", &g, "-b:v", &rate, "-maxrate", &rate, "-bufsize", &rate, "-f", fmt, url]);
        let mut child = spawn(c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()))?;
        let said = listen(&mut child); let mut pipe = child.stdin.take().ok_or("ffmpeg takes no input")?; let kill = Arc::new(Mutex::new(child)); let k = kill.clone();
        let (tx, rx) = sync_channel::<Vec<u8>>(2); let (dtx, done) = sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(b) = rx.recv() { if pipe.write_all(&b).is_err() { break; } }
            drop(pipe); drop(rx);
            // Let ffmpeg close the stream properly without holding the lock for long.
            for _ in 0..50 { if k.lock().is_ok_and(|mut c| !matches!(c.try_wait(), Ok(None))) { break; } std::thread::sleep(Duration::from_millis(20)); }
            let _ = dtx.send(());
        });
        Ok(StreamOut { tx: Some(tx), said, done, kill, w, h, acc: 1.0, sent: 0, dropped: 0 })
    }
    fn send(&mut self, px: Vec<u8>) -> Result<(), String> { match self.tx.as_ref().map(|t| t.try_send(px)) { Some(Ok(())) => { self.sent += 1; Ok(()) } Some(Err(TrySendError::Full(_))) => { self.dropped += 1; Ok(()) } _ => { std::thread::sleep(Duration::from_millis(5)); let m = self.said.lock().map(|m| m.clone()).unwrap_or_default(); Err(if m.is_empty() { "the connection closed".into() } else { m }) } } }
}
#[derive(Default)] struct Cast { key: String, s: Option<StreamOut>, err: Option<(String, Instant)> }
fn stream_out(cx: &mut Cx) -> Res {
    let t = input(cx)?;
    if !cx.b("on") { cx.put(Box::new(Cast::default())); cx.info("off".into()); return Ok(Out::Image(t)); }
    let url = stream_url(&cx.s("url"))?; let fps = cx.f("fps").clamp(1.0, 120.0); let rate = cx.i("rate").clamp(50, 100_000);
    let mut st: Box<Cast> = cx.take(); let key = format!("{url}|{}|{}|{fps}|{rate}", t.w, t.h);
    if st.key != key { *st = Cast { key, ..Default::default() }; }
    if st.s.is_none() && st.err.as_ref().is_none_or(|e| e.1.elapsed() > Duration::from_secs(3)) { match StreamOut::open(&url, t.w, t.h, fps, rate) { Ok(s) => { st.s = Some(s); st.err = None; } Err(e) => st.err = Some((e, Instant::now())) } }
    if let Some(s) = &mut st.s {
        s.acc = (s.acc + cx.e.dt.max(0.0) as f64 * fps as f64).min(4.0);
        // Pictures are laid over black: video has no transparency.
        if s.acc >= 1.0 { let n = s.acc.floor(); s.acc -= n; let (w, h) = (s.w, s.h); let px: Vec<u8> = cx.e.gpu.read(&t)?.iter().flat_map(|c| [c[0], c[1], c[2], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect(); debug_assert_eq!(px.len(), (w * h * 4) as usize);
            for _ in 0..n as u32 { if let Err(e) = s.send(px.clone()) { st.err = Some((e, Instant::now())); break; } } }
        let (a, b) = (s.sent, s.dropped); cx.info(format!("sent {a} frames, skipped {b}"));
        if st.err.is_some() { st.s = None; }
    }
    let e = st.err.as_ref().map(|e| format!("{} (trying again)", e.0)); cx.put(st); e.map_or(Ok(Out::Image(t)), Err)
}

pub fn register(v: &mut Vec<OpDef>) {
    let (g, k, s) = ("Generate", "Key", "Source & Output");
    v.extend([
        def(I, "blob_track", k, "Finds bright areas, follows them from frame to frame and draws a box around each. Blobs data lists them.", blob_track).ins(1, 1).menu("channel", "Detect in", "luminance red green blue alpha").f("level", "Threshold", 0.5, 0.0, 1.0).tog("invert", "Find dark areas", false).f("smallest", "Smallest area", 0.001, 0.0, 0.1).f("largest", "Largest area", 1.0, 0.0, 1.0).int("most", "Most blobs", 16, 1, 64).int("detail", "Search width", 160, 16, 640).f("reach", "Follow distance", 0.15, 0.0, 1.0).int("patience", "Frames remembered", 10, 0, 120).page("Look").color("box", "Box", [0.2, 1.0, 0.6, 1.0]).f("width", "Line width", 2.0, 0.0, 10.0).tog("cross", "Mark the middle", true).f("keep", "Keep source", 1.0, 0.0, 1.0).common(),
        def(Family::Data, "blobs_data", "Convert", "Lists what a Blob track operator found: number, position, size and area, from 0 to 1.", blobs_data).op("blobs", "Blob track"),
        def(I, "spectrum_image", "Adjust", "Splits a picture into waves (2D Fourier transform), and rebuilds it.", spectrum).ins(1, 1).menu("mode", "Mode", "view complex inverse").int("size", "Largest side", 256, 8, 1024).f("gain", "View gain", 1.0, 0.0, 20.0),
        def(I, "script_image", g, "Builds a small picture with a script, pixel by pixel.", script_image).ins(0, 4).always().text(SCRIPT),
        def(I, "stream_in", s, "Receives live video from the network (RTSP, RTMP, SRT, UDP, HTTP) through ffmpeg.", stream_in).always().tog("on", "Active", false).str("url", "Address", "").pulse("reconnect", "Reconnect").common(),
        def(I, "stream_out", s, "Sends the picture as live H.264 video over the network through ffmpeg.", stream_out).ins(1, 1).active().tog("on", "Active", false).str("url", "Address", "").f("fps", "Frame rate", 30.0, 1.0, 60.0).int("rate", "Kilobits per second", 6000, 100, 50000),
    ]);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add, eng, look, pixels, text};
    use super::*;
    #[test] fn blobs_are_found_and_followed() {
        let mut e = eng();
        let r = add(&mut e, "rectangle_image", &[("sizex", 0.2), ("sizey", 0.25), ("cx", -0.25), ("resw", 160.0), ("resh", 160.0)], &[]);
        let c = add(&mut e, "circle_image", &[("radx", 0.05), ("rady", 0.05), ("cx", 0.25), ("cy", 0.25), ("resw", 160.0), ("resh", 160.0)], &[]);
        let m = add(&mut e, "composite", &[], &[r, c]); let b = add(&mut e, "blob_track", &[], &[m]); let d = add(&mut e, "blobs_data", &[], &[]); text(&mut e, d, "blobs", "blob_track1");
        let table = |e: &mut crate::engine::Engine| { e.step(1.0 / 60.0); let o = e.output(d, 0); let r = if let Out::Data(t) = o { t.rows.clone() } else { panic!("{:?}", e.error(d)) }; e.finish(); r };
        let a = table(&mut e); assert_eq!(a.len(), 3, "{a:?}");
        let n = |r: &[String]| -> Vec<f32> { r.iter().map(|c| c.parse().unwrap()).collect() };
        let q = n(&a[1]); for (x, y) in q[1..].iter().zip([0.25, 0.5, 0.2, 0.25, 0.05]) { assert!((x - y).abs() < 0.015, "{q:?}"); }
        let q2 = n(&a[2]); assert!((q2[1] - 0.75).abs() < 0.01 && (q2[2] - 0.75).abs() < 0.01, "{q2:?}");
        // Grow the circle so that it becomes the larger one: numbers must stay with their shapes.
        for (k, v) in [("radx", 0.2), ("rady", 0.2)] { e.g.nodes.get_mut(&c).unwrap().set(k, crate::graph::Value::Num(v)); }
        let a = table(&mut e); assert_eq!((n(&a[1])[0], n(&a[2])[0]), (q2[0], q[0])); assert!(pixels(&mut e, b).iter().any(|p| p[1] > 0.9 && p[0] < 0.3));
        let mut mask = vec![true; 12]; assert_eq!(find_blobs(&mut mask, 4, 3, 0.0).len(), 1); assert!(find_blobs(&mut [], 0, 0, 0.0).is_empty());
    }
    #[test] fn spectrum_round_trip() {
        let mut e = eng(); let n = add(&mut e, "noise_image", &[("resw", 48.0), ("resh", 30.0), ("speed", 0.0)], &[]);
        let f = add(&mut e, "spectrum_image", &[], &[n]); text(&mut e, f, "mode", "complex"); let i = add(&mut e, "spectrum_image", &[], &[f]); text(&mut e, i, "mode", "inverse");
        let (a, b) = (pixels(&mut e, n), pixels(&mut e, i)); assert_eq!(a.len(), b.len()); let worst = a.iter().zip(&b).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max); assert!(worst < 0.01, "{worst}");
        let s = pixels(&mut e, f); let mean = a.iter().map(|p| p[0]).sum::<f32>() / a.len() as f32; assert!((s[15 * 48 + 24][0] - mean).abs() < 1e-2, "{:?} {mean}", s[15 * 48 + 24]);
    }
    #[test] fn script_pixels() {
        let mut e = eng(); let s = add(&mut e, "script_image", &[], &[]); e.g.nodes.get_mut(&s).unwrap().text = "def cook(inputs):\n    return [[0.25, (1, 0, 0)], [(1, 1, 1, 0.5)]]".into();
        assert_eq!(pixels(&mut e, s), [[0.25, 0.25, 0.25, 1.0], [1.0, 0.0, 0.0, 1.0], [0.5; 4], [0.0; 4]]);
        for bad in ["def cook(inputs):\n    return 3", "def cook(inputs):\n    return [[(1,2)]]", "def cook(inputs):\n    return [['x']]", "x = 1"] { e.g.nodes.get_mut(&s).unwrap().text = bad.into(); look(&mut e, s); assert!(e.error(s).is_some(), "{bad}"); }
    }
    #[test] fn addresses() { for ok in ["srt://a:1", " RTSP://x/y ", "udp://127.0.0.1:5000"] { assert!(stream_url(ok).is_ok()); } for no in ["", "file:///etc/passwd", "concat:a|b", "/tmp/x", "-i"] { assert!(stream_url(no).is_err(), "{no}"); } }
    #[test] fn network_loopback() {
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() { eprintln!("ffmpeg missing, skipped"); return; }
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(); let url = format!("udp://127.0.0.1:{port}");
        let mut e = eng(); let c = add(&mut e, "constant_image", &[("colorr", 1.0), ("colorg", 0.0), ("colorb", 0.0), ("resw", 64.0), ("resh", 64.0)], &[]);
        let o = add(&mut e, "stream_out", &[("on", 1.0)], &[c]); let i = add(&mut e, "stream_in", &[("on", 1.0), ("resw", 64.0), ("resh", 64.0)], &[]); text(&mut e, o, "url", &url); text(&mut e, i, "url", &url);
        // About 10 seconds alone, and much longer while every other test keeps the machine busy.
        let t0 = Instant::now(); let mut got = None;
        while got.is_none() && t0.elapsed() < Duration::from_secs(80) { e.step(1.0 / 30.0); if let Out::Image(t) = e.output(i, 0) { got = Some(e.gpu.read(&t).unwrap()[32 * 64 + 32]); } e.finish(); std::thread::sleep(Duration::from_millis(33)); }
        eprintln!("first picture after {:.1} s", t0.elapsed().as_secs_f32());
        let p = got.unwrap_or_else(|| panic!("in: {:?} out: {:?}", e.error(i), e.error(o))); assert!(p[0] > 0.85 && p[1] < 0.15 && p[3] == 1.0, "{p:?}");
        let t0 = Instant::now(); drop(e); assert!(t0.elapsed() < Duration::from_secs(5));
    }
}
