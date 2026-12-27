//! Signal operators: control channels, audio, and the devices that produce them.
//! Live signals carry one sample per frame; audio is `sliced` and carries the samples elapsed since the last frame.
use super::*;
use crate::data::*;
use crate::engine::{Engine, HostCx};
use crate::io::{self, RATE};
use crate::noise;
use crate::py::{self, V};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::f32::consts::TAU;
use std::rc::Rc;

const S: Family = Family::Signal;
fn ok(s: Signal) -> Res { Ok(Out::Signal(Arc::new(s))) }
fn need(cx: &Cx, i: usize) -> Result<Arc<Signal>, String> { cx.sig(i).cloned().ok_or_else(|| if i == 0 { "connect a signal".into() } else { format!("connect a signal to input {}", i + 1) }) }
fn fps(e: &Engine) -> f32 { e.g.timeline.fps as f32 }
/// Sample `i`, holding the last one: single values broadcast over longer signals.
fn at(v: &[f32], i: usize) -> f32 { v.get(i).or(v.last()).copied().unwrap_or(0.0) }
/// A control or audio stream, as opposed to a stored curve.
fn live(s: &Signal) -> bool { s.sliced || s.len() <= 1 }
fn step(cx: &Cx, s: &Signal) -> f32 { if s.sliced { 1.0 / s.rate.max(1.0) } else if s.len() <= 1 { cx.e.dt } else { 1.0 / s.rate.max(1.0) } }
fn wave(kind: &str, p: f32) -> f32 {
    let f = p - p.floor();
    match kind { "triangle" => 1.0 - 4.0 * (f - 0.5).abs(), "saw" => f * 2.0 - 1.0, "square" => if f < 0.5 { 1.0 } else { -1.0 }, "pulse" => if f < 0.1 { 1.0 } else { 0.0 }, "random" => py::hash01(p.floor() as f64) as f32 * 2.0 - 1.0, "smooth" => noise::noise3(p, 0.37, 0.71) * 1.6, _ => (f * TAU).sin() }
}
/// Detects a pulse parameter's press. The first look only remembers the count.
fn pressed(seen: &mut Option<f32>, now: f32) -> bool { let r = seen.is_some_and(|s| s != now); *seen = Some(now); r }
/// Samples due since the previous cook, tied to the global clock so every audio operator agrees.
#[derive(Default, Clone)] pub struct Slice { last: Option<i64> }
impl Slice {
    pub fn next(&mut self, time: f64, dt: f32) -> usize {
        let now = (time * RATE as f64 + 1e-6).floor() as i64; let first = (dt as f64 * RATE as f64).round() as i64;
        let n = match self.last { Some(l) if l <= now && now - l <= RATE as i64 / 4 => now - l, _ => first.clamp(0, RATE as i64 / 4) };
        self.last = Some(now); n as usize
    }
}
fn slice(cx: &Cx, s: &mut Slice) -> usize { s.next(cx.e.abs_time, cx.e.dt) }

/// Run `f(state, sample, dt)` along every channel. Streams keep their state between frames; stored curves start afresh.
fn stateful<T: Default + 'static>(cx: &mut Cx, mut f: impl FnMut(&mut T, f32, f32) -> f32) -> Res {
    let s = need(cx, 0)?; let dt = step(cx, &s); let keep = live(&s);
    let mut st: Box<HashMap<String, T>> = cx.take();
    if !keep { st.clear(); }
    let mut o = (*s).clone();
    for c in &mut o.ch { let k = st.entry(c.name.clone()).or_default(); for v in &mut c.v { *v = f(k, *v, dt); } }
    st.retain(|k, _| o.ch.iter().any(|c| c.name == *k));
    cx.put(st); ok(o)
}
fn map(cx: &mut Cx, f: impl Fn(f32) -> f32) -> Res { let mut s = (*need(cx, 0)?).clone(); for c in &mut s.ch { for v in &mut c.v { *v = f(*v); } } ok(s) }

// ----- generators -----
fn constant(cx: &mut Cx) -> Res { let mut s = Signal::new(fps(cx.e)); for i in 0..8 { let n = cx.s(&format!("name{i}")); if !n.trim().is_empty() { s.push(n.trim(), vec![cx.f(&format!("value{i}"))]); } } s.dedup(); ok(s) }
#[derive(Default)] struct Lfo { p: f64, reset: Option<f32>, high: bool }
fn lfo(cx: &mut Cx) -> Res {
    let mut st: Box<Lfo> = cx.take();
    let gate = cx.sig(0).map_or(0.0, |s| s.last(0)) > 0.5;
    if pressed(&mut st.reset, cx.f("reset")) || (gate && !st.high) { st.p = 0.0; } else { st.p += (cx.f("freq") * cx.e.dt) as f64; }
    st.high = gate; if st.p.abs() > 1e6 { st.p = st.p.fract(); }
    let (k, a, o, ph, sp) = (cx.m("kind").to_string(), cx.f("amp"), cx.f("offset"), cx.f("phase"), cx.f("spread"));
    let p = st.p; cx.put(st);
    ok(Signal::single(fps(cx.e), (0..cx.i("chans").clamp(1, 512)).map(|i| (format!("chan{}", i + 1), wave(&k, (p + (ph + sp * i as f32) as f64) as f32) * a + o))))
}
fn noise_op(cx: &mut Cx) -> Res {
    let n = cx.i("length").clamp(1, 1_000_000) as usize; let t = if n == 1 || cx.b("animate") { cx.e.abs_time as f32 * cx.f("speed") } else { 0.0 };
    let (a, o, oc, r, sd, per) = (cx.f("amp"), cx.f("offset"), cx.i("octaves"), cx.f("gain"), cx.f("seed"), cx.f("period").max(1e-4));
    let mut s = Signal::new(fps(cx.e));
    for c in 0..cx.i("chans").clamp(1, 512) { s.push(format!("chan{}", c + 1), (0..n).map(|i| noise::fbm(i as f32 / per * 0.1 + 0.13, t, sd * 7.3 + c as f32 * 11.7, oc, r) * 1.6 * a + o).collect()); }
    ok(s)
}
fn pattern(cx: &mut Cx) -> Res {
    let n = cx.i("length").clamp(1, 1_000_000) as usize; let (k, cy, ph, a, o) = (cx.m("kind").to_string(), cx.f("cycles"), cx.f("phase"), cx.f("amp"), cx.f("offset"));
    let mut s = Signal::new(fps(cx.e));
    for c in 0..cx.i("chans").clamp(1, 512) { s.push(format!("chan{}", c + 1), (0..n).map(|i| { let u = i as f32 / if k == "ramp" || k == "gaussian" { (n - 1).max(1) } else { n } as f32;
        (match k.as_str() { "ramp" => u * cy + ph, "gaussian" => (-((u - 0.5) * 6.0 * cy).powi(2) * 0.5).exp(), "random" => py::hash01(i as f64 + c as f64 * 1e5 + ph as f64 * 977.0) as f32, _ => wave(&k, u * cy + ph) }) * a + o }).collect()); }
    ok(s)
}
fn wave_op(cx: &mut Cx) -> Res {
    let r = fps(cx.e); let n = ((cx.f("seconds") * r) as usize).clamp(1, 1_000_000); let (k, p, d, a) = (cx.m("kind").to_string(), cx.f("period").max(1e-4), cx.f("decay"), cx.f("amp"));
    let mut s = Signal::new(r); s.push("chan1", (0..n).map(|i| { let t = i as f32 / r; wave(&k, t / p + cx.f("phase")) * a * (-d * t).exp() }).collect()); ok(s)
}

// ----- combining and naming -----
fn select_channels(cx: &mut Cx) -> Res { let Out::Signal(s) = super::select(cx)? else { return Err("no signal".into()) }; let p = cx.s("channels"); if p.trim() == "*" { return Ok(Out::Signal(s)); } let mut o = (*s).clone(); o.ch.retain(|c| crate::graph::glob_any(&p, &c.name)); let to = cx.s("rename"); if !to.trim().is_empty() { rename_all(&mut o, "*", &to); } ok(o) }
fn combine(op: &str, v: impl Iterator<Item = f32>) -> f32 {
    let mut n = 0; let mut a = 0.0f32;
    for x in v { a = if n == 0 { x } else { match op { "multiply" => a * x, "subtract" => a - x, "divide" => if x == 0.0 { 0.0 } else { a / x }, "minimum" => a.min(x), "maximum" => a.max(x), _ => a + x } }; n += 1; }
    if op == "average" && n > 0 { a / n as f32 } else { a }
}
fn math(cx: &mut Cx) -> Res {
    let ins: Vec<Arc<Signal>> = (0..cx.ins.len()).filter_map(|i| cx.sig(i).cloned()).collect(); if ins.is_empty() { return Err("connect a signal".into()); }
    let lead = ins.iter().find(|s| s.sliced).unwrap_or(&ins[0]).clone();
    let n = if lead.sliced { lead.len() } else { ins.iter().map(|s| s.len()).max().unwrap_or(0) };
    let mut o = Signal { rate: lead.rate, sliced: lead.sliced, ch: vec![] };
    let op = cx.m("inputs").to_string();
    if op == "off" || ins.len() == 1 { for s in &ins { for c in &s.ch { o.push(c.name.clone(), (0..n).map(|i| at(&c.v, i)).collect()); } } }
    else { let cs = ins.iter().map(|s| s.ch.len()).max().unwrap_or(0); for k in 0..cs {
        // A one-channel input applies to every channel of the others.
        let v: Vec<&[f32]> = ins.iter().filter_map(|s| if s.ch.len() == 1 { s.ch.first() } else { s.ch.get(k) }).map(|c| c.v.as_slice()).collect();
        let name = ins.iter().filter(|s| s.ch.len() > 1 || cs == 1).find_map(|s| s.ch.get(k)).map_or(format!("chan{}", k + 1), |c| c.name.clone()); o.push(name, (0..n).map(|i| combine(&op, v.iter().map(|v| at(v, i)))).collect()); } }
    let op = cx.m("channels").to_string();
    if op != "off" { let v = (0..n).map(|i| combine(&op, o.ch.iter().map(|c| at(&c.v, i)))).collect(); let nm = o.ch.first().map_or("chan1".into(), |c| c.name.clone()); o.ch = vec![Chan { name: nm, v }]; }
    let (pre, mul, post) = (cx.f("pre"), cx.f("mul"), cx.f("post")); let (a, b, c, d) = (cx.f("fromlo"), cx.f("fromhi"), cx.f("tolo"), cx.f("tohi")); let (r, cl) = (cx.b("range"), cx.b("clamp"));
    for ch in &mut o.ch { for v in &mut ch.v { *v = (*v + pre) * mul + post; if r { let mut t = if a == b { 0.0 } else { (*v - a) / (b - a) }; if cl { t = t.clamp(0.0, 1.0); } *v = c + (d - c) * t; } } }
    o.dedup(); ok(o)
}
fn merge(cx: &mut Cx) -> Res {
    let ins: Vec<Arc<Signal>> = (0..cx.ins.len()).filter_map(|i| cx.sig(i).cloned()).collect(); if ins.is_empty() { return Err("connect a signal".into()); }
    let lead = ins.iter().find(|s| s.sliced).unwrap_or(&ins[0]); let n = if lead.sliced { lead.len() } else { ins.iter().map(|s| s.len()).max().unwrap_or(0) };
    let mut o = Signal { rate: lead.rate, sliced: lead.sliced, ch: vec![] }; for s in &ins { for c in &s.ch { o.push(c.name.clone(), (0..n).map(|i| at(&c.v, i)).collect()); } }
    o.dedup(); ok(o)
}
/// Text captured by the first `*` of `pat` in `name`.
fn capture<'a>(pat: &str, name: &'a str) -> Option<&'a str> { if !crate::graph::glob(pat, name) { return None; } match pat.split_once('*') { Some((a, b)) if !b.contains(['*', '?']) && !a.contains('?') => name.get(a.len()..name.len().checked_sub(b.len())?), _ => Some("") } }
fn rename_all(s: &mut Signal, from: &str, to: &str) {
    let (f, t): (Vec<&str>, Vec<&str>) = (from.split_whitespace().collect(), to.split_whitespace().collect()); if t.is_empty() { return; }
    let mut k = 0;
    for c in &mut s.ch { let Some((i, m)) = f.iter().enumerate().find_map(|(i, p)| capture(p, &c.name).map(|m| (i, m.to_string()))) else { continue }; let r = if f.len() == t.len() && f.len() > 1 { t[i] } else { t[k.min(t.len() - 1)] }; c.name = r.replace('*', &m); k += 1; }
    s.dedup();
}
fn rename(cx: &mut Cx) -> Res { let mut s = (*need(cx, 0)?).clone(); rename_all(&mut s, &cx.s("from"), &cx.s("to")); ok(s) }
fn reorder(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let mut o = (*s).clone();
    match cx.m("by") { "name" => o.ch.sort_by_key(|c| crate::graph::nat_key(&c.name)), "reverse" => o.ch.reverse(), "rotate" => { let n = o.ch.len(); if n > 0 { o.ch.rotate_left(cx.i("amount").rem_euclid(n as i32) as usize); } }
        _ => { let p = cx.s("order"); let mut ch = vec![]; for q in p.split_whitespace() { for c in &s.ch { if crate::graph::glob(q, &c.name) && !ch.iter().any(|k: &Chan| k.name == c.name) { ch.push(c.clone()); } } } if cx.b("rest") { for c in &s.ch { if !ch.iter().any(|k| k.name == c.name) { ch.push(c.clone()); } } } o.ch = ch; } }
    ok(o)
}
fn shuffle(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let mut o = Signal { rate: s.rate, ..Default::default() }; let n = s.len();
    match cx.m("method") { "swap" => { if n > 4096 { return Err("too many samples to turn into channels (4096 at most)".into()); } for i in 0..n { o.push(format!("chan{}", i + 1), s.ch.iter().map(|c| at(&c.v, i)).collect()); } }
        "sequence" => o.push("chan1", s.ch.iter().flat_map(|c| c.v.iter().copied()).collect()),
        _ => { let k = cx.i("count").max(1) as usize; for c in &s.ch { for (i, p) in c.v.chunks(k).enumerate().take(4096) { let mut p = p.to_vec(); p.resize(k, at(&c.v, n)); o.push(format!("{}_{}", c.name, i + 1), p); } } } }
    ok(o)
}
fn sort(cx: &mut Cx) -> Res { let mut s = (*need(cx, 0)?).clone(); let d = cx.b("descending"); if cx.m("what") == "channels" { s.ch.sort_by(|a, b| at(&a.v, usize::MAX).total_cmp(&at(&b.v, usize::MAX))); if d { s.ch.reverse(); } } else { for c in &mut s.ch { c.v.sort_by(f32::total_cmp); if d { c.v.reverse(); } } } ok(s) }
fn cross(cx: &mut Cx) -> Res { let (a, b) = (need(cx, 0)?, need(cx, 1)?); let t = cx.f("cross").clamp(0.0, 1.0); let lead = if b.sliced && !a.sliced { &b } else { &a }; let n = if lead.sliced { lead.len() } else { a.len().max(b.len()) }; let mut o = Signal { rate: lead.rate, sliced: lead.sliced, ch: vec![] }; for (i, c) in a.ch.iter().enumerate() { let d = b.get(&c.name).or(b.ch.get(i)); o.push(c.name.clone(), (0..n).map(|k| { let x = at(&c.v, k); d.map_or(x, |d| x + (at(&d.v, k) - x) * t) }).collect()); } ok(o) }
fn fan(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?;
    if cx.m("direction") == "in" { let v = (0..s.len()).map(|i| s.ch.iter().position(|c| at(&c.v, i) > 0.5).map_or(-1.0, |k| k as f32)).collect(); let mut o = Signal { rate: s.rate, sliced: s.sliced, ch: vec![] }; o.push("index", v); return ok(o); }
    let n = cx.i("count").clamp(1, 512); let mut o = Signal { rate: s.rate, sliced: s.sliced, ch: vec![] };
    for k in 0..n { o.push(format!("chan{}", k + 1), s.ch.first().map(|c| c.v.iter().map(|v| (v.floor() as i32 == k) as u8 as f32).collect()).unwrap_or_default()); } ok(o)
}
fn lookup(cx: &mut Cx) -> Res { let (i, t) = (need(cx, 0)?, need(cx, 1)?); let ix = i.ch.first().ok_or("no index channel")?; let k = if cx.m("index") == "fraction" { t.len().saturating_sub(1) as f32 } else { 1.0 }; let mut o = Signal { rate: i.rate, sliced: i.sliced, ch: vec![] }; for c in &t.ch { o.push(c.name.clone(), ix.v.iter().map(|x| sample(&c.v, x * k)).collect()); } ok(o) }

