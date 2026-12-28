//! Which part is heard when, and where.
use super::*;
use std::f32::consts::{PI, TAU};

/// The shortest fade in seconds: short enough for a gate, long enough not to click.
const QUICK: f64 = 0.001;
/// Reads bars such as "1-8 17-32 40 48-", counted from 1 with the last one included. Gives starts and ends counted from 0; what touches becomes one.
pub fn bars(s: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut v = vec![];
    for w in s.split([' ', ',', ';', '\n', '\t']).filter(|w| !w.is_empty()) {
        let bad = || format!("\"{w}\" is no range of bars; write 1-8, a single bar such as 5, or 9- for from there on"); let num = |x: &str| x.parse::<u32>().ok().filter(|x| *x > 0).map(|x| x as f64).ok_or_else(bad);
        let (a, b) = match w.split_once(['-', '–']) { None => { let a = num(w)?; (a, a) } Some((a, "")) => (num(a)?, f64::INFINITY), Some((a, b)) => (num(a)?, num(b)?) };
        if b < a { return Err(format!("\"{w}\" ends before it starts")); } v.push((a - 1.0, b));
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0)); let mut o: Vec<(f64, f64)> = vec![]; for (a, b) in v { match o.last_mut() { Some(l) if a <= l.1 => l.1 = l.1.max(b), _ => o.push((a, b)) } } Ok(o)
}
#[derive(Default)] pub struct Sections { parts: [Vec<(f64, f64)>; 3] }
impl Dsp for Sections {
    fn text(&mut self, k: usize, s: &str) -> Result<(), String> { let v = bars(s)?; if let Some(p) = self.parts.get_mut(k) { *p = v; } Ok(()) }
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // three texts, fade in, fade out, beats in a bar, loop. All in bars, worked out from the song position alone.
        let per = p[5].max(1.0) as f64; let t = n.beat / per; let quick = QUICK / (n.beats * per).max(1e-6); let (fi, fo) = (p[3].max(0.0) as f64, p[4].max(0.0) as f64);
        // A hard start is over right on the bar, so that the first beat is heard whole.
        let lead = (quick - fi).max(0.0); let (up, down) = (fi.max(quick), fo.max(quick)); let len = if p[6] >= 1.0 { p[6] as f64 } else { f64::INFINITY }; let lap = if len.is_finite() { (t / len).floor() } else { 0.0 }; let u = if lap > 0.0 { t - lap * len } else { t };
        for (k, part) in self.parts.iter().enumerate() {
            let level = |t: f64| { let mut g = 0.0f32; let from = part.partition_point(|r| r.1 + down < t); for &(a, b) in &part[from..] { if t < a - lead || a >= len { break; }
                // A part that starts with the song and is on when it starts over goes straight on.
                let on = a == 0.0 && lap > 0.0 && part.last().is_some_and(|l| l.1 >= len); g = g.max(if on { 1.0 } else { smooth(((t - a + lead) / up) as f32) } * smooth((1.0 - (t - b.min(len)) / down) as f32)); } g };
            let mut g = level(u); if len.is_finite() { if lap > 0.0 && u < down { g = g.max(level(u + len)); } if len - u < lead { g = g.max(level(u - len)); } }
            let x = i[k].or(1.0); o[k] = both(|c| x[c] * g);
        }
    }
}

/// Each scene is a set of inputs, one bit for each.
#[derive(Default)] pub struct Scenes { list: Vec<u8> }
impl Dsp for Scenes {
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> {
        let v = s.split([' ', ',', ';', '\n', '\t']).filter(|w| !w.is_empty()).map(|w| w.chars().try_fold(0u8, |m, c| match c { '0' | '-' => Some(m), '1'..='6' => Some(m | 1 << (c as u8 - b'1')), _ => None }).ok_or_else(|| format!("\"{w}\" is no scene; write the numbers of the inputs together, such as 134"))).collect::<Result<Vec<_>, _>>()?;
        if v.is_empty() { return Err("write at least one scene, such as 1 12 123".into()); } self.list = v; Ok(())
    }
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // scenes, bars, fade, beats in a bar, repeat, level
        let count = self.list.len() as i64; if count == 0 { return; } let per = p[3].max(1.0) as f64; let len = p[1].max(0.01) as f64; let t = (n.beat / per).max(0.0) / len; let last = p[4] <= 0.5; let k = t.floor() as i64; let k = if last { k.min(count - 1) } else { k };
        let fade = (p[2] as f64 / len).clamp((QUICK * 3.0 / (n.beats * per * len).max(1e-6)).min(1.0), 1.0); let f = smooth(((t - k as f64) / fade).min(1.0) as f32);
        let now = self.list[(k % count) as usize]; let was = if k > 0 { self.list[((k - 1) % count) as usize] } else { now }; let mut y = [0.0; 2];
        for (c, x) in i.iter().enumerate().filter(|(_, x)| x.on) { let b = |m: u8| (m >> c & 1) as f32; let g = (b(was) + (b(now) - b(was)) * f) * p[5]; y[0] += x.v[0] * g; y[1] += x.v[1] * g; }
        o[0] = y; o[1] = [(k % count + 1) as f32; 2];
    }
}

