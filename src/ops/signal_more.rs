//! More control-signal operators. This file edits channels and stored curves;
//! `motion` holds clocks, rhythm and generators, `space` holds 3D, files and links to the rest of the project.
use super::*;
use crate::data::*;
use crate::engine::Engine;
use crate::graph::glob_any;
use crate::py::hash01;
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};
mod motion;
mod ideas;
mod space;

const S: Family = Family::Signal;
/// Most samples (all channels together) an operator here will produce.
const MAX: usize = 5_000_000;
/// Every result passes here, so no NaN or infinity travels on.
fn ok(mut s: Signal) -> Res { for c in &mut s.ch { for v in &mut c.v { if !v.is_finite() { *v = 0.0; } } } Ok(Out::Signal(Arc::new(s))) }
fn need(cx: &Cx, i: usize) -> Result<Arc<Signal>, String> { cx.sig(i).cloned().ok_or_else(|| if i == 0 { "connect a signal".into() } else { format!("connect a signal to input {}", i + 1) }) }
fn all_in(cx: &Cx) -> Result<Vec<Arc<Signal>>, String> { let v: Vec<_> = (0..cx.ins.len()).filter_map(|i| cx.sig(i).cloned()).collect(); if v.is_empty() { Err("connect a signal".into()) } else { Ok(v) } }
fn fps(e: &Engine) -> f32 { e.g.timeline.fps as f32 }
fn at(v: &[f32], i: usize) -> f32 { v.get(i).or(v.last()).copied().unwrap_or(0.0) }
fn live(s: &Signal) -> bool { s.sliced || s.len() <= 1 }
fn step(cx: &Cx, s: &Signal) -> f32 { if !s.sliced && s.len() <= 1 { cx.e.dt } else { 1.0 / s.rate.max(1.0) } }
fn room(n: usize, ch: usize) -> Result<(), String> { if n.saturating_mul(ch.max(1)) > MAX { Err("the result would have too many samples (5 million at most)".into()) } else { Ok(()) } }
fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// Detects a pulse parameter's press. The first look only remembers the count.
fn pressed(seen: &mut Option<f32>, now: f32) -> bool { let r = seen.is_some_and(|s| s != now); *seen = Some(now); r }
/// True when `on` was off at the last look.
fn rose(was: &mut bool, on: bool) -> bool { let r = on && !*was; *was = on; r }
fn high(cx: &Cx, i: usize) -> bool { cx.sig(i).is_some_and(|s| s.last(0) > 0.5) }
/// A stored curve with the names of `s` and `n` samples, each computed from the matching channel.
fn curve(s: &Signal, n: usize, mut f: impl FnMut(&[f32], usize) -> f32) -> Signal { Signal { rate: s.rate, sliced: false, ch: s.ch.iter().map(|c| Chan { name: c.name.clone(), v: (0..n).map(|i| f(&c.v, i)).collect() }).collect() } }
/// Channel of `s` that belongs with `c`: the same name, else the same place.
fn mate<'a>(s: &'a Signal, c: &Chan, k: usize) -> Option<&'a Chan> { s.get(&c.name).or(s.ch.get(k)) }
/// A length parameter turned into samples of `s`, following its unit menu.
fn samples(cx: &Cx, n: &str, s: &Signal) -> f32 { let x = cx.f(n); let x = match cx.m("unit") { "seconds" => x * s.rate, "fraction" => x * s.len() as f32, _ => x }; if x.is_finite() { x.clamp(-1e7, 1e7) } else { 0.0 } }
/// Run `f(state, sample, dt)` along every channel. Streams keep their state between frames; stored curves start afresh.
fn stateful<T: Default + 'static>(cx: &mut Cx, reset: bool, mut f: impl FnMut(&mut T, f32, f32) -> f32) -> Res {
    let s = need(cx, 0)?; let dt = step(cx, &s); let mut st: Box<HashMap<String, T>> = cx.take(); if reset || !live(&s) { st.clear(); }
    let mut o = (*s).clone(); for c in &mut o.ch { let k = st.entry(c.name.clone()).or_default(); for v in &mut c.v { *v = f(k, if v.is_finite() { *v } else { 0.0 }, dt); } }
    st.retain(|k, _| o.ch.iter().any(|c| c.name == *k)); cx.put(st); ok(o)
}
/// Three channels by any of the given names, else the first three. Missing ones read 0.
struct Triple { at: [Option<usize>; 3] }
impl Triple {
    fn find(s: &Signal, names: &[[&str; 3]]) -> Triple { for n in names { let at = n.map(|n| s.ch.iter().position(|c| c.name == n)); if at.iter().any(|a| a.is_some()) { return Triple { at }; } } Triple { at: [0, 1, 2].map(|i| (i < s.ch.len()).then_some(i)) } }
    fn named(s: &Signal, n: [&str; 3]) -> Option<Triple> { let at = n.map(|n| s.ch.iter().position(|c| c.name == n)); at.iter().any(|a| a.is_some()).then_some(Triple { at }) }
    fn get(&self, s: &Signal, i: usize) -> glam::Vec3 { let v = glam::Vec3::from_array(self.at.map(|k| k.map_or(0.0, |k| at(&s.ch[k].v, i)))); if v.is_finite() { v } else { glam::Vec3::ZERO } }
    fn set(&self, o: &mut Signal, i: usize, v: glam::Vec3) { for (k, x) in self.at.iter().zip(v.to_array()) { if let Some(k) = k && let Some(y) = o.ch[*k].v.get_mut(i) { *y = x; } } }
}
const XYZ: [[&str; 3]; 2] = [["tx", "ty", "tz"], ["x", "y", "z"]];

