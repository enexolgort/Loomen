//! Audio, devices, networking and data operators. This file holds what they share, plus the devices
//! that carry channels: joystick, MIDI mapping, DMX and pipes. The rest lives in the files below.
use super::*;
use crate::data::*;
use crate::engine::{Engine, HostCx};
use crate::io::RATE;
use crate::ops::signal::Slice;
use crate::py::V;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::UdpSocket;

#[path = "audio_more.rs"] mod audio_more;
#[path = "net_more.rs"] mod net_more;
#[path = "table_more.rs"] mod table_more;

const S: Family = Family::Signal;
const D: Family = Family::Data;
type Rows = Vec<Vec<String>>;

// ---------- shared helpers ----------
fn ok(s: Signal) -> Res { Ok(Out::Signal(Arc::new(s))) }
fn table(rows: Rows) -> Res { Ok(Out::Data(Arc::new(Table::from_rows(rows)))) }
fn head(s: &str) -> Vec<String> { s.split(' ').map(String::from).collect() }
fn fps(e: &Engine) -> f32 { e.g.timeline.fps as f32 }
fn need(cx: &Cx, i: usize) -> Result<Arc<Signal>, String> { cx.sig(i).cloned().ok_or_else(|| if i == 0 { "connect a signal".into() } else { format!("connect a signal to input {}", i + 1) }) }
fn finite(x: f32) -> f32 { if x.is_finite() { x } else { 0.0 } }
fn off(cx: &mut Cx, what: &str) -> Res { cx.e.rt.entry(cx.id).or_default().state = None; Err(format!("{what} is off (turn on 'Active')")) }
/// Text cut to at most `n` bytes, on a character boundary.
fn cut(s: &str, n: usize) -> &str { if s.len() <= n { return s; } let mut k = n; while !s.is_char_boundary(k) { k -= 1; } &s[..k] }
/// Unpredictable bits for keys and identifiers. The hasher is seeded by the operating system.
fn random() -> u64 { use std::hash::{BuildHasher, Hasher}; std::collections::hash_map::RandomState::new().build_hasher().finish() }

/// A pulse parameter that fired since the last cook. A freshly loaded project never fires.
#[derive(Default)] struct Pulse(Option<f64>);
impl Pulse { fn hit(&mut self, v: f64) -> bool { self.0.replace(v).is_some_and(|o| o != v) } }

/// Keeps something open while its settings stay the same; a failure is retried after two seconds.
struct Keep<T> { key: Option<String>, d: Option<T>, err: String, at: f64 }
impl<T> Default for Keep<T> { fn default() -> Self { Keep { key: None, d: None, err: String::new(), at: 0.0 } } }
impl<T> Keep<T> {
    fn open(&mut self, key: String, now: f64, f: impl FnOnce() -> Result<T, String>) -> Result<&mut T, String> {
        if self.key.as_ref() != Some(&key) || (self.d.is_none() && !(0.0..2.0).contains(&(now - self.at))) {
            // The old one goes first: it may hold the very port or device wanted now.
            self.d = None; self.key = Some(key); self.at = now;
            match f() { Ok(d) => self.d = Some(d), Err(e) => self.err = e }
        }
        self.d.as_mut().ok_or_else(|| self.err.clone())
    }
    fn close(&mut self) { self.d = None; self.key = None; }
    /// Give up on it after an error; it is opened again later.
    fn lost(&mut self, e: String, now: f64) { self.d = None; self.err = e; self.at = now; }
}

/// Runs callbacks and keeps the last error visible until that callback works or the script is edited.
#[derive(Default)] struct Calls { text: u64, err: Option<(&'static str, String)>, load: Option<String> }
impl Calls {
    fn begin(&mut self, cx: &mut Cx) { let h = crate::gpu::hash(&cx.node().text); if h != self.text { self.text = h; self.err = None; } let id = cx.id; self.load = cx.e.module(id).err(); }
    /// What the callback returned; None when it is missing, failed or returned nothing.
    fn call(&mut self, cx: &mut Cx, f: &'static str, a: &[V]) -> Option<V> {
        if self.load.is_some() { return None; }
        let id = cx.id;
        match cx.e.callback(id, f, a) {
            Ok(r) => { if r.is_some() && self.err.as_ref().is_some_and(|e| e.0 == f) { self.err = None; } r.filter(|v| !matches!(v, V::None)) }
            Err(e) => { self.err = Some((f, e)); None }
        }
    }
    fn error(&self) -> Result<(), String> { match (&self.load, &self.err) { (Some(e), _) | (None, Some((_, e))) => Err(e.clone()), _ => Ok(()) } }
}
fn show(cx: &mut Cx, v: &V) -> String { let id = cx.id; HostCx { e: cx.e, me: id }.show(v) }

