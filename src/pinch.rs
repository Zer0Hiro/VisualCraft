//! Touchpad pinch-to-zoom on Linux Wayland.
//!
//! winit only passes pinch gestures on to apps on macOS and iOS, so on Linux a pinch never
//! reaches egui. On Wayland we ask the compositor for pinch gestures ourselves
//! (`zwp_pointer_gestures_v1`) on the app's own connection, from a small thread, and hand the
//! zoom factor to the canvas each frame. Elsewhere `start` returns None and nothing changes.

use std::sync::{Arc, Mutex};

/// Zoom gathered from pinches since the canvas last asked.
#[derive(Clone)]
pub struct Pinch(Arc<Mutex<f32>>);

impl Pinch {
    /// The zoom factor pinched since the last call (1.0 when there was none).
    pub fn take(&self) -> f32 {
        std::mem::replace(&mut *self.0.lock().unwrap(), 1.0)
    }
}

#[cfg(not(target_os = "linux"))]
pub fn start(_cc: &eframe::CreationContext) -> Option<Pinch> {
    None
}

#[cfg(target_os = "linux")]
pub fn start(cc: &eframe::CreationContext) -> Option<Pinch> {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let RawDisplayHandle::Wayland(h) = cc.display_handle().ok()?.as_raw() else { return None };
    // Safety: the display belongs to the window, which lives as long as the app.
    let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(h.display.as_ptr().cast()) };
    let conn = wayland_client::Connection::from_backend(backend);
    let pinch = Pinch(Arc::new(Mutex::new(1.0)));
    let mut state = wl::State { out: pinch.clone(), ctx: cc.egui_ctx.clone(), seat: None, gestures: None, gesture: None, last: 1.0 };
    let mut queue = conn.new_event_queue();
    conn.display().get_registry(&queue.handle(), ());
    std::thread::Builder::new()
        .name("pinch".into())
        .spawn(move || while queue.blocking_dispatch(&mut state).is_ok() {})
        .ok()?;
    Some(pinch)
}

#[cfg(target_os = "linux")]
mod wl {
    use super::Pinch;
    use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
    use wayland_protocols::wp::pointer_gestures::zv1::client::{zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures};

    pub struct State {
        pub out: Pinch,
        pub ctx: eframe::egui::Context,
        pub seat: Option<wl_seat::WlSeat>,
        pub gestures: Option<gestures::ZwpPointerGesturesV1>,
        pub gesture: Option<pinch::ZwpPointerGesturePinchV1>,
        /// The pinch's scale at the previous update (the compositor reports it from the start).
        pub last: f64,
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for State {
        fn event(s: &mut Self, reg: &wl_registry::WlRegistry, ev: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
            if let wl_registry::Event::Global { name, interface, version } = ev {
                match interface.as_str() {
                    "wl_seat" if s.seat.is_none() => s.seat = Some(reg.bind(name, version.min(5), qh, ())),
                    "zwp_pointer_gestures_v1" => s.gestures = Some(reg.bind(name, 1, qh, ())),
                    _ => {}
                }
            }
        }
    }

    impl Dispatch<wl_seat::WlSeat, ()> for State {
        fn event(s: &mut Self, seat: &wl_seat::WlSeat, ev: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
            // Ask for pinches once the seat says it has a pointer (asking earlier is an error).
            if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = ev {
                if c.contains(wl_seat::Capability::Pointer) && s.gesture.is_none() {
                    if let Some(g) = &s.gestures {
                        let pointer = seat.get_pointer(qh, ());
                        s.gesture = Some(g.get_pinch_gesture(&pointer, qh, ()));
                    }
                }
            }
        }
    }

    impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for State {
        fn event(s: &mut Self, _: &pinch::ZwpPointerGesturePinchV1, ev: pinch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            match ev {
                pinch::Event::Begin { .. } => s.last = 1.0,
                pinch::Event::Update { scale, .. } if scale > 0.0 => {
                    *s.out.0.lock().unwrap() *= (scale / s.last) as f32;
                    s.last = scale;
                    s.ctx.request_repaint();
                }
                _ => {}
            }
        }
    }

    impl Dispatch<wl_pointer::WlPointer, ()> for State {
        fn event(_: &mut Self, _: &wl_pointer::WlPointer, _: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<gestures::ZwpPointerGesturesV1, ()> for State {
        fn event(_: &mut Self, _: &gestures::ZwpPointerGesturesV1, _: gestures::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }
}
