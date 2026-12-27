//! Modules that work with pitch.
use super::*;

#[derive(Default)] pub struct Octaves; dsp!(Octaves, |s, n, p, i, o| { let (x, k) = (i[0].or(n.note.pitch), (p[0] + i[1].mono(0.0).clamp(-10.0, 10.0)).round()); o[0] = both(|c| x[c] + k); });
#[derive(Default)] pub struct Ratio; dsp!(Ratio, |s, n, p, i, o| { let x = i[0].or(n.note.pitch); let r = (p[0].max(1.0) / p[1].max(1.0)).log2(); o[0] = both(|k| x[k] + r); });
#[derive(Default)] pub struct Stretch; dsp!(Stretch, |s, n, p, i, o| { let x = i[0].or(n.note.pitch); let r = p[1] / 12.0; o[0] = both(|k| (x[k] - r) * p[0] + r); });
#[derive(Default)] pub struct Bend; dsp!(Bend, |s, n, p, i, o| { let x = i[0].or(n.note.pitch); let b = (p[0] + i[1].mono(0.0)).clamp(-1.0, 1.0) * p[1] / 12.0; o[0] = both(|k| x[k] + b); });
#[derive(Default)] pub struct ToHertz; dsp!(ToHertz, |s, n, p, i, o| { let x = i[0].or(n.note.pitch); let top = p[0].max(1.0); o[0] = both(|k| hz(x[k]) / top); o[1] = both(|k| (hz(x[k]) / top).log2()); });

pub const CHORDS: &str = "major minor diminished augmented sus2 sus4 major7 minor7 dominant7 fourths fifths";
#[derive(Default)] pub struct Chord;
dsp!(Chord, |s, n, p, i, o| {
    let mut c = [[0.0, 4.0, 7.0], [0.0, 3.0, 7.0], [0.0, 3.0, 6.0], [0.0, 4.0, 8.0], [0.0, 2.0, 7.0], [0.0, 5.0, 7.0], [0.0, 4.0, 11.0], [0.0, 3.0, 10.0], [0.0, 4.0, 10.0], [0.0, 5.0, 10.0], [0.0, 7.0, 12.0]][(p[0] as usize).min(10)];
    // Each inversion lifts the lowest note above the others. Fifths already span an octave, so there it goes up by two.
    for _ in 0..p[1].clamp(0.0, 5.0) as i32 { let up = if c[2] - c[0] >= 12.0 { 24.0 } else { 12.0 }; c = [c[1], c[2], c[0] + up]; }
    let x = i[0].or(n.note.pitch); for (o, c) in o.iter_mut().zip(c) { *o = both(|k| x[k] + c / 12.0); }
});

#[derive(Default)] pub struct OwnScale;
dsp!(OwnScale, |s, n, p, i, o| {
    let x = i[0].or(n.note.pitch); o[0] = both(|k| {
        let v = x[k].clamp(-20.0, 20.0) * 12.0; let near = v.round(); let side = if v < near { -1 } else { 1 };
        // Looks at the nearest semitone first, then further out on both sides in turn.
        for d in 0..=12 { for c in [near as i32 + d * side, near as i32 - d * side] { if p[c.rem_euclid(12) as usize] > 0.5 { return c as f32 / 12.0; } } } x[k]
    });
});

/// Reads semitones separated by spaces or commas.
fn semitones(t: &str) -> Result<f32, String> { t.parse::<f32>().ok().filter(|v| v.abs() <= 120.0).ok_or_else(|| format!("\"{t}\" is not a number of semitones")) }
fn words(s: &str) -> impl Iterator<Item = &str> { s.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()) }