/// The last few rows received, under a fixed header. Bounded in rows and in bytes.
#[derive(Default)] struct History { rows: VecDeque<Vec<String>>, bytes: usize, out: Option<Arc<Table>> }
impl History {
    const CELL: usize = 64 << 10;
    const BYTES: usize = 4 << 20;
    fn push(&mut self, r: Vec<String>) {
        let r: Vec<String> = r.into_iter().map(|c| if c.len() > Self::CELL { cut(&c, Self::CELL).to_string() } else { c }).collect();
        self.bytes += r.iter().map(|c| c.len()).sum::<usize>(); self.rows.push_back(r); self.out = None;
        while self.bytes > Self::BYTES { self.pop(); }
    }
    fn pop(&mut self) { if let Some(r) = self.rows.pop_front() { self.bytes -= r.iter().map(|c| c.len()).sum::<usize>(); self.out = None; } else { self.bytes = 0; } }
    fn clear(&mut self) { *self = Self::default(); }
    fn table(&mut self, header: &str, keep: usize) -> Out {
        while self.rows.len() > keep.max(1) { self.pop(); }
        let rows = &self.rows; Out::Data(self.out.get_or_insert_with(|| Arc::new(Table::from_rows(std::iter::once(head(header)).chain(rows.iter().cloned()).collect()))).clone())
    }
}
/// "this-computer" keeps a port private; only an explicit choice opens it to other machines.
fn listen_address(cx: &Cx) -> &'static str { if cx.m("listen") == "network" { "0.0.0.0" } else { "127.0.0.1" } }
fn port(cx: &Cx) -> u16 { cx.i("port").clamp(0, 65535) as u16 }
trait Listen { fn listen(self) -> Self; }
impl Listen for OpDef { fn listen(self) -> Self { self.menu("listen", "Accept from", "this-computer network") } }

// ---------- joystick ----------
/// State of a Linux joystick device, built from its 8-byte events.
#[derive(Default)] struct Pad { axes: BTreeMap<u8, f32>, buttons: BTreeMap<u8, f32> }
impl Pad {
    fn event(&mut self, b: &[u8; 8]) {
        let v = i16::from_ne_bytes([b[4], b[5]]);
        // Bit 7 marks the initial state, which reads like any other event.
        match b[6] & 0x7f { 1 => { self.buttons.insert(b[7], (v != 0) as u8 as f32); } 2 => { self.axes.insert(b[7], (v as f32 / 32767.0).max(-1.0)); } _ => {} }
    }
    fn signal(&self, rate: f32, dead: f32, flip: &str) -> Signal {
        let d = dead.clamp(0.0, 0.99);
        // Outside the dead zone the range starts again from zero, so nothing jumps.
        let f = |i: u8, x: f32| { let y = if x.abs() <= d { 0.0 } else { x.signum() * (x.abs() - d) / (1.0 - d) }; if !flip.trim().is_empty() && crate::graph::glob_any(flip, &format!("axis{i}")) { -y } else { y } };
        Signal::single(rate, self.axes.iter().map(|(i, x)| (format!("axis{i}"), f(*i, *x))).chain(self.buttons.iter().map(|(i, x)| (format!("button{i}"), *x))))
    }
}
struct Joystick { f: std::fs::File, pad: Pad, name: String }
fn joystick_name(path: &str) -> String { let n = path.rsplit('/').next().unwrap_or(""); std::fs::read_to_string(format!("/sys/class/input/{n}/device/name")).map(|s| s.trim().to_string()).unwrap_or_else(|_| path.to_string()) }
fn open_joystick(path: &str) -> Result<Joystick, String> {
    if !cfg!(target_os = "linux") { return Err("joysticks are only supported on Linux".into()); }
    let p = if path.trim().is_empty() { (0..32).map(|i| format!("/dev/input/js{i}")).find(|p| std::path::Path::new(p).exists()).ok_or("no joystick found (nothing at /dev/input/js*)")? } else { path.trim().to_string() };
    let f = open_device(&p, false)?; let name = joystick_name(&p); Ok(Joystick { f, pad: Pad::default(), name })
}
/// Open a device file without waiting for it, and never create or truncate anything.
#[cfg(target_os = "linux")]
fn open_device(p: &str, write: bool) -> Result<std::fs::File, String> {
    use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
    let say = |e: std::io::Error| match e.kind() { std::io::ErrorKind::NotFound => format!("no device at {p}"), std::io::ErrorKind::PermissionDenied => format!("this user may not open {p}"), _ => format!("{p}: {e}") };
    let m = std::fs::metadata(p).map_err(say)?; if !m.file_type().is_char_device() { return Err(format!("{p} is not a device")); }
    std::fs::OpenOptions::new().read(true).write(write).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(p).map_err(say)
}
#[cfg(not(target_os = "linux"))]
fn open_device(_: &str, _: bool) -> Result<std::fs::File, String> { Err("this device is only supported on Linux".into()) }
fn joystick(cx: &mut Cx) -> Res {
    use std::io::Read;
    if !cx.b("on") { return off(cx, "joystick"); }
    let p = cx.s("device"); let now = cx.e.abs_time; let mut st: Box<Keep<Joystick>> = cx.take();
    let mut lost = None;
    let r = match st.open(p.clone(), now, || open_joystick(&p)) {
        Err(e) => Err(e),
        Ok(j) => { let mut b = [0u8; 8];
            for _ in 0..4096 { match j.f.read(&mut b) { Ok(8) => j.pad.event(&b), Ok(_) => { lost = Some("the joystick was unplugged".to_string()); break; } Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break, Err(e) => { lost = Some(format!("the joystick stopped: {e}")); break; } } }
            Ok((j.pad.signal(fps(cx.e), cx.f("deadzone"), &cx.s("flip")), j.name.clone())) }
    };
    if let Some(e) = lost { st.lost(e.clone(), now); cx.put(st); return Err(e); }
    cx.put(st); let (s, n) = r?; cx.info(n); ok(s)
}

