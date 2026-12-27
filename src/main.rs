//! cosmic-ext-astrograph
//!
//!   serve                       the resident service (started on demand or at login)
//!   region | window             open the selection; the same command again closes it
//!   screen [NAME]               capture a whole screen
//!   desktop [--copy]            every screen in one picture, at once
//!   window --active [--copy]    the window with the focus, at once
//!   edit FILE                   open a picture in the markup editor
//!   cancel | status | quit
//!   --version | --help
//!   keys install [--replace] [--mac] | remove | status

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;

use std::process::ExitCode;

use cosmic_ext_astrograph::service::protocol::Request;
use cosmic_ext_astrograph::{carried, client, edit, keys, serve};

const USAGE: &str = "usage: cosmic-ext-astrograph serve | region | window | window --active [--copy] | screen [NAME] | desktop [--copy] | edit FILE | cancel | status | quit | keys install [--replace] [--mac] | keys remove | keys status | --version | --help";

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
    if !carried::take_over(&args) {
        return ExitCode::SUCCESS;
    }
    let code = match args.as_slice() {
        ["serve"] => serve::run(),
        ["region"] => client::run(Request::Region),
        ["window"] => client::run(Request::Window),
        ["desktop"] => client::run(Request::Desktop { copy: false }),
        ["desktop", "--copy"] => client::run(Request::Desktop { copy: true }),
        ["window", "--active"] => client::run(Request::ActiveWindow { copy: false }),
        ["window", "--active", "--copy"] => client::run(Request::ActiveWindow { copy: true }),
        ["screen"] => client::run(Request::Screen(None)),
        ["screen", name] => client::run(Request::Screen(Some((*name).to_owned()))),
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