// ----- per-sample functions -----
fn function(cx: &mut Cx) -> Res {
    let (k, b, d) = (cx.m("func").to_string(), cx.f("base"), cx.b("degrees")); let a = |x: f32| if d { x.to_radians() } else { x };
    let r = map(cx, |x| { let y = match k.as_str() { "abs" => x.abs(), "sign" => if x == 0.0 { 0.0 } else { x.signum() }, "sqrt" => x.max(0.0).sqrt(), "square" => x * x, "power" => x.abs().powf(b) * x.signum(), "exp" => x.exp(), "log" => x.max(1e-20).ln(), "sin" => a(x).sin(), "cos" => a(x).cos(), "tan" => a(x).tan(), "asin" => x.clamp(-1.0, 1.0).asin(), "acos" => x.clamp(-1.0, 1.0).acos(), "atan" => x.atan(), "inverse" => if x == 0.0 { 0.0 } else { 1.0 / x }, "decibels" => 20.0 * x.abs().max(1e-6).log10(), "from-decibels" => 10f32.powf(x / 20.0), "midi-to-hz" => 440.0 * 2f32.powf((x - 69.0) / 12.0), "fraction" => x - x.floor(), "smoothstep" => { let t = x.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) } _ => x }; if y.is_finite() { y } else { 0.0 } });
    r
}
fn limit_op(cx: &mut Cx) -> Res { let (k, a, b, q) = (cx.m("kind").to_string(), cx.f("lo"), cx.f("hi").max(cx.f("lo")), cx.f("quantize")); let r = (b - a).max(1e-9); map(cx, |x| { let y = match k.as_str() { "loop" => a + (x - a).rem_euclid(r), "mirror" => { let t = (x - a).rem_euclid(2.0 * r); a + if t > r { 2.0 * r - t } else { t } } "off" => x, _ => x.clamp(a, b) }; if q > 0.0 { (y / q).round() * q } else { y } }) }
#[derive(Default)] struct Ex { src: String, m: Option<Rc<py::Module>> }
fn expression(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let src = cx.s("expr"); let id = cx.id;
    if s.len() * s.ch.len() > 20_000 { return Err("too many samples for an expression (20000 at most)".into()); }
    let mut st: Box<Ex> = cx.take();
    let clean = |e: String| e.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':' || c == ' ').trim_start_matches("line 2: ").trim_start_matches("line 1: ").to_string();
    if st.src != src || st.m.is_none() {
        *st = Ex { src: src.clone(), m: None };
        // Checked as an expression first, so the text cannot smuggle in statements.
        let m = py::parse_expr(&src).map_err(clean).and_then(|_| py::parse(&format!("def f_(x, i, n, s, name, t):\n  return ({src}\n  )\n"))).and_then(|p| py::exec(&p, &mut HostCx { e: cx.e, me: id })).map_err(clean);
        match m { Ok(m) => st.m = Some(Rc::new(m)), Err(e) => { cx.put(st); return Err(e); } }
    }
    let m = st.m.clone().unwrap(); cx.put(st);
    let mut o = (*s).clone(); let (n, t) = (s.ch.len() as i64, cx.e.abs_time);
    for (i, c) in o.ch.iter_mut().enumerate() { for (k, v) in c.v.iter_mut().enumerate() {
        let mut h = HostCx { e: cx.e, me: id };
        let r = py::call(&m, "f_", &[V::Num(*v as f64), V::Int(i as i64), V::Int(n), V::Int(k as i64), py::s(&c.name), V::Num(t)], &mut h).and_then(|r| h.to_num(&r)).map_err(clean)?;
        *v = if r.is_finite() { r as f32 } else { 0.0 }; } }
    ok(o)
}

