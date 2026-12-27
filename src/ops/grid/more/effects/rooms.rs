//! Effects with a long memory: echoes, reverbs, and what plays the past again. They hear all voices together.
use super::*;

/// How much of a loop is left after going round once in `sec`, for a tail that rings for `ring` seconds.
fn left(sec: f32, ring: f32) -> f32 { (-9.965_784 * sec / ring.max(0.05)).exp2() }
/// Two readers that travel along a delay line at another speed, each silent while it jumps back.
#[derive(Default)] struct Shift { l: Line, t: f32 }
impl Shift { fn run(&mut self, x: f32, ratio: f32, len: f32) -> f32 {
    self.l.fit(8192); self.l.write(x + TINY); let d = (1.0 - ratio) / len; let y = [0.0, 0.5].map(|q| { let t = (self.t + q).fract(); let w = sine(t * 0.5); self.l.read(1.0 + t * len) * w * w });
    // Without a shift both readers would stand still and blur the sound, so the first one comes to the front.
    self.t = if d.abs() * len < 1e-4 { self.t + (0.5 - self.t) * 0.001 } else { (self.t + d).rem_euclid(1.0) }; y[0] + y[1]
} }
/// Blurs a sound in time without colouring it.
#[derive(Default)] struct Blur(Line);
impl Blur { fn run(&mut self, x: f32, len: f32, g: f32) -> f32 { self.0.fit(8192); let d = self.0.read(len); let v = x - g * d + TINY; self.0.write(v); d + g * v } }

