//! Phase signals, which run from 0 to 1 once per cycle, and shapes read with them.
use super::*;
use std::f32::consts::{PI, TAU};

/// Folds any number into 0..1. The end of a cycle is already the start of the next one.
fn wrap(x: f32) -> f32 { let y = x - x.floor(); if y < 1.0 { y } else { 0.0 } }
/// The shortest way round from one phase to another.
fn turn(a: f32, b: f32) -> f32 { let d = b - a; d - d.round() }
/// Takes the corner off a jump of height `h` that happens where `t` wraps.
fn soft(t: f32, d: f32, h: f32) -> f32 { 0.5 * h * blep(t, d.min(0.5)) }
/// The phase of the project tempo when `len` quarter notes make a cycle.
fn tempo(n: &Now, len: f64) -> f32 { wrap((n.beat / len).rem_euclid(1.0) as f32) }

/// The phase a module reads, and how far it moves per sample. Without a wire it runs in tempo.
#[derive(Default)] struct Phase { last: St, step: St, d: St, begun: bool }
impl Phase {
    /// `sync` is a choice of the cycle menu. The smaller of two steps counts, so that a restart does not pass for speed.
    fn go(&mut self, i: In, n: &Now, sync: f32) -> St {
        if !i.on { let len = beats(sync as i32 + 1); let t = tempo(n, len); self.d = [(DT as f64 / (n.beats * len)) as f32; 2]; self.step = self.d; self.last = [t; 2]; self.begun = true; return self.last; }
        let t = i.v.map(wrap); if !self.begun { self.begun = true; self.last = t; }
        for k in 0..2 { let d = turn(self.last[k], t[k]).abs(); self.d[k] = d.min(self.step[k]); self.step[k] = d; } self.last = t; t
    }
    /// Works out a value from phase and step, only once when both sides are the same.
    fn read(&self, f: impl Fn(usize, f32, f32) -> f32) -> St { let a = f(0, self.last[0], self.d[0]); [a, if self.last[0] == self.last[1] && self.d[0] == self.d[1] { a } else { f(1, self.last[1], self.d[1]) }] }
}
/// Which of `n` steps a phase is in, and how far into it. A hair of slack keeps k/n in step k.
fn part(t: f32, n: usize) -> (usize, f32) { let x = t * n as f32; let k = ((x + 1e-4) as usize).min(n - 1); (k, (x - k as f32).clamp(0.0, 1.0)) }
/// A bend that keeps both ends in place: above zero it starts fast, below zero slowly.
fn bend(t: f32, a: f32) -> f32 { t / (t + (1.0 - t) * (-5.0 * a.clamp(-1.0, 1.0)).exp2()) }

// ----- makers -----
#[derive(Default)] pub struct Phasor { t: f32, e: Edge }
dsp!(Phasor, |s, n, p, i, o| {
    // ratio, semitones, cents, start, bend depth, restart with notes
    if s.e.up(i[2].mono(if p[5] > 0.5 { n.note.gate } else { 0.0 })) { s.t = 0.0; }
    let d = (hz(i[0].mono(n.note.pitch) + (p[1] + p[2] * 0.01) / 12.0) * p[0].max(0.0) * DT).min(0.49); let b = i[1].or(0.0); let t = s.t + p[3];
    o[0] = both(|k| wrap(t + b[k] * p[4])); s.t = wrap(s.t + d);
});
#[derive(Default)] pub struct Transport { from: f64, e: Edge }
dsp!(Transport, |s, n, p, i, o| {
    // sync, times, offset, depth
    if s.e.up(i[1].mono(0.0)) { s.from = n.beat; }
    let t = tempo(&Now { beat: n.beat - s.from, ..*n }, beats(p[0] as i32 + 1) * p[1].max(1.0) as f64); let m = i[0].or(0.0); o[0] = both(|k| wrap(t + p[2] + m[k] * p[3]));
});
#[derive(Default)] pub struct Counter { ph: Phase, k: i64, begun: bool, e: Edge }
dsp!(Counter, |s, n, p, i, o| {
    // parts, sync
    let old = s.ph.last[0]; let t = s.ph.go(i[0], n, p[1])[0]; let parts = p[0].clamp(1.0, 64.0);
    // Running backwards over the start counts down.
    if s.begun { if t - old < -0.5 { s.k += 1; } else if t - old > 0.5 { s.k -= 1; } } s.begun = true; if s.e.up(i[1].mono(0.0)) { s.k = 0; }
    s.k = s.k.rem_euclid(parts as i64); let k = s.k as f32; o[0] = [k / parts; 2]; o[1] = [wrap((k + t) / parts); 2]; o[2] = [(t < 0.5) as u8 as f32; 2];
});

