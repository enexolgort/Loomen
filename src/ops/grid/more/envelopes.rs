//! More envelopes, level tools and mixing.
use super::*;
mod levels; mod shapes; mod stereo;
use levels::*; use shapes::*; use stereo::*;
#[cfg(test)] mod tests;

/// Bends a straight way from 0 to 1: positive starts fast, negative starts slowly. The opposite number undoes it.
fn bend(x: f32, c: f32) -> f32 { if c == 0.0 { return x; } let q = (c.clamp(-1.0, 1.0) * 4.0).exp2(); x * q / (1.0 + (q - 1.0) * x) }

table! { "ar_grid" AttackRelease false, "ahd_grid" AttackHold false, "dadsr_grid" LongEnv false, "segments_grid" Segments false, "fade_grid" Fade false, "lfo_shape_grid" ShapeLfo false, "wobble_grid" Wobble false, "peak_grid" Peak false, "transient_grid" Transient false,
    "amp_grid" Amp false, "bias_grid" Bias false, "clip_level_grid" ClipLevel false, "range_grid" MapRange false, "bipolar_grid" Sides false, "curve_grid" Curve false, "lag_grid" Lag false, "average_grid" Average false, "meter_db_grid" MeterDb false,
    "crossfade_grid" Crossfade false, "select_grid" Select false, "split_grid" Split false, "join_grid" Join false, "mid_side_grid" MidSide false, "width_grid" Width false, "balance_grid" Balance false, "stereo_mixer_grid" StereoMixer false, "send_grid" Send3 false, "sidechain_grid" Sidechain false }

