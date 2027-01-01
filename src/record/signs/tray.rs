//! The icon in the panel: a StatusNotifierItem on the session bus. It needs no screen of its own, so it is there
//! however the recording is laid out. A click stops the recording. A panel that sends the middle click pauses and
//! resumes with it.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedValue, Type, Value};

use super::{Ask, Stage};

const PATH: &str = "/StatusNotifierItem";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ICON: &str = "media-record-symbolic";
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

struct Item {
    asks: Sender<Ask>,
    stage: Arc<Mutex<Stage>>,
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
        fl!("record-icon-title")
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
        ICON
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon: ICON.to_owned(),
            pixmaps: Vec::new(),
            title: fl!("record-icon-tip"),
            text: String::new(),
        }
    }
}

/// The icon is in the panel for as long as this lives.
pub struct Tray {
    _conn: zbus::blocking::Connection,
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
        Ok(Tray { _conn: conn })
    }
}
