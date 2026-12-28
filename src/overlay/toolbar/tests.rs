use super::*;
use crate::overlay::bar_layout::Offer;

/// Eight pixels a character for body text and six for small text, so every size below is worked out by hand.
fn body(s: &str) -> i32 {
    8 * s.chars().count() as i32
}
fn small(s: &str) -> i32 {
    6 * s.chars().count() as i32
}

fn options() -> Options {
    Options {
        save_to: SaveTo::Screenshots,
        ctrl_to: None,
        timer: Timer::None,
        show_pointer: false,
        remember: false,
        show_thumbnail: true,
        show_magnifier: false,
        copy_to_clipboard: true,
        shutter_sound: true,
    }
}

fn bar_on(screen: (i32, i32), offer: bool) -> Toolbar {
    let mut t = Toolbar::new(options(), Mode::Region, offer, false);
    t.relayout(screen, &body, &small);
    t
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn center(t: &Toolbar, item: Item) -> Point {
    let r = t.layout().rect_of(item).unwrap();
    p(
        f64::from(r.x) + f64::from(r.w) / 2.0,
        f64::from(r.y) + f64::from(r.h) / 2.0,
    )
}

fn click(t: &mut Toolbar, item: Item) -> Vec<Effect> {
    let at = center(t, item);
    assert!(t.press(at).used);
    t.release(at).effects
}

#[test]
fn a_point_finds_the_button_under_it_and_the_gaps_belong_to_no_button() {
    let t = bar_on((1000, 700), false);
    let l = t.layout();
    assert_eq!(l.item_at(p(276.0, 620.0)), Some(Item::Screen));
    assert_eq!(l.item_at(p(367.9, 620.0)), Some(Item::Screen));
    assert_eq!(l.item_at(p(368.0, 620.0)), Some(Item::Window));
    assert_eq!(l.item_at(p(626.0, 620.0)), Some(Item::Options));
    assert_eq!(l.item_at(p(700.0, 620.0)), Some(Item::Cancel));
    // The padding of the bar and the gap before Options are on the toolbar but on no button.
    assert_eq!(l.item_at(p(260.0, 600.0)), None);
    assert!(l.covers(p(260.0, 600.0)));
    assert_eq!(l.item_at(p(576.0, 625.0)), None);
    assert!(l.covers(p(576.0, 625.0)));
    // Outside.
    assert!(!l.covers(p(255.0, 620.0)));
    assert!(!l.covers(p(744.0, 620.0)));
    assert!(!l.covers(p(500.0, 595.0)));
    assert!(!l.covers(p(500.0, 652.0)));
}

#[test]
fn a_press_on_the_toolbar_is_swallowed_with_its_release_and_a_press_elsewhere_is_not() {
    let mut t = bar_on((1000, 700), false);
    let on = p(284.0, 600.0); // bar padding, no button
    let h = t.press(on);
    assert!(h.used && h.effects.is_empty());
    assert!(
        t.release(p(100.0, 100.0)).used,
        "the release is swallowed wherever it happens"
    );
    assert!(!t.release(p(100.0, 100.0)).used, "and only once");
    assert!(!t.press(p(100.0, 100.0)).used);
    assert!(!t.release(p(100.0, 100.0)).used);
}

#[test]
fn a_click_needs_the_release_on_the_same_button() {
    let mut t = bar_on((1000, 700), false);
    let down = center(&t, Item::Window);
    t.press(down);
    let h = t.release(center(&t, Item::Region));
    assert!(h.used && h.effects.is_empty());
    assert_eq!(t.mode, Mode::Region);
    assert_eq!(
        click(&mut t, Item::Window),
        vec![Effect::Mode(Mode::Window)]
    );
    assert_eq!(t.mode, Mode::Window);
    assert_eq!(click(&mut t, Item::Screen), vec![Effect::TakeScreen]);
}

#[test]
fn options_open_by_click_and_a_click_outside_closes_them_without_starting_anything() {
    let mut t = bar_on((1000, 700), false);
    assert!(click(&mut t, Item::Options).is_empty());
    assert!(t.panel_open());
    t.relayout((1000, 700), &body, &small);
    let h = t.press(p(50.0, 50.0));
    assert!(
        h.used,
        "the press that closes the panel never reaches the selection"
    );
    assert!(!t.panel_open());
    assert!(t.release(p(50.0, 50.0)).used);
    assert!(
        !t.press(p(50.0, 50.0)).used,
        "the next press is the selection's"
    );
}

#[test]
fn every_option_row_changes_exactly_its_own_field() {
    let mut t = bar_on((1000, 700), false);
    click(&mut t, Item::Options);
    t.relayout((1000, 700), &body, &small);
    let mut want = options();
    want.save_to = SaveTo::Desktop;
    assert_eq!(
        click(&mut t, Item::Save(Dest::Desktop)),
        vec![Effect::Changed(want.clone())]
    );
    want.save_to = SaveTo::Clipboard;
    assert_eq!(
        click(&mut t, Item::Save(Dest::Clipboard)),
        vec![Effect::Changed(want.clone())]
    );
    want.save_to = SaveTo::Screenshots;
    assert_eq!(
        click(&mut t, Item::Save(Dest::Screenshots)),
        vec![Effect::Changed(want.clone())]
    );
    want.timer = Timer::Secs10;
    assert_eq!(
        click(&mut t, Item::Timer(Timer::Secs10)),
        vec![Effect::Changed(want.clone())]
    );
    want.timer = Timer::Secs5;
    assert_eq!(
        click(&mut t, Item::Timer(Timer::Secs5)),
        vec![Effect::Changed(want.clone())]
    );
    want.show_pointer = true;
    assert_eq!(
        click(&mut t, Item::ShowPointer),
        vec![Effect::Changed(want.clone())]
    );
    want.remember = true;
    assert_eq!(
        click(&mut t, Item::Remember),
        vec![Effect::Changed(want.clone())]
    );
    want.show_thumbnail = false;
    assert_eq!(
        click(&mut t, Item::ShowThumbnail),
        vec![Effect::Changed(want.clone())]
    );
    want.show_magnifier = true;
    assert_eq!(
        click(&mut t, Item::ShowMagnifier),
        vec![Effect::Changed(want.clone())]
    );
    want.copy_to_clipboard = false;
    assert_eq!(
        click(&mut t, Item::CopyToClipboard),
        vec![Effect::Changed(want.clone())]
    );
    want.shutter_sound = false;
    assert_eq!(
        click(&mut t, Item::ShutterSound),
        vec![Effect::Changed(want.clone())]
    );
    want.show_pointer = false;
    assert_eq!(
        click(&mut t, Item::ShowPointer),
        vec![Effect::Changed(want)]
    );
}

#[test]
fn escape_closes_the_options_first_and_only_then_lets_the_selection_cancel() {
    let mut t = bar_on((1000, 700), false);
    t.key(Nav::Options);
    t.relayout((1000, 700), &body, &small);
    assert!(t.key(Nav::Escape).used);
    assert!(!t.panel_open());
    assert_eq!(t.focus(), None);
    assert!(
        !t.key(Nav::Escape).used,
        "the second Escape is the selection's"
    );
    // Escape with the keyboard on the bar leaves the bar and still cancels.
    t.key(Nav::Focus);
    assert!(!t.key(Nav::Escape).used);
    assert_eq!(t.focus(), None);
}

fn done(text: &str, undo: bool, failed: bool) -> KeysDone {
    KeysDone {
        text: text.into(),
        set: undo,
        undo,
        failed,
    }
}

fn texts(t: &Toolbar) -> Vec<&str> {
    t.layout().labels.iter().map(|l| l.text.as_str()).collect()
}

#[test]
fn set_up_shows_keys_set_with_undo_clear_of_where_set_up_was() {
    let mut t = bar_on((1000, 700), true);
    let set_up = t.layout().rect_of(Item::SetUp).unwrap();
    let box_before = t.layout().offer.unwrap();
    assert_eq!(click(&mut t, Item::SetUp), vec![Effect::InstallKeys]);
    t.keys_done(done("Keys set", true, false));
    t.relayout((1000, 700), &body, &small);
    assert_eq!(texts(&t), vec!["Keys set"]);
    assert_eq!(t.layout().offer, Some(box_before), "nothing moves");
    let undo = t.layout().rect_of(Item::Undo).expect("Undo");
    assert!(undo.right() <= set_up.x, "{undo:?} is under {set_up:?}");
    assert!(t.layout().rect_of(Item::Close).is_none());
    assert_eq!(click(&mut t, Item::Undo), vec![Effect::RemoveKeys]);
    assert_eq!(*t.offer(), Offer::None);
}

#[test]
fn the_keys_switch_binds_and_gives_back_and_shows_a_failure_on_itself() {
    let mut t = bar_on((1000, 700), false);
    click(&mut t, Item::Options);
    t.relayout((1000, 700), &body, &small);
    assert_eq!(t.keys_note(), "Super+Shift+S and Print Screen");
    assert_eq!(click(&mut t, Item::KeysSwitch), vec![Effect::InstallKeys]);
    t.keys_done(done("Keys set", true, false));
    t.relayout((1000, 700), &body, &small);
    assert!(t.keys_set);
    assert_eq!(t.layout().offer, None, "the switch is the answer");
    assert_eq!(t.keys_note(), "Super+Shift+S and Print Screen");
    assert_eq!(click(&mut t, Item::KeysSwitch), vec![Effect::RemoveKeys]);
    t.keys_done(done("Could not remove the keys", false, true));
    t.relayout((1000, 700), &body, &small);
    assert_eq!(t.keys_note(), "Could not remove the keys");
    assert_eq!(t.layout().offer, None);
}

#[test]
fn the_question_about_the_ctrl_keys_answers_with_its_own_effects() {
    for (button, effect) in [
        (Item::SetUp, Effect::InstallCtrlKeys),
        (Item::NotNow, Effect::DismissCtrlOffer),
    ] {
        let mut t = bar_on((1000, 800), false);
        t.offer_ctrl_keys();
        t.relayout((1000, 800), &body, &small);
        assert_eq!(click(&mut t, button), vec![effect]);
    }
}