pub fn defs() -> Vec<OpDef> {
    let m = define; let out: &[&str] = &["out"]; let (mo, mi) = ("Modulation", "Mixing and math"); let rate = &SYNC[5..];
    // Starts the menu just added at another item than its first, so that note lengths can stay in order.
    let begin = |mut d: OpDef, at: &str| { if let Some(p) = d.params.last_mut().and_then(Arc::get_mut) { p.default = Value::Str(at.into()); } d };
    let label = |mut d: OpDef, l: &str| { d.label = l.into(); d };
    vec![
        label(m("ar_grid", mo, "Rises while a gate is held and falls when it ends.", &["gate"], out), "Attack release").f("attack", "Attack (s)", 0.05, 0.0, 10.0).f("release", "Release (s)", 0.4, 0.0, 20.0).f("curve", "Curve (+ starts fast)", 0.4, -1.0, 1.0).f("touch", "Follow velocity", 0.0, 0.0, 1.0),
        label(m("ahd_grid", mo, "Rises, stays up for a set time and falls, however short the gate is.", &["gate"], out), "Attack hold decay").f("attack", "Attack (s)", 0.002, 0.0, 5.0).f("hold", "Hold (s)", 0.1, 0.0, 5.0).f("decay", "Decay (s)", 0.3, 0.0, 10.0).f("curve", "Curve (+ starts fast)", 0.4, -1.0, 1.0).f("touch", "Follow velocity", 0.0, 0.0, 1.0),
        label(m("dadsr_grid", mo, "A longer envelope with a delay before it and a hold at the top. It can repeat while the gate is held. The second output gives a short gate at each end.", &["gate"], &["out", "end"]), "Delay to release").f("delay", "Delay (s)", 0.0, 0.0, 5.0).f("attack", "Attack (s)", 0.01, 0.0, 10.0).f("hold", "Hold (s)", 0.05, 0.0, 5.0).f("decay", "Decay (s)", 0.4, 0.0, 10.0).f("sustain", "Sustain", 0.5, 0.0, 1.0).f("release", "Release (s)", 0.5, 0.0, 20.0)
            .f("rise", "Attack curve (+ starts fast)", 0.2, -1.0, 1.0).f("fall", "Fall curve (+ starts fast)", 0.5, -1.0, 1.0).tog("repeat", "Repeat attack to decay", false).f("touch", "Follow velocity", 0.0, 0.0, 1.0),
        m("segments_grid", mo, "An envelope drawn with points, each a time and a level. A loop repeats while the gate is held. If it starts and ends at the same point, it waits there.", &["gate"], &["out", "end"]).str("points", "Points (time:level)", "0:0 0.1:1 0.5:0.4 2:0").menu("unit", "Time counts in", "seconds beats").f("curve", "Curve (+ starts fast)", 0.0, -1.0, 1.0).tog("repeat", "Loop while held", false).int("first", "Loop from point", 2, 1, 32).int("last", "Loop to point", 3, 1, 32),
        m("fade_grid", mo, "Fades a whole part in while its gate is on and out when it ends. The second output is the fade itself.", &["in", "gate"], &["out", "level"]).menu("shape", "Shape", "smooth straight").f("fadein", "Fade in (s)", 2.0, 0.0, 60.0).f("fadeout", "Fade out (s)", 4.0, 0.0, 60.0),
        label(m("lfo_shape_grid", mo, "A slow wave that melts from sine to triangle, saw and square. Also gives it upside down and a quarter cycle ahead.", &["restart", "speed", "shape"], &["out", "inverted", "quarter"]).menu("sync", "Sync to tempo", SYNC), "Shape LFO").f("hertz", "Speed (Hz)", 1.0, 0.01, 30.0).f("shape", "Shape (sine to square)", 0.0, 0.0, 3.0).f("skew", "Lean", 0.0, -1.0, 1.0).f("phase", "Start in the cycle", 0.0, 0.0, 1.0).f("fadein", "Fade in (s)", 0.0, 0.0, 10.0).f("depth", "Depth", 1.0, 0.0, 2.0).tog("both", "Swings below zero", true),
        begin(begin(m("wobble_grid", mo, "A wave in time with the tempo. The input picks how fast, between two note lengths, for wobbling basses.", &["rate", "restart"], out).menu("slow", "Slowest", rate), "1/2").menu("fast", "Fastest", rate), "1/16").f("pick", "Speed (slowest to fastest)", 0.5, 0.0, 1.0).f("shape", "Shape (sine to square)", 0.0, 0.0, 3.0).f("depth", "Depth", 1.0, 0.0, 2.0).tog("both", "Swings below zero", false),
        m("peak_grid", mo, "Jumps to the loudest moment of a sound, stays there for a while, then falls.", &["in"], out).f("hold", "Hold (s)", 0.1, 0.0, 5.0).f("fall", "Fall (s)", 0.3, 0.0, 10.0).f("gain", "Gain", 1.0, 0.0, 10.0),
        label(m("transient_grid", mo, "Opens a gate at the start of each loud hit, such as a drum. The second output tells how strong the hit was.", &["in"], &["gate", "strength"]), "Hit detector").f("sense", "Sensitivity", 0.5, 0.0, 1.0).f("floor", "Ignore below", 0.05, 0.0, 1.0).f("length", "Gate length (s)", 0.03, 0.001, 1.0).f("gap", "Shortest gap (s)", 0.08, 0.005, 1.0),
        label(m("amp_grid", mi, "Makes a sound louder or quieter in decibels. -60 is silent.", &["in", "control"], out), "Amplifier").f("gain", "Gain (dB)", 0.0, -60.0, 24.0).f("depth", "Control depth (dB)", 12.0, -60.0, 60.0),
        m("bias_grid", mi, "Adds a fixed amount, and as much of a second input as you like.", &["in", "mod"], out).f("add", "Add", 0.0, -2.0, 2.0).f("depth", "Second input", 1.0, -4.0, 4.0),
        label(m("clip_level_grid", mi, "Keeps a signal between two levels, with a hard edge or a soft one.", &["in"], out), "Limit range").f("low", "Lowest", -1.0, -2.0, 2.0).f("high", "Highest", 1.0, -2.0, 2.0).f("soft", "Softness (0 is hard)", 0.0, 0.0, 1.0),
        m("range_grid", mi, "Stretches one range of values onto another, straight or along a curve.", &["in"], out).f("inlow", "From lowest", -1.0, -4.0, 4.0).f("inhigh", "From highest", 1.0, -4.0, 4.0).f("outlow", "To lowest", 0.0, -4.0, 4.0).f("outhigh", "To highest", 1.0, -4.0, 4.0).f("curve", "Curve (+ starts fast)", 0.0, -1.0, 1.0).tog("limit", "Stay inside the range", true),
        label(m("bipolar_grid", mi, "Turns a signal from 0 to 1 into one from -1 to 1, or back.", &["in"], out), "Change sides").menu("way", "Result", "both-sides above-zero"),
        m("curve_grid", mi, "Bends a value between 0 and 1. Negative values bend the same way.", &["in", "amount"], out).menu("kind", "Type", "power s-curve").f("amount", "Amount", 0.5, -1.0, 1.0),
        label(m("lag_grid", mi, "Glides to each new value in the same time, however far it is. Unwired, it follows the played note.", &["in"], out), "Glide").menu("kind", "Type", "linear exponential").f("time", "Time (s)", 0.01, 0.0, 5.0),
        m("average_grid", mi, "The average of a signal over the last moments.", &["in"], out).f("window", "Over (s)", 0.01, 0.0001, 1.0),
        label(m("meter_db_grid", mi, "Loudness in decibels, scaled so that the quietest level gives 0 and the loudest 1.", &["in"], out), "Decibel meter").f("low", "Quietest (dB)", -60.0, -120.0, -1.0).f("high", "Loudest (dB)", 0.0, -60.0, 24.0).f("fall", "Fall (s)", 0.3, 0.0, 5.0),
        m("crossfade_grid", mi, "Fades from one sound to another without getting quieter in the middle.", &["a", "b", "mix"], out).f("mix", "Mix", 0.5, 0.0, 1.0),
        m("select_grid", mi, "Lets one of six inputs through and switches without clicks. Input 6 can choose among the other five instead, from 0 to 1.", &["1", "2", "3", "4", "5", "6"], out).int("pick", "Input number", 1, 1, 6).tog("chooser", "Input 6 chooses", false).f("fade", "Switching time (s)", 0.005, 0.001, 2.0),
        label(m("split_grid", mi, "Takes a stereo sound apart into left and right.", &["in"], &["left", "right"]), "Split stereo"),
        label(m("join_grid", mi, "Puts a left and a right sound together into stereo.", &["left", "right"], out), "Join stereo"),
        label(m("mid_side_grid", mi, "Takes a stereo sound apart into its middle and its sides, or puts the two back together: middle into the first input, sides into the second.", &["in", "side"], &["out", "side"]), "Middle and sides").menu("way", "Direction", "take-apart put-together"),
        label(m("width_grid", mi, "Makes a stereo sound narrower or wider: 0 is mono, 1 leaves it alone.", &["in", "width"], out), "Stereo width").f("width", "Width", 1.0, 0.0, 2.0),
        m("balance_grid", mi, "Turns down the left or the right side of a stereo sound.", &["in", "balance"], out).f("balance", "Balance", 0.0, -1.0, 1.0),
        (1..=4).fold(m("stereo_mixer_grid", mi, "Mixes four sounds, each with its own level, place and mute.", &["1", "2", "3", "4"], out), |d, k| d.f(&format!("g{k}"), &format!("Level {k}"), 0.7, 0.0, 2.0).f(&format!("pan{k}"), &format!("Pan {k}"), 0.0, -1.0, 1.0).tog(&format!("mute{k}"), &format!("Mute {k}"), false)),
        m("send_grid", mi, "Sends one sound to three places, each at its own level.", &["in"], &["1", "2", "3"]).f("g1", "Level 1", 1.0, 0.0, 2.0).f("g2", "Level 2", 0.5, 0.0, 2.0).f("g3", "Level 3", 0.5, 0.0, 2.0),
        m("sidechain_grid", mi, "Turns the first sound down whenever the second is loud, for a pumping mix. Without a second sound it pumps on every beat.", &["in", "trigger"], &["out", "duck"]).f("level", "Loud means above", 0.1, 0.0, 1.0).f("amount", "Turn down by", 0.8, 0.0, 1.0).f("attack", "Attack (s)", 0.005, 0.0, 1.0).f("release", "Release (s)", 0.25, 0.0, 3.0),
    ]
}
