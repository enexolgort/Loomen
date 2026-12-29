//! The shape of a face: a plain reference face, how a found face is turned compared with it, and what mouth, eyes and brows are doing.
//! The found points are first turned back to look straight ahead and brought to the size of the reference face. All measures are taken
//! there, so they stay the same when a face is far away, leans over or looks a little to the side.
use super::face_finder::POINTS;

pub type P3 = [f32; 3];
pub type Points = [P3; POINTS];
fn sub(a: P3, b: P3) -> P3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn dot(a: P3, b: P3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: P3, b: P3) -> P3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn long(a: P3) -> f32 { dot(a, a).sqrt() }
fn times(a: P3, k: f32) -> P3 { a.map(|v| v * k) }
fn far(a: P3, b: P3) -> f32 { long(sub(a, b)) }

/// From forehead to chin in the units of the reference face, which are about a centimetre.
const TALL: f32 = 17.7;
/// The reference face looks this many degrees down when its numbers say straight ahead.
const LEVEL: f32 = 10.0;
/// The middle of the face, half way into the cheeks. It does not move when the mouth opens.
const MIDDLE: P3 = [0.0, -0.6, 1.5];
/// Forehead, nose, eye corners and cheeks: they hardly move when someone talks, smiles or blinks.
const FIRM: [usize; 35] = [10, 67, 297, 109, 338, 151, 9, 8, 168, 6, 197, 195, 5, 4, 1, 33, 263, 133, 362, 127, 356, 234, 454, 93, 323, 116, 345, 117, 346, 50, 280, 103, 332, 54, 284];

/// Google's canonical face model with a round iris added in each eye: x to the person's left, y up, z out of the face.
pub fn model() -> &'static Points {
    static M: std::sync::OnceLock<Box<Points>> = std::sync::OnceLock::new();
    M.get_or_init(|| { let mut m = Box::new([[0.0; 3]; POINTS]); let rows = include_str!("../../../assets/models/face_shape.obj").lines().filter_map(|l| l.strip_prefix("v ")); for (o, l) in m.iter_mut().zip(rows) { for (o, v) in o.iter_mut().zip(l.split_whitespace()) { *o = v.parse().unwrap_or(0.0); } }
        for (at, a, b) in [(468, 33, 133), (473, 362, 263)] { let c = times([m[a][0] + m[b][0], m[a][1] + m[b][1], m[a][2] + m[b][2] + 0.8], 0.5); for (i, d) in [[0.0, 0.0], [0.6, 0.0], [0.0, 0.6], [-0.6, 0.0], [0.0, -0.6]].into_iter().enumerate() { m[at + i] = [c[0] + d[0], c[1] + d[1], c[2]]; } } m })
}

