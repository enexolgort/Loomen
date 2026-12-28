use super::*;
use super::super::super::tests::{OUT, gates, grid, hear};
use crate::{engine::Engine, graph::NodeId};

/// Plays one module without an engine around it. At 120 beats a minute a sixteenth lasts 6000 samples.
struct Rig { m: Box<dyn Dsp>, p: Vec<f32>, t: u64, bpm: f64, d: OpDef }
impl Rig {
    fn new(ty: &str, set: &[(&str, f32)], text: Option<&str>) -> Rig {
        let d = defs().into_iter().find(|d| d.ty == ty).unwrap(); let mut m = (TABLE.iter().find(|k| k.ty == ty).unwrap().make)();
        let mut p: Vec<f32> = d.params.iter().map(|p| if matches!(p.kind, Kind::Menu(_) | Kind::Str) { 0.0 } else { p.default.num() as f32 }).collect();
        for (k, q) in d.params.iter().enumerate() { if q.kind == Kind::Str { m.text(k, text.unwrap_or(&q.default.text())).unwrap(); } }
        for (n, v) in set { p[d.params.iter().position(|p| p.name == *n).unwrap_or_else(|| panic!("{ty} {n}"))] = *v; } Rig { m, p, t: 0, bpm: 120.0, d }
    }
    /// The three outputs over `n` samples. `f` gives the inputs at each one.
    fn play(&mut self, n: usize, mut f: impl FnMut(u64) -> [Option<f32>; INS]) -> [Vec<f32>; 3] {
        let mut r = [vec![], vec![], vec![]]; for _ in 0..n {
            let i = f(self.t).map(|x| In { on: x.is_some(), v: [x.unwrap_or(0.0); 2] }); let now = Now { beat: self.t as f64 * self.bpm / 60.0 / RATE as f64, beats: 60.0 / self.bpm, seed: 77, ..Default::default() };
            let mut o = [[0.0; 2]; OUTS]; self.m.tick(&now, &self.p, &i, &mut o); for (r, o) in r.iter_mut().zip(o) { assert!(o[0].is_finite() && o[0].abs() < 12.0, "{}: {o:?}", self.d.ty); r.push(o[0]); } self.t += 1;
        } r
    }
    fn free(&mut self, n: usize) -> [Vec<f32>; 3] { self.play(n, |_| [None; INS]) }
}
fn opens(v: &[f32]) -> Vec<usize> { (0..v.len()).filter(|k| v[*k] > 0.5 && (*k == 0 || v[k - 1] <= 0.5)).collect() }
fn semis(v: f32) -> i32 { (v * 12.0).round() as i32 }
/// The notes that a melody plays, in semitones.
fn tune(r: &[Vec<f32>; 3]) -> Vec<i32> { opens(&r[1]).iter().map(|k| semis(r[0][*k])).collect() }
fn clock(t: u64, len: u64) -> Option<f32> { Some((t % len < len / 2) as u8 as f32) }

