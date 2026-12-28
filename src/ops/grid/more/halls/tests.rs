use super::*;
use super::super::super::tests::*;
use super::{spectrum::{HEAD, LONG, Row, SHORT}, tape::{Slot, slots}, tone::apart};

/// A module on its own with settings by name (menus by number), at 120 beats a minute.
struct Solo { d: Box<dyn Dsp>, def: OpDef, p: Vec<f32>, n: Now, at: usize }
fn solo(ty: &str, set: &[(&str, f32)]) -> Solo {
    let def = defs().into_iter().find(|d| d.ty == ty).unwrap(); let mut d = (TABLE.iter().find(|k| k.ty == ty).unwrap().make)();
    let p = def.params.iter().enumerate().map(|(k, q)| { if matches!(q.kind, Kind::Str | Kind::File) { d.text(k, &q.default.text()).unwrap(); } set.iter().find(|s| s.0 == q.name).map_or(if matches!(q.kind, Kind::Menu(_)) { 0.0 } else { q.default.num() as f32 }, |s| s.1) }).collect();
    let mut s = Solo { d, def, p, n: Now { beats: 0.5, note: Note { pitch: 0.0, gate: 1.0, vel: 1.0 }, ..Now::default() }, at: 0 }; for (k, v) in set { s.set(k, *v); } s
}
impl Solo {
    fn all<const N: usize>(&mut self, sec: f32, x: impl Fn(usize) -> [f32; N]) -> Vec<St> {
        (0..(sec * RATE).round() as usize).map(|_| { let v = x(self.at); let mut i = [In::default(); INS]; for (i, v) in i.iter_mut().zip(v) { *i = In { on: true, v: [v; 2] }; }
            self.n.beat = self.at as f64 * DT as f64 / self.n.beats; let mut o = [[0.0; 2]; OUTS]; self.d.tick(&self.n, &self.p, &i, &mut o); self.at += 1; o[0] }).collect()
    }
    fn go<const N: usize>(&mut self, sec: f32, x: impl Fn(usize) -> [f32; N]) -> Vec<f32> { self.all(sec, x).iter().map(|v| v[0]).collect() }
    fn hear(&mut self, sec: f32, x: impl Fn(usize) -> f32) -> Vec<f32> { self.go(sec, |k| [x(k)]) }
    fn d1(&mut self, x: impl Fn(usize) -> f32) -> f32 { self.hear(DT, x)[0] }
    fn set(&mut self, k: &str, v: f32) { let at = self.def.params.iter().position(|q| q.name == k).unwrap_or_else(|| panic!("no {k}")); self.p[at] = v; }
}
fn wave(f: f32) -> impl Fn(usize) -> f32 { move |k| ((k as f64 * f as f64 / RATE as f64).fract() * std::f64::consts::TAU).sin() as f32 }
fn hiss(k: usize) -> f32 { hash(k as u32) * 2.0 - 1.0 }
fn most(v: &[f32]) -> f32 { v.iter().fold(0.0, |a, x| a.max(x.abs())) }
/// The sharpest bend in a sound: a click is far above what a soft wave does.
fn click(v: &[f32]) -> f32 { v.windows(3).fold(0.0, |a, w| a.max((w[0] - 2.0 * w[1] + w[2]).abs())) }
fn near(a: f32, b: f32, by: f32, what: &str) { assert!((a - b).abs() <= by, "{what}: {a}, not {b}"); }

