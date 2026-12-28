//! Modules that make, move and reshape gates.
use super::*;
use std::collections::VecDeque;

/// Seconds chosen by a sync menu and a slider, in samples.
fn span(n: &Now, sync: f32, sec: f32) -> f32 { let b = beats(sync as i32); (if b > 0.0 { (b * n.beats) as f32 } else { sec.max(0.0) }) * RATE }
/// Closes an open gate for one sample when it is struck again, so that envelopes notice.
#[derive(Default)] struct Strike(bool);
impl Strike { fn out(&mut self, on: bool, hit: bool) -> St { self.0 = on && !(hit && self.0); [self.0 as u8 as f32; 2] } }
/// Gates that arrive later, each with a value. Nothing may overtake: a change that is due sooner hurries those before it.
#[derive(Default)] struct Later { q: VecDeque<(u64, bool, f32)>, now: u64, last: bool, gate: f32, v: f32 }
impl Later {
    fn step(&mut self, g: f32, v: f32, wait: f32) {
        const MOST: usize = 512; if self.q.capacity() == 0 { self.q.reserve(MOST); } self.now += 1; let on = g > 0.5;
        if on != self.last && self.q.len() < MOST { self.last = on; let due = self.now + wait.max(0.0) as u64; for e in &mut self.q { e.0 = e.0.min(due); } self.q.push_back((due, on, v)); }
        if self.q.front().is_some_and(|e| e.0 <= self.now) && let Some((_, on, v)) = self.q.pop_front() { self.gate = on as u8 as f32; if on { self.v = v; } }
    }
}

