//! The editor window: a thin shell over `editor::session::Session`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cosmic::app::{Core, Task};
use cosmic::iced::core::keyboard::{Key as IcedKey, Modifiers, key::Named};
use cosmic::iced::event::{self, Event as IcedEvent};
use cosmic::iced::widget::image::Handle;
use cosmic::iced::{Limits, Size, Subscription, keyboard, window};
use cosmic::widget::toaster::{Toast, ToastId, Toasts};
use cosmic::widget::{self, about::About};
use cosmic::{Application, Element};
use cosmic_ext_parts::drawer;
use cosmic_ext_parts::menus::Menus;
use cosmic_ext_parts::transfer::{self, Given, Load, portal_key};

use cosmic_ext_astrograph::editor::dragged::{self, Dragged};
use cosmic_ext_astrograph::editor::handover::{
    Closing, Placed, Report, closing, digests_to_clear, remember_copy,
};
use cosmic_ext_astrograph::editor::io;
use cosmic_ext_astrograph::editor::io::SaveError;
use cosmic_ext_astrograph::editor::keys::{Cmd, Key, Mods, Tool};
use cosmic_ext_astrograph::editor::marks::{Color, Doc, Rect, RedactStyle, Shape, Style};
use cosmic_ext_astrograph::editor::notes::save_note;
use cosmic_ext_astrograph::editor::reading::{Finish, Reading};
use cosmic_ext_astrograph::editor::session::{Button, SaveDone, Session};
use cosmic_ext_astrograph::editor::textedit::Motion;
use cosmic_ext_astrograph::editor::thumbnails;
use cosmic_ext_astrograph::naming::Dirs;
use cosmic_ext_astrograph::ocr;
use cosmic_ext_astrograph::overlay::text::Text;
use cosmic_ext_astrograph::portal;

use crate::exit::{ExitGate, leave};
use crate::help::{self, Drawer, Entry};
use crate::holders::{cover_within_limit, hand_over_within_limit};
use crate::panel;
use crate::surface::{Input, LINE, Surface, redraw_summary};
use crate::text::Fail;
use crate::words;

/// The format only this editor's own drags have, so that one dropped back on it does nothing.
pub const OWN_DRAG: &str = "application/x-astrograph-drag";
/// The most windows one drop opens.
const MOST_DROPPED: usize = 8;
pub const APP_ID: &str = cosmic_ext_astrograph::carried::EDITOR_ID;
/// Below this window width the style controls move into a popover.
pub const NARROW: f32 = 700.0;
/// Below this width the tools and the actions take a row each.
pub const TWO_ROWS: f32 = 700.0;
/// The width the window's content keeps beside a drawer: with less, the drawer lies over it. It is the width of the
/// full layout, so a drawer never moves the style controls into their popover.
const BESIDE_DRAWER: f32 = NARROW;
const DEFAULT_WIDTH: f32 = 1200.0;
/// How long the file chooser may stay open.
const CHOOSER_LIMIT: std::time::Duration = std::time::Duration::from_secs(3600);
/// The buttons of the question before closing, in the order Tab visits them.
pub static CLOSE_DISCARD: std::sync::LazyLock<widget::Id> =
    std::sync::LazyLock::new(|| widget::Id::new("close-discard"));
pub static CLOSE_CANCEL: std::sync::LazyLock<widget::Id> =
    std::sync::LazyLock::new(|| widget::Id::new("close-cancel"));
pub static CLOSE_SAVE: std::sync::LazyLock<widget::Id> =
    std::sync::LazyLock::new(|| widget::Id::new("close-save"));
/// The button of the window that could not open its file.
pub static OPEN_ANOTHER: std::sync::LazyLock<widget::Id> =
    std::sync::LazyLock::new(|| widget::Id::new("open-another"));

#[derive(Clone, Debug)]
pub enum Message {
    Input(Input),
    Key {
        key: IcedKey,
        modifiers: Modifiers,
        text: Option<String>,
    },
    Mods(Modifiers),
    /// Space came up, or the window lost the keyboard.
    HandOff,
    Tool(Tool),
    Color(Color),
    Thickness(f32),
    TextSize(f32),
    Redact(RedactStyle),
    ApplyCrop,
    CancelCrop,
    ShowInFiles,
    Undo,
    Redo,
    Copy,
    /// The read with this number finished: copied, or why not.
    TextRead(u32, Result<String, Fail>),
    /// The text read was handed to the clipboard.
    TextHanded(Result<Report, String>),
    Save,
    /// A picture was handed to the clipboard. `true` when the window stays open.
    Handed(Result<Report, String>, Kind),
    /// The clipboard was brought up to date with what is redacted now.
    /// The covered picture is on the clipboard, and whether it is in every file dragged out.
    Covered(Result<Report, String>, bool),
    /// A save finished on its worker thread.
    Saved(Finished),
    Pasted(Option<String>),
    /// The compositor's scale for the window.
    WindowScale(f32),
    CloseRequested,
    /// The compositor asked for a window or a popup to close.
    WindowClosing(window::Id),
    CloseSave,
    CloseDiscard,
    DialogCancel,
    DismissBanner,
    CloseToast(ToastId),
    /// The save chooser answered.
    SaveChosen(Result<Option<PathBuf>, String>),
    ToggleStyle,
    CloseMarkMenu,
    /// "Delete" in the menu of a mark.
    DeleteMark,
    Surface(cosmic::surface::Action<Message>),
    /// A command chosen from a menu or a button.
    Run(Cmd),
    Show(Drawer),
    CloseDrawer,
    OpenUrl(String),
    /// The file chooser answered.
    Chosen(Result<Option<PathBuf>, String>),
    /// A press on the drag button moved: the picture is made ready.
    DragBegin,
    /// The drag with this number has its file, and the portal's key for it.
    DragReady(u64, Option<Dragged>, Option<String>),
    /// The picture is on the pointer.
    DragStarted,
    /// The button went up before a drag began.
    DragEnd,
    /// The drag button was clicked.
    DragHint,
    /// Something was dropped on the window.
    Dropped(Given),
    /// A dropped picture's contents are in a file, or could not be written.
    DroppedSaved(Option<PathBuf>),
}

/// What hangs on the pointer once a drag starts.
pub struct Drag {
    pub file: PathBuf,
    pub key: Option<String>,
    pub looks: Handle,
}

