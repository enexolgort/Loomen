//! What a sound passes through: wood, small speakers, tape.
use super::*;

/// How a hollow instrument answers: hertz, strength and sharpness of its main resonances, from the air inside up to the bridge.
const WOOD: [[[f32; 3]; 8]; 5] = [
    [[102.0, 0.9, 12.0], [204.0, 1.0, 16.0], [285.0, 0.5, 18.0], [392.0, 0.6, 18.0], [550.0, 0.45, 16.0], [760.0, 0.35, 12.0], [1250.0, 0.3, 6.0], [2600.0, 0.3, 2.5]], // guitar
    [[278.0, 0.8, 14.0], [405.0, 0.35, 22.0], [462.0, 0.9, 24.0], [545.0, 1.0, 22.0], [705.0, 0.35, 16.0], [1040.0, 0.4, 8.0], [2450.0, 0.75, 2.2], [3900.0, 0.35, 3.0]], // violin
    [[97.0, 0.8, 12.0], [176.0, 1.0, 20.0], [208.0, 0.7, 20.0], [295.0, 0.45, 18.0], [410.0, 0.4, 14.0], [620.0, 0.45, 9.0], [1050.0, 0.35, 5.0], [1900.0, 0.45, 2.2]], // cello
    [[232.0, 0.8, 9.0], [415.0, 1.0, 14.0], [590.0, 0.5, 14.0], [810.0, 0.45, 12.0], [1120.0, 0.4, 9.0], [1650.0, 0.35, 6.0], [2700.0, 0.4, 3.0], [4300.0, 0.25, 3.0]], // ukulele
    [[155.0, 1.0, 5.0], [243.0, 0.6, 9.0], [347.0, 0.8, 8.0], [488.0, 0.5, 10.0], [671.0, 0.6, 8.0], [893.0, 0.4, 9.0], [1210.0, 0.4, 7.0], [1730.0, 0.3, 5.0]], // box
];
#[derive(Default)] pub struct Body { set: Option<[f32; 3]>, m: [[f32; 3]; 8], z: [[Two; 8]; 2], top: [Pole; 2] }
dsp!(Body, |s, n, p, i, o| {
    // kind, size, ring, brightness, width, mix, level
    let now = [p[0], p[1], p[2]]; if s.set != Some(now) { s.set = Some(now); let size = p[1].clamp(0.1, 10.0); s.m = WOOD[(p[0].max(0.0) as usize).min(4)].map(|[f, a, q]| { let f = f / size; [warp(f), a * ((18000.0 - f) / 4000.0).clamp(0.0, 1.0), 1.0 / (q * p[2].clamp(0.05, 20.0)).max(0.5)] }); }
    let x = i[0].or(0.0); let g = warp(p[3].clamp(20.0, 20000.0)); let wide = p[4].clamp(0.0, 1.0) * 0.8; let m = p[5].clamp(0.0, 1.0);
    // Both sides of the instrument hear the whole string, and each resonance leans to its own side.
    for c in 0..2 { let mut y = 0.0; for (k, (z, [f, a, q])) in s.z[c].iter_mut().zip(s.m).enumerate() { let v = z.run(x[c], f, q)[1] * q * a; y += if k % 2 == c { v } else { v * (1.0 - wide) }; } let y = s.top[c].low(x[c] * 0.3 + y * 2.0, g); o[0][c] = (x[c] + (y - x[c]) * m) * p[6]; }
});
/// Lowest and highest tone in hertz, then the ringing of the case: hertz, decibels, sharpness; and what brings the result back to a fair loudness.
const CASE: [[f32; 6]; 5] = [[320.0, 3800.0, 1100.0, 6.0, 1.4, 1.2], [420.0, 3100.0, 1900.0, 6.0, 1.2, 1.6], [85.0, 4600.0, 2500.0, 5.0, 1.0, 0.95], [650.0, 4800.0, 1700.0, 12.0, 2.5, 1.0], [950.0, 7000.0, 3200.0, 10.0, 3.5, 1.6]];
#[derive(Default)] pub struct SmallSpeaker { set: Option<[f32; 2]>, k: [f32; 3], z: [[Two; 5]; 2], v: [Twice; 2], r: Rand }
dsp!(SmallSpeaker, |s, n, p, i, o| {
    // kind, size, drive, static, one speaker, mix, level
    let t = CASE[(p[0].max(0.0) as usize).min(4)]; let now = [p[0], p[1]]; if s.set != Some(now) { s.set = Some(now); let q = p[1].clamp(0.1, 10.0); s.k = [warp(t[0] / q), warp((t[1] / q).min(19000.0)), warp((t[2] / q).min(19000.0))]; }
    let [hp, lp, pk] = s.k; let x = i[0].or(0.0); let d = gain(p[2].clamp(-24.0, 60.0)); let mono = p[4] > 0.5; let m = p[5].clamp(0.0, 1.0); let hiss = p[3].max(0.0).powi(2) * 0.3; let noise = if hiss > 0.0 { (s.r.next(n.seed) * 2.0 - 1.0) * hiss } else { 0.0 };
    let mut y = [0.0; 2]; for c in 0..if mono { 1 } else { 2 } { let z = &mut s.z[c]; let v = if mono { (x[0] + x[1]) * 0.5 } else { x[c] } + noise; let v = z[0].run(v, hp, SQRT_2)[2]; let q = 1.0 / t[4]; let v = v + (gain(t[3]) - 1.0) * q * z[1].run(v, pk, q)[1];
        // Paper gives way sooner in one direction, and the case then takes the edge off.
        let v = s.v[c].run(v, |v| push(v + 0.08, d) - push(0.08, d)); let v = z[2].run(v, lp, 1.85)[0]; let v = z[3].run(v, lp, 0.77)[0]; y[c] = z[4].run(v, hp * 0.5, SQRT_2)[2] * t[5]; }
    if mono { y[1] = y[0]; } o[0] = both(|c| (x[c] + (y[c] - x[c]) * m) * p[6]);
});
#[derive(Default)] pub struct Air { z: [[Two; 3]; 2], v: [Twice; 2], env: St }
dsp!(Air, |s, n, p, i, o| {
    // from, amount, warmth. Listens an octave below, bends what it finds and keeps the new overtones. The bending works on an even
    // level, so soft notes get as much air as loud ones.
    let f = p[0].clamp(200.0, 16000.0); let (g, h) = (warp(f * 0.5), warp(f)); let b = p[2].clamp(0.0, 1.0) * 0.9; let rest = soft(b); let x = i[0].or(0.0);
    for c in 0..2 { let z = &mut s.z[c]; let v = z[0].run(x[c], g, 1.0)[1]; let e = &mut s.env[c]; *e = v.abs().max(*e * 0.9985) + TINY; let a = 1.0 / (*e + 1e-5);
        let y = s.v[c].run(v * a, |v| soft(2.5 * v + b) - rest) * *e; let y = z[1].run(y, h, 1.85)[2]; let y = z[2].run(y, h, 0.77)[2] * p[1] * 2.0; o[0][c] = x[c] + y; o[1][c] = y; }
});
#[derive(Default)] pub struct WarmTape { pre: [Pole; 2], post: [Pole; 2], v: [Twice; 2], bump: [Two; 2], top: [Two; 2], l: [Ring; 2], t: [f32; 3], r: Rand }
dsp!(WarmTape, |s, n, p, i, o| {
    // drive, soft top, low warmth, wobble, hiss, level. The highs go onto the tape louder and come off softer, so they give way first.
    let d = gain(p[0].clamp(-24.0, 60.0)); let top = warp(p[1].clamp(100.0, 20000.0)); let low = gain(p[2].clamp(-24.0, 24.0)) - 1.0; let x = i[0].or(0.0); const LIFT: f32 = 0.8; let g = warp(3200.0); let g2 = warp(3200.0 / (1.0 + LIFT)); let bg = warp(85.0);
    // Slow turning of the reel, its eccentric twin so that no two turns are alike, and the fast tremble of the motor.
    for (t, f) in s.t.iter_mut().zip([0.61, 0.23, 7.3]) { *t = (*t + f * DT).fract(); } let w = p[3].clamp(0.0, 1.0); let turn = |k: usize, q: f32| ((s.t[k] + q) * TAU).sin();
    for c in 0..2 { let q = c as f32 * 0.02; let v = x[c] + LIFT * (x[c] - s.pre[c].low(x[c], g)); let v = s.v[c].run(v, |v| push(v, d)); let v = v / (1.0 + LIFT) + LIFT / (1.0 + LIFT) * s.post[c].low(v, g2);
        let v = v + low * 0.9 * s.bump[c].run(v, bg, 0.9)[1]; let v = if p[4] > 0.0 { v + (s.r.next(n.seed) * 2.0 - 1.0) * p[4] * p[4] * 0.2 } else { v }; let v = s.top[c].run(v, top, SQRT_2)[0];
        s.l[c].fit(1024); s.l[c].write(v); o[0][c] = s.l[c].read(3.0 + w * (300.0 + 130.0 * turn(0, q) + 110.0 * turn(1, q) + 4.0 * turn(2, q))) * p[5]; }
});
#[derive(Default)] pub struct AutoLevel { ms: f32, quick: f32, db: f32 }
dsp!(AutoLevel, |s, n, p, i, o| {
    // loudness, speed, most boost, leave alone below, mix. The gain glides in decibels and waits during silence and while a sound dies away, so hiss and tails are not pulled up.
    let x = i[0].or(0.0); let e = ((x[0] * x[0] + x[1] * x[1]) * 0.5).min(1e6); s.ms += (e - s.ms) * ease(0.15) + TINY; s.quick += (e - s.quick) * ease(0.03) + TINY; let now = decibel(s.ms.sqrt());
    if now > p[3] && decibel(s.quick.sqrt()) > p[3] && s.quick > s.ms * 0.3 { s.db += ((p[0] - now).clamp(-60.0, p[2].max(0.0)) - s.db) * ease(p[1].max(0.01)); } let g = gain(s.db); let m = p[4].clamp(0.0, 1.0);
    // A sudden hit after a quiet part is rounded off until the gain has come down.
    o[0] = both(|c| { let y = x[c] * g; let a = y.abs(); let y = if a > 0.7 { (0.7 + 0.5 * soft((a - 0.7) * 2.0)).copysign(y) } else { y }; x[c] + (y - x[c]) * m }); o[1] = [g; 2];
});

