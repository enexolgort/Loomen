//! Rows of single waves, each kept in versions with fewer and fewer overtones, so that high notes stay clean.
use super::*;
use rustfft::{FftPlanner, num_complex::Complex};
use std::sync::OnceLock;

pub const SETS: &str = "classic pulse sync fold vowels glass metal";
/// Overtones of the richest version. The next one has half as many, and so on.
const RICH: usize = 1024; const LEVELS: usize = 11; const FRAMES: usize = 16;
fn size(l: usize) -> usize { ((RICH * 4) >> l).max(64) }
type Spec = Vec<Complex<f32>>;
/// Waves of one length after another, level by level.
pub struct Table { pub frames: usize, at: [usize; LEVELS], d: Vec<f32> }
impl Table {
    /// Builds all versions from overtones. `even` makes every wave equally loud; otherwise the loudest sets the level.
    fn new(specs: &[Spec], even: bool) -> Table {
        let mut plan = FftPlanner::new(); let mut t = Table { frames: specs.len(), at: [0; LEVELS], d: vec![] }; let mut gain = vec![0.0f32; specs.len()];
        for l in 0..LEVELS {
            t.at[l] = t.d.len(); let n = size(l); let f = plan.plan_fft_inverse(n);
            for (s, g) in specs.iter().zip(&mut gain) { let mut b = vec![Complex::default(); n]; for k in 1..=(RICH >> l).min(s.len().saturating_sub(1)) { b[k] = s[k]; b[n - k] = s[k].conj(); } f.process(&mut b); if l == 0 { *g = b.iter().fold(0.0, |a, x| x.re.abs().max(a)); } t.d.extend(b.iter().map(|x| x.re)); }
        }
        let top = gain.iter().fold(0.0f32, |a, b| a.max(*b)); for g in &mut gain { let m = if even { *g } else { top }; *g = if m > 1e-9 { 1.0 / m } else { 0.0 }; }
        for l in 0..LEVELS { let n = size(l); for (f, g) in gain.iter().enumerate() { for x in &mut t.d[t.at[l] + f * n..][..n] { *x *= g; } } } t
    }
    fn at(&self, l: usize, frame: usize, t: f32) -> f32 { let n = size(l); let w = &self.d[self.at[l] + frame * n..][..n]; let x = t * n as f32; let k = x as usize; let f = x - k as f32; let y = |j: usize| w[(k + j) & (n - 1)]; bend(y(n - 1), y(0), y(1), y(2), f) }
    /// The wave at `pos` (0 to 1 along the row) for a pitch that moves `d` cycles per sample.
    pub fn read(&self, pos: f32, t: f32, d: f32) -> f32 {
        let x = pos.clamp(0.0, 1.0) * (self.frames - 1) as f32; let a = x as usize; let q = x - a as f32; let row = |l: usize| { let y = self.at(l, a, t); if q > 0.0 { y + (self.at(l, a + 1, t) - y) * q } else { y } };
        let need = (d.max(1e-9) * 2.0 * RICH as f32).log2(); let l = need.ceil().clamp(0.0, LEVELS as f32 - 1.0); let y = row(l as usize); let near = ((need - l + 1.0 - 0.8) * 5.0).clamp(0.0, 1.0); if near > 0.0 && (l as usize) + 1 < LEVELS { y + (row(l as usize + 1) - y) * near } else { y }
    }
}
/// A smooth curve through four neighboring samples, read between the middle two.
pub fn bend(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 { let x = (c - a) * 0.5; let y = a - 2.5 * b + 2.0 * c - 0.5 * d; let z = (d - a) * 0.5 + (b - c) * 1.5; ((z * t + y) * t + x) * t + b }

fn spectrum(wave: &[f32]) -> Spec { let mut b: Spec = wave.iter().map(|x| Complex::new(*x, 0.0)).collect(); FftPlanner::new().plan_fft_forward(b.len()).process(&mut b); let g = 1.0 / b.len() as f32; b.truncate((b.len() / 2).min(RICH + 1)); for x in &mut b { *x *= g; } b }
fn built(set: usize) -> &'static Arc<Table> {
    static ALL: [OnceLock<Arc<Table>>; 7] = [const { OnceLock::new() }; 7]; let set = set.min(6);
    ALL[set].get_or_init(|| {
        let sines = |f: &dyn Fn(usize) -> f32| -> Spec { (0..=RICH).map(|k| if k == 0 { Complex::default() } else { Complex::new(0.0, -0.5 * f(k)) }).collect() }; let wave = |f: &dyn Fn(f32) -> f32| spectrum(&(0..RICH * 4).map(|k| f(k as f32 / (RICH * 4) as f32)).collect::<Vec<_>>());
        let specs: Vec<Spec> = (0..FRAMES).map(|j| { let u = j as f32 / (FRAMES - 1) as f32; match set {
            0 => { let q = u * 3.0; let a = (q as usize).min(2); let one = |w: usize, k: usize| { let (x, odd) = (k as f32, k % 2 == 1); match w { 0 => (k == 1) as u8 as f32, 1 => if odd { 0.81 / (x * x) * if k % 4 == 1 { 1.0 } else { -1.0 } } else { 0.0 }, 2 => 0.55 / x, _ => if odd { 1.1 / x } else { 0.0 } } }; sines(&|k| one(a, k) + (one(a + 1, k) - one(a, k)) * (q - a as f32)) }
            1 => { let w = 0.5 * 0.06f32.powf(u); (0..=RICH).map(|k| if k == 0 { Complex::default() } else { Complex::new((PI * k as f32 * w).sin() / k as f32, 0.0) }).collect() }
            2 => wave(&|t| ((t * (1.0 + 7.0 * u)).fract() * 2.0 - 1.0) * (1.0 - t)),
            3 => wave(&|t| ((1.0 + 8.0 * u) * sine(t) + 0.6 * u).sin()),
            4 => sines(&|k| { let f = 130.8 * k as f32; (0..3).map(|m| { let [at, a, w] = vowel(u * 4.0, m); let x = (f - at) / (w * 1.3); a * (-x * x).exp() }).sum::<f32>() + 0.08 / k as f32 * (-(k as f32) / 60.0).exp() }),
            5 => { let q = u * 4.0; let a = q as usize; let one = |g: usize, k: usize| if k == 1 { 0.7 } else if k > 48 { 0.0 } else { hash((g * 101 + k) as u32).powi(6) * 1.6 / (k as f32).sqrt() }; sines(&|k| one(a, k) + (one(a + 1, k) - one(a, k)) * (q - a as f32)) }
            _ => wave(&|t| (t * TAU + 6.0 * u * sine((t * 3.0).fract())).sin()),
        } }).collect();
        Arc::new(Table::new(&specs, true))
    })
}

