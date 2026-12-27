//! Steady tones: synced, summed from sines, sung, and organ pipes.
use super::*;

/// The sound comes out one sample late, so that a jump can be rounded off on both sides of it.
#[derive(Default)] pub struct SyncOsc { m: f32, t: f32, late: f32, dc: Dc }
dsp!(SyncOsc, |s, n, p, i, o| {
    // wave, sync, depth, width, semitones
    let base = i[0].mono(n.note.pitch) + p[4] / 12.0; let dm = (hz(base) * DT).min(0.45); let d = (hz(base + (p[1] / 12.0 + i[1].mono(0.0) * p[2]).max(0.0)) * DT).clamp(dm, 0.45); let (kind, w) = (p[0] as i32, p[3].clamp(0.02, 0.98));
    let wave = |t: f32| match kind { 0 => 2.0 * t - 1.0, 1 => if t < w { 1.0 } else { -1.0 }, _ => sine(t) };
    // A jump of height h that happened `ago` samples back, spread over the samples around it.
    let (mut before, mut after) = (0.0f32, 0.0f32); let mut jump = |h: f32, ago: f32| { let a = ago.clamp(0.0, 1.0); before += h * 0.5 * a * a; after -= h * 0.5 * (1.0 - a) * (1.0 - a); };
    let mut go = |t: &mut f32, span: f32, end: f32| { let to = *t + d * span; if kind == 1 { for e in [w, 1.0 + w] { if *t < e && to >= e { jump(-2.0, end + (to - e) / d); } } } if to >= 1.0 { if kind < 2 { jump(if kind == 0 { -2.0 } else { 2.0 }, end + (to - 1.0) / d); } *t = to - 1.0; } else { *t = to; } };
    s.m += dm;
    if s.m >= 1.0 { s.m -= 1.0; let ago = (s.m / dm).min(1.0); go(&mut s.t, 1.0 - ago, ago); let h = wave(0.0) - wave(s.t); s.t = 0.0; go(&mut s.t, ago, 0.0); jump(h, ago); } else { go(&mut s.t, 1.0, 0.0); }
    let y = s.late + before; s.late = wave(s.t) + after; o[0] = [s.dc.go(y); 2];
});

const N: usize = 32;
/// Each sine is a point turning on a circle. Speeds and levels are worked out every 16 samples, and levels slide in between.
pub struct Additive { x: [f32; N], y: [f32; N], c: [f32; N], s: [f32; N], a: [f32; N], da: [f32; N], k: u32 }
impl Default for Additive { fn default() -> Self { Additive { x: [1.0; N], y: [0.0; N], c: [1.0; N], s: [0.0; N], a: [0.0; N], da: [0.0; N], k: 0 } } }
dsp!(Additive, |s, n, p, i, o| {
    // semitones, partials, tilt, balance, stretch
    if s.k % 16 == 0 {
        let d = hz(i[0].mono(n.note.pitch) + p[0] / 12.0) * DT; let tilt = (p[2] + i[1].mono(0.0) * 12.0).clamp(-36.0, 12.0) / 6.0206; let bal = (p[3] + i[2].mono(0.0)).clamp(-1.0, 1.0); let (mut to, mut sum, mut pow) = ([0.0f32; N], 0.0, 0.0);
        for k in 0..N {
            let q = (k + 1) as f32; let f = d * q.powf(1.0 + p[4]); let a = q.powf(tilt) * (p[1] - k as f32).clamp(0.0, 1.0) * ((0.47 - f) * 30.0).clamp(0.0, 1.0) * if k == 0 { 1.0 } else if k % 2 == 0 { 1.0 - bal.max(0.0) } else { 1.0 + bal.min(0.0) };
            to[k] = a; sum += a; pow += a * a; let w = f.min(0.49) * TAU; (s.s[k], s.c[k]) = w.sin_cos();
            let fix = 1.5 - 0.5 * (s.x[k] * s.x[k] + s.y[k] * s.y[k]); s.x[k] *= fix; s.y[k] *= fix;
        }
        let g = 2.0 / (sum + pow.sqrt()).max(0.1); for k in 0..N { s.da[k] = (to[k] * g - s.a[k]) / 16.0; }
    }
    s.k = s.k.wrapping_add(1); let mut v = 0.0; for k in 0..N { let x = s.x[k] * s.c[k] - s.y[k] * s.s[k]; s.y[k] = s.x[k] * s.s[k] + s.y[k] * s.c[k]; s.x[k] = x; s.a[k] += s.da[k]; v += s.y[k] * s.a[k]; } o[0] = [v; 2];
});

