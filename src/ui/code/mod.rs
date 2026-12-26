//! The code editor: a text widget with several cursors, colours, suggestions and errors shown in place.
//! `buffer` holds the text and its edits, `syntax` the colours, `complete` suggestions and errors; this file draws and listens.
pub mod buffer;
pub mod complete;
pub mod syntax;
use super::theme::{self, Backdrop, Theme};
use super::*;
use buffer::{Buffer, Move, Sel, Unit, cols};
use complete::{Item, Problem, World};
use egui::text::{CCursor, LayoutJob, TextFormat};
use std::ops::Range;
use syntax::{Colours, Hue, Lang, Palette};

pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl /", "comment or uncomment"), ("Tab, Shift Tab", "indent, outdent"), ("Alt Up / Down", "move lines"), ("Shift Alt Up / Down", "copy lines"), ("Ctrl Shift K", "delete line"), ("Ctrl Enter, Ctrl Shift Enter", "new line below, above"),
    ("Ctrl L", "select line"), ("Ctrl D", "select the next same text"), ("Ctrl Shift L", "select all the same text"), ("Alt click, Ctrl Alt Up / Down", "more cursors"), ("Escape", "back to one cursor, then close"), ("Ctrl Shift \\", "matching bracket"),
    ("Ctrl F, Ctrl H", "find, replace"), ("F3, Shift F3", "next, previous match"), ("Ctrl G", "go to line"), ("F8, Shift F8", "next, previous error"), ("Ctrl Space", "suggestions"), ("Ctrl X / C / V", "cut, copy, paste (or the line)"),
    ("Ctrl Left / Right", "by word"), ("Ctrl Backspace / Delete", "delete a word"), ("Home, Ctrl Home / End", "start of text, start and end"), ("Ctrl Z, Ctrl Y", "undo, redo"), ("Ctrl + / - / 0", "text size"), ("Alt Z", "wrap long lines"), ("Ctrl S", "save the project"),
];
/// Rows longer than this many columns are always wrapped, to stay quick on enormous lines.
const LONGEST: usize = 1000;
const BAR: f32 = 10.0;

#[derive(Clone, Copy, Debug)] struct Row { line: usize, a: usize, b: usize }
#[derive(Default)] struct Find { q: String, with: String, replace: bool, case: bool, word: bool, hits: Vec<Range<usize>>, key: (u64, String, bool, bool), focus: bool }
struct Pop { items: Vec<Item>, typed: usize, sel: usize, top: usize, rect: Rect }
struct Drag { from: Range<usize>, unit: u8 }
/// Colours of the current text, by line.
#[derive(Default)] struct Marks { rev: u64, lang: Option<Lang>, col: Colours, starts: Vec<usize> }
impl Marks {
    /// What a position is inside of. The end of a comment still belongs to it.
    fn at(&self, p: usize) -> Option<Hue> {
        let l = self.starts.partition_point(|s| *s <= p).checked_sub(1)?; let q = p - self.starts[l]; let v = self.col.toks.get(l)?; let end = self.starts.get(l + 1).map(|s| s - 1 - self.starts[l]);
        v.iter().find(|t| (t.a <= q && q < t.b) || (q == t.b && t.hue == Hue::Comment && end.is_none_or(|e| e == q))).map(|t| t.hue)
    }
    fn quiet(&self, p: usize) -> bool { matches!(self.at(p), Some(Hue::Comment | Hue::Text2)) }
}
pub struct Editor {
    node: Option<NodeId>, buf: Buffer, raw: String, marks: Marks, over: Option<Lang>, helpers: Vec<String>, seen: u64,
    rows: Vec<Row>, rows_key: (u64, usize), widest: usize, scroll: Vec2, reveal: Option<bool>, size: f32, row_h: f32, wrap: bool,
    pop: Option<Pop>, find: Option<Find>, go: Option<(String, bool)>, help: bool, drag: Option<Drag>, clicks: (f64, Pos2, u8), preedit: String, active: f64, focus: bool, in_field: bool, colours: Option<(Theme, Palette)>, bracket: ((u64, usize), Option<(usize, usize)>),
}
impl Default for Editor {
    fn default() -> Self { Editor { node: None, buf: Buffer::default(), raw: String::new(), marks: Marks::default(), over: None, helpers: vec![], seen: 0, rows: vec![], rows_key: (0, 0), widest: 0, scroll: Vec2::ZERO, reveal: None, size: 13.5, row_h: 18.0, wrap: false, pop: None, find: None, go: None, help: false, drag: None, clicks: (-9.0, Pos2::ZERO, 0), preedit: String::new(), active: 0.0, focus: false, in_field: false, colours: None, bracket: ((0, 0), None) } }
}

pub fn canvas_id() -> Id { Id::new("code-canvas") }
fn field(n: u8) -> Id { Id::new(("code-field", n)) }
/// True while the keyboard belongs to the editor or its find and go-to fields.
pub fn focused(ctx: &Context) -> bool { ctx.memory(|m| m.focused()).is_some_and(|f| f == canvas_id() || (0..3).any(|n| f == field(n))) }
fn head(t: &str, n: usize) -> &str { let mut n = n.min(t.len()); while !t.is_char_boundary(n) { n -= 1; } &t[..n] }

