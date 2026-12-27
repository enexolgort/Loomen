//! User themes: a JSON file of colours and numbers, and the painting helpers that turn it into frosted glass.
use eframe::egui::{self, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, epaint::RectShape, pos2, vec2};
use egui::emath::GuiRounding as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{ffi::OsString, fs, io::Write as _, path::{Path, PathBuf}};

/// Straight-alpha sRGB colour, written `#rrggbb` or `#rrggbbaa` in JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);
impl Rgba {
    const fn hex(v: u32) -> Self { Self(v.to_be_bytes()) }
    pub fn c(self) -> Color32 { let [r, g, b, a] = self.0; Color32::from_rgba_unmultiplied(r, g, b, a) }
    /// The same colour with its alpha scaled by `k`.
    pub fn fade(self, k: f32) -> Color32 {
        let [r, g, b, a] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * k.clamp(0.0, 1.0)).round() as u8)
    }
    pub fn parse(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid colour \"{s}\": expected \"#rrggbb\" or \"#rrggbbaa\"");
        let h = s.trim().strip_prefix('#').ok_or_else(bad)?;
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(bad()); }
        let v = u32::from_str_radix(h, 16).map_err(|_| bad())?;
        match h.len() { 6 => Ok(Self::hex(v << 8 | 0xff)), 8 => Ok(Self::hex(v)), _ => Err(bad()) }
    }
}
impl std::fmt::Display for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [r, g, b, a] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")?;
        if a < 255 { write!(f, "{a:02x}")?; }
        Ok(())
    }
}
impl Serialize for Rgba { fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.collect_str(self) } }
impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> { Self::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom) }
}

