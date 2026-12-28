//! More modules: space, time and spectrum.
use super::*;
use std::f32::consts::{PI, TAU};
mod spectrum; mod tape; mod tone;
#[cfg(test)] mod tests;
use {spectrum::*, tape::*, tone::*};

/// Modules that are rightly silent in the test that plays every module.
#[cfg(test)] pub const QUIET: &[&str] = &[];

table! { "freeze_grid" Freeze true, "spectral_blur_grid" SpectralBlur true, "convolve_grid" Convolve true,
    "reverse_grid" Reverse true, "tape_stop_grid" TapeStop true, "looper_grid" Looper true, "beat_slicer_grid" BeatSlicer true,
    "vocoder_grid" Vocoder true, "rotary_speaker_grid" Rotary true, "harmonizer_grid" Harmonizer false }
pub fn defs() -> Vec<OpDef> { [spectrum::defs(), tape::defs(), tone::defs()].into_iter().flatten().collect() }

const OUT1: &[&str] = &["out"];
/// Far below hearing. Added to what circulates in filters, so that silence never turns into numbers the processor is slow with.
const TINY: f32 = 1e-20;
fn space(ty: &'static str, help: &'static str, ins: &'static [&'static str]) -> OpDef { define(ty, "Space", help, ins, OUT1) }
/// Rounds off smoothly and reaches exactly 1.
fn soft(x: f32) -> f32 { let x = x.clamp(-3.0, 3.0); x * (27.0 + x * x) / (27.0 + 9.0 * x * x) }
fn smooth(x: f32) -> f32 { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }
fn mix(a: St, b: St, t: f32) -> St { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] }
/// What comes in, kept within reason so that no memory is filled with nonsense.
fn heard(i: &In) -> St { i.v.map(|x| if x.is_finite() { x.clamp(-8.0, 8.0) } else { 0.0 }) }

/// The last moments of a stereo sound. The length is a power of two. Places are in double precision: single is too coarse after a few seconds.
#[derive(Default)] struct Past { b: Vec<St>, w: usize }
impl Past {
    fn fit(&mut self, n: usize) { if self.b.len() != n { debug_assert!(n.is_power_of_two()); self.b = vec![[0.0; 2]; n]; self.w = 0; } }
    fn write(&mut self, x: St) { let m = self.b.len() - 1; self.b[self.w & m] = x; self.w = (self.w + 1) & m; }
    /// 0 is the newest sample.
    fn at(&self, k: usize) -> St { let n = self.b.len(); self.b[(self.w + 2 * n - 1 - k.min(n - 1)) & (n - 1)] }
    fn read(&self, back: f64) -> St {
        let back = back.clamp(0.0, self.b.len() as f64 - 4.0); let k = back as usize; let f = (back - k as f64) as f32; let b = self.at(k); if f == 0.0 { return b; }
        let (a, c, d) = (self.at(k.saturating_sub(1)), self.at(k + 1), self.at(k + 2)); both(|s| b[s] + 0.5 * f * (c[s] - a[s] + f * (2.0 * a[s] - 5.0 * b[s] + 4.0 * c[s] - d[s] + f * (3.0 * (b[s] - c[s]) + d[s] - a[s]))))
    }
}
/// Slides out what a jump would make click.
#[derive(Default)] struct Slide { last: St, rest: St }
impl Slide { fn run(&mut self, v: St, jump: bool) -> St { if jump { self.rest = both(|k| self.last[k] - v[k]); } self.last = both(|k| v[k] + self.rest[k]); self.rest = self.rest.map(|x| if x.abs() < 1e-9 { 0.0 } else { x * 0.985 }); self.last } }
/// Moves towards 0 or 1 in a straight line.
fn walk(v: &mut f32, on: bool, sec: f32) -> f32 { let d = DT / sec.max(0.0005); *v = if on { (*v + d).min(1.0) } else { (*v - d).max(0.0) }; *v }
