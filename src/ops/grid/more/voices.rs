//! More modules: instruments and other living sound sources. Slow things such as filters, vibrato and loudness of overtones
//! are worked out every 16 samples; everything that is heard moves smoothly in between.
use super::*;
use std::f32::consts::{PI, TAU};
mod blown; mod drops; mod struck; mod sung;
use {blown::*, drops::*, struck::*, sung::*};

/// Modules that are rightly silent in the test that plays every module.
#[cfg(test)] pub const QUIET: &[&str] = &[];

table! { "electric_piano_grid" Tines false, "bowed_grid" Bowed false, "reed_grid" Reed false, "brass_grid" Brass false, "gong_grid" Gong false, "singing_bowl_grid" Bowl false,
    "choir_grid" Choir false, "soft_pad_grid" Pad false, "pulsar_grid" Pulsar false, "water_drops_grid" Drops false }

/// Samples between two looks at the slow things.
const EVERY: u32 = 16;
const STEP: f32 = EVERY as f32 * DT;
fn unit(x: f32) -> f32 { x.clamp(0.0, 1.0) }
/// Loudness falls to a thousandth in this many seconds: the factor for one sample.
fn ring(sec: f32) -> f32 { (-6.9 * DT / sec.max(0.02)).exp() }
/// How hard the note is hit. A sequencer without a key gives no velocity, and then it is a firm medium.
fn touch(i: In, n: &Now) -> f32 { unit(i.mono(if n.note.vel > 0.0 { n.note.vel } else { 0.8 })) }
/// Fades a tone out before it passes the highest frequency. `d` is its speed in turns per sample.
fn heard(d: f32) -> f32 { unit((0.45 - d) * 30.0) }
/// A hill of height 1 around a frequency.
fn hill(f: f32, at: f32, wide: f32) -> f32 { let x = (f - at) / wide; 1.0 / (1.0 + x * x) }
/// A slow wave, cheap enough for the slow things. `t` counts turns.
#[derive(Default)] struct Slow(f32);
impl Slow { fn go(&mut self, hertz: f32) -> f32 { self.0 = (self.0 + hertz * STEP).fract(); (self.0 * TAU).sin() } }

/// A gate turned into loudness, rounded at both ends so that notes start and stop without a click.
#[derive(Default)] struct Swell { a: f32, v: f32, c: [f32; 2] }
impl Swell {
    fn set(&mut self, rise: f32, fall: f32) { self.c = [rise, fall].map(|s| 1.0 - (-DT * 7.5 / s.max(0.004)).exp()); }
    fn go(&mut self, on: bool) -> f32 { let c = self.c[!on as usize]; self.a += (on as u8 as f32 - self.a) * c; self.v += (self.a - self.v) * c; if self.v < 1e-7 { self.v = 0.0; } self.v }
}
/// Vibrato that waits a moment after the note starts, the way players do it. Gives octaves.
#[derive(Default)] struct Shake { on: f32, w: Slow }
impl Shake { fn go(&mut self, hit: bool, hertz: f32, depth: f32) -> f32 { if hit { self.on = -0.35; } self.on = (self.on + STEP * 1.6).min(1.0); let u = self.on.max(0.0); self.w.go(hertz) * depth * u * u / 12.0 } }

/// Two-pole filter whose setting is worked out only now and then. Gives lowpass and bandpass; a band has height 1.
#[derive(Default, Clone, Copy)] struct Two { a: f32, b: f32, g: f32, k: f32, q: f32 }
impl Two {
    fn set(&mut self, f: f32, k: f32) { self.g = (PI * f.clamp(20.0, 18000.0) * DT).tan(); self.k = k; self.q = 1.0 / (1.0 + self.g * (self.g + k)); }
    fn go(&mut self, x: f32) -> St { let v3 = x - self.b; let v1 = (self.a + self.g * v3) * self.q; let v2 = self.b + self.g * v1; self.a = 2.0 * v1 - self.a; self.b = 2.0 * v2 - self.b; [v2, v1 * self.k] }
}
/// A saw with its jump spread over four samples instead of two, which keeps high notes clean.
fn soft_saw(t: f32, d: f32) -> f32 {
    let step = |x: f32| if x < -1.0 { let u = x + 2.0; let u = u * u; u * u / 24.0 } else { 0.5 + x * (2.0 / 3.0) - x * x * x / 3.0 - x * x * x * x / 8.0 };
    2.0 * t - 1.0 + if t < 2.0 * d { 2.0 * step(-t / d) } else if t > 1.0 - 2.0 * d { -2.0 * step((t - 1.0) / d) } else { 0.0 }
}