/// One colour of a theme, as the editor lists it.
pub struct ColourField { pub group: &'static str, pub label: &'static str, pub get: fn(&mut Theme) -> &mut Rgba }
/// One number of a theme, with the range it is clamped to.
pub struct NumberField { pub label: &'static str, pub min: f32, pub max: f32, pub get: fn(&mut Theme) -> &mut f32 }

/// Declares every field once: the struct, its default and the editor's lists all come from this table.
macro_rules! fields {
    (name $name:literal; colours { $($group:literal { $($c:ident $hex:literal $clabel:literal;)* })* } numbers { $($n:ident $def:literal $min:literal $max:literal $nlabel:literal;)* }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Theme { pub name: String, pub dark: bool, $($(pub $c: Rgba,)*)* $(pub $n: f32,)* }
        impl Default for Theme {
            fn default() -> Self { Self { name: $name.into(), dark: true, $($($c: Rgba::hex($hex),)*)* $($n: $def,)* } }
        }
        impl Theme {
            pub const COLOURS: &[ColourField] = &[$($(ColourField { group: $group, label: $clabel, get: |t| &mut t.$c },)*)*];
            pub const NUMBERS: &[NumberField] = &[$(NumberField { label: $nlabel, min: $min, max: $max, get: |t| &mut t.$n },)*];
        }
    };
}
fields! {
    name "Tokyo Night";
    colours {
        "Backdrop" {
            background 0x16161eff "Gradient, top left"; background2 0x1f2335ff "Gradient, bottom right";
            glow1 0x3d59a1a0 "First glow"; glow2 0x7a4fa090 "Second glow"; grid 0x7aa2f71c "Grid";
        }
        "Glass" { panel 0x171822ff "Panel tint"; panel_border 0x7aa2f738 "Panel border"; highlight 0xc0caf5ff "Top sheen"; }
        "Widgets" {
            widget 0x292e42ff "At rest"; widget_hover 0x343b58ff "Hovered"; widget_active 0x33467cff "Pressed";
            accent 0x7aa2f7ff "Accent"; accent_text 0x12131cff "Text on accent"; selection 0x3d59a180 "Selection";
        }
        "Text" {
            text 0xc0caf5ff "Text"; text_dim 0xb9c1e6ff "Secondary text";
            error 0xf7768eff "Error"; warning 0xe0af68ff "Warning"; success 0x9ece6aff "Success";
        }
        "Graph" { wire 0x7dcfffff "Wire"; node 0x1e2030ff "Node tint"; node_border 0x7aa2f740 "Node border"; node_title 0xd5dcfaff "Node title"; }
        "Families" {
            family_image 0xff9e64ff "Image"; family_signal 0x7dcfffff "Signal"; family_mesh 0x9ece6aff "Mesh";
            family_data 0xe0af68ff "Data"; family_material 0xf7768eff "Material"; family_component 0xbb9af7ff "Component";
            family_points 0x73dacaff "Points";
        }
    }
    numbers {
        glass_opacity 0.86 0.0 1.0 "Glass opacity"; blur 0.6 0.0 1.0 "Blur"; sheen 0.5 0.0 1.0 "Sheen"; shadow 0.55 0.0 1.0 "Shadow";
        radius 12.0 0.0 28.0 "Corner radius"; spacing 7.0 2.0 16.0 "Spacing"; font_size 13.5 9.0 24.0 "Font size"; wire_width 2.0 0.5 8.0 "Wire width";
    }
}

const PRESETS: &[&str] = &[
    include_str!("../../themes/tokyo-night.json"), include_str!("../../themes/lagoon-night.json"), include_str!("../../themes/ember-room.json"),
    include_str!("../../themes/orchid-dusk.json"), include_str!("../../themes/moss-terrarium.json"),
    include_str!("../../themes/rain-slate.json"), include_str!("../../themes/paper-lantern.json"),
    include_str!("../../themes/frost-morning.json"), include_str!("../../themes/beacon-contrast.json"),
];
const MAX_FILE: u64 = 1 << 20;
const ACTIVE: &str = "active-theme.txt";

fn config_dir(xdg: Option<OsString>, home: Option<OsString>) -> PathBuf {
    // The XDG specification says relative paths are to be ignored.
    xdg.map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.map(PathBuf::from).unwrap_or_else(|| ".".into()).join(".config"))
        .join("loomen")
}
/// Whether nodes snap to the grid, remembered between sessions.
pub fn load_snap() -> bool { fs::read_to_string(root().join("snap.txt")).is_ok_and(|s| s.trim() == "on") }
pub fn save_snap(on: bool) -> Result<(), String> { write_atomic(&root().join("snap.txt"), if on { "on\n" } else { "off\n" }) }
fn root() -> PathBuf {
    let new = config_dir(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"));
    // The app was called PetDesigner and LoomenDesigner before. Its settings and themes come along the first time.
    static MOVED: std::sync::Once = std::sync::Once::new(); MOVED.call_once(|| if !cfg!(test) { for old in ["loomendesigner", "petdesigner"] { bring_along(&new.with_file_name(old), &new); } });
    new
}
/// Copies a settings folder, unless there is one already. The old folder stays as it is.
fn bring_along(old: &Path, new: &Path) {
    if new.exists() || !old.is_dir() { return; } let mut todo = vec![(old.to_path_buf(), new.to_path_buf())];
    while let Some((a, b)) = todo.pop() { if fs::create_dir_all(&b).is_err() { return; } for f in fs::read_dir(&a).into_iter().flatten().flatten() { let to = b.join(f.file_name()); if f.path().is_dir() { todo.push((f.path(), to)); } else { let _ = fs::copy(f.path(), to); } } }
}

fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    let dir = path.parent().ok_or("no parent directory")?;
    fs::create_dir_all(dir).map_err(err)?;
    let tmp = dir.join(format!(".loomen-{}.tmp", std::process::id()));
    let done = fs::File::create(&tmp).and_then(|mut f| { f.write_all(text.as_bytes())?; f.sync_all() }).and_then(|()| fs::rename(&tmp, path));
    if done.is_err() { let _ = fs::remove_file(&tmp); }
    done.map_err(err)
}
/// A file stem made only of letters, digits and dashes, so a theme name can never leave the themes directory.
fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() { s.push(c) } else if !s.is_empty() && !s.ends_with('-') { s.push('-') }
    }
    let s: String = s.chars().take(48).collect();
    let s = s.trim_end_matches('-');
    if s.is_empty() { "theme".into() } else { s.into() }
}
/// Theme files of a directory in name order, each with its result.
fn read_dir(dir: &Path) -> Vec<(PathBuf, Result<Theme, String>)> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))).collect();
    v.sort();
    v.into_iter().map(|p| { let t = Theme::import(&p); (p, t) }).collect()
}