// ----- time and memory -----
fn speed(cx: &mut Cx) -> Res {
    #[derive(Default)] struct Sp { v: HashMap<String, f64>, r: Option<f32> }
    let s = need(cx, 0)?; let dt = step(cx, &s) as f64; let mut st: Box<Sp> = cx.take(); let init = cx.f("start") as f64;
    let gate = cx.sig(1).is_some_and(|s| s.last(0) > 0.5);
    if pressed(&mut st.r, cx.f("reset")) || gate || !live(&s) { st.v.clear(); }
    let (k, a, b) = (cx.m("limit").to_string(), cx.f("lo") as f64, cx.f("hi") as f64); let r = (b - a).max(1e-9); let mut o = (*s).clone();
    for c in &mut o.ch { let p = st.v.entry(c.name.clone()).or_insert(init); for v in &mut c.v { if !gate { *p += *v as f64 * dt; } if k == "loop" { *p = a + (*p - a).rem_euclid(r); } else if k == "clamp" { *p = p.clamp(a, a.max(b)); } *v = *p as f32; } }
    cx.put(st); ok(o)
}
#[derive(Default)] struct Two { a: f32, b: f32, on: bool }
fn filter(cx: &mut Cx) -> Res {
    let w = cx.f("width").max(0.0); let k = cx.m("kind").to_string(); let s = need(cx, 0)?;
    if !live(&s) {
        let r = ((w * s.rate * 0.5) as usize).min(5000); let mut o = (*s).clone(); if r == 0 { return ok(o); }
        for c in &mut o.ch { let v = c.v.clone(); for (i, x) in c.v.iter_mut().enumerate() { let (a, b) = (i.saturating_sub(r), (i + r + 1).min(v.len())); if k == "median" { let mut q = v[a..b].to_vec(); q.sort_by(f32::total_cmp); *x = q[q.len() / 2]; } else { let (mut t, mut n) = (0.0, 0.0); for (j, y) in v[a..b].iter().enumerate() { let d = (a + j) as f32 - i as f32; let g = if k == "box" { 1.0 } else { (-(d / r as f32).powi(2) * 3.0).exp() }; t += y * g; n += g; } *x = t / n; } } }
        return ok(o);
    }
    if k == "median" || k == "box" {
        let n = if s.sliced { (w * s.rate) as usize } else { (w / cx.e.dt.max(1e-4)) as usize }.clamp(1, if k == "median" { 512 } else { 48_000 });
        #[derive(Default)] struct H { q: VecDeque<f32>, sum: f64 }
        return stateful(cx, |h: &mut H, x, _| { h.q.push_back(x); h.sum += x as f64; while h.q.len() > n { h.sum -= h.q.pop_front().unwrap() as f64; } if k == "box" { (h.sum / h.q.len() as f64) as f32 } else { let mut v: Vec<f32> = h.q.iter().copied().collect(); v.sort_by(f32::total_cmp); v[v.len() / 2] } });
    }
    let (euro, beta) = (k == "adaptive", cx.f("beta"));
    stateful(cx, |s: &mut Two, x, dt| {
        if !s.on { *s = Two { a: x, b: if euro { 0.0 } else { x }, on: true }; return x; } if w <= 0.0 || dt <= 0.0 { s.a = x; if !euro { s.b = x; } return x; }
        // Adaptive: smooth when still, quick when moving. Otherwise two cascaded one-pole filters.
        if euro { let d = (x - s.a) / dt; let kd = 1.0 - (-dt * TAU).exp(); s.b += (d - s.b) * kd; let fc = 0.5 / w + beta * s.b.abs(); s.a += (x - s.a) * (1.0 - (-dt * TAU * fc).exp()); s.a } else { let k = 1.0 - (-dt * 4.0 / w).exp(); s.a += (x - s.a) * k; s.b += (s.a - s.b) * k; s.b }
    })
}
fn lag(cx: &mut Cx) -> Res { let (u, d, m) = (cx.f("up"), cx.f("down"), cx.f("maxrate")); stateful(cx, |s: &mut Two, x, dt| { if !s.on { s.on = true; s.a = x; return x; } let l = if x > s.a { u } else { d }; let mut e = (x - s.a) * if l > 0.0 { 1.0 - (-dt * 2.302585 / l).exp() } else { 1.0 }; if m > 0.0 { e = e.clamp(-m * dt, m * dt); } s.a += e; s.a }) }
fn spring(cx: &mut Cx) -> Res { let (k, d, m) = (cx.f("stiffness").max(0.0), cx.f("damping").max(0.0), cx.f("mass").max(0.01)); stateful(cx, |s: &mut Two, x, dt| { if !s.on { *s = Two { a: x, b: 0.0, on: true }; return x; } let n = (dt / 0.002).ceil().clamp(1.0, 100.0); let h = dt.min(0.2) / n; for _ in 0..n as i32 { s.b += ((x - s.a) * k - s.b * d) / m * h; s.a += s.b * h; } if !s.a.is_finite() || s.a.abs() > 1e9 { *s = Two { a: x, b: 0.0, on: true }; } s.a }) }
fn slope(cx: &mut Cx) -> Res { let per = cx.m("per") == "second"; stateful(cx, |s: &mut Two, x, dt| { let r = if s.on { x - s.a } else { 0.0 }; s.a = x; s.on = true; if per { if dt > 0.0 { r / dt } else { 0.0 } } else { r } }) }
/// Attack, decay, sustain, release envelope.
#[derive(Default, Clone)] pub struct Adsr { pub level: f32, stage: u8, high: bool }
impl Adsr {
    pub fn step(&mut self, gate: bool, fire: bool, dt: f32, [a, d, s, r]: [f32; 4]) -> f32 {
        if (gate && !self.high) || fire { self.stage = 1; } self.high = gate;
        let mv = |t: f32| if t > 1e-5 { dt / t } else { 1.0 };
        match self.stage { 1 => { self.level += mv(a); if self.level >= 1.0 { self.level = 1.0; self.stage = 2; } }
            2 => { self.level -= mv(d) * (1.0 - s); if self.level <= s { self.level = s; self.stage = 3; } } 3 => { if gate { self.level = s; } else { self.stage = 4; } } 4 => { self.level -= mv(r) * s.max(0.001); if self.level <= 0.0 { self.level = 0.0; self.stage = 0; } } _ => {} }
        self.level
    }
}
fn trigger(cx: &mut Cx) -> Res {
    #[derive(Default)] struct T { e: HashMap<String, Adsr>, p: Option<f32> }
    let mut st: Box<T> = cx.take(); let fire = pressed(&mut st.p, cx.f("fire")); let th = cx.f("threshold"); let k = [cx.f("attack"), cx.f("decay"), cx.f("sustain").clamp(0.0, 1.0), cx.f("release")]; let (amp, held) = (cx.f("amp"), cx.b("gate"));
    let s = cx.sig(0).cloned().unwrap_or_else(|| Arc::new(Signal::single(fps(cx.e), [("chan1".into(), 0.0)]))); let dt = step(cx, &s); let mut o = (*s).clone();
    for c in &mut o.ch { let e = st.e.entry(c.name.clone()).or_default(); let mut f = fire; for v in &mut c.v { *v = e.step(*v > th || held, f, dt, k) * amp; f = false; } }
    cx.put(st); ok(o)
}
fn count(cx: &mut Cx) -> Res {
    #[derive(Default)] struct C { v: HashMap<String, (f32, bool)>, r: Option<f32> }
    let s = need(cx, 0)?; let mut st: Box<C> = cx.take(); if pressed(&mut st.r, cx.f("reset")) || cx.sig(1).is_some_and(|s| s.last(0) > 0.5) || !live(&s) { for v in st.v.values_mut() { v.0 = 0.0; } }
    let (th, inc, lim, how) = (cx.f("threshold"), cx.f("step"), cx.f("limit"), cx.m("atlimit").to_string()); let fall = cx.m("edge") == "falling"; let mut o = (*s).clone();
    for c in &mut o.ch { let e = st.v.entry(c.name.clone()).or_default(); for v in &mut c.v { let on = (*v > th) != fall; if on && !e.1 { e.0 += inc; if lim > 0.0 { if how == "loop" { e.0 = e.0.rem_euclid(lim); } else { e.0 = e.0.clamp(-lim, lim); } } } e.1 = on; *v = e.0; } }
    cx.put(st); ok(o)
}
fn logic(cx: &mut Cx) -> Res {
    #[derive(Default)] struct L { high: HashMap<String, (bool, bool)> }
    let ins: Vec<Arc<Signal>> = (0..cx.ins.len()).filter_map(|i| cx.sig(i).cloned()).collect(); if ins.is_empty() { return Err("connect a signal".into()); }
    let mut st: Box<L> = cx.take(); let (k, a, b, mode) = (cx.m("test").to_string(), cx.f("value"), cx.f("high"), cx.m("output").to_string()); let n = ins.iter().map(|s| s.len()).max().unwrap_or(0);
    let t = |x: f32| match k.as_str() { "below" => x < a, "equal" => (x - a).abs() < 1e-5, "between" => x >= a && x <= b, "outside" => x < a || x > b, _ => x > a };
    let mut o = Signal { rate: ins[0].rate, sliced: ins[0].sliced, ch: vec![] }; for s in &ins { for c in &s.ch { o.push(c.name.clone(), (0..n).map(|i| t(at(&c.v, i)) as u8 as f32).collect()); } }
    let comb = cx.m("combine").to_string(); if comb != "off" { let v = (0..n).map(|i| { let h = o.ch.iter().filter(|c| c.v[i] > 0.5).count(); (match comb.as_str() { "and" => h == o.ch.len(), "or" => h > 0, "xor" => h % 2 == 1, _ => h == 0 }) as u8 as f32 }).collect(); o.ch = vec![Chan { name: "chan1".into(), v }]; } o.dedup();
    if mode != "state" { for c in &mut o.ch { let e = st.high.entry(c.name.clone()).or_default(); for v in &mut c.v { let on = *v > 0.5; let up = on && !e.0; let dn = !on && e.0; e.0 = on; if up && mode == "toggle" { e.1 = !e.1; } *v = (match mode.as_str() { "rising" => up, "falling" => dn, _ => e.1 }) as u8 as f32; } } }
    cx.put(st); ok(o)
}
fn hold(cx: &mut Cx) -> Res {
    #[derive(Default)] struct H { o: Option<Signal>, high: bool, p: Option<f32> }
    let s = need(cx, 0)?; let mut st: Box<H> = cx.take(); let g = cx.sig(1).map(|s| s.last(0) > 0.5); let p = pressed(&mut st.p, cx.f("take")); let on = g.unwrap_or(false);
    let grab = p || st.o.is_none() || match cx.m("when") { "while-on" => on, "while-off" => !on && g.is_some(), _ => on && !st.high }; st.high = on; if grab { st.o = Some((*s).clone()); } let o = st.o.clone().unwrap(); cx.put(st); ok(o)
}
fn delay(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let d = cx.f("delay").clamp(0.0, 60.0);
    if !live(&s) { let k = d * s.rate; let mut o = (*s).clone(); for c in &mut o.ch { let v = c.v.clone(); for (i, x) in c.v.iter_mut().enumerate() { *x = sample(&v, i as f32 - k); } } return ok(o); }
    #[derive(Default)] struct D { q: VecDeque<(f32, f32)>, age: f32, last: f32 }
    if s.sliced { let n = (d * s.rate) as usize; return stateful(cx, |h: &mut D, x, _| { h.q.push_back((0.0, x)); while h.q.len() > n + 1 { h.q.pop_front(); } if h.q.len() == n + 1 { h.q[0].1 } else { 0.0 } }); }
    stateful(cx, |h: &mut D, x, dt| { h.age += dt; let now = h.age; if h.q.is_empty() && h.last == 0.0 { h.last = x; } h.q.push_back((now, x)); while h.q.front().is_some_and(|f| f.0 <= now - d + 1e-5) { h.last = h.q.pop_front().unwrap().1; } h.last })
}
#[derive(Default)] struct Tape { ch: Vec<(String, VecDeque<f32>)>, r: Option<f32>, rate: f32 }
impl Tape {
    fn add(&mut self, s: &Signal, max: usize) { self.ch.retain(|c| s.ch.iter().any(|k| k.name == c.0)); let have = self.ch.first().map_or(0, |c| c.1.len()); for k in &s.ch { if !self.ch.iter().any(|c| c.0 == k.name) { self.ch.push((k.name.clone(), std::iter::repeat_n(at(&k.v, 0), have).collect())); } } for c in &mut self.ch { if let Some(k) = s.get(&c.0) { c.1.extend(&k.v); } while c.1.len() > max { c.1.pop_front(); } } }
    fn out(&self) -> Signal { Signal { rate: self.rate, sliced: false, ch: self.ch.iter().map(|(n, v)| Chan { name: n.clone(), v: v.iter().copied().collect() }).collect() } }
}
fn trail(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let mut st: Box<Tape> = cx.take(); if pressed(&mut st.r, cx.f("reset")) { st.ch.clear(); } st.rate = if s.sliced { s.rate } else { fps(cx.e) };
    let n = ((cx.f("window").max(0.0) * st.rate) as usize).clamp(1, 480_000); if st.ch.is_empty() { st.add(&Signal { ch: s.ch.iter().map(|c| Chan { name: c.name.clone(), v: vec![at(&c.v, 0); n] }).collect(), ..Default::default() }, n); }
    if cx.b("capture") { if live(&s) { st.add(&s, n); } else { st.add(&Signal { ch: s.ch.iter().map(|c| Chan { name: c.name.clone(), v: vec![at(&c.v, usize::MAX)] }).collect(), ..Default::default() }, n); } } let o = st.out(); cx.put(st); ok(o)
}
fn record(cx: &mut Cx) -> Res { let s = need(cx, 0)?; let mut st: Box<Tape> = cx.take(); if pressed(&mut st.r, cx.f("reset")) { st.ch.clear(); } st.rate = if s.sliced { s.rate } else { fps(cx.e) }; let max = ((cx.f("max").max(0.0) * st.rate) as usize).clamp(1, 5_000_000); let full = st.ch.first().is_some_and(|c| c.1.len() >= max); if cx.b("record") && !full { st.add(&s, max); } let mut o = st.out(); if o.ch.is_empty() { for c in &s.ch { o.push(c.name.clone(), vec![0.0]); } } let l = o.len(); cx.info(format!("{:.2} s recorded", l as f32 / o.rate)); cx.put(st); ok(o) }
fn resample(cx: &mut Cx) -> Res { let s = need(cx, 0)?; let r = if cx.f("rate") > 0.0 { cx.f("rate") } else { s.rate }; let n = if cx.m("by") == "length" { cx.i("length").max(1) as usize } else { ((s.len() as f32 / s.rate * r).round() as usize).max(1) }.min(5_000_000); let k = if n > 1 { s.len().saturating_sub(1) as f32 / (n - 1) as f32 } else { 0.0 }; let near = cx.m("interp") == "hold"; let mut o = Signal::new(if cx.m("by") == "length" { s.rate } else { r }); for c in &s.ch { o.push(c.name.clone(), (0..n).map(|i| { let x = i as f32 * k; if near { at(&c.v, x as usize) } else { sample(&c.v, x) } }).collect()); } ok(o) }
fn trim(cx: &mut Cx) -> Res { let s = need(cx, 0)?; let n = s.len(); let (a, b) = if cx.m("unit") == "samples" { (cx.f("start"), cx.f("end")) } else if cx.m("unit") == "seconds" { (cx.f("start") * s.rate, cx.f("end") * s.rate) } else { (cx.f("start") * n as f32, cx.f("end") * n as f32) }; let a = (a.max(0.0) as usize).min(n.saturating_sub(1)); let b = (b.max(0.0).round() as usize).clamp(a + 1, n.max(a + 1)); let mut o = (*s).clone(); for c in &mut o.ch { c.v = c.v.get(a..b.min(c.v.len())).unwrap_or(&[]).to_vec(); } ok(o) }
fn envelope(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; let (a, r, g) = (cx.f("attack"), cx.f("release"), cx.f("gain")); let rms = cx.m("kind") == "rms"; let n = s.len().max(1) as f32; let dt = cx.e.dt;
    if live(&s) { let t = Signal { rate: fps(cx.e), sliced: false, ch: s.ch.iter().map(|c| Chan { name: c.name.clone(), v: vec![if rms { (c.v.iter().map(|x| x * x).sum::<f32>() / n).sqrt() } else { c.v.iter().fold(0.0, |m, x| m.max(x.abs())) }] }).collect() };
        let mut st: Box<HashMap<String, f32>> = cx.take(); let mut o = t; for c in &mut o.ch { let e = st.entry(c.name.clone()).or_insert(0.0); let x = c.v[0]; let k = if x > *e { a } else { r }; *e += (x - *e) * if k > 0.0 { 1.0 - (-dt * 2.3026 / k).exp() } else { 1.0 }; c.v[0] = *e * g; } cx.put(st); return ok(o); }
    stateful(cx, |e: &mut f32, x, dt| { let x = x.abs(); let k = if x > *e { a } else { r }; *e += (x - *e) * if k > 0.0 { 1.0 - (-dt * 2.3026 / k).exp() } else { 1.0 }; *e * g })
}
fn stat(k: &str, v: &[f32]) -> f32 {
    if v.is_empty() { return 0.0; } let n = v.len() as f32; let sum = v.iter().map(|x| *x as f64).sum::<f64>() as f32; let mean = sum / n;
    match k { "sum" => sum, "minimum" => v.iter().copied().fold(f32::MAX, f32::min), "maximum" => v.iter().copied().fold(f32::MIN, f32::max), "peak" => v.iter().fold(0.0, |m, x| m.max(x.abs())), "rms" => (v.iter().map(|x| x * x).sum::<f32>() / n).sqrt(), "deviation" => (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt(), "median" => { let mut q = v.to_vec(); q.sort_by(f32::total_cmp); q[q.len() / 2] } "first" => v[0], "last" => v[v.len() - 1], "range" => stat("maximum", v) - stat("minimum", v), "peak-index" => v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0.0, |p| p.0 as f32), _ => mean }
}
fn analyze(cx: &mut Cx) -> Res { let s = need(cx, 0)?; let k = cx.m("func"); if cx.m("across") == "channels" { let mut o = Signal { rate: s.rate, sliced: s.sliced, ch: vec![] }; o.push(k, (0..s.len()).map(|i| stat(k, &s.ch.iter().map(|c| at(&c.v, i)).collect::<Vec<_>>())).collect()); return ok(o); } ok(Signal::single(fps(cx.e), s.ch.iter().map(|c| (c.name.clone(), stat(k, &c.v))))) }

