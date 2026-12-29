//! The document: nodes, parameters, wires and the component hierarchy.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub type NodeId = u32;
pub const ROOT: NodeId = 0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Family { Image, Signal, Mesh, Data, Material, Component, Points, Grid }

impl Family {
    pub const ALL: [Family; 8] = [Family::Component, Family::Image, Family::Signal, Family::Mesh, Family::Points, Family::Material, Family::Data, Family::Grid];
    pub fn name(self) -> &'static str {
        match self { Family::Image => "Image", Family::Signal => "Signal", Family::Mesh => "Mesh", Family::Data => "Data", Family::Material => "Material", Family::Component => "Component", Family::Points => "Points", Family::Grid => "Grid" }
    }
    pub fn color(self) -> [u8; 3] {
        match self {
            Family::Image => [240, 113, 103], Family::Signal => [94, 196, 182], Family::Mesh => [246, 189, 96],
            Family::Data => [160, 160, 214], Family::Material => [214, 140, 190], Family::Component => [140, 170, 190], Family::Points => [115, 218, 202], Family::Grid => [255, 158, 100],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Float { min: f32, max: f32 },
    Int { min: i32, max: i32 },
    Toggle,
    Menu(Vec<String>),
    Str,
    File,
    /// Path to another operator.
    Op,
    Pulse,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamDef {
    pub name: String,
    pub label: String,
    pub page: String,
    pub kind: Kind,
    pub default: Value,
    /// Parameters sharing a non-empty group are drawn on a single row ("t" for tx/ty/tz).
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub color: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value { Num(f64), Str(String) }

impl Value {
    pub fn num(&self) -> f64 { match self { Value::Num(n) => *n, Value::Str(s) => s.trim().parse().unwrap_or(0.0) } }
    pub fn text(&self) -> String { match self { Value::Num(n) => fmt_num(*n), Value::Str(s) => s.clone() } }
}

pub fn fmt_num(n: f64) -> String {
    if n == n.trunc() && n.abs() < 1e15 { format!("{}", n as i64) } else {
        let s = format!("{:.6}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[derive(Clone, Debug)]
pub struct Param { pub def: Arc<ParamDef>, pub value: Value, pub expr: Option<String> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub struct Wire { pub node: NodeId, #[serde(default)] pub out: usize }

#[derive(Clone, Debug)]
pub struct Node {
    pub id: NodeId,
    pub name: String,
    pub ty: &'static crate::ops::OpDef,
    pub parent: NodeId,
    pub children: Vec<NodeId>,
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub params: Vec<Param>,
    pub inputs: Vec<Option<Wire>>,
    pub bypass: bool,
    /// Shown in the network background (images) or drawn by the parent geometry (meshes).
    pub display: bool,
    pub viewer: bool,
    pub comment: String,
    pub text: String,
    /// Bumped by scripts and the editor whenever `text` or a pulse changes.
    pub touched: u64,
}

impl Node {
    pub fn family(&self) -> Family { self.ty.family }
    pub fn is_comp(&self) -> bool { self.ty.family == Family::Component }
    pub fn param(&self, n: &str) -> Option<&Param> { self.params.iter().find(|p| p.def.name == n) }
    pub fn param_mut(&mut self, n: &str) -> Option<&mut Param> { self.params.iter_mut().find(|p| p.def.name == n) }
    pub fn set(&mut self, n: &str, v: Value) -> bool {
        match self.param_mut(n) { Some(p) => { p.value = v; p.expr = None; true } None => false }
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct NodeFile {
    id: NodeId, name: String, #[serde(rename = "type")] ty: String, parent: NodeId, pos: [f32; 2],
    #[serde(default)] size: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] values: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] exprs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] custom: Vec<ParamDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] inputs: Vec<Option<Wire>>,
    #[serde(default)] bypass: bool, #[serde(default)] display: bool, #[serde(default)] viewer: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")] comment: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Timeline { pub fps: f64, pub start: i64, pub end: i64, pub looping: bool, pub bpm: f64 }
impl Default for Timeline { fn default() -> Self { Timeline { fps: 60.0, start: 1, end: 600, looping: true, bpm: 120.0 } } }

#[derive(Serialize, Deserialize)]
struct ProjectFile { format: u32, #[serde(default)] kit: Option<Kit>, timeline: Timeline, nodes: Vec<NodeFile> }

/// What a project is for. It decides which operators the add menu offers.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)] #[serde(rename_all = "lowercase")]
pub enum Kit { Designer, Grid, #[default] Both }
impl Kit {
    pub fn name(self) -> String { Kit::ALL.iter().find(|k| k.0 == self).map_or("both".into(), |k| k.1.to_lowercase()) }
    pub const ALL: [(Kit, &str, &str); 3] = [(Kit::Designer, "Designer", "Visuals: images, 3D, points, signals and data."), (Kit::Grid, "Grid", "Sound: a modular synthesizer, ready to play."), (Kit::Both, "Both", "Everything together, so that sound and picture can drive each other.")];
    /// Whether the add menu shows an operator, inside or outside a LoomenGrid. Grid modules only live inside one.
    pub fn offers(self, d: &crate::ops::OpDef, inside: bool) -> bool { let module = d.family == Family::Grid; if module && !inside || d.ty == "loomengrid" && inside { return false; } match self { Kit::Designer => !module && d.ty != "loomengrid", Kit::Grid => module || d.ty == "loomengrid", Kit::Both => true } }
}
pub struct Graph { pub kit: Kit, pub nodes: BTreeMap<NodeId, Node>, next: NodeId, pub timeline: Timeline }

impl Default for Graph { fn default() -> Self { Self::new() } }

impl Graph {
    pub fn new() -> Self {
        let mut g = Graph { kit: Kit::default(), nodes: BTreeMap::new(), next: 1, timeline: Timeline::default() };
        let mut root = g.blank(ROOT, crate::ops::find("container").unwrap());
        root.name = String::new();
        g.nodes.insert(ROOT, root);
        g
    }
    fn blank(&self, id: NodeId, ty: &'static crate::ops::OpDef) -> Node {
        Node {
            id, name: String::new(), ty, parent: ROOT, children: vec![], pos: [0.0; 2], size: [130.0, 90.0],
            params: ty.params.iter().map(|d| Param { def: d.clone(), value: d.default.clone(), expr: None }).collect(),
            inputs: vec![], bypass: false, display: false, viewer: true, comment: String::new(), text: ty.text.to_string(), touched: 0,
        }
    }
    pub fn get(&self, id: NodeId) -> Option<&Node> { self.nodes.get(&id) }
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> { self.nodes.get_mut(&id) }

    pub fn unique_name(&self, parent: NodeId, base: &str, skip: Option<NodeId>) -> String {
        let taken = |n: &str| self.nodes[&parent].children.iter().any(|c| Some(*c) != skip && self.nodes[c].name == n);
        if !base.is_empty() && !taken(base) && skip.is_some() { return base.to_string(); }
        let stem = base.trim_end_matches(|c: char| c.is_ascii_digit());
        let stem = if stem.is_empty() { "op" } else { stem };
        let mut i: u64 = base[stem.len().min(base.len())..].parse().unwrap_or(1);
        loop { let n = format!("{stem}{i}"); if !taken(&n) { return n; } i += 1; }
    }
    pub fn clean_name(s: &str) -> String {
        let s: String = s.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
        if s.is_empty() { "op".into() } else { s }
    }
    pub fn rename(&mut self, id: NodeId, name: &str) {
        if id == ROOT { return; }
        let clean = Self::clean_name(name);
        let parent = self.nodes[&id].parent;
        let n = self.unique_name(parent, &clean, Some(id));
        self.nodes.get_mut(&id).unwrap().name = n;
    }
    pub fn create(&mut self, parent: NodeId, ty: &str, name: Option<&str>, pos: [f32; 2]) -> Result<NodeId, String> {
        let def = crate::ops::find(ty).ok_or_else(|| format!("unknown operator type '{ty}'"))?;
        if !self.nodes.get(&parent).is_some_and(|p| p.is_comp()) { return Err("parent is not a component".into()); }
        if def.family == Family::Grid && self.nodes[&parent].ty.ty != "loomengrid" { return Err(format!("{} only works inside a LoomenGrid", def.label)); }
        let id = self.next;
        self.next += 1;
        let mut n = self.blank(id, def);
        n.parent = parent;
        n.pos = pos;
        let explicit = name.map(Self::clean_name);
        n.name = match explicit {
            Some(e) if !self.nodes[&parent].children.iter().any(|c| self.nodes[c].name == e) => e,
            Some(e) => self.unique_name(parent, &e, None),
            None => self.unique_name(parent, &format!("{}1", ty.trim_end_matches("_grid")), None),
        };
        // The first mesh of a geometry is the one that gets drawn.
        if matches!(def.family, Family::Mesh | Family::Points) && !self.nodes[&parent].children.iter().any(|c| self.nodes[c].display) { n.display = true; }
        if ty == "annotation" { n.size = [360.0, 240.0]; }
        self.nodes.insert(id, n);
        self.nodes.get_mut(&parent).unwrap().children.push(id);
        Ok(id)
    }
    pub fn delete(&mut self, id: NodeId) {
        if id == ROOT { return; }
        let Some(n) = self.nodes.get(&id) else { return };
        let parent = n.parent;
        for c in n.children.clone() { self.delete(c); }
        self.nodes.remove(&id);
        if let Some(p) = self.nodes.get_mut(&parent) { p.children.retain(|c| *c != id); }
        for n in self.nodes.values_mut() {
            for w in n.inputs.iter_mut() { if w.is_some_and(|w| w.node == id) { *w = None; } }
            while n.inputs.last() == Some(&None) { n.inputs.pop(); }
        }
    }
    /// Family carried by output `out` of a node: components forward their inner Out operators.
    pub fn out_family(&self, id: NodeId, out: usize) -> Option<Family> {
        let n = self.get(id)?;
        if n.is_comp() { self.ports(id, "out").get(out).map(|p| self.nodes[p].family()).or(n.ty.out_family) }
        else { n.ty.out_family.or(Some(n.family())) }
    }
    /// The In or Out operators of a component, sorted top to bottom.
    pub fn ports(&self, comp: NodeId, which: &str) -> Vec<NodeId> {
        let Some(n) = self.get(comp) else { return vec![] };
        let mut v: Vec<NodeId> = n.children.iter().copied().filter(|c| {
            let t = self.nodes[c].ty.ty;
            t.strip_prefix(which).is_some_and(|r| matches!(r, "_image" | "_signal" | "_mesh" | "_data" | "_material" | "_points"))
        }).collect();
        v.sort_by(|a, b| self.nodes[a].pos[1].total_cmp(&self.nodes[b].pos[1]).then(a.cmp(b)));
        v
    }
    pub fn max_inputs(&self, id: NodeId) -> usize {
        let n = &self.nodes[&id];
        if n.is_comp() { self.ports(id, "in").len() } else { n.ty.max_in }
    }
    pub fn out_count(&self, id: NodeId) -> usize {
        let n = &self.nodes[&id];
        if n.is_comp() { self.ports(id, "out").len().max(n.ty.out_family.is_some() as usize) } else { n.ty.outs.len().max(1) }
    }
    pub fn input_family(&self, id: NodeId, slot: usize) -> Option<Family> {
        let n = self.get(id)?;
        if n.is_comp() { self.ports(id, "in").get(slot).map(|p| self.nodes[p].family()) } else { Some(n.ty.in_family.unwrap_or(n.family())) }
    }
    pub fn reaches(&self, from: NodeId, to: NodeId) -> bool {
        let mut stack = vec![from];
        let mut seen = std::collections::HashSet::new();
        while let Some(n) = stack.pop() {
            if n == to { return true; }
            if seen.insert(n) && let Some(n) = self.get(n) { stack.extend(n.inputs.iter().flatten().map(|w| w.node)); }
        }
        false
    }
    pub fn connect(&mut self, from: NodeId, out: usize, to: NodeId, slot: usize) -> Result<(), String> {
        let (Some(a), Some(b)) = (self.get(from), self.get(to)) else { return Err("no such operator".into()) };
        if a.parent != b.parent { return Err("operators live in different components".into()); }
        if slot >= self.max_inputs(to) { return Err(format!("{} has no input {slot}", b.name)); }
        let (fa, fb) = (self.out_family(from, out), self.input_family(to, slot));
        if fa.is_none() { return Err(format!("{} has no output {out}", a.name)); }
        if fa != fb { return Err(format!("cannot wire {} into {}", fa.unwrap().name(), fb.map_or("nothing", |f| f.name()))); }
        // Modules of a LoomenGrid run together, so their wires may go round.
        if fb != Some(Family::Grid) && self.reaches(from, to) { return Err("that would create a loop (use a Feedback operator)".into()); }
        let n = self.nodes.get_mut(&to).unwrap();
        while n.inputs.len() <= slot { n.inputs.push(None); }
        n.inputs[slot] = Some(Wire { node: from, out });
        Ok(())
    }
    pub fn disconnect(&mut self, to: NodeId, slot: usize) {
        if let Some(n) = self.nodes.get_mut(&to) {
            if slot < n.inputs.len() { n.inputs[slot] = None; }
            while n.inputs.last() == Some(&None) { n.inputs.pop(); }
        }
    }
    pub fn path(&self, id: NodeId) -> String {
        if id == ROOT { return "/".into(); }
        let mut parts = vec![];
        let mut c = id;
        while c != ROOT { let Some(n) = self.get(c) else { break }; parts.push(n.name.as_str()); c = n.parent; }
        parts.reverse();
        format!("/{}", parts.join("/"))
    }
    /// Resolve a path relative to component `base`.
    pub fn resolve(&self, base: NodeId, path: &str) -> Option<NodeId> {
        let path = path.trim();
        if path.is_empty() { return None; }
        let mut c = if path.starts_with('/') { ROOT } else { base };
        for part in path.split('/').filter(|p| !p.is_empty()) {
            c = match part { "." => c, ".." => self.get(c)?.parent, name => *self.get(c)?.children.iter().find(|i| self.nodes[i].name == name)? };
        }
        Some(c)
    }
    /// Shortest useful reference from an operator living in `base`.
    pub fn rel_path(&self, base: NodeId, id: NodeId) -> String {
        if self.get(id).is_some_and(|n| n.parent == base && id != ROOT) { self.nodes[&id].name.clone() } else { self.path(id) }
    }
    /// Operators whose name matches a space separated list of `*` patterns or paths.
    pub fn matches(&self, base: NodeId, pats: &str) -> Vec<NodeId> {
        let mut out = vec![];
        for p in pats.split_whitespace() {
            if p.contains('*') || p.contains('?') {
                let (dir, pat) = match p.rsplit_once('/') { Some((d, q)) => (self.resolve(base, if d.is_empty() { "/" } else { d }), q), None => (Some(base), p) };
                if let Some(d) = dir.and_then(|d| self.get(d)) {
                    let mut v: Vec<_> = d.children.iter().copied().filter(|c| glob(pat, &self.nodes[c].name)).collect();
                    v.sort_by(|a, b| nat_key(&self.nodes[a].name).cmp(&nat_key(&self.nodes[b].name)));
                    out.extend(v);
                }
            } else if let Some(i) = self.resolve(base, p) { out.push(i); }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|i| seen.insert(*i));
        out
    }

    fn to_file(&self, n: &Node) -> NodeFile {
        let mut values = BTreeMap::new();
        let mut exprs = BTreeMap::new();
        for p in &n.params {
            if p.value != p.def.default { values.insert(p.def.name.clone(), p.value.clone()); }
            if let Some(e) = &p.expr { exprs.insert(p.def.name.clone(), e.clone()); }
        }
        NodeFile {
            id: n.id, name: n.name.clone(), ty: n.ty.ty.into(), parent: n.parent, pos: n.pos, size: Some(n.size), values, exprs,
            custom: n.params[n.ty.params.len()..].iter().map(|p| (*p.def).clone()).collect(),
            inputs: n.inputs.clone(), bypass: n.bypass, display: n.display, viewer: n.viewer, comment: n.comment.clone(), text: n.text.clone(),
        }
    }
    fn from_file(&self, f: NodeFile, warn: &mut Vec<String>) -> Option<Node> {
        let Some(ty) = crate::ops::find(&f.ty) else { warn.push(format!("skipped '{}': unknown type '{}'", f.name, f.ty)); return None };
        let mut n = self.blank(f.id, ty);
        for d in f.custom { n.params.push(Param { value: d.default.clone(), def: Arc::new(d), expr: None }); }
        for (k, v) in f.values { if let Some(p) = n.param_mut(&k) { p.value = v; } else { warn.push(format!("{}: no parameter '{k}'", f.name)); } }
        for (k, v) in f.exprs { if let Some(p) = n.param_mut(&k) { p.expr = Some(v); } }
        n.name = f.name; n.parent = f.parent; n.pos = f.pos; n.inputs = f.inputs; n.bypass = f.bypass; n.display = f.display;
        n.viewer = f.viewer; n.comment = f.comment; n.text = f.text;
        if let Some(s) = f.size { n.size = s; }
        Some(n)
    }
    pub fn save(&self) -> String {
        serde_json::to_string_pretty(&ProjectFile { format: 1, kit: Some(self.kit), timeline: self.timeline.clone(), nodes: self.nodes.values().map(|n| self.to_file(n)).collect() }).unwrap()
    }
    /// The kind of project that fits what is in it, for files that do not say.
    pub fn guess_kit(&self) -> Kit { let (mut grid, mut other) = (false, false); for n in self.nodes.values().filter(|n| n.id != ROOT && n.parent == ROOT) { if n.ty.ty == "loomengrid" { grid = true; } else { other = true; } } match (grid, other) { (true, false) => Kit::Grid, (true, true) => Kit::Both, _ => Kit::Designer } }
    pub fn load(s: &str) -> Result<(Graph, Vec<String>), String> {
        let f: ProjectFile = serde_json::from_str(s).map_err(|e| format!("not a valid project: {e}"))?;
        if f.format > 1 { return Err(format!("project format {} is newer than this version understands", f.format)); }
        let mut g = Graph::new();
        g.timeline = f.timeline;
        g.timeline.fps = g.timeline.fps.clamp(1.0, 1000.0);
        let mut warn = vec![];
        for n in f.nodes { if let Some(n) = g.from_file(n, &mut warn) { g.nodes.insert(n.id, n); } }
        g.next = g.nodes.keys().max().unwrap() + 1; let known = f.kit;
        g.relink();
        g.kit = known.unwrap_or_else(|| g.guess_kit());
        Ok((g, warn))
    }
    /// Rebuild child lists; drop orphans, parent cycles and dangling wires.
    fn relink(&mut self) {
        loop {
            let bad: Vec<NodeId> = self.nodes.keys().copied().filter(|id| {
                let (mut c, mut hops) = (*id, 0);
                while c != ROOT { match self.nodes.get(&c) { Some(n) if hops < 256 => c = n.parent, _ => return true } hops += 1; }
                false
            }).collect();
            if bad.is_empty() { break; }
            for b in bad { self.nodes.remove(&b); }
        }
        let ids: Vec<(NodeId, NodeId)> = self.nodes.values().map(|n| (n.id, n.parent)).collect();
        for n in self.nodes.values_mut() { n.children.clear(); }
        for (id, p) in ids { if id != ROOT { self.nodes.get_mut(&p).unwrap().children.push(id); } }
        let keys: std::collections::HashSet<NodeId> = self.nodes.keys().copied().collect();
        for n in self.nodes.values_mut() { for w in n.inputs.iter_mut() { if w.is_some_and(|w| !keys.contains(&w.node)) { *w = None; } } }
    }
    fn subtree(&self, id: NodeId, out: &mut Vec<NodeId>) { out.push(id); for c in &self.nodes[&id].children { self.subtree(*c, out); } }

    /// Serialize operators (with their contents) for the clipboard or a component file.
    pub fn copy(&self, ids: &[NodeId]) -> String {
        let mut all = vec![];
        for i in ids { if *i != ROOT && self.nodes.contains_key(i) { self.subtree(*i, &mut all); } }
        serde_json::to_string_pretty(&all.iter().map(|i| self.to_file(&self.nodes[i])).collect::<Vec<_>>()).unwrap()
    }
    /// Paste a `copy` result into `parent`; returns the new top-level operators.
    pub fn paste(&mut self, parent: NodeId, data: &str, offset: [f32; 2]) -> Result<Vec<NodeId>, String> {
        let files: Vec<NodeFile> = serde_json::from_str(data).map_err(|e| format!("nothing to paste: {e}"))?;
        let mut map = BTreeMap::new();
        for f in &files { map.insert(f.id, self.next); self.next += 1; }
        let mut top = vec![];
        for mut f in files {
            let inner = map.contains_key(&f.parent);
            f.id = map[&f.id];
            f.parent = if inner { map[&f.parent] } else { parent };
            for w in f.inputs.iter_mut() { *w = w.and_then(|w| map.get(&w.node).map(|n| Wire { node: *n, out: w.out })); }
            if !inner {
                let taken = self.nodes[&parent].children.iter().any(|c| self.nodes[c].name == f.name);
                if taken { f.name = self.unique_name(parent, &f.name, None); }
                f.pos = [f.pos[0] + offset[0], f.pos[1] + offset[1]];
            }
            let (id, p) = (f.id, f.parent);
            if let Some(n) = self.from_file(f, &mut vec![]) && self.nodes.contains_key(&p) {
                self.nodes.insert(id, n);
                self.nodes.get_mut(&p).unwrap().children.push(id);
                if !inner { top.push(id); }
            }
        }
        Ok(top)
    }
    /// Move operators into a fresh container, turning crossing wires into In/Out operators.
    pub fn collapse(&mut self, ids: &[NodeId]) -> Result<NodeId, String> {
        let first = *ids.first().ok_or("nothing selected")?;
        if ids.iter().any(|i| self.nodes[i].family() == Family::Grid) { return Err("grid modules cannot be moved into a container".into()); }
        let parent = self.nodes[&first].parent;
        let (mut x, mut y) = (0.0, 0.0);
        for i in ids { x += self.nodes[i].pos[0]; y += self.nodes[i].pos[1]; }
        let c = self.create(parent, "container", None, [x / ids.len() as f32, y / ids.len() as f32])?;
        let min_x = ids.iter().map(|i| self.nodes[i].pos[0]).fold(f32::MAX, f32::min);
        let max_x = ids.iter().map(|i| self.nodes[i].pos[0]).fold(f32::MIN, f32::max);
        let suffix = |f: Family| f.name().to_lowercase();
        let mut ins: Vec<(Wire, NodeId)> = vec![];
        for i in ids {
            self.nodes.get_mut(&parent).unwrap().children.retain(|k| k != i);
            self.nodes.get_mut(&c).unwrap().children.push(*i);
            self.nodes.get_mut(i).unwrap().parent = c;
        }
        for i in ids {
            for s in 0..self.nodes[i].inputs.len() {
                let Some(w) = self.nodes[i].inputs[s] else { continue };
                if ids.contains(&w.node) { continue; }
                let fam = self.out_family(w.node, w.out).ok_or("bad wire")?;
                let p = match ins.iter().find(|(k, _)| *k == w) { Some((_, p)) => *p, None => {
                    let p = self.create(c, &format!("in_{}", suffix(fam)), None, [min_x - 200.0, ins.len() as f32 * 130.0])?;
                    ins.push((w, p)); p } };
                self.nodes.get_mut(i).unwrap().inputs[s] = Some(Wire { node: p, out: 0 });
            }
        }
        self.nodes.get_mut(&c).unwrap().inputs = ins.iter().map(|(w, _)| Some(*w)).collect();
        let mut outs: Vec<Wire> = vec![];
        for o in self.nodes[&parent].children.clone() {
            if o == c { continue; }
            for s in 0..self.nodes[&o].inputs.len() {
                let Some(w) = self.nodes[&o].inputs[s] else { continue };
                if !ids.contains(&w.node) { continue; }
                let k = match outs.iter().position(|q| *q == w) { Some(k) => k, None => {
                    let fam = self.out_family(w.node, w.out).ok_or("bad wire")?;
                    let p = self.create(c, &format!("out_{}", suffix(fam)), None, [max_x + 200.0, outs.len() as f32 * 130.0])?;
                    self.nodes.get_mut(&p).unwrap().inputs = vec![Some(w)];
                    outs.push(w); outs.len() - 1 } };
                self.nodes.get_mut(&o).unwrap().inputs[s] = Some(Wire { node: c, out: k });
            }
        }
        Ok(c)
    }
}

pub fn glob(p: &str, s: &str) -> bool {
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).any(|i| go(&p[1..], &s[i..])),
            Some('?') => !s.is_empty() && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    go(&p.chars().collect::<Vec<_>>(), &s.chars().collect::<Vec<_>>())
}
/// Does `name` match any pattern of a space separated list (with `^` exclusions)?
pub fn glob_any(pats: &str, name: &str) -> bool {
    let mut hit = false;
    for p in pats.split_whitespace() {
        if let Some(x) = p.strip_prefix('^') { if glob(x, name) { hit = false; } } else if glob(p, name) { hit = true; }
    }
    hit
}
pub fn nat_key(s: &str) -> (String, u64) {
    let stem = s.trim_end_matches(|c: char| c.is_ascii_digit());
    (stem.to_string(), s[stem.len()..].parse().unwrap_or(0))
}
