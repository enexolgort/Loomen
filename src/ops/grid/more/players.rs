//! More modules: sequencers and note makers.
use super::*;
mod chart; mod jazz; mod patterns; mod touch;
use {chart::*, jazz::*, patterns::*, touch::*};

/// Modules that are rightly silent in the test that plays every module.
#[cfg(test)] pub const QUIET: &[&str] = &[];

table! { "chord_steps_grid" ChordSteps false, "walking_bass_grid" WalkingBass false, "improviser_grid" Improviser false, "acid_steps_grid" AcidSteps false, "shift_melody_grid" ShiftMelody false,
    "life_steps_grid" LifeSteps false, "break_steps_grid" BreakSteps false, "markov_notes_grid" Markov false, "strum_grid" Strum false, "humanize_grid" Humanize false }

/// Finds the steps of a sequencer: by counting the gates of a clock, or straight from the tempo, so that it never drifts.
#[derive(Default)] struct Pace { c: Edge, r: Edge, wired: bool, on: bool, high: bool, from: f64, k: i64, last: Option<i64>, since: f32, len: f32, /** How much of the step has passed. It goes beyond 1 while the next one is late. */ f: f32 }
impl Pace {
    /// True on the first sample of a step. `per` is the number of steps in a beat without a clock, and `swing` delays every second one then.
    fn go(&mut self, n: &Now, clock: In, restart: In, per: f64, swing: f32) -> bool {
        let again = self.r.up(restart.mono(0.0));
        if again || clock.on != self.wired { self.on = false; self.last = None; self.k = 0; }
        if clock.on != self.wired { self.wired = clock.on; self.high = false; self.c = Edge::default(); self.len = 0.0; self.since = 0.0; self.from = 0.0; }
        // Two samples early, so that a step that falls on a gate of some other clock is never one sample behind it.
        if again { self.from = n.beat - 2.0 * DT as f64 / n.beats.max(1e-6); }
        if clock.on {
            let c = clock.mono(0.0); self.high = c > 0.5; self.since += 1.0; let hit = self.c.up(c);
            if hit { if self.last.is_some() { self.len = self.since; } self.last = Some(0); self.since = 0.0; self.k = if self.on { self.k + 1 } else { 0 }; self.on = true; }
            self.f = if self.len > 0.0 { self.since / self.len } else { 0.0 }; hit
        } else {
            let x = (n.beat - self.from) * per; let k = x.floor(); self.k = k as i64; self.f = (x - k) as f32; self.on = true;
            if self.k & 1 == 1 { let w = swing.clamp(0.0, 0.9) * 0.67; if self.f < w { self.k -= 1; self.f += 1.0; } else { self.f -= w; } }
            let hit = self.last != Some(self.k); self.last = Some(self.k); hit
        }
    }
    /// Whether a note as long as this part of a step still sounds. The first gate of a clock has no known length yet, and passes as it is.
    fn open(&self, len: f32) -> bool { self.on && if self.wired && self.len == 0.0 { self.high } else { self.f < len } }
    fn at(&self, n: usize) -> usize { self.k.rem_euclid(n.max(1) as i64) as usize }
}
/// Closes an open gate for one sample when it is struck again, so that envelopes notice.
#[derive(Default)] struct Struck(bool);
impl Struck { fn out(&mut self, on: bool, hit: bool) -> St { self.0 = on && !(hit && self.0); [self.0 as u8 as f32; 2] } }