/// How a face is turned and how large it is. `x`, `y` and `z` are its own directions: to its left, up, and where it looks.
#[derive(Clone, Copy, Debug)] pub struct Pose { x: P3, y: P3, z: P3, mid: P3, from: P3, scale: f32 }
impl Pose {
    /// The turn and size that bring the reference face closest to these points.
    pub fn of(q: &[P3]) -> Pose {
        let m = model(); let n = FIRM.len() as f32; let mean = |p: &[P3]| FIRM.iter().fold([0.0; 3], |a, i| [a[0] + p[*i][0] / n, a[1] + p[*i][1] / n, a[2] + p[*i][2] / n]); let (from, mid) = (mean(m), mean(q));
        // Least squares: q = A m. The columns of A are the directions of the face, almost at right angles.
        let (mut mm, mut qm) = ([[0.0f32; 3]; 3], [[0.0f32; 3]; 3]); for i in FIRM { let (a, b) = (sub(m[i], from), sub(q[i], mid)); for r in 0..3 { for c in 0..3 { mm[r][c] += a[r] * a[c]; qm[r][c] += b[r] * a[c]; } } }
        let inv = [cross(mm[1], mm[2]), cross(mm[2], mm[0]), cross(mm[0], mm[1])]; let det = dot(mm[0], inv[0]).max(1e-9);
        let a = |c: usize| [dot(qm[0], inv[c]) / det, dot(qm[1], inv[c]) / det, dot(qm[2], inv[c]) / det];
        let (x, y) = (a(0), a(1)); let lx = long(x).max(1e-6); let x = times(x, 1.0 / lx); let y = sub(y, times(x, dot(x, y))); let ly = long(y).max(1e-6); let y = times(y, 1.0 / ly);
        Pose { x, y, z: cross(x, y), mid, from, scale: (lx + ly) / 2.0 }
    }
    /// The same from numbers: middle, size in picture heights, and angles in degrees.
    pub fn made(at: [f32; 2], size: f32, turn: f32, nod: f32, tilt: f32) -> Pose {
        let ((st, ct), (sn, cn), (sr, cr)) = (turn.to_radians().sin_cos(), nod.to_radians().sin_cos(), tilt.to_radians().sin_cos());
        // First lean, then nod, then turn.
        let go = |p: P3| { let [x, y, z] = [p[0] * cr - p[1] * sr, p[0] * sr + p[1] * cr, p[2]]; let (y, z) = (y * cn + z * sn, z * cn - y * sn); [x * ct + z * st, y, z * ct - x * st] };
        let (s, c) = LEVEL.to_radians().sin_cos(); let (y, z) = (go([0.0, c, s]), go([0.0, -s, c])); Pose { x: go([1.0, 0.0, 0.0]), y, z, mid: [at[0], at[1], 0.0], from: MIDDLE, scale: size / TALL }
    }
    /// From the reference face to the picture, and back.
    pub fn place(&self, p: P3) -> P3 { let d = times(sub(p, self.from), self.scale); [0, 1, 2].map(|i| self.mid[i] + self.x[i] * d[0] + self.y[i] * d[1] + self.z[i] * d[2]) }
    pub fn back(&self, p: P3) -> P3 { let d = times(sub(p, self.mid), 1.0 / self.scale.max(1e-9)); [dot(d, self.x) + self.from[0], dot(d, self.y) + self.from[1], dot(d, self.z) + self.from[2]] }
    pub fn middle(&self) -> P3 { self.place(MIDDLE) }
    pub fn size(&self) -> f32 { self.scale * TALL }
    /// Turn towards the right side of the picture, nod upwards, and lean to the left side of the picture, in degrees.
    pub fn angles(&self) -> [f32; 3] {
        let (s, c) = LEVEL.to_radians().sin_cos(); let z = [0, 1, 2].map(|i| self.z[i] * c + self.y[i] * s); let y = self.y[1] * c - self.z[1] * s; [z[0].atan2(z[2]), z[1].clamp(-1.0, 1.0).asin(), self.x[1].atan2(y)].map(f32::to_degrees)
    }
}

// ----- mouth, eyes, brows -----
/// From 0 to 1. Left and right are the person's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Moves { pub open: f32, pub smile: f32, pub blink_left: f32, pub blink_right: f32, pub brows: f32 }
/// How wide the eyes of someone are when open: the height between the lids as a part of the width, left and right. Eyes differ a lot, so this is learned while watching.
pub const WIDE: [f32; 2] = [0.3; 2];
fn way(v: f32, from: f32, to: f32) -> f32 { ((v - from) / (to - from)).clamp(0.0, 1.0) }
/// How open the left and the right eye are.
pub fn lids(q: &[P3], pose: &Pose) -> [f32; 2] {
    let at = |i: usize| pose.back(q[i]); let eye = |v: [(usize, usize); 3], (a, b): (usize, usize)| v.iter().map(|(a, b)| at(*a)[1] - at(*b)[1]).sum::<f32>().max(0.0) / 3.0 / far(at(a), at(b)).max(1e-6);
    [eye([(386, 374), (385, 380), (387, 373)], (263, 362)), eye([(159, 145), (158, 153), (160, 144)], (33, 133))]
}
/// Learns how wide open eyes are. Closed eyes teach nothing.
pub fn learn(wide: &mut [f32; 2], now: [f32; 2], dt: f32) { for (w, n) in wide.iter_mut().zip(now) { if n > *w * 0.55 && n.is_finite() { *w += (n - *w) * (1.0 - (-dt / if n > *w { 1.0 } else { 15.0 }).exp()); } *w = w.clamp(0.12, 0.6); } }
pub fn moves(q: &[P3], wide: [f32; 2]) -> Moves {
    let pose = Pose::of(q); let at = |i: usize| pose.back(q[i]); let [l, r] = lids(q, &pose); let shut = |n: f32, w: f32| 1.0 - way(n / w, 0.5, 0.8);
    // A smile makes the mouth wider and lifts its corners towards the nose.
    let (a, b) = (at(61), at(291)); let smile = (far(a, b) - 5.4) / 1.5 * 0.5 + ((a[1] + b[1]) / 2.0 - at(2)[1] + 2.5) / 0.9 * 0.5;
    let brow = |v: [usize; 5], c: [usize; 2]| v.iter().map(|i| at(*i)[1]).sum::<f32>() / 5.0 - (at(c[0])[1] + at(c[1])[1]) / 2.0;
    let m = [way(far(at(13), at(14)), 0.6, 3.6), way(smile, 0.15, 0.9), shut(l, wide[0]), shut(r, wide[1]), way((brow([70, 63, 105, 66, 107], [33, 133]) + brow([300, 293, 334, 296, 336], [263, 362])) / 2.0, 2.4, 3.2)].map(|v| if v.is_finite() { v } else { 0.0 });
    Moves { open: m[0], smile: m[1], blink_left: m[2], blink_right: m[3], brows: m[4] }
}

