//! The desktop and active window captures through the whole service, with made-up screens.

use super::tests::*;
use super::*;
use crate::place::Place;

fn two_screens() -> Setup {
    Setup {
        screens: Some(vec![("A", 4, 2, 1.0), ("B", 2, 2, 1.0)]),
        origins: vec![(0.0, 0.0), (4.0, 0.0)],
        ..Setup::default()
    }
}

#[test]
fn the_desktop_is_every_screen_in_one_picture_arranged_as_the_screens_are() {
    let r = rig(two_screens());
    let reply = r.service.handle(Request::Desktop(Place::Usual));
    assert_eq!(reply, Reply::Ok(format!("saved {SHOT} and copied")));
    let (w, h, color, pixels) = decode(&r.file(SHOT));
    assert_eq!((w, h, color), (6, 2, png::ColorType::Rgb));
    #[rustfmt::skip]
    let want = [
        // Row 0: screen A's x = 0..3, then screen B's x = 0..1.
        0, 100, 200,  1, 101, 201,  2, 102, 202,  3, 103, 203,  0, 100, 200,  1, 101, 201,
        // Row 1.
        10, 110, 210,  11, 111, 211,  12, 112, 212,  13, 113, 213,  10, 110, 210,  11, 111, 211,
    ];
    assert_eq!(pixels, want);
    assert_eq!(r.copies(), vec![r.file(SHOT)]);
}

#[test]
fn copy_puts_the_desktop_on_the_clipboard_and_saves_no_file() {
    let r = rig(two_screens());
    let reply = r.service.handle(Request::Desktop(Place::Copy));
    assert_eq!(reply, Reply::Ok("copied".into()));
    assert!(r.shots().is_empty());
    assert_eq!(r.copies().len(), 1);
}

#[test]
fn a_key_pressed_twice_quickly_takes_one_picture() {
    let r = rig(Setup::default());
    r.service.handle(Request::Desktop(Place::Usual));
    let second = r.service.handle(Request::Desktop(Place::Usual));
    assert!(matches!(second, Reply::Ok(t) if t.starts_with("ignored")));
    assert_eq!(r.shots(), vec![SHOT]);
}

#[test]
fn the_active_window_is_saved_with_transparent_corners() {
    let r = rig(Setup {
        window_on: Some("DP-1"),
        ..Setup::default()
    });
    let reply = r.service.handle(Request::ActiveWindow(Place::Usual));
    assert_eq!(reply, Reply::Ok(format!("saved {SHOT} and copied")));
    let (w, h, color, pixels) = decode(&r.file(SHOT));
    assert_eq!((w, h, color), (2, 2, png::ColorType::Rgba));
    assert_eq!(
        pixels,
        vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 0, 0, 0, 0, 255, 255]
    );
    let seen = r.events.lock().unwrap().clone();
    assert!(
        // The screen's scale of 2, although the window's picture is at 1: the card is drawn at the screen's.
        seen.contains(&format!("add {SHOT} DP-1 2 6x4")),
        "events: {seen:?}"
    );
}

#[test]
fn with_no_focused_window_nothing_is_saved_and_a_notification_says_so() {
    let r = rig(Setup::default());
    let reply = r.service.handle(Request::ActiveWindow(Place::Usual));
    assert_eq!(reply, Reply::Error("no window has the focus".into()));
    assert!(r.shots().is_empty());
    assert!(r.copies().is_empty());
    assert_eq!(
        r.notices(),
        vec![(
            "Nothing to capture".to_owned(),
            "No window is active. Click a window, then press the key again.".to_owned()
        )]
    );
}
