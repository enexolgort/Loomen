//! Small changes in time and strength, as hands make them.
use super::*;
use std::collections::VecDeque;

/// Opens and closes later. Nothing is lost or swapped: a change waits until the one before it has happened.
#[derive(Default)] struct Later { q: VecDeque<(u64, bool, [f32; 2])>, now: u64, on: bool, v: [f32; 2] }
impl Later {
    fn put(&mut self, wait: f32, on: bool, v: [f32; 2]) { const MOST: usize = 4096; if self.q.capacity() == 0 { self.q.reserve(64); } if self.q.len() < MOST { let due = (self.now + 1 + wait.max(0.0).round() as u64).max(self.q.back().map_or(0, |e| e.0 + 1)); self.q.push_back((due, on, v)); } }
    /// True on the sample where it opens.
    fn step(&mut self) -> bool { self.now += 1; if self.q.front().is_some_and(|e| e.0 <= self.now) && let Some((_, on, v)) = self.q.pop_front() { let new = on && !self.on; self.on = on; if on { self.v = v; } new } else { false } }
}

#[derive(Default)] pub struct Strum { l: [Later; 3], was: bool, turn: bool, wait: [f32; 3], r: Rand }
dsp!(Strum, |s, n, p, i, o| {
    // seconds, order, speeds up
    let g = i[0].mono(n.note.gate) > 0.5;
    if g != s.was {
        s.was = g; if g {
            let down = match p[1] as i32 { 0 => false, 1 => true, 2 => { s.turn = !s.turn; !s.turn } _ => s.r.next(n.seed) < 0.5 };
            // The hand takes the same time over all strings, whether it speeds up or slows down.
            let first = 1.0 + p[2].clamp(-1.0, 1.0) * 0.8; let gap = p[0].clamp(0.0, 1.0) * RATE; s.wait = [0.0, gap * first, gap * 2.0]; if down { s.wait.swap(0, 2); }
        }
        for (l, w) in s.l.iter_mut().zip(s.wait) { l.put(w, g, [0.0; 2]); }
    }
    for (o, l) in o.iter_mut().zip(&mut s.l) { l.step(); *o = [l.on as u8 as f32; 2]; }
});

#[derive(Default)] pub struct Humanize { l: Later, was: bool, miss: bool, wait: f32, lean: f32, r: Rand }
dsp!(Humanize, |s, n, p, i, o| {
    // late, strength, miss, cents, variation
    let g = i[0].mono(n.note.gate) > 0.5; let seed = n.seed.wrapping_add(p[4] as u32 * 977);
    if g != s.was {
        s.was = g; if g {
            let mut r = || s.r.next(seed); let (a, b, c, d) = (r(), r(), r(), r()); let (e, f) = (r(), r()); s.miss = a < p[2];
            // People drift: they lean ahead or behind for a while, and each note differs a little on top.
            s.lean = s.lean * 0.7 + (b - 0.5) * 0.6; s.wait = (0.5 + s.lean * 0.6 + (c - 0.5) * 0.6).clamp(0.0, 1.0) * p[0].max(0.0) * RATE;
            if !s.miss { s.l.put(s.wait, true, [(1.0 - p[1].clamp(0.0, 1.0) * (d + e) * 0.5) * i[1].mono(1.0), (f * 2.0 - 1.0) * p[3] / 1200.0]); }
        } else if !s.miss { s.l.put(s.wait, false, [0.0; 2]); }
    }
    s.l.step(); o[0] = [s.l.on as u8 as f32; 2]; o[1] = [s.l.v[0]; 2]; o[2] = [s.l.v[1]; 2];
});
