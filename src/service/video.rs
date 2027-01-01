//! From a selection made for a video to a recording.

use std::fs::OpenOptions;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use record_link::{Codec, H264_MOST, Job, Target};

use super::{OnScreen, Worker, describe_io, region_pixels};
use crate::capture::to_rgb;
use crate::geometry::PixelRect;
use crate::naming::{self, Kind};
use crate::record::{Wanted, shrink::Smaller, signs::Area};
use crate::save::encode_png;
use crate::select::Outcome;
use crate::service::selector::Selected;
use crate::settings::{MakeSmaller, Settings};
use crate::thumb::{NewShot, Source};

/// The most pictures a second.
const FPS: u32 = 60;
/// The radius of the ring around the pointer, in logical pixels.
const RING: f64 = 22.0;

impl Worker {
    /// Starts the countdown to recording what was selected.
    pub(super) fn record(&mut self, selected: Selected, settings: &Settings) {
        let Selected {
            outcome,
            screens,
            window_id,
            ..
        } = selected;
        let (screen, part, window) = match outcome {
            Outcome::Cancel => {
                cosmic_ext_log::debug!("canceled", "selection canceled");
                return;
            }
            Outcome::Region { screen, rect, .. } => (screen, Some(rect), None),
            Outcome::Screen { screen, .. } => (screen, None, None),
            Outcome::Window { screen, rect, .. } => match window_id {
                Some(id) => (screen, Some(rect), Some(id)),
                None => return self.not_recorded(&fl!("recording-target-gone")),
            },
        };
        let Some(s) = screens.get(screen) else {
            return self.not_recorded(&fl!("recording-target-gone"));
        };
        let image = match to_rgb(&s.picture) {
            Ok(image) => image,
            Err(e) => {
                self.capture_failed(&e);
                return;
            }
        };
        let whole = PixelRect::new(0, 0, image.width, image.height);
        let pixels = part
            .as_ref()
            .map_or(whole, |r| region_pixels(s, r, (image.width, image.height)));
        let region = part.filter(|_| window.is_none());
        if let Some(region) = region.as_ref().filter(|_| settings.remember_selection) {
            self.remember_region(s, region);
        }
        let file = match self.video_file() {
            Ok(file) => file,
            Err(e) => {
                cosmic_ext_log::error!(
                    "recording-file-failed",
                    "The recording's file could not be made: {}",
                    describe_io(&e)
                );
                return self.not_recorded(&fl!("recording-no-file"));
            }
        };
        // The card shows the screen as it was when the selection opened; without that picture there is no card.
        let still = settings
            .show_thumbnail
            .then(|| encode_png(&image, pixels).ok())
            .flatten();
        let on = OnScreen::from(s);
        let shot = still.map(|png| NewShot {
            source: Source::Video {
                file: file.clone(),
                still: Arc::new(png),
                length: None,
            },
            screen: on.name,
            scale: on.scale,
            picture_scale: on.picture_scale,
            logical: on.logical,
        });
        // A window is captured at its logical size.
        let scale = if window.is_some() { 1.0 } else { s.scale };
        self.deps.recordings.begin(Wanted {
            job: Job {
                target: match &window {
                    Some(id) => Target::Window(id.0.clone()),
                    None => Target::Screen(s.name.clone()),
                },
                region: region.map(|_| (pixels.x, pixels.y, pixels.w, pixels.h)),
                file: file.clone(),
                pointer: settings.show_pointer_in_video,
                ring: (settings.show_pointer_in_video && settings.highlight_pointer)
                    .then(|| (RING * scale).round() as u32),
                // An empty name is the default microphone.
                microphone: settings.record_microphone.then(String::new),
                system_sound: settings.record_system_sound,
                codec: if settings.record_h265 && pixels.w.max(pixels.h) > H264_MOST {
                    Codec::H265
                } else {
                    Codec::H264
                },
                fps: FPS,
            },
            area: Area {
                screen: s.name.clone(),
                region,
                window: window.is_some(),
            },
            shot,
            shrink: (settings.make_smaller != MakeSmaller::Off).then(|| Smaller {
                file,
                av1: settings.make_smaller.av1(),
                data_home: self.deps.dirs.data_home(),
            }),
        });
    }

    fn not_recorded(&self, why: &str) {
        cosmic_ext_log::error!("not-recorded", "No recording was started");
        self.deps.notifier.failure(&fl!("recording-failed"), why);
    }

    /// An empty file with the recording's name, so that nothing else takes it.
    fn video_file(&self) -> io::Result<PathBuf> {
        let folder = self.deps.dirs.recordings();
        std::fs::create_dir_all(&folder)?;
        naming::claim(Kind::Video, &folder, &(self.deps.clock)(), |p| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(p)
                .map(|_| ())
        })
    }
}
