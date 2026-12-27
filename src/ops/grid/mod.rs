//! LoomenGrid: a modular synthesizer inside one component. The component runs all its modules together, one sample at a
//! time, so wires may go round in circles. Modules only hand out what the component worked out for them.
use super::*;
use crate::data::*;
use crate::engine::Engine;
use crate::graph::NodeId;
use crate::io;
use std::collections::HashMap;
#[macro_use] mod dsp;
use dsp::*;
/// Links module types to their sound: type, struct, and whether it hears all voices together.
macro_rules! table { ($($ty:literal $t:ident $once:literal),* $(,)?) => { pub const TABLE: &[Kind_] = &[$(Kind_ { ty: $ty, make: || Box::new($t::default()), once: $once }),*]; } }
/// Further modules, one file for each area.
mod more { use super::*; pub mod effects; pub mod envelopes; pub mod logic; pub mod phase; pub mod sources; }

const G: Family = Family::Grid;
/// What a new LoomenGrid contains, so that it plays right away.
pub const STARTER: &str = include_str!("starter.py");
/// Computer keys from C upwards, laid out like a piano.
pub const KEYS: [&str; 16] = ["a", "w", "s", "e", "d", "f", "t", "g", "y", "h", "u", "j", "k", "o", "l", "p"];

struct Voice { note: Note, key: Option<u32>, dip: bool, quiet: f32, born: u64 }
impl Default for Voice { fn default() -> Self { Voice { note: Note::default(), key: None, dip: false, quiet: 1e9, born: 0 } } }
struct Module {
    id: NodeId, make: fn() -> Box<dyn Dsp>, once: bool, thru: bool, is_out: bool, dsp: Vec<Box<dyn Dsp>>,
    /// Where each input comes from: module and output.
    from: [Option<(usize, usize)>; INS], old: Vec<f32>, new: Vec<f32>, glide: Vec<bool>, ext: Option<Arc<Signal>>, /// Text parameters by number, and what went wrong with them.
    texts: Vec<(usize, String)>, told: usize, wrong: Option<String>, outs: usize, block: Vec<Vec<St>>,
}
#[derive(Default)] pub struct Grid { shape: u64, mods: Vec<Module>, voices: Vec<Voice>, held: Vec<(u32, f32, f32)>, wires: Vec<[St; OUTS]>, beat: f64, count: u64, slice: signal::Slice, midi: Option<io::MidiIn>, midi_key: Option<String>, midi_err: Option<String> }

