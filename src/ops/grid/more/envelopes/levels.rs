//! Loudness, ranges and curves.
use super::*;

#[derive(Default)] pub struct Amp;
dsp!(Amp, |s, n, p, i, o| {
    // The last few decibels before -60 fade to real silence.
    let db = (p[0] + i[1].mono(0.0) * p[1]).clamp(-60.0, 36.0); let g = (db * 0.166_096_4).exp2() * ((db + 60.0) / 6.0).min(1.0); let x = i[0].or(0.0); o[0] = both(|k| x[k] * g);
});
#[derive(Default)] pub struct Bias; dsp!(Bias, |s, n, p, i, o| { let (x, m) = (i[0].or(0.0), i[1].or(0.0)); o[0] = both(|k| x[k] + p[0] + m[k] * p[1]); });
#[derive(Default)] pub struct ClipLevel;
dsp!(ClipLevel, |s, n, p, i, o| {
    // lowest, highest, softness: below the knee nothing changes, above it the rest is squeezed into the space left
    let (c, h) = ((p[0] + p[1]) * 0.5, ((p[1] - p[0]) * 0.5).abs().max(1e-6)); let soft = p[2].clamp(0.0, 1.0); let x = i[0].or(0.0);
    o[0] = both(|k| { let u = (x[k] - c) / h; let a = u.abs(); let knee = 1.0 - soft; let y = if a <= knee { a } else if soft < 1e-3 { 1.0 } else { knee + soft * ((a - knee) / soft).tanh() }; c + h * y * u.signum() });
});
#[derive(Default)] pub struct MapRange;
dsp!(MapRange, |s, n, p, i, o| {
    // from low, from high, to low, to high, curve, stay inside
    let d = p[1] - p[0]; let d = if d.abs() < 1e-6 { 1e-6 } else { d }; let x = i[0].or(0.0);
    o[0] = both(|k| { let u = (x[k] - p[0]) / d; let u = if p[5] > 0.5 { u.clamp(0.0, 1.0) } else { u }; p[2] + (p[3] - p[2]) * if (0.0..=1.0).contains(&u) { bend(u, p[4]) } else { u } });
});
#[derive(Default)] pub struct Sides; dsp!(Sides, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| if p[0] < 0.5 { x[k] * 2.0 - 1.0 } else { x[k] * 0.5 + 0.5 }); });
#[derive(Default)] pub struct Curve;
dsp!(Curve, |s, n, p, i, o| {
    let c = (p[1] + i[1].mono(0.0)).clamp(-1.0, 1.0); let x = i[0].or(0.0); let e = (-3.0 * c).exp2();
    o[0] = both(|k| { let a = x[k].abs().min(1.0); let y = if p[0] < 0.5 { a.powf(e) } else if a < 0.5 { 0.5 * bend(2.0 * a, -c) } else { 1.0 - 0.5 * bend(2.0 - 2.0 * a, -c) }; y * x[k].signum() });
});
#[derive(Default)] pub struct Lag { v: Option<St>, to: St, left: St }
dsp!(Lag, |s, n, p, i, o| {
    let x = i[0].or(n.note.pitch); let v = s.v.get_or_insert(x);
    // Every new target gets the whole time. The step is worked out from what is left, so that it lands exactly.
    for k in 0..2 { if p[0] > 0.5 { v[k] += (x[k] - v[k]) * ease(p[1]); } else { if (x[k] - s.to[k]).abs() > 1e-6 { s.left[k] = p[1]; } s.left[k] = s.left[k].min(p[1]); v[k] += (x[k] - v[k]) * if s.left[k] > DT { DT / s.left[k] } else { 1.0 }; s.left[k] = (s.left[k] - DT).max(0.0); } s.to[k] = x[k]; } o[0] = *v;
});
/// Running totals in whole numbers, which wrap around instead of losing precision over hours.
#[derive(Default)] pub struct Average { b: Vec<[i64; 2]>, w: usize, seen: usize, sum: [i64; 2] }
dsp!(Average, |s, n, p, i, o| {
    const N: usize = 48004; const ONE: f64 = 16_777_216.0; if s.b.is_empty() { s.b = vec![[0; 2]; N]; }
    let x = i[0].or(0.0); s.b[s.w] = s.sum; for k in 0..2 { s.sum[k] = s.sum[k].wrapping_add((x[k].clamp(-1e5, 1e5) as f64 * ONE) as i64); } s.seen = (s.seen + 1).min(N - 2);
    // Entry `back` samples ago holds the total before that many samples were added.
    let len = (p[0] * RATE).clamp(1.0, s.seen as f32); let k0 = len as usize; let f = (len - k0 as f32) as f64; let at = |back: usize| s.b[(s.w + N + 1 - back) % N]; let (a, b) = (at(k0), at((k0 + 1).min(s.seen)));
    o[0] = both(|k| { let (d, e) = (s.sum[k].wrapping_sub(a[k]) as f64, s.sum[k].wrapping_sub(b[k]) as f64); ((d + (e - d) * f) / (ONE * len as f64)) as f32 }); s.w = (s.w + 1) % N;
});
#[derive(Default)] pub struct MeterDb { v: St }
dsp!(MeterDb, |s, n, p, i, o| {
    // quietest, loudest, fall
    let x = i[0].or(0.0); let d = (p[1] - p[0]).max(1.0); for k in 0..2 { let a = x[k].abs(); s.v[k] += (a - s.v[k]) * if a > s.v[k] { 1.0 } else { ease(p[2]) }; } o[0] = both(|k| ((20.0 * s.v[k].max(1e-9).log10() - p[0]) / d).clamp(0.0, 1.0));
});
