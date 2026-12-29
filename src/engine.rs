//! Pull-based cooking: an operator runs only when something looks at it and something it depends on changed.
use crate::data::*;
use crate::gpu::{Gpu, Uniform};
use crate::graph::*;
use crate::py::{self, V, s};
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default)]
pub struct Rt {
    pub out: Out, pub ver: u64, sig: u64, pub cooked: u64, cooking: bool, pub err: Option<String>, pub ms: f32, pub cooks: u64,
    pub state: Option<Box<dyn Any>>, pub vals: Vec<Value>, pub info: String,
    /// Interactive state of panel components: u, v, pressed.
    pub panel: [f32; 3],
}
#[derive(Clone, Default)]
pub struct Input { pub mouse: [f32; 2], pub buttons: [bool; 3], pub wheel: f32, pub keys: HashSet<String>, /// The LoomenGrid on screen, which the computer keys play.
    pub playing: Option<NodeId>, pub text: Vec<String> }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Level { Info, Error }

pub struct Engine {
    pub g: Graph, pub rt: HashMap<NodeId, Rt>, pub gpu: Gpu, pub render: Option<crate::render::Renderer>,
    /// Cook counter; every node cooks at most once per value.
    pub tick: u64, pub frame: f64, pub playing: bool, pub abs_frame: u64, pub abs_time: f64, pub dt: f32,
    pub offline: bool, pub log: Vec<(Level, String)>, pub input: Input, pub audio: crate::io::AudioOut,
    exprs: HashMap<String, Result<Rc<py::Ex>, String>>, modules: HashMap<NodeId, (u64, Result<Rc<py::Module>, String>)>,
    pub storage: HashMap<(NodeId, String), V>, kill: Vec<NodeId>, depth: usize, evaluating: HashSet<(NodeId, usize)>, pub fps: f32, pub started: Instant,
    pub feedback: Vec<(NodeId, NodeId)>, pub project_dir: std::path::PathBuf, pub quit: bool, prev_frame: f64, pub export_error: Option<String>,
}

type R<T> = Result<T, String>;

impl Engine {
    pub fn new(gpu: Gpu) -> Self {
        let render = Some(crate::render::Renderer::new(&gpu));
        Engine { g: Graph::new(), rt: HashMap::new(), gpu, render, tick: 1, frame: 1.0, playing: true, abs_frame: 0, abs_time: 0.0, dt: 1.0 / 60.0, offline: false, log: vec![], input: Input::default(), audio: Default::default(),
            exprs: HashMap::new(), modules: HashMap::new(), storage: HashMap::new(), kill: vec![], depth: 0, evaluating: HashSet::new(), fps: 60.0, started: Instant::now(), feedback: vec![], project_dir: std::env::current_dir().unwrap_or_default(), quit: false, prev_frame: 1.0, export_error: None }
    }
    pub fn say(&mut self, l: Level, m: impl Into<String>) {
        let m = m.into();
        if self.log.len() > 2000 { self.log.drain(..1000); }
        self.log.push((l, m));
    }
    pub fn replace_graph(&mut self, g: Graph) {
        self.g = g; self.rt.clear(); self.modules.clear(); self.storage.clear(); self.feedback.clear(); self.tick += 1;
        self.frame = self.g.timeline.start as f64; self.prev_frame = self.frame;
        self.audio.clear();
    }
    /// Swap the document but keep runtime state for operators that still exist (undo/redo).
    pub fn restore_graph(&mut self, g: Graph) {
        self.g = g; let g = &self.g; self.rt.retain(|k, _| g.nodes.contains_key(k)); self.modules.retain(|k, _| g.nodes.contains_key(k)); self.tick += 1;
    }
    /// Resolve a user-supplied file path against the project's folder.
    pub fn file(&self, p: &str) -> std::path::PathBuf {
        let p = p.trim();
        if let Some(r) = p.strip_prefix("~/") && let Some(h) = std::env::var_os("HOME") { return std::path::PathBuf::from(h).join(r); }
        self.project_dir.join(p)
    }

    /// Whether sound goes anywhere: to the speakers, or into a file being made.
    pub fn heard(&self) -> bool { !self.offline || self.audio.tape.is_some() }
    /// Advance time by `dt` seconds and run everything that must run without being looked at.
    pub fn step(&mut self, dt: f64) {
        self.tick += 1;
        self.dt = dt as f32;
        self.abs_time += dt; self.abs_frame += 1;
        self.fps += ((1.0 / dt.max(1e-4)) as f32 - self.fps) * 0.05;
        self.prev_frame = self.frame;
        if self.playing {
            let t = &self.g.timeline;
            self.frame += dt * t.fps;
            let len = (t.end - t.start + 1).max(1) as f64;
            if self.frame >= t.end as f64 + 1.0 { if t.looping { self.frame = t.start as f64 + (self.frame - t.start as f64).rem_euclid(len); } else { self.frame = t.end as f64; self.playing = false; } }
            if self.frame < t.start as f64 { self.frame = t.start as f64; }
        }
        let ids: Vec<NodeId> = self.g.nodes.values().filter(|n| n.ty.active && !n.bypass).map(|n| n.id).collect();
        for i in ids { self.cook(i); }
        self.audio.end_frame(dt as f32);
    }
    /// Finish the frame: feed feedback operators, apply deferred deletions, submit GPU work.
    pub fn finish(&mut self) {
        for (fb, target) in std::mem::take(&mut self.feedback) {
            if !self.g.nodes.contains_key(&fb) { continue; }
            match self.output(target, 0) { Out::Image(t) => crate::ops::image::store_feedback(self, fb, &t), Out::Points(p) => crate::ops::points::store_feedback(self, fb, p), _ => {} }
        }
        for k in std::mem::take(&mut self.kill) { self.g.delete(k); }
        let g = &self.g; self.rt.retain(|k, _| g.nodes.contains_key(k));
        self.input.text.clear(); self.input.wheel = 0.0;
        self.gpu.flush(); self.gpu.pts.end_frame();
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
    }
    pub fn seconds(&self) -> f64 { (self.frame - self.g.timeline.start as f64) / self.g.timeline.fps }
    pub fn jumped(&self) -> bool { self.frame < self.prev_frame }

