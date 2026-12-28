//! Image operators that live: simulations and pictures with a memory. Each keeps its own textures, so nothing has to be looped by hand.
use super::*;
mod cells;
mod flows;
mod light;

const F16: TextureFormat = TextureFormat::Rgba16Float;
type Ins<'a> = [Option<&'a Tex>; 4];

/// Shared by every shader here. `ok` lets nothing hostile into a memory: one bad number would otherwise spread and stay for ever.
const LIB: &str = "
fn bad(c: vec4f) -> vec4<bool> { return (bitcast<vec4u>(c) & vec4u(0x7f800000u)) == vec4u(0x7f800000u); }
fn ok(c: vec4f) -> vec4f { return select(clamp(c, vec4f(0.0), vec4f(16.0)), vec4f(0.0), bad(c)); }
fn within(c: vec4f, m: f32) -> vec4f { return select(clamp(c, vec4f(-m), vec4f(m)), vec4f(0.0), bad(c)); }
// Cells are counted from the top left.
fn cell(uv: vec2f) -> vec2i { return vec2i(vec2f(uv.x, 1.0 - uv.y) * u.res); }
fn at(i: vec2i) -> vec4f { return textureLoad(prev, clamp(i, vec2i(0), vec2i(u.res) - 1), 0); }
fn wrap(i: vec2i) -> vec2i { let r = vec2i(u.res); return ((i % r) + r) % r; }
fn power(c: vec4f) -> f32 { return clamp(max(c.r, max(c.g, c.b)), 0.0, 1.0); }
fn pure(c: vec4f) -> vec3f { return clamp(c.rgb / max(power(c), 1e-3), vec3f(0.0), vec3f(16.0)); }
fn dice(i: vec2i, k: f32) -> vec3f { return hash3(vec3f(vec2f(i), k)); }
";

/// A pair of textures: the current state, and the one the next step is drawn into.
struct Field { now: Arc<Tex>, next: Arc<Tex> }
impl Field {
    fn new(cx: &Cx, d: (u32, u32)) -> Field { let t = || Arc::new(cx.e.gpu.texture(d.0, d.1, F16)); Field { now: t(), next: t() } }
    /// One step: `prev` is the state so far.
    fn step(&mut self, cx: &mut Cx, body: &str, extra: &[(&str, f32)], i: Ins, step: (u32, u32)) -> Result<(), String> {
        let (src, vals) = source(cx, body, extra); let u = Uniform { pass: step.0 as f32, passes: step.1 as f32, ..cx.uniform() };
        cx.e.gpu.pass(&src, &vals, [i[0], i[1], i[2], i[3], Some(&self.now)], u, &self.next)?; std::mem::swap(&mut self.now, &mut self.next); Ok(())
    }
}
fn source(cx: &Cx, body: &str, extra: &[(&str, f32)]) -> (String, Vec<f32>) {
    let (block, own) = param_block(cx); let names: String = extra.iter().map(|e| format!("{}: f32, ", e.0)).collect();
    let mut v: Vec<f32> = extra.iter().map(|e| e.1).chain(own).collect(); while v.len() % 4 != 0 { v.push(0.0); }
    (format!("{PRELUDE}{}{LIB}{body}{MAIN}", block.replacen("struct P { ", &format!("struct P {{ {names}"), 1)), v)
}
/// The visible picture, drawn from the state.
fn show(cx: &mut Cx, body: &str, extra: &[(&str, f32)], i: Ins) -> Res {
    let d = out_size(cx); let (src, vals) = source(cx, body, extra); let t = out_tex(cx, d.0, d.1, d.2); let u = cx.uniform();
    cx.e.gpu.pass(&src, &vals, [i[0], i[1], i[2], i[3], None], u, &t)?; Ok(Out::Image(t))
}

