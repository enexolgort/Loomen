//! Image operators. Nearly all are one WGSL fragment function run on the GPU.
use super::*;
use crate::data::*;
use crate::engine::Engine;
use crate::gpu::Uniform;
use crate::graph::NodeId;
use wgpu::TextureFormat;

const I: Family = Family::Image;
/// A shader operator: `body` defines `fn px_(uv: vec2f) -> vec4f`, and may add helpers.
pub(super) fn sh(ty: &'static str, group: &'static str, help: &'static str, ins: (usize, usize), body: &'static str) -> OpDef {
    let mut d = def(I, ty, group, help, shader_cook).ins(ins.0, ins.1);
    d.shader = body;
    // Anything reading the clock has to re-run every frame.
    d.always = body.contains("u.time") || body.contains("u.frame");
    d
}
impl OpDef { pub(super) fn passes(mut self, n: u32) -> Self { self.passes = n; self } 
    pub(super) fn common(mut self) -> Self { let has = |s: &Self, n: &str| s.params.iter().any(|p| p.name == n); if self.family != I || has(&self, "res") { return self; }
        self = self.page("Common").menu("res", "Resolution", "auto custom half quarter double").int("resw", "Width", 1280, 1, 4096).int("resh", "Height", 720, 1, 4096).menu("format", "Pixel format", "16-bit 8-bit 32-bit"); self } }

pub fn format(s: &str) -> TextureFormat { match s { "8-bit" => TextureFormat::Rgba8Unorm, "32-bit" => TextureFormat::Rgba32Float, _ => TextureFormat::Rgba16Float } }
/// Output size and format from the Common page. Without inputs, "auto" uses the custom size.
pub(super) fn target_size(cx: &Cx) -> (u32, u32, TextureFormat) {
    let own = (cx.i("resw").max(1) as u32, cx.i("resh").max(1) as u32);
    let b = cx.ins.iter().find_map(|i| if let Out::Image(t) = i { Some((t.w, t.h)) } else { None }).unwrap_or(own);
    let (w, h) = match cx.m("res") { "custom" => own, "half" => (b.0 / 2, b.1 / 2), "quarter" => (b.0 / 4, b.1 / 4), "double" => (b.0 * 2, b.1 * 2), _ => b };
    (w.max(1), h.max(1), format(cx.m("format")))
}
/// Reuse last frame's texture when nobody else holds it.
pub fn out_tex(cx: &mut Cx, w: u32, h: u32, f: TextureFormat) -> Arc<Tex> {
    if let Some(r) = cx.e.rt.get_mut(&cx.id) && let Out::Image(t) = &r.out && Arc::strong_count(t) == 1 {
        let probe = (t.w, t.h, t.fmt);
        if probe == (w, h, f) && let Out::Image(t) = std::mem::take(&mut r.out) { return t; }
    }
    Arc::new(cx.e.gpu.texture(w, h, f))
}
/// Uniform struct and vector helpers generated from an operator's numeric parameters.
pub fn param_block(cx: &Cx) -> (String, Vec<f32>) {
    let (mut st, mut v, mut fns) = (String::from("struct P { "), vec![], String::new());
    let ps = &cx.node().params;
    let mut groups: Vec<(&str, Vec<&str>)> = vec![];
    for (p, val) in ps.iter().zip(&cx.vals) {
        let n = &p.def.name;
        let x = match (&p.def.kind, val) { (Kind::Str | Kind::File | Kind::Op, _) => continue, (Kind::Menu(o), Value::Str(s)) => o.iter().position(|k| k == s).unwrap_or(0) as f32, (_, v) => v.num() as f32 };
        st += &format!("{n}: f32, "); v.push(x);
        if !p.def.group.is_empty() { match groups.last_mut() { Some(g) if g.0 == p.def.group => g.1.push(n), _ => groups.push((&p.def.group, vec![n])) } }
    }
    if v.is_empty() { st += "unused_: f32, "; v.push(0.0); }
    while v.len() % 4 != 0 { v.push(0.0); }
    for (g, m) in groups { if (2..=4).contains(&m.len()) { fns += &format!("fn {g}_() -> vec{}f {{ return vec{0}f({}); }}\n", m.len(), m.iter().map(|x| format!("p.{x}")).collect::<Vec<_>>().join(", ")); } }
    (format!("{st}}}\n@group(0) @binding(1) var<uniform> p: P;\n{fns}"), v)
}
pub(super) const PRELUDE: &str = include_str!("../shaders/prelude.wgsl");
pub(super) const MAIN: &str = "\n@fragment fn fs(v: V) -> @location(0) vec4f { return px_(v.uv); }\n";

pub fn run_shader(cx: &mut Cx, body: &str, passes: u32) -> Res {
    let (w, h, f) = target_size(cx);
    let (block, vals) = param_block(cx);
    let src = format!("{PRELUDE}{block}{body}{MAIN}");
    let ins: Vec<Option<Arc<Tex>>> = (0..4).map(|i| cx.img(i).cloned()).collect();
    let mut last: Option<Arc<Tex>> = None;
    for k in 0..passes.max(1) {
        let t = if k + 1 == passes.max(1) { out_tex(cx, w, h, f) } else { Arc::new(cx.e.gpu.texture(w, h, f)) };
        let u = Uniform { pass: k as f32, passes: passes as f32, ..cx.uniform() };
        let i: [Option<&Tex>; 5] = [ins[0].as_deref(), ins[1].as_deref(), ins[2].as_deref(), ins[3].as_deref(), last.as_deref().or(ins[0].as_deref())];
        cx.e.gpu.pass(&src, &vals, i, u, &t)?;
        last = Some(t);
    }
    Ok(Out::Image(last.unwrap()))
}
fn shader_cook(cx: &mut Cx) -> Res { run_shader(cx, cx.ty.shader, cx.ty.passes) }

/// User-written shader. Line numbers in errors refer to the user's own text.
fn user_shader(cx: &mut Cx) -> Res {
    let src_op = cx.s("source");
    let code = if src_op.is_empty() { cx.node().text.clone() } else { cx.refer_data("source").ok_or_else(|| format!("'{src_op}' is not a Data operator"))?.to_text() };
    if !code.contains("fn px_") && !code.contains("fn image") { return Err("define: fn image(uv: vec2f) -> vec4f { ... }".into()); }
    let body = if code.contains("fn px_") { code } else { format!("{code}\nfn px_(uv: vec2f) -> vec4f {{ return image(uv); }}") };
    let n = cx.i("passes").clamp(1, 64) as u32;
    let off = PRELUDE.lines().count() + param_block(cx).0.lines().count();
    run_shader(cx, &body, n).map_err(|e| shift_lines(&e, off))
}
/// naga reports "wgsl:LINE:COL" and gutter numbers; make them relative to the user's code.
pub fn shift_lines(e: &str, off: usize) -> String {
    e.lines().map(|l| {
        if let Some((a, b)) = l.split_once("wgsl:") && let Some((n, c)) = b.split_once(':') && let Ok(n) = n.trim().parse::<usize>() { return format!("{}line {}:{c}", a.replace("┌─", "at"), n.saturating_sub(off)); }
        if let Some((_, b)) = l.split_once("┌─ :") && let Some((n, c)) = b.split_once(':') && let Ok(n) = n.trim().parse::<usize>() { return format!("   at line {}:{c}", n.saturating_sub(off)); }
        if let Some((a, b)) = l.split_once('│') && let Ok(n) = a.trim().parse::<usize>() { return format!("{} │{b}", n.saturating_sub(off)); }
        l.to_string()
    }).collect::<Vec<_>>().join("\n")
}
pub const SHADER_TEMPLATE: &str = "// Write any WGSL here. It recompiles as you type.
// uv         0..1, origin bottom left        u.time, u.frame   clock
// u.res      output size in pixels           u.pass_           pass index
// t0(uv)..t3(uv)  the four inputs            tp(uv)            previous pass
// p.name     this node's parameters (add your own with '+ Parameter')
// helpers: perlin(vec3f) worley(vec3f) hsv2rgb() rgb2hsv() luma() rot() aspect() px()

fn image(uv: vec2f) -> vec4f {
  let q = (uv - 0.5) * vec2f(aspect(), 1.0);
  let d = length(q);
  let wave = 0.5 + 0.5 * sin(d * 24.0 - u.time * 2.0 + perlin(vec3f(q * 3.0, u.time * 0.2)) * 6.0);
  let col = hsv2rgb(vec3f(d * 0.5 + p.value0, 0.7, wave));
  return vec4f(col, 1.0);
}
";

fn composite(cx: &mut Cx) -> Res {
    let ins: Vec<Arc<Tex>> = (0..cx.ins.len()).filter_map(|i| cx.img(i).cloned()).collect();
    if ins.is_empty() { return Err("connect at least one image".into()); }
    let (w, h, f) = target_size(cx);
    let (block, vals) = param_block(cx);
    let src = format!("{PRELUDE}{block}{COMP}{MAIN}");
    let mut acc = ins[0].clone();
    if ins.len() == 1 { return Ok(Out::Image(acc)); }
    for (k, t) in ins.iter().enumerate().skip(1) {
        let o = if k + 1 == ins.len() { out_tex(cx, w, h, f) } else { Arc::new(cx.e.gpu.texture(w, h, f)) };
        let u = Uniform { pass: k as f32, ..cx.uniform() };
        cx.e.gpu.pass(&src, &vals, [Some(&acc), Some(t), None, None, None], u, &o)?;
        acc = o;
    }
    Ok(Out::Image(acc))
}
// in0 is the layer in front, matching "over" with the first input on top.
const COMP: &str = "
fn bl(a: vec3f, b: vec3f) -> vec3f { let m = i32(p.operation);
  if (m == 7) { return a * b; } if (m == 8) { return 1.0 - (1.0 - a) * (1.0 - b); }
  if (m == 9) { return select(2.0 * a * b, 1.0 - 2.0 * (1.0 - a) * (1.0 - b), b > vec3f(0.5)); }
  if (m == 10) { return abs(a - b); } if (m == 11) { return max(a, b); } if (m == 12) { return min(a, b); }
  if (m == 13) { return select(2.0 * a * b, 1.0 - 2.0 * (1.0 - a) * (1.0 - b), a > vec3f(0.5)); }
  if (m == 14) { return min(b / max(1.0 - a, vec3f(1e-4)), vec3f(1.0)); }
  if (m == 15) { return 1.0 - min((1.0 - b) / max(a, vec3f(1e-4)), vec3f(1.0)); }
  if (m == 16) { return a + b - 2.0 * a * b; }
  if (m == 17) { let h = rgb2hsv(a); let k = rgb2hsv(b); return hsv2rgb(vec3f(h.x, k.y, k.z)); }
  return a; }
