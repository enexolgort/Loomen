//! Curve editor for keyframe operators: draw, drag and shape keys instead of typing them.
use super::theme::Theme;
use super::*;
use crate::ops::signal::{self as sg, Key as K};

const RULER: f32 = 20.0;
const AXIS: f32 = 46.0;
const HINT: &str = "Double-click to add a key. Drag a key to move it, drag empty space to select. Scroll and pinch to move around.";

#[derive(Default)] enum Drag { #[default] None, Keys { orig: Vec<K>, sel: Vec<usize>, grab: usize, from: (f32, f32) }, Box { from: Pos2, base: Vec<usize> }, Seek }
/// Visible range: seconds and values.
#[derive(Clone, Copy, Debug)] pub struct View { t0: f32, t1: f32, v0: f32, v1: f32 }
impl Default for View { fn default() -> Self { View { t0: -0.2, t1: 5.0, v0: -0.2, v1: 1.2 } } }
#[derive(Default)] pub struct Curves { node: Option<NodeId>, sel: Vec<usize>, active: String, name: String, view: View, drag: Drag, snap: bool, pub text: bool }
#[derive(Default)] pub struct Did { pub changed: bool, pub seek: Option<f32> }

pub fn canvas_id() -> Id { Id::new("curve-canvas") }
/// 1, 2 or 5 times a power of ten: the grid step that gives lines at least `px` apart.
fn step(span: f32, size: f32, px: f32) -> f32 { let raw = (span / (size / px).max(1.0)).max(1e-6); let p = 10f32.powf(raw.log10().floor()); let m = raw / p; p * if m <= 1.0 { 1.0 } else if m <= 2.0 { 2.0 } else if m <= 5.0 { 5.0 } else { 10.0 } }
fn round_to(x: f32, q: f32) -> f32 { let r = ((x as f64 / q as f64).round() * q as f64) as f32; if r == 0.0 { 0.0 } else { r } }
/// Group keys by channel, in time order, and report where the selected ones went.
fn tidy(k: Vec<K>, sel: &[usize]) -> (Vec<K>, Vec<usize>) {
    let names = sg::key_channels(&k); let mut v: Vec<(usize, bool, K)> = k.into_iter().enumerate().map(|(i, k)| (names.iter().position(|n| *n == k.channel).unwrap_or(0), sel.contains(&i), k)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.t.total_cmp(&b.2.t)));
    let s = v.iter().enumerate().filter(|(_, x)| x.1).map(|(i, _)| i).collect(); (v.into_iter().map(|x| x.2).collect(), s)
}
/// Move the selected keys, never before time zero.
fn moved(orig: &[K], sel: &[usize], dt: f32, dv: f32) -> (Vec<K>, Vec<usize>) {
    let first = sel.iter().filter_map(|i| orig.get(*i)).map(|k| k.t).fold(f32::MAX, f32::min); let dt = dt.max(-first.max(0.0));
    let mut k = orig.to_vec(); for i in sel { if let Some(k) = k.get_mut(*i) { k.t = round_to(k.t + dt, 1e-5); k.v = round_to(k.v + dv, 1e-5); } } tidy(k, sel)
}
/// Rewrite the operator's text, keeping any comments the user wrote.
fn store(old: &str, k: &[K]) -> String {
    let new = sg::write_keys(k); let (head, body) = new.split_once('\n').unwrap_or((&new, "")); let mut o = format!("{head}\n");
    for l in old.lines().filter(|l| l.trim_start().starts_with('#') && l.trim() != head) { o += l; o.push('\n'); } o + body
}
fn free_name(k: &[K]) -> String { let n = sg::key_channels(k); (1..).map(|i| format!("chan{i}")).find(|c| !n.contains(c)).unwrap() }

