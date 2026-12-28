//! A small jazz band: chords, a bass and a soloist that all read the same chart.
use super::*;

/// Moves three voices from one chord to the next by the shortest way.
fn voice(pcs: [i32; 3], was: Option<[i32; 3]>, middle: i32) -> [i32; 3] {
    let (mut best, mut least) = ([middle; 3], f32::MAX); let near = |pc: i32| (-2..=2).map(move |o| middle + (pc - middle).rem_euclid(12) + o * 12).filter(move |v| (v - middle).abs() <= 15);
    for a in near(pcs[0]) { for b in near(pcs[1]) { for c in near(pcs[2]) {
        let mut v = [a, b, c]; v.sort(); let gap = |d: i32| match d { 0 => 20.0, 1 => 4.0, 2 => 0.5, _ => 0.0 };
        // Close notes rub, wide chords fall apart, and all of it should stay around the centre.
        let mut cost = gap(v[1] - v[0]) + gap(v[2] - v[1]) + (v[2] - v[0] - 14).max(0) as f32 * 1.5 + ((a + b + c) as f32 / 3.0 - middle as f32).abs() * 0.6;
        if let Some(w) = was { cost += v.iter().zip(w).map(|(a, b)| (a - b).abs() as f32).sum::<f32>(); } if cost < least { least = cost; best = v; }
    } } } best
}

#[derive(Default)] pub struct ChordSteps { c: Chart, w: Pace, key: Option<(usize, i32, bool)>, v: Option<[i32; 3]>, fresh: Edge }
impl Dsp for ChordSteps {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // chords, beats, centre, root, open
        if self.c.v.is_empty() { return; } if self.fresh.up(i[1].mono(0.0)) { self.v = None; self.key = None; } self.w.go(n, i[0], i[1], 1.0, 0.0);
        let k = if i[0].on { self.w.at(self.c.v.len()) } else { self.c.at((n.beat - self.w.from) / p[1].max(1.0) as f64).0 };
        let key = (k, p[2] as i32, p[3] > 0.5); if self.key != Some(key) { self.key = Some(key); let h = &self.c.v[k].2; self.v = Some(voice(if key.2 { h.full } else { h.three }, self.v, key.1)); }
        if let Some(v) = self.v { for (k, (o, v)) in o.iter_mut().zip(v).enumerate() { *o = [(v - if k == 0 && p[4] > 0.5 { 12 } else { 0 }) as f32 / 12.0; 2]; } }
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.c = Chart::read(s)?; self.key = None; Ok(()) }
}

#[derive(Default)] pub struct WalkingBass { c: Chart, w: Pace, r: Rand, s: Struck, v: Option<i32>, up: bool, skip: bool, second: bool }
impl WalkingBass {
    fn next(&mut self, beats: f64, p: &[f32], seed: u32) -> i32 {
        let (low, high) = (p[2] as i32, p[2] as i32 + 21); let x = self.w.k as f64 / beats; let (k, into) = self.c.at(x); let (_, len, h) = self.c.v[k]; let left = ((len - into) * beats - 1e-4).ceil() as i32; let first = into * beats < 1.0 - 1e-4;
        let v = self.v.unwrap_or(low + 7); let dice = |s: &mut Rand| s.next(seed); let same = self.c.v[(k + self.c.v.len() - 1) % self.c.v.len()].2 == h;
        if first && (!same || self.v.is_none() || dice(&mut self.r) < 0.5) { return place(h.bass, v, low, high); }
        // Where the line is going: the bass note of the next chord.
        let ahead = self.c.at(x + left as f64 / beats).0; let to = place(self.c.v[ahead].2.bass, v, low, high);
        if left <= 1 {
            let side = if v < to || v == to && self.up { -1 } else { 1 }; let half = dice(&mut self.r) < p[3]; let step = |s: i32| if half { to + s } else { snap(h.scale & !(1 << to.rem_euclid(12)), to + s, s) };
            let mut t = step(side); if t == v { t = step(-side); } if t < low { t = step(1); } if t > high + 1 { t = step(-1); } return t;
        }
        // Every note in reach gets points; the best one wins. A little chance keeps the line from repeating itself.
        let strong = ((into * beats).round() as i32) % 2 == 0; let (mut best, mut most) = (v, f32::MIN);
        for t in v - 7..=v + 7 {
            if t < low || t > high || t == v { continue; } let d = (t - v).abs(); let mut s = dice(&mut self.r) * 1.6;
            s += if has(h.tones, t) { if strong { 2.0 } else { 1.0 } } else if has(h.scale, t) { if strong { 0.0 } else { 0.9 } } else { -3.0 }; if d > 4 { s -= (d - 4) as f32 * 0.5; } if (t > v) == self.up { s += 0.8; }
            // It must still get to the next chord in time, and not be there too early.
            s -= ((t - to).abs() - 3 * (left - 1)).max(0) as f32 * 0.6; if t == to { s -= 1.2; } s -= ((t - low - 10).abs() - 8).max(0) as f32 * 0.4; if s > most { most = s; best = t; }
        } best
    }
}
impl Dsp for WalkingBass {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // chords, beats, lowest, half steps, skips, length, variation
        if self.c.v.is_empty() { return; } let mut hit = self.w.go(n, i[0], i[1], 1.0, 0.0); let seed = n.seed.wrapping_add(p[6] as u32 * 977);
        if hit { let v = self.next(p[1].max(1.0).floor() as f64, p, seed); self.up = self.v.is_none_or(|w| if v == w { self.up } else { v > w }); self.v = Some(v); self.skip = self.r.next(seed) < p[4]; self.second = false; }
        // The short note comes on the last third of the beat, as in swing.
        let late = 2.0 / 3.0; let skip = self.skip && !(self.w.wired && self.w.len == 0.0); if skip && self.w.f >= late && !self.second { self.second = true; hit = true; }
        let on = if skip { self.w.on && (self.w.f < p[5].min(0.55) || self.w.f >= late && self.w.f < late + p[5] * 0.3) } else { self.w.open(p[5]) };
        o[0] = [self.v.unwrap_or(p[2] as i32) as f32 / 12.0; 2]; o[1] = self.s.out(on, hit);
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.c = Chart::read(s)?; Ok(()) }
    fn step(&self) -> Option<usize> { self.w.on.then(|| self.w.k.max(0) as usize) }
}

