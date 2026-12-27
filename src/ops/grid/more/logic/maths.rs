//! Logic with gates, and arithmetic.
use super::*;

fn bit(b: bool) -> f32 { b as u8 as f32 }
/// Folds the wired inputs into one value; without any the answer is 0.
fn wired(i: &[In; INS], f: impl Fn(f32, f32) -> f32) -> St { both(|k| i.iter().filter(|x| x.on).map(|x| x.v[k]).reduce(&f).unwrap_or(0.0)) }

// ----- logic -----
#[derive(Default)] pub struct Not; dsp!(Not, |s, n, p, i, o| { o[0] = [bit(i[0].mono(n.note.gate) <= 0.5); 2]; });
#[derive(Default)] pub struct NandNor; dsp!(NandNor, |s, n, p, i, o| { let mut on = i.iter().filter(|x| x.on).map(|x| x.mono(0.0) > 0.5); o[0] = [bit(!if p[0] < 0.5 { on.all(|x| x) } else { on.any(|x| x) }); 2]; });
#[derive(Default)] pub struct Toggle { on: bool, e: Edge, r: Edge }
dsp!(Toggle, |s, n, p, i, o| { if s.r.up(i[1].mono(0.0)) { s.on = false; } if s.e.up(i[0].mono(n.note.gate)) { s.on = !s.on; } o[0] = [bit(s.on); 2]; o[1] = [bit(!s.on); 2]; });
#[derive(Default)] pub struct Latch { on: bool }
dsp!(Latch, |s, n, p, i, o| { let (a, b) = (i[0].mono(n.note.gate) > 0.5, i[1].mono(0.0) > 0.5); s.on = match (a, b) { (true, true) => p[0] < 0.5, (true, _) => true, (_, true) => false, _ => s.on }; o[0] = [bit(s.on); 2]; });
#[derive(Default)] pub struct Counter { k: i32, e: Edge, r: Edge }
dsp!(Counter, |s, n, p, i, o| {
    // up to, start over, value from 0 to 1
    let g = i[0].mono(n.note.gate); let top = (p[0] as i32).max(1); let over = p[1] > 0.5; if s.r.up(i[1].mono(0.0)) { s.k = 0; } if s.e.up(g) { s.k = if s.k < top { s.k + 1 } else if over { 1 } else { top }; }
    s.k = s.k.min(top); o[0] = [if p[2] > 0.5 { s.k as f32 / top as f32 } else { s.k as f32 }; 2]; o[1] = [bit(s.k == top && (!over || g > 0.5)); 2];
});
#[derive(Default)] pub struct Edges { up: Edge, down: Edge, left: St, any: bool }
dsp!(Edges, |s, n, p, i, o| { let g = i[0].mono(n.note.gate); let len = (p[0] * RATE).round().max(1.0); if s.up.up(g) { s.left = [len, 0.0]; } if s.down.up(bit(g <= 0.5)) { s.left[1] = if s.any { len } else { 0.0 }; } s.any = true; for k in 0..2 { o[k] = [bit(s.left[k] > 0.5); 2]; s.left[k] = (s.left[k] - 1.0).max(0.0); } });
#[derive(Default)] pub struct Equal; dsp!(Equal, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(p[0])); o[0] = both(|k| bit((a[k] - b[k]).abs() <= p[1].max(1e-6))); });
#[derive(Default)] pub struct Between; dsp!(Between, |s, n, p, i, o| { let x = i[0].or(0.0); let (a, b) = (p[0].min(p[1]), p[0].max(p[1])); o[0] = both(|k| bit(x[k] >= a && x[k] <= b)); o[1] = both(|k| 1.0 - o[0][k]); });
#[derive(Default)] pub struct Majority; dsp!(Majority, |s, n, p, i, o| { let (all, on) = i.iter().filter(|x| x.on).fold((0, 0), |a, x| (a.0 + 1, a.1 + (x.mono(0.0) > 0.5) as i32)); o[0] = [bit(on * 2 > all); 2]; });
#[derive(Default)] pub struct AnyChange { at: Option<St>, left: f32 }
dsp!(AnyChange, |s, n, p, i, o| { let x = i[0].or(n.note.pitch); let at = s.at.get_or_insert(x); if (0..2).any(|k| (x[k] - at[k]).abs() > p[0].max(1e-6)) { *at = x; s.left = (p[1] * RATE).round().max(1.0); } o[0] = [bit(s.left > 0.5); 2]; s.left = (s.left - 1.0).max(0.0); });

