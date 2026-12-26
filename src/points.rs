//! Points on the GPU: named attribute buffers shared between operators, compute kernels over them, and the
//! building blocks (prefix sum, sort, gather, neighbour grid, read-back) the point operators are made of.
//!
//! The number of points may only be known to the GPU (after deleting, or in a simulation), so `cap` bounds it and
//! `count` holds the real value. Attributes that are absent have a fixed default and cost nothing.
use crate::data::{Mesh, Point, Tex};
use crate::gpu::Gpu;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use wgpu::*;

/// Most points one operator may hold.
pub const MAX: u32 = 8_000_000;
/// Attributes every point has: name, numbers per point, WGSL default.
pub const BUILTIN: [(&str, u32, &str); 8] = [("pos", 3, "vec3f(0.0)"), ("vel", 3, "vec3f(0.0)"), ("color", 4, "vec4f(1.0)"), ("size", 1, "1.0"), ("normal", 3, "vec3f(0.0, 0.0, 1.0)"), ("uv", 2, "vec2f(0.0)"), ("id", 1, "f32(i)"), ("age", 1, "0.0")];
const HEAD: &str = include_str!("shaders/points.wgsl");
/// The part of the prelude that stands on its own.
fn basics() -> &'static str { &HEAD[..HEAD.find("// Smooth noise").unwrap()] }
/// Colour and noise helpers shared with image shaders.
fn library() -> &'static str { static L: OnceLock<String> = OnceLock::new(); L.get_or_init(|| { let s = include_str!("shaders/prelude.wgsl"); format!("{HEAD}{}", &s[s.find("fn hsv2rgb").unwrap()..]) }) }

#[derive(Clone, Debug)] pub struct Attr { pub name: String, pub w: u32, pub buf: Arc<Buffer> }
#[derive(Clone, Debug)] pub struct Points { pub cap: u32, /// The count, when the CPU knows it.
    pub exact: Option<u32>, pub count: Arc<Buffer>, pub attrs: Vec<Attr> }
impl Points {
    pub fn get(&self, n: &str) -> Option<&Attr> { self.attrs.iter().find(|a| a.name == n) }
    pub fn width(&self, n: &str) -> Option<u32> { self.get(n).map(|a| a.w).or_else(|| BUILTIN.iter().find(|b| b.0 == n).map(|b| b.1)) }
    pub fn set(&mut self, a: Attr) { match self.attrs.iter_mut().find(|x| x.name == a.name) { Some(x) => *x = a, None => self.attrs.push(a) } }
    pub fn names(&self) -> Vec<String> { let mut v: Vec<String> = BUILTIN.iter().map(|b| b.0.to_string()).collect(); v.extend(self.attrs.iter().filter(|a| !BUILTIN.iter().any(|b| b.0 == a.name)).map(|a| a.name.clone())); v }
    pub fn unknown(&self, n: &str) -> String { format!("there is no attribute '{n}'. These points have: {}", self.names().join(", ")) }
}
/// Attribute names end up in shader code, so they must be plain identifiers.
pub fn check_name(n: &str) -> Result<(), String> {
    const TAKEN: &str = " if else for while loop let var const fn return struct break continue switch case default true false discard enable alias override diagnostic requires continuing active array auto class common debug do double enum export extern final float half import in inline int inout interface module move mut namespace new null operator out package pass private public read self shared static super target template this type use using void with yield ";
    let mut c = n.chars();
    if c.next().is_some_and(|c| c.is_ascii_alphabetic()) && c.all(|c| c.is_ascii_alphanumeric() || c == '_') && !n.contains("__") && !TAKEN.contains(&format!(" {n} ")) { Ok(()) } else { Err(format!("'{n}' cannot be an attribute name: use letters, digits and _, starting with a letter")) }
}

/// A geometry's points as seen by the renderer.
#[derive(Clone)] pub struct Cloud { pub pts: Arc<Points>, pub world: Mat4, pub look: Option<Vec3>, /// Draw camera-facing dots instead of the object's mesh.
    pub sprite: bool, /// Middle and half size of the box around the points, in the world.
    pub bounds: (Vec3, Vec3) }
pub fn dot() -> Arc<Mesh> { static D: OnceLock<Arc<Mesh>> = OnceLock::new(); D.get_or_init(|| Arc::new(Mesh { pts: vec![Point::default()], ..Default::default() })).clone() }

/// Something a kernel can see: uniform, read-only or writable storage, texture, sampler.
#[derive(Clone, Copy)] pub enum Bd<'a> { U(&'a Buffer), R(&'a Buffer), W(&'a Buffer), T(&'a TextureView), S(&'a Sampler) }
#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable, Default)] pub struct Head { pub time: f32, pub frame: f32, pub dt: f32, pub cap: u32, pub row: u32, pub pass: u32, pub b: u32, pub c: u32 }
/// Running totals of one attribute: lowest, highest, sum, and how many values were finite.
pub type Stats = [f32; 16];
#[derive(Default)] struct Probe { last: Option<Stats>, wait: Option<(Buffer, Arc<AtomicBool>)>, ver: u64, used: u64, frame: Option<(Vec3, Vec3)> }
#[derive(Default)] pub struct Pool { free: Vec<(Arc<Buffer>, u64)>, pipes: HashMap<u64, Result<(ComputePipeline, BindGroupLayout), String>>, probes: HashMap<u64, Probe>, tick: u64 }
impl Pool {
    /// Once per frame: forget what has not been used for a while.
    pub fn end_frame(&mut self) { self.tick += 1; let t = self.tick; for (b, u) in self.free.iter_mut() { if Arc::strong_count(b) > 1 { *u = t; } } self.free.retain(|(_, u)| t - *u < 90); self.probes.retain(|_, p| t - p.used < 600); if self.pipes.len() > 800 { self.pipes.clear(); } }
}
/// Neighbour lookup: points sorted into hashed cells as wide as the search radius.
pub struct Cells { pub list: Arc<Buffer>, pub start: Arc<Buffer>, pub mask: u32 }
/// Visits the neighbours of `me`, calling `each_(other, offset, distance, weight)`. Crowded cells are sampled evenly
/// and the samples weigh more, so the cost stays bounded.
pub const NEAR: &str = "
fn cell_(q: vec3f) -> vec3i { return vec3i(clamp(floor(q / bitcast<f32>(u.b)), vec3f(-1e9), vec3f(1e9))); }
fn key_(c: vec3i) -> u32 { let v = vec3u(c); return pcg(v.x ^ pcg(v.y ^ pcg(v.z))) & u.c; }
fn near_(i: u32, q: vec3f, most: u32) {
  if (!fin3(q)) { return; }
  let R = bitcast<f32>(u.b); let c = cell_(q);
  for (var z = -1; z <= 1; z++) { for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
    let d = c + vec3i(x, y, z); let h = key_(d); let s = starts_[h]; let e = starts_[h + 1u]; let hop = max(1u, (e - s + most - 1u) / most);
    for (var k = s + pcg(i) % hop; k < e; k += hop) {
      let o = cells_[k]; if (o.w == i) { continue; } let g = bitcast<vec3f>(o.xyz); if (any(cell_(g) != d)) { continue; }
      let r = q - g; let l = length(r); if (l < R) { each_(o.w, r, l, f32(hop)); }
    }
  } } }
}
";
fn ty(w: u32) -> &'static str { match w { 1 => "f32", 2 => "vec2f", 3 => "vec3f", _ => "vec4f" } }

