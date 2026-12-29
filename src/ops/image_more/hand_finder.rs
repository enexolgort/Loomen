//! Finds hands in a picture with the two hand networks in assets/models: the first finds palms anywhere in the picture, the second
//! finds 21 points on one hand. Once a hand is known, its own points say where to look in the next picture, and the first network rests.
use super::cutout::net::Net;

/// Places on the hand, in the order of the network: the wrist, then four per finger from its root to its tip, thumb first.
pub const POINTS: usize = 21;
const PALM: usize = 192;
const HAND: usize = 224;
type P = [f32; 2];
fn sub(a: P, b: P) -> P { [a[0] - b[0], a[1] - b[1]] }
fn len(a: P) -> f32 { a[0].hypot(a[1]) }

/// Red, green, blue and alpha from 0 to 255, top row first.
pub struct Photo { pub w: usize, pub h: usize, pub px: Vec<u8> }
/// A turned square of the picture, in pixels. `down` is the direction from the fingers to the wrist, one long.
#[derive(Clone, Copy, Debug)] pub struct Square { pub mid: P, pub side: f32, pub down: P }
impl Square {
    fn right(&self) -> P { [self.down[1], -self.down[0]] }
    /// From -0.5 to 0.5 inside the square to a place in the picture.
    fn place(&self, u: f32, v: f32) -> P { let (r, d, s) = (self.right(), self.down, self.side); [self.mid[0] + (r[0] * u + d[0] * v) * s, self.mid[1] + (r[1] * u + d[1] * v) * s] }
}
impl Photo {
    /// The square as `n` by `n` numbers from 0 to 1: all red, then green, then blue. Outside the picture everything is black.
    pub fn cut(&self, q: &Square, n: usize) -> Vec<f32> {
        // Large squares are averaged from several places per pixel, or thin things would vanish.
        let k = (q.side / n as f32).round().clamp(1.0, 4.0) as usize; let (step, scale) = (1.0 / (n * k) as f32, 1.0 / (255 * k * k) as f32); let mut o = vec![[0.0f32; 3]; n * n]; let (wide, high) = (self.w as isize, self.h as isize); let r = q.right();
        for y in 0..n * k { let v = (y as f32 + 0.5) * step - 0.5; let start = q.place(0.5 * step - 0.5, v); let line = &mut o[y / k * n..][..n]; for x in 0..n * k {
            let along = x as f32 * step * q.side; let (px, py) = (start[0] + r[0] * along - 0.5, start[1] + r[1] * along - 0.5); let (fx, fy) = (px.floor(), py.floor()); let (ix, iy, tx, ty) = (fx as isize, fy as isize, px - fx, py - fy);
            if ix < -1 || iy < -1 || ix >= wide || iy >= high { continue; } let c = &mut line[x / k]; let (l, m) = ((1.0 - ty) * scale, ty * scale); let w = [(1.0 - tx) * l, tx * l, (1.0 - tx) * m, tx * m];
            if ix >= 0 && iy >= 0 && ix + 1 < wide && iy + 1 < high { let at = (iy as usize * self.w + ix as usize) * 4; let (a, b) = (&self.px[at..at + 8], &self.px[at + self.w * 4..][..8]); for i in 0..3 { c[i] += a[i] as f32 * w[0] + a[i + 4] as f32 * w[1] + b[i] as f32 * w[2] + b[i + 4] as f32 * w[3]; } continue; }
            for (i, w) in w.into_iter().enumerate() { let (x, y) = (ix + (i & 1) as isize, iy + (i >> 1) as isize); if x < 0 || y < 0 || x >= wide || y >= high { continue; } let p = &self.px[(y as usize * self.w + x as usize) * 4..][..3]; for i in 0..3 { c[i] += p[i] as f32 * w; } }
        } } (0..3).flat_map(|i| o.iter().map(move |c| c[i])).collect()
    }
}

