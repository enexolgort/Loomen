//! glTF 2.0 files (.gltf and .glb): a careful reader, playback of their animations, and a writer.
//! Files may come from anywhere, so every offset, count and link is checked before use.
use super::*;
use glam::{Mat3, Vec2, Vec4};
use serde_json::{Value as J, json};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Weak, mpsc};

const MAX_FILE: u64 = 512 << 20;
/// Points and indices a file may expand to in total; small files can point at the same data many times.
const MAX_ITEMS: usize = 20_000_000;
const MAX_PIXELS: usize = 200_000_000;
const MAX_INST: usize = 200_000;

struct GNode { name: String, kids: Vec<usize>, trs: Trs, fixed: Option<Mat4>, mesh: Option<usize>, skin: Option<usize> }
struct GPrim { mesh: Arc<Mesh>, mat: Option<usize>, joints: Vec<[u16; 4]>, weights: Vec<[f32; 4]> }
struct GMat { name: String, color: Vec4, rough: f32, metal: f32, emit: Vec3, pic: Option<usize>, cut: Option<f32>, flat: bool, blend: bool, two: bool }
struct Pic { w: u32, h: u32, px: Vec<u8> }
struct Skin { joints: Vec<usize>, back: Vec<Mat4> }
#[derive(Clone, Copy, PartialEq)] enum Path3 { Move, Turn, Grow }
#[derive(Clone, Copy, PartialEq)] enum Ease { Step, Line, Cubic }
struct Track { node: usize, what: Path3, ease: Ease, t: Vec<f32>, v: Vec<f32> }
struct Clip { name: String, tracks: Vec<Track>, end: f32 }
#[derive(Default)] pub struct Doc { nodes: Vec<GNode>, roots: Vec<usize>, meshes: Vec<(String, Vec<GPrim>)>, mats: Vec<GMat>, pics: Vec<Option<Pic>>, skins: Vec<Skin>, clips: Vec<Clip>, notes: Vec<String> }
type R<T> = Result<T, String>;

// ---------- reading ----------
fn arr<'a>(j: &'a J, k: &str) -> &'a [J] { j.get(k).and_then(J::as_array).map_or(&[], |v| v) }
fn idx(j: &J, k: &str) -> Option<usize> { j.get(k)?.as_u64().and_then(|v| usize::try_from(v).ok()) }
fn text(j: &J, k: &str) -> String { j.get(k).and_then(J::as_str).unwrap_or("").chars().take(200).collect() }
fn num(j: &J, k: &str, d: f32) -> f32 { j.get(k).and_then(J::as_f64).map(|v| v as f32).filter(|v| v.is_finite()).unwrap_or(d) }
fn nums<const N: usize>(j: &J, k: &str, d: [f32; N]) -> [f32; N] { let v = arr(j, k); if v.len() < N { return d; } std::array::from_fn(|i| v[i].as_f64().map(|x| x as f32).filter(|x| x.is_finite()).unwrap_or(d[i])) }
fn base64(s: &str) -> R<Vec<u8>> {
    let (mut o, mut acc, mut n) = (Vec::with_capacity(s.len() / 4 * 3), 0u32, 0);
    for c in s.bytes() { let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, b'=' => break, b'\r' | b'\n' | b' ' => continue, _ => return Err("damaged embedded data".into()) }; acc = acc << 6 | v as u32; n += 6; if n >= 8 { n -= 8; o.push((acc >> n) as u8); acc &= (1 << n) - 1; } } Ok(o)
}
fn to_base64(b: &[u8]) -> String { const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"; let mut s = String::with_capacity(b.len() / 3 * 4 + 4); for c in b.chunks(3) { let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..4 { s.push(if i <= c.len() { A[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); } } s }
/// A file next to the model. Anything that leads out of the model's folder is refused, links included.
fn beside(dir: &Path, uri: &str) -> R<Vec<u8>> {
    let mut b = vec![]; let u = uri.as_bytes(); let mut i = 0; while i < u.len() { if u[i] == b'%' && let Some(h) = uri.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { b.push(h); i += 3; } else { b.push(u[i]); i += 1; } }
    let name = String::from_utf8(b).map_err(|_| "damaged file name")?; let bad = || format!("refused to open '{}': it is outside the model's folder", name.chars().take(80).collect::<String>());
    if name.contains(':') || name.contains('\\') || name.contains('\0') || !Path::new(&name).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) { return Err(bad()); }
    let f = std::fs::canonicalize(dir.join(&name)).map_err(|e| format!("{name}: {e}"))?; let home = std::fs::canonicalize(dir).map_err(|e| e.to_string())?; if !f.starts_with(&home) { return Err(bad()); }
    slurp(&f).map_err(|e| format!("{name}: {e}"))
}
fn slurp(f: &Path) -> R<Vec<u8>> {
    use std::io::Read; let m = std::fs::metadata(f).map_err(|e| e.to_string())?; if !m.is_file() { return Err("this is not a file".into()); } if m.len() > MAX_FILE { return Err("file is larger than 512 MB".into()); }
    let mut b = vec![]; std::fs::File::open(f).map_err(|e| e.to_string())?.take(MAX_FILE).read_to_end(&mut b).map_err(|e| e.to_string())?; Ok(b)
}

