//! What the signs' thread has on the screens: the countdown, the border and the pill.

use std::os::fd::RawFd;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use wayland_client::backend::ObjectId;
use wayland_client::protocol::{wl_buffer::WlBuffer, wl_shm::WlShm, wl_surface::WlSurface};
use wayland_client::{Connection, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer,
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use super::paint::{self, Button, Face, Layout};
use super::place;
use super::{Area, Ask, Stage};
use crate::geometry::Point;
use crate::overlay::buffers::{Ring, pixel_buffer};
use crate::overlay::canvas::Canvas;
use crate::overlay::countdown;
use crate::overlay::events;
use crate::overlay::state::{Input, State};
use crate::overlay::text::Text;
use crate::overlay::theme::{Rgb, Theme};

/// How long before the recording starts the countdown's number leaves the screen.
const COUNTDOWN_LEAD: Duration = Duration::from_millis(150);
/// How many times the surfaces are put up again after the compositor closed them or the screens changed.
const MAX_REBUILDS: u32 = 5;
/// A sleep with nothing to wake for.
const IDLE: Duration = Duration::from_secs(3600);
/// When to try again after the compositor held every buffer.
const RETRY: Duration = Duration::from_millis(16);

struct Screen {
    /// Its place in the compositor's list of outputs.
    index: usize,
    name: String,
    logical: (i32, i32),
    scale: f64,
}

/// A layer surface of ours, placed by its top left corner.
struct Sheet {
    id: usize,
    surface: WlSurface,
    layer: ZwlrLayerSurfaceV1,
    viewport: WpViewport,
}

impl Sheet {
    fn destroy(self, state: &mut State) {
        state.layers.remove(&self.id);
        state.surfaces.retain(|s| *s != self.surface.id());
        self.viewport.destroy();
        self.layer.destroy();
        self.surface.destroy();
    }
}

struct Line {
    sheet: Sheet,
    size: (i32, i32),
    color: Option<Rgb>,
    buffer: Option<WlBuffer>,
}

struct Pill {
    sheet: Sheet,
    screen: usize,
    at: (i32, i32),
    layout: Layout,
    ring: Ring,
    ring_bytes: usize,
    drawn: Option<(Face, Option<Button>)>,
    hover: Option<Button>,
    pressed: Option<Button>,
    drag: Option<Drag>,
}

/// A pill being dragged. The surface that was pressed stays where it is, shown empty, because the compositor tells
/// the pointer relative to it. A second surface, which the pointer passes through, carries the picture and
/// follows.
struct Drag {
    /// Where on the pill it was taken hold of.
    grab: Point,
    to: (i32, i32),
    ghost: Option<Sheet>,
    /// The empty picture of the surface that stays.
    blank: Option<WlBuffer>,
}

impl Drag {
    fn destroy(self, state: &mut State) {
        if let Some(ghost) = self.ghost {
            ghost.destroy(state);
        }
        if let Some(blank) = self.blank {
            blank.destroy();
        }
    }
}

pub(super) struct Board {
    conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    shm: WlShm,
    theme: Theme,
    text: Text,
    area: Area,
    asks: Sender<Ask>,
    stage: Stage,
    screens: Vec<Screen>,
    countdown: Option<countdown::Surface>,
    lines: Vec<Line>,
    pill: Option<Pill>,
    /// Where the person dragged the pill to.
    moved: Option<(usize, (i32, i32))>,
    focus: Option<ObjectId>,
    pointer: Point,
    serial: u32,
    next_id: usize,
    rebuilds: u32,
}

impl Board {
    pub fn open(config_home: &Path, area: &Area, asks: Sender<Ask>) -> Result<Board, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        conn.display().get_registry(&qh, ());
        let mut state = State {
            use_cursor_shape: true,
            ..State::default()
        };
        for _ in 0..3 {
            queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        }
        for (present, name) in [
            (state.compositor.is_some(), "wl_compositor"),
            (state.shm.is_some(), "wl_shm"),
            (state.viewporter.is_some(), "wp_viewporter"),
            (state.layer_shell.is_some(), "zwlr_layer_shell_v1"),
        ] {
            if !present {
                return Err(format!("the compositor does not offer {name}"));
            }
        }
        let shm = state.shm.clone().ok_or("no shared memory")?;
        let theme = Theme::load(config_home);
        let text = Text::load(theme.font_pattern().as_deref())?;
        let mut board = Board {
            conn,
            queue,
            qh,
            state,
            shm,
            theme,
            text,
            area: area.clone(),
            asks,
            stage: Stage::Saving,
            screens: Vec::new(),
            countdown: None,
            lines: Vec::new(),
            pill: None,
            moved: None,
            focus: None,
            pointer: Point::default(),
            serial: 0,
            next_id: 0,
            rebuilds: 0,
        };
        board.measure()?;
        Ok(board)
    }

    fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    fn roundtrip(&mut self) -> Result<(), String> {
        self.queue
            .roundtrip(&mut self.state)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// A layer surface over everything on a screen, that never takes the keyboard. Nothing shows until a picture
    /// is attached to it.
    fn sheet(&mut self, screen: Option<usize>, what: &str) -> Option<Sheet> {
        let id = self.id();
        let compositor = self.state.compositor.as_ref()?;
        let shell = self.state.layer_shell.as_ref()?;
        let viewporter = self.state.viewporter.as_ref()?;
        let output = screen.and_then(|i| self.state.outputs.get(i));
        let surface = compositor.create_surface(&self.qh, ());
        let layer = shell.get_layer_surface(
            &surface,
            output.map(|o| &o.wl),
            Layer::Overlay,
            what.into(),
            &self.qh,
            id,
        );
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let viewport = viewporter.get_viewport(&surface, &self.qh, ());
        self.state.layers.insert(id, Default::default());
        Some(Sheet {
            id,
            surface,
            layer,
            viewport,
        })
    }

    fn configured(&self, id: usize) -> bool {
        self.state.layers.get(&id).is_some_and(|l| l.size.is_some())
    }

    /// Learns each screen's logical size, as the size the compositor gives a surface stretched over it, and its
    /// scale.
    fn measure(&mut self) -> Result<(), String> {
        self.state.outputs_changed = false;
        let mut probes = Vec::new();
        for index in 0..self.state.outputs.len() {
            let Some(probe) = self.sheet(Some(index), "astrograph-record-measure") else {
                continue;
            };
            probe
                .layer
                .set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
            probe.surface.commit();
            probes.push((index, probe));
        }
        self.roundtrip()?;
        self.screens.clear();
        for (index, probe) in probes {
            let size = self.state.layers.get(&probe.id).and_then(|l| l.size);
            probe.destroy(&mut self.state);
            let (Some(logical), Some(output)) = (size, self.state.outputs.get(index)) else {
                continue;
            };
            // The long side of the mode is the long side of the screen, however it is turned.
            let scale = output.mode.map_or(1.0, |(w, h)| {
                f64::from(w.max(h)) / f64::from(logical.0.max(logical.1).max(1))
            });
            self.screens.push(Screen {
                index,
                name: output.name.clone().unwrap_or_default(),
                logical,
                // Fractional scales come in steps of 1/120.
                scale: (scale * 120.0).round() / 120.0,
            });
        }
        Ok(())
    }

    /// The recorded screen, as an index into `screens`.
    fn home(&self) -> Option<usize> {
        self.screens.iter().position(|s| s.name == self.area.screen)
    }

    fn hole(&self) -> Option<crate::overlay::IRect> {
        let home = self.home()?;
        let region = self.area.region?;
        Some(place::hole(&region, self.screens[home].scale))
    }

    /// Where the pill belongs, if anywhere, for a pill of `size`.
    fn pill_place(&self, size: (i32, i32)) -> Option<(usize, (i32, i32))> {
        // Without the recorded screen it is not known what is in the picture.
        let home = self.home()?;
        let sizes: Vec<(i32, i32)> = self.screens.iter().map(|s| s.logical).collect();
        let default = place::pill(&sizes, home, self.hole(), self.area.window, size);
        match (self.moved, default) {
            (Some((screen, at)), Some((to, ..))) if screen == to => {
                let hole = self.hole().filter(|_| screen == home);
                Some((screen, place::dragged(at, at, size, sizes[screen], hole)))
            }
            _ => default.map(|(screen, x, y)| (screen, (x, y))),
        }
    }

    pub fn has_pill(&self) -> bool {
        let size = Layout::new("0:00", &self.theme, &self.text).size;
        self.pill_place(size).is_some()
    }

    fn remove_all(&mut self) {
        self.remove_countdown();
        for line in std::mem::take(&mut self.lines) {
            line.sheet.destroy(&mut self.state);
            if let Some(buffer) = line.buffer {
                buffer.destroy();
            }
        }
        self.remove_pill();
        self.focus = None;
    }

    fn remove_countdown(&mut self) -> bool {
        let Some(c) = self.countdown.take() else {
            return false;
        };
        let id = c.surface_id();
        self.state.surfaces.retain(|s| *s != id);
        c.destroy(&mut self.state);
        true
    }

    fn remove_pill(&mut self) {
        if let Some(mut pill) = self.pill.take() {
            if let Some(drag) = pill.drag.take() {
                drag.destroy(&mut self.state);
            }
            pill.sheet.destroy(&mut self.state);
            pill.ring.destroy();
        }
    }

    /// Takes everything off the screen and returns once the compositor has done so.
    pub fn take_down(mut self) {
        self.remove_all();
        let _ = self.roundtrip();
    }

    /// Brings the screen in line with `stage` and with what the person did. Returns how long nothing will change.
    pub fn update(&mut self, stage: Stage) -> Duration {
        self.stage = stage;
        self.handle_input();
        let closed = self.state.layers.values().any(|l| l.closed);
        if (closed || self.state.outputs_changed) && self.rebuilds < MAX_REBUILDS {
            self.rebuilds += 1;
            self.remove_all();
            if let Err(e) = self.measure() {
                cosmic_ext_log::warning!("signs-failed", "The screens could not be measured: {e}");
            }
        }
        let mut wait = IDLE;
        self.update_countdown(&mut wait);
        self.update_border(&mut wait);
        self.update_pill(&mut wait);
        let _ = self.conn.flush();
        wait
    }

    pub fn turn(&mut self, timeout: Duration, bell: RawFd) -> Result<(), String> {
        events::pass(&mut self.queue, &mut self.state, bell, timeout).map_err(|e| e.to_string())
    }

    fn update_countdown(&mut self, wait: &mut Duration) {
        let left = match self.stage {
            Stage::Counting { until } => until.saturating_duration_since(Instant::now()),
            _ => Duration::ZERO,
        };
        let Some(home) = self.home().filter(|_| left > COUNTDOWN_LEAD) else {
            if self.remove_countdown() {
                let _ = self.roundtrip();
            }
            return;
        };
        if self.countdown.is_none() {
            let (index, scale, (sw, sh)) = {
                let s = &self.screens[home];
                (s.index, s.scale, s.logical)
            };
            let id = self.id();
            let opened =
                countdown::Surface::open(&mut self.state, &self.qh, &self.shm, id, index, scale);
            let surface = match opened {
                Ok(surface) => surface,
                Err(e) => {
                    cosmic_ext_log::warning!("signs-failed", "No countdown on the screen: {e}");
                    return;
                }
            };
            let (cx, cy) = self
                .area
                .region
                .map_or((f64::from(sw) / 2.0, f64::from(sh) / 2.0), |r| {
                    (r.x + r.w / 2.0, r.y + r.h / 2.0)
                });
            let corner = |center: f64, side: i32| {
                (center.round() as i32 - countdown::SIDE / 2)
                    .clamp(0, (side - countdown::SIDE).max(0))
            };
            surface.move_to(corner(cx, sw), corner(cy, sh));
            self.state.surfaces.push(surface.surface_id());
            self.countdown = Some(surface);
        }
        let seconds = left.as_secs_f64().ceil() as u32;
        let until_change = left - Duration::from_secs(u64::from(seconds - 1));
        *wait = (*wait).min(until_change.min(left - COUNTDOWN_LEAD));
        if let Some(c) = &mut self.countdown
            && self
                .state
                .layers
                .get(&c.id)
                .is_some_and(|l| l.size.is_some())
        {
            c.show(&self.qh, seconds, &self.theme, &self.text);
        }
    }

    fn update_border(&mut self, wait: &mut Duration) {
        let (Some(home), Some(hole)) = (self.home(), self.hole()) else {
            return;
        };
        if self.lines.is_empty() {
            let (index, logical) = (self.screens[home].index, self.screens[home].logical);
            for strip in place::strips(hole, logical).into_iter().flatten() {
                let Some(sheet) = self.sheet(Some(index), "astrograph-record-border") else {
                    return;
                };
                sheet.layer.set_anchor(Anchor::Top | Anchor::Left);
                sheet.layer.set_size(strip.w as u32, strip.h as u32);
                sheet.layer.set_margin(strip.y, 0, 0, strip.x);
                self.let_pointer_through(&sheet.surface);
                sheet.surface.commit();
                self.lines.push(Line {
                    sheet,
                    size: (strip.w, strip.h),
                    color: None,
                    buffer: None,
                });
            }
        }
        let color = match self.stage {
            Stage::Paused { .. } => paint::gray(&self.theme),
            _ => self.theme.destructive,
        };
        for i in 0..self.lines.len() {
            let line = &self.lines[i];
            if line.color == Some(color) || !self.configured(line.sheet.id) {
                continue;
            }
            let [r, g, b] = color;
            let Ok(buffer) = pixel_buffer(&self.shm, &self.qh, [b, g, r, 255]) else {
                *wait = (*wait).min(RETRY);
                continue;
            };
            let line = &mut self.lines[i];
            line.sheet
                .viewport
                .set_destination(line.size.0, line.size.1);
            line.sheet.surface.attach(Some(&buffer), 0, 0);
            line.sheet.surface.damage_buffer(0, 0, 1, 1);
            line.sheet.surface.commit();
            if let Some(old) = line.buffer.replace(buffer) {
                old.destroy();
            }
            line.color = Some(color);
        }
    }

    /// No pointer input: what is under the surface gets the clicks.
    fn let_pointer_through(&self, surface: &WlSurface) {
        if let Some(compositor) = &self.state.compositor {
            let nothing = compositor.create_region(&self.qh, ());
            surface.set_input_region(Some(&nothing));
            nothing.destroy();
        }
    }

    /// The recorded length now, and how long until its seconds change.
    fn face(&self) -> Option<(Face, Duration)> {
        let (length, paused) = match self.stage {
            Stage::Counting { .. } => return None,
            Stage::Saving => return Some((Face::Saving, IDLE)),
            Stage::Running { since, before } => (before + since.elapsed(), false),
            Stage::Paused { length } => (length, true),
        };
        let next = if paused {
            IDLE
        } else {
            Duration::from_secs(1) - Duration::from_nanos(u64::from(length.subsec_nanos()))
        };
        let time = crate::words::clock(length);
        Some((Face::Time { time, paused }, next))
    }

    fn update_pill(&mut self, wait: &mut Duration) {
        let Some((face, next)) = self.face() else {
            self.remove_pill();
            return;
        };
        let layout = match &face {
            Face::Time { time, .. } => Layout::new(time, &self.theme, &self.text),
            // It stays as it is while the file is finished.
            Face::Saving => self.pill.as_ref().map_or_else(
                || Layout::new("0:00", &self.theme, &self.text),
                |p| p.layout.clone(),
            ),
        };
        if self.pill.as_ref().is_some_and(|p| p.layout != layout) {
            self.remove_pill();
        }
        if self.pill.is_none() {
            let Some((screen, at)) = self.pill_place(layout.size) else {
                return;
            };
            self.pill = self.new_pill(screen, at, layout);
        }
        let Some(pill) = &self.pill else { return };
        if !self.configured(pill.sheet.id) {
            return;
        }
        // While the pill is dragged the picture goes to the surface that follows the pointer.
        let ghost = pill.drag.as_ref().and_then(|d| d.ghost.as_ref());
        if ghost.is_some_and(|g| !self.configured(g.id)) {
            return;
        }
        *wait = (*wait).min(next);
        let scale = self.screens[pill.screen].scale;
        let Some(pill) = &mut self.pill else { return };
        let picture = (face, pill.hover);
        if pill.drawn.as_ref() == Some(&picture) {
            return;
        }
        let (w, h) = pill.layout.size;
        let real = |v: i32| (f64::from(v) * scale).round() as i32;
        let (rw, rh) = (real(w), real(h));
        debug_assert!((rw * rh * 4) as usize <= pill.ring_bytes);
        let Some(slot) = pill.ring.acquire(&self.qh, rw, rh) else {
            *wait = (*wait).min(RETRY);
            return;
        };
        let mut canvas = Canvas::new(pill.ring.pixels(slot, rw, rh), rw as usize, rh as usize);
        paint::draw(
            &mut canvas,
            &pill.layout,
            &picture.0,
            picture.1,
            &self.theme,
            &self.text,
            scale,
        );
        let target = pill
            .drag
            .as_ref()
            .and_then(|d| d.ghost.as_ref())
            .unwrap_or(&pill.sheet);
        target.viewport.set_destination(w, h);
        target
            .surface
            .attach(Some(pill.ring.take_buffer(slot)), 0, 0);
        target.surface.damage_buffer(0, 0, rw, rh);
        target.surface.commit();
        pill.drawn = Some(picture);
        // The surface that stays empties once the other one shows the pill.
        if let Some(drag) = &mut pill.drag
            && drag.ghost.is_some()
            && drag.blank.is_none()
            && let Ok(blank) = pixel_buffer(&self.shm, &self.qh, [0; 4])
        {
            pill.sheet.surface.attach(Some(&blank), 0, 0);
            pill.sheet.surface.damage_buffer(0, 0, 1, 1);
            pill.sheet.surface.commit();
            drag.blank = Some(blank);
        }
    }

    fn new_pill(&mut self, screen: usize, at: (i32, i32), layout: Layout) -> Option<Pill> {
        let (index, scale) = (self.screens[screen].index, self.screens[screen].scale);
        let (w, h) = layout.size;
        let ring_bytes =
            (f64::from(w) * scale).round() as usize * (f64::from(h) * scale).round() as usize * 4;
        let ring = Ring::new(&self.shm, &self.qh, ring_bytes, 3).ok()?;
        let sheet = self.sheet(Some(index), "astrograph-record-pill")?;
        sheet.layer.set_anchor(Anchor::Top | Anchor::Left);
        sheet.layer.set_size(w as u32, h as u32);
        sheet.layer.set_margin(at.1, 0, 0, at.0);
        sheet.surface.commit();
        self.state.surfaces.push(sheet.surface.id());
        Some(Pill {
            sheet,
            screen,
            at,
            layout,
            ring,
            ring_bytes,
            drawn: None,
            hover: None,
            pressed: None,
            drag: None,
        })
    }

    fn on_pill(&self) -> bool {
        self.pill
            .as_ref()
            .is_some_and(|p| self.focus == Some(p.sheet.surface.id()))
    }

    fn point(&mut self, p: Point) {
        self.pointer = p;
        if !self.on_pill() {
            return;
        }
        let Some(pill) = &mut self.pill else { return };
        let hover = pill.layout.button_at(p).filter(|_| pill.drag.is_none());
        if hover != pill.hover {
            pill.hover = hover;
            let shape = if hover.is_some() {
                Shape::Pointer
            } else {
                Shape::Default
            };
            self.state.set_cursor_shape(self.serial, shape);
        }
    }

    fn handle_input(&mut self) {
        let mut drag_to = None;
        for input in std::mem::take(&mut self.state.inbox) {
            match input {
                Input::Enter {
                    surface,
                    x,
                    y,
                    serial,
                } => {
                    self.focus = Some(surface);
                    self.serial = serial;
                    let shape = if self.on_pill() {
                        Shape::Default
                    } else {
                        Shape::Pointer
                    };
                    self.state.set_cursor_shape(serial, shape);
                    self.point(Point::new(x, y));
                }
                Input::Leave => {
                    self.focus = None;
                    if let Some(pill) = &mut self.pill {
                        pill.hover = None;
                    }
                }
                Input::Motion { x, y, .. } => {
                    self.point(Point::new(x, y));
                    if let Some(pill) = &self.pill
                        && let Some(drag) = &pill.drag
                    {
                        drag_to = Some((
                            pill.at.0 + (x - drag.grab.x).round() as i32,
                            pill.at.1 + (y - drag.grab.y).round() as i32,
                        ));
                    }
                }
                Input::Button { pressed, .. } => self.button(pressed),
                _ => {}
            }
        }
        if let Some(to) = drag_to {
            self.drag(to);
        }
    }

    fn button(&mut self, pressed: bool) {
        if self
            .countdown
            .as_ref()
            .is_some_and(|c| self.focus == Some(c.surface_id()))
        {
            if pressed {
                let _ = self.asks.send(Ask::Stop);
            }
            return;
        }
        let on_pill = self.on_pill();
        let Some(pill) = &mut self.pill else { return };
        let at = pill.layout.button_at(self.pointer).filter(|_| on_pill);
        if pressed {
            if !on_pill {
                return;
            }
            pill.pressed = at;
            pill.drag = at.is_none().then_some(Drag {
                grab: self.pointer,
                to: pill.at,
                ghost: None,
                blank: None,
            });
            return;
        }
        if self.drop_pill() {
            return;
        }
        let Some(pill) = &mut self.pill else { return };
        // A press and a release on the same button is a click; there are none while saving.
        if pill.pressed.take() != at || self.stage == Stage::Saving {
            return;
        }
        let ask = match at {
            Some(Button::Stop) => Ask::Stop,
            Some(Button::Pause) if matches!(self.stage, Stage::Paused { .. }) => Ask::Resume,
            Some(Button::Pause) => Ask::Pause,
            None => return,
        };
        let _ = self.asks.send(ask);
    }

    fn drag(&mut self, to: (i32, i32)) {
        let home = self.home();
        let hole = self.hole();
        let Some(pill) = &self.pill else { return };
        let Some(drag) = &pill.drag else { return };
        let screen = &self.screens[pill.screen];
        let (index, logical) = (screen.index, screen.logical);
        let hole = hole.filter(|_| Some(pill.screen) == home);
        let (w, h) = pill.layout.size;
        let at = place::dragged(drag.to, to, (w, h), logical, hole);
        if at == drag.to {
            return;
        }
        if drag.ghost.is_none() {
            let Some(ghost) = self.sheet(Some(index), "astrograph-record-pill") else {
                return;
            };
            ghost.layer.set_anchor(Anchor::Top | Anchor::Left);
            ghost.layer.set_size(w as u32, h as u32);
            self.let_pointer_through(&ghost.surface);
            ghost.surface.commit();
            if let Some(pill) = &mut self.pill
                && let Some(drag) = &mut pill.drag
            {
                drag.ghost = Some(ghost);
                pill.drawn = None;
            }
        }
        if let Some(drag) = self.pill.as_mut().and_then(|p| p.drag.as_mut())
            && let Some(ghost) = &drag.ghost
        {
            drag.to = at;
            ghost.layer.set_margin(at.1, 0, 0, at.0);
            ghost.surface.commit();
        }
    }

    /// Puts a dragged pill down where it was taken. False when it was not moved.
    fn drop_pill(&mut self) -> bool {
        let Some(pill) = &mut self.pill else {
            return false;
        };
        let Some(drag) = pill.drag.take() else {
            return false;
        };
        if drag.ghost.is_none() {
            return false;
        }
        pill.at = drag.to;
        pill.drawn = None;
        self.moved = Some((pill.screen, drag.to));
        pill.sheet.layer.set_margin(drag.to.1, 0, 0, drag.to.0);
        // The picture comes back with the next drawing, which follows at once.
        pill.sheet.surface.commit();
        drag.destroy(&mut self.state);
        true
    }
}
