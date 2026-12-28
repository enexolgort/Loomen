//! Sound taken apart into its frequencies: holding it, smearing it, and giving it the echo of a place.
use super::*;
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::sync::Mutex;
type Cx = Complex<f32>;
const ZERO: Cx = Cx { re: 0.0, im: 0.0 };

/// Both directions of the transform, with the memory they work in. Left travels as the real part and right as the imaginary one, so one transform does both.
struct Turn { there: Arc<dyn Fft<f32>>, back: Arc<dyn Fft<f32>>, b: Vec<Cx>, tmp: Vec<Cx> }
impl Turn {
    fn new(n: usize) -> Turn { static P: Mutex<Option<FftPlanner<f32>>> = Mutex::new(None); let mut p = P.lock().unwrap_or_else(|e| e.into_inner()); let p = p.get_or_insert_with(FftPlanner::new); let (there, back) = (p.plan_fft_forward(n), p.plan_fft_inverse(n)); let t = there.get_inplace_scratch_len().max(back.get_inplace_scratch_len()); Turn { there, back, b: vec![ZERO; n], tmp: vec![ZERO; t] } }
    fn there(&mut self) { self.there.process_with_scratch(&mut self.b, &mut self.tmp); }
    fn back(&mut self) { self.back.process_with_scratch(&mut self.b, &mut self.tmp); }
    /// The left and right side at frequency number `k`.
    fn get(&self, k: usize) -> [Cx; 2] { let n = self.b.len(); let (a, b) = (self.b[k], self.b[(n - k) % n].conj()); let d = a - b; [(a + b) * 0.5, Cx::new(d.im, -d.re) * 0.5] }
    fn put(&mut self, k: usize, v: [Cx; 2]) { let n = self.b.len(); let [l, r] = v; if k == 0 || k == n / 2 { self.b[k] = Cx::new(l.re, r.re); } else { self.b[k] = Cx::new(l.re - r.im, l.im + r.re); self.b[n - k] = Cx::new(l.re + r.im, r.re - l.im); } }
}