// ---------- MIDI mapping ----------
/// Lines of `source name low high start`; the last three are optional.
fn parse_map(t: &str) -> Result<Vec<(String, String, [f32; 3])>, String> {
    let mut o = vec![];
    for (i, l) in t.lines().enumerate() {
        let l = l.trim(); if l.is_empty() || l.starts_with('#') { continue; }
        let p: Vec<&str> = l.split([' ', '\t', ',']).filter(|x| !x.is_empty()).collect();
        if p.len() < 2 { return Err(format!("line {}: write a source and a name, for example: ch1c7 volume", i + 1)); }
        let f = |k: usize, d: f32| p.get(k).map_or(Ok(d), |x| x.parse::<f32>().ok().filter(|f| f.is_finite()).ok_or_else(|| format!("line {}: '{x}' is not a number", i + 1)));
        let lo = f(2, 0.0)?; o.push((p[0].to_string(), p[1].to_string(), [lo, f(3, 1.0)?, f(4, lo)?]));
        if o.len() >= 4096 { break; }
    }
    Ok(o)
}
fn midi_map(cx: &mut Cx) -> Res {
    let m = parse_map(&cx.node().text)?; let s = cx.sig(0).cloned(); let mut o = Signal::new(fps(cx.e));
    // Until a controller moves it is absent from the input, and the starting value holds.
    for (src, name, [lo, hi, start]) in m { let v = s.as_ref().and_then(|s| s.val(&src)); o.push(name, vec![v.map_or(start, |v| finite(lo + (hi - lo) * v))]); }
    o.dedup(); ok(o)
}

