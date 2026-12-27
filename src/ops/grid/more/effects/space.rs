//! Movement and loudness.
use super::*;

#[derive(Default)] pub struct Flanger { l: [Line; 2], t: f32 }
dsp!(Flanger, |s, n, p, i, o| {
    // speed, centre in ms, depth, feedback, width, mix
    s.t = (s.t + p[0] * DT).fract(); let x = i[0].or(0.0); let push = i[1].mono(0.0); let fb = p[3].clamp(-0.97, 0.97); let m = p[5].clamp(0.0, 1.0);
    for c in 0..2 { s.l[c].fit(4096); let w = (sine(s.t + c as f32 * 0.25 * p[4]) * p[2].clamp(0.0, 1.0) + push).clamp(-1.0, 1.0); let y = s.l[c].read(p[1].clamp(0.05, 20.0) * (1.0 + 0.95 * w) * 0.001 * RATE); s.l[c].write(4.0 * soft((x[c] + y * fb + TINY) * 0.25)); o[0][c] = x[c] + (y - x[c]) * m; }
});
#[derive(Default)] pub struct Phaser { z: [[Pole; 12]; 2], last: St, t: f32 }
dsp!(Phaser, |s, n, p, i, o| {
    // stages, speed, centre, depth in octaves, feedback, width, mix
    s.t = (s.t + p[1] * DT).fract(); let x = i[0].or(0.0); let push = i[1].mono(0.0); let m = p[0].clamp(2.0, 12.0) as usize; let fb = p[4].clamp(-0.95, 0.95); let mix = p[6].clamp(0.0, 1.0);
    for c in 0..2 { let g = warp((p[2] * ((sine(s.t + c as f32 * 0.25 * p[5]) + push).clamp(-2.0, 2.0) * p[3]).exp2()).clamp(10.0, 18000.0)); let mut y = 4.0 * soft((x[c] + s.last[c] * fb) * 0.25); for z in &mut s.z[c][..m] { y = 2.0 * z.low(y, g) - y; } s.last[c] = y; o[0][c] = x[c] + (y - x[c]) * mix; }
});
#[derive(Default)] pub struct RingMod { t: f32 }
dsp!(RingMod, |s, n, p, i, o| {
    // carrier, follow the note, mix
    s.t = (s.t + (p[0] * (n.note.pitch * p[1]).exp2() * DT).min(0.49)).fract(); let x = i[0].or(0.0); let k = i[1].or(sine(s.t)); let m = p[2].clamp(0.0, 1.0); o[0] = both(|c| x[c] * (1.0 - m + k[c] * m));
});
/// Splits a sound into two copies a quarter turn apart at every pitch: two chains of all-pass filters.
#[derive(Default, Clone, Copy)] struct Quarter { z: [[[f32; 4]; 4]; 2], late: f32 }
impl Quarter { fn run(&mut self, x: f32) -> St {
    const C: [[f32; 4]; 2] = [[0.479_400_87, 0.876_218_5, 0.976_597_6, 0.997_499_3], [0.161_758_5, 0.733_028_94, 0.945_349_7, 0.990_598_9]];
    let mut y = [x + TINY; 2]; for (j, y) in y.iter_mut().enumerate() { for (z, a) in self.z[j].iter_mut().zip(C[j]) { let v = a * (*y + z[3]) - z[1]; *z = [*y, z[0], v, z[2]]; *y = v; } }
    let a = self.late; self.late = y[0]; [a, y[1]]
} }
#[derive(Default)] pub struct FreqShift { q: [Quarter; 2], t: f32 }
dsp!(FreqShift, |s, n, p, i, o| {
    // hertz, input depth in hertz
    let f = (p[0] + i[1].mono(0.0) * p[1]).clamp(-20000.0, 20000.0); s.t = (s.t + f * DT).rem_euclid(1.0); let (a, b) = (sine(s.t + 0.25), sine(s.t)); let x = i[0].or(0.0);
    for c in 0..2 { let [u, v] = s.q[c].run(x[c]); o[0][c] = u * a + v * b; o[1][c] = u * a - v * b; }
});
#[derive(Default)] pub struct Compressor { peak: f32, cut: f32 }
dsp!(Compressor, |s, n, p, i, o| {
    // threshold, ratio, attack, release, knee, makeup, mix
    let x = i[0].or(0.0); let k = if i[1].on { i[1].v } else { x }; s.peak = k[0].abs().max(k[1].abs()).max(s.peak * 0.999) + TINY; let over = decibel(s.peak) - p[0]; let w = p[4].max(0.01);
    // The knee bends the curve gradually around the threshold.
    let over = if over < -w * 0.5 { 0.0 } else if over < w * 0.5 { (over + w * 0.5).powi(2) / (2.0 * w) } else { over }; let to = over * (1.0 - 1.0 / p[1].max(1.0));
    s.cut += (to - s.cut) * ease(if to > s.cut { p[2] } else { p[3] }); let g = 1.0 + (gain(p[5] - s.cut) - 1.0) * p[6].clamp(0.0, 1.0); o[0] = x.map(|x| x * g);
});
/// Samples the limiter looks ahead: two milliseconds.
const AHEAD: usize = 96;
#[derive(Default)] pub struct Limiter { l: [Line; 2], low: std::collections::VecDeque<(u32, f32)>, t: u32, env: f32, run: Vec<f32>, sum: f64 }
dsp!(Limiter, |s, n, p, i, o| {
    // ceiling, gain, release. The smallest gain needed in the window, averaged over the same time, is always low enough when the peak comes out.
    if s.run.is_empty() { s.run = vec![1.0; AHEAD]; s.sum = AHEAD as f64; s.env = 1.0; s.low.reserve(AHEAD + 2); for l in &mut s.l { l.fit(AHEAD + 8); } }
    let g = gain(p[1]); let x = i[0].or(0.0).map(|x| x * g); let top = gain(p[0]); let need = (top / x[0].abs().max(x[1].abs()).max(1e-9)).min(1.0);
    s.t = s.t.wrapping_add(1); while s.low.back().is_some_and(|b| b.1 >= need) { s.low.pop_back(); } s.low.push_back((s.t, need)); while s.t.wrapping_sub(s.low[0].0) >= AHEAD as u32 { s.low.pop_front(); }
    let least = s.low[0].1; s.env = if least < s.env { least } else { s.env + (least - s.env) * ease(p[2]) }; let at = s.t as usize % AHEAD; s.sum += (s.env - s.run[at]) as f64; s.run[at] = s.env; let g = (s.sum / AHEAD as f64) as f32;
    for c in 0..2 { s.l[c].write(x[c]); o[0][c] = (s.l[c].read(AHEAD as f32) * g).clamp(-top, top); }
});
#[derive(Default)] pub struct NoiseGate { peak: f32, on: bool, left: f32, g: f32 }
dsp!(NoiseGate, |s, n, p, i, o| {
    // threshold, attack, hold, release, floor. It closes 4 dB below where it opens, so it does not flutter.
    let x = i[0].or(0.0); let k = if i[1].on { i[1].v } else { x }; s.peak = k[0].abs().max(k[1].abs()).max(s.peak * 0.998) + TINY; let open = gain(p[0]);
    if s.peak > open { s.on = true; s.left = p[2]; } else if s.peak < open * 0.63 { s.left -= DT; if s.left <= 0.0 { s.on = false; } }
    let to = if s.on { 1.0 } else if p[4] <= -80.0 { 0.0 } else { gain(p[4]) }; s.g += (to - s.g) * ease(if s.on { p[1] } else { p[3] }.max(0.0005)); o[0] = x.map(|x| x * s.g);
});