// ----- combining signals -----
fn blend(cx: &mut Cx) -> Res {
    let ins: Vec<(usize, Arc<Signal>)> = (0..cx.ins.len().min(8)).filter_map(|i| cx.sig(i).map(|s| (i, s.clone()))).collect(); let base = ins.first().ok_or("connect a signal")?.1.clone();
    let w: Vec<f32> = ins.iter().map(|(i, _)| cx.f(&format!("weight{i}"))).collect(); let sum: f32 = w.iter().sum(); let mode = cx.m("mode").to_string();
    let n = if base.sliced { base.len() } else { ins.iter().map(|s| s.1.len()).max().unwrap_or(0) }; let mut o = Signal { rate: base.rate, sliced: base.sliced, ch: vec![] };
    for (k, c) in base.ch.iter().enumerate() { let m: Vec<&[f32]> = ins.iter().map(|(_, s)| mate(s, c, k).map_or(c.v.as_slice(), |c| c.v.as_slice())).collect();
        o.push(c.name.clone(), (0..n).map(|i| { let b = at(m[0], i); match mode.as_str() { "add" => m.iter().zip(&w).map(|(v, w)| at(v, i) * w).sum(), "offsets" => b + m.iter().zip(&w).skip(1).map(|(v, w)| (at(v, i) - b) * w).sum::<f32>(), _ => if sum.abs() < 1e-9 { b } else { m.iter().zip(&w).map(|(v, w)| at(v, i) * w).sum::<f32>() / sum } } }).collect()); }
    ok(o)
}
fn interpolate(cx: &mut Cx) -> Res {
    let ins = all_in(cx)?; let k = ins.len(); let last = (k - 1) as f32; let p = cx.f("position"); let (p, wrap) = if cx.b("loop") { (p.rem_euclid(k as f32), true) } else { (p.clamp(0.0, last), false) }; let p = if p.is_finite() { p } else { 0.0 };
    let i = (p as usize).min(k - 1); let t = p - i as f32; let kind = cx.m("interp").to_string(); let pick = |d: i64| { let j = i as i64 + d; if wrap { j.rem_euclid(k as i64) as usize } else { j.clamp(0, k as i64 - 1) as usize } };
    let (z, a, b, c) = (&ins[pick(-1)], &ins[i], &ins[pick(1)], &ins[pick(2)]); let n = if ins[0].sliced { ins[0].len() } else { ins.iter().map(|s| s.len()).max().unwrap_or(0) }; let mut o = Signal { rate: ins[0].rate, sliced: ins[0].sliced, ch: vec![] };
    for (q, h) in ins[0].ch.iter().enumerate() { let v = [z, a, b, c].map(|s| mate(s, h, q).unwrap_or(h).v.as_slice());
        o.push(h.name.clone(), (0..n).map(|i| { let [z, a, b, c] = v.map(|v| at(v, i)); match kind.as_str() { "hold" => a, "smooth" => lerp(a, b, smooth(t)), "curve" => a + 0.5 * t * (b - z + t * (2.0 * z - 5.0 * a + 4.0 * b - c + t * (3.0 * (a - b) + c - z))), _ => lerp(a, b, t) } }).collect()); }
    ok(o)
}
fn override_op(cx: &mut Cx) -> Res {
    #[derive(Default)] struct O { seen: HashMap<(usize, String), f32>, from: HashMap<String, usize> }
    let ins: Vec<(usize, Arc<Signal>)> = (0..cx.ins.len()).filter_map(|i| cx.sig(i).map(|s| (i, s.clone()))).collect(); if ins.is_empty() { return Err("connect a signal".into()); }
    let mut st: Box<O> = cx.take(); let (newest, extra) = (cx.m("wins") == "newest", cx.b("extra")); let lead = ins.iter().find(|s| s.1.sliced).unwrap_or(&ins[0]).1.clone(); let n = if lead.sliced { lead.len() } else { ins.iter().map(|s| s.1.len()).max().unwrap_or(0) };
    if newest { for (i, s) in &ins { for (k, c) in s.ch.iter().enumerate() { let v = s.last(k); if st.seen.insert((*i, c.name.clone()), v).is_some_and(|old| old != v) { st.from.insert(c.name.clone(), *i); } } } let on = |i: usize, n: &str| ins.iter().any(|(k, s)| *k == i && s.get(n).is_some()); st.seen.retain(|(i, n), _| on(*i, n)); st.from.retain(|n, i| on(*i, n)); }
    let mut names: Vec<&str> = vec![]; let mut has = std::collections::HashSet::new(); for (_, s) in if extra { &ins[..] } else { &ins[..1] } { for c in &s.ch { if has.insert(c.name.as_str()) { names.push(&c.name); } } }
    let mut o = Signal { rate: lead.rate, sliced: lead.sliced, ch: vec![] };
    for q in names { let pick = if newest { let i = st.from.get(q).copied(); ins.iter().find(|(k, s)| i.is_none_or(|i| i == *k) && s.get(q).is_some()) } else { ins.iter().rev().find(|(_, s)| s.get(q).is_some()) }; if let Some(c) = pick.and_then(|(_, s)| s.get(q)) { o.push(q, (0..n).map(|i| at(&c.v, i)).collect()); } }
    cx.put(st); ok(o)
}
fn delete_channels(cx: &mut Cx) -> Res {
    let mut s = (*need(cx, 0)?).clone(); let (p, keep, flat) = (cx.s("channels"), cx.m("delete") == "others", cx.b("flat"));
    s.ch.retain(|c| glob_any(&p, &c.name) == keep && !(flat && c.v.len() > 1 && c.v.windows(2).all(|w| w[0] == w[1]))); ok(s)
}

