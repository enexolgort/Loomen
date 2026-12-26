//! Clocks, rhythm, playback and movement over time.
use super::*;

fn single(cx: &Cx, v: &[(&str, f32)]) -> Res { ok(Signal::single(fps(cx.e), v.iter().map(|(n, x)| (n.to_string(), *x)))) }

// ----- clocks -----
fn clock(cx: &mut Cx) -> Res {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()); let t = now + if cx.m("zone") == "local" { data::local_offset() as f64 } else { 0.0 } + cx.f("offset").clamp(-1e6, 1e6) as f64 * 3600.0;
    let c = data::civil(t.floor() as i64).map(|x| x as f32); let s = t.rem_euclid(86400.0);
    single(cx, &[("hour", c[3]), ("minute", c[4]), ("second", c[5]), ("fraction", t.rem_euclid(1.0) as f32), ("day_fraction", (s / 86400.0) as f32), ("hour_fraction", (s / 3600.0).fract() as f32), ("minute_fraction", (s / 60.0).fract() as f32), ("year", c[0]), ("month", c[1]), ("day", c[2]), ("weekday", c[6] + 1.0)])
}
/// Hours, minutes, seconds and frames of a frame number. Drop-frame skips labels, never frames.
fn timecode_of(frame: i64, fps: i64, drop: bool) -> [i64; 4] {
    let mut f = frame.max(0); if drop { let k = fps / 15; let (ten, one) = (fps * 600 - 9 * k, fps * 60 - k); let (d, m) = (f / ten, f % ten); f += 9 * k * d + if m >= fps * 60 { k * (1 + (m - fps * 60) / one) } else { 0 }; }
    [f / (fps * 3600), f / (fps * 60) % 60, f / fps % 60, f % fps]
}
fn timecode(cx: &mut Cx) -> Res {
    let real = if cx.f("fps") > 0.0 { cx.f("fps") as f64 } else { cx.e.g.timeline.fps }.clamp(1.0, 1000.0); let base = real.round() as i64; let drop = cx.b("drop") && matches!(base, 30 | 60);
    let x = match cx.sig(0) { Some(s) => { let x = s.last(0) as f64; if cx.m("unit") == "frames" { x } else { x * real } } None => match cx.m("clock") { "absolute" => cx.e.abs_time * real, _ => cx.e.seconds() * real } }; let f = (if x.is_finite() { x.max(0.0) } else { 0.0 } + 1e-4 + cx.f("offset") as f64 * real).floor() as i64; let c = timecode_of(f, base, drop);
    cx.info(format!("{:02}:{:02}:{:02}{}{:02}", c[0], c[1], c[2], if drop { ';' } else { ':' }, c[3])); single(cx, &[("hours", c[0] as f32), ("minutes", c[1] as f32), ("seconds", c[2] as f32), ("frames", c[3] as f32), ("total_frames", f.max(0) as f32)])
}
/// Position in steps: driven by triggers on input 1 when connected, else by a beat clock.
#[derive(Default)] struct Steps { n: i64, on: bool, last: Option<i64>, frac: f32 }
impl Steps {
    /// Returns the step number and whether it has just begun.
    fn next(&mut self, cx: &Cx) -> (i64, bool) {
        if let Some(s) = cx.sig(0) { let was = self.last.is_some(); if high(cx, 1) { self.n = -1; self.last = None; self.on = s.last(0) > 0.5; self.frac = 0.0; return (0, false); } let mut go = false; if let Some(c) = s.ch.first() { for v in &c.v { if rose(&mut self.on, *v > 0.5) { self.n = if was || go { self.n + 1 } else { 0 }; go = true; } } } if go { self.last = Some(self.n); } self.frac = 0.0; return (self.n.max(0), go); }
        let e = &cx.e; let bpm = if cx.f("bpm") > 0.0 { cx.f("bpm") as f64 } else { e.g.timeline.bpm }; let t = if cx.m("clock") == "timeline" { e.seconds() } else { e.abs_time }; let p = (t * bpm / 60.0 * cx.f("rate").clamp(0.0, 1e4) as f64 + 1e-6).clamp(-1e15, 1e15); let k = p.floor() as i64; let go = self.last != Some(k); self.last = Some(k); self.frac = (p - p.floor()) as f32; (k, go)
    }
}
fn step_sequencer(cx: &mut Cx) -> Res {
    let mut st: Box<(Steps, HashMap<String, f32>)> = cx.take(); let (k, go) = st.0.next(cx); let gate = cx.f("gate").clamp(0.0, 1.0); let text = cx.node().text.clone(); let mut o = Signal::new(fps(cx.e)); let mut long = 0;
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (n, p) = match l.split_once(':') { Some((n, p)) => (n.trim(), p.trim()), None => { cx.put(st); return Err(format!("write each track as name: steps, not '{l}'")); } }; let p = p.replace('|', " ");
        // Words are values; a run of x, X, o, - and . is one step per character.
        let mut v: Vec<Option<f32>> = vec![]; for w in p.split_whitespace() { if let Some(x) = w.parse::<f32>().ok().filter(|x| x.is_finite()) { v.push(Some(x)); } else if w.chars().all(|c| "xXo.-".contains(c)) { v.extend(w.chars().map(|c| match c { 'x' | 'X' => Some(1.0), 'o' => Some(0.5), _ => None })); } else { cx.put(st); return Err(format!("{n}: '{w}' is not a step (use numbers, x, o or .)")); } }
        if v.is_empty() || o.ch.len() >= 512 { continue; } long = long.max(v.len()); let now = v[k.rem_euclid(v.len() as i64) as usize]; if let Some(x) = now { st.1.insert(n.into(), x); } else if !st.1.contains_key(n) { st.1.insert(n.into(), 0.0); }
        let hit = now.is_some_and(|x| x != 0.0); let started = st.0.last.is_some(); let held = st.1.get(n).copied().unwrap_or(0.0); if cx.b("values") { o.push(n, vec![held]); } if cx.b("trigs") { o.push(format!("{n}_trig"), vec![(hit && go && started) as u8 as f32]); } if cx.b("gates") { o.push(format!("{n}_gate"), vec![(hit && started && st.0.frac < gate) as u8 as f32]); }
    }
    if cx.b("position") { o.push("step", vec![k.rem_euclid(long.max(1) as i64) as f32]); } st.1.retain(|n, _| text.contains(n.as_str())); cx.put(st); o.dedup(); ok(o)
}
/// Is step `i` one of `k` hits spread as evenly as possible over `n`?
pub fn euclid(i: i64, k: i64, n: i64) -> bool { (i.rem_euclid(n) * k).rem_euclid(n) < k }
fn euclid_rhythm(cx: &mut Cx) -> Res {
    let mut st: Box<Steps> = cx.take(); let (i, go) = st.next(cx); let n = cx.i("steps").clamp(1, 256) as i64; let k = (cx.i("hits") as i64).clamp(0, n); let r = cx.i("rotate") as i64; let hit = euclid(i - r, k, n) && st.last.is_some(); let g = st.frac < cx.f("gate").clamp(0.0, 1.0); cx.put(st);
    cx.info((0..n).map(|i| if euclid(i - r, k, n) { 'x' } else { '.' }).collect()); single(cx, &[("trigger", (hit && go) as u8 as f32), ("gate", (hit && g) as u8 as f32), ("step", i.rem_euclid(n) as f32)])
}
fn tap_tempo(cx: &mut Cx) -> Res {
    #[derive(Default)] struct T { p: Option<f32>, on: bool, taps: VecDeque<f64>, bpm: f64, at: f64 }
    let mut st: Box<T> = cx.take(); if st.bpm <= 0.0 { st.bpm = cx.f("start").clamp(1.0, 999.0) as f64; st.at = cx.e.abs_time; } let t = cx.e.abs_time; let tap = pressed(&mut st.p, cx.f("tap")) | { let h = high(cx, 0); rose(&mut st.on, h) };
    if tap { if st.taps.back().is_some_and(|l| t - l > 2.5) { st.taps.clear(); } st.taps.push_back(t); while st.taps.len() > 9 { st.taps.pop_front(); } let n = st.taps.len(); if n > 1 && t - st.taps[0] > 0.0 { st.bpm = (60.0 * (n - 1) as f64 / (t - st.taps[0])).clamp(1.0, 999.0); } st.at = t; }
    let b = (t - st.at) * st.bpm / 60.0 + 1e-6; let dt = cx.e.dt as f64 * st.bpm / 60.0; let v = [("bpm", st.bpm as f32), ("ramp", b.fract() as f32), ("pulse", (tap || (b.fract() < dt && b >= 1.0)) as u8 as f32), ("beat", b.floor() as f32), ("taps", st.taps.len() as f32)]; cx.put(st); single(cx, &v)
}

