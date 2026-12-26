//! Data operators: tables, text, files, network and event scripts.
use super::*;
use crate::data::*;
use crate::engine::HostCx;
use crate::graph::{NodeId, fmt_num, glob_any};
use crate::py::{self, V};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const D: Family = Family::Data;
const MAX_BYTES: u64 = 4 << 20;
const MAX_FILE: u64 = 64 << 20;
const MAX_ROWS: usize = 200_000;
type Rows = Vec<Vec<String>>;

fn table(rows: Rows) -> Res { Ok(Out::Data(Arc::new(Table::from_rows(rows)))) }
fn words(t: impl Into<String>) -> Res { Ok(Out::Data(Arc::new(Table::from_text(t)))) }
fn grid(cx: &Cx, i: usize) -> Rows { cx.data(i).map_or(vec![], |t| t.grid()) }
fn st(s: &str) -> String { s.to_string() }
/// A pulse parameter that fired since the last cook. A freshly loaded project never fires.
#[derive(Default)] struct Pulse(Option<f64>);
impl Pulse { fn hit(&mut self, v: f64) -> bool { self.0.replace(v).is_some_and(|o| o != v) } }
fn numeric(s: &str) -> Option<f64> { s.trim().parse::<f64>().ok().filter(|n| n.is_finite()) }
/// Column by header name or index.
fn column(g: &Rows, c: &str, header: bool) -> Result<usize, String> {
    if header && let Some(i) = g.first().and_then(|r| r.iter().position(|h| h == c)) { return Ok(i); }
    let i = c.trim().parse::<i64>().map_err(|_| format!("no column '{c}'"))?;
    let n = g.iter().map(|r| r.len()).max().unwrap_or(0) as i64;
    let k = if i < 0 { i + n } else { i };
    if k >= 0 && k < n { Ok(k as usize) } else { Err(format!("column {i} is out of range")) }
}

// ---------- editing ----------
fn table_op(cx: &mut Cx) -> Res { Ok(Out::Data(Arc::new(Table::parse(&cx.node().text)))) }
fn text_op(cx: &mut Cx) -> Res { words(cx.node().text.clone()) }
/// Text with {expressions} filled in, by way of an f-string.
fn template(cx: &mut Cx) -> Res {
    let t = cx.node().text.clone(); let id = cx.id;
    if t.is_empty() { return words(""); }
    if t.contains("'''") { return Err("the text cannot contain three quotes in a row".into()); }
    // A final quote would run into the closing ones.
    let v = cx.e.eval(id, &format!("rf'''{t}\n'''"))?;
    let mut s = HostCx { e: cx.e, me: id }.show(&v); s.pop(); words(s)
}
fn merge(cx: &mut Cx) -> Res {
    let ts: Vec<Rows> = (0..cx.ins.len()).map(|i| grid(cx, i)).filter(|g| !g.is_empty()).collect();
    let mut out: Rows = vec![];
    match cx.m("by") {
        "columns" => for g in ts { let w = out.iter().map(|r| r.len()).max().unwrap_or(0); for (i, r) in g.into_iter().enumerate() { if out.len() <= i { out.push(vec![]); } out[i].resize(w, String::new()); out[i].extend(r); } },
        "names" => { for g in ts { let Some(h) = g.first() else { continue }; if out.is_empty() { out.push(vec![]); } let map: Vec<usize> = h.iter().map(|n| out[0].iter().position(|k| k == n).unwrap_or_else(|| { out[0].push(n.clone()); out[0].len() - 1 })).collect(); for r in &g[1..] { let mut o = vec![String::new(); out[0].len()]; for (c, k) in r.iter().zip(&map) { o[*k] = c.clone(); } out.push(o); } } let w = out.first().map_or(0, |r| r.len()); for r in &mut out { r.resize(w, String::new()); } }
        _ => for (i, g) in ts.into_iter().enumerate() { out.extend(g.into_iter().skip((i > 0 && cx.b("header")) as usize)); },
    }
    table(out)
}
fn transpose(cx: &mut Cx) -> Res { let g = grid(cx, 0); let w = g.iter().map(|r| r.len()).max().unwrap_or(0); table((0..w).map(|c| g.iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect()).collect()) }
fn insert(cx: &mut Cx) -> Res {
    let mut g = grid(cx, 0);
    let s = cx.s("values"); let v: Vec<String> = if s.contains(',') { s.split(',').map(|x| x.trim().to_string()).collect() } else { s.split_whitespace().map(String::from).collect() };
    let at = |n: usize| { let i = cx.i("index"); if i < 0 { n } else { (i as usize).min(n) } };
    if cx.m("what") == "row" { let k = at(g.len()); g.insert(k, v); } else {
        let w = g.iter().map(|r| r.len()).max().unwrap_or(0); let k = at(w);
        while g.len() < v.len() { g.push(vec![]); }
        for (i, r) in g.iter_mut().enumerate() { r.resize(w, String::new()); r.insert(k, v.get(i).or(v.last()).cloned().unwrap_or_default()); }
    }
    table(g)
}
fn reorder(cx: &mut Cx) -> Res {
    let g = grid(cx, 0); let header = cx.b("header"); let w = g.iter().map(|r| r.len()).max().unwrap_or(0);
    let pick = cx.s("cols"); let mut cols = vec![];
    for p in pick.split_whitespace() {
        if p.contains(['*', '?']) { let h = g.first().cloned().unwrap_or_default(); cols.extend((0..w).filter(|i| h.get(*i).is_some_and(|n| glob_any(p, n)) && !cols.contains(i)).collect::<Vec<_>>()); }
        else { cols.push(column(&g, p, header)?); }
    }
    let (a, b) = (cx.i("first").max(0) as usize, cx.i("last")); let names = cx.s("rows");
    let k = header as usize;
    let rows = g.iter().enumerate().filter(|(i, r)| (header && *i == 0) || (*i >= a + k && (b < 0 || *i <= b as usize + k) && glob_any(&names, r.first().map_or("", |s| s)))).map(|(_, r)| cols.iter().map(|c| r.get(*c).cloned().unwrap_or_default()).collect()).collect();
    table(rows)
}
fn sort(cx: &mut Cx) -> Res {
    let mut g = grid(cx, 0); if g.is_empty() { return table(g); }
    let header = cx.b("header"); let c = column(&g, &cx.s("by"), header)?;
    let head = if header { Some(g.remove(0)) } else { None };
    let k = |r: &Vec<String>| r.get(c).cloned().unwrap_or_default();
    // Numbers sort by value and come before text.
    g.sort_by(|a, b| { let (a, b) = (k(a), k(b)); match (numeric(&a), numeric(&b)) { (Some(x), Some(y)) => x.total_cmp(&y), (Some(_), None) => std::cmp::Ordering::Less, (None, Some(_)) => std::cmp::Ordering::Greater, _ => a.cmp(&b) } });
    if cx.b("unique") { g.dedup_by(|a, b| k(a) == k(b)); }
    if cx.b("reverse") { g.reverse(); }
    if let Some(h) = head { g.insert(0, h); }
    table(g)
}
fn filter(cx: &mut Cx) -> Res {
    let g = grid(cx, 0); let e = cx.s("keep"); let header = cx.b("header"); let id = cx.id;
    if e.trim().is_empty() { return table(g); }
    py::parse_expr(&e)?;
    let m = py::exec(&py::parse(&format!("def keep(row, i):\n    return ({})\n", e.trim()))?, &mut HostCx { e: cx.e, me: id })?;
    let head = if header { g.first().cloned() } else { None };
    let mut out: Rows = head.iter().cloned().collect();
    for (i, r) in g.iter().skip(header as usize).enumerate() {
        let cell = |s: &String| numeric(s).map_or_else(|| py::s(s), V::Num);
        let row = match &head { Some(h) => V::Dict(Rc::new(std::cell::RefCell::new(h.iter().zip(r).map(|(n, c)| (py::s(n), cell(c))).collect()))), None => py::list(r.iter().map(cell).collect()) };
        let v = py::call(&m, "keep", &[row, V::Int(i as i64)], &mut HostCx { e: cx.e, me: id }).map_err(|x| format!("row {i}: {}", x.trim_start_matches("line 2: ")))?;
        if match v { V::Bool(b) => b, V::None => false, V::Str(s) => !s.is_empty(), v => HostCx { e: cx.e, me: id }.to_num(&v)? != 0.0 } { out.push(r.clone()); }
    }
    table(out)
}
fn substitute(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let (a, b) = (cx.s("find"), cx.s("replace"));
    if a.is_empty() { return Ok(Out::Data(t)); }
    let whole = cx.b("whole");
    let f = |s: &str| if whole { if glob_any(&a, s) { b.clone() } else { s.to_string() } } else { s.replace(&a, &b) };
    if t.is_text { return words(if whole { t.text.lines().map(f).collect::<Vec<_>>().join("\n") } else { f(&t.text) }); }
    table(t.rows.iter().map(|r| r.iter().map(|c| f(c)).collect()).collect())
}
fn separator(s: &str) -> String { s.replace("\\t", "\t").replace("\\n", "\n") }
fn convert(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let sep = separator(&cx.s("sep"));
    match cx.m("to") {
        "text" => words(t.grid().iter().map(|r| r.join(&sep)).collect::<Vec<_>>().join("\n")), "csv" => words(t.to_csv()),
        _ => { let s = if t.is_text { t.text.clone() } else { t.to_text() }; if sep.is_empty() { return table(s.lines().map(|l| l.split_whitespace().map(String::from).collect()).collect()); } if sep == "\t" || sep == "," { let p = if s.lines().next().is_some_and(|l| l.contains(&sep)) { Table::parse(&s).rows } else { s.lines().map(|l| vec![l.to_string()]).collect() }; return table(p); } table(s.lines().map(|l| l.split(&sep).map(|c| c.trim().to_string()).collect()).collect()) }
    }
}
fn evaluate(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let id = cx.id; let keep = cx.b("keep"); let skip = cx.b("header") as usize;
    let mut g = t.grid();
    for (y, r) in g.iter_mut().enumerate().skip(skip) { for (x, c) in r.iter_mut().enumerate() {
        if c.trim().is_empty() || numeric(c).is_some() { continue; }
        match cx.e.eval(id, c) { Ok(V::Num(n)) => *c = fmt_num(n), Ok(v) => *c = HostCx { e: cx.e, me: id }.show(&v), Err(_) if keep => {} Err(e) => return Err(format!("cell {y}, {x}: {}", e.trim_start_matches("line 1: "))) }
    } }
    if t.is_text { words(g.into_iter().map(|r| r.concat()).collect::<Vec<_>>().join("\n")) } else { table(g) }
}

