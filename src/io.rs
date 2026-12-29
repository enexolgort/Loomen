//! Devices and media: audio, MIDI, OSC, and video through ffmpeg.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};

/// Sample rate every audio operator works at.
pub const RATE: f32 = 48000.0;
type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

// ---------- sound card ----------
/// Mixer and sound-card output. `clear` drops queued sound, `end_frame` runs once per engine step.
#[derive(Default)]
pub struct AudioOut { mix: Vec<[f32; 2]>, queue: Queue, stream: Option<cpal::Stream>, tried: bool, pub error: Option<String>, ratio: f64, pos: f64, prev: [f32; 2], pub level: f32, /// Takes down everything that would be heard, instead of playing it.
    pub tape: Option<Tape> }
impl AudioOut {
    pub fn clear(&mut self) { self.mix.clear(); if let Ok(mut q) = self.queue.lock() { q.clear(); } }
    /// Add one frame's worth of 48 kHz samples; several operators may add to the same frame.
    pub fn push(&mut self, l: &[f32], r: &[f32], gain: f32) {
        if self.stream.is_none() && !self.tried && self.tape.is_none() { self.tried = true; if let Err(e) = self.open() { self.error = Some(e); } }
        self.add(l, r, gain);
    }
    fn add(&mut self, l: &[f32], r: &[f32], gain: f32) {
        if self.mix.len() < l.len() { self.mix.resize(l.len(), [0.0; 2]); }
        for (i, m) in self.mix.iter_mut().enumerate().take(l.len()) { m[0] += l[i] * gain; m[1] += r.get(i).copied().unwrap_or(l[i]) * gain; }
    }
    fn open(&mut self) -> Result<(), String> {
        let d = cpal::default_host().default_output_device().ok_or("no audio output device")?;
        let c = d.default_output_config().map_err(|e| format!("audio output: {e}"))?.config();
        let ch = c.channels.max(1) as usize;
        self.ratio = RATE as f64 / c.sample_rate as f64;
        let q = self.queue.clone();
        let mut last = [0f32; 2];
        let s = d.build_output_stream::<f32, _, _>(c, move |out: &mut [f32], _: &_| {
            let mut q = match q.lock() { Ok(q) => q, Err(_) => return };
            for f in out.chunks_mut(ch) {
                // Fade towards silence on underrun rather than clicking.
                last = q.pop_front().unwrap_or([last[0] * 0.995, last[1] * 0.995]);
                if ch == 1 { f[0] = (last[0] + last[1]) * 0.5; } else { for (i, s) in f.iter_mut().enumerate() { *s = if i < 2 { last[i] } else { 0.0 }; } }
            }
        }, |_| {}, None).map_err(|e| format!("audio output: {e}"))?;
        s.play().map_err(|e| format!("audio output: {e}"))?;
        self.stream = Some(s); self.error = None; Ok(())
    }
    pub fn end_frame(&mut self, dt: f32) {
        if let Some(t) = &mut self.tape { t.add(&self.mix, dt); }
        self.level = self.mix.iter().map(|m| m[0].abs().max(m[1].abs())).fold(self.level * 0.9, f32::max);
        if self.stream.is_none() { self.mix.clear(); return; }
        let Ok(mut q) = self.queue.lock() else { return };
        let out_rate = RATE as f64 / self.ratio;
        // Start with a small cushion; never let latency build up past a quarter second.
        if q.is_empty() && !self.mix.is_empty() { q.extend(std::iter::repeat_n([0.0; 2], (out_rate * 0.04) as usize)); }
        for s in self.mix.drain(..) {
            let s = s.map(limit);
            while self.pos < 1.0 { let t = self.pos as f32; q.push_back([self.prev[0] + (s[0] - self.prev[0]) * t, self.prev[1] + (s[1] - self.prev[1]) * t]); self.pos += self.ratio; }
            self.pos -= 1.0; self.prev = s;
        }
        let max = (out_rate * 0.25) as usize; let n = q.len(); if n > max { q.drain(..n - max / 2); }
    }
}
/// Raw stereo sound on its way to a file. Silence is filled in, so it stays as long as the picture.
pub struct Tape { f: std::io::BufWriter<std::fs::File>, sent: u64, due: f64, peak: f32, bad: Option<String> }
impl Tape {
    pub fn start(p: &Path) -> Result<Tape, String> { Ok(Tape { f: std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()))?), sent: 0, due: 0.0, peak: 0.0, bad: None }) }
    fn add(&mut self, m: &[[f32; 2]], dt: f32) {
        self.due += dt as f64 * RATE as f64; let quiet = (self.due as u64).saturating_sub(self.sent + m.len() as u64); let quiet = if m.is_empty() || quiet > 2 { quiet } else { 0 };
        for s in m.iter().copied().chain(std::iter::repeat_n([0.0; 2], quiet as usize)) { for x in s.map(limit) { self.peak = self.peak.max(x.abs()); if let Err(e) = self.f.write_all(&x.to_le_bytes()) { self.bad.get_or_insert(format!("sound: {e}")); } } }
        self.sent += m.len() as u64 + quiet;
    }
    /// Whether there was anything to hear.
    pub fn finish(mut self) -> Result<bool, String> { self.f.flush().map_err(|e| format!("sound: {e}"))?; self.bad.map_or(Ok(self.peak > 1e-5), Err) }
}
/// The name itself, or the name with the first number that is free.
pub fn free_name(p: &Path) -> PathBuf { let (stem, ext) = (p.file_stem().unwrap_or_default().to_string_lossy(), p.extension().unwrap_or_default().to_string_lossy()); let mut q = p.to_path_buf(); let mut i = 1; while q.exists() { q = p.with_file_name(format!("{stem}_{i}.{ext}")); i += 1; } q }
/// Puts raw sound under a video, or makes a sound file of it.
pub fn join(video: Option<&Path>, pcm: &Path, out: &Path) -> Result<(), String> {
    let mut c = Command::new("ffmpeg"); c.args(["-v", "error", "-n"]); if let Some(v) = video { c.arg("-i").arg(src(v)); } c.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"]).arg(src(pcm));
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase(); if video.is_some() { c.args(["-c:v", "copy", "-c:a", if ext == "webm" { "libopus" } else { "aac" }]); if ext != "webm" && ext != "mkv" { c.args(["-movflags", "+faststart"]); } } if !matches!(ext.as_str(), "wav" | "flac") { c.args(["-b:a", "256k"]); }
    let o = c.arg(src(out)).stdin(Stdio::null()).output().map_err(|e| missing(e, "ffmpeg"))?; if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("ffmpeg failed").to_string()) }
}
/// Transparent up to 0.8, then bends smoothly and never exceeds 1.
pub fn limit(x: f32) -> f32 { if !x.is_finite() { 0.0 } else if x.abs() <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) / 0.2).tanh()) } }

