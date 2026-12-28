//! The editor: application state, panels and shortcuts.
pub mod code;
pub mod curves;
pub mod gesture;
pub mod network;
pub mod params;
pub mod steps;
pub mod theme;
pub mod theme_editor;
pub mod view;
pub mod widgets;
use crate::{data::*, engine::*, graph::*};
use eframe::egui::{self, *};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use theme::{Backdrop, Theme};

pub type Rend = Arc<egui::mutex::RwLock<egui_wgpu::Renderer>>;
pub const ICON: &[u8] = include_bytes!("../../assets/icon-loomen.png");
/// Name in two parts, and logo, for each kind of project.
fn brand(k: Kit) -> (&'static str, &'static str, &'static [u8]) { match k { Kit::Designer => ("LoomenDesigner", "", include_bytes!("../../assets/icon-designer.png")), Kit::Grid => ("", "LoomenGrid", include_bytes!("../../assets/icon-grid.png")), Kit::Both => ("Loomen", "", ICON) } }
pub const EXAMPLES: &[(&str, &str)] = &[
    ("Welcome", include_str!("../../examples/welcome.py")),
    ("Feedback tunnel", include_str!("../../examples/feedback_tunnel.py")),
    ("3D scene", include_str!("../../examples/scene.py")),
    ("Control panel", include_str!("../../examples/control_panel.py")),
    ("Shader playground", include_str!("../../examples/shader_playground.py")),
    ("Keyframes", include_str!("../../examples/keyframes.py")),
    ("Showcase", include_str!("../../examples/showcase.py")),
    ("Points", include_str!("../../examples/points.py")),
    ("Ink", include_str!("../../examples/ink.py")),
    ("Clockwork", include_str!("../../examples/clockwork.py")),
    ("Avalanche", include_str!("../../examples/avalanche.py")),
    ("Night drive", include_str!("../../examples/night_drive.py")),
    ("Million particles", include_str!("../../examples/million.py")),
    ("Poster", include_str!("../../examples/poster.py")),
    ("Chladni plate", include_str!("../../examples/chladni.py")),
    ("Chladni cube", include_str!("../../examples/chladni_cube.py")),
    ("Fire iris", include_str!("../../examples/fire_iris.py")),
    ("Night sea (sound and picture)", include_str!("../../examples/ocean.py")),
    ("Resonance (sound and picture)", include_str!("../../examples/resonance.py")),
    ("Rain on a window (sound)", include_str!("../../examples/rain.py")),
    ("Cathedral choir (sound)", include_str!("../../examples/choir.py")),
    ("Deep space (sound)", include_str!("../../examples/deep_space.py")),
    ("Forest at night (sound)", include_str!("../../examples/night_forest.py")),
    ("Giant ambient (sound)", include_str!("../../examples/giant_ambient.py")),
    ("Swing band (sound)", include_str!("../../examples/swing_band.py")),
    ("Black cathedral", include_str!("../../examples/black_cathedral.py")),
    ("Black sun", include_str!("../../examples/black_sun.py")),
    ("Groove (sound)", include_str!("../../examples/groove.py")),
];
/// What is being dragged: the node under the mouse, how far the mouse went, and where everything was before.
pub struct Held { id: NodeId, by: Vec2, from: Vec<(NodeId, [f32; 2])> }
#[derive(Clone)] pub enum Pending { New(Kit), Open(PathBuf), Example(usize), Quit }
pub struct Creator { pub at: [f32; 2], pub screen: Pos2, pub search: String, pub family: Option<Family>, pub from: Option<(NodeId, usize)>, pub fresh: bool }
pub struct Orbit { pub yaw: f32, pub pitch: f32, pub zoom: f32 }
impl Default for Orbit { fn default() -> Self { Orbit { yaw: 0.6, pitch: 0.35, zoom: 1.0 } } }

pub struct App {
    pub e: Engine, pub rend: Rend, pub adapter: String, pub software: bool,
    pub cur: NodeId, pub sel: Vec<NodeId>, pub views: HashMap<NodeId, (Vec2, f32)>, pub want_frame: bool,
    pub theme: Theme, applied: Option<Theme>, editor: theme_editor::ThemeEditor, pub back: Backdrop, blur: Option<Arc<Tex>>,
    texs: HashMap<u64, (TextureId, wgpu::TextureView)>, pub previews: HashMap<NodeId, (u64, Arc<Tex>)>, pub orbits: HashMap<NodeId, Orbit>,
    undo: Vec<String>, redo: Vec<String>, last: String, saved: String, pub dirty: bool, path: Option<PathBuf>,
    pub creator: Option<Creator>, pub wire: Option<(NodeId, usize, bool)>, pub boxsel: Option<Pos2>, pub text_node: Option<NodeId>, pub viewer: Option<NodeId>,
    console: bool, input: String, history: Vec<String>, hist: usize, perf: bool, pub perform: bool, help: bool, status: (String, f64), pending: Option<Pending>, clip: String, pub page: String,
    pub rename: Option<(NodeId, String)>, last_t: std::time::Instant, drawn: std::time::Instant, usual: std::time::Duration, autosave: f64, pub close: bool, scroll: gesture::Scroll, pub snap: bool, pub choosing: bool, held: Option<Held>, pub pinch: Option<gesture::Pinch>, zoomed: f32, curves: curves::Curves, code: code::Editor,
    pub carried: Vec<NodeId>,
}

const KEYS: &str = "Tab or double-click   add an operator\nDrag from a connector   wire operators\nClick a wire   remove it\nTwo-finger swipe   pan (trackpad)\nPinch, or Ctrl + swipe   zoom (trackpad)\nMouse wheel   zoom\nHold Space and move, middle drag, arrows   pan\n+ and -   zoom\nF   frame selection / all\nShift + Tab   snap to grid on or off\nHold Ctrl while dragging   the opposite, for that move\nEnter   go inside a component\nU or Backspace   go up\nDelete   delete\nCtrl C / V / D   copy, paste, duplicate\nCtrl G   collapse into a component\nCtrl Z / Shift Z   undo, redo\nE   edit text, shader or curves\nP   open in the viewer\nB   bypass      R   display\nCtrl Space   play / pause\nF1   full-screen output\nF2   rename      F4   console";

/// Where a picture goes when its height fills `full`, and which part of it shows. Only the sides are ever cut off.
fn fit_height(full: Rect, aspect: f32) -> (Rect, Rect) {
    let w = full.height() * aspect; let shown = w.min(full.width());
    (Rect::from_center_size(full.center(), vec2(shown, full.height())), Rect::from_center_size(pos2(0.5, 0.5), vec2(shown / w.max(1e-3), 1.0)))
}
#[cfg(test)] #[test] fn a_picture_fills_the_height() {
    let full = Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 900.0)); let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let (at, uv) = fit_height(full, 9.0 / 16.0); assert_eq!((at.height(), at.center(), uv), (900.0, full.center(), all)); assert!((at.width() - 506.25).abs() < 0.01);
    let (at, uv) = fit_height(full, 32.0 / 9.0); assert_eq!(at, full); assert!((uv.width() - 0.5).abs() < 1e-4 && uv.height() == 1.0);
}
impl App {
    pub fn new(e: Engine, rend: Rend, adapter: String, software: bool) -> App {
        let last = e.g.save();
        App { e, rend, adapter, software, cur: ROOT, sel: vec![], views: HashMap::new(), want_frame: true, theme: Theme::load_active(), applied: None, editor: Default::default(), back: Backdrop { tex: None, screen: Rect::ZERO }, blur: None, texs: HashMap::new(), previews: HashMap::new(), orbits: HashMap::new(),
            undo: vec![], redo: vec![], saved: last.clone(), last, dirty: false, path: None, creator: None, wire: None, boxsel: None, text_node: None, viewer: None, console: false, input: String::new(), history: vec![], hist: 0, perf: false, perform: false, help: false, status: (String::new(), 0.0), pending: None, clip: String::new(), page: String::new(), rename: None, last_t: std::time::Instant::now(), drawn: std::time::Instant::now(), usual: crate::awake::STEP, autosave: 0.0, close: false, scroll: Default::default(), snap: !cfg!(test) && theme::load_snap(), choosing: false, held: None, pinch: None, zoomed: 1.0, curves: Default::default(), code: Default::default(), carried: vec![] }
    }
    /// Nothing but the network and its bars, for filming.
    pub fn quiet(&mut self) { self.status.0.clear(); }
    pub fn toast(&mut self, m: impl Into<String>) { self.status = (m.into(), self.e.abs_time); }
    /// egui handle for a GPU image; `key` names the slot so handles are reused between frames.
    pub fn tid(&mut self, key: u64, t: &Tex) -> TextureId {
        let mut r = self.rend.write();
        let d = &self.e.gpu.device;
        match self.texs.get_mut(&key) {
            Some((id, v)) => { if *v != t.view { r.update_egui_texture_from_wgpu_texture(d, &t.view, wgpu::FilterMode::Linear, *id); *v = t.view.clone(); } *id }
            None => { let id = r.register_native_texture(d, &t.view, wgpu::FilterMode::Linear); self.texs.insert(key, (id, t.view.clone())); id }
        }
    }

