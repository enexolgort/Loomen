//! Filters.
use super::*;

#[derive(Default)] pub struct Diode { z: [[f32; 5]; 2] }
dsp!(Diode, |s, n, p, i, o| {
    // cutoff, resonance, drive, depth, follow. Four stages that load each other, solved together from the last to the first.
    // With this feedback the chain whistles at 1 / 0.6216 times the speed of one stage, once the feedback passes 22.2.
    let f = sweep(n, i, p[0], p[3], p[4]); let g = warp(f) * 0.6216; let k = p[1].clamp(0.0, 1.1) * 22.2; let x = i[0].or(0.0); let c = 1.0 + 2.0 * g; let slow = warp(f * 0.176);
    let b4 = g / c; let d3 = 1.0 / (c - g * b4); let b3 = g * d3; let d2 = 1.0 / (c - g * b3); let b2 = g * d2; let d1 = 1.0 / (c - 2.0 * g * b2); let b1 = 2.0 * g * d1; let all = b1 * b2 * b3 * b4;
    for c4 in 0..2 { let z = &mut s.z[c4]; let a4 = z[3] / c; let a3 = (z[2] + g * a4) * d3; let a2 = (z[1] + g * a3) * d2; let a1 = (z[0] + 2.0 * g * a2) * d1; let rest = a4 + b4 * (a3 + b3 * (a2 + b2 * a1));
        // The feedback leaves out the lowest tones, so the bass stays when the resonance goes up.
        let u = 3.0 * soft((x[c4] * p[2].max(0.1) * (1.0 + 0.2 * k) - k * (rest - z[4])) / (3.0 + 3.0 * k * all)) + TINY;
        let v1 = a1 + b1 * u; let v2 = a2 + b2 * v1; let v3 = a3 + b3 * v2; let v4 = a4 + b4 * v3; for (z, v) in z.iter_mut().zip([v1, v2, v3, v4]) { *z = 2.0 * v - *z; } z[4] += (v4 - z[4]) * slow / (1.0 + slow); o[0][c4] = 1.5 * soft(v4 * 0.9); }
});
/// Two poles with a limiter in the loop, at twice the sample rate. Gives low, band and high.
#[derive(Default, Clone, Copy)] struct Loop([f32; 2]);
impl Loop { fn run(&mut self, x: f32, g: f32, k: f32, fold: f32) -> [f32; 3] {
    let z = &mut self.0; let h = g / (1.0 + g); let q = 1.0 - h; let rest = q * (q * z[0] - z[1]); let w = (h * q * x + rest) / (1.0 - k * h * q);
    let u = if fold > 0.0 { let a = 1.0 + 6.0 * fold; 2.0 * soft((x + k * (w + (sine(w * a / TAU) / a.powf(0.6) - w) * (fold * 5.0).min(1.0))) * 0.5) } else { 1.2 * soft((x + k * w) / 1.2) } + TINY;
    let v = (u - z[0]) * h; let a = v + z[0]; z[0] = a + v; let v = (a - z[1]) * h; let b = v + z[1]; z[1] = b + v; [b, (a - b) * 2.0, u - 2.0 * a + b]
} }
#[derive(Default)] pub struct Sallen { v: [Twice; 2], z: [Loop; 2] }
dsp!(Sallen, |s, n, p, i, o| {
    // kind, cutoff, resonance, drive, depth, follow
    let g = warp(sweep(n, i, p[1], p[4], p[5]) * 0.5); let k = p[2].clamp(0.0, 1.0) * 2.1; let x = i[0].or(0.0); let d = p[3].max(0.1); let t = if p[0] > 0.5 { 2 } else { 0 };
    for c in 0..2 { let z = &mut s.z[c]; o[0][c] = s.v[c].run(x[c] * d, |x| z.run(x, g, k, 0.0)[t]); }
});
#[derive(Default)] pub struct FoldFilter { v: [Twice; 2], z: [Loop; 2] }
dsp!(FoldFilter, |s, n, p, i, o| {
    // kind, cutoff, resonance, folding, depth, follow
    let g = warp(sweep(n, i, p[1], p[4], p[5]) * 0.5); let k = p[2].clamp(0.0, 1.0) * 2.4; let x = i[0].or(0.0); let t = (p[0] as usize).min(2); let fold = p[3].clamp(0.0, 1.0).max(1e-4);
    for c in 0..2 { let z = &mut s.z[c]; o[0][c] = s.v[c].run(x[c], |x| z.run(x, g, k, fold)[t]); }
});
#[derive(Default)] pub struct OnePole { z: [Pole; 2] }
dsp!(OnePole, |s, n, p, i, o| { let g = warp(sweep(n, i, p[1], p[2], p[3])); let x = i[0].or(0.0); o[0] = [0, 1].map(|c| { let y = s.z[c].low(x[c], g); if p[0] > 0.5 { x[c] - y } else { y } }); });
#[derive(Default)] pub struct Steep { z: [[Two; 4]; 2] }
dsp!(Steep, |s, n, p, i, o| {
    // kind, slope, cutoff, resonance, depth, follow. The dampings make all stages together flat up to the cutoff.
    let g = warp(sweep(n, i, p[2], p[4], p[5])); let mut k: [f32; 4] = if p[1] > 0.5 { [1.961_57, 1.662_94, 1.111_14, 0.390_18] } else { [1.847_76, 0.765_37, 0.0, 0.0] }; let m = if p[1] > 0.5 { 4 } else { 2 };
    let r = p[3].clamp(0.0, 1.0); k[m - 1] += (0.04 - k[m - 1]) * r; let t = if p[0] > 0.5 { 2 } else { 0 }; let mut x = i[0].or(0.0);
    for c in 0..2 { for j in 0..m { x[c] = s.z[c][j].run(x[c], g, k[j])[t]; } for z in &mut s.z[c][m..] { *z = Two::default(); } } o[0] = x;
});
/// Where the first three resonances of the mouth lie, for a e i o u, and how strong they are.
const MOUTH: [[f32; 3]; 5] = [[740.0, 1150.0, 2500.0], [500.0, 1800.0, 2500.0], [280.0, 2250.0, 2950.0], [460.0, 820.0, 2500.0], [310.0, 700.0, 2300.0]];
const VOICE: [[f32; 3]; 5] = [[1.0, 0.65, 0.3], [1.0, 0.5, 0.35], [1.0, 0.45, 0.35], [1.0, 0.5, 0.15], [1.0, 0.35, 0.1]];
#[derive(Default)] pub struct Vowel { z: [[Two; 3]; 2] }
dsp!(Vowel, |s, n, p, i, o| {
    // vowel, size, sharpness, level, depth, follow
    let at = (p[0] + i[2].mono(0.0) * 4.0).clamp(0.0, 4.0); let a = (at as usize).min(3); let t = at - a as f32; let shift = sweep(n, i, p[1].clamp(-2.0, 2.0).exp2() * 1000.0, p[4], p[5]) * 0.001; let x = i[0].or(0.0); let mut y = [0.0; 2];
    let k = 0.35 - 0.31 * p[2].clamp(0.0, 1.0).sqrt();
    for j in 0..3 { let g = warp((MOUTH[a][j] + (MOUTH[a + 1][j] - MOUTH[a][j]) * t) * shift); let v = VOICE[a][j] + (VOICE[a + 1][j] - VOICE[a][j]) * t; for c in 0..2 { y[c] += s.z[c][j].run(x[c], g, k)[1] * k * v; } } o[0] = y.map(|y| y * p[3] * 2.0);
});
#[derive(Default)] pub struct Resonators { z: [[Two; 6]; 2], tune: Option<i32>, up: [f32; 6] }
dsp!(Resonators, |s, n, p, i, o| {
    // tuning, lowest tone, ring seconds, softness, spread, level, depth, follow
    if s.tune != Some(p[0] as i32) { s.tune = Some(p[0] as i32); let semis: [f32; 6] = match p[0] as i32 { 0 => [0.0, 4.0, 7.0, 12.0, 16.0, 19.0], 1 => [0.0, 3.0, 7.0, 12.0, 15.0, 19.0], 2 => [0.0, 5.0, 7.0, 12.0, 17.0, 19.0], 3 => [0.0, 3.0, 7.0, 10.0, 14.0, 19.0], 4 => [0.0, 7.0, 14.0, 21.0, 28.0, 35.0], _ => [0.0; 6] };
        s.up = std::array::from_fn(|k| match p[0] as i32 { 5 => 1.0 + k as f32, 6 => 1.0 + 2.0 * k as f32, _ => (semis[k] / 12.0).exp2() }); }
    let f = sweep(n, i, p[1], p[6], p[7]); let x = i[0].or(0.0); let ring = p[2].max(0.02); let less = 1.0 - 0.6 * p[3].clamp(0.0, 1.0); let wide = p[4].clamp(0.0, 1.0); let mut v = p[5]; let mut y = [0.0; 2];
    for k in 0..6 { let f = f * s.up[k];
        // Tones near the end of hearing fade out instead of piling up there.
        let v2 = v * ((16000.0 - f) / 3000.0).clamp(0.0, 1.0); v *= less; let (g, d) = (warp(f), (2.2 / (f * ring)).min(2.0)); let side = if k % 2 == 0 { [1.0, 1.0 - wide] } else { [1.0 - wide, 1.0] };
        for c in 0..2 { y[c] += s.z[c][k].run(x[c], g, d)[1] * d * v2 * side[c]; } } o[0] = y;
});
#[derive(Default)] pub struct PeakEq { z: [Two; 2] }
dsp!(PeakEq, |s, n, p, i, o| {
    // kind, centre, gain, sharpness, depth, follow
    let a = gain(p[2] * 0.5); let r = a.sqrt(); let g = warp(sweep(n, i, p[1], p[4], p[5])); let q = 1.0 / p[3].clamp(0.05, 40.0); let x = i[0].or(0.0);
    o[0] = [0, 1].map(|c| { let (x, z) = (x[c], &mut s.z[c]); match p[0] as i32 { 0 => { let k = q / a; x + k * (a * a - 1.0) * z.run(x, g, k)[1] } 1 => { let v = z.run(x, g / r, q); x + q * (a - 1.0) * v[1] + (a * a - 1.0) * v[0] } _ => { let v = z.run(x, g * r, q); a * a * x + q * (1.0 - a) * a * v[1] + (1.0 - a * a) * v[0] } } });
});
#[derive(Default)] pub struct Tilt { z: [Pole; 2] }
dsp!(Tilt, |s, n, p, i, o| { let r = gain(p[1]); let g = warp(sweep(n, i, p[0], p[2], p[3])) * r; let x = i[0].or(0.0); o[0] = [0, 1].map(|c| { let y = s.z[c].low(x[c], g); (x[c] - y) * r + y / r }); });
#[derive(Default)] pub struct DcBlock { z: [Pole; 2] }
dsp!(DcBlock, |s, n, p, i, o| { let g = warp(p[0].max(0.1)); let x = i[0].or(0.0); o[0] = [0, 1].map(|c| x[c] - s.z[c].low(x[c], g)); });
#[derive(Default)] pub struct Allpass { z: [[Pole; 8]; 2] }
dsp!(Allpass, |s, n, p, i, o| {
    // centre, stages, mix, depth, follow
    let g = warp(sweep(n, i, p[0], p[3], p[4])); let m = p[1].clamp(1.0, 8.0) as usize; let x = i[0].or(0.0); let t = p[2].clamp(0.0, 1.0);
    for c in 0..2 { let mut y = x[c]; for z in &mut s.z[c][..m] { y = 2.0 * z.low(y, g) - y; } o[0][c] = x[c] + (y - x[c]) * t; }
});

