//! More sound: tone shaping, dynamics, space, playback, recording, streams and listening.
use super::*;
use crate::io;
use std::f32::consts::{PI, TAU};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{SyncSender, sync_channel};

/// The sound on input `i`, with anything that is not a usable number silenced.
fn sound(cx: &Cx, i: usize) -> Result<Signal, String> {
    let s = need(cx, i)?; if !s.sliced { return Err("needs an audio signal (from an audio operator)".into()); }
    let mut s = (*s).clone(); let n = s.len(); for c in &mut s.ch { c.v.resize(n, 0.0); for x in &mut c.v { *x = finite(*x).clamp(-1e4, 1e4); } } Ok(s)
}
fn stereo(l: Vec<f32>, r: Vec<f32>) -> Signal { Signal { rate: RATE, sliced: true, ch: vec![Chan { name: "left".into(), v: l }, Chan { name: "right".into(), v: r }] } }
fn sides(s: &Signal) -> [Vec<f32>; 2] { let l = s.ch.first().map(|c| c.v.clone()).unwrap_or_default(); let r = s.ch.get(1).map_or_else(|| l.clone(), |c| c.v.clone()); [l, r] }
fn mono(s: &Signal) -> Vec<f32> { let k = s.ch.len().clamp(1, 2) as f32; (0..s.len()).map(|i| s.ch.iter().take(2).map(|c| c.v[i]).sum::<f32>() / k).collect() }
fn db(x: f32) -> f32 { 10f32.powf(x / 20.0) }
/// One step of a smoother that covers 90% of the way in `t` seconds.
fn ease(t: f32, dt: f32) -> f32 { if t > 1e-5 { 1.0 - (-dt * 2.3026 / t).exp() } else { 1.0 } }
/// Values so small they only slow the processor down.
fn tiny(x: f32) -> f32 { if x.abs() < 1e-18 { 0.0 } else { x } }

