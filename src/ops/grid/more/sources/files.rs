//! Sound files: a sampler, and a player for tiny grains.
use super::*;
use std::{path::Path, sync::{Mutex, OnceLock}};

/// Loaded files by name and date, so that all voices use the same copy. Two that nobody uses stay for a while.
pub type Shelf<T> = Mutex<Vec<(String, Result<Arc<T>, String>)>>;
pub fn shared<T>(shelf: &Shelf<T>, path: &str, load: impl Fn(&Path) -> Result<T, String>) -> Result<Arc<T>, String> {
    let p = Path::new(path); let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); let m = std::fs::metadata(p).ok().filter(|m| m.is_file()).ok_or_else(|| format!("{name}: file not found"))?; let key = format!("{path}|{}|{:?}", m.len(), m.modified().ok());
    let mut all = shelf.lock().unwrap_or_else(|e| e.into_inner()); if let Some(x) = all.iter().find(|x| x.0 == key) { return x.1.clone(); }
    let got = load(p).map(Arc::new).map_err(|e| format!("{name}: {e}")); all.push((key, got.clone()));
    let idle = |x: &(String, Result<Arc<T>, String>)| x.1.as_ref().map_or(true, |a| Arc::strong_count(a) == 1); while all.iter().filter(|x| idle(x)).count() > 2 { let k = all.iter().position(idle).unwrap_or(0); all.remove(k); } got
}
/// Longer files are cut here.
const LONGEST: usize = 180 * RATE as usize;
/// A sound, and the same sound at half, a quarter ... of the sample rate for playing it fast.
pub struct Tape { d: Vec<Vec<St>> }
impl Tape {
    pub fn new(first: Vec<St>) -> Tape {
        let taps: Vec<f32> = (0..4).map(|k| { let x = (k * 2 + 1) as f32; (if k % 2 == 0 { 1.0 } else { -1.0 }) / (PI * x) * (0.5 + 0.5 * (PI * x / 9.0).cos()) }).collect(); let g = 0.5 / (0.5 + 2.0 * taps.iter().sum::<f32>()); let mut d = vec![first];
        while d.len() < 6 && d.last().unwrap().len() > 64 { let a = d.last().unwrap(); let at = |k: isize| if k < 0 { [0.0; 2] } else { a.get(k as usize).copied().unwrap_or_default() }; let b = (0..a.len() / 2).map(|j| { let c = (j * 2) as isize; let m = at(c); let mut y = [m[0] * 0.5, m[1] * 0.5]; for (k, t) in taps.iter().enumerate() { let o = (k * 2 + 1) as isize; let (l, r) = (at(c - o), at(c + o)); y[0] += (l[0] + r[0]) * t; y[1] += (l[1] + r[1]) * t; } [y[0] * g * 2.0, y[1] * g * 2.0] }).collect(); d.push(b); }
        Tape { d }
    }
    pub fn len(&self) -> usize { self.d[0].len() }
    fn at(&self, l: usize, x: f64) -> St { let v = &self.d[l]; let k = x.floor(); let f = (x - k) as f32; let k = k as isize; let y = |j: isize| if k + j < 0 { [0.0; 2] } else { v.get((k + j) as usize).copied().unwrap_or_default() }; let (a, b, c, d) = (y(-1), y(0), y(1), y(2)); both(|s| bend(a[s], b[s], c[s], d[s], f)) }
    /// The sound at a place in samples, when moving `step` samples at a time.
    pub fn read(&self, x: f64, step: f32) -> St {
        let q = step.abs(); if q <= 1.001 { return self.at(0, x); } let q = q.log2().min((self.d.len() - 1) as f32 - 1e-3).max(0.0); let l = q as usize; let near = ((q - l as f32) * 4.0).min(1.0); if l + 1 >= self.d.len() { return self.at(l, x / (1u32 << l) as f64); }
        let b = self.at(l + 1, x / (2u32 << l) as f64); if near >= 1.0 { return b; } let a = self.at(l, x / (1u32 << l) as f64); both(|s| a[s] + (b[s] - a[s]) * near)
    }
}
/// Decodes any file the rest of Loomen can read.
fn tape(s: &str) -> Result<Option<Arc<Tape>>, String> {
    static ALL: Shelf<Tape> = Shelf::new(vec![]); if s.is_empty() { return Ok(None); }
    shared(&ALL, s, |p| { let c = io::decode_audio(p)?; let ok = |x: f32| if x.is_finite() { x.clamp(-8.0, 8.0) } else { 0.0 }; Ok(Tape::new(c.l.iter().zip(&c.r).take(LONGEST).map(|(l, r)| [ok(*l), ok(*r)]).collect())) }).map(Some)
}
/// A plucked middle C, so that a sampler without a file makes a sound.
fn demo() -> Arc<Tape> { static D: OnceLock<Arc<Tape>> = OnceLock::new(); D.get_or_init(|| Arc::new(Tape::new((0..RATE as usize).map(|k| { let t = k as f32 * DT; let v = |a: f32| (1..=6).map(|h| { let q = h as f32; (TAU * 261.625_57 * q * t + a * q).sin() * (-t * (3.0 + 2.0 * q)).exp() / q }).sum::<f32>() * 0.6 * (1.0 - t); let g = (t * 500.0).min(1.0); [v(0.0) * g, v(0.4) * g] }).collect()))).clone() }

