//! Sequencers that repeat, change and invent.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)] enum Tok { Note(f32), Rest, Keep }
fn token(w: &str) -> Result<Tok, String> { match w { "-" => Ok(Tok::Rest), "." => Ok(Tok::Keep), _ => semi(w).map(Tok::Note).ok_or_else(|| format!("\"{w}\" is not a note; write semitones such as 7, names such as d#4, - for a rest or . to hold")) } }

/// Each step has its note, whether it slides on, and whether it is stressed.
#[derive(Default)] pub struct AcidSteps { v: Vec<(Tok, bool, bool)>, w: Pace, s: Struck, on: bool, tied: bool, slide: bool, loud: bool, to: f32, at: Option<f32> }
impl Dsp for AcidSteps {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // notes, semitones, slide, length
        let len = self.v.len(); if len == 0 { return; } let hit = self.w.go(n, i[0], i[1], 4.0, 0.0); let mut new = false;
        if !self.w.on { self.on = false; self.slide = false; }
        if hit {
            let k = self.w.at(len); let (t, slide, loud) = self.v[k];
            match t { Tok::Note(v) => { self.to = v; new = !(self.on && self.slide); if new || self.at.is_none() { self.at = Some(v); } self.on = true; self.slide = slide; self.loud = loud; } Tok::Rest => { self.on = false; self.slide = false; } Tok::Keep => {} }
            self.tied = self.slide || self.v[(k + 1) % len].0 == Tok::Keep;
        }
        let at = self.at.get_or_insert(self.to); *at += (self.to - *at) * ease(p[2]); let g = self.s.out(self.on && (self.tied || self.w.open(p[3])), new);
        o[0] = [(*at + p[1]) / 12.0; 2]; o[1] = g; o[2] = if self.loud { g } else { [0.0; 2] };
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> {
        self.v = sized(words(s).map(|w| { let bare = w.trim_end_matches(['~', '!']); let t = token(bare).map_err(|_| format!("\"{w}\" is not a step; write a note such as 7 or d#4, with ~ after it to slide and ! to stress, - for a rest or . to hold"))?;
            if bare != w && !matches!(t, Tok::Note(_)) { return Err(format!("\"{w}\": only notes can slide or be stressed")); } Ok((t, w[bare.len()..].contains('~'), w[bare.len()..].contains('!'))) }).collect::<Result<Vec<_>, String>>()?, 128)?; Ok(())
    }
    fn step(&self) -> Option<usize> { self.w.on.then(|| self.w.k.max(0) as usize) }
}

/// The scale menu here starts with the friendliest scale, so its numbers differ from those of `Quantize`.
fn scale(k: f32) -> f32 { [5.0, 1.0, 2.0, 3.0, 4.0, 0.0, 6.0, 7.0, 8.0][(k as usize).min(8)] }

#[derive(Default)] pub struct ShiftMelody { v: Vec<[f32; 2]>, w: Pace, r: Rand, s: Struck, seed: Option<u32>, value: f32, note: Option<f32>, on: bool }
dsp!(ShiftMelody, |s, n, p, i, o| {
    // steps, change, rests, scale, root, lowest, range, length, variation
    let seed = n.seed.wrapping_add(p[8] as u32 * 977); if s.seed != Some(seed) { s.seed = Some(seed); s.r = Rand::default(); s.v = (0..64).map(|_| [s.r.next(seed), s.r.next(seed)]).collect(); }
    let hit = s.w.go(n, i[0], i[1], 4.0, 0.0); if !s.w.on { s.on = false; }
    if hit {
        let k = s.w.at(p[0].clamp(1.0, 64.0) as usize); if s.r.next(seed) < p[1] + i[2].mono(0.0) { s.v[k] = [s.r.next(seed), s.r.next(seed)]; } s.value = s.v[k][0]; s.on = s.v[k][1] >= p[2];
        // A rest keeps the note before it, so that its tail does not change.
        if s.on || s.note.is_none() { s.note = Some(fit(n, p[5] + s.value * p[6].max(0.0) * 12.0, scale(p[3]), p[4])); }
    }
    o[0] = [s.note.unwrap_or(p[5]) / 12.0; 2]; o[1] = s.s.out(s.on && s.w.open(p[7]), hit && s.on); o[2] = [s.value; 2];
});