fn px_(uv: vec2f) -> vec4f { let a = t0(uv); let b = t1(uv); let m = i32(p.operation); var r: vec4f;
  if (m == 0) { r = a + b * (1.0 - a.a); } else if (m == 1) { r = b + a * (1.0 - b.a); } else if (m == 2) { r = vec4f(a.rgb + b.rgb, max(min(a.a + b.a, 1.0), max(a.a, b.a))); } else if (m == 3) { r = vec4f(a.rgb - b.rgb, max(a.a, b.a)); }
  else if (m == 4) { r = a * b.a; } else if (m == 5) { r = a * (1.0 - b.a); } else if (m == 6) { r = a * b.a + b * (1.0 - a.a); }
  else { let s = bl(unpre(a).rgb, unpre(b).rgb); r = vec4f(s * a.a * b.a + a.rgb * (1.0 - b.a) + b.rgb * (1.0 - a.a), a.a + b.a - a.a * b.a); }
  return mix(b, r, p.opacity); }";

// ----- feedback, history -----
#[derive(Default)] pub struct Fb { tex: Option<Arc<Tex>>, reset: f32 }
fn feedback(cx: &mut Cx) -> Res {
    let mut st: Box<Fb> = cx.take();
    let reset = cx.b("bypass") || cx.f("reset") != st.reset || cx.e.abs_frame <= 1;
    st.reset = cx.f("reset");
    if reset { st.tex = None; }
    let o = st.tex.clone();
    cx.put(st);
    match cx.target("target") { Some(t) => { let id = cx.id; cx.e.feedback.push((id, t)); } None => return Err("choose the operator to feed back".into()) }
    match o { Some(t) => Ok(Out::Image(t)), None => cx.ins.first().cloned().filter(|o| !matches!(o, Out::None)).ok_or_else(|| "connect a starting image".into()) }
}
/// Copy the target's result so next frame's feedback sees it even after the target re-renders.
pub fn store_feedback(e: &mut Engine, id: NodeId, src: &Arc<Tex>) {
    let r = e.rt.entry(id).or_default();
    let mut st = r.state.take().and_then(|b| b.downcast::<Fb>().ok()).unwrap_or_default();
    let fits = st.tex.as_ref().is_some_and(|t| (t.w, t.h, t.fmt) == (src.w, src.h, src.fmt));
    if !fits { st.tex = Some(Arc::new(e.gpu.texture(src.w, src.h, src.fmt))); }
    let t = st.tex.clone().unwrap();
    e.gpu.copy(src, &t);
    e.rt.get_mut(&id).unwrap().state = Some(st);
}
#[derive(Default)] struct Ring { t: std::collections::VecDeque<Arc<Tex>>, last: f32 }
fn cache(cx: &mut Cx) -> Res {
    let t = cx.img(0).cloned().ok_or("connect an image")?;
    let mut st: Box<Ring> = cx.take();
    let n = cx.i("frames").clamp(1, 240) as usize;
    if cx.b("record") {
        let c = if st.t.len() >= n { let c = st.t.pop_front().unwrap(); if (c.w, c.h, c.fmt) == (t.w, t.h, t.fmt) && Arc::strong_count(&c) == 1 { c } else { Arc::new(cx.e.gpu.texture(t.w, t.h, t.fmt)) } } else { Arc::new(cx.e.gpu.texture(t.w, t.h, t.fmt)) };
        cx.e.gpu.copy(&t, &c); st.t.push_back(c);
        while st.t.len() > n { st.t.pop_front(); }
    }
    let k = st.t.len() as i32 - 1 - cx.i("index").max(0);
    let o = st.t.get(k.max(0) as usize).cloned();
    let _ = st.last; cx.put(st);
    o.map(Out::Image).ok_or_else(|| "nothing recorded yet".into())
}
fn hold(cx: &mut Cx) -> Res {
    let t = cx.img(0).cloned().ok_or("connect an image")?;
    let mut st: Box<Fb> = cx.take();
    if st.tex.is_none() || !cx.b("freeze") { let c = Arc::new(cx.e.gpu.texture(t.w, t.h, t.fmt)); cx.e.gpu.copy(&t, &c); st.tex = Some(c); }
    let o = st.tex.clone().unwrap(); cx.put(st); Ok(Out::Image(o))
}

// ----- text -----
/// The last picture of a text and all it was made from: what feeds it may run every frame without changing a letter.
#[derive(Default)] struct Written { key: String, tex: Option<Arc<Tex>> }
fn text(cx: &mut Cx) -> Res {
    use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
    let (w, h, _) = target_size(cx);
    let mut t = cx.s("text");
    if !cx.s("source").is_empty() { let d = cx.refer_data("source").ok_or("source is not a Data operator")?; t = d.to_text(); }
    let t: String = t.replace("\\n", "\n").chars().take(20_000).collect();
    let path = cx.s("font"); let changed = if path.is_empty() { None } else { let f = cx.e.file(&path); std::fs::metadata(f).and_then(|m| m.modified()).ok() };
    let key = format!("{w} {h} {changed:?} {:?} {t}", cx.vals); let old: Box<Written> = cx.take(); if let Some(x) = old.tex.clone().filter(|_| old.key == key) { cx.put(old); return Ok(Out::Image(x)); }
    let font = if path.is_empty() { FontArc::try_from_slice(if cx.b("mono") { epaint_default_fonts::HACK_REGULAR } else { epaint_default_fonts::UBUNTU_LIGHT }).unwrap() } else { let f = cx.e.file(&path); FontArc::try_from_vec(std::fs::read(&f).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))? };
    let sf = font.as_scaled(PxScale::from(cx.f("size").clamp(1.0, 2000.0)));
    let track = cx.f("tracking");
    let width = |l: &str| { let mut x = 0.0; let mut p = None; for c in l.chars() { let g = sf.glyph_id(c); if let Some(q) = p { x += sf.kern(q, g); } x += sf.h_advance(g) + track; p = Some(g); } x };
    let mut lines: Vec<String> = vec![];
    for l in t.split('\n') {
        if !cx.b("wrap") { lines.push(l.into()); continue; }
        let mut cur = String::new();
        for word in l.split(' ') { let n = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") }; if width(&n) > w as f32 * 0.96 && !cur.is_empty() { lines.push(std::mem::replace(&mut cur, word.into())); } else { cur = n; } }
        lines.push(cur);
    }
    let lh = (sf.ascent() - sf.descent()) * cx.f("leading");
    let total = lh * lines.len() as f32;
    let m = 0.02 * w as f32;
    let mut y = match cx.m("valign") { "top" => m, "bottom" => h as f32 - total - m, _ => (h as f32 - total) * 0.5 } + sf.ascent() - cx.f("offy") * h as f32;
    let (fg, bg) = (cx.color("color"), cx.color("bg"));
    let mut cov = vec![0f32; (w * h) as usize];
    for l in &lines {
        let lw = width(l);
        let mut x = match cx.m("align") { "left" => m, "right" => w as f32 - lw - m, _ => (w as f32 - lw) * 0.5 } + cx.f("offx") * w as f32;
        let mut p = None;
        for c in l.chars() {
            let g = sf.glyph_id(c); if let Some(q) = p { x += sf.kern(q, g); }
            let gl = g.with_scale_and_position(sf.scale(), ab_glyph::point(x, y));
            if let Some(o) = sf.outline_glyph(gl) { let b = o.px_bounds(); o.draw(|gx, gy, v| { let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32); if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h { let k = &mut cov[(py as u32 * w + px as u32) as usize]; *k = k.max(v.min(1.0)); } }); }
            x += sf.h_advance(g) + track; p = Some(g);
        }
        y += lh;
    }
    let pre = |c: glam::Vec4| [c.x * c.w, c.y * c.w, c.z * c.w, c.w];
    let (f, b) = (pre(fg), pre(bg));
    let px: Vec<u8> = cov.iter().flat_map(|k| { let a = f[3] * k; std::array::from_fn::<u8, 4, _>(|i| ((f[i] * k + b[i] * (1.0 - a)).clamp(0.0, 1.0) * 255.0 + 0.5) as u8) }).collect();
    let t = out_tex(cx, w, h, TextureFormat::Rgba8Unorm); cx.e.gpu.upload(&t, &px); cx.put(Box::new(Written { key, tex: Some(t.clone()) })); Ok(Out::Image(t))
}

