//! Data operators about events, files, tables and the program itself, and the serial port.
use super::*;
use crate::engine::Level;
use crate::graph::{NodeId, ROOT, fmt_num, glob_any};
use std::sync::Mutex;

fn grid(cx: &Cx, i: usize) -> Rows { cx.data(i).map_or(vec![], |t| t.grid()) }
fn keep(cx: &Cx) -> usize { cx.i("keep").clamp(1, 10_000) as usize }

// ---------- events ----------
/// Kind, channel, number and value of a MIDI message; None for clock ticks and system data.
fn midi_event(m: &[u8]) -> Option<(&'static str, u8, u8, f32)> {
    let (st, a, b) = (*m.first()?, m.get(1).copied().unwrap_or(0) & 127, m.get(2).copied().unwrap_or(0) & 127); let v = b as f32 / 127.0;
    let (k, n, v) = match st & 0xf0 { 0x80 => ("note_off", a, v), 0x90 if b == 0 => ("note_off", a, 0.0), 0x90 => ("note_on", a, v), 0xa0 => ("key_pressure", a, v), 0xb0 => ("control", a, v), 0xc0 => ("program", a, 0.0), 0xd0 => ("pressure", 0, a as f32 / 127.0), 0xe0 => ("bend", 0, ((b as i32) << 7 | a as i32) as f32 / 8192.0 - 1.0), _ => return None };
    Some((k, (st & 15) + 1, n, v))
}
struct MidiTap { _c: midir::MidiInputConnection<()>, q: Arc<Mutex<VecDeque<Vec<u8>>>>, name: String }
fn open_midi(pat: &str) -> Result<MidiTap, String> {
    let m = midir::MidiInput::new("loomendesigner").map_err(|e| format!("MIDI: {e}"))?; let ps = m.ports(); let names: Vec<String> = ps.iter().map(|p| m.port_name(p).unwrap_or_default()).collect(); let i = crate::io::pick(&names, pat)?;
    let q: Arc<Mutex<VecDeque<Vec<u8>>>> = Default::default(); let k = q.clone(); let c = m.connect(&ps[i], "events", move |_, b, _| if b.len() <= 3 && let Ok(mut k) = k.lock() && k.len() < 10_000 { k.push_back(b.to_vec()); }, ()).map_err(|e| format!("MIDI: {e}"))?;
    Ok(MidiTap { _c: c, q, name: names[i].clone() })
}
#[derive(Default)] struct Midi { k: Keep<MidiTap>, c: Calls, h: History, clear: Pulse }
fn midi_events(cx: &mut Cx) -> Res {
    const H: &str = "time type channel number value"; let n = keep(cx); let mut st: Box<Midi> = cx.take(); if st.clear.hit(cx.v("clear").num()) { st.h.clear(); }
    if !cx.b("on") { st.k.close(); let o = st.h.table(H, n); cx.put(st); return Ok(o); }
    let (d, now) = (cx.s("device"), cx.e.abs_time); let r = st.k.open(format!("k{d}"), now, || open_midi(&d)).map(|m| (m.q.lock().map(|mut q| q.drain(..).collect::<Vec<_>>()).unwrap_or_default(), m.name.clone())); let (ev, name) = match r { Ok(r) => r, Err(e) => { cx.put(st); return Err(e); } };
    st.c.begin(cx); for m in ev { let Some((k, c, i, v)) = midi_event(&m) else { continue }; st.c.call(cx, "received", &[crate::py::s(k), V::Int(c as i64), V::Int(i as i64), V::Num(v as f64)]); st.h.push(vec![format!("{now:.2}"), k.into(), c.to_string(), i.to_string(), fmt_num(v as f64)]); }
    let (o, e) = (st.h.table(H, n), st.c.error()); cx.put(st); cx.info(name); e?; Ok(o)
}
#[derive(Default)] struct Keys { down: std::collections::BTreeSet<String>, c: Calls, h: History, clear: Pulse }
fn keyboard_events(cx: &mut Cx) -> Res {
    let mut st: Box<Keys> = cx.take(); if st.clear.hit(cx.v("clear").num()) { st.h.clear(); } let (f, now) = (cx.s("keys"), cx.e.abs_time); st.c.begin(cx);
    let down: std::collections::BTreeSet<String> = cx.e.input.keys.iter().filter(|k| glob_any(&f, k)).cloned().collect(); let old = std::mem::replace(&mut st.down, down.clone());
    for (k, call, word) in old.difference(&down).map(|k| (k, "released", "up")).chain(down.difference(&old).map(|k| (k, "pressed", "down"))) { st.c.call(cx, call, &[crate::py::s(k)]); st.h.push(vec![format!("{now:.2}"), k.clone(), word.into()]); }
    let (o, e) = (st.h.table("time key state", keep(cx)), st.c.error()); cx.put(st); e?; Ok(o)
}
#[derive(Default)] struct Seen { seen: bool, ops: BTreeMap<NodeId, (String, Option<String>, Vec<Option<crate::graph::Wire>>)>, c: Calls }
fn on_operator(cx: &mut Cx) -> Res {
    let root = if cx.s("root").trim().is_empty() { cx.base() } else { cx.target("root").ok_or("no such component")? }; let (pat, deep, me) = (cx.s("pattern"), cx.b("recursive"), cx.id); let mut st: Box<Seen> = cx.take(); st.c.begin(cx);
    let mut now = BTreeMap::new(); let mut todo: Vec<NodeId> = cx.e.g.get(root).map_or(vec![], |n| n.children.clone());
    while let Some(i) = todo.pop() { let Some(n) = cx.e.g.get(i) else { continue }; if deep { todo.extend(&n.children); } if i != me && glob_any(&pat, &n.name) { now.insert(i, (n.name.clone(), cx.e.error(i).map(String::from), n.inputs.clone())); } }
    let old = std::mem::replace(&mut st.ops, now.clone()); let obj = |i: NodeId| V::Obj("op", i, "".into());
    if st.seen {
        for (i, o) in &old { if !now.contains_key(i) { st.c.call(cx, "removed", &[crate::py::s(&o.0)]); } }
        for (i, n) in &now { let Some(o) = old.get(i) else { st.c.call(cx, "created", &[obj(*i)]); continue }; if o.0 != n.0 { st.c.call(cx, "renamed", &[obj(*i), crate::py::s(&o.0)]); } if o.2 != n.2 { st.c.call(cx, "rewired", &[obj(*i)]); }
            if o.1 != n.1 { match &n.1 { Some(e) => st.c.call(cx, "failed", &[obj(*i), crate::py::s(e)]), None => st.c.call(cx, "recovered", &[obj(*i)]) }; } }
    }
    st.seen = true; let e = st.c.error(); cx.put(st); e?; Ok(Out::Data(Arc::new(Table::from_text(cx.node().text.clone()))))
}

