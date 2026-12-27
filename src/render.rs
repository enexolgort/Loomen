//! Forward 3D renderer: polygons, screen-width lines, billboards, instancing, one shadow map.
use crate::data::*;
use crate::gpu::Gpu;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::*;

#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable)] struct Vtx { p: [f32; 3], n: [f32; 3], uv: [f32; 2], c: [f32; 4], size: f32 }
#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable, Debug)] pub struct Inst { pub m: [[f32; 4]; 4], pub c: [f32; 4] }
#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable, Default, Debug)] pub struct Light { pub pos: [f32; 4], pub dir: [f32; 4], pub color: [f32; 4], pub extra: [f32; 4] }
#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable)] struct SceneU { vp: [[f32; 4]; 4], view: [[f32; 4]; 4], shadow: [[f32; 4]; 4], eye: [f32; 4], res: [f32; 4], ambient: [f32; 4], fog: [f32; 4], info: [f32; 4], env: [f32; 4], lights: [Light; 8] }
#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable)] struct MatU { color: [f32; 4], spec: [f32; 4], emit: [f32; 4], k: [f32; 4], user: [f32; 4], flags: [f32; 4] }

#[derive(Clone)] pub struct Obj { pub mesh: Arc<Mesh>, pub mat: Arc<Material>, pub inst: Vec<Inst>, /// Copies placed by GPU points; `inst` is ignored then.
    pub cloud: Option<crate::points::Cloud> }
#[derive(Clone)] pub struct Camera { pub view: Mat4, pub proj: Mat4, pub eye: Vec3 }
/// Surroundings that light the scene from every side: `glossy` holds sharper to blurrier reflections in its mip levels, `soft` the light on matt surfaces.
#[derive(Clone)] pub struct Env { pub glossy: Arc<Tex>, pub soft: Arc<Tex>, /// Colour times intensity, then the turn as a fraction of a circle.
    pub k: [f32; 4] }
pub struct Scene { pub env: Option<Env>, pub objs: Vec<Obj>, pub cam: Camera, pub lights: Vec<Light>, pub ambient: Vec3, pub fog: Vec4, pub bg: Vec4, pub mode: u32, pub shadow: Option<(Mat4, f32)>, pub overlay_wire: bool }

struct Batch { v: Buffer, i: Buffer, n: u32 }
struct Gm { tri: Option<Batch>, line: Option<Batch>, point: Option<Batch>, wire: Option<Batch>, used: u64, keep: std::sync::Weak<Mesh> }
#[derive(Clone, Copy, PartialEq, Eq, Hash)] enum Pk { Tri, Line, Point, Dot }

pub struct Renderer { sl: BindGroupLayout, ml: BindGroupLayout, layout: PipelineLayout, pipes: HashMap<(u64, Pk, (bool, bool), bool, u32), Result<RenderPipeline, String>>, shadow_pipe: RenderPipeline, meshes: HashMap<usize, Gm>, tick: u64, targets: HashMap<(u32, u32, u32), (TextureView, TextureView)>, cmp: Sampler, sky: Sampler, shadow_view: TextureView, dummy_shadow: TextureView }

