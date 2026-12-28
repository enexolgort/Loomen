//! The step grid of the Drum steps module. The text of a lane stays what is stored; every edit here rewrites that text
//! and keeps the spaces and bars someone typed into it.
use super::*;
use crate::ops::grid::{self, LANE, drum_lane};

/// Steps in one row, and in one beat.
const ROW: usize = 16;
const BEAT: usize = 4;

// ----- text -----
fn apart(c: char) -> bool { c.is_whitespace() || c == '|' }
/// The letters of the steps alone.
fn letters(t: &str) -> Vec<char> { t.chars().filter(|c| !apart(*c)).collect() }
fn hit(c: char) -> bool { matches!(c, 'x' | 'X' | '1') }
/// The letters this lane uses for a hit and for a rest.
fn style(t: &str) -> (char, char) {
    let rest = t.chars().find(|c| matches!(c, '.' | '-' | '0')).unwrap_or(if t.contains('1') { '0' } else { '.' });
    (if rest == '0' || t.contains('1') { '1' } else { 'x' }, rest)
}
/// Writes other steps into a lane. What sets the steps apart stays in place, and goes on the same way in a longer lane.
fn lay(t: &str, new: &[char]) -> String {
    let mut gaps = vec![String::new()]; for c in t.chars() { if apart(c) { gaps.last_mut().unwrap().push(c); } else { gaps.push(String::new()); } }
    let old = gaps.len() - 1; let first = |f: &dyn Fn(&str) -> bool| (1..old).find(|k| f(&gaps[*k])); let marks = [first(&|g| g.contains('|')), first(&|g| !g.is_empty())];
    let mut out = String::new();
    for (k, c) in new.iter().enumerate() {
        if k < old { out += &gaps[k]; } else if k > 0 && let Some(m) = marks.iter().flatten().find(|m| k % **m == 0) { out += &gaps[*m]; }
        out.push(*c);
    }
    if new.len() == old { out += &gaps[old]; } out
}
/// One step switched on or off. A step that is so already keeps its letter.
fn set(t: &str, k: usize, on: bool) -> String { let (x, o) = style(t); let mut v = letters(t); if let Some(c) = v.get_mut(k) && hit(*c) != on { *c = if on { x } else { o }; } lay(t, &v) }
fn resize(t: &str, n: usize) -> String { let mut v = letters(t); v.resize(n.min(LANE), style(t).1); lay(t, &v) }
/// Turns the lane round: positive is later.
fn shift(t: &str, by: isize) -> String { let mut v = letters(t); if !v.is_empty() { let n = v.len() as isize; v.rotate_right(by.rem_euclid(n) as usize); } lay(t, &v) }
fn double(t: &str) -> String { let mut v = letters(t); if v.len() * 2 <= LANE { v.extend_from_within(..); } lay(t, &v) }
/// Hits wherever `f` says so, in a lane of the same length.
fn fill(t: &str, f: impl Fn(usize) -> bool) -> String { let (x, o) = style(t); let v: Vec<char> = (0..letters(t).len()).map(|k| if f(k) { x } else { o }).collect(); lay(t, &v) }
/// So many hits, as evenly as possible.
fn spread(t: &str, hits: usize) -> String { let n = letters(t).len(); fill(t, |k| k * hits % n.max(1) < hits) }

// ----- drawing -----
/// Where the squares of a lane are.
#[derive(Clone, Copy)] struct Plan { at: Pos2, cell: f32, gap: f32, beat: f32, n: usize }
impl Plan {
    fn new(at: Pos2, wide: f32, n: usize) -> Plan {
        let (gap, beat) = (2.0, 5.0); let beats = (ROW / BEAT - 1) as f32; let cell = ((wide - gap * (ROW as f32 - 1.0 - beats) - beat * beats) / ROW as f32).clamp(6.0, 26.0); Plan { at, cell, gap, beat, n }
    }
    fn rows(&self) -> usize { self.n.div_ceil(ROW).max(1) }
    fn left(&self, c: usize) -> f32 { let b = (c / BEAT) as f32; self.at.x + c as f32 * (self.cell + self.gap) + b * (self.beat - self.gap) }
    fn rect(&self, k: usize) -> Rect { Rect::from_min_size(pos2(self.left(k % ROW), self.at.y + (k / ROW) as f32 * (self.cell + self.beat)), Vec2::splat(self.cell)) }
    fn all(&self) -> Rect { Rect::from_min_max(self.at, self.rect(self.rows() * ROW - 1).max) }
    /// The step nearest to a point, which may lie outside. None behind the end of the lane.
    fn step(&self, p: Pos2) -> Option<usize> {
        let r = ((p.y - self.at.y + self.beat * 0.5) / (self.cell + self.beat)).clamp(0.0, self.rows() as f32 - 1.0) as usize;
        let c = (1..ROW).take_while(|c| p.x >= self.left(*c) - self.gap * 0.5).count(); Some(r * ROW + c).filter(|k| *k < self.n)
    }
}

