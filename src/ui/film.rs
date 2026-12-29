//! "Make a video": asks what to make, then lets a second, windowless Loomen do it while you go on working.
use super::*;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// Picture sizes to choose from. The first leaves every operator as it is.
const SIZES: [(&str, Option<(u32, u32)>); 5] = [("As in the project", None), ("Phone, 1080 x 1920", Some((1080, 1920))), ("Full HD, 1920 x 1080", Some((1920, 1080))), ("Square, 1080 x 1080", Some((1080, 1080))), ("4K, 3840 x 2160", Some((3840, 2160)))];
pub struct Film { pub op: Option<NodeId>, pub seconds: f64, pub from: f64, pub fps: f64, pub size: usize }
#[derive(Default)] struct Told { done: u32, all: u32, end: Option<Result<String, String>> }
/// A film being made. Letting go of it stops the work, and the other Loomen cleans up after itself.
pub struct Job { child: Child, told: Arc<Mutex<Told>>, project: PathBuf, since: std::time::Instant }
impl Drop for Job { fn drop(&mut self) { drop(self.child.stdin.take()); let _ = std::fs::remove_file(&self.project); } }

impl Job {
    fn start(project: &str, folder: &std::path::Path, op: Option<String>, f: &Film, out: &std::path::Path) -> Result<Job, String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let copy = std::env::temp_dir().join(format!("loomen-film-{}-{}.petd", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut o = std::fs::OpenOptions::new(); o.write(true).create_new(true); #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); }
        o.open(&copy).and_then(|mut w| std::io::Write::write_all(&mut w, project.as_bytes())).map_err(|e| format!("{}: {e}", copy.display()))?;
        // The program file may have been replaced by an update since it started; this link still leads to the running one.
        let me = if cfg!(target_os = "linux") { PathBuf::from("/proc/self/exe") } else { std::env::current_exe().map_err(|e| e.to_string())? };
        let mut c = Command::new(me); c.arg(&copy).arg("--folder").arg(folder).args(["--progress", "--fps", &f.fps.to_string(), "--frames", &frames(f.seconds, f.fps).to_string(), "--skip", &((f.from.max(0.0) * f.fps).round() as u32).to_string()]);
        match op { Some(p) => { c.args(["--render", &p]).arg(out); } None => { c.arg("--sound").arg(out); } } if let Some((w, h)) = SIZES[f.size].1 { c.args(["--size", &format!("{w}x{h}")]); }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| { let _ = std::fs::remove_file(&copy); e.to_string() })?;
        let told: Arc<Mutex<Told>> = Default::default(); let (t, err, lines) = (told.clone(), crate::io::drain(child.stderr.take()), child.stdout.take());
        std::thread::spawn(move || {
            let mut file = None;
            for l in lines.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) { if let Some(p) = l.strip_prefix("made ") { file = Some(p.to_string()); } else if let Some((a, b)) = l.strip_prefix("frame ").and_then(|l| l.split_once('/')) && let Ok(mut t) = t.lock() { t.done = a.parse().unwrap_or(0); t.all = b.parse().unwrap_or(0); } }
            std::thread::sleep(std::time::Duration::from_millis(50)); // the last words on the error pipe
            if let Ok(mut t) = t.lock() { t.end = Some(file.ok_or_else(|| { let m = crate::io::last_line(&err); m.strip_prefix("loomen: ").unwrap_or(&m).to_string() })); }
        });
        Ok(Job { child, told, project: copy, since: std::time::Instant::now() })
    }
}
fn frames(seconds: f64, fps: f64) -> u32 { (seconds * fps).round().clamp(1.0, 5e6) as u32 }
/// Time in words: `45 s`, `3 min 20 s`.
fn spell(s: f64) -> String { let s = s.max(0.0).round() as u64; if s < 60 { format!("{s} s") } else { format!("{} min {} s", s / 60, s % 60) } }

