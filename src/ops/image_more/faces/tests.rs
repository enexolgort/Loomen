use super::super::face_finder::tests::{PLACES, head};
use super::super::tests::{add, eng, look, pixels, text};
use super::*;
use crate::{engine::Engine, graph::{NodeId, Value}};

type Values = HashMap<String, f32>;
const DT: f32 = 1.0 / 60.0;
/// A made-up face in the middle of the picture or elsewhere.
fn face(m: Moves, p: Pose) -> Box<Points> { let mut f = made(&m); for q in f.iter_mut() { *q = p.place(*q); } f }
fn plain(x: f32, y: f32) -> Box<Points> { face(Moves::default(), Pose::made([x, y], 0.45, 0.0, 0.0, 0.0)) }
fn read(s: &Shown) -> Values { let mut o = vec![]; s.channels(&mut o, "", 1.0, false, false); o.into_iter().collect() }
/// What is read after looking at this face for a while.
fn after(f: &Points) -> Values { let mut s = Shown::default(); for _ in 0..60 { s.step(Some(f), 0.5, false, DT); } read(&s) }

// ----- made-up points -----
#[test] fn turns_are_read_and_do_not_change_the_rest() {
    for (turn, nod, tilt, size) in [(0.0, 0.0, 0.0, 0.45), (30.0, 0.0, 0.0, 0.3), (-30.0, 10.0, 0.0, 0.2), (0.0, 25.0, 0.0, 0.8), (0.0, -25.0, 0.0, 0.45), (0.0, 0.0, 40.0, 0.45), (20.0, -15.0, -30.0, 0.1), (-25.0, 12.0, 20.0, 0.6)] {
        let r = after(&face(Moves { open: 0.6, smile: 0.0, ..Default::default() }, Pose::made([0.1, -0.05], size, turn, nod, tilt))); for (n, w) in [("turn", turn), ("nod", nod), ("tilt", tilt)] { assert!((r[n] - w).abs() < 0.5, "{n}: {} is not {w}", r[n]); }
        assert!((r["size"] / size - 1.0).abs() < 0.01 && (r["x"] - 0.1).abs() < 0.002 && (r["y"] + 0.05).abs() < 0.002, "{r:?}"); assert!((r["mouth_open"] - 0.6).abs() < 0.05 && r["blink_left"] < 0.05 && r["blink_right"] < 0.05 && r["brows"] < 0.05 && r["smile"] < 0.1, "{turn} {nod} {tilt}: {r:?}");
    }
    // The nose leads: it is further to the side the face looks to.
    let r = after(&face(Moves::default(), Pose::made([0.0; 2], 0.45, 30.0, 0.0, 0.0))); assert!(r["nose_x"] > 0.05); let r = after(&face(Moves::default(), Pose::made([0.0; 2], 0.45, 0.0, 30.0, 0.0))); assert!(r["nose_y"] > 0.03, "{r:?}"); let r = after(&face(Moves::default(), Pose::made([0.0; 2], 0.45, 0.0, 0.0, 30.0))); assert!(r["eye_left_y"] > r["eye_right_y"] && r["eye_left_x"] > r["eye_right_x"]);
}
#[test] fn every_movement_has_its_own_number() {
    let zero = Moves::default(); let pose = Pose::made([0.0; 2], 0.45, 15.0, -5.0, 8.0); let names = ["mouth_open", "smile", "blink_left", "blink_right", "brows"];
    let some = |i: usize, v: f32| { let mut m = zero; *[&mut m.open, &mut m.smile, &mut m.blink_left, &mut m.blink_right, &mut m.brows][i] = v; after(&face(m, pose)) };
    for i in 0..5 { let r = some(i, 1.0); assert!(r[names[i]] > 0.8, "{}: {r:?}", names[i]); for (k, n) in names.iter().enumerate() { if k != i { assert!(r[*n] < 0.12, "{} moves {n}: {r:?}", names[i]); } } let mut last = -1.0; for step in 0..=4 { let v = some(i, step as f32 / 4.0)[names[i]]; assert!(v >= last - 0.01, "{} goes back", names[i]); last = v; } }
    let r = after(&face(zero, pose)); assert!(names.iter().all(|n| r[*n] < 0.05), "{r:?}");
}
/// Someone with narrow eyes is not blinking all the time.
#[test] fn the_width_of_eyes_is_learned() {
    let narrow = face(Moves { blink_left: 0.3, blink_right: 0.3, ..Default::default() }, Pose::made([0.0; 2], 0.45, 0.0, 0.0, 0.0)); let shut = face(Moves { blink_left: 1.0, blink_right: 1.0, ..Default::default() }, Pose::made([0.0; 2], 0.45, 0.0, 0.0, 0.0));
    let mut s = Shown::default(); s.step(Some(&narrow), 0.5, false, DT); let first = read(&s)["blink_left"]; for _ in 0..60 * 40 { s.step(Some(&narrow), 0.5, false, DT); } assert!(first > 0.5 && read(&s)["blink_left"] < 0.1, "{first} {}", read(&s)["blink_left"]);
    // Eyes that stay shut for long are still shut.
    for _ in 0..60 * 60 { s.step(Some(&shut), 0.5, false, DT); } assert!(read(&s)["blink_left"] > 0.95);
}
#[test] fn a_quick_blink_is_not_smoothed_away() {
    let (open, shut) = (plain(0.0, 0.0), face(Moves { blink_left: 1.0, blink_right: 1.0, ..Default::default() }, Pose::made([0.0; 2], 0.45, 0.0, 0.0, 0.0))); let mut s = Shown::default(); let mut top = 0.0f32; let mut last = 0.0; for i in 0..60 { s.step(Some(if (30..39).contains(&i) { &shut } else { &open }), 0.5, false, DT); let v = read(&s)["blink_left"]; top = top.max(v); last = v; } assert!(top > 0.85 && last < 0.05, "{top} {last}");
}
#[test] fn values_never_jump_when_a_face_goes_or_comes_back() {
    let mut s = Shown::default(); let r = read(&s); assert!(r["seen"] == 0.0 && ["x", "y", "turn", "nod", "tilt", "mouth_open", "smile", "blink_left", "blink_right", "brows"].iter().all(|n| r[*n].abs() < 0.01) && (r["size"] - 0.45).abs() < 0.001 && r.len() == 20, "{r:?}");
    let a = face(Moves { open: 1.0, ..Default::default() }, Pose::made([0.3, 0.1], 0.3, 20.0, 0.0, 0.0)); s.step(Some(&a), 0.5, false, DT); assert!((read(&s)["x"] - 0.3).abs() < 0.002, "the first face counts at once"); for _ in 0..30 { s.step(Some(&a), 0.5, false, DT); } assert_eq!(read(&s)["seen"], 1.0);
    let mut old = 1.0; for _ in 0..60 { s.step(None, 0.5, false, DT); let r = read(&s); assert!(old - r["seen"] < 0.12 && (r["x"] - 0.3).abs() < 0.002 && r["mouth_open"] > 0.95 && (r["turn"] - 20.0).abs() < 0.5); old = r["seen"]; } assert_eq!(old, 0.0);
    let b = plain(-0.3, -0.1); let mut l = read(&s); for _ in 0..60 { s.step(Some(&b), 0.5, false, DT); let n = read(&s); assert!((n["x"] - l["x"]).abs() < 0.13 && (n["mouth_open"] - l["mouth_open"]).abs() < 0.25, "{l:?} {n:?}"); l = n; } assert!((l["x"] + 0.3).abs() < 0.01 && l["mouth_open"] < 0.05, "{l:?}");
    for _ in 0..30 { s.step(Some(&a), 0.5, false, DT); } l = read(&s); for _ in 0..420 { s.step(None, 0.5, true, DT); let n = read(&s); assert!((n["x"] - l["x"]).abs() < 0.02 && (n["mouth_open"] - l["mouth_open"]).abs() < 0.05); l = n; } assert!(l["x"].abs() < 0.01 && l["mouth_open"] < 0.01 && l["turn"].abs() < 0.5 && (l["size"] - 0.45).abs() < 0.01, "back at rest: {l:?}");
}