/// A palm as the first network sees it, in parts of its square picture: middle and size of the box, the wrist and the root of the middle finger.
#[derive(Clone, Debug, PartialEq)] pub struct Palm { pub sure: f32, pub mid: P, pub size: P, pub wrist: P, pub middle: P }
/// The network answers for a fixed grid of places: two answers for each of 24 x 24 places, then six for each of 12 x 12.
fn grid() -> impl Iterator<Item = P> { [(24, 2), (12, 6)].into_iter().flat_map(|(n, k)| (0..n * n * k).map(move |i| [((i / k % n) as f32 + 0.5) / n as f32, ((i / k / n) as f32 + 0.5) / n as f32])) }
/// `boxes` holds 18 numbers per place: how far the middle is from it, the size, and seven points. `scores` says how likely a palm is there.
pub fn read_palms(boxes: &[f32], scores: &[f32], least: f32) -> Vec<Palm> {
    let mut v: Vec<Palm> = grid().zip(boxes.chunks_exact(18)).zip(scores).filter_map(|((a, b), s)| { let sure = 1.0 / (1.0 + (-s.clamp(-100.0, 100.0)).exp()); let at = |i: usize| [a[0] + b[i] / PALM as f32, a[1] + b[i + 1] / PALM as f32];
        (sure >= least && b[2] > 0.0 && b[3] > 0.0).then(|| Palm { sure, mid: at(0), size: [b[2] / PALM as f32, b[3] / PALM as f32], wrist: at(4), middle: at(8) }) }).collect();
    v.sort_by(|a, b| b.sure.total_cmp(&a.sure)); distinct(v)
}
/// The same palm is reported many times. Of boxes that lie on each other only the surest is kept.
fn distinct(v: Vec<Palm>) -> Vec<Palm> { let mut o: Vec<Palm> = vec![]; for p in v { if o.iter().all(|q| overlap(p.mid, p.size, q.mid, q.size) < 0.3) { o.push(p); } } o }
/// Shared area of two boxes as a part of the area they cover together.
fn overlap(a: P, s: P, b: P, t: P) -> f32 { let side = |i: usize| ((a[i] + s[i] / 2.0).min(b[i] + t[i] / 2.0) - (a[i] - s[i] / 2.0).max(b[i] - t[i] / 2.0)).max(0.0); let both = side(0) * side(1); both / (s[0] * s[1] + t[0] * t[1] - both).max(1e-9) }

/// One hand. Points are in picture heights from the middle of the picture, y upwards, z towards the camera.
#[derive(Clone, Debug)] pub struct Hand { pub at: [[f32; 3]; POINTS], /// 1 for a right hand, 0 for a left hand.
    pub right: f32, pub sure: f32 }
pub struct Finder { palms: Net, points: Net, /// Where each known hand is expected in the next picture.
    next: [Option<Square>; 2], right: [f32; 2], count: u32 }
/// The first network found this palm: where to look for the whole hand.
fn around_palm(p: &Palm, whole: &Square) -> Square {
    let at = |q: P| whole.place(q[0] - 0.5, q[1] - 0.5); let d = sub(at(p.wrist), at(p.middle)); let l = len(d).max(1e-6); let down = [d[0] / l, d[1] / l]; let (m, s) = (at(p.mid), [p.size[0] * whole.side, p.size[1] * whole.side]);
    Square { mid: [m[0] - down[0] * s[1] * 0.5, m[1] - down[1] * s[1] * 0.5], side: s[0].max(s[1]) * 2.6, down }
}
/// Where to look for a hand whose points are known. The fingertips are left out, because they move the most.
fn around_hand(p: &[P]) -> Square {
    let m = [(p[6][0] + p[14][0]) / 4.0 + p[10][0] / 2.0, (p[6][1] + p[14][1]) / 4.0 + p[10][1] / 2.0]; let d = sub(p[0], m); let l = len(d).max(1e-6); let down = [d[0] / l, d[1] / l]; let one = Square { mid: [0.0; 2], side: 1.0, down }; let r = one.right();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]); for i in [0, 1, 2, 3, 5, 6, 9, 10, 13, 14, 17, 18] { for (k, v) in [p[i][0] * r[0] + p[i][1] * r[1], p[i][0] * down[0] + p[i][1] * down[1]].into_iter().enumerate() { lo[k] = lo[k].min(v); hi[k] = hi[k].max(v); } }
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]); Square { mid: one.place((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0 - h * 0.1), side: w.max(h) * 2.0, down }
}
/// Middle of the palm and its size, in pixels.
fn palm_of(p: &[P]) -> (P, f32) { let m = [0, 5, 9, 13, 17].iter().fold([0.0; 2], |a, i| [a[0] + p[*i][0] / 5.0, a[1] + p[*i][1] / 5.0]); (m, len(sub(p[0], p[9])).max(len(sub(p[5], p[17])))) }
fn same(a: &[P], b: &[P]) -> bool { let ((a, s), (b, t)) = (palm_of(a), palm_of(b)); len(sub(a, b)) < s.max(t) * 0.5 }