struct Rd<'a> { j: &'a J, bufs: Vec<Vec<u8>>, left: Cell<usize> }
/// How one accessor is laid out: kind of number, how many per item, and whether integers stand for fractions.
struct Acc<'a> { a: &'a J, n: usize, kind: u64, wide: usize, frac: bool }
fn size_of(kind: u64) -> R<usize> { Ok(match kind { 5120 | 5121 => 1, 5122 | 5123 => 2, 5125 | 5126 => 4, _ => return Err("unknown kind of number".into()) }) }
fn value(b: &[u8], kind: u64, frac: bool) -> f32 {
    let (v, m) = match kind { 5120 => (b[0] as i8 as f32, 127.0), 5121 => (b[0] as f32, 255.0), 5122 => (i16::from_le_bytes([b[0], b[1]]) as f32, 32767.0), 5123 => (u16::from_le_bytes([b[0], b[1]]) as f32, 65535.0), 5125 => (u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32, 4294967295.0), _ => { let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]); return if f.is_finite() { f } else { 0.0 }; } };
    if frac { (v / m).max(-1.0) } else { v }
}
impl<'a> Rd<'a> {
    fn spend(&self, n: usize) -> R<()> { let l = self.left.get(); if n > l { return Err("the model is too big (over 20 million values)".into()); } self.left.set(l - n); Ok(()) }
    fn view(&self, i: usize) -> R<(&[u8], usize)> {
        let v = arr(self.j, "bufferViews").get(i).ok_or("a link to missing data")?; let b = self.bufs.get(idx(v, "buffer").unwrap_or(usize::MAX)).ok_or("a link to a missing buffer")?;
        let (o, l) = (idx(v, "byteOffset").unwrap_or(0), idx(v, "byteLength").ok_or("data without a length")?); let e = o.checked_add(l).filter(|e| *e <= b.len()).ok_or("the file is cut short")?; Ok((&b[o..e], idx(v, "byteStride").unwrap_or(0)))
    }
    fn acc(&self, i: usize) -> R<Acc<'a>> {
        let a = arr(self.j, "accessors").get(i).ok_or("a link to missing data")?; let kind = idx(a, "componentType").unwrap_or(0) as u64; size_of(kind)?;
        let wide = match a.get("type").and_then(J::as_str).unwrap_or("") { "SCALAR" => 1, "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, "MAT4" => 16, _ => return Err("unknown data layout".into()) };
        Ok(Acc { a, n: idx(a, "count").ok_or("data without a count")?, kind, wide, frac: a.get("normalized").and_then(J::as_bool).unwrap_or(false) })
    }
    /// Raw bytes of `n` items of `size`, checked, as (start, step).
    fn span(&self, view: usize, off: usize, n: usize, size: usize) -> R<(&[u8], usize)> {
        let (b, st) = self.view(view)?; let st = if st == 0 { size } else { st }; if st < size { return Err("overlapping data".into()); } if n == 0 { return Ok((&[], st)); }
        let need = (n - 1).checked_mul(st).and_then(|x| x.checked_add(size)).and_then(|x| x.checked_add(off)); if need.is_none_or(|x| x > b.len()) { return Err("the file is cut short".into()); } Ok((&b[off..], st))
    }
    fn floats(&self, i: usize, wide: usize) -> R<Vec<f32>> {
        let a = self.acc(i)?; if a.wide != wide { return Err(format!("expected {wide} numbers per item, found {}", a.wide)); } self.spend(a.n.checked_mul(wide.div_ceil(4)).ok_or("the model is too big")?)?; let s = size_of(a.kind)?;
        let mut o = vec![0.0; a.n * wide];
        if let Some(v) = idx(a.a, "bufferView") { let (b, st) = self.span(v, idx(a.a, "byteOffset").unwrap_or(0), a.n, s * wide)?; for (k, o) in o.chunks_exact_mut(wide).enumerate() { for (c, x) in o.iter_mut().enumerate() { *x = value(&b[k * st + c * s..], a.kind, a.frac); } } }
        if let Some(sp) = a.a.get("sparse") {
            let n = idx(sp, "count").unwrap_or(0); let (si, sv) = (sp.get("indices").unwrap_or(&J::Null), sp.get("values").unwrap_or(&J::Null)); let ki = idx(si, "componentType").unwrap_or(0) as u64; let zi = size_of(ki)?;
            let at = self.ints(idx(si, "bufferView").ok_or("damaged sparse data")?, idx(si, "byteOffset").unwrap_or(0), n, ki, zi)?; let (b, _) = self.span(idx(sv, "bufferView").ok_or("damaged sparse data")?, idx(sv, "byteOffset").unwrap_or(0), n, s * wide)?;
            for (k, t) in at.into_iter().enumerate() { let t = t as usize; if t >= a.n { return Err("damaged sparse data".into()); } for c in 0..wide { o[t * wide + c] = value(&b[(k * wide + c) * s..], a.kind, a.frac); } }
        }
        Ok(o)
    }
    fn ints(&self, view: usize, off: usize, n: usize, kind: u64, size: usize) -> R<Vec<u32>> { let (b, st) = self.span(view, off, n, size)?; self.spend(n)?; Ok((0..n).map(|k| { let b = &b[k * st..]; match kind { 5121 => b[0] as u32, 5123 => u16::from_le_bytes([b[0], b[1]]) as u32, 5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]), _ => 0 } }).collect()) }
    fn index(&self, i: usize) -> R<Vec<u32>> { let a = self.acc(i)?; if a.wide != 1 || !matches!(a.kind, 5121 | 5123 | 5125) { return Err("damaged corner list".into()); } match idx(a.a, "bufferView") { Some(v) => self.ints(v, idx(a.a, "byteOffset").unwrap_or(0), a.n, a.kind, size_of(a.kind)?), None => { self.spend(a.n)?; Ok(vec![0; a.n]) } } }

    fn prim(&self, p: &J, notes: &mut Vec<String>) -> R<GPrim> {
        let at = p.get("attributes").unwrap_or(&J::Null); let pos = self.floats(idx(at, "POSITION").ok_or("a part without positions")?, 3)?; let n = pos.len() / 3; let mut m = Mesh::default();
        m.pts = pos.chunks_exact(3).map(|p| Point { p: Vec3::from_slice(p), ..Default::default() }).collect(); let same = |l: usize, w: &str| if l < n { Err(format!("too few {w}")) } else { Ok(()) };
        let normals = idx(at, "NORMAL"); if let Some(i) = normals { let v = self.floats(i, 3)?; same(v.len() / 3, "normals")?; for (p, v) in m.pts.iter_mut().zip(v.chunks_exact(3)) { p.n = Vec3::from_slice(v).normalize_or(Vec3::Z); } }
        // Image rows count down from the top in the file, up from the bottom here.
        if let Some(i) = idx(at, "TEXCOORD_0") { let v = self.floats(i, 2)?; same(v.len() / 2, "texture coordinates")?; for (p, v) in m.pts.iter_mut().zip(v.chunks_exact(2)) { p.uv = Vec2::new(v[0], 1.0 - v[1]); } }
        if let Some(i) = idx(at, "COLOR_0") { let w = self.acc(i)?.wide; if w == 3 || w == 4 { let v = self.floats(i, w)?; same(v.len() / w, "colours")?; for (p, v) in m.pts.iter_mut().zip(v.chunks_exact(w)) { p.c = shown(Vec4::new(v[0], v[1], v[2], if w == 4 { v[3] } else { 1.0 })); } } }
        let ix = match idx(p, "indices") { Some(i) => self.index(i)?, None => { self.spend(n)?; (0..n as u32).collect() } }; if ix.iter().any(|i| *i as usize >= n) { return Err("a corner that does not exist".into()); }
        match p.get("mode").and_then(J::as_u64).unwrap_or(4) {
            0 => { if ix.len() != n { let q = m.pts.clone(); m.pts = ix.iter().map(|i| q[*i as usize]).collect(); } }
            1 => for c in ix.chunks_exact(2) { m.line(c.to_vec()); }, 2 => { let mut v = ix.clone(); v.extend(ix.first()); m.line(v); } 3 => m.line(ix),
            4 => { m.prims.reserve(ix.len() / 3); for c in ix.chunks_exact(3) { m.poly(c); } }
            5 => for (k, c) in ix.windows(3).enumerate() { if k % 2 == 0 { m.poly(c) } else { m.poly(&[c[1], c[0], c[2]]) } }, 6 => for c in ix.windows(2).skip(1) { m.poly(&[ix[0], c[0], c[1]]); },
            k => return Err(format!("unknown shape kind {k}")),
        }
        if normals.is_none() { m.smooth(); } if !arr(p, "targets").is_empty() { note(notes, "morph targets are ignored"); }
        let (mut joints, mut weights) = (vec![], vec![]); let skinned = p.get("mode").and_then(J::as_u64) != Some(0);
        if skinned && let (Some(a), Some(b)) = (idx(at, "JOINTS_0"), idx(at, "WEIGHTS_0")) { let (x, y) = (self.floats(a, 4)?, self.floats(b, 4)?); same(x.len() / 4, "joints")?; same(y.len() / 4, "weights")?; joints = x.chunks_exact(4).take(n).map(|c| std::array::from_fn(|i| c[i].clamp(0.0, 65535.0) as u16)).collect(); weights = y.chunks_exact(4).take(n).map(|c| { let w: [f32; 4] = std::array::from_fn(|i| c[i].max(0.0)); let s: f32 = w.iter().sum(); if s > 0.0 { w.map(|x| x / s) } else { [1.0, 0.0, 0.0, 0.0] } }).collect(); }
        Ok(GPrim { mesh: Arc::new(m), mat: idx(p, "material"), joints, weights })
    }
}
fn note(v: &mut Vec<String>, s: &str) { if v.len() < 12 && !v.iter().any(|x| x == s) { v.push(s.into()); } }
/// Files hold colours as light amounts; the renderer works with the values a screen shows.
fn shown(c: Vec4) -> Vec4 { let f = |x: f32| x.max(0.0).powf(1.0 / 2.2); Vec4::new(f(c.x), f(c.y), f(c.z), c.w.clamp(0.0, 1.0)) }
fn stored(c: Vec4) -> [f32; 4] { let f = |x: f32| x.clamp(0.0, 1.0).powf(2.2); [f(c.x), f(c.y), f(c.z), c.w.clamp(0.0, 1.0)] }

