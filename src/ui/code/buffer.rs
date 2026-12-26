//! Text model of the code editor: text, cursors, edits and undo. It knows nothing about windows or drawing.
//! Positions are byte offsets and always sit between two visible characters (grapheme clusters).
use super::syntax::Lang;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// One cursor. Text between `anchor` and `head` is selected; the cursor blinks at `head`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel { pub anchor: usize, pub head: usize, goal: Option<usize> }
impl Sel {
    pub fn new(anchor: usize, head: usize) -> Sel { Sel { anchor, head, goal: None } }
    pub fn at(p: usize) -> Sel { Sel::new(p, p) }
    pub fn min(&self) -> usize { self.anchor.min(self.head) }
    pub fn max(&self) -> usize { self.anchor.max(self.head) }
    pub fn range(&self) -> Range<usize> { self.min()..self.max() }
    pub fn is_empty(&self) -> bool { self.anchor == self.head }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Move { Left, Right, WordLeft, WordRight, Up(usize), Down(usize), Home, End, Top, Bottom }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Unit { Tab, Spaces(usize) }
impl Unit { pub fn text(self) -> String { match self { Unit::Tab => "\t".into(), Unit::Spaces(n) => " ".repeat(n) } } pub fn cols(self) -> usize { match self { Unit::Tab => TAB, Unit::Spaces(n) => n } } }
pub const TAB: usize = 4;

/// Edits of the same kind made in a row are undone together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Kind { Type, Back, Del, Outside, Other }
struct Ed { at: Range<usize>, ins: String }
#[derive(Clone, Debug)] struct Change { at: usize, del: String, ins: String }
#[derive(Clone, Debug)] struct Group { kind: Kind, steps: Vec<Vec<Change>>, before: Vec<Sel>, after: Vec<Sel>, time: f64 }
impl Group { fn weight(&self) -> usize { self.steps.iter().flatten().map(|c| c.del.len() + c.ins.len() + 64).sum() } }
/// Where the cursors go after an edit: after the new text, wherever their text went, or to given places.
enum After { Carets, Keep, Set(Vec<Sel>) }

pub struct Buffer {
    text: String, starts: Vec<usize>,
    /// Places inside lines where the view starts a new row, in order.
    pub wraps: Vec<usize>,
    sels: Vec<Sel>, main: usize, undo: Vec<Group>, redo: Vec<Group>, weight: usize, open: bool,
    /// Closing brackets that were typed for the user, which typing the bracket again steps over.
    closers: Vec<usize>, word: bool, line_clip: Option<String>,
    pub lang: Lang, pub unit: Unit, pub crlf: bool, pub rev: u64, pub now: f64,
}
impl Default for Buffer { fn default() -> Self { Buffer::new("", Lang::Plain) } }

fn same(a: &[Sel], b: &[Sel]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.anchor, a.head) == (b.anchor, b.head)) }
fn starts(t: &str) -> Vec<usize> { std::iter::once(0).chain(t.bytes().enumerate().filter(|b| b.1 == b'\n').map(|b| b.0 + 1)).collect() }
fn blank(c: char) -> bool { c == ' ' || c == '\t' }
pub fn word_char(c: char) -> bool { c.is_alphanumeric() || c == '_' }
fn class(c: char) -> u8 { if c.is_whitespace() { 0 } else if word_char(c) || !c.is_ascii() { 1 } else { 2 } }
fn closing(c: char) -> Option<char> { Some(match c { '(' => ')', '[' => ']', '{' => '}', _ => return None }) }
fn opening(c: char) -> Option<char> { Some(match c { ')' => '(', ']' => '[', '}' => '{', _ => return None }) }
/// Columns taken by one visible character in a fixed-width font.
pub fn cols(g: &str) -> usize {
    g.chars().map(|c| match c as u32 { 9 => TAB, 0x20..=0x7e => 1, 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0x1f300..=0x1faff | 0x20000..=0x3fffd => 2, _ => 1 }).max().unwrap_or(0)
}
fn clean(t: &str) -> String { if t.contains('\r') { t.replace("\r\n", "\n").replace('\r', "\n") } else { t.into() } }
/// How the file is indented, from its own lines; four spaces when it does not say.
fn detect(t: &str, lang: Lang) -> Unit {
    if lang == Lang::Table { return Unit::Tab; }
    let (mut tabs, mut n, mut last) = (0, [0usize; 9], 0);
    for l in t.lines().filter(|l| !l.trim().is_empty()).take(5000) {
        if l.starts_with('\t') { tabs += 1; continue; }
        let w = l.len() - l.trim_start_matches(' ').len(); let d = w.abs_diff(last); if matches!(d, 2 | 3 | 4 | 8) && w > last { n[d] += 1; } last = w;
    }
    let best = (2..=8).rev().max_by_key(|i| n[*i]).unwrap_or(4);
    if tabs > n.iter().sum::<usize>() { Unit::Tab } else if n[best] == 0 { Unit::Spaces(4) } else { Unit::Spaces(best) }
}
/// Move a position through edits given in the old text's coordinates, in order.
fn map(p: usize, ch: &[Change], right: bool) -> usize {
    let mut d = 0isize;
    for c in ch {
        let (a, b) = (c.at, c.at + c.del.len());
        if p < a || (p == a && !right) { break; }
        if p >= b { d += c.ins.len() as isize - c.del.len() as isize; continue; }
        d += if right { c.ins.len() as isize } else { 0 } - (p - a) as isize; break;
    }
    (p as isize + d).max(0) as usize
}

impl Buffer {
    pub fn new(t: &str, lang: Lang) -> Buffer {
        let text = clean(t); let unit = detect(&text, lang);
        Buffer { starts: starts(&text), text, wraps: vec![], sels: vec![Sel::at(0)], main: 0, undo: vec![], redo: vec![], weight: 0, open: false, closers: vec![], word: false, line_clip: None, lang, unit, crlf: t.contains("\r\n"), rev: 1, now: 0.0 }
    }
    pub fn set_lang(&mut self, l: Lang) { self.lang = l; self.unit = detect(&self.text, l); }
    pub fn text(&self) -> &str { &self.text }
    /// The text with the line endings it came with.
    pub fn output(&self) -> String { if self.crlf { self.text.replace('\n', "\r\n") } else { self.text.clone() } }
    pub fn sels(&self) -> &[Sel] { &self.sels }
    pub fn main(&self) -> Sel { self.sels[self.main] }