pub struct AudioIn { q: Queue, _s: cpal::Stream, ratio: f64, pos: f64, prev: [f32; 2], pub name: String }
impl AudioIn {
    /// Open the first input whose name contains `pat`, or the default one.
    pub fn open(pat: &str) -> Result<AudioIn, String> {
        let h = cpal::default_host();
        let name = |d: &cpal::Device| d.description().map(|d| d.name().to_string()).unwrap_or_default();
        let d = if pat.trim().is_empty() { h.default_input_device() } else { h.input_devices().map_err(|e| e.to_string())?.find(|d| name(d).to_lowercase().contains(&pat.trim().to_lowercase())) }.ok_or("no such audio input device")?;
        let c = d.default_input_config().map_err(|e| format!("audio input: {e}"))?.config();
        let (ch, rate) = (c.channels.max(1) as usize, c.sample_rate as usize);
        let q: Queue = Default::default(); let p = q.clone();
        let s = d.build_input_stream::<f32, _, _>(c, move |b: &[f32], _: &_| if let Ok(mut q) = p.lock() { q.extend(b.chunks(ch).map(|f| [f[0], f[1.min(f.len() - 1)]])); let n = q.len(); if n > rate { q.drain(..n - rate / 10); } }, |_| {}, None).map_err(|e| format!("audio input: {e}"))?;
        s.play().map_err(|e| format!("audio input: {e}"))?;
        Ok(AudioIn { q, _s: s, ratio: rate as f64 / RATE as f64, pos: 0.0, prev: [0.0; 2], name: name(&d) })
    }
    /// Exactly `n` samples at 48 kHz per side; missing ones repeat the last value.
    pub fn take(&mut self, n: usize) -> [Vec<f32>; 2] {
        let mut o = [Vec::with_capacity(n), Vec::with_capacity(n)];
        let Ok(mut q) = self.q.lock() else { return o };
        for _ in 0..n { self.pos += self.ratio; while self.pos >= 1.0 { self.pos -= 1.0; if let Some(s) = q.pop_front() { self.prev = s; } } o[0].push(self.prev[0]); o[1].push(self.prev[1]); }
        let keep = (RATE as f64 * self.ratio * 0.1) as usize; let l = q.len(); if l > keep { q.drain(..l - keep); }
        o
    }
}

