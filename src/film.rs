//! Makes finished video and sound files from a project, frame by frame, without a window.
use crate::{data::Out, engine::Engine, graph::NodeId, io};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const VIDEO: [&str; 4] = ["mp4", "mov", "mkv", "webm"];
pub const SOUND: [&str; 5] = ["wav", "flac", "mp3", "m4a", "ogg"];
pub fn is(p: &str, of: &[&str]) -> bool { Path::new(p).extension().and_then(|e| e.to_str()).is_some_and(|e| of.contains(&e.to_lowercase().as_str())) }

/// What to make: `op` is the picture (none for sound alone).
pub struct Film<'a> { pub op: Option<NodeId>, pub out: &'a Path, pub frames: u32, pub skip: u32, pub dt: f64 }
/// Files that only exist while work goes on. They are removed however it ends.
struct Parts(Vec<PathBuf>);
impl Drop for Parts { fn drop(&mut self) { for p in &self.0 { let _ = std::fs::remove_file(p); } } }

/// Returns the file that was made; it gets a number if the name was taken. `tell` hears how many frames are done.
pub fn make(e: &mut Engine, f: &Film, stop: &AtomicBool, mut tell: impl FnMut(u32)) -> Result<PathBuf, String> {
    let name = |id| e.g.path(id); let what = f.op.map(name).unwrap_or_default();
    if let Some(d) = f.out.parent().filter(|d| !d.as_os_str().is_empty()) && !d.is_dir() { return Err(format!("folder {} does not exist", d.display())); }
    let ext = f.out.extension().and_then(|x| x.to_str()).ok_or("choose a file name, for example take.mp4")?.to_lowercase();
    let pcm = io::free_name(&f.out.with_extension("part.pcm")); let mut parts = Parts(vec![pcm.clone()]); let mut enc: Option<io::Encoder> = None;
    for k in 0..f.skip + f.frames.max(1) {
        if stop.load(Relaxed) { drop(enc); return Err("stopped".into()); }
        if k == f.skip { e.audio.tape = Some(io::Tape::start(&pcm)?); }
        e.step(f.dt);
        if let Some(id) = f.op {
            let o = e.output(id, 0); if let Some(x) = e.error(id) { return Err(format!("{what}: {x}")); }
            let Out::Image(t) = o else { return Err(format!("{what} is not an image")) };
            if k >= f.skip {
                let px = e.gpu.read_rgba8(&t)?;
                if enc.is_none() { let x = io::Encoder::start(&f.out.with_extension(format!("part.{ext}")), t.w, t.h, (1.0 / f.dt) as f32, "high")?; parts.0.push(x.path.clone()); enc = Some(x); }
                enc.as_mut().unwrap().write(&px, t.w, t.h)?;
            }
        }
        e.finish(); if k < f.skip || f.op.is_none() { let _ = e.gpu.device.poll(wgpu::PollType::wait_indefinitely()); }
        tell(k + 1);
    }
    let heard = e.audio.tape.take().ok_or("no sound was recorded")?.finish()?; let film = enc.as_ref().map(|x| x.path.clone()); if let Some(x) = enc { x.finish()?; }
    let out = io::free_name(f.out);
    match film {
        Some(v) if !heard => std::fs::rename(&v, &out).map_err(|x| format!("{}: {x}", out.display()))?,
        None if !heard => return Err("there is no sound in this project".into()),
        v => io::join(v.as_deref(), &pcm, &out).inspect_err(|_| { let _ = std::fs::remove_file(&out); })?,
    }
    Ok(out)
}

#[cfg(test)] mod tests {
    use super::*; use crate::{gpu::Gpu, graph::ROOT};
    const PIC: &str = "c = op('/').create('circle_image', 'c', res='custom', resw=64, resh=48)\n";
    const TONE: &str = "g = op('/').create('loomengrid', 'g')\nfor n in g.ops('*'): n.destroy()\no = g.create('oscillator_grid', 'o')\nz = g.create('output_grid', 'z')\nz.connect(o)\n";
    fn with(s: &str) -> Engine { let mut e = Engine::new(Gpu::headless().expect("GPU")); e.offline = true; e.run(ROOT, s).unwrap(); e }
    fn folder(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("loomen-film-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    fn go(e: &mut Engine, op: Option<&str>, out: &Path, stop: bool) -> Result<PathBuf, String> { let op = op.map(|o| e.g.resolve(ROOT, o).unwrap()); make(e, &Film { op, out, frames: 30, skip: 6, dt: 1.0 / 30.0 }, &AtomicBool::new(stop), |_| {}) }
    fn files(d: &Path) -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into()).collect(); v.sort(); v }
    fn seconds(p: &Path) -> f64 { let c = io::decode_audio(p).unwrap(); assert!(c.l.iter().any(|x| x.abs() > 0.05), "silent"); c.l.len() as f64 / 48000.0 }
    #[test] fn a_film_has_its_sound() {
        let d = folder("sound"); let mut e = with(&format!("{PIC}{TONE}")); let p = go(&mut e, Some("c"), &d.join("a.mp4"), false).unwrap(); let s = seconds(&p); assert!((s - 1.0).abs() < 0.06, "{s} s");
        assert_eq!(go(&mut e, Some("c"), &d.join("a.mp4"), false).unwrap(), d.join("a_1.mp4"), "nothing is overwritten"); assert_eq!(files(&d), ["a.mp4", "a_1.mp4"], "no leftovers"); std::fs::remove_dir_all(d).unwrap();
    }
    #[test] fn sound_alone_and_picture_alone() {
        let d = folder("alone"); let mut e = with(TONE); let p = go(&mut e, None, &d.join("t.wav"), false).unwrap(); let s = seconds(&p); assert!((s - 1.0).abs() < 0.001, "{s} s");
        let mut e = with(PIC); let p = go(&mut e, Some("c"), &d.join("p.mp4"), false).unwrap(); assert!(io::decode_audio(&p).is_err() && p.metadata().unwrap().len() > 500);
        assert!(go(&mut e, None, &d.join("n.wav"), false).unwrap_err().contains("no sound")); assert_eq!(go(&mut e, Some("c"), &d.join("s.mp4"), true).unwrap_err(), "stopped"); assert!(go(&mut e, Some("c"), &d.join("no/s.mp4"), false).unwrap_err().contains("does not exist"));
        assert_eq!(files(&d), ["p.mp4", "t.wav"], "no leftovers"); std::fs::remove_dir_all(d).unwrap();
    }
}
