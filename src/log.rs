//! The service's log: `$XDG_STATE_HOME/cosmic-ext-astrograph/log`, rotated at 1 MB.
//!
//! Every line starts with a local timestamp. Lines carry sizes, timings and error codes; callers never pass window
//! titles, picture contents or folders.

use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{Local, NaiveDateTime};

/// A file is rotated to `log.1` before it would grow past this.
pub const LIMIT: u64 = 1_000_000;

/// The folder `log` and the key receipt live in: `$XDG_STATE_HOME/cosmic-ext-astrograph`, else
/// `$HOME/.local/state/cosmic-ext-astrograph`.
pub fn state_dir() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = var("XDG_STATE_HOME").or_else(|| var("HOME").map(|h| h.join(".local/state")))?;
    Some(base.join(crate::settings::APP_DIR))
}

/// `2026-12-18 20:42:10.123 text`, on one line.
pub fn format_line(time: &NaiveDateTime, text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("{} {flat}\n", time.format("%Y-%m-%d %H:%M:%S%.3f"))
}

/// An append-only file that moves itself aside when it is full.
pub struct Log {
    path: PathBuf,
    file: File,
    size: u64,
    limit: u64,
}

impl Log {
    pub fn open(path: &Path, limit: u64) -> io::Result<Log> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let size = file.metadata()?.len();
        Ok(Log {
            path: path.to_owned(),
            file,
            size,
            limit,
        })
    }

    fn rotated(&self) -> PathBuf {
        let mut name = self.path.as_os_str().to_owned();
        name.push(".1");
        PathBuf::from(name)
    }

    /// Appends one finished line, rotating first when it would not fit.
    pub fn write_line(&mut self, line: &str) -> io::Result<()> {
        if self.size > 0 && self.size + line.len() as u64 > self.limit {
            fs::rename(&self.path, self.rotated())?;
            self.file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            self.size = 0;
        }
        self.file.write_all(line.as_bytes())?;
        self.size += line.len() as u64;
        Ok(())
    }
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// Starts logging to the state folder. Without it lines go to standard error.
pub fn init() -> io::Result<PathBuf> {
    let dir = state_dir().ok_or_else(|| io::Error::other("no HOME or XDG_STATE_HOME"))?;
    let path = dir.join("log");
    init_at(&path)?;
    Ok(path)
}

/// Starts logging to the file at `path`.
pub fn init_at(path: &Path) -> io::Result<()> {
    *LOG.lock().unwrap() = Some(Log::open(path, LIMIT)?);
    Ok(())
}

pub fn write(text: &str) {
    let line = format_line(&Local::now().naive_local(), text);
    if let Some(log) = LOG.lock().unwrap().as_mut() {
        let _ = log.write_line(&line);
        if !io::stderr().is_terminal() {
            return;
        }
    }
    // A closed standard error must not take the service down.
    let _ = io::stderr().write_all(line.as_bytes());
}

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::log::write(&format!($($t)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_log_moves_to_dot_one_and_starts_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut log = Log::open(&path, 30).unwrap();
        log.write_line("0123456789\n").unwrap();
        log.write_line("abcdefghij\n").unwrap();
        assert!(!dir.path().join("log.1").exists(), "22 bytes fit in 30");
        log.write_line("KLMNOPQRS\n").unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("log.1")).unwrap(),
            "0123456789\nabcdefghij\n"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "KLMNOPQRS\n");
    }
}
