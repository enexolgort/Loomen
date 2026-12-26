//! More panel widgets: their values and what they show. Drawing and mouse handling are in `ui/widgets.rs`.
use super::super::comp::{seed, sig};
use super::*;
use crate::graph::{Kind, fmt_num};

pub const KINDS: [&str; 17] = ["list_panel", "table_panel", "parameter_panel", "select_panel", "operator_viewer", "dropdown", "radio_buttons", "tabs", "number_box", "range_slider", "color_picker", "level_meter", "progress_bar", "signal_plot", "text_panel", "swatch", "separator"];
const MAX_ROWS: usize = 100_000;
/// A live parameter shown in a parameter panel. Colours and vectors arrive one number at a time.
#[derive(Clone, Debug)] pub struct ParamRow { pub node: NodeId, pub name: String, pub label: String, pub kind: Kind, pub value: Value, /// Driven by an expression, so only shown.
    pub locked: bool }
#[derive(Clone, Debug, Default)]
pub enum More {
    #[default] No,
    /// Rows to pick from. The live value is the chosen row (below zero: none) and the first visible row.
    List { rows: Arc<Table>, head: bool, line: f32 },
    /// Cells to pick from. The live value is row, first visible row, column. `edit` is the table to write to.
    Cells { rows: Arc<Table>, head: bool, line: f32, edit: Option<NodeId> },
    /// One of several choices; the live value is its number.
    Drop(Vec<String>), Radio(Vec<String>, bool), Tabs(Vec<String>, f32),
    Number { min: f32, max: f32, step: f32, whole: bool },
    /// Low and high end, as fractions of the range.
    Range { lo: f32, hi: f32 },
    /// Hue, saturation and brightness, all 0 to 1.
    Color, Swatch([f32; 4]),
    /// Name, level and recent peak of each bar, as fractions.
    Meter(Vec<(String, f32, f32)>), Progress(f32),
    Plot { sig: Arc<Signal>, range: Option<(f32, f32)> },
    Params(Vec<ParamRow>), View(NodeId), Text { text: String, left: bool }, Line,
}

fn table_at(e: &mut Engine, id: NodeId, p: &str) -> Option<(NodeId, Arc<Table>)> { let t = linked(e, id, p)?; if let Out::Data(d) = e.output(t, 0) { Some((t, d)) } else { None } }
fn grid(d: &Arc<Table>) -> Arc<Table> { if !d.is_text { return d.clone(); } Arc::new(Table::from_rows(d.text.lines().take(MAX_ROWS).map(|l| vec![l.to_string()]).collect())) }
/// Choices typed as words (or separated by commas), or the first column of a table.
fn items(e: &mut Engine, id: NodeId) -> Vec<String> {
    if let Some((_, t)) = table_at(e, id, "table") { return grid(&t).rows.iter().take(1000).map(|r| r.first().cloned().unwrap_or_default()).collect(); }
    let s = e.pstr(id, "items"); if s.contains(',') { s.split(',').map(|x| x.trim().to_string()).take(1000).collect() } else { s.split_whitespace().map(String::from).take(1000).collect() }
}
/// Panels inside a tabs component, in reading order.
fn pages(e: &Engine, id: NodeId) -> Vec<NodeId> { let g = &e.g; let mut v: Vec<NodeId> = g.get(id).map_or(vec![], |n| n.children.iter().copied().filter(|k| g.get(*k).is_some_and(|n| super::super::comp::panel_type(n.ty.ty))).collect()); v.sort_by(|a, b| { let (a, b) = (g.nodes[a].pos, g.nodes[b].pos); a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])) }); v }
fn page_names(e: &mut Engine, id: NodeId) -> Vec<String> { let named = items(e, id); pages(e, id).into_iter().enumerate().map(|(i, k)| named.get(i).cloned().unwrap_or_else(|| e.g.nodes[&k].name.clone())).collect() }
fn chosen(v: f32, n: usize) -> usize { (v.max(0.0) as usize).min(n.saturating_sub(1)) }

