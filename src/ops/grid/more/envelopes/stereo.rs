//! Mixing, choosing and the two sides of a sound.
use super::*;
use std::f32::consts::PI;

/// Moves towards a target at a steady speed, for switches that must not click.
fn toward(v: &mut f32, to: f32, sec: f32) { let d = DT / sec.max(DT); *v += (to - *v).clamp(-d, d); }
fn balance(b: f32) -> St { [(1.0 - b).clamp(0.0, 1.0), (1.0 + b).clamp(0.0, 1.0)] }

#[derive(Default)] pub struct Crossfade; dsp!(Crossfade, |s, n, p, i, o| { let (sin, cos) = ((p[0] + i[2].mono(0.0)).clamp(0.0, 1.0) * PI * 0.5).sin_cos(); let (a, b) = (i[0].or(0.0), i[1].or(0.0)); o[0] = both(|k| a[k] * cos + b[k] * sin); });
#[derive(Default)] pub struct Select { w: Option<[f32; INS]> }
dsp!(Select, |s, n, p, i, o| {
    // number, input 6 chooses, fade
    let k = if p[1] > 0.5 { (i[5].mono(0.0).clamp(0.0, 1.0) * 5.0).min(4.0) as usize } else { (p[0].clamp(1.0, 6.0) as usize) - 1 };
    let w = s.w.get_or_insert_with(|| std::array::from_fn(|c| (c == k) as u8 as f32)); let mut y = [0.0; 2];
    for c in 0..INS { toward(&mut w[c], (c == k) as u8 as f32, p[2].max(0.001)); if w[c] > 0.0 { for d in 0..2 { y[d] += i[c].v[d] * w[c]; } } } o[0] = y;
});
#[derive(Default)] pub struct Split; dsp!(Split, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = [x[0]; 2]; o[1] = [x[1]; 2]; });
#[derive(Default)] pub struct Join; dsp!(Join, |s, n, p, i, o| { o[0] = [i[0].mono(0.0), i[1].mono(0.0)]; });
#[derive(Default)] pub struct MidSide;
dsp!(MidSide, |s, n, p, i, o| { if p[0] < 0.5 { let x = i[0].or(0.0); o[0] = [(x[0] + x[1]) * 0.5; 2]; o[1] = [(x[0] - x[1]) * 0.5; 2]; } else { let (m, d) = (i[0].mono(0.0), i[1].mono(0.0)); o[0] = [m + d, m - d]; } });
#[derive(Default)] pub struct Width; dsp!(Width, |s, n, p, i, o| { let w = (p[0] + i[1].mono(0.0)).clamp(0.0, 2.0); let x = i[0].or(0.0); let (m, d) = ((x[0] + x[1]) * 0.5, (x[0] - x[1]) * 0.5 * w); o[0] = [m + d, m - d]; });
#[derive(Default)] pub struct Balance; dsp!(Balance, |s, n, p, i, o| { let g = balance((p[0] + i[1].mono(0.0)).clamp(-1.0, 1.0)); let x = i[0].or(0.0); o[0] = both(|k| x[k] * g[k]); });
/// The pan gains are kept, because working them out costs more than the mixing itself.
#[derive(Default)] pub struct StereoMixer { on: Option<[f32; 4]>, pan: [f32; 4], g: [St; 4] }
dsp!(StereoMixer, |s, n, p, i, o| {
    // level, pan and mute for each input
    let first = s.on.is_none(); let on = s.on.get_or_insert_with(|| std::array::from_fn(|c| 1.0 - p[c * 3 + 2])); let mut y = [0.0; 2];
    for c in 0..4 { let q = &p[c * 3..c * 3 + 3]; toward(&mut on[c], 1.0 - q[2], 0.005); if first || s.pan[c] != q[1] { s.pan[c] = q[1]; let (r, l) = ((q[1].clamp(-1.0, 1.0) + 1.0) * PI / 4.0).sin_cos(); s.g[c] = [l * std::f32::consts::SQRT_2, r * std::f32::consts::SQRT_2]; } for k in 0..2 { y[k] += i[c].v[k] * q[0] * on[c] * s.g[c][k]; } } o[0] = y;
});
#[derive(Default)] pub struct Send3; dsp!(Send3, |s, n, p, i, o| { let x = i[0].or(0.0); for c in 0..OUTS { o[c] = both(|k| x[k] * p[c]); } });
#[derive(Default)] pub struct Sidechain { heard: f32, env: f32 }
dsp!(Sidechain, |s, n, p, i, o| {
    // threshold, amount, attack, release
    let loud = if i[1].on { let a = i[1].v[0].abs().max(i[1].v[1].abs()); if a > s.heard { s.heard = a; } else { s.heard += (a - s.heard) * ease(0.06); } s.heard > p[0] } else { n.beat.rem_euclid(1.0) < 0.1 };
    s.env += (loud as u8 as f32 - s.env) * ease(if loud { p[2] } else { p[3] }.max(0.001)); let g = 1.0 - p[1].clamp(0.0, 1.0) * s.env; let x = i[0].or(0.0); o[0] = both(|k| x[k] * g); o[1] = [s.env; 2];
});
