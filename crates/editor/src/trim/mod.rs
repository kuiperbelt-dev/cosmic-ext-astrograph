//! The trim window: cuts the ends off a recording, or makes an animated picture of a part of it.

mod eye;
mod strip;
mod view;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cosmic::app::{Core, Task};
use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::event::{self, Event as IcedEvent};
use cosmic::iced::futures::StreamExt;
use cosmic::iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};
use cosmic::iced::widget::image::Handle;
use cosmic::iced::{Limits, Size, Subscription, keyboard, window};
use cosmic::widget::toaster::{Toast, ToastId, Toasts};
use cosmic::widget::{self, about::About};
use cosmic::{Application, Element};
use cosmic_ext_astrograph::editor::io::FileStamp;
use cosmic_ext_astrograph::naming::Dirs;
use cosmic_ext_astrograph::portal;
use cosmic_ext_astrograph::record::trim::{self, Fault, Gif, Part, To, Work};
use cosmic_ext_parts::menus::Menus;
use record_link::Look;

use crate::app::{APP_ID, CLOSE_SAVE, start};
use crate::exit::leave;
use crate::help;
use eye::{Eye, Picture, Sight};
use strip::{End, Input, Scale};

const SECOND: u64 = 1_000_000_000;
/// The least that is kept.
const SHORTEST: u64 = SECOND / 10;
/// A handle held still for this long spreads the timeline out around it.
const HOLD: Duration = Duration::from_millis(600);
/// Within this many pixels a handle is held still.
const STILL: f32 = 3.0;
/// The bubble's picture, in logical pixels.
pub const BUBBLE: (f32, f32) = (224.0, 140.0);
/// What the window has beside the large picture.
const AROUND: f32 = 190.0;
const CHOOSER_LIMIT: Duration = Duration::from_secs(3600);

pub const WIDTHS: [u32; 3] = [480, 800, 1280];
pub const RATES: [u32; 3] = [10, 15, 25];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Large,
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Save,
    SaveAs,
    Gif,
    ShowInFiles,
    Close,
    Undo,
    Redo,
    StartHere,
    StopHere,
    KeepAll,
    Play,
    Keys,
    About,
}

#[derive(Clone, Debug)]
pub enum Message {
    /// From the program numbered so; those of a file no longer open are dropped.
    Sight(u32, Which, Sight),
    Strip(Input),
    /// A handle is held.
    Tick,
    Key(Key, Modifiers),
    Run(Cmd),
    CloseGif,
    GifWidth(u32),
    GifRate(u32),
    GifSize(u32, Option<u64>),
    SaveGif,
    Progress(f32),
    Done(Ended),
    Cancel,
    SaveChosen(Result<Option<PathBuf>, String>),
    WindowScale(f32),
    WindowClosing(window::Id),
    CloseRequested,
    CloseSave,
    CloseDiscard,
    DialogCancel,
    DismissBanner,
    CloseToast(ToastId),
    CloseDrawer,
    OpenUrl(String),
    Surface(cosmic::surface::Action<Message>),
}