    // ----- document -----
    fn reset(&mut self) { self.cur = ROOT; self.sel.clear(); self.views.clear(); self.want_frame = true; self.undo.clear(); self.redo.clear(); self.viewer = None; self.text_node = None; self.curves = Default::default(); self.code = Default::default(); self.previews.clear(); self.orbits.clear(); self.creator = None; self.last = self.e.g.save(); self.saved = self.last.clone(); }
    pub fn example(&mut self, i: usize) {
        self.e.replace_graph(Graph::new()); self.path = None;
        if let Err(x) = self.e.run(ROOT, EXAMPLES[i].1) { self.e.say(Level::Error, format!("example: {x}")); self.toast(x); }
        self.e.g.kit = self.e.g.guess_kit(); self.reset(); self.enter_grid();
    }
    pub fn open(&mut self, p: PathBuf) {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Graph::load(&s)) {
            Ok((g, warn)) => { self.e.project_dir = p.parent().filter(|d| !d.as_os_str().is_empty()).map(|d| d.to_path_buf()).unwrap_or_else(|| ".".into()); self.e.replace_graph(g); for w in &warn { self.e.say(Level::Error, w.clone()); } self.reset(); self.enter_grid(); self.toast(if warn.is_empty() { format!("opened {}", p.display()) } else { format!("opened with {} warnings, see the console", warn.len()) }); self.path = Some(p); }
            Err(x) => { self.e.say(Level::Error, format!("{}: {x}", p.display())); self.toast(format!("could not open: {x}")); }
        }
    }
    pub fn save(&mut self, ask: bool) -> bool {
        if self.dirty { self.commit(); }
        let p = match &self.path { Some(p) if !ask => p.clone(), _ => match rfd::FileDialog::new().add_filter("Loomen project", &["petd"]).set_file_name("project.petd").save_file() { Some(mut p) => { if p.extension().is_none() { p.set_extension("petd"); } p } None => return false } };
        let s = self.e.g.save(); let tmp = p.with_extension("petd.tmp");
        match std::fs::write(&tmp, &s).and_then(|_| std::fs::rename(&tmp, &p)) {
            Ok(_) => { self.saved = s; self.toast(format!("saved {}", p.display())); if let Some(d) = p.parent().filter(|d| !d.as_os_str().is_empty()) { self.e.project_dir = d.into(); } self.path = Some(p); true }
            Err(x) => { self.toast(format!("could not save: {x}")); false }
        }
    }
    /// Open the text or curve editor of the operator at `path`.
    pub fn edit(&mut self, path: Option<&str>) { if let Some(p) = path { self.text_node = self.e.g.resolve(ROOT, p).filter(|i| self.text_target(*i)); if self.text_node.is_none() { eprintln!("nothing to edit at '{p}'"); } } }
    fn unsaved(&self) -> bool { self.last != self.saved }
    pub fn ask(&mut self, p: Pending) { if self.dirty { self.commit(); } if self.unsaved() { self.pending = Some(p); } else { self.go(p); } }
    /// An empty project of one kind. A grid opens inside its synthesizer.
    fn start(&mut self, kit: Kit) {
        let mut g = Graph::new(); g.kit = kit; self.e.replace_graph(g); self.path = None; let grid = (kit == Kit::Grid).then(|| self.e.g.create(ROOT, "loomengrid", None, [0.0; 2]).ok()).flatten();
        if let Some(i) = grid && let Err(x) = self.e.run(i, crate::ops::grid::STARTER) { self.toast(x); } self.reset(); if let Some(i) = grid { self.enter(i); }
    }
    fn go(&mut self, p: Pending) { match p { Pending::New(k) => self.start(k), Pending::Open(f) => self.open(f), Pending::Example(i) => self.example(i), Pending::Quit => { self.saved = self.last.clone(); self.close = true; } } }
    fn commit(&mut self) { let s = self.e.g.save(); if s != self.last { self.undo.push(std::mem::replace(&mut self.last, s)); if self.undo.len() > 200 { self.undo.remove(0); } self.redo.clear(); } self.dirty = false; }
    fn travel(&mut self, back: bool) {
        self.commit();
        let Some(s) = (if back { self.undo.pop() } else { self.redo.pop() }) else { return };
        if let Ok((g, _)) = Graph::load(&s) { self.e.restore_graph(g); let old = std::mem::replace(&mut self.last, s); if back { self.redo.push(old) } else { self.undo.push(old) } }
        let g = &self.e.g; self.sel.retain(|i| g.get(*i).is_some()); if g.get(self.cur).is_none() { self.cur = ROOT; }
    }
    /// A grid project opens inside its synthesizer.
    fn enter_grid(&mut self) { if self.e.g.kit == Kit::Grid && let Some(i) = self.e.g.nodes[&ROOT].children.iter().copied().find(|i| self.e.g.nodes[i].ty.ty == "loomengrid") { self.enter(i); } }
    pub fn enter(&mut self, id: NodeId) { if self.e.g.get(id).is_some_and(|n| n.is_comp()) { self.cur = id; self.sel.clear(); self.wire = None; if !self.views.contains_key(&id) { self.want_frame = true; } } }
    pub fn delete_sel(&mut self) { for i in std::mem::take(&mut self.sel) { self.e.g.delete(i); } self.dirty = true; }
    pub fn copy(&mut self, ctx: &Context) { if !self.sel.is_empty() { self.clip = self.e.g.copy(&self.sel); ctx.copy_text(self.clip.clone()); } }
    pub fn paste(&mut self, d: &str) { let c = self.cur; match self.e.g.paste(c, d, [30.0, 30.0]) { Ok(v) => { self.sel = v; self.dirty = true; } Err(e) => self.toast(e) } }
    pub fn text_target(&self, id: NodeId) -> bool { self.e.g.get(id).is_some_and(|n| n.family() == Family::Data || !n.ty.text.is_empty()) }

    // ----- frame -----
    /// When the engine should advance if no frame is drawn before.
    pub fn next_step(&self) -> std::time::Instant { crate::awake::next_step(self.drawn, self.last_t, self.usual) }
    /// Sound, signals and everything else that is always on, for a window that is not drawn.
    pub fn step_unseen(&mut self) {
        let now = std::time::Instant::now(); let real = (now - self.last_t).as_secs_f64().clamp(1e-4, 0.25); self.last_t = now;
        self.e.step(real); self.e.finish();
    }
    pub fn frame(&mut self, ui: &mut Ui, dt: Option<f64>) {
        let ctx = ui.ctx().clone();
        let now = std::time::Instant::now();
        let real = (now - self.last_t).as_secs_f64().clamp(1e-4, 0.25); self.last_t = now;
        self.usual = now - self.drawn; self.drawn = now;
        self.read_input(&ctx);
        self.e.step(dt.unwrap_or(real));
        if self.applied.as_ref() != Some(&self.theme) { self.theme.apply(&ctx); self.applied = Some(self.theme.clone()); }
        self.keys(&ctx);
        let full = ui.max_rect();
        self.backdrop(ui, full);
        if self.perform { let id = self.display_panel().or_else(|| self.display_op()); self.big_view(ui, full, id, true); }
        else {
            self.menu(ui);
            self.timeline(ui);
            if self.console { self.console_ui(ui); }
            self.param_panel(ui);
            CentralPanel::default().frame(Frame::NONE).show(ui, |ui| self.network(ui));
            self.windows(&ctx);
        }
        self.outputs(&ctx);
        let th = &mut self.theme; if self.editor.show(&ctx, th, self.back) { /* applied next frame */ }
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) && !ctx.text_edit_focused() { self.commit(); }
        if self.e.abs_time - self.autosave > 60.0 { self.autosave = self.e.abs_time; if self.dirty { self.commit(); } if self.unsaved() && let Some(p) = &self.path { let _ = std::fs::write(p.with_extension("autosave.petd"), &self.last); } }
        if self.e.quit { self.e.quit = false; self.ask(Pending::Quit); }
        self.e.finish();
        let g = &self.e.g; self.sel.retain(|i| g.get(*i).is_some()); if g.get(self.cur).is_none() { self.cur = ROOT; }
        for o in [&mut self.viewer, &mut self.text_node] { if o.is_some_and(|i| g.get(i).is_none()) { *o = None; } }
        let mut dead = vec![]; self.previews.retain(|k, _| { let ok = g.get(*k).is_some(); if !ok { dead.push(*k as u64 | 1 << 40); } ok });
        self.texs.retain(|k, v| { let id = *k as u32; let ok = *k >> 60 != 0 || g.get(id).is_some(); if !ok { self.rend.write().free_texture(&v.0); } ok });
    }
    /// Navigation this frame as (pan in points, zoom factor), whatever the pointing device.
    pub fn nav(&self, ui: &Ui) -> (Vec2, f32) {
        let (s, z) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta())); let z = z * self.zoomed;
        if self.scroll.fingers { (s, z) } else { (Vec2::ZERO, z * (s.y * 0.003).exp()) }
    }
    /// The open grid takes the letters of the computer keyboard as notes.
    pub fn plays_keys(&mut self) -> bool { self.e.g.get(self.cur).is_some_and(|n| n.ty.ty == "loomengrid") && self.e.pnum(self.cur, "keys") > 0.5 }
    fn read_input(&mut self, ctx: &Context) {
        let free = !ctx.text_edit_focused() && !code::focused(ctx) && self.creator.is_none() && !ctx.input(|i| i.modifiers.any()); self.e.input.playing = (free && self.plays_keys()).then_some(self.cur);
        self.zoomed = self.pinch.as_mut().map_or(1.0, |p| p.take());
        let told = self.pinch.as_ref().and_then(|p| p.fingers());
        ctx.input(|i| for e in &i.events { if let Event::MouseWheel { unit, .. } = e { self.scroll.read(told, *unit == MouseWheelUnit::Point, i.time); } });
        let r = ctx.content_rect();
        ctx.input(|i| {
            if let Some(p) = i.pointer.latest_pos() { self.e.input.mouse = [(p.x - r.left()) / r.width().max(1.0), 1.0 - (p.y - r.top()) / r.height().max(1.0)]; }
            self.e.input.buttons = [i.pointer.primary_down(), i.pointer.secondary_down(), i.pointer.middle_down()];
            self.e.input.wheel += i.smooth_scroll_delta().y;
            self.e.input.keys = i.keys_down.iter().map(|k| k.name().to_lowercase()).collect();
            for (on, n) in [(i.modifiers.ctrl, "ctrl"), (i.modifiers.shift, "shift"), (i.modifiers.alt, "alt")] { if on { self.e.input.keys.insert(n.into()); } }
        });
    }
    /// A panel with its display flag on, so that full screen has working controls.
    fn display_panel(&self) -> Option<NodeId> {
        let mut c = self.cur; loop { if let Some(i) = self.e.g.get(c)?.children.iter().copied().find(|k| self.e.g.nodes[k].display && crate::ops::comp::is_panel(&self.e, *k)) { return Some(i); } if c == ROOT { return None; } c = self.e.g.nodes[&c].parent; }
    }
    fn display_op(&self) -> Option<NodeId> {
        let pick = |c: NodeId| self.e.g.get(c).and_then(|n| n.children.iter().copied().find(|k| { let n = &self.e.g.nodes[k]; n.display && self.e.g.out_family(*k, 0) == Some(Family::Image) }));
        let mut c = self.cur; loop { if let Some(i) = pick(c) { return Some(i); } if c == ROOT { return None; } c = self.e.g.nodes[&c].parent; }
    }
    /// Paint what lies behind the glass and keep a blurred copy for the panels to refract.
    fn backdrop(&mut self, ui: &mut Ui, full: Rect) {
        let img = self.display_op().and_then(|d| if let Out::Image(t) = self.e.output(d, 0) { Some(t) } else { None });
        let Some(t) = img else { theme::backdrop(ui.painter(), full, &self.theme, self.e.abs_time); self.back = Backdrop { tex: None, screen: full }; return };
        let b = self.blur.get_or_insert_with(|| Arc::new(self.e.gpu.texture(320, 180, wgpu::TextureFormat::Rgba16Float))).clone();
        let bg = self.theme.background.c().to_normalized_gamma_f32();
        let body = "fn cv(uv: vec2f) -> vec2f { let r = (u.size[0].x / u.size[0].y) / p.asp; return (uv - 0.5) * vec2f(1.0 / r, 1.0) + 0.5; }\nfn at(q: vec2f) -> vec4f { return t0(clamp(q, vec2f(0.0), vec2f(1.0))) * f32(q.x >= 0.0 && q.x <= 1.0); }\nfn px_(uv: vec2f) -> vec4f { var s = vec4f(0.0); var w = 0.0; for (var i = 0; i < 64; i++) { let f = (f32(i) + 0.5) / 64.0; let a = f32(i) * 2.39996; let g = exp(-f * 2.0); s += at(cv(uv + vec2f(cos(a), sin(a) * p.asp) * sqrt(f) * p.rad)) * g; w += g; } let c = clamp(s / w, vec4f(0.0), vec4f(1.0)); return vec4f(c.rgb + vec3f(p.r, p.g, p.b) * (1.0 - c.a), 1.0); }";
        let src = format!("{}struct P {{ asp: f32, rad: f32, r: f32, g: f32, b: f32, x: f32, y: f32, z: f32 }}\n@group(0) @binding(1) var<uniform> p: P;\n{body}\n@fragment fn fs(v: V) -> @location(0) vec4f {{ return px_(v.uv); }}", include_str!("../shaders/prelude.wgsl"));
        let vals = [full.width() / full.height().max(1.0), 0.02 + 0.08 * self.theme.blur, bg[0], bg[1], bg[2], 0.0, 0.0, 0.0];
        if let Err(x) = self.e.gpu.pass(&src, &vals, [Some(&t), None, None, None, None], Default::default(), &b) { self.e.say(Level::Error, x); }
        let bt = self.tid(1 << 60, &b); let id = self.tid(2 << 60, &t);
        ui.painter().rect_filled(full, 0.0, self.theme.background.c());
        let (at, uv) = fit_height(full, t.w as f32 / t.h as f32);
        ui.painter().image(id, at, uv, Color32::from_gray(if self.perform { 255 } else { 205 }));
        self.back = Backdrop { tex: Some(bt), screen: full };
    }
    fn keys(&mut self, ctx: &Context) {
        let typing = ctx.text_edit_focused(); let code = code::focused(ctx);
        let notes = self.plays_keys();
        // While the computer keys play a grid, plain letters are notes and not shortcuts.
        let k = |key: Key, m: Modifiers| !(notes && m == Modifiers::NONE && crate::ops::grid::KEYS.contains(&key.name().to_lowercase().as_str())) && ctx.input_mut(|i| i.consume_key(m, key));
        let (none, ctrl, cs) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
        if k(Key::F1, none) { self.perform = !self.perform; ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.perform)); }
        if self.perform && k(Key::Escape, none) { self.perform = false; ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false)); }
        if self.perform { return; }
        if code && ctx.input(|i| i.modifiers.alt) { return; } // AltGr can look like Ctrl+Alt: leave those keys to the text
        if k(Key::S, cs) { self.save(true); } if k(Key::S, ctrl) { self.save(false); } if !code && k(Key::O, ctrl) { self.open_dialog(); } if !code && k(Key::N, ctrl) { self.choosing = true; } if k(Key::Q, ctrl) { self.ask(Pending::Quit); }
        if k(Key::F4, none) { self.console = !self.console; } if !code && k(Key::Space, ctrl) { self.e.playing = !self.e.playing; }
        if typing || self.creator.is_some() { return; }
        if k(Key::Z, cs) || k(Key::Y, ctrl) { self.travel(false); } if k(Key::Z, ctrl) { self.travel(true); }
        if ctx.memory(|m| m.has_focus(curves::canvas_id())) { return; } // the curve editor has the keyboard
        if k(Key::Delete, none) || k(Key::X, none) { self.delete_sel(); }
        if k(Key::A, ctrl) { self.sel = self.e.g.nodes[&self.cur].children.clone(); }
        if k(Key::D, ctrl) && !self.sel.is_empty() { let d = self.e.g.copy(&self.sel); self.paste(&d); }
        if k(Key::G, ctrl) { let s = self.sel.clone(); match self.e.g.collapse(&s) { Ok(c) => { self.sel = vec![c]; self.dirty = true; } Err(x) => self.toast(x) } }
        for ev in ctx.input(|i| i.events.clone()) { match ev { Event::Copy => self.copy(ctx), Event::Cut => { self.copy(ctx); self.delete_sel(); } Event::Paste(t) => self.paste(&t), _ => {} } }
        if k(Key::U, none) || k(Key::Backspace, none) { let (c, p) = (self.cur, self.e.g.nodes[&self.cur].parent); self.enter(p); if c != ROOT { self.sel = vec![c]; } }
        if k(Key::F, none) || k(Key::Home, none) { self.want_frame = true; }
        let one = self.sel.last().copied();
        if let Some(i) = one {
            if k(Key::Enter, none) { self.enter(i); } if k(Key::P, none) { self.viewer = Some(i); } if k(Key::E, none) && self.text_target(i) { self.text_node = Some(i); }
            if k(Key::F2, none) { self.rename = Some((i, self.e.g.nodes[&i].name.clone())); }
            if k(Key::B, none) { for i in self.sel.clone() { let n = self.e.g.nodes.get_mut(&i).unwrap(); n.bypass = !n.bypass; } self.dirty = true; }
            if k(Key::R, none) { self.toggle_display(i); }
        }
    }
    pub fn toggle_display(&mut self, i: NodeId) {
        let Some(n) = self.e.g.get(i) else { return }; let (on, p) = (!n.display, n.parent); let f = self.e.g.out_family(i, 0);
        if on && f == Some(Family::Image) { for c in self.e.g.nodes[&p].children.clone() { if self.e.g.out_family(c, 0) == f { self.e.g.nodes.get_mut(&c).unwrap().display = false; } } }
        self.e.g.nodes.get_mut(&i).unwrap().display = on; self.dirty = true;
    }
    fn open_dialog(&mut self) { if let Some(p) = rfd::FileDialog::new().add_filter("Loomen project", &["petd"]).pick_file() { self.ask(Pending::Open(p)); } }
    pub fn glass(&self, ui: &Ui, r: Rect, radius: f32) { theme::glass(ui.painter(), r, &self.theme, self.back, radius); }

    fn menu(&mut self, ui: &mut Ui) {
        Panel::top("menu").exact_size(38.0).frame(Frame::NONE.inner_margin(Margin::symmetric(14, 5))).show_separator_line(false).show(ui, |ui| {
            self.glass(ui, ui.max_rect().expand2(vec2(8.0, 1.0)), self.theme.radius);
            ui.horizontal_centered(|ui| {
                let (first, second, png) = brand(self.e.g.kit); let slot = Id::new(("logo", first, second));
                let logo = ui.data(|d| d.get_temp::<TextureHandle>(slot)).or_else(|| { let i = eframe::icon_data::from_png_bytes(png).ok()?; let t = ui.ctx().load_texture("logo", ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear))); ui.data_mut(|d| d.insert_temp(slot, t.clone())); Some(t) });
                if let Some(t) = logo { ui.add(Image::new((t.id(), vec2(24.0, 24.0)))); }
                if !first.is_empty() { ui.label(RichText::new(first).strong().color(self.theme.accent.c())); } if !second.is_empty() { ui.label(RichText::new(second).strong().color(self.theme.warning.c())); } ui.add_space(6.0);
                // The window is called the same.
                let title = format!("{first} {second}").trim().to_string(); let said = Id::new("window title"); if ui.data(|d| d.get_temp::<String>(said)).as_ref() != Some(&title) { ui.ctx().send_viewport_cmd(ViewportCommand::Title(title.clone())); ui.data_mut(|d| d.insert_temp(said, title)); }
                ui.menu_button("File", |ui| {
                    if ui.button("New...").clicked() { self.choosing = true; } if ui.button("Open...").clicked() { self.open_dialog(); } if ui.button("Save").clicked() { self.save(false); } if ui.button("Save as...").clicked() { self.save(true); }
                    ui.menu_button("Examples", |ui| for (i, (n, _)) in EXAMPLES.iter().enumerate() { if ui.button(*n).clicked() { self.ask(Pending::Example(i)); } });
                    ui.separator();
                    if ui.button("Import component...").clicked() && let Some(p) = rfd::FileDialog::new().add_filter("Component", &["petc"]).pick_file() { match std::fs::read_to_string(&p) { Ok(s) => self.paste(&s), Err(x) => self.toast(x.to_string()) } }
                    if ui.add_enabled(!self.sel.is_empty(), Button::new("Export selection...")).clicked() && let Some(p) = rfd::FileDialog::new().add_filter("Component", &["petc"]).set_file_name("component.petc").save_file() { let r = std::fs::write(&p, self.e.g.copy(&self.sel)); self.toast(match r { Ok(_) => format!("exported {}", p.display()), Err(x) => x.to_string() }); }
                    ui.menu_button("Add menu shows", |ui| for (k, n, h) in Kit::ALL { if ui.radio(self.e.g.kit == k, n).on_hover_text(h).clicked() { self.e.g.kit = k; self.dirty = true; } });
                    ui.separator(); if ui.button("Quit").clicked() { self.ask(Pending::Quit); }
                });
                ui.menu_button("Edit", |ui| { if ui.button("Undo").clicked() { self.travel(true); } if ui.button("Redo").clicked() { self.travel(false); } ui.separator(); if ui.button("Select all").clicked() { self.sel = self.e.g.nodes[&self.cur].children.clone(); } if ui.button("Delete").clicked() { self.delete_sel(); } });
                ui.menu_button("View", |ui| { ui.checkbox(&mut self.console, "Console (F4)"); ui.checkbox(&mut self.perf, "Performance"); let mut s = self.snap; if ui.checkbox(&mut s, "Snap to grid (Shift+Tab)").changed() { self.set_snap(s); } ui.checkbox(&mut self.editor.open, "Theme editor"); if ui.button("Frame all (F)").clicked() { self.sel.clear(); self.want_frame = true; } if ui.button("Full-screen output (F1)").clicked() { self.perform = true; ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(true)); } });
                ui.menu_button("Theme", |ui| { for t in Theme::load_all() { if ui.selectable_label(t.name == self.theme.name, &t.name).clicked() { let _ = Theme::save_active(&t.name); self.theme = t; } } ui.separator(); if ui.button("Customize...").clicked() { self.editor.open = true; } });
                ui.menu_button("Help", |ui| if ui.button("Shortcuts").clicked() { self.help = true; });
                ui.separator();
                let mut chain = vec![]; let mut c = self.cur; loop { chain.push(c); if c == ROOT { break; } c = self.e.g.nodes[&c].parent; } chain.reverse();
                for (i, c) in chain.into_iter().enumerate() { if i > 0 { ui.weak("/"); } let n = if c == ROOT { "root".to_string() } else { self.e.g.nodes[&c].name.clone() }; if ui.selectable_label(c == self.cur, n).clicked() { self.enter(c); } }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{:.0} fps", self.e.fps)).monospace());
                    let g = ui.label(RichText::new(&self.adapter).small().color(if self.software { self.theme.error.c() } else { self.theme.text_dim.c() })); g.on_hover_text(if self.software { "Software rendering: no GPU driver was found, so this will be slow." } else { "GPU in use. Start with --gpu high|low|NAME to choose another." });
                    let name = self.path.as_ref().and_then(|p| p.file_name()).map_or("untitled".into(), |n| n.to_string_lossy().to_string()); ui.weak(if self.unsaved() { format!("{name} *") } else { name });
                });
            });
        });
    }
    fn timeline(&mut self, ui: &mut Ui) {
        Panel::bottom("time").exact_size(46.0).frame(Frame::NONE.inner_margin(Margin::symmetric(14, 8))).show_separator_line(false).show(ui, |ui| {
            self.glass(ui, ui.max_rect().expand2(vec2(8.0, 5.0)), self.theme.radius);
            ui.horizontal_centered(|ui| {
                if ui.button("|<").on_hover_text("To start").clicked() { self.e.frame = self.e.g.timeline.start as f64; }
                if ui.add(Button::new(if self.e.playing { "Pause" } else { "Play" }).min_size(vec2(54.0, 22.0))).clicked() { self.e.playing = !self.e.playing; }
                let mut f = self.e.frame.floor(); if ui.add(DragValue::new(&mut f).prefix("frame ")).changed() { self.e.frame = f; }
                let (r, resp) = ui.allocate_exact_size(vec2((ui.available_width() - 430.0).max(60.0), 22.0), Sense::click_and_drag());
                let t = self.e.g.timeline.clone(); let len = (t.end - t.start).max(1) as f64;
                if let Some(p) = resp.interact_pointer_pos() { self.e.frame = t.start as f64 + ((p.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64 * len; }
                let p = ui.painter(); p.rect_filled(r, 6.0, self.theme.widget.c());
                let n = (r.width() / 60.0).max(1.0) as i64; for i in 0..=n { let x = r.left() + r.width() * i as f32 / n as f32; p.vline(x, r.bottom() - 5.0..=r.bottom(), Stroke::new(1.0, self.theme.text_dim.fade(0.5))); }
                let x = r.left() + (((self.e.frame - t.start as f64) / len).clamp(0.0, 1.0) as f32) * r.width(); p.rect_filled(Rect::from_min_max(r.min, pos2(x, r.bottom())), 6.0, self.theme.accent.fade(0.25)); p.vline(x, r.y_range(), Stroke::new(2.0, self.theme.accent.c()));
                let tl = &mut self.e.g.timeline; let mut ch = false;
                ch |= ui.add(DragValue::new(&mut tl.start).prefix("from ").range(-1_000_000..=tl.end)).changed(); ch |= ui.add(DragValue::new(&mut tl.end).prefix("to ").range(tl.start..=10_000_000)).changed();
                ch |= ui.add(DragValue::new(&mut tl.fps).suffix(" fps").range(1.0..=240.0)).changed(); ch |= ui.add(DragValue::new(&mut tl.bpm).suffix(" bpm").range(1.0..=400.0)).changed(); ch |= ui.checkbox(&mut tl.looping, "Loop").changed(); self.dirty |= ch;
            });
        });
        if !self.status.0.is_empty() && self.e.abs_time - self.status.1 < 5.0 { let r = ui.max_rect(); let g = ui.painter().layout(self.status.0.clone(), FontId::proportional(13.0), self.theme.text.c(), 600.0); let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - 70.0), g.size() + vec2(24.0, 14.0)); let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::new("toast"))); theme::glass(&p, b, &self.theme, self.back, 10.0); p.galley(b.min + vec2(12.0, 7.0), g, self.theme.text.c()); }
    }
    fn console_ui(&mut self, ui: &mut Ui) {
        Panel::bottom("console").default_size(180.0).resizable(true).frame(Frame::NONE.inner_margin(Margin::symmetric(16, 10))).show_separator_line(false).show(ui, |ui| {
            self.glass(ui, ui.max_rect().expand2(vec2(9.0, 6.0)), self.theme.radius);
            let h = ui.available_height() - 30.0;
            ScrollArea::vertical().max_height(h).min_scrolled_height(h).auto_shrink(false).stick_to_bottom(true).show_rows(ui, 16.0, self.e.log.len(), |ui, r| for (l, m) in &self.e.log[r] { ui.label(RichText::new(m).monospace().size(12.0).color(if *l == Level::Error { self.theme.error.c() } else { self.theme.text.c() })); });
            let r = ui.add(TextEdit::singleline(&mut self.input).hint_text("Python-style console, for example  op('noise1').par.period = 0.5").desired_width(f32::INFINITY).font(TextStyle::Monospace));
            if r.has_focus() { let (u, d) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown))); if u && self.hist > 0 { self.hist -= 1; self.input = self.history[self.hist].clone(); } if d && self.hist < self.history.len() { self.hist += 1; self.input = self.history.get(self.hist).cloned().unwrap_or_default(); } }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.input.trim().is_empty() { let s = std::mem::take(&mut self.input); let c = self.cur; let me = self.sel.last().copied().unwrap_or(c); self.e.console(me, &s); self.history.push(s); self.hist = self.history.len(); self.dirty = true; r.request_focus(); }
        });
    }
    pub fn window<'a>(&self, t: &str) -> Window<'a> { Window::new(t).frame(Frame::NONE.inner_margin(14)) }
    fn windows(&mut self, ctx: &Context) {
        if let Some(id) = self.text_node {
            let mut open = true; let n = &self.e.g.nodes[&id]; let title = format!("{}  ·  {}", n.name, n.ty.label);
            self.window("Text").id(Id::new("texted")).title_bar(false).default_size((ctx.content_rect().size() * 0.86).min(vec2(940.0, 680.0))).min_size([420.0, 260.0]).default_pos([64.0, 52.0]).resizable(true).show(ctx, |ui| {
                self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius);
                ui.horizontal(|ui| { ui.strong(title); ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if ui.button("Close").clicked() { open = false; } if self.has_curves(id) { let l = if self.curves.text { "Curves" } else { "Text" }; if ui.button(l).clicked() { self.curves.text = !self.curves.text; } } let n = &self.e.g.nodes[&id]; if !n.ty.text.is_empty() && ui.button("Template").on_hover_text("Replace with the starter template").clicked() { let t = n.ty.text.to_string(); let n = self.e.g.nodes.get_mut(&id).unwrap(); n.text = t; n.touched += 1; self.dirty = true; } }); });
                if self.has_curves(id) && !self.curves.text { self.curve_editor(ui, id); return; }
                self.code_editor(ui, id);
            });
            if !open { self.text_node = None; }
        }
        if let Some(id) = self.viewer {
            let mut open = true; let name = self.e.g.path(id);
            self.window("Viewer").id(Id::new("viewer")).title_bar(false).default_size([640.0, 420.0]).resizable(true).show(ctx, |ui| {
                self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius);
                ui.horizontal(|ui| { ui.strong(name); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Close").clicked() { open = false; }); });
                let r = ui.available_rect_before_wrap(); ui.allocate_rect(r, Sense::hover()); self.big_view(ui, r, Some(id), false);
            });
            if !open { self.viewer = None; }
        }
        if self.perf { let mut v: Vec<(NodeId, f32, u64)> = self.e.rt.iter().map(|(k, r)| (*k, r.ms, r.cooks)).collect(); v.sort_by(|a, b| b.1.total_cmp(&a.1)); let total: f32 = v.iter().map(|x| x.1).sum();
            self.window("Performance").id(Id::new("perf")).title_bar(false).default_width(360.0).show(ctx, |ui| { self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.horizontal(|ui| { ui.strong(format!("Cook time (CPU, nested)   {:.0} fps", self.e.fps)); if ui.button("Close").clicked() { self.perf = false; } }); ui.weak(format!("{} operators cooked, {total:.2} ms summed", v.len())); Grid::new("pg").striped(true).show(ui, |ui| for (k, ms, c) in v.into_iter().take(16) { if ui.link(self.e.g.path(k)).clicked() { let p = self.e.g.nodes[&k].parent; self.enter(p); self.sel = vec![k]; } ui.monospace(format!("{ms:.2} ms")); ui.weak(format!("{c} cooks")); ui.end_row(); }); }); }
        if self.help { self.window("Shortcuts").id(Id::new("help")).title_bar(false).show(ctx, |ui| { self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.strong("Shortcuts"); ui.label(KEYS); if ui.button("Close").clicked() { self.help = false; } }); }
        if self.choosing { let mut pick = None; let r = self.window("New project").id(Id::new("newproject")).title_bar(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| { self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.strong("What do you want to make?"); ui.add_space(6.0);
                for (k, n, h) in Kit::ALL { let b = ui.add(Button::new(RichText::new(n).size(17.0)).min_size(vec2(320.0, 34.0))); if b.clicked() { pick = Some(k); } ui.weak(h); ui.add_space(6.0); }
                if ui.button("Cancel").clicked() { self.choosing = false; } }); let _ = r;
            if ctx.input(|i| i.key_pressed(Key::Escape)) { self.choosing = false; } if let Some(k) = pick { self.choosing = false; self.ask(Pending::New(k)); } }
        if let Some(p) = self.pending.clone() { let mut act = 0; self.window("Unsaved").id(Id::new("unsaved")).title_bar(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| { self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.strong("This project has unsaved changes."); ui.horizontal(|ui| { if ui.button("Save").clicked() { act = 1; } if ui.button("Discard").clicked() { act = 2; } if ui.button("Cancel").clicked() { act = 3; } }); }); match act { 1 => if self.save(false) { self.pending = None; self.go(p); }, 2 => { self.pending = None; self.go(p); } 3 => self.pending = None, _ => {} } }
        if let Some((id, mut n)) = self.rename.take() { let mut done = false; self.window("Rename").id(Id::new("rename")).title_bar(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| { self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); let r = ui.text_edit_singleline(&mut n); if r.lost_focus() { done = true; } else { r.request_focus(); } }); if done { if !ctx.input(|i| i.key_pressed(Key::Escape)) { self.e.g.rename(id, &n); self.dirty = true; } } else { self.rename = Some((id, n)); } }
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && !self.close && { if self.dirty { self.commit(); } self.unsaved() } { ctx.send_viewport_cmd(ViewportCommand::CancelClose); self.pending = Some(Pending::Quit); }
        self.frame(ui, None);
        if self.close { ctx.send_viewport_cmd(ViewportCommand::Close); }
        ctx.request_repaint();
    }
    fn on_exit(&mut self) { self.e.audio.clear(); }
}