#[test] fn chords_are_understood() {
    let pcs = |s: Set16| (0..12).filter(|k| s >> k & 1 == 1).collect::<Vec<i32>>();
    for (name, bass, tones) in [("C", 0, vec![0, 4, 7]), ("Am", 9, vec![0, 4, 9]), ("Dm9", 2, vec![0, 2, 4, 5, 9]), ("G13", 7, vec![2, 4, 5, 7, 9, 11]), ("Cmaj7", 0, vec![0, 4, 7, 11]), ("CM7", 0, vec![0, 4, 7, 11]), ("C^", 0, vec![0, 4, 7, 11]), ("F#m7b5", 6, vec![0, 4, 6, 9]), ("Bbmaj7", 10, vec![2, 5, 9, 10]), ("Bdim7", 11, vec![2, 5, 8, 11]), ("Bø", 11, vec![2, 5, 9, 11]),
        ("C/E", 4, vec![0, 4, 7]), ("C6/9", 0, vec![0, 2, 4, 7, 9]), ("G7sus4", 7, vec![0, 2, 5, 7]), ("C7(b9)", 0, vec![0, 1, 4, 7, 10]), ("C-7", 0, vec![0, 3, 7, 10]), ("CmMaj7", 0, vec![0, 3, 7, 11]), ("C+", 0, vec![0, 4, 8]), ("C5", 0, vec![0, 7]), ("Cadd9", 0, vec![0, 2, 4, 7]), ("Dbmaj7#11", 1, vec![0, 1, 5, 7, 8]), ("Cb", 11, vec![3, 6, 11])] {
        let h = chord(name).unwrap(); assert_eq!((h.bass, pcs(h.tones)), (bass, tones), "{name}"); assert_eq!(h.scale & h.tones, h.tones); assert!(h.three.iter().chain(&h.full).all(|k| has(h.tones, *k)), "{name}: {h:?}");
    }
    assert_eq!(chord("Dm9").unwrap().three, [5, 0, 4], "third, seventh and ninth"); assert!(!has(chord("G7b9").unwrap().scale, 9), "the plain ninth would rub");
    for (s, says) in [("", "at least one"), ("H7", "\"H7\" is not a chord"), ("Dm7 | Cfoo", "\"Cfoo\""), ("%", "nothing did"), ("C/", "\"C/\"")] { for ty in ["chord_steps_grid", "walking_bass_grid", "improviser_grid"] { let e = Rig::new(ty, &[], None).m.text(0, s).unwrap_err(); assert!(e.contains(says), "{s}: {e}"); } }
}
type Set16 = u16;
#[test] fn chords_change_on_time_and_move_little() {
    let mut r = Rig::new("chord_steps_grid", &[], Some("Dm9 | G13 Db7 | Cmaj9 | %")); let bar = 96000; let v = r.free(bar * 4); let at = |k: usize| [0, 1, 2].map(|c| semis(v[c][k])); let same = |k: usize, name: &str| { let mut a = at(k).map(|x| x.rem_euclid(12)); let mut b = chord(name).unwrap().three; a.sort(); b.sort(); assert_eq!(a, b, "{name}"); };
    for (k, n) in [(0, "Dm9"), (bar - 2, "Dm9"), (bar + 1, "G13"), (bar * 3 / 2 - 2, "G13"), (bar * 3 / 2 + 1, "Db7"), (bar * 2 + 1, "Cmaj9"), (bar * 4 - 2, "Cmaj9")] { same(k, n); let a = at(k); assert!(a[0] < a[1] && a[1] < a[2], "{a:?}"); }
    let moved: i32 = at(0).iter().zip(at(bar + 1)).map(|(a, b)| (a - b).abs()).sum(); assert!(moved <= 4, "{:?} {:?}", at(0), at(bar + 1));
    // A long song through all keys stays around the centre.
    let all = "C | F7 | Bbmaj7 | Eb7 | Abmaj7 | Db7 | Gbmaj7 | B7 | Emaj7 | A7 | Dmaj7 | G7alt"; let c = Chart::read(all).unwrap(); let mut was = None; for k in 0..120 { let v = voiced(c.v[k % 12].2.three, was); if let Some(w) = was { let m: i32 = v.iter().zip(w).map(|(a, b): (&i32, i32)| (a - b).abs()).sum(); assert!(m <= 10, "{w:?} {v:?}"); } assert!(v.iter().all(|x| x.abs() <= 15) && v[2] - v[0] <= 16, "{v:?}"); was = Some(v); }
    // A clock steps, and a restart returns to the first chord.
    let mut r = Rig::new("chord_steps_grid", &[("root", 1.0)], Some("C | F | G")); let v = r.play(40000, |t| [clock(t, 10000), Some((t == 15000) as u8 as f32), None, None, None, None]); for (k, n) in [(100, 0), (10100, 5), (20100, 0), (30100, 5)] { let a: Vec<i32> = (0..3).map(|c| semis(v[c][k]).rem_euclid(12)).collect(); assert!(a.contains(&n), "{k}: {a:?}"); }
}
#[test] fn the_bass_walks_to_the_roots() {
    let mut r = Rig::new("walking_bass_grid", &[("skips", 0.0)], None); let v = r.free(96000 * 32); let t = tune(&v); assert_eq!(t.len(), 128); let c = Chart::read("Dm9 | G13 | Cmaj9 | A7b9").unwrap(); let mut inside = 0;
    for (k, n) in t.iter().enumerate() { let h = c.v[k / 4 % 4].2; if k % 4 == 0 { assert_eq!(n.rem_euclid(12), h.bass, "bar {}", k / 4); if k > 0 { assert!((n - t[k - 1]).abs() <= 2, "it leads into the chord: {} {n}", t[k - 1]); } } if k % 4 < 3 { inside += has(h.scale, *n) as usize; } assert!((-33..=-10).contains(n), "{n}"); if k > 0 { assert_ne!(*n, t[k - 1]); assert!((n - t[k - 1]).abs() <= 12); } }
    assert_eq!(inside, 96); assert!(t[..16] != t[16..32], "it does not repeat itself"); for (k, o) in opens(&v[1]).iter().enumerate() { assert!(o.abs_diff(k * 24000) <= 1); }
    // Extra notes stay on the last third, also with a clock, whose speed it has to measure.
    let mut r = Rig::new("walking_bass_grid", &[("skips", 1.0)], None); let v = r.play(24000 * 8, |t| [clock(t, 24000), None, None, None, None, None]); let o = opens(&v[1]); assert_eq!(o.len(), 15, "{o:?}"); assert!(o[1..].iter().all(|k| { let k = k % 24000; k < 3 || k.abs_diff(16000) < 3 }), "{o:?}");
}
#[test] fn solos_fit_the_chords() {
    let mut r = Rig::new("improviser_grid", &[("swing", 0.0)], None); let v = r.free(96000 * 64); let c = Chart::read("Dm9 | G13 | Cmaj9 | A7b9").unwrap(); let o = opens(&v[1]); assert!(o.len() > 150 && o.len() < 450, "{}", o.len()); let (mut good, mut beat, mut same) = (0, 0, 0);
    for (j, k) in o.iter().enumerate() { let (n, slot) = (semis(v[0][*k]), (k + 1) / 12000); let h = c.v[slot / 8 % 4].2; assert!((7 - 11..=7 + 11).contains(&n), "{n}"); assert!(has(h.scale, n)); if slot % 2 == 0 { beat += 1; good += has(h.tones, n) as usize; } if j > 0 { same += (semis(v[0][o[j - 1]]) == n) as usize; } }
    assert_eq!(good, beat, "notes on the beat belong to the chord"); assert!(same * 8 < o.len(), "{same} of {} repeat", o.len());
    // An answer has the rhythm of the question for a while.
    let slots = |k: usize| o.iter().map(|x| (x + 1) / 12000).filter(|s| s / 16 == k && s % 16 < 10).map(|s| s % 16).collect::<Vec<_>>(); let alike = (0..31).filter(|k| slots(*k) == slots(k + 1)).count(); assert!(alike >= 6, "{alike}");
    let mut r = Rig::new("improviser_grid", &[("busy", 0.0)], None); assert!(opens(&r.free(96000 * 4)[1]).is_empty()); let mut r = Rig::new("improviser_grid", &[("busy", 1.0), ("swing", 0.5)], None); let o = opens(&r.free(96000)[1]); assert!(o.iter().all(|k| { let k = (k + 1) % 24000; k < 3 || k.abs_diff(16020) < 60 }), "swing: {o:?}");
}
#[test] fn slides_tie_notes_together() {
    let mut r = Rig::new("acid_steps_grid", &[("semis", 0.0), ("slide", 0.05)], Some("0! 5~ 12 - c5 . -3")); let v = r.free(42000); let o = opens(&v[1]); let at: Vec<usize> = o.iter().map(|k| (k + 1) / 6000).collect(); assert_eq!(at, [0, 1, 4, 6]);
    assert!(v[1][6000..14900].iter().all(|x| *x > 0.5), "the gate stays open through the slide"); assert!(v[0][12100] > 5.0 / 12.0 && v[0][12100] < 0.9 && (v[0][16000] - 1.0).abs() < 0.01, "{} {}", v[0][12100], v[0][16000]); assert!(v[2][100] > 0.5 && v[2][6100..].iter().all(|x| *x < 0.5)); assert_eq!(semis(v[0][25000]), 12); assert!(v[1][24000..32900].iter().all(|x| *x > 0.5), "held");
    for (s, says) in [("", "at least one"), ("0 x", "\"x\" is not a step"), ("-~", "only notes"), (&"0 ".repeat(129), "too many")] { let e = Rig::new("acid_steps_grid", &[], None).m.text(0, s).unwrap_err(); assert!(e.contains(says), "{e}"); }
}
#[test] fn the_melody_changes_only_when_told() {
    let run = |set: &[(&str, f32)]| { let mut r = Rig::new("shift_melody_grid", set, None); let v = r.free(48000 * 16); (0..128).map(|k| (semis(v[0][k * 6000 + 200]), v[1][k * 6000 + 200] > 0.5)).collect::<Vec<_>>() };
    let v = run(&[("change", 0.0), ("rests", 0.0)]); assert!((8..128).all(|k| v[k] == v[k - 8]) && v.iter().all(|x| x.1)); assert!(v.iter().all(|x| [0, 3, 5, 7, 10].contains(&x.0.rem_euclid(12)) && (-13..=7).contains(&x.0)), "{v:?}");
    let v = run(&[("rests", 0.0)]); let new = (8..128).filter(|k| v[*k] != v[k - 8]).count(); assert!((1..20).contains(&new), "slowly: {new}"); let v = run(&[("rests", 1.0)]); assert!(v.iter().all(|x| !x.1)); assert_ne!(run(&[("seed", 1.0)]), run(&[("seed", 2.0)]));
}
#[test] fn cells_live_and_never_end() {
    let row = |r: usize| { let mut w = [0u32; 8]; w[r] = 0b111 << 4; w }; let up = live(&row(3), 16); assert_eq!((up[2], up[3], up[4]), (1 << 5, 1 << 5, 1 << 5)); assert_eq!(live(&up, 16), row(3), "three in a row turn round and back");
    for (cols, fill) in [(16.0, 30.0), (3.0, 90.0), (32.0, 5.0), (8.0, 5.0)] { let mut r = Rig::new("life_steps_grid", &[("steps", cols), ("fill", fill)], None); r.bpm = 990.0; let mut some = 0; for _ in 0..12 { let v = r.free(30000); some += (!opens(&v[1]).is_empty()) as usize; assert!(v[0].iter().all(|x| [0, 3, 5, 7, 10].contains(&semis(*x).rem_euclid(12)))); } assert!(some >= 8, "{cols} {fill}: {some}"); }
    let mut r = Rig::new("life_steps_grid", &[], None); let a = r.free(192000); let b = r.play(191990, |t| [None, Some((t == 192000) as u8 as f32), None, None, None, None]); assert_eq!(tune(&a), tune(&b), "a restart plays the same again");
}
#[test] fn slices_come_in_order() {
    let mut r = Rig::new("break_steps_grid", &[("slices", 8.0), ("seconds", 2.0), ("beats", 8.0)], Some("1 8r | 3*4 . - ?")); let v = r.free(36000); let o = opens(&v[1]); let at: Vec<usize> = o.iter().map(|k| k + 1).collect(); for (a, b) in at.iter().zip([1, 6000, 12000, 13500, 15000, 16500, 30000]) { assert!(a.abs_diff(b) <= 2, "{at:?}"); } assert_eq!(at.len(), 7);
    assert_eq!([v[0][100], v[0][6100], v[0][12100]], [0.0, 7.0 / 8.0, 2.0 / 8.0]); assert_eq!([v[2][100], v[2][6100]], [0.5, -0.5], "half the tempo of the file, and backwards"); assert!(v[1][16600..23600].iter().all(|x| *x > 0.5), "the last hit rings on"); assert!(v[1][24010..29990].iter().all(|x| *x < 0.5));
    for (s, says) in [("1 0", "\"0\" is not a slice"), ("2*99", "1 to 16"), ("a", "numbers from 1"), (" ", "at least one")] { let e = Rig::new("break_steps_grid", &[], None).m.text(0, s).unwrap_err(); assert!(e.contains(says), "{e}"); }
}
#[test] fn new_melodies_keep_the_style() {
    let text = "0 3 7 0 5 7 12 0 3 5"; let own: Vec<i32> = text.split(' ').map(|x| x.parse().unwrap()).collect(); let pairs: Vec<(i32, i32)> = (0..10).map(|k| (own[k], own[(k + 1) % 10])).collect();
    let t = tune(&Rig::new("markov_notes_grid", &[("surprise", 0.0)], Some(text)).free(6000 * 200)); assert_eq!(t.len(), 200); assert_eq!(t[0], 0); assert!(t.windows(2).all(|w| pairs.contains(&(w[0], w[1])))); assert!((10..200).any(|k| t[k] != t[k - 10]), "but it is not the same melody");
    let t = tune(&Rig::new("markov_notes_grid", &[("surprise", 0.0), ("memory", 6.0)], Some(text)).free(6000 * 60)); assert!(t.iter().enumerate().all(|(k, x)| *x == own[k % 10]), "a long memory knows it by heart: {t:?}");
    assert!(Rig::new("markov_notes_grid", &[], None).m.text(0, "- . -").unwrap_err().contains("at least one note")); assert_eq!(tune(&Rig::new("markov_notes_grid", &[], Some("4")).free(30000)).len(), 5);
}
#[test] fn hands_strum_and_waver() {
    let gate = |t: u64| [clock(t, 24000), None, None, None, None, None];
    for (order, first) in [(0.0, [0, 1440, 2880]), (1.0, [2880, 1440, 0])] { let v = Rig::new("strum_grid", &[("order", order)], None).play(48000, gate); for c in 0..3 { let o = opens(&v[c]); assert_eq!(o.len(), 2); assert!(o[0].abs_diff(first[c]) <= 2, "{o:?}"); let on = v[c].iter().filter(|x| **x > 0.5).count(); assert!(on.abs_diff(24000) < 4, "{on}"); } }
    let v = Rig::new("strum_grid", &[("order", 2.0)], None).play(48000, gate); assert!(opens(&v[0])[0] < opens(&v[2])[0] && opens(&v[0])[1] > opens(&v[2])[1]); // Even when far too slow, no gate gets lost.
    let v = Rig::new("strum_grid", &[("order", 3.0), ("seconds", 1.0)], None).play(480000, |t| [Some((t < 240000 && t % 6000 < 3000) as u8 as f32), None, None, None, None, None]); for v in &v { assert_eq!(opens(v).len(), 40); }
    let v = Rig::new("humanize_grid", &[], None).play(24000 * 64, gate); let o = opens(&v[0]); assert_eq!(o.len(), 64); let late: Vec<usize> = o.iter().enumerate().map(|(k, x)| x - k * 24000).collect(); assert!(late.iter().all(|x| *x <= 723), "{late:?}"); assert!(late.iter().max().unwrap() - late.iter().min().unwrap() > 200, "{late:?}");
    let l: Vec<f32> = o.iter().map(|k| v[1][*k]).collect(); assert!(l.iter().all(|x| (0.7..=1.0).contains(x)) && l.iter().any(|x| *x < 0.8) && l.iter().any(|x| *x > 0.9), "{l:?}"); assert!(v[2].iter().all(|x| x.abs() <= 6.1 / 1200.0));
    let v = Rig::new("humanize_grid", &[("miss", 0.5)], None).play(24000 * 64, gate); assert!((16..48).contains(&opens(&v[0]).len())); assert!(opens(&Rig::new("humanize_grid", &[("miss", 1.0)], None).play(96000, gate)[0]).is_empty());
}
/// Every setting at both ends, with wild inputs, at slow and fast tempos.
#[test] fn nothing_breaks_at_the_ends() {
    for d in defs() { assert!(d.help.ends_with('.')); for k in 0..d.params.len() * 2 + 2 { for bpm in [10.0, 999.0] {
        let mut r = Rig::new(d.ty, &[], None); r.bpm = bpm; let end = |p: &crate::ops::ParamDef, hi: bool| match &p.kind { Kind::Float { min, max } => if hi { *max } else { *min }, Kind::Int { min, max } => if hi { *max as f32 } else { *min as f32 }, Kind::Toggle => hi as u8 as f32, Kind::Menu(m) => if hi { m.len() as f32 - 1.0 } else { 0.0 }, _ => 0.0 };
        for (j, p) in d.params.iter().enumerate() { if j == k / 2 || k / 2 == d.params.len() { r.p[j] = end(p, k % 2 == 1); } } r.free(12000); r.play(12000, |t| [Some(((t * t) as f32 * 0.01).sin() * 8.0), Some((t % 777 == 0) as u8 as f32), Some((t as f32).sin() * 5.0), None, None, None]);
    } } }
}
/// Ten minutes later every step is still where the tempo puts it.
#[test] fn time_does_not_drift() {
    for (ty, per) in [("walking_bass_grid", 1.0), ("acid_steps_grid", 4.0), ("shift_melody_grid", 4.0), ("break_steps_grid", 4.0), ("markov_notes_grid", 4.0)] {
        let set: &[(&str, f32)] = match ty { "shift_melody_grid" => &[("rests", 0.0)], "walking_bass_grid" => &[("skips", 0.0)], _ => &[] }; let text = match ty { "acid_steps_grid" => Some("0 1 2"), "break_steps_grid" => Some("1 2 3"), "markov_notes_grid" => Some("0 1"), _ => None };
        let mut r = Rig::new(ty, set, text); r.bpm = 137.0; r.t = 48000 * 600; r.free(1); let from = r.t; let v = r.free(48000 * 4); let o = opens(&v[1]); let want: Vec<f64> = (0..).map(|k| k as f64 * 48000.0 * 60.0 / 137.0 / per).skip_while(|x| *x < from as f64).take_while(|x| *x < (from + 48000 * 4) as f64 - 1.0).collect();
        let o = if v[1][0] > 0.5 { &o[1..] } else { &o[..] }; assert_eq!(o.len(), want.len(), "{ty}"); for (a, b) in o.iter().zip(want) { assert!(((*a as u64 + from) as f64 - b).abs() <= 2.0, "{ty}"); }
    }
}
#[test] fn they_play_together_in_a_grid() {
    let one = |src: &str, k: usize| -> (Engine, NodeId) { grid(&format!("{OUT}{src}\no.connect(m, 0, {k})")) };
    let (mut e, g) = one("m = me.create('walking_bass_grid', 'm', skips=0)", 1); assert_eq!(gates(&hear(&mut e, g, 4.0)), 8); let (mut e, g) = one("c = me.create('clock_grid', 'c', rate='1/8')\nm = me.create('acid_steps_grid', 'm', notes='0 3')\nm.connect(c)", 1); assert_eq!(gates(&hear(&mut e, g, 2.0)), 8);
    let (mut e, g) = one("m = me.create('chord_steps_grid', 'm')", 0); hear(&mut e, g, 0.1); e.run(g, "op('m').par.chords = 'Dm9 | Xyz'").unwrap(); let m = e.g.resolve(g, "m").unwrap(); for _ in 0..3 { e.step(1.0 / 60.0); let _ = e.output(m, 0); e.finish(); } let x = format!("{:?}", e.error(m)); assert!(x.contains("is not a chord"), "{x}");
}