// ---------- ffmpeg ----------
pub fn missing(e: std::io::Error, tool: &str) -> String { if e.kind() == std::io::ErrorKind::NotFound { format!("{tool} is not installed") } else { format!("{tool}: {e}") } }
/// "file:" stops ffmpeg from reading names like `concat:` or `http:` as protocols.
pub fn src(p: &Path) -> std::ffi::OsString { let mut s = std::ffi::OsString::from("file:"); s.push(p); s }
pub fn drain(e: Option<std::process::ChildStderr>) -> Arc<Mutex<String>> {
    let o: Arc<Mutex<String>> = Default::default(); let k = o.clone();
    if let Some(mut e) = e { std::thread::spawn(move || { let mut b = [0u8; 1024]; while let Ok(n) = e.read(&mut b) { if n == 0 { break; } if let Ok(mut s) = k.lock() && s.len() < 4000 { s.push_str(&String::from_utf8_lossy(&b[..n])); } } }); }
    o
}
pub fn last_line(s: &Arc<Mutex<String>>) -> String { s.lock().ok().and_then(|s| s.trim().lines().last().map(String::from)).unwrap_or_default() }
fn premultiply(b: &mut [u8]) { for p in b.chunks_exact_mut(4) { let a = p[3] as u32; if a < 255 { for c in &mut p[..3] { *c = ((*c as u32 * a + 127) / 255) as u8; } } } }

