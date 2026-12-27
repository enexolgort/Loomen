//! Envelopes, slow waves, and modules that listen to loudness.
use super::*;
use std::f32::consts::TAU;

/// A move from wherever the value is now to a target, in a fixed time. Starting again never jumps.
#[derive(Default)] struct Move { a: f32, t: f64, v: f32 }
impl Move {
    fn start(&mut self) { self.a = self.v; self.t = 0.0; }
    /// One sample on the way. True once it has arrived.
    fn go(&mut self, to: f32, sec: f32, curve: f32) -> bool { self.t = (self.t + DT as f64 / sec.max(0.0005) as f64).min(1.0); self.v = self.a + (to - self.a) * bend(self.t as f32, curve); self.t >= 1.0 }
}
/// Hides a jump: what is missing right after it fades out within a few milliseconds.
#[derive(Default)] struct Soft { off: f32, last: f32 }
impl Soft { fn run(&mut self, x: f32, jump: bool) -> f32 { if jump { self.off = self.last - x; } let y = x + self.off; self.off *= 0.98; if self.off.abs() < 1e-6 { self.off = 0.0; } self.last = y; y } }
/// A short gate that marks the end of something.
#[derive(Default)] struct Ping(u32);
impl Ping { fn run(&mut self, fire: bool) -> St { if fire { self.0 = 480; } let on = self.0 > 0; self.0 = self.0.saturating_sub(1); [on as u8 as f32; 2] } }
fn touch(n: &Now, k: f32) -> f32 { 1.0 - k + k * n.note.vel }

#[derive(Default)] pub struct AttackRelease { m: Move, on: bool }
dsp!(AttackRelease, |s, n, p, i, o| {
    // attack, release, curve, touch
    let on = i[0].mono(n.note.gate) > 0.5; if on != s.on { s.on = on; s.m.start(); }
    if on { s.m.go(1.0, p[0], p[2]); } else { s.m.go(0.0, p[1], p[2]); } o[0] = [s.m.v * touch(n, p[3]); 2];
});
#[derive(Default)] pub struct AttackHold { m: Move, e: Edge, stage: u8 }
dsp!(AttackHold, |s, n, p, i, o| {
    // attack, hold, decay, curve, touch
    if s.e.up(i[0].mono(n.note.gate)) { s.stage = 1; s.m.start(); }
    let next = match s.stage { 1 => s.m.go(1.0, p[0], p[3]), 2 => { s.m.t += DT as f64; s.m.t >= p[1] as f64 } 3 => s.m.go(0.0, p[2], p[3]), _ => false };
    if next { s.stage = (s.stage + 1) % 4; s.m.start(); } o[0] = [s.m.v * touch(n, p[4]); 2];
});
/// Stages: 0 resting, 1 delay, 2 attack, 3 hold, 4 decay, 5 sustain, 6 release.
#[derive(Default)] pub struct LongEnv { m: Move, on: bool, stage: u8, end: Ping }
dsp!(LongEnv, |s, n, p, i, o| {
    // delay, attack, hold, decay, sustain, release, rise curve, fall curve, loop, touch
    let on = i[0].mono(n.note.gate) > 0.5; if on != s.on { s.on = on; s.m.start(); s.stage = if on { 1 } else { 6 }; }
    let sus = p[4].clamp(0.0, 1.0); let mut end = false;
    match s.stage {
        // A tail of the last note goes on fading while the new one waits.
        1 => { s.m.t += DT as f64; s.m.v -= s.m.v * ease(p[5]); if s.m.t >= p[0] as f64 { s.m.start(); s.stage = 2; } }
        2 => if s.m.go(1.0, p[1], p[6]) { s.m.start(); s.stage = 3; },
        3 => { s.m.t += DT as f64; if s.m.t >= p[2] as f64 { s.m.start(); s.stage = 4; } }
        4 => if s.m.go(sus, p[3], p[7]) { s.m.start(); s.stage = if p[8] > 0.5 { end = true; 2 } else { 5 }; },
        5 => s.m.v += (sus - s.m.v) * 0.01,
        6 => if s.m.go(0.0, p[5], p[7]) { s.stage = 0; end = true; },
        _ => {}
    }
    o[0] = [s.m.v * touch(n, p[9]); 2]; o[1] = s.end.run(end);
});

