use super::*;
use crate::{engine::Engine, graph::*};
pub fn eng() -> Engine { let mut e = Engine::new(crate::gpu::Gpu::headless().expect("GPU")); e.offline = true; e }
/// A LoomenGrid called 'g' with the modules a script puts in it.
pub fn grid(src: &str) -> (Engine, NodeId) { let mut e = eng(); let g = e.g.create(ROOT, "loomengrid", Some("g"), [0.0; 2]).unwrap(); e.g.nodes.get_mut(&g).unwrap().set("level", Value::Num(1.0)); e.run(g, src).unwrap(); (e, g) }
pub fn keys(e: &mut Engine, g: NodeId, k: &str) { e.input.playing = Some(g); e.input.keys = k.chars().map(|c| c.to_string()).collect(); }
pub fn hear(e: &mut Engine, id: NodeId, sec: f32) -> Vec<f32> { let mut v = vec![]; for _ in 0..(sec * 60.0) as usize { e.step(1.0 / 60.0); let Out::Signal(s) = e.output(id, 0) else { panic!("{:?}", e.error(id)) }; assert_eq!(e.error(id), None); v.extend_from_slice(&s.ch[0].v); e.finish(); } v }
pub fn loud(v: &[f32]) -> f32 { (v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32).sqrt() }
/// Strength of one frequency in a sound.
pub fn tone(v: &[f32], hz: f32) -> f32 { let (mut a, mut b) = (0.0f64, 0.0f64); for (i, x) in v.iter().enumerate() { let w = (i as f64 * hz as f64 / RATE as f64) * std::f64::consts::TAU; let h = 0.5 - 0.5 * (i as f64 / v.len() as f64 * std::f64::consts::TAU).cos(); a += w.cos() * *x as f64 * h; b += w.sin() * *x as f64 * h; } ((a * a + b * b).sqrt() * 4.0 / v.len() as f64) as f32 }
pub const OUT: &str = "o = me.create('output_grid', 'out', level=1)\n";

