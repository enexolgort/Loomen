//! Network operators for text and events: TCP, WebSocket, a small web server, MQTT, OSC tables and TUIO.
//!
//! All sockets are served by threads behind a `Hub`; operators only collect what arrived since the last frame.
//! Everything a stranger controls is bounded: message size, waiting messages, connections and time.
use super::*;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

const MAX_MESSAGE: usize = 1 << 20;
const MAX_HEAD: usize = 16 << 10;
/// Bytes waiting for the picture to catch up, and bytes waiting for one slow receiver.
const MAX_WAITING: usize = 16 << 20;
const MAX_SENDING: usize = 8 << 20;
const PING: Duration = Duration::from_secs(20);

#[derive(Clone, PartialEq, Debug)]
pub enum Proto {
    Lines, Chunks,
    WebSocket { path: String, host: String, any_site: bool },
    Http { any_site: bool },
    Mqtt { user: String, password: String, topics: Vec<String> },
}
pub struct Msg { pub id: u64, pub topic: String, pub data: Vec<u8>, pub binary: bool }
pub struct Request { method: String, path: String, query: Vec<(String, String)>, body: Vec<u8> }
pub struct Response { status: u16, kind: String, body: Vec<u8> }
pub enum Ev { Open(u64, String), Msg(Msg), Close(u64), Http(Request, SyncSender<Response>) }
struct Conn { tx: SyncSender<Vec<u8>>, waiting: Arc<AtomicUsize>, sock: TcpStream }
struct Shared { conns: Mutex<BTreeMap<u64, Conn>>, stop: AtomicBool, waiting: AtomicUsize, lost: AtomicU64, tx: SyncSender<Ev>, next: AtomicU64, busy: AtomicUsize, error: Mutex<String> }
pub struct Hub { sh: Arc<Shared>, rx: Receiver<Ev>, accept: Option<std::thread::JoinHandle<()>>, client: bool }

fn bad(m: &str) -> Error { Error::new(ErrorKind::InvalidData, m) }
impl Shared {
    /// Hand an event to the operator, waiting while it is far behind. False when nobody is left to read it.
    fn emit(&self, e: Ev, n: usize) -> bool {
        while self.waiting.load(SeqCst) + n > MAX_WAITING { if self.stop.load(SeqCst) { return false; } std::thread::sleep(Duration::from_millis(2)); }
        self.waiting.fetch_add(n, SeqCst); self.tx.send(e).is_ok()
    }
    fn message(&self, id: u64, topic: String, data: Vec<u8>, binary: bool) -> std::io::Result<()> { let n = data.len() + topic.len(); if self.emit(Ev::Msg(Msg { id, topic, data, binary }), n) { Ok(()) } else { Err(bad("closed")) } }
    /// Start the thread that writes to `sock`. `ping` goes out whenever nothing else has for a while.
    fn register(&self, sock: &TcpStream, ping: Option<Vec<u8>>) -> std::io::Result<u64> {
        let id = self.next.fetch_add(1, SeqCst); let (tx, rx) = sync_channel::<Vec<u8>>(1024); let waiting = Arc::new(AtomicUsize::new(0)); let w = waiting.clone(); let mut out = sock.try_clone()?; out.set_write_timeout(Some(Duration::from_secs(10)))?;
        std::thread::Builder::new().spawn(move || loop {
            let b = match rx.recv_timeout(PING) { Ok(b) => { w.fetch_sub(b.len(), SeqCst); b } Err(RecvTimeoutError::Timeout) => match &ping { Some(p) => p.clone(), None => continue }, Err(_) => break };
            if out.write_all(&b).is_err() { let _ = out.shutdown(Shutdown::Both); break; }
        })?;
        self.conns.lock().map_err(|_| bad("closed"))?.insert(id, Conn { tx, waiting, sock: sock.try_clone()? });
        // The hub may have closed between connecting and getting here.
        if self.stop.load(SeqCst) { self.drop_conn(id); return Err(bad("closed")); }
        Ok(id)
    }
    fn drop_conn(&self, id: u64) { if let Ok(mut c) = self.conns.lock() { c.remove(&id); } }
    fn send(&self, id: u64, b: Vec<u8>) {
        let Ok(c) = self.conns.lock() else { return }; let Some(c) = c.get(&id) else { return }; let n = b.len();
        if c.waiting.fetch_add(n, SeqCst) + n > MAX_SENDING || c.tx.try_send(b).is_err() { c.waiting.fetch_sub(n, SeqCst); self.lost.fetch_add(1, SeqCst); }
    }
}
impl Hub {
    fn new(client: bool) -> Hub { let (tx, rx) = sync_channel(4096); Hub { sh: Arc::new(Shared { conns: Default::default(), stop: AtomicBool::new(false), waiting: AtomicUsize::new(0), lost: AtomicU64::new(0), tx, next: AtomicU64::new(1), busy: AtomicUsize::new(0), error: Default::default() }), rx, accept: None, client } }
    /// Listen on `addr`; at most `max` connections at once, further ones are turned away.
    pub fn serve(addr: &str, port: u16, proto: Proto, max: usize) -> Result<Hub, String> {
        let l = TcpListener::bind((addr, port)).map_err(|e| format!("cannot listen on {addr}:{port}: {e}"))?; l.set_nonblocking(true).map_err(|e| e.to_string())?; let mut h = Hub::new(false); let sh = h.sh.clone();
        h.accept = Some(std::thread::spawn(move || while !sh.stop.load(SeqCst) {
            let Ok((s, a)) = l.accept() else { std::thread::sleep(Duration::from_millis(5)); continue };
            if sh.busy.load(SeqCst) >= max || s.set_nonblocking(false).is_err() { continue; }
            sh.busy.fetch_add(1, SeqCst); let (k, p) = (sh.clone(), proto.clone());
            if std::thread::Builder::new().spawn(move || { let _ = talk(&k, s, a, &p, true); k.busy.fetch_sub(1, SeqCst); }).is_err() { sh.busy.fetch_sub(1, SeqCst); }
        }));
        Ok(h)
    }
    /// Connect in the background, and again two seconds after every failure or disconnection.
    pub fn connect(host: &str, port: u16, proto: Proto) -> Result<Hub, String> {
        let host = host.trim().trim_matches(['[', ']']).to_string(); if host.is_empty() { return Err("enter the address to connect to".into()); }
        let h = Hub::new(true); let sh = h.sh.clone();
        std::thread::spawn(move || while !sh.stop.load(SeqCst) {
            let r = (host.as_str(), port).to_socket_addrs().and_then(|a| { let mut last = Error::new(ErrorKind::NotFound, "unknown host"); for a in a { match TcpStream::connect_timeout(&a, Duration::from_secs(5)) { Ok(s) => return Ok((s, a)), Err(e) => last = e } } Err(last) });
            let r = r.and_then(|(s, a)| if sh.stop.load(SeqCst) { Ok(()) } else { talk(&sh, s, a, &proto, false) });
            if let Ok(mut e) = sh.error.lock() { *e = match r { Ok(()) => format!("{host}:{port} closed the connection"), Err(e) if e.kind() == ErrorKind::UnexpectedEof => format!("{host}:{port} closed the connection"), Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => format!("{host}:{port} does not answer"), Err(e) => format!("{host}:{port}: {e}") }; }
            for _ in 0..40 { if sh.stop.load(SeqCst) { return; } std::thread::sleep(Duration::from_millis(50)); }
        });
        Ok(h)
    }
    /// What arrived since the last call, at most `max` events.
    pub fn poll(&mut self, max: usize) -> Vec<Ev> {
        let mut o = vec![]; while o.len() < max && let Ok(e) = self.rx.try_recv() { let n = match &e { Ev::Msg(m) => m.data.len() + m.topic.len(), Ev::Http(r, _) => r.body.len(), _ => 0 }; self.sh.waiting.fetch_sub(n, SeqCst); o.push(e); } o
    }
    pub fn count(&self) -> usize { self.sh.conns.lock().map_or(0, |c| c.len()) }
    fn send(&self, id: u64, b: Vec<u8>) { self.sh.send(id, b); }
    pub fn broadcast(&self, b: Vec<u8>) { let ids: Vec<u64> = self.sh.conns.lock().map_or(vec![], |c| c.keys().copied().collect()); for i in ids { self.sh.send(i, b.clone()); } }
    /// A line about how it is going; for clients, an error while there is no connection.
    pub fn status(&self) -> Result<String, String> {
        let n = self.count(); let lost = self.sh.lost.load(SeqCst); let lost = if lost > 0 { format!("\n{lost} messages skipped: the other side is too slow") } else { String::new() };
        if !self.client { return Ok(format!("{n} connected{lost}")); } if n > 0 { return Ok(format!("connected{lost}")); }
        let e = self.sh.error.lock().map_or(String::new(), |e| e.clone()); if e.is_empty() { Ok("connecting".into()) } else { Err(e) }
    }
}
impl Drop for Hub { fn drop(&mut self) { self.sh.stop.store(true, SeqCst); if let Some(a) = self.accept.take() { let _ = a.join(); } if let Ok(mut c) = self.sh.conns.lock() { for c in c.values() { let _ = c.sock.shutdown(Shutdown::Both); } c.clear(); } } }