/// One program run once per point. The code defines `fn point(i: u32)` and works on `pt.pos`, `pt.color`...
/// `a_pos(k)` and `b_pos(k)` read any point of the first and second input. Only attributes the code names are bound.
#[derive(Default)] pub struct Job<'a> {
    pub a: Option<&'a Points>, pub b: Option<&'a Points>,
    /// Result size; left empty the result has the points of `a`.
    pub size: Option<(u32, Arc<Buffer>, Option<u32>)>,
    pub new: Vec<(String, u32)>, pub code: String, pub block: String, pub vals: Vec<f32>, pub head: Head,
    pub tex: Vec<(&'static str, Arc<Tex>)>, pub bufs: Vec<(&'static str, &'static str, &'static str, &'a Buffer)>,
}
#[derive(Default)] struct Used { pt: BTreeMap<String, bool>, a: BTreeSet<String>, b: BTreeSet<String> }
/// Find which attributes some code reads and writes.
fn scan_code(code: &str) -> Used {
    let mut u = Used::default(); let mut s = String::new();
    for l in code.lines() { s += l.split("//").next().unwrap(); s.push('\n'); }
    let c = s.as_bytes(); let id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i < c.len() {
        if !id(c[i]) || (i > 0 && (id(c[i - 1]) || c[i - 1] == b'.')) { i += 1; continue; }
        let mut j = i; while j < c.len() && id(c[j]) { j += 1; }
        let w = &s[i..j];
        if w == "pt" {
            let mut k = j; while k < c.len() && c[k].is_ascii_whitespace() { k += 1; }
            if c.get(k) == Some(&b'.') {
                k += 1; while k < c.len() && c[k].is_ascii_whitespace() { k += 1; }
                let n = k; while k < c.len() && id(c[k]) { k += 1; } let name = s[n..k].to_string();
                loop { while k < c.len() && c[k].is_ascii_whitespace() { k += 1; } match c.get(k) { Some(b'.') => { k += 1; while k < c.len() && id(c[k]) { k += 1; } } Some(b'[') => { let mut d = 0; while k < c.len() { if c[k] == b'[' { d += 1; } if c[k] == b']' { d -= 1; } k += 1; if d == 0 { break; } } } _ => break } }
                let (x, y) = (c.get(k).copied().unwrap_or(0), c.get(k + 1).copied().unwrap_or(0));
                let mut back = i; while back > 0 && (c[back - 1].is_ascii_whitespace() || c[back - 1] == b'(') { back -= 1; }
                let w = (x == b'=' && y != b'=') || (b"+-*/%&|^".contains(&x) && y == b'=') || (x == y && (x == b'+' || x == b'-')) || (back > 0 && c[back - 1] == b'&');
                if !name.is_empty() { *u.pt.entry(name).or_default() |= w; }
            }
        } else if c.get(j) == Some(&b'(') && w.len() > 2 { if let Some(n) = w.strip_prefix("a_") { u.a.insert(n.into()); } else if let Some(n) = w.strip_prefix("b_") { u.b.insert(n.into()); } }
        i = j;
    }
    u
}