impl Curves {
    fn fit(&mut self, k: &[K]) {
        let (mut t1, mut lo, mut hi) = (0f32, f32::MAX, f32::MIN); for k in k { t1 = t1.max(k.t); lo = lo.min(k.v); hi = hi.max(k.v); }
        if lo > hi { (lo, hi) = (0.0, 1.0); } if hi - lo < 1e-4 { lo -= 0.5; hi += 0.5; } if t1 < 1e-3 { t1 = 1.0; }
        let m = (hi - lo) * 0.12; self.view = View { t0: -t1 * 0.03, t1: t1 * 1.06, v0: lo - m, v1: hi + m };
    }
    /// Follow the operator being edited, and changes made elsewhere such as undo.
    fn sync(&mut self, id: NodeId, k: &[K]) {
        if self.node != Some(id) { *self = Curves { node: Some(id), snap: self.snap, ..Default::default() }; self.fit(k); }
        self.sel.retain(|i| *i < k.len());
        let names = sg::key_channels(k); if !names.contains(&self.active) { self.active = names.first().cloned().unwrap_or_default(); self.name = self.active.clone(); }
    }
    fn remove(&mut self, k: &mut Vec<K>) { let s = std::mem::take(&mut self.sel); let mut i = 0; k.retain(|_| { i += 1; !s.contains(&(i - 1)) }); self.drag = Drag::None; }
    fn shape(&self, k: &mut [K], how: &str) { for i in &self.sel { k[*i].interp = how.into(); } }

    /// The graph itself. `nav` is this frame's scroll and zoom, `play` where the operator is reading now.
    pub fn canvas(&mut self, ui: &mut Ui, full: Rect, k: &mut Vec<K>, th: &Theme, cols: &[Color32], play: Option<f32>, nav: (Vec2, f32)) -> Did {
        let mut did = Did::default(); let r = Rect::from_min_max(full.min + vec2(AXIS, RULER), full.max); if r.width() < 20.0 || r.height() < 20.0 { return did; }
        let resp = ui.interact(full, canvas_id(), Sense::click_and_drag()); let (shift, mouse) = ui.input(|i| (i.modifiers.shift, i.pointer.latest_pos()));
        // Move around: over the ruler only time zooms, over the value axis only values do.
        let mut v = self.view; let (st, sv) = ((v.t1 - v.t0) / r.width(), (v.v1 - v.v0) / r.height());
        let (mut pan, mut zoom) = (Vec2::ZERO, 1.0); if resp.contains_pointer() { (pan, zoom) = nav; }
        if resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Secondary) { pan += resp.drag_delta(); }
        v.t0 -= pan.x * st; v.t1 -= pan.x * st; v.v0 += pan.y * sv; v.v1 += pan.y * sv;
        if zoom != 1.0 && let Some(m) = mouse {
            let z = 1.0 / zoom; let (ct, cv) = (v.t0 + (m.x - r.left()) * st, v.v0 + (r.bottom() - m.y) * sv);
            if m.x >= r.left() && ((v.t1 - v.t0) * z).clamp(0.01, 1e5) == (v.t1 - v.t0) * z { v.t0 = ct + (v.t0 - ct) * z; v.t1 = ct + (v.t1 - ct) * z; }
            if m.y >= r.top() && ((v.v1 - v.v0) * z).clamp(1e-4, 1e7) == (v.v1 - v.v0) * z { v.v0 = cv + (v.v0 - cv) * z; v.v1 = cv + (v.v1 - cv) * z; }
        }
        self.view = v; let (st, sv) = ((v.t1 - v.t0) / r.width(), (v.v1 - v.v0) / r.height());
        let to = |t: f32, y: f32| pos2(r.left() + (t - v.t0) / st, r.bottom() - (y - v.v0) / sv); let from = |p: Pos2| (v.t0 + (p.x - r.left()) * st, v.v0 + (r.bottom() - p.y) * sv);
        let (gt, gv) = (step(v.t1 - v.t0, r.width(), 70.0), step(v.v1 - v.v0, r.height(), 40.0)); let fine = |s: f32| 10f32.powf(s.log10().floor());
        let (qt, qv) = if self.snap { (gt / 5.0, gv / 5.0) } else { (fine(st), fine(sv)) };
        let hit = |k: &[K], p: Pos2| (0..k.len()).map(|i| (i, to(k[i].t, k[i].v).distance(p))).filter(|x| x.1 < 11.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);