// ---------- JSON ----------
fn jstr(v: &serde_json::Value) -> String { match v { serde_json::Value::String(s) => s.clone(), serde_json::Value::Null => String::new(), v => v.to_string() } }
pub fn json_rows(text: &str, path: &str) -> Result<Table, String> {
    use serde_json::Value as J;
    let root: J = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let mut v = &root;
    for k in path.replace('[', ".").replace(']', "").split('.').filter(|k| !k.is_empty()) {
        v = match v { J::Array(a) => { let i: i64 = k.parse().map_err(|_| format!("'{k}' is not an item number"))?; a.get(if i < 0 { (i + a.len() as i64).max(0) } else { i } as usize) } J::Object(o) => o.get(k), _ => None }.ok_or_else(|| format!("nothing at '{k}'"))?;
    }
    Ok(match v {
        J::Object(o) => Table::from_rows(o.iter().map(|(k, v)| vec![k.clone(), jstr(v)]).collect()),
        J::Array(a) if !a.is_empty() && a.iter().all(|x| x.is_object()) => {
            let mut head: Vec<String> = vec![]; for o in a { for k in o.as_object().unwrap().keys() { if !head.contains(k) { head.push(k.clone()); } } }
            let mut r = vec![head.clone()]; r.extend(a.iter().map(|o| head.iter().map(|k| o.get(k).map_or(String::new(), jstr)).collect())); Table::from_rows(r)
        }
        J::Array(a) => Table::from_rows(a.iter().map(|x| match x { J::Array(c) => c.iter().map(jstr).collect(), x => vec![jstr(x)] }).collect()),
        v => Table::from_text(jstr(v)),
    })
}
fn json(cx: &mut Cx) -> Res { let t = cx.data(0).cloned().ok_or("connect data")?; json_rows(&t.to_text(), &cx.s("path")).map(|t| Out::Data(Arc::new(t))) }

