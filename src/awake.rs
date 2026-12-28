//! Keeps sound and signals running while the window is not drawn.
//!
//! The engine normally advances once per drawn frame. A desktop asks a window on another workspace, or behind a
//! full-screen one, for no frames at all, so the sound would stop. `Awake` wraps eframe's event loop and advances the
//! engine by itself, on the same thread, as soon as frames stay away.
use crate::ui::App; use eframe::{App as _, egui};
use egui_winit::winit::{application::ApplicationHandler, event::{DeviceEvent, DeviceId, StartCause, WindowEvent}, event_loop::{ActiveEventLoop, ControlFlow, EventLoop}, window::WindowId};
use std::{cell::{OnceCell, RefCell}, rc::Rc, time::{Duration, Instant}};

/// Time between engine steps while nothing is drawn.
pub const STEP: Duration = Duration::from_micros(16_667);

type Shared = Rc<RefCell<App>>;
/// What eframe holds; `Awake` holds the same app.
struct Shell(Shared);
impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, f: &mut eframe::Frame) { self.0.borrow_mut().ui(ui, f); }
    fn on_exit(&mut self) { self.0.borrow_mut().on_exit(); }
}
/// When the engine should next advance without a drawn frame: later than any normal frame would come, then steadily.
pub fn next_step(last_drawn: Instant, last_step: Instant, usual: Duration) -> Instant {
    if last_step > last_drawn { last_step + STEP } else { last_drawn + (usual * 2).clamp(Duration::from_millis(30), Duration::from_millis(100)) }
}

/// Both parts are let go in `exiting`. After that the connection to the desktop is closed, and freeing a window crashes.
struct Awake<'a> { inner: Option<eframe::EframeWinitApplication<'a>>, app: Rc<OnceCell<Shared>> }
impl ApplicationHandler<eframe::UserEvent> for Awake<'_> {
    fn resumed(&mut self, l: &ActiveEventLoop) { if let Some(i) = &mut self.inner { i.resumed(l); } }
    fn window_event(&mut self, l: &ActiveEventLoop, w: WindowId, e: WindowEvent) { if let Some(i) = &mut self.inner { i.window_event(l, w, e); } }
    fn new_events(&mut self, l: &ActiveEventLoop, c: StartCause) { if let Some(i) = &mut self.inner { i.new_events(l, c); } }
    fn user_event(&mut self, l: &ActiveEventLoop, e: eframe::UserEvent) { if let Some(i) = &mut self.inner { i.user_event(l, e); } }
    fn device_event(&mut self, l: &ActiveEventLoop, d: DeviceId, e: DeviceEvent) { if let Some(i) = &mut self.inner { i.device_event(l, d, e); } }
    fn suspended(&mut self, l: &ActiveEventLoop) { if let Some(i) = &mut self.inner { i.suspended(l); } }
    fn exiting(&mut self, l: &ActiveEventLoop) { if let Some(mut i) = self.inner.take() { i.exiting(l); } self.app = Rc::default(); }
    fn memory_warning(&mut self, l: &ActiveEventLoop) { if let Some(i) = &mut self.inner { i.memory_warning(l); } }
    fn about_to_wait(&mut self, l: &ActiveEventLoop) {
        if let Some(i) = &mut self.inner { i.about_to_wait(l); }
        let Some(Ok(mut a)) = self.app.get().map(|a| a.try_borrow_mut()) else { return };
        if a.next_step() <= Instant::now() { a.step_unseen(); }
        let next = a.next_step();
        match l.control_flow() { ControlFlow::Poll => {} ControlFlow::WaitUntil(t) if t <= next => {} _ => l.set_control_flow(ControlFlow::WaitUntil(next)) }
    }
}

/// Opens the window and runs until it closes.
pub fn run(opt: eframe::NativeOptions, make: impl FnOnce(&eframe::CreationContext<'_>) -> Result<App, Box<dyn std::error::Error + Send + Sync>> + 'static) -> Result<(), String> {
    let events = EventLoop::<eframe::UserEvent>::with_user_event().build().map_err(|e| e.to_string())?;
    let app: Rc<OnceCell<Shared>> = Rc::default(); let slot = app.clone();
    let inner = eframe::create_native("loomen", opt, Box::new(move |cc| { let a = Rc::new(RefCell::new(make(cc)?)); let _ = slot.set(a.clone()); Ok(Box::new(Shell(a))) }), &events);
    events.run_app(&mut Awake { inner: Some(inner), app }).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_only_when_frames_stay_away() {
        let ms = Duration::from_millis; let t = Instant::now();
        assert_eq!(next_step(t, t, ms(6)), t + ms(30)); // a fast screen: well after the next frame was due
        assert_eq!(next_step(t, t, ms(40)), t + ms(80)); // a heavy picture is not mistaken for a hidden window
        assert_eq!(next_step(t, t, ms(400)), t + ms(100));
        assert_eq!(next_step(t, t + ms(30), ms(6)), t + ms(30) + STEP); // hidden: steady steps
    }
}
