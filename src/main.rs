mod awake; mod data; mod engine; mod film; mod gpu; mod graph; mod io; mod noise; mod ops; mod points; mod py; mod render; mod ui;
#[cfg(test)] mod tests;
use eframe::egui;
use graph::{Graph, ROOT};
use std::sync::Arc;

const USAGE: &str = "Loomen - real-time node-based visual programming

usage: loomen [project.petd] [options]
  --gpu high|low|NAME     which graphics card to use (default: high)
  --edit OP               open operator OP in its own window
  --render OP FILE.png    render operator OP without a window, then exit (.mp4 records every frame, with sound)
  --sound FILE.wav        record only the sound of --frames frames, then exit
  --frames N              frames to advance before --render or --shot (default 60)
  --fps N                 frames per second of a video
  --skip N                frames to run before a video starts
  --shot FILE.png WxH     draw the editor into an image without a window
  --view 'F X Y ZOOM; ..'  fly over the network during --shot: frame, middle of the view, zoom
  --scale N               size of the interface for --shot
  --full                  --shot shows the full-screen output, as with F1
  --save FILE.petd        write the loaded project to a file, then exit
  --size WxH              picture size for --render, for projects that use the default size
  --folder DIR            where the project looks for its files (default: next to it)
  --progress              report every frame of a video, and stop when the input closes
  --list                  list every operator
  --about OP              settings of one operator
  --version, --help";