// ----- stored curves -----
/// Sample `i` of a curve continued beyond its ends.
fn beyond(v: &[f32], i: i64, how: &str, fixed: f32) -> f32 {
    let n = v.len() as i64; if n == 0 { return 0.0; } if (0..n).contains(&i) { return v[i as usize]; } let (a, b) = (v[0], v[n as usize - 1]);
    match how { "loop" => v[i.rem_euclid(n) as usize], "mirror" => { if n == 1 { return a; } let k = i.rem_euclid(2 * n - 2); v[(if k >= n { 2 * n - 2 - k } else { k }) as usize] }
        "slope" => { if n == 1 { a } else if i < 0 { a + (v[1] - a) * i as f32 } else { b + (b - v[n as usize - 2]) * (i - n + 1) as f32 } } "value" => fixed, _ => if i < 0 { a } else { b } }
}
fn extend(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let (b, a) = (samples(cx, "before", &s).max(0.0).round() as usize, samples(cx, "after", &s).max(0.0).round() as usize); let n = b + s.len() + a; room(n, s.ch.len())?;
    let (l, r, x) = (cx.m("left").to_string(), cx.m("right").to_string(), cx.f("value")); ok(curve(&s, n, |v, i| { let i = i as i64 - b as i64; beyond(v, i, if i < 0 { &l } else { &r }, x) }))
}
fn cycle(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let n = s.len(); if n == 0 { return ok((*s).clone()); } let r = cx.i("repeats").clamp(1, 100_000) as usize; let k = ((cx.f("blend").clamp(0.0, 0.5) * n as f32) as usize).min(n / 2); let u = n - k; room(r.saturating_mul(u) + k, s.ch.len())?;
    let (mir, up) = (cx.b("mirror"), cx.b("climb"));
    ok(curve(&s, r * u + k, |v, i| {
        let p = (i / u).min(r - 1); let q = i - p * u; let rise = if up && !mir { at(v, n) - v[0] } else { 0.0 };
        let get = |p: usize, q: usize| at(v, if mir && p % 2 == 1 { n - 1 - q } else { q }) + rise * p as f32;
        let x = get(p, q); if p > 0 && q < k { lerp(get(p - 1, u + q), x, (q + 1) as f32 / (k + 1) as f32) } else { x }
    }))
}
fn join(cx: &mut Cx) -> Res {
    let ins = all_in(cx)?; let (ov, align) = (cx.f("overlap").clamp(0.0, 1e6) * ins[0].rate, cx.b("align")); room(ins.iter().map(|s| s.len()).sum(), ins[0].ch.len())?; let mut o = curve(&ins[0], ins[0].len(), |v, i| at(v, i));
    for s in &ins[1..] { for (k, c) in o.ch.iter_mut().enumerate() { let old = at(&c.v, usize::MAX); let hold = [old]; let (v, n) = (mate(s, c, k).map_or(&hold[..], |m| &m.v), s.len()); let shift = if align { old - at(v, 0) } else { 0.0 }; let b = (ov as usize).min(c.v.len()).min(n); let from = c.v.len() - b;
        for i in 0..n { let x = at(v, i) + shift; if i < b { let y = &mut c.v[from + i]; *y = lerp(*y, x, smooth((i + 1) as f32 / (b + 1) as f32)); } else { c.v.push(x); } } } }
    ok(o)
}
fn splice(cx: &mut Cx) -> Res {
    let (a, b) = (need(cx, 0)?, need(cx, 1)?); let p = (samples(cx, "position", &a).max(0.0).round() as usize).min(a.len()); let cut = (cx.i("remove").max(0) as usize).min(a.len() - p); let m = b.len(); let n = a.len() - cut + m; room(n, a.ch.len())?; let mut o = Signal::new(a.rate);
    for (k, c) in a.ch.iter().enumerate() { let d = mate(&b, c, k); o.push(c.name.clone(), (0..n).map(|i| if i < p { at(&c.v, i) } else if i < p + m { d.map_or(at(&c.v, p.saturating_sub(1)), |d| at(&d.v, i - p)) } else { at(&c.v, i - m + cut) }).collect()); } ok(o)
}
fn stretch(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let (n, k) = (s.len(), cx.f("scale").clamp(0.0, 1e6)); if n <= 1 { return ok((*s).clone()); } let m = ((n as f64 * k as f64).round() as usize).max(1); room(m, s.ch.len())?; let (rev, near) = (cx.b("reverse"), cx.m("interp") == "hold"); let f = if m > 1 { (n - 1) as f32 / (m - 1) as f32 } else { 0.0 };
    ok(curve(&s, m, |v, i| { let x = if rev { m - 1 - i } else { i } as f32 * f; if near { at(v, x.round() as usize) } else { sample(v, x) } }))
}
fn shift(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let (d, per) = (samples(cx, "amount", &s), samples(cx, "spread", &s)); let (how, x) = (cx.m("edges").to_string(), cx.f("value")); let n = s.len(); let mut o = Signal::new(s.rate);
    for (k, c) in s.ch.iter().enumerate() { let d = d + per * k as f32; o.push(c.name.clone(), (0..n).map(|i| { let p = i as f64 - d as f64; let f = p.floor(); lerp(beyond(&c.v, f as i64, &how, x), beyond(&c.v, f as i64 + 1, &how, x), (p - f) as f32) }).collect()); } ok(o)
}
fn warp(cx: &mut Cx) -> Res {
    let (s, w) = (need(cx, 0)?, need(cx, 1)?); let n = s.len(); if n < 2 { return ok((*s).clone()); } let mix = cx.f("amount").clamp(0.0, 1.0); let sp = w.ch.first().ok_or("input 2 has no channels")?; let f = sp.v.len().saturating_sub(1) as f32 / (n - 1) as f32;
    let mut pos = Vec::with_capacity(n); let mut sum = 0.0f64; for i in 0..n { pos.push(sum); let v = sample(&sp.v, (i as f32 + 0.5) * f); if v.is_finite() { sum += v.max(0.0) as f64; } } let total = pos[n - 1];
    ok(curve(&s, n, |v, i| { let p = if total > 0.0 { (pos[i] / total) as f32 * (n - 1) as f32 } else { i as f32 }; sample(v, lerp(i as f32, p, mix)) }))
}
fn copy(cx: &mut Cx) -> Res {
    #[derive(Default)] struct C { on: bool, v: VecDeque<(f32, f64)> }
    let (s, c) = (need(cx, 0)?, need(cx, 1)?); let (th, size) = (cx.f("threshold"), cx.b("size")); let rises = cx.m("at") == "rises"; let of = |k: usize| c.ch.get(if c.ch.len() == 1 { 0 } else { k }).map_or(&[][..], |c| &c.v); let m = c.len();
    if live(&s) {
        // Each trigger starts a voice that plays the curve in real time; voices add up.
        let mut st: Box<HashMap<String, C>> = cx.take(); let dt = cx.e.dt as f64; let mut o = Signal::new(fps(cx.e));
        for (k, h) in s.ch.iter().enumerate() { let e = st.entry(h.name.clone()).or_default(); for x in &mut e.v { x.1 += dt * c.rate as f64; } e.v.retain(|x| x.1 < m as f64); let x = h.v.iter().copied().fold(f32::MIN, f32::max); if !h.v.is_empty() && rose(&mut e.on, x > th) { e.v.push_back((if size { x } else { 1.0 }, 0.0)); if e.v.len() > 256 { e.v.pop_front(); } } o.push(h.name.clone(), vec![e.v.iter().map(|(g, p)| sample(of(k), *p as f32) * g).sum()]); }
        st.retain(|k, _| s.get(k).is_some()); cx.put(st); return ok(o);
    }
    let n = s.len() + m.saturating_sub(1); room(n, s.ch.len())?; let mut o = Signal::new(s.rate); let mut work = 0usize;
    for (k, h) in s.ch.iter().enumerate() { let mut v = vec![0.0; n]; let mut on = false; for (i, x) in h.v.iter().enumerate() { let go = if rises { rose(&mut on, *x > th) } else { *x != 0.0 }; if !go { continue; } work += m; if work > 100_000_000 { return Err("too many samples to copy: use shorter curves".into()); } let g = if size { *x } else { 1.0 }; for (y, z) in v[i..].iter_mut().zip(of(k)) { *y += z * g; } } o.push(h.name.clone(), v); } ok(o)
}

