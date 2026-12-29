//! Operators in windows of their own, next to the main one.
use super::*;

/// A viewer in its own window. The size is the one it opened with; after that the window belongs to the desktop.
pub struct Peek { pub id: NodeId, size: Option<Vec2> }
impl Peek { pub fn new(id: NodeId) -> Peek { Peek { id, size: None } } }
pub(super) fn door(what: &str, id: NodeId) -> ViewportId { ViewportId::from_hash_of(("apart", what, id)) }
/// A size for a picture of `w` by `h`: its own shape, on any screen.
fn shape(w: f32, h: f32) -> Vec2 { let k = (900.0 / w.max(1.0)).min(680.0 / h.max(1.0)); (vec2(w, h) * k).max(vec2(280.0, 200.0)).round() }

impl App {
    /// What a double-click does: components open inside, everything else in a window.
    pub fn open_op(&mut self, ctx: &Context, id: NodeId) { if self.e.g.nodes[&id].is_comp() { self.enter(id); } else if self.text_target(id) { self.edit_text(ctx, id); } else { self.peek(ctx, id); } }
    pub fn edit_text(&mut self, ctx: &Context, id: NodeId) { if self.text_node.is_some() { ctx.send_viewport_cmd_to(door("text", 0), ViewportCommand::Focus); } self.text_node = Some(id); }
    pub fn peek(&mut self, ctx: &Context, id: NodeId) { if self.peeks.iter().any(|p| p.id == id) { ctx.send_viewport_cmd_to(door("view", id), ViewportCommand::Focus); } else { self.peeks.push(Peek::new(id)); } }

    /// Runs `inside` in a window of its own, or in one within the app where the system knows only one window. Returns whether it stays open.
    fn apart(&mut self, ctx: &Context, at: ViewportId, title: String, size: Vec2, text: bool, inside: impl FnOnce(&mut App, &mut Ui, &mut bool)) -> bool {
        let mut open = true;
        if ctx.embed_viewports() {
            self.window(&title).id(Id::new(at)).title_bar(false).default_size(size.min(ctx.content_rect().size() * 0.86)).min_size([280.0, 200.0]).default_pos([64.0, 52.0]).resizable(true).show(ctx, |ui| {
                self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.horizontal(|ui| { ui.strong(&title); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Close").clicked() { open = false; }); }); inside(self, ui, &mut open);
            });
            return open;
        }
        let b = ViewportBuilder::default().with_title(title).with_app_id("loomen-operator").with_inner_size(size).with_min_inner_size([280.0, 200.0]); let mut inside = Some(inside);
        ctx.show_viewport_immediate(at, b, |ui, _| {
            let Some(inside) = inside.take() else { return }; let c = ui.ctx().clone(); let full = ui.max_rect();
            // Glass here has this window behind it, not the main one.
            let back = std::mem::replace(&mut self.back, Backdrop { tex: None, screen: full }); theme::backdrop(ui.painter(), full, &self.theme, self.e.abs_time);
            let told = self.pinch.as_ref().and_then(|p| p.fingers()); c.input(|i| for e in &i.events { if let Event::MouseWheel { unit, .. } = e { self.scroll.read(told, *unit == MouseWheelUnit::Point, i.time); } });
            self.apart_keys(&c, text, &mut open);
            CentralPanel::default().frame(Frame::NONE.inner_margin(if text { 10 } else { 0 })).show(ui, |ui| inside(self, ui, &mut open));
            self.e.gpu.flush(); // this window is drawn as soon as we return
            self.back = back; self.busy |= c.input(|i| i.pointer.any_down()) || c.text_edit_focused(); if c.input(|i| i.viewport().close_requested()) { open = false; }
        });
        open
    }
    /// The shortcuts of the main window that make sense here too.
    fn apart_keys(&mut self, c: &Context, text: bool, open: &mut bool) {
        let k = |m: Modifiers, key: Key| c.input_mut(|i| i.consume_key(m, key)); let (ctrl, cs) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
        if code::focused(c) && c.input(|i| i.modifiers.alt) { return; }
        if k(cs, Key::S) { self.save(true); } if k(ctrl, Key::S) { self.save(false); } if k(ctrl, Key::W) || !text && k(Modifiers::NONE, Key::Escape) { *open = false; }
        if code::focused(c) || c.text_edit_focused() { return; } if k(ctrl, Key::Space) { self.e.playing = !self.e.playing; } if k(cs, Key::Z) || k(ctrl, Key::Y) { self.travel(false); } if k(ctrl, Key::Z) { self.travel(true); }
    }
    pub fn apart_windows(&mut self, ctx: &Context) {
        self.busy = false;
        if let Some(id) = self.text_node {
            let n = &self.e.g.nodes[&id]; let title = format!("{}  ·  {}", n.name, n.ty.label); let extra = !n.ty.text.is_empty() || self.has_curves(id);
            let open = self.apart(ctx, door("text", 0), title, vec2(940.0, 680.0), true, |a, ui, _| {
                if extra { ui.horizontal(|ui| { if a.has_curves(id) { let l = if a.curves.text { "Curves" } else { "Text" }; if ui.button(l).clicked() { a.curves.text = !a.curves.text; } } let n = a.e.g.nodes.get_mut(&id).unwrap(); if !n.ty.text.is_empty() && ui.button("Template").on_hover_text("Replace with the starter template").clicked() { n.text = n.ty.text.to_string(); n.touched += 1; a.dirty = true; } }); }
                if a.has_curves(id) && !a.curves.text { a.curve_editor(ui, id); } else { a.code_editor(ui, id); }
            });
            if !open { self.text_node = None; }
        }
        for mut p in std::mem::take(&mut self.peeks) {
            if self.e.g.get(p.id).is_none() { continue; }
            let size = *p.size.get_or_insert_with(|| match self.e.output(p.id, 0) { Out::Image(t) => shape(t.w as f32, t.h as f32), _ => vec2(720.0, 480.0) });
            if self.apart(ctx, door("view", p.id), self.e.g.path(p.id), size, false, |a, ui, _| { let r = ui.available_rect_before_wrap(); ui.allocate_rect(r, Sense::hover()); a.big_view(ui, r, Some(p.id), false); }) { self.peeks.push(p); }
        }
    }
}
#[cfg(test)] #[test] fn windows_have_the_shape_of_the_picture() { assert_eq!(shape(1920.0, 1080.0), vec2(900.0, 506.0)); assert_eq!(shape(1080.0, 1920.0), vec2(383.0, 680.0)); assert_eq!(shape(1.0, 900.0), vec2(280.0, 680.0)); }
