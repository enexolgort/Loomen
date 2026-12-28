//! Reeds, horns and bows: tones that a player keeps alive.
use super::*;

/// Breath noise around one frequency.
#[derive(Default)] struct Air { r: Rand, f: Two }
impl Air { fn go(&mut self, seed: u32) -> f32 { let x = self.r.next(seed) * 2.0 - 1.0; self.f.go(x)[1] } }

#[derive(Default)] pub struct Reed { h: Harm<28>, k: u32, e: Edge, env: Swell, vib: Shake, air: Air, d: f32, scoop: f32, puff: f32 }
dsp!(Reed, |s, n, p, i, o| {
    // semitones, bore, breath, brightness, air, vibrato, attack, release
    let gate = i[1].mono(n.note.gate) > 0.5; let hit = s.e.up(gate as u8 as f32); if hit && s.env.v < 0.05 { s.scoop = 1.0; s.puff = 1.0; }
    if s.k % EVERY == 0 || hit {
        s.env.set(p[6], p[7]); let vib = s.vib.go(hit, 5.1, p[5].clamp(0.0, 1.0)); s.scoop *= 0.991; s.puff *= 0.994; let bore = unit(p[1]);
        // A player slides into the note from just below. A clarinet does so less.
        let f = hz(i[0].mono(n.note.pitch) + p[0] / 12.0 + vib - s.scoop * (0.1 + 0.3 * bore) / 12.0).min(12000.0); s.d = f * DT;
        let blow = unit(p[2] + i[2].mono(0.0)); let loud = blow * s.env.v; let steep = 2.5 - 0.9 * unit(p[3]) - 0.7 * loud; let top = 1200.0 + (1500.0 + 6500.0 * unit(p[3])) * loud;
        s.h.aim(s.d, 0.25 + 0.45 * blow, |h| {
            // A closed tube leaves out the even overtones, at least the low ones.
            let fk = f * h; let even = if h as u32 % 2 == 0 { (bore + (1.0 - bore) * 0.035 * h).min(1.0) } else { 1.0 }; let body = 1.0 + bore * (1.3 * hill(fk, 620.0, 260.0) + 0.9 * hill(fk, 1350.0, 420.0)) + (1.0 - bore) * 0.8 * hill(fk, 1500.0, 500.0); h.powf(-steep) * even * body / (1.0 + (fk / top) * (fk / top))
        });
        s.air.f.set((f * 3.0).clamp(1100.0, 3200.0), 1.1); if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); let v = s.env.go(gate); if v == 0.0 { return; } let y = s.h.go(s.d);
    // Air passes while the reed is open, so the noise breathes with the wave.
    let a = s.air.go(n.seed) * unit(p[4]) * (0.16 + 0.12 * y + 0.35 * s.puff); o[0] = [(y + a) * v; 2];
});

#[derive(Default)] pub struct Brass { h: Harm<32>, k: u32, e: Edge, env: Swell, vib: Shake, lip: f32, lips: Slow, air: Air, d: f32 }
dsp!(Brass, |s, n, p, i, o| {
    // mute, semitones, breath, brightness, wah, air, vibrato, attack, release
    let gate = i[1].mono(n.note.gate) > 0.5; let hit = s.e.up(gate as u8 as f32); if hit && s.env.v < 0.05 { s.lip = 1.0; s.lips.0 = 0.5; }
    if s.k % EVERY == 0 || hit {
        s.env.set(p[7], p[8]); let vib = s.vib.go(hit, 4.8, p[6].clamp(0.0, 1.0)); s.lip *= 0.988;
        // The lips need a moment to find the note.
        let f = hz(i[0].mono(n.note.pitch) + p[1] / 12.0 + vib + s.lips.go(19.0) * s.lip * 0.022).min(12000.0); s.d = f * DT;
        let blow = unit(p[2] + i[2].mono(0.0)); let loud = blow * s.env.v; let open = 160.0 + loud * loud.sqrt() * (900.0 + 4200.0 * unit(p[3])) * (1.0 + (f / 700.0).min(2.0) * 0.3); let (mute, wah) = (p[0] as i32, unit(p[4] + i[3].mono(0.0))); let at = 500.0 * 4.2f32.powf(wah);
        s.h.aim(s.d, (0.22 + 0.5 * blow) * [1.0, 0.85, 0.75][mute.clamp(0, 2) as usize], |h| {
            let fk = f * h; let a = (-(fk - f) / open).exp() * (0.55 + 0.6 * hill(fk, 1100.0, 700.0)); a * match mute { 0 => 1.0, 1 => 0.06 + hill(fk, 750.0, 380.0) * (1.0 / (1.0 + (fk / 1800.0).powi(4))), _ => 0.12 + 1.6 * hill(fk, at, 90.0 + at * 0.16) }
        });
        s.air.f.set(if mute == 2 { at * 1.5 } else { 1700.0 }, 1.0); if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); let v = s.env.go(gate); if v == 0.0 { return; } let y = s.h.go(s.d); let a = s.air.go(n.seed) * unit(p[5]) * (0.12 + 0.12 * y + 0.4 * s.lip); o[0] = [(y + a) * v; 2];
});

