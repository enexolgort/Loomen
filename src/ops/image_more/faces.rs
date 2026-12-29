//! Following faces: `face_tracking` turns a camera picture into channels, `draw_faces` shows what was found.
use super::face_finder::{Face, Finder, POINTS};
use super::face_shape::{LINES, Moves, P3, Points, Pose, WIDE, learn, lids, made, model, moves, net};
use super::follow::{Find, Held, Tracking, exchange};
use super::spot::Photo;
use super::*;
use std::collections::HashMap;

const HELP: &str = "Finds up to two faces in a camera picture, a film or a photo, and follows how they move. It only says where a face is and how it moves. It does not know who someone is, and it does not guess age or feelings. Everything happens on this computer: no picture is kept or sent anywhere.\n\nx and y are the middle of the face. They go from -0.5 to 0.5 with 0 in the middle of the picture and y upwards, the same numbers that Center of a circle and Translate of a picture use. nose_x, mouth_x, eye_left_x, eye_right_x and their _y are places on the face. size is the height of the face in picture heights and grows as someone comes closer.\n\nturn, nod and tilt are in degrees and 0 when the face looks straight ahead. turn grows as the face looks to the right side of the picture, nod as it looks up, tilt as the head leans to the left side of the picture.\n\nmouth_open, smile, blink_left, blink_right and brows go from 0 to 1. A blink is 1 when the eye is closed, brows is 1 when they are raised. Left and right eye are always the person's own, with or without Mirror. In the first seconds it learns how wide someone's eyes are when open. seen fades between 0 and 1. The second face has the same names with a 2 at the end, such as x2.\n\nWithout a face the last values stay, or all of them glide back to a resting face in the middle. Before the first face, a resting face is reported with seen at 0. It works best up to about 3 metres from the camera, with a face that is not turned far away.";
pub(super) fn register(v: &mut Vec<OpDef>) {
    v.extend([
        def(Family::Signal, "face_tracking", "Devices", HELP, face_tracking).ins(0, 1).takes(I).gives(Family::Signal).always().int("faces", "Faces to look for", 1, 1, 2).tog("mirror", "Mirror (for a webcam)", false).f("smooth_", "Smoothing", 0.5, 0.0, 1.0).f("sure", "How sure to be", 0.5, 0.1, 0.95).menu("lost", "Without a face", "stay go-to-middle").tog("points", "Add all 478 points", false),
        def(I, "draw_faces", "Generate", "Draws the outlines of the faces that Face tracking has found, on a clear background: edge, eyes, brows, nose and lips. Set Draw to net for a fine net of triangles over the whole face. Turn on 'Add all 478 points' there for the exact shape. Without them a plain face is drawn that moves the same way. Lay it over the camera picture with Composite, and leave Mirror off so that both fit.", draw_faces).ins(1, 1).takes(Family::Signal).gives(I).f("line", "Line width", 0.004, 0.0, 0.05).menu("draw", "Draw", "outlines net").color("first", "First face", [1.0, 0.75, 0.4, 1.0]).color("second", "Second face", [0.45, 0.8, 0.85, 1.0]).common(),
    ]);
}

// ----- one face over time -----
/// The five movements are smoothed and held together with the points, behind them. A whole movement counts like this way across the picture.
const ALL: usize = POINTS + 5;
const WAY: f32 = 0.3;
/// A face at rest in the middle, for the time before any face was seen.
fn rest() -> &'static [P3; ALL] {
    static R: std::sync::OnceLock<Box<[P3; ALL]>> = std::sync::OnceLock::new();
    R.get_or_init(|| { let p = Pose::made([0.0; 2], 0.45, 0.0, 0.0, 0.0); let mut r = Box::new([[0.0; 3]; ALL]); for (o, m) in r.iter_mut().zip(model()) { *o = p.place(*m); } r })
}
struct Shown { held: Box<Held<ALL>>, wide: [f32; 2] }
impl Default for Shown { fn default() -> Self { Shown { held: Box::new(Held::new(*rest())), wide: WIDE } } }
impl Shown {
    fn step(&mut self, face: Option<&Points>, amount: f32, home: bool, dt: f32) {
        let Some(f) = face else {
            self.held.step(None, amount, dt); if self.held.seen() == 0.0 { self.wide = WIDE; }
            if home && self.held.ever { let k = 1.0 - (-dt / 0.7).exp(); for (p, r) in self.held.at.iter_mut().zip(rest()) { for (p, r) in p.iter_mut().zip(r) { *p += (r - *p) * k; } } } return;
        };
        learn(&mut self.wide, lids(f, &Pose::of(f)), dt); let m = moves(f, self.wide); let mut to = [[0.0; 3]; ALL]; to[..POINTS].copy_from_slice(f); for (o, v) in to[POINTS..].iter_mut().zip([m.open, m.smile, m.blink_left, m.blink_right, m.brows]) { o[0] = v * WAY; }
        self.held.step(Some(&to), amount, dt);
    }
    fn channels(&self, o: &mut Vec<(String, f32)>, tail: &str, aspect: f32, mirror: bool, points: bool) {
        let side = if mirror { -1.0 } else { 1.0 }; let fx = side / aspect.max(1e-3); let at = &self.held.at; let pose = Pose::of(&at[..POINTS]); let [turn, nod, tilt] = pose.angles(); let half = |a: usize, b: usize| [(at[a][0] + at[b][0]) / 2.0, (at[a][1] + at[b][1]) / 2.0];
        let mut a = |n: &str, v: f32| o.push((format!("{n}{tail}"), if v.is_finite() { v } else { 0.0 })); let m = pose.middle();
        a("seen", self.held.seen()); a("x", m[0] * fx); a("y", m[1]); a("size", pose.size()); a("turn", turn * side); a("nod", nod); a("tilt", tilt * side);
        for (n, p) in ["mouth_open", "smile", "blink_left", "blink_right", "brows"].into_iter().zip(&at[POINTS..]) { a(n, (p[0] / WAY).clamp(0.0, 1.0)); }
        for (n, p) in [("nose", half(1, 1)), ("mouth", half(13, 14)), ("eye_left", half(362, 263)), ("eye_right", half(33, 133))] { a(&format!("{n}_x"), p[0] * fx); a(&format!("{n}_y"), p[1]); }
        if points { for (i, p) in at[..POINTS].iter().enumerate() { a(&format!("p{i}_x"), p[0] * fx); a(&format!("p{i}_y"), p[1]); } }
    }
}

