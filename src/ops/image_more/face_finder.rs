//! Finds faces in a picture with the face networks in assets/models: two of them find faces anywhere in the picture, one far ones and one
//! near ones, the third finds 478 points on one face. Once a face is known, its own points say where to look next, and the first two rest.
//! They only say where a face is and how it is shaped at this moment, never whose face it is.
use super::cutout::net::Net;
use super::spot::*;

/// Places on the face, in the order of the network: 468 all over the skin, then five on each iris.
pub const POINTS: usize = 478;
/// Picture sizes of the networks for near and for far faces.
const NEAR: usize = 128;
const FAR: usize = 192;
const FACE: usize = 256;
/// The outer corners of the right and the left eye. Left and right are always the person's own.
const EYES: [usize; 2] = [33, 263];

/// A face as the first networks see it, in parts of their square picture: middle and size of the box, right eye and left eye.
#[derive(Clone, Debug, PartialEq)] pub struct Spot { pub sure: f32, pub mid: P, pub size: P, pub eyes: [P; 2] }
/// The networks answer for fixed grids of places: rows and columns, and answers for each place.
const NEAR_GRID: &[(usize, usize)] = &[(16, 2), (8, 6)];
const FAR_GRID: &[(usize, usize)] = &[(48, 1)];
/// `boxes` holds 16 numbers per place, in pixels of a picture `side` wide: how far the middle is from it, the size, and six points. `scores` says how likely a face is there.
pub fn read_faces(grid: &[(usize, usize)], side: usize, boxes: &[f32], scores: &[f32], least: f32) -> Vec<Spot> {
    let places = grid.iter().flat_map(|&(n, k)| (0..n * n * k).map(move |i| [((i / k % n) as f32 + 0.5) / n as f32, ((i / k / n) as f32 + 0.5) / n as f32])); let side = side as f32;
    places.zip(boxes.chunks_exact(16)).zip(scores).filter_map(|((a, b), s)| { let sure = likely(*s); let at = |i: usize| [a[0] + b[i] / side, a[1] + b[i + 1] / side];
        (sure >= least && b[2] > 0.0 && b[3] > 0.0).then(|| Spot { sure, mid: at(0), size: [b[2] / side, b[3] / side], eyes: [at(4), at(6)] }) }).collect()
}
fn likely(x: f32) -> f32 { 1.0 / (1.0 + (-x.clamp(-100.0, 100.0)).exp()) }

/// One face. Points are in picture heights from the middle of the picture, y upwards, z towards the camera.
#[derive(Clone, Debug)] pub struct Face { pub at: Box<[[f32; 3]; POINTS]>, pub sure: f32 }
pub struct Finder { near: Net, far: Net, points: Net, /// Where each known face is expected in the next picture.
    next: [Option<Square>; 2], count: u32 }
