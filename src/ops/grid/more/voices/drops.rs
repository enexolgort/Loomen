//! Sounds made of many small events: pulsar trains and water drops.
use super::*;

/// One grain: a few waves under a soft hill. It starts between two samples, so that a train of them stays in tune.
#[derive(Default, Clone, Copy)] struct Grain { t: f32, dt: f32, turns: f32, a: St }
#[derive(Default)] pub struct Pulsar { t: f32, all: [Grain; 8], r: Rand, side: bool, on: bool }
dsp!(Pulsar, |s, n, p, i, o| {
    // semitones, octaves down, grain tone, depth, cycles, leave out, width
    let d = (hz(i[0].mono(n.note.pitch) + p[0] / 12.0 - (p[1] + i[2].mono(0.0) * 4.0).clamp(0.0, 12.0)) * DT).clamp(1e-7, 0.12); s.t += d;
    if s.t >= 1.0 || !s.on {
        let ago = if s.on { (s.t - 1.0) / d } else { 0.0 }; s.t = if s.on { s.t - 1.0 } else { 0.0 }; s.on = true; s.side = !s.side; let go = s.r.next(n.seed) >= p[5];
        // At most seven overlap. A grain needs a few samples, or it would be a click.
        let f = (p[2] * (i[1].mono(0.0) * p[3]).clamp(-8.0, 8.0).exp2()).clamp(20.0, 9000.0) * DT; let len = (p[4].clamp(1.0, 24.0) / f).min(7.0 / d).max(14.0); let over = len * d;
        if go && let Some(g) = s.all.iter_mut().find(|g| g.dt == 0.0) { let side = unit(p[6]) * if s.side { 1.0 } else { -1.0 }; let a = 0.95 / (over * 0.6).max(1.0); *g = Grain { t: ago / len, dt: 1.0 / len, turns: f * len, a: [a * (1.0 - side).min(1.0), a * (1.0 + side).min(1.0)] }; }
    }
    let mut y = [0.0; 2]; for g in s.all.iter_mut().filter(|g| g.dt > 0.0) { if g.t >= 1.0 { g.dt = 0.0; continue; } let w = (g.t * PI).sin(); let v = ((g.t - 0.5) * g.turns * TAU).sin() * w * w; y[0] += v * g.a[0]; y[1] += v * g.a[1]; g.t += g.dt; } o[0] = y;
});

/// The bubble that a drop pulls under water rings, and its pitch climbs as it nears the surface.
#[derive(Default, Clone, Copy)] struct Drop_ { t: f32, d: f32, up: f32, e: f32, a: f32, fall: f32, pan: St }
#[derive(Default)] pub struct Drops { all: [Drop_; 12], r: Rand, e: Edge }
dsp!(Drops, |s, n, p, i, o| {
    // rate, in tune, semitones, spread, rise, ring, width, level
    let hit = s.e.up(i[1].mono(0.0)); let often = p[0].clamp(0.0, 200.0) * i[2].mono(0.0).clamp(-8.0, 8.0).exp2() * DT;
    if s.r.next(n.seed) < often || hit {
        // The more drops ring at once, the softer each one is.
        let crowd = 1.0 / (1.0 + (often * RATE * p[5].clamp(0.02, 5.0)).min(12.0) / 4.0).sqrt(); let mut r = || s.r.next(n.seed); let spread = p[3].clamp(0.0, 6.0) * 12.0; let mut up = r() * spread; let (size, side) = (r(), r() * 2.0 - 1.0);
        if p[1] > 0.5 { const FIVE: [f32; 5] = [0.0, 2.0, 4.0, 7.0, 9.0]; let oct = (up / 12.0).floor(); let k = FIVE.iter().rev().find(|k| **k <= up - oct * 12.0).unwrap_or(&0.0); up = oct * 12.0 + k; }
        let d = (hz(i[0].mono(n.note.pitch) + (p[2] + up) / 12.0) * DT).min(0.2); let ring_ = p[5].clamp(0.02, 5.0) * (0.6 + 0.6 * size);
        // A new drop takes a free place, or that of the quietest one if that is nearly gone.
        let at = s.all.iter().enumerate().min_by(|a, b| (a.1.e + a.1.a).total_cmp(&(b.1.e + b.1.a))).map_or(0, |x| x.0); let side = side * unit(p[6]);
        if s.all[at].a < 0.004 { s.all[at] = Drop_ { t: 0.0, d, up: 1.0 + unit(p[4]) * 1.6 * DT / ring_, e: if hit { 0.6 } else { 0.2 + 0.4 * size * size } * crowd, a: 0.0, fall: ring(ring_), pan: [(1.0 - side).min(1.0), (1.0 + side).min(1.0)] }; }
    }
    let mut y = [0.0; 2]; for q in s.all.iter_mut().filter(|q| q.e > 0.0) { q.t = (q.t + q.d).fract(); q.d = (q.d * q.up).min(0.3); q.e *= q.fall; q.a += (q.e - q.a) * 0.02; if q.e < 1e-5 { q.e = 0.0; q.a = 0.0; } let v = (q.t * TAU).sin() * q.a * heard(q.d); y[0] += v * q.pan[0]; y[1] += v * q.pan[1]; } o[0] = both(|k| y[k] * p[7]);
});