// ---------- files ----------
fn file_in(cx: &mut Cx) -> Res {
    let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a file".into()); }
    let f = cx.e.file(&p); let err = |e: std::io::Error| format!("{p}: {e}");
    let m = std::fs::metadata(&f).map_err(err)?;
    if !m.is_file() { return Err(format!("{p} is not a file")); }
    if m.len() > MAX_FILE { return Err(format!("{p} is larger than 64 MB")); }
    let s = String::from_utf8_lossy(&std::fs::read(&f).map_err(err)?).into_owned();
    let tab = match cx.m("read") { "table" => true, "text" => false, _ => matches!(f.extension().and_then(|e| e.to_str()), Some("csv" | "tsv" | "tab")) };
    Ok(Out::Data(Arc::new(if tab { Table::parse(&s) } else { Table::from_text(s) })))
}
#[derive(Default)] struct FileOut { p: Pulse, last: Option<u64> }
fn file_out(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?;
    let mut s: Box<FileOut> = cx.take();
    let body = if cx.s("file").to_lowercase().ends_with(".csv") { t.to_csv() } else { t.to_text() };
    let h = crate::gpu::hash(&body);
    let hit = s.p.hit(cx.v("write").num()) || (cx.b("auto") && s.last.is_some_and(|l| l != h));
    s.last = Some(h); cx.put(s);
    if hit {
        let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a file".into()); }
        let f = cx.e.file(&p); std::fs::write(&f, body).map_err(|e| format!("{}: {e}", f.display()))?; cx.info(format!("saved {}", f.display()));
    }
    Ok(Out::Data(t))
}
fn folder(cx: &mut Cx) -> Res {
    let p = cx.s("folder"); let dir = cx.e.file(&p); let (pat, deep, what) = (cx.s("pattern"), cx.b("recursive"), cx.m("list").to_string());
    let mut out = vec![vec![st("name"), st("path"), st("extension"), st("size"), st("modified")]];
    let mut todo = vec![(dir, 0)];
    while let Some((d, depth)) = todo.pop() {
        let rd = match std::fs::read_dir(&d) { Ok(r) => r, Err(e) if depth == 0 => return Err(format!("{}: {e}", d.display())), Err(_) => continue };
        let mut es: Vec<_> = rd.flatten().collect(); es.sort_by_key(|e| e.file_name());
        for e in es {
            // `file_type` does not follow links, so a link loop cannot trap us.
            let Ok(ft) = e.file_type() else { continue }; let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() && deep && depth < 32 { todo.push((e.path(), depth + 1)); }
            let is_dir = e.path().is_dir();
            if (what == "files" && is_dir) || (what == "folders" && !is_dir) || !glob_any(&pat, &name) { continue; }
            let m = e.metadata().ok();
            out.push(vec![name, e.path().to_string_lossy().into_owned(), e.path().extension().map_or(String::new(), |x| x.to_string_lossy().into_owned()), m.as_ref().map_or(0, |m| m.len()).to_string(), m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs()).to_string()]);
            if out.len() > 5000 { cx.info("stopped after 5000 entries".into()); return table(out); }
        }
    }
    table(out)
}

// ---------- network ----------
#[derive(Default)] struct Web { p: Pulse, rx: Option<Receiver<Result<String, String>>>, body: String, err: Option<String>, at: Option<Instant> }
fn fetch(url: &str, secs: f32) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs_f32(secs))).build().into();
    let mut r = agent.get(url).call().map_err(|e| e.to_string())?;
    let b = r.body_mut().with_config().limit(MAX_BYTES).read_to_vec().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}
fn web(cx: &mut Cx) -> Res {
    let mut s: Box<Web> = cx.take();
    let url = cx.s("url").trim().to_string();
    if let Some(rx) = &s.rx { match rx.try_recv() { Ok(r) => { s.rx = None; match r { Ok(b) => { cx.info(format!("{} bytes", b.len())); s.body = b; s.err = None; } Err(e) => s.err = Some(e) } } Err(std::sync::mpsc::TryRecvError::Disconnected) => { s.rx = None; s.err = Some("the request was lost".into()); } _ => {} } }
    let hit = s.p.hit(cx.v("fetch").num());
    // Repeating also waits for a first manual fetch, so opening a project never contacts anyone.
    let due = cx.b("repeat") && s.at.is_some_and(|t| t.elapsed().as_secs_f32() >= cx.f("interval").max(1.0));
    if (hit || due) && s.rx.is_none() {
        s.at = Some(Instant::now());
        let low = url.to_lowercase();
        if low.starts_with("http://") || low.starts_with("https://") {
            let (tx, rx) = channel(); let secs = cx.f("timeout").clamp(1.0, 120.0);
            std::thread::spawn(move || { let _ = tx.send(fetch(&url, secs)); }); s.rx = Some(rx); cx.info("fetching".into());
        } else { s.err = Some("the address must start with http:// or https://".into()); }
    }
    let r = match &s.err { Some(e) => Err(e.clone()), None => words(s.body.clone()) };
    cx.put(s); r
}
#[derive(Default)] struct Udp { key: String, sock: Option<std::net::UdpSocket>, rows: std::collections::VecDeque<Vec<String>>, ev: Ev, p: Pulse, last: Option<u64> }
fn udp_in(cx: &mut Cx) -> Res {
    let mut s: Box<Udp> = cx.take();
    if !cx.b("on") { s.sock = None; s.key.clear(); let r: Rows = s.rows.iter().cloned().collect(); cx.put(s); return table(r); }
    let key = format!("{}:{}", cx.s("address"), cx.i("port"));
    if s.key != key {
        s.sock = None;
        match std::net::UdpSocket::bind(&key).and_then(|k| k.set_nonblocking(true).map(|_| k)) { Ok(k) => { s.sock = Some(k); s.key = key; } Err(e) => { cx.put(s); return Err(format!("{key}: {e}")); } }
    }
    if s.p.hit(cx.v("clear").num()) { s.rows.clear(); }
    let mut buf = vec![0u8; 65536]; let mut got = vec![];
    for _ in 0..256 { let Some(k) = &s.sock else { break }; match k.recv_from(&mut buf) { Ok((n, a)) => got.push((String::from_utf8_lossy(&buf[..n]).into_owned(), a.to_string())), Err(_) => break } }
    s.ev.begin(cx);
    for (t, a) in got { s.ev.call(cx, "received", &[py::s(&t), py::s(&a)]); s.rows.push_back(vec![a, t]); }
    let keep = cx.i("keep").max(1) as usize; while s.rows.len() > keep { s.rows.pop_front(); }
    let (r, e) = (s.rows.iter().cloned().collect::<Rows>(), s.ev.error()); cx.put(s); e?; table(r)
}
fn udp_out(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let mut s: Box<Udp> = cx.take();
    let body = t.to_text(); let h = crate::gpu::hash(&body);
    let hit = s.p.hit(cx.v("send").num()) || (cx.b("auto") && s.last.is_some_and(|l| l != h)); s.last = Some(h);
    let mut r = Ok(());
    if hit {
        let to = format!("{}:{}", cx.s("address"), cx.i("port"));
        if s.sock.is_none() { s.sock = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|k| k.set_nonblocking(true).map(|_| k)).ok(); }
        r = match &s.sock { Some(k) => k.send_to(body.as_bytes(), &to).map(|_| ()).map_err(|e| format!("{to}: {e}")), None => Err("no network socket available".into()) };
        if r.is_ok() { cx.info(format!("sent {} bytes to {to}", body.len())); }
    }
    cx.put(s); r?; Ok(Out::Data(t))
}

