//! The widget driven by made-up keyboard and mouse events, one frame per call.
use super::complete::Nowhere;
use super::*;

const N: Modifiers = Modifiers::NONE; const C: Modifiers = Modifiers::CTRL; const S: Modifiers = Modifiers::SHIFT; const A: Modifiers = Modifiers::ALT;
struct Rig { ctx: Context, ed: Editor, t: f64, changed: bool, copied: String, ps: Vec<Problem>, size: Vec2, th: Theme, whole: bool, left: Vec<Event> }
impl Rig {
    fn new(ty: &str, text: &str) -> Rig {
        let mut ed = Editor::default(); ed.follow(7, ty, text); let mut r = Rig { ctx: Context::default(), ed, t: 0.0, changed: false, copied: String::new(), ps: vec![], size: vec2(700.0, 400.0), th: Theme::default(), whole: false, left: vec![] };
        for _ in 0..3 { r.go(vec![]); } assert!(focused(&r.ctx)); r
    }
    fn go(&mut self, mut events: Vec<Event>) {
        self.t += 0.05; let mut modifiers = N; for e in &events { if let Event::PointerButton { modifiers: m, .. } | Event::Key { modifiers: m, .. } = e { modifiers = *m; } } modifiers.command |= modifiers.ctrl; events.insert(0, Event::ModifiersChanged(modifiers));
        let inp = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size + vec2(40.0, 40.0))), time: Some(self.t), events, ..Default::default() };
        let (ed, th, ps, size, whole) = (&mut self.ed, &self.th, &self.ps, self.size, self.whole); let mut ch = false; let glass = Backdrop { tex: None, screen: Rect::ZERO }; let mut left = vec![];
        let mut o = self.ctx.run_ui(inp, |ui| { let r = Rect::from_min_size(pos2(20.0, 20.0), size); ch |= if whole { let mut c = ui.new_child(UiBuilder::new().max_rect(r)); ed.ui(&mut c, th, glass, &Nowhere, ps) } else { ed.canvas(ui, r, th, glass, &Nowhere, ps) }; left = ui.input(|i| i.events.clone()); });
        for c in &o.platform_output.commands { if let OutputCommand::CopyText(t) = c { self.copied = t.clone(); } } o.textures_delta.clear(); self.changed |= ch; self.left = left;
    }
    fn key(&mut self, key: Key, mut m: Modifiers) { m.command = m.ctrl; self.go(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: m }]); }
    fn typed(&mut self, t: &str) { for c in t.chars() { self.go(vec![Event::Text(c.into())]); } }
    fn text(&self) -> &str { self.ed.buf.text() }
    fn head(&self) -> usize { self.ed.buf.main().head }
    /// Screen position in the middle of a row, just at a column.
    fn at(&self, row: usize, col: usize) -> Pos2 { let font = FontId::monospace(self.ed.size); let (cw, rh) = self.ctx.fonts_mut(|f| (f.glyph_width(&font, '0'), (f.row_height(&font) * 1.22).round())); let gut = self.ed.buf.lines().to_string().len().max(3) as f32 * cw + 26.0; pos2(20.0 + gut + col as f32 * cw + 0.5, 24.0 + (row as f32 + 0.5) * rh) - self.ed.scroll }
    fn btn(&mut self, p: Pos2, pressed: bool, modifiers: Modifiers) { self.go(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers }]); }
    fn click(&mut self, p: Pos2, m: Modifiers) { self.go(vec![Event::PointerMoved(p)]); self.btn(p, true, m); self.btn(p, false, m); }
    fn sel(&self) -> &str { &self.text()[self.ed.buf.main().range()] }
}

