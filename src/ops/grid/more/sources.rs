//! More sound sources and chance.
use super::*;
use std::f32::consts::{PI, TAU};
mod chance; mod files; mod fm; mod struck; mod tables; mod tones;
use {chance::*, files::*, fm::*, struck::*, tables::*, tones::*};

table! { "wavetable_grid" Wavetable false, "sampler_grid" Sampler false, "grains_grid" Grains false, "fm_grid" TwoOp false, "phase_mod_grid" FourOp false, "sync_grid" SyncOsc false, "additive_grid" Additive false, "formant_osc_grid" Formant false,
    "organ_grid" Organ false, "bell_grid" Bell false, "pipe_grid" Pipe false, "drum_grid" Drum false, "sub_grid" SubOsc false, "crackle_grid" Crackle false, "random_walk_grid" RandomWalk false, "random_gates_grid" RandomGates false, "smooth_noise_grid" SmoothNoise false }

/// Removes a constant offset, which would only eat up loudness.
#[derive(Default)] struct Dc { x: f32, y: f32 }
impl Dc { fn go(&mut self, x: f32) -> f32 { self.y = x - self.x + 0.9993 * self.y; self.x = x; self.y } }
fn sine(t: f32) -> f32 { (t * TAU).sin() }
/// Formants of a, e, i, o and u: frequency, loudness and width of each.
const VOWELS: [[[f32; 3]; 3]; 5] = [[[730.0, 1.0, 110.0], [1090.0, 0.55, 120.0], [2440.0, 0.12, 170.0]], [[530.0, 1.0, 90.0], [1840.0, 0.3, 130.0], [2480.0, 0.16, 170.0]], [[270.0, 1.0, 80.0], [2290.0, 0.18, 140.0], [3010.0, 0.12, 180.0]], [[570.0, 1.0, 90.0], [840.0, 0.5, 110.0], [2410.0, 0.05, 170.0]], [[300.0, 1.0, 80.0], [870.0, 0.25, 100.0], [2240.0, 0.03, 170.0]]];
/// Formant `k` at a place between the vowels, from 0 for a to 4 for u.
fn vowel(v: f32, k: usize) -> [f32; 3] { let v = v.clamp(0.0, 4.0); let a = (v as usize).min(3); let t = v - a as f32; let (x, y) = (VOWELS[a][k], VOWELS[a + 1][k]); [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t] }