#[derive(Default)] struct World { f: Vec<Field>, reset: f32, rest: f64, n: u64, clock: f64, seen: Option<Arc<Tex>> }
impl World {
    /// How many fixed steps fit in this frame. What is left over waits for the next one, so the speed does not depend on the frame rate.
    fn ticks(&mut self, cx: &Cx, rate: f32, most: u32) -> u32 { self.rest += span(cx) as f64 * rate as f64; let n = self.rest.floor(); self.rest -= n; (n as u32).min(most) }
    /// A number that differs for every step, for dice.
    fn seed(&mut self) -> f32 { self.n += 1; (self.n % 1_000_000) as f32 * 8.0 }
    /// Keep a copy of the input, to compare the next frame with.
    fn see(&mut self, cx: &mut Cx, t: Option<&Arc<Tex>>) {
        let Some(t) = t else { self.seen = None; return; };
        if !self.seen.as_ref().is_some_and(|s| (s.w, s.h, s.fmt) == (t.w, t.h, t.fmt)) { self.seen = Some(Arc::new(cx.e.gpu.texture(t.w, t.h, t.fmt))); }
        cx.e.gpu.copy(t, self.seen.as_ref().unwrap());
    }
}
/// Seconds since the last frame, without the leaps of a stalled program.
fn span(cx: &Cx) -> f32 { if cx.e.dt.is_finite() { cx.e.dt.clamp(0.0, 0.25) } else { 0.0 } }
fn out_size(cx: &Cx) -> Dim { let (w, h, f) = target_size(cx); let m = cx.e.gpu.limit(); (w.min(m), h.min(m), f) }
/// A grid with this many lines and square cells in the shape of the picture.
fn grid(cx: &Cx, lines: u32) -> (u32, u32) {
    let (w, h, _) = out_size(cx); let a = w as f32 / h as f32; let m = 2048f32.min(cx.e.gpu.limit() as f32); let l = (lines as f32).min(m / a);
    (((l * a).round() as u32).clamp(8, m as u32), (l.round() as u32).clamp(8, m as u32))
}
/// Hold every number inside the range of its slider: expressions can deliver anything, and a simulation would never recover.
fn tame(cx: &mut Cx) {
    let lim: Vec<Option<(f64, f64)>> = cx.node().params.iter().map(|p| match p.def.kind { _ if p.def.name.starts_with("res") => None, Kind::Float { .. } if p.def.color => Some((0.0, 16.0)), Kind::Float { min, max } => Some((min as f64, max as f64)), Kind::Int { min, max } => Some((min as f64, max as f64)), _ => None }).collect();
    for (v, l) in cx.vals.iter_mut().zip(lim) { if let (Value::Num(x), Some((a, b))) = (v, l) { *x = if x.is_finite() { x.clamp(a, b) } else { a }; } }
}
/// Runs an operator with its memory. `keep`: a change of size stretches the state instead of starting again.
fn world(cx: &mut Cx, sizes: &[(u32, u32)], keep: bool, run: impl FnOnce(&mut Cx, &mut World, bool) -> Res) -> Res {
    let mut st: Box<World> = cx.take(); let reset = cx.f("reset");
    let same = st.f.len() == sizes.len() && st.f.iter().zip(sizes).all(|(f, s)| (f.now.w, f.now.h) == *s);
    let fresh = st.f.len() != sizes.len() || st.reset.to_bits() != reset.to_bits() || cx.e.abs_frame <= 1 || (!same && !keep);
    if fresh { *st = World { f: sizes.iter().map(|s| Field::new(cx, *s)).collect(), reset, ..Default::default() }; }
    let mut r = Ok(());
    if !same && !fresh { for (f, s) in st.f.iter_mut().zip(sizes) { let mut n = Field::new(cx, *s); let old = f.now.clone(); r = r.and(n.step(cx, "fn px_(uv: vec2f) -> vec4f { return t0(uv); }", &[], [Some(&old), None, None, None], (0, 1))); *f = n; } }
    st.clock += span(cx) as f64; let r = r.and_then(|_| run(cx, &mut st, fresh)); cx.put(st); r
}

pub fn register(v: &mut Vec<OpDef>) { flows::register(v); cells::register(v); light::register(v); }

#[cfg(test)]
mod tests {
    use super::super::tests::{add, eng, text};
    use crate::{data::Out, engine::Engine, graph::*, ops};
    pub const NAMES: [&str; 10] = ["smoke", "water_surface", "wet_paint", "slime", "falling_sand", "automaton", "frost", "burn", "slit_scan", "afterglow"];
    pub fn frame(e: &mut Engine, id: NodeId, dt: f64) { e.step(dt); e.output(id, 0); assert_eq!(e.error(id), None); e.finish(); }
    /// Run for a while, then read the picture.
    pub fn after(e: &mut Engine, id: NodeId, n: usize, dt: f64) -> Vec<[f32; 4]> {
        for _ in 1..n { frame(e, id, dt); } e.step(dt); let o = e.output(id, 0); assert_eq!(e.error(id), None); e.finish(); let Out::Image(t) = o else { panic!("no image") };
        let p = e.gpu.read(&t).unwrap(); assert!(p.iter().flatten().all(|x| x.is_finite()), "not a number"); p
    }
    pub fn set(e: &mut Engine, id: NodeId, k: &str, v: f64) { assert!(e.g.nodes.get_mut(&id).unwrap().set(k, Value::Num(v)), "{k}"); }
    pub fn small(e: &mut Engine, ty: &str, o: &[(&str, f64)], ins: &[NodeId]) -> NodeId { let n = add(e, ty, &[("resw", 96.0), ("resh", 54.0)], ins); text(e, n, "res", "custom"); for (k, v) in o { set(e, n, k, *v); } n }
    /// A white disc on black.
    pub fn disc(e: &mut Engine, x: f64, y: f64, r: f64) -> NodeId { add(e, "circle_image", &[("radx", r), ("rady", r), ("cx", x), ("cy", y), ("resw", 96.0), ("resh", 54.0)], &[]) }
    pub fn sum(p: &[[f32; 4]]) -> f32 { p.iter().map(|c| c[0] + c[1] + c[2]).sum() }
    pub fn gap(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 { a.iter().zip(b).map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>()).sum::<f32>() / a.len() as f32 }
    fn inputs(e: &mut Engine, ty: &str) -> Vec<NodeId> { let d = ops::find(ty).unwrap(); (0..d.max_in).map(|i| disc(e, i as f64 * 0.2 - 0.2, 0.1, 0.12)).collect() }

