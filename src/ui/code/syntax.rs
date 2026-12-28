//! Languages of the code editor: colouring, word lists and the colours themselves.
use super::super::theme::{Rgba, Theme, contrast};
use super::buffer::word_char;
use eframe::egui::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Lang { Wgsl, Py, Json, Table, Template, Plain }
impl Lang {
    pub const ALL: [Lang; 6] = [Lang::Wgsl, Lang::Py, Lang::Json, Lang::Table, Lang::Template, Lang::Plain];
    pub fn name(self) -> &'static str { match self { Lang::Wgsl => "WGSL", Lang::Py => "Script", Lang::Json => "JSON", Lang::Table => "Table", Lang::Template => "Template", Lang::Plain => "Text" } }
    pub fn comment(self) -> Option<&'static str> { match self { Lang::Wgsl => Some("//"), Lang::Py => Some("#"), _ => None } }
    pub fn quotes(self) -> &'static str { match self { Lang::Py => "'\"", Lang::Json => "\"", _ => "" } }
    /// The language of an operator's text: from its type, or for general text operators from the text itself.
    pub fn guess(ty: &str, t: &str) -> Lang {
        match ty { "shader" | "shader_material" => return Lang::Wgsl, "table" | "keyframe" => return Lang::Table, "template_text" => return Lang::Template, _ => {} }
        if ty.starts_with("on_") || ty.starts_with("script") || ty == "udp_in" { return Lang::Py; }
        let has = |w: &[&str]| w.iter().any(|w| t.contains(w)); let s = t.trim_start();
        if has(&["fn "]) && has(&["->", "vec2", "vec3", "vec4", "f32"]) { Lang::Wgsl }
        else if s.starts_with(['{', '[']) && (serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() || s.contains("\":")) { Lang::Json }
        else if has(&["def ", "op('", "op(\"", "import ", "print(", "me.par", "absTime"]) { Lang::Py }
        else if t.lines().take(20).filter(|l| !l.is_empty()).count() > 0 && t.lines().take(20).filter(|l| !l.is_empty()).all(|l| l.contains('\t')) { Lang::Table } else { Lang::Plain }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Hue { Text, Keyword, Type, Builtin, Function, Number, Text2, Comment, Attribute, Operator, Constant, Name }
/// A coloured piece of a line, in bytes from its start. Text between pieces has the plain colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct Tok { pub a: usize, pub b: usize, pub hue: Hue }
/// What a line starts inside of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum St { Code, Block(u32), Quote(u8, bool) }

pub const WGSL_KEYWORDS: &[&str] = &["alias", "break", "case", "const", "const_assert", "continue", "continuing", "default", "diagnostic", "discard", "else", "enable", "fn", "for", "if", "let", "loop", "override", "requires", "return", "struct", "switch", "var", "while"];
pub const WGSL_TYPES: &[&str] = &["f32", "vec2f", "vec3f", "vec4f", "bool", "i32", "u32", "f16", "vec2", "vec3", "vec4", "vec2i", "vec3i", "vec4i", "vec2u", "vec3u", "vec4u", "vec2h", "vec3h", "vec4h", "mat2x2", "mat2x3", "mat2x4", "mat3x2", "mat3x3", "mat3x4", "mat4x2", "mat4x3", "mat4x4", "mat2x2f", "mat2x3f", "mat2x4f", "mat3x2f", "mat3x3f", "mat3x4f", "mat4x2f", "mat4x3f", "mat4x4f", "array", "atomic", "ptr", "sampler", "sampler_comparison", "texture_1d", "texture_2d", "texture_2d_array", "texture_3d", "texture_cube", "texture_cube_array", "texture_multisampled_2d", "texture_depth_2d", "texture_depth_2d_array", "texture_depth_cube", "texture_depth_multisampled_2d", "texture_storage_1d", "texture_storage_2d", "texture_storage_2d_array", "texture_storage_3d"];
const WGSL_WORDS: &[&str] = &["function", "private", "workgroup", "uniform", "storage", "read", "write", "read_write"];
/// Built-in functions with their arguments.
pub const WGSL_FUNCTIONS: &[(&str, &str)] = &[("abs", "x"), ("acos", "x"), ("acosh", "x"), ("all", "bools"), ("any", "bools"), ("arrayLength", "pointer"), ("asin", "x"), ("asinh", "x"), ("atan", "x"), ("atan2", "y, x"), ("atanh", "x"), ("bitcast", "x"), ("ceil", "x"), ("clamp", "x, low, high"), ("cos", "x"), ("cosh", "x"), ("countLeadingZeros", "x"), ("countOneBits", "x"), ("countTrailingZeros", "x"), ("cross", "a, b"), ("degrees", "radians"), ("determinant", "m"), ("distance", "a, b"), ("dot", "a, b"), ("dpdx", "x"), ("dpdxCoarse", "x"), ("dpdxFine", "x"), ("dpdy", "x"), ("dpdyCoarse", "x"), ("dpdyFine", "x"), ("exp", "x"), ("exp2", "x"), ("extractBits", "x, offset, count"), ("faceForward", "n, i, reference"), ("firstLeadingBit", "x"), ("firstTrailingBit", "x"), ("floor", "x"), ("fma", "a, b, c"), ("fract", "x"), ("frexp", "x"), ("fwidth", "x"), ("fwidthCoarse", "x"), ("fwidthFine", "x"), ("insertBits", "x, bits, offset, count"), ("inverseSqrt", "x"), ("ldexp", "x, exponent"), ("length", "v"), ("log", "x"), ("log2", "x"), ("max", "a, b"), ("min", "a, b"), ("mix", "a, b, amount"), ("modf", "x"), ("normalize", "v"), ("pack2x16float", "v"), ("pack4x8snorm", "v"), ("pack4x8unorm", "v"), ("pow", "x, power"), ("quantizeToF16", "x"), ("radians", "degrees"), ("reflect", "direction, normal"), ("refract", "direction, normal, ratio"), ("reverseBits", "x"), ("round", "x"), ("saturate", "x"), ("select", "when_false, when_true, condition"), ("sign", "x"), ("sin", "x"), ("sinh", "x"), ("smoothstep", "low, high, x"), ("sqrt", "x"), ("step", "edge, x"), ("tan", "x"), ("tanh", "x"), ("textureDimensions", "texture"), ("textureGather", "channel, texture, sampler, uv"), ("textureLoad", "texture, pixel, level"), ("textureNumLayers", "texture"), ("textureNumLevels", "texture"), ("textureSample", "texture, sampler, uv"), ("textureSampleBias", "texture, sampler, uv, bias"), ("textureSampleCompare", "texture, sampler, uv, depth"), ("textureSampleGrad", "texture, sampler, uv, ddx, ddy"), ("textureSampleLevel", "texture, sampler, uv, level"), ("textureStore", "texture, pixel, value"), ("transpose", "m"), ("trunc", "x"), ("unpack2x16float", "x"), ("unpack4x8snorm", "x"), ("unpack4x8unorm", "x")];
pub const PY_KEYWORDS: &[&str] = &["and", "as", "assert", "break", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while"];
pub const PY_GLOBALS: &[(&str, &str)] = &[("me", "the operator this runs in"), ("absTime", "clock that never stops"), ("timeline", "the timeline"), ("root", "the top of the project"), ("mouse", "mouse position and buttons"), ("project", "this project"), ("math", "maths functions"), ("random", "random numbers"), ("pi", "3.14159")];
/// Names a shader gets from the program around it.
pub const SHADER_NAMES: &[&str] = &["u", "p", "M", "S", "in0", "in1", "in2", "in3", "prev", "s_clamp", "s_repeat", "color_map", "env_map", "smp"];

fn py_builtin(w: &str) -> bool { crate::py::NATIVES.contains(&w) || crate::py::CALLABLE.contains(&w) }
fn number(s: &[u8]) -> usize {
    let mut i = 0; let hex = s.len() > 1 && s[0] == b'0' && matches!(s[1], b'x' | b'X');
    while i < s.len() { let c = s[i]; if c.is_ascii_alphanumeric() || c == b'_' || (c == b'.' && !hex) || (!hex && matches!(c, b'+' | b'-') && i > 0 && matches!(s[i - 1], b'e' | b'E') && s.get(i + 1).is_some_and(u8::is_ascii_digit)) { i += 1; } else { break; } } i
}
/// Colours of every line. Shader helpers known to the program are passed as `helpers`.
#[cfg(test)] pub fn highlight(lang: Lang, text: &str, helpers: &[String]) -> Vec<Vec<Tok>> { let mut c = Colours::default(); c.update(lang, text, helpers); c.toks }
/// The colours of a text, brought up to date by looking only at the lines that changed.
#[derive(Default)] pub struct Colours { pub toks: Vec<Vec<Tok>>, ends: Vec<(St, bool)>, text: String, lang: Option<Lang>, own: Vec<String> }
impl Colours {
    pub fn clear(&mut self) { self.lang = None; }
    pub fn update(&mut self, lang: Lang, text: &str, helpers: &[String]) {
    // Structures named anywhere in the text count as types.
    let mut own: Vec<&str> = vec![]; if lang == Lang::Wgsl { for w in ["struct ", "alias "] { own.extend(text.match_indices(w).filter_map(|(i, _)| text[i + w.len()..].split(|c| !word_char(c)).next()).filter(|s| !s.is_empty())); } }
    let (mut head, mut tail) = (0, 0);
    if self.lang == Some(lang) && self.own.iter().eq(own.iter()) {
        let (a, b) = (self.text.as_bytes(), text.as_bytes()); let s = same(a, b); let m = a.len().min(b.len()) - s; let e = same_end(&a[a.len() - m..], &b[b.len() - m..]);
        // Whole lines that are equal at both ends; the one after a changed line break is not.
        head = count(&b[..s]); tail = count(&b[b.len() - e..]).min(self.toks.len().saturating_sub(head + 1));
    }
    let old = std::mem::take(&mut self.toks); let was = std::mem::take(&mut self.ends); let n = count(text.as_bytes()) + 1; let mut left = old.into_iter(); let mut out: Vec<Vec<Tok>> = left.by_ref().take(head).collect(); let mut ends = was[..head].to_vec(); let mut skip = was.len() - head;
    let (mut st, mut first) = ends.last().copied().unwrap_or((St::Code, true)); let at = text.as_bytes().iter().enumerate().filter(|x| *x.1 == b'\n').nth(head.wrapping_sub(1)).map_or(0, |x| x.0 + 1); let at = if head == 0 { 0 } else { at };
    for l in text[at..].split('\n') {
        // Back in step with the old colours: the rest is unchanged.
        let rest = n - out.len(); if rest <= tail && rest < was.len() + (head == 0) as usize && ends.last().copied().unwrap_or((St::Code, true)) == was.len().checked_sub(rest + 1).map_or((St::Code, true), |i| was[i]) { while skip > rest { left.next(); skip -= 1; } out.extend(left); ends.extend_from_slice(&was[was.len() - rest..]); break; }
        let mut o = vec![];
        match lang { Lang::Wgsl => wgsl(l, &mut st, &mut o, helpers, &own), Lang::Py => python(l, &mut st, &mut o), Lang::Json => json(l, &mut o), Lang::Table => table(l, first, &mut o), Lang::Template => braces(l, 0, &mut o), Lang::Plain => {} }
        first &= l.trim().is_empty() || l.starts_with('#'); out.push(o); ends.push((st, first));
    }
    self.own = own.into_iter().map(String::from).collect(); self.lang = Some(lang); self.text.clear(); self.text += text; self.toks = out; self.ends = ends;
    }
}
fn count(b: &[u8]) -> usize { b.iter().filter(|b| **b == b'\n').count() }
fn same(a: &[u8], b: &[u8]) -> usize { let mut n = 0; for (x, y) in a.chunks(256).zip(b.chunks(256)) { if x != y { break; } n += x.len(); } n + a[n..].iter().zip(&b[n..]).take_while(|(x, y)| x == y).count() }
fn same_end(a: &[u8], b: &[u8]) -> usize { let mut n = 0; for (x, y) in a.rchunks(256).zip(b.rchunks(256)) { if x != y { break; } n += x.len(); } n + a[..a.len() - n].iter().rev().zip(b[..b.len() - n].iter().rev()).take_while(|(x, y)| x == y).count() }
fn wgsl(l: &str, st: &mut St, o: &mut Vec<Tok>, helpers: &[String], own: &[&str]) {
    let s = l.as_bytes(); let mut i = 0; let mut last = ""; let mut open = None;
    while i < s.len() {
        if let St::Block(d) = st {
            let a = open.take().unwrap_or(i); while i < s.len() { if s[i..].starts_with(b"*/") { i += 2; *d -= 1; if *d == 0 { break; } } else if s[i..].starts_with(b"/*") { i += 2; *d += 1; } else { i += 1; } }
            if *d == 0 { *st = St::Code; } o.push(Tok { a, b: i, hue: Hue::Comment }); continue;
        }
        let a = i; let c = l[i..].chars().next().unwrap();
        if c.is_whitespace() { i += c.len_utf8(); continue; }
        if s[i..].starts_with(b"//") { o.push(Tok { a, b: s.len(), hue: Hue::Comment }); return; }
        if s[i..].starts_with(b"/*") { *st = St::Block(1); open = Some(i); i += 2; if i == s.len() { o.push(Tok { a, b: i, hue: Hue::Comment }); } continue; }
        if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(u8::is_ascii_digit)) { i += number(&s[i..]); o.push(Tok { a, b: i, hue: Hue::Number }); continue; }
        if c == '@' { i += 1; i += l[i..].find(|c| !word_char(c)).unwrap_or(s.len() - i); o.push(Tok { a, b: i, hue: Hue::Attribute }); last = "@"; continue; }
        if word_char(c) {
            i += l[i..].find(|c| !word_char(c)).unwrap_or(s.len() - i); let w = &l[a..i]; let call = l[i..].trim_start().starts_with('('); let member = last == ".";
            let hue = if member { Hue::Name } else if WGSL_KEYWORDS.contains(&w) { Hue::Keyword } else if matches!(w, "true" | "false" | "PI" | "TAU") { Hue::Constant } else if WGSL_TYPES.contains(&w) || own.contains(&w) || (w == "F" || w == "V") { Hue::Type }
                else if last == "fn" { Hue::Function } else if call && (WGSL_FUNCTIONS.iter().any(|f| f.0 == w) || helpers.iter().any(|h| h == w)) { Hue::Builtin } else if w == "bitcast" { Hue::Builtin } else if call { Hue::Function } else if SHADER_NAMES.contains(&w) && l[i..].trim_start().starts_with(['.', ',', ')']) { Hue::Constant } else if WGSL_WORDS.contains(&w) && l[..a].trim_end().ends_with(['<', ',']) { Hue::Keyword } else { Hue::Text };
            if hue != Hue::Text { o.push(Tok { a, b: i, hue }); } last = w; continue;
        }
        i += c.len_utf8(); last = &l[a..i]; if c.is_ascii_punctuation() && !"(){}[],;.".contains(c) { o.push(Tok { a, b: i, hue: Hue::Operator }); }
    }
}
/// The end of a string's content on this line, and whether it closes here.
fn quote_end(s: &[u8], mut i: usize, q: u8, triple: bool) -> (usize, bool) {
    while i < s.len() { if s[i] == b'\\' { i = (i + 2).min(s.len()); } else if s[i] == q && (!triple || (s.get(i + 1) == Some(&q) && s.get(i + 2) == Some(&q))) { return (i + if triple { 3 } else { 1 }, true); } else { i += 1; } } (s.len(), false)
}
fn python(l: &str, st: &mut St, o: &mut Vec<Tok>) {
    let s = l.as_bytes(); let mut i = 0; let mut last = "";
    let string = |o: &mut Vec<Tok>, a: usize, b: usize, f: bool| if f { let n = o.len(); braces(&l[..b], a, o); let v = o.split_off(n); let mut p = a; for t in v { if t.a > p { o.push(Tok { a: p, b: t.a, hue: Hue::Text2 }); } p = t.b; o.push(t); } if p < b { o.push(Tok { a: p, b, hue: Hue::Text2 }); } } else if b > a { o.push(Tok { a, b, hue: Hue::Text2 }) };
    while i < s.len() {
        if let St::Quote(q, f) = *st { let (e, done) = quote_end(s, i, q, true); string(o, i, e, f); i = e; if done { *st = St::Code; } continue; }
        let a = i; let c = l[i..].chars().next().unwrap();
        if c.is_whitespace() { i += c.len_utf8(); continue; }
        if c == '#' { o.push(Tok { a, b: s.len(), hue: Hue::Comment }); return; }
        if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(u8::is_ascii_digit)) { i += number(&s[i..]); o.push(Tok { a, b: i, hue: Hue::Number }); continue; }
        let mut w = ""; if word_char(c) { i += l[i..].find(|c| !word_char(c)).unwrap_or(s.len() - i); w = &l[a..i]; }
        if let Some(q @ (b'"' | b'\'')) = s.get(i).copied() && (w.is_empty() && a == i || matches!(w.to_ascii_lowercase().as_str(), "r" | "f" | "b" | "u" | "rf" | "fr")) {
            let f = w.to_ascii_lowercase().contains('f'); let triple = s.get(i + 1) == Some(&q) && s.get(i + 2) == Some(&q); let (e, done) = quote_end(s, i + if triple { 3 } else { 1 }, q, triple); string(o, a, e, f); if triple && !done { *st = St::Quote(q, f); } i = e; last = "'"; continue;
        }
        if !w.is_empty() {
            let call = l[i..].trim_start().starts_with('('); let member = last == ".";
            let hue = if member { if call { Hue::Function } else { Hue::Name } } else if PY_KEYWORDS.contains(&w) { Hue::Keyword } else if matches!(w, "True" | "False" | "None") { Hue::Constant } else if last == "def" { Hue::Function } else if PY_GLOBALS.iter().any(|g| g.0 == w) { Hue::Type } else if call && py_builtin(w) { Hue::Builtin } else if call { Hue::Function } else { Hue::Text };
            if hue != Hue::Text { o.push(Tok { a, b: i, hue }); } last = w; continue;
        }
        i += c.len_utf8(); last = &l[a..i]; if c.is_ascii_punctuation() && !"(){}[],;.:".contains(c) { o.push(Tok { a, b: i, hue: if c == '@' { Hue::Attribute } else { Hue::Operator } }); }
    }
}
/// `{expressions}` inside text, looking from byte `from` on.
fn braces(l: &str, from: usize, o: &mut Vec<Tok>) {
    let s = l.as_bytes(); let mut i = from;
    while i < s.len() { if s[i] == b'{' { if s.get(i + 1) == Some(&b'{') { i += 2; continue; } let e = l[i..].find('}').map_or(s.len(), |e| i + e + 1); o.push(Tok { a: i, b: e, hue: Hue::Name }); i = e; } else { i += 1; } }
}
fn json(l: &str, o: &mut Vec<Tok>) {
    let s = l.as_bytes(); let mut i = 0;
    while i < s.len() { let a = i; match s[i] {
        b'"' => { i = quote_end(s, i + 1, b'"', false).0; o.push(Tok { a, b: i, hue: if l[i..].trim_start().starts_with(':') { Hue::Name } else { Hue::Text2 } }); }
        b'0'..=b'9' | b'-' => { i += 1; i += number(&s[i..]); o.push(Tok { a, b: i, hue: Hue::Number }); }
        b'a'..=b'z' => { while i < s.len() && s[i].is_ascii_alphanumeric() { i += 1; } if matches!(&l[a..i], "true" | "false" | "null") { o.push(Tok { a, b: i, hue: Hue::Constant }); } } _ => i += 1 } }
}
fn table(l: &str, head: bool, o: &mut Vec<Tok>) {
    if l.starts_with('#') { o.push(Tok { a: 0, b: l.len(), hue: Hue::Comment }); return; }
    let sep = if l.contains('\t') { '\t' } else { ',' }; let mut a = 0;
    for (k, c) in l.split(sep).enumerate() { let b = a + c.len(); let t = c.trim(); let hue = if head { Hue::Keyword } else if t.parse::<f64>().is_ok() { Hue::Number } else if k == 0 { Hue::Name } else { Hue::Text2 }; if !t.is_empty() { o.push(Tok { a, b, hue }); } if b < l.len() { o.push(Tok { a: b, b: b + 1, hue: Hue::Operator }); } a = b + 1; }
}

