//! The sound of every LoomenGrid module, one sample at a time. Left and right run together.
//! Pitch counts in octaves from middle C, gates are on above 0.5, envelopes go from 0 to 1 and sound from -1 to 1.
use std::f32::consts::{PI, TAU};

pub const RATE: f32 = 48000.0;
pub const DT: f32 = 1.0 / RATE;
pub const INS: usize = 6;
pub const OUTS: usize = 3;
pub type St = [f32; 2];

/// A module input: what arrives, and whether anything is connected.
#[derive(Clone, Copy, Default)] pub struct In { pub on: bool, pub v: St }
impl In { pub fn or(self, d: f32) -> St { if self.on { self.v } else { [d; 2] } } pub fn mono(self, d: f32) -> f32 { if self.on { (self.v[0] + self.v[1]) * 0.5 } else { d } } }
/// What a voice is playing.
#[derive(Clone, Copy, Default, Debug)] pub struct Note { pub pitch: f32, pub gate: f32, pub vel: f32 }
/// Things every module may look at. `beat` counts quarter notes; `ext` is a signal from outside the grid.
#[derive(Clone, Copy, Default)] pub struct Now { pub note: Note, pub beat: f64, pub beats: f64, pub ext: St, pub seed: u32 }
pub trait Dsp: Send {
    /// One sample. `p` holds the parameters in the order of the definition; menus and toggles arrive as numbers, texts as 0.
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]);
    /// Text or file parameter number `k`, sent before the first sample and whenever it changes. File paths are complete.
    /// An error shows on the module. It runs outside the sample loop, but keep it quick: share loaded files between voices.
    fn text(&mut self, _k: usize, _s: &str) -> Result<(), String> { Ok(()) }
    /// How many steps a sequencer has walked since it started, for the settings panel to show.
    fn step(&self) -> Option<usize> { None }
}

pub fn hz(pitch: f32) -> f32 { 261.625_57 * pitch.clamp(-9.0, 7.0).exp2() }
pub fn both(f: impl Fn(usize) -> f32) -> St { [f(0), f(1)] }
pub fn hash(x: u32) -> f32 { let mut h = x.wrapping_mul(0x9E37_79B1) ^ 0x5bd1_e995; h ^= h >> 15; h = h.wrapping_mul(0x85EB_CA77); h ^= h >> 13; h = h.wrapping_mul(0xC2B2_AE3D); h ^= h >> 16; (h >> 8) as f32 / 16_777_216.0 }
/// Rounds off a jump at the start of a cycle, which would otherwise ring like broken glass.
pub fn blep(t: f32, d: f32) -> f32 { if d <= 0.0 { 0.0 } else if t < d { let x = t / d; x + x - x * x - 1.0 } else if t > 1.0 - d { let x = (t - 1.0) / d; x * x + x + x + 1.0 } else { 0.0 } }
pub fn saw(t: f32, d: f32) -> f32 { 2.0 * t - 1.0 - blep(t, d) }
pub fn ease(sec: f32) -> f32 { if sec < 1e-4 { 1.0 } else { 1.0 - (-DT * 4.6 / sec).exp() } }
/// True on the sample where a gate opens.
#[derive(Default)] pub struct Edge(bool);
impl Edge { pub fn up(&mut self, g: f32) -> bool { let on = g > 0.5; let r = on && !self.0; self.0 = on; r } }
pub struct Rand(u32); impl Default for Rand { fn default() -> Self { Rand(0) } }
impl Rand { pub fn next(&mut self, seed: u32) -> f32 { self.0 = self.0.wrapping_add(1); hash(self.0 ^ seed.wrapping_mul(7919)) } }
/// A delay line that can be read between samples.
#[derive(Default)] pub struct Line { b: Vec<f32>, w: usize }
impl Line {
    pub fn fit(&mut self, n: usize) { if self.b.len() < n { self.b = vec![0.0; n]; self.w = 0; } }
    pub fn read(&self, back: f32) -> f32 { let n = self.b.len(); let back = back.clamp(1.0, n as f32 - 2.0); let k = back as usize; let f = back - k as f32; let a = self.b[(self.w + n - k) % n]; a + (self.b[(self.w + n - k - 1) % n] - a) * f }
    pub fn write(&mut self, x: f32) { self.b[self.w] = x; self.w += 1; if self.w == self.b.len() { self.w = 0; } }
}

