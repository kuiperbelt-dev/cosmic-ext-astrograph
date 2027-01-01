//! The compositor's side: screens, windows, and the capture sessions' events.

use std::collections::{BTreeMap, VecDeque};

use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_output::{self, WlOutput},
    wl_pointer::WlPointer,
    wl_registry::{self, WlRegistry},
    wl_seat::WlSeat,
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::{
        ext_foreign_toplevel_handle_v1::{self as toplevel, ExtForeignToplevelHandleV1},
        ext_foreign_toplevel_list_v1::{self as toplevels, ExtForeignToplevelListV1},
    },
    image_capture_source::v1::client::{
        ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_cursor_session_v1::{
            self as cursor, ExtImageCopyCaptureCursorSessionV1,
        },
        ext_image_copy_capture_frame_v1::{self as frame, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
        ext_image_copy_capture_session_v1::{self as session, ExtImageCopyCaptureSessionV1},
    },
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
};

/// Two sessions take turns, because one can miss every second picture.
pub const SESSIONS: usize = 2;

/// What the compositor accepts as a capture buffer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Constraints {
    pub size: (u32, u32),
    pub shm: Vec<wl_shm::Format>,
    /// Modifiers by DRM format.
    pub dmabuf: BTreeMap<u32, Vec<u64>>,
    /// The graphics card's device number.
    pub device: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
    Waiting,
    Ready,
    /// The buffer no longer has the right size.
    WrongSize,
    Failed,
}

/// One capture's answer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub answer: Answer,
    /// Something changed since this session's last picture.
    pub changed: bool,
    pub turn: u32,
    /// When it was shown, in nanoseconds of the monotonic clock.
    pub shown: u64,
}

#[derive(Default)]
pub struct State {
    pub outputs: Vec<(u32, WlOutput, String)>,
    pub windows: Vec<(ExtForeignToplevelHandleV1, String)>,
    pub screen_sources: Option<ExtOutputImageCaptureSourceManagerV1>,
    pub window_sources: Option<ExtForeignToplevelImageCaptureSourceManagerV1>,
    pub copy: Option<ExtImageCopyCaptureManagerV1>,
    pub dmabuf: Option<ZwpLinuxDmabufV1>,
    pub shm: Option<WlShm>,
    list: Option<ExtForeignToplevelListV1>,
    /// The first session's, complete at every `done`.
    pub constraints: Option<Constraints>,
    coming: Constraints,
    pub frames: [Frame; SESSIONS],
    pub seat: Option<WlSeat>,
    /// Where the pointer's tip was last, in pixels of the buffer, and since when. `None` is outside the picture. Told
    /// only with a ring.
    pointer: VecDeque<(u64, Option<(i32, i32)>)>,
    /// The compositor ended the capture: the window closed or the screen is gone.
    pub stopped: bool,
}

/// How long the pointer's places are kept: longer than a picture takes from the compositor to here.
const KEPT: u64 = 500_000_000;

impl State {
    /// The next `done` of a new first session sets them again.
    pub fn forget_constraints(&mut self) {
        self.constraints = None;
        self.coming = Constraints::default();
    }

    fn pointer_now(&mut self, place: Option<(i32, i32)>) {
        let now = crate::monotonic();
        self.pointer.push_back((now, place));
        while self.pointer.len() > 1 && self.pointer[1].0 + KEPT < now {
            self.pointer.pop_front();
        }
    }