#[test] fn typing_and_shortcuts() {
    let mut r = Rig::new("shader", "a\nb\n"); r.typed("let x"); assert_eq!(r.text(), "let xa\nb\n"); assert!(r.changed); r.key(Key::Enter, N); r.key(Key::Tab, N); assert_eq!(r.text(), "let x\n    a\nb\n"); r.key(Key::Slash, C); assert_eq!(r.text(), "let x\n    // a\nb\n"); r.key(Key::Z, C); r.key(Key::Z, C); r.key(Key::Y, C); r.key(Key::Z, C); assert_eq!(r.text(), "let x\na\nb\n");
    r.key(Key::ArrowUp, A); assert_eq!(r.text(), "a\nlet x\nb\n"); r.key(Key::ArrowDown, A | S); assert_eq!(r.text(), "a\na\nlet x\nb\n"); r.key(Key::K, C | S); assert_eq!(r.text(), "a\nlet x\nb\n"); r.key(Key::End, C); assert_eq!(r.head(), r.text().len()); r.key(Key::A, C); r.key(Key::Backspace, N); assert_eq!(r.text(), "");
}
#[test] fn slash_on_other_keyboards() { // French: Ctrl + the colon key; German: Ctrl + Shift + 7
    let mut r = Rig::new("shader", "a"); r.key(Key::Colon, C); assert_eq!(r.text(), "// a"); r.key(Key::Slash, C | S); assert_eq!(r.text(), "a");
}
#[test] fn accents_altgr_and_input_methods() {
    let mut r = Rig::new("shader", ""); let k = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers { ctrl: true, alt: true, command: true, ..N } };
    // AltGr seen as Ctrl+Alt: the key does nothing, the character is typed.
    for (key, t) in [(Key::Q, "@"), (Key::D, "€"), (Key::Z, "ż"), (Key::K, "ł")] { r.go(vec![k(key), Event::Text(t.into())]); } assert_eq!(r.text(), "@€żł"); r.go(vec![k(Key::Num8), Event::Text("[".into())]); assert_eq!(r.text(), "@€żł[]");
    r.key(Key::A, C); r.go(vec![Event::Ime(ImeEvent::Preedit { text: "´".into(), active_range_chars: None })]); assert!(r.text().starts_with('@')); r.go(vec![Event::Ime(ImeEvent::Preedit { text: String::new(), active_range_chars: None }), Event::Ime(ImeEvent::Commit("é".into()))]); assert_eq!(r.text(), "é"); r.go(vec![Event::Ime(ImeEvent::Commit("日本👍🏽".into()))]); r.key(Key::Backspace, N); assert_eq!(r.text(), "é日本");
    r.go(vec![Event::Key { key: Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: A }, Event::Text("z".into())]); assert!(r.ed.wrap); assert_eq!(r.text(), "é日本", "the letter of Alt+Z is not typed");
}
#[test] fn unknown_keys_are_left_for_the_app() { let mut r = Rig::new("shader", ""); r.key(Key::F4, N); assert!(r.left.iter().any(|e| matches!(e, Event::Key { key: Key::F4, .. }))); r.key(Key::F8, N); assert!(!r.left.iter().any(|e| matches!(e, Event::Key { key: Key::F8, .. }))); r.typed("x"); assert!(!r.left.iter().any(|e| matches!(e, Event::Text(_)))); assert!(r.ctx.text_edit_focused(), "the app sees a focused text field"); }
#[test] fn mouse_selection() {
    let t = "let foo = bar;\nsecond line\nthird"; let mut r = Rig::new("shader", t); r.click(r.at(1, 3), N); assert_eq!(r.head(), 18); r.click(r.at(2, 2), S); assert_eq!(r.sel(), "ond line\nth"); r.t += 1.0;
    let p = r.at(0, 5); r.click(p, N); r.btn(p, true, N); assert_eq!(r.sel(), "foo"); r.go(vec![Event::PointerMoved(r.at(0, 11))]); assert_eq!(r.sel(), "foo = bar", "dragging after a double click goes by words"); r.btn(r.at(0, 11), false, N); r.t += 1.0;
    r.click(p, N); r.click(p, N); r.btn(p, true, N); assert_eq!(r.sel(), "let foo = bar;\n"); r.btn(p, false, N); r.t += 1.0;
    r.btn(r.at(0, 4), true, N); r.go(vec![Event::PointerMoved(r.at(1, 6))]); r.go(vec![Event::PointerMoved(r.at(1, 6))]); r.btn(r.at(1, 6), false, N); assert_eq!(r.sel(), "foo = bar;\nsecond"); r.t += 1.0; r.click(r.at(0, 0), N); r.t += 1.0; r.click(r.at(1, 0), A); r.typed("x"); assert!(r.text().starts_with("xlet") && r.text().contains("\nxsecond")); r.t += 1.0; r.click(pos2(30.0, r.at(1, 0).y), N); assert_eq!(r.sel(), "xsecond line\n", "line numbers select lines");
}
#[test] fn clipboard_goes_through_egui() { let mut r = Rig::new("shader", "ab\ncd"); r.go(vec![Event::Copy]); assert_eq!(r.copied, "ab\n"); r.go(vec![Event::Cut]); assert_eq!(r.text(), "cd"); r.go(vec![Event::Paste("ab\n".into())]); assert_eq!(r.text(), "ab\ncd"); }
#[test] fn suggestions_help_without_getting_in_the_way() {
    let mut r = Rig::new("shader", ""); r.typed("smo"); assert!(r.ed.pop.is_some()); r.key(Key::Tab, N); assert_eq!(r.text(), "smoothstep()"); assert_eq!(r.head(), 11); r.typed("1)"); assert_eq!(r.text(), "smoothstep(1)"); r.key(Key::Enter, N); r.typed("return"); assert!(r.ed.pop.is_none(), "a finished word has no list"); r.key(Key::Enter, N); assert!(r.text().ends_with("return\n"));
    r.typed("cla"); r.key(Key::Escape, N); assert!(r.ed.pop.is_none()); r.key(Key::Enter, N); assert!(r.text().ends_with("cla\n")); r.typed("// cla"); assert!(r.ed.pop.is_none(), "none in comments"); r.key(Key::Enter, N); r.key(Key::Space, C); assert!(r.ed.pop.is_some()); r.key(Key::ArrowDown, N); r.key(Key::ArrowDown, N); assert_eq!(r.ed.pop.as_ref().unwrap().sel, 2); r.key(Key::ArrowLeft, N); assert!(r.ed.pop.is_none());
    r.key(Key::End, C); r.typed("cla"); r.go(vec![]); let p = r.ed.pop.as_ref().unwrap().rect.min + vec2(60.0, 14.0); r.click(p, N); r.go(vec![]); assert!(r.text().ends_with("clamp()"), "{}", r.text()); assert!(focused(&r.ctx), "clicking a suggestion keeps the keyboard"); r.typed("1"); assert!(r.text().ends_with("clamp(1)"));
}
#[test] fn escape_goes_one_step_at_a_time() { let mut r = Rig::new("shader", "a a a"); r.whole = true; r.go(vec![]); r.key(Key::F, C); r.go(vec![]); assert!(r.ed.find.is_some()); r.click(r.at(1, 0), N); r.key(Key::A, C); r.key(Key::Escape, N); assert!(r.ed.find.is_some()); r.key(Key::Escape, N); assert!(r.ed.find.is_none()); r.key(Key::Escape, N); assert!(focused(&r.ctx), "Escape keeps the keyboard in the text"); }
#[test] fn finding() {
    let mut r = Rig::new("shader", "foo bar\nFoo bar\nfoo"); r.whole = true; r.go(vec![]); r.key(Key::F, C); r.go(vec![]); r.go(vec![]); assert!(focused(&r.ctx)); r.typed("foo"); assert_eq!(r.text(), "foo bar\nFoo bar\nfoo"); assert_eq!(r.sel(), "foo"); r.key(Key::Enter, N); assert_eq!(r.ed.buf.main().min(), 8); r.key(Key::F3, N); assert_eq!(r.ed.buf.main().min(), 16); r.key(Key::F3, N); assert_eq!(r.ed.buf.main().min(), 0); r.key(Key::F3, S); assert_eq!(r.ed.buf.main().min(), 16);
    r.key(Key::H, C); r.go(vec![]); r.ed.find.as_mut().unwrap().with = "x".into(); r.ed.replace_hit(false); assert_eq!(r.text(), "foo bar\nFoo bar\nx"); r.ed.replace_hit(true); assert_eq!(r.text(), "x bar\nx bar\nx"); r.key(Key::Escape, N); r.go(vec![]); r.key(Key::Z, C); assert_eq!(r.text(), "foo bar\nFoo bar\nx");
    r.key(Key::G, C); r.go(vec![]); r.typed("2:5"); r.key(Key::Enter, N); r.go(vec![]); assert_eq!(r.head(), 12); r.typed("!"); assert_eq!(r.text(), "foo bar\nFoo !bar\nx");
}
#[test] fn errors_can_be_visited() {
    let mut r = Rig::new("shader", "a\nbbb\n\nc"); r.whole = true; r.ps = complete::problems("error: bad\n   at line 2:2\n2 │ bbb\n  │  ^ no"); r.ps.push(Problem { line: Some(4), col: 0, len: 0, msg: "x".into() }); r.ps.push(Problem { line: Some(900), col: 7, len: 90, msg: "far".into() }); r.ps.push(Problem { line: None, col: 0, len: 0, msg: "none".into() });
    r.go(vec![]); r.key(Key::F8, N); assert_eq!(r.head(), 3); r.key(Key::F8, N); assert_eq!(r.head(), 7); r.key(Key::F8, S); assert_eq!(r.head(), 3); r.click(pos2(40.0, 20.0 + 400.0 - 3.0 * 26.0), N); assert!(r.head() == 3 || r.head() == 7 || r.head() == 8);
}
#[test] fn scrolling_follows_the_cursor() {
    let t: String = (0..500).map(|i| format!("line {i}\n")).collect(); let mut r = Rig::new("shader", &t); r.key(Key::End, C); r.go(vec![]); let y = r.at(500, 0).y; assert!(y > 20.0 && y < 420.0, "{y}"); r.key(Key::Home, C); assert_eq!(r.ed.scroll, Vec2::ZERO); r.key(Key::PageDown, N); assert!(r.ed.scroll.y > 50.0); r.key(Key::Home, C); r.typed(&"w".repeat(150)); assert!(r.ed.scroll.x > 100.0); let x = r.at(0, 150).x; assert!(x < 720.0 && x > 100.0, "{x}"); r.key(Key::Home, N); assert_eq!(r.ed.scroll.x, 0.0);
    r.key(Key::Z, A); r.go(vec![]); assert!(r.ed.rows.len() > r.ed.buf.lines()); assert_eq!(r.ed.scroll.x, 0.0); r.key(Key::ArrowDown, N); assert!(r.head() > 20 && r.head() < 150, "down goes one row, not one line");
    r.btn(r.at(1, 1), true, N); for _ in 0..30 { r.go(vec![Event::PointerMoved(pos2(200.0, 700.0))]); r.go(vec![Event::PointerMoved(pos2(201.0, 700.0))]); } assert!(r.ed.scroll.y > 200.0, "dragging below the text scrolls"); r.btn(pos2(200.0, 700.0), false, N);
}
#[test] fn text_size() { let mut r = Rig::new("shader", "a"); r.key(Key::Plus, C); r.key(Key::Equals, C); assert!(r.ed.size > 16.0); assert_eq!(r.ctx.zoom_factor(), 1.0, "the app itself does not zoom"); r.key(Key::Minus, C); r.key(Key::Num0, C); assert_eq!(r.ed.size, 13.5); }
#[test] fn follows_changes_made_elsewhere() {
    let mut r = Rig::new("shader", "one\ntwo\nthree"); r.click(r.at(2, 2), N); assert_eq!(r.head(), 10); r.changed = false; r.ed.follow(7, "shader", "zero\none\ntwo\nthree"); r.go(vec![]); assert_eq!(r.head(), 15); assert!(!r.changed, "following is not an edit"); r.key(Key::Z, C); assert_eq!(r.text(), "one\ntwo\nthree"); r.ed.follow(8, "on_frame", "x"); assert_eq!((r.text(), r.ed.buf.lang), ("x", Lang::Py)); r.go(vec![]);
}
#[test] fn windows_line_endings_survive() { let mut r = Rig::new("table", "a\tb\r\nc\td\r\n"); r.key(Key::End, N); r.key(Key::Tab, N); r.typed("é"); assert_eq!(r.ed.text(), "a\tb\té\r\nc\td\r\n"); }
#[test] fn odd_text_and_tiny_windows_draw() {
    for t in ["", "\n\n", "\t\tx\ty", "👨‍👩‍👧 e\u{301} 한글 \u{200f}עברית", "a\r\nb", &"x ".repeat(4000), &"é".repeat(3000), "\u{0}\u{7f}\u{feff}"] { for s in [vec2(700.0, 400.0), vec2(120.0, 60.0), vec2(5.0, 5.0)] { let mut r = Rig { size: s, ..Rig::new("text", t) }; r.ps = vec![Problem { line: Some(1), col: 3, len: 50, msg: "é".into() }]; for w in [false, true] { r.ed.wrap = w; r.go(vec![]); for k in [Key::End, Key::ArrowRight, Key::ArrowUp, Key::PageDown, Key::ArrowLeft] { r.key(k, S); } if s.x > 60.0 { r.click(r.at(0, 5), N); r.typed("(é"); } } } }
}
#[test] fn five_thousand_lines_stay_smooth() {
    let t = include_str!("../../shaders/prelude.wgsl").repeat(70); let mut r = Rig::new("shader", &t); let ms = |r: &mut Rig, f: &dyn Fn(&mut Rig)| { let s = std::time::Instant::now(); for _ in 0..20 { f(r); } s.elapsed().as_secs_f32() * 50.0 }; let idle = ms(&mut r, &|r| r.go(vec![])); r.key(Key::End, C); let typing = ms(&mut r, &|r| r.typed("x")); let rev = r.ed.marks.rev; r.go(vec![]); assert_eq!(r.ed.marks.rev, rev); println!("{} lines: {idle:.1} ms idle, {typing:.1} ms per typed letter", r.ed.buf.lines()); assert!(idle < 30.0 && typing < 120.0, "{idle} {typing}");
}

