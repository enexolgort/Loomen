use super::super::super::tests::*;
use super::*;
use std::f32::consts::TAU;

/// Runs one module by itself: parameters by name (menus by number), and inputs and note for each sample.
fn play(ty: &str, set: &[(&str, f32)], text: Option<&str>, sec: f32, f: impl Fn(f32) -> (f32, Vec<St>)) -> Vec<[St; OUTS]> {
    let d = defs().into_iter().find(|d| d.ty == ty).unwrap(); for (n, _) in set { assert!(d.params.iter().any(|p| p.name == *n), "{ty} has no {n}"); }
    let p: Vec<f32> = d.params.iter().map(|p| set.iter().find(|s| s.0 == p.name).map(|s| s.1).unwrap_or_else(|| match (&p.kind, &p.default) { (Kind::Menu(o), Value::Str(s)) => o.iter().position(|q| q == s).unwrap() as f32, _ => p.default.num() as f32 })).collect();
    let mut m = (TABLE.iter().find(|k| k.ty == ty).unwrap().make)(); if let Some(t) = text { m.text(0, t).unwrap(); }
    (0..(sec * RATE).round() as usize).map(|k| {
        let (gate, v) = f(k as f32 * DT); let mut i = [In::default(); INS]; for (i, v) in i.iter_mut().zip(v) { *i = In { on: true, v }; }
        let mut o = [[0.0; 2]; OUTS]; m.tick(&Now { note: Note { pitch: 0.0, gate, vel: 0.5 }, beat: k as f64 / 24000.0, beats: 0.5, ext: [0.0; 2], seed: 1 }, &p, &i, &mut o); assert!(o.iter().flatten().all(|x| x.is_finite()), "{ty}"); o
    }).collect()
}
fn at(v: &[[St; OUTS]], sec: f32) -> f32 { v[((sec * RATE).round() as usize).min(v.len() - 1)][0][0] }
fn out(v: &[[St; OUTS]], o: usize) -> Vec<f32> { v.iter().map(|x| x[o][0]).collect() }
/// The value a module settles on when its inputs stay still.
fn still(ty: &str, set: &[(&str, f32)], i: &[St]) -> [St; OUTS] { *play(ty, set, None, 0.05, |_| (0.0, i.to_vec())).last().unwrap() }
#[track_caller] fn near(a: f32, b: f32, e: f32) { assert!((a - b).abs() <= e, "{a} should be {b}"); }
fn step(v: &[f32]) -> f32 { v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) }
fn held(until: f32) -> impl Fn(f32) -> (f32, Vec<St>) { move |t| ((t < until) as u8 as f32, vec![]) }
fn sine(t: f32, hz: f32) -> f32 { ((t * hz).fract() * TAU).sin() }