#[derive(Default)] pub struct Arpeggio { notes: Vec<f32>, w: March, e: Edge, r: Rand, pick: f32, v: f32 }
impl Dsp for Arpeggio {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // notes, order, octaves, only while a key is down
        let c = i[1].mono(auto_clock(n)); let len = self.notes.len() * p[2].clamp(1.0, 5.0) as usize; if len == 0 { return; }
        let turn = if p[1] as i32 == 2 { (2 * len - 2).max(1) } else { len }; let k = self.w.go(c, i[2].mono(n.note.gate), turn);
        if self.e.up(c) { self.pick = self.r.next(n.seed); }
        let at = match p[1] as i32 { 0 => k, 1 => len - 1 - k, 2 => if k < len { k } else { turn - k }, _ => ((self.pick * len as f32) as usize).min(len - 1) };
        let on = self.w.on() && (p[3] < 0.5 || n.note.gate > 0.5); if on { self.v = self.notes[at % self.notes.len()] / 12.0 + (at / self.notes.len()) as f32; }
        let x = i[0].or(n.note.pitch); o[0] = both(|k| x[k] + self.v); o[1] = [if on { c } else { 0.0 }; 2];
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { let v = words(s).take(64).map(semitones).collect::<Result<Vec<f32>, String>>()?; if v.is_empty() { return Err("write at least one note, such as 0 4 7".into()); } self.notes = v; Ok(()) }
}

#[derive(Clone, Copy, PartialEq)] enum Step { Note(f32), Rest, Keep }
#[derive(Default)] pub struct LongSteps { steps: Vec<Step>, w: March, sounding: bool, v: f32 }
impl Dsp for LongSteps {
    fn tick(&mut self, n: &Now, _p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        let c = i[0].mono(auto_clock(n)); let len = self.steps.len(); if len == 0 { return; } let k = self.w.go(c, i[1].mono(0.0), len);
        if !self.w.on() { self.sounding = false; } else { match self.steps[k] { Step::Note(v) => { self.v = v; self.sounding = true; } Step::Rest => self.sounding = false, Step::Keep => {} } }
        // A note that is held by the next step does not close with the clock.
        let tied = self.steps[(k + 1) % len] == Step::Keep; o[0] = [self.v / 12.0; 2]; o[1] = [if self.sounding { if tied { 1.0 } else { c } } else { 0.0 }; 2];
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> {
        let v = words(s).map(|t| match t { "-" => Ok(Step::Rest), "." => Ok(Step::Keep), _ => semitones(t).map(Step::Note).map_err(|e| format!("{e}; use - for a rest and . to hold")) }).collect::<Result<Vec<_>, String>>()?;
        if v.is_empty() { return Err("write at least one step, such as 0 3 - 7".into()); } if v.len() > 64 { return Err(format!("{} steps are too many, 64 is the most", v.len())); } self.steps = v; Ok(())
    }
}

/// Finds the pitch of a simple sound by timing how often it rises through zero.
#[derive(Default)] pub struct Detect { dc: f32, z: [f32; 2], last: f32, level: f32, armed: bool, since: f32, t: [f32; 3], good: u32, v: Option<f32> }
dsp!(Detect, |s, n, p, i, o| {
    // highest note, glide, quietest level
    let x = i[0].mono(0.0); s.dc += (x - s.dc) * 0.0013; let c = 1.0 - (-TURN * p[0].clamp(50.0, 8000.0) * DT).exp(); s.z[0] += (x - s.dc - s.z[0]) * c; s.z[1] += (s.z[0] - s.z[1]) * c; let y = s.z[1];
    s.level = y.abs().max(s.level * 0.9998); s.since += 1.0; let heard = s.level > p[2].max(1e-4);
    // It must first swing clearly below zero, so that small wiggles do not count.
    if y < -0.25 * s.level { s.armed = true; }
    if s.armed && y >= 0.0 {
        s.armed = false; let late = if y > s.last { y / (y - s.last) } else { 0.0 }; let t = s.since - late; s.since = late;
        if heard && (4.0..RATE / 18.0).contains(&t) { s.t = [s.t[1], s.t[2], t]; s.good += 1; } else { s.good = 0; }
        // The middle one of three cycles; single wrong ones drop out.
        if s.good >= 3 { let [a, b, c] = s.t; let mid = a.max(b).min(a.min(b).max(c)); let to = (RATE / mid / 261.625_57).log2(); let v = s.v.get_or_insert(to); let k = 1.0 - (-mid * DT * 4.6 / p[1].max(1e-5)).exp(); *v += (to - *v) * k; }
    }
    s.last = y; if !heard || s.since > RATE / 18.0 { s.good = 0; }
    o[0] = [s.v.unwrap_or(0.0); 2]; o[1] = [(s.good >= 3) as u8 as f32; 2];
});
const TURN: f32 = std::f32::consts::TAU;