// ----- inside the app -----
/// One test at a time talks to the GPU: the Vulkan loader can crash when many threads start and stop it at once.
pub fn gpu_turn() -> std::sync::MutexGuard<'static, ()> { static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(()); ONE.lock().unwrap_or_else(|e| e.into_inner()) }
/// `_turn` comes last so that it is given up after the engine is gone.
struct Whole { app: App, ctx: Context, t: f64, id: NodeId, _turn: std::sync::MutexGuard<'static, ()> }
impl Whole {
    fn new(script: &str, op: &str) -> Whole {
        let _turn = gpu_turn(); let e = Engine::new(crate::gpu::Gpu::headless().unwrap()); let rend = Arc::new(egui::mutex::RwLock::new(egui_wgpu::Renderer::new(&e.gpu.device, wgpu::TextureFormat::Rgba8Unorm, Default::default()))); let mut app = App::new(e, rend, "test".into(), false);
        app.theme = Theme::default(); app.e.run(ROOT, script).unwrap(); app.commit(); app.edit(Some(op)); let id = app.text_node.unwrap(); let mut w = Whole { app, ctx: Context::default(), t: 0.0, id, _turn }; for _ in 0..4 { w.go(vec![]); } w
    }
    fn go(&mut self, mut events: Vec<Event>) {
        self.t += 0.05; let mut modifiers = N; for e in &events { if let Event::Key { modifiers: m, .. } | Event::PointerButton { modifiers: m, .. } = e { modifiers = *m; } } events.insert(0, Event::ModifiersChanged(modifiers));
        let inp = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))), time: Some(self.t), events, ..Default::default() }; let app = &mut self.app; let mut o = self.ctx.run_ui(inp, |ui| app.frame(ui, Some(0.02))); o.textures_delta.clear();
    }
    fn key(&mut self, key: Key, mut m: Modifiers) { m.command = m.ctrl; self.go(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: m }]); }
    fn typed(&mut self, t: &str) { for c in t.chars() { self.go(vec![Event::Text(c.into())]); } }
    fn text(&self) -> String { self.app.e.g.nodes[&self.id].text.clone() }
}
#[test] fn the_app_leaves_the_keyboard_to_the_editor() {
    let mut w = Whole::new("op('/').create('shader', 's')", "/s"); assert!(focused(&w.ctx)); let first = w.text(); let nodes = w.app.e.g.nodes.len(); w.app.sel = vec![w.id];
    for (k, m) in [(Key::X, N), (Key::B, N), (Key::F, N), (Key::N, C), (Key::O, C), (Key::Space, C), (Key::Escape, N), (Key::Tab, N), (Key::Backspace, N), (Key::U, N), (Key::Plus, N), (Key::G, C), (Key::Escape, N), (Key::Q, C | A), (Key::S, C | A)] { w.key(k, m); w.go(vec![]); } assert_eq!(w.app.e.g.nodes.len(), nodes); assert!(w.app.pending.is_none() && w.app.creator.is_none() && w.app.e.playing && w.app.text_node == Some(w.id)); assert!(!w.app.e.g.nodes[&w.id].bypass); assert_eq!(w.text(), first);
    let undo = w.app.undo.len(); w.typed("// hi "); assert!(w.text().starts_with("// hi ")); assert!(w.app.dirty); assert_eq!(w.app.undo.len(), undo, "no project step while typing"); w.key(Key::Z, C); w.key(Key::Z, C); assert_eq!(w.text(), first); w.typed("//"); w.key(Key::F4, N); assert!(w.app.console);
    w.key(Key::Q, C); assert!(w.app.pending.is_some(), "Ctrl+Q asks about text that was just typed"); w.app.pending = None;
}
#[test] fn project_undo_and_scripts_reach_the_editor() {
    let mut w = Whole::new("op('/').create('shader', 's')", "/s"); let first = w.text(); w.key(Key::End, C); w.typed("//x"); w.ctx.memory_mut(|m| m.stop_text_input()); w.go(vec![]); w.go(vec![]); assert!(w.text().ends_with("//x")); assert_eq!(w.app.code.text(), w.text()); w.app.travel(true); w.go(vec![]); assert_eq!(w.text(), first); assert_eq!(w.app.code.text(), first);
    w.app.e.run(ROOT, "op('/s').text = '// new'").unwrap(); w.go(vec![]); assert_eq!(w.app.code.text(), "// new");
}
#[test] fn broken_shaders_stay_editable_and_say_where() {
    let mut w = Whole::new("op('/').create('shader', 's')", "/s"); w.key(Key::A, C); w.typed("fn image(uv: vec2f) -> vec4f {"); w.key(Key::Enter, N); w.typed("return nope;"); w.go(vec![]); let e = w.app.e.error(w.id).unwrap_or("").to_string(); assert_eq!(complete::problems(&e)[0].line, Some(2), "{e}"); w.key(Key::Home, C); w.key(Key::F8, N); assert_eq!(w.app.code.buf.line_of(w.app.code.buf.main().head), 1);
    for _ in 0.."nope".len() { w.key(Key::Delete, N); } w.typed("vec4f(1.0)"); w.go(vec![]); assert_eq!(w.app.e.error(w.id), None, "{}", w.text());
}
#[test] fn dragging_selects_and_does_not_move_the_window() {
    let mut w = Whole::new("op('/').create('shader', 's')", "/s"); let at = |w: &Whole| w.ctx.memory(|m| m.area_rect(Id::new(crate::ui::apart::door("text", 0)))).unwrap(); let r = at(&w); assert!(r.width() > 800.0, "{r:?}"); let b = |p: Pos2, pressed| vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: N }]; let c = r.center(); w.go(vec![Event::PointerMoved(c)]); w.go(b(c - vec2(200.0, 80.0), true)); w.go(vec![Event::PointerMoved(c)]); w.go(vec![Event::PointerMoved(c + vec2(10.0, 30.0))]); w.go(b(c + vec2(10.0, 30.0), false)); w.go(vec![]); assert_eq!(at(&w), r); assert!(!w.app.code.buf.main().is_empty());
}
#[test] fn code_kept_in_a_text_operator_shows_the_shader_errors() {
    let w = Whole::new("t = op('/').create('text', 't')\nt.text = 'fn image(uv: vec2f) -> vec4f {\\n return nope;\\n}'\ns = op('/').create('shader', 's')\ns.par.source = 't'", "/t"); let a = Around { e: &w.app.e, id: w.id, lang: Lang::Wgsl }; assert!(a.ops().iter().any(|o| o.0 == "s")); assert_eq!(w.app.code.buf.lang, Lang::Wgsl); let s = w.app.e.g.resolve(ROOT, "/s").unwrap(); assert_eq!(complete::problems(w.app.e.error(s).unwrap())[0].line, Some(2)); let a = Around { e: &w.app.e, id: s, lang: Lang::Wgsl }; assert!(a.prelude().contains("fn value_() -> vec4f")); assert!(a.params("").iter().any(|p| p.0 == "value0") && !a.params("").iter().any(|p| p.0 == "source"));
}
#[test] fn keyframes_and_other_text_still_open() { for (ty, l) in [("table", Lang::Table), ("on_frame", Lang::Py), ("shader_material", Lang::Wgsl), ("template_text", Lang::Template), ("text", Lang::Plain)] { let w = Whole::new(&format!("op('/').create('{ty}', 's')"), "/s"); assert_eq!(w.app.code.buf.lang, l); } let mut w = Whole::new("op('/').create('keyframe', 's')", "/s"); assert!(!focused(&w.ctx)); w.app.curves.text = true; w.go(vec![]); w.go(vec![]); w.go(vec![]); assert!(focused(&w.ctx)); w.typed("#"); assert!(w.text().starts_with("##")); }

