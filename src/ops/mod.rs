//! Operator registry. Each family module contributes definitions built with the small DSL below.
use crate::data::Out;
use crate::engine::Cx;
use crate::graph::{Family, Kind, ParamDef, Value};
use std::sync::{Arc, OnceLock};
pub mod image;
pub mod signal;
pub mod sound_in;
pub mod mesh;
pub mod data;
pub mod comp;
pub mod image_more;
pub mod signal_more;
pub mod device_more;
pub mod mesh_more;
pub mod points;
pub mod comp_more;
pub mod data_ideas;
pub mod grid;

pub type Res = Result<Out, String>;
pub type CookFn = fn(&mut Cx) -> Res;
pub struct OpDef {
    pub ty: &'static str, pub label: String, pub family: Family, pub group: &'static str, pub help: &'static str,
    pub params: Vec<Arc<ParamDef>>, pub min_in: usize, pub max_in: usize, pub in_family: Option<Family>, pub out_family: Option<Family>,
    /// Re-cook every frame it is looked at (time dependent).
    pub always: bool,
    /// Cook every frame even when nothing looks at it (outputs, callbacks).
    pub active: bool,
    /// Path parameters count as dependencies.
    pub follow: bool,
    pub cook: CookFn, pub shader: &'static str, pub passes: u32, pub text: &'static str,
    /// Names of the connectors, for operators whose inputs and outputs differ in meaning.
    pub pins: &'static [&'static str], pub outs: &'static [&'static str],
    page: &'static str,
}
impl PartialEq for OpDef { fn eq(&self, o: &Self) -> bool { self.ty == o.ty } }
impl std::fmt::Debug for OpDef { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(self.ty) } }

pub fn all() -> &'static [OpDef] {
    static R: OnceLock<Vec<OpDef>> = OnceLock::new();
    R.get_or_init(|| { let mut v = vec![]; comp::register(&mut v); image::register(&mut v); signal::register(&mut v); sound_in::register(&mut v); mesh::register(&mut v); data::register(&mut v);
        image_more::register(&mut v); signal_more::register(&mut v); device_more::register(&mut v); mesh_more::register(&mut v); points::register(&mut v); comp_more::register(&mut v); data_ideas::register(&mut v); grid::register(&mut v); v })
}
pub fn find(ty: &str) -> Option<&'static OpDef> {
    let ty = if ty == "petgrid" { "loomengrid" } else { ty }; // its name in projects from before 0.13
    static M: OnceLock<std::collections::HashMap<&'static str, usize>> = OnceLock::new();
    M.get_or_init(|| all().iter().enumerate().map(|(i, d)| (d.ty, i)).collect()).get(ty).map(|i| &all()[*i])
}