// ----- files, devices -----
#[derive(Default)] struct Movie { path: String, still: Option<Arc<Tex>>, vid: Option<crate::io::Video>, tex: Option<Arc<Tex>>, cue: f32 }
/// Position and length in seconds of the video a `movie_in` is playing, for operators that follow it.
pub fn movie_clock(e: &crate::engine::Engine, id: crate::graph::NodeId) -> Option<(f64, f64)> { e.rt.get(&id)?.state.as_ref()?.downcast_ref::<Movie>()?.vid.as_ref().map(|v| (v.pos, v.duration)) }
fn movie_in(cx: &mut Cx) -> Res {
    let p = cx.s("file"); if p.trim().is_empty() { return Err("choose an image or a video file".into()); }
    let mut st: Box<Movie> = cx.take();
    let key = format!("{p}|{}", cx.f("reload"));
    if st.path != key {
        *st = Movie { path: key, cue: cx.f("cue"), ..Default::default() };
        let f = cx.e.file(&p);
        let still = matches!(f.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff" | "hdr"));
        let r = if still { load_still(cx, &f).map(|t| st.still = Some(t)) } else { crate::io::Video::open(&f, false).map(|v| st.vid = Some(v)) };
        if let Err(e) = r { cx.put(st); return Err(format!("{p}: {e}")); }
    }
    let o = if let Some(t) = &st.still { Ok(t.clone()) } else if let Some(v) = &mut st.vid {
        let cue = cx.f("cue") != st.cue; st.cue = cx.f("cue");
        let want = match cx.m("mode") { "timeline" => Some(cx.e.seconds() * cx.f("speed") as f64), "position" => Some(cx.f("position") as f64 * v.duration), _ => None };
        let dt = if cx.b("play") { cx.e.dt as f64 * cx.f("speed").max(0.0) as f64 } else { 0.0 };
        let offline = cx.e.offline;
        match v.frame(if cue { Some(0.0) } else { want }, dt, cx.b("loop"), offline) {
            Err(e) => Err(e),
            Ok(new) => { let (w, h, pos, d, fps) = (v.w, v.h, v.pos, v.duration, v.fps); cx.info(format!("{w} x {h}, {fps:.2} fps\n{pos:.2} / {d:.2} s"));
                if let Some(px) = new { let t = match st.tex.take() { Some(t) if (t.w, t.h) == (w, h) => t, _ => Arc::new(cx.e.gpu.texture(w, h, TextureFormat::Rgba8Unorm)) }; cx.e.gpu.upload(&t, &px); st.tex = Some(t); }
                st.tex.clone().ok_or_else(|| "waiting for the first frame".into()) } }
    } else { Err("nothing loaded".into()) };
    cx.put(st); o.map(Out::Image)
}
fn load_still(cx: &mut Cx, f: &std::path::Path) -> Result<Arc<Tex>, String> {
    let im = ::image::ImageReader::open(f).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.decode().map_err(|e| e.to_string())?;
    let m = cx.e.gpu.limit(); let im = if im.width() > m || im.height() > m { im.resize(m, m, ::image::imageops::FilterType::Triangle) } else { im };
    if matches!(im, ::image::DynamicImage::ImageRgb32F(_) | ::image::DynamicImage::ImageRgba32F(_)) { let r = im.to_rgba32f(); let px: Vec<[f32; 4]> = r.pixels().map(|p| p.0).collect(); return Ok(Arc::new(cx.e.gpu.upload_f32(r.width(), r.height(), &px))); }
    let mut r = im.to_rgba8(); for p in r.pixels_mut() { let a = p[3] as u32; if a < 255 { for k in 0..3 { p[k] = ((p[k] as u32 * a + 127) / 255) as u8; } } }
    let t = cx.e.gpu.texture(r.width(), r.height(), TextureFormat::Rgba8Unorm); cx.e.gpu.upload(&t, &r); Ok(Arc::new(t))
}
fn camera_in(cx: &mut Cx) -> Res {
    let dev = cx.s("device");
    if !cx.b("on") { cx.put(Box::new(Movie::default())); return Err("camera is off (turn on 'Active')".into()); }
    let mut st: Box<Movie> = cx.take();
    if st.path != dev { *st = Movie { path: dev.clone(), ..Default::default() }; match crate::io::Video::open(std::path::Path::new(&dev), true) { Ok(v) => st.vid = Some(v), Err(e) => { cx.put(st); return Err(e); } } }
    let mut r = Err("camera did not open; toggle 'Active' to retry".to_string());
    if let Some(v) = &mut st.vid { r = v.latest(); let (w, h) = (v.w, v.h); if let Ok(Some(px)) = &r { let t = match st.tex.take() { Some(t) if (t.w, t.h) == (w, h) => t, _ => Arc::new(cx.e.gpu.texture(w, h, TextureFormat::Rgba8Unorm)) }; cx.e.gpu.upload(&t, px); st.tex = Some(t); } }
    let o = r.and_then(|_| st.tex.clone().ok_or("waiting for the camera".into())); cx.put(st); o.map(Out::Image)
}
#[derive(Default)] struct Rec { enc: Option<crate::io::Encoder>, err: Option<String>, snap: Option<f32>, n: u64 }
fn movie_out(cx: &mut Cx) -> Res {
    let t = cx.img(0).cloned().ok_or("connect an image")?;
    let mut st: Box<Rec> = cx.take();
    let on = cx.b("record");
    if !on { if let Some(e) = st.enc.take() { let file = e.path.display().to_string(); let r = e.finish(); let n = st.n; cx.info(format!("saved {n} frames\n{file}")); if let Err(e) = r { st.err = Some(e); } } }
    if on && st.enc.is_none() && st.err.is_none() {
        let f = cx.e.file(&cx.s("file")); st.n = 0;
        let fps = cx.f("fps").clamp(1.0, 240.0);
        match crate::io::Encoder::start(&f, t.w, t.h, fps, cx.m("quality")) { Ok(e) => st.enc = Some(e), Err(e) => st.err = Some(e) }
    }
    if on && let Some(e) = &mut st.enc {
        let due = if cx.e.offline { 1 } else { e.due(cx.e.dt) };
        if due > 0 { let px = cx.e.gpu.read_rgba8(&t)?; for _ in 0..due { if let Err(x) = e.write(&px, t.w, t.h) { st.err = Some(x); break; } st.n += 1; } }
        if st.err.is_some() { st.enc = None; } let n = st.n; cx.info(format!("recording: {n} frames"));
    }
    let snap = cx.f("snapshot"); if st.snap.replace(snap).is_some_and(|o| o != snap) { let px = cx.e.gpu.read_rgba8(&t)?; let f = cx.e.file(&cx.s("still")); if let Err(e) = ::image::save_buffer(&f, &px, t.w, t.h, ::image::ColorType::Rgba8) { st.err = Some(format!("{}: {e}", f.display())); } else { cx.info(format!("saved {}", f.display())); } }
    let err = st.err.clone(); if !on { st.err = None; } cx.put(st);
    match err { Some(e) => Err(e), None => Ok(Out::Image(t)) }
}

// ----- conversions -----
fn from_signal(cx: &mut Cx) -> Res {
    let s = cx.sig(0).cloned().ok_or("connect a signal")?;
    let n = s.len().max(1).min(cx.e.gpu.limit() as usize); let c = s.ch.len().max(1);
    let g = |k: usize, i: usize| s.ch.get(k).and_then(|c| c.v.get(i)).copied().unwrap_or(0.0);
    let (w, h, px): (usize, usize, Vec<[f32; 4]>) = if cx.m("layout") == "rgba" { let rows = c.div_ceil(4); (n, rows, (0..rows).flat_map(|r| (0..n).map(move |i| (r, i))).map(|(r, i)| [g(r * 4, i), if c > r * 4 + 1 { g(r * 4 + 1, i) } else { g(r * 4, i) }, if c > r * 4 + 2 { g(r * 4 + 2, i) } else { g(r * 4, i) }, if c > r * 4 + 3 { g(r * 4 + 3, i) } else { 1.0 }]).collect()) }
        else { (n, c, (0..c).flat_map(|r| (0..n).map(move |i| (r, i))).map(|(r, i)| { let v = g(r, i); [v, v, v, 1.0] }).collect()) };
    Ok(Out::Image(Arc::new(cx.e.gpu.upload_f32(w as u32, h as u32, &px))))
}
fn from_data(cx: &mut Cx) -> Res {
    let t = cx.data(0).cloned().ok_or("connect data")?; let g = t.grid(); let (w, h) = (g.iter().map(|r| r.len()).max().unwrap_or(1).max(1), g.len().max(1));
    let px: Vec<[f32; 4]> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| { let v = g.get(y).and_then(|r| r.get(x)).and_then(|c| c.trim().parse::<f32>().ok()).unwrap_or(0.0); [v, v, v, 1.0] }).collect();
    Ok(Out::Image(Arc::new(cx.e.gpu.upload_f32(w as u32, h as u32, &px))))
}
fn render_op(cx: &mut Cx) -> Res {
    let (w, h, _) = target_size(cx);
    let out = out_tex(cx, w, h, TextureFormat::Rgba16Float);
    let scene = super::comp::build_scene(cx, w as f32 / h as f32)?;
    let msaa = cx.b("aa");
    let mut r = cx.e.render.take().ok_or("renderer is busy")?;
    let res = r.draw(&mut cx.e.gpu, &scene, &out, msaa);
    cx.e.render = Some(r); res?;
    let n: usize = scene.objs.iter().map(|o| o.inst.len()).sum(); cx.info(format!("{} meshes, {n} instances, {} lights", scene.objs.len(), scene.lights.len()));
    Ok(Out::Image(out))
}
fn panel_img(cx: &mut Cx) -> Res { let t = cx.target("panel").ok_or("choose a panel component")?; super::comp::panel_image(cx.e, t).map(Out::Image).ok_or_else(|| "that component has no background image".into()) }

