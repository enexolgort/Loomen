//! Shares the work of one grid among several processor cores. Modules in a circle of wires need each other's last
//! sample, so they form one unit and stay together. Every other module is a unit of its own that works out a whole slice
//! as soon as the modules feeding it are done. The result is the same to the last bit, however many cores help.
use super::*;
use std::sync::{Condvar, Mutex, RwLock, atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed}};
use std::time::Instant;

/// A helper has to be worth waking up: one for each so many seconds of work in a slice.
const WORTH: f64 = 0.0006;
const MOST: usize = 8;

/// Which modules belong together, who feeds whom, and how many units each one waits for.
#[derive(Default)] pub struct Plan { units: Vec<Vec<usize>>, feeds: Vec<Vec<usize>>, waits: Vec<usize>, /** Seconds of work in the last slice. */ busy: f64, /** Fixes the number of cores, for tests. */ pub crew: Option<usize> }

impl Plan {
    /// `from` lists the inputs of each module, in the order of `order`: walked backwards, that order finds the circles.
    pub fn new(from: &[Vec<usize>], crew: Option<usize>) -> Plan {
        let n = from.len(); let mut to = vec![vec![]; n]; for (k, f) in from.iter().enumerate() { for a in f { to[*a].push(k); } }
        let mut unit = vec![usize::MAX; n]; let mut units: Vec<Vec<usize>> = vec![];
        for k in (0..n).rev() { if unit[k] != usize::MAX { continue; } let u = units.len(); unit[k] = u; let (mut all, mut stack) = (vec![], vec![k]);
            while let Some(k) = stack.pop() { all.push(k); for t in &to[k] { if unit[*t] == usize::MAX { unit[*t] = u; stack.push(*t); } } } all.sort(); units.push(all); }
        let mut feeds = vec![vec![]; units.len()]; let mut waits = vec![0; units.len()];
        for (k, t) in to.iter().enumerate() { for t in t { let (a, b) = (unit[k], unit[*t]); if a != b && !feeds[a].contains(&b) { feeds[a].push(b); waits[b] += 1; } } }
        Plan { units, feeds, waits, busy: 0.0, crew }
    }
    fn crew(&self) -> usize { static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        self.crew.unwrap_or_else(|| ((self.busy / WORTH) as usize + 1).min(*CORES.get_or_init(|| (std::thread::available_parallelism().map_or(1, |n| n.get()) / 2).clamp(1, MOST)))) }
}

/// What is the same for all modules during one slice.
struct Slice<'a> { n: usize, voices: &'a [Voice], /** The sample from which each voice rests. */ rest: &'a [usize], beat: &'a [f64], beats: f64 }

/// Where a wire comes from: a finished module, or one of the same unit, whose sample may be the one before.
enum Src<'a> { Far(std::sync::RwLockReadGuard<'a, Vec<St>>, usize), Own(usize, usize, bool), Silent }

/// Works out one unit. The waves hold every output of every voice, one after the other.
fn work(ms: &mut [(usize, &mut Module)], waves: &[RwLock<Vec<St>>], c: &Slice) {
    let (n, nv) = (c.n, c.voices.len());
    let mut own: Vec<Vec<St>> = ms.iter().map(|(k, m)| { let mut w = std::mem::take(&mut *waves[*k].write().unwrap()); w.clear(); w.resize(n * nv * m.outs, [0.0; 2]); w }).collect();
    let outs: Vec<usize> = ms.iter().map(|m| m.1.outs).collect();
    let last: Vec<Vec<[St; OUTS]>> = ms.iter().map(|m| m.1.last.clone()).collect();
    let src: Vec<Vec<(usize, Src)>> = ms.iter().enumerate().map(|(j, (_, m))| m.from.iter().enumerate().filter_map(|(i, f)| f.map(|(a, b)| (i, match ms.iter().position(|m| m.0 == a) {
        Some(q) if b < outs[q] => Src::Own(q, b, q >= j), None => { let g = waves[a].read().unwrap(); if (b + 1) * n * nv <= g.len() { Src::Far(g, b) } else { Src::Silent } } _ => Src::Silent }))).collect()).collect();
    let mut set: Vec<([f32; 32], bool)> = ms.iter().map(|(_, m)| { let mut p = [0.0; 32]; for (p, x) in p.iter_mut().zip(&m.new) { *p = *x; } (p, m.old != m.new) }).collect();
    for s in 0..n {
        let t = (s + 1) as f32 / n as f32;
        for (j, (_, m)) in ms.iter_mut().enumerate() {
            let np = m.new.len().min(32); let (p, moves) = &mut set[j]; if *moves { for i in 0..np { if m.glide[i] { p[i] = m.old[i] + (m.new[i] - m.old[i]) * t; } } }
            let ext = m.ext.as_ref().map_or([0.0; 2], |x| [0usize, 1].map(|c| x.ch.get(c).or(x.ch.first()).and_then(|c| if x.sliced { c.v.get(s) } else { c.v.last() }).copied().unwrap_or(0.0)));
            for v in 0..nv {
                // Voices nobody plays rest, except the first, which sequencers use.
                if v > 0 && (m.once || s >= c.rest[v]) { continue; }
                let mut i = [In::default(); INS];
                for (k, f) in &src[j] {
                    let get = |v: usize| match f { Src::Silent => [0.0; 2], Src::Far(g, b) => g[(b * nv + v) * n + s], Src::Own(q, b, false) => own[*q][(b * nv + v) * n + s], Src::Own(q, b, true) => if s > 0 { own[*q][(b * nv + v) * n + s - 1] } else { last[*q][v][*b] } };
                    i[*k].on = true; i[*k].v = if m.once { let mut x = [0.0; 2]; for w in 0..nv { let y = get(w); x[0] += y[0]; x[1] += y[1]; } x } else { get(v) };
                }
                let vo = &c.voices[v]; let mut note = vo.note; if vo.dip && s == 0 { note.gate = 0.0; }
                let now = Now { note, beat: c.beat[s], beats: c.beats, ext, seed: m.id.wrapping_mul(64) + v as u32 };
                let mut o = [[0.0; 2]; OUTS]; if m.thru { o[0] = i[0].v; } else { m.dsp[v].tick(&now, &p[..np], &i, &mut o); }
                // A module that blows up starts again instead of silencing everything after it.
                if o.iter().flatten().any(|x| !x.is_finite() || x.abs() > 1e6) { o = [[0.0; 2]; OUTS]; m.dsp[v] = (m.make)(); for (k, s) in &m.texts { let _ = m.dsp[v].text(*k, s); } }
                for b in 0..outs[j] { own[j][(b * nv + v) * n + s] = o[b]; }
            }
        }
    }
    drop(src);
    for ((k, m), w) in ms.iter_mut().zip(own) {
        if n > 0 { for (v, l) in m.last.iter_mut().enumerate() { for b in 0..m.outs { l[b] = w[(b * nv + v) * n + n - 1]; } } }
        m.block = (0..m.outs).map(|b| { let mut x = w[b * nv * n..][..n].to_vec(); for v in 1..nv { for (x, y) in x.iter_mut().zip(&w[(b * nv + v) * n..][..n]) { x[0] += y[0]; x[1] += y[1]; } } x }).collect();
        *waves[*k].write().unwrap() = w;
    }
}

