//! A tiny runner for the person segmentation networks in assets/models: plain Rust, one thread, no other libraries.
//! It reads ONNX files and knows only the few layer types these networks use.
use std::collections::HashMap;

/// One picture-shaped block of numbers: channels, height, width.
#[derive(Clone, Default)]
struct Block { c: usize, h: usize, w: usize, v: Vec<f32> }
enum Layer {
    Conv { k: usize, stride: usize, pad: [usize; 4], deep: bool, out: usize, w: Vec<f32>, b: Vec<f32> },
    /// Doubles the size with a learned 2x2 pattern.
    Up { w: Vec<f32>, b: f32 },
    Relu, HardSwish, Sigmoid, Mean, Add, Mul, Double,
}
struct Step { layer: Layer, ins: Vec<usize>, out: usize }
pub struct Net { steps: Vec<Step>, slots: usize, last: usize, pub w: usize, pub h: usize }

// ----- reading the file -----
enum Field<'a> { Int(u64), Raw(&'a [u8]) }
/// Splits one protobuf message into numbered fields.
fn fields(mut b: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let mut o = vec![];
    while !b.is_empty() {
        let k = varint(&mut b)?;
        o.push((k >> 3, match k & 7 { 0 => Field::Int(varint(&mut b)?), 1 => Field::Raw(take(&mut b, 8)?), 2 => { let n = varint(&mut b)? as usize; Field::Raw(take(&mut b, n)?) } 5 => Field::Raw(take(&mut b, 4)?), _ => return None }));
    }
    Some(o)
}
fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> { let (r, rest) = b.split_at_checked(n)?; *b = rest; Some(r) }
fn varint(b: &mut &[u8]) -> Option<u64> { let mut r = 0; for s in 0..10 { let (c, rest) = b.split_first()?; *b = rest; r |= ((c & 127) as u64) << (s * 7); if c & 128 == 0 { return Some(r); } } None }
/// Whole numbers, whether stored one by one or packed together.
fn ints(f: &[(u64, Field)], n: u64) -> Option<Vec<usize>> {
    let mut o = vec![]; for (k, v) in f { if *k == n { match v { Field::Int(i) => o.push(*i as usize), Field::Raw(b) => { let mut b = *b; while !b.is_empty() { o.push(varint(&mut b)? as usize); } } } } } Some(o)
}
fn texts(f: &[(u64, Field)], n: u64) -> Vec<String> { f.iter().filter_map(|(k, v)| match v { Field::Raw(b) if *k == n => Some(String::from_utf8_lossy(b).into_owned()), _ => None }).collect() }