// ---------- serial port ----------
#[cfg(target_os = "linux")]
mod port {
    use std::fs::File;
    use std::io::{ErrorKind, Read, Write};
    use std::os::fd::AsRawFd;
    pub const SPEEDS: [(&str, libc::speed_t); 11] = [("1200", libc::B1200), ("2400", libc::B2400), ("4800", libc::B4800), ("9600", libc::B9600), ("19200", libc::B19200), ("38400", libc::B38400), ("57600", libc::B57600), ("115200", libc::B115200), ("230400", libc::B230400), ("460800", libc::B460800), ("921600", libc::B921600)];
    pub struct Port { f: Option<File>, out: Vec<u8> }
    impl Port {
        /// Raw 8-bit mode, one stop bit, no parity, no flow control.
        pub fn open(path: &str, speed: &str) -> Result<Port, String> {
            let f = super::super::open_device(path, true)?; let fd = f.as_raw_fd(); let say = |w: &str| format!("{path}: {w}: {}", std::io::Error::last_os_error()); let b = SPEEDS.iter().find(|s| s.0 == speed).ok_or("unsupported speed")?.1;
            // SAFETY: `fd` is open for as long as `f` lives, and `t` is a plain C struct that tcgetattr fills in.
            unsafe { let mut t: libc::termios = std::mem::zeroed(); if libc::tcgetattr(fd, &mut t) != 0 { return Err(format!("{path} is not a serial port")); } libc::cfmakeraw(&mut t); t.c_cflag |= libc::CLOCAL | libc::CREAD; t.c_cflag &= !(libc::CSTOPB | libc::CRTSCTS); t.c_cc[libc::VMIN] = 1; t.c_cc[libc::VTIME] = 0; if libc::cfsetspeed(&mut t, b) != 0 || libc::tcsetattr(fd, libc::TCSANOW, &t) != 0 { return Err(say("cannot set the speed")); } libc::tcflush(fd, libc::TCIFLUSH); }
            Ok(Port { f: Some(f), out: vec![] })
        }
        /// Everything waiting, up to 64 KB at a time.
        pub fn read(&mut self) -> Result<Vec<u8>, String> {
            let mut o = vec![]; let mut b = [0u8; 4096]; let f = self.f.as_mut().ok_or("closed")?;
            // An idle port answers "would block"; an empty read means it was unplugged.
            while o.len() < 65536 { match f.read(&mut b) { Ok(0) if o.is_empty() => return Err("the serial port was unplugged".into()), Ok(0) => break, Ok(n) => o.extend(&b[..n]), Err(e) if e.kind() == ErrorKind::WouldBlock => break, Err(e) => return Err(format!("the serial port stopped: {e}")) } } Ok(o)
        }
        pub fn send(&mut self, b: &[u8]) -> Result<(), String> { if self.out.len() + b.len() > 1 << 20 { return Err("the serial port is too slow for this much text".into()); } self.out.extend(b); self.flush() }
        pub fn flush(&mut self) -> Result<(), String> { let f = self.f.as_mut().ok_or("closed")?; while !self.out.is_empty() { match f.write(&self.out) { Ok(0) => break, Ok(n) => { self.out.drain(..n); } Err(e) if e.kind() == ErrorKind::WouldBlock => break, Err(e) => return Err(format!("the serial port stopped: {e}")) } } Ok(()) }
    }
    /// Closing can wait for the last bytes to leave, so it happens on its own thread.
    impl Drop for Port { fn drop(&mut self) { let f = self.f.take(); let _ = std::thread::Builder::new().spawn(move || drop(f)); } }
}
#[cfg(not(target_os = "linux"))]
mod port {
    pub const SPEEDS: [(&str, u32); 4] = [("9600", 0), ("19200", 0), ("57600", 0), ("115200", 0)];
    pub struct Port;
    impl Port { pub fn open(_: &str, _: &str) -> Result<Port, String> { Err("serial ports are only supported on Linux".into()) } pub fn read(&mut self) -> Result<Vec<u8>, String> { Ok(vec![]) } pub fn send(&mut self, _: &[u8]) -> Result<(), String> { Ok(()) } pub fn flush(&mut self) -> Result<(), String> { Ok(()) } }
}
#[derive(Default)] struct Serial { k: Keep<port::Port>, part: Vec<u8>, c: Calls, h: History, send: Pulse, clear: Pulse, last: Option<u64> }
fn serial(cx: &mut Cx) -> Res {
    const H: &str = "time message"; let n = keep(cx); let mut st: Box<Serial> = cx.take(); let fire = st.send.hit(cx.v("send").num()); if st.clear.hit(cx.v("clear").num()) { st.h.clear(); }
    let body = cx.data(0).map(|t| t.to_text()); let hash = body.as_ref().map(crate::gpu::hash); let changed = cx.b("auto") && hash.is_some() && st.last.is_some_and(|l| Some(l) != hash); st.last = hash.or(st.last);
    if !cx.b("on") || cx.e.offline { st.k.close(); st.part.clear(); let o = st.h.table(H, n); cx.put(st); return Ok(o); }
    let (p, sp, format, now) = (cx.s("port").trim().to_string(), cx.m("speed").to_string(), cx.m("format").to_string(), cx.e.abs_time); if p.is_empty() { st.k.close(); cx.put(st); return Err("enter the port, for example /dev/ttyUSB0 (the devices operator lists them)".into()); }
    let encode = |t: &str| match format.as_str() { "bytes" => super::net_more::from_hex(t), "lines" => Ok(format!("{}\n", t.trim_end_matches('\n')).into_bytes()), _ => Ok(t.as_bytes().to_vec()) };
    let got = st.k.open(format!("{p}|{sp}"), now, || port::Port::open(&p, &sp)).map(|d| d.flush().and_then(|_| d.read())); let mut problem = None;
    let got = match got { Ok(Ok(b)) => b, Ok(Err(e)) => { st.k.lost(e.clone(), now); st.part.clear(); cx.put(st); return Err(e); } Err(e) => { cx.put(st); return Err(e); } };
    let mut msgs: Vec<String> = vec![]; match format.as_str() { "bytes" => if !got.is_empty() { msgs.push(super::net_more::to_hex(&got)); }, "text" => if !got.is_empty() { msgs.push(String::from_utf8_lossy(&got).into_owned()); },
        _ => { st.part.extend(got); while let Some(k) = st.part.iter().position(|b| *b == b'\n') { let l: Vec<u8> = st.part.drain(..=k).collect(); msgs.push(String::from_utf8_lossy(&l).trim_end_matches(['\r', '\n']).to_string()); } if st.part.len() > 65536 { st.part.clear(); problem = Some("no line ends arrive; choose another message format or speed".to_string()); } } }
    st.c.begin(cx); let mut out = vec![]; for m in msgs { if let Some(v) = st.c.call(cx, "received", &[crate::py::s(&m)]) { out.push(show(cx, &v)); } st.h.push(vec![format!("{now:.2}"), m]); } if (fire || changed) && let Some(b) = body { out.push(b); }
    for t in out { if let Err(e) = encode(&t).and_then(|b| st.k.d.as_mut().map_or(Ok(()), |d| d.send(&b))) { problem = Some(e); } }
    let (o, e) = (st.h.table(H, n), st.c.error()); cx.put(st); cx.info(format!("{p} open")); if let Some(p) = problem { return Err(p); } e?; Ok(o)
}