/// Semitones from middle C, as a number or a name such as c4 or d#3.
fn semi(w: &str) -> Option<f32> {
    if let Ok(x) = w.parse::<f32>() { return (x.abs() <= 96.0).then_some(x); }
    let (pc, rest) = letter(w)?; let oct = if rest.is_empty() { 4 } else { rest.parse::<i32>().ok().filter(|o| (-2..=10).contains(o))? }; Some((pc + (oct - 4) * 12) as f32)
}
fn words(s: &str) -> impl Iterator<Item = &str> { s.split(|c: char| c.is_whitespace() || c == ',' || c == '|').filter(|t| !t.is_empty()) }
fn sized<T>(v: Vec<T>, most: usize) -> Result<Vec<T>, String> { if v.is_empty() { Err("write at least one step, such as 0 3 - 7".into()) } else if v.len() > most { Err(format!("{} steps are too many, {most} is the most", v.len())) } else { Ok(v) } }
/// The nearest note of a scale from the scale menu, in semitones.
fn fit(n: &Now, semis: f32, scale: f32, root: f32) -> f32 { let mut i = [In::default(); INS]; i[0] = In { on: true, v: [semis / 12.0; 2] }; let mut o = [[0.0; 2]; OUTS]; Quantize.tick(n, &[scale, root], &i, &mut o); o[0][0] * 12.0 }