struct Decoder { child: Child, rx: Option<Receiver<Vec<u8>>>, err: Arc<Mutex<String>> }
impl Drop for Decoder { fn drop(&mut self) { self.rx = None; let _ = self.child.kill(); let _ = self.child.wait(); } }
type Slot = Arc<Mutex<Option<Vec<u8>>>>;
pub struct Video { pub w: u32, pub h: u32, pub pos: f64, pub duration: f64, pub fps: f64, path: PathBuf, dec: Option<Decoder>, clock: f64, base: f64, got: i64, eof: bool, shown: bool, live: Option<Slot> }
impl Video {
    /// `live` opens a capture device instead of a file.
    pub fn open(p: &Path, live: bool) -> Result<Video, String> {
        let mut v = Video { w: 1280, h: 720, pos: 0.0, duration: 0.0, fps: 30.0, path: p.into(), dec: None, clock: 0.0, base: 0.0, got: 0, eof: false, shown: false, live: None };
        if live { if !p.exists() { return Err(format!("no camera at {}", p.display())); } v.live = Some(Default::default()); v.start(0.0)?; return Ok(v); }
        if !p.is_file() { return Err("file not found".into()); }
        let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate,duration:stream_side_data=rotation:format=duration", "-of", "json"]).arg(src(p)).stdin(Stdio::null()).output().map_err(|e| missing(e, "ffprobe"))?;
        if !o.status.success() { return Err(String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("cannot read this file").to_string()); }
        let j: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
        let s = j["streams"].get(0).ok_or("no video in this file")?;
        (v.w, v.h) = (s["width"].as_u64().unwrap_or(0) as u32, s["height"].as_u64().unwrap_or(0) as u32);
        if v.w == 0 || v.h == 0 { return Err("no video in this file".into()); }
        if v.w > 8192 || v.h > 8192 { return Err(format!("{} x {} is too large", v.w, v.h)); }
        let rot = s["side_data_list"].as_array().and_then(|a| a.iter().find_map(|d| d["rotation"].as_i64())).unwrap_or(0);
        if rot.rem_euclid(180) == 90 { std::mem::swap(&mut v.w, &mut v.h); }
        if let Some((a, b)) = s["avg_frame_rate"].as_str().and_then(|r| r.split_once('/')) && let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) && a > 0.0 && b > 0.0 { v.fps = a / b; }
        let d = |x: &serde_json::Value| x.as_str().and_then(|s| s.parse::<f64>().ok());
        v.duration = d(&s["duration"]).or_else(|| d(&j["format"]["duration"])).unwrap_or(0.0);
        v.start(0.0)?; Ok(v)
    }
    fn start(&mut self, at: f64) -> Result<(), String> {
        self.dec = None;
        let mut c = Command::new("ffmpeg"); c.args(["-v", "error", "-nostdin"]);
        if self.live.is_some() { c.args(["-f", "v4l2", "-i"]).arg(&self.path).args(["-vf", "scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2"]); }
        else { if at > 0.0 { c.args(["-ss", &format!("{at:.6}")]); } c.arg("-i").arg(src(&self.path)).args(["-map", "0:v:0", "-r", &format!("{}", self.fps)]); }
        let mut ch = c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| missing(e, "ffmpeg"))?;
        let err = drain(ch.stderr.take());
        let mut out = ch.stdout.take().unwrap();
        let (tx, rx) = sync_channel(4);
        let (size, slot) = ((self.w * self.h * 4) as usize, self.live.clone());
        std::thread::spawn(move || loop {
            let mut b = vec![0u8; size];
            if out.read_exact(&mut b).is_err() { break; }
            premultiply(&mut b);
            if let Some(s) = &slot { if let Ok(mut s) = s.lock() { *s = Some(b); } if tx.try_send(vec![]) == Err(std::sync::mpsc::TrySendError::Disconnected(vec![])) { break; } } else if tx.send(b).is_err() { break; }
        });
        self.dec = Some(Decoder { child: ch, rx: Some(rx), err });
        self.base = at; self.got = 0; self.eof = false; self.clock = at; Ok(())
    }
    /// Advance by `dt` (or jump to `seek` seconds). Returns premultiplied RGBA8 when the picture changed. `exact` waits for the decoder (offline rendering).
    pub fn frame(&mut self, seek: Option<f64>, dt: f64, looping: bool, exact: bool) -> Result<Option<Vec<u8>>, String> {
        match seek {
            Some(t) => {
                let end = (self.duration - 0.5 / self.fps).max(0.0);
                let t = if !t.is_finite() { 0.0 } else if looping && self.duration > 0.0 && t > self.duration { t % self.duration } else { t.clamp(0.0, end) };
                // Short hops forward keep decoding; anything else restarts at the new spot.
                if self.dec.is_none() || t < self.pos - 0.5 / self.fps || t > self.pos + 1.0 { self.start(t)?; }
                self.clock = t;
            }
            None => self.clock += dt.max(0.0),
        }
        let mut new = None;
        for _ in 0..2 {
            let want = ((self.clock - self.base) * self.fps + 1e-6).floor() as i64 + 1;
            while self.got < want && !self.eof {
                let rx = self.dec.as_ref().and_then(|d| d.rx.as_ref()).ok_or("the decoder stopped")?;
                match if exact { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() } {
                    Ok(f) => { self.pos = self.base + self.got as f64 / self.fps; self.got += 1; new = Some(f); }
                    Err(TryRecvError::Empty) => { if self.got == 0 { self.clock = self.base; } break; }
                    Err(TryRecvError::Disconnected) => { self.eof = true; if self.got == 0 && !self.shown { let e = self.dec.as_ref().map(|d| last_line(&d.err)).unwrap_or_default(); return Err(if e.is_empty() { "no frames could be decoded".into() } else { e }); } }
                }
            }
            if !(self.eof && looping && seek.is_none() && dt > 0.0) { break; }
            let over = (self.clock - self.base - self.got as f64 / self.fps).clamp(0.0, 1.0);
            self.start(0.0)?; self.clock = over;
            if !exact { break; }
        }
        // Falling behind: let the clock wait for the decoder instead of running away.
        if !exact && seek.is_none() { self.clock = self.clock.min(self.base + (self.got as f64 + 4.0) / self.fps); }
        self.shown |= new.is_some(); Ok(new)
    }
    /// Newest frame of a live source, dropping older ones.
    pub fn latest(&mut self) -> Result<Option<Vec<u8>>, String> {
        let f = self.live.as_ref().and_then(|s| s.lock().ok()?.take());
        if f.is_some() { return Ok(f); }
        if let Some(d) = &mut self.dec && let Ok(Some(_)) = d.child.try_wait() { let e = last_line(&d.err); return Err(if e.is_empty() { "the camera stopped".into() } else { e }); }
        Ok(None)
    }
}