/// Points in pixels with depth, how likely it is a hand, and how likely it is a right one.
type Look = (Vec<P>, Vec<f32>, f32, f32);
impl Finder {
    pub fn new() -> Result<Finder, String> { Ok(Finder { palms: Net::load(include_bytes!("../../../assets/models/hand_palm.onnx"), PALM, PALM)?, points: Net::load(include_bytes!("../../../assets/models/hand_points.onnx"), HAND, HAND)?, next: [None; 2], right: [0.5; 2], count: 0 }) }
    fn look(&self, im: &Photo, q: &Square) -> Look {
        let r = self.points.answers(im.cut(q, HAND)); let k = 1.0 / HAND as f32; let p = r[0].chunks_exact(3);
        (p.clone().map(|c| q.place(c[0] * k - 0.5, c[1] * k - 0.5)).collect(), p.map(|c| -c[2] * k * q.side).collect(), r[1][0], r[2][0])
    }
    pub fn palms(&self, im: &Photo, least: f32) -> Vec<Square> {
        let whole = Square { mid: [im.w as f32 / 2.0, im.h as f32 / 2.0], side: im.w.max(im.h) as f32, down: [0.0, 1.0] }; let r = self.palms.answers(im.cut(&whole, PALM)); read_palms(&r[0], &r[1], least).iter().map(|p| around_palm(p, &whole)).collect()
    }
    /// The hands in the next picture. A hand keeps its place in the list for as long as it stays in sight. `least`: how sure to be, 0 to 1.
    pub fn find(&mut self, im: &Photo, most: usize, least: f32) -> [Option<Hand>; 2] {
        let most = most.clamp(1, 2); self.next[most..].fill(None); let mut got: [Option<Look>; 2] = [None, None];
        // Two hands are looked at side by side.
        match self.next { [Some(a), Some(b)] => { let me = &*self; let (x, y) = std::thread::scope(|s| { let t = s.spawn(|| me.look(im, &a)); let y = me.look(im, &b); (t.join().ok(), y) }); got = [x, Some(y)]; } [a, b] => for (g, q) in got.iter_mut().zip([a, b]) { *g = q.map(|q| self.look(im, &q)); } }
        for g in &mut got { if g.as_ref().is_some_and(|g| g.2.is_nan() || g.2 < least) { *g = None; } }
        if let [Some(a), Some(b)] = &got && same(&a.0, &b.0) { got[1] = None; }
        // While one hand is in sight, looking for the second now and then is enough.
        let have = got.iter().flatten().count(); self.count = self.count.wrapping_add(1);
        if have == 0 || (have < most && self.count.is_multiple_of(4)) { for q in self.palms(im, least).into_iter().take(4) {
            let Some(free) = (0..most).find(|i| got[*i].is_none()) else { break }; let l = self.look(im, &q); if l.2.is_nan() || l.2 < least || got.iter().flatten().any(|g| same(&g.0, &l.0)) { continue; } self.right[free] = l.3; got[free] = Some(l);
        } }
        let (w, h) = (im.w as f32, im.h as f32); let mut i = 0;
        got.map(|g| { let k = i; i += 1; self.next[k] = g.as_ref().map(|g| around_hand(&g.0)); g.map(|(p, z, sure, right)| { self.right[k] += (right - self.right[k]) * 0.2; let mut at = [[0.0; 3]; POINTS]; for (o, (p, z)) in at.iter_mut().zip(p.iter().zip(&z)) { *o = [(p[0] - w / 2.0) / h, (h / 2.0 - p[1]) / h, z / h]; } Hand { at, right: (self.right[k] > 0.5) as u8 as f32, sure } }) })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    /// A left hand in front of a dark wall; see assets/models/README.md.
    pub fn photo() -> image::RgbaImage { image::load_from_memory(include_bytes!("../../../assets/models/test_hand.jpg")).unwrap().to_rgba8() }
    pub fn of(im: &image::RgbaImage) -> Photo { Photo { w: im.width() as usize, h: im.height() as usize, px: im.as_raw().clone() } }
    fn squeezed(im: &image::RgbaImage, n: usize) -> Vec<f32> { let (w, h) = (im.width() as usize, im.height() as usize); (0..3).flat_map(|c| (0..n * n).map(move |i| im.get_pixel((i % n * w / n) as u32, (i / n * h / n) as u32)[c] as f32 / 255.0)).collect() }
    fn close(a: &[f32], b: &[f32], by: f32) { assert_eq!(a.len(), b.len()); for (a, b) in a.iter().zip(b) { assert!((a - b).abs() < by, "{a} is not {b}"); } }
    /// Numbers from another program (tract) running the same networks on the same picture. Together they use every kind of layer.
    #[test] fn networks_match_a_reference() {
        let f = Finder::new().unwrap(); let im = photo(); let r = f.palms.answers(squeezed(&im, PALM)); assert_eq!((r[0].len(), r[1].len()), (2016 * 18, 2016)); let best = (0..2016).max_by(|a, b| r[1][*a].total_cmp(&r[1][*b])).unwrap(); assert_eq!(best, 1688); close(&[r[1][best]], &[4.569009], 0.01);
        close(&r[0][best * 18..][..18], &[3.2258575, -1.8151417, 80.6315, 80.65981, 15.157219, 35.508278, -14.033107, -37.866646, 4.1371837, -38.717777, 22.610292, -35.444897, 40.83231, -28.941055, -11.524833, 26.0155, -35.85638, 5.625789], 0.02);
        let r = f.points.answers(squeezed(&im, HAND)); assert_eq!(r[0].len(), 63); close(&r[0][..18], &[119.97991, 176.35716, 0.0, 83.43045, 161.7163, -4.523973, 58.3191, 135.69983, -5.959793, 47.41092, 110.64176, -7.5125995, 36.265198, 94.56184, -9.109602, 85.709595, 99.88749, 1.8059101], 0.05);
        close(&r[0][60..], &[170.18604, 58.647606, -6.0241785], 0.05); close(&[r[1][0], r[2][0]], &[0.99644375, 0.20562589], 1e-3); close(&r[3][..3], &[0.007755127, 0.08534312, -0.018075101], 1e-3);
        assert!(Net::load(&include_bytes!("../../../assets/models/hand_points.onnx")[..1_000_000], HAND, HAND).is_err());
    }
    #[test] fn palms_are_read_and_doubles_dropped() {
        let (mut b, mut s) = (vec![0.0; 2016 * 18], vec![-9.0; 2016]);
        // The 31st place of the fine grid is column 6 of row 1 after 24 x 2 answers; the last answer is the bottom right corner of the coarse grid.
        let mut put = |i: usize, score: f32, v: &[(usize, f32)]| { s[i] = score; b[i * 18 + 2] = 48.0; b[i * 18 + 3] = 48.0; for (k, x) in v { b[i * 18 + k] = *x; } };
        put(48 + 12, 2.0, &[(0, 4.0), (4, 0.0), (5, 19.2), (9, -19.2)]); put(48 + 13, 3.0, &[(0, 4.0), (1, 2.0), (4, 0.0), (5, 19.2), (9, -19.2)]); put(2015, 1.0, &[]); put(700, 0.2, &[]);
        let p = read_palms(&b, &s, 0.6); assert_eq!(p.len(), 2, "{p:?}"); let a = &p[0]; assert!((a.sure - 0.9526).abs() < 1e-3); close(&a.mid, &[6.5 / 24.0 + 4.0 / 192.0, 1.5 / 24.0 + 2.0 / 192.0], 1e-5); close(&a.size, &[0.25; 2], 1e-5); close(&a.wrist, &[6.5 / 24.0, 1.5 / 24.0 + 0.1], 1e-5); close(&p[1].mid, &[11.5 / 12.0; 2], 1e-5);
        assert_eq!(read_palms(&b, &s, 0.5).len(), 3); b[2015 * 18] = f32::NAN; s[2015] = f32::NAN; assert_eq!(read_palms(&b, &s, 0.6).len(), 1);
    }
    #[test] fn squares_are_cut_out_turned() {
        // Red grows to the right and green downwards.
        let im = Photo { w: 100, h: 60, px: (0..6000).flat_map(|i| [(i % 100 * 2) as u8, (i / 100 * 4) as u8, 0, 255]).collect() }; let get = |v: &[f32], n: usize, x: usize, y: usize| [v[y * n + x] * 255.0 / 2.0, v[n * n + y * n + x] * 255.0 / 4.0];
        let v = im.cut(&Square { mid: [50.0, 30.0], side: 20.0, down: [0.0, 1.0] }, 20); close(&get(&v, 20, 0, 0), &[40.0, 20.0], 0.01); close(&get(&v, 20, 19, 5), &[59.0, 25.0], 0.01);
        // Fingers point to the right: the top of the cut-out is the right side.
        let v = im.cut(&Square { mid: [50.0, 30.0], side: 20.0, down: [-1.0, 0.0] }, 20); close(&get(&v, 20, 0, 0), &[59.0, 20.0], 0.01); close(&get(&v, 20, 19, 19), &[40.0, 39.0], 0.01);
        let v = im.cut(&Square { mid: [0.0, 0.0], side: 20.0, down: [0.0, 1.0] }, 10); assert!(v[0] == 0.0 && v[99] > 0.0);
    }
    /// The same hand, however it is turned: the tips of all fingers are where they are in the photo.
    #[test] fn finds_the_points_of_a_hand() {
        let im = photo(); let (w, h) = (im.width() as f32, im.height() as f32); const TIPS: [(usize, [f32; 2]); 6] = [(0, [214.0, 370.0]), (4, [65.0, 198.0]), (8, [112.0, 86.0]), (12, [179.0, 57.0]), (16, [237.0, 69.0]), (20, [304.0, 123.0])];
        let turned = [im.clone(), image::imageops::rotate90(&im), image::imageops::rotate180(&im), image::imageops::flip_horizontal(&im)];
        for (k, t) in turned.iter().enumerate() { let mut f = Finder::new().unwrap(); for round in 0..2 {
            let r = f.find(&of(t), 1, 0.5); let a = r[0].as_ref().unwrap_or_else(|| panic!("nothing found, {k}")); assert!(r[1].is_none() && a.sure > 0.8 && a.right == (k == 3) as u8 as f32, "{k}: {} {}", a.sure, a.right); let (tw, th) = (t.width() as f32, t.height() as f32);
            for (i, p) in TIPS { let want = match k { 0 => p, 1 => [h - p[1], p[0]], 2 => [w - p[0], h - p[1]], _ => [w - p[0], p[1]] }; let got = [a.at[i][0] * th + tw / 2.0, th / 2.0 - a.at[i][1] * th]; assert!(len(sub(got, want)) < 22.0, "{k} {round} {i}: {got:?} is not {want:?}"); }
        } }
    }
    #[test] fn a_portrait_without_hands_has_none() {
        let im = image::load_from_memory(include_bytes!("../../../assets/models/test_person.jpg")).unwrap().to_rgba8(); let r = Finder::new().unwrap().find(&of(&im), 2, 0.5); assert!(r[0].is_none() && r[1].is_none(), "{r:?}");
    }
    /// How long it takes: `cargo test --release hand_speed -- --ignored --nocapture`
    #[test] #[ignore] fn hand_speed() {
        let mut f = Finder::new().unwrap(); let im = photo(); let ms = |t: std::time::Instant, n: f32| t.elapsed().as_secs_f32() * 1000.0 / n; let mut two = image::RgbaImage::from_pixel(768, 432, image::Rgba([70, 74, 72, 255])); let one = image::imageops::resize(&im, 340, 400, image::imageops::FilterType::Triangle); image::imageops::overlay(&mut two, &one, 20, 16); image::imageops::overlay(&mut two, &image::imageops::flip_horizontal(&one), 400, 16); let two = of(&two); let none = Photo { px: vec![90; 768 * 432 * 4], w: 768, h: 432 };
        for (n, net, k) in [("palm network", &f.palms, PALM), ("point network", &f.points, HAND)] { let v = squeezed(&im, k); let t = std::time::Instant::now(); for _ in 0..50 { std::hint::black_box(net.answers(v.clone())); } println!("{n}: {:.1} ms", ms(t, 50.0)); }
        for (n, im, most) in [("no hand", &none, 2), ("one hand", &two, 1), ("two hands", &two, 2)] { f.find(im, most, 0.5); let t = std::time::Instant::now(); let mut c = 0; for _ in 0..60 { c += f.find(im, most, 0.5).iter().flatten().count(); } println!("{n}: {:.1} ms per picture ({} found)", ms(t, 60.0), c / 60); }
    }
}