pub fn def(family: Family, ty: &'static str, group: &'static str, help: &'static str, cook: CookFn) -> OpDef {
    let base = ty.strip_suffix(&format!("_{}", family.name().to_lowercase())).unwrap_or(ty);
    let mut label = base.replace('_', " "); if let Some(c) = label.get_mut(0..1) { c.make_ascii_uppercase(); }
    OpDef { ty, label, family, group, help, params: vec![], min_in: 0, max_in: 0, in_family: None, out_family: None, always: false, active: false, follow: true, cook, shader: "", passes: 1, text: "", pins: &[], outs: &[], page: "Main" }
}
impl OpDef {
    fn p(mut self, name: String, label: String, kind: Kind, default: Value, group: &str, color: bool) -> Self {
        debug_assert!(!self.params.iter().any(|p| p.name == name), "{}: duplicate parameter {name}", self.ty);
        self.params.push(Arc::new(ParamDef { name, label, page: self.page.into(), kind, default, group: group.into(), color })); self
    }
    pub fn page(mut self, p: &'static str) -> Self { self.page = p; self }
    pub fn f(self, n: &str, l: &str, d: f32, min: f32, max: f32) -> Self { self.p(n.into(), l.into(), Kind::Float { min, max }, num(d), "", false) }
    pub fn int(self, n: &str, l: &str, d: i32, min: i32, max: i32) -> Self { self.p(n.into(), l.into(), Kind::Int { min, max }, Value::Num(d as f64), "", false) }
    pub fn tog(self, n: &str, l: &str, d: bool) -> Self { self.p(n.into(), l.into(), Kind::Toggle, Value::Num(d as u8 as f64), "", false) }
    pub fn menu(self, n: &str, l: &str, o: &str) -> Self { let v: Vec<String> = o.split(' ').map(String::from).collect(); let d = v[0].clone(); self.p(n.into(), l.into(), Kind::Menu(v), Value::Str(d), "", false) }
    pub fn str(self, n: &str, l: &str, d: &str) -> Self { self.p(n.into(), l.into(), Kind::Str, Value::Str(d.into()), "", false) }
    pub fn file(self, n: &str, l: &str) -> Self { self.p(n.into(), l.into(), Kind::File, Value::Str(String::new()), "", false) }
    pub fn op(self, n: &str, l: &str) -> Self { self.p(n.into(), l.into(), Kind::Op, Value::Str(String::new()), "", false) }
    pub fn pulse(self, n: &str, l: &str) -> Self { self.p(n.into(), l.into(), Kind::Pulse, Value::Num(0.0), "", false) }
    /// Vector parameter: one float per letter of `suffix`.
    pub fn vec(mut self, g: &str, l: &str, suffix: &str, d: &[f32], min: f32, max: f32) -> Self { for (i, c) in suffix.chars().enumerate() { self = self.p(format!("{g}{c}"), l.into(), Kind::Float { min, max }, num(d[i.min(d.len() - 1)]), g, false); } self }
    pub fn color(mut self, g: &str, l: &str, d: [f32; 4]) -> Self { for (i, c) in "rgba".chars().enumerate() { self = self.p(format!("{g}{c}"), l.into(), Kind::Float { min: 0.0, max: 1.0 }, num(d[i]), g, true); } self }
    pub fn xf(self) -> Self { self.vec("t", "Translate", "xyz", &[0.0], -5.0, 5.0).vec("r", "Rotate", "xyz", &[0.0], -180.0, 180.0).vec("s", "Scale", "xyz", &[1.0], 0.0, 5.0).f("scale", "Uniform scale", 1.0, 0.0, 5.0) }
    pub fn ins(mut self, min: usize, max: usize) -> Self { self.min_in = min; self.max_in = max; self }
    pub fn takes(mut self, f: Family) -> Self { self.in_family = Some(f); self }
    pub fn gives(mut self, f: Family) -> Self { self.out_family = Some(f); self }
    pub fn always(mut self) -> Self { self.always = true; self }
    pub fn active(mut self) -> Self { self.active = true; self.always = true; self }
    pub fn no_follow(mut self) -> Self { self.follow = false; self }
    pub fn text(mut self, t: &'static str) -> Self { self.text = t; self }
}
fn num(f: f32) -> Value { Value::Num(format!("{f}").parse().unwrap()) }

/// Matrix from translate/rotate/scale parameters of a component or operator.
pub fn matrix(t: glam::Vec3, r: glam::Vec3, s: glam::Vec3) -> glam::Mat4 {
    glam::Mat4::from_scale_rotation_translation(s, glam::Quat::from_euler(glam::EulerRot::ZYX, r.z.to_radians(), r.y.to_radians(), r.x.to_radians()), t)
}
/// Pass the first input through, or nothing.
pub fn pass_through(cx: &mut Cx) -> Res { Ok(cx.ins.first().cloned().unwrap_or_default()) }
/// `switch`: pick an input by index.
pub fn switch(cx: &mut Cx) -> Res { let n = cx.ins.len(); if n == 0 { return Ok(Out::None); } let k = cx.i("index").rem_euclid(n as i32) as usize; Ok(cx.ins[k].clone()) }
pub fn select(cx: &mut Cx) -> Res {
    if cx.s("op").is_empty() { return Err("choose an operator".into()); }
    let want = cx.ty.family;
    let o = cx.refer("op");
    let ok = matches!((&o, want), (Out::Image(_), Family::Image) | (Out::Signal(_), Family::Signal) | (Out::Mesh(_), Family::Mesh) | (Out::Data(_), Family::Data) | (Out::Material(_), Family::Material) | (Out::Points(_), Family::Points));
    if ok { Ok(o) } else { Err(format!("'{}' has no {} output", cx.s("op"), want.name())) }
}
/// Null, switch, select, in and out exist in every wire-carrying family.
pub fn plumbing(v: &mut Vec<OpDef>, f: Family, n: [&'static str; 5]) {
    v.push(def(f, n[0], "Utility", "Passes its input through unchanged. A stable place to reference from elsewhere.", pass_through).ins(1, 1));
    v.push(def(f, n[1], "Utility", "Outputs one of its inputs, chosen by index.", switch).int("index", "Index", 0, 0, 15).ins(0, 16));
    v.push(def(f, n[2], "Utility", "Fetches the result of any operator by path, without a wire.", select).op("op", "Operator"));
    if n[3].is_empty() { return; }
    v.push(def(f, n[3], "Utility", "An input connector of the surrounding component. Its own input is the fallback.", pass_through).ins(0, 1));
    v.push(def(f, n[4], "Utility", "An output connector of the surrounding component.", pass_through).ins(1, 1));
}