const IDEA: usize = 256;
/// `idea` holds one phrase: which slots sound, and how many notes of the scale to move there.
#[derive(Default)] pub struct Improviser { c: Chart, w: Pace, r: Rand, s: Struck, idea: Vec<(bool, i8)>, shape: (usize, usize), answered: bool, turn: i32, v: Option<i32>, on: bool, level: f32 }
impl Improviser {
    fn think(&mut self, len: usize, notes: usize, p: &[f32], seed: u32) {
        let shape = (len, notes); let answer = self.shape == shape && !self.answered && self.r.next(seed) < p[5]; self.answered = answer; self.shape = shape; let r = |s: &mut Rand| s.next(seed); let busy = p[3].clamp(0.0, 1.0);
        // An answer starts like the question, sometimes upside down, and ends in its own way.
        let from = if answer { self.turn = if r(&mut self.r) < 0.3 { -self.turn } else { self.turn }; len * 5 / 8 } else { self.turn = 1; 0 };
        let mut way = if r(&mut self.r) < 0.5 { 1.0 } else { -1.0 }; let mut was = false; let breath = (len / 5).max(1);
        for k in from..len {
            let strong = k % notes == 0; let chance = if k + breath >= len { busy * busy * busy * 0.5 } else { (busy * if strong { 0.95 } else { 1.05 } + if was { 0.12 } else { -0.05 }).max(busy * 0.5) };
            was = busy > 0.0 && r(&mut self.r) < chance; if r(&mut self.r) < 0.28 { way = -way; }
            let far = if r(&mut self.r) < p[4] * 0.6 { 2.0 + (r(&mut self.r) * 3.0).floor() } else if r(&mut self.r) < 0.15 { 2.0 } else { 1.0 }; self.idea[k] = (was, (way * far) as i8);
        }
        if busy > 0.0 && !self.idea[..len].iter().any(|x| x.0) { self.idea[0].0 = true; }
    }
}
impl Dsp for Improviser {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // chords, beats, notes, busy, leaps, answers, phrase, centre, reach, swing, length, variation
        if self.c.v.is_empty() { return; } if self.idea.is_empty() { self.idea = vec![(false, 1); IDEA]; self.turn = 1; } let notes = p[2].clamp(1.0, 6.0) as usize; let bar = p[1].max(1.0) as usize * notes; let len = bar * (p[6].max(1.0) as usize).min(IDEA / bar);
        let hit = self.w.go(n, i[0], i[1], notes as f64, if notes % 2 == 0 { p[9] } else { 0.0 }); let mut new = false;
        if hit {
            let seed = n.seed.wrapping_add(p[11] as u32 * 977); let q = self.w.at(len); if q == 0 || self.shape != (len, notes) { self.think(len, notes, p, seed); } let (on, step) = self.idea[q]; self.on = on; new = on;
            if on {
                let h = self.c.v[self.c.at(self.w.k as f64 / bar as f64).0].2; let (middle, reach) = (p[7] as i32, p[8].max(6.0) as i32); let was = self.v.unwrap_or(middle); let mut step = step as i32 * self.turn;
                if was + step * 2 > middle + reach { step = -step.abs(); } else if was + step * 2 < middle - reach { step = step.abs(); }
                // Notes on the beat and before a rest belong to the chord. The others pass between them.
                let mut v = stride(h.scale, was, step); let last = q + 1 >= len || !self.idea[q + 1].0; if q % notes == 0 || last { v = snap(h.tones, v, step); if v == was { v = stride(h.tones, was, step.signum()); } }
                while v > middle + reach { v -= 12; } while v < middle - reach { v += 12; } self.v = Some(v);
                self.level = (0.55 + 0.25 * self.r.next(seed) + if step > 1 { 0.12 } else { 0.0 } + if last { 0.08 } else { 0.0 }).min(1.0);
            }
        }
        o[0] = [self.v.unwrap_or(p[7] as i32) as f32 / 12.0; 2]; o[1] = self.s.out(self.on && self.w.open(p[10]), new); o[2] = [self.level; 2];
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.c = Chart::read(s)?; Ok(()) }
    fn step(&self) -> Option<usize> { self.w.on.then(|| self.w.k.max(0) as usize) }
}
#[cfg(test)] pub fn voiced(a: [i32; 3], was: Option<[i32; 3]>) -> [i32; 3] { voice(a, was, 0) }
