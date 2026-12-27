//! Things that are hit or blown.
use super::*;

const RATIOS: [[f32; 8]; 5] = [[0.5, 1.0, 1.19, 1.5, 2.0, 2.51, 2.66, 4.0], [0.22, 0.62, 1.21, 2.0, 2.99, 4.17, 5.56, 7.14], [1.0, 2.756, 5.404, 8.933, 13.34, 18.64, 24.81, 31.87], [1.0, 2.32, 4.25, 6.63, 9.38, 12.22, 15.4, 18.9], [1.0, 1.26, 1.52, 1.81, 2.18, 2.54, 2.97, 3.46]];
/// Each part is a point that circles and falls towards the middle. A strike pushes it sideways, which does not click.
#[derive(Default)] pub struct Bell { z: [St; 8], w: [St; 8], k: u32, e: Edge }
dsp!(Bell, |s, n, p, i, o| {
    // kind, ring, brightness, stretch, semitones
    let hit = s.e.up(i[1].mono(n.note.gate));
    if hit || s.k % 16 == 0 {
        let d = hz(i[0].mono(n.note.pitch) + p[4] / 12.0) * DT; let set = &RATIOS[(p[0] as usize).min(4)]; let b = 0.3 + 0.65 * p[2].clamp(0.0, 1.0); let all = (1.0 - b.powi(8)) / (1.0 - b); let mut a = 1.0 / all.sqrt();
        for k in 0..8 { let f = d * set[k].powf(1.0 + p[3]); let fall = 0.001f32.powf(DT * (1.0 + k as f32 * 0.6) / p[1].max(0.02)); let (y, x) = (f.min(0.49) * TAU).sin_cos(); s.w[k] = [x * fall, y * fall]; let z = &mut s.z[k]; if hit { z[0] += a * ((0.45 - f) * 30.0).clamp(0.0, 1.0); } let l = z[0].hypot(z[1]); if l > 1.2 { let q = 1.2 / l; z[0] *= q; z[1] *= q; } if l < 1e-9 { *z = [0.0; 2]; } a *= b; }
    }
    s.k = s.k.wrapping_add(1); let mut v = 0.0; for (z, w) in s.z.iter_mut().zip(&s.w) { *z = [z[0] * w[0] - z[1] * w[1], z[0] * w[1] + z[1] * w[0]]; v += z[1]; } o[0] = [v; 2];
});

/// Sound runs through the tube and back, loses its highs, and the breath tops it up to a limit.
#[derive(Default)] pub struct Pipe { l: Line, lp: f32, hp: f32, env: f32, r: Rand, set: [f32; 2], len: f32, c: [f32; 3], z: f32, dc: Dc }
dsp!(Pipe, |s, n, p, i, o| {
    // kind, breath, air, brightness, attack, release, semitones
    s.l.fit(4096); let closed = p[0] > 0.5; let f = hz(i[0].mono(n.note.pitch) + p[6] / 12.0).clamp(14.0, 5000.0);
    if s.set != [f, p[0]] {
        // Two filters keep the pipe on its lowest tone. They also shift it in time, which would put it out of tune: shorten the tube to match,
        // and make up for what they take away.
        s.set = [f, p[0]]; let w = TAU * f * DT; let low = (-w * 1.2).exp(); let high = (-w * 0.5).exp(); let one = |r: f32| (1.0 - r * w.cos(), r * w.sin()); let (a, b, c) = (one(low), one(1.0), one(high));
        let gain = (1.0 - low) / a.0.hypot(a.1) * high * b.0.hypot(b.1) / c.0.hypot(c.1); let late = a.1.atan2(a.0) - b.1.atan2(b.0) + c.1.atan2(c.0); s.c = [1.0 - low, 1.0 - high, if closed { -1.0 } else { 1.0 } / gain]; s.len = RATE / f * if closed { 0.5 } else { 1.0 } - late / w;
    }
    let gate = i[1].mono(n.note.gate) > 0.5; s.env += (gate as u8 as f32 - s.env) * ease(if gate { p[4] } else { p[5] }); let breath = (p[1] + i[2].mono(0.0)).clamp(0.0, 1.0) * s.env; let air = p[2].clamp(0.0, 1.0); let x = (s.r.next(n.seed) * 2.0 - 1.0) * breath; s.z += (x - s.z) * 0.4;
    let back = s.l.read(s.len); s.lp += (back - s.lp) * s.c[0]; s.hp += (s.lp - s.hp) * s.c[1]; let y = ((s.lp - s.hp) * s.c[2] * (0.9 + 0.5 * breath.sqrt()) + x * (0.004 + 0.06 * air)).tanh(); s.l.write(y);
    // Leaning to one side gives the open tube its even overtones.
    let drive = 1.0 + 4.0 * p[3].clamp(0.0, 1.0) * (1.0 - f / 6000.0); let lean = if closed { 0.0 } else { 0.5 }; o[0] = [s.dc.go(((drive * y + lean).tanh() - lean.tanh()) * 0.8 + s.z * air * 0.4); 2];
});

