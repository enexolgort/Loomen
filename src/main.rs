mod data; mod engine; mod gpu; mod graph; mod io; mod noise; mod ops; mod points; mod py; mod render; mod ui;
#[cfg(test)] mod tests;
use eframe::egui;
use graph::{Graph, ROOT};
use std::sync::Arc;

const USAGE: &str = "PetDesigner - real-time node-based visual programming

usage: petdesigner [project.petd] [options]
  --gpu high|low|NAME     which graphics card to use (default: high)
  --example N             start with example N instead of the welcome project
  --edit OP               open the text or curve editor of operator OP
  --render OP FILE.png    render operator OP without a window, then exit
  --frames N              frames to advance before --render or --shot (default 60)
  --shot FILE.png WxH     draw the editor into an image without a window
  --save FILE.petd        write the loaded project or example to a file, then exit
  --list                  list every operator
  --version, --help";
struct Args { file: Option<String>, gpu: String, example: usize, render: Option<(String, String)>, shot: Option<(String, u32, u32)>, frames: u32, script: Option<String>, edit: Option<String>, save: Option<String> }
fn args() -> Result<Args, String> {
    let mut a = Args { file: None, gpu: "high".into(), example: 0, render: None, shot: None, frames: 60, script: None, edit: None, save: None }; let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() { let mut nx = |w: &str| it.next().ok_or(format!("{x} needs {w}")); match x.as_str() {
        "--help" | "-h" => { println!("{USAGE}"); std::process::exit(0) } "--version" => { println!("petdesigner {}", env!("CARGO_PKG_VERSION")); std::process::exit(0) }
        "--list" => { for d in ops::all() { println!("{:<10} {:<18} {}", d.family.name(), d.ty, d.help); } std::process::exit(0) }
        "--save" => a.save = Some(nx("a file")?), "--edit" => a.edit = Some(nx("an operator path")?), "--gpu" => a.gpu = nx("a name")?, "--example" => { a.example = nx("a number")?.parse().map_err(|_| "--example needs a number")?; if a.example >= ui::EXAMPLES.len() { return Err(format!("examples are numbered 0 to {}", ui::EXAMPLES.len() - 1)); } } "--frames" => a.frames = nx("a number")?.parse().map_err(|_| "--frames needs a number")?, "--run" => a.script = Some(nx("a script")?),
        "--render" => a.render = Some((nx("an operator path")?, nx("a file")?)), "--shot" => { let f = nx("a file")?; let s = nx("a size such as 1600x900")?; let (w, h) = s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or("size must look like 1600x900")?; a.shot = Some((f, w, h)); }
        f if f.starts_with('-') => return Err(format!("unknown option {f}\n\n{USAGE}")), f => a.file = Some(f.into()) } }
    Ok(a)
}
fn main() { if let Err(e) = run() { eprintln!("petdesigner: {e}"); std::process::exit(1); } }
fn run() -> Result<(), String> {
    let a = args()?;
    if a.render.is_some() || a.shot.is_some() || a.save.is_some() { return headless(a); }
    let want = a.gpu.to_lowercase();
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = if want == "low" { wgpu::PowerPreference::LowPower } else { wgpu::PowerPreference::HighPerformance };
    setup.device_descriptor = Arc::new(|ad| wgpu::DeviceDescriptor { label: Some("petdesigner"), required_features: gpu::wanted_features(ad), required_limits: ad.limits(), ..Default::default() });
    if want != "low" && want != "high" { let w = want.clone(); setup.native_adapter_selector = Some(Arc::new(move |ads: &[wgpu::Adapter], surf: Option<&wgpu::Surface<'_>>| ads.iter().find(|a| a.get_info().name.to_lowercase().contains(&w) && surf.is_none_or(|s| a.is_surface_supported(s))).cloned().ok_or_else(|| format!("no usable GPU matches '{w}'. Available: {}", ads.iter().map(|a| a.get_info().name).collect::<Vec<_>>().join(", "))))); }
    let opt = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("PetDesigner").with_app_id("petdesigner").with_icon(eframe::icon_data::from_png_bytes(ui::ICON).unwrap_or_default()).with_inner_size([1500.0, 900.0]).with_min_inner_size([800.0, 500.0]), renderer: eframe::Renderer::Wgpu, wgpu_options: egui_wgpu::WgpuConfiguration { wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup), ..Default::default() }, ..Default::default() };
    eframe::run_native("petdesigner", opt, Box::new(move |cc| {
        let rs = cc.wgpu_render_state.clone().ok_or("no GPU renderer")?; let info = rs.adapter.get_info(); let soft = info.device_type == wgpu::DeviceType::Cpu;
        eprintln!("GPU: {} ({:?}, {:?})", info.name, info.backend, info.device_type);
        let mut app = ui::App::new(engine::Engine::new(gpu::Gpu::new(rs.device.clone(), rs.queue.clone())), rs.renderer.clone(), info.name.clone(), soft);
        app.pinch = ui::gesture::Pinch::new(cc);
        match &a.file { Some(f) => app.open(f.into()), None => app.example(a.example) } app.edit(a.edit.as_deref());
        Ok(Box::new(app))
    })).map_err(|e| e.to_string())
}
fn headless(a: Args) -> Result<(), String> {
    let mut e = engine::Engine::new(gpu::Gpu::headless()?); e.offline = true;
    if a.render.is_some() || a.save.is_some() {
        match &a.file { Some(f) => { let (g, w) = Graph::load(&std::fs::read_to_string(f).map_err(|x| format!("{f}: {x}"))?)?; for x in w { eprintln!("warning: {x}"); } e.project_dir = std::path::Path::new(f).parent().map(|p| p.into()).unwrap_or_default(); e.replace_graph(g); } None => e.run(ROOT, ui::EXAMPLES[a.example].1)? }
        if let Some(s) = &a.script { e.run(ROOT, s)?; }
        if let Some(f) = &a.save { std::fs::write(f, e.g.save()).map_err(|x| format!("{f}: {x}"))?; }
        let Some((op, out)) = &a.render else { return Ok(()) };
        let id = e.g.resolve(ROOT, op).ok_or(format!("no operator '{op}'"))?; let dt = 1.0 / e.g.timeline.fps;
        for _ in 0..a.frames.max(1) - 1 { e.step(dt); e.output(id, 0); e.finish(); }
        e.step(dt); let o = e.output(id, 0); if let Some(x) = e.error(id) { return Err(format!("{op}: {x}")); }
        let data::Out::Image(t) = o else { return Err(format!("{op} is not an image")) }; let px = e.gpu.read_rgba8(&t)?;
        return image::save_buffer(out, &px, t.w, t.h, image::ColorType::Rgba8).map_err(|x| x.to_string());
    }
    let (out, w, h) = a.shot.unwrap(); let fmt = wgpu::TextureFormat::Rgba8Unorm;
    let rend = Arc::new(egui::mutex::RwLock::new(egui_wgpu::Renderer::new(&e.gpu.device, fmt, Default::default())));
    let mut app = ui::App::new(e, rend.clone(), "headless".into(), false); match &a.file { Some(f) => app.open(f.into()), None => app.example(a.example) } if let Some(s) = &a.script { app.e.run(ROOT, s)?; app.want_frame = true; } app.edit(a.edit.as_deref());
    if let Some(i) = app.e.g.nodes[&ROOT].children.last() { app.sel = vec![*i]; } app.want_frame = false;
    let ctx = egui::Context::default(); let target = app.e.gpu.texture(w, h, fmt); let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: 1.0 };
    for k in 0..a.frames.max(2) {
        if k == 0 { app.sel.clear(); app.want_frame = true; } if k == 1 && let Some(i) = app.e.g.nodes[&ROOT].children.last() { app.sel = vec![*i]; }
        let inp = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32))), time: Some(k as f64 / 60.0), ..Default::default() };
        let mut o = ctx.run_ui(inp, |ui| app.frame(ui, Some(1.0 / 60.0))); let prims = ctx.tessellate(std::mem::take(&mut o.shapes), 1.0); let g = &mut app.e.gpu; let (d, q) = (g.device.clone(), g.queue.clone()); let mut r = rend.write();
        for (id, ds) in &o.textures_delta.set { for x in ds.iter() { r.update_texture(&d, &q, *id, x); } }
        let cb = r.update_buffers(&d, &q, g.enc(), &prims, &sd); q.submit(cb);
        { let mut rp = g.enc().begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &target.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], ..Default::default() }).forget_lifetime(); r.render(&mut rp, &prims, &sd); }
        g.flush(); for id in &o.textures_delta.free { r.free_texture(id); } o.textures_delta.clear();
    }
    let px = app.e.gpu.read_rgba8(&target)?; for (l, m) in &app.e.log { if *l == engine::Level::Error { eprintln!("{m}"); } }
    image::save_buffer(&out, &px, w, h, image::ColorType::Rgba8).map_err(|x| x.to_string())
}