macro_rules! dsp { ($t:ident, |$s:ident, $n:ident, $p:ident, $i:ident, $o:ident| $b:block) => { impl Dsp for $t { #[allow(unused_variables)] fn tick(&mut self, $n: &Now, $p: &[f32], $i: &[In; INS], $o: &mut [St; OUTS]) { let $s = self; $b } } }; }

// ----- in and out -----
#[derive(Default)] pub struct Notes { p: Option<f32> }
dsp!(Notes, |s, n, p, i, o| { let to = n.note.pitch + p[0]; let at = s.p.get_or_insert(to); *at += (to - *at) * ease(p[1]); o[0] = [*at; 2]; o[1] = [n.note.gate; 2]; o[2] = [n.note.vel; 2]; });
#[derive(Default)] pub struct Outside;
dsp!(Outside, |s, n, p, i, o| { o[0] = both(|k| n.ext[k] * p[0] + p[1]); });
#[derive(Default)] pub struct Speaker;
dsp!(Speaker, |s, n, p, i, o| { let a = (p[1].clamp(-1.0, 1.0) + 1.0) * PI / 4.0; let v = i[0].or(0.0); let g = p[0] * p[0] * std::f32::consts::SQRT_2; o[0] = [v[0] * a.cos() * g, v[1] * a.sin() * g]; });

// ----- oscillators -----
#[derive(Default)] pub struct Osc { t: f32, e: Edge }
dsp!(Osc, |s, n, p, i, o| {
    // kind, semitones, cents, width, fm depth
    if s.e.up(i[2].mono(0.0)) { s.t = 0.0; }
    let d = (hz(i[0].mono(n.note.pitch) + (p[1] + p[2] * 0.01) / 12.0) * DT).min(0.49); let fm = i[1].mono(0.0) * p[4];
    let t = (s.t + fm).rem_euclid(1.0); s.t = (s.t + d).fract(); let w = p[3].clamp(0.02, 0.98);
    let y = match p[0] as i32 { 0 => (t * TAU).sin(), 1 => 1.0 - 4.0 * ((t + 0.25).fract() - 0.5).abs(), 2 => saw(t, d), _ => saw(t, d) - saw((t + 1.0 - w).fract(), d) + 1.0 - 2.0 * w };
    o[0] = [if p[0] as i32 == 3 { -y } else { y }; 2];
});
#[derive(Default)] pub struct Swarm { t: [f32; 7], ready: bool }
dsp!(Swarm, |s, n, p, i, o| {
    // semitones, detune, spread
    if !s.ready { s.ready = true; for (k, t) in s.t.iter_mut().enumerate() { *t = hash(n.seed.wrapping_add(k as u32)); } }
    let base = i[0].mono(n.note.pitch) + p[0] / 12.0; let mut y = [0.0; 2];
    for k in 0..7 { let u = (k as f32 - 3.0) / 3.0; let d = (hz(base + u * p[1] / 12.0) * DT).min(0.49); let v = saw(s.t[k], d) * 0.33; s.t[k] = (s.t[k] + d).fract(); let side = u * p[2] * if k % 2 == 0 { 1.0 } else { -1.0 }; y[0] += v * (1.0 - side.max(0.0)); y[1] += v * (1.0 + side.min(0.0)); }
    o[0] = y;
});
#[derive(Default)] pub struct Noise { r: Rand, b: [[f32; 3]; 2] }
dsp!(Noise, |s, n, p, i, o| {
    let mut v = [s.r.next(n.seed) * 2.0 - 1.0, 0.0]; v[1] = if p[1] > 0.5 { s.r.next(n.seed) * 2.0 - 1.0 } else { v[0] };
    if p[0] > 0.5 { for (b, x) in s.b.iter_mut().zip(&mut v) { b[0] = 0.99765 * b[0] + *x * 0.099046; b[1] = 0.963 * b[1] + *x * 0.2965164; b[2] = 0.57 * b[2] + *x * 1.0526913; *x = (b[0] + b[1] + b[2] + *x * 0.1848) * 0.25; } } o[0] = v;
});
#[derive(Default)] pub struct Strings { l: Line, e: Edge, left: f32, last: f32, r: Rand }
dsp!(Strings, |s, n, p, i, o| {
    // semitones, ring seconds, brightness
    s.l.fit(4096); let f = hz(i[0].mono(n.note.pitch) + p[0] / 12.0).clamp(14.0, 12000.0); let len = RATE / f;
    if s.e.up(i[1].mono(n.note.gate)) { s.left = len; }
    let burst = if s.left > 0.0 { s.left -= 1.0; s.r.next(n.seed) * 2.0 - 1.0 } else { 0.0 };
    let soft = (1.0 - p[2].clamp(0.0, 1.0)) * 0.5; let x = s.l.read((len - soft).max(1.0)); let y = x * (1.0 - soft) + s.last * soft; s.last = x;
    s.l.write((y * 0.001f32.powf(len * DT / p[1].max(0.01)) + burst + i[2].mono(0.0)).clamp(-3.0, 3.0)); o[0] = [y; 2];
});
#[derive(Default)] pub struct Lfo { t: f64, at: Option<f64>, e: Edge }
dsp!(Lfo, |s, n, p, i, o| {
    // kind, sync, hertz, depth, two-sided
    let len = beats(p[1] as i32); if s.e.up(i[0].mono(0.0)) { s.t = 0.0; s.at = Some(n.beat); }
    let t = if len > 0.0 { (n.beat - s.at.unwrap_or(0.0)) / len } else { s.t += (p[2] * i[1].mono(0.0).clamp(-8.0, 8.0).exp2() * DT) as f64; s.t };
    let k = t.floor(); let f = (t - k) as f32; let r = |k: f64| hash((k as i64 as u32) ^ n.seed.wrapping_mul(31)) * 2.0 - 1.0;
    let y = match p[0] as i32 { 0 => (f * TAU).sin(), 1 => 1.0 - 4.0 * ((f + 0.25).fract() - 0.5).abs(), 2 => 2.0 * f - 1.0, 3 => if f < 0.5 { 1.0 } else { -1.0 }, 4 => r(k), _ => { let u = f * f * (3.0 - 2.0 * f); r(k) + (r(k + 1.0) - r(k)) * u } };
    o[0] = [(if p[4] > 0.5 { y } else { y * 0.5 + 0.5 }) * p[3]; 2];
});
/// Length in quarter notes of the choices in every sync menu: d is dotted (half as long again), t a triplet. New ones go last, as projects may point at a place in the list.
pub const SYNC: &str = "free 4-bars 2-bars 1-bar 1/2 1/4 1/8 1/8t 1/16 1/32 1/2d 1/4d 1/8d 1/16d 1/4t 1/16t";
pub fn beats(k: i32) -> f64 { [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 0.125, 3.0, 1.5, 0.75, 0.375, 2.0 / 3.0, 1.0 / 6.0][k.clamp(0, 15) as usize] }

// ----- envelopes -----
#[derive(Default)] pub struct Adsr { v: f32, down: bool, e: Edge }
dsp!(Adsr, |s, n, p, i, o| {
    let g = i[0].mono(n.note.gate); if s.e.up(g) { s.down = false; }
    if g > 0.5 { if s.down { s.v += (p[2].clamp(0.0, 1.0) - s.v) * ease(p[1]); } else { s.v += DT / p[0].max(0.0005); if s.v >= 1.0 { s.v = 1.0; s.down = true; } } } else { s.v -= s.v * ease(p[3]); }
    o[0] = [s.v * (1.0 - p[4] + p[4] * n.note.vel); 2];
});
#[derive(Default)] pub struct Pluck { v: f32, up: bool, e: Edge }
dsp!(Pluck, |s, n, p, i, o| { if s.e.up(i[0].mono(n.note.gate)) { s.up = true; } if s.up { s.v += DT / p[0].max(0.0005); if s.v >= 1.0 { s.v = 1.0; s.up = false; } } else { s.v -= s.v * ease(p[1]); } o[0] = [s.v; 2]; });
#[derive(Default)] pub struct Follow { v: St }
dsp!(Follow, |s, n, p, i, o| { let x = i[0].or(0.0); for k in 0..2 { let a = x[k].abs(); s.v[k] += (a - s.v[k]) * ease(if a > s.v[k] { p[0] } else { p[1] }); } o[0] = both(|k| s.v[k] * p[2]); });

// ----- filters -----
#[derive(Default)] pub struct Filter { z: [[f32; 2]; 2] }
dsp!(Filter, |s, n, p, i, o| {
    // kind, cutoff, resonance, mod depth, key follow
    let f = (p[1] * (i[1].mono(0.0) * p[3] + n.note.pitch * p[4]).clamp(-12.0, 12.0).exp2()).clamp(10.0, 21000.0); let g = (PI * f * DT).tan(); let k = 2.0 - 1.98 * p[2].clamp(0.0, 1.0); let a = 1.0 / (1.0 + g * (g + k)); let x = i[0].or(0.0);
    for c in 0..2 { let z = &mut s.z[c]; let v3 = x[c] - z[1]; let v1 = a * z[0] + g * a * v3; let v2 = z[1] + g * v1; z[0] = 2.0 * v1 - z[0]; z[1] = 2.0 * v2 - z[1]; o[0][c] = match p[0] as i32 { 0 => v2, 1 => v1 * k, 2 => x[c] - k * v1 - v2, _ => x[c] - k * v1 }; }
});
#[derive(Default)] pub struct Ladder { z: [[f32; 4]; 2] }
dsp!(Ladder, |s, n, p, i, o| {
    // cutoff, resonance, drive, mod depth, key follow
    let f = (p[0] * (i[1].mono(0.0) * p[3] + n.note.pitch * p[4]).clamp(-12.0, 12.0).exp2()).clamp(10.0, 20000.0); let g = (PI * f * DT).tan(); let h = g / (1.0 + g); let r = p[1].clamp(0.0, 1.1) * 4.0; let x = i[0].or(0.0);
    for c in 0..2 { let z = &mut s.z[c]; let q = 1.0 / (1.0 + g); let sum = q * (h * h * h * z[0] + h * h * z[1] + h * z[2] + z[3]); let mut u = ((x[c] * p[2].max(0.1) * (1.0 + r * 0.3) - r * sum) / (1.0 + r * h * h * h * h)).tanh(); for z in z.iter_mut() { let v = (u - *z) * h; let y = v + *z; *z = y + v; u = y; } o[0][c] = u; }
});
#[derive(Default)] pub struct Comb { l: [Line; 2] }
dsp!(Comb, |s, n, p, i, o| { let len = RATE / hz(i[1].mono(n.note.pitch) + p[0] / 12.0).max(13.0); let x = i[0].or(0.0); for c in 0..2 { s.l[c].fit(4096); let y = s.l[c].read(len); s.l[c].write((x[c] + y * p[1].clamp(-0.995, 0.995)).clamp(-8.0, 8.0)); o[0][c] = x[c] * (1.0 - p[2]) + y * p[2]; } });

// ----- shaping -----
#[derive(Default)] pub struct Drive;
dsp!(Drive, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| { let v = x[k] * p[1]; p[2] * match p[0] as i32 { 0 => v.tanh(), 1 => v.clamp(-1.0, 1.0), 2 => 1.0 - 4.0 * ((v * 0.25 + 0.75).rem_euclid(1.0) - 0.5).abs(), _ => (v * PI * 0.5).sin() } }); });
#[derive(Default)] pub struct Crush { t: f32, v: St }
dsp!(Crush, |s, n, p, i, o| { s.t += (p[1] * DT).min(1.0); if s.t >= 1.0 { s.t -= 1.0; let q = p[0].clamp(1.0, 24.0).exp2() * 0.5; let x = i[0].or(0.0); s.v = both(|k| (x[k] * q).round() / q); } o[0] = s.v; });

// ----- mixing and math -----
#[derive(Default)] pub struct Mix; dsp!(Mix, |s, n, p, i, o| { o[0] = both(|k| (0..INS).map(|c| i[c].v[k] * p[c]).sum()); });
#[derive(Default)] pub struct Mul; dsp!(Mul, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(1.0)); o[0] = both(|k| a[k] * b[k] * p[0]); });
#[derive(Default)] pub struct Add; dsp!(Add, |s, n, p, i, o| { o[0] = both(|k| (0..4).map(|c| i[c].v[k]).sum()); });
#[derive(Default)] pub struct Scale; dsp!(Scale, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| x[k] * p[0] + p[1]); });
#[derive(Default)] pub struct Fixed; dsp!(Fixed, |s, n, p, i, o| { o[0] = [p[0]; 2]; });
#[derive(Default)] pub struct Pan; dsp!(Pan, |s, n, p, i, o| { let a = ((p[0] + i[1].mono(0.0)).clamp(-1.0, 1.0) + 1.0) * PI / 4.0; let x = i[0].or(0.0); let g = std::f32::consts::SQRT_2; o[0] = [x[0] * a.cos() * g, x[1] * a.sin() * g]; });
#[derive(Default)] pub struct Blend; dsp!(Blend, |s, n, p, i, o| { let t = (p[0] + i[2].mono(0.0)).clamp(0.0, 1.0); let (a, b) = (i[0].or(0.0), i[1].or(0.0)); o[0] = both(|k| a[k] + (b[k] - a[k]) * t); });
#[derive(Default)] pub struct Slew { v: Option<St> }
dsp!(Slew, |s, n, p, i, o| { let x = i[0].or(0.0); let v = s.v.get_or_insert(x); for k in 0..2 { v[k] += (x[k] - v[k]) * ease(if x[k] > v[k] { p[0] } else { p[1] }); } o[0] = *v; });
#[derive(Default)] pub struct Hold { v: St, e: Edge }
dsp!(Hold, |s, n, p, i, o| { if s.e.up(i[1].mono(n.note.gate)) { s.v = i[0].or(0.0); } o[0] = s.v; });
#[derive(Default)] pub struct Transpose; dsp!(Transpose, |s, n, p, i, o| { let x = i[0].or(n.note.pitch); o[0] = both(|k| x[k] + p[0] + p[1] / 12.0); });
pub const SCALES: &str = "chromatic major minor dorian pentatonic minor-pentatonic blues whole-tone octaves";
#[derive(Default)] pub struct Quantize;
dsp!(Quantize, |s, n, p, i, o| {
    let set: &[i32] = [&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11][..], &[0, 2, 4, 5, 7, 9, 11], &[0, 2, 3, 5, 7, 8, 10], &[0, 2, 3, 5, 7, 9, 10], &[0, 2, 4, 7, 9], &[0, 3, 5, 7, 10], &[0, 3, 5, 6, 7, 10], &[0, 2, 4, 6, 8, 10], &[0]][(p[0] as usize).min(8)];
    let x = i[0].or(n.note.pitch); o[0] = both(|k| { let v = x[k].clamp(-20.0, 20.0) * 12.0 - p[1]; let base = (v / 12.0).floor() * 12.0; let mut best = f32::MAX; let mut at = 0.0; for oct in [-12.0, 0.0, 12.0] { for d in set { let c = base + oct + *d as f32; if (c - v).abs() < best { best = (c - v).abs(); at = c; } } } (at + p[1]) / 12.0 });
});
#[derive(Default)] pub struct Compare; dsp!(Compare, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(p[0])); o[0] = both(|k| (a[k] > b[k]) as u8 as f32); });
#[derive(Default)] pub struct Logic; dsp!(Logic, |s, n, p, i, o| { let (a, b) = (i[0].mono(0.0) > 0.5, i[1].mono(0.0) > 0.5); o[0] = [match p[0] as i32 { 0 => a && b, 1 => a || b, 2 => a != b, _ => !a } as u8 as f32; 2]; });