/// The string sticks to the bow and slips once per wave, which makes a saw; the wooden body then rounds it off.
#[derive(Default)] pub struct Bowed { t: f32, t2: f32, k: u32, e: Edge, env: Swell, vib: Shake, d: f32, lp: Two, wood: [Two; 3], hiss: Air, rough: f32, r: Rand, rim: Slow, amp: St, damp: St, lean: f32 }
dsp!(Bowed, |s, n, p, i, o| {
    // string or glass, semitones, pressure, brightness, noise, vibrato, attack, release
    let gate = i[1].mono(n.note.gate) > 0.5; let hit = s.e.up(gate as u8 as f32); let glass = p[0] > 0.5; let press = unit(p[2] + i[2].mono(0.0));
    if s.k % EVERY == 0 || hit {
        s.env.set(p[6] * if glass { 1.8 } else { 1.0 }, p[7] * if glass { 2.0 } else { 1.0 }); let vib = s.vib.go(hit, 5.4, p[5].clamp(0.0, 1.0) * if glass { 0.25 } else { 1.0 }); s.rough += (s.r.next(n.seed) * 2.0 - 1.0 - s.rough) * 0.05;
        let f = hz(i[0].mono(n.note.pitch) + p[1] / 12.0 + vib + s.rough * unit(p[4]) * 0.006).min(11000.0); s.d = f * DT; let v = s.env.v; let bright = unit(p[3]);
        s.lp.set(f * 1.5 + 250.0 + (900.0 + 6500.0 * bright * bright) * press.sqrt() * (0.35 + 0.65 * v), 1.35); for (w, (at, k)) in s.wood.iter_mut().zip([(285.0, 0.35), (520.0, 0.4), (1150.0, 0.7)]) { w.set(at, k); }
        s.hiss.f.set(if glass { (f * 4.0).clamp(1500.0, 7000.0) } else { 1900.0 }, if glass { 0.5 } else { 1.3 });
        // The finger goes round the rim and is heard a little louder each time it passes.
        let rim = s.rim.go(0.9 + 0.8 * press); let to = [0.6 * (1.0 + 0.16 * rim), (0.03 + 0.12 * bright) * (1.0 - 0.3 * rim) * heard(s.d * 2.32)]; for k in 0..2 { s.damp[k] = (to[k] - s.amp[k]) / EVERY as f32; } s.lean = if glass { rim * 0.12 } else { 0.0 }; if hit { s.k = 0; }
    }
    s.k = s.k.wrapping_add(1); let v = s.env.go(gate); if v == 0.0 { return; } s.t = (s.t + s.d).fract(); let t = s.t; let noise = s.hiss.go(n.seed) * unit(p[4]); for k in 0..2 { s.amp[k] += s.damp[k]; }
    let y = if glass { s.t2 = (s.t2 + (s.d * 2.32).min(0.49)).fract(); (t * TAU).sin() * s.amp[0] + (t * 2.0 * TAU).sin() * 0.05 * heard(s.d * 2.0) + (s.t2 * TAU).sin() * s.amp[1] + noise * 0.08 }
        else { let x = soft_saw(t, s.d.min(0.24)); let [low, _] = s.lp.go(x * (0.35 + 0.25 * press)); let w: f32 = s.wood.iter_mut().zip([0.55, 0.5, 0.4]).map(|(w, g)| w.go(low)[1] * g).sum(); (low * 0.75 + w) * 1.05 + noise * (0.06 + 0.12 * t) * (0.4 + press) };
    o[0] = [y * v * (1.0 - s.lean), y * v * (1.0 + s.lean)];
});