impl Theme {
    /// Reads a theme from JSON. `fallback` names it when the file has no name.
    pub fn parse(json: &str, fallback: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not valid JSON: {e}"))?;
        let map = v.as_object().ok_or("a theme must be a JSON object")?;
        // One field at a time, so an error can say which field is wrong.
        for (k, x) in map {
            let one = serde_json::Value::Object([(k.clone(), x.clone())].into_iter().collect());
            serde_json::from_value::<Self>(one).map_err(|e| format!("field \"{k}\": {e}"))?;
        }
        let mut t: Self = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        if !map.contains_key("name") || t.name.trim().is_empty() { t.name = fallback.into(); }
        t.clamp();
        Ok(t)
    }
    /// Brings every number into its range and tidies the name.
    pub fn clamp(&mut self) {
        let d = Self::default();
        for f in Self::NUMBERS {
            let x = (f.get)(self);
            *x = if x.is_finite() { x.clamp(f.min, f.max) } else { *(f.get)(&mut d.clone()) };
        }
        let name: String = self.name.chars().filter(|c| !c.is_control()).take(64).collect();
        self.name = name.trim().to_owned();
        if self.name.is_empty() { self.name = "Untitled".into(); }
    }
    pub fn presets() -> Vec<Self> { PRESETS.iter().filter_map(|s| Self::parse(s, "Preset").map_err(|e| eprintln!("bundled theme: {e}")).ok()).collect() }
    pub fn dir() -> PathBuf { root().join("themes") }
    /// Bundled presets, then the user's themes; a user theme replaces the preset of the same name.
    pub fn load_all() -> Vec<Self> { Self::load_from(&Self::dir()) }
    fn load_from(dir: &Path) -> Vec<Self> {
        let mut all = Self::presets();
        for (_, r) in read_dir(dir) {
            match r {
                Ok(t) => if let Some(old) = all.iter_mut().find(|o| o.name == t.name) { *old = t } else { all.push(t) },
                Err(e) => eprintln!("theme skipped: {e}"),
            }
        }
        all
    }
    pub fn save(&self) -> Result<PathBuf, String> { self.save_in(&Self::dir()) }
    fn save_in(&self, dir: &Path) -> Result<PathBuf, String> {
        let mut t = self.clone();
        t.clamp();
        // Reuse the last file that already holds this theme (it wins on load); never overwrite a different one.
        let same = read_dir(dir).into_iter().rfind(|(_, r)| r.as_ref().is_ok_and(|o| o.name == t.name));
        let path = same.map(|(p, _)| p).unwrap_or_else(|| {
            let s = slug(&t.name);
            std::iter::once(format!("{s}.json")).chain((2..).map(|i| format!("{s}-{i}.json"))).map(|f| dir.join(f)).find(|p| p.symlink_metadata().is_err()).unwrap()
        });
        write_atomic(&path, &(serde_json::to_string_pretty(&t).map_err(|e| e.to_string())? + "\n"))?;
        Ok(path)
    }
    /// Reads and checks a theme file. It is not copied into the user's directory until it is saved.
    pub fn import(path: &Path) -> Result<Self, String> {
        let at = |e: String| format!("{}: {e}", path.display());
        let m = fs::metadata(path).map_err(|e| at(e.to_string()))?;
        if !m.is_file() { return Err(at("not a file".into())); }
        if m.len() > MAX_FILE { return Err(at("too large to be a theme".into())); }
        let s = fs::read_to_string(path).map_err(|e| at(e.to_string()))?;
        Self::parse(&s, &path.file_stem().unwrap_or_default().to_string_lossy()).map_err(at)
    }
    pub fn load_active() -> Self { Self::active_in(&root()) }
    fn active_in(root: &Path) -> Self {
        let name = fs::read_to_string(root.join(ACTIVE)).unwrap_or_default();
        Self::load_from(&root.join("themes")).into_iter().find(|t| t.name == name.trim()).unwrap_or_default()
    }
    pub fn save_active(name: &str) -> Result<(), String> { write_atomic(&root().join(ACTIVE), &format!("{}\n", name.trim())) }