    #[test] fn every_slider_at_both_ends() {
        let mut e = eng();
        for ty in NAMES { let d = ops::find(ty).unwrap(); let ins = inputs(&mut e, ty);
            // Everything low, everything high, then absurd values from an expression.
            for k in 0..4 { let n = small(&mut e, ty, &[], &ins);
                for p in &d.params { if p.name.starts_with("res") { continue; } let v = match p.kind { Kind::Float { min, max } => [min as f64, max as f64, 1e30, f64::NAN][k], Kind::Int { min, max } => [min as f64, max as f64, 1e12, -1e12][k], Kind::Toggle => (k % 2) as f64, _ => continue }; set(&mut e, n, &p.name, v); }
                after(&mut e, n, 12, 1.0 / 30.0); e.g.delete(n); }
            for i in ins { e.g.delete(i); } }
    }
    #[test] fn every_menu_and_any_frame_time() {
        let mut e = eng();
        for ty in NAMES { let d = ops::find(ty).unwrap(); let ins = inputs(&mut e, ty);
            for p in &d.params { if let Kind::Menu(o) = &p.kind && p.name != "res" { for m in o { let n = small(&mut e, ty, &[], &ins); text(&mut e, n, &p.name, m); after(&mut e, n, 3, 1.0 / 60.0); e.g.delete(n); } } }
            let n = small(&mut e, ty, &[], &ins); for dt in [0.0, 1e-6, 5.0, 0.001, 0.3] { after(&mut e, n, 2, dt); } }
    }
    #[test] fn bad_pixels_do_not_stay() {
        let mut e = eng(); let s = add(&mut e, "shader", &[("resw", 32.0), ("resh", 18.0)], &[]); e.g.nodes.get_mut(&s).unwrap().text = "fn image(uv: vec2f) -> vec4f { let k = bitcast<f32>(0x7fc00000u + u32(u.time * 0.0)); if (uv.x < 0.3) { return vec4f(k); } if (uv.x < 0.6) { return vec4f(1e30, -1e30, 1e38 * (10.0 + u.time), 1.0); } return vec4f(-5.0); }".into();
        for ty in NAMES { let d = ops::find(ty).unwrap(); let n = small(&mut e, ty, &[], &vec![s; d.max_in]); after(&mut e, n, 5, 1.0 / 30.0); }
    }
    #[test] fn sizes_change_while_running() {
        let mut e = eng();
        for ty in NAMES { let ins = inputs(&mut e, ty); let n = small(&mut e, ty, &[], &ins); after(&mut e, n, 4, 1.0 / 30.0);
            for (w, h) in [(54.0, 96.0), (1.0, 1.0), (4096.0, 1.0), (1.0, 700.0), (96.0, 54.0)] { set(&mut e, n, "resw", w); set(&mut e, n, "resh", h); assert_eq!(after(&mut e, n, 2, 1.0 / 30.0).len(), (w * h) as usize, "{ty}"); } e.g.delete(n); }
    }
    #[test] fn reset_starts_again_and_nothing_connected_is_clear() {
        let mut e = eng();
        for ty in NAMES { let d = ops::find(ty).unwrap(); let ins = inputs(&mut e, ty); let n = small(&mut e, ty, &[], &ins); let a = after(&mut e, n, 1, 1.0 / 30.0); let b = after(&mut e, n, 45, 1.0 / 30.0); e.pulse(n, "reset"); let c = after(&mut e, n, 1, 1.0 / 30.0);
            if !matches!(ty, "afterglow" | "burn" | "slit_scan") { assert!(gap(&a, &b) > 1e-4, "{ty} moves"); assert!(gap(&a, &c) < gap(&a, &b).max(0.02), "{ty}: {} {}", gap(&a, &c), gap(&a, &b)); }
            let n = small(&mut e, ty, &[], &[]); if d.min_in == 0 { after(&mut e, n, 2, 1.0 / 30.0); } else { e.step(0.01); e.output(n, 0); assert!(e.error(n).unwrap().contains("connect"), "{ty}"); e.finish(); } }
    }
}
