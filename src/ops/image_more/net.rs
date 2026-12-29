//! A tiny runner for the networks in assets/models (cutting out people, finding hands and faces): plain Rust, one thread, no other libraries.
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
    /// Between 0 and 6.
    Relu6,
    /// Values below zero are scaled, with one factor per channel.
    Leak(Vec<f32>),
    /// The largest of every 2x2 pixels.
    Largest,
    /// Adds this many empty channels at the end.
    Widen(usize),
    /// Every output is a weighted sum of all inputs. Weights are stored input by input.
    Full { w: Vec<f32>, b: Vec<f32> },
    /// Puts the channels of each pixel next to each other.
    Turn,
    /// Puts two lists one after the other.
    Join,
}
/// `done`: blocks nobody needs after this step.
struct Step { layer: Layer, ins: Vec<usize>, out: usize, done: Vec<usize> }
pub struct Net { steps: Vec<Step>, slots: usize, last: usize, outs: Vec<usize>, pub w: usize, pub h: usize }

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
    pub fn load(file: &[u8], w: usize, h: usize) -> Result<Net, String> { Self::parse(file, w, h).ok_or_else(|| "the built-in model could not be read".into()) }
    fn parse(file: &[u8], w: usize, h: usize) -> Option<Net> {
        let top = fields(file)?; let graph = top.iter().find_map(|(k, v)| match v { Field::Raw(b) if *k == 7 => Some(*b), _ => None })?; let graph = fields(graph)?;
        let mut weights: HashMap<String, Vec<f32>> = HashMap::new(); let mut whole: HashMap<String, Vec<i64>> = HashMap::new();
        for (k, v) in &graph { if *k == 5 && let Field::Raw(b) = v { let t = fields(b)?; let kind = ints(&t, 2)?; if kind != [1] && kind != [7] { continue; }
            let raw = t.iter().find_map(|(k, v)| match v { Field::Raw(b) if *k == 9 => Some(*b), _ => None })?; let name = texts(&t, 8).pop()?;
            if kind == [7] { whole.insert(name, raw.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect()); continue; }
            weights.insert(name, raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()); } }
        let mut ids: HashMap<String, usize> = HashMap::new(); let mut steps = vec![];
        for (k, v) in &graph { if *k == 1 && let Field::Raw(b) = v {
            let n = fields(b)?; let ins = texts(&n, 1); let op = texts(&n, 4).pop()?; let name = texts(&n, 2).pop()?;
            // These three only work out the size of the next enlargement, which is always double.
            if matches!(op.as_str(), "Shape" | "Slice") || (op == "Concat" && !ins.iter().all(|i| ids.contains_key(i))) { continue; }
            // These only name the same numbers differently: blocks here always hold one channel after the other.
            if matches!(op.as_str(), "Reshape" | "Squeeze") || (op == "Transpose" && steps.is_empty()) { let n = ids.len(); let k = *ids.entry(ins.first()?.clone()).or_insert(n); ids.insert(name, k); continue; }
            let mut at: HashMap<String, Vec<usize>> = HashMap::new();
            for (k, v) in &n { if *k == 5 && let Field::Raw(b) = v { let a = fields(b)?; let mut x = ints(&a, 8)?; if x.is_empty() { x = ints(&a, 3)?; } at.insert(texts(&a, 1).pop()?, x); } }
            // Several layers may share the same numbers.
            let wb = || Some((weights.get(ins.get(1)?)?.clone(), weights.get(ins.get(2)?)?.clone()));
            let (layer, count) = match op.as_str() {
                "Conv" => { let (w, b) = wb()?; let pad: [usize; 4] = match at.get("pads") { Some(p) => p.clone().try_into().ok()?, None => [0; 4] }; (Layer::Conv { k: at.get("kernel_shape")?[0], stride: at.get("strides")?[0].clamp(1, 2), pad, deep: at.get("group")?[0] > 1, out: b.len(), w, b }, 1) }
                "ConvTranspose" => { let (w, b) = wb()?; (Layer::Up { w, b: *b.first()? }, 1) }
                "Relu" => (Layer::Relu, 1), "HardSwish" => (Layer::HardSwish, 1), "Sigmoid" => (Layer::Sigmoid, 1), "ReduceMean" => (Layer::Mean, 1), "Resize" => (Layer::Double, 1), "Add" => (Layer::Add, 2), "GlobalAveragePool" => (Layer::Mean, 1), "MaxPool" => (Layer::Largest, 1), "Transpose" => (Layer::Turn, 1), "Concat" if ins.len() == 2 => (Layer::Join, 2),
                "Clip" => { let (lo, hi) = wb()?; if (lo.as_slice(), hi.as_slice()) != (&[0.0][..], &[6.0][..]) { return None; } (Layer::Relu6, 1) }
                "PRelu" => (Layer::Leak(weights.get(ins.get(1)?)?.clone()), 1), "Pad" => (Layer::Widen(usize::try_from(*whole.get(ins.get(1)?)?.get(5)?).ok()?), 1), "Gemm" => { let (w, b) = wb()?; (Layer::Full { w, b }, 1) }
                "Mul" => (Layer::Mul, 2), _ => return None };
            let mut id = |s: &String| { let n = ids.len(); *ids.entry(s.clone()).or_insert(n) }; let ins: Vec<usize> = ins.iter().take(count).map(&mut id).collect(); let out = id(&name); steps.push(Step { layer, ins, out, done: vec![] });
        } }
        // The first thing used is the picture, so it has number 0.
        let mut outs = vec![]; for (k, v) in &graph { if *k == 12 && let Field::Raw(b) = v { outs.push(*ids.get(&texts(&fields(b)?, 1).pop()?)?); } }
        let last = steps.last()?.out; let mut kept: std::collections::HashSet<usize> = outs.iter().copied().chain([last]).collect();
        for st in steps.iter_mut().rev() { let ins = st.ins.clone(); st.done = ins.into_iter().filter(|i| kept.insert(*i)).collect(); }
        Some(Net { steps, slots: ids.values().max()? + 1, last, outs, w, h })
    }
    /// `rgb`: all red values, then green, then blue, from 0 to 1, top row first. Gives how likely each pixel is a person.
    pub fn run(&self, rgb: Vec<f32>) -> Vec<f32> { std::mem::take(&mut self.work(rgb)[self.last].v) }
    /// The same for networks with several answers, in the order the file names them.
    pub fn answers(&self, rgb: Vec<f32>) -> Vec<Vec<f32>> { let mut s = self.work(rgb); self.outs.iter().map(|o| std::mem::take(&mut s[*o].v)).collect() }
    fn work(&self, rgb: Vec<f32>) -> Vec<Block> {
        let mut s: Vec<Block> = vec![Block::default(); self.slots]; s[0] = Block { c: 3, h: self.h, w: self.w, v: rgb };
        for st in &self.steps {
            let a = &s[st.ins[0]];
            let r = match &st.layer {
                Layer::Conv { k, stride, pad, deep, out, w, b } => conv(a, *k, *stride, *pad, *deep, *out, w, b),
                Layer::Up { w, b } => grow(a, w, *b),
                Layer::Relu => a.map(|x| x.max(0.0)), Layer::HardSwish => a.map(|x| x * (x / 6.0 + 0.5).clamp(0.0, 1.0)), Layer::Sigmoid => a.map(|x| 1.0 / (1.0 + (-x).exp())),
                Layer::Mean => Block { c: a.c, h: 1, w: 1, v: a.v.chunks_exact(a.h * a.w).map(|p| p.iter().sum::<f32>() / p.len() as f32).collect() },
                Layer::Add => a.with(&s[st.ins[1]], |x, y| x + y), Layer::Mul => a.with(&s[st.ins[1]], |x, y| x * y), Layer::Double => double(a),
                Layer::Relu6 => a.map(|x| x.clamp(0.0, 6.0)), Layer::Largest => largest(a),
                Layer::Leak(k) => { let mut v = Vec::with_capacity(a.v.len()); for (p, k) in a.v.chunks_exact(a.h * a.w).zip(k) { v.extend(p.iter().map(|x| x.max(0.0) + x.min(0.0) * k)); } Block { v, ..*a } }
                Layer::Widen(n) => { let mut v = Vec::with_capacity((a.c + n) * a.h * a.w); v.extend(&a.v); v.resize((a.c + n) * a.h * a.w, 0.0); Block { c: a.c + n, v, ..*a } }
                Layer::Full { w, b } => { let mut v = b.clone(); for (x, w) in a.v.iter().zip(w.chunks_exact(b.len())) { for (o, w) in v.iter_mut().zip(w) { *o += x * w; } } Block { c: v.len(), h: 1, w: 1, v } }
                Layer::Turn => { let n = a.h * a.w; Block { c: n, h: a.c, w: 1, v: (0..n).flat_map(|i| (0..a.c).map(move |c| a.v[c * n + i])).collect() } }
                Layer::Join => { let v: Vec<f32> = a.v.iter().chain(&s[st.ins[1]].v).copied().collect(); Block { c: v.len(), h: 1, w: 1, v } }
            };
            s[st.out] = r; for i in &st.done { s[*i] = Block::default(); }
        }
        s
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
fn largest(a: &Block) -> Block {
    let (h, w) = (a.h / 2, a.w / 2); let mut v = Vec::with_capacity(a.c * h * w);
    for p in a.v.chunks_exact(a.h * a.w) { for y in 0..h { let (r, q) = (&p[y * 2 * a.w..][..a.w], &p[(y * 2 + 1) * a.w..][..a.w]); v.extend(r.chunks_exact(2).zip(q.chunks_exact(2)).map(|(a, b)| a[0].max(a[1]).max(b[0].max(b[1])))); } }
    Block { c: a.c, h, w, v }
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
    // A 2x2 pattern without a border is a sum over four times as many channels: one for each place in the pattern.
    if k == 2 && !deep && pad == [0; 4] {
        let mut v = Vec::with_capacity(a.c * 4 * h * wd); for p in a.v.chunks_exact(a.h * a.w) { for (ky, kx) in [(0, 0), (0, 1), (1, 0), (1, 1)] { for y in 0..h { v.extend(p[(y * stride + ky) * a.w + kx..].iter().step_by(stride).take(wd)); } } }
        mix(&v, &mut o.v, h * wd, w); return o;
    }
    // Rows with zeros around them, so that every pixel is handled the same way.
    let (pw, ph) = (a.w + pad[1] + pad[3], a.h + pad[0] + pad[2]); let per = if deep { 1 } else { a.c };
    let wide: Vec<Vec<f32>> = a.v.chunks_exact(a.h * a.w).map(|p| { let mut q = vec![0.0; pw * ph]; for (y, r) in p.chunks_exact(a.w).enumerate() { q[(y + pad[0]) * pw + pad[1]..][..a.w].copy_from_slice(r); } q }).collect();
    // With steps of two, every row is sorted into its even and its odd pixels first. Then the values that are used together lie side by side.
    debug_assert!(stride <= 2); let wide = if stride == 2 { wide.into_iter().map(|p| { let mut q = Vec::with_capacity(p.len()); for r in p.chunks_exact(pw) { q.extend(r.iter().step_by(2)); q.extend(r[1..].iter().step_by(2)); } q }).collect() } else { wide };
    slide(&wide, &mut o.v, (h, wd, pw), (k, stride, per), w);
    o
}
/// Moves a small pattern of weights over each channel. `size`: rows and columns of the result, columns of the source. `how`: size of the pattern, step, and how many channels go into each result.
fn slide(src: &[Vec<f32>], dst: &mut [f32], size: (usize, usize, usize), how: (usize, usize, usize), w: &[f32]) {
    #[cfg(target_arch = "x86_64")] {
        #[target_feature(enable = "avx2,fma")] fn fast(src: &[Vec<f32>], dst: &mut [f32], size: (usize, usize, usize), how: (usize, usize, usize), w: &[f32]) { slide_any(src, dst, size, how, w, |a, b, c| a.mul_add(b, c)); }
        // Safe: only called when the processor has these instructions.
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") { return unsafe { fast(src, dst, size, how, w) }; }
    }
    slide_any(src, dst, size, how, w, |a, b, c| a * b + c);
}
#[inline(always)] fn slide_any(src: &[Vec<f32>], dst: &mut [f32], (h, wd, pw): (usize, usize, usize), (k, stride, per): (usize, usize, usize), w: &[f32], ma: impl Fn(f32, f32, f32) -> f32) {
    for (c, plane) in dst.chunks_exact_mut(h * wd).enumerate() { for i in 0..per {
        let src = &src[if per == 1 { c } else { i }]; let w = &w[(c * per + i) * k * k..][..k * k];
        for (y, row) in plane.chunks_exact_mut(wd).enumerate() { for ky in 0..k { let (s, w) = (&src[(y * stride + ky) * pw..][..pw], &w[ky * k..][..k]);
            if stride == 1 && k == 5 { let n = row.len(); let (a, b, c, d, e) = (&s[..n], &s[1..][..n], &s[2..][..n], &s[3..][..n], &s[4..][..n]); for i in 0..n { row[i] = ma(a[i], w[0], ma(b[i], w[1], ma(c[i], w[2], ma(d[i], w[3], ma(e[i], w[4], row[i]))))); } }
            else if stride == 1 { for (kx, w) in w.iter().enumerate() { for (o, x) in row.iter_mut().zip(&s[kx..]) { *o = ma(*x, *w, *o); } } }
            else { for (kx, w) in w.iter().enumerate() { for (o, x) in row.iter_mut().zip(&s[kx % 2 * pw.div_ceil(2) + kx / 2..]) { *o = ma(*x, *w, *o); } } }
        } }
    } }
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
            while c + 8 <= cin { let (a, b, e, f) = (s(c), s(c + 1), s(c + 2), s(c + 3)); let (g, h, j, k) = (s(c + 4), s(c + 5), s(c + 6), s(c + 7)); let w = &w[c..c + 8]; for i in 0..m { d[i] = ma(a[i], w[0], ma(b[i], w[1], ma(e[i], w[2], ma(f[i], w[3], ma(g[i], w[4], ma(h[i], w[5], ma(j[i], w[6], ma(k[i], w[7], d[i])))))))); } c += 8; }
            while c + 4 <= cin { let (a, b, e, f) = (s(c), s(c + 1), s(c + 2), s(c + 3)); let w = &w[c..c + 4]; for i in 0..m { d[i] = ma(a[i], w[0], ma(b[i], w[1], ma(e[i], w[2], ma(f[i], w[3], d[i])))); } c += 4; }
            while c < cin { let a = s(c); for i in 0..m { d[i] = ma(a[i], w[c], d[i]); } c += 1; }
        }
    }
}
