//! Sounds that speak, spin and sing along.
use super::*;

/// Clean band filter: the damping `k` is small for a narrow band. The peak is as loud as what goes in.
#[derive(Default, Clone, Copy)] struct Band([f32; 2]);
impl Band { fn run(&mut self, x: f32, c: &[f32; 3], k: f32) -> f32 { let z = &mut self.0; let v3 = x + TINY - z[1]; let v1 = c[0] * z[0] + c[1] * v3; let v2 = z[1] + c[1] * z[0] + c[2] * v3; z[0] = 2.0 * v1 - z[0]; z[1] = 2.0 * v2 - z[1]; v1 * k } }
fn tuned(f: f32, k: f32) -> [f32; 3] { let g = (PI * (f * DT).min(0.46)).tan(); let a = 1.0 / (1.0 + g * (g + k)); [a, g * a, g * g * a] }
const BANDS: usize = 20;
#[derive(Default)] pub struct Vocoder { a: [[Band; 2]; BANDS], b: [[[Band; 2]; 2]; BANDS], ca: [[f32; 3]; BANDS], cb: [[f32; 3]; BANDS], env: [f32; BANDS], t: [f32; 3], r: Rand, n: usize }
dsp!(Vocoder, |s, n, p, i, o| {
    // formant in semitones, sharpness, rise and fall in ms, breath, level, mix
    let k = 0.55 * (0.2f32).powf(p[1].clamp(0.0, 1.0)); if s.n % 64 == 0 { let up = (p[0] / 12.0).clamp(-3.0, 3.0).exp2(); for b in 0..BANDS { let f = 95.0 * 90f32.powf(b as f32 / (BANDS - 1) as f32); s.ca[b] = tuned(f, k); s.cb[b] = tuned((f * up).clamp(20.0, 19000.0), k); } } s.n = (s.n + 1) % 64;
    let voice = heard(&i[0]); let v = (voice[0] + voice[1]) * 0.5; let hiss = (s.r.next(n.seed) * 2.0 - 1.0) * p[4].clamp(0.0, 1.0);
    // Without a carrier, three saws on the played note speak.
    let mut c = if i[1].on { heard(&i[1]) } else { let mut y = [0.0; 3]; for (q, y) in y.iter_mut().enumerate() { let d = (hz(n.note.pitch - 1.0 + (q as f32 - 1.0) * 0.008) * DT).min(0.49); *y = saw(s.t[q], d) * 0.4; s.t[q] = (s.t[q] + d).fract(); } [y[0] + y[1], y[1] + y[2]] }; for c in &mut c { *c += hiss; }
    let (up, down) = (ease(p[2].clamp(0.1, 1000.0) * 0.001), ease(p[3].clamp(1.0, 5000.0) * 0.001)); let mut y = [0.0; 2];
    for b in 0..BANDS { let [a0, a1] = &mut s.a[b]; let e = a1.run(a0.run(v, &s.ca[b], k), &s.ca[b], k).abs(); s.env[b] += (e - s.env[b]) * if e > s.env[b] { up } else { down } + TINY; for q in 0..2 { let [b0, b1] = &mut s.b[b][q]; y[q] += b1.run(b0.run(c[q], &s.cb[b], k), &s.cb[b], k) * s.env[b]; } }
    // Narrow bands let less through, which is made up for here.
    let g = p[5] * 5.0 * (0.55 / k).sqrt(); o[0] = mix(voice, y.map(|y| 2.0 * soft(y * g * 0.5)), p[6].clamp(0.0, 1.0));
});
#[derive(Default)] pub struct Rotary { l: [Line; 2], turn: [f32; 2], speed: Option<[f32; 2]>, z: [f32; 4], air: St }
dsp!(Rotary, |s, n, p, i, o| {
    // fast, slow and fast speed, seconds to change, depth, drive, width, mix. The horn is light and quick to follow; the drum below takes its time and turns the other way.
    let x = heard(&i[0]); let to = if i[1].mono(p[0]) > 0.5 { p[2] } else { p[1] }.clamp(0.0, 15.0); let sp = s.speed.get_or_insert([to, to * 0.88]); sp[0] += (to - sp[0]) * ease(p[3] * 0.7); sp[1] += (to * 0.88 - sp[1]) * ease(p[3] * 2.0);
    s.turn[0] = (s.turn[0] + sp[0] * DT).fract(); s.turn[1] = (s.turn[1] + 1.0 - sp[1] * DT).fract(); let d = p[5].clamp(0.0, 1.0) * 4.0 + 0.25; let m = soft((x[0] + x[1]) * 0.5 * d) / d.min(1.0 + d * 0.25);
    // Two gentle filters in a row, twice: what the low side leaves is the high side.
    const C: f32 = 0.0995; s.z[0] += (m - s.z[0]) * C + TINY; s.z[1] += (s.z[0] - s.z[1]) * C + TINY; let low = s.z[1]; let high = m - low; for (l, x) in s.l.iter_mut().zip([high, low]) { l.fit(512); l.write(x); }
    let depth = p[4].clamp(0.0, 1.0); let wide = p[6].clamp(0.0, 1.0) * 0.25; let mut y = [0.0; 2];
    for c in 0..2 { let q = if c == 0 { -wide } else { wide }; let (h, b) = (((s.turn[0] + q) * TAU).cos(), ((s.turn[1] + q) * TAU).cos());
        // Towards you it is louder, brighter and nearer.
        let v = s.l[0].read(40.0 - 26.0 * h * depth) * (1.0 + 0.5 * h * depth); s.air[c] += (v - s.air[c]) * (1.0 - depth * 0.6 * (0.5 - 0.5 * h)) + TINY; y[c] = s.air[c] * 1.1 + s.l[1].read(40.0 - 12.0 * b * depth) * (1.0 + 0.3 * b * depth); }
    o[0] = mix(x, y, p[7].clamp(0.0, 1.0));
});
const STEPS: [&[i32]; 9] = [&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &[0, 2, 4, 5, 7, 9, 11], &[0, 2, 3, 5, 7, 8, 10], &[0, 2, 3, 5, 7, 9, 10], &[0, 2, 4, 7, 9], &[0, 3, 5, 7, 10], &[0, 3, 5, 6, 7, 10], &[0, 2, 4, 6, 8, 10], &[0]];
/// How many semitones lie between a note and the one `steps` further in its scale. The menu starts with major.
pub(super) fn apart(note: f32, scale: usize, root: f32, steps: i32) -> f32 {
    let set = STEPS[[1, 2, 3, 4, 5, 6, 7, 0][scale.min(7)]]; let v = note - root; let oct = (v / 12.0).floor(); let v = v - oct * 12.0; let n = set.len() as i32; let mut best = (f32::MAX, 0); for k in 0..=n { let q = set[(k % n) as usize] + 12 * (k / n); let d = (q as f32 - v).abs(); if d < best.0 { best = (d, k); } }
    let at = |k: i32| set[k.rem_euclid(n) as usize] + 12 * k.div_euclid(n); (at(best.1 + steps) - at(best.1)) as f32
}
#[derive(Default)] pub struct Harmonizer { l: Past, t: [f64; 3], r: [f32; 3], len: f32, ready: bool }
dsp!(Harmonizer, |s, n, p, i, o| {
    // scale, root, three voices in steps, three levels, width, original
    s.l.fit(8192); let x = heard(&i[0]); s.l.write([x[0] + TINY, x[1] + TINY]); let note = i[1].mono(n.note.pitch).clamp(-5.0, 5.0);
    // Two readers travel through the past, half a grain apart. That half is a whole number of waves of the note, so where one takes over from the other, the waves match.
    let wave = RATE / hz(note); let len = 2.0 * wave * (1300.0 / wave).round().max(1.0); let len = if len > 7600.0 { 7600.0 } else { len }; let e = ease(0.02); if !s.ready { s.len = len; } s.len += (len - s.len) * e;
    let mut y = [0.0; 2]; for v in 0..3 {
        let to = apart(note * 12.0, p[0] as usize, p[1], p[2 + v] as i32) / 12.0; if !s.ready { s.r[v] = to; s.t[v] = v as f64 / 3.0; } s.r[v] += (to - s.r[v]) * e; let g = p[5 + v].clamp(0.0, 2.0); let ratio = (s.r[v] + [0.0004, -0.0005, 0.0003][v]).clamp(-3.0, 3.0).exp2() as f64;
        s.t[v] = (s.t[v] + (1.0 - ratio) / s.len as f64).rem_euclid(1.0); if g <= 0.0 { continue; } let mut w = [0.0; 2];
        for q in [0.0, 0.5] { let t = (s.t[v] + q).fract(); let a = (t as f32 * PI).sin(); let r = s.l.read(2.0 + t * s.len as f64); for c in 0..2 { w[c] += r[c] * a * a; } }
        let side = [-1.0, 1.0, 0.0][v] * p[8].clamp(0.0, 1.0) * 0.8; y[0] += w[0] * g * (1.0 - side.max(0.0)); y[1] += w[1] * g * (1.0 + side.min(0.0)); }
    s.ready = true; o[0] = both(|k| x[k] * p[9] + y[k]);
});