/// Carry one connection from its first byte to its last.
fn talk(sh: &Shared, s: TcpStream, a: SocketAddr, p: &Proto, server: bool) -> std::io::Result<()> {
    let _ = s.set_nodelay(true); let mut r = BufReader::new(s.try_clone()?);
    if let Proto::Http { any_site } = p { return http(sh, s, r, *any_site); }
    let ping = match p {
        Proto::WebSocket { path, host, any_site } => { s.set_read_timeout(Some(Duration::from_secs(5)))?; if server { ws_accept(&s, &mut r, *any_site)? } else { ws_request(&s, &mut r, path, host)? } s.set_read_timeout(Some(PING * 4))?; Some(ws_frame(9, &[], !server)) }
        Proto::Mqtt { user, password, .. } => { s.set_read_timeout(Some(Duration::from_secs(5)))?; mqtt_login(&s, &mut r, user, password)?; s.set_read_timeout(Some(PING * 4))?; Some(vec![0xc0, 0]) }
        _ => None,
    };
    let id = sh.register(&s, ping)?; if let Ok(mut e) = sh.error.lock() { e.clear(); }
    if let Proto::Mqtt { topics, .. } = p && !topics.is_empty() { sh.send(id, mqtt_subscribe(topics)); }
    if !sh.emit(Ev::Open(id, a.to_string()), 0) { sh.drop_conn(id); return Ok(()); }
    let res = match p { Proto::Lines => lines(sh, id, &mut r), Proto::Chunks => chunks(sh, id, &mut r), Proto::Mqtt { .. } => mqtt_loop(sh, id, &mut r), _ => ws_loop(sh, id, &mut r, server) };
    // Removing the entry lets the writer finish what is queued, a closing frame included, and end.
    sh.drop_conn(id); sh.emit(Ev::Close(id), 0); res
}
fn lines(sh: &Shared, id: u64, r: &mut impl BufRead) -> std::io::Result<()> {
    let mut l = vec![];
    loop {
        let b = r.fill_buf()?; if b.is_empty() { if !l.is_empty() { sh.message(id, String::new(), l, false)?; } return Ok(()); }
        let (n, end) = match b.iter().position(|c| *c == b'\n') { Some(k) => (k + 1, true), None => (b.len(), false) }; if l.len() + n > MAX_MESSAGE { return Err(bad("a line was longer than 1 MB")); }
        l.extend(&b[..n]); r.consume(n); if end { l.pop(); if l.last() == Some(&b'\r') { l.pop(); } sh.message(id, String::new(), std::mem::take(&mut l), false)?; }
    }
}
fn chunks(sh: &Shared, id: u64, r: &mut impl BufRead) -> std::io::Result<()> { loop { let b = r.fill_buf()?.to_vec(); if b.is_empty() { return Ok(()); } r.consume(b.len()); sh.message(id, String::new(), b, false)?; } }

// ---------- HTTP ----------
/// First line and headers, names in lower case. Bounded in size and in total time.
fn read_head(r: &mut impl BufRead) -> std::io::Result<(String, Vec<(String, String)>)> {
    let end = Instant::now() + Duration::from_secs(10); let mut h: Vec<u8> = vec![];
    while !h.ends_with(b"\r\n\r\n") && !h.ends_with(b"\n\n") {
        if Instant::now() > end { return Err(Error::new(ErrorKind::TimedOut, "too slow")); } if h.len() >= MAX_HEAD { return Err(bad("the header is too long")); }
        let b = r.fill_buf()?; if b.is_empty() { return Err(ErrorKind::UnexpectedEof.into()); } let n = b.iter().position(|c| *c == b'\n').map_or(b.len(), |k| k + 1); h.extend(&b[..n]); r.consume(n);
    }
    let t = String::from_utf8_lossy(&h); let mut l = t.lines(); let first = l.next().unwrap_or("").to_string();
    Ok((first, l.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect()))
}
fn header<'a>(h: &'a [(String, String)], n: &str) -> Option<&'a str> { h.iter().find(|k| k.0 == n).map(|k| k.1.as_str()) }
/// The parts of `host:port` or `[address]:port`; the port may be missing.
fn host_port(h: &str) -> (&str, Option<&str>) { if let Some((a, r)) = h.strip_prefix('[').and_then(|h| h.split_once(']')) { return (a, r.strip_prefix(':')); } h.rsplit_once(':').map_or((h, None), |(a, p)| (a, Some(p))) }
fn host_part(h: &str) -> &str { host_port(h).0 }
/// Keeps web pages from other sites, open in a browser on this computer, away from the server.
/// The host must be an address or a local name (a public name could be pointed here on purpose), and a page that calls must come from that same host.
fn same_site(h: &[(String, String)]) -> bool {
    let host = host_part(header(h, "host").unwrap_or("")).to_lowercase(); let local = |h: &str| h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback());
    if !(host.parse::<std::net::IpAddr>().is_ok() || host.ends_with(".local") || (!host.is_empty() && !host.contains('.'))) { return false; }
    if header(h, "sec-fetch-site") == Some("cross-site") { return false; }
    match header(h, "origin") { None => true, Some(o) => { let o = o.split_once("://").map_or("", |x| x.1); let o = host_part(o).to_lowercase(); !o.is_empty() && (o == host || (local(&o) && local(&host))) } }
}
fn unescape(s: &str, plus: bool) -> String {
    let b = s.as_bytes(); let (mut o, mut i) = (vec![], 0);
    while i < b.len() { let hex = if b[i] == b'%' { b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit())).and_then(|h| u8::from_str_radix(h, 16).ok()) } else { None }; if let Some(h) = hex { o.push(h); i += 3; } else { o.push(if plus && b[i] == b'+' { b' ' } else { b[i] }); i += 1; } }
    String::from_utf8_lossy(&o).into_owned()
}
fn status_text(c: u16) -> &'static str { match c { 200 => "OK", 201 => "Created", 204 => "No Content", 301 => "Moved Permanently", 302 => "Found", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", 411 => "Length Required", 413 => "Content Too Large", 500 => "Internal Server Error", 503 => "Service Unavailable", _ => "Status" } }
fn plain(status: u16, m: &str) -> Response { Response { status, kind: "text/plain; charset=utf-8".into(), body: m.as_bytes().to_vec() } }
fn http(sh: &Shared, mut s: TcpStream, mut r: BufReader<TcpStream>, any_site: bool) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?; s.set_write_timeout(Some(Duration::from_secs(10)))?;
    let (first, h) = read_head(&mut r)?; let mut w = first.split(' '); let (method, target) = (w.next().unwrap_or("").to_string(), w.next().unwrap_or("").to_string());
    let a = (|| -> std::io::Result<Response> {
        if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) || !target.starts_with('/') { return Ok(plain(400, "bad request")); }
        if !any_site && !same_site(&h) { return Ok(plain(403, "requests from other sites are not accepted")); }
        if header(&h, "transfer-encoding").is_some() { return Ok(plain(411, "send a content length")); }
        let n = match header(&h, "content-length").map(|n| n.parse::<usize>()) { None => 0, Some(Ok(n)) if n <= MAX_MESSAGE => n, Some(Ok(_)) => return Ok(plain(413, "at most 1 MB")), Some(Err(_)) => return Ok(plain(400, "bad request")) };
        let mut body = vec![]; let end = Instant::now() + Duration::from_secs(20); while body.len() < n { if Instant::now() > end { return Err(ErrorKind::TimedOut.into()); } let b = r.fill_buf()?; if b.is_empty() { return Err(ErrorKind::UnexpectedEof.into()); } let k = b.len().min(n - body.len()); body.extend(&b[..k]); r.consume(k); }
        let (path, q) = target.split_once('?').unwrap_or((&target, "")); let query = q.split('&').filter(|p| !p.is_empty()).take(256).map(|p| { let (k, v) = p.split_once('=').unwrap_or((p, "")); (unescape(k, true), unescape(v, true)) }).collect();
        let (tx, rx) = sync_channel(1); if !sh.emit(Ev::Http(Request { method: method.clone(), path: unescape(path, false), query, body }, tx), n) { return Ok(plain(503, "stopped")); }
        Ok(rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| plain(503, "no answer")))
    })()?;
    let kind: String = a.kind.chars().filter(|c| !c.is_control()).collect();
    write!(s, "HTTP/1.1 {} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", a.status, status_text(a.status), a.body.len())?;
    if method != "HEAD" { s.write_all(&a.body)?; } s.flush()?;
    // Closing with unread input would reset the connection and could lose the answer.
    let _ = s.shutdown(Shutdown::Write); let _ = s.set_read_timeout(Some(Duration::from_millis(500))); let mut b = [0u8; 4096]; for _ in 0..512 { if !matches!(r.read(&mut b), Ok(n) if n > 0) { break; } } Ok(())
}
fn json(cx: &mut Cx, v: &V, depth: u32) -> serde_json::Value {
    use serde_json::Value as J; if depth > 32 { return J::Null; }
    match v { V::None => J::Null, V::Bool(b) => (*b).into(), V::Int(i) => (*i).into(), V::Num(n) => (*n).into(), V::List(l) => { let l = l.borrow().clone(); l.iter().map(|x| json(cx, x, depth + 1)).collect() } V::Tuple(l) => l.iter().map(|x| json(cx, x, depth + 1)).collect(),
        V::Dict(d) => { let d = d.borrow().clone(); J::Object(d.iter().map(|(k, x)| (show(cx, k), json(cx, x, depth + 1))).collect()) } v => show(cx, v).into() }
}
/// A page from what the script returned: text, (status, type, text), or anything else as JSON.
fn answer(cx: &mut Cx, v: Option<V>) -> Response {
    match v { None => plain(404, "not found"), Some(V::Str(t)) => Response { status: 200, kind: "text/html; charset=utf-8".into(), body: t.as_bytes().to_vec() },
        Some(V::Tuple(t)) if t.len() == 3 => { let code = show(cx, &t[0]).parse::<f64>().unwrap_or(500.0) as u16; Response { status: if (200..600).contains(&code) { code } else { 500 }, kind: show(cx, &t[1]), body: show(cx, &t[2]).into_bytes() } }
        Some(v) => Response { status: 200, kind: "application/json".into(), body: json(cx, &v, 0).to_string().into_bytes() } }
}
#[derive(Default)] struct Web { k: Keep<Hub>, c: Calls, h: History }
fn web_server(cx: &mut Cx) -> Res {
    let keep = cx.i("keep").max(1) as usize; let mut st: Box<Web> = cx.take();
    if !cx.b("on") || cx.e.offline { st.k.close(); let o = st.h.table("time method path status", keep); cx.put(st); return Ok(o); }
    let (a, p, any, now) = (listen_address(cx), port(cx), cx.b("anysite"), cx.e.abs_time); st.c.begin(cx);
    let r = st.k.open(format!("{a}:{p}|{any}"), now, || Hub::serve(a, p, Proto::Http { any_site: any }, 64)).map(|h| h.poll(64));
    let ev = match r { Ok(e) => e, Err(e) => { cx.put(st); return Err(e); } };
    for e in ev { let Ev::Http(q, tx) = e else { continue };
        let query = V::Dict(std::rc::Rc::new(std::cell::RefCell::new(q.query.iter().map(|(k, v)| (crate::py::s(k), crate::py::s(v))).collect())));
        let v = st.c.call(cx, "request", &[crate::py::s(&q.method), crate::py::s(&q.path), query, crate::py::s(String::from_utf8_lossy(&q.body))]);
        // The visitor only learns that something failed; the details are on the operator.
        let r = if v.is_none() && st.c.error().is_err() { plain(500, "the script failed") } else { answer(cx, v) };
        st.h.push(vec![format!("{now:.2}"), q.method, q.path, r.status.to_string()]); let _ = tx.try_send(r); }
    let (o, e) = (st.h.table("time method path status", keep), st.c.error()); cx.put(st); cx.info(format!("http://{}:{p}/", if a == "0.0.0.0" { "this computer's address" } else { a })); e?; Ok(o)
}