impl Editor {
    pub fn text(&self) -> String { self.buf.output() }
    /// Show the text of an operator, and follow changes made to it elsewhere.
    pub fn follow(&mut self, id: NodeId, ty: &str, text: &str) {
        if self.node != Some(id) {
            let lang = Lang::guess(ty, head(text, 4000)); *self = Editor { node: Some(id), buf: Buffer::new(text, lang), raw: text.into(), size: self.size, wrap: self.wrap, ..Default::default() };
        } else if self.raw != text { self.buf.set_text(text); self.raw = text.into(); self.pop = None; }
        let lang = self.over.unwrap_or_else(|| Lang::guess(ty, head(self.buf.text(), 4000))); if lang != self.buf.lang { self.buf.set_lang(lang); }
    }
    fn refresh(&mut self) {
        if self.marks.rev == self.buf.rev && self.marks.lang == Some(self.buf.lang) { return; }
        let m = &mut self.marks; m.rev = self.buf.rev; m.lang = Some(self.buf.lang); m.col.update(self.buf.lang, self.buf.text(), &self.helpers); m.starts.clear(); m.starts.extend((0..self.buf.lines()).map(|l| self.buf.start(l)));
    }
    /// Split the text into rows of at most `n` columns, at spaces where possible.
    fn layout(&mut self, n: usize) {
        if self.rows_key == (self.buf.rev, n) && !self.rows.is_empty() { return; } self.rows_key = (self.buf.rev, n); self.rows.clear(); self.widest = 0; let mut wraps = vec![];
        for line in 0..self.buf.lines() {
            let t = self.buf.line(line); let (s, e) = (self.buf.start(line), self.buf.end(line)); let mut a = s;
            if t.len() <= n && !t.contains('\t') { self.widest = self.widest.max(t.len()); self.rows.push(Row { line, a, b: e }); continue; }
            let (mut c, mut gap) = (0, None::<(usize, usize)>); let mut p = s;
            for g in unicode_segmentation::UnicodeSegmentation::graphemes(t, true) { let w = cols(g);
                if c + w > n && p > a { let (b, left) = gap.filter(|g| g.0 > a && g.0 < p).map_or((p, 0), |g| (g.0, c - g.1)); self.widest = self.widest.max(c); self.rows.push(Row { line, a, b }); wraps.push(b); a = b; c = left; gap = None; }
                p += g.len(); c += w; if g == " " || g == "\t" || g == "," { gap = Some((p, c)); } }
            self.widest = self.widest.max(c); self.rows.push(Row { line, a, b: e });
        }
        self.buf.wraps = wraps;
    }
    fn row_at(&self, p: usize) -> usize { self.rows.partition_point(|r| r.a <= p).max(1) - 1 }
    fn galley(&self, ui: &Ui, r: Row, pal: &Palette) -> Arc<Galley> {
        let font = FontId::monospace(self.size); let f = |h: Hue| TextFormat { font_id: font.clone(), color: pal.of(h), ..Default::default() }; let mut job = LayoutJob { break_on_newline: false, ..Default::default() }; let t = self.buf.text(); let s = self.buf.start(r.line); let mut p = r.a;
        for k in self.marks.col.toks.get(r.line).into_iter().flatten() { let (a, b) = ((s + k.a).clamp(p, r.b), (s + k.b).clamp(p, r.b)); if a > p { job.append(&t[p..a], 0.0, f(Hue::Text)); } if b > a { job.append(&t[a..b], 0.0, f(k.hue)); } p = p.max(b); }
        if p < r.b { job.append(&t[p..r.b], 0.0, f(Hue::Text)); } if job.sections.is_empty() { job.append("", 0.0, f(Hue::Text)); }
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    }
    fn x_in(&self, g: &Galley, r: Row, p: usize) -> f32 { g.pos_from_cursor(CCursor::new(self.buf.text()[r.a..p.clamp(r.a, r.b)].chars().count())).left() }

