//! Filters that move by themselves, and filters that take a sound apart.
use super::*;

#[derive(Default)] pub struct PluckGate { v: f32, left: f32, top: f32, e: Edge, z: [Two; 2] }
dsp!(PluckGate, |s, n, p, i, o| {
    // kind, brightness, seconds, stay open, resonance. One value stands for a small lamp: quick to light up, first quick and then slow to go dark.
    let lone = !i[1].on && !i[2].on; let g = i[1].mono(if lone { n.note.gate } else { 0.0 });
    if s.e.up(g) { s.left = 0.006; s.top = if lone { n.note.vel.clamp(0.1, 1.0) } else { 1.0 }; }
    let mut to = i[2].mono(0.0).clamp(0.0, 1.0); if g > 0.5 { to = to.max(p[3].clamp(0.0, 1.0) * s.top); } if s.left > 0.0 { s.left -= DT; to = to.max(s.top); }
    if to > s.v { s.v += (to - s.v) * 0.02; } else { s.v += (to - s.v) * (DT * 11.0 / p[2].max(0.01) * (0.5 + 1.5 * s.v)).min(1.0); }
    // The filter closes over nine octaves, and what would still leak through at the end fades out.
    let f = warp((p[1] * ((s.v.sqrt() - 1.0) * 9.0).exp2()).clamp(5.0, 20000.0)); let k = 1.6 - 1.45 * p[4].clamp(0.0, 1.0); let x = i[0].or(0.0); let kind = p[0] as i32; let a = if kind == 2 { (s.v * 200.0).min(1.0) } else { s.v };
    for c in 0..2 { let y = s.z[c].run(x[c], f, k)[0]; o[0][c] = if kind == 1 { x[c] } else { y } * a; } o[1] = [s.v; 2];
});
#[derive(Default)] pub struct Morph { z: [Two; 2] }
dsp!(Morph, |s, n, p, i, o| {
    // shape, cutoff, resonance, depth, follow
    let g = warp((p[1] * (i[1].mono(0.0) * p[3] + n.note.pitch * p[4]).clamp(-12.0, 12.0).exp2()).clamp(5.0, 20000.0)); let k = 1.42 - 1.36 * p[2].clamp(0.0, 1.0); let x = i[0].or(0.0);
    let at = (p[0] + i[2].mono(0.0) * 3.0).clamp(0.0, 3.0); let j = (at as usize).min(2); let t = at - j as f32;
    // A sharp peak is loud, so the whole filter steps back as it grows.
    let less = (k / 1.42).sqrt();
    for c in 0..2 { let [lo, band, hi] = s.z[c].run(x[c] * less, g, k); let y = [lo, band, hi, lo + hi]; o[0][c] = y[j] + (y[j + 1] - y[j]) * t; }
});
#[derive(Default)] pub struct AutoWah { env: f32, open: f32, z: [Two; 2] }
dsp!(AutoWah, |s, n, p, i, o| {
    // kind, sensitivity, closed at, opens by, peak, attack, release, mix
    let x = i[0].or(0.0); let ear = i[1].or(0.0); let ear = if i[1].on { ear } else { x }; let a = ear[0].abs().max(ear[1].abs()).min(1e3);
    s.env += (a - s.env) * ease(if a > s.env { p[5] } else { p[6] }) + TINY; s.open += (soft(s.env * 1.5 * gain(p[1])) - s.open) * 0.004 + TINY;
    let g = warp((p[2] * (p[3] * s.open).clamp(-12.0, 12.0).exp2()).clamp(20.0, 18000.0)); let k = 1.42 - 1.34 * p[4].clamp(0.0, 1.0); let less = (k / 1.42).sqrt(); let m = p[7].clamp(0.0, 1.0);
    for c in 0..2 { let [lo, band, _] = s.z[c].run(x[c], g, k); let y = less * if p[0] > 0.5 { band * 1.4 } else { lo }; o[0][c] = x[c] + (y - x[c]) * m; } o[1] = [s.open; 2];
});
#[derive(Default)] pub struct BandSplit { z: [[Two; 7]; 2] }
dsp!(BandSplit, |s, n, p, i, o| {
    // two borders. Steep on both sides. The lows also take the turn that the upper border gives the rest, or the bands would cancel where they meet.
    let (a, b) = (p[0].min(p[1]), p[0].max(p[1])); let (g, h) = (warp(a.max(10.0)), warp(b.max(10.0))); let x = i[0].or(0.0); const K: f32 = SQRT_2;
    for c in 0..2 { let z = &mut s.z[c]; let v = z[0].run(x[c], g, K); let lo = z[1].run(v[0], g, K)[0]; let up = z[2].run(v[2], g, K)[2]; let t = z[3].run(lo, h, K); let v = z[4].run(up, h, K); o[0][c] = lo - 2.0 * K * t[1]; o[1][c] = z[5].run(v[0], h, K)[0]; o[2][c] = z[6].run(v[2], h, K)[2]; }
});
#[derive(Default)] pub struct NoteComb { l: [Ring; 2], len: f32 }
dsp!(NoteComb, |s, n, p, i, o| {
    // partials, semitones, ring. A round trip of one wave adds up every partial; half a trip turned over adds up the odd ones.
    let f = hz(i[1].mono(n.note.pitch) + p[1] / 12.0).clamp(14.0, 10000.0); let odd = p[0] > 0.5; let to = RATE / f * if odd { 0.5 } else { 1.0 }; if s.len == 0.0 { s.len = to; } s.len += (to - s.len) * 0.01;
    let g = 0.001f32.powf(s.len * DT / p[2].max(0.001)).min(0.9998); let q = if odd { -1.0 } else { 1.0 }; let x = i[0].or(0.0);
    for c in 0..2 { let l = &mut s.l[c]; l.fit(4096); let back = l.read(s.len) * q; let w = (x[c] + g * back + TINY).clamp(-1e5, 1e5); l.write(w); let y = (1.0 - g) * 0.5 * (w + back); o[0][c] = y; o[1][c] = x[c] - y; }
});

