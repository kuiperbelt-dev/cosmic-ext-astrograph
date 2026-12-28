//! What the service asks of the thumbnails, and when.

use super::tests::*;
use super::*;
use crate::place::Place;
use std::time::Duration;

fn events(r: &Rig) -> Vec<String> {
    r.events.lock().unwrap().clone()
}

/// The job runs `show` after it frees the phase, so wait for the last event.
fn wait_for(r: &Rig, last: &str) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let e = events(r);
        if e.last().is_some_and(|l| l == last) {
            return e;
        }
        assert!(Instant::now() < deadline, "never saw {last:?}: {e:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn add(screen: &str, scale: &str, size: &str) -> String {
    format!("add {SHOT} {screen} {scale} {size}")
}

#[test]
fn a_screen_capture_hides_the_thumbnails_first_and_adds_one_for_the_saved_file() {
    let r = rig(Setup::default());
    r.service.handle(Request::Screen(None, Place::Usual));
    assert_eq!(
        wait_for(&r, "show"),
        vec!["hide", "capture", &add("DP-1", "1", "6x4"), "show"]
    );
}

#[test]
fn a_canceled_selection_brings_the_thumbnails_back_and_adds_none() {
    let sel = selector_with(vec![Ok(Selected {
        outcome: Outcome::Cancel,
        screens: vec![screen("DP-1", 6, 4, 1.0)],
        window: None,
    })]);
    let r = rig(Setup {
        selector: Some(sel),
        ..Setup::default()
    });
    r.service.handle(Request::Region(Place::Usual));
    assert_eq!(wait_for(&r, "show"), vec!["hide", "select", "show"]);
}