pub fn defs() -> Vec<OpDef> {
    let m = |t, h, i| define(t, "Space", h, i, OUT1); let side: &[&str] = &["in", "side"];
    vec![
        m("flanger_grid", "The sweep of a jet passing by. Hears all voices together.", &["in", "sweep"]).f("speed", "Speed (Hz)", 0.2, 0.0, 8.0).f("centre", "Centre (ms)", 2.5, 0.05, 20.0).f("depth", "Depth", 0.7, 0.0, 1.0).f("feedback", "Feedback", 0.6, -0.97, 0.97).f("width", "Width", 0.5, 0.0, 1.0).f("mix", "Mix", 0.5, 0.0, 1.0),
        m("phaser_grid", "Soft notches that glide through the sound.", &["in", "sweep"]).int("stages", "Stages", 6, 4, 12).f("speed", "Speed (Hz)", 0.3, 0.0, 8.0).f("centre", "Centre (Hz)", 900.0, 50.0, 8000.0).f("depth", "Depth (octaves)", 1.5, 0.0, 4.0).f("feedback", "Feedback", 0.4, -0.95, 0.95).f("width", "Width", 0.3, 0.0, 1.0).f("mix", "Mix", 0.5, 0.0, 1.0),
        m("ring_mod_grid", "Multiplies a sound with a sine, or with the sound in carrier, for bells and robots.", &["in", "carrier"]).f("hertz", "Carrier (Hz)", 440.0, 0.1, 8000.0).f("track", "Follow the note", 0.0, 0.0, 1.0).f("mix", "Mix", 1.0, 0.0, 1.0),
        define("freq_shift_grid", "Space", "Moves every overtone by the same number of hertz, so harmony falls apart. The second output moves the other way.", &["in", "shift"], &["up", "down"]).f("hertz", "Shift (Hz)", 50.0, -4000.0, 4000.0).f("depth", "Shift depth (Hz)", 200.0, 0.0, 4000.0),
        m("compressor_grid", "Turns down what is too loud. Wire a kick into side to make the sound duck. Hears all voices together.", side).f("level", "Above (dB)", -18.0, -60.0, 0.0).f("ratio", "Ratio", 4.0, 1.0, 30.0).f("attack", "Attack (s)", 0.01, 0.0, 0.5).f("release", "Release (s)", 0.15, 0.01, 3.0).f("knee", "Soft knee (dB)", 6.0, 0.0, 24.0).f("makeup", "Makeup gain (dB)", 6.0, 0.0, 36.0).f("mix", "Mix", 1.0, 0.0, 1.0),
        m("limiter_grid", "Never lets the sound get louder than the ceiling. It is 2 ms late, to see peaks coming. Hears all voices together.", &["in"]).f("ceiling", "Ceiling (dB)", -1.0, -36.0, 0.0).f("gain", "Gain (dB)", 6.0, -12.0, 36.0).f("release", "Release (s)", 0.1, 0.005, 2.0),
        m("gate_fx_grid", "Shuts out quiet sounds such as hiss. Wire another sound into side to let that one open it.", side).f("level", "Opens at (dB)", -36.0, -80.0, 0.0).f("attack", "Attack (s)", 0.002, 0.0, 0.5).f("hold", "Hold (s)", 0.05, 0.0, 2.0).f("release", "Release (s)", 0.1, 0.001, 3.0).f("floor", "Level when shut (dB)", -80.0, -80.0, 0.0),
    ]
}