/// Saves a dropped picture in the Pictures folder, so that it is the person's own file before it is opened.
fn save_dropped(
    save: impl FnOnce(&Path) -> std::io::Result<PathBuf> + Send + 'static,
) -> Task<Message> {
    let Some(folder) = Dirs::from_env().map(|d| d.pictures()) else {
        return Task::none();
    };
    cosmic::task::future(async move {
        let saved = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&folder)?;
            save(&folder)
        })
        .await;
        Message::DroppedSaved(saved.ok().and_then(Result::ok))
    })
}

/// What a hand-over was for.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    /// The window stays open afterwards.
    stays: bool,
    /// The picture is a copy the user made: remember it, so a later redaction can clear it.
    record: bool,
    /// A redacting save replaced the file, so the clipboard may hold what is now hidden.
    risky: bool,
}

/// A finished save on its way from the worker thread. The message must be `Clone`, so the result waits in a slot
/// that the first reader empties.
#[derive(Clone)]
pub struct Finished(Arc<Mutex<Option<SaveDone>>>);

impl std::fmt::Debug for Finished {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Finished")
    }
}

/// What happens when a save has finished.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    /// Copy the saved picture to the clipboard.
    Copy,
    /// Close the window.
    Close,
}

pub struct Flags {
    pub file: PathBuf,
}

/// The question before closing a window with marks that are not saved.
pub struct CloseQuestion {
    /// What Save does.
    pub body: String,
    /// The button with the keyboard, as an index into Discard, Cancel, Save.
    focus: usize,
}

pub struct App {
    core: Core,
    /// Device pixels per logical pixel from the compositor; the interface's own zoom comes on top.
    window_scale: f32,
    pub session: Option<Session>,
    pub open_error: Option<String>,
    pub handle: Option<Handle>,
    mods: Mods,
    /// Something that failed, until it is dismissed.
    pub banner: Option<String>,
    /// Results, which go away by themselves.
    pub toasts: Toasts<Message>,
    pub dialog: Option<CloseQuestion>,
    /// A save is running on another thread. The picture is not edited until it is done.
    saving: bool,
    /// What to do when the running save is done.
    then: Then,
    /// The running save has a redaction in it.
    saving_redaction: bool,
    /// The name the running save writes to, when it is not the opened file.
    saving_to: Option<PathBuf>,
    /// Digest of the opened file's bytes, to recognize it on the clipboard.
    opened: Option<u64>,
    /// Digests of copies this editor made while the picture had no redaction.
    copies: Vec<u64>,
    /// The marks of the copy that is on its way to the clipboard.
    copying: Option<Doc>,
    /// Digest of the picture this window last put on the clipboard, a save's included.
    placed: Option<u64>,
    /// The redactions the clipboard was last brought up to date with.
    covered: Vec<(Shape, Style)>,
    /// That is running now. One at a time, so an older picture never lands after a newer one.
    covering: bool,
    /// The running text read: its number, and the flag that cancels it.
    reading: Option<Reading>,
    reads_started: u32,
    pub narrow: bool,
    pub style_open: bool,
    /// Where the menu of the mark under the pointer is open, in the picture area.
    pub mark_menu: Option<cosmic::iced::Point>,
    pub two_rows: bool,
    drawer: Option<Drawer>,
    pub about: About,
    window_w: f32,
    pub menu_keys: std::collections::HashMap<widget::menu::KeyBind, Entry>,
    pub menus: Menus<Message>,
    /// A file chooser is open.
    choosing: bool,
    /// The drag that is ready to start.
    pub drag: Option<Drag>,
    /// Numbers the drags, so that a file made for a press that is over is not used.
    drags: u64,
    /// The files given out, which a later redaction covers too.
    dragged: Vec<PathBuf>,
    gate: ExitGate,
    /// ASTROGRAPH_EDITOR_TRACE is set: log pointer input (positions only).
    trace: bool,
}

pub fn run(file: PathBuf) -> i32 {
    let settings = cosmic::app::Settings::default()
        .size(Size::new(DEFAULT_WIDTH, 800.0))
        .size_limits(Limits::NONE.min_width(360.0).min_height(320.0))
        .exit_on_close(false);
    match cosmic::app::run::<App>(settings, Flags { file }) {
        Ok(()) => 0,
        Err(_) => {
            cosmic_ext_log::error!("window-stopped", "The window stopped on a fault");
            1
        }
    }
}

pub fn stamp() -> String {
    chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S%.3f")
        .to_string()
}

fn mods_of(m: Modifiers) -> Mods {
    Mods {
        ctrl: m.control(),
        shift: m.shift(),
        alt: m.alt(),
    }
}

fn is_space(key: &IcedKey) -> bool {
    matches!(key, IcedKey::Character(c) if c.as_str() == " ")
}

/// The editor's view of a key press, or `None` for keys it ignores.
fn key_of<'a>(key: &'a IcedKey, text: &'a Option<String>) -> Key<'a> {
    match key {
        IcedKey::Named(Named::Escape) => Key::Escape,
        IcedKey::Named(Named::Enter) => Key::Enter,
        IcedKey::Named(Named::Backspace) => Key::Backspace,
        IcedKey::Named(Named::Delete) => Key::Delete,
        IcedKey::Named(Named::ArrowLeft) => Key::Arrow(Motion::Left),
        IcedKey::Named(Named::ArrowRight) => Key::Arrow(Motion::Right),
        IcedKey::Named(Named::ArrowUp) => Key::Arrow(Motion::Up),
        IcedKey::Named(Named::ArrowDown) => Key::Arrow(Motion::Down),
        IcedKey::Named(Named::Home) => Key::Arrow(Motion::Home),
        IcedKey::Named(Named::End) => Key::Arrow(Motion::End),
        IcedKey::Named(Named::F1) => Key::F1,
        IcedKey::Character(c) => Key::Char {
            typed: text.as_deref().unwrap_or(""),
            letter: c
                .chars()
                .next()
                .map(|ch| ch.to_ascii_lowercase())
                .unwrap_or(' '),
        },
        _ => Key::Other,
    }
}

fn marker(name: &str) -> Option<PathBuf> {
    cosmic_ext_astrograph::settings::state_dir().map(|d| d.join(name))
}

/// True the first time it is asked: the marker file is written so the next time is false.
fn first_time(name: &str) -> bool {
    let Some(m) = marker(name) else { return false };
    if m.exists() {
        return false;
    }
    if let Some(dir) = m.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(m, b"");
    true
}

/// The editing aids and the area around the picture take the theme's accent and window background.
fn apply_theme(s: &mut Session, theme: &cosmic::cosmic_theme::Theme) {
    let rgb = |c: &cosmic::cosmic_theme::palette::Srgba| {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [q(c.red), q(c.green), q(c.blue)]
    };
    s.accent = rgb(&theme.accent_color());
    s.background = rgb(&theme.bg_color());
}