        // Mouse.
        if resp.is_pointer_button_down_on() || resp.clicked() { resp.request_focus(); }
        if resp.drag_started_by(PointerButton::Primary) && let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            self.drag = if p.y < r.top() { Drag::Seek } else if let Some(i) = hit(k, p) {
                if !self.sel.contains(&i) { if !shift { self.sel.clear(); } self.sel.push(i); } self.pick(&k[i].channel);
                Drag::Keys { orig: k.clone(), sel: self.sel.clone(), grab: i, from: from(p) }
            } else { Drag::Box { from: p, base: if shift { self.sel.clone() } else { vec![] } } };
        }
        let at = resp.interact_pointer_pos();
        match (&self.drag, at) {
            (Drag::Keys { orig, sel, grab, from: f }, Some(p)) => {
                let (t, y) = from(p); let g = &orig[*grab]; let (dt, dv) = (round_to(g.t + t - f.0, qt) - g.t, round_to(g.v + y - f.1, qv) - g.v);
                // Shift keeps the move horizontal or vertical.
                let d = to(t, y) - to(f.0, f.1); let (dt, dv) = if !shift { (dt, dv) } else if d.x.abs() > d.y.abs() { (dt, 0.0) } else { (0.0, dv) };
                let (n, s) = moved(orig, sel, dt, dv); if n != *k { *k = n; did.changed = true; } self.sel = s;
            }
            (Drag::Box { from: a, base }, Some(p)) => { let b = Rect::from_two_pos(*a, p); let mut s = base.clone(); for (i, k) in k.iter().enumerate() { if b.contains(to(k.t, k.v)) && !s.contains(&i) { s.push(i); } } self.sel = s; }
            (Drag::Seek, Some(p)) => did.seek = Some(from(p).0.max(0.0)), _ => {}
        }
        if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) { self.drag = Drag::None; }
        if let Some(p) = at {
            let h = hit(k, p);
            if resp.double_clicked() && p.y >= r.top() && h.is_none() {
                let (t, y) = from(p); if self.active.is_empty() { let n = free_name(k); self.pick(&n); }
                k.push(K { channel: self.active.clone(), t: round_to(t, qt).max(0.0), v: round_to(y, qv), interp: "smooth".into() }); let last = k.len() - 1; let (n, s) = tidy(std::mem::take(k), &[last]); *k = n; self.sel = s; did.changed = true;
            } else if resp.clicked() { match h {
                _ if p.y < r.top() => did.seek = Some(from(p).0.max(0.0)),
                Some(i) => { self.pick(&k[i].channel); if !shift { self.sel = vec![i]; } else if let Some(j) = self.sel.iter().position(|x| *x == i) { self.sel.remove(j); } else { self.sel.push(i); } }
                None => if !shift { self.sel.clear(); } } }
            else if resp.secondary_clicked() && let Some(i) = h && !self.sel.contains(&i) { self.sel = vec![i]; }
        }
        if resp.has_focus() {
            let on = |key, m| ui.input_mut(|i| i.consume_key(m, key));
            if (on(Key::Delete, Modifiers::NONE) | on(Key::Backspace, Modifiers::NONE) | on(Key::X, Modifiers::NONE)) && !self.sel.is_empty() { self.remove(k); did.changed = true; }
            if on(Key::A, Modifiers::COMMAND) { self.sel = (0..k.len()).collect(); } if on(Key::F, Modifiers::NONE) { self.fit(k); }
        }
        if !self.sel.is_empty() { resp.context_menu(|ui| { for (h, l) in SHAPES { if ui.button(l).clicked() { self.shape(k, h); did.changed = true; } } ui.separator(); if ui.button("Delete").clicked() { self.remove(k); did.changed = true; } }); }

        // Drawing.
        let p = ui.painter_at(full); let small = FontId::proportional(10.5); let dim = th.text_dim.c(); p.rect_filled(full, 6.0, th.background.fade(0.55));
        let lines = |a: f32, b: f32, s: f32| { let i = (a / s).ceil() as i64; (i..=((b / s).floor() as i64).min(i + 400)).map(move |i| round_to(i as f32 * s, s)) };
        for t in lines(v.t0, v.t1, gt / 5.0) { p.vline(to(t, 0.0).x, r.y_range(), Stroke::new(1.0, th.text_dim.fade(0.05))); }
        for t in lines(v.t0, v.t1, gt) { let x = to(t, 0.0).x; p.vline(x, r.y_range(), Stroke::new(1.0, th.text_dim.fade(if t == 0.0 { 0.45 } else { 0.14 }))); p.text(pos2(x, full.top() + 4.0), Align2::CENTER_TOP, format!("{}s", crate::graph::fmt_num(((t as f64) * 1e4).round() / 1e4)), small.clone(), dim); }
        for y in lines(v.v0, v.v1, gv) { let q = to(0.0, y).y; p.hline(r.x_range(), q, Stroke::new(1.0, th.text_dim.fade(if y == 0.0 { 0.45 } else { 0.14 }))); p.text(pos2(r.left() - 6.0, q), Align2::RIGHT_CENTER, crate::graph::fmt_num(((y as f64) * 1e5).round() / 1e5), small.clone(), dim); }
        let pc = ui.painter_at(r); let names = sg::key_channels(k);
        for (c, n) in names.iter().enumerate() {
            let own: Vec<K> = k.iter().filter(|k| k.channel == *n).cloned().collect(); let on = *n == self.active; let col = cols[c % cols.len()]; let w = r.width() as usize / 2;
            // Sample evenly, and exactly at each key so that steps stay sharp.
            let mut ts: Vec<f32> = (0..=w).map(|i| v.t0 + (v.t1 - v.t0) * i as f32 / w as f32).collect(); for k in own.iter().filter(|k| k.t > v.t0 && k.t < v.t1) { ts.push(k.t - st * 0.01); ts.push(k.t); } ts.sort_by(f32::total_cmp);
            pc.line(ts.into_iter().map(|t| to(t, sg::eval_keys(&own, n, t))).collect(), Stroke::new(if on { 2.2 } else { 1.2 }, col.gamma_multiply(if on { 1.0 } else { 0.55 })));
        }
        for (i, key) in k.iter().enumerate() {
            let q = to(key.t, key.v); if !r.expand(8.0).contains(q) { continue; } let s = self.sel.contains(&i); let c = names.iter().position(|n| *n == key.channel).unwrap_or(0); let near = mouse.is_some_and(|m| resp.hovered() && m.distance(q) < 11.0);
            let fill = if s { th.text.c() } else { cols[c % cols.len()] }; let line = Stroke::new(1.5, if s { cols[c % cols.len()] } else { th.background.c() }); let a = if s || near { 6.0 } else { 4.5 };
            match key.interp.as_str() { "hold" => { pc.rect(Rect::from_center_size(q, Vec2::splat(a * 1.8)), 0.0, fill, line, StrokeKind::Middle); } "linear" => { pc.add(Shape::convex_polygon(vec![q - vec2(0.0, a * 1.3), q + vec2(a * 1.3, 0.0), q + vec2(0.0, a * 1.3), q - vec2(a * 1.3, 0.0)], fill, line)); } _ => { pc.circle(q, a, fill, line); } }
        }
        if let Some(t) = play { let x = to(t, 0.0).x; if r.x_range().contains(x) { p.vline(x, full.y_range(), Stroke::new(1.5, th.accent.c())); p.rect_filled(Rect::from_center_size(pos2(x, full.top() + 3.0), vec2(9.0, 6.0)), 2.0, th.accent.c()); } }
        if let (Drag::Box { from, .. }, Some(m)) = (&self.drag, at) { pc.rect(Rect::from_two_pos(*from, m), 2.0, th.accent.fade(0.12), Stroke::new(1.0, th.accent.c()), StrokeKind::Inside); }
        if names.is_empty() { p.text(r.center(), Align2::CENTER_CENTER, "Double-click to add the first key", FontId::proportional(14.0), dim); }
        did
    }
    fn pick(&mut self, n: &str) { if self.active != n { self.active = n.into(); self.name = n.into(); } }
    /// Channel buttons above the graph.
    pub fn channels(&mut self, ui: &mut Ui, k: &mut Vec<K>, cols: &[Color32]) -> bool {
        let mut ch = false; let names = sg::key_channels(k);
        ui.horizontal_wrapped(|ui| {
            for (i, n) in names.iter().enumerate() { if ui.selectable_label(*n == self.active, RichText::new(n).color(cols[i % cols.len()])).clicked() { self.pick(n); self.sel.clear(); } }
            if ui.button("+ Channel").clicked() { let n = free_name(k); k.push(K { channel: n.clone(), t: 0.0, v: 0.0, interp: "smooth".into() }); self.pick(&n); self.sel = vec![k.len() - 1]; ch = true; }
            if names.is_empty() { return; }
            ui.separator();
            if ui.add(TextEdit::singleline(&mut self.name).desired_width(90.0)).on_hover_text("Rename this channel").lost_focus() {
                let n = crate::graph::Graph::clean_name(self.name.trim());
                if n != self.active && !n.is_empty() && !names.contains(&n) { for k in k.iter_mut().filter(|k| k.channel == self.active) { k.channel = n.clone(); } self.active = n; ch = true; } self.name = self.active.clone();
            }
            if ui.button("Delete channel").clicked() { k.retain(|k| k.channel != self.active); self.sel.clear(); ch = true; }
        }); ch
    }
    /// Exact values for the selection, below the graph.
    pub fn details(&mut self, ui: &mut Ui, k: &mut Vec<K>) -> bool {
        let mut ch = false;
        ui.horizontal(|ui| {
            ui.set_min_height(24.0); let Some(first) = self.sel.iter().min().and_then(|i| k.get(*i)).cloned() else { ui.add(Label::new(RichText::new(HINT).weak()).truncate()); return; };
            ui.label(if self.sel.len() == 1 { "1 key".into() } else { format!("{} keys", self.sel.len()) });
            let (mut t, mut v) = (first.t, first.v); let a = ui.add(DragValue::new(&mut t).prefix("time ").suffix(" s").speed(0.01).range(0.0..=1e5).max_decimals(4)).changed(); let b = ui.add(DragValue::new(&mut v).prefix("value ").speed(0.01).max_decimals(4)).changed();
            if (a || b) && v.is_finite() { let (n, s) = moved(k, &self.sel, t - first.t, v - first.v); *k = n; self.sel = s; ch = true; }
            for (h, l) in SHAPES { let all = self.sel.iter().all(|i| k.get(*i).is_some_and(|k| k.interp == h)); if ui.selectable_label(all, l).on_hover_text("How the curve leaves this key").clicked() { self.shape(k, h); ch = true; } }
            if ui.button("Delete").clicked() { self.remove(k); ch = true; }
        }); ch
    }
}
const SHAPES: [(&str, &str); 3] = [("smooth", "Smooth"), ("linear", "Linear"), ("hold", "Hold")];