// ----- rhythm -----
#[derive(Default)] pub struct Clock;
dsp!(Clock, |s, n, p, i, o| { let l = beats(p[0] as i32 + 1); let t = n.beat / l; let k = t.floor(); let mut f = (t - k) as f32; if k as i64 % 2 != 0 { let w = p[2].clamp(0.0, 0.9) * 0.67; f = if f < w { 1.0 } else { f - w }; } o[0] = [(f < p[1].clamp(0.01, 0.99)) as u8 as f32; 2]; });
/// Walks through steps on each clock, starting at the first one.
#[derive(Default)] pub struct Walk { k: i64, on: bool, c: Edge, r: Edge }
impl Walk { pub fn go(&mut self, clock: f32, reset: f32, n: usize) -> usize { if self.r.up(reset) { self.on = false; } if self.c.up(clock) { self.k = if self.on { self.k + 1 } else { 0 }; self.on = true; } self.k.rem_euclid(n.max(1) as i64) as usize } }
#[derive(Default)] pub struct Steps { w: Walk }
dsp!(Steps, |s, n, p, i, o| { let c = i[0].mono(auto_clock(n)); let k = s.w.go(c, i[1].mono(0.0), p[0].clamp(1.0, 8.0) as usize); let on = p[9 + k] > 0.5; o[0] = [p[1 + k] / 12.0; 2]; o[1] = [if on && s.w.on { c } else { 0.0 }; 2]; });
/// Sixteenth notes, for sequencers without a clock.
pub fn auto_clock(n: &Now) -> f32 { ((n.beat * 4.0).fract() < 0.5) as u8 as f32 }
#[derive(Default)] pub struct Euclid { w: Walk }
dsp!(Euclid, |s, n, p, i, o| { let c = i[0].mono(auto_clock(n)); let steps = p[1].clamp(1.0, 32.0) as i64; let k = s.w.go(c, i[1].mono(0.0), steps as usize) as i64; let hit = ((k + p[2] as i64).rem_euclid(steps) * (p[0] as i64).clamp(0, steps)).rem_euclid(steps) < (p[0] as i64).clamp(0, steps); o[0] = [if hit && s.w.on { c } else { 0.0 }; 2]; });
#[derive(Default)] pub struct Chance { e: Edge, r: Rand, pass: bool }
dsp!(Chance, |s, n, p, i, o| { let g = i[0].mono(n.note.gate); if s.e.up(g) { s.pass = s.r.next(n.seed) < p[0]; } o[0] = [if s.pass { g } else { 0.0 }; 2]; o[1] = [if s.pass { 0.0 } else { g }; 2]; });
#[derive(Default)] pub struct Divide { w: Walk }
dsp!(Divide, |s, n, p, i, o| { let c = i[0].mono(auto_clock(n)); let k = s.w.go(c, i[1].mono(0.0), p[0].clamp(1.0, 64.0) as usize); o[0] = [if k == 0 && s.w.on { c } else { 0.0 }; 2]; });
#[derive(Default)] pub struct Dice { e: Edge, r: Rand, v: f32 }
dsp!(Dice, |s, n, p, i, o| { if s.e.up(i[0].mono(n.note.gate)) { s.v = s.r.next(n.seed) * 2.0 - 1.0; } o[0] = [(if p[1] > 0.5 { s.v } else { s.v * 0.5 + 0.5 }) * p[0]; 2]; });

