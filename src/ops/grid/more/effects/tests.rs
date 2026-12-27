use super::*;
use super::super::super::tests::*;

/// A module on its own with settings by name (menus by number), at 120 beats a minute.
struct Solo { d: Box<dyn Dsp>, def: OpDef, p: Vec<f32>, n: Now, at: usize }
fn solo(ty: &str, set: &[(&str, f32)]) -> Solo {
    let def = defs().into_iter().find(|d| d.ty == ty).unwrap(); let mut d = (TABLE.iter().find(|k| k.ty == ty).unwrap().make)();
    let p = def.params.iter().enumerate().map(|(k, q)| { if q.kind == Kind::Str { d.text(k, &q.default.text()).unwrap(); } set.iter().find(|s| s.0 == q.name).map_or(if matches!(q.kind, Kind::Menu(_)) { 0.0 } else { q.default.num() as f32 }, |s| s.1) }).collect();
    for (k, _) in set { assert!(def.params.iter().any(|q| q.name == *k), "{ty} has no {k}"); } Solo { d, def, p, n: Now { beats: 0.5, note: Note { pitch: 0.0, gate: 1.0, vel: 1.0 }, ..Now::default() }, at: 0 }
}
impl Solo {
    /// Runs for some seconds. `x` gives the wired inputs at each sample; the answer is the left side of the first two outputs.
    fn go<const N: usize>(&mut self, sec: f32, x: impl Fn(usize) -> [f32; N]) -> [Vec<f32>; 2] {
        let mut out = [vec![], vec![]]; for _ in 0..(sec * RATE) as usize { let v = x(self.at); let mut i = [In::default(); INS]; for (i, v) in i.iter_mut().zip(v) { *i = In { on: true, v: [v; 2] }; }
            self.n.beat = self.at as f64 / 24000.0; let mut o = [[0.0; 2]; OUTS]; self.d.tick(&self.n, &self.p, &i, &mut o); for (v, o) in out.iter_mut().zip(o) { v.push(o[0]); } self.at += 1; } out
    }
    fn hear(&mut self, sec: f32, x: impl Fn(usize) -> f32) -> Vec<f32> { let [a, _] = self.go(sec, |k| [x(k)]); a }
    fn set(&mut self, k: &str, v: f32) { let at = self.def.params.iter().position(|q| q.name == k).unwrap(); self.p[at] = v; }
}
fn wave(f: f32) -> impl Fn(usize) -> f32 { move |k| ((k as f64 * f as f64 / RATE as f64).fract() * std::f64::consts::TAU).sin() as f32 }
fn hiss(k: usize) -> f32 { hash(k as u32) * 2.0 - 1.0 }
fn most(v: &[f32]) -> f32 { v.iter().fold(0.0, |a, x| a.max(x.abs())) }
/// How many decibels a module adds to one tone, played softly.
fn at(ty: &str, set: &[(&str, f32)], f: f32) -> f32 { let mut s = solo(ty, set); let x = wave(f); s.hear(0.3, |k| x(k) * 0.05); decibel(tone(&s.hear(0.5, |k| x(k) * 0.05), f) * 20.0) }
fn near(a: f32, b: f32, by: f32, what: &str) { assert!((a - b).abs() <= by, "{what}: {a}, not {b}"); }