pub fn more(e: &mut Engine, id: NodeId, kind: &str, out: &Out) -> More {
    match kind {
        "list_panel" | "table_panel" => { let (src, rows) = table_at(e, id, "table").map_or((None, Arc::new(Table::default())), |(t, d)| (Some(t), grid(&d))); let (head, line) = (e.pnum(id, "header") > 0.5, e.pnum(id, "line").clamp(4.0, 400.0));
            if kind == "list_panel" { More::List { rows, head, line } } else { let edit = src.filter(|s| e.pnum(id, "edit") > 0.5 && e.g.get(*s).is_some_and(|n| n.ty.ty == "table")); More::Cells { rows, head, line, edit } } }
        "dropdown" => More::Drop(items(e, id)), "radio_buttons" => { let v = e.pstr(id, "direction") == "vertical"; More::Radio(items(e, id), v) } "tabs" => { let b = e.pnum(id, "bar").clamp(8.0, 200.0); More::Tabs(page_names(e, id), b) }
        "number_box" => More::Number { min: e.pnum(id, "min"), max: e.pnum(id, "max"), step: e.pnum(id, "step"), whole: e.pnum(id, "whole") > 0.5 },
        "range_slider" => More::Range { lo: e.pnum(id, "min"), hi: e.pnum(id, "max") }, "color_picker" => More::Color,
        "swatch" => More::Swatch(["r", "g", "b", "a"].map(|c| e.pnum(id, &format!("color{c}")))),
        "level_meter" => More::Meter(e.rt.get(&id).and_then(|r| r.state.as_ref()).and_then(|s| s.downcast_ref::<Meter>()).map_or(vec![], |m| m.bars.clone())),
        "progress_bar" => More::Progress(if let Out::Signal(s) = out { s.val("fraction").unwrap_or(0.0) } else { 0.0 }),
        "signal_plot" => { let sig = linked(e, id, "signal").and_then(|t| if let Out::Signal(s) = e.output(t, 0) { Some(s) } else { None }).unwrap_or_default(); let range = (e.pnum(id, "auto") < 0.5).then(|| (e.pnum(id, "min"), e.pnum(id, "max"))); More::Plot { sig, range } }
        "parameter_panel" => More::Params(rows(e, id)), "operator_viewer" => linked(e, id, "op").map_or(More::No, More::View),
        "text_panel" => { let left = e.pstr(id, "align") == "left"; let text = match table_at(e, id, "source") { Some((_, t)) => t.to_text().chars().take(20_000).collect(), None => e.pstr(id, "text").replace("\\n", "\n") }; More::Text { text, left } } "separator" => More::Line,
        _ => More::No,
    }
}
fn rows(e: &mut Engine, id: NodeId) -> Vec<ParamRow> {
    let Some(node) = linked(e, id, "op") else { return vec![] }; let (names, page) = (e.pstr(id, "names"), e.pstr(id, "page").to_lowercase()); let defs: Vec<_> = e.g.nodes[&node].params.iter().map(|p| (p.def.clone(), p.expr.is_some())).collect();
    let many = |g: &str| !g.is_empty() && defs.iter().filter(|d| d.0.group == g).count() > 1;
    defs.iter().enumerate().filter(|(_, (d, _))| (names.trim().is_empty() || super::gltf::glob(&names, &d.name)) && (page.trim().is_empty() || d.page.to_lowercase() == page.trim())).take(200).map(|(i, (d, locked))| ParamRow { node, name: d.name.clone(), label: if many(&d.group) { format!("{} {}", d.label, d.name.strip_prefix(d.group.as_str()).unwrap_or("")) } else { d.label.clone() }, kind: d.kind.clone(), value: e.param(node, i).unwrap_or_else(|_| d.default.clone()), locked: *locked }).collect()
}
/// Panels a widget shows inside itself, with their place relative to it.
pub fn inside(e: &mut Engine, id: NodeId, kind: &str, [w, h]: [f32; 2]) -> Option<Vec<(NodeId, [f32; 4])>> {
    match kind {
        "select_panel" => Some(linked(e, id, "panel").map(|t| (t, [0.0, 0.0, w, h])).into_iter().collect()),
        "tabs" => { let v = pages(e, id); let bar = e.pnum(id, "bar").clamp(8.0, 200.0).min(h); let k = chosen(e.rt.get(&id).map_or(0.0, |r| r.panel[0]), v.len()); Some(v.get(k).map(|t| (*t, [0.0, bar, w, (h - bar).max(1.0)])).into_iter().collect()) }
        _ => None,
    }
}