pub fn register(v: &mut Vec<OpDef>) {
    plumbing(v, I, ["null_image", "switch_image", "select_image", "in_image", "out_image"]);
    let (g, a, c, d, k, s) = ("Generate", "Adjust", "Combine", "Distort", "Key", "Source & Output");
    let rot4 = "fn sd(uv: vec2f) -> vec2f { return rot((uv - 0.5 - vec2f(p.cx, p.cy)) * vec2f(aspect(), 1.0), -radians(p.angle)); }\nfn paint(d: f32) -> vec4f { let w = max(p.soft, 0.75 / u.res.y); let f = 1.0 - smoothstep(-w, w, d); let b = 1.0 - smoothstep(-w, w, abs(d) - p.border); let r = pre(fill_()) * f + pre(bg_()) * (1.0 - f * p.filla); let e = b * p.edgea * step(0.0001, p.border); return vec4f(p.edger, p.edgeg, p.edgeb, 1.0) * e + r * (1.0 - e); }\n";
    fn leak(s: String) -> &'static str { Box::leak(s.into_boxed_str()) }
    let shape = |ty, help, f: fn(OpDef) -> OpDef, body: &str| f(sh(ty, "Generate", help, (0, 0), leak(format!("{rot4}{body}")))).vec("c", "Center", "xy", &[0.0], -0.5, 0.5).f("angle", "Rotate", 0.0, -180.0, 180.0).f("soft", "Softness", 0.0, 0.0, 0.5).f("border", "Border width", 0.0, 0.0, 0.1).page("Color").color("fill", "Fill", [1.0; 4]).color("edge", "Border", [0.0, 0.0, 0.0, 1.0]).color("bg", "Background", [0.0; 4]);
    let ops = vec![
        sh("constant_image", g, "A solid colour.", (0, 0), "fn px_(uv: vec2f) -> vec4f { return pre(color_()); }").color("color", "Color", [1.0; 4]),
        sh("noise_image", g, "Animated procedural noise: Perlin, ridged, cellular or white.", (0, 1), "
fn one(q0: vec3f) -> f32 { var q = q0; var s = 0.0; var a = 1.0; var n = 0.0; let k = i32(p.kind);
  for (var i = 0; i < i32(p.octaves); i++) { var x = 0.0;
    if (k == 0) { x = perlin(q); } else if (k == 1) { x = 1.0 - 2.0 * abs(perlin(q)); } else if (k == 2) { x = worley(q).x * 2.0 - 1.0; } else if (k == 3) { let w = worley(q); x = (w.y - w.x) * 2.0 - 1.0; } else { x = hash3(floor(q * 256.0)).x * 2.0 - 1.0; }
    s += x * a; n += a; a *= p.gain; q = q * p.spread + 17.3; }
  return s / n; }
fn px_(uv: vec2f) -> vec4f { let q = (rot((uv - 0.5) * vec2f(aspect(), 1.0), radians(p.angle)) + vec2f(p.tx, p.ty)) / max(p.period, 1e-3); let z = p.tz + u.time * p.speed; let e = p.seed * 31.7;
  var c = vec3f(one(vec3f(q + e, z))); if (p.mono < 0.5) { c = vec3f(c.x, one(vec3f(q + e + 71.0, z)), one(vec3f(q + e + 143.0, z))); }
  c = sign(c) * pow(abs(c), vec3f(1.0 / max(p.exponent, 1e-3))) * p.amp + p.offset; let b = t0(uv); return vec4f(c + b.rgb, 1.0); }")
            .menu("kind", "Type", "perlin ridged cells cracks white").f("period", "Period", 0.3, 0.01, 2.0).int("octaves", "Octaves", 3, 1, 8).f("spread", "Octave spread", 2.0, 1.0, 4.0).f("gain", "Octave gain", 0.5, 0.0, 1.0).f("exponent", "Exponent", 1.0, 0.1, 4.0).f("amp", "Amplitude", 0.5, 0.0, 2.0).f("offset", "Offset", 0.5, 0.0, 1.0).f("seed", "Seed", 1.0, 0.0, 100.0).tog("mono", "Monochrome", true).page("Transform").vec("t", "Translate", "xyz", &[0.0], -2.0, 2.0).f("angle", "Rotate", 0.0, -180.0, 180.0).f("speed", "Speed", 0.2, 0.0, 2.0),
        sh("ramp", g, "Gradient between up to four colours: linear, radial, circular or box.", (0, 1), "fn px_(uv: vec2f) -> vec4f { var t = uv.x; let q = (uv - 0.5) * vec2f(aspect(), 1.0); let k = i32(p.kind);
  if (k == 1) { t = uv.y; } else if (k == 2) { t = length(q) * 2.0; } else if (k == 3) { t = atan2(q.y, q.x) / TAU + 0.5; } else if (k == 4) { t = max(abs(q.x), abs(q.y)) * 2.0; }
  if (u.size[0].z > 0.5) { t = luma(t0(uv).rgb); }
  t = t * p.repeat_ + p.phase; if (p.repeat_ > 1.0 || p.phase != 0.0) { t = select(fract(t), 1.0 - abs(fract(t * 0.5) * 2.0 - 1.0), p.mirror > 0.5); }
  t = clamp(t, 0.0, 1.0); var c: vec4f; let m = clamp(p.middle, 0.001, 0.999);
  if (p.three > 0.5) { if (t < m) { c = mix(a_(), b_(), t / m); } else { c = mix(b_(), c_(), (t - m) / (1.0 - m)); } } else { c = mix(a_(), c_(), t); }
  return pre(c); }").menu("kind", "Type", "horizontal vertical radial circular box").color("a", "Start", [0.05, 0.05, 0.2, 1.0]).color("b", "Middle", [0.8, 0.25, 0.5, 1.0]).color("c", "End", [1.0, 0.8, 0.45, 1.0]).tog("three", "Use middle", true).f("middle", "Middle position", 0.5, 0.0, 1.0).f("repeat_", "Repeat", 1.0, 1.0, 20.0).f("phase", "Phase", 0.0, 0.0, 1.0).tog("mirror", "Mirror repeats", false),
        shape("circle_image", "A circle or ellipse with a soft edge and border.", |d| d.vec("rad", "Radius", "xy", &[0.3], 0.0, 1.0), "fn px_(uv: vec2f) -> vec4f { let q = sd(uv); let r = max(rad_(), vec2f(1e-4)); let k = length(q / r); return paint((k - 1.0) * min(r.x, r.y)); }"),
        shape("rectangle_image", "A rectangle with optional rounded corners.", |d| d.vec("size", "Size", "xy", &[0.6, 0.4], 0.0, 2.0).f("round", "Corner radius", 0.0, 0.0, 0.5), "fn px_(uv: vec2f) -> vec4f { let q = abs(sd(uv)) - size_() * 0.5 + p.round; return paint(length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - p.round); }"),
        shape("polygon", "Regular polygon or star.", |d| d.int("sides", "Sides", 5, 3, 24).f("radius", "Radius", 0.35, 0.0, 1.0).f("star", "Star depth", 0.0, 0.0, 0.95), "fn px_(uv: vec2f) -> vec4f { let q = sd(uv); let n = max(p.sides, 3.0); let a = PI / n; let t = atan2(q.x, q.y); let k = abs(fract(t / (2.0 * a) + 0.5) - 0.5) * 2.0 * a; let r = length(q); let v = vec2f(r * sin(k), r * cos(k)); let tip = vec2f(0.0, p.radius); let inn = p.radius * cos(a) * (1.0 - p.star); let w = vec2f(sin(a), cos(a)) * inn; let e = w - tip; let m = normalize(vec2f(-e.y, e.x)); return paint(dot(v - tip, m) * sign(dot(m, vec2f(0.0, 1.0)))); }"),
        sh("checker", g, "Checkerboard, stripes, dots or grid lines.", (0, 0), "fn px_(uv: vec2f) -> vec4f { let q = rot((uv - 0.5) * vec2f(aspect(), 1.0), radians(p.angle)) * p.count + vec2f(p.offx, p.offy); let f = fract(q); let k = i32(p.kind); var t = 0.0; let w = p.count * 1.0 / u.res.y;
  if (k == 0) { t = abs(floor(q.x) + floor(q.y)) % 2.0; } else if (k == 1) { t = smoothstep(-w, w, p.width - abs(f.x - 0.5)*2.0); } else if (k == 2) { t = 1.0 - smoothstep(p.width - w, p.width + w, length(f - 0.5) * 2.0); } else { let g = 1.0 - abs(f - 0.5) * 2.0; t = smoothstep(-w * 2.0, w * 2.0, p.width - min(g.x, g.y)); }
  return mix(pre(a_()), pre(b_()), t); }").menu("kind", "Pattern", "checker stripes dots grid").f("count", "Count", 8.0, 1.0, 64.0).f("width", "Width", 0.5, 0.0, 1.0).f("angle", "Rotate", 0.0, -180.0, 180.0).vec("off", "Offset", "xy", &[0.0], -1.0, 1.0).color("a", "Color A", [0.08, 0.08, 0.1, 1.0]).color("b", "Color B", [0.9, 0.9, 0.95, 1.0]),
        def(I, "text_image", g, "Draws text. Any TTF or OTF font can be loaded.", text).str("text", "Text", "hello").op("source", "Text from").f("size", "Size", 120.0, 4.0, 400.0).menu("align", "Align", "center left right").menu("valign", "Vertical", "center top bottom").vec("off", "Offset", "xy", &[0.0], -0.5, 0.5).f("leading", "Line spacing", 1.0, 0.5, 3.0).f("tracking", "Letter spacing", 0.0, -10.0, 50.0).tog("wrap", "Word wrap", false).tog("mono", "Monospace", false).file("font", "Font file").color("color", "Color", [1.0; 4]).color("bg", "Background", [0.0; 4]),
        def(I, "shader", g, "Write your own GPU shader in WGSL. Four inputs, multiple passes, parameters become uniforms.", user_shader).ins(0, 4).always().text(SHADER_TEMPLATE).op("source", "Code from").int("passes", "Passes", 1, 1, 16).vec("value", "Values", "0123", &[0.0], 0.0, 1.0),

        def(I, "render", s, "Draws 3D geometry components through a camera with lights.", render_op).always().no_follow().str("geometry", "Geometry", "geometry*").str("camera", "Camera", "camera1").str("lights", "Lights", "light*").tog("aa", "Antialias", true).menu("output", "Output", "color depth normal position uv").color("bg", "Background", [0.0; 4]).color("ambient", "Ambient light", [0.12, 0.12, 0.15, 1.0]).color("fogcolor", "Fog color", [0.0, 0.0, 0.0, 1.0]).f("fog", "Fog density", 0.0, 0.0, 1.0).tog("wires", "Show wireframe", false),
        def(I, "movie_in", s, "Loads an image or plays a video (decoded by ffmpeg).", movie_in).always().file("file", "File").tog("play", "Play", true).menu("mode", "Playback", "free timeline position").f("speed", "Speed", 1.0, 0.0, 4.0).f("position", "Position", 0.0, 0.0, 1.0).tog("loop", "Loop", true).pulse("cue", "Restart").pulse("reload", "Reload"),
        def(I, "camera_in", s, "Live video from a webcam.", camera_in).always().tog("on", "Active", false).str("device", "Device", "/dev/video0"),
        def(I, "movie_out", s, "Records to a video file, or saves a still.", movie_out).ins(1, 1).active().tog("record", "Record", false).file("file", "Video file").f("fps", "Frame rate", 60.0, 1.0, 120.0).menu("quality", "Quality", "high medium low lossless").file("still", "Still file").pulse("snapshot", "Save still"),
        def(I, "signal_to_image", s, "Turns channel samples into pixels.", from_signal).ins(1, 1).takes(Family::Signal).menu("layout", "Layout", "rows rgba"),
        def(I, "data_to_image", s, "Turns a table of numbers into a greyscale image.", from_data).ins(1, 1).takes(Family::Data),
        def(I, "panel_image", s, "Captures the background image of a panel component.", panel_img).always().op("panel", "Panel"),

        sh("level", a, "Brightness, contrast, gamma, range and inversion.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let s = t0(uv); let q = unpre(s); var c = q.rgb; c = (c - p.black) / max(p.white - p.black, 1e-5); c = mix(c, 1.0 - c, p.invert); c = pow(max(c, vec3f(0.0)), vec3f(1.0 / max(p.gamma, 1e-3))); c = (c - 0.5) * p.contrast + 0.5; c = c * p.bright; c = p.low + c * (p.high - p.low); if (p.clamp_ > 0.5) { c = clamp(c, vec3f(0.0), vec3f(1.0)); } return pre(vec4f(c, q.a)) * p.opacity; }").f("bright", "Brightness", 1.0, 0.0, 4.0).f("contrast", "Contrast", 1.0, 0.0, 4.0).f("gamma", "Gamma", 1.0, 0.1, 4.0).f("invert", "Invert", 0.0, 0.0, 1.0).f("black", "Black level", 0.0, 0.0, 1.0).f("white", "White level", 1.0, 0.0, 1.0).f("low", "Output low", 0.0, 0.0, 1.0).f("high", "Output high", 1.0, 0.0, 1.0).f("opacity", "Opacity", 1.0, 0.0, 1.0).tog("clamp_", "Clamp", false),
        sh("hsv_adjust", a, "Shift hue, saturation and value, optionally for one hue range.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let q = unpre(t0(uv)); var h = rgb2hsv(q.rgb); var w = 1.0; if (p.range < 1.0) { let d = abs(fract(h.x - p.center + 0.5) - 0.5) * 2.0; w = 1.0 - smoothstep(p.range, p.range + 0.1, d); } let n = vec3f(fract(h.x + p.hue + 1.0), clamp(h.y * p.sat, 0.0, 1.0), h.z * p.value); return pre(vec4f(mix(q.rgb, hsv2rgb(n), w), q.a)); }").f("hue", "Hue shift", 0.0, -0.5, 0.5).f("sat", "Saturation", 1.0, 0.0, 4.0).f("value", "Value", 1.0, 0.0, 4.0).f("center", "Hue center", 0.0, 0.0, 1.0).f("range", "Hue range", 1.0, 0.0, 1.0),
        sh("mono", a, "Greyscale, with an optional tint.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let l = luma(c.rgb); return vec4f(mix(c.rgb, l * vec3f(p.tintr, p.tintg, p.tintb), p.amount), c.a); }").f("amount", "Amount", 1.0, 0.0, 1.0).color("tint", "Tint", [1.0; 4]),
        sh("lookup", a, "Recolours through a gradient: brightness of input 1 picks a column of input 2.", (2, 2), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); var t = luma(unpre(c).rgb); if (p.channel > 0.5) { t = c[i32(p.channel) - 1]; } let k = t * p.scale + p.offset; let q = select(fract(k - 1e-5), 0.0, k <= 1e-5); return t1(vec2f(q, 0.5)) * select(1.0, c.a, p.keepalpha > 0.5); }").menu("channel", "Index from", "luminance red green blue alpha").f("scale", "Scale", 1.0, 0.0, 4.0).f("offset", "Offset", 0.0, 0.0, 1.0).tog("keepalpha", "Keep alpha", true),
        sh("channel_mix", a, "Rebuilds each channel from any other.", (1, 2), "fn pick(a: vec4f, b: vec4f, k: f32) -> f32 { let i = i32(k); if (i < 4) { return a[i]; } if (i < 8) { return b[i - 4]; } if (i == 8) { return 0.0; } if (i == 9) { return 1.0; } return luma(a.rgb); }\nfn px_(uv: vec2f) -> vec4f { let a = t0(uv); let b = t1(uv); return vec4f(pick(a, b, p.red), pick(a, b, p.green), pick(a, b, p.blue), pick(a, b, p.alpha)); }").menu("red", "Red", "r g b a r2 g2 b2 a2 zero one luma").menu("green", "Green", "g r b a r2 g2 b2 a2 zero one luma").menu("blue", "Blue", "b r g a r2 g2 b2 a2 zero one luma").menu("alpha", "Alpha", "a r g b r2 g2 b2 a2 zero one luma"),
        sh("posterize", a, "Quantizes colour into steps, with optional ordered dither.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let q = vec2u(uv * u.res); var b = 0u; let x = q.x ^ q.y; for (var i = 0u; i < 3u; i++) { b |= (((x >> i) & 1u) << (5u - 2u * i)) | (((q.y >> i) & 1u) << (4u - 2u * i)); } let d = (f32(b) / 64.0 - 0.5) * p.dither; let n = max(p.steps - 1.0, 1.0); return vec4f(floor(c.rgb * n + 0.5 + d) / n, c.a); }").f("steps", "Steps", 5.0, 2.0, 32.0).f("dither", "Dither", 0.0, 0.0, 1.0),
        sh("gradient", g, "Gradient of up to eight colours at any place, with a centre you can move. Good for flames and spotlights.", (0, 0), "fn px_(uv: vec2f) -> vec4f {
  let q = (uv - vec2f(p.cx, p.cy)) * vec2f(aspect(), 1.0); let k = i32(p.kind); var t = 0.0;
  if (k == 0) { t = uv.x - p.cx + 0.5; } else if (k == 1) { t = uv.y - p.cy + 0.5; } else if (k == 2) { t = length(q) * 2.0; } else if (k == 3) { t = atan2(q.y, q.x) / TAU + 0.5; } else { t = max(abs(q.x), abs(q.y)) * 2.0; }
  t = t / max(p.size, 1e-4) + p.phase; let e = i32(p.extend);
  if (e == 1 && (t < 0.0 || t > 1.0)) { return vec4f(0.0); }
  if (e == 2) { t = fract(t); } else if (e == 3) { t = 1.0 - abs(fract(t * 0.5) * 2.0 - 1.0); } else { t = clamp(t, 0.0, 1.0); }
  let at = array<f32, 8>(p.at1, p.at2, p.at3, p.at4, p.at5, p.at6, p.at7, p.at8); let c = array<vec4f, 8>(c1_(), c2_(), c3_(), c4_(), c5_(), c6_(), c7_(), c8_()); let n = i32(clamp(p.stops, 1.0, 8.0));
  // The nearest colours on either side, so the places can be in any order.
  var lo = -1; var hi = -1;
  for (var i = 0; i < n; i++) { if (at[i] <= t && (lo < 0 || at[i] >= at[lo])) { lo = i; } if (at[i] > t && (hi < 0 || at[i] < at[hi])) { hi = i; } }
  if (lo < 0) { lo = hi; } if (hi < 0) { hi = lo; }
  var m = clamp((t - at[lo]) / max(at[hi] - at[lo], 1e-6), 0.0, 1.0); if (p.blend > 1.5) { m = 0.0; } else if (p.blend > 0.5) { m = m * m * (3.0 - 2.0 * m); }
  let o = mix(c[lo], c[hi], m); return vec4f(o.rgb * o.a * p.bright, o.a);
}").menu("kind", "Type", "horizontal vertical radial circular box").int("stops", "Colors", 4, 1, 8).f("cx", "Center", 0.5, 0.0, 1.0).f("cy", "Center", 0.5, 0.0, 1.0).f("size", "Size", 1.0, 0.0, 4.0).f("phase", "Phase", 0.0, -1.0, 1.0).menu("extend", "Outside", "hold empty repeat mirror").menu("blend", "Between colors", "linear smooth steps").f("bright", "Brightness", 1.0, 0.0, 4.0).page("Colors").f("at1", "Place 1", 0.0, 0.0, 1.0).color("c1", "Color 1", [1.0, 1.0, 1.0, 1.0]).f("at2", "Place 2", 0.33, 0.0, 1.0).color("c2", "Color 2", [1.0, 0.5, 0.1, 1.0]).f("at3", "Place 3", 0.66, 0.0, 1.0).color("c3", "Color 3", [0.4, 0.05, 0.05, 1.0]).f("at4", "Place 4", 1.0, 0.0, 1.0).color("c4", "Color 4", [0.0, 0.0, 0.0, 1.0]).f("at5", "Place 5", 1.0, 0.0, 1.0).color("c5", "Color 5", [0.0, 0.0, 0.0, 1.0]).f("at6", "Place 6", 1.0, 0.0, 1.0).color("c6", "Color 6", [0.0, 0.0, 0.0, 1.0]).f("at7", "Place 7", 1.0, 0.0, 1.0).color("c7", "Color 7", [0.0, 0.0, 0.0, 1.0]).f("at8", "Place 8", 1.0, 0.0, 1.0).color("c8", "Color 8", [0.0, 0.0, 0.0, 1.0]),
        sh("particle_life", g, "Gives every particle of a picture of positions its own life. When it ends, the particle goes back to its place in input 2. Use it in a Feedback loop.", (2, 2), "fn dice(q: vec2u, k: u32) -> f32 { var h = (q.x * 1973u + q.y * 9277u + k * 26699u) | 1u; h = h * 747796405u + 2891336453u; h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u; h = (h >> 22u) ^ h; return f32(h >> 8u) / 16777216.0; }
fn px_(uv: vec2f) -> vec4f {
  let q = vec2u(uv * u.res); let k = u32(p.seed); let life = max(mix(min(p.shortest, p.longest), max(p.shortest, p.longest), dice(q, k)), 0.001);
  let now = u.time / life + dice(q, k + 1u); let born = floor(now) != floor((u.time - u.dt) / life + dice(q, k + 1u));
  if (p.output > 1.5) { return vec4f(vec3f(select(0.0, 1.0, born)), 1.0); } if (p.output > 0.5) { return vec4f(vec3f(fract(now)), 1.0); }
  if (born) { return t1(uv); } return t0(uv);
}").f("shortest", "Shortest life (s)", 1.0, 0.05, 20.0).f("longest", "Longest life (s)", 4.0, 0.05, 20.0).int("seed", "Seed", 1, 0, 100).menu("output", "Output", "positions age births"),
        sh("math_image", a, "Per-pixel arithmetic: add, multiply, then a function.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let s = t0(uv); var c = select(s.rgb, s.rgb, true) * p.mul + p.add; let k = i32(p.func); if (k == 1) { c = abs(c); } else if (k == 2) { c = fract(c); } else if (k == 3) { c = sin(c * TAU) * 0.5 + 0.5; } else if (k == 4) { c = sqrt(max(c, vec3f(0.0))); } else if (k == 5) { c = c * c; } else if (k == 6) { c = 1.0 / max(abs(c), vec3f(1e-5)); } else if (k == 7) { c = floor(c); } return vec4f(c * p.post, s.a); }").f("mul", "Multiply", 1.0, -4.0, 4.0).f("add", "Add", 0.0, -1.0, 1.0).menu("func", "Function", "none abs fract sine sqrt square inverse floor").f("post", "Post multiply", 1.0, 0.0, 4.0),
        sh("limit_image", a, "Clamps or wraps values into a range.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let s = t0(uv); let r = max(p.hi - p.lo, 1e-5); if (p.wrap > 0.5) { return vec4f(fract((s.rgb - p.lo) / r) * r + p.lo, s.a); } return vec4f(clamp(s.rgb, vec3f(p.lo), vec3f(max(p.hi, p.lo))), s.a); }").f("lo", "Minimum", 0.0, -1.0, 1.0).f("hi", "Maximum", 1.0, 0.0, 2.0).tog("wrap", "Wrap", false),
        sh("tonemap", a, "Compresses bright HDR values for display.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let s = t0(uv); let c = s.rgb * exp2(p.exposure); let k = i32(p.curve); var r = c / (1.0 + c); if (k == 1) { r = 1.0 - exp(-c); } else if (k == 2) { let x = max(c, vec3f(0.0)); r = clamp(x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0)); } return vec4f(r, s.a); }").f("exposure", "Exposure", 0.0, -5.0, 5.0).menu("curve", "Curve", "soft exponential filmic"),

        sh("blur", a, "Gaussian blur.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let r = max(p.size, 0.0); if (r < 0.1) { return tp(uv); } var dir = vec2f(1.0, 0.0); if (u.pass_ > 0.5) { dir = vec2f(0.0, 1.0); } let k = i32(p.direction); if ((k == 1 && u.pass_ > 0.5) || (k == 2 && u.pass_ < 0.5)) { return tp(uv); } let n = i32(clamp(ceil(r), 1.0, 48.0)); let st = r / f32(n); var s = vec4f(0.0); var w = 0.0; for (var i = -n; i <= n; i++) { let x = f32(i) / f32(n); let g = exp(-x * x * 4.0); let q = uv + dir * f32(i) * st * px(); if (p.extend > 0.5 || all(clamp(q, vec2f(0.0), vec2f(1.0)) == q)) { s += tp(q) * g; } w += g; } return s / w; }").f("size", "Size", 12.0, 0.0, 100.0).menu("direction", "Direction", "both horizontal vertical").menu("extend", "Outside pixels", "black hold").passes(2),
        sh("directional_blur", a, "Streaks along an angle, towards a point, or around it.", (1, 1), "fn px_(uv: vec2f) -> vec4f { var s = vec4f(0.0); let c = vec2f(p.cx, p.cy) + 0.5; let k = i32(p.kind); for (var i = 0; i < 48; i++) { let t = (f32(i) / 47.0 - 0.5) * p.amount; var q = uv; if (k == 0) { let a = radians(p.angle); q += vec2f(cos(a), sin(a) * aspect()) * t; } else if (k == 1) { q = c + (uv - c) * (1.0 + t); } else { let v = rot((uv - c) * vec2f(aspect(), 1.0), t * PI); q = c + v / vec2f(aspect(), 1.0); } s += t0(q); } return s / 48.0; }").menu("kind", "Type", "linear zoom spin").f("amount", "Amount", 0.1, 0.0, 1.0).f("angle", "Angle", 0.0, -180.0, 180.0).vec("c", "Center", "xy", &[0.0], -0.5, 0.5),
        sh("bloom", a, "Glow around bright areas.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let k = i32(u.pass_); if (k == 0) { let c = t0(uv); let l = max(c.r, max(c.g, c.b)); return c * smoothstep(p.threshold, p.threshold + 0.2 + 1e-4, l); }
  if (k < 7) { var dir = vec2f(1.0, 0.0); if (k % 2 == 0) { dir = vec2f(0.0, 1.0); } let r = p.size * pow(2.0, f32((k - 1) / 2)) * 0.25; var s = vec4f(0.0); var w = 0.0; for (var i = -8; i <= 8; i++) { let g = exp(-f32(i * i) / 24.0); s += tp(uv + dir * f32(i) * r * px() * 0.5) * g; w += g; } return s / w; }
  let b = tp(uv) * p.strength; let s = t0(uv); return vec4f(s.rgb + b.rgb * vec3f(p.tintr, p.tintg, p.tintb), max(s.a, clamp(b.a, 0.0, 1.0) * 0.999)); }").f("threshold", "Threshold", 0.6, 0.0, 2.0).f("size", "Size", 16.0, 0.0, 64.0).f("strength", "Strength", 1.0, 0.0, 4.0).color("tint", "Tint", [1.0; 4]).passes(8),
        sh("sharpen", a, "Sharpens, or softens with negative amounts.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let d = px() * p.radius; let c = t0(uv); let b = (t0(uv + vec2f(d.x, 0.0)) + t0(uv - vec2f(d.x, 0.0)) + t0(uv + vec2f(0.0, d.y)) + t0(uv - vec2f(0.0, d.y))) * 0.25; return vec4f(max(c.rgb + (c.rgb - b.rgb) * p.amount, vec3f(0.0)), c.a); }").f("amount", "Amount", 1.0, -1.0, 5.0).f("radius", "Radius", 1.0, 0.5, 8.0),
        sh("edge", a, "Outlines edges found in the image.", (1, 1), "fn l(q: vec2f) -> f32 { let c = t0(q); if (p.from_ > 0.5) { return c.a; } return luma(c.rgb); }\nfn px_(uv: vec2f) -> vec4f { let d = px() * p.width; var g = vec2f(0.0); g.x = l(uv + vec2f(d.x, d.y)) + 2.0 * l(uv + vec2f(d.x, 0.0)) + l(uv + vec2f(d.x, -d.y)) - l(uv + vec2f(-d.x, d.y)) - 2.0 * l(uv - vec2f(d.x, 0.0)) - l(uv - d); g.y = l(uv + d) + 2.0 * l(uv + vec2f(0.0, d.y)) + l(uv + vec2f(-d.x, d.y)) - l(uv + vec2f(d.x, -d.y)) - 2.0 * l(uv - vec2f(0.0, d.y)) - l(uv - d); let e = clamp((length(g) - p.threshold) * p.strength, 0.0, 1.0); let c = pre(color_()) * e; return c + t0(uv) * p.over * (1.0 - c.a); }").menu("from_", "Detect in", "luminance alpha").f("width", "Width", 1.0, 0.5, 10.0).f("threshold", "Threshold", 0.0, 0.0, 1.0).f("strength", "Strength", 1.0, 0.0, 10.0).color("color", "Color", [1.0; 4]).f("over", "Keep source", 0.0, 0.0, 1.0),
        sh("emboss", a, "Relief lighting from brightness.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let a = radians(p.angle); let d = vec2f(cos(a), sin(a)) * px() * p.width; let c = t0(uv); let e = (luma(t0(uv - d).rgb) - luma(t0(uv + d).rgb)) * p.strength; return vec4f(mix(vec3f(0.5 + e), c.rgb * (1.0 + e), p.mix_), c.a); }").f("angle", "Light angle", 45.0, -180.0, 180.0).f("width", "Width", 1.0, 0.5, 10.0).f("strength", "Strength", 2.0, 0.0, 10.0).f("mix_", "Keep color", 0.0, 0.0, 1.0),
        sh("normal_map", a, "Turns heights into surface normals.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let d = px(); let g = vec2f(luma(t0(uv - vec2f(d.x, 0.0)).rgb) - luma(t0(uv + vec2f(d.x, 0.0)).rgb), luma(t0(uv - vec2f(0.0, d.y)).rgb) - luma(t0(uv + vec2f(0.0, d.y)).rgb)) * p.height * 10.0; return vec4f(normalize(vec3f(g, 1.0)) * 0.5 + 0.5, 1.0); }").f("height", "Height", 1.0, 0.0, 10.0),
        sh("grain", a, "Film grain, scan lines and vignette.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let n = hash3(vec3f(floor(uv * u.res / max(p.size, 1.0)), u.frame)).x - 0.5; var r = c.rgb + n * p.amount * c.a; r *= 1.0 - p.lines * (0.5 + 0.5 * sin(uv.y * p.count * TAU)); let q = uv - 0.5; r *= 1.0 - p.vignette * smoothstep(0.2, 0.85, length(q) * 1.4); return vec4f(r, c.a); }").f("amount", "Grain", 0.1, 0.0, 1.0).f("size", "Grain size", 1.0, 1.0, 8.0).f("lines", "Scan lines", 0.0, 0.0, 1.0).f("count", "Line count", 240.0, 10.0, 1080.0).f("vignette", "Vignette", 0.0, 0.0, 1.0),

        def(I, "composite", c, "Layers any number of images. The first input is on top.", composite).ins(1, 16).menu("operation", "Operation", "over under add subtract inside outside atop multiply screen overlay difference lighten darken hardlight dodge burn exclusion hue").f("opacity", "Opacity", 1.0, 0.0, 1.0),
        sh("cross_image", c, "Fades or wipes between two images.", (2, 2), "fn px_(uv: vec2f) -> vec4f { let k = i32(p.kind); var m = p.cross; if (k == 1) { m = smoothstep(0.0, p.soft + 1e-4, p.cross * (1.0 + p.soft) - uv.x); } else if (k == 2) { m = smoothstep(0.0, p.soft + 1e-4, p.cross * (1.0 + p.soft) - uv.y); } else if (k == 3) { m = smoothstep(0.0, p.soft + 1e-4, p.cross * (1.0 + p.soft) - length((uv - 0.5) * vec2f(aspect(), 1.0)) / length(vec2f(aspect(), 1.0) * 0.5)); } else if (k == 4) { m = smoothstep(0.0, p.soft + 1e-4, p.cross * (1.0 + p.soft) - luma(t0(uv).rgb)); } return mix(t0(uv), t1(uv), m); }").f("cross", "Cross", 0.5, 0.0, 1.0).menu("kind", "Transition", "fade wipe-x wipe-y iris luma").f("soft", "Softness", 0.1, 0.0, 1.0),
        sh("matte", c, "Shows input 1 where input 3 is bright, input 2 elsewhere.", (3, 3), "fn px_(uv: vec2f) -> vec4f { let m = t2(uv); var k = luma(m.rgb); if (p.channel > 0.5) { k = m.a; } return mix(t1(uv), t0(uv), clamp(mix(k, 1.0 - k, p.invert), 0.0, 1.0)); }").menu("channel", "Matte from", "luminance alpha").tog("invert", "Invert", false),
        sh("layout_image", c, "Places up to four images side by side.", (1, 4), "fn px_(uv: vec2f) -> vec4f { let n = u.count; var g = vec2f(ceil(sqrt(n)), 0.0); if (p.arrange == 1.0) { g.x = n; } else if (p.arrange == 2.0) { g.x = 1.0; } g.y = ceil(n / g.x); let q = vec2f(uv.x, 1.0 - uv.y) * g; let c = floor(q); let i = i32(c.x + c.y * g.x); let f0_ = (fract(q) - 0.5) / (1.0 - p.gap) + 0.5; if (any(f0_ < vec2f(0.0)) || any(f0_ > vec2f(1.0)) || i >= i32(n)) { return vec4f(0.0); } var cell = u.res / g; let sz = u.size[i].xy; var f = f0_; if (p.keep > 0.5) { let r = (sz.x / sz.y) / (cell.x / cell.y); f = (f - 0.5) * select(vec2f(1.0 / r, 1.0), vec2f(1.0, r), r > 1.0) + 0.5; if (any(f < vec2f(0.0)) || any(f > vec2f(1.0))) { return vec4f(0.0); } } f.y = 1.0 - f.y; if (i == 0) { return t0(f); } if (i == 1) { return t1(f); } if (i == 2) { return t2(f); } return t3(f); }").menu("arrange", "Arrange", "grid row column").f("gap", "Gap", 0.0, 0.0, 0.5).tog("keep", "Keep proportions", true),
        def(I, "feedback", c, "Last frame's result of another operator, for trails and simulations.", feedback).ins(0, 1).always().no_follow().op("target", "Target").pulse("reset", "Reset").tog("bypass", "Hold reset", false),
        def(I, "cache_image", c, "Remembers recent frames and plays one back with a delay.", cache).ins(1, 1).always().int("frames", "Frames kept", 30, 1, 240).int("index", "Delay (frames)", 10, 0, 240).tog("record", "Record", true),
        def(I, "hold_image", c, "Freezes the current picture.", hold).ins(1, 1).always().tog("freeze", "Freeze", false),

        sh("transform_image", d, "Move, rotate, scale and tile.", (1, 2), "fn px_(uv: vec2f) -> vec4f { let a = vec2f(aspect(), 1.0); let pv = vec2f(p.px, p.py) + 0.5; var q = (uv - pv - vec2f(p.tx, p.ty)) * a; q = rot(q, -radians(p.angle)) / a; q = q / max(abs(vec2f(p.sx, p.sy) * p.scale), vec2f(1e-5)) * sign(vec2f(p.sx, p.sy)); q += pv; let r = t0x(q, p.extend); let b = t1(uv); return r + b * (1.0 - r.a); }").vec("t", "Translate", "xy", &[0.0], -1.0, 1.0).f("angle", "Rotate", 0.0, -180.0, 180.0).vec("s", "Scale", "xy", &[1.0], 0.0, 4.0).f("scale", "Uniform scale", 1.0, 0.0, 4.0).vec("p", "Pivot", "xy", &[0.0], -0.5, 0.5).menu("extend", "Outside", "empty hold repeat mirror"),
        sh("flip", d, "Mirror or turn by quarters.", (1, 1), "fn px_(uv: vec2f) -> vec4f { var q = uv; if (p.quarter == 1.0) { q = vec2f(q.y, 1.0 - q.x); } else if (p.quarter == 2.0) { q = 1.0 - q; } else if (p.quarter == 3.0) { q = vec2f(1.0 - q.y, q.x); } if (p.x > 0.5) { q.x = 1.0 - q.x; } if (p.y > 0.5) { q.y = 1.0 - q.y; } return t0(q); }").tog("x", "Horizontal", false).tog("y", "Vertical", false).int("quarter", "Quarter turns", 0, 0, 3),
        sh("crop", d, "Cuts out a region.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let a = vec2f(p.left, p.bottom); let b = vec2f(p.right, p.top); if (p.stretch > 0.5) { return t0(mix(a, b, uv)); } return t0(uv) * f32(all(uv >= a) && all(uv <= b)); }").f("left", "Left", 0.0, 0.0, 1.0).f("right", "Right", 1.0, 0.0, 1.0).f("bottom", "Bottom", 0.0, 0.0, 1.0).f("top", "Top", 1.0, 0.0, 1.0).tog("stretch", "Stretch to fill", false),
        sh("fit_image", d, "Scales into a new resolution, keeping proportions. Set the size on Common.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let r = (u.size[0].x / u.size[0].y) / aspect(); var q = uv - 0.5; let k = i32(p.mode_); if ((k == 0) == (r > 1.0) && k < 2) { q.y *= r; } else if (k < 2) { q.x /= r; } q += 0.5; if (any(q < vec2f(0.0)) || any(q > vec2f(1.0))) { return pre(bg_()); } return t0(q); }").menu("mode_", "Mode", "inside fill stretch").color("bg", "Background", [0.0, 0.0, 0.0, 1.0]),
        sh("tile", d, "Repeats the image in a grid, with optional mirroring and offset rows.", (1, 1), "fn px_(uv: vec2f) -> vec4f { var q = uv * vec2f(p.nx, p.ny); q.x += p.shift * floor(q.y); if (p.mirror > 0.5) { return t0(mirror(q)); } return t0x(q, 2.0); }").vec("n", "Repeat", "xy", &[2.0], 1.0, 16.0).f("shift", "Row offset", 0.0, 0.0, 1.0).tog("mirror", "Mirror", false),
        sh("kaleidoscope", d, "Folds the image into mirrored wedges.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let a = vec2f(aspect(), 1.0); let c = vec2f(p.cx, p.cy); let q = (uv - 0.5 - c) * a; let n = TAU / max(p.segments, 1.0); var t = atan2(q.y, q.x) + radians(p.angle); t = abs((fract(t / n) - 0.5) * n); let r = length(q) / max(p.zoom, 1e-3); return t0(mirror(vec2f(cos(t + radians(p.source)), sin(t + radians(p.source))) * r / a + 0.5)); }").int("segments", "Segments", 6, 1, 32).f("angle", "Rotate", 0.0, -180.0, 180.0).f("source", "Source angle", 0.0, -180.0, 180.0).f("zoom", "Zoom", 1.0, 0.1, 4.0).vec("c", "Center", "xy", &[0.0], -0.5, 0.5),
        sh("displace", d, "Pushes pixels of input 1 by the colours of input 2.", (2, 2), "fn px_(uv: vec2f) -> vec4f { let m = t1(uv); return t0x(uv + (m.rg - p.mid) * vec2f(p.wx, p.wy), p.extend); }").vec("w", "Weight", "xy", &[0.1], -1.0, 1.0).f("mid", "Midpoint", 0.5, 0.0, 1.0).menu("extend", "Outside", "empty hold repeat mirror"),
        sh("remap", d, "Uses red and green of input 2 as coordinates into input 1.", (2, 2), "fn px_(uv: vec2f) -> vec4f { let m = t1(uv); return t0x(m.rg, p.extend) * m.a; }").menu("extend", "Outside", "empty hold repeat mirror"),
        sh("lens", d, "Barrel and pincushion distortion with colour fringing.", (1, 1), "fn q(uv: vec2f, k: f32) -> vec2f { let c = (uv - 0.5) * vec2f(aspect(), 1.0); let r = dot(c, c); return c * (1.0 + k * r + p.quartic * r * r) / p.zoom / vec2f(aspect(), 1.0) + 0.5; }\nfn px_(uv: vec2f) -> vec4f { let a = t0x(q(uv, p.amount - p.fringe), p.extend); let b = t0x(q(uv, p.amount), p.extend); let c = t0x(q(uv, p.amount + p.fringe), p.extend); return vec4f(a.r, b.g, c.b, max(a.a, max(b.a, c.a))); }").f("amount", "Distortion", 0.3, -2.0, 2.0).f("quartic", "Edge distortion", 0.0, -2.0, 2.0).f("fringe", "Color fringe", 0.0, 0.0, 0.5).f("zoom", "Zoom", 1.0, 0.5, 2.0).menu("extend", "Outside", "empty hold repeat mirror"),
        sh("ripple", d, "Waves or a swirl.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let a = vec2f(aspect(), 1.0); let q = (uv - 0.5) * a; let k = i32(p.kind); let r = length(q); var v = q; if (k == 0) { v += normalize(q + 1e-6) * sin(r * p.freq * TAU - p.phase * TAU) * p.amount; } else if (k == 1) { v.y += sin(q.x * p.freq * TAU + p.phase * TAU) * p.amount; } else { v = rot(q, p.amount * 20.0 * exp(-r * p.freq) + p.phase * TAU); } return t0x(v / a + 0.5, p.extend); }").menu("kind", "Type", "rings waves swirl").f("amount", "Amount", 0.03, -0.5, 0.5).f("freq", "Frequency", 5.0, 0.0, 30.0).f("phase", "Phase", 0.0, 0.0, 1.0).menu("extend", "Outside", "mirror empty hold repeat"),
        sh("polar", d, "Converts between straight and polar coordinates.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let q = (uv - 0.5) * vec2f(aspect(), 1.0); if (p.kind < 0.5) { return t0x(vec2f(atan2(q.y, q.x) / TAU + 0.5, length(q) * 2.0), 2.0); } let a = (uv.x - 0.5) * TAU; return t0(vec2f(cos(a), sin(a)) * uv.y * 0.5 / vec2f(aspect(), 1.0) + 0.5); }").menu("kind", "Direction", "to-polar from-polar"),
        sh("pixelate", d, "Large square, dot or hexagon pixels.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let s = max(p.size, 1.0) / u.res; let c = (floor(uv / s) + 0.5) * s; let v = t0(c); if (p.kind < 0.5) { return v; } let d = length((uv - c) / s) * 2.0; var r = 1.0; if (p.kind > 1.5) { r = sqrt(luma(v.rgb)) * 1.2; } return v * (1.0 - smoothstep(r - 0.15, r, d)); }").f("size", "Size", 16.0, 1.0, 128.0).menu("kind", "Shape", "square dot halftone"),
        sh("corner_pin", d, "Stretches the image onto four corners, for projection mapping.", (1, 1), "fn cr(a: vec2f, b: vec2f) -> f32 { return a.x * b.y - a.y * b.x; }\nfn px_(uv: vec2f) -> vec4f { let a = vec2f(p.blx, p.bly); let b = vec2f(p.brx, p.bry); let c = vec2f(p.trx, p.try_); let d = vec2f(p.tlx, p.tly);
  let d1 = b - c; let d2 = d - c; let s = a - b + c - d; let den = cr(d1, d2); let g = cr(s, d2) / den; let h = cr(d1, s) / den; let m = mat3x3f(vec3f(b - a + g * b, g), vec3f(d - a + h * d, h), vec3f(a, 1.0)); let x = m[0]; let y = m[1]; let z = m[2]; let q = vec3f(uv, 1.0); let D = dot(x, cross(y, z)); let r = vec3f(dot(q, cross(y, z)), dot(x, cross(q, z)), dot(x, cross(y, q))) / D; return t0x(r.xy / r.z, 0.0) * f32(r.z > 0.0); }").vec("bl", "Bottom left", "xy", &[0.0, 0.0], 0.0, 1.0).vec("br", "Bottom right", "xy", &[1.0, 0.0], 0.0, 1.0).f("trx", "Top right X", 1.0, 0.0, 1.0).f("try_", "Top right Y", 1.0, 0.0, 1.0).vec("tl", "Top left", "xy", &[0.0, 1.0], 0.0, 1.0),
        sh("slope_image", a, "Difference between neighbouring pixels.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let d = px() * p.step_; let c = vec2f(luma(t0(uv + vec2f(d.x, 0.0)).rgb) - luma(t0(uv - vec2f(d.x, 0.0)).rgb), luma(t0(uv + vec2f(0.0, d.y)).rgb) - luma(t0(uv - vec2f(0.0, d.y)).rgb)); return vec4f(c * p.strength + p.offset, 0.0, 1.0); }").f("step_", "Step", 1.0, 1.0, 16.0).f("strength", "Strength", 1.0, 0.0, 20.0).f("offset", "Offset", 0.5, 0.0, 1.0),

        sh("threshold", k, "Black and white by brightness.", (1, 1), "fn px_(uv: vec2f) -> vec4f { let c = t0(uv); let l = luma(unpre(c).rgb); let m = smoothstep(p.level - p.soft - 1e-4, p.level + p.soft + 1e-4, l); let k = mix(m, 1.0 - m, p.invert); if (p.alpha > 0.5) { return c * k; } return vec4f(vec3f(k), c.a); }").f("level", "Threshold", 0.5, 0.0, 1.0).f("soft", "Softness", 0.0, 0.0, 0.5).tog("invert", "Invert", false).tog("alpha", "Key source", false),
        sh("chroma_key", k, "Removes a background colour.", (1, 2), "fn px_(uv: vec2f) -> vec4f { let c = unpre(t0(uv)); let K = rgb2hsv(vec3f(p.keyr, p.keyg, p.keyb)); let h = rgb2hsv(c.rgb); let dh = abs(fract(h.x - K.x + 0.5) - 0.5) * 2.0; let d = dh + max(0.0, p.minsat - h.y) * 4.0 + max(0.0, p.minval - h.z) * 4.0; let a = smoothstep(p.range, p.range + p.soft + 1e-4, d); var r = c.rgb; if (p.spill > 0.0) { if (K.x > 0.2 && K.x < 0.5) { r.g = mix(r.g, min(r.g, max(r.r, r.b)), p.spill); } else if (K.x < 0.8 && K.x > 0.5) { r.b = mix(r.b, min(r.b, max(r.r, r.g)), p.spill); } } let o = vec4f(r, 1.0) * a * c.a; return o + t1(uv) * (1.0 - o.a); }").color("key", "Key color", [0.0, 1.0, 0.0, 1.0]).f("range", "Hue range", 0.2, 0.0, 1.0).f("soft", "Softness", 0.1, 0.0, 0.5).f("minsat", "Min saturation", 0.2, 0.0, 1.0).f("minval", "Min brightness", 0.1, 0.0, 1.0).f("spill", "Despill", 0.5, 0.0, 1.0),
        sh("flow", k, "Estimates motion between this frame and a delayed one (input 2).", (2, 2), "fn l(t: vec4f) -> f32 { return luma(t.rgb); }\nfn px_(uv: vec2f) -> vec4f { let d = px() * p.radius; let gx = l(t0(uv + vec2f(d.x, 0.0))) - l(t0(uv - vec2f(d.x, 0.0))) + l(t1(uv + vec2f(d.x, 0.0))) - l(t1(uv - vec2f(d.x, 0.0))); let gy = l(t0(uv + vec2f(0.0, d.y))) - l(t0(uv - vec2f(0.0, d.y))) + l(t1(uv + vec2f(0.0, d.y))) - l(t1(uv - vec2f(0.0, d.y))); let t = l(t0(uv)) - l(t1(uv)); let m = sqrt(gx * gx + gy * gy + 1e-3); let f = -vec2f(gx, gy) / m * t * p.strength * step(p.threshold, abs(t)); return vec4f(f + p.offset, 0.0, 1.0); }").f("radius", "Radius", 2.0, 1.0, 16.0).f("strength", "Strength", 2.0, 0.0, 20.0).f("threshold", "Threshold", 0.02, 0.0, 0.5).f("offset", "Offset", 0.5, 0.0, 1.0),
        sh("reaction", g, "Reaction-diffusion step. Loop it through a Feedback operator.", (1, 2), "fn l(q: vec2f) -> vec2f { return textureSampleLevel(prev, s_repeat, fl(q), 0.0).rg; }\nfn px_(uv: vec2f) -> vec4f { let d = px(); let c = l(uv); let n = (l(uv + vec2f(d.x, 0.0)) + l(uv - vec2f(d.x, 0.0)) + l(uv + vec2f(0.0, d.y)) + l(uv - vec2f(0.0, d.y))) * 0.2 + (l(uv + d) + l(uv - d) + l(uv + vec2f(d.x, -d.y)) + l(uv + vec2f(-d.x, d.y))) * 0.05 - c; let r = c.x * c.y * c.y; let s = luma(t1(uv).rgb) * p.seed; return vec4f(clamp(c.x + n.x * p.da - r + p.feed * (1.0 - c.x), 0.0, 1.0), clamp(c.y + n.y * p.db + r - (p.kill + p.feed) * c.y + s, 0.0, 1.0), 0.0, 1.0); }").f("feed", "Feed", 0.037, 0.0, 0.1).f("kill", "Kill", 0.06, 0.0, 0.1).f("da", "Diffuse A", 1.0, 0.0, 1.0).f("db", "Diffuse B", 0.5, 0.0, 1.0).f("seed", "Seed from input 2", 0.1, 0.0, 1.0).passes(12),
    ];
    for o in ops { v.push(o.common()); }
}