    // ----- keyboard -----
    /// Suggestions for what was just typed, or for Ctrl+Space.
    fn suggest(&mut self, w: &dyn World, asked: bool) {
        self.refresh(); let h = self.buf.main().head; self.pop = None; if !self.buf.main().is_empty() { return; }
        // Judge by the character before the cursor, so that the end of a comment or string counts as inside.
        let inside = if h > self.buf.start(self.buf.line_of(h)) { self.marks.at(h).filter(|k| *k == Hue::Comment || self.marks.at(h - 1) == Some(*k)).filter(|k| matches!(k, Hue::Comment | Hue::Text2)) } else { None };
        let (typed, items) = complete::suggest(&self.buf, w, inside, asked); if !items.is_empty() { self.pop = Some(Pop { items, typed, sel: 0, top: 0, rect: Rect::NOTHING }); }
    }
    fn accept(&mut self) {
        let Some(p) = self.pop.take() else { return }; let i = &p.items[p.sel.min(p.items.len() - 1)]; let next = self.buf.after(self.buf.main().head);
        let (t, back) = match &i.args { Some(a) if next != Some('(') => (format!("{}()", i.label), !a.is_empty() as usize), _ => (i.label.clone(), 0) }; self.buf.complete(p.typed, &t, back);
    }
    fn say_moved(&mut self) { self.reveal = Some(false); self.pop = None; }
    pub fn go_to(&mut self, p: usize) { self.buf.click(p, false); self.reveal = Some(true); self.pop = None; self.focus = true; }
    fn next_error(&mut self, ps: &[Problem], back: bool) {
        let at = self.buf.main().head; let mut v: Vec<usize> = ps.iter().filter_map(|p| p.line.map(|l| self.buf.pos(l, p.col.max(1)))).collect(); v.sort();
        let n = if back { v.iter().rev().find(|p| **p < at).or(v.last()) } else { v.iter().find(|p| **p > at).or(v.first()) }; if let Some(p) = n { self.go_to(*p); }
    }
    fn open_find(&mut self, replace: bool) {
        let s = self.buf.main(); let q = Some(self.buf.text()[s.range()].to_string()).filter(|q| !q.is_empty() && !q.contains('\n')); let f = self.find.get_or_insert_with(Find::default); if let Some(q) = q { f.q = q; } f.replace |= replace; f.focus = true; self.go = None; self.pop = None;
    }
    fn hits(&mut self) { if let Some(f) = &mut self.find { let k = (self.buf.rev, f.q.clone(), f.case, f.word); if f.key != k { f.hits = self.buf.find(&f.q, f.case, f.word); f.key = k; } } }
    fn next_hit(&mut self, back: bool) {
        self.hits(); let m = self.buf.main(); let Some(f) = &self.find else { return }; let r = if back { f.hits.iter().rev().find(|r| r.end <= m.min()).or(f.hits.last()) } else { f.hits.iter().find(|r| r.start >= m.max() && **r != m.range()).or(f.hits.first()) };
        if let Some(r) = r.cloned() { self.buf.select(r); self.reveal = Some(true); }
    }
    fn replace_hit(&mut self, all: bool) {
        self.hits(); let Some(f) = &self.find else { return }; let with = f.with.clone(); if all { let h = f.hits.clone(); self.buf.replace(&h, &with); return; }
        let m = self.buf.main().range(); if f.hits.contains(&m) { let end = m.start + with.len(); self.buf.replace(&[m], &with); let end = self.buf.snap(end); self.buf.click(end, false); } self.next_hit(false);
    }
    pub fn zoom(&mut self, k: f32) { self.size = (self.size * k).clamp(8.0, 40.0); self.rows_key = (0, 0); self.reveal = Some(false); }
    /// Keys that work in the text and in the find fields alike.
    fn common_key(&mut self, key: Key, m: Modifiers, ps: &[Problem]) -> bool {
        let ctrl = m.ctrl || m.command; if ctrl && m.alt { return false; }
        match key {
            Key::F3 => self.next_hit(m.shift), Key::F8 => self.next_error(ps, m.shift), Key::F if ctrl && !m.shift => self.open_find(false), Key::H if ctrl && !m.shift => self.open_find(true),
            Key::G if ctrl && !m.shift => { self.go = Some((String::new(), true)); self.find = None; self.pop = None; }
            Key::Plus | Key::Equals if ctrl => self.zoom(1.1), Key::Minus if ctrl => self.zoom(1.0 / 1.1), Key::Num0 if ctrl => { self.size = 13.5; self.zoom(1.0); } Key::Z if m.alt && !ctrl => { self.wrap = !self.wrap; self.reveal = Some(false); } _ => return false,
        }
        true
    }
    /// A key pressed in the text. False when it means nothing here.
    fn key(&mut self, key: Key, phys: Option<Key>, m: Modifiers, page: usize, w: &dyn World, ps: &[Problem]) -> bool {
        let (ctrl, shift) = (m.ctrl || m.command, m.shift);
        if self.pop.is_some() && !ctrl && !m.alt && !shift {
            let p = self.pop.as_mut().unwrap(); let n = p.items.len();
            match key { Key::ArrowDown => p.sel = (p.sel + 1) % n, Key::ArrowUp => p.sel = (p.sel + n - 1) % n, Key::PageDown => p.sel = (p.sel + 8).min(n - 1), Key::PageUp => p.sel = p.sel.saturating_sub(8), Key::Tab | Key::Enter => { self.accept(); self.reveal = Some(false); } Key::Escape => self.pop = None, _ => return self.plain_key(key, phys, m, page, w, ps) } return true;
        }
        self.plain_key(key, phys, m, page, w, ps)
    }
    fn plain_key(&mut self, key: Key, phys: Option<Key>, m: Modifiers, page: usize, w: &dyn World, ps: &[Problem]) -> bool {
        if self.common_key(key, m, ps) { return true; } let (ctrl, shift, b) = (m.ctrl || m.command, m.shift, &mut self.buf); let quiet = |p: usize| self.marks.quiet(p);
        if ctrl && m.alt { match key { Key::ArrowUp => b.add_caret(false), Key::ArrowDown => b.add_caret(true), _ => return false } self.say_moved(); return true; } // AltGr also looks like this
        if m.alt { match key { Key::ArrowUp | Key::ArrowDown if shift => b.copy_lines(key == Key::ArrowDown), Key::ArrowUp | Key::ArrowDown => b.move_lines(key == Key::ArrowDown), _ => return false } self.say_moved(); return true; }
        let slash = key == Key::Slash || key == Key::Colon || phys == Some(Key::Slash); let back_slash = key == Key::Backslash || key == Key::Pipe || phys == Some(Key::Backslash);
        if ctrl { match key {
            Key::Space => { self.suggest(w, true); return true; } Key::Enter => b.insert_line(!shift), Key::K if shift => b.delete_lines(), Key::L if shift => b.select_all_same(), Key::L => b.select_lines(), Key::D if !shift => b.select_next(), Key::A => { b.select_all(); self.pop = None; return true; }
            Key::Z if shift => { b.redo(); } Key::Z => { b.undo(); } Key::Y => { b.redo(); } Key::ArrowLeft => b.mv(Move::WordLeft, shift), Key::ArrowRight => b.mv(Move::WordRight, shift), Key::Home => b.mv(Move::Top, shift), Key::End => b.mv(Move::Bottom, shift), Key::Backspace => b.backspace(true), Key::Delete => b.delete(true),
            Key::ArrowUp | Key::ArrowDown if shift => b.add_caret(key == Key::ArrowDown),
            Key::ArrowUp | Key::ArrowDown => { self.scroll.y += self.size * 1.4 * if key == Key::ArrowUp { -1.0 } else { 1.0 }; return true; }
            _ if slash => b.toggle_comment(), _ if back_slash && shift => b.jump_bracket(&quiet), _ => return false,
        } self.say_moved(); return true; }
        match key {
            Key::ArrowLeft => b.mv(Move::Left, shift), Key::ArrowRight => b.mv(Move::Right, shift), Key::ArrowUp => b.mv(Move::Up(1), shift), Key::ArrowDown => b.mv(Move::Down(1), shift), Key::PageUp => { b.mv(Move::Up(page), shift); self.scroll.y -= page as f32 * self.row_h; } Key::PageDown => { b.mv(Move::Down(page), shift); self.scroll.y += page as f32 * self.row_h; }, Key::Home => b.mv(Move::Home, shift), Key::End => b.mv(Move::End, shift),
            Key::Backspace => { b.backspace(false); if self.pop.is_some() { self.suggest(w, false); self.reveal = Some(false); return true; } } Key::Delete if shift => { b.delete_lines(); } Key::Delete => b.delete(false), Key::Enter => b.newline(), Key::Tab if shift => b.outdent(), Key::Tab => b.tab(),
            Key::Escape => { if b.collapse() {} else if self.find.take().is_some() || self.go.take().is_some() {} else { self.help = false; } return true; } _ => return false,
        }
        self.say_moved(); true
    }
    fn typed(&mut self, t: &str, w: &dyn World) {
        if t.is_empty() || t.chars().all(char::is_control) { return; } self.refresh(); let m = &self.marks; self.buf.type_text(t, &|p| m.quiet(p)); self.reveal = Some(false);
        let c = t.chars().next_back().unwrap(); let h = self.buf.main().head; let two = self.buf.text()[..h].chars().rev().take(2).filter(|c| buffer::word_char(*c)).count() == 2;
        if c == '.' || (buffer::word_char(c) && (two || self.pop.is_some())) || (self.buf.lang == Lang::Py && matches!(c, '\'' | '"' | '/')) { self.suggest(w, false); } else { self.pop = None; }
    }
    fn listen(&mut self, ui: &mut Ui, page: usize, w: &dyn World, ps: &[Problem]) {
        let evs = ui.input_mut(|i| { let mut v = vec![]; i.events.retain(|e| { let mine = matches!(e, Event::Key { pressed: true, .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_) | Event::Ime(_)); if mine { v.push(e.clone()); } !mine }); v });
        let mut back = vec![]; let mut eaten = false; if !evs.is_empty() { self.active = ui.input(|i| i.time); }
        for e in evs { let was = std::mem::take(&mut eaten); match e {
            Event::Key { key, physical_key, modifiers, .. } => if self.key(key, physical_key, modifiers, page, w, ps) { eaten = modifiers.alt; } else { back.push(e); },
            // Alt+Z and friends also arrive as a letter on some systems.
            Event::Text(t) => if !was { self.typed(&t, w); }, Event::Copy => { let t = self.buf.copy(); ui.ctx().copy_text(t); } Event::Cut => { let t = self.buf.cut(); ui.ctx().copy_text(t); self.say_moved(); } Event::Paste(t) => { self.buf.paste(&t); self.say_moved(); }
            Event::Ime(ImeEvent::Preedit { text, .. }) => { self.preedit = text; self.reveal = Some(false); } Event::Ime(ImeEvent::Commit(t)) => { self.preedit.clear(); self.typed(&t, w); } Event::Ime(ImeEvent::DeleteSurrounding { before_chars, after_chars }) => self.buf.delete_around(before_chars, after_chars), _ => {}
        } self.refresh(); }
        ui.input_mut(|i| i.events.extend(back));
    }