/// Points down from the line between the eyes.
fn down(eyes: [P; 2]) -> P { let d = sub(eyes[1], eyes[0]); let l = len(d); if l > 1e-6 { [-d[1] / l, d[0] / l] } else { [0.0, 1.0] } }
/// One of the first networks found this face: where to look for its points.
fn around_spot(p: &Spot, whole: &Square) -> Square { let at = |q: P| whole.place(q[0] - 0.5, q[1] - 0.5); Square { mid: at(p.mid), side: p.size[0].max(p.size[1]) * whole.side * 1.5, down: down(p.eyes.map(at)) } }
/// Where to look for a face whose points are known.
fn around_face(p: &[P]) -> Square {
    let one = Square { mid: [0.0; 2], side: 1.0, down: down(EYES.map(|i| p[i])) }; let (r, d) = (one.right(), one.down); let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in p { for (k, v) in [q[0] * r[0] + q[1] * r[1], q[0] * d[0] + q[1] * d[1]].into_iter().enumerate() { lo[k] = lo[k].min(v); hi[k] = hi[k].max(v); } }
    Square { mid: one.place((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0), side: (hi[0] - lo[0]).max(hi[1] - lo[1]) * 1.5, down: one.down }
}
fn same(a: &Look, b: &Look) -> bool { let of = |l: &Look| { let q = around_face(&l.0); (q.mid, q.side / 1.5) }; let ((a, s), (b, t)) = (of(a), of(b)); len(sub(a, b)) < s.max(t) * 0.5 }

/// Points in pixels with depth, and how likely it is a face.
type Look = (Vec<P>, Vec<f32>, f32);
impl Finder {
    pub fn new() -> Result<Finder, String> { Ok(Finder { near: Net::load(include_bytes!("../../../assets/models/face_near.onnx"), NEAR, NEAR)?, far: Net::load(include_bytes!("../../../assets/models/face_far.onnx"), FAR, FAR)?, points: Net::load(include_bytes!("../../../assets/models/face_points.onnx"), FACE, FACE)?, next: [None; 2], count: 0 }) }
    fn look(&self, im: &Photo, q: &Square) -> Look {
        let r = self.points.answers(im.cut(q, FACE)); let k = 1.0 / FACE as f32; let p = r[0].chunks_exact(3);
        (p.clone().map(|c| q.place(c[0] * k - 0.5, c[1] * k - 0.5)).collect(), p.map(|c| -c[2] * k * q.side).collect(), likely(r[1][0]))
    }
    pub fn spots(&self, im: &Photo, least: f32) -> Vec<Square> {
        let whole = Square { mid: [im.w as f32 / 2.0, im.h as f32 / 2.0], side: im.w.max(im.h) as f32, down: [0.0, 1.0] };
        // These networks count from -1 to 1. They are never as sure as the third one, which has the last word.
        let least = least.min(0.5); let ask = |net: &Net, grid, n: usize| { let r = net.answers(im.cut(&whole, n).into_iter().map(|x| x * 2.0 - 1.0).collect()); read_faces(grid, n, &r[0], &r[1], least) };
        let mut v = std::thread::scope(|s| { let near = s.spawn(|| ask(&self.near, NEAR_GRID, NEAR)); let mut v = ask(&self.far, FAR_GRID, FAR); v.extend(near.join().unwrap_or_default()); v });
        v.sort_by(|a, b| b.sure.total_cmp(&a.sure)); distinct(v, |p| (p.mid, p.size)).iter().map(|p| around_spot(p, &whole)).collect()
    }
    /// Where to look for faces that are not in sight yet. The boxes are only rough, so each is looked at once to place it well.
    fn fresh(&self, im: &Photo, least: f32, have: &[Option<Look>; 2]) -> Vec<Square> {
        self.spots(im, least).into_iter().filter(|q| have.iter().flatten().all(|g| { let k = around_face(&g.0); len(sub(k.mid, q.mid)) > k.side * 0.3 })).take(4).map(|q| { let l = self.look(im, &q); if l.2 >= least { around_face(&l.0) } else { q } }).collect()
    }
    /// The faces in the next picture. A face keeps its place in the list for as long as it stays in sight. `least`: how sure to be, 0 to 1.
    pub fn find(&mut self, im: &Photo, most: usize, least: f32) -> [Option<Face>; 2] {
        let most = most.clamp(1, 2); self.next[most..].fill(None); let mut count = self.count; let me = &*self;
        let (got, _) = chase(&me.next, most, &mut count, |q| Some(me.look(im, q)).filter(|l| l.2 >= least), |have| me.fresh(im, least, have), same); self.count = count;
        let (w, h) = (im.w as f32, im.h as f32); self.next = [0, 1].map(|k| got[k].as_ref().map(|g| around_face(&g.0)));
        got.map(|g| g.map(|(p, z, sure)| { let mut at = Box::new([[0.0; 3]; POINTS]); for (o, (p, z)) in at.iter_mut().zip(p.iter().zip(&z)) { *o = [(p[0] - w / 2.0) / h, (h / 2.0 - p[1]) / h, z / h]; } Face { at, sure } }))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    /// Four heads side by side, 240 by 300 each; see assets/models/README.md. 0: looking at us, 1: yawning, 2: a statue with closed eyes, 3: the same statue from the side.
    pub fn head(i: u32) -> image::RgbaImage { image::load_from_memory(include_bytes!("../../../assets/models/test_faces.jpg")).unwrap().crop_imm(i * 240, 0, 240, 300).to_rgba8() }
    pub fn of(im: &image::RgbaImage) -> Photo { Photo { w: im.width() as usize, h: im.height() as usize, px: im.as_raw().clone() } }
    fn squeezed(im: &image::RgbaImage, n: usize) -> Vec<f32> { let (w, h) = (im.width() as usize, im.height() as usize); (0..3).flat_map(|c| (0..n * n).map(move |i| im.get_pixel((i % n * w / n) as u32, (i / n * h / n) as u32)[c] as f32 / 255.0)).collect() }
    fn close(a: &[f32], b: &[f32], by: f32) { assert_eq!(a.len(), b.len()); for (a, b) in a.iter().zip(b) { assert!((a - b).abs() < by, "{a} is not {b}"); } }
    /// Numbers from another program (tract) running the same networks on the same picture.
    #[test] fn networks_match_a_reference() {
        let f = Finder::new().unwrap(); let im = image::load_from_memory(include_bytes!("../../../assets/models/test_faces.jpg")).unwrap().to_rgba8(); let two = |n| squeezed(&im, n).into_iter().map(|x| x * 2.0 - 1.0).collect::<Vec<f32>>();
        let r = f.near.answers(two(NEAR)); assert_eq!((r[0].len(), r[1].len()), (896 * 16, 896)); close(&r[1][233..234], &[-1.302292], 0.01); close(&r[0][233 * 16..][..16], &[5.534801, -1.1869532, 32.517685, 32.517654, 5.9752274, -8.577353, 14.562073, -9.682846, 15.320105, -2.919739, 13.258647, 4.68028, -9.563726, -4.15244, 11.102995, -6.640106], 0.02);
        let r = f.far.answers(two(FAR)); assert_eq!((r[0].len(), r[1].len()), (2304 * 16, 2304)); close(&r[1][101..102], &[-2.566414], 0.01); close(&r[0][101 * 16..][..16], &[-2.1784084, -1.9643595, 13.538687, 13.537163, -5.0988913, -5.4377213, 1.0722395, -4.134728, -2.5102453, -2.243311, -3.0557775, 0.9260721, -8.535661, -3.520614, 5.202755, -1.0963446], 0.02);
        let r = f.points.answers(squeezed(&im, FACE)); assert_eq!((r[0].len(), r[1].len()), (POINTS * 3, 1)); close(&r[0][..9], &[118.33156, 209.11252, -1.6268482, 114.57045, 188.09023, -22.583614, 116.43539, 193.60365, -6.729872], 0.02); close(&r[0][1431..], &[158.44835, 136.78009, -4.421069], 0.02); close(&r[1], &[-30.120106], 0.02);
        assert!(Net::load(&include_bytes!("../../../assets/models/face_points.onnx")[..1_000_000], FACE, FACE).is_err());
    }
    #[test] fn spots_are_read() {
        let (mut b, mut s) = (vec![0.0; 896 * 16], vec![-9.0; 896]); let mut put = |i: usize, score: f32, v: &[(usize, f32)]| { s[i] = score; b[i * 16 + 2] = 32.0; b[i * 16 + 3] = 32.0; for (k, x) in v { b[i * 16 + k] = *x; } };
        // After 16 x 2 answers comes column 3 of row 1; the last answer is the bottom right corner of the coarse grid.
        put(32 + 6, 2.0, &[(0, 4.0), (4, -8.0), (6, 8.0)]); put(895, 1.0, &[]); let p = read_faces(NEAR_GRID, NEAR, &b, &s, 0.6); assert_eq!(p.len(), 2); close(&p[0].mid, &[3.5 / 16.0 + 4.0 / 128.0, 1.5 / 16.0], 1e-5); close(&p[0].size, &[0.25; 2], 1e-5); close(&p[0].eyes[0], &[3.5 / 16.0 - 8.0 / 128.0, 1.5 / 16.0], 1e-5); close(&p[1].mid, &[7.5 / 8.0; 2], 1e-5);
        b[895 * 16] = f32::NAN; s[895] = f32::NAN; assert_eq!(read_faces(NEAR_GRID, NEAR, &b, &s, 0.6).len(), 1);
    }
    /// Nose tip, upper lip, right eye, left eye and chin, in pixels of each head.
    pub const PLACES: [[(usize, [f32; 2]); 5]; 4] = [[(1, [117.0, 133.0]), (13, [118.0, 156.0]), (33, [78.0, 98.0]), (263, [153.0, 95.0]), (152, [119.0, 194.0])], [(1, [146.0, 140.0]), (13, [145.0, 159.0]), (33, [90.0, 131.0]), (263, [163.0, 119.0]), (152, [156.0, 232.0])], [(1, [123.0, 193.0]), (13, [124.0, 223.0]), (33, [71.0, 148.0]), (263, [181.0, 149.0]), (152, [122.0, 272.0])], [(1, [174.0, 204.0]), (13, [158.0, 234.0]), (33, [104.0, 146.0]), (263, [198.0, 163.0]), (152, [145.0, 280.0])]];
    #[test] fn finds_the_points_of_a_face() {
        for (n, places) in PLACES.iter().enumerate() { let im = head(n as u32); let mut f = Finder::new().unwrap(); for round in 0..3 {
            let r = f.find(&of(&im), 2, 0.5); let a = r[0].as_ref().unwrap_or_else(|| panic!("nothing found, {n}")); assert!(r[1].is_none() && a.sure > 0.9, "{n}: {}", a.sure);
            for (i, p) in places { let got = [a.at[*i][0] * 300.0 + 120.0, 150.0 - a.at[*i][1] * 300.0]; // The chin of a wide open mouth only settles after a few looks.
                assert!(len(sub(got, *p)) < if round == 0 { 15.0 } else { 7.0 }, "{n} {round} {i}: {got:?} is not {p:?}"); }
        } }
    }
    /// A head that leans is followed as far as upside down. From nothing it is only found when it leans a little.
    #[test] fn follows_a_head_that_leans() {
        let im = of(&head(0)); let (w, h) = (400usize, 400usize); let mut f = Finder::new().unwrap();
        for step in 0..=20 { let a = (step as f32 * 9.0).to_radians(); let q = Square { mid: [120.0, 150.0], side: 400.0, down: [a.sin(), a.cos()] }; let v = im.cut(&q, w); let t = Photo { w, h, px: (0..w * h).flat_map(|i| [v[i], v[w * h + i], v[2 * w * h + i], 1.0].map(|x| (x * 255.0) as u8)).collect() };
            let r = f.find(&t, 1, 0.5); let a = r[0].as_ref().unwrap_or_else(|| panic!("lost at {step}")); let e = sub([a.at[263][0], a.at[263][1]], [a.at[33][0], a.at[33][1]]); let lean = e[1].atan2(e[0]).to_degrees(); let want = 1.5 - step as f32 * 9.0; assert!((lean - want + 540.0).rem_euclid(360.0) - 180.0 < 5.0 && (want - lean + 540.0).rem_euclid(360.0) - 180.0 < 5.0, "{step}: {lean} {want}"); }
    }
    #[test] fn small_faces_and_close_ones_are_found() {
        for w in [70u32, 120, 200, 300, 430] { let im = image::imageops::resize(&head(2), w, w * 5 / 4, image::imageops::FilterType::Triangle); let mut b = image::RgbaImage::from_pixel(960, 540, image::Rgba([70, 74, 72, 255])); image::imageops::overlay(&mut b, &im, 300, 0);
            let r = Finder::new().unwrap().find(&of(&b), 1, 0.5); let a = r[0].as_ref().unwrap_or_else(|| panic!("nothing found, {w}")); let k = w as f32 / 240.0; let p = PLACES[2][0].1; let got = [a.at[1][0] * 540.0 + 480.0, 270.0 - a.at[1][1] * 540.0]; assert!(len(sub(got, [300.0 + p[0] * k, p[1] * k])) < 9.0 * k + 2.0, "{w}: {got:?}"); }
    }
    #[test] fn a_hand_is_no_face() {
        let im = image::load_from_memory(include_bytes!("../../../assets/models/test_hand.jpg")).unwrap().to_rgba8(); let r = Finder::new().unwrap().find(&of(&im), 2, 0.5); assert!(r[0].is_none() && r[1].is_none(), "{r:?}");
    }
    /// How long it takes: `cargo test --release face_speed -- --ignored --nocapture`
    #[test] #[ignore] fn face_speed() {
        let mut f = Finder::new().unwrap(); let ms = |t: std::time::Instant, n: f32| t.elapsed().as_secs_f32() * 1000.0 / n; let mut two = image::RgbaImage::from_pixel(768, 432, image::Rgba([70, 74, 72, 255])); image::imageops::overlay(&mut two, &head(0), 60, 60); image::imageops::overlay(&mut two, &head(2), 440, 60); let two = of(&two); let none = Photo { px: vec![90; 768 * 432 * 4], w: 768, h: 432 };
        for (n, net, k) in [("near network", &f.near, NEAR), ("far network", &f.far, FAR), ("point network", &f.points, FACE)] { let v = vec![0.5; k * k * 3]; let t = std::time::Instant::now(); for _ in 0..50 { std::hint::black_box(net.answers(v.clone())); } println!("{n}: {:.1} ms", ms(t, 50.0)); }
        for (n, im, most) in [("no face", &none, 2), ("one face", &two, 1), ("two faces", &two, 2)] { f.find(im, most, 0.5); let t = std::time::Instant::now(); let mut c = 0; for _ in 0..60 { c += f.find(im, most, 0.5).iter().flatten().count(); } println!("{n}: {:.1} ms per picture ({} found)", ms(t, 60.0), c / 60); }
    }
}
