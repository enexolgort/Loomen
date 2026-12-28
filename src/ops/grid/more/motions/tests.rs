use super::super::super::tests::*;
use super::*;

/// Runs one module by itself at 120 beats a minute: parameters by name (menus by number), texts in order, and inputs for each sample; None is not wired.
fn play(ty: &str, set: &[(&str, f32)], texts: &[&str], sec: f32, seed: u32, f: impl Fn(f32) -> Vec<Option<f32>>) -> Vec<[St; OUTS]> {
    let d = defs().into_iter().find(|d| d.ty == ty).unwrap(); for (n, _) in set { assert!(d.params.iter().any(|p| p.name == *n), "{ty} has no {n}"); }
    let p: Vec<f32> = d.params.iter().map(|p| set.iter().rfind(|s| s.0 == p.name).map(|s| s.1).unwrap_or_else(|| match (&p.kind, &p.default) { (Kind::Menu(o), Value::Str(s)) => o.iter().position(|q| q == s).unwrap() as f32, (Kind::Str, _) => 0.0, _ => p.default.num() as f32 })).collect();
    let mut m = (TABLE.iter().find(|k| k.ty == ty).unwrap().make)(); for (k, q) in d.params.iter().enumerate().filter(|(_, q)| q.kind == Kind::Str) { m.text(k, texts.get(k).copied().unwrap_or(&q.default.text())).unwrap(); }
    (0..(sec * RATE).round() as usize).map(|k| {
        let mut i = [In::default(); INS]; for (i, v) in i.iter_mut().zip(f(k as f32 * DT)) { if let Some(v) = v { *i = In { on: true, v: [v; 2] }; } }
        let mut o = [[0.0; 2]; OUTS]; m.tick(&Now { note: Note { pitch: 0.0, gate: 0.0, vel: 0.5 }, beat: k as f64 / 24000.0, beats: 0.5, ext: [0.0; 2], seed }, &p, &i, &mut o); assert!(o.iter().flatten().all(|x| x.is_finite() && x.abs() < 100.0), "{ty} {set:?}"); o
    }).collect()
}
fn out(v: &[[St; OUTS]], o: usize) -> Vec<f32> { v.iter().map(|x| x[o][0]).collect() }
fn at(v: &[f32], sec: f32) -> f32 { v[((sec * RATE).round() as usize).min(v.len() - 1)] }
fn step(v: &[f32]) -> f32 { v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) }
fn top(v: &[f32]) -> f32 { v.iter().copied().fold(f32::MIN, f32::max) }
fn low(v: &[f32]) -> f32 { v.iter().copied().fold(f32::MAX, f32::min) }
#[track_caller] fn near(a: f32, b: f32, e: f32) { assert!((a - b).abs() <= e, "{a} should be {b}"); }
fn is(b: bool) -> Option<f32> { Some(b as u8 as f32) }
fn sine(t: f32, hz: f32) -> f32 { ((t * hz).fract() * std::f32::consts::TAU).sin() }