    // ----- lines and columns -----
    pub fn lines(&self) -> usize { self.starts.len() }
    pub fn line_of(&self, p: usize) -> usize { self.starts.partition_point(|s| *s <= p) - 1 }
    pub fn start(&self, line: usize) -> usize { self.starts[line.min(self.starts.len() - 1)] }
    /// End of a line, before its line break.
    pub fn end(&self, line: usize) -> usize { self.starts.get(line + 1).map_or(self.text.len(), |s| s - 1) }
    pub fn line(&self, i: usize) -> &str { &self.text[self.start(i)..self.end(i)] }
    pub fn lead(&self, i: usize) -> &str { let l = self.line(i); &l[..l.len() - l.trim_start_matches(blank).len()] }
    /// Line and column counted from one, the column in visible characters.
    pub fn place(&self, p: usize) -> (usize, usize) { let l = self.line_of(p); (l + 1, self.text[self.start(l)..p].graphemes(true).count() + 1) }
    /// The position of a line and a column of characters, both counted from one.
    pub fn pos(&self, line: usize, col: usize) -> usize { let i = line.max(1).min(self.lines()) - 1; let l = self.line(i); self.snap(self.start(i) + l.char_indices().nth(col.max(1) - 1).map_or(l.len(), |c| c.0)) }
    /// The view row holding `p`: from, to, and whether it ends where the line does.
    fn row(&self, p: usize) -> (usize, usize, bool) {
        let l = self.line_of(p); let (a, b) = (self.start(l), self.end(l)); let k = self.wraps.partition_point(|w| *w <= p);
        let a = k.checked_sub(1).map_or(a, |i| self.wraps[i].max(a)); match self.wraps.get(k) { Some(w) if *w < b => (a, *w, false), _ => (a, b, true) }
    }
    fn col(&self, p: usize) -> usize { let a = self.row(p).0; self.text[a..p].graphemes(true).map(cols).sum() }
    fn at_col(&self, (a, b, last): (usize, usize, bool), col: usize) -> usize {
        let (mut p, mut c) = (a, 0);
        for g in self.text[a..b].graphemes(true) { let w = cols(g); if c + w > col || (!last && p + g.len() >= b) { return if c + w > col && (col - c) * 2 > w && (last || p + g.len() < b) { p + g.len() } else { p }; } c += w; p += g.len(); }
        p
    }
    /// The nearest position at or before `p` that does not split a visible character.
    pub fn snap(&self, p: usize) -> usize {
        let mut p = p.min(self.text.len()); while !self.text.is_char_boundary(p) { p -= 1; }
        if p == 0 || p == self.text.len() || (self.text.as_bytes()[p - 1] < 128 && self.text.as_bytes()[p] < 128) { return p; }
        let l = self.line_of(p); let s = self.start(l); let line = self.line(l); let q = p - s; if q > line.len() { return p; }
        let mut c = GraphemeCursor::new(q, line.len(), true); if c.is_boundary(line, 0) == Ok(false) { c.prev_boundary(line, 0).ok().flatten().unwrap_or(0) + s } else { p }
    }
    fn next(&self, p: usize) -> usize { let l = self.line_of(p); let e = self.end(l); if p >= e { return (p + 1).min(self.text.len()); } p + self.text[p..e].graphemes(true).next().map_or(0, str::len) }
    fn prev(&self, p: usize) -> usize { let s = self.start(self.line_of(p)); if p == s { return p.saturating_sub(1); } p - self.text[s..p].graphemes(true).next_back().map_or(0, str::len) }
    pub fn before(&self, p: usize) -> Option<char> { self.text[..p].chars().next_back() }
    pub fn after(&self, p: usize) -> Option<char> { self.text[p..].chars().next() }
    fn word_right(&self, p: usize) -> usize {
        let e = self.end(self.line_of(p)); if p >= e { return (p + 1).min(self.text.len()); }
        let t = &self.text[p..e]; let r = t.trim_start(); let k = r.chars().next().map_or(0, class); let n = r.len() - r.trim_start_matches(|c| class(c) == k && k > 0).len(); self.snap_up(e - r.len() + n)
    }
    fn word_left(&self, p: usize) -> usize {
        let s = self.start(self.line_of(p)); if p == s { return p.saturating_sub(1); }
        let t = self.text[s..p].trim_end(); let k = t.chars().next_back().map_or(0, class); self.snap(s + t.trim_end_matches(|c| class(c) == k && k > 0).len())
    }
    fn snap_up(&self, p: usize) -> usize { let q = self.snap(p); if q < p { self.next(q) } else { q } }
    /// What a double (2) or triple (3) click at `p` selects.
    pub fn unit_at(&self, p: usize, n: u8) -> Range<usize> {
        let l = self.line_of(p); let (a, b) = (self.start(l), self.end(l));
        match n { 0 | 1 => p..p, 2 => {
            let Some(k) = self.text[p..b].chars().next().or(self.text[a..p].chars().next_back()).map(class) else { return p..p };
            // At the right edge of a word, take that word rather than the space after it.
            let k = match self.text[a..p].chars().next_back() { Some(c) if class(c) == 1 && k != 1 => 1, _ => k };
            let f = |c: char| class(c) == k; let (l, r) = (&self.text[a..p], &self.text[p..b]); self.snap(a + l.trim_end_matches(f).len())..self.snap_up(b - r.trim_start_matches(f).len())
        } _ => a..self.starts.get(l + 1).copied().unwrap_or(b) }
    }

    // ----- cursors -----
    /// Put cursors in order and join the ones that touch.
    fn tidy(&mut self) {
        let mut v: Vec<(Sel, bool)> = std::mem::take(&mut self.sels).into_iter().enumerate().map(|(i, s)| (Sel { anchor: self.snap(s.anchor), head: self.snap(s.head), goal: s.goal }, i == self.main)).collect();
        v.sort_by_key(|(s, _)| (s.min(), s.max()));
        let mut o: Vec<(Sel, bool)> = vec![];
        for (s, m) in v {
            if let Some((l, lm)) = o.last_mut() && (s.min() < l.max() || (s.min() == l.max() && (s.is_empty() || l.is_empty()))) {
                let (a, b) = (l.min(), l.max().max(s.max())); let back = if l.is_empty() || (m && !s.is_empty()) { s.head < s.anchor } else { l.head < l.anchor };
                let goal = if m { s.goal } else { l.goal }; *l = if back { Sel::new(b, a) } else { Sel::new(a, b) }; l.goal = goal; *lm |= m; continue;
            }
            o.push((s, m));
        }
        self.main = o.iter().position(|x| x.1).unwrap_or(0); self.sels = o.into_iter().map(|x| x.0).collect(); if self.sels.is_empty() { self.sels.push(Sel::at(0)); }
    }
    fn moved(&mut self) {
        self.tidy(); self.open = false; self.word = false;
        let c = std::mem::take(&mut self.closers); self.closers = c.into_iter().filter(|c| self.sels.iter().any(|s| s.head <= *c && self.line_of(s.head) == self.line_of(*c))).collect();
    }
    pub fn set_sels(&mut self, v: Vec<Sel>, main: usize) { if !v.is_empty() { self.main = main.min(v.len() - 1); self.sels = v; self.moved(); } }
    pub fn select(&mut self, r: Range<usize>) { self.set_sels(vec![Sel::new(r.start, r.end)], 0); }
    /// Move the newest cursor to `p`, stretching its selection when asked. Without `add`, other cursors go away.
    pub fn click(&mut self, p: usize, extend: bool) { let a = if extend { self.main().anchor } else { p }; self.set_sels(vec![Sel::new(a, p)], 0); }
    /// Alt+click: a new cursor, or remove the one already there.
    pub fn toggle_caret(&mut self, p: usize) {
        let p = self.snap(p); if self.sels.len() > 1 && let Some(i) = self.sels.iter().position(|s| s.is_empty() && s.head == p) { self.sels.remove(i); self.main = self.sels.len() - 1; return self.moved(); }
        self.sels.push(Sel::at(p)); self.main = self.sels.len() - 1; self.moved();
    }
    /// Dragging: the newest cursor covers what was first pressed and what is under the mouse now.
    pub fn drag(&mut self, from: Range<usize>, to: Range<usize>) { self.sels[self.main] = if to.start < from.start { Sel::new(from.end, to.start) } else { Sel::new(from.start, to.end.max(from.end)) }; self.moved(); }
    pub fn collapse(&mut self) -> bool {
        let m = self.main(); if self.sels.len() == 1 && m.is_empty() { return false; }
        let keep = if self.sels.len() > 1 { m } else { Sel::at(m.head) }; self.set_sels(vec![keep], 0); true
    }
    pub fn select_all(&mut self) { self.select(0..self.text.len()); }
    pub fn mv(&mut self, m: Move, extend: bool) {
        for i in 0..self.sels.len() {
            let s = self.sels[i]; let h = s.head; let mut goal = None;
            let p = match m {
                Move::Left if !extend && !s.is_empty() => s.min(), Move::Right if !extend && !s.is_empty() => s.max(),
                Move::Left => self.prev(h), Move::Right => self.next(h), Move::WordLeft => self.word_left(h), Move::WordRight => self.word_right(h), Move::Top => 0, Move::Bottom => self.text.len(),
                Move::Home => { let l = self.line_of(h); let t = self.start(l) + self.lead(l).len(); if h == t { self.start(l) } else { t } } Move::End => self.end(self.line_of(h)),
                Move::Up(n) | Move::Down(n) => { let c = s.goal.unwrap_or_else(|| self.col(h)); goal = Some(c); self.vertical(h, c, matches!(m, Move::Down(_)), n) }
            };
            self.sels[i] = Sel { anchor: if extend { s.anchor } else { p }, head: p, goal };
        }
        self.moved();
    }
    /// `n` rows up or down from `p`, stopping at the first or last position of the text.
    fn vertical(&self, mut p: usize, c: usize, down: bool, n: usize) -> usize {
        for k in 0..n { let r = self.row(p);
            if down { if r.1 >= self.text.len() { return if k == 0 { self.text.len() } else { p }; } p = self.at_col(self.row(if r.2 { r.1 + 1 } else { r.1 }), c); }
            else { if r.0 == 0 { return if k == 0 { 0 } else { p }; } p = self.at_col(self.row(r.0 - 1), c); } }
        p
    }
    /// One more cursor above or below every cursor.
    pub fn add_caret(&mut self, down: bool) {
        let mut v = self.sels.clone(); let mut main = None;
        for (i, s) in self.sels.iter().enumerate() { let c = s.goal.unwrap_or_else(|| self.col(s.head)); let r = self.row(s.head); if if down { r.1 >= self.text.len() } else { r.0 == 0 } { continue; }
            if i == self.main || main.is_none() { main = Some(v.len()); } let p = self.vertical(s.head, c, down, 1); v.push(Sel { anchor: p, head: p, goal: Some(c) }); }
        if let Some(m) = main { self.set_sels(v, m); }
    }
    pub fn select_lines(&mut self) {
        for s in 0..self.sels.len() { let r = self.sels[s]; let a = self.start(self.line_of(r.min())); let l = self.line_of(r.max()); self.sels[s] = Sel::new(a, self.starts.get(l + 1).copied().unwrap_or(self.text.len())); }
        self.moved();
    }
    /// Ctrl+D: first the word under the cursor, then one more place with the same text each time.
    pub fn select_next(&mut self) {
        if self.sels.iter().any(Sel::is_empty) { let v = self.sels.iter().map(|s| if s.is_empty() { let r = self.unit_at(s.head, 2); if self.text[r.clone()].trim().is_empty() { *s } else { Sel::new(r.start, r.end) } } else { *s }).collect(); let m = self.main; self.set_sels(v, m); self.word = true; return; }
        let word = self.word; let q = self.text[self.main().range()].to_string(); let hits = self.find(&q, true, word); let from = self.main().max();
        let free = |r: &&Range<usize>| !self.sels.iter().any(|s| s.min() < r.end && r.start < s.max());
        let Some(r) = hits.iter().filter(|r| r.start >= from).find(free).or_else(|| hits.iter().find(free)).cloned() else { return };
        self.sels.push(Sel::new(r.start, r.end)); self.main = self.sels.len() - 1; self.moved(); self.word = word;
    }
    pub fn select_all_same(&mut self) {
        if self.main().is_empty() { self.select_next(); } if self.main().is_empty() { return; }
        let word = self.word; let q = self.text[self.main().range()].to_string(); let hits = self.find(&q, true, word); let m = self.main();
        let main = hits.iter().position(|r| r.start == m.min()).unwrap_or(0); self.set_sels(hits.into_iter().map(|r| Sel::new(r.start, r.end)).collect(), main); self.word = word;
    }
    /// Every place `q` occurs, without overlaps.
    pub fn find(&self, q: &str, case: bool, word: bool) -> Vec<Range<usize>> {
        let mut o = vec![]; if q.is_empty() { return o; }
        let ok = |r: &Range<usize>| !word || (!(self.before(r.start).is_some_and(word_char) && q.chars().next().is_some_and(word_char)) && !(self.after(r.end).is_some_and(word_char) && q.chars().next_back().is_some_and(word_char)));
        if case { let mut p = 0; while let Some(i) = self.text[p..].find(q) { let r = p + i..p + i + q.len(); if ok(&r) { p = r.end; o.push(r); } else { p = r.start + q.chars().next().map_or(1, char::len_utf8); } } return o; }
        let low = |c: char| c.to_lowercase().next().unwrap_or(c); let q2: Vec<char> = q.chars().map(low).collect(); let mut end = 0;
        for (i, c) in self.text.char_indices() { if i < end || low(c) != q2[0] { continue; }
            let mut it = self.text[i..].chars(); let mut n = 0; if q2.iter().all(|k| it.next().is_some_and(|c| { n += c.len_utf8(); low(c) == *k })) { let r = i..i + n; if ok(&r) { end = r.end; o.push(r); } } }
        o
    }

