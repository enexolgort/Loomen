//! Things that are struck and ring: tines, gongs and bowls.
use super::*;

/// A metal tine swings in front of a pickup. Off to the side the pickup hears a round tone, right in front of it an octave
/// higher, and a wide swing bends the wave: that is the bark of a hard note.
#[derive(Default)] pub struct Tines { m: Modes<4>, k: u32, e: Edge, hard: f32, swing: f32, off: f32, trem: Slow, side: f32, dside: f32 }
dsp!(Tines, |s, n, p, i, o| {
    // semitones, ring, bark, bell, pickup, release, tremolo, tremolo speed
    let gate = i[1].mono(n.note.gate); let hit = s.e.up(gate); if hit { s.hard = touch(i[2], n); }
    if hit || s.k % EVERY == 0 {
        let f = hz(i[0].mono(n.note.pitch) + p[0] / 12.0).min(12000.0); let d = f * DT; let high = (261.6 / f).clamp(0.1, 4.0); let held = |sec: f32| if gate > 0.5 { sec } else { sec.min(p[5].max(0.02)) };
        // Short tines ring shorter. The bell-like parts of a real tine are not in tune with the note, and gone in a moment.
        let long = p[1].clamp(0.05, 12.0) * high.powf(0.45).clamp(0.3, 1.5); let rise = 0.0022 - 0.0014 * s.hard;
        for (k, (r, sec)) in [(1.0, long), (1.0, long * 0.22), (7.11, 0.45 * high.sqrt().min(1.4)), (17.6, 0.12)].into_iter().enumerate() { s.m.set(k, d * r, held(sec), rise); }
        if hit { let v = 0.22 + 0.78 * s.hard; let b = unit(p[3]) * v * v; for (k, (r, a)) in [(1.0, v * 0.72), (1.0, v * 0.28), (7.11, b * 0.3), (17.6, b * b * 0.12)].into_iter().enumerate() { let a = a * heard(d * r); s.m.e[k] = a; } }
        s.swing = (0.35 + 1.25 * unit(p[2])) * high.powf(0.3).min(1.25); s.off = 0.03 + 0.52 * unit(p[4]);
        let to = s.trem.go(p[7]) * unit(p[6]) * 0.6; s.dside = (to - s.side) / EVERY as f32; if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); s.side += s.dside; if s.m.silent() { return; } s.m.turn(); let m = &s.m;
    // Both slow parts share one phase, so together they are one swing whose start is a little stronger.
    let a = m.a[0] + m.a[1]; let (x, v) = (m.y[0] * a, m.x[0] * a); let u = s.off + x * s.swing; let q = 1.0 / (1.0 + u * u); let y = v * 2.0 * u * q * q * 1.35 + (m.y[2] * m.a[2] + m.y[3] * m.a[3]) * 0.6; o[0] = [y * (1.0 - s.side), y * (1.0 + s.side)];
});

const PARTS: usize = 32;
/// Many parts that do not fit together. The high ones take their energy from the low ones and so arrive late.
#[derive(Default)] pub struct Gong { m: Modes<PARTS>, k: u32, e: Edge, hard: f32, pan: [[f32; PARTS]; 2] }
/// Frequency of each part: the note, a hum an octave below, and an ever denser row above.
fn gong_part(k: usize) -> f32 { const LOW: [f32; 8] = [1.0, 0.501, 1.487, 2.012, 2.53, 2.94, 3.43, 3.97]; if k < 8 { LOW[k] } else { 4.3 + (k - 8) as f32 * 0.43 + hash(k as u32 + 5) * 0.36 } }
dsp!(Gong, |s, n, p, i, o| {
    // semitones, ring, bloom, shimmer, width
    let hit = s.e.up(i[1].mono(n.note.gate)); if hit { s.hard = touch(i[2], n); }
    if hit || s.k % EVERY == 0 {
        let d = hz(i[0].mono(n.note.pitch) + p[0] / 12.0) * DT; let bright = unit(p[3]) * (0.4 + 0.75 * s.hard); let long = p[1].clamp(0.05, 12.0);
        for k in 0..PARTS { let r = gong_part(k); let late = ((r - 1.0) / 6.0).clamp(0.0, 1.5); s.m.set(k, d * r, long / (1.0 + 0.16 * r), 0.004 + p[2].clamp(0.0, 3.0) * 0.6 * late); let side = (hash(k as u32 + 77) * 2.0 - 1.0) * unit(p[4]) * if k < 2 { 0.2 } else { 0.9 }; s.pan[0][k] = (1.0 - side).min(1.0); s.pan[1][k] = (1.0 + side).min(1.0); }
        if hit { let tilt = 2.1 - 1.7 * bright; let v = 0.2 + 0.8 * s.hard; for k in 0..PARTS { let r = gong_part(k); let a = match k { 0 => 0.42, 1 => 0.2, _ => 0.26 * (r * 0.75).powf(-tilt) }; s.m.hit(k, a * v, d * r); } s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); if s.m.silent() { return; } s.m.turn(); let mut y = [0.0; 2]; for k in 0..PARTS { let v = s.m.y[k] * s.m.a[k]; y[0] += v * s.pan[0][k]; y[1] += v * s.pan[1][k]; } o[0] = y;
});

/// No bowl is perfectly round, so each of its tones is really two that drift in and out of step.
#[derive(Default)] pub struct Bowl { m: Modes<10>, k: u32, e: Edge, hard: f32, rub: Slow, lean: [f32; 2] }
const BOWL: [(f32, f32); 5] = [(1.0, 0.5), (2.71, 0.26), (5.13, 0.11), (8.17, 0.05), (11.6, 0.025)];
dsp!(Bowl, |s, n, p, i, o| {
    // strike or rub, semitones, ring, beating, brightness, swell, width
    let gate = i[1].mono(n.note.gate); let hit = s.e.up(gate); if hit { s.hard = touch(i[2], n); } let rubbed = p[0] > 0.5;
    if hit || s.k % EVERY == 0 {
        let d = hz(i[0].mono(n.note.pitch) + p[1] / 12.0) * DT; let v = 0.2 + 0.8 * s.hard; let bright = 2.0 * unit(p[4]) * (0.5 + 0.6 * s.hard); let rim = s.rub.go(1.1);
        for k in 0..10 {
            let (r, a) = BOWL[k / 2]; let part = (k / 2) as f32; let f = (d * r + p[3].clamp(0.0, 20.0) * DT * 0.5 * (1.0 + 0.37 * part) * if k % 2 == 0 { 1.0 } else { -1.0 }).max(1e-6); s.m.set(k, f, p[2].clamp(0.05, 12.0) / (1.0 + 0.55 * part), 0.004);
            let a = a * v * if k < 2 { 1.0 } else { bright } * if k % 2 == 0 { 0.6 } else { 0.4 };
            // Rubbing feeds the bowl a little at a time and mostly wakes its deepest tone.
            if rubbed { if gate > 0.5 { let to = a * (1.0 + 0.12 * rim) * if k < 2 { 1.0 } else { 0.4 } * heard(f); s.m.e[k] += (to - s.m.e[k]) * (STEP * 3.0 / p[5].max(0.02)).min(1.0); } } else if hit { s.m.hit(k, a, f); }
        }
        s.lean = [1.0, 1.0 - 0.75 * unit(p[6])]; if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); if s.m.silent() { return; } s.m.turn(); let mut y = [0.0; 2]; for k in 0..10 { let v = s.m.y[k] * s.m.a[k]; y[0] += v * s.lean[k % 2]; y[1] += v * s.lean[1 - k % 2]; } o[0] = y;
});