/// Length of the pieces, how often one starts, and how long working one out may take.
const N: usize = 4096; const HOP: usize = 1024; const LATE: usize = 256; const HALF: usize = N / 2 + 1; const RING: usize = 8192;
fn unit(c: Cx) -> Cx { let q = c.norm_sqr(); if q > 1e-24 { c * q.sqrt().recip() } else { Cx::new(1.0, 0.0) } }
/// What is held for each frequency and side: how loud, at which point of its wave, and how far it moves on from one piece to the next.
#[derive(Clone, Copy)] struct Held { amp: f32, at: Cx, step: Cx }
/// Cuts a sound into overlapping pieces, lets `work` decide what is held, and plays that. The three parts of the work are done at different samples.
struct Loom { t: usize, turn: Turn, win: Vec<f32>, inp: Vec<St>, out: Vec<St>, now: Vec<[Cx; 2]>, old: Vec<[Cx; 2]>, held: Vec<[Held; 2]>, round: Vec<Cx>, seed: u32, go: bool }
impl Loom {
    fn new() -> Loom { Loom { t: 0, turn: Turn::new(N), win: (0..N).map(|k| 0.5 - 0.5 * (TAU * k as f32 / N as f32).cos()).collect(), inp: vec![[0.0; 2]; N], out: vec![[0.0; 2]; RING], now: vec![[ZERO; 2]; HALF], old: vec![[ZERO; 2]; HALF], held: vec![[Held { amp: 0.0, at: Cx::new(1.0, 0.0), step: Cx::new(1.0, 0.0) }; 2]; HALF], round: (0..1024).map(|k| { let a = TAU * k as f32 / 1024.0; Cx::new(a.cos(), a.sin()) }).collect(), seed: 1, go: false } }
    /// `work` gets the piece, the one before and what is held, and says whether to play. `loose` shakes the waves: 0 is steady, 1 is a cloud.
    fn run(&mut self, x: St, loose: f32, work: impl FnOnce(&[[Cx; 2]], &[[Cx; 2]], &mut [[Held; 2]]) -> bool) -> St {
        self.inp[self.t % N] = x; let y = std::mem::take(&mut self.out[self.t % RING]); self.t += 1; if self.t >= N * 1024 { self.t -= N * 512; }
        match self.t % HOP {
            0 => { std::mem::swap(&mut self.now, &mut self.old); for k in 0..N { let v = self.inp[(self.t + k) % N]; self.turn.b[k] = Cx::new(v[0], v[1]) * self.win[k]; } self.turn.there(); for k in 0..HALF { self.now[k] = self.turn.get(k); } }
            85 => self.go = work(&self.now, &self.old, &mut self.held),
            170 if self.go => {
                // Waves in step add up fully, shaken ones only partly.
                let loose = loose.clamp(0.0, 1.0); let g = (1.0 + loose) / (1.5 * N as f32);
                for k in 0..HALF { let mut v = [ZERO; 2]; for c in 0..2 { let h = self.held[k][c]; let mut at = h.at; if loose > 0.0 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; let r = (self.seed >> 8) as f32 / 16_777_216.0 - 0.5; at *= self.round[(r * loose * 1024.0) as i32 as usize & 1023]; } v[c] = at * h.amp; } self.turn.put(k, v); }
                self.turn.back(); let from = self.t - 170 + LATE; for k in 0..N { let v = self.turn.b[k] * self.win[k] * g; let o = &mut self.out[(from + k) % RING]; o[0] += v.re; o[1] += v.im; }
            }
            _ => {}
        }
        y
    }
}
#[derive(Default)] pub struct Freeze { l: Option<Loom>, e: Edge, wait: Option<f32>, have: bool, v: f32 }
dsp!(Freeze, |s, n, p, i, o| {
    // catch after in ms, movement, release, original underneath, level
    let x = heard(&i[0]); let g = i[1].mono(((n.beat * 0.25).rem_euclid(1.0) >= 0.5) as u8 as f32); let on = g > 0.5; if s.e.up(g) { s.wait = Some(p[0].clamp(0.0, 1000.0) * 48.0); } if !on { s.wait = None; }
    if let Some(w) = &mut s.wait { *w -= 1.0; } let due = s.wait.is_some_and(|w| w <= 0.0); let Freeze { l, wait, have, v, .. } = s; let quiet = *v <= 0.0 && !on; if quiet { *have = false; }
    let y = l.get_or_insert_with(Loom::new).run(x, p[1], |now, old, held| {
        if due { *wait = None; *have = true; for ((h, a), b) in held.iter_mut().zip(now).zip(old) { for c in 0..2 { h[c] = Held { amp: a[c].norm(), at: unit(a[c]), step: unit(a[c] * b[c].conj()) }; } } } else if *have { for h in held.iter_mut().flatten() { h.at = unit(h.at * h.step); } } *have
    });
    // The new piece comes in by itself, as pieces overlap. The original makes room meanwhile.
    walk(v, on && *have, if on { 0.08 } else { p[2] }); let w = smooth(*v); let dry = 1.0 - w * (1.0 - p[3].clamp(0.0, 1.0)); o[0] = both(|k| x[k] * dry + y[k] * w * p[4]);
});
#[derive(Default)] pub struct SpectralBlur { l: Option<Loom>, fall: Vec<f32>, set: [f32; 2] }
dsp!(SpectralBlur, |s, n, p, i, o| {
    // seconds, rise, softness, movement, mix
    let x = heard(&i[0]); if s.fall.is_empty() { s.fall = vec![0.0; HALF]; } let SpectralBlur { l, fall, set } = s;
    let y = l.get_or_insert_with(Loom::new).run(x, p[3], |now, old, held| {
        let want = [p[0].clamp(0.05, 60.0), p[2].clamp(0.0, 1.0)]; if *set != want { *set = want; for (k, f) in fall.iter_mut().enumerate() { let high = (k as f32 / HALF as f32).sqrt(); *f = (-9.966 * HOP as f32 * DT * (1.0 + want[1] * high * 12.0) / want[0]).exp2(); } }
        let rise = 1.0 - (-4.6 * HOP as f32 * DT / p[1].max(0.001)).exp();
        // How fast a wave moves on is learned while the sound is still there, and kept when it has gone.
        for (((h, a), b), f) in held.iter_mut().zip(now).zip(old).zip(fall.iter()) { for c in 0..2 { let h = &mut h[c]; let m = a[c].norm(); if m > h.amp * 0.8 && m > 1e-7 { h.step = unit(a[c] * b[c].conj()); } h.amp *= f; if h.amp < 1e-9 { h.amp = 0.0; } } }
        // A tone fills several neighbours. They all move with the loudest one, or the tone would fall apart.
        for c in 0..2 { for k in 0..HALF { let mut q = k; for _ in 0..3 { let v = |k: usize| held[k][c].amp; if q + 1 < HALF && v(q + 1) > v(q) && (q == 0 || v(q + 1) >= v(q - 1)) { q += 1; } else if q > 0 && v(q - 1) > v(q) { q -= 1; } else { break; } } let step = held[q][c].step; let h = &mut held[k][c]; h.at = unit(h.at * step); } }
        for (h, a) in held.iter_mut().zip(now) { for c in 0..2 { let h = &mut h[c]; let m = a[c].norm(); if m > h.amp { h.amp += (m - h.amp) * rise; h.at = unit(a[c]); } } }
        true
    });
    o[0] = mix(x, y, p[4].clamp(0.0, 1.0));
});

