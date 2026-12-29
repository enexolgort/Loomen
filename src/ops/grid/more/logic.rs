//! Pitch, math, logic and gates.
use super::*;
mod formula; mod maths; mod pitch; mod timing;
use {formula::*, maths::*, pitch::*, timing::*};
pub use timing::{LANE, drum_lane};

table! { "octave_grid" Octaves false, "ratio_grid" Ratio false, "pitch_scale_grid" Stretch false, "chord_grid" Chord false, "scale_custom_grid" OwnScale false, "arpeggio_grid" Arpeggio false, "pitch_to_hz_grid" ToHertz false, "detect_pitch_grid" Detect false, "bend_grid" Bend false,
    "long_steps_grid" LongSteps false, "drum_steps_grid" DrumSteps false, "gate_length_grid" GateLength false, "gate_delay_grid" GateDelay false, "gate_repeat_grid" GateRepeat false, "swing_grid" Swing false, "clock_multiply_grid" ClockMultiply false, "burst_grid" Burst false, "probability_seq_grid" ChanceSteps false, "song_position_grid" SongPosition false, "delay_note_grid" DelayNote false,
    "not_grid" Not false, "nand_nor_grid" NandNor false, "toggle_grid" Toggle false, "latch_grid" Latch false, "counter_grid" Counter false, "edge_grid" Edges false, "equal_grid" Equal false, "between_grid" Between false, "majority_grid" Majority false, "any_change_grid" AnyChange false,
    "subtract_grid" Subtract false, "divide_by_grid" DivideBy false, "power_grid" Power false, "exp_log_grid" ExpLog false, "absolute_grid" Absolute false, "sign_grid" Sign false, "round_grid" Rounding false, "modulo_grid" Modulo false, "minimum_grid" Minimum false, "maximum_grid" Maximum false, "product_grid" Product false, "average_of_grid" Average false,
    "formula_grid" Formula false, "slope_grid" Slope false, "integrate_grid" Integrate false, "constants_grid" Constants false }

/// Walks through steps on each clock like `Walk`, and tells whether it has started.
#[derive(Default)] struct March { k: usize, on: bool, c: Edge, r: Edge }
impl March {
    fn go(&mut self, clock: f32, restart: f32, n: usize) -> usize { if self.r.up(restart) { self.on = false; } if self.c.up(clock) { self.k = if self.on { self.k.wrapping_add(1) } else { 0 }; self.on = true; } self.k % n.max(1) }
    fn on(&self) -> bool { self.on }
}

