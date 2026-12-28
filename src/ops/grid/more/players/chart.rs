//! Reads chords by name and finds where each one stands in the song.

/// A set of notes: bit 0 is C, bit 11 is B.
type Set = u16;
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Harmony { pub bass: i32, /** Three voices without the root, where the chord is rich enough. */ pub three: [i32; 3], pub full: [i32; 3], pub tones: Set, pub scale: Set }
pub fn has(s: Set, note: i32) -> bool { s >> note.rem_euclid(12) & 1 == 1 }
/// The nearest note of a set, looking first in the direction of `side`. The set must not be empty.
pub fn snap(s: Set, note: i32, side: i32) -> i32 { let d = if side < 0 { -1 } else { 1 }; (0..12).flat_map(|k| [note + k * d, note - k * d]).find(|v| has(s, *v)).unwrap_or(note) }
/// Moves along the notes of a set.
pub fn stride(s: Set, note: i32, by: i32) -> i32 { let mut v = note; for _ in 0..by.abs() { for _ in 0..12 { v += by.signum(); if has(s, v) { break; } } } v }
/// The place of a note name closest to `to`, between `low` and at least an octave above it.
pub fn place(pc: i32, to: i32, low: i32, high: i32) -> i32 { let mut v = low + (pc - low).rem_euclid(12); while v + 12 <= high && (v + 12 - to).abs() < (v - to).abs() { v += 12; } v }

/// A letter from A to G with its sharps and flats, and what follows it.
pub fn letter(w: &str) -> Option<(i32, &str)> {
    let mut c = w.chars(); let mut x = match c.next()?.to_ascii_lowercase() { 'c' => 0, 'd' => 2, 'e' => 4, 'f' => 5, 'g' => 7, 'a' => 9, 'b' => 11, _ => return None }; let mut r = c.as_str();
    loop { if let Some(q) = r.strip_prefix(['#', '\u{266f}']) { x += 1; r = q; } else if let Some(q) = r.strip_prefix(['b', '\u{266d}']) { x -= 1; r = q; } else { return Some((x, r)); } }
}