pub fn defs() -> Vec<OpDef> {
    let (os, mo, rh) = ("Sound sources", "Modulation", "Rhythm and notes"); let out: &[&str] = &["out"]; let semis = |d: OpDef| d.f("semis", "Semitones", 0.0, -36.0, 36.0);
    vec![
        semis(define("wavetable_grid", os, "Glides through a row of waves. Pick a built-in set, or load your own as a WAV file, which then replaces the set.", &["pitch", "position", "restart"], out).menu("set", "Waves", SETS).file("file", "Your own waves (WAV)").f("position", "Position", 0.3, 0.0, 1.0).f("depth", "Position depth", 0.5, -1.0, 1.0)).f("cents", "Fine tune", 0.0, -100.0, 100.0)
            .int("copies", "Copies", 1, 1, 4).f("detune", "Detune (semitones)", 0.15, 0.0, 2.0).f("spread", "Width", 0.7, 0.0, 1.0),
        define("sampler_grid", os, "Plays a sound file at the pitch of the note, up to three minutes of it. Without a file it plays a short built-in sound. The position input moves the start, and a negative speed plays backwards.", &["pitch", "gate", "speed", "position"], out).file("file", "Sound file").int("root", "Root note (semitones from middle C)", 0, -60, 60).f("start", "Start", 0.0, 0.0, 1.0).f("length", "Length", 1.0, 0.0, 1.0)
            .menu("loop", "Loop", "off forward ping-pong").f("fade", "Loop crossfade (ms)", 10.0, 0.0, 200.0).f("speed", "Speed", 1.0, -4.0, 4.0).tog("cut", "Stops when the gate closes", false).f("level", "Level", 1.0, 0.0, 2.0),
        define("grains_grid", os, "Cuts a sound into tiny overlapping grains. Load a file, or wire in a sound and it uses the last few seconds of that, where position 0 is now. Notes change the pitch of a file.", &["in", "pitch", "position"], out).file("file", "Sound file").f("size", "Grain size (ms)", 80.0, 5.0, 500.0).f("density", "Grains per second", 30.0, 0.5, 200.0).f("position", "Position", 0.1, 0.0, 1.0).f("spray", "Position spray (s)", 0.05, 0.0, 2.0)
            .f("semis", "Semitones", 0.0, -24.0, 24.0).f("scatter", "Pitch spray (semitones)", 0.0, 0.0, 12.0).f("loose", "Uneven timing", 0.5, 0.0, 1.0).f("width", "Width", 0.6, 0.0, 1.0).tog("freeze", "Stop recording", false).f("level", "Level", 1.0, 0.0, 2.0),
        semis(define("fm_grid", os, "One sine bends another, for electric pianos, basses and bells. Wire an envelope into index to change the brightness.", &["pitch", "index"], out)).f("ratio", "Ratio", 2.0, 0.125, 16.0).f("index", "Index", 1.5, 0.0, 12.0).f("feedback", "Feedback", 0.0, 0.0, 1.0).f("depth", "Index depth", 4.0, -12.0, 12.0),
        semis((1..=4).fold((1..=4).fold(define("phase_mod_grid", os, "Four sines that bend each other in the arrangement you choose. Operator 1 is always heard, and operator 4 can bend itself.", &["pitch", "bright", "level 2", "level 3", "level 4"], out).menu("kind", "Arrangement", "stack pairs branch fan spread trio free"), |d, k| d.f(&format!("r{k}"), &format!("Ratio {k}"), [1.0, 1.0, 2.0, 3.0][k - 1], 0.125, 16.0)), |d, k| d.f(&format!("l{k}"), &format!("Level {k}"), [1.0, 0.4, 0.3, 0.2][k - 1], 0.0, 1.0))
            .f("feedback", "Feedback of 4", 0.0, 0.0, 1.0).f("bright", "Brightness", 1.0, 0.0, 2.0)),
        semis(define("sync_grid", os, "A wave that a hidden second one keeps restarting. The note stays while you sweep the bite.", &["pitch", "sweep"], out).menu("kind", "Wave", "saw pulse sine").f("sync", "Sync (semitones)", 19.0, 0.0, 60.0).f("depth", "Sweep depth (octaves)", 2.0, -5.0, 5.0).f("width", "Pulse width", 0.5, 0.02, 0.98)),
        semis(define("additive_grid", os, "Builds a tone from up to 32 sines.", &["pitch", "tilt", "balance"], out)).f("partials", "Partials", 16.0, 1.0, 32.0).f("tilt", "Tilt (dB per octave)", -6.0, -24.0, 6.0).f("balance", "Odd or even", 0.0, -1.0, 1.0).f("stretch", "Stretch", 0.0, -0.3, 0.5),
        semis(define("formant_osc_grid", os, "A singing tone that moves from a through e, i and o to u.", &["pitch", "vowel"], out).f("vowel", "Vowel", 0.0, 0.0, 4.0).f("depth", "Vowel depth", 2.0, -4.0, 4.0).f("size", "Voice height", 1.0, 0.5, 2.0).f("focus", "Focus", 0.5, 0.0, 1.0)),
        semis([("16", 8.0), ("5 1/3", 8.0), ("8", 8.0), ("4", 3.0), ("2 2/3", 0.0), ("2", 0.0), ("1 3/5", 0.0), ("1 1/3", 0.0), ("1", 2.0)].iter().enumerate().fold(define("organ_grid", os, "An organ with nine drawbars, named by pipe length in feet.", &["pitch", "gate"], out), |d, (k, (n, v))| d.f(&format!("d{}", k + 1), &format!("Drawbar {n}"), *v, 0.0, 8.0)).f("click", "Key click", 0.2, 0.0, 1.0)),
        semis(define("bell_grid", os, "Struck metal and glass. Each gate strikes it, and it rings out by itself.", &["pitch", "gate"], out).menu("kind", "Kind", "church tube bar glass gong").f("ring", "Rings for (s)", 4.0, 0.05, 30.0).f("bright", "Brightness", 0.6, 0.0, 1.0).f("stretch", "Stretch", 0.0, -0.5, 0.5)),
        semis(define("pipe_grid", os, "A blown tube. An open one sounds like a flute, a closed one hollow like a clarinet.", &["pitch", "gate", "breath"], out).menu("kind", "Tube", "open closed").f("breath", "Breath", 0.5, 0.0, 1.0).f("air", "Air noise", 0.25, 0.0, 1.0).f("bright", "Brightness", 0.5, 0.0, 1.0).f("attack", "Attack (s)", 0.04, 0.001, 1.0).f("release", "Release (s)", 0.08, 0.001, 2.0)),
        define("drum_grid", os, "One drum sound, made from scratch on each gate. Its pitch only changes if you wire something into pitch.", &["gate", "pitch"], out).menu("kind", "Drum", "kick snare hat clap tom").f("tune", "Tune (semitones)", 0.0, -24.0, 24.0).f("tone", "Tone", 0.4, 0.0, 1.0).f("decay", "Decay (s)", 0.35, 0.02, 4.0).f("snap", "Snap", 0.5, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 2.0),
        define("sub_grid", os, "A plain low tone one or two octaves below the note, to put weight under another sound.", &["pitch"], out).menu("kind", "Wave", "sine triangle square").int("down", "Octaves down", 1, 1, 2).f("level", "Level", 0.8, 0.0, 1.0),
        define("crackle_grid", os, "The dust and scratches of an old record.", &["density"], out).f("density", "Pops per second", 20.0, 0.0, 400.0).f("size", "Pop length (ms)", 1.0, 0.05, 10.0).f("tone", "Brightness", 0.7, 0.0, 1.0).f("hiss", "Hiss", 0.1, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 2.0),
        define("random_walk_grid", mo, "Wanders up and down without a plan. With a clock it takes one step on each beat of it instead.", &["clock", "speed"], out).f("speed", "Speed", 1.0, 0.01, 50.0).f("range", "Range", 1.0, 0.0, 2.0).f("step", "Largest step with a clock", 0.3, 0.0, 1.0).tog("both", "Goes below zero", true),
        define("random_gates_grid", rh, "Gates at surprising moments, a set number per second on average.", &["speed"], out).f("rate", "Gates per second", 4.0, 0.05, 50.0).f("length", "Gate length (s)", 0.05, 0.001, 2.0).f("even", "Evenness", 0.0, 0.0, 1.0),
        define("smooth_noise_grid", mo, "Slow random movement, from soft swells to nervous shaking.", &["speed"], out).f("speed", "Speed (Hz)", 1.0, 0.01, 50.0).f("character", "Character", 0.2, 0.0, 1.0).f("depth", "Depth", 1.0, 0.0, 2.0).tog("both", "Goes below zero", true).tog("wide", "Different on each side", false),
    ]
}
#[cfg(test)] mod tests;
