//! The theme editor window. Edits go straight into the live theme, so the whole interface is the preview.
use super::theme::{Backdrop, Rgba, Theme, glass_shapes};
use eframe::egui::{self, RichText, Shape};
use egui::emath::GuiRounding as _;

#[derive(Default)]
pub struct ThemeEditor {
    pub open: bool,
    /// Bundled and saved themes; read from disk each time the window opens.
    themes: Vec<Theme>,
    loaded: bool,
    /// What Revert goes back to.
    base: Theme,
    /// Unsaved edits left behind by picking another theme.
    discarded: Option<Theme>,
    import: String,
    message: Option<Result<String, String>>,
}

impl ThemeEditor {
    fn reload(&mut self) { self.themes = Theme::load_all(); }
    fn unique_name(&self, wanted: &str) -> String {
        let taken = |n: &str| self.themes.iter().any(|t| t.name == n);
        let first = format!("{wanted} copy");
        if !taken(&first) { return first; }
        (2..).map(|i| format!("{first} {i}")).find(|n| !taken(n)).unwrap()
    }
    fn pick(&mut self, theme: &mut Theme, new: Theme) {
        self.discarded = (*theme != self.base).then(|| theme.clone());
        self.message = Theme::save_active(&new.name).err().map(Err);
        self.base = new.clone();
        *theme = new;
    }
    fn save(&mut self, theme: &mut Theme) {
        theme.clamp();
        self.message = Some(theme.save().and_then(|p| Theme::save_active(&theme.name).map(|()| format!("Saved to {}", p.display()))));
        if matches!(self.message, Some(Ok(_))) {
            self.base = theme.clone();
            self.discarded = None;
            self.reload();
        }
    }
    fn import(&mut self, theme: &mut Theme) {
        let typed = self.import.trim();
        // A shell would expand "~"; a text field has to do it itself.
        let path = match (typed.strip_prefix("~/"), std::env::var_os("HOME")) { (Some(rest), Some(home)) => std::path::PathBuf::from(home).join(rest), _ => typed.into() };
        match Theme::import(&path) {
            Ok(new) => {
                let name = new.name.clone();
                self.discarded = (*theme != self.base).then(|| theme.clone());
                self.base = new.clone();
                *theme = new;
                self.message = Some(Ok(format!("Imported \"{name}\". Press Save to keep it.")));
            }
            Err(e) => self.message = Some(Err(e)),
        }
    }

    /// Shows the window when open. Returns true when `theme` changed.
    pub fn show(&mut self, ctx: &egui::Context, theme: &mut Theme, backdrop: Backdrop) -> bool {
        if !self.open { self.loaded = false; return false; }
        if !self.loaded {
            self.loaded = true;
            self.reload();
            self.base = self.themes.iter().find(|t| t.name == theme.name).unwrap_or(theme).clone();
            self.message = None;
            self.discarded = None;
        }
        let before = theme.clone();
        if ctx.input_mut(|i| i.key_pressed(egui::Key::Escape)) && ctx.memory(|m| m.focused().is_none()) && !egui::Popup::is_any_open(ctx) { self.open = false; }
        let area = ctx.content_rect();
        let mut under = None;
        let shown = egui::Window::new("Theme editor").title_bar(false).default_width(370.0).default_height(620.0).min_width(330.0)
            .default_pos(area.right_top() + egui::vec2(-420.0, 70.0)).max_height((area.height() - 90.0).max(240.0))
            .frame(egui::Frame::NONE.inner_margin(14.0))
            .show(ctx, |ui| {
                // Reserve a place under the content; it is filled once the window's size is known.
                let painter = ui.ctx().layer_painter(ui.layer_id());
                under = Some((painter.add(Shape::Noop), painter));
                self.contents(ui, theme);
            });
        if let (Some((slot, painter)), Some(w)) = (under, shown) {
            let rect = w.response.rect.round_to_pixels(painter.pixels_per_point());
            painter.set(slot, Shape::Vec(glass_shapes(rect, &before, backdrop, before.radius)));
        }
        *theme != before
    }

