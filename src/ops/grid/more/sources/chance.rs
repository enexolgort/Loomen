//! Dust, drifting values and gates nobody planned.
use super::*;

#[derive(Default)] pub struct Crackle { r: Rand, pop: St, z: St }
dsp!(Crackle, |s, n, p, i, o| {
    // density, size, tone, hiss, level
    let often = p[0].max(0.0) * i[0].mono(0.0).clamp(-8.0, 8.0).exp2() * DT; let fall = 1.0 - (DT * 1000.0 / p[1].max(0.02)).min(1.0); let c = 1.0 - (-TAU * 300.0 * 60f32.powf(p[2].clamp(0.0, 1.0)) * DT).exp();
    // A pop is a very short burst of noise, louder on one side.
    if s.r.next(n.seed) < often { let a = s.r.next(n.seed); let a = 0.25 + 0.75 * a * a; let side = s.r.next(n.seed); s.pop[0] = s.pop[0].max(a * (1.0 - side * side * 0.8)); s.pop[1] = s.pop[1].max(a * (1.0 - (1.0 - side) * (1.0 - side) * 0.8)); }
    for k in 0..2 { let x = (s.r.next(n.seed) * 2.0 - 1.0) * (s.pop[k] + p[3] * 0.1); s.pop[k] *= fall; s.z[k] += (x - s.z[k]) * c; } o[0] = both(|k| s.z[k] * p[4]);
});

#[derive(Default)] pub struct RandomWalk { v: f32, z: f32, e: Edge, r: Rand }
dsp!(RandomWalk, |s, n, p, i, o| {
    // speed, range, step, two-sided
    let speed = p[0].max(0.0) * i[1].mono(0.0).clamp(-8.0, 8.0).exp2();
    if !i[0].on { s.v += (s.r.next(n.seed) * 2.0 - 1.0) * (3.0 * speed * DT).sqrt().min(1.0); } else if s.e.up(i[0].v[0]) { s.v += (s.r.next(n.seed) * 2.0 - 1.0) * p[2] * 2.0; }
    // It turns around at the edges.
    if s.v > 1.0 { s.v = 2.0 - s.v; } if s.v < -1.0 { s.v = -2.0 - s.v; } s.v = s.v.clamp(-1.0, 1.0);
    s.z += (s.v - s.z) * if i[0].on { ease(0.003) } else { (speed * 20.0 * DT).min(1.0) }; o[0] = [(if p[3] > 0.5 { s.z } else { s.z * 0.5 + 0.5 }) * p[1]; 2];
});

/// `left` counts gates rather than seconds, so that a new rate is heard at once.
#[derive(Default)] pub struct RandomGates { left: f32, open: f32, r: Rand }
dsp!(RandomGates, |s, n, p, i, o| {
    // rate, length, evenness
    let step = (p[0].max(0.0) * i[0].mono(0.0).clamp(-8.0, 8.0).exp2() * DT).min(0.25); s.left -= step; if s.open > 0.0 { s.open -= 1.0; }
    if s.left <= 0.0 { let wait = -(1.0 - s.r.next(n.seed)).max(1e-6).ln(); s.left = (s.left + wait + (1.0 - wait) * p[2].clamp(0.0, 1.0)).max(step * 2.0); s.open = (p[1] * RATE).min(s.left / step.max(1e-9) * 0.9).max(1.0); }
    // The gate closes before the next one, so that each can be heard.
    let room = s.left > step; o[0] = [(s.open > 0.0 && room) as u8 as f32; 2];
});

#[derive(Default)] pub struct SmoothNoise { t: f64 }
dsp!(SmoothNoise, |s, n, p, i, o| {
    // speed, character, depth, two-sided, wide
    s.t += (p[0].max(0.0) * i[0].mono(0.0).clamp(-8.0, 8.0).exp2() * DT) as f64; let rough = p[1].clamp(0.0, 1.0) * 0.9;
    let one = |side: u32| { let (mut y, mut a, mut sum) = (0.0, 1.0, 0.0); for l in 0..4u32 { let t = s.t * (1u32 << l) as f64 + l as f64 * 0.37; let k = t.floor(); let f = (t - k) as f32; let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0); let r = |k: i64| hash((k as u32) ^ n.seed.wrapping_mul(131) ^ (l + side * 4 + 1).wrapping_mul(0x01F3_5A7B)) * 2.0 - 1.0; let (x, z) = (r(k as i64), r(k as i64 + 1)); y += a * (x + (z - x) * u); sum += a; a *= rough; if a < 1e-3 { break; } } let y = y / sum.sqrt(); (if p[3] > 0.5 { y.clamp(-1.0, 1.0) } else { y.clamp(-1.0, 1.0) * 0.5 + 0.5 }) * p[2] };
    let l = one(0); o[0] = [l, if p[4] > 0.5 { one(1) } else { l }];
});
