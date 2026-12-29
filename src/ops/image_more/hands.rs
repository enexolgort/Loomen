//! Following hands: `hand_tracking` turns a camera picture into channels, `draw_hands` shows what was found.
use super::follow::{Find, Held, Tracking, exchange};
use super::hand_finder::{Finder, Hand, POINTS};
use super::spot::Photo;
use super::*;

const HELP: &str = "Finds up to two hands in a camera picture, a film or a photo, and follows them. Everything happens on this computer: no picture is kept or sent anywhere.\n\nx and y are the middle of the palm. They go from -0.5 to 0.5 with 0 in the middle of the picture and y upwards, the same numbers that Center of a circle and Translate of a picture use. index_x, index_y, thumb_x and thumb_y are the fingertips. pinch is 1 when thumb and index finger touch, open is 0 for a fist and 1 for a flat hand. size is the length of the palm in picture heights and grows as the hand comes closer. angle is 0 with the fingers up and grows as the hand turns to the left. right is 1 for a right hand and 0 for a left hand. seen fades between 0 and 1. The second hand has the same names with a 2 at the end, such as x2.\n\nWithout a hand the last values stay. Before the first hand, an open hand in the middle is reported with seen at 0.";
pub(super) fn register(v: &mut Vec<OpDef>) {
    v.extend([
        def(Family::Signal, "hand_tracking", "Devices", HELP, hand_tracking).ins(0, 1).takes(I).gives(Family::Signal).always().int("hands", "Hands to look for", 1, 1, 2).tog("mirror", "Mirror (for a webcam)", false).f("smooth_", "Smoothing", 0.5, 0.0, 1.0).f("sure", "How sure to be", 0.5, 0.1, 0.95).menu("lost", "Without a hand", "stay go-to-middle").tog("points", "Add all 21 points", false),
        def(I, "draw_hands", "Generate", "Draws the hands that Hand tracking has found, on a clear background. Turn on 'Add all 21 points' there to see every finger. Lay it over the camera picture with Composite, and leave Mirror off so that both fit.", draw_hands).ins(1, 1).takes(Family::Signal).gives(I).f("line", "Line width", 0.008, 0.0, 0.05).f("dot", "Dot size", 0.014, 0.0, 0.1).color("first", "First hand", [1.0, 0.75, 0.4, 1.0]).color("second", "Second hand", [0.45, 0.8, 0.85, 1.0]).common(),
    ]);
}

