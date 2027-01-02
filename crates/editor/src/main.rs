//! cosmic-ext-astrograph-editor FILE: the markup editor window. `cosmic-ext-astrograph edit FILE` starts it.
//! An MP4 file opens in the window that trims recordings instead.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
#[path = "../../../src/say.rs"]
mod say;
#[macro_use]
mod fl;
mod app;
mod exit;
mod help;
mod holders;
mod icons;
mod panel;
mod surface;
mod text;
mod trim;
mod words;

use std::path::PathBuf;

const USAGE: &str = "usage: cosmic-ext-astrograph-editor FILE | --version | --help";

fn main() {
    // --help and --version print their answer alone: the start is noted only for a window.
    let start = match std::env::args_os().nth(1) {
        Some(a) if !a.as_encoded_bytes().starts_with(b"-") => cosmic_ext_log::start,
        _ => cosmic_ext_log::start_quietly,
    };
    start("cosmic-ext-astrograph-editor", env!("CARGO_PKG_VERSION"));
    // Only the service ends on a login item that is off, so the answer does not matter here.
    let _ = cosmic_ext_astrograph::carried::take_over(&[]);
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect()
    {
        Ok(a) => a,
        Err(_) => {
            say!("{USAGE}");
            std::process::exit(2);
        }
    };
    let file = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--version" | "-V"] => {
            answer!("cosmic-ext-astrograph-editor {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        ["--help" | "-h"] => {
            answer!("{USAGE}");
            return;
        }
        [file] => PathBuf::from(file),
        _ => {
            say!("{USAGE}");
            std::process::exit(2);
        }
    };
    if file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    {
        std::process::exit(trim::run(file));
    }
    std::process::exit(app::run(file));
}