// ----- colours -----
/// Text colours for one theme, all readable on the editor's background.
#[derive(Clone, PartialEq)] pub struct Palette { hues: [Color32; 12], pub ground: Color32, pub gutter: Color32 }
/// How much of the glass the editor's own background covers.
const GROUND: f32 = 0.66;
/// The darkest and lightest things the editor's background can end up as, whatever is behind the glass.
fn grounds(t: &Theme) -> [Color32; 3] { [t.background.c().to_opaque(), Color32::BLACK, Color32::WHITE].map(|b| b.blend(t.panel.fade(t.glass_opacity)).blend(t.background.fade(GROUND))) }
fn worst(t: &Theme, c: Color32) -> f32 { grounds(t).into_iter().map(|g| contrast(c, g)).fold(f32::MAX, f32::min) }
/// `c` made lighter or darker until it can be read.
fn readable(t: &Theme, c: Color32, min: f32) -> Color32 {
    let c = c.to_opaque(); let to = if worst(t, Color32::WHITE) > worst(t, Color32::BLACK) { Color32::WHITE } else { Color32::BLACK };
    (0..=20).map(|i| c.lerp_to_gamma(to, i as f32 / 20.0)).find(|c| worst(t, *c) >= min).unwrap_or(to)
}
impl Palette {
    pub fn new(t: &Theme) -> Palette {
        let mix = |a: Rgba, b: Rgba, k: f32| a.c().to_opaque().lerp_to_gamma(b.c().to_opaque(), k); let g = t.background;
        let hues = [t.text.c(), t.family_component.c(), t.family_signal.c(), t.accent.c(), mix(t.accent, t.text, 0.45), t.family_image.c(), t.family_mesh.c(), mix(t.text_dim, g, 0.42), t.family_data.c(), mix(t.text_dim, t.accent, 0.35), t.family_material.c(), mix(t.family_signal, t.text, 0.55)];
        Palette { hues: hues.map(|c| readable(t, c, 4.5)), ground: g.fade(GROUND), gutter: readable(t, mix(t.text_dim, g, 0.5), 3.0) }
    }
    pub fn of(&self, h: Hue) -> Color32 { self.hues[h as usize] }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spans(lang: Lang, t: &str) -> Vec<(String, Hue)> { let h = highlight(lang, t, &["perlin".into()]); t.split('\n').zip(h).flat_map(|(l, v)| v.into_iter().map(|t| (l[t.a..t.b].to_string(), t.hue)).collect::<Vec<_>>()).collect() }
    #[track_caller] fn has(lang: Lang, t: &str, w: &[(&str, Hue)]) { let s = spans(lang, t); for (w, h) in w { assert!(s.iter().any(|x| x.0 == *w && x.1 == *h), "{w} should be {h:?} in {s:?}"); } }
    /// Pieces are in order, do not overlap and never split a character.
    fn sound(lang: Lang, t: &str) { let h = highlight(lang, t, &[]); assert_eq!(h.len(), t.split('\n').count()); for (l, v) in t.split('\n').zip(&h) { let mut p = 0; for t in v { assert!(t.a >= p && t.b > t.a && t.b <= l.len(), "{lang:?} {l:?} {v:?}"); assert!(l.is_char_boundary(t.a) && l.is_char_boundary(t.b)); p = t.b; } } }