    /// Where the pointer was at a moment of the monotonic clock.
    pub fn pointer_at(&self, at: u64) -> Option<(i32, i32)> {
        self.pointer.iter().rev().find(|(since, _)| *since <= at)?.1
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut State,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<State>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                "wl_output" => {
                    let output = registry.bind(name, version.min(4), qh, name);
                    state.outputs.push((name, output, String::new()));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind(name, 1, qh, ()))
                }
                "wl_shm" => state.shm = Some(registry.bind(name, 1, qh, ())),
                "zwp_linux_dmabuf_v1" if version >= 3 => {
                    state.dmabuf = Some(registry.bind(name, 3, qh, ()))
                }
                "ext_output_image_capture_source_manager_v1" => {
                    state.screen_sources = Some(registry.bind(name, 1, qh, ()))
                }
                "ext_foreign_toplevel_image_capture_source_manager_v1" => {
                    state.window_sources = Some(registry.bind(name, 1, qh, ()))
                }
                "ext_image_copy_capture_manager_v1" => {
                    state.copy = Some(registry.bind(name, 1, qh, ()))
                }
                "ext_foreign_toplevel_list_v1" => state.list = Some(registry.bind(name, 1, qh, ())),
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => state.outputs.retain(|o| o.0 != name),
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for State {
    fn event(
        state: &mut State,
        _: &WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(output) = state.outputs.iter_mut().find(|o| o.0 == *global)
        {
            output.2 = name;
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ExtForeignToplevelListV1,
        event: toplevels::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let toplevels::Event::Toplevel { toplevel } = event {
            state.windows.push((toplevel, String::new()));
        }
    }

    event_created_child!(State, ExtForeignToplevelListV1, [
        toplevels::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut State,
        handle: &ExtForeignToplevelHandleV1,
        event: toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            toplevel::Event::Identifier { identifier } => {
                if let Some(window) = state.windows.iter_mut().find(|w| w.0 == *handle) {
                    window.1 = identifier;
                }
            }
            toplevel::Event::Closed => state.windows.retain(|w| w.0 != *handle),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, usize> for State {
    fn event(
        state: &mut State,
        _: &ExtImageCopyCaptureSessionV1,
        event: session::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let session::Event::Stopped = event {
            state.stopped = true;
        }
        if *index != 0 {
            return;
        }
        let coming = &mut state.coming;
        match event {
            session::Event::BufferSize { width, height } => coming.size = (width, height),
            session::Event::ShmFormat {
                format: WEnum::Value(format),
            } => coming.shm.push(format),
            session::Event::DmabufDevice { device } => {
                coming.device = device
                    .get(..8)
                    .and_then(|d| d.try_into().ok())
                    .map(u64::from_ne_bytes)
            }
            session::Event::DmabufFormat { format, modifiers } => {
                let modifiers = modifiers
                    .chunks_exact(8)
                    .map(|m| u64::from_ne_bytes(m.try_into().expect("eight bytes")))
                    .collect();
                coming.dmabuf.insert(format, modifiers);
            }
            session::Event::Done => state.constraints = Some(std::mem::take(coming)),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, usize> for State {
    fn event(
        state: &mut State,
        _: &ExtImageCopyCaptureFrameV1,
        event: frame::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let now = &mut state.frames[*index];
        match event {
            frame::Event::Transform { transform } => now.turn = transform.into(),
            frame::Event::Damage { .. } => now.changed = true,
            frame::Event::PresentationTime {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
            } => {
                let seconds = u64::from(tv_sec_hi) << 32 | u64::from(tv_sec_lo);
                now.shown = seconds
                    .saturating_mul(1_000_000_000)
                    .saturating_add(tv_nsec.into());
            }
            frame::Event::Ready => now.answer = Answer::Ready,
            frame::Event::Failed { reason } => {
                now.answer = match reason {
                    WEnum::Value(frame::FailureReason::BufferConstraints) => Answer::WrongSize,
                    WEnum::Value(frame::FailureReason::Stopped) => {
                        state.stopped = true;
                        Answer::Failed
                    }
                    _ => Answer::Failed,
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ExtImageCopyCaptureCursorSessionV1,
        event: cursor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            cursor::Event::Position { x, y } => state.pointer_now(Some((x, y))),
            cursor::Event::Leave => state.pointer_now(None),
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlPointer);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore ZwpLinuxDmabufV1);
delegate_noop!(State: ignore ZwpLinuxBufferParamsV1);
delegate_noop!(State: ignore ExtImageCaptureSourceV1);
delegate_noop!(State: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ExtForeignToplevelImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ExtImageCopyCaptureManagerV1);