const ROWS: usize = 8;
type World = [u32; ROWS];
/// One generation. The edges are joined, so that nothing falls off.
pub fn live(w: &World, cols: usize) -> World {
    let on = |r: usize, c: usize| (w[r % ROWS] >> (c % cols) & 1) as usize; let mut v = [0; ROWS];
    for r in 0..ROWS { for c in 0..cols { let mut k = 0; for a in [ROWS - 1, 0, 1] { for b in [cols - 1, 0, 1] { if (a, b) != (0, 0) { k += on(r + a, c + b); } } } if k == 3 || k == 2 && on(r, c) == 1 { v[r] |= 1 << c; } } } v
}
#[derive(Default)] pub struct LifeSteps { c: World, past: [World; 6], w: Pace, r: Rand, s: Struck, key: Option<(u32, usize, i32)>, again: Edge, runs: u32, fresh: bool, on: bool, note: Option<f32> }
impl LifeSteps { fn sow(&mut self, cols: usize, part: f32, seed: u32) { for r in &mut self.c { for c in 0..cols { if self.r.next(seed) < part { *r ^= 1 << c; } } } } }
dsp!(LifeSteps, |s, n, p, i, o| {
    // steps, fill, runs, scale, root, lowest, length, variation
    let seed = n.seed.wrapping_add(p[7] as u32 * 977); let cols = p[0].clamp(3.0, 32.0) as usize; let part = p[1].clamp(5.0, 90.0) * 0.01; let key = (seed, cols, p[1] as i32);
    // The same start gives the same music again, also after a restart.
    if s.again.up(i[1].mono(0.0)) || s.key != Some(key) { s.key = Some(key); s.r = Rand::default(); s.c = [0; ROWS]; s.past = [[0; ROWS]; 6]; s.runs = 0; s.fresh = true; s.sow(cols, part, seed); }
    let hit = s.w.go(n, i[0], i[1], 4.0, 0.0); if !s.w.on { s.on = false; }
    if hit {
        let k = s.w.at(cols);
        if k == 0 && !s.fresh { s.runs += 1; if s.runs % p[2].max(1.0) as u32 == 0 { let old = s.c; s.c = live(&old, cols); s.past.rotate_right(1); s.past[0] = old; if s.c == [0; ROWS] { s.sow(cols, part, seed); } else if s.past.contains(&s.c) { s.sow(cols, 0.12, seed); } } } s.fresh = false;
        let mut up = [0; ROWS]; let mut m = 0; for r in 0..ROWS { if s.c[r] >> k & 1 == 1 { up[m] = r; m += 1; } } s.on = m > 0;
        // Of several cells in a column another one plays in each run.
        if m > 0 { let row = up[(s.runs as usize + k) % m]; let mut left = row; let mut v = p[5]; for _ in 0..ROWS * 12 { if (fit(n, v, scale(p[3]), p[4]) - v).abs() < 0.01 { if left == 0 { break; } left -= 1; } v += 1.0; } s.note = Some(v); }
    }
    o[0] = [s.note.unwrap_or(p[5]) / 12.0; 2]; o[1] = s.s.out(s.on && s.w.open(p[6]), hit && s.on); o[2] = [s.c.iter().map(|r| r.count_ones()).sum::<u32>() as f32 / (ROWS * cols) as f32; 2];
});