/// Read a whole model. `dir` is the folder external files may come from.
pub fn parse(b: &[u8], dir: &Path) -> R<Doc> {
    let word = |i: usize| b.get(i..i + 4).map(|w| u32::from_le_bytes(w.try_into().unwrap()) as usize); let mut bin: Option<&[u8]> = None;
    let js: &[u8] = if b.starts_with(b"glTF") {
        if word(4) != Some(2) { return Err("only version 2 of the format is supported".into()); } let (mut at, mut js) = (12, None);
        while let (Some(l), Some(k)) = (word(at), word(at + 4)) { let c = (at + 8).checked_add(l).and_then(|e| b.get(at + 8..e)).ok_or("the file is cut short")?; match k { 0x4E4F534A if js.is_none() => js = Some(c), 0x004E4942 if bin.is_none() => bin = Some(c), _ => {} } at += 8 + l; }
        js.ok_or("the file has no contents")?
    } else { b };
    let j: J = serde_json::from_slice(js).map_err(|_| "this is not a glTF file, or it is damaged")?; if !j.is_object() { return Err("this is not a glTF file".into()); }
    if !j.get("asset").and_then(|a| a.get("version")).and_then(J::as_str).is_some_and(|v| v.starts_with("2.")) { return Err("only version 2 of the format is supported".into()); }
    let mut doc = Doc::default();
    for x in arr(&j, "extensionsRequired").iter().filter_map(J::as_str) { match x { "KHR_materials_unlit" | "KHR_mesh_quantization" | "KHR_materials_emissive_strength" => {} x if x.contains("draco") || x.contains("meshopt") => return Err(format!("its shapes are compressed ({x}), which is not supported: export it without compression")), x => note(&mut doc.notes, &format!("{} is ignored", x.chars().take(60).collect::<String>())) } }
    let mut bufs = vec![]; let mut total = 0;
    for (i, q) in arr(&j, "buffers").iter().enumerate() {
        let want = idx(q, "byteLength").unwrap_or(0); let d = match q.get("uri").and_then(J::as_str) { None => { if i != 0 { return Err("a buffer without contents".into()); } bin.unwrap_or(&[]).to_vec() } Some(u) => fetch(u, dir)? };
        if d.len() < want { return Err("the file is cut short".into()); } total += d.len(); if total as u64 > MAX_FILE { return Err("the model is larger than 512 MB".into()); } bufs.push(d);
    }
    let rd = Rd { j: &j, bufs, left: Cell::new(MAX_ITEMS) };
    let mut pixels = 0; for q in arr(&j, "images").iter().take(1024) { let r = (|| { let d = match q.get("uri").and_then(J::as_str) { Some(u) => fetch(u, dir)?, None => rd.view(idx(q, "bufferView").ok_or("no data")?)?.0.to_vec() }; decode(&d, &mut pixels) })(); doc.pics.push(match r { Ok(p) => Some(p), Err(e) => { note(&mut doc.notes, &format!("image {}: {e}", doc.pics.len())); None } }); }
    let tex = |t: Option<&J>| -> Option<usize> { let t = t?; let s = idx(arr(&j, "textures").get(idx(t, "index")?)?, "source")?; (s < doc.pics.len()).then_some(s) };
    let mut notes = std::mem::take(&mut doc.notes);
    for q in arr(&j, "materials") {
        let pbr = q.get("pbrMetallicRoughness").unwrap_or(&J::Null); let (mut rough, mut metal) = (num(pbr, "roughnessFactor", 1.0).clamp(0.0, 1.0), num(pbr, "metallicFactor", 1.0).clamp(0.0, 1.0));
        // One value stands in for the roughness picture: its average is far closer than ignoring it.
        if let Some(p) = tex(pbr.get("metallicRoughnessTexture")).and_then(|i| doc.pics[i].as_ref()) { let n = (p.px.len() / 4).max(1) as f64; let s = p.px.chunks_exact(4).fold((0u64, 0u64), |a, c| (a.0 + c[1] as u64, a.1 + c[2] as u64)); rough *= (s.0 as f64 / n / 255.0) as f32; metal *= (s.1 as f64 / n / 255.0) as f32; note(&mut notes, "roughness and metal pictures are averaged"); }
        if q.get("normalTexture").is_some() { note(&mut notes, "normal maps are ignored"); } if q.get("occlusionTexture").is_some() { note(&mut notes, "occlusion maps are ignored"); }
        let ex = |n: &str| q.get("extensions").and_then(|e| e.get(n)); let mut emit = shown(Vec3::from(nums(q, "emissiveFactor", [0.0; 3])).extend(1.0)).truncate() * ex("KHR_materials_emissive_strength").map_or(1.0, |e| num(e, "emissiveStrength", 1.0).clamp(0.0, 100.0)); if q.get("emissiveTexture").is_some() { note(&mut notes, "glow maps are ignored"); emit = Vec3::ZERO; }
        let mode = text(q, "alphaMode"); let mut color = shown(nums(pbr, "baseColorFactor", [1.0; 4]).into()); if mode != "BLEND" && mode != "MASK" { color.w = 1.0; }
        doc.mats.push(GMat { name: text(q, "name"), color, rough, metal, emit, pic: tex(pbr.get("baseColorTexture")), cut: match mode.as_str() { "MASK" => Some(num(q, "alphaCutoff", 0.5)), "BLEND" => None, _ => Some(-1.0) }, flat: ex("KHR_materials_unlit").is_some(), blend: mode == "BLEND", two: q.get("doubleSided").and_then(J::as_bool).unwrap_or(false) });
    }
    for q in arr(&j, "meshes") { let v: R<Vec<GPrim>> = arr(q, "primitives").iter().map(|p| rd.prim(p, &mut notes)).collect(); let n = text(q, "name"); doc.meshes.push((n.clone(), v.map_err(|e| format!("mesh {} '{n}': {e}", doc.meshes.len()))?)); }
    let all = arr(&j, "nodes"); if all.len() > 200_000 { return Err("too many objects".into()); } let count = all.len(); let mut parent = vec![false; count];
    for q in all {
        // Every object may hang in one place only, which also rules out loops below the roots.
        let kids: Vec<usize> = arr(q, "children").iter().filter_map(|k| k.as_u64().map(|k| k as usize)).filter(|k| *k < count && !std::mem::replace(&mut parent[*k], true)).collect(); let r = Quat::from_array(nums(q, "rotation", [0.0, 0.0, 0.0, 1.0]));
        let fixed = (arr(q, "matrix").len() == 16).then(|| Mat4::from_cols_array(&nums(q, "matrix", Mat4::IDENTITY.to_cols_array()))); let trs = (Vec3::from(nums(q, "scale", [1.0; 3])), if r.length_squared() > 1e-8 { r.normalize() } else { Quat::IDENTITY }, Vec3::from(nums(q, "translation", [0.0; 3])));
        doc.nodes.push(GNode { name: text(q, "name"), kids, trs, fixed, mesh: idx(q, "mesh").filter(|m| *m < doc.meshes.len()), skin: idx(q, "skin") });
    }
    let scene = arr(&j, "scenes").get(idx(&j, "scene").unwrap_or(0)); let mut seen = vec![false; count]; doc.roots = match scene { Some(s) => arr(s, "nodes").iter().filter_map(|k| k.as_u64().map(|k| k as usize)).filter(|k| *k < count && !parent[*k] && !std::mem::replace(&mut seen[*k], true)).collect(), None => (0..count).filter(|i| !parent[*i]).collect() };
    for q in arr(&j, "skins") { let joints: Vec<usize> = arr(q, "joints").iter().map(|k| k.as_u64().map_or(usize::MAX, |k| k as usize)).collect(); if joints.iter().any(|k| *k >= count) { return Err("a skeleton with a missing bone".into()); }
        let back = match idx(q, "inverseBindMatrices") { Some(i) => rd.floats(i, 16)?.chunks_exact(16).map(Mat4::from_cols_slice).collect(), None => vec![Mat4::IDENTITY; joints.len()] }; if back.len() < joints.len() { return Err("a damaged skeleton".into()); } doc.skins.push(Skin { joints, back }); }
    for q in arr(&j, "animations") {
        let mut c = Clip { name: text(q, "name"), tracks: vec![], end: 0.0 }; let who = c.name.clone(); let bad = |e: String| format!("animation '{who}': {e}");
        for h in arr(q, "channels") {
            let t = h.get("target").unwrap_or(&J::Null); let Some(node) = idx(t, "node").filter(|n| *n < count) else { continue }; let what = match text(t, "path").as_str() { "translation" => Path3::Move, "rotation" => Path3::Turn, "scale" => Path3::Grow, _ => { note(&mut notes, "morph targets are ignored"); continue; } };
            let s = arr(q, "samplers").get(idx(h, "sampler").unwrap_or(usize::MAX)).ok_or_else(|| bad("missing curve".into()))?; let ease = match text(s, "interpolation").as_str() { "STEP" => Ease::Step, "CUBICSPLINE" => Ease::Cubic, _ => Ease::Line }; let w = if what == Path3::Turn { 4 } else { 3 };
            let (t, v) = (rd.floats(idx(s, "input").unwrap_or(usize::MAX), 1).map_err(&bad)?, rd.floats(idx(s, "output").unwrap_or(usize::MAX), w).map_err(&bad)?); if t.is_empty() { continue; } if v.len() < t.len() * w * if ease == Ease::Cubic { 3 } else { 1 } { return Err(bad("too few values".into())); } if t.windows(2).any(|w| w[1] < w[0]) { return Err(bad("times run backwards".into())); }
            c.end = c.end.max(t[t.len() - 1]); c.tracks.push(Track { node, what, ease, t, v });
        }
        doc.clips.push(c);
    }
    doc.notes = notes; Ok(doc)
}
fn fetch(uri: &str, dir: &Path) -> R<Vec<u8>> { if let Some(r) = uri.strip_prefix("data:") { let (h, d) = r.split_once(',').ok_or("damaged embedded data")?; if !h.ends_with(";base64") { return Err("unknown kind of embedded data".into()); } base64(d) } else { beside(dir, uri) } }
fn decode(b: &[u8], total: &mut usize) -> R<Pic> {
    let mut r = ::image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().map_err(|e| e.to_string())?; let mut l = ::image::Limits::default(); l.max_image_width = Some(16384); l.max_image_height = Some(16384); l.max_alloc = Some(1 << 30); r.limits(l);
    let i = r.decode().map_err(|e| e.to_string())?; *total += i.width() as usize * i.height() as usize; if *total > MAX_PIXELS { return Err("the pictures are too big".into()); } let i = i.to_rgba8(); Ok(Pic { w: i.width(), h: i.height(), px: i.into_raw() })
}

// ---------- posing ----------
impl Track {
    fn at(&self, t: f32) -> Vec4 {
        let w = if self.what == Path3::Turn { 4 } else { 3 }; let get = |i: usize| { let mut o = [0.0; 4]; o[..w].copy_from_slice(&self.v[i * w..i * w + w]); Vec4::from(o) }; let n = self.t.len(); let cubic = self.ease == Ease::Cubic; let key = |i: usize| if cubic { get(i * 3 + 1) } else { get(i) };
        if t <= self.t[0] { return key(0); } if t >= self.t[n - 1] { return key(n - 1); } let i = self.t.partition_point(|x| *x <= t).clamp(1, n - 1) - 1; let d = (self.t[i + 1] - self.t[i]).max(1e-9); let u = ((t - self.t[i]) / d).clamp(0.0, 1.0); let (a, b) = (key(i), key(i + 1));
        match self.ease { Ease::Step => a, Ease::Cubic => { let (u2, u3) = (u * u, u * u * u); a * (2.0 * u3 - 3.0 * u2 + 1.0) + get(i * 3 + 2) * d * (u3 - 2.0 * u2 + u) + b * (3.0 * u2 - 2.0 * u3) + get(i * 3 + 3) * d * (u3 - u2) } Ease::Line if w == 4 => { let q = |v: Vec4| { let q = Quat::from_vec4(v); if q.length_squared() > 1e-8 { q.normalize() } else { Quat::IDENTITY } }; Vec4::from(q(a).slerp(q(b), u)) } Ease::Line => a.lerp(b, u) }
    }
}
impl Doc {
    /// Place of every object in the model at a moment of an animation. Objects outside the scene get none.
    fn pose(&self, clip: Option<usize>, t: f32) -> Vec<Option<Mat4>> {
        let mut trs: Vec<Trs> = self.nodes.iter().map(|n| n.trs).collect(); let mut moved = vec![false; trs.len()];
        for k in clip.and_then(|c| self.clips.get(c)).iter().flat_map(|c| &c.tracks) { let v = k.at(t); if !v.is_finite() { continue; } moved[k.node] = true; let q = &mut trs[k.node]; match k.what { Path3::Move => q.2 = v.truncate(), Path3::Grow => q.0 = v.truncate(), Path3::Turn => if v.length_squared() > 1e-8 { q.1 = Quat::from_vec4(v.normalize()); } } }
        let mut out = vec![None; trs.len()]; let mut todo: Vec<(usize, Mat4)> = self.roots.iter().map(|r| (*r, Mat4::IDENTITY)).collect();
        while let Some((i, up)) = todo.pop() { if out[i].is_some() { continue; } let n = &self.nodes[i]; let l = match n.fixed { Some(m) if !moved[i] => m, _ => Mat4::from_scale_rotation_translation(trs[i].0, trs[i].1, trs[i].2) }; let m = up * l; out[i] = Some(m); todo.extend(n.kids.iter().map(|k| (*k, m))); }
        out
    }
    /// Skinned copy of a part, already in the model's space.
    fn bend(&self, p: &GPrim, s: &Skin, pose: &[Option<Mat4>]) -> Mesh {
        let j: Vec<Mat4> = s.joints.iter().zip(&s.back).map(|(n, b)| pose[*n].unwrap_or(Mat4::IDENTITY) * *b).collect(); let mut m = (*p.mesh).clone();
        for ((q, ji), w) in m.pts.iter_mut().zip(&p.joints).zip(&p.weights) { let mut k = Mat4::ZERO; for c in 0..4 { if w[c] > 0.0 && let Some(x) = j.get(ji[c] as usize) { k += *x * w[c]; } } if k.is_finite() { q.p = k.transform_point3(q.p); let a = Mat3::from_mat4(k); q.n = Mat3::from_cols(a.y_axis.cross(a.z_axis), a.z_axis.cross(a.x_axis), a.x_axis.cross(a.y_axis)).mul_vec3(q.n).normalize_or(q.n); } }
        m
    }
    /// Every part with its skeleton, if it follows one, and the places to draw it. Parts drawn many times share one entry.
    fn places(&self, pose: &[Option<Mat4>], want: impl Fn(&str) -> bool) -> Vec<(&GPrim, Option<&Skin>, Vec<Mat4>)> {
        let mut out = vec![]; let mut at: std::collections::HashMap<(usize, usize), usize> = Default::default();
        for (n, m) in self.nodes.iter().zip(pose) { let (Some(m), Some(k)) = (m, n.mesh) else { continue }; if !want(&n.name) { continue; }
            for (i, p) in self.meshes[k].1.iter().enumerate() { let skin = n.skin.and_then(|s| self.skins.get(s)).filter(|_| !p.joints.is_empty()); if skin.is_some() { out.push((p, skin, vec![Mat4::IDENTITY])); } else { let e = *at.entry((k, i)).or_insert_with(|| { out.push((p, None, vec![])); out.len() - 1 }); if m.is_finite() { out[e].2.push(*m); } } } }
        out
    }
    fn parts(&self, pose: &[Option<Mat4>], want: impl Fn(&str) -> bool) -> Vec<(&GPrim, Option<Mesh>, Vec<Mat4>)> { self.places(pose, want).into_iter().map(|(p, s, m)| (p, s.map(|s| self.bend(p, s, pose)), m)).collect() }
    /// Turn that centres the model at rest and makes its longest side 2.
    fn fit(&self) -> Mat4 {
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN); for (p, bent, at) in self.parts(&self.pose(None, 0.0), |_| true) { let (a, b) = bent.as_ref().unwrap_or(&p.mesh).bounds(); for m in at { for i in 0..8 { let q = m.transform_point3(Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z })); if q.is_finite() { lo = lo.min(q); hi = hi.max(q); } } } }
        if lo.x > hi.x { return Mat4::IDENTITY; } let k = 2.0 / (hi - lo).max_element().max(1e-9); Mat4::from_scale(Vec3::splat(k)) * Mat4::from_translation(-(lo + hi) * 0.5)
    }
}

