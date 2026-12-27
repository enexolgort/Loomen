//! Shapers. Those that add strong overtones run at two or four times the sample rate.
use super::*;

#[derive(Default)] pub struct Fold { v: [Four; 2], z: [Level; 2] }
dsp!(Fold, |s, n, p, i, o| {
    // folding, stages, symmetry, level
    let x = i[0].or(0.0); let (d, m, b) = (p[0].max(0.0), p[1].clamp(1.0, 6.0) as i32, p[2].clamp(-1.0, 1.0)); let more = 0.3 + d * 0.03;
    let f = |x: f32| { let mut v = sine((x * d + b) * 0.25); for _ in 1..m { v = sine(v * more); } v }; let rest = f(0.0);
    for c in 0..2 { o[0][c] = s.z[c].run(s.v[c].run(x[c], f) - rest) * p[3]; }
});
#[derive(Default)] pub struct Rectify { v: [Twice; 2], z: [Level; 2] }
dsp!(Rectify, |s, n, p, i, o| {
    // kind, blend, remove offset
    let x = i[0].or(0.0); let t = p[1].clamp(0.0, 1.0); let half = p[0] > 0.5;
    for c in 0..2 { let y = s.v[c].run(x[c], |x| { let y = if half { x.max(0.0) } else { x.abs() }; x + (y - x) * t }); let flat = s.z[c].run(y); o[0][c] = if p[2] > 0.5 { flat } else { y }; }
});
#[derive(Default)] pub struct Chebyshev { v: [Four; 2], z: [Level; 2] }
dsp!(Chebyshev, |s, n, p, i, o| {
    // drive, harmonics 1 to 8, level. Each polynomial turns a full sine into exactly one overtone.
    let x = i[0].or(0.0); let h: [f32; 8] = p[1..9].try_into().unwrap(); let rest = -h[1] + h[3] - h[5] + h[7];
    for c in 0..2 { let y = s.v[c].run(x[c] * p[0], |x| { let x = x.clamp(-1.0, 1.0); let (mut a, mut b, mut y) = (1.0, x, h[0] * x); for h in &h[1..] { let t = 2.0 * x * b - a; a = b; b = t; y += h * t; } y }); o[0][c] = s.z[c].run(y - rest) * p[9]; }
});
#[derive(Default)] pub struct Tube { v: [Twice; 2], z: [Level; 2] }
dsp!(Tube, |s, n, p, i, o| {
    // drive, bias, level. The lower half gives way later than the upper one.
    let x = i[0].or(0.0); let b = p[1].clamp(-1.0, 1.0) * 1.2; let f = |v: f32| if v > 0.0 { soft(v) } else { 1.5 * soft(v / 1.5) }; let rest = f(b);
    for c in 0..2 { let y = s.v[c].run(x[c] * p[0], |x| f(x + b) - rest); o[0][c] = s.z[c].run(y) * p[2]; }
});
#[derive(Default)] pub struct Fuzz { v: [Four; 2], z: [Level; 2], t: [Pole; 2], env: St, open: St }
dsp!(Fuzz, |s, n, p, i, o| {
    // fuzz, gate, tone, level
    let x = i[0].or(0.0); let a = p[0].clamp(0.0, 1.0); let d = 2.0 + 300.0 * a * a * a; let g = warp(700.0 * (p[2].clamp(0.0, 1.0) * 4.6).exp2()); let least = p[1].clamp(0.0, 1.0).powi(2) * 0.5; const RISE: f32 = 0.02; const FALL: f32 = 0.0012;
    for c in 0..2 { s.env[c] = x[c].abs().max(s.env[c] * (1.0 - FALL)) + TINY; let on = s.env[c] > least; s.open[c] += (on as u8 as f32 - s.open[c]) * if on { RISE } else { 4.0 * FALL }; let w = d * s.open[c];
        let y = s.v[c].run(x[c] * w, |v| (v + 0.1 * a).clamp(-0.75, 1.0)); o[0][c] = s.t[c].low(s.z[c].run(y), g) * s.open[c].min(1.0) * p[3]; }
});
#[derive(Default)] pub struct Bitwise { v: [Twice; 2] }
dsp!(Bitwise, |s, n, p, i, o| {
    // kind, number, level. Counts loudness in 255 steps and leaves the sign alone, so silence stays silent.
    let (x, b) = (i[0].or(0.0), i[1].v); for c in 0..2 { let k = if i[1].on { (b[c].abs() * 255.0).min(255.0) as i32 } else { p[1].clamp(0.0, 255.0) as i32 };
        o[0][c] = s.v[c].run(x[c], |x| { let m = (x.abs() * 255.0 + 0.5).min(255.0) as i32; if m == 0 { return 0.0; } let y = match p[0] as i32 { 0 => m & k, 1 => m ^ k, _ => m | k }; y as f32 * x.signum() / 255.0 }) * p[2]; }
});
#[derive(Default)] pub struct Levels { v: [Twice; 2] }
dsp!(Levels, |s, n, p, i, o| {
    // levels, softness, drive
    let x = i[0].or(0.0); let q = p[0].clamp(1.0, 64.0); let w = p[1].clamp(0.001, 1.0); let d = p[2] * q;
    for c in 0..2 { o[0][c] = s.v[c].run(x[c], |x| { let v = (x * d).clamp(-q, q); let k = v.round(); let r = v - k; (k + ((r.abs() - 0.5 + w * 0.5) / w).max(0.0).copysign(r)) / q }); }
});
/// A curve drawn as points: what goes in, a colon, what comes out.
pub fn curve(s: &str) -> Result<Vec<f32>, String> {
    let mut v = vec![]; for w in s.split_whitespace() { let (a, b) = w.split_once(':').ok_or(format!("'{w}' is not a point: write in:out, such as 0.5:1"))?; let n = |t: &str| t.parse::<f32>().ok().filter(|x| x.is_finite() && x.abs() <= 4.0).ok_or(format!("'{t}' is not a number between -4 and 4")); v.push((n(a)?, n(b)?)); }
    if v.len() < 2 { return Err("a curve needs at least two points".into()); } v.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok((0..=512).map(|k| { let x = k as f32 / 256.0 - 1.0; let j = v.partition_point(|p| p.0 <= x); if j == 0 { v[0].1 } else if j == v.len() { v[j - 1].1 } else { let (a, b) = (v[j - 1], v[j]); a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0) } }).collect())
}
#[derive(Default)] pub struct Transfer { v: [Twice; 2], t: Vec<f32> }
impl Dsp for Transfer {
    fn tick(&mut self, _: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // points, drive, level
        let (x, t) = (i[0].or(0.0), &self.t); if t.is_empty() { o[0] = x; return; }
        for c in 0..2 { o[0][c] = self.v[c].run(x[c] * p[1], |x| { let u = (x.clamp(-1.0, 1.0) + 1.0) * 256.0; let k = (u as usize).min(511); t[k] + (t[k + 1] - t[k]) * (u - k as f32) }) * p[2]; }
    }
    fn text(&mut self, _: usize, s: &str) -> Result<(), String> { self.t = curve(s)?; Ok(()) }
}