#[derive(Default)] pub struct TapeEcho { l: [Line; 2], t: f32, a: f32, b: f32, z: [Pole; 2], h: [Pole; 2] }
dsp!(TapeEcho, |s, n, p, i, o| {
    // sync, seconds, feedback, wow, saturation, darkness, mix
    let b = beats(p[0] as i32) as f32; let to = (if b > 0.0 { b * n.beats as f32 } else { p[1] }).clamp(0.01, 7.9) * RATE; if s.t == 0.0 { s.t = to; } s.t += (to - s.t) * 0.0001; s.a = (s.a + 0.7 * DT).fract(); s.b = (s.b + 6.3 * DT).fract();
    let x = i[0].or(0.0); let wow = p[3].clamp(0.0, 1.0); let d = 0.5 + p[4].clamp(0.0, 1.0) * 2.5; let g = warp(9000.0 * (-p[5].clamp(0.0, 1.0) * 4.0).exp2()); let fb = p[2].clamp(0.0, 1.1);
    for c in 0..2 { s.l[c].fit(RATE as usize * 8); let q = c as f32 * 0.08; let y = s.l[c].read(s.t + wow * (150.0 * sine(s.a + q) + 9.0 * sine(s.b + q)).min(s.t * 0.5)); let y = s.z[c].low(y, g); let y = y - s.h[c].low(y, 0.004);
        s.l[c].write(soft((x[c] + y * fb) * d) / d); o[0][c] = x[c] + (y - x[c]) * p[6]; }
});
#[derive(Default)] pub struct MultiTap { l: [Line; 2], t: [f32; 4], z: St }
dsp!(MultiTap, |s, n, p, i, o| {
    // four times in sixteenths, four levels, four places, feedback, brightness, mix
    let x = i[0].or(0.0); let mut y = [0.0; 2]; let mut far = [0.0; 2]; let mut last = 0.0; let sixteenth = n.beats as f32 * 0.25 * RATE; for l in &mut s.l { l.fit(RATE as usize * 8); }
    for k in 0..4 { let to = (p[k] * sixteenth).clamp(48.0, 7.9 * RATE); if s.t[k] == 0.0 { s.t[k] = to; } s.t[k] += (to - s.t[k]) * 0.0002; let v = [s.l[0].read(s.t[k]), s.l[1].read(s.t[k])]; let side = p[8 + k].clamp(-1.0, 1.0); y[0] += v[0] * p[4 + k] * (1.0 - side.max(0.0)); y[1] += v[1] * p[4 + k] * (1.0 + side.min(0.0)); if s.t[k] > last { last = s.t[k]; far = v; } }
    // The longest echo is the one that goes round.
    let c = 1.0 - (-TAU * 400.0 * (p[13].clamp(0.0, 1.0) * 5.5).exp2() * DT).exp(); for k in 0..2 { s.z[k] += (far[k] - s.z[k]) * c + TINY; s.l[k].write(2.0 * soft((x[k] + s.z[k] * p[12].clamp(0.0, 1.0)) * 0.5)); } o[0] = both(|k| x[k] + (y[k] - x[k]) * p[14]);
});
#[derive(Default)] pub struct Shimmer { l: [Line; 8], z: [f32; 8], t: f32, up: [Shift; 2], thin: [Pole; 2], back: St }
dsp!(Shimmer, |s, n, p, i, o| {
    // seconds, size, shimmer, semitones, softness, mix
    const LEN: [f32; 8] = [1187.0, 1433.0, 1741.0, 2029.0, 2351.0, 2707.0, 3083.0, 3469.0]; let x = i[0].or(0.0); s.t = (s.t + 0.23 * DT).fract(); let size = p[1].clamp(0.2, 2.0); let damp = 1.0 - p[4].clamp(0.0, 1.0) * 0.85; let mut y = [0.0; 8];
    for k in 0..8 { s.l[k].fit(8192); let r = s.l[k].read(LEN[k] * size + 8.0 * sine(s.t + k as f32 / 8.0)); s.z[k] += (r - s.z[k]) * damp; y[k] = s.z[k]; }
    let wet = [(y[0] + y[2] - y[4] + y[6]) * 0.5, (y[1] - y[3] + y[5] + y[7]) * 0.5]; let mean = y.iter().sum::<f32>() * 0.25; let ratio = (p[3] / 12.0).clamp(-2.0, 2.0).exp2();
    // A long tail collects more, so less of it is sent round again; the limit in each line stops whatever still builds up.
    let g = left(2250.0 * size * DT, p[0]); let again = p[2].clamp(0.0, 1.0) * 1.6 * (1.0 - g * g).sqrt(); s.back = [0, 1].map(|c| { let v = s.up[c].run(wet[c], ratio, 3600.0); (v - s.thin[c].low(v, 0.012)) * again });
    for k in 0..8 { let g = left(LEN[k] * size * DT, p[0]); s.l[k].write(2.0 * soft(((y[k] - mean) * g + x[k % 2] * 0.35 + s.back[k % 2] + TINY) * 0.5)); } o[0] = both(|k| x[k] + (wet[k] - x[k]) * p[5]);
});
#[derive(Default)] pub struct Plate { pre: Line, d: [Blur; 4], a: [Blur; 2], b: [Blur; 2], l: [Line; 2], m: [Line; 2], z: [f32; 2], cross: [f32; 2], thin: f32, t: f32 }
dsp!(Plate, |s, n, p, i, o| {
    // before in ms, seconds, size, softness, mix. Two halves feed each other in a figure of eight, like Jon Dattorro's plate of 1997.
    let x = i[0].or(0.0); s.pre.fit(12288); s.pre.write((x[0] + x[1]) * 0.5); let v = s.pre.read(1.0 + p[0].clamp(0.0, 250.0) * 0.001 * RATE); s.thin += (v - s.thin) * 0.8; let mut v = s.thin; const R: f32 = RATE / 29761.0;
    for (d, (len, g)) in s.d.iter_mut().zip([(142.0, 0.75), (107.0, 0.75), (379.0, 0.625), (277.0, 0.625)]) { v = d.run(v, len * R, g); }
    s.t = (s.t + 0.9 * DT).fract(); let r = R * p[2].clamp(0.3, 1.5); let g = left(5320.0 * r * DT, p[1]); let damp = 1.0 - p[3].clamp(0.0, 1.0) * 0.9; const LEN: [[f32; 4]; 2] = [[672.0, 4453.0, 1800.0, 3720.0], [908.0, 4217.0, 2656.0, 3163.0]]; let was = s.cross;
    for c in 0..2 { let len = LEN[c]; s.l[c].fit(12288); s.m[c].fit(12288); let u = s.a[c].run(v + was[1 - c] * g, len[0] * r + 12.0 * sine(s.t + c as f32 * 0.25), -0.7); let q = s.l[c].read(len[1] * r); s.l[c].write(u + TINY); s.z[c] += (q - s.z[c]) * damp;
        let u = s.b[c].run(s.z[c] * g, len[2] * r, 0.5); s.cross[c] = s.m[c].read(len[3] * r); s.m[c].write(u + TINY); }
    // Seven points for each ear, picked so that nothing repeats.
    let wet = [0, 1].map(|c| { let e = 1 - c; let w: [f32; 7] = if c == 0 { [266.0, 2974.0, 1913.0, 1996.0, 1990.0, 187.0, 1066.0] } else { [353.0, 3627.0, 1228.0, 2673.0, 2111.0, 335.0, 121.0] }.map(|x| x * r); 0.6 * (s.l[e].read(w[0]) + s.l[e].read(w[1]) - s.b[e].0.read(w[2]) + s.m[e].read(w[3]) - s.l[c].read(w[4]) - s.b[c].0.read(w[5]) - s.m[c].read(w[6])) });
    o[0] = both(|k| x[k] + (wet[k] - x[k]) * p[4]);
});
#[derive(Default)] pub struct Stutter { l: [Line; 2], keep: [Vec<f32>; 2], len: usize, k: usize, e: Edge, wet: f32 }
dsp!(Stutter, |s, n, p, i, o| {
    // length, edges in ms, mix. The first pass comes from the running memory and is written down for the ones after it.
    const MOST: usize = RATE as usize * 8; if s.keep[0].is_empty() { for c in 0..2 { s.l[c].fit(MOST + 8); s.keep[c] = vec![0.0; MOST]; } }
    let x = i[0].or(0.0); let g = i[1].mono(((n.beat * 0.25).fract() >= 0.75) as u8 as f32); if s.e.up(g) { s.len = (([0.25, 0.125, 1.0 / 3.0, 0.5, 1.0, 2.0, 4.0][(p[0] as usize).min(6)] * n.beats * RATE as f64) as usize).clamp(64, MOST); s.k = 0; }
    let on = g > 0.5; s.wet = (s.wet + if on { 1.0 } else { -1.0 } / 144.0).clamp(0.0, 1.0); let mut y = [0.0; 2];
    if s.len > 0 { let at = s.k % s.len; let edge = (p[1].max(0.1) * 0.001 * RATE).min(s.len as f32 * 0.5); let w = ((at as f32 + 0.5).min((s.len - at) as f32 - 0.5) / edge).min(1.0); for c in 0..2 { if s.k < s.len { s.keep[c][at] = s.l[c].read(s.len as f32); } y[c] = s.keep[c][at] * w; } s.k += 1; if s.k >= 2 * s.len { s.k -= s.len; } }
    for c in 0..2 { s.l[c].write(x[c]); o[0][c] = x[c] + (y[c] - x[c]) * s.wet * p[2]; }
});
#[derive(Default)] pub struct PitchShift { v: [Shift; 2], z: St }
dsp!(PitchShift, |s, n, p, i, o| {
    // semitones, cents, grain in ms, feedback, mix
    let r = ((p[0] + p[1] * 0.01) / 12.0 + i[1].mono(0.0)).clamp(-3.0, 3.0).exp2(); let x = i[0].or(0.0); let len = p[2].clamp(5.0, 150.0) * 0.001 * RATE; let fb = p[3].clamp(0.0, 0.95);
    for c in 0..2 { let y = s.v[c].run(2.0 * soft((x[c] + s.z[c] * fb) * 0.5), r, len); s.z[c] = y; o[0][c] = x[c] + (y - x[c]) * p[4]; }
});