/// Everything the sound engine needs to know about a module type.
pub struct Kind_ { ty: &'static str, make: fn() -> Box<dyn Dsp>, once: bool }
table! { "notes_grid" Notes false, "outside_grid" Outside false, "output_grid" Speaker false, "oscillator_grid" Osc false, "swarm_grid" Swarm false, "noise_grid" Noise false, "string_grid" Strings false, "lfo_grid" Lfo false,
    "adsr_grid" Adsr false, "pluck_grid" Pluck false, "follower_grid" Follow false, "filter_grid" Filter false, "ladder_grid" Ladder false, "comb_grid" Comb false, "drive_grid" Drive false, "crush_grid" Crush false,
    "mixer_grid" Mix false, "multiply_grid" Mul false, "add_grid" Add false, "scale_grid" Scale false, "value_grid" Fixed false, "pan_grid" Pan false, "blend_grid" Blend false, "slew_grid" Slew false, "hold_grid" Hold false,
    "transpose_grid" Transpose false, "quantize_grid" Quantize false, "compare_grid" Compare false, "logic_grid" Logic false, "clock_grid" Clock false, "steps_grid" Steps false, "euclid_grid" Euclid false, "chance_grid" Chance false,
    "divide_grid" Divide false, "dice_grid" Dice false, "delay_grid" Delay true, "reverb_grid" Reverb true, "chorus_grid" Chorus true, "voices_grid" Sum true }

/// How a module type sounds. Every file of modules has its own table.
fn kind(ty: &str) -> &'static Kind_ { [TABLE, more::phase::TABLE, more::sources::TABLE, more::envelopes::TABLE, more::effects::TABLE, more::logic::TABLE].into_iter().flatten().find(|k| k.ty == ty).unwrap_or_else(|| panic!("{ty} is in no table")) }
/// Starts the definition of a module: type, group in the add menu, help, and names of its inputs and outputs.
pub fn define(ty: &'static str, group: &'static str, help: &'static str, ins: &'static [&'static str], outs: &'static [&'static str]) -> OpDef { assert!(ins.len() <= INS && outs.len() <= OUTS && !outs.is_empty()); let mut d = def(G, ty, group, help, module).ins(0, ins.len()).always(); d.pins = ins; d.outs = outs; d }
/// Input 1 of a module that listens outside carries an ordinary signal; every other wire stays inside the grid.
fn sources(e: &Engine, id: NodeId, at: &HashMap<NodeId, usize>) -> [Option<(usize, usize)>; INS] { let mut f = [None; INS]; if let Some(n) = e.g.get(id) { for (k, w) in n.inputs.iter().take(INS).enumerate() { if let Some(w) = w { f[k] = at.get(&w.node).map(|m| (*m, w.out)); } } } f }
/// Orders modules so that each comes after what feeds it. A wire that closes a circle arrives one sample late.
fn order(e: &Engine, ids: &[NodeId]) -> Vec<NodeId> {
    let (mut out, mut seen) = (vec![], std::collections::HashSet::new());
    for start in ids { let mut stack = vec![(*start, 0usize)]; if !seen.insert(*start) { continue; }
        while let Some((n, k)) = stack.pop() { let w = &e.g.nodes[&n].inputs; if k < w.len() { stack.push((n, k + 1)); if let Some(w) = w[k] && ids.contains(&w.node) && seen.insert(w.node) { stack.push((w.node, 0)); } } else { out.push(n); } } }
    out
}

impl Grid {
    fn build(&mut self, e: &Engine, me: NodeId, voices: usize) {
        let ids: Vec<NodeId> = e.g.nodes[&me].children.iter().copied().filter(|k| e.g.nodes[k].family() == G).collect();
        let mut h = vec![voices as u64]; for i in &ids { let n = &e.g.nodes[i]; h.push(*i as u64); h.push(crate::gpu::hash(n.ty.ty)); h.push(n.bypass as u64); for w in &n.inputs { h.push(w.map_or(0, |w| (w.node as u64) << 8 | w.out as u64 | 1 << 60)); } }
        let shape = crate::gpu::hash(&h); if shape == self.shape && self.voices.len() == voices { return; } self.shape = shape;
        if self.voices.len() != voices { self.voices.clear(); self.voices.resize_with(voices, Voice::default); self.held.clear(); }
        // Modules that stay keep ringing; only new ones start from silence.
        let mut old: HashMap<NodeId, Module> = std::mem::take(&mut self.mods).into_iter().map(|m| (m.id, m)).collect();
        let ids = order(e, &ids); let at: HashMap<NodeId, usize> = ids.iter().enumerate().map(|(k, i)| (*i, k)).collect();
        for id in &ids {
            let n = &e.g.nodes[id]; let k = kind(n.ty.ty);
            let mut m = old.remove(id).unwrap_or_else(|| Module { id: *id, make: k.make, once: k.once, thru: false, is_out: n.ty.ty == "output_grid", dsp: vec![], from: [None; INS], old: vec![], new: vec![], glide: n.ty.params.iter().map(|p| matches!(p.kind, Kind::Float { .. })).collect(), ext: None, texts: vec![], told: 0, wrong: None, outs: n.ty.outs.len().max(1), block: vec![] });
            m.thru = n.bypass; m.from = sources(e, *id, &at); m.dsp.resize_with(if k.once { 1 } else { voices }, k.make); m.told = m.told.min(m.dsp.len()); self.mods.push(m);
        }
        self.wires = vec![[[0.0; 2]; OUTS]; self.mods.len() * voices];
    }
    /// Turns the keys that are down now into voices that start and stop. The newest key comes last.
    fn play(&mut self, now: Vec<(u32, f32, f32)>, legato: bool) {
        let one = self.voices.len() == 1; let old = std::mem::replace(&mut self.held, now); let now = &self.held;
        for v in &mut self.voices { let Some(k) = v.key else { continue }; if now.iter().any(|n| n.0 == k) { continue; }
            // A single voice falls back to a key that is still down.
            match now.last().filter(|n| one && old.iter().any(|o| o.0 == n.0)) { Some(n) => { v.key = Some(n.0); v.note.pitch = n.1; v.dip = !legato; } None => { v.key = None; v.note.gate = 0.0; v.quiet = 0.0; } }
        }
        for &(k, pitch, vel) in now.iter().filter(|n| !old.iter().any(|o| o.0 == n.0)) {
            self.count += 1; let i = (0..self.voices.len()).min_by_key(|i| { let v = &self.voices[*i]; (v.key.is_some(), v.born) }).unwrap_or(0); let v = &mut self.voices[i];
            v.dip = v.note.gate > 0.5 && !(one && legato); v.note = Note { pitch, gate: 1.0, vel }; v.key = Some(k); v.born = self.count; v.quiet = 0.0;
        }
    }
    fn run(&mut self, n: usize, bpm: f64) -> [Vec<f32>; 2] {
        let nv = self.voices.len(); let mut out = [vec![0.0; n], vec![0.0; n]]; let per = bpm / 60.0 * DT as f64;
        for m in &mut self.mods { m.block = vec![Vec::with_capacity(n); m.outs]; if m.old.len() != m.new.len() { m.old = m.new.clone(); } }
        let mut p = [0.0f32; 32];
        for s in 0..n {
            let t = (s + 1) as f32 / n as f32;
            for v in &mut self.voices { if v.note.gate < 0.5 { v.quiet += DT; } }
            for k in 0..self.mods.len() {
                let m = &mut self.mods[k]; let np = m.new.len().min(32);
                for i in 0..np { p[i] = if m.glide[i] { m.old[i] + (m.new[i] - m.old[i]) * t } else { m.new[i] }; }
                let ext = m.ext.as_ref().map_or([0.0; 2], |x| [0usize, 1].map(|c| x.ch.get(c).or(x.ch.first()).and_then(|c| if x.sliced { c.v.get(s) } else { c.v.last() }).copied().unwrap_or(0.0)));
                let mut sum = [[0.0f32; 2]; OUTS];
                for v in 0..nv {
                    // Voices nobody plays rest, except the first, which sequencers use.
                    if v > 0 && self.voices[v].quiet > 12.0 { for o in &mut self.wires[k * nv + v] { *o = [0.0; 2]; } continue; }
                    if m.once && v > 0 { continue; }
                    let mut i = [In::default(); INS];
                    for (i, f) in i.iter_mut().zip(&m.from) { if let Some((a, b)) = f { i.on = true; i.v = if m.once { let mut x = [0.0; 2]; for w in 0..nv { let y = self.wires[a * nv + w][*b]; x[0] += y[0]; x[1] += y[1]; } x } else { self.wires[a * nv + v][*b] }; } }
                    let vo = &self.voices[v]; let mut note = vo.note; if vo.dip && s == 0 { note.gate = 0.0; }
                    let now = Now { note, beat: self.beat, beats: 60.0 / bpm, ext, seed: m.id.wrapping_mul(64) + v as u32 };
                    let mut o = [[0.0; 2]; OUTS]; if m.thru { o[0] = i[0].v; } else { m.dsp[v].tick(&now, &p[..np], &i, &mut o); }
                    // A module that blows up starts again instead of silencing everything after it.
                    if o.iter().flatten().any(|x| !x.is_finite() || x.abs() > 1e6) { o = [[0.0; 2]; OUTS]; m.dsp[v] = (m.make)(); for (k, s) in &m.texts { let _ = m.dsp[v].text(*k, s); } }
                    self.wires[k * nv + v] = o; for c in 0..OUTS { sum[c][0] += o[c][0]; sum[c][1] += o[c][1]; }
                }
                if m.is_out && !m.thru { out[0][s] += sum[0][0]; out[1][s] += sum[0][1]; } for (b, x) in m.block.iter_mut().zip(sum) { b.push(x); }
            }
            self.beat += per;
        }
        for v in &mut self.voices { v.dip = false; } for m in &mut self.mods { m.old = m.new.clone(); }
        out
    }
}

fn loomengrid(cx: &mut Cx) -> Res {
    let me = cx.id; let mut st: Box<Grid> = cx.take(); let voices = cx.i("voices").clamp(1, 16) as usize; st.build(cx.e, me, voices);
    for k in 0..st.mods.len() {
        let id = st.mods[k].id; let ty = cx.e.g.nodes[&id].ty; let mut v = Vec::with_capacity(ty.params.len());
        for (i, d) in ty.params.iter().enumerate() { let x = cx.e.param(id, i).unwrap_or_else(|_| cx.e.g.nodes[&id].params[i].value.clone()); v.push(match (&d.kind, &x) { (Kind::Menu(o), Value::Str(s)) => o.iter().position(|q| q == s).unwrap_or(0) as f32, _ => x.num() as f32 }); }
        let dir = cx.e.project_dir.clone(); let mut texts = vec![]; for (i, d) in ty.params.iter().enumerate() { if matches!(d.kind, Kind::Str | Kind::File) { let s = cx.e.param(id, i).map(|v| v.text()).unwrap_or_default(); texts.push((i, if d.kind == Kind::File && !s.is_empty() { dir.join(&s).to_string_lossy().into_owned() } else { s })); } }
        let m = &mut st.mods[k]; if texts != m.texts { m.texts = texts; m.told = 0; m.wrong = None; } if !m.texts.is_empty() { for v in &mut m.dsp[m.told..] { for (k, s) in &m.texts { if let Err(x) = v.text(*k, s) { m.wrong = Some(x); } } } m.told = m.dsp.len(); }
        st.mods[k].new = v;
        if ty.in_family == Some(Family::Signal) { let w = cx.e.g.nodes[&id].inputs.first().copied().flatten(); st.mods[k].ext = w.and_then(|w| if let Out::Signal(s) = cx.e.output(w.node, w.out) { Some(s) } else { None }); }
    }
    // The keys of the computer play only while this grid is open on screen.
    let shift = cx.i("octave") as f32; let mut down = vec![];
    if cx.b("keys") && cx.e.input.playing == Some(me) { for (i, k) in KEYS.iter().enumerate() { if cx.e.input.keys.contains(*k) { down.push((1000 + i as u32, i as f32 / 12.0 + shift, 0.8)); } } }
    if cx.b("midi") && !cx.e.offline {
        let d = cx.s("device"); if st.midi_key.as_ref() != Some(&d) { st.midi_key = Some(d.clone()); match io::MidiIn::open(&d) { Ok(m) => { st.midi = Some(m); st.midi_err = None; } Err(x) => { st.midi = None; st.midi_err = Some(x); } } }
        if let Some(m) = &st.midi { for (k, v) in m.values() { if v > 0.0 && let Some((_, n)) = k.split_once('n') && let Ok(n) = n.parse::<u32>() { down.push((n, (n as f32 - 60.0) / 12.0 + shift, v)); } } }
    } else { st.midi = None; st.midi_key = None; st.midi_err = None; }
    // Newly pressed keys go last, which is the one a single voice plays.
    down.sort_by_key(|d| st.held.iter().position(|h| h.0 == d.0).unwrap_or(usize::MAX)); st.play(down, cx.b("legato"));
    let n = st.slice.next(cx.e.abs_time, cx.e.dt); let bpm = cx.e.g.timeline.bpm.clamp(10.0, 999.0); let mut o = st.run(n, bpm);
    let level = cx.f("level").max(0.0); for x in o.iter_mut().flatten() { *x *= level * level; }
    let sounding = st.voices.iter().filter(|v| v.key.is_some()).count(); let (count, err) = (st.mods.len(), st.midi_err.clone()); cx.put(st); cx.info(format!("{count} modules, {sounding} of {voices} voices playing"));
    if cx.b("speaker") && !cx.e.offline { cx.e.audio.push(&o[0], &o[1], 1.0); if let Some(x) = cx.e.audio.error.clone() { return Err(x); } } if let Some(x) = err { return Err(x); }
    let [l, r] = o; Ok(Out::Signal(Arc::new(Signal { rate: RATE, sliced: true, ch: vec![Chan { name: "left".into(), v: l }, Chan { name: "right".into(), v: r }] })))
}
/// A module shows what the grid it sits in worked out.
fn module(cx: &mut Cx) -> Res {
    let (id, up) = (cx.id, cx.node().parent); if cx.e.g.nodes[&up].ty.ty != "loomengrid" { return Err("this module only works inside a LoomenGrid".into()); }
    cx.e.output(up, 0); let names = cx.ty.outs; let prev = cx.e.rt.get(&id).map(|r| r.out.clone()).unwrap_or_default();
    let Some(st) = cx.e.rt.get(&up).and_then(|r| r.state.as_ref()).and_then(|s| s.downcast_ref::<Grid>()) else { return Ok(prev) }; let Some(m) = st.mods.iter().find(|m| m.id == id) else { return Ok(prev) };
    if let Some(x) = &m.wrong { return Err(x.clone()); }
    let side = |b: &Vec<St>, k: usize| b.iter().map(|x| x[k]).collect::<Vec<f32>>();
    let ch = if names.len() > 1 { names.iter().zip(&m.block).map(|(n, b)| Chan { name: n.to_string(), v: side(b, 0) }).collect() } else { m.block.first().map(|b| vec![Chan { name: "left".into(), v: side(b, 0) }, Chan { name: "right".into(), v: side(b, 1) }]).unwrap_or_default() };
    Ok(Out::Signal(Arc::new(Signal { rate: RATE, sliced: true, ch })))
}

pub fn register(v: &mut Vec<OpDef>) {
    let mut d = def(Family::Component, "loomengrid", "Sound", "A modular synthesizer. Go inside with Enter, wire modules, and play with the keys A to P or a MIDI keyboard.", loomengrid).gives(Family::Signal).active()
        .tog("speaker", "Play out loud", true).f("level", "Level", 0.7, 0.0, 1.0).int("voices", "Voices", 1, 1, 16).tog("legato", "Glide between keys", false).int("octave", "Octave", 0, -4, 4).tog("keys", "Computer keys play", true).tog("midi", "MIDI keyboard", false).str("device", "Device contains", "");
    d.label = "LoomenGrid".into(); v.push(d);
    let m = define;
    let out: &[&str] = &["out"]; let sync = |d: OpDef| d.menu("sync", "Sync to tempo", SYNC);
    let rate: &str = &SYNC[5..];
    let (io, os, mo, fi, sh, mi, rh, sp) = ("In and out", "Sound sources", "Modulation", "Filters", "Shaping", "Mixing and math", "Rhythm and notes", "Space");
    v.extend([
        m("notes_grid", io, "The note being played: its pitch, whether the key is down, and how hard it was hit.", &[], &["pitch", "gate", "velocity"]).f("shift", "Octave shift", 0.0, -4.0, 4.0).f("glide", "Glide (s)", 0.0, 0.0, 2.0),
        m("outside_grid", io, "Brings an ordinary signal into the grid, such as an LFO, a slider or a song. Place the signal operator in here too.", &["signal"], out).takes(Family::Signal).f("scale", "Multiply", 1.0, -4.0, 4.0).f("offset", "Add", 0.0, -1.0, 1.0),
        m("output_grid", io, "What you hear, and what leaves the grid.", &["in"], out).f("level", "Level", 0.7, 0.0, 1.0).f("pan", "Pan", 0.0, -1.0, 1.0),
        m("oscillator_grid", os, "The basic tone. It follows the played note unless something is wired into pitch.", &["pitch", "bend", "restart"], out).menu("kind", "Wave", "sine triangle saw pulse").f("semis", "Semitones", 0.0, -36.0, 36.0).f("cents", "Fine tune", 0.0, -100.0, 100.0).f("width", "Pulse width", 0.5, 0.02, 0.98).f("depth", "Bend depth", 0.5, 0.0, 4.0),
        m("swarm_grid", os, "Seven saws slightly out of tune, spread from left to right.", &["pitch"], out).f("semis", "Semitones", 0.0, -36.0, 36.0).f("detune", "Detune (semitones)", 0.25, 0.0, 2.0).f("spread", "Width", 0.7, 0.0, 1.0),
        m("noise_grid", os, "Hiss, for wind, waves and drums.", &[], out).menu("kind", "Color", "white pink").tog("wide", "Different on each side", true),
        m("string_grid", os, "A plucked string. Each new note plucks it, or bow it by wiring sound into excite.", &["pitch", "pluck", "excite"], out).f("semis", "Semitones", 0.0, -36.0, 36.0).f("ring", "Rings for (s)", 3.0, 0.05, 20.0).f("bright", "Brightness", 0.6, 0.0, 1.0),
        sync(m("lfo_grid", mo, "A slow wave for moving other settings.", &["restart", "speed"], out).menu("kind", "Wave", "sine triangle saw square random smooth")).f("hertz", "Speed (Hz)", 1.0, 0.01, 30.0).f("depth", "Depth", 1.0, 0.0, 2.0).tog("both", "Swings below zero", true),
        m("adsr_grid", mo, "Shapes a note over time: attack, decay, sustain and release.", &["gate"], out).f("attack", "Attack (s)", 0.005, 0.0, 5.0).f("decay", "Decay (s)", 0.3, 0.0, 5.0).f("sustain", "Sustain", 0.6, 0.0, 1.0).f("release", "Release (s)", 0.3, 0.0, 8.0).f("touch", "Follow velocity", 0.0, 0.0, 1.0),
        m("pluck_grid", mo, "A quick rise and fall each time a gate opens, for plucks and drums.", &["gate"], out).f("attack", "Attack (s)", 0.001, 0.0, 2.0).f("decay", "Decay (s)", 0.25, 0.005, 8.0),
        m("follower_grid", mo, "How loud a sound is at the moment.", &["in"], out).f("rise", "Rise (s)", 0.01, 0.0, 1.0).f("fall", "Fall (s)", 0.2, 0.0, 3.0).f("gain", "Gain", 1.0, 0.0, 10.0),
        m("filter_grid", fi, "Clean filter: keeps the lows, a band, the highs, or cuts a notch.", &["in", "cutoff"], out).menu("kind", "Type", "lowpass bandpass highpass notch").f("cutoff", "Cutoff (Hz)", 1200.0, 20.0, 18000.0).f("reso", "Resonance", 0.2, 0.0, 1.0).f("depth", "Cutoff depth (octaves)", 3.0, -8.0, 8.0).f("track", "Follow the note", 0.0, 0.0, 1.0),
        m("ladder_grid", fi, "Warm low pass filter in the style of old synthesizers. It whistles by itself at full resonance.", &["in", "cutoff"], out).f("cutoff", "Cutoff (Hz)", 800.0, 20.0, 18000.0).f("reso", "Resonance", 0.4, 0.0, 1.1).f("drive", "Drive", 1.0, 0.1, 8.0).f("depth", "Cutoff depth (octaves)", 3.0, -8.0, 8.0).f("track", "Follow the note", 0.0, 0.0, 1.0),
        m("comb_grid", fi, "A tuned echo so short that it sounds like a note.", &["in", "pitch"], out).f("semis", "Semitones", 0.0, -36.0, 36.0).f("feedback", "Feedback", 0.8, -0.99, 0.99).f("mix", "Mix", 0.5, 0.0, 1.0),
        m("drive_grid", sh, "Distortion: soft, hard, folded or bent through a sine.", &["in"], out).menu("kind", "Type", "soft hard fold sine").f("amount", "Drive", 2.0, 0.0, 20.0).f("level", "Level", 0.7, 0.0, 2.0),
        m("crush_grid", sh, "Fewer bits and a lower sample rate, for a rough digital sound.", &["in"], out).f("bits", "Bits", 6.0, 1.0, 16.0).f("rate", "Sample rate (Hz)", 9000.0, 100.0, 48000.0),
        m("mixer_grid", mi, "Mixes up to six sounds.", &["1", "2", "3", "4", "5", "6"], out).f("g1", "Level 1", 0.7, 0.0, 2.0).f("g2", "Level 2", 0.7, 0.0, 2.0).f("g3", "Level 3", 0.7, 0.0, 2.0).f("g4", "Level 4", 0.7, 0.0, 2.0).f("g5", "Level 5", 0.7, 0.0, 2.0).f("g6", "Level 6", 0.7, 0.0, 2.0),
        m("multiply_grid", mi, "Multiplies two inputs: a volume control when input 2 is an envelope, a ring modulator when it is a sound.", &["a", "b"], out).f("gain", "Gain", 1.0, 0.0, 4.0),
        m("add_grid", mi, "Adds up to four inputs.", &["a", "b", "c", "d"], out),
        m("scale_grid", mi, "Multiplies by one number and adds another.", &["in"], out).f("mul", "Multiply", 0.5, -4.0, 4.0).f("add", "Add", 0.0, -2.0, 2.0),
        m("value_grid", mi, "A number that never changes by itself.", &[], out).f("value", "Value", 0.5, -1.0, 1.0),
        m("pan_grid", mi, "Places a sound between left and right.", &["in", "pan"], out).f("pan", "Pan", 0.0, -1.0, 1.0),
        m("blend_grid", mi, "Fades from input 1 to input 2.", &["a", "b", "blend"], out).f("blend", "Blend", 0.5, 0.0, 1.0),
        m("slew_grid", mo, "Slows down changes, for glides and soft edges.", &["in"], out).f("rise", "Rise (s)", 0.1, 0.0, 5.0).f("fall", "Fall (s)", 0.1, 0.0, 5.0),
        m("hold_grid", mo, "Remembers input 1 each time a gate opens.", &["in", "gate"], out),
        m("transpose_grid", rh, "Moves a pitch by octaves and semitones.", &["pitch"], out).f("octaves", "Octaves", 0.0, -4.0, 4.0).f("semis", "Semitones", 0.0, -12.0, 12.0),
        m("quantize_grid", rh, "Moves a pitch to the nearest note of a scale.", &["pitch"], out).menu("scale", "Scale", SCALES).int("root", "Root (0 = C)", 0, 0, 11),
        m("compare_grid", mi, "A gate that is on while input 1 is above input 2.", &["a", "b"], out).f("level", "Compare with", 0.0, -1.0, 1.0),
        m("logic_grid", rh, "Combines two gates.", &["a", "b"], out).menu("kind", "Type", "and or either not"),
        m("clock_grid", rh, "Steady gates in the tempo of the project.", &[], out).menu("rate", "Every", rate).f("length", "Gate length", 0.5, 0.01, 0.99).f("swing", "Swing", 0.0, 0.0, 0.9),
        (1..=8).fold((1..=8).fold(m("steps_grid", rh, "A melody of up to eight steps. Without a clock it runs in sixteenth notes.", &["clock", "restart"], &["pitch", "gate"]).int("steps", "Steps", 8, 1, 8), |d, k| d.f(&format!("n{k}"), &format!("Note {k} (semitones)"), [0.0, 3.0, 7.0, 10.0, 12.0, 10.0, 7.0, 3.0][k - 1], -24.0, 24.0)).page("Gates"), |d, k| d.tog(&format!("g{k}"), &format!("Step {k} plays"), true)),
        m("euclid_grid", rh, "Spreads hits as evenly as possible over a number of steps.", &["clock", "restart"], out).int("hits", "Hits", 5, 0, 32).int("steps", "Steps", 16, 1, 32).int("turn", "Rotate", 0, 0, 31),
        m("chance_grid", rh, "Lets some gates through and not others. The second output gets the rest.", &["gate"], &["yes", "no"]).f("chance", "Chance", 0.5, 0.0, 1.0),
        m("divide_grid", rh, "Lets every second, third or later gate through.", &["clock", "restart"], out).int("by", "Every", 2, 1, 64),
        m("dice_grid", rh, "A new random value each time a gate opens.", &["gate"], out).f("depth", "Depth", 1.0, 0.0, 2.0).tog("both", "Goes below zero", true),
        sync(m("delay_grid", sp, "Echoes, in time with the tempo if you like. Hears all voices together.", &["in"], out)).f("seconds", "Time (s)", 0.35, 0.001, 3.9).f("feedback", "Feedback", 0.45, 0.0, 1.05).f("tone", "Brightness", 0.6, 0.0, 1.0).tog("pingpong", "Side to side", true).f("mix", "Mix", 0.35, 0.0, 1.0),
        m("reverb_grid", sp, "The sound of a room or a hall. Hears all voices together.", &["in"], out).f("seconds", "Rings for (s)", 2.5, 0.1, 20.0).f("size", "Size", 1.0, 0.2, 2.0).f("damp", "Softness", 0.4, 0.0, 1.0).f("mix", "Mix", 0.3, 0.0, 1.0),
        m("chorus_grid", sp, "Thickens a sound with wavering copies. Hears all voices together.", &["in"], out).f("speed", "Speed (Hz)", 0.4, 0.01, 8.0).f("depth", "Depth", 0.5, 0.0, 1.0).f("mix", "Mix", 0.5, 0.0, 1.0),
        m("voices_grid", mi, "Adds all voices into one, for effects that should only run once.", &["in"], out).f("level", "Level", 1.0, 0.0, 2.0),
    ]);
    for d in [more::phase::defs(), more::sources::defs(), more::envelopes::defs(), more::effects::defs(), more::logic::defs()] { v.extend(d); }
}
#[cfg(test)] mod tests;