    fn contents(&mut self, ui: &mut egui::Ui, theme: &mut Theme) {
        ui.horizontal(|ui| {
            ui.heading("Theme");
            if *theme != self.base { ui.weak("unsaved changes"); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if ui.button("Close").clicked() { self.open = false; });
        });
        ui.add_space(4.0);
        egui::Grid::new("theme_head").num_columns(2).show(ui, |ui| {
            ui.label("Start from");
            let mut picked = None;
            egui::ComboBox::from_id_salt("theme_pick").width(210.0).selected_text(&self.base.name).show_ui(ui, |ui| {
                for t in &self.themes {
                    let dot = |c: Rgba| RichText::new("\u{25cf}").color(c.c());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for c in [t.background, t.accent, t.family_image] { ui.label(dot(c)); }
                        if ui.selectable_label(t.name == self.base.name, &t.name).clicked() { picked = Some(t.clone()); ui.close(); }
                    });
                }
            });
            if let Some(t) = picked { self.pick(theme, t); }
            ui.end_row();
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut theme.name).char_limit(64).desired_width(210.0));
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Save").clicked() { self.save(theme); }
            if ui.button("Duplicate").clicked() {
                theme.name = self.unique_name(&theme.name);
                self.message = Some(Ok("This is now a copy. Press Save to keep it.".into()));
            }
            if ui.add_enabled(*theme != self.base, egui::Button::new("Revert")).clicked() { *theme = self.base.clone(); self.message = None; }
            if self.discarded.is_some() && ui.button("Bring back my edits").on_hover_text("Restores the unsaved changes you left by switching theme").clicked() && let Some(t) = self.discarded.take() {
                self.base = self.themes.iter().find(|o| o.name == t.name).unwrap_or(&t).clone();
                *theme = t;
            }
        });
        let v = ui.visuals();
        let (ok, warn, bad) = (theme.success.c(), v.warn_fg_color, v.error_fg_color);
        match &self.message { Some(Ok(m)) => { ui.colored_label(ok, m); } Some(Err(m)) => { ui.colored_label(bad, m); } None => {} }
        let problems = theme.contrast_problems();
        if !problems.is_empty() {
            ui.colored_label(warn, "Hard to read (contrast below 4.5):");
            for (what, ratio) in &problems { ui.colored_label(warn, format!("    {what}: {ratio:.1}")); }
            if problems.iter().any(|(w, _)| w.contains("panel") || w.contains("node")) && theme.glass_opacity < 1.0 { ui.weak("Glass is checked over the brightest and darkest images. More glass opacity helps."); }
        }
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.checkbox(&mut theme.dark, "Dark interface");
            egui::Grid::new("theme_numbers").num_columns(2).show(ui, |ui| {
                for f in Theme::NUMBERS {
                    ui.label(f.label);
                    ui.add(egui::Slider::new((f.get)(theme), f.min..=f.max).max_decimals(2));
                    ui.end_row();
                }
            });
            let mut group = "";
            for f in Theme::COLOURS {
                if f.group == group { continue; }
                group = f.group;
                egui::CollapsingHeader::new(RichText::new(group).strong()).default_open(true).show(ui, |ui| {
                    egui::Grid::new(("theme_colours", group)).num_columns(3).show(ui, |ui| {
                        for f in Theme::COLOURS.iter().filter(|f| f.group == group) {
                            let c = (f.get)(theme);
                            let mut raw = c.0;
                            if ui.color_edit_button_srgba_unmultiplied(&mut raw).changed() { *c = Rgba(raw); }
                            ui.label(f.label);
                            ui.weak(RichText::new(c.to_string()).monospace());
                            ui.end_row();
                        }
                    });
                });
            }
            ui.separator();
            ui.label("Import a theme file");
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut self.import).hint_text("/path/to/theme.json").desired_width(230.0));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!self.import.trim().is_empty(), egui::Button::new("Import")).clicked() || enter) && !self.import.trim().is_empty() { self.import(theme); }
            });
            ui.add_space(4.0);
            ui.label("Your themes are stored in");
            let mut folder = Theme::dir().display().to_string();
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() { ui.ctx().copy_text(folder.clone()); }
                // An immutable text buffer would not be selectable, so edits go to a throwaway copy.
                ui.add(egui::TextEdit::singleline(&mut folder).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            });
        });
    }
}