#[test] fn nothing_breaks_at_the_extremes() {
    for d in defs() { for round in 0..5u32 {
        let mut s = solo(d.ty, &[]); s.n.beats = [0.5, 6.0, 0.06, 0.5, 0.31][round as usize];
        // Settings jump between their ends, or beyond them, thirty times a second.
        let mut top = 0.0f32; for step in 0..45u32 {
            for (k, q) in d.params.iter().enumerate() { let r = hash(k as u32 * 97 + step * 13 + round * 1009); let (a, b) = match &q.kind { Kind::Float { min, max } => (*min as f32, *max as f32), Kind::Int { min, max } => (*min as f32, *max as f32), Kind::Toggle => (0.0, 1.0), Kind::Menu(m) => (0.0, m.len() as f32 - 1.0), _ => continue };
                s.p[k] = match round { 0 => a, 1 => b, 2 => if r < 0.5 { a } else { b }, 3 => (a + (b - a) * r).round(), _ => a + (b - a) * (r * 3.0 - 1.0) }; }
            s.n.note.pitch = hash(step) * 30.0 - 15.0; let v = s.all(0.033, |k| [hiss(k) * if round == 4 { 1e5 } else { 1.0 }, hiss(k / 700), hiss(k / 5000)]); for x in v.iter().flatten() { assert!(x.is_finite(), "{} {round}", d.ty); top = top.max(x.abs()); }
        }
        assert!(top < if round == 4 { 1e6 } else { 60.0 }, "{} {round}: {top}", d.ty);
    } }
}
#[test] fn silence_stays_silent() {
    for d in defs() { let mut s = solo(d.ty, &[]); let v = s.hear(0.6, |_| 0.0); assert!(most(&v) < 1e-6, "{}: {}", d.ty, most(&v)); let mut s = solo(d.ty, &[]); let v = s.go(0.3, |_| []); assert!(most(&v) < 1e-6, "{} without a wire", d.ty); }
}
#[test] fn defaults_are_neither_faint_nor_too_loud() {
    for d in defs() { let mut s = solo(d.ty, &[]); let x = |k: usize| 0.5 * (saw((k as f32 * 220.0 * DT).fract(), 220.0 * DT)); let v = s.hear(5.0, x); let l = loud(&v[48000..]); println!("{}: rms {l:.3} peak {:.3}", d.ty, most(&v)); assert!(l > 0.08 && most(&v) < 1.3, "{}: {l} {}", d.ty, most(&v)); assert!((v.iter().sum::<f32>() / v.len() as f32).abs() < 0.01, "{} leans to one side", d.ty); }
}
#[test] fn nothing_clicks() {
    // A soft low tone has no sharp bends, so whatever has one was made by the module.
    let x = wave(110.0); let gate = |k: usize| ((k / 9001) % 2) as f32;
    for (ty, set) in [("freeze_grid", &[][..]), ("spectral_blur_grid", &[]), ("reverse_grid", &[("sync", 6.0)]), ("reverse_grid", &[("sync", 9.0), ("edge", 1.0)]), ("tape_stop_grid", &[]), ("tape_stop_grid", &[("stop", 0.05), ("start", 0.05)]), ("beat_slicer_grid", &[("slices", 16.0), ("chance", 0.5)]), ("rotary_speaker_grid", &[("drive", 0.0)]), ("harmonizer_grid", &[])] {
        let mut s = solo(ty, set); if ty == "harmonizer_grid" { s.n.note.pitch = (110.0f32 / 261.6256).log2(); } let v = if s.def.pins.len() > 1 && ty != "harmonizer_grid" { s.go(4.0, |k| [x(k) * 0.5, gate(k)]) } else { s.hear(4.0, |k| x(k) * 0.5) }; assert!(click(&v[200..]) < 0.006, "{ty} {set:?}: {}", click(&v[200..]));
    }
    let mut s = solo("looper_grid", &[("length", 5.0)]); let v = s.go(4.0, |k| [x(k) * 0.3, gate(k), (k > 100_000) as u8 as f32]); assert!(click(&v[200..]) < 0.02, "{}", click(&v[200..]));
}
#[test] fn settings_move_without_clicks() {
    let x = wave(110.0); for (ty, set, key, to) in [("reverse_grid", &[("sync", 5.0)][..], "sync", 7.0), ("reverse_grid", &[("sync", 5.0)], "sync", 0.0), ("reverse_grid", &[], "seconds", 0.1), ("beat_slicer_grid", &[], "slices", 16.0), ("beat_slicer_grid", &[("slices", 16.0)], "slices", 6.0), ("harmonizer_grid", &[], "scale", 1.0), ("harmonizer_grid", &[], "v1", 5.0), ("harmonizer_grid", &[], "root", 7.0), ("convolve_grid", &[], "before", 100.0), ("convolve_grid", &[], "short", 0.8), ("vocoder_grid", &[("breath", 0.0)], "formant", 12.0), ("rotary_speaker_grid", &[], "fast", 1.0), ("rotary_speaker_grid", &[], "depth", 0.0), ("freeze_grid", &[], "loose", 1.0), ("spectral_blur_grid", &[], "seconds", 0.5), ("tape_stop_grid", &[], "stop", 2.0), ("looper_grid", &[("length", 5.0)], "length", 4.0)] {
        // Sliders glide over one picture, as they do in the grid; numbers and menus jump.
        let mut s = solo(ty, set); s.n.note.pitch = -1.25; let k = s.def.params.iter().position(|q| q.name == key).unwrap(); let glide = matches!(s.def.params[k].kind, Kind::Float { .. }); let from = s.p[k]; let f = |k: usize| x(k) * 0.5; let calm = click(&s.hear(3.137, f)[24000..]); let mut v = vec![];
        for q in 1..=800 { s.p[k] = if glide { from + (to - from) * q as f32 / 800.0 } else { to }; v.push(s.d1(f)); } v.extend(s.hear(1.5, f)); assert!(click(&v) < calm.max(0.004) * 1.5, "{ty} {key}: {calm} before, {} after", click(&v));
    }
}
#[test] fn tails_end() {
    for (ty, set) in [("spectral_blur_grid", &[("seconds", 1.0)][..]), ("convolve_grid", &[]), ("rotary_speaker_grid", &[]), ("harmonizer_grid", &[]), ("vocoder_grid", &[]), ("reverse_grid", &[]), ("beat_slicer_grid", &[]), ("tape_stop_grid", &[])] { let mut s = solo(ty, set); s.hear(1.0, |k| hiss(k) * 0.5); s.hear(4.5, |_| 0.0); let v = s.hear(0.3, |_| 0.0); assert!(most(&v) < 1e-5, "{ty}: {}", most(&v)); }
}
#[test] fn both_sides_stay_apart_and_nothing_leans() {
    for ty in ["freeze_grid", "spectral_blur_grid", "convolve_grid", "reverse_grid", "tape_stop_grid", "looper_grid", "beat_slicer_grid", "harmonizer_grid"] { let mut s = solo(ty, &[]); s.n.beats = 0.5; let mut d = vec![]; for k in 0..96000usize { s.n.beat = k as f64 / 24000.0; let mut i = [In::default(); INS]; i[0] = In { on: true, v: [hiss(k), 0.0] }; let mut o = [[0.0; 2]; OUTS]; s.d.tick(&s.n, &s.p, &i, &mut o); d.push(o[0]); } let side = |c: usize| loud(&d.iter().map(|v| v[c]).collect::<Vec<_>>()); assert!(side(0) > 0.05 && side(1) < side(0) * 0.02, "{ty}: {} {}", side(0), side(1)); }
}
#[test] fn freeze_holds_the_moment() {
    let mut s = solo("freeze_grid", &[("loose", 0.0)]); let (a, b) = (wave(440.0), wave(523.25)); let f = |k: usize| [if k < 48000 { (a(k) + b(k)) * 0.3 } else { 0.0 }, (k > 24000) as u8 as f32]; s.go(1.5, f); let one = s.go(1.0, f); s.go(8.0, f); let late = s.go(1.0, f);
    for v in [&one, &late] { for q in [440.0, 523.25] { near(tone(v, q), 0.3, 0.04, "held"); } } near(loud(&one), loud(&late), 0.01, "for ever");
    let v = s.go(1.0, |_| [0.0, 0.0]); assert!(loud(&v[..9600]) > 0.05 && most(&v[24000..]) < 1e-4, "it lets go");
    let mut s = solo("freeze_grid", &[]); let v = s.go(1.0, |k| [hiss(k), 0.0]); assert!(v.iter().enumerate().all(|(k, x)| *x == hiss(k)), "untouched while the gate is off");
    let mut s = solo("freeze_grid", &[("loose", 1.0)]); s.go(1.0, |k| [a(k) * 0.5, 1.0]); near(loud(&s.go(3.0, |_| [0.0, 1.0])), 0.354, 0.07, "as loud when it moves");
}
#[test] fn blur_lets_sound_hang() {
    let x = wave(440.0); let mut s = solo("spectral_blur_grid", &[("mix", 1.0), ("seconds", 4.0), ("soft", 0.0), ("loose", 0.0), ("rise", 0.001)]); let v = s.hear(1.0, |k| x(k) * 0.5); near(tone(&v[24000..], 440.0), 0.5, 0.03, "a steady tone passes");
    s.hear(0.2, |_| 0.0); let a = tone(&s.hear(0.5, |_| 0.0), 440.0); s.hear(0.5, |_| 0.0); let b = tone(&s.hear(0.5, |_| 0.0), 440.0); near(20.0 * (b / a).log10(), -15.0, 1.5, "60 dB in four seconds"); assert!(a > 0.2, "{a}");
    let mut s = solo("spectral_blur_grid", &[("mix", 1.0), ("rise", 0.001), ("loose", 0.0), ("seconds", 0.05)]); let v = s.hear(0.4, |k| (k == 9000) as u8 as f32); let at = v.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0; near((at as f32 - 9000.0) * DT, 0.0907, 0.001, "the delay that the help promises");
}
#[test] fn convolution_is_exact() {
    // Compared with the slow way, across both rows and their seam.
    let ir: Vec<St> = (0..15000).map(|k| [hiss(k + 5) * 0.01, if k % 3991 == 7 { 0.3 } else { 0.0 }]).collect(); let n = 26000; let x: Vec<St> = (0..n).map(|k| if k < 700 || k % 4099 == 0 { [hiss(k * 3), hiss(k * 7 + 1)] } else { [0.0; 2] }).collect();
    let (mut a, mut b) = (Row::new(&ir[..HEAD], SHORT, false), Row::new(&ir[HEAD..], LONG, true)); let y: Vec<St> = x.iter().map(|x| { let (p, q) = (a.run(*x, 0.0, 0.0), b.run(*x, 0.0, 0.0)); [p[0] + q[0], p[1] + q[1]] }).collect();
    for t in (SHORT..n).step_by(173) { for c in 0..2 { let want: f32 = (0..ir.len().min(t - SHORT + 1)).map(|k| ir[k][c] * x[t - SHORT - k][c]).sum(); near(y[t][c], want, 2e-4, &format!("{t}/{c}")); } }
}
#[test] fn places_from_files() {
    let mut s = solo("convolve_grid", &[("mix", 1.0)]); let v = s.hear(3.0, |k| (k == 0) as u8 as f32); assert!(most(&v[..128]) < 1e-6 && loud(&v[200..4000]) > loud(&v[40000..60000]) * 3.0 && loud(&v[40000..60000]) > 1e-5 && most(&v[120_000..]) < 1e-4, "a chapel");
    let mut s = solo("convolve_grid", &[("mix", 1.0), ("short", 1.0)]); let w = s.hear(1.0, |k| (k == 0) as u8 as f32); assert!(loud(&w[14000..]) < loud(&v[14000..48000]) * 0.05);
    let dir = std::env::temp_dir().join(format!("loomen-halls-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); let p = dir.join("two.wav"); let mut b = vec![]; let n = 24000u32; b.extend(b"RIFF"); b.extend((36 + n * 2).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); for x in [1u16, 1] { b.extend(x.to_le_bytes()); } b.extend(48000u32.to_le_bytes()); b.extend(96000u32.to_le_bytes()); for x in [2u16, 16] { b.extend(x.to_le_bytes()); } b.extend(b"data"); b.extend((n * 2).to_le_bytes()); for k in 0..n { b.extend((if k == 100 || k == 12100 { 16000i16 } else { 0 }).to_le_bytes()); } std::fs::write(&p, &b).unwrap();
    s.set("short", 0.0); s.d.text(0, p.to_str().unwrap()).unwrap(); s.at = 0; let v = s.hear(0.5, |k| (k == 0) as u8 as f32); assert!((v[128] - 0.5).abs() < 0.03 && (v[12128] - 0.5).abs() < 0.03 && most(&v[1000..12000]) < 0.01, "two claps: {} {}", v[128], v[12128]);
    assert!(s.d.text(0, "/nowhere/x.wav").unwrap_err().contains("not found")); std::fs::write(&p, b"nonsense").unwrap(); assert!(s.d.text(0, p.to_str().unwrap()).is_err()); assert!(most(&s.hear(0.2, hiss)[24..]) < 1.0); std::fs::remove_dir_all(&dir).ok();
}
#[test] fn reverse_turns_slices_around() {
    let mut s = solo("reverse_grid", &[("sync", 5.0), ("edge", 1.0)]); let x = |k: usize| (k % 24000) as f32 / 24000.0; let v = s.hear(1.5, x); assert!(v[..23900].iter().all(|x| x.abs() < 0.01), "nothing to turn around yet"); for q in [2000, 12000, 22000] { near(v[24000 + q], 1.0 - q as f32 / 24000.0, 0.001, "a ramp runs down"); }
    let v = s.go(0.5, |k| [x(k), 0.0]); near(v[20000], x(20000), 1e-4, "the gate is off");
}
#[test] fn tape_slows_down_and_comes_back() {
    let x = wave(1000.0); let mut s = solo("tape_stop_grid", &[("stop", 0.5), ("start", 0.2)]); let f = |k: usize| [x(k) * 0.5, (24000..72000).contains(&k) as u8 as f32]; let v = s.go(2.5, f); let turns = |r: std::ops::Range<usize>| gates(&v[r].iter().map(|x| (*x > 0.0) as u8 as f32).collect::<Vec<_>>()) as f32;
    assert!((0..24000).all(|k| v[k] == f(k)[0])); let (a, b) = (turns(25000..29800), turns(38000..42800)); assert!(a > 80.0 && a < 97.0 && b > 20.0 && b < 45.0, "{a} {b}"); assert!(most(&v[49000..72000]) < 1e-4, "it stands still"); assert!((90000..120_000).all(|k| (v[k] - f(k)[0]).abs() < 1e-4), "back in the present");
}
#[test] fn looper_repeats_and_adds_layers() {
    // One bar lasts two seconds.
    let mut s = solo("looper_grid", &[("dry", 0.0), ("level", 1.0)]); let (a, b) = (wave(400.0), wave(600.0)); let v = s.hear(2.0, |k| a(k) * 0.4); assert!(most(&v) < 1e-6); s.hear(0.05, |k| a(k) * 0.4); let v = s.hear(8.0, |_| 0.0); near(tone(&v, 400.0), 0.4, 0.005, "it goes on"); assert!(click(&v) < 0.003, "the seam: {}", click(&v));
    let mut s = solo("looper_grid", &[("dry", 0.0), ("level", 1.0), ("keep", 0.5)]); s.go(2.1, |k| [a(k) * 0.4, (k < 96000) as u8 as f32, 0.0]); s.at = 192_000; s.go(2.1, |k| [b(k) * 0.4, (k < 288_000) as u8 as f32, 0.0]); let v = s.go(2.0, |_| [0.0; 3]); near(tone(&v, 400.0), 0.2, 0.01, "the old layer"); near(tone(&v, 600.0), 0.4, 0.01, "the new one");
    let v = s.go(2.0, |k| [0.0, 0.0, (k % 9600 < 4800) as u8 as f32]); assert!(most(&v[9600..]) < 1e-3, "cleared: {}", most(&v[9600..]));
    // Layers without end stay within bounds, and another tempo changes the speed.
    let mut s = solo("looper_grid", &[("length", 5.0)]); let v = s.go(8.0, |k| [a(k), 1.0, 0.0]); assert!(most(&v) < 2.2, "{}", most(&v));
    let mut s = solo("looper_grid", &[("dry", 0.0), ("level", 1.0)]); s.hear(2.1, |k| if k < 96000 { a(k) * 0.4 } else { 0.0 }); s.n.beats = 0.25; s.at = 96000; s.hear(0.2, |_| 0.0); let v = s.hear(1.0, |_| 0.0); assert!(tone(&v, 800.0) > 0.35, "{}", tone(&v, 800.0));
}
#[test] fn slices_change_places() {
    // Every eighth note has its own level, so the level tells which slice plays.
    let x = |k: usize| ((k / 12000) % 8 + 1) as f32 * 0.1; let mut s = solo("beat_slicer_grid", &[]); s.d.text(0, "1 1 4 -2 . 8 3 8").unwrap(); let v = s.hear(6.0, x); for (k, want) in [1.0, 1.0, 4.0, 2.0, 0.0, 8.0, 3.0, 8.0].iter().enumerate() { for bar in [1, 2] { near(v[bar * 96000 + k * 12000 + 6000], want * 0.1, 0.002, &format!("slot {k}")); } }
    let mut s = solo("beat_slicer_grid", &[]); s.d.text(0, "").unwrap(); let v = s.hear(2.0, hiss); assert!(v.iter().enumerate().all(|(k, v)| *v == hiss(k)), "without an order nothing changes");
    assert_eq!(slots("1 -2, . ?").unwrap(), [Slot::Play(0), Slot::Back(1), Slot::Rest, Slot::Any]); for bad in ["0", "a", "1 99", "-65", "1.5"] { assert!(slots(bad).unwrap_err().contains("is not a slice"), "{bad}"); }
}
#[test] fn vocoder_puts_words_into_a_tone() {
    // A voice with energy around 500 Hz lets only that part of a noise through.
    let v = { let mut s = solo("vocoder_grid", &[("breath", 0.0)]); let x = wave(500.0); s.go(2.0, |k| [x(k) * 0.5, hiss(k) * 0.5]) }; let part = |f: f32| (0..20).map(|q| tone(&v[24000..], f * (1.0 + q as f32 * 0.01)).powi(2)).sum::<f32>().sqrt(); assert!(part(450.0) > 8.0 * part(1500.0) && part(450.0) > 8.0 * part(150.0), "{} {} {}", part(150.0), part(450.0), part(1500.0));
    let mut s = solo("vocoder_grid", &[("breath", 0.0)]); s.n.note.pitch = -1.0; let v = s.hear(1.0, |k| hiss(k) * 0.5); for q in [3.0, 4.0] { assert!(tone(&v[24000..], 65.4 * q) > 0.002 && tone(&v[24000..], 65.4 * q) > 8.0 * tone(&v[24000..], 65.4 * 4.5), "a robot on the played note"); } let v = s.hear(0.6, |_| 0.0); assert!(most(&v[24000..]) < 0.001);
}
#[test] fn rotary_speaker_turns_and_speeds_up() {
    // How often the loudness swings in a second.
    let x = wave(3000.0); let speed = |s: &mut Solo, gate: f32| { let v = s.go(3.0, |k| [x(k) * 0.4, gate]); let env: Vec<f32> = v.chunks(480).map(loud).collect(); let mid = env.iter().sum::<f32>() / env.len() as f32; env.windows(2).filter(|w| w[0] < mid && w[1] >= mid).count() as f32 / 3.0 };
    let mut s = solo("rotary_speaker_grid", &[("inertia", 0.5)]); near(speed(&mut s, 0.0), 0.8, 0.35, "slow"); s.go(2.0, |k| [x(k), 1.0]); near(speed(&mut s, 1.0), 6.6, 0.4, "fast");
    let mut s = solo("rotary_speaker_grid", &[]); let v = s.all(2.0, |k| [x(k) * 0.4]); assert!(v.iter().map(|v| (v[0] - v[1]).abs()).sum::<f32>() / v.len() as f32 > 0.02, "it goes around you");
}
#[test] fn harmonies_stay_in_the_scale() {
    for (note, scale, steps, want) in [(0.0, 0, 2, 4.0), (2.0, 0, 2, 3.0), (11.0, 0, 1, 1.0), (0.0, 1, 2, 3.0), (-1.0, 0, 2, 3.0), (0.0, 0, -1, -1.0), (0.0, 0, 7, 12.0), (0.0, 0, -7, -12.0), (0.0, 7, 5, 5.0), (9.0, 3, 1, 3.0)] { assert_eq!(apart(note, scale, 0.0, steps), want, "{note} {scale} {steps}"); }
    // A in C major: the third above is C, the fifth is E. The takeover between the readers leaves no trace, as they are whole waves apart.
    let mut s = solo("harmonizer_grid", &[("dry", 0.0), ("width", 0.0)]); s.n.note.pitch = 0.75; let x = wave(440.0); s.hear(0.3, &x); let v = s.hear(1.0, &x); let q = |n: f32| tone(&v, 440.0 * (n / 12.0f32).exp2()); assert!(q(3.0) > 0.45 && q(7.0) > 0.35 && q(4.0) < 0.02 && q(0.0) < 0.02, "{} {} {} {}", q(3.0), q(7.0), q(4.0), q(0.0)); assert!((loud(&v).powi(2) * 2.0 - q(3.0).powi(2) - q(7.0).powi(2)).abs() < 0.02, "nothing else is in there");
}
#[test] fn they_are_quick_enough() {
    let (mut sum, mut worst) = (0.0, 0.0f32); for d in defs() { let mut s = solo(d.ty, &[]); s.hear(0.3, hiss); let mut top = 0.0f32; let t = std::time::Instant::now(); for _ in 0..60 { let t = std::time::Instant::now(); s.hear(1.0 / 60.0, hiss); top = top.max(t.elapsed().as_secs_f32() * 60.0); } let l = t.elapsed().as_secs_f32(); println!("{}: {:.1}% of a core, at most {:.1}% in one picture", d.ty, l * 100.0, top * 100.0); sum += l; worst = worst.max(l); } assert!(worst < 0.5 && sum < 2.0, "{worst} {sum}");
}