// ---------- DMX over Art-Net and sACN ----------
const ARTNET: u16 = 6454;
const SACN: u16 = 5568;
fn artnet_packet(universe: u16, seq: u8, d: &[u8]) -> Vec<u8> {
    let mut p = b"Art-Net\0\x00\x50\x00\x0e".to_vec(); let n = (d.len().clamp(2, 512) + 1) & !1;
    p.extend([seq, 0, universe as u8, (universe >> 8) as u8 & 0x7f, (n >> 8) as u8, n as u8]); p.extend(d); p.resize(18 + n, 0); p
}
fn sacn_packet(universe: u16, seq: u8, id: &[u8; 16], priority: u8, end: bool, d: &[u8]) -> Vec<u8> {
    let n = d.len().min(512); let len = |k: usize| ((0x7000 | (k + n)) as u16).to_be_bytes();
    let mut p = vec![0, 0x10, 0, 0]; p.extend(b"ASC-E1.17\0\0\0"); p.extend(len(110)); p.extend([0, 0, 0, 4]); p.extend(id);
    p.extend(len(88)); p.extend([0, 0, 0, 2]); let mut name = b"LoomenDesigner".to_vec(); name.resize(64, 0); p.extend(name);
    p.extend([priority.min(200), 0, 0, seq, if end { 0x40 } else { 0 }]); p.extend(universe.to_be_bytes());
    p.extend(len(11)); p.extend([2, 0xa1, 0, 0, 0, 1]); p.extend((n as u16 + 1).to_be_bytes()); p.push(0); p.extend(&d[..n]); p
}
/// Universe and channel bytes of an Art-Net or sACN packet.
fn dmx_parse(b: &[u8]) -> Option<(u16, &[u8])> {
    if b.starts_with(b"Art-Net\0\x00\x50") { let n = u16::from_be_bytes([*b.get(16)?, *b.get(17)?]) as usize; return Some((u16::from_le_bytes([b[14], b[15] & 0x7f]), b.get(18..18 + n.min(512))?)); }
    if b.get(4..16)? == b"ASC-E1.17\0\0\0" && b.get(18..22)? == [0, 0, 0, 4] && b.get(40..44)? == [0, 0, 0, 2] {
        // Only live data with the ordinary start code; previews and goodbyes are ignored.
        if b.get(112)? & 0xc0 != 0 || *b.get(125)? != 0 { return None; }
        let n = (u16::from_be_bytes([b[123], b[124]]) as usize).clamp(1, 513) - 1; return Some((u16::from_be_bytes([b[113], b[114]]), b.get(126..126 + n)?));
    }
    None
}
struct DmxOut { s: UdpSocket, to: std::net::SocketAddr, sacn: bool, universe: u16, seq: u8, id: [u8; 16], priority: u8, due: f32 }
impl DmxOut {
    fn open(host: &str, port: u16, sacn: bool, universe: u16, priority: u8) -> Result<DmxOut, String> {
        if sacn && !(1..=63999).contains(&universe) { return Err("sACN universes run from 1 to 63999".into()); }
        let h = host.trim(); let port = if port == 0 { if sacn { SACN } else { ARTNET } } else { port };
        let h = match h { "multicast" if sacn => format!("239.255.{}.{}", universe >> 8, universe & 255), "multicast" => return Err("only sACN can use multicast".into()), "broadcast" => "255.255.255.255".into(), h => h.to_string() };
        // Addresses only: looking up a name could hold up the picture.
        let ip: std::net::Ipv4Addr = if h == "localhost" { std::net::Ipv4Addr::LOCALHOST } else { h.parse().map_err(|_| format!("'{h}' is not an address like 192.168.1.50"))? };
        let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?; s.set_nonblocking(true).map_err(|e| e.to_string())?; let _ = s.set_broadcast(true); let _ = s.set_multicast_ttl_v4(4);
        let mut id = [0; 16]; id[..8].copy_from_slice(&random().to_ne_bytes()); id[8..].copy_from_slice(&random().to_ne_bytes()); id[6] = id[6] & 0x0f | 0x40; id[8] = id[8] & 0x3f | 0x80;
        Ok(DmxOut { s, to: (ip, port).into(), sacn, universe, seq: 0, id, priority, due: 0.0 })
    }
    fn send(&mut self, d: &[u8], end: bool) -> Result<(), String> {
        self.seq = self.seq.wrapping_add(1); if self.seq == 0 && !self.sacn { self.seq = 1; }
        let p = if self.sacn { sacn_packet(self.universe, self.seq, &self.id, self.priority, end, d) } else { artnet_packet(self.universe, self.seq, d) };
        match self.s.send_to(&p, self.to) { Err(e) if !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::ConnectionRefused) => Err(format!("{}: {e}", self.to)), _ => Ok(()) }
    }
}
/// sACN receivers are told that the source is leaving, so they do not wait for a timeout.
impl Drop for DmxOut { fn drop(&mut self) { if self.sacn { for _ in 0..3 { let _ = self.send(&[0; 512], true); } } } }
fn dmx_out(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; if !cx.b("on") || cx.e.offline { cx.e.rt.entry(cx.id).or_default().state = None; return Ok(Out::Signal(s)); }
    let (h, p, sacn, u, pr) = (cx.s("host"), port(cx), cx.m("protocol") == "sacn", cx.i("universe").clamp(0, 65535) as u16, cx.i("priority").clamp(0, 200) as u8);
    let k = if cx.m("range") == "0-1" { 255.0 } else { 1.0 }; let first = cx.i("first").clamp(1, 512) as usize - 1;
    let mut d = vec![0u8; 512]; for (i, c) in s.ch.iter().enumerate().take(512 - first) { d[first + i] = (finite(c.v.last().copied().unwrap_or(0.0)) * k).round().clamp(0.0, 255.0) as u8; }
    let (now, dt, rate) = (cx.e.abs_time, cx.e.dt, cx.f("rate").clamp(1.0, 44.0)); let mut st: Box<Keep<DmxOut>> = cx.take();
    let r = st.open(format!("{h}|{p}|{sacn}|{u}|{pr}"), now, || DmxOut::open(&h, p, sacn, u, pr)).and_then(|o| { o.due -= dt; if o.due <= 0.0 { o.due = (o.due + 1.0 / rate).max(0.0); o.send(&d, false)?; } Ok(o.to) });
    cx.put(st); let to = r?; cx.info(format!("sending to {to}")); Ok(Out::Signal(s))
}
struct DmxIn { s: UdpSocket, d: [u8; 512], seen: bool }
fn dmx_in(cx: &mut Cx) -> Res {
    if !cx.b("on") { return off(cx, "DMX input"); }
    let (a, sacn, u) = (listen_address(cx), cx.m("protocol") == "sacn", cx.i("universe").clamp(0, 65535) as u16); let p = match port(cx) { 0 => if sacn { SACN } else { ARTNET }, p => p };
    let now = cx.e.abs_time; let mut st: Box<Keep<DmxIn>> = cx.take();
    let r = st.open(format!("{a}:{p}|{sacn}|{u}"), now, || {
        let s = UdpSocket::bind((a, p)).map_err(|e| format!("cannot listen on {a}:{p}: {e}"))?; s.set_nonblocking(true).map_err(|e| e.to_string())?;
        if sacn && a == "0.0.0.0" { let _ = s.join_multicast_v4(&std::net::Ipv4Addr::new(239, 255, (u >> 8) as u8, u as u8), &std::net::Ipv4Addr::UNSPECIFIED); }
        Ok(DmxIn { s, d: [0; 512], seen: false })
    }).map(|o| { let mut b = [0u8; 1024]; for _ in 0..512 { match o.s.recv(&mut b) { Ok(n) => if let Some((v, d)) = dmx_parse(&b[..n]) && v == u { o.d[..d.len()].copy_from_slice(d); o.seen = true; }, Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {} Err(_) => break } } (o.d, o.seen) });
    cx.put(st); let (d, seen) = r?; cx.info(if seen { "receiving" } else { "nothing received yet" }.into());
    let first = cx.i("first").clamp(1, 512) as usize; let k = if cx.m("range") == "0-1" { 255.0 } else { 1.0 };
    ok(Signal::single(fps(cx.e), (first..=512).take(cx.i("count").clamp(1, 512) as usize).map(|i| (format!("d{i}"), d[i - 1] as f32 / k))))
}