// ---------- loading for operators ----------
type Loaded = Result<Arc<Doc>, String>;
/// Several operators often read the same file: they share one copy while anyone uses it.
static SHARED: Mutex<Vec<(PathBuf, std::time::SystemTime, Weak<Doc>)>> = Mutex::new(vec![]);
fn load(f: &Path) -> Loaded {
    let when = std::fs::metadata(f).and_then(|m| m.modified()).map_err(|e| e.to_string())?; if let Ok(s) = SHARED.lock() && let Some(d) = s.iter().find(|x| x.0 == f && x.1 == when).and_then(|x| x.2.upgrade()) { return Ok(d); }
    let d = Arc::new(parse(&slurp(f)?, f.parent().unwrap_or(Path::new(".")))?); if let Ok(mut s) = SHARED.lock() { s.retain(|x| x.0 != f && x.2.strong_count() > 0); s.push((f.into(), when, Arc::downgrade(&d))); } Ok(d)
}
#[derive(Default)] struct Src { key: (PathBuf, u64), rx: Option<mpsc::Receiver<Loaded>>, doc: Option<Loaded>, fit: Option<Mat4>, mats: Vec<Arc<Material>>, plain: Option<Arc<Material>>, pics: Vec<Option<Arc<Tex>>>, bent: (u64, Vec<Arc<Mesh>>), clock: f64, at: u64, pose: Vec<Option<Mat4>> }
impl Src {
    fn doc(&mut self, cx: &mut Cx) -> Loaded {
        let p = cx.s("file"); if p.trim().is_empty() { return Err("choose a glTF or GLB file".into()); } let key = (cx.e.file(&p), cx.v("reload").num().to_bits());
        if self.key != key { *self = Src { key: key.clone(), ..Default::default() }; let (tx, rx) = mpsc::channel(); self.rx = Some(rx); std::thread::spawn(move || { let _ = tx.send(load(&key.0)); }); }
        if let Some(rx) = &self.rx { let r = if cx.e.offline { rx.recv().map_err(|_| mpsc::TryRecvError::Disconnected) } else { rx.try_recv() }; match r { Ok(d) => { self.doc = Some(d); self.rx = None; } Err(mpsc::TryRecvError::Empty) => return Err("loading".into()), Err(_) => { self.doc = Some(Err("the file could not be read".into())); self.rx = None; } } }
        self.doc.clone().unwrap_or_else(|| Err("loading".into())).map_err(|e| format!("{p}: {e}"))
    }
    /// Pictures go to the graphics card once, the first time a material needs them.
    fn pic(&mut self, cx: &mut Cx, d: &Doc, i: usize, cut: Option<f32>) -> Option<Arc<Tex>> {
        let slot = i * 2 + cut.is_some_and(|c| c >= 0.0) as usize; if self.pics.len() < d.pics.len() * 2 { self.pics.resize(d.pics.len() * 2, None); } if let Some(t) = &self.pics[slot] { return Some(t.clone()); }
        let p = d.pics.get(i)?.as_ref()?; let lim = cx.e.gpu.limit(); if p.w > lim || p.h > lim { return None; } let t = Arc::new(cx.e.gpu.texture(p.w, p.h, wgpu::TextureFormat::Rgba8Unorm));
        match cut { None => cx.e.gpu.upload(&t, &p.px), Some(c) => { let mut px = p.px.clone(); for a in px.iter_mut().skip(3).step_by(4) { *a = if *a as f32 / 255.0 >= c { 255 } else { 0 }; } cx.e.gpu.upload(&t, &px); } } self.pics[slot] = Some(t.clone()); Some(t)
    }
    fn mats(&mut self, cx: &mut Cx, d: &Doc) { if self.plain.is_some() { return; } self.plain = Some(Arc::new(Material { kind: MatKind::Pbr, rough: 0.8, ..Default::default() })); for i in 0..d.mats.len() { let map = d.mats[i].pic.and_then(|p| self.pic(cx, d, p, d.mats[i].cut)); self.mats.push(Arc::new(material(&d.mats[i], map))); } }
}
fn material(m: &GMat, map: Option<Arc<Tex>>) -> Material { Material { kind: if m.flat { MatKind::Flat } else { MatKind::Pbr }, color: if m.blend { m.color.min(Vec4::new(f32::MAX, f32::MAX, f32::MAX, 0.999)) } else { m.color }, rough: m.rough, metal: m.metal, emit: m.emit, map, two_sided: m.two, ..Default::default() } }
fn said(cx: &mut Cx, d: &Doc) { let mut s = format!("{} objects, {} meshes, {} materials, {} images, {} animations", d.nodes.len(), d.meshes.len(), d.mats.len(), d.pics.len(), d.clips.len()); for n in &d.notes { s += "\n"; s += n; } cx.info(s); }
fn with<T>(cx: &mut Cx, f: impl FnOnce(&mut Cx, &mut Src, &Arc<Doc>) -> R<T>) -> R<T> { let mut st: Box<Src> = cx.take(); let r = st.doc(cx).and_then(|d| { said(cx, &d); f(cx, &mut st, &d) }); cx.put(st); r }