// ----- the operator -----
impl Find for Finder { type Found = Face; const NAME: &'static str = "face finder"; fn new() -> Result<Self, String> { Finder::new() } fn find(&mut self, im: &Photo, most: usize, least: f32) -> [Option<Face>; 2] { Finder::find(self, im, most, least) } }
#[derive(Default)] struct Faces { eye: Tracking<Finder>, shown: [Shown; 2] }
fn face_tracking(cx: &mut Cx) -> Res {
    let mut st: Box<Faces> = cx.take(); let most = cx.i("faces").clamp(1, 2) as usize; let least = cx.f("sure").clamp(0.05, 0.99);
    match cx.img(0).cloned() {
        Some(t) => { if let Err(e) = exchange(cx, &mut st.eye, &t, most, least) { *st = Faces::default(); cx.put(st); return Err(e); }
            let n = st.eye.found.iter().take(most).flatten().count(); cx.info(if !st.eye.looked { "looking for faces".into() } else { format!("{}\nlooking takes {:.0} ms per picture", match n { 0 => "no face in sight".into(), 1 => "1 face".into(), n => format!("{n} faces") }, st.eye.ms) }); }
        // A camera that is off is no reason to stop everything that listens here.
        None => { st.eye.rest(); cx.info("no picture: connect a camera that is turned on, a film or a photo".into()); }
    }
    let aspect = st.eye.aspect(); let (amount, home, mirror, points, dt) = (cx.f("smooth_"), cx.m("lost") == "go-to-middle", cx.b("mirror"), cx.b("points"), cx.e.dt); let mut o = vec![];
    let Faces { eye, shown } = &mut *st; for (i, (s, f)) in shown.iter_mut().zip(eye.found.iter()).take(most).enumerate() { s.step(f.as_ref().map(|f| &*f.at), amount, home, dt); s.channels(&mut o, if i == 0 { "" } else { "2" }, aspect, mirror, points); }
    cx.put(st); Ok(Out::Signal(Arc::new(Signal::single(cx.e.g.timeline.fps as f32, o))))
}

// ----- drawing -----
/// The points of a face in picture heights. Without all points, a plain face is moved in the same way.
fn drawn(c: &HashMap<&str, f32>, tail: &str, aspect: f32) -> Vec<[f32; 2]> {
    let get = |n: &str| c.get(format!("{n}{tail}").as_str()).copied(); let v = |n: &str| get(n).filter(|v| v.is_finite()).unwrap_or(0.0);
    if get("p477_y").is_some() { return (0..POINTS).map(|i| [v(&format!("p{i}_x")) * aspect, v(&format!("p{i}_y"))]).collect(); }
    // In a mirrored picture the person's left eye is on the left.
    let (tilt, across) = (v("tilt"), [(v("eye_left_x") - v("eye_right_x")) * aspect, v("eye_left_y") - v("eye_right_y")]); let (s, k) = tilt.to_radians().sin_cos(); let (mut left, mut right) = (v("blink_left"), v("blink_right")); if across[0] * k + across[1] * s < 0.0 { std::mem::swap(&mut left, &mut right); }
    let pose = Pose::made([v("x") * aspect, v("y")], get("size").unwrap_or(0.45), v("turn"), v("nod"), tilt); made(&Moves { open: v("mouth_open"), smile: v("smile"), blink_left: left, blink_right: right, brows: v("brows") }).iter().map(|p| { let q = pose.place(*p); [q[0], q[1]] }).collect()
}
/// Tiles along each side of a face, and numbers in one row of the list of lines.
const TILES: usize = 32;
const WIDTH: usize = 1024;
fn draw_faces(cx: &mut Cx) -> Res {
    let s = cx.sig(0).cloned().ok_or("connect Face tracking")?; let c: HashMap<&str, f32> = s.ch.iter().filter_map(|c| Some((c.name.as_str(), *c.v.last()?))).collect(); if !c.contains_key("mouth_open") { return Err("the input is not from Face tracking".into()); }
    let d = target_size(cx); let aspect = d.0 as f32 / d.1 as f32; let half = cx.f("line") / 2.0 + 2.0 / d.1 as f32; let fine = cx.m("draw") == "net";
    // Each face is cut into tiles that know their own lines, so a pixel only looks at the few lines near it.
    let mut px = vec![[0.0f32; 4]; 2 * TILES * TILES]; let mut extra = vec![];
    for (f, (tail, names)) in [("", ["ax_", "ay_", "bx_", "by_", "seen_"]), ("2", ["cx_", "cy_", "dx_", "dy_", "seen2_"])].into_iter().enumerate() {
        let p = drawn(&c, tail, aspect); let seen = c.get(format!("seen{tail}").as_str()).copied().unwrap_or(0.0); let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        let lines: Vec<[usize; 2]> = if fine { net().to_vec() } else { LINES.iter().flat_map(|(l, closed)| (0..l.len() - !closed as usize).map(|i| [l[i], l[(i + 1) % l.len()]])).collect() };
        for l in &lines { for i in l { for k in 0..2 { lo[k] = lo[k].min(p[*i][k] - half); hi[k] = hi[k].max(p[*i][k] + half); } } }
        let tile = [0, 1].map(|k| ((hi[k] - lo[k]) / TILES as f32).max(1e-6)); let mut near = vec![vec![]; TILES * TILES];
        if seen > 0.0 { for l in &lines {
            let (a, b) = (p[l[0]], p[l[1]]); let [x, y] = [0, 1].map(|k| { let at = |v: f32| (((v - lo[k]) / tile[k]) as usize).min(TILES - 1); at(a[k].min(b[k]) - half)..=at(a[k].max(b[k]) + half) });
            for y in y { for x in x.clone() { near[y * TILES + x].push([a[0], a[1], b[0], b[1]]); } }
        } }
        for (i, n) in near.into_iter().enumerate() { px[f * TILES * TILES + i] = [(px.len() % WIDTH) as f32, (px.len() / WIDTH) as f32, n.len() as f32, 0.0]; px.extend(n); }
        extra.extend(names.into_iter().zip([lo[0], lo[1], hi[0], hi[1], seen]));
    }
    let rows = px.len().div_ceil(WIDTH); px.resize(rows * WIDTH, [0.0; 4]); let lines = cx.e.gpu.upload_f32(WIDTH as u32, rows as u32, &px);
    pass(cx, &format!("fn at_(i: i32) -> vec4f {{ return textureLoad(in0, vec2i(i % {WIDTH}, i / {WIDTH}), 0); }}
fn face_(q: vec2f, first: i32, lo: vec2f, hi: vec2f, seen: f32, c: vec4f) -> vec4f {{ if (seen <= 0.0 || p.line <= 0.0 || any(q < lo) || any(q > hi)) {{ return vec4f(0.0); }} var d = 9.0;
  let t = min(vec2i((q - lo) / max((hi - lo) / {TILES}.0, vec2f(1e-6))), vec2i({TILES} - 1)); let list = at_(first + t.y * {TILES} + t.x);
  for (var i = 0; i < i32(list.z); i++) {{ let l = at_(i32(list.y) * {WIDTH} + i32(list.x) + i); let e = l.zw - l.xy; let o = q - l.xy; d = min(d, length(o - e * clamp(dot(o, e) / max(dot(e, e), 1e-9), 0.0, 1.0))); }}
  let w = 0.75 / u.res.y; return vec4f(c.rgb, 1.0) * c.a * seen * (1.0 - smoothstep(-w, w, d - p.line * 0.5)); }}
fn px_(uv: vec2f) -> vec4f {{ let q = (uv - 0.5) * vec2f(aspect(), 1.0); let a = face_(q, 0, vec2f(p.ax_, p.ay_), vec2f(p.bx_, p.by_), p.seen_, first_()); let b = face_(q, {}, vec2f(p.cx_, p.cy_), vec2f(p.dx_, p.dy_), p.seen2_, second_()); return a + b * (1.0 - a.a); }}", TILES * TILES), &extra, [Some(&lines), None, None, None, None], d, (0, 1), true).map(Out::Image)
}

#[cfg(test)] mod tests;
