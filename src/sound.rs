//! The shutter sound: the desktop sound theme's own file, played by PipeWire's `pw-play` or PulseAudio's `paplay`.
//!
//! The service holds no audio connection. Each sound is a short-lived program on a helper thread, so a sound server
//! that hangs or is missing delays no picture; a sound that cannot play is only logged.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How many sounds may play at once; more are dropped.
const MAX_AT_ONCE: usize = 3;

/// The sound lasts under a second. A player still running after this is stuck.
const LIMIT: Duration = Duration::from_secs(5);

/// Names from the freedesktop sound naming specification, best first.
const NAMES: [&str; 2] = ["screen-capture", "camera-shutter"];

/// The players, best first, with the arguments that go before the file. Both mark the sound as an event, so it
/// follows the volume of system sounds.
const PLAYERS: [(&str, &[&str]); 2] = [
    ("pw-play", &["--media-role=Notification", "--latency=20ms"]),
    ("paplay", &["--property=media.role=event"]),
];

/// Plays the sound of a picture being taken. Never blocks the caller.
pub trait Shutter: Send + Sync {
    fn click(&self);
}

/// Plays through the user's sound server.
#[derive(Default)]
pub struct SystemShutter {
    playing: Arc<AtomicUsize>,
}

impl Shutter for SystemShutter {
    fn click(&self) {
        if self.playing.fetch_add(1, Ordering::SeqCst) >= MAX_AT_ONCE {
            self.playing.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let playing = self.playing.clone();
        let started = std::thread::Builder::new()
            .name("shutter".into())
            .spawn(move || {
                let path = std::env::var_os("PATH");
                let data = std::env::var_os("XDG_DATA_DIRS");
                if let Err(why) = play(path.as_deref(), data.as_deref(), LIMIT) {
                    cosmic_ext_log::debug!("no-sound", "no shutter sound: {why}");
                }
                playing.fetch_sub(1, Ordering::SeqCst);
            });
        if started.is_err() {
            self.playing.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The shutter sound in the `sounds/freedesktop` folders of `data_dirs`, or of the standard folders when unset.
fn sound_file(data_dirs: Option<&OsStr>) -> Option<PathBuf> {
    let dirs = match data_dirs {
        Some(d) if !d.is_empty() => d,
        _ => OsStr::new("/usr/local/share:/usr/share"),
    };
    let dirs: Vec<PathBuf> = std::env::split_paths(dirs).collect();
    NAMES
        .iter()
        .flat_map(|name| {
            dirs.iter()
                .map(move |d| d.join(format!("sounds/freedesktop/stereo/{name}.oga")))
        })
        .find(|p| p.is_file())
}

fn is_program(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Plays the sound with the first installed player that manages to, and waits for it to end.
fn play(path: Option<&OsStr>, data_dirs: Option<&OsStr>, limit: Duration) -> Result<(), String> {
    let file = sound_file(data_dirs).ok_or("no sound file is installed")?;
    let mut why = "no player is installed".to_owned();
    for (name, args) in PLAYERS {
        let Some(program) = std::env::split_paths(path.unwrap_or_default())
            .map(|d| d.join(name))
            .find(|p| is_program(p))
        else {
            continue;
        };
        match run(&program, args, &file, limit) {
            Ok(()) => return Ok(()),
            Err(e) => why = format!("{name} {e}"),
        }
    }
    Err(why)
}

fn run(program: &Path, args: &[&str], file: &Path, limit: Duration) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("did not start: {:?}", e.kind()))?;
    let begun = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("failed".into()),
            Ok(None) if begun.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("was stopped".into());
            }
        }
    }
}