/// A filter with low, band and high outputs.
#[derive(Default)] struct Svf { a: f32, b: f32 }
impl Svf { fn go(&mut self, x: f32, f: f32, k: f32) -> [f32; 3] { let g = (PI * f.clamp(20.0, 20000.0) * DT).tan(); let v3 = x - self.b; let v1 = (self.a + g * v3) / (1.0 + g * (g + k)); let v2 = self.b + g * v1; self.a = 2.0 * v1 - self.a; self.b = 2.0 * v2 - self.b; [v2, v1 * k, x - k * v1 - v2] } }
#[derive(Default)] pub struct Drum { e: Edge, r: Rand, v: f32, fast: f32, age: u32, t: [f32; 6], f: Svf, live: bool }
dsp!(Drum, |s, n, p, i, o| {
    // kind, tune, tone, decay, snap, level
    if s.e.up(i[0].mono(n.note.gate)) { s.age = 0; s.fast = 1.0; s.live = true; }
    if s.live {
        // The volume climbs within half a millisecond, from wherever it was, and then falls.
        if s.age < 24 { s.v += (1.0 - s.v) * 0.18; } else { s.v *= (-6.9 * DT / p[3].max(0.01)).exp(); } let ms = s.age as f32 * DT * 1000.0; s.age = s.age.saturating_add(1); if s.v < 1e-5 { s.live = false; }
        let up = (p[1] / 12.0 + i[1].mono(0.0)).clamp(-6.0, 6.0).exp2(); let (tone, snap) = (p[2].clamp(0.0, 1.0), p[4].clamp(0.0, 1.0)); let x = s.r.next(n.seed) * 2.0 - 1.0; let v = s.v; let mut turn = |k: usize, f: f32| { s.t[k] = (s.t[k] + (f * DT).min(0.45)).fract(); s.t[k] };
        let y = match p[0] as i32 {
            0 => { s.fast *= 0.9992; let t = turn(0, 48.0 * up * (1.0 + s.fast * s.fast * (1.5 + 6.0 * snap))); let d = 1.0 + 5.0 * tone * tone; (sine(t) * v * d).tanh() / d.tanh() + s.f.go(x * snap * 0.7 * (-ms * 0.8).exp(), 3000.0, 1.0)[0] }
            1 => { s.fast *= 0.998; let q = 1.0 + 0.6 * s.fast; let b = sine(turn(0, 185.0 * up * q)) + 0.6 * sine(turn(1, 331.0 * up * q)); let h = s.f.go(x, 700.0 * 8f32.powf(tone), 1.0)[2]; b * v * v * (0.65 - 0.4 * snap) + h * v * (0.25 + 0.75 * snap) }
            2 => { let mut m = 0.0; for (k, f) in [2.0, 3.01, 4.16, 5.43, 6.79, 8.21].iter().enumerate() { let f = f * 205.0 * up; let t = turn(k, f); m += saw(t, f * DT) - saw((t + 0.5).fract(), f * DT); } let h = s.f.go(m * 0.3 + x * 0.5, 4500.0 * 2.5f32.powf(tone), 0.8)[2]; h * v * (0.7 + 1.5 * snap * (-ms * 0.25).exp()) }
            3 => { let gap = 11.0; let e = if ms < gap * 3.0 { (-(ms % gap) * (0.1 + 0.5 * snap)).exp() } else { v * (6.9 * 0.033 / p[3].max(0.01)).min(4.0).exp().min(1.0 / v.max(1e-3)) }; let [_, b, h] = s.f.go(x, 900.0 * 3f32.powf(tone) * up, 0.7); (b * 1.8 + h * 0.15) * e * (s.age as f32 / 24.0).min(1.0) }
            _ => { s.fast *= 0.9995; let t = turn(0, 110.0 * up * (1.0 + 0.7 * s.fast * (0.3 + snap))); sine(t) * v + sine(turn(1, 173.0 * up)) * v * v * 0.35 * tone + s.f.go(x, 1500.0, 1.0)[0] * (-ms * 0.15).exp() * snap * 0.4 }
        };
        o[0] = [y * p[5]; 2];
    }
});