pub struct Encoder { child: Child, err: Arc<Mutex<String>>, w: u32, h: u32, fps: f64, acc: f64, pub path: PathBuf }
impl Encoder {
    /// Starts recording. An existing file is kept: the new one gets a number.
    pub fn start(p: &Path, w: u32, h: u32, fps: f32, quality: &str) -> Result<Encoder, String> {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if p.is_dir() || p.file_name().is_none() || ext.is_empty() { return Err("choose a video file name, for example take.mp4".into()); }
        if let Some(d) = p.parent() && !d.as_os_str().is_empty() && !d.is_dir() { return Err(format!("folder {} does not exist", d.display())); }
        let path = free_name(p);
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-n", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &format!("{fps}"), "-i", "-", "-an"]);
        if ext != "gif" { c.args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2"]); }
        if matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "m4v") {
            let (crf, pix) = match quality { "lossless" => ("0", "yuv444p"), "medium" => ("23", "yuv420p"), "low" => ("30", "yuv420p"), _ => ("16", "yuv420p") };
            c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", crf, "-pix_fmt", pix]);
        }
        let mut child = c.arg(src(&path)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| missing(e, "ffmpeg"))?;
        let err = drain(child.stderr.take());
        Ok(Encoder { child, err, w, h, fps: fps as f64, acc: 1.0, path })
    }
    /// How many video frames are due after `dt` more seconds of real time.
    pub fn due(&mut self, dt: f32) -> u32 { let n = self.acc.floor(); self.acc += dt.max(0.0) as f64 * self.fps - n; n as u32 }
    /// One straight-alpha RGBA8 frame; transparency is laid over black.
    pub fn write(&mut self, px: &[u8], w: u32, h: u32) -> Result<(), String> {
        if (w, h) != (self.w, self.h) { return Err(format!("the picture changed size while recording ({} x {} to {w} x {h})", self.w, self.h)); }
        if px.len() != (w * h * 4) as usize { return Err("incomplete frame".into()); }
        let mut b = px.to_vec(); premultiply(&mut b);
        self.child.stdin.as_mut().ok_or("recording has ended")?.write_all(&b).map_err(|e| { let m = last_line(&self.err); if m.is_empty() { format!("ffmpeg: {e}") } else { m } })
    }
    pub fn finish(mut self) -> Result<(), String> { self.close() }
    fn close(&mut self) -> Result<(), String> {
        if self.child.stdin.take().is_none() { return Ok(()); }
        let s = self.child.wait().map_err(|e| e.to_string())?;
        if s.success() { Ok(()) } else { Err(format!("recording failed: {}", last_line(&self.err))) }
    }
}
impl Drop for Encoder { fn drop(&mut self) { let _ = self.close(); } }

/// A sound file held in memory: stereo, 48 kHz.
#[derive(Default)] pub struct Clip { pub l: Vec<f32>, pub r: Vec<f32> }
pub const MAX_CLIP_SECONDS: u32 = 1200;
pub fn decode_audio(p: &Path) -> Result<Clip, String> {
    if !p.is_file() { return Err("file not found".into()); }
    let o = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-i"]).arg(src(p)).args(["-map", "0:a:0", "-t", &MAX_CLIP_SECONDS.to_string(), "-f", "f32le", "-ac", "2", "-ar", "48000", "-"]).stdin(Stdio::null()).output().map_err(|e| missing(e, "ffmpeg"))?;
    if o.stdout.is_empty() { return Err(String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("no sound in this file").to_string()); }
    let f = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let mut c = Clip::default(); for s in o.stdout.chunks_exact(8) { c.l.push(f(s)); c.r.push(f(&s[4..])); }
    Ok(c)
}
/// Decodes in the background; `get` returns None until it is done.
pub struct Loader(Arc<Mutex<Option<Result<Arc<Clip>, String>>>>);
impl Loader {
    pub fn start(p: PathBuf) -> Loader { let s: Arc<Mutex<Option<_>>> = Default::default(); let k = s.clone(); std::thread::spawn(move || { let r = decode_audio(&p).map(Arc::new); if let Ok(mut k) = k.lock() { *k = Some(r); } }); Loader(s) }
    pub fn get(&self) -> Option<Result<Arc<Clip>, String>> { self.0.lock().ok()?.clone() }
}