fn geometry_file(cx: &mut Cx) -> Res {
    with(cx, |cx, st, d| {
        st.mats(cx, d); let clip = cx.i("clip"); let clip = (clip > 0).then(|| clip as usize - 1); let clip = clip.filter(|_| !d.clips.is_empty()); if let Some(c) = clip && c >= d.clips.len() { return Err(format!("the file has {} animations", d.clips.len())); }
        let end = clip.map_or(0.0, |c| d.clips[c].end) as f64; if st.at != cx.e.abs_frame { if st.at != 0 && cx.b("play") { st.clock += cx.e.dt as f64 * cx.f("speed") as f64; } st.at = cx.e.abs_frame.max(1); }
        let t = match cx.m("clock") { "timeline" => cx.e.seconds() * cx.f("speed") as f64, "position" => cx.f("position") as f64, _ => st.clock }; let t = if cx.b("loop") && end > 0.0 && cx.m("clock") != "position" { t.rem_euclid(end) } else { t.clamp(0.0, end) } as f32;
        let key = crate::gpu::hash((t.to_bits(), clip)); if st.bent.0 != key { st.pose = d.pose(clip, t); st.bent = (key, d.parts(&st.pose, |_| true).into_iter().filter_map(|p| p.1.map(Arc::new)).collect()); }
        if st.fit.is_none() { st.fit = Some(d.fit()); } Ok(Out::None)
    })
}
pub(super) fn draw(e: &mut Engine, id: NodeId, m: Option<Mat4>, out: &mut Vec<Obj>) {
    e.cook(id); let w = m.unwrap_or_else(|| world_matrix(e, id)); let fit = e.pnum(id, "fit") > 0.5; let over = linked(e, id, "material").map(|_| super::super::comp::material_of(e, id));
    let Some(st) = e.rt.get(&id).and_then(|r| r.state.as_ref()).and_then(|s| s.downcast_ref::<Src>()) else { return }; let Some(Ok(d)) = &st.doc else { return }; let w = w * st.fit.filter(|_| fit).unwrap_or(Mat4::IDENTITY); let mut bent = st.bent.1.iter(); let mut room = MAX_INST;
    for (p, b, at) in d.places(&st.pose, |_| true) { let mesh = if b.is_some() { let Some(m) = bent.next() else { continue }; m.clone() } else { p.mesh.clone() }; let mat = over.clone().or_else(|| p.mat.and_then(|i| st.mats.get(i)).cloned()).or_else(|| st.plain.clone()).unwrap_or_default(); let inst: Vec<Inst> = at.iter().take(room).map(|m| Inst { m: (w * *m).to_cols_array_2d(), c: [1.0; 4] }).collect(); room -= inst.len(); if !inst.is_empty() { out.push(Obj { mesh, mat, inst, cloud: None }); } }
}
/// Whether a name fits a space separated list of `*` and `?` patterns.
pub(super) fn glob(pats: &str, name: &str) -> bool { pats.split_whitespace().any(|p| { let (p, n): (Vec<char>, Vec<char>) = (p.chars().collect(), name.replace(' ', "_").chars().collect()); let (mut i, mut j, mut star) = (0, 0, None); while j < n.len() { if i < p.len() && (p[i] == '?' || p[i] == n[j]) && p[i] != '*' { i += 1; j += 1; } else if i < p.len() && p[i] == '*' { star = Some((i, j)); i += 1; } else if let Some((a, b)) = star { i = a + 1; j = b + 1; star = Some((a, b + 1)); } else { return false; } } p[i..].iter().all(|c| *c == '*') }) }
fn gltf_mesh(cx: &mut Cx) -> Res {
    with(cx, |cx, st, d| {
        let clip = cx.i("clip"); let pose = d.pose((clip > 0).then(|| clip as usize - 1), cx.f("position")); let pats = cx.s("part"); if st.fit.is_none() { st.fit = Some(d.fit()); } let fit = if cx.b("fit") { st.fit.unwrap() } else { Mat4::IDENTITY }; let mut out = Mesh::default();
        for (p, bent, at) in d.parts(&pose, |n| pats.trim().is_empty() || glob(&pats, n)) { let c = if cx.b("colors") { p.mat.and_then(|m| d.mats.get(m)).map_or(Vec4::ONE, |m| m.color) } else { Vec4::ONE }; for m in at { if out.pts.len() + p.mesh.pts.len() > 5_000_000 { return Err("limited to 5 million points".into()); } let mut x = bent.clone().unwrap_or_else(|| (*p.mesh).clone()); let m = fit * m; if m.determinant().abs() > 1e-20 { x.transform(m); if m.determinant() < 0.0 { for p in x.prims.iter_mut().filter(|p| p.closed) { p.v.reverse(); } } } else { for q in x.pts.iter_mut() { q.p = m.transform_point3(q.p); } } for q in x.pts.iter_mut() { q.c *= c; } out.append(&x); } }
        if out.pts.is_empty() { return Err(if pats.trim().is_empty() { "the file has nothing to draw".into() } else { format!("no part is called '{pats}'") }); } Ok(Out::Mesh(Arc::new(out)))
    })
}
fn gltf_image(cx: &mut Cx) -> Res { with(cx, |cx, st, d| { let i = cx.i("index").max(0) as usize; if i >= d.pics.len() { return Err(format!("the file has {} images", d.pics.len())); } st.pic(cx, d, i, None).map(Out::Image).ok_or_else(|| "this image could not be read".into()) }) }
fn gltf_material(cx: &mut Cx) -> Res { with(cx, |cx, st, d| { st.mats(cx, d); let i = cx.i("index").max(0) as usize; st.mats.get(i).cloned().map(Out::Material).ok_or_else(|| format!("the file has {} materials", d.mats.len())) }) }
fn gltf_data(cx: &mut Cx) -> Res {
    with(cx, |cx, _, d| {
        let f = |x: f32| crate::graph::fmt_num(x as f64); let v3 = |v: Vec3| [f(v.x), f(v.y), f(v.z)]; let row = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let rows = match cx.m("show") {
            "meshes" => std::iter::once(row(&["index", "name", "parts", "points", "faces"])).chain(d.meshes.iter().enumerate().map(|(i, m)| vec![i.to_string(), m.0.clone(), m.1.len().to_string(), m.1.iter().map(|p| p.mesh.pts.len()).sum::<usize>().to_string(), m.1.iter().map(|p| p.mesh.prims.len()).sum::<usize>().to_string()])).collect(),
            "materials" => std::iter::once(row(&["index", "name", "r", "g", "b", "a", "roughness", "metalness", "image"])).chain(d.mats.iter().enumerate().map(|(i, m)| { let mut v = vec![i.to_string(), m.name.clone()]; v.extend(m.color.to_array().map(f)); v.extend([f(m.rough), f(m.metal), m.pic.map_or(String::new(), |p| p.to_string())]); v })).collect(),
            "images" => std::iter::once(row(&["index", "width", "height"])).chain(d.pics.iter().enumerate().map(|(i, p)| { let (w, h) = p.as_ref().map_or((0, 0), |p| (p.w, p.h)); vec![i.to_string(), w.to_string(), h.to_string()] })).collect(),
            "animations" => std::iter::once(row(&["index", "name", "seconds", "curves"])).chain(d.clips.iter().enumerate().map(|(i, c)| vec![(i + 1).to_string(), c.name.clone(), f(c.end), c.tracks.len().to_string()])).collect(),
            _ => { let clip = cx.i("clip"); let pose = d.pose((clip > 0).then(|| clip as usize - 1), cx.f("position")); let mut up = vec![None; d.nodes.len()]; for (i, n) in d.nodes.iter().enumerate() { for k in &n.kids { up[*k] = Some(i); } }
                std::iter::once(row(&["index", "name", "parent", "mesh", "tx", "ty", "tz", "rx", "ry", "rz", "sx", "sy", "sz"])).chain(d.nodes.iter().enumerate().map(|(i, n)| { let (s, r, t) = super::parts(pose[i].unwrap_or(Mat4::IDENTITY)); let mut v = vec![i.to_string(), n.name.clone(), up[i].map_or(String::new(), |p| p.to_string()), n.mesh.map_or(String::new(), |m| m.to_string())]; v.extend(v3(t)); v.extend(degrees(r).map(f)); v.extend(v3(s)); v })).collect() }
        };
        Ok(Out::Data(Arc::new(Table::from_rows(rows))))
    })
}

