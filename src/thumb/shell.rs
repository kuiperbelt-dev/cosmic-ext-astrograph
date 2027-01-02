//! The thumbnail thread: its own connection to the compositor, the stacks on each screen, the pins, and the drag
//! that starts from a card. It lives while there is a card or a pin and ends when the last one is gone, so an idle
//! service holds none of it.

use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::protocol::{
    wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_data_source::WlDataSource,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, EventQueue, Proxy, QueueHandle};

use super::actions;
use super::drag::{self, Outcome, Payload};
use super::image::{decode_png, resize};
use super::layout::{CARD_H, CARD_W, picture_rect};
use super::paint::{Picture, picture_radius};
use super::screen::{Card, Screen};
use super::state::{Contents, Effect, Note};
use super::{Cmd, NewShot, Shared, Source};
use crate::clipboard::ClipboardSink;
use crate::geometry::Point;
use crate::naming::Dirs;
use crate::notify::Notifier;
use crate::overlay::buffers::Ring;
use crate::overlay::cursor::{Fallback, Kind};
use crate::overlay::icons::Icons;
use crate::overlay::state::{Input, State};
use crate::overlay::text::Text;
use crate::overlay::theme::Theme;
use crate::pin::window::{PinWindow, Pressed};
use crate::record::shrink::Smaller;
use crate::select::Key;
use crate::service::deliver;
use crate::settings::Settings;

/// What the thread needs from the service.
pub struct Config {
    pub clipboard: Arc<dyn ClipboardSink>,
    /// `$XDG_CONFIG_HOME`, for the theme.
    pub config_home: PathBuf,
    /// `$XDG_DATA_HOME`, for the trash.
    pub data_home: PathBuf,
    /// Tells the user when a button's action failed.
    pub notifier: Arc<dyn Notifier>,
    /// Where Save puts a picture that was only copied.
    pub dirs: Dirs,
    pub settings_path: PathBuf,
}

/// How many times in a row the compositor may close a screen's surface before the thumbnails there are given up.
const MAX_REFUSALS: u32 = 3;

/// How often cards are checked against their files, while any is up.
const STALE_CHECK_MS: u64 = 250;
/// How many times a pin is opened again after its screen went away.
const MAX_REOPENS: u8 = 3;

/// How long a performed drop may wait for the app to say it has the data.
const DROP_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The slow part of a button's action, finished on a worker thread.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Action {
    Copy,
    CopyText,
    Delete,
    Undo,
    Save,
}

impl Action {
    /// What the user is told when the action failed.
    fn failure(self) -> (String, String) {
        match self {
            Action::CopyText => (fl!("could-not-copy-text"), fl!("could-not-copy-text-body")),
            Action::Copy => (fl!("could-not-copy"), fl!("could-not-copy-body")),
            Action::Save => (fl!("could-not-save"), fl!("could-not-save-body")),
            Action::Delete => (fl!("could-not-delete"), fl!("could-not-delete-body")),
            Action::Undo => (fl!("could-not-undo"), fl!("could-not-undo-body")),
        }
    }
}

/// A worker's answer: which card, which action, and the kind of error if it failed.
struct Done {
    screen: String,
    card: u32,
    action: Action,
    /// Where a deleted or saved picture went.
    result: Result<Option<PathBuf>, String>,
}

#[derive(Clone, PartialEq)]
enum Focus {
    Thumbs(String),
    Pin(usize),
}

struct ActiveDrag {
    payload: Arc<Payload>,
    source: WlDataSource,
    icon: WlSurface,
    ring: Ring,
    screen: String,
    card: u32,
    /// When the drop was performed, once it was; the card has been dismissed by then.
    performed: Option<Instant>,
}

struct Shell {
    config: Config,
    _conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    theme: Theme,
    text: Text,
    icons: Icons,
    fallback: Option<Fallback>,
    data_device: Option<WlDataDevice>,
    t0: Instant,
    next_id: usize,
    hidden: bool,
    screens: Vec<Screen>,
    pins: Vec<PinWindow>,
    drags: Vec<ActiveDrag>,
    focus: Option<Focus>,
    keyboard: Option<ObjectId>,
    cursor_serial: u32,
    press_serial: u32,
    /// The pointer's last position on the surface it is over.
    pointer: Point,
    shared: Arc<Shared>,
    bell: Arc<OwnedFd>,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    /// Cards whose action is still running; a second press on one does nothing.
    pending: super::pending::Pending<Action>,
    /// Something could not be drawn because the compositor held the buffers.
    retry: bool,
}

/// Runs until nothing is left to show. `shared.handle` is cleared before returning, so the next card starts a new
/// thread.
pub(super) fn run(config: Config, rx: Receiver<Cmd>, bell: Arc<OwnedFd>, shared: Arc<Shared>) {
    let mut shell = match Shell::connect(config, shared.clone(), bell.clone()) {
        Ok(s) => s,
        Err(e) => {
            cosmic_ext_log::error!("thumbnail-failed", "The thumbnails cannot start: {e}");
            finish_without(&rx, &shared);
            return;
        }
    };
    shell.main(&rx, &bell);
    shell.shutdown();
}

/// Ends a thread that never got going: whatever was queued is dropped and counted as gone.
fn finish_without(rx: &Receiver<Cmd>, shared: &Shared) {
    let mut handle = shared.handle.lock().unwrap();
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            Cmd::Add(..) => {
                shared
                    .cards
                    .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            }
            Cmd::Hide(ack) => {
                let _ = ack.send(());
            }
            Cmd::Show => {}
        }
    }
    *handle = None;
}