/// Pictures of the editor in use, to look at: `cargo test pictures -- --ignored`, written to the folder in PETD_SHOTS.
#[test] #[ignore] fn pictures() {
    let dir = std::env::var("PETD_SHOTS").expect("set PETD_SHOTS to a folder"); let light = Theme::presets().into_iter().find(|t| !t.dark).unwrap();
    let shot = |w: &mut Whole, name: &str| {
        let ctx = Context::default(); w.ctx = ctx.clone(); let fmt = wgpu::TextureFormat::Rgba8Unorm; let rend = Arc::new(egui::mutex::RwLock::new(egui_wgpu::Renderer::new(&w.app.e.gpu.device, fmt, Default::default()))); w.app.rend = rend.clone(); w.app.texs.clear(); w.app.applied = None; let pop = w.app.code.pop.take(); let find = w.app.code.find.take(); let mut held = Some((pop, find));
        let target = w.app.e.gpu.texture(1500, 900, fmt); let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [1500, 900], pixels_per_point: 1.0 };
        for k in 0..30 { if k == 27 { let (p, f) = held.take().unwrap(); w.app.code.pop = p; w.app.code.find = f; } w.t += 0.02; let inp = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))), time: Some(w.t), ..Default::default() }; let app = &mut w.app; let mut o = ctx.run_ui(inp, |ui| app.frame(ui, Some(0.02))); let prims = ctx.tessellate(std::mem::take(&mut o.shapes), 1.0); let g = &mut app.e.gpu; let (d, q) = (g.device.clone(), g.queue.clone()); let mut r = rend.write();
            for (id, ds) in &o.textures_delta.set { for x in ds.iter() { r.update_texture(&d, &q, *id, x); } } let cb = r.update_buffers(&d, &q, g.enc(), &prims, &sd); q.submit(cb);
            { let mut rp = g.enc().begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &target.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], ..Default::default() }).forget_lifetime(); r.render(&mut rp, &prims, &sd); } g.flush(); o.textures_delta.clear(); }
        let px = w.app.e.gpu.read_rgba8(&target).unwrap(); image::save_buffer(format!("{dir}/{name}.png"), &px, 1500, 900, image::ColorType::Rgba8).unwrap();
    };
    let mut w = Whole::new(include_str!("playground.py"), "/my_shader"); w.app.code.buf.click(260, false); w.key(Key::End, N); w.key(Key::Enter, N); w.typed("let k = smo"); shot(&mut w, "suggest"); w.app.theme = light.clone(); shot(&mut w, "suggest-light"); drop(w);
    let mut w = Whole::new(include_str!("playground.py"), "/my_shader"); let p = w.app.code.text().find("rings").unwrap(); w.app.code.buf.click(p + 60, false); let p = w.app.code.text().find("let rings").unwrap() + 5; w.app.code.buf.click(p, false); for _ in 0..3 { w.key(Key::D, C); } w.app.code.open_find(false); w.app.code.find.as_mut().unwrap().focus = false; shot(&mut w, "cursors"); drop(w);
    let mut w = Whole::new("o = op('/').create('on_frame', 's')\no.text = '# Move the noise\\ndef onFrame(frame):\\n    n = op(\\'noise1\\')\\n    n.par.period = 0.5 + sin(absTime.seconds) * 0.2\\n    print(f\\'frame {frame} of {timeline.end}\\', [1, 2.5, None])\\n    return x +\\n'", "/s"); w.key(Key::End, C); w.app.code.help = false; shot(&mut w, "script"); w.app.code.help = true; shot(&mut w, "shortcuts"); w.app.theme = light; w.app.code.help = false; shot(&mut w, "script-light");
}