/// Each formant is a bump in time, repeated at the pitch, times a cosine on the overtones next to the formant.
#[derive(Default)] pub struct Formant { t: f32, dc: Dc }
dsp!(Formant, |s, n, p, i, o| {
    // vowel, depth, size, focus, semitones
    let f = hz(i[0].mono(n.note.pitch) + p[4] / 12.0).min(15000.0); let v = p[0] + i[1].mono(0.0) * p[1]; let t = s.t; s.t = (t + f * DT).fract(); let r = (t * PI).sin(); let r = r * r; let wide = 4f32.powf(1.0 - 2.0 * p[3].clamp(0.0, 1.0)); let mut y = 0.0;
    for k in 0..3 { let [at, a, w] = vowel(v, k); let h = (at * p[2].clamp(0.25, 4.0) / f).max(1.0); let low = h.floor(); let q = h - low; let b = w * wide / (1.66 * f); let c = |m: f32| ((m * t).fract() * TAU).cos(); y += a * (c(low) * (1.0 - q) + if q > 0.0 { c(low + 1.0) * q } else { 0.0 }) * (-b * b * r).exp(); }
    o[0] = [s.dc.go(y * 0.7); 2];
});

/// Drawbars get 3 dB louder with each step.
#[derive(Default)] pub struct Organ { t: f32, set: [f32; 9], a: [f32; 9], e: Edge, click: f32, r: Rand, z: f32 }
dsp!(Organ, |s, n, p, i, o| {
    // nine drawbars, click, semitones
    for k in 0..9 { if p[k] != s.set[k] { s.set[k] = p[k]; let v = p[k].clamp(0.0, 8.0); s.a[k] = 10f32.powf((v.max(1.0) - 8.0) * 0.15) * v.min(1.0) * 0.25; } }
    // Everything is a multiple of half the pitch, so all nine come from one turning point.
    let d = (hz(i[0].mono(n.note.pitch) + p[10] / 12.0) * DT * 0.5).min(0.45); s.t = (s.t + d).fract(); let mul = |a: St, b: St| [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]; let (y, x) = (s.t * TAU).sin_cos();
    let z1 = [x, y]; let z2 = mul(z1, z1); let z3 = mul(z2, z1); let z4 = mul(z2, z2); let z6 = mul(z3, z3); let z8 = mul(z4, z4); let all = [(z1, 1.0), (z3, 3.0), (z2, 2.0), (z4, 4.0), (z6, 6.0), (z8, 8.0), (mul(z8, z2), 10.0), (mul(z6, z6), 12.0), (mul(z8, z8), 16.0f32)];
    let mut v = 0.0; for (k, (z, m)) in all.iter().enumerate() { v += z[1] * s.a[k] * ((0.47 - d * m) * 30.0).clamp(0.0, 1.0); }
    if s.e.up(i[1].mono(n.note.gate)) { s.click = 1.0; } let c = if s.click > 1e-4 { s.click *= 0.985; (s.r.next(n.seed) * 2.0 - 1.0) * s.click * p[9] } else { 0.0 }; let hiss = c - s.z; s.z = c; o[0] = [v + hiss * 0.5; 2];
});

#[derive(Default)] pub struct SubOsc { t: f32 }
dsp!(SubOsc, |s, n, p, i, o| { let d = (hz(i[0].mono(n.note.pitch) - p[1].clamp(1.0, 2.0).round()) * DT).min(0.45); let t = s.t; s.t = (t + d).fract(); let y = match p[0] as i32 { 0 => sine(t), 1 => 1.0 - 4.0 * ((t + 0.25).fract() - 0.5).abs(), _ => saw((t + 0.5).fract(), d) - saw(t, d) }; o[0] = [y * p[2]; 2]; });
