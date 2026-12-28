//! More data operators: totals per group, finding text by example, text that types itself, invented words and palettes.
use super::*;
use crate::data::*;
use crate::graph::{fmt_num, glob_any};
use std::collections::{HashMap, HashSet};

const D: Family = Family::Data;
type Rows = Vec<Vec<String>>;
type R<T> = Result<T, String>;

fn table(r: Rows) -> Res { Ok(Out::Data(Arc::new(Table::from_rows(r)))) }
fn words(t: impl Into<String>) -> Res { Ok(Out::Data(Arc::new(Table::from_text(t)))) }
fn number(s: &str) -> Option<f64> { s.trim().parse::<f64>().ok().filter(|n| n.is_finite()) }
/// The input as text, a table with a line per row; without an input the operator's own text.
fn source(cx: &Cx, sep: &str) -> String { match cx.data(0) { Some(t) if t.is_text => t.text.clone(), Some(t) => t.rows.iter().map(|r| r.join(sep)).collect::<Vec<_>>().join("\n"), None => cx.node().text.clone() } }
/// Random numbers that are the same everywhere for the same seed.
struct Dice(u64);
impl Dice { fn below(&mut self, n: usize) -> usize { self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15); let mut z = self.0; z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9); z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb); ((z ^ z >> 31) % n.max(1) as u64) as usize } }

// ---------- totals per group ----------
/// Columns named in `list` by header (with * and ?) or number.
fn columns(head: &[String], w: usize, list: &str) -> R<Vec<usize>> {
    let mut o = vec![]; for p in list.split_whitespace() {
        let hit: Vec<usize> = (0..w).filter(|i| head.get(*i).is_some_and(|n| n == p || (p.contains(['*', '?']) && glob_any(p, n)))).collect();
        let hit = if !hit.is_empty() || p.contains(['*', '?']) { hit } else { vec![p.parse::<i64>().ok().map(|k| if k < 0 { k + w as i64 } else { k }).filter(|k| (0..w as i64).contains(k)).ok_or_else(|| format!("no column '{p}'"))? as usize] };
        for i in hit { if !o.contains(&i) { o.push(i); } }
    } Ok(o)
}
fn measure(how: &str, cells: &[&str]) -> String {
    if how == "first" { return cells.iter().find(|c| !c.trim().is_empty()).map_or(String::new(), |c| c.to_string()); }
    if how == "list" { let mut seen = HashSet::new(); return cells.iter().filter(|c| !c.trim().is_empty() && seen.insert(**c)).copied().collect::<Vec<_>>().join(", "); }
    let mut v: Vec<f64> = cells.iter().filter_map(|c| number(c)).collect(); if v.is_empty() { return String::new(); } let n = v.len() as f64; let sum: f64 = v.iter().sum();
    let r = match how { "average" => sum / n, "median" => { v.sort_by(f64::total_cmp); let k = v.len() / 2; if v.len() % 2 == 1 { v[k] } else { v[k - 1] / 2.0 + v[k] / 2.0 } } "lowest" => v.iter().copied().fold(f64::INFINITY, f64::min), "highest" => v.iter().copied().fold(f64::NEG_INFINITY, f64::max), "spread" => (v.iter().map(|x| (x - sum / n).powi(2)).sum::<f64>() / n).sqrt(), _ => sum };
    if r.is_finite() { fmt_num(r) } else { "too large".into() }
}
fn group_rows(g: &Rows, by: &str, of: &str, how: &str, order: &str, header: bool) -> R<Rows> {
    let w = g.iter().map(|r| r.len()).max().unwrap_or(0); if w == 0 { return Ok(vec![]); } let none = vec![]; let head = if header { &g[0] } else { &none }; let body = &g[header as usize..]; let cell = |r: &'_ Vec<String>, c: usize| r.get(c).cloned().unwrap_or_default();
    let keys = columns(head, w, by)?; let textual = matches!(how, "first" | "list");
    // "*" means every other column that can be measured; a column asked for by name is always there.
    let vals: Vec<usize> = if of.trim() == "*" { (0..w).collect() } else { columns(head, w, of)? }.into_iter().filter(|c| !keys.contains(c) && (textual || of.trim() != "*" || body.iter().any(|r| r.get(*c).is_some_and(|x| number(x).is_some())))).collect();
    let mut at: HashMap<Vec<String>, usize> = HashMap::new(); let mut groups: Vec<(Vec<String>, Vec<&Vec<String>>)> = vec![];
    for r in body { let k: Vec<String> = keys.iter().map(|c| cell(r, *c).trim().to_string()).collect(); let i = *at.entry(k.clone()).or_insert_with(|| { groups.push((k, vec![])); groups.len() - 1 }); groups[i].1.push(r); }
    match order { "name" => groups.sort_by(|a, b| a.0.iter().zip(&b.0).map(|(x, y)| match (number(x), number(y)) { (Some(x), Some(y)) => x.total_cmp(&y), (Some(_), None) => std::cmp::Ordering::Less, (None, Some(_)) => std::cmp::Ordering::Greater, _ => x.cmp(y) }).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)), "biggest" => groups.sort_by_key(|g| std::cmp::Reverse(g.1.len())), _ => {} }
    let title = |c: &usize| head.get(*c).cloned().filter(|h| !h.is_empty()).unwrap_or_else(|| format!("column{c}")); let mut names: Vec<String> = keys.iter().map(title).collect(); let mut count = "count".to_string(); while keys.iter().chain(&vals).any(|c| title(c) == count) { count.push('_'); } names.push(count); names.extend(vals.iter().map(title));
    let mut o = vec![names]; o.extend(groups.into_iter().map(|(mut k, rows)| { k.push(rows.len().to_string()); k.extend(vals.iter().map(|c| measure(how, &rows.iter().map(|r| r.get(*c).map_or("", |s| s.as_str())).collect::<Vec<_>>()))); k })); Ok(o)
}
fn group(cx: &mut Cx) -> Res { let t = cx.data(0).cloned().ok_or("connect a table")?; let r = group_rows(&t.grid(), &cx.s("by"), &cx.s("of"), cx.m("measure"), cx.m("order"), cx.b("header"))?; cx.info(format!("{} groups", r.len().saturating_sub(1))); table(r) }