// ----- triggers and gates -----
fn event(cx: &mut Cx) -> Res {
    struct Ev { id: f32, age: f32, rnd: f32, size: f32, ch: f32 }
    #[derive(Default)] struct E { v: Vec<Option<Ev>>, on: HashMap<String, bool>, p: Option<f32>, clear: Option<f32>, n: u32, wait: f32 }
    let mut st: Box<E> = cx.take(); let dt = cx.e.dt; let [a, h, r] = ["attack", "hold", "release"].map(|n| cx.f(n).clamp(0.0, 1e6)); let life = a + h + r; let (max, seed) = (cx.i("max").clamp(1, 10_000) as usize, cx.f("seed") as f64); if pressed(&mut st.clear, cx.f("clear")) { st.v.clear(); }
    for e in &mut st.v { if let Some(x) = e { x.age += dt; if x.age >= life { *e = None; } } }
    let mut born: Vec<(f32, f32)> = vec![]; if pressed(&mut st.p, cx.f("emit")) { born.push((1.0, 0.0)); } if let Some(s) = cx.sig(0).cloned() { for (k, c) in s.ch.iter().enumerate() { let was = st.on.entry(c.name.clone()).or_default(); for v in &c.v { if rose(was, *v > 0.5) { born.push((*v, k as f32)); } } } st.on.retain(|k, _| s.get(k).is_some()); }
    let rate = cx.f("rate").clamp(0.0, 1e5); if rate > 0.0 { st.wait += dt * rate; let n = st.wait.floor(); st.wait -= n; for _ in 0..(n as usize).min(max) { born.push((1.0, 0.0)); } } else { st.wait = 0.0; }
    let slots = cx.b("slots"); st.v.truncate(max); if !slots { st.v.retain(|e| e.is_some()); }
    for (size, ch) in born { st.n = st.n.wrapping_add(1); let e = Ev { id: (st.n & 0xff_ffff) as f32, age: 0.0, rnd: hash01(st.n as f64 + seed * 7919.0) as f32, size, ch };
        // Full: the oldest event makes room.
        if let Some(k) = st.v.iter().position(|e| e.is_none()) { st.v[k] = Some(e); } else if st.v.len() < max { st.v.push(Some(e)); } else if slots { let k = (0..max).max_by(|a, b| { let g = |i: &usize| st.v[*i].as_ref().map_or(0.0, |e| e.age); g(a).total_cmp(&g(b)) }).unwrap(); st.v[k] = Some(e); } else { st.v.remove(0); st.v.push(Some(e)); } }
    if slots { st.v.resize_with(max, || None); }
    let level = |t: f32| if t < a { t / a } else if t < a + h { 1.0 } else if r > 0.0 { (1.0 - (t - a - h) / r).max(0.0) } else { 0.0 }; let mut o = Signal::new(fps(cx.e)); let mut add = |n: &str, f: &dyn Fn(&Ev) -> f32| o.push(n, st.v.iter().map(|e| e.as_ref().map_or(0.0, f)).collect());
    add("id", &|e| e.id); add("level", &|e| level(e.age)); add("age", &|e| e.age); add("fraction", &|e| if life > 0.0 { e.age / life } else { 0.0 }); add("random", &|e| e.rnd); add("size", &|e| e.size); add("channel", &|e| e.ch);
    let n = st.v.iter().flatten().count(); cx.info(format!("{n} events")); cx.put(st); ok(o)
}
fn gate(cx: &mut Cx) -> Res {
    #[derive(Default)] struct G { on: bool, t: f32, begun: bool }
    let (a, b, up, dn, inv) = (cx.f("on"), cx.f("off"), cx.f("minon"), cx.f("minoff"), cx.b("invert"));
    stateful(cx, false, |g: &mut G, x, dt| { g.t += dt; if !g.begun { g.begun = true; g.on = x > a; g.t = f32::MAX; } else if g.on { if x < b.min(a) && g.t >= up - 1e-5 { g.on = false; g.t = 0.0; } } else if x > a && g.t >= dn - 1e-5 { g.on = true; g.t = 0.0; } (g.on != inv) as u8 as f32 })
}
fn chance(cx: &mut Cx) -> Res {
    #[derive(Default)] struct C { on: bool, pass: bool, n: u32 }
    let (p, seed) = (cx.f("chance"), cx.f("seed") as f64); let mut k = 0u32; let names: Vec<f64> = cx.sig(0).map_or(vec![], |s| s.ch.iter().map(|c| (crate::gpu::hash(&c.name) % 100_000) as f64).collect()); let len = cx.sig(0).map_or(1, |s| s.len().max(1)) as u32;
    stateful(cx, false, |c: &mut C, x, _| { let salt = names.get((k / len) as usize).copied().unwrap_or(0.0); k += 1; if rose(&mut c.on, x > 0.5) { c.n = c.n.wrapping_add(1); c.pass = hash01(c.n as f64 * 1.37 + salt * 1013.0 + seed * 7.77) < p as f64; } if c.on && c.pass { x } else { 0.0 } })
}
fn change(cx: &mut Cx) -> Res {
    #[derive(Default)] struct C { v: Option<f32>, left: f32 }
    let (tol, hold, dir) = (cx.f("tolerance").max(0.0), cx.f("hold"), cx.m("direction").to_string());
    stateful(cx, false, |c: &mut C, x, dt| { c.left -= dt; let old = *c.v.get_or_insert(x); let d = x - old; if d.abs() > tol { c.v = Some(x); if match dir.as_str() { "up" => d > 0.0, "down" => d < 0.0, _ => true } { c.left = hold.max(0.0); return 1.0; } } (c.left > 1e-5) as u8 as f32 })
}
fn peak_hold(cx: &mut Cx) -> Res {
    #[derive(Default)] struct P { v: Option<f32>, t: f32 }
    // The reset button's press count sits beside the channels, under a name no channel has.
    let key = "\u{1}reset"; let now = cx.f("reset"); let mut all: Box<HashMap<String, P>> = cx.take(); let mut r = all.get(key).and_then(|p| p.v); let hit = pressed(&mut r, now) || high(cx, 1); if hit { all.clear(); } all.remove(key); cx.put(all);
    let (hold, fall, k) = (cx.f("hold").max(0.0), cx.f("fall").max(0.0), cx.m("keep").to_string());
    let out = stateful(cx, false, |p: &mut P, x, dt| { let x = if k == "size" { x.abs() } else { x }; let s = if k == "lowest" { -1.0 } else { 1.0 }; let old = p.v.unwrap_or(x); p.t += dt; let y = if x * s >= old * s { p.t = 0.0; x } else if p.t > hold + 1e-4 { if fall > 0.0 { let y = (old * s - fall * dt).max(x * s) * s; y } else { x } } else { old }; p.v = Some(y); y });
    let mut all: Box<HashMap<String, P>> = cx.take(); all.insert(key.into(), P { v: r, t: 0.0 }); cx.put(all); out
}

