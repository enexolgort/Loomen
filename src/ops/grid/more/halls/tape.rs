//! What just happened, played again: backwards, slower, in a circle or in another order.
use super::*;

/// The longest slice that is turned around: nine seconds.
const SLICE: f64 = 9.0 * RATE as f64;
#[derive(Default)] pub struct Reverse { l: Past, k: Option<i64>, now: f64, was: f64, wet: f32, s: Slide }
dsp!(Reverse, |s, n, p, i, o| {
    // sync, seconds, soft edges in ms, mix. A slice that began `now` samples ago is read twice as far back.
    s.l.fit(1 << 20); let x = heard(&i[0]); s.l.write(x); let len = beats(p[0] as i32); s.now += 1.0; s.was += 1.0;
    let turn = if len > 0.0 { let k = (n.beat / len).floor() as i64; s.k.replace(k) != Some(k) } else { s.k = None; s.now >= (p[1].clamp(0.02, 9.0) * RATE) as f64 }; let whole = if len > 0.0 { len * n.beats * RATE as f64 } else { (p[1].clamp(0.02, 9.0) * RATE) as f64 }.min(SLICE);
    let edge = (p[2].clamp(0.5, 500.0) as f64 * 48.0).min(whole * 0.5); let mut jump = false; if turn || s.now >= SLICE { jump = s.now < edge; s.was = s.now; s.now = 0.0; }
    let mut y = s.l.read(2.0 * s.now); if s.now < edge { y = mix(s.l.read(2.0 * s.was), y, smooth((s.now / edge) as f32)); } let y = s.s.run(y, jump);
    walk(&mut s.wet, i[1].mono(1.0) > 0.5, 0.005); o[0] = mix(x, y, s.wet * p[3].clamp(0.0, 1.0));
});
#[derive(Default)] pub struct TapeStop { l: Past, speed: f32, back: f64, head: f32, ready: bool }
dsp!(TapeStop, |s, n, p, i, o| {
    // stop, start, mix. The head falls behind while it is slow; once the tape runs again, the sound fades over to what plays now.
    const N: usize = 1 << 20; s.l.fit(N); let x = heard(&i[0]); s.l.write(x); if !s.ready { s.ready = true; s.speed = 1.0; } let on = i[1].mono(((n.beat * 0.25).rem_euclid(1.0) >= 0.75) as u8 as f32) > 0.5;
    if on { if s.head <= 0.0 { s.back = 0.0; } s.head = if s.head <= 0.0 { 1.0 } else { (s.head + DT / 0.03).min(1.0) }; }
    // A tape that stands still has nothing left to say, so it starts with the present.
    if !on && s.speed <= 0.0 { s.back = 0.0; } walk(&mut s.speed, !on, if on { p[0] } else { p[1] }.clamp(0.005, 8.0)); s.back = (s.back + 1.0 - s.speed as f64).min(N as f64 - 8.0); if !on && s.speed >= 1.0 { s.head = (s.head - DT / 0.03).max(0.0); }
    if s.head <= 0.0 { o[0] = x; return; } let g = smooth(s.speed * 12.0); let y = s.l.read(s.back).map(|v| v * g); o[0] = mix(x, mix(x, y, smooth(s.head)), p[2].clamp(0.0, 1.0));
});
/// Longest loop: 43 seconds.
const LOOP: usize = 1 << 21;
/// `round` counts the samples since the loop was emptied: in the first round, whatever is still in the memory does not count.
#[derive(Default)] pub struct Looper { b: Vec<St>, len: usize, beats: f64, menu: i32, at: Option<usize>, round: usize, rec: f32, old: St, e: Edge, s: Slide }
/// Leaves everything up to 1 alone and never gets past 2.
fn cap(x: f32) -> f32 { let a = x.abs(); if a <= 1.0 { x } else { (1.0 + soft(a - 1.0)) * x.signum() } }
dsp!(Looper, |s, n, p, i, o| {
    // length, old layers keep, loop level, original
    if s.b.is_empty() { s.b = vec![[0.0; 2]; LOOP]; s.menu = -1; } let x = heard(&i[0]); let mut jump = false;
    if s.e.up(i[2].mono(0.0)) || s.menu != p[0] as i32 { s.menu = p[0] as i32; s.beats = [4.0, 8.0, 16.0, 32.0, 2.0, 1.0][s.menu.clamp(0, 5) as usize]; while s.beats * n.beats * RATE as f64 > LOOP as f64 - 2.0 { s.beats *= 0.5; } s.len = ((s.beats * n.beats * RATE as f64).round() as usize).max(64); s.round = 0; s.at = None; s.rec = 0.0; jump = true; }
    let pos = (n.beat / s.beats).rem_euclid(1.0) * s.len as f64; let k = (pos + 0.5) as usize % s.len;
    // Without a wire it records the first round, and a little more so that the end melts into the beginning.
    let auto = !i[1].on; let on = if auto { s.round < s.len } else { i[1].mono(0.0) > 0.5 }; walk(&mut s.rec, on, 0.006); let keep = if auto { 1.0 } else { 1.0 - (1.0 - p[1].clamp(0.0, 1.0)) * s.rec };
    // At another tempo than it was recorded in, the loop runs like a tape at another speed: several places in one sample, or the same one twice.
    let gone = s.at.map_or(1, |a| (k + s.len - a) % s.len); let gone = if gone > 256 { jump = true; if s.round < s.len { s.round = 0; } 1 } else { gone };
    for q in (0..gone).rev() { let j = (k + s.len - q) % s.len; s.old = if s.round >= s.len { s.b[j] } else { [0.0; 2] }; if s.rec > 0.0 || s.round < s.len { s.b[j] = both(|c| cap(s.old[c] * keep + x[c] * s.rec)); } s.round = (s.round + 1).min(s.len * 2); } let y = s.old;
    s.at = Some(k); let y = s.s.run(y, jump); o[0] = both(|c| x[c] * p[3] + y[c] * p[2]);
});