impl App {
    fn refresh(&mut self) {
        let scale = self.window_scale * self.core.scale_factor();
        if let Some(s) = &mut self.session {
            s.set_scale(scale);
            let (w, h, data) = s.frame();
            if self.trace {
                say!("{} frame {w}x{h} at scale {scale}", stamp());
            }
            self.handle = Some(Handle::from_rgba(w, h, data));
        }
    }

    /// Reads the text in the result, or in `area` of it, on a worker thread. A read already running is canceled.
    fn text_task(&mut self, area: Option<Rect>) -> Task<Message> {
        self.cancel_reading();
        let Some(s) = &self.session else {
            return Task::none();
        };
        let job = s.render_job();
        self.reads_started += 1;
        let number = self.reads_started;
        let reading = Reading::start(number, &s.doc);
        let cancel = reading.cancel_flag();
        self.reading = Some(reading);
        cosmic::task::future(async move {
            let result =
                tokio::task::spawn_blocking(move || crate::text::read(&job, area, &cancel))
                    .await
                    .unwrap_or_else(|e| Err(Fail::Ocr(ocr::Error::Failed(e.to_string()))));
            Message::TextRead(number, result)
        })
    }

    pub fn drawer_open(&self) -> bool {
        self.drawer.is_some()
    }

    /// Whether text is being read now.
    pub fn reading_text(&self) -> bool {
        self.reading.is_some()
    }

    fn cancel_reading(&mut self) {
        if let Some(r) = self.reading.take() {
            r.cancel();
        }
    }

    /// Cancels the read when the document is no longer the one it started on.
    fn drop_stale_reading(&mut self) -> Task<Message> {
        let (Some(r), Some(s)) = (&self.reading, &self.session) else {
            return Task::none();
        };
        if r.cancel_if_changed(&s.doc) {
            self.reading = None;
            return self.toast(fl!("stale-read"), false);
        }
        Task::none()
    }

