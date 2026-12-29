use super::super::follow::Calm;
use super::super::hand_finder::tests::photo;
use super::super::tests::{add, eng, pixels, text};
use super::*;
use crate::{engine::Engine, graph::{NodeId, Value}};

fn hand(at: [[f32; 3]; POINTS]) -> Hand { Hand { at, right: 0.0, sure: 1.0 } }
fn rest() -> [[f32; 3]; POINTS] { Shown::default().held.at }
fn moved(x: f32, y: f32) -> [[f32; 3]; POINTS] { rest().map(|p| [p[0] + x, p[1] + y, p[2]]) }
fn read(s: &Shown) -> std::collections::HashMap<String, f32> { let mut o = vec![]; s.channels(&mut o, "", 1.0, false, true); o.into_iter().collect() }
const DT: f32 = 1.0 / 60.0;

#[test] fn smoothing_is_steady_when_still_and_quick_when_moving() {
    let shake = |i: usize| (crate::py::hash01(i as f64) as f32 - 0.5) * 0.01; let mut spread = vec![]; let mut late = vec![];
    for amount in [0.0, 0.5, 1.0] {
        let mut c = Calm::new(&moved(0.0, 0.0)); let mut v = vec![]; for i in 0..240 { let mut p = moved(0.0, 0.0); for (k, q) in p.iter_mut().enumerate() { q[0] += shake(i * 50 + k); } c.follow(&p, amount, DT); if i > 60 { v.push(c.at[8][0]); } }
        let m = v.iter().sum::<f32>() / v.len() as f32; spread.push((v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt());
        // Across the whole picture in half a second.
        let mut c = Calm::new(&moved(-0.5, 0.0)); let mut worst = 0.0f32; for i in 0..=30 { let x = i as f32 / 30.0 - 0.5; c.follow(&moved(x, 0.0), amount, DT); worst = worst.max(x + rest()[8][0] - c.at[8][0]); } late.push(worst);
        for _ in 0..120 { c.follow(&moved(0.5, 0.0), amount, DT); } assert!((c.at[8][0] - 0.5 - rest()[8][0]).abs() < 0.005, "it arrives: {}", c.at[8][0]);
    }
    assert!(spread[1] < spread[0] * 0.4 && spread[2] < spread[1], "{spread:?}"); assert!(late[0] == 0.0 && late[1] < 0.12, "{late:?}");
}
#[test] fn values_never_jump_when_a_hand_goes_or_comes_back() {
    let mut s = Shown::default(); let r = read(&s); assert!(r["seen"] == 0.0 && r["x"].abs() < 0.002 && r["y"].abs() < 0.002 && r["open"] > 0.95 && r["pinch"] == 0.0 && r["angle"].abs() < 1.0, "{r:?}");
    let a = hand(moved(0.3, 0.1)); s.step(Some(&a), 0.5, false, DT); assert!((read(&s)["x"] - 0.3).abs() < 0.002, "the first hand counts at once"); for _ in 0..30 { s.step(Some(&a), 0.5, false, DT); } assert_eq!(read(&s)["seen"], 1.0);
    let mut old = 1.0; for _ in 0..60 { s.step(None, 0.5, false, DT); let r = read(&s); assert!(old - r["seen"] < 0.12 && (r["x"] - 0.3).abs() < 0.002); old = r["seen"]; } assert_eq!(old, 0.0);
    let b = hand(moved(-0.3, -0.1)); let mut x = read(&s)["x"]; for _ in 0..60 { s.step(Some(&b), 0.5, false, DT); let n = read(&s)["x"]; assert!((n - x).abs() < 0.13, "{x} {n}"); x = n; } assert!((x + 0.3).abs() < 0.01, "{x}");
    for _ in 0..300 { s.step(None, 0.5, true, DT); let n = read(&s)["x"]; assert!((n - x).abs() < 0.02); x = n; } assert!(x.abs() < 0.01, "back in the middle: {x}");
}
#[test] fn fists_pinches_and_turns_are_read() {
    let of = |p: [[f32; 3]; POINTS]| read(&Shown { held: Held::new(p), ..Default::default() });
    let mut fist = rest(); for r in [5, 9, 13, 17] { let k = fist[r]; fist[r + 1] = [k[0], k[1] + 0.02, 0.05]; fist[r + 2] = [k[0], k[1] - 0.03, 0.06]; fist[r + 3] = [k[0], k[1] - 0.03, 0.03]; } assert!(of(fist)["open"] < 0.1, "{}", of(fist)["open"]);
    let mut pinch = rest(); pinch[4] = [-0.09, 0.1, 0.0]; pinch[8] = [-0.08, 0.11, 0.0]; assert!(of(pinch)["pinch"] > 0.95);
    let left = rest().map(|p| [-p[1], p[0], p[2]]); let r = of(left); assert!((r["angle"] - 90.0).abs() < 2.0, "{}", r["angle"]); let mut o = vec![]; Shown { held: Held::new(left), ..Default::default() }.channels(&mut o, "2", 2.0, true, false); let get = |n: &str| o.iter().find(|c| c.0 == n).unwrap().1; assert!((get("angle2") + 90.0).abs() < 2.0 && get("index_x2") > 0.0 && (get("index_x2") - 0.107).abs() < 0.01, "{o:?}");
}