// ---------- information ----------
fn signal_to(cx: &mut Cx) -> Res {
    let s = cx.sig(0).cloned().ok_or("connect a signal")?; let n = s.len(); let from = if cx.m("samples") == "latest" { n.saturating_sub(1) } else { n.saturating_sub(MAX_ROWS) };
    let f = |x: &f32| fmt_num(*x as f64); let names = cx.b("names");
    if cx.m("layout") == "columns" { let mut r: Rows = vec![]; if names { r.push(s.ch.iter().map(|c| c.name.clone()).collect()); } r.extend((from..n).map(|i| s.ch.iter().map(|c| c.v.get(i).map_or(String::new(), f)).collect())); table(r) }
    else { table(s.ch.iter().map(|c| { let mut r = vec![]; if names { r.push(c.name.clone()); } r.extend(c.v.iter().skip(from).map(f)); r }).collect()) }
}
fn mesh_to(cx: &mut Cx) -> Res {
    let m = cx.mesh(0).cloned().ok_or("connect a mesh")?; let f = |x: f32| fmt_num(x as f64);
    let mut r: Rows;
    if cx.m("list") == "primitives" { r = vec![["index", "closed", "points"].map(st).to_vec()]; r.extend(m.prims.iter().take(MAX_ROWS).enumerate().map(|(i, p)| vec![i.to_string(), (p.closed as u8).to_string(), p.v.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" ")])); }
    else { r = vec!["index tx ty tz nx ny nz u v r g b a size".split(' ').map(st).collect()]; r.extend(m.pts.iter().take(MAX_ROWS).enumerate().map(|(i, p)| { let mut o = vec![i.to_string()]; o.extend([p.p.x, p.p.y, p.p.z, p.n.x, p.n.y, p.n.z, p.uv.x, p.uv.y, p.c.x, p.c.y, p.c.z, p.c.w, p.size].map(f)); o })); }
    table(r)
}
fn info(cx: &mut Cx) -> Res {
    let t = cx.target("op").filter(|t| *t != cx.id).ok_or("choose an operator")?; let o = cx.e.output(t, 0);
    let n = cx.e.g.get(t).ok_or("choose an operator")?;
    let mut r: Vec<(&str, String)> = vec![("name", n.name.clone()), ("path", cx.e.g.path(t)), ("type", st(n.ty.ty)), ("family", st(n.family().name()))];
    match &o {
        Out::Image(i) => r.extend([("width", i.w.to_string()), ("height", i.h.to_string()), ("format", format!("{:?}", i.fmt))]),
        Out::Signal(s) => r.extend([("channels", s.ch.len().to_string()), ("samples", s.len().to_string()), ("rate", fmt_num(s.rate as f64))]),
        Out::Mesh(m) => { let (a, b) = m.bounds(); let v = |v: glam::Vec3| format!("{} {} {}", fmt_num(v.x as f64), fmt_num(v.y as f64), fmt_num(v.z as f64)); r.extend([("points", m.pts.len().to_string()), ("primitives", m.prims.len().to_string()), ("minimum", v(a)), ("maximum", v(b))]) }
        Out::Data(d) => r.extend([("rows", d.grid().len().to_string()), ("columns", d.cols().max(1).to_string())]), _ => {}
    }
    if let Some(k) = cx.e.rt.get(&t) { r.extend([("cook ms", format!("{:.3}", k.ms)), ("cooks", k.cooks.to_string()), ("error", k.err.clone().unwrap_or_default())]); if !k.info.is_empty() { r.push(("info", k.info.replace('\n', ", "))); } }
    table(r.into_iter().map(|(a, b)| vec![st(a), b]).collect())
}
fn operators(cx: &mut Cx) -> Res {
    let root = if cx.s("root").is_empty() { cx.base() } else { cx.target("root").ok_or("no such component")? }; let (pat, deep, fam, bad) = (cx.s("pattern"), cx.b("recursive"), cx.m("family").to_string(), cx.b("errors"));
    let mut out = vec!["name path type family cook_ms cooks error".split(' ').map(st).collect::<Vec<_>>()]; let e = &*cx.e;
    let mut todo: std::collections::VecDeque<NodeId> = e.g.nodes[&root].children.iter().copied().collect();
    while let Some(i) = todo.pop_front() {
        let Some(n) = e.g.get(i) else { continue }; if deep { todo.extend(&n.children); }
        let err = e.error(i).unwrap_or("").to_string();
        if !glob_any(&pat, &n.name) || (fam != "any" && n.family().name().to_lowercase() != fam) || (bad && err.is_empty()) { continue; }
        let (ms, c) = e.rt.get(&i).map_or((0.0, 0), |r| (r.ms, r.cooks));
        out.push(vec![n.name.clone(), e.g.path(i), st(n.ty.ty), st(n.family().name()), format!("{ms:.3}"), c.to_string(), err]);
    }
    table(out)
}
/// Offset of local time from UTC. The standard library has no time zones, so ask the system once.
pub fn local_offset() -> i64 {
    static O: OnceLock<i64> = OnceLock::new();
    *O.get_or_init(|| { let s = std::process::Command::new("date").arg("+%z").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default(); let n: i64 = s.get(1..5).and_then(|d| d.parse().ok()).unwrap_or(0); let k = (n / 100) * 3600 + (n % 100) * 60; if s.starts_with('-') { -k } else { k } })
}
/// Year, month, day, hour, minute, second, weekday (0 = Monday) of a unix time.
pub fn civil(t: i64) -> [i64; 7] {
    let (d, s) = (t.div_euclid(86400), t.rem_euclid(86400)); let z = d + 719468; let era = z.div_euclid(146097); let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    [yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60, (d + 3).rem_euclid(7)]
}
fn clock(cx: &mut Cx) -> Res {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let c = civil(now as i64 + if cx.m("zone") == "local" { local_offset() } else { 0 } + (cx.f("offset") * 3600.0) as i64);
    let day = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][c[6] as usize];
    let mut r: Rows = ["year", "month", "day", "hour", "minute", "second"].iter().zip(c).map(|(n, v)| vec![st(n), v.to_string()]).collect();
    r.extend([vec![st("weekday"), st(day)], vec![st("unix"), format!("{now:.3}")], vec![st("date"), format!("{:04}-{:02}-{:02}", c[0], c[1], c[2])], vec![st("time"), format!("{:02}:{:02}:{:02}", c[3], c[4], c[5])]]);
    table(r)
}

