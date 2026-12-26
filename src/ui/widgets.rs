//! Drawing and mouse handling of the newer panel widgets. Everything here works on plain values, so it can be tested without a window.
use super::*;
use crate::ops::comp::PanelItem;
use crate::ops::comp_more::widgets::{More, ParamRow, short, to_rgb};

/// What a widget wants done to the project.
#[derive(Clone, Debug, PartialEq)] pub enum Act { Param(NodeId, String, Value), Pulse(NodeId, String), Cell(NodeId, usize, usize, String) }
pub struct Look { pub bg: Color32, pub fg: Color32, pub rad: f32, pub font: f32, pub k: f32, pub live: bool }
fn rgb(c: [f32; 3]) -> Color32 { let f = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8; Color32::from_rgb(f(c[0]), f(c[1]), f(c[2])) }
impl Look {
    fn line(&self) -> Stroke { Stroke::new(1.0, self.fg.gamma_multiply(0.35)) }
    fn font(&self) -> FontId { FontId::proportional((self.font * self.k).max(1.0)) }
    fn words(&self, p: &Painter, r: Rect, a: Align2, t: &str, c: Color32) { let pad = 6.0 * self.k; let q = r.shrink2(vec2(pad, 0.0)); p.with_clip_rect(r.intersect(p.clip_rect())).text(a.pos_in_rect(&q), a, t.chars().take(300).collect::<String>(), self.font(), c); }
    fn back(&self, p: &Painter, r: Rect) { p.rect(r, self.rad, self.bg, self.line(), StrokeKind::Inside); }
}
/// How far the wheel moved over a widget, in rows, and the first row to show afterwards.
fn scroll(ui: &Ui, r: Rect, first: f32, rows: usize, fit: f32, line: f32, l: &Look) -> f32 {
    let most = (rows as f32 - fit).max(0.0); let over = l.live && ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| r.contains(m)) && ui.rect_contains_pointer(r); let by = if over { ui.input(|i| i.smooth_scroll_delta().y) / line } else { 0.0 }; (first - by).clamp(0.0, most)
}
/// The bar at the right of a long list. Returns the first row when dragged.
fn bar(ui: &mut Ui, p: &Painter, r: Rect, first: f32, rows: usize, fit: f32, id: Id, l: &Look) -> Option<f32> {
    if rows as f32 <= fit { return None; } let w = 8.0 * l.k; let t = Rect::from_min_max(pos2(r.right() - w, r.top()), r.max); let h = (t.height() * fit / rows as f32).max(12.0 * l.k).min(t.height()); let most = rows as f32 - fit; let y = t.top() + (t.height() - h) * (first / most).clamp(0.0, 1.0);
    let g = Rect::from_min_size(pos2(t.left(), y), vec2(w, h)).shrink(1.5 * l.k); let s = l.live.then(|| ui.interact(t, id.with("bar"), Sense::click_and_drag())); p.rect_filled(g, 3.0 * l.k, l.fg.gamma_multiply(if s.as_ref().is_some_and(|s| s.hovered() || s.dragged()) { 0.7 } else { 0.35 }));
    let m = s.filter(|s| s.is_pointer_button_down_on())?.interact_pointer_pos()?; Some(((m.y - t.top() - h * 0.5) / (t.height() - h).max(1.0)).clamp(0.0, 1.0) * most)
}
/// Draw one widget into `q`, let the mouse change its live value `v`, and report what else it asks for.
pub fn widget(ui: &mut Ui, p: &Painter, q: Rect, it: &PanelItem, id: Id, l: &Look, v: &mut [f32; 3]) -> Vec<Act> {
    let mut acts = vec![]; let sel = l.fg.gamma_multiply(0.45); let press = |ui: &mut Ui, r: Rect, key: Id, s: Sense| if l.live { Some(ui.interact(r, key, s)) } else { None };
    match &it.more {
        More::No | More::View(_) => l.back(p, q),
        More::List { rows, head, line } | More::Cells { rows, head, line, .. } => {
            let cells = matches!(it.more, More::Cells { .. }); let edit = if let More::Cells { edit, .. } = &it.more { *edit } else { None }; l.back(p, q); let h = line * l.k; let top = if *head { h } else { 0.0 }; let body = Rect::from_min_max(pos2(q.left(), q.top() + top), q.max).shrink(1.0); let off = *head as usize; let n = rows.rows.len().saturating_sub(off); let fit = body.height() / h; let cols = rows.cols().clamp(1, 64);
            v[1] = scroll(ui, body, if v[1].is_finite() { v[1] } else { 0.0 }, n, fit, h, l); let sw = if n as f32 > fit { 8.0 * l.k } else { 0.0 }; let cw = (body.width() - sw) / cols as f32; let pc = p.with_clip_rect(body.intersect(p.clip_rect()));
            let cell = |r: usize, c: usize| rows.rows.get(r).and_then(|r| r.get(c)).map_or("", |s| s.as_str()); let from = v[1]; let at = |r: f32, c: usize| Rect::from_min_size(pos2(body.left() + cw * c as f32, body.top() + (r - from) * h), vec2(cw, h));
            if *head { for c in 0..cols { let r = Rect::from_min_size(pos2(body.left() + cw * c as f32, q.top()), vec2(cw, h)); l.words(p, r, Align2::LEFT_CENTER, cell(0, c), l.fg.gamma_multiply(0.6)); } p.hline(q.x_range(), q.top() + h, l.line()); }
            // The whole list is one target; the row comes from the height of the click.
            let area = Rect::from_min_max(body.min, pos2(body.right() - sw, body.bottom())); let was = (v[0], v[2]);
            if let Some(s) = press(ui, area, id.with("rows"), Sense::click()) && s.clicked() && let Some(m) = s.interact_pointer_pos() { let r = v[1] + (m.y - body.top()) / h; if r >= 0.0 && (r as usize) < n { v[0] = r.floor(); if cells { v[2] = (((m.x - body.left()) / cw) as usize).min(cols - 1) as f32; } } else { v[0] = -1.0; } }
            let first = v[1] as usize; for r in first..n.min(first + fit.ceil() as usize + 1) { for c in 0..cols {
                let b = at(r as f32, c); let on = v[0] == r as f32 && (!cells || v[2] == c as f32); if on { pc.rect_filled(b, 2.0 * l.k, sel); } else if cells && r % 2 == 1 { pc.rect_filled(b, 0.0, l.fg.gamma_multiply(0.05)); }
                // A second click on the chosen cell is not needed: it can be typed into straight away.
                if on && let Some(t) = edit && l.live && body.intersects(b) { let key = id.with(("cell", r, c)); let mut s = cell(r + off, c).to_string(); let mut u = ui.new_child(UiBuilder::new().max_rect(b).id_salt(key)); u.set_clip_rect(body.intersect(ui.clip_rect())); let e = u.put(b, TextEdit::singleline(&mut s).id(key).font(l.font()).text_color(l.fg).frame(Frame::NONE)); if was != (v[0], v[2]) { e.request_focus(); } if e.changed() { acts.push(Act::Cell(t, r + off, c, s)); } } else { l.words(&pc, b, Align2::LEFT_CENTER, cell(r + off, c), l.fg); }
            } }
            if n == 0 { l.words(p, body, Align2::CENTER_CENTER, "empty", l.fg.gamma_multiply(0.5)); } if let Some(f) = bar(ui, p, body, v[1], n, fit, id, l) { v[1] = f; }
        }
        More::Drop(items) => {
            l.back(p, q); let i = (v[0].max(0.0) as usize).min(items.len().saturating_sub(1)); let t = items.get(i).map_or("", |s| s.as_str()); l.words(p, q, Align2::LEFT_CENTER, &if it.label.is_empty() { t.to_string() } else { format!("{}  {t}", it.label) }, l.fg);
            let c = pos2(q.right() - 12.0 * l.k, q.center().y); let a = 4.0 * l.k; p.add(Shape::convex_polygon(vec![c + vec2(-a, -a * 0.5), c + vec2(a, -a * 0.5), c + vec2(0.0, a * 0.7)], l.fg, Stroke::NONE));
            let Some(s) = press(ui, q, id, Sense::click()) else { return acts }; let key = id.with("open"); let mut open: bool = ui.data(|d| d.get_temp(key)).unwrap_or(false); let was = open; if s.clicked() { open = !open; }
            if open { let h = q.height().max(8.0); let screen = ui.ctx().content_rect(); let full = h * items.len() as f32; let high = full.min((screen.height() - 8.0).max(h)).min(h * 12.0); let y = if q.bottom() + high > screen.bottom() && q.top() - high >= screen.top() { q.top() - high } else { q.bottom().min(screen.bottom() - high).max(screen.top()) }; let r = Rect::from_min_size(pos2(q.left(), y), vec2(q.width(), high));
                let fg = l.fg; let picked = Area::new(id.with("menu")).order(Order::Foreground).fixed_pos(r.min).constrain(false).show(ui.ctx(), |ui| {
                    let p = ui.painter().clone(); p.rect_filled(r, l.rad, l.bg.to_opaque()); p.rect_stroke(r, l.rad, l.line(), StrokeKind::Inside); ui.allocate_rect(r, Sense::click()); let k2 = id.with("first"); let fit = r.height() / h; let mut f: f32 = if was { ui.data(|d| d.get_temp(k2)).unwrap_or(0.0) } else { (i as f32 - 2.0).max(0.0) }; f = scroll(ui, r, f, items.len(), fit, h, l); let mut out = None; let pc = p.with_clip_rect(r);
                    let s = ui.interact(r, id.with("choices"), Sense::click()); if s.clicked() && let Some(m) = s.interact_pointer_pos() { let k = (f + (m.y - r.top()) / h) as usize; if k < items.len() { out = Some(k); } } let hover = s.hover_pos().map(|m| (f + (m.y - r.top()) / h) as usize);
                    for (k, t) in items.iter().enumerate().skip(f as usize).take(fit.ceil() as usize + 1) { let b = Rect::from_min_size(pos2(r.left(), r.top() + (k as f32 - f) * h), vec2(r.width(), h)); if k == i || hover == Some(k) { pc.rect_filled(b.shrink(2.0), l.rad, fg.gamma_multiply(if hover == Some(k) { 0.3 } else { 0.15 })); } l.words(&pc, b, Align2::LEFT_CENTER, t, fg); }
                    ui.data_mut(|d| d.insert_temp(k2, f)); out }).inner;
                if let Some(k) = picked { v[0] = k as f32; open = false; } else if was && !s.clicked() && ui.input(|i| i.key_pressed(Key::Escape) || (i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|m| !r.contains(m) && !q.contains(m)))) { open = false; } }
            v[2] = open as u8 as f32; if open != was { ui.data_mut(|d| d.insert_temp(key, open)); }
        }
        More::Radio(items, _) | More::Tabs(items, _) => {
            let (tall, r) = match &it.more { More::Radio(_, t) => (*t, q), More::Tabs(_, b) => (false, Rect::from_min_size(q.min, vec2(q.width(), (b * l.k).min(q.height())))), _ => unreachable!() }; let tabs = matches!(it.more, More::Tabs(..)); if tabs { p.rect_filled(q, l.rad, l.bg); } let n = items.len(); if n == 0 { return acts; } let now = (v[0].max(0.0) as usize).min(n - 1);
            for (i, t) in items.iter().enumerate() { let s = 1.0 / n as f32; let u = i as f32 * s; let b = if tall { Rect::from_min_size(r.min + vec2(0.0, r.height() * u), vec2(r.width(), r.height() * s)) } else { Rect::from_min_size(r.min + vec2(r.width() * u, 0.0), vec2(r.width() * s, r.height())) }.shrink(1.0 * l.k); if let Some(s) = press(ui, b, id.with(i), Sense::click()) && s.clicked() { v[0] = i as f32; } let on = i == now;
                if tabs { l.words(p, b, Align2::CENTER_CENTER, t, if on { l.fg } else { l.fg.gamma_multiply(0.6) }); if on { p.hline(b.x_range(), b.bottom(), Stroke::new(2.0 * l.k, l.fg)); } } else { p.rect(b, l.rad, if on { l.fg } else { l.bg }, l.line(), StrokeKind::Inside); l.words(p, b, Align2::CENTER_CENTER, t, if on { l.bg.to_opaque() } else { l.fg }); } }
        }
        More::Number { min, max, step, whole } => {
            let (a, b) = (min.min(*max), max.max(*min)); if !l.live { l.back(p, q); l.words(p, q, Align2::CENTER_CENTER, &format!("{}  {}", it.label, short(v[0].clamp(a, b))), l.fg); return acts; } let mut x = v[0].clamp(a, b) as f64; let sp = if *step > 0.0 { *step as f64 } else if *whole { 0.1 } else { ((b - a) / 200.0).max(1e-4) as f64 };
            let mut c = ui.new_child(UiBuilder::new().max_rect(q).id_salt(id)); let s = c.style_mut(); s.override_font_id = Some(l.font()); s.visuals.override_text_color = Some(l.fg); for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] { w.weak_bg_fill = l.bg; w.bg_fill = l.bg; w.corner_radius = CornerRadius::same(l.rad.min(255.0) as u8); w.bg_stroke = l.line(); }
            let mut d = DragValue::new(&mut x).speed(sp).range(a as f64..=b as f64).max_decimals(if *whole { 0 } else { 3 }); if !it.label.is_empty() { d = d.prefix(format!("{}  ", it.label)); } let r = c.put(q, d); if r.changed() { v[0] = x as f32; } v[2] = r.dragged() as u8 as f32;
        }
        More::Range { lo, hi } => {
            l.back(p, q); let (mut a, mut b) = (v[0].min(v[1]).clamp(0.0, 1.0), v[0].max(v[1]).clamp(0.0, 1.0)); let x = |u: f32| q.left() + q.width() * u;
            if let Some(s) = press(ui, q, id, Sense::click_and_drag()) { let down = s.is_pointer_button_down_on(); let key = id.with("grab"); if down && let Some(m) = s.interact_pointer_pos() { let u = ((m.x - q.left()) / q.width()).clamp(0.0, 1.0);
                    // The nearer handle is taken at the press and kept until the release.
                    let high = if v[2] > 0.5 { ui.data(|d| d.get_temp(key)).unwrap_or(false) } else { let h = if (u - a).abs() == (u - b).abs() { u > b } else { (u - b).abs() < (u - a).abs() }; ui.data_mut(|d| d.insert_temp(key, h)); h }; if high { b = u.max(a); } else { a = u.min(b); } v[0] = a; v[1] = b; } v[2] = down as u8 as f32; }
            p.rect_filled(Rect::from_min_max(pos2(x(a), q.top()), pos2(x(b), q.bottom())), l.rad.min(4.0), sel); for u in [a, b] { p.vline(x(u).clamp(q.left() + 1.5, q.right() - 1.5), q.y_range(), Stroke::new(3.0 * l.k, l.fg)); } let f = |u: f32| short(lo + (hi - lo) * u); l.words(p, q, Align2::CENTER_CENTER, &format!("{}  {} to {}", it.label, f(a), f(b)), l.fg);
        }
        More::Color => {
            l.back(p, q); let r = q.shrink(6.0 * l.k); let sw = (16.0 * l.k).min(r.width() * 0.3); let sq = Rect::from_min_max(r.min, pos2(r.right() - sw - 6.0 * l.k, r.bottom())); let hs = Rect::from_min_max(pos2(r.right() - sw, r.top()), r.max); if sq.width() < 4.0 || sq.height() < 4.0 { return acts; }
            for (z, r) in [(0, sq), (1, hs)] { if let Some(s) = press(ui, r, id.with(z), Sense::click_and_drag()) && s.is_pointer_button_down_on() && let Some(m) = s.interact_pointer_pos() { let u = ((m - r.min) / r.size()).clamp(Vec2::ZERO, Vec2::splat(1.0)); if z == 0 { v[1] = u.x; v[2] = 1.0 - u.y; } else { v[0] = u.y.min(0.9999); } } }
            // Colours blend across a small grid of corners.
            let mut m = epaint::Mesh::default(); let n = 16; for y in 0..=n { for x in 0..=n { let (a, b) = (x as f32 / n as f32, y as f32 / n as f32); m.colored_vertex(sq.min + vec2(a, b) * sq.size(), rgb(to_rgb([v[0], a, 1.0 - b]))); } } for y in 0..n { for x in 0..n { let i = y * (n + 1) + x; m.add_triangle(i, i + 1, i + n + 1); m.add_triangle(i + 1, i + n + 2, i + n + 1); } } p.add(m);
            let mut m = epaint::Mesh::default(); for y in 0..=24u32 { let u = y as f32 / 24.0; let c = rgb(to_rgb([u, 1.0, 1.0])); m.colored_vertex(pos2(hs.left(), hs.top() + hs.height() * u), c); m.colored_vertex(pos2(hs.right(), hs.top() + hs.height() * u), c); if y > 0 { let i = y * 2; m.add_triangle(i - 2, i - 1, i); m.add_triangle(i - 1, i + 1, i); } } p.add(m);
            let c = sq.min + vec2(v[1], 1.0 - v[2]) * sq.size(); p.circle(c, 5.0 * l.k, rgb(to_rgb(*v)), Stroke::new(1.5, if v[2] > 0.5 { Color32::BLACK } else { Color32::WHITE })); p.hline(hs.expand(2.0 * l.k).x_range(), hs.top() + hs.height() * v[0], Stroke::new(2.0, l.fg));
        }
        More::Swatch(c) => { let f = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8; p.rect_filled(q, l.rad, Color32::from_rgba_unmultiplied(f(c[0]), f(c[1]), f(c[2]), f(c[3]))); }
        More::Meter(bars) => {
            l.back(p, q); let r = q.shrink(4.0 * l.k); let n = bars.len().max(1) as f32; for (i, (name, u, top)) in bars.iter().enumerate() { let i = i as f32;
                let (b, f, t) = if it.vertical { let b = Rect::from_min_size(pos2(r.left() + r.width() * i / n, r.top()), vec2(r.width() / n, r.height())).shrink2(vec2(1.0, 0.0)); (b, Rect::from_min_max(pos2(b.left(), b.bottom() - b.height() * u), b.max), { let y = b.bottom() - b.height() * top; [pos2(b.left(), y), pos2(b.right(), y)] }) } else { let b = Rect::from_min_size(pos2(r.left(), r.top() + r.height() * i / n), vec2(r.width(), r.height() / n)).shrink2(vec2(0.0, 1.0)); (b, Rect::from_min_max(b.min, pos2(b.left() + b.width() * u, b.bottom())), { let x = b.left() + b.width() * top; [pos2(x, b.top()), pos2(x, b.bottom())] }) };
                p.rect_filled(b, 2.0, l.fg.gamma_multiply(0.08)); p.rect_filled(f, 2.0, l.fg.gamma_multiply(if *u >= 0.999 { 1.0 } else { 0.6 })); p.line_segment(t, Stroke::new(1.5 * l.k, l.fg)); if n <= 8.0 { l.words(p, b, if it.vertical { Align2::CENTER_BOTTOM } else { Align2::LEFT_CENTER }, name, l.fg); } }
        }
        More::Progress(u) => { l.back(p, q); p.rect_filled(Rect::from_min_max(q.min, pos2(q.left() + q.width() * u, q.bottom())), l.rad, sel); l.words(p, q, Align2::CENTER_CENTER, &format!("{}  {}%", it.label, (u * 100.0).round()), l.fg); }
        More::Plot { sig, range } => {
            l.back(p, q); let r = q.shrink(4.0 * l.k); let vals = || sig.ch.iter().take(32).flat_map(|c| &c.v).copied().filter(|v| v.is_finite()); let (lo, hi) = match range { Some((a, b)) if a != b => (*a, *b), _ => { let (a, b) = vals().fold((f32::MAX, f32::MIN), |m, v| (m.0.min(v), m.1.max(v))); if a > b { (0.0, 1.0) } else if b - a < 1e-6 { (a - 0.5, b + 0.5) } else { (a, b) } } };
            let y = |v: f32| r.bottom() - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * r.height(); if lo < 0.0 && hi > 0.0 { p.hline(r.x_range(), y(0.0), l.line()); } let n = sig.len(); let steps = (r.width() as usize).clamp(2, 1000).min(n.max(2));
            for (i, c) in sig.ch.iter().take(32).enumerate() { let v: Vec<Pos2> = (0..steps).map(|k| { let u = k as f32 / (steps - 1) as f32; let s = crate::data::sample(&c.v, u * (c.v.len().max(1) - 1) as f32); pos2(r.left() + u * r.width(), y(if s.is_finite() { s } else { lo })) }).collect(); p.line(v, Stroke::new(1.5 * l.k, l.fg.gamma_multiply(1.0 - 0.6 * (i % 6) as f32 / 6.0))); }
        }
        More::Text { text, left } => { p.rect_filled(q, l.rad, l.bg); let r = q.shrink(6.0 * l.k); let mut j = text::LayoutJob::simple(text.clone(), l.font(), l.fg, r.width().max(1.0)); if !left { j.halign = Align::Center; } let g = p.layout_job(j); p.with_clip_rect(q.intersect(p.clip_rect())).galley(if *left { r.min } else { r.center_top() }, g, l.fg); }
        More::Line => { if q.width() >= q.height() { p.hline(q.x_range(), q.center().y, l.line()); } else { p.vline(q.center().x, q.y_range(), l.line()); } }
        More::Params(rows) => { l.back(p, q); let r = q.shrink(6.0 * l.k); let h = (l.font * 1.8 * l.k).max(6.0); if rows.is_empty() { l.words(p, r, Align2::CENTER_CENTER, "no parameters", l.fg.gamma_multiply(0.5)); return acts; }
            v[1] = scroll(ui, r, v[1], rows.len(), r.height() / h, h, l); let first = v[1]; let fit = r.height() / h; let w = r.width() - if rows.len() as f32 > fit { 10.0 * l.k } else { 0.0 };
            for (i, x) in rows.iter().enumerate().skip(first as usize).take(fit.ceil() as usize + 1) { let b = Rect::from_min_size(pos2(r.left(), r.top() + (i as f32 - first) * h), vec2(w, h)); param(ui, p, b, r, x, id.with(("row", x.node, &x.name)), l, &mut acts); }
            if let Some(f) = bar(ui, p, r, v[1], rows.len(), fit, id, l) { v[1] = f; } }
    }
    acts
}
/// One parameter as a label and a control.
fn param(ui: &mut Ui, p: &Painter, b: Rect, clip: Rect, x: &ParamRow, id: Id, l: &Look, acts: &mut Vec<Act>) {
    let (a, c) = b.split_left_right_at_fraction(0.42); let pc = p.with_clip_rect(clip.intersect(p.clip_rect())); l.words(&pc, a, Align2::LEFT_CENTER, &x.label, l.fg.gamma_multiply(0.7)); let c = c.shrink2(vec2(2.0, 1.0) * l.k); let shown = match &x.value { Value::Num(n) => short(*n as f32), Value::Str(s) => s.clone() };
    if !l.live || x.locked || !clip.contains(c.center()) { l.words(&pc, c, Align2::LEFT_CENTER, &if x.kind == Kind::Toggle { if x.value.num() != 0.0 { "on".into() } else { "off".into() } } else { shown }, l.fg.gamma_multiply(if x.locked { 0.6 } else { 1.0 })); return; }
    let mut set = |v: Value| acts.push(Act::Param(x.node, x.name.clone(), v));
    match &x.kind {
        Kind::Float { min, max } => { let (lo, hi) = (*min as f64, *max as f64); slide(ui, &pc, c, clip, id, l, x.value.num(), lo, hi, &shown, &mut |v| set(Value::Num((v * 1000.0).round() / 1000.0))); }
        Kind::Int { min, max } => slide(ui, &pc, c, clip, id, l, x.value.num(), *min as f64, *max as f64, &shown, &mut |v| set(Value::Num(v.round()))),
        Kind::Toggle => { let on = x.value.num() != 0.0; let r = Rect::from_min_size(c.min, vec2(c.height() * 1.8, c.height())); let s = ui.interact(r.intersect(clip), id, Sense::click()); pc.rect(r, r.height() * 0.5, if on { l.fg.gamma_multiply(0.6) } else { l.bg }, l.line(), StrokeKind::Inside); pc.circle_filled(pos2(if on { r.right() - r.height() * 0.5 } else { r.left() + r.height() * 0.5 }, r.center().y), r.height() * 0.32, l.fg); if s.clicked() { set(Value::Num(!on as u8 as f64)); } }
        Kind::Pulse => { let s = ui.interact(c.intersect(clip), id, Sense::click()); pc.rect(c, l.rad, if s.is_pointer_button_down_on() { l.fg } else { l.bg }, l.line(), StrokeKind::Inside); if s.clicked() { acts.push(Act::Pulse(x.node, x.name.clone())); } }
        // Clicking steps through the choices; the right button steps back.
        Kind::Menu(o) => { let s = ui.interact(c.intersect(clip), id, Sense::click()); pc.rect(c, l.rad, l.bg, l.line(), StrokeKind::Inside); l.words(&pc, c, Align2::CENTER_CENTER, &shown, l.fg); let i = o.iter().position(|q| *q == shown).unwrap_or(0); let n = o.len().max(1); let to = if s.clicked() { (i + 1) % n } else if s.secondary_clicked() { (i + n - 1) % n } else { return }; if let Some(q) = o.get(to) { set(Value::Str(q.clone())); } }
        Kind::Str | Kind::File | Kind::Op => { let mut t = shown; let mut u = ui.new_child(UiBuilder::new().max_rect(c).id_salt(id)); u.set_clip_rect(clip.intersect(ui.clip_rect())); if u.put(c, TextEdit::singleline(&mut t).id(id).font(l.font()).text_color(l.fg)).changed() { set(Value::Str(t)); } }
    }
}
fn slide(ui: &mut Ui, p: &Painter, r: Rect, clip: Rect, id: Id, l: &Look, v: f64, lo: f64, hi: f64, shown: &str, set: &mut dyn FnMut(f64)) {
    let s = ui.interact(r.intersect(clip), id, Sense::click_and_drag()); let mut u = if hi == lo { 0.0 } else { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) }; if s.is_pointer_button_down_on() && let Some(m) = s.interact_pointer_pos() { let n = ((m.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64; if s.dragged() || s.drag_started() || ui.input(|i| i.pointer.any_pressed()) { u = n; let to = lo + (hi - lo) * n; if (to - v).abs() > (hi - lo).abs() * 1e-6 { set(to); } } }
    p.rect(r, l.rad.min(4.0), l.bg, l.line(), StrokeKind::Inside); p.rect_filled(Rect::from_min_max(r.min, pos2(r.left() + r.width() * u as f32, r.bottom())), l.rad.min(4.0), l.fg.gamma_multiply(0.35)); l.words(p, r, Align2::CENTER_CENTER, shown, l.fg);
}

thread_local! { static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
impl App {
    /// Draw a newer widget and carry out what the user did with it.
    pub fn widget(&mut self, ui: &mut Ui, p: &Painter, q: Rect, it: &PanelItem, id: Id, l: &Look) {
        if let More::View(t) = it.more { l.back(p, q); let r = q.shrink(2.0 * l.k); // A viewer may show a panel that holds the viewer: stop after a few rounds.
            let d = DEPTH.get(); if d < 3 { DEPTH.set(d + 1); ui.push_id(id, |ui| self.node_view(ui, &p.with_clip_rect(r.intersect(p.clip_rect())), r, t)); DEPTH.set(d); } return; }
        let mut v = it.value; let acts = widget(ui, p, q, it, id, l, &mut v); if v != it.value { self.e.rt.entry(it.id).or_default().panel = v; }
        for a in acts { match a {
            Act::Param(n, k, v) => if let Some(p) = self.e.g.get_mut(n).and_then(|n| n.param_mut(&k)) { p.value = v; self.dirty = true; }, Act::Pulse(n, k) => self.e.pulse(n, &k),
            Act::Cell(n, r, c, s) => if let Some(n) = self.e.g.get_mut(n) { let mut t = Table::parse(&n.text); if let Some(x) = t.rows.get_mut(r) { while x.len() <= c { x.push(String::new()); } x[c] = s; n.text = t.to_text(); n.touched += 1; self.dirty = true; } } } }
    }
    /// Frames behind the operators. Drawn first, so that wires and operators lie on top and get the mouse first.
    pub fn annotations(&mut self, ui: &mut Ui, area: Rect, o: Pos2, z: f32) {
        let ids: Vec<NodeId> = self.e.g.nodes[&self.cur].children.iter().copied().filter(|i| self.e.g.nodes[i].ty.ty == "annotation").collect(); let p = ui.painter_at(area);
        for id in ids {
            let n = &self.e.g.nodes[&id]; let r = Rect::from_min_size(o + Vec2::from(n.pos) * z, Vec2::from(n.size) * z); if !area.expand(20.0).intersects(r) { continue; } let c = ["r", "g", "b", "a"].map(|k| self.e.pnum(id, &format!("tint{k}")).clamp(0.0, 1.0)); let (title, body, size) = (self.e.pstr(id, "title"), self.e.pstr(id, "note"), self.e.pnum(id, "size").clamp(4.0, 200.0)); let f = |x: f32| (x * 255.0) as u8; let sel = self.sel.contains(&id);
            let col = Color32::from_rgba_unmultiplied(f(c[0]), f(c[1]), f(c[2]), f(c[3])); let solid = Color32::from_rgba_unmultiplied(f(c[0]), f(c[1]), f(c[2]), f((c[3] * 2.0).min(1.0))); let head = Rect::from_min_size(r.min, vec2(r.width(), (size * 1.9 * z).min(r.height()))); let text = self.theme.text.c();
            p.rect_filled(r, 8.0 * z, col); p.rect_filled(head, 8.0 * z, solid); p.rect_stroke(r, 8.0 * z, Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { self.theme.selection.c() } else { solid }), StrokeKind::Inside);
            if size * z > 4.0 { p.with_clip_rect(head.intersect(area)).text(head.left_center() + vec2(8.0 * z, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(size * 1.15 * z), text); let g = p.layout(body.replace("\\n", "\n"), FontId::proportional(size * z), text.gamma_multiply(0.85), (r.width() - 16.0 * z).max(1.0)); p.with_clip_rect(r.intersect(area)).galley(pos2(r.left() + 8.0 * z, head.bottom() + 5.0 * z), g, text); }
            let s = ui.interact(head.intersect(area), Id::new(("note", id)), Sense::click_and_drag());
            if s.drag_started_by(PointerButton::Primary) || s.clicked() { let add = ui.input(|i| i.modifiers.shift || i.modifiers.command); if !add && !sel { self.sel.clear(); } self.sel.retain(|x| *x != id); self.sel.push(id); }
            if s.drag_started_by(PointerButton::Primary) { self.carried = if self.e.pnum(id, "carry") > 0.5 { self.on_note(id) } else { vec![] }; }
            if s.dragged_by(PointerButton::Primary) { let d = s.drag_delta() / z; let mut all = self.sel.clone(); for k in &self.carried { if !all.contains(k) { all.push(*k); } } for k in all { if let Some(n) = self.e.g.nodes.get_mut(&k) { n.pos[0] += d.x; n.pos[1] += d.y; } } self.dirty = true; } if s.drag_stopped() { self.carried.clear(); }
            s.context_menu(|ui| self.node_menu(ui, id));
            let g = ui.interact(Rect::from_center_size(r.right_bottom() - vec2(5.0, 5.0), Vec2::splat(16.0)), Id::new(("noteg", id)), Sense::drag()).on_hover_cursor(CursorIcon::ResizeNwSe); if g.dragged() { let d = g.drag_delta() / z; let n = self.e.g.nodes.get_mut(&id).unwrap(); n.size = [(n.size[0] + d.x).clamp(80.0, 8000.0), (n.size[1] + d.y).clamp(40.0, 8000.0)]; self.dirty = true; } p.line_segment([r.right_bottom() - vec2(12.0, 4.0), r.right_bottom() - vec2(4.0, 12.0)], Stroke::new(1.5, solid));
        }
    }
    fn on_note(&self, id: NodeId) -> Vec<NodeId> { covered(&self.e.g, id) }
}
/// Operators lying completely on an annotation.
fn covered(g: &Graph, id: NodeId) -> Vec<NodeId> { let Some(n) = g.get(id) else { return vec![] }; let r = Rect::from_min_size(Pos2::from(n.pos), Vec2::from(n.size)); g.nodes[&n.parent].children.iter().copied().filter(|k| *k != id && g.get(*k).is_some_and(|m| r.contains_rect(Rect::from_min_size(Pos2::from(m.pos), Vec2::from(m.size))))).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Signal;
    /// One widget driven by made-up mouse events, one frame per call.
    struct Rig { ctx: Context, it: PanelItem, v: [f32; 3], t: f64, acts: Vec<Act>, live: bool, heard: Vec<String> }
    const Q: Rect = Rect { min: pos2(20.0, 20.0), max: pos2(220.0, 120.0) };
    impl Rig {
        fn new(more: More, v: [f32; 3]) -> Rig { let it = PanelItem { more, id: 5, kind: "x", rect: [0.0, 0.0, 200.0, 100.0], label: "L".into(), bg: [0.1, 0.1, 0.1, 1.0], fg: [1.0; 4], radius: 4.0, font: 12.0, value: v, text: String::new(), vertical: true, toggle: false, image: None }; let mut r = Rig { ctx: Context::default(), it, v, t: 0.0, acts: vec![], live: true, heard: vec![] }; r.go(vec![]); r.go(vec![]); r }
        fn go(&mut self, events: Vec<Event>) {
            self.t += 0.05; let inp = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))), time: Some(self.t), events, ..Default::default() }; let (it, v, acts, live) = (&self.it, &mut self.v, &mut self.acts, self.live);
            let mut o = self.ctx.run_ui(inp, |ui| { let p = ui.painter().clone(); acts.extend(widget(ui, &p, Q, it, Id::new("w"), &Look { bg: Color32::BLACK, fg: Color32::WHITE, rad: 4.0, font: 12.0, k: 1.0, live }, v)); }); o.textures_delta.clear();
            self.heard = o.shapes.iter().filter_map(|s| if let Shape::Text(t) = &s.shape { Some(t.galley.text().to_string()) } else { None }).collect();
        }
        fn btn(&mut self, x: f32, y: f32, pressed: bool) { let pos = Q.min + vec2(x, y); self.go(vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]); }
        fn to(&mut self, x: f32, y: f32) { self.go(vec![Event::PointerMoved(Q.min + vec2(x, y))]); }
        fn click(&mut self, x: f32, y: f32) { self.t += 1.0; self.to(x, y); self.btn(x, y, true); self.btn(x, y, false); self.go(vec![]); }
        fn drag(&mut self, a: (f32, f32), b: (f32, f32)) { self.to(a.0, a.1); self.btn(a.0, a.1, true); self.to((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5); self.to(b.0, b.1); self.btn(b.0, b.1, false); self.go(vec![]); }
        fn wheel(&mut self, y: f32) { self.go(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, y), phase: TouchPhase::Move, source: MouseWheelSource::Trackpad, modifiers: Modifiers::NONE }]); for _ in 0..30 { self.go(vec![]); } }
        fn sees(&self, t: &str) -> bool { self.heard.iter().any(|h| h == t) }
    }
    fn table(n: usize) -> Arc<Table> { let mut v = vec![vec!["name".to_string(), "size".into()]]; v.extend((0..n).map(|i| vec![format!("n{i}"), format!("s{i}")])); Arc::new(Table::from_rows(v)) }
    fn words(s: &str) -> Vec<String> { s.split(' ').map(String::from).collect() }

    #[test] fn a_list_picks_scrolls_and_lets_go() {
        let mut r = Rig::new(More::List { rows: table(50), head: true, line: 20.0 }, [-1.0, 0.0, 0.0]); assert!(r.sees("name") && r.sees("n0") && !r.sees("n9"));
        r.click(50.0, 45.0); assert_eq!(r.v[0], 1.0, "second row, under the header"); r.to(50.0, 50.0); r.wheel(-200.0); assert!((r.v[1] - 10.0).abs() < 0.5, "{}", r.v[1]); let first = r.v[1]; r.click(50.0, 45.0); assert_eq!(r.v[0], (first + 1.25).floor());
        r.wheel(-1e6); assert!((r.v[1] - (50.0 - 78.0 / 20.0)).abs() < 0.01); r.drag((196.0, 90.0), (196.0, 21.0)); assert_eq!(r.v[1], 0.0, "the bar reaches the top");
        r.live = false; r.click(50.0, 85.0); assert_ne!(r.v[0], 3.0); let mut r = Rig::new(More::List { rows: table(1), head: true, line: 20.0 }, [0.0, 99.0, 0.0]); assert_eq!(r.v[1], 0.0); r.click(50.0, 90.0); assert_eq!(r.v[0], -1.0, "a click below the rows clears the choice");
        for bad in [f32::NAN, f32::INFINITY, -5.0] { Rig::new(More::List { rows: table(30), head: false, line: 20.0 }, [bad, bad, bad]); } Rig::new(More::List { rows: Arc::new(Table::default()), head: true, line: 20.0 }, [0.0; 3]);
    }
    #[test] fn cells_are_chosen_and_typed_into() {
        let mut r = Rig::new(More::Cells { rows: table(3), head: true, line: 20.0, edit: Some(9) }, [-1.0, 0.0, 0.0]); r.click(150.0, 45.0); assert_eq!((r.v[0], r.v[2]), (1.0, 1.0)); r.go(vec![Event::Text("!".into())]);
        let Some(Act::Cell(9, 2, 1, s)) = r.acts.last() else { panic!("{:?}", r.acts) }; assert!(s.contains('!') && s.contains("s1"), "{s}");
        let mut r = Rig::new(More::Cells { rows: table(3), head: true, line: 20.0, edit: None }, [-1.0, 0.0, 0.0]); r.click(20.0, 65.0); r.go(vec![Event::Text("!".into())]); assert_eq!((r.v[0], r.v[2]), (2.0, 0.0)); assert!(r.acts.is_empty());
    }
    #[test] fn a_dropdown_opens_chooses_and_closes() {
        let mut r = Rig::new(More::Drop(words("aa bb cc")), [0.0; 3]); assert!(!r.sees("bb")); r.click(50.0, 50.0); r.go(vec![]); assert_eq!(r.v[2], 1.0); assert!(r.sees("bb")); r.click(50.0, 100.0 + 150.0); assert_eq!((r.v[0], r.v[2]), (1.0, 0.0)); assert!(!r.sees("cc"));
        r.click(50.0, 50.0); assert_eq!(r.v[2], 1.0); r.click(300.0, 10.0); assert_eq!((r.v[0], r.v[2]), (1.0, 0.0), "a click elsewhere closes it"); r.click(50.0, 50.0); r.click(50.0, 50.0); assert_eq!((r.v[0], r.v[2]), (1.0, 0.0), "so does a second click");
        let mut r = Rig::new(More::Drop(vec![]), [3.0, 0.0, 0.0]); r.click(50.0, 50.0);
    }
    #[test] fn radio_buttons_and_tabs() {
        let mut r = Rig::new(More::Radio(words("a b c d"), false), [0.0; 3]); r.click(120.0, 50.0); assert_eq!(r.v[0], 2.0); let mut r = Rig::new(More::Radio(words("a b c d"), true), [0.0; 3]); r.click(120.0, 90.0); assert_eq!(r.v[0], 3.0);
        let mut r = Rig::new(More::Tabs(words("a b"), 30.0), [0.0; 3]); r.click(150.0, 60.0); assert_eq!(r.v[0], 0.0, "below the tabs belongs to the page"); r.click(150.0, 15.0); assert_eq!(r.v[0], 1.0);
    }
    #[test] fn numbers_drag_and_stay_in_range() {
        let m = More::Number { min: 0.0, max: 10.0, step: 0.1, whole: false }; let mut r = Rig::new(m, [5.0, 0.0, 0.0]); r.drag((100.0, 50.0), (120.0, 50.0)); assert!(r.v[0] > 5.5 && r.v[0] < 8.0, "{}", r.v[0]); r.drag((10.0, 50.0), (399.0, 50.0)); r.drag((10.0, 50.0), (379.0, 50.0)); assert_eq!(r.v[0], 10.0); assert_eq!(r.v[2], 0.0);
    }
    #[test] fn a_range_keeps_the_handle_it_took() {
        let mut r = Rig::new(More::Range { lo: 0.0, hi: 10.0 }, [0.25, 0.75, 0.0]); r.drag((55.0, 50.0), (20.0, 50.0)); assert!((r.v[0] - 0.1).abs() < 0.01 && r.v[1] == 0.75, "{:?}", r.v); r.drag((140.0, 50.0), (180.0, 50.0)); assert!((r.v[1] - 0.9).abs() < 0.01);
        r.drag((20.0, 50.0), (199.0, 50.0)); assert!((r.v[0] - r.v[1]).abs() < 1e-4 && (r.v[1] - 0.9).abs() < 0.01, "the low handle stops at the high one: {:?}", r.v); r.drag((179.0, 50.0), (198.0, 50.0)); assert!(r.v[0] <= r.v[1]);
    }
    #[test] fn colours_come_from_the_square_and_the_strip() {
        let mut r = Rig::new(More::Color, [0.0, 0.0, 0.0]); r.click(190.0, 50.0); assert!((r.v[0] - 0.5).abs() < 0.02, "{:?}", r.v); r.drag((20.0, 80.0), (172.0, 6.0)); assert!(r.v[1] > 0.99 && r.v[2] > 0.99); assert!((r.v[0] - 0.5).abs() < 0.02, "the hue stays"); let c = to_rgb(r.v); assert!(c[0] < 0.1 && c[1] > 0.9 && c[2] > 0.9, "{c:?}");
    }
    #[test] fn parameters_are_changed_through_acts() {
        let row = |name: &str, kind, value, locked| ParamRow { node: 3, name: name.into(), label: name.into(), kind, value, locked }; let rows = vec![row("f", Kind::Float { min: 0.0, max: 2.0 }, Value::Num(0.5), false), row("t", Kind::Toggle, Value::Num(0.0), false), row("m", Kind::Menu(words("x y")), Value::Str("x".into()), false), row("p", Kind::Pulse, Value::Num(0.0), false)];
        // Rows are 21.6 high from 6; controls start at 42 percent of 188.
        let mut r = Rig::new(More::Params(rows.clone()), [0.0; 3]); let y = |i: f32| 6.0 + 21.6 * (i + 0.5); r.click(6.0 + 188.0 * 0.71, y(0.0)); let Some(Act::Param(3, n, Value::Num(v))) = r.acts.first() else { panic!("{:?}", r.acts) }; assert!(n == "f" && (v - 1.0).abs() < 0.03, "{v}"); r.acts.clear();
        r.click(95.0, y(1.0)); assert_eq!(r.acts, [Act::Param(3, "t".into(), Value::Num(1.0))]); r.acts.clear(); r.click(130.0, y(2.0)); assert_eq!(r.acts, [Act::Param(3, "m".into(), Value::Str("y".into()))]); r.acts.clear(); r.click(130.0, y(3.0)); assert_eq!(r.acts, [Act::Pulse(3, "p".into())]);
        let mut l = rows; for x in l.iter_mut() { x.locked = true; } let mut r = Rig::new(More::Params(l), [0.0; 3]); for i in 0..4 { r.click(130.0, y(i as f32)); } assert!(r.acts.is_empty(), "expressions are left alone");
    }
    #[test] fn displays_draw_odd_values() {
        let mut s = Signal::new(60.0); s.push("a", vec![0.0, f32::NAN, 2.0, f32::INFINITY]); let mut one = Signal::new(60.0); one.push("a", vec![1.0]);
        for m in [More::Plot { sig: Arc::new(s), range: None }, More::Plot { sig: Arc::new(one), range: Some((1.0, 1.0)) }, More::Plot { sig: Default::default(), range: None }, More::Meter(vec![("a".into(), 0.5, 0.9), ("b".into(), 1.0, 1.0)]), More::Meter(vec![]), More::Progress(0.3), More::Text { text: "one\ntwo".into(), left: false }, More::Line, More::Swatch([1.0; 4]), More::No] { for live in [true, false] { let mut r = Rig::new(m.clone(), [0.0; 3]); r.live = live; r.click(50.0, 50.0); assert!(r.acts.is_empty()); } }
        let r = Rig::new(More::Progress(0.3), [0.0; 3]); assert!(r.sees("L  30%"), "{:?}", r.heard);
    }
    #[test] fn an_annotation_carries_what_lies_on_it() {
        let mut g = Graph::new(); let a = g.create(ROOT, "annotation", None, [0.0, 0.0]).unwrap(); let b = g.create(ROOT, "null_object", None, [50.0, 60.0]).unwrap(); g.create(ROOT, "null_object", None, [300.0, 60.0]).unwrap(); assert_eq!(g.nodes[&a].size, [360.0, 240.0]); assert_eq!(covered(&g, a), [b]);
    }
}
