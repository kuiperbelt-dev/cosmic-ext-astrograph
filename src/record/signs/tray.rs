//! The icon in the panel: a StatusNotifierItem on the session bus. It needs no screen of its own, so it is there
//! however the recording is laid out. A click stops the recording. A panel that sends the middle click pauses and
//! resumes with it.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedValue, Type, Value};

use super::{Ask, Stage};
use crate::overlay::icons::render_svg;

const PATH: &str = "/StatusNotifierItem";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
/// A stop button in red, which no panel recolors: recording is on, and a click ends it.
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="11" fill="#e01b24"/><rect x="7.5" y="7.5" width="9" height="9" rx="1.5" fill="#ffffff"/></svg>"##;
/// The same place without the button: the file is being finished, and a click does nothing.
const SAVING_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="11" fill="#77767b"/><g fill="#ffffff"><circle cx="7" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="17" cy="12" r="1.8"/></g></svg>"##;
/// The sizes it is offered in, in pixels.
const SIZES: [u32; 4] = [24, 32, 48, 64];
/// How long the bus or the watcher may take to answer.
const PATIENCE: Duration = Duration::from_secs(2);

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

/// Icon name, pictures, title and text.
#[derive(serde::Serialize, Type, Value, OwnedValue)]
struct ToolTip {
    icon: String,
    pixmaps: Pixmaps,
    title: String,
    text: String,
}

/// An icon as the protocol wants it: alpha, red, green, blue, not premultiplied.
fn pixmaps(icon: &str) -> Pixmaps {
    SIZES
        .iter()
        .map(|&px| {
            let mut bytes = render_svg(icon, px);
            for p in bytes.chunks_exact_mut(4) {
                let a = p[3];
                let plain = |c: u8| match a {
                    0 => 0,
                    _ => (u32::from(c) * 255 / u32::from(a)).min(255) as u8,
                };
                let (r, g, b) = (plain(p[0]), plain(p[1]), plain(p[2]));
                p.copy_from_slice(&[a, r, g, b]);
            }
            (px as i32, px as i32, bytes)
        })
        .collect()
}

struct Item {
    asks: Sender<Ask>,
    stage: Arc<Mutex<Stage>>,
}

impl Item {
    fn saving(&self) -> bool {
        *self.stage.lock().unwrap() == Stage::Saving
    }

    fn picture(&self) -> Pixmaps {
        pixmaps(if self.saving() { SAVING_ICON } else { ICON })
    }
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.asks.send(Ask::Stop);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let ask = match *self.stage.lock().unwrap() {
            Stage::Running { .. } => Ask::Pause,
            Stage::Paused { .. } => Ask::Resume,
            Stage::Counting { .. } | Stage::Saving => return,
        };
        let _ = self.asks.send(ask);
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: String) {}

    /// Some panels hand over a token before a click; nothing is opened, so there is no use for it.
    fn provide_xdg_activation_token(&self, _token: String) {}

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "cosmic-ext-astrograph-recording"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        if self.saving() {
            fl!("record-saving")
        } else {
            fl!("record-icon-title")
        }
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        self.picture()
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon: String::new(),
            pixmaps: self.picture(),
            title: if self.saving() {
                fl!("record-saving")
            } else {
                fl!("record-icon-tip")
            },
            text: String::new(),
        }
    }
}

/// The icon is in the panel for as long as this lives.
pub struct Tray {
    conn: zbus::blocking::Connection,
}

impl Tray {
    /// Puts the icon up. `None`, with one line in the log, when there is no panel to take it.
    pub fn register(asks: Sender<Ask>, stage: Arc<Mutex<Stage>>) -> Option<Tray> {
        match Tray::connect(Item { asks, stage }) {
            Ok(tray) => Some(tray),
            Err(e) => {
                // The error's own text can carry the bus address, which is a path.
                let kind = match e {
                    zbus::Error::MethodError(name, _, _) => name.as_str().to_owned(),
                    zbus::Error::InputOutput(io) => format!("io {:?}", io.kind()),
                    _ => "no session bus".to_owned(),
                };
                cosmic_ext_log::warning!(
                    "panel-icon-failed",
                    "The panel icon for the recording could not be shown: {kind}"
                );
                None
            }
        }
    }

    fn connect(item: Item) -> zbus::Result<Tray> {
        let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let conn = Builder::session()?
            .serve_at(PATH, item)?
            .name(name.as_str())?
            .method_timeout(PATIENCE)
            .build()?;
        conn.call_method(
            Some(WATCHER),
            "/StatusNotifierWatcher",
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &name.as_str(),
        )?;
        Ok(Tray { conn })
    }

    /// Has the panel read the icon and its words again.
    pub fn changed(&self) {
        for signal in ["NewTitle", "NewIcon", "NewToolTip"] {
            let _ = self.conn.emit_signal(
                None::<&str>,
                PATH,
                "org.kde.StatusNotifierItem",
                signal,
                &(),
            );
        }
    }
}