// ----- clocks and animation -----
fn timer(cx: &mut Cx) -> Res {
    #[derive(Default)] struct T { t: f64, on: bool, cycle: i32, done: bool, p: Option<f32>, high: bool, begun: bool }
    let mut st: Box<T> = cx.take(); let g = cx.sig(0).is_some_and(|s| s.last(0) > 0.5); let len = cx.f("length").max(0.001) as f64; let cyc = cx.i("cycles");
    let fire = pressed(&mut st.p, cx.f("start")) || (g && !st.high) || (cx.b("auto") && !st.begun); st.high = g; st.begun = true;
    let mut pulse = 0.0;
    if fire { let (p, h) = (st.p, st.high); *st = T { on: true, p, high: h, begun: true, ..Default::default() }; } else if st.on && cx.b("play") {
        st.t += cx.e.dt as f64; if st.t >= len { let k = (st.t / len).floor(); st.cycle += k as i32; st.t -= k * len; pulse = 1.0; if cyc > 0 && st.cycle >= cyc { st.on = false; st.done = true; st.cycle = cyc; st.t = len; } } }
    let v = [("fraction", (st.t / len) as f32), ("seconds", st.t as f32), ("running", st.on as u8 as f32), ("done", st.done as u8 as f32), ("cycle", st.cycle as f32), ("cycle_pulse", pulse)]; cx.put(st);
    ok(Signal::single(fps(cx.e), v.map(|(n, x)| (n.to_string(), x))))
}
fn beat(cx: &mut Cx) -> Res {
    #[derive(Default)] struct B { last: Option<i64> }
    let bpm = if cx.f("bpm") > 0.0 { cx.f("bpm") as f64 } else { cx.e.g.timeline.bpm }; let t = if cx.m("clock") == "timeline" { cx.e.seconds() } else { cx.e.abs_time };
    let b = t * bpm / 60.0 / cx.f("period").max(0.01) as f64 + cx.f("phase") as f64; let k = b.floor() as i64; let mut st: Box<B> = cx.take(); let p = st.last.is_some_and(|l| l != k) || st.last.is_none(); st.last = Some(k); cx.put(st); let bar = cx.i("beats").max(1) as i64;
    ok(Signal::single(fps(cx.e), [("ramp".to_string(), (b - b.floor()) as f32), ("pulse".into(), p as u8 as f32), ("count".into(), k as f32), ("beat".into(), k.rem_euclid(bar) as f32), ("bar".into(), k.div_euclid(bar) as f32), ("bar_ramp".into(), ((b / bar as f64).rem_euclid(1.0)) as f32), ("bpm".into(), bpm as f32)]))
}
fn timeline(cx: &mut Cx) -> Res { let e = &cx.e; let t = &e.g.timeline; let b = e.seconds() * t.bpm / 60.0; ok(Signal::single(t.fps as f32, [("frame", e.frame.floor()), ("seconds", e.seconds()), ("fraction", (e.frame - t.start as f64) / (t.end - t.start).max(1) as f64), ("beat", b), ("playing", e.playing as u8 as f64), ("abs_seconds", e.abs_time), ("abs_frame", e.abs_frame as f64), ("fps", e.fps as f64)].map(|(n, v)| (n.to_string(), v as f32)))) }

/// One animation key. `interp` describes the segment that starts here: hold, linear or smooth.
#[derive(Clone, Debug, PartialEq)] pub struct Key { pub channel: String, pub t: f32, pub v: f32, pub interp: String }
/// Lines of `channel,seconds,value,interp`; malformed lines and `#` comments are skipped.
pub fn parse_keys(s: &str) -> Vec<Key> {
    let mut k: Vec<Key> = s.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| { let p: Vec<&str> = l.split(',').map(|x| x.trim()).collect(); if p.len() < 3 || p[0].is_empty() { return None; } let f = |x: &str| x.parse::<f32>().ok().filter(|f| f.is_finite()); Some(Key { channel: p[0].into(), t: f(p[1])?, v: f(p[2])?, interp: p.get(3).copied().filter(|i| matches!(*i, "hold" | "linear" | "smooth")).unwrap_or("smooth").into() }) }).collect();
    // By channel in the order they first appear, then by time, so moving a key never reorders the channels.
    let n = key_channels(&k); k.sort_by(|a, b| { let at = |k: &Key| n.iter().position(|n| *n == k.channel); at(a).cmp(&at(b)).then(a.t.total_cmp(&b.t)) }); k
}
pub fn write_keys(k: &[Key]) -> String { let names = key_channels(k); let mut o = String::from("# channel,seconds,value,interp\n"); for n in names { let mut c: Vec<&Key> = k.iter().filter(|k| k.channel == n).collect(); c.sort_by(|a, b| a.t.total_cmp(&b.t)); for k in c { o += &format!("{},{},{},{}\n", k.channel.replace([',', '\n'], "_"), k.t, k.v, k.interp); } } o }
/// Channel names in order of first appearance.
pub fn key_channels(k: &[Key]) -> Vec<String> { let mut n: Vec<String> = vec![]; for k in k { if !n.contains(&k.channel) { n.push(k.channel.clone()); } } n }
/// Value of `channel` at time `t`. Keys must be sorted by time, as `parse_keys` returns them.
pub fn eval_keys(k: &[Key], channel: &str, t: f32) -> f32 {
    let c: Vec<&Key> = k.iter().filter(|k| k.channel == channel).collect(); let (Some(f), Some(l)) = (c.first(), c.last()) else { return 0.0 };
    if t <= f.t { return f.v; } if t >= l.t { return l.v; }
    let i = c.partition_point(|k| k.t <= t) - 1; let (a, b) = (c[i], c[i + 1]); let d = b.t - a.t; let u = if d > 0.0 { (t - a.t) / d } else { 1.0 };
    match a.interp.as_str() { "hold" => a.v, "linear" => a.v + (b.v - a.v) * u, _ => {
        // Cubic through the neighbours, flat at peaks so it never overshoots.
        let m = |i: usize| { if i == 0 || i + 1 >= c.len() { return 0.0; } let (p, q, r) = (c[i - 1], c[i], c[i + 1]); let (s0, s1) = ((q.v - p.v) / (q.t - p.t).max(1e-6), (r.v - q.v) / (r.t - q.t).max(1e-6)); if s0 * s1 <= 0.0 { 0.0 } else { 2.0 * s0 * s1 / (s0 + s1) } };
        let (u2, u3) = (u * u, u * u * u); (2.0 * u3 - 3.0 * u2 + 1.0) * a.v + (u3 - 2.0 * u2 + u) * d * m(i) + (3.0 * u2 - 2.0 * u3) * b.v + (u3 - u2) * d * m(i + 1) } }
}
/// Time a keyframe operator is reading, after its clock, speed and end behaviour.
pub fn keyframe_time(e: &mut Engine, id: crate::graph::NodeId, k: &[Key]) -> Option<f32> {
    if e.g.get(id).is_some_and(|n| n.ty.ty == "animation") { return super::comp_more::animation_time(e, id); }
    let t = match e.pstr(id, "clock").as_str() { "absolute" => e.abs_time as f32, "position" => e.pnum(id, "position") as f32, "input" => return None, _ => e.seconds() as f32 } * e.pnum(id, "speed") as f32;
    Some(wrap_time(t, k, &e.pstr(id, "extend")))
}
fn wrap_time(t: f32, k: &[Key], extend: &str) -> f32 {
    let end = k.iter().map(|k| k.t).fold(0.0, f32::max);
    match extend { "loop" if end > 0.0 => t.rem_euclid(end), "mirror" if end > 0.0 => { let m = t.rem_euclid(end * 2.0); if m > end { end * 2.0 - m } else { m } } _ => t }
}
fn keyframe(cx: &mut Cx) -> Res {
    let k = parse_keys(&cx.node().text); if k.is_empty() { return Err("no keys yet: press E to open the curve editor".into()); }
    let id = cx.id; let t = match keyframe_time(cx.e, id, &k) { Some(t) => t, None => { let t = cx.sig(0).map_or(0.0, |s| s.last(0)) * cx.f("speed"); wrap_time(t, &k, cx.m("extend")) } };
    ok(Signal::single(fps(cx.e), key_channels(&k).into_iter().map(|n| { let v = eval_keys(&k, &n, t); (n, v) })))
}

// ----- input devices, network -----
fn mouse(cx: &mut Cx) -> Res { let i = &cx.e.input; let b = |k: usize| i.buttons[k] as u8 as f32; ok(Signal::single(fps(cx.e), [("x", i.mouse[0]), ("y", i.mouse[1]), ("left", b(0)), ("right", b(1)), ("middle", b(2)), ("wheel", i.wheel)].map(|(n, v)| (n.to_string(), v)))) }
fn keyboard(cx: &mut Cx) -> Res { let k = cx.s("keys"); let mut s = Signal::new(fps(cx.e)); for n in k.split_whitespace() { s.push(format!("k_{}", n.to_lowercase()), vec![cx.e.input.keys.contains(&n.to_lowercase()) as u8 as f32]); } if cx.b("any") { s.push("any", vec![!cx.e.input.keys.is_empty() as u8 as f32]); } s.dedup(); ok(s) }
/// Keeps a device open while its settings stay the same. A failure is retried when they change or after two seconds.
struct Dev<T> { key: String, d: Option<T>, err: String, at: f64, vals: BTreeMap<String, f32>, slice: Slice }
impl<T> Default for Dev<T> { fn default() -> Self { Dev { key: String::new(), d: None, err: String::new(), at: 0.0, vals: BTreeMap::new(), slice: Slice::default() } } }
impl<T> Dev<T> { fn open(&mut self, key: String, now: f64, f: impl FnOnce() -> Result<T, String>) -> Result<(), String> { if self.key != key || (self.d.is_none() && now - self.at > 2.0) { self.d = None; let changed = self.key != key; self.key = key; self.at = now; if changed { self.vals.clear(); } match f() { Ok(d) => { self.d = Some(d); self.err.clear(); } Err(e) => self.err = e } } if self.d.is_some() { Ok(()) } else { Err(self.err.clone()) } } }
fn off(cx: &mut Cx, what: &str) -> Res { cx.e.rt.entry(cx.id).or_default().state = None; Err(format!("{what} is off (turn on 'Active')")) }
fn midi_in(cx: &mut Cx) -> Res { if !cx.b("on") { return off(cx, "MIDI input"); } let d = cx.s("device"); let mut st: Box<Dev<io::MidiIn>> = cx.take(); let r = st.open(format!("k{d}"), cx.e.abs_time, || io::MidiIn::open(&d)); let o = st.d.as_ref().map(|m| (m.values(), m.name.clone())); cx.put(st); r?; let (v, n) = o.unwrap(); cx.info(n); let f = cx.s("channels"); ok(Signal::single(fps(cx.e), v.into_iter().filter(|(k, _)| crate::graph::glob_any(&f, k)))) }
fn midi_out(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; if !cx.b("on") || cx.e.offline { cx.e.rt.entry(cx.id).or_default().state = None; return Ok(Out::Signal(s)); } let d = cx.s("device"); let mut st: Box<Dev<io::MidiOut>> = cx.take(); let mut r = st.open(format!("k{d}"), cx.e.abs_time, || io::MidiOut::open(&d));
    if r.is_ok() { for (i, c) in s.ch.iter().enumerate() { let v = s.last(i); let old = st.vals.get(&c.name).copied(); if old != Some(v) && !(old.is_none() && v == 0.0 && c.name.contains('n')) && let Some(m) = io::midi_message(&c.name, v) && let Some(o) = &mut st.d && let Err(e) = o.send(&m) { r = Err(e); } st.vals.insert(c.name.clone(), v); } } cx.put(st); r?; Ok(Out::Signal(s))
}
fn osc_in(cx: &mut Cx) -> Res {
    if !cx.b("on") { return off(cx, "OSC input"); } let (a, p, f) = (cx.s("address"), cx.i("port").clamp(1, 65535) as u16, cx.s("channels")); let mut st: Box<Dev<io::OscIn>> = cx.take(); let r = st.open(format!("{a}:{p}"), cx.e.abs_time, || io::OscIn::open(&a, p));
    if let Some(d) = &mut st.d { for (n, v) in d.poll() { let n = n.trim_matches('/').to_string(); for (i, x) in v.iter().enumerate() { let k = if v.len() == 1 { n.clone() } else { format!("{n}{}", i + 1) }; if st.vals.len() < 4096 || st.vals.contains_key(&k) { st.vals.insert(k, *x); } } } }
    let v = st.vals.clone(); cx.put(st); r?; ok(Signal::single(fps(cx.e), v.into_iter().filter(|(k, _)| crate::graph::glob_any(&f, k))))
}
fn osc_out(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; if !cx.b("on") || cx.e.offline { cx.e.rt.entry(cx.id).or_default().state = None; return Ok(Out::Signal(s)); } let (h, p, pre, all) = (cx.s("host"), cx.i("port").clamp(1, 65535) as u16, cx.s("prefix"), cx.m("send") == "always"); let mut st: Box<Dev<io::OscOut>> = cx.take(); let mut r = st.open(format!("{h}:{p}"), cx.e.abs_time, || io::OscOut::open(&h, p));
    if r.is_ok() { for (i, c) in s.ch.iter().enumerate() { let v = s.last(i); if all || st.vals.get(&c.name) != Some(&v) { let a = format!("/{}/{}", pre.trim_matches('/'), c.name.trim_matches('/')).replace("//", "/"); if let Some(o) = &st.d && let Err(e) = o.send(&a, &[v]) { r = Err(e); } st.vals.insert(c.name.clone(), v); } } } cx.put(st); r?; Ok(Out::Signal(s))
}

