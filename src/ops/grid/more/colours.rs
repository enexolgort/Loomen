//! Tone colour: filters that move by themselves, wooden bodies, small speakers, tape.
use super::*;
use std::f32::consts::{PI, SQRT_2, TAU};
mod filters; mod tone;
#[cfg(test)] mod tests;
use {filters::*, tone::*};

/// Modules that are rightly silent in the test that plays every module.
#[cfg(test)] pub const QUIET: &[&str] = &[];

table! { "lowpass_gate_grid" PluckGate false, "morph_filter_grid" Morph false, "auto_wah_grid" AutoWah false, "band_split_grid" BandSplit false, "note_comb_grid" NoteComb false,
    "body_grid" Body true, "small_speaker_grid" SmallSpeaker true, "air_grid" Air false, "warm_tape_grid" WarmTape true, "auto_level_grid" AutoLevel true }
pub fn defs() -> Vec<OpDef> { [filters::defs(), tone::defs()].into_iter().flatten().collect() }

const OUT1: &[&str] = &["out"];
/// Far below hearing. Added to what circulates in filters, so that silence never turns into numbers the processor is slow with.
const TINY: f32 = 1e-20;
/// How far a filter moves in one sample at `f` hertz: a tangent, by a fraction that is right within a percent or two up to 20 kHz.
fn warp(f: f32) -> f32 { let x = (PI * f * DT).clamp(1e-4, 1.32); let q = x * x; x * (15.0 - q) / (15.0 - 6.0 * q) }
/// Rounds off smoothly and reaches exactly 1.
fn soft(x: f32) -> f32 { let x = x.clamp(-3.0, 3.0); x * (27.0 + x * x) / (27.0 + 9.0 * x * x) }
fn gain(db: f32) -> f32 { (db * 0.166_096_4).exp2() }
fn decibel(x: f32) -> f32 { x.max(1e-6).log2() * 6.0206 }
/// Pushes a sound into soft distortion, while one of half the full level keeps its peaks where they were.
fn push(x: f32, d: f32) -> f32 { soft(x * d) * 0.5 / soft(0.5 * d) }

/// The gentlest filter: 6 dB per octave.
#[derive(Default, Clone, Copy)] struct Pole(f32);
impl Pole { fn low(&mut self, x: f32, g: f32) -> f32 { let v = (x + TINY - self.0) * g / (1.0 + g); let y = v + self.0; self.0 = y + v; y } }
/// Two-pole filter that stays calm however fast it moves. Gives low, band and high; `k` is the damping, small for a sharp peak.
#[derive(Default, Clone, Copy)] struct Two([f32; 2]);
impl Two { fn run(&mut self, x: f32, g: f32, k: f32) -> [f32; 3] { let z = &mut self.0; let a = 1.0 / (1.0 + g * (g + k)); let v3 = x + TINY - z[1]; let v1 = a * (z[0] + g * v3); let v2 = z[1] + g * v1; z[0] = 2.0 * v1 - z[0]; z[1] = 2.0 * v2 - z[1]; [v2, v1, x - k * v1 - v2] } }
/// Runs a shaper at twice the sample rate, so that new overtones above hearing are filtered away instead of folding back.
#[derive(Default, Clone, Copy)] struct Twice([[f32; 5]; 4]);
fn turns(mut x: f32, m: &mut [f32; 5], c: &[f32; 4]) -> f32 { x += TINY; for k in 0..4 { let y = m[k] + c[k] * (x - m[k + 1]); m[k] = x; x = y; } m[4] = x; x }
impl Twice { fn run(&mut self, x: f32, mut f: impl FnMut(f32) -> f32) -> f32 {
    const A: [f32; 4] = [0.077_115_08, 0.482_070_63, 0.796_820_5, 0.941_251_4]; const B: [f32; 4] = [0.265_968_53, 0.665_104_15, 0.884_101_5, 0.982_005_4];
    let [m0, m1, m2, m3] = &mut self.0; let (u, v) = (f(turns(x, m0, &A)), f(turns(x, m1, &B))); 0.5 * (turns(v, m2, &A) + turns(u, m3, &B))
} }
/// A short delay read along a curve through four samples, which keeps the top end while the length moves.
#[derive(Default)] struct Ring { b: Vec<f32>, w: usize }
impl Ring {
    fn fit(&mut self, n: usize) { if self.b.is_empty() { self.b = vec![0.0; n.next_power_of_two()]; } }
    fn write(&mut self, x: f32) { self.b[self.w] = x; self.w = (self.w + 1) & (self.b.len() - 1); }
    /// `back` = 1 is the newest sample; the curve needs one more on each side.
    fn read(&self, back: f32) -> f32 {
        let m = self.b.len() - 1; let back = back.clamp(2.0, m as f32 - 3.0); let k = back as usize; let t = back - k as f32; let at = |j: usize| self.b[(self.w + m + 1 - j) & m];
        let (a, b, c, d) = (at(k - 1), at(k), at(k + 1), at(k + 2)); b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    }
}
