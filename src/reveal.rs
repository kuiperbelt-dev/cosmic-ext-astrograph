//! "Show in Files": the file, picked out in the file manager.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::thumb::actions::file_uri;

const FILES: &str = "org.freedesktop.FileManager1";

/// Asks a running file manager to pick out `file`; with none running, opens the folder it is in with whatever
/// the desktop opens folders with. Waits for both, so call it off the interface's thread.
pub fn show(file: &Path) -> io::Result<()> {
    if ask_files(file).is_ok_and(|asked| asked) {
        return Ok(());
    }
    let folder = file.parent().unwrap_or(file);
    let status = Command::new("xdg-open")
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("xdg-open failed"))
    }
}

/// Whether a file manager that is already running took the request. None is started for it: that could bring up
/// one the person does not use.
fn ask_files(file: &Path) -> zbus::Result<bool> {
    let conn = zbus::blocking::Connection::session()?;
    let bus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
    if !bus.name_has_owner(FILES.try_into()?)? {
        return Ok(false);
    }
    let path = "/org/freedesktop/FileManager1";
    conn.call_method(
        Some(FILES),
        path,
        Some(FILES),
        "ShowItems",
        &(vec![file_uri(file)], ""),
    )?;
    Ok(true)
}