// ----- one hand over time -----
/// An open hand in the middle, for the time before any hand was seen.
const REST: [[f32; 2]; POINTS] = [[0.0, -0.13], [-0.065, -0.1], [-0.115, -0.05], [-0.15, -0.005], [-0.18, 0.035], [-0.05, 0.05], [-0.065, 0.12], [-0.073, 0.165], [-0.08, 0.205], [0.0, 0.06], [0.0, 0.14], [0.0, 0.19], [0.0, 0.235], [0.042, 0.045], [0.052, 0.115], [0.058, 0.16], [0.063, 0.2], [0.08, 0.02], [0.103, 0.07], [0.117, 0.105], [0.13, 0.135]];
struct Shown { held: Held<POINTS>, right: f32 }
impl Default for Shown { fn default() -> Self { Shown { held: Held::new(REST.map(|p| [p[0] - 0.0144, p[1] - 0.009, 0.0])), right: 1.0 } } }
impl Shown {
    fn step(&mut self, hand: Option<&Hand>, amount: f32, home: bool, dt: f32) {
        self.held.step(hand.map(|h| &h.at), amount, dt); if let Some(h) = hand { self.right = h.right; return; }
        if home && self.held.ever { let (m, _) = self.palm(); let k = 1.0 - (-dt / 0.7).exp(); for p in &mut self.held.at { p[0] -= m[0] * k; p[1] -= m[1] * k; } }
    }
    fn far(&self, a: usize, b: usize) -> f32 { let (a, b) = (self.held.at[a], self.held.at[b]); ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() }
    /// Middle and size. Seen from the side a palm is narrow but still long, so the larger measure counts.
    fn palm(&self) -> ([f32; 2], f32) { let m = [0, 5, 9, 13, 17].iter().fold([0.0; 2], |a, i| [a[0] + self.held.at[*i][0] / 5.0, a[1] + self.held.at[*i][1] / 5.0]); (m, self.far(0, 9).max(self.far(5, 17) * 1.2)) }
    /// A bent finger is much shorter from root to tip than along its bones.
    fn open(&self) -> f32 { let s: f32 = [5, 9, 13, 17].iter().map(|r| self.far(*r, r + 3) / (self.far(*r, r + 1) + self.far(r + 1, r + 2) + self.far(r + 2, r + 3)).max(1e-6)).sum::<f32>() / 4.0; ((s - 0.45) / 0.5).clamp(0.0, 1.0) }
    fn channels(&self, o: &mut Vec<(String, f32)>, tail: &str, aspect: f32, mirror: bool, points: bool) {
        let fx = if mirror { -1.0 } else { 1.0 } / aspect.max(1e-3); let (m, size) = self.palm(); let up = [(self.held.at[9][0] - self.held.at[0][0]) * if mirror { -1.0 } else { 1.0 }, self.held.at[9][1] - self.held.at[0][1]];
        let pinch = ((0.65 - self.far(4, 8) / size.max(1e-6)) / 0.4).clamp(0.0, 1.0); let mut a = |n: &str, v: f32| o.push((format!("{n}{tail}"), if v.is_finite() { v } else { 0.0 }));
        a("seen", self.held.seen()); a("x", m[0] * fx); a("y", m[1]); a("index_x", self.held.at[8][0] * fx); a("index_y", self.held.at[8][1]); a("thumb_x", self.held.at[4][0] * fx); a("thumb_y", self.held.at[4][1]);
        a("pinch", pinch); a("open", self.open()); a("size", size); a("angle", (-up[0]).atan2(up[1]).to_degrees()); a("right", self.right);
        if points { for (i, p) in self.held.at.iter().enumerate() { let n = name(i); a(&format!("{n}_x"), p[0] * fx); a(&format!("{n}_y"), p[1]); } }
    }
}
/// `wrist`, then `thumb1` to `thumb4`, `index1` to `index4` and so on; 4 is the tip.
fn name(i: usize) -> String { if i == 0 { "wrist".into() } else { format!("{}{}", ["thumb", "index", "middle", "ring", "little"][(i - 1) / 4], (i - 1) % 4 + 1) } }