    // ----- edits -----
    fn apply(&mut self, kind: Kind, mut eds: Vec<Ed>, after: After) {
        eds.retain(|e| !e.at.is_empty() || !e.ins.is_empty()); if eds.is_empty() { if let After::Set(v) = after { let m = self.main; self.set_sels(v, m); } return; }
        eds.sort_by_key(|e| (e.at.start, e.at.end));
        let mut v: Vec<Ed> = vec![]; for e in eds { match v.last_mut() { Some(l) if e.at.start < l.at.end => { l.at.end = l.at.end.max(e.at.end); l.ins += &e.ins; } _ => v.push(e) } }
        let before = self.sels.clone(); let ch: Vec<Change> = v.into_iter().map(|e| Change { at: e.at.start, del: self.text[e.at].to_string(), ins: e.ins }).collect();
        self.splice(&ch);
        let (sels, keep_main) = match after {
            After::Carets => (before.iter().map(|s| Sel::at(map(s.max(), &ch, true))).collect(), self.main),
            After::Keep => (before.iter().map(|s| if s.is_empty() { Sel::at(map(s.head, &ch, true)) } else { let (a, b) = (map(s.min(), &ch, false), map(s.max(), &ch, true)); if s.head < s.anchor { Sel::new(b, a) } else { Sel::new(a, b) } }).collect(), self.main),
            After::Set(v) => (v, self.main),
        };
        self.sels = sels; self.main = keep_main; self.tidy();
        self.closers = std::mem::take(&mut self.closers).into_iter().filter(|c| !ch.iter().any(|e| *c >= e.at && *c < e.at + e.del.len())).map(|c| map(c, &ch, true)).collect();
        let join = self.undo.last().is_some_and(|g| g.kind == kind && match kind {
            Kind::Other => false, Kind::Outside => true,
            _ => self.open && self.now - g.time < 2.0 && same(&g.after, &before) && !(kind == Kind::Type && ch[0].ins.chars().next().is_some_and(|c| !c.is_whitespace()) && g.steps.last().and_then(|s| s[0].ins.chars().next_back()).is_some_and(char::is_whitespace)) });
        if join { let g = self.undo.last_mut().unwrap(); self.weight += ch.iter().map(|c| c.del.len() + c.ins.len() + 64).sum::<usize>(); g.steps.push(ch); g.after = self.sels.clone(); g.time = self.now;
            if kind == Kind::Outside && g.steps.len() > 1 { // only the first and last state matter
                let mut t = self.text.clone(); for s in g.steps.iter().rev() { t = rewrite(&t, &inverse(s)); } self.weight -= g.weight(); g.steps = vec![diff(&t, &self.text)]; self.weight += g.weight(); }
        } else { let g = Group { kind, steps: vec![ch], before, after: self.sels.clone(), time: self.now }; self.weight += g.weight(); self.undo.push(g); }
        while self.undo.len() > 1 && (self.weight > 64 << 20 || self.undo.len() > 5000) { let g = self.undo.remove(0); self.weight -= g.weight(); }
        self.redo.clear(); self.open = true; self.word = false;
    }
    fn splice(&mut self, ch: &[Change]) { self.text = rewrite(&self.text, ch); self.starts = starts(&self.text); self.wraps.clear(); self.rev += 1; }
    fn travel(&mut self, back: bool) -> bool {
        let Some(g) = (if back { self.undo.pop() } else { self.redo.pop() }) else { return false };
        if back { for s in g.steps.iter().rev() { let i = inverse(s); self.splice(&i); } } else { for s in &g.steps { self.splice(s); } }
        self.sels = if back { g.before.clone() } else { g.after.clone() }; self.main = self.sels.len() - 1; self.closers.clear(); self.moved();
        if back { self.weight -= g.weight(); self.redo.push(g); } else { self.weight += g.weight(); self.undo.push(g); } true
    }
    pub fn undo(&mut self) -> bool { self.travel(true) }
    pub fn redo(&mut self) -> bool { self.travel(false) }
    /// The text was changed by someone else: take it over and keep cursors on the text they were on.
    pub fn set_text(&mut self, t: &str) {
        self.crlf = t.contains("\r\n"); let t = clean(t); let d = diff(&self.text, &t); if d[0].del.is_empty() && d[0].ins.is_empty() { return; }
        self.apply(Kind::Outside, d.into_iter().map(|c| Ed { at: c.at..c.at + c.del.len(), ins: c.ins }).collect(), After::Keep); self.closers.clear();
    }
    fn each(&self, f: impl Fn(&Sel) -> Ed) -> Vec<Ed> { self.sels.iter().map(f).collect() }
    /// Put `t` at every cursor, replacing selections.
    pub fn insert(&mut self, t: &str) { let t = clean(t); self.apply(Kind::Other, self.each(|s| Ed { at: s.range(), ins: t.clone() }), After::Carets); }
    /// Replace ranges and leave a cursor `back` bytes before the end of each new text.
    fn put(&mut self, kind: Kind, v: Vec<(Range<usize>, String, usize)>) {
        let mut d = 0isize; let mut at = vec![]; for (r, s, back) in &v { d += s.len() as isize - r.len() as isize; at.push(Sel::at((r.end as isize + d) as usize - back)); }
        self.apply(kind, v.into_iter().map(|(at, ins, _)| Ed { at, ins }).collect(), After::Set(at));
    }
    /// Replace the `n` characters before each cursor, for accepting a completion.
    pub fn complete(&mut self, n: usize, t: &str, back: usize) {
        let v = self.sels.iter().map(|s| { let l = self.start(self.line_of(s.head)); let a = self.text[l..s.head].char_indices().rev().take(n).last().map_or(s.head, |c| l + c.0); (a..s.max().max(s.head), t.to_string(), back) }).collect::<Vec<_>>();
        if v.windows(2).all(|w| w[0].0.end <= w[1].0.start) { self.put(Kind::Other, v); if back > 0 { self.closers = self.sels.iter().map(|s| s.head).collect(); } }
    }
    /// Typed text. `quiet` says whether a position is inside a comment or string, where brackets are not paired.
    pub fn type_text(&mut self, t: &str, quiet: &dyn Fn(usize) -> bool) {
        let mut it = t.chars(); let (Some(c), None) = (it.next(), it.next()) else { return self.insert(t) };
        let quote = self.lang.quotes().contains(c); let empty = self.sels.iter().all(Sel::is_empty); let n = c.len_utf8();
        if (opening(c).is_some() || quote) && empty && self.sels.iter().all(|s| self.after(s.head) == Some(c) && self.closers.contains(&s.head)) {
            let at: Vec<usize> = self.sels.iter().map(|s| s.head).collect(); self.closers.retain(|p| !at.contains(p)); let c = std::mem::take(&mut self.closers); for s in &mut self.sels { *s = Sel::at(s.head + n); } self.tidy(); self.closers = c; return;
        }
        let close = closing(c).or(quote.then_some(c));
        if let Some(q) = close {
            if self.sels.iter().all(|s| !s.is_empty()) {
                let e = self.sels.iter().flat_map(|s| [Ed { at: s.min()..s.min(), ins: c.into() }, Ed { at: s.max()..s.max(), ins: q.into() }]).collect();
                let v = self.sels.iter().enumerate().map(|(i, s)| { let d = 2 * i + 1; Sel::new(s.anchor + d, s.head + d) }).collect(); return self.apply(Kind::Other, e, After::Set(v));
            }
            let room = |s: &Sel| self.after(s.head).is_none_or(|c| c.is_whitespace() || opening(c).is_some() || matches!(c, ',' | ';' | ':')) && !quiet(s.head);
            let fits = |s: &Sel| !quote || !self.before(s.head).is_some_and(|b| b == c || (word_char(b) && !(self.lang == Lang::Py && matches!(self.text[self.unit_at(s.head, 2)].to_lowercase().as_str(), "f" | "r" | "b" | "rf" | "fr"))));
            if empty && self.sels.iter().all(|s| room(s) && fits(s)) {
                let v = self.sels.iter().map(|s| (s.range(), format!("{c}{q}"), 1)).collect(); self.put(Kind::Type, v); let c: Vec<usize> = self.sels.iter().map(|s| s.head).collect(); self.closers.extend(c); return;
            }
        }
        // A closing bracket that starts a line goes back to the indentation of the line that opened it.
        if let Some(o) = opening(c) && empty && self.sels.len() == 1 {
            let h = self.main().head; let l = self.line_of(h); let s = self.start(l);
            if h > s && self.text[s..h].chars().all(blank) { let mut d = 0; let open = self.text[..s].char_indices().rev().find(|(i, x)| { if quiet(*i) { return false; } if *x == c { d += 1; } else if *x == o { d -= 1; } d < 0 }).map(|x| x.0);
                if let Some(p) = open { let ins = format!("{}{c}", self.lead(self.line_of(p))); return self.put(Kind::Type, vec![(s..h, ins, 0)]); } }
        }
        self.apply(Kind::Type, self.each(|s| Ed { at: s.range(), ins: t.into() }), After::Carets);
    }
    pub fn newline(&mut self) {
        let unit = self.unit.text(); let py = self.lang == Lang::Py;
        let v = self.sels.iter().map(|s| {
            let l = self.line_of(s.min()); let a = self.start(l); let head = &self.text[a..s.min()]; let lead = &head[..head.len() - head.trim_start_matches(blank).len()];
            let (p, n) = (head.trim_end().chars().next_back(), self.after(s.max())); let mut ins = format!("\n{lead}"); let mut back = 0;
            let deeper = p.is_some_and(|p| closing(p).is_some() || (p == ':' && py));
            if deeper { ins += &unit; if p.and_then(closing).is_some_and(|c| n == Some(c)) { let tail = format!("\n{lead}"); back = tail.len(); ins += &tail; } }
            else if py && matches!(head.split_whitespace().next(), Some("return" | "pass" | "break" | "continue" | "raise")) { ins.truncate(ins.len() - if ins.ends_with(&unit) { unit.len() } else { 0 }); }
            // Do not leave the spaces of an empty line behind.
            let from = if s.is_empty() && !head.is_empty() && self.line(l).chars().all(blank) { a } else { s.min() }; (from..s.max(), ins, back)
        }).collect::<Vec<_>>();
        if v.windows(2).all(|w| w[0].0.end <= w[1].0.start) { self.put(Kind::Other, v) } else { self.insert("\n") }
    }
    pub fn backspace(&mut self, word: bool) {
        let e = self.each(|s| {
            if !s.is_empty() { return Ed { at: s.range(), ins: String::new() }; } let h = s.head; let l = self.start(self.line_of(h));
            let r = if word { self.word_left(h)..h } else if let (Some(a), Some(b)) = (self.before(h), self.after(h)) && (closing(a) == Some(b) || (a == b && self.closers.contains(&h))) { h - 1..h + 1 }
                else if h > l && self.text[l..h].bytes().all(|b| b == b' ') { let u = self.unit.cols(); h - ((h - l - 1) % u + 1)..h } else { self.prev(h)..h };
            Ed { at: r, ins: String::new() }
        });
        self.apply(if word { Kind::Other } else { Kind::Back }, e, After::Carets);
    }
    pub fn delete(&mut self, word: bool) {
        let e = self.each(|s| Ed { at: if !s.is_empty() { s.range() } else if word { s.head..self.word_right(s.head) } else { s.head..self.next(s.head) }, ins: String::new() }); self.apply(if word { Kind::Other } else { Kind::Del }, e, After::Carets);
    }
    /// Lines touched by the cursors, joined into blocks.
    fn blocks(&self) -> Vec<(usize, usize)> {
        let mut v: Vec<(usize, usize)> = vec![];
        for s in &self.sels { let (a, mut b) = (self.line_of(s.min()), self.line_of(s.max())); if b > a && s.max() == self.start(b) { b -= 1; } match v.last_mut() { Some(l) if a <= l.1 + 1 => l.1 = l.1.max(b), _ => v.push((a, b)) } }
        v
    }
    fn block_text(&self, (a, b): (usize, usize)) -> &str { &self.text[self.start(a)..self.end(b)] }
    /// Move every cursor by what `f` says for the block it is in.
    fn shifted(&self, b: &[(usize, usize)], f: impl Fn(usize) -> isize) -> Vec<Sel> {
        self.sels.iter().map(|s| { let l = self.line_of(s.min()); let i = b.iter().position(|b| l >= b.0 && l <= b.1).unwrap_or(0); let m = |p: usize| (p as isize + f(i)).max(0) as usize; Sel::new(m(s.anchor), m(s.head)) }).collect()
    }
    pub fn tab(&mut self) {
        let lines = self.sels.iter().any(|s| self.line_of(s.min()) != self.line_of(s.max()));
        if lines {
            let u = self.unit.text(); let e = self.blocks().iter().flat_map(|(a, b)| *a..=*b).filter(|l| !self.line(*l).trim().is_empty()).map(|l| { let s = self.start(l); Ed { at: s..s, ins: u.clone() } }).collect(); return self.apply(Kind::Other, e, After::Keep);
        }
        let e = self.each(|s| { let c: usize = self.text[self.start(self.line_of(s.min()))..s.min()].graphemes(true).map(cols).sum(); Ed { at: s.range(), ins: match self.unit { Unit::Tab => "\t".into(), Unit::Spaces(n) => " ".repeat(n - c % n) } } }); self.apply(Kind::Other, e, After::Carets);
    }
    pub fn outdent(&mut self) {
        let e = self.blocks().iter().flat_map(|(a, b)| *a..=*b).map(|l| { let (s, w) = (self.start(l), self.lead(l)); let n = if w.starts_with('\t') { 1 } else { let k = w.len() - w.trim_start_matches(' ').len(); let u = self.unit.cols(); if k == 0 { 0 } else { (k - 1) % u + 1 } }; Ed { at: s..s + n, ins: String::new() } }).collect(); self.apply(Kind::Other, e, After::Keep);
    }
    pub fn toggle_comment(&mut self) {
        let Some(tok) = self.lang.comment() else { return }; let mut ls: Vec<usize> = self.blocks().iter().flat_map(|(a, b)| *a..=*b).collect();
        if ls.iter().any(|l| !self.line(*l).trim().is_empty()) { ls.retain(|l| !self.line(*l).trim().is_empty()); }
        let on = ls.iter().all(|l| self.line(*l).trim_start_matches(blank).starts_with(tok)); let col = ls.iter().map(|l| self.lead(*l).len()).min().unwrap_or(0);
        let e = ls.iter().map(|l| { let (s, w) = (self.start(*l), self.lead(*l).len()); if on { let r = &self.line(*l)[w + tok.len()..]; Ed { at: s + w..s + w + tok.len() + r.starts_with(' ') as usize, ins: String::new() } } else { Ed { at: s + col..s + col, ins: format!("{tok} ") } } }).collect(); self.apply(Kind::Other, e, After::Keep);
    }
    pub fn move_lines(&mut self, down: bool) {
        let b = self.blocks(); let last = self.lines() - 1; let can = |i: usize| if down { b[i].1 < last } else { b[i].0 > 0 }; let mut e = vec![];
        for (i, (x, y)) in b.iter().enumerate() { if !can(i) { continue; }
            if down { let n = self.line(y + 1).to_string(); e.push(Ed { at: self.end(*y)..self.end(y + 1), ins: String::new() }); e.push(Ed { at: self.start(*x)..self.start(*x), ins: n + "\n" }); }
            else { let p = self.line(x - 1).to_string(); e.push(Ed { at: self.start(x - 1)..self.start(*x), ins: String::new() }); e.push(Ed { at: self.end(*y)..self.end(*y), ins: format!("\n{p}") }); } }
        let v = self.shifted(&b, |i| if !can(i) { 0 } else if down { self.line(b[i].1 + 1).len() as isize + 1 } else { -(self.line(b[i].0 - 1).len() as isize + 1) }); self.apply(Kind::Other, e, After::Set(v));
    }
    pub fn copy_lines(&mut self, down: bool) {
        let b = self.blocks(); let n: Vec<isize> = b.iter().map(|b| self.block_text(*b).len() as isize + 1).collect(); let e = b.iter().map(|x| { let p = self.end(x.1); Ed { at: p..p, ins: format!("\n{}", self.block_text(*x)) } }).collect();
        let v = self.shifted(&b, |i| n[..i + down as usize].iter().sum()); self.apply(Kind::Other, e, After::Set(v));
    }
    pub fn delete_lines(&mut self) {
        let e = self.blocks().iter().map(|(a, b)| { let r = match self.starts.get(b + 1) { Some(n) => self.start(*a)..*n, None => self.start(*a).saturating_sub(1)..self.end(*b) }; Ed { at: r, ins: String::new() } }).collect();
        // Stay in the same column of the line that takes the place.
        let c: Vec<usize> = self.sels.iter().map(|s| self.col(s.head)).collect(); self.apply(Kind::Other, e, After::Carets);
        if self.sels.len() == 1 { let p = self.sels[0].head; let l = self.line_of(p); let q = self.at_col((self.start(l), self.end(l), true), c[0]); self.sels = vec![Sel::at(q)]; if let Some(g) = self.undo.last_mut() { g.after = self.sels.clone(); } }
    }
    pub fn insert_line(&mut self, below: bool) {
        let unit = self.unit.text(); let mut seen = vec![];
        let mut v: Vec<(Range<usize>, String, usize)> = vec![];
        for s in &self.sels { let l = self.line_of(s.head); if seen.contains(&l) { continue; } seen.push(l); let lead = self.lead(l); let t = self.line(l).trim_end();
            let deep = below && t.chars().next_back().is_some_and(|c| closing(c).is_some() || (c == ':' && self.lang == Lang::Py)); let p = if below { self.end(l) } else { self.start(l) };
            v.push((p..p, if below { format!("\n{lead}{}", if deep { &unit } else { "" }) } else { format!("{lead}\n") }, !below as usize)); }
        self.main = 0; self.put(Kind::Other, v);
    }
    /// What Ctrl+C copies: the selections, or whole lines when nothing is selected.
    pub fn copy(&mut self) -> String {
        let empty = self.sels.iter().all(Sel::is_empty); let t = if empty { self.blocks().iter().map(|b| self.block_text(*b).to_string() + "\n").collect() } else { self.sels.iter().filter(|s| !s.is_empty()).map(|s| &self.text[s.range()]).collect::<Vec<_>>().join("\n") };
        self.line_clip = empty.then(|| t.clone()); if self.crlf { t.replace('\n', "\r\n") } else { t }
    }
    pub fn cut(&mut self) -> String { let t = self.copy(); if self.sels.iter().all(Sel::is_empty) { self.delete_lines(); } else { self.apply(Kind::Other, self.each(|s| Ed { at: s.range(), ins: String::new() }), After::Carets); } t }
    pub fn paste(&mut self, t: &str) {
        let t = clean(t);
        if self.line_clip.as_deref() == Some(&t) && self.sels.iter().all(Sel::is_empty) { let e = self.blocks().iter().map(|b| { let p = self.start(b.0); Ed { at: p..p, ins: t.clone() } }).collect(); return self.apply(Kind::Other, e, After::Keep); }
        let l: Vec<&str> = t.strip_suffix('\n').unwrap_or(&t).split('\n').collect();
        if self.sels.len() > 1 && l.len() == self.sels.len() { let e = self.sels.iter().zip(l).map(|(s, l)| Ed { at: s.range(), ins: l.into() }).collect(); return self.apply(Kind::Other, e, After::Carets); }
        self.insert(&t);
    }
    /// Replace each of `at` with `t` as one step.
    pub fn replace(&mut self, at: &[Range<usize>], t: &str) { let t = clean(t); self.apply(Kind::Other, at.iter().map(|r| Ed { at: r.clone(), ins: t.clone() }).collect(), After::Keep); }
    /// Input methods may ask to remove characters around the cursor.
    pub fn delete_around(&mut self, before: usize, after: usize) {
        let e = self.each(|s| { let a = self.text[..s.min()].char_indices().rev().take(before).last().map_or(s.min(), |c| c.0); let b = self.text[s.max()..].chars().take(after).map(char::len_utf8).sum::<usize>() + s.max(); Ed { at: a..b, ins: String::new() } }); self.apply(Kind::Other, e, After::Carets);
    }

