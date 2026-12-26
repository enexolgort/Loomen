//! What the code editor knows about the text: suggestions while typing, and where errors are.
use super::buffer::{Buffer, word_char};
use super::syntax::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum What { Param, Helper, Function, Type, Keyword, Word, Op, Member }
impl What { pub fn name(self) -> &'static str { match self { What::Param => "parameter", What::Helper => "helper", What::Function => "function", What::Type => "type", What::Keyword => "keyword", What::Word => "word", What::Op => "operator", What::Member => "member" } } }
/// One suggestion. `args` is None for things that are not called.
#[derive(Clone, Debug, PartialEq)] pub struct Item { pub label: String, pub what: What, pub args: Option<String>, pub note: String }
impl Item {
    fn new(label: impl Into<String>, what: What, note: impl Into<String>) -> Item { Item { label: label.into(), what, args: None, note: note.into() } }
    fn call(label: impl Into<String>, what: What, args: impl Into<String>, note: impl Into<String>) -> Item { Item { args: Some(args.into()), ..Item::new(label, what, note) } }
}
/// The project around the text being edited.
pub trait World {
    /// Parameters of an operator, or of the edited one for "": name and label.
    fn params(&self, op: &str) -> Vec<(String, String)>;
    /// Operators that can be named from here, with their type.
    fn ops(&self) -> Vec<(String, String)>;
    /// WGSL placed before the user's code.
    fn prelude(&self) -> String;
}
#[cfg(test)] pub struct Nowhere;
#[cfg(test)] impl World for Nowhere { fn params(&self, _: &str) -> Vec<(String, String)> { vec![] } fn ops(&self) -> Vec<(String, String)> { vec![] } fn prelude(&self) -> String { String::new() } }

/// What a piece of WGSL declares.
#[derive(Default, Debug)] pub struct Decls { pub fns: Vec<(String, String, String)>, pub structs: Vec<(String, Vec<(String, String)>)>, pub vars: Vec<(String, String)>, pub consts: Vec<String> }
fn ident(s: &str) -> &str { &s[..s.find(|c| !word_char(c)).unwrap_or(s.len())] }
/// Split at commas that are not inside brackets.
fn fields(s: &str) -> Vec<(String, String)> {
    let (mut d, mut a, mut v) = (0, 0, vec![]); for (i, c) in s.char_indices().chain([(s.len(), ',')]) { match c { '<' | '(' => d += 1, '>' | ')' => d -= 1, ',' if d <= 0 => { v.push(&s[a..i]); a = i + 1; } _ => {} } }
    v.into_iter().filter_map(|f| { let f = f.trim(); let f = if f.starts_with('@') { f.rsplit_once(") ").map_or(f, |x| x.1) } else { f }; let (n, t) = f.split_once(':')?; Some((n.trim().to_string(), t.trim().to_string())) }).collect()
}
pub fn declarations(t: &str) -> Decls {
    let mut d = Decls::default(); let t: String = t.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let at = |w: &str| t.match_indices(w).filter(|(i, _)| *i == 0 || !t[..*i].ends_with(word_char)).map(|(i, _)| i + w.len()).collect::<Vec<_>>();
    for i in at("fn ") { let r = &t[i..]; let n = ident(r); let Some(a) = r[n.len()..].trim_start().strip_prefix('(') else { continue }; let mut k = 1; let Some(e) = a.find(|c| { k += match c { '(' => 1, ')' => -1, _ => 0 }; k == 0 }) else { continue };
        let f = fields(&a[..e]); let ret = a[e + 1..].split('{').next().unwrap_or("").trim(); if !n.is_empty() { d.fns.push((n.into(), f.iter().map(|(n, t)| format!("{n}: {t}")).collect::<Vec<_>>().join(", "), ret.into())); } d.vars.extend(f); }
    for i in at("struct ") { let r = &t[i..]; let n = ident(r); let Some((a, b)) = r.find('{').and_then(|a| Some((a + 1, r[a..].find('}')? + a))) else { continue }; if !n.is_empty() { d.structs.push((n.into(), fields(&r[a..b]))); } }
    for i in at("const ") { let n = ident(&t[i..]); if !n.is_empty() { d.consts.push(n.into()); } }
    for w in ["let ", "var ", "var<uniform> ", "var<private> "] { for i in at(w) { let r = &t[i..]; let n = ident(r); let ty = r[n.len()..].split([';', '=', '\n']).next().unwrap_or("").trim().trim_start_matches(':').trim(); let ty = if ty.is_empty() { r[n.len()..].trim_start().trim_start_matches('=').trim_start().split('(').next().map(ident).unwrap_or("") } else { ty }; if !n.is_empty() { d.vars.push((n.into(), ty.into())); } } }
    d
}

const OP_MEMBERS: &[(&str, &str, Option<&str>)] = &[("par", "its parameters", None), ("name", "its name", None), ("path", "where it is", None), ("text", "its text", None), ("type", "operator type", None), ("family", "image, signal, mesh...", None), ("children", "operators inside", None), ("inputs", "operators wired in", None), ("outputs", "operators it feeds", None), ("panel", "live panel values", None), ("display", "shown in the background", None), ("bypass", "switched off", None), ("comment", "its comment", None), ("error", "its error, or None", None), ("cookTime", "milliseconds", None), ("digits", "number at the end of the name", None), ("x", "position", None), ("y", "position", None), ("width", "image width", None), ("height", "image height", None), ("numRows", "table rows", None), ("numCols", "table columns", None), ("numChans", "signal channels", None), ("numSamples", "samples per channel", None), ("chans", "signal channels", None), ("numPoints", "mesh points", None), ("numPrims", "mesh faces", None),
    ("op", "find an operator from here", Some("path")), ("ops", "find several", Some("pattern")), ("parent", "the component it is in", Some("")), ("create", "add an operator inside", Some("type, name")), ("copy", "copy an operator in here", Some("op, name")), ("destroy", "delete it", Some("")), ("connect", "wire an operator in", Some("op, input")), ("setInput", "wire an input", Some("input, op")), ("store", "remember a value", Some("name, value")), ("fetch", "recall a value", Some("name, default")), ("cook", "work again now", Some("")), ("run", "call a function in its script", Some("function")), ("sample", "colour at a place", Some("u, v")), ("row", "cells of a row", Some("row")), ("col", "cells of a column", Some("column")), ("appendRow", "add a row", Some("cells")), ("appendCol", "add a column", Some("cells")), ("deleteRow", "remove a row", Some("row")), ("clear", "empty it", Some("")), ("write", "add text", Some("text")), ("click", "press a button", Some("")), ("save", "write an image file", Some("file")), ("addParameter", "add a parameter", Some("name, kind"))];
const PAR_MEMBERS: &[(&str, &str, Option<&str>)] = &[("val", "value", None), ("expr", "expression", None), ("name", "name", None), ("label", "label", None), ("default", "default value", None), ("options", "menu choices", None), ("owner", "its operator", None), ("eval", "value now", Some("")), ("pulse", "press it", Some("")), ("reset", "back to default", Some(""))];
const TIMELINE: &[&str] = &["frame", "seconds", "fps", "start", "end", "playing", "bpm", "beat", "fraction", "play()", "pause()"];
const MATH: &[&str] = &["sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sqrt", "exp", "log", "log2", "log10", "floor", "ceil", "fmod", "hypot", "pow", "degrees", "radians"];

/// Suggestions for a cursor, and how many characters of them are typed already. `asked` is true for Ctrl+Space.
pub fn suggest(b: &Buffer, w: &dyn World, inside: Option<Hue>, asked: bool) -> (usize, Vec<Item>) {
    let p = b.main().head; let line = &b.text()[b.start(b.line_of(p))..p]; let pre = &line[line.trim_end_matches(word_char).len()..]; let before = &line[..line.len() - pre.len()];
    let n = pre.chars().count(); let none = (n, vec![]); if inside == Some(Hue::Comment) || pre.starts_with(|c: char| c.is_ascii_digit()) { return none; }
    let v = match b.lang {
        Lang::Wgsl => { if inside.is_some() || (n == 0 && !asked && !before.ends_with('.')) { return none; } wgsl(b, w, before) }
        Lang::Py => {
            if let Some((q, open)) = open_string(line) { // names of operators and types inside op('...') and create('...')
                let call = before_call(open); let typed = &line[q..]; let k = typed.chars().count(); let list = match call { "op" | "ops" | "connect" => w.ops().into_iter().map(|(n, t)| Item::new(n, What::Op, t)).collect(), "create" => crate::ops::all().iter().map(|d| Item::new(d.ty, What::Op, d.help)).collect(), _ => return none };
                return (k, rank(list, typed));
            }
            if inside.is_some() || (n == 0 && !asked && !before.ends_with('.')) { return none; } python(b, w, before, asked || n > 0)
        }
        Lang::Json | Lang::Table | Lang::Template | Lang::Plain => { if !asked { return none; } words(b, pre) }
    };
    (n, rank(v, pre))
}
/// The start of the string `line` ends inside of, and what comes before its quote.
fn open_string(line: &str) -> Option<(usize, &str)> {
    let mut q: Option<(char, usize)> = None; let mut esc = false;
    for (i, c) in line.char_indices() { match q { Some((k, _)) => if esc { esc = false } else if c == '\\' { esc = true } else if c == k { q = None }, None => match c { '\'' | '"' => q = Some((c, i)), '#' => return None, _ => {} } } } q.map(|(_, i)| (i + 1, &line[..i]))
}
fn before_call(s: &str) -> &str { let s = s.trim_end().strip_suffix('(').unwrap_or("").trim_end(); &s[s.trim_end_matches(word_char).len()..] }
fn words(b: &Buffer, typing: &str) -> Vec<Item> {
    let mut seen = std::collections::HashSet::new(); let mut v = vec![]; let p = b.main().head; let own = (p - typing.len().min(p), p);
    let mut i = 0; for w in b.text().split(|c| !word_char(c)) { let a = i; i = a + w.len() + b.text()[a + w.len()..].chars().next().map_or(0, char::len_utf8); if w.len() >= 3 && !(a <= own.1 && a + w.len() >= own.0) && !w.starts_with(|c: char| c.is_ascii_digit()) && seen.insert(w) { v.push(Item::new(w, What::Word, "")); if v.len() > 4000 { break; } } } v
}
fn wgsl(b: &Buffer, w: &dyn World, before: &str) -> Vec<Item> {
    let pre = declarations(&w.prelude()); let own = declarations(b.text()); let mut v = vec![];
    if let Some(l) = before.strip_suffix('.') {
        let l = l.trim_end(); let name = &l[l.trim_end_matches(word_char).len()..]; if name.is_empty() { return v; }
        if name == "p" { return w.params("").into_iter().map(|(n, l)| Item::new(n, What::Param, l)).collect(); }
        let ty = own.vars.iter().rev().chain(&pre.vars).find(|x| x.0 == name).map(|x| x.1.clone()).unwrap_or_default();
        if let Some(s) = own.structs.iter().chain(&pre.structs).find(|s| s.0 == ty) { v.extend(s.1.iter().filter(|f| !f.0.is_empty()).map(|(n, t)| Item::new(n, What::Member, t))); } return v;
    }
    for d in [&own, &pre] { let what = if std::ptr::eq(d, &own) { What::Function } else { What::Helper }; v.extend(d.fns.iter().filter(|f| !matches!(f.0.as_str(), "vs" | "vs_mesh" | "vs_line" | "vs_point" | "vs_shadow" | "model")).map(|(n, a, r)| Item::call(n, what, a, r))); v.extend(d.consts.iter().map(|c| Item::new(c, what, "constant"))); v.extend(d.structs.iter().map(|s| Item::new(&s.0, What::Type, "structure"))); }
    for (n, t) in &pre.vars { if SHADER_NAMES.contains(&n.as_str()) { v.push(Item::new(n, What::Helper, t)); } } if !w.params("").is_empty() && !pre.structs.iter().any(|s| s.0 == "Mat") { v.push(Item::new("p", What::Helper, "this operator's parameters")); }
    v.extend(WGSL_FUNCTIONS.iter().map(|(n, a)| Item::call(*n, What::Function, *a, ""))); v.extend(WGSL_TYPES.iter().map(|t| Item::new(*t, What::Type, ""))); v.extend(WGSL_KEYWORDS.iter().chain(&["true", "false"]).map(|t| Item::new(*t, What::Keyword, ""))); v.extend(words(b, "")); v
}
fn members(m: &[(&str, &str, Option<&str>)]) -> Vec<Item> { m.iter().map(|(n, d, a)| Item { args: a.map(String::from), ..Item::new(*n, What::Member, *d) }).collect() }
/// The operator that an expression such as `op('a')`, `me` or a variable stands for.
fn op_named(b: &Buffer, e: &str) -> Option<String> {
    let e = e.trim_end(); if e.ends_with("me") && !e[..e.len() - 2].ends_with(|c| word_char(c) || c == '.') { return Some(String::new()); }
    let quoted = |s: &str| -> Option<String> { let s = s.trim_end().strip_suffix(')')?.trim_end(); let q = s.chars().next_back().filter(|c| *c == '\'' || *c == '"')?; let s = &s[..s.len() - 1]; let a = s.rfind(q)?; matches!(before_call(&s[..a]), "op").then(|| s[a + 1..].to_string()) };
    if let Some(q) = quoted(e) { return Some(q); }
    let v = &e[e.trim_end_matches(word_char).len()..]; if v.is_empty() { return None; }
    b.text().lines().rev().find_map(|l| { let r = l.trim_start().strip_prefix(v)?.trim_start().strip_prefix('=')?.trim(); if r == "me" { Some(String::new()) } else { quoted(r) } })
}
fn python(b: &Buffer, w: &dyn World, before: &str, open: bool) -> Vec<Item> {
    if let Some(l) = before.strip_suffix('.') {
        let l = l.trim_end(); let name = &l[l.trim_end_matches(word_char).len()..]; let plain = |v: &[&str]| v.iter().map(|n| match n.strip_suffix("()") { Some(n) => Item::call(n, What::Member, "", ""), None => Item::new(*n, What::Member, "") }).collect::<Vec<_>>();
        if name == "par" && let Some(e) = l.strip_suffix("par").and_then(|l| l.strip_suffix('.')) { return op_named(b, e).map(|o| w.params(&o)).unwrap_or_default().into_iter().map(|(n, l)| Item::new(n, What::Param, l)).collect(); }
        if l.trim_end_matches(word_char).ends_with(".par.") { return members(PAR_MEMBERS); }
        return match name { "timeline" => plain(TIMELINE), "absTime" => plain(&["seconds", "frame", "delta", "fps"]), "mouse" => plain(&["x", "y", "left", "right", "middle"]), "project" => plain(&["folder", "quit()"]), "math" => { let mut v: Vec<Item> = MATH.iter().map(|n| Item::call(*n, What::Function, "x", "")).collect(); v.extend(plain(&["pi", "e", "tau", "inf"])); v } "random" => [("random", ""), ("uniform", "low, high"), ("randint", "low, high"), ("choice", "list")].map(|(n, a)| Item::call(n, What::Function, a, "")).into(), "panel" => plain(&["u", "v", "state"]),
            _ if name == "me" || name == "root" || op_named(b, l).is_some() || l.ends_with("parent()") => members(OP_MEMBERS), _ if open && !name.chars().all(|c| c.is_ascii_digit()) => members(OP_MEMBERS), _ => vec![] };
    }
    let mut v: Vec<Item> = PY_GLOBALS.iter().map(|(n, d)| Item::new(*n, What::Helper, *d)).collect();
    let host = |n: &str| match n { "op" => "path", "ops" => "pattern", "key" => "name", "run" => "code", "clamp" => "x, low, high", "lerp" | "mix" => "a, b, amount", "smoothstep" => "low, high, x", "remap" => "x, from_low, from_high, to_low, to_high", "noise" => "x, y, z", "range" => "count", "print" | "min" | "max" => "values", "parent" => "", _ => "x" };
    for (l, k) in [(crate::py::CALLABLE, What::Helper), (crate::py::NATIVES, What::Function)] { v.extend(l.iter().map(|n| Item::call(*n, k, host(n), ""))); }
    for l in b.text().lines() { if let Some(r) = l.trim_start().strip_prefix("def ") && let Some((n, a)) = r.split_once('(') { v.push(Item::call(n.trim(), What::Function, a.split(')').next().unwrap_or(""), "")); } }
    v.extend(PY_KEYWORDS.iter().chain(&["True", "False", "None"]).map(|k| Item::new(*k, What::Keyword, ""))); v.extend(words(b, "")); v
}
/// Keep what fits the typed letters, best first, without repeats.
fn rank(v: Vec<Item>, typed: &str) -> Vec<Item> {
    let low = typed.to_lowercase(); let mut seen = std::collections::HashSet::new(); let mut o: Vec<(u32, Item)> = vec![];
    for i in v {
        if i.label == typed && i.what == What::Word { continue; } let l = i.label.to_lowercase();
        let fit = if i.label.starts_with(typed) { 0 } else if l.starts_with(&low) { 1 } else if low.len() < 2 { continue } else if l.contains(&low) { 2 } else { let mut c = l.chars(); if low.len() > 2 && l.starts_with(&low[..low.chars().next().map_or(0, char::len_utf8)]) && low.chars().all(|k| c.any(|x| x == k)) { 3 } else { continue } };
        if seen.insert(i.label.clone()) { let kind = match i.what { What::Param | What::Helper | What::Op | What::Member => 0, What::Word => 2, _ => 1 }; o.push((fit * 4 + if typed.is_empty() { 0 } else { kind }, i)); }
    }
    o.sort_by_key(|x| x.0); o.truncate(200);
    // A finished word needs no list, and Enter should then start a new line.
    if !typed.is_empty() && o.first().is_some_and(|x| x.1.label == typed) && (o[0].1.args.is_none() || o.len() == 1) { return vec![]; } o.into_iter().map(|x| x.1).collect()
}

// ----- errors -----
/// An error, with its place in the text when it has one: line and column from one, length in characters.
#[derive(Clone, Debug, PartialEq)] pub struct Problem { pub line: Option<usize>, pub col: usize, pub len: usize, pub msg: String }
fn after_num(s: &str) -> Option<(usize, &str)> { let n = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()); Some((s[..n].parse().ok()?, &s[n..])) }
/// "line 3", "line 3:7" and "line 3 column 7".
fn place(s: &str) -> Option<(usize, usize, usize, usize)> {
    s.match_indices("line ").filter(|(i, _)| !s[..*i].ends_with(word_char)).find_map(|(i, _)| { let (l, r) = after_num(&s[i + 5..])?; let (c, r) = r.strip_prefix(':').or_else(|| r.strip_prefix(" column ")).and_then(after_num).unwrap_or((0, r)); Some((l, c, i, s.len() - r.len())) })
}
/// Find the places that an engine error talks about. Shader reports quote the code; scripts say "line 3: what".
pub fn problems(err: &str) -> Vec<Problem> {
    let ls: Vec<&str> = err.lines().collect(); let Some(first) = ls.first() else { return vec![] }; let mut v: Vec<Problem> = vec![];
    let head = first.split_once("rror: ").map_or(*first, |x| x.1).trim(); let why = ls.iter().find_map(|l| l.trim_start().strip_prefix("= ")).map(|s| s.trim_start_matches("note: ").trim());
    let quoted = ls.iter().filter_map(|l| l.split_once('│')).collect::<Vec<_>>();
    if !quoted.is_empty() {
        // A report on a whole function has one more column on the left for its bracket.
        let wide = quoted.iter().any(|(_, c)| c.chars().nth(1).is_some_and(|c| "╭│╰".contains(c))); let skip = if wide { 3 } else { 1 }; let mut line = 0;
        for (n, code) in &quoted {
            if let Ok(n) = n.trim().parse() { line = n; continue; } let c: Vec<char> = code.chars().collect(); let Some(a) = c.iter().position(|c| *c == '^') else { continue }; if line == 0 || c.contains(&'╰') { continue; }
            let len = c[a..].iter().take_while(|c| **c == '^').count(); let label: String = c[a + len..].iter().collect(); let label = label.trim(); if label.starts_with('^') || label.contains(" ^") { /* several marks on one line: the first is the place */ }
            let msg = if first.contains("validation") { why.unwrap_or(head).to_string() } else if label.is_empty() || label.contains('^') || label.contains("naga::") || head.contains(label) || label.starts_with("unknown") { head.to_string() } else { format!("{head} ({label})") };
            let p = Problem { line: Some(line), col: (a + 1).saturating_sub(skip).max(1), len, msg }; if !v.iter().any(|q| q.line == p.line && q.msg == p.msg) { v.push(p); }
        }
        if !v.is_empty() { v.truncate(8); return v; }
    }
    if let Some((l, c, a, b)) = ls.iter().find_map(|l| place(l)) {
        let msg = if ls.len() > 1 { why.filter(|_| first.contains("validation")).unwrap_or(head).to_string() } else { let (p, q) = (first[..a].trim_end_matches([' ', ':']).trim_end_matches(" at"), first[b..].trim_start_matches([':', ' '])); if p.is_empty() { q.into() } else if q.is_empty() { p.into() } else { format!("{p}: {q}") } };
        return vec![Problem { line: (l > 0).then_some(l), col: c, len: 0, msg }];
    }
    vec![Problem { line: None, col: 0, len: 0, msg: if ls.len() > 1 { head.into() } else { first.trim().into() } }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Engine, graph::*};
    struct Here; impl World for Here {
        fn params(&self, o: &str) -> Vec<(String, String)> { match o { "" => vec![("zoom".into(), "Zoom".into())], "noise1" => vec![("period".into(), "Period".into())], _ => vec![] } }
        fn ops(&self) -> Vec<(String, String)> { vec![("noise1".into(), "noise".into()), ("../blur1".into(), "blur".into())] } fn prelude(&self) -> String { include_str!("../../shaders/prelude.wgsl").into() } }
    fn names(lang: Lang, t: &str) -> Vec<String> { let mut b = Buffer::new(&t.replace('|', ""), lang); b.click(t.find('|').unwrap(), false); suggest(&b, &Here, None, false).1.into_iter().map(|i| i.label).collect() }
    #[track_caller] fn top(lang: Lang, t: &str, w: &str) { let v = names(lang, t); assert!(v.iter().take(3).any(|x| x == w), "{w} not first in {:?}", &v[..v.len().min(8)]); }
    #[test] fn shader_suggestions() {
        top(Lang::Wgsl, "let x = perl|", "perlin"); top(Lang::Wgsl, "smooth|", "smoothstep"); top(Lang::Wgsl, "ve|", "vec2f"); assert!(names(Lang::Wgsl, "u.|").contains(&"time".to_string())); assert_eq!(names(Lang::Wgsl, "p.|"), ["zoom"]); assert_eq!(names(Lang::Wgsl, "p.zo|"), ["zoom"]); top(Lang::Wgsl, "fn mine(q: f32) {}\n mi|", "mine"); top(Lang::Wgsl, "let wobble = 1; wob|", "wobble"); top(Lang::Wgsl, "struct Ray { dir: vec3f }\nfn f(r: Ray) { r.|", "dir"); top(Lang::Wgsl, "hsv|", "hsv2rgb");
        for t in ["1|", "1.|", "|", "a |", "vec4f(1.0).|", "return|"] { assert!(names(Lang::Wgsl, t).is_empty(), "{t}: {:?}", names(Lang::Wgsl, t)); }
        let b = Buffer::new("si", Lang::Wgsl); assert!(suggest(&b, &Here, Some(Hue::Comment), true).1.is_empty()); assert!(!suggest(&b, &Here, None, true).1.is_empty());
    }
    #[test] fn script_suggestions() {
        top(Lang::Py, "op('no|", "noise1"); top(Lang::Py, "x = op(\"|", "noise1"); top(Lang::Py, "op('../b|", "../blur1"); top(Lang::Py, "op('noise1').par.|", "period"); top(Lang::Py, "me.par.z|", "zoom"); top(Lang::Py, "n = op('noise1')\nn.par.|", "period"); top(Lang::Py, "me.|", "par"); top(Lang::Py, "absT|", "absTime"); top(Lang::Py, "timeline.|", "frame"); top(Lang::Py, "op('/').create('gra|", "grain"); top(Lang::Py, "pri|", "print"); top(Lang::Py, "op('noise1').par.period.|", "val"); assert!(names(Lang::Py, "x = 'he|").is_empty()); assert!(names(Lang::Py, "3.|").is_empty());
    }
    #[test] fn script_attributes_exist() { // everything suggested for an operator is understood by the engine
        let _turn = super::super::tests::gpu_turn(); let mut e = Engine::new(crate::gpu::Gpu::headless().unwrap()); e.run(ROOT, "op('/').create('text', 't')").unwrap(); for (n, _, _) in OP_MEMBERS { if ["width", "height", "numChans", "numSamples", "chans", "numPoints", "numPrims"].contains(n) { continue; } if let Err(x) = e.run(ROOT, &format!("op('/t').{n}")) { panic!("{n}: {x}"); } } for n in TIMELINE { e.run(ROOT, &format!("timeline.{}", n.trim_end_matches("()"))).unwrap(); } for n in MATH { e.run(ROOT, &format!("import math\nmath.{n}")).unwrap(); }
    }
    fn shader(ty: &str, body: &str) -> (String, String) {
        let _turn = super::super::tests::gpu_turn(); let mut e = Engine::new(crate::gpu::Gpu::headless().unwrap()); let id = e.g.create(ROOT, ty, None, [0.0, 0.0]).unwrap(); e.g.get_mut(id).unwrap().text = body.into(); e.step(0.02); e.output(id, 0); (e.error(id).unwrap_or("").to_string(), body.into())
    }
    /// Compile a wrong shader for real and see which text gets marked.
    #[track_caller] fn marks(ty: &str, body: &str, line: usize, text: &str, says: &str) {
        let (e, t) = shader(ty, body); let v = problems(&e); assert!(!v.is_empty(), "no error for {body}"); let p = &v[0]; assert_eq!(p.line, Some(line), "{e}\n{v:?}"); let l: String = t.lines().nth(line - 1).unwrap().chars().skip(p.col - 1).take(p.len).collect(); assert_eq!(l, text, "{e}\n{v:?}"); assert!(p.msg.contains(says), "{v:?}");
    }
    #[test] fn real_shader_errors() {
        let f = |l: &str| format!("// é\nfn image(uv: vec2f) -> vec4f {{\n  {l}\n  let a = 1.0;\n  let b = 2.0;\n  let c = 3.0;\n  let d = 4.0;\n  let e = 5.0;\n  return vec4f(uv, 0.0, 1.0);\n}}\n");
        marks("shader", &f("let x = foo(uv);"), 3, "foo", "foo"); marks("shader", &f("let x = 1.0"), 4, "let", "expected"); marks("shader", &f("let x = u.nope;"), 3, "nope", "nope"); marks("shader", &f("let é = 1.0; let x = nope;"), 3, "nope", "nope");
        marks("shader", &f("if (uv.x) { }"), 3, "uv.x", "boolean"); marks("shader", &f("var x: f32; x = vec2f(1.0);"), 3, "vec2f(1.0)", "type"); marks("shader", "fn image(uv: vec2f) -> vec4f { return bar; }", 1, "bar", "bar");
        marks("shader_material", "fn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f {\n  return nope;\n}", 2, "nope", "nope");
        let (e, _) = shader("shader", "nothing"); assert_eq!(problems(&e)[0].line, None); assert!(problems("").is_empty()); let (e, _) = shader("shader", crate::ops::image::SHADER_TEMPLATE); assert_eq!(e, "");
        // A long function: the place and the reason both survive.
        let long = format!("fn image(uv: vec2f) -> vec4f {{\n{}  if (uv.x) {{ }}\n{}  return vec4f(1.0);\n}}", "  let q = 1;\n".repeat(0) + &(0..30).map(|i| format!("  let q{i} = {i}.0;\n")).collect::<String>(), "  // more\n".repeat(20)); marks("shader", &long, 32, "uv.x", "boolean");
    }
    #[test] fn real_script_errors() {
        let _turn = super::super::tests::gpu_turn(); let mut e = Engine::new(crate::gpu::Gpu::headless().unwrap()); let id = e.g.create(ROOT, "script_data", None, [0.0, 0.0]).unwrap();
        for (t, l) in [("x = 1\ny = (", Some(2)), ("x = 1\n\nz = nope + 1", Some(3)), ("a = 'b", Some(1))] { e.g.get_mut(id).unwrap().text = t.into(); e.step(0.02); e.output(id, 0); let m = e.error(id).unwrap_or("").to_string(); assert_eq!(problems(&m)[0].line, l, "{m}"); assert!(!problems(&m)[0].msg.contains("line "), "{m}"); }
        assert_eq!(problems("not valid JSON: expected value at line 2 column 5"), [Problem { line: Some(2), col: 5, len: 0, msg: "not valid JSON: expected value".into() }]); assert_eq!(problems("onStart: line 3: bad")[0], Problem { line: Some(3), col: 0, len: 0, msg: "onStart: bad".into() }); assert_eq!(problems("connect data")[0].line, None);
    }
    #[test] fn odd_errors_are_safe() { for t in ["│", "3 │", "3 │\n │ ^", " │ ^^^", "line ", "line 99999999999999999999", "line 0", "é line 3:é", "3 │ é\n  │ é^", "error: \n   = "] { problems(t); } assert_eq!(problems("line 0: x")[0].line, None); }
}