// ---------- scripts ----------
fn script(cx: &mut Cx) -> Res {
    let id = cx.id; let ins: Vec<V> = cx.e.wires(id).into_iter().map(|w| w.map_or(V::None, |w| V::Obj("op", w.node, "".into()))).collect();
    let v = cx.e.callback(id, "cook", &[py::list(ins)])?.ok_or("define: def cook(inputs): ...")?;
    let mut h = HostCx { e: cx.e, me: id };
    let list = |v: &V| match v { V::List(l) => Some(l.borrow().clone()), V::Tuple(t) => Some(t.to_vec()), _ => None };
    if let V::Dict(d) = &v { let d = d.borrow().clone(); return table(d.iter().map(|(k, v)| vec![h.show(k), h.show(v)]).collect()); }
    if let Some(rows) = list(&v) { if rows.len() > MAX_ROWS { return Err("too many rows".into()); } return table(rows.iter().map(|r| match list(r) { Some(c) => c.iter().map(|c| h.show(c)).collect(), None => vec![h.show(r)] }).collect()); }
    words(if let V::None = v { String::new() } else { h.show(&v) })
}
/// Runs callbacks and keeps the last error visible until that callback succeeds or the script is edited.
#[derive(Default)] struct Ev { text: u64, err: Option<(&'static str, String)>, load: Option<String> }
impl Ev {
    fn begin(&mut self, cx: &mut Cx) { let h = crate::gpu::hash(&cx.node().text); if h != self.text { self.text = h; self.err = None; } let id = cx.id; self.load = cx.e.module(id).err(); }
    fn call(&mut self, cx: &mut Cx, f: &'static str, a: &[V]) {
        if self.load.is_some() { return; }
        let id = cx.id;
        match cx.e.callback(id, f, a) { Ok(Some(_)) => if self.err.as_ref().is_some_and(|e| e.0 == f) { self.err = None; }, Ok(None) => {} Err(e) => self.err = Some((f, e)) }
    }
    fn error(&self) -> Result<(), String> { match (&self.load, &self.err) { (Some(e), _) | (None, Some((_, e))) => Err(e.clone()), _ => Ok(()) } }
}
#[derive(Default)] struct Watch { ev: Ev, seen: bool, frame: i64, beat: i64, num: HashMap<String, f32>, txt: HashMap<String, String>, table: Option<Arc<Table>>, panel: HashMap<NodeId, [f32; 3]> }
fn event(cx: &mut Cx, f: fn(&mut Cx, &mut Watch) -> Result<(), String>) -> Res {
    let mut s: Box<Watch> = cx.take(); s.ev.begin(cx);
    let r = f(cx, &mut s).and_then(|_| s.ev.error()); s.seen = true; cx.put(s); r?;
    words(cx.node().text.clone())
}
fn on_frame(cx: &mut Cx) -> Res { event(cx, |cx, s| {
    let n = cx.e.frame.floor() as i64; let beat = (cx.e.seconds() * cx.e.g.timeline.bpm / 60.0).floor() as i64;
    if !s.seen || cx.e.jumped() { s.ev.call(cx, "start", &[]); s.beat = i64::MIN; }
    if cx.e.playing || cx.b("paused") { s.ev.call(cx, "frame", &[V::Int(n)]); if beat != s.beat { s.ev.call(cx, "beat", &[V::Int(beat)]); } s.beat = beat; }
    s.frame = n; Ok(())
}) }
fn on_signal(cx: &mut Cx) -> Res { event(cx, |cx, s| {
    if cx.s("signal").is_empty() { return Err("choose a signal to watch".into()); }
    let g = cx.refer_sig("signal").ok_or("that operator has no channels")?; let (pat, th) = (cx.s("channels"), cx.f("threshold"));
    for c in g.ch.iter().filter(|c| glob_any(&pat, &c.name)) {
        let Some(v) = c.v.last().copied() else { continue }; let old = s.num.insert(c.name.clone(), v); let n = py::s(&c.name);
        if v > th { s.ev.call(cx, "while_on", &[n.clone(), V::Num(v as f64)]); }
        let Some(o) = old else { continue };
        if o != v { s.ev.call(cx, "changed", &[n.clone(), V::Num(v as f64), V::Num(o as f64)]); }
        if o <= th && v > th { s.ev.call(cx, "turned_on", &[n]); } else if o > th && v <= th { s.ev.call(cx, "turned_off", &[n]); }
    }
    Ok(())
}) }
fn on_data(cx: &mut Cx) -> Res { event(cx, |cx, s| {
    if cx.s("data").is_empty() { return Err("choose data to watch".into()); }
    let t = cx.refer_data("data").ok_or("that operator holds no data")?; let id = cx.target("data").unwrap();
    let new = s.table.as_ref().is_some_and(|o| !Arc::ptr_eq(o, &t) && **o != *t); s.table = Some(t);
    if new { s.ev.call(cx, "changed", &[V::Obj("op", id, "".into())]); } Ok(())
}) }
fn on_parameter(cx: &mut Cx) -> Res { event(cx, |cx, s| {
    let t = cx.target("op").ok_or("choose an operator to watch")?; let pat = cx.s("names");
    let names: Vec<(usize, String)> = cx.e.g.nodes[&t].params.iter().enumerate().filter(|(_, p)| glob_any(&pat, &p.def.name)).map(|(i, p)| (i, p.def.name.clone())).collect();
    for (i, n) in names {
        let Ok(v) = cx.e.param(t, i) else { continue }; let v = v.text();
        let old = s.txt.insert(format!("{t}/{n}"), v.clone());
        if let Some(o) = old && o != v { s.ev.call(cx, "changed", &[V::Obj("par", t, n.as_str().into()), numeric(&o).map_or_else(|| py::s(&o), V::Num)]); }
    }
    Ok(())
}) }
fn on_panel(cx: &mut Cx) -> Res { event(cx, |cx, s| {
    let ids = cx.e.g.matches(cx.base(), &cx.s("panels")); if ids.is_empty() { return Err("choose the panels to watch".into()); }
    for i in ids {
        cx.e.cook(i); let p = cx.e.rt.get(&i).map_or([0.0; 3], |r| r.panel); let Some(o) = s.panel.insert(i, p) else { continue }; let v = V::Obj("op", i, "".into());
        if o[2] <= 0.5 && p[2] > 0.5 { s.ev.call(cx, "pressed", std::slice::from_ref(&v)); }
        if o[..2] != p[..2] { s.ev.call(cx, "changed", &[v.clone(), V::Num(p[0] as f64), V::Num(p[1] as f64)]); }
        if o[2] > 0.5 && p[2] <= 0.5 { s.ev.call(cx, "released", &[v]); }
    }
    Ok(())
}) }