// ---------- writing ----------
#[derive(Default)] struct Pack { bin: Vec<u8>, views: Vec<J>, accs: Vec<J> }
impl Pack {
    fn view(&mut self, b: &[u8], target: Option<u32>) -> usize { while self.bin.len() % 4 != 0 { self.bin.push(0); } let mut v = json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": b.len()}); if let Some(t) = target { v["target"] = json!(t); } self.bin.extend_from_slice(b); self.views.push(v); self.views.len() - 1 }
    fn floats(&mut self, v: &[f32], wide: usize, limits: bool) -> usize {
        let i = self.view(bytemuck::cast_slice(v), Some(34962)); let mut a = json!({"bufferView": i, "componentType": 5126, "count": v.len() / wide, "type": (["", "SCALAR", "VEC2", "VEC3", "VEC4"][wide])});
        if limits { let (mut lo, mut hi) = (vec![f32::MAX; wide], vec![f32::MIN; wide]); for c in v.chunks_exact(wide) { for k in 0..wide { lo[k] = lo[k].min(c[k]); hi[k] = hi[k].max(c[k]); } } a["min"] = json!(lo); a["max"] = json!(hi); } self.accs.push(a); self.accs.len() - 1
    }
    fn index(&mut self, v: &[u32]) -> usize { let i = self.view(bytemuck::cast_slice(v), Some(34963)); self.accs.push(json!({"bufferView": i, "componentType": 5125, "count": v.len(), "type": "SCALAR"})); self.accs.len() - 1 }
}
/// Pixels of the pictures used by materials, read back beforehand so writing can happen on another thread.
type Shots = Vec<(Arc<Tex>, Vec<u8>)>;
/// Objects as a glTF file: `.glb` in one binary piece, or `.gltf` text with everything embedded.
fn write(objs: &[Obj], shots: &Shots, binary: bool) -> R<Vec<u8>> {
    let mut k = Pack::default(); let (mut meshes, mut mats, mut nodes, mut images) = (vec![], vec![], vec![], vec![]); let mut unlit = false;
    for (t, px) in shots { let mut b = vec![]; ::image::write_buffer_with_format(&mut std::io::Cursor::new(&mut b), px, t.w, t.h, ::image::ExtendedColorType::Rgba8, ::image::ImageFormat::Png).map_err(|e| e.to_string())?; let v = k.view(&b, None); images.push(json!({"bufferView": v, "mimeType": "image/png"})); }
    let mut shapes: Vec<(*const Mesh, Vec<J>)> = vec![]; let mut looks: Vec<(*const Material, [u32; 4], usize)> = vec![]; let mut pairs: Vec<(usize, usize, usize)> = vec![];
    for o in objs {
        let s = match shapes.iter().position(|x| x.0 == Arc::as_ptr(&o.mesh)) { Some(i) => i, None => { shapes.push((Arc::as_ptr(&o.mesh), shape(&mut k, &o.mesh))); shapes.len() - 1 } }; if shapes[s].1.is_empty() { continue; }
        for i in &o.inst {
            if i.m.iter().flatten().any(|x| !x.is_finite()) { continue; } if nodes.len() >= MAX_INST { return Err(format!("limited to {MAX_INST} objects")); } let c = i.c.map(f32::to_bits);
            let l = match looks.iter().rev().take(4096).find(|x| x.0 == Arc::as_ptr(&o.mat) && x.1 == c) { Some(x) => x.2, None => { let m = &o.mat; let col = m.color * Vec4::from(i.c); let mut p = json!({"baseColorFactor": stored(col), "metallicFactor": if m.kind == MatKind::Pbr { m.metal.clamp(0.0, 1.0) } else { 0.0 }, "roughnessFactor": if m.kind == MatKind::Pbr { m.rough.clamp(0.0, 1.0) } else { (2.0 / (m.shininess.max(1.0) + 2.0)).powf(0.25) }});
                if let Some(t) = m.map.as_ref().and_then(|t| shots.iter().position(|s| Arc::ptr_eq(&s.0, t))) { p["baseColorTexture"] = json!({"index": t}); } let e = stored(m.emit.extend(1.0)); let mut j = json!({"pbrMetallicRoughness": p, "emissiveFactor": [e[0], e[1], e[2]], "doubleSided": m.two_sided}); if col.w < 1.0 { j["alphaMode"] = json!("BLEND"); } if matches!(m.kind, MatKind::Flat | MatKind::Wire) { j["extensions"] = json!({"KHR_materials_unlit": {}}); unlit = true; } mats.push(j); looks.push((Arc::as_ptr(&o.mat), c, mats.len() - 1)); mats.len() - 1 } };
            let g = match pairs.iter().rev().take(4096).find(|p| p.0 == s && p.1 == l) { Some(p) => p.2, None => { let v: Vec<J> = shapes[s].1.iter().map(|p| { let mut p = p.clone(); p["material"] = json!(l); p }).collect(); meshes.push(json!({"primitives": v})); pairs.push((s, l, meshes.len() - 1)); meshes.len() - 1 } };
            nodes.push(json!({"mesh": g, "matrix": i.m.iter().flatten().collect::<Vec<_>>()}));
        }
    }
    if nodes.is_empty() { return Err("there is nothing to save".into()); }
    let mut j = json!({"asset": {"version": "2.0", "generator": "LoomenDesigner"}, "scene": 0, "scenes": [{"nodes": (0..nodes.len()).collect::<Vec<_>>()}], "nodes": nodes, "meshes": meshes, "materials": mats, "accessors": k.accs, "bufferViews": k.views, "buffers": [{"byteLength": k.bin.len()}]});
    if !images.is_empty() { j["textures"] = (0..images.len()).map(|i| json!({"source": i})).collect(); j["images"] = J::Array(images); } if unlit { j["extensionsUsed"] = json!(["KHR_materials_unlit"]); }
    if !binary { j["buffers"][0]["uri"] = json!(format!("data:application/octet-stream;base64,{}", to_base64(&k.bin))); return serde_json::to_vec(&j).map_err(|e| e.to_string()); }
    let mut t = serde_json::to_vec(&j).map_err(|e| e.to_string())?; while t.len() % 4 != 0 { t.push(b' '); } while k.bin.len() % 4 != 0 { k.bin.push(0); } let total = 28 + t.len() + k.bin.len(); if total > u32::MAX as usize { return Err("the model is too big for one file".into()); }
    let mut o = Vec::with_capacity(total); o.extend(b"glTF"); for (n, tag, d) in [(t.len(), 0x4E4F534Au32, &t), (k.bin.len(), 0x004E4942, &k.bin)] { if tag == 0x4E4F534A { o.extend(2u32.to_le_bytes()); o.extend((total as u32).to_le_bytes()); } o.extend((n as u32).to_le_bytes()); o.extend(tag.to_le_bytes()); o.extend_from_slice(d); } Ok(o)
}
/// Triangles, lines and loose points of a mesh, sharing one set of corners.
fn shape(k: &mut Pack, m: &Mesh) -> Vec<J> {
    if m.pts.is_empty() || m.prims.iter().any(|p| p.v.iter().any(|i| *i as usize >= m.pts.len())) { return vec![]; } let ok = |v: Vec3| if v.is_finite() { v } else { Vec3::ZERO }; let (mut tri, mut seg, mut used) = (vec![], vec![], vec![false; m.pts.len()]);
    for p in &m.prims { if p.closed && p.v.len() > 2 { crate::render::triangulate(m, p, &mut tri); } else if p.v.len() > 1 { seg.extend(p.v.windows(2).flat_map(|w| [w[0], w[1]])); } else { continue; } for i in &p.v { used[*i as usize] = true; } } let dots: Vec<u32> = (0..m.pts.len() as u32).filter(|i| !used[*i as usize]).collect();
    let flat = |f: &dyn Fn(&Point) -> Vec3| m.pts.iter().flat_map(|p| f(p).to_array()).collect::<Vec<f32>>(); let pos = k.floats(&flat(&|p| ok(p.p)), 3, true); let nrm = k.floats(&flat(&|p| ok(p.n).normalize_or(Vec3::Z)), 3, false); let uv: Vec<f32> = m.pts.iter().flat_map(|p| if p.uv.is_finite() { [p.uv.x, 1.0 - p.uv.y] } else { [0.0; 2] }).collect(); let uv = k.floats(&uv, 2, false);
    let mut at = json!({"POSITION": pos, "NORMAL": nrm, "TEXCOORD_0": uv}); if m.pts.iter().any(|p| p.c != Vec4::ONE) { let c: Vec<f32> = m.pts.iter().flat_map(|p| stored(if p.c.is_finite() { p.c } else { Vec4::ONE })).collect(); at["COLOR_0"] = json!(k.floats(&c, 4, false)); }
    [(tri, 4), (seg, 1), (dots, 0)].into_iter().filter(|x| !x.0.is_empty()).map(|(v, mode)| { let i = k.index(&v); json!({"attributes": at, "indices": i, "mode": mode}) }).collect()
}
#[derive(Default)] struct Save { last: Option<f64>, rx: Option<mpsc::Receiver<R<String>>>, res: Option<R<String>> }
fn gltf_export(cx: &mut Cx) -> Res {
    let mut st: Box<Save> = cx.take(); let go = cx.v("write").num(); let fire = st.last.is_some_and(|l| l != go) && st.rx.is_none(); st.last = Some(go);
    if fire { st.res = None; match export(cx) { Ok(rx) => st.rx = Some(rx), Err(e) => st.res = Some(Err(e)) } }
    if let Some(rx) = &st.rx { let r = if cx.e.offline { rx.recv().map_err(|_| mpsc::TryRecvError::Disconnected) } else { rx.try_recv() }; match r { Ok(r) => { st.res = Some(r); st.rx = None; } Err(mpsc::TryRecvError::Disconnected) => { st.res = Some(Err("saving failed".into())); st.rx = None; } _ => cx.info("saving".into()) } }
    let r = st.res.clone(); cx.put(st); match r { Some(Ok(s)) => { cx.info(s); Ok(Out::None) } Some(Err(e)) => Err(e), None => Ok(Out::None) }
}
fn export(cx: &mut Cx) -> R<mpsc::Receiver<R<String>>> {
    let p = cx.s("file"); let low = p.trim().to_lowercase(); if low.is_empty() { return Err("choose a file name ending in .glb or .gltf".into()); } if !low.ends_with(".glb") && !low.ends_with(".gltf") { return Err("the file name must end in .glb or .gltf".into()); }
    let (f, base, pat) = (cx.e.file(&p), cx.base(), cx.s("geometry")); let mut objs = vec![]; let mut seen = Default::default(); for g in cx.e.g.matches(base, &pat) { super::super::comp::collect(cx.e, g, None, &mut seen, &mut objs); } if objs.is_empty() { return Err(format!("nothing to save matches '{pat}'")); }
    let mut shots: Shots = vec![]; for o in &objs { if let Some(t) = &o.mat.map && !shots.iter().any(|s| Arc::ptr_eq(&s.0, t)) { let px = cx.e.gpu.read_rgba8(t)?; shots.push((t.clone(), px)); } }
    let (tx, rx) = mpsc::channel(); std::thread::spawn(move || { let r = write(&objs, &shots, low.ends_with(".glb")).and_then(|b| std::fs::write(&f, &b).map(|_| format!("saved {} ({} KB)", f.display(), b.len().div_ceil(1024))).map_err(|e| e.to_string())).map_err(|e| format!("{p}: {e}")); let _ = tx.send(r); }); Ok(rx)
}

pub fn register(v: &mut Vec<OpDef>) {
    let src = |d: OpDef| d.file("file", "File"); let pose = |d: OpDef| d.int("clip", "Animation (0 = none)", 0, 0, 20).f("position", "Seconds", 0.0, 0.0, 10.0);
    v.extend([
        named(src(def(C, "geometry_file", "3D", "Shows a whole glTF or GLB model with its objects, materials, images and animation, skeletons included.", geometry_file).always().object().page("File")).tog("fit", "Fit to view", true).pulse("reload", "Reload").page("Animation").int("clip", "Animation (0 = none)", 1, 0, 20).menu("clock", "Clock", "own timeline position").tog("play", "Play", true).tog("loop", "Loop", true).f("speed", "Speed", 1.0, 0.0, 4.0).f("position", "Position", 0.0, 0.0, 10.0).page("Render").op("material", "Material for all").tog("render", "Render", true), "3D file"),
        named(def(C, "gltf_export", "Output", "Saves geometry components as a GLB or glTF file for other 3D programs.", gltf_export).active().str("geometry", "Geometry", "geometry*").file("file", "File").pulse("write", "Save"), "3D file out"),
        named(pose(src(def(Family::Mesh, "gltf_mesh", "File", "The shapes of a glTF or GLB file as one mesh.", gltf_mesh)).tog("fit", "Fit to view", true).str("part", "Only parts named", "").tog("colors", "Material colors", true)).pulse("reload", "Reload"), "glTF mesh"),
        named(src(def(Family::Image, "gltf_image", "Source", "An image stored in a glTF or GLB file.", gltf_image)).int("index", "Which image", 0, 0, 20).pulse("reload", "Reload"), "glTF image"),
        named(src(def(Family::Material, "gltf_material", "Material", "A material stored in a glTF or GLB file.", gltf_material)).int("index", "Which material", 0, 0, 20).pulse("reload", "Reload"), "glTF material"),
        named(pose(src(def(Family::Data, "gltf_data", "File", "Lists what is inside a glTF or GLB file: objects and their places, meshes, materials, images or animations.", gltf_data)).menu("show", "List", "objects meshes materials images animations")).pulse("reload", "Reload"), "glTF contents"),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*; use crate::engine::Engine; use crate::graph::ROOT;
    fn bytes<T: bytemuck::Pod>(v: &[T]) -> Vec<u8> { bytemuck::cast_slice(v).to_vec() }
    fn glb(j: &J, bin: &[u8]) -> Vec<u8> { let mut t = j.to_string().into_bytes(); while t.len() % 4 != 0 { t.push(b' '); } let mut b = bin.to_vec(); while b.len() % 4 != 0 { b.push(0); } let mut o = b"glTF".to_vec(); for n in [2, 28 + t.len() + b.len(), t.len(), 0x4E4F534A] { o.extend((n as u32).to_le_bytes()); } o.extend(&t); o.extend((b.len() as u32).to_le_bytes()); o.extend(0x004E4942u32.to_le_bytes()); o.extend(&b); o }
    /// Two triangles sharing one mesh under a moving parent, a skinned one, a picture and an animation.
    fn sample() -> (J, Vec<u8>) {
        let mut b = vec![]; let mut views = vec![]; let mut add = |d: Vec<u8>| { while b.len() % 4 != 0 { b.push(0); } views.push(json!({"buffer": 0, "byteOffset": b.len(), "byteLength": d.len()})); b.extend(d); };
        add(bytes(&[0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])); add(bytes(&[0u16, 1, 2])); add(bytes(&[0u8, 0, 255, 0, 0, 255])); add(bytes(&[0f32, 2.0])); add(bytes(&[0f32, 0.0, 0.0, 4.0, 0.0, 0.0]));
        let mut png = vec![]; ::image::write_buffer_with_format(&mut std::io::Cursor::new(&mut png), &[255, 0, 0, 255, 0, 255, 0, 255], 2, 1, ::image::ExtendedColorType::Rgba8, ::image::ImageFormat::Png).unwrap(); add(png);
        add(vec![0; 12]); add(bytes(&[1f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0])); let s = 0.5f32.sqrt(); add(bytes(&[0f32, 0.0, 0.0, 1.0, 0.0, 0.0, s, s]));
        let acc = |v, c, n, t| json!({"bufferView": v, "componentType": c, "count": n, "type": t}); let mut uv = acc(2, 5121, 3, "VEC2"); uv["normalized"] = json!(true);
        (json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 3]}], "buffers": [{"byteLength": b.len()}], "bufferViews": views,
            "accessors": [acc(0, 5126, 3, "VEC3"), acc(1, 5123, 3, "SCALAR"), uv, acc(3, 5126, 2, "SCALAR"), acc(4, 5126, 2, "VEC3"), acc(6, 5121, 3, "VEC4"), acc(7, 5126, 3, "VEC4"), acc(8, 5126, 2, "VEC4")],
            "nodes": [{"name": "root", "children": [1, 2], "translation": [0, 10, 0]}, {"name": "left", "mesh": 0, "translation": [-3, 0, 0]}, {"name": "right", "mesh": 0, "scale": [2, 2, 2]}, {"name": "body", "mesh": 1, "skin": 0, "children": [4]}, {"name": "bone"}],
            "meshes": [{"name": "tri", "primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 2}, "indices": 1, "material": 0}]}, {"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 5, "WEIGHTS_0": 6}}]}], "skins": [{"joints": [4]}],
            "materials": [{"name": "paint", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 0.2, 0.0, 0.3], "metallicFactor": 0.25, "roughnessFactor": 0.5, "baseColorTexture": {"index": 0}}}], "textures": [{"source": 0}], "images": [{"bufferView": 5, "mimeType": "image/png"}],
            "animations": [{"name": "move", "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}, {"sampler": 1, "target": {"node": 4, "path": "rotation"}}], "samplers": [{"input": 3, "output": 4}, {"input": 3, "output": 7}]}]}), b)
    }
    fn read(j: &J, b: &[u8]) -> R<Doc> { parse(&glb(j, b), Path::new("/nonexistent")) }
    fn near(a: Vec3, b: Vec3) { assert!(a.distance(b) < 1e-4, "{a} is not {b}"); }

    #[test] fn reads_a_model() {
        let (j, b) = sample(); let d = read(&j, &b).unwrap(); assert!(d.notes.is_empty(), "{:?}", d.notes); assert_eq!((d.nodes.len(), d.meshes.len(), d.pics.len(), d.clips.len()), (5, 2, 1, 1));
        let m = &d.meshes[0].1[0].mesh; assert_eq!(m.prims[0].v, [0, 1, 2]); near(m.pts[1].p, Vec3::X); near(m.pts[1].n, Vec3::Z); assert_eq!(m.pts[1].uv, Vec2::new(1.0, 1.0)); assert_eq!(m.pts[2].uv, Vec2::new(0.0, 0.0));
        let q = &d.mats[0]; assert_eq!(q.color.w, 1.0, "opaque materials ignore their alpha"); assert!((q.color.y - 0.2f32.powf(1.0 / 2.2)).abs() < 1e-5); assert_eq!((q.rough, q.metal), (0.5, 0.25));
        let pose = d.pose(None, 0.0); let v = d.parts(&pose, |_| true); assert_eq!(v.len(), 2); assert_eq!(v[0].2.len(), 2, "one shape, two places"); near(v[0].2[0].transform_point3(Vec3::X), Vec3::new(-2.0, 10.0, 0.0)); near(v[0].2[1].transform_point3(Vec3::X), Vec3::new(2.0, 10.0, 0.0));
        let f = d.fit(); near(f.transform_point3(Vec3::new(-3.0, 0.0, 0.0)), Vec3::new(-2.5 / 6.0, -1.0, 0.0));
    }
    #[test] fn plays_animations_and_bends_skins() {
        let (j, b) = sample(); let d = read(&j, &b).unwrap(); assert_eq!(d.clips[0].end, 2.0); for (t, x) in [(-1.0, 0.0), (0.5, 1.0), (1.0, 2.0), (9.0, 4.0)] { near(d.pose(Some(0), t)[1].unwrap().w_axis.truncate(), Vec3::new(x, 10.0, 0.0)); }
        let v = d.parts(&d.pose(Some(0), 2.0), |_| true); let s = v[1].1.as_ref().expect("bent"); near(s.pts[1].p, Vec3::Y); near(s.pts[1].n, Vec3::Z); let v = d.parts(&d.pose(Some(0), 1.0), |_| true); let h = 0.5f32.sqrt(); near(v[1].1.as_ref().unwrap().pts[1].p, Vec3::new(h, h, 0.0));
        for (e, at) in [("STEP", 0.0), ("CUBICSPLINE", 2.0)] { let (mut j, mut b) = sample(); j["animations"][0]["samplers"][0]["interpolation"] = json!(e); if e == "CUBICSPLINE" { while b.len() % 4 != 0 { b.push(0); } let o = b.len(); b.extend(bytes(&[0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0])); j["buffers"][0]["byteLength"] = json!(b.len()); j["bufferViews"][4] = json!({"buffer": 0, "byteOffset": o, "byteLength": 72}); j["accessors"][4]["count"] = json!(6); } near(read(&j, &b).unwrap().pose(Some(0), 1.0)[1].unwrap().w_axis.truncate(), Vec3::new(at, 10.0, 0.0)); }
    }
    #[test] fn sparse_strips_and_plain_text_files() {
        let (mut j, mut b) = sample(); while b.len() % 4 != 0 { b.push(0); } let o = b.len(); b.extend(bytes(&[1u32])); b.extend(bytes(&[7f32, 0.0, 0.0])); j["buffers"][0]["byteLength"] = json!(b.len()); let v = j["bufferViews"].as_array_mut().unwrap(); v.push(json!({"buffer": 0, "byteOffset": o, "byteLength": 4})); v.push(json!({"buffer": 0, "byteOffset": o + 4, "byteLength": 12})); let n = v.len();
        j["accessors"][0]["sparse"] = json!({"count": 1, "indices": {"bufferView": n - 2, "componentType": 5125}, "values": {"bufferView": n - 1}}); near(read(&j, &b).unwrap().meshes[0].1[0].mesh.pts[1].p, Vec3::X * 7.0);
        let (mut j, b) = sample(); j["buffers"][0]["uri"] = json!(format!("data:application/octet-stream;base64,{}", to_base64(&b))); let d = parse(j.to_string().as_bytes(), Path::new("/")).unwrap(); near(d.meshes[0].1[0].mesh.pts[1].p, Vec3::X);
        let (mut j, b) = sample(); j["meshes"][0]["primitives"][0]["mode"] = json!(3); let d = read(&j, &b).unwrap(); assert!(!d.meshes[0].1[0].mesh.prims[0].closed); for n in 0..7 { for l in [0, 1, 2, 3, 4, 5, 6, 7] { let v: Vec<u8> = (0..n).collect(); assert_eq!(base64(&to_base64(&v)).unwrap(), v, "{l}"); } }
    }
    #[test] fn refuses_damaged_files_without_panicking() {
        let (j, b) = sample(); let whole = glb(&j, &b); let dir = Path::new("/nonexistent"); for n in 0..whole.len() { let _ = parse(&whole[..n], dir); } assert!(parse(&whole[..whole.len() - 40], dir).is_err());
        let mut x = 12345u32; for _ in 0..3000 { let mut w = whole.clone(); for _ in 0..3 { x ^= x << 13; x ^= x >> 17; x ^= x << 5; let i = x as usize % w.len(); w[i] = (x >> 24) as u8; } if let Ok(d) = parse(&w, dir) { for t in [0.0, 1.0] { let p = d.pose(Some(0), t); d.parts(&p, |_| true); } d.fit(); } }
        let bad = |f: &dyn Fn(&mut J), say: &str| { let (mut j, b) = sample(); f(&mut j); match read(&j, &b) { Err(e) => assert!(e.contains(say), "'{e}' does not mention '{say}'"), Ok(_) => panic!("accepted: {say}") } };
        bad(&|j| j["accessors"][0]["count"] = json!(4000000000u64), "big"); bad(&|j| j["accessors"][0]["count"] = json!(1000), "cut short"); bad(&|j| j["accessors"][0]["byteOffset"] = json!(u64::MAX), "cut short"); bad(&|j| j["bufferViews"][0]["byteOffset"] = json!(u64::MAX), "cut short"); bad(&|j| j["bufferViews"][0]["byteStride"] = json!(1), "overlapping");
        bad(&|j| j["accessors"][1]["bufferView"] = json!(5), "does not exist"); bad(&|j| j["accessors"][0]["type"] = json!("VEC2"), "expected 3"); bad(&|j| j["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]), "compressed"); bad(&|j| j["skins"][0]["joints"] = json!([99]), "missing bone"); bad(&|j| j["asset"]["version"] = json!("1.0"), "version 2"); bad(&|j| j["animations"][0]["samplers"][0]["output"] = json!(3), "expected 3");
        // Loops and shared children are cut, not followed; the same data used thousands of times hits the limit.
        let (mut j, b) = sample(); j["nodes"][1]["children"] = json!([0, 1, 2]); let d = read(&j, &b).unwrap(); assert_eq!(d.pose(None, 0.0).len(), 5); assert!(parse(b"hello", dir).is_err()); assert!(parse(b"", dir).is_err());
        let (mut j, b) = sample(); j["accessors"][0] = json!({"componentType": 5126, "count": 3000000, "type": "VEC3"}); j["meshes"][0]["primitives"][0]["attributes"].as_object_mut().unwrap().remove("TEXCOORD_0"); let p = j["meshes"][1]["primitives"][0].clone(); j["meshes"][1]["primitives"] = json!(vec![json!({"attributes": {"POSITION": p["attributes"]["POSITION"]}}); 50]); assert!(read(&j, &b).err().unwrap().contains("too big"));
    }
    #[test] fn outside_files_only_from_the_same_folder() {
        let dir = std::env::temp_dir().join(format!("petd-gltf-{}", std::process::id())); let sub = dir.join("model/parts"); std::fs::create_dir_all(&sub).unwrap(); let (mut j, b) = sample(); std::fs::write(sub.join("my data.bin"), &b).unwrap(); std::fs::write(dir.join("secret.bin"), &b).unwrap(); #[cfg(unix)] std::os::unix::fs::symlink(dir.join("secret.bin"), dir.join("model/link.bin")).unwrap();
        let mut go = |u: &str| { j["buffers"][0]["uri"] = json!(u); parse(j.to_string().as_bytes(), &dir.join("model")).map(|_| ()) }; assert_eq!(go("parts/my%20data.bin"), Ok(()));
        for u in ["../secret.bin", "%2e%2e/secret.bin", "parts/../../secret.bin", "/etc/passwd", "file:///etc/passwd", "http://127.0.0.1/x", "..\\\\secret.bin", "link.bin"] { let e = go(u).unwrap_err(); assert!(e.contains("refused"), "{u}: {e}"); } assert!(go("parts").is_err()); assert!(go("none.bin").is_err()); std::fs::remove_dir_all(&dir).unwrap();
    }

    fn engine() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")); e.offline = true; e }
    fn add(e: &mut Engine, p: NodeId, ty: &str, n: &str) -> NodeId { e.g.create(p, ty, Some(n), [0.0; 2]).unwrap() }
    fn set(e: &mut Engine, id: NodeId, n: &str, v: f64) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Num(v)), "no parameter {n}"); }
    fn txt(e: &mut Engine, id: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Str(v.into())), "no parameter {n}"); }
    #[test] fn operators_read_and_draw_a_file() {
        let mut e = engine(); let dir = std::env::temp_dir().join(format!("petd-gltf-op-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); let (j, b) = sample(); std::fs::write(dir.join("a.glb"), glb(&j, &b)).unwrap(); e.project_dir = dir.clone();
        let g = add(&mut e, ROOT, "geometry_file", "geometry_file1"); txt(&mut e, g, "file", "a.glb"); set(&mut e, g, "fit", 0.0); txt(&mut e, g, "clock", "position"); set(&mut e, g, "position", 1.0); set(&mut e, g, "tz", 5.0); e.step(0.01); e.output(g, 0); assert_eq!(e.error(g), None);
        let mut o = vec![]; super::super::super::comp::collect(&mut e, g, None, &mut Default::default(), &mut o); assert_eq!(o.len(), 2); assert!(o[0].mat.map.is_some()); near(Mat4::from_cols_array_2d(&o[0].inst[0].m).w_axis.truncate(), Vec3::new(2.0, 10.0, 5.0)); let k = e.rt[&g].cooks; assert!(k > 0);
        let m = add(&mut e, ROOT, "gltf_mesh", "m"); txt(&mut e, m, "file", "a.glb"); txt(&mut e, m, "part", "le*"); set(&mut e, m, "fit", 0.0); let Out::Mesh(x) = e.output(m, 0) else { panic!("{:?}", e.error(m)) }; assert_eq!(x.pts.len(), 3); near(x.pts[1].p, Vec3::new(-2.0, 10.0, 0.0));
        let i = add(&mut e, ROOT, "gltf_image", "i"); txt(&mut e, i, "file", "a.glb"); let Out::Image(t) = e.output(i, 0) else { panic!() }; assert_eq!(e.gpu.read(&t).unwrap()[1], [0.0, 1.0, 0.0, 1.0]); let q = add(&mut e, ROOT, "gltf_material", "q"); txt(&mut e, q, "file", "a.glb"); assert!(matches!(e.output(q, 0), Out::Material(_)));
        let d = add(&mut e, ROOT, "gltf_data", "d"); txt(&mut e, d, "file", "a.glb"); let t = e.table_of(d).unwrap(); assert_eq!(t.rows.len(), 6); assert_eq!(t.cell(2, 1), Some("left")); assert_eq!(t.cell(2, 5), Some("10")); set(&mut e, i, "index", 7.0); e.step(0.01); e.output(i, 0); assert!(e.error(i).unwrap().contains("1 images"));
        txt(&mut e, g, "file", "none.glb"); e.step(0.01); e.output(g, 0); assert!(e.error(g).unwrap().contains("none.glb"));
        // Drawn for real, seen by a camera.
        txt(&mut e, g, "file", "a.glb"); set(&mut e, g, "fit", 1.0); set(&mut e, g, "tz", 0.0); add(&mut e, ROOT, "camera", "camera1"); let r = add(&mut e, ROOT, "render", "render1"); set(&mut e, r, "resw", 64.0); set(&mut e, r, "resh", 64.0); e.step(0.01); let Out::Image(t) = e.output(r, 0) else { panic!() }; assert_eq!(e.error(r), None); assert!(e.gpu.read(&t).unwrap().iter().filter(|p| p[3] > 0.5).count() > 3); std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test] fn saves_what_it_can_read_back() {
        let mut e = engine(); let dir = std::env::temp_dir().join(format!("petd-gltf-out-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); e.project_dir = dir.clone(); let g = add(&mut e, ROOT, "geometry", "geometry1"); add(&mut e, g, "box", "b"); set(&mut e, g, "tx", 3.0); let t = add(&mut e, ROOT, "table", "at"); e.g.get_mut(t).unwrap().text = "ty\tr\n0\t1\n2\t0".into(); txt(&mut e, g, "instances", "at");
        let im = add(&mut e, ROOT, "constant_image", "pic"); for n in ["resw", "resh"] { set(&mut e, im, n, 4.0); } let m = add(&mut e, ROOT, "pbr", "mat"); txt(&mut e, m, "map", "pic"); set(&mut e, m, "rough", 0.3); txt(&mut e, g, "material", "mat");
        let o = add(&mut e, ROOT, "gltf_export", "out"); for name in ["x.glb", "x.gltf"] { txt(&mut e, o, "file", name); e.step(0.01); assert!(!dir.join(name).exists(), "nothing is saved without being asked"); e.pulse(o, "write"); e.step(0.01); assert_eq!(e.error(o), None);
            let d = parse(&std::fs::read(dir.join(name)).unwrap(), &dir).unwrap(); assert!(d.notes.is_empty(), "{:?}", d.notes); let v = d.parts(&d.pose(None, 0.0), |_| true); assert_eq!(v.iter().map(|p| p.2.len()).sum::<usize>(), 2); near(v[1].2[0].w_axis.truncate(), Vec3::new(3.0, 2.0, 0.0)); let m = &v[0].0.mesh; assert_eq!((m.pts.len(), m.prims.len()), (24, 12)); assert!((d.mats[0].rough - 0.3).abs() < 1e-5 && d.mats[0].pic == Some(0)); assert!((d.mats[0].color.x - 0.8).abs() < 1e-3 && d.mats[1].color.x < 1e-3, "copies keep their colours"); assert_eq!(d.pics[0].as_ref().unwrap().w, 4); }
        txt(&mut e, o, "file", "x.txt"); e.pulse(o, "write"); e.step(0.01); assert!(e.error(o).unwrap().contains(".glb")); std::fs::remove_dir_all(&dir).unwrap();
    }
}