// ----- shaping values -----
fn normalize(cx: &mut Cx) -> Res {
    #[derive(Default)] struct N { r: HashMap<String, (f32, f32)>, p: Option<f32> }
    let s = need(cx, 0)?; let mut st: Box<N> = cx.take(); if pressed(&mut st.p, cx.f("reset")) || !live(&s) { st.r.clear(); } let (lo, hi, forget, one) = (cx.f("lo"), cx.f("hi"), cx.f("forget"), cx.b("together")); let k = if forget > 0.0 { 1.0 - (-cx.e.dt / forget).exp() } else { 0.0 };
    for c in &s.ch { let (a, b) = c.v.iter().filter(|v| v.is_finite()).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(*v), r.1.max(*v))); if a > b { continue; } let r = st.r.entry(if one { String::new() } else { c.name.clone() }).or_insert((a, b)); if k > 0.0 { r.0 += (a - r.0).max(0.0) * k; r.1 -= (r.1 - b).max(0.0) * k; } r.0 = r.0.min(a); r.1 = r.1.max(b); }
    let mut o = (*s).clone(); for c in &mut o.ch { let (a, b) = st.r.get(if one { "" } else { &c.name }).copied().unwrap_or((0.0, 0.0)); for v in &mut c.v { *v = if b - a > 1e-9 { lerp(lo, hi, (*v - a) / (b - a)) } else { lo }; } } cx.put(st); ok(o)
}
/// Easing from 0 to 1. Every kind starts slowly; `ease` turns it around.
fn ease_in(k: &str, t: f32) -> f32 { match k { "quad" => t * t, "cubic" => t * t * t, "quart" => t.powi(4), "quint" => t.powi(5), "expo" => if t <= 0.0 { 0.0 } else if t >= 1.0 { 1.0 } else { ((10.0 * t).exp2() - 1.0) / 1023.0 }, "circle" => 1.0 - (1.0 - t * t).max(0.0).sqrt(), "back" => t * t * (2.70158 * t - 1.70158), "elastic" => if t <= 0.0 { 0.0 } else if t >= 1.0 { 1.0 } else { -(10.0 * (t - 1.0)).exp2() * ((t - 1.075) * TAU / 0.3).sin() }, "bounce" => { let u = 1.0 - t; let (a, b) = (7.5625, 2.75); 1.0 - if u < 1.0 / b { a * u * u } else if u < 2.0 / b { a * (u - 1.5 / b).powi(2) + 0.75 } else if u < 2.5 / b { a * (u - 2.25 / b).powi(2) + 0.9375 } else { a * (u - 2.625 / b).powi(2) + 0.984375 } } "linear" => t, _ => 1.0 - (t * PI * 0.5).cos() } }
fn ease(k: &str, dir: &str, t: f32) -> f32 { match dir { "in" => ease_in(k, t), "out" => 1.0 - ease_in(k, 1.0 - t), _ => if t < 0.5 { ease_in(k, t * 2.0) * 0.5 } else { 1.0 - ease_in(k, 2.0 - t * 2.0) * 0.5 } } }
fn ease_op(cx: &mut Cx) -> Res { let mut s = (*need(cx, 0)?).clone(); let (k, d, a, b) = (cx.m("curve").to_string(), cx.m("direction").to_string(), cx.f("lo"), cx.f("hi")); for c in &mut s.ch { for v in &mut c.v { *v = lerp(a, b, ease(&k, &d, if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 })); } } ok(s) }
fn s_curve(cx: &mut Cx) -> Res {
    let n = cx.i("length").clamp(1, 1_000_000) as usize; let (k, q, c, a, b) = (cx.m("kind").to_string(), cx.f("steep").clamp(0.01, 1000.0), cx.f("center"), cx.f("from"), cx.f("to"));
    let f = |u: f32| match k.as_str() { "logistic" => 1.0 / (1.0 + (-(u - c) * q * 4.0).clamp(-80.0, 80.0).exp()), "arctan" => ((u - c) * q * 4.0).atan(), _ => smooth((u - c) * q + 0.5) }; let (lo, hi) = (f(0.0), f(1.0));
    let mut s = Signal::new(fps(cx.e)); s.push("chan1", (0..n).map(|i| { let u = i as f32 / (n - 1).max(1) as f32; let y = if (hi - lo).abs() > 1e-6 { (f(u) - lo) / (hi - lo) } else { u }; lerp(a, b, y) }).collect()); ok(s)
}
fn pulses(cx: &mut Cx) -> Res {
    let n = cx.i("length").clamp(1, 1_000_000) as usize; let k = cx.i("count").clamp(1, n as i32) as usize; let (w, a, b, o) = (cx.f("width").clamp(0.0, 1.0), cx.f("first"), cx.f("last"), cx.f("offset")); let kind = cx.m("shape").to_string(); let mut s = Signal::new(fps(cx.e));
    s.push("chan1", (0..n).map(|i| { let p = ((i as f64 + 1e-6) / n as f64 * k as f64 + o as f64).rem_euclid(k as f64); let (j, f) = (p.floor(), p.fract() as f32); let g = lerp(a, b, if k > 1 { j as f32 / (k - 1) as f32 } else { 0.0 }); let single = f * n as f32 / (k as f32) < 1.0;
        if f >= w && !(single && w > 0.0) { return 0.0; } let u = if w > 0.0 { f / w } else { 0.0 }; g * match kind.as_str() { "triangle" => 1.0 - (u * 2.0 - 1.0).abs(), "round" => (u * PI).sin(), "fall" => 1.0 - u, _ => 1.0 } }).collect()); ok(s)
}
fn musical_scale(cx: &mut Cx) -> Res {
    let own = cx.s("own"); let mut d: Vec<f32> = match cx.m("scale") { "minor" => vec![0., 2., 3., 5., 7., 8., 10.], "harmonic-minor" => vec![0., 2., 3., 5., 7., 8., 11.], "dorian" => vec![0., 2., 3., 5., 7., 9., 10.], "phrygian" => vec![0., 1., 3., 5., 7., 8., 10.], "lydian" => vec![0., 2., 4., 6., 7., 9., 11.], "mixolydian" => vec![0., 2., 4., 5., 7., 9., 10.], "pentatonic" => vec![0., 2., 4., 7., 9.], "minor-pentatonic" => vec![0., 3., 5., 7., 10.], "blues" => vec![0., 3., 5., 6., 7., 10.], "whole-tone" => vec![0., 2., 4., 6., 8., 10.], "chromatic" => (0..12).map(|i| i as f32).collect(),
        "own" => own.split([' ', ',']).filter_map(|x| x.parse::<f32>().ok()).filter(|x| x.is_finite()).map(|x| x.rem_euclid(12.0)).collect(), _ => vec![0., 2., 4., 5., 7., 9., 11.] };
    d.sort_by(f32::total_cmp); d.dedup(); if d.is_empty() { return Err("list the notes of your scale as semitones, for example 0 3 7".into()); }
    let root = cx.i("root") as f32; let deg = cx.m("input") == "degrees"; let mut s = (*need(cx, 0)?).clone(); let k = d.len() as i64;
    for c in &mut s.ch { for v in &mut c.v { let x = if v.is_finite() { v.clamp(-1e6, 1e6) } else { 0.0 }; *v = if deg { let i = x.floor() as i64; root + i.div_euclid(k) as f32 * 12.0 + d[i.rem_euclid(k) as usize] } else { let (o, r) = ((x - root).div_euclid(12.0), (x - root).rem_euclid(12.0)); let near = d.iter().copied().chain([d[0] + 12.0, d[d.len() - 1] - 12.0]).min_by(|a, b| (a - r).abs().total_cmp(&(b - r).abs())).unwrap(); root + o * 12.0 + near }; } } ok(s)
}
fn vector(cx: &mut Cx) -> Res {
    use glam::Vec3; let a = need(cx, 0)?; let b = cx.sig(1).cloned(); let n = if a.sliced { a.len() } else { a.len().max(b.as_ref().map_or(0, |b| b.len())) }; let f = cx.m("func").to_string(); let deg = |x: f32| x.to_degrees();
    let ta = if f == "from-polar" { Triple::named(&a, ["radius", "angle", "elevation"]).unwrap_or_else(|| Triple::find(&a, &[])) } else { Triple::find(&a, &XYZ) }; let tb = b.as_ref().map(|b| Triple::find(b, &XYZ)); let two = |i: usize| match (&b, &tb) { (Some(b), Some(t)) => t.get(b, i), _ => Vec3::ZERO };
    let go = |f: &dyn Fn(Vec3, Vec3) -> Vec3| (0..n).map(|i| f(ta.get(&a, i), two(i)).to_array()).collect::<Vec<_>>();
    let one = |f: &dyn Fn(Vec3, Vec3) -> f32| go(&|a, b| Vec3::new(f(a, b), 0.0, 0.0));
    let xyz: &[&str] = &["tx", "ty", "tz"];
    let (names, v): (&[&str], _) = match f.as_str() { "normalize" => (xyz, go(&|a, _| a.normalize_or_zero())), "distance" => (&["distance"], one(&|a, b| a.distance(b))), "dot" => (&["dot"], one(&|a, b| a.dot(b))), "cross" => (xyz, go(&|a, b| a.cross(b))), "angle" => (&["angle"], one(&|a, b| if a.length_squared() * b.length_squared() > 0.0 { deg(a.angle_between(b)) } else { 0.0 })), "direction" => (xyz, go(&|a, b| (b - a).normalize_or_zero())),
        "to-polar" => (&["radius", "angle", "elevation"], go(&|a, _| Vec3::new(a.length(), deg(a.y.atan2(a.x)), deg(a.z.atan2(a.truncate().length()))))), "from-polar" => (xyz, go(&|p, _| { let (s, c) = p.y.to_radians().sin_cos(); let (u, w) = p.z.to_radians().sin_cos(); Vec3::new(c * w, s * w, u) * p.x })), _ => (&["length"], one(&|a, _| a.length())) };
    let mut o = Signal { rate: a.rate, sliced: a.sliced, ch: vec![] }; for (k, name) in names.iter().enumerate() { o.push(*name, v.iter().map(|v| v[k]).collect()); } ok(o)
}
fn to_hsv([r, g, b]: [f32; 3]) -> [f32; 3] { let (hi, lo) = (r.max(g).max(b), r.min(g).min(b)); let d = hi - lo; let h = if d <= 0.0 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 }; [h / 6.0, if hi > 0.0 { d / hi } else { 0.0 }, hi] }
fn to_rgb([h, s, v]: [f32; 3]) -> [f32; 3] { [5.0, 3.0, 1.0].map(|n| { let k = (n + h * 6.0f32).rem_euclid(6.0); v - v * s * k.min(4.0 - k).clamp(0.0, 1.0) }) }
fn color(cx: &mut Cx) -> Res {
    let mut s = (*need(cx, 0)?).clone(); let hsv = cx.m("to") == "hsv"; let (from, to) = if hsv { (["r", "g", "b"], ["h", "s", "v"]) } else { (["h", "s", "v"], ["r", "g", "b"]) }; let t = Triple::named(&s, from).unwrap_or_else(|| Triple::find(&s, &[]));
    let [Some(a), Some(b), Some(c)] = t.at else { return Err(format!("choose an input with three channels: {}", from.join(", "))) }; for i in 0..s.len() { let v = t.get(&s, i).to_array(); let v = if hsv { to_hsv(v) } else { to_rgb(v) }; t.set(&mut s, i, v.into()); } for (k, n) in [a, b, c].into_iter().zip(to) { s.ch[k].name = n.into(); } s.dedup(); ok(s)
}

