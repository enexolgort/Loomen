//! Sines that bend each other. Bending is held back where its overtones would pass the highest frequency and fold down.
use super::*;

#[derive(Default)] pub struct TwoOp { c: f32, m: f32, y: St, dc: Dc }
dsp!(TwoOp, |s, n, p, i, o| {
    // semitones, ratio, index, feedback, index depth
    let d = (hz(i[0].mono(n.note.pitch) + p[0] / 12.0) * DT).min(0.45); let dm = d * p[1].max(0.01); let most = ((0.47 - d) / dm - 1.0).max(0.0); let index = (p[2] + i[1].mono(0.0) * p[4]).clamp(-most.min(24.0), most.min(24.0));
    let own = p[3].clamp(0.0, 1.0) * 0.2 * (1.0 - dm * 5.0).max(0.0); let m = sine(s.m + own * (s.y[0] + s.y[1]) * 0.5); s.y = [m, s.y[0]]; o[0] = [s.dc.go((s.c * TAU + index * m).sin()); 2];
    s.c = (s.c + d).fract(); s.m = (s.m + dm).fract();
});

/// For each arrangement: which operators bend operators 1 to 4, as bits, and which ones are heard.
const PATHS: [([u8; 4], u8); 7] = [([2, 4, 8, 0], 1), ([2, 0, 8, 0], 5), ([6, 0, 8, 0], 1), ([14, 0, 0, 0], 1), ([8, 8, 8, 0], 7), ([0, 0, 8, 0], 7), ([0; 4], 15)];
#[derive(Default)] pub struct FourOp { t: [f32; 4], y: St, dc: Dc }
dsp!(FourOp, |s, n, p, i, o| {
    // arrangement, four ratios, four levels, feedback, brightness, semitones
    let (from, heard) = PATHS[(p[0] as usize).min(6)]; let d = hz(i[0].mono(n.note.pitch) + p[11] / 12.0) * DT; let bright = (p[10] * i[1].mono(1.0)).clamp(-4.0, 4.0) * 6.0;
    let (mut y, mut wide, mut lv) = ([0.0f32; 4], [0.0f32; 4], [0.0f32; 4]); let mut sum = 0.0;
    for k in (0..4).rev() {
        let f = d * p[1 + k].max(0.01); lv[k] = p[5 + k] * if k > 0 { i[k + 1].mono(1.0).clamp(-2.0, 2.0) } else { 1.0 };
        let (mut bend, mut reach) = (0.0, 0.0); for m in k + 1..4 { if from[k] >> m & 1 == 1 { bend += y[m] * lv[m] * bright; reach += (lv[m] * bright).abs() * wide[m]; } }
        if k == 3 { bend = p[9].clamp(0.0, 1.0) * 1.2 * (1.0 - f * 5.0).max(0.0) * (s.y[0] + s.y[1]) * 0.5; }
        let room = (0.45 - f).max(0.0); if reach > room { bend *= room / reach; } wide[k] = f + reach.min(room);
        // An operator above the highest frequency falls silent.
        y[k] = (s.t[k] * TAU + bend).sin() * ((0.49 - f) * 20.0).clamp(0.0, 1.0); s.t[k] = (s.t[k] + f).fract(); if heard >> k & 1 == 1 { sum += y[k] * lv[k]; }
    }
    s.y = [y[3], s.y[0]]; o[0] = [s.dc.go(sum / (heard.count_ones() as f32).sqrt()); 2];
});