    // ----- cooking -----
    /// Wires feeding a node. In operators forward to their component's inputs.
    pub fn wires(&self, id: NodeId) -> Vec<Option<Wire>> {
        let Some(n) = self.g.get(id) else { return vec![] };
        if n.ty.ty.starts_with("in_") {
            let slot = self.g.ports(n.parent, "in").iter().position(|p| *p == id).unwrap_or(0);
            let outer = self.g.get(n.parent).and_then(|p| p.inputs.get(slot).copied().flatten());
            return vec![outer.or(n.inputs.first().copied().flatten())];
        }
        n.inputs.clone()
    }
    /// Value on output `out` of any operator, cooking it if needed.
    pub fn output(&mut self, id: NodeId, out: usize) -> Out {
        let Some(n) = self.g.get(id) else { return Out::None };
        if n.is_comp() && let Some(p) = self.g.ports(id, "out").get(out).copied() { return self.cook(p); }
        self.cook(id)
    }
    pub fn version(&self, id: NodeId, out: usize) -> u64 {
        let id = match self.g.get(id) { Some(n) if n.is_comp() => self.g.ports(id, "out").get(out).copied().unwrap_or(id), _ => id };
        self.rt.get(&id).map_or(0, |r| r.ver.wrapping_mul(1 << 20).wrapping_add(id as u64))
    }
    pub fn cook(&mut self, id: NodeId) -> Out {
        let tick = self.tick;
        let Some(n) = self.g.get(id) else { return Out::None };
        let (ty, bypass, touched) = (n.ty, n.bypass, n.touched);
        let r = self.rt.entry(id).or_default();
        if r.cooked == tick || r.cooking { return r.out.clone(); }
        if self.depth > 220 { r.err = Some("network is nested too deeply".into()); return r.out.clone(); }
        r.cooking = true;
        self.depth += 1;
        let t0 = Instant::now();
        let wires = self.wires(id);
        let mut ins = Vec::with_capacity(wires.len());
        let mut h: Vec<u64> = vec![touched, bypass as u64];
        for w in &wires { match w { Some(w) => { ins.push(self.output(w.node, w.out)); h.push(self.version(w.node, w.out)); } None => { ins.push(Out::None); h.push(0); } } }
        let mut err = None;
        let vals = self.params(id, &mut err);
        let base = self.g.get(id).map_or(ROOT, |n| n.parent);
        for (i, v) in vals.iter().enumerate() {
            match v { Value::Num(x) => h.push(x.to_bits()), Value::Str(x) => h.push(crate::gpu::hash(x)) }
            if ty.follow && let Some(p) = self.g.get(id).and_then(|n| n.params.get(i)) && p.def.kind == Kind::Op && let Value::Str(path) = v {
                for t in self.g.matches(base, path) { if t != id { self.output(t, 0); h.push(self.version(t, 0)); } }
            }
        }
        if let Some(n) = self.g.get(id) { h.push(crate::gpu::hash(&n.text)); }
        let sig = crate::gpu::hash(&h);
        let r = self.rt.entry(id).or_default();
        let stale = r.sig != sig || r.ver == 0 || ty.always;
        if stale {
            r.sig = sig; r.vals = vals.clone();
            let missing = (0..ty.min_in).find(|i| !matches!(ins.get(*i), Some(o) if !matches!(o, Out::None)));
            let res = if let Some(k) = missing.filter(|_| !bypass) { Err(if wires.get(k).copied().flatten().is_some() { "input has no result yet".into() } else { format!("input {} is not connected", k + 1) }) }
            else if bypass { Ok(ins.first().cloned().unwrap_or_default()) }
            else { let mut cx = Cx { e: self, id, vals, ins: &ins, ty }; (ty.cook)(&mut cx) };
            let r = self.rt.entry(id).or_default();
            match res { Ok(o) => r.out = o, Err(e) => { err = Some(e); if missing.is_some() { r.out = Out::None; } } }
            r.ver += 1; r.cooks += 1; r.err = err;
        } else if err.is_some() { r.err = err; }
        let r = self.rt.entry(id).or_default();
        r.cooking = false; r.cooked = tick;
        r.ms = if stale { r.ms * 0.9 + t0.elapsed().as_secs_f32() * 100.0 } else { r.ms * 0.9 };
        self.depth -= 1;
        r.out.clone()
    }
    pub fn error(&self, id: NodeId) -> Option<&str> { self.rt.get(&id).and_then(|r| r.err.as_deref()) }

    // ----- parameters -----
    fn params(&mut self, id: NodeId, err: &mut Option<String>) -> Vec<Value> {
        let n = self.g.get(id).map_or(0, |n| n.params.len());
        (0..n).map(|i| match self.param(id, i) { Ok(v) => v, Err(e) => { if err.is_none() { *err = Some(e); } self.g.get(id).map_or(Value::Num(0.0), |n| n.params[i].value.clone()) } }).collect()
    }
    /// Evaluate parameter `i`, running its expression if it has one.
    pub fn param(&mut self, id: NodeId, i: usize) -> R<Value> {
        let Some(p) = self.g.get(id).and_then(|n| n.params.get(i)) else { return Err("no such parameter".into()) };
        let Some(e) = p.expr.clone() else { return Ok(p.value.clone()) };
        let (kind, name) = (p.def.kind.clone(), p.def.name.clone());
        let wrap = |m: String| format!("{name}: {}", m.trim_start_matches("line 1: "));
        if self.depth > 230 || !self.evaluating.insert((id, i)) { return Err(wrap("expressions refer to each other in a loop".into())); }
        self.depth += 1;
        let r = self.eval(id, &e);
        self.depth -= 1;
        self.evaluating.remove(&(id, i));
        let v = r.map_err(&wrap)?;
        let mut h = HostCx { e: self, me: id };
        use py::Host;
        Ok(match kind {
            Kind::Str | Kind::File | Kind::Op => Value::Str(match &v { V::Obj("op", i, _) => h.e.g.path(*i), V::Obj(..) => h.string(&v), v => py::plain(v) }),
            Kind::Menu(o) => match &v { V::Str(x) if o.iter().any(|m| **m == **x) => Value::Str(x.to_string()), V::Str(x) => return Err(wrap(format!("'{x}' is not one of: {}", o.join(", ")))), v => Value::Str(o[(h.to_num(v).map_err(&wrap)?.max(0.0) as usize).min(o.len() - 1)].clone()) },
            _ => { let n = h.to_num(&v).map_err(&wrap)?; if !n.is_finite() { return Err(wrap("result is not a finite number".into())); } Value::Num(if matches!(kind, Kind::Int { .. }) { n.floor() } else { n }) }
        })
    }
    pub fn pval(&mut self, id: NodeId, name: &str) -> Option<Value> { let i = self.g.get(id)?.params.iter().position(|p| p.def.name == name)?; self.param(id, i).ok() }
    pub fn pnum(&mut self, id: NodeId, name: &str) -> f32 { self.pval(id, name).map_or(0.0, |v| v.num() as f32) }
    pub fn pstr(&mut self, id: NodeId, name: &str) -> String { self.pval(id, name).map_or(String::new(), |v| v.text()) }
    /// Read `t` / `r` / `s` style triplets.
    pub fn pvec(&mut self, id: NodeId, g: &str) -> glam::Vec3 { glam::Vec3::new(self.pnum(id, &format!("{g}x")), self.pnum(id, &format!("{g}y")), self.pnum(id, &format!("{g}z"))) }
    pub fn pulse(&mut self, id: NodeId, name: &str) {
        if let Some(n) = self.g.get_mut(id) && let Some(p) = n.param_mut(name) { let v = p.value.num(); p.value = Value::Num(v + 1.0); n.touched += 1; }
    }