/// A row of short filters that together make a long one. Each side has its own: left real and imaginary, right real and imaginary.
pub(super) struct Row { b: usize, late: bool, turn: Turn, h: Vec<[f32; 4]>, x: Vec<[f32; 4]>, acc: [Vec<[f32; 4]>; 2], fade: [f32; 2], inp: Vec<St>, out: Vec<St>, next: Vec<St>, parts: usize, slot: usize, done: usize, t: usize }
impl Row {
    /// `late` gives a whole block of time to work each block out, which arrives one block later.
    pub(super) fn new(ir: &[St], b: usize, late: bool) -> Row {
        let mut turn = Turn::new(2 * b); let parts = ir.len().div_ceil(b); let mut h = Vec::with_capacity(parts * (b + 1));
        for c in ir.chunks(b) { turn.b.fill(ZERO); for (t, v) in turn.b.iter_mut().zip(c) { *t = Cx::new(v[0], v[1]) / (2 * b) as f32; } turn.there(); h.extend((0..=b).map(|k| { let [l, r] = turn.get(k); [l.re, l.im, r.re, r.im] })); }
        Row { b, late, turn, h, x: vec![[0.0; 4]; parts * (b + 1)], acc: [vec![[0.0; 4]; b + 1], vec![[0.0; 4]; b + 1]], fade: [0.0; 2], inp: vec![[0.0; 2]; 2 * b], out: vec![[0.0; 2]; b], next: vec![[0.0; 2]; b], parts, slot: 0, done: 0, t: 0 }
    }
    /// Adds the filters up to number `to`, and those with the old tail too while it changes. The tail loses `fade` per second, in powers of two.
    fn add(&mut self, to: usize, first: f32) {
        let w = self.b + 1; let from = (self.fade[0] == self.fade[1]) as usize; while self.done < to { let q = self.done; let j = (self.slot + self.parts - q) % self.parts;
            for e in from..2 { let g = (-self.fade[e] * (first + q as f32 * self.b as f32 * DT)).exp2(); if g > 1e-6 { for ((a, x), h) in self.acc[e].iter_mut().zip(&self.x[j * w..][..w]).zip(&self.h[q * w..][..w]) { a[0] += (x[0] * h[0] - x[1] * h[1]) * g; a[1] += (x[0] * h[1] + x[1] * h[0]) * g; a[2] += (x[2] * h[2] - x[3] * h[3]) * g; a[3] += (x[2] * h[3] + x[3] * h[2]) * g; } } } self.done += 1; }
    }
    /// Each block starts with the tail that the last one ended with.
    fn finish(&mut self) {
        let from = (self.fade[0] == self.fade[1]) as usize; for e in from..2 { for k in 0..=self.b { let a = self.acc[e][k]; self.turn.put(k, [Cx::new(a[0], a[1]), Cx::new(a[2], a[3])]); } self.turn.back(); for (k, (n, v)) in self.next.iter_mut().zip(&self.turn.b[self.b..]).enumerate() { let v = [v.re, v.im]; *n = if e == from { v } else { mix(*n, v, (k + 1) as f32 / self.b as f32) }; } }
    }
    pub(super) fn run(&mut self, x: St, first: f32, fade: f32) -> St {
        if self.parts == 0 { return [0.0; 2]; } let y = self.out[self.t]; self.inp[self.b + self.t] = x; self.t += 1;
        if self.late && self.t < self.b { self.add(self.parts * self.t / (self.b - 1), first); if self.t == self.b - 1 { self.finish(); } }
        if self.t == self.b { self.t = 0;
            if self.late { std::mem::swap(&mut self.out, &mut self.next); }
            self.slot = (self.slot + 1) % self.parts; for (t, v) in self.turn.b.iter_mut().zip(&self.inp) { *t = Cx::new(v[0] + TINY, v[1]); } self.turn.there(); let at = self.slot * (self.b + 1); for k in 0..=self.b { let [l, r] = self.turn.get(k); self.x[at + k] = [l.re, l.im, r.re, r.im]; }
            self.inp.copy_within(self.b.., 0); for a in &mut self.acc { a.fill([0.0; 4]); } self.fade = [self.fade[1], fade]; self.done = 0; if !self.late { self.add(self.parts, first); self.finish(); std::mem::swap(&mut self.out, &mut self.next); } }
        y
    }
}
/// The short row answers after 128 samples; the long one, with two blocks of delay, takes over exactly where the short one ends.
pub(super) const SHORT: usize = 128; pub(super) const LONG: usize = 2048; pub(super) const HEAD: usize = 2 * LONG - SHORT; const LONGEST: usize = 6 * RATE as usize;
/// A stone chapel made of noise: a few early walls, then a tail whose highs die first.
fn chapel() -> Vec<St> {
    let n = (2.4 * RATE) as usize; let mut z = [[0.0f32; 2]; 2]; let mut v: Vec<St> = (0..n).map(|k| { let t = k as f32 * DT; let c = 1.0 - (-TAU * (700.0 + 9000.0 * (-t * 3.0).exp()) * DT).exp(); let g = (t / 0.03).min(1.0) * (-t * 2.9).exp() * (1.0 - t / 2.4) / c.sqrt(); [0, 1].map(|s: usize| { let x = hash((k * 2 + s) as u32) * 2.0 - 1.0; z[s][0] += (x - z[s][0]) * c; z[s][1] += (z[s][0] - z[s][1]) * 0.004; (z[s][0] - z[s][1]) * g * 0.05 }) }).collect();
    for k in 0..14u32 { let t = 0.004 + 0.075 * (k as f32 / 14.0).powf(1.3) + 0.004 * hash(k + 90); let g = 0.35 * (-t * 22.0).exp() * if hash(k + 7) > 0.5 { 1.0 } else { -1.0 }; let side = hash(k + 31); let at = (t * RATE) as usize; for j in 0..6 { let w = [0.2, 0.7, 1.0, 0.7, 0.3, 0.1][j] * g * 0.5; v[at + j][0] += w * (1.0 - side * 0.8); v[at + j][1] += w * (0.2 + side * 0.8); } } v
}
#[derive(Default)] pub struct Convolve { rows: Option<[Row; 2]>, pre: Past, wait: Option<f64>, z: St, s: Slide, new: bool }
impl Convolve {
    fn load(&mut self, mut ir: Vec<St>) -> Result<(), String> {
        let top = ir.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs())); if top < 1e-6 { return Err("there is no sound in this file".into()); }
        let cut = ir.len() > LONGEST; ir.truncate(LONGEST); if cut { let n = ir.len(); for (k, v) in ir.iter_mut().rev().take(n / 8).enumerate() { let g = smooth(k as f32 / (n / 8) as f32); *v = v.map(|x| x * g); } }
        // Silence at the end would only cost time, and silence at the start would be a delay nobody asked for.
        let on = |v: &St| v[0].abs().max(v[1].abs()) > top * 1e-4; let end = ir.iter().rposition(on).map_or(1, |k| k + 1); ir.truncate(end); let from = ir.iter().position(|v| v[0].abs().max(v[1].abs()) > top * 1e-3).unwrap_or(0); ir.drain(..from);
        // Every file is made about as loud as the sound that goes in.
        let power = ir.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() * 0.5; let g = (0.5 / power.max(1e-12)).sqrt(); for v in &mut ir { *v = v.map(|x| x * g); }
        let at = HEAD.min(ir.len()); self.rows = Some([Row::new(&ir[..at], SHORT, false), Row::new(&ir[at..], LONG, true)]); self.new = true; Ok(())
    }
}
impl Dsp for Convolve {
    fn tick(&mut self, _n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // file, before in ms, shorten, softness, mix
        let x = heard(&i[0]); self.pre.fit(16384); self.pre.write(x); let to = p[1].clamp(0.0, 250.0) as f64 * 48.0; let d = self.wait.get_or_insert(to); *d = if (to - *d).abs() < 0.01 { to } else { *d + (to - *d) * 0.0003 }; let v = self.pre.read(*d); let fade = p[2].clamp(0.0, 1.0).powi(2) * 60.0;
        let mut y = [0.0; 2]; if let Some([a, b]) = &mut self.rows { let (a, b) = (a.run(v, 0.0, fade), b.run(v, HEAD as f32 * DT, fade)); y = both(|k| a[k] + b[k]); }
        let c = 1.0 - 0.97 * p[3].clamp(0.0, 1.0).sqrt(); for k in 0..2 { self.z[k] += (y[k] - self.z[k]) * c + TINY; } let y = self.s.run(self.z, std::mem::take(&mut self.new)); o[0] = mix(x, y, p[4].clamp(0.0, 1.0));
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> {
        if s.is_empty() { return self.load(chapel()); } let p = std::path::Path::new(s); let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); self.rows = None; self.new = true; if !p.is_file() { return Err(format!("{name}: file not found")); }
        let c = io::decode_audio(p).map_err(|e| format!("{name}: {e}"))?; let ok = |x: f32| if x.is_finite() { x.clamp(-8.0, 8.0) } else { 0.0 }; self.load(c.l.iter().zip(&c.r).map(|(l, r)| [ok(*l), ok(*r)]).collect()).map_err(|e| format!("{name}: {e}"))
    }
}

