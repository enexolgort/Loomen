//! Things that move by themselves or lag behind what they follow.
use super::*;
use std::f32::consts::{PI, TAU};

/// Bends a straight way from 0 to 1: positive starts fast. The opposite number undoes it.
fn bend(x: f32, c: f32) -> f32 { let q = (c.clamp(-1.0, 1.0) * 4.0).exp2(); x * q / (1.0 + (q - 1.0) * x) }

/// `u` is how much of the rise or the fall is over.
#[derive(Default)] pub struct RiseFall { up: bool, going: bool, u: f64, y: f32, lap: Option<f64>, e: Edge, end: u32 }
dsp!(RiseFall, |s, n, p, i, o| {
    // kind, unit, rise, fall, rise curve, fall curve
    let (kind, r, f) = (p[0] as i32, p[2].max(0.0005) as f64, p[3].max(0.0005) as f64); let one = if p[1] > 0.5 { DT as f64 / n.beats.max(1e-3) } else { DT as f64 } * i[2].mono(0.0).clamp(-8.0, 8.0).exp2() as f64;
    let g = i[0].mono(n.note.gate); let (open, hit) = (g > 0.5, s.e.up(g)); let mut end = false; let falling;
    if kind == 3 {
        // Rise and fall are the times for a distance of 1.
        let d = i[1].mono(0.0) - s.y; let most = (one / if d > 0.0 { r } else { f }) as f32; falling = d < -1e-6; end = d != 0.0 && d.abs() <= most && s.going; s.going = d.abs() > most; s.y += d.clamp(-most, most); s.lap = None;
    } else {
        if kind == 0 && p[1] > 0.5 && !i[0].on && !i[2].on {
            // Free loops in beats hang on to the song, so that they never drift away from it.
            let lap = (n.beat / (r + f)).floor(); let c = n.beat - lap * (r + f); end = s.lap.is_some_and(|l| l != lap); s.lap = Some(lap); s.going = true; s.up = c < r; s.u = if s.up { c / r } else { (c - r) / f };
        } else {
            let again = kind == 0 && (open || !i[0].on); s.lap = None;
            if (hit && (kind != 0 || i[0].on)) || (again && !s.going) { s.u = bend(s.y.clamp(0.0, 1.0), -p[4]) as f64; s.up = true; s.going = true; }
            else if s.going && s.up && kind == 2 && !open { s.u = bend(1.0 - s.y.clamp(0.0, 1.0), -p[5]) as f64; s.up = false; }
            else if s.going && s.up { s.u += one / r; if s.u >= 1.0 { if kind == 2 { s.u = 1.0; } else { s.up = false; s.u = ((s.u - 1.0) * r / f).min(1.0); } } }
            else if s.going { s.u += one / f; if s.u >= 1.0 { end = true; if again { s.up = true; s.u = ((s.u - 1.0) * f / r).min(1.0); } else { s.going = false; } } }
        }
        falling = s.going && !s.up; let u = s.u.clamp(0.0, 1.0) as f32; s.y = if !s.going { 0.0 } else if s.up { bend(u, p[4]) } else { 1.0 - bend(u, p[5]) };
    }
    if end { s.end = 480; } o[0] = [s.y; 2]; o[1] = [falling as u8 as f32; 2]; o[2] = [(s.end > 0) as u8 as f32; 2]; s.end = s.end.saturating_sub(1);
});