pub fn defs() -> Vec<OpDef> {
    let m = |t, h, i| define(t, "Space", h, i, OUT1); let one: &[&str] = &["in"];
    let four = |d: OpDef, n: &str, l: &str, v: [f32; 4], a: f32, b: f32| (0..4).fold(d, |d, k| d.f(&format!("{n}{}", k + 1), &l.replace('#', &(k + 1).to_string()), v[k], a, b));
    let taps = m("multi_tap_grid", "Four separate echoes in time with the tempo, each with its own level and place. Hears all voices together.", one);
    let taps = four(four(four(taps, "time", "Echo # after (sixteenths)", [3.0, 6.0, 8.0, 12.0], 0.25, 32.0), "level", "Level #", [0.8, 0.6, 0.5, 0.4], 0.0, 1.0), "pan", "Pan #", [-0.7, 0.7, -0.3, 0.3], -1.0, 1.0);
    vec![
        m("tape_echo_grid", "Echoes from an old tape machine: they waver, get darker and soften. Hears all voices together.", one).menu("sync", "Sync to tempo", SYNC).f("seconds", "Time (s)", 0.35, 0.01, 7.9).f("feedback", "Feedback", 0.5, 0.0, 1.1).f("wow", "Wavering", 0.3, 0.0, 1.0).f("drive", "Saturation", 0.4, 0.0, 1.0).f("dark", "Darkness", 0.4, 0.0, 1.0).f("mix", "Mix", 0.35, 0.0, 1.0),
        taps.f("feedback", "Repeat all", 0.3, 0.0, 1.0).f("tone", "Brightness", 0.7, 0.0, 1.0).f("mix", "Mix", 0.4, 0.0, 1.0),
        m("shimmer_grid", "A hall whose tail climbs by an octave again and again. Hears all voices together.", one).f("seconds", "Rings for (s)", 5.0, 0.2, 20.0).f("size", "Size", 1.2, 0.2, 2.0).f("shimmer", "Shimmer", 0.5, 0.0, 1.0).f("semis", "Climbs by (semitones)", 12.0, -12.0, 24.0).f("soft", "Softness", 0.4, 0.0, 1.0).f("mix", "Mix", 0.4, 0.0, 1.0),
        m("plate_grid", "A dense, bright reverb, like a large sheet of steel. Hears all voices together.", one).f("before", "Starts after (ms)", 10.0, 0.0, 250.0).f("seconds", "Rings for (s)", 2.0, 0.1, 20.0).f("size", "Size", 1.0, 0.3, 1.5).f("soft", "Softness", 0.3, 0.0, 1.0).f("mix", "Mix", 0.35, 0.0, 1.0),
        m("stutter_grid", "Repeats the last moment for as long as a gate is on. Without a gate it does so on the last beat of every bar.", &["in", "gate"]).menu("length", "Length of the slice", "1/16 1/32 1/8t 1/8 1/4 1/2 1-bar").f("edge", "Soft edges (ms)", 2.0, 0.1, 50.0).f("mix", "Mix", 1.0, 0.0, 1.0),
        m("pitch_shift_grid", "Moves a sound up or down without changing its speed. The shift input adds octaves.", &["in", "shift"]).f("semis", "Semitones", 7.0, -24.0, 24.0).f("cents", "Fine tune", 0.0, -100.0, 100.0).f("grain", "Grain (ms)", 60.0, 5.0, 150.0).f("feedback", "Feedback", 0.0, 0.0, 0.95).f("mix", "Mix", 1.0, 0.0, 1.0),
    ]
}