// ---------- tables ----------
#[derive(Default)] struct Fifo { h: History, last: Option<Arc<Table>>, clear: Pulse, add: Pulse, head: Vec<String> }
fn fifo(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let mut st: Box<Fifo> = cx.take(); if st.clear.hit(cx.v("clear").num()) { st.h.clear(); } let (hd, stamp, now) = (cx.b("header"), cx.b("time"), cx.e.abs_time);
    let new = st.last.as_ref().is_none_or(|o| !Arc::ptr_eq(o, &t) && **o != *t); let add = st.add.hit(cx.v("add").num()); let mut g = t.grid(); if hd && !g.is_empty() { st.head = g.remove(0); } else { st.head.clear(); }
    if (new && cx.b("auto")) || add { let g: Rows = if cx.m("take") == "last-row" { g.pop().into_iter().collect() } else { g }; for mut r in g { if stamp { r.insert(0, format!("{now:.2}")); } st.h.push(r); } } st.last = Some(t);
    while st.h.rows.len() > keep(cx) { st.h.pop(); } let mut o: Rows = st.h.rows.iter().cloned().collect(); if hd { let mut h = st.head.clone(); if stamp { h.insert(0, "time".into()); } o.insert(0, h); } cx.put(st); table(o)
}
fn column(g: &Rows, c: &str, header: bool) -> Result<usize, String> {
    let c = c.trim(); if header && let Some(i) = g.first().and_then(|r| r.iter().position(|h| h == c)) { return Ok(i); } let n = g.iter().map(|r| r.len()).max().unwrap_or(0); match c.parse::<usize>() { Ok(i) if i < n || g.is_empty() => Ok(i), Ok(i) => Err(format!("column {i} is out of range")), Err(_) => Err(format!("no column '{c}'")) }
}
fn lookup(cx: &mut Cx) -> Res {
    let (a, b) = (grid(cx, 0), grid(cx, 1)); let hd = cx.b("header"); if a.is_empty() { return table(a); } let (ka, kb) = (column(&a, &cx.s("key"), hd)?, column(&b, &cx.s("match"), hd)?); let (pat, none) = (cx.s("columns"), cx.s("missing"));
    let w = b.iter().map(|r| r.len()).max().unwrap_or(0); let name = |i: usize| if hd { b.first().and_then(|r| r.get(i)).cloned().unwrap_or_default() } else { i.to_string() }; let cols: Vec<usize> = (0..w).filter(|i| *i != kb && glob_any(&pat, &name(*i))).collect(); let wa = a.iter().map(|r| r.len()).max().unwrap_or(0);
    // The first matching row counts.
    let mut ix: HashMap<&str, usize> = HashMap::new(); for (i, r) in b.iter().enumerate().skip(hd as usize) { if let Some(k) = r.get(kb) { ix.entry(k).or_insert(i); } }
    table(a.iter().enumerate().map(|(i, r)| { let mut o = r.clone(); o.resize(wa, String::new()); let m = if hd && i == 0 { Some(0) } else { r.get(ka).and_then(|k| ix.get(k.as_str()).copied()) }; o.extend(cols.iter().map(|c| m.map_or(none.clone(), |m| b[m].get(*c).cloned().unwrap_or_default()))); o }).collect())
}
fn indices(cx: &mut Cx) -> Res {
    let (a, b, s, d, pre, post) = (cx.v("start").num(), cx.v("end").num(), cx.v("step").num().abs(), cx.i("decimals").clamp(0, 12) as usize, cx.s("before"), cx.s("after")); if s <= 0.0 || !(a.is_finite() && b.is_finite() && s.is_finite()) { return Err("the step must be more than 0".into()); }
    let n = ((b - a).abs() / s + 1e-6).floor(); if n >= 100_000.0 { return Err("too many rows (100000 at most)".into()); } let s = if b < a { -s } else { s };
    let mut o = vec![head("text value fraction")]; for i in 0..=n as usize { let v = a + s * i as f64; let v = if v.abs() < s.abs() * 1e-9 { 0.0 } else { v }; o.push(vec![format!("{pre}{v:.d$}{post}"), fmt_num(v), fmt_num(if n > 0.0 { i as f64 / n } else { 0.0 })]); } table(o)
}

