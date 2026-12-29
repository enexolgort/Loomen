//! Viewers: what a node shows inside itself, in the viewer window, and in output windows.
use super::*;
use crate::ops::comp;
fn fit(r: Rect, w: f32, h: f32) -> Rect { let k = (r.width() / w).min(r.height() / h); Rect::from_center_size(r.center(), vec2(w, h) * k) }
const FULL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };
impl App {
    pub fn node_view(&mut self, ui: &mut Ui, p: &Painter, r: Rect, id: NodeId) {
        let p = p.with_clip_rect(r.intersect(p.clip_rect())); let o = self.e.output(id, 0);
        // Controls work right on the node; its title still moves it.
        if comp::is_panel(&self.e, id) { self.panel(ui, &p, r, id, true); return; }
        match o {
            Out::Image(t) => { let k = self.tid(id as u64, &t); p.image(k, fit(r, t.w as f32, t.h as f32), FULL, Color32::WHITE); }
            Out::Signal(s) => self.plot(&p, r, &s, r.height() > 60.0),
            Out::Data(d) => self.table(&p, r, &d),
            Out::Mesh(_) | Out::Material(_) | Out::Points(_) => self.preview(&p, r, id, 256),
            Out::None => { if comp::draws(self.e.g.nodes[&id].ty.ty) { self.preview(&p, r, id, 256); } else if self.e.g.nodes[&id].is_comp() { let nd = &self.e.g.nodes[&id]; let t = if matches!(nd.ty.ty, "container" | "replicator") { format!("{} inside", nd.children.len()) } else { nd.ty.label.clone() }; p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional((r.height() * 0.2).clamp(8.0, 14.0)), self.theme.text_dim.c()); } }
        }
    }
    pub fn plot(&self, p: &Painter, r: Rect, s: &Signal, names: bool) {
        if s.ch.is_empty() { return; }
        let cols = self.channel_colours();
        let (mut lo, mut hi) = s.ch.iter().take(64).flat_map(|c| c.v.iter()).filter(|v| v.is_finite()).fold((0f32, 0f32), |a, v| (a.0.min(*v), a.1.max(*v))); if hi - lo < 1e-6 { hi = 1.0; lo = lo.min(0.0); } let m = (hi - lo) * 0.08; let y = |v: f32| r.bottom() - (v - lo + m) / (hi - lo + 2.0 * m) * r.height();
        p.hline(r.x_range(), y(0.0), Stroke::new(1.0, self.theme.text_dim.fade(0.4)));
        let n = s.len();
        if n == 1 { let k = s.ch.len().min(64); let w = r.width() / k as f32; for (i, c) in s.ch.iter().take(k).enumerate() { let v = c.v[0]; let b = Rect::from_two_pos(pos2(r.left() + w * i as f32 + 2.0, y(0.0)), pos2(r.left() + w * (i as f32 + 1.0) - 2.0, y(v))); p.rect_filled(b, 2.0, cols[i % 6].gamma_multiply(0.75)); if names && k <= 6 { p.text(pos2(b.center().x, r.top() + 2.0), Align2::CENTER_TOP, format!("{}\n{v:.2}", c.name), FontId::proportional(9.5), self.theme.text.c()); } } return; }
        let px = (r.width() as usize).clamp(8, 1200);
        for (i, c) in s.ch.iter().take(32).enumerate() { let mut pts = vec![]; if n > px * 2 { for x in 0..px { let (a, b) = (x * n / px, ((x + 1) * n / px).max(x * n / px + 1)); let (l, h) = c.v[a..b.min(n)].iter().fold((f32::MAX, f32::MIN), |q, v| (q.0.min(*v), q.1.max(*v))); let xx = r.left() + x as f32 / px as f32 * r.width(); pts.push(pos2(xx, y(l))); pts.push(pos2(xx, y(h))); } } else { for (k, v) in c.v.iter().enumerate() { pts.push(pos2(r.left() + k as f32 / (n - 1) as f32 * r.width(), y(*v))); } } p.line(pts, Stroke::new(1.4, cols[i % 6])); if names && i < 5 { p.text(r.left_top() + vec2(3.0, 2.0 + 11.0 * i as f32), Align2::LEFT_TOP, &c.name, FontId::proportional(9.5), cols[i % 6]); } }
    }
    fn table(&self, p: &Painter, r: Rect, d: &Table) {
        let f = FontId::monospace((r.height() / 9.0).clamp(6.0, 12.0)); let lh = f.size * 1.3; let rows = (r.height() / lh) as usize + 1; let c = self.theme.text.c();
        if d.is_text { for (i, l) in d.text.lines().take(rows).enumerate() { p.text(r.min + vec2(4.0, 2.0 + lh * i as f32), Align2::LEFT_TOP, l.chars().take(160).collect::<String>(), f.clone(), c); } return; }
        let n = d.cols().clamp(1, 8); let w = r.width() / n as f32; for (i, row) in d.rows.iter().take(rows).enumerate() { for (k, x) in row.iter().take(n).enumerate() { let b = Rect::from_min_size(r.min + vec2(w * k as f32, lh * i as f32), vec2(w, lh)); p.with_clip_rect(b.intersect(p.clip_rect())).text(b.min + vec2(4.0, 2.0), Align2::LEFT_TOP, x, f.clone(), c); p.rect_stroke(b, 0.0, Stroke::new(0.5, self.theme.text_dim.fade(0.25)), StrokeKind::Inside); } }
    }
    /// Render a mesh, geometry or material into an image and paint it.
    fn preview(&mut self, p: &Painter, r: Rect, id: NodeId, res: u32) {
        let asp = (r.width() / r.height().max(1.0)).clamp(0.2, 5.0); let (w, h) = (res, (res as f32 / asp) as u32); let o = self.orbits.entry(id).or_default(); let (yaw, pitch, zoom) = (o.yaw, o.pitch, o.zoom);
        let live = self.e.g.nodes[&id].is_comp(); let out = self.e.output(id, 0); let seen = comp::framing(&mut self.e, id, &out); let key = crate::gpu::hash((self.e.version(id, 0), yaw.to_bits(), pitch.to_bits(), zoom.to_bits(), w, h, if live { self.e.tick } else { 0 }, seen));
        if self.previews.get(&id).is_none_or(|x| x.0 != key) {
            let scene = if let Out::Material(m) = out { Some(comp::material_scene(m, asp)) } else {
                let mut s = comp::preview_scene(&mut self.e, id, crate::render::orbit(yaw, pitch, 5.0, glam::Vec3::ZERO, asp)); if let Some(s) = &mut s { let (c, d) = comp::fit_view(&s.objs, yaw, pitch, asp); s.cam = crate::render::orbit(yaw, pitch, d / zoom, c, asp); } s };
            if let Some(s) = scene { let t = match self.previews.remove(&id) { Some((_, t)) if (t.w, t.h) == (w, h) => t, _ => Arc::new(self.e.gpu.texture(w, h, wgpu::TextureFormat::Rgba16Float)) }; if let Some(mut rr) = self.e.render.take() { let _ = rr.draw(&mut self.e.gpu, &s, &t, true); self.e.render = Some(rr); } self.previews.insert(id, (key, t)); }
        }
        if let Some((_, t)) = self.previews.get(&id).cloned() { let k = self.tid(id as u64 | 1 << 40, &t); p.image(k, r, FULL, Color32::WHITE); }
    }
    pub fn big_view(&mut self, ui: &mut Ui, r: Rect, id: Option<NodeId>, bare: bool) {
        let Some(id) = id else { if bare { ui.painter().text(r.center(), Align2::CENTER_CENTER, "Turn on an image's display flag to see it here. F1 returns to the editor.", FontId::proportional(18.0), self.theme.text_dim.c()); } return };
        let p = ui.painter_at(r);
        if comp::is_panel(&self.e, id) { if bare { p.rect_filled(r, 0.0, Color32::BLACK); } self.panel(ui, &p, r, id, true); return; }
        match self.e.output(id, 0) {
            Out::Image(t) => { if bare { p.rect_filled(r, 0.0, Color32::BLACK); } let q = fit(r, t.w as f32, t.h as f32); let k = self.tid(id as u64, &t); p.image(k, q, FULL, Color32::WHITE); if !bare && let Some(m) = ui.input(|i| i.pointer.hover_pos()).filter(|m| q.contains(*m)) { let u = (m - q.min) / q.size(); p.text(r.left_bottom() + vec2(4.0, -4.0), Align2::LEFT_BOTTOM, format!("{} x {}   u {:.3}  v {:.3}", t.w, t.h, u.x, 1.0 - u.y), FontId::monospace(11.0), self.theme.text.c()); } }
            Out::Signal(s) => self.plot(&p, r, &s, true),
            Out::Data(d) => { ui.scope_builder(UiBuilder::new().max_rect(r), |ui| ScrollArea::both().auto_shrink(false).show(ui, |ui| { if d.is_text { ui.monospace(&d.text); } else { Grid::new("tbl").striped(true).show(ui, |ui| for row in d.rows.iter().take(500) { for c in row { ui.monospace(c); } ui.end_row(); }); } })); }
            Out::Mesh(_) | Out::Material(_) | Out::Points(_) => self.orbit_view(ui, &p, r, id),
            Out::None => if comp::draws(self.e.g.nodes[&id].ty.ty) { self.orbit_view(ui, &p, r, id) },
        }
    }
    fn orbit_view(&mut self, ui: &mut Ui, p: &Painter, r: Rect, id: NodeId) {
        let g = ui.interact(r, Id::new(("orb", id)), Sense::drag()); let (sc, zm) = if g.hovered() { self.nav(ui) } else { (Vec2::ZERO, 1.0) }; let o = self.orbits.entry(id).or_default(); if g.dragged() { o.yaw -= g.drag_delta().x * 0.01; o.pitch = (o.pitch + g.drag_delta().y * 0.01).clamp(-1.55, 1.55); } if g.hovered() { o.zoom = (o.zoom * zm).clamp(0.05, 20.0); o.yaw -= sc.x * 0.006; o.pitch = (o.pitch + sc.y * 0.006).clamp(-1.55, 1.55); }
        self.preview(p, r, id, (r.width() * ui.ctx().pixels_per_point()).clamp(64.0, 2048.0) as u32);
    }
    /// Draw a panel component scaled into `r`. When `live`, its controls react to the mouse.
    pub fn panel(&mut self, ui: &mut Ui, p: &Painter, r: Rect, id: NodeId, live: bool) {
        let items = comp::panel_layout(&mut self.e, id); if items.is_empty() { return; }
        let b = items.iter().fold(Rect::NOTHING, |b, i| b.union(Rect::from_min_size(pos2(i.rect[0], i.rect[1]), vec2(i.rect[2], i.rect[3])))); let f = fit(r, b.width().max(1.0), b.height().max(1.0)); let k = f.width() / b.width().max(1.0);
        let col = |c: [f32; 4]| Color32::from_rgba_unmultiplied((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (c[3] * 255.0) as u8);
        for (n, i) in items.iter().enumerate() {
            let q = Rect::from_min_size(f.min + (vec2(i.rect[0], i.rect[1]) - b.min.to_vec2()) * k, vec2(i.rect[2], i.rect[3]) * k); let (bg, fg, rad) = (col(i.bg), col(i.fg), i.radius * k); let mut v = i.value; let c = q.center(); let font = FontId::proportional((i.font * k).max(1.0));
            if !matches!(i.more, crate::ops::comp_more::widgets::More::No) || i.kind == "operator_viewer" { self.widget(ui, p, q, i, Id::new(("pw", id, i.id, n)), &widgets::Look { bg, fg, rad, font: i.font, k, live }); continue; }
            if live && !matches!(i.kind, "panel" | "label" | "field") {
                let s = ui.interact(q, Id::new(("pi", id, i.id, n)), Sense::click_and_drag()); let down = s.is_pointer_button_down_on();
                if let Some(m) = s.interact_pointer_pos().filter(|_| down) { let u = ((m - q.min) / q.size()).clamp(Vec2::ZERO, Vec2::splat(1.0)); match i.kind { "slider" => v[0] = if i.vertical { 1.0 - u.y } else { u.x }, "xypad" => { v[0] = u.x; v[1] = 1.0 - u.y; } "knob" => v[0] = (v[0] - s.drag_delta().y / 150.0 + s.drag_delta().x / 150.0).clamp(0.0, 1.0), _ => {} } }
                if i.kind == "button" && i.toggle { if s.clicked() { v[2] = if v[2] > 0.5 { 0.0 } else { 1.0 }; } } else { v[2] = down as u8 as f32; }
                if v != i.value { self.e.rt.entry(i.id).or_default().panel = v; }
            }
            let line = Stroke::new(1.0, fg.gamma_multiply(0.35));
            match i.kind {
                "panel" => { p.rect_filled(q, rad, bg); if let Some(t) = &i.image { let t = t.clone(); let h = self.tid(i.id as u64 | 1 << 41, &t); p.image(h, q, FULL, Color32::WHITE); } }
                "button" => { let on = v[2] > 0.5; p.rect(q, rad, if on { fg } else { bg }, line, StrokeKind::Inside); p.text(c, Align2::CENTER_CENTER, &i.label, font, if on { bg.to_opaque() } else { fg }); }
                "slider" => { p.rect(q, rad, bg, line, StrokeKind::Inside); let g = if i.vertical { Rect::from_min_max(pos2(q.left(), q.bottom() - q.height() * v[0]), q.max) } else { Rect::from_min_max(q.min, pos2(q.left() + q.width() * v[0], q.bottom())) }; p.rect_filled(g, rad, fg.gamma_multiply(0.45)); p.text(c, Align2::CENTER_CENTER, format!("{}  {}", i.label, i.text), font, fg); }
                "knob" => { let rr = q.width().min(q.height()) * 0.36; let o = c - vec2(0.0, i.font * k * 0.5); let at = |t: f32| { let a = (0.75 + t * 1.5) * std::f32::consts::PI; o + vec2(a.cos(), a.sin()) * rr }; p.circle_filled(o, rr * 0.8, bg); p.line((0..=40).map(|x| at(x as f32 / 40.0)).collect(), Stroke::new(3.0 * k, fg.gamma_multiply(0.25))); p.line((0..=40).map(|x| at(x as f32 / 40.0 * v[0])).collect(), Stroke::new(3.0 * k, fg)); p.line_segment([o, o + (at(v[0]) - o) * 0.7], Stroke::new(2.0 * k, fg)); p.text(pos2(c.x, q.bottom()), Align2::CENTER_BOTTOM, format!("{}  {}", i.label, i.text), font, fg); }
                "xypad" => { p.rect(q, rad, bg, line, StrokeKind::Inside); let m = pos2(q.left() + v[0] * q.width(), q.bottom() - v[1] * q.height()); let pc = p.with_clip_rect(q.intersect(p.clip_rect())); pc.hline(q.x_range(), m.y, line); pc.vline(m.x, q.y_range(), line); pc.circle_filled(m, 7.0 * k, fg); p.text(q.left_top() + vec2(6.0, 4.0) * k, Align2::LEFT_TOP, &i.label, font, fg); }
                "field" if live => { let nd = self.e.g.nodes.get_mut(&i.id).unwrap(); if ui.put(q, TextEdit::singleline(&mut nd.text).font(font).text_color(fg)).changed() { nd.touched += 1; self.dirty = true; } }
                "field" => { p.rect(q, rad, bg, line, StrokeKind::Inside); p.text(q.left_center() + vec2(6.0 * k, 0.0), Align2::LEFT_CENTER, &i.text, font, fg); }
                _ => { p.rect_filled(q, rad, bg); p.text(c, Align2::CENTER_CENTER, if i.text.is_empty() { &i.label } else { &i.text }, font, fg); }
            }
        }
    }
    /// Separate OS windows asked for by window components.
    pub fn outputs(&mut self, ctx: &Context) {
        let ws: Vec<NodeId> = self.e.g.nodes.values().filter(|n| n.ty.ty == "window").map(|n| n.id).collect();
        for w in ws {
            if self.e.pnum(w, "open") == 0.0 { continue; }
            let base = self.e.g.nodes[&w].parent; let path = self.e.pstr(w, "op"); let target = self.e.g.resolve(base, &path);
            let vb = ViewportBuilder::default().with_title(self.e.pstr(w, "title")).with_app_id("loomen-output").with_inner_size([self.e.pnum(w, "width").max(64.0), self.e.pnum(w, "height").max(64.0)]).with_decorations(self.e.pnum(w, "borderless") == 0.0).with_fullscreen(self.e.pnum(w, "fullscreen") != 0.0);
            ctx.show_viewport_immediate(ViewportId::from_hash_of(("out", w)), vb, |ui, _| {
                let r = ui.max_rect(); ui.painter().rect_filled(r, 0.0, Color32::BLACK); self.big_view(ui, r, target, true);
                if ui.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) { self.e.g.nodes.get_mut(&w).unwrap().set("open", Value::Num(0.0)); self.dirty = true; }
                self.e.gpu.flush(); // this window is drawn as soon as we return
            });
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    /// The whole editor, driven by made-up mouse events.
    pub struct Rig { pub app: App, pub ctx: Context, t: f64, /** What the last frame drew. */ drawn: Vec<epaint::ClippedShape> }
    impl Rig {
        pub fn new(script: &str) -> Rig {
            let mut e = Engine::new(crate::gpu::Gpu::headless().unwrap()); e.offline = true; e.run(ROOT, script).unwrap();
            let rend = Arc::new(egui::mutex::RwLock::new(egui_wgpu::Renderer::new(&e.gpu.device, wgpu::TextureFormat::Rgba8Unorm, Default::default())));
            let mut r = Rig { app: App::new(e, rend, "test".into(), false), ctx: Context::default(), t: 0.0, drawn: vec![] }; for _ in 0..4 { r.go(vec![]); } r
        }
        pub fn go(&mut self, events: Vec<Event>) {
            self.t += 0.05; let inp = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))), time: Some(self.t), events, ..Default::default() };
            let app = &mut self.app; let mut o = self.ctx.run_ui(inp, |ui| app.frame(ui, Some(1.0 / 60.0))); o.textures_delta.clear(); self.drawn = o.shapes; self.app.e.gpu.flush();
        }
        /// Where a text stands on the screen; the last one drawn if there are several.
        pub fn find(&self, t: &str) -> Option<Rect> { self.drawn.iter().rev().find_map(|s| match &s.shape { Shape::Text(x) if x.galley.text() == t => Some(x.visual_bounding_rect()), _ => None }) }
        pub fn click(&mut self, p: Pos2) { self.go(vec![Event::PointerMoved(p)]); self.btn(p, true); self.btn(p, false); self.go(vec![]); }
        pub fn id(&self, path: &str) -> NodeId { self.app.e.g.resolve(ROOT, path).unwrap() }
        fn rect(&self, panel: &str, item: &str, n: usize) -> Rect { self.ctx.read_response(Id::new(("pi", self.id(panel), self.id(item), n))).expect("the control is not on screen").rect }
        pub fn btn(&mut self, p: Pos2, pressed: bool) { self.go(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]); }
        fn held(&mut self, p: Pos2, m: Modifiers) { self.go(vec![Event::ModifiersChanged(m), Event::PointerMoved(p)]); }
        pub fn drag(&mut self, a: Pos2, b: Pos2) { self.go(vec![Event::PointerMoved(a)]); self.btn(a, true); for i in 1..=4 { self.go(vec![Event::PointerMoved(a.lerp(b, i as f32 / 4.0))]); } self.btn(b, false); self.go(vec![]); }
        fn val(&mut self, path: &str) -> f32 { let id = self.id(path); let Out::Signal(s) = self.app.e.output(id, 0) else { panic!("{path} has no signal") }; s.val("value").unwrap() }
        fn pos(&self, path: &str) -> [f32; 2] { self.app.e.g.nodes[&self.id(path)].pos }
    }
    const SCRIPT: &str = "r = op('/')\nc = r.create('panel', 'controls', x=0, y=0, layout='column')\nc.create('slider', 'a', y=0)\nc.create('knob', 'k', y=100)\nc.create('button', 'b', y=200, mode='toggle')\nr.create('knob', 'solo', x=300, y=0)\nr.create('slider', 'bar', x=300, y=200)\n";
    #[test] fn controls_work_on_the_node_without_moving_it() {
        let mut r = Rig::new(SCRIPT); let q = r.rect("controls", "controls/a", 1); r.drag(q.left_center() + vec2(3.0, 0.0), q.lerp_inside(vec2(0.75, 0.5))); assert!((r.val("controls/a") - 0.75).abs() < 0.03, "{}", r.val("controls/a"));
        let q = r.rect("controls", "controls/b", 3); r.btn(q.center(), true); r.btn(q.center(), false); r.go(vec![]); assert_eq!(r.val("controls/b"), 1.0);
        let q = r.rect("solo", "solo", 0); r.drag(q.center(), q.center() - vec2(0.0, 75.0)); assert!((r.val("solo") - 0.5).abs() < 0.05, "{}", r.val("solo"));
        let q = r.rect("bar", "bar", 0); r.drag(q.left_center() + vec2(2.0, 0.0), q.center()); assert!((r.val("bar") - 0.5).abs() < 0.03);
        assert_eq!((r.pos("controls"), r.pos("solo"), r.pos("bar")), ([0.0, 0.0], [300.0, 0.0], [300.0, 200.0]));
    }
    #[test] fn examples_open_without_errors() {
        for (_, kit, of) in EXAMPLES { for (n, x) in *of {
            let (g, warn) = Graph::load(x).unwrap(); assert!(warn.is_empty(), "{n}: {warn:?}"); assert_eq!(g.kit, *kit, "{n}");
            let mut r = Rig::new(""); r.app.ask(Pending::Example(x)); assert!(r.app.path.is_none() && !r.app.unsaved()); assert_eq!(r.app.cur != ROOT, *kit == Kit::Grid, "{n} opens in the wrong place"); for _ in 0..20 { r.go(vec![]); }
            let e = &r.app.e; /* Cameras are saved off, and what only passes their picture on has nothing to show then. */ let off = e.g.nodes.values().any(|k| k.ty.ty == "camera_in"); for (i, k) in &e.g.nodes { assert!(e.error(*i).is_none_or(|x| k.ty.ty == "camera_in" && x.starts_with("camera is off") || off && x == "input has no result yet"), "{n}: {}: {:?}", k.name, e.error(*i)); }
            assert!(e.g.nodes.values().any(|k| k.ty.ty == "annotation"), "{n} explains nothing"); assert!(e.g.nodes.values().filter(|k| k.ty.ty == "loomengrid").count() == (*kit != Kit::Designer) as usize, "{n}");
        } }
    }
    #[test] fn a_new_grid_is_ready_to_play() {
        let key = |k: Key, on: bool| Event::Key { key: k, physical_key: None, pressed: on, repeat: false, modifiers: Modifiers::NONE };
        let mut r = Rig::new(""); r.app.choosing = true; r.go(vec![]); r.go(vec![key(Key::Escape, true), key(Key::Escape, false)]); assert!(!r.app.choosing);
        r.app.ask(Pending::New(Kit::Grid)); r.go(vec![]); let g = r.id("loomengrid1"); assert_eq!((r.app.cur, r.app.e.g.kit), (g, Kit::Grid)); assert!(r.app.e.g.nodes[&g].children.len() > 5);
        // U would leave the component, but here it is a note.
        r.go(vec![key(Key::U, true)]); r.go(vec![]); assert_eq!(r.app.cur, g); assert_eq!(r.app.e.input.playing, Some(g)); assert!(r.app.e.rt[&g].info.contains("1 of 1"), "{}", r.app.e.rt[&g].info);
        r.go(vec![key(Key::U, false)]); r.app.e.g.nodes.get_mut(&g).unwrap().set("keys", Value::Num(0.0)); r.go(vec![key(Key::U, true)]); assert_eq!(r.app.cur, ROOT);
        r.app.dirty = false; r.app.go(Pending::New(Kit::Designer)); assert_eq!((r.app.cur, r.app.e.g.nodes.len(), r.app.e.g.kit), (ROOT, 1, Kit::Designer));
    }
    #[test] fn a_double_click_opens_a_window() {
        let mut r = Rig::new("r = op('/')\nr.create('blur', 'a', x=0, y=0)\nr.create('text', 't', x=200, y=0)\nr.create('container', 'b', x=400, y=0)\n"); let (a, t, b) = (r.id("a"), r.id("t"), r.id("b"));
        fn twice(r: &mut Rig, id: NodeId) { let q = r.ctx.read_response(Id::new(("n", id))).unwrap().rect; let p = q.left_top() + vec2(20.0, 8.0); r.go(vec![Event::PointerMoved(p)]); for _ in 0..2 { r.btn(p, true); r.btn(p, false); } r.go(vec![]); }
        twice(&mut r, a); assert_eq!(r.app.peeks.iter().map(|p| p.id).collect::<Vec<_>>(), [a]); let c = r.ctx.clone(); r.app.peek(&c, a); r.app.peek(&c, t); assert_eq!(r.app.peeks.len(), 2, "one window for each operator");
        r.app.open_op(&c, t); assert_eq!(r.app.text_node, Some(t)); r.app.e.g.delete(a); r.go(vec![]); r.go(vec![]); assert!(r.app.peeks.iter().all(|p| p.id == t)); r.app.open_op(&c, b); assert_eq!(r.app.cur, b);
    }
    #[test] fn the_film_window_offers_what_is_on_show() {
        let mut r = Rig::new("r = op('/')\nr.create('noise_image', 'a')\nr.create('noise_image', 'z', display=1)\n"); r.app.ask_film(); for _ in 0..3 { r.go(vec![]); } let z = r.id("z"); assert_eq!(r.app.film.as_ref().unwrap().op, Some(z)); r.app.e.g.delete(z); r.go(vec![]); let a = r.id("a"); assert_eq!(r.app.film.as_ref().unwrap().op, Some(a));
        r.go(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]); r.go(vec![]); assert!(r.app.film.is_none() && r.app.filmed.is_some());
    }
    #[test] fn snapping_to_the_grid() {
        let mut r = Rig::new("r = op('/')\nr.create('blur', 'a', x=3, y=7)\nr.create('blur', 'b', x=214, y=31)\n");
        // Grab the title of a node and pull it, with Ctrl held or not.
        fn pull(r: &mut Rig, n: &str, by: Vec2, ctrl: bool) { let id = r.id(n); let q = r.ctx.read_response(Id::new(("n", id))).unwrap().rect; let a = q.left_top() + vec2(20.0, 8.0); let m = if ctrl { Modifiers::COMMAND | Modifiers::CTRL } else { Modifiers::NONE };
            r.go(vec![Event::PointerMoved(a)]); r.btn(a, true); for i in 1..=8 { r.held(a + by * i as f32 / 8.0, m); } r.held(a + by, m); r.btn(a + by, false); r.go(vec![Event::ModifiersChanged(Modifiers::NONE)]); }
        let on = |p: [f32; 2]| p.iter().all(|v| (v / 20.0).fract().abs() < 1e-4); let start = r.pos("a");
        pull(&mut r, "a", vec2(33.0, 21.0), false); let free = r.pos("a"); assert!(!on(free) && free != start, "{free:?}");
        r.go(vec![Event::ModifiersChanged(Modifiers::SHIFT), Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::SHIFT }]); r.go(vec![Event::ModifiersChanged(Modifiers::NONE)]); assert!(r.app.snap && r.app.creator.is_none());
        pull(&mut r, "a", vec2(50.0, 40.0), false); assert!(on(r.pos("a")) && r.pos("a") != start, "{:?}", r.pos("a"));
        pull(&mut r, "a", vec2(33.0, 27.0), true); assert!(!on(r.pos("a")), "Ctrl lets go of the grid: {:?}", r.pos("a"));
        // Several nodes keep their places relative to each other.
        let (a, b) = (r.pos("a"), r.pos("b")); r.app.sel = vec![r.id("a"), r.id("b")]; pull(&mut r, "a", vec2(60.0, 30.0), false); let (c, d) = (r.pos("a"), r.pos("b")); assert!(on(c)); for k in 0..2 { assert!((b[k] - a[k] - d[k] + c[k]).abs() < 1e-3); }
    }
    #[test] fn controls_work_in_full_screen() {
        let mut r = Rig::new("r = op('/')\nr.create('noise_image', 'back')\nc = r.create('panel', 'play', x=0, y=200, w=1280, h=720, image='/back', radius=0)\nc.create('slider', 'note', min=90, max=900, value=447)\nl = r.create('lfo', 'follow', x=300, y=0)\nl.par.freq.expr = \"op('/play/note')['value']\"\nc.display = 1"); r.app.perform = true; for _ in 0..4 { r.go(vec![]); }
        let q = r.rect("play", "play/note", 1); r.drag(q.left_center() + vec2(3.0, 0.0), q.lerp_inside(vec2(0.75, 0.5))); let v = r.val("play/note"); assert!((v - 697.5).abs() < 15.0, "{v}");
        let id = r.id("follow"); let hz = r.app.e.pnum(id, "freq"); assert!((hz - v).abs() < 0.01, "{hz}");
    }
    #[test] fn controls_work_in_the_viewer() {
        for (p, w, n) in [("controls", "controls/k", 2), ("solo", "solo", 0)] {
            let mut r = Rig::new(SCRIPT); let i = r.id(p); r.app.peeks = vec![apart::Peek::new(i)]; for i in r.app.e.g.nodes.values_mut() { i.viewer = false; } for _ in 0..4 { r.go(vec![]); }
            let q = r.rect(p, w, n); r.drag(q.center(), q.center() - vec2(0.0, 60.0)); assert!((r.val(w) - 0.4).abs() < 0.05, "{w} {}", r.val(w));
        }
    }
}
