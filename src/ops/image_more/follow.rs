//! What following hands and following faces have in common: a finder on its own thread that gets pictures from the graphics card,
//! and values that stay calm, are held and never jump.
use super::spot::Photo;
use super::*;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

// ----- steady when still, quick when moving -----
/// Low values of `amount` follow at once, high values calm more. Slow movements are averaged over a longer time than fast ones, so what is
/// held still does not tremble and what moves does not lag.
pub struct Calm<const N: usize> { pub at: [[f32; 3]; N], speed: [[f32; 3]; N], from: [[f32; 3]; N] }
/// How much of the way to go in `dt` seconds when changes faster than `hz` are smoothed away.
fn part(hz: f32, dt: f32) -> f32 { let x = std::f32::consts::TAU * hz * dt; x / (1.0 + x) }
impl<const N: usize> Calm<N> {
    pub fn new(p: &[[f32; 3]; N]) -> Calm<N> { Calm { at: *p, speed: [[0.0; 3]; N], from: *p } }
    pub fn follow(&mut self, to: &[[f32; 3]; N], amount: f32, dt: f32) {
        if dt <= 0.0 { return; } let amount = amount.clamp(0.0, 1.0); if amount <= 0.0 { *self = Calm::new(to); return; }
        let mut quick = [0.0; N]; let k = part(1.5, dt);
        for i in 0..N { for c in 0..3 { self.speed[i][c] += ((to[i][c] - self.from[i][c]) / dt - self.speed[i][c]) * k; } quick[i] = self.speed[i][0].hypot(self.speed[i][1]); } self.from = *to;
        let all = (0..2).map(|c| (self.speed.iter().map(|s| s[c]).sum::<f32>() / N as f32).powi(2)).sum::<f32>().sqrt(); let (slow, gain) = (10.0 * 0.05f32.powf(amount), 14.0 * (1.0 - 0.6 * amount));
        for i in 0..N { let k = part(slow + gain * quick[i].max(all), dt); for c in 0..3 { self.at[i][c] += (to[i][c] - self.at[i][c]) * k; } }
    }
}

// ----- held while nothing is in sight -----
/// Points over time. They stay where they are when nothing is found, and glide when it comes back somewhere else.
pub struct Held<const N: usize> { pub at: [[f32; 3]; N], calm: Option<Calm<N>>, /// What is left of the jump to something that came back somewhere else.
    gap: [[f32; 3]; N], pub ever: bool, seen: f32 }
impl<const N: usize> Held<N> {
    pub fn new(at: [[f32; 3]; N]) -> Held<N> { Held { at, calm: None, gap: [[0.0; 3]; N], ever: false, seen: 0.0 } }
    /// From 0 to 1, with a soft start and end.
    pub fn seen(&self) -> f32 { self.seen * self.seen * (3.0 - 2.0 * self.seen) }
    pub fn step(&mut self, to: Option<&[[f32; 3]; N]>, amount: f32, dt: f32) {
        self.seen = if to.is_some() { (self.seen + dt / 0.15).min(1.0) } else { (self.seen - dt / 0.35).max(0.0) };
        let Some(to) = to else { self.calm = None; return };
        match &mut self.calm { Some(c) => c.follow(to, amount, dt), None => { self.calm = Some(Calm::new(to)); for i in 0..N { for c in 0..3 { self.gap[i][c] = if self.ever { self.at[i][c] - to[i][c] } else { 0.0 }; } } } }
        self.ever = true; let keep = (-dt / 0.08).exp(); let c = self.calm.as_ref().unwrap(); for i in 0..N { for k in 0..3 { self.gap[i][k] *= keep; self.at[i][k] = c.at[i][k] + self.gap[i][k]; } }
    }
}

// ----- the finder on its own thread -----
/// Something that finds up to two of its kind in a picture.
pub trait Find: Sized + 'static { type Found: Send + 'static; const NAME: &'static str; fn new() -> Result<Self, String>; fn find(&mut self, im: &Photo, most: usize, least: f32) -> [Option<Self::Found>; 2]; }
/// A picture on its way to the finder: first copied off the graphics card, then sent on.
struct Job { buf: wgpu::Buffer, ready: Receiver<bool>, size: (u32, u32), sent: bool }
struct Ask { im: Photo, most: usize, least: f32 }
type Reply<T> = (Result<[Option<T>; 2], String>, f32);
struct Worker<T> { to: Sender<Ask>, from: Receiver<Reply<T>> }
pub struct Tracking<F: Find> { worker: Option<Worker<F::Found>>, jobs: VecDeque<Job>, /// The last picture that was looked at, and how.
    last: (Vec<u8>, usize, f32), pub found: [Option<F::Found>; 2], pub ms: f32, aspect: f32, pub looked: bool }