// ----- benders -----
#[derive(Default)] pub struct Bend { ph: Phase }
dsp!(Bend, |s, n, p, i, o| { let t = s.ph.go(i[0], n, p[2]); let m = i[1].or(0.0); o[0] = both(|k| wrap(bend(t[k], p[0] + m[k] * p[1]))); });
#[derive(Default)] pub struct Pinch { ph: Phase }
dsp!(Pinch, |s, n, p, i, o| { let t = s.ph.go(i[0], n, p[2]); let m = i[1].or(0.0); o[0] = both(|k| { let u = t[k] * 2.0 - 1.0; wrap(0.5 + 0.5 * bend(u.abs(), -p[0] - m[k] * p[1]).copysign(u)) }); });
#[derive(Default)] pub struct Skew { ph: Phase }
dsp!(Skew, |s, n, p, i, o| { let t = s.ph.go(i[0], n, p[2]); let m = i[1].or(0.0); o[0] = both(|k| { let c = (p[0] + m[k] * p[1]).clamp(0.01, 0.99); wrap(if t[k] < c { 0.5 * t[k] / c } else { 0.5 + 0.5 * (t[k] - c) / (1.0 - c) }) }); });
#[derive(Default)] pub struct Split { ph: Phase }
dsp!(Split, |s, n, p, i, o| { let t = s.ph.go(i[0], n, p[1]); let c = p[0].clamp(0.01, 0.99); o[0] = both(|k| if t[k] < c { wrap(t[k] / c) } else { 0.0 }); o[1] = both(|k| if t[k] < c { 0.0 } else { wrap((t[k] - c) / (1.0 - c)) }); o[2] = both(|k| (t[k] >= c) as u8 as f32); });
#[derive(Default)] pub struct Times { ph: Phase, v: Option<St> }
dsp!(Times, |s, n, p, i, o| {
    // ratio, depth, keep running, sync
    let old = s.ph.last; let t = s.ph.go(i[0], n, p[3]); let m = i[1].or(0.0); let r = both(|k| (p[0] + m[k] * p[1]).clamp(-64.0, 64.0));
    // Adding up the movement leaves no jump where the incoming phase wraps.
    if p[2] > 0.5 { let v = match s.v { Some(v) => both(|k| wrap(v[k] + turn(old[k], t[k]) * r[k])), None => both(|k| wrap(t[k] * r[k])) }; s.v = Some(v); o[0] = v; } else { s.v = None; o[0] = both(|k| wrap(t[k] * r[k])); }
});
#[derive(Default)] pub struct Shift { ph: Phase }
dsp!(Shift, |s, n, p, i, o| { let t = s.ph.go(i[0], n, p[2]); let m = i[1].or(0.0); o[0] = both(|k| wrap(t[k] + p[0] + m[k] * p[1])); });
#[derive(Default)] pub struct Mirror { ph: Phase }
dsp!(Mirror, |s, n, p, i, o| {
    // It turns round a step before either end. Shapes with a jump at the end would otherwise start to round it off.
    s.ph.go(i[0], n, p[1]); let c = p[0].clamp(0.01, 0.99); o[0] = s.ph.read(|_, t, d| { let e = (1.01 * d / c.min(1.0 - c)).clamp(1e-6, 0.25); if t < c { t / c } else { (1.0 - t) / (1.0 - c) }.clamp(e, 1.0 - e) });
});
#[derive(Default)] pub struct Folded { ph: Phase }
dsp!(Folded, |s, n, p, i, o| { let x = if i[0].on { i[0].v } else { s.ph.go(i[0], n, p[2]) }; o[0] = both(|k| wrap(x[k] * p[0] + p[1])); });
#[derive(Default)] pub struct Resync { ph: Phase, off: St, last: f32, e: Edge }
dsp!(Resync, |s, n, p, i, o| {
    // reset by, start, sync
    let old = s.ph.last; let t = s.ph.go(i[0], n, p[2]); let x = i[1].mono(n.note.gate); let mut hit = s.e.up(x); let mut late = 0.0;
    // A phase wraps between two samples. How long ago that was carries over, which keeps the pitch clean.
    if p[0] < 0.5 && i[1].on { let fall = s.last - x; hit = fall > 0.5; if hit { let up = turn(wrap(s.last), wrap(x)); if up > 1e-6 { late = (wrap(x) / up).clamp(0.0, 1.0); } } } s.last = x;
    if hit { s.off = both(|k| t[k] - turn(old[k], t[k]).clamp(-s.ph.d[k], s.ph.d[k]) * late); } o[0] = both(|k| wrap(t[k] - s.off[k] + p[1]));
});
#[derive(Default)] pub struct Formant { ph: Phase, r: St }
dsp!(Formant, |s, n, p, i, o| {
    // ratio, depth, fixed, hertz, window, sync
    let t = s.ph.go(i[0], n, p[5]); let m = i[1].or(0.0);
    for k in 0..2 { let up = (m[k] * p[1]).clamp(-8.0, 8.0).exp2(); let to = if p[2] > 0.5 { p[3] * DT / s.ph.d[k].max(1e-7) } else { p[0] } * up; let to = to.clamp(1.0, 64.0); if s.r[k] == 0.0 { s.r[k] = to; } s.r[k] += (to - s.r[k]) * 0.01; }
    o[0] = both(|k| wrap(t[k] * s.r[k])); o[1] = s.ph.read(|_, t, d| match p[4] as i32 { 0 => 0.5 - 0.5 * (t * TAU).cos(), 1 => 1.0 - t + soft(t, d, 1.0), _ => 0.5 + 0.5 * (t * PI).cos() + soft(t, d, 1.0) });
});