    /// A read finished: its text is copied only if the document is still the one it was read from.
    fn text_read(&mut self, number: u32, result: Result<String, Fail>) -> Task<Message> {
        let (Some(r), Some(s)) = (&self.reading, &self.session) else {
            return Task::none();
        };
        match r.finish(number, &s.doc) {
            Finish::Ignore => Task::none(),
            Finish::Stale => {
                self.reading = None;
                self.toast(fl!("stale-read"), false)
            }
            Finish::Copy => {
                self.reading = None;
                if let Some(s) = &mut self.session {
                    s.grab = None;
                }
                if result.is_ok() {
                    self.gate.hand_started();
                }
                match result {
                    Ok(text) => cosmic::task::future(async move {
                        let result = tokio::task::spawn_blocking(move || {
                            crate::holders::hand_over_text_within_limit(text, true)
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r);
                        Message::TextHanded(result)
                    }),
                    Err(Fail::Ocr(ocr::Error::NoText)) => self.toast(fl!("no-text-found"), false),
                    Err(e) => {
                        self.banner(match e {
                            Fail::OutsidePicture => fl!("outside-picture"),
                            Fail::Ocr(e) => cosmic_ext_astrograph::words::ocr_error(&e),
                        });
                        Task::none()
                    }
                }
            }
        }
    }

    fn text_handed(&mut self, result: Result<Report, String>) -> Task<Message> {
        let placed = match &result {
            Ok(report) => {
                for f in &report.failures {
                    cosmic_ext_log::debug!("clipboard", "clipboard: {f}");
                }
                matches!(report.placed, Placed::Service | Placed::Local)
            }
            Err(e) => {
                cosmic_ext_log::error!(
                    "clipboard-failed",
                    "The picture could not be put on the clipboard: {e}"
                );
                false
            }
        };
        if placed && let Ok(report) = &result {
            remember_copy(&mut self.copies, report.digest, true);
            self.toast(fl!("text-copied"), false)
        } else {
            self.banner(fl!("text-not-copied"));
            Task::none()
        }
    }

    /// Ends the process, or, while a picture or text is still going to the clipboard, does so when that answers.
    fn quit(&mut self) -> Task<Message> {
        self.cancel_reading();
        if self.gate.ask() {
            self.end();
        }
        Task::none()
    }

    fn end(&self) -> ! {
        if std::env::var_os("ASTROGRAPH_EDITOR_PERF").is_some()
            && let Some((n, p50, p95, max)) = redraw_summary()
        {
            say!(
                "{} redraw n={n} p50={p50:.2}ms p95={p95:.2}ms max={max:.2}ms",
                stamp()
            );
        }
        leave()
    }

    /// Says that something failed. It stays until dismissed.
    fn banner(&mut self, text: impl Into<String>) {
        self.banner = Some(text.into());
    }

    /// Says what was done, for a few seconds, or longer when there is something to read.
    fn toast(&mut self, text: impl Into<String>, long: bool) -> Task<Message> {
        let toast = Toast::new(text);
        let toast = if long {
            toast.duration(cosmic::widget::toaster::Duration::Long)
        } else {
            toast
        };
        self.toasts.push(toast).map(cosmic::Action::App)
    }

    /// Asks whether to save the marks before the window closes. The keyboard starts on Save.
    fn ask_to_close(&mut self) -> Task<Message> {
        let Some(s) = &self.session else {
            return Task::none();
        };
        let body = match s.save_target() {
            Ok((target, new_file)) => words::close_body(&s.path, &target, new_file),
            Err(e) => words::save_error(&e),
        };
        self.style_open = false;
        self.dialog = Some(CloseQuestion { body, focus: 2 });
        cosmic::widget::button::focus(CLOSE_SAVE.clone())
    }

    /// Draws and encodes the picture as it is now off the window's thread, then puts it on the clipboard.
    fn copy_task(&mut self) -> Task<Message> {
        let Some(s) = &self.session else {
            return Task::none();
        };
        let job = s.render_job();
        self.copying = Some(s.result_doc());
        self.gate.hand_started();
        let kind = Kind {
            stays: true,
            record: true,
            risky: false,
        };
        cosmic::task::future(async move {
            let result = tokio::task::spawn_blocking(move || {
                let png = job.png().map_err(|e| e.to_string())?;
                hand_over_within_limit(Some(png), true, Vec::new())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            Message::Handed(result, kind)
        })
    }

    /// Hands `png` to the clipboard. `replaced` are the digests of the pictures a redaction just hid; the clipboard
    /// is emptied of them when the picture cannot be placed. `stays` is false when the window closes afterwards.
    fn hand_task(png: Option<Vec<u8>>, stays: bool, replaced: Vec<u64>) -> Task<Message> {
        let kind = Kind {
            stays,
            record: false,
            risky: !replaced.is_empty(),
        };
        cosmic::task::future(async move {
            let result =
                tokio::task::spawn_blocking(move || hand_over_within_limit(png, stays, replaced))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
            Message::Handed(result, kind)
        })
    }

    /// Starts saving over the original, or to `to`, on a worker thread.
    fn start_save(&mut self, to: Option<PathBuf>, replace: bool, then: Then) -> Task<Message> {
        if self.saving {
            return Task::none();
        }
        // A read still running would put its text over the saved picture.
        self.cancel_reading();
        self.banner = None;
        let Some(s) = &mut self.session else {
            return Task::none();
        };
        let redacted = s.has_redaction();
        match s.begin_save(to.clone(), replace, true) {
            Ok(job) => {
                self.saving = true;
                self.then = then;
                self.saving_redaction = redacted;
                self.saving_to = to;
                cosmic::task::future(async move {
                    let done = tokio::task::spawn_blocking(move || job.run())
                        .await
                        .unwrap_or_else(|e| {
                            SaveDone(Err(SaveError::Other(format!("the save stopped: {e}"))))
                        });
                    Message::Saved(Finished(Arc::new(Mutex::new(Some(done)))))
                })
            }
            Err(e) => {
                self.banner(words::save_error(&e));
                Task::none()
            }
        }
    }

    /// Takes in a save that finished on the worker thread.
    fn saved(&mut self, done: SaveDone) -> Task<Message> {
        self.saving = false;
        self.saving_to = None;
        let then = self.then;
        let redacted = self.saving_redaction;
        let before = self.opened;
        let Some(s) = &mut self.session else {
            return Task::none();
        };
        let mut done = done;
        let (png, took) = match &mut done.0 {
            Ok(saved) => (saved.png.take(), Some(saved.took)),
            Err(_) => (None, None),
        };
        match s.finish_save(done) {
            Ok(path) => {
                let outcome = s.outcome();
                let (w, h) = (s.picture().width, s.picture().height);
                if outcome.replaced_original
                    && let Some(cache) = thumbnails::cache_home()
                {
                    thumbnails::forget(&path, &cache);
                }
                let first_save = first_time("editor-notice-seen");
                let first_redaction = redacted && first_time("editor-redaction-notice-seen");
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let note = save_note(outcome, redacted, first_save, first_redaction);
                if let Some(t) = took {
                    cosmic_ext_log::debug!(
                        "timing",
                        "saved {w}x{h}: draw {:?}, encode {:?}, write {:?}",
                        t.render,
                        t.encode,
                        t.write
                    );
                }
                let said = self.toast(words::save_note(&note, &name), note.important);
                self.core.set_header_title(name);
                // The clipboard may still hold the file as it was: that is what a redaction must not leave there.
                let replaced =
                    digests_to_clear(before, &self.copies, redacted, outcome.replaced_original);
                if !replaced.is_empty() {
                    self.copies.clear();
                }
                if outcome.replaced_original {
                    self.opened = png.as_deref().map(io::digest);
                }
                self.gate.hand_started();
                Task::batch([said, Self::hand_task(png, then == Then::Copy, replaced)])
            }
            Err(e) => {
                self.banner(words::save_error(&e));
                Task::none()
            }
        }
    }

    /// A picture was handed to the clipboard, or that failed. A closing window goes either way.
    fn handed(&mut self, result: Result<Report, String>, kind: Kind) -> Task<Message> {
        let stays = kind.stays;
        let placed = match &result {
            Ok(report) => {
                for f in &report.failures {
                    cosmic_ext_log::debug!("clipboard", "clipboard: {f}");
                }
                cosmic_ext_log::debug!("clipboard", "clipboard: {:?}", report.placed);
                matches!(report.placed, Placed::Service | Placed::Local)
            }
            Err(e) => {
                cosmic_ext_log::error!(
                    "clipboard-failed",
                    "The picture could not be put on the clipboard: {e}"
                );
                false
            }
        };
        if placed && let Ok(report) = &result {
            self.placed = report.digest.or(self.placed);
            remember_copy(&mut self.copies, report.digest, kind.record);
        }
        if kind.record {
            // Only the service's clipboard outlives the window.
            let held = matches!(&result, Ok(r) if r.placed == Placed::Service);
            let copy = self.copying.take().filter(|_| held);
            if let Some(s) = &mut self.session {
                s.set_copied(copy);
            }
        }
        if !stays {
            if closing(&result, kind.risky) == Closing::Quit {
                return self.quit();
            }
            self.gate.call_off();
            self.banner(fl!("cover-failed-closing"));
            return Task::none();
        }
        if !placed {
            self.banner(fl!("picture-not-copied"));
        } else if kind.record {
            // A save's own hand-over says nothing: the save already has.
            return self.toast(fl!("copied"), false);
        }
        Task::none()
    }

    /// Every picture is on the clipboard from the moment it is taken. When what is redacted changes and the
    /// clipboard still holds this picture as it was, the picture as it is now takes its place. Removing the last
    /// redaction changes nothing there: only Copy and Save put uncovered pixels on the clipboard.
    fn cover_task(&mut self) -> Task<Message> {
        if self.covering {
            return Task::none();
        }
        let Some(s) = &self.session else {
            return Task::none();
        };
        let Some(now) = s.redactions().filter(|now| *now != self.covered) else {
            return Task::none();
        };
        self.covered = now;
        if self.covered.is_empty() {
            return Task::none();
        }
        let job = s.render_job();
        let ours: Vec<u64> = self
            .opened
            .iter()
            .chain(&self.placed)
            .chain(&self.copies)
            .copied()
            .collect();
        let stays = !self.gate.asked();
        if let Some(s) = &mut self.session {
            // The covered picture takes the place of whatever was copied.
            s.set_copied(None);
        }
        self.covering = true;
        self.gate.hand_started();
        let dragged = self.dragged.clone();
        cosmic::task::future(async move {
            let none_dragged = dragged.is_empty();
            tokio::task::spawn_blocking(move || {
                let png = match job.png() {
                    Ok(png) => png,
                    Err(e) => return Message::Covered(Err(e.to_string()), dragged.is_empty()),
                };
                let files = dragged::cover(&dragged, &png);
                if let Err(e) = &files {
                    cosmic_ext_log::error!(
                        "drag-not-covered",
                        "A dragged file could not be covered: {:?}",
                        e.kind()
                    );
                }
                Message::Covered(cover_within_limit(png, stays, ours), files.is_ok())
            })
            .await
            .unwrap_or_else(|e| Message::Covered(Err(e.to_string()), none_dragged))
        })
    }

    fn covered(&mut self, result: Result<Report, String>, files: bool) {
        self.covering = false;
        let unsafe_now = match &result {
            Ok(report) => {
                for f in &report.failures {
                    cosmic_ext_log::debug!("clipboard", "clipboard: {f}");
                }
                cosmic_ext_log::debug!("clipboard", "clipboard, covering: {:?}", report.placed);
                if matches!(report.placed, Placed::Service | Placed::Local) {
                    self.placed = report.digest.or(self.placed);
                    remember_copy(&mut self.copies, report.digest, true);
                }
                report.placed == Placed::Unsafe
            }
            Err(e) => {
                cosmic_ext_log::error!(
                    "clipboard-failed",
                    "The picture could not be put on the clipboard: {e}"
                );
                true
            }
        };
        match (unsafe_now, files) {
            (_, false) => self.banner(fl!("cover-failed-dragged")),
            (true, true) => self.banner(fl!("cover-failed")),
            (false, true) => {}
        }
    }

    fn cmd(&mut self, cmd: Cmd) -> Task<Message> {
        match cmd {
            Cmd::Copy => {
                self.cancel_reading();
                self.copy_task()
            }
            Cmd::CopyText => self.text_task(None),
            Cmd::Paste => {
                cosmic::iced::clipboard::read().map(|t| cosmic::Action::App(Message::Pasted(t)))
            }
            Cmd::Save => self.start_save(None, false, Then::Copy),
            Cmd::SaveAs => self.save_as(),
            Cmd::Open => self.open_another(),
            Cmd::Close => cosmic::task::message(Message::CloseRequested),
            Cmd::Shortcuts => {
                self.show(Drawer::Keys);
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Runs a command from a menu or a button, as its key would.
    fn run_command(&mut self, cmd: Cmd) -> Task<Message> {
        match (&mut self.session, cmd) {
            (Some(s), cmd) => match s.apply(cmd) {
                Some(outward) => self.cmd(outward),
                None => Task::none(),
            },
            (None, cmd @ (Cmd::Open | Cmd::Close | Cmd::Shortcuts)) => self.cmd(cmd),
            (None, _) => Task::none(),
        }
    }

    /// Opens the drawer on `what`, or closes it when it already shows that.
    fn show(&mut self, what: Drawer) {
        self.drawer = (self.drawer != Some(what)).then_some(what);
    }

    /// Asks for another picture. It opens in a window of its own, so this one's marks are never at risk.
    fn open_another(&mut self) -> Task<Message> {
        self.ask_chooser(Message::Chosen, || {
            portal::choose_file(&fl!("open-picture-title"), CHOOSER_LIMIT)
        })
    }

    /// Runs a file chooser, one at a time, and hands its answer to `then`.
    fn ask_chooser(
        &mut self,
        then: fn(Result<Option<PathBuf>, String>) -> Message,
        ask: impl FnOnce() -> Result<Option<PathBuf>, String> + Send + 'static,
    ) -> Task<Message> {
        if std::mem::replace(&mut self.choosing, true) {
            return Task::none();
        }
        // A thread of its own: the runtime waits for its blocking tasks when the window closes, and the dialog may
        // stay open for as long as the user likes.
        let (answer, answered) = cosmic::iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = answer.send(ask());
        });
        cosmic::task::future(async move {
            let result = answered
                .await
                .unwrap_or_else(|_| Err("the chooser's thread ended".to_owned()));
            then(result)
        })
    }

    /// Asks the system's chooser where to save.
    fn save_as(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else {
            return Task::none();
        };
        s.finish_drag();
        s.finish_text();
        let Ok((target, _)) = s.save_target() else {
            return Task::none();
        };
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = std::path::absolute(&target)
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_default();
        self.ask_chooser(Message::SaveChosen, move || {
            portal::save_file(&fl!("save-as-title"), &name, &folder, CHOOSER_LIMIT)
        })
    }

    fn save_chosen(&mut self, result: Result<Option<PathBuf>, String>) -> Task<Message> {
        self.choosing = false;
        match result {
            Ok(Some(picked)) => {
                match io::picked_target(&picked, |p| p.symlink_metadata().is_ok()) {
                    Some((path, replace)) => {
                        return self.start_save(Some(path), replace, Then::Copy);
                    }
                    None => self.banner(words::save_error(&SaveError::BadName)),
                }
            }
            Ok(None) => {}
            Err(_) => {
                cosmic_ext_log::error!("file-chooser-failed", "The file chooser failed");
                self.banner(fl!("no-chooser"));
            }
        }
        Task::none()
    }

    fn open_window(&mut self, path: &std::path::Path) {
        if let Err(e) = start_editor(path) {
            cosmic_ext_log::error!(
                "window-start-failed",
                "Another window did not start: {:?}",
                e.kind()
            );
            self.banner(fl!("window-not-started"));
        }
    }

    /// Writes the picture as it is now to a file of its own, off the window's thread.
    fn drag_begin(&mut self) -> Task<Message> {
        self.drags += 1;
        self.drag = None;
        let (Some(s), Some(root)) = (&mut self.session, dragged::folder()) else {
            return Task::none();
        };
        s.finish_drag();
        s.finish_text();
        let (job, opened, number) = (s.render_job(), s.path.clone(), self.drags);
        cosmic::task::future(async move {
            let made = tokio::task::spawn_blocking(move || dragged::write(&job, &root, &opened))
                .await
                .map_err(std::io::Error::other)
                .and_then(|r| r);
            made.map_err(|e| {
                cosmic_ext_log::error!(
                    "drag-failed",
                    "The picture could not be made ready to drag: {:?}",
                    e.kind()
                );
            })
            .ok()
        })
        .then(move |made: cosmic::Action<Option<Dragged>>| {
            let cosmic::Action::App(made) = made else {
                return Task::none();
            };
            let files = made.iter().map(|d| d.file.clone()).collect();
            portal_key(files)
                .map(move |key| cosmic::Action::App(Message::DragReady(number, made.clone(), key)))
        })
    }

    fn drag_ready(&mut self, number: u64, made: Option<Dragged>, key: Option<String>) {
        let Some(made) = made else {
            self.banner(fl!("drag-failed"));
            return;
        };
        if number != self.drags {
            dragged::discard(&made.file);
            return;
        }
        let (w, h, pixels) = made.looks;
        self.drag = Some(Drag {
            file: made.file,
            key,
            looks: Handle::from_rgba(w, h, pixels),
        });
    }

    /// What is on the pointer, once there is something to give.
    pub fn drag_load(&self) -> Option<Load> {
        let drag = self.drag.as_ref()?;
        let name = drag.file.file_name()?.to_string_lossy().into_owned();
        Some(
            Load::new(name.clone())
                .looks(drag.looks.clone())
                .portal(drag.key.clone())
                .files(std::slice::from_ref(&drag.file))
                .named_file(&drag.file)
                .own_file("image/png", &drag.file)
                .text(name)
                .own(OWN_DRAG, "1"),
        )
    }

    /// Opens what was dropped, as "Open another picture" does: in a window of its own.
    fn dropped(&mut self, given: Given) -> Task<Message> {
        match given {
            Given::Files(paths) => {
                let pictures: Vec<_> = paths.iter().filter(|p| dragged::is_picture(p)).collect();
                if pictures.is_empty() {
                    self.banner(fl!("only-pictures"));
                }
                let mut saving = Vec::new();
                for path in pictures.into_iter().take(MOST_DROPPED) {
                    if dragged::is_passing(path) {
                        let path = path.clone();
                        saving.push(save_dropped(move |folder| {
                            let text = |s: Option<&std::ffi::OsStr>| {
                                s.map(|s| s.to_string_lossy().into_owned())
                            };
                            let ext = text(path.extension()).unwrap_or_else(|| "png".into());
                            let bytes = std::fs::read(&path)?;
                            transfer::save(folder, text(path.file_stem()).as_deref(), &ext, &bytes)
                        }));
                    } else {
                        self.open_window(path);
                    }
                }
                return Task::batch(saving);
            }
            Given::File { stem, ext, bytes } if ext != "pdf" && ext != "bmp" => {
                return save_dropped(move |folder| {
                    transfer::save(folder, stem.as_deref(), ext, &bytes)
                });
            }
            _ => self.banner(fl!("only-pictures")),
        }
        Task::none()
    }

    fn chosen(&mut self, result: Result<Option<PathBuf>, String>) {
        self.choosing = false;
        match result {
            Ok(Some(path)) => self.open_window(&path),
            Ok(None) => {}
            Err(_) => {
                cosmic_ext_log::error!("file-chooser-failed", "The file chooser failed");
                self.banner(fl!("no-chooser"));
            }
        }
    }

    fn on_key(
        &mut self,
        key: IcedKey,
        modifiers: Modifiers,
        text: Option<String>,
    ) -> Task<Message> {
        let mods = mods_of(modifiers);
        self.mods = mods;
        // Tab stays among the buttons of the question while it is up.
        if matches!(key, IcedKey::Named(Named::Tab))
            && let Some(q) = &mut self.dialog
        {
            q.focus = (q.focus + if mods.shift { 2 } else { 1 }) % 3;
            let id = [&CLOSE_DISCARD, &CLOSE_CANCEL, &CLOSE_SAVE][q.focus];
            return cosmic::widget::button::focus((*id).clone());
        }
        // Tab walks the buttons of the window. Not while typing: the next Enter would press one.
        if matches!(key, IcedKey::Named(Named::Tab)) {
            if self.session.as_ref().is_some_and(|s| s.editing_text()) {
                return Task::none();
            }
            return if mods.shift {
                cosmic::iced::widget::operation::focus_previous()
            } else {
                cosmic::iced::widget::operation::focus_next()
            };
        }
        let escape = matches!(key, IcedKey::Named(Named::Escape));
        // A menu that takes Escape itself never gets here: captured keys are not passed on.
        if escape && self.menus.escape(false) {
            return Task::none();
        }
        if self.dialog.is_some() {
            if escape {
                self.dialog = None;
            } else if matches!(key, IcedKey::Named(Named::Enter)) {
                // A focused button takes Enter itself; this is for when the focus is nowhere.
                return cosmic::task::message(Message::CloseSave);
            }
            return Task::none();
        }
        if self.mark_menu.take().is_some() && escape {
            return Task::none();
        }
        if escape && self.style_open {
            self.style_open = false;
            return Task::none();
        }
        if escape && self.drawer.is_some() {
            self.drawer = None;
            return Task::none();
        }
        if is_space(&key)
            && let Some(s) = &mut self.session
            && !s.editing_text()
        {
            s.hand = true;
            return Task::none();
        }
        let k = key_of(&key, &text);
        let Some(session) = &mut self.session else {
            // With no picture open, only the keys that need none work.
            return cosmic_ext_astrograph::editor::keys::route(false, mods, k)
                .into_iter()
                .next()
                .map_or_else(Task::none, |c| self.run_command(c));
        };
        let outward = session.key(mods, k);
        let mut tasks = Vec::new();
        for cmd in outward {
            tasks.push(self.cmd(cmd));
        }
        Task::batch(tasks)
    }
}

impl Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        vec![help::menu_bar(self)]
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        self.menus.closed(id);
        Some(Message::WindowClosing(id))
    }

    fn init(mut core: Core, flags: Flags) -> (Self, Task<Message>) {
        let name = flags
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        core.set_header_title(name);
        core.set_keyboard_nav(false);
        // The app has no navigation bar. libcosmic keeps 15 px at the left for one, even an empty one.
        core.nav_bar_set_toggled(false);
        let (session, open_error) = match (io::open(&flags.file), Text::load(None)) {
            (Ok(pic), Ok(font)) => {
                cosmic_ext_log::debug!("opened", "opened {}x{}", pic.width, pic.height);
                let mut s = Session::new(pic, flags.file.clone(), font);
                apply_theme(&mut s, cosmic::theme::active().cosmic());
                (Some(s), None)
            }
            (Err(e), _) => {
                cosmic_ext_log::error!("open-failed", "open failed");
                (None, Some(words::open_error(&e)))
            }
            (_, Err(e)) => (None, Some(fl!("no-font", why = e.to_string()))),
        };
        let (menus, menu_actions) = Menus::new("astrograph-menu");
        let app = App {
            core,
            window_scale: 1.0,
            session,
            open_error,
            handle: None,
            mods: Mods::default(),
            banner: None,
            toasts: Toasts::new(Message::CloseToast),
            dialog: None,
            saving: false,
            then: Then::Copy,
            saving_redaction: false,
            saving_to: None,
            copies: Vec::new(),
            placed: None,
            copying: None,
            covered: Vec::new(),
            covering: false,
            reading: None,
            reads_started: 0,
            opened: std::fs::read(&flags.file).ok().map(|b| io::digest(&b)),
            narrow: false,
            style_open: false,
            mark_menu: None,
            two_rows: false,
            drawer: None,
            about: help::about(),
            window_w: DEFAULT_WIDTH,
            menu_keys: help::menu_keys(),
            menus,
            choosing: false,
            drag: None,
            drags: 0,
            dragged: Vec::new(),
            gate: ExitGate::default(),
            trace: std::env::var_os("ASTROGRAPH_EDITOR_TRACE").is_some(),
        };
        let task = if app.session.is_none() {
            cosmic::widget::button::focus(OPEN_ANOTHER.clone())
        } else {
            Task::none()
        };
        (app, Task::batch([menu_actions, task]))
    }

    fn system_theme_update(
        &mut self,
        _keys: &[&'static str],
        new_theme: &cosmic::cosmic_theme::Theme,
    ) -> Task<Message> {
        if let Some(s) = &mut self.session {
            apply_theme(s, new_theme);
        }
        self.refresh();
        Task::none()
    }

    fn on_window_resize(&mut self, id: window::Id, width: f32, _height: f32) {
        // A menu's popup has a size of its own.
        if Some(id) != self.core.main_window_id() {
            return;
        }
        self.window_w = width;
        // The toolbar's buttons grow with the density, and so do the widths it needs.
        let button = 16.0 + 2.0 * f32::from(cosmic::theme::spacing().space_xxs);
        let grown = (button / 32.0).max(1.0);
        self.narrow = width < NARROW * grown;
        self.two_rows = width < TWO_ROWS * grown;
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::CloseRequested)
    }

    fn subscription(&self) -> Subscription<Message> {
        event::listen_with(|e, status, _| match e {
            IcedEvent::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) => {
                // Keys a focused button took are not ours.
                let taken = status == event::Status::Captured;
                (!taken).then(|| Message::Key {
                    key,
                    modifiers,
                    text: text.map(|t| t.to_string()),
                })
            }
            IcedEvent::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Mods(m)),
            IcedEvent::Keyboard(keyboard::Event::KeyReleased { key, .. }) if is_space(&key) => {
                Some(Message::HandOff)
            }
            IcedEvent::Window(window::Event::Unfocused) => Some(Message::HandOff),
            // The desktop's own way to close a window (Super+Q).
            IcedEvent::Window(window::Event::CloseRequested) => Some(Message::CloseRequested),
            _ => None,
        })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let mut task = Task::none();
        if (self.saving || self.gate.asked()) && !handled_while_saving(&message) {
            return Task::none();
        }
        match message {
            Message::Input(i) => {
                if self.trace {
                    say!("{} input {i:?}", stamp());
                }
                if let (Some(s), None) = (&mut self.session, &self.dialog) {
                    let m = self.mods;
                    match i {
                        Input::Resized(sz) => {
                            s.resize(sz.width, sz.height);
                            if let Some(id) = self.core.main_window_id() {
                                task = cosmic::iced::window::scale_factor(id)
                                    .map(|f| cosmic::Action::App(Message::WindowScale(f)));
                            }
                        }
                        Input::Press(p, Button::Right) => {
                            self.mark_menu = s.select_at(p.x, p.y).then_some(p);
                        }
                        Input::Press(p, b) => {
                            self.mark_menu = None;
                            s.press(p.x, p.y, b);
                        }
                        Input::Move(p) => s.motion(p.x, p.y, m),
                        Input::Release(p, b) => s.release_button(p.x, p.y, m, b),
                        // Ctrl zooms; alone, the picture moves, and Shift turns a wheel sideways.
                        Input::Wheel(p, by) if m.ctrl => s.wheel(p.x, p.y, by.y / LINE),
                        Input::Wheel(_, by) if m.shift && by.x == 0.0 => s.scroll(by.y, 0.0),
                        Input::Wheel(_, by) => s.scroll(by.x, by.y),
                    }
                    if let Some(area) = s.take_text_request() {
                        task = self.text_task(Some(area));
                    }
                }
            }
            Message::Key {
                key,
                modifiers,
                text,
            } => {
                if self.trace {
                    say!(
                        "{} key {key:?} ctrl={} shift={}",
                        stamp(),
                        modifiers.control(),
                        modifiers.shift()
                    );
                }
                task = self.on_key(key, modifiers, text)
            }
            Message::Mods(m) => self.mods = mods_of(m),
            Message::HandOff => {
                if let Some(s) = &mut self.session {
                    s.hand = false;
                }
            }
            Message::Tool(t) => {
                if let Some(s) = &mut self.session {
                    s.set_tool(t);
                }
            }
            Message::Color(c) => self.restyle(|s| s.color = c),
            Message::Thickness(v) => self.restyle(|s| s.thickness = v),
            Message::TextSize(v) => self.restyle(|s| s.text_size = v),
            Message::Redact(r) => self.restyle(|s| s.redact = r),
            Message::ApplyCrop => {
                if let Some(s) = &mut self.session {
                    s.apply_crop();
                }
            }
            Message::ShowInFiles => {
                if let Some(s) = &self.session {
                    let file = s.path.clone();
                    // Waits for the file manager; not on this thread.
                    std::thread::spawn(move || {
                        if let Err(e) = cosmic_ext_astrograph::reveal::show(&file) {
                            cosmic_ext_log::error!(
                                "show-folder-failed",
                                "The folder could not be shown: {:?}",
                                e.kind()
                            );
                        }
                    });
                }
            }
            Message::CancelCrop => {
                if let Some(s) = &mut self.session {
                    s.cancel_crop();
                }
            }
            Message::Undo => {
                if let Some(s) = &mut self.session {
                    s.undo();
                }
            }
            Message::Redo => {
                if let Some(s) = &mut self.session {
                    s.redo();
                }
            }
            Message::Copy => task = self.cmd(Cmd::Copy),
            Message::TextRead(number, result) => task = self.text_read(number, result),
            Message::TextHanded(result) => {
                self.gate.hand_done();
                task = self.text_handed(result);
            }
            Message::Save => task = self.cmd(Cmd::Save),
            Message::SaveChosen(result) => task = self.save_chosen(result),
            Message::CloseToast(id) => self.toasts.remove(id),
            Message::Saved(Finished(slot)) => {
                let done = slot.lock().ok().and_then(|mut s| s.take());
                if let Some(done) = done {
                    task = self.saved(done);
                }
            }
            Message::WindowScale(f) => {
                if self.trace {
                    say!("{} window scale {f}", stamp());
                }
                self.window_scale = f;
            }
            Message::Pasted(text) => {
                if let (Some(s), Some(t)) = (self.session.as_mut(), text) {
                    s.paste(&t);
                }
            }
            Message::Handed(result, kind) => {
                self.gate.hand_done();
                task = self.handed(result, kind);
            }
            Message::Covered(result, files) => {
                self.gate.hand_done();
                self.covered(result, files);
            }
            Message::CloseRequested => {
                if let Some(s) = &mut self.session {
                    s.finish_drag();
                    s.finish_text();
                }
                if self.session.as_ref().is_some_and(|s| s.lost_on_close()) {
                    task = self.ask_to_close();
                } else {
                    task = self.quit();
                }
            }
            Message::WindowClosing(id) => {
                // Menu popups close through here too; only the window itself ends the editor.
                if Some(id) == self.core.main_window_id() {
                    task = cosmic::task::message(Message::CloseRequested);
                }
            }
            Message::Surface(a) => {
                self.menus.send(a);
                return Task::none();
            }
            Message::Run(cmd) => task = self.run_command(cmd),
            Message::Show(what) => self.show(what),
            Message::CloseDrawer => {
                self.drawer = None;
            }
            Message::OpenUrl(url) => {
                if let Err(e) = start("xdg-open", [url.as_str()]) {
                    cosmic_ext_log::error!(
                        "web-page-failed",
                        "The web page could not be opened: {:?}",
                        e.kind()
                    );
                    self.banner(fl!("no-browser", url = url));
                }
            }
            Message::Chosen(result) => self.chosen(result),
            Message::DragBegin => task = self.drag_begin(),
            Message::DragReady(number, made, key) => self.drag_ready(number, made, key),
            Message::DragStarted => {
                if let Some(drag) = self.drag.take() {
                    self.dragged.push(drag.file);
                }
            }
            Message::DragEnd => {
                self.drags += 1;
                if let Some(drag) = self.drag.take() {
                    dragged::discard(&drag.file);
                }
            }
            Message::DragHint => task = self.toast(fl!("tip-drag"), false),
            Message::Dropped(given) => task = self.dropped(given),
            Message::DroppedSaved(Some(path)) => self.open_window(&path),
            Message::DroppedSaved(None) => self.banner(fl!("drop-not-saved")),
            Message::CloseSave => {
                self.dialog = None;
                task = self.start_save(None, false, Then::Close);
            }
            Message::CloseDiscard => task = self.quit(),
            Message::DialogCancel => self.dialog = None,
            Message::DismissBanner => self.banner = None,
            Message::ToggleStyle => self.style_open = !self.style_open,
            Message::CloseMarkMenu => self.mark_menu = None,
            Message::DeleteMark => {
                self.mark_menu = None;
                if let Some(s) = &mut self.session {
                    s.delete_selected();
                }
            }
        }
        // Before the exit: a redaction changed while the last one was being placed still goes out.
        let cover = self.cover_task();
        if self.gate.ready() {
            self.end();
        }
        let stale = self.drop_stale_reading();
        self.refresh();
        Task::batch([task, cover, stale])
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        panel::dialog(self)
    }