/// Lets everyone go home, also when one of them fails: nobody may wait for work that never comes.
struct Leave<'a> { gate: &'a (Mutex<(Vec<usize>, usize)>, Condvar) }
impl Drop for Leave<'_> { fn drop(&mut self) { if std::thread::panicking() { if let Ok(mut q) = self.gate.0.lock() { q.1 = 0; } self.gate.1.notify_all(); } } }

impl Grid {
    pub(super) fn run(&mut self, n: usize, bpm: f64) -> [Vec<f32>; 2] {
        let per = bpm / 60.0 * DT as f64; let beat: Vec<f64> = (0..n).map(|_| { let b = self.beat; self.beat += per; b }).collect();
        let rest: Vec<usize> = self.voices.iter_mut().map(|v| { let mut r = usize::MAX; for s in 0..n { if v.note.gate < 0.5 { v.quiet += DT; } if v.quiet > 12.0 { r = r.min(s); } } r }).collect();
        for m in &mut self.mods { if m.old.len() != m.new.len() { m.old = m.new.clone(); } }
        let c = Slice { n, voices: &self.voices, rest: &rest, beat: &beat, beats: 60.0 / bpm };
        let (plan, waves) = (&self.plan, &self.waves); let mut mods: Vec<Option<&mut Module>> = self.mods.iter_mut().map(Some).collect();
        let jobs: Vec<Mutex<Vec<(usize, &mut Module)>>> = plan.units.iter().map(|u| Mutex::new(u.iter().map(|k| (*k, mods[*k].take().unwrap())).collect())).collect();
        let waits: Vec<AtomicUsize> = plan.waits.iter().map(|w| AtomicUsize::new(*w)).collect(); let busy = AtomicU64::new(0);
        // What is ready to be worked on, and how many units are not finished yet.
        let gate = (Mutex::new(((0..jobs.len()).filter(|u| plan.waits[*u] == 0).collect::<Vec<_>>(), jobs.len())), Condvar::new());
        let help = || {
            let _leave = Leave { gate: &gate }; let mut mine: Option<usize> = None; let mut spent = 0;
            loop {
                let u = match mine.take() { Some(u) => u, None => { let mut q = gate.0.lock().unwrap(); loop { if q.1 == 0 { busy.fetch_add(spent, Relaxed); return; } if let Some(u) = q.0.pop() { break u; } q = gate.1.wait(q).unwrap(); } } };
                let t = Instant::now(); work(&mut jobs[u].lock().unwrap(), waves, &c); spent += t.elapsed().as_nanos() as u64;
                // Go on with the first unit that became ready, while its input is still at hand, and offer the others.
                let ready: Vec<usize> = plan.feeds[u].iter().copied().filter(|f| waits[*f].fetch_sub(1, std::sync::atomic::Ordering::AcqRel) == 1).collect();
                mine = ready.first().copied(); let mut q = gate.0.lock().unwrap(); q.1 = q.1.saturating_sub(1); q.0.extend(ready.iter().skip(1));
                if q.1 == 0 { gate.1.notify_all(); } else { for _ in ready.iter().skip(1) { gate.1.notify_one(); } }
            }
        };
        let crew = plan.crew().min(jobs.len()); if crew < 2 { help(); } else { std::thread::scope(|s| { for _ in 1..crew { s.spawn(help); } help(); }); }
        drop(jobs); self.plan.busy = busy.into_inner() as f64 * 1e-9;
        let mut out = [vec![0.0; n], vec![0.0; n]]; for m in self.mods.iter().filter(|m| m.is_out && !m.thru) { for (s, x) in m.block[0].iter().enumerate() { out[0][s] += x[0]; out[1][s] += x[1]; } }
        for v in &mut self.voices { v.dip = false; } for m in &mut self.mods { m.old = m.new.clone(); }
        out
    }
}