#[test] fn waves_are_in_tune() {
    for (k, least) in [("sine", 0.9), ("triangle", 0.7), ("saw", 0.5), ("pulse", 1.0)] {
        let (mut e, g) = grid(&format!("{OUT}a = me.create('oscillator_grid', 'a', kind='{k}', semis=-3)\no.connect(a)")); keys(&mut e, g, "k"); hear(&mut e, g, 0.1); let v = hear(&mut e, g, 1.0);
        let (at, off) = (tone(&v, 440.0), tone(&v, 452.0)); assert!(at > least && off < at * 0.02, "{k}: {at} {off}"); assert!(v.iter().sum::<f32>().abs() / (v.len() as f32) < 0.01, "{k} leans to one side");
        // Nothing between the overtones, where a crude wave would fold back.
        if k == "saw" { for h in [20.3, 33.7, 41.2] { assert!(tone(&v, 440.0 * h) < 0.004, "{h}: {}", tone(&v, 440.0 * h)); } }
    }
}
#[test] fn the_first_patch_plays_only_while_a_key_is_down() {
    let (mut e, g) = grid(STARTER); assert!(loud(&hear(&mut e, g, 0.3)) < 1e-5); keys(&mut e, g, "a"); let on = hear(&mut e, g, 0.5); assert!(loud(&on) > 0.05 && on.iter().all(|x| x.abs() < 1.5), "{}", loud(&on));
    keys(&mut e, g, ""); hear(&mut e, g, 4.0); assert!(loud(&hear(&mut e, g, 0.3)) < 0.002); keys(&mut e, g, "a"); e.input.playing = None; assert!(loud(&hear(&mut e, g, 0.3)) < 0.002, "another window has the keyboard");
}
#[test] fn chords_and_single_voices() {
    let s = format!("{OUT}a = me.create('oscillator_grid', 'a')\nv = me.create('multiply_grid', 'v')\ne = me.create('adsr_grid', 'e', sustain=1, release=0.02)\nv.connect(a, 0)\nv.connect(e, 1)\no.connect(v)"); let c = |n: f32| hz(n / 12.0);
    let (mut e, g) = grid(&s); e.g.nodes.get_mut(&g).unwrap().set("voices", Value::Num(4.0)); keys(&mut e, g, "adg"); hear(&mut e, g, 0.1); let v = hear(&mut e, g, 1.0); for n in [0.0, 4.0, 7.0] { assert!(tone(&v, c(n)) > 0.9, "{n}: {}", tone(&v, c(n))); } assert!(tone(&v, c(2.0)) < 0.02);
    let (mut e, g) = grid(&s); keys(&mut e, g, "a"); hear(&mut e, g, 0.1); keys(&mut e, g, "ag"); hear(&mut e, g, 0.1); let v = hear(&mut e, g, 0.5); assert!(tone(&v, c(7.0)) > 0.9 && tone(&v, c(0.0)) < 0.05, "the newest key wins");
    keys(&mut e, g, "a"); hear(&mut e, g, 0.1); assert!(tone(&hear(&mut e, g, 0.5), c(0.0)) > 0.9, "and the older one returns"); keys(&mut e, g, ""); hear(&mut e, g, 0.2); assert!(loud(&hear(&mut e, g, 0.2)) < 0.01);
}
#[test] fn wires_may_go_round() {
    let (mut e, g) = grid(&format!("{OUT}v = me.create('value_grid', 'v', value=1)\na = me.create('add_grid', 'a')\ns = me.create('scale_grid', 's', mul=0.5)\na.connect(v, 0)\ns.connect(a)\na.connect(s, 1)\no.connect(a)"));
    let v = hear(&mut e, g, 0.2); assert!((v.last().unwrap() - 2.0).abs() < 0.02, "1 + 1/2 + 1/4 ... is 2: {:?}", v.last()); let s = e.g.resolve(g, "s").unwrap(); assert!((loud(&hear(&mut e, s, 0.1)) - 1.0).abs() < 0.01, "a module shows its own output");
    e.run(g, "op('s').par.mul = 3").unwrap(); let v = hear(&mut e, g, 0.5); assert!(v.iter().all(|x| x.is_finite()), "a runaway loop starts again");
    assert!(e.run(ROOT, "op('/').create('oscillator_grid')").unwrap_err().contains("LoomenGrid")); assert!(e.run(ROOT, "a = op('/').create('blur', 'a')\nb = op('/').create('blur', 'b')\na.connect(b)\nb.connect(a)").unwrap_err().contains("loop"));
}
#[test] fn every_module_makes_sense() {
    for d in crate::ops::all().iter().filter(|d| d.family == G) {
        let (mut e, g) = grid(&format!("{OUT}a = me.create('oscillator_grid', 'src', kind='saw')\nc = me.create('clock_grid', 'clk', rate='1/16')\nm = me.create('{}', 'm')\no.connect(m)", d.ty));
        for (k, p) in d.pins.iter().enumerate() { if d.ty == "compare_grid" && k > 0 { continue; } let from = if matches!(*p, "gate" | "clock" | "pluck") { "clk" } else if matches!(*p, "pitch" | "signal" | "cutoff" | "speed" | "restart") { continue } else { "src" }; e.run(g, &format!("op('m').connect(op('{from}'), {k})")).unwrap(); }
        keys(&mut e, g, "a"); let v = hear(&mut e, g, 0.6); assert!(v.iter().all(|x| x.is_finite() && x.abs() < 12.0), "{}", d.ty); let m = e.g.resolve(g, "m").unwrap(); let l = loud(&hear(&mut e, m, 0.5));
        // Silence is right for some: the note is C, which is pitch 0; both inputs carry the same saw, so nothing is left between them;
        // a steady tone has one hit only, long gone; and the sum of a fast wave stays near 0.
        if ![super::more::voices::QUIET, super::more::colours::QUIET, super::more::players::QUIET, super::more::motions::QUIET, super::more::halls::QUIET].concat().contains(&d.ty) && !matches!(d.ty, "outside_grid" | "notes_grid" | "transpose_grid" | "quantize_grid" | "pitch_scale_grid" | "chord_grid" | "scale_custom_grid" | "delay_note_grid" | "detect_pitch_grid" | "subtract_grid" | "modulo_grid" | "transient_grid" | "integrate_grid") { assert!(l > 0.01, "{} is silent", d.ty); }
        let Out::Signal(s) = e.output(m, 0) else { panic!() }; assert_eq!(s.ch.len(), d.outs.len().max(2), "{}", d.ty); assert_eq!(e.g.out_count(m), d.outs.len());
    }
}
#[test] fn filters_filter() {
    for (ty, set) in [("filter_grid", "cutoff=300, reso=0"), ("ladder_grid", "cutoff=300, reso=0")] {
        let s = |semis: i32| format!("{OUT}a = me.create('oscillator_grid', 'a', semis={semis})\nf = me.create('{ty}', 'f', {set})\nf.connect(a)\no.connect(f)");
        let (mut e, g) = grid(&s(-12)); hear(&mut e, g, 0.2); let low = loud(&hear(&mut e, g, 0.3)); let (mut e, g) = grid(&s(36)); hear(&mut e, g, 0.2); let high = loud(&hear(&mut e, g, 0.3)); assert!(low > 0.4 && high < low * 0.05, "{ty}: {low} {high}");
    }
    // At full resonance the ladder sings at its cutoff, and never runs away.
    let (mut e, g) = grid(&format!("{OUT}n = me.create('noise_grid', 'n')\nq = me.create('scale_grid', 'q', mul=0.02)\nq.connect(n)\nf = me.create('ladder_grid', 'f', cutoff=1000, reso=1.1)\nf.connect(q)\no.connect(f)")); hear(&mut e, g, 0.5); let v = hear(&mut e, g, 0.5); assert!(v.iter().all(|x| x.abs() < 2.0) && loud(&v) > 0.1, "{}", loud(&v)); assert!(tone(&v, 1000.0) + tone(&v, 990.0) + tone(&v, 980.0) + tone(&v, 1010.0) > 0.1);
}
pub fn gates(v: &[f32]) -> usize { v.windows(2).filter(|w| w[0] < 0.5 && w[1] > 0.5).count() + (v[0] > 0.5) as usize }
#[test] fn rhythms_keep_time() {
    // At 120 beats a minute a bar lasts two seconds.
    for (m, n) in [("m = me.create('clock_grid', 'm', rate='1/8')", 8), ("m = me.create('euclid_grid', 'm', hits=5, steps=16)", 5), ("m = me.create('divide_grid', 'm', by=4)", 4), ("m = me.create('chance_grid', 'm', chance=1)\nm.connect(me.create('clock_grid', 'c', rate='1/4'))", 4), ("s = me.create('steps_grid', 's', g2=0, g4=0)\nm = me.create('add_grid', 'm')\nm.connect(s, 0, 1)", 12)] {
        let (mut e, g) = grid(&format!("{OUT}{m}\no.connect(m)")); let v = hear(&mut e, g, 2.0); assert_eq!(gates(&v), n, "{m}");
    }
    let (mut e, g) = grid(&format!("{OUT}s = me.create('steps_grid', 's', steps=2, n1=0, n2=12)\no.connect(s)")); let v = hear(&mut e, g, 0.24); assert!(v[100].abs() < 1e-4 && (v[7000] - 1.0).abs() < 0.01, "an octave up on the second step");
    let (mut e, g) = grid(&format!("{OUT}q = me.create('quantize_grid', 'q', scale='major')\nv = me.create('value_grid', 'v', value={})\nq.connect(v)\no.connect(q)", 3.4 / 12.0)); assert!((hear(&mut e, g, 0.1).last().unwrap() * 12.0 - 4.0).abs() < 0.01);
}
#[test] fn outside_signals_and_saving() {
    let (mut e, g) = grid(&format!("{OUT}k = me.create('constant_signal', 'k', value0=0.25)\ni = me.create('outside_grid', 'i', scale=2)\ni.connect(k)\no.connect(i)")); assert!((hear(&mut e, g, 0.1).last().unwrap() - 0.5).abs() < 0.01);
    e.run(g, "s = me.create('steps_grid', 's')\nx = me.create('oscillator_grid', 'x')\nx.connect(s, 2, 1)").unwrap(); e.g.kit = Kit::Grid; let (h, w) = Graph::load(&e.g.save()).unwrap(); assert!(w.is_empty(), "{w:?}"); assert_eq!(h.kit, Kit::Grid);
    let x = h.resolve(ROOT, "/g/x").unwrap(); assert_eq!(h.nodes[&x].inputs[2].unwrap().out, 1); assert_eq!(h.save(), e.g.save());
    let old = r#"{"format": 1, "timeline": {"fps": 60.0, "start": 1, "end": 600, "looping": true, "bpm": 120.0}, "nodes": []}"#; assert_eq!(Graph::load(old).unwrap().0.kit, Kit::Designer, "older projects are visual"); let n = e.g.save().replace("  \"kit\": \"grid\",\n", ""); assert!(!n.contains("kit")); assert_eq!(Graph::load(&n).unwrap().0.kit, Kit::Grid, "or whatever is in them"); let p = e.g.save().replace("loomengrid", "petgrid"); let (h, w) = Graph::load(&p).unwrap(); assert!(w.is_empty()); assert_eq!(h.nodes[&g].ty.ty, "loomengrid", "the old name still opens");
}
#[test] fn eight_voices_leave_time_to_spare() {
    let (mut e, g) = grid(STARTER); e.g.nodes.get_mut(&g).unwrap().set("voices", Value::Num(8.0)); keys(&mut e, g, "adghkl"); hear(&mut e, g, 0.2); let t = std::time::Instant::now(); hear(&mut e, g, 2.0); let s = t.elapsed().as_secs_f32() / 2.0; println!("load {:.1}%", s * 100.0); assert!(s < 0.6, "{s}");
}
#[test] fn the_add_menu_follows_the_project() {
    let d = |t: &str| crate::ops::find(t).unwrap(); let o = |k: Kit, t: &str, i: bool| k.offers(d(t), i);
    assert!(o(Kit::Designer, "blur", false) && !o(Kit::Designer, "loomengrid", false)); assert!(!o(Kit::Grid, "blur", false) && o(Kit::Grid, "loomengrid", false) && o(Kit::Grid, "adsr_grid", true)); assert!(o(Kit::Both, "blur", false) && o(Kit::Both, "loomengrid", false) && !o(Kit::Both, "adsr_grid", false) && o(Kit::Both, "adsr_grid", true) && o(Kit::Both, "lfo", true));
}
/// Any number of cores gives the same sound to the last bit: with chords, circles of wires, and modules that hear all voices.
#[test] fn many_cores_sound_like_one() {
    let mut s = format!("{OUT}c = me.create('clock_grid', 'clk', rate='1/16')\nm = me.create('mixer_grid', 'm')\no.connect(m)\n");
    for k in 0..6 { s += &format!("a = me.create('oscillator_grid', 'a{k}', kind='saw', semis={k})\nf = me.create('filter_grid', 'f{k}', cutoff=900)\nx = me.create('add_grid', 'x{k}')\ny = me.create('freq_shift_grid', 'y{k}', hertz=3)\nz = me.create('scale_grid', 'z{k}', mul=0.4)\nd = me.create('delay_grid', 'd{k}', seconds=0.03)\nn = me.create('dice_grid', 'n{k}')\nn.connect(c)\nx.connect(a, 0)\nx.connect(z, 1)\nf.connect(x, 0)\nf.connect(n, 1)\ny.connect(f)\nz.connect(y)\nd.connect(f)\nm.connect(d, {k})\n"); }
    let play = |crew: usize| { let (mut e, g) = grid(&s); e.g.nodes.get_mut(&g).unwrap().set("voices", Value::Num(3.0)); e.step(1.0 / 60.0); let _ = e.output(g, 0);
        e.rt.get_mut(&g).unwrap().state.as_mut().unwrap().downcast_mut::<Grid>().unwrap().plan.crew = Some(crew);
        keys(&mut e, g, "adg"); let mut v = hear(&mut e, g, 0.7); keys(&mut e, g, "f"); v.extend(hear(&mut e, g, 0.7)); v };
    let one = play(1); assert!(loud(&one) > 0.01); for crew in [2, 8] { let many = play(crew); assert!(one.iter().zip(&many).all(|(a, b)| a.to_bits() == b.to_bits()) && one.len() == many.len(), "{crew} cores"); }
}