pub fn defs() -> Vec<OpDef> {
    let m = define; let rh = "Rhythm and notes"; let run: &[&str] = &["clock", "restart"]; let play: &[&str] = &["pitch", "gate"];
    let changes = |d: OpDef| d.str("chords", "Chords", "Dm9 | G13 | Cmaj9 | A7b9").int("beats", "Beats in a bar", 4, 1, 16);
    let scale = |d: OpDef| d.menu("scale", "Scale", "minor-pentatonic major minor dorian pentatonic chromatic blues whole-tone octaves").int("root", "Root (0 = C)", 0, 0, 11);
    vec![
        changes(m("chord_steps_grid", rh, "Plays chords written by name, such as Dm9 | G13 | Cmaj7, with three voices that move as little as possible. A bar line starts a new bar, chords inside a bar share it, and % repeats the bar before. A clock moves on by one chord each time.", run, &["low", "middle", "high"]))
            .int("middle", "Centre (semitones from middle C)", 0, -36, 36).tog("root", "Play the root too (off leaves it to a bass)", false).tog("open", "Low voice an octave down", false),
        changes(m("walking_bass_grid", rh, "Walks a jazz bass line through chords written by name, one note on each beat, and leads into the next chord. Give it the same chords as the chord steps.", run, play))
            .int("low", "Lowest note (semitones from middle C)", -32, -60, 12).f("chroma", "Half steps into the next chord", 0.6, 0.0, 1.0).f("skips", "Extra short notes", 0.15, 0.0, 1.0).f("length", "Note length", 0.85, 0.05, 0.98).int("seed", "Variation", 1, 0, 999),
        changes(m("improviser_grid", rh, "Improvises a melody over chords written by name. It lands on notes of the chord, breathes between phrases, and answers its own ideas. Wire level into a volume or a filter for expression.", run, &["pitch", "gate", "level"]))
            .int("notes", "Notes in a beat", 2, 1, 6).f("busy", "How busy", 0.65, 0.0, 1.0).f("leaps", "Leaps", 0.25, 0.0, 1.0).f("answers", "Answers itself", 0.7, 0.0, 1.0).int("phrase", "Bars in a phrase", 2, 1, 8).int("middle", "Centre (semitones from middle C)", 7, -36, 36).int("reach", "Reach up and down (semitones)", 11, 6, 30).f("swing", "Swing", 0.5, 0.0, 0.9).f("length", "Note length", 0.8, 0.05, 0.98).int("seed", "Variation", 1, 0, 999),
        m("acid_steps_grid", rh, "A bass line with slides and accents, written as semitones or note names. Put ~ after a note to slide into the next one and ! to stress it. A minus sign alone is a rest, and a dot holds the note before it.", run, &["pitch", "gate", "accent"])
            .str("notes", "Steps", "0! 0 12~ 0 - 3 0~ 10! 0 . 0 12! 0~ 7 3 -").int("semis", "Move by (semitones)", -24, -48, 48).f("slide", "Slide time (s)", 0.06, 0.0, 0.5).f("length", "Note length", 0.5, 0.05, 0.98),
        scale(m("shift_melody_grid", rh, "Loops a random melody that slowly turns into another one. Set the change to 0 to keep what you hear.", &["clock", "restart", "change"], &["pitch", "gate", "value"])
            .int("steps", "Steps", 8, 1, 64).f("change", "Chance that a note changes", 0.06, 0.0, 1.0).f("rests", "Rests", 0.2, 0.0, 1.0)).int("low", "Lowest note (semitones from middle C)", -12, -48, 36).f("range", "Range (octaves)", 1.5, 0.0, 5.0).f("length", "Note length", 0.5, 0.05, 0.98).int("seed", "Variation", 1, 0, 999),
        scale(m("life_steps_grid", rh, "A small world of living cells that plays itself: a line runs over it, high cells give high notes, and after each run they are born and die. New life arrives when it gets stuck. Crowd tells how full it is.", run, &["pitch", "gate", "crowd"])
            .int("steps", "Steps", 16, 3, 32).int("fill", "Cells at the start (%)", 30, 5, 90).int("runs", "Runs before it changes", 1, 1, 32)).int("low", "Lowest note (semitones from middle C)", -12, -48, 36).f("length", "Note length", 0.5, 0.05, 0.98).int("seed", "Variation", 1, 0, 999),
        m("break_steps_grid", rh, "Plays the slices of a drum loop in a new order. Wire position, gate and speed into a sampler, and set the length of that to one slice (1/16 = 0.0625). Write slice numbers: 3r plays backwards, 3*4 rolls, ? is any slice, a minus sign rests and a dot lets it ring.", run, &["position", "gate", "speed"])
            .str("order", "Slices", "1 2 3 4 5 6 7*2 8 1 2 11 11r 5 14*4 ? 16").int("slices", "Slices in the loop", 16, 1, 128).f("chaos", "Chance of another slice", 0.0, 0.0, 1.0).f("seconds", "Length of the file (s), to fit the tempo (0 = as recorded)", 0.0, 0.0, 60.0).int("beats", "Beats in the file", 8, 1, 128).f("length", "Gate length", 0.95, 0.05, 0.98),
        m("markov_notes_grid", rh, "Write a melody, and it keeps inventing new ones in the same style. A longer memory stays closer to yours. Numbers are semitones, a minus sign alone is a rest, and a dot holds the note before it.", run, play)
            .str("notes", "Melody to learn from", "0 3 7 10 7 3 5 . 3 0 -2 0 3 5 7 . 12 10 7 5 3 - 0 -").int("memory", "Notes it remembers", 1, 0, 6).f("surprise", "Surprise", 0.05, 0.0, 1.0).int("semis", "Move by (semitones)", 0, -48, 48).f("length", "Note length", 0.6, 0.05, 0.98).int("seed", "Variation", 1, 0, 999),
        m("strum_grid", rh, "Opens three gates one after the other, like a hand across strings. Give each voice of a chord its own.", &["gate"], &["low", "middle", "high"])
            .f("seconds", "Time between strings (s)", 0.03, 0.0, 1.0).menu("order", "Direction", "up down alternate random").f("speed", "Hand speeds up", 0.0, -1.0, 1.0),
        m("humanize_grid", rh, "Makes a stiff rhythm breathe: each gate comes slightly late and with its own strength. Multiply an envelope by level, and add drift to a pitch.", &["gate", "level"], &["gate", "level", "drift"])
            .f("late", "Latest (s)", 0.015, 0.0, 0.2).f("strength", "Uneven strength", 0.3, 0.0, 1.0).f("miss", "Missed notes", 0.0, 0.0, 1.0).f("cents", "Pitch drift (cents)", 6.0, 0.0, 100.0).int("seed", "Variation", 1, 0, 999),
    ]
}
#[cfg(test)] mod tests;
