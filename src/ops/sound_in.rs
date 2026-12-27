//! Listening to what the computer is playing, and turning music into a few easy numbers.
use super::signal::Slice;
use super::*;
use crate::data::Signal;
use crate::io::RATE;
use std::collections::VecDeque;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const S: Family = Family::Signal;
type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

/// A sound playing right now: PipeWire's number for it, and the names it goes by.
#[derive(Debug, PartialEq)] struct Playing { serial: u64, name: String, all: String }
fn playing(dump: &[u8]) -> Vec<Playing> {
    let v: serde_json::Value = serde_json::from_slice(dump).unwrap_or_default();
    v.as_array().into_iter().flatten().filter_map(|o| {
        let p = o.get("info")?.get("props")?; let s = |k: &str| p.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string(); if s("media.class") != "Stream/Output/Audio" { return None; }
        let all = [s("application.name"), s("node.name"), s("application.process.binary"), s("media.name")]; let name = all.iter().find(|n| !n.is_empty())?.clone();
        Some(Playing { serial: p.get("object.serial")?.as_u64()?, name, all: all.join("\n").to_lowercase() })
    }).collect()
}
/// The serial of the app to listen to, or a message that helps to choose one.
fn choose(p: &[Playing], want: &str) -> Result<u64, String> {
    let w = want.trim().to_lowercase(); if w.is_empty() { return Err("type part of the app's name, such as spotify or firefox".into()); }
    p.iter().find(|p| p.all.contains(&w)).map(|p| p.serial).ok_or_else(|| { let mut n: Vec<&str> = p.iter().map(|p| p.name.as_str()).collect(); n.dedup(); if n.is_empty() { format!("waiting for '{}': no app is playing sound", want.trim()) } else { format!("waiting for '{}'. Playing now: {}", want.trim(), n.join(", ")) } })
}
fn record(source: &str, target: Option<u64>) -> std::io::Result<Child> {
    let mut c = Command::new("pw-record"); c.args(["--raw", "--format", "f32", "--rate", "48000", "--channels", "2", "--latency", "10ms"]);
    // Without dont-fallback, a missing app would silently become the microphone.
    let mut props = String::from("{ node.name=loomendesigner-listen node.dont-fallback=true"); if source == "system" { props += " stream.capture.sink=true"; } props += " }";
    if let Some(t) = target { c.args(["--target", &t.to_string()]); } c.args(["-P", &props, "-"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
}
/// A background recorder. Dropping it stops the recording.
struct Listen { key: (String, String), q: Queue, state: Arc<Mutex<Result<(), String>>>, stop: Arc<AtomicBool>, slice: Slice, primed: bool }
impl Listen {
    fn new(source: &str, app: &str) -> Listen {
        let l = Listen { key: (source.into(), app.into()), q: Default::default(), state: Arc::new(Mutex::new(Ok(()))), stop: Default::default(), slice: Default::default(), primed: false };
        let (q, state, stop, source, app) = (l.q.clone(), l.state.clone(), l.stop.clone(), l.key.0.clone(), l.key.1.clone());
        std::thread::spawn(move || {
            let say = |r| if let Ok(mut s) = state.lock() { *s = r; }; let mut run: Option<(Child, Option<u64>)> = None;
            while !stop.load(Ordering::Relaxed) {
                let want = if source != "app" { Ok(None) } else { match Command::new("pw-dump").stdin(Stdio::null()).stderr(Stdio::null()).output() { Ok(o) => choose(&playing(&o.stdout), &app).map(Some), Err(e) => Err(problem(e)) } };
                let same = match (&mut run, &want) { (Some((c, t)), Ok(w)) => t == w && matches!(c.try_wait(), Ok(None)), _ => false };
                if !same { if let Some((mut c, _)) = run.take() { let _ = c.kill(); let _ = c.wait(); } if let Ok(mut q) = q.lock() { q.clear(); } }
                match want {
                    Err(e) => say(Err(e)), Ok(_) if same => say(Ok(())),
                    Ok(t) => match record(&source, t) { Err(e) => say(Err(problem(e))), Ok(mut c) => { say(Ok(())); let out = c.stdout.take(); let q = q.clone(); std::thread::spawn(move || if let Some(o) = out { pump(o, &q) }); run = Some((c, t)); } }
                }
                for _ in 0..15 { if stop.load(Ordering::Relaxed) { break; } std::thread::sleep(Duration::from_millis(100)); }
            }
            if let Some((mut c, _)) = run { let _ = c.kill(); let _ = c.wait(); }
        });
        l
    }
    /// `n` samples per side, silence where nothing has arrived.
    fn take(&mut self, n: usize) -> [Vec<f32>; 2] {
        let mut o = [vec![0.0; n], vec![0.0; n]]; let Ok(mut q) = self.q.lock() else { return o };
        // Wait for a small reserve so that uneven deliveries do not leave gaps, and never lag far behind.
        let reserve = RATE as usize / 50; if q.len() < n { self.primed = false; } else if q.len() >= n + reserve { self.primed = true; } if !self.primed { return o; }
        let l = q.len(); if l > n + reserve * 4 { q.drain(..l - n - reserve); }
        for i in 0..n { if let Some(s) = q.pop_front() { o[0][i] = s[0]; o[1][i] = s[1]; } } o
    }
}
impl Drop for Listen { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }
fn problem(e: std::io::Error) -> String { if e.kind() == std::io::ErrorKind::NotFound { "listening to other apps needs PipeWire's pw-record and pw-dump tools".into() } else { format!("could not listen: {e}") } }
fn pump(mut from: impl Read, q: &Queue) {
    let (mut b, mut have) = ([0u8; 4096], 0);
    while let Ok(n) = from.read(&mut b[have..]) {
        if n == 0 { break; } have += n; let whole = have / 8 * 8; let f = |c: &[u8]| { let x = f32::from_le_bytes([c[0], c[1], c[2], c[3]]); if x.is_finite() { x } else { 0.0 } };
        if let Ok(mut q) = q.lock() { q.extend(b[..whole].chunks_exact(8).map(|c| [f(c), f(&c[4..])])); let l = q.len(); if l > RATE as usize { q.drain(..l - RATE as usize / 10); } }
        b.copy_within(whole..have, 0); have -= whole;
    }
}
fn stereo(v: [Vec<f32>; 2]) -> Res { let [l, r] = v; let mut s = Signal { rate: RATE as f32, sliced: true, ch: vec![] }; s.push("left", l); s.push("right", r); Ok(Out::Signal(Arc::new(s))) }
fn sound_in(cx: &mut Cx) -> Res {
    if !cx.b("on") { cx.e.rt.entry(cx.id).or_default().state = None; return Err("not listening (turn on 'Listen')".into()); }
    let (source, app) = (cx.m("source").to_string(), cx.s("app")); let g = cx.f("gain"); let (t, dt) = (cx.e.abs_time, cx.e.dt);
    if cx.e.offline { let n = Slice::default().next(t, dt); cx.info("silent: rendering without a window".into()); return stereo([vec![0.0; n], vec![0.0; n]]); }
    let mut st: Box<Option<Listen>> = cx.take(); let key = (source.clone(), if source == "app" { app } else { String::new() });
    if (*st).as_ref().is_none_or(|l| l.key != key) { *st = Some(Listen::new(&key.0, &key.1)); }
    let l = (*st).as_mut().unwrap(); let n = l.slice.next(t, dt); let v = l.take(n); let r = l.state.lock().map_or(Ok(()), |s| s.clone()); cx.put(st); r?;
    stereo(v.map(|v| v.into_iter().map(|x| x * g).collect()))
}

/// Loudness of three ranges, plus a pulse on each beat.
#[derive(Default)] struct Levels { low: [f32; 2], high: [f32; 2], out: [f32; 4], top: [f32; 4], avg: f32, beat: f32, since: f32 }
impl Levels {
    /// Feed mono samples; returns level, bass, mid, high and beat, each from 0 to about 1.
    fn run(&mut self, v: &[f32], rate: f32, dt: f32, fall: f32, auto: bool, sense: f32) -> [f32; 5] {
        let k = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / rate).exp(); let (kl, kh) = (k(140.0), k(3000.0)); let mut e = [0f32; 4];
        for &x in v { let x = if x.is_finite() { x.clamp(-8.0, 8.0) } else { 0.0 }; let mut l = x; for s in &mut self.low { *s += (l - *s) * kl; l = *s; } let mut m = x; for s in &mut self.high { *s += (m - *s) * kh; m = *s; } for (e, y) in e.iter_mut().zip([x, l, m - l, x - m]) { *e += y * y; } }
        let n = v.len().max(1) as f32; let mut o = [0.0; 5]; let soft = (-dt / fall.max(0.001)).exp();
        for i in 0..4 {
            let r = (e[i] / n).sqrt();
            // Follow the loudest recent moment, so quiet and loud playback look alike. Near silence stays silent.
            self.top[i] = r.max(self.top[i] * (-dt / 6.0).exp()).max(0.004); let r = if auto { r / self.top[i] } else { r };
            self.out[i] = if r > self.out[i] { r + (self.out[i] - r) * (-dt / 0.008).exp() } else { r + (self.out[i] - r) * soft }; o[i] = self.out[i];
        }
        // A beat is bass well above its recent average.
        let b = (e[1] / n).sqrt() / self.top[1]; self.since += dt; if b > 0.35 && b > self.avg * (2.4 - sense * 1.3) && self.since > 0.2 { self.beat = 1.0; self.since = 0.0; } else { self.beat *= soft; }
        self.avg += (b - self.avg) * (1.0 - (-dt / 0.5).exp()); o[4] = self.beat; o
    }
}
fn music_levels(cx: &mut Cx) -> Res {
    let s = cx.sig(0).cloned().ok_or("connect a sound")?; let n = s.len(); let c = s.ch.len().max(1) as f32; let mono: Vec<f32> = (0..n).map(|i| s.ch.iter().filter_map(|c| c.v.get(i)).sum::<f32>() / c).collect();
    let (g, dt) = (cx.f("gain"), cx.e.dt.clamp(1e-4, 0.25)); let mut st: Box<Levels> = cx.take(); let o = st.run(&mono, s.rate.max(1000.0), dt, cx.f("fall"), cx.b("auto"), cx.f("sense")); cx.put(st);
    let fps = cx.e.g.timeline.fps as f32; Ok(Out::Signal(Arc::new(Signal::single(fps, ["level", "bass", "mid", "high", "beat"].iter().zip(o).map(|(n, v)| (n.to_string(), v * g))))))
}

pub fn register(v: &mut Vec<OpDef>) {
    v.push(def(S, "sound_in", "Audio", "Live sound from everything the computer plays, from one app such as Spotify, or from the microphone.", sound_in).always().tog("on", "Listen", false).menu("source", "Listen to", "system app microphone").str("app", "App name contains", "").f("gain", "Gain", 1.0, 0.0, 10.0));
    v.push(def(S, "music_levels", "Audio", "Turns music into level, bass, mid, high and beat, ready to drive other settings.", music_levels).ins(1, 1).always().tog("auto", "Adapt to volume", true).f("fall", "Fall time", 0.25, 0.01, 2.0).f("sense", "Beat sensitivity", 0.5, 0.0, 1.0).f("gain", "Gain", 1.0, 0.0, 4.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A kick every half second over a steady hiss.
    fn song(sec: f32, vol: f32) -> Vec<f32> { (0..(sec * 48000.0) as usize).map(|i| { let t = i as f32 / 48000.0; let k = t % 0.5; vol * (0.8 * (-k * 18.0).exp() * (t * 60.0 * 6.283).sin() + 0.05 * (t * 9000.0 * 6.283).sin()) }).collect() }
    fn play(v: &[f32]) -> (usize, Vec<[f32; 5]>) { let mut l = Levels::default(); let mut o = vec![]; let mut beats = 0; for c in v.chunks(800) { let r = l.run(c, 48000.0, 1.0 / 60.0, 0.25, true, 0.5); if r[4] == 1.0 { beats += 1; } o.push(r); } (beats, o) }
    #[test] fn finds_each_kick_at_any_volume() { for vol in [1.0, 0.1] { let (b, o) = play(&song(6.0, vol)); assert!((11..=13).contains(&b), "{b} beats at volume {vol}"); assert!(o.iter().flatten().all(|x| (0.0..=1.01).contains(x))); } }
    #[test] fn ranges_are_separate() {
        let tone = |hz: f32| play(&(0..48000).map(|i| 0.3 * (i as f32 / 48000.0 * hz * 6.283).sin()).collect::<Vec<_>>()).1.pop().unwrap(); let raw = |hz: f32| { let mut l = Levels::default(); let mut r = [0.0; 5]; for c in (0..48000).map(|i| 0.3 * (i as f32 / 48000.0 * hz * 6.283).sin()).collect::<Vec<_>>().chunks(800) { r = l.run(c, 48000.0, 1.0 / 60.0, 0.1, false, 0.5); } r };
        let (b, m, h) = (raw(50.0), raw(800.0), raw(10000.0)); assert!(b[1] > b[2] && b[1] > b[3] * 4.0, "{b:?}"); assert!(m[2] > m[1] * 4.0 && m[2] > m[3], "{m:?}"); assert!(h[3] > h[1] * 10.0 && h[3] > h[2] * 2.0, "{h:?}"); assert!(tone(50.0)[0] > 0.9);
    }
    #[test] fn silence_and_nonsense_are_quiet() { let (b, o) = play(&vec![0.0; 48000]); assert_eq!(b, 0); assert!(o.iter().flatten().all(|x| *x == 0.0)); let mut l = Levels::default(); assert!(l.run(&[f32::NAN, f32::INFINITY, 1e30], 48000.0, 0.016, 0.0, true, 1.0).iter().all(|x| x.is_finite())); assert!(l.run(&[], 48000.0, 0.016, 0.2, true, 0.5).iter().all(|x| x.is_finite())); }
    #[test] fn picks_the_app_and_never_guesses() {
        let d = br#"[{"info":{"props":{"media.class":"Stream/Output/Audio","application.name":"Spotify","object.serial":144}}},{"info":{"props":{"media.class":"Audio/Source","node.name":"spotify mic","object.serial":5}}},{"info":null},{"info":{"props":{"media.class":"Stream/Output/Audio","node.name":"mpv","object.serial":9}}}]"#;
        let p = playing(d); assert_eq!(p.len(), 2); assert_eq!(choose(&p, " spot "), Ok(144)); assert!(choose(&p, "firefox").unwrap_err().contains("Spotify, mpv")); assert!(choose(&p, "").is_err()); assert!(playing(b"not json").is_empty());
    }
    #[test] fn samples_survive_split_reads() {
        struct Drip(Vec<u8>, usize); impl Read for Drip { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { let n = 5.min(self.0.len() - self.1).min(b.len()); b[..n].copy_from_slice(&self.0[self.1..self.1 + n]); self.1 += n; Ok(n) } }
        let v: Vec<f32> = (0..2000).map(|i| i as f32).collect(); let q = Queue::default(); pump(Drip(v.iter().flat_map(|x| x.to_le_bytes()).collect(), 0), &q); let got: Vec<f32> = q.lock().unwrap().iter().flatten().copied().collect(); assert_eq!(got, v);
        let mut l = Listen { key: Default::default(), q, state: Arc::new(Mutex::new(Ok(()))), stop: Default::default(), slice: Default::default(), primed: false }; assert_eq!(l.take(500)[0], [0.0; 500], "waits for a reserve"); l.q.lock().unwrap().extend([[0.0; 2]; 1000]); let t = l.take(3); assert_eq!((t[0].clone(), t[1].clone()), (vec![0.0, 2.0, 4.0], vec![1.0, 3.0, 5.0]));
    }
    /// Uses this computer's real sound: run by hand with `--ignored`, and LISTEN=app name. Prints loudness only.
    #[test] #[ignore] fn hears_this_computer() {
        let app = std::env::var("LISTEN").unwrap_or_default(); let mut l = Listen::new(if app.is_empty() { "system" } else { "app" }, &app); let mut m = Levels::default(); let (mut beats, mut sum, mut gaps, mut n) = (0, 0.0, 0, 0);
        std::thread::sleep(Duration::from_millis(1000)); for i in 0..360 { let v = l.take(800); if i > 60 { n += 1; let e: f32 = v[0].iter().map(|x| x * x).sum(); sum += e; if e == 0.0 { gaps += 1; } if m.run(&v[0], 48000.0, 1.0 / 60.0, 0.25, true, 0.5)[4] == 1.0 { beats += 1; } } std::thread::sleep(Duration::from_micros(16_600)); }
        println!("'{app}': loudness {:.4}, {beats} beats in 5 s, {gaps} silent of {n} frames, {:?}", (sum / (n * 800) as f32).sqrt(), l.state.lock().unwrap());
    }
}
