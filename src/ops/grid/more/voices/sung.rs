//! Many voices at once: a choir and a soft pad.
use super::*;

/// Four formants of a, e, i, o and u, sung rather than spoken: frequency and loudness.
const SUNG: [[St; 4]; 5] = [[[700.0, 1.0], [1100.0, 0.6], [2600.0, 0.3], [3200.0, 0.2]], [[450.0, 1.0], [1750.0, 0.4], [2550.0, 0.3], [3300.0, 0.2]], [[310.0, 1.0], [2100.0, 0.3], [2800.0, 0.3], [3400.0, 0.2]], [[450.0, 1.0], [800.0, 0.5], [2550.0, 0.16], [3000.0, 0.12]], [[340.0, 1.0], [640.0, 0.3], [2400.0, 0.08], [2950.0, 0.06]]];
#[derive(Default)] pub struct Choir { t: [f32; 8], d: [f32; 8], w: [Slow; 8], far: [Slow; 8], pan: [St; 8], ready: bool, k: u32, e: Edge, env: Swell, vib: f32, form: [[Two; 4]; 2], amp: [f32; 4], damp: [f32; 4], lp: [Two; 2], low: [Two; 2], r: Rand, g: f32, dg: f32 }
dsp!(Choir, |s, n, p, i, o| {
    // singers, semitones, vowel, depth, size, looseness, breath, brightness, width, attack, release
    let gate = i[1].mono(n.note.gate) > 0.5; let hit = s.e.up(gate as u8 as f32); let many = p[0].clamp(1.0, 8.0).round() as usize; let first = !s.ready;
    if first { s.ready = true; for k in 0..8 { let r = |q: u32| hash(n.seed.wrapping_add(k as u32 * 5 + q)); s.t[k] = r(0); s.w[k].0 = r(1); s.far[k].0 = r(2); } }
    if s.k % EVERY == 0 || hit {
        s.env.set(p[9], p[10]); if hit && s.env.v < 0.05 { s.vib = 0.0; } s.vib = (s.vib + STEP * 1.2).min(1.0); let loose = unit(p[5]); let base = i[0].mono(n.note.pitch) + p[1] / 12.0; let f = hz(base).min(9000.0); let size = p[4].clamp(0.25, 4.0);
        for k in 0..8 { let u = (k as f32 * 0.618 + 0.31).fract() * 2.0 - 1.0; let own = if many == 1 { 0.0 } else { u * 0.16 }; let shake = s.w[k].go(4.7 + 0.35 * (k % 4) as f32) * (0.12 + 0.13 * loose) * s.vib; let drift = s.far[k].go(0.13 + 0.05 * k as f32) * 0.14; s.d[k] = (hz(base + ((own + drift) * loose + shake) / 12.0).min(9000.0) * DT).min(0.24);
            let side = if many == 1 { 0.0 } else { (k as f32 / (many - 1) as f32 * 2.0 - 1.0) * unit(p[8]) }; let a = (side.clamp(-1.0, 1.0) + 1.0) * PI / 4.0; s.pan[k] = [a.cos() * 1.414, a.sin() * 1.414]; }
        let v = (p[2] + i[2].mono(0.0) * p[3]).clamp(0.0, 4.0); let a = (v as usize).min(3); let part = v - a as f32; let bright = unit(p[7]);
        for k in 0..4 { let (x, y) = (SUNG[a][k], SUNG[a + 1][k]); let mut at = x[0] * (y[0] / x[0]).powf(part) * size; let g = x[1] + (y[1] - x[1]) * part;
            // High notes would pass over the lowest formant. Singers open their mouths and take it along, and so do these.
            if k == 0 { at = at.max(f * 1.05); } let wide = (80.0 + at * 0.055 + f * 0.12) / at; for c in 0..2 { s.form[c][k].set(at, wide); } let to = g * if k == 0 { 1.0 } else { 0.5 + 1.4 * bright } * if k % 2 == 0 { 1.0 } else { -1.0 }; s.damp[k] = (to - s.amp[k]) / EVERY as f32; }
        for c in 0..2 { s.lp[c].set(1400.0 + 5000.0 * bright + f, 1.4); s.low[c].set(f * 1.3, 1.2); } let g = 1.9 / (many as f32).sqrt(); if first { s.g = g; } s.dg = (g - s.g) / EVERY as f32; if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); s.g += s.dg; for k in 0..4 { s.amp[k] += s.damp[k]; } let v = s.env.go(gate); if v == 0.0 { return; }
    let mut x = [0.0; 2]; for k in 0..many { s.t[k] = (s.t[k] + s.d[k]).fract(); let y = soft_saw(s.t[k], s.d[k]); x[0] += y * s.pan[k][0]; x[1] += y * s.pan[k][1]; }
    for c in 0..2 { let air = (s.r.next(n.seed) * 2.0 - 1.0) * unit(p[6]) * 0.5; let x = s.lp[c].go(x[c] * s.g * 0.5)[0]; let mut y = s.low[c].go(x)[0] * 0.3; for k in 0..4 { y += s.form[c][k].go(x + air)[1] * s.amp[k]; } o[0][c] = y * v * 0.8; }
});