pub fn chord(w: &str) -> Result<Harmony, String> { read(w).ok_or_else(|| format!("\"{w}\" is not a chord. Write names such as C, Am7, F#m7b5, G13, Bbmaj7 or C/E")) }
fn read(w: &str) -> Option<Harmony> {
    let w = w.replace("6/9", "69").replace(['(', ')'], ""); let (w, bass) = match w.split_once('/') { Some((a, b)) => (a, Some(letter(b).filter(|x| x.1.is_empty())?.0)), None => (w.as_str(), None) };
    let (root, mut r) = letter(w)?; let (mut third, mut fifth, mut seven, mut nine, mut elev, mut thir) = (Some(4), Some(7), None, None, None, None); let (mut major, mut dim, mut alt, mut sharp9) = (false, false, false, false);
    while !r.is_empty() {
        // The first name that fits is taken, so longer ones stand before their own beginnings.
        const NAMES: &[&str] = &["add9", "add2", "add11", "add13", "maj", "Maj", "ma", "Ma", "M", "\u{394}", "^", "min", "mi", "dim", "o", "\u{b0}", "\u{f8}", "h", "aug", "alt", "sus2", "sus4", "sus", "m", "-", "b13", "b5", "b9", "#11", "#5", "#9", "+11", "+9", "+", "69", "13", "11", "9", "7", "6", "5"];
        let t = NAMES.iter().find(|t| r.starts_with(**t))?; r = &r[t.len()..]; let plain = if dim { 9 } else if major { 11 } else { 10 };
        match *t {
            "add9" | "add2" => nine = Some(2), "add11" => elev = Some(5), "add13" => thir = Some(9),
            "maj" | "Maj" | "ma" | "Ma" | "M" => major = true, "\u{394}" | "^" => { major = true; seven = Some(11); }
            "m" | "mi" | "min" | "-" => third = Some(3), "dim" | "o" | "\u{b0}" => { third = Some(3); fifth = Some(6); dim = true; } "\u{f8}" | "h" => { third = Some(3); fifth = Some(6); seven = Some(10); }
            "aug" | "+" | "#5" => fifth = Some(8), "sus2" => third = Some(2), "sus4" | "sus" => third = Some(5), "alt" => { alt = true; seven = Some(10); fifth = Some(8); nine = Some(1); sharp9 = true; }
            "b5" => fifth = Some(6), "b9" => nine = Some(1), "#9" | "+9" => { sharp9 = true; nine = nine.filter(|n| *n == 1).or(Some(3)); } "#11" | "+11" => elev = Some(6), "b13" => thir = Some(8),
            "69" => { seven = Some(9); nine = Some(2); } "6" => seven = Some(9), "5" => third = None,
            // A higher number brings the seventh and the ninth along, unless they are altered.
            _ => { seven = Some(plain); if *t != "7" { nine = nine.or(Some(2)); } if *t == "11" { elev = Some(5); } if *t == "13" { thir = Some(9); } }
        }
    }
    let colour = thir.or(fifth.filter(|f| *f != 7)).or(elev).or(nine).or(fifth).unwrap_or(7); let f = fifth.unwrap_or(7);
    let three = match (third, seven) { (Some(t), Some(s)) => [t, s, colour], (Some(t), None) => [0, t, nine.or(elev).unwrap_or(f)], (None, Some(s)) => [0, f, s], (None, None) => [0, f, 0] };
    let full = [0, third.unwrap_or(f), seven.unwrap_or(if third.is_some() { f } else { 0 })];
    let set = |v: &[i32]| v.iter().fold(0, |s: Set, k| s | 1 << k.rem_euclid(12)); let all = |v: &[Option<i32>]| v.iter().flatten().fold(0, |s: Set, k| s | 1 << k.rem_euclid(12));
    let tones = all(&[Some(0), third, fifth, seven, nine, elev, thir]);
    let base: &[i32] = match (third, f, seven) { _ if alt => &[0, 1, 3, 4, 6, 8, 10], (Some(3), 6, Some(9)) => &[0, 2, 3, 5, 6, 8, 9, 11], (Some(3), 6, _) => &[0, 2, 3, 5, 6, 8, 10], (Some(3), _, Some(11)) => &[0, 2, 3, 5, 7, 9, 11], (Some(3), ..) => &[0, 2, 3, 5, 7, 9, 10], (_, _, Some(10)) => &[0, 2, 4, 5, 7, 9, 10], _ => &[0, 2, 4, 5, 7, 9, 11] };
    // Altered notes push the plain ones out, so that the scale never rubs against the chord.
    let mut scale = set(base); if !alt { if nine == Some(1) || sharp9 { scale &= !set(&[2]); scale |= set(&[1, 3]); } if elev == Some(6) { scale &= !set(&[5]); } if fifth == Some(8) { scale &= !set(&[7]); } if fifth == Some(6) { scale &= !set(&[7]); } if thir == Some(8) || fifth == Some(8) { scale &= !set(&[9]); } if third == Some(5) || third == Some(2) { scale &= !set(&[4]); } }
    scale |= tones; let turn = |s: Set| { let r = root.rem_euclid(12) as u32; ((s as u32) << r | (s as u32) << r >> 12) as Set & 0xfff }; let up = |v: [i32; 3]| v.map(|k| (k + root).rem_euclid(12));
    Some(Harmony { bass: bass.unwrap_or(root).rem_euclid(12), three: up(three), full: up(full), tones: turn(tones), scale: turn(scale) })
}

/// The chords of a song. Each has its start and its length in bars, and none is longer than a bar.
#[derive(Default)] pub struct Chart { pub v: Vec<(f64, f64, Harmony)>, bars: usize }
impl Chart {
    pub fn read(s: &str) -> Result<Chart, String> {
        let mut c = Chart::default(); let mut old: Vec<Harmony> = vec![];
        for bar in s.split('|') {
            let w: Vec<&str> = bar.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect(); if w.is_empty() { continue; }
            let mut now: Vec<Harmony> = vec![];
            for t in &w { if *t == "%" { let Some(l) = now.last().or(old.last()) else { return Err("% repeats what came before, but nothing did".into()); }; if w.len() == 1 { now = old.clone(); } else { now.push(*l); } } else { now.push(chord(t)?); } }
            if now.len() > 16 { return Err("a bar holds up to 16 chords; put | between bars".into()); }
            let len = 1.0 / now.len() as f64; for (k, h) in now.iter().enumerate() { c.v.push((c.bars as f64 + k as f64 * len, len, *h)); } c.bars += 1; old = now;
        }
        if c.v.is_empty() { return Err("write at least one chord, such as Dm9 | G13 | Cmaj7".into()); } if c.bars > 256 { return Err(format!("{} bars are too many, 256 is the most", c.bars)); } Ok(c)
    }
    /// The number of the chord at a bar, and how many bars into it that is.
    pub fn at(&self, bar: f64) -> (usize, f64) { let x = bar.rem_euclid(self.bars.max(1) as f64) + 1e-9; let k = self.v.partition_point(|c| c.0 <= x).max(1) - 1; (k, (x - self.v[k].0).max(0.0)) }
}
