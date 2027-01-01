//! The corner thumbnail that follows every saved still, and the pins made from it.
//!
//! The decisions (timing, stacking, hover, swipe against drag) are in [`state`] and [`layout`]; [`shell`] is the
//! thread that puts them on the compositor.

pub mod actions;
pub mod drag;
pub mod image;
pub mod layout;
pub mod paint;
mod pending;
pub mod screen;
mod shell;
pub mod state;

use std::os::fd::{FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::time::Instant;

pub use shell::Config;

/// Where a card's picture is.
#[derive(Clone, PartialEq)]
pub enum Source {
    /// Saved in this file.
    File(PathBuf),
    /// Only on the clipboard: these PNG bytes are all there is of it.
    Copied(Arc<Vec<u8>>),
    /// A recording in this file, and the PNG that stands for it on the card.
    Video {
        file: PathBuf,
        still: Arc<Vec<u8>>,
        /// `None` when a recording that broke off left it unknown.
        length: Option<Duration>,
    },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::File(_) => f.write_str("File"),
            Source::Copied(png) => write!(f, "Copied({} bytes)", png.len()),
            Source::Video { .. } => f.write_str("Video"),
        }
    }
}

impl Source {
    pub fn file(&self) -> Option<&std::path::Path> {
        match self {
            Source::File(p) | Source::Video { file: p, .. } => Some(p),
            Source::Copied(_) => None,
        }
    }

    /// Sets a recording's length, once it is known.
    pub fn set_length(&mut self, to: Option<Duration>) {
        if let Source::Video { length, .. } = self {
            *length = to;
        }
    }

    /// The PNG of the picture, or of the still that stands for a recording.
    pub fn bytes(&self) -> std::io::Result<Arc<Vec<u8>>> {
        match self {
            Source::File(p) => std::fs::read(p).map(Arc::new),
            Source::Copied(png) | Source::Video { still: png, .. } => Ok(png.clone()),
        }
    }
}

/// A still that should get a thumbnail.
#[derive(Clone, Debug, PartialEq)]
pub struct NewShot {
    pub source: Source,
    /// The screen it was taken on.
    pub screen: String,
    /// That screen's real pixels per logical pixel and its logical size.
    pub scale: f64,
    pub logical: (i32, i32),
    /// The picture's pixels per logical pixel.
    pub picture_scale: f64,
}

/// What the service asks of the thumbnails.
pub trait Thumbnails: Send + Sync {
    /// Shows a thumbnail for a picture that is saved or copied. Returns at once.
    fn add(&self, shot: NewShot);
    /// Takes every thumbnail off the screen and returns once the compositor has done so, so the next capture does
    /// not contain them. Returns at once when there are none.
    fn hide(&self);
    /// Brings the thumbnails back, once it was called as often as `hide`.
    fn show(&self);
}

/// No thumbnails: for builds and tests without a compositor.
pub struct NoThumbnails;

impl Thumbnails for NoThumbnails {
    fn add(&self, _: NewShot) {}
    fn hide(&self) {}
    fn show(&self) {}
}

pub(crate) enum Cmd {
    /// With `true` it waits for `Show` to appear.
    Add(NewShot, bool),
    Hide(Sender<()>),
    Show,
}

/// A running thumbnail thread: its mailbox, and the eventfd that wakes it.
pub(crate) struct Handle {
    tx: Sender<Cmd>,
    bell: Arc<OwnedFd>,
}

impl Handle {
    /// Sends `cmd`; a thread that has died gives it back.
    fn send(&self, cmd: Cmd) -> Result<(), Cmd> {
        self.tx.send(cmd).map_err(|e| e.0)?;
        ring(&self.bell);
        Ok(())
    }
}

/// Wakes the thumbnail thread out of its wait.
pub(crate) fn ring(bell: &OwnedFd) {
    let one = 1u64.to_ne_bytes();
    unsafe {
        libc::write(
            std::os::fd::AsRawFd::as_raw_fd(bell),
            one.as_ptr().cast(),
            8,
        )
    };
}

pub(crate) struct Shared {
    /// The running thread's mailbox, `None` while there is no thread. A thread clears it, under this lock, only
    /// when its mailbox is empty, so nothing sent is lost.
    pub handle: Mutex<Option<Handle>>,
    /// Cards that are on screen or on their way: counted when added, uncounted when gone.
    pub cards: AtomicUsize,
}

/// The real thumbnails. The thread starts with the first card and ends with the last card or pin.
pub struct Thumbs {
    shared: Arc<Shared>,
    /// How many want the thumbnails hidden: a capture, a recording.
    hiding: Mutex<usize>,
    make: Box<dyn Fn() -> Config + Send + Sync>,
}

/// How long `hide` waits for the thread, at most.
const HIDE_TIMEOUT: Duration = Duration::from_millis(500);

impl Thumbs {
    pub fn new(make: impl Fn() -> Config + Send + Sync + 'static) -> Thumbs {
        Thumbs {
            shared: Arc::new(Shared {
                handle: Mutex::new(None),
                cards: AtomicUsize::new(0),
            }),
            hiding: Mutex::new(0),
            make: Box::new(make),
        }
    }

    /// Sends to the thread, starting one if none is running.
    fn send(&self, cmd: Cmd) {
        let mut handle = self.shared.handle.lock().unwrap();
        let mut cmd = cmd;
        if let Some(h) = handle.as_ref() {
            match h.send(cmd) {
                Ok(()) => return,
                Err(back) => {
                    // The thread is gone without clearing its mailbox; whatever it counted went with it.
                    cosmic_ext_log::warning!(
                        "thumbnail-fault",
                        "The thumbnail thread was gone; a new one starts"
                    );
                    self.shared.cards.store(0, Ordering::Release);
                    if matches!(back, Cmd::Add(..)) {
                        self.shared.cards.store(1, Ordering::Release);
                    }
                    cmd = back;
                }
            }
        }
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
        if fd < 0 {
            return;
        }
        let bell = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
        let (tx, rx) = mpsc::channel();
        let h = Handle {
            tx,
            bell: bell.clone(),
        };
        let _ = h.send(cmd);
        *handle = Some(h);
        let config = (self.make)();
        let shared = self.shared.clone();
        std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || shell::run(config, rx, bell, shared))
            .expect("start the thumbnail thread");
    }
}

impl Thumbnails for Thumbs {
    fn add(&self, shot: NewShot) {
        let hiding = self.hiding.lock().unwrap();
        self.shared.cards.fetch_add(1, Ordering::AcqRel);
        self.send(Cmd::Add(shot, *hiding > 0));
    }

    fn hide(&self) {
        *self.hiding.lock().unwrap() += 1;
        if self.shared.cards.load(Ordering::Acquire) == 0 {
            return;
        }
        let began = Instant::now();
        let (ack, wait) = mpsc::channel();
        self.send(Cmd::Hide(ack));
        if wait.recv_timeout(HIDE_TIMEOUT).is_err() {
            cosmic_ext_log::warning!(
                "thumbnail-slow",
                "Hiding the thumbnails took longer than {} ms",
                HIDE_TIMEOUT.as_millis()
            );
        } else {
            cosmic_ext_log::debug!(
                "timing",
                "thumbnail: hidden in {} ms",
                began.elapsed().as_millis()
            );
        }
    }

    fn show(&self) {
        let mut hiding = self.hiding.lock().unwrap();
        *hiding = hiding.saturating_sub(1);
        if *hiding > 0 || self.shared.cards.load(Ordering::Acquire) == 0 {
            return;
        }
        self.send(Cmd::Show);
    }
}