// ----- playback -----
fn clip_player(cx: &mut Cx) -> Res {
    #[derive(Default)] struct P { now: usize, t: f64, old: Option<(usize, f64)>, mix: f32, want: Option<i32>, p: Option<f32>, on: bool, last: HashMap<String, f32> }
    let clips = all_in(cx)?; let n = clips.len(); let mut st: Box<P> = cx.take(); let want = cx.i("clip"); let (end, fade) = (cx.m("end").to_string(), cx.f("fade").max(0.0)); let dt = cx.e.dt as f64 * cx.f("speed").clamp(-1e4, 1e4) as f64 * cx.b("play") as u8 as f64; let gate = high_in(cx, "trigger");
    let len = |i: usize| clips[i].len() as f64 / clips[i].rate.max(1e-3) as f64; let again = pressed(&mut st.p, cx.f("restart")) | rose(&mut st.on, gate); let first = st.want.is_none();
    if st.now >= n { st.now = 0; st.t = 0.0; } if st.old.is_some_and(|o| o.0 >= n) { st.old = None; } if !first { st.t += dt; } if let Some(o) = &mut st.old { o.1 += dt; }
    let mut go = None; if st.want != Some(want) || again { st.want = Some(want); go = Some(want.rem_euclid(n as i32) as usize); } else if end == "next" && dt != 0.0 && (st.t >= len(st.now) || st.t < 0.0) { go = Some(if dt > 0.0 { (st.now + 1) % n } else { (st.now + n - 1) % n }); }
    if let Some(k) = go { if fade > 0.0 && !first { st.old = Some((st.now, st.t)); st.mix = 0.0; } else { st.old = None; } st.now = k; st.t = if cx.f("speed") < 0.0 { len(k) - 1e-6 } else { 0.0 }; }
    if st.old.is_some() { st.mix += if fade > 0.0 { cx.e.dt / fade } else { 1.0 }; if st.mix >= 1.0 { st.old = None; } }
    if end == "loop" { let l = len(st.now); if l > 0.0 { st.t = st.t.rem_euclid(l); } } else if end == "mirror" { let l = len(st.now) * 2.0; if l > 0.0 { st.t = st.t.rem_euclid(l); } } else { st.t = st.t.clamp(-1.0, len(st.now) + 1.0); }
    let read = |i: usize, t: f64, name: &str| -> Option<f32> { let c = clips[i].get(name)?; let n = c.v.len(); if n == 0 { return None; } let x = t * clips[i].rate as f64; Some(match end.as_str() { "loop" => { let x = x.rem_euclid(n as f64); let k = (x as usize).min(n - 1); lerp(c.v[k], c.v[(k + 1) % n], (x - k as f64) as f32) } "mirror" => { let m = (n - 1).max(1) as f64; let x = x.rem_euclid(2.0 * m); sample(&c.v, (if x > m { 2.0 * m - x } else { x }) as f32) } _ => sample(&c.v, x.max(0.0) as f32) }) };
    let mut o = Signal::new(fps(cx.e)); let mut seen = std::collections::HashSet::new(); let m = smooth(st.mix);
    for c in clips.iter().flat_map(|c| &c.ch) { if !seen.insert(c.name.as_str()) { continue; } let held = st.last.get(&c.name).copied().unwrap_or(0.0); let x = read(st.now, st.t, &c.name).unwrap_or(held); let y = match st.old { Some((i, t)) => lerp(read(i, t, &c.name).unwrap_or(held), x, m), None => x }; st.last.insert(c.name.clone(), if y.is_finite() { y } else { 0.0 }); o.push(c.name.clone(), vec![y]); }
    let last = std::mem::take(&mut st.last); st.last = last.into_iter().filter(|(k, _)| seen.contains(k.as_str())).collect(); let (k, l) = (st.now, len(st.now)); if cx.b("position") { o.push("clip", vec![k as f32]); o.push("fraction", vec![if l > 0.0 { (st.t / l).clamp(0.0, 2.0) as f32 } else { 0.0 }]); o.dedup(); }
    cx.info(format!("clip {} at {:.2} / {:.2} s", k + 1, st.t.max(0.0), l)); cx.put(st); ok(o)
}
/// Is the first channel of the operator named by a parameter on?
fn high_in(cx: &mut Cx, n: &str) -> bool { cx.refer_sig(n).is_some_and(|s| s.last(0) > 0.5) }
fn gesture(cx: &mut Cx) -> Res {
    #[derive(Default)] struct G { names: Vec<String>, keys: Vec<(f64, Vec<f32>)>, rec: bool, t: f64, p: Option<f32>, len: f64 }
    let s = need(cx, 0)?; let mut st: Box<G> = cx.take(); if pressed(&mut st.p, cx.f("clear")) { st.keys.clear(); st.rec = false; } let on = cx.b("record") || high(cx, 1); let dt = cx.e.dt as f64; let now = |s: &Signal| (0..s.ch.len()).map(|i| s.last(i)).collect::<Vec<_>>();
    if rose(&mut st.rec, on) { st.keys.clear(); st.names = s.ch.iter().map(|c| c.name.clone()).collect(); st.t = 0.0; } else { st.t += if on { dt } else { dt * cx.f("speed").clamp(-1e3, 1e3) as f64 }; }
    if on { if st.keys.len() < 200_000 && st.names.len() * st.keys.len() < MAX { let t = st.t; let v = st.names.iter().enumerate().map(|(k, n)| s.val(n).unwrap_or(s.last(k))).collect(); st.keys.push((t, v)); st.len = t + dt; } let o = Signal::single(fps(cx.e), s.ch.iter().map(|c| c.name.clone()).zip(now(&s))); cx.info(format!("recording {:.1} s", st.len)); cx.put(st); return ok(o); }
    if st.keys.is_empty() { cx.info("nothing recorded".into()); cx.put(st); return ok(Signal::single(fps(cx.e), s.ch.iter().map(|c| c.name.clone()).zip(now(&s)))); }
    let l = st.len.max(1e-6); let end = cx.m("end").to_string(); let last = st.keys[st.keys.len() - 1].0; let t = match end.as_str() { "mirror" => { st.t = st.t.rem_euclid((2.0 * last).max(1e-6)); if st.t > last { 2.0 * last - st.t } else { st.t } } "hold" => { st.t = st.t.clamp(0.0, l); st.t.min(last) } _ => { st.t = st.t.rem_euclid(l); st.t } };
    // Between the last sample and the restart, glide back to the first one.
    let i = st.keys.partition_point(|k| k.0 <= t).max(1) - 1; let a = &st.keys[i]; let (bt, b) = st.keys.get(i + 1).map_or((l, &st.keys[0].1), |b| (b.0, &b.1)); let u = if i + 1 == st.keys.len() && end != "loop" { 0.0 } else { ((t - a.0) / (bt - a.0).max(1e-9)).clamp(0.0, 1.0) as f32 };
    let o = Signal::single(fps(cx.e), st.names.iter().cloned().zip(a.1.iter().zip(b).map(|(a, b)| lerp(*a, *b, u)))); cx.info(format!("{:.1} s loop", st.len)); cx.put(st); ok(o)
}
fn stagger(cx: &mut Cx) -> Res {
    let p = match cx.sig(0) { Some(s) => s.last(0), None => cx.f("progress") }; let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 0.0 }; let n = cx.i("count").clamp(1, 1_000_000) as usize; let sp = cx.f("spread").clamp(0.0, 0.999); let (ord, k, d, seed) = (cx.m("order").to_string(), cx.m("curve").to_string(), cx.m("direction").to_string(), cx.f("seed") as f64); let m = (n - 1).max(1) as f32;
    // A shuffled rank rather than raw random delays keeps the spacing even.
    let rank: Vec<f32> = if ord == "random" { let mut o: Vec<usize> = (0..n).collect(); o.sort_by(|a, b| hash01(*a as f64 + seed * 1e4).total_cmp(&hash01(*b as f64 + seed * 1e4))); let mut r = vec![0.0; n]; for (i, k) in o.into_iter().enumerate() { r[k] = i as f32 / m; } r } else { (0..n).map(|i| { let u = i as f32 / m; match ord.as_str() { "backward" => 1.0 - u, "center" => (u * 2.0 - 1.0).abs(), "edges" => 1.0 - (u * 2.0 - 1.0).abs(), _ => u } }).collect() };
    let v: Vec<f32> = rank.into_iter().map(|r| ease(&k, &d, ((p - r * sp) / (1.0 - sp)).clamp(0.0, 1.0))).collect(); let mut o = Signal::new(fps(cx.e)); if cx.b("split") { for (i, v) in v.into_iter().take(4096).enumerate() { o.push(format!("chan{}", i + 1), vec![v]); } } else { o.push("chan1", v); } ok(o)
}