impl Gpu {
    fn storage_check(&self, bytes: u64) -> Result<(), String> { let l = self.device.limits(); let m = l.max_buffer_size.min(l.max_storage_buffer_binding_size as u64); if bytes > m { Err(format!("too many points for this graphics card: that needs {} MB in one piece and the limit is {} MB", bytes >> 20, m >> 20)) } else { Ok(()) } }
    /// GPU memory from the pool. It comes back once every `Arc` to it is gone. Contents are undefined.
    pub fn store(&mut self, bytes: u64) -> Result<Arc<Buffer>, String> {
        self.storage_check(bytes)?;
        let b = bytes.max(256); let step = (b.next_power_of_two() / 8).max(256); let l = self.device.limits(); let size = b.next_multiple_of(step).min(l.max_buffer_size.min(l.max_storage_buffer_binding_size as u64) & !15).max(b.next_multiple_of(4));
        let t = self.pts.tick;
        if let Some((b, u)) = self.pts.free.iter_mut().find(|(b, _)| b.size() == size && Arc::strong_count(b) == 1) { *u = t; return Ok(b.clone()); }
        let sc = self.device.push_error_scope(ErrorFilter::OutOfMemory);
        let b = Arc::new(self.device.create_buffer(&BufferDescriptor { label: None, size, usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST | BufferUsages::VERTEX, mapped_at_creation: false }));
        if pollster::block_on(sc.pop()).is_some() { self.pts.free.retain(|(b, _)| Arc::strong_count(b) > 1); return Err("the graphics card is out of memory: use fewer points".into()); }
        self.pts.free.push((b.clone(), t)); Ok(b)
    }
    /// Values from the CPU. Never pooled: a queued write must not overtake recorded work.
    pub fn send(&self, d: &[u8]) -> Result<Arc<Buffer>, String> {
        self.storage_check(d.len() as u64)?;
        let sc = self.device.push_error_scope(ErrorFilter::OutOfMemory);
        let b = Arc::new(self.buffer(d, BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::VERTEX));
        if pollster::block_on(sc.pop()).is_some() { return Err("the graphics card is out of memory: use fewer points".into()); }
        Ok(b)
    }
    pub fn points_from(&self, n: usize, attrs: Vec<(&str, u32, Vec<f32>)>) -> Result<Points, String> {
        if n > MAX as usize { return Err(format!("{n} points is more than the limit of {MAX}")); }
        let mut p = Points { cap: n as u32, exact: Some(n as u32), count: self.send(bytemuck::bytes_of(&[n as u32, 0, 0, 0]))?, attrs: vec![] };
        for (name, w, mut v) in attrs { v.resize(n * w as usize, 0.0); p.attrs.push(Attr { name: name.into(), w, buf: self.send(bytemuck::cast_slice(&v))? }); }
        Ok(p)
    }
    /// Run a compute shader; `res` are its bindings 0, 1, 2...
    fn compute(&mut self, src: &str, res: &[Bd], groups: [u32; 2]) -> Result<(), String> {
        let l = self.device.limits();
        if l.max_compute_workgroups_per_dimension == 0 || l.max_storage_buffers_per_shader_stage == 0 { return Err("this graphics card cannot run compute shaders, which points need".into()); }
        let n = res.iter().filter(|r| matches!(r, Bd::R(_) | Bd::W(_))).count() as u32;
        if n > l.max_storage_buffers_per_shader_stage { return Err(format!("this uses {n} attribute buffers at once and the graphics card allows {}: use fewer attributes", l.max_storage_buffers_per_shader_stage)); }
        let key = crate::gpu::hash(src);
        if !self.pts.pipes.contains_key(&key) {
            let r = self.module(src).and_then(|m| {
                let es: Vec<BindGroupLayoutEntry> = res.iter().enumerate().map(|(i, r)| BindGroupLayoutEntry { binding: i as u32, visibility: ShaderStages::COMPUTE, count: None, ty: match r {
                    Bd::U(_) => BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    Bd::R(_) => BindingType::Buffer { ty: BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                    Bd::W(_) => BindingType::Buffer { ty: BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None },
                    Bd::T(_) => BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2, multisampled: false }, Bd::S(_) => BindingType::Sampler(SamplerBindingType::Filtering) } }).collect();
                let sc = self.device.push_error_scope(ErrorFilter::Validation);
                let bl = self.device.create_bind_group_layout(&BindGroupLayoutDescriptor { label: None, entries: &es });
                let pl = self.device.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bl)], immediate_size: 0 });
                let p = self.device.create_compute_pipeline(&ComputePipelineDescriptor { label: None, layout: Some(&pl), module: &m, entry_point: Some("main_"), compilation_options: Default::default(), cache: None });
                match pollster::block_on(sc.pop()) { Some(e) => Err(e.to_string()), None => Ok((p, bl)) }
            });
            self.pts.pipes.insert(key, r);
        }
        let (p, bl) = self.pts.pipes[&key].clone()?;
        let es: Vec<BindGroupEntry> = res.iter().enumerate().map(|(i, r)| BindGroupEntry { binding: i as u32, resource: match r { Bd::U(b) | Bd::R(b) | Bd::W(b) => b.as_entire_binding(), Bd::T(t) => BindingResource::TextureView(t), Bd::S(s) => BindingResource::Sampler(s) } }).collect();
        let bg = self.device.create_bind_group(&BindGroupDescriptor { label: None, layout: &bl, entries: &es });
        let mut cp = self.enc().begin_compute_pass(&Default::default());
        cp.set_pipeline(&p); cp.set_bind_group(0, &bg, &[]); cp.dispatch_workgroups(groups[0], groups[1], 1);
        Ok(())
    }
    fn groups(&self, items: u32, h: &mut Head) -> [u32; 2] { let m = self.device.limits().max_compute_workgroups_per_dimension.max(1); let g = items.div_ceil(64).max(1); let x = g.min(m); h.cap = items; h.row = x * 64; [x, g.div_ceil(x)] }
    /// Internal kernel: `body` declares bindings from 1 on and `fn go(i: u32)`, run for 0..items.
    fn run_over(&mut self, body: &str, items: u32, h: [u32; 3], res: &[Bd]) -> Result<(), String> {
        if items == 0 { return Ok(()); }
        let mut u = Head { pass: h[0], b: h[1], c: h[2], ..Default::default() }; let g = self.groups(items, &mut u);
        let ub = self.buffer(bytemuck::bytes_of(&u), BufferUsages::UNIFORM);
        let src = format!("{}{body}\n@compute @workgroup_size(64) fn main_(@builtin(global_invocation_id) g: vec3u) {{ let i = g.x + g.y * u.row; if (i < u.cap) {{ go(i); }} }}", basics());
        let mut r = vec![Bd::U(&ub)]; r.extend_from_slice(res);
        self.compute(&src, &r, g)
    }
    /// Run a per-point program; returns the points with the written attributes replaced.
    pub fn job(&mut self, j: Job) -> Result<Points, String> {
        let used = scan_code(&j.code);
        let (cap, count, exact) = match (&j.size, j.a) { (Some(s), _) => s.clone(), (None, Some(a)) => (a.cap, a.count.clone(), a.exact), _ => return Err("nothing to work on".into()) };
        if cap > MAX { return Err(format!("{cap} points is more than the limit of {MAX}")); }
        let same = j.size.is_none();
        let none = Points { cap: 0, exact: Some(0), count: count.clone(), attrs: vec![] };
        let (pa, pb) = (j.a.unwrap_or(&none), j.b.unwrap_or(&none));
        let width = |n: &str| pa.width(n).or_else(|| j.new.iter().find(|x| x.0 == n).map(|x| x.1));
        let mut res = vec![]; let mut decl = String::new();
        let mut list: Vec<(String, Bd)> = vec![];
        list.push(("var<storage, read> cnt_: array<u32>;".into(), Bd::R(&count)));
        let mut access = String::new();
        let mut reader = |side: &str, p: &'_ Points, n: &str, w: u32, list: &mut Vec<(String, Arc<Buffer>)>| {
            match p.get(n) {
                Some(a) => { list.push((format!("var<storage, read> {side}_{n}_: array<f32>;"), a.buf.clone())); let v = (0..w).map(|c| format!("{side}_{n}_[i * {w}u + {c}u]")).collect::<Vec<_>>().join(", "); access += &format!("fn {side}_{n}(i: u32) -> {0} {{ return {0}({v}); }}\n", ty(w)); }
                None => access += &format!("fn {side}_{n}(i: u32) -> {} {{ return {}; }}\n", ty(w), BUILTIN.iter().find(|b| b.0 == n).map_or(format!("{}(0.0)", ty(w)), |b| b.2.to_string())),
            }
        };
        let mut held: Vec<(String, Arc<Buffer>)> = vec![];
        let mut fields = String::new(); let (mut load, mut save) = (String::new(), String::new()); let mut outs = vec![];
        let mut need: BTreeSet<&str> = used.a.iter().map(|s| s.as_str()).filter(|s| *s != "count").collect(); need.extend(used.pt.keys().map(|s| s.as_str()));
        for n in need { let w = width(n).ok_or_else(|| pa.unknown(n))?; reader("a", pa, n, w, &mut held); }
        for n in used.b.iter().filter(|s| *s != "count") { let w = pb.width(n).ok_or_else(|| pb.unknown(n))?; reader("b", pb, n, w, &mut held); }
        if used.a.contains("count") { held.push(("var<storage, read> a_n_: array<u32>;".into(), pa.count.clone())); access += "fn a_count() -> u32 { return a_n_[0]; }\n"; }
        if used.b.contains("count") { if j.b.is_some() { held.push(("var<storage, read> b_n_: array<u32>;".into(), pb.count.clone())); access += "fn b_count() -> u32 { return b_n_[0]; }\n"; } else { access += "fn b_count() -> u32 { return 0u; }\n"; } }
        for (n, wr) in &used.pt {
            let w = width(n).unwrap(); fields += &format!("{n}: {}, ", ty(w)); load += &format!("  pt.{n} = a_{n}(i);\n");
            if *wr { let b = self.store(cap as u64 * w as u64 * 4)?; if w == 1 { save += &format!("  o_{n}_[i] = pt.{n};\n"); } else { for c in 0..w { save += &format!("  o_{n}_[i * {w}u + {c}u] = pt.{n}[{c}];\n"); } } outs.push((format!("var<storage, read_write> o_{n}_: array<f32>;"), Attr { name: n.clone(), w, buf: b })); }
        }
        for (d, b) in &held { list.push((d.clone(), Bd::R(b))); }
        for (d, a) in &outs { list.push((d.clone(), Bd::W(&a.buf))); }
        for (n, mode, t, b) in &j.bufs { list.push((format!("var<storage, {mode}> {n}: {t};"), if *mode == "read" { Bd::R(b) } else { Bd::W(b) })); }
        let samp = self.clamp.clone();
        if !j.tex.is_empty() { list.push(("var smp_: sampler;".into(), Bd::S(&samp))); }
        for (n, t) in &j.tex { list.push((format!("var {n}_: texture_2d<f32>;"), Bd::T(&t.view))); access += &format!("fn {n}(uv: vec2f) -> vec4f {{ return textureSampleLevel({n}_, smp_, vec2f(uv.x, 1.0 - uv.y), 0.0); }}\n"); }
        let mut head = j.head; let g = self.groups(cap, &mut head);
        let ub = self.buffer(bytemuck::bytes_of(&head), BufferUsages::UNIFORM);
        let vals = if j.vals.is_empty() { vec![0.0; 4] } else { j.vals }; let pb_ = self.buffer(bytemuck::cast_slice(&vals), BufferUsages::UNIFORM);
        let block = if j.block.is_empty() { "@group(0) @binding(1) var<uniform> p: vec4f;\n".to_string() } else { j.block };
        res.extend([Bd::U(&ub), Bd::U(&pb_)]);
        for (i, (d, b)) in list.iter().enumerate() { decl += &format!("@group(0) @binding({}) {d}\n", i + 2); res.push(*b); }
        let before = format!("{}{block}{decl}{access}struct Pt {{ {} }}\nvar<private> pt: Pt;\n", library(), if fields.is_empty() { "none_: f32, " } else { &fields });
        let src = format!("{before}{}\n@compute @workgroup_size(64) fn main_(@builtin(global_invocation_id) g: vec3u) {{\n  let i = g.x + g.y * u.row; if (i >= u.cap || i >= cnt_[0]) {{ return; }}\n{load}  point(i);\n{save}}}\n", j.code);
        if cap > 0 { self.compute(&src, &res, g).map_err(|e| crate::ops::image::shift_lines(&e.replace("┌─ :", "┌─ wgsl:"), before.lines().count()))?; } else { self.check_only(&src).map_err(|e| crate::ops::image::shift_lines(&e.replace("┌─ :", "┌─ wgsl:"), before.lines().count()))?; }
        let mut o = if same { pa.clone() } else { Points { cap, exact, count: count.clone(), attrs: vec![] } };
        for (_, a) in outs { o.set(a); }
        Ok(o)
    }
    /// With no points there is nothing to run, but mistakes in the code still have to show.
    fn check_only(&mut self, src: &str) -> Result<(), String> { let k = crate::gpu::hash(src); if self.pts.pipes.contains_key(&k) { return Ok(()); } self.module(src).map(|_| ()) }

    // ----- building blocks -----
    pub fn fill(&mut self, b: &Buffer, n: u32, v: u32) -> Result<(), String> { self.run_over("@group(0) @binding(1) var<storage, read_write> o: array<u32>;\nfn go(i: u32) { o[i] = u.pass_; }", n, [v, 0, 0], &[Bd::W(b)]) }
    /// Kernel over blocks of 256 numbers, one workgroup each. `body` declares bindings from 1 on, `load(k)` and
    /// `fn block(j: u32, i: u32)`, and shares `w`: before `block` runs, `w[i]` holds the sum of the values before `i`.
    fn run_blocks(&mut self, body: &str, value: &str, blocks: u32, h: [u32; 3], res: &[Bd]) -> Result<(), String> {
        let m = self.device.limits().max_compute_workgroups_per_dimension.max(1); let x = blocks.min(m);
        let u = Head { pass: h[0], b: h[1], c: h[2], cap: blocks, row: x, ..Default::default() }; let ub = self.buffer(bytemuck::bytes_of(&u), BufferUsages::UNIFORM);
        let src = format!("{}var<workgroup> w: array<{value}, 256>;\nvar<workgroup> last: {value};\n{body}
@compute @workgroup_size(256) fn main_(@builtin(workgroup_id) g: vec3u, @builtin(local_invocation_index) i: u32) {{
  let j = g.x + g.y * u.row; if (j >= u.cap) {{ return; }}
  let v = load(j * 256u + i); if (i < 255u) {{ w[i + 1u] = v; }} else {{ last = v; w[0] = {value}(); }} workgroupBarrier();
  for (var s = 1u; s < 256u; s *= 2u) {{ var t = w[i]; if (i >= s) {{ t += w[i - s]; }} workgroupBarrier(); w[i] = t; workgroupBarrier(); }}
  block(j, i);
}}", basics());
        let mut r = vec![Bd::U(&ub)]; r.extend_from_slice(res); self.compute(&src, &r, [x, blocks.div_ceil(x.max(1))])
    }
    /// Replace each of the first `n` numbers by the sum of those before it.
    pub fn scan(&mut self, a: &Buffer, n: u32) -> Result<(), String> {
        if n == 0 { return Ok(()); }
        const LOAD: &str = "fn load(k: u32) -> u32 { if (k < u.pass_) { return a[k]; } return 0u; }\n";
        if n <= 256 { return self.run_blocks(&format!("@group(0) @binding(1) var<storage, read_write> a: array<u32>;\n{LOAD}fn block(j: u32, i: u32) {{ if (i < u.pass_) {{ a[i] = w[i]; }} }}"), "u32", 1, [n, 0, 0], &[Bd::W(a)]); }
        let m = n.div_ceil(256); let t = self.store(m as u64 * 4)?;
        self.run_blocks(&format!("@group(0) @binding(1) var<storage, read> a: array<u32>;\n@group(0) @binding(2) var<storage, read_write> t: array<u32>;\n{LOAD}fn block(j: u32, i: u32) {{ if (i == 0u) {{ t[j] = w[255] + last; }} }}"), "u32", m, [n, 0, 0], &[Bd::R(a), Bd::W(&t)])?;
        self.scan(&t, m)?;
        self.run_blocks(&format!("@group(0) @binding(1) var<storage, read_write> a: array<u32>;\n@group(0) @binding(2) var<storage, read> t: array<u32>;\n{LOAD}fn block(j: u32, i: u32) {{ let k = j * 256u + i; if (k < u.pass_) {{ a[k] = t[j] + w[i]; }} }}"), "u32", m, [n, 0, 0], &[Bd::W(a), Bd::R(&t)])
    }
    /// Make the identity of each point explicit before their order changes.
    fn with_id(&mut self, p: &Points) -> Result<Points, String> {
        let mut o = p.clone(); if p.get("id").is_some() { return Ok(o); }
        let b = self.store(p.cap as u64 * 4)?; self.run_over("@group(0) @binding(1) var<storage, read_write> o: array<f32>;\nfn go(i: u32) { o[i] = f32(i); }", p.cap, [0; 3], &[Bd::W(&b)])?;
        o.set(Attr { name: "id".into(), w: 1, buf: b }); Ok(o)
    }
    /// New points whose number `i` is the old number `ix[i]`.
    pub fn gather(&mut self, p: &Points, ix: &Buffer, cap: u32, count: Arc<Buffer>, exact: Option<u32>) -> Result<Points, String> {
        let p = self.with_id(p)?; let mut o = Points { cap, exact, count, attrs: vec![] };
        for a in &p.attrs { let b = self.store(cap as u64 * a.w as u64 * 4)?;
            let set: String = (0..a.w).map(|c| format!("o[i * {0}u + {c}u] = a[k * {0}u + {c}u]; ", a.w)).collect();
            self.run_over(&format!("@group(0) @binding(1) var<storage, read> a: array<f32>;\n@group(0) @binding(2) var<storage, read> ix: array<u32>;\n@group(0) @binding(3) var<storage, read> n: array<u32>;\n@group(0) @binding(4) var<storage, read_write> o: array<f32>;\nfn go(i: u32) {{ if (i >= n[0]) {{ return; }} let k = ix[i]; {set}}}"), cap, [0; 3], &[Bd::R(&a.buf), Bd::R(ix), Bd::R(&o.count.clone()), Bd::W(&b)])?;
            o.attrs.push(Attr { buf: b, ..a.clone() }); }
        Ok(o)
    }
    /// Keep the points whose flag is 1. `flags` has room for one more than `cap`; it is used up.
    pub fn compact(&mut self, p: &Points, flags: &Buffer) -> Result<Points, String> {
        self.scan(flags, p.cap + 1)?;
        let ix = self.store(p.cap as u64 * 4)?; let n = self.store(16)?;
        self.run_over("@group(0) @binding(1) var<storage, read> s: array<u32>;\n@group(0) @binding(2) var<storage, read_write> ix: array<u32>;\nfn go(i: u32) { if (s[i + 1u] != s[i]) { ix[s[i]] = i; } }", p.cap, [0; 3], &[Bd::R(flags), Bd::W(&ix)])?;
        self.enc().copy_buffer_to_buffer(flags, p.cap as u64 * 4, &n, 0, 4);
        self.gather(p, &ix, p.cap, n, None)
    }
    /// Order of the keys from lowest to highest, equal keys staying in order. `bits` is how many low bits matter.
    pub fn sort(&mut self, keys: &Buffer, n: u32, bits: u32) -> Result<Arc<Buffer>, String> {
        let size = n as u64 * 4; let mut k = [self.store(size)?, self.store(size)?]; let mut v = [self.store(size)?, self.store(size)?];
        self.enc().copy_buffer_to_buffer(keys, 0, &k[0], 0, size.max(4));
        self.run_over("@group(0) @binding(1) var<storage, read_write> o: array<u32>;\nfn go(i: u32) { o[i] = i; }", n, [0; 3], &[Bd::W(&v[0])])?;
        if n == 0 { return Ok(v[0].clone()); }
        // Four bits at a time. Within a block, 16 counters of 8 bits travel in one vec4u: none can pass 255.
        let blocks = n.div_ceil(256); let h = self.store(blocks as u64 * 64)?;
        const DIGIT: &str = "fn digit(k: u32) -> u32 { if (k < u.c) { return (k_[k] >> u.pass_) & 15u; } return 16u; }\nfn load(k: u32) -> vec4u { let d = digit(k); var o = vec4u(0u); if (d < 16u) { o[d >> 2u] = 1u << ((d & 3u) * 8u); } return o; }\nfn part(v: vec4u, d: u32) -> u32 { return (v[d >> 2u] >> ((d & 3u) * 8u)) & 255u; }\n";
        for s in (0..bits).step_by(4) {
            self.run_blocks(&format!("@group(0) @binding(1) var<storage, read> k_: array<u32>;\n@group(0) @binding(2) var<storage, read_write> h: array<u32>;\n{DIGIT}fn block(j: u32, i: u32) {{ if (i < 16u) {{ h[i * u.b + j] = part(w[255], i) + part(last, i); }} }}"), "vec4u", blocks, [s, blocks, n], &[Bd::R(&k[0]), Bd::W(&h)])?;
            self.scan(&h, blocks * 16)?;
            self.run_blocks(&format!("@group(0) @binding(1) var<storage, read> k_: array<u32>;\n@group(0) @binding(2) var<storage, read> v: array<u32>;\n@group(0) @binding(3) var<storage, read> h: array<u32>;\n@group(0) @binding(4) var<storage, read_write> ko: array<u32>;\n@group(0) @binding(5) var<storage, read_write> vo: array<u32>;\n{DIGIT}fn block(j: u32, i: u32) {{ let q = j * 256u + i; let d = digit(q); if (d < 16u) {{ let t = h[d * u.b + j] + part(w[i], d); ko[t] = k_[q]; vo[t] = v[q]; }} }}"), "vec4u", blocks, [s, blocks, n], &[Bd::R(&k[0]), Bd::R(&v[0]), Bd::R(&h), Bd::W(&k[1]), Bd::W(&v[1])])?;
            k.swap(0, 1); v.swap(0, 1);
        }
        let [v, _] = v; Ok(v)
    }
    pub fn cells(&mut self, p: &Points, radius: f32) -> Result<Cells, String> {
        let slots = p.cap.next_power_of_two().max(64); let mask = slots - 1; let r = radius.to_bits();
        let (n, cur, list) = (self.store((slots as u64 + 1) * 4)?, self.store((slots as u64 + 1) * 4)?, self.store(p.cap as u64 * 16)?);
        self.fill(&n, slots + 1, 0)?;
        const K: &str = "fn cell_(q: vec3f) -> vec3i { return vec3i(clamp(floor(q / bitcast<f32>(u.b)), vec3f(-1e9), vec3f(1e9))); }\nfn key_(c: vec3i) -> u32 { let v = vec3u(c); return pcg(v.x ^ pcg(v.y ^ pcg(v.z))) & u.c; }\n@group(0) @binding(1) var<storage, read> a: array<f32>;\n@group(0) @binding(2) var<storage, read> n: array<u32>;\n@group(0) @binding(3) var<storage, read_write> h: array<atomic<u32>>;\n";
        let zero; let pos = match p.get("pos") { Some(a) => &a.buf, None => { zero = self.store(p.cap as u64 * 12)?; self.fill(&zero, p.cap * 3, 0)?; &zero } };
        self.run_over(&format!("{K}fn go(i: u32) {{ let q = vec3f(a[i * 3u], a[i * 3u + 1u], a[i * 3u + 2u]); if (i < n[0] && fin3(q)) {{ atomicAdd(&h[key_(cell_(q))], 1u); }} }}"), p.cap, [0, r, mask], &[Bd::R(pos), Bd::R(&p.count), Bd::W(&n)])?;
        self.scan(&n, slots + 1)?;
        self.enc().copy_buffer_to_buffer(&n, 0, &cur, 0, (slots as u64 + 1) * 4);
        self.run_over(&format!("{K}@group(0) @binding(4) var<storage, read_write> o: array<vec4u>;\nfn go(i: u32) {{ let q = vec3f(a[i * 3u], a[i * 3u + 1u], a[i * 3u + 2u]); if (i < n[0] && fin3(q)) {{ let t = atomicAdd(&h[key_(cell_(q))], 1u); o[t] = vec4u(bitcast<vec3u>(q), i); }} }}"), p.cap, [0, r, mask], &[Bd::R(pos), Bd::R(&p.count), Bd::W(&cur), Bd::W(&list)])?;
        Ok(Cells { list, start: n, mask })
    }
    /// A count computed on the GPU: a WGSL expression over a(), the first count, and b(), the second.
    pub fn count_expr(&mut self, e: &str, a: &Points, b: &Points) -> Result<Arc<Buffer>, String> {
        let n = self.store(16)?;
        self.run_over(&format!("@group(0) @binding(1) var<storage, read> x: array<u32>;\n@group(0) @binding(2) var<storage, read> y: array<u32>;\n@group(0) @binding(3) var<storage, read_write> o: array<u32>;\nfn go(i: u32) {{ let a = x[0]; let b = y[0]; o[0] = {e}; }}"), 1, [0; 3], &[Bd::R(&a.count), Bd::R(&b.count), Bd::W(&n)])?; Ok(n)
    }
    /// All points of every input, one after the other.
    pub fn merge(&mut self, ps: &[&Points], keep_ids: bool) -> Result<Points, String> {
        let total: u64 = ps.iter().map(|p| p.cap as u64).sum(); if total > MAX as u64 { return Err(format!("{total} points is more than the limit of {MAX}")); } let cap = total as u32;
        let k = ps.len() as u32; let off = self.store((k as u64 + 1) * 4)?; self.fill(&off, k + 1, 0)?;
        for (i, p) in ps.iter().enumerate() { self.enc().copy_buffer_to_buffer(&p.count, 0, &off, i as u64 * 4, 4); }
        self.scan(&off, k + 1)?; let n = self.store(16)?; self.enc().copy_buffer_to_buffer(&off, k as u64 * 4, &n, 0, 4);
        let exact = ps.iter().map(|p| p.exact).sum::<Option<u32>>(); let mut o = Points { cap, exact, count: n, attrs: vec![] };
        let mut names: Vec<(String, u32)> = vec![];
        for a in ps.iter().flat_map(|p| &p.attrs) { match names.iter().find(|n| n.0 == a.name) { Some(n) if n.1 != a.w => return Err(format!("the attribute '{}' has {} numbers in one input and {} in another", a.name, n.1, a.w)), Some(_) => {} None => names.push((a.name.clone(), a.w)) } }
        if !keep_ids { names.retain(|n| n.0 != "id"); } else if !names.iter().any(|n| n.0 == "id") { names.push(("id".into(), 1)); }
        for (n, w) in names {
            let b = self.store(cap as u64 * w as u64 * 4)?;
            for (i, p) in ps.iter().enumerate() {
                let save = if w == 1 { format!("o_[k] = a_{n}(i);") } else { format!("let v = a_{n}(i); for (var c = 0u; c < {w}u; c++) {{ o_[k * {w}u + c] = v[c]; }}") };
                self.job(Job { a: Some(p), new: vec![(n.clone(), w)], code: format!("fn point(i: u32) {{ let k = off_[u.b] + i; {save} }}"), head: Head { b: i as u32, ..Default::default() }, bufs: vec![("off_", "read", "array<u32>", &off), ("o_", "read_write", "array<f32>", &b)], ..Default::default() })?;
            }
            o.attrs.push(Attr { name: n, w, buf: b });
        }
        Ok(o)
    }

    // ----- reading back -----
    fn stage(&mut self, b: &Buffer, bytes: u64) -> Buffer { let s = self.device.create_buffer(&BufferDescriptor { label: None, size: bytes.max(4), usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false }); self.enc().copy_buffer_to_buffer(b, 0, &s, 0, bytes); self.flush(); s }
    /// Copy GPU memory back. Waits for the graphics card.
    pub fn fetch(&mut self, b: &Buffer, bytes: u64) -> Result<Vec<u8>, String> {
        if bytes == 0 { return Ok(vec![]); } let s = self.stage(b, bytes); s.map_async(MapMode::Read, .., |_| {});
        self.device.poll(PollType::wait_indefinitely()).map_err(|e| e.to_string())?; Ok(s.get_mapped_range(..).map_err(|e| format!("{e:?}"))?.to_vec())
    }
    pub fn count_of(&mut self, p: &Points) -> Result<u32, String> { if let Some(n) = p.exact { return Ok(n); } let b = self.fetch(&p.count.clone(), 4)?; Ok(bytemuck::pod_read_unaligned::<u32>(&b[..4]).min(p.cap)) }
    /// The first `most` values of an attribute, defaults included.
    pub fn read_attr(&mut self, p: &Points, n: &str, most: u32) -> Result<Vec<f32>, String> {
        let w = p.width(n).ok_or_else(|| p.unknown(n))?; let k = self.count_of(p)?.min(most);
        match p.get(n) { Some(a) => { let v = self.fetch(&a.buf.clone(), k as u64 * w as u64 * 4)?; Ok(bytemuck::pod_collect_to_vec(&v)) }
            None => Ok((0..k).flat_map(|i| match n { "color" => vec![1.0; 4], "size" => vec![1.0], "normal" => vec![0.0, 0.0, 1.0], "id" => vec![i as f32], _ => vec![0.0; w as usize] }).collect()) }
    }
    fn reduce(&mut self, p: &Points, a: &Attr) -> Result<Arc<Buffer>, String> {
        let width = |n: u32| if n <= 64 { 1 } else { n.div_ceil(4096) * 64 }; // invocations side by side read values side by side
        let mut m = width(p.cap); let mut cur = self.store(m as u64 * 64)?;
        self.run_over("@group(0) @binding(1) var<storage, read> a: array<f32>;\n@group(0) @binding(2) var<storage, read> n: array<u32>;\n@group(0) @binding(3) var<storage, read_write> o: array<vec4f>;
fn go(j: u32) { var lo = vec4f(3.4e38); var hi = vec4f(-3.4e38); var s = vec4f(0.0); var c = 0.0; let hop = select(64u, 1u, u.cap == 1u); let at = (j / 64u) * 4096u + j % 64u; let e = min(at + 64u * hop, n[0]);
  for (var k = at; k < e; k += hop) { var v = vec4f(0.0); var ok = true; for (var q = 0u; q < u.pass_; q++) { let x = a[k * u.pass_ + q]; v[q] = x; ok = ok && fin(x); } if (ok) { lo = min(lo, v); hi = max(hi, v); s += v; c += 1.0; } }
  o[j * 4u] = lo; o[j * 4u + 1u] = hi; o[j * 4u + 2u] = s; o[j * 4u + 3u] = vec4f(c, 0.0, 0.0, 0.0); }", m, [a.w, 0, 0], &[Bd::R(&a.buf), Bd::R(&p.count), Bd::W(&cur)])?;
        while m > 1 { let k = width(m); let t = self.store(k as u64 * 64)?;
            self.run_over("@group(0) @binding(1) var<storage, read> a: array<vec4f>;\n@group(0) @binding(2) var<storage, read_write> o: array<vec4f>;
fn go(j: u32) { var lo = vec4f(3.4e38); var hi = vec4f(-3.4e38); var s = vec4f(0.0); var c = vec4f(0.0); let hop = select(64u, 1u, u.cap == 1u); let at = (j / 64u) * 4096u + j % 64u; let e = min(at + 64u * hop, u.pass_);
  for (var k = at; k < e; k += hop) { lo = min(lo, a[k * 4u]); hi = max(hi, a[k * 4u + 1u]); s += a[k * 4u + 2u]; c += a[k * 4u + 3u]; }
  o[j * 4u] = lo; o[j * 4u + 1u] = hi; o[j * 4u + 2u] = s; o[j * 4u + 3u] = c; }", k, [m, 0, 0], &[Bd::R(&cur), Bd::W(&t)])?;
            cur = t; m = k; }
        Ok(cur)
    }
    /// Totals of an attribute. Unless `now`, the answer is the last one that arrived, usually a frame or two old, and
    /// nothing waits. `key` names who is asking, `ver` changes with the points.
    pub fn stats(&mut self, key: u64, ver: u64, p: &Points, n: &str, now: bool) -> Result<Stats, String> {
        let mut st = self.pts.probes.remove(&key).unwrap_or_default(); st.used = self.pts.tick;
        if let Some((b, ok)) = &st.wait && ok.load(Ordering::Acquire) { if let Ok(m) = b.get_mapped_range(..) { st.last = Some(bytemuck::pod_read_unaligned(&m[..64])); } st.wait = None; }
        let empty = [0.0; 16];
        let first = now || (st.last.is_none() && st.wait.is_none());
        if first || (st.wait.is_none() && st.ver != ver) {
            let a = match p.get(n) { Some(a) => a.clone(), None => { // an absent attribute still has a value: bake it
                let w = p.width(n).ok_or_else(|| p.unknown(n))?; let t = self.job(Job { a: Some(p), new: vec![(n.into(), w)], code: format!("fn point(i: u32) {{ pt.{n} = a_{n}(i); }}"), ..Default::default() })?; t.get(n).cloned().ok_or("no such attribute")? } };
            let r = self.reduce(p, &a)?; st.ver = ver;
            if first { let v = self.fetch(&r, 64)?; st.last = Some(bytemuck::pod_read_unaligned(&v[..64])); st.wait = None; }
            else { let s = self.stage(&r, 64); let ok = Arc::new(AtomicBool::new(false)); let o = ok.clone(); s.map_async(MapMode::Read, .., move |r| if r.is_ok() { o.store(true, Ordering::Release); }); st.wait = Some((s, ok)); }
        }
        let l = st.last.unwrap_or(empty); self.pts.probes.insert(key, st); Ok(if l[12] < 0.5 { empty } else { l })
    }
    /// Middle and half size of the box around the points, steady enough to frame a view with.
    pub fn bounds(&mut self, key: u64, ver: u64, p: &Points, now: bool) -> (Vec3, Vec3) {
        let Ok(s) = self.stats(key, ver, p, "pos", now) else { return (Vec3::ZERO, Vec3::ONE) };
        let (lo, hi) = (Vec3::new(s[0], s[1], s[2]), Vec3::new(s[4], s[5], s[6])); let (c, h) = ((lo + hi) * 0.5, (hi - lo) * 0.5); let r = h.length();
        let e = self.pts.probes.get_mut(&key).unwrap();
        match e.frame { Some((oc, oh)) if (c - oc).length() < oh.length() * 0.1 && r < oh.length() * 1.02 && r > oh.length() * 0.75 => (oc, oh), _ => { let f = (c, h * 1.05); e.frame = Some(f); f } }
    }
    /// Per-instance transforms and colours for the renderer, straight from point attributes.
    pub fn instances(&mut self, c: &Cloud) -> Result<Arc<Buffer>, String> {
        let p = &*c.pts; let b = self.store(p.cap as u64 * 80)?;
        for (n, w) in [("rot", 3), ("scale", 3)] { if p.get(n).is_some_and(|a| a.w != w) { return Err(format!("the attribute '{n}' must have {w} numbers to place copies")); } }
        let (rot, scale) = (p.get("rot").is_some() && !c.sprite, p.get("scale").is_some() && !c.sprite);
        let mut vals = c.world.to_cols_array().to_vec(); vals.extend(c.look.unwrap_or_default().extend(c.look.is_some() as u8 as f32).to_array());
        let code = format!("fn point(i: u32) {{
  let q = pt.pos; var k = vec3f(pt.size){}; var R = mat3x3f(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);
  {}
  if (p.look.w > 0.5) {{ let f = -unit(p.look.xyz - q, vec3f(0.0, 0.0, -1.0)); let s = unit(cross(vec3f(0.0, 1.0, 0.0), f), vec3f(1.0, 0.0, 0.0)); R = mat3x3f(s, cross(f, s), f) * R; }}
  var at = q; if (!fin3(q) || !fin3(k)) {{ at = vec3f(0.0); k = vec3f(0.0); }}
  inst_[i * 5u] = p.w * vec4f(R[0] * k.x, 0.0); inst_[i * 5u + 1u] = p.w * vec4f(R[1] * k.y, 0.0); inst_[i * 5u + 2u] = p.w * vec4f(R[2] * k.z, 0.0); inst_[i * 5u + 3u] = p.w * vec4f(at, 1.0); inst_[i * 5u + 4u] = pt.color;
}}", if scale { " * pt.scale" } else { "" }, if rot { "let e = radians(pt.rot); let c = cos(e); let s = sin(e); R = mat3x3f(c.z * c.y, s.z * c.y, -s.y, c.z * s.y * s.x - s.z * c.x, s.z * s.y * s.x + c.z * c.x, c.y * s.x, c.z * s.y * c.x + s.z * s.x, s.z * s.y * c.x - c.z * s.x, c.y * c.x);" } else { "" });
        self.job(Job { a: Some(p), code, block: "struct P { w: mat4x4f, look: vec4f }\n@group(0) @binding(1) var<uniform> p: P;\n".into(), vals, bufs: vec![("inst_", "read_write", "array<vec4f>", &b)], ..Default::default() })?;
        Ok(b)
    }
    /// Buffer rows into a texture. `row` is bytes per row, a multiple of 256.
    pub fn buffer_to_tex(&mut self, b: &Buffer, row: u32, t: &Tex) { let (w, h) = (t.w, t.h); self.enc().copy_buffer_to_texture(TexelCopyBufferInfo { buffer: b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, t.tex.as_image_copy(), Extent3d { width: w, height: h, depth_or_array_layers: 1 }); }
}