// ---------- equalizers ----------
#[derive(Clone, Copy, PartialEq, Debug)] enum Shape { Off, Bell, Low, High, LowCut, HighCut, Notch }
#[derive(Clone, Copy, PartialEq, Debug)] struct Band { k: Shape, f: f32, g: f32, q: f32 }
/// Second-order filter coefficients, after Robert Bristow-Johnson's well-known formulas.
fn coefficients(b: Band, rate: f32) -> [f64; 5] {
    let w = std::f64::consts::TAU * (b.f as f64 / rate as f64).clamp(1e-5, 0.49); let (s, c) = w.sin_cos(); let a = 10f64.powf(b.g as f64 / 40.0); let al = s / (2.0 * (b.q as f64).max(0.05)); let r = 2.0 * a.sqrt() * al;
    let (n, d) = match b.k {
        Shape::Off => return [1.0, 0.0, 0.0, 0.0, 0.0],
        Shape::Bell => ([1.0 + al * a, -2.0 * c, 1.0 - al * a], [1.0 + al / a, -2.0 * c, 1.0 - al / a]),
        Shape::Low => ([a * (a + 1.0 - (a - 1.0) * c + r), 2.0 * a * (a - 1.0 - (a + 1.0) * c), a * (a + 1.0 - (a - 1.0) * c - r)], [a + 1.0 + (a - 1.0) * c + r, -2.0 * (a - 1.0 + (a + 1.0) * c), a + 1.0 + (a - 1.0) * c - r]),
        Shape::High => ([a * (a + 1.0 + (a - 1.0) * c + r), -2.0 * a * (a - 1.0 + (a + 1.0) * c), a * (a + 1.0 + (a - 1.0) * c - r)], [a + 1.0 - (a - 1.0) * c + r, 2.0 * (a - 1.0 - (a + 1.0) * c), a + 1.0 - (a - 1.0) * c - r]),
        Shape::LowCut => ([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Shape::HighCut => ([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Shape::Notch => ([1.0, -2.0 * c, 1.0], [1.0 + al, -2.0 * c, 1.0 - al]),
    };
    [n[0] / d[0], n[1] / d[0], n[2] / d[0], d[1] / d[0], d[2] / d[0]]
}
#[derive(Default)] struct Eq { old: Vec<Band>, z: HashMap<String, Vec<[f64; 2]>>, gain: Option<f32> }
fn equalize(cx: &mut Cx, bands: Vec<Band>, gain: f32) -> Res {
    let mut s = sound(cx, 0)?; let mut st: Box<Eq> = cx.take(); let (n, rate) = (s.len(), s.rate.max(1.0));
    let old = if st.old.len() == bands.len() { st.old.clone() } else { bands.clone() }; let g0 = st.gain.unwrap_or(gain);
    // Settings glide over the slice in short blocks, so turning a knob does not crackle.
    let plan: Vec<Vec<[f64; 5]>> = bands.iter().zip(&old).map(|(b, o)| if b == o { vec![coefficients(*b, rate)] } else { let blocks = n.div_ceil(32).max(1); (1..=blocks).map(|i| { let u = i as f32 / blocks as f32; coefficients(Band { k: b.k, f: o.f * (b.f / o.f).powf(u), g: o.g + (b.g - o.g) * u, q: o.q + (b.q - o.q) * u }, rate) }).collect() }).collect();
    st.z.retain(|k, _| s.get(k).is_some());
    for c in &mut s.ch {
        let z = st.z.entry(c.name.clone()).or_default(); z.resize(bands.len(), [0.0; 2]);
        for ((b, p), z) in bands.iter().zip(&plan).zip(z.iter_mut()) {
            if b.k == Shape::Off { *z = [0.0; 2]; continue; }
            for (i, v) in c.v.iter_mut().enumerate() { let k = &p[(i / 32).min(p.len() - 1)]; let x = *v as f64; let y = k[0] * x + z[0]; z[0] = k[1] * x - k[3] * y + z[1]; z[1] = k[2] * x - k[4] * y; if !y.is_finite() || y.abs() > 1e9 { *z = [0.0; 2]; *v = 0.0; } else { *v = y as f32; } }
            for x in z.iter_mut() { if x.abs() < 1e-18 { *x = 0.0; } }
        }
        for (i, v) in c.v.iter_mut().enumerate() { *v *= db(g0 + (gain - g0) * (i + 1) as f32 / n as f32); }
    }
    st.old = bands; st.gain = Some(gain); cx.put(st); ok(s)
}
const SHAPES: &str = "bell low-shelf high-shelf low-cut high-cut notch off";
fn parametric(cx: &mut Cx) -> Res {
    let b = (1..=4).map(|i| Band { k: match cx.m(&format!("kind{i}")) { "low-shelf" => Shape::Low, "high-shelf" => Shape::High, "low-cut" => Shape::LowCut, "high-cut" => Shape::HighCut, "notch" => Shape::Notch, "off" => Shape::Off, _ => Shape::Bell }, f: cx.f(&format!("freq{i}")).clamp(10.0, 23000.0), g: cx.f(&format!("gain{i}")).clamp(-60.0, 40.0), q: cx.f(&format!("q{i}")).clamp(0.05, 50.0) }).collect();
    equalize(cx, b, cx.f("output").clamp(-100.0, 40.0))
}
const OCTAVES: [f32; 10] = [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
fn graphic(cx: &mut Cx) -> Res { let b = OCTAVES.iter().enumerate().map(|(i, f)| Band { k: Shape::Bell, f: *f, g: cx.f(&format!("band{i}")).clamp(-40.0, 40.0), q: 1.41 }).collect(); equalize(cx, b, cx.f("output").clamp(-100.0, 40.0)) }

// ---------- dynamics ----------
/// Gain change in decibels for a level of `l` decibels.
fn gain_curve(kind: &str, l: f32, t: f32, ratio: f32, knee: f32, floor: f32) -> f32 {
    let over = l - t; let k = 1.0 / ratio.max(1.0) - 1.0;
    match kind {
        "limiter" => -over.max(0.0), "gate" => if over < 0.0 { floor } else { 0.0 }, "expander" => (over.min(0.0) * (ratio.max(1.0) - 1.0)).max(floor),
        _ => if knee > 0.0 && over.abs() * 2.0 < knee { k * (over + knee / 2.0).powi(2) / (2.0 * knee) } else { k * over.max(0.0) },
    }
}
fn dynamics(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { g: f32, hold: f32, on: bool }
    let mut s = sound(cx, 0)?; let side = if cx.sig(1).is_some() { Some(sound(cx, 1)?) } else { None }; let kind = cx.m("kind").to_string();
    let (t, ratio, knee, floor) = (cx.f("threshold"), cx.f("ratio"), cx.f("knee").max(0.0), cx.f("floor").min(0.0)); let dt = 1.0 / s.rate.max(1.0); let (up, down, hold) = (ease(cx.f("attack"), dt), ease(cx.f("release"), dt), cx.f("hold")); let makeup = db(cx.f("makeup").clamp(-60.0, 60.0));
    let quiet = matches!(kind.as_str(), "gate" | "expander"); let limiter = kind == "limiter"; let mut st: Box<St> = cx.take(); if !st.on { st.on = true; st.g = if quiet { floor } else { 0.0 }; }
    let mut deepest = 0f32;
    for i in 0..s.len() {
        let key = side.as_ref().unwrap_or(&s); let l = key.ch.iter().filter_map(|c| c.v.get(i)).fold(0f32, |m, x| m.max(x.abs())); let l = 20.0 * l.max(1e-6).log10(); let want = gain_curve(&kind, l, t, ratio, knee, floor);
        // "Attack" is always the reaction to a loud moment: turning down for a compressor, opening for a gate.
        let loud = if quiet { want > st.g } else { want < st.g };
        if quiet { if want > floor * 0.5 || loud { st.hold = hold; } else if st.hold > 0.0 { st.hold -= dt; deepest = deepest.min(st.g); for c in &mut s.ch { c.v[i] *= db(st.g) * makeup; } continue; } }
        st.g += (want - st.g) * if loud { if limiter { 1.0 } else { up } } else { down }; deepest = deepest.min(st.g);
        for c in &mut s.ch { c.v[i] *= db(st.g) * makeup; }
    }
    cx.put(st); cx.info(format!("{deepest:.1} dB")); ok(s)
}

// ---------- space ----------
#[derive(Default, Clone)] struct Line { q: Vec<f32>, i: usize }
impl Line {
    fn fit(&mut self, n: usize) { if self.q.len() != n { self.q = vec![0.0; n]; self.i = 0; } }
    fn push(&mut self, x: f32) { self.i = (self.i + 1) % self.q.len(); self.q[self.i] = tiny(x); }
    /// The sample written `d` pushes before the newest one, between samples if need be.
    fn read(&self, d: f32) -> f32 { let n = self.q.len(); let d = d.clamp(0.0, (n - 2) as f32); let k = d as usize; let a = self.q[(self.i + n - k) % n]; let b = self.q[(self.i + n - k - 1) % n]; a + (b - a) * (d - k as f32) }
}
/// Rigid-head model: the far ear hears later (Woodworth) and duller (Brown and Duda).
fn ear(angle: f32) -> (f32, f32) {
    const HEAD: f32 = 0.0875; const C: f32 = 343.0; let a = angle.clamp(0.0, PI);
    let delay = HEAD / C * if a < PI / 2.0 { 1.0 - a.cos() } else { a - PI / 2.0 + 1.0 }; (delay * RATE, 1.05 + 0.95 * (a / 150f32.to_radians() * PI).min(PI * 1.2).cos())
}
fn binaural(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { line: Line, z: [[f32; 2]; 2], old: Option<[f32; 5]> }
    let s = sound(cx, 0)?; let x = mono(&s); let (az, el, d) = (cx.f("azimuth").to_radians(), cx.f("elevation").to_radians(), cx.f("distance").clamp(0.0, 1e6)); let n = x.len();
    let lateral = (az.sin() * el.cos()).clamp(-1.0, 1.0); let (l, r) = (ear((-lateral).acos()), ear(lateral.acos())); let to = [l.0, l.1, r.0, r.1, 1.0 / d.max(0.5)];
    let mut st: Box<St> = cx.take(); st.line.fit(256); let from = st.old.unwrap_or(to); st.old = Some(to); let mut o = [vec![0.0; n], vec![0.0; n]]; let w = 2.0 * 343.0 / 0.0875 / (2.0 * RATE);
    for (i, x) in x.iter().enumerate() {
        st.line.push(*x); let u = (i + 1) as f32 / n as f32; let p: [f32; 5] = std::array::from_fn(|k| from[k] + (to[k] - from[k]) * u);
        // One zero, one pole: level at low frequencies, `alpha` times as much at high ones.
        for e in 0..2 { let y = st.line.read(p[e * 2] + 1.0); let al = p[e * 2 + 1]; let z = &mut st.z[e]; let v = ((w + al) * y + (w - al) * z[0] - (w - 1.0) * z[1]) / (w + 1.0); *z = [y, tiny(v)]; o[e][i] = v * p[4]; }
    }
    cx.put(st); let [l, r] = o; ok(stereo(l, r))
}
fn chorus(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { p: f64, lines: HashMap<String, Line>, old: Option<f32> }
    let mut s = sound(cx, 0)?; let k = cx.m("kind").to_string(); let (rate, depth, fb, mix, spread) = (cx.f("rate").clamp(0.0, 100.0) as f64, cx.f("depth").clamp(0.0, 1.0), cx.f("feedback").clamp(-0.95, 0.95), cx.f("mix").clamp(0.0, 1.0), cx.f("spread") as f64);
    // Milliseconds: shortest delay, sweep, voices.
    let (base, sweep, voices) = match k.as_str() { "flanger" => (0.5f32, 6.0f32, 1), "vibrato" => (1.0, 5.0, 1), _ => (12.0, 10.0, 3) }; let (fb, wet, dry) = match k.as_str() { "chorus" => (0.0, mix, 1.0 - mix * 0.5), "vibrato" => (0.0, 1.0, 0.0), _ => (fb, mix, 1.0 - mix * 0.5) };
    let mut st: Box<St> = cx.take(); let d0 = st.old.unwrap_or(depth); st.old = Some(depth); st.lines.retain(|n, _| s.get(n).is_some()); let ms = RATE / 1000.0; let n = s.len(); let p0 = st.p;
    for (c, ch) in s.ch.iter_mut().enumerate() {
        let l = st.lines.entry(ch.name.clone()).or_default(); l.fit(2048);
        for (i, v) in ch.v.iter_mut().enumerate() {
            let p = p0 + rate * i as f64 / RATE as f64 + c as f64 * spread; let dep = d0 + (depth - d0) * (i + 1) as f32 / n as f32; let mut w = 0.0;
            for j in 0..voices { let u = 0.5 + 0.5 * ((p + j as f64 / voices as f64) * std::f64::consts::TAU).sin() as f32; w += l.read((base + sweep * dep * u) * ms); }
            w /= (voices as f32).sqrt(); l.push(*v + w * fb); *v = *v * dry + w * wet;
        }
    }
    st.p = (p0 + rate * n as f64 / RATE as f64).fract(); cx.put(st); ok(s)
}
/// Eight delay lines that feed each other through a matrix which neither adds nor loses energy.
#[derive(Default)] struct Hall { pre: Line, smear: [Line; 4], lines: [Line; 8], damp: [f32; 8], n: [usize; 8] }
impl Hall {
    const LEN: [f32; 8] = [1187.0, 1361.0, 1583.0, 1811.0, 2081.0, 2351.0, 2663.0, 2969.0];
    fn size(&mut self, size: f32) {
        self.pre.fit((RATE * 0.26) as usize); for (l, n) in self.smear.iter_mut().zip([241, 353, 557, 811]) { l.fit(n); }
        for i in 0..8 { self.n[i] = (Self::LEN[i] * (0.25 + size.clamp(0.0, 1.0) * 2.0)) as usize; self.lines[i].fit(7000); }
    }
    fn step(&mut self, x: f32, pre: f32, gain: &[f32; 8], damp: f32) -> [f32; 2] {
        self.pre.push(x); let mut x = self.pre.read(pre);
        for l in &mut self.smear { let n = l.q.len() - 2; let d = l.read(n as f32); let y = d - 0.6 * x; l.push(x + 0.6 * y); x = y; }
        let mut o = [0.0; 8]; for i in 0..8 { let y = self.lines[i].read((self.n[i] - 1) as f32); self.damp[i] = tiny(self.damp[i] + (y - self.damp[i]) * damp); o[i] = self.damp[i] * gain[i]; }
        let sum = o.iter().sum::<f32>() * 0.25; for (i, l) in self.lines.iter_mut().enumerate() { l.push(x * 0.5 + o[i] - sum); }
        [o[0] - o[2] + o[4] - o[6], o[1] - o[3] + o[5] - o[7]].map(|v| v * 0.5)
    }
}
fn reverb(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { h: Hall, mix: Option<f32> }
    let s = sound(cx, 0)?; let x = mono(&s); let [mut l, mut r] = sides(&s); let mut st: Box<St> = cx.take(); st.h.size(cx.f("size")); let t = cx.f("decay").clamp(0.05, 60.0); let gain: [f32; 8] = std::array::from_fn(|i| 10f32.powf(-3.0 * st.h.n[i] as f32 / RATE / t));
    let damp = 1.0 - (-TAU * cx.f("tone").clamp(100.0, 22000.0) / RATE).exp(); let pre = cx.f("predelay").clamp(0.0, 0.25) * RATE; let mix = cx.f("mix").clamp(0.0, 1.0); let m0 = st.mix.replace(mix).unwrap_or(mix); let n = x.len() as f32;
    for (i, x) in x.iter().enumerate() { let w = st.h.step(*x, pre, &gain, damp); let m = m0 + (mix - m0) * (i + 1) as f32 / n; l[i] = l[i] * (1.0 - m) + w[0] * m; r[i] = r[i] * (1.0 - m) + w[1] * m; }
    cx.put(st); ok(stereo(l, r))
}

// ---------- playing files ----------
/// Linear reading of a clip, silent outside it.
fn clip_at(c: &io::Clip, p: f64) -> [f32; 2] { if p < 0.0 || p >= c.l.len() as f64 { return [0.0; 2]; } let k = p as usize; let t = (p - k as f64) as f32; [&c.l, &c.r].map(|v| { let a = v[k]; a + (v.get(k + 1).copied().unwrap_or(0.0) - a) * t }) }
#[derive(Default)] struct Clips { key: String, l: Option<io::Loader>, clip: Option<Arc<io::Clip>> }
impl Clips {
    /// The decoded file, or None while it loads. Offline renders wait for it.
    fn get(&mut self, cx: &Cx, file: &str) -> Result<Option<Arc<io::Clip>>, String> {
        let f = cx.e.file(file); let key = f.display().to_string(); if self.key != key { *self = Clips { key, l: Some(io::Loader::start(f)), clip: None }; }
        if self.clip.is_none() && let Some(l) = &self.l { let got = loop { match l.get() { None if cx.e.offline => std::thread::sleep(std::time::Duration::from_millis(5)), g => break g } }; if let Some(r) = got { self.clip = Some(r.map_err(|e| format!("{file}: {e}"))?); } }
        Ok(self.clip.clone())
    }
}
struct Voice { p: f64, sp: f64, g: f32, fade: f32, dying: bool }
fn audio_play(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { c: Clips, v: Vec<Voice>, high: bool, play: Pulse, stop: Pulse, s: Slice }
    let file = cx.s("file"); if file.trim().is_empty() { return Err("choose a sound file".into()); }
    let mut st: Box<St> = cx.take(); let n = st.s.next(cx.e.abs_time, cx.e.dt); let clip = match st.c.get(cx, &file) { Ok(c) => c, Err(e) => { cx.put(st); return Err(e); } };
    let (g, sp, th, max, vel) = (cx.f("gain"), cx.f("speed").clamp(-16.0, 16.0) as f64, cx.f("threshold"), cx.i("voices").clamp(1, 64) as usize, cx.b("velocity")); let fire = st.play.hit(cx.v("play").num());
    if st.stop.hit(cx.v("stop").num()) { for v in &mut st.v { v.dying = true; } }
    let mut starts: Vec<(usize, f32)> = if fire { vec![(0, 1.0)] } else { vec![] };
    if let Some(c) = cx.sig(0).and_then(|s| s.ch.first()) { let k = c.v.len().max(1); for (i, x) in c.v.iter().enumerate() { let on = *x > th; if on && !st.high { starts.push((i * n.max(1) / k, if vel { finite(*x).clamp(0.0, 4.0) } else { 1.0 })); } st.high = on; } }
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    if let Some(c) = &clip {
        let len = c.l.len() as f64; let mut starts = starts.into_iter().peekable();
        for i in 0..n {
            while let Some((_, vol)) = starts.next_if(|s| s.0 <= i) {
                // Out of voices: the oldest ones fade out quickly rather than stopping with a click.
                let live = st.v.iter().filter(|v| !v.dying).count(); for v in st.v.iter_mut().filter(|v| !v.dying).take((live + 1).saturating_sub(max)) { v.dying = true; } if st.v.len() > 128 { st.v.remove(0); }
                st.v.push(Voice { p: if sp < 0.0 { len - 1.0 } else { 0.0 }, sp, g: vol, fade: 1.0, dying: false });
            }
            for v in &mut st.v { let q = clip_at(c, v.p); l[i] += q[0] * v.g * v.fade * g; r[i] += q[1] * v.g * v.fade * g; v.p += v.sp; if v.dying { v.fade -= 1.0 / 240.0; } }
            st.v.retain(|v| v.fade > 0.0 && v.p >= 0.0 && v.p < len && v.sp != 0.0);
        }
    }
    let m = if clip.is_none() { "loading".to_string() } else { format!("{} playing", st.v.len()) }; cx.put(st); cx.info(m); ok(stereo(l, r))
}
fn audio_movie(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { c: Clips, p: f64, seen: f64, still: f32, s: Slice, g: f32 }
    let t = cx.target("movie").filter(|t| cx.e.g.get(*t).is_some_and(|n| n.ty.ty == "movie_in")).ok_or("choose a movie_in operator")?; let file = cx.e.pstr(t, "file"); if file.trim().is_empty() { return Err("the movie has no file yet".into()); }
    let mut st: Box<St> = cx.take(); let n = st.s.next(cx.e.abs_time, cx.e.dt); let clip = match st.c.get(cx, &file) { Ok(c) => c, Err(e) => { cx.put(st); return Err(e); } }; cx.e.output(t, 0);
    let now = crate::ops::image::movie_clock(cx.e, t).map_or(0.0, |c| c.0); let pos = now + cx.f("offset") as f64; let sp = if cx.e.pstr(t, "mode") == "position" { 1.0 } else { cx.e.pnum(t, "speed").clamp(0.0, 16.0) as f64 };
    // The picture leads. Sound runs on its own and jumps only when it has drifted audibly; a picture that stands still is silent.
    st.still = if (now - st.seen).abs() > 1e-6 { 0.0 } else { st.still + cx.e.dt }; st.seen = now; if (st.p / RATE as f64 - pos).abs() > 0.12 { st.p = pos * RATE as f64; }
    let to = if st.still > 0.15 { 0.0 } else { cx.f("gain") }; let from = st.g; st.g = to; let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    if let Some(c) = &clip && (from != 0.0 || to != 0.0) { for i in 0..n { let g = from + (to - from) * (i + 1) as f32 / n as f32; let q = clip_at(c, st.p); l[i] = q[0] * g; r[i] = q[1] * g; st.p += sp; } }
    let m = if clip.is_none() { "loading".into() } else { format!("{:.2} s", st.p / RATE as f64) }; cx.put(st); cx.info(m); ok(stereo(l, r))
}

// ---------- recording ----------
/// Writes a WAV file on its own thread, so a slow disk cannot hold up the picture.
struct Recorder { tx: Option<SyncSender<Vec<u8>>>, done: Option<std::thread::JoinHandle<Result<(), String>>>, path: PathBuf, ch: usize, bits: u16, n: u64, lost: u64 }
fn wav_header(ch: usize, rate: u32, bits: u16, bytes: u32) -> Vec<u8> {
    let block = ch as u16 * (bits / 8); let mut h = b"RIFF".to_vec(); h.extend((bytes + 36).to_le_bytes()); h.extend(b"WAVEfmt \x10\0\0\0"); h.extend((if bits == 32 { 3u16 } else { 1 }).to_le_bytes()); h.extend((ch as u16).to_le_bytes()); h.extend(rate.to_le_bytes()); h.extend((rate * block as u32).to_le_bytes()); h.extend(block.to_le_bytes()); h.extend(bits.to_le_bytes()); h.extend(b"data"); h.extend(bytes.to_le_bytes()); h
}
impl Recorder {
    /// An existing file is kept: the new one gets a number.
    fn start(p: PathBuf, ch: usize, rate: u32, bits: u16) -> Result<Recorder, String> {
        if p.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("wav")) { return Err("choose a file name that ends in .wav".into()); }
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned(); let (mut path, mut i) = (p.clone(), 1);
        let f = loop { match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) { Ok(f) => break f, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && i < 10_000 => { path = p.with_file_name(format!("{stem}_{i}.wav")); i += 1; } Err(e) => return Err(format!("{}: {e}", path.display())) } };
        let (tx, rx) = sync_channel::<Vec<u8>>(600);
        let done = std::thread::spawn(move || { let go = || -> std::io::Result<()> { use std::io::{Seek, SeekFrom}; let mut w = std::io::BufWriter::new(f); let mut n = 0u32; w.write_all(&wav_header(ch, rate, bits, 0))?; while let Ok(b) = rx.recv() { w.write_all(&b)?; n += b.len() as u32; } w.seek(SeekFrom::Start(0))?; w.write_all(&wav_header(ch, rate, bits, n))?; w.flush() }; go().map_err(|e| e.to_string()) });
        Ok(Recorder { tx: Some(tx), done: Some(done), path, ch, bits, n: 0, lost: 0 })
    }
    fn write(&mut self, s: &Signal, wait: bool) -> Result<(), String> {
        let mut b = Vec::with_capacity(s.len() * self.ch * 4);
        for i in 0..s.len() { for c in 0..self.ch { let x = s.ch.get(c).map_or(0.0, |c| c.v[i]); match self.bits { 32 => b.extend(x.to_le_bytes()), 24 => b.extend(&((x.clamp(-1.0, 1.0) * 8388607.0).round() as i32).to_le_bytes()[..3]), _ => b.extend(((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()) } } }
        let bytes = (self.n + s.len() as u64) * self.ch as u64 * self.bits as u64 / 8; if bytes > 4_200_000_000 { return Err("the recording reached 4 GB, the most a WAV file can hold".into()); }
        use std::sync::mpsc::TrySendError::*; let tx = self.tx.as_ref().ok_or("recording has ended")?;
        match if wait { tx.send(b).map_err(|e| Disconnected(e.0)) } else { tx.try_send(b) } { Ok(()) => { self.n += s.len() as u64; Ok(()) } Err(Full(_)) => { self.lost += s.len() as u64; Ok(()) } Err(Disconnected(_)) => Err(self.finish().err().unwrap_or_else(|| "recording stopped".into())) }
    }
    fn finish(&mut self) -> Result<(), String> { self.tx = None; match self.done.take() { Some(t) => t.join().unwrap_or_else(|_| Err("recording failed".into())), None => Ok(()) } }
}
impl Drop for Recorder { fn drop(&mut self) { let _ = self.finish(); } }
fn audio_record(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { r: Option<Recorder>, err: Option<String> }
    let s = sound(cx, 0)?; let mut st: Box<St> = cx.take(); let on = cx.b("record");
    if !on { st.err = None; if let Some(mut r) = st.r.take() { let e = r.finish(); let lost = if r.lost > 0 { format!(", {} samples lost", r.lost) } else { String::new() }; cx.info(format!("saved {:.1} s{lost}\n{}", r.n as f32 / RATE, r.path.display())); if let Err(e) = e { cx.put(st); return Err(format!("recording failed: {e}")); } } }
    else if st.err.is_none() {
        if s.ch.is_empty() { cx.put(st); return Err("the sound has no channels".into()); }
        if st.r.is_none() { let f = cx.s("file"); let bits = match cx.m("format") { "16-bit" => 16, "24-bit" => 24, _ => 32 }; if f.trim().is_empty() { st.err = Some("choose a file to record to".into()); } else { match Recorder::start(cx.e.file(&f), s.ch.len().min(32), s.rate as u32, bits) { Ok(r) => st.r = Some(r), Err(e) => st.err = Some(e) } } }
        if let Some(r) = &mut st.r { if let Err(e) = r.write(&s, cx.e.offline) { st.err = Some(e); } let n = r.n; cx.info(format!("recording: {:.1} s", n as f32 / RATE)); } if st.err.is_some() { st.r = None; }
    }
    let e = st.err.clone(); cx.put(st); match e { Some(e) => Err(e), None => ok(s) }
}

// ---------- internet streams ----------
struct Stream { child: std::process::Child, q: Arc<Mutex<VecDeque<[f32; 2]>>>, err: Arc<Mutex<String>>, stop: Arc<std::sync::atomic::AtomicBool>, ready: bool }
impl Stream {
    const SCHEMES: [&str; 8] = ["http://", "https://", "rtsp://", "rtmp://", "rtmps://", "srt://", "udp://", "rtp://"];
    fn open(url: &str) -> Result<Stream, String> {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed}; let low = url.to_lowercase(); if !Self::SCHEMES.iter().any(|s| low.starts_with(s)) { return Err("the address must start with http://, https://, rtsp://, rtmp://, srt://, udp:// or rtp://".into()); }
        // The list keeps a remote playlist from naming files on this computer.
        let mut child = std::process::Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-protocol_whitelist", "http,https,httpproxy,tcp,tls,crypto,rtsp,rtmp,rtmps,srt,udp,rtp", "-i", url, "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| io::missing(e, "ffmpeg"))?;
        let err = io::drain(child.stderr.take()); let mut out = child.stdout.take().ok_or("ffmpeg gave no sound")?; let q: Arc<Mutex<VecDeque<[f32; 2]>>> = Default::default(); let stop = Arc::new(AtomicBool::new(false)); let (p, halt) = (q.clone(), stop.clone());
        std::thread::spawn(move || { let mut b = [0u8; 4096]; while !halt.load(Relaxed) && out.read_exact(&mut b).is_ok() {
            if let Ok(mut q) = p.lock() { q.extend(b.chunks_exact(8).map(|b| [f32::from_le_bytes([b[0], b[1], b[2], b[3]]), f32::from_le_bytes([b[4], b[5], b[6], b[7]])])); }
            // Two seconds in hand are enough; the sender waits.
            while !halt.load(Relaxed) && p.lock().is_ok_and(|q| q.len() > RATE as usize * 2) { std::thread::sleep(std::time::Duration::from_millis(10)); } } });
        Ok(Stream { child, q, err, stop, ready: false })
    }
    /// `n` samples, or silence until a third of a second is in hand.
    fn take(&mut self, n: usize) -> Result<Vec<[f32; 2]>, String> {
        let ended = matches!(self.child.try_wait(), Ok(Some(_))); let mut q = self.q.lock().map_err(|_| "the stream failed")?;
        if q.is_empty() && ended { let e = io::last_line(&self.err); return Err(if e.is_empty() { "the stream ended".into() } else { format!("stream: {e}") }); }
        if q.len() < n && !ended { self.ready = false; } else if q.len() > RATE as usize / 3 || ended { self.ready = true; }
        Ok(if self.ready { (0..n).map(|_| q.pop_front().unwrap_or([0.0; 2])).collect() } else { vec![[0.0; 2]; n] })
    }
}
impl Drop for Stream { fn drop(&mut self) { self.stop.store(true, std::sync::atomic::Ordering::Relaxed); let _ = self.child.kill(); let _ = self.child.wait(); } }
fn audio_stream(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { k: Keep<Stream>, s: Slice }
    if !cx.b("on") { return off(cx, "audio stream"); }
    let (u, g, now) = (cx.s("url").trim().to_string(), cx.f("gain"), cx.e.abs_time); let mut st: Box<St> = cx.take(); let n = st.s.next(now, cx.e.dt);
    let r = match st.k.open(u.clone(), now, || Stream::open(&u)) { Ok(s) => match s.take(n) { Ok(v) => Ok((v, s.ready)), Err(e) => { st.k.lost(e.clone(), now); Err(e) } }, Err(e) => Err(e) };
    cx.put(st); let (v, ready) = r?; cx.info(if ready { "playing" } else { "buffering" }.into()); ok(stereo(v.iter().map(|x| finite(x[0]) * g).collect(), v.iter().map(|x| finite(x[1]) * g).collect()))
}

// ---------- listening ----------
/// Fundamental frequency and clarity (0 to 1) of `w`, from how well it matches a shifted copy of itself.
fn find_pitch(p: &mut rustfft::FftPlanner<f32>, w: &[f32], lo: f32, hi: f32) -> Option<(f32, f32)> {
    use rustfft::num_complex::Complex; let n = w.len(); let mean = w.iter().sum::<f32>() / n as f32; let w: Vec<f32> = w.iter().map(|x| x - mean).collect();
    let mut b: Vec<Complex<f32>> = w.iter().map(|x| Complex::new(*x, 0.0)).collect(); b.resize(n * 2, Complex::default()); p.plan_fft_forward(n * 2).process(&mut b); for c in &mut b { *c = Complex::new(c.norm_sqr(), 0.0); } p.plan_fft_inverse(n * 2).process(&mut b);
    // Normalized by the energy of both halves, so 1 means a perfect repeat at any loudness.
    let mut m: f32 = 2.0 * w.iter().map(|x| x * x).sum::<f32>(); if m < 1e-7 { return None; }
    let last = ((RATE / lo.max(20.0)) as usize + 2).min(n * 3 / 4); let mut v = Vec::with_capacity(last); for t in 0..last { v.push(if m > 1e-9 { 2.0 * b[t].re / (2 * n) as f32 / m } else { 0.0 }); m -= w[t] * w[t] + w[n - 1 - t] * w[n - 1 - t]; }
    let first = v.iter().position(|x| *x < 0.0)?.max((RATE / hi.max(30.0)) as usize).max(1); let mut peaks: Vec<(f32, f32)> = vec![];
    for t in first..last.saturating_sub(1) { let (a, y, c) = (v[t - 1], v[t], v[t + 1]); if y > 0.0 && y > a && y >= c { let d = a - 2.0 * y + c; let k = if d.abs() > 1e-12 { 0.5 * (a - c) / d } else { 0.0 }; peaks.push((t as f32 + k, y - 0.25 * (a - c) * k)); } }
    // The first peak nearly as good as the best is the period; later ones are its multiples.
    let best = peaks.iter().map(|p| p.1).fold(0.0, f32::max); let (t, c) = *peaks.iter().find(|p| p.1 >= best * 0.93)?; Some((RATE / t, c.clamp(0.0, 1.0)))
}
fn pitch(cx: &mut Cx) -> Res {
    #[derive(Default)] struct St { q: VecDeque<f32>, p: Option<rustfft::FftPlanner<f32>>, hz: f32 }
    let s = sound(cx, 0)?; let mut st: Box<St> = cx.take(); st.q.extend(mono(&s)); while st.q.len() > 4096 { st.q.pop_front(); }
    let w: Vec<f32> = st.q.iter().copied().collect(); let level = if w.is_empty() { 0.0 } else { (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt() }; let (lo, hi) = (cx.f("lowest"), cx.f("highest"));
    let r = if w.len() < 4096 || level < db(cx.f("silence")) { None } else { find_pitch(st.p.get_or_insert_with(rustfft::FftPlanner::new), &w, lo, hi) }; let clear = r.filter(|r| r.1 >= cx.f("clarity") && r.0 >= lo && r.0 <= hi); if let Some(c) = clear { st.hz = c.0; }
    let hz = st.hz; cx.put(st); let note = if hz > 0.0 { 69.0 + 12.0 * (hz / 440.0).log2() } else { 0.0 };
    ok(Signal::single(fps(cx.e), [("hz", hz), ("note", note), ("cents", (note - note.round()) * 100.0), ("clarity", r.map_or(0.0, |r| r.1)), ("active", clear.is_some() as u8 as f32), ("level", level)].map(|(n, v)| (n.to_string(), v))))
}
/// Finds the starts of sounds from sudden rises in the spectrum, and the tempo from how they repeat.
struct Listener { q: VecDeque<f32>, p: rustfft::FftPlanner<f32>, old: Vec<f32>, flux: VecDeque<f32>, wait: f32, bpm: f32, phase: f64, count: u32, tempo_in: usize }
impl Default for Listener { fn default() -> Self { Listener { q: VecDeque::new(), p: rustfft::FftPlanner::new(), old: vec![], flux: VecDeque::new(), wait: 0.0, bpm: 0.0, phase: 0.0, count: 0, tempo_in: 0 } } }
impl Listener {
    const HOP: usize = 512; const WIN: usize = 1024; const HZ: f32 = RATE / Self::HOP as f32;
    /// One hop: (onset, strength, beat).
    fn hop(&mut self, range: (f32, f32), sense: f32, gap: f32, tempo: (f32, f32)) -> (bool, f32, bool) {
        use rustfft::num_complex::Complex; let n = Self::WIN; let mut b: Vec<Complex<f32>> = self.q.iter().take(n).enumerate().map(|(i, x)| Complex::new(x * (0.5 - 0.5 * (TAU * i as f32 / n as f32).cos()), 0.0)).collect(); self.p.plan_fft_forward(n).process(&mut b); self.q.drain(..Self::HOP);
        let bin = RATE / n as f32; let (a, z) = ((range.0 / bin) as usize, ((range.1 / bin).ceil() as usize).clamp(2, n / 2)); let a = a.min(z - 1); let m: Vec<f32> = b[a..z].iter().map(|c| (c.norm() * 4.0 / n as f32 * 300.0 + 1.0).ln()).collect();
        let flux = if self.old.len() == m.len() { m.iter().zip(&self.old).map(|(x, o)| (x - o).max(0.0)).sum::<f32>() / m.len() as f32 } else { 0.0 }; self.old = m; self.flux.push_back(flux); while self.flux.len() > (Self::HZ * 6.0) as usize { self.flux.pop_front(); }
        // Compared with the last half second; the more sensitive, the smaller the rise that counts.
        let near: Vec<f32> = self.flux.iter().rev().skip(1).take((Self::HZ * 0.5) as usize).copied().collect(); let mean = near.iter().sum::<f32>() / near.len().max(1) as f32; let limit = mean * (1.0 + 3.0 * (1.0 - sense)) + 0.02 + 0.3 * (1.0 - sense).powi(2);
        self.wait -= 1.0 / Self::HZ; let onset = flux > limit && self.wait <= 0.0; if onset { self.wait = gap; self.count = self.count.wrapping_add(1); }
        self.tempo_in += 1; if self.tempo_in >= 47 && self.flux.len() as f32 > Self::HZ * 3.0 { self.tempo_in = 0; self.tempo(tempo); }
        let mut beat = false; if self.bpm > 0.0 { self.phase += (self.bpm / 60.0 / Self::HZ) as f64; if onset { let e = self.phase - self.phase.round(); if e.abs() < 0.25 { let was = self.phase; self.phase -= e * 0.3; if was >= 1.0 && self.phase < 1.0 { self.phase = 1.0; } } } if self.phase >= 1.0 { self.phase -= 1.0; beat = true; } }
        (onset, flux, beat)
    }
    fn tempo(&mut self, (lo, hi): (f32, f32)) {
        let n = self.flux.len(); let mean = self.flux.iter().sum::<f32>() / n as f32; let v: Vec<f32> = self.flux.iter().map(|x| x - mean).collect();
        // Blurred a little, so beats that fall between two hops still line up.
        let v: Vec<f32> = (0..n).map(|i| [1.0, 4.0, 6.0, 4.0, 1.0].iter().enumerate().map(|(k, w)| w / 16.0 * v.get((i + k).wrapping_sub(2)).copied().unwrap_or(0.0)).sum()).collect(); let e = v.iter().map(|x| x * x).sum::<f32>(); if e < 1e-4 { self.bpm = 0.0; return; }
        let r = |l: usize| v[l..].iter().zip(&v).map(|(a, b)| a * b).sum::<f32>() / e; let (a, z) = ((60.0 * Self::HZ / hi.max(30.0)) as usize, ((60.0 * Self::HZ / lo.max(20.0)).ceil() as usize).min(n / 2)); if z <= a + 1 { return; }
        // Beats repeat at every multiple of their length; a mild preference for 120 settles the octave.
        let score = |l: usize| { let t = (60.0 * Self::HZ / l as f32 / 120.0).log2(); (r(l) + 0.5 * r((l * 2).min(n - 1))) * (-0.5 * (t / 1.2).powi(2)).exp() }; let Some(l) = (a.max(2)..=z).max_by(|x, y| score(*x).total_cmp(&score(*y))) else { return }; if r(l) < 0.1 { self.bpm = 0.0; return; }
        // Measure over several beats: the longer the ruler, the finer the reading.
        let mut lag = l as f32; for k in [1.0, 2.0, 4.0] { let c = (lag * k).round() as usize; if c + 3 >= n * 3 / 4 { break; } let c = (c.saturating_sub(2).max(1)..=c + 2).max_by(|x, y| r(*x).total_cmp(&r(*y))).unwrap_or(c); let (p, q, s) = (r(c - 1), r(c), r(c + 1)); let d = p - 2.0 * q + s; lag = (c as f32 + if d < -1e-9 { (0.5 * (p - s) / d).clamp(-0.5, 0.5) } else { 0.0 }) / k; }
        let b = 60.0 * Self::HZ / lag; self.bpm = if self.bpm > 0.0 && (b / self.bpm - 1.0).abs() < 0.04 { self.bpm + (b - self.bpm) * 0.3 } else { b };
    }
}
fn onset(cx: &mut Cx) -> Res {
    let s = sound(cx, 0)?; let mut st: Box<Listener> = cx.take(); st.q.extend(mono(&s)); let range = match cx.m("range") { "bass" => (30.0, 160.0), "middle" => (160.0, 2500.0), "treble" => (2500.0, 14000.0), _ => (30.0, 14000.0) }; let (se, gap, t) = (cx.f("sensitivity").clamp(0.0, 1.0), cx.f("gap").max(0.0), (cx.f("slowest"), cx.f("fastest")));
    let (mut on, mut strength, mut beat) = (false, 0f32, false); while st.q.len() >= Listener::WIN { let (o, f, b) = st.hop(range, se, gap, t); on |= o; beat |= b; strength = strength.max(f); }
    let v = [("onset", on as u8 as f32), ("strength", strength), ("count", (st.count % (1 << 20)) as f32), ("bpm", st.bpm), ("beat", beat as u8 as f32), ("phase", st.phase as f32)]; cx.put(st); ok(Signal::single(fps(cx.e), v.map(|(n, v)| (n.to_string(), v))))
}

pub fn register(v: &mut Vec<OpDef>) {
    let a = "Audio"; let o = |ty, help, f: CookFn| def(S, ty, a, help, f).always();
    let mut eq = o("audio_eq", "An equalizer with four free bands, each a bell, shelf, cut or notch.", parametric).ins(1, 1);
    // Each band starts on the shape most used at its place.
    for (i, (f, first)) in [(80.0, "low-shelf"), (400.0, "bell"), (2500.0, "bell"), (8000.0, "high-shelf")].into_iter().enumerate() { let n = i + 1; let menu = format!("{first} {}", SHAPES.split(' ').filter(|s| *s != first).collect::<Vec<_>>().join(" ")); eq = eq.menu(&format!("kind{n}"), &format!("Band {n}"), &menu).f(&format!("freq{n}"), "Frequency", f, 20.0, 20000.0).f(&format!("gain{n}"), "Gain (dB)", 0.0, -24.0, 24.0).f(&format!("q{n}"), "Sharpness", 0.7, 0.1, 10.0); }
    let mut bands = o("audio_band_eq", "Ten sliders, one per octave from 31 Hz to 16 kHz.", graphic).ins(1, 1); for (i, f) in OCTAVES.iter().enumerate() { bands = bands.f(&format!("band{i}"), &if *f < 1000.0 { format!("{} Hz (dB)", f.round()) } else { format!("{} kHz (dB)", f / 1000.0) }, 0.0, -18.0, 18.0); }
    v.extend([
        eq.f("output", "Output (dB)", 0.0, -24.0, 24.0), bands.f("output", "Output (dB)", 0.0, -24.0, 24.0),
        o("audio_dynamics", "Evens out loudness: compressor, limiter, gate or expander. Input 2, if connected, is what it listens to.", dynamics).ins(1, 2).menu("kind", "Type", "compressor limiter gate expander").f("threshold", "Threshold (dB)", -20.0, -60.0, 0.0).f("ratio", "Ratio", 4.0, 1.0, 20.0).f("knee", "Soft knee (dB)", 6.0, 0.0, 24.0).f("attack", "Attack", 0.01, 0.0, 0.5).f("release", "Release", 0.15, 0.0, 2.0).f("hold", "Gate hold", 0.05, 0.0, 1.0).f("floor", "Gate floor (dB)", -60.0, -90.0, 0.0).f("makeup", "Output (dB)", 0.0, -24.0, 24.0),
        o("audio_binaural", "Places a sound around the listener's head, for headphones. A simple head model: left, right and distance are clear, front and back sound alike.", binaural).ins(1, 1).f("azimuth", "Angle (90 = right)", 45.0, -180.0, 180.0).f("elevation", "Height angle", 0.0, -90.0, 90.0).f("distance", "Distance", 1.0, 0.5, 20.0),
        o("audio_reverb", "The echo of a room, from closet to cathedral.", reverb).ins(1, 1).f("size", "Room size", 0.5, 0.0, 1.0).f("decay", "Decay (seconds)", 2.0, 0.1, 15.0).f("tone", "Tone (Hz)", 6000.0, 500.0, 18000.0).f("predelay", "Delay before (seconds)", 0.01, 0.0, 0.25).f("mix", "Mix", 0.3, 0.0, 1.0),
        o("audio_chorus", "Thickens a sound with wavering copies: chorus, flanger or vibrato.", chorus).ins(1, 1).menu("kind", "Type", "chorus flanger vibrato").f("rate", "Rate", 0.6, 0.01, 10.0).f("depth", "Depth", 0.5, 0.0, 1.0).f("feedback", "Flanger feedback", 0.5, -0.95, 0.95).f("mix", "Mix", 0.5, 0.0, 1.0).f("spread", "Phase between sides", 0.25, 0.0, 1.0),
        o("audio_play", "Plays a sample each time its input rises, overlapping if needed.", audio_play).ins(0, 1).file("file", "File").pulse("play", "Play").pulse("stop", "Stop all").f("speed", "Speed", 1.0, -4.0, 4.0).f("gain", "Gain", 1.0, 0.0, 4.0).f("threshold", "Threshold", 0.5, 0.0, 1.0).tog("velocity", "Input sets the loudness", false).int("voices", "Most at once", 8, 1, 64),
        o("audio_movie", "The sound of the video a movie_in operator is playing, kept in step with the picture.", audio_movie).op("movie", "Movie").f("gain", "Gain", 1.0, 0.0, 4.0).f("offset", "Offset (seconds)", 0.0, -1.0, 1.0),
        def(S, "audio_file_out", a, "Records its input to a WAV file. An existing file is never replaced: the new one gets a number.", audio_record).ins(1, 1).active().tog("record", "Record", false).file("file", "File (.wav)").menu("format", "Format", "24-bit 16-bit float"),
        o("audio_stream_in", "Internet radio and other network sound, received by ffmpeg.", audio_stream).tog("on", "Active", false).str("url", "Address", "").f("gain", "Gain", 1.0, 0.0, 4.0),
        o("audio_pitch", "Finds the note being sung or played: one voice at a time.", pitch).ins(1, 1).f("lowest", "Lowest (Hz)", 60.0, 20.0, 500.0).f("highest", "Highest (Hz)", 1500.0, 200.0, 4000.0).f("clarity", "Clarity needed", 0.8, 0.0, 1.0).f("silence", "Ignore below (dB)", -50.0, -90.0, 0.0),
        o("audio_onset", "Detects hits and note starts, and follows the tempo. The tempo needs a few seconds of steady rhythm.", onset).ins(1, 1).menu("range", "Listen to", "all bass middle treble").f("sensitivity", "Sensitivity", 0.5, 0.0, 1.0).f("gap", "Shortest gap (seconds)", 0.08, 0.0, 0.5).f("slowest", "Slowest tempo", 70.0, 30.0, 120.0).f("fastest", "Fastest tempo", 180.0, 90.0, 300.0),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::*;
    use crate::graph::{NodeId, ROOT};
    fn tmp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("petd-audio-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); d.join(n) }
    fn tone(e: &mut Engine, hz: f64, amp: f64) -> NodeId { let i = add(e, "audio_osc", &[]); setn(e, i, "freq", hz); setn(e, i, "amp", amp); i }
    /// `n` frames of output, joined.
    fn play(e: &mut Engine, i: NodeId, n: usize) -> Signal { let mut o = Signal::default(); for _ in 0..n { e.step(1.0 / 60.0); let s = sig(e, i); if o.ch.is_empty() { o = (*s).clone(); } else { for (a, b) in o.ch.iter_mut().zip(&s.ch) { a.v.extend(&b.v); } } e.finish(); } o }
    fn rms(v: &[f32]) -> f32 { (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt() }
    fn gain(e: &mut Engine, i: NodeId, amp: f32) -> f32 { play(e, i, 30); 20.0 * (rms(&play(e, i, 30).ch[0].v) / (amp / 2f32.sqrt())).log10() }

    #[test] fn equalizers() {
        let mut e = eng();
        for (hz, want) in [(1000.0, 12.0), (60.0, -6.0), (15000.0, 0.0)] { let t = tone(&mut e, hz, 0.1); let q = add(&mut e, "audio_eq", &[t]); setn(&mut e, q, "freq2", 1000.0); setn(&mut e, q, "gain2", 12.0); setn(&mut e, q, "q2", 2.0); setn(&mut e, q, "freq1", 200.0); setn(&mut e, q, "gain1", -6.0); let g = gain(&mut e, q, 0.1); assert!((g - want).abs() < 0.8, "{hz}: {g}"); }
        let t = tone(&mut e, 4000.0, 0.1); let q = add(&mut e, "audio_band_eq", &[t]); assert!(gain(&mut e, q, 0.1).abs() < 0.05, "flat by default"); setn(&mut e, q, "band7", -12.0); let g = gain(&mut e, q, 0.1); assert!((g + 12.0).abs() < 0.3, "{g}");
        let t = tone(&mut e, 100.0, 0.1); let q = add(&mut e, "audio_eq", &[t]); txt(&mut e, q, "kind1", "low-cut"); setn(&mut e, q, "freq1", 1000.0); assert!(gain(&mut e, q, 0.1) < -35.0);
    }
    #[test] fn dynamics_curves() {
        assert_eq!(gain_curve("compressor", 0.0, -20.0, 4.0, 0.0, 0.0), -15.0); assert_eq!(gain_curve("compressor", -30.0, -20.0, 4.0, 6.0, 0.0), 0.0); assert!((gain_curve("compressor", -20.0, -20.0, 4.0, 8.0, 0.0) + 0.75).abs() < 1e-5); assert_eq!(gain_curve("expander", -30.0, -20.0, 2.0, 0.0, -60.0), -10.0);
        let mut e = eng(); let t = tone(&mut e, 1000.0, 0.8); let d = add(&mut e, "audio_dynamics", &[t]); let g = gain(&mut e, d, 0.8); assert!((-16.0..-9.0).contains(&g), "compressed by {g}");
        txt(&mut e, d, "kind", "limiter"); setn(&mut e, d, "threshold", -12.0); let m = play(&mut e, d, 20).ch[0].v.iter().fold(0f32, |m, x| m.max(x.abs())); assert!((0.2..=0.2513).contains(&m), "{m}");
        let q = tone(&mut e, 1000.0, 0.01); let k = add(&mut e, "audio_dynamics", &[q]); txt(&mut e, k, "kind", "gate"); assert!(gain(&mut e, k, 0.01) < -55.0); setn(&mut e, k, "threshold", -50.0); assert!(gain(&mut e, k, 0.01).abs() < 0.3, "opens");
        // Ducking: the quiet tone is turned down by the loud one on input 2.
        setn(&mut e, k, "threshold", -20.0); txt(&mut e, k, "kind", "compressor"); e.g.connect(t, 0, k, 1).unwrap(); assert!(gain(&mut e, k, 0.01) < -9.0);
    }
    #[test] fn head_model() {
        let mut e = eng(); let t = tone(&mut e, 6000.0, 0.3); let b = add(&mut e, "audio_binaural", &[t]); setn(&mut e, b, "azimuth", 90.0); play(&mut e, b, 10); let s = play(&mut e, b, 10); let (l, r) = (rms(&s.ch[0].v), rms(&s.ch[1].v)); assert!(r > l * 3.0, "treble is shadowed: {l} {r}");
        setn(&mut e, b, "azimuth", 0.0); play(&mut e, b, 10); let s = play(&mut e, b, 10); assert!(s.ch[0].v.iter().zip(&s.ch[1].v).all(|(a, b)| (a - b).abs() < 1e-4), "ahead is centred"); let near = rms(&s.ch[0].v); setn(&mut e, b, "distance", 4.0); play(&mut e, b, 5); let far = rms(&play(&mut e, b, 5).ch[0].v); assert!((near / far - 4.0).abs() < 0.1);
        let ms = (ear(PI / 2.0 + PI / 2.0).0 - ear(0.0).0) / RATE * 1000.0; assert!((0.6..0.7).contains(&ms), "{ms}");
    }
    #[test] fn hall_decays() {
        let mut h = Hall::default(); h.size(0.5); let t = 1.0; let g: [f32; 8] = std::array::from_fn(|i| 10f32.powf(-3.0 * h.n[i] as f32 / RATE / t)); let mut o = vec![]; for i in 0..96000 { o.push(h.step((i == 0) as u8 as f32, 0.0, &g, 1.0)); }
        let e = |a: usize| rms(&o[a..a + 4800].iter().map(|x| x[0]).collect::<Vec<_>>()); let drop = 20.0 * (e(14400) / e(38400)).log10(); assert!((drop - 30.0).abs() < 4.0, "half a second of a one-second decay is 30 dB, got {drop}"); assert!(o.iter().any(|x| (x[0] - x[1]).abs() > 1e-3), "wide");
        let mut e = eng(); let t = tone(&mut e, 300.0, 0.5); let r = add(&mut e, "audio_reverb", &[t]); setn(&mut e, r, "decay", 15.0); setn(&mut e, r, "mix", 1.0); let s = play(&mut e, r, 300); assert!(s.ch[0].v.iter().all(|x| x.abs() < 10.0)); setn(&mut e, r, "mix", 0.0); play(&mut e, r, 1); let s = play(&mut e, r, 5); assert!((rms(&s.ch[0].v) - 0.3535).abs() < 0.02);
    }
    #[test] fn chorus_kinds() {
        let mut e = eng(); let t = tone(&mut e, 1000.0, 0.5); let c = add(&mut e, "audio_chorus", &[t]);
        for k in ["chorus", "flanger", "vibrato"] { txt(&mut e, c, "kind", k); let s = play(&mut e, c, 90); let v = &s.ch[0].v; let max = v.iter().fold(0f32, |m, x| m.max(x.abs())); assert!(max > 0.2 && max < 1.6, "{k} {max}"); let jump = v[8000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max); assert!(jump < 0.25, "{k} clicks: {jump}"); }
        setn(&mut e, c, "mix", 0.0); txt(&mut e, c, "kind", "chorus"); play(&mut e, c, 2); assert!((rms(&play(&mut e, c, 10).ch[0].v) - 0.3535).abs() < 0.01, "dry");
    }
    #[test] fn pitch_and_onsets() {
        let mut e = eng(); for (k, hz) in [("sine", 220.0), ("saw", 440.0), ("square", 97.0), ("triangle", 880.0)] { let t = tone(&mut e, hz, 0.3); txt(&mut e, t, "kind", k); let p = add(&mut e, "audio_pitch", &[t]); for _ in 0..12 { tick(&mut e); sig(&mut e, p); } let s = sig(&mut e, p); let got = s.val("hz").unwrap() as f64; assert!((got / hz - 1.0).abs() < 0.005, "{k} {hz}: {got}"); assert_eq!(s.val("active"), Some(1.0)); if hz == 440.0 { assert!((s.val("note").unwrap() - 69.0).abs() < 0.05); } }
        let t = tone(&mut e, 220.0, 0.3); txt(&mut e, t, "kind", "white"); let p = add(&mut e, "audio_pitch", &[t]); for _ in 0..12 { tick(&mut e); sig(&mut e, p); } assert_eq!(sig(&mut e, p).val("active"), Some(0.0), "noise has no pitch");
        // Clicks at exact tempos.
        for bpm in [90.0, 128.0, 150.0] { let mut l = Listener::default(); let every = (RATE * 60.0 / bpm) as usize; let (mut ons, mut beats) = (0, 0); for i in 0..RATE as usize * 10 { let k = i % every; l.q.push_back(if k < 2400 { (i as f32 * 0.9).sin() * 0.7 * (-(k as f32) / 400.0).exp() } else { 0.0 }); if l.q.len() >= Listener::WIN { let (o, _, b) = l.hop((30.0, 14000.0), 0.5, 0.08, (70.0, 180.0)); ons += o as i32; if i > RATE as usize * 5 { beats += b as i32; } } }
            let want = (10.0 * bpm / 60.0) as i32; assert!((ons - want).abs() <= 1, "{bpm}: {ons} hits, {want} played"); assert!((l.bpm - bpm).abs() < 1.5, "{bpm}: heard {}", l.bpm); assert!((beats - want / 2).abs() <= 2, "{bpm}: {beats} beats"); }
        let q = tone(&mut e, 300.0, 0.0); let o = add(&mut e, "audio_onset", &[q]); let mut c = 0.0; for _ in 0..60 { tick(&mut e); c = sig(&mut e, o).val("count").unwrap(); } assert_eq!(c, 0.0, "silence has no hits");
    }
    #[test] fn record_then_play() {
        let mut e = eng(); e.offline = true; e.project_dir = tmp("").to_path_buf(); let t = tone(&mut e, 500.0, 0.5); let g = add(&mut e, "audio_gain", &[t]); let r = add(&mut e, "audio_file_out", &[g]);
        for (f, bits) in [("16-bit", 16u16), ("24-bit", 24), ("float", 32)] {
            let n = format!("t{bits}.wav"); let _ = std::fs::remove_file(tmp(&n)); txt(&mut e, r, "file", &n); txt(&mut e, r, "format", f); setn(&mut e, r, "record", 1.0); for _ in 0..30 { tick(&mut e); } setn(&mut e, r, "record", 0.0); tick(&mut e); assert_eq!(e.error(r), None);
            let b = std::fs::read(tmp(&n)).unwrap(); assert_eq!(b.len(), 44 + 24000 * 2 * bits as usize / 8); assert_eq!(b[..44], wav_header(2, 48000, bits, b.len() as u32 - 44)); let c = io::decode_audio(&tmp(&n)).unwrap(); assert_eq!(c.l.len(), 24000); assert!((rms(&c.l) - 0.3535).abs() < 0.01);
        }
        setn(&mut e, r, "record", 1.0); tick(&mut e); setn(&mut e, r, "record", 0.0); tick(&mut e); assert!(tmp("t32_1.wav").exists(), "the first take is kept"); txt(&mut e, r, "file", "x.mp3"); setn(&mut e, r, "record", 1.0); tick(&mut e); assert!(e.error(r).unwrap().contains(".wav"));
        let k = add(&mut e, "constant_signal", &[]); let p = add(&mut e, "audio_play", &[k]); txt(&mut e, p, "file", "t16.wav"); assert_eq!(rms(&play(&mut e, p, 5).ch[0].v), 0.0); setn(&mut e, k, "value0", 1.0); let s = play(&mut e, p, 60); let v = &s.ch[0].v; assert!((rms(&v[..23000]) - 0.3535).abs() < 0.01); assert_eq!(rms(&v[24100..]), 0.0, "plays once");
        setn(&mut e, p, "voices", 2.0); setn(&mut e, p, "speed", 0.1); for _ in 0..5 { e.pulse(p, "play"); play(&mut e, p, 2); } assert_eq!(e.rt[&p].info, "2 playing"); e.pulse(p, "stop"); play(&mut e, p, 2); assert_eq!(e.rt[&p].info, "0 playing");
        for b in [16, 24, 32] { let _ = std::fs::remove_file(tmp(&format!("t{b}.wav"))); } let _ = std::fs::remove_file(tmp("t32_1.wav"));
    }
    #[test] fn movie_sound() {
        let f = tmp("av.mkv"); assert!(std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red:s=16x16:r=30:d=2", "-f", "lavfi", "-i", "sine=440:d=1,apad=whole_dur=2", "-c:v", "ffv1", "-c:a", "pcm_s16le"]).arg(&f).status().unwrap().success());
        let mut e = eng(); e.offline = true; let m = e.g.create(ROOT, "movie_in", Some("mv"), [0.0; 2]).unwrap(); txt(&mut e, m, "file", f.to_str().unwrap()); let a = add(&mut e, "audio_movie", &[]); txt(&mut e, a, "movie", "mv");
        let s = play(&mut e, a, 100); let v = &s.ch[0].v; assert!(rms(&v[8000..40000]) > 0.05); assert!(rms(&v[56000..72000]) < 0.001, "the second half is silent"); setn(&mut e, m, "play", 0.0); play(&mut e, a, 40); e.pulse(m, "cue"); play(&mut e, a, 20); assert_eq!(rms(&play(&mut e, a, 5).ch[0].v), 0.0, "a paused picture is silent"); std::fs::remove_file(f).unwrap();
    }
    #[test] fn streams() {
        let mut e = eng(); let a = add(&mut e, "audio_stream_in", &[]); setn(&mut e, a, "on", 1.0); for bad in ["", "file:///etc/passwd", "-i x", "concat:a"] { txt(&mut e, a, "url", bad); tick(&mut e); e.output(a, 0); assert!(e.error(a).unwrap().contains("must start with")); }
        let n = 48000 * 4u32; let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let url = format!("http://{}/a.wav", srv.local_addr().unwrap());
        std::thread::spawn(move || { let (mut s, _) = srv.accept().unwrap(); let _ = s.read(&mut [0; 2048]); let mut b = format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", n + 44).into_bytes(); b.extend(wav_header(2, 48000, 16, n)); for i in 0..n / 4 { let x = ((i as f32 * 0.05).sin() * 9000.0) as i16; b.extend(x.to_le_bytes()); b.extend(x.to_le_bytes()); } let _ = s.write_all(&b); });
        txt(&mut e, a, "url", &url); let mut heard = 0; until(&mut e, "stream", |e| { e.output(a, 0); if let Out::Signal(s) = e.output(a, 0) && s.ch.first().is_some_and(|c| rms(&c.v) > 0.1) { heard += 1; } heard > 20 });
        until(&mut e, "end", |e| { e.output(a, 0); e.error(a) == Some("the stream ended") });
    }
}