impl<F: Find> Default for Tracking<F> { fn default() -> Self { Tracking { worker: None, jobs: VecDeque::new(), last: (vec![], 0, 0.0), found: [None, None], ms: 0.0, aspect: 0.0, looked: false } } }
impl<F: Find> Tracking<F> {
    /// No picture: forget what was found, but not the shape of the picture.
    pub fn rest(&mut self) { self.found = [None, None]; self.jobs.clear(); self.worker = None; self.last.0.clear(); }
    /// Width of the picture divided by its height.
    pub fn aspect(&self) -> f32 { if self.aspect > 0.0 { self.aspect } else { 16.0 / 9.0 } }
}
fn worker<F: Find>() -> Result<Worker<F::Found>, String> {
    let ((to, jobs), (done, from)) = (channel::<Ask>(), channel());
    std::thread::Builder::new().name(F::NAME.into()).spawn(move || {
        let mut f = F::new(); while let Ok(a) = jobs.recv() { let at = std::time::Instant::now(); let r = f.as_mut().map(|f| f.find(&a.im, a.most, a.least)).map_err(|e| e.clone()); if done.send((r, at.elapsed().as_secs_f32() * 1000.0)).is_err() { return; } }
    }).map_err(|e| format!("could not start the {}: {e}", F::NAME))?;
    Ok(Worker { to, from })
}
/// Pictures are looked at with at most this many pixels on the long side.
const LONG: u32 = 768;
/// Sends the picture off and collects what is ready. A frame never waits for this, except when rendering to a file, where the result is exact.
pub fn exchange<F: Find>(cx: &mut Cx, st: &mut Tracking<F>, t: &Arc<Tex>, most: usize, least: f32) -> Result<(), String> {
    let exact = cx.e.offline; if st.worker.is_none() { st.worker = Some(worker::<F>()?); }
    if st.jobs.len() < 2 {
        let k = (t.w.max(t.h) as f32 / LONG as f32).max(1.0); let (w, h) = (((t.w as f32 / k).round() as u32).max(1), ((t.h as f32 / k).round() as u32).max(1)); let row = (w * 4).next_multiple_of(256);
        let s = pass(cx, "fn px_(uv: vec2f) -> vec4f { var c = vec3f(0.0); for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { c += clamp(t0(uv + vec2f(f32(x), f32(y)) * px() / 3.0).rgb, vec3f(0.0), vec3f(1.0)); } } return vec4f(c / 9.0, 1.0); }", &[], [Some(t), None, None, None, None], (w, h, TextureFormat::Rgba8Unorm), (0, 1), false)?;
        let g = &mut cx.e.gpu; let buf = g.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        g.enc().copy_texture_to_buffer(s.tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        g.flush(); let (tell, ready) = channel(); buf.map_async(wgpu::MapMode::Read, .., move |r| { let _ = tell.send(r.is_ok()); }); st.jobs.push_back(Job { buf, ready, size: (w, h), sent: false });
    }
    cx.e.gpu.device.poll(if exact { wgpu::PollType::wait_indefinitely() } else { wgpu::PollType::Poll }).map_err(|e| e.to_string())?;
    let Tracking { worker: Some(k), jobs, last, .. } = st else { return Err(format!("the {} is not running", F::NAME)) }; let mut i = jobs.iter().filter(|j| j.sent).count();
    while let Some(j) = jobs.get_mut(i) {
        match j.ready.try_recv() { Ok(true) => {} Ok(false) => return Err("the graphics card did not hand over the picture".into()), Err(_) => break }
        let (w, h) = (j.size.0 as usize, j.size.1 as usize); let raw = j.buf.get_mapped_range(..).map_err(|e| format!("{e:?}"))?; let px: Vec<u8> = raw.chunks_exact((w * 4).next_multiple_of(256)).flat_map(|r| &r[..w * 4]).copied().collect(); drop(raw);
        // Cameras are often slower than the screen: a picture seen before brings nothing new.
        if last.0 == px && (last.1, last.2) == (most, least) { jobs.remove(i); continue; }
        *last = (px.clone(), most, least); k.to.send(Ask { im: Photo { w, h, px }, most, least }).map_err(|_| format!("the {} stopped", F::NAME))?; j.sent = true; i += 1;
    }
    while st.jobs.front().is_some_and(|j| j.sent) {
        let from = &st.worker.as_ref().ok_or_else(|| format!("the {} is not running", F::NAME))?.from; let got = if exact { from.recv().map_err(|_| TryRecvError::Disconnected) } else { from.try_recv() };
        let (r, took) = match got { Ok(x) => x, Err(TryRecvError::Disconnected) => return Err(format!("the {} stopped", F::NAME)), Err(TryRecvError::Empty) => break };
        let j = st.jobs.pop_front().unwrap(); st.found = r?; st.aspect = j.size.0 as f32 / j.size.1 as f32; st.ms = if st.looked { st.ms * 0.9 + took * 0.1 } else { took }; st.looked = true;
    } Ok(())
}