pub fn defs() -> Vec<OpDef> { vec![
    space("freeze_grid", "Holds one moment of a sound as an endless tone while a gate is on. Without a gate it does so in the second half of every bar. It needs about a tenth of a second to catch the moment. Hears all voices together.", &["in", "gate"]).f("after", "Catches after (ms)", 80.0, 0.0, 1000.0).f("loose", "Movement", 0.15, 0.0, 1.0).f("release", "Fades out in (s)", 0.4, 0.005, 10.0).f("under", "Original underneath", 0.0, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 2.0),
    space("spectral_blur_grid", "Smears a sound into a soft pad that hangs in the air, without the echoes of a room. The smeared part comes 0.09 s late. Hears all voices together.", &["in"]).f("seconds", "Hangs for (s)", 4.0, 0.05, 60.0).f("rise", "Rises in (s)", 0.15, 0.001, 5.0).f("soft", "Softness", 0.3, 0.0, 1.0).f("loose", "Movement", 0.3, 0.0, 1.0).f("mix", "Mix", 0.6, 0.0, 1.0),
    space("convolve_grid", "Puts a sound into a real place or object: load a recording of a clap in a room, a spring or a tin can, up to 6 s long. Without a file it is a stone chapel. The echo comes 3 ms late. Hears all voices together.", &["in"]).file("file", "Sound of the place").f("before", "Starts after (ms)", 0.0, 0.0, 250.0).f("short", "Shorten the tail", 0.0, 0.0, 1.0).f("soft", "Softness", 0.0, 0.0, 1.0).f("mix", "Mix", 0.35, 0.0, 1.0),
] }