// ---------- finding text by example ----------
#[derive(Debug, Clone, Copy, PartialEq)] enum Want { Any, Word, Number, Part }
#[derive(Debug)] enum Bit { Text(Vec<char>), Space, Take(Want, Option<usize>) }
/// `Order {id:number} from {who}`: names in braces are pulled out, * skips anything, the rest must match as written.
fn parse_pattern(s: &str) -> R<(Vec<Bit>, Vec<String>)> {
    let (mut o, mut names, mut lit) = (vec![], vec![], vec![]); let c: Vec<char> = s.chars().collect(); let mut i = 0; let flush = |o: &mut Vec<Bit>, l: &mut Vec<char>| if !l.is_empty() { o.push(Bit::Text(std::mem::take(l))); };
    while i < c.len() {
        let x = c[i]; i += 1;
        if (x == '{' || x == '}') && c.get(i) == Some(&x) { lit.push(x); i += 1; }
        else if x == '{' {
            let e = (i..c.len()).find(|k| c[*k] == '}').ok_or("a { in the pattern has no closing }")?; let t: String = c[i..e].iter().collect(); i = e + 1; let (n, k) = t.split_once(':').unwrap_or((&t, "any")); let (n, k) = (n.trim(), k.trim());
            let want = match k { "any" => Want::Any, "word" => Want::Word, "number" => Want::Number, "part" => Want::Part, _ => return Err(format!("'{k}' is not a kind of text: use any, word, number or part")) };
            if n.is_empty() { return Err("give each { } a name, such as {price:number}".into()); } let at = names.iter().position(|x| x == n); if at.is_some() { return Err(format!("the name '{n}' is used twice")); } names.push(n.to_string()); flush(&mut o, &mut lit); o.push(Bit::Take(want, Some(names.len() - 1)));
        } else if x == '*' { flush(&mut o, &mut lit); o.push(Bit::Take(Want::Any, None)); }
        else if x.is_whitespace() { flush(&mut o, &mut lit); if !matches!(o.last(), Some(Bit::Space)) { o.push(Bit::Space); } } else { lit.push(x); }
    }
    flush(&mut o, &mut lit); if o.is_empty() { return Err("write what to look for, such as {price:number} euro".into()); } Ok((o, names))
}
/// Where `b` ends when it starts exactly at `i`. Only for pieces of a known extent.
fn fits(b: &Bit, l: &[char], i: usize, loose: bool) -> Option<usize> {
    let run = |f: &dyn Fn(char) -> bool| { let mut k = i; while k < l.len() && f(l[k]) { k += 1; } (k > i).then_some(k) }; let same = |a: char, b: char| a == b || (loose && a.to_lowercase().eq(b.to_lowercase()));
    match b {
        Bit::Text(t) => (i + t.len() <= l.len() && t.iter().zip(&l[i..]).all(|(a, b)| same(*a, *b))).then_some(i + t.len()), Bit::Space => run(&|c| c.is_whitespace()),
        Bit::Take(Want::Part, _) => run(&|c| !c.is_whitespace()), Bit::Take(Want::Word, _) => run(&|c| c.is_alphanumeric() || matches!(c, '_' | '\'' | '-')),
        Bit::Take(Want::Number, _) => {
            let digits = |mut k: usize| { while k < l.len() && l[k].is_ascii_digit() { k += 1; } k }; if i > 0 && (l[i - 1].is_ascii_digit() || (l[i - 1] == '.' && i > 1 && l[i - 2].is_ascii_digit())) { return None; }
            let s = i + (l.get(i).is_some_and(|c| matches!(c, '-' | '+'))) as usize; let mut e = digits(s); let mut any = e > s; if l.get(e) == Some(&'.') { let f = digits(e + 1); if f > e + 1 { e = f; any = true; } } if !any { return None; }
            if l.get(e).is_some_and(|c| matches!(c, 'e' | 'E')) { let s = e + 1 + l.get(e + 1).is_some_and(|c| matches!(c, '-' | '+')) as usize; let f = digits(s); if f > s { e = f; } } Some(e)
        }
        Bit::Take(Want::Any, _) => None,
    }
}
type Found = (usize, usize, Vec<String>);
/// Match at `start`. Err means that no later start on this line can match either.
fn try_at(p: &[Bit], names: usize, l: &[char], start: usize, loose: bool) -> Result<Option<Found>, ()> {
    let mut got = vec![String::new(); names]; let mut save = |n: &Option<usize>, a: usize, b: usize| if let Some(n) = n { got[*n] = l[a..b].iter().collect::<String>().trim().to_string(); }; let (mut i, mut k) = (start, 0);
    // Without a free piece in front, the pieces must follow at once.
    while k < p.len() && !matches!(p[k], Bit::Take(Want::Any, _)) { let Some(e) = fits(&p[k], l, i, loose) else { return Ok(None) }; if let Bit::Take(_, n) = &p[k] { save(n, i, e); } i = e; k += 1; }
    // Each free piece reaches to the first place where everything up to the next free piece fits.
    while k < p.len() {
        let Bit::Take(_, n) = &p[k] else { unreachable!() }; let end = (k + 1..p.len()).find(|q| matches!(p[*q], Bit::Take(Want::Any, _))).unwrap_or(p.len()); if end == k + 1 { if end == p.len() { save(n, i, l.len()); i = l.len(); } k += 1; continue; }
        let mut s = i; loop { let mut e = s; let mut ends = vec![]; let ok = p[k + 1..end].iter().all(|b| match fits(b, l, e, loose) { Some(x) => { ends.push((e, x)); e = x; true } None => false }); if ok { save(n, i, s); for (b, (a, z)) in p[k + 1..end].iter().zip(&ends) { if let Bit::Take(_, n) = b { save(n, *a, *z); } } i = e; break; } s += 1; if s > l.len() { return Err(()); } }
        k = end;
    }
    Ok(Some((start, i, got)))
}
fn find_all(text: &str, pattern: &str, loose: bool, once: bool, most: usize) -> R<(Rows, Vec<usize>)> {
    let (p, names) = parse_pattern(pattern)?; let mut o = vec![if names.is_empty() { vec!["found".to_string()] } else { names.clone() }]; let mut lines = vec![];
    'all: for (n, l) in text.lines().enumerate() {
        let l: Vec<char> = l.chars().collect(); let mut i = 0;
        while i <= l.len() { match try_at(&p, names.len(), &l, i, loose) { Err(()) => break, Ok(None) => i += 1, Ok(Some((a, b, got))) => { if b > a { o.push(if names.is_empty() { vec![l[a..b].iter().collect()] } else { got }); lines.push(n); if lines.len() >= most { break 'all; } if once { break; } } i = b.max(i + 1); } } }
    }
    Ok((o, lines))
}
fn find_text(cx: &mut Cx) -> Res {
    if cx.ins.is_empty() || cx.data(0).is_none() { return Err("connect text or a table".into()); } let most = cx.i("most").clamp(1, 200_000) as usize; let (mut r, lines) = find_all(&source(cx, "\t"), &cx.s("pattern"), !cx.b("case"), cx.b("once"), most)?;
    if cx.b("line") { r[0].push("line".into()); for (r, n) in r[1..].iter_mut().zip(&lines) { r.push((n + 1).to_string()); } } cx.info(format!("{} found", lines.len())); table(r)
}

// ---------- text that writes itself ----------
/// The places where the text may stop, with the time each one is reached.
fn schedule(t: &str, by: &str, speed: f64, uneven: f64, pause: f64) -> Vec<(usize, f64)> {
    let mut o: Vec<(usize, f64)> = vec![]; let mut dice = Dice(7); let mut now = 0.0; let c: Vec<(usize, char)> = t.char_indices().collect();
    for (k, (at, x)) in c.iter().enumerate() {
        let next = c.get(k + 1).map(|n| n.1); let end = at + x.len_utf8();
        // Accents and joined emoji belong to the letter before them.
        let glued = |c: char| matches!(c, '\u{300}'..='\u{36f}' | '\u{fe00}'..='\u{fe0f}' | '\u{200d}' | '\u{1f3fb}'..='\u{1f3ff}'); let stop = match by { "words" => next.is_none_or(|n| n.is_whitespace()) && !x.is_whitespace() || next.is_none(), "lines" => *x == '\n' || next.is_none(), _ => !next.is_some_and(glued) && *x != '\u{200d}' };
        if stop { now += (1.0 + uneven * ((dice.below(1000) as f64 / 999.0) * 2.0 - 1.0)).max(0.05) / speed; o.push((end, now)); if matches!(x, '.' | '!' | '?' | '…' | '\n') && next.is_none_or(|n| n.is_whitespace()) && *x != '\n' || (*x == '\n' && k > 0 && c[k - 1].1.is_alphanumeric()) { now += pause; } }
    }
    o
}
#[derive(Default)] struct Typing { key: u64, start: Option<f64>, reset: Option<f64> }
fn typewriter(cx: &mut Cx) -> Res {
    let t = source(cx, "\t"); if t.len() > 1_000_000 { return Err("this text is too long to type (1 MB at most)".into()); } let mut st: Box<Typing> = cx.take(); let key = crate::gpu::hash(&t); let again = st.reset.replace(cx.v("reset").num()).is_some_and(|o| o != cx.v("reset").num());
    if st.start.is_none() || again || (st.key != key && cx.b("restart")) { st.start = Some(cx.e.abs_time); } st.key = key; let at = (cx.e.abs_time - st.start.unwrap()).max(0.0); cx.put(st);
    let speed = cx.f("speed").clamp(0.01, 10_000.0) as f64; let s = schedule(&t, cx.m("by"), speed, cx.f("uneven").clamp(0.0, 1.0) as f64, cx.f("pause").max(0.0) as f64); let full = s.last().map_or(0.0, |x| x.1); let delay = cx.f("delay").max(0.0) as f64; let hold = cx.f("hold").max(0.0) as f64;
    let after = cx.m("after"); let erase = if after == "erase" { s.len() as f64 / (speed * 3.0) } else { 0.0 }; let round = delay + full + hold + erase; let by_hand = cx.m("drive") == "amount";
    let now = if by_hand { 0.0 } else if after == "stay" { at } else { at % round.max(0.01) } - delay; let typed = |x: f64| s.partition_point(|p| p.1 <= x + 1e-9);
    let n = if by_hand { (cx.f("amount").clamp(0.0, 1.0) as f64 * s.len() as f64).round() as usize } else if now > full + hold && after == "erase" { s.len().saturating_sub(((now - full - hold) * speed * 3.0) as usize) } else { typed(now) };
    let mut o = t[..if n == 0 { 0 } else { s[n - 1].0 }].to_string();
    // The cursor stands still while typing and blinks while waiting.
    let quiet = !by_hand && n > 0 && now - s[n - 1].1 > 0.35 || n == 0; let blink = cx.f("blink").max(0.0) as f64; if !quiet || blink == 0.0 || (cx.e.abs_time * blink).fract() < 0.5 { o += &cx.s("cursor"); }
    cx.info(format!("{n} of {} {}", s.len(), cx.m("by"))); words(o)
}

// ---------- invented words ----------
fn capital(s: &str) -> String { let mut up = true; s.chars().flat_map(|c| { let u = up && c.is_alphabetic(); up = c.is_whitespace() || c == '-'; if u { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] } }).collect() }
/// Remembers what follows each run of up to `memory` pieces, and walks through it with dice. Piece 0 ends a line.
struct Mixer { next: HashMap<Vec<u32>, Vec<u32>>, memory: usize }
impl Mixer {
    fn learn(lines: &[Vec<u32>], memory: usize) -> Self { let mut next: HashMap<Vec<u32>, Vec<u32>> = HashMap::new(); for l in lines { let mut s = vec![0; memory]; s.extend(l); s.push(0); for i in memory..s.len() { next.entry(s[i - memory..i].to_vec()).or_default().push(s[i]); } } Mixer { next, memory } }
    fn make(&self, d: &mut Dice, longest: usize) -> Option<Vec<u32>> { let mut s = vec![0; self.memory]; loop { let n = self.next.get(&s[s.len() - self.memory..])?; let c = n[d.below(n.len())]; if c == 0 { return Some(s[self.memory..].to_vec()); } if s.len() - self.memory >= longest { return None; } s.push(c); } }
}
fn mix(text: &str, sentences: bool, count: usize, memory: usize, longest: usize, fresh: bool, seed: u64) -> R<Vec<String>> {
    let lines: Vec<Vec<String>> = if sentences {
        let mut o = vec![]; let mut l = vec![]; for p in text.lines() { for w in p.split_whitespace() { l.push(w.to_string()); if w.trim_end_matches(['"', '\'', ')', '”', '»']).ends_with(['.', '!', '?', '…']) { o.push(std::mem::take(&mut l)); } } if p.trim().is_empty() && !l.is_empty() { o.push(std::mem::take(&mut l)); } } if !l.is_empty() { o.push(l); } o
    } else { let many = text.contains(['\n', ',', '\t', ';']); text.split(|c: char| if many { matches!(c, '\n' | ',' | '\t' | ';') } else { c.is_whitespace() }).map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).map(|w| w.chars().map(String::from).collect()).collect() };
    if lines.is_empty() { return Err(if sentences { "give it some sentences to learn from" } else { "give it some names to learn from, one per line" }.into()); } if lines.iter().map(|l| l.len()).sum::<usize>() > 500_000 { return Err("this text is too long to learn from (500000 pieces at most)".into()); }
    let mut ids: HashMap<&str, u32> = HashMap::new(); let mut back = vec![""]; let coded: Vec<Vec<u32>> = lines.iter().map(|l| l.iter().map(|w| *ids.entry(w).or_insert_with(|| { back.push(w); back.len() as u32 - 1 })).collect()).collect();
    let m = Mixer::learn(&coded, memory); let mut used: HashSet<Vec<u32>> = if fresh { coded.iter().cloned().collect() } else { HashSet::new() }; let mut d = Dice(seed); let mut o = vec![]; let big = !sentences && text.chars().any(|c| c.is_uppercase());
    for _ in 0..count * 60 { if o.len() == count { break; } let Some(l) = m.make(&mut d, longest) else { continue }; if (!sentences && l.len() < 3 && lines.iter().any(|x| x.len() >= 3)) || !used.insert(l.clone()) { continue; } let w: Vec<&str> = l.iter().map(|i| back[*i as usize]).collect(); o.push(if sentences { w.join(" ") } else if big { capital(&w.concat()) } else { w.concat() }); }
    Ok(o)
}
fn word_mixer(cx: &mut Cx) -> Res {
    let n = cx.i("count").clamp(0, 5000) as usize; let o = mix(&source(cx, "\n"), cx.m("make") == "sentences", n, cx.i("memory").clamp(1, 8) as usize, cx.i("longest").clamp(1, 1000) as usize, cx.b("fresh"), cx.v("seed").num().floor() as i64 as u64)?;
    if o.len() < n { cx.info(format!("only {} of {n}: give more examples, or lower Memory", o.len())); } if cx.m("as") == "table" { table(o.into_iter().map(|w| vec![w]).collect()) } else { words(o.join("\n")) }
}
const STARS: &str = "Altair\nAldebaran\nAlgol\nAlphard\nAntares\nArcturus\nBellatrix\nBetelgeuse\nCanopus\nCapella\nCastor\nDeneb\nDenebola\nDubhe\nElnath\nEltanin\nFomalhaut\nHadar\nHamal\nIzar\nKochab\nMarkab\nMenkar\nMerak\nMintaka\nMirach\nMirfak\nNunki\nPolaris\nPollux\nProcyon\nRasalhague\nRegulus\nRigel\nSadr\nSaiph\nScheat\nSchedar\nShaula\nSirius\nSpica\nSuhail\nTarazed\nThuban\nVega\nZosma";

// ---------- palettes ----------
/// Colours as lightness, colourfulness and hue in a space where equal steps look equal (Oklab).
fn to_lch(c: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = c.map(|x| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }); let (l, m, s) = ((0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt(), (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt(), (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt());
    let (a, q) = (1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s); [0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s, a.hypot(q), q.atan2(a).to_degrees().rem_euclid(360.0)]
}
fn from_lch([l, c, h]: [f64; 3]) -> [f64; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin()); let (x, y, z) = ((l + 0.3963377774 * a + 0.2158037573 * b).powi(3), (l - 0.1055613458 * a - 0.0638541728 * b).powi(3), (l - 0.0894841775 * a - 1.2914855480 * b).powi(3));
    [4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z, -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z, -0.0041960863 * x - 0.7034186147 * y + 1.7076147010 * z].map(|x| if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 })
}
/// The nearest colour a screen can show, giving up colourfulness but never lightness or hue.
fn shown(l: f64, c: f64, h: f64) -> [f64; 3] { let ok = |c| from_lch([l, c, h]).iter().all(|x| (-1e-4..=1.0001).contains(x)); let mut k = c; if !ok(c) { let (mut lo, mut hi) = (0.0, c); for _ in 0..24 { let m = (lo + hi) * 0.5; if ok(m) { lo = m } else { hi = m } } k = lo; } from_lch([l, k, h]).map(|x| x.clamp(0.0, 1.0)) }
fn color_name(c: [f64; 3]) -> String {
    let [l, k, h] = to_lch(c); if k < 0.025 { return match l { l if l < 0.15 => "black", l if l < 0.45 => "dark grey", l if l < 0.7 => "grey", l if l < 0.93 => "light grey", _ => "white" }.into(); }
    let n = [(15.0, "pink"), (42.0, "red"), (75.0, "orange"), (115.0, "yellow"), (165.0, "green"), (215.0, "turquoise"), (278.0, "blue"), (318.0, "purple"), (360.0, "pink")].iter().find(|x| h <= x.0).map_or("pink", |x| x.1); let n = if n == "orange" && l < 0.55 { "brown" } else { n };
    let t = if l < 0.42 { "dark " } else if l > 0.82 && n != "yellow" { "light " } else if k < 0.07 { "soft " } else { "" }; format!("{t}{n}")
}
fn palette_colors(base: [f64; 3], scheme: &str, n: usize, spread: f64, contrast: f64, rich: f64) -> Vec<[f64; 3]> {
    let [l, c, h] = to_lch(base);
    (0..n).map(|i| {
        if scheme == "shades" { let t = if n > 1 { i as f64 / (n - 1) as f64 } else { 0.5 }; let k = 0.2 + 0.75 * t; let k = 0.575 + (k - 0.575) * (contrast * 2.0).min(1.2); return shown(k.clamp(0.03, 0.985), c * rich * (1.0 - (2.0 * t - 1.0).abs().powi(3) * 0.5), h); }
        let turns: &[f64] = match scheme { "opposite" => &[0.0, 180.0], "split" => &[0.0, 180.0 - spread, 180.0 + spread], "triad" => &[0.0, 120.0, 240.0], "square" => &[0.0, 90.0, 180.0, 270.0], _ => &[0.0] };
        let (turn, tier) = match scheme { "neighbors" => (spread * i.div_ceil(2) as f64 * if i % 2 == 1 { 1.0 } else { -1.0 }, 0), "rainbow" => (360.0 * i as f64 / n as f64, 0), _ => (turns[i % turns.len()], i / turns.len()) };
        // The first colour is the chosen one, untouched. Colours that share a hue step away in lightness.
        if i == 0 && rich == 1.0 { return base; } let away = tier.div_ceil(2) as f64 * if (tier % 2 == 1) == (l < 0.6) { 1.0 } else { -1.0 } * contrast * 0.4; let k = l + away; let k = if (0.12..=0.97).contains(&k) || tier == 0 { k } else { (l - away * 0.6).clamp(0.12, 0.97) }; shown(k, c * rich, h + turn)
    }).collect()
}
fn palette(cx: &mut Cx) -> Res {
    let b = cx.color("base"); let c = palette_colors([b.x, b.y, b.z].map(|x| if x.is_finite() { (x as f64).clamp(0.0, 1.0) } else { 0.0 }), cx.m("scheme"), cx.i("count").clamp(0, 1000) as usize, cx.f("spread") as f64, cx.f("contrast").clamp(0.0, 1.0) as f64, cx.f("rich").clamp(0.0, 4.0) as f64);
    let mut r: Rows = vec![["r", "g", "b", "a", "hex", "name"].map(String::from).to_vec()];
    r.extend(c.into_iter().map(|c| { let mut v: Vec<String> = c.iter().map(|x| fmt_num((x * 1e4).round() / 1e4)).collect(); v.push("1".into()); v.push(format!("#{}", c.map(|x| format!("{:02x}", (x * 255.0).round() as u8)).concat())); v.push(color_name(c)); v })); table(r)
}

pub fn register(v: &mut Vec<OpDef>) {
    let (c, e) = ("Create", "Edit");
    v.extend([
        def(D, "typewriter", c, "Text that writes itself, letter by letter or word by word, with a blinking cursor. Type the text here or connect it, and show it with Text image.", typewriter).ins(0, 1).always().text("Hello.\nThis text is writing itself.").menu("by", "Appears by", "letters words lines").f("speed", "Letters, words or lines per second", 14.0, 0.1, 100.0).f("uneven", "Uneven rhythm", 0.5, 0.0, 1.0).f("pause", "Pause after a sentence (s)", 0.5, 0.0, 5.0).f("delay", "Wait before starting (s)", 0.5, 0.0, 10.0).menu("after", "When finished", "erase stay repeat").f("hold", "Stay complete for (s)", 2.0, 0.0, 20.0).str("cursor", "Cursor", "_").f("blink", "Blinks per second (0 = steady)", 1.5, 0.0, 10.0).menu("drive", "Follows", "time amount").f("amount", "Amount shown", 0.5, 0.0, 1.0).tog("restart", "Start over when the text changes", true).pulse("reset", "Start over"),
        def(D, "word_mixer", c, "Invents new names or sentences in the style of the examples you give it. A new seed gives new ones.", word_mixer).ins(0, 1).text(STARS).menu("make", "Make", "names sentences").int("count", "How many", 12, 0, 200).int("memory", "Memory (higher = closer to the examples)", 2, 1, 6).int("longest", "Longest (letters or words)", 14, 1, 100).tog("fresh", "Only new ones", true).int("seed", "Seed", 1, 0, 1000).menu("as", "Result", "text table"),
        def(D, "palette", c, "Colors that go well together, made from one color. Each row holds red, green, blue, the web code and a name.", palette).color("base", "Color", [0.16, 0.42, 0.85, 1.0]).menu("scheme", "Harmony", "neighbors opposite split triad square rainbow shades").int("count", "Colors", 5, 0, 32).f("spread", "Spread (degrees)", 28.0, 0.0, 90.0).f("contrast", "Light and dark", 0.5, 0.0, 1.0).f("rich", "Colorfulness", 1.0, 0.0, 2.0),
        def(D, "group_data", e, "Gathers rows that share a value and gives the count and the sum, average or another measure of each group. Leave Group by empty for one line about the whole table.", group).ins(1, 1).str("by", "Group by (columns)", "0").str("of", "Measure (columns)", "*").menu("measure", "Measure", "sum average median lowest highest spread first list").menu("order", "Order", "found name biggest").tog("header", "First row is a header", true),
        def(D, "find_text", e, "Pulls pieces out of text by example: {price:number} euro finds each price. Kinds are any, word, number and part (up to a space); * skips anything.", find_text).ins(1, 1).str("pattern", "Look for", "{value:number}").tog("case", "Capitals matter", false).tog("once", "Only the first on each line", false).tog("line", "Add line numbers", false).int("most", "At most", 10_000, 1, 200_000),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::graph::{NodeId, ROOT};
    fn eng() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("GPU")); e.offline = true; e }
    fn add(e: &mut Engine, ty: &str, text: Option<&str>, from: Option<NodeId>) -> NodeId { let i = e.g.create(ROOT, ty, None, [0.0; 2]).unwrap(); if let Some(t) = text { e.g.get_mut(i).unwrap().text = t.into(); } if let Some(f) = from { e.g.connect(f, 0, i, 0).unwrap(); } i }
    fn set(e: &mut Engine, i: NodeId, ps: &[(&str, &str)]) { for (n, v) in ps { let v = v.parse::<f64>().map_or(Value::Str(v.to_string()), Value::Num); assert!(e.g.get_mut(i).unwrap().set(n, v), "no parameter {n}"); } }
    fn show(e: &mut Engine, i: NodeId) -> String { e.step(0.05); let o = e.output(i, 0); let r = if let Some(x) = e.error(i) { format!("ERR {x}") } else { match o { Out::Data(t) if t.is_text => t.text.clone(), Out::Data(t) => t.rows.iter().map(|r| r.join(",")).collect::<Vec<_>>().join(";"), _ => "none".into() } }; e.finish(); r }
    fn rows(s: &str) -> Rows { Table::parse(s).rows }
    fn flat(r: R<Rows>) -> String { r.map_or_else(|e| format!("ERR {e}"), |r| r.iter().map(|r| r.join(",")).collect::<Vec<_>>().join(";")) }

    #[test] fn groups() {
        let t = rows("city,sort,n,m\nRome,a,1,x\nOslo,b,2.5,\nRome,b,3,z\nRome,a,,x\nOslo,b,0.2,9"); let g = |by, of, how, order| flat(group_rows(&t, by, of, how, order, true));
        assert_eq!(g("city", "n", "sum", "found"), "city,count,n;Rome,3,4;Oslo,2,2.7"); assert_eq!(g("city", "n", "average", "name"), "city,count,n;Oslo,2,1.35;Rome,3,2"); assert_eq!(g("city sort", "n", "highest", "biggest"), "city,sort,count,n;Rome,a,2,1;Oslo,b,2,2.5;Rome,b,1,3"); assert_eq!(g("city", "m", "list", "found"), "city,count,m;Rome,3,x, z;Oslo,2,9"); assert_eq!(g("", "n", "median", "found"), "count,n;5,1.75"); assert_eq!(g("0", "*", "lowest", "found"), "city,count,n,m;Rome,3,1,;Oslo,2,0.2,9");
        assert_eq!(g("zip", "*", "sum", "found"), "ERR no column 'zip'"); assert_eq!(flat(group_rows(&rows("a,1\nb,2\na,5"), "0", "1", "spread", "found", false)), "column0,count,column1;a,2,2;b,1,0"); assert_eq!(flat(group_rows(&vec![], "0", "*", "sum", "found", true)), ""); assert_eq!(flat(group_rows(&rows("count,n\n1,2\n1,3"), "count", "n", "sum", "found", true)), "count,count_,n;1,2,5"); assert_eq!(flat(group_rows(&rows("k,n\na,1e308\na,1e308"), "k", "n", "sum", "found", true)), "k,count,n;a,2,too large");
        let mut e = eng(); let i = add(&mut e, "group_data", None, None); assert!(show(&mut e, i).starts_with("ERR"));
    }
    #[test] fn finds_by_example() {
        let f = |t: &str, p: &str| flat(find_all(t, p, true, false, 1000).map(|r| r.0));
        assert_eq!(f("Order 12 from Ann Lee, 9.50 euro\norder 7  from Bo, -3e2 euro", "order {id:number} from {who}, {price:number} euro"), "id,who,price;12,Ann Lee,9.50;7,Bo,-3e2"); assert_eq!(f("a=1 b=22;c=.5", "{k:word}={v:number}"), "k,v;a,1;b,22;c,.5"); assert_eq!(f("12.5 and v3, 1.2.3", "{n:number}"), "n;12.5;3;1.2"); assert_eq!(f("see http://x.y/z?q now", "http{rest:part}"), "rest;://x.y/z?q"); assert_eq!(f("cat bat rat", "b*"), "found;bat rat"); assert_eq!(f("name: Zoé", "name: {n}"), "n;Zoé"); assert_eq!(f("{a} {b}", "{{{x:word}}}"), "x;a;b"); assert_eq!(f("<b>one</b><b>two</b>", "<b>{t}</b>"), "t;one;two"); assert_eq!(f("nothing", "zz"), "found"); assert_eq!(f("abc", "*"), "found;abc"); assert_eq!(f("", "{a}"), "a");
        for (p, want) in [("{a", "closing"), ("", "write what"), ("{a:colour}", "not a kind"), ("{}", "name"), ("{a} {a}", "twice")] { assert!(f("x", p).contains(want), "{p}: {}", f("x", p)); }
        // A long line without the last word must not take forever.
        let long = "a b ".repeat(100_000); let t = std::time::Instant::now(); assert_eq!(f(&long, "a {x} b {y} zebra"), "x,y"); assert!(t.elapsed().as_secs_f32() < 5.0, "{:?}", t.elapsed());
        let mut e = eng(); let t = add(&mut e, "text", Some("x 1\ny 2 3"), None); let i = add(&mut e, "find_text", None, Some(t)); assert_eq!(show(&mut e, i), "value;1;2;3"); set(&mut e, i, &[("line", "1"), ("once", "1")]); assert_eq!(show(&mut e, i), "value,line;1,1;2,2"); set(&mut e, i, &[("most", "1")]); assert_eq!(show(&mut e, i), "value,line;1,1");
    }
    #[test] fn types_in_time() {
        let mut e = eng(); let i = add(&mut e, "typewriter", Some("Hé. You"), None); set(&mut e, i, &[("speed", "10"), ("uneven", "0"), ("pause", "0.5"), ("delay", "0"), ("hold", "1"), ("cursor", "|"), ("blink", "0")]); let mut seen: Vec<String> = vec![]; for _ in 0..90 { let s = show(&mut e, i); if seen.last() != Some(&s) { seen.push(s); } }
        assert_eq!(&seen[..8], ["|", "H|", "Hé|", "Hé.|", "Hé. |", "Hé. Y|", "Hé. Yo|", "Hé. You|"]); assert!(seen[8].len() < seen[7].len() && seen.iter().filter(|s| *s == "Hé. You|").count() >= 2, "erases and starts again: {seen:?}");
        let s = schedule("One two.\nThree", "words", 2.0, 0.0, 1.0); assert_eq!(s, [(3, 0.5), (8, 1.0), (14, 2.5)]); assert_eq!(schedule("a\u{301}b", "letters", 1.0, 0.0, 0.0).len(), 2); assert!(schedule("", "lines", 1.0, 0.0, 0.0).is_empty()); assert_eq!(schedule("x y ", "words", 1.0, 0.0, 0.0).last().unwrap().0, 4);
        set(&mut e, i, &[("drive", "amount"), ("amount", "0.5")]); assert_eq!(show(&mut e, i), "Hé. |"); set(&mut e, i, &[("drive", "time"), ("after", "stay")]); for _ in 0..60 { show(&mut e, i); } assert_eq!(show(&mut e, i), "Hé. You|"); e.pulse(i, "reset"); assert_eq!(show(&mut e, i), "|"); e.g.get_mut(i).unwrap().text.clear(); for a in ["erase", "stay", "repeat"] { set(&mut e, i, &[("after", a), ("speed", "0"), ("hold", "0")]); assert_eq!(show(&mut e, i), "|"); }
        let t = add(&mut e, "table", Some("a,b\nc,d"), None); let j = add(&mut e, "typewriter", None, Some(t)); set(&mut e, j, &[("speed", "100000"), ("uneven", "1"), ("after", "stay"), ("delay", "0"), ("pause", "0"), ("cursor", "")]); show(&mut e, j); assert_eq!(show(&mut e, j), "a\tb\nc\td");
    }
    #[test] fn invents_words() {
        let old: HashSet<&str> = STARS.lines().collect(); let a = mix(STARS, false, 12, 2, 14, true, 1).unwrap(); assert_eq!(a.len(), 12); let mut u = a.clone(); u.sort(); u.dedup(); assert_eq!(u.len(), 12); let pairs: HashSet<String> = STARS.to_lowercase().lines().flat_map(|w| w.as_bytes().windows(3).map(|p| String::from_utf8_lossy(p).into_owned()).collect::<Vec<_>>()).collect();
        for w in &a { assert!(!old.contains(w.as_str()) && w.len() <= 14 && w.len() >= 3 && w.starts_with(|c: char| c.is_uppercase()), "{w}"); assert!(w.to_lowercase().as_bytes().windows(3).all(|p| pairs.contains(&*String::from_utf8_lossy(p))), "{w} sounds like the examples"); } eprintln!("{a:?}");
        assert_eq!(a, mix(STARS, false, 12, 2, 14, true, 1).unwrap()); assert_ne!(a, mix(STARS, false, 12, 2, 14, true, 2).unwrap());
        let s = mix("The moon is cold. The sea is deep. The night is long and the sea is cold.", true, 5, 1, 20, true, 3).unwrap(); assert!(!s.is_empty() && s.iter().all(|s| s.starts_with("The ") && s.ends_with('.')), "{s:?}"); assert!(mix("", false, 5, 2, 9, true, 1).is_err() && mix(" \n", true, 5, 2, 9, true, 1).is_err()); assert_eq!(mix("ab", false, 3, 8, 1, false, 0).unwrap().len(), 0); assert_eq!(mix("a b", false, 5, 1, 9, false, 0).unwrap().len(), 2);
        let mut e = eng(); let i = add(&mut e, "word_mixer", None, None); assert_eq!(show(&mut e, i).lines().count(), 12); set(&mut e, i, &[("as", "table"), ("count", "3")]); assert_eq!(show(&mut e, i).split(';').count(), 3); set(&mut e, i, &[("seed", "-5"), ("memory", "0")]); assert!(!show(&mut e, i).starts_with("ERR"));
    }
    #[test] fn palettes() {
        for c in [[0.0; 3], [1.0; 3], [1.0, 0.0, 0.0], [0.2, 0.7, 0.4]] { let b = from_lch(to_lch(c)); assert!(c.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3), "{c:?} {b:?}"); } let blue = [0.16, 0.42, 0.85]; let [l, _, h] = to_lch(blue); let gap = |a: f64, b: f64| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs();
        let o = palette_colors(blue, "opposite", 2, 30.0, 0.5, 1.0); assert_eq!(o[0], blue); let q = to_lch(o[1]); assert!((gap(q[2], h) - 180.0).abs() < 2.0 && (q[0] - l).abs() < 0.01, "{q:?}"); let s = palette_colors(blue, "shades", 6, 0.0, 0.5, 1.0); assert!(s.windows(2).all(|w| to_lch(w[1])[0] > to_lch(w[0])[0] + 0.05)); assert_eq!((color_name([1.0, 0.0, 0.0]), color_name([0.0, 0.0, 1.0]), color_name([0.0; 3]), color_name([0.0, 0.8, 0.0]), color_name([1.0, 0.9, 0.1])), ("red".into(), "blue".into(), "black".into(), "green".into(), "yellow".into()));
        for k in "neighbors opposite split triad square rainbow shades".split(' ') { for b in [blue, [0.0; 3], [1.0; 3]] { for (n, x, r) in [(0, 0.0, 0.0), (1, 1.0, 1.0), (32, 1.0, 4.0)] { let p = palette_colors(b, k, n, 90.0, x, r); assert!(p.len() == n && p.iter().flatten().all(|x| (0.0..=1.0).contains(x)), "{k}"); } } let p = palette_colors(blue, k, 6, 28.0, 0.5, 1.0); for i in 0..6 { for j in 0..i { assert!(p[i].iter().zip(p[j]).any(|(a, b)| (a - b).abs() > 0.02), "{k}: {i} and {j} look the same"); } } }
        let mut e = eng(); let i = add(&mut e, "palette", None, None); let s = show(&mut e, i); assert!(s.starts_with("r,g,b,a,hex,name;0.16,0.42,0.85,1,#296bd9,blue;") && s.split(';').count() == 6, "{s}");
    }
}