// ---------- WebSocket (RFC 6455) ----------
fn sha1(m: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0]; let mut b = m.to_vec(); b.push(0x80); while b.len() % 64 != 56 { b.push(0); } b.extend((m.len() as u64 * 8).to_be_bytes());
    for c in b.chunks_exact(64) {
        let mut w = [0u32; 80]; for i in 0..80 { w[i] = if i < 16 { u32::from_be_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()) } else { (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1) }; }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() { let (f, k) = match i / 20 { 0 => (b & c | !b & d, 0x5a827999), 1 => (b ^ c ^ d, 0x6ed9eba1), 2 => (b & c | b & d | c & d, 0x8f1bbcdc), _ => (b ^ c ^ d, 0xca62c1d6u32) }; let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w); e = d; d = c; c = b.rotate_left(30); b = a; a = t; }
        for (h, x) in h.iter_mut().zip([a, b, c, d, e]) { *h = h.wrapping_add(x); }
    }
    let mut o = [0; 20]; for (o, h) in o.chunks_mut(4).zip(h) { o.copy_from_slice(&h.to_be_bytes()); } o
}
fn base64(b: &[u8]) -> String { const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"; b.chunks(3).flat_map(|c| { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; std::array::from_fn::<char, 4, _>(|i| if i > c.len() { '=' } else { A[(n >> (18 - 6 * i)) as usize & 63] as char }) }).collect() }
fn ws_key(k: &str) -> String { base64(&sha1(format!("{k}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes())) }
/// One complete frame. Clients must mask theirs, servers must not.
fn ws_frame(op: u8, d: &[u8], mask: bool) -> Vec<u8> {
    let mut f = vec![0x80 | op]; let m = if mask { 0x80 } else { 0 }; match d.len() { n if n < 126 => f.push(m | n as u8), n if n < 65536 => { f.push(m | 126); f.extend((n as u16).to_be_bytes()); } n => { f.push(m | 127); f.extend((n as u64).to_be_bytes()); } }
    if mask { let k = (random() as u32).to_ne_bytes(); f.extend(k); f.extend(d.iter().enumerate().map(|(i, b)| b ^ k[i % 4])); } else { f.extend(d); } f
}
fn has_word(h: Option<&str>, w: &str) -> bool { h.is_some_and(|h| h.split(',').any(|x| x.trim().eq_ignore_ascii_case(w))) }
fn ws_accept(mut s: &TcpStream, r: &mut impl BufRead, any_site: bool) -> std::io::Result<()> {
    let (first, h) = read_head(r)?; let refuse = |mut s: &TcpStream, c: u16, m: &str| -> std::io::Result<()> { let _ = write!(s, "HTTP/1.1 {c} {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{m}", status_text(c), m.len()); Err(bad(m)) };
    if !any_site && !same_site(&h) { return refuse(s, 403, "connections from other sites are not accepted"); }
    let key = header(&h, "sec-websocket-key").unwrap_or(""); if !first.starts_with("GET ") || !has_word(header(&h, "upgrade"), "websocket") || !has_word(header(&h, "connection"), "upgrade") || header(&h, "sec-websocket-version") != Some("13") || key.is_empty() { return refuse(s, 400, "this is a WebSocket server"); }
    write!(s, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", ws_key(key))
}
fn ws_request(mut s: &TcpStream, r: &mut impl BufRead, path: &str, host: &str) -> std::io::Result<()> {
    let key = base64(&[random().to_ne_bytes(), random().to_ne_bytes()].concat()); write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n")?;
    let (first, h) = read_head(r)?; if first.split(' ').nth(1) != Some("101") { return Err(bad(&format!("the server refused: {}", cut(&first, 200)))); } if header(&h, "sec-websocket-accept") != Some(ws_key(&key).as_str()) { return Err(bad("this is not a WebSocket server")); } Ok(())
}
fn ws_loop(sh: &Shared, id: u64, r: &mut impl BufRead, server: bool) -> std::io::Result<()> {
    let fail = |code: u16, m: &str| { sh.send(id, ws_frame(8, &code.to_be_bytes(), !server)); Err(bad(m)) }; let mut part: Option<(u8, Vec<u8>)> = None;
    loop {
        let mut h = [0u8; 2]; r.read_exact(&mut h)?; let (fin, op, masked) = (h[0] & 0x80 != 0, h[0] & 15, h[1] & 0x80 != 0);
        let n = match h[1] & 127 { 126 => { let mut b = [0; 2]; r.read_exact(&mut b)?; u16::from_be_bytes(b) as u64 } 127 => { let mut b = [0; 8]; r.read_exact(&mut b)?; u64::from_be_bytes(b) } n => n as u64 };
        if h[0] & 0x70 != 0 || masked != server || (op >= 8 && (!fin || n > 125)) { return fail(1002, "the other side broke the WebSocket rules"); }
        if n + part.as_ref().map_or(0, |p| p.1.len()) as u64 > MAX_MESSAGE as u64 { return fail(1009, "a message was larger than 1 MB"); }
        let mut k = [0u8; 4]; if masked { r.read_exact(&mut k)?; } let mut d = vec![0; n as usize]; r.read_exact(&mut d)?; if masked { for (i, b) in d.iter_mut().enumerate() { *b ^= k[i % 4]; } }
        match op {
            0 => match &mut part { Some(p) => p.1.extend(d), None => return fail(1002, "the other side broke the WebSocket rules") },
            1 | 2 => { if part.is_some() { return fail(1002, "the other side broke the WebSocket rules"); } part = Some((op, d)); }
            8 => { sh.send(id, ws_frame(8, &d[..d.len().min(2)], !server)); return Ok(()); } 9 => { sh.send(id, ws_frame(10, &d, !server)); continue; } 10 => continue, _ => return fail(1002, "the other side broke the WebSocket rules"),
        }
        if fin && let Some((op, d)) = part.take() { if op == 1 && std::str::from_utf8(&d).is_err() { return fail(1007, "a text message was not valid UTF-8"); } sh.message(id, String::new(), d, op == 2)?; }
    }
}
/// `ws://host:port/path` in parts.
fn ws_url(u: &str) -> Result<(String, u16, Proto), String> {
    let u = u.trim(); if u.to_lowercase().starts_with("wss://") { return Err("encrypted wss:// addresses are not supported, only ws://".into()); }
    let r = u.get(..5).filter(|s| s.eq_ignore_ascii_case("ws://")).map(|_| &u[5..]).ok_or("the address must look like ws://192.168.1.20:9980/path")?; if r.chars().any(|c| c.is_control() || c.is_whitespace()) { return Err("the address contains spaces".into()); }
    let (h, path) = r.find(['/', '?']).map_or((r, ""), |k| r.split_at(k)); let (host, port) = host_port(h); let port = match port { Some(p) => p.parse().map_err(|_| "that port is not a number up to 65535")?, None => 80 };
    if host.is_empty() { return Err("the address has no host".into()); } Ok((host.into(), port, Proto::WebSocket { path: if path.starts_with('/') { path.into() } else { format!("/{path}") }, host: h.into(), any_site: false }))
}

// ---------- MQTT 3.1.1 ----------
fn mqtt_packet(kind: u8, body: Vec<u8>) -> Vec<u8> { let mut p = vec![kind]; let mut n = body.len(); loop { let b = (n % 128) as u8; n /= 128; p.push(if n > 0 { b | 0x80 } else { b }); if n == 0 { break; } } p.extend(body); p }
fn mqtt_str(s: &str) -> Vec<u8> { let s = cut(s, 65535); let mut o = (s.len() as u16).to_be_bytes().to_vec(); o.extend(s.as_bytes()); o }
fn mqtt_connect(user: &str, password: &str) -> Vec<u8> { let mut b = mqtt_str("MQTT"); let login = !user.is_empty(); b.extend([4, 2 | if login { 0x80 } else { 0 } | if login && !password.is_empty() { 0x40 } else { 0 }, 0, 60]); b.extend(mqtt_str(&format!("node{:016x}", random()))); if login { b.extend(mqtt_str(user)); if !password.is_empty() { b.extend(mqtt_str(password)); } } mqtt_packet(0x10, b) }
fn mqtt_subscribe(t: &[String]) -> Vec<u8> { let mut b = vec![0, 1]; for t in t { b.extend(mqtt_str(t)); b.push(0); } mqtt_packet(0x82, b) }
fn mqtt_publish(topic: &str, d: &[u8], retain: bool) -> Vec<u8> { let mut b = mqtt_str(topic); b.extend(d); mqtt_packet(0x30 | retain as u8, b) }
fn mqtt_read(r: &mut impl Read) -> std::io::Result<(u8, Vec<u8>)> {
    let mut b = [0u8]; r.read_exact(&mut b)?; let kind = b[0]; let (mut n, mut shift) = (0usize, 0); loop { r.read_exact(&mut b)?; n |= ((b[0] & 127) as usize) << shift; if b[0] & 128 == 0 { break; } shift += 7; if shift > 21 { return Err(bad("this is not an MQTT server")); } }
    if n > MAX_MESSAGE + 65600 { return Err(bad("a message was larger than 1 MB")); } let mut d = vec![0; n]; r.read_exact(&mut d)?; Ok((kind, d))
}
fn mqtt_login(mut s: &TcpStream, r: &mut impl Read, user: &str, password: &str) -> std::io::Result<()> {
    s.write_all(&mqtt_connect(user, password))?; let (k, d) = mqtt_read(r)?; if k != 0x20 || d.len() != 2 { return Err(bad("this is not an MQTT server")); }
    match d[1] { 0 => Ok(()), 1 => Err(bad("the server does not speak MQTT 3.1.1")), 2 => Err(bad("the server refused this client")), 3 => Err(bad("the server is unavailable")), 4 => Err(bad("wrong user name or password")), 5 => Err(bad("not authorized")), _ => Err(bad("the server refused the connection")) }
}
fn mqtt_loop(sh: &Shared, id: u64, r: &mut impl Read) -> std::io::Result<()> {
    loop { let (k, d) = mqtt_read(r)?; match k >> 4 {
        3 => { let n = u16::from_be_bytes([*d.first().ok_or_else(|| bad("broken message"))?, *d.get(1).ok_or_else(|| bad("broken message"))?]) as usize; let q = k >> 1 & 3; let at = 2 + n + if q > 0 { 2 } else { 0 }; if d.len() < at { return Err(bad("broken message")); }
            // Subscribed without delivery guarantees, but a server that insists on a receipt gets one.
            if q == 1 { sh.send(id, vec![0x40, 2, d[at - 2], d[at - 1]]); } sh.message(id, String::from_utf8_lossy(&d[2..2 + n]).into_owned(), d[at..].to_vec(), false)?; }
        9 => if d.get(2..).is_some_and(|c| c.contains(&0x80)) { return Err(bad("the server refused a subscription")); }, _ => {} } }
}

// ---------- operators for connections ----------
#[derive(Default)] struct Net { k: Keep<Hub>, c: Calls, h: History, send: Pulse, clear: Pulse, last: Option<u64>, rows: HashMap<String, u64>, names: HashMap<u64, String> }
/// Bytes written as pairs of hexadecimal digits, and back.
pub fn to_hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ") }
pub fn from_hex(s: &str) -> Result<Vec<u8>, String> { let d: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect(); if d.len() % 2 != 0 || !d.iter().all(|b| b.is_ascii_hexdigit()) { return Err("write bytes as pairs of digits, for example: 01 ff 7a".into()); } Ok(d.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect()) }
/// What goes over the wire for `t`, by the protocol and the chosen format.
fn encode(p: &Proto, format: &str, t: &str) -> Result<Vec<u8>, String> {
    let t = if t.len() > MAX_MESSAGE - 1 { return Err("the message is larger than 1 MB".into()) } else { t };
    Ok(match p { Proto::WebSocket { .. } => ws_frame(1, t.as_bytes(), false), Proto::Lines => format!("{}\n", t.trim_end_matches('\n')).into_bytes(), _ if format == "bytes" => from_hex(t)?, _ => t.as_bytes().to_vec() })
}
/// The common life of a connected operator: open, run callbacks for what arrived, reply, send the input on request.
fn connected(cx: &mut Cx, server: bool, target: impl FnOnce(&Cx) -> Result<(String, u16, Proto), String>) -> Res {
    let head = if server { "time client address message" } else { "time message" }; let mqtt = cx.ty.ty == "mqtt"; let head = if mqtt { "time topic message" } else { head };
    let keep = cx.i("keep").max(1) as usize; let mut st: Box<Net> = cx.take(); let input = cx.data(0).cloned(); let now = cx.e.abs_time;
    let fire = st.send.hit(cx.v("send").num()); if st.clear.hit(cx.v("clear").num()) { st.h.clear(); }
    let body = input.as_ref().map(|t| t.to_text()); let hash = body.as_ref().map(crate::gpu::hash); let changed = cx.b("auto") && hash.is_some() && st.last.is_some_and(|l| Some(l) != hash); st.last = hash.or(st.last);
    if !cx.b("on") || cx.e.offline { st.k.close(); st.rows.clear(); st.names.clear(); let o = st.h.table(head, keep); cx.put(st); return Ok(o); }
    let (host, port, proto) = match target(cx) { Ok(t) => t, Err(e) => { st.k.close(); cx.put(st); return Err(e); } }; let format = if matches!(proto, Proto::Chunks) { cx.m("format").to_string() } else { String::new() };
    let max = if server { cx.i("max").clamp(1, 64) as usize } else { 1 }; let key = format!("{host}:{port}|{proto:?}|{max}"); let p2 = proto.clone();
    let r = st.k.open(key, now, || if server { Hub::serve(&host, port, p2, max) } else { Hub::connect(&host, port, p2) }).map(|h| h.poll(500)); st.c.begin(cx);
    let ev = match r { Ok(e) => e, Err(e) => { cx.put(st); return Err(e); } }; let mut problem = None;
    let mask = |mut b: Vec<u8>| { if !server && matches!(proto, Proto::WebSocket { .. }) { let n = if b[1] < 126 { 2 } else if b[1] == 126 { 4 } else { 10 }; b = ws_frame(1, &b[n..], true); } b };
    for e in ev {
        match e {
            Ev::Open(i, a) => { st.c.call(cx, "connected", &[V::Int(i as i64), crate::py::s(&a)]); st.names.insert(i, a); }
            Ev::Close(i) => { st.names.remove(&i); st.c.call(cx, "disconnected", &[V::Int(i as i64)]); }
            Ev::Msg(m) => {
                let t = if m.binary || format == "bytes" { to_hex(&m.data) } else { String::from_utf8_lossy(&m.data).into_owned() };
                let v = if mqtt { st.c.call(cx, "received", &[crate::py::s(&m.topic), crate::py::s(&t)]) } else { st.c.call(cx, "received", &[crate::py::s(&t), V::Int(m.id as i64)]) };
                st.h.push(if mqtt { vec![format!("{now:.2}"), m.topic, t] } else if server { vec![format!("{now:.2}"), m.id.to_string(), st.names.get(&m.id).cloned().unwrap_or_default(), t] } else { vec![format!("{now:.2}"), t] });
                if let Some(v) = v && !mqtt { let t = show(cx, &v); match encode(&proto, &format, &t) { Ok(b) => if let Some(h) = &st.k.d { h.send(m.id, mask(b)); }, Err(e) => problem = Some(e) } }
            }
            Ev::Http(..) => {}
        }
    }
    let hub = st.k.d.as_ref().unwrap(); let live = hub.count() > 0;
    if mqtt { if let Some(t) = &input && live { let retain = cx.b("retain");
        // Each row is a topic and a message; "on change" sends only the rows that are new.
        for r in t.grid().iter().take(1000) { let (Some(topic), m) = (r.first(), r.get(1).map_or("", |m| m)) else { continue }; if topic.is_empty() { continue; } if topic.contains(['+', '#', '\0']) || topic.len() > 65535 { problem = Some(format!("cannot send to topic '{}'", cut(topic, 80))); continue; } let h = crate::gpu::hash(m); let new = st.rows.insert(topic.clone(), h).is_some_and(|o| o != h); if fire || (new && cx.b("auto")) { hub.broadcast(mqtt_publish(topic, m.as_bytes(), retain)); } } } }
    else if (fire || changed) && let Some(b) = &body { match encode(&proto, &format, b) { Ok(b) => hub.broadcast(mask(b)), Err(e) => problem = Some(e) } }
    let status = hub.status(); let (o, e) = (st.h.table(head, keep), st.c.error()); cx.put(st); cx.info(status?); if let Some(p) = problem { return Err(p); } e?; Ok(o)
}
fn stream_format(cx: &Cx) -> Proto { if cx.m("format") == "lines" { Proto::Lines } else { Proto::Chunks } }
fn tcp_server(cx: &mut Cx) -> Res { connected(cx, true, |cx| Ok((listen_address(cx).into(), port(cx), stream_format(cx)))) }
fn tcp_client(cx: &mut Cx) -> Res { connected(cx, false, |cx| Ok((cx.s("host"), port(cx), stream_format(cx)))) }
fn ws_server(cx: &mut Cx) -> Res { connected(cx, true, |cx| Ok((listen_address(cx).into(), port(cx), Proto::WebSocket { path: String::new(), host: String::new(), any_site: cx.b("anysite") }))) }
fn ws_client(cx: &mut Cx) -> Res { connected(cx, false, |cx| ws_url(&cx.s("url"))) }
fn mqtt(cx: &mut Cx) -> Res { connected(cx, false, |cx| Ok((cx.s("host"), port(cx), Proto::Mqtt { user: cx.s("user"), password: cx.s("password"), topics: cx.s("topics").split_whitespace().take(200).map(String::from).collect() }))) }

// ---------- OSC and TUIO ----------
#[derive(Clone, Debug, PartialEq)] struct Osc { addr: String, args: Vec<rosc::OscType> }
fn osc_read(b: &[u8]) -> Vec<Osc> {
    fn flat(p: rosc::OscPacket, o: &mut Vec<Osc>) { match p { rosc::OscPacket::Message(m) => o.push(Osc { addr: m.addr, args: m.args }), rosc::OscPacket::Bundle(b) => for p in b.content { flat(p, o); } } }
    // Bundles inside bundles are decoded recursively, so refuse absurd depths before starting.
    if b.windows(8).filter(|w| *w == b"#bundle\0").count() > 64 { return vec![]; } let mut o = vec![]; if let Ok((_, p)) = rosc::decoder::decode_udp(b) { flat(p, &mut o); } o
}
fn osc_text(a: &rosc::OscType) -> String { use crate::graph::fmt_num; use rosc::OscType::*; match a { Int(i) => i.to_string(), Long(i) => i.to_string(), Float(f) => fmt_num(*f as f64), Double(f) => fmt_num(*f), String(s) => s.clone(), Bool(b) => (*b as u8).to_string(), Char(c) => c.to_string(), Blob(b) => to_hex(b), Nil => std::string::String::new(), Inf => "inf".into(), Midi(m) => format!("{} {} {} {}", m.port, m.status, m.data1, m.data2), a => format!("{a:?}") } }
/// Whole numbers travel as integers, others as floats, the rest as text.
fn osc_arg(s: &str) -> rosc::OscType { let t = s.trim(); if let Ok(i) = t.parse::<i32>() { return i.into(); } match t.parse::<f32>() { Ok(f) if f.is_finite() => f.into(), _ => s.to_string().into() } }
fn listen_udp(a: &str, p: u16) -> Result<UdpSocket, String> { let s = UdpSocket::bind((a, p)).map_err(|e| format!("cannot listen on {a}:{p}: {e}"))?; s.set_nonblocking(true).map_err(|e| e.to_string())?; Ok(s) }
fn datagrams(s: &UdpSocket) -> Vec<(Vec<u8>, SocketAddr)> { let (mut o, mut b) = (vec![], vec![0u8; 65536]); for _ in 0..1000 { match s.recv_from(&mut b) { Ok((n, a)) => o.push((b[..n].to_vec(), a)), Err(e) if e.kind() == ErrorKind::ConnectionRefused => {} Err(_) => break } } o }
#[derive(Default)] struct OscIn { k: Keep<UdpSocket>, c: Calls, h: History, clear: Pulse }
fn osc_in(cx: &mut Cx) -> Res {
    let keep = cx.i("keep").max(1) as usize; let mut st: Box<OscIn> = cx.take(); const H: &str = "time address values"; if st.clear.hit(cx.v("clear").num()) { st.h.clear(); }
    if !cx.b("on") { st.k.close(); let o = st.h.table(H, keep); cx.put(st); return Ok(o); }
    let (a, p, f, now) = (listen_address(cx), port(cx), cx.s("filter"), cx.e.abs_time); let d = match st.k.open(format!("{a}:{p}"), now, || listen_udp(a, p)) { Ok(s) => datagrams(s), Err(e) => { cx.put(st); return Err(e); } }; st.c.begin(cx);
    for (b, from) in d { for m in osc_read(&b) { if !crate::graph::glob_any(&f, &m.addr) { continue; }
        let vals: Vec<V> = m.args.iter().map(|a| { use rosc::OscType::*; match a { Int(i) => V::Int(*i as i64), Long(i) => V::Int(*i), Float(f) => V::Num(*f as f64), Double(f) => V::Num(*f), Bool(b) => V::Bool(*b), a => crate::py::s(osc_text(a)) } }).collect();
        st.c.call(cx, "received", &[crate::py::s(&m.addr), crate::py::list(vals), crate::py::s(from.to_string())]); let mut r = vec![format!("{now:.2}"), m.addr]; r.extend(m.args.iter().take(64).map(osc_text)); st.h.push(r); } }
    let (o, e) = (st.h.table(H, keep), st.c.error()); cx.put(st); e?; Ok(o)
}
#[derive(Default)] struct OscOut { k: Keep<UdpSocket>, send: Pulse, rows: HashMap<usize, u64>, addr: Option<(String, Receiver<Result<SocketAddr, String>>, Option<Result<SocketAddr, String>>)> }
fn osc_out(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let mut st: Box<OscOut> = cx.take(); let fire = st.send.hit(cx.v("send").num()); let auto = cx.b("auto"); let g = t.grid(); let rows = &g[(cx.b("header") as usize).min(g.len())..]; let mut due = vec![];
    for (i, r) in rows.iter().enumerate().take(2000) { let h = crate::gpu::hash(r); let new = st.rows.insert(i, h).is_some_and(|o| o != h); if (fire || (auto && new)) && r.first().is_some_and(|a| !a.trim().is_empty()) { due.push(r); } } let n = rows.len(); st.rows.retain(|k, _| *k < n);
    let key = format!("{}:{}", cx.s("host").trim(), port(cx)); let now = cx.e.abs_time;
    // Looking a name up can take seconds, so it happens elsewhere.
    if st.addr.as_ref().is_none_or(|a| a.0 != key) { let (tx, rx) = sync_channel(1); let k = key.clone(); std::thread::spawn(move || { let _ = tx.send(k.to_socket_addrs().map_err(|e| format!("{k}: {e}")).and_then(|mut a| a.find(|a| a.is_ipv4()).ok_or(format!("{k}: unknown host")))); }); st.addr = Some((key, rx, None)); }
    let a = st.addr.as_mut().unwrap(); if a.2.is_none() { a.2 = a.1.try_recv().ok(); } let to = a.2.clone(); if matches!(to, Some(Err(_))) && !due.is_empty() { st.addr = None; }
    let r = if due.is_empty() || cx.e.offline { Ok(0) } else { match to { None => Err("still looking up the address".to_string()), Some(Err(e)) => Err(e), Some(Ok(to)) => st.k.open("out".into(), now, || { let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?; s.set_nonblocking(true).map_err(|e| e.to_string())?; Ok(s) }).and_then(|s| { let mut n = 0; for r in due {
        let addr = r[0].trim(); let addr = if addr.starts_with('/') { addr.to_string() } else { format!("/{addr}") }; let b = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage { addr, args: r[1..].iter().map(|c| osc_arg(c)).collect() })).map_err(|e| format!("{e:?}"))?; match s.send_to(&b, to) { Err(e) if !matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::WouldBlock) => return Err(format!("{to}: {e}")), _ => n += 1 } } Ok(n) }) } };
    cx.put(st); let n = r?; if n > 0 { cx.info(format!("sent {n} messages")); } Ok(Out::Data(t))
}
/// Touches and objects of one sender and kind.
#[derive(Default)] struct Tuio { things: BTreeMap<(String, String, i64), Vec<f32>> }
impl Tuio {
    fn take(&mut self, from: &str, m: &Osc) {
        let Some(kind) = m.addr.strip_prefix("/tuio/2D") else { return }; if !matches!(kind, "cur" | "obj" | "blb") { return; } let Some(rosc::OscType::String(what)) = m.args.first() else { return };
        let v: Vec<f32> = m.args[1..].iter().map(|a| match a { rosc::OscType::Int(i) => *i as f32, rosc::OscType::Float(f) => finite(*f), _ => 0.0 }).collect(); let id = |a: &rosc::OscType| if let rosc::OscType::Int(i) = a { Some(*i as i64) } else { None };
        match what.as_str() { "alive" => { let live: std::collections::HashSet<i64> = m.args[1..].iter().filter_map(id).collect(); self.things.retain(|k, _| k.0 != from || k.1 != kind || live.contains(&k.2)); }
            "set" => { let Some(i) = m.args.get(1).and_then(id) else { return }; let k = (from.to_string(), kind.to_string(), i); if self.things.len() < 1000 || self.things.contains_key(&k) { self.things.insert(k, v[1..].to_vec()); } } _ => {} }
    }
    fn rows(&self, flip: bool) -> Rows {
        let f = |x: f32| crate::graph::fmt_num(x as f64); let mut o = vec![head("kind id marker x y angle width height")];
        for ((_, k, i), v) in &self.things { let g = |i: usize| v.get(i).copied().unwrap_or(0.0); let y = |y: f32| f(if flip { 1.0 - y } else { y }); let i = i.to_string();
            o.push(match k.as_str() { "cur" => vec!["touch".into(), i, String::new(), f(g(0)), y(g(1)), String::new(), String::new(), String::new()], "obj" => vec!["object".into(), i, f(g(0)), f(g(1)), y(g(2)), f(g(3).to_degrees()), String::new(), String::new()], _ => vec!["blob".into(), i, String::new(), f(g(0)), y(g(1)), f(g(2).to_degrees()), f(g(3)), f(g(4))] }); } o
    }
}
fn tuio(cx: &mut Cx) -> Res {
    if !cx.b("on") { return off(cx, "TUIO input"); } let (a, p, now) = (listen_address(cx), port(cx), cx.e.abs_time); let mut st: Box<(Keep<UdpSocket>, Tuio)> = cx.take();
    let r = st.0.open(format!("{a}:{p}"), now, || listen_udp(a, p)).map(|s| datagrams(s)); let r = r.map(|d| for (b, from) in d { for m in osc_read(&b) { st.1.take(&from.to_string(), &m); } }); let o = st.1.rows(cx.b("flip")); cx.put(st); r?; table(o)
}

const RECEIVED: &str = "# Optional: runs for every message. Whatever it returns is sent back.

def received(text, client):
    pass

def connected(client, address):
    pass

def disconnected(client):
    pass
";
const TOPIC: &str = "# Optional: runs for every message received.

def received(topic, text):
    pass
";
const OSC: &str = "# Optional: runs for every message received.

def received(address, values, sender):
    pass
";
const PAGE: &str = "# Answers web browsers. Return text for a page, a list or dictionary for JSON,
# or (status, type, text), for example (404, 'text/plain', 'nothing here').
# query is a dictionary: /size?x=2 gives {'x': '2'}. All its values are text.

def request(method, path, query, body):
    if path == '/':
        return '<h1>Hello from LoomenDesigner</h1>'
    return None
";
pub fn register(v: &mut Vec<OpDef>) {
    let n = "Network"; let o = |ty, help, f: CookFn| def(D, ty, n, help, f).active().tog("on", "Active", false);
    let talk = |d: OpDef| d.pulse("send", "Send input now").tog("auto", "Send input on change", false).int("keep", "Messages kept", 50, 1, 1000).pulse("clear", "Clear");
    const ANY: &str = "Allow pages from other sites";
    v.extend([
        talk(o("tcp_server", "Accepts TCP connections and exchanges text with all of them. The script can answer each message.", tcp_server).ins(0, 1).text(RECEIVED).listen().int("port", "Port", 7200, 1, 65535).menu("format", "Messages are", "lines text bytes").int("max", "Most connections", 16, 1, 64)),
        talk(o("tcp_client", "Connects to a TCP server and exchanges text. Reconnects by itself.", tcp_client).ins(0, 1).text(RECEIVED).str("host", "Host", "127.0.0.1").int("port", "Port", 7200, 1, 65535).menu("format", "Messages are", "lines text bytes")),
        talk(o("websocket_server", "Exchanges messages with web pages and other WebSocket clients.", ws_server).ins(0, 1).text(RECEIVED).listen().int("port", "Port", 9980, 1, 65535).int("max", "Most connections", 16, 1, 64).tog("anysite", ANY, false)),
        talk(o("websocket_client", "Connects to a WebSocket server, unencrypted (ws://). Reconnects by itself.", ws_client).ins(0, 1).text(RECEIVED).str("url", "Address", "ws://127.0.0.1:9980/")),
        o("web_server", "A small web server: your script answers each request, from any browser that can reach it.", web_server).text(PAGE).listen().int("port", "Port", 8080, 1, 65535).tog("anysite", ANY, false).int("keep", "Requests listed", 50, 1, 1000),
        talk(o("mqtt", "Receives and sends messages through an MQTT server. The input lists what to send: topic, message. The password is saved in the project as plain text, and nothing is encrypted.", mqtt).ins(0, 1).text(TOPIC).str("host", "Server", "127.0.0.1").int("port", "Port", 1883, 1, 65535).str("topics", "Receive topics", "").str("user", "User name", "").str("password", "Password", "").tog("retain", "Server keeps the last value", false)),
        o("osc_in_data", "Lists OSC messages with all their values, text included.", osc_in).text(OSC).listen().int("port", "Port", 7000, 1, 65535).str("filter", "Addresses", "*").int("keep", "Messages kept", 50, 1, 1000).pulse("clear", "Clear"),
        def(D, "osc_out_data", n, "Sends each row as an OSC message: address, then values.", osc_out).ins(1, 1).active().str("host", "Host", "127.0.0.1").int("port", "Port", 7001, 1, 65535).tog("header", "First row is a header", false).pulse("send", "Send all now").tog("auto", "Send changed rows", false),
        o("tuio_in", "Touches, objects and blobs from a multi-touch table that speaks TUIO 1.1.", tuio).listen().int("port", "Port", 3333, 1, 65535).tog("flip", "Y points up", true),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::*;
    fn says(e: &Engine, m: &str) -> bool { e.log.iter().any(|l| l.1 == m) }
    fn ask(port: f64, req: &str) -> String { let mut s = TcpStream::connect(("127.0.0.1", port as u16)).unwrap(); s.set_read_timeout(Some(Duration::from_secs(8))).unwrap(); s.write_all(req.as_bytes()).unwrap(); let mut o = String::new(); let _ = s.read_to_string(&mut o); o }

    #[test] fn building_blocks() {
        assert_eq!(to_hex(&sha1(b"abc")).replace(' ', ""), "a9993e364706816aba3e25717850c26c9cd0d89d"); assert_eq!(to_hex(&sha1(&[b'a'; 119])).len(), 59); assert_eq!((base64(b"M"), base64(b"Ma"), base64(b"Man")), ("TQ==".into(), "TWE=".into(), "TWFu".into()));
        assert_eq!(ws_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", "the example in RFC 6455");
        assert_eq!(unescape("a%20b+c%zz%", true), "a b c%zz%"); assert_eq!(unescape("%é", false), "%é"); assert_eq!(from_hex("01 fF").unwrap(), [1, 255]); assert!(from_hex("1").is_err() && from_hex("zz").is_err() && from_hex("é").is_err());
        let u = |s: &str| ws_url(s).map(|(h, p, w)| (h, p, if let Proto::WebSocket { path, .. } = w { path } else { String::new() })); assert_eq!(u("ws://a.b:81/x?y=1").unwrap(), ("a.b".into(), 81, "/x?y=1".into())); assert_eq!(u("WS://[::1]:9").unwrap(), ("::1".into(), 9, "/".into())); assert_eq!(u("ws://h?q").unwrap(), ("h".into(), 80, "/?q".into())); for b in ["wss://a", "http://a", "", "ws://", "ws://a:99999", "ws://a b", "ws://a\r\nX: y", "é"] { assert!(u(b).is_err(), "{b}"); }
        assert_eq!(mqtt_packet(0x30, vec![0; 321])[..3], [0x30, 0xc1, 0x02]); assert_eq!(mqtt_read(&mut &mqtt_packet(0x30, vec![7; 20000])[..]).unwrap(), (0x30, vec![7; 20000]));
    }
    #[test] fn sites() {
        let ok = |h: &[(&str, &str)]| same_site(&h.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>());
        assert!(ok(&[("host", "127.0.0.1:80")]) && ok(&[("host", "localhost:80"), ("origin", "http://127.0.0.1:5")]) && ok(&[("host", "192.168.1.4:80"), ("origin", "http://192.168.1.4")]) && ok(&[("host", "[::1]:80")]));
        assert!(!ok(&[]) && !ok(&[("host", "evil.com")]) && !ok(&[("host", "localhost"), ("origin", "https://evil.com")]) && !ok(&[("host", "localhost"), ("origin", "null")]) && !ok(&[("host", "localhost"), ("sec-fetch-site", "cross-site")]) && !ok(&[("host", "192.168.1.4"), ("origin", "http://localhost")]));
    }
    #[test] fn tcp_and_websocket() {
        for (server, client) in [("tcp_server", "tcp_client"), ("websocket_server", "websocket_client")] {
            let mut e = eng(); let p = free_port(); let t = add(&mut e, "text", &[]); code(&mut e, t, "héllo"); let (s, c) = (add(&mut e, server, &[]), add(&mut e, client, &[t])); setn(&mut e, s, "port", p);
            if server == "tcp_server" { setn(&mut e, c, "port", p); } else { txt(&mut e, c, "url", &format!("ws://127.0.0.1:{p}/")); }
            code(&mut e, s, "def received(text, client):\n    return 'echo ' + text\ndef connected(client, address):\n    print('in', client)\ndef disconnected(client):\n    print('out', client)"); code(&mut e, c, "def received(text, client):\n    print('client got', text)");
            setn(&mut e, s, "on", 1.0); setn(&mut e, c, "on", 1.0); until(&mut e, "connect", |e| says(e, "in 1") && e.rt[&c].info == "connected"); e.pulse(c, "send"); until(&mut e, "echo", |e| says(e, "client got echo héllo")); assert!(text(&mut e, s).ends_with("héllo")); assert_eq!(e.rt[&s].info, "1 connected");
            // Changing the text sends it by itself; long messages use the larger frame sizes.
            setn(&mut e, c, "auto", 1.0); for n in [300usize, 70_000] { let long = "x".repeat(n); code(&mut e, t, &long); until(&mut e, "long", |e| says(e, &format!("client got echo {long}"))); }
            setn(&mut e, c, "on", 0.0); until(&mut e, "leave", |e| says(e, "out 1")); setn(&mut e, s, "on", 0.0); tick(&mut e); assert!(TcpListener::bind(("127.0.0.1", p as u16)).is_ok(), "the port is free again");
            setn(&mut e, c, "on", 1.0); until(&mut e, "refused", |e| e.error(c).is_some()); setn(&mut e, s, "on", 1.0); until(&mut e, "reconnect", |e| says(e, "in 1") && e.error(c).is_none() && e.rt[&c].info == "connected");
        }
    }
    #[test] fn limits() {
        // Too many connections, an endless line, and frames that break the rules.
        let p = free_port() as u16; let mut h = Hub::serve("127.0.0.1", p, Proto::Lines, 2).unwrap(); let c: Vec<TcpStream> = (0..5).map(|_| TcpStream::connect(("127.0.0.1", p)).unwrap()).collect(); std::thread::sleep(Duration::from_millis(200)); assert_eq!(h.count(), 2);
        let mut w = c[0].try_clone().unwrap(); w.set_write_timeout(Some(Duration::from_secs(5))).unwrap(); let _ = w.write_all(&vec![b'a'; MAX_MESSAGE + 10]); let end = Instant::now() + Duration::from_secs(5); let mut closed = false; while !closed && Instant::now() < end { closed = h.poll(100).iter().any(|e| matches!(e, Ev::Close(_))); std::thread::sleep(Duration::from_millis(5)); } assert!(closed); drop(h);
        let p = free_port() as u16; let mut h = Hub::serve("127.0.0.1", p, Proto::WebSocket { path: String::new(), host: String::new(), any_site: false }, 8).unwrap();
        let open = || { let mut s = TcpStream::connect(("127.0.0.1", p)).unwrap(); s.set_read_timeout(Some(Duration::from_secs(5))).unwrap(); write!(s, "GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap(); let mut r = BufReader::new(s.try_clone().unwrap()); assert!(read_head(&mut r).unwrap().0.contains("101")); (s, r) };
        let end = |r: &mut BufReader<TcpStream>| { let mut o = vec![]; let _ = r.read_to_end(&mut o); u16::from_be_bytes([o[2], o[3]]) };
        let (mut s, mut r) = open(); s.write_all(&ws_frame(1, b"x", false)).unwrap(); assert_eq!(end(&mut r), 1002, "unmasked"); let (mut s, mut r) = open(); s.write_all(&[0x81, 0xff, 0, 0, 0, 1, 0, 0, 0, 0]).unwrap(); assert_eq!(end(&mut r), 1009, "4 GB"); let (mut s, mut r) = open(); s.write_all(&ws_frame(1, &[0xff], true)).unwrap(); assert_eq!(end(&mut r), 1007, "not text"); h.poll(100);
        // A message in pieces with a ping between them.
        let (mut s, mut r) = open(); let mut a = ws_frame(1, b"he", true); a[0] = 1; let mut b = ws_frame(0, b"y", true); b[0] = 0x80; s.write_all(&a).unwrap(); s.write_all(&ws_frame(9, b"p", true)).unwrap(); s.write_all(&b).unwrap(); let mut o = [0; 3]; r.read_exact(&mut o).unwrap(); assert_eq!(o, [0x8a, 1, b'p']); std::thread::sleep(Duration::from_millis(100)); assert!(h.poll(100).iter().any(|e| matches!(e, Ev::Msg(m) if m.data == b"hey")));
    }
    #[test] fn web() {
        let mut e = eng(); let p = free_port(); let w = add(&mut e, "web_server", &[]); setn(&mut e, w, "port", p); setn(&mut e, w, "on", 1.0); tick(&mut e); assert_eq!(e.error(w), None);
        code(&mut e, w, "def request(method, path, query, body):\n    if path == '/json':\n        return {'a': [1, 2.5, None], 'q': query.get('x', '')}\n    if path == '/teapot':\n        return (418, 'text/plain\\r\\nX-Bad: 1', 'short')\n    if path == '/oops':\n        return 1 / 0\n    if path == '/a b':\n        return method + body\n    return None");
        let mut get = |req: String| { let j = std::thread::spawn(move || ask(p, &req)); until(&mut e, "answer", |_| j.is_finished()); j.join().unwrap() }; let g = |path: &str| format!("GET {path} HTTP/1.1\r\nHost: localhost:{p}\r\n\r\n");
        let r = get(g("/json?x=1%262")); assert!(r.starts_with("HTTP/1.1 200 OK") && r.contains("application/json") && r.ends_with(r#"{"a":[1,2.5,null],"q":"1&2"}"#), "{r}"); let r = get(g("/teapot")); assert!(r.starts_with("HTTP/1.1 418") && !r.contains("\nX-Bad") && r.ends_with("short"), "{r}"); assert!(get(g("/none")).starts_with("HTTP/1.1 404"));
        let r = get(g("/oops")); assert!(r.starts_with("HTTP/1.1 500") && !r.contains("division"), "{r}"); assert!(get(format!("POST /a%20b HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 3\r\n\r\nxyz")).ends_with("POSTxyz")); assert!(get(format!("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n")).starts_with("HTTP/1.1 403")); assert!(get(format!("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 99999999\r\n\r\n")).starts_with("HTTP/1.1 413")); assert!(get("nonsense\r\n\r\n".into()).starts_with("HTTP/1.1 400"));
        code(&mut e, w, "def request(m, p, q, b):\n    return 'fine'"); tick(&mut e); assert_eq!(e.error(w), None); assert!(text(&mut e, w).contains("/json,200"));
    }
    #[test] fn mqtt_broker() {
        // Just enough of a server to check both directions.
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let p = l.local_addr().unwrap().port() as f64;
        std::thread::spawn(move || { let (mut s, _) = l.accept().unwrap(); let (k, d) = mqtt_read(&mut s).unwrap(); assert_eq!((k, &d[..10]), (0x10, &b"\0\x04MQTT\x04\xc2\0\x3c"[..])); assert!(d.ends_with(b"\0\x01u\0\x02pw")); s.write_all(&[0x20, 2, 0, 0]).unwrap(); let (k, d) = mqtt_read(&mut s).unwrap(); assert_eq!((k, &d[..]), (0x82, &b"\0\x01\0\x03a/#\0\0\x01b\0"[..])); s.write_all(&[0x90, 4, 0, 1, 0, 0]).unwrap(); s.write_all(&mqtt_publish("a/x", b"21.5", false)).unwrap();
            loop { let Ok((k, d)) = mqtt_read(&mut s) else { return }; if k >> 4 == 3 { let mut r = b"\0\x01b".to_vec(); r.extend([0, 9]); r.extend(&d[2..]); r.push(b'0' + (k & 1)); s.write_all(&mqtt_packet(0x32, r)).unwrap(); assert_eq!(mqtt_read(&mut s).unwrap(), (0x40, vec![0, 9])); } } });
        let mut e = eng(); let t = add(&mut e, "table", &[]); code(&mut e, t, "lamp\ton\nfan\t3"); let m = add(&mut e, "mqtt", &[t]); for (n, v) in [("topics", "a/# b"), ("user", "u"), ("password", "pw")] { txt(&mut e, m, n, v); } setn(&mut e, m, "port", p); setn(&mut e, m, "auto", 1.0); setn(&mut e, m, "retain", 1.0); code(&mut e, m, "def received(topic, text):\n    print(topic, text)"); setn(&mut e, m, "on", 1.0);
        until(&mut e, "message", |e| says(e, "a/x 21.5")); code(&mut e, t, "lamp\toff\nfan\t3"); until(&mut e, "publish", |e| says(e, "b lampoff1")); assert!(!e.log.iter().any(|l| l.1.contains("fan")), "only what changed"); assert_eq!(e.error(m), None);
        code(&mut e, t, "bad/#\tx"); e.pulse(m, "send"); tick(&mut e); assert!(e.error(m).unwrap().contains("bad/#"));
    }
    #[test] fn osc_tables() {
        let mut e = eng(); let p = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() as f64; let t = add(&mut e, "table", &[]); code(&mut e, t, "/a\t1\t2.5\thi there\nb\t-3"); let (i, o) = (add(&mut e, "osc_in_data", &[]), add(&mut e, "osc_out_data", &[t])); setn(&mut e, i, "port", p); setn(&mut e, o, "port", p); setn(&mut e, i, "on", 1.0); code(&mut e, i, "def received(address, values, sender):\n    print(address, values)"); for _ in 0..5 { tick(&mut e); std::thread::sleep(Duration::from_millis(5)); }
        e.pulse(o, "send"); until(&mut e, "osc", |e| says(e, "/a [1, 2.5, 'hi there']") && says(e, "/b [-3]")); assert_eq!(e.error(o), None); assert!(text(&mut e, i).contains("/a,1,2.5,hi there"));
        let deep = { let mut b = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage { addr: "/x".into(), args: vec![] })).unwrap(); for _ in 0..500 { let mut o = b"#bundle\0\0\0\0\0\0\0\0\x01".to_vec(); o.extend((b.len() as u32).to_be_bytes()); o.extend(&b); b = o; } b }; assert!(osc_read(&deep).is_empty());
    }
    #[test] fn tuio_frames() {
        use rosc::OscType::*; let m = |a: &str, v: Vec<rosc::OscType>| Osc { addr: a.into(), args: v }; let s = |x: &str| String(x.to_string()); let mut t = Tuio::default(); let c = "/tuio/2Dcur";
        t.take("p", &m(c, vec![s("alive"), Int(4), Int(5)])); t.take("p", &m(c, vec![s("set"), Int(4), Float(0.25), Float(0.75), Float(0.0), Float(0.0), Float(0.0)])); t.take("p", &m(c, vec![s("set"), Int(5), Float(f32::NAN)])); t.take("p", &m("/tuio/2Dobj", vec![s("set"), Int(9), Int(33), Float(0.5), Float(0.5), Float(std::f32::consts::PI)])); t.take("p", &m(c, vec![s("set")])); t.take("p", &m(c, vec![])); t.take("p", &m("/other", vec![s("set")]));
        let r = t.rows(true); assert_eq!(r.len(), 4); assert_eq!(r[1], ["touch", "4", "", "0.25", "0.25", "", "", ""]); assert_eq!(r[3][..6], ["object", "9", "33", "0.5", "0.5", "180"]); t.take("p", &m(c, vec![s("alive"), Int(5)])); assert_eq!(t.rows(true).len(), 3); t.take("q", &m(c, vec![s("alive")])); assert_eq!(t.rows(true).len(), 3, "another sender does not remove them");
    }
}