/// Reads one lane of drum steps. Spaces and `|` only set steps apart.
pub fn drum_lane(s: &str) -> Result<Vec<bool>, String> {
    let v = s.chars().filter(|c| !c.is_whitespace() && *c != '|').map(|c| match c { 'x' | 'X' | '1' => Ok(true), '.' | '-' | '0' => Ok(false), _ => Err(format!("\"{c}\" is no step; use x for a hit and . for silence")) }).collect::<Result<Vec<_>, String>>()?;
    if v.len() > LANE { return Err(format!("a lane holds up to {LANE} steps")); } Ok(v)
}
/// The most steps in a lane.
pub const LANE: usize = 256;
#[derive(Default)] pub struct DrumSteps { lanes: [Vec<bool>; 3], w: March }
impl Dsp for DrumSteps {
    fn tick(&mut self, n: &Now, _p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) { let c = i[0].mono(auto_clock(n)); let k = self.w.go(c, i[1].mono(0.0), usize::MAX); for (o, l) in o.iter_mut().zip(&self.lanes) { *o = [if self.w.on() && !l.is_empty() && l[k % l.len()] { c } else { 0.0 }; 2]; } }
    fn text(&mut self, k: usize, s: &str) -> Result<(), String> {
        let v = drum_lane(s)?; if let Some(l) = self.lanes.get_mut(k) { *l = v; } Ok(())
    }
    fn step(&self) -> Option<usize> { self.w.on().then_some(self.w.k) }
}
#[derive(Default)] pub struct GateLength { e: Edge, left: f32, s: Strike }
dsp!(GateLength, |s, n, p, i, o| { let hit = s.e.up(i[0].mono(n.note.gate)); if hit { s.left = span(n, p[0], p[1]).round().max(1.0); } let on = s.left > 0.5; if on { s.left -= 1.0; } o[0] = s.s.out(on, hit && p[2] > 0.5); });
#[derive(Default)] pub struct GateDelay { l: Later }
dsp!(GateDelay, |s, n, p, i, o| { s.l.step(i[0].mono(n.note.gate), 0.0, span(n, p[0], p[1])); o[0] = [s.l.gate; 2]; });
#[derive(Default)] pub struct DelayNote { l: Later }
dsp!(DelayNote, |s, n, p, i, o| { s.l.step(i[1].mono(n.note.gate), i[0].mono(n.note.pitch), span(n, p[0], p[1])); o[0] = [s.l.v; 2]; o[1] = [s.l.gate; 2]; });
#[derive(Default)] pub struct GateRepeat { e: Edge, t: Option<f32>, k: i32, s: Strike }
dsp!(GateRepeat, |s, n, p, i, o| {
    // count, sync, seconds, length
    let mut hit = s.e.up(i[0].mono(n.note.gate)); if hit { s.t = Some(0.0); s.k = 0; } let gap = span(n, p[1], p[2]).max(4.0);
    let on = if let Some(t) = s.t { let u = t / gap; let k = u as i32; hit |= k > s.k; s.k = k; s.t = (k < p[0] as i32).then_some(t + 1.0); k < p[0] as i32 && u.fract() < p[3].clamp(0.02, 0.98) } else { false }; o[0] = s.s.out(on, hit);
});
#[derive(Default)] pub struct Burst { e: Edge, k: i32, t: f32, gap: f32, level: f32, s: Strike }
dsp!(Burst, |s, n, p, i, o| {
    // count, first gap, stretch, fade, length
    let hit = s.e.up(i[0].mono(n.note.gate)); if hit { s.k = 1; s.t = 0.0; s.gap = (p[1] * RATE).max(48.0); s.level = 1.0; }
    let on = s.k > 0 && s.t < s.gap * p[4].clamp(0.02, 0.98); o[0] = s.s.out(on, hit); o[1] = [s.level; 2];
    if s.k > 0 { s.t += 1.0; if s.t >= s.gap { s.t -= s.gap; s.k += 1; s.gap = (s.gap * p[2]).clamp(48.0, RATE * 4.0); if s.k > p[0] as i32 { s.k = 0; } else { s.level *= 1.0 - p[3].clamp(0.0, 1.0); } } }
});
#[derive(Default)] pub struct Swing { e: Edge, r: Edge, k: u32, since: f32, wait: f32, l: Later }
dsp!(Swing, |s, n, p, i, o| {
    let c = i[0].mono(auto_clock(n)); if s.r.up(i[1].mono(0.0)) { s.k = 0; } s.since = (s.since + 1.0).min(RATE * 2.0);
    if s.e.up(c) { s.wait = if s.k % 2 == 1 { s.since * p[0].clamp(0.0, 0.9) } else { 0.0 }; s.k = s.k.wrapping_add(1); s.since = 0.0; }
    s.l.step(c, 0.0, s.wait); o[0] = [s.l.gate; 2];
});
#[derive(Default)] pub struct ClockMultiply { e: Edge, t: f32, len: f32, seen: bool, k: i32, s: Strike }
dsp!(ClockMultiply, |s, n, p, i, o| {
    let c = i[0].mono(auto_clock(n)); let by = p[0].clamp(1.0, 32.0).floor(); s.t += 1.0; let mut hit = s.e.up(c); if hit { if s.seen { s.len = s.t; } s.seen = true; s.t = 0.0; s.k = 0; }
    // Until two gates have come in the speed is unknown, and the clock passes as it is.
    let on = if s.len == 0.0 { c > 0.5 } else { let u = s.t / s.len * by; let k = u as i32; hit |= k > s.k; s.k = k; u < by && u.fract() < p[1].clamp(0.02, 0.98) }; o[0] = s.s.out(on, hit);
});
#[derive(Default)] pub struct ChanceSteps { w: March, e: Edge, r: Rand, pass: bool }
dsp!(ChanceSteps, |s, n, p, i, o| { let c = i[0].mono(auto_clock(n)); let k = s.w.go(c, i[1].mono(0.0), p[0].clamp(1.0, 8.0) as usize); if s.e.up(c) { s.pass = s.r.next(n.seed) < p[1 + k]; } let c = if s.w.on() { c } else { 0.0 }; o[0] = [if s.pass { c } else { 0.0 }; 2]; o[1] = [if s.pass { 0.0 } else { c }; 2]; });
#[derive(Default)] pub struct SongPosition;
dsp!(SongPosition, |s, n, p, i, o| { let per = p[0].max(1.0) as f64; let t = n.beat / per; let bar = t.floor(); let f = t - bar; o[0] = [(if p[1] >= 1.0 { bar.rem_euclid(p[1] as f64) } else { bar } + 1.0) as f32; 2]; o[1] = [((f * per).floor() + 1.0) as f32; 2]; o[2] = [f as f32; 2]; });