// ---------- MIDI ----------
/// Folds a raw message into named values: ch1n60 (note), ch1c7 (controller), ch1bend, ch1pressure.
pub fn midi_apply(m: &[u8], v: &mut BTreeMap<String, f32>) {
    let (Some(&st), a, b) = (m.first(), m.get(1).copied().unwrap_or(0), m.get(2).copied().unwrap_or(0)) else { return };
    let c = (st & 15) + 1;
    match st & 0xf0 {
        0x80 => { v.insert(format!("ch{c}n{a}"), 0.0); } 0x90 => { v.insert(format!("ch{c}n{a}"), b as f32 / 127.0); } 0xb0 => { v.insert(format!("ch{c}c{a}"), b as f32 / 127.0); }
        0xd0 => { v.insert(format!("ch{c}pressure"), a as f32 / 127.0); } 0xe0 => { v.insert(format!("ch{c}bend"), ((b as i32) << 7 | a as i32) as f32 / 8192.0 - 1.0); } _ => {}
    }
}
/// The message that sets channel `name` to `x`, if the name follows the scheme above.
pub fn midi_message(name: &str, x: f32) -> Option<Vec<u8>> {
    let r = name.strip_prefix("ch")?; let k = r.find(|c: char| !c.is_ascii_digit())?;
    let c = r[..k].parse::<u8>().ok().filter(|c| (1..=16).contains(c))? - 1; let v = (x.clamp(0.0, 1.0) * 127.0).round() as u8; let r = &r[k..];
    if r == "bend" { let b = ((x.clamp(-1.0, 1.0) + 1.0) * 8192.0).min(16383.0) as u16; return Some(vec![0xe0 | c, (b & 127) as u8, (b >> 7) as u8]); }
    if r == "pressure" { return Some(vec![0xd0 | c, v]); }
    let n = r.get(1..)?.parse::<u8>().ok().filter(|n| *n < 128)?;
    match r.as_bytes()[0] { b'n' => Some(if v > 0 { vec![0x90 | c, n, v] } else { vec![0x80 | c, n, 0] }), b'c' => Some(vec![0xb0 | c, n, v]), _ => None }
}
pub struct MidiIn { _c: midir::MidiInputConnection<()>, vals: Arc<Mutex<BTreeMap<String, f32>>>, pub name: String }
impl MidiIn {
    pub fn open(pat: &str) -> Result<MidiIn, String> {
        let m = midir::MidiInput::new("loomen").map_err(|e| format!("MIDI: {e}"))?;
        let ps = m.ports(); let names: Vec<String> = ps.iter().map(|p| m.port_name(p).unwrap_or_default()).collect();
        let i = pick(&names, pat)?; let vals: Arc<Mutex<BTreeMap<String, f32>>> = Default::default(); let k = vals.clone();
        let c = m.connect(&ps[i], "in", move |_, b, _| if let Ok(mut k) = k.lock() { midi_apply(b, &mut k); }, ()).map_err(|e| format!("MIDI: {e}"))?;
        Ok(MidiIn { _c: c, vals, name: names[i].clone() })
    }
    pub fn values(&self) -> BTreeMap<String, f32> { self.vals.lock().map(|v| v.clone()).unwrap_or_default() }
}
pub fn pick(names: &[String], pat: &str) -> Result<usize, String> {
    let p = pat.trim().to_lowercase();
    // The "Midi Through" loopback is only used when asked for by name.
    names.iter().position(|n| { let n = n.to_lowercase(); if p.is_empty() { !n.contains("through") } else { n.contains(&p) } }).ok_or_else(|| if names.is_empty() { "no MIDI devices".into() } else { format!("no matching MIDI device; found: {}", names.join(", ")) })
}
pub struct MidiOut { c: midir::MidiOutputConnection, pub name: String }
impl MidiOut {
    pub fn open(pat: &str) -> Result<MidiOut, String> {
        let m = midir::MidiOutput::new("loomen").map_err(|e| format!("MIDI: {e}"))?;
        let ps = m.ports(); let names: Vec<String> = ps.iter().map(|p| m.port_name(p).unwrap_or_default()).collect(); let i = pick(&names, pat)?;
        Ok(MidiOut { c: m.connect(&ps[i], "out").map_err(|e| format!("MIDI: {e}"))?, name: names[i].clone() })
    }
    pub fn send(&mut self, b: &[u8]) -> Result<(), String> { self.c.send(b).map_err(|e| format!("MIDI: {e}")) }
}