#[test] fn envelopes_keep_their_times() {
    let v = play("ar_grid", &[("attack", 0.1), ("release", 0.2), ("curve", 0.0)], None, 1.0, held(0.3)); near(at(&v, 0.05), 0.5, 0.01); near(at(&v, 0.2), 1.0, 1e-4); near(at(&v, 0.4), 0.5, 0.01); near(at(&v, 0.6), 0.0, 1e-4);
    let v = play("ar_grid", &[("attack", 0.1), ("curve", 1.0)], None, 0.2, held(1.0)); assert!(at(&v, 0.02) > 0.7, "curved"); near(at(&v, 0.15), 1.0, 1e-4);
    let v = play("ar_grid", &[("attack", 0.0), ("touch", 1.0)], None, 0.2, held(1.0)); near(at(&v, 0.1), 0.5, 1e-4);
    // Quick notes start from where the last one was.
    let v = play("ar_grid", &[("attack", 0.02), ("release", 0.1)], None, 1.0, |t| (((t * 20.0).fract() < 0.5) as u8 as f32, vec![])); assert!(step(&out(&v, 0)) < 0.01, "{}", step(&out(&v, 0)));
    let v = play("ahd_grid", &[("attack", 0.1), ("hold", 0.2), ("decay", 0.2), ("curve", 0.0)], None, 1.0, held(0.01)); near(at(&v, 0.05), 0.5, 0.01); near(at(&v, 0.25), 1.0, 1e-4); near(at(&v, 0.4), 0.5, 0.01); near(at(&v, 0.6), 0.0, 1e-4);
}
#[test] fn the_long_envelope_waits_and_repeats() {
    let set = [("delay", 0.1), ("attack", 0.1), ("hold", 0.1), ("decay", 0.1), ("sustain", 0.4), ("release", 0.2), ("rise", 0.0), ("fall", 0.0)];
    let v = play("dadsr_grid", &set, None, 1.5, held(0.8)); for (t, y) in [(0.09, 0.0), (0.15, 0.5), (0.25, 1.0), (0.35, 0.7), (0.6, 0.4), (0.9, 0.2), (1.1, 0.0)] { near(at(&v, t), y, 0.01); }
    let end = out(&v, 1); assert_eq!(gates(&end), 1); near(end.iter().position(|x| *x > 0.5).unwrap() as f32 * DT, 1.0, 0.002);
    let v = play("dadsr_grid", &[&set[..], &[("repeat", 1.0)]].concat(), None, 1.75, held(9.0)); assert_eq!(gates(&out(&v, 1)), 5, "one after 0.4 s, then each 0.3 s"); near(at(&v, 0.45), 0.7, 0.02);
}
#[test] fn drawn_envelopes() {
    let pts = "0:0 0.1:1, 0.3:0.5 0.5:0"; let v = play("segments_grid", &[], Some(pts), 1.0, held(0.01)); for (t, y) in [(0.05, 0.5), (0.1, 1.0), (0.2, 0.75), (0.4, 0.25), (0.6, 0.0)] { near(at(&v, t), y, 0.005); }
    let end = out(&v, 1); assert_eq!(gates(&end), 1); near(end.iter().position(|x| *x > 0.5).unwrap() as f32 * DT, 0.5, 0.001);
    let v = play("segments_grid", &[("unit", 1.0)], Some(pts), 1.0, held(0.01)); near(at(&v, 0.05), 1.0, 0.01); near(at(&v, 0.2), 0.25, 0.01);
    // From point 2 to 3 and back for 0.8 s, then on to the end. Going back does not click.
    let v = play("segments_grid", &[("repeat", 1.0)], Some(pts), 1.5, held(0.8)); near(at(&v, 0.2), 0.75, 0.01); near(at(&v, 0.4), 0.75, 0.01); near(at(&v, 0.6), 0.75, 0.01); near(at(&v, 1.2), 0.0, 1e-3); assert!(step(&out(&v, 0)) < 0.02); assert_eq!(gates(&out(&v, 1)), 1);
    let v = play("segments_grid", &[("repeat", 1.0), ("first", 3.0), ("last", 3.0)], Some(pts), 1.5, held(1.0)); near(at(&v, 0.9), 0.5, 0.01); near(at(&v, 1.1), 0.25, 0.01); near(at(&v, 1.3), 0.0, 1e-3);
    for bad in ["", "1", "0:x", "1:0 0.5:1", "nan:1", "-1:0"] { assert!(shapes::points(bad).is_err(), "{bad}"); } assert_eq!(shapes::points("0:0;1:9").unwrap(), [(0.0, 0.0), (1.0, 1.0)]);
    // Through the real grid, with the text of the parameter.
    let (mut e, g) = grid(&format!("{OUT}m = me.create('segments_grid', 'm', points='0:0.5 1:0.5')\no.connect(m)")); keys(&mut e, g, "a"); hear(&mut e, g, 0.1); near(*hear(&mut e, g, 0.1).last().unwrap(), 0.5, 1e-3);
    e.run(g, "op('m').par.points = 'soon'").unwrap(); e.step(1.0 / 60.0); let m = e.g.resolve(g, "m").unwrap(); let _ = e.output(m, 0); assert!(e.error(m).is_some_and(|x| x.contains("soon")));
}
#[test] fn parts_fade() {
    for shape in [0.0, 1.0] { let v = play("fade_grid", &[("shape", shape), ("fadein", 0.2), ("fadeout", 0.4)], None, 1.0, |t| (0.0, vec![[0.8, -0.8], [(t < 0.5) as u8 as f32; 2]])); near(at(&v, 0.1), 0.4, 0.01); near(at(&v, 0.4), 0.8, 1e-4); near(at(&v, 0.7), 0.4, 0.01); near(at(&v, 0.95), 0.0, 1e-4); near(v[9600][0][1], -0.8, 0.01); near(v[9600][1][0], 1.0, 0.01); }
}
#[test] fn slow_waves() {
    let v = play("lfo_shape_grid", &[("hertz", 2.0)], None, 1.0, |_| (1.0, vec![])); near(tone(&out(&v, 0), 2.0), 1.0, 0.02); near(at(&v, 0.125), 1.0, 0.001); let (a, b, c) = (out(&v, 0), out(&v, 1), out(&v, 2)); assert!((0..40000).all(|k| (a[k] + b[k]).abs() < 1e-5 && (c[k] - a[k + 6000]).abs() < 2e-3));
    for (shape, y) in [(0.0, 0.7071), (1.0, 0.5), (2.0, -0.75), (3.0, 1.0), (2.5, 0.125)] { let v = play("lfo_shape_grid", &[("shape", shape)], None, 0.2, |_| (1.0, vec![])); near(at(&v, 0.125), y, 0.002); }
    let v = play("lfo_shape_grid", &[("skew", 0.5), ("shape", 1.0)], None, 1.0, |_| (1.0, vec![])); near(at(&v, 0.3725), 1.0, 0.01);
    let v = play("lfo_shape_grid", &[("shape", 3.0), ("hertz", 0.5), ("fadein", 0.4)], None, 0.9, |_| (1.0, vec![])); near(at(&v, 0.2), 0.5, 0.01); near(at(&v, 0.6), 1.0, 0.01);
    let v = play("lfo_shape_grid", &[("phase", 0.25), ("both", 0.0), ("sync", 5.0)], None, 0.6, |_| (1.0, vec![])); near(at(&v, 0.0), 1.0, 0.001); near(at(&v, 0.25), 0.0, 0.001); near(at(&v, 0.5), 1.0, 0.001);
    // Half notes at the bottom, sixteenths at the top: 1 and 8 cycles a second at this tempo.
    for (pick, hz) in [(0.0, 1.0), (1.0, 8.0)] { let v = out(&play("wobble_grid", &[("pick", 0.0), ("both", 1.0)], None, 2.0, |_| (1.0, vec![[pick; 2]])), 0); near(tone(&v, hz), 1.0, 0.03); }
    let v = out(&play("wobble_grid", &[("pick", 0.0)], None, 2.0, |t| (1.0, vec![[t * 0.5; 2]])), 0); assert!(step(&v) < 0.03, "{}", step(&v)); assert!(v.iter().all(|x| (-1.0..=2.0).contains(x)));
}
#[test] fn listening_to_loudness() {
    let v = play("peak_grid", &[("hold", 0.2), ("fall", 0.1)], None, 0.6, |t| (0.0, vec![[if t < 0.01 { -0.8 } else { 0.0 }, 0.0]])); near(at(&v, 0.15), 0.8, 1e-5); assert!(at(&v, 0.25) < 0.2 && at(&v, 0.5) < 0.001); near(v[100][0][1], 0.0, 0.0);
    // Four drum hits, getting louder, count four times. A steady tone counts once.
    let hits = play("transient_grid", &[], None, 2.0, |t| { let u = t % 0.5; let a = 0.25 * (1.0 + (t / 0.5).floor()); (0.0, vec![[a * (-u * 12.0).exp() * (TAU * 60.0 * u).cos(); 2]]) }); assert_eq!(gates(&out(&hits, 0)), 4); near(hits[2000][1][0], 0.25, 0.01); near(hits[74000][1][0], 1.0, 0.01); for k in 0..4 { assert!(out(&hits, 0)[k * 24000 + 20] > 0.5, "right at hit {k}"); }
    for hz in [50.0, 261.0, 3000.0] { assert_eq!(gates(&out(&play("transient_grid", &[], None, 2.0, |t| (0.0, vec![[0.5 * sine(t, hz); 2]])), 0)), 1, "{hz}"); } assert_eq!(gates(&out(&play("transient_grid", &[], None, 1.0, |t| (0.0, vec![[0.02 * sine(t, 99.0); 2]])), 0)), 0);
}
#[test] fn levels_and_ranges() {
    near(still("amp_grid", &[("gain", 6.0206)], &[[0.25, -0.1]])[0][0], 0.5, 1e-4); near(still("amp_grid", &[("depth", -20.0)], &[[1.0; 2], [1.0; 2]])[0][0], 0.1, 1e-4); assert_eq!(still("amp_grid", &[("gain", -60.0)], &[[1.0; 2]])[0][0], 0.0);
    near(still("bias_grid", &[("add", 0.25), ("depth", 0.5)], &[[0.1, 0.2], [0.4, 0.8]])[0][1], 0.85, 1e-6);
    let c = |soft, x| still("clip_level_grid", &[("low", 0.0), ("high", 0.5), ("soft", soft)], &[[x; 2]])[0][0]; for (x, y) in [(-3.0, 0.0), (0.3, 0.3), (9.0, 0.5)] { near(c(0.0, x), y, 1e-6); } near(c(0.4, 0.3), 0.3, 1e-6); assert!(c(0.4, 0.5) < 0.49 && c(0.4, 0.5) > 0.43 && c(1.0, 50.0) <= 0.5001);
    let r = |x, curve, limit| still("range_grid", &[("outlow", 10.0), ("outhigh", 20.0), ("curve", curve), ("limit", limit)], &[[x; 2]])[0][0]; near(r(0.0, 0.0, 1.0), 15.0, 1e-4); near(r(3.0, 0.0, 1.0), 20.0, 1e-4); near(r(3.0, 0.0, 0.0), 30.0, 1e-4); assert!(r(0.0, 0.5, 1.0) > 17.0 && r(0.0, -0.5, 1.0) < 13.0);
    assert!(still("range_grid", &[("inlow", 1.0)], &[[0.3; 2]])[0][0].abs() <= 1.0, "an empty range is harmless");
    near(still("bipolar_grid", &[], &[[0.75; 2]])[0][0], 0.5, 1e-6); near(still("bipolar_grid", &[("way", 1.0)], &[[0.5; 2]])[0][0], 0.75, 1e-6);
    let k = |kind, amount, x| still("curve_grid", &[("kind", kind), ("amount", amount)], &[[x; 2]])[0][0]; for kind in [0.0, 1.0] { near(k(kind, 0.0, 0.3), 0.3, 1e-5); near(k(kind, 0.8, 0.0), 0.0, 1e-5); near(k(kind, 0.8, 1.0), 1.0, 1e-5); } near(k(0.0, -1.0 / 3.0, 0.5), 0.25, 1e-4); near(k(0.0, -1.0 / 3.0, -0.5), -0.25, 1e-4); near(k(1.0, 0.7, 0.5), 0.5, 1e-5); assert!(k(1.0, 0.7, 0.2) < 0.1 && k(1.0, 0.7, 0.8) > 0.9);
    near(bend(bend(0.3, 0.7), -0.7), 0.3, 1e-5);
}
#[test] fn glides_averages_and_meters() {
    let jump = |to: f32| move |t: f32| (0.0, vec![[if t < 0.1 { 0.0 } else { to }; 2]]);
    for to in [0.2, 5.0] { let v = play("lag_grid", &[("time", 0.2)], None, 0.5, jump(to)); near(at(&v, 0.2), to * 0.5, to * 0.01); near(at(&v, 0.302), to, to * 1e-4); assert!(at(&v, 0.29) < to * 0.96); }
    let v = play("lag_grid", &[("kind", 1.0), ("time", 0.2)], None, 0.5, jump(1.0)); assert!(at(&v, 0.15) > 0.6); near(at(&v, 0.3), 0.99, 0.002);
    let v = play("average_grid", &[("window", 0.1)], None, 0.5, jump(1.0)); near(at(&v, 0.15), 0.5, 0.001); near(at(&v, 0.25), 1.0, 1e-5); near(at(&play("average_grid", &[("window", 0.1)], None, 0.3, |t| (0.0, vec![[0.3 + sine(t, 100.0); 2]])), 0.25), 0.3, 0.001);
    near(at(&play("average_grid", &[("window", 1.0)], None, 2.5, |t| (0.0, vec![[t; 2]])), 2.4, ), 1.9, 0.001); near(at(&play("average_grid", &[("window", 0.0001)], None, 0.1, |_| (0.0, vec![[0.7; 2]])), 0.05), 0.7, 1e-5);
    let db = |a: f32| still("meter_db_grid", &[], &[[a; 2]])[0][0]; near(db(1.0), 1.0, 1e-4); near(db(0.1), 2.0 / 3.0, 1e-3); near(db(0.0), 0.0, 0.0);
}
#[test] fn choosing_and_stereo() {
    for (mix, a, b) in [(0.0, 1.0, 0.0), (0.5, 0.7071, 0.7071), (1.0, 0.0, 1.0)] { let o = still("crossfade_grid", &[("mix", mix)], &[[1.0, 0.0], [0.0, 1.0]])[0]; near(o[0], a, 1e-4); near(o[1], b, 1e-4); }
    let six: Vec<St> = (1..=6).map(|k| [k as f32 * 0.1; 2]).collect(); for k in 1..=6 { near(still("select_grid", &[("pick", k as f32)], &six)[0][0], k as f32 * 0.1, 1e-5); } near(still("select_grid", &[("chooser", 1.0)], &six)[0][0], 0.4, 1e-5);
    let v = play("select_grid", &[("chooser", 1.0)], None, 0.2, |t| (0.0, vec![[1.0; 2], [0.0; 2], [0.0; 2], [0.0; 2], [-1.0; 2], [(t > 0.1) as u8 as f32; 2]])); near(at(&v, 0.09), 1.0, 1e-4); near(at(&v, 0.11), -1.0, 1e-4); assert!(step(&out(&v, 0)) < 0.01);
    let x = [0.6, -0.2]; let o = still("split_grid", &[], &[x]); assert_eq!((o[0], o[1]), ([0.6; 2], [-0.2; 2])); assert_eq!(still("join_grid", &[], &[[0.6; 2], [-0.2; 2]])[0], x);
    let o = still("mid_side_grid", &[], &[x]); near(o[0][0], 0.2, 1e-6); near(o[1][0], 0.4, 1e-6); let b = still("mid_side_grid", &[("way", 1.0)], &[o[0], o[1]])[0]; near(b[0], 0.6, 1e-6); near(b[1], -0.2, 1e-6);
    let o = still("width_grid", &[("width", 0.0)], &[x])[0]; assert_eq!(o[0], o[1]); let o = still("width_grid", &[("width", 2.0)], &[x])[0]; near(o[0] - o[1], 1.6, 1e-5); near(still("width_grid", &[], &[x])[0][1], -0.2, 1e-6);
    assert_eq!(still("balance_grid", &[], &[x])[0], x); let o = still("balance_grid", &[("balance", 0.5)], &[x])[0]; near(o[0], 0.3, 1e-6); near(o[1], -0.2, 1e-6);
    let o = still("stereo_mixer_grid", &[("g1", 1.0), ("g2", 0.5), ("pan2", -1.0), ("mute3", 1.0), ("g4", 0.0)], &[[0.1; 2], [0.2; 2], [1.0; 2], [1.0; 2]])[0]; near(o[0], 0.1 + 0.1 * 2f32.sqrt(), 1e-4); near(o[1], 0.1, 1e-4);
    let o = still("send_grid", &[("g3", 2.0)], &[[0.4; 2]]); near(o[0][0], 0.4, 1e-6); near(o[1][0], 0.2, 1e-6); near(o[2][0], 0.8, 1e-6);
}
#[test] fn the_kick_ducks_the_rest() {
    let v = play("sidechain_grid", &[], None, 1.0, |t| (0.0, vec![[1.0; 2], [if (0.3..0.4).contains(&t) { sine(t, 60.0) } else { 0.0 }; 2]])); near(at(&v, 0.2), 1.0, 1e-4); near(at(&v, 0.36), 0.2, 0.02); near(at(&v, 0.95), 1.0, 0.01); assert!(step(&out(&v, 0)) < 0.03);
    let v = play("sidechain_grid", &[], None, 2.0, |_| (0.0, vec![[1.0; 2]])); let low: Vec<f32> = out(&v, 0).iter().map(|x| (*x < 0.5) as u8 as f32).collect(); assert_eq!(gates(&low), 4, "by itself it pumps on each beat");
}
#[test] fn extremes_stay_tame() {
    for d in defs() { for top in [false, true] {
        let set: Vec<(&str, f32)> = d.params.iter().map(|p| (p.name.as_str(), match &p.kind { Kind::Float { min, max } => if top { *max } else { *min }, Kind::Int { min, max } => (if top { *max } else { *min }) as f32, Kind::Menu(o) => if top { o.len() as f32 - 1.0 } else { 0.0 }, _ => top as u8 as f32 })).collect();
        let v = play(d.ty, &set, d.params.iter().any(|p| p.kind == Kind::Str).then_some("0:1 0:0 0:1"), 0.3, |t| { let s = sine(t, 700.0) * 4.0; ((sine(t, 30.0) > 0.0) as u8 as f32, vec![[s, -s]; d.pins.len()]) });
        assert!(v.iter().flatten().flatten().all(|x| x.abs() < 300.0), "{} {top}", d.ty);
    } }
}
/// The set-up of the shared test, for these modules only. A steady tone has one hit, so the hit detector is quiet later on.
#[test] fn all_of_them_in_a_grid() {
    for d in defs() {
        let (mut e, g) = grid(&format!("{OUT}a = me.create('oscillator_grid', 'src', kind='saw')\nc = me.create('clock_grid', 'clk', rate='1/16')\nm = me.create('{}', 'm')\no.connect(m)", d.ty));
        for (k, p) in d.pins.iter().enumerate() { let from = match *p { "gate" => "clk", "restart" | "speed" => continue, _ => "src" }; e.run(g, &format!("op('m').connect(op('{from}'), {k})")).unwrap(); }
        keys(&mut e, g, "a"); let first = hear(&mut e, g, 0.6); assert!(first.iter().all(|x| x.is_finite() && x.abs() < 12.0), "{}", d.ty); let l = loud(&hear(&mut e, g, 0.5)); if d.ty == "transient_grid" { assert_eq!(gates(&first), 1); } else { assert!(l > 0.01, "{} is silent: {l}", d.ty); }
    }
}
#[test] fn they_are_light() {
    for d in defs() { let t = std::time::Instant::now(); play(d.ty, &[], d.params.iter().any(|p| p.kind == Kind::Str).then_some("0:0 0.1:1 2:0"), 1.0, |t| (1.0, vec![[t, 0.5]; d.pins.len()])); let us = t.elapsed().as_secs_f64() / 48000.0 * 1e6; assert!(us < 1.0, "{} takes {us} microseconds a sample", d.ty); }
}