    // ----- brackets -----
    /// The bracket touching `p` and its partner.
    pub fn bracket(&self, p: usize, quiet: &dyn Fn(usize) -> bool) -> Option<(usize, usize)> {
        let is = |c: char| closing(c).is_some() || opening(c).is_some();
        let i = if self.after(p).is_some_and(is) && !quiet(p) { p } else if self.before(p).is_some_and(is) && !quiet(p - 1) { p - 1 } else { return None };
        let c = self.after(i)?; let mut d = 0; let mut step = |(k, x): (usize, char), up: char, dn: char| { if x != up && x != dn || quiet(k) { return false; } if x == up { d += 1; } else { d -= 1; } d == 0 };
        let j = if let Some(e) = closing(c) { self.text[i..].char_indices().map(|x| (i + x.0, x.1)).find(|x| step(*x, c, e))?.0 } else { self.text[..=i].char_indices().rev().find(|x| step(*x, c, opening(c).unwrap()))?.0 };
        Some((i, j))
    }
    pub fn jump_bracket(&mut self, quiet: &dyn Fn(usize) -> bool) {
        let v = self.sels.iter().map(|s| Sel::at(match self.bracket(s.head, quiet) { Some((_, j)) => j, None => self.text[s.head..].char_indices().find(|(i, c)| (closing(*c).is_some() || opening(*c).is_some()) && !quiet(s.head + i)).map_or(s.head, |x| s.head + x.0) })).collect(); let m = self.main; self.set_sels(v, m);
    }
}
/// `ch` in the old text's coordinates, applied all at once.
fn rewrite(t: &str, ch: &[Change]) -> String {
    let mut o = String::with_capacity(t.len() + ch.iter().map(|c| c.ins.len()).sum::<usize>()); let mut p = 0;
    for c in ch { o += &t[p..c.at]; o += &c.ins; p = c.at + c.del.len(); } o + &t[p..]
}
fn inverse(ch: &[Change]) -> Vec<Change> { let mut d = 0isize; ch.iter().map(|c| { let at = (c.at as isize + d) as usize; d += c.ins.len() as isize - c.del.len() as isize; Change { at, del: c.ins.clone(), ins: c.del.clone() } }).collect() }
/// One change that turns `a` into `b`, leaving out what is equal at both ends.
fn diff(a: &str, b: &str) -> Vec<Change> {
    let mut s = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count(); while !a.is_char_boundary(s) || !b.is_char_boundary(s) { s -= 1; }
    let mut e = a[s..].bytes().rev().zip(b[s..].bytes().rev()).take_while(|(x, y)| x == y).count(); while !a.is_char_boundary(a.len() - e) || !b.is_char_boundary(b.len() - e) { e -= 1; }
    vec![Change { at: s, del: a[s..a.len() - e].into(), ins: b[s..b.len() - e].into() }]
}

