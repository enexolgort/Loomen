//! The node graph: pan, zoom, nodes, wires, selection and the operator picker.
use super::{theme, *};

const HEAD: f32 = 20.0;
/// Nodes snap to this. Every second line shows as the usual dots.
pub const GRID: f32 = 20.0;
fn snapped(v: f32) -> f32 { (v / GRID).round() * GRID }
fn bez(a: Pos2, b: Pos2, s: Stroke) -> Shape { let d = ((b.x - a.x).abs() * 0.5).clamp(24.0, 160.0); epaint::CubicBezierShape::from_points_stroke([a, a + vec2(d, 0.0), b - vec2(d, 0.0), b], false, Color32::TRANSPARENT, s).into() }
fn near(a: Pos2, b: Pos2, p: Pos2) -> f32 { let d = ((b.x - a.x).abs() * 0.5).clamp(24.0, 160.0); let c = epaint::CubicBezierShape::from_points_stroke([a, a + vec2(d, 0.0), b - vec2(d, 0.0), b], false, Color32::TRANSPARENT, Stroke::NONE); (0..=24).map(|i| c.sample(i as f32 / 24.0).distance(p)).fold(f32::MAX, f32::min) }

impl App {
    pub fn set_snap(&mut self, on: bool) { self.snap = on; if !cfg!(test) { let _ = theme::save_snap(on); } self.toast(if on { "Snap to grid is on" } else { "Snap to grid is off" }); }
    /// Moves `ids` with the mouse. The node under it lands on the grid and the others keep their distance to it.
    pub fn carry(&mut self, ui: &Ui, id: NodeId, ids: &[NodeId], d: Vec2) {
        if self.held.as_ref().is_none_or(|h| h.id != id) { self.held = Some(Held { id, by: Vec2::ZERO, from: ids.iter().filter_map(|i| Some((*i, self.e.g.get(*i)?.pos))).collect() }); }
        let on = self.snap != ui.input(|i| i.modifiers.command); let Some(h) = &mut self.held else { return }; h.by += d; let mut by = h.by;
        if on && let Some((_, p)) = h.from.iter().find(|f| f.0 == id) { by = vec2(snapped(p[0] + by.x) - p[0], snapped(p[1] + by.y) - p[1]); }
        for (i, p) in &h.from { if let Some(n) = self.e.g.nodes.get_mut(i) { n.pos = [p[0] + by.x, p[1] + by.y]; } } self.dirty = true;
    }
    /// Drags the corner of a node, which lands on the grid too.
    pub fn stretch(&mut self, ui: &Ui, id: NodeId, d: Vec2, least: [f32; 2], most: [f32; 2]) {
        let Some(n) = self.e.g.nodes.get_mut(&id) else { return }; if self.held.as_ref().is_none_or(|h| h.id != id) { self.held = Some(Held { id, by: Vec2::ZERO, from: vec![(id, n.size)] }); }
        let on = self.snap != ui.input(|i| i.modifiers.command); let Some(h) = &mut self.held else { return }; h.by += d; let s = h.from[0].1; let by = [h.by.x, h.by.y];
        for k in 0..2 { let mut v = s[k] + by[k]; if on { v = snapped(n.pos[k] + v) - n.pos[k]; if v < least[k] { v += GRID * ((least[k] - v) / GRID).ceil(); } } n.size[k] = v.clamp(least[k], most[k]); } self.dirty = true;
    }
    pub fn fam(&self, f: Family) -> Color32 { let t = &self.theme; match f { Family::Image => t.family_image, Family::Signal => t.family_signal, Family::Mesh => t.family_mesh, Family::Data => t.family_data, Family::Material => t.family_material, Family::Component => t.family_component, Family::Points => t.family_points, Family::Grid => t.warning }.c() }
    pub fn network(&mut self, ui: &mut Ui) {
        if !ui.input(|i| i.pointer.any_down()) { self.held = None; }
        if ui.input(|i| i.key_pressed(Key::Tab) && i.modifiers.shift) && !ui.ctx().text_edit_focused() && self.creator.is_none() { self.set_snap(!self.snap); ui.memory_mut(|m| m.stop_text_input()); }
        let area = ui.max_rect(); let bg = ui.interact(area, Id::new("net"), Sense::click_and_drag()); let cur = self.cur;
        if self.want_frame { self.want_frame = false; let ids = if self.sel.is_empty() { self.e.g.nodes[&cur].children.clone() } else { self.sel.clone() }; let mut r = Rect::NOTHING; for i in &ids { let n = &self.e.g.nodes[i]; r = r.union(Rect::from_min_size(Pos2::from(n.pos), Vec2::from(n.size))); } let z = if ids.is_empty() { r = Rect::from_center_size(Pos2::ZERO, vec2(10.0, 10.0)); 1.0 } else { ((area.width() - 100.0) / r.width()).min((area.height() - 100.0) / r.height()).clamp(0.15, 1.4) }; self.views.insert(cur, (area.size() * 0.5 - r.center().to_vec2() * z, z)); }
        let (mut pan, mut z) = self.views.get(&cur).copied().unwrap_or((vec2(60.0, 60.0), 1.0));
        let space = ui.input(|i| i.key_down(Key::Space));
        if bg.dragged_by(PointerButton::Middle) || (space && bg.dragged()) || bg.dragged_by(PointerButton::Secondary) { pan += bg.drag_delta(); }
        let mouse = ui.input(|i| i.pointer.hover_pos()).unwrap_or(area.center());
        if bg.contains_pointer() && self.creator.is_none() {
            if space && !bg.dragged() { pan += ui.input(|i| i.pointer.delta()); }
            // Two fingers pan and pinch zooms on a trackpad; a mouse wheel zooms.
            let (scroll, zoom) = self.nav(ui); pan += scroll;
            if zoom != 1.0 { let nz = (z * zoom).clamp(0.1, 3.0); let m = mouse - area.min; pan = m - (m - pan) * (nz / z); z = nz; }
        }
        let mut step_zoom = |f: f32| { let nz = (z * f).clamp(0.1, 3.0); let m = area.size() * 0.5; pan = m - (m - pan) * (nz / z); z = nz; };
        if !ui.ctx().text_edit_focused() && self.creator.is_none() { ui.input(|i| { if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) { step_zoom(1.25); } if i.key_pressed(Key::Minus) { step_zoom(0.8); } }); let d = ui.input(|i| { let s = 900.0 * i.stable_dt.min(0.05); let k = |a, b| (i.key_down(a) as i32 - i.key_down(b) as i32) as f32 * s; vec2(k(Key::ArrowLeft, Key::ArrowRight), k(Key::ArrowUp, Key::ArrowDown)) }); pan += d; }
        self.views.insert(cur, (pan, z));
        let o = area.min + pan; let scr = |p: [f32; 2]| o + vec2(p[0], p[1]) * z; let world = |p: Pos2| { let v = (p - o) / z; [v.x, v.y] };
        let p = ui.painter_at(area);
        let step = 40.0 * z * if z < 0.4 { 4.0 } else if self.snap && z > 0.7 { 0.5 } else { 1.0 }; let c = self.theme.grid.c();
        let (mut x, x1) = (area.left() + (pan.x).rem_euclid(step), area.right()); while x < x1 { let mut y = area.top() + pan.y.rem_euclid(step); while y < area.bottom() { p.circle_filled(pos2(x, y), 1.1, c); y += step; } x += step; }
        if bg.clicked() { self.sel.clear(); self.creator = None; self.wire = None; }
        if bg.double_clicked() || (ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift) && !ui.ctx().text_edit_focused() && area.contains(mouse)) { self.creator = Some(Creator { at: world(mouse), screen: mouse, search: String::new(), family: None, from: None, fresh: true }); ui.memory_mut(|m| m.stop_text_input()); }
        self.dropped(ui, world(mouse));

        self.annotations(ui, area, o, z);
        let kids: Vec<NodeId> = self.e.g.nodes[&cur].children.iter().copied().filter(|i| self.e.g.nodes[i].ty.ty != "annotation").collect();
        // Connector positions are needed for wires before the nodes are drawn on top of them.
        let port = |e: &Engine, id: NodeId, k: usize, out: bool| { let n = &e.g.nodes[&id]; let cnt = if out { e.g.out_count(id) } else { e.g.max_inputs(id).min(n.inputs.len() + 1).max(e.g.nodes[&id].ty.min_in).max(if n.is_comp() { e.g.max_inputs(id) } else { 0 }) }; let y = n.pos[1] + n.size[1] * (k as f32 + 1.0) / (cnt as f32 + 1.0); (scr([n.pos[0] + if out { n.size[0] } else { 0.0 }, y]), cnt) };
        let mut cut = None;
        for i in &kids { for (s, w) in self.e.g.nodes[i].inputs.iter().enumerate() { let Some(w) = w else { continue }; if self.e.g.get(w.node).is_none() { continue; } let (a, b) = (port(&self.e, w.node, w.out, true).0, port(&self.e, *i, s, false).0);
            let col = self.e.g.out_family(w.node, w.out).map_or(self.theme.wire.c(), |f| self.fam(f)); let hot = bg.hovered() && self.wire.is_none() && near(a, b, mouse) < 5.0; if hot && bg.clicked() { cut = Some((*i, s)); }
            p.add(bez(a, b, Stroke::new(self.theme.wire_width * z.clamp(0.5, 1.5) + if hot { 2.0 } else { 0.0 }, if hot { self.theme.error.c() } else { col.gamma_multiply(0.85) }))); } }
        if let Some((i, s)) = cut { self.e.g.disconnect(i, s); self.dirty = true; }

        let mut dropped_on = None; let released = ui.input(|i| i.pointer.primary_released());
        for id in kids {
            let Some(n) = self.e.g.get(id) else { continue };
            let r = Rect::from_min_size(scr(n.pos), Vec2::from(n.size) * z); if !area.expand(20.0).intersects(r) { continue; }
            let f = self.e.g.out_family(id, 0).filter(|_| !n.is_comp()).unwrap_or(n.family()); let (name, bypass, display, viewer, comment) = (n.name.clone(), n.bypass, n.display, n.viewer, n.comment.clone());
            let selected = self.sel.contains(&id); let col = self.fam(f);
            let resp = ui.interact(r, Id::new(("n", id)), Sense::click_and_drag());
            let body = Rect::from_min_max(r.min + vec2(3.0, HEAD) * z, r.max - vec2(3.0, 3.0) * z);
            // Cook what is visible, then report errors.
            if viewer && z > 0.28 { self.e.output(id, 0); }
            let err = self.e.error(id).map(String::from);
            theme::glass_node(&p, r, &self.theme, self.back, col, selected, err.is_some(), z);
            if viewer && z > 0.28 { self.node_view(ui, &p, body, id); }
            if z > 0.35 { p.with_clip_rect(r.intersect(area)).text(r.min + vec2(9.0, 3.5) * z, Align2::LEFT_TOP, &name, FontId::proportional(11.5 * z), self.theme.node_title.c()); }
            if bypass { p.line_segment([body.left_top(), body.right_bottom()], Stroke::new(2.0, self.theme.warning.c())); }
            if !comment.is_empty() && z > 0.4 { p.text(r.left_bottom() + vec2(2.0, 3.0), Align2::LEFT_TOP, comment, FontId::proportional(10.5 * z), self.theme.text_dim.c()); }
            if z > 0.5 { for (k, (on, tip, c)) in [(viewer, "Viewer", self.theme.text_dim.c()), (bypass, "Bypass", self.theme.warning.c()), (display, if f == Family::Mesh { "Draw this mesh in its geometry" } else if f == Family::Points { "Draw these points in their geometry" } else { "Show in the background" }, self.theme.accent.c())].into_iter().enumerate() {
                if k == 2 && !matches!(f, Family::Image | Family::Mesh | Family::Points) && self.e.g.out_family(id, 0) != Some(Family::Image) { continue; }
                let q = r.right_top() + vec2(-10.0 - 13.0 * k as f32, 10.0) * z; let b = ui.interact(Rect::from_center_size(q, Vec2::splat(12.0 * z)), Id::new(("f", id, k)), Sense::click()).on_hover_text(tip);
                if on { p.circle_filled(q, 4.0 * z, c); } else { p.circle_stroke(q, 3.6 * z, Stroke::new(1.0, self.theme.text_dim.c())); }
                if b.clicked() { match k { 0 => self.e.g.nodes.get_mut(&id).unwrap().viewer ^= true, 1 => self.e.g.nodes.get_mut(&id).unwrap().bypass ^= true, _ => self.toggle_display(id) } self.dirty = true; } } }
            if resp.drag_started_by(PointerButton::Primary) || resp.clicked() { let add = ui.input(|i| i.modifiers.shift || i.modifiers.command); if resp.clicked() && add && selected { self.sel.retain(|s| *s != id); } else { if !selected && !add { self.sel.clear(); } self.sel.retain(|s| *s != id); self.sel.push(id); } }
            if resp.dragged_by(PointerButton::Primary) && !space { let ids = self.sel.clone(); self.carry(ui, id, &ids, resp.drag_delta() / z); }
            if resp.double_clicked() { if self.e.g.nodes[&id].is_comp() { self.enter(id); return; } if self.text_target(id) { self.text_node = Some(id); } else { self.viewer = Some(id); } }
            // resize from the corner
            let grip = ui.interact(Rect::from_center_size(r.right_bottom(), Vec2::splat(14.0)), Id::new(("g", id)), Sense::drag()).on_hover_cursor(CursorIcon::ResizeNwSe); if grip.dragged() { self.stretch(ui, id, grip.drag_delta() / z, [90.0, 44.0], [900.0, 700.0]); }
            resp.context_menu(|ui| self.node_menu(ui, id));
            if let Some(x) = &err { if z > 0.4 { p.text(r.left_top() - vec2(0.0, 4.0), Align2::LEFT_BOTTOM, x.lines().next().unwrap_or("").chars().take(60).collect::<String>(), FontId::proportional(11.0), self.theme.error.c()); } if resp.hovered() { resp.clone().on_hover_text(x); } }
            // connectors
            for out in [false, true] {
                let cnt = port(&self.e, id, 0, out).1; let max = if out { cnt } else { self.e.g.max_inputs(id) };
                for k in 0..cnt.min(max) {
                    let (q, _) = port(&self.e, id, k, out); let pf = if out { self.e.g.out_family(id, k) } else { self.e.g.input_family(id, k) }; let Some(pf) = pf else { continue };
                    let hit = Rect::from_center_size(q, Vec2::splat((18.0 * z).clamp(12.0, 26.0))); let c = ui.interact(hit, Id::new(("c", id, k, out)), Sense::click_and_drag()); let over = hit.contains(mouse); let ty = self.e.g.nodes[&id].ty; if let Some(n) = if out { ty.outs } else { ty.pins }.get(k) { if z > 0.75 { let (a, d) = if out { (Align2::RIGHT_CENTER, -8.0) } else { (Align2::LEFT_CENTER, 8.0) }; p.text(q + vec2(d * z, 0.0), a, n, FontId::proportional(9.0 * z), self.theme.text_dim.c()); } c.clone().on_hover_text(*n); }
                    p.circle(q, if over { 6.5 } else { 4.5 } * z.clamp(0.7, 1.4), self.fam(pf), Stroke::new(1.0, self.theme.node_border.c()));
                    if over { if let Some((n, o2, is_out)) = self.wire && is_out != out && released { dropped_on = Some(if out { (id, k, n, o2) } else { (n, o2, id, k) }); } }
                    if c.drag_started() || c.clicked() { match self.wire { Some((n, o2, is_out)) if is_out != out && c.clicked() => dropped_on = Some(if out { (id, k, n, o2) } else { (n, o2, id, k) }), _ => { // dragging an occupied input picks the wire up again
                        let taken = if out { None } else { self.e.g.nodes[&id].inputs.get(k).copied().flatten() }; if let Some(w) = taken { self.e.g.disconnect(id, k); self.wire = Some((w.node, w.out, true)); self.dirty = true; } else { self.wire = Some((id, k, out)); } } } }
                }
            }
            if let Some((n, o2, true)) = self.wire && released && r.contains(mouse) && n != id && dropped_on.is_none() { let fam = self.e.g.out_family(n, o2); let m = self.e.g.max_inputs(id); if let Some(s) = (0..m).find(|s| self.e.g.input_family(id, *s) == fam && self.e.g.nodes[&id].inputs.get(*s).copied().flatten().is_none()) { dropped_on = Some((n, o2, id, s)); } }
        }
        if let Some((a, ao, b, s)) = dropped_on { match self.e.g.connect(a, ao, b, s) { Ok(_) => self.dirty = true, Err(x) => self.toast(x) } self.wire = None; }
        else if let Some((n, k, out)) = self.wire { if self.e.g.get(n).is_none_or(|x| x.parent != cur) { self.wire = None; } else {
            let q = port(&self.e, n, k, out).0; let (a, b) = if out { (q, mouse) } else { (mouse, q) }; p.add(bez(a, b, Stroke::new(2.0, self.theme.accent.c())));
            if released && q.distance(mouse) > 24.0 { if out && self.creator.is_none() { self.creator = Some(Creator { at: world(mouse), screen: mouse, search: String::new(), family: self.e.g.out_family(n, k), from: Some((n, k)), fresh: true }); } self.wire = None; }
            if ui.input(|i| i.key_pressed(Key::Escape)) { self.wire = None; } } }
        if bg.drag_started_by(PointerButton::Primary) && !space { self.boxsel = Some(mouse); }
        if let Some(a) = self.boxsel { let r = Rect::from_two_pos(a, mouse); p.rect(r, 4.0, self.theme.selection.fade(0.2), Stroke::new(1.0, self.theme.selection.c()), StrokeKind::Inside); if released { self.sel = self.e.g.nodes[&cur].children.iter().copied().filter(|i| { let n = &self.e.g.nodes[i]; r.intersects(Rect::from_min_size(scr(n.pos), Vec2::from(n.size) * z)) }).collect(); self.boxsel = None; } }
        if self.e.g.nodes[&cur].children.is_empty() { p.text(area.center(), Align2::CENTER_CENTER, "Press Tab or double-click to add an operator", FontId::proportional(16.0), self.theme.text_dim.c()); }
        // Zoom buttons, for when gestures are not available.
        let at = area.left_bottom() + vec2(14.0, -44.0); let r = Rect::from_min_size(at, vec2(222.0, 32.0)); self.glass(ui, r, 10.0);
        let mut b = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        let mut by = 1.0; if b.button(" - ").on_hover_text("Zoom out (-)").clicked() { by = 0.8; } b.monospace(format!("{:>3.0}%", z * 100.0)); if b.button(" + ").on_hover_text("Zoom in (+)").clicked() { by = 1.25; } if b.button("Fit").on_hover_text("Show everything (F)").clicked() { self.sel.clear(); self.want_frame = true; } if b.selectable_label(self.snap, "Snap").on_hover_text("Snap to grid (Shift+Tab). Hold Ctrl while dragging for the opposite.").clicked() { self.set_snap(!self.snap); }
        if self.plays_keys() { p.text(area.left_bottom() + vec2(254.0, -28.0), Align2::LEFT_CENTER, "Keys A to P play notes", FontId::proportional(12.0), self.theme.text_dim.c()); }
        if by != 1.0 { let nz = (z * by).clamp(0.1, 3.0); let m = area.size() * 0.5; self.views.insert(cur, (m - (m - pan) * (nz / z), nz)); }
        self.creator_ui(ui);
    }
    pub fn node_menu(&mut self, ui: &mut Ui, id: NodeId) {
        if !self.sel.contains(&id) { self.sel = vec![id]; }
        if self.e.g.nodes[&id].is_comp() && ui.button("Go inside").clicked() { self.enter(id); return; }
        if ui.button("Open viewer").clicked() { self.viewer = Some(id); } if self.text_target(id) && ui.button(if self.has_curves(id) { "Edit curves" } else { "Edit text" }).clicked() { self.text_node = Some(id); }
        if ui.button("Rename").clicked() { self.rename = Some((id, self.e.g.nodes[&id].name.clone())); } if ui.button("Copy path").clicked() { let p = self.e.g.path(id); ui.ctx().copy_text(p); }
        if ui.button("Collapse into component").clicked() { let s = self.sel.clone(); match self.e.g.collapse(&s) { Ok(c) => { self.sel = vec![c]; self.dirty = true; } Err(x) => self.toast(x) } }
        ui.menu_button("Comment", |ui| if ui.text_edit_singleline(&mut self.e.g.nodes.get_mut(&id).unwrap().comment).changed() { self.dirty = true; });
        ui.separator(); if ui.button("Delete").clicked() { self.delete_sel(); }
    }
    fn dropped(&mut self, ui: &Ui, at: [f32; 2]) {
        let files: Vec<std::path::PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| std::path::PathBuf::from(f.path())).collect());
        for (k, f) in files.into_iter().enumerate() {
            let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let ty = match ext.as_str() { "petd" => { self.ask(Pending::Open(f)); return; } "petc" => { if let Ok(s) = std::fs::read_to_string(&f) { self.paste(&s); } continue; } "wav" | "mp3" | "flac" | "ogg" | "m4a" => "audio_file_in", "obj" | "stl" => "mesh_file_in", "glb" | "gltf" => "geometry_file", "csv" | "tsv" | "txt" | "json" => "file_in", _ => "movie_in" };
            match self.e.g.create(self.cur, ty, None, [at[0], at[1] + k as f32 * 130.0]) { Ok(id) => { self.e.g.nodes.get_mut(&id).unwrap().set("file", Value::Str(f.to_string_lossy().into())); self.sel = vec![id]; self.dirty = true; } Err(x) => self.toast(x) }
        }
    }
    fn creator_ui(&mut self, ui: &mut Ui) {
        let Some(mut c) = self.creator.take() else { return };
        let (kit, inside) = (self.e.g.kit, self.e.g.nodes[&self.cur].ty.ty == "loomengrid"); let offers = move |d: &crate::ops::OpDef| kit.offers(d, inside);
        let mut pick = None; let mut close = false; let scr = ui.ctx().content_rect(); let size = vec2(600.0, 400.0); let at = pos2(c.screen.x.min(scr.right() - size.x - 24.0).max(12.0), c.screen.y.min(scr.bottom() - size.y - 24.0).max(12.0));
        let area = Area::new(Id::new("creator")).order(Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
            let r = Rect::from_min_size(at, size); ui.allocate_rect(r, Sense::click()); self.glass(ui, r, self.theme.radius + 2.0);
            let mut ui = ui.new_child(UiBuilder::new().max_rect(r.shrink(12.0)).layout(Layout::top_down(Align::Min))); let ui = &mut ui;
            let s = ui.add(TextEdit::singleline(&mut c.search).hint_text("Search operators").desired_width(f32::INFINITY)); if c.fresh { s.request_focus(); c.fresh = false; }
            ui.horizontal(|ui| { if c.from.is_none() { if ui.selectable_label(c.family.is_none(), "All").clicked() { c.family = None; } for f in Family::ALL { if !crate::ops::all().iter().any(|d| d.family == f && offers(d)) { continue; } if ui.selectable_label(c.family == Some(f), RichText::new(f.name()).color(self.fam(f))).clicked() { c.family = Some(f); } } } else { ui.weak(format!("Operators that accept {}", c.family.map_or("this", |f| f.name()))); } });
            let q = c.search.to_lowercase(); let q = q.trim();
            let mut v: Vec<(i32, &'static crate::ops::OpDef)> = crate::ops::all().iter().filter(|d| offers(d)).filter(|d| if c.from.is_some() { d.max_in > 0 && Some(d.in_family.unwrap_or(d.family)) == c.family } else { c.family.is_none_or(|f| d.family == f) }).filter_map(|d| { let (l, t) = (d.label.to_lowercase(), d.ty); let k = if q.is_empty() { 1 } else if l == q || t == q { 0 } else if l.starts_with(q) { 1 } else if l.contains(q) || t.contains(q) { 2 } else if q.split_whitespace().all(|w| d.help.to_lowercase().contains(w) || l.contains(w)) { 3 } else { return None }; Some((k, d)) }).collect();
            if !q.is_empty() { v.sort_by_key(|x| x.0); }
            if s.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { pick = v.first().map(|x| x.1.ty); } if ui.input(|i| i.key_pressed(Key::Escape)) { close = true; }
            let mut hint = v.first().map(|x| x.1); let h = ui.available_height() - 40.0;
            ScrollArea::vertical().max_height(h).auto_shrink(false).show(ui, |ui| {
                let mut groups: Vec<(Family, &str, Vec<&'static crate::ops::OpDef>)> = vec![];
                for (_, d) in &v { let g = if q.is_empty() { d.group } else { "Results" }; let f = if q.is_empty() { d.family } else { Family::Image }; match groups.iter_mut().find(|x| x.1 == g && x.0 == f) { Some(x) => x.2.push(d), None => groups.push((f, g, vec![d])) } }
                for (f, g, ds) in groups { ui.label(RichText::new(if q.is_empty() && c.family.is_none() { format!("{} · {g}", f.name()) } else { g.into() }).small().color(self.theme.text_dim.c())); ui.horizontal_wrapped(|ui| for d in ds { let b = ui.add(Button::new(RichText::new(&d.label).color(self.fam(d.family)))); if b.hovered() { hint = Some(d); } if b.clicked() { pick = Some(d.ty); } }); }
            });
            if let Some(d) = hint { ui.add(Label::new(RichText::new(format!("{} ({}): {}", d.label, d.family.name(), d.help)).small().color(self.theme.text.c())).wrap()); }
        }).response;
        if ui.input(|i| i.pointer.any_pressed()) && !area.rect.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or(at)) { close = true; }
        if let Some(t) = pick { let g = if self.snap { GRID } else { 10.0 }; let at = c.at.map(|v| (v / g).round() * g); match self.e.g.create(self.cur, t, None, at) { Ok(id) => { if t == "loomengrid" && let Err(x) = self.e.run(id, crate::ops::grid::STARTER) { self.toast(x); } if let Some((n, k)) = c.from { if let Err(x) = self.e.g.connect(n, k, id, 0) { self.toast(x); } } self.sel = vec![id]; self.dirty = true; } Err(x) => self.toast(x) } } else if !close { self.creator = Some(c); }
    }
}