pub fn register(v: &mut Vec<OpDef>) { ideas::register(v);
    let (g, m, c, t) = ("Generate", "Math", "Channels", "Time"); let o = |ty, grp, help, f: CookFn| def(S, ty, grp, help, f); const UNIT: &str = "samples seconds fraction";
    let mut bl = o("blend_signal", m, "Mixes up to eight signals by weight, for example poses.", blend).ins(1, 8).menu("mode", "Mix", "average add offsets"); for i in 0..8 { bl = bl.f(&format!("weight{i}"), &format!("Weight {}", i + 1), if i < 2 { 1.0 } else { 0.0 }, 0.0, 1.0); }
    v.extend([bl,
        o("interpolate_signal", m, "Moves smoothly through a list of inputs: position 1.5 is halfway between the second and the third.", interpolate).ins(1, 16).f("position", "Position", 0.0, 0.0, 4.0).menu("interp", "Between inputs", "linear smooth curve hold").tog("loop", "Loop", false),
        o("override_signal", c, "Later inputs replace channels of the first that have the same name.", override_op).ins(1, 16).always().menu("wins", "Which wins", "last newest").tog("extra", "Add new channels", true),
        o("delete_channels", c, "Removes channels by name.", delete_channels).ins(1, 1).str("channels", "Channels", "").menu("delete", "Delete", "matching others").tog("flat", "Delete curves that never change", false),
        o("extend_signal", t, "Makes a curve longer at either end.", extend).ins(1, 1).f("before", "Before", 0.0, 0.0, 100.0).f("after", "After", 50.0, 0.0, 100.0).menu("unit", "Unit", UNIT).menu("left", "Fill before", "hold loop mirror slope value").menu("right", "Fill after", "hold loop mirror slope value").f("value", "Value", 0.0, -5.0, 5.0),
        o("cycle_signal", t, "Repeats a curve, with soft seams if wanted.", cycle).ins(1, 1).int("repeats", "Repeats", 2, 1, 32).f("blend", "Overlap", 0.0, 0.0, 0.5).tog("mirror", "Every other one backwards", false).tog("climb", "Continue from the end value", false),
        o("join_signal", t, "Puts curves one after another.", join).ins(1, 16).f("overlap", "Overlap (seconds)", 0.0, 0.0, 5.0).tog("align", "Shift values to meet", false),
        o("splice_signal", t, "Inserts the curve on input 2 into the first.", splice).ins(2, 2).f("position", "Position", 0.5, 0.0, 1.0).menu("unit", "Unit", "fraction samples seconds").int("remove", "Samples to remove", 0, 0, 1000),
        o("stretch_signal", t, "Makes a curve longer, shorter or backwards.", stretch).ins(1, 1).f("scale", "Length scale", 1.0, 0.0, 8.0).tog("reverse", "Reverse", false).menu("interp", "Between samples", "linear hold"),
        o("shift_signal", t, "Slides a curve along time, optionally each channel a bit more.", shift).ins(1, 1).f("amount", "Amount", 0.1, -1.0, 1.0).f("spread", "Extra per channel", 0.0, -1.0, 1.0).menu("unit", "Unit", "fraction samples seconds").menu("edges", "Edges", "loop hold mirror slope value").f("value", "Value", 0.0, -5.0, 5.0),
        o("warp_signal", t, "Bends the timing of a curve. Input 2 sets how fast to move through each part.", warp).ins(2, 2).f("amount", "Amount", 1.0, 0.0, 1.0),
        o("copy_signal", t, "Places a copy of the curve on input 2 wherever input 1 asks. Live triggers play it at once.", copy).ins(2, 2).always().menu("at", "Copy at", "rises samples").f("threshold", "Threshold", 0.5, 0.0, 1.0).tog("size", "Scale by input 1", true),
        o("normalize_signal", m, "Fits values into a range, learning the smallest and largest as they come.", normalize).ins(1, 1).always().f("lo", "To low", 0.0, -5.0, 5.0).f("hi", "To high", 1.0, -5.0, 5.0).f("forget", "Forget after (seconds, 0 = never)", 0.0, 0.0, 60.0).tog("together", "One range for all channels", false).pulse("reset", "Reset"),
        o("ease_signal", m, "Gives a 0 to 1 movement character: soft, elastic, bouncing.", ease_op).ins(1, 1).menu("curve", "Curve", "sine quad cubic quart quint expo circle back elastic bounce linear").menu("direction", "Direction", "in-out in out").f("lo", "From", 0.0, -5.0, 5.0).f("hi", "To", 1.0, -5.0, 5.0),
        o("s_curve", g, "A stored curve that leaves and arrives gently.", s_curve).menu("kind", "Type", "smooth logistic arctan").int("length", "Samples", 100, 1, 2000).f("steep", "Steepness", 1.0, 0.1, 10.0).f("center", "Center", 0.5, 0.0, 1.0).f("from", "From", 0.0, -5.0, 5.0).f("to", "To", 1.0, -5.0, 5.0),
        o("pulse_signal", g, "A stored curve with evenly spaced pulses.", pulses).int("length", "Samples", 100, 1, 2000).int("count", "Pulses", 5, 1, 64).f("width", "Width", 0.2, 0.0, 1.0).menu("shape", "Shape", "square triangle round fall").f("first", "First height", 1.0, -5.0, 5.0).f("last", "Last height", 1.0, -5.0, 5.0).f("offset", "Offset (pulses)", 0.0, 0.0, 1.0),
        o("musical_scale", m, "Moves note numbers to the nearest note of a scale, or turns scale steps into notes.", musical_scale).ins(1, 1).menu("scale", "Scale", "major minor harmonic-minor dorian phrygian lydian mixolydian pentatonic minor-pentatonic blues whole-tone chromatic own").int("root", "Root note", 60, 0, 127).menu("input", "Input is", "notes degrees").str("own", "Own scale", "0 3 7"),
        o("vector_signal", m, "Length, distance, angle and polar conversion of x, y, z channels.", vector).ins(1, 2).menu("func", "Function", "length normalize distance direction dot cross angle to-polar from-polar"),
        o("color_signal", m, "Converts colour channels between red, green, blue and hue, saturation, value.", color).ins(1, 1).menu("to", "Convert to", "hsv rgb"),
    ]);
    motion::register(v); space::register(v);
}
#[cfg(test)] mod tests;
