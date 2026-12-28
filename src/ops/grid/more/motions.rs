//! More modules: modulation, mixing and measuring.
use super::*;
mod mixes; mod moves;
use mixes::*; use moves::*;
#[cfg(test)] mod tests;

/// Modules that are rightly silent in the test that plays every module: drift only adds a few cents to a pitch, and there the pitch is 0.
#[cfg(test)] pub const QUIET: &[&str] = &["drift_grid"];

table! { "rise_fall_grid" RiseFall false, "attractor_grid" Attractor false, "spring_grid" Spring false, "vactrol_grid" Vactrol false, "drift_grid" Drift false,
    "song_sections_grid" Sections false, "scene_mixer_grid" Scenes false, "xy_mixer_grid" Corners false, "step_switch_grid" StepSwitch false, "auto_pan_grid" AutoPan false }

/// Values too small to hear become 0, because processors are very slow with them.
fn calm(x: f32) -> f32 { if x.abs() < 1e-12 { 0.0 } else { x } }
fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

pub fn defs() -> Vec<OpDef> {
    let m = define; let out: &[&str] = &["out"]; let (mo, mi, rh, fi, sp) = ("Modulation", "Mixing and math", "Rhythm and notes", "Filters", "Space");
    let label = |mut d: OpDef, l: &str| { d.label = l.into(); d };
    // Starts the menu just added at another item than its first.
    let begin = |mut d: OpDef, at: &str| { if let Some(p) = d.params.last_mut().and_then(Arc::get_mut) { p.default = Value::Str(at.into()); } d };
    vec![
        label(m("rise_fall_grid", mo, "Rises and falls, over and over or once for each gate. In follow it glides after the second input instead. The other outputs tell when it falls and when it is done, to start something else.", &["gate", "in", "speed"], &["out", "falling", "end"]), "Rise and fall").menu("kind", "Type", "loop once hold follow").menu("unit", "Time counts in", "seconds beats").f("rise", "Rise", 0.5, 0.0, 60.0).f("fall", "Fall", 1.5, 0.0, 60.0).f("risecurve", "Rise curve (+ starts fast)", 0.0, -1.0, 1.0).f("fallcurve", "Fall curve (+ starts fast)", 0.4, -1.0, 1.0),
        label(m("attractor_grid", mo, "Three slow movements that belong together but never repeat, for sounds that stay alive. A gate in freeze holds them still.", &["speed", "freeze"], &["x", "y", "z"]), "Strange attractor").menu("kind", "Type", "butterfly spiral wander").f("hertz", "Swings per second", 0.3, 0.0, 20.0).f("depth", "Depth", 1.0, 0.0, 2.0).tog("both", "Swings below zero", true),
        label(m("spring_grid", mo, "Follows a value as if it hung on a spring: it shoots past, swings and settles. A gate gives it a push. Unwired, it follows the played note.", &["in", "gate"], out), "Spring motion").f("hertz", "Swings per second", 4.0, 0.05, 40.0).f("bounce", "Bounce", 0.6, 0.0, 1.0).f("push", "Push at each gate", 0.5, -2.0, 2.0),
        m("vactrol_grid", fi, "Opens a sound quickly and closes it lazily, and makes it darker as it gets quieter, like something struck. Without a control it follows the played note.", &["in", "control"], &["out", "level"]).f("rise", "Opens in (s)", 0.008, 0.001, 1.0).f("fall", "Closes in (s)", 0.6, 0.01, 10.0).f("bright", "Brightness", 0.7, 0.0, 1.0).f("dark", "Darker when quiet", 1.0, 0.0, 1.0).f("touch", "Follow velocity", 0.0, 0.0, 1.0),
        label(m("drift_grid", rh, "Lets a pitch wander a little, like an old instrument that is never quite in tune. Each voice goes its own way.", &["pitch", "gate"], &["pitch"]), "Pitch drift").f("amount", "Wander (cents)", 7.0, 0.0, 100.0).f("speed", "Speed (Hz)", 0.4, 0.0, 10.0).f("each", "Each note off by (cents)", 3.0, 0.0, 100.0),
        (1..=3).fold(label(m("song_sections_grid", rh, "Brings up to three parts in and out at chosen bars, to build a whole song. Write bars such as 1-8 17-32, or 9- for from there on. Wire a sound in and it is faded; without one you get the fade itself, from 0 to 1.", &["1", "2", "3"], &["1", "2", "3"]), "Song sections"), |d, k| d.str(&format!("part{k}"), &format!("Part {k} plays in bars"), ["1-", "5-", "9-16 25-"][k - 1]))
            .f("fadein", "Fade in (bars)", 0.0, 0.0, 32.0).f("fadeout", "Fade out (bars)", 0.0, 0.0, 32.0).int("beats", "Beats in a bar", 4, 1, 32).int("loop", "Start over after bars (0 = never)", 0, 0, 999),
        m("scene_mixer_grid", mi, "Fades from one group of sounds to the next, every few bars. Each word is a scene and names the inputs you hear: 1 12 134. A 0 is silence.", &["1", "2", "3", "4", "5", "6"], &["out", "scene"]).str("scenes", "Scenes", "1 12 123 1234").f("bars", "Bars for each scene", 4.0, 0.25, 64.0).f("fade", "Fade (bars)", 1.0, 0.0, 64.0).int("beats", "Beats in a bar", 4, 1, 32).tog("repeat", "Start over at the end", true).f("level", "Level", 0.7, 0.0, 2.0),
        label(m("xy_mixer_grid", mi, "Four sounds in the corners of a square, and a point that moves between them. Wire slow waves into x and y to travel. A and b are at the bottom, c and d at the top.", &["a", "b", "c", "d", "x", "y"], out), "XY mixer").f("x", "Left to right", 0.5, 0.0, 1.0).f("y", "Bottom to top", 0.5, 0.0, 1.0).f("depth", "How far x and y move it", 0.5, 0.0, 1.0),
        begin(m("step_switch_grid", mi, "Moves on to the next wired input at each gate, without clicks. The second output gives its number.", &["clock", "1", "2", "3", "4", "5"], &["out", "number"]).menu("order", "Order", "forward back-and-forth random").menu("rate", "Without a clock, every", &SYNC[5..]), "1-bar").f("fade", "Switching time (s)", 0.005, 0.001, 5.0),
        begin(m("auto_pan_grid", sp, "Moves a sound around you in a circle, in time with the tempo if you like. Behind you it gets darker and quieter.", &["in", "speed"], out).menu("sync", "Sync to tempo", SYNC), "1-bar").f("hertz", "Speed (Hz)", 0.25, 0.0, 20.0).f("width", "Width", 0.8, 0.0, 1.0).f("behind", "Darker behind you", 0.5, 0.0, 1.0).f("phase", "Start in the circle", 0.0, 0.0, 1.0).tog("turn", "Turn the other way", false),
    ]
}