// ----- outlines -----
/// Every line of the net of small triangles that covers a face, each once.
pub fn net() -> &'static [[usize; 2]] {
    static N: std::sync::OnceLock<Vec<[usize; 2]>> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        let mut n = std::collections::BTreeSet::new();
        for l in include_str!("../../../assets/models/face_shape.obj").lines().filter_map(|l| l.strip_prefix("f ")) {
            let c: Vec<usize> = l.split_whitespace().filter_map(|c| c.split('/').next()?.parse::<usize>().ok()?.checked_sub(1)).collect();
            for i in 0..c.len() { let (a, b) = (c[i], c[(i + 1) % c.len()]); if a != b && a.max(b) < POINTS { n.insert([a.min(b), a.max(b)]); } }
        }
        n.into_iter().collect()
    })
}
/// The lines of a face, each a chain of points, and whether it closes.
pub const LINES: [(&[usize], bool); 9] = [(&EDGE, true), (&EYE_RIGHT, true), (&EYE_LEFT, true), (&[70, 63, 105, 66, 107, 55, 65, 52, 53, 46], true), (&[300, 293, 334, 296, 336, 285, 295, 282, 283, 276], true), (&LIPS, true), (&LIPS_IN, true), (&[168, 6, 197, 195, 5, 4], false), (&[64, 98, 97, 2, 326, 327, 294], false)];
const EDGE: [usize; 36] = [10, 338, 297, 332, 284, 251, 389, 356, 454, 323, 361, 288, 397, 365, 379, 378, 400, 377, 152, 148, 176, 149, 150, 136, 172, 58, 132, 93, 234, 127, 162, 21, 54, 103, 67, 109];
const EYE_RIGHT: [usize; 16] = [33, 7, 163, 144, 145, 153, 154, 155, 133, 173, 157, 158, 159, 160, 161, 246];
const EYE_LEFT: [usize; 16] = [263, 249, 390, 373, 374, 380, 381, 382, 362, 398, 384, 385, 386, 387, 388, 466];
const LIPS: [usize; 20] = [61, 146, 91, 181, 84, 17, 314, 405, 321, 375, 291, 409, 270, 269, 267, 0, 37, 39, 40, 185];
const LIPS_IN: [usize; 20] = [78, 95, 88, 178, 87, 14, 317, 402, 318, 324, 308, 415, 310, 311, 312, 13, 82, 81, 80, 191];
/// The reference face with these movements, looking straight ahead. Only the outlines take part.
pub fn made(v: &Moves) -> Box<Points> {
    let m = model(); let mut o = Box::new(*m);
    for (ring, shut) in [(&EYE_RIGHT, v.blink_right), (&EYE_LEFT, v.blink_left)] { let (a, b) = (m[ring[0]], m[ring[8]]); for i in ring { let line = a[1] + (b[1] - a[1]) * (m[*i][0] - a[0]) / (b[0] - a[0]) - 0.15; o[*i][1] += (line - m[*i][1]) * shut * 0.95; } }
    for (i, p) in o.iter_mut().enumerate() { let q = m[i]; let side = (q[0].abs() / 2.46).min(1.0);
        let (low, lips) = (LIPS[1..10].contains(&i) || LIPS_IN[1..10].contains(&i), LIPS.contains(&i) || LIPS_IN.contains(&i));
        if lips { p[0] += q[0] * 0.25 * v.smile; p[1] += v.smile * 0.9 * side * side; if low { p[1] -= v.open * 3.0 * (1.0 - side * side); } }
        if EDGE.contains(&i) { p[1] -= v.open * 2.4 * way(-q[1], 4.0, 8.0); }
        if [70, 63, 105, 66, 107, 55, 65, 52, 53, 46, 300, 293, 334, 296, 336, 285, 295, 282, 283, 276].contains(&i) { p[1] += v.brows * 0.97; }
    } o
}