    // ----- drawing -----
    fn palette(&mut self, t: &Theme) -> Palette { if self.colours.as_ref().is_none_or(|c| c.0 != *t) { self.colours = Some((t.clone(), Palette::new(t))); } self.colours.as_ref().unwrap().1.clone() }
    /// The text itself, with its line numbers and scroll bars. True when the text was changed.
    pub fn canvas(&mut self, ui: &mut Ui, full: Rect, th: &Theme, glass: Backdrop, w: &dyn World, ps: &[Problem]) -> bool {
        let id = canvas_id(); let before = self.buf.rev; let pal = self.palette(th); let ctx = ui.ctx().clone(); let resp = ui.interact(full, id, Sense::click_and_drag()); if full.width() < 60.0 || full.height() < 30.0 { return false; }
        let (now, pass) = (ui.input(|i| i.time), ctx.cumulative_pass_nr()); self.buf.now = now; let fresh = pass > self.seen + 1 || self.seen == 0; self.seen = pass;
        let font = FontId::monospace(self.size); let (cw, rh) = ctx.fonts_mut(|f| (f.glyph_width(&font, '0'), (f.row_height(&font) * 1.22).round().max(4.0)));
        self.row_h = rh; let digits = self.buf.lines().to_string().len().max(3) as f32; let gut = digits * cw + 26.0; let r = Rect::from_min_max(full.min + vec2(gut, 4.0), full.max - vec2(BAR + 2.0, 4.0)); let page = (r.height() / rh).floor().max(2.0) as usize;
        let n = if self.wrap { ((r.width() / cw) as usize).clamp(8, LONGEST) } else { LONGEST };
        self.refresh(); self.layout(n);

        // Keyboard. Storing an (empty) text state makes the rest of the app see a focused text field.
        let press = ui.input(|i| i.pointer.any_pressed()); if resp.is_pointer_button_down_on() && press { resp.request_focus(); }
        let on_pop = self.pop.as_ref().is_some_and(|p| ui.input(|i| i.pointer.interact_pos()).is_some_and(|q| p.rect.contains(q))); if press && on_pop { self.focus = true; }
        let has = ctx.memory(|m| m.has_focus(id));
        if has { if TextEdit::load_state(&ctx, id).is_none() { egui::text_edit::TextEditState::default().store(&ctx, id); } ctx.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })); self.listen(ui, page, w, ps); self.layout(n); } else if !on_pop && !self.focus { self.pop = None; self.preedit.clear(); }

        // Mouse.
        let text_h = self.rows.len() as f32 * rh; let long = self.widest as f32 * cw; let text_w = if self.wrap || long + cw < r.width() { 0.0 } else { long * 1.02 + 6.0 * cw }; let most = vec2((text_w - r.width()).max(0.0), if text_h > r.height() { text_h - rh * 3.0 } else { 0.0 });
        if resp.contains_pointer() { let (s, z) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta())); if z != 1.0 { self.zoom(z); self.reveal = None; } else { let s = if ui.input(|i| i.modifiers.shift) && s.x == 0.0 { vec2(s.y, 0.0) } else { s }; self.scroll -= s; } if ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.x >= r.left()) { ctx.set_cursor_icon(CursorIcon::Text); } }
        self.scroll = self.scroll.clamp(Vec2::ZERO, most);
        let mods = ui.input(|i| i.modifiers); let mouse = ui.input(|i| i.pointer.interact_pos());
        if let Some(p) = mouse && (resp.is_pointer_button_down_on() || resp.secondary_clicked()) {
            let k = (((p.y - r.top() + self.scroll.y) / rh).floor().max(0.0) as usize).min(self.rows.len() - 1); let row = self.rows[k]; let g = self.galley(ui, row, &pal);
            let c = g.cursor_from_pos(vec2(p.x - r.left() + self.scroll.x, g.size().y * 0.5)).index.0; let q = self.buf.text()[row.a..row.b].char_indices().nth(c).map_or(row.b, |x| row.a + x.0);
            let q = if q == row.b && self.rows.get(k + 1).is_some_and(|n| n.line == row.line) { self.buf.text()[row.a..row.b].char_indices().next_back().map_or(q, |x| row.a + x.0) } else { q }; let q = self.buf.snap(q); let q = if (p.y - r.top() + self.scroll.y) >= text_h { self.buf.text().len() } else { q };
            if ui.input(|i| i.pointer.primary_pressed()) {
                let (t, at, n) = self.clicks; let n = if now - t < 0.4 && at.distance(p) < 6.0 { n % 3 + 1 } else { 1 }; self.clicks = (now, p, n); let unit = if p.x < r.left() - 6.0 { 3 } else { n };
                if mods.alt && !mods.ctrl && unit == 1 { self.buf.toggle_caret(q); } else if mods.shift && unit == 1 { self.buf.click(q, true); } else { let u = self.buf.unit_at(q, unit); if mods.alt && self.buf.sels().len() > 1 { let mut v = self.buf.sels().to_vec(); v.push(Sel::new(u.start, u.end)); let m = v.len() - 1; self.buf.set_sels(v, m); } else { self.buf.select(u); } }
                let m = self.buf.main(); self.drag = Some(Drag { from: if unit == 1 { m.anchor..m.anchor } else { m.range() }, unit }); self.active = now; self.pop = None;
            } else if ui.input(|i| i.pointer.primary_down()) { if let Some(d) = &self.drag && ui.input(|i| i.pointer.delta() != Vec2::ZERO || !r.contains(p)) && self.clicks.1.distance(p) > 2.0 { let to = self.buf.unit_at(q, d.unit); self.buf.drag(d.from.clone(), to); self.active = now; self.reveal = Some(false); } }
            else if resp.secondary_clicked() && !self.buf.sels().iter().any(|s| s.range().contains(&q)) { self.buf.click(q, false); }
        }
        if !ui.input(|i| i.pointer.any_down()) { self.drag = None; }
        let mut act = 0; resp.context_menu(|ui| { for (i, l) in ["Cut", "Copy", "Paste", "Select all", "Comment lines"].into_iter().enumerate() { if ui.button(l).clicked() { act = i + 1; ui.close(); } } });
        match act { 1 => { let t = self.buf.cut(); ctx.copy_text(t); } 2 => { let t = self.buf.copy(); ctx.copy_text(t); } 3 => ctx.send_viewport_cmd(ViewportCommand::RequestPaste), 4 => self.buf.select_all(), 5 => self.buf.toggle_comment(), _ => {} } if act > 0 { self.focus = true; }
        self.refresh(); self.layout(n);

        // Keep the cursor in sight.
        let main = self.buf.main(); let mk = self.row_at(main.head); let mg = self.galley(ui, self.rows[mk], &pal); let mx = self.x_in(&mg, self.rows[mk], main.head);
        if let Some(far) = self.reveal.take() {
            let y = mk as f32 * rh; let (top, bot) = (self.scroll.y, self.scroll.y + r.height() - rh); let slack = (rh * 1.0).min(r.height() * 0.2); let mut s = self.scroll;
            if far && (y < top || y > bot) { s.y = y - r.height() * 0.4; } else if self.drag.is_some() { let v = rh * 1.5; s.y = s.y.max((y - bot).min(s.y + v)).min(y.max(s.y - v)); } else if y < top + slack { s.y = y - slack; } else if y > bot - slack { s.y = y - r.height() + rh + slack; }
            let edge = cw * 4.0; if mx < s.x + edge { s.x = mx - edge; } else if mx > s.x + r.width() - edge { s.x = mx - r.width() + edge; } self.scroll = s;
        }
        let text_h = self.rows.len() as f32 * rh; let long = self.widest as f32 * cw; let text_w = if self.wrap { 0.0 } else if long + cw < r.width() && mx + cw < r.width() { 0.0 } else { (long * 1.02 + 6.0 * cw).max(mx + 5.0 * cw) }; let most = vec2((text_w - r.width()).max(0.0), if text_h > r.height() { text_h - rh * 3.0 } else { 0.0 }); self.scroll = self.scroll.clamp(Vec2::ZERO, most);

        // Drawing, back to front.
        let p = ui.painter_at(full); p.rect_filled(full, 6.0, pal.ground); let t = ui.painter_at(Rect::from_min_max(pos2(r.left() - 3.0, full.top()), pos2(r.right(), full.bottom())));
        let o = pos2(r.left() - self.scroll.x, r.top() - self.scroll.y); let y = |k: usize| (o.y + k as f32 * rh).round(); let first = (self.scroll.y / rh) as usize; let last = (first + page + 2).min(self.rows.len()); let sel_on = if has { 1.0 } else { 0.55 }; let lit = th.accent.fade(0.32);
        if main.is_empty() && self.buf.sels().len() == 1 { p.rect_filled(Rect::from_min_size(pos2(full.left(), y(mk)), vec2(full.width() - BAR, rh)), 0.0, th.text.fade(0.055)); }
        let (cur_line, _) = self.buf.place(main.head); let key = (self.buf.rev, main.head); if self.bracket.0 != key { let m = &self.marks; self.bracket = (key, if main.is_empty() { self.buf.bracket(main.head, &|p| m.quiet(p)) } else { None }); }
        self.hits(); let unit = self.buf.unit.cols().max(1); let mut hover = None;
        let lead = |l: usize| -> Option<usize> { let t = self.buf.line(l); (!t.trim().is_empty()).then(|| self.buf.lead(l).chars().map(|c| if c == '\t' { buffer::TAB } else { 1 }).sum()) };
        let bend = |s: &Row, k: usize| (o.x, y(k), self.rows.get(k + 1).is_none_or(|n| n.line != s.line));
        for k in first..last {
            let row = self.rows[k]; let g = self.galley(ui, row, &pal); let (x0, y0, ends) = bend(&row, k); let at = |p: usize| x0 + self.x_in(&g, row, p); let span = |a: usize, b: usize| Rect::from_min_max(pos2(at(a), y0), pos2(at(b), y0 + rh));
            // Indentation guides; an empty line borrows them from the lines around it.
            let deep = lead(row.line).unwrap_or_else(|| { let up = (0..row.line).rev().take(200).find_map(&lead).unwrap_or(0); let down = (row.line + 1..self.buf.lines()).take(200).find_map(&lead).unwrap_or(0); up.min(down) });
            if row.a == self.buf.start(row.line) { let mut c = 0; while c < deep { let x = (x0 + c as f32 * cw).round() + 0.5; t.vline(x, y0..=y0 + rh, Stroke::new(1.0, th.text.fade(0.12))); c += unit; } }
            for s in self.buf.sels().iter().filter(|s| !s.is_empty() && s.min() <= row.b && s.max() >= row.a) { let mut b = span(s.min().max(row.a), s.max().min(row.b)); if s.max() > row.b && ends { b.max.x += cw * 0.6; } if b.width() > 0.0 { t.rect_filled(b, 2.0, lit.gamma_multiply(sel_on)); } }
            if let Some(f) = &self.find { let i = f.hits.partition_point(|h| h.end <= row.a); for h in f.hits[i..].iter().take_while(|h| h.start < row.b) { let b = span(h.start.max(row.a), h.end.min(row.b)); t.rect(b, 2.0, th.warning.fade(0.22), Stroke::new(1.0, th.warning.fade(0.7)), StrokeKind::Inside); } }
            if let Some((a, b)) = self.bracket.1 { for q in [a, b] { if q >= row.a && q < row.b { t.rect(span(q, q + 1).expand2(vec2(1.0, -1.0)), 2.0, th.accent.fade(0.18), Stroke::new(1.0, th.accent.fade(0.8)), StrokeKind::Inside); } } }
            t.galley(pos2(x0, y0 + ((rh - g.size().y) * 0.5).round()), g.clone(), pal.of(Hue::Text));
            // Errors: a wavy line under the text, the message after it, a mark in the margin.
            let mut told = false;
            for e in ps.iter().filter(|e| e.line == Some(row.line + 1)) {
                let l = self.buf.line(row.line); let s = self.buf.start(row.line); let (a, b) = if e.col > 0 { let a = self.buf.pos(row.line + 1, e.col); let a = if a >= s + l.len() { s + l.trim_end().len().saturating_sub(1) } else { a }; (self.buf.snap(a), l[a.min(s + l.len()) - s..].char_indices().nth(e.len.max(1)).map_or(s + l.len(), |c| a + c.0)) } else { (s + self.buf.lead(row.line).len(), s + l.trim_end().len()) };
                if a <= row.b && b >= row.a { let b = span(a.max(row.a), b.min(row.b)); let right = b.right().max(b.left() + cw); let mut v = vec![]; let mut x = b.left(); let mut up = false; while x <= right { v.push(pos2(x, y0 + rh - if up { 3.5 } else { 1.0 })); x += 2.5; up = !up; } t.line(v, Stroke::new(1.2, th.error.c())); }
                if ends && !told { told = true; let x = at(row.b) + cw * 3.0; let room = r.right() - x; if room > cw * 8.0 { let mut j = LayoutJob::simple_singleline(e.msg.lines().next().unwrap_or("").into(), FontId::proportional(self.size * 0.92), th.error.c()); j.wrap = egui::text::TextWrapping::truncate_at_width(room); let g = ctx.fonts_mut(|f| f.layout_job(j)); let b = Rect::from_min_size(pos2(x - 6.0, y0 + 1.0), vec2(g.size().x + 12.0, rh - 2.0)); t.rect_filled(b, 4.0, th.error.fade(0.12)); t.galley(pos2(x, y0 + (rh - g.size().y) * 0.5), g, th.error.c()); } }
                if row.a == s { p.circle_filled(pos2(full.left() + 9.0, y0 + rh * 0.5), 3.5, th.error.c()); }
                if mouse.is_some_and(|m| resp.hovered() && m.y >= y0 && m.y < y0 + rh) { hover = Some(e.msg.clone()); }
            }
            if row.a == self.buf.start(row.line) { let on = row.line + 1 == cur_line; p.text(pos2(r.left() - 12.0, y0 + rh * 0.5), Align2::RIGHT_CENTER, row.line + 1, FontId::monospace(self.size * 0.92), if on { pal.of(Hue::Text) } else { pal.gutter }); }
            // Cursors.
            let blink = (now - self.active).rem_euclid(1.06) < 0.55; if has && self.preedit.is_empty() && !blink { continue; }
            for s in self.buf.sels().iter().filter(|s| self.row_at(s.head) == k) { let x = at(s.head).round(); if self.preedit.is_empty() { t.rect_filled(Rect::from_min_size(pos2(x - 1.0, y0 + 1.0), vec2(2.0, rh - 2.0)), 1.0, if has { th.accent.c() } else { th.accent.fade(0.4) }); }
                else { let g = p.layout_no_wrap(self.preedit.clone(), font.clone(), pal.of(Hue::Text)); let b = Rect::from_min_size(pos2(x, y0), vec2(g.size().x, rh)); t.rect_filled(b, 0.0, th.panel.c().to_opaque()); t.galley(pos2(x, y0 + (rh - g.size().y) * 0.5), g, pal.of(Hue::Text)); t.hline(b.x_range(), b.bottom() - 2.0, Stroke::new(1.5, th.accent.c())); t.vline(b.right(), b.y_range(), Stroke::new(2.0, th.accent.c())); } }
        }
        self.scroll_bars(ui, full, r, vec2(text_w, text_h), most, rh, th, ps);
        let caret = Rect::from_min_size(pos2(o.x + mx, y(mk)), vec2(1.0, rh)); if has { ui.output_mut(|x| x.ime = Some(egui::output::IMEOutput { purpose: IMEPurpose::Normal, rect: r, cursor_rect: caret, should_interrupt_composition: false })); }
        resp.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, "Code"));
        if let Some(h) = hover && self.drag.is_none() { resp.on_hover_text_at_pointer(h); }
        self.pop_up(&ctx, caret, th, glass); if fresh { self.focus = true; } if std::mem::take(&mut self.focus) { ctx.memory_mut(|m| m.request_focus(id)); self.active = now; }
        self.buf.rev != before
    }
    #[allow(clippy::too_many_arguments)]
    fn scroll_bars(&mut self, ui: &mut Ui, full: Rect, r: Rect, text: Vec2, most: Vec2, rh: f32, th: &Theme, ps: &[Problem]) {
        for v in [true, false] {
            let (most, size, view) = if v { (most.y, text.y + r.height() - rh * 3.0, r.height()) } else { (most.x, text.x, r.width()) }; let bar = if v { Rect::from_min_max(pos2(full.right() - BAR, full.top() + 2.0), full.max - vec2(0.0, 2.0)) } else { Rect::from_min_max(pos2(r.left(), full.bottom() - 8.0), pos2(r.right(), full.bottom() - 1.0)) };
            let long = if v { bar.height() } else { bar.width() }; let hits: Vec<usize> = if v { ps.iter().filter_map(|p| p.line).map(|l| self.row_at(self.buf.start(l.max(1) - 1))).collect() } else { vec![] };
            if most > 1.0 {
                let knob = (view / size.max(1.0) * long).clamp(24.0, long); let at = if v { self.scroll.y } else { self.scroll.x } / most * (long - knob); let b = if v { Rect::from_min_size(bar.min + vec2(2.0, at), vec2(BAR - 4.0, knob)) } else { Rect::from_min_size(bar.min + vec2(at, 1.0), vec2(knob, 5.0)) };
                let s = ui.interact(bar, Id::new(("code-bar", v)), Sense::click_and_drag()); if s.is_pointer_button_down_on() { self.focus = true; if let Some(p) = s.interact_pointer_pos() { let (p, d) = if v { (p.y - bar.top(), s.drag_delta().y) } else { (p.x - bar.left(), s.drag_delta().x) }; let k = if ui.input(|i| i.pointer.any_pressed()) && (p < at || p > at + knob) { (p - knob * 0.5) / (long - knob).max(1.0) * most - if v { self.scroll.y } else { self.scroll.x } } else { d / (long - knob).max(1.0) * most }; if v { self.scroll.y = (self.scroll.y + k).clamp(0.0, most); } else { self.scroll.x = (self.scroll.x + k).clamp(0.0, most); } } }
                ui.painter_at(full).rect_filled(b, 3.0, th.text.fade(if s.hovered() || s.dragged() { 0.4 } else { 0.2 }));
            }
            for h in hits { let y = bar.top() + h as f32 / self.rows.len().max(1) as f32 * long; ui.painter_at(full).rect_filled(Rect::from_min_size(pos2(bar.left(), y), vec2(BAR, 3.0)), 1.0, th.error.c()); }
        }
    }
    fn pop_up(&mut self, ctx: &Context, caret: Rect, th: &Theme, glass: Backdrop) {
        let Some(p) = &mut self.pop else { return }; const ROWS: usize = 9; let h = 21.0; let n = p.items.len().min(ROWS); let screen = ctx.content_rect(); let size = vec2(400.0, n as f32 * h + 34.0);
        let up = caret.bottom() + size.y > screen.bottom() - 4.0 && caret.top() - size.y > screen.top(); let at = pos2((caret.left() - 24.0).min(screen.right() - size.x - 4.0).max(4.0), if up { caret.top() - size.y - 4.0 } else { caret.bottom() + 4.0 }); let r = Rect::from_min_size(at, size); p.rect = r;
        p.sel = p.sel.min(p.items.len() - 1); if p.sel < p.top { p.top = p.sel; } else if p.sel >= p.top + ROWS { p.top = p.sel + 1 - ROWS; } let mut pick = false;
        Area::new(Id::new("code-pop")).order(Order::Foreground).fade_in(false).fixed_pos(at).constrain(false).show(ctx, |ui| {
            let resp = ui.allocate_rect(r, Sense::click()); theme::glass(ui.painter(), r, &Theme { glass_opacity: th.glass_opacity.max(0.96), ..th.clone() }, glass, 8.0); let c = ui.painter_at(r.shrink(3.0));
            if resp.contains_pointer() { let s = ui.input(|i| i.smooth_scroll_delta().y); if s.abs() > 1.0 { p.top = (p.top as f32 - (s / h).clamp(-3.0, 3.0).signum()).clamp(0.0, (p.items.len() - n) as f32) as usize; p.sel = p.sel.clamp(p.top, p.top + n - 1); } }
            for k in 0..n { let i = p.top + k; let it = &p.items[i]; let b = Rect::from_min_size(r.min + vec2(4.0, 4.0 + k as f32 * h), vec2(size.x - 8.0, h)); let s = ui.interact(b, Id::new(("code-item", k)), Sense::click()); if s.clicked() { p.sel = i; pick = true; }
                if i == p.sel { c.rect_filled(b, 5.0, th.accent.fade(0.25)); } else if s.hovered() { c.rect_filled(b, 5.0, th.text.fade(0.07)); } let y = b.center().y; let g = c.text(pos2(b.left() + 8.0, y), Align2::LEFT_CENTER, &it.label, FontId::monospace(13.0), th.text.c()); let left = g.right() + 2.0;
                let kind = c.text(pos2(b.right() - 8.0, y), Align2::RIGHT_CENTER, it.what.name(), FontId::proportional(11.0), th.text_dim.c()); if let Some(a) = &it.args { c.with_clip_rect(Rect::from_min_max(pos2(left, b.top()), pos2(kind.left() - 8.0, b.bottom()))).text(pos2(left, y), Align2::LEFT_CENTER, format!("({a})"), FontId::monospace(11.5), th.text_dim.c()); } }
            let it = &p.items[p.sel]; let mut s = match &it.args { Some(a) => format!("{}({a})", it.label), None => it.label.clone() }; if !it.note.is_empty() { s += &format!("  {}{}", if it.args.is_some() && it.note.starts_with("->") { "" } else { "· " }, it.note); } let mut j = LayoutJob::simple_singleline(s, FontId::proportional(11.5), th.text_dim.c()); j.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 24.0); let g = ui.ctx().fonts_mut(|f| f.layout_job(j)); c.hline(r.x_range().shrink(6.0), r.bottom() - 26.0, Stroke::new(1.0, th.text.fade(0.12))); c.galley(pos2(r.left() + 12.0, r.bottom() - 21.0), g, th.text_dim.c());
        });
        if pick { self.accept(); self.focus = true; self.reveal = Some(false); }
    }
    /// Find, replace and go-to fields, above the text.
    fn bars(&mut self, ui: &mut Ui, ps: &[Problem]) {
        if self.find.is_none() && self.go.is_none() { self.in_field = false; return; }
        // Keys for the fields, taken before the fields see them. egui has already dropped the focus when Escape arrives.
        let on = |ui: &Ui| ui.memory(|m| m.focused()).is_some_and(|f| (0..3).any(|n| f == field(n))); let mine = on(ui) || (self.in_field && ui.input(|i| i.key_pressed(Key::Escape))); let (mut close, mut enter) = (false, None);
        if mine { let evs = ui.input_mut(|i| { let mut v = vec![]; i.events.retain(|e| if let Event::Key { key, pressed: true, modifiers, .. } = e { v.push((*key, *modifiers)); !(matches!(key, Key::Escape | Key::Enter | Key::F3 | Key::F8) || ((modifiers.ctrl || modifiers.command) && !modifiers.alt && matches!(key, Key::F | Key::H | Key::G | Key::Plus | Key::Equals | Key::Minus | Key::Num0))) } else { true }); v });
            for (k, m) in evs { match k { Key::Escape => close = true, Key::Enter => enter = Some(m), _ => { self.common_key(k, m, ps); } } } }
        if let Some((mut s, first)) = self.go.take() {
            ui.horizontal(|ui| { ui.label("Go to line"); let r = ui.add(TextEdit::singleline(&mut s).id(field(2)).desired_width(90.0).hint_text(format!("1 to {}", self.buf.lines()))); if first { r.request_focus(); } ui.weak("a column can follow, as in 12:5"); });
            let mut it = s.split([':', ',']).map(|x| x.trim().parse::<usize>().ok()); if let Some(Some(l)) = it.next() && enter.is_some() { let p = self.buf.pos(l, it.next().flatten().unwrap_or(1)); self.go_to(p); close = true; } if !close && enter.is_none() { self.go = Some((s, false)); } else { self.focus = true; }
        }
        self.hits(); let m = self.buf.main().range(); let mut act = 0;
        if let Some(f) = &mut self.find {
            let first = std::mem::take(&mut f.focus); let old = f.q.clone(); let i = f.hits.iter().position(|h| *h == m);
            ui.horizontal(|ui| { let r = ui.add(TextEdit::singleline(&mut f.q).id(field(0)).desired_width(210.0).hint_text("Find")); if first { r.request_focus(); let mut s = TextEdit::load_state(ui.ctx(), field(0)).unwrap_or_default(); s.cursor.set_char_range(Some(egui::text::CCursorRange::two(CCursor::new(0), CCursor::end_of_str(&f.q)))); s.store(ui.ctx(), field(0)); }
                ui.toggle_value(&mut f.case, "Aa").on_hover_text("Match upper and lower case"); ui.toggle_value(&mut f.word, "Word").on_hover_text("Whole words only"); if ui.button("Previous").on_hover_text("Shift F3").clicked() { act = 1; } if ui.button("Next").on_hover_text("F3").clicked() { act = 2; }
                ui.weak(if f.q.is_empty() { String::new() } else if f.hits.is_empty() { "nothing found".into() } else { format!("{} of {}", i.map_or("?".into(), |i| (i + 1).to_string()), f.hits.len()) }); if ui.button("Close").clicked() { close = true; } if !f.replace && ui.button("Replace...").on_hover_text("Ctrl H").clicked() { f.replace = true; } });
            if f.replace { ui.horizontal(|ui| { ui.add(TextEdit::singleline(&mut f.with).id(field(1)).desired_width(210.0).hint_text("Replace with")); if ui.button("Replace").clicked() { act = 3; } if ui.button("Replace all").clicked() { act = 4; } }); }
            if let Some(m) = enter { act = if ui.memory(|x| x.has_focus(field(1))) { if m.ctrl { 4 } else { 3 } } else if m.shift { 1 } else { 2 }; }
            if f.q != old { let at = m.start; self.hits(); if let Some(r) = self.find.as_ref().and_then(|f| f.hits.iter().find(|h| h.start >= at).or(f.hits.first())).cloned() { self.buf.select(r); self.reveal = Some(true); } }
        }
        match act { 1 => self.next_hit(true), 2 => self.next_hit(false), 3 => self.replace_hit(false), 4 => self.replace_hit(true), _ => {} } if close { self.find = None; self.focus = true; } self.in_field = on(ui);
    }
    /// The whole editor. True when the text was changed.
    pub fn ui(&mut self, ui: &mut Ui, th: &Theme, glass: Backdrop, w: &dyn World, ps: &[Problem]) -> bool {
        if self.helpers.is_empty() && self.buf.lang == Lang::Wgsl { self.helpers = complete::declarations(&w.prelude()).fns.into_iter().map(|f| f.0).collect(); if self.helpers.is_empty() { self.helpers.push(String::new()); } self.marks.rev = 0; self.marks.col.clear(); }
        let start = self.buf.rev; self.bars(ui, ps); let shown = ps.len().min(3); let a = ui.available_rect_before_wrap(); let gap = ui.spacing().item_spacing.y; let line = (th.font_size * 1.5).max(18.0); let foot = line + gap + shown as f32 * (line + gap) + 4.0;
        let r = Rect::from_min_max(a.min, pos2(a.right(), a.bottom() - foot)); self.canvas(ui, r, th, glass, w, ps); ui.allocate_rect(r, Sense::hover());
        for p in ps.iter().take(3) { ui.horizontal(|ui| { ui.set_height(line); let t = match p.line { Some(l) => format!("Line {l}   {}", p.msg), None => p.msg.clone() }; let l = ui.add(Label::new(RichText::new(t).color(th.error.c())).truncate().sense(Sense::click())); if let Some(n) = p.line { if l.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Go there (F8)").clicked() { let q = self.buf.pos(n, p.col.max(1)); self.go_to(q); } } }); }
        self.status(ui, line); if self.help { self.help_card(ui.ctx(), a, th, glass); }
        self.buf.rev != start && { self.raw = self.text(); true }
    }
    fn status(&mut self, ui: &mut Ui, h: f32) {
        ui.horizontal(|ui| {
            ui.set_height(h); let m = self.buf.main(); let (l, c) = self.buf.place(m.head); let n = self.buf.sels().len(); let picked: usize = self.buf.sels().iter().map(|s| self.buf.text()[s.range()].chars().count()).sum();
            let mut s = format!("Line {l}, column {c}"); if picked > 0 { s += &format!("   {picked} selected"); } if n > 1 { s += &format!("   {n} cursors"); } ui.weak(s);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.selectable_label(self.help, "Shortcuts").clicked() { self.help = !self.help; } if ui.selectable_label(self.wrap, "Wrap").on_hover_text("Wrap long lines (Alt Z)").clicked() { self.wrap = !self.wrap; self.reveal = Some(false); } if ui.selectable_label(self.find.is_some(), "Find").on_hover_text("Ctrl F").clicked() { if self.find.take().is_none() { self.open_find(false); } }
                ui.menu_button(self.buf.lang.name(), |ui| { for l in Lang::ALL { if ui.selectable_label(self.buf.lang == l, l.name()).clicked() { self.over = Some(l); ui.close(); } } }).response.on_hover_text("How the text is coloured");
                ui.weak(match self.buf.unit { Unit::Tab => "Tabs".into(), Unit::Spaces(n) => format!("{n} spaces") }); if self.buf.crlf { ui.weak("CRLF").on_hover_text("Windows line endings, kept as they are"); }
            });
        });
    }
    fn help_card(&mut self, ctx: &Context, a: Rect, th: &Theme, glass: Backdrop) {
        let half = SHORTCUTS.len().div_ceil(2); let size = vec2(760.0f32.min(ctx.content_rect().width() - 20.0), half as f32 * 21.0 + 62.0); let at = (a.center() - size * 0.5).max(ctx.content_rect().min + vec2(8.0, 8.0)); let r = Rect::from_min_size(at, size);
        Area::new(Id::new("code-help")).order(Order::Foreground).fade_in(false).fixed_pos(at).show(ctx, |ui| { ui.allocate_rect(r, Sense::click()); theme::glass(ui.painter(), r, &Theme { glass_opacity: th.glass_opacity.max(0.96), ..th.clone() }, glass, th.radius);
            let c = ui.painter_at(r); c.text(r.min + vec2(16.0, 12.0), Align2::LEFT_TOP, "Editor shortcuts", FontId::proportional(15.0), th.text.c()); if ui.put(Rect::from_min_size(pos2(r.right() - 72.0, r.top() + 9.0), vec2(58.0, 22.0)), Button::new("Close")).clicked() { self.help = false; self.focus = true; }
            for (i, (k, d)) in SHORTCUTS.iter().enumerate() { let q = pos2(r.left() + 16.0 + (i / half) as f32 * (size.x * 0.5), r.top() + 44.0 + (i % half) as f32 * 21.0); c.text(q, Align2::LEFT_TOP, *k, FontId::proportional(12.5), th.accent.c()); c.text(q + vec2(180.0, 0.0), Align2::LEFT_TOP, *d, FontId::proportional(12.5), th.text.c()); } });
    }
}

// ----- in the app -----
struct Around<'a> { e: &'a Engine, id: NodeId, lang: Lang }
impl World for Around<'_> {
    fn params(&self, op: &str) -> Vec<(String, String)> {
        let g = &self.e.g; let base = g.get(self.id).map_or(ROOT, |n| n.parent); let Some(n) = (if op.is_empty() { Some(self.id) } else { g.resolve(base, op) }).and_then(|i| g.get(i)) else { return vec![] };
        n.params.iter().filter(|p| self.lang != Lang::Wgsl || !matches!(p.def.kind, Kind::Str | Kind::File | Kind::Op)).map(|p| (p.def.name.clone(), p.def.label.clone())).collect()
    }
    fn ops(&self) -> Vec<(String, String)> {
        let g = &self.e.g; let Some(n) = g.get(self.id) else { return vec![] }; let list = |c: NodeId, pre: &str| g.get(c).map_or(vec![], |c| c.children.iter().filter_map(|k| g.get(*k)).map(|k| (format!("{pre}{}", k.name), k.ty.ty.to_string())).collect::<Vec<_>>());
        let mut v = list(n.parent, ""); if n.parent != ROOT { v.extend(list(g.get(n.parent).map_or(ROOT, |p| p.parent), "../")); } v.extend(list(ROOT, "/")); v.truncate(2000); v
    }
    fn prelude(&self) -> String {
        let Some(n) = self.e.g.get(self.id) else { return String::new() }; if n.ty.ty == "shader_material" { return include_str!("../../shaders/scene.wgsl").split("//USER").next().unwrap_or("").into(); }
        let mut s = include_str!("../../shaders/prelude.wgsl").to_string(); let mut last = ""; for p in &n.params { let g = p.def.group.as_str(); let k = n.params.iter().filter(|q| q.def.group == g).count(); if !g.is_empty() && g != last && (2..=4).contains(&k) { s += &format!("fn {g}_() -> vec{k}f {{ }}\n"); } last = g; } s
    }
}
impl App {
    pub fn code_editor(&mut self, ui: &mut Ui, id: NodeId) {
        // Keep the shader compiling while it is edited, even when its node is out of sight.
        self.e.output(id, 0); let n = &self.e.g.nodes[&id]; let own = n.param("source").is_some_and(|p| !p.value.text().is_empty() || p.expr.is_some());
        // Text that another operator uses as its code shows that operator's errors.
        let user = if n.family() == Family::Data && self.e.error(id).is_none() { self.e.g.nodes.values().find(|u| u.id != id && u.param("source").is_some_and(|p| { let s = p.value.text(); !s.is_empty() && self.e.g.resolve(u.parent, &s) == Some(id) })).map(|u| u.id) } else { None };
        if let Some(u) = user { self.e.output(u, 0); } let from = user.unwrap_or(id); let err = self.e.error(from).unwrap_or("").to_string(); let mut ps = complete::problems(&err);
        if own { for p in &mut ps { if p.line.take().is_some() { p.msg = format!("in the code from {}: {}", self.e.pstr(id, "source"), p.msg); } } }
        let mut ed = std::mem::take(&mut self.code); let n = &self.e.g.nodes[&id]; ed.follow(id, n.ty.ty, &n.text); let lang = ed.buf.lang; if let Some(l) = ps.iter().filter_map(|p| p.line).max() && l > ed.buf.lines() { for p in &mut ps { p.line = p.line.map(|l| l.min(ed.buf.lines())); } }
        let changed = ed.ui(ui, &self.theme, self.back, &Around { e: &self.e, id: if lang == Lang::Wgsl { from } else { id }, lang }, &ps);
        if changed { let n = self.e.g.nodes.get_mut(&id).unwrap(); n.text = ed.text(); n.touched += 1; self.dirty = true; } self.code = ed;
    }
}

#[cfg(test)]
mod tests;