// ----- audio -----
fn audio(ch: Vec<(&str, Vec<f32>)>) -> Signal { Signal { rate: RATE, sliced: true, ch: ch.into_iter().map(|(n, v)| Chan { name: n.into(), v }).collect() } }
fn audio_file(cx: &mut Cx) -> Res {
    #[derive(Default)] struct A { key: String, l: Option<io::Loader>, pos: f64, cue: Option<f32>, s: Slice }
    let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a sound file".into()); } let mut st: Box<A> = cx.take(); let f = cx.e.file(&p); let key = f.display().to_string();
    if st.key != key { st.key = key; st.l = Some(io::Loader::start(f)); st.pos = 0.0; } let n = slice(cx, &mut st.s); if pressed(&mut st.cue, cx.f("cue")) { st.pos = 0.0; }
    // Offline renders must not start before the file is ready.
    let got = loop { match st.l.as_ref().and_then(|l| l.get()) { None if cx.e.offline => std::thread::sleep(std::time::Duration::from_millis(5)), g => break g } };
    let c = match got { None => { cx.put(st); return ok(audio(vec![("left", vec![0.0; n]), ("right", vec![0.0; n])])); } Some(Err(e)) => { cx.put(st); return Err(format!("{p}: {e}")); } Some(Ok(c)) => c };
    let len = c.l.len().max(1) as f64; let g = cx.f("gain"); let sp = if cx.b("play") { cx.f("speed") as f64 } else { 0.0 }; if cx.m("mode") == "timeline" { let t = cx.e.seconds() * RATE as f64; if (t - st.pos).abs() > RATE as f64 * 0.1 { st.pos = t; } }
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]); if sp != 0.0 { for i in 0..n { if cx.b("loop") { st.pos = st.pos.rem_euclid(len); } if st.pos >= 0.0 && st.pos < len { let k = st.pos as usize; let t = (st.pos - k as f64) as f32; let q = |v: &[f32]| { let a = v[k]; a + (at(v, k + 1) - a) * t }; l[i] = q(&c.l) * g; r[i] = q(&c.r) * g; } st.pos += sp; } st.pos = st.pos.clamp(-1.0, len); }
    cx.info(format!("{:.1} / {:.1} s", st.pos / RATE as f64, len / RATE as f64)); cx.put(st); ok(audio(vec![("left", l), ("right", r)]))
}
fn audio_device(cx: &mut Cx) -> Res { if !cx.b("on") { return off(cx, "audio input"); } let d = cx.s("device"); let mut st: Box<Dev<io::AudioIn>> = cx.take(); let n = slice(cx, &mut st.slice); let r = st.open(format!("k{d}"), cx.e.abs_time, || io::AudioIn::open(&d)); let g = cx.f("gain"); let o = st.d.as_mut().map(|a| (a.take(n), a.name.clone())); cx.put(st); r?; let ([l, q], nm) = o.unwrap(); cx.info(nm); let m = |v: Vec<f32>| v.into_iter().map(|x| x * g).collect::<Vec<_>>(); ok(audio(vec![("left", m(l)), ("right", m(q))])) }
/// Band-limited step correction, which keeps saw and square waves from sounding harsh.
fn blep(p: f32, d: f32) -> f32 { if p < d { let t = p / d; t + t - t * t - 1.0 } else if p > 1.0 - d { let t = (p - 1.0) / d; t * t + t + t + 1.0 } else { 0.0 } }
#[derive(Default)] struct Osc { p: f32, s: Slice, seed: u32, f: Option<f32>, a: Option<f32>, pink: [f32; 3] }
impl Osc {
    /// `n` samples; frequency and level glide across the slice so changes do not click.
    fn run(&mut self, k: &str, n: usize, freq: f32, amp: f32, m: Option<&[f32]>) -> Vec<f32> {
        let (f0, a0) = (self.f.unwrap_or(freq), self.a.unwrap_or(amp)); let mut o = Vec::with_capacity(n);
        for i in 0..n { let u = (i + 1) as f32 / n as f32; let f = ((f0 + (freq - f0) * u) * m.map_or(1.0, |m| at(m, i).clamp(-10.0, 10.0).exp2())).clamp(0.0, RATE * 0.45); let d = f / RATE; let p = self.p;
            let mut white = || { self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223); self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0 };
            let x = match k { "triangle" => 1.0 - 4.0 * (p - 0.5).abs(), "saw" => 2.0 * p - 1.0 - blep(p, d.max(1e-6)), "square" => (if p < 0.5 { 1.0 } else { -1.0 }) + blep(p, d.max(1e-6)) - blep((p + 0.5).fract(), d.max(1e-6)), "white" => white(), "pink" => { let w = white(); let b = &mut self.pink; b[0] = 0.99765 * b[0] + w * 0.099046; b[1] = 0.963 * b[1] + w * 0.2965164; b[2] = 0.57 * b[2] + w * 1.0526913; (b[0] + b[1] + b[2] + w * 0.1848) * 0.2 } _ => (p * TAU).sin() };
            o.push(x * (a0 + (amp - a0) * u)); self.p = (p + d).fract(); }
        self.f = Some(freq); self.a = Some(amp); o
    }
}
fn audio_osc(cx: &mut Cx) -> Res { let mut st: Box<Osc> = cx.take(); let n = slice(cx, &mut st.s); let m = cx.sig(0).cloned(); let k = cx.m("kind").to_string(); let v = st.run(&k, n, cx.f("freq"), cx.f("amp"), m.as_ref().and_then(|s| s.ch.first()).map(|c| c.v.as_slice())); cx.put(st); ok(audio(vec![("chan1", v)])) }
#[derive(Clone, Copy, Default)] struct Biquad { c: [f32; 5], z: [f32; 2] }
impl Biquad {
    fn set(&mut self, k: &str, f: f32, q: f32, rate: f32) { let w = TAU * f.clamp(1.0, rate * 0.49) / rate; let (s, c) = w.sin_cos(); let a = s / (2.0 * q.max(0.05)); let i = 1.0 / (1.0 + a); let b = match k { "highpass" => [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], "bandpass" => [a, 0.0, -a], "notch" => [1.0, -2.0 * c, 1.0], _ => [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0] }; self.c = [b[0] * i, b[1] * i, b[2] * i, -2.0 * c * i, (1.0 - a) * i]; }
    fn run(&mut self, x: f32) -> f32 { let c = &self.c; let y = c[0] * x + self.z[0]; self.z[0] = c[1] * x - c[3] * y + self.z[1]; self.z[1] = c[2] * x - c[4] * y; if !y.is_finite() { self.z = [0.0; 2]; return 0.0; } y }
}
fn audio_filter(cx: &mut Cx) -> Res {
    #[derive(Default)] struct F { b: HashMap<String, [Biquad; 2]>, cut: Option<f32> }
    let s = need(cx, 0)?; let mut st: Box<F> = cx.take(); let (k, q, two) = (cx.m("kind").to_string(), cx.f("q"), cx.b("steep")); let to = (cx.f("cutoff") * cx.sig(1).map_or(1.0, |s| s.last(0).clamp(-10.0, 10.0).exp2())).max(1.0); let from = st.cut.unwrap_or(to); st.cut = Some(to); if !live(&s) { st.b.clear(); }
    let n = s.len().max(1) as f32; let mut o = (*s).clone(); for c in &mut o.ch { let b = st.b.entry(c.name.clone()).or_default(); for (i, v) in c.v.iter_mut().enumerate() { if i % 32 == 0 { let f = from * (to / from).powf(i as f32 / n); for b in b.iter_mut() { b.set(&k, f, q, s.rate); } } *v = b[0].run(*v); if two { *v = b[1].run(*v); } } } cx.put(st); ok(o)
}
fn audio_gain(cx: &mut Cx) -> Res { let s = need(cx, 0)?; let mut st: Box<Option<(f32, f32)>> = cx.take(); let to = (10f32.powf(cx.f("gain") / 20.0) * !cx.b("mute") as u8 as f32, cx.f("pan").clamp(-1.0, 1.0)); let from = st.unwrap_or(to); *st = Some(to); cx.put(st); let m = cx.sig(1).cloned(); let n = s.len(); let cs: Vec<&Chan> = s.ch.iter().take(2).collect(); if cs.is_empty() { return ok((*s).clone()); }
    let mut o = Signal { rate: s.rate, sliced: s.sliced, ch: vec![] }; for side in 0..2 { let c = cs[side.min(cs.len() - 1)]; o.push(["left", "right"][side], (0..n).map(|i| { let u = (i + 1) as f32 / n as f32; let (g, p) = (from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u); let b = if side == 0 { (1.0 - p).min(1.0) } else { (1.0 + p).min(1.0) }; c.v[i] * g * b * m.as_ref().and_then(|m| m.ch.first()).map_or(1.0, |m| at(&m.v, i)) }).collect()); } ok(o) }