#[derive(Default)] pub struct Pad { t: [f32; 6], d: [f32; 6], far: [Slow; 6], low: f32, dlow: f32, ready: bool, k: u32, e: Edge, env: Swell, w: [Slow; 2], lp: [[Two; 2]; 2] }
dsp!(Pad, |s, n, p, i, o| {
    // semitones, brightness, movement, speed, detune, sub, width, attack, release
    let gate = i[1].mono(n.note.gate) > 0.5; let hit = s.e.up(gate as u8 as f32); if !s.ready { s.ready = true; for k in 0..6 { s.t[k] = hash(n.seed.wrapping_add(k as u32 * 3)); s.far[k].0 = hash(n.seed.wrapping_add(k as u32 * 3 + 1)); } s.w[0].0 = hash(n.seed.wrapping_add(40)); s.w[1].0 = (s.w[0].0 + 0.3).fract(); }
    if s.k % EVERY == 0 || hit {
        s.env.set(p[7], p[8]); let base = i[0].mono(n.note.pitch) + p[0] / 12.0; let f = hz(base).min(11000.0); let (mv, sp) = (unit(p[2]), p[3].clamp(0.0, 10.0));
        for k in 0..6 { let u = [-1.0, 0.6, -0.2, 0.2, -0.6, 1.0][k]; let far = s.far[k].go(sp * (0.7 + 0.13 * k as f32)); s.d[k] = (hz(base + u * (1.0 + 0.5 * mv * far) * p[4].clamp(0.0, 2.0) / 12.0) * DT).min(0.24); } s.dlow = (hz(base - 1.0) * DT).min(0.24);
        // Each side opens and closes at its own time. The filter keeps some distance from the note, so that high notes stay soft but do not vanish.
        for c in 0..2 { let m = s.w[c].go(sp * [1.0, 0.83][c]); let at = f * 0.9 + 260.0 * (unit(p[1] + i[2].mono(0.0)) * 4.3 + m * mv * 0.9).exp2() * (0.6 + 0.4 * s.env.v); s.lp[c][0].set(at, 1.1); s.lp[c][1].set(at * 1.7, 1.6); } if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); let v = s.env.go(gate); if v == 0.0 { return; } let wide = unit(p[6]) * 0.85; s.low = (s.low + s.dlow).fract(); let sub = (s.low * TAU).sin() * unit(p[5]) * 0.4;
    let mut x = [0.0; 2]; for k in 0..6 { s.t[k] = (s.t[k] + s.d[k]).fract(); let y = soft_saw(s.t[k], s.d[k]) * 0.27; x[k % 2] += y; x[1 - k % 2] += y * (1.0 - wide); }
    for c in 0..2 { let y = s.lp[c][0].go(x[c])[0]; o[0][c] = (s.lp[c][1].go(y)[0] + sub) * v; }
});
