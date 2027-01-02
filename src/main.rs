//! cosmic-ext-astrograph
//!
//!   serve                       the resident service (started on demand or at login)
//!   region | window             open the selection; the same command again closes it
//!   screen [NAME]               capture a whole screen
//!   desktop                     every screen in one picture, at once
//!   window --active             the window with the focus, at once
//!                               each of these five takes one of --other | --copy | --save
//!   edit FILE                   open a picture in the markup editor, a recording in the trim window
//!   cancel | status | quit
//!   --version | --help
//!   keys install [--replace] [--mac] | remove | status

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;

use std::process::ExitCode;

use cosmic_ext_astrograph::place::Place;
use cosmic_ext_astrograph::service::protocol::Request;
use cosmic_ext_astrograph::{carried, client, edit, keys, serve};

const USAGE: &str = "usage: cosmic-ext-astrograph serve | region | window | window --active | screen [NAME] | desktop | edit FILE | cancel | status | quit | keys install [--replace] [--mac] | keys remove | keys status | --version | --help\nregion, window, screen and desktop take one of --other, --copy, --save";

/// The capture a command line names, `None` when it names none. Two places at once is an error.
fn capture(args: &[&str]) -> Option<Result<Request, ()>> {
    let (flags, words): (Vec<&str>, Vec<&str>) =
        args.iter().partition(|a| Place::from_flag(a).is_some());
    let at = flags
        .first()
        .and_then(|f| Place::from_flag(f))
        .unwrap_or_default();
    let request = match words.as_slice() {
        ["region"] => Request::Region(at),
        ["window"] => Request::Window(at),
        ["window", "--active"] => Request::ActiveWindow(at),
        ["desktop"] => Request::Desktop(at),
        ["screen"] => Request::Screen(None, at),
        ["screen", name] => Request::Screen(Some((*name).to_owned()), at),
        _ => return None,
    };
    Some(if flags.len() > 1 {
        Err(())
    } else {
        Ok(request)
    })
}

fn main() -> ExitCode {
    let Ok(args) = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<Vec<String>, _>>()
    else {
        say!("{USAGE}");
        return ExitCode::from(2);
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // The service notes its start; a client runs at every key press and does not.
    let start = match args.as_slice() {
        ["serve"] => cosmic_ext_log::start,
        _ => cosmic_ext_log::start_quietly,
    };
    start("cosmic-ext-astrograph", env!("CARGO_PKG_VERSION"));
    if !carried::take_over(&args) {
        return ExitCode::SUCCESS;
    }
    if let Some(wanted) = capture(&args) {
        let code = match wanted {
            Ok(request) => client::run(request),
            Err(()) => {
                say!("cosmic-ext-astrograph: choose one of --other, --copy and --save");
                2
            }
        };
        return ExitCode::from(code as u8);
    }
    let code = match args.as_slice() {
        ["serve"] => serve::run(),
        ["edit", file] => edit::run(file),
        ["--version" | "-V"] => {
            answer!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            0
        }
        ["--help" | "-h"] => {
            answer!("{USAGE}");
            0
        }
        ["quit"] => client::run(Request::Quit),
        ["cancel"] => client::run(Request::Cancel),
        ["status"] => client::run(Request::Status),
        ["keys", rest @ ..] => keys::run(rest),
        _ => {
            say!("{USAGE}");
            2
        }
    };
    ExitCode::from(code as u8)
}
