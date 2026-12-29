use super::*;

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
    let mut t = Toolbar::new(options(), Mode::Region, offer, &Default::default());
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
fn an_option_row_changes_its_own_field() {
    let mut t = bar_on((1000, 700), false);
    click(&mut t, Item::Options);
    t.relayout((1000, 700), &body, &small);
    let mut want = options();
    want.save_to = SaveTo::Clipboard;
    assert_eq!(
        click(&mut t, Item::Save(Dest::Clipboard)),
        vec![Effect::Changed(want.clone())]
    );
    want.timer = Timer::Secs5;
    assert_eq!(
        click(&mut t, Item::Timer(Timer::Secs5)),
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