pub fn defs() -> Vec<OpDef> {
    let m = |t, h| define(t, "Shaping", h, &["in"], OUT1);
    let harm = (1..=8).fold(m("chebyshev_grid", "Adds chosen overtones to a sound. It is most exact with a sine at full level.").f("drive", "Drive", 1.0, 0.0, 4.0), |d, k| d.f(&format!("h{k}"), &if k == 1 { "Original tone".to_string() } else { format!("Overtone {k}") }, [1.0, 0.4, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0][k - 1], -1.0, 1.0));
    vec![
        m("fold_grid", "Folds the wave back each time it gets too loud, several times in a row. Bright and metallic.").f("amount", "Folding", 3.0, 0.0, 20.0).int("stages", "Stages", 2, 1, 6).f("symmetry", "Symmetry", 0.0, -1.0, 1.0).f("level", "Level", 0.7, 0.0, 2.0),
        m("rectify_grid", "Flips the lower half of the wave up, or cuts it off. Adds an octave.").menu("kind", "Type", "full half").f("blend", "Blend", 1.0, 0.0, 1.0).tog("centre", "Remove the offset", true),
        harm.f("level", "Level", 0.6, 0.0, 2.0),
        m("tube_grid", "Warm distortion that rounds one side of the wave more than the other.").f("drive", "Drive", 2.5, 0.0, 20.0).f("bias", "Unevenness", 0.3, -1.0, 1.0).f("level", "Level", 0.7, 0.0, 2.0),
        m("fuzz_grid", "Hard, buzzing distortion that chokes off when the sound gets quiet.").f("amount", "Fuzz", 0.6, 0.0, 1.0).f("gate", "Choke below", 0.15, 0.0, 1.0).f("tone", "Brightness", 0.6, 0.0, 1.0).f("level", "Level", 0.5, 0.0, 2.0),
        define("bitwise_grid", "Shaping", "Switches single bits of the sound on or off, for digital grit. A second sound can take the place of the number.", &["in", "bits"], OUT1).menu("kind", "Type", "keep flip set").int("number", "Number (bits)", 180, 0, 255).f("level", "Level", 0.7, 0.0, 2.0),
        m("slice_grid", "Turns a smooth wave into a staircase with few levels.").f("levels", "Levels on each side", 3.0, 1.0, 32.0).f("soft", "Round steps", 0.1, 0.0, 1.0).f("drive", "Drive", 1.0, 0.0, 8.0),
        m("transfer_grid", "Bends the sound along a curve of your own. Each point says what goes in and what comes out.").str("points", "Points (in:out)", "-1:-1 -0.4:-0.9 0:0 0.4:0.6 1:1").f("drive", "Drive", 1.0, 0.0, 8.0).f("level", "Level", 0.7, 0.0, 2.0),
    ]
}