/// `c` is the place within the part from `a` that is `len` long, and `rest` slides out what a jump would make click.
#[derive(Default)] pub struct Sampler { tape: Option<Arc<Tape>>, c: f64, a: f64, len: f64, dir: f64, on: bool, looped: bool, e: Edge, g: f32, last: St, rest: St }
impl Dsp for Sampler {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // file, root, start, length, loop, crossfade, speed, cut, level
        let tape = self.tape.get_or_insert_with(demo); let total = tape.len() as f64; let (from, gate, mode) = (i[3].mono(0.0), i[1].mono(n.note.gate), p[4] as i32);
        let part = || { let a = (p[2] + from).clamp(0.0, 0.999) as f64 * total; (a, (p[3].clamp(0.0, 1.0) as f64 * total).min(total - a).max(64.0)) }; let step = ((i[0].mono(n.note.pitch) - p[1] / 12.0).clamp(-10.0, 10.0).exp2() * p[6] * i[2].mono(1.0)).clamp(-32.0, 32.0); let fade = |len: f64| (p[5].max(0.0) as f64 * 48.0).min(len * 0.5);
        let mut jump = false; let was = self.on;
        if self.e.up(gate) { (self.a, self.len) = part(); self.dir = 1.0; self.g = 1.0; self.on = true; self.looped = step < 0.0; self.c = if step >= 0.0 { 0.0 } else if mode == 1 { self.len - fade(self.len) } else { self.len }; jump = true; }
        let mut v = [0.0; 2];
        if self.on {
            let x = fade(self.len);
            // In a loop, the first bit is mixed with what follows the end of the loop, so that both ends meet.
            v = tape.read(self.a + self.c, step); if mode == 1 { if self.c >= x { self.looped = true; } else if self.looped { let w = (self.c / x) as f32; let b = tape.read(self.a + self.c + self.len - x, step); v = both(|k| b[k] + (v[k] - b[k]) * w); } }
            if mode == 0 { let left = if step >= 0.0 { self.len - self.c } else { self.c } as f32; let g = (left / (step.abs().max(0.01) * 96.0)).clamp(0.0, 1.0); v = both(|k| v[k] * g); }
            if p[7] > 0.5 { self.g += (((gate > 0.5) as u8 as f32) - self.g) * ease(0.01); if self.g < 1e-3 { self.on = false; } } else { self.g += (1.0 - self.g) * ease(0.01); } v = both(|k| v[k] * self.g * p[8]);
        }
        if jump || was && !self.on { self.rest = both(|k| (self.last[k] - v[k]).clamp(-2.0, 2.0)); } self.last = both(|k| v[k] + self.rest[k]); self.rest = both(|k| self.rest[k] * 0.985); o[0] = self.last;
        if !self.on { return; }
        self.c += step as f64 * self.dir; let (a, len) = (self.a, self.len); let cut = p[3].clamp(0.0, 1.0) as f64 * total; let mut turned = false;
        match mode {
            1 => { let round = len - fade(len); if self.c >= round || self.c < 0.0 { self.c = self.c.rem_euclid(round); self.looped = true; turned = true; } }
            2 => { if self.c >= len { self.c = (2.0 * len - self.c).max(0.0); self.dir = -self.dir; } else if self.c < 0.0 { self.c = (-self.c).min(len); self.dir = -self.dir; turned = true; } }
            _ => if self.c >= len || self.c < 0.0 { self.on = false; self.rest = self.last; self.last = [0.0; 2]; }
        }
        // A loop takes on a new start and length when it comes round, or at once when it has become shorter than this.
        if mode > 0 && (turned || cut.max(64.0) < self.c) { let new = part(); if new != (a, len) { (self.a, self.len) = new; let old = self.last; self.c = self.c.rem_euclid(self.len - fade(self.len)); let v = tape.read(self.a + self.c, step); self.rest = both(|k| (old[k] - v[k] * self.g * p[8]).clamp(-2.0, 2.0)); } }
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.on = false; self.rest = self.last; self.tape = None; self.tape = tape(s)?; Ok(()) }
}

