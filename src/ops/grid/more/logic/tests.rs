use super::super::super::tests::*;
use super::defs;
use crate::{engine::Engine, graph::NodeId};

/// A grid whose sound is output `k` of the module 'm', which a script makes.
fn patch(src: &str, k: usize) -> (Engine, NodeId) { grid(&format!("{OUT}{src}\no.connect(m, 0, {k})")) }
/// What it plays, without the tiny error that panning adds.
fn run(src: &str, k: usize, sec: f32) -> Vec<f32> { let (mut e, g) = patch(src, k); hear(&mut e, g, sec).iter().map(|x| (x * 1e5).round() / 1e5).collect() }
/// A module 'm' with steady numbers wired into its inputs, one after the other.
fn fed(ty: &str, set: &str, vals: &[f32]) -> String { let mut s = format!("m = me.create('{ty}', 'm'{}{set})\n", if set.is_empty() { "" } else { ", " }); for (i, v) in vals.iter().enumerate() { s += &format!("v{i} = me.create('scale_grid', 'v{i}', mul=0, add={v})\nm.connect(v{i}, {i})\n"); } s }
fn is(ty: &str, set: &str, vals: &[f32], k: usize, want: f32) { let y = *run(&fed(ty, set, vals), k, 0.05).last().unwrap(); assert!((y - want).abs() < 2e-3, "{ty} {set} {vals:?} output {k}: {y}, not {want}"); }
/// Where gates open, and how long each one lasts, in samples. A gate still open at the end counts until there.
fn spans(v: &[f32]) -> Vec<(usize, usize)> { let mut r: Vec<(usize, usize)> = vec![]; let mut was = false; for (i, x) in v.iter().enumerate() { let on = *x > 0.5; if on && !was { r.push((i, 0)); } if on { r.last_mut().unwrap().1 += 1; } was = on; } r }
fn near(a: usize, b: f32) -> bool { (a as f32 - b).abs() <= 3.0 }
/// A clock 'c'. At 120 beats a minute a sixteenth lasts 6000 samples.
fn clocked(ty: &str, set: &str, rate: &str, pin: usize) -> String { format!("c = me.create('clock_grid', 'c', rate='{rate}')\nm = me.create('{ty}', 'm'{}{set})\nm.connect(c, {pin})", if set.is_empty() { "" } else { ", " }) }