fn feed(e: &mut Engine, s: NodeId, t: &Arc<Tex>, im: &::image::RgbaImage) { e.gpu.upload(t, im.as_raw()); let r = e.rt.get_mut(&s).unwrap(); r.out = Out::Image(t.clone()); r.ver += 1; }
/// A camera that shows whatever is fed to it, 960 by 540.
fn camera(e: &mut Engine) -> (NodeId, NodeId, Arc<Tex>) { let s = add(e, "constant_image", &[], &[]); super::super::tests::look(e, s); let n = add(e, "null_image", &[], &[s]); (s, n, Arc::new(e.gpu.texture(960, 540, TextureFormat::Rgba8Unorm))) }
/// The photo with its top left corner at `x`, `y` in front of something plain, `w` wide.
fn scene(places: &[(i64, i64, u32, bool)]) -> ::image::RgbaImage {
    let mut b = ::image::RgbaImage::from_pixel(960, 540, ::image::Rgba([70, 74, 72, 255])); for (x, y, w, flip) in places { let p = photo(); let p = if *flip { ::image::imageops::flip_horizontal(&p) } else { p }; let h = w * p.height() / p.width(); ::image::imageops::overlay(&mut b, &::image::imageops::resize(&p, *w, h, ::image::imageops::FilterType::Triangle), *x, *y); } b
}
fn values(e: &mut Engine, k: NodeId, n: usize) -> std::collections::HashMap<String, f32> { for _ in 0..n { e.step(1.0 / 60.0); e.output(k, 0); e.finish(); } match e.output(k, 0) { Out::Signal(s) => s.ch.iter().map(|c| (c.name.clone(), c.v[0])).collect(), _ => panic!("{:?}", e.error(k)) } }
/// Where a pixel of the photo (400 wide) ends up in the numbers of the operator.
fn place(at: (i64, i64, u32), p: [f32; 2]) -> [f32; 2] { let k = at.2 as f32 / 400.0; [(at.0 as f32 + p[0] * k) / 960.0 - 0.5, 0.5 - (at.1 as f32 + p[1] * k) / 540.0] }
fn near(v: &std::collections::HashMap<String, f32>, n: &str, tail: &str, want: [f32; 2]) { let got = [v[&format!("{n}_x{tail}")], v[&format!("{n}_y{tail}")]]; assert!((got[0] - want[0]).abs() < 0.02 && (got[1] - want[1]).abs() < 0.03, "{n}{tail}: {got:?} is not {want:?}"); }
const INDEX: [f32; 2] = [111.0, 85.0];
const THUMB: [f32; 2] = [63.0, 198.0];