/// Surface code of invisible occluders. They are drawn first, so that they hide what lies behind them.
pub const HOLDOUT: &str = "fn material(f: F, n: vec3f, v: vec3f, base: vec4f) -> vec4f { return vec4f(0.0); }";
const FMT: TextureFormat = TextureFormat::Rgba16Float;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const SRC: &str = include_str!("shaders/scene.wgsl");
const VA: [VertexAttribute; 5] = vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Float32];
const IA: [VertexAttribute; 5] = vertex_attr_array![5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4];
fn bufs() -> [Option<VertexBufferLayout<'static>>; 2] { [Some(VertexBufferLayout { array_stride: 52, step_mode: VertexStepMode::Vertex, attributes: &VA }), Some(VertexBufferLayout { array_stride: 80, step_mode: VertexStepMode::Instance, attributes: &IA })] }

fn attach(d: &Device, w: u32, h: u32, f: TextureFormat, n: u32, extra: TextureUsages) -> TextureView {
    d.create_texture(&TextureDescriptor { label: None, size: Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: n, dimension: TextureDimension::D2, format: f, usage: TextureUsages::RENDER_ATTACHMENT | extra, view_formats: &[] }).create_view(&Default::default())
}

impl Renderer {
    pub fn new(g: &Gpu) -> Renderer {
        let d = &g.device; let vf = ShaderStages::VERTEX_FRAGMENT;
        let ub = BindGroupLayoutEntry { binding: 0, visibility: vf, ty: BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let tx = |binding| BindGroupLayoutEntry { binding, visibility: ShaderStages::FRAGMENT, ty: BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2, multisampled: false }, count: None };
        let sl = d.create_bind_group_layout(&BindGroupLayoutDescriptor { label: None, entries: &[ub,
            BindGroupLayoutEntry { binding: 1, visibility: ShaderStages::FRAGMENT, ty: BindingType::Texture { sample_type: TextureSampleType::Depth, view_dimension: TextureViewDimension::D2, multisampled: false }, count: None },
            BindGroupLayoutEntry { binding: 2, visibility: ShaderStages::FRAGMENT, ty: BindingType::Sampler(SamplerBindingType::Comparison), count: None },
            tx(3), tx(4), BindGroupLayoutEntry { binding: 5, visibility: ShaderStages::FRAGMENT, ty: BindingType::Sampler(SamplerBindingType::Filtering), count: None }] });
        let ml = d.create_bind_group_layout(&BindGroupLayoutDescriptor { label: None, entries: &[ub, BindGroupLayoutEntry { binding: 1, visibility: ShaderStages::FRAGMENT, ty: BindingType::Sampler(SamplerBindingType::Filtering), count: None }, tx(2), tx(3)] });
        let layout = d.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&sl), Some(&ml)], immediate_size: 0 });
        let m = g.module(SRC).expect("scene shader");
        let shadow_pipe = d.create_render_pipeline(&RenderPipelineDescriptor { label: Some("shadow"), layout: Some(&layout), vertex: VertexState { module: &m, entry_point: Some("vs_shadow"), compilation_options: Default::default(), buffers: &bufs() }, primitive: Default::default(),
            depth_stencil: Some(DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(CompareFunction::Less), stencil: Default::default(), bias: DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 } }), multisample: Default::default(), fragment: None, multiview_mask: None, cache: None });
        let cmp = d.create_sampler(&SamplerDescriptor { compare: Some(CompareFunction::LessEqual), mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..Default::default() });
        let sky = d.create_sampler(&SamplerDescriptor { address_mode_u: AddressMode::Repeat, mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, mipmap_filter: MipmapFilterMode::Linear, ..Default::default() });
        let shadow_view = attach(d, 2048, 2048, DEPTH, 1, TextureUsages::TEXTURE_BINDING); let dummy_shadow = attach(d, 1, 1, DEPTH, 1, TextureUsages::TEXTURE_BINDING);
        Renderer { sl, ml, layout, pipes: HashMap::new(), shadow_pipe, meshes: HashMap::new(), tick: 0, targets: HashMap::new(), cmp, sky, shadow_view, dummy_shadow }
    }
    fn pipe(&mut self, g: &Gpu, code: &str, k: Pk, (additive, brightest): (bool, bool), blend: bool, msaa: u32) -> Result<RenderPipeline, String> {
        let key = (if code.is_empty() { 0 } else { crate::gpu::hash(code) }, k, (additive, brightest), blend, msaa);
        if let Some(p) = self.pipes.get(&key) { return p.clone(); }
        let src = if code.is_empty() { SRC.to_string() } else { SRC.replace("//USER", code).replace("//CALL", "out = material(f, n, v, out);") };
        let r = g.module(&src).and_then(|m| {
            let sc = g.device.push_error_scope(ErrorFilter::Validation);
            let bl = if brightest { let c = BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Max }; BlendState { color: c, alpha: c } } else if additive { BlendState { color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add }, alpha: BlendComponent::OVER } } else { BlendState::PREMULTIPLIED_ALPHA_BLENDING };
            let p = g.device.create_render_pipeline(&RenderPipelineDescriptor { label: None, layout: Some(&self.layout),
                vertex: VertexState { module: &m, entry_point: Some(match k { Pk::Tri => "vs_mesh", Pk::Line => "vs_line", Pk::Point | Pk::Dot => "vs_point" }), compilation_options: Default::default(), buffers: &bufs() }, primitive: Default::default(),
                depth_stencil: Some(DepthStencilState { format: DEPTH, depth_write_enabled: Some(!blend && !additive), depth_compare: Some(CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: MultisampleState { count: msaa, ..Default::default() }, fragment: Some(FragmentState { module: &m, entry_point: Some(if k == Pk::Dot { "fs_dot" } else { "fs" }), compilation_options: Default::default(), targets: &[Some(ColorTargetState { format: FMT, blend: Some(bl), write_mask: ColorWrites::ALL })] }), multiview_mask: None, cache: None });
            match pollster::block_on(sc.pop()) { Some(e) => Err(e.to_string()), None => Ok(p) }
        });
        self.pipes.insert(key, r.clone()); r
    }
    fn prepare(&mut self, g: &Gpu, m: &Arc<Mesh>, wire: bool) -> usize {
        let key = Arc::as_ptr(m) as usize;
        let tick = self.tick;
        let e = self.meshes.entry(key).and_modify(|e| if e.keep.upgrade().is_none_or(|k| !Arc::ptr_eq(&k, m)) { *e = build(g, m); }).or_insert_with(|| build(g, m));
        if wire && e.wire.is_none() { let mut seen = std::collections::HashSet::new(); let mut segs = vec![]; for p in m.prims.iter().filter(|p| p.closed) { for i in 0..p.v.len() { let (a, b) = (p.v[i], p.v[(i + 1) % p.v.len()]); if seen.insert((a.min(b), a.max(b))) { segs.push((a, b)); } } } e.wire = lines(g, m, &segs); }
        e.used = tick; key
    }
    /// Draw into `out`, which must be an Rgba16Float texture.
    pub fn draw(&mut self, g: &mut Gpu, s: &Scene, out: &Tex, msaa: bool) -> Result<(), String> {
        self.tick += 1;
        let n = if msaa && s.mode == 0 { 4 } else { 1 };
        let mut lights = [Light::default(); 8];
        for (a, b) in lights.iter_mut().zip(&s.lights) { *a = *b; }
        let shadow = s.shadow.unwrap_or((Mat4::IDENTITY, 0.0));
        let u = SceneU { vp: (s.cam.proj * s.cam.view).to_cols_array_2d(), view: s.cam.view.to_cols_array_2d(), shadow: shadow.0.to_cols_array_2d(), eye: s.cam.eye.extend(1.0).to_array(), res: [out.w as f32, out.h as f32, n as f32, s.env.is_some() as u8 as f32], env: s.env.as_ref().map_or([0.0; 4], |e| e.k), ambient: s.ambient.extend(0.0).to_array(), fog: s.fog.to_array(), info: [s.lights.len().min(8) as f32, s.shadow.is_some() as u8 as f32, s.mode as f32, shadow.1], lights };
        let ub = g.buffer(bytemuck::bytes_of(&u), BufferUsages::UNIFORM);
        let (glossy, soft) = s.env.as_ref().map_or((&g.black, &g.black), |e| (&e.glossy, &e.soft));
        let bind = |sv: &TextureView| g.device.create_bind_group(&BindGroupDescriptor { label: None, layout: &self.sl, entries: &[BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }, BindGroupEntry { binding: 1, resource: BindingResource::TextureView(sv) }, BindGroupEntry { binding: 2, resource: BindingResource::Sampler(&self.cmp) }, BindGroupEntry { binding: 3, resource: BindingResource::TextureView(&glossy.view) }, BindGroupEntry { binding: 4, resource: BindingResource::TextureView(&soft.view) }, BindGroupEntry { binding: 5, resource: BindingResource::Sampler(&self.sky) }] });
        let (sb, sb_shadow) = (bind(if s.shadow.is_some() { &self.shadow_view } else { &self.dummy_shadow }), bind(&self.dummy_shadow));
        struct Item { key: usize, mb: BindGroup, ib: Arc<Buffer>, n: u32, mat: Arc<Material>, wire: bool, blend: bool, args: Option<[Option<Buffer>; 4]> }
        let mut items = vec![];
        let mut first_err = None;
        for o in &s.objs {
            if (o.inst.is_empty() && o.cloud.is_none()) || o.mesh.pts.is_empty() { continue; }
            let placed = match &o.cloud { Some(c) if c.pts.cap == 0 => continue, Some(c) => match g.instances(c) { Ok(b) => Some((b, c)), Err(e) => { first_err = Some(e); continue; } }, None => None };
            let m = &o.mat; let wire = m.kind == MatKind::Wire;
            let key = self.prepare(g, &o.mesh, wire || s.overlay_wire);
            // The GPU knows how many copies there are, so it fills in the draw calls itself.
            let args = placed.as_ref().map(|(_, c)| { let m = &self.meshes[&key]; [&m.tri, &m.line, &m.point, &m.wire].map(|b| b.as_ref().map(|b| b.n)).map(|n| n.map(|n| { let a = g.buffer(bytemuck::cast_slice(&[n, 0u32, 0, 0, 0]), BufferUsages::INDIRECT); g.enc().copy_buffer_to_buffer(&c.pts.count, 0, &a, 4, 4); a })) });
            let dots = placed.as_ref().is_some_and(|(_, c)| c.sprite);
            let mu = MatU { color: m.color.to_array(), spec: m.specular.extend(m.shininess).to_array(), emit: m.emit.extend((m.additive && !m.brightest) as u8 as f32).to_array(), k: [m.kind as u8 as f32, m.rough, m.metal, m.wire_width.max(1.0)], user: [m.user.x, m.user.y, m.user.z, if m.kind == MatKind::Custom { 1.0 } else { m.user.w.max(0.0) + if m.user.w == 0.0 { 1.0 } else { 0.0 } }], flags: [m.map.is_some() as u8 as f32, m.env.is_some() as u8 as f32, m.two_sided as u8 as f32, m.rim] };
            let mut mu = mu; if dots { mu.user[3] = if m.user.w > 0.0 { -m.user.w } else { -0.02 }; }
            let b = g.buffer(bytemuck::bytes_of(&mu), BufferUsages::UNIFORM);
            let mb = g.device.create_bind_group(&BindGroupDescriptor { label: None, layout: &self.ml, entries: &[BindGroupEntry { binding: 0, resource: b.as_entire_binding() }, BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&g.repeat) }, BindGroupEntry { binding: 2, resource: BindingResource::TextureView(&m.map.as_ref().unwrap_or(&g.white).view) }, BindGroupEntry { binding: 3, resource: BindingResource::TextureView(&m.env.as_ref().unwrap_or(&g.black).view) }] });
            items.push(Item { key, mb, ib: match placed { Some((b, _)) => b, None => Arc::new(g.buffer(bytemuck::cast_slice(&o.inst), BufferUsages::VERTEX)) }, n: o.inst.len() as u32, mat: m.clone(), wire, blend: m.color.w < 1.0, args });
        }
        items.sort_by_key(|i| (i.mat.code != HOLDOUT, i.blend || i.mat.additive));
        // Resolve every pipeline up front so the render pass only borrows immutable state.
        let mut ps: Vec<[Option<RenderPipeline>; 3]> = vec![];
        for it in &items {
            let mut row = [None, None, None];
            for (k, slot) in [Pk::Tri, Pk::Line, Pk::Point].into_iter().zip(row.iter_mut()) {
                let k = if k == Pk::Point && it.args.is_some() && !it.blend && !it.mat.additive { Pk::Dot } else { k };
                let blend = it.blend || k == Pk::Point;
                match self.pipe(g, &it.mat.code, k, (it.mat.additive, it.mat.brightest), blend, n) { Ok(p) => *slot = Some(p), Err(e) => first_err = Some(e) }
            }
            ps.push(row);
        }
        if s.shadow.is_some() {
            let mut rp = g.enc().begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[], depth_stencil_attachment: Some(RenderPassDepthStencilAttachment { view: &self.shadow_view, depth_ops: Some(Operations { load: LoadOp::Clear(1.0), store: StoreOp::Store }), stencil_ops: None }), ..Default::default() });
            rp.set_pipeline(&self.shadow_pipe); rp.set_bind_group(0, &sb_shadow, &[]);
            for it in items.iter().filter(|i| !i.wire && !i.blend && !i.mat.additive) { if let Some(b) = &self.meshes[&it.key].tri { rp.set_bind_group(1, &it.mb, &[]); rp.set_vertex_buffer(0, b.v.slice(..)); rp.set_vertex_buffer(1, it.ib.slice(..)); rp.set_index_buffer(b.i.slice(..), IndexFormat::Uint32); match it.args.as_ref().and_then(|a| a[0].as_ref()) { Some(a) => rp.draw_indexed_indirect(a, 0), None => rp.draw_indexed(0..b.n, 0, 0..it.n) } } }
        }
        if self.targets.len() > 24 { self.targets.clear(); }
        let (ms, dv) = self.targets.entry((out.w, out.h, n)).or_insert_with(|| (attach(&g.device, out.w, out.h, FMT, n, TextureUsages::empty()), attach(&g.device, out.w, out.h, DEPTH, n, TextureUsages::empty())));
        let bg = s.bg;
        {
            let mut rp = g.enc().begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[Some(RenderPassColorAttachment { view: if n > 1 { ms } else { &out.view }, depth_slice: None, resolve_target: (n > 1).then_some(&out.view), ops: Operations { load: LoadOp::Clear(Color { r: (bg.x * bg.w) as f64, g: (bg.y * bg.w) as f64, b: (bg.z * bg.w) as f64, a: bg.w as f64 }), store: StoreOp::Store } })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment { view: dv, depth_ops: Some(Operations { load: LoadOp::Clear(1.0), store: StoreOp::Discard }), stencil_ops: None }), ..Default::default() });
            rp.set_bind_group(0, &sb, &[]);
            for (it, p) in items.iter().zip(&ps) {
                let m = &self.meshes[&it.key];
                rp.set_bind_group(1, &it.mb, &[]);
                let list = if it.wire { [(None, 0, 0), (m.wire.as_ref(), 1, 3), (m.line.as_ref(), 1, 1), (m.point.as_ref(), 2, 2)] } else { [(m.tri.as_ref(), 0, 0), (if s.overlay_wire { m.wire.as_ref() } else { None }, 1, 3), (m.line.as_ref(), 1, 1), (m.point.as_ref(), 2, 2)] };
                for (b, k, a) in list { if let (Some(b), Some(p)) = (b, &p[k]) { rp.set_pipeline(p); rp.set_vertex_buffer(0, b.v.slice(..)); rp.set_vertex_buffer(1, it.ib.slice(..)); rp.set_index_buffer(b.i.slice(..), IndexFormat::Uint32); match it.args.as_ref().and_then(|x| x[a].as_ref()) { Some(a) => rp.draw_indexed_indirect(a, 0), None => rp.draw_indexed(0..b.n, 0, 0..it.n) } } }
            }
        }
        let t = self.tick; self.meshes.retain(|_, m| t - m.used < 200 && m.keep.strong_count() > 0);
        first_err.map_or(Ok(()), Err)
    }
}
fn batch(g: &Gpu, v: &[Vtx], i: &[u32]) -> Option<Batch> { if i.is_empty() { None } else { Some(Batch { v: g.buffer(bytemuck::cast_slice(v), BufferUsages::VERTEX), i: g.buffer(bytemuck::cast_slice(i), BufferUsages::INDEX), n: i.len() as u32 }) } }
fn vtx(p: &Point) -> Vtx { Vtx { p: p.p.to_array(), n: p.n.to_array(), uv: p.uv.to_array(), c: p.c.to_array(), size: p.size } }
fn lines(g: &Gpu, m: &Mesh, segs: &[(u32, u32)]) -> Option<Batch> {
    let (mut v, mut ix) = (Vec::with_capacity(segs.len() * 4), Vec::with_capacity(segs.len() * 6));
    for (a, b) in segs {
        let (p, q) = (&m.pts[*a as usize], &m.pts[*b as usize]); let k = v.len() as u32;
        for (s, o, e) in [(p, q, 0.0), (q, p, 1.0)] { for side in [-1.0, 1.0] { v.push(Vtx { n: o.p.to_array(), uv: [side, e], ..vtx(s) }); } }
        ix.extend([k, k + 1, k + 2, k + 2, k + 1, k + 3]);
    }
    batch(g, &v, &ix)
}
pub fn triangulate(m: &Mesh, p: &Prim, out: &mut Vec<u32>) {
    let n = p.v.len();
    if n < 3 { return; }
    if n == 3 { out.extend(&p.v); return; }
    // Ear clipping in the polygon's own plane; convex quads take the fast path.
    let nrm = m.face_normal(p).normalize_or(Vec3::Z);
    let ax = nrm.any_orthonormal_vector(); let ay = nrm.cross(ax);
    let q: Vec<glam::Vec2> = p.v.iter().map(|i| { let a = m.pts[*i as usize].p; glam::Vec2::new(a.dot(ax), a.dot(ay)) }).collect();
    let cr = |a: usize, b: usize, c: usize| (q[b] - q[a]).perp_dot(q[c] - q[b]);
    if n > 2000 || (0..n).all(|i| cr(i, (i + 1) % n, (i + 2) % n) >= -1e-9) { for i in 1..n - 1 { out.extend([p.v[0], p.v[i], p.v[i + 1]]); } return; }
    let mut idx: Vec<usize> = (0..n).collect();
    while idx.len() > 3 {
        let k = idx.len();
        let ear = (0..k).find(|&i| { let (a, b, c) = (idx[(i + k - 1) % k], idx[i], idx[(i + 1) % k]); cr(a, b, c) > 0.0 && !idx.iter().any(|&t| t != a && t != b && t != c && { let s = |x: usize, y: usize| (q[y] - q[x]).perp_dot(q[t] - q[x]); s(a, b) > 0.0 && s(b, c) > 0.0 && s(c, a) > 0.0 }) }).unwrap_or(0);
        out.extend([p.v[idx[(ear + k - 1) % k]], p.v[idx[ear]], p.v[idx[(ear + 1) % k]]]); idx.remove(ear);
    }
    out.extend(idx.iter().map(|i| p.v[*i]));
}
fn build(g: &Gpu, m: &Arc<Mesh>) -> Gm {
    let mut ix = vec![]; let mut segs = vec![]; let mut used = vec![false; m.pts.len()]; let mut dots = vec![];
    for p in &m.prims {
        if p.closed && p.v.len() > 2 { triangulate(m, p, &mut ix); } else if p.v.len() > 1 { segs.extend(p.v.windows(2).map(|w| (w[0], w[1]))); } else { continue; }
        for i in &p.v { used[*i as usize] = true; }
    }
    // Points that belong to no primitive are drawn as billboards.
    dots.extend((0..m.pts.len()).filter(|i| !used[*i]));
    let vs: Vec<Vtx> = m.pts.iter().map(vtx).collect();
    let (mut pv, mut pi) = (vec![], vec![]);
    for i in dots { let k = pv.len() as u32; for c in [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]] { pv.push(Vtx { uv: c, ..vs[i] }); } pi.extend([k, k + 1, k + 2, k + 2, k + 1, k + 3]); }
    Gm { tri: batch(g, &vs, &ix), line: lines(g, m, &segs), point: batch(g, &pv, &pi), wire: None, used: 0, keep: Arc::downgrade(m) }
}
/// Orbiting camera used by viewers.
pub fn orbit(yaw: f32, pitch: f32, dist: f32, target: Vec3, aspect: f32) -> Camera {
    let eye = target + Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()) * dist;
    Camera { view: look_at(eye, target, Vec3::Y), proj: perspective(45f32.to_radians(), aspect, (dist * 0.01).max(0.001), dist * 20.0 + 100.0), eye }
}