fn audio_mix(cx: &mut Cx) -> Res { let n = (0..cx.ins.len()).filter_map(|i| cx.sig(i)).map(|s| s.len()).max().unwrap_or(0); let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]); for i in 0..cx.ins.len().min(8) { let Some(s) = cx.sig(i).filter(|s| s.sliced && !s.ch.is_empty()) else { continue }; let g = cx.f(&format!("gain{i}")); let (a, b) = (&s.ch[0].v, &s.ch[1.min(s.ch.len() - 1)].v); for k in 0..n { l[k] += a.get(k).unwrap_or(&0.0) * g; r[k] += b.get(k).unwrap_or(&0.0) * g; } } ok(audio(vec![("left", l), ("right", r)])) }
fn audio_echo(cx: &mut Cx) -> Res { #[derive(Default)] struct E { q: Vec<f32>, i: usize } let n = ((cx.f("time") * RATE) as usize).clamp(1, 480_000); let (fb, mix) = (cx.f("feedback").clamp(0.0, 0.98), cx.f("mix").clamp(0.0, 1.0)); stateful(cx, |e: &mut E, x, _| { if e.q.len() != n { e.q.resize(n, 0.0); e.i %= n; } let d = e.q[e.i]; e.q[e.i] = x + d * fb; e.i = (e.i + 1) % n; x + d * mix }) }
fn audio_out(cx: &mut Cx) -> Res { let s = need(cx, 0)?; if !s.sliced { return Err("needs an audio signal (from an audio operator)".into()); } let v = cx.f("volume").max(0.0); if cx.b("on") && !cx.e.offline && let Some(l) = s.ch.first() { cx.e.audio.push(&l.v, &s.ch[1.min(s.ch.len() - 1)].v, v * v); if let Some(e) = cx.e.audio.error.clone() { return Err(e); } } Ok(Out::Signal(s)) }
/// Magnitude spectrum of the newest `w.len()` samples; a full-scale sine reads 1.
fn magnitudes(p: &mut rustfft::FftPlanner<f32>, w: &[f32]) -> Vec<f32> { use rustfft::num_complex::Complex; let n = w.len(); let mut b: Vec<Complex<f32>> = w.iter().enumerate().map(|(i, x)| Complex::new(x * (0.5 - 0.5 * (TAU * i as f32 / n as f32).cos()), 0.0)).collect(); p.plan_fft_forward(n).process(&mut b); b[..n / 2].iter().map(|c| c.norm() * 4.0 / n as f32).collect() }
/// Peak magnitude within logarithmically spaced bands from 30 Hz to 16 kHz.
fn log_bands(m: &[f32], rate: f32, n: usize) -> Vec<f32> { let hz = rate / 2.0 / m.len() as f32; let e = |i: usize| 30.0 * (16000f32.min(rate / 2.0) / 30.0).powf(i as f32 / n as f32) / hz; (0..n).map(|i| { let (a, b) = (e(i), e(i + 1)); let (k, l) = (a.ceil() as usize, b.ceil() as usize); if l > k { m[k.min(m.len() - 1)..l.min(m.len())].iter().copied().fold(0.0, f32::max) } else { sample(m, (a + b) * 0.5) } }).collect() }
fn spectrum(cx: &mut Cx) -> Res {
    #[derive(Default)] struct Sp { t: Tape, p: Option<rustfft::FftPlanner<f32>>, old: HashMap<String, Vec<f32>> }
    let s = need(cx, 0)?; let n: usize = cx.m("size").parse().unwrap_or(2048); let mut st: Box<Sp> = cx.take(); let st_ = &mut *st; if live(&s) { st_.t.add(&s, n); } else { st_.t.ch.clear(); st_.t.add(&s, n); } let p = st_.p.get_or_insert_with(rustfft::FftPlanner::new);
    let log = cx.m("scale") == "bands"; let (sm, g, db, bands) = (cx.f("smooth").clamp(0.0, 0.999), cx.f("gain"), cx.b("decibels"), cx.i("bands").clamp(1, 512) as usize); let mut o = Signal { rate: if log { bands as f32 } else { n as f32 / s.rate }, ..Default::default() };
    for (c, q) in &st_.t.ch { let mut w = vec![0.0; n - q.len().min(n)]; w.extend(q.iter()); let m = magnitudes(p, &w); let mut v = if log { log_bands(&m, s.rate, bands) } else { m }; for x in &mut v { *x *= g; if db { *x = ((20.0 * x.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 2.0); } } if let Some(old) = st_.old.get(c).filter(|o| o.len() == v.len()) { for (x, y) in v.iter_mut().zip(old) { if *y > *x { *x += (y - *x) * sm; } } } st_.old.insert(c.clone(), v.clone()); o.push(c.clone(), v); } cx.put(st); ok(o)
}

// ----- conversions, information, scripts -----
fn from_data(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let mut g = t.grid(); if t.is_text { g = Table::parse(&t.text).rows; } if cx.m("channels") == "rows" { let w = g.iter().map(|r| r.len()).max().unwrap_or(0); g = (0..w).map(|c| g.iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect()).collect(); }
    let mut s = Signal::new(fps(cx.e)); let head = cx.b("names"); for c in 0..g.iter().map(|r| r.len()).max().unwrap_or(0) { let n = if head { g[0].get(c).cloned().unwrap_or_default() } else { String::new() }; s.push(if n.trim().is_empty() { format!("chan{}", c + 1) } else { n }, g.iter().skip(head as usize).map(|r| r.get(c).and_then(|x| x.trim().parse::<f32>().ok()).filter(|f| f.is_finite()).unwrap_or(0.0)).collect()); } s.dedup(); ok(s)
}
fn from_mesh(cx: &mut Cx) -> Res { let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let mut s = Signal::new(fps(cx.e)); let mut add = |n: &str, f: &dyn Fn(&Point) -> f32| s.push(n, m.pts.iter().map(f).collect()); if cx.b("pos") { add("tx", &|p| p.p.x); add("ty", &|p| p.p.y); add("tz", &|p| p.p.z); } if cx.b("nrm") { add("nx", &|p| p.n.x); add("ny", &|p| p.n.y); add("nz", &|p| p.n.z); } if cx.b("uv") { add("u", &|p| p.uv.x); add("v", &|p| p.uv.y); } if cx.b("col") { add("r", &|p| p.c.x); add("g", &|p| p.c.y); add("b", &|p| p.c.z); add("a", &|p| p.c.w); } if cx.b("size") { add("size", &|p| p.size); } ok(s) }
fn from_image(cx: &mut Cx) -> Res {
    let t = cx.img(0).cloned().ok_or("connect an image")?; let n = cx.i("samples").clamp(1, 1024) as u32; let k = cx.m("mode").to_string(); let (w, h, m) = match k.as_str() { "row" => (n, 1, 0.0), "column" => (1, n, 1.0), "grid" => (n.min(256), cx.i("rows").clamp(1, 256) as u32, 2.0), _ => (16, 16, 2.0) };
    // Shrink on the GPU so only a few pixels have to travel back.
    let src = format!("{}\nstruct P {{ m: f32, pos: f32, a: f32, b: f32 }}\n@group(0) @binding(1) var<uniform> p: P;\n@fragment fn fs(v: V) -> @location(0) vec4f {{ var s = vec4f(0.0); for (var y = 0; y < 8; y++) {{ for (var x = 0; x < 8; x++) {{ var q = v.uv + (vec2f(f32(x), f32(y)) - 3.5) / 8.0 / u.res; if (p.m < 0.5) {{ q.y = p.pos; }} else if (p.m < 1.5) {{ q.x = p.pos; }} s += t0(q); }} }} return s / 64.0; }}", include_str!("../shaders/prelude.wgsl"));
    let o = cx.e.gpu.texture(w, h, wgpu::TextureFormat::Rgba16Float); let u = cx.uniform(); cx.e.gpu.pass(&src, &[m, cx.f("position"), 0.0, 0.0], [Some(&t), None, None, None, None], u, &o)?; let mut px = cx.e.gpu.read(&o)?; if k == "column" { px.reverse(); } else if k == "grid" { px = px.chunks(w as usize).rev().flatten().copied().collect(); }
    if k == "average" { let c = px.len() as f32; px = vec![px.iter().fold([0.0; 4], |a, p| std::array::from_fn(|i| a[i] + p[i] / c))]; } let mut s = Signal::new(fps(cx.e)); for (i, n) in ["r", "g", "b", "a"].iter().enumerate() { s.push(*n, px.iter().map(|p| p[i]).collect()); } if cx.b("luma") { s.push("luma", px.iter().map(|p| p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722).collect()); } ok(s)
}
fn info(cx: &mut Cx) -> Res {
    let t = cx.target("op").ok_or("choose an operator")?; let o = if t == cx.id { Out::None } else { cx.e.output(t, 0) }; let r = cx.e.rt.get(&t); let mut v = vec![("cook_ms".to_string(), r.map_or(0.0, |r| r.ms)), ("cooks".into(), r.map_or(0.0, |r| r.cooks as f32)), ("error".into(), r.is_some_and(|r| r.err.is_some()) as u8 as f32), ("children".into(), cx.e.g.get(t).map_or(0.0, |n| n.children.len() as f32))];
    let mut a = |n: &str, x: f32| v.push((n.into(), x)); match o { Out::Image(t) => { a("width", t.w as f32); a("height", t.h as f32); } Out::Signal(s) => { a("channels", s.ch.len() as f32); a("samples", s.len() as f32); a("rate", s.rate); } Out::Mesh(m) => { a("points", m.pts.len() as f32); a("prims", m.prims.len() as f32); let (l, h) = m.bounds(); for (n, x) in ["min_x", "min_y", "min_z", "max_x", "max_y", "max_z"].iter().zip([l.x, l.y, l.z, h.x, h.y, h.z]) { a(n, x); } } Out::Data(t) => { let g = t.grid(); a("rows", g.len() as f32); a("cols", g.first().map_or(0, |r| r.len()) as f32); } _ => {} } ok(Signal::single(fps(cx.e), v))
}
const SCRIPT: &str = "# Return a dict: channel name -> number, or a list of numbers.
# `me` is this operator; read its first input with me.inputs[0]['chan1'].
def cook(me):
    t = absTime.seconds
    return {'x': math.cos(t), 'y': math.sin(t)}
";
fn script(cx: &mut Cx) -> Res {
    let id = cx.id; let at_ = match cx.s("source") { s if s.is_empty() => id, _ => cx.target("source").ok_or("script operator not found")? };
    let r = cx.e.callback(at_, "cook", &[V::Obj("op", id, "".into())])?.ok_or("define: def cook(me): ...")?; let mut s = Signal::new(fps(cx.e)); let mut h = HostCx { e: cx.e, me: id };
    let mut vals = |v: &V| -> Result<Vec<f32>, String> { let f = |x: f64| if x.is_finite() { x as f32 } else { 0.0 }; match v { V::List(l) => l.borrow().iter().map(|x| h.to_num(x).map(f)).collect(), V::Tuple(l) => l.iter().map(|x| h.to_num(x).map(f)).collect(), v => Ok(vec![f(h.to_num(v)?)]) } };
    match &r { V::Dict(d) => for (k, v) in d.borrow().iter() { s.push(py::plain(k), vals(v).map_err(|e| format!("{}: {e}", py::plain(k)))?); }, V::None => return Err("cook() returned nothing; return a dict".into()), v => { let v = vals(v)?; s.push("chan1", v); } }
    let n = s.len().max(s.ch.iter().map(|c| c.v.len()).max().unwrap_or(0)); for c in &mut s.ch { let l = c.v.last().copied().unwrap_or(0.0); c.v.resize(n, l); } s.dedup(); ok(s)
}

pub fn register(v: &mut Vec<OpDef>) {
    let from = v.len();
    plumbing(v, S, ["null_signal", "switch_signal", "select_signal", "in_signal", "out_signal"]);
    let sel = v.remove(from + 2); let mut sel = sel.str("channels", "Channels", "*").str("rename", "Rename to", ""); sel.cook = select_channels; v.insert(from + 2, sel);
    let (g, m, c, t, a, d, k) = ("Generate", "Math", "Channels", "Time", "Audio", "Devices", "Convert"); let o = |ty, grp, help, f: CookFn| def(S, ty, grp, help, f);
    const W: &str = "sine triangle saw square pulse random smooth";
    let mut con = o("constant_signal", g, "Up to eight named values.", constant); for i in 0..8 { con = con.str(&format!("name{i}"), &format!("Name {}", i + 1), if i == 0 { "chan1" } else { "" }).f(&format!("value{i}"), &format!("Value {}", i + 1), 0.0, -1.0, 1.0); }
    let mut mix = o("audio_mix", a, "Mixes up to eight sounds to stereo.", audio_mix).ins(1, 8); for i in 0..8 { mix = mix.f(&format!("gain{i}"), &format!("Level {}", i + 1), 1.0, 0.0, 2.0); }
    v.extend([con, mix,
        o("lfo", g, "A repeating wave. A rising edge on the input restarts it.", lfo).ins(0, 1).always().menu("kind", "Type", W).f("freq", "Frequency", 1.0, 0.0, 10.0).f("phase", "Phase", 0.0, 0.0, 1.0).f("amp", "Amplitude", 1.0, 0.0, 5.0).f("offset", "Offset", 0.0, -5.0, 5.0).int("chans", "Channels", 1, 1, 32).f("spread", "Phase per channel", 0.1, 0.0, 1.0).pulse("reset", "Reset"),
        o("noise_signal", g, "Smooth random movement, as a live value or a stored curve.", noise_op).always().f("speed", "Speed", 1.0, 0.0, 10.0).f("amp", "Amplitude", 1.0, 0.0, 5.0).f("offset", "Offset", 0.0, -5.0, 5.0).int("octaves", "Octaves", 2, 1, 8).f("gain", "Roughness", 0.5, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).int("chans", "Channels", 1, 1, 32).int("length", "Samples", 1, 1, 1000).f("period", "Period", 1.0, 0.01, 10.0).tog("animate", "Animate curve", true),
        o("pattern", g, "A stored curve of any length, for lookups and instancing.", pattern).menu("kind", "Type", "ramp sine triangle saw square pulse gaussian random").int("length", "Samples", 100, 1, 2000).f("cycles", "Cycles", 1.0, 0.0, 20.0).f("phase", "Phase", 0.0, 0.0, 1.0).f("amp", "Amplitude", 1.0, -5.0, 5.0).f("offset", "Offset", 0.0, -5.0, 5.0).int("chans", "Channels", 1, 1, 32),
        o("wave", g, "A stored wave with decay, timed in seconds.", wave_op).menu("kind", "Type", W).f("seconds", "Length", 2.0, 0.1, 20.0).f("period", "Period", 0.5, 0.01, 5.0).f("phase", "Phase", 0.0, 0.0, 1.0).f("amp", "Amplitude", 1.0, 0.0, 5.0).f("decay", "Decay", 1.0, 0.0, 10.0),
        o("math_signal", m, "Combines channels or whole inputs, then scales and remaps.", math).ins(1, 16).menu("inputs", "Combine inputs", "off add subtract multiply divide average minimum maximum").menu("channels", "Combine channels", "off add subtract multiply divide average minimum maximum").f("pre", "Pre add", 0.0, -5.0, 5.0).f("mul", "Multiply", 1.0, -5.0, 5.0).f("post", "Post add", 0.0, -5.0, 5.0).page("Range").tog("range", "Remap range", false).f("fromlo", "From low", 0.0, -5.0, 5.0).f("fromhi", "From high", 1.0, -5.0, 5.0).f("tolo", "To low", 0.0, -5.0, 5.0).f("tohi", "To high", 1.0, -5.0, 5.0).tog("clamp", "Clamp", false),
        o("function", m, "Applies a mathematical function to every sample.", function).ins(1, 1).menu("func", "Function", "abs sign sqrt square power exp log sin cos tan asin acos atan inverse decibels from-decibels midi-to-hz fraction smoothstep").f("base", "Exponent", 2.0, 0.0, 8.0).tog("degrees", "Angles in degrees", false),
        o("expression_signal", m, "Your own formula per sample. Use x (value), i (channel), n (channels), s (sample), name and t (seconds).", expression).ins(1, 1).always().str("expr", "Expression", "x * 2"),
        o("limit_signal", m, "Clamps, loops or mirrors into a range, and rounds to steps.", limit_op).ins(1, 1).menu("kind", "Type", "clamp loop mirror off").f("lo", "Minimum", 0.0, -5.0, 5.0).f("hi", "Maximum", 1.0, -5.0, 5.0).f("quantize", "Round to", 0.0, 0.0, 1.0),
        o("logic", m, "Turns values into on/off and combines them.", logic).ins(1, 16).always().menu("test", "On when", "above below equal between outside").f("value", "Value", 0.5, -5.0, 5.0).f("high", "Upper value", 1.0, -5.0, 5.0).menu("combine", "Combine channels", "off and or xor none").menu("output", "Output", "state rising falling toggle"),
        o("analyze", m, "One number describing each channel.", analyze).ins(1, 1).menu("func", "Function", "average sum minimum maximum peak rms deviation median first last range peak-index").menu("across", "Across", "samples channels"),
        o("cross_signal", m, "Fades between two signals.", cross).ins(2, 2).f("cross", "Cross", 0.5, 0.0, 1.0),
        o("lookup_signal", m, "Reads the curve on input 2 at the position given by input 1.", lookup).ins(2, 2).menu("index", "Position as", "fraction samples"),
        o("merge_signal", c, "Gathers the channels of all inputs.", merge).ins(1, 16),
        o("rename", c, "Renames channels. `*` stands for the matched text.", rename).ins(1, 1).str("from", "From", "*").str("to", "To", "*"),
        o("reorder", c, "Changes the order of channels.", reorder).ins(1, 1).menu("by", "Method", "name order reverse rotate").str("order", "Order", "*").tog("rest", "Keep the rest", true).int("amount", "Rotate by", 1, 0, 16),
        o("shuffle", c, "Swaps channels and samples, joins them, or cuts them up.", shuffle).ins(1, 1).menu("method", "Method", "swap sequence split").int("count", "Samples per part", 10, 1, 1000),
        o("sort_signal", c, "Sorts samples or channels by value.", sort).ins(1, 1).menu("what", "Sort", "samples channels").tog("descending", "Descending", false),
        o("fan", c, "Turns an index into one channel per position, or back.", fan).ins(1, 1).menu("direction", "Direction", "out in").int("count", "Channels", 4, 1, 32),
        o("speed", t, "Integrates: treats the input as units per second. Input 2 holds it at the start.", speed).ins(1, 2).always().f("start", "Start value", 0.0, -5.0, 5.0).menu("limit", "Limit", "off loop clamp").f("lo", "Minimum", 0.0, -5.0, 5.0).f("hi", "Maximum", 1.0, -5.0, 5.0).pulse("reset", "Reset"),
        o("filter_signal", t, "Smooths jitter.", filter).ins(1, 1).always().menu("kind", "Type", "gaussian box median adaptive").f("width", "Width (seconds)", 0.3, 0.0, 5.0).f("beta", "Adaptive response", 0.5, 0.0, 5.0),
        o("lag", t, "Follows the input with separate rise and fall times.", lag).ins(1, 1).always().f("up", "Rise", 0.2, 0.0, 5.0).f("down", "Fall", 0.2, 0.0, 5.0).f("maxrate", "Max speed (0 = none)", 0.0, 0.0, 10.0),
        o("spring", t, "Follows the input like a weight on a spring.", spring).ins(1, 1).always().f("stiffness", "Stiffness", 100.0, 0.0, 1000.0).f("damping", "Damping", 5.0, 0.0, 50.0).f("mass", "Mass", 1.0, 0.1, 10.0),
        o("slope_signal", t, "Rate of change.", slope).ins(1, 1).always().menu("per", "Per", "second sample"),
        o("trigger", t, "Starts an attack-decay-sustain-release envelope when the input rises.", trigger).ins(0, 1).always().f("threshold", "Threshold", 0.5, 0.0, 1.0).f("attack", "Attack", 0.05, 0.0, 2.0).f("decay", "Decay", 0.2, 0.0, 2.0).f("sustain", "Sustain", 0.5, 0.0, 1.0).f("release", "Release", 0.5, 0.0, 5.0).f("amp", "Amplitude", 1.0, 0.0, 5.0).tog("gate", "Hold", false).pulse("fire", "Trigger"),
        o("count", t, "Counts how often the input switches on. Input 2 resets.", count).ins(1, 2).always().f("threshold", "Threshold", 0.5, 0.0, 1.0).menu("edge", "Count on", "rising falling").f("step", "Step", 1.0, -10.0, 10.0).f("limit", "Limit (0 = none)", 0.0, 0.0, 100.0).menu("atlimit", "At limit", "loop clamp").pulse("reset", "Reset"),
        o("hold_signal", t, "Keeps the last value until input 2 asks for a new one.", hold).ins(1, 2).always().menu("when", "Update", "on-rise while-on while-off").pulse("take", "Take now"),
        o("delay_signal", t, "Outputs the input as it was a moment ago.", delay).ins(1, 1).always().f("delay", "Delay (seconds)", 0.5, 0.0, 10.0),
        o("trail", t, "History of the last few seconds as a curve.", trail).ins(1, 1).always().f("window", "Window (seconds)", 4.0, 0.1, 30.0).tog("capture", "Capture", true).pulse("reset", "Reset"),
        o("record", t, "Records the input into a curve.", record).ins(1, 1).active().tog("record", "Record", false).f("max", "Longest take (seconds)", 60.0, 1.0, 600.0).pulse("reset", "Clear"),
        o("resample", t, "Changes the number of samples.", resample).ins(1, 1).menu("by", "Set", "length rate").int("length", "Samples", 100, 1, 2000).f("rate", "Rate", 60.0, 1.0, 240.0).menu("interp", "Between samples", "linear hold"),
        o("trim", t, "Keeps part of a curve.", trim).ins(1, 1).menu("unit", "Unit", "fraction samples seconds").f("start", "Start", 0.0, 0.0, 1.0).f("end", "End", 1.0, 0.0, 1.0),
        o("envelope", t, "Loudness of a signal over time.", envelope).ins(1, 1).always().menu("kind", "Measure", "rms peak").f("attack", "Attack", 0.01, 0.0, 1.0).f("release", "Release", 0.2, 0.0, 2.0).f("gain", "Gain", 1.0, 0.0, 10.0),
        o("timer", t, "Counts through a length of time, once or in cycles.", timer).ins(0, 1).always().f("length", "Length (seconds)", 5.0, 0.1, 60.0).int("cycles", "Cycles (0 = endless)", 1, 0, 20).tog("play", "Play", true).tog("auto", "Start on load", false).pulse("start", "Start"),
        o("beat", t, "Beat clock: ramp, pulse and counters.", beat).always().f("bpm", "BPM (0 = timeline)", 0.0, 0.0, 240.0).f("period", "Beats per cycle", 1.0, 0.125, 16.0).int("beats", "Beats per bar", 4, 1, 16).f("phase", "Phase", 0.0, 0.0, 1.0).menu("clock", "Clock", "absolute timeline"),
        o("keyframe", t, "Animation curves, edited as keys.", keyframe).ins(0, 1).always().text("# channel,seconds,value,interp\nchan1,0,0,smooth\nchan1,2,1,smooth\nchan1,4,0,smooth\n").menu("clock", "Clock", "timeline absolute position input").f("position", "Position", 0.0, 0.0, 10.0).f("speed", "Speed", 1.0, 0.0, 4.0).menu("extend", "After the end", "hold loop mirror"),
        o("timeline_in", t, "The timeline's frame, seconds, beat and state.", timeline).always(),
        o("mouse_in", d, "Mouse position and buttons.", mouse).always(),
        o("keyboard_in", d, "One channel per listed key.", keyboard).always().str("keys", "Keys", "a s d f space").tog("any", "Any key", true),
        o("midi_in", d, "Notes, controllers and pitch bend from a MIDI device, named like ch1n60 and ch1c7.", midi_in).always().tog("on", "Active", true).str("device", "Device contains", "").str("channels", "Channels", "*"),
        o("midi_out", d, "Sends channels named like ch1n60 or ch1c7 to a MIDI device.", midi_out).ins(1, 1).active().tog("on", "Active", false).str("device", "Device contains", ""),
        o("osc_in", d, "Receives OSC messages. Listens on this computer only unless the address is changed to 0.0.0.0.", osc_in).active().tog("on", "Active", true).int("port", "Port", 7000, 1, 65535).str("address", "Listen address", "127.0.0.1").str("channels", "Channels", "*"),
        o("osc_out", d, "Sends each channel as an OSC message.", osc_out).ins(1, 1).active().tog("on", "Active", false).str("host", "Host", "127.0.0.1").int("port", "Port", 7001, 1, 65535).str("prefix", "Address prefix", "/loomendesigner").menu("send", "Send", "changes always"),
        o("audio_file_in", a, "Plays a sound file, or the sound of a video.", audio_file).always().file("file", "File").tog("play", "Play", true).menu("mode", "Playback", "free timeline").tog("loop", "Loop", true).f("speed", "Speed", 1.0, -2.0, 4.0).f("gain", "Gain", 1.0, 0.0, 4.0).pulse("cue", "Restart"),
        o("audio_device_in", a, "Live sound from a microphone or line input.", audio_device).always().tog("on", "Active", false).str("device", "Device contains", "").f("gain", "Gain", 1.0, 0.0, 10.0),
        o("audio_osc", a, "A tone or noise. The input bends the pitch in octaves.", audio_osc).ins(0, 1).always().menu("kind", "Type", "sine triangle saw square white pink").f("freq", "Frequency", 220.0, 20.0, 2000.0).f("amp", "Amplitude", 0.3, 0.0, 1.0),
        o("audio_filter", a, "Low, high, band pass or notch. Input 2 moves the cutoff in octaves.", audio_filter).ins(1, 2).always().menu("kind", "Type", "lowpass highpass bandpass notch").f("cutoff", "Cutoff", 1000.0, 20.0, 12000.0).f("q", "Resonance", 0.7, 0.1, 20.0).tog("steep", "Steeper", false),
        o("audio_gain", a, "Level and pan. Input 2 multiplies the level.", audio_gain).ins(1, 2).always().f("gain", "Gain (dB)", 0.0, -60.0, 24.0).f("pan", "Pan", 0.0, -1.0, 1.0).tog("mute", "Mute", false),
        o("audio_echo", a, "Repeating echo.", audio_echo).ins(1, 1).always().f("time", "Time", 0.3, 0.001, 2.0).f("feedback", "Feedback", 0.4, 0.0, 0.98).f("mix", "Echo level", 0.5, 0.0, 1.0),
        o("audio_out", a, "Plays through the default sound device.", audio_out).ins(1, 1).active().tog("on", "Active", true).f("volume", "Volume", 0.7, 0.0, 1.0),
        o("spectrum", a, "Frequency content, as musical bands or raw bins.", spectrum).ins(1, 1).always().menu("scale", "Output", "bands bins").int("bands", "Bands", 32, 1, 256).menu("size", "Window", "2048 512 1024 4096 8192").f("smooth", "Fall smoothing", 0.7, 0.0, 0.99).f("gain", "Gain", 1.0, 0.0, 20.0).tog("decibels", "Decibel scale", false),
        o("data_to_signal", k, "Numbers in a table become channels.", from_data).ins(1, 1).takes(Family::Data).menu("channels", "Channels from", "columns rows").tog("names", "First entry is the name", true),
        o("mesh_to_signal", k, "Point attributes become channels.", from_mesh).ins(1, 1).takes(Family::Mesh).tog("pos", "Position", true).tog("nrm", "Normal", false).tog("uv", "Texture coordinates", false).tog("col", "Color", false).tog("size", "Point size", false),
        o("image_to_signal", k, "Reads colours back from an image.", from_image).ins(1, 1).takes(Family::Image).menu("mode", "Read", "average row column grid").int("samples", "Samples", 64, 1, 512).int("rows", "Grid rows", 16, 1, 256).f("position", "Position", 0.5, 0.0, 1.0).tog("luma", "Add brightness", true),
        o("info_signal", k, "Size, cook time and errors of any operator.", info).always().op("op", "Operator"),
        o("script_signal", k, "Channels computed by your own script.", script).ins(0, 8).always().text(SCRIPT).op("source", "Script from"),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NodeId, ROOT, Value};
    fn eng() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("GPU")); e.offline = true; e }
    fn add(e: &mut Engine, ty: &str, p: &[(&str, f32)], ins: &[NodeId]) -> NodeId { let i = e.g.create(ROOT, ty, None, [0.0; 2]).unwrap(); for (n, v) in p { assert!(e.g.get_mut(i).unwrap().set(n, Value::Num(*v as f64)), "{ty}.{n}"); } for (k, s) in ins.iter().enumerate() { e.g.connect(*s, 0, i, k).unwrap(); } i }
    fn text(e: &mut Engine, i: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(i).unwrap().set(n, Value::Str(v.into())), "{n}"); }
    fn sig(e: &mut Engine, i: NodeId) -> Arc<Signal> { match e.output(i, 0) { Out::Signal(s) => s, _ => panic!("{}: {:?}", e.g.path(i), e.error(i)) } }
    fn run(e: &mut Engine, i: NodeId, n: usize) -> Arc<Signal> { let mut o = None; for _ in 0..n { e.step(1.0 / 60.0); o = Some(sig(e, i)); } o.unwrap() }

    #[test] fn slices_add_up() {
        let (mut a, mut b) = (Slice::default(), Slice::default()); let (mut t, mut n) = (0.0, 0); for i in 0..600 { let dt = if i % 3 == 0 { 1.0 / 57.0 } else { 1.0 / 61.3 }; t += dt; let k = a.next(t, dt as f32); n += k; if i > 5 { let j = b.next(t, dt as f32); if i > 6 { assert_eq!(k, j, "operators agree"); } } } assert!((n as f64 - t * 48000.0).abs() < 2.0);
    }
    #[test] fn osc_is_continuous() { let mut o = Osc::default(); let mut v = vec![]; for n in [800, 801, 799, 800] { v.extend(o.run("sine", n, 440.0, 1.0, None)); } let d = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max); assert!(d < TAU * 440.0 / RATE * 1.02, "{d}"); }
    #[test] fn keys() {
        let k = parse_keys("# c\nb,1,2,linear\na,0,0,hold\nbad line\na,x,1\na,1,1,linear\nb,3,4\na,2,5,smooth\n"); assert_eq!(k.len(), 5); assert_eq!(parse_keys(&write_keys(&k)).len(), 5);
        let mut s = |k: Vec<Key>| { let mut k = k; k.sort_by(|a, b| (&a.channel, a.t as i32).cmp(&(&b.channel, b.t as i32))); k }; assert_eq!(s(parse_keys(&write_keys(&k))), s(k.clone()));
        assert_eq!(eval_keys(&k, "a", 0.9), 0.0); assert_eq!(eval_keys(&k, "a", 1.5), 3.0); assert_eq!(eval_keys(&k, "a", -1.0), 0.0); assert_eq!(eval_keys(&k, "a", 9.0), 5.0); assert_eq!(eval_keys(&k, "b", 2.0), 3.0); assert_eq!(eval_keys(&k, "zz", 2.0), 0.0);
        let m = parse_keys("a,0,0,smooth\na,1,1,smooth\na,2,1.1,smooth"); let mut p = 0.0; for i in 0..=40 { let v = eval_keys(&m, "a", i as f32 / 20.0); assert!(v >= p - 1e-5 && v <= 1.1001); p = v; }
    }
    #[test] fn adsr() { let mut e = Adsr::default(); let k = [0.1, 0.1, 0.5, 0.2]; let mut at = vec![]; for i in 0..100 { at.push(e.step(i < 50, false, 0.01, k)); } assert!((at[9] - 1.0).abs() < 0.11); assert!((at[40] - 0.5).abs() < 1e-4); assert!(at[60] < 0.5 && at[60] > 0.0); assert_eq!(at[99], 0.0); let mut e = Adsr::default(); e.step(false, true, 0.1, k); assert!(e.level > 0.9, "a press alone starts it"); }
    #[test] fn biquads() { let gain = |k: &str, f: f32| { let mut b = Biquad::default(); b.set(k, 1000.0, 0.707, RATE); let mut m = 0f32; for i in 0..9600 { let y = b.run((i as f32 * f / RATE * TAU).sin()); if i > 4800 { m = m.max(y.abs()); } } m }; assert!(gain("lowpass", 100.0) > 0.98 && gain("lowpass", 10000.0) < 0.02); assert!(gain("highpass", 100.0) < 0.02 && gain("highpass", 10000.0) > 0.98); assert!((gain("bandpass", 1000.0) - 1.0).abs() < 0.03); assert!(gain("notch", 1000.0) < 0.05); }
    #[test] fn fft_peak() { let w: Vec<f32> = (0..2048).map(|i| (TAU * 100.0 * i as f32 / 2048.0).sin()).collect(); let m = magnitudes(&mut rustfft::FftPlanner::new(), &w); assert_eq!(stat("peak-index", &m), 100.0); assert!((m[100] - 1.0).abs() < 0.01); let b = log_bands(&m, RATE, 32); assert_eq!(b.len(), 32); assert!((stat("maximum", &b) - 1.0).abs() < 0.01); }
    #[test] fn names() { let mut s = Signal::single(1.0, [("tx".into(), 0.0), ("ty".into(), 1.0), ("q".into(), 2.0)]); rename_all(&mut s, "t*", "p_*"); assert_eq!(s.ch.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["p_x", "p_y", "q"]); rename_all(&mut s, "*", "k"); assert_eq!(s.ch.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["k", "k1", "k2"]); assert_eq!(capture("a*a", "a"), None); assert_eq!(capture("é*", "éa"), Some("a")); }
    /// Every operator cooks for a few frames, wired and unwired, without panicking.
    #[test] fn all_cook() {
        let mut e = eng(); let l = add(&mut e, "lfo", &[("chans", 3.0)], &[]); let p = add(&mut e, "pattern", &[], &[]); let a = add(&mut e, "audio_osc", &[], &[]); let mut ids = vec![];
        for d in crate::ops::all().iter().filter(|d| d.family == S) { let skip = matches!(d.ty, "midi_in" | "osc_in" | "audio_device_in"); let quiet: &[(&str, f32)] = if skip { &[("on", 0.0)] } else { &[] }; ids.push(add(&mut e, d.ty, quiet, &[])); if d.max_in > 0 && d.in_family.is_none() { for s in [l, p, a] { let ins: Vec<NodeId> = (0..d.max_in.min(2)).map(|_| s).collect(); ids.push(add(&mut e, d.ty, quiet, &ins)); } } }
        for _ in 0..3 { e.step(1.0 / 60.0); for i in &ids { e.output(*i, 0); } e.finish(); }
        let bad: Vec<String> = ids.iter().filter(|i| e.g.nodes[i].inputs.len() > 0).filter_map(|i| e.error(*i).map(|x| format!("{}: {x}", e.g.path(*i)))).filter(|x| !x.contains("choose") && !x.contains("off (") && !x.contains("needs an audio") && !x.contains("too many samples")).collect(); assert!(bad.is_empty(), "{bad:#?}"); let sc = ids.iter().find(|i| e.g.nodes[i].ty.ty == "script_signal").unwrap(); assert_eq!(e.error(*sc), None);
        for i in &ids { if let Out::Signal(s) = e.output(*i, 0) { assert!(s.ch.iter().all(|c| c.v.len() == s.len()), "{} has ragged channels", e.g.path(*i)); assert!(s.ch.iter().all(|c| c.v.iter().all(|v| v.is_finite())), "{} not finite", e.g.path(*i)); } }
    }
    #[test] fn control_chain() {
        let mut e = eng(); let c = add(&mut e, "constant_signal", &[("value0", 2.0)], &[]); let sp = add(&mut e, "speed", &[], &[c]); let m = add(&mut e, "math_signal", &[("mul", 3.0), ("post", 1.0)], &[c]);
        let x = add(&mut e, "expression_signal", &[], &[c]); text(&mut e, x, "expr", "x * 10 + i + op('constant_signal1')['chan1']"); let b = add(&mut e, "expression_signal", &[], &[c]); text(&mut e, b, "expr", "x) + ("); let lg = add(&mut e, "lag", &[], &[c]); let sg = add(&mut e, "spring", &[], &[c]); let dl = add(&mut e, "delay_signal", &[("delay", 0.1)], &[c]); let sc = add(&mut e, "script_signal", &[], &[]); let tr = add(&mut e, "trail", &[("window", 1.0)], &[c]);
        for _ in 0..60 { e.step(1.0 / 60.0); for i in [sp, lg, sg, dl, tr] { sig(&mut e, i); } } assert!((sig(&mut e, sp).last(0) - 2.0).abs() < 0.01); assert_eq!(sig(&mut e, m).last(0), 7.0); assert_eq!(sig(&mut e, x).last(0), 22.0); e.output(b, 0); assert!(e.error(b).is_some()); assert_eq!(sig(&mut e, sc).ch.len(), 2); assert_eq!(sig(&mut e, tr).len(), 60);
        e.g.get_mut(c).unwrap().set("value0", Value::Num(5.0)); let mut last = vec![]; for _ in 0..3 { e.step(1.0 / 60.0); last = [lg, sg, dl].iter().map(|i| sig(&mut e, *i).last(0)).collect(); } assert!(last[0] > 2.0 && last[0] < 5.0 && last[1] > 2.0 && last[1] < 5.0 && last[2] == 2.0, "{last:?}"); for _ in 0..300 { e.step(1.0 / 60.0); last = [lg, sg, dl].iter().map(|i| sig(&mut e, *i).last(0)).collect(); } assert!(last.iter().all(|v| (v - 5.0).abs() < 0.01), "{last:?}");
    }
    #[test] fn timing_ops() {
        let mut e = eng(); let t = add(&mut e, "timer", &[("length", 0.5), ("cycles", 2.0), ("auto", 1.0)], &[]); let s = run(&mut e, t, 16); assert!((s.val("fraction").unwrap() - 0.5).abs() < 0.05); let s = run(&mut e, t, 60); assert_eq!((s.val("done"), s.val("cycle")), (Some(1.0), Some(2.0)));
        let l = add(&mut e, "lfo", &[("freq", 5.0)], &[]); text(&mut e, l, "kind", "square"); let c = add(&mut e, "count", &[], &[l]); let s = run(&mut e, c, 60); assert!((4.0..=6.0).contains(&s.last(0)), "{}", s.last(0));
        let k = add(&mut e, "keyframe", &[("position", 1.0)], &[]); text(&mut e, k, "clock", "position"); assert!((sig(&mut e, k).last(0) - 0.5).abs() < 0.01);
    }
    #[test] fn audio_chain() {
        let mut e = eng(); let o = add(&mut e, "audio_osc", &[("freq", 1000.0), ("amp", 0.5)], &[]); let g = add(&mut e, "audio_gain", &[], &[o]); let s = add(&mut e, "spectrum", &[], &[g]); text(&mut e, s, "scale", "bins"); let n = add(&mut e, "envelope", &[], &[o]); let out = add(&mut e, "audio_out", &[], &[g]);
        let mut total = 0; for _ in 0..60 { e.step(1.0 / 60.0); total += sig(&mut e, g).len(); sig(&mut e, s); sig(&mut e, n); } assert!((total as i32 - 48000).abs() <= 1, "{total}"); let f = sig(&mut e, s); let hz = stat("peak-index", &f.ch[0].v) * RATE / 2048.0; assert!((hz - 1000.0).abs() < 25.0, "{hz}"); assert!((sig(&mut e, n).last(0) - 0.3535).abs() < 0.02); assert!(e.error(out).is_none());
    }
    #[test] fn image_readback() { let mut e = eng(); let i = add(&mut e, "ramp", &[("three", 0.0), ("ar", 0.0), ("cr", 1.0)], &[]); let s = add(&mut e, "image_to_signal", &[("samples", 8.0)], &[i]); text(&mut e, s, "mode", "row"); e.step(0.016); let r = sig(&mut e, s); let v = &r.get("r").unwrap().v; assert_eq!(v.len(), 8); assert!(v.windows(2).all(|w| w[1] > w[0]) && v[0] < 0.1 && v[7] > 0.9, "{v:?}"); }
    /// Sends through the system's own MIDI loop and reads it back. Does nothing where that loop is missing.
    #[test] fn midi_loop() {
        let mut e = eng(); e.offline = false; let c = add(&mut e, "constant_signal", &[("value0", 0.25)], &[]); e.g.nodes.get_mut(&c).unwrap().set("name0", Value::Str("ch3c91".into()));
        let i = add(&mut e, "midi_in", &[], &[]); let o = add(&mut e, "midi_out", &[], &[]); for n in [i, o] { e.g.nodes.get_mut(&n).unwrap().set("device", Value::Str("through".into())); } e.g.connect(c, 0, o, 0).unwrap();
        e.step(1.0 / 60.0); e.output(i, 0); if let Some(x) = e.error(i) { assert!(x.contains("MIDI"), "{x}"); return; }
        // Only now, so that the input is listening before the first message.
        e.g.nodes.get_mut(&o).unwrap().set("on", Value::Num(1.0));
        let mut got = vec![]; for k in 0..200 { if k == 100 { e.g.nodes.get_mut(&c).unwrap().set("value0", Value::Num(0.75)); } e.step(1.0 / 60.0); e.output(o, 0); assert_eq!(e.error(o), None); std::thread::sleep(std::time::Duration::from_millis(2));
            if let Out::Signal(s) = e.output(i, 0) && let Some(c) = s.ch.iter().find(|c| *c.name == *"ch3c91") { got.push(c.v[0]); } }
        assert!(got.iter().any(|v| (v - 0.25).abs() < 0.01) && got.last().is_some_and(|v| (v - 0.75).abs() < 0.01), "{:?}", { got.dedup(); got });
    }
    #[test] fn osc_nodes() { let mut e = eng(); e.offline = false; let port = 20000 + (std::process::id() % 20000) as i32; let c = add(&mut e, "constant_signal", &[("value0", 0.25)], &[]); let i = add(&mut e, "osc_in", &[("port", port as f32)], &[]); e.step(0.016); let _o = add(&mut e, "osc_out", &[("port", port as f32), ("on", 1.0)], &[c]); for _ in 0..5 { e.step(0.016); std::thread::sleep(std::time::Duration::from_millis(10)); } assert_eq!(sig(&mut e, i).val("loomendesigner/chan1"), Some(0.25)); }
}