/// What a finished job made, on its way from its thread.
#[derive(Clone, Debug)]
pub struct Ended(Arc<Mutex<Option<Result<PathBuf, Fault>>>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Making {
    /// In place of the old one, or a file of its own.
    Recording {
        in_place: bool,
    },
    Gif,
}

/// A button is down on the timeline.
struct Held {
    /// The handle taken, or `None` for the line of the large picture.
    end: Option<End>,
    /// How far beside the handle's edge it was taken.
    beside: f32,
    x: f32,
    /// Where and since when it has been still.
    still: (f32, Instant),
    before: Part,
}

/// The recording that is open.
pub struct Open {
    pub length: u64,
    pub aspect: f32,
}

pub struct App {
    core: Core,
    file: PathBuf,
    number: u32,
    large: Option<Eye>,
    small: Option<Eye>,
    pub open: Option<Open>,
    pub failed: bool,
    pub part: Part,
    undone: Vec<Part>,
    done: Vec<Part>,
    /// What was last written to a file.
    kept: Option<Part>,
    /// Where the large picture is.
    pub at: u64,
    /// When the picture on show starts and ends.
    shown: (u64, u64),
    pub picture: Option<Handle>,
    pub playing: bool,
    /// An arrow key waits for the picture of this time.
    stepping: Option<(End, u64)>,
    /// The handle the arrow keys move; otherwise they move the large picture.
    pub active: Option<End>,
    held: Option<Held>,
    pub scale: Scale,
    pub pictures: Vec<(u64, Handle)>,
    pub hover: Option<u64>,
    window_scale: f32,
    pub size: Size,
    pub gif_open: bool,
    pub gif: Gif,
    pub gif_bytes: Option<u64>,
    /// The size could not be found out.
    pub gif_unknown: bool,
    sizing: Option<Work>,
    sizings: u32,
    pub making: Option<(Making, f32)>,
    work: Work,
    /// The window goes when the work is done.
    closing: bool,
    /// The window goes as soon as the work has stopped.
    leaving: bool,
    /// What the file was when it was opened.
    stamp: Option<FileStamp>,
    choosing: bool,
    pub banner: Option<String>,
    pub toasts: Toasts<Message>,
    pub dialog: bool,
    pub drawer: Option<help::Drawer>,
    pub about: About,
    pub menus: Menus<Message>,
}

pub fn run(file: PathBuf) -> i32 {
    let settings = cosmic::app::Settings::default()
        .size(Size::new(1100.0, 720.0))
        .size_limits(Limits::NONE.min_width(400.0).min_height(360.0))
        .exit_on_close(false);
    match cosmic::app::run::<App>(settings, file) {
        Ok(()) => 0,
        Err(_) => {
            cosmic_ext_log::error!("window-stopped", "The window stopped on a fault");
            1
        }
    }
}

/// The pictures a program sends, as messages.
fn listen(number: u32, which: Which, sights: UnboundedReceiver<Sight>) -> Task<Message> {
    Task::stream(sights.map(move |s| cosmic::Action::App(Message::Sight(number, which, s))))
}

impl App {
    pub fn whole(&self) -> Part {
        Part {
            from: 0,
            to: self.open.as_ref().map_or(0, |o| o.length),
        }
    }

    pub fn is_cut(&self) -> bool {
        self.open.is_some() && self.part != self.whole()
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// The time in the bubble and whether its picture belongs with it. A handle's picture is the large one.
    pub fn bubble(&self) -> Option<(u64, bool)> {
        match &self.held {
            Some(Held { end: Some(end), .. }) => Some((self.edge(*end), false)),
            Some(_) => None,
            None => Some((self.hover?, true)),
        }
    }

    pub fn nearest(&self, time: u64) -> Option<&Handle> {
        let nearest = self.pictures.iter().min_by_key(|(t, _)| t.abs_diff(time));
        nearest.map(|(_, h)| h)
    }

    fn edge(&self, end: End) -> u64 {
        match end {
            End::Start => self.part.from,
            End::Stop => self.part.to,
        }
    }

    /// Opens the window's file, for the first time or after it was cut.
    fn load(&mut self) -> Task<Message> {
        self.number += 1;
        let name = self.file.file_name().unwrap_or_default();
        self.core
            .set_header_title(name.to_string_lossy().into_owned());
        (self.open, self.failed) = (None, false);
        (self.at, self.playing, self.active, self.held) = (0, false, None, None);
        self.pictures.clear();
        self.done.clear();
        self.undone.clear();
        self.kept = None;
        self.stepping = None;
        self.part_is_new();
        self.stamp = FileStamp::of(&self.file);
        let mut tasks = Vec::new();
        for which in [Which::Large, Which::Small] {
            let eye = match Eye::open(&self.file, which == Which::Large) {
                Ok((eye, sights)) => {
                    tasks.push(listen(self.number, which, sights));
                    Some(eye)
                }
                Err(e) => {
                    cosmic_ext_log::error!(
                        "recorder-missing",
                        "The recorder program did not start: {:?}",
                        e.kind()
                    );
                    self.failed = true;
                    None
                }
            };
            match which {
                Which::Large => self.large = eye,
                Which::Small => self.small = eye,
            }
        }
        self.sizes();
        Task::batch(tasks)
    }

    /// Tells both programs how large their pictures are drawn.
    fn sizes(&mut self) {
        let scale = self.window_scale * self.core.scale_factor();
        let to = |side: f32| (side * scale).clamp(32.0, 1920.0) as u32;
        if let Some(eye) = &mut self.large {
            eye.ask(&Look::Size(
                to(self.size.width),
                to(self.size.height - AROUND),
            ));
        }
        if let Some(eye) = &mut self.small {
            eye.ask(&Look::Size(to(BUBBLE.0), to(BUBBLE.1)));
        }
    }

    /// Shows the picture at `time` and stops playing.
    fn look(&mut self, time: u64) {
        (self.playing, self.stepping) = (false, None);
        if let Some(eye) = &mut self.large {
            eye.ask(&Look::At(vec![time]));
        }
    }

    /// Asks for the small pictures that are missing, the one under the pointer first.
    fn fill_strip(&mut self) {
        let Some(open) = &self.open else { return };
        let there = |t: &u64| self.pictures.iter().any(|(p, _)| p == t);
        let mut wanted: Vec<u64> = self.hover.into_iter().collect();
        wanted.extend(self.scale.moments(open.aspect));
        wanted.retain(|t| !there(t));
        if let Some(eye) = &mut self.small {
            eye.ask(&Look::At(wanted));
        }
    }

    /// Keeps the small pictures from piling up: those of the timeline stay, and the newest others.
    fn forget_old(&mut self) {
        const MOST: usize = 120;
        let Some(open) = &self.open else { return };
        if self.pictures.len() > MOST {
            let whole = Scale {
                window: (0, open.length),
                ..self.scale
            };
            let mut keep = whole.moments(open.aspect);
            keep.extend(self.scale.moments(open.aspect));
            let recent = self.pictures.len() - MOST / 2;
            let mut i = 0;
            self.pictures.retain(|(t, _)| {
                i += 1;
                i > recent || keep.contains(t)
            });
        }
    }

    fn sight(&mut self, which: Which, sight: Sight) -> Task<Message> {
        match (which, sight) {
            (
                Which::Large,
                Sight::Open {
                    width,
                    height,
                    length,
                },
            ) => {
                self.open = Some(Open {
                    length,
                    aspect: width as f32 / height.max(1) as f32,
                });
                self.part = self.whole();
                self.scale.window = (0, length);
                self.look(0);
                self.fill_strip();
            }
            (Which::Large, Sight::Picture(p)) => self.large_picture(p),
            (Which::Large, Sight::Ended) if self.playing => {
                self.playing = false;
                self.at = self.part.to;
            }
            (Which::Large, Sight::Failed) => {
                self.failed = true;
                self.playing = false;
            }
            (
                Which::Small,
                Sight::Picture(Picture {
                    asked: Some(time),
                    handle,
                    ..
                }),
            ) => {
                self.pictures.push((time, handle));
                self.forget_old();
            }
            _ => {}
        }
        Task::none()
    }

    fn large_picture(&mut self, p: Picture) {
        // One still on its way from before a pause.
        if p.asked.is_none() && !self.playing {
            return;
        }
        self.picture = Some(p.handle);
        self.shown = (p.from, p.to);
        if p.asked.is_none() {
            self.at = p.from.max(self.part.from);
        }
        if let Some((end, _)) = self.stepping.take_if(|(_, time)| p.asked == Some(*time)) {
            let before = self.part;
            self.set_edge(
                end,
                match end {
                    End::Start => p.from,
                    End::Stop => p.to,
                },
            );
            self.changed(before);
        }
    }

    fn set_edge(&mut self, end: End, time: u64) {
        let length = self.whole().to;
        match end {
            End::Start => {
                self.part.from = time.min(self.part.to.saturating_sub(SHORTEST.min(length)));
                self.at = self.part.from;
            }
            End::Stop => {
                let least = (self.part.from + SHORTEST).min(length);
                self.part.to = time.clamp(least, length);
                self.at = self.part.to;
            }
        }
    }

    /// Notes a change of the part, for Undo.
    fn changed(&mut self, before: Part) {
        if before != self.part {
            self.done.push(before);
            self.undone.clear();
            self.part_is_new();
        }
    }

    fn part_is_new(&mut self) {
        (self.gif_bytes, self.gif_unknown) = (None, false);
        if let Some(work) = self.sizing.take() {
            work.cancel();
        }
    }

    /// The moment whose picture stands for a handle: the first that is kept, or the last.
    fn stands_for(&self, end: End) -> u64 {
        match end {
            End::Start => self.part.from,
            End::Stop => self.part.to.saturating_sub(1),
        }
    }

    fn strip(&mut self, input: Input) -> Task<Message> {
        if let Input::Width(width) = input {
            self.scale.width = width;
            self.fill_strip();
            // The window's own size is known by now, and the compositor's scale.
            return match self.core.main_window_id() {
                Some(id) => {
                    window::scale_factor(id).map(|f| cosmic::Action::App(Message::WindowScale(f)))
                }
                None => Task::none(),
            };
        }
        if self.open.is_none() {
            return Task::none();
        }
        match input {
            Input::Width(_) => {}
            Input::Press(x) => {
                let taken = self
                    .scale
                    .grab(x, self.part)
                    .filter(|_| self.making.is_none());
                self.hover = None;
                self.active = taken.map(|(end, _)| end);
                self.held = Some(Held {
                    end: self.active,
                    beside: taken.map_or(0.0, |(_, beside)| beside),
                    x,
                    still: (x, Instant::now()),
                    before: self.part,
                });
                match self.active {
                    Some(end) => {
                        self.at = self.edge(end);
                        self.look(self.stands_for(end));
                    }
                    None => self.drag_to(x),
                }
            }
            Input::Move(x) => {
                if let Some(held) = &mut self.held {
                    held.x = x;
                    if (x - held.still.0).abs() > STILL {
                        held.still = (x, Instant::now());
                    }
                    self.drag_to(x);
                } else {
                    self.hover = self
                        .scale
                        .grab(x, self.part)
                        .is_none()
                        .then(|| self.scale.time(x));
                    if self.hover.is_some() {
                        self.fill_strip();
                    }
                }
            }
            Input::Release => {
                if let Some(held) = self.held.take() {
                    self.changed(held.before);
                }
                self.show_all();
            }
            Input::Leave => self.hover = None,
        }
        Task::none()
    }

    /// The held handle, or the line, goes to `x`.
    fn drag_to(&mut self, x: f32) {
        let Some(held) = &self.held else { return };
        let time = self.scale.time(x - held.beside);
        match held.end {
            Some(end) => {
                if time != self.edge(end) {
                    self.set_edge(end, time);
                    self.look(self.stands_for(end));
                }
            }
            None => {
                self.at = time;
                self.look(time);
            }
        }
    }

    fn show_all(&mut self) {
        let whole = (0, self.whole().to);
        if self.scale.window != whole {
            self.scale.window = whole;
            self.fill_strip();
        }
    }

    /// A handle that is held still spreads the timeline out around it, and at its ends moves it along.
    fn tick(&mut self) {
        let Some(held) = &self.held else { return };
        let Some(end) = held.end else { return };
        let (x, still) = (held.x, held.still.1.elapsed());
        let length = self.whole().to;
        let (from, to) = self.scale.window;
        let spread = (length / 8).clamp(4 * SECOND, 30 * SECOND);
        if to - from == length {
            if still >= HOLD && spread < length / 2 {
                // The handle stays under the pointer.
                let at = self.edge(end);
                let share = f64::from((self.scale.x(at) - HANDLE_ROOM) / self.scale.inner());
                let from = (at as f64 - share * spread as f64).max(0.0) as u64;
                let from = from.min(length - spread);
                self.scale.window = (from, from + spread);
                self.fill_strip();
            }
            return;
        }
        let step = (to - from) / 25;
        let moved = if x <= HANDLE_ROOM {
            from.saturating_sub(step)
        } else if x >= self.scale.width - HANDLE_ROOM {
            (from + step).min(length - (to - from))
        } else {
            return;
        };
        if moved != from {
            self.scale.window = (moved, moved + (to - from));
            self.fill_strip();
            self.drag_to(x);
        }
    }

    /// An arrow key: what it moves goes one picture on or back.
    fn step(&mut self, forward: bool) {
        if self.open.is_none() || self.held.is_some() || self.stepping.is_some() {
            return;
        }
        let length = self.whole().to;
        let time = if forward {
            self.shown.1
        } else {
            self.shown.0.saturating_sub(1)
        };
        if time >= length || (!forward && self.shown.0 == 0) {
            return;
        }
        match self.active.filter(|_| self.making.is_none()) {
            Some(end) => {
                let inside = match end {
                    End::Start => time + SHORTEST < self.part.to,
                    End::Stop => time > self.part.from + SHORTEST,
                };
                if inside {
                    self.look(time);
                    self.stepping = Some((end, time));
                }
            }
            None => {
                self.at = time;
                self.look(time);
            }
        }
    }

    fn play(&mut self) {
        if self.open.is_none() {
            return;
        }
        if self.playing {
            self.look(self.at);
            return;
        }
        let Part { from, to } = self.part;
        // From the line on, or from the start when it is at the end or outside.
        let start = match self.at {
            at if at >= from && at + SHORTEST / 2 < to => at,
            _ => from,
        };
        (self.playing, self.active, self.at, self.stepping) = (true, None, start, None);
        if let Some(eye) = &mut self.large {
            eye.ask(&Look::Play { from: start, to });
        }
    }

    fn mark_here(&mut self, end: End) {
        if self.open.is_none() || self.making.is_some() {
            return;
        }
        let before = self.part;
        let (at, to) = match self.playing {
            true => self.shown,
            false => (self.at, self.shown.1.max(self.at)),
        };
        match end {
            End::Start if at + SHORTEST < self.part.to => self.part.from = at,
            End::Stop if to > self.part.from + SHORTEST => self.part.to = to.min(self.whole().to),
            _ => return,
        }
        self.changed(before);
        if self.playing && end == End::Stop {
            self.jump(end);
        }
    }

    fn go_back(&mut self, back: bool) {
        let (from, to) = match back {
            true => (&mut self.done, &mut self.undone),
            false => (&mut self.undone, &mut self.done),
        };
        if self.making.is_none()
            && let Some(part) = from.pop()
        {
            to.push(self.part);
            self.part = part;
            self.part_is_new();
            self.show_active();
        }
    }

    /// Shows the chosen handle where it is now.
    fn show_active(&mut self) {
        if let Some(end) = self.active {
            self.at = self.edge(end);
            self.look(self.stands_for(end));
        }
    }

    fn toast(&mut self, text: String) -> Task<Message> {
        self.toasts.push(Toast::new(text)).map(cosmic::Action::App)
    }

    /// Runs a job on a thread of its own. How far it is and what it made come back as messages.
    fn make(
        &mut self,
        making: Making,
        job: impl FnOnce(&Work, &mut dyn FnMut(f32)) -> Result<PathBuf, Fault> + Send + 'static,
    ) -> Task<Message> {
        if self.making.is_some() || self.open.is_none() {
            return Task::none();
        }
        self.banner = None;
        self.gif_open = false;
        self.making = Some((making, 0.0));
        self.work = Work::default();
        let work = self.work.clone();
        let (send, messages) = unbounded();
        std::thread::spawn(move || {
            let outcome = job(&work, &mut |done| {
                let _ = send.unbounded_send(Message::Progress(done));
            });
            let ended = Ended(Arc::new(Mutex::new(Some(outcome))));
            let _ = send.unbounded_send(Message::Done(ended));
        });
        Task::stream(messages.map(cosmic::Action::App))
    }

    fn save(&mut self) -> Task<Message> {
        if !self.is_cut() {
            return Task::none();
        }
        let Some(dirs) = Dirs::from_env() else {
            self.closing = false;
            self.banner = Some(fl!("trim-failed"));
            return Task::none();
        };
        let (file, part, to) = (
            self.file.clone(),
            self.part,
            To::Place(dirs.data_home(), self.stamp),
        );
        let making = Making::Recording { in_place: true };
        self.make(making, move |work, tell| {
            trim::trim(&file, part, &to, work, tell).map(|()| file)
        })
    }

    fn save_as(&mut self) -> Task<Message> {
        if self.open.is_none() || self.making.is_some() || self.choosing {
            return Task::none();
        }
        self.choosing = true;
        let name = trim::free_names(&self.file, "mp4").next();
        let name = name.and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
        let folder = std::path::absolute(&self.file)
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_default();
        // A thread of its own: the dialog may stay open for as long as the user likes.
        let (send, answer) = unbounded();
        std::thread::spawn(move || {
            let name = name.unwrap_or_default();
            let chosen = portal::save_file(&fl!("save-as-title"), &name, &folder, CHOOSER_LIMIT);
            let _ = send.unbounded_send(Message::SaveChosen(chosen));
        });
        Task::stream(answer.map(cosmic::Action::App))
    }

    fn save_chosen(&mut self, chosen: Result<Option<PathBuf>, String>) -> Task<Message> {
        self.choosing = false;
        let picked = match chosen {
            Ok(Some(picked)) => picked,
            Ok(None) => return Task::none(),
            Err(_) => {
                cosmic_ext_log::error!("file-chooser-failed", "The file chooser failed");
                self.banner = Some(fl!("no-chooser"));
                return Task::none();
            }
        };
        if cosmic_ext_astrograph::editor::io::same_file(&picked, &self.file) {
            return self.save();
        }
        let mp4 = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
        // The chooser asked about replacing the name it answered with, and not about one with an ending added.
        let (path, replace) = if mp4(&picked) {
            (picked, true)
        } else {
            let mut name = picked.into_os_string();
            name.push(".mp4");
            (name.into(), false)
        };
        let (file, part) = (self.file.clone(), self.part);
        let making = Making::Recording { in_place: false };
        self.make(making, move |work, tell| {
            let to = To::File(path.clone(), replace);
            trim::trim(&file, part, &to, work, tell).map(|()| path)
        })
    }

    fn save_gif(&mut self) -> Task<Message> {
        let (file, part, gif) = (self.file.clone(), self.part, self.gif);
        self.make(Making::Gif, move |work, tell| {
            trim::gif(&file, part, gif, work, tell)
        })
    }

    /// Finds out about how large the animated picture would be.
    fn measure_gif(&mut self) -> Task<Message> {
        self.part_is_new();
        if self.open.is_none() {
            return Task::none();
        }
        self.sizings += 1;
        let work = Work::default();
        self.sizing = Some(work.clone());
        let (file, part, gif, number) = (self.file.clone(), self.part, self.gif, self.sizings);
        let (send, answer) = unbounded();
        std::thread::spawn(move || {
            let bytes = trim::gif_size(&file, part, gif, &work).ok();
            let _ = send.unbounded_send(Message::GifSize(number, bytes));
        });
        Task::stream(answer.map(cosmic::Action::App))
    }

    fn ended(&mut self, outcome: Result<PathBuf, Fault>) -> Task<Message> {
        let Some((making, _)) = self.making.take() else {
            return Task::none();
        };
        if self.leaving {
            leave();
        }
        let closing = std::mem::take(&mut self.closing);
        let path = match outcome {
            Ok(path) => path,
            Err(fault) => {
                self.banner = match fault {
                    Fault::Canceled => None,
                    Fault::Changed => Some(fl!("trim-changed")),
                    Fault::Taken => Some(fl!("save-exists")),
                    Fault::Io(e) => {
                        cosmic_ext_log::error!("trim-failed", "Saving failed: {:?}", e.kind());
                        Some(match making {
                            Making::Gif => fl!("gif-failed"),
                            _ => fl!("trim-failed"),
                        })
                    }
                };
                return Task::none();
            }
        };
        let name = path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        match making {
            Making::Recording { .. } if closing => leave(),
            Making::Recording { in_place } => {
                self.file = path;
                let said = match in_place {
                    true => fl!("trim-saved"),
                    false => fl!("saved-as", name = name),
                };
                let said = self.toast(said);
                Task::batch([said, self.load()])
            }
            Making::Gif => {
                self.kept = Some(self.part);
                if closing {
                    self.close();
                }
                self.toast(fl!("saved-as", name = name))
            }
        }
    }

    fn cancel(&mut self) {
        self.closing = false;
        self.work.cancel();
    }

    fn close(&mut self) {
        if self.making.is_some() && !self.closing {
            // It goes when that is done. Asked a second time, it goes now.
            self.closing = true;
        } else if self.making.is_some() {
            self.quit();
        } else if self.is_cut() && self.kept != Some(self.part) && !self.failed {
            self.dialog = true;
            self.gif_open = false;
        } else {
            self.quit();
        }
    }

    fn quit(&mut self) {
        self.work.cancel();
        if let Some(work) = self.sizing.take() {
            work.cancel();
        }
        (self.large, self.small) = (None, None);
        // Work that is still stopping removes its unfinished file first.
        self.leaving = true;
        if self.making.is_none() {
            leave();
        }
    }

    fn run(&mut self, cmd: Cmd) -> Task<Message> {
        match cmd {
            Cmd::Save => return self.save(),
            Cmd::SaveAs => return self.save_as(),
            Cmd::Gif => {
                self.gif_open = self.open.is_some() && self.making.is_none() && !self.gif_open;
                if self.gif_open {
                    return self.measure_gif();
                }
            }
            Cmd::ShowInFiles => {
                let file = self.file.clone();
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
            Cmd::Close => self.close(),
            Cmd::Undo => self.go_back(true),
            Cmd::Redo => self.go_back(false),
            Cmd::StartHere => self.mark_here(End::Start),
            Cmd::StopHere => self.mark_here(End::Stop),
            Cmd::KeepAll => {
                let before = self.part;
                if self.making.is_none() {
                    self.part = self.whole();
                    self.changed(before);
                    self.show_active();
                }
            }
            Cmd::Play => self.play(),
            Cmd::Keys => self.show(help::Drawer::Keys),
            Cmd::About => self.show(help::Drawer::About),
        }
        Task::none()
    }

    fn show(&mut self, what: help::Drawer) {
        self.drawer = (self.drawer != Some(what)).then_some(what);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) -> Task<Message> {
        if let Key::Named(Named::Escape) = key {
            if self.menus.escape(false) {
                return Task::none();
            }
            if self.dialog {
                self.dialog = false;
            } else if self.gif_open {
                self.gif_open = false;
            } else if self.drawer.is_some() {
                self.drawer = None;
            } else if self.making.is_some() {
                self.cancel();
            } else if self.held.is_none() {
                self.active = None;
            }
            return Task::none();
        }
        if let Key::Named(Named::Tab) = key {
            return if modifiers.shift() {
                cosmic::iced::widget::operation::focus_previous()
            } else {
                cosmic::iced::widget::operation::focus_next()
            };
        }
        if self.dialog {
            return match key {
                Key::Named(Named::Enter) => cosmic::task::message(Message::CloseSave),
                _ => Task::none(),
            };
        }
        if let Some(cmd) = view::command_of(&key, modifiers) {
            return self.run(cmd);
        }
        if modifiers.control() || modifiers.alt() {
            return Task::none();
        }
        match key {
            Key::Named(Named::F1) => return self.run(Cmd::Keys),
            Key::Named(Named::ArrowLeft) => self.step(false),
            Key::Named(Named::ArrowRight) => self.step(true),
            Key::Named(Named::Home) => self.jump(End::Start),
            Key::Named(Named::End) => self.jump(End::Stop),
            _ => {}
        }
        Task::none()
    }

    fn jump(&mut self, end: End) {
        if self.open.is_some() {
            self.active = None;
            self.at = self.edge(end);
            self.look(self.stands_for(end));
        }
    }

    fn heard(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Sight(number, which, sight) if number == self.number => {
                return self.sight(which, sight);
            }
            Message::Sight(..) => {}
            Message::Strip(input) => return self.strip(input),
            Message::Tick => self.tick(),
            Message::Key(key, modifiers) => return self.key(key, modifiers),
            Message::Run(cmd) => return self.run(cmd),
            Message::CloseGif => self.gif_open = false,
            Message::GifWidth(width) => {
                self.gif.width = width;
                return self.measure_gif();
            }
            Message::GifRate(fps) => {
                self.gif.fps = fps;
                return self.measure_gif();
            }
            Message::GifSize(number, bytes) => {
                if number == self.sizings {
                    (self.gif_bytes, self.gif_unknown) = (bytes, bytes.is_none());
                }
            }
            Message::SaveGif => return self.save_gif(),
            Message::Progress(done) => {
                if let Some((_, so_far)) = &mut self.making {
                    *so_far = done;
                }
            }
            Message::Done(Ended(slot)) => {
                let outcome = slot.lock().ok().and_then(|mut s| s.take());
                if let Some(outcome) = outcome {
                    return self.ended(outcome);
                }
            }
            Message::Cancel => self.cancel(),
            Message::SaveChosen(chosen) => return self.save_chosen(chosen),
            Message::WindowScale(scale) => {
                if scale != self.window_scale {
                    self.window_scale = scale;
                    self.sizes();
                }
            }
            Message::WindowClosing(id) => {
                // Menu popups close through here too; only the window itself ends the program.
                if Some(id) == self.core.main_window_id() {
                    self.close();
                }
            }
            Message::CloseRequested => self.close(),
            Message::CloseSave => {
                self.dialog = false;
                self.closing = true;
                return self.save();
            }
            Message::CloseDiscard => self.quit(),
            Message::DialogCancel => self.dialog = false,
            Message::DismissBanner => self.banner = None,
            Message::CloseToast(id) => self.toasts.remove(id),
            Message::CloseDrawer => self.drawer = None,
            Message::OpenUrl(url) => {
                if start("xdg-open", [url.as_str()]).is_err() {
                    self.banner = Some(fl!("no-browser", url = url));
                }
            }
            Message::Surface(action) => self.menus.send(action),
        }
        if self.dialog {
            return widget::button::focus(CLOSE_SAVE.clone());
        }
        Task::none()
    }
}

use strip::HANDLE as HANDLE_ROOM;

impl Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = PathBuf;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, file: PathBuf) -> (Self, Task<Message>) {
        core.set_keyboard_nav(false);
        // The app has no navigation bar. libcosmic keeps 15 px at the left for one, even an empty one.
        core.nav_bar_set_toggled(false);
        let (menus, menu_actions) = Menus::new("astrograph-trim-menu");
        let mut app = App {
            core,
            file,
            number: 0,
            large: None,
            small: None,
            open: None,
            failed: false,
            part: Part { from: 0, to: 0 },
            undone: Vec::new(),
            done: Vec::new(),
            kept: None,
            at: 0,
            shown: (0, 0),
            picture: None,
            playing: false,
            stepping: None,
            active: None,
            held: None,
            scale: Scale {
                window: (0, 1),
                width: 1000.0,
            },
            pictures: Vec::new(),
            hover: None,
            window_scale: 1.0,
            size: Size::new(1100.0, 720.0),
            gif_open: false,
            gif: Gif {
                width: WIDTHS[1],
                fps: RATES[1],
            },
            gif_bytes: None,
            gif_unknown: false,
            sizing: None,
            sizings: 0,
            making: None,
            work: Work::default(),
            closing: false,
            leaving: false,
            stamp: None,
            choosing: false,
            banner: None,
            toasts: Toasts::new(Message::CloseToast),
            dialog: false,
            drawer: None,
            about: help::about(),
            menus,
        };
        let load = app.load();
        (app, Task::batch([menu_actions, load]))
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        vec![view::menu_bar(self)]
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        self.menus.closed(id);
        Some(Message::WindowClosing(id))
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::CloseRequested)
    }

    fn on_window_resize(&mut self, id: window::Id, width: f32, height: f32) {
        // A menu's popup has a size of its own.
        if Some(id) == self.core.main_window_id() {
            self.size = Size::new(width, height);
            self.sizes();
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|e, status, _| match e {
            IcedEvent::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                // Keys a focused button took are not ours.
                (status != event::Status::Captured).then_some(Message::Key(key, modifiers))
            }
            // The desktop's own way to close a window (Super+Q).
            IcedEvent::Window(window::Event::CloseRequested) => Some(Message::CloseRequested),
            _ => None,
        });
        if self.held.as_ref().is_some_and(|h| h.end.is_some()) {
            let ticks = cosmic::iced::time::every(Duration::from_millis(40));
            return Subscription::batch([events, ticks.map(|_| Message::Tick)]);
        }
        events
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.heard(message);
        match (self.gif_open, &self.sizing) {
            (true, None) => Task::batch([task, self.measure_gif()]),
            (false, Some(_)) => {
                self.part_is_new();
                task
            }
            _ => task,
        }
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        self.dialog.then(|| view::close_question(self))
    }

    fn view(&self) -> Element<'_, Message> {
        view::window(self)
    }
}
