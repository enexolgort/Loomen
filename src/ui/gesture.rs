//! Trackpad pinch on Wayland. winit does not forward it there, so we listen on the same connection.
#[cfg(target_os = "linux")]
mod imp {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, globals::{GlobalListContents, registry_queue_init}, protocol::{wl_pointer, wl_registry, wl_seat}};
    use wayland_protocols::wp::pointer_gestures::zv1::client::{zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures};
    #[derive(Default)] struct St { zoom: f32, last: f64, g: Option<gestures::ZwpPointerGesturesV1>, pinch: Option<pinch::ZwpPointerGesturePinchV1> }
    pub struct Pinch { q: EventQueue<St>, st: St, _c: Connection }
    impl Pinch {
        /// None when not on Wayland or when the compositor has no gesture support.
        pub fn new(h: &impl HasDisplayHandle) -> Option<Pinch> {
            let RawDisplayHandle::Wayland(d) = h.display_handle().ok()?.as_raw() else { return None };
            // SAFETY: the display belongs to the window system and outlives the app that owns this value.
            let c = Connection::from_backend(unsafe { wayland_backend::client::Backend::from_foreign_display(d.display.as_ptr().cast()) });
            let (gl, mut q) = registry_queue_init::<St>(&c).ok()?; let qh = q.handle();
            let mut st = St { zoom: 1.0, last: 1.0, g: Some(gl.bind(&qh, 1..=3, ()).ok()?), pinch: None };
            let _seat: wl_seat::WlSeat = gl.bind(&qh, 1..=5, ()).ok()?; q.roundtrip(&mut st).ok()?;
            Some(Pinch { q, st, _c: c })
        }
        /// Zoom factor gathered since the last call.
        pub fn take(&mut self) -> f32 { let _ = self.q.dispatch_pending(&mut self.st); let _ = self.q.flush(); std::mem::replace(&mut self.st.zoom, 1.0) }
    }
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St { fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {} }
    impl Dispatch<wl_seat::WlSeat, ()> for St { fn event(s: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e && c.contains(wl_seat::Capability::Pointer) && s.pinch.is_none() && let Some(g) = &s.g { let p = seat.get_pointer(qh, ()); s.pinch = Some(g.get_pinch_gesture(&p, qh, ())); } } }
    impl Dispatch<wl_pointer::WlPointer, ()> for St { fn event(_: &mut Self, _: &wl_pointer::WlPointer, _: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {} }
    impl Dispatch<gestures::ZwpPointerGesturesV1, ()> for St { fn event(_: &mut Self, _: &gestures::ZwpPointerGesturesV1, _: gestures::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {} }
    impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for St { fn event(s: &mut Self, _: &pinch::ZwpPointerGesturePinchV1, e: pinch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e { pinch::Event::Begin { .. } => s.last = 1.0, pinch::Event::Update { scale, .. } => { if scale > 0.0 { s.zoom *= (scale / s.last) as f32; s.last = scale; } } _ => {} } } }
}
#[cfg(not(target_os = "linux"))]
mod imp { pub struct Pinch; impl Pinch { pub fn new<T>(_: &T) -> Option<Pinch> { None } pub fn take(&mut self) -> f32 { 1.0 } } }
pub use imp::Pinch;