    // ----- legibility -----
    /// Lowest contrast of `text` on glass tinted `tint`, over the theme's backdrop and over a black or white image.
    pub fn contrast_on_glass(&self, text: Rgba, tint: Rgba) -> f32 {
        [self.background.c(), self.background2.c(), Color32::BLACK, Color32::WHITE].into_iter().map(|b| {
            let bg = b.to_opaque().blend(tint.fade(self.glass_opacity));
            contrast(bg.blend(text.c()), bg)
        }).fold(f32::MAX, f32::min)
    }
    /// Pairs of colours that are hard to read (WCAG ratio under 4.5), with their ratio.
    pub fn contrast_problems(&self) -> Vec<(&'static str, f32)> {
        let solid = |text: Rgba, on: Rgba| { let bg = self.panel.c().to_opaque().blend(on.c()); contrast(bg.blend(text.c()), bg) };
        [
            ("Text on panel", self.contrast_on_glass(self.text, self.panel)),
            ("Secondary text on panel", self.contrast_on_glass(self.text_dim, self.panel)),
            ("Node title on node", self.contrast_on_glass(self.node_title, self.node)),
            ("Text on widget", solid(self.text, self.widget)),
            ("Text on hovered widget", solid(self.text, self.widget_hover)),
            ("Text on pressed widget", solid(self.text, self.widget_active)),
            ("Text on accent", solid(self.accent_text, self.accent)),
        ].into_iter().filter(|(_, r)| *r < 4.5).collect()
    }

    /// Sets egui's style. Panels are left transparent: paint [`glass`] behind them.
    pub fn apply(&self, ctx: &egui::Context) {
        let mut t = self.clone();
        t.clamp();
        ctx.set_theme(if t.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.global_style_mut(|s| {
            use egui::{FontFamily::{Monospace, Proportional}, FontId, TextStyle};
            let f = t.font_size;
            s.text_styles = [
                (TextStyle::Small, FontId::new((f * 0.82).max(8.0), Proportional)), (TextStyle::Body, FontId::new(f, Proportional)),
                (TextStyle::Button, FontId::new(f, Proportional)), (TextStyle::Heading, FontId::new(f * 1.35, Proportional)),
                (TextStyle::Monospace, FontId::new(f * 0.95, Monospace)),
            ].into();
            let g = t.spacing;
            s.spacing.item_spacing = vec2(g, g * 0.75);
            s.spacing.button_padding = vec2(g, g * 0.4);
            s.spacing.window_margin = egui::Margin::same((g * 1.4) as i8);
            s.spacing.menu_margin = egui::Margin::same(g as i8);
            s.spacing.interact_size.y = (f * 1.5).max(18.0);
            s.spacing.icon_width = f * 1.1;
            s.spacing.icon_width_inner = f * 0.62;

            let mut v = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            let small = CornerRadius::same((t.radius * 0.5).min(8.0) as u8);
            let big = CornerRadius::same(t.radius as u8);
            // Popups cannot be blurred, so they are nearly opaque.
            let popup = t.panel.fade(t.glass_opacity.max(0.96));
            let edge = Stroke::new(1.0, t.panel_border.c());
            let state = |fill: Rgba, line: Color32, text: Rgba| egui::style::WidgetVisuals {
                bg_fill: fill.c(), weak_bg_fill: fill.c(), bg_stroke: Stroke::new(1.0, line), corner_radius: small, fg_stroke: Stroke::new(1.0, text.c()), expansion: 0.0,
            };
            v.widgets.noninteractive = state(t.panel, t.panel_border.c(), t.text);
            v.widgets.inactive = state(t.widget, t.panel_border.fade(0.6), t.text);
            v.widgets.hovered = state(t.widget_hover, t.accent.fade(0.6), t.text);
            v.widgets.active = state(t.widget_active, t.accent.c(), t.text);
            v.widgets.open = v.widgets.hovered;
            v.weak_text_color = Some(t.text_dim.c());
            v.selection.bg_fill = t.selection.c();
            v.selection.stroke = Stroke::new(1.0, t.text.c());
            v.hyperlink_color = t.accent.c();
            v.warn_fg_color = t.warning.c();
            v.error_fg_color = t.error.c();
            v.panel_fill = Color32::TRANSPARENT;
            v.window_fill = popup;
            v.window_stroke = edge;
            v.window_corner_radius = big;
            v.menu_corner_radius = CornerRadius::same(t.radius.min(12.0) as u8);
            v.extreme_bg_color = t.background.fade(if t.dark { 0.85 } else { 0.95 });
            v.faint_bg_color = t.text.fade(0.05);
            v.code.bg_color = t.background.fade(0.6);
            v.text_cursor.stroke.color = t.accent.c();
            v.window_shadow = shadow(&t, 1.0);
            v.popup_shadow = shadow(&t, 0.6);
            v.slider_trailing_fill = true;
            v.handle_shape = egui::style::HandleShape::Circle;
            s.visuals = v;
        });
    }
}

/// WCAG contrast ratio of two opaque colours, 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let l = |x: u8| { let x = x as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } };
        0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
    };
    let (a, b) = (lum(a) + 0.05, lum(b) + 0.05);
    if a > b { a / b } else { b / a }
}