// ---------- pipes: whole signals between two running copies ----------
#[derive(serde::Serialize, serde::Deserialize)] struct Frame { rate: f32, audio: bool, ch: Vec<(String, Vec<f32>)> }
fn pipe_out(cx: &mut Cx) -> Res {
    let s = need(cx, 0)?; if !cx.b("on") || cx.e.offline { cx.e.rt.entry(cx.id).or_default().state = None; return Ok(Out::Signal(s)); }
    let (h, p, now) = (cx.s("host"), port(cx), cx.e.abs_time); let mut st: Box<Keep<net_more::Hub>> = cx.take();
    let r = st.open(format!("{h}:{p}"), now, || net_more::Hub::connect(&h, p, net_more::Proto::Lines)).and_then(|o| {
        o.poll(1000); if s.ch.iter().map(|c| c.v.len()).sum::<usize>() > 60_000 { return Err("too many samples to send each frame (60000 at most)".into()); }
        let f = Frame { rate: s.rate, audio: s.sliced, ch: s.ch.iter().map(|c| (c.name.clone(), c.v.iter().map(|x| finite(*x)).collect())).collect() };
        let mut b = serde_json::to_vec(&f).map_err(|e| e.to_string())?; b.push(b'\n'); if o.count() > 0 { o.broadcast(b); } o.status()
    });
    cx.put(st); let i = r?; cx.info(i); Ok(Out::Signal(s))
}
#[derive(Default)] struct PipeIn { k: Keep<net_more::Hub>, last: Option<Signal>, tape: Vec<(String, VecDeque<f32>)>, slice: Slice }
fn pipe_in(cx: &mut Cx) -> Res {
    if !cx.b("on") { return off(cx, "pipe input"); }
    let (a, p, now) = (listen_address(cx), port(cx), cx.e.abs_time); let mut st: Box<PipeIn> = cx.take(); let n = st.slice.next(now, cx.e.dt);
    let ev = st.k.open(format!("{a}:{p}"), now, || net_more::Hub::serve(a, p, net_more::Proto::Lines, 8)).map(|h| (h.poll(2000), h.count()));
    let (ev, count) = match ev { Ok(e) => e, Err(e) => { cx.put(st); return Err(e); } };
    for e in ev {
        let net_more::Ev::Msg(m) = e else { continue }; let Ok(f) = serde_json::from_slice::<Frame>(&m.data) else { continue };
        let len = f.ch.first().map_or(0, |c| c.1.len()); let mut s = Signal { rate: finite(f.rate).clamp(0.001, 1e6), sliced: f.audio, ch: vec![] };
        for (name, mut v) in f.ch.into_iter().take(512) { v.resize(len, 0.0); s.push(name, v); } s.dedup();
        if f.audio { st.tape.retain(|t| s.get(&t.0).is_some()); for c in &s.ch { let k = match st.tape.iter().position(|t| t.0 == c.name) { Some(k) => k, None => { st.tape.push((c.name.clone(), VecDeque::new())); st.tape.len() - 1 } }; let q = &mut st.tape[k].1; q.extend(&c.v); let over = q.len().saturating_sub(RATE as usize / 4); q.drain(..over); } }
        st.last = Some(s);
    }
    // Sound is dealt out by the local clock; whatever has not arrived in time is silence.
    let o = match &st.last { Some(s) if s.sliced => Some(Signal { rate: RATE, sliced: true, ch: st.tape.iter_mut().map(|(name, q)| Chan { name: name.clone(), v: (0..n).map(|_| q.pop_front().unwrap_or(0.0)).collect() }).collect() }), s => s.clone() };
    cx.put(st); cx.info(format!("{count} connected")); ok(o.unwrap_or_else(|| Signal::new(fps(cx.e))))
}