// ---------- values ----------
fn choice(cx: &mut Cx) -> Res {
    let id = cx.id; let n = if cx.ty.ty == "tabs" { page_names(cx.e, id).len() } else { items(cx.e, id).len() }; let v = cx.f("value"); let p = seed(cx, [v, 0.0]); if n == 0 { return Err(if cx.ty.ty == "tabs" { "put panels inside: each becomes a page".into() } else { "no choices yet: type some, or choose a table".into() }); }
    sig(vec![("value", chosen(p[0], n) as f32), ("count", n as f32)])
}
/// The chosen row or cell of a table comes out as data, under the headers if there are any.
fn pick(cx: &mut Cx) -> Res {
    let id = cx.id; let cells = cx.ty.ty == "table_panel"; let v = cx.f("row"); let first = cx.e.rt.get(&id).map_or(0.0, |r| r.panel[1]); let p = seed(cx, [v, first]); if cx.s("table").trim().is_empty() { return Err("choose a table".into()); }
    let (_, t) = table_at(cx.e, id, "table").ok_or_else(|| format!("'{}' holds no data", cx.s("table")))?; let t = grid(&t); let h = cx.b("header") as usize; let row = (p[0] >= 0.0).then(|| t.rows.get(p[0] as usize + h)).flatten(); let mut head = vec!["row".to_string()]; let mut body = vec![row.map_or(-1.0, |_| p[0].floor()).to_string()];
    if cells { let c = p[2].max(0.0) as usize; head.extend(["column".into(), "value".into()]); body.extend([if row.is_some() { c.to_string() } else { "-1".into() }, row.and_then(|r| r.get(c)).cloned().unwrap_or_default()]); }
    else { let n = t.cols(); for c in 0..n { head.push(if h > 0 { t.cell(0, c).unwrap_or("").to_string() } else { format!("col{}", c + 1) }); body.push(row.and_then(|r| r.get(c)).cloned().unwrap_or_default()); } }
    Ok(Out::Data(Arc::new(Table::from_rows(vec![head, body]))))
}
fn number_box(cx: &mut Cx) -> Res { let v = cx.f("value"); let p = seed(cx, [v, 0.0]); let (a, b) = (cx.f("min").min(cx.f("max")), cx.f("max").max(cx.f("min"))); let v = p[0].max(a).min(b); sig(vec![("value", if cx.b("whole") { v.round() } else { v })]) }
fn range_slider(cx: &mut Cx) -> Res {
    let (a, b) = (cx.f("min"), cx.f("max")); let u = |v: f32| if a == b { 0.0 } else { ((v - a) / (b - a)).clamp(0.0, 1.0) }; let v = [u(cx.f("low")), u(cx.f("high"))]; let p = seed(cx, v); let (l, h) = (p[0].min(p[1]).clamp(0.0, 1.0), p[0].max(p[1]).clamp(0.0, 1.0));
    let (l, h) = (a + (b - a) * l, a + (b - a) * h); sig(vec![("low", l), ("high", h), ("size", h - l), ("state", (p[2] > 0.5) as u8 as f32)])
}
pub fn to_hsv(c: [f32; 3]) -> [f32; 3] { let (r, g, b) = (c[0], c[1], c[2]); let (hi, lo) = (r.max(g).max(b), r.min(g).min(b)); let d = hi - lo; let h = if d <= 0.0 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 } / 6.0; [h, if hi > 0.0 { d / hi } else { 0.0 }, hi] }
pub fn to_rgb(c: [f32; 3]) -> [f32; 3] { [5.0, 3.0, 1.0].map(|n| { let k = (n + c[0] * 6.0).rem_euclid(6.0); c[2] - c[2] * c[1] * k.min(4.0 - k).clamp(0.0, 1.0) }) }
#[derive(Default)] struct Picked(Option<[f32; 3]>);
fn color_picker(cx: &mut Cx) -> Res {
    let c = cx.color("value"); let c3 = [c.x.clamp(0.0, 1.0), c.y.clamp(0.0, 1.0), c.z.clamp(0.0, 1.0)]; let mut st: Box<Picked> = cx.take(); let id = cx.id; let p = &mut cx.e.rt.entry(id).or_default().panel; if st.0 != Some(c3) { *p = to_hsv(c3); st.0 = Some(c3); } let v = to_rgb(*p); let h = *p; cx.put(st);
    sig(vec![("r", v[0]), ("g", v[1]), ("b", v[2]), ("a", c.w), ("hue", h[0]), ("saturation", h[1]), ("brightness", h[2])])
}
#[derive(Default)] struct Meter { bars: Vec<(String, f32, f32)>, at: u64 }
fn level_meter(cx: &mut Cx) -> Res {
    if cx.s("signal").trim().is_empty() { return Err("choose a signal".into()); } let id = cx.id; let t = linked(cx.e, id, "signal").ok_or_else(|| format!("no operator called '{}'", cx.s("signal")))?; let Out::Signal(s) = cx.e.output(t, 0) else { return Err(format!("'{}' has no channels", cx.s("signal"))) };
    let (a, b, db) = (cx.f("min"), cx.f("max"), cx.b("decibels")); let mut st: Box<Meter> = cx.take(); let fall = if st.at == cx.e.abs_frame { 0.0 } else { cx.e.dt * cx.f("fall").max(0.0) }; st.at = cx.e.abs_frame; let mut top = 0f32;
    let bars = s.ch.iter().take(64).map(|c| { let v = if s.sliced || db { c.v.iter().filter(|v| v.is_finite()).fold(0f32, |m, v| m.max(v.abs())) } else { c.v.last().copied().filter(|v| v.is_finite()).unwrap_or(0.0) }; top = top.max(v); let u = if db { (20.0 * v.max(1e-6).log10() + 60.0) / 60.0 } else if a == b { 0.0 } else { (v - a) / (b - a) }.clamp(0.0, 1.0); let old = st.bars.iter().find(|x| x.0 == c.name).map_or(0.0, |x| x.2 - fall); (c.name.clone(), u, old.max(u)) }).collect::<Vec<_>>();
    let r = sig(vec![("level", top), ("peak", bars.iter().fold(0f32, |m, b| m.max(b.2)))]); st.bars = bars; cx.put(st); r
}
fn progress_bar(cx: &mut Cx) -> Res { let (v, a, b) = (cx.f("value"), cx.f("min"), cx.f("max")); let u = if a == b || !v.is_finite() { 0.0 } else { ((v - a) / (b - a)).clamp(0.0, 1.0) }; sig(vec![("fraction", u)]) }
fn needs(cx: &mut Cx) -> Res { let (id, k) = (cx.id, if cx.ty.ty == "select_panel" { "panel" } else { "op" }); let p = cx.s(k); if p.trim().is_empty() { return Err(if k == "panel" { "choose a panel to show" } else { "choose an operator" }.into()); } let t = linked(cx.e, id, k).ok_or_else(|| format!("no operator called '{p}'"))?; if k == "panel" && !super::super::comp::panel_type(cx.e.g.nodes[&t].ty.ty) { return Err(format!("'{p}' is not a panel")); } Ok(Out::None) }
/// Text shown for a number, short but exact enough.
pub fn short(v: f32) -> String { fmt_num((v as f64 * 1000.0).round() / 1000.0) }