// ----- the operator -----
impl Find for Finder { type Found = Hand; const NAME: &'static str = "hand finder"; fn new() -> Result<Self, String> { Finder::new() } fn find(&mut self, im: &Photo, most: usize, least: f32) -> [Option<Hand>; 2] { Finder::find(self, im, most, least) } }
#[derive(Default)] struct Hands { eye: Tracking<Finder>, shown: [Shown; 2] }
fn hand_tracking(cx: &mut Cx) -> Res {
    let mut st: Box<Hands> = cx.take(); let most = cx.i("hands").clamp(1, 2) as usize; let least = cx.f("sure").clamp(0.05, 0.99);
    match cx.img(0).cloned() {
        Some(t) => { if let Err(e) = exchange(cx, &mut st.eye, &t, most, least) { *st = Hands::default(); cx.put(st); return Err(e); }
            let n = st.eye.found.iter().take(most).flatten().count(); let sure = st.eye.found.iter().flatten().map(|h| h.sure).fold(0.0, f32::max); cx.info(if !st.eye.looked { "looking for hands".into() } else { format!("{}\nlooking takes {:.0} ms per picture", match n { 0 => "no hand in sight".into(), 1 => format!("1 hand, {:.0}% sure", sure * 100.0), n => format!("{n} hands") }, st.eye.ms) }); }
        // A camera that is off is no reason to stop everything that listens here.
        None => { st.eye.rest(); cx.info("no picture: connect a camera that is turned on, a film or a photo".into()); }
    }
    let aspect = st.eye.aspect(); let (amount, home, mirror, points, dt) = (cx.f("smooth_"), cx.m("lost") == "go-to-middle", cx.b("mirror"), cx.b("points"), cx.e.dt); let mut o = vec![];
    let Hands { eye, shown } = &mut *st; for (i, (s, h)) in shown.iter_mut().zip(eye.found.iter()).take(most).enumerate() { s.step(h.as_ref(), amount, home, dt); s.channels(&mut o, if i == 0 { "" } else { "2" }, aspect, mirror, points); }
    cx.put(st); Ok(Out::Signal(Arc::new(Signal::single(cx.e.g.timeline.fps as f32, o))))
}

// ----- drawing -----
fn draw_hands(cx: &mut Cx) -> Res {
    let s = cx.sig(0).cloned().ok_or("connect Hand tracking")?; if s.val("index_x").is_none() { return Err("the input is not from Hand tracking".into()); }
    let mut v = vec![]; let names: Vec<String> = (0..2).flat_map(|h| (0..POINTS).flat_map(move |i| ["x", "y"].map(|c| format!("h{h}p{i}{c}_"))).chain([format!("h{h}seen_")])).collect();
    for tail in ["", "2"] {
        // Without all points, the palm stands in for them and only thumb and index finger are drawn.
        let get = |n: String| s.val(&format!("{n}{tail}")); for i in 0..POINTS { for c in ["x", "y"] { v.push(get(format!("{}_{c}", name(i))).or_else(|| match i { 4 => get(format!("thumb_{c}")), 8 => get(format!("index_{c}")), _ => None }).or_else(|| get(c.into())).unwrap_or(0.0)); } } v.push(get("seen".into()).unwrap_or(0.0));
    }
    let extra: Vec<(&str, f32)> = names.iter().map(|n| n.as_str()).zip(v).collect(); let list = |h: usize| (0..POINTS).map(|i| format!("vec2f(p.h{h}p{i}x_, p.h{h}p{i}y_)")).collect::<Vec<_>>().join(", ");
    let body = format!("fn hand_(q: vec2f, at: array<vec2f, 21>, seen: f32, c: vec4f) -> vec4f {{ if (seen <= 0.0) {{ return vec4f(0.0); }} var a = at; var d = 9.0; let k = vec2f(aspect(), 1.0);
  var from_ = array<i32, 21>(0, 1, 2, 3, 0, 5, 6, 7, 5, 9, 10, 11, 9, 13, 14, 15, 13, 0, 17, 18, 19); var to_ = array<i32, 21>(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 17, 18, 19, 20);
  for (var i = 0; i < 21; i++) {{ let s = a[from_[i]] * k; let e = a[to_[i]] * k - s; let o = q - s; if (p.line > 0.0) {{ d = min(d, length(o - e * clamp(dot(o, e) / max(dot(e, e), 1e-9), 0.0, 1.0)) - p.line * 0.5); }} if (p.dot > 0.0) {{ d = min(d, length(o) - p.dot * 0.5); d = min(d, length(q - a[to_[i]] * k) - p.dot * 0.5); }} }}
  let w = 0.75 / u.res.y; return vec4f(c.rgb, 1.0) * c.a * seen * (1.0 - smoothstep(-w, w, d)); }}
fn px_(uv: vec2f) -> vec4f {{ let q = (uv - 0.5) * vec2f(aspect(), 1.0); let a = hand_(q, array<vec2f, 21>({}), p.h0seen_, first_()); let b = hand_(q, array<vec2f, 21>({}), p.h1seen_, second_()); return a + b * (1.0 - a.a); }}", list(0), list(1));
    let d = target_size(cx); pass(cx, &body, &extra, [None; 5], d, (0, 1), true).map(Out::Image)
}

#[cfg(test)] mod tests;