const MAP: &str = "# source name low high start
# The source is a channel of the MIDI input, such as ch1c7 or ch1n60.
ch1c7 volume 0 1 0.5
ch1c10 pan -1 1 0
";

pub fn register(v: &mut Vec<OpDef>) {
    let d = "Devices";
    v.extend([
        def(S, "joystick", d, "Sticks and buttons of a game controller. Leave the device empty for the first one found.", joystick).always().tog("on", "Active", false).str("device", "Device", "").f("deadzone", "Dead zone", 0.08, 0.0, 0.5).str("flip", "Axes to invert", "axis1"),
        def(S, "midi_map", d, "Gives MIDI controllers names, ranges and starting values, listed in its text.", midi_map).ins(0, 1).text(MAP),
        def(S, "dmx_out", d, "Drives lights: each channel becomes a DMX slot, sent over the network by Art-Net or sACN. The address may be 'broadcast', or 'multicast' for sACN.", dmx_out).ins(1, 1).active().tog("on", "Active", false).menu("protocol", "Protocol", "art-net sacn").str("host", "Send to", "127.0.0.1").int("port", "Port (0 = standard)", 0, 0, 65535).int("universe", "Universe", 1, 0, 255).int("first", "First slot", 1, 1, 512).menu("range", "Input range", "0-1 0-255").f("rate", "Sends per second", 40.0, 1.0, 44.0).int("priority", "sACN priority", 100, 0, 200),
        def(S, "dmx_in", d, "Receives DMX slots from Art-Net or sACN.", dmx_in).always().tog("on", "Active", false).menu("protocol", "Protocol", "art-net sacn").listen().int("port", "Port (0 = standard)", 0, 0, 65535).int("universe", "Universe", 1, 0, 255).int("first", "First slot", 1, 1, 512).int("count", "Slots", 16, 1, 512).menu("range", "Output range", "0-1 0-255"),
        def(S, "pipe_out", d, "Sends a whole signal to a pipe input, in another copy of LoomenDesigner or on another machine.", pipe_out).ins(1, 1).active().tog("on", "Active", false).str("host", "Host", "127.0.0.1").int("port", "Port", 7100, 1, 65535),
        def(S, "pipe_in", d, "Receives signals sent by a pipe output, sound included.", pipe_in).active().tog("on", "Active", false).listen().int("port", "Port", 7100, 1, 65535),
    ]);
    audio_more::register(v); net_more::register(v); table_more::register(v);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NodeId, ROOT};
    pub fn eng() -> Engine { Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")) }
    pub fn add(e: &mut Engine, ty: &str, ins: &[NodeId]) -> NodeId { let i = e.g.create(ROOT, ty, None, [0.0; 2]).unwrap(); for (k, s) in ins.iter().enumerate() { e.g.connect(*s, 0, i, k).unwrap(); } i }
    pub fn setn(e: &mut Engine, i: NodeId, n: &str, v: f64) { assert!(e.g.get_mut(i).unwrap().set(n, Value::Num(v)), "no parameter {n}"); }
    pub fn txt(e: &mut Engine, i: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(i).unwrap().set(n, Value::Str(v.into())), "no parameter {n}"); }
    pub fn code(e: &mut Engine, i: NodeId, t: &str) { e.g.get_mut(i).unwrap().text = t.into(); }
    pub fn sig(e: &mut Engine, i: NodeId) -> Arc<Signal> { match e.output(i, 0) { Out::Signal(s) if e.error(i).is_none() => s, _ => panic!("{}: {:?}", e.g.path(i), e.error(i)) } }
    pub fn text(e: &mut Engine, i: NodeId) -> String { let o = e.output(i, 0); if let Some(x) = e.error(i) { return format!("ERR {x}"); } match o { Out::Data(t) => t.to_csv(), _ => "none".into() } }
    pub fn tick(e: &mut Engine) { e.step(1.0 / 60.0); e.finish(); }
    /// Step until `f` holds, for work that happens on other threads.
    pub fn until(e: &mut Engine, what: &str, mut f: impl FnMut(&mut Engine) -> bool) { let end = std::time::Instant::now() + std::time::Duration::from_secs(10); loop { tick(e); if f(e) { return; } assert!(std::time::Instant::now() < end, "timed out: {what}"); std::thread::sleep(std::time::Duration::from_millis(5)); } }
    /// A port no other test gets, below the range the system hands out by itself.
    pub fn free_port() -> f64 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        loop { let p = 20000 + (std::process::id() % 10000 * 37 + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) % 10000; if std::net::TcpListener::bind(("127.0.0.1", p as u16)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", p as u16)).is_ok() { return p as f64; } }
    }

    /// Everything registered from here cooks with its defaults, unwired and wired to awkward inputs.
    #[test] fn defaults_cook() {
        let mut e = eng(); let mut mine = vec![]; register(&mut mine); assert!(mine.len() > 40);
        let names: std::collections::HashSet<_> = crate::ops::all().iter().map(|d| d.ty).collect(); assert_eq!(names.len(), crate::ops::all().len(), "type names are unique");
        let audio = add(&mut e, "audio_osc", &[]); let one = add(&mut e, "lfo", &[]); let nan = add(&mut e, "constant_signal", &[]); setn(&mut e, nan, "value0", f64::NAN); let none = add(&mut e, "constant_signal", &[]); txt(&mut e, none, "name0", "");
        let (big, words, empty) = (add(&mut e, "table", &[]), add(&mut e, "text", &[]), add(&mut e, "table", &[])); code(&mut e, big, &"a,1\nb\n,,é\n".repeat(3000)); code(&mut e, words, "just <text> = [x"); code(&mut e, empty, "");
        let mut ids = vec![];
        for d in &mine {
            assert!(!d.help.is_empty()); ids.push(add(&mut e, d.ty, &[])); if d.max_in == 0 { continue; }
            let src: &[NodeId] = match d.in_family.unwrap_or(d.family) { S => &[audio, one, nan, none], D => &[big, words, empty], _ => &[] };
            for s in src { ids.push(add(&mut e, d.ty, &vec![*s; d.max_in.min(2)])); }
        }
        // Outputs hand their input on untouched, strange values included.
        let passes: Vec<NodeId> = ids.iter().copied().filter(|i| matches!(e.g.nodes[i].ty.ty, "dmx_out" | "pipe_out")).collect();
        for _ in 0..4 { e.step(1.0 / 60.0); for i in &ids { if let Out::Signal(s) = e.output(*i, 0) { assert!(s.ch.iter().all(|c| c.v.len() == s.len() && (passes.contains(i) || c.v.iter().all(|v| v.is_finite()))), "{}", e.g.path(*i)); } } e.finish(); }
    }
    #[test] fn joystick_events() {
        let mut p = Pad::default(); let ev = |v: i16, t: u8, n: u8| { let v = v.to_ne_bytes(); [0, 0, 0, 0, v[0], v[1], t, n] };
        for b in [ev(0, 0x81, 0), ev(1, 1, 3), ev(-32768, 2, 1), ev(16384, 0x82, 0), ev(1000, 2, 2), ev(5, 9, 9)] { p.event(&b); }
        let s = p.signal(60.0, 0.1, "axis1"); assert_eq!((s.val("button0"), s.val("button3"), s.val("axis1"), s.val("axis2")), (Some(0.0), Some(1.0), Some(1.0), Some(0.0))); assert!((s.val("axis0").unwrap() - 0.4445).abs() < 0.001); assert_eq!(s.ch.len(), 5);
        assert!(open_joystick("/dev/input/none").err().unwrap().contains("no device")); assert!(open_joystick("/etc/hostname").err().unwrap().contains("not a device"));
    }
    #[test] fn midi_mapping() {
        let mut e = eng(); let c = add(&mut e, "constant_signal", &[]); txt(&mut e, c, "name0", "ch1c7"); setn(&mut e, c, "value0", 0.5); let m = add(&mut e, "midi_map", &[c]); code(&mut e, m, "ch1c7 size 10 20\nch1c8, tilt, -1, 1, 0.25 # note");
        // A trailing comment is not a number, and only the first five words count.
        let s = sig(&mut e, m); assert_eq!((s.val("size"), s.val("tilt")), (Some(15.0), Some(0.25))); code(&mut e, m, "ch1c7"); e.tick += 1; e.output(m, 0); assert!(e.error(m).unwrap().contains("line 1"));
    }
    #[test] fn dmx_packets() {
        let a = artnet_packet(0x123, 7, &[1, 2, 3]); assert_eq!(&a[..18], b"Art-Net\0\x00\x50\x00\x0e\x07\x00\x23\x01\x00\x04"); assert_eq!(dmx_parse(&a), Some((0x123, &[1, 2, 3, 0][..])));
        let s = sacn_packet(300, 1, &[9; 16], 100, false, &[5; 512]); assert_eq!(s.len(), 638); assert_eq!((&s[16..18], &s[38..40], &s[115..117]), (&[0x72, 0x6e][..], &[0x72, 0x58][..], &[0x72, 0x0b][..])); assert_eq!(dmx_parse(&s), Some((300, &[5; 512][..])));
        assert_eq!(dmx_parse(&sacn_packet(1, 1, &[0; 16], 100, true, &[1])), None); for n in 0..s.len() { dmx_parse(&s[..n]); } for n in 0..a.len() { dmx_parse(&a[..n]); }
        for sacn in ["art-net", "sacn"] {
            let mut e = eng(); let p = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() as f64; let c = add(&mut e, "constant_signal", &[]); setn(&mut e, c, "value0", 0.2); let (o, i) = (add(&mut e, "dmx_out", &[c]), add(&mut e, "dmx_in", &[]));
            for k in [o, i] { txt(&mut e, k, "protocol", sacn); setn(&mut e, k, "port", p); setn(&mut e, k, "first", 5.0); setn(&mut e, k, "on", 1.0); } txt(&mut e, i, "range", "0-255");
            until(&mut e, sacn, |e| sig(e, i).val("d5") == Some(51.0)); assert_eq!(e.error(o), None);
        }
    }
    #[test] fn pipes() {
        let mut e = eng(); let p = free_port(); let (c, a) = (add(&mut e, "constant_signal", &[]), add(&mut e, "audio_osc", &[])); setn(&mut e, c, "value0", 0.75);
        let (o, i) = (add(&mut e, "pipe_out", &[c]), add(&mut e, "pipe_in", &[])); for k in [o, i] { setn(&mut e, k, "port", p); setn(&mut e, k, "on", 1.0); }
        until(&mut e, "control", |e| sig(e, i).val("chan1") == Some(0.75));
        e.g.connect(a, 0, o, 0).unwrap(); until(&mut e, "sound", |e| { let s = sig(e, i); s.sliced && s.len() == 800 && s.ch[0].v.iter().any(|x| x.abs() > 0.2) });
    }
}