#[test] fn slopes_are_as_steep_as_promised() {
    near(at("onepole_grid", &[], 1000.0), -3.0, 0.1, "one pole at the cutoff"); near(at("onepole_grid", &[], 100.0) - at("onepole_grid", &[], 8000.0), 18.0, 1.5, "one pole"); near(at("onepole_grid", &[("kind", 1.0)], 100.0), -20.0, 0.3, "one pole high");
    for (slope, db) in [(0.0, -24.0), (1.0, -48.0)] { let s = |k| [("slope", slope), ("kind", k)]; near(at("steep_grid", &s(0.0), 1000.0), -3.0, 0.15, "steep"); near(at("steep_grid", &s(0.0), 500.0), 0.0, 0.1, "flat below"); near(at("steep_grid", &s(0.0), 2000.0), db, 1.0, "an octave above"); near(at("steep_grid", &s(1.0), 500.0), db, 1.0, "an octave below"); near(at("steep_grid", &s(1.0), 4000.0), 0.0, 0.1, "flat above"); }
    let s = [("reso", 0.0), ("drive", 1.0)]; near(at("sallen_grid", &s, 50.0), 0.0, 0.3, "sallen"); near(at("sallen_grid", &s, 4000.0) - at("sallen_grid", &s, 8000.0), 12.0, 1.5, "sallen slope"); near(at("sallen_grid", &[("reso", 0.0), ("drive", 1.0), ("kind", 1.0)], 100.0), -40.0, 0.5, "sallen high");
    let s = [("reso", 0.0), ("drive", 1.0)]; assert!(at("diode_grid", &s, 40.0) > 0.0 && at("diode_grid", &s, 7000.0) < -45.0, "{} {}", at("diode_grid", &s, 40.0), at("diode_grid", &s, 7000.0));
    let s = [("reso", 0.0), ("fold", 0.0)]; near(at("fold_filter_grid", &s, 50.0), 0.0, 0.3, "fold filter"); assert!(at("fold_filter_grid", &s, 8000.0) < -36.0);
}
#[test] fn cutoffs_follow_wires_and_notes() {
    for ty in ["diode_grid", "sallen_grid", "onepole_grid", "steep_grid", "fold_filter_grid"] {
        let loudness = |cut: f32, pitch: f32, set: &[(&str, f32)]| { let mut s = solo(ty, set); s.set("cutoff", 300.0); s.n.note.pitch = pitch; let x = wave(900.0); let f = |k: usize| [x(k) * 0.1, cut]; s.go(0.2, f); loud(&s.go(0.3, f)[0]) };
        let calm = |a: (&'static str, f32)| if ty == "onepole_grid" { vec![a] } else { vec![("reso", 0.2), a] }; let low = loudness(0.0, 0.0, &calm(("depth", 3.0))); let up = loudness(1.0, 0.0, &calm(("depth", 3.0))); let key = loudness(0.0, 3.0, &calm(("track", 1.0))); assert!(up > low * 2.0, "{ty}: {low} {up}"); near(key, up, up * 0.02, ty); near(loudness(0.0, 3.0, &calm(("track", 0.0))), low, low * 0.02, ty);
    }
}
#[test] fn acid_filters_sing_and_stay_calm() {
    let mut s = solo("diode_grid", &[("cutoff", 1000.0), ("reso", 1.1)]); s.hear(0.5, |k| hiss(k) * 0.02); let v = s.hear(1.0, |_| 0.0); let best = (800..1200).step_by(4).max_by(|a, b| tone(&v, *a as f32).total_cmp(&tone(&v, *b as f32))).unwrap() as f32; near(best, 1000.0, 60.0, "the whistle"); assert!(tone(&v, best) > 0.02 && most(&v) < 1.5, "{}", tone(&v, best));
    let mut s = solo("sallen_grid", &[("reso", 1.0)]); s.hear(0.5, |k| hiss(k) * 0.02); let v = s.hear(0.5, |_| 0.0); assert!(loud(&v) > 0.1 && most(&v) < 1.5, "{}", loud(&v));
    // More resonance leaves the bass where it was.
    near(at("diode_grid", &[("reso", 0.9), ("drive", 1.0)], 40.0), at("diode_grid", &[("reso", 0.0), ("drive", 1.0)], 40.0), 7.0, "bass");
}
#[test] fn filters_are_silent_without_a_sound() { for d in defs().iter().filter(|d| d.group == "Filters") { let mut s = solo(d.ty, &[]); s.hear(0.5, hiss); s.hear(3.0, |_| 0.0); let v = s.hear(0.1, |_| 0.0); assert!(most(&v) < 1e-4, "{}: {}", d.ty, most(&v)); } }
#[test] fn folding_makes_the_filter_growl() { let part = |fold: f32| { let mut s = solo("fold_filter_grid", &[("fold", fold), ("reso", 0.9)]); let x = wave(200.0); s.hear(0.2, &x); let v = s.hear(0.5, &x); (loud(&v).powi(2) * 2.0 - tone(&v, 200.0).powi(2)).max(0.0).sqrt() }; let (a, b) = (part(0.0), part(1.0)); assert!(b > a * 2.0 && b > 0.1, "{a} {b}"); }
#[test] fn vowels_have_their_own_peaks() {
    for (v, low, high, gap) in [(0.0, 740.0, 1150.0, 2000.0), (2.0, 280.0, 2250.0, 900.0), (4.0, 310.0, 700.0, 1400.0)] { let s = [("vowel", v), ("sharp", 0.8)]; let (a, b, c) = (at("vowel_grid", &s, low), at("vowel_grid", &s, high), at("vowel_grid", &s, gap)); assert!(a > c + 8.0 && b > c + 4.0, "{v}: {a} {b} {c}"); }
    assert!(at("vowel_grid", &[("size", 1.0), ("sharp", 1.0)], 1480.0) > at("vowel_grid", &[("sharp", 1.0)], 1480.0) + 6.0);
}
#[test] fn resonators_ring_in_tune() {
    let mut s = solo("resonators_grid", &[("ring", 1.0), ("soft", 0.0)]); s.n.note.pitch = 9.0 / 12.0; s.hear(0.02, |k| hiss(k)); let v = s.hear(1.0, |_| 0.0); for n in [0.0, 4.0, 7.0, 12.0] { let f = 440.0 * (n / 12.0f32).exp2(); assert!(tone(&v, f) > 8.0 * tone(&v, f * 1.06), "{n}"); }
    let mut s = solo("resonators_grid", &[("ring", 1.0)]); let x = wave(261.63); s.hear(1.5, &x); let a = loud(&s.hear(0.1, &x)); s.hear(0.4, |_| 0.0); near(decibel(loud(&s.hear(0.2, |_| 0.0)) / a), -29.0, 2.0, "60 dB in a second");
    assert!(at("resonators_grid", &[("tuning", 5.0)], 261.63 * 3.0) > at("resonators_grid", &[("tuning", 0.0)], 261.63 * 3.0) + 10.0, "a series has the third harmonic");
}
#[test] fn equalizers_hit_their_numbers() {
    for db in [-12.0, 9.0] { let s = |k| [("kind", k), ("gain", db)]; for (k, lo, mid, hi) in [(0.0, 0.0, db, 0.0), (1.0, db, db * 0.5, 0.0), (2.0, 0.0, db * 0.5, db)] { near(at("peak_eq_grid", &s(k), 30.0), lo, 0.4, "low"); near(at("peak_eq_grid", &s(k), 1000.0), mid, 0.2, "centre"); near(at("peak_eq_grid", &s(k), 18000.0), hi, 0.4, "high"); } }
    let s = [("tilt", 6.0)]; near(at("tilt_grid", &s, 20.0), -6.0, 0.2, "tilt low"); near(at("tilt_grid", &s, 800.0), 0.0, 0.1, "tilt centre"); near(at("tilt_grid", &s, 18000.0), 6.0, 0.2, "tilt high");
    let x = wave(200.0); let v = { let mut s = solo("dc_block_grid", &[]); s.hear(1.0, |k| x(k) * 0.3 + 0.5); s.hear(0.5, |k| x(k) * 0.3 + 0.5) }; assert!((v.iter().sum::<f32>() / v.len() as f32).abs() < 1e-3); near(tone(&v, 200.0), 0.3, 0.003, "the sound stays");
    for f in [100.0, 800.0, 5000.0] { near(at("allpass_grid", &[("stages", 5.0)], f), 0.0, 0.1, "all pass"); } assert!(at("allpass_grid", &[("mix", 0.5)], 800.0) < -30.0, "a notch where it turns halfway");
}
#[test] fn shapers_add_the_right_overtones() {
    let x = wave(500.0); let hear = |ty: &str, set: &[(&str, f32)]| { let mut s = solo(ty, set); s.hear(0.5, &x); s.hear(0.5, &x) };
    for h in 2..=8 { let name = format!("h{h}"); let mut set = vec![(name.as_str(), 1.0), ("level", 1.0)]; set.extend(["h1", "h2", "h3"].into_iter().filter(|q| *q != name).map(|q| (q, 0.0))); let v = hear("chebyshev_grid", &set); for k in 1..=9 { near(tone(&v, 500.0 * k as f32), (k == h) as u8 as f32, 0.02, &format!("overtone {k} of {h}")); } }
    let v = hear("rectify_grid", &[]); near(tone(&v, 1000.0), 4.0 / (3.0 * PI), 0.01, "full wave"); assert!(tone(&v, 500.0) < 0.005 && v.iter().sum::<f32>().abs() / (v.len() as f32) < 0.01); near(tone(&hear("rectify_grid", &[("kind", 1.0)]), 500.0), 0.5, 0.01, "half wave"); near(tone(&hear("rectify_grid", &[("blend", 0.0)]), 500.0), 1.0, 0.01, "no blend");
    let (even, odd) = (tone(&hear("fold_grid", &[]), 1000.0), tone(&hear("fold_grid", &[]), 1500.0)); assert!(even < 0.005 && odd > 0.1, "{even} {odd}"); let v = hear("fold_grid", &[("symmetry", 0.5)]); let even = tone(&v, 1000.0) + tone(&v, 2000.0); assert!(even > 0.1, "lopsided folds bring even overtones: {even}");
    assert!(tone(&hear("tube_grid", &[("bias", 0.6)]), 1000.0) > 0.05 && most(&hear("tube_grid", &[("drive", 20.0)])) < 2.5); near(at("tube_grid", &[("drive", 1.0), ("level", 1.0), ("bias", 0.0)], 500.0), 0.0, 0.2, "clean when quiet");
}
#[test] fn oversampling_keeps_the_ghosts_away() {
    // Overtones of 5 kHz fold back to 3 kHz (9 of them) and 7 kHz (11) without care.
    let x = wave(5000.0); for (ty, set, least) in [("fold_grid", &[("amount", 3.0)][..], 0.01), ("fuzz_grid", &[("gate", 0.0), ("tone", 1.0)][..], 0.02), ("chebyshev_grid", &[("h8", 1.0)][..], 0.003), ("tube_grid", &[][..], 0.003), ("rectify_grid", &[][..], 0.02)] { let mut s = solo(ty, set); s.hear(0.2, &x); let v = s.hear(0.5, &x); for f in [3000.0, 7000.0, 8000.0, 2000.0] { assert!(tone(&v, f) < least, "{ty} {f}: {}", tone(&v, f)); } }
}
#[test] fn fuzz_chokes() { let x = wave(300.0); let mut s = solo("fuzz_grid", &[("gate", 0.5)]); s.hear(0.2, &x); assert!(loud(&s.hear(0.2, &x)) > 0.2); s.hear(0.3, |k| x(k) * 0.05); let v = loud(&s.hear(0.2, |k| x(k) * 0.05)); assert!(v < 1e-3, "{v}"); let mut s = solo("fuzz_grid", &[("gate", 0.0)]); s.hear(0.2, |k| x(k) * 0.05); assert!(loud(&s.hear(0.2, |k| x(k) * 0.05)) > 0.1); }
#[test] fn numbers_and_curves() {
    // A steady value shows the exact result once the filters around the shaper have settled.
    let still = |ty: &str, set: &[(&str, f32)], x: f32| { let mut s = solo(ty, set); *s.hear(0.05, |_| x).last().unwrap() }; let of = |k: i32| k as f32 / 255.0;
    for (kind, r) in [(0.0, 200 & 180), (1.0, 200 ^ 180), (2.0, 200 | 180)] { let s = [("kind", kind), ("level", 1.0)]; near(still("bitwise_grid", &s, of(200)), of(r), 1e-3, "bits"); near(still("bitwise_grid", &s, -of(200)), -of(r), 1e-3, "bits below zero"); near(still("bitwise_grid", &s, 0.0), 0.0, 1e-6, "silence"); }
    let s = [("levels", 4.0), ("soft", 0.0)]; for (x, y) in [(0.3, 0.25), (0.4, 0.5), (-0.9, -1.0), (0.05, 0.0)] { near(still("slice_grid", &s, x), y, 2e-3, "stairs"); } near(still("slice_grid", &[("soft", 1.0)], 0.37), 0.37, 2e-3, "round stairs are a slope");
    for (x, y) in [(-1.0, -1.0), (-0.4, -0.9), (-0.2, -0.45), (0.2, 0.3), (0.7, 0.8), (3.0, 1.0)] { near(still("transfer_grid", &[("level", 1.0)], x), y, 6e-3, "curve"); }
    assert!(curve("0:0").is_err() && curve("0:0 1;1").is_err() && curve("0:0 1:x").is_err() && curve("1:1 1:0 0:0").unwrap().iter().all(|x| x.is_finite()));
    let (mut e, g) = grid(&format!("{OUT}v = me.create('value_grid', 'v', value=0.5)\nt = me.create('transfer_grid', 't', points='0:0 1:0.4', level=1)\nt.connect(v)\no.connect(t)")); near(*hear(&mut e, g, 0.2).last().unwrap(), 0.2, 1e-3, "from the grid"); e.run(g, "op('t').par.points = 'nonsense'").unwrap(); let t = e.g.resolve(g, "t").unwrap(); e.step(1.0 / 60.0); e.output(t, 0); e.finish(); e.step(1.0 / 60.0); e.output(t, 0); assert!(e.error(t).is_some());
}
#[test] fn frequencies_move() {
    let x = wave(1000.0); let mut s = solo("freq_shift_grid", &[("hertz", 130.0)]); s.go(0.2, |k| [x(k)]); let [up, down] = s.go(0.5, |k| [x(k)]); near(tone(&up, 1130.0), 1.0, 0.02, "up"); near(tone(&down, 870.0), 1.0, 0.02, "down"); assert!(tone(&up, 870.0) < 0.01 && tone(&down, 1130.0) < 0.01 && tone(&up, 1000.0) < 0.01);
    let mut s = solo("ring_mod_grid", &[("hertz", 300.0)]); let v = s.hear(0.5, &x); near(tone(&v, 700.0), 0.5, 0.01, "below"); near(tone(&v, 1300.0), 0.5, 0.01, "above"); assert!(tone(&v, 1000.0) < 0.01); let c = wave(200.0); let v = &s.go(0.5, |k| [x(k), c(k)])[0]; near(tone(v, 1200.0), 0.5, 0.01, "own carrier");
    let x = wave(440.0); for (semis, f) in [(12.0, 880.0), (-12.0, 220.0), (0.0, 440.0)] { let mut s = solo("pitch_shift_grid", &[("semis", semis), ("grain", 50.0)]); s.hear(0.3, &x); let v = s.hear(1.0, &x); assert!(tone(&v, f) > 0.75, "{semis}: {}", tone(&v, f)); }
}
#[test] fn phasers_and_flangers_cut_notches() {
    let still = [("speed", 0.0), ("feedback", 0.0), ("width", 0.0)]; let mut s = still.to_vec(); s.push(("centre", 1.0)); for (f, y) in [(500.0, -40.0), (1500.0, -40.0)] { assert!(at("flanger_grid", &s, f) < y, "{f}: {}", at("flanger_grid", &s, f)); } near(at("flanger_grid", &s, 1000.0), 0.0, 0.2, "flanger peak");
    // Four stages give a notch where each turns by an eighth: at tan(22.5 degrees) times the centre.
    let mut s = still.to_vec(); s.extend([("centre", 1000.0), ("stages", 4.0)]); assert!(at("phaser_grid", &s, 414.2) < -30.0, "{}", at("phaser_grid", &s, 414.2)); near(at("phaser_grid", &s, 1000.0), 0.0, 0.2, "phaser peak"); s[4].1 = 12.0; let deep = (100..1000).step_by(20).filter(|f| at("phaser_grid", &s, *f as f32) < -12.0).count(); assert!(deep >= 3, "{deep}");
    let x = wave(700.0); let mut s = solo("phaser_grid", &[("speed", 2.0), ("stages", 8.0)]); let v = s.hear(1.0, &x); let l: Vec<f32> = v[4800..].chunks(2400).map(loud).collect(); assert!(l.iter().cloned().fold(0.0, f32::max) > 2.0 * l.iter().cloned().fold(9.0, f32::min), "it moves");
}
#[test] fn loudness_is_kept_in_check() {
    let x = wave(1000.0); let level = |ty: &str, set: &[(&str, f32)], db: f32| { let mut s = solo(ty, set); s.hear(1.0, |k| x(k) * gain(db)); decibel(tone(&s.hear(0.5, |k| x(k) * gain(db)), 1000.0)) };
    let s = [("level", -20.0), ("makeup", 0.0), ("knee", 0.0)]; near(level("compressor_grid", &s, 0.0), -15.0, 0.7, "20 over becomes 5 over"); near(level("compressor_grid", &s, -30.0), -30.0, 0.1, "quiet stays"); near(level("compressor_grid", &[("level", 0.0), ("makeup", 6.0), ("knee", 0.0)], -20.0), -14.0, 0.1, "makeup");
    let mut s = solo("compressor_grid", &[("level", -30.0), ("ratio", 30.0)]); let duck = |s: &mut Solo, side: f32| { s.go(1.0, |k| [x(k) * 0.3, side]); loud(&s.go(0.2, |k| [x(k) * 0.3, side])[0]) }; let (a, b) = (duck(&mut s, 0.0), duck(&mut s, 1.0)); assert!(b < a * 0.1, "{a} {b}");
    let mut s = solo("limiter_grid", &[("ceiling", -6.0), ("gain", 20.0)]); let v = s.hear(1.0, |k| if k % 9000 < 4000 { x(k) } else { hiss(k) * 0.04 }); assert!(most(&v) <= gain(-6.0) * 1.00001 && most(&v) > 0.45, "{}", most(&v)); near(level("limiter_grid", &[("gain", 0.0)], -12.0), -12.0, 0.05, "quiet passes");
    // It turns down before the peak comes, so nothing is flattened: a limited sine stays a sine.
    let mut s = solo("limiter_grid", &[("ceiling", -6.0), ("gain", 6.0)]); s.hear(0.5, &x); let v = s.hear(0.5, &x); assert!(tone(&v, 3000.0) < 0.01, "{}", tone(&v, 3000.0));
    assert!(level("gate_fx_grid", &[("level", -30.0)], -40.0) < -100.0); near(level("gate_fx_grid", &[("level", -30.0)], -20.0), -20.0, 0.1, "open"); near(level("gate_fx_grid", &[("level", -30.0), ("floor", -20.0)], -40.0), -60.0, 0.3, "floor");
}
/// Places where a click comes back, in samples, and how loud it is there.
fn echoes(s: &mut Solo, sec: f32, least: f32) -> Vec<(usize, f32)> { let v = s.hear(sec, |k| (k == 0) as u8 as f32); let mut out: Vec<(usize, f32)> = vec![]; for (k, x) in v.iter().enumerate().filter(|v| v.1.abs() > least) { match out.last_mut() { Some(l) if k - l.0 < 200 => if x.abs() > l.1 { *l = (k, x.abs()); }, _ => out.push((k, x.abs())) } } out }
#[test] fn echoes_come_in_time() {
    let mut s = solo("tape_echo_grid", &[("sync", 6.0), ("wow", 0.0), ("mix", 1.0), ("dark", 0.0)]); let v = echoes(&mut s, 1.1, 0.02); assert!(v.len() >= 3, "{v:?}"); for (k, e) in v.iter().take(3).enumerate() { near(e.0 as f32, 12000.0 * (k + 1) as f32, 6.0 * (k + 1) as f32, "tape"); } assert!(v[1].1 < v[0].1 * 0.6);
    let mut s = solo("multi_tap_grid", &[("feedback", 0.0), ("mix", 1.0), ("pan1", 0.0), ("pan2", 0.0), ("pan3", 0.0), ("pan4", 1.0)]); let v = echoes(&mut s, 2.0, 0.05); assert_eq!(v.len(), 3, "the fourth is on the right: {v:?}"); for (e, (t, l)) in v.iter().zip([(3.0, 0.8), (6.0, 0.6), (8.0, 0.5)]) { near(e.0 as f32, t * 6000.0, 2.0, "tap"); near(e.1, l, 0.06, "tap level"); }
    let high = |dark: f32| { let mut s = solo("tape_echo_grid", &[("dark", dark), ("mix", 1.0), ("feedback", 0.0)]); let x = wave(5000.0); s.hear(0.6, &x); loud(&s.hear(0.3, &x)) }; assert!(high(1.0) < high(0.0) * 0.2);
    let mut s = solo("tape_echo_grid", &[("feedback", 1.1), ("seconds", 0.1)]); s.hear(20.0, |k| if k < 48000 { hiss(k) } else { 0.0 }); let v = s.hear(1.0, |_| 0.0); assert!(loud(&v) > 0.01 && most(&v) < 3.0, "it goes on but does not grow: {}", most(&v));
}
#[test] fn rooms_ring_as_long_as_they_should() {
    for ty in ["plate_grid", "shimmer_grid"] { let fall = |sec: f32| { let mut s = solo(ty, &[("seconds", sec), ("soft", 0.0), ("mix", 1.0)]); if ty == "shimmer_grid" { s.set("shimmer", 0.0); } s.hear(0.5, hiss); s.hear(0.2, |_| 0.0); let a = loud(&s.hear(0.2, |_| 0.0)); s.hear(0.8, |_| 0.0); decibel(loud(&s.hear(0.2, |_| 0.0)) / a) }; near(fall(2.0), -30.0, 6.0, ty); near(fall(6.0), -10.0, 3.0, ty); }
    let v = solo("plate_grid", &[("mix", 1.0), ("before", 0.0)]).hear(0.6, |k| (k == 0) as u8 as f32); let busy = v[14400..].iter().filter(|x| x.abs() > 1e-5).count(); assert!(busy > 10000, "dense: {busy}");
    let x = wave(440.0); let up = |amount: f32| { let mut s = solo("shimmer_grid", &[("shimmer", amount), ("mix", 1.0)]); s.hear(2.0, |k| x(k) * 0.3); let v = s.hear(1.0, |k| x(k) * 0.3); (860..900).step_by(1).map(|f| tone(&v, f as f32)).fold(0.0, f32::max) }; let (a, b) = (up(0.0), up(1.0)); assert!(b > 0.02 && b > a * 10.0, "an octave up: {a} {b}");
    let mut s = solo("shimmer_grid", &[("shimmer", 1.0), ("seconds", 20.0), ("soft", 0.0), ("mix", 1.0)]); let v = s.hear(30.0, hiss); assert!(most(&v) < 6.0, "{}", most(&v)); let mut s = solo("plate_grid", &[("seconds", 20.0), ("soft", 0.0), ("mix", 1.0)]); let v = s.hear(20.0, hiss); assert!(most(&v) < 8.0, "{}", most(&v));
}
#[test] fn stutters_repeat_the_past() {
    let mut s = solo("stutter_grid", &[("edge", 0.1)]); let v = &s.go(1.0, |k| [hiss(k), (k >= 24000) as u8 as f32])[0]; let from = 24000 + 200; for k in from..from + 5000 { assert!((v[k] - hiss(k - 6000)).abs() < 1e-3 && (v[k + 6000] - v[k]).abs() < 1e-3 && (v[k + 12000] - v[k]).abs() < 1e-3, "{k}"); } assert!((v[20000] - hiss(20000)).abs() < 1e-6);
    let v = s.go(0.1, |k| [hiss(k), 0.0])[0].clone(); assert!((v[4000] - hiss(52000)).abs() < 1e-6, "and lets go"); let v = solo("stutter_grid", &[("edge", 0.1)]).hear(2.0, hiss); assert!((v[50000] - hiss(50000)).abs() < 1e-6 && (v[80000] - hiss(80000 - 12000)).abs() < 1e-3, "by itself on the last beat");
}
/// Everything at its lowest and highest setting, fed with far too much.
#[test] fn nothing_blows_up() {
    for d in defs() { for end in 0..4 { let ends: Vec<(String, f32)> = d.params.iter().enumerate().filter_map(|(k, q)| { let hi = match end { 0 => false, 1 => true, _ => (k + end) % 2 == 0 }; Some((q.name.clone(), match &q.kind { Kind::Float { min, max } => if hi { *max } else { *min }, Kind::Int { min, max } => if hi { *max as f32 } else { *min as f32 }, Kind::Menu(m) => if hi { m.len() as f32 - 1.0 } else { 0.0 }, Kind::Toggle => hi as u8 as f32, _ => return None })) }).collect();
        let ends: Vec<(&str, f32)> = ends.iter().map(|e| (e.0.as_str(), e.1)).collect(); let mut s = solo(d.ty, &ends); for note in [-5.0, 5.0] { s.n.note.pitch = note; let v = s.go(0.4, |k| [hiss(k) * 3.0, hiss(k / 500), hiss(k / 700)]); assert!(v.iter().flatten().all(|x| x.is_finite() && x.abs() < 5000.0), "{} {end}: {}", d.ty, most(&v[0])); } } }
}
#[test] fn costs() {
    for d in defs() { let mut s = solo(d.ty, &[]); s.hear(0.2, hiss); let t = std::time::Instant::now(); s.hear(0.5, hiss); let a = t.elapsed().as_nanos() / 24000; s.hear(3.0, |_| 0.0); let t = std::time::Instant::now(); s.hear(0.5, |_| 0.0); let b = t.elapsed().as_nanos() / 24000; println!("{:18} {a} ns, silent {b} ns", d.ty); assert!(a < 5000 && b < 5000, "{} is slow", d.ty); }
}