    #[test] fn wgsl_pieces() {
        has(Lang::Wgsl, "@fragment fn fs(v: V) -> @location(0) vec4f { let a = 1.5e-3 + foo(u.time); // hi", &[("@fragment", Hue::Attribute), ("fn", Hue::Keyword), ("fs", Hue::Function), ("vec4f", Hue::Type), ("1.5e-3", Hue::Number), ("foo", Hue::Function), ("u", Hue::Constant), ("time", Hue::Name), ("// hi", Hue::Comment), ("+", Hue::Operator), ("->", Hue::Operator)].map(|x| if x.0 == "->" { (">", Hue::Operator) } else { x }));
        has(Lang::Wgsl, "struct Ray { o: vec3<f32> }\nvar r: Ray; let x = sin(perlin(q)) + 0xffu; true", &[("Ray", Hue::Type), ("sin", Hue::Builtin), ("perlin", Hue::Builtin), ("0xffu", Hue::Number), ("true", Hue::Constant)]);
        let s = spans(Lang::Wgsl, "a /* x /* y */\n z */ if /**/ b /* c"); assert_eq!(s, [("/* x /* y */".to_string(), Hue::Comment), (" z */".into(), Hue::Comment), ("if".into(), Hue::Keyword), ("/**/".into(), Hue::Comment), ("/* c".into(), Hue::Comment)]);
    }
    #[test] fn python_pieces() {
        has(Lang::Py, "def go(x):\n  me.par.zoom = f'{x:.2f} a' + \"b\\\"c\" # end\n  print(op('a'), None, 3)", &[("def", Hue::Keyword), ("go", Hue::Function), ("me", Hue::Type), ("par", Hue::Name), ("{x:.2f}", Hue::Name), (" a'", Hue::Text2), ("\"b\\\"c\"", Hue::Text2), ("# end", Hue::Comment), ("print", Hue::Builtin), ("op", Hue::Builtin), ("'a'", Hue::Text2), ("None", Hue::Constant), ("3", Hue::Number)]);
        let s = spans(Lang::Py, "a = '''one\ntwo # no\n''' if b"); assert_eq!(s[1..], [("'''one".to_string(), Hue::Text2), ("two # no".into(), Hue::Text2), ("'''".into(), Hue::Text2), ("if".into(), Hue::Keyword)]);
    }
    #[test] fn data_pieces() {
        has(Lang::Json, "{\"a\": [\"b\", -1.5e3, null]}", &[("\"a\"", Hue::Name), ("\"b\"", Hue::Text2), ("-1.5e3", Hue::Number), ("null", Hue::Constant)]); has(Lang::Table, "name,value\nx,1.5", &[("name", Hue::Keyword), ("x", Hue::Name), ("1.5", Hue::Number)]); has(Lang::Template, "a {b} c", &[("{b}", Hue::Name)]);
    }
    #[test] fn languages_are_recognised() {
        for (ty, t, l) in [("shader", "", Lang::Wgsl), ("on_frame", "", Lang::Py), ("text", "fn image(uv: vec2f) -> vec4f {", Lang::Wgsl), ("text", "[1, 2]", Lang::Json), ("text", "def onStart():", Lang::Py), ("text", "hello there", Lang::Plain), ("table", "", Lang::Table), ("text", "a\tb", Lang::Table), ("text", "", Lang::Plain)] { assert_eq!(Lang::guess(ty, t), l, "{ty} {t}"); }
    }
    #[test] fn real_files() {
        let mut n = 0; for f in std::fs::read_dir("examples/atlas").unwrap().flatten().chain(std::fs::read_dir("src/shaders").unwrap().flatten()) { if !f.path().is_file() { continue; } let Ok(t) = std::fs::read_to_string(f.path()) else { continue }; let t: String = t.chars().take(60_000).collect(); for l in Lang::ALL { sound(l, &t); } n += 1; } assert!(n > 5);
        for t in [crate::ops::image::SHADER_TEMPLATE, crate::ops::comp::MATERIAL_TEMPLATE, include_str!("../../shaders/prelude.wgsl"), include_str!("../../shaders/scene.wgsl")] { let s = spans(Lang::Wgsl, t); for h in [Hue::Keyword, Hue::Type, Hue::Number, Hue::Builtin, Hue::Comment, Hue::Function] { assert!(s.iter().any(|x| x.1 == h), "{h:?}"); } }
        for d in crate::ops::all().iter().filter(|d| !d.text.is_empty()) { let l = Lang::guess(d.ty, d.text); sound(l, d.text); if d.text.contains("def ") { assert_eq!(l, Lang::Py, "{}", d.ty); } }
    }
    #[test] fn odd_text_is_safe() { for t in ["'", "\"\\", "'''", "f'{", "/*", "/*/", "*/", "0x", "1e", "@", "é@é", "👨‍👩‍👧 // 👍🏽", "\\", "f\"{é", "{{", "\"é\\é", "-", "\t,\t", "r'é", ".5.", "/* é"] { for l in Lang::ALL { sound(l, t); sound(l, &format!("{t}\n{t}é")); } } }
    #[test] fn every_bundled_theme_is_readable() {
        for t in Theme::presets() { let p = Palette::new(&t); for c in p.hues { assert!(worst(&t, c) >= 4.5, "{} {:?} {}", t.name, c, worst(&t, c)); } assert!(worst(&t, p.gutter) >= 3.0);
            let d = |a: Hue, b: Hue| { let (a, b) = (p.of(a), p.of(b)); (0..3).map(|i| a[i].abs_diff(b[i]) as u32).sum::<u32>() }; for (a, b) in [(Hue::Keyword, Hue::Text), (Hue::Keyword, Hue::Comment), (Hue::Text2, Hue::Text), (Hue::Comment, Hue::Text), (Hue::Number, Hue::Text2), (Hue::Type, Hue::Keyword)] { assert!(d(a, b) > 40, "{}: {a:?} and {b:?} look alike", t.name); } }
    }
    #[test] fn changed_lines_give_the_same_colours_as_starting_over() {
        const BITS: [&str; 12] = ["/*", "*/", "\n", "'''", "'", "struct Q {", "// x", "fn a(", "1.5", "\n\n", "#", "é"]; let mut s = 12345u64; let mut n = |m: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 20) as usize % m };
        for lang in Lang::ALL { let mut t = crate::ops::image::SHADER_TEMPLATE.to_string(); let mut c = Colours::default(); for i in 0..1500 {
            let mut a = n(t.len() + 1); while !t.is_char_boundary(a) { a -= 1; } if n(3) == 0 { let mut b = (a + n(30)).min(t.len()); while !t.is_char_boundary(b) { b -= 1; } t.replace_range(a..b.max(a), ""); } else { t.insert_str(a, BITS[n(12)]); } if n(200) == 0 { t.clear(); }
            c.update(lang, &t, &[]); assert_eq!(c.toks, highlight(lang, &t, &[]), "{lang:?} step {i}: {t:?}"); } }
    }
    #[test] fn big_files_are_quick() { let t = include_str!("../../shaders/prelude.wgsl").repeat(80); assert!(t.lines().count() > 4500); let s = std::time::Instant::now(); let n = highlight(Lang::Wgsl, &t, &[]).len(); let ms = s.elapsed().as_secs_f32() * 1000.0; println!("{n} lines highlighted in {ms:.1} ms"); assert!(ms < 400.0); }
}