/// Reads points such as "0:0 0.1:1 2:0": a time and a level each.
pub fn points(s: &str) -> Result<Vec<(f32, f32)>, String> {
    let mut v: Vec<(f32, f32)> = vec![];
    for w in s.split([' ', ',', ';', '\n']).filter(|w| !w.is_empty()) {
        let num = |x: &str| x.parse::<f32>().ok().filter(|x| x.is_finite());
        let (t, y) = w.split_once(':').and_then(|(t, y)| Some((num(t)?, num(y)?))).ok_or_else(|| format!("\"{w}\" is not a point; write time:level, such as 0.1:1"))?;
        if t < v.last().map_or(0.0, |l| l.0) { return Err(format!("\"{w}\" goes back in time")); } v.push((t.min(3600.0), y.clamp(-1.0, 1.0)));
    }
    if v.is_empty() { Err("write at least one point, such as 0:0 0.1:1 2:0".into()) } else { Ok(v) }
}
#[derive(Default)] pub struct Segments { pts: Vec<(f32, f32)>, k: usize, pos: f64, ran: bool, done: bool, e: Edge, soft: Soft, end: Ping }
impl Dsp for Segments {
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.pts = points(s)?; self.k = 0; Ok(()) }
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // points, unit, curve, loop, first, last
        let s = self; let g = i[0].mono(n.note.gate); let mut jump = s.e.up(g); if jump { s.pos = 0.0; s.k = 0; s.ran = true; s.done = false; }
        let Some(&end) = s.pts.last() else { return }; let mut fire = false;
        if s.ran && !jump {
            let (was, step) = (s.pos, if p[1] > 0.5 { DT as f64 / n.beats.max(1e-3) } else { DT as f64 }); s.pos = (s.pos + step).min(end.0 as f64);
            if p[3] > 0.5 && g > 0.5 {
                let at = |x: f32| s.pts[(x.max(1.0) as usize).min(s.pts.len()) - 1].0 as f64; let (a, b) = (at(p[4].min(p[5])), at(p[4].max(p[5])));
                // The loop holds back only what has not passed it yet.
                if was <= b && s.pos >= b { if b - a < 0.001 { s.pos = b; } else { s.pos = a + (s.pos - b).min(b - a); s.k = 0; jump = true; } }
            }
            if s.pos >= end.0 as f64 && !s.done && !(p[3] > 0.5 && g > 0.5) { s.done = true; fire = true; }
        }
        while s.k + 1 < s.pts.len() && s.pts[s.k + 1].0 as f64 <= s.pos { s.k += 1; }
        let a = s.pts[s.k]; let y = if !s.ran { 0.0 } else if let Some(b) = s.pts.get(s.k + 1) && s.pos >= a.0 as f64 { a.1 + (b.1 - a.1) * bend(((s.pos - a.0 as f64) / (b.0 - a.0).max(1e-9) as f64) as f32, p[2]) } else { a.1 };
        o[0] = [s.soft.run(y, jump); 2]; o[1] = s.end.run(fire);
    }
}
#[derive(Default)] pub struct Fade { t: f64 }
dsp!(Fade, |s, n, p, i, o| {
    // shape, fade in, fade out
    let on = i[1].mono(n.note.gate) > 0.5; let d = DT as f64 / (if on { p[1] } else { p[2] }).max(0.002) as f64; s.t = (if on { s.t + d } else { s.t - d }).clamp(0.0, 1.0);
    let t = s.t as f32; let g = if p[0] < 0.5 { t * t * (3.0 - 2.0 * t) } else { t }; let x = i[0].or(1.0); o[0] = both(|k| x[k] * g); o[1] = [g; 2];
});