// ---------- parsing ----------
#[derive(Debug, Default)] struct Element { name: String, attrs: Vec<(String, String)>, text: String, parent: usize, path: String }
/// Named and numbered characters. Documents cannot define their own, which also rules out expansion tricks.
fn entities(s: &str) -> String {
    let mut o = String::with_capacity(s.len()); let mut r = s;
    while let Some(k) = r.find('&') { o.push_str(&r[..k]); r = &r[k..]; let c = r[1..].find(';').filter(|e| *e <= 10).and_then(|e| { let n = &r[1..1 + e]; let c = match n { "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', _ => { let d = n.strip_prefix('#')?; char::from_u32(match d.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16).ok()?, None => d.parse().ok()? })? } }; Some((c, e + 2)) }); match c { Some((c, n)) => { o.push(c); r = &r[n..]; } None => { o.push('&'); r = &r[1..]; } } } o.push_str(r); o
}
/// Elements in document order; the first is an unnamed root.
fn parse_xml(s: &str) -> Result<Vec<Element>, String> {
    let mut v = vec![Element::default()]; let mut at = 0usize; let mut depth = 0; let mut p = 0; let line = |p: usize| s[..p].matches('\n').count() + 1; let past = |p: usize, end: &str, what: &str| s[p..].find(end).map(|k| p + k + end.len()).ok_or_else(|| format!("line {}: {what} is never closed", line(p)));
    while p < s.len() {
        let r = &s[p..]; let Some(k) = r.find('<') else { v[at].text.push_str(&entities(r)); break }; if k > 0 { v[at].text.push_str(&entities(&r[..k])); p += k; } let r = &s[p..];
        if r.starts_with("<!--") { p = past(p + 4, "-->", "a comment")?; } else if r.starts_with("<![CDATA[") { let e = past(p, "]]>", "CDATA")?; v[at].text.push_str(&s[p + 9..e - 3]); p = e; } else if r.starts_with("<?") { p = past(p, "?>", "an instruction")?; }
        else if r.starts_with("<!") { let mut d = 0i32; let k = r.find(|c| { match c { '[' => d += 1, ']' => d -= 1, _ => {} } c == '>' && d <= 0 }).ok_or("the document type is never closed")?; p += k + 1; }
        else if r.starts_with("</") { let e = past(p, ">", "a tag")?; let n = s[p + 2..e - 1].trim(); if at == 0 || v[at].name != n { return Err(format!("line {}: </{}> closes nothing that is open", line(p), cut(n, 60))); } at = v[at].parent; depth -= 1; p = e; }
        else {
            // The tag ends at the first '>' outside quotes.
            let mut q = None; let k = r.find(|c| { match (q, c) { (None, '"' | '\'') => q = Some(c), (Some(a), b) if a == b => q = None, _ => {} } c == '>' && q.is_none() }).ok_or_else(|| format!("line {}: a tag is never closed", line(p)))?;
            let mut b = &r[1..k]; let single = b.ends_with('/'); if single { b = &b[..b.len() - 1]; } let n = b.find(char::is_whitespace).unwrap_or(b.len()); let name = &b[..n]; if name.is_empty() { return Err(format!("line {}: a tag has no name", line(p))); } let mut attrs = vec![]; let mut a = b[n..].trim_start();
            while !a.is_empty() { let bad = || format!("line {}: attributes look like name=\"value\"", line(p)); let e = a.find('=').ok_or_else(bad)?; let key = a[..e].trim(); let val = a[e + 1..].trim_start(); let quote = val.chars().next().filter(|c| matches!(c, '"' | '\'')).ok_or_else(bad)?; let end = val[1..].find(quote).ok_or_else(bad)?; if key.is_empty() || key.contains(char::is_whitespace) { return Err(bad()); } attrs.push((key.to_string(), entities(&val[1..1 + end]))); a = val[end + 2..].trim_start(); }
            let path = if v[at].path.is_empty() { name.to_string() } else { format!("{}/{name}", v[at].path) }; v.push(Element { name: name.into(), attrs, text: String::new(), parent: at, path }); if v.len() > 100_000 { return Err("too many elements (100000 at most)".into()); } if !single { at = v.len() - 1; depth += 1; if depth > 200 { return Err("elements are nested too deeply".into()); } } p += k + 1;
        }
    }
    if at != 0 { return Err(format!("<{}> is never closed", v[at].name)); } if v.len() == 1 { return Err("there are no XML elements in this text".into()); } Ok(v)
}
/// Without a path: every element. With one: a row per matching element, its attributes and children as columns.
fn xml_rows(s: &str, path: &str) -> Result<Rows, String> {
    let v = parse_xml(s)?; let path = path.trim().trim_matches('/'); let tidy = |t: &str| t.trim().to_string();
    if path.is_empty() { let mut o = vec![head("path text attributes")]; o.extend(v[1..].iter().map(|e| vec![e.path.clone(), tidy(&e.text), e.attrs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")])); return Ok(o); }
    let mut names: Vec<String> = vec![]; let mut rows: Vec<HashMap<usize, String>> = vec![]; let mut row_of = HashMap::new(); let mut put = |rows: &mut Vec<HashMap<usize, String>>, r: usize, n: String, t: String| { let c = names.iter().position(|x| *x == n).unwrap_or_else(|| { names.push(n); names.len() - 1 }); rows[r].entry(c).or_insert(t); if names.len() > 1000 { Err("too many columns (1000 at most)".to_string()) } else { Ok(()) } };
    for (i, e) in v.iter().enumerate().skip(1) {
        if let Some(r) = row_of.get(&e.parent) { put(&mut rows, *r, e.name.clone(), tidy(&e.text))?; }
        if e.path == path || e.name == path { let r = rows.len(); rows.push(HashMap::new()); row_of.insert(i, r); for (k, t) in &e.attrs { put(&mut rows, r, k.clone(), t.clone())?; } let t = tidy(&e.text); if !t.is_empty() { put(&mut rows, r, "text".into(), t)?; } }
    }
    if rows.is_empty() { return Err(format!("no element '{path}'")); } if rows.len() * names.len() > 2_000_000 { return Err("the result is too large".into()); }
    let mut o = vec![names.clone()]; o.extend(rows.into_iter().map(|mut r| (0..names.len()).map(|c| r.remove(&c).unwrap_or_default()).collect())); Ok(o)
}
fn xml(cx: &mut Cx) -> Res { let t = cx.data(0).cloned().ok_or("connect data")?; table(xml_rows(&t.to_text(), &cx.s("path"))?) }
fn ini_rows(s: &str) -> Rows {
    let mut o = vec![head("section name value")]; let mut sec = String::new();
    for l in s.lines() { let l = l.trim(); if l.is_empty() || l.starts_with(['#', ';']) { continue; } if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) { sec = n.trim().into(); continue; }
        let (k, v) = match l.find(['=', ':']) { Some(i) => (l[..i].trim(), l[i + 1..].trim()), None => (l, "") }; let v = ['"', '\''].iter().find_map(|q| v.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(v); o.push(vec![sec.clone(), k.into(), v.into()]); } o
}
fn ini(cx: &mut Cx) -> Res { let t = cx.data(0).cloned().ok_or("connect data")?; let f = cx.s("section"); let mut r = ini_rows(&t.to_text()); let mut i = 0; r.retain(|r| { i += 1; i == 1 || f.trim() == "*" || glob_any(&f, &r[0]) }); table(r) }

// ---------- the program ----------
fn log(cx: &mut Cx) -> Res {
    let (all, f, n) = (cx.m("show") == "everything", cx.s("contains").to_lowercase(), keep(cx)); let mut st: Box<(Pulse, Option<(usize, u64)>)> = cx.take(); let l = &cx.e.log;
    // "Clear" hides what is there now. The log is trimmed from the front, which can only bring the mark closer.
    if st.0.hit(cx.v("clear").num()) { st.1 = l.last().map(|x| (l.len(), crate::gpu::hash(&x.1))); } let from = match st.1 { Some((k, h)) if l.get(k - 1).is_some_and(|x| crate::gpu::hash(&x.1) == h) => k, Some((_, h)) => l.iter().rposition(|x| crate::gpu::hash(&x.1) == h).map_or(0, |k| k + 1), None => 0 };
    let mut o: Rows = l[from..].iter().rev().filter(|x| (all || x.0 == Level::Error) && (f.is_empty() || x.1.to_lowercase().contains(&f))).take(n).map(|x| vec![if x.0 == Level::Error { "error" } else { "info" }.into(), x.1.clone()]).collect(); o.push(head("level message")); o.reverse(); cx.put(st); table(o)
}
fn storage(cx: &mut Cx) -> Res {
    let t = cx.target("op").ok_or("choose an operator")?; let mut v: Vec<(String, V)> = cx.e.storage.iter().filter(|(k, _)| k.0 == t).map(|(k, v)| (k.1.clone(), v.clone())).collect(); v.sort_by(|a, b| a.0.cmp(&b.0)); let mut o = vec![head("name type value")];
    for (n, v) in v { let k = match &v { V::None => "none", V::Bool(_) => "true or false", V::Int(_) => "whole number", V::Num(_) => "number", V::Str(_) => "text", V::List(_) => "list", V::Tuple(_) => "tuple", V::Dict(_) => "dictionary", _ => "object" }; let s = show(cx, &v); o.push(vec![n, k.into(), cut(&s, 10_000).into()]); } table(o)
}
fn parameters(cx: &mut Cx) -> Res {
    let t = cx.target("op").ok_or("choose an operator")?; if t == cx.id { return Err("choose another operator".into()); } let (pat, only) = (cx.s("names"), cx.b("changed")); let mut o = vec![head("name label value expression default page")]; let n = cx.e.g.get(t).map_or(0, |n| n.params.len());
    for i in 0..n { let v = cx.e.param(t, i); let Some(p) = cx.e.g.get(t).and_then(|n| n.params.get(i)) else { continue }; if !glob_any(&pat, &p.def.name) || (only && p.expr.is_none() && p.value == p.def.default) { continue; }
        // A password is shown to nobody who only looks at a table.
        let v = if p.def.name == "password" { "***".into() } else { v.map_or_else(|e| format!("error: {e}"), |v| v.text()) }; o.push(vec![p.def.name.clone(), p.def.label.clone(), v, p.expr.clone().unwrap_or_default(), p.def.default.text(), p.def.page.clone()]); } table(o)
}
#[derive(Default)] struct Perf { h: History, due: f32, frames: u32, time: f32, worst: f32, cooks: HashMap<NodeId, u64>, clear: Pulse }
fn performance(cx: &mut Cx) -> Res {
    const H: &str = "time frame fps slowest_frame_ms cooks operators errors slowest slowest_ms"; let mut st: Box<Perf> = cx.take(); if st.clear.hit(cx.v("clear").num()) { st.h.clear(); } let dt = cx.e.dt; st.frames += 1; st.time += dt; st.worst = st.worst.max(dt); st.due -= dt;
    if st.due <= 0.0 && cx.b("record") {
        let e = &*cx.e; let cooks: u64 = e.rt.iter().map(|(i, r)| r.cooks - st.cooks.get(i).copied().unwrap_or(0).min(r.cooks)).sum(); st.cooks = e.rt.iter().map(|(i, r)| (*i, r.cooks)).collect(); let slow = e.rt.iter().filter(|(i, _)| **i != cx.id && **i != ROOT).max_by(|a, b| a.1.ms.total_cmp(&b.1.ms));
        let r = vec![format!("{:.2}", e.abs_time), e.abs_frame.to_string(), format!("{:.1}", st.frames as f32 / st.time.max(1e-6)), format!("{:.2}", st.worst * 1000.0), format!("{:.1}", cooks as f32 / st.frames as f32), (e.g.nodes.len() - 1).to_string(), e.rt.values().filter(|r| r.err.is_some()).count().to_string(), slow.map_or(String::new(), |s| e.g.path(*s.0)), slow.map_or("0".into(), |s| format!("{:.3}", s.1.ms))];
        st.h.push(r); st.due = cx.f("interval").max(0.0); st.frames = 0; st.time = 0.0; st.worst = 0.0;
    }
    let o = st.h.table(H, keep(cx)); cx.put(st); Ok(o)
}

// ---------- facts gathered in the background ----------
type Answer = Arc<Mutex<Option<Result<Rows, String>>>>;
/// Runs `f` on a thread when the question changes; until it is done there is no answer.
#[derive(Default)] struct Ask { key: String, a: Answer }
impl Ask { fn get(&mut self, key: String, f: impl FnOnce() -> Result<Rows, String> + Send + 'static) -> Option<Result<Rows, String>> { if self.key != key { self.key = key; self.a = Default::default(); let a = self.a.clone(); std::thread::spawn(move || { let r = f(); if let Ok(mut a) = a.lock() { *a = Some(r); } }); } self.a.lock().ok()?.clone() } }
fn probe(p: &std::path::Path) -> Result<Rows, String> {
    if !p.is_file() { return Err("file not found".into()); } let o = std::process::Command::new("ffprobe").args(["-v", "error", "-show_format", "-show_streams", "-of", "json"]).arg(crate::io::src(p)).stdin(std::process::Stdio::null()).output().map_err(|e| crate::io::missing(e, "ffprobe"))?; if !o.status.success() { return Err(String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("cannot read this file").to_string()); }
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?; let mut r = vec![head("part name value")];
    fn add(r: &mut Rows, part: &str, pre: &str, v: &serde_json::Value, depth: u32) { let Some(o) = v.as_object() else { return }; for (k, v) in o { if r.len() > 5000 { return; } let n = format!("{pre}{k}"); match v { serde_json::Value::Object(_) if depth < 4 => add(r, part, &format!("{n}."), v, depth + 1), serde_json::Value::String(s) => if n != "filename" { r.push(vec![part.into(), n, s.clone()]) }, v => r.push(vec![part.into(), n, v.to_string()]) } } }
    add(&mut r, "file", "", &j["format"], 0); for (i, s) in j["streams"].as_array().into_iter().flatten().enumerate() { add(&mut r, &format!("{} {i}", s["codec_type"].as_str().unwrap_or("stream")), "", s, 0); } Ok(r)
}
fn media_info(cx: &mut Cx) -> Res {
    let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a media file".into()); } let f = cx.e.file(&p); let pat = cx.s("names"); let mut st: Box<Ask> = cx.take(); let key = format!("{}|{}", f.display(), cx.f("reload")); let r = st.get(key, move || probe(&f)); cx.put(st);
    match r { None => table(vec![head("part name value")]), Some(Err(e)) => Err(format!("{p}: {e}")), Some(Ok(mut r)) => { let mut i = 0; r.retain(|r| { i += 1; i == 1 || glob_any(&pat, &r[1]) }); table(r) } }
}
fn list_dir(d: &str) -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default(); v.sort_by_key(|n| crate::graph::nat_key(n)); v }
fn read_line(p: String) -> String { std::fs::read_to_string(p).ok().and_then(|s| s.lines().next().map(|l| l.trim().to_string())).unwrap_or_default() }
fn list_devices(kind: &str) -> Result<Rows, String> {
    use cpal::traits::{DeviceTrait, HostTrait}; let mut r = vec![head("name device details")]; let mut add = |n: String, d: String, x: String| r.push(vec![n, d, x]); let label = |d: &cpal::Device| d.description().map(|d| d.name().to_string()).unwrap_or_default();
    match kind {
        "cameras" => for n in list_dir("/sys/class/video4linux") { add(read_line(format!("/sys/class/video4linux/{n}/name")), format!("/dev/{n}"), String::new()); },
        "monitors" => for n in list_dir("/sys/class/drm") { let p = format!("/sys/class/drm/{n}"); if read_line(format!("{p}/status")) != "connected" { continue; } let out = n.split_once('-').map_or(n.as_str(), |x| x.1).to_string(); add(out, n, format!("{}{}", read_line(format!("{p}/modes")), if read_line(format!("{p}/enabled")) == "enabled" { "" } else { " (off)" })); },
        "joysticks" => for n in list_dir("/dev/input").into_iter().filter(|n| n.strip_prefix("js").is_some_and(|d| d.parse::<u32>().is_ok())) { add(joystick_name(&n), format!("/dev/input/{n}"), String::new()); },
        // Built-in ports are always listed by the system, wired or not; those that plug in are named differently.
        "serial" => for n in list_dir("/dev").into_iter().filter(|n| ["ttyUSB", "ttyACM", "ttyAMA", "rfcomm"].iter().any(|p| n.starts_with(p))) { let who = list_dir("/dev/serial/by-id").into_iter().find(|l| std::fs::read_link(format!("/dev/serial/by-id/{l}")).is_ok_and(|t| t.file_name().is_some_and(|f| f.to_string_lossy() == n))).unwrap_or_default(); add(if who.is_empty() { n.clone() } else { who }, format!("/dev/{n}"), String::new()); },
        "midi-inputs" => { let m = midir::MidiInput::new("loomendesigner").map_err(|e| format!("MIDI: {e}"))?; for p in m.ports() { add(m.port_name(&p).unwrap_or_default(), p.id(), String::new()); } }
        "midi-outputs" => { let m = midir::MidiOutput::new("loomendesigner").map_err(|e| format!("MIDI: {e}"))?; for p in m.ports() { add(m.port_name(&p).unwrap_or_default(), p.id(), String::new()); } }
        k => { let h = cpal::default_host(); let input = k == "audio-inputs"; let main = if input { h.default_input_device() } else { h.default_output_device() }.map(|d| label(&d)); let all: Vec<cpal::Device> = if input { h.input_devices().map_err(|e| e.to_string())?.collect() } else { h.output_devices().map_err(|e| e.to_string())?.collect() }; for d in all { let n = label(&d); let x = if Some(&n) == main.as_ref() { "default" } else { "" }; add(n, String::new(), x.into()); } }
    }
    Ok(r)
}
fn devices(cx: &mut Cx) -> Res { let k = cx.m("list").to_string(); let mut st: Box<Ask> = cx.take(); let r = st.get(format!("{k}|{}", cx.f("refresh")), move || list_devices(&k)); cx.put(st); table(r.unwrap_or_else(|| Ok(vec![head("name device details")]))?) }

const MIDI: &str = "# Optional: runs for every MIDI message.
# kind is note_on, note_off, control, program, bend, pressure or key_pressure.

def received(kind, channel, number, value):
    pass
";
const KEYS: &str = "# Runs when keys go down and up.

def pressed(key):
    print(key, 'down')

def released(key):
    pass
";
const OPS: &str = "# Reacts to changes in the network.

def created(node):
    print(node.name, 'was created')

def removed(name):
    pass

def renamed(node, old):
    pass

def rewired(node):
    pass

def failed(node, message):
    print(node.path, message)

def recovered(node):
    pass
";
const SERIAL: &str = "# Optional: runs for every message. Whatever it returns is sent back.

def received(text):
    pass
";
pub fn register(v: &mut Vec<OpDef>) {
    let (n, e, f, i, s) = ("Network", "Edit", "Files", "Information", "Scripts"); let o = |ty, g, help, f: CookFn| def(D, ty, g, help, f); let kept = |d: OpDef, l: &str, k: i32| d.int("keep", l, k, 1, 1000).pulse("clear", "Clear");
    let speeds = std::iter::once("9600").chain(port::SPEEDS.iter().map(|s| s.0).filter(|s| *s != "9600")).collect::<Vec<_>>().join(" ");
    v.extend([
        kept(o("midi_events", s, "Lists MIDI messages in the order they arrive and runs a script for each.", midi_events).active().text(MIDI).tog("on", "Active", false).str("device", "Device contains", ""), "Messages kept", 50),
        kept(o("keyboard_events", s, "Lists keys as they go down and up and runs a script for each.", keyboard_events).active().text(KEYS).str("keys", "Keys", "*"), "Events kept", 20),
        o("on_operator", s, "Runs a script when operators are created, removed, renamed, rewired, or start and stop failing.", on_operator).active().no_follow().text(OPS).op("root", "Inside (empty = here)").str("pattern", "Names", "*").tog("recursive", "Include nested", false),
        kept(o("serial", n, "Talks to an Arduino or another device on a serial port.", serial).ins(0, 1).active().text(SERIAL).tog("on", "Active", false).str("port", "Port", "").menu("speed", "Speed", &speeds).menu("format", "Messages are", "lines text bytes").pulse("send", "Send input now").tog("auto", "Send input on change", false), "Messages kept", 50),
        kept(o("fifo", e, "Collects rows over time and keeps the newest.", fifo).ins(1, 1).active().tog("auto", "Add when the input changes", true).menu("take", "Add", "all-rows last-row").tog("header", "First row is a header", false).tog("time", "Add the time", false).pulse("add", "Add now"), "Rows kept", 100),
        o("lookup_data", e, "Finds each row of input 1 in the table on input 2 and adds the columns found there.", lookup).ins(2, 2).str("key", "Column to look up", "0").str("match", "Column to search", "0").str("columns", "Columns to add", "*").str("missing", "When not found", "").tog("header", "First row is a header", true),
        o("indices", "Create", "Evenly spaced numbers as text, for the labels of an axis.", indices).f("start", "From", 0.0, -100.0, 100.0).f("end", "To", 10.0, -100.0, 100.0).f("step", "Step", 1.0, 0.01, 10.0).int("decimals", "Decimals", 0, 0, 6).str("before", "Text before", "").str("after", "Text after", ""),
        o("xml_to_data", e, "Reads XML. Give the name or path of an element, such as channel/item, to get one row for each.", xml).ins(1, 1).str("path", "Element", ""),
        o("ini_to_data", e, "Reads settings files: [sections] with name = value lines.", ini).ins(1, 1).str("section", "Sections", "*"),
        kept(o("log_data", i, "The program's messages and errors, newest last.", log).always().menu("show", "Show", "errors everything").str("contains", "Containing", ""), "Lines", 50),
        o("storage_data", i, "What scripts have stored in an operator with store().", storage).always().no_follow().op("op", "Operator"),
        o("parameters", i, "Lists the parameters of an operator: values, expressions and defaults.", parameters).always().no_follow().op("op", "Operator").str("names", "Names", "*").tog("changed", "Only changed ones", false),
        kept(o("performance", i, "A running record of speed: frame rate, cooks per frame, errors and the slowest operator, its inputs included.", performance).active().tog("record", "Record", true).f("interval", "Every (seconds)", 1.0, 0.0, 10.0), "Rows kept", 60),
        o("media_info", f, "Facts about a video, sound or image file: size, length, codecs, tags.", media_info).always().file("file", "File").str("names", "Names", "*").pulse("reload", "Reload"),
        o("devices", i, "Lists the devices of this computer.", devices).always().menu("list", "List", "cameras audio-inputs audio-outputs midi-inputs midi-outputs serial joysticks monitors").pulse("refresh", "Refresh"),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::*;
    fn rows(r: Rows) -> String { r.iter().map(|r| r.join(",")).collect::<Vec<_>>().join(";") }
    fn said(e: &mut Engine) -> String { tick(e); let v: Vec<String> = e.log.drain(..).map(|l| l.1).collect(); v.join("|") }

    #[test] fn midi() { assert_eq!(midi_event(&[0x91, 60, 127]), Some(("note_on", 2, 60, 1.0))); assert_eq!(midi_event(&[0x90, 60, 0]), Some(("note_off", 1, 60, 0.0))); assert_eq!(midi_event(&[0xe0, 0, 64]), Some(("bend", 1, 0, 0.0))); assert_eq!(midi_event(&[0xc3, 5]), Some(("program", 4, 5, 0.0))); assert_eq!(midi_event(&[0xf8]), None); assert_eq!(midi_event(&[]), None); }
    #[test] fn keys_and_operators() {
        let mut e = eng(); let k = add(&mut e, "keyboard_events", &[]); code(&mut e, k, "def pressed(key):\n    print('+' + key)\ndef released(key):\n    print('-' + key)"); assert_eq!(said(&mut e), ""); e.input.keys = ["a", "shift"].map(String::from).into(); assert_eq!(said(&mut e), "+a|+shift"); e.input.keys.remove("a"); assert_eq!(said(&mut e), "-a"); assert_eq!(said(&mut e), ""); let t = text(&mut e, k); assert!(t.ends_with("a,up"), "{t}");
        let o = add(&mut e, "on_operator", &[]); code(&mut e, o, "def created(n):\n    print('new', n.name)\ndef removed(n):\n    print('gone', n)\ndef renamed(n, old):\n    print(old, 'to', n.name)\ndef rewired(n):\n    print('wire', n.name)\ndef failed(n, m):\n    print('bad', n.name)\ndef recovered(n):\n    print('good', n.name)"); assert_eq!(said(&mut e), "");
        let (l, m) = (add(&mut e, "lfo", &[]), add(&mut e, "math_signal", &[])); assert_eq!(said(&mut e), "new lfo1|new math_signal1"); e.output(m, 0); assert_eq!(said(&mut e), "bad math_signal1"); e.g.connect(l, 0, m, 0).unwrap(); e.g.rename(l, "wave"); assert_eq!(said(&mut e), "lfo1 to wave|wire math_signal1"); e.output(m, 0); assert_eq!(said(&mut e), "good math_signal1"); e.g.delete(l); assert_eq!(said(&mut e), "gone wave|wire math_signal1"); assert_eq!(e.error(o), None);
    }
    #[test] fn table_tools() {
        let mut e = eng(); let (a, b) = (add(&mut e, "table", &[]), add(&mut e, "table", &[])); code(&mut e, a, "who,n\nann,2\nbob,9\ncy,1"); code(&mut e, b, "id,size,color\n1,S,red\n2,M,blue\n2,X,x"); let l = add(&mut e, "lookup_data", &[a, b]); txt(&mut e, l, "key", "n"); txt(&mut e, l, "match", "id"); txt(&mut e, l, "missing", "?"); assert_eq!(text(&mut e, l), "who,n,size,color\nann,2,M,blue\nbob,9,?,?\ncy,1,S,red"); txt(&mut e, l, "columns", "col*"); tick(&mut e); assert!(text(&mut e, l).starts_with("who,n,color\n")); txt(&mut e, l, "key", "zz"); tick(&mut e); assert!(text(&mut e, l).contains("no column 'zz'"));
        let i = add(&mut e, "indices", &[]); for (n, v) in [("start", 1.0), ("end", 0.0), ("step", 0.25), ("decimals", 2.0)] { setn(&mut e, i, n, v); } txt(&mut e, i, "after", "s"); assert_eq!(text(&mut e, i), "text,value,fraction\n1.00s,1,0\n0.75s,0.75,0.25\n0.50s,0.5,0.5\n0.25s,0.25,0.75\n0.00s,0,1"); setn(&mut e, i, "step", 1e-9); tick(&mut e); assert!(text(&mut e, i).contains("too many"));
        let c = add(&mut e, "table", &[]); code(&mut e, c, "n\n1"); let q = add(&mut e, "fifo", &[c]); setn(&mut e, q, "header", 1.0); setn(&mut e, q, "keep", 2.0); tick(&mut e); for x in ["2", "3", "3"] { code(&mut e, c, &format!("n\n{x}")); tick(&mut e); } assert_eq!(text(&mut e, q), "n\n2\n3"); e.pulse(q, "add"); tick(&mut e); assert_eq!(text(&mut e, q), "n\n3\n3"); e.pulse(q, "clear"); tick(&mut e); assert_eq!(text(&mut e, q), "n");
    }
    #[test] fn xml_and_ini() {
        let x = "<?xml version='1.0'?>\n<!DOCTYPE r [<!ENTITY a \"b\">]>\n<rss v=\"2\"><!-- <no> --><ch><item id='1' q=\"a>b\"><title>A &amp; B&#33;</title><n>5</n></item><item id=\"2\"><title><![CDATA[<x>]]></title><link/></item></ch></rss>";
        assert_eq!(rows(xml_rows(x, "rss/ch/item").unwrap()), "id,q,title,n,link;1,a>b,A & B!,5,;2,,<x>,,"); assert_eq!(xml_rows(x, "item").unwrap().len(), 3); assert_eq!(rows(xml_rows("<a>t<b c='d'/>u</a>", "").unwrap()), "path,text,attributes;a,tu,;a/b,,c=d"); assert!(xml_rows(x, "zip").unwrap_err().contains("zip"));
        for bad in ["", "hi", "<a>", "<a></b>", "</a>", "<a", "<a b></a>", "<a b=c/>", "<>", "<!--", "<a b='x/>", "<![CDATA[", "< a/>", "<é", "<a é='"] { assert!(parse_xml(bad).is_err(), "{bad}"); } assert!(parse_xml(&"<a>".repeat(5000)).is_err()); for i in 0..x.len() { let _ = parse_xml(&x[..i]); } assert_eq!(entities("&&lt;&#x41;&#xffffffff;&nope;&é;é"), "&<A&#xffffffff;&nope;&é;é");
        assert_eq!(rows(ini_rows("; c\na=1\n[ s ]\nb : \"x = y\"\nflag\n")), "section,name,value;,a,1;s,b,x = y;s,flag,");
    }
    #[test] fn program_facts() {
        let mut e = eng(); let l = add(&mut e, "log_data", &[]); e.say(Level::Info, "hello"); e.say(Level::Error, "Oh no"); assert_eq!(text(&mut e, l), "level,message\nerror,Oh no"); txt(&mut e, l, "show", "everything"); tick(&mut e); assert_eq!(text(&mut e, l), "level,message\ninfo,hello\nerror,Oh no"); e.pulse(l, "clear"); tick(&mut e); assert_eq!(text(&mut e, l), "level,message"); e.say(Level::Info, "later"); tick(&mut e); assert_eq!(text(&mut e, l), "level,message\ninfo,later");
        let c = add(&mut e, "constant_signal", &[]); setn(&mut e, c, "value0", 3.0); e.run(ROOT, "op('constant_signal1').store('b', [1, 'x'])\nop('constant_signal1').store('a', 2)").unwrap(); let s = add(&mut e, "storage_data", &[]); txt(&mut e, s, "op", "constant_signal1"); assert_eq!(text(&mut e, s), "name,type,value\na,whole number,2\nb,list,\"[1, x]\"");
        let p = add(&mut e, "parameters", &[]); txt(&mut e, p, "op", "constant_signal1"); setn(&mut e, p, "changed", 1.0); assert_eq!(text(&mut e, p), "name,label,value,expression,default,page\nvalue0,Value 1,3,,0,Main"); let m = add(&mut e, "mqtt", &[]); txt(&mut e, m, "password", "hush"); txt(&mut e, p, "op", "mqtt1"); tick(&mut e); assert!(!text(&mut e, p).contains("hush"));
        let f = add(&mut e, "performance", &[]); setn(&mut e, f, "interval", 0.1); for _ in 0..30 { tick(&mut e); } let t = text(&mut e, f); let r: Vec<&str> = t.lines().last().unwrap().split(',').collect(); assert_eq!(r[2], "60.0", "{t}"); assert!(t.lines().count() >= 5);
        let d = add(&mut e, "devices", &[]); for k in ["cameras", "monitors", "serial", "joysticks"] { txt(&mut e, d, "list", k); tick(&mut e); assert!(text(&mut e, d).starts_with("name,device,details"), "{k}"); }
        let f = std::env::temp_dir().join(format!("petd-probe-{}.wav", std::process::id())); assert!(std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=440:duration=0.5"]).arg(&f).status().unwrap().success()); let m = add(&mut e, "media_info", &[]); txt(&mut e, m, "file", f.to_str().unwrap()); txt(&mut e, m, "names", "sample_rate duration"); until(&mut e, "probe", |e| text(e, m).contains("audio 0,sample_rate,44100")); assert!(text(&mut e, m).contains("file,duration,0.5")); std::fs::remove_file(f).unwrap(); txt(&mut e, m, "file", "/nope.mp4"); until(&mut e, "missing", |e| text(e, m).contains("file not found"));
    }
    /// A pseudo terminal stands in for the device, so no hardware is touched.
    #[cfg(target_os = "linux")]
    #[test] fn serial_port() {
        use std::io::{Read, Write}; use std::os::fd::FromRawFd;
        let (mut far, path) = unsafe { let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY); assert!(fd >= 0 && libc::grantpt(fd) == 0 && libc::unlockpt(fd) == 0); let mut b = [0 as libc::c_char; 128]; assert_eq!(libc::ptsname_r(fd, b.as_mut_ptr(), 128), 0); (std::fs::File::from_raw_fd(fd), std::ffi::CStr::from_ptr(b.as_ptr()).to_str().unwrap().to_string()) };
        let mut e = eng(); let t = add(&mut e, "text", &[]); code(&mut e, t, "go"); let s = add(&mut e, "serial", &[t]); txt(&mut e, s, "port", &path); txt(&mut e, s, "speed", "115200"); code(&mut e, s, "def received(text):\n    return 'ok ' + text"); setn(&mut e, s, "on", 1.0); tick(&mut e); assert_eq!(e.error(s), None);
        far.write_all(b"temp 2").unwrap(); tick(&mut e); far.write_all(b"1\r\nhalf").unwrap(); until(&mut e, "line", |e| text(e, s).ends_with("temp 21")); let mut b = [0; 64]; let n = far.read(&mut b).unwrap(); assert_eq!(&b[..n], b"ok temp 21\n"); e.pulse(s, "send"); tick(&mut e); let n = far.read(&mut b).unwrap(); assert_eq!(&b[..n], b"go\n");
        txt(&mut e, s, "format", "bytes"); code(&mut e, t, "00 ff 0a"); e.pulse(s, "send"); tick(&mut e); let n = far.read(&mut b).unwrap(); assert_eq!(&b[..n], [0, 255, 10], "nothing is translated"); drop(far); until(&mut e, "unplugged", |e| e.error(s).is_some()); txt(&mut e, s, "port", "/dev/null"); tick(&mut e); assert!(e.error(s).unwrap().contains("not a serial port"));
    }
}
