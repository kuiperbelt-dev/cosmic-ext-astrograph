//! What the service needs from the selection screen, so each can be built and tested alone.

use crate::capture::{self, Picture, WindowId};
use crate::place::Place;
use crate::select::{Kind, Mode, Outcome};
use crate::settings::Settings;

/// What a finished selection hands back.
#[derive(Debug)]
pub struct Selected {
    pub outcome: Outcome,
    /// The pictures the overlay captured, one per screen; `Outcome::Region` and `Outcome::Screen` index into this.
    pub screens: Vec<capture::Screen>,
    /// The window's own contents, present for `Outcome::Window` of a photo.
    pub window: Option<Picture>,
    /// What the toolbar said when the selection was taken.
    pub kind: Kind,
    /// The compositor's identifier of the window, present for `Outcome::Window`.
    pub window_id: Option<WindowId>,
}

impl Selected {
    /// A photo's selection, without a window's identifier.
    pub fn photo(
        outcome: Outcome,
        screens: Vec<capture::Screen>,
        window: Option<Picture>,
    ) -> Selected {
        Selected {
            outcome,
            screens,
            window,
            kind: Kind::Photo,
            window_id: None,
        }
    }
}

#[derive(Debug)]
pub enum SelectError {
    /// The compositor or the capture said no.
    Capture(capture::Error),
    /// Anything else, as a sentence for the log.
    Failed(String),
}

/// The selection screen. One call at a time.
pub trait Selector: Send + Sync {
    /// Opens the selection on every screen and blocks until the user finishes or [`abort`](Selector::abort) is
    /// called. `Outcome::Cancel` is a normal result. `kind` is what the toolbar starts from.
    fn select(
        &self,
        kind: Kind,
        mode: Mode,
        place: Place,
        settings: &Settings,
    ) -> Result<Selected, SelectError>;

    /// Ends the call in progress with `Outcome::Cancel`, from any thread. The service calls it only while a call
    /// is running or about to start, so an abort that arrives before `select` has begun must still cancel that
    /// call.
    fn abort(&self);
}