pub fn defs() -> Vec<OpDef> {
    let sh = "Shaping"; let one: &[&str] = &["in"];
    vec![
        define("body_grid", "Filters", "The wooden body of an instrument. It gives plain strings, saws and clicks the warmth of a guitar or a cello. Hears all voices together.", one, OUT1).menu("kind", "Body", "guitar violin cello ukulele wooden-box").f("size", "Size (1 = real, 2 = twice as big)", 1.0, 0.25, 4.0).f("ring", "Ringing", 1.0, 0.1, 6.0).f("bright", "Brightness (Hz)", 6000.0, 200.0, 20000.0).f("width", "Width", 0.4, 0.0, 1.0).f("mix", "Mix", 1.0, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 4.0),
        define("small_speaker_grid", sh, "Plays a sound through a cheap little speaker, such as an old radio or a telephone, or through a guitar cabinet. Hears all voices together.", one, OUT1).menu("kind", "Speaker", "small-radio telephone guitar-cabinet megaphone toy").f("size", "Size (1 = real, 2 = twice as big)", 1.0, 0.25, 4.0).f("drive", "Drive (dB)", 9.0, -12.0, 36.0).f("static", "Static", 0.0, 0.0, 1.0).tog("mono", "One speaker (mono)", true).f("mix", "Mix", 1.0, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 4.0),
        define("air_grid", sh, "Adds sparkle that was not there: it makes fresh overtones on top of a dull sound and leaves the rest alone. The second output is only what it added.", one, &["out", "air"]).f("from", "Air starts at (Hz)", 3000.0, 500.0, 14000.0).f("amount", "Amount", 0.5, 0.0, 2.0).f("warm", "Glassy to warm", 0.4, 0.0, 1.0),
        define("warm_tape_grid", sh, "Runs a sound over old tape: loud parts round off, the top softens, the bass swells and the pitch drifts a little. Hears all voices together.", one, OUT1).f("drive", "Drive (dB)", 6.0, -12.0, 30.0).f("top", "Soft top (Hz)", 11000.0, 500.0, 20000.0).f("low", "Extra bass (dB)", 2.5, 0.0, 12.0).f("wobble", "Wobble", 0.25, 0.0, 1.0).f("hiss", "Hiss", 0.0, 0.0, 1.0).f("level", "Level", 1.0, 0.0, 4.0),
        define("auto_level_grid", sh, "Keeps a sound at a steady loudness by slowly turning it up or down, and waits during silence. Good after filters and effects that change the volume a lot. Hears all voices together.", one, &["out", "gain"]).f("target", "Loudness (dB)", -14.0, -40.0, 0.0).f("speed", "Takes (s)", 1.0, 0.05, 20.0).f("boost", "Most boost (dB)", 24.0, 0.0, 60.0).f("quiet", "Leave alone below (dB)", -55.0, -90.0, 0.0).f("mix", "Mix", 1.0, 0.0, 1.0),
    ]
}
