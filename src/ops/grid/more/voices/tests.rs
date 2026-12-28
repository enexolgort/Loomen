use super::super::super::tests::{loud, tone};
use super::*;

/// One module played directly, without a graphics card: settings by name, and wires by number.
struct Rig { d: Box<dyn Dsp>, p: Vec<f32>, i: [In; INS], n: Now }
fn rig(ty: &str, set: &[(&str, f32)]) -> Rig {
    let d = defs().into_iter().find(|d| d.ty == ty).unwrap(); let mut p: Vec<f32> = d.params.iter().map(|p| match &p.kind { Kind::Menu(_) => 0.0, _ => p.default.num() as f32 }).collect();
    for (k, v) in set { p[d.params.iter().position(|q| q.name == *k).unwrap_or_else(|| panic!("{ty} has no {k}"))] = *v; } Rig { d: (kind(ty).make)(), p, i: Default::default(), n: Now { note: Note { pitch: 0.0, gate: 0.0, vel: 0.8 }, beats: 0.5, seed: 5, ..Default::default() } }
}
impl Rig {
    fn at(mut self, semis: f32) -> Self { self.n.note.pitch = semis / 12.0; self } fn vel(mut self, v: f32) -> Self { self.n.note.vel = v; self } fn wire(mut self, k: usize, v: f32) -> Self { self.i[k] = In { on: true, v: [v; 2] }; self }
    fn both(&mut self, gate: bool, sec: f32) -> [Vec<f32>; 2] { self.n.note.gate = gate as u8 as f32; let mut v = [vec![], vec![]]; for _ in 0..(sec * RATE) as usize { let mut o = [[0.0; 2]; OUTS]; self.d.tick(&self.n, &self.p, &self.i, &mut o); v[0].push(o[0][0]); v[1].push(o[0][1]); } v }
    fn hear(&mut self, gate: bool, sec: f32) -> Vec<f32> { let [a, _] = self.both(gate, sec); a }
}
fn c(semis: f32) -> f32 { hz(semis / 12.0) }
fn peak(v: &[f32]) -> f32 { v.iter().fold(0.0, |a, x| x.abs().max(a)) }
fn jump(v: &[f32]) -> f32 { v.windows(2).fold(0.0, |a, w| (w[1] - w[0]).abs().max(a)) }
fn cents_off(v: &[f32], at: f32) -> f32 { (-60..=60).map(|k| k as f32).max_by(|a, b| tone(v, at * (a / 1200.0).exp2()).total_cmp(&tone(v, at * (b / 1200.0).exp2()))).unwrap() }
/// How bright a sound is: the size of its steps against its size, as a frequency.
fn bright(v: &[f32]) -> f32 { loud(&v.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>()) / loud(v).max(1e-9) * RATE / TAU }
const GATED: [&str; 8] = ["electric_piano_grid", "bowed_grid", "reed_grid", "brass_grid", "gong_grid", "singing_bowl_grid", "choir_grid", "soft_pad_grid"];
/// Settings that take away what makes a player human, so that the pitch can be measured.
fn plain(ty: &str) -> Vec<(&'static str, f32)> { match ty { "bowed_grid" | "reed_grid" => vec![("vibrato", 0.0), (if ty == "reed_grid" { "air" } else { "noise" }, 0.0)], "brass_grid" => vec![("vibrato", 0.0), ("air", 0.0)], "singing_bowl_grid" => vec![("beat", 0.0)], "choir_grid" => vec![("singers", 1.0), ("loose", 0.0), ("air", 0.0)], "soft_pad_grid" => vec![("detune", 0.0), ("sub", 0.0)], _ => vec![] } }

#[test] fn instruments_are_in_tune_from_low_to_high() {
    for ty in GATED { for semis in [-24.0, -12.0, 0.0, 12.0, 24.0, 36.0] {
        let mut r = rig(ty, &plain(ty)).at(semis); r.hear(true, 0.6); let v = r.hear(true, 1.0); let off = cents_off(&v, c(semis)); let own = tone(&v, c(semis)); println!("{ty} {semis}: {off} cents, {own:.3}, peak {:.2}", peak(&v)); assert!(off.abs() <= if ty == "choir_grid" { 12.0 } else { 3.0 }, "{ty} at {semis}: {off} cents"); assert!(own > 0.01, "{ty} at {semis}: {own}");
    } }
    let mut r = rig("pulsar_grid", &[("width", 0.0)]).at(9.0); let v = r.hear(true, 1.0); assert!(cents_off(&v, 440.0).abs() < 2.0 && tone(&v, 440.0) > 0.1);
}
#[test] fn nothing_folds_back() {
    // Two octaves above the played keys, between the overtones. Gongs and bowls have tones there by nature.
    for ty in ["electric_piano_grid", "bowed_grid", "reed_grid", "brass_grid", "choir_grid", "soft_pad_grid", "pulsar_grid"] { for semis in [24.0, 36.0] { let mut set = plain(ty); set.push(if ty == "electric_piano_grid" { ("bell", 0.0) } else if ty == "pulsar_grid" { ("color", 5000.0) } else { ("bright", 1.0) }); if ty == "electric_piano_grid" { set.push(("touch", 1.0)); }
        let mut r = rig(ty, &set).at(semis).vel(1.0); r.hear(true, 0.8); let v = r.hear(true, 0.5); let f = c(semis); let own = tone(&v, f).max(0.05); for h in [0.37, 1.31, 1.73, 2.23, 3.69, 4.41, 5.27] { let x = tone(&v, f * h); assert!(x < own * 0.012, "{ty} at {semis}: {x} against {own} at {h}"); } } }
}
#[test] fn defaults_are_pleasant() {
    for d in defs() { let mut r = rig(d.ty, &[]); let [a, b] = r.both(true, 3.0); for v in [&a, &b] { let (p, l) = (peak(v), loud(v)); println!("{}: peak {p:.2} loud {l:.3} jump {:.3} bright {:.0} Hz", d.ty, jump(v), bright(v)); assert!(p < 1.05 && p > 0.15 && l > 0.02, "{}: peak {p}, loudness {l}", d.ty); assert!(v.iter().sum::<f32>().abs() / (v.len() as f32) < 0.01, "{} leans", d.ty); assert!(bright(v) < 1800.0, "{} is harsh: {}", d.ty, bright(v)); } }
}
#[test] fn notes_start_and_stop_without_a_click() {
    for ty in GATED { for semis in [-12.0, 0.0] { let mut r = rig(ty, &[]).at(semis); assert!(peak(&r.hear(false, 0.1)) == 0.0, "{ty} sounds without a key");
        // Playing the note again and again, also while it still sounds, makes no step larger than the held note has.
        let mut all = vec![]; for gate in [true, false, true, false, true] { all.extend(r.hear(gate, if gate { 0.113 } else { 0.017 })); } all.extend(r.hear(true, 0.5)); let first = jump(&all[..96]); let most = jump(&all); assert!(first < 0.05 && most < 0.17, "{ty} at {semis}: {first} {most}");
        if !matches!(ty, "gong_grid" | "singing_bowl_grid") { r.hear(false, 5.0); assert!(peak(&r.hear(false, 0.1)) < 1e-3, "{ty} keeps sounding"); } } }
}
#[test] fn every_extreme_is_safe() {
    for d in defs() { let ends = |k: usize| match &d.params[k].kind { Kind::Float { min, max } => [*min, *max], Kind::Int { min, max } => [*min as f32, *max as f32], Kind::Menu(o) => [0.0, o.len() as f32 - 1.0], _ => [0.0, 1.0] };
        let mut sets: Vec<Vec<f32>> = vec![]; let base = rig(d.ty, &[]).p; for k in 0..base.len() { for e in ends(k) { let mut p = base.clone(); p[k] = e; sets.push(p); } } for e in 0..2 { sets.push((0..base.len()).map(|k| ends(k)[e]).collect()); }
        for (q, p) in sets.iter().enumerate() { for semis in [-60.0, 0.0, 72.0] { for wire in [None, Some(-5.0), Some(5.0)] { let mut r = rig(d.ty, &[]).at(semis).vel(1.0); r.p = p.clone(); if let Some(w) = wire { for k in 0..d.pins.len() { if d.pins[k] != "gate" && d.pins[k] != "pitch" { r = r.wire(k, w); } } }
            for gate in [true, false, true] { let v = r.hear(gate, 0.08); assert!(v.iter().all(|x| x.is_finite() && x.abs() < 3.5), "{} set {q} at {semis} {wire:?}: {}", d.ty, peak(&v)); } } } }
    }
}
#[test] fn harder_notes_are_brighter() {
    for (ty, soft, hard) in [("electric_piano_grid", 0.2, 1.0), ("gong_grid", 0.2, 1.0)] { let f = |v: f32| { let mut r = rig(ty, &[]).vel(v); r.hear(true, 0.3); r.hear(true, 0.6) }; let (a, b) = (f(soft), f(hard)); assert!(loud(&b) > loud(&a) * 1.5 && bright(&b) > bright(&a) * 1.08, "{ty}: {} {} Hz", bright(&a), bright(&b)); }
    for ty in ["reed_grid", "brass_grid"] { let f = |v: f32| { let mut r = rig(ty, &[("air", 0.0), ("breath", v)]); r.hear(true, 0.4); r.hear(true, 0.6) }; let (a, b) = (f(0.15), f(1.0)); assert!(loud(&b) > loud(&a) * 1.3 && bright(&b) > bright(&a) * 1.3, "{ty}: {} {} Hz", bright(&a), bright(&b)); }
}
#[test] fn each_has_its_own_character() {
    let held = |ty: &str, set: &[(&str, f32)], semis: f32| { let mut p = plain(ty); p.extend(set.iter().map(|s| (Box::leak(s.0.to_string().into_boxed_str()) as &str, s.1))); let mut r = rig(ty, &p).at(semis); r.hear(true, 0.8); r.hear(true, 0.8) };
    // A clarinet has hardly any second overtone, a saxophone has; the pickup gives an octave when the tine swings right in front.
    let even = |v: &[f32]| tone(v, c(12.0)) / tone(v, c(0.0)); let (a, b) = (even(&held("reed_grid", &[("bore", 0.0)], 0.0)), even(&held("reed_grid", &[("bore", 1.0)], 0.0))); assert!(a < 0.08 && b > 0.3, "reed: {a} {b}");
    let (a, b) = (even(&held("electric_piano_grid", &[("pickup", 0.0), ("tremolo", 0.0)], 0.0)), even(&held("electric_piano_grid", &[("pickup", 1.0), ("tremolo", 0.0)], 0.0))); assert!(a > 1.0 && b < 0.5, "piano: {a} {b}");
    // Mutes take away the highs, and the hand moves the wah.
    let (o, m) = (bright(&held("brass_grid", &[("breath", 0.9)], 0.0)), bright(&held("brass_grid", &[("breath", 0.9), ("mute", 1.0)], 0.0))); assert!(m < o, "cup: {o} {m}"); let w = |x: f32| bright(&held("brass_grid", &[("mute", 2.0), ("wah", x), ("breath", 0.9)], 0.0)); assert!(w(1.0) > w(0.0) * 1.5, "wah: {} {}", w(0.0), w(1.0));
    // The choir sings i with a high second formant, and u without.
    let hi = |v: f32| { let v = held("choir_grid", &[("vowel", v)], -12.0); (12..20).map(|k| tone(&v, c(-12.0) * k as f32)).sum::<f32>() / loud(&v) }; assert!(hi(2.0) > hi(4.0) * 2.0, "vowels: {} {}", hi(2.0), hi(4.0));
    // The shimmer of a gong is brightest some time after the hit.
    let mut r = rig("gong_grid", &[("bloom", 1.5)]); let v: Vec<f32> = (0..20).map(|_| bright(&r.hear(true, 0.25))).collect(); let top = v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0; assert!((1..16).contains(&top), "{v:?}");
}
#[test] fn bowls_beat_and_sing() {
    // Two beats a second: the loudness of a narrow slice rises and falls four times in two seconds.
    let mut r = rig("singing_bowl_grid", &[("beat", 2.0), ("bright", 0.0), ("width", 0.0)]); r.hear(true, 0.2); let l: Vec<f32> = (0..80).map(|_| loud(&r.hear(true, 0.025))).collect(); let dips = l.windows(3).filter(|w| w[1] < w[0] && w[1] <= w[2]).count(); assert!((3..=5).contains(&dips), "{dips} dips");
    let mut r = rig("singing_bowl_grid", &[("kind", 1.0), ("beat", 0.0), ("ring", 2.0)]); let a = loud(&r.hear(true, 0.2)); r.hear(true, 3.0); let b = loud(&r.hear(true, 0.5)); r.hear(true, 5.0); let held = loud(&r.hear(true, 0.5)); assert!(b > a * 2.0 && held > b * 0.8, "rubbing builds up and lasts: {a} {b} {held}"); r.hear(false, 3.0); assert!(loud(&r.hear(false, 0.2)) < held * 0.02);
}
#[test] fn grains_fall_apart_into_a_rhythm() {
    // Middle C seven octaves down is two grains a second, silent in between.
    let grains = |set: &[(&str, f32)], sec: f32| { let mut r = rig("pulsar_grid", set); let mut n = 0; let mut on = false; for _ in 0..(sec * 200.0) as usize { let l = peak(&r.hear(true, 0.005)) > 0.05; if l && !on { n += 1; } on = l; } n }; let n = grains(&[("down", 7.0)], 4.0); assert!((8..=9).contains(&n), "{n}"); assert_eq!(grains(&[("down", 7.0), ("skip", 1.0)], 2.0), 0); let n = grains(&[("down", 4.0), ("skip", 0.5)], 4.0); assert!((20..46).contains(&n), "{n} of 65");
}
#[test] fn drops_fall_where_they_should() {
    let one = |set: &[(&str, f32)]| { let mut s = vec![("rate", 0.0), ("rise", 0.0), ("spread", 0.0), ("ring", 1.0)]; s.extend(set.iter().copied()); let mut r = rig("water_drops_grid", &s); assert_eq!(peak(&r.hear(true, 0.2)), 0.0, "no rain, no gate, no sound"); r = r.wire(1, 1.0); r.hear(true, 0.5) };
    let v = one(&[]); assert!(cents_off(&v[..12000], c(12.0)).abs() < 8.0 && peak(&v) > 0.2 && jump(&v) < 0.1, "a gate adds a drop on the note");
    let up = |v: &[f32]| (0..200).map(|k| 480.0 + k as f32 * 4.0).max_by(|a, b| tone(v, *a).total_cmp(&tone(v, *b))).unwrap(); let v = one(&[("rise", 1.0)]); assert!(up(&v[14400..19200]) > up(&v[..4800]) * 1.2, "the pitch climbs");
    let few = loud(&rig("water_drops_grid", &[("rate", 1.0)]).hear(true, 6.0)); let many = loud(&rig("water_drops_grid", &[("rate", 40.0)]).hear(true, 6.0)); assert!(many > few * 1.5, "{few} {many}");
}
#[test] fn cheap_enough_to_play() {
    for d in defs() { let mut r = rig(d.ty, &[]); r.hear(true, 0.1); let t = std::time::Instant::now(); r.hear(true, 1.0); let l = t.elapsed().as_secs_f32(); println!("{}: {:.2}% of a core for one voice", d.ty, l * 100.0); assert!(l < 0.25, "{}: {l}", d.ty); }
}
/// Writes every module at its defaults as a sound file, to look at: LOOMEN_HEAR names the folder.
#[test] fn sounds_to_look_at() {
    let Ok(dir) = std::env::var("LOOMEN_HEAR") else { return }; for d in defs() { let mut r = rig(d.ty, &[]); let mut v = r.both(true, 3.0); let w = r.both(false, 2.0); for k in 0..2 { v[k].extend(&w[k]); } let b: Vec<u8> = v[0].iter().zip(&v[1]).flat_map(|(a, b)| [*a, *b]).flat_map(f32::to_le_bytes).collect(); std::fs::write(format!("{dir}/{}.f32", d.ty), b).unwrap(); }
}