// ----- wandering -----
fn random_walk(cx: &mut Cx) -> Res {
    #[derive(Default)] struct W { v: Vec<[f32; 2]>, n: u32, p: Option<f32>, wait: f32 }
    let mut st: Box<W> = cx.take(); let n = cx.i("chans").clamp(1, 512) as usize; let (sp, sm, pull) = (cx.f("speed").clamp(0.0, 1e4), cx.f("smooth").max(0.0), cx.f("pull").clamp(0.0, 1e3)); let (lo, hi) = (cx.f("lo").min(cx.f("hi")), cx.f("lo").max(cx.f("hi"))); let mid = (lo + hi) * 0.5; let seed = cx.f("seed") as f64;
    if pressed(&mut st.p, cx.f("reset")) { st.v.clear(); st.n = 0; } st.v.resize(n, [mid, 0.0]);
    // Fixed small steps, so the walk does not depend on the frame rate.
    st.wait = (st.wait + cx.e.dt).min(0.25); const H: f32 = 1.0 / 120.0; while st.wait >= H { st.wait -= H; st.n = st.n.wrapping_add(1); let k = if sm > 0.0 { 1.0 - (-H / sm).exp() } else { 1.0 }; let t = st.n as f64;
        for (i, w) in st.v.iter_mut().enumerate() { let g = (hash01(t * 1.001 + i as f64 * 1e7 + seed * 31.0) as f32 * 2.0 - 1.0) * 1.732; w[1] += (g - w[1]) * k; w[0] += w[1] * sp * H.sqrt() + (mid - w[0]) * pull * H; let r = hi - lo; if r <= 0.0 { w[0] = lo; } else if w[0] < lo || w[0] > hi { let q = (w[0] - lo).rem_euclid(2.0 * r); w[0] = lo + if q > r { 2.0 * r - q } else { q }; w[1] = -w[1]; } if !w[0].is_finite() { *w = [mid, 0.0]; } } }
    let o = Signal::single(fps(cx.e), st.v.iter().enumerate().map(|(i, w)| (format!("chan{}", i + 1), w[0]))); cx.put(st); ok(o)
}
/// Rate of change of a strange attractor, with its usual size and centre.
fn flow(k: &str, [x, y, z]: [f64; 3]) -> [f64; 3] { match k { "rossler" => [-y - z, x + 0.2 * y, 0.2 + z * (x - 5.7)], "thomas" => { let b = 0.19; [y.sin() - b * x, z.sin() - b * y, x.sin() - b * z] } "aizawa" => [(z - 0.7) * x - 3.5 * y, 3.5 * x + (z - 0.7) * y, 0.6 + 0.95 * z - z.powi(3) / 3.0 - (x * x + y * y) * (1.0 + 0.25 * z) + 0.1 * z * x.powi(3)], "halvorsen" => { let a = 1.4; [-a * x - 4.0 * y - 4.0 * z - y * y, -a * y - 4.0 * z - 4.0 * x - z * z, -a * z - 4.0 * x - 4.0 * y - x * x] } _ => [10.0 * (y - x), x * (28.0 - z) - y, x * y - 8.0 / 3.0 * z] } }
fn chaos(cx: &mut Cx) -> Res {
    #[derive(Default)] struct C { p: Option<[f64; 3]>, k: String, r: Option<f32> }
    let mut st: Box<C> = cx.take(); let k = cx.m("kind").to_string(); let (size, c, rate) = match k.as_str() { "rossler" => (10.0, [0.0, 0.0, 6.0], 3.0), "thomas" => (4.5, [0.0; 3], 4.0), "aizawa" => (1.6, [0.0, 0.0, 0.7], 1.0), "halvorsen" => (9.0, [-3.0; 3], 0.6), _ => (25.0, [0.0, 0.0, 25.0], 0.6) };
    if pressed(&mut st.r, cx.f("reset")) || st.k != k { st.p = None; st.k = k.clone(); } let s = cx.f("seed") as f64; let mut p = st.p.unwrap_or_else(|| [1.0, 2.0, 3.0].map(|i| 0.1 + 0.3 * hash01(s + i * 17.0)));
    let mut t = (cx.e.dt as f64 * cx.f("speed").clamp(0.0, 1e3) as f64 * rate).min(2.0); let add = |p: [f64; 3], d: [f64; 3], h: f64| [p[0] + d[0] * h, p[1] + d[1] * h, p[2] + d[2] * h];
    while t > 1e-9 { let h = t.min(0.005); t -= h; let a = flow(&k, p); let b = flow(&k, add(p, a, h / 2.0)); let c = flow(&k, add(p, b, h / 2.0)); let d = flow(&k, add(p, c, h)); p = add(p, std::array::from_fn(|i| (a[i] + 2.0 * b[i] + 2.0 * c[i] + d[i]) / 6.0), h); if p.iter().any(|v| !v.is_finite() || v.abs() > 1e4) { p = [0.1, 0.2, 0.3]; } }
    st.p = Some(p); cx.put(st); let a = cx.f("amp"); single(cx, &[("tx", ((p[0] - c[0]) / size) as f32 * a), ("ty", ((p[1] - c[1]) / size) as f32 * a), ("tz", ((p[2] - c[2]) / size) as f32 * a)])
}