/// Reads a WAV file as it is: other ways of loading change the sample rate, and with it the length of each wave.
/// Returns the first channel, and the length of a wave if the file says so.
fn wav(b: &[u8]) -> Result<(Vec<f32>, Option<usize>), String> {
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" { return Err("waves must come as a WAV file".into()); }
    let u16_ = |x: &[u8]| u16::from_le_bytes([x[0], x[1]]); let (mut fmt, mut data, mut len) = (None, None, None); let mut k = 12;
    while k + 8 <= b.len() {
        let n = u32::from_le_bytes([b[k + 4], b[k + 5], b[k + 6], b[k + 7]]) as usize; let c = &b[k + 8..(k + 8).saturating_add(n).min(b.len())];
        match &b[k..k + 4] { b"fmt " if c.len() >= 16 => { let tag = u16_(c); fmt = Some((if tag == 0xFFFE && c.len() >= 26 { u16_(&c[24..]) } else { tag }, u16_(&c[2..]) as usize, u16_(&c[14..]) as usize)); } b"data" => data = data.or(Some(c)), b"clm " => len = String::from_utf8_lossy(c).trim_start_matches("<!>").split(|x: char| !x.is_ascii_digit()).next().and_then(|x| x.parse().ok()).filter(|n| (16..=65536).contains(n)), _ => {} }
        k = (k + 8).saturating_add(n).saturating_add(n & 1);
    }
    let ((tag, ch, bits), data) = fmt.zip(data).ok_or("this WAV file is damaged")?; let w = bits / 8; if ch == 0 || w == 0 { return Err("this WAV file is damaged".into()); }
    let one: fn(&[u8]) -> f32 = match (tag, bits) { (1, 8) => |x| x[0] as f32 / 128.0 - 1.0, (1, 16) => |x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.0, (1, 24) => |x| (i32::from_le_bytes([0, x[0], x[1], x[2]]) >> 8) as f32 / 8_388_608.0, (1, 32) => |x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]) as f32 / 2_147_483_648.0, (3, 32) => |x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]), _ => return Err("this kind of WAV file is not supported, save it with 16, 24 or 32 bits".into()) };
    Ok((data.chunks_exact(w * ch).map(|x| one(x)).map(|x| if x.is_finite() { x.clamp(-1e3, 1e3) } else { 0.0 }).collect(), len))
}
fn load(p: &std::path::Path) -> Result<Table, String> {
    if std::fs::metadata(p).map_err(|e| e.to_string())?.len() > 32 << 20 { return Err("this file is too long for a row of waves".into()); }
    let (d, len) = wav(&std::fs::read(p).map_err(|e| e.to_string())?)?; if d.len() < 16 { return Err("this file is empty".into()); }
    // Rows of waves usually have 2048 samples in each; a short file is a single wave.
    let n = len.unwrap_or(if d.len() % 2048 != 0 && d.len() <= 4096 { d.len() } else { 2048 }).min(d.len()); let count = d.len() / n; let keep = count.min(256);
    Ok(Table::new(&(0..keep).map(|k| spectrum(&d[k * count / keep * n..][..n])).collect::<Vec<_>>(), false))
}

#[derive(Default)] pub struct Wavetable { t: [f32; 4], ready: bool, e: Edge, own: Option<Arc<Table>> }
impl Dsp for Wavetable {
    fn tick(&mut self, n: &Now, p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        // set, file, position, depth, semitones, cents, copies, detune, spread
        if !self.ready { self.ready = true; for k in 1..4 { self.t[k] = hash(n.seed.wrapping_add(k as u32)); } } if self.e.up(i[2].mono(0.0)) { self.t = [0.0, 0.31, 0.57, 0.83]; }
        let w = match &self.own { Some(w) => w, None => built(p[0] as usize) }; let pos = p[2] + i[1].mono(0.0) * p[3]; let base = i[0].mono(n.note.pitch) + (p[4] + p[5] * 0.01) / 12.0; let c = p[6].clamp(1.0, 4.0) as usize; let g = 1.0 / (c as f32).sqrt(); let mut y = [0.0; 2];
        for k in 0..c { let u = if c == 1 { 0.0 } else { k as f32 / (c - 1) as f32 * 2.0 - 1.0 }; let d = (hz(base + u * p[7] / 12.0) * DT).min(0.49); let v = w.read(pos, self.t[k], d) * g; self.t[k] = (self.t[k] + d).fract(); let side = u * p[8]; y[0] += v * (1.0 - side.max(0.0)); y[1] += v * (1.0 + side.min(0.0)); } o[0] = y;
    }
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { static ALL: Shelf<Table> = Shelf::new(vec![]); self.own = None; if !s.is_empty() { self.own = Some(shared(&ALL, s, load)?); } Ok(()) }
}