impl Net {
    /// `w` and `h` are the picture size the file was made for.
    pub fn load(file: &[u8], w: usize, h: usize) -> Result<Net, String> { Self::parse(file, w, h).ok_or_else(|| "the built-in person model could not be read".into()) }
    fn parse(file: &[u8], w: usize, h: usize) -> Option<Net> {
        let top = fields(file)?; let graph = top.iter().find_map(|(k, v)| match v { Field::Raw(b) if *k == 7 => Some(*b), _ => None })?; let graph = fields(graph)?;
        let mut weights: HashMap<String, Vec<f32>> = HashMap::new();
        for (k, v) in &graph { if *k == 5 && let Field::Raw(b) = v { let t = fields(b)?; if ints(&t, 2)? != [1] { continue; }
            let raw = t.iter().find_map(|(k, v)| match v { Field::Raw(b) if *k == 9 => Some(*b), _ => None })?; weights.insert(texts(&t, 8).pop()?, raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()); } }
        let mut ids: HashMap<String, usize> = HashMap::new(); let mut steps = vec![];
        for (k, v) in &graph { if *k == 1 && let Field::Raw(b) = v {
            let n = fields(b)?; let ins = texts(&n, 1); let op = texts(&n, 4).pop()?; let name = texts(&n, 2).pop()?;
            // These three only work out the size of the next enlargement, which is always double.
            if matches!(op.as_str(), "Shape" | "Slice" | "Concat") { continue; }
            let mut at: HashMap<String, Vec<usize>> = HashMap::new();
            for (k, v) in &n { if *k == 5 && let Field::Raw(b) = v { let a = fields(b)?; let mut x = ints(&a, 8)?; if x.is_empty() { x = ints(&a, 3)?; } at.insert(texts(&a, 1).pop()?, x); } }
            let mut wb = || Some((weights.remove(ins.get(1)?)?, weights.remove(ins.get(2)?)?));
            let (layer, count) = match op.as_str() {
                "Conv" => { let (w, b) = wb()?; let pad: [usize; 4] = at.get("pads")?.clone().try_into().ok()?; (Layer::Conv { k: at.get("kernel_shape")?[0], stride: at.get("strides")?[0], pad, deep: at.get("group")?[0] > 1, out: b.len(), w, b }, 1) }
                "ConvTranspose" => { let (w, b) = wb()?; (Layer::Up { w, b: *b.first()? }, 1) }
                "Relu" => (Layer::Relu, 1), "HardSwish" => (Layer::HardSwish, 1), "Sigmoid" => (Layer::Sigmoid, 1), "ReduceMean" => (Layer::Mean, 1), "Resize" => (Layer::Double, 1), "Add" => (Layer::Add, 2), "Mul" => (Layer::Mul, 2), _ => return None };
            let mut id = |s: &String| { let n = ids.len(); *ids.entry(s.clone()).or_insert(n) }; let ins: Vec<usize> = ins.iter().take(count).map(&mut id).collect(); let out = id(&name); steps.push(Step { layer, ins, out });
        } }
        // The first thing used is the picture, so it has number 0.
        let last = steps.last()?.out; Some(Net { steps, slots: ids.len(), last, w, h })
    }
    /// `rgb`: all red values, then green, then blue, from 0 to 1, top row first. Gives how likely each pixel is a person.
    pub fn run(&self, rgb: Vec<f32>) -> Vec<f32> {
        let mut s: Vec<Block> = vec![Block::default(); self.slots]; s[0] = Block { c: 3, h: self.h, w: self.w, v: rgb };
        for st in &self.steps {
            let a = &s[st.ins[0]];
            let r = match &st.layer {
                Layer::Conv { k, stride, pad, deep, out, w, b } => conv(a, *k, *stride, *pad, *deep, *out, w, b),
                Layer::Up { w, b } => grow(a, w, *b),
                Layer::Relu => a.map(|x| x.max(0.0)), Layer::HardSwish => a.map(|x| x * (x / 6.0 + 0.5).clamp(0.0, 1.0)), Layer::Sigmoid => a.map(|x| 1.0 / (1.0 + (-x).exp())),
                Layer::Mean => Block { c: a.c, h: 1, w: 1, v: a.v.chunks_exact(a.h * a.w).map(|p| p.iter().sum::<f32>() / p.len() as f32).collect() },
                Layer::Add => a.with(&s[st.ins[1]], |x, y| x + y), Layer::Mul => a.with(&s[st.ins[1]], |x, y| x * y), Layer::Double => double(a),
            };
            s[st.out] = r;
        }
        std::mem::take(&mut s[self.last].v)
    }
}
impl Block {
    fn map(&self, f: impl Fn(f32) -> f32) -> Block { Block { v: self.v.iter().map(|x| f(*x)).collect(), ..*self } }
    /// Combines two blocks; the second may hold one number per channel.
    fn with(&self, b: &Block, f: impl Fn(f32, f32) -> f32) -> Block {
        if b.v.len() == self.v.len() { return Block { v: self.v.iter().zip(&b.v).map(|(x, y)| f(*x, *y)).collect(), ..*self }; }
        let mut v = Vec::with_capacity(self.v.len()); for (p, y) in self.v.chunks_exact(self.h * self.w).zip(&b.v) { v.extend(p.iter().map(|x| f(*x, *y))); } Block { v, ..*self }
    }
}
/// Twice the size with a learned pattern, one channel out.
fn grow(a: &Block, w: &[f32], b: f32) -> Block {
    let (h, wd) = (a.h * 2, a.w * 2); let mut v = vec![b; h * wd];
    for (p, w) in a.v.chunks_exact(a.h * a.w).zip(w.chunks_exact(4)) { for (y, row) in v.chunks_exact_mut(wd).enumerate() { let (l, r) = (w[y % 2 * 2], w[y % 2 * 2 + 1]); for (o, x) in row.chunks_exact_mut(2).zip(&p[y / 2 * a.w..]) { o[0] += x * l; o[1] += x * r; } } }
    Block { c: 1, h, w: wd, v }
}
/// Twice the size, blending between neighbours.
fn double(a: &Block) -> Block {
    let (h, w) = (a.h * 2, a.w * 2); let mut v = Vec::with_capacity(a.c * h * w); let mut wide = vec![0.0; a.h * w];
    for p in a.v.chunks_exact(a.h * a.w) {
        // Each new value lies a quarter of the way to the next one, first along the rows, then down.
        for (r, o) in p.chunks_exact(a.w).zip(wide.chunks_exact_mut(w)) { o[0] = r[0]; o[w - 1] = r[a.w - 1]; for (p, o) in r.windows(2).zip(o[1..w - 1].chunks_exact_mut(2)) { o[0] = p[0] * 0.75 + p[1] * 0.25; o[1] = p[0] * 0.25 + p[1] * 0.75; } }
        for y in 0..h { let near = y / 2; let far = if y % 2 == 0 { near.saturating_sub(1) } else { (near + 1).min(a.h - 1) }; v.extend(wide[near * w..][..w].iter().zip(&wide[far * w..][..w]).map(|(n, f)| n * 0.75 + f * 0.25)); }
    }
    Block { c: a.c, h, w, v }
}
#[allow(clippy::too_many_arguments)]
fn conv(a: &Block, k: usize, stride: usize, pad: [usize; 4], deep: bool, out: usize, w: &[f32], b: &[f32]) -> Block {
    let (h, wd) = ((a.h + pad[0] + pad[2] - k) / stride + 1, (a.w + pad[1] + pad[3] - k) / stride + 1); let mut o = Block { c: out, h, w: wd, v: Vec::with_capacity(out * h * wd) };
    for x in b { o.v.resize(o.v.len() + h * wd, *x); }
    if k == 1 { mix(&a.v, &mut o.v, h * wd, w); return o; }
    // Rows with zeros around them, so that every pixel is handled the same way.
    let (pw, ph) = (a.w + pad[1] + pad[3], a.h + pad[0] + pad[2]); let per = if deep { 1 } else { a.c };
    let wide: Vec<Vec<f32>> = a.v.chunks_exact(a.h * a.w).map(|p| { let mut q = vec![0.0; pw * ph]; for (y, r) in p.chunks_exact(a.w).enumerate() { q[(y + pad[0]) * pw + pad[1]..][..a.w].copy_from_slice(r); } q }).collect();
    for (c, plane) in o.v.chunks_exact_mut(h * wd).enumerate() { for i in 0..per {
        let src = &wide[if deep { c } else { i }]; let w = &w[(c * per + i) * k * k..][..k * k];
        for (y, row) in plane.chunks_exact_mut(wd).enumerate() { for ky in 0..k { add_row(&src[(y * stride + ky) * pw..][..pw], row, &w[ky * k..][..k], stride); } }
    } }
    o
}
fn add_row(src: &[f32], row: &mut [f32], w: &[f32], stride: usize) {
    for (kx, w) in w.iter().enumerate() { let s = &src[kx..]; if stride == 1 { for (o, x) in row.iter_mut().zip(s) { *o += x * w; } } else { for (o, x) in row.iter_mut().zip(s.iter().step_by(stride)) { *o += x * w; } } }
}
/// Every output channel is a weighted sum of all input channels. This is where most of the time goes.
fn mix(src: &[f32], dst: &mut [f32], n: usize, w: &[f32]) {
    #[cfg(target_arch = "x86_64")] {
        #[target_feature(enable = "avx2,fma")] fn fast(src: &[f32], dst: &mut [f32], n: usize, w: &[f32]) { mix_any(src, dst, n, w, |a, b, c| a.mul_add(b, c)); }
        // Safe: only called when the processor has these instructions.
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") { return unsafe { fast(src, dst, n, w) }; }
    }
    mix_any(src, dst, n, w, |a, b, c| a * b + c);
}
#[inline(always)] fn mix_any(src: &[f32], dst: &mut [f32], n: usize, w: &[f32], ma: impl Fn(f32, f32, f32) -> f32) {
    let cin = src.len() / n;
    // Small stretches stay in the fastest memory.
    for at in (0..n).step_by(1024) { let m = (n - at).min(1024);
        for (d, w) in dst.chunks_exact_mut(n).zip(w.chunks_exact(cin)) { let d = &mut d[at..at + m]; let mut c = 0; let s = |c: usize| &src[c * n + at..][..m];
            while c + 4 <= cin { let (a, b, e, f) = (s(c), s(c + 1), s(c + 2), s(c + 3)); let w = &w[c..c + 4]; for i in 0..m { d[i] = ma(a[i], w[0], ma(b[i], w[1], ma(e[i], w[2], ma(f[i], w[3], d[i])))); } c += 4; }
            while c < cin { let a = s(c); for i in 0..m { d[i] = ma(a[i], w[c], d[i]); } c += 1; }
        }
    }
}