// ----- math -----
#[derive(Default)] pub struct Subtract; dsp!(Subtract, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(p[0])); o[0] = both(|k| a[k] - b[k]); });
#[derive(Default)] pub struct DivideBy; dsp!(DivideBy, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(p[0])); let m = p[1].max(0.0); o[0] = both(|k| (a[k] / if b[k].abs() < 1e-6 { 1e-6f32.copysign(b[k]) } else { b[k] }).clamp(-m, m)); });
#[derive(Default)] pub struct Power; dsp!(Power, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(p[0])); o[0] = both(|k| a[k].abs().powf(b[k].clamp(-16.0, 16.0)).min(1000.0) * if a[k] < 0.0 { -1.0 } else { 1.0 }); });
#[derive(Default)] pub struct ExpLog; dsp!(ExpLog, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| { let (e, l) = (x[k].clamp(-20.0, 10.0), x[k].max(1e-6)); match p[0] as i32 { 0 => e.exp(), 1 => l.ln(), 2 => e.exp2(), _ => l.log2() } }); });
#[derive(Default)] pub struct Absolute; dsp!(Absolute, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| x[k].abs()); });
#[derive(Default)] pub struct Sign; dsp!(Sign, |s, n, p, i, o| { let x = i[0].or(0.0); o[0] = both(|k| if x[k].abs() <= p[0] { 0.0 } else { x[k].signum() }); });
#[derive(Default)] pub struct Rounding; dsp!(Rounding, |s, n, p, i, o| { let x = i[0].or(0.0); let q = p[1]; o[0] = both(|k| { if q < 1e-4 { return x[k]; } let v = x[k] / q; q * match p[0] as i32 { 0 => v.round(), 1 => v.floor(), _ => v.ceil() } }); });
#[derive(Default)] pub struct Modulo; dsp!(Modulo, |s, n, p, i, o| { let (a, b) = (i[0].or(0.0), i[1].or(p[0])); o[0] = both(|k| { let m = b[k].abs(); if m < 1e-6 { return 0.0; } let r = a[k].rem_euclid(m); if r < m { r } else { 0.0 } }); });
#[derive(Default)] pub struct Minimum; dsp!(Minimum, |s, n, p, i, o| { o[0] = wired(i, f32::min); });
#[derive(Default)] pub struct Maximum; dsp!(Maximum, |s, n, p, i, o| { o[0] = wired(i, f32::max); });
#[derive(Default)] pub struct Product; dsp!(Product, |s, n, p, i, o| { o[0] = wired(i, |a, b| a * b); });
#[derive(Default)] pub struct Average; dsp!(Average, |s, n, p, i, o| { let m = i.iter().filter(|x| x.on).count().max(1) as f32; let v = wired(i, |a, b| a + b); o[0] = both(|k| v[k] / m); });
#[derive(Default)] pub struct Slope { v: Option<St> }
dsp!(Slope, |s, n, p, i, o| { let x = i[0].or(0.0); let v = s.v.get_or_insert(x); let c = ease(p[1]); for k in 0..2 { let d = (x[k] - v[k]) * c; v[k] += d; o[0][k] = (d * RATE * p[0]).clamp(-10.0, 10.0); } });
#[derive(Default)] pub struct Integrate { v: St, r: Edge }
dsp!(Integrate, |s, n, p, i, o| {
    // speed, limit, at the limit
    if s.r.up(i[1].mono(0.0)) { s.v = [0.0; 2]; } let x = i[0].or(0.0); let m = p[1].max(0.001);
    for k in 0..2 { let y = s.v[k] + x[k].clamp(-1e4, 1e4) * p[0] * DT; s.v[k] = if p[2] > 0.5 { (y + m).rem_euclid(2.0 * m) - m } else { y.clamp(-m, m) }; } o[0] = s.v;
});
#[derive(Default)] pub struct Constants; dsp!(Constants, |s, n, p, i, o| { for k in 0..3 { o[k] = [p[k]; 2]; } });