/// Like the test for all modules, for this file alone. Those listed give exactly zero there, and should.
#[test] fn all_of_them_behave() {
    let zero = ["pitch_scale_grid", "chord_grid", "scale_custom_grid", "detect_pitch_grid", "delay_note_grid", "subtract_grid", "modulo_grid", "integrate_grid"]; let mut quiet = vec![];
    for d in defs() {
        assert!(d.help.ends_with('.'), "{}", d.ty); let mut s = format!("a = me.create('oscillator_grid', 'src', kind='saw')\nc = me.create('clock_grid', 'clk', rate='1/16')\nm = me.create('{}', 'm')", d.ty);
        for (k, p) in d.pins.iter().enumerate() { let w = match *p { "gate" | "clock" => "c", "pitch" | "restart" => continue, _ => "a" }; s += &format!("\nm.connect({w}, {k})"); }
        for k in 0..d.outs.len() { let (mut e, g) = patch(&s, k); keys(&mut e, g, "a"); hear(&mut e, g, 0.6); let v = hear(&mut e, g, 0.5); assert!(v.iter().all(|x| x.is_finite() && x.abs() < 12.0), "{}", d.ty); if k == 0 && loud(&v) <= 0.01 { quiet.push(d.ty); } }
    }
    assert_eq!(quiet, zero);
}
#[test] fn pitches_move_as_told() {
    for (ty, set, x, k, y) in [("octave_grid", "octaves=2", 0.25, 0, 2.25), ("ratio_grid", "", 1.0, 0, 1.0 + 1.5f32.log2()), ("ratio_grid", "top=1, bottom=4", 0.0, 0, -2.0), ("pitch_scale_grid", "amount=0.5, root=12", 2.0, 0, 1.5), ("pitch_scale_grid", "amount=-1", 0.5, 0, -0.5),
        ("bend_grid", "bend=0.5, range=12", 1.0, 0, 1.5), ("pitch_to_hz_grid", "top=261.6256", 1.0, 0, 2.0), ("pitch_to_hz_grid", "top=523.2511", 2.0, 1, 1.0), ("chord_grid", "kind='minor'", 1.0, 1, 1.25), ("chord_grid", "", 0.0, 2, 7.0 / 12.0), ("chord_grid", "inversion=1", 0.0, 0, 4.0 / 12.0), ("chord_grid", "inversion=1", 0.0, 2, 1.0), ("chord_grid", "kind='fifths', inversion=1", 0.0, 2, 2.0),
        ("scale_custom_grid", "", 6.4 / 12.0, 0, 7.0 / 12.0), ("scale_custom_grid", "", -0.9 / 12.0, 0, -1.0 / 12.0), ("scale_custom_grid", "", 1.0 + 3.4 / 12.0, 0, 1.0 + 4.0 / 12.0)] { is(ty, set, &[x], k, y); }
    is("octave_grid", "", &[0.5, 0.8], 0, 1.5); is("bend_grid", "", &[1.0, 9.0], 0, 1.0 + 2.0 / 12.0);
    let off: Vec<String> = (0..12).map(|k| format!("n{k}=0")).collect(); is("scale_custom_grid", &off.join(", "), &[0.123], 0, 0.123); is("scale_custom_grid", &off.join(", ").replace("n9=0", "n9=1"), &[0.1], 0, -0.25);
}
#[test] fn sequences_play_their_notes() {
    // The middle of each sixteenth, in semitones.
    let notes = |v: &[f32], n: usize| (0..n).map(|k| (v[k * 6000 + 1500] * 12.0).round() as i32).collect::<Vec<_>>();
    for (set, want) in [("notes='0 4 7'", vec![0, 4, 7, 0, 4, 7]), ("notes='0 4 7', order='down'", vec![7, 4, 0, 7, 4, 0]), ("notes='0 4 7', order='both'", vec![0, 4, 7, 4, 0, 4]), ("notes='0,7', octaves=2", vec![0, 7, 12, 19, 0, 7]), ("notes='5', order='both'", vec![5, 5, 5, 5, 5, 5])] { let v = run(&format!("m = me.create('arpeggio_grid', 'm', held=0, {set})"), 0, 0.8); assert_eq!(notes(&v, 6), want, "{set}"); }
    let v = run("m = me.create('arpeggio_grid', 'm', held=0, notes='0 4 7', order='random')", 0, 4.0); let r = notes(&v, 32); for x in [0, 4, 7] { assert!(r.iter().filter(|y| **y == x).count() > 3, "{r:?}"); }
    let (mut e, g) = patch("m = me.create('arpeggio_grid', 'm')", 1); assert_eq!(gates(&hear(&mut e, g, 0.5)), 0); keys(&mut e, g, "a"); assert_eq!(gates(&hear(&mut e, g, 1.0)), 8, "it plays while a key is down");
    let s = |t: &str| format!("m = me.create('long_steps_grid', 'm', notes='{t}')"); assert_eq!(notes(&run(&s("0 3 - 7 . 12"), 0, 0.8), 6), [0, 3, 3, 7, 7, 12]);
    let g = spans(&run(&s("0 3 - 7 . 12"), 1, 0.74)); let at: Vec<usize> = g.iter().map(|x| (x.0 + 100) / 6000).collect(); assert_eq!(at, [0, 1, 3, 5]); assert!(near(g[0].1, 3000.0) && near(g[2].1, 9000.0), "the held note is longer: {g:?}");
    let long: Vec<String> = (0..64).map(|k| (k % 24).to_string()).collect(); assert_eq!(notes(&run(&s(&long.join(" ")), 0, 8.0), 64), (0..64).map(|k| k % 24).collect::<Vec<_>>());
    for (k, n) in [(0, 4), (1, 6), (2, 16)] { assert_eq!(gates(&run("m = me.create('drum_steps_grid', 'm', a='x...x...|x...x...', b='x.. x..', c='X')", k, 2.0)), n, "lane {k}"); }
    // A mistake shows on the module, and the notes before it keep playing.
    for (ty, par, bad, says) in [("long_steps_grid", "notes", "0 x 3", "\\\"x\\\" is not a number"), ("drum_steps_grid", "b", "x..q", "\\\"q\\\" is no step"), ("arpeggio_grid", "notes", " ", "at least one"), ("formula_grid", "formula", "a +", "too early")] {
        let (mut e, g) = patch(&format!("m = me.create('{ty}', 'm')"), 0); hear(&mut e, g, 0.1); e.run(g, &format!("op('m').par.{par} = '{bad}'")).unwrap(); let m = e.g.resolve(g, "m").unwrap(); for _ in 0..3 { e.step(1.0 / 60.0); let _ = e.output(m, 0); e.finish(); } let x = format!("{:?}", e.error(m)); assert!(x.contains(says), "{ty}: {x}"); hear(&mut e, g, 0.1);
    }
}
#[test] fn pitch_is_heard() {
    for (kind, semis, by) in [("sine", 9, 1.0), ("saw", -17, 1.0), ("pulse", 5, 0.1), ("triangle", 24, 0.5)] {
        let s = format!("a = me.create('oscillator_grid', 'a', kind='{kind}', semis={semis})\nq = me.create('scale_grid', 'q', mul={by}, add=0.2)\nq.connect(a)\nm = me.create('detect_pitch_grid', 'm', top=2000)\nm.connect(q)");
        let v = *run(&s, 0, 0.5).last().unwrap() * 12.0; assert!((v - semis as f32).abs() < 0.05, "{kind}: {v}, not {semis}"); assert_eq!(*run(&s, 1, 0.5).last().unwrap(), 1.0);
    }
    assert_eq!(gates(&run(&fed("detect_pitch_grid", "", &[0.5]), 1, 0.5)), 0, "a steady level has no pitch");
}
#[test] fn gates_are_reshaped_on_time() {
    let v = spans(&run(&clocked("gate_length_grid", "seconds=0.02", "1/4", 0), 0, 1.0)); assert_eq!(v.len(), 2); assert!(v.iter().all(|x| near(x.1, 960.0)), "{v:?}"); assert!(near(spans(&run(&clocked("gate_length_grid", "sync='1/8'", "1/4", 0), 0, 1.0))[0].1, 12000.0));
    assert_eq!(gates(&run(&clocked("gate_length_grid", "seconds=1", "1/8", 0), 0, 1.0)), 4, "it strikes again while open"); assert_eq!(gates(&run(&clocked("gate_length_grid", "seconds=1, again=0", "1/8", 0), 0, 1.0)), 1);
    let v = spans(&run(&clocked("gate_delay_grid", "seconds=0.1", "1/4", 0), 0, 1.0)); assert!(near(v[0].0, 4800.0) && near(v[0].1, 12000.0) && near(v[1].0, 28800.0), "{v:?}"); assert!(near(spans(&run(&clocked("gate_delay_grid", "sync='1/2'", "1/16", 0), 0, 1.5))[0].0, 48000.0), "longer than several gates");
    let v = spans(&run(&clocked("gate_repeat_grid", "count=3, seconds=0.02", "1/4", 0), 0, 1.0)); assert_eq!(v.len(), 6); assert!(near(v[1].0, 960.0) && near(v[2].0, 1920.0) && near(v[3].0, 24000.0) && near(v[0].1, 480.0), "{v:?}");
    let v = spans(&run(&clocked("swing_grid", "amount=0.5", "1/16", 0), 0, 0.99)); assert_eq!(v.len(), 8); for (k, x) in v.iter().enumerate() { assert!(near(x.0, k as f32 * 6000.0 + if k % 2 == 1 { 3000.0 } else { 0.0 }), "{v:?}"); } assert_eq!(gates(&run(&clocked("swing_grid", "amount=0.85", "1/16", 0), 0, 0.99)), 8, "none get lost");
    let v = spans(&run(&clocked("clock_multiply_grid", "by=3", "1/4", 0), 0, 1.99)); assert_eq!(v.len(), 1 + 3 * 3); assert!(near(v[2].0, 32000.0) && near(v[3].0, 40000.0) && near(v[2].1, 4000.0), "{v:?}");
    let b = clocked("burst_grid", "count=4, gap=0.02, stretch=2, fade=0.5", "1-bar", 0); let v = spans(&run(&b, 0, 1.0)); assert_eq!(v.len(), 4); assert!(near(v[1].0, 960.0) && near(v[2].0, 2880.0) && near(v[3].0, 6720.0), "{v:?}"); assert!((run(&b, 1, 1.0).last().unwrap() - 0.125).abs() < 1e-3);
}
#[test] fn chance_position_and_held_notes() {
    let set = "steps=4, c1=1, c2=0, c3=0.5, c4=0"; let v = spans(&run(&format!("m = me.create('probability_seq_grid', 'm', {set})"), 0, 16.0)); let on = |s: usize| v.iter().filter(|x| (x.0 + 100) / 6000 % 4 == s).count(); assert_eq!((on(0), on(1), on(3)), (32, 0, 0)); assert!((6..=26).contains(&on(2)), "{}", on(2)); assert_eq!(gates(&run(&format!("m = me.create('probability_seq_grid', 'm', {set})"), 1, 16.0)), 128 - v.len());
    let s = |x: &str, k| run(&format!("m = me.create('song_position_grid', 'm'{x})"), k, 3.3); let at = |v: Vec<f32>, sec: f32| v[(sec * 48000.0) as usize]; assert_eq!((at(s("", 0), 1.9), at(s("", 0), 2.1)), (1.0, 2.0)); assert_eq!((at(s("", 1), 1.6), at(s("", 1), 2.1)), (4.0, 1.0)); assert!((at(s("", 2), 3.0) - 0.5).abs() < 1e-3); assert_eq!(at(s(", beats=3, loop=2", 0), 3.2), 1.0);
    // The pitch swings all the time, but each note keeps the one it began with.
    let s = |set: &str| format!("l = me.create('lfo_grid', 'l', hertz=0.9)\nc = me.create('clock_grid', 'c', rate='1/8')\nm = me.create('delay_note_grid', 'm', {set})\nm.connect(l, 0)\nm.connect(c, 1)"); let v = run(&s("seconds=0"), 0, 1.0); for k in 0..4 { let want = (k as f32 * 0.25 * 0.9 * std::f32::consts::TAU).sin(); assert!((v[k * 12000 + 10] - want).abs() < 0.01 && v[k * 12000 + 10] == v[k * 12000 + 11900], "note {k}"); }
    let w = run(&s("seconds=0.1"), 0, 0.99); assert!((w[12000 + 4900] - v[12100]).abs() < 1e-3 && (w[12000 + 4700] - v[100]).abs() < 1e-3, "pitch and gate arrive together"); assert!(near(spans(&run(&s("seconds=0.1"), 1, 0.99))[1].0, 16800.0));
}
#[test] fn logic_decides() {
    for (ty, set, v, k, y) in [("not_grid", "", &[1.0][..], 0, 0.0), ("not_grid", "", &[0.0], 0, 1.0), ("nand_nor_grid", "", &[1.0, 1.0], 0, 0.0), ("nand_nor_grid", "", &[1.0, 0.0, 1.0], 0, 1.0), ("nand_nor_grid", "kind='nor'", &[0.0, 0.0], 0, 1.0), ("nand_nor_grid", "kind='nor'", &[0.0, 1.0], 0, 0.0),
        ("latch_grid", "", &[1.0, 1.0], 0, 1.0), ("latch_grid", "wins='reset'", &[1.0, 1.0], 0, 0.0), ("equal_grid", "", &[0.5, 0.505], 0, 1.0), ("equal_grid", "", &[0.5, 0.52], 0, 0.0), ("equal_grid", "value=0.5", &[0.5], 0, 1.0), ("between_grid", "low=-0.5, high=0.5", &[0.4], 0, 1.0), ("between_grid", "low=0.5, high=-0.5", &[0.6], 0, 0.0), ("between_grid", "", &[0.6], 1, 1.0),
        ("majority_grid", "", &[1.0, 1.0, 0.0], 0, 1.0), ("majority_grid", "", &[1.0, 1.0, 0.0, 0.0], 0, 0.0)] { is(ty, set, v, k, y); }
    let v = spans(&run(&clocked("toggle_grid", "", "1/8", 0), 0, 1.0)); assert_eq!(v.len(), 2); assert!(near(v[0].1, 12000.0) && near(v[1].0, 24000.0)); assert!(near(spans(&run(&clocked("toggle_grid", "", "1/8", 0), 1, 1.0))[0].0, 12000.0));
    let s = "c = me.create('clock_grid', 'c', rate='1/2', length=0.05)\nd = me.create('gate_delay_grid', 'd', seconds=0.3)\nd.connect(c)\nm = me.create('latch_grid', 'm')\nm.connect(c, 0)\nm.connect(d, 1)"; let v = spans(&run(s, 0, 1.99)); assert_eq!(v.len(), 2); assert!(near(v[0].1, 14400.0), "{v:?}");
    let at = |v: &[f32]| (0..7).map(|k| v[k * 6000 + 1500]).collect::<Vec<_>>(); let c = |set: &str, k| at(&run(&clocked("counter_grid", set, "1/16", 0), k, 0.9)); assert_eq!(c("to=3", 0), [1.0, 2.0, 3.0, 1.0, 2.0, 3.0, 1.0]); assert_eq!(c("to=3", 1), [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0]); assert_eq!(c("to=3, over=0", 0), [1.0, 2.0, 3.0, 3.0, 3.0, 3.0, 3.0]); assert_eq!(c("to=4, unit=1", 0)[0], 0.25);
    for (k, first) in [(0, 0.0), (1, 6000.0)] { let v = spans(&run(&clocked("edge_grid", "length=0.01", "1/8", 0), k, 0.49)); assert_eq!(v.len(), 2, "output {k}"); assert!(near(v[0].0, first) && near(v[0].1, 480.0) && near(v[1].0, first + 12000.0), "{v:?}"); }
    let v = spans(&run("q = me.create('steps_grid', 'q', steps=4, n1=0, n2=0, n3=5, n4=5)\nm = me.create('any_change_grid', 'm')\nm.connect(q)", 0, 0.99)); assert_eq!(v.len(), 3); assert!(near(v[0].0, 12000.0) && near(v[1].0, 24000.0) && near(v[0].1, 480.0), "{v:?}");
}
#[test] fn math_adds_up() {
    let ln = std::f32::consts::LN_2;
    for (ty, set, v, y) in [("subtract_grid", "", &[0.5, 0.75][..], -0.25), ("subtract_grid", "value=2", &[0.5], -1.5), ("divide_by_grid", "", &[0.5, 0.25], 2.0), ("divide_by_grid", "", &[1.0, 0.0], 10.0), ("divide_by_grid", "", &[0.0, 0.0], 0.0), ("divide_by_grid", "limit=3", &[-1.0, 0.1], -3.0), ("power_grid", "", &[0.5], 0.25), ("power_grid", "", &[-0.5], -0.25), ("power_grid", "", &[0.25, 0.5], 0.5), ("power_grid", "power=-4", &[0.0], 1000.0),
        ("exp_log_grid", "", &[0.0], 1.0), ("exp_log_grid", "kind='log'", &[2.0], ln), ("exp_log_grid", "kind='exp2'", &[1.5], 1.5f32.exp2()), ("exp_log_grid", "kind='log2'", &[0.25], -2.0), ("absolute_grid", "", &[-0.7], 0.7), ("sign_grid", "", &[-0.2], -1.0), ("sign_grid", "quiet=0.3", &[-0.2], 0.0), ("sign_grid", "", &[0.0], 0.0),
        ("round_grid", "", &[0.6], 0.5), ("round_grid", "kind='down'", &[-0.1], -0.25), ("round_grid", "kind='up'", &[0.3], 0.5), ("round_grid", "step=0", &[0.3], 0.3), ("modulo_grid", "", &[1.25], 0.25), ("modulo_grid", "", &[-0.25, 0.75], 0.5), ("modulo_grid", "size=0", &[1.0], 0.0),
        ("minimum_grid", "", &[0.5, -0.5, 0.2, 0.1, 0.9, 0.3], -0.5), ("minimum_grid", "", &[0.5], 0.5), ("maximum_grid", "", &[-0.5, -0.2], -0.2), ("product_grid", "", &[0.5, 0.5, -2.0], -0.5), ("average_of_grid", "", &[0.0, 0.3, 0.6], 0.3), ("formula_grid", "formula='clamp(a * 2 + b, 0, 1) - c ^ 2'", &[0.2, 0.1, 0.5], 0.25), ("formula_grid", "formula='sqrt(0 - 1) / 0 + (0 - 2) ^ 0.5'", &[], 0.0), ("integrate_grid", "speed=-100", &[1.0], -1.0)] { is(ty, set, v, 0, y); }
    for (k, y) in [0.25, 0.5, 1.0].into_iter().enumerate() { is("constants_grid", "", &[], k, y); }
    let up = |set: &str| run(&fed("integrate_grid", set, &[1.0]), 0, 1.0); assert!((up("speed=0.5")[23999] - 0.25).abs() < 1e-3); assert!((up("speed=3, edge='wrap'")[23999] + 0.5).abs() < 1e-3); assert!(up("speed=3, edge='wrap'").iter().all(|x| x.abs() <= 1.0));
    // What climbs by 2 every second has a slope of 2.
    let s = format!("{}\ni = m\nw = me.create('slope_grid', 'w', per=1)\nw.connect(i)\no.connect(w)", fed("integrate_grid", "speed=2, limit=9", &[1.0])); let (mut e, g) = grid(&format!("{OUT}{s}")); assert!((hear(&mut e, g, 0.5).last().unwrap() - 2.0).abs() < 0.02);
    let v = run("m = me.create('formula_grid', 'm', formula='sin(time * 440 * 2 * pi)')", 0, 1.0); assert!(tone(&v, 440.0) > 0.99, "{}", tone(&v, 440.0));
}
#[test] fn they_cost_little() {
    let empty = |src: &str| { let (mut e, g) = grid(src); hear(&mut e, g, 0.2); let t = std::time::Instant::now(); hear(&mut e, g, 2.0); t.elapsed().as_secs_f32() / 96000.0 * 1e6 };
    let base = empty(OUT); for d in defs() { let us = empty(&format!("{OUT}m = me.create('{}', 'm')", d.ty)) - base; println!("{} {us:.3} us", d.ty); assert!(us < 5.0, "{}: {us} us", d.ty); }
}
