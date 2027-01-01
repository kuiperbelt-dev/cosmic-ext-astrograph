//! What the service and the recorder say to each other: one line of text per message.
//!
//! The service starts the recorder, writes a [`Job`] to its input and then [`Command`]s. The recorder answers with
//! [`Report`]s on its output. When its input closes, the recorder stops and saves, so a recording survives the service.

use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The recorder's file name.
pub const PROGRAM: &str = "cosmic-ext-astrograph-recorder";
/// The recorder's first argument for encoding a finished recording again, smaller. `av1` or `h265`, the file and the new file follow. It
/// says nothing and answers with its exit code.
pub const SHRINK: &str = "shrink";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// A screen, by its name.
    Screen(String),
    /// A window, by the compositor's identifier.
    Window(String),
}

/// The widest and highest picture graphics cards encode as H.264.
pub const H264_MOST: u32 = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Codec {
    /// Pictures wider or higher than [`H264_MOST`] pixels are scaled down to it.
    #[default]
    H264,
    /// Full size up to 8192 pixels, in a smaller file. H.264 where the graphics card has no H.265.
    H265,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub target: Target,
    /// Left, top, width and height in real pixels of the upright screen. `None` is all of it.
    pub region: Option<(u32, u32, u32, u32)>,
    pub file: PathBuf,
    pub pointer: bool,
    /// The radius of a ring around the pointer, in real pixels. `None` is no ring.
    pub ring: Option<u32>,
    /// A sound source by name; an empty name is the default microphone.
    pub microphone: Option<String>,
    /// Record what the computer plays.
    pub system_sound: bool,
    pub codec: Codec,
    /// The most pictures a second.
    pub fps: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Start,
    Pause,
    Resume,
    /// Finish the file.
    Stop,
    /// Leave no file.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
    /// The screen or window is not there, or went away before the start.
    Gone,
    /// The compositor refused the capture.
    Capture,
    /// No encoder works here: a GStreamer package is missing or the graphics card refuses.
    Encoder,
    /// The sound source could not be opened.
    Sound,
    /// The file could not be written.
    File,
}

/// Why a recording ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Asked,
    /// The recorded window closed or the screen was unplugged.
    Gone,
    LowDisk,
    /// Something broke; what was written until then is kept.
    Broken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Report {
    /// Everything is running; `Start` begins the file at once.
    Ready {
        width: u32,
        height: u32,
        fps: u32,
        /// The graphics card does the work.
        hardware: bool,
    },
    Started,
    Paused,
    Resumed,
    /// The file is finished.
    Done {
        milliseconds: u64,
        end: End,
    },
    /// There is no file.
    Canceled,
    Failed(Trouble),
}

/// A message as one line, without the line end.
pub fn line<T: Serialize>(message: &T) -> String {
    ron::to_string(message).expect("plain data")
}

pub fn read<T: DeserializeOwned>(line: &str) -> Option<T> {
    ron::from_str(line.trim()).ok()
}