#[derive(Clone, Copy)] enum Cut { /** Slice from 0, backwards, and how often. Without a number it is any slice. */ Hit(Option<u32>, bool, u8), Rest, Keep }
#[derive(Default)] pub struct BreakSteps { v: Vec<Cut>, w: Pace, r: Rand, s: Struck, on: bool, tied: bool, slice: u32, back: bool, rolls: u8, roll: i32 }
impl Dsp for BreakSteps {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // order, slices, chaos, seconds, beats, length
        let len = self.v.len(); if len == 0 { return; } let hit = self.w.go(n, i[0], i[1], 4.0, 0.0); let mut new = false; let many = p[1].clamp(1.0, 128.0) as u32; if !self.w.on { self.on = false; }
        if hit {
            let k = self.w.at(len); match self.v[k] { Cut::Hit(s, back, rolls) => { let odd = self.r.next(n.seed) < p[2]; let any = (self.r.next(n.seed) * many as f32) as u32; self.slice = if odd { any } else { s.unwrap_or(any) }; self.back = back; self.rolls = rolls; self.on = true; new = true; } Cut::Rest => self.on = false, Cut::Keep => self.rolls = 1 }
            self.tied = matches!(self.v[(k + 1) % len], Cut::Keep); self.roll = 0;
        }
        // The hits of a roll share the step. The last one may ring on.
        let u = self.w.f * self.rolls.max(1) as f32; let r = (u as i32).min(self.rolls.max(1) as i32 - 1); if self.on && r > self.roll { self.roll = r; new = true; } let last = r + 1 >= self.rolls as i32;
        let open = if self.rolls < 2 || self.w.wired && self.w.len == 0.0 { self.w.open(p[5]) } else { u - (r as f32) < p[5] };
        let fit = if p[3] > 0.0 { (p[3] as f64 / (p[4].max(1.0) as f64 * n.beats)).clamp(0.125, 8.0) as f32 } else { 1.0 };
        o[0] = [(self.slice % many) as f32 / many as f32; 2]; o[1] = self.s.out(self.on && (open || self.tied && last), new); o[2] = [if self.back { -fit } else { fit }; 2];
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> {
        self.v = sized(words(s).map(|w| { let bad = || format!("\"{w}\" is not a slice; write numbers from 1, 3r for backwards, 3*4 for a roll, ? for any, - for a rest or . to ring on"); if w == "-" { return Ok(Cut::Rest); } if w == "." { return Ok(Cut::Keep); }
            let (a, rolls) = match w.split_once('*') { Some((a, b)) => (a, b.parse::<u8>().ok().filter(|b| (1..=16).contains(b)).ok_or_else(|| format!("\"{w}\": a roll has 1 to 16 hits, such as 3*4"))?), None => (w, 1) };
            let (a, back) = match a.strip_suffix('r') { Some(a) => (a, true), None => (a, false) }; if a == "?" { return Ok(Cut::Hit(None, back, rolls)); } let k = a.parse::<u32>().ok().filter(|k| (1..=128).contains(k)).ok_or_else(bad)?; Ok(Cut::Hit(Some(k - 1), back, rolls)) }).collect::<Result<Vec<_>, String>>()?, 256)?; Ok(())
    }
    fn step(&self) -> Option<usize> { self.w.on.then(|| self.w.k.max(0) as usize) }
}

/// `k` is the place in the written melody that plays now. The next place is any that follows the same few notes.
#[derive(Default)] pub struct Markov { v: Vec<Tok>, w: Pace, r: Rand, s: Struck, again: Edge, k: Option<usize>, next: usize, on: bool, note: f32 }
impl Markov {
    fn follow(&mut self, memory: usize, surprise: f32, seed: u32) -> usize {
        let len = self.v.len(); let Some(k) = self.k else { return 0 }; let k = k % len; if self.r.next(seed) < surprise { return (self.r.next(seed) * len as f32) as usize % len; }
        let fits = |j: usize| (0..memory).all(|m| self.v[(j + len * 8 - m) % len] == self.v[(k + len * 8 - m) % len]); let many = (0..len).filter(|j| fits(*j)).count().max(1); let pick = (self.r.next(seed) * many as f32) as usize; ((0..len).filter(|j| fits(*j)).nth(pick).unwrap_or(k) + 1) % len
    }
}
impl Dsp for Markov {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // notes, memory, surprise, semitones, length, variation
        if self.v.is_empty() { return; } let hit = self.w.go(n, i[0], i[1], 4.0, 0.0); let mut new = false; if self.again.up(i[1].mono(0.0)) { self.k = None; } if !self.w.on { self.on = false; }
        if hit {
            // One step ahead, so that a note knows whether it will be held.
            let seed = n.seed.wrapping_add(p[5] as u32 * 977); let memory = p[1].clamp(0.0, 6.0) as usize; if self.k.is_none() { self.next = 0; } self.k = Some(self.next % self.v.len()); self.next = self.follow(memory, p[2], seed);
            match self.v[self.k.unwrap_or(0)] { Tok::Note(v) => { self.note = v; self.on = true; new = true; } Tok::Rest => self.on = false, Tok::Keep => {} }
        }
        let tied = self.v[self.next % self.v.len()] == Tok::Keep; o[0] = [(self.note + p[3]) / 12.0; 2]; o[1] = self.s.out(self.on && (tied || self.w.open(p[4])), new);
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { let v = sized(words(s).map(token).collect::<Result<Vec<_>, String>>()?, 256)?; if !v.iter().any(|t| matches!(t, Tok::Note(_))) { return Err("write at least one note to learn from".into()); } self.v = v; self.k = None; Ok(()) }
}
