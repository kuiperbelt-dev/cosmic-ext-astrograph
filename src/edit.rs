//! `edit FILE`: starts the editor window, which is a separate program so the service never loads libcosmic.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const EDITOR: &str = "cosmic-ext-astrograph-editor";

/// The editor program that sits beside `exe`.
pub fn editor_beside(exe: &Path) -> PathBuf {
    exe.with_file_name(EDITOR)
}

/// Replaces this process with the editor on `file`. Only returns, with the exit code, when it cannot start.
pub fn run(file: &str) -> i32 {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            cosmic_ext_log::error!(
                "editor-start-failed",
                "The editor could not be started: {e}"
            );
            return 1;
        }
    };
    let editor = editor_beside(&exe);
    let program = if editor.exists() {
        editor
    } else {
        PathBuf::from(EDITOR)
    };
    let err = Command::new(&program).arg(file).exec();
    cosmic_ext_log::error!(
        "editor-start-failed",
        "The editor could not be started: {:?}",
        err.kind()
    );
    1
}
