//! The countdown of a timed capture: a small round number with "Cancel" under it in the middle of the live screen.
//! A click on it cancels. Its surface never takes the keyboard, and is removed before the capture, so it is never
//! in the picture.

use super::Error;
use super::buffers::Ring;
use super::canvas::{Canvas, FRect};
use super::state::State;
use super::text::Text;
use super::theme::{PANEL_ALPHA, Theme};
use std::time::Duration;
use wayland_client::protocol::{wl_shm::WlShm, wl_surface::WlSurface};
use wayland_client::{Proxy, QueueHandle};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer,
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

/// Width and height of the number's disc, in logical pixels.
pub const SIDE: i32 = 160;

/// The numbers a countdown shows and when they change. Time is passed in, so tests need no clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Countdown {
    total: u32,
}

impl Countdown {
    pub fn new(seconds: u32) -> Countdown {
        Countdown { total: seconds }
    }

    /// The number to show once `elapsed` has passed, `None` when the countdown is over. `5` shows for the first
    /// second, `1` for the last.
    pub fn shown(&self, elapsed: Duration) -> Option<u32> {
        let whole = elapsed.as_secs();
        (whole < u64::from(self.total)).then(|| self.total - whole as u32)
    }

    /// How long from `elapsed` until the number changes or the countdown ends.
    pub fn until_change(&self, elapsed: Duration) -> Duration {
        let next = Duration::from_secs(elapsed.as_secs() + 1)
            .min(Duration::from_secs(u64::from(self.total)));
        next.saturating_sub(elapsed)
    }
}

pub struct Surface {
    pub id: usize,
    surface: WlSurface,
    layer: ZwlrLayerSurfaceV1,
    viewport: WpViewport,
    ring: Ring,
    scale: f64,
    shown: Option<u32>,
}

impl Surface {
    /// A layer surface on `output_index`, without a buffer yet.
    pub fn open(
        state: &mut State,
        qh: &QueueHandle<State>,
        shm: &WlShm,
        id: usize,
        output_index: usize,
        scale: f64,
    ) -> Result<Surface, Error> {
        let compositor = state
            .compositor
            .as_ref()
            .ok_or(Error::MissingProtocol("wl_compositor"))?;
        let shell = state
            .layer_shell
            .as_ref()
            .ok_or(Error::MissingProtocol("zwlr_layer_shell_v1"))?;
        let viewporter = state
            .viewporter
            .as_ref()
            .ok_or(Error::MissingProtocol("wp_viewporter"))?;
        let surface = compositor.create_surface(qh, ());
        let layer = shell.get_layer_surface(
            &surface,
            Some(&state.outputs[output_index].wl),
            Layer::Overlay,
            "astrograph-countdown".into(),
            qh,
            id,
        );
        layer.set_size(SIDE as u32, SIDE as u32);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let viewport = viewporter.get_viewport(&surface, qh, ());
        surface.commit();
        state.layers.insert(id, Default::default());
        let real = (f64::from(SIDE) * scale).round() as usize;
        let ring = Ring::new(shm, qh, real * real * 4, 2)?;
        Ok(Surface {
            id,
            surface,
            layer,
            viewport,
            ring,
            scale,
            shown: None,
        })
    }

    /// The surface, to tell which one the pointer is on.
    pub fn surface_id(&self) -> wayland_client::backend::ObjectId {
        self.surface.id()
    }

    /// Puts the disc's top left corner at (`x`, `y`) of its screen, instead of the middle of the screen. Takes
    /// effect with the next picture.
    pub fn move_to(&self, x: i32, y: i32) {
        self.layer.set_anchor(Anchor::Top | Anchor::Left);
        self.layer.set_margin(y, 0, 0, x);
    }

    /// Draws `number` if it is not already the one on show. True if something was committed.
    pub fn show(
        &mut self,
        qh: &QueueHandle<State>,
        number: u32,
        theme: &Theme,
        text: &Text,
    ) -> bool {
        if self.shown == Some(number) {
            return false;
        }
        let real = (f64::from(SIDE) * self.scale).round() as i32;
        let Some(slot) = self.ring.acquire(qh, real, real) else {
            return false;
        };
        let mut canvas = Canvas::new(
            self.ring.pixels(slot, real, real),
            real as usize,
            real as usize,
        );
        canvas.clear();
        let disc = FRect::new(0.0, 0.0, real as f32, real as f32);
        let [pr, pg, pb] = theme.panel;
        canvas.fill_rrect(disc, real as f32, [pr, pg, pb, PANEL_ALPHA]);
        let line = (3.0 * self.scale) as f32;
        canvas.stroke_rrect(
            disc,
            real as f32,
            line,
            [theme.accent[0], theme.accent[1], theme.accent[2], 255],
        );
        let label = number.to_string();
        let px = 72.0 * self.scale as f32;
        let (asc, desc) = text.vertical(px);
        let x = (real as f32 - text.advance(&label, px)) / 2.0;
        let [tr, tg, tb] = theme.text;
        text.paint(
            &mut canvas,
            x,
            (real as f32 + asc + desc) / 2.0 - 10.0 * self.scale as f32,
            &label,
            px,
            [tr, tg, tb, 255],
        );
        let small = 18.0 * self.scale as f32;
        let cancel = fl!("cancel");
        let x = (real as f32 - text.advance(&cancel, small)) / 2.0;
        text.paint(
            &mut canvas,
            x,
            real as f32 - 28.0 * self.scale as f32,
            &cancel,
            small,
            [tr, tg, tb, 255],
        );
        let buffer = self.ring.take_buffer(slot).clone();
        self.viewport.set_destination(SIDE, SIDE);
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage_buffer(0, 0, real, real);
        self.surface.commit();
        self.shown = Some(number);
        true
    }

    pub fn destroy(self, state: &mut State) {
        state.layers.remove(&self.id);
        self.viewport.destroy();
        self.layer.destroy();
        self.surface.destroy();
        self.ring.destroy();
        let _ = self.surface.id();
    }
}