/// One cycle of a wave that melts from sine over triangle and saw into square as `m` goes from 0 to 3.
fn wave(f: f32, m: f32) -> f32 {
    let one = |k: i32| match k { 0 => (f * TAU).sin(), 1 => 1.0 - 4.0 * ((f + 0.25).fract() - 0.5).abs(), 2 => 2.0 * f - 1.0, _ => if f < 0.5 { 1.0 } else { -1.0 } };
    let m = m.clamp(0.0, 3.0); let k = m as i32; let b = m - k as f32; let a = one(k); if b > 0.0 { a + (one(k + 1) - a) * b } else { a }
}
#[derive(Default)] pub struct ShapeLfo { t: f64, at: f64, age: f64, e: Edge }
dsp!(ShapeLfo, |s, n, p, i, o| {
    // sync, hertz, shape, skew, phase, fade in, depth, two-sided
    let len = beats(p[0] as i32); if s.e.up(i[0].mono(n.note.gate)) { s.age = 0.0; if i[0].on { s.t = 0.0; s.at = n.beat; } }
    let t = if len > 0.0 { (n.beat - s.at) / len } else { let t = s.t; s.t = (t + (p[1] * i[1].mono(0.0).clamp(-8.0, 8.0).exp2() * DT) as f64).fract(); t };
    s.age += DT as f64; let up = if p[5] > 0.001 { (s.age / p[5] as f64).min(1.0) as f32 } else { 1.0 };
    let mid = 0.5 + p[3].clamp(-1.0, 1.0) * 0.49; let m = p[2] + i[2].mono(0.0) * 3.0;
    let y = |q: f64| { let f = (t + p[4] as f64 + q).rem_euclid(1.0) as f32; wave(if f < mid { 0.5 * f / mid } else { (0.5 + 0.5 * (f - mid) / (1.0 - mid)).min(0.999_999) }, m) };
    let set = |y: f32| [(if p[7] > 0.5 { y } else { y * 0.5 + 0.5 }) * up * p[6]; 2]; let a = y(0.0); o[0] = set(a); o[1] = set(-a); o[2] = set(y(0.25));
});
#[derive(Default)] pub struct Wobble { at: f64, k: Option<i32>, e: Edge, soft: Soft }
dsp!(Wobble, |s, n, p, i, o| {
    // slowest, fastest, pick, shape, depth, two-sided
    let (a, b) = (p[0] + 1.0, p[1] + 1.0); let u = (p[2] + i[0].mono(0.0)).clamp(0.0, 1.0); let x = a + (b - a) * u;
    // The rate has to move a little further than half way before it changes, so that it never flutters.
    let k = match s.k { Some(k) if (x - k as f32).abs() < 0.6 => k, _ => x.round() as i32 }; let mut jump = s.k.is_some_and(|o| o != k); s.k = Some(k);
    if s.e.up(i[1].mono(0.0)) { s.at = n.beat; jump = true; }
    let y = wave(((n.beat - s.at) / beats(k)).rem_euclid(1.0) as f32, p[3]); let y = if p[5] > 0.5 { y } else { 0.5 + 0.5 * y }; o[0] = [s.soft.run(y * p[4], jump); 2];
});

#[derive(Default)] pub struct Peak { v: St, left: St }
dsp!(Peak, |s, n, p, i, o| { let x = i[0].or(0.0); for k in 0..2 { let a = x[k].abs(); if a >= s.v[k] { s.v[k] = a; s.left[k] = p[0]; } else if s.left[k] > 0.0 { s.left[k] -= DT; } else { s.v[k] += (a - s.v[k]) * ease(p[1]); } } o[0] = both(|k| s.v[k] * p[2]); });
#[derive(Default)] pub struct Transient { fast: f32, slow: f32, age: f32, ready: bool, hit: f32 }
dsp!(Transient, |s, n, p, i, o| {
    // sensitivity, quietest, gate length, shortest gap
    let x = i[0].or(0.0); let a = x[0].abs().max(x[1].abs()); if a > s.fast { s.fast = a; } else { s.fast += (a - s.fast) * ease(0.15); }
    if !s.ready { s.ready = true; s.age = 1e3; } s.age = (s.age + DT).min(1e3);
    if s.age > p[3].max(0.005) && s.fast > p[1] && s.fast > s.slow * (3.5 - 2.3 * p[0].clamp(0.0, 1.0)) { s.age = 0.0; s.hit = 0.0; }
    // During the gap the slow level climbs with the hit, so that one hit counts once.
    if s.age < p[3].max(0.005) { s.slow = s.slow.max(s.fast); } else { s.slow += (s.fast - s.slow) * ease(0.2); }
    if s.age < 0.01 { s.hit = s.hit.max(a); } o[0] = [(s.age < p[2]) as u8 as f32; 2]; o[1] = [s.hit; 2];
});