// ----- readers -----
fn sided(y: f32, both: f32) -> f32 { if both > 0.5 { y } else { y * 0.5 + 0.5 } }
#[derive(Default)] pub struct Sine { ph: Phase }
dsp!(Sine, |s, n, p, i, o| { s.ph.go(i[0], n, p[3]); let m = i[1].or(0.0); let one = !i[1].on || m[0] == m[1]; let f = |k: usize, t: f32| sided(((t + p[0] + m[k] * p[1]) * TAU).sin(), p[2]); o[0] = if one { s.ph.read(|_, t, _| f(0, t)) } else { both(|k| f(k, s.ph.last[k])) }; });
#[derive(Default)] pub struct Triangle { ph: Phase }
dsp!(Triangle, |s, n, p, i, o| { s.ph.go(i[0], n, p[2]); o[0] = s.ph.read(|_, t, d| { let e = (2.0 * d).clamp(0.001, 0.5); let c = p[0].clamp(e, 1.0 - e); sided(2.0 * if t < c { t / c } else { (1.0 - t) / (1.0 - c) } - 1.0, p[1]) }); });
#[derive(Default)] pub struct Pulse { ph: Phase }
dsp!(Pulse, |s, n, p, i, o| { s.ph.go(i[0], n, p[3]); let m = i[1].or(0.0); let f = |k: usize, t: f32, d: f32| { let e = d.clamp(0.001, 0.5); let w = (p[0] + m[k] * p[1]).clamp(e, 1.0 - e); sided(if t < w { 1.0 } else { -1.0 } + soft(t, d, 2.0) - soft(wrap(t - w), d, 2.0), p[2]) }; o[0] = if m[0] == m[1] { s.ph.read(|_, t, d| f(0, t, d)) } else { both(|k| f(k, s.ph.last[k], s.ph.d[k])) }; });
#[derive(Default)] pub struct Window { ph: Phase }
dsp!(Window, |s, n, p, i, o| {
    // kind, sharpness, sync
    const G: f32 = 0.011_108_997; // the height of the bell at its edges
    s.ph.go(i[0], n, p[2]); let x = i[1].or(1.0); let sharp = p[1].clamp(0.1, 16.0);
    let w = s.ph.read(|_, t, d| {
        let (y, jump) = match p[0] as i32 {
            0 => (0.5 - 0.5 * (t * TAU).cos(), 0.0), 1 => { let u = (t - 0.5) * 6.0; (((-0.5 * u * u).exp() - G) / (1.0 - G), 0.0) } 2 => (1.0 - (t * 2.0 - 1.0).abs(), 0.0), 3 => ((t * PI).sin(), 0.0),
            4 => { let u = (t.min(1.0 - t) * 10.0).min(1.0); (u * u * (3.0 - 2.0 * u), 0.0) } 5 => (1.0 - t, 1.0), 6 => (t, -1.0), _ => (((-6.0 * t).exp() - 0.002_478_75) / 0.997_521_2, 1.0) };
        let y = y.clamp(0.0, 1.0); (if (sharp - 1.0).abs() < 1e-3 { y } else { y.powf(sharp) }) + soft(t, d, jump)
    }); o[0] = both(|k| x[k] * w[k]);
});
/// The value inside a step: it slides in from the step before during the first part of its time.
fn slide(was: f32, now: f32, u: f32, glide: f32) -> f32 { if u < glide { was + (now - was) * u / glide } else { now } }
#[derive(Default)] pub struct Values { ph: Phase }
dsp!(Values, |s, n, p, i, o| {
    // steps, glide, sync, then the values
    let t = s.ph.go(i[0], n, p[2]); let c = p[0].clamp(1.0, 16.0) as usize; let v = &p[3..19]; let g = p[1].clamp(0.0, 1.0);
    // As a sound, corners are rounded off. As a sequence, each value is exact from its first sample.
    o[0] = s.ph.read(|_, t, d| { let (k, u) = part(t, c); let (was, now, next) = (v[(k + c - 1) % c], v[k], v[(k + 1) % c]); let d = (d * c as f32).min(0.5); slide(was, now, u, g) + if g > d || d < 0.001 { 0.0 } else if u < 0.5 { soft(u, d, now - was) } else { soft(u, d, next - now) } });
    o[1] = [(part(t[0], c).1 < 0.5) as u8 as f32; 2];
});
/// A rhythm as text: x plays, X plays with an accent, a dot or dash rests. Spaces and bars are only for the eye.
fn rhythm(s: &str) -> Result<Vec<u8>, String> {
    let mut v = vec![]; for c in s.chars() { v.push(match c { 'X' => 2, 'x' | 'o' | '1' => 1, '.' | '-' | '_' | '0' => 0, ' ' | '|' | ',' => continue, _ => return Err(format!("\"{c}\" is not part of a pattern. Write x for a hit, X for a loud one and . for a rest.")) }); }
    if v.len() > 128 { return Err("A pattern has at most 128 steps.".into()); } Ok(v)
}
#[derive(Default)] pub struct Gates { ph: Phase, pat: Vec<u8> }
impl Dsp for Gates {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // pattern, steps, length, sync, then the switches
        let t = self.ph.go(i[0], n, p[3])[0]; let c = if self.pat.is_empty() { p[1].clamp(1.0, 16.0) as usize } else { self.pat.len() }; let (k, u) = part(t, c); let hit = if self.pat.is_empty() { (p[4 + k] > 0.5) as u8 } else { self.pat[k] };
        let on = p[2] >= 0.999 || u < p[2].max(0.01); o[0] = [(hit > 0 && on) as u8 as f32; 2]; o[1] = [(hit > 1 && on) as u8 as f32; 2]; o[2] = [wrap(u); 2];
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.pat.clear(); self.pat = rhythm(s)?; Ok(()) }
}
/// One step of a melody: its pitch, whether it sounds, and whether the next step holds it.
#[derive(Clone, Copy, Debug, PartialEq)] struct Tone { pitch: f32, on: bool, tied: bool }
/// A note name such as c4 (middle C), d#4 or gb3, or a number of semitones above middle C.
fn semis(s: &str) -> Option<f32> {
    if let Ok(x) = s.parse::<f32>() { return x.is_finite().then_some(x.clamp(-96.0, 84.0)); } let mut c = s.chars(); let mut x = match c.next()?.to_ascii_lowercase() { 'c' => 0, 'd' => 2, 'e' => 4, 'f' => 5, 'g' => 7, 'a' => 9, 'b' => 11, _ => return None };
    let mut rest = c.as_str(); while let Some(r) = rest.strip_prefix('#') { x += 1; rest = r; } while let Some(r) = rest.strip_prefix('b') { x -= 1; rest = r; } let oct = if rest.is_empty() { 4 } else { rest.parse::<i32>().ok().filter(|o| (-2..=10).contains(o))? }; Some((x + (oct - 4) * 12) as f32)
}
fn melody(s: &str) -> Result<Vec<Tone>, String> {
    let mut v: Vec<Tone> = vec![]; for w in s.split(|c: char| c.is_whitespace() || c == ',' || c == '|').filter(|w| !w.is_empty()) {
        let was = v.last().copied().unwrap_or(Tone { pitch: f32::NAN, on: false, tied: false });
        let t = match w { "." | "-" => Tone { on: false, ..was }, "_" => { if let Some(l) = v.last_mut() { l.tied = l.on; } was } _ => Tone { pitch: semis(w).ok_or_else(|| format!("\"{w}\" is not a note. Write semitones such as 0 3 7, names such as c4 d#4, a dot for a rest or _ to hold."))? / 12.0, on: true, tied: false } }; v.push(t);
    }
    if v.len() > 128 { return Err("A melody has at most 128 steps.".into()); }
    // Rests at the start wait at the pitch of the first note.
    let first = v.iter().find(|t| t.on).map_or(0.0, |t| t.pitch); for t in &mut v { if t.pitch.is_nan() { t.pitch = first; } } Ok(v)
}
#[derive(Default)] pub struct Pitches { ph: Phase, v: Vec<Tone> }
impl Dsp for Pitches {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // notes, length, glide, semitones, follow the key, sync
        let t = self.ph.go(i[0], n, p[5])[0]; let up = p[3] / 12.0 + if p[4] > 0.5 { n.note.pitch } else { 0.0 }; let c = self.v.len(); if c == 0 { o[0] = [up; 2]; return; }
        let (k, u) = part(t, c); let a = self.v[k]; let was = self.v[(k + c - 1) % c]; o[0] = [slide(was.pitch, a.pitch, u, p[2].clamp(0.0, 1.0)) + up; 2];
        o[1] = [(a.on && (a.tied || p[1] >= 0.999 || u < p[1].max(0.01))) as u8 as f32; 2]; o[2] = [wrap(u); 2];
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.v.clear(); self.v = melody(s)?; Ok(()) }
}
/// Points "position:value", sorted by position.
fn points(s: &str) -> Result<Vec<[f32; 2]>, String> {
    let mut v = vec![]; for w in s.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()) {
        let xy = w.split_once(':').and_then(|(a, b)| Some([a.parse::<f32>().ok()?, b.parse::<f32>().ok()?])).filter(|q| (0.0..=1.0).contains(&q[0]) && q[1].abs() <= 10.0); v.push(xy.ok_or_else(|| format!("\"{w}\" is not a point. Write position:value, with positions from 0 to 1, such as 0:0 0.3:1 1:0."))?);
    }
    if v.len() > 256 { return Err("A curve has at most 256 points.".into()); } v.sort_by(|a, b| a[0].total_cmp(&b[0])); Ok(v)
}
#[derive(Default)] pub struct Curve { ph: Phase, v: Vec<[f32; 2]>, jumps: Vec<[f32; 2]> }
impl Curve { fn at(&self, t: f32, smooth: bool) -> f32 { let v = &self.v; let k = v.partition_point(|q| q[0] <= t); if k == 0 { return v[0][1]; } if k == v.len() { return v[k - 1][1]; } let (a, b) = (v[k - 1], v[k]); let u = (t - a[0]) / (b[0] - a[0]).max(1e-9); a[1] + (b[1] - a[1]) * if smooth { u * u * (3.0 - 2.0 * u) } else { u } } }
impl Dsp for Curve {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // points, lines, level, sync
        self.ph.go(i[0], n, p[3]); if self.v.is_empty() { return; } o[0] = self.ph.read(|_, t, d| p[2] * (self.at(t, p[1] > 0.5) + self.jumps.iter().map(|j| soft(wrap(t - j[0]), d, j[1])).sum::<f32>()));
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> {
        self.v.clear(); self.jumps.clear(); self.v = points(s)?; let v = &self.v; let (Some(a), Some(b)) = (v.first(), v.last()) else { return Ok(()) };
        // Upright lines, and the way from the end back to the start.
        let mut j: Vec<[f32; 2]> = v.windows(2).filter(|w| w[1][0] - w[0][0] < 1e-6).map(|w| [w[0][0], w[1][1] - w[0][1]]).collect(); j.push([0.0, a[1] - b[1]]); j.retain(|j| j[1] != 0.0); self.jumps = j; Ok(())
    }
}
/// Sound kept in a table. A new recording replaces the old one from the start.
#[derive(Default)] pub struct Array { ph: Phase, b: Vec<St>, len: usize, w: usize, rec: bool, e: Edge }
const LONGEST: f32 = 4.0;
impl Array { fn at(&self, c: usize, x: f32) -> f32 { let k = (x as usize).min(self.len - 1); let a = self.b[k][c]; let b = self.b[(k + 1) % self.len][c]; a + (b - a) * (x - k as f32).clamp(0.0, 1.0) } }
dsp!(Array, |s, n, p, i, o| {
    // seconds, seam, sync
    let g = i[1].mono(n.note.gate); if s.e.up(g) { if s.b.is_empty() { s.b = vec![[0.0; 2]; (LONGEST * RATE) as usize]; } s.rec = true; s.w = 0; }
    if s.rec { if g > 0.5 && s.w < ((p[0] * RATE) as usize).clamp(1, s.b.len()) { s.b[s.w] = i[0].or(0.0); s.w += 1; s.len = s.len.max(s.w); } else { s.rec = false; s.len = s.w.max(1); } }
    s.ph.go(i[2], n, p[2]); if s.len == 0 { return; } let len = s.len as f32; let first = s.b[0];
    // Read faster than it was recorded, the table is averaged over each step so that it does not fold back.
    let same = i[2].on && s.ph.last[0] != s.ph.last[1]; let f = |c: usize, t: f32, d: f32| { let m = (d * len).ceil().clamp(1.0, 16.0); let y = if m < 2.0 { s.at(c, t * len) } else { (0..m as usize).map(|j| s.at(c, wrap(t + d * ((j as f32 + 0.5) / m - 0.5)) * len)).sum::<f32>() / m }; let e = p[1].clamp(0.0, 0.5); let q = 1.0 - t; if q < e { first[c] + (y - first[c]) * q / e } else { y } };
    let k = same as usize; o[0] = [f(0, s.ph.last[0], s.ph.d[0]), f(1, s.ph.last[k], s.ph.d[k])];
});

