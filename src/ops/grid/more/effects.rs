//! More filters, shapers and effects.
use super::*;
use std::f32::consts::{PI, TAU};
mod filters; mod rooms; mod shaping; mod space;
#[cfg(test)] mod tests;
use {filters::*, rooms::*, shaping::*, space::*};

table! { "diode_grid" Diode false, "sallen_grid" Sallen false, "onepole_grid" OnePole false, "steep_grid" Steep false, "vowel_grid" Vowel false, "resonators_grid" Resonators false,
    "peak_eq_grid" PeakEq false, "tilt_grid" Tilt false, "fold_filter_grid" FoldFilter false, "dc_block_grid" DcBlock false, "allpass_grid" Allpass false,
    "fold_grid" Fold false, "rectify_grid" Rectify false, "chebyshev_grid" Chebyshev false, "tube_grid" Tube false, "fuzz_grid" Fuzz false, "bitwise_grid" Bitwise false, "slice_grid" Levels false, "transfer_grid" Transfer false,
    "flanger_grid" Flanger true, "phaser_grid" Phaser false, "ring_mod_grid" RingMod false, "freq_shift_grid" FreqShift false, "compressor_grid" Compressor true, "limiter_grid" Limiter true, "gate_fx_grid" NoiseGate false,
    "tape_echo_grid" TapeEcho true, "multi_tap_grid" MultiTap true, "shimmer_grid" Shimmer true, "plate_grid" Plate true, "stutter_grid" Stutter true, "pitch_shift_grid" PitchShift true }
pub fn defs() -> Vec<OpDef> { [filters::defs(), shaping::defs(), space::defs(), rooms::defs()].into_iter().flatten().collect() }

const OUT1: &[&str] = &["out"];
/// Far below hearing. Added to what circulates in filters, so that silence never turns into numbers the processor is slow with.
const TINY: f32 = 1e-20;

/// The settings every filter ends with, and the frequency they lead to.
fn swept(d: OpDef, track: f32) -> OpDef { d.f("depth", "Cutoff depth (octaves)", 3.0, -8.0, 8.0).f("track", "Follow the note", track, 0.0, 1.0) }
fn sweep(n: &Now, i: &[In; INS], base: f32, depth: f32, track: f32) -> f32 { (base * (i[1].mono(0.0) * depth + n.note.pitch * track).clamp(-12.0, 12.0).exp2()).clamp(5.0, 20000.0) }
/// How far a filter moves in one sample at `f` hertz: a tangent, by a fraction that is right within a percent or two up to 20 kHz.
fn warp(f: f32) -> f32 { let x = (PI * f * DT).clamp(0.0, 1.32); let q = x * x; x * (15.0 - q) / (15.0 - 6.0 * q) }
/// Rounds off smoothly and reaches exactly 1.
fn soft(x: f32) -> f32 { let x = x.clamp(-3.0, 3.0); x * (27.0 + x * x) / (27.0 + 9.0 * x * x) }
/// A sine, counted in turns instead of radians.
fn sine(t: f32) -> f32 { let t = t - (t + if t < 0.0 { -0.5 } else { 0.5 }) as i32 as f32; let t = if t > 0.25 { 0.5 - t } else if t < -0.25 { -0.5 - t } else { t }; let x = t * TAU; let q = x * x; x * (1.0 - q * (1.0 / 6.0 - q * (1.0 / 120.0 - q / 5040.0))) }
fn gain(db: f32) -> f32 { (db * 0.166_096_4).exp2() }
fn decibel(x: f32) -> f32 { x.max(1e-6).log2() * 6.0206 }

/// The gentlest filter: 6 dB per octave.
#[derive(Default, Clone, Copy)] struct Pole(f32);
impl Pole { fn low(&mut self, x: f32, g: f32) -> f32 { let v = (x + TINY - self.0) * g / (1.0 + g); let y = v + self.0; self.0 = y + v; y } }
/// Clean two-pole filter. Gives low, band and high; `k` is the damping, small for a sharp peak.
#[derive(Default, Clone, Copy)] struct Two([f32; 2]);
impl Two { fn run(&mut self, x: f32, g: f32, k: f32) -> [f32; 3] { let z = &mut self.0; let a = 1.0 / (1.0 + g * (g + k)); let v3 = x + TINY - z[1]; let v1 = a * (z[0] + g * v3); let v2 = z[1] + g * v1; z[0] = 2.0 * v1 - z[0]; z[1] = 2.0 * v2 - z[1]; [v2, v1, x - k * v1 - v2] } }

/// Runs a shaper at twice the sample rate, so that new overtones above hearing are filtered away instead of folding back.
#[derive(Default, Clone, Copy)] struct Twice { m: [[f32; 5]; 4] }
const A8: [f32; 4] = [0.077_115_08, 0.482_070_63, 0.796_820_5, 0.941_251_4]; const B8: [f32; 4] = [0.265_968_53, 0.665_104_15, 0.884_101_5, 0.982_005_4];
const A4: [f32; 2] = [0.120_732_12, 0.663_202]; const B4: [f32; 2] = [0.390_362_2, 0.890_786_8];
fn turns<const N: usize>(mut x: f32, m: &mut [f32; 5], c: &[f32; N]) -> f32 { x += TINY; for k in 0..N { let y = m[k] + c[k] * (x - m[k + 1]); m[k] = x; x = y; } m[N] = x; x }
impl Twice {
    fn by<const N: usize>(&mut self, x: f32, a: &[f32; N], b: &[f32; N], mut f: impl FnMut(f32) -> f32) -> f32 { let [m0, m1, m2, m3] = &mut self.m; let (u, v) = (f(turns(x, m0, a)), f(turns(x, m1, b))); 0.5 * (turns(v, m2, a) + turns(u, m3, b)) }
    fn run(&mut self, x: f32, f: impl FnMut(f32) -> f32) -> f32 { self.by(x, &A8, &B8, f) }
}
/// The same at four times the rate.
#[derive(Default, Clone, Copy)] struct Four(Twice, Twice);
impl Four { fn run(&mut self, x: f32, mut f: impl FnMut(f32) -> f32) -> f32 { let (a, b) = (&mut self.0, &mut self.1); a.run(x, |v| b.by(v, &A4, &B4, &mut f)) } }
/// Takes away a constant offset.
#[derive(Default, Clone, Copy)] struct Level(Pole);
impl Level { fn run(&mut self, x: f32) -> f32 { x - self.0.low(x, 0.000_33) } }