pub fn defs() -> Vec<OpDef> {
    let fi = "Filters";
    vec![
        define("lowpass_gate_grid", fi, "Makes a sound louder and brighter together, then lets both die away like struck wood. Each gate plucks it, or wire an envelope into level.", &["in", "pluck", "level"], &["out", "level"]).menu("kind", "Closes", "both volume brightness").f("bright", "Brightness when open (Hz)", 6000.0, 100.0, 18000.0).f("decay", "Dies away in (s)", 0.8, 0.02, 10.0).f("hold", "Stays open while held", 0.0, 0.0, 1.0).f("reso", "Resonance", 0.15, 0.0, 1.0),
        define("morph_filter_grid", fi, "One filter that glides from keeping the lows, to a band, to the highs, to cutting a notch. Wire a slow wave into shape for a sound that never sits still.", &["in", "cutoff", "shape"], OUT1).f("shape", "Shape (0 low, 1 band, 2 high, 3 notch)", 0.5, 0.0, 3.0).f("cutoff", "Cutoff (Hz)", 900.0, 20.0, 18000.0).f("reso", "Resonance", 0.5, 0.0, 1.0).f("depth", "Cutoff depth (octaves)", 3.0, -8.0, 8.0).f("track", "Follow the note", 0.0, 0.0, 1.0),
        define("auto_wah_grid", fi, "A filter that opens when you play loud and closes when you play soft, for funky basses and guitars. Wire another sound into side to let that one move it.", &["in", "side"], &["out", "opening"]).menu("kind", "Type", "lowpass bandpass").f("sense", "Sensitivity (dB)", 0.0, -24.0, 36.0).f("cutoff", "Closed at (Hz)", 220.0, 20.0, 8000.0).f("range", "Opens by (octaves)", 4.0, -8.0, 8.0).f("reso", "Resonance", 0.65, 0.0, 1.0).f("attack", "Opens in (s)", 0.02, 0.001, 1.0).f("release", "Closes in (s)", 0.35, 0.01, 4.0).f("mix", "Mix", 1.0, 0.0, 1.0),
        define("band_split_grid", fi, "Splits a sound into lows, middle and highs, so that each can go through its own effects. Added together again they sound like the original.", &["in"], &["low", "middle", "high"]).f("low", "Lows end at (Hz)", 250.0, 20.0, 18000.0).f("high", "Highs start at (Hz)", 2500.0, 20.0, 18000.0),
        define("note_comb_grid", fi, "Keeps only what belongs to a note and its overtones, so that hiss or drums start to sing the melody. The second output is everything else, which also takes a hum out of a recording.", &["in", "pitch"], &["note", "rest"]).menu("partials", "Keeps", "all-overtones odd-overtones").f("semis", "Semitones", 0.0, -48.0, 48.0).f("ring", "Rings for (s, longer is purer)", 0.6, 0.005, 10.0),
    ]
}