// ----- pictures -----
fn feed(e: &mut Engine, s: NodeId, t: &Arc<Tex>, im: &::image::RgbaImage) { e.gpu.upload(t, im.as_raw()); let r = e.rt.get_mut(&s).unwrap(); r.out = Out::Image(t.clone()); r.ver += 1; }
/// A camera that shows whatever is fed to it, 960 by 540.
fn camera(e: &mut Engine) -> (NodeId, NodeId, Arc<Tex>) { let s = add(e, "constant_image", &[], &[]); look(e, s); let n = add(e, "null_image", &[], &[s]); (s, n, Arc::new(e.gpu.texture(960, 540, TextureFormat::Rgba8Unorm))) }
/// Heads in front of something plain: which one, its top left corner, how wide, and whether it is mirrored.
fn scene(heads: &[(u32, i64, i64, u32, bool)]) -> ::image::RgbaImage {
    let mut b = ::image::RgbaImage::from_pixel(960, 540, ::image::Rgba([70, 74, 72, 255])); for (i, x, y, w, flip) in heads { let p = head(*i); let p = if *flip { ::image::imageops::flip_horizontal(&p) } else { p }; ::image::imageops::overlay(&mut b, &::image::imageops::resize(&p, *w, w * 5 / 4, ::image::imageops::FilterType::Triangle), *x, *y); } b
}
fn values(e: &mut Engine, k: NodeId, n: usize) -> Values { for _ in 0..n { e.step(1.0 / 60.0); e.output(k, 0); e.finish(); } match e.output(k, 0) { Out::Signal(s) => s.ch.iter().map(|c| (c.name.clone(), c.v[0])).collect(), _ => panic!("{:?}", e.error(k)) } }
/// Where the tip of the nose of a head ends up in the numbers of the operator.
fn nose(h: (u32, i64, i64, u32, bool)) -> [f32; 2] { let p = PLACES[h.0 as usize][0].1; let k = h.3 as f32 / 240.0; let x = if h.4 { 240.0 - p[0] } else { p[0] }; [(h.1 as f32 + x * k) / 960.0 - 0.5, 0.5 - (h.2 as f32 + p[1] * k) / 540.0] }
fn near(v: &Values, tail: &str, want: [f32; 2]) { let got = [v[&format!("nose_x{tail}")], v[&format!("nose_y{tail}")]]; assert!((got[0] - want[0]).abs() < 0.015 && (got[1] - want[1]).abs() < 0.025, "{tail}: {got:?} is not {want:?}"); }

