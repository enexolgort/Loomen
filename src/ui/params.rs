//! Parameter panel. Click a parameter's name to switch between a value and an expression.
use super::*;
impl App {
    pub fn param_panel(&mut self, ui: &mut Ui) {
        if self.sel.is_empty() { return; } // nothing to show: give the space to the network
        Panel::right("params").default_size(330.0).min_size(260.0).max_size(620.0).resizable(true).frame(Frame::NONE.inner_margin(Margin::symmetric(16, 12))).show_separator_line(false).show(ui, |ui| {
            self.glass(ui, ui.max_rect().expand2(vec2(9.0, 7.0)), self.theme.radius);
            // Contents live in a fixed child: a wide row must never push the panel wider.
            let r = ui.max_rect(); ui.allocate_rect(r, Sense::hover());
            let mut inner = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min))); inner.shrink_clip_rect(r.expand(4.0)); let ui = &mut inner;
            let Some(id) = self.sel.last().copied().filter(|i| self.e.g.get(*i).is_some()).or((self.cur != ROOT).then_some(self.cur)) else { ui.weak("Select an operator to see its parameters."); return };
            let n = &self.e.g.nodes[&id]; let (ty, mut name) = (n.ty, n.name.clone()); let col = self.fam(ty.family);
            ui.horizontal(|ui| { ui.label(RichText::new(&ty.label).strong().color(col)); let r = ui.add(TextEdit::singleline(&mut name).id(Id::new(("nm", id))).desired_width(ui.available_width())); if r.changed() { let c = Graph::clean_name(&name); let p = self.e.g.nodes[&id].parent; let free = !self.e.g.nodes[&p].children.iter().any(|k| *k != id && self.e.g.nodes[k].name == c); if free && !name.is_empty() { self.e.g.nodes.get_mut(&id).unwrap().name = c; self.dirty = true; } } });
            ui.add(Label::new(RichText::new(ty.help).small().color(self.theme.text_dim.c())).wrap());
            if let Some(x) = self.e.error(id) { ui.add(Label::new(RichText::new(x).small().color(self.theme.error.c())).wrap()); }
            let mut pages: Vec<String> = vec![]; for p in &self.e.g.nodes[&id].params { if !pages.contains(&p.def.page) { pages.push(p.def.page.clone()); } } if !pages.contains(&self.page) { self.page = pages.first().cloned().unwrap_or_default(); }
            if pages.len() > 1 { ui.horizontal_wrapped(|ui| for p in &pages { if ui.selectable_label(*p == self.page, p).clicked() { self.page = p.clone(); } }); }
            ui.separator();
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let defs: Vec<_> = self.e.g.nodes[&id].params.iter().map(|p| p.def.clone()).collect(); let builtin = ty.params.len(); let mut i = 0;
                while i < defs.len() { let mut j = i + 1; while !defs[i].group.is_empty() && j < defs.len() && defs[j].group == defs[i].group { j += 1; } if defs[i].page == self.page { if ty.ty == "drum_steps_grid" && i < builtin { self.lane(ui, id, i); } else { self.row(ui, id, i..j, i >= builtin); } } i = j; }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.menu_button("+ Parameter", |ui| { let k = Id::new("newpar"); let mut t: String = ui.data(|d| d.get_temp(k)).unwrap_or_else(|| "speed".into()); ui.text_edit_singleline(&mut t); for kind in ["float", "int", "toggle", "text", "file", "op", "pulse"] { if ui.button(kind).clicked() { let c = Graph::clean_name(&t); match self.e.g.nodes.get_mut(&id).unwrap().add_custom(&c, kind) { Ok(_) => { self.page = "Custom".into(); self.dirty = true; } Err(x) => self.toast(x) } } } ui.data_mut(|d| d.insert_temp(k, t)); });
                    if self.text_target(id) && ui.button(if self.has_curves(id) { "Edit curves" } else { "Edit text" }).clicked() { let c = ui.ctx().clone(); self.edit_text(&c, id); } if ui.button("View").clicked() { let c = ui.ctx().clone(); self.peek(&c, id); }
                });
                let info = self.info(id); if !info.is_empty() { ui.add_space(4.0); ui.label(RichText::new(info).monospace().size(11.0).color(self.theme.text_dim.c())); }
                self.channels(ui, id);
            });
        });
    }
    fn info(&self, id: NodeId) -> String {
        let Some(r) = self.e.rt.get(&id) else { return String::new() };
        let o = match &r.out { Out::Image(t) => format!("{} x {}  {:?}", t.w, t.h, t.fmt), Out::Signal(s) => format!("{} channels, {} samples, {} Hz", s.ch.len(), s.len(), s.rate), Out::Mesh(m) => format!("{} points, {} primitives", m.pts.len(), m.prims.len()), Out::Data(d) => if d.is_text { format!("{} characters", d.text.chars().count()) } else { format!("{} rows, {} columns", d.rows.len(), d.cols()) }, _ => String::new() };
        format!("{o}\ncook {:.2} ms, {} cooks\n{}", r.ms, r.cooks, r.info).trim().to_string()
    }
    fn channels(&mut self, ui: &mut Ui, id: NodeId) {
        let Some(Out::Signal(s)) = self.e.rt.get(&id).map(|r| r.out.clone()) else { return }; let path = self.e.g.path(id);
        ui.weak("Channels (drag onto a parameter, or click to copy)");
        for (k, c) in s.ch.iter().enumerate().take(64) { let x = format!("op('{path}')['{}']", c.name); let r = ui.add(Label::new(RichText::new(format!("{}  {:.3}", c.name, s.last(k))).monospace().size(12.0)).sense(Sense::click_and_drag())); r.dnd_set_drag_payload(x.clone()); if r.clicked() { ui.ctx().copy_text(x); self.toast("reference copied"); } }
    }
    pub(super) fn put(&mut self, id: NodeId, i: usize, v: Value) { let ids: Vec<NodeId> = if self.sel.contains(&id) { self.sel.clone() } else { vec![id] }; let (ty, name) = (self.e.g.nodes[&id].ty, self.e.g.nodes[&id].params[i].def.name.clone()); for k in ids { if let Some(n) = self.e.g.nodes.get_mut(&k) && n.ty == ty { n.set(&name, v.clone()); } } self.dirty = true; }
    /// The name of a parameter, with its menu. A click switches between a value and an expression.
    pub(super) fn name(&mut self, ui: &mut Ui, id: NodeId, rg: std::ops::Range<usize>, custom: bool, wide: f32) {
        let d = self.e.g.nodes[&id].params[rg.start].def.clone(); let isx = rg.clone().any(|i| self.e.g.nodes[&id].params[i].expr.is_some());
        let changed = rg.clone().any(|i| { let p = &self.e.g.nodes[&id].params[i]; p.expr.is_some() || p.value != p.def.default });
        let l = ui.allocate_ui_with_layout(vec2(wide, 20.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(wide); ui.add(Label::new(RichText::new(&d.label).size(12.5).color(if isx { self.theme.accent.c() } else if changed { self.theme.text.c() } else { self.theme.text_dim.c() })).truncate().sense(Sense::click())) }).inner.on_hover_text(format!("{}\nClick: value or expression. Right-click: more.", rg.clone().map(|i| self.e.g.nodes[&id].params[i].def.name.clone()).collect::<Vec<_>>().join(", ")));
        if l.clicked() { for i in rg.clone() { let v = self.e.param(id, i).ok(); let p = &mut self.e.g.nodes.get_mut(&id).unwrap().params[i]; if isx { if let Some(v) = v { p.value = v; } p.expr = None; } else { p.expr = Some(match &p.value { Value::Num(n) => fmt_num(*n), Value::Str(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")) }); } } self.dirty = true; }
        l.context_menu(|ui| { if ui.button("Reset").clicked() { for i in rg.clone() { let p = &mut self.e.g.nodes.get_mut(&id).unwrap().params[i]; p.value = p.def.default.clone(); p.expr = None; } self.dirty = true; }
            if ui.button("Copy reference").clicked() { let t = format!("op('{}').par.{}", self.e.g.path(id), d.name); ui.data_mut(|m| m.insert_temp(Id::new("ref"), t.clone())); ui.ctx().copy_text(t); }
            if let Some(t) = ui.data(|m| m.get_temp::<String>(Id::new("ref"))) && ui.button("Paste reference").clicked() { let stem = t.strip_suffix(&d.name); for i in rg.clone() { let p = &mut self.e.g.nodes.get_mut(&id).unwrap().params[i]; p.expr = Some(match stem { Some(s) if rg.len() > 1 => format!("{s}{}", p.def.name), _ => t.clone() }); } self.dirty = true; }
            if custom && ui.button("Remove parameter").clicked() { let n = self.e.g.nodes.get_mut(&id).unwrap(); n.params.remove(rg.start); self.dirty = true; } });
    }
    pub(super) fn row(&mut self, ui: &mut Ui, id: NodeId, rg: std::ops::Range<usize>, custom: bool) {
        let d = self.e.g.nodes[&id].params[rg.start].def.clone(); let isx = rg.clone().any(|i| self.e.g.nodes[&id].params[i].expr.is_some());
        ui.horizontal(|ui| {
            self.name(ui, id, rg.clone(), custom, 104.0);
            if self.e.g.nodes[&id].params.len() < rg.end { return; }
            if isx { ui.vertical(|ui| for i in rg.clone() { let Some(mut x) = self.e.g.nodes[&id].params[i].expr.clone() else { let v = self.e.g.nodes[&id].params[i].value.text(); ui.weak(v); continue }; let r = ui.add(TextEdit::singleline(&mut x).font(TextStyle::Monospace).text_color(self.theme.accent.c()).desired_width(f32::INFINITY)); if r.changed() { self.e.g.nodes.get_mut(&id).unwrap().params[i].expr = Some(x); self.dirty = true; } self.drop(&r, id, i);
                match self.e.param(id, i) { Ok(v) => ui.label(RichText::new(format!("= {}", v.text())).size(10.5).color(self.theme.text_dim.c())), Err(m) => ui.label(RichText::new(m).size(10.5).color(self.theme.error.c())) }; }); return; }
            let cur = |s: &Self, i: usize| s.e.g.nodes[&id].params[i].value.clone();
            if d.color && rg.len() >= 3 { let c: Vec<f32> = rg.clone().map(|i| cur(self, i).num() as f32).collect(); let mut k = [c[0], c[1], c[2], c.get(3).copied().unwrap_or(1.0)]; let mut h = ecolor::Hsva::from_srgba_unmultiplied(k.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8)); if color_picker::color_edit_button_hsva(ui, &mut h, color_picker::Alpha::OnlyBlend).changed() { k = h.to_srgba_unmultiplied().map(|x| x as f32 / 255.0); for (q, i) in rg.clone().enumerate() { self.put(id, i, Value::Num(((k[q] * 1000.0).round() / 1000.0) as f64)); } } }
            if rg.len() > 1 { let rg_len = rg.len(); let gap = 4.0; ui.spacing_mut().item_spacing.x = gap; let w = ((ui.available_width() - gap * (rg.len() - 1) as f32 - 2.0) / rg.len() as f32).floor(); ui.spacing_mut().button_padding.x = 2.0; ui.spacing_mut().interact_size.x = 10.0; for i in rg { let mut v = cur(self, i).num(); let def = self.e.g.nodes[&id].params[i].def.clone(); let sp = if let Kind::Float { min, max } = def.kind { (max - min) as f64 / 300.0 } else { 0.1 }; let r = ui.add_sized([w.max(16.0), 20.0], DragValue::new(&mut v).speed(sp).max_decimals(if rg_len > 3 { 2 } else { 3 })).on_hover_text(&def.name); if r.changed() { self.put(id, i, Value::Num(v)); } self.drop(&r, id, i); } return; }
            let i = rg.start; let v = cur(self, i);
            let r = match &d.kind {
                Kind::Float { min, max } => { let mut x = v.num(); ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(40.0); let r = ui.add(Slider::new(&mut x, *min as f64..=*max as f64).clamping(SliderClamping::Never).max_decimals(3)); if r.changed() { self.put(id, i, Value::Num(x)); } r }
                Kind::Int { min, max } => { let mut x = v.num() as i64; ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(40.0); let r = ui.add(Slider::new(&mut x, *min as i64..=*max as i64).clamping(SliderClamping::Never)); if r.changed() { self.put(id, i, Value::Num(x as f64)); } r }
                Kind::Toggle => { let mut x = v.num() != 0.0; let r = ui.checkbox(&mut x, ""); if r.changed() { self.put(id, i, Value::Num(x as u8 as f64)); } r }
                Kind::Menu(o) => { let c = v.text(); ComboBox::from_id_salt((id, i)).selected_text(&c).width(ui.available_width() - 8.0).show_ui(ui, |ui| for x in o { if ui.selectable_label(*x == c, x).clicked() { self.put(id, i, Value::Str(x.clone())); } }).response }
                Kind::Pulse => { let r = ui.button("Pulse"); if r.clicked() { self.e.pulse(id, &d.name); } r }
                Kind::Str | Kind::File | Kind::Op => { let mut x = v.text(); let file = d.kind == Kind::File; let isop = d.kind == Kind::Op; let w = ui.available_width() - if file || isop { 34.0 } else { 0.0 }; let r = ui.add(TextEdit::singleline(&mut x).desired_width(w)); if r.changed() { self.put(id, i, Value::Str(x)); }
                    if file && ui.button("...").clicked() { let out = d.label.to_lowercase().contains("still") || matches!(self.e.g.nodes[&id].ty.ty, "movie_out" | "file_out" | "mesh_file_out" | "gltf_export"); let f = rfd::FileDialog::new().set_directory(&self.e.project_dir); if let Some(p) = if out { f.save_file() } else { f.pick_file() } { let p = p.strip_prefix(&self.e.project_dir).map(|q| q.to_path_buf()).unwrap_or(p.clone()); self.put(id, i, Value::Str(p.to_string_lossy().into())); } }
                    if isop { ui.menu_button("o", |ui| ScrollArea::vertical().max_height(320.0).show(ui, |ui| { let b = self.e.g.nodes[&id].parent; for c in self.e.g.nodes[&b].children.clone() { if c != id && ui.button(self.e.g.nodes[&c].name.clone()).clicked() { let p = self.e.g.rel_path(b, c); self.put(id, i, Value::Str(p)); } } })); } r }
            };
            self.drop(&r, id, i);
        });
    }
    /// Accept a dragged channel as an expression.
    pub(super) fn drop(&mut self, r: &Response, id: NodeId, i: usize) { if let Some(x) = r.dnd_release_payload::<String>() { self.e.g.nodes.get_mut(&id).unwrap().params[i].expr = Some((*x).clone()); self.dirty = true; } }
}
