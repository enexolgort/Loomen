use super::*;
use super::super::super::tests::{hear, grid, keys, loud, tone, OUT};

/// A module on its own with settings by name (menus by number), at 120 beats a minute.
struct Solo { d: Box<dyn Dsp>, def: OpDef, p: Vec<f32>, n: Now, at: usize }
fn solo(ty: &str, set: &[(&str, f32)]) -> Solo {
    let def = defs().into_iter().find(|d| d.ty == ty).unwrap(); let d = (TABLE.iter().find(|k| k.ty == ty).unwrap().make)();
    let p = def.params.iter().map(|q| set.iter().find(|s| s.0 == q.name).map_or(if matches!(q.kind, Kind::Menu(_)) { 0.0 } else { q.default.num() as f32 }, |s| s.1)).collect();
    for (k, _) in set { assert!(def.params.iter().any(|q| q.name == *k), "{ty} has no {k}"); } Solo { d, def, p, n: Now { beats: 0.5, note: Note { pitch: 0.0, gate: 1.0, vel: 1.0 }, ..Now::default() }, at: 0 }
}
impl Solo {
    /// Runs for some seconds. `x` gives the wired inputs at each sample; the answer is the left side of all outputs.
    fn go<const N: usize>(&mut self, sec: f32, x: impl Fn(usize) -> [f32; N]) -> [Vec<f32>; 3] {
        let mut out = [vec![], vec![], vec![]]; for _ in 0..(sec * RATE) as usize { let v = x(self.at); let mut i = [In::default(); INS]; for (i, v) in i.iter_mut().zip(v) { *i = In { on: true, v: [v; 2] }; }
            let mut o = [[0.0; 2]; OUTS]; self.d.tick(&self.n, &self.p, &i, &mut o); for (v, o) in out.iter_mut().zip(o) { assert!(o[0].is_finite() && o[1].is_finite(), "{}", self.def.ty); v.push(o[0]); } self.at += 1; } out
    }
    fn hear(&mut self, sec: f32, x: impl Fn(usize) -> f32) -> Vec<f32> { let [a, ..] = self.go(sec, |k| [x(k)]); a }
    fn set(&mut self, k: &str, v: f32) { let at = self.def.params.iter().position(|q| q.name == k).unwrap(); self.p[at] = v; }
}
fn wave(f: f32) -> impl Fn(usize) -> f32 { move |k| ((k as f64 * f as f64 / RATE as f64).fract() * std::f64::consts::TAU).sin() as f32 }
fn buzz(f: f32) -> impl Fn(usize) -> f32 { move |k| saw((k as f64 * f as f64 / RATE as f64).fract() as f32, f * DT) }
fn hiss(k: usize) -> f32 { hash(k as u32) * 2.0 - 1.0 }
fn most(v: &[f32]) -> f32 { v.iter().fold(0.0, |a, x| a.max(x.abs())) }
/// How many decibels a module adds to one tone.
fn at(ty: &str, set: &[(&str, f32)], f: f32, loudness: f32) -> f32 { let mut s = solo(ty, set); let x = wave(f); s.hear(0.4, |k| x(k) * loudness); decibel(tone(&s.hear(0.5, |k| x(k) * loudness), f) / loudness) }
fn near(a: f32, b: f32, by: f32, what: &str) { assert!((a - b).abs() <= by, "{what}: {a}, not {b}"); }