// ----- painting -----
/// A blurred image of what lies behind, covering `screen`.
#[derive(Clone, Copy)]
pub struct Backdrop { pub tex: Option<egui::TextureId>, pub screen: Rect }

fn shadow(t: &Theme, k: f32) -> egui::Shadow {
    let depth = if t.dark { 190.0 } else { 90.0 };
    egui::Shadow { offset: [0, (8.0 * k) as i8], blur: (30.0 * k) as u8, spread: 0, color: Color32::from_black_alpha((depth * t.shadow) as u8) }
}
fn corners(rect: Rect, r: f32) -> CornerRadius { CornerRadius::same(r.min(rect.size().min_elem() * 0.5).clamp(0.0, 255.0) as u8) }

/// Colour of the ambient backdrop at `p`: a diagonal gradient with two slowly drifting glows.
fn ambient(p: Pos2, screen: Rect, t: &Theme, time: f64) -> Color32 {
    let q = (p - screen.min) / screen.size();
    let aspect = screen.width() / screen.height();
    let base = t.background.c().to_opaque().lerp_to_gamma(t.background2.c().to_opaque(), ((q.x + q.y) * 0.5).clamp(0.0, 1.0));
    let drift = |speed: f64, phase: f64| ((time * speed + phase).sin() * 0.05) as f32;
    let glow = |x: f32, y: f32, size: f32| { let d = vec2((q.x - x) * aspect, q.y - y).length_sq(); (-d / (size * size)).exp() };
    base.blend(t.glow1.fade(glow(0.2 + drift(0.11, 0.0), 0.24 + drift(0.07, 1.3), 0.5)))
        .blend(t.glow2.fade(glow(0.84 + drift(0.09, 2.1), 0.8 + drift(0.06, 0.4), 0.42)))
}
/// Fills a rounded rectangle, from its top down to `bottom`, with a colour that varies by position.
fn shade(rect: Rect, r: f32, bottom: f32, cell: egui::Vec2, colour: impl Fn(Pos2) -> Color32) -> Shape {
    let r = r.clamp(0.0, rect.size().min_elem() * 0.5);
    let bend = |i: usize| r * (1.0 - (i as f32 / 6.0 * std::f32::consts::FRAC_PI_2).cos());
    let mut ys = vec![rect.top()];
    if r > 0.5 { ys.extend((1..=6).map(|i| rect.top() + bend(i))); }
    let (a, b) = (rect.top() + r, rect.bottom() - r);
    let n = ((b - a) / cell.y).ceil().clamp(1.0, 256.0) as usize;
    ys.extend((1..=n).map(|i| egui::lerp(a..=b, i as f32 / n as f32)));
    if r > 0.5 { ys.extend((0..6).rev().map(|i| rect.bottom() - bend(i))); }
    ys.retain(|y| *y < bottom);
    ys.push(bottom);
    let cols = (rect.width() / cell.x).ceil().clamp(1.0, 256.0) as usize;
    let mut m = Mesh::default();
    for (row, &y) in ys.iter().enumerate() {
        let into = (r - (y - rect.top()).min(rect.bottom() - y)).clamp(0.0, r);
        let inset = r - (r * r - into * into).max(0.0).sqrt();
        for i in 0..=cols {
            let p = pos2(egui::lerp(rect.left() + inset..=rect.right() - inset, i as f32 / cols as f32), y);
            m.colored_vertex(p, colour(p));
            if row > 0 && i > 0 {
                let (d, up) = ((row * (cols + 1) + i) as u32, ((row - 1) * (cols + 1) + i) as u32);
                m.add_triangle(up - 1, up, d - 1);
                m.add_triangle(up, d, d - 1);
            }
        }
    }
    Shape::mesh(m)
}
/// What is seen through the glass: the blurred image, or the ambient colours when there is none.
fn behind(out: &mut Vec<Shape>, rect: Rect, r: f32, t: &Theme, b: Backdrop, cell: f32) {
    let screen = if b.screen.is_positive() && b.screen.is_finite() { b.screen } else { rect };
    if let Some(tex) = b.tex {
        let uv = |p: Pos2| ((p - screen.min) / screen.size()).to_pos2();
        out.push(RectShape::filled(rect, corners(rect, r), Color32::WHITE).with_texture(tex, Rect::from_min_max(uv(rect.min), uv(rect.max))).into());
    } else {
        // The plain rectangle below gives the mesh an antialiased edge.
        out.push(RectShape::filled(rect, corners(rect, r), ambient(rect.center(), screen, t, 0.0)).into());
        let inner = rect.shrink(0.5);
        if inner.is_positive() { out.push(shade(inner, r - 0.5, inner.bottom(), egui::Vec2::splat(cell), |p| ambient(p, screen, t, 0.0))); }
    }
}
/// Light falling on the top of the glass, and a bright line on its upper edge.
fn sheen(out: &mut Vec<Shape>, rect: Rect, r: f32, t: &Theme, height: f32) {
    if t.sheen <= 0.0 { return; }
    let h = height.min(rect.height() * 0.6);
    let inner = rect.shrink(0.5);
    out.push(shade(inner, r - 0.5, inner.top() + h, vec2(1e6, h / 5.0), |p| { let k = 1.0 - ((p.y - inner.top()) / h).clamp(0.0, 1.0); t.highlight.fade(t.sheen * 0.13 * k * k) }));
    let edge = Rect::from_min_max(pos2(rect.left() + r, rect.top()), pos2(rect.right() - r, rect.top() + 1.0));
    if edge.is_positive() {
        out.push(shade(edge, 0.0, edge.bottom(), vec2(edge.width() / 8.0, 1.0), |p| {
            let x = (p.x - edge.left()) / edge.width();
            t.highlight.fade(t.sheen * 0.75 * (x * std::f32::consts::PI).sin().max(0.0))
        }));
    }
}
fn border(rect: Rect, r: f32, width: f32, c: Color32) -> Shape { RectShape::stroke(rect, corners(rect, r), Stroke::new(width, c), StrokeKind::Inside).into() }