pub fn defs() -> Vec<OpDef> {
    let fi = "Filters"; let io: &[&str] = &["in", "cutoff"]; let m = |t, h| define(t, fi, h, io, OUT1);
    vec![
        swept(m("diode_grid", "Squelchy low pass filter for acid bass lines. It whistles at full resonance.").f("cutoff", "Cutoff (Hz)", 900.0, 20.0, 18000.0).f("reso", "Resonance", 0.6, 0.0, 1.1).f("drive", "Drive", 1.5, 0.1, 8.0), 0.0),
        swept(m("sallen_grid", "Rough filter that distorts inside and screams at high resonance.").menu("kind", "Type", "lowpass highpass").f("cutoff", "Cutoff (Hz)", 1000.0, 20.0, 18000.0).f("reso", "Resonance", 0.6, 0.0, 1.0).f("drive", "Drive", 1.5, 0.1, 8.0), 0.0),
        swept(m("onepole_grid", "The gentlest filter, for taking off a little top or bottom.").menu("kind", "Type", "lowpass highpass").f("cutoff", "Cutoff (Hz)", 1000.0, 5.0, 18000.0), 0.0),
        swept(m("steep_grid", "Clean filter that cuts off sharply.").menu("kind", "Type", "lowpass highpass").menu("slope", "Slope (dB per octave)", "24 48").f("cutoff", "Cutoff (Hz)", 1000.0, 20.0, 18000.0).f("reso", "Resonance", 0.0, 0.0, 1.0), 0.0),
        swept(define("vowel_grid", fi, "Makes a sound speak: glides through the vowels A, E, I, O and U.", &["in", "cutoff", "vowel"], OUT1).f("vowel", "Vowel (0 = A, 4 = U)", 0.0, 0.0, 4.0).f("size", "Higher or lower voice (octaves)", 0.0, -1.0, 1.0).f("sharp", "Clearness", 0.5, 0.0, 1.0).f("level", "Level", 1.5, 0.0, 4.0), 0.0),
        swept(m("resonators_grid", "Six tones that ring along with whatever you play into them, like the strings of a sitar.").menu("tuning", "Tuning", "major minor suspended minor-ninth fifths series odd").f("cutoff", "Lowest tone (Hz)", 261.63, 20.0, 4000.0).f("ring", "Rings for (s)", 1.0, 0.02, 10.0).f("soft", "Softer upwards", 0.3, 0.0, 1.0).f("spread", "Width", 0.5, 0.0, 1.0).f("level", "Level", 1.5, 0.0, 8.0), 1.0),
        swept(m("peak_eq_grid", "Raises or lowers one part of the sound: a bell, everything below, or everything above.").menu("kind", "Type", "bell low-shelf high-shelf").f("cutoff", "Centre (Hz)", 1000.0, 20.0, 18000.0).f("gain", "Gain (dB)", 6.0, -24.0, 24.0).f("sharp", "Sharpness", 0.7, 0.1, 12.0), 0.0),
        swept(m("tilt_grid", "One knob from dark to bright. The centre stays as loud as it was.").f("cutoff", "Centre (Hz)", 800.0, 50.0, 10000.0).f("tilt", "Darker or brighter (dB)", 3.0, -18.0, 18.0), 0.0),
        swept(m("fold_filter_grid", "Filter whose resonance is folded back on itself, from hollow growls to noise.").menu("kind", "Type", "lowpass bandpass highpass").f("cutoff", "Cutoff (Hz)", 800.0, 20.0, 18000.0).f("reso", "Resonance", 0.45, 0.0, 1.0).f("fold", "Folding", 0.5, 0.0, 1.0), 0.0),
        define("dc_block_grid", fi, "Removes a constant offset that you cannot hear but that eats up volume.", &["in"], OUT1).f("cutoff", "Below (Hz)", 8.0, 1.0, 100.0),
        swept(m("allpass_grid", "Shifts low against high parts without changing the tone. Lower the mix to hear notches.").f("cutoff", "Centre (Hz)", 800.0, 20.0, 18000.0).int("stages", "Stages", 2, 1, 8).f("mix", "Mix", 1.0, 0.0, 1.0), 0.0),
    ]
}