// ---------- OSC ----------
pub struct OscIn { s: std::net::UdpSocket }
impl OscIn {
    pub fn open(addr: &str, port: u16) -> Result<OscIn, String> { let s = std::net::UdpSocket::bind((addr.trim(), port)).map_err(|e| format!("cannot listen on {addr}:{port}: {e}"))?; s.set_nonblocking(true).map_err(|e| e.to_string())?; Ok(OscIn { s }) }
    pub fn port(&self) -> u16 { self.s.local_addr().map_or(0, |a| a.port()) }
    /// Everything received since the last call: address and numeric arguments.
    pub fn poll(&mut self) -> Vec<(String, Vec<f32>)> {
        let (mut o, mut b) = (vec![], vec![0u8; 65536]);
        for _ in 0..2000 { match self.s.recv(&mut b) { Ok(n) => if let Ok((_, p)) = rosc::decoder::decode_udp(&b[..n]) { flatten(p, &mut o, 0); }, Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {} Err(_) => break } }
        o
    }
}
fn flatten(p: rosc::OscPacket, o: &mut Vec<(String, Vec<f32>)>, depth: u32) {
    use rosc::OscType::*;
    match p {
        rosc::OscPacket::Message(m) => { let a = m.args.iter().filter_map(|a| Some(match a { Int(i) => *i as f32, Float(f) => *f, Long(l) => *l as f32, Double(d) => *d as f32, Bool(b) => *b as u8 as f32, String(s) => s.trim().parse().ok()?, _ => return None })).filter(|f| f.is_finite()).collect(); o.push((m.addr, a)); }
        rosc::OscPacket::Bundle(b) => if depth < 8 { for c in b.content { flatten(c, o, depth + 1); } }
    }
}
pub struct OscOut { s: std::net::UdpSocket }
impl OscOut {
    pub fn open(host: &str, port: u16) -> Result<OscOut, String> { let s = std::net::UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?; s.connect((host.trim(), port)).map_err(|e| format!("{host}:{port}: {e}"))?; let _ = s.set_nonblocking(true); Ok(OscOut { s }) }
    pub fn send(&self, addr: &str, v: &[f32]) -> Result<(), String> {
        let b = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage { addr: addr.into(), args: v.iter().map(|f| rosc::OscType::Float(*f)).collect() })).map_err(|e| format!("{e:?}"))?;
        // Nobody listening yet is not an error for UDP.
        match self.s.send(&b) { Err(e) if !matches!(e.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::WouldBlock) => Err(e.to_string()), _ => Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("petd-io-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); d.join(n) }
    fn px(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> { c.repeat((w * h) as usize) }
    #[test] fn video_round_trip() {
        let f = tmp("a.mp4");
        // An odd size has to be padded to even.
        let mut e = Encoder::start(&f, 33, 21, 10.0, "high").unwrap();
        for i in 0..10 { e.write(&px(33, 21, if i < 5 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }), 33, 21).unwrap(); }
        assert!(e.write(&px(8, 8, [0; 4]), 8, 8).unwrap_err().contains("changed size"));
        e.finish().unwrap();
        let mut v = Video::open(&f, false).unwrap();
        assert_eq!((v.w, v.h), (34, 22)); assert!((v.fps - 10.0).abs() < 0.01); assert!((v.duration - 1.0).abs() < 0.11, "{}", v.duration);
        let a = v.frame(None, 0.0, true, true).unwrap().unwrap(); assert!(a[0] > 200 && a[2] < 50);
        assert!(v.frame(None, 0.01, true, true).unwrap().is_none(), "same picture within one frame");
        let b = v.frame(None, 0.7, true, true).unwrap().unwrap(); assert!(b[2] > 200 && b[0] < 50); assert!((v.pos - 0.7).abs() < 0.01, "{}", v.pos);
        let c = v.frame(None, 0.4, true, true).unwrap().unwrap(); assert!(c[0] > 200, "looped"); assert!(v.pos < 0.3);
        let d = v.frame(Some(0.8), 0.0, false, true).unwrap().unwrap(); assert!(d[2] > 200);
        let d = v.frame(Some(0.1), 0.0, false, true).unwrap().unwrap(); assert!(d[0] > 200, "seek back");
        let again = Encoder::start(&f, 8, 8, 10.0, "low").unwrap(); assert_ne!(again.path, f); drop(again);
    }
    #[test] fn realtime_and_errors() {
        assert!(Video::open(Path::new("/nope.mp4"), false).is_err()); assert!(Video::open(Path::new("/dev/nope"), true).is_err());
        let f = tmp("junk.mp4"); std::fs::write(&f, b"not a video").unwrap(); assert!(Video::open(&f, false).is_err()); assert!(decode_audio(&f).is_err());
        assert!(Encoder::start(Path::new("/tmp"), 4, 4, 30.0, "high").is_err());
        let f = tmp("rt.mkv"); let mut e = Encoder::start(&f, 16, 16, 20.0, "lossless").unwrap(); for _ in 0..20 { e.write(&px(16, 16, [9, 200, 9, 255]), 16, 16).unwrap(); } e.finish().unwrap();
        let mut v = Video::open(&f, false).unwrap(); let mut n = 0;
        for _ in 0..40 { if v.frame(None, 0.02, false, false).unwrap().is_some() { n += 1; } std::thread::sleep(std::time::Duration::from_millis(20)); }
        assert!((10..=17).contains(&n), "about 0.8 s at 20 fps, got {n}");
    }
    #[test] fn due_paces() { let f = tmp("due.mp4"); let mut e = Encoder::start(&f, 4, 4, 30.0, "low").unwrap(); let n: u32 = (0..60).map(|_| e.due(1.0 / 60.0)).sum(); assert!((29..=31).contains(&n), "{n}"); }
    #[test] fn audio_file() {
        let f = tmp("s.wav"); assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=440:duration=0.5"]).arg(&f).status().unwrap().success());
        let c = decode_audio(&f).unwrap(); assert!((c.l.len() as i32 - 24000).abs() < 50); assert!(c.l.iter().any(|x| x.abs() > 0.05)); assert_eq!(c.l.len(), c.r.len());
    }
    #[test] fn mixer() {
        let mut a = AudioOut { ratio: RATE as f64 / 44100.0, ..Default::default() }; a.add(&[0.5; 480], &[0.5; 480], 1.0); a.add(&[0.9; 480], &[0.1; 480], 1.0);
        assert!((a.mix[0][0] - 1.4).abs() < 1e-6); assert!(limit(1.4) <= 1.0); assert_eq!(limit(f32::NAN), 0.0); assert_eq!(limit(0.3), 0.3); a.end_frame(0.01); assert!(a.mix.is_empty());
    }
    #[test] fn midi_names() {
        let mut v = BTreeMap::new();
        for (n, x) in [("ch1n60", 1.0), ("ch16c7", 0.0), ("ch2bend", 0.5), ("ch3pressure", 1.0)] { midi_apply(&midi_message(n, x).unwrap(), &mut v); assert!((v[n] - x).abs() < 0.01, "{n}"); }
        midi_apply(&midi_message("ch1n60", 0.0).unwrap(), &mut v); assert_eq!(v["ch1n60"], 0.0);
        for bad in ["foo", "ch0n1", "ch17n1", "ch1n200", "ch1", "ch1é"] { assert!(midi_message(bad, 1.0).is_none(), "{bad}"); }
    }
    #[test] fn osc_loopback() {
        let mut i = OscIn::open("127.0.0.1", 0).unwrap(); let o = OscOut::open("127.0.0.1", i.port()).unwrap(); o.send("/a/b", &[1.5, 2.0]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50)); assert_eq!(i.poll(), vec![("/a/b".to_string(), vec![1.5, 2.0])]);
    }
}
