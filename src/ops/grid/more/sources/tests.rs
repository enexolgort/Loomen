use super::super::super::tests::*;
use super::*;

/// One module with settings, wired straight to the output; `more` adds modules and wires.
fn one(ty: &str, set: &str, more: &str) -> (Engine, NodeId) { grid(&format!("{OUT}m = me.create('{ty}', 'm'{}{set})\no.connect(m)\n{more}", if set.is_empty() { "" } else { ", " })) }
fn play(ty: &str, set: &str, key: &str, wait: f32, sec: f32) -> Vec<f32> { let (mut e, g) = one(ty, set, ""); keys(&mut e, g, key); hear(&mut e, g, wait); hear(&mut e, g, sec) }
fn c(semis: f32) -> f32 { hz(semis / 12.0) }
/// The strongest tone near `at`, in cents away from it.
fn cents_off(v: &[f32], at: f32) -> f32 { (-60..=60).map(|k| k as f32).max_by(|a, b| tone(v, at * (a / 1200.0).exp2()).total_cmp(&tone(v, at * (b / 1200.0).exp2()))).unwrap() }
fn peak(v: &[f32]) -> f32 { v.iter().fold(0.0, |a, x| x.abs().max(a)) }
/// The biggest jump between two samples.
fn jump(v: &[f32]) -> f32 { v.windows(2).fold(0.0, |a, w| (w[1] - w[0]).abs().max(a)) }
fn tmp(n: &str) -> std::path::PathBuf { let d = std::env::temp_dir().join(format!("loomen-sources-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); d.join(n) }
/// Writes a 16-bit WAV file, the same on both sides.
fn write_wav(n: &str, rate: u32, v: &[f32]) -> String {
    let mut b = vec![]; let len = v.len() as u32 * 4; b.extend(b"RIFF"); b.extend((36 + len).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(rate.to_le_bytes()); b.extend((rate * 4).to_le_bytes()); b.extend(4u16.to_le_bytes()); b.extend(16u16.to_le_bytes()); b.extend(b"data"); b.extend(len.to_le_bytes());
    for x in v { for _ in 0..2 { b.extend(((x * 32767.0) as i16).to_le_bytes()); } } let p = tmp(n); std::fs::write(&p, b).unwrap(); p.to_string_lossy().into_owned()
}

#[test] fn steady_tones_are_in_tune_and_clean() {
    for (ty, set, least) in [("wavetable_grid", "position=1", 0.6), ("wavetable_grid", "position=0.66", 0.3), ("wavetable_grid", "set='fold', position=0.5", 0.02), ("wavetable_grid", "set='sync', position=0.5", 0.02), ("wavetable_grid", "set='glass'", 0.1), ("wavetable_grid", "set='metal'", 0.02), ("fm_grid", "ratio=1", 0.25), ("phase_mod_grid", "r3=1, r4=1", 0.15), ("phase_mod_grid", "kind='free', r1=1", 0.3), ("sync_grid", "sync=7", 0.02), ("sync_grid", "sync=7, kind='pulse'", 0.02), ("additive_grid", "", 0.3), ("organ_grid", "click=0", 0.1)] {
        // C above middle C, where a crude wave would fold back between the overtones.
        let v = play(ty, &format!("semis=24{}{set}", if set.is_empty() { "" } else { ", " }), "k", 0.2, 1.0); let f = c(36.0); let at = tone(&v, f); assert!(at > least, "{ty} {set}: {at}"); assert!(cents_off(&v, f).abs() < 2.0, "{ty} {set}: {} cents", cents_off(&v, f)); assert!(peak(&v) < 2.5, "{ty} {set}: {}", peak(&v)); assert!(v.iter().sum::<f32>().abs() / (v.len() as f32) < 0.02, "{ty} {set} leans");
        for h in [0.37, 1.31, 2.23, 3.69, 4.41, 6.77] { assert!(tone(&v, f * h) < 0.015, "{ty} {set}: {} at {h}", tone(&v, f * h)); }
    }
}
#[test] fn wavetables_morph() {
    let odd = |pos: f32| { let v = play("wavetable_grid", &format!("position={pos}"), "a", 0.1, 0.5); (tone(&v, c(0.0)), tone(&v, c(12.0)), tone(&v, 3.0 * c(0.0))) };
    let (a, b, t) = odd(0.0); assert!((a - 1.0).abs() < 0.02 && b < 0.005 && t < 0.005, "a sine: {a} {b} {t}"); let (a, b, t) = odd(0.6667); assert!((b / a - 0.5).abs() < 0.03 && (t / a - 0.333).abs() < 0.03, "a saw: {a} {b} {t}"); let (a, b, t) = odd(1.0); assert!(b < 0.01 && (t / a - 0.333).abs() < 0.03, "a square: {a} {b} {t}");
    // The position moves by wire, and copies spread to the sides.
    let (mut e, g) = one("wavetable_grid", "position=0, depth=0.6667", "v = me.create('value_grid', 'v', value=1)\nm.connect(v, 1)"); keys(&mut e, g, "a"); hear(&mut e, g, 0.1); let v = hear(&mut e, g, 0.5); assert!(tone(&v, c(12.0)) > 0.1);
    let (mut e, g) = one("wavetable_grid", "copies=4, spread=1", ""); keys(&mut e, g, "a"); hear(&mut e, g, 0.2); let Out::Signal(s) = e.output(g, 0) else { panic!() }; assert!(s.ch[0].v.iter().zip(&s.ch[1].v).any(|(a, b)| (a - b).abs() > 0.05));
    // A sweep over seven octaves has no clicks where the versions of a wave take over.
    let (mut e, g) = one("wavetable_grid", "position=0", "l = me.create('lfo_grid', 'l', kind='triangle', hertz=0.5, depth=3.5)\nm.connect(l, 0)"); hear(&mut e, g, 0.1); let v = hear(&mut e, g, 2.0); assert!(peak(&v) < 1.05 && jump(&v) < TAU * hz(3.5) * DT * 1.05, "{} {}", peak(&v), jump(&v));
}
#[test] fn wavetables_load_from_a_file() {
    // Two waves of 2048 samples: the pitch, then three times the pitch. The sample rate of the file does not matter.
    let w: Vec<f32> = (0..4096).map(|k| { let t = (k % 2048) as f32 / 2048.0; 0.5 * sine((t * if k < 2048 { 1.0 } else { 3.0 }).fract()) }).collect(); let p = write_wav("rows.wav", 44100, &w);
    let v = play("wavetable_grid", &format!("position=0, file='{p}'"), "a", 0.1, 0.5); assert!((tone(&v, c(0.0)) - 1.0).abs() < 0.03 && tone(&v, 3.0 * c(0.0)) < 0.01); let v = play("wavetable_grid", &format!("position=1, file='{p}'"), "a", 0.1, 0.5); assert!((tone(&v, 3.0 * c(0.0)) - 1.0).abs() < 0.03 && tone(&v, c(0.0)) < 0.01);
    for (f, what) in [("/nope/x.wav".to_string(), "file not found"), (tmp("junk.wav").to_string_lossy().into_owned(), "WAV")] { if f.contains("junk") { std::fs::write(&f, b"this is no sound at all").unwrap(); } let (mut e, g) = one("wavetable_grid", &format!("file='{f}'"), ""); e.step(1.0 / 60.0); let m = e.g.resolve(g, "m").unwrap(); e.output(m, 0); assert!(e.error(m).unwrap_or_default().contains(what), "{f}: {:?}", e.error(m)); }
}
#[test] fn sampler_plays_files_in_tune() {
    let p = write_wav("tone.wav", 44100, &(0..44100).map(|k| 0.5 * sine((k as f32 * 440.0 / 44100.0).fract())).collect::<Vec<_>>());
    let v = play("sampler_grid", &format!("file='{p}'"), "a", 0.1, 0.5); assert!((tone(&v, 440.0) - 0.5).abs() < 0.03, "{}", tone(&v, 440.0)); let v = play("sampler_grid", &format!("file='{p}'"), "k", 0.05, 0.4); assert!((tone(&v, 880.0) - 0.5).abs() < 0.03, "an octave up"); let v = play("sampler_grid", &format!("file='{p}', root=9"), "a", 0.1, 0.5); assert!((tone(&v, c(0.0)) - 0.5).abs() < 0.03, "root");
    // It ends with the file, unless it loops.
    let v = play("sampler_grid", &format!("file='{p}'"), "a", 1.1, 0.3); assert!(peak(&v) < 1e-4);
    for l in ["forward", "ping-pong"] { let v = play("sampler_grid", &format!("file='{p}', loop='{l}', start=0.2, length=0.317, fade=20"), "a", 1.5, 2.0); let r = loud(&v); assert!(r > 0.25 && r < 0.5, "{l}: {r}"); assert!(jump(&v) < 0.06, "{l} clicks: {}", jump(&v)); }
    let v = play("sampler_grid", &format!("file='{p}', loop='forward', speed=-1, fade=20, length=0.4"), "a", 1.5, 1.0); assert!(loud(&v) > 0.25 && jump(&v) < 0.06, "backwards: {} {}", loud(&v), jump(&v));
    // Releasing the key only stops it if asked to.
    for (cut, on) in [(0, true), (1, false)] { let (mut e, g) = one("sampler_grid", &format!("file='{p}', cut={cut}"), ""); keys(&mut e, g, "a"); hear(&mut e, g, 0.2); keys(&mut e, g, ""); let v = hear(&mut e, g, 0.1); assert!(jump(&v) < 0.06); assert_eq!(loud(&hear(&mut e, g, 0.2)) > 0.2, on); }
    // Striking again does not click, and very fast playing does not fold back.
    let (mut e, g) = one("sampler_grid", &format!("file='{p}'"), "k = me.create('clock_grid', 'k', rate='1/32')\nm.connect(k, 1)"); keys(&mut e, g, "a"); let v = hear(&mut e, g, 1.0); assert!(jump(&v) < 0.07 && loud(&v) > 0.2, "{}", jump(&v));
    let h = write_wav("high.wav", 48000, &(0..48000).map(|k| 0.5 * sine((k as f32 * 9000.0 / 48000.0).fract())).collect::<Vec<_>>()); let v = play("sampler_grid", &format!("file='{h}', speed=4"), "a", 0.02, 0.2); assert!(loud(&v) < 0.02, "36 kHz cannot be heard: {}", loud(&v));
}
#[test] fn sampler_moves_and_complains() {
    // Quiet first half, loud second half: the start and the position input both reach the loud one.
    let p = write_wav("halves.wav", 48000, &(0..48000).map(|k| if k < 24000 { 0.0 } else { 0.5 * sine((k as f32 * 440.0 / 48000.0).fract()) }).collect::<Vec<_>>());
    assert!(loud(&play("sampler_grid", &format!("file='{p}'"), "a", 0.0, 0.4)) < 1e-3); assert!(loud(&play("sampler_grid", &format!("file='{p}', start=0.5"), "a", 0.0, 0.4)) > 0.3);
    let (mut e, g) = one("sampler_grid", &format!("file='{p}'"), "v = me.create('value_grid', 'v', value=0.5)\nm.connect(v, 3)"); keys(&mut e, g, "a"); assert!(loud(&hear(&mut e, g, 0.4)) > 0.3);
    for (f, what) in [("/nope/x.wav".to_string(), "x.wav: file not found"), ({ let j = tmp("junk.mp3"); std::fs::write(&j, b"no sound").unwrap(); j.to_string_lossy().into_owned() }, "junk.mp3: ")] { for ty in ["sampler_grid", "grains_grid"] { let (mut e, g) = one(ty, &format!("file='{f}'"), ""); e.step(1.0 / 60.0); let m = e.g.resolve(g, "m").unwrap(); e.output(m, 0); assert!(e.error(m).unwrap_or_default().contains(what), "{:?}", e.error(m)); } }
    // All voices share one copy.
    let s: Shelf<u8> = Shelf::new(vec![]); let n = std::cell::Cell::new(0); let get = || shared(&s, &p, |_| { n.set(n.get() + 1); Ok(1) }).unwrap(); let (a, b) = (get(), get()); assert!(Arc::ptr_eq(&a, &b)); assert_eq!(n.get(), 1);
    // Swinging everything about stays within bounds.
    let (mut e, g) = one("sampler_grid", "loop='forward', fade=200, length=0.02", "n = me.create('noise_grid', 'n')\nq = me.create('scale_grid', 'q', mul=8)\nq.connect(n)\nfor k in range(4):\n    m.connect(q, k)"); let v = hear(&mut e, g, 1.0); assert!(peak(&v) < 6.0);
}
#[test] fn grains_follow_input_and_files() {
    let src = "a = me.create('oscillator_grid', 'a')\nm.connect(a, 0)";
    let (mut e, g) = one("grains_grid", "semis=12, position=0.05, spray=0, width=0", src); keys(&mut e, g, "a"); hear(&mut e, g, 0.5); let v = hear(&mut e, g, 1.0); let near = |f: f32| (-20..=20).map(|k| tone(&v, f + k as f32 * 2.0)).fold(0.0, f32::max); assert!(near(c(12.0)) > 0.05 && near(c(0.0)) < near(c(12.0)) * 0.2, "{} {}", near(c(12.0)), near(c(0.0))); assert!(jump(&v) < 0.3);
    // Frozen, it goes on after the input has stopped.
    let (mut e, g) = one("grains_grid", "", src); keys(&mut e, g, "a"); hear(&mut e, g, 1.0); e.run(g, "op('m').par.freeze = 1\nop('a').bypass = True").unwrap(); hear(&mut e, g, 1.0); assert!(loud(&hear(&mut e, g, 0.5)) > 0.1);
    let p = write_wav("grain.wav", 48000, &(0..48000).map(|k| if k < 24000 { 0.0 } else { 0.5 * sine((k as f32 * 440.0 / 48000.0).fract()) }).collect::<Vec<_>>());
    assert!(loud(&play("grains_grid", &format!("file='{p}', position=0.1, spray=0"), "a", 0.2, 0.5)) < 1e-3); assert!(loud(&play("grains_grid", &format!("file='{p}', position=0.7, spray=0"), "a", 0.2, 0.5)) > 0.1);
    let v = play("grains_grid", "density=200, size=500, scatter=12, semis=24, spray=2", "a", 0.0, 1.0); assert!(v.iter().all(|x| x.is_finite()));
}
#[test] fn fm_gets_brighter() {
    let v = play("fm_grid", "ratio=2, index=0", "a", 0.1, 0.5); assert!((tone(&v, c(0.0)) - 1.0).abs() < 0.02 && tone(&v, 3.0 * c(0.0)) < 0.005); let v = play("fm_grid", "ratio=2, index=1", "a", 0.1, 0.5); let side = tone(&v, 3.0 * c(0.0)); assert!((side - 0.325).abs() < 0.01, "{side}");
    let v = play("fm_grid", "ratio=16, index=12, feedback=1, semis=36", "k", 0.1, 0.5); assert!(peak(&v) < 2.1);
    let quiet = play("phase_mod_grid", "bright=0", "a", 0.1, 0.5); assert!(tone(&quiet, 2.0 * c(0.0)) + tone(&quiet, 3.0 * c(0.0)) < 0.01); for k in ["stack", "pairs", "branch", "fan", "spread", "trio", "free"] { let v = play("phase_mod_grid", &format!("kind='{k}', l2=1, l3=1, l4=1, feedback=1, bright=2, r4=16, semis=36"), "p", 0.1, 0.4); assert!(loud(&v) > 0.1 && peak(&v) < 4.0, "{k}"); }
}
#[test] fn sync_keeps_the_note() {
    // At one octave a synced saw is simply a saw an octave up; in between, the note of the hidden wave stays.
    let v = play("sync_grid", "sync=12", "a", 0.1, 1.0); assert!(tone(&v, c(12.0)) > 0.55 && tone(&v, c(0.0)) < 0.01); let v = play("sync_grid", "sync=17", "a", 0.1, 1.0); assert!(cents_off(&v, c(0.0)).abs() < 2.0 && tone(&v, c(17.0)) < 0.01 && tone(&v, c(0.0)) > 0.05);
}
#[test] fn additive_shapes_overtones() {
    let v = play("additive_grid", "balance=1", "a", 0.1, 0.5); assert!(tone(&v, 2.0 * c(0.0)) > 0.1 && tone(&v, 3.0 * c(0.0)) < 0.005, "only even above the first"); let v = play("additive_grid", "balance=-1", "a", 0.1, 0.5); assert!(tone(&v, 2.0 * c(0.0)) < 0.005 && tone(&v, 3.0 * c(0.0)) > 0.1);
    let v = play("additive_grid", "partials=8", "a", 0.1, 0.5); let r = tone(&v, 2.0 * c(0.0)) / tone(&v, c(0.0)); assert!((r - 0.5).abs() < 0.02, "6 dB down: {r}"); assert!(tone(&v, 9.0 * c(0.0)) < 0.005); let v = play("additive_grid", "partials=2, stretch=0.1", "a", 0.1, 0.5); assert!(tone(&v, 2f32.powf(1.1) * c(0.0)) > 0.2);
}
#[test] fn vowels_differ() {
    let near = |v: &[f32], f: f32| (1..40).map(|k| k as f32 * c(-12.0)).filter(|x| (x - f).abs() < 140.0).map(|x| tone(v, x)).fold(0.0, f32::max); let sing = |w: f32| play("formant_osc_grid", &format!("vowel={w}, semis=-12"), "a", 0.1, 0.5);
    let (a, i) = (sing(0.0), sing(2.0)); assert!(near(&a, 730.0) > near(&i, 730.0) * 3.0 && near(&i, 2290.0) > near(&a, 2000.0) * 1.5, "{} {} {} {}", near(&a, 730.0), near(&i, 730.0), near(&i, 2290.0), near(&a, 2000.0)); assert!(loud(&a) > 0.05 && peak(&a) < 2.0);
    let v = play("formant_osc_grid", "semis=36", "k", 0.1, 0.5); assert!(cents_off(&v, c(48.0)).abs() < 2.0 && tone(&v, c(48.0) * 1.37) < 0.01);
}
#[test] fn organ_drawbars() {
    let bars = |on: usize| (1..=9).map(|k| format!("d{k}={}", if k == on { 8 } else { 0 })).collect::<Vec<_>>().join(", "); for (k, m) in [0.5, 1.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0].iter().enumerate() { let v = play("organ_grid", &format!("{}, click=0", bars(k + 1)), "a", 0.1, 0.3); assert!((tone(&v, c(0.0) * m) - 0.25).abs() < 0.01 && (loud(&v) - 0.177).abs() < 0.01, "drawbar {m}"); }
}
#[test] fn bells_ring_out() {
    for k in ["church", "tube", "bar", "glass", "gong"] { let (mut e, g) = one("bell_grid", &format!("kind='{k}', ring=1"), ""); assert!(peak(&hear(&mut e, g, 0.1)) < 1e-6); keys(&mut e, g, "a"); let a = hear(&mut e, g, 0.2); assert!(loud(&a) > 0.1 && peak(&a) < 3.0, "{k} {}", loud(&a)); hear(&mut e, g, 0.8); let b = loud(&hear(&mut e, g, 0.2)); assert!(b < loud(&a) * 0.02, "{k}: {b}"); }
    let v = play("bell_grid", "kind='bar', ring=20", "a", 0.1, 0.5); assert!(tone(&v, c(0.0)) > 0.3 && tone(&v, 2.756 * c(0.0)) > 0.1 && tone(&v, 2.0 * c(0.0)) < 0.01);
    let (mut e, g) = one("bell_grid", "ring=30, bright=1", "k = me.create('clock_grid', 'k', rate='1/32')\nm.connect(k, 1)"); hear(&mut e, g, 3.0); assert!(peak(&hear(&mut e, g, 1.0)) < 8.0);
}
#[test] fn pipes_are_in_tune() {
    for kind in ["open", "closed"] { for bright in [0.1, 0.5, 1.0] { for key in ["a", "k"] { for semis in [-24, 0, 12] {
        let v = play("pipe_grid", &format!("kind='{kind}', bright={bright}, semis={semis}, air=0.1"), key, 0.6, 0.6); let f = c(semis as f32 + if key == "k" { 12.0 } else { 0.0 }); let l = loud(&v); assert!(l > 0.1 && peak(&v) < 2.5, "{kind} {bright} {f}: {l}"); assert!(cents_off(&v, f).abs() < 12.0, "{kind} {bright} {f}: {} cents", cents_off(&v, f)); let top = (-12..=12).map(|k| tone(&v, f * (k as f32 / 1200.0).exp2())).fold(0.0, f32::max); assert!(top > 0.4, "{kind} {bright} {f}: {top}");
    } } } }
    let (mut e, g) = one("pipe_grid", "", ""); keys(&mut e, g, "a"); hear(&mut e, g, 0.5); keys(&mut e, g, ""); hear(&mut e, g, 1.0); assert!(loud(&hear(&mut e, g, 0.2)) < 0.002);
}
#[test] fn drums_hit_and_fade() {
    // How often a sound crosses zero tells low drums from high ones.
    let busy = |v: &[f32]| v.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count(); let mut all = vec![];
    for k in ["kick", "snare", "hat", "clap", "tom"] { let (mut e, g) = one("drum_grid", &format!("kind='{k}', decay=0.3"), ""); assert!(peak(&hear(&mut e, g, 0.1)) < 1e-6); keys(&mut e, g, "a"); let a = hear(&mut e, g, 0.1); assert!(loud(&a) > 0.05 && peak(&a) < 3.0, "{k}: {} {}", loud(&a), peak(&a)); hear(&mut e, g, 0.4); assert!(loud(&hear(&mut e, g, 0.1)) < loud(&a) * 0.02, "{k} fades"); all.push(busy(&a)); }
    assert!(all[0] < all[1] && all[1] < all[2] && all[4] < all[1], "{all:?}"); let (mut e, g) = one("drum_grid", "decay=2, snap=0, tone=0", ""); keys(&mut e, g, "a"); hear(&mut e, g, 0.3); let v = hear(&mut e, g, 0.5); assert!(tone(&v, 48.0) > 0.2, "{}", tone(&v, 48.0));
}
#[test] fn the_sub_is_lower() { for (k, down) in [("sine", 1), ("triangle", 2), ("square", 1), ("square", 2)] { let v = play("sub_grid", &format!("kind='{k}', down={down}, level=1"), "k", 0.1, 0.5); let f = c(12.0 - 12.0 * down as f32); assert!(tone(&v, f) > 0.75 && tone(&v, f * 2.0) < 0.02, "{k} {down}: {}", tone(&v, f)); } }
#[test] fn dust_falls() {
    let pops = |d: f32| { let v = play("crackle_grid", &format!("density={d}, hiss=0, size=0.2, tone=1"), "", 0.0, 4.0); assert!(peak(&v) < 1.5); let mut n = 0; let mut rest = 0; for x in &v { if x.abs() > 0.03 { if rest == 0 { n += 1; } rest = 240; } else if rest > 0 { rest -= 1; } } n }; let (a, b, z) = (pops(5.0), pops(50.0), pops(0.0)); assert!((8..=32).contains(&a) && (110..=250).contains(&b) && z == 0, "{a} {b} {z}");
}
#[test] fn walks_wander_within_their_range() {
    let v = play("random_walk_grid", "speed=5, range=0.5", "", 0.0, 6.0); assert!(peak(&v) <= 0.5001 && loud(&v) > 0.05 && jump(&v) < 0.02, "{} {}", loud(&v), jump(&v)); let one_sided = play("random_walk_grid", "speed=5, both=0", "", 0.0, 3.0); assert!(one_sided.iter().all(|x| (-1e-4..=1.0001).contains(x)));
    let slow = play("random_walk_grid", "speed=0.05", "", 0.0, 1.0); assert!(slow.iter().fold(f32::MIN, |a, x| a.max(*x)) - slow.iter().fold(f32::MAX, |a, x| a.min(*x)) < 0.8, "a slow walk stays near");
    // With a clock it rests between beats.
    let (mut e, g) = one("random_walk_grid", "step=0.5", "k = me.create('clock_grid', 'k', rate='1/8')\nm.connect(k, 0)"); let v = hear(&mut e, g, 2.0); assert!((0..8).all(|b| (v[b * 12000 + 3000] - v[b * 12000 + 11000]).abs() < 1e-3)); assert!((0..7).any(|b| (v[b * 12000 + 11000] - v[b * 12000 + 23000]).abs() > 0.05));
}
#[test] fn random_gates_keep_their_rate() {
    let v = play("random_gates_grid", "rate=20, length=0.01", "", 0.0, 10.0); let n = gates(&v); assert!((160..=240).contains(&n), "{n}"); let at = |v: &[f32]| { let k: Vec<usize> = v.windows(2).enumerate().filter(|(_, w)| w[0] < 0.5 && w[1] > 0.5).map(|(k, _)| k).collect(); let d: Vec<f32> = k.windows(2).map(|w| (w[1] - w[0]) as f32).collect(); let m = d.iter().sum::<f32>() / d.len() as f32; (d.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / d.len() as f32).sqrt() / m }; assert!(at(&v) > 0.6, "uneven: {}", at(&v));
    let v = play("random_gates_grid", "rate=20, length=0.01, even=1", "", 0.0, 2.0); assert!(at(&v) < 0.01); assert!((v.iter().sum::<f32>() / gates(&v) as f32 - 480.0).abs() < 13.0, "gate length");
    let v = play("random_gates_grid", "rate=10, length=2", "", 0.0, 4.0); assert!((25..=58).contains(&gates(&v)), "long gates still close before the next: {}", gates(&v));
}
#[test] fn smooth_noise_is_smooth() {
    let v = play("smooth_noise_grid", "speed=2, character=0", "", 0.0, 8.0); assert!(peak(&v) <= 1.0 && loud(&v) > 0.2 && jump(&v) < 2.0 * 2.0 * 1.9 * DT * 1.1, "{} {}", loud(&v), jump(&v)); let rough = play("smooth_noise_grid", "speed=2, character=1", "", 0.0, 8.0); let path = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>(); assert!(path(&rough) > path(&v) * 2.0);
    let (mut e, g) = one("smooth_noise_grid", "wide=1", ""); hear(&mut e, g, 0.5); let Out::Signal(s) = e.output(g, 0) else { panic!() }; assert!((s.ch[0].v[0] - s.ch[1].v[0]).abs() > 1e-3);
}
/// How long one sample of one voice takes. Test builds are much slower than the real thing, so the limits are loose.
#[test] fn modules_are_light() {
    let n = Now { note: Note { pitch: 0.0, gate: 1.0, vel: 1.0 }, beat: 0.0, beats: 0.5, ext: [0.0; 2], seed: 5 };
    for (d, k) in defs().iter().zip(TABLE) { assert_eq!(d.ty, k.ty, "same order"); let p: Vec<f32> = d.params.iter().map(|p| match &p.default { Value::Num(x) => *x as f32, _ => 0.0 }).collect(); let mut m = (k.make)(); let mut o = [[0.0; 2]; OUTS]; let i = [In::default(); INS]; m.tick(&n, &p, &i, &mut o); let t = std::time::Instant::now(); let mut s = 0.0; for _ in 0..96000 { m.tick(&n, &p, &i, &mut o); s += o[0][0]; } let q = t.elapsed().as_secs_f32() / 96000.0 * 1e9; println!("{}: {q:.0} ns", d.ty); assert!(q < 3000.0 && s.is_finite(), "{}: {q}", d.ty); }
}