#[test] fn rises_and_falls_on_time() {
    let straight = [("rise", 0.1), ("fall", 0.2), ("fallcurve", 0.0)]; let with = |x: &[(&'static str, f32)]| [&straight[..], x].concat();
    let v = play("rise_fall_grid", &straight, &[], 3.05, 1, |_| vec![]); let y = out(&v, 0); for (t, x) in [(0.05, 0.5), (0.1, 1.0), (0.2, 0.5), (2.75, 0.5), (2.9, 0.5)] { near(at(&y, t), x, 0.005); } assert_eq!((gates(&out(&v, 1)), gates(&out(&v, 2))), (10, 10)); assert!(step(&y) < 0.001);
    let v = play("rise_fall_grid", &with(&[("kind", 1.0)]), &[], 1.0, 1, |t| vec![is(t < 0.01)]); let y = out(&v, 0); near(at(&y, 0.1), 1.0, 0.005); near(at(&y, 0.5), 0.0, 1e-6); assert_eq!(gates(&out(&v, 2)), 1);
    // A new gate in the middle of a fall goes up again from there; letting go early falls from there. Curves do not make it jump.
    for kind in [1.0, 2.0] { let v = out(&play("rise_fall_grid", &[("kind", kind), ("rise", 0.1), ("fall", 0.2), ("risecurve", 0.7), ("fallcurve", -0.6)], &[], 1.0, 1, |t| vec![is((t * 7.0).fract() < 0.4)]), 0); assert!(step(&v) < 0.01, "{kind}: {}", step(&v)); }
    let y = out(&play("rise_fall_grid", &with(&[("kind", 2.0)]), &[], 1.0, 1, |t| vec![is(t < 0.5)]), 0); near(at(&y, 0.45), 1.0, 1e-4); near(at(&y, 0.6), 0.5, 0.005);
    let y = out(&play("rise_fall_grid", &with(&[("kind", 3.0)]), &[], 1.0, 1, |t| vec![None, is(t < 0.5)]), 0); near(at(&y, 0.05), 0.5, 0.005); near(at(&y, 0.6), 0.5, 0.005); near(at(&y, 0.9), 0.0, 1e-6);
    // One octave of speed is twice as fast, and beats follow the song.
    let y = out(&play("rise_fall_grid", &straight, &[], 0.2, 1, |_| vec![None, None, Some(1.0)]), 0); near(at(&y, 0.1), 0.5, 0.005);
    let v = play("rise_fall_grid", &with(&[("unit", 1.0), ("rise", 1.0), ("fall", 1.0)]), &[], 4.01, 1, |_| vec![]); near(at(&out(&v, 0), 3.5), 1.0, 1e-3); near(at(&out(&v, 0), 3.999), 0.0, 0.01); assert_eq!(gates(&out(&v, 2)), 4);
}
#[test] fn chaos_stays_in_bounds_and_moves() {
    for kind in 0..3 {
        let v = play("attractor_grid", &[("kind", kind as f32), ("hertz", 10.0)], &[], 6.0, 1, |_| vec![]);
        for o in 0..3 { let y = out(&v, o); assert!(top(&y) > 0.4 && low(&y) < -0.4 && top(&y) <= 1.0, "{kind} {o}: {} {}", low(&y), top(&y)); let stuck = y.iter().filter(|x| x.abs() > 0.999).count(); assert!(stuck < y.len() / 20, "{kind} {o} sticks to the edge"); assert!(step(&y) < 0.02, "{kind} {o}: {}", step(&y)); }
        // About as many swings as asked for.
        let y = out(&v, 0); let mean = y.iter().sum::<f32>() / y.len() as f32; let turns = y.windows(3).filter(|w| w[1] > w[0] && w[1] >= w[2]).count(); assert!((25..=110).contains(&turns), "{kind}: {turns} swings around {mean}");
        let other = out(&play("attractor_grid", &[("kind", kind as f32), ("hertz", 10.0)], &[], 1.0, 65, |_| vec![]), 0); assert!(other.iter().zip(&y).any(|(a, b)| (a - b).abs() > 0.2), "voices differ");
        let still = out(&play("attractor_grid", &[("kind", kind as f32)], &[], 0.2, 1, |_| vec![None, Some(1.0)]), 0); assert_eq!(step(&still), 0.0);
        let slow = out(&play("attractor_grid", &[("kind", kind as f32), ("hertz", 0.01)], &[], 1.0, 1, |_| vec![]), 0); assert!(slow[0] != slow[47999], "very slow still moves");
        let v = play("attractor_grid", &[("kind", kind as f32), ("hertz", 20.0), ("both", 0.0)], &[], 2.0, 1, |_| vec![Some(20.0)]); assert!(low(&out(&v, 0)) >= 0.0);
    }
}
#[test] fn springs_overshoot_and_settle() {
    let f = |b: f32, sec: f32| out(&play("spring_grid", &[("bounce", b), ("hertz", 5.0)], &[], sec, 1, |t| vec![is(t > 0.01)]), 0);
    let y = f(0.6, 2.0); assert!(top(&y) > 1.2 && top(&y) < 2.0, "{}", top(&y)); near(at(&y, 1.9), 1.0, 0.005); let y = f(0.0, 2.0); assert!(top(&y) < 1.001); near(at(&y, 1.0), 1.0, 0.001);
    let y = f(1.0, 1.0); let turns = y.windows(2).filter(|w| w[0] < 1.0 && w[1] >= 1.0).count(); assert_eq!(turns, 5, "five swings a second");
    let y = out(&play("spring_grid", &[("bounce", 1.0), ("push", 0.5)], &[], 1.0, 1, |t| vec![Some(0.2), is(t > 0.1)]), 0); near(at(&y, 0.05), 0.2, 1e-5); near(top(&y), 0.7, 0.03);
    let y = out(&play("spring_grid", &[("bounce", 1.0), ("hertz", 40.0), ("push", 2.0)], &[], 4.0, 1, |t| vec![Some(sine(t, 40.0)), is((t * 40.0).fract() < 0.5)]), 0); assert!(top(&y) < 80.0);
}
#[test] fn the_vactrol_is_quick_to_open_and_slow_to_close() {
    let v = play("vactrol_grid", &[], &[], 2.0, 1, |t| vec![Some(sine(t, 440.0) * 0.5 + sine(t, 7040.0) * 0.5), is(t < 0.05)]); let (y, l) = (out(&v, 0), out(&v, 1));
    assert!(at(&l, 0.03) > 0.95); let (a, b) = (at(&l, 0.2), at(&l, 0.65)); assert!(a > 0.1 && a < 0.8 && b < 0.1 && b > 0.0005, "{a} {b}"); assert!(at(&l, 1.99) < 1e-3);
    // The highs go first.
    let part = |a: f32| { let k = (a * RATE) as usize; let w = &y[k..k + 4800]; tone(w, 7040.0) / tone(w, 440.0) }; assert!(part(0.25) < part(0.0) * 0.4, "{} {}", part(0.0), part(0.25));
    assert_eq!(top(&out(&play("vactrol_grid", &[], &[], 0.2, 1, |_| vec![Some(1.0), Some(-3.0)]), 0)), 0.0); let v = play("vactrol_grid", &[("dark", 0.0), ("bright", 1.0), ("touch", 1.0)], &[], 0.5, 1, |_| vec![Some(1.0), Some(9.0)]); near(at(&out(&v, 0), 0.4), 0.5, 0.01);
}
#[test] fn pitches_drift_by_cents() {
    let v = out(&play("drift_grid", &[("amount", 20.0), ("speed", 5.0), ("each", 0.0)], &[], 5.0, 3, |_| vec![Some(1.0)]), 0); assert!(top(&v) > 1.0 + 5.0 / 1200.0 && low(&v) < 1.0 - 5.0 / 1200.0 && top(&v) <= 1.0 + 20.1 / 1200.0 && step(&v) < 1e-4);
    let v = out(&play("drift_grid", &[("amount", 0.0), ("each", 50.0)], &[], 1.0, 3, |t| vec![None, is((t * 5.0).fract() < 0.5)]), 0); let n: Vec<f32> = (0..5).map(|k| at(&v, k as f32 * 0.2 + 0.1)).collect(); assert!(n.windows(2).all(|w| w[0] != w[1]) && n.iter().all(|x| x.abs() <= 50.1 / 1200.0)); assert_eq!(at(&v, 0.01), at(&v, 0.19));
    let v = out(&play("drift_grid", &[("amount", 0.0), ("each", 0.0)], &[], 0.1, 3, |_| vec![Some(0.25)]), 0); assert!(v.iter().all(|x| *x == 0.25));
}
#[test] fn bars_as_text() {
    assert_eq!(bars("17-32, 1-8;40 48-").unwrap(), [(0.0, 8.0), (16.0, 32.0), (39.0, 40.0), (47.0, f64::INFINITY)]); assert_eq!(bars("1-8 9–12 11").unwrap(), [(0.0, 12.0)], "parts that touch have no dip between them"); assert!(bars("").unwrap().is_empty());
    for bad in ["0-4", "8-1", "a", "1-b", "-4", "1.5", "1-2-3", "-"] { assert!(bars(bad).unwrap_err().contains(bad), "{bad}"); }
}
#[test] fn sections_start_and_end_on_the_bar() {
    // A bar is two seconds here; one beat to a bar makes it half a second.
    let v = play("song_sections_grid", &[], &["2-3", "1", "4-"], 9.0, 1, |_| vec![]); let y = out(&v, 0); let on = y.iter().position(|x| *x > 0.5).unwrap() as f32 / RATE; let off = y.iter().rposition(|x| *x > 0.5).unwrap() as f32 / RATE; near(on, 2.0, 0.001); near(off, 6.0, 0.001); assert_eq!(at(&y, 2.0), 1.0, "the first beat is whole"); assert!(step(&y) < 0.05); assert_eq!((v[0][1][0], at(&out(&v, 1), 2.1), at(&out(&v, 2), 5.9), at(&out(&v, 2), 8.9)), (1.0, 0.0, 0.0, 1.0));
    let y = out(&play("song_sections_grid", &[("beats", 1.0), ("fadein", 1.0), ("fadeout", 2.0)], &["3-5", "", ""], 5.0, 1, |_| vec![Some(-0.5)]), 0); for (t, x) in [(0.99, 0.0), (1.25, -0.25), (2.0, -0.5), (2.5, -0.5), (3.0, -0.25), (3.6, 0.0)] { near(at(&y, t), x, 0.002); }
    // Around the end of a loop: a part on both sides goes on, a tail rings over, and each lap is the same.
    let set = [("beats", 1.0), ("loop", 4.0), ("fadeout", 1.0), ("fadein", 0.5)]; let v = play("song_sections_grid", &set, &["1 4", "4", "1-2"], 6.0, 1, |_| vec![]); assert!(out(&v, 0)[84100..119000].iter().all(|x| *x > 0.999)); near(at(&out(&v, 0), 2.0), 1.0, 1e-4); near(at(&out(&v, 0), 2.2), 1.0, 1e-4); near(at(&out(&v, 1), 2.25), 0.5, 0.01); near(at(&out(&v, 1), 0.25), 0.0, 1e-6); near(at(&out(&v, 2), 2.125), 0.5, 0.01);
    for o in 0..3 { let y = out(&v, o); assert!(step(&y) < 0.001, "{o}"); assert!((96000..192000).all(|k| (y[k] - y[k + 96000]).abs() < 1e-4), "{o}"); }
}
#[test] fn scenes_change_with_a_fade() {
    let set = [("bars", 1.0), ("beats", 1.0), ("fade", 0.5), ("level", 1.0)]; let ins = |_: f32| vec![Some(0.1), Some(0.2), None, Some(0.4)];
    let v = play("scene_mixer_grid", &set, &["1 12 0 34"], 2.6, 1, ins); let y = out(&v, 0); for (t, x) in [(0.0, 0.1), (0.4, 0.1), (0.625, 0.2), (0.9, 0.3), (1.4, 0.0), (1.9, 0.4), (2.4, 0.1)] { near(at(&y, t), x, 1e-3); } assert!(step(&y) < 1e-3); near(at(&out(&v, 1), 1.6), 4.0, 0.0);
    let v = play("scene_mixer_grid", &[&set[..], &[("repeat", 0.0), ("fade", 0.0)]].concat(), &["1 2"], 2.0, 1, ins); near(at(&out(&v, 0), 0.51), 0.2, 1e-4); near(at(&out(&v, 0), 1.9), 0.2, 1e-4); assert!(step(&out(&v, 0)) < 0.01);
    let mut m = Scenes::default(); for bad in ["", "17", "a"] { assert!(m.text(0, bad).is_err(), "{bad}"); }
}
#[test] fn corners_and_the_way_between() {
    for (x, y, want) in [(0.0, 0.0, 1.0), (1.0, 0.0, 2.0), (0.0, 1.0, 4.0), (1.0, 1.0, 8.0), (0.5, 0.0, 3.0 * 0.70711), (0.5, 0.5, 7.5)] { let v = play("xy_mixer_grid", &[("x", x), ("y", y)], &[], 0.1, 1, |_| vec![Some(1.0), Some(2.0), Some(4.0), Some(8.0)]); near(v[4000][0][0], want, 0.001); }
    let v = out(&play("xy_mixer_grid", &[], &[], 0.5, 1, |t| vec![Some(1.0), Some(-1.0), None, None, Some(if (t * 10.0).fract() < 0.5 { 9.0 } else { -9.0 })]), 0); assert!(step(&v) < 0.02 && top(&v) > 0.6 && low(&v) < -0.6, "{}", step(&v));
}
#[test] fn the_switch_takes_turns() {
    let ins = |t: f32| vec![is((t * 10.0).fract() < 0.5), Some(0.1), None, Some(0.3), Some(0.4)]; let list = |order: f32| { let v = play("step_switch_grid", &[("order", order)], &[], 2.0, 1, ins); assert!(step(&out(&v, 0)) < 0.01); (0..20).map(|k| { let t = k as f32 * 0.1 + 0.04; let n = at(&out(&v, 1), t); near(at(&out(&v, 0), t), n / 10.0, 1e-4); n as i32 }).collect::<Vec<_>>() };
    assert_eq!(list(0.0)[..7], [1, 3, 4, 1, 3, 4, 1]); assert_eq!(list(1.0)[..9], [1, 3, 4, 3, 1, 3, 4, 3, 1]); let r = list(2.0); assert!(r.windows(2).all(|w| w[0] != w[1]) && [1, 3, 4].iter().all(|k| r.contains(k)), "{r:?}");
    let v = out(&play("step_switch_grid", &[], &[], 4.1, 1, |_| vec![None, Some(0.1), Some(0.2)]), 1); assert_eq!((at(&v, 1.9), at(&v, 2.1), at(&v, 4.05)), (1.0, 2.0, 1.0), "a bar each"); assert_eq!(top(&out(&play("step_switch_grid", &[], &[], 0.1, 1, |_| vec![]), 0)), 0.0);
    let v = out(&play("step_switch_grid", &[], &[], 0.1, 1, |_| vec![Some(0.0), None, Some(0.2)]), 0); near(v[0], 0.2, 1e-6);
}
#[test] fn sounds_go_round_the_listener() {
    let v = play("auto_pan_grid", &[("width", 1.0)], &[], 2.0, 1, |t| vec![Some(sine(t, 3000.0) * 0.5)]); let part = |sec: f32, side: usize| { let k = (sec * RATE) as usize; loud(&v[k - 1200..k + 1200].iter().map(|x| x[0][side]).collect::<Vec<_>>()) };
    assert!(part(0.5, 1) > part(0.5, 0) * 8.0 && part(1.5, 0) > part(1.5, 1) * 8.0); near(part(1.0, 0), part(1.0, 1), 0.01); let front = part(0.05, 0) + part(0.05, 1); assert!(part(1.0, 0) + part(1.0, 1) < front * 0.85);
    let v = play("auto_pan_grid", &[("width", 0.0), ("behind", 0.0)], &[], 0.5, 1, |t| vec![Some(sine(t, 300.0))]); assert!(v.iter().enumerate().all(|(k, x)| (x[0][0] - sine(k as f32 * DT, 300.0)).abs() < 1e-3), "no width and no depth change nothing");
}
/// Every slider at its lowest and highest, alone and all together, with nothing wired and with wild inputs.
#[test] fn extremes_do_no_harm() {
    for d in defs() {
        let ends: Vec<(&str, f32, f32)> = d.params.iter().filter_map(|p| Some((p.name.as_str(), match &p.kind { Kind::Float { min, max } => (*min, *max), Kind::Int { min, max } => (*min as f32, *max as f32), Kind::Toggle => (0.0, 1.0), Kind::Menu(o) => (0.0, o.len() as f32 - 1.0), _ => return None }))).map(|(n, (a, b))| (n, a, b)).collect();
        let mut sets = vec![ends.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(), ends.iter().map(|e| (e.0, e.2)).collect()]; for e in &ends { sets.push(vec![(e.0, e.1)]); sets.push(vec![(e.0, e.2)]); }
        for s in sets { play(d.ty, &s, &[], 0.1, 7, |_| vec![]); let v = play(d.ty, &s, &[], 0.3, 7, |t| (0..6).map(|k| Some(sine(t, 90.0 * (k + 1) as f32) * 3.0)).collect()); assert!(v.iter().flatten().flatten().all(|x| x.abs() < 60.0), "{} {s:?}", d.ty); }
    }
}
#[test] fn mistakes_in_a_text_show_on_the_module() {
    let (mut e, g) = grid(&format!("{OUT}m = me.create('song_sections_grid', 'm', part1='1-2')\no.connect(m)")); near(*hear(&mut e, g, 0.1).last().unwrap(), 1.0, 1e-3);
    e.run(g, "op('m').par.part1 = '8-1'").unwrap(); e.step(1.0 / 60.0); let m = e.g.resolve(g, "m").unwrap(); let _ = e.output(m, 0); assert!(e.error(m).is_some_and(|x| x.contains("8-1")));
}
/// How much of one core each module takes. Prints; the limit is loose because this is a build for tests.
#[test] fn light_enough_for_live() {
    for d in defs() { let t = std::time::Instant::now(); play(d.ty, &[], &[], 1.0, 1, |t| { let x = Some(t * 50.0 % 2.0 - 1.0); vec![x; 6] }); let s = t.elapsed().as_secs_f32(); println!("{} {:.2}%", d.ty, s * 100.0); assert!(s < 0.5, "{} {s}", d.ty); }
}