    // ----- scripting -----
    pub fn eval(&mut self, me: NodeId, src: &str) -> R<V> {
        if self.exprs.len() > 5000 { self.exprs.clear(); }
        let e = self.exprs.entry(src.to_string()).or_insert_with(|| py::parse_expr(src).map(Rc::new)).clone()?;
        py::eval(&e, &mut HostCx { e: self, me })
    }
    pub fn run(&mut self, me: NodeId, src: &str) -> R<()> { let p = py::parse(src)?; py::exec(&p, &mut HostCx { e: self, me }).map(|_| ()) }
    /// Console line: an expression prints its value, anything else runs as a script.
    pub fn console(&mut self, me: NodeId, src: &str) {
        self.say(Level::Info, format!("> {src}"));
        if py::parse_expr(src).is_ok() {
            match self.eval(me, src) { Ok(V::None) => {} Ok(v) => { let mut h = HostCx { e: self, me }; let t = h.show(&v); self.say(Level::Info, t); } Err(e) => self.say(Level::Error, e) }
        } else if let Err(e) = self.run(me, src) { self.say(Level::Error, e); }
    }
    /// Module compiled from a Data operator's text, rebuilt when the text changes.
    pub fn module(&mut self, id: NodeId) -> R<Rc<py::Module>> {
        let Some(n) = self.g.get(id) else { return Err("no script".into()) };
        let h = crate::gpu::hash(&n.text);
        if let Some((k, m)) = self.modules.get(&id) && *k == h { return m.clone(); }
        let m = py::parse(&n.text.clone()).and_then(|p| py::exec(&p, &mut HostCx { e: self, me: id })).map(Rc::new);
        self.modules.insert(id, (h, m.clone()));
        m
    }
    /// Call `f` in the script held by operator `id`, if it defines it.
    pub fn callback(&mut self, id: NodeId, f: &str, args: &[V]) -> R<Option<V>> {
        let m = self.module(id)?;
        if !m.has(f) { return Ok(None); }
        py::call(&m, f, args, &mut HostCx { e: self, me: id }).map(Some).map_err(|e| format!("{f}: {e}"))
    }
    pub fn table_of(&mut self, id: NodeId) -> Option<Arc<Table>> { if let Out::Data(t) = self.output(id, 0) { Some(t) } else { None } }
}

// ---------- what an operator sees while cooking ----------
pub struct Cx<'a> { pub e: &'a mut Engine, pub id: NodeId, pub vals: Vec<Value>, pub ins: &'a [Out], pub ty: &'static crate::ops::OpDef }
impl Cx<'_> {
    pub fn node(&self) -> &Node { &self.e.g.nodes[&self.id] }
    pub fn base(&self) -> NodeId { self.node().parent }
    pub fn v(&self, n: &str) -> &Value {
        let i = self.e.g.nodes[&self.id].params.iter().position(|p| p.def.name == n).unwrap_or_else(|| panic!("{} has no parameter {n}", self.ty.ty));
        &self.vals[i]
    }
    pub fn f(&self, n: &str) -> f32 { self.v(n).num() as f32 }
    pub fn i(&self, n: &str) -> i32 { self.v(n).num() as i32 }
    pub fn b(&self, n: &str) -> bool { self.v(n).num() != 0.0 }
    pub fn s(&self, n: &str) -> String { self.v(n).text() }
    pub fn m(&self, n: &str) -> &str { if let Value::Str(s) = self.v(n) { s } else { "" } }
    pub fn v3(&self, g: &str) -> glam::Vec3 { glam::Vec3::new(self.f(&format!("{g}x")), self.f(&format!("{g}y")), self.f(&format!("{g}z"))) }
    pub fn v2(&self, g: &str) -> glam::Vec2 { glam::Vec2::new(self.f(&format!("{g}x")), self.f(&format!("{g}y"))) }
    pub fn color(&self, g: &str) -> glam::Vec4 { glam::Vec4::new(self.f(&format!("{g}r")), self.f(&format!("{g}g")), self.f(&format!("{g}b")), self.node().param(&format!("{g}a")).map_or(1.0, |_| self.f(&format!("{g}a")))) }
    pub fn sig(&self, i: usize) -> Option<&Arc<Signal>> { if let Some(Out::Signal(s)) = self.ins.get(i) { Some(s) } else { None } }
    pub fn img(&self, i: usize) -> Option<&Arc<Tex>> { if let Some(Out::Image(s)) = self.ins.get(i) { Some(s) } else { None } }
    pub fn mesh(&self, i: usize) -> Option<&Arc<Mesh>> { if let Some(Out::Mesh(s)) = self.ins.get(i) { Some(s) } else { None } }
    pub fn pts(&self, i: usize) -> Option<&Arc<crate::points::Points>> { if let Some(Out::Points(s)) = self.ins.get(i) { Some(s) } else { None } }
    pub fn data(&self, i: usize) -> Option<&Arc<Table>> { if let Some(Out::Data(s)) = self.ins.get(i) { Some(s) } else { None } }
    /// Take this operator's private state; give it back with `put`.
    pub fn take<T: Default + 'static>(&mut self) -> Box<T> { self.e.rt.entry(self.id).or_default().state.take().and_then(|b| b.downcast::<T>().ok()).unwrap_or_default() }
    pub fn put<T: 'static>(&mut self, t: Box<T>) { self.e.rt.entry(self.id).or_default().state = Some(t); }
    pub fn info(&mut self, s: String) { self.e.rt.entry(self.id).or_default().info = s; }
    pub fn target(&self, n: &str) -> Option<NodeId> { self.e.g.resolve(self.base(), self.m(n)) }
    /// Cook the operator a path parameter points to.
    pub fn refer(&mut self, n: &str) -> Out { match self.target(n) { Some(t) if t != self.id => self.e.output(t, 0), _ => Out::None } }
    pub fn refer_img(&mut self, n: &str) -> Option<Arc<Tex>> { if let Out::Image(t) = self.refer(n) { Some(t) } else { None } }
    pub fn refer_sig(&mut self, n: &str) -> Option<Arc<Signal>> { if let Out::Signal(t) = self.refer(n) { Some(t) } else { None } }
    pub fn refer_mesh(&mut self, n: &str) -> Option<Arc<Mesh>> { if let Out::Mesh(t) = self.refer(n) { Some(t) } else { None } }
    pub fn refer_data(&mut self, n: &str) -> Option<Arc<Table>> { if let Out::Data(t) = self.refer(n) { Some(t) } else { None } }
    /// True once per press of a pulse parameter.
    pub fn uniform(&self) -> Uniform { Uniform { time: self.e.abs_time as f32, frame: self.e.abs_frame as f32, dt: self.e.dt, count: self.ins.len() as f32, passes: 1.0, ..Default::default() } }
}