impl App {
    /// One lane: its name, a few tools, and a square for every step.
    pub(super) fn lane(&mut self, ui: &mut Ui, id: NodeId, i: usize) {
        let p = &self.e.g.nodes[&id].params[i]; let (text, isx) = (p.value.text(), p.expr.is_some()); let open = Id::new(("steptext", id, i));
        ui.add_space(4.0);
        if isx {
            // An expression decides: show what it gives, but leave it alone.
            self.row(ui, id, i..i + 1, false); if let Ok(v) = self.e.param(id, i) && let Ok(s) = drum_lane(&v.text()) { self.squares(ui, id, i, &s, None); } return;
        }
        let read = drum_lane(&text); let mut new: Option<String> = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0; self.name(ui, id, i..i + 1, false, 50.0); if self.e.g.nodes[&id].params[i].expr.is_some() { return; }
            let Ok(s) = &read else { return };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let more = self.tool(ui, ("stepmore", id, i), "...", "More", true);
                Popup::menu(&more).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    let mut hits = s.iter().filter(|h| **h).count(); ui.horizontal(|ui| { ui.label("Spread evenly"); if ui.add(DragValue::new(&mut hits).range(0..=s.len()).speed(0.1).suffix(" hits").update_while_editing(false)).changed() { new = Some(spread(&text, hits)); } }); ui.separator();
                    for (t, by) in [("Every step", 1), ("Every 2nd step", 2), ("Every 4th step", 4)] { if ui.button(t).clicked() { new = Some(fill(&text, |k| k % by == 0)); ui.close(); } }
                    if ui.button("Clear").clicked() { new = Some(fill(&text, |_| false)); ui.close(); } ui.separator();
                    let mut on: bool = ui.data(|d| d.get_temp(open)).unwrap_or(false); if ui.checkbox(&mut on, "Show as text").changed() { ui.data_mut(|d| d.insert_temp(open, on)); ui.close(); }
                });
                if self.tool(ui, ("stepdouble", id, i), "x2", "Repeat the lane once more", !s.is_empty() && s.len() * 2 <= LANE).clicked() { new = Some(double(&text)); }
                if self.tool(ui, ("steplater", id, i), ">", "Move all steps one later", !s.is_empty()).clicked() { new = Some(shift(&text, 1)); }
                if self.tool(ui, ("stepsooner", id, i), "<", "Move all steps one earlier", !s.is_empty()).clicked() { new = Some(shift(&text, -1)); }
                ui.spacing_mut().button_padding.y = 1.0; ui.spacing_mut().interact_size = vec2(40.0, 20.0); for t in [TextStyle::Button, TextStyle::Body, TextStyle::Monospace] { ui.style_mut().text_styles.insert(t, FontId::proportional(12.0)); }
                let mut n = s.len(); let r = ui.add(DragValue::new(&mut n).range(0..=LANE).speed(0.15).suffix(if s.len() == 1 { " step" } else { " steps" }).update_while_editing(false)).on_hover_text("Length of the lane. Drag, or click and type.");
                // Steps cut off while dragging come back when the same drag goes the other way.
                let kept = Id::new(("steplong", id, i)); if r.drag_started() { ui.data_mut(|d| d.insert_temp(kept, text.clone())); }
                if r.changed() { let from: String = if r.dragged() { ui.data(|d| d.get_temp(kept)) } else { None }.unwrap_or_else(|| text.clone()); new = Some(resize(&from, n)); }
            });
        });
        if self.e.g.nodes[&id].params[i].expr.is_some() { return; }
        match &read { Ok(s) => if let Some(t) = self.squares(ui, id, i, s, Some(&text)) { new = Some(t); }, Err(_) => { ui.data_mut(|d| d.insert_temp(open, true)); } }
        if ui.data(|d| d.get_temp(open)).unwrap_or(false) {
            let mut t = new.clone().unwrap_or_else(|| text.clone()); let mut e = TextEdit::singleline(&mut t).id(open.with("edit")).font(TextStyle::Monospace).desired_width(f32::INFINITY); if read.is_err() { e = e.text_color(self.theme.error.c()); }
            let r = ui.add(e).on_hover_text("x is a hit, . is silence. Spaces and | only set steps apart."); if r.changed() { new = Some(t); } self.drop(&r, id, i);
            if let Err(x) = &read { ui.add(Label::new(RichText::new(x).size(10.5).color(self.theme.error.c())).wrap()); }
        }
        if let Some(t) = new && t != text { self.put(id, i, Value::Str(t)); }
    }
    fn tool(&self, ui: &mut Ui, key: (&str, NodeId, usize), t: &str, tip: &str, on: bool) -> Response {
        let (_, q) = ui.allocate_space(vec2(22.0, 20.0)); let r = ui.interact(q, Id::new(key), if on { Sense::click() } else { Sense::hover() }); let th = &self.theme;
        let back = if !on { th.widget.fade(0.4) } else if r.is_pointer_button_down_on() { th.widget_active.c() } else if r.hovered() { th.widget_hover.c() } else { th.widget.c() };
        ui.painter().rect_filled(q, (th.radius * 0.5).min(7.0), back); ui.painter().text(q.center(), Align2::CENTER_CENTER, t, FontId::proportional(12.0), if on { th.text.c() } else { th.text_dim.fade(0.4) }); r.on_hover_text(tip)
    }
    /// The squares of a lane, with a frame round the one playing now. Clicks and drags change `text`, if there is one.
    fn squares(&mut self, ui: &mut Ui, id: NodeId, i: usize, s: &[bool], text: Option<&str>) -> Option<String> {
        if s.is_empty() { ui.label(RichText::new("No steps: this lane is silent.").size(11.0).color(self.theme.text_dim.c())); return None; }
        let pl = Plan::new(ui.cursor().min, ui.available_width() - 4.0, s.len()); let all = pl.all(); ui.allocate_space(vec2(all.width(), all.height() + 4.0));
        let r = ui.interact(all, Id::new(("steps", id, i)), if text.is_some() { Sense::click_and_drag() } else { Sense::hover() }); let mut out = None; let mut s = s.to_vec();
        if let Some(text) = text {
            // The first square decides whether this drag paints or erases. Fast moves fill in what lies between.
            let key = Id::new(("steppaint", id, i)); let was: Option<(bool, Pos2)> = ui.data(|d| d.get_temp(key)); let down = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
            if (down || r.clicked() || was.is_some()) && let Some(m) = r.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos())) {
                if let Some((on, a)) = was.or_else(|| pl.step(m).map(|k| (!s[k], m))) {
                    let mut t = text.to_string(); let n = ((m - a).length() / (pl.cell * 0.5)).ceil().clamp(1.0, 2000.0) as usize;
                    for j in 0..=n { if let Some(k) = pl.step(a.lerp(m, j as f32 / n as f32)) && s[k] != on { s[k] = on; t = set(&t, k, on); } }
                    if t != text { out = Some(t); } ui.data_mut(|d| d.insert_temp(key, (on, m)));
                }
            }
            if !down { ui.data_mut(|d| d.remove::<(bool, Pos2)>(key)); }
        }
        let (th, p) = (&self.theme, ui.painter()); let round = (pl.cell * 0.25).min(th.radius * 0.5); let over = r.hover_pos().filter(|_| text.is_some()).and_then(|m| pl.step(m)); let now = grid::step(&self.e, id).map(|k| k % s.len()); let dim = if text.is_some() { 1.0 } else { 0.55 };
        for (k, on) in s.iter().enumerate() {
            let q = pl.rect(k); if !p.clip_rect().intersects(q) { continue; }
            // The first step of each beat is a little brighter, so that the eye finds its place.
            if *on { p.rect_filled(q, round, th.accent.fade(dim)); p.rect_filled(Rect::from_min_max(q.min, pos2(q.right(), q.center().y)).shrink(1.0), (round - 1.0).max(0.0), th.highlight.fade(0.22 * th.sheen * dim)); }
            else { p.rect_filled(q, round, if k % BEAT == 0 { th.widget_hover } else { th.widget }.fade(dim)); p.rect_stroke(q, round, Stroke::new(1.0, th.text_dim.fade(if k % BEAT == 0 { 0.28 } else { 0.14 })), StrokeKind::Inside); }
            if over == Some(k) { p.rect_stroke(q, round, Stroke::new(1.0, th.text.fade(0.6)), StrokeKind::Inside); } if now == Some(k) { p.rect_stroke(q.expand(1.0), round + 1.0, Stroke::new(1.6, th.text.c()), StrokeKind::Middle); }
        }
        let r = if text.is_some() { r.on_hover_cursor(CursorIcon::PointingHand) } else { r }; self.drop(&r, id, i); out
    }
}