// ----- space: these hear all voices together -----
#[derive(Default)] pub struct Delay { l: [Line; 2], t: f32, z: St }
dsp!(Delay, |s, n, p, i, o| {
    // sync, seconds, feedback, tone, ping-pong, mix
    let b = beats(p[0] as i32) as f32; let sec = if b > 0.0 { b * n.beats as f32 } else { p[1] }; let to = sec.clamp(0.001, 3.9) * RATE; if s.t == 0.0 { s.t = to; } s.t += (to - s.t) * 0.0002; let x = i[0].or(0.0);
    for l in &mut s.l { l.fit(RATE as usize * 4); } let y = [s.l[0].read(s.t), s.l[1].read(s.t)]; let c = 1.0 - (-TAU * (200.0 * 80f32.powf(p[3].clamp(0.0, 1.0))) * DT).exp(); for k in 0..2 { s.z[k] += (y[k] - s.z[k]) * c; }
    let fb = p[2].clamp(0.0, 1.05); let w = if p[4] > 0.5 { [(x[0] + x[1]) * 0.5 + s.z[1] * fb, s.z[0] * fb] } else { [x[0] + s.z[0] * fb, x[1] + s.z[1] * fb] }; for k in 0..2 { s.l[k].write((w[k] * 0.5).tanh() * 2.0); } o[0] = both(|k| x[k] * (1.0 - p[5]) + y[k] * p[5]);
});
#[derive(Default)] pub struct Reverb { l: [Line; 8], z: [f32; 8], t: f32 }
dsp!(Reverb, |s, n, p, i, o| {
    // seconds, size, damping, mix
    const LEN: [f32; 8] = [1123.0, 1381.0, 1613.0, 1873.0, 2137.0, 2447.0, 2767.0, 3121.0]; let x = i[0].or(0.0); s.t = (s.t + 0.31 * DT).fract(); let size = p[1].clamp(0.2, 2.0); let damp = 1.0 - p[2].clamp(0.0, 0.98) * 0.9; let mut y = [0.0; 8];
    for k in 0..8 { s.l[k].fit(8192); let r = s.l[k].read(LEN[k] * size + 6.0 * ((s.t + k as f32 / 8.0) * TAU).sin()); s.z[k] += (r - s.z[k]) * damp; y[k] = s.z[k]; }
    let wet = [(y[0] + y[2] - y[4] + y[6]) * 0.5, (y[1] - y[3] + y[5] + y[7]) * 0.5]; let mean = y.iter().sum::<f32>() * 0.25;
    for k in 0..8 { let g = 0.001f32.powf(LEN[k] * size * DT / p[0].max(0.05)); s.l[k].write((y[k] - mean) * g + x[k % 2] * 0.35); } o[0] = both(|k| x[k] * (1.0 - p[3]) + wet[k] * p[3]);
});
#[derive(Default)] pub struct Chorus { l: [Line; 2], t: f32 }
dsp!(Chorus, |s, n, p, i, o| { s.t = (s.t + p[0] * DT).fract(); let x = i[0].or(0.0); for k in 0..2 { s.l[k].fit(4096); s.l[k].write(x[k]); let a = |q: f32| (12.0 + 8.0 * p[1] * ((s.t + q + k as f32 * 0.25) * TAU).sin()) * 0.001 * RATE; let y = (s.l[k].read(a(0.0)) + s.l[k].read(a(0.5))) * 0.5; o[0][k] = x[k] * (1.0 - p[2]) + y * p[2]; } });
#[derive(Default)] pub struct Sum; dsp!(Sum, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| x[k] * p[0]); });
#[cfg(test)] #[test] fn every_sync_choice_has_a_length() {
    let of = |s: &str| if s == "free" { 0.0 } else if let Some((n, u)) = s.split_once('-') { let _ = u; n.parse::<f64>().unwrap() * 4.0 } else { let r = s.strip_prefix("1/").unwrap(); let (n, k) = if let Some(n) = r.strip_suffix('d') { (n, 1.5) } else if let Some(n) = r.strip_suffix('t') { (n, 2.0 / 3.0) } else { (r, 1.0) }; 4.0 / n.parse::<f64>().unwrap() * k };
    for (k, s) in SYNC.split(' ').enumerate() { assert!((beats(k as i32) - of(s)).abs() < 1e-9, "{s}"); }
}