/// A tone built from its overtones, all of them multiples of one turning point: exactly in tune, and nothing folds back.
struct Harm<const N: usize> { t: f32, a: [f32; N], da: [f32; N] }
impl<const N: usize> Default for Harm<N> { fn default() -> Self { Harm { t: 0.0, a: [0.0; N], da: [0.0; N] } } }
impl<const N: usize> Harm<N> {
    /// `to` tells how loud each overtone should be, starting from 1. The whole is brought to an even level times `level`.
    fn aim(&mut self, d: f32, level: f32, to: impl Fn(f32) -> f32) {
        let mut v = [0.0; N]; let (mut sum, mut pow) = (0.0, 0.0); for (k, v) in v.iter_mut().enumerate() { let h = (k + 1) as f32; if h * d > 0.45 { break; } *v = to(h) * heard(h * d); sum += *v; pow += *v * *v; }
        let g = level * 2.0 / (sum + pow.sqrt()).max(1e-4); for k in 0..N { self.da[k] = (v[k] * g - self.a[k]) / EVERY as f32; }
    }
    fn go(&mut self, d: f32) -> f32 {
        self.t = (self.t + d).fract(); let (y, x) = (self.t * TAU).sin_cos(); let mut z = [1.0, 0.0]; let mut v = 0.0;
        for k in 0..N { z = [z[0] * x - z[1] * y, z[0] * y + z[1] * x]; self.a[k] += self.da[k]; v += z[1] * self.a[k]; } v
    }
}

/// Parts that ring by themselves. Each has a loudness that falls, and what is heard follows it at its own pace, so a hit
/// never clicks and high parts can bloom late.
struct Modes<const N: usize> { x: [f32; N], y: [f32; N], c: [f32; N], s: [f32; N], /** Loudness aimed for. */ e: [f32; N], /** Loudness heard. */ a: [f32; N], fall: [f32; N], pace: [f32; N] }
impl<const N: usize> Default for Modes<N> { fn default() -> Self { Modes { x: [1.0; N], y: [0.0; N], c: [1.0; N], s: [0.0; N], e: [0.0; N], a: [0.0; N], fall: [0.0; N], pace: [0.0; N] } } }
impl<const N: usize> Modes<N> {
    /// Speed in turns per sample, seconds to ring, and seconds to appear.
    fn set(&mut self, k: usize, d: f32, sec: f32, rise: f32) {
        (self.s[k], self.c[k]) = (d.clamp(0.0, 0.5) * TAU).sin_cos(); self.fall[k] = ring(sec) * if d > 0.46 { 0.9 } else { 1.0 }; self.pace[k] = 1.0 - (-DT / rise.max(0.0003)).exp();
        // Rounding would slowly push the point off its circle.
        let fix = 1.5 - 0.5 * (self.x[k] * self.x[k] + self.y[k] * self.y[k]); self.x[k] *= fix; self.y[k] *= fix; if self.e[k] < 1e-7 && self.a[k] < 1e-7 { self.e[k] = 0.0; self.a[k] = 0.0; }
    }
    fn hit(&mut self, k: usize, a: f32, d: f32) { self.e[k] = self.e[k] * 0.35 + a * heard(d); }
    fn silent(&self) -> bool { self.e.iter().chain(&self.a).all(|x| *x == 0.0) }
    fn turn(&mut self) { for k in 0..N { let x = self.x[k] * self.c[k] - self.y[k] * self.s[k]; self.y[k] = self.x[k] * self.s[k] + self.y[k] * self.c[k]; self.x[k] = x; self.e[k] *= self.fall[k]; self.a[k] += (self.e[k] - self.a[k]) * self.pace[k]; } }
}