/// Follows its point within a few milliseconds, so that a jump does not click.
#[derive(Default)] pub struct Corners { at: Option<St> }
dsp!(Corners, |s, n, p, i, o| {
    let to: St = both(|k| (p[k] + i[4 + k].mono(0.0) * p[2]).clamp(0.0, 1.0)); let at = s.at.get_or_insert(to); let c = ease(0.01); for k in 0..2 { at[k] += (to[k] - at[k]) * c; }
    // Loudness stays the same on the way: the squares of the four levels add up to 1.
    let ((x1, x0), (y1, y0)) = ((at[0] * PI * 0.5).sin_cos(), (at[1] * PI * 0.5).sin_cos()); let g = [x0 * y0, x1 * y0, x0 * y1, x1 * y1]; o[0] = both(|k| (0..4).map(|c| i[c].v[k] * g[c]).sum());
});

#[derive(Default)] pub struct StepSwitch { k: Option<usize>, back: bool, g: [f32; 5], e: Edge, r: Rand }
dsp!(StepSwitch, |s, n, p, i, o| {
    // order, rate, fade
    let t = n.beat / beats(p[1] as i32 + 1); let hit = s.e.up(i[0].mono(((t - t.floor()) < 0.5) as u8 as f32)); let on = |k: usize| i[k + 1].on; let count = (0..5).filter(|k| on(*k)).count(); if count == 0 { *s = Default::default(); return; }
    // The first gate plays the first input, which is also there before it.
    let first = s.k.is_none(); let mut k = s.k.unwrap_or(5); if first && !hit { k = (0..5).find(|k| on(*k)).unwrap_or(0); }
    else if hit || !on(k.min(4)) {
        let next = |k: usize| (1..=5).map(|d| (k + d) % 5).find(|k| on(*k)).unwrap_or(0); let up = (k + 1..5).find(|k| on(*k)); let down = (0..k.min(5)).rev().find(|k| on(*k));
        k = if first { next(4) } else { match p[0] as i32 { 0 => next(k), 1 => { if s.back && down.is_none() { s.back = false; } else if !s.back && up.is_none() { s.back = true; } if s.back { down } else { up }.unwrap_or(k) } _ => { let mut q = k; for _ in 0..(s.r.next(n.seed) * (count.max(2) - 1) as f32) as usize + 1 { q = next(q); } q } } };
    }
    if first && !hit { s.g[k] = 1.0; } else { s.k = Some(k); if first { s.g = [0.0; 5]; s.g[k] = 1.0; } }
    let step = DT / p[2].max(0.001); let mut y = [0.0; 2]; for c in 0..5 { let to = (c == k) as u8 as f32; s.g[c] += (to - s.g[c]).clamp(-step, step); if s.g[c] > 0.0 { for (y, x) in y.iter_mut().zip(i[c + 1].v) { *y += x * s.g[c]; } } } o[0] = y; o[1] = [k as f32 + 1.0; 2];
});

#[derive(Default)] pub struct AutoPan { t: f64, z: St }
dsp!(AutoPan, |s, n, p, i, o| {
    // sync, hertz, width, behind, phase, turn
    let len = beats(p[0] as i32); let t = if len > 0.0 { n.beat / len } else { let t = s.t; s.t = (t + (p[1].max(0.0) * i[1].mono(0.0).clamp(-8.0, 8.0).exp2() * DT) as f64).fract(); t };
    let (side, front) = (((t + p[4] as f64).rem_euclid(1.0) as f32) * TAU).sin_cos(); let side = side * p[2].clamp(0.0, 1.0) * if p[5] > 0.5 { -1.0 } else { 1.0 }; let far = (0.5 - 0.5 * front) * p[3].clamp(0.0, 1.0);
    // At the edge both sides of the sound come from there, or half of it would get lost.
    let x = i[0].or(0.0); let mid = (x[0] + x[1]) * 0.5; let wide = (x[0] - x[1]) * 0.5 * (1.0 - side.abs()); let (r, l) = ((side + 1.0) * PI * 0.25).sin_cos(); let g = std::f32::consts::SQRT_2 * (1.0 - 0.45 * far); let v = [(mid + wide) * l * g, (mid - wide) * r * g];
    let c = 1.0 - (-TAU * 9000.0 * (-3.6 * far).exp2() * DT).exp(); for k in 0..2 { s.z[k] = calm(s.z[k] + (v[k] - s.z[k]) * c); } let dark = (far * 3.0).min(1.0); o[0] = both(|k| v[k] + (s.z[k] - v[k]) * dark);
});