impl OpDef { fn beat_clock(self, rate: f32) -> Self { self.page("Clock").f("rate", "Steps per beat", rate, 0.25, 8.0).f("bpm", "BPM (0 = timeline)", 0.0, 0.0, 240.0).menu("clock", "Clock", "absolute timeline") } }
pub fn register(v: &mut Vec<OpDef>) {
    let (g, t, r) = ("Generate", "Time", "Rhythm"); let o = |ty, grp, help, f: CookFn| def(S, ty, grp, help, f).always();
    v.extend([
        o("clock_signal", t, "The real date and time of day as numbers.", clock).menu("zone", "Time zone", "local utc").f("offset", "Offset (hours)", 0.0, -12.0, 12.0),
        o("timecode", t, "Splits time into hours, minutes, seconds and frames.", timecode).ins(0, 1).menu("clock", "Clock", "timeline absolute").menu("unit", "Input is", "seconds frames").f("fps", "Frame rate (0 = timeline)", 0.0, 0.0, 120.0).tog("drop", "Drop-frame (30 and 60 only)", false).f("offset", "Offset (seconds)", 0.0, 0.0, 3600.0),
        o("step_sequencer", r, "Rhythms and melodies written as text. Triggers on input 1 step it by hand; input 2 rewinds.", step_sequencer).ins(0, 2).text("# name: steps. x = hit, o = soft hit, . = rest, or numbers\nkick: x... x... x... x...\nsnare: .... x... .... x..o\nnote: 60 63 67 70 72 70 67 63\n").tog("values", "Values", true).tog("trigs", "Triggers", true).tog("gates", "Gates", false).f("gate", "Gate length", 0.5, 0.0, 1.0).tog("position", "Step number", true).beat_clock(4.0),
        o("euclid_rhythm", r, "Spreads hits as evenly as possible over a number of steps.", euclid_rhythm).ins(0, 2).int("steps", "Steps", 8, 1, 32).int("hits", "Hits", 3, 0, 32).int("rotate", "Rotate", 0, -16, 16).f("gate", "Gate length", 0.5, 0.0, 1.0).beat_clock(4.0),
        o("tap_tempo", r, "Finds the tempo from your taps, and keeps the beat.", tap_tempo).ins(0, 1).pulse("tap", "Tap").f("start", "BPM at start", 120.0, 20.0, 240.0),
        o("chance", r, "Lets each trigger through only some of the time.", chance).ins(1, 1).f("chance", "Chance", 0.5, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0),
        o("event_signal", t, "Every trigger starts an event with its own life. One sample per event, ready for instances.", event).ins(0, 1).f("attack", "Attack", 0.1, 0.0, 5.0).f("hold", "Hold", 0.5, 0.0, 5.0).f("release", "Release", 1.0, 0.0, 5.0).int("max", "Most events", 100, 1, 1000).f("rate", "Start by itself (per second)", 0.0, 0.0, 60.0).tog("slots", "Keep empty places", false).f("seed", "Seed", 1.0, 0.0, 100.0).pulse("emit", "Start one").pulse("clear", "Clear"),
        o("gate_signal", t, "Switches on and off at two different levels, so noise cannot make it flicker.", gate).ins(1, 1).f("on", "On above", 0.6, 0.0, 1.0).f("off", "Off below", 0.4, 0.0, 1.0).f("minon", "Stay on (seconds)", 0.0, 0.0, 5.0).f("minoff", "Stay off (seconds)", 0.0, 0.0, 5.0).tog("invert", "Invert", false),
        o("change_signal", t, "Switches on when a value changes.", change).ins(1, 1).f("tolerance", "Ignore changes up to", 0.0, 0.0, 1.0).menu("direction", "Direction", "any up down").f("hold", "Stay on (seconds)", 0.0, 0.0, 5.0),
        o("peak_hold", t, "Remembers the highest value for a while, then lets it fall. Input 2 resets.", peak_hold).ins(1, 2).menu("keep", "Keep", "highest lowest size").f("hold", "Hold (seconds)", 1.0, 0.0, 10.0).f("fall", "Fall per second (0 = at once)", 1.0, 0.0, 10.0).pulse("reset", "Reset"),
        o("clip_player", t, "Plays stored curves as animation clips and fades from one to the next.", clip_player).ins(1, 16).int("clip", "Clip", 0, 0, 15).f("fade", "Fade (seconds)", 0.3, 0.0, 5.0).menu("end", "At the end", "loop hold mirror next").tog("play", "Play", true).f("speed", "Speed", 1.0, -2.0, 4.0).op("trigger", "Restart from").pulse("restart", "Restart").tog("position", "Add clip and position", false),
        o("gesture_signal", t, "Records while input 2 is on, then repeats what you did.", gesture).active().ins(1, 2).tog("record", "Record", false).menu("end", "At the end", "loop mirror hold").f("speed", "Speed", 1.0, -2.0, 4.0).pulse("clear", "Clear"),
        o("stagger", t, "Turns one 0 to 1 movement into many that start one after another.", stagger).ins(0, 1).f("progress", "Progress", 0.5, 0.0, 1.0).int("count", "Count", 20, 1, 1000).f("spread", "Spread", 0.7, 0.0, 1.0).menu("order", "Order", "forward backward center edges random").menu("curve", "Curve", "sine quad cubic quart quint expo circle back elastic bounce linear").menu("direction", "Direction", "in-out in out").f("seed", "Seed", 1.0, 0.0, 100.0).tog("split", "One channel each", false),
        o("random_walk", g, "Values that wander at random within a range.", random_walk).int("chans", "Channels", 3, 1, 32).f("speed", "Speed", 0.5, 0.0, 5.0).f("smooth", "Smoothness (seconds)", 0.1, 0.0, 2.0).f("pull", "Pull to the middle", 0.0, 0.0, 5.0).f("lo", "Minimum", -1.0, -5.0, 5.0).f("hi", "Maximum", 1.0, -5.0, 5.0).f("seed", "Seed", 1.0, 0.0, 100.0).pulse("reset", "Reset"),
        o("chaos", g, "A point orbiting a strange attractor: never repeating, never random.", chaos).menu("kind", "Type", "lorenz rossler thomas aizawa halvorsen").f("speed", "Speed", 1.0, 0.0, 5.0).f("amp", "Size", 1.0, 0.0, 5.0).f("seed", "Seed", 1.0, 0.0, 100.0).pulse("reset", "Restart"),
    ]);
}