const SCRIPT: &str = "# Builds a table or text. Return a list of rows, a dictionary, or a string.
# inputs is the list of connected operators.

def cook(inputs):
    rows = [['n', 'square']]
    for i in range(5):
        rows.append([i, i * i])
    return rows
";
const FRAME: &str = "# Runs along with the timeline. Delete the functions you do not need.

def start():
    # the timeline began or looped
    pass

def frame(n):
    # every frame
    # op('circle1').par.radx = 0.2 + 0.1 * sin(n * 0.05)
    pass

def beat(n):
    # every beat, following the tempo of the timeline
    pass
";
const ON_SIGNAL: &str = "# Reacts to channels of the watched signal.

def changed(channel, value, prev):
    pass

def turned_on(channel):
    # the value rose above the threshold
    print(channel, 'on')

def turned_off(channel):
    print(channel, 'off')

def while_on(channel, value):
    # every frame while above the threshold
    pass
";
const ON_DATA: &str = "# Runs when the watched data changes.

def changed(data):
    # data[0, 1] is a cell, data.numRows the row count, data.text everything
    print(data.name, 'changed')
";
const ON_PAR: &str = "# Runs when a parameter of the watched operator changes.

def changed(par, prev):
    print(par.name, prev, '->', par.eval())
";
const ON_PANEL: &str = "# Reacts to buttons, sliders and pads.

def pressed(panel):
    print(panel.name, 'pressed')

def released(panel):
    pass

def changed(panel, u, v):
    # a slider or pad moved; u and v run from 0 to 1
    pass
";
const UDP: &str = "# Optional: runs for every message received.

def received(text, address):
    pass
";