table! { "phasor_grid" Phasor false, "transport_grid" Transport false, "phase_counter_grid" Counter false,
    "phase_bend_grid" Bend false, "phase_pinch_grid" Pinch false, "phase_skew_grid" Skew false, "phase_split_grid" Split false, "phase_scale_grid" Times false, "phase_shift_grid" Shift false, "phase_mirror_grid" Mirror false, "phase_wrap_grid" Folded false, "phase_reset_grid" Resync false, "phase_formant_grid" Formant false,
    "phase_sine_grid" Sine false, "phase_triangle_grid" Triangle false, "phase_pulse_grid" Pulse false, "phase_window_grid" Window false, "phase_steps_grid" Values false, "phase_gates_grid" Gates false, "phase_pitches_grid" Pitches false, "phase_curve_grid" Curve false, "array_grid" Array false }

/// The cycle menu, with one of its choices as the default.
fn cycle(d: OpDef, name: &str, label: &str, first: &str) -> OpDef { let mut d = d.menu(name, label, &SYNC[5..]); if let Some(p) = d.params.last_mut().and_then(Arc::get_mut) { p.default = Value::Str(first.into()); } d }
pub fn defs() -> Vec<OpDef> {
    let m = |ty, help, ins, outs| define(ty, "Phase", help, ins, outs); let free = |d: OpDef| cycle(d, "sync", "Cycle without a wire", "1-bar"); let out: &[&str] = &["out"]; let ph: &[&str] = &["phase"];
    vec![
        m("phasor_grid", "A phase that runs once per wave of the played note. Wire it into shapes to build your own oscillator.", &["pitch", "bend", "restart"], ph).f("ratio", "Speed ratio", 1.0, 0.0, 16.0).f("semis", "Semitones", 0.0, -36.0, 36.0).f("cents", "Fine tune", 0.0, -100.0, 100.0).f("start", "Starts at", 0.0, 0.0, 1.0).f("depth", "Bend depth", 0.5, 0.0, 4.0).tog("notes", "Restart with each note", false),
        cycle(m("transport_grid", "A phase locked to the tempo of the project, for driving sequences and slow shapes.", &["shift", "restart"], ph), "sync", "One cycle lasts", "1-bar").int("times", "Times", 1, 1, 16).f("offset", "Starts at", 0.0, -1.0, 1.0).f("depth", "Shift depth", 1.0, -2.0, 2.0),
        cycle(m("phase_counter_grid", "Counts the cycles of a phase. It gives the number of the current part, one long phase over all parts, and a gate at the start of each.", &["phase", "restart"], &["part", "phase", "gate"]).int("parts", "Parts", 4, 1, 64), "sync", "Cycle without a wire", "1/4"),
        free(m("phase_bend_grid", "Makes a phase start fast and end slowly, or the other way round.", &["phase", "bend"], ph).f("curve", "Curve", 0.5, -1.0, 1.0).f("depth", "Bend depth", 1.0, -2.0, 2.0)),
        free(m("phase_pinch_grid", "Makes a phase linger in the middle of its cycle, or at the ends when the amount is below zero.", &["phase", "amount"], ph).f("amount", "Amount", 0.5, -1.0, 1.0).f("depth", "Amount depth", 1.0, -2.0, 2.0)),
        free(m("phase_skew_grid", "Moves the middle of a cycle earlier or later. A sine read with it turns bright, like a filter opening.", &["phase", "middle"], ph).f("middle", "Middle at", 0.25, 0.01, 0.99).f("depth", "Middle depth", 0.5, -1.0, 1.0)),
        free(m("phase_split_grid", "Cuts a cycle in two. Each part gets a full phase of its own and waits at zero during the other.", &["phase"], &["first", "second", "gate"]).f("at", "Cut at", 0.5, 0.01, 0.99)),
        free(m("phase_scale_grid", "Runs a phase several times faster or slower. Below zero it runs backwards.", &["phase", "ratio"], ph).f("ratio", "Ratio", 2.0, -16.0, 16.0).f("depth", "Ratio depth", 1.0, -16.0, 16.0).tog("run", "Run on across cycles", false)),
        free(m("phase_shift_grid", "Moves a phase forwards or back. Wire a sound into shift for bell-like tones.", &["phase", "shift"], ph).f("offset", "Shift", 0.25, -1.0, 1.0).f("depth", "Shift depth", 0.5, -4.0, 4.0)),
        free(m("phase_mirror_grid", "Runs up and then back down in each cycle, so that every shape is also heard in reverse.", &["phase"], ph).f("middle", "Turns at", 0.5, 0.01, 0.99)),
        free(m("phase_wrap_grid", "Turns any signal into a phase by folding it into the range from 0 to 1.", &["in"], ph).f("mul", "Multiply", 1.0, -8.0, 8.0).f("add", "Add", 0.0, -1.0, 1.0)),
        free(m("phase_reset_grid", "Starts a phase over each time another phase begins a cycle or a gate opens. This is the classic sync sound.", &["phase", "reset"], ph).menu("by", "Reset input is a", "phase gate").f("start", "Starts at", 0.0, 0.0, 1.0)),
        free(m("phase_formant_grid", "Runs faster inside each cycle, for vocal sweeps that keep their note. Multiply the shape by window to hide the restart.", &["phase", "sweep"], &["phase", "window"]).f("ratio", "Ratio", 3.0, 1.0, 32.0).f("depth", "Sweep depth (octaves)", 1.0, -5.0, 5.0).tog("fixed", "Same tone for all notes", false).f("hertz", "Tone (Hz)", 900.0, 50.0, 8000.0).menu("window", "Window", "bell fall round")),
        free(m("phase_sine_grid", "Reads a sine wave.", &["phase", "bend"], out).f("shift", "Shift", 0.0, 0.0, 1.0).f("depth", "Bend depth", 0.5, 0.0, 4.0).tog("both", "Swings below zero", true)),
        free(m("phase_triangle_grid", "Reads a triangle that starts low. Move its peak to lean it towards a saw.", &["phase"], out).f("peak", "Peak at", 0.5, 0.0, 1.0).tog("both", "Swings below zero", true)),
        free(m("phase_pulse_grid", "Reads a pulse that is high for the first part of the cycle.", &["phase", "width"], out).f("width", "Width", 0.5, 0.01, 0.99).f("depth", "Width depth", 0.25, -1.0, 1.0).tog("both", "Swings below zero", true)),
        free(m("phase_window_grid", "Fades a sound in and out once per cycle. With only a phase wired in, it gives the shape itself.", &["phase", "in"], out).menu("kind", "Shape", "hann gauss triangle half-sine flat fall rise decay").f("sharp", "Sharpness", 1.0, 0.25, 8.0)),
        (1..=16).fold(free(m("phase_steps_grid", "Up to sixteen values, one after the other in each cycle. Slow it is a sequence, fast it is a wave.", &["phase"], &["value", "gate"]).int("steps", "Steps", 8, 1, 16).f("glide", "Glide", 0.0, 0.0, 1.0)).page("Values"), |d, k| d.f(&format!("v{k}"), &format!("Value {k}"), [0.0, 0.5, 0.25, 0.75, 1.0, 0.75, 0.25, 0.5][(k - 1) % 8], -1.0, 1.0)),
        (1..=16).fold(free(m("phase_gates_grid", "A rhythm of up to sixteen switches, or a pattern such as x..x.x.. where a capital X also opens accent.", &["phase"], &["gate", "accent", "phase"]).str("pattern", "Pattern (replaces switches)", "").int("steps", "Steps", 16, 1, 16).f("length", "Gate length", 0.5, 0.01, 1.0)).page("Switches"), |d, k| d.tog(&format!("g{k}"), &format!("Step {k}"), matches!(k, 1 | 4 | 7 | 11 | 13))),
        free(m("phase_pitches_grid", "A melody written as text: semitones such as 0 3 7 12 or names such as c4 d#4 g4. A dot rests and _ holds.", &["phase"], &["pitch", "gate", "phase"]).str("notes", "Notes", "0 3 7 12 10 7 3 7").f("length", "Gate length", 0.5, 0.01, 1.0).f("glide", "Glide", 0.0, 0.0, 1.0).f("semis", "Semitones", 0.0, -36.0, 36.0).tog("follow", "Moves with the played note", true)),
        free(m("phase_curve_grid", "Reads a curve through points written as position:value, such as 0:0 0.3:1 1:0.", &["phase"], out).str("points", "Points", "0:0 0.3:1 1:0").menu("lines", "Lines", "straight smooth").f("level", "Level", 1.0, -2.0, 2.0)),
        free(m("array_grid", "Records a sound while the gate is on, then plays the recording once per cycle.", &["in", "gate", "phase"], out).f("seconds", "Longest recording (s)", 2.0, 0.001, LONGEST).f("seam", "Smooth the seam", 0.01, 0.0, 0.5)),
    ]
}