/// Room for a little over five seconds of recorded input.
const REC: usize = 1 << 18; const MANY: usize = 32;
#[derive(Clone, Copy, Default)] struct Grain { at: f64, step: f32, t: f32, dt: f32, g: St }
#[derive(Default)] pub struct Grains { tape: Option<Arc<Tape>>, rec: Vec<St>, w: usize, all: [Grain; MANY], n: usize, left: f32, r: Rand }
impl Dsp for Grains {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // file, size, density, position, spray, semitones, scatter, uneven, width, freeze, level
        if self.tape.is_none() { if self.rec.is_empty() { self.rec = vec![[0.0; 2]; REC]; self.w = REC; } if p[9] < 0.5 { self.rec[self.w % REC] = both(|k| i[0].v[k].clamp(-8.0, 8.0)); self.w += 1; } }
        let len = (p[1] * 0.001).clamp(0.002, 0.5) * RATE; let rate = p[2].clamp(0.01, 400.0); self.left -= rate * DT;
        if self.left <= 0.0 {
            let mut r = || self.r.next(n.seed); let uneven = r() * 2.0 - 1.0; self.left = (self.left + 1.0 + uneven * p[7].clamp(0.0, 1.0) * 0.95).max(0.0); let (spray, bend_, side) = (r() * 2.0 - 1.0, r() * 2.0 - 1.0, (r() * 2.0 - 1.0) * p[8].clamp(0.0, 1.0));
            let pitch = i[1].mono(if self.tape.is_some() { n.note.pitch } else { 0.0 }) + (p[5] + bend_ * p[6]) / 12.0; let step = pitch.clamp(-5.0, 3.0).exp2(); let pos = (p[3] + i[2].mono(0.0)).clamp(0.0, 1.0); let spray = spray * p[4] * RATE;
            let at = match &self.tape { Some(t) => (pos as f64 * t.len() as f64 + spray as f64).clamp(0.0, (t.len() as f64 - (len * step) as f64).max(0.0)),
                // Fast grains start further back, or they would catch up with the recording.
                None => { let back = (pos * 3.5 * RATE + spray).clamp(4.0 + len * (step - 1.0).max(0.0), 4.0 * RATE); self.w as f64 - back as f64 } };
            let g = (rate * len * DT * 0.4).clamp(1.0, MANY as f32 * 0.4).sqrt().recip(); if self.n < MANY { self.all[self.n] = Grain { at, step, t: 0.0, dt: 1.0 / len, g: [g * (1.0 - side.max(0.0)), g * (1.0 + side.min(0.0))] }; self.n += 1; }
        }
        let mut y = [0.0; 2]; let mut k = 0;
        while k < self.n {
            let q = &mut self.all[k]; let e = 4.0 * q.t * (1.0 - q.t); let e = e * e;
            let v = match &self.tape { Some(t) => t.read(q.at, q.step), None => { let b = q.at as usize; let f = (q.at - b as f64) as f32; let (a, c) = (self.rec[b % REC], self.rec[(b + 1) % REC]); both(|s| a[s] + (c[s] - a[s]) * f) } };
            y[0] += v[0] * e * q.g[0]; y[1] += v[1] * e * q.g[1]; q.at += q.step as f64; q.t += q.dt; if q.t >= 1.0 { self.n -= 1; self.all[k] = self.all[self.n]; } else { k += 1; }
        }
        o[0] = both(|k| y[k] * p[10]);
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.n = 0; self.tape = None; self.tape = tape(s)?; Ok(()) }
}