pub fn defs() -> Vec<OpDef> {
    let m = define; let out: &[&str] = &["out"]; let six: &[&str] = &["1", "2", "3", "4", "5", "6"]; let (rh, lo, mi) = ("Rhythm and notes", "Logic", "Mixing and math");
    let time = |d: OpDef, sec: f32, most: f32| d.menu("sync", "Sync to tempo", SYNC).f("seconds", "Time (s)", sec as _, 0.0, most as _);
    let names = ["C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B"];
    vec![
        // Pitch
        m("octave_grid", rh, "Moves a pitch by whole octaves. A signal wired into shift moves it further, one octave for each 1.", &["pitch", "shift"], out).int("octaves", "Octaves", 0, -8, 8),
        m("ratio_grid", rh, "Multiplies the frequency of a pitch by a fraction, for pure intervals: 3/2 is a fifth, 5/4 a major third.", &["pitch"], out).int("top", "Multiply by", 3, 1, 64).int("bottom", "Divide by", 2, 1, 64),
        m("pitch_scale_grid", rh, "Stretches or shrinks the distance of a pitch from a root note. Below zero the melody turns upside down.", &["pitch"], out).f("amount", "Stretch", 2.0, -4.0, 4.0).f("root", "Root (semitones from middle C)", 0.0, -48.0, 48.0),
        m("chord_grid", rh, "Turns one pitch into a chord of three.", &["pitch"], &["low", "middle", "high"]).menu("kind", "Chord", CHORDS).int("inversion", "Inversion", 0, 0, 5),
        names.iter().enumerate().fold(m("scale_custom_grid", rh, "Moves a pitch to the nearest note that you switched on.", &["pitch"], out), |d, (k, l)| d.tog(&format!("n{k}"), l, [0, 2, 4, 5, 7, 9, 11].contains(&k))),
        m("arpeggio_grid", rh, "Plays the notes of a chord one after the other, starting from the played pitch. A new key starts it over.", &["pitch", "clock", "restart"], &["pitch", "gate"]).str("notes", "Notes (semitones)", "0 4 7 12").menu("order", "Order", "up down both random").int("octaves", "Octaves", 1, 1, 5).tog("held", "Only while a key is down", true),
        m("pitch_to_hz_grid", rh, "The frequency of a pitch. Wire octaves into a cutoff with a depth of 1 to make a filter follow the pitch exactly.", &["pitch"], &["frequency", "octaves"]).f("top", "Frequency that gives 1 (Hz)", 1000.0, 20.0, 20000.0),
        m("detect_pitch_grid", rh, "Listens to a single melody line and gives its pitch. It works best with simple sounds.", &["in"], &["pitch", "heard"]).f("top", "Highest note (Hz)", 1000.0, 50.0, 8000.0).f("glide", "Glide (s)", 0.02, 0.0, 1.0).f("quiet", "Ignore below level", 0.01, 0.0, 0.5),
        m("bend_grid", rh, "Bends a pitch up and down, like the wheel on a keyboard.", &["pitch", "bend"], out).f("bend", "Bend", 0.0, -1.0, 1.0).f("range", "Range (semitones)", 2.0, 0.0, 48.0),
        // Gates and sequencers
        m("long_steps_grid", rh, "A melody of up to 64 steps, written as semitones. A minus sign alone is a rest, and a dot holds the note before it.", &["clock", "restart"], &["pitch", "gate"]).str("notes", "Steps", "0 3 7 10 12 . 7 -"),
        m("drum_steps_grid", rh, "Three rhythms. Click and drag the squares, or type them as text: x is a hit and a dot is silence. Lanes of different lengths drift against each other.", &["clock", "restart"], &["a", "b", "c"]).str("a", "Lane a", "x...x...x...x...").str("b", "Lane b", "....x.......x...").str("c", "Lane c", "x.x.x.x.x.x.x.xx"),
        time(m("gate_length_grid", rh, "Sets how long a gate stays open, however long it was before.", &["gate"], out), 0.1, 10.0).tog("again", "New gates strike again", true),
        time(m("gate_delay_grid", rh, "Passes a gate on later.", &["gate"], out), 0.1, 10.0),
        time(m("gate_repeat_grid", rh, "Turns each gate into several quick ones, for rolls.", &["gate"], out).int("count", "How many", 4, 1, 32), 0.03, 2.0).f("length", "Gate length", 0.5, 0.02, 0.98),
        m("swing_grid", rh, "Plays every second gate a little late, for a swinging rhythm.", &["clock", "restart"], out).f("amount", "Swing", 0.33, 0.0, 0.9),
        m("clock_multiply_grid", rh, "Follows a clock and runs several times as fast.", &["clock"], out).int("by", "Times faster", 2, 1, 32).f("length", "Gate length", 0.5, 0.02, 0.98),
        m("burst_grid", rh, "Fires a burst of gates that can speed up, slow down and fade, like a bouncing ball. Level gets smaller with each gate.", &["gate"], &["gate", "level"]).int("count", "How many", 6, 1, 64).f("gap", "First gap (s)", 0.08, 0.002, 2.0).f("stretch", "Each gap times", 0.85, 0.5, 2.0).f("fade", "Fade", 0.15, 0.0, 1.0).f("length", "Gate length", 0.5, 0.02, 0.98),
        (1..=8).fold(m("probability_seq_grid", rh, "Eight steps, each with its own chance to play. The second output gets the steps that were left out.", &["clock", "restart"], &["yes", "no"]).int("steps", "Steps", 8, 1, 8), |d, k| d.f(&format!("c{k}"), &format!("Chance {k}"), [1.0, 0.25, 0.5, 0.25, 0.9, 0.25, 0.5, 0.4][k - 1], 0.0, 1.0)),
        m("song_position_grid", rh, "Where the music is: the bar and the beat, both counted from 1, and how much of the bar has passed.", &[], &["bar", "beat", "phase"]).int("beats", "Beats in a bar", 4, 1, 32).int("loop", "Count again after bars (0 = never)", 0, 0, 256),
        time(m("delay_note_grid", rh, "Keeps the pitch still from one gate to the next, so that notes do not change while they ring. It can also play the whole note later.", &["pitch", "gate"], &["pitch", "gate"]), 0.0, 10.0),
        // Logic
        m("not_grid", lo, "On while the gate is off, and off while it is on.", &["gate"], out),
        m("nand_nor_grid", lo, "The opposite of and and or: nand is off only while all inputs are on, nor is on only while none is.", &["a", "b", "c", "d"], out).menu("kind", "Type", "nand nor"),
        m("toggle_grid", lo, "Each gate switches it on or off in turn. The second output is the opposite.", &["gate", "restart"], &["a", "b"]),
        m("latch_grid", lo, "The first input switches it on, the second one off. In between it stays as it is.", &["set", "reset"], out).menu("wins", "Stronger input", "set reset"),
        m("counter_grid", lo, "Counts gates. The second output opens at the last one.", &["gate", "restart"], &["value", "end"]).int("to", "Count to", 8, 1, 256).tog("over", "Start over at the end", true).tog("unit", "Value from 0 to 1", false),
        m("edge_grid", lo, "A short gate when a gate opens, and another when it closes.", &["gate"], &["opens", "closes"]).f("length", "Length (s)", 0.005, 0.0, 1.0),
        m("equal_grid", lo, "On while two inputs are the same, or nearly.", &["a", "b"], out).f("value", "Compare with", 0.0, -1.0, 1.0).f("near", "May differ by", 0.01, 0.0, 1.0),
        m("between_grid", lo, "On while the input is between two levels. The second output is on while it is not.", &["in"], &["inside", "outside"]).f("low", "From", 0.0, -1.0, 1.0).f("high", "To", 0.5, -1.0, 1.0),
        m("majority_grid", lo, "On while more than half of the wired inputs are on.", six, out),
        m("any_change_grid", lo, "A short gate whenever the input changes, for example when a melody moves to another note.", &["in"], out).f("amount", "Smallest change", 0.01, 0.0, 1.0).f("length", "Length (s)", 0.01, 0.0, 1.0),
        // Math
        m("subtract_grid", mi, "The first input minus the second.", &["a", "b"], out).f("value", "Subtract", 0.0, -4.0, 4.0),
        m("divide_by_grid", mi, "The first input divided by the second. Dividing by almost nothing stops at the limit.", &["a", "b"], out).f("value", "Divide by", 2.0, -10.0, 10.0).f("limit", "Limit", 10.0, 0.1, 1000.0),
        m("power_grid", mi, "Raises the input to a power, which bends curves. Negative values stay negative.", &["in", "power"], out).f("power", "Power", 2.0, -4.0, 8.0),
        m("exp_log_grid", mi, "Exponential and logarithm, plain or in octaves: exp2 doubles with each 1, and log2 undoes it.", &["in"], out).menu("kind", "Type", "exp log exp2 log2"),
        m("absolute_grid", mi, "Folds everything below zero upwards.", &["in"], out),
        m("sign_grid", mi, "Gives 1 above zero, -1 below zero and 0 at zero.", &["in"], out).f("quiet", "Counts as zero up to", 0.0, 0.0, 1.0),
        m("round_grid", mi, "Moves a value to the nearest step, or always down or up.", &["in"], out).menu("kind", "Direction", "nearest down up").f("step", "Step size", 0.25, 0.0, 4.0),
        m("modulo_grid", mi, "What is left after dividing: the value starts again at zero each time it reaches the size.", &["in", "size"], out).f("size", "Size", 1.0, 0.0, 8.0),
        m("minimum_grid", mi, "The lowest of up to six inputs.", six, out),
        m("maximum_grid", mi, "The highest of up to six inputs.", six, out),
        m("product_grid", mi, "Multiplies up to six inputs.", six, out),
        m("average_of_grid", mi, "The average of the wired inputs, so that more inputs do not get louder.", six, out),
        m("formula_grid", mi, "Works out a formula with a, b, c, d, e, f, pitch and time (s). It knows + - * / % ^ < > <= >= == !=, pi, and sin cos tan abs min max floor fract sqrt exp log tanh clamp mix.", &["a", "b", "c", "d", "e", "f"], out).str("formula", "Formula", "tanh(a * 3)"),
        m("slope_grid", mi, "How fast the input rises or falls, up to 10 either way.", &["in"], out).f("per", "Change in this time (s)", 0.005, 0.0001, 10.0).f("smooth", "Smooth (s)", 0.005, 0.0, 1.0),
        m("integrate_grid", mi, "Adds up the input over time: a steady 1 climbs by the speed every second.", &["in", "restart"], out).f("speed", "Speed", 1.0, -100.0, 100.0).f("limit", "Limit", 1.0, 0.001, 100.0).menu("edge", "At the limit", "stop wrap"),
        m("constants_grid", mi, "Three numbers that never change by themselves.", &[], &["a", "b", "c"]).f("a", "Value a", 0.25, -4.0, 4.0).f("b", "Value b", 0.5, -4.0, 4.0).f("c", "Value c", 1.0, -4.0, 4.0),
    ]
}
#[cfg(test)] mod tests;