/// Real pictures: open eyes and a closed mouth, a yawn, and a statue with closed eyes that has the same face from the front and from the side.
#[test] fn faces_in_pictures_are_understood() {
    let all: Vec<Values> = (0..4).map(|i| { let mut e = eng(); let (s, n, t) = camera(&mut e); let at = (i, 330, 60, 300, false); feed(&mut e, s, &t, &scene(&[at])); let k = add(&mut e, "face_tracking", &[], &[n]); let v = values(&mut e, k, 30); near(&v, "", nose(at)); v }).collect(); let [us, yawn, front, side] = &all[..] else { panic!() };
    assert!(us["seen"] == 1.0 && us["mouth_open"] < 0.05 && us["blink_left"] < 0.1 && us["blink_right"] < 0.1 && us["smile"] < 0.2 && us["turn"].abs() < 5.0 && us["nod"].abs() < 8.0 && us["tilt"].abs() < 5.0, "{us:?}");
    assert!(yawn["mouth_open"] > 0.9 && yawn["nod"] > 15.0 && yawn["smile"] < 0.3, "{yawn:?}");
    assert!(front["blink_left"] > 0.9 && front["blink_right"] > 0.9 && front["turn"].abs() < 5.0 && front["mouth_open"] < 0.05, "{front:?}"); assert!(side["turn"] > 22.0 && side["turn"] < 40.0, "{side:?}");
    for n in ["mouth_open", "smile", "blink_left", "blink_right", "brows"] { assert!((front[n] - side[n]).abs() < 0.2, "{n} changes with the turn: {} {}", front[n], side[n]); } assert!((front["size"] / side["size"] - 1.0).abs() < 0.12, "{} {}", front["size"], side["size"]);
}
#[test] fn follows_a_face_across_the_picture() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); feed(&mut e, s, &t, &scene(&[(2, 100, 40, 300, false)])); let k = add(&mut e, "face_tracking", &[("points", 1.0)], &[n]); let v = values(&mut e, k, 1); near(&v, "", nose((2, 100, 40, 300, false))); assert!(v.len() == 20 + 956 && v["p1_x"] == v["nose_x"]);
    for i in 1..=20 { let at = (2, 100 + i * 12, 40 + i * 4, 300 - i as u32 * 6, false); feed(&mut e, s, &t, &scene(&[at])); let v = values(&mut e, k, 1); if i % 5 == 0 { assert!((v["nose_x"] - nose(at)[0]).abs() < 0.03, "{i}: {} {:?}", v["nose_x"], nose(at)); } }
    // Mirrored, the same face is on the other side and looks the other way, and the eyes keep their names.
    feed(&mut e, s, &t, &scene(&[(3, 500, 60, 300, false)])); let a = values(&mut e, k, 60); e.g.nodes.get_mut(&k).unwrap().set("mirror", Value::Num(1.0)); let b = values(&mut e, k, 1); for n in ["x", "nose_x", "turn", "tilt", "eye_left_x"] { assert!((a[n] + b[n]).abs() < a[n].abs() * 0.02 + 1e-3, "{n}: {} {}", a[n], b[n]); } for n in ["y", "nod", "size", "blink_left"] { assert!((a[n] - b[n]).abs() < 0.05, "{n}"); } assert!(a["x"] > 0.1);
    // A picture that is itself mirrored gives the opposite turn.
    let c = { let mut e = eng(); let (s, n, t) = camera(&mut e); feed(&mut e, s, &t, &scene(&[(3, 160, 60, 300, true)])); let k = add(&mut e, "face_tracking", &[], &[n]); values(&mut e, k, 30) }; assert!((c["turn"] - b["turn"]).abs() < 6.0 && (c["nose_x"] - b["nose_x"]).abs() < 0.02, "{} {}", c["turn"], b["turn"]);
}
#[test] fn an_empty_picture_holds_the_last_values() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); feed(&mut e, s, &t, &scene(&[])); let k = add(&mut e, "face_tracking", &[("faces", 2.0)], &[n]); let v = values(&mut e, k, 3); assert!(v["seen"] == 0.0 && v["seen2"] == 0.0 && v["x"].abs() < 0.01); assert!(e.rt[&k].info.contains("no face"), "{}", e.rt[&k].info);
    feed(&mut e, s, &t, &scene(&[(1, 560, 60, 300, false)])); let a = values(&mut e, k, 20); assert!(a["seen"] == 1.0 && a["seen2"] == 0.0); feed(&mut e, s, &t, &scene(&[])); let b = values(&mut e, k, 60); assert!(b["seen"] == 0.0 && (a["x"] - b["x"]).abs() < 0.01 && (a["mouth_open"] - b["mouth_open"]).abs() < 0.05, "{a:?} {b:?}");
    // It comes back elsewhere.
    let at = (1, 60, 80, 300, false); feed(&mut e, s, &t, &scene(&[at])); let c = values(&mut e, k, 60); assert!(c["seen"] == 1.0); near(&c, "", nose(at)); feed(&mut e, s, &t, &scene(&[])); text(&mut e, k, "lost", "go-to-middle"); let v = values(&mut e, k, 400); assert!(v["x"].abs() < 0.01 && v["mouth_open"] < 0.02);
}
#[test] fn two_faces_keep_their_places() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); let two = |d: i64| [(0, 60 + d, 60, 300, false), (2, 600 - d, 90, 300, false)]; feed(&mut e, s, &t, &scene(&two(0))); let k = add(&mut e, "face_tracking", &[("faces", 2.0)], &[n]); let v = values(&mut e, k, 20);
    let (l, r) = if v["x"] < 0.0 { ("", "2") } else { ("2", "") }; assert!(v["seen"] == 1.0 && v["seen2"] == 1.0); near(&v, l, nose(two(0)[0])); near(&v, r, nose(two(0)[1])); assert!(v[&format!("blink_left{l}")] < 0.1 && v[&format!("blink_left{r}")] > 0.9, "{v:?}");
    for i in 1..=8 { feed(&mut e, s, &t, &scene(&two(i * 8))); let v = values(&mut e, k, 1); assert!(v[&format!("x{l}")] < -0.1 && v[&format!("x{r}")] > 0.1, "{v:?}"); }
    // One leaves: the other stays where it is in the list.
    feed(&mut e, s, &t, &scene(&two(64)[1..])); let v = values(&mut e, k, 60); assert!(v[&format!("seen{l}")] == 0.0 && v[&format!("seen{r}")] == 1.0, "{v:?}");
}
#[test] fn without_a_picture_it_rests() {
    let mut e = eng(); let k = add(&mut e, "face_tracking", &[], &[]); let v = values(&mut e, k, 3); assert!(v["seen"] == 0.0 && v["size"] > 0.1 && e.error(k).is_none()); assert!(e.rt[&k].info.contains("no picture"));
    let off = add(&mut e, "camera_in", &[], &[]); let k = add(&mut e, "face_tracking", &[], &[off]); values(&mut e, k, 3); assert!(e.error(k).is_none(), "{:?}", e.error(k));
}
/// With a window the frame does not wait: the values arrive a little later.
#[test] fn live_tracking_does_not_wait() {
    let mut e = eng(); e.offline = false; let (s, n, t) = camera(&mut e); let at = (0, 330, 60, 300, false); feed(&mut e, s, &t, &scene(&[at])); let k = add(&mut e, "face_tracking", &[], &[n]); assert_eq!(values(&mut e, k, 1)["seen"], 0.0);
    for _ in 0..1000 { if values(&mut e, k, 1)["seen"] == 1.0 { near(&values(&mut e, k, 1), "", nose(at)); return; } std::thread::sleep(std::time::Duration::from_millis(10)); } panic!("{:?} {}", e.error(k), e.rt[&k].info);
}
#[test] fn faces_are_drawn_where_they_are() {
    let mut e = eng(); let (s, n, t) = camera(&mut e); let at = (0, 330, 60, 300, false); feed(&mut e, s, &t, &scene(&[at])); let k = add(&mut e, "face_tracking", &[("points", 1.0)], &[n]); let v = values(&mut e, k, 20);
    let d = add(&mut e, "draw_faces", &[("resw", 960.0), ("resh", 540.0), ("line", 0.01)], &[k]); let p = pixels(&mut e, d); let alpha = |p: &[[f32; 4]], q: [f32; 2]| p[((0.5 - q[1]) * 540.0) as usize * 960 + ((q[0] + 0.5) * 960.0) as usize][3];
    for i in [10, 152, 234, 454, 33, 263, 61, 291, 105, 334, 4, 2] { assert!(alpha(&p, [v[&format!("p{i}_x")], v[&format!("p{i}_y")]]) > 0.9, "{i}"); } assert!(p[0][3] == 0.0 && p.iter().filter(|p| p[3] > 0.5).count() < 960 * 540 / 20);
    // Without all points a plain face is drawn at almost the same places.
    e.g.nodes.get_mut(&k).unwrap().set("points", Value::Num(0.0)); let q = pixels(&mut e, d); let sum = |p: &[[f32; 4]]| { let n = p.iter().filter(|p| p[3] > 0.5).count() as f32; let s = p.iter().enumerate().filter(|(_, p)| p[3] > 0.5).fold([0.0; 2], |a, (i, _)| [a[0] + (i % 960) as f32 / n, a[1] + (i / 960) as f32 / n]); (n, s) }; let ((a, m), (b, o)) = (sum(&p), sum(&q)); assert!((a / b - 1.0).abs() < 0.3 && (m[0] - o[0]).abs() < 12.0 && (m[1] - o[1]).abs() < 15.0, "{a} {m:?} {b} {o:?}");
    // Something else on the wire is explained.
    // The net covers the whole face, also between the outlines, and has every line of the reference face once.
    assert!((1200..1500).contains(&super::net().len())); let covered = |p: &[[f32; 4]]| p.iter().filter(|c| c[3] > 0.5).count(); let plain = covered(&p); text(&mut e, d, "draw", "net"); let p = pixels(&mut e, d); assert!(e.error(d).is_none(), "{:?}", e.error(d)); assert!(covered(&p) as f32 > plain as f32 * 1.8, "{} {plain}", covered(&p));
    let c = add(&mut e, "constant_signal", &[], &[]); let d = add(&mut e, "draw_faces", &[], &[c]); look(&mut e, d); assert!(e.error(d).is_some_and(|x| x.contains("Face tracking")));
}
/// A mirrored picture is drawn with the closed eye on the right side.
#[test] fn a_plain_drawing_closes_the_right_eye() {
    let mut s = Shown::default(); let f = face(Moves { blink_left: 1.0, ..Default::default() }, Pose::made([0.1, 0.0], 0.45, 10.0, 0.0, 15.0)); for _ in 0..60 { s.step(Some(&f), 0.0, false, DT); }
    for mirror in [false, true] { let mut o = vec![]; s.channels(&mut o, "", 1.5, mirror, false); let c: HashMap<&str, f32> = o.iter().map(|(n, v)| (n.as_str(), *v)).collect(); let p = drawn(&c, "", 1.5); let high = |a: usize, b: usize| (p[a][0] - p[b][0]).hypot(p[a][1] - p[b][1]); let (left, right) = (high(386, 374), high(159, 145));
        // Without mirror the person's left eye has its own points; in a mirror it is drawn with those of the other.
        let (shut, open, x) = if mirror { (right, left, p[159][0]) } else { (left, right, p[386][0]) }; assert!(shut < open * 0.35 && (x - c["eye_left_x"] * 1.5).abs() < 0.02, "{mirror}: {shut} {open} {x} {}", c["eye_left_x"] * 1.5); }
}