impl App {
    /// Pictures that can be filmed: what is on show first, then every other one.
    fn pictures(&self) -> Vec<NodeId> {
        let g = &self.e.g; let mut v: Vec<NodeId> = g.nodes.values().filter(|n| n.id != ROOT && g.out_family(n.id, 0) == Some(Family::Image)).map(|n| n.id).collect(); let first = self.display_op();
        v.sort_by_key(|i| { let n = &g.nodes[i]; (Some(*i) != first, !n.display, n.parent != ROOT, g.path(*i)) }); v
    }
    pub fn ask_film(&mut self) {
        let op = self.pictures().first().copied(); let (seconds, from, size) = self.film.as_ref().or(self.filmed.as_ref()).map_or((30.0, 0.0, 0), |f| (f.seconds, f.from, f.size));
        self.film = Some(Film { op, seconds, from, fps: self.e.g.timeline.fps.clamp(1.0, 240.0), size });
    }
    pub fn film_windows(&mut self, ctx: &Context) {
        if let Some(mut f) = self.film.take() {
            let all = self.pictures(); if f.op.is_some_and(|o| !all.contains(&o)) { f.op = all.first().copied(); } let (mut go, mut open) = (false, true); let name = |a: &App, o: Option<NodeId>| o.map_or("None, only the sound".into(), |o| a.e.g.path(o));
            self.window("Make a video").id(Id::new("film")).title_bar(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.strong("Make a video"); ui.weak("It starts from the beginning of the project, with everything you hear.\nYou can go on working meanwhile."); ui.add_space(8.0);
                Grid::new("film_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    ui.label("Picture"); ComboBox::from_id_salt("film_op").width(230.0).selected_text(name(self, f.op)).show_ui(ui, |ui| { for o in all.iter().map(|o| Some(*o)).chain([None]) { if ui.selectable_label(f.op == o, name(self, o)).clicked() { f.op = o; } } }); ui.end_row();
                    ui.label("Length"); ui.add(DragValue::new(&mut f.seconds).range(0.1..=3600.0).speed(0.5).max_decimals(1).suffix(" s")); ui.end_row();
                    ui.label("Leave out the first").on_hover_text("This part still runs, but is not filmed"); ui.add(DragValue::new(&mut f.from).range(0.0..=3600.0).speed(0.5).max_decimals(1).suffix(" s")); ui.end_row();
                    if f.op.is_some() {
                        ui.label("Frames per second"); ui.horizontal(|ui| for r in [24.0, 30.0, 60.0] { if ui.selectable_label(f.fps == r, format!("{r}")).clicked() { f.fps = r; } }); ui.end_row();
                        ui.label("Size"); ComboBox::from_id_salt("film_size").width(230.0).selected_text(SIZES[f.size].0).show_ui(ui, |ui| for (k, s) in SIZES.iter().enumerate() { if ui.selectable_label(f.size == k, s.0).clicked() { f.size = k; } }).response.on_hover_text("Changes pictures that still have the standard size. Those you gave a size of their own keep it."); ui.end_row();
                    }
                });
                ui.add_space(8.0); ui.horizontal(|ui| { if ui.button("Choose a file and start").clicked() { go = true; } if ui.button("Cancel").clicked() { open = false; } });
            });
            if ctx.input(|i| i.key_pressed(Key::Escape)) { open = false; }
            if go { let (kind, ends, title) = if f.op.is_some() { ("Video", &crate::film::VIDEO[..], "mp4") } else { ("Sound", &crate::film::SOUND[..], "wav") }; let stem = self.path.as_ref().and_then(|p| p.file_stem()).map_or("loomen".into(), |s| s.to_string_lossy().into_owned());
                if let Some(mut p) = rfd::FileDialog::new().add_filter(kind, ends).set_file_name(format!("{stem}.{title}")).save_file() { if !crate::film::is(&p.to_string_lossy(), ends) { p.as_mut_os_string().push(format!(".{title}")); } self.film_to(f, &p); return; } }
            if open { self.film = Some(f); } else { self.filmed = Some(f); }
        }
        let Some(j) = &self.job else { return }; let (done, all, end) = { let mut t = j.told.lock().unwrap_or_else(|e| e.into_inner()); (t.done, t.all, t.end.take()) };
        if let Some(r) = end { self.job = None; self.toast(match r { Ok(p) => format!("finished: {p}"), Err(e) if e.is_empty() => "the video could not be made".into(), Err(e) => format!("the video could not be made: {e}") }); return; }
        let k = done as f32 / all.max(1) as f32; let gone = j.since.elapsed().as_secs_f64(); let mut stop = false;
        self.window("Making").id(Id::new("filming")).title_bar(false).resizable(false).anchor(Align2::RIGHT_BOTTOM, [-22.0, -66.0]).show(ctx, |ui| {
            self.glass(ui, ui.max_rect().expand(12.0), self.theme.radius); ui.horizontal(|ui| { ui.label(if k > 0.02 { format!("Making your file, {} left", spell(gone / k as f64 * (1.0 - k as f64))) } else { "Making your file".into() }); if ui.button("Stop").clicked() { stop = true; } }); ui.add(ProgressBar::new(k).desired_width(250.0).show_percentage());
        });
        if stop { self.job = None; self.toast("stopped, nothing was kept"); }
    }
    pub fn film_to(&mut self, f: Film, out: &std::path::Path) {
        let folder = std::path::absolute(&self.e.project_dir).unwrap_or_else(|_| self.e.project_dir.clone()); let r = Job::start(&self.e.g.save(), &folder, f.op.map(|o| self.e.g.path(o)), &f, out);
        match r { Ok(j) => { self.job = Some(j); self.toast("making your file"); } Err(e) => self.toast(format!("could not start: {e}")) } self.filmed = Some(f);
    }
}
#[cfg(test)] #[test] fn lengths() { assert_eq!((frames(30.0, 60.0), frames(0.0, 24.0), frames(1.5, 24.0)), (1800, 1, 36)); assert_eq!((spell(44.6).as_str(), spell(200.0).as_str(), spell(-3.0).as_str()), ("45 s", "3 min 20 s", "0 s")); }