// ---------- script bindings ----------
pub struct HostCx<'a> { pub e: &'a mut Engine, pub me: NodeId }
const PAR: &str = "par"; // a single parameter: handle = node, name = parameter
fn op(id: NodeId) -> V { V::Obj("op", id, "".into()) }
fn auto(t: &str) -> V { s(t) }
impl HostCx<'_> {
    fn base(&self) -> NodeId { match self.e.g.get(self.me) { Some(n) if n.is_comp() && self.me != ROOT => self.me, Some(n) => n.parent, None => ROOT } }
    /// Expressions on a component look first beside it, then inside it.
    fn find(&self, p: &str) -> Option<NodeId> { let n = self.e.g.get(self.me)?; self.e.g.resolve(n.parent, p).or_else(|| if n.is_comp() { self.e.g.resolve(self.me, p) } else { None }) }
    pub fn to_num(&mut self, v: &V) -> R<f64> { match v { V::Num(n) => Ok(*n), V::Int(n) => Ok(*n as f64), V::Bool(b) => Ok(*b as u8 as f64), V::Str(x) => x.trim().parse().map_err(|_| format!("expected a number, got '{x}'")), V::Obj(PAR, ..) => { let x = py::Host::attr(self, v, "val")?; self.to_num(&x) } V::Obj(..) => py::Host::number(self, v).ok_or_else(|| "expected a number".into()), V::None => Err("expected a number, got None".into()), _ => Err("expected a number".into()) } }
    pub fn show(&mut self, v: &V) -> String { match v { V::Obj(..) => py::Host::string(self, v), V::List(l) => format!("[{}]", l.borrow().clone().iter().map(|x| self.show(x)).collect::<Vec<_>>().join(", ")), V::Tuple(l) => format!("({})", l.iter().map(|x| self.show(x)).collect::<Vec<_>>().join(", ")), V::Dict(d) => format!("{{{}}}", d.borrow().clone().iter().map(|(k, x)| format!("{}: {}", self.show(k), self.show(x))).collect::<Vec<_>>().join(", ")), v => py::plain(v) } }
    fn text(&mut self, a: &[V], i: usize) -> R<String> { a.get(i).map(|v| self.show(v)).ok_or_else(|| "missing argument".into()) }
    fn set_par(&mut self, id: NodeId, name: &str, v: V) -> R<()> {
        let val = match &v { V::Str(x) => Value::Str(x.to_string()), V::Obj("op", i, _) => Value::Str(self.e.g.path(*i)), v => Value::Num(self.to_num(v)?) };
        let n = self.e.g.get_mut(id).ok_or("operator no longer exists")?;
        let nm = n.name.clone();
        let p = n.param_mut(name).ok_or_else(|| format!("{nm} has no parameter '{name}'"))?;
        let val = match (&p.def.kind, val) {
            (Kind::Menu(o), Value::Num(i)) => Value::Str(o[(i.max(0.0) as usize).min(o.len() - 1)].clone()),
            (Kind::Menu(o), Value::Str(x)) if !o.contains(&x) => return Err(format!("'{x}' is not one of: {}", o.join(", "))),
            (Kind::Float { .. } | Kind::Int { .. } | Kind::Toggle | Kind::Pulse, Value::Str(x)) => Value::Num(x.trim().parse().map_err(|_| format!("{name} expects a number"))?),
            (Kind::Int { .. }, Value::Num(x)) => Value::Num(x.floor()), (Kind::Str | Kind::File | Kind::Op, Value::Num(x)) => Value::Str(fmt_num(x)), (_, v) => v };
        p.value = val; p.expr = None; Ok(())
    }
    fn data(&mut self, id: NodeId) -> R<Arc<Table>> { self.e.table_of(id).ok_or_else(|| format!("{} holds no data", self.e.g.path(id))) }
    fn edit(&mut self, id: NodeId, f: impl FnOnce(&mut Table)) -> R<()> {
        let n = self.e.g.get_mut(id).ok_or("operator no longer exists")?;
        if n.family() != Family::Data { return Err(format!("{} is not a Data operator", n.name)); }
        let mut t = if n.ty.ty == "table" { Table::parse(&n.text) } else { Table::from_text(n.text.clone()) };
        f(&mut t); n.text = t.to_text(); n.touched += 1; Ok(())
    }
    fn channel(&mut self, id: NodeId, i: &V) -> R<V> {
        let Out::Signal(sg) = self.e.output(id, 0) else { return Err(format!("{} has no channels", self.e.g.path(id))) };
        let k = match i { V::Str(n) => sg.ch.iter().position(|c| *c.name == **n).ok_or_else(|| format!("no channel '{n}' in {}", self.e.g.path(id)))?, v => { let k = self.to_num(v)? as i64; if k < 0 || k as usize >= sg.ch.len() { return Err(format!("channel {k} is out of range")); } k as usize } };
        Ok(V::Obj("channel", id, sg.ch[k].name.as_str().into()))
    }
    fn chan_vals(&mut self, id: NodeId, n: &str) -> Vec<f32> { if let Out::Signal(sg) = self.e.output(id, 0) { sg.get(n).map(|c| c.v.clone()).unwrap_or_default() } else { vec![] } }
}
impl py::Host for HostCx<'_> {
    fn global(&mut self, n: &str) -> Option<V> {
        Some(match n { "me" => op(self.me), "absTime" => V::Obj("abstime", 0, "".into()), "timeline" => V::Obj("timeline", 0, "".into()), "root" => op(ROOT), "mouse" => V::Obj("mouse", 0, "".into()), "project" => V::Obj("project", 0, "".into()), _ => return None })
    }
    fn call(&mut self, n: &str, a: &[V], _kw: &[(String, V)]) -> Option<R<V>> {
        Some(match n {
            "op" => (|| Ok(match a.first() { Some(V::Int(i)) => { if self.e.g.get(*i as u32).is_some() { op(*i as u32) } else { V::None } } Some(o @ V::Obj("op", ..)) => o.clone(), _ => { let p = self.text(a, 0)?; self.find(&p).map_or(V::None, op) } }))(),
            "ops" => (|| { let p = self.text(a, 0)?; let b = self.e.g.get(self.me).map_or(ROOT, |n| n.parent); Ok(py::list(self.e.g.matches(b, &p).into_iter().map(op).collect())) })(),
            "parent" => { let k = match a.first() { Some(V::Int(i)) => *i, _ => 1 }; let mut c = self.me; for _ in 0..k.clamp(0, 64) { c = self.e.g.get(c).map_or(ROOT, |n| n.parent); } Ok(op(c)) }
            "key" => self.text(a, 0).map(|k| V::Bool(self.e.input.keys.contains(&k.to_lowercase()))),
            "run" => (|| { let src = self.text(a, 0)?; let me = self.me; self.e.run(me, &src)?; Ok(V::None) })(),
            _ => return None,
        })
    }
    fn attr(&mut self, o: &V, n: &str) -> R<V> {
        let V::Obj(k, id, sub) = o else { return Err("no attributes".into()) };
        let id = *id;
        Ok(match *k {
            "abstime" => match n { "seconds" => V::Num(self.e.abs_time), "frame" => V::Int(self.e.abs_frame as i64), "step" | "delta" => V::Num(self.e.dt as f64), "fps" => V::Num(self.e.fps as f64), _ => return Err(format!("absTime has no '{n}'")) },
            "timeline" => { let t = &self.e.g.timeline; match n { "frame" => V::Num(self.e.frame.floor()), "seconds" => V::Num(self.e.seconds()), "fps" | "rate" => V::Num(t.fps), "start" => V::Int(t.start), "end" => V::Int(t.end), "playing" => V::Bool(self.e.playing), "bpm" => V::Num(t.bpm), "beat" => V::Num(self.e.seconds() * t.bpm / 60.0), "fraction" => V::Num((self.e.frame - t.start as f64) / (t.end - t.start).max(1) as f64), "play" | "pause" => V::Bound(Box::new(o.clone()), n.into()), _ => return Err(format!("timeline has no '{n}'")) } }
            "mouse" => match n { "x" => V::Num(self.e.input.mouse[0] as f64), "y" => V::Num(self.e.input.mouse[1] as f64), "left" => V::Bool(self.e.input.buttons[0]), "right" => V::Bool(self.e.input.buttons[1]), "middle" => V::Bool(self.e.input.buttons[2]), _ => return Err(format!("mouse has no '{n}'")) },
            "project" => match n { "folder" => s(self.e.project_dir.to_string_lossy()), "quit" => V::Bound(Box::new(o.clone()), n.into()), _ => return Err(format!("project has no '{n}'")) },
            "pars" => { if self.e.g.get(id).and_then(|x| x.param(n)).is_none() { return Err(format!("{} has no parameter '{n}'", self.e.g.path(id))); } V::Obj(PAR, id, n.into()) }
            PAR => { let i = self.e.g.get(id).and_then(|x| x.params.iter().position(|p| *p.def.name == **sub)).ok_or("parameter no longer exists")?; match n {
                "val" => match self.e.param(id, i)? { Value::Num(x) => V::Num(x), Value::Str(x) => s(x) }, "expr" => self.e.g.nodes[&id].params[i].expr.as_ref().map_or(V::None, s), "name" => s(&**sub), "label" => s(&self.e.g.nodes[&id].params[i].def.label), "owner" => op(id),
                "default" => match &self.e.g.nodes[&id].params[i].def.default { Value::Num(x) => V::Num(*x), Value::Str(x) => s(x) }, "options" => match &self.e.g.nodes[&id].params[i].def.kind { Kind::Menu(m) => py::list(m.iter().map(s).collect()), _ => V::None },
                "eval" | "pulse" | "reset" => V::Bound(Box::new(o.clone()), n.into()), _ => { let v = self.attr(o, "val")?; if matches!(v, V::Str(_)) { V::Bound(Box::new(v), n.into()) } else { return Err(format!("parameters have no '{n}'")); } } } }
            "channel" => match n { "name" => s(&**sub), "vals" => py::list(self.chan_vals(id, sub).into_iter().map(|x| V::Num(x as f64)).collect()), "owner" => op(id), "eval" => V::Bound(Box::new(o.clone()), n.into()), _ => return Err(format!("channels have no '{n}'")) },
            "panel" => { let p = self.e.rt.get(&id).map_or([0.0; 3], |r| r.panel); match n { "u" => V::Num(p[0] as f64), "v" => V::Num(p[1] as f64), "select" | "state" => V::Bool(p[2] > 0.5), _ => return Err(format!("panel has no '{n}'")) } }
            "op" => {
                let Some(x) = self.e.g.get(id) else { return Err("operator no longer exists".into()) };
                match n {
                    "name" => s(&x.name), "path" => s(self.e.g.path(id)), "id" => V::Int(id as i64), "type" => s(x.ty.ty), "family" => s(x.family().name()), "digits" => { let d: String = x.name.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect(); d.parse().map_or(V::None, V::Int) }
                    "par" => V::Obj("pars", id, "".into()), "panel" => V::Obj("panel", id, "".into()), "children" => py::list(x.children.iter().map(|c| op(*c)).collect()), "inputs" => py::list(x.inputs.iter().flatten().map(|w| op(w.node)).collect()),
                    "outputs" => py::list(self.e.g.nodes.values().filter(|m| m.inputs.iter().flatten().any(|w| w.node == id)).map(|m| op(m.id)).collect()),
                    "x" => V::Num(x.pos[0] as f64), "y" => V::Num(x.pos[1] as f64), "text" => { if x.family() != Family::Data { return Err(format!("{} has no text", x.name)); } let t = self.data(id)?; s(t.to_text()) }
                    "kit" if id == ROOT => s(&self.e.g.kit.name()), "w" if x.ty.ty == "annotation" => V::Num(x.size[0] as f64), "h" if x.ty.ty == "annotation" => V::Num(x.size[1] as f64), "comment" => s(&x.comment), "bypass" => V::Bool(x.bypass), "display" => V::Bool(x.display), "error" => self.e.error(id).map_or(V::None, s), "cookTime" => V::Num(self.e.rt.get(&id).map_or(0.0, |r| r.ms as f64)),
                    "attributes" => match self.e.output(id, 0) { Out::Points(p) => py::list(p.names().iter().map(s).collect()), _ => return Err(format!("{} holds no points", self.e.g.path(id))) },
                    "numRows" => V::Int(self.data(id)?.grid().len() as i64), "numCols" => V::Int(self.data(id)?.cols().max(1) as i64),
                    "width" | "height" | "numChans" | "numSamples" | "rate" | "numPoints" | "numPrims" | "chans" => match (self.e.output(id, 0), n) { (Out::Image(t), "width") => V::Int(t.w as i64), (Out::Image(t), "height") => V::Int(t.h as i64), (Out::Signal(g), "numChans") => V::Int(g.ch.len() as i64), (Out::Signal(g), "numSamples") => V::Int(g.len() as i64), (Out::Signal(g), "rate") => V::Num(g.rate as f64), (Out::Signal(g), "chans") => py::list(g.ch.iter().map(|c| V::Obj("channel", id, c.name.as_str().into())).collect()), (Out::Mesh(m), "numPoints") => V::Int(m.pts.len() as i64), (Out::Mesh(m), "numPrims") => V::Int(m.prims.len() as i64), (Out::Points(p), "numPoints") => V::Int(self.e.gpu.count_of(&p)? as i64), _ => return Err(format!("{} has no '{n}'", self.e.g.path(id))) },
                    _ => V::Bound(Box::new(o.clone()), n.into()),
                }
            }
            _ => return Err(format!("no attribute '{n}'")),
        })
    }
    fn set_attr(&mut self, o: &V, n: &str, v: V) -> R<()> {
        let V::Obj(k, id, sub) = o else { return Err("cannot set attributes on this value".into()) };
        let id = *id;
        match *k {
            "pars" => self.set_par(id, n, v)?,
            PAR => match n { "val" => self.set_par(id, &sub.to_string(), v)?, "expr" => { let e = match &v { V::None => None, v => Some(self.show(v)) }; let p = self.e.g.get_mut(id).and_then(|x| x.param_mut(sub)).ok_or("parameter no longer exists")?; p.expr = e; } _ => return Err(format!("cannot set '{n}' on a parameter")) },
            "timeline" => { if n == "playing" { self.e.playing = self.to_num(&v)? != 0.0; return Ok(()); } let x = self.to_num(&v)?; let t = &mut self.e.g.timeline; match n { "frame" => self.e.frame = x, "fps" | "rate" => t.fps = x.clamp(1.0, 1000.0), "start" => t.start = x as i64, "end" => t.end = (x as i64).max(t.start), "bpm" => t.bpm = x.clamp(1.0, 999.0), _ => return Err(format!("cannot set timeline.{n}")) } }
            "op" => {
                if n == "name" { let t = self.show(&v); self.e.g.rename(id, &t); return Ok(()); }
                if n == "text" { let t = self.show(&v); return self.edit_text(id, t); }
                if n == "comment" { let t = self.show(&v); self.e.g.get_mut(id).ok_or("gone")?.comment = t; return Ok(()); }
                if n == "kit" && id == ROOT { let t = self.show(&v); self.e.g.kit = Kit::ALL.into_iter().find(|k| k.1.eq_ignore_ascii_case(&t)).ok_or("kit is designer, grid or both")?.0; return Ok(()); }
                let x = self.to_num(&v)?; let nd = self.e.g.get_mut(id).ok_or("operator no longer exists")?; if nd.ty.ty == "annotation" && (n == "w" || n == "h") { nd.size[(n == "h") as usize] = (x as f32).clamp(60.0, 20_000.0); return Ok(()); }
                match n { "x" => nd.pos[0] = x as f32, "y" => nd.pos[1] = x as f32, "bypass" => nd.bypass = x != 0.0, "viewer" => nd.viewer = x != 0.0,
                    "display" => { let p = nd.parent; nd.display = x != 0.0; if x != 0.0 && nd.family() == Family::Image { for c in self.e.g.nodes[&p].children.clone() { let m = self.e.g.nodes.get_mut(&c).unwrap(); if c != id && m.family() == Family::Image { m.display = false; } } } }
                    _ => return Err(format!("cannot set '{n}' on an operator")) }
            }
            _ => return Err(format!("cannot set '{n}'")),
        }
        Ok(())
    }
    fn index(&mut self, o: &V, i: &V) -> R<V> {
        let V::Obj(k, id, sub) = o else { return Err("cannot index".into()) };
        match *k {
            "op" => match self.e.g.out_family(*id, 0) {
                Some(Family::Data) => { let t = self.data(*id)?; let g = t.grid(); if let V::Tuple(rc) = i { if rc.len() != 2 { return Err("use [row, col]".into()); }
                    let r = match &rc[0] { V::Str(n) => t.row(n).ok_or_else(|| format!("no row '{n}'"))? as i64, v => self.to_num(v)? as i64 }; let c = match &rc[1] { V::Str(n) => t.col(n).ok_or_else(|| format!("no column '{n}'"))? as i64, v => self.to_num(v)? as i64 };
                    let r = if r < 0 { r + g.len() as i64 } else { r }; let row = g.get(r.max(0) as usize).ok_or_else(|| format!("row {r} is out of range"))?; let c = if c < 0 { c + row.len() as i64 } else { c };
                    row.get(c.max(0) as usize).map(|x| auto(x)).ok_or_else(|| format!("column {c} is out of range")) } else { Err("use [row, col]".into()) } }
                _ => self.channel(*id, i) },
            "channel" => { let v = self.chan_vals(*id, sub); let k = self.to_num(i)? as i64; let k = if k < 0 { k + v.len() as i64 } else { k }; v.get(k.max(0) as usize).map(|x| V::Num(*x as f64)).ok_or_else(|| "sample is out of range".into()) }
            "pars" => { let n = self.show(i); self.attr(o, &n) }
            PAR => { let v = self.attr(o, "val")?; if let (V::Str(x), Ok(k)) = (&v, self.to_num(i)) { return x.chars().nth(k as usize).map(|c| s(c.to_string())).ok_or_else(|| "index out of range".into()); } Err("parameters cannot be indexed".into()) }
            _ => Err("cannot index this value".into()),
        }
    }
    fn set_index(&mut self, o: &V, i: &V, v: V) -> R<()> {
        let V::Obj(k, id, _) = o else { return Err("cannot assign".into()) };
        if *k == "pars" { let n = self.show(i); return self.set_par(*id, &n, v); }
        let V::Tuple(rc) = i else { return Err("use [row, col] = value".into()) };
        let t = self.data(*id)?; let val = self.show(&v);
        let r = match &rc[0] { V::Str(n) => t.row(n).ok_or_else(|| format!("no row '{n}'"))?, v => self.to_num(v)?.max(0.0) as usize }; let c = match rc.get(1) { Some(V::Str(n)) => t.col(n).ok_or_else(|| format!("no column '{n}'"))?, Some(v) => self.to_num(v)?.max(0.0) as usize, None => 0 };
        if r > 100_000 || c > 10_000 { return Err("cell is out of range".into()); }
        self.edit(*id, |t| { while t.rows.len() <= r { t.rows.push(vec![]); } while t.rows[r].len() <= c { t.rows[r].push(String::new()); } t.rows[r][c] = val; })
    }
    fn method(&mut self, o: &V, m: &str, a: &[V], kw: &[(String, V)]) -> R<V> {
        let V::Obj(k, id, sub) = o else { return Err("no methods".into()) };
        let id = *id;
        match (*k, m) {
            ("timeline", "play") => { self.e.playing = true; return Ok(V::None); } ("timeline", "pause") => { self.e.playing = false; return Ok(V::None); } ("project", "quit") => { self.e.quit = true; return Ok(V::None); }
            (PAR, "eval") => return self.attr(o, "val"), (PAR, "pulse") => { self.e.pulse(id, sub); return Ok(V::None); } (PAR, "reset") => { if let Some(p) = self.e.g.get_mut(id).and_then(|n| n.param_mut(sub)) { p.value = p.def.default.clone(); p.expr = None; } return Ok(V::None); }
            ("channel", "eval") => { let v = self.chan_vals(id, sub); return Ok(V::Num(match a.first() { Some(i) => { let i = self.to_num(i)?; sample(&v, i as f32) } None => v.last().copied().unwrap_or(0.0) } as f64)); }
            ("op", _) => {} _ => return Err(format!("no method '{m}'")),
        }
        if self.e.g.get(id).is_none() { return Err("operator no longer exists".into()); }
        Ok(match m {
            "op" => { let p = self.text(a, 0)?; self.e.g.resolve(id, &p).map_or(V::None, op) } "ops" => { let p = self.text(a, 0)?; py::list(self.e.g.matches(id, &p).into_iter().map(op).collect()) } "parent" => op(self.e.g.nodes[&id].parent),
            "create" => { let t = self.text(a, 0)?; let n = match a.get(1) { Some(v) => Some(self.show(v)), None => None }; if self.e.g.nodes.len() > 20_000 { return Err("too many operators".into()); } let k = self.e.g.nodes[&id].children.len() as f32; let nid = self.e.g.create(id, &t, n.as_deref(), [(k % 8.0) * 180.0, (k / 8.0).floor() * 140.0])?;
                for (n, v) in kw { match n.as_str() { "text" if self.e.g.nodes[&nid].param("text").is_some() => self.set_par(nid, n, v.clone())?, "x" | "y" | "text" | "display" | "viewer" | "comment" => self.set_attr(&op(nid), n, v.clone())?, "w" | "h" if t == "annotation" => self.set_attr(&op(nid), n, v.clone())?, _ => self.set_par(nid, n, v.clone())? } } op(nid) }
            "copy" => { let V::Obj("op", src, _) = a.first().ok_or("copy() needs an operator")? else { return Err("copy() needs an operator".into()) }; let d = self.e.g.copy(&[*src]); let v = self.e.g.paste(id, &d, [160.0, 0.0])?; let n = *v.first().ok_or("nothing copied")?; if let Some(t) = a.get(1) { let t = self.show(t); self.e.g.rename(n, &t); } op(n) }
            "destroy" => { if id == ROOT { return Err("the root cannot be destroyed".into()); } self.e.kill.push(id); V::None }
            "connect" | "setInput" => { let (slot, src) = if m == "setInput" { (a.first(), a.get(1)) } else { (a.get(1), a.first()) }; let slot = match slot { Some(v) => self.to_num(v)? as usize, None => 0 }; let out = match a.get(2) { Some(v) => self.to_num(v)? as usize, None => 0 }; match src { Some(V::Obj("op", f, _)) => self.e.g.connect(*f, out, id, slot)?, Some(V::None) => self.e.g.disconnect(id, slot), _ => return Err("connect() needs an operator".into()) } op(id) }
            "store" => { let n = self.text(a, 0)?; let v = a.get(1).cloned().unwrap_or(V::None); self.e.storage.insert((id, n), v); V::None } "fetch" => { let n = self.text(a, 0)?; self.e.storage.get(&(id, n)).cloned().unwrap_or(a.get(1).cloned().unwrap_or(V::None)) }
            "cook" => { if let Some(n) = self.e.g.get_mut(id) { n.touched += 1; } V::None }
            "run" => { let f = match a.first() { Some(v) => self.show(v), None => String::new() }; if f.is_empty() { let t = self.e.g.nodes[&id].text.clone(); self.e.run(id, &t)?; V::None } else { self.e.callback(id, &f, &a[1..])?.unwrap_or(V::None) } }
            "sample" => { let Out::Image(t) = self.e.output(id, 0) else { return Err("sample() needs an Image operator".into()) }; let mut g = |n: &str, i: usize| -> R<f64> { match kw.iter().find(|k| k.0 == n).map(|k| k.1.clone()).or(a.get(i).cloned()) { Some(v) => self.to_num(&v), None => Ok(0.5) } }; let (u, v) = (g("u", 0)?, g("v", 1)?); let px = self.e.gpu.read(&t)?; let x = ((u * t.w as f64) as usize).min(t.w as usize - 1); let y = (((1.0 - v) * t.h as f64).max(0.0) as usize).min(t.h as usize - 1); V::Tuple(Rc::new(px[y * t.w as usize + x].iter().map(|c| V::Num(*c as f64)).collect())) }
            "point" => { let Out::Points(p) = self.e.output(id, 0) else { return Err("point() needs a Points operator".into()) }; let k = match a.first() { Some(v) => self.to_num(v)?.max(0.0) as usize, None => 0 }; let n = match a.get(1) { Some(v) => self.show(v), None => "pos".into() }; let v = self.e.gpu.read_attr(&p, &n, k.saturating_add(1).min(u32::MAX as usize) as u32)?; let w = p.width(&n).unwrap_or(1) as usize; let c = v.get(k * w..k * w + w).ok_or_else(|| format!("there is no point {k}"))?; if w == 1 { V::Num(c[0] as f64) } else { V::Tuple(Rc::new(c.iter().map(|c| V::Num(*c as f64)).collect())) } }
            "row" => { let g = self.data(id)?; let r = match a.first() { Some(V::Str(n)) => g.row(n), Some(v) => Some(self.to_num(v)? as usize), None => Some(0) }; r.and_then(|r| g.grid().get(r).cloned()).map_or(V::None, |r| py::list(r.iter().map(s).collect())) }
            "col" => { let g = self.data(id)?; let c = match a.first() { Some(V::Str(n)) => g.col(n), Some(v) => Some(self.to_num(v)? as usize), None => Some(0) }; c.map_or(V::None, |c| py::list(g.grid().iter().map(|r| s(r.get(c).map_or("", |x| x))).collect())) }
            "appendRow" | "appendCol" => { let cells: Vec<String> = match a.first() { Some(V::List(l)) => l.borrow().clone().iter().map(|v| self.show(v)).collect(), Some(V::Tuple(l)) => l.iter().map(|v| self.show(v)).collect(), Some(v) => vec![self.show(v)], None => vec![String::new()] }; self.edit(id, |t| if m == "appendRow" { t.rows.push(cells) } else { let n = t.cols(); for (i, c) in cells.into_iter().enumerate() { if t.rows.len() <= i { t.rows.push(vec![]); } t.rows[i].resize(n, String::new()); t.rows[i].push(c); } })?; V::None }
            "deleteRow" => { let r = match a.first() { Some(V::Str(n)) => self.data(id)?.row(n).ok_or("no such row")?, Some(v) => self.to_num(v)?.max(0.0) as usize, None => return Err("deleteRow() needs a row".into()) }; self.edit(id, |t| if r < t.rows.len() { t.rows.remove(r); })?; V::None }
            "clear" => { self.edit(id, |t| *t = if t.is_text { Table::from_text("") } else { Table::default() })?; V::None } "write" => { let t = self.text(a, 0)?; self.edit(id, |b| if b.is_text { b.text.push_str(&t) })?; V::None }
            "click" => { let u = match a.first() { Some(v) => self.to_num(v)? as f32, None => 1.0 }; let p = &mut self.e.rt.entry(id).or_default().panel; p[0] = u; p[2] = if p[2] > 0.5 { 0.0 } else { 1.0 }; V::None }
            "save" => { let p = self.text(a, 0)?; let Out::Image(t) = self.e.output(id, 0) else { return Err("save() needs an Image operator".into()) }; let d = self.e.gpu.read_rgba8(&t)?; let f = self.e.file(&p); image::save_buffer(&f, &d, t.w, t.h, image::ColorType::Rgba8).map_err(|e| format!("{}: {e}", f.display()))?; V::None }
            "addParameter" => { let n = Graph::clean_name(&self.text(a, 0)?); let kind = match a.get(1) { Some(v) => self.show(v), None => "float".into() }; self.e.g.get_mut(id).unwrap().add_custom(&n, &kind)?; V::Obj(PAR, id, n.as_str().into()) }
            _ => return Err(format!("operators have no method '{m}'")),
        })
    }
    fn number(&mut self, o: &V) -> Option<f64> {
        let V::Obj(k, id, sub) = o else { return None };
        match *k { PAR => { let i = self.e.g.get(*id)?.params.iter().position(|p| *p.def.name == **sub)?; match self.e.param(*id, i).ok()? { Value::Num(n) => Some(n), Value::Str(s) => s.trim().parse().ok() } } "channel" => { let Out::Signal(g) = self.e.output(*id, 0) else { return None }; g.val(sub).map(|v| v as f64) } "op" => Some(*id as f64 + 1.0).filter(|_| false), _ => None }
    }
    fn string(&mut self, o: &V) -> String {
        let V::Obj(k, id, sub) = o else { return String::new() };
        match *k { "op" => self.e.g.path(*id), PAR => { let i = self.e.g.get(*id).and_then(|n| n.params.iter().position(|p| *p.def.name == **sub)); i.and_then(|i| self.e.param(*id, i).ok()).map_or(String::new(), |v| v.text()) } "channel" => self.number(o).map_or(String::new(), |n| format!("{n}")), k => format!("<{k}>") }
    }
    fn iter(&mut self, o: &V) -> R<Vec<V>> {
        let V::Obj(k, id, sub) = o else { return Err("not iterable".into()) };
        Ok(match *k { "channel" => self.chan_vals(*id, sub).into_iter().map(|x| V::Num(x as f64)).collect(), "pars" => self.e.g.get(*id).map_or(vec![], |n| n.params.iter().map(|p| V::Obj(PAR, *id, p.def.name.as_str().into())).collect()), PAR => { let t = self.string(o); t.chars().map(|c| s(c.to_string())).collect() } _ => return Err("this object cannot be looped over; try .children, .chans or .par".into()) })
    }
    fn print(&mut self, t: &str) { self.e.say(Level::Info, t); }
}
impl HostCx<'_> { fn edit_text(&mut self, id: NodeId, t: String) -> R<()> { let n = self.e.g.get_mut(id).ok_or("operator no longer exists")?; if n.text != t { n.text = t; n.touched += 1; } Ok(()) } #[allow(dead_code)] fn inside(&self) -> NodeId { self.base() } }
impl Node {
    pub fn add_custom(&mut self, name: &str, kind: &str) -> R<()> {
        if self.param(name).is_some() { return Err(format!("parameter '{name}' already exists")); }
        let (kind, default) = match kind { "float" => (Kind::Float { min: 0.0, max: 1.0 }, Value::Num(0.0)), "int" => (Kind::Int { min: 0, max: 10 }, Value::Num(0.0)), "toggle" => (Kind::Toggle, Value::Num(0.0)), "text" | "str" => (Kind::Str, Value::Str(String::new())), "file" => (Kind::File, Value::Str(String::new())), "op" => (Kind::Op, Value::Str(String::new())), "pulse" => (Kind::Pulse, Value::Num(0.0)), k => return Err(format!("unknown parameter kind '{k}'")) };
        let d = ParamDef { name: name.into(), label: name.into(), page: "Custom".into(), kind, default: default.clone(), group: String::new(), color: false };
        self.params.push(Param { def: Arc::new(d), value: default, expr: None }); Ok(())
    }
}