impl App {
    pub fn channel_colours(&self) -> [Color32; 6] { let t = &self.theme; [t.family_signal, t.family_image, t.family_mesh, t.family_material, t.family_data, t.accent].map(|c| c.c()) }
    pub fn has_curves(&self, id: NodeId) -> bool { self.e.g.get(id).is_some_and(|n| matches!(n.ty.ty, "keyframe" | "animation")) }
    pub fn curve_editor(&mut self, ui: &mut Ui, id: NodeId) {
        let mut k = sg::parse_keys(&self.e.g.nodes[&id].text); let mut cv = std::mem::take(&mut self.curves); cv.sync(id, &k); let cols = self.channel_colours();
        let mut ch = false; ui.horizontal(|ui| { if ui.button("Fit").on_hover_text("Show every key (F)").clicked() { cv.fit(&k); } ui.checkbox(&mut cv.snap, "Snap to grid"); });
        ch |= cv.channels(ui, &mut k, &cols); cv.sync(id, &k);
        let a = ui.available_rect_before_wrap(); let r = Rect::from_min_max(a.min, pos2(a.right(), a.bottom() - 34.0)); ui.allocate_rect(r, Sense::hover());
        let play = sg::keyframe_time(&mut self.e, id, &k); let nav = self.nav(ui);
        let did = cv.canvas(ui, r, &mut k, &self.theme, &cols, play, nav); ch |= did.changed;
        if let Some(t) = did.seek && self.e.g.nodes[&id].ty.ty == "animation" { crate::ops::comp_more::animation_seek(&mut self.e, id, t); }
        else if let Some(t) = did.seek && self.e.pstr(id, "clock") == "timeline" { let sp = self.e.pnum(id, "speed"); if sp > 0.0 { let tl = &self.e.g.timeline; self.e.frame = (tl.start as f64 + (t / sp) as f64 * tl.fps).min(tl.end as f64); } }
        ch |= cv.details(ui, &mut k);
        if ch { let n = self.e.g.nodes.get_mut(&id).unwrap(); n.text = store(&n.text, &k); n.touched += 1; self.dirty = true; }
        self.curves = cv;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEYS: &str = "# channel,seconds,value,interp\n# my note\na,0,0,smooth\na,2,1,linear\na,4,0,hold\nb,1,0.5,smooth\n";
    /// The canvas driven by made-up mouse events, one frame per call.
    struct Rig { ctx: Context, c: Curves, k: Vec<K>, t: f64, changed: bool, seek: Option<f32> }
    impl Rig {
        fn new() -> Rig { let k = sg::parse_keys(KEYS); let mut c = Curves::default(); c.sync(7, &k); c.view = View { t0: 0.0, t1: 5.0, v0: -1.0, v1: 2.0 }; let mut r = Rig { ctx: Context::default(), c, k, t: 0.0, changed: false, seek: None }; r.go(vec![]); r.go(vec![]); r }
        fn go(&mut self, events: Vec<Event>) { self.nav(events, (Vec2::ZERO, 1.0)); }
        fn nav(&mut self, mut events: Vec<Event>, nav: (Vec2, f32)) {
            self.t += 0.05; let mut modifiers = Modifiers::NONE; for e in &events { if let Event::PointerButton { modifiers: m, .. } | Event::Key { modifiers: m, .. } = e { modifiers = *m; } } events.insert(0, Event::ModifiersChanged(modifiers));
            let inp = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 400.0))), time: Some(self.t), events, ..Default::default() };
            let (c, k) = (&mut self.c, &mut self.k); let (mut ch, mut seek) = (false, None); let th = Theme::default();
            let mut o = self.ctx.run_ui(inp, |ui| { let d = c.canvas(ui, Self::area(), k, &th, &[Color32::RED, Color32::GREEN], Some(1.0), nav); ch |= d.changed; seek = seek.or(d.seek); }); o.textures_delta.clear();
            self.changed |= ch; self.seek = seek.or(self.seek);
        }
        fn area() -> Rect { Rect::from_min_size(pos2(20.0, 20.0), vec2(500.0 + AXIS, 300.0 + RULER)) }
        fn at(&self, t: f32, v: f32) -> Pos2 { let w = self.c.view; pos2(20.0 + AXIS + (t - w.t0) / (w.t1 - w.t0) * 500.0, 20.0 + RULER + 300.0 - (v - w.v0) / (w.v1 - w.v0) * 300.0) }
        fn btn(&mut self, p: Pos2, pressed: bool, modifiers: Modifiers) { self.go(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers }]); }
        fn click(&mut self, p: Pos2, m: Modifiers) { self.go(vec![Event::PointerMoved(p)]); self.btn(p, true, m); self.btn(p, false, m); }
        fn drag(&mut self, a: Pos2, b: Pos2) { self.go(vec![Event::PointerMoved(a)]); self.btn(a, true, Modifiers::NONE); self.go(vec![Event::PointerMoved(a.lerp(b, 0.5))]); self.go(vec![Event::PointerMoved(b)]); self.btn(b, false, Modifiers::NONE); self.go(vec![]); }
        fn key(&mut self, key: Key) { self.go(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]); }
    }
    #[test] fn dragging_a_key_moves_only_that_key() {
        let mut r = Rig::new(); r.drag(r.at(2.0, 1.0), r.at(3.0, 1.5)); assert!(r.changed); assert_eq!((r.k[1].t, r.k[1].v), (3.0, 1.5)); assert_eq!(r.k[1].interp, "linear"); assert_eq!((r.k[0].t, r.k[2].t, r.k[3].t), (0.0, 4.0, 1.0));
    }
    #[test] fn dragging_past_a_neighbour_keeps_hold_of_the_key() {
        let mut r = Rig::new(); r.drag(r.at(2.0, 1.0), r.at(4.5, 1.0)); assert_eq!(r.k[2].t, 4.5); assert_eq!(r.k[2].interp, "linear"); assert_eq!(r.c.sel, [2]);
    }
    #[test] fn box_select_then_move_together_and_stop_at_zero() {
        let mut r = Rig::new(); r.drag(r.at(0.6, 1.4), r.at(2.4, 0.2)); assert!(!r.changed); assert_eq!(r.c.sel, [1, 3]);
        r.drag(r.at(2.0, 1.0), r.at(0.2, 1.0)); assert_eq!((r.k[1].t, r.k[3].t), (1.0, 0.0)); assert_eq!(r.k.len(), 4);
    }
    #[test] fn double_click_adds_click_selects_delete_removes() {
        let mut r = Rig::new(); let p = r.at(3.0, -0.5); r.click(p, Modifiers::NONE); r.click(p, Modifiers::NONE); assert_eq!(r.k.len(), 5); let n = r.c.sel[0]; assert_eq!((r.k[n].channel.as_str(), r.k[n].t, r.k[n].v), ("a", 3.0, -0.5));
        r.t += 2.0; r.click(r.at(1.0, 0.5), Modifiers::NONE); assert_eq!(r.c.active, "b"); assert_eq!(r.c.sel.len(), 1); r.key(Key::Delete); assert_eq!(sg::key_channels(&r.k), ["a"]);
        r.key(Key::Delete); assert_eq!(r.k.len(), 4, "nothing selected, nothing removed");
    }
    #[test] fn shift_click_adds_and_removes_from_the_selection() {
        let mut r = Rig::new(); r.click(r.at(0.0, 0.0), Modifiers::NONE); r.t += 2.0; r.click(r.at(4.0, 0.0), Modifiers::SHIFT); assert_eq!(r.c.sel, [0, 2]); r.t += 2.0; r.click(r.at(0.0, 0.0), Modifiers::SHIFT); assert_eq!(r.c.sel, [2]);
    }
    #[test] fn ruler_seeks_and_zoom_keeps_the_point_under_the_mouse() {
        let mut r = Rig::new(); let p = pos2(r.at(2.5, 0.0).x, 28.0); r.click(p, Modifiers::NONE); assert!((r.seek.unwrap() - 2.5).abs() < 0.01); assert!(!r.changed);
        let m = r.at(2.0, 1.0); r.nav(vec![Event::PointerMoved(m)], (Vec2::ZERO, 1.0)); r.nav(vec![], (Vec2::ZERO, 2.0)); assert!(r.at(2.0, 1.0).distance(m) < 0.1); assert!((r.c.view.t1 - r.c.view.t0 - 2.5).abs() < 0.01);
    }
    #[test] fn text_keeps_comments_and_channel_order() {
        let k = sg::parse_keys(KEYS); assert_eq!(store(KEYS, &k), KEYS); let (m, _) = moved(&k, &[0], 1.5, 0.0); let s = store(KEYS, &m); assert!(s.contains("# my note")); assert_eq!(sg::parse_keys(&s), m); assert_eq!(sg::key_channels(&sg::parse_keys(&s)), ["a", "b"]);
    }
}
