//! Touchpad pinch-to-zoom on Linux Wayland.
//!
//! winit only passes pinch gestures on to apps on macOS and iOS, so on Linux a pinch never
//! reaches egui. On Wayland we ask the compositor for pinch gestures ourselves
//! (`zwp_pointer_gestures_v1`) on the app's own connection, from a small thread, and hand the
//! zoom factor to the canvas each frame. Elsewhere `start` returns None and nothing changes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Zoom gathered from pinches since the canvas last asked. Dropping it stops the listener and
/// waits for it, so it never reads the connection after the window has closed it.
pub struct Pinch {
    scale: Arc<Mutex<f32>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Pinch {
    /// The zoom factor pinched since the last call (1.0 when there was none).
    pub fn take(&self) -> f32 {
        std::mem::replace(&mut *self.scale.lock().unwrap(), 1.0)
    }
}

impl Drop for Pinch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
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
    let scale = Arc::new(Mutex::new(1.0));
    let stop = Arc::new(AtomicBool::new(false));
    let mut state = wl::State { out: scale.clone(), ctx: cc.egui_ctx.clone(), seat: None, gestures: None, gesture: None, last: 1.0 };
    let mut queue = conn.new_event_queue();
    conn.display().get_registry(&queue.handle(), ());
    let quit = stop.clone();
    // Wait for events a little at a time (not forever) so the thread notices when to stop.
    let thread = std::thread::Builder::new()
        .name("pinch".into())
        .spawn(move || {
            use rustix::event::{poll, PollFd, PollFlags, Timespec};
            let wait = Timespec { tv_sec: 0, tv_nsec: 50_000_000 };
            while !quit.load(Ordering::Relaxed) {
                if queue.dispatch_pending(&mut state).is_err() || queue.flush().is_err() {
                    return;
                }
                let Some(guard) = queue.prepare_read() else { continue };
                let ready = {
                    let fd = guard.connection_fd();
                    poll(&mut [PollFd::new(&fd, PollFlags::IN)], Some(&wait)).unwrap_or(0) > 0
                };
                if ready && guard.read().is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some(Pinch { scale, stop, thread: Some(thread) })
}

#[cfg(target_os = "linux")]
mod wl {
    use std::sync::{Arc, Mutex};
    use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
    use wayland_protocols::wp::pointer_gestures::zv1::client::{zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures};

    pub struct State {
        pub out: Arc<Mutex<f32>>,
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
                    *s.out.lock().unwrap() *= (scale / s.last) as f32;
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