pub fn defs() -> Vec<OpDef> { vec![
    space("vocoder_grid", "One sound speaks through another: the first gives the words or the rhythm, carrier gives the tone. Without a carrier it is a robot on the played note. Hears all voices together.", &["voice", "carrier"]).f("formant", "Mouth size (semitones)", 0.0, -24.0, 24.0).f("sharp", "Sharpness", 0.5, 0.0, 1.0).f("rise", "Rise (ms)", 3.0, 0.1, 500.0).f("fall", "Fall (ms)", 40.0, 1.0, 3000.0).f("breath", "Breath", 0.1, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 4.0).f("mix", "Mix", 1.0, 0.0, 1.0),
    space("rotary_speaker_grid", "A spinning speaker, as in old organs: a horn and a drum whirl the sound around you. Switch fast, or wire a gate into it, and they slowly gather speed. Hears all voices together.", &["in", "fast"]).tog("fast", "Fast", false).f("slow_hz", "Slow speed (Hz)", 0.8, 0.0, 15.0).f("fast_hz", "Fast speed (Hz)", 6.6, 0.0, 15.0).f("inertia", "Takes to change (s)", 1.5, 0.0, 10.0).f("depth", "Depth", 0.8, 0.0, 1.0).f("drive", "Drive", 0.2, 0.0, 1.0).f("width", "Width", 0.8, 0.0, 1.0).f("mix", "Mix", 1.0, 0.0, 1.0),
    (0..3).fold((0..3).fold(space("harmonizer_grid", "Adds up to three voices that sing along in a scale. Wire in the pitch of the melody if it is not the played note. Give it one note at a time; each voice of a chord gets its own.", &["in", "pitch"]).menu("scale", "Scale", "major minor dorian pentatonic minor-pentatonic blues whole-tone chromatic").int("root", "Root (0 = C)", 0, 0, 11), |d, k| d.int(&format!("v{}", k + 1), &format!("Voice {} (steps up the scale)", k + 1), [2, 4, -7][k], -21, 21)), |d, k| d.f(&format!("l{}", k + 1), &format!("Level {}", k + 1), [0.5, 0.4, 0.0][k], 0.0, 2.0)).f("width", "Width", 0.6, 0.0, 1.0).f("dry", "Original", 0.6, 0.0, 2.0),
] }