pub fn defs() -> Vec<OpDef> {
    let os = "Sound sources"; let out: &[&str] = &["out"]; let semis = |d: OpDef| d.f("semis", "Semitones", 0.0, -36.0, 36.0);
    let ends = |d: OpDef, a: f32, r: f32| d.f("attack", "Attack (s)", a, 0.005, 5.0).f("release", "Release (s)", r, 0.01, 8.0);
    vec![
        semis(define("electric_piano_grid", os, "A warm electric piano. Soft notes are round and clear, hard ones bark a little. It has its own fade, so you can wire it straight to the output.", &["pitch", "gate", "velocity"], out)).f("ring", "Rings for (s)", 7.0, 0.1, 12.0).f("touch", "Bark", 0.45, 0.0, 1.0).f("bell", "Bell", 0.3, 0.0, 1.0).f("pickup", "Tone, hollow to round", 0.5, 0.0, 1.0)
            .f("release", "Release (s)", 0.25, 0.02, 4.0).f("tremolo", "Side to side", 0.25, 0.0, 1.0).f("speed", "Side to side speed (Hz)", 3.2, 0.05, 12.0),
        ends(semis(define("bowed_grid", os, "A bow on a string, or a wet finger on a glass. It sounds for as long as the gate is open. Wire an envelope into pressure to lean into a note.", &["pitch", "gate", "pressure"], out).menu("kind", "Bow on", "string glass")).f("pressure", "Pressure", 0.5, 0.0, 1.0).f("bright", "Brightness", 0.35, 0.0, 1.0).f("noise", "Bow noise", 0.25, 0.0, 1.0).f("vibrato", "Vibrato (semitones)", 0.18, 0.0, 1.0), 0.18, 0.35),
        ends(semis(define("reed_grid", os, "A blown reed, from a woody clarinet to a breathy saxophone. More breath makes it brighter.", &["pitch", "gate", "breath"], out)).f("bore", "Clarinet to saxophone", 0.7, 0.0, 1.0).f("breath", "Breath", 0.55, 0.0, 1.0).f("bright", "Brightness", 0.35, 0.0, 1.0).f("air", "Air noise", 0.3, 0.0, 1.0).f("vibrato", "Vibrato (semitones)", 0.15, 0.0, 1.0), 0.07, 0.14),
        ends(semis(define("brass_grid", os, "A horn that opens up as it gets louder. A mute makes it soft and close, for late evenings.", &["pitch", "gate", "breath", "wah"], out).menu("mute", "Mute", "open cup wah")).f("breath", "Breath", 0.55, 0.0, 1.0).f("bright", "Brightness", 0.2, 0.0, 1.0).f("wah", "Hand opens the wah mute", 0.4, 0.0, 1.0).f("air", "Air noise", 0.15, 0.0, 1.0).f("vibrato", "Vibrato (semitones)", 0.15, 0.0, 1.0), 0.09, 0.16),
        semis(define("gong_grid", os, "A large gong. The hit is soft, then the shimmer blooms and slowly sinks back. Harder hits bring out more of it.", &["pitch", "gate", "velocity"], out)).f("ring", "Rings for (s)", 9.0, 0.2, 12.0).f("bloom", "Shimmer arrives after (s)", 0.5, 0.0, 3.0).f("bright", "Shimmer", 0.4, 0.0, 1.0).f("width", "Width", 0.7, 0.0, 1.0),
        semis(define("singing_bowl_grid", os, "A metal bowl that hums and slowly beats. Strike it, or rub its rim for as long as the gate is open.", &["pitch", "gate", "velocity"], out).menu("kind", "Play it by", "strike rub")).f("ring", "Rings for (s)", 10.0, 0.2, 12.0).f("beat", "Beating (Hz)", 0.8, 0.0, 10.0).f("bright", "Brightness", 0.35, 0.0, 1.0).f("swell", "Rubbing builds up in (s)", 1.5, 0.05, 8.0).f("width", "Width", 0.5, 0.0, 1.0),
        ends(semis(define("choir_grid", os, "Up to eight people singing the same note, each a little different. Wire an LFO into vowel to let them change from a through e, i and o to u.", &["pitch", "gate", "vowel"], out).int("singers", "Singers", 6, 1, 8)).f("vowel", "Vowel", 3.3, 0.0, 4.0).f("depth", "Vowel depth", 1.0, -4.0, 4.0).f("size", "Voice height", 1.0, 0.5, 2.0).f("loose", "Looseness", 0.4, 0.0, 1.0).f("air", "Breath noise", 0.2, 0.0, 1.0).f("bright", "Brightness", 0.35, 0.0, 1.0).f("width", "Width", 0.8, 0.0, 1.0), 0.35, 0.7),
        ends(semis(define("soft_pad_grid", os, "A warm bed of sound that moves slowly by itself. Hold a chord and listen. It needs nothing else.", &["pitch", "gate", "warmth"], out)).f("bright", "Dark to bright", 0.35, 0.0, 1.0).f("move", "Movement", 0.5, 0.0, 1.0).f("speed", "Movement speed (Hz)", 0.12, 0.01, 4.0).f("detune", "Detune (semitones)", 0.12, 0.0, 1.0).f("sub", "Octave below", 0.35, 0.0, 1.0).f("width", "Width", 0.8, 0.0, 1.0), 0.8, 1.8),
        semis(define("pulsar_grid", os, "A stream of tiny grains of tone. Fast enough it is a note, and with a few octaves down it falls apart into a rhythm.", &["pitch", "color", "slower"], out)).f("down", "Octaves down", 0.0, 0.0, 10.0).f("color", "Grain tone (Hz)", 520.0, 40.0, 8000.0).f("depth", "Color depth (octaves)", 1.0, -5.0, 5.0).f("cycles", "Waves in a grain", 3.0, 1.0, 24.0).f("skip", "Leaves out", 0.0, 0.0, 1.0).f("width", "Side to side", 0.3, 0.0, 1.0),
        define("water_drops_grid", os, "Drops falling into still water. In tune, every drop lands on a note that fits what you play. A gate adds a drop of its own.", &["pitch", "gate", "density"], out).f("rate", "Drops per second", 5.0, 0.0, 60.0).tog("tuned", "In tune", true).f("semis", "Semitones", 12.0, -24.0, 48.0).f("spread", "Different sizes (octaves)", 1.5, 0.0, 4.0).f("rise", "Pitch rises", 0.1, 0.0, 1.0).f("ring", "Rings for (s)", 0.35, 0.02, 3.0).f("width", "Width", 0.8, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 2.0),
    ]
}
#[cfg(test)] mod tests;