#[cfg(test)]
mod tests {
    use super::{super::view::tests::Rig, *};
    #[test] fn edits_keep_what_was_typed() {
        assert_eq!(set("X... x...", 4, false), "X... ...."); assert_eq!(set("X... x...", 1, true), "Xx.. x..."); assert_eq!(set("X...", 0, true), "X...", "a hit keeps its letter");
        assert_eq!(set("10|00", 3, true), "10|01"); assert_eq!(set("--", 0, true), "x-"); assert_eq!(set("1-", 0, false), "--"); assert_eq!(set("x.", 9, true), "x.");
        assert_eq!(shift("X..x ....", 1), ".X.. x..."); assert_eq!(shift("X..x ....", -1), "..x. ...X"); assert_eq!(shift("", 1), "");
        assert_eq!(fill("x... x... ", |_| false), ".... .... ", "a space at the end stays");
    }
    #[test] fn lanes_grow_and_shrink() {
        assert_eq!(resize("x...", 6), "x....."); assert_eq!(resize("x... x...", 5), "x... x"); assert_eq!(resize("", 3), "..."); assert_eq!(resize("x.", 0), ""); assert_eq!(resize("x", 999).len(), LANE);
        assert_eq!(resize("x... x...", 12), "x... x... ...."); assert_eq!(double("x.. x.. | x.. ..."), "x.. x.. | x.. ... | x.. x.. | x.. ..."); assert_eq!(double("x..."), "x...x..."); let t = "x".repeat(200); assert_eq!(double(&t), t);
        for t in ["x...x...|x...x...", "X x 1", " x|.", "", "0011"] { for u in [resize(t, 20), double(t), shift(t, 3), spread(t, 2), set(t, 1, true)] { assert!(drum_lane(&u).is_ok(), "{t:?} {u:?}"); } assert_eq!(resize(t, letters(t).len()), t); }
    }
    #[test] fn hits_are_spread_evenly() {
        assert_eq!(spread("................", 4), "x...x...x...x..."); assert_eq!(spread("........", 3), "x..x..x."); assert_eq!(spread("x...", 0), "...."); assert_eq!(spread("....", 4), "xxxx"); assert_eq!(spread("", 0), "");
        for n in 1..40 { for h in 0..=n { let v = drum_lane(&spread(&".".repeat(n), h)).unwrap(); assert_eq!(v.iter().filter(|x| **x).count(), h, "{h} in {n}"); } }
    }
    #[test] fn a_point_finds_its_step() {
        let p = Plan::new(pos2(10.0, 20.0), 290.0, 40); for k in 0..40 { assert_eq!(p.step(p.rect(k).center()), Some(k)); } assert_eq!(p.rows(), 3); assert!(p.all().width() <= 290.5);
        assert_eq!(p.step(p.rect(8).left_center() - vec2(600.0, 0.0)), Some(0)); assert_eq!(p.step(p.rect(3).center() - vec2(0.0, 99.0)), Some(3)); assert_eq!(p.step(p.rect(41).center()), None);
    }

    /// A grid with a clocked module 'm', selected.
    fn rig(set: &str) -> (Rig, NodeId) { let mut r = Rig::new(&format!("g = op('/').create('loomengrid', 'g')\nm = g.create('drum_steps_grid', 'm'{set})\n")); let id = r.id("g/m"); r.app.cur = r.id("g"); r.app.sel = vec![id]; for _ in 0..4 { r.go(vec![]); } (r, id) }
    fn text(r: &Rig, id: NodeId, i: usize) -> String { r.app.e.g.nodes[&id].params[i].value.text() }
    fn plan(r: &Rig, id: NodeId, i: usize) -> Plan { let q = r.ctx.read_response(Id::new(("steps", id, i))).expect("the lane is not on screen").rect; Plan::new(q.min, q.width(), drum_lane(&text(r, id, i)).unwrap().len()) }
    fn at(r: &Rig, id: NodeId, i: usize, k: usize) -> Pos2 { plan(r, id, i).rect(k).center() }
    fn tool(r: &mut Rig, key: &str, id: NodeId, i: usize) { let q = r.ctx.read_response(Id::new((key, id, i))).unwrap().rect.center(); r.click(q); }

    #[test] fn clicks_and_drags_change_the_text() {
        let (mut r, id) = rig(", a='X... x... | .... ....', b='........'"); r.click(at(&r, id, 0, 0)); assert_eq!(text(&r, id, 0), ".... x... | .... ...."); r.click(at(&r, id, 0, 15)); assert_eq!(text(&r, id, 0), ".... x... | .... ...x");
        // A drag that starts on a rest paints, also where the mouse jumps; one that starts on a hit erases.
        let undo = r.app.undo.len(); let (a, b) = (at(&r, id, 1, 1), at(&r, id, 1, 6)); r.go(vec![Event::PointerMoved(a)]); r.btn(a, true); r.go(vec![Event::PointerMoved(b)]); r.btn(b, false); r.go(vec![]);
        assert_eq!(text(&r, id, 1), ".xxxxxx."); assert_eq!(r.app.undo.len(), undo + 1, "one drag is one step back"); let (a, b) = (at(&r, id, 1, 3), at(&r, id, 1, 7)); r.drag(a, b); assert_eq!(text(&r, id, 1), ".xx.....");
        r.app.travel(true); assert_eq!(text(&r, id, 1), ".xxxxxx."); r.app.travel(true); assert_eq!(text(&r, id, 1), "........"); assert_eq!(text(&r, id, 0), ".... x... | .... ...x");
        // A press and a release within one frame count as well.
        let p = at(&r, id, 1, 2); let e = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }; r.go(vec![Event::PointerMoved(p)]); r.go(vec![e(true), e(false)]); r.go(vec![]); assert_eq!(text(&r, id, 1), "..x.....");
    }
    #[test] fn tools_work_on_one_lane() {
        let (mut r, id) = rig(", a='x...', b='x..'"); tool(&mut r, "steplater", id, 0); assert_eq!(text(&r, id, 0), ".x.."); tool(&mut r, "stepsooner", id, 0); tool(&mut r, "stepdouble", id, 0); assert_eq!(text(&r, id, 0), "x...x..."); assert_eq!(text(&r, id, 1), "x..");
        let pick = |r: &mut Rig, t: &str| { tool(r, "stepmore", id, 0); r.go(vec![]); let q = r.find(t).unwrap_or_else(|| panic!("no {t} in the menu")).center(); r.click(q); r.go(vec![]); };
        pick(&mut r, "Every 2nd step"); assert_eq!(text(&r, id, 0), "x.x.x.x."); pick(&mut r, "Clear"); assert_eq!(text(&r, id, 0), "........");
        assert!(r.find("........").is_none()); pick(&mut r, "Show as text"); assert!(r.find("........").is_some());
        // Dragging the length down and up again within one drag loses nothing.
        let q = r.find("3").unwrap().center(); r.go(vec![Event::PointerMoved(q)]); r.btn(q, true); let mut low = 9; for x in [-10.0, -20.0, -40.0, -20.0, 0.0, 20.0, 60.0] { r.go(vec![Event::PointerMoved(q + vec2(x, 0.0))]); low = low.min(text(&r, id, 1).len()); } r.btn(q + vec2(60.0, 0.0), false); r.go(vec![]);
        let t = text(&r, id, 1); assert!(low < 3 && t.len() > 3 && t.starts_with("x..") && !t[1..].contains('x'), "{low} {t}");
    }
    #[test] fn expressions_and_mistakes_are_left_alone() {
        let (mut r, id) = rig(", a='x..q', b='x...'"); let shown = |r: &Rig, i: usize| r.ctx.read_response(Id::new(("steps", id, i))); assert!(shown(&r, 0).is_none() && shown(&r, 1).is_some()); assert!(r.find("x..q").is_some(), "the text can be mended"); assert_eq!(text(&r, id, 0), "x..q");
        r.app.e.g.nodes.get_mut(&id).unwrap().params[1].expr = Some("'x' + '.x'".into()); for _ in 0..3 { r.go(vec![]); } let q = shown(&r, 1).unwrap().rect; r.click(q.left_center() + vec2(5.0, 0.0)); r.drag(q.left_center() + vec2(5.0, 0.0), q.center());
        let p = &r.app.e.g.nodes[&id].params[1]; assert_eq!((p.expr.as_deref(), p.value.text().as_str()), (Some("'x' + '.x'"), "x..."));
    }
    #[test] fn the_playing_step_is_known() {
        // Sixteenths at 120 beats a minute: after 1.3 seconds the eleventh step plays.
        let (mut r, id) = rig(""); let mut last = grid::step(&r.app.e, id).expect("it plays"); let t = r.app.e.abs_time; let from = last; for _ in 0..90 { r.go(vec![]); let k = grid::step(&r.app.e, id).unwrap(); assert!(k == last || k == last + 1); last = k; } let want = (r.app.e.abs_time - t) / 0.125; assert!(((last - from) as f64 - want).abs() <= 1.0, "{} steps, not {want}", last - from);
        r.app.e.g.nodes.get_mut(&id).unwrap().bypass = true; for _ in 0..3 { r.go(vec![]); } assert_eq!(grid::step(&r.app.e, id), None);
    }
}