#[test] fn follows_a_hand_across_the_picture() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); feed(&mut e, s, &t, &scene(&[(300, 40, 360, false)])); let k = add(&mut e, "hand_tracking", &[("points", 1.0)], &[n]); let v = values(&mut e, k, 1);
    near(&v, "index", "", place((300, 40, 360), INDEX)); near(&v, "thumb", "", place((300, 40, 360), THUMB)); assert!(v["open"] > 0.8 && v["pinch"] < 0.2 && v["right"] == 0.0 && v["angle"].abs() < 15.0 && v["seen"] > 0.0 && v.len() == 12 + 42, "{v:?}"); assert_eq!(v["index_x"], v["index4_x"]);
    // It glides to the right and grows smaller. Every few pictures the values are compared.
    for i in 1..=20 { let at = (300 + i * 12, 40 + i * 4, 360 - i as u32 * 6); feed(&mut e, s, &t, &scene(&[(at.0, at.1, at.2, false)])); let v = values(&mut e, k, 1); if i % 5 == 0 { let (a, b) = (v["index_x"], place(at, INDEX)[0]); assert!((a - b).abs() < 0.03, "{i}: {a} {b}"); } }
    assert!(values(&mut e, k, 30)["seen"] == 1.0);
    // Mirrored, the same hand is on the other side.
    let a = values(&mut e, k, 1)["x"]; e.g.nodes.get_mut(&k).unwrap().set("mirror", Value::Num(1.0)); let b = values(&mut e, k, 1)["x"]; assert!(a > 0.1 && (a + b).abs() < 1e-3, "{a} {b}");
}
#[test] fn an_empty_picture_holds_the_last_values() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); feed(&mut e, s, &t, &scene(&[])); let k = add(&mut e, "hand_tracking", &[("hands", 2.0)], &[n]); let v = values(&mut e, k, 3); assert!(v["seen"] == 0.0 && v["seen2"] == 0.0 && v["x"].abs() < 0.01); assert!(e.rt[&k].info.contains("no hand"), "{}", e.rt[&k].info);
    feed(&mut e, s, &t, &scene(&[(500, 60, 330, false)])); let a = values(&mut e, k, 20); assert!(a["seen"] == 1.0 && a["seen2"] == 0.0); feed(&mut e, s, &t, &scene(&[])); let b = values(&mut e, k, 60); assert!(b["seen"] == 0.0 && (a["x"] - b["x"]).abs() < 0.01 && (a["open"] - b["open"]).abs() < 0.05, "{a:?} {b:?}");
    text(&mut e, k, "lost", "go-to-middle"); assert!(values(&mut e, k, 400)["x"].abs() < 0.01);
}
#[test] fn two_hands_keep_their_places() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); let two = |d: i64| scene(&[(90 + d, 60, 300, false), (560 - d, 90, 300, true)]); feed(&mut e, s, &t, &two(0)); let k = add(&mut e, "hand_tracking", &[("hands", 2.0)], &[n]); let v = values(&mut e, k, 20);
    let (l, r) = if v["right"] == 0.0 { ("", "2") } else { ("2", "") }; assert!(v["seen"] == 1.0 && v["seen2"] == 1.0 && v[&format!("right{r}")] == 1.0 && v[&format!("right{l}")] == 0.0, "{v:?}"); near(&v, "index", l, place((90, 60, 300), INDEX)); near(&v, "index", r, place((560, 90, 300), [400.0 - INDEX[0], INDEX[1]]));
    for i in 1..=8 { feed(&mut e, s, &t, &two(i * 8)); let v = values(&mut e, k, 1); assert!(v[&format!("x{l}")] < -0.1 && v[&format!("x{r}")] > 0.1, "{v:?}"); }
    // One leaves: the other stays where it is in the list.
    feed(&mut e, s, &t, &scene(&[(560, 90, 300, true)])); let v = values(&mut e, k, 60); assert!(v[&format!("seen{l}")] == 0.0 && v[&format!("seen{r}")] == 1.0, "{v:?}");
}
#[test] fn without_a_picture_it_rests() {
    let mut e = eng(); let k = add(&mut e, "hand_tracking", &[], &[]); let v = values(&mut e, k, 3); assert!(v["seen"] == 0.0 && v["size"] > 0.1 && e.error(k).is_none()); assert!(e.rt[&k].info.contains("no picture"));
    let off = add(&mut e, "camera_in", &[], &[]); let k = add(&mut e, "hand_tracking", &[], &[off]); values(&mut e, k, 3); assert!(e.error(k).is_none(), "{:?}", e.error(k));
}
/// With a window the frame does not wait: the values arrive a little later.
#[test] fn live_tracking_does_not_wait() {
    let mut e = eng(); e.offline = false; let (s, n, t) = camera(&mut e); feed(&mut e, s, &t, &scene(&[(300, 40, 360, false)])); let k = add(&mut e, "hand_tracking", &[], &[n]); assert_eq!(values(&mut e, k, 1)["seen"], 0.0);
    for _ in 0..1000 { if values(&mut e, k, 1)["seen"] == 1.0 { near(&values(&mut e, k, 1), "index", "", place((300, 40, 360), INDEX)); return; } std::thread::sleep(std::time::Duration::from_millis(10)); } panic!("{:?} {}", e.error(k), e.rt[&k].info);
}
#[test] fn hands_are_drawn_where_they_are() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); let at = (300, 40, 360); feed(&mut e, s, &t, &scene(&[(at.0, at.1, at.2, false)])); let k = add(&mut e, "hand_tracking", &[("points", 1.0)], &[n]); values(&mut e, k, 20);
    let d = add(&mut e, "draw_hands", &[("resw", 960.0), ("resh", 540.0), ("dot", 0.03)], &[k]); let p = pixels(&mut e, d); let alpha = |q: [f32; 2]| p[((0.5 - q[1]) * 540.0) as usize * 960 + ((q[0] + 0.5) * 960.0) as usize][3];
    let v = values(&mut e, k, 1); for f in ["thumb4", "index2", "middle3", "ring4", "little1"] { assert!(alpha([v[&format!("{f}_x")], v[&format!("{f}_y")]]) > 0.9, "{f}"); } assert!(p[0][3] == 0.0 && p.iter().filter(|p| p[3] > 0.5).count() < 960 * 540 / 20);
    // Fewer points still give a drawing.
    e.g.nodes.get_mut(&k).unwrap().set("points", Value::Num(0.0)); let p = pixels(&mut e, d); assert!(p.iter().filter(|p| p[3] > 0.5).count() > 200, "{:?}", e.error(d));
}