/// The shapes of one frosted panel, for painting later under content whose size is not known yet (`Painter::set`).
pub fn glass_shapes(rect: Rect, t: &Theme, b: Backdrop, radius: f32) -> Vec<Shape> {
    let mut out = vec![];
    if !rect.is_positive() || !rect.is_finite() { return out; }
    let r = radius.clamp(0.0, rect.size().min_elem() * 0.5);
    if t.shadow > 0.0 { out.push(shadow(t, 1.0).as_shape(rect, corners(rect, r)).into()); }
    let tint = t.panel.fade(t.glass_opacity);
    if tint.a() < 255 { behind(&mut out, rect, r, t, b, 56.0); }
    out.push(RectShape::filled(rect, corners(rect, r), tint).into());
    sheen(&mut out, rect, r, t, 64.0);
    out.push(border(rect, r, 1.0, t.panel_border.c()));
    out
}
/// Paints one frosted panel: shadow, blurred backdrop, tint, sheen, border.
pub fn glass(p: &Painter, rect: Rect, t: &Theme, b: Backdrop, radius: f32) {
    if p.clip_rect().intersects(rect.expand(32.0)) { p.extend(glass_shapes(rect.round_to_pixels(p.pixels_per_point()), t, b, radius)); }
}
/// The same look for a graph node. `rect` is in screen points; `zoom` scales the details to match.
#[allow(clippy::too_many_arguments)]
pub fn glass_node(p: &Painter, rect: Rect, t: &Theme, b: Backdrop, family: Color32, selected: bool, error: bool, zoom: f32) {
    if !rect.is_positive() || !rect.is_finite() || !p.clip_rect().intersects(rect.expand(24.0)) { return; }
    let z = zoom.clamp(0.05, 4.0);
    let r = (t.radius * 0.75 * z).min(rect.size().min_elem() * 0.5);
    let mut out = vec![];
    if t.shadow > 0.0 && z > 0.35 { out.push(shadow(t, 0.55 * z.min(1.5)).as_shape(rect, corners(rect, r)).into()); }
    if selected {
        let glow = rect.expand(3.0 * z.max(0.5));
        out.push(RectShape::filled(glow, corners(glow, r + 3.0 * z), t.accent.fade(0.6)).with_blur_width(10.0 * z.max(0.5)).into());
    }
    let tint = t.node.fade(t.glass_opacity);
    if tint.a() < 255 { behind(&mut out, rect, r, t, b, 1e6); }
    out.push(RectShape::filled(rect, corners(rect, r), tint).into());
    // The family colour washes in from the left edge, behind a solid pill.
    let wash = (rect.width() * 0.5).max(1.0);
    let inner = rect.shrink(0.5);
    if inner.is_positive() {
        out.push(shade(inner, r - 0.5, inner.bottom(), vec2(rect.width() / 6.0, 1e6), |q| { let k = 1.0 - ((q.x - rect.left()) / wash).clamp(0.0, 1.0); family.gamma_multiply(0.2 * k * k) }));
    }
    if z > 0.35 { sheen(&mut out, rect, r, t, 22.0 * z); }
    let pad = (5.0 * z).min(rect.height() * 0.25);
    let pill = Rect::from_min_max(rect.left_top() + vec2(pad * 0.7, pad.max(r * 0.6)), pos2(rect.left() + pad * 0.7 + (3.0 * z).max(1.0), rect.bottom() - pad.max(r * 0.6)));
    if pill.is_positive() { out.push(RectShape::filled(pill, corners(pill, 2.0 * z), family).into()); }
    out.push(if error { border(rect, r, 2.0, t.error.c()) } else if selected { border(rect, r, 1.5, t.accent.c()) } else { border(rect, r, 1.0, t.node_border.c()) });
    p.extend(out);
}
/// Paints the ambient backdrop shown when no operator is displayed.
pub fn backdrop(p: &Painter, rect: Rect, t: &Theme, time: f64) {
    if rect.is_positive() && rect.is_finite() { p.add(shade(rect, 0.0, rect.bottom(), egui::Vec2::splat(40.0), |q| ambient(q, rect, t, time))); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("loomen-theme-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }
    #[test]
    fn colours() {
        assert_eq!(Rgba::parse("#0a10FF").unwrap(), Rgba([10, 16, 255, 255]));
        assert_eq!(Rgba::parse("#0a10ff80").unwrap().to_string(), "#0a10ff80");
        assert_eq!(Rgba([1, 2, 3, 255]).to_string(), "#010203");
        for bad in ["", "#", "red", "0a10ff", "#0a10f", "#0a10ff8", "#+a10ff", "#gggggg", "#0a10ff8000", "#é0a1f"] { assert!(Rgba::parse(bad).is_err(), "{bad}"); }
    }
    #[test]
    fn round_trip() {
        for t in Theme::presets() { assert_eq!(Theme::parse(&serde_json::to_string(&t).unwrap(), "x").unwrap(), t); }
    }
    #[test]
    fn partial_and_invalid() {
        let t = Theme::parse(r##"{"accent":"#112233","glass_opacity":7,"font_size":-3,"radius":1e30,"future":[1]}"##, "from-file").unwrap();
        assert_eq!((t.name.as_str(), t.accent, t.glass_opacity, t.font_size, t.radius), ("from-file", Rgba([0x11, 0x22, 0x33, 255]), 1.0, 9.0, 28.0));
        assert_eq!(t.text, Theme::default().text);
        let e = Theme::parse(r#"{"wire":"blue"}"#, "x").unwrap_err();
        assert!(e.contains("wire") && e.contains("blue") && e.contains("#rrggbb"), "{e}");
        assert!(Theme::parse("[]", "x").is_err() && Theme::parse("{", "x").is_err());
        let mut n = Theme { blur: f32::NAN, name: " \n ".into(), ..Default::default() };
        n.clamp();
        assert_eq!((n.blur, n.name.as_str()), (Theme::default().blur, "Untitled"));
    }
    #[test]
    fn bundled() {
        let all = Theme::presets();
        assert_eq!(all.len(), PRESETS.len());
        assert_eq!(all[0], Theme::default(), "themes/tokyo-night.json must match the built-in default");
        for (i, t) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|o| o.name != t.name), "{}", t.name);
            assert!(t.contrast_problems().is_empty(), "{}: {:?}", t.name, t.contrast_problems());
        }
        assert!(all.iter().any(|t| !t.dark) && all.iter().any(|t| t.glass_opacity == 1.0));
    }
    #[test]
    fn names_stay_in_the_directory() {
        for (n, want) in [("../../etc/passwd", "etc-passwd"), ("..", "theme"), ("/", "theme"), ("My Théme!", "my-théme"), ("a\0b", "a-b")] { assert_eq!(slug(n), want); }
        assert!(slug(&"é".repeat(500)).len() < 200);
        let d = scratch("names");
        let t = Theme { name: "../../escape".into(), ..Default::default() };
        assert_eq!(t.save_in(&d).unwrap(), d.join("escape.json"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn save_load_override() {
        let root = scratch("save");
        let d = root.join("themes");
        let mine = Theme { name: "Ember Room".into(), radius: 3.0, ..Default::default() };
        let p = mine.save_in(&d).unwrap();
        assert_eq!(mine.save_in(&d).unwrap(), p, "saving again reuses the file");
        let other = Theme { name: "Ember-room".into(), ..Default::default() };
        assert_ne!(other.save_in(&d).unwrap(), p, "a different theme never overwrites it");
        fs::write(d.join("broken.json"), "{").unwrap();
        let all = Theme::load_from(&d);
        assert_eq!(all.len(), PRESETS.len() + 1);
        assert_eq!(all.iter().find(|t| t.name == "Ember Room").unwrap().radius, 3.0);
        assert_eq!(Theme::active_in(&root), Theme::default());
        write_atomic(&root.join(ACTIVE), "Ember Room\n").unwrap();
        assert_eq!(Theme::active_in(&root), mine);
        assert!(fs::read_dir(&d).unwrap().flatten().all(|f| !f.file_name().to_string_lossy().ends_with(".tmp")));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn config_location() {
        assert_eq!(config_dir(Some("/x".into()), Some("/h".into())), Path::new("/x/loomen"));
        for xdg in [None, Some("".into()), Some("rel".into())] { assert_eq!(config_dir(xdg, Some("/h".into())), Path::new("/h/.config/loomen")); }
    }
    #[test]
    fn old_settings_come_along() {
        let d = scratch("moved"); let (a, b) = (d.join("old"), d.join("new")); fs::create_dir_all(a.join("themes")).unwrap(); fs::write(a.join("snap.txt"), "on\n").unwrap(); fs::write(a.join("themes/mine.json"), "{}").unwrap();
        bring_along(&a, &b); assert_eq!(fs::read_to_string(b.join("snap.txt")).unwrap(), "on\n"); assert!(b.join("themes/mine.json").exists() && a.join("snap.txt").exists());
        fs::write(b.join("snap.txt"), "off\n").unwrap(); bring_along(&a, &b); assert_eq!(fs::read_to_string(b.join("snap.txt")).unwrap(), "off\n", "newer settings win"); let _ = fs::remove_dir_all(d);
    }
    #[test]
    fn contrast_range() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        let t = Theme { text: Rgba::hex(0x222222ff), ..Default::default() };
        assert!(t.contrast_problems().iter().any(|p| p.0 == "Text on panel"));
    }
}