pub fn register(v: &mut Vec<OpDef>) {
    plumbing(v, D, ["null_data", "switch_data", "select_data", "in_data", "out_data"]);
    let (c, e, f, n, i, s) = ("Create", "Edit", "Files", "Network", "Information", "Scripts");
    v.extend([
        def(D, "table", c, "A grid of cells. Edit it as text: one line per row, tabs or commas between cells.", table_op).text("name\tvalue\nfirst\t1\nsecond\t2\n"),
        def(D, "text", c, "Free text: notes, code for a shader, a script to run.", text_op),
        def(D, "template_text", c, "Text with {expressions} filled in, updated every frame.", template).always().text("frame {timeline.frame:.0f}"),
        def(D, "clock", c, "Today's date and the time of day.", clock).always().menu("zone", "Time zone", "local utc").f("offset", "Offset (hours)", 0.0, -12.0, 12.0),
        def(D, "merge_data", e, "Joins tables one under another, side by side, or matching column names.", merge).ins(1, 16).menu("by", "Join", "rows columns names").tog("header", "First row is a header", true),
        def(D, "transpose", e, "Turns rows into columns.", transpose).ins(1, 1),
        def(D, "insert", e, "Adds a row or a column. The last value repeats down a column.", insert).ins(1, 1).menu("what", "Insert", "row column").int("index", "Position (-1 = end)", -1, -1, 100).str("values", "Values", ""),
        def(D, "reorder_data", e, "Picks and reorders columns and rows by name, pattern or number.", reorder).ins(1, 1).str("cols", "Columns", "*").str("rows", "Row names", "*").int("first", "First row", 0, 0, 100).int("last", "Last row (-1 = end)", -1, -1, 100).tog("header", "First row is a header", true),
        def(D, "sort_data", e, "Sorts rows by a column. Numbers sort by value.", sort).ins(1, 1).str("by", "Column", "0").tog("reverse", "Reverse", false).tog("unique", "Drop repeats", false).tog("header", "First row is a header", true),
        def(D, "filter_data", e, "Keeps rows for which an expression is true, for example: row['value'] > 1", filter).ins(1, 1).str("keep", "Keep when", "").tog("header", "First row is a header", true),
        def(D, "substitute", e, "Finds and replaces text.", substitute).ins(1, 1).str("find", "Find", "").str("replace", "Replace with", "").tog("whole", "Match whole cells (* allowed)", false),
        def(D, "convert_data", e, "Switches between text and tables.", convert).ins(1, 1).menu("to", "Convert to", "table text csv").str("sep", "Separator", "\\t"),
        def(D, "evaluate", e, "Runs every cell as an expression.", evaluate).ins(1, 1).always().tog("header", "First row is a header", false).tog("keep", "Keep cells that fail", true),
        def(D, "json_to_data", e, "Reads JSON. A path such as items[0].name goes deeper.", json).ins(1, 1).str("path", "Path", ""),
        def(D, "file_in", f, "Reads a text, CSV or TSV file.", file_in).file("file", "File").menu("read", "Read as", "auto table text").pulse("reload", "Reload"),
        def(D, "file_out", f, "Writes its input to a file when asked, or whenever it changes.", file_out).ins(1, 1).active().file("file", "File").pulse("write", "Write now").tog("auto", "Write on change", false),
        def(D, "folder", f, "Lists the files in a folder.", folder).file("folder", "Folder").str("pattern", "Names", "*").menu("list", "List", "files folders both").tog("recursive", "Include subfolders", false).pulse("reload", "Refresh"),
        def(D, "web", n, "Downloads text from a web address. Nothing is sent until you press Fetch.", web).always().str("url", "Address", "").pulse("fetch", "Fetch").tog("repeat", "Repeat after first fetch", false).f("interval", "Every (seconds)", 60.0, 1.0, 3600.0).f("timeout", "Give up after (seconds)", 15.0, 1.0, 120.0),
        def(D, "udp_in", n, "Receives text messages over UDP. Use 0.0.0.0 to listen to other machines.", udp_in).active().text(UDP).tog("on", "Active", false).str("address", "Listen on", "127.0.0.1").int("port", "Port", 7000, 1, 65535).int("keep", "Messages kept", 20, 1, 1000).pulse("clear", "Clear"),
        def(D, "udp_out", n, "Sends its input as one UDP message.", udp_out).ins(1, 1).active().str("address", "Send to", "127.0.0.1").int("port", "Port", 7000, 1, 65535).pulse("send", "Send now").tog("auto", "Send on change", false),
        def(D, "signal_to_data", i, "Lists channel values.", signal_to).ins(1, 1).takes(Family::Signal).menu("layout", "Channels as", "columns rows").menu("samples", "Samples", "all latest").tog("names", "Include names", true),
        def(D, "mesh_to_data", i, "Lists points or primitives.", mesh_to).ins(1, 1).takes(Family::Mesh).menu("list", "List", "points primitives"),
        def(D, "info_data", i, "Facts about any operator: size, cook time, errors.", info).always().op("op", "Operator"),
        def(D, "operators", i, "Lists operators with their cook times and errors.", operators).always().no_follow().op("root", "Inside (empty = here)").str("pattern", "Names", "*").menu("family", "Family", "any image signal mesh data material component").tog("recursive", "Include nested", false).tog("errors", "Only with errors", false),
        def(D, "script_data", s, "Builds data with a script.", script).ins(0, 8).always().text(SCRIPT),
        def(D, "on_frame", s, "Runs a script every frame, every beat and at the start.", on_frame).active().text(FRAME).tog("paused", "Also while paused", false),
        def(D, "on_signal", s, "Runs a script when channel values change or cross a threshold.", on_signal).active().text(ON_SIGNAL).op("signal", "Signal").str("channels", "Channels", "*").f("threshold", "Threshold", 0.0, -1.0, 1.0),
        def(D, "on_data", s, "Runs a script when data changes.", on_data).active().text(ON_DATA).op("data", "Data"),
        def(D, "on_parameter", s, "Runs a script when a parameter changes.", on_parameter).active().no_follow().text(ON_PAR).op("op", "Operator").str("names", "Parameters", "*"),
        def(D, "on_panel", s, "Runs a script when panels are pressed or moved.", on_panel).active().text(ON_PANEL).str("panels", "Panels", "button*"),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::graph::ROOT;
    fn engine() -> Engine { Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")) }
    fn add(e: &mut Engine, ty: &str, t: Option<&str>) -> NodeId { let i = e.g.create(ROOT, ty, None, [0.0; 2]).unwrap(); if let Some(t) = t { e.g.get_mut(i).unwrap().text = t.into(); } i }
    fn set(e: &mut Engine, id: NodeId, n: &str, v: impl Into<Option<f64>>, s: &str) { let v = v.into().map_or(Value::Str(s.into()), Value::Num); assert!(e.g.get_mut(id).unwrap().set(n, v), "no parameter {n}"); }
    /// Result as "cell,cell;cell,cell", or the error.
    fn show(e: &mut Engine, id: NodeId) -> String { e.tick += 1; let o = e.output(id, 0); if let Some(x) = e.error(id) { return format!("ERR {x}"); } match o { Out::Data(t) if t.is_text => t.text.clone(), Out::Data(t) => t.rows.iter().map(|r| r.join(",")).collect::<Vec<_>>().join(";"), _ => "none".into() } }
    fn chain(e: &mut Engine, text: &str, ty: &str, ps: &[(&str, &str)]) -> String { let a = add(e, "table", Some(text)); let b = add(e, ty, None); e.g.connect(a, 0, b, 0).unwrap(); for (n, v) in ps { set(e, b, n, v.parse::<f64>().ok(), v); } show(e, b) }
    const T: &str = "n,v\nb,10\na,9\nc,text";

    #[test] fn tables() {
        let e = &mut engine();
        assert_eq!(chain(e, T, "transpose", &[]), "n,b,a,c;v,10,9,text");
        assert_eq!(chain(e, T, "sort_data", &[("by", "v")]), "n,v;a,9;b,10;c,text");
        assert_eq!(chain(e, T, "sort_data", &[("by", "n"), ("reverse", "1")]), "n,v;c,text;b,10;a,9");
        assert!(chain(e, T, "sort_data", &[("by", "zz")]).contains("no column 'zz'"));
        assert_eq!(chain(e, "n,v\nb,10\na,9", "filter_data", &[("keep", "row['v'] > 9 and i == 0")]), "n,v;b,10");
        assert!(chain(e, T, "filter_data", &[("keep", "row['v'] > 9")]).starts_with("ERR row 2"));
        assert_eq!(chain(e, T, "reorder_data", &[("cols", "v n"), ("rows", "a c")]), "v,n;9,a;text,c");
        assert_eq!(chain(e, "1,2\n3,4", "insert", &[("what", "column"), ("index", "1"), ("values", "x y")]), "1,x,2;3,y,4");
        assert_eq!(chain(e, "1,2", "insert", &[("values", "x y")]), "1,2;x,y");
        assert_eq!(chain(e, "ab,b", "substitute", &[("find", "b"), ("replace", "z")]), "az,z"); assert_eq!(chain(e, "ab,b", "substitute", &[("find", "b"), ("replace", "z"), ("whole", "1")]), "ab,z");
        assert_eq!(chain(e, "1+1,hello\n2,3*2", "evaluate", &[]), "2,hello;2,6"); assert!(chain(e, "hello", "evaluate", &[("keep", "0")]).starts_with("ERR cell 0, 0"));
        assert_eq!(chain(e, "1,2\n3,4", "convert_data", &[("to", "text"), ("sep", "-")]), "1-2\n3-4");
        let (a, b, m) = (add(e, "table", Some("n,v\na,1")), add(e, "table", Some("v,w\n2,3")), add(e, "merge_data", None)); e.g.connect(a, 0, m, 0).unwrap(); e.g.connect(b, 0, m, 1).unwrap();
        assert_eq!(show(e, m), "n,v;a,1;2,3"); set(e, m, "by", None, "columns"); assert_eq!(show(e, m), "n,v,v,w;a,1,2,3"); set(e, m, "by", None, "names"); assert_eq!(show(e, m), "n,v,w;a,1,;,2,3");
    }
    #[test] fn json_paths() {
        let j = r#"{"items":[{"name":"a","n":1},{"name":"b","ok":true}],"t":"x"}"#; let g = |p| json_rows(j, p).map(|t| if t.is_text { t.text } else { t.to_csv() });
        assert_eq!(g("items").unwrap(), "n,name,ok\n1,a,\n,b,true"); assert_eq!(g("items[1].name").unwrap(), "b"); assert_eq!(g("items[-1].ok").unwrap(), "true"); assert_eq!(g("items[0]").unwrap(), "n,1\nname,a".to_string());
        assert!(g("nope").unwrap_err().contains("nope")); assert!(json_rows("{", "").is_err());
    }
    #[test] fn dates() { assert_eq!(civil(0), [1970, 1, 1, 0, 0, 0, 3]); assert_eq!(civil(951_782_400), [2000, 2, 29, 0, 0, 0, 1]); assert_eq!(civil(-1), [1969, 12, 31, 23, 59, 59, 2]); }
    #[test] fn scripts_and_info() {
        let e = &mut engine();
        let s = add(e, "script_data", None); assert_eq!(show(e, s), "n,square;0,0;1,1;2,4;3,9;4,16");
        let t = add(e, "table", Some("7,8")); e.g.get_mut(s).unwrap().text = "def cook(inputs):\n    return 'got ' + inputs[0][0, 1]".into(); e.g.connect(t, 0, s, 0).unwrap(); assert_eq!(show(e, s), "got 8");
        e.g.get_mut(s).unwrap().text = "def cook(inputs):\n    return 1 / 0".into(); assert!(show(e, s).contains("division by zero"));
        let p = add(e, "template_text", Some("{1 + 1} \\ 'q' {'a'}\nend'")); assert_eq!(show(e, p), "2 \\ 'q' a\nend'"); 
        let o = add(e, "operators", None); assert!(show(e, o).contains("table1,/table1,table,Data")); let i = add(e, "info_data", None); set(e, i, "op", None, "table1"); assert!(show(e, i).contains("columns,2"));
        let c = add(e, "clock", None); assert!(show(e, c).starts_with("year,20"));
    }
    #[test] fn events_fire_once() {
        let e = &mut engine(); let lines = |e: &mut Engine| { e.step(0.01); e.finish(); let v: Vec<String> = e.log.drain(..).map(|l| l.1).collect(); v.join("|") };
        let g = add(e, "constant_signal", None); set(e, g, "name0", None, "tx"); let w = add(e, "on_signal", Some("def turned_on(c):\n    print('on', c)\ndef turned_off(c):\n    print('off', c)\ndef changed(c, v, p):\n    print(c, p, v)")); set(e, w, "signal", None, "constant_signal1");
        assert_eq!(lines(e), ""); set(e, g, "value0", 1.0, ""); assert_eq!(lines(e), "tx 0.0 1.0|on tx"); assert_eq!(lines(e), ""); set(e, g, "value0", 0.0, ""); assert_eq!(lines(e), "tx 1.0 0.0|off tx"); assert_eq!(e.error(w), None);
        let t = add(e, "table", Some("1")); let d = add(e, "on_data", None); set(e, d, "data", None, "table1"); assert_eq!(lines(e), ""); e.g.get_mut(t).unwrap().text = "2".into(); assert_eq!(lines(e), "table1 changed"); assert_eq!(lines(e), "");
        let p = add(e, "on_parameter", None); set(e, p, "op", None, "constant_signal1"); set(e, p, "names", None, "value1"); assert_eq!(lines(e), ""); set(e, g, "value1", 5.0, ""); let l = lines(e); assert!(l.contains("value1 0.0 -> 5"), "{l}"); e.log.clear();
        let b = add(e, "button", None); add(e, "on_panel", None); assert_eq!(lines(e), ""); e.rt.get_mut(&b).unwrap().panel[2] = 1.0; assert_eq!(lines(e), "button1 pressed"); assert_eq!(lines(e), "");
        // Errors stay on the node, stay out of the log, and clear when the script is fixed.
        e.g.get_mut(w).unwrap().text = "def turned_on(c):\n    print(oops)".into(); set(e, g, "value0", 1.0, ""); assert_eq!(lines(e), ""); assert!(e.error(w).unwrap().contains("oops")); assert_eq!(lines(e), ""); assert!(e.error(w).is_some());
        e.g.get_mut(w).unwrap().text = "x = 1".into(); lines(e); assert_eq!(e.error(w), None);
        add(e, "on_frame", Some("def start():\n    print('start')\ndef beat(n):\n    print('beat', n)")); assert_eq!(lines(e), "start|beat 0"); assert_eq!(lines(e), "");
    }
    #[test] fn files_and_network() {
        let e = &mut engine(); let dir = std::env::temp_dir().join(format!("petd-data-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); e.project_dir = dir.clone();
        let t = add(e, "table", Some("a\tb,c")); let f = add(e, "file_out", None); e.g.connect(t, 0, f, 0).unwrap(); set(e, f, "file", None, "x.csv"); set(e, f, "write", 3.0, ""); e.step(0.01); assert!(!dir.join("x.csv").exists());
        e.pulse(f, "write"); e.step(0.01); assert_eq!(std::fs::read_to_string(dir.join("x.csv")).unwrap(), "a,\"b,c\"");
        let r = add(e, "file_in", None); set(e, r, "file", None, "x.csv"); assert_eq!(show(e, r), "a,b,c"); let l = add(e, "folder", None); assert!(show(e, l).contains("x.csv"));
        std::fs::remove_file(dir.join("x.csv")).unwrap(); std::fs::remove_dir(&dir).unwrap();
        // Loopback only.
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() as f64; let (i, o) = (add(e, "udp_in", Some("def received(t, a):\n    print('got', t)")), add(e, "udp_out", None)); e.g.connect(t, 0, o, 0).unwrap(); set(e, i, "port", port, ""); set(e, o, "port", port, ""); set(e, i, "on", 1.0, ""); e.step(0.01); assert_eq!(e.error(i), None); e.pulse(o, "send"); e.step(0.01); std::thread::sleep(Duration::from_millis(50)); e.step(0.01); assert!(e.log.iter().any(|l| l.1.starts_with("got a")), "{:?}", e.log);
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let url = format!("http://{}/", srv.local_addr().unwrap());
        std::thread::spawn(move || { use std::io::{Read, Write}; let (mut s, _) = srv.accept().unwrap(); let _ = s.read(&mut [0; 2048]); s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello").unwrap(); });
        let w = add(e, "web", None); set(e, w, "url", None, &url); assert_eq!(show(e, w), ""); e.pulse(w, "fetch"); let end = Instant::now() + Duration::from_secs(5); while show(e, w) != "hello" { assert!(Instant::now() < end, "{}", show(e, w)); std::thread::sleep(Duration::from_millis(20)); }
        set(e, w, "url", None, "file:///etc/hostname"); e.pulse(w, "fetch"); assert!(show(e, w).starts_with("ERR the address"));
    }
}
