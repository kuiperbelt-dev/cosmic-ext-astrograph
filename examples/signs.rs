//! Shows the signs of a recording in a nested compositor, one stage after another, and prints what is done with
//! them. For testing: it refuses to start unless `ASTROGRAPH_NESTED_DISPLAY` names the `WAYLAND_DISPLAY` it would
//! use and that display is not in the live session's runtime directory.
//!
//! ```text
//! signs [--screen NAME] [--seconds N] [--hold] [--from counting|running|paused|saving] [X,Y,W,H]
//! ```
//! Without a rectangle the whole screen is recorded. Each stage lasts `N` seconds (4); `--hold` keeps the first one
//! until Stop. Pause and Resume change the stage, Stop goes to Saving and ends.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use cosmic_ext_astrograph::geometry::Rect;
use cosmic_ext_astrograph::record::signs::{Area, Ask, ScreenSigns, Signs, Stage};

fn refuse(why: &str) -> ! {
    eprintln!("signs example: {why}");
    std::process::exit(2);
}

fn say(line: &str) {
    println!("{} {line}", chrono::Local::now().format("%H:%M:%S%.3f"));
}

fn main() {
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    if display.is_empty()
        || std::env::var("ASTROGRAPH_NESTED_DISPLAY").ok().as_deref() != Some(display.as_str())
    {
        refuse("set ASTROGRAPH_NESTED_DISPLAY to the nested compositor's WAYLAND_DISPLAY");
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    if runtime.is_empty()
        || runtime == format!("/run/user/{}", unsafe { libc::getuid() })
        || std::env::var_os("DISPLAY").is_some()
    {
        refuse("this is the live session");
    }

    let (mut screen, mut seconds, mut hold) = ("WINIT-0".to_owned(), 4, false);
    let (mut from, mut region) = ("counting".to_owned(), None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| refuse("a value is missing"));
        match arg.as_str() {
            "--screen" => screen = value(),
            "--seconds" => seconds = value().parse().unwrap_or_else(|_| refuse("--seconds")),
            "--hold" => hold = true,
            "--from" => from = value(),
            rect => {
                let v: Vec<f64> = rect.split(',').filter_map(|n| n.parse().ok()).collect();
                let [x, y, w, h] = v[..] else {
                    refuse("the region is X,Y,W,H");
                };
                region = Some(Rect::new(x, y, w, h));
            }
        }
    }
    let step = Duration::from_secs(seconds);
    let running = |before| Stage::Running {
        since: Instant::now(),
        before,
    };
    let mut stage = match from.as_str() {
        "counting" => Stage::Counting {
            until: Instant::now() + Duration::from_secs(3),
        },
        "running" => running(Duration::ZERO),
        "paused" => Stage::Paused {
            length: Duration::from_secs(3723),
        },
        "saving" => Stage::Saving,
        _ => refuse("--from"),
    };

    let config_home = std::env::var_os("XDG_CONFIG_HOME").unwrap_or_default();
    let signs = ScreenSigns::new(config_home.into());
    let (tx, asks) = mpsc::channel();
    signs.open(
        Area {
            screen,
            region,
            window: false,
        },
        stage,
        tx,
    );
    say(&format!(
        "STAGE {} any sign: {}",
        name(stage),
        signs.any_sign()
    ));
    let mut next = Instant::now()
        + match stage {
            Stage::Counting { until } => until.saturating_duration_since(Instant::now()),
            _ => step,
        };
    let mut paused_once = false;
    loop {
        let wait = if hold && !matches!(stage, Stage::Saving) {
            Duration::from_secs(3600)
        } else {
            next.saturating_duration_since(Instant::now())
        };
        let length = match stage {
            Stage::Running { since, before } => before + since.elapsed(),
            Stage::Paused { length } => length,
            _ => Duration::ZERO,
        };
        stage = match asks.recv_timeout(wait) {
            Ok(ask) => {
                say(&format!("ASK {ask:?}"));
                match ask {
                    Ask::Stop => {
                        hold = false;
                        Stage::Saving
                    }
                    Ask::Pause => Stage::Paused { length },
                    Ask::Resume => running(length),
                }
            }
            Err(RecvTimeoutError::Timeout) => match stage {
                Stage::Counting { .. } => running(Duration::ZERO),
                Stage::Running { since, before } if !paused_once => {
                    paused_once = true;
                    Stage::Paused {
                        length: before + since.elapsed(),
                    }
                }
                Stage::Running { .. } => Stage::Saving,
                Stage::Paused { length } => running(length),
                Stage::Saving => break,
            },
            Err(RecvTimeoutError::Disconnected) => break,
        };
        next = Instant::now() + step;
        signs.stage(stage);
        say(&format!("STAGE {}", name(stage)));
    }
    signs.close();
    say("CLOSED");
}

fn name(stage: Stage) -> &'static str {
    match stage {
        Stage::Counting { .. } => "counting",
        Stage::Running { .. } => "running",
        Stage::Paused { .. } => "paused",
        Stage::Saving => "saving",
    }
}
