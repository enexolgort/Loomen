//! Thin layer over wgpu: textures, full-screen shader passes, read-back.
use crate::data::Tex;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Uniform { pub time: f32, pub frame: f32, pub dt: f32, pub pass: f32, pub res: [f32; 2], pub passes: f32, pub count: f32, pub size: [[f32; 4]; 5] }

pub struct Gpu {
    pub device: Device, pub queue: Queue, enc: Option<CommandEncoder>,
    layout: PipelineLayout, bgl: BindGroupLayout, pub clamp: Sampler, pub repeat: Sampler, pub nearest: Sampler,
    pipes: HashMap<(u64, TextureFormat), Result<RenderPipeline, String>>,
    pub black: Arc<Tex>, pub white: Arc<Tex>, pub filter32: bool, film: Option<Tex>, pub pts: crate::points::Pool,
}

pub fn hash(b: impl std::hash::Hash) -> u64 { use std::hash::Hasher; let mut h = std::collections::hash_map::DefaultHasher::new(); b.hash(&mut h); h.finish() }

pub fn wanted_features(a: &Adapter) -> Features { a.features() & Features::FLOAT32_FILTERABLE }

impl Gpu {
    #[cfg(test)] pub fn headless() -> Result<Gpu, String> { Self::headless_on(false) }
    pub fn headless_on(fast: bool) -> Result<Gpu, String> {
        let power_preference = if fast { PowerPreference::HighPerformance } else { PowerPreference::LowPower };
        // Tests open many devices on several threads. The Vulkan loader can crash while instances come and go or debug names are set,
        // so everyone shares one Vulkan instance without debug names. Other drivers get their own.
        static VK: std::sync::OnceLock<Instance> = std::sync::OnceLock::new();
        // Drivers can also crash when several threads look for graphics cards or open one at the same moment.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(()); let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let vk = VK.get_or_init(|| Instance::new(InstanceDescriptor { flags: InstanceFlags::empty(), backends: Backends::VULKAN, ..InstanceDescriptor::new_without_display_handle() }));
        let ask = |i: &Instance| pollster::block_on(i.request_adapter(&RequestAdapterOptions { power_preference, force_fallback_adapter: false, compatible_surface: None, apply_limit_buckets: false }));
        let ad = ask(vk).or_else(|_| ask(&Instance::new(InstanceDescriptor::new_without_display_handle()))).map_err(|e| format!("no usable GPU: {e}"))?;
        let (d, q) = pollster::block_on(ad.request_device(&DeviceDescriptor { label: None, required_features: wanted_features(&ad), required_limits: ad.limits(), ..Default::default() })).map_err(|e| e.to_string())?;
        Ok(Self::new(d, q))
    }
    pub fn new(device: Device, queue: Queue) -> Gpu {
        let vis = ShaderStages::FRAGMENT;
        let ub = |binding| BindGroupLayoutEntry { binding, visibility: vis | ShaderStages::VERTEX, ty: BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let filter32 = device.features().contains(Features::FLOAT32_FILTERABLE);
        let mut es = vec![ub(0), ub(1)];
        for b in 2..4 { es.push(BindGroupLayoutEntry { binding: b, visibility: vis, ty: BindingType::Sampler(SamplerBindingType::Filtering), count: None }); }
        for b in 4..9 { es.push(BindGroupLayoutEntry { binding: b, visibility: vis, ty: BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2, multisampled: false }, count: None }); }
        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some("image op"), entries: &es });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let samp = |m, f| device.create_sampler(&SamplerDescriptor { address_mode_u: m, address_mode_v: m, mag_filter: f, min_filter: f, ..Default::default() });
        let (clamp, repeat, nearest) = (samp(AddressMode::ClampToEdge, FilterMode::Linear), samp(AddressMode::Repeat, FilterMode::Linear), samp(AddressMode::ClampToEdge, FilterMode::Nearest));
        let mut g = Gpu { black: Arc::new(mk(&device, 1, 1, TextureFormat::Rgba8Unorm)), white: Arc::new(mk(&device, 1, 1, TextureFormat::Rgba8Unorm)), device, queue, enc: None, layout, bgl, clamp, repeat, nearest, pipes: HashMap::new(), filter32, film: None, pts: Default::default() };
        let w = g.white.clone(); g.upload(&w, &[255; 4]);
        let b = g.black.clone(); g.upload(&b, &[0; 4]);
        g
    }
    pub fn limit(&self) -> u32 { self.device.limits().max_texture_dimension_2d }
    pub fn texture(&self, w: u32, h: u32, fmt: TextureFormat) -> Tex {
        let m = self.limit();
        mk(&self.device, w.clamp(1, m), h.clamp(1, m), if fmt == TextureFormat::Rgba32Float && !self.filter32 { TextureFormat::Rgba16Float } else { fmt })
    }
    pub fn enc(&mut self) -> &mut CommandEncoder { let d = &self.device; self.enc.get_or_insert_with(|| d.create_command_encoder(&Default::default())) }
    pub fn flush(&mut self) { if let Some(e) = self.enc.take() { self.queue.submit([e.finish()]); } }
    /// Raw bytes in the texture's own format, top row first.
    pub fn upload(&mut self, t: &Tex, data: &[u8]) {
        self.flush();
        let bpp = bpp(t.fmt);
        self.queue.write_texture(TexelCopyTextureInfo { texture: &t.tex, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All }, data, TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.w * bpp), rows_per_image: None }, Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 });
    }
    pub fn upload_f32(&mut self, w: u32, h: u32, px: &[[f32; 4]]) -> Tex {
        let t = self.texture(w, h, TextureFormat::Rgba32Float);
        if t.fmt == TextureFormat::Rgba32Float { self.upload(&t, bytemuck::cast_slice(px)); } else {
            let v: Vec<u16> = px.iter().flatten().map(|f| half(*f)).collect(); self.upload(&t, bytemuck::cast_slice(&v)); }
        t
    }
    pub fn buffer(&self, data: &[u8], usage: BufferUsages) -> Buffer {
        let size = (data.len() as u64).max(16).next_multiple_of(16);
        let b = self.device.create_buffer(&BufferDescriptor { label: None, size, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false });
        if !data.is_empty() { let mut d; let src = if data.len() % 4 == 0 { data } else { d = data.to_vec(); d.resize(data.len().next_multiple_of(4), 0); &d }; self.queue.write_buffer(&b, 0, src); }
        b
    }
    pub fn module(&self, src: &str) -> Result<ShaderModule, String> {
        let sc = self.device.push_error_scope(ErrorFilter::Validation);
        let m = self.device.create_shader_module(ShaderModuleDescriptor { label: None, source: ShaderSource::Wgsl(src.into()) });
        match pollster::block_on(sc.pop()) { Some(e) => Err(tidy(&e.to_string())), None => Ok(m) }
    }
    fn pipe(&mut self, src: &str, fmt: TextureFormat) -> Result<RenderPipeline, String> {
        let k = (hash(src), fmt);
        if let Some(p) = self.pipes.get(&k) { return p.clone(); }
        if self.pipes.len() > 600 { self.pipes.clear(); }
        let r = self.module(src).and_then(|m| {
            let sc = self.device.push_error_scope(ErrorFilter::Validation);
            let p = self.device.create_render_pipeline(&RenderPipelineDescriptor {
                label: None, layout: Some(&self.layout), vertex: VertexState { module: &m, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
                fragment: Some(FragmentState { module: &m, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(fmt.into())] }), multiview_mask: None, cache: None });
            match pollster::block_on(sc.pop()) { Some(e) => Err(tidy(&e.to_string())), None => Ok(p) }
        });
        self.pipes.insert(k, r.clone());
        r
    }
    /// Run a full-screen fragment shader. `inputs` holds in0..in3 then `prev`.
    pub fn pass(&mut self, src: &str, params: &[f32], inputs: [Option<&Tex>; 5], mut u: Uniform, target: &Tex) -> Result<(), String> {
        let pipe = self.pipe(src, target.fmt)?;
        u.res = [target.w as f32, target.h as f32];
        for (s, i) in u.size.iter_mut().zip(&inputs) { *s = i.map_or([1.0, 1.0, 0.0, 0.0], |t| [t.w as f32, t.h as f32, 1.0, 0.0]); }
        let ub = self.buffer(bytemuck::bytes_of(&u), BufferUsages::UNIFORM);
        let pb = self.buffer(bytemuck::cast_slice(params), BufferUsages::UNIFORM);
        let black = self.black.clone();
        let mut es = vec![BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }, BindGroupEntry { binding: 1, resource: pb.as_entire_binding() }, BindGroupEntry { binding: 2, resource: BindingResource::Sampler(&self.clamp) }, BindGroupEntry { binding: 3, resource: BindingResource::Sampler(&self.repeat) }];
        for (i, t) in inputs.iter().enumerate() { es.push(BindGroupEntry { binding: 4 + i as u32, resource: BindingResource::TextureView(&t.unwrap_or(&black).view) }); }
        let bg = self.device.create_bind_group(&BindGroupDescriptor { label: None, layout: &self.bgl, entries: &es });
        let mut rp = self.enc().begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[Some(RenderPassColorAttachment { view: &target.view, depth_slice: None, resolve_target: None, ops: Operations { load: LoadOp::Clear(Color::TRANSPARENT), store: StoreOp::Store } })], ..Default::default() });
        rp.set_pipeline(&pipe); rp.set_bind_group(0, &bg, &[]); rp.draw(0..3, 0..1);
        Ok(())
    }
    pub fn copy(&mut self, from: &Tex, to: &Tex) {
        self.enc().copy_texture_to_texture(from.tex.as_image_copy(), to.tex.as_image_copy(), Extent3d { width: from.w.min(to.w), height: from.h.min(to.h), depth_or_array_layers: 1 });
    }
    /// Read a texture back as linear float RGBA, top row first.
    pub fn read(&mut self, t: &Tex) -> Result<Vec<[f32; 4]>, String> {
        let raw = self.read_raw(t)?;
        Ok(match t.fmt {
            TextureFormat::Rgba8Unorm => raw.chunks_exact(4).map(|c| std::array::from_fn(|i| c[i] as f32 / 255.0)).collect(),
            TextureFormat::Rgba16Float => raw.chunks_exact(8).map(|c| std::array::from_fn(|i| unhalf(u16::from_le_bytes([c[i * 2], c[i * 2 + 1]])))).collect(),
            _ => raw.chunks_exact(16).map(|c| std::array::from_fn(|i| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()))).collect(),
        })
    }
    pub fn read_raw(&mut self, t: &Tex) -> Result<Vec<u8>, String> {
        let row = t.w * bpp(t.fmt); let pad = row.next_multiple_of(256);
        let b = self.device.create_buffer(&BufferDescriptor { label: None, size: pad as u64 * t.h as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
        self.enc().copy_texture_to_buffer(t.tex.as_image_copy(), TexelCopyBufferInfo { buffer: &b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pad), rows_per_image: None } }, Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 });
        self.flush();
        b.map_async(MapMode::Read, .., |_| {});
        self.device.poll(PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let m = b.get_mapped_range(..).map_err(|e| format!("{e:?}"))?;
        let mut out = Vec::with_capacity((row * t.h) as usize);
        for y in 0..t.h as usize { out.extend_from_slice(&m[y * pad as usize..y * pad as usize + row as usize]); }
        Ok(out)
    }
    /// 8-bit straight-alpha pixels, ready for an image file or a video encoder.
    pub fn read_rgba8(&mut self, t: &Tex) -> Result<Vec<u8>, String> {
        // The graphics card converts far quicker than a loop over every pixel.
        let src = format!("{}{}", include_str!("shaders/prelude.wgsl"), "struct P { x: vec4f }\n@group(0) @binding(1) var<uniform> p: P;\n@fragment fn fs(v: V) -> @location(0) vec4f { let c = textureLoad(in0, vec2i(v.pos.xy), 0); let a = clamp(c.a, 0.0, 1.0); return vec4f(clamp(c.rgb / select(1.0, a, a > 0.0), vec3f(0.0), vec3f(1.0)), a) + p.x * 0.0; }");
        let o = match self.film.take().filter(|o| (o.w, o.h) == (t.w, t.h)) { Some(o) => o, None => self.texture(t.w, t.h, TextureFormat::Rgba8Unorm) };
        self.pass(&src, &[0.0; 4], [Some(t), None, None, None, None], Uniform::default(), &o)?; let r = self.read_raw(&o); self.film = Some(o); r
    }
}
fn mk(d: &Device, w: u32, h: u32, fmt: TextureFormat) -> Tex {
    let tex = d.create_texture(&TextureDescriptor { label: None, size: Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2, format: fmt, usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST, view_formats: &[] });
    let view = tex.create_view(&Default::default());
    Tex { tex, view, w, h, fmt }
}
fn bpp(f: TextureFormat) -> u32 { match f { TextureFormat::Rgba8Unorm => 4, TextureFormat::Rgba16Float => 8, _ => 16 } }
/// Keep the useful part of naga's report: what is wrong, the lines it points at, and why.
fn tidy(e: &str) -> String {
    let l: Vec<&str> = e.lines().map(|l| l.trim_end()).filter(|l| !l.is_empty() && !l.contains("Validation Error") && !l.contains("Caused by") && !l.contains("In Device::")).collect();
    if !l.iter().any(|s| s.contains('│')) { return l.into_iter().take(8).collect::<Vec<_>>().join("\n"); }
    let quote = |s: &str| s.split_once('│').is_some_and(|x| x.0.trim().parse::<u32>().is_ok()); let mut o: Vec<&str> = vec![];
    for (i, s) in l.iter().enumerate() { if (quote(s) && !s.contains('╭') && !l.get(i + 1).is_some_and(|n| n.contains('^'))) || (i > 0 && !s.contains('│') && !s.contains("┌─") && !s.trim_start().starts_with('=')) { continue; } o.push(s); if o.len() == 14 { break; } }
    o.join("\n")
}
pub fn half(f: f32) -> u16 {
    let b = f.to_bits(); let s = ((b >> 16) & 0x8000) as u16; let e = ((b >> 23) & 0xff) as i32 - 112; let m = b & 0x7fffff;
    if e >= 31 { return s | 0x7c00 | if f.is_nan() { 0x200 } else { 0 }; }
    if e <= 0 { if e < -10 { return s; } return s | ((m | 0x800000) >> (14 - e)) as u16; }
    s | ((e as u16) << 10) | (m >> 13) as u16
}
pub fn unhalf(h: u16) -> f32 {
    let s = if h & 0x8000 != 0 { -1.0 } else { 1.0 }; let e = (h >> 10) & 31; let m = (h & 0x3ff) as f32;
    s * match e { 0 => m * 2f32.powi(-24), 31 => if m == 0.0 { f32::INFINITY } else { f32::NAN }, _ => (1.0 + m / 1024.0) * 2f32.powi(e as i32 - 15) }
}