/// Every setting at both ends, every menu choice, and settings that jump about all the time, with loud and wild input.
#[test] fn nothing_breaks_at_the_extremes() {
    for d in defs() {
        let ends: Vec<Vec<f32>> = d.params.iter().map(|q| match &q.kind { Kind::Float { min, max, .. } => vec![*min as f32, *max as f32], Kind::Menu(m) => (0..m.len()).map(|k| k as f32).collect(), _ => vec![0.0, 1.0] }).collect();
        let mut r = Rand::default(); let mut calm = solo(d.ty, &[]);
        for _ in 0..60 { let mut s = solo(d.ty, &[]); for (p, e) in s.p.iter_mut().zip(&ends) { *p = e[(r.next(5) * e.len() as f32) as usize]; }
            let v = s.go(0.05, |k| [hiss(k) * 2.0, hiss(k / 7), hiss(k + 9)]); let top = v.iter().map(|v| most(v)).fold(0.0, f32::max); assert!(top < 2000.0, "{}: {top} at {:?}", d.ty, s.p); s.go(0.02, |_| []); s.go(0.02, |_| [1e4; 3]); }
        let mut top = 0.0f32; for _ in 0..4000 { for (p, e) in calm.p.iter_mut().zip(&ends) { *p = if e.len() == 2 { e[0] + (e[1] - e[0]) * r.next(6) } else { e[(r.next(6) * e.len() as f32) as usize] }; } top = top.max(calm.go(0.0002, |k| [hiss(k), hiss(k + 5), hiss(k + 9)]).iter().map(|v| most(v)).fold(0.0, f32::max)); } assert!(top < 1100.0, "{}: {top} while moving", d.ty);
        for (p, q) in calm.p.iter_mut().zip(&d.params) { *p = if matches!(q.kind, Kind::Menu(_)) { 0.0 } else { q.default.num() as f32 }; } calm.hear(3.0, |_| 0.0); let v = most(&calm.hear(0.1, |_| 0.0)); assert!(v < 1e-4, "{} is not quiet afterwards: {v}", d.ty);
    }
}
#[test] fn defaults_are_a_fair_size() {
    let x = buzz(130.8); for d in defs() { let mut s = solo(d.ty, &[]); let mut v = s.hear(0.2, |k| x(k) * 0.5); if d.ty != "lowpass_gate_grid" { s.hear(2.0, |k| x(k) * 0.5); v = s.hear(1.0, |k| x(k) * 0.5); } let (l, m, c) = (decibel(loud(&v)) - decibel(0.5 / 3f32.sqrt()), most(&v), v.iter().sum::<f32>() / v.len() as f32);
        println!("{:20} {l:6.1} dB, peak {m:.2}, offset {c:.4}", d.ty); assert!(l > -14.0 && l < 6.0 && m < 1.2, "{}: {l} {m}", d.ty); if d.ty != "lowpass_gate_grid" { assert!(c.abs() < 0.01, "{}: {c}", d.ty); } }
    for k in 0..5 { for ty in ["body_grid", "small_speaker_grid"] { let mut s = solo(ty, &[("kind", k as f32)]); s.hear(0.5, |k| x(k) * 0.5); let v = s.hear(1.0, |k| x(k) * 0.5); let l = decibel(loud(&v)) + 10.8; println!("{ty} {k}: {l:.1} dB, peak {:.2}", most(&v)); assert!(l > -14.0 && l < 4.0 && most(&v) < 1.3, "{ty} {k}: {l}"); } }
}
#[test] fn plucks_get_darker_as_they_fade() {
    let x = buzz(200.0); let gate = |k: usize| (k % 48000 < 2400) as u8 as f32; let mut s = solo("lowpass_gate_grid", &[]); let [v, open, _] = s.go(1.0, |k| [x(k), gate(k)]); let part = |a: f32| &v[(a * RATE) as usize..][..2400];
    let shine = |v: &[f32]| tone(v, 2000.0) / tone(v, 200.0); assert!(shine(part(0.01)) > 4.0 * shine(part(0.2)), "{} {}", shine(part(0.01)), shine(part(0.2))); assert!(loud(part(0.01)) > 0.2 && loud(part(0.9)) < 1e-3, "{} {}", loud(part(0.01)), loud(part(0.9)));
    assert!(open[400] > 0.9 && open[..280].windows(2).all(|w| w[1] >= w[0]) && open[300..].windows(2).all(|w| w[1] <= w[0]));
    // An envelope holds it at a level; a note without wires plucks by itself, harder keys brighter.
    let [_, open, _] = solo("lowpass_gate_grid", &[]).go(1.0, |k| [x(k), 0.0, 0.5]); near(open[47000], 0.5, 1e-3, "level"); let hit = |vel: f32| { let mut s = solo("lowpass_gate_grid", &[]); s.n.note.vel = vel; loud(&s.hear(0.1, &x)) }; assert!(hit(1.0) > 2.0 * hit(0.4) && hit(0.4) > 0.01);
    assert!(loud(&{ let mut s = solo("lowpass_gate_grid", &[("hold", 1.0)]); s.hear(2.0, &x); s.hear(0.1, &x) }) > 0.4, "held open"); let mut s = solo("lowpass_gate_grid", &[("kind", 2.0)]); s.hear(2.5, &x); assert!(loud(&s.hear(0.1, &x)) < 1e-3, "nothing leaks");
}
#[test] fn shapes_glide_into_each_other() {
    let f = |shape: f32, hz: f32| at("morph_filter_grid", &[("shape", shape), ("cutoff", 1000.0), ("reso", 0.0)], hz, 0.1);
    assert!(f(0.0, 100.0) > -0.3 && f(0.0, 8000.0) < -34.0); assert!(f(1.0, 1000.0) > -4.0 && f(1.0, 60.0) < -20.0 && f(1.0, 16000.0) < -20.0); assert!(f(2.0, 100.0) < -38.0 && f(2.0, 10000.0) > -0.3); assert!(f(3.0, 1000.0) < -30.0 && f(3.0, 100.0) > -0.5 && f(3.0, 10000.0) > -0.5);
    near(at("morph_filter_grid", &[("reso", 1.0), ("shape", 0.0), ("cutoff", 1000.0)], 1000.0, 0.1), 10.7, 0.7, "full resonance stays bearable");
    let x = wave(8000.0); let mut s = solo("morph_filter_grid", &[("shape", 0.0)]); let low = loud(&s.go(0.3, |k| [x(k), 0.0, 0.0])[0]); let high = loud(&s.go(0.3, |k| [x(k), 0.0, 0.667])[0]); assert!(high > low * 20.0, "the shape follows its wire: {low} {high}");
}
#[test] fn wah_opens_with_loudness() {
    let x = buzz(110.0); let run = |a: f32| { let mut s = solo("auto_wah_grid", &[]); s.go(0.5, |k| [x(k) * a]); let [v, open, _] = s.go(0.5, |k| [x(k) * a]); (tone(&v, 1760.0) / tone(&v, 110.0), open[9000]) }; let ((a, p), (b, q)) = (run(0.05), run(0.7)); assert!(b > a * 5.0 && q > p + 0.4, "{a} {b} {p} {q}");
    let mut s = solo("auto_wah_grid", &[]); let [_, open, _] = s.go(0.5, |k| [x(k), 0.0]); assert!(most(&open) < 1e-3, "it listens to the side only"); let [_, open, _] = s.go(0.5, |k| [0.0, x(k)]); assert!(most(&open) > 0.7);
}
#[test] fn bands_add_up() {
    for f in [40.0, 150.0, 250.0, 500.0, 1200.0, 2500.0, 5000.0, 12000.0] { let x = wave(f); let mut s = solo("band_split_grid", &[]); s.go(0.3, |k| [x(k)]); let b = s.go(0.5, |k| [x(k)]); let sum: Vec<f32> = (0..b[0].len()).map(|k| b[0][k] + b[1][k] + b[2][k]).collect(); near(decibel(tone(&sum, f)), 0.0, 0.05, &format!("{f} Hz"));
        let l = [0, 1, 2].map(|k| decibel(tone(&b[k], f))); if f == 40.0 { assert!(l[0] > -0.2 && l[1] < -50.0 && l[2] < -60.0, "{l:?}"); } if f == 1200.0 { assert!(l[1] > -0.8 && l[0] < -45.0 && l[2] < -20.0, "{l:?}"); } if f == 12000.0 { assert!(l[2] > -0.2 && l[0] < -60.0 && l[1] < -45.0, "{l:?}"); } }
    let x = wave(1000.0); let mut a = solo("band_split_grid", &[("low", 3000.0), ("high", 300.0)]); let mut b = solo("band_split_grid", &[("low", 300.0), ("high", 3000.0)]); assert_eq!(a.hear(0.1, &x), b.hear(0.1, &x), "borders in the wrong order still work");
}
#[test] fn hiss_sings_the_note() {
    let f = 440.0; let run = |set: &[(&str, f32)]| { let mut s = solo("note_comb_grid", set); s.n.note.pitch = 0.75; s.go(1.0, |k| [hiss(k)]); s.go(2.0, |k| [hiss(k)]) };
    // Hiss is judged by its power around a frequency, over many short pieces.
    let band = |v: &[f32], f: f32| (v.chunks_exact(4800).map(|c| tone(c, f).powi(2)).sum::<f32>()).sqrt(); let [n, ..] = run(&[]); for h in 1..=6 { let (on, off) = (band(&n, f * h as f32), band(&n, f * (h as f32 + 0.5))); assert!(on > off * 15.0, "{h}: {on} {off}"); }
    let [n, ..] = run(&[("partials", 1.0)]); assert!(band(&n, f) > 10.0 * band(&n, f * 2.0) && band(&n, f * 3.0) > 10.0 * band(&n, f * 2.0));
    for (hz, y) in [(440.0, 1.0), (880.0, 1.0), (660.0, 0.0), (4400.0, 1.0)] { let x = wave(hz); let mut s = solo("note_comb_grid", &[]); s.n.note.pitch = 0.75; s.go(1.5, |k| [x(k)]); let [n, r, _] = s.go(0.5, |k| [x(k)]); near(tone(&n, hz), y, 0.1, &format!("{hz}")); near(tone(&r, hz), 1.0 - y, 0.1, &format!("rest at {hz}")); let sum: Vec<f32> = n.iter().zip(&r).map(|(a, b)| a + b).collect(); near(tone(&sum, hz), 1.0, 1e-3, "note and rest are the original"); }
    for pitch in [-4.0, -1.0, 2.0, 5.0] { let mut s = solo("note_comb_grid", &[("ring", 10.0)]); s.n.note.pitch = pitch; s.hear(1.0, hiss); s.hear(12.0, |_| 0.0); let v = most(&s.hear(0.1, |_| 0.0)); assert!(v < 0.01, "a long ring still ends at {pitch}: {v}"); }
}
#[test] fn bodies_have_their_own_voice() {
    for (kind, peak, gap) in [(0.0, 204.0, 150.0), (1.0, 545.0, 340.0), (2.0, 176.0, 130.0), (3.0, 415.0, 310.0)] { let (a, b) = (at("body_grid", &[("kind", kind), ("width", 0.0)], peak, 0.2), at("body_grid", &[("kind", kind), ("width", 0.0)], gap, 0.2)); assert!(a > b + 6.0, "{kind}: {a} {b}"); let c = at("body_grid", &[("kind", kind), ("size", 2.0), ("width", 0.0)], peak * 0.5, 0.2); near(c, a, 1.5, "twice as big is an octave lower"); }
    near(at("body_grid", &[("mix", 0.0)], 300.0, 0.2), 0.0, 0.01, "dry");
}
#[test] fn small_speakers_are_small() {
    let s = |k: f32| [("kind", k), ("drive", -12.0)]; for (k, lo, mid, hi) in [(0.0, 60.0, 1100.0, 12000.0), (1.0, 80.0, 1900.0, 10000.0), (2.0, 20.0, 1000.0, 14000.0), (3.0, 120.0, 1700.0, 14000.0), (4.0, 200.0, 3200.0, 18000.0)] { let y = [lo, mid, hi].map(|f| at("small_speaker_grid", &s(k), f, 0.05)); assert!(y[1] > y[0] + 24.0 && y[1] > y[2] + 24.0, "{k}: {y:?}"); }
    let x = wave(1000.0); let size = |ty: &str, d: f32| { let mut s = solo(ty, &[("drive", d)]); s.hear(0.3, |k| x(k) * 0.5); loud(&s.hear(0.3, |k| x(k) * 0.5)) }; for ty in ["small_speaker_grid", "warm_tape_grid"] { let (a, b) = (size(ty, 0.0), size(ty, 30.0)); near(decibel(b / a), 0.0, 4.5, &format!("{ty} pushed hard is not much louder")); }
    let mut s = solo("small_speaker_grid", &[("static", 0.5)]); assert!(loud(&s.hear(0.3, |_| 0.0)) > 0.005, "static");
}
#[test] fn air_adds_only_overtones() {
    let x = wave(1500.0); for a in [0.02, 0.5] { let mut s = solo("air_grid", &[]); s.go(0.3, |k| [x(k) * a]); let [v, air, _] = s.go(0.5, |k| [x(k) * a]); near(tone(&v, 1500.0) / a, 1.0, 0.15, "the original stays"); assert!(tone(&air, 4500.0) > 0.03 * a && tone(&air, 3000.0) > 0.02 * a, "{} {}", tone(&air, 4500.0) / a, tone(&air, 3000.0) / a); }
    let x = wave(5000.0); let mut s = solo("air_grid", &[("from", 8000.0), ("amount", 1.0)]); s.go(0.3, |k| [x(k)]); let [_, air, _] = s.go(0.5, |k| [x(k)]); for f in [13000.0, 8000.0, 2000.0] { println!("ghost at {f}: {}", tone(&air, f)); assert!(tone(&air, f) < 0.03, "{f}: {}", tone(&air, f)); }
    let y = solo("air_grid", &[("amount", 0.0)]).hear(0.1, &x); assert!((0..y.len()).all(|k| y[k] == x(k)), "none is none");
}
#[test] fn tape_rounds_and_drifts() {
    let x = wave(1000.0); let run = |set: &[(&str, f32)], a: f32| { let mut s = solo("warm_tape_grid", set); s.hear(0.5, |k| x(k) * a); s.hear(1.5, |k| x(k) * a) };
    let still = [("wobble", 0.0)]; let v = run(&still, 0.8); assert!(tone(&v, 3000.0) > 0.01 && tone(&v, 2000.0) < 0.003, "{}", tone(&v, 3000.0)); let v = run(&still, 0.05); assert!(tone(&v, 3000.0) < 0.01 * tone(&v, 1000.0), "soft sounds stay clean");
    // The highest and lowest pitch on the way, from the time between crossings.
    let cents = |w: f32| { let v = run(&[("wobble", w)], 0.3); let up: Vec<f32> = v.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0).map(|(k, w)| k as f32 - w[0] / (w[1] - w[0])).collect(); up.windows(11).map(|w| (1200.0 * (480.0 / (w[10] - w[0])).log2()).abs()).fold(0.0, f32::max) };
    let (a, b, c) = (cents(0.0), cents(0.25), cents(1.0)); println!("drift {a} {b} {c} cents"); assert!(a < 0.3 && b > 2.0 && b < 9.0 && c > 10.0 && c < 40.0, "{a} {b} {c}");
    let s = [("wobble", 0.0), ("drive", -12.0)]; let (lo, mid, hi) = (at("warm_tape_grid", &s, 85.0, 0.05), at("warm_tape_grid", &s, 1000.0, 0.05), at("warm_tape_grid", &s, 11000.0, 0.05)); near(lo - mid, 2.5, 0.6, "bass"); near(hi - mid, -3.0, 0.7, "top");
}
#[test] fn loudness_settles_and_silence_waits() {
    let x = wave(300.0); for a in [0.03, 0.2, 1.0] { let mut s = solo("auto_level_grid", &[]); s.hear(1.5, |k| x(k) * a); near(decibel(loud(&s.hear(0.5, |k| x(k) * a))), -14.0, 0.5, "steady"); }
    let mut s = solo("auto_level_grid", &[]); s.hear(1.5, |k| x(k) * 0.05); let [_, a, _] = s.go(0.01, |k| [x(k) * 0.05]); s.hear(3.0, |k| hiss(k) * 0.001); let [_, b, _] = s.go(0.01, |k| [hiss(k) * 0.001]); near(decibel(b[0] / a[0]), 0.0, 1.5, "hiss is not pulled up"); let v = s.hear(0.1, &x); assert!(most(&v) <= 1.2, "a sudden hit: {}", most(&v));
    let mut s = solo("auto_level_grid", &[("boost", 6.0)]); s.hear(2.0, |k| x(k) * 0.02); near(decibel(loud(&s.hear(0.5, |k| x(k) * 0.02)) / 0.02), 3.0, 0.3, "no more boost than allowed"); s.set("mix", 0.0); near(decibel(loud(&s.hear(0.5, |k| x(k) * 0.02)) / 0.02), -3.0, 0.1, "dry");
}
#[test] fn they_play_in_a_patch() {
    let (mut e, g) = grid(&format!("{OUT}n = me.create('swarm_grid', 'n')\nl = me.create('lowpass_gate_grid', 'l')\nb = me.create('body_grid', 'b', kind='cello')\nt = me.create('warm_tape_grid', 't')\nl.connect(n)\nb.connect(l)\nt.connect(b)\no.connect(t)")); assert!(loud(&hear(&mut e, g, 0.3)) < 1e-4, "no key, no sound"); keys(&mut e, g, "a"); let v = hear(&mut e, g, 0.3); assert!(loud(&v) > 0.02 && most(&v) < 1.5, "{} {}", loud(&v), most(&v)); hear(&mut e, g, 1.5); assert!(loud(&hear(&mut e, g, 0.2)) < 0.01);
}
#[test] fn they_are_cheap() {
    let x = buzz(110.0); for d in defs() { let mut s = solo(d.ty, &[]); let t = std::time::Instant::now(); s.hear(1.0, &x); let c = t.elapsed().as_secs_f32() * 100.0; println!("{:20} {c:.2}% of one core", d.ty); assert!(c < 40.0, "{}: {c}", d.ty); }
}
