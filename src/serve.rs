//! `serve`: sets up the resident service and runs it until it is told to stop.

use std::sync::Arc;
use std::time::Duration;

use crate::clipboard::{Clipboard, Protocol};
use crate::naming::Dirs;
use crate::notify::DBusNotifier;
use crate::overlay::{Config as OverlayConfig, OverlaySelector, Timing};
use crate::record::{Recordings, signs::ScreenSigns};
use crate::service::live::LiveScreens;
use crate::service::server::{self, ClaimError};
use crate::service::{Deps, Service};
use crate::thumb::{self, Thumbs};

/// Returns the exit code.
pub fn run() -> i32 {
    let socket = server::socket_path();
    let (claim, listener) = match server::claim(&socket) {
        Ok(c) => c,
        Err(ClaimError::AlreadyRunning) => {
            cosmic_ext_log::debug!("already-running", "a service is already running");
            return 1;
        }
        Err(e) => {
            // A path stays out of the log.
            match e {
                ClaimError::Io(e) => {
                    cosmic_ext_log::error!("socket-failed", "The socket could not be set up: {e}")
                }
                _ => cosmic_ext_log::error!(
                    "socket-failed",
                    "The socket's place is taken by something else"
                ),
            }
            return 1;
        }
    };
    remove_old_log();
    let Some(dirs) = Dirs::from_env() else {
        cosmic_ext_log::error!("no-home", "There is no home folder to work in");
        return 1;
    };
    let stop = match server::install_signals() {
        Ok(fd) => fd,
        Err(e) => {
            cosmic_ext_log::error!("signals-failed", "The stop signals could not be taken: {e}");
            return 1;
        }
    };
    // Pictures are tens of megabytes: always map them fresh, so freeing one gives the memory back at once.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1024 * 1024);
    }
    let notifier = Arc::new(DBusNotifier::session());
    // `ASTROGRAPH_COMPOSITOR_WAIT_MS` shortens how long a missing compositor is waited for, for tests.
    let mut timing = Timing::default();
    if let Some(ms) = std::env::var("ASTROGRAPH_COMPOSITOR_WAIT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        timing.gone_after = Duration::from_millis(ms);
    }
    let overlay = Arc::new(OverlaySelector::start_with(
        OverlayConfig::default(),
        Deps::default_settings_path(&dirs),
        notifier.clone(),
        Box::new(server::request_stop),
        timing,
        OverlaySelector::folder_chooser(),
    ));
    let clipboard = Arc::new(Clipboard::new(
        std::env::var("ASTROGRAPH_DATA_CONTROL")
            .ok()
            .and_then(|w| Protocol::parse(&w)),
    ));
    let thumbs = Arc::new(Thumbs::new({
        let (clipboard, dirs, notifier) = (clipboard.clone(), dirs.clone(), notifier.clone());
        move || thumb::Config {
            clipboard: clipboard.clone(),
            config_home: dirs.config_home.clone(),
            data_home: dirs.data_home(),
            notifier: notifier.clone(),
            settings_path: Deps::default_settings_path(&dirs),
            dirs: dirs.clone(),
        }
    }));
    crate::keys_offer::offer_in_background(Deps::default_settings_path(&dirs));
    let recordings = Arc::new(Recordings::new(
        Arc::new(ScreenSigns::new(dirs.config_home.clone())),
        notifier.clone(),
        thumbs.clone(),
    ));
    let service = Service::new(Deps {
        recordings,
        selector: Some(overlay.clone()),
        screens: Box::new(LiveScreens::new(overlay)),
        clipboard,
        thumbs,
        notifier,
        shutter: Arc::new(crate::sound::SystemShutter::default()),
        settings_path: Deps::default_settings_path(&dirs),
        dirs,
        clock: || chrono::Local::now().naive_local(),
    });
    server::run(&listener, &service, &stop);
    service.abort();
    // A card of the keys offer must not outlive the service: its buttons would have nobody to answer.
    let _ = crate::keys_offer::Offer::service()
        .close_card()
        .recv_timeout(Duration::from_secs(1));
    cosmic_ext_log::debug!("stopping", "service stopping");
    drop(claim);
    0
}

/// Removes the log files that version 0.2.6 and earlier wrote in the state folder.
fn remove_old_log() {
    if let Some(dir) = crate::settings::state_dir() {
        for name in ["log", "log.1"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
}
