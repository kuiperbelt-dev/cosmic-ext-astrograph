//! What is on the screen during a recording: the countdown, the border around a region, the pill with the time, and
//! the icon in the panel.

mod board;
mod paint;
mod place;
mod screen;
mod tray;

pub use screen::ScreenSigns;

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::geometry::Rect;

/// What is being recorded, in the logical coordinates of one screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// The screen's name.
    pub screen: String,
    /// The region; `None` is the whole screen or a window.
    pub region: Option<Rect>,
    /// A window is recorded by itself, so nothing of ours on the screen can get into the picture.
    pub window: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// Recording starts at this time.
    Counting {
        until: Instant,
    },
    /// The length is `before` plus the time since `since`.
    Running {
        since: Instant,
        before: Duration,
    },
    Paused {
        length: Duration,
    },
    /// Stopped; the file is being finished.
    Saving,
}

/// What the person did with the signs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// During the countdown this cancels.
    Stop,
    Pause,
    Resume,
}

/// Puts the signs up. One recording at a time.
pub trait Signs: Send + Sync {
    /// Shows the signs for a recording that begins. What the person does goes to `asks`.
    fn open(&self, area: Area, stage: Stage, asks: Sender<Ask>);
    /// Whether the person can see that a recording is on and stop it. Right from the moment `open` returns.
    fn any_sign(&self) -> bool;
    fn stage(&self, stage: Stage);
    /// Takes everything down and returns once the compositor has done so.
    fn close(&self);
}

/// No signs: for tests without a compositor.
pub struct NoSigns;

impl Signs for NoSigns {
    fn open(&self, _: Area, _: Stage, _: Sender<Ask>) {}
    fn any_sign(&self) -> bool {
        true
    }
    fn stage(&self, _: Stage) {}
    fn close(&self) {}
}