struct Args { file: Option<String>, gpu: String, render: Option<(String, String)>, shot: Option<(String, u32, u32)>, frames: u32, script: Option<String>, edit: Option<String>, view: Option<String>, scale: f32, size: Option<(u32, u32)>, skip: u32, fps: f64, save: Option<String>, full: bool, sound: Option<String>, folder: Option<String>, progress: bool }
fn args() -> Result<Args, String> {
    let mut a = Args { file: None, gpu: "high".into(), render: None, shot: None, frames: 60, script: None, edit: None, view: None, scale: 1.0, size: None, skip: 0, fps: 0.0, save: None, full: false, sound: None, folder: None, progress: false }; let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() { let mut nx = |w: &str| it.next().ok_or(format!("{x} needs {w}")); match x.as_str() {
        "--help" | "-h" => { println!("{USAGE}"); std::process::exit(0) } "--version" => { println!("loomen {}", env!("CARGO_PKG_VERSION")); std::process::exit(0) }
        "--list" => { for d in ops::all() { println!("{:<10} {:<18} {}", d.family.name(), d.ty, d.help); } std::process::exit(0) }
        "--about" => { let o = nx("an operator type, or all")?; for d in ops::all().iter().filter(|d| o == "all" || d.ty == o) { println!("{} ({}, inputs {}-{}): {}", d.ty, d.family.name(), d.min_in, d.max_in, d.help); for p in &d.params { println!("    {:<14} {:<24} {} [{}]", p.name, p.label, match &p.kind { graph::Kind::Menu(m) => m.join("|"), graph::Kind::Float { min, max } => format!("{min}..{max}"), graph::Kind::Int { min, max } => format!("{min}..{max}"), k => format!("{k:?}").to_lowercase() }, p.default.text()); } } std::process::exit(0) }
        "--size" => { let s = nx("a size such as 1080x1920")?; a.size = Some(s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or("size must look like 1080x1920")?); }
        "--fps" => a.fps = nx("a number")?.parse::<f64>().ok().filter(|f| (1.0..=240.0).contains(f)).ok_or("--fps needs a number from 1 to 240")?,
        "--skip" => a.skip = nx("a number")?.parse().map_err(|_| "--skip needs a number")?,
        "--sound" => a.sound = Some(nx("a file")?), "--folder" => a.folder = Some(nx("a folder")?), "--progress" => a.progress = true,
        "--full" => a.full = true, "--save" => a.save = Some(nx("a file")?), "--edit" => a.edit = Some(nx("an operator path")?), "--gpu" => a.gpu = nx("a name")?, "--frames" => a.frames = nx("a number")?.parse().map_err(|_| "--frames needs a number")?, "--view" => a.view = Some(nx("camera positions")?), "--scale" => a.scale = nx("a number")?.parse::<f32>().ok().filter(|s| (0.25..=8.0).contains(s)).ok_or("--scale needs a number from 0.25 to 8")?, "--run" => a.script = Some(nx("a script")?),
        "--render" => a.render = Some((nx("an operator path")?, nx("a file")?)), "--shot" => { let f = nx("a file")?; let s = nx("a size such as 1600x900")?; let (w, h) = s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or("size must look like 1600x900")?; a.shot = Some((f, w, h)); }
        f if f.starts_with('-') => return Err(format!("unknown option {f}\n\n{USAGE}")), f => a.file = Some(f.into()) } }
    Ok(a)
}
fn main() { if let Err(e) = run() { eprintln!("loomen: {e}"); std::process::exit(1); } }
fn run() -> Result<(), String> {
    let a = args()?;
    if a.render.is_some() || a.shot.is_some() || a.save.is_some() || a.sound.is_some() { return headless(a); }
    let want = a.gpu.to_lowercase();
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = if want == "low" { wgpu::PowerPreference::LowPower } else { wgpu::PowerPreference::HighPerformance };
    setup.device_descriptor = Arc::new(|ad| wgpu::DeviceDescriptor { label: Some("loomen"), required_features: gpu::wanted_features(ad), required_limits: ad.limits(), ..Default::default() });
    if want != "low" && want != "high" { let w = want.clone(); setup.native_adapter_selector = Some(Arc::new(move |ads: &[wgpu::Adapter], surf: Option<&wgpu::Surface<'_>>| ads.iter().find(|a| a.get_info().name.to_lowercase().contains(&w) && surf.is_none_or(|s| a.is_surface_supported(s))).cloned().ok_or_else(|| format!("no usable GPU matches '{w}'. Available: {}", ads.iter().map(|a| a.get_info().name).collect::<Vec<_>>().join(", "))))); }
    let opt = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Loomen").with_app_id("loomen").with_icon(eframe::icon_data::from_png_bytes(ui::ICON).unwrap_or_default()).with_inner_size([1500.0, 900.0]).with_min_inner_size([800.0, 500.0]), renderer: eframe::Renderer::Wgpu, wgpu_options: egui_wgpu::WgpuConfiguration { wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup), ..Default::default() }, ..Default::default() };
    awake::run(opt, move |cc| {
        let rs = cc.wgpu_render_state.clone().ok_or("no GPU renderer")?; let info = rs.adapter.get_info(); let soft = info.device_type == wgpu::DeviceType::Cpu;
        eprintln!("GPU: {} ({:?}, {:?})", info.name, info.backend, info.device_type);
        let mut app = ui::App::new(engine::Engine::new(gpu::Gpu::new(rs.device.clone(), rs.queue.clone())), rs.renderer.clone(), info.name.clone(), soft);
        app.pinch = ui::gesture::Pinch::new(cc);
        match &a.file { Some(f) => app.open(f.into()), None => app.choosing = true } app.edit(a.edit.as_deref());
        Ok(app)
    })
}
fn film(e: &mut engine::Engine, a: &Args, op: Option<graph::NodeId>, out: &str) -> Result<(), String> {
    static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if a.fps > 0.0 { e.g.timeline.fps = a.fps; } let f = film::Film { op, out: std::path::Path::new(out), frames: a.frames, skip: a.skip, dt: 1.0 / e.g.timeline.fps }; let all = f.skip + f.frames.max(1);
    if a.progress { std::thread::spawn(|| { let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink()); STOP.store(true, std::sync::atomic::Ordering::Relaxed); }); }
    let made = film::make(e, &f, &STOP, |k| if a.progress { println!("frame {k}/{all}"); })?; failing(e);
    if a.progress { println!("made {}", made.display()); } else if made != f.out { println!("{out} exists already, so this one is {}", made.display()); } Ok(())
}
/// Camera moves for --view: `frame x y zoom; ...` with x, y the point of the network in the middle.
fn camera(s: &str) -> Result<Vec<[f32; 4]>, String> {
    let v: Vec<[f32; 4]> = s.split(';').filter(|k| !k.trim().is_empty()).map(|k| { let n: Vec<f32> = k.split_whitespace().filter_map(|x| x.parse().ok()).collect(); <[f32; 4]>::try_from(n).map_err(|_| format!("--view: '{}' is not: frame x y zoom", k.trim())) }).collect::<Result<_, _>>()?;
    if v.is_empty() { Err("--view needs at least one position".into()) } else { Ok(v) }
}
/// Eased position between the keys; zoom changes evenly to the eye.
fn fly(v: &[[f32; 4]], f: f32) -> [f32; 3] {
    let i = v.iter().rposition(|k| k[0] <= f).unwrap_or(0); let a = v[i]; let Some(b) = v.get(i + 1).filter(|_| f > a[0]) else { return [a[1], a[2], a[3]] };
    let t = (f - a[0]) / (b[0] - a[0]).max(1e-3); let t = t * t * t * (t * (t * 6.0 - 15.0) + 10.0); let z = a[3] * (b[3] / a[3]).powf(t); let q = if (a[3] - b[3]).abs() < 1e-3 { t } else { (1.0 / a[3] - 1.0 / z) / (1.0 / a[3] - 1.0 / b[3]) };
    [a[1] + (b[1] - a[1]) * q, a[2] + (b[2] - a[2]) * q, z]
}
/// Lists every operator that has an error, which a picture alone doesn't show.
fn failing(e: &engine::Engine) {
    for (id, r) in &e.rt { if let (Some(x), Some(n)) = (&r.err, e.g.get(*id)) { eprintln!("{}: {x}", n.name); } }
}
fn headless(a: Args) -> Result<(), String> {
    let mut e = engine::Engine::new(gpu::Gpu::headless_on(a.gpu != "low")?); e.offline = true;
    if a.render.is_some() || a.save.is_some() || a.sound.is_some() {
        match &a.file { Some(f) => { let (g, w) = Graph::load(&std::fs::read_to_string(f).map_err(|x| format!("{f}: {x}"))?)?; for x in w { eprintln!("warning: {x}"); } e.project_dir = std::path::Path::new(f).parent().map(|p| p.into()).unwrap_or_default(); e.replace_graph(g); } None => {} } if let Some(d) = &a.folder { e.project_dir = d.into(); }
        if let Some(s) = &a.script { e.run(ROOT, s)?; }
        if let Some((w, h)) = a.size { for n in e.g.nodes.values_mut() { if n.family() == graph::Family::Image && n.param("resw").is_some_and(|p| p.value.num() == p.def.default.num() && p.expr.is_none()) { n.set("resw", graph::Value::Num(w as f64)); n.set("resh", graph::Value::Num(h as f64)); } } }
        if let Some(f) = &a.save { std::fs::write(f, e.g.save()).map_err(|x| format!("{f}: {x}"))?; }
        if let Some(f) = &a.sound { if !film::is(f, &film::SOUND) { return Err(format!("--sound needs a file that ends in {}", film::SOUND.join(", "))); } return film(&mut e, &a, None, f); }
        let Some((op, out)) = &a.render else { return Ok(()) };
        let id = e.g.resolve(ROOT, op).ok_or(format!("no operator '{op}'"))?; if a.fps > 0.0 { e.g.timeline.fps = a.fps; } let dt = 1.0 / e.g.timeline.fps;
        if film::is(out, &film::VIDEO) { return film(&mut e, &a, Some(id), out); }
        for _ in 0..a.frames.max(1) - 1 { e.step(dt); e.output(id, 0); e.finish(); let _ = e.gpu.device.poll(wgpu::PollType::wait_indefinitely()); } // heavy pictures would pile up in memory
        e.step(dt); let o = e.output(id, 0); if let Some(x) = e.error(id) { return Err(format!("{op}: {x}")); }
        let data::Out::Image(t) = o else { return Err(format!("{op} is not an image")) }; let px = e.gpu.read_rgba8(&t)?; failing(&e);
        return image::save_buffer(out, &px, t.w, t.h, image::ColorType::Rgba8).map_err(|x| x.to_string());
    }
    let (out, w, h) = a.shot.unwrap(); let fmt = wgpu::TextureFormat::Rgba8Unorm;
    let rend = Arc::new(egui::mutex::RwLock::new(egui_wgpu::Renderer::new(&e.gpu.device, fmt, Default::default())));
    let mut app = ui::App::new(e, rend.clone(), "headless".into(), false); match &a.file { Some(f) => app.open(f.into()), None => {} } if let Some(s) = &a.script { app.e.run(ROOT, s)?; app.want_frame = true; } app.edit(a.edit.as_deref()); app.perform = a.full;
    if let Some(i) = app.e.g.nodes[&ROOT].children.last() { app.sel = vec![*i]; } app.want_frame = false;
    let ctx = egui::Context::default(); let target = app.e.gpu.texture(w, h, fmt); let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: a.scale };
    let fps = if a.fps > 0.0 { a.fps } else { 60.0 }; app.e.g.timeline.fps = fps;
    let cam = a.view.as_deref().map(camera).transpose()?; let mut enc = if film::is(&out, &film::VIDEO) { Some(io::Encoder::start(std::path::Path::new(&out), w, h, fps as f32, "high")?) } else { None };
    for k in 0..(a.frames + a.skip).max(2) {
        if k == 0 { app.sel.clear(); app.want_frame = true; } if k == 1 && cam.is_none() && enc.is_none() && let Some(i) = app.e.g.nodes[&ROOT].children.last() { app.sel = vec![*i]; }
        if enc.is_some() { app.quiet(); }
        if let Some(v) = &cam { let [x, y, z] = fly(v, k as f32 - a.skip as f32); let area = egui::vec2(w as f32, h as f32 - 38.0 * a.scale) / a.scale; app.want_frame = false; app.views.insert(app.cur, (area * 0.5 - egui::vec2(x, y) * z, z)); }
        let inp = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32) / a.scale)), viewports: std::iter::once((egui::ViewportId::ROOT, egui::ViewportInfo { native_pixels_per_point: Some(a.scale), ..Default::default() })).collect(), time: Some(k as f64 / fps), ..Default::default() };
        let mut o = ctx.run_ui(inp, |ui| app.frame(ui, Some(1.0 / fps))); let prims = ctx.tessellate(std::mem::take(&mut o.shapes), a.scale); let g = &mut app.e.gpu; let (d, q) = (g.device.clone(), g.queue.clone()); let mut r = rend.write();
        for (id, ds) in &o.textures_delta.set { for x in ds.iter() { r.update_texture(&d, &q, *id, x); } }
        let cb = r.update_buffers(&d, &q, g.enc(), &prims, &sd); q.submit(cb);
        { let mut rp = g.enc().begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &target.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], ..Default::default() }).forget_lifetime(); r.render(&mut rp, &prims, &sd); }
        g.flush(); for id in &o.textures_delta.free { r.free_texture(id); } o.textures_delta.clear();
        if let Some(v) = &mut enc && k >= a.skip.max(2) { let px = app.e.gpu.read_rgba8(&target)?; v.write(&px, w, h)?; }
    }
    if let Some(v) = enc { failing(&app.e); return v.finish(); }
    let px = app.e.gpu.read_rgba8(&target)?; for (l, m) in &app.e.log { if *l == engine::Level::Error { eprintln!("{m}"); } }
    image::save_buffer(&out, &px, w, h, image::ColorType::Rgba8).map_err(|x| x.to_string())
}
