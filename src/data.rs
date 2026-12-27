//! The values that travel along wires.
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chan { pub name: String, pub v: Vec<f32> }
/// A bundle of named channels sharing a length and a sample rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Signal { pub rate: f32, pub ch: Vec<Chan>, 
    /// Audio-style signal: each cook carries only the samples elapsed since the last one.
    pub sliced: bool }
impl Default for Signal { fn default() -> Self { Signal { rate: 60.0, ch: vec![], sliced: false } } }
impl Signal {
    pub fn new(rate: f32) -> Self { Signal { rate, ..Default::default() } }
    pub fn single(rate: f32, v: impl IntoIterator<Item = (String, f32)>) -> Self { Signal { rate, sliced: false, ch: v.into_iter().map(|(name, v)| Chan { name, v: vec![v] }).collect() } }
    pub fn len(&self) -> usize { self.ch.first().map_or(0, |c| c.v.len()) }
    pub fn push(&mut self, n: impl Into<String>, v: Vec<f32>) { self.ch.push(Chan { name: n.into(), v }); }
    pub fn get(&self, n: &str) -> Option<&Chan> { self.ch.iter().find(|c| c.name == n) }
    /// Current value of channel `i`: the newest sample.
    pub fn last(&self, i: usize) -> f32 { self.ch.get(i).and_then(|c| c.v.last()).copied().unwrap_or(0.0) }
    pub fn val(&self, n: &str) -> Option<f32> { self.get(n).and_then(|c| c.v.last()).copied() }
    /// Make names unique, keeping order.
    pub fn dedup(&mut self) {
        let mut seen = std::collections::HashSet::new();
        for c in self.ch.iter_mut() {
            if !seen.insert(c.name.clone()) {
                let stem = c.name.trim_end_matches(|x: char| x.is_ascii_digit()).to_string();
                let mut i = 1; while !seen.insert(format!("{stem}{i}")) { i += 1; }
                c.name = format!("{stem}{i}");
            }
        }
    }
}
/// Linear interpolation into a channel at fractional index `x`, holding the ends.
pub fn sample(v: &[f32], x: f32) -> f32 {
    if v.is_empty() { return 0.0; }
    let x = x.clamp(0.0, (v.len() - 1) as f32);
    let i = x as usize;
    let a = v[i]; let b = v[(i + 1).min(v.len() - 1)];
    a + (b - a) * (x - i as f32)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table { pub rows: Vec<Vec<String>>, /// Free text rather than a grid.
    pub is_text: bool, pub text: String }
impl Table {
    pub fn from_text(s: impl Into<String>) -> Self { Table { rows: vec![], is_text: true, text: s.into() } }
    pub fn from_rows(rows: Vec<Vec<String>>) -> Self { Table { rows, is_text: false, text: String::new() } }
    pub fn parse(s: &str) -> Self {
        let sep = if s.lines().next().is_some_and(|l| l.contains('\t')) { '\t' } else { ',' };
        Self::from_rows(csv(s, sep))
    }
    pub fn grid(&self) -> Vec<Vec<String>> { if self.is_text { self.text.lines().map(|l| vec![l.to_string()]).collect() } else { self.rows.clone() } }
    pub fn cols(&self) -> usize { self.rows.iter().map(|r| r.len()).max().unwrap_or(0) }
    pub fn cell(&self, r: usize, c: usize) -> Option<&str> { self.rows.get(r)?.get(c).map(|s| s.as_str()) }
    pub fn row(&self, n: &str) -> Option<usize> { self.rows.iter().position(|r| r.first().is_some_and(|c| c == n)) }
    pub fn col(&self, n: &str) -> Option<usize> { self.rows.first()?.iter().position(|c| c == n) }
    pub fn to_text(&self) -> String { if self.is_text { self.text.clone() } else { self.rows.iter().map(|r| r.iter().map(|c| if c.contains(['\t', '\n', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() }).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n") } }
    pub fn to_csv(&self) -> String { self.grid().iter().map(|r| r.iter().map(|c| if c.contains([',', '\n', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() }).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n") }
}
fn csv(s: &str, sep: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut q) = (vec![], vec![], String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if q && it.peek() == Some(&'"') => { it.next(); cell.push('"'); }
            '"' if q || cell.is_empty() => q = !q,
            '\n' if !q => { row.push(std::mem::take(&mut cell)); rows.push(std::mem::take(&mut row)); }
            '\r' if !q => {}
            c if c == sep && !q => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); rows.push(row); }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point { pub p: Vec3, pub n: Vec3, pub uv: Vec2, pub c: Vec4, pub size: f32 }
impl Default for Point { fn default() -> Self { Point { p: Vec3::ZERO, n: Vec3::Z, uv: Vec2::ZERO, c: Vec4::ONE, size: 1.0 } } }
#[derive(Clone, Debug, PartialEq)]
pub struct Prim { pub v: Vec<u32>, /// Polygons are filled when closed, drawn as lines when open.
    pub closed: bool }
#[derive(Clone, Debug, Default)]
pub struct Mesh { pub pts: Vec<Point>, pub prims: Vec<Prim>, /// Per-point velocity for simulations, empty otherwise.
    pub vel: Vec<Vec3> }
impl Mesh {
    pub fn pt(&mut self, p: Vec3, n: Vec3, uv: Vec2) -> u32 { self.pts.push(Point { p, n, uv, ..Default::default() }); self.pts.len() as u32 - 1 }
    pub fn poly(&mut self, v: &[u32]) { self.prims.push(Prim { v: v.to_vec(), closed: true }); }
    pub fn line(&mut self, v: Vec<u32>) { self.prims.push(Prim { v, closed: false }); }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        if self.pts.is_empty() { return (Vec3::ZERO, Vec3::ZERO); }
        self.pts.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), q| (a.min(q.p), b.max(q.p)))
    }
    pub fn append(&mut self, o: &Mesh) {
        let k = self.pts.len() as u32;
        if !o.vel.is_empty() || !self.vel.is_empty() { self.vel.resize(self.pts.len(), Vec3::ZERO); self.vel.extend(&o.vel); self.vel.resize(self.pts.len() + o.pts.len(), Vec3::ZERO); }
        self.pts.extend_from_slice(&o.pts);
        self.prims.extend(o.prims.iter().map(|p| Prim { v: p.v.iter().map(|i| i + k).collect(), closed: p.closed }));
    }
    pub fn transform(&mut self, m: Mat4) {
        let nm = glam::Mat3::from_mat4(m).inverse().transpose();
        for p in self.pts.iter_mut() { p.p = m.transform_point3(p.p); p.n = (nm * p.n).normalize_or_zero(); }
    }
    pub fn face_normal(&self, p: &Prim) -> Vec3 {
        let mut n = Vec3::ZERO;
        for i in 0..p.v.len() { let a = self.pts[p.v[i] as usize].p; let b = self.pts[p.v[(i + 1) % p.v.len()] as usize].p; n += Vec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y)); }
        n
    }
    /// Smooth normals. Points that coincide (seams, poles) share theirs.
    pub fn smooth(&mut self) {
        let key = |p: Vec3| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64, (p.z * 1e4).round() as i64);
        let mut acc: std::collections::HashMap<_, Vec3> = Default::default();
        for pr in self.prims.iter().filter(|p| p.closed) { let n = self.face_normal(pr); for i in &pr.v { *acc.entry(key(self.pts[*i as usize].p)).or_default() += n; } }
        for p in self.pts.iter_mut() { if let Some(n) = acc.get(&key(p.p)) { p.n = n.normalize_or(Vec3::Z); } }
    }
    pub fn compact(&mut self) {
        let mut map = vec![u32::MAX; self.pts.len()];
        let mut pts = vec![];
        let mut vel = vec![];
        for pr in self.prims.iter_mut() { for i in pr.v.iter_mut() { let k = *i as usize; if map[k] == u32::MAX { map[k] = pts.len() as u32; pts.push(self.pts[k]); if let Some(v) = self.vel.get(k) { vel.push(*v); } } *i = map[k]; } }
        self.pts = pts; self.vel = vel;
    }
}

/// A GPU image.
#[derive(Debug)]
pub struct Tex { pub tex: wgpu::Texture, pub view: wgpu::TextureView, pub w: u32, pub h: u32, pub fmt: wgpu::TextureFormat }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MatKind { Flat, Phong, Pbr, Wire, Toon, Normals, Custom }
#[derive(Clone, Debug)]
pub struct Material { pub kind: MatKind, pub color: Vec4, pub specular: Vec3, pub emit: Vec3, pub rough: f32, pub metal: f32, pub shininess: f32, pub rim: f32,
    pub map: Option<Arc<Tex>>, pub env: Option<Arc<Tex>>, pub code: String, pub user: Vec4, pub additive: bool, /// Overlaps keep the brightest colour. Goes with `additive`.
    pub brightest: bool, pub two_sided: bool, pub wire_width: f32 }
impl Default for Material { fn default() -> Self { Material { kind: MatKind::Phong, color: Vec4::new(0.8, 0.8, 0.8, 1.0), specular: Vec3::splat(0.3), emit: Vec3::ZERO, rough: 0.5, metal: 0.0, shininess: 32.0, rim: 0.0, map: None, env: None, code: String::new(), user: Vec4::ZERO, additive: false, brightest: false, two_sided: true, wire_width: 1.0 } } }

#[derive(Clone, Default, Debug)]
pub enum Out { #[default] None, Image(Arc<Tex>), Signal(Arc<Signal>), Mesh(Arc<Mesh>), Data(Arc<Table>), Material(Arc<Material>), Points(Arc<crate::points::Points>) }