pub fn register(v: &mut Vec<OpDef>) {
    let bg = [0.13, 0.17, 0.22, 0.85]; let w = |ty, help, cook| def(C, ty, "Panel", help, cook).always(); let s = |ty, help, cook| w(ty, help, cook).gives(Family::Signal); let named = super::named;
    v.extend([
        named(w("list_panel", "A scrolling list of table rows to choose from. The chosen row comes out as data.", pick).gives(Family::Data).op("table", "Table").tog("header", "First row is a header", false).int("row", "Chosen row (-1 = none)", -1, -1, 100).f("line", "Row height", 24.0, 10.0, 80.0).panel_page(220.0, 240.0, bg), "List"),
        named(w("table_panel", "A scrolling grid of table cells to choose from, and to type into when editing is on. The chosen cell comes out as data.", pick).gives(Family::Data).op("table", "Table").tog("header", "First row is a header", true).tog("edit", "Edit cells", false).int("row", "Chosen row (-1 = none)", -1, -1, 100).f("line", "Row height", 24.0, 10.0, 80.0).panel_page(320.0, 240.0, bg), "Table"),
        named(w("parameter_panel", "Live controls for the parameters of another operator.", needs).op("op", "Operator").str("names", "Only parameters named", "").str("page", "Only page", "").panel_page(300.0, 220.0, bg), "Parameters"),
        named(w("select_panel", "Shows another panel inside this one, controls included.", needs).op("panel", "Panel").panel_page(300.0, 200.0, [0.0; 4]), "Select panel"),
        w("operator_viewer", "Shows the picture, plot, table or shape of any operator.", needs).op("op", "Operator").panel_page(240.0, 160.0, bg),
        s("dropdown", "A menu that opens to choose one item. Gives its number, from 0.", choice).str("label", "Label", "").str("items", "Items", "one two three").op("table", "Items from table").int("value", "Value", 0, 0, 20).panel_page(180.0, 32.0, bg),
        s("radio_buttons", "A row of buttons where one is always on. Gives its number, from 0.", choice).menu("direction", "Direction", "horizontal vertical").str("items", "Items", "one two three").op("table", "Items from table").int("value", "Value", 0, 0, 20).panel_page(240.0, 32.0, bg),
        s("tabs", "Shows one of the panels inside it at a time, chosen by tabs along the top.", choice).str("items", "Tab names (blank = panel names)", "").op("table", "Names from table").int("value", "Page", 0, 0, 20).f("bar", "Tab height", 30.0, 12.0, 80.0).panel_page(400.0, 300.0, [0.06, 0.08, 0.11, 0.8]),
        s("number_box", "A number to drag or type.", number_box).str("label", "Label", "").f("value", "Value", 0.0, 0.0, 1.0).f("min", "Minimum", 0.0, -100.0, 100.0).f("max", "Maximum", 1.0, -100.0, 100.0).f("step", "Change per pixel (0 = auto)", 0.0, 0.0, 1.0).tog("whole", "Whole numbers", false).panel_page(120.0, 32.0, bg),
        s("range_slider", "A slider with two handles, for a low and a high limit.", range_slider).str("label", "Label", "Range").f("low", "Low", 0.25, 0.0, 1.0).f("high", "High", 0.75, 0.0, 1.0).f("min", "Minimum", 0.0, -10.0, 10.0).f("max", "Maximum", 1.0, -10.0, 10.0).panel_page(220.0, 36.0, bg),
        s("color_picker", "A square of shades and a strip of hues to choose a colour from.", color_picker).color("value", "Value", [0.9, 0.4, 0.3, 1.0]).panel_page(220.0, 180.0, bg),
        s("level_meter", "Bars with falling peaks for the channels of a signal, such as sound.", level_meter).op("signal", "Signal").menu("direction", "Direction", "vertical horizontal").tog("decibels", "Decibels (60 below full)", false).f("min", "Minimum", 0.0, -1.0, 1.0).f("max", "Maximum", 1.0, 0.0, 10.0).f("fall", "Peak fall per second", 0.4, 0.0, 4.0).panel_page(120.0, 160.0, bg),
        s("progress_bar", "A bar that fills up with a value.", progress_bar).str("label", "Label", "").f("value", "Value", 0.5, 0.0, 1.0).f("min", "Minimum", 0.0, -10.0, 10.0).f("max", "Maximum", 1.0, -10.0, 10.0).panel_page(220.0, 24.0, bg),
        w("signal_plot", "Draws the channels of a signal as curves.", nothing).op("signal", "Signal").tog("auto", "Fit the values", true).f("min", "Minimum", -1.0, -10.0, 10.0).f("max", "Maximum", 1.0, -10.0, 10.0).panel_page(280.0, 140.0, bg),
        named(w("text_panel", "Several lines of text, wrapped to fit. Can show the contents of a data operator.", nothing).str("text", "Text (\\n starts a line)", "Text").op("source", "Text from").menu("align", "Align", "left center").panel_page(240.0, 100.0, [0.0; 4]), "Text block"),
        w("swatch", "A patch of plain colour.", nothing).color("color", "Color", [0.9, 0.4, 0.3, 1.0]).panel_page(60.0, 60.0, [0.0; 4]),
        w("separator", "A thin line between groups of controls.", nothing).panel_page(200.0, 8.0, [0.0; 4]),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*; use crate::graph::ROOT; use super::super::super::comp::{PanelItem, panel_layout};
    fn engine() -> Engine { Engine::new(crate::gpu::Gpu::headless().expect("tests need a GPU")) }
    fn add(e: &mut Engine, p: NodeId, ty: &str, n: &str) -> NodeId { e.g.create(p, ty, Some(n), [0.0, e.g.nodes.len() as f32]).unwrap() }
    fn set(e: &mut Engine, id: NodeId, n: &str, v: f64) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Num(v)), "no parameter {n}"); e.tick += 1; }
    fn txt(e: &mut Engine, id: NodeId, n: &str, v: &str) { assert!(e.g.get_mut(id).unwrap().set(n, Value::Str(v.into())), "no parameter {n}"); e.tick += 1; }
    fn val(e: &mut Engine, id: NodeId, n: &str) -> f32 { let Out::Signal(s) = e.output(id, 0) else { panic!("{:?}", e.error(id)) }; s.val(n).unwrap() }
    fn live(e: &mut Engine, id: NodeId, v: [f32; 3]) { e.rt.entry(id).or_default().panel = v; e.tick += 1; }
    fn only(e: &mut Engine, id: NodeId) -> PanelItem { panel_layout(e, id).remove(0) }

    #[test] fn choices_give_their_number() {
        let mut e = engine(); let d = add(&mut e, ROOT, "dropdown", "d"); assert_eq!(val(&mut e, d, "value"), 0.0); set(&mut e, d, "value", 1.0); assert_eq!(val(&mut e, d, "value"), 1.0); live(&mut e, d, [2.0, 0.0, 0.0]); assert_eq!(val(&mut e, d, "value"), 2.0); txt(&mut e, d, "items", "a b, c d"); assert_eq!(val(&mut e, d, "value"), 1.0, "fewer choices"); let More::Drop(v) = only(&mut e, d).more else { panic!() }; assert_eq!(v, ["a b", "c d"]);
        let t = add(&mut e, ROOT, "table", "t"); e.g.get_mut(t).unwrap().text = "p,1\nq,2\nr,3".into(); txt(&mut e, d, "table", "t"); assert_eq!(val(&mut e, d, "count"), 3.0);
    }
    #[test] fn tables_give_the_chosen_row_and_cell() {
        let mut e = engine(); let t = add(&mut e, ROOT, "table", "t"); e.g.get_mut(t).unwrap().text = "name,age\nann,30\nbob,40".into(); let l = add(&mut e, ROOT, "list_panel", "l"); txt(&mut e, l, "table", "t"); set(&mut e, l, "header", 1.0); let get = |e: &mut Engine, id| e.table_of(id).unwrap().rows.clone(); assert_eq!(get(&mut e, l), [["row", "name", "age"], ["-1", "", ""]]); live(&mut e, l, [1.0, 0.0, 0.0]); assert_eq!(get(&mut e, l)[1], ["1", "bob", "40"]); live(&mut e, l, [9.0, 0.0, 0.0]); assert_eq!(get(&mut e, l)[1][0], "-1");
        let c = add(&mut e, ROOT, "table_panel", "c"); txt(&mut e, c, "table", "t"); live(&mut e, c, [-1.0, 0.0, 0.0]); get(&mut e, c); live(&mut e, c, [0.0, 0.0, 1.0]); assert_eq!(get(&mut e, c), [["row", "column", "value"], ["0", "1", "30"]]); let More::Cells { edit, .. } = only(&mut e, c).more else { panic!() }; assert_eq!(edit, None); set(&mut e, c, "edit", 1.0); let More::Cells { edit, .. } = only(&mut e, c).more else { panic!() }; assert_eq!(edit, Some(t));
    }
    #[test] fn numbers_ranges_and_colours() {
        let mut e = engine(); let n = add(&mut e, ROOT, "number_box", "n"); set(&mut e, n, "max", 10.0); set(&mut e, n, "value", 3.4); assert!((val(&mut e, n, "value") - 3.4).abs() < 1e-6); set(&mut e, n, "whole", 1.0); live(&mut e, n, [99.0, 0.0, 0.0]); assert_eq!(val(&mut e, n, "value"), 10.0);
        let r = add(&mut e, ROOT, "range_slider", "r"); set(&mut e, r, "min", 10.0); set(&mut e, r, "max", 20.0); set(&mut e, r, "low", 12.0); set(&mut e, r, "high", 15.0); assert!((val(&mut e, r, "low") - 12.0).abs() < 1e-5 && (val(&mut e, r, "size") - 3.0).abs() < 1e-5); live(&mut e, r, [0.5, 1.0, 1.0]); assert_eq!((val(&mut e, r, "low"), val(&mut e, r, "high"), val(&mut e, r, "state")), (15.0, 20.0, 1.0));
        for c in [[1.0, 0.0, 0.0], [0.2, 0.7, 0.4], [0.1, 0.1, 0.9], [0.5; 3], [0.0; 3], [0.9, 0.2, 0.8]] { let d = to_rgb(to_hsv(c)); for i in 0..3 { assert!((c[i] - d[i]).abs() < 1e-5, "{c:?} {d:?}"); } } let c = add(&mut e, ROOT, "color_picker", "c"); assert!((val(&mut e, c, "g") - 0.4).abs() < 1e-5); live(&mut e, c, [1.0 / 3.0, 1.0, 1.0]); assert!(val(&mut e, c, "g") > 0.999 && val(&mut e, c, "r") < 1e-3);
        let p = add(&mut e, ROOT, "progress_bar", "p"); set(&mut e, p, "max", 2.0); assert_eq!(val(&mut e, p, "fraction"), 0.25);
    }
    #[test] fn meters_hold_their_peak() {
        let mut e = engine(); let s = add(&mut e, ROOT, "constant_signal", "s"); set(&mut e, s, "value0", 0.8); let m = add(&mut e, ROOT, "level_meter", "m"); txt(&mut e, m, "signal", "s"); set(&mut e, m, "fall", 1.0); e.step(0.1); assert!((val(&mut e, m, "level") - 0.8).abs() < 1e-6); set(&mut e, s, "value0", 0.2); e.step(0.1); assert!((val(&mut e, m, "level") - 0.2).abs() < 1e-6); let p = val(&mut e, m, "peak"); assert!((p - 0.7).abs() < 1e-4, "{p}"); let More::Meter(b) = only(&mut e, m).more else { panic!() }; assert_eq!(b.len(), 1);
    }
    #[test] fn parameters_of_another_operator() {
        let mut e = engine(); let g = add(&mut e, ROOT, "geometry", "g"); let p = add(&mut e, ROOT, "parameter_panel", "p"); txt(&mut e, p, "op", "g"); txt(&mut e, p, "names", "t? render"); e.g.get_mut(g).unwrap().param_mut("ty").unwrap().expr = Some("1+2".into()); e.tick += 1; let More::Params(v) = only(&mut e, p).more else { panic!() }; assert_eq!(v.iter().map(|r| (r.name.as_str(), r.locked)).collect::<Vec<_>>(), [("tx", false), ("ty", true), ("tz", false), ("render", false)]); assert_eq!(v[1].value, Value::Num(3.0)); assert_eq!(v[0].label, "Translate x");
        txt(&mut e, p, "names", ""); txt(&mut e, p, "page", "relations"); let More::Params(v) = only(&mut e, p).more else { panic!() }; assert_eq!(v.len(), 2);
    }
    #[test] fn panels_inside_panels() {
        let mut e = engine(); let a = add(&mut e, ROOT, "panel", "a"); let b = add(&mut e, a, "button", "b"); let t = add(&mut e, ROOT, "tabs", "t"); let one = add(&mut e, t, "panel", "one"); let s = add(&mut e, one, "slider", "s"); let two = add(&mut e, t, "select_panel", "two"); txt(&mut e, two, "panel", "/a");
        let ids = |e: &mut Engine| panel_layout(e, t).iter().map(|i| i.id).collect::<Vec<_>>(); assert_eq!(ids(&mut e), [t, one, s]); let v = panel_layout(&mut e, t); assert_eq!(v[1].rect, [0.0, 30.0, 400.0, 270.0]); let More::Tabs(n, _) = &v[0].more else { panic!() }; assert_eq!(n, &["one", "two"]); live(&mut e, t, [1.0, 0.0, 0.0]); assert_eq!(ids(&mut e), [t, two, a, b]); assert_eq!(val(&mut e, t, "value"), 1.0);
        // Panels showing each other end at a limit.
        let x = add(&mut e, a, "select_panel", "x"); txt(&mut e, x, "panel", "/t"); assert!(ids(&mut e).len() < 5001);
    }
}