/// What a slot of the pattern plays: a slice, forwards or backwards, silence, or any slice.
#[derive(Clone, Copy, PartialEq, Debug)] pub(super) enum Slot { Play(usize), Back(usize), Rest, Any }
pub(super) fn slots(s: &str) -> Result<Vec<Slot>, String> {
    let v = s.split([' ', ',', '\t', '\n']).filter(|w| !w.is_empty()).map(|w| Ok(match w { "." => Slot::Rest, "?" => Slot::Any, _ => match w.parse::<i32>() { Ok(k) if k > 0 && k <= 64 => Slot::Play(k as usize - 1), Ok(k) if (-64..0).contains(&k) => Slot::Back(-k as usize - 1), _ => return Err(format!("'{w}' is not a slice: write numbers from 1, -1 for backwards, . for silence or ? for any")) } })).collect::<Result<Vec<_>, String>>()?;
    if v.len() > 256 { return Err("at most 256 slots".into()); } Ok(v)
}
/// Reads `back` samples behind and falls `away` further behind with each sample: 0 forwards, 2 backwards.
#[derive(Clone, Copy, Default, PartialEq)] struct Head { back: f64, away: f64, g: f32 }
#[derive(Default)] pub struct BeatSlicer { l: Past, slots: Vec<Slot>, k: Option<i64>, begun: i64, now: Head, was: Head, t: f32, r: Rand, s: Slide }
impl Dsp for BeatSlicer {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // pattern, slices in a bar, surprise, soft edges in ms, mix
        self.l.fit(1 << 21); let x = heard(&i[0]); self.l.write(x); let m = p[1].clamp(2.0, 64.0) as i64; let long = 4.0 / m as f64 * n.beats * RATE as f64; let k = (n.beat * m as f64 * 0.25 + 1e-7).floor() as i64;
        self.now.back += self.now.away; self.was.back += self.was.away; self.t += 1.0; let edge = (p[3].clamp(0.5, 50.0) * 48.0).min(long as f32 * 0.5); let mut jump = false;
        if self.k != Some(k) {
            // After a leap in time, or at the start, nothing has been heard yet.
            let first = self.k.is_none(); if self.k != Some(k - 1) { self.begun = k; } self.k = Some(k); let here = k.rem_euclid(m); let slot = if self.slots.is_empty() { Slot::Play(here as usize) } else { self.slots[here as usize % self.slots.len()] };
            let (luck, any) = (self.r.next(n.seed), (self.r.next(n.seed) * m as f32) as usize); let slot = if slot == Slot::Any || luck < p[2] { Slot::Play(any) } else { slot }; let heard = k - self.begun;
            let far = |j: usize, least: i64| { let mut d = (here - j as i64).rem_euclid(m); if d < least { d += m; } d };
            let to = match slot { Slot::Rest => Head { g: 0.0, ..self.now }, Slot::Any => Head::default(), Slot::Play(j) => { let d = far(j, 0); Head { back: if d > heard { 0.0 } else { (d as f64 * long).round() }, away: 0.0, g: 1.0 } } Slot::Back(j) => { let d = far(j, 1); if d > heard { Head { g: 1.0, ..Head::default() } } else { Head { back: ((d - 1) as f64 * long).round(), away: 2.0, g: 1.0 } } } };
            if to != self.now || to.away > 0.0 { jump = self.t < edge; self.was = self.now; self.now = to; self.t = 0.0; } if first { self.was = self.now; jump = false; }
        }
        let get = |h: &Head| if h.g > 0.0 { self.l.read(h.back) } else { [0.0; 2] }; let mut y = get(&self.now); if self.t < edge { y = mix(get(&self.was), y, smooth(self.t / edge)); } let y = self.s.run(y, jump); o[0] = mix(x, y, p[4].clamp(0.0, 1.0));
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.slots.clear(); self.slots = slots(s)?; Ok(()) }
}