/// Right-handed view matrix looking from `eye` to `to`.
pub fn look_at(eye: Vec3, to: Vec3, up: Vec3) -> Mat4 {
    let f = (to - eye).normalize_or(Vec3::NEG_Z); let s = f.cross(up).try_normalize().unwrap_or_else(|| f.any_orthonormal_vector()); let u = s.cross(f);
    Mat4::from_cols(Vec4::new(s.x, u.x, -f.x, 0.0), Vec4::new(s.y, u.y, -f.y, 0.0), Vec4::new(s.z, u.z, -f.z, 0.0), Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0))
}
/// Perspective projection with a 0..1 depth range. `fov` is vertical, in radians.
pub fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let h = 1.0 / (fov * 0.5).tan(); let r = far / (near - far);
    Mat4::from_cols(Vec4::new(h / aspect, 0.0, 0.0, 0.0), Vec4::new(0.0, h, 0.0, 0.0), Vec4::new(0.0, 0.0, r, -1.0), Vec4::new(0.0, 0.0, r * near, 0.0))
}
/// Orthographic projection of a `w` x `h` window, 0..1 depth.
pub fn ortho(w: f32, h: f32, near: f32, far: f32) -> Mat4 {
    let r = 1.0 / (near - far);
    Mat4::from_cols(Vec4::new(2.0 / w, 0.0, 0.0, 0.0), Vec4::new(0.0, 2.0 / h, 0.0, 0.0), Vec4::new(0.0, 0.0, r, 0.0), Vec4::new(0.0, 0.0, r * near, 1.0))
}