#[cfg(test)]
mod tests {
    use super::*;
    const NO: &dyn Fn(usize) -> bool = &|_| false;
    /// Build a buffer from text where `|` marks cursors and `<`..`>` around text ending in `|` marks nothing special.
    fn buf(t: &str, lang: Lang) -> Buffer {
        let (mut o, mut v, mut a) = (String::new(), vec![], None);
        for c in t.chars() { match c { '«' => a = Some(o.len()), '»' => {} '|' => { v.push(o.len()); } c => o.push(c) } }
        let mut b = Buffer::new(&o, lang); let n = v.len(); let s = v.into_iter().map(|p| Sel::new(a.unwrap_or(p), p)).collect(); if n > 0 { b.set_sels(s, n - 1); } b
    }
    fn wg(t: &str) -> Buffer { buf(t, Lang::Wgsl) }
    /// The reverse: `|` at each cursor, `«` at the anchor of a selection.
    fn show(b: &Buffer) -> String {
        let mut m: Vec<(usize, char)> = b.sels.iter().flat_map(|s| if s.is_empty() { vec![(s.head, '|')] } else { vec![(s.anchor, '«'), (s.head, '|')] }).collect(); m.sort_by_key(|x| x.0);
        let mut t = b.text.clone(); for (p, c) in m.into_iter().rev() { t.insert(p, c); } t
    }
    fn typed(b: &mut Buffer, t: &str) { for c in t.chars() { b.type_text(&c.to_string(), NO); } }
    fn check(b: &Buffer) {
        assert_eq!(b.starts, starts(&b.text)); assert!(b.main < b.sels.len());
        for s in &b.sels { assert_eq!(b.snap(s.head), s.head); assert_eq!(b.snap(s.anchor), s.anchor); }
        for w in b.sels.windows(2) { assert!(w[0].max() <= w[1].min() && !(w[0].max() == w[1].min() && (w[0].is_empty() || w[1].is_empty())), "{:?}", b.sels); }
    }
    macro_rules! t { ($from:expr, $f:expr, $to:expr) => {{ let mut b = wg($from); #[allow(clippy::redundant_closure_call)] ($f)(&mut b); check(&b); assert_eq!(show(&b), $to); let end = b.text.clone(); if b.undo() { while b.undo() {} let start = wg($from); assert_eq!(b.text, start.text, "undo"); while b.redo() {} assert_eq!(b.text, end, "redo"); } }}; }

    #[test] fn comments() {
        t!("a|\n  b", |b: &mut Buffer| b.toggle_comment(), "// a|\n  b"); t!("// a|\n  b", |b: &mut Buffer| b.toggle_comment(), "a|\n  b"); t!("//a|", |b: &mut Buffer| b.toggle_comment(), "a|");
        t!("  «a\n\n    b|", |b: &mut Buffer| b.toggle_comment(), "  «// a\n\n  //   b|"); t!("«// a\nb|", |b: &mut Buffer| b.toggle_comment(), "«// // a\n// b|"); t!("|", |b: &mut Buffer| b.toggle_comment(), "// |");
        let mut b = buf("x|", Lang::Py); b.toggle_comment(); assert_eq!(show(&b), "# x|"); let mut b = buf("x|", Lang::Json); b.toggle_comment(); assert_eq!(show(&b), "x|");
    }
    #[test] fn indenting() {
        t!("a|b", |b: &mut Buffer| b.tab(), "a   |b"); t!("|", |b: &mut Buffer| b.tab(), "    |"); t!("«a\n\nb|\nc", |b: &mut Buffer| b.tab(), "«    a\n\n    b|\nc");
        t!("«a\nb\n|c", |b: &mut Buffer| b.tab(), "«    a\n    b\n|c"); t!("      a|", |b: &mut Buffer| b.outdent(), "    a|"); t!("«    a\n b\nc|", |b: &mut Buffer| b.outdent(), "«a\nb\nc|"); t!("\ta|", |b: &mut Buffer| b.outdent(), "a|");
        assert_eq!(Buffer::new("a {\n  b {\n    c\n  }\n}", Lang::Wgsl).unit, Unit::Spaces(2)); assert_eq!(Buffer::new("a:\n\tb\n\tc", Lang::Py).unit, Unit::Tab); assert_eq!(Buffer::new("a:\n   b\n", Lang::Py).unit, Unit::Spaces(3)); assert_eq!(Buffer::new("a", Lang::Py).unit, Unit::Spaces(4));
        let mut b = buf("a|", Lang::Table); b.tab(); assert_eq!(b.text(), "a\t");
    }
    #[test] fn moving_and_copying_lines() {
        t!("a\nb|\nc", |b: &mut Buffer| b.move_lines(false), "b|\na\nc"); t!("a\nb|\nc", |b: &mut Buffer| b.move_lines(true), "a\nc\nb|"); t!("a|\nb", |b: &mut Buffer| b.move_lines(false), "a|\nb"); t!("a\nb|", |b: &mut Buffer| b.move_lines(true), "a\nb|");
        t!("a|\nb\nc|\nd", |b: &mut Buffer| b.move_lines(true), "b\na|\nd\nc|"); t!("a\nb|\nc\nd|", |b: &mut Buffer| b.move_lines(false), "b|\na\nd|\nc"); t!("a\n«b\nc\n|d", |b: &mut Buffer| b.move_lines(false), "«b\nc\n|a\nd");
        t!("a|\nb", |b: &mut Buffer| b.copy_lines(true), "a\na|\nb"); t!("a|\nb", |b: &mut Buffer| b.copy_lines(false), "a|\na\nb"); t!("a|\nx\nb|", |b: &mut Buffer| b.copy_lines(true), "a\na|\nx\nb\nb|"); t!("«a\nb|", |b: &mut Buffer| b.copy_lines(true), "a\nb\n«a\nb|");
    }
    #[test] fn deleting_and_inserting_lines() {
        t!("abc\nde|f\nghi", |b: &mut Buffer| b.delete_lines(), "abc\ngh|i"); t!("a\nb|", |b: &mut Buffer| b.delete_lines(), "a|"); t!("a|", |b: &mut Buffer| b.delete_lines(), "|"); t!("a|\nb\nc|\nd", |b: &mut Buffer| b.delete_lines(), "|b\n|d");
        t!("  a|b\nc", |b: &mut Buffer| b.insert_line(true), "  ab\n  |\nc"); t!("  a|b\nc", |b: &mut Buffer| b.insert_line(false), "  |\n  ab\nc"); t!("if {|\n}", |b: &mut Buffer| b.insert_line(true), "if {\n    |\n}"); t!("a|\nb|", |b: &mut Buffer| b.insert_line(true), "a\n|\nb\n|");
    }
    #[test] fn selecting_lines_and_occurrences() {
        t!("a\nb|c\nd", |b: &mut Buffer| b.select_lines(), "a\n«bc\n|d"); t!("a\nb|c\nd", |b: &mut Buffer| { b.select_lines(); b.select_lines() }, "a\n«bc\nd|");
        t!("foo| bar foo food foo", |b: &mut Buffer| b.select_next(), "«foo| bar foo food foo"); t!("foo| bar foo food foo", |b: &mut Buffer| { b.select_next(); b.select_next(); b.select_next() }, "«foo| bar «foo| food «foo|");
        t!("a foo| foo", |b: &mut Buffer| { b.select_next(); b.select_next(); typed(b, "xy") }, "a xy| xy|"); t!("«fo|o foo", |b: &mut Buffer| b.select_next(), "«fo|o «fo|o");
        t!("x a x| x", |b: &mut Buffer| { b.select_next(); b.select_next(); b.select_next() }, "«x| a «x| «x|"); t!("a| b a ab a", |b: &mut Buffer| b.select_all_same(), "«a| b «a| ab «a|"); t!("a|", |b: &mut Buffer| b.select_all(), "«a|");
    }
    #[test] fn extra_cursors() {
        t!("ab|c\nd\nefgh", |b: &mut Buffer| { b.add_caret(true); b.add_caret(true) }, "ab|c\nd|\nef|gh"); t!("a\nb|", |b: &mut Buffer| { b.add_caret(false); typed(b, "x") }, "ax|\nbx|"); t!("a|b", |b: &mut Buffer| { b.toggle_caret(2); b.toggle_caret(1) }, "ab|"); t!("a|b", |b: &mut Buffer| b.toggle_caret(1), "a|b");
        t!("a|\nb|", |b: &mut Buffer| { b.collapse(); }, "a\nb|"); t!("«ab|", |b: &mut Buffer| { b.collapse(); }, "ab|"); t!("a|b|c", |b: &mut Buffer| b.backspace(false), "|c"); t!("a|b|c", |b: &mut Buffer| b.delete(false), "a|");
    }
    #[test] fn moving_by_word_line_and_document() {
        t!("foo.bar|  baz", |b: &mut Buffer| b.mv(Move::WordLeft, false), "foo.|bar  baz"); t!("foo.|bar", |b: &mut Buffer| b.mv(Move::WordLeft, false), "foo|.bar"); t!("foo|  bar_1+", |b: &mut Buffer| b.mv(Move::WordRight, false), "foo  bar_1|+"); t!("a|\n  b", |b: &mut Buffer| b.mv(Move::WordRight, false), "a\n|  b"); t!("a\n|b", |b: &mut Buffer| b.mv(Move::WordLeft, true), "a|\n«b");
        t!("  ab|c", |b: &mut Buffer| b.mv(Move::Home, false), "  |abc"); t!("  |abc", |b: &mut Buffer| b.mv(Move::Home, false), "|  abc"); t!("|  abc", |b: &mut Buffer| b.mv(Move::Home, false), "  |abc"); t!("|ab\nc", |b: &mut Buffer| b.mv(Move::End, true), "«ab|\nc"); t!("a|\nb", |b: &mut Buffer| b.mv(Move::Bottom, false), "a\nb|"); t!("a\nb|", |b: &mut Buffer| b.mv(Move::Top, true), "|a\nb«");
        t!("«abc|", |b: &mut Buffer| b.mv(Move::Left, false), "|abc"); t!("abcd|\nx\nabcd", |b: &mut Buffer| { b.mv(Move::Down(1), false); b.mv(Move::Down(1), false) }, "abcd\nx\nabcd|"); t!("ab|c", |b: &mut Buffer| b.mv(Move::Down(1), false), "abc|"); t!("ab|c", |b: &mut Buffer| b.mv(Move::Up(1), false), "|abc");
        t!("foo bar|", |b: &mut Buffer| b.backspace(true), "foo |"); t!("foo |", |b: &mut Buffer| b.backspace(true), "|"); t!("|foo bar", |b: &mut Buffer| b.delete(true), "| bar"); t!("a\n|b", |b: &mut Buffer| b.backspace(true), "a|b");
    }
    #[test] fn rows_made_by_wrapping() {
        let mut b = wg("abcdefgh|\nxy"); b.wraps = vec![3, 6]; b.mv(Move::Up(1), false); assert_eq!(show(&b), "abcde|fgh\nxy"); b.mv(Move::Up(1), false); assert_eq!(show(&b), "ab|cdefgh\nxy"); for _ in 0..3 { b.mv(Move::Down(1), false); } assert_eq!(show(&b), "abcdefgh\nxy|");
    }
    #[test] fn enter_keeps_the_indentation() {
        t!("  a|", |b: &mut Buffer| b.newline(), "  a\n  |"); t!("f {|}", |b: &mut Buffer| b.newline(), "f {\n    |\n}"); t!("  f(|", |b: &mut Buffer| b.newline(), "  f(\n    |"); t!("a {\n  b\n    |\nc", |b: &mut Buffer| b.newline(), "a {\n  b\n\n    |\nc"); t!("|  a", |b: &mut Buffer| b.newline(), "\n|  a"); t!("{|}\n{|}", |b: &mut Buffer| b.newline(), "{\n    |\n}\n{\n    |\n}");
        let mut b = buf("def f():|", Lang::Py); b.newline(); typed(&mut b, "return 1"); b.newline(); assert_eq!(show(&b), "def f():\n    return 1\n|");
    }
    #[test] fn brackets_and_quotes_close_themselves() {
        t!("f|", |b: &mut Buffer| typed(b, "(a"), "f(a|)"); t!("f|", |b: &mut Buffer| typed(b, "(a)"), "f(a)|"); t!("f|", |b: &mut Buffer| typed(b, "((a)[]);"), "f((a)[]);|"); t!("|abc", |b: &mut Buffer| typed(b, "("), "(|abc"); t!("|)", |b: &mut Buffer| typed(b, ")"), ")|)"); t!("|", |b: &mut Buffer| { typed(b, "("); b.backspace(false) }, "|");
        t!("«ab| c", |b: &mut Buffer| typed(b, "["), "[«ab|] c"); t!("a|\na|", |b: &mut Buffer| typed(b, "(x)"), "a(x)|\na(x)|"); t!("if {\n  if {\n    |", |b: &mut Buffer| typed(b, "}"), "if {\n  if {\n  }|"); t!("|", |b: &mut Buffer| b.type_text("(", &|_| true), "(|"); t!("don|", |b: &mut Buffer| typed(b, "'t"), "don't|");
        let mut b = buf("x = |", Lang::Py); typed(&mut b, "'a'"); assert_eq!(show(&b), "x = 'a'|"); let mut b = buf("don|", Lang::Py); typed(&mut b, "'t"); assert_eq!(show(&b), "don't|"); let mut b = buf("|", Lang::Py); typed(&mut b, "\"\"\""); assert_eq!(show(&b), "\"\"\"|"); let mut b = buf("f|", Lang::Py); typed(&mut b, "'"); assert_eq!(show(&b), "f'|'");
        let mut b = buf("«ab|", Lang::Py); typed(&mut b, "'"); assert_eq!(show(&b), "'«ab|'");
        // Once the cursor has been elsewhere, a bracket typed next to another is a new one.
        t!("|\nb", |b: &mut Buffer| { typed(b, "("); b.mv(Move::Down(1), false); b.click(1, false); typed(b, ")") }, "()|)\nb");
    }
    #[test] fn matching_brackets() {
        let mut b = wg("|f(a[1], (2))"); assert_eq!(b.bracket(1, NO), Some((1, 11))); assert_eq!(b.bracket(12, NO), Some((11, 1))); assert_eq!(b.bracket(4, NO), Some((3, 5))); assert_eq!(b.bracket(0, NO), None);
        b.jump_bracket(NO); assert_eq!(b.main().head, 1); b.jump_bracket(NO); assert_eq!(b.main().head, 11); b.jump_bracket(NO); assert_eq!(b.main().head, 1); assert_eq!(wg("(|").bracket(1, NO), None); let c = wg("( /* ) */ )"); assert_eq!(c.bracket(0, &|p| p > 1 && p < 9), Some((0, 10)));
    }
    #[test] fn clipboard() {
        let mut b = wg("ab\nc|d\nef"); assert_eq!(b.copy(), "cd\n"); b.mv(Move::Bottom, false); b.paste("cd\n"); assert_eq!(show(&b), "ab\ncd\ncd\nef|"); assert_eq!(b.cut(), "ef\n"); assert_eq!(b.text(), "ab\ncd\ncd");
        let mut b = wg("«ab|c"); assert_eq!(b.cut(), "ab"); b.paste("ab"); assert_eq!(show(&b), "ab|c"); let mut b = wg("a|\nb|"); b.paste("1\n2"); assert_eq!(show(&b), "a1|\nb2|"); let mut b = wg("a|\nb|"); b.paste("x"); assert_eq!(show(&b), "ax|\nbx|"); let mut b = wg("|"); b.paste("a\r\nb"); assert_eq!(b.text(), "a\nb");
    }
    #[test] fn finding_and_replacing() {
        let b = wg("Foo foo_bar foo É é"); let n = |q, c, w| b.find(q, c, w).len(); assert_eq!((n("foo", false, false), n("foo", true, false), n("foo", true, true), n("foo", false, true), n("é", false, false), n("", false, false)), (3, 2, 1, 2, 2, 0)); assert_eq!(wg("aaaa").find("aa", true, false), [0..2, 2..4]);
        t!("a b a|", |b: &mut Buffer| { let r = b.find("a", true, false); b.replace(&r, "xyz") }, "xyz b xyz|");
    }
    #[test] fn undo_groups() {
        let mut b = wg("|"); typed(&mut b, "let foo"); assert!(b.undo()); assert_eq!(b.text(), "let "); b.undo(); assert_eq!(b.text(), ""); assert!(!b.undo()); b.redo(); b.redo(); assert_eq!(show(&b), "let foo|"); assert!(!b.redo());
        typed(&mut b, "x"); b.mv(Move::Left, false); typed(&mut b, "y"); b.undo(); assert_eq!(show(&b), "let foo|x"); b.undo(); assert_eq!(show(&b), "let foo|"); typed(&mut b, "z"); assert!(!b.redo(), "typing drops what was undone");
        let mut b = wg("abcd|"); b.backspace(false); b.backspace(false); typed(&mut b, "z"); b.undo(); assert_eq!(b.text(), "ab"); b.undo(); assert_eq!(b.text(), "abcd"); typed(&mut b, "1"); b.now = 10.0; typed(&mut b, "2"); b.undo(); assert_eq!(b.text(), "abcd1", "a pause starts a new step");
        let mut b = wg("a|\na|"); typed(&mut b, "bc"); b.undo(); assert_eq!(show(&b), "a|\na|");
    }
    #[test] fn changes_from_outside() {
        let mut b = wg("one\ntwo\nth|ree"); b.set_text("zero\none\ntwo\nthree"); assert_eq!(show(&b), "zero\none\ntwo\nth|ree"); b.set_text("zero\none\nTWO\nthree!"); assert_eq!(b.line_of(b.main().head), 3); for i in 0..50 { b.set_text(&format!("n {i}")); } assert!(b.main().head <= b.text().len()); b.undo(); assert_eq!(show(&b), "one\ntwo\nth|ree"); assert!(!b.undo());
        b.redo(); assert_eq!(b.text(), "n 49"); let mut b = wg("é|"); b.set_text("è"); assert_eq!(b.text(), "è"); check(&b); b.set_text(""); check(&b);
    }
    #[test] fn unicode_and_windows_line_endings() {
        // e + accent, a family emoji joined by zero-width joiners, a flag, a skin tone.
        for g in ["e\u{301}", "👨‍👩‍👧", "🇫🇷", "👍🏽", "한", "é", "\u{301}"] { let t = format!("a{g}b"); let mut b = Buffer::new(&t, Lang::Wgsl); if g != "\u{301}" { b.mv(Move::Right, false); b.mv(Move::Right, false); assert_eq!(b.main().head, 1 + g.len(), "{g}"); assert_eq!(b.place(b.main().head), (1, 3)); b.backspace(false); assert_eq!(b.text(), "ab"); }
            for p in 0..=t.len() { let mut b = Buffer::new(&t, Lang::Wgsl); b.click(p, false); check(&b); for m in [Move::WordLeft, Move::WordRight, Move::Up(1), Move::Down(3), Move::Home, Move::End] { b.mv(m, true); check(&b); } b.delete(false); check(&b); b.unit_at(b.main().head, 2); } }
        let mut b = Buffer::new("a\r\nb\r\n", Lang::Wgsl); assert_eq!((b.lines(), b.crlf), (3, true)); b.mv(Move::End, false); typed(&mut b, "x"); b.newline(); assert_eq!(b.output(), "ax\r\n\r\nb\r\n"); b.select_all(); assert_eq!(b.copy(), "ax\r\n\r\nb\r\n"); b.set_text("a\nb"); assert_eq!(b.output(), "a\nb");
        let mut b = wg("|"); b.type_text("ééé 👍🏽", NO); assert_eq!(b.main().head, b.text().len()); b.delete_around(2, 0); assert_eq!(b.text(), "ééé "); assert_eq!(b.pos(1, 3), 4); assert_eq!(b.pos(99, 99), b.text().len());
    }
    #[test] fn double_and_triple_click() {
        let b = wg("foo bar_2(x)\nnext"); let u = |p, n| { let r = b.unit_at(p, n); b.text[r].to_string() }; assert_eq!((u(1, 2), u(3, 2), u(5, 2), u(9, 2), u(5, 3), u(14, 3)), ("foo".into(), "foo".into(), "bar_2".into(), "bar_2".into(), "foo bar_2(x)\n".into(), "next".into())); assert_eq!(wg("").unit_at(0, 2), 0..0);
    }
    #[test] fn completions_replace_the_prefix() { let mut b = wg("sm|\nsm|"); b.complete(2, "smoothstep()", 1); assert_eq!(show(&b), "smoothstep(|)\nsmoothstep(|)"); typed(&mut b, ")"); assert_eq!(show(&b), "smoothstep()|\nsmoothstep()|"); }

    struct Rng(u64);
    impl Rng { fn n(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 20) as usize % n } }
    /// One cursor against the most obvious implementation there is: a list of visible characters and two numbers.
    #[test] fn random_edits_match_a_simple_reference() {
        const BITS: [&str; 9] = ["a", "b", "_", "\n", " ", "é", "👨‍👩‍👧", "(x", "e\u{301}y\n"];
        for seed in 1..60u64 {
            let mut r = Rng(seed * 7919); let mut b = Buffer::new("ab\ncd", Lang::Plain); let mut v: Vec<String> = "ab\ncd".chars().map(String::from).collect(); let (mut a, mut h) = (0usize, 0usize);
            for step in 0..300 {
                let (lo, hi) = (a.min(h), a.max(h)); let shift = r.n(3) == 0;
                match r.n(8) {
                    0..=2 => { let t = BITS[r.n(9)]; b.insert(t); let g: Vec<String> = t.graphemes(true).map(String::from).collect(); let n = g.len(); v.splice(lo..hi, g); a = lo + n; h = a; }
                    3 => { b.delete(false); if lo == hi { if h < v.len() { v.remove(h); } } else { v.drain(lo..hi); } a = lo; h = lo; }
                    4 => { if lo == hi && b.text[b.start(b.line_of(b.main().head))..b.main().head].ends_with(' ') || b.before(b.main().head) == Some('(') { continue; } b.backspace(false); if lo == hi { if h > 0 { v.remove(h - 1); h -= 1; } } else { v.drain(lo..hi); h = lo; } a = h; }
                    5 => { b.mv(Move::Left, shift); if shift || lo == hi { h = h.saturating_sub(1); } else { h = lo; } if !shift { a = h; } }
                    6 => { b.mv(Move::Right, shift); if shift || lo == hi { h = (h + 1).min(v.len()); } else { h = hi; } if !shift { a = h; } }
                    _ => { b.mv(Move::End, shift); while h < v.len() && v[h] != "\n" { h += 1; } if !shift { a = h; } }
                }
                check(&b); let at = |k: usize| v[..k].iter().map(String::len).sum::<usize>(); assert_eq!(b.text(), v.concat(), "seed {seed} step {step}"); assert_eq!((b.main().anchor, b.main().head), (at(a), at(h)), "seed {seed} step {step}");
            }
        }
    }
    /// Many cursors and every command: nothing panics, cursors stay sorted, and undo and redo restore the text exactly.
    #[test] fn random_commands_undo_exactly() {
        for seed in 1..80u64 {
            let first = "fn a(x: f32) -> f32 {\n  let é = 1.0; // 👍🏽\n\n\treturn x;\n}\nlast"; let mut r = Rng(seed * 104729); let mut b = Buffer::new(first, if seed % 2 == 0 { Lang::Wgsl } else { Lang::Py }); let mut seen = vec![];
            for i in 0..250 {
                b.now = i as f64 * 0.3; let p = r.n(b.text.len() + 1); let f = r.n(2) == 0; if b.text.len() > 20_000 { b.select_all(); b.insert("(a)\n b"); }
                match r.n(30) { 0 => b.toggle_comment(), 1 => b.tab(), 2 => b.outdent(), 3 => b.move_lines(f), 4 => b.copy_lines(f), 5 => b.delete_lines(), 6 => b.insert_line(f), 7 => b.select_lines(), 8 => b.select_next(), 9 => b.select_all_same(), 10 | 11 => b.add_caret(f), 12 | 13 => b.toggle_caret(p), 14 => b.click(p, f), 15 => b.newline(), 16 => b.backspace(f), 17 => b.delete(f), 18 => { let t = b.cut(); if f { b.paste(&t); } } 19 => b.paste("x\ny"), 20 => { b.undo(); } 21 => { b.redo(); } 22 => b.jump_bracket(NO), 23 => { b.collapse(); } 24 => b.set_text(&format!("{}!", b.text)), 25 => { let m = [Move::Left, Move::Right, Move::WordLeft, Move::WordRight, Move::Up(2), Move::Down(2), Move::Home, Move::End][r.n(8)]; b.mv(m, f); } 26 => { let q = b.find("a", f, !f); b.replace(&q, "bé"); } _ => { let c = ["(", ")", "{", "}", "'", "\"", "a", " ", "é", ":"][r.n(10)]; b.type_text(c, NO); } }
                check(&b); if b.sels.len() > 40 { b.collapse(); } if i % 50 == 0 { seen.push(b.text.clone()); }
            }
            let end = b.text.clone(); while b.redo() {} let last = b.text.clone(); while b.undo() { check(&b); } assert_eq!(b.text, first, "seed {seed}"); while b.redo() {} assert_eq!(b.text, last); let _ = (end, seen);
        }
    }
}