impl Shell {
    fn connect(config: Config, shared: Arc<Shared>, bell: Arc<OwnedFd>) -> Result<Shell, String> {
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
            (state.subcompositor.is_some(), "wl_subcompositor"),
            (state.shm.is_some(), "wl_shm"),
            (state.viewporter.is_some(), "wp_viewporter"),
            (state.layer_shell.is_some(), "zwlr_layer_shell_v1"),
            (state.seat.is_some(), "wl_seat"),
        ] {
            if !present {
                return Err(format!("the compositor does not offer {name}"));
            }
        }
        let theme = Theme::load(&config.config_home);
        let text = Text::load(theme.font_pattern().as_deref())?;
        let fallback = Fallback::load(&conn, &state, &qh);
        let data_device = match (&state.data_manager, &state.seat) {
            (Some(m), Some(seat)) => Some(m.get_data_device(seat, &qh, ())),
            _ => None,
        };
        let (done_tx, done_rx) = mpsc::channel();
        Ok(Shell {
            config,
            _conn: conn,
            queue,
            qh,
            state,
            theme,
            text,
            icons: Icons::default(),
            fallback,
            data_device,
            t0: Instant::now(),
            next_id: 0,
            hidden: false,
            screens: Vec::new(),
            pins: Vec::new(),
            drags: Vec::new(),
            focus: None,
            keyboard: None,
            cursor_serial: 0,
            press_serial: 0,
            pointer: Point::default(),
            shared,
            bell,
            done_tx,
            done_rx,
            pending: super::pending::Pending::new(),
            retry: false,
        })
    }

    fn now(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    fn main(&mut self, rx: &Receiver<Cmd>, bell: &OwnedFd) {
        loop {
            while let Ok(cmd) = rx.try_recv() {
                self.command(cmd);
            }
            self.handle_input();
            self.finish_actions();
            self.send_stale_cards_away();
            self.update();
            // A drag outlives its card: the app may ask for the data long after the drop.
            if self.screens.is_empty()
                && self.pins.is_empty()
                && self.drags.is_empty()
                && self.pending.is_empty()
            {
                // Leave only if nothing arrived meanwhile: the handle is cleared under the lock the senders use.
                let mut handle = self.shared.handle.lock().unwrap();
                match rx.try_recv() {
                    Ok(cmd) => {
                        drop(handle);
                        self.command(cmd);
                        continue;
                    }
                    Err(_) => {
                        *handle = None;
                        return;
                    }
                }
            }
            let wait = self.wait_ms();
            if let Err(e) = self.turn(wait, bell) {
                cosmic_ext_log::error!(
                    "thumbnail-failed",
                    "The thumbnails lost the connection: {e}"
                );
                self.fail_all();
                *self.shared.handle.lock().unwrap() = None;
                return;
            }
        }
    }

    /// How long to sleep: until the next thing that moves or expires, or until something arrives.
    fn wait_ms(&self) -> i32 {
        let now = self.now();
        let mut wake: Option<u64> = None;
        let mut sooner = |ms: u64| wake = Some(wake.map_or(ms, |w| w.min(ms)));
        if !self.hidden {
            for s in &self.screens {
                if let Some(ms) = s.stack.next_wake(now) {
                    sooner(ms);
                }
            }
        }
        if !self.hidden && self.screens.iter().any(|s| !s.cards.is_empty()) {
            sooner(STALE_CHECK_MS);
        }
        if self.retry || self.pins.iter().any(|p| p.dirty || p.keyboard_pending()) {
            sooner(16);
        }
        if !self.drags.is_empty() {
            sooner(50);
        }
        wake.map_or(-1, |ms| ms.clamp(1, 60_000) as i32)
    }

    fn turn(&mut self, timeout_ms: i32, bell: &OwnedFd) -> Result<(), String> {
        let conn_err = |e: &dyn std::fmt::Display| e.to_string();
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(|e| conn_err(&e))?;
        match self.queue.flush() {
            Ok(()) => {}
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(conn_err(&e)),
        }
        let Some(guard) = self.queue.prepare_read() else {
            return Ok(());
        };
        let mut fds = [
            libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: bell.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout_ms) };
        if ready > 0 && fds[0].revents != 0 {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(conn_err(&e)),
            }
        } else {
            drop(guard);
        }
        if fds[1].revents != 0 {
            let mut buf = [0u8; 8];
            unsafe { libc::read(bell.as_raw_fd(), buf.as_mut_ptr().cast(), 8) };
        }
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(|e| conn_err(&e))?;
        Ok(())
    }

    /// Sends our requests and waits until the compositor has handled them.
    fn settle(&mut self) {
        if self.queue.roundtrip(&mut self.state).is_err() {
            cosmic_ext_log::warning!(
                "compositor-silent",
                "The compositor did not answer a round trip"
            );
        }
    }

    fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Add(shot, hidden) => {
                self.hidden |= hidden;
                self.add(shot);
            }
            Cmd::Hide(ack) => {
                self.hidden = true;
                for s in &mut self.screens {
                    s.hide(&mut self.state);
                }
                self.settle();
                let _ = ack.send(());
            }
            Cmd::Show => {
                self.hidden = false;
                let now = self.now();
                for s in &mut self.screens {
                    s.stack.restart_timers(now);
                }
            }
        }
    }

    fn lose_card(&self) {
        self.shared
            .cards
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }

    fn output_for(&self, name: &str) -> Option<wayland_client::protocol::wl_output::WlOutput> {
        self.state
            .outputs
            .iter()
            .find(|o| o.name.as_deref() == Some(name))
            .or(self.state.outputs.first())
            .map(|o| o.wl.clone())
    }

    fn add(&mut self, shot: NewShot) {
        let begun = Instant::now();
        let decoded = shot
            .source
            .bytes()
            .map_err(|e| format!("read: {:?}", e.kind()))
            .and_then(|b| decode_png(&b));
        let image = match decoded {
            Ok(i) => i,
            Err(e) => {
                cosmic_ext_log::warning!("thumbnail-failed", "No thumbnail: {e}");
                self.lose_card();
                return;
            }
        };
        let stamp = shot
            .source
            .file()
            .and_then(crate::editor::io::FileStamp::of);
        let unsaved = shot.source.file().is_none();
        // A card of an earlier picture coming back beside one that has no file would pass for it.
        if unsaved {
            for s in &mut self.screens {
                for id in s.stack.clear() {
                    s.cards.remove(&id);
                    self.shared
                        .cards
                        .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                }
            }
        }
        let scale = shot.scale.max(1.0);
        let picture_scale = shot.picture_scale.max(1.0);
        let logical = (
            image.w as f64 / picture_scale,
            image.h as f64 / picture_scale,
        );
        let place = picture_rect(
            crate::geometry::Rect::new(0.0, 0.0, CARD_W, CARD_H),
            logical.0,
            logical.1,
        );
        let mut pixels = resize(
            &image,
            (place.w * scale).round().max(1.0) as usize,
            (place.h * scale).round().max(1.0) as usize,
        );
        drop(image);
        let radius = picture_radius(&self.theme, pixels.w, pixels.h, scale);
        pixels.round_corners(radius);
        let at = match self.screens.iter().position(|s| s.name == shot.screen) {
            Some(i) => i,
            None => {
                self.screens
                    .push(Screen::new(&shot.screen, scale, shot.logical));
                self.screens.len() - 1
            }
        };
        let now = self.now();
        let screen = &mut self.screens[at];
        screen.scale = scale;
        screen.logical = shot.logical;
        let (id, evicted) = screen.stack.add(now);
        screen.stack.set_contents(
            id,
            match shot.source {
                Source::File(_) => Contents::Saved,
                Source::Copied(_) => Contents::Unsaved,
                Source::Video { length, .. } => Contents::Video(length),
            },
        );
        for old in evicted {
            screen.cards.remove(&old);
            self.shared
                .cards
                .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        }
        screen.cards.insert(
            id,
            Card {
                source: shot.source,
                picture: Picture { logical, pixels },
                picture_scale,
                stamp,
                stale: false,
                deleting: false,
                trashed: None,
            },
        );
        cosmic_ext_log::debug!(
            "timing",
            "card ready in {} ms, {} on screen",
            begun.elapsed().as_millis(),
            screen.cards.len()
        );
    }

    fn handle_input(&mut self) {
        for input in std::mem::take(&mut self.state.inbox) {
            let now = self.now();
            match input {
                Input::Enter {
                    surface,
                    x,
                    y,
                    serial,
                } => {
                    self.cursor_serial = serial;
                    self.focus = self.focus_of(&surface);
                    self.set_cursor(Kind::Arrow);
                    self.pointer = Point::new(x, y);
                    if let Some(Focus::Pin(id)) = self.focus
                        && let Some(w) = self.pins.iter_mut().find(|w| w.id == id)
                    {
                        w.point(Some(self.pointer));
                    }
                    if let Some(Focus::Thumbs(name)) = &self.focus
                        && let Some(s) = self.screens.iter_mut().find(|s| &s.name == name)
                    {
                        s.stack.pointer_enter(self.pointer);
                    }
                }
                Input::Leave => match self.focus.take() {
                    Some(Focus::Thumbs(name)) => {
                        if let Some(s) = self.screens.iter_mut().find(|s| s.name == name) {
                            s.stack.pointer_leave(now);
                        }
                    }
                    Some(Focus::Pin(id)) => {
                        if let Some(w) = self.pins.iter_mut().find(|w| w.id == id) {
                            w.point(None);
                        }
                    }
                    None => {}
                },
                Input::Menu => {
                    if let Some(Focus::Pin(id)) = self.focus
                        && let Some(w) = self.pins.iter_mut().find(|w| w.id == id)
                    {
                        w.open_menu(self.pointer);
                        w.take_keyboard();
                    }
                }
                Input::Motion { x, y, time } => self.motion(now, u64::from(time), Point::new(x, y)),
                Input::Button {
                    pressed,
                    serial,
                    time,
                } => {
                    if pressed {
                        self.press_serial = serial;
                    }
                    self.button(now, u64::from(time), pressed);
                }
                Input::Scroll { dy } => self.scroll(dy),
                Input::KeyboardEnter { surface } => self.keyboard = Some(surface),
                Input::KeyboardLeave => self.keyboard = None,
                Input::Key {
                    key: Some(Key::Escape),
                    pressed: true,
                    ..
                } => self.escape(),
                _ => {}
            }
        }
    }

    fn focus_of(&self, surface: &ObjectId) -> Option<Focus> {
        if let Some(s) = self
            .screens
            .iter()
            .find(|s| s.surface_id().as_ref() == Some(surface))
        {
            return Some(Focus::Thumbs(s.name.clone()));
        }
        self.pins
            .iter()
            .find(|p| &p.surface_id() == surface)
            .map(|p| Focus::Pin(p.id))
    }

    fn set_cursor(&mut self, kind: Kind) {
        if self
            .state
            .set_cursor_shape(self.cursor_serial, kind.shape())
        {
            return;
        }
        if let (Some(fallback), Some(pointer)) = (&mut self.fallback, &self.state.pointer) {
            fallback.apply(pointer, self.cursor_serial, kind);
        }
    }

    fn motion(&mut self, now: u64, at: u64, p: Point) {
        self.pointer = p;
        match self.focus.clone() {
            Some(Focus::Thumbs(name)) => {
                let effects = match self.screens.iter_mut().find(|s| s.name == name) {
                    Some(s) => s.stack.pointer_move(now, at, p),
                    None => return,
                };
                self.apply(&name, effects);
            }
            Some(Focus::Pin(id)) => {
                if let Some(pin) = self.pins.iter_mut().find(|w| w.id == id) {
                    pin.point(Some(p));
                    if let (Some(grab), Some(model)) = (pin.grab, pin.pin.as_mut()) {
                        model.drag(grab, p);
                        pin.dirty = true;
                    }
                }
            }
            None => {}
        }
    }

    fn button(&mut self, now: u64, at: u64, pressed: bool) {
        match self.focus.clone() {
            Some(Focus::Thumbs(name)) => {
                let p = self.pointer;
                let effects = match self.screens.iter_mut().find(|s| s.name == name) {
                    Some(s) if pressed => {
                        s.stack.press(now, at, p);
                        Vec::new()
                    }
                    Some(s) => s.stack.release(now, at, p),
                    None => return,
                };
                self.apply(&name, effects);
            }
            Some(Focus::Pin(id)) => {
                let p = self.pointer;
                let Some(i) = self.pins.iter().position(|w| w.id == id) else {
                    return;
                };
                if !pressed {
                    self.pins[i].grab = None;
                    return;
                }
                let w = &mut self.pins[i];
                match w.press(p) {
                    Pressed::Picture => {}
                    Pressed::Nothing => return,
                    Pressed::Close => return self.close_pin(id),
                    Pressed::Copy => return self.copy_pin(id),
                    Pressed::MarkUp => return self.mark_up_pin(id),
                }
                let w = &mut self.pins[i];
                let Some(model) = w.pin.as_ref() else { return };
                let grab = Point::new(p.x - model.pos.x, p.y - model.pos.y);
                if w.double.press(now, p) {
                    self.close_pin(id);
                    return;
                }
                w.grab = Some(grab);
                w.take_keyboard();
            }
            None => {}
        }
    }

    fn scroll(&mut self, dy: f64) {
        let Some(Focus::Pin(id)) = self.focus.clone() else {
            return;
        };
        let p = self.pointer;
        if let Some(w) = self.pins.iter_mut().find(|w| w.id == id)
            && let Some(model) = w.pin.as_mut()
            && model.contains(p)
        {
            // One wheel notch reports 15; scrolling up (negative) enlarges.
            model.zoom(-dy / 15.0, p);
            w.dirty = true;
        }
    }

    fn escape(&mut self) {
        let keyboard = self.keyboard.clone();
        let target = self
            .pins
            .iter()
            .find(|p| Some(p.surface_id()) == keyboard)
            .or_else(|| match &self.focus {
                Some(Focus::Pin(id)) => self.pins.iter().find(|p| p.id == *id),
                _ => None,
            })
            .map(|p| p.id);
        if let Some(id) = target {
            // The menu goes first.
            if !self.pins.iter_mut().any(|w| w.id == id && w.close_menu()) {
                self.close_pin(id);
            }
        }
    }

    /// Puts a pinned picture on the clipboard. The clipboard answers only once the compositor has it, so not on
    /// this thread.
    fn copy_pin(&mut self, id: usize) {
        let Some(what) = self
            .pins
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.what.clone())
        else {
            return;
        };
        let clipboard = self.config.clipboard.clone();
        let notifier = self.config.notifier.clone();
        let spawned = std::thread::Builder::new()
            .name("pin-copy".into())
            .spawn(move || {
                let copied = what
                    .bytes()
                    .map_err(|e| format!("{:?}", e.kind()))
                    .and_then(|b| clipboard.set_png(b));
                match copied {
                    Ok(()) => cosmic_ext_log::debug!("copied", "copied"),
                    Err(e) => {
                        cosmic_ext_log::error!(
                            "clipboard-failed",
                            "The picture could not be copied: {e}"
                        );
                        let (summary, body) = Action::Copy.failure();
                        notifier.failure(&summary, &body);
                    }
                }
            });
        if let Err(e) = spawned {
            cosmic_ext_log::error!("thread-failed", "An action could not start: {:?}", e.kind());
        }
    }

    /// Opens a pinned picture in the editor. The pin goes: it lies over every window, the editor's too.
    fn mark_up_pin(&mut self, id: usize) {
        let Some(file) = self
            .pins
            .iter()
            .find(|w| w.id == id)
            .and_then(|w| w.what.file().map(std::path::Path::to_owned))
        else {
            return;
        };
        match actions::open_in_editor(&file) {
            Ok(()) => {
                cosmic_ext_log::debug!("editor-started", "editor started");
                self.close_pin(id);
            }
            Err(e) => {
                cosmic_ext_log::error!(
                    "editor-start-failed",
                    "The editor did not start: {:?}",
                    e.kind()
                );
                self.notify_failure(&fl!("editor-not-opened"), &fl!("editor-not-opened-body"));
            }
        }
    }

    /// The compositor closed a pin's surface, as it does when the screen goes away: the picture opens again on a
    /// screen that is left, centered, a few times at most.
    fn reopen_pin(&mut self, id: usize) {
        let Some(i) = self.pins.iter().position(|p| p.id == id) else {
            return;
        };
        let pin = self.pins.remove(i);
        if self.focus == Some(Focus::Pin(id)) {
            self.focus = None;
        }
        let (scale, reopened, what) = (pin.scale(), pin.reopened + 1, pin.what.clone());
        let source = pin.into_source(&mut self.state);
        let Some((output, name)) = self
            .state
            .outputs
            .first()
            .map(|o| (o.wl.clone(), o.name.clone().unwrap_or_default()))
        else {
            cosmic_ext_log::debug!("pin-closed", "pin closed: no screen left");
            return;
        };
        if reopened > MAX_REOPENS {
            cosmic_ext_log::warning!(
                "pin-closed",
                "A pin was closed: the compositor keeps closing it"
            );
            return;
        }
        let new_id = self.next_id;
        self.next_id += 1;
        match PinWindow::create(
            &mut self.state,
            &self.qh,
            new_id,
            &name,
            Some(&output),
            scale,
            source,
            what,
        ) {
            Ok(mut w) => {
                w.reopened = reopened;
                self.pins.push(w);
                cosmic_ext_log::debug!("pin-moved", "pin moved to another screen");
            }
            Err(e) => cosmic_ext_log::warning!("pin-closed", "A pin was closed: {e}"),
        }
    }

    fn close_pin(&mut self, id: usize) {
        if let Some(i) = self.pins.iter().position(|p| p.id == id) {
            let pin = self.pins.remove(i);
            pin.close(&mut self.state);
            if self.focus == Some(Focus::Pin(id)) {
                self.focus = None;
            }
            cosmic_ext_log::debug!("pin-closed", "pin closed");
        }
    }

    fn apply(&mut self, screen: &str, effects: Vec<Effect>) {
        for effect in effects {
            let source_of = |shell: &Shell, id: u32| {
                shell
                    .screens
                    .iter()
                    .find(|s| s.name == screen)
                    .and_then(|s| s.cards.get(&id))
                    .map(|c| c.source.clone())
            };
            let file_of = |shell: &Shell, id: u32| {
                source_of(shell, id).and_then(|s| s.file().map(std::path::Path::to_owned))
            };
            let now = self.now();
            match effect {
                Effect::Open(id) | Effect::Trim(id) => {
                    if let Some(source) = source_of(self, id)
                        && let Some(file) = source.file()
                    {
                        let video = matches!(source, Source::Video { .. })
                            && matches!(effect, Effect::Open(_));
                        let opened = if video {
                            actions::open_with_default(file)
                        } else {
                            actions::open_in_editor(file)
                        };
                        match opened {
                            Ok(()) => {
                                cosmic_ext_log::debug!("opened", "editor or player started");
                                self.dismiss(screen, id, now);
                            }
                            Err(e) => {
                                cosmic_ext_log::error!(
                                    "editor-start-failed",
                                    "The editor or player did not start: {:?}",
                                    e.kind()
                                );
                                if video {
                                    self.notify_failure(
                                        &fl!("video-not-opened"),
                                        &fl!("video-not-opened-body"),
                                    );
                                } else {
                                    self.notify_failure(
                                        &fl!("editor-not-opened"),
                                        &fl!("editor-not-opened-body"),
                                    );
                                }
                            }
                        }
                    }
                }
                Effect::Copy(id) => {
                    if let Some(source) = source_of(self, id) {
                        let clipboard = self.config.clipboard.clone();
                        // The clipboard answers only once the compositor has the picture; not on this thread.
                        self.work(screen, id, Action::Copy, move |_| {
                            let bytes = source.bytes().map_err(|e| format!("{:?}", e.kind()))?;
                            clipboard
                                .set_png(bytes)
                                .map(|()| None)
                                .map_err(|e| e.to_string())
                        });
                    }
                }
                Effect::CopyText(id) => {
                    if let Some(source) = source_of(self, id) {
                        let clipboard = self.config.clipboard.clone();
                        // Tesseract takes seconds on a large picture; not on this thread.
                        self.work(screen, id, Action::CopyText, move |cancel| {
                            let path = std::env::var_os("PATH");
                            actions::copy_text(&source, path.as_deref(), &cancel, &*clipboard)
                                .map(|()| None)
                                .map_err(|e| crate::words::ocr_error(&e))
                        });
                    }
                }
                Effect::Delete(id) => {
                    // A text read of the file is no use once it is in the trash.
                    self.pending.cancel_card(screen, id);
                    if let Some(file) = file_of(self, id) {
                        // The card waits for the move, however long it takes, and its file may be gone.
                        if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
                            s.stack.set_dragging(id, true);
                            if let Some(c) = s.cards.get_mut(&id) {
                                c.deleting = true;
                            }
                        }
                        let data_home = self.config.data_home.clone();
                        // A trash on another volume copies the picture; not on this thread.
                        self.work(screen, id, Action::Delete, move |_| {
                            let when = chrono::Local::now().naive_local();
                            actions::move_to_trash(&file, &data_home, &when)
                                .map(Some)
                                .map_err(|e| format!("{:?}", e.kind()))
                        });
                    }
                }
                Effect::Show(id) => {
                    if let Some(file) = file_of(self, id) {
                        let notifier = self.config.notifier.clone();
                        // Waits for the file manager; not on this thread.
                        let spawned = std::thread::Builder::new()
                            .name("show-in-files".into())
                            .spawn(move || {
                                if let Err(e) = crate::reveal::show(&file) {
                                    cosmic_ext_log::error!(
                                        "show-folder-failed",
                                        "The folder could not be shown: {:?}",
                                        e.kind()
                                    );
                                    notifier.failure(
                                        &fl!("file-not-shown"),
                                        &fl!("file-not-shown-body"),
                                    );
                                }
                            });
                        if let Err(e) = spawned {
                            cosmic_ext_log::error!(
                                "thread-failed",
                                "An action could not start: {:?}",
                                e.kind()
                            );
                        }
                    }
                }
                Effect::Shrink(id) => {
                    if let Some(file) = file_of(self, id) {
                        let settings = Settings::load(&self.config.settings_path).settings;
                        let job = Smaller {
                            file,
                            av1: settings.make_smaller.av1(),
                            data_home: self.config.data_home.clone(),
                        };
                        crate::record::shrink::start(job, self.config.notifier.clone(), true);
                        if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
                            s.stack.say(id, Note::Shrinking, now);
                        }
                    }
                }
                Effect::Save(id) => {
                    if let Some(source) = source_of(self, id) {
                        let dirs = self.config.dirs.clone();
                        let settings_path = self.config.settings_path.clone();
                        // A full or slow disk; not on this thread.
                        self.work(screen, id, Action::Save, move |_| {
                            let settings = Settings::load(&settings_path).settings;
                            let when = chrono::Local::now().naive_local();
                            source
                                .bytes()
                                .and_then(|png| deliver::keep(&png, &settings, &dirs, &when))
                                .map(Some)
                                .map_err(|e| format!("{:?}", e.kind()))
                        });
                    }
                }
                Effect::Undo(id) => {
                    let card = self
                        .screens
                        .iter()
                        .find(|s| s.name == screen)
                        .and_then(|s| s.cards.get(&id));
                    if let Some((Some(file), Some(trashed))) =
                        card.map(|c| (c.source.file().map(PathBuf::from), c.trashed.clone()))
                    {
                        if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
                            s.stack.set_dragging(id, true);
                        }
                        self.work(screen, id, Action::Undo, move |_| {
                            actions::restore_from_trash(&trashed, &file)
                                .map(|()| None)
                                .map_err(|e| format!("{:?}", e.kind()))
                        });
                    }
                }
                Effect::Pin(id) => {
                    if let Some(source) = source_of(self, id) {
                        let (scale, name) = self
                            .screens
                            .iter()
                            .find(|s| s.name == screen)
                            .and_then(|s| Some((s.cards.get(&id)?.picture_scale, s.name.clone())))
                            .unwrap_or((1.0, screen.to_owned()));
                        if self.pin(&source, &name, scale) {
                            self.dismiss(screen, id, now);
                        } else {
                            self.notify_failure(&fl!("could-not-pin"), &fl!("could-not-pin-body"));
                        }
                    }
                }
                Effect::Drag(id) => self.start_drag(screen, id),
                Effect::Gone(id) => {
                    if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
                        s.cards.remove(&id);
                    }
                    self.lose_card();
                }
            }
        }
    }

    /// Opens a pin of `file`. Returns whether it worked.
    fn pin(&mut self, source: &Source, screen: &str, scale: f64) -> bool {
        let image = match source
            .bytes()
            .map_err(|e| format!("read: {:?}", e.kind()))
            .and_then(|b| decode_png(&b))
        {
            Ok(i) => i,
            Err(e) => {
                cosmic_ext_log::error!("pin-failed", "The picture could not be pinned: {e}");
                return false;
            }
        };
        let id = self.next_id;
        self.next_id += 1;
        let output = self.output_for(screen);
        match PinWindow::create(
            &mut self.state,
            &self.qh,
            id,
            screen,
            output.as_ref(),
            scale,
            image,
            source.clone(),
        ) {
            Ok(w) => {
                self.pins.push(w);
                cosmic_ext_log::debug!("pinned", "pinned");
                true
            }
            Err(e) => {
                cosmic_ext_log::error!("pin-failed", "The picture could not be pinned: {e}");
                false
            }
        }
    }

    fn dismiss(&mut self, screen: &str, id: u32, now: u64) {
        if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
            s.stack.dismiss(id, now);
        }
    }

    fn notify_failure(&self, summary: &str, body: &str) {
        self.config.notifier.failure(summary, body);
    }

    /// Runs `job` on a worker thread; the card is dismissed when it succeeds and the user told when it fails. A
    /// card whose job is running takes no second one.
    fn work(
        &mut self,
        screen: &str,
        card: u32,
        action: Action,
        job: impl FnOnce(Arc<AtomicBool>) -> Result<Option<PathBuf>, String> + Send + 'static,
    ) {
        let Some(cancel) = self.pending.start(screen, card, action) else {
            return;
        };
        let screen_name = screen.to_owned();
        let (tx, bell, screen) = (self.done_tx.clone(), self.bell.clone(), screen.to_owned());
        let spawned = std::thread::Builder::new()
            .name("thumbnail-action".into())
            .spawn(move || {
                let result = job(cancel);
                let _ = tx.send(Done {
                    screen,
                    card,
                    action,
                    result,
                });
                super::ring(&bell);
            });
        if let Err(e) = spawned {
            self.pending.finish(&screen_name, card, action);
            cosmic_ext_log::error!("thread-failed", "An action could not start: {:?}", e.kind());
            let (summary, body) = action.failure();
            self.notify_failure(&summary, &body);
        }
    }

    /// Takes the results of finished workers: the card goes on success, the user is told on failure.
    fn finish_actions(&mut self) {
        while let Ok(done) = self.done_rx.try_recv() {
            self.pending.finish(&done.screen, done.card, done.action);
            match done.result {
                Ok(trashed) => {
                    cosmic_ext_log::debug!(
                        "action",
                        "{}",
                        match done.action {
                            Action::Copy => "copied",
                            Action::CopyText => "text copied",
                            Action::Delete => "moved to the trash",
                            Action::Undo => "restored from the trash",
                            Action::Save => "saved",
                        }
                    );
                    let now = self.now();
                    self.done(&done.screen, done.card, done.action, trashed, now);
                }
                Err(kind) if kind == crate::words::ocr_error(&crate::ocr::Error::Canceled) => {
                    cosmic_ext_log::debug!("canceled", "copy text canceled");
                }
                Err(kind) => {
                    cosmic_ext_log::error!(
                        "action-failed",
                        "{} failed: {kind}",
                        match done.action {
                            Action::Copy => "copy",
                            Action::CopyText => "copy text",
                            Action::Delete => "trash",
                            Action::Undo => "restore",
                            Action::Save => "save",
                        }
                    );
                    let (summary, body) = done.action.failure();
                    // Words from the OCR module say what to do; every other failure keeps its fixed text.
                    let body = if done.action == Action::CopyText {
                        &kind
                    } else {
                        &body
                    };
                    self.notify_failure(&summary, body);
                    self.failed(&done.screen, done.card, done.action);
                }
            }
        }
    }

    /// Shows on the card that its action worked: it goes, or turns into "Deleted" and back.
    fn done(&mut self, screen: &str, id: u32, action: Action, trashed: Option<PathBuf>, now: u64) {
        let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) else {
            return;
        };
        let Some(card) = s.cards.get_mut(&id) else {
            return;
        };
        match action {
            // A copy that finishes after Delete leaves Undo on show.
            Action::Copy | Action::CopyText if card.deleting => {}
            // The card stays: the next thing to do with the picture is still a click away.
            Action::Copy => s.stack.say(id, Note::Copied, now),
            Action::CopyText => s.stack.say(id, Note::TextCopied, now),
            Action::Delete => {
                card.trashed = trashed;
                s.stack.deleted(id, now);
            }
            Action::Save => {
                if let Some(file) = trashed {
                    card.stamp = crate::editor::io::FileStamp::of(&file);
                    card.source = Source::File(file);
                    s.stack.saved(id, now);
                }
            }
            Action::Undo => {
                card.deleting = false;
                card.trashed = None;
                // A copy back from another volume is a new file.
                card.stamp = card
                    .source
                    .file()
                    .and_then(crate::editor::io::FileStamp::of);
                s.stack.restored(id, now);
            }
        }
    }

    /// Lets a card whose move to or from the trash failed run out again.
    fn failed(&mut self, screen: &str, id: u32, action: Action) {
        let now = self.now();
        let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) else {
            return;
        };
        match action {
            Action::Delete => {
                s.stack.set_dragging(id, false);
                if let Some(c) = s.cards.get_mut(&id) {
                    c.deleting = false;
                }
            }
            Action::Undo => {
                s.stack.set_dragging(id, false);
                s.stack.dismiss(id, now);
            }
            Action::Copy | Action::CopyText | Action::Save => {}
        }
    }

    fn start_drag(&mut self, screen: &str, id: u32) {
        let Some(s) = self.screens.iter().find(|s| s.name == screen) else {
            return;
        };
        let (Some(card), Some(origin)) = (s.cards.get(&id), s.surface()) else {
            return;
        };
        let Some(file) = card.source.file() else {
            return;
        };
        let (Some(device), Some(manager), Some(shm), Some(compositor)) = (
            &self.data_device,
            &self.state.data_manager,
            &self.state.shm,
            &self.state.compositor,
        ) else {
            cosmic_ext_log::warning!(
                "no-dragging",
                "Dragging needs wl_data_device_manager, which the compositor lacks"
            );
            return;
        };
        // The icon is the picture at its logical size, so it looks the same on any screen.
        let icon_image = resize(
            &card.picture.pixels,
            (card.picture.pixels.w as f64 / s.scale).round().max(1.0) as usize,
            (card.picture.pixels.h as f64 / s.scale).round().max(1.0) as usize,
        );
        let Ok(mut ring) = Ring::new(shm, &self.qh, icon_image.w * icon_image.h * 4, 1) else {
            return;
        };
        let payload = Payload::new(file.to_owned());
        let source = manager.create_data_source(&self.qh, payload.clone());
        source.offer(drag::URI_LIST.into());
        if !matches!(card.source, Source::Video { .. }) {
            source.offer(drag::PNG.into());
        }
        if source.version() >= 3 {
            source.set_actions(DndAction::Copy);
        }
        let icon = compositor.create_surface(&self.qh, ());
        device.start_drag(Some(&source), origin, Some(&icon), self.press_serial);
        if let Some(slot) = ring.acquire(&self.qh, icon_image.w as i32, icon_image.h as i32) {
            ring.pixels(slot, icon_image.w as i32, icon_image.h as i32)
                .copy_from_slice(&icon_image.bgra);
            icon.attach(Some(ring.take_buffer(slot)), 0, 0);
            icon.damage_buffer(0, 0, icon_image.w as i32, icon_image.h as i32);
            icon.commit();
        }
        cosmic_ext_log::debug!("drag", "drag started");
        if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
            s.stack.set_dragging(id, true);
        }
        self.drags.push(ActiveDrag {
            payload,
            source,
            icon,
            ring,
            screen: screen.to_owned(),
            card: id,
            performed: None,
        });
    }

    /// Ends drags the compositor has finished with, opens and closes surfaces, ticks the stacks and draws.
    /// Sends away every card whose file was replaced or removed since its picture was made, so a card never shows
    /// pixels that are no longer in the file (the editor saves over the original, redactions included).
    fn send_stale_cards_away(&mut self) {
        let now = self.now();
        for s in &mut self.screens {
            let stale: Vec<u32> = s
                .cards
                .iter()
                .filter(|(_, c)| {
                    !c.stale
                        && !c.deleting
                        && c.source.file().is_some_and(|f| match c.source {
                            // A smaller version of a recording is still that recording.
                            Source::Video { .. } => !f.exists(),
                            _ => actions::replaced(f, c.stamp),
                        })
                })
                .map(|(id, _)| *id)
                .collect();
            for id in stale {
                cosmic_ext_log::debug!("card-stale", "a card's file changed: the card goes");
                if let Some(c) = s.cards.get_mut(&id) {
                    c.stale = true;
                }
                s.stack.dismiss(id, now);
            }
        }
    }

    fn update(&mut self) {
        let now = self.now();
        let mut i = 0;
        while i < self.drags.len() {
            let how = self.drags[i].payload.outcome();
            // "Dropped" can arrive in the same read as "performed"; either way the card has done its job.
            if matches!(how, Outcome::Performed | Outcome::Dropped)
                && self.drags[i].performed.is_none()
            {
                // The card has done its job; the transfer goes on until the app says it has the data.
                self.drags[i].performed = Some(Instant::now());
                let (screen, card) = (self.drags[i].screen.clone(), self.drags[i].card);
                if let Some(s) = self.screens.iter_mut().find(|s| s.name == screen) {
                    s.stack.dismiss(card, now);
                }
                cosmic_ext_log::debug!("drag", "drop performed");
            }
            let stuck = self.drags[i]
                .performed
                .is_some_and(|t| t.elapsed() > DROP_LIMIT);
            if matches!(how, Outcome::Running | Outcome::Performed) && !stuck {
                i += 1;
                continue;
            }
            let d = self.drags.remove(i);
            cosmic_ext_log::debug!(
                "drag",
                "{}",
                match how {
                    Outcome::Dropped => "drag finished",
                    Outcome::Canceled => "drag canceled",
                    _ => "drag abandoned",
                }
            );
            if let Some(s) = self.screens.iter_mut().find(|s| s.name == d.screen) {
                s.stack.set_dragging(d.card, false);
                if how == Outcome::Canceled && d.performed.is_none() {
                    s.stack.restart_timers(now);
                }
            }
            d.source.destroy();
            d.icon.destroy();
            d.ring.destroy();
        }
        let mut gone = Vec::new();
        for s in &mut self.screens {
            for effect in s.stack.tick(now) {
                if let Effect::Gone(id) = effect {
                    s.cards.remove(&id);
                    gone.push(());
                }
            }
        }
        for _ in gone {
            self.lose_card();
        }
        if !self.hidden {
            for k in 0..self.screens.len() {
                if self.screens[k].closed(&self.state) {
                    self.screens[k].hide(&mut self.state);
                    self.screens[k].refusals += 1;
                    if self.screens[k].refusals > MAX_REFUSALS {
                        // The compositor keeps closing it: give up on this screen rather than ask forever.
                        let n = self.screens[k].give_up();
                        cosmic_ext_log::warning!(
                            "thumbnail-refused",
                            "The compositor refuses the thumbnails here; {n} dropped"
                        );
                        for _ in 0..n {
                            self.lose_card();
                        }
                        continue;
                    }
                }
                if !self.screens[k].stack.is_empty() && !self.screens[k].is_shown() {
                    let id = self.next_id;
                    self.next_id += 1;
                    let output = self.output_for(&self.screens[k].name.clone());
                    if let Err(e) =
                        self.screens[k].show(&mut self.state, &self.qh, id, output.as_ref())
                    {
                        cosmic_ext_log::warning!(
                            "thumbnail-failed",
                            "A thumbnail could not be shown: {e}"
                        );
                    }
                }
            }
        }
        self.retry = false;
        if !self.hidden {
            for s in &mut self.screens {
                if !s.draw(
                    &self.state,
                    &self.qh,
                    now,
                    &self.theme,
                    &self.text,
                    &mut self.icons,
                ) {
                    self.retry = true;
                }
            }
        }
        for s in &mut self.screens {
            if s.stack.is_empty() {
                s.hide(&mut self.state);
            }
        }
        self.screens.retain(|s| !s.stack.is_empty());
        if let Some(Focus::Thumbs(name)) = &self.focus
            && !self.screens.iter().any(|s| &s.name == name && s.is_shown())
        {
            self.focus = None;
        }
        for k in 0..self.pins.len() {
            let granted = self.keyboard.as_ref() == Some(&self.pins[k].surface_id());
            self.pins[k].settle_keyboard(granted);
            self.pins[k].configured(&self.state, &self.qh);
            if !self.pins[k].draw(&self.state, &self.qh, &self.theme, &self.text) {
                self.retry = true;
            }
        }
        let closed: Vec<usize> = self
            .pins
            .iter()
            .filter(|p| p.closed(&self.state))
            .map(|p| p.id)
            .collect();
        for id in closed {
            self.reopen_pin(id);
        }
    }

    /// The connection went away: nothing on screen is ours any more.
    fn fail_all(&mut self) {
        for s in &self.screens {
            for _ in &s.cards {
                self.lose_card();
            }
        }
        self.screens.clear();
        self.pins.clear();
    }

    /// Takes everything off the screen before the connection closes.
    fn shutdown(&mut self) {
        for s in &mut self.screens {
            s.hide(&mut self.state);
        }
        for p in std::mem::take(&mut self.pins) {
            p.close(&mut self.state);
        }
        let _ = self.queue.roundtrip(&mut self.state);
        cosmic_ext_log::debug!("thumbnail-ended", "thumbnail thread ended");
    }
}