#[cfg(test)] mod tests {
    use super::super::super::tests::*; use super::*; use crate::{engine::Engine, graph::NodeId};
    /// Modules behind one speaker: `m` is the last one.
    fn patch(s: &str) -> (Engine, NodeId) { grid(&format!("{OUT}{s}\no.connect(m)")) }
    fn run(s: &str, sec: f32) -> Vec<f32> { let (mut e, g) = patch(s); hear(&mut e, g, sec) }
    /// One module fed by a tempo phase of a second (24000 samples a beat, two beats).
    fn slow(ty: &str, set: &str, out: usize) -> Vec<f32> { run(&format!("t = me.create('transport_grid', 't', sync='1/2')\nx = me.create('{ty}', 'x', {set})\nx.connect(t)\nm = me.create('add_grid', 'm')\nm.connect(x, 0, {out})"), 1.0) }
    fn is(v: &[f32], at: f32, y: f32) { let x = v[(at * 48000.0) as usize]; assert!((x - y).abs() < 0.002, "at {at}: {x}, not {y}"); }
    /// One reader driven at the pitch of the C four octaves up (about 4186 Hz) or of middle C.
    fn fast(ty: &str, set: &str, semis: i32) -> Vec<f32> { let (mut e, g) = patch(&format!("t = me.create('phasor_grid', 't', ratio=1)\nt.par.semis = {}\nt.par.ratio = {}\nm = me.create('{ty}', 'm', {set})\nm.connect(t)", semis % 12, 1 << (semis / 12))); hear(&mut e, g, 0.1); hear(&mut e, g, 1.0) }

    #[test] fn makers() {
        let v = run("m = me.create('phasor_grid', 'm', ratio=2, start=0.25)", 1.0); is(&v, 0.0, 0.25); let wraps = v.windows(2).filter(|w| w[1] < w[0]).count(); assert!((522..=524).contains(&wraps), "{wraps}"); assert!(v.iter().all(|x| (0.0..1.0).contains(x)));
        let v = run("m = me.create('transport_grid', 'm', sync='1/4', times=2, offset=0.25)", 1.0); is(&v, 0.0, 0.25); is(&v, 0.5, 0.75); is(&v, 0.8, 0.05);
        let c = "c = me.create('phase_counter_grid', 'c', parts=4, sync='1/8')\nm = me.create('add_grid', 'm')\n"; let v = run(&format!("{c}m.connect(c, 0, 0)"), 1.1); for k in 0..4 { is(&v, 0.25 * k as f32 + 0.1, 0.25 * k as f32); } is(&v, 1.05, 0.0);
        let v = run(&format!("{c}m.connect(c, 0, 1)"), 1.0); for t in [0.1, 0.4, 0.9] { is(&v, t, t); } assert_eq!(gates(&run(&format!("{c}m.connect(c, 0, 2)"), 1.0)), 4);
        // A phase running backwards counts down.
        let v = run("r = me.create('phase_scale_grid', 'r', ratio=-1, sync='1/8')\nm = me.create('phase_counter_grid', 'm', parts=4)\nm.connect(r)", 0.9); is(&v, 0.1, 0.75); is(&v, 0.3, 0.5);
        // Restarting with the key.
        let (mut e, g) = patch("m = me.create('phasor_grid', 'm', notes=1)"); hear(&mut e, g, 0.1); keys(&mut e, g, "a"); assert!(hear(&mut e, g, 0.02)[0] < 1e-6);
    }
    #[test] fn benders() {
        let q = "ends stay"; for (ty, set) in [("phase_bend_grid", "curve=0.6"), ("phase_pinch_grid", "amount=0.6"), ("phase_skew_grid", "middle=0.2")] { let v = slow(ty, set, 0); is(&v, 0.0, 0.0); is(&v, 0.99999, 1.0); assert!(v.windows(2).all(|w| w[1] >= w[0]), "{ty}: {q}"); }
        let v = slow("phase_bend_grid", "curve=0.2", 0); is(&v, 0.5, 2.0 / 3.0); is(&slow("phase_bend_grid", "curve=-0.2", 0), 0.5, 1.0 / 3.0);
        let v = slow("phase_pinch_grid", "amount=0.2", 0); is(&v, 0.5, 0.5); is(&v, 0.75, 0.5 + 0.5 / 3.0); is(&v, 0.25, 0.5 - 0.5 / 3.0);
        let v = slow("phase_skew_grid", "middle=0.2", 0); is(&v, 0.1, 0.25); is(&v, 0.2, 0.5); is(&v, 0.6, 0.75);
        let v = slow("phase_split_grid", "at=0.4", 0); is(&v, 0.2, 0.5); is(&v, 0.7, 0.0); let v = slow("phase_split_grid", "at=0.4", 1); is(&v, 0.2, 0.0); is(&v, 0.7, 0.5); let v = slow("phase_split_grid", "at=0.4", 2); is(&v, 0.2, 0.0); is(&v, 0.7, 1.0);
        let v = slow("phase_scale_grid", "ratio=3", 0); is(&v, 0.5, 0.5); is(&v, 0.9, 0.7); is(&slow("phase_scale_grid", "ratio=-1", 0), 0.3, 0.7);
        for (run_on, y) in [(0, 0.15), (1, 0.65)] { let v = run(&format!("m = me.create('phase_scale_grid', 'm', ratio=1.5, run={run_on}, sync='1/2')"), 1.2); is(&v, 1.1, y); }
        let v = slow("phase_shift_grid", "offset=-0.25", 0); is(&v, 0.1, 0.85); is(&v, 0.5, 0.25); let v = run("k = me.create('value_grid', 'k', value=0.5)\nm = me.create('phase_shift_grid', 'm', offset=0, depth=0.5, sync='1/2')\nm.connect(k, 1)", 0.5); is(&v, 0.1, 0.35);
        let v = slow("phase_mirror_grid", "middle=0.5", 0); is(&v, 0.25, 0.5); is(&v, 0.5, 1.0); is(&v, 0.75, 0.5); assert!(v.iter().all(|x| *x < 1.0));
        let v = run("k = me.create('value_grid', 'k', value=-0.6)\nm = me.create('phase_wrap_grid', 'm', mul=2, add=0.5)\nm.connect(k)", 0.1); is(&v, 0.05, 0.3);
    }
    #[test] fn sync_and_formants_keep_the_note() {
        // A sine 2.7 times too fast, started over by the note, repeats at the pitch of the note.
        let v = { let (mut e, g) = patch("a = me.create('phasor_grid', 'a')\nb = me.create('phasor_grid', 'b', ratio=2.7)\nr = me.create('phase_reset_grid', 'r')\nr.connect(b, 0)\nr.connect(a, 1)\nm = me.create('phase_sine_grid', 'm')\nm.connect(r)"); hear(&mut e, g, 0.1); hear(&mut e, g, 1.0) }; let f = hz(0.0);
        assert!(tone(&v, f * 3.0) > 0.3 && tone(&v, f) > 0.1 && tone(&v, f * 2.7) < 0.02, "{} {} {}", tone(&v, f * 3.0), tone(&v, f), tone(&v, f * 2.7));
        let v = run("k = me.create('clock_grid', 'k', rate='1/8')\nm = me.create('phase_reset_grid', 'm', by='gate', sync='1-bar')\nm.connect(k, 1)", 1.0); is(&v, 0.2, 0.1); is(&v, 0.3, 0.025); is(&v, 0.7, 0.1);
        // The loudest overtone moves with the ratio, the note stays.
        for (set, loudest) in [("ratio=3", 3), ("ratio=8", 8), ("fixed=1, hertz=1308", 5)] {
            let (mut e, g) = patch(&format!("a = me.create('phasor_grid', 'a')\nf = me.create('phase_formant_grid', 'f', {set})\nf.connect(a)\ns = me.create('phase_sine_grid', 's')\ns.connect(f)\nm = me.create('multiply_grid', 'm')\nm.connect(s, 0)\nm.connect(f, 1, 1)")); hear(&mut e, g, 0.1); let v = hear(&mut e, g, 1.0);
            let best = (1..16).max_by(|a, b| tone(&v, f * *a as f32).total_cmp(&tone(&v, f * *b as f32))).unwrap(); assert_eq!(best, loudest, "{set}"); assert!(tone(&v, f * (loudest as f32 + 0.5)) < 0.01);
        }
    }
    #[test] fn shapes() {
        let v = slow("phase_sine_grid", "", 0); is(&v, 0.25, 1.0); is(&v, 0.75, -1.0); is(&slow("phase_sine_grid", "both=0, shift=0.25", 0), 0.5, 0.0);
        let v = slow("phase_triangle_grid", "peak=0.2", 0); is(&v, 0.1, 0.0); is(&v, 0.2, 1.0); is(&v, 0.6, 0.0);
        let v = slow("phase_pulse_grid", "width=0.3", 0); is(&v, 0.29, 1.0); is(&v, 0.31, -1.0);
        for (k, a, b) in [("hann", 0.5, 1.0), ("gauss", 0.3246, 1.0), ("triangle", 0.5, 1.0), ("half-sine", 0.7071, 1.0), ("flat", 1.0, 1.0), ("fall", 0.75, 0.5), ("rise", 0.25, 0.5), ("decay", 0.2212, 0.0474)] { let v = slow("phase_window_grid", &format!("kind='{k}'"), 0); is(&v, 0.25, if k == "gauss" { ((-1.125f32).exp() - 0.011109) / 0.988891 } else { a }); is(&v, 0.5, b); }
        is(&slow("phase_window_grid", "kind='fall', sharp=2", 0), 0.5, 0.25);
        let v = slow("phase_curve_grid", "points='0:0 0.3:1 0.3:-1 1:0.4'", 0); is(&v, 0.15, 0.5); is(&v, 0.299, 0.9967); is(&v, 0.65, -0.3); is(&slow("phase_curve_grid", "points='0:0 1:1', lines='smooth'", 0), 0.25, 0.15625);
        // Without a wire they run in tempo.
        is(&run("m = me.create('phase_triangle_grid', 'm', sync='1/4')", 0.5), 0.25, 1.0);
    }
    #[test] fn fast_shapes_do_not_fold_back() {
        // Close to 4186 Hz a crude jump folds back to 48000 - 12 * 4186 below the second overtone, and to many places between.
        let f = hz(0.0) * 16.0; for (ty, set, crude) in [("phase_pulse_grid", "width=0.3", 0.05), ("phase_window_grid", "kind='fall'", 0.026), ("phase_curve_grid", "points='0:1 1:-1'", 0.05), ("phase_steps_grid", "steps=2, v1=1, v2=-1", 0.05)] {
            let v = fast(ty, set, 48); assert!(tone(&v, f) > 0.25, "{ty} {}", tone(&v, f)); for h in [12.0, 13.0, 14.0, 15.0] { let a = (48000.0 - f * h).abs(); assert!(tone(&v, a) < crude * 0.35, "{ty} {h}: {}", tone(&v, a)); }
        }
        // Mirrored, a falling window becomes a triangle: nothing is left of its jump.
        let v = { let (mut e, g) = patch("a = me.create('phasor_grid', 'a')\nb = me.create('phase_mirror_grid', 'b')\nb.connect(a)\nm = me.create('phase_window_grid', 'm', kind='fall')\nm.connect(b)"); hear(&mut e, g, 1.0) }; assert!(v[100..].windows(2).all(|w| (w[1] - w[0]).abs() < 0.02));
    }
    #[test] fn sequences() {
        let v = slow("phase_steps_grid", "steps=4, glide=0.5, v1=0, v2=1, v3=-1, v4=0.5", 0); is(&v, 0.2, 0.0); is(&v, 0.3125, 0.5); is(&v, 0.45, 1.0); is(&v, 0.7, -1.0); is(&v, 0.9, 0.5); assert_eq!(gates(&slow("phase_steps_grid", "steps=16", 1)), 16);
        // The value is there on the very sample where its gate opens.
        let v = slow("phase_steps_grid", "steps=4, v1=0, v2=1", 0); assert!(v[11990] < 1e-6 && v[12000] > 0.999); assert!(v[11990..12001].iter().all(|x| *x < 1e-6 || *x > 0.999));
        assert_eq!(gates(&slow("phase_gates_grid", "", 0)), 5); let s = "pattern='X..x .x.. | x...'"; let v = slow("phase_gates_grid", s, 0); assert_eq!(gates(&v), 4); is(&v, 3.2 / 12.0, 1.0); is(&v, 3.8 / 12.0, 0.0); assert_eq!(gates(&slow("phase_gates_grid", s, 1)), 1); is(&slow("phase_gates_grid", s, 2), 3.5 / 12.0, 0.5);
        assert_eq!(gates(&slow("phase_gates_grid", "pattern='xx.x', length=1", 0)), 2, "neighbours join");
        let n = "notes='c4 d#4 . g4 _ -5 bb3 12'"; let v = slow("phase_pitches_grid", n, 0); for (k, x) in [0.0, 3.0, 3.0, 7.0, 7.0, -5.0, -2.0, 12.0].iter().enumerate() { is(&v, (k as f32 + 0.3) / 8.0, x / 12.0); } let v = slow("phase_pitches_grid", n, 1); assert_eq!(gates(&v), 6); is(&v, 2.2 / 8.0, 0.0); is(&v, 3.9 / 8.0, 1.0); is(&v, 4.9 / 8.0, 0.0);
        let (mut e, g) = patch("m = me.create('phase_pitches_grid', 'm', notes='0')"); keys(&mut e, g, "k"); is(&hear(&mut e, g, 0.1), 0.05, 1.0);
    }
    #[test] fn bad_texts_say_so() {
        for (ty, k, bad) in [("phase_gates_grid", "pattern", "x.q"), ("phase_pitches_grid", "notes", "0 h4"), ("phase_curve_grid", "points", "0:0 2:1")] {
            let (mut e, g) = patch(&format!("m = me.create('{ty}', 'm', {k}='{bad}')")); let m = e.g.resolve(g, "m").unwrap(); e.step(1.0 / 60.0); e.output(m, 0); assert!(e.error(m).is_some_and(|x| x.contains(" is not ")), "{ty}: {:?}", e.error(m)); e.finish();
            e.run(g, &format!("op('m').par.{k} = ''")).unwrap(); assert!(hear(&mut e, m, 0.1).iter().all(|x| x.is_finite()));
        }
        assert!(melody("nan").is_err() && melody("inf").is_err() && melody("c99").is_err() && points("0:nan").is_err() && semis("Cb4") == Some(-1.0) && semis("b") == Some(11.0) && melody(". 7").unwrap()[0].pitch == 7.0 / 12.0);
    }
    #[test] fn an_array_plays_back_what_it_heard() {
        // Half a second of a rising line, then read at twice the speed.
        let (mut e, g) = patch("r = me.create('transport_grid', 'r', sync='1/4')\nt = me.create('transport_grid', 't', sync='1/8')\nm = me.create('array_grid', 'm', seam=0)\nm.connect(r, 0)\nm.connect(t, 2)"); assert!(loud(&hear(&mut e, g, 0.5)) < 1e-6, "empty at first");
        keys(&mut e, g, "a"); hear(&mut e, g, 0.5); keys(&mut e, g, ""); hear(&mut e, g, 0.5); let v = hear(&mut e, g, 0.5); for t in [0.05, 0.1, 0.2] { is(&v, t, t * 4.0); is(&v, t + 0.25, t * 4.0); }
        // One wave recorded, played at any pitch. The seam does not click.
        let (mut e, g) = patch("s = me.create('noise_grid', 's')\nt = me.create('transport_grid', 't', sync='1/4')\nm = me.create('array_grid', 'm', seconds=0.01, seam=0.2)\nm.connect(s, 0)\nm.connect(t, 2)"); keys(&mut e, g, "a"); hear(&mut e, g, 0.5); let v = hear(&mut e, g, 1.0); assert!(loud(&v) > 0.1 && (v[23999] - v[24000]).abs() < 0.01);
    }
    #[test] fn hard_treatment() {
        // Everything at both ends of its settings, with noise on every input.
        for d in defs() { for end in 0..2 {
            let mut s = format!("n = me.create('noise_grid', 'n')\nq = me.create('scale_grid', 'q', mul=4)\nq.connect(n)\nm = me.create('{}', 'm')\n", d.ty); for k in 0..d.pins.len() { s += &format!("m.connect(q, {k})\n"); }
            for p in &d.params { let v = match &p.kind { Kind::Float { min, max } => if end == 0 { *min } else { *max }, Kind::Int { min, max } => (if end == 0 { *min } else { *max }) as f32, Kind::Toggle => end as f32, _ => continue }; s += &format!("m.par.{} = {v}\n", p.name); }
            let v = run(&s, 0.2); assert!(v.iter().all(|x| x.is_finite() && x.abs() < 40.0), "{} {end}", d.ty);
        } }
    }
    #[test] fn light_enough() {
        for d in defs() { let mut s = format!("t = me.create('phasor_grid', 't')\nm = me.create('{}', 'm')\n", d.ty); if let Some(k) = d.pins.iter().position(|p| *p == "phase") { s += &format!("m.connect(t, {k})"); }
            let (mut e, g) = patch(&s); hear(&mut e, g, 0.1); let mut x = (kind(d.ty).make)(); let mut p: Vec<f32> = d.params.iter().map(|p| p.default.num() as f32).collect(); p.resize(32, 0.5); let mut i = [In::default(); INS]; i[0].on = true; let mut o = [[0.0; 2]; OUTS]; let n = Now { beats: 0.5, ..Now::default() };
            let t = std::time::Instant::now(); for k in 0..48000 { i[0].v = [(k as f32 * 0.0054).fract(); 2]; x.tick(&n, &p, &i, &mut o); std::hint::black_box(&o); } println!("{}: {:.0} ns a sample", d.ty, t.elapsed().as_secs_f32() / 48000.0 * 1e9); }
    }
}
