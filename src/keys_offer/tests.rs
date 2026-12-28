use super::*;
use crate::notify::fake::Fake;
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::thread::JoinHandle;

fn path(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("settings.ron")
}

fn answered(dir: &tempfile::TempDir) -> bool {
    Settings::load(&path(dir)).settings.keys_offer_answered
}

/// Counts what the offer did.
#[derive(Default)]
struct Calls {
    installed: AtomicU32,
    opened: AtomicU32,
}

fn count(c: &AtomicU32) -> u32 {
    c.load(Ordering::SeqCst)
}

/// Runs `offer_once` against the fake daemon on a thread.
fn run(offer: &Arc<Offer>, dir: &tempfile::TempDir, calls: &Arc<Calls>) -> JoinHandle<bool> {
    let (offer, path, calls) = (offer.clone(), path(dir), calls.clone());
    std::thread::spawn(move || {
        offer
            .offer_once(
                &path,
                &|| false,
                || {
                    calls.installed.fetch_add(1, Ordering::SeqCst);
                    vec!["Done.".into()]
                },
                || {
                    calls.opened.fetch_add(1, Ordering::SeqCst);
                },
            )
            .unwrap()
    })
}

fn offer_on(fake: &Fake, state_dir: Option<PathBuf>) -> Arc<Offer> {
    Arc::new(Offer::new(Address::Bus(fake.address.clone()), state_dir))
}

#[test]
fn clicking_the_card_opens_a_selection_and_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::start();
    let (offer, calls) = (offer_on(&fake, None), Arc::new(Calls::default()));
    let job = run(&offer, &dir, &calls);
    let id = fake.next_posted().id;
    fake.action(id, "default");
    assert!(job.join().unwrap());
    assert_eq!((count(&calls.installed), count(&calls.opened)), (0, 1));
    // COSMIC closes the card as dismissed right after the click; that is not a "Not now".
    assert!(!answered(&dir), "the line in the selection still asks");
    assert!(due(&Settings::load(&path(&dir)).settings, false));
}

#[test]
fn the_set_up_action_installs_and_answers() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::start();
    let (offer, calls) = (offer_on(&fake, None), Arc::new(Calls::default()));
    let job = run(&offer, &dir, &calls);
    let id = fake.next_posted().id;
    fake.action(id, "set-up");
    job.join().unwrap();
    assert_eq!((count(&calls.installed), count(&calls.opened)), (1, 0));
    assert!(answered(&dir));
    let result = fake.next_posted();
    assert_eq!(
        (result.summary.as_str(), result.body.as_str()),
        ("Astrograph keys", "Done.")
    );
    assert!(result.actions.is_empty());
}

#[test]
fn the_not_now_action_answers_without_installing() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::start();
    let (offer, calls) = (offer_on(&fake, None), Arc::new(Calls::default()));
    let job = run(&offer, &dir, &calls);
    let id = fake.next_posted().id;
    fake.action(id, "not-now");
    job.join().unwrap();
    assert_eq!(count(&calls.installed), 0);
    assert!(answered(&dir));
}

#[test]
fn an_action_from_a_program_that_does_not_own_the_service_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::start();
    let (offer, calls) = (offer_on(&fake, None), Arc::new(Calls::default()));
    let job = run(&offer, &dir, &calls);
    let id = fake.next_posted().id;
    fake.stranger_action(id, "set-up");
    fake.action(id, "not-now");
    job.join().unwrap();
    assert_eq!(count(&calls.installed), 0);
}

// The decisions that need no daemon.

#[test]
fn keys_already_set_up_are_not_offered() {
    let dir = tempfile::tempdir().unwrap();
    let offer = Offer::new(Address::Session, None);
    let asked = Cell::new(false);
    let got = offer.offer_with(
        &path(&dir),
        &|| true,
        || {
            asked.set(true);
            Ok(Answer::SetUp)
        },
        Vec::new,
        || {},
        |_| {},
    );
    assert_eq!(got, Ok(false));
    assert!(!asked.get());
}