pub fn defs() -> Vec<OpDef> { let gate: &[&str] = &["in", "gate"]; vec![
    space("reverse_grid", "Plays every slice of a sound backwards, right after it was heard. Wire a gate to do it only while that is on. Hears all voices together.", gate).menu("sync", "Length of the slice", "free 4-bars 2-bars 1-bar 1/2 1/4 1/8 1/8t 1/16 1/32").f("seconds", "Length if free (s)", 0.5, 0.02, 9.0).f("edge", "Soft edges (ms)", 20.0, 0.5, 500.0).f("mix", "Mix", 1.0, 0.0, 1.0),
    space("tape_stop_grid", "Slows a sound down to a halt while a gate is on, like a hand on a record, and lets it run again after. Without a gate it does so on the last beat of every bar. Hears all voices together.", gate).f("stop", "Stops in (s)", 0.45, 0.005, 8.0).f("start", "Starts again in (s)", 0.12, 0.005, 8.0).f("mix", "Mix", 1.0, 0.0, 1.0),
    space("looper_grid", "Records a sound in time with the tempo and repeats it. While record is on, new layers go on top; a gate into clear, or another length, starts over. Without a record wire it takes the first round by itself. Hears all voices together.", &["in", "record", "clear"]).menu("length", "Length of the loop", "1-bar 2-bars 4-bars 8-bars 1/2 1/4").f("keep", "Old layers keep", 1.0, 0.0, 1.0).f("level", "Loop", 0.7, 0.0, 1.5).f("dry", "Original", 0.7, 0.0, 1.5),
    space("beat_slicer_grid", "Cuts each bar into slices and plays them in another order, in time with the tempo. It is at its best with drums. Slices that have not been played yet come from the bar before. Hears all voices together.", &["in"]).str("order", "Order (-3 backwards, . silent, ? any)", "1 2 3 3 5 2 -7 4").int("slices", "Slices in a bar", 8, 2, 64).f("chance", "Surprises", 0.0, 0.0, 1.0).f("edge", "Soft edges (ms)", 3.0, 0.5, 50.0).f("mix", "Mix", 1.0, 0.0, 1.0),
] }