    fn view(&self) -> Element<'_, Message> {
        drawer::with(
            panel::content(self),
            self.drawer.map(|d| help::drawer(self, d)),
            drawer::place(self.window_w, BESIDE_DRAWER),
        )
    }
}

impl App {
    fn restyle(&mut self, change: impl Fn(&mut cosmic_ext_astrograph::editor::marks::Style)) {
        if let Some(s) = &mut self.session {
            s.restyle(change);
        }
    }
}

/// Whether `message` is acted on while a save runs or the window is closing. The picture is not edited then: it is
/// about to be replaced by the saved one, or to be gone.
fn handled_while_saving(message: &Message) -> bool {
    matches!(
        message,
        Message::Saved(_)
            | Message::Mods(_)
            | Message::HandOff
            | Message::WindowScale(_)
            | Message::Handed(..)
            | Message::Covered(..)
            | Message::TextRead(..)
            | Message::TextHanded(..)
            | Message::DismissBanner
            | Message::Chosen(_)
            | Message::DragReady(..)
            | Message::DragStarted
            | Message::DragEnd
            | Message::Dropped(_)
            | Message::DroppedSaved(_)
            | Message::CloseToast(_)
            | Message::Surface(_)
            | Message::Input(Input::Resized(_))
    )
}

/// Starts `program` and collects it when it ends.
pub fn start<A: AsRef<std::ffi::OsStr>>(
    program: impl AsRef<std::ffi::OsStr>,
    args: impl IntoIterator<Item = A>,
) -> std::io::Result<()> {
    let mut child = std::process::Command::new(program).args(args).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn start_editor(file: &std::path::Path) -> std::io::Result<()> {
    start(std::env::current_exe()?, [file])
}

/// The picture area for `panel`.
pub fn surface(app: &App) -> Element<'_, Message> {
    let image = widget::image(
        app.handle
            .clone()
            .unwrap_or_else(|| Handle::from_rgba(1, 1, vec![0, 0, 0, 0])),
    )
    .content_fit(cosmic::iced::ContentFit::Fill)
    .filter_method(cosmic::iced::widget::image::FilterMethod::Nearest)
    .width(cosmic::iced::Length::Fill)
    .height(cosmic::iced::Length::Fill);
    let hand = app.session.as_ref().is_some_and(|s| s.hand);
    let picture = Surface::new(image, Message::Input, hand);
    let Some(at) = app.mark_menu else {
        return picture.into();
    };
    let menu =
        widget::container(widget::button::standard(fl!("delete")).on_press(Message::DeleteMark))
            .padding(cosmic::theme::spacing().space_xxxs)
            .class(cosmic::theme::Container::Dialog(false));
    widget::popover(picture)
        .position(widget::popover::Position::Point(at))
        .popup(menu)
        .on_close(Message::CloseMarkMenu)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_holds_back_edits_but_not_answers_that_come_once() {
        assert!(!handled_while_saving(&Message::Undo));
        assert!(!handled_while_saving(&Message::Run(Cmd::Undo)));
        // Dropping these would lose the picked file and block Open, or leave a menu on screen.
        assert!(handled_while_saving(&Message::Chosen(Ok(None))));
        assert!(handled_while_saving(&Message::Surface(
            cosmic::surface::action::destroy_popup(window::Id::unique())
        )));
    }
}