/// Three equations whose paths stay in one region and never close. `v` is exact enough for very slow steps.
#[derive(Default)] pub struct Attractor { v: [f64; 3], kind: Option<i32> }
fn pull(k: i32, [x, y, z]: [f64; 3]) -> [f64; 3] { match k { 0 => [10.0 * (y - x), x * (28.0 - z) - y, x * y - z * 8.0 / 3.0], 1 => [-y - z, x + 0.2 * y, 0.2 + z * (x - 5.7)], _ => [y.sin() - 0.19 * x, z.sin() - 0.19 * y, x.sin() - 0.19 * z] } }
fn along(k: i32, v: [f64; 3], d: f64) -> [f64; 3] { let a = pull(k, v); let b = pull(k, std::array::from_fn(|c| v[c] + a[c] * d * 0.5)); std::array::from_fn(|c| v[c] + b[c] * d) }
dsp!(Attractor, |s, n, p, i, o| {
    // kind, hertz, depth, two-sided. A swing takes about `time` in the equations, and steps longer than `most` would break them.
    let k = p[0] as i32; let (time, most) = [(0.75, 0.008), (5.9, 0.03), (11.0, 0.1)][k.clamp(0, 2) as usize];
    if s.kind != Some(k) || !s.v.iter().all(|x| x.abs() < 1e3) { s.kind = Some(k); s.v = std::array::from_fn(|c| 0.5 + hash(n.seed.wrapping_mul(3).wrapping_add(c as u32)) as f64); for _ in 0..3000 { s.v = along(k, s.v, most); } }
    if i[1].mono(0.0) <= 0.5 { s.v = along(k, s.v, ((p[1].max(0.0) * i[0].mono(0.0).clamp(-8.0, 8.0).exp2() * DT) as f64 * time).min(most)); }
    let [x, y, z] = s.v; let v = match k { 0 => [x / 20.0, y / 27.0, z / 24.0 - 1.0], 1 => [(x - 1.2) / 10.5, (y + 1.5) / 9.5, z / 11.5 - 1.0], _ => [x / 4.6, y / 4.6, z / 4.6] };
    for (o, v) in o.iter_mut().zip(v) { let v = (v as f32).clamp(-1.0, 1.0); *o = [(if p[3] > 0.5 { v } else { v * 0.5 + 0.5 }) * p[2]; 2]; }
});

/// A swinging weight for each side: where it is and how fast it moves. It cannot run away at any setting.
#[derive(Default)] pub struct Spring { z: Option<[[f32; 2]; 2]>, e: Edge }
dsp!(Spring, |s, n, p, i, o| {
    // hertz, bounce, push
    let x = i[0].or(n.note.pitch); let push = if s.e.up(i[1].mono(n.note.gate)) && i[1].on { p[2] } else { 0.0 }; let z = s.z.get_or_insert([[0.0, x[0]], [0.0, x[1]]]);
    let g = PI * p[0].clamp(0.01, 100.0) * DT; let b = 1.0 - p[1].clamp(0.0, 1.0); let k = 2.0 * (0.015 + 0.985 * b * b); let a = 1.0 / (1.0 + g * (g + k));
    for c in 0..2 { let z = &mut z[c]; z[0] += push; let v = a * (z[0] + g * (x[c] - z[1])); let y = z[1] + g * v; z[0] = calm(2.0 * v - z[0]); z[1] = calm(2.0 * y - z[1]); o[0][c] = y; }
});

#[derive(Default)] pub struct Vactrol { v: f32, z: [[f32; 2]; 2] }
dsp!(Vactrol, |s, n, p, i, o| {
    // rise, fall, brightness, darker when quiet, touch
    let u = i[1].mono(n.note.gate).clamp(0.0, 1.0) * (1.0 - p[4] + p[4] * n.note.vel);
    // It closes more and more slowly, which makes the long quiet tail.
    s.v += (u - s.v) * if u > s.v { ease(p[0]) } else { ease(p[1]) * (0.35 + 0.65 * s.v) * 1.6 }; if s.v < 1e-6 { s.v = 0.0; } s.v = s.v.min(1.0);
    let top = 1200.0 * 15f32.powf(p[2].clamp(0.0, 1.0)); let f = top * (-7.0 * p[3].clamp(0.0, 1.0) * (1.0 - s.v)).exp2(); let c = 1.0 - (-TAU * f * DT).exp(); let x = i[0].or(0.0);
    for k in 0..2 { let z = &mut s.z[k]; z[0] = calm(z[0] + (x[k] - z[0]) * c); z[1] = calm(z[1] + (z[0] - z[1]) * c); o[0][k] = z[1] * s.v; } o[1] = [s.v; 2];
});

#[derive(Default)] pub struct Drift { t: f64, off: f32, e: Edge, r: Rand }
dsp!(Drift, |s, n, p, i, o| {
    // amount, speed, each note
    if s.e.up(i[1].mono(n.note.gate)) { s.off = s.r.next(n.seed) * 2.0 - 1.0; } s.t += (p[1].max(0.0) * DT) as f64;
    let wave = |t: f64, l: u32| { let k = t.floor(); let f = (t - k) as f32; let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0); let r = |k: i64| hash(k as u32 ^ n.seed.wrapping_mul(131) ^ l.wrapping_mul(0x01F3_5A7B)) * 2.0 - 1.0; let (a, b) = (r(k as i64), r(k as i64 + 1)); a + (b - a) * u };
    let d = (wave(s.t, 1) * 0.7 + wave(s.t * 2.7, 2) * 0.3) * p[0] + s.off * p[2]; let x = i[0].or(n.note.pitch); o[0] = both(|k| x[k] + d / 1200.0);
});
