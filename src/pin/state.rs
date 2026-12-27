//! Where a pinned picture is and how big, and when two clicks make a double click. No Wayland.
//!
//! Positions are the screen's logical coordinates. The pin's surface covers the whole screen, so pointer positions
//! are already in these coordinates and moving the pin never moves the surface under the pointer.

use crate::geometry::{Point, Rect};

/// The pin starts no larger than this share of the screen, each way.
const START_SHARE: f64 = 0.5;
/// The longest side never goes below this.
const MIN_SIDE: f64 = 48.0;
/// This much of the pin always stays on the screen, each way, so it can be grabbed again.
const KEEP_VISIBLE: f64 = 40.0;
/// One scroll step changes the size by this factor.
const STEP: f64 = 1.1;
/// Two presses this close in time and place are a double click.
const DOUBLE_MS: u64 = 400;
const DOUBLE_DISTANCE: f64 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    /// Top left corner.
    pub pos: Point,
    /// The size drawn: whole logical pixels, never below 1.
    pub w: f64,
    pub h: f64,
    /// The picture's width over its height.
    aspect: f64,
    /// The width before rounding, so many small zoom steps add up and the shape does not drift.
    width: f64,
    screen: (f64, f64),
}

impl Pin {
    /// A pin for a `w` x `h` pixel picture on a screen of `screen` logical pixels at `scale`: its natural size,
    /// shrunk to half the screen if larger, and centered.
    pub fn new(w: u32, h: u32, scale: f64, screen: (f64, f64)) -> Pin {
        let (nw, nh) = (f64::from(w) / scale, f64::from(h) / scale);
        let fit = (START_SHARE * screen.0 / nw)
            .min(START_SHARE * screen.1 / nh)
            .min(1.0);
        let pw = (nw * fit).round().max(1.0);
        let ph = (pw * nh / nw).round().max(1.0);
        Pin {
            pos: Point::new(
                ((screen.0 - pw) / 2.0).round(),
                ((screen.1 - ph) / 2.0).round(),
            ),
            w: pw,
            h: ph,
            aspect: nw / nh,
            width: pw,
            screen,
        }
    }

    /// The screen is now `screen` logical pixels: the pin shrinks if it no longer fits and stays reachable.
    pub fn set_screen(&mut self, screen: (f64, f64)) {
        self.screen = screen;
        self.set_width(self.width);
        self.keep_on_screen();
    }

    /// The smallest and largest width: the longest side is at least [`MIN_SIDE`] and the pin fits the screen.
    fn width_limits(&self) -> (f64, f64) {
        let (sw, sh) = self.screen;
        let max_w = sw.min(sh * self.aspect);
        let min_w = MIN_SIDE / (1.0f64).max(1.0 / self.aspect);
        (min_w.min(max_w), max_w)
    }

    /// Sets the width, clamped, and derives the drawn size from it.
    fn set_width(&mut self, width: f64) {
        let (lo, hi) = self.width_limits();
        self.width = width.clamp(lo, hi);
        self.w = self.width.round().max(1.0);
        self.h = (self.width / self.aspect).round().max(1.0);
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.pos.x, self.pos.y, self.w, self.h)
    }

    pub fn contains(&self, p: Point) -> bool {
        self.rect().contains(p)
    }

    fn keep_on_screen(&mut self) {
        let (sw, sh) = self.screen;
        self.pos.x = self.pos.x.clamp(KEEP_VISIBLE - self.w, sw - KEEP_VISIBLE);
        self.pos.y = self.pos.y.clamp(KEEP_VISIBLE - self.h, sh - KEEP_VISIBLE);
    }

    /// Moves the pin so the point of it that was `grab` from its top left is under `pointer`.
    pub fn drag(&mut self, grab: Point, pointer: Point) {
        self.pos = Point::new(pointer.x - grab.x, pointer.y - grab.y);
        self.keep_on_screen();
    }

    /// Resizes by `steps` scroll steps (positive is larger), keeping the point under `at` where it is.
    pub fn zoom(&mut self, steps: f64, at: Point) {
        let rel = ((at.x - self.pos.x) / self.w, (at.y - self.pos.y) / self.h);
        self.set_width(self.width * STEP.powf(steps));
        self.pos = Point::new(at.x - rel.0 * self.w, at.y - rel.1 * self.h);
        self.keep_on_screen();
    }
}

/// The side of the close button in the pin's top right corner, and its distance from the edges.
const CLOSE: f64 = 32.0;
const CLOSE_PAD: f64 = 6.0;

/// The close button of a pin at `pin`: in its top right corner, smaller on a pin too small for it.
pub fn close_rect(pin: Rect) -> Rect {
    let side = CLOSE.min(pin.w).min(pin.h);
    let pad = CLOSE_PAD
        .min((pin.w - side) / 2.0)
        .min((pin.h - side) / 2.0);
    Rect::new(pin.right() - side - pad, pin.y + pad, side, side)
}

/// An entry of a pin's right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Copy,
    MarkUp,
    Close,
}

pub const ENTRIES: [(Entry, &str); 3] = [
    (Entry::Copy, "Copy"),
    (Entry::MarkUp, "Mark up"),
    (Entry::Close, "Close"),
];
pub const MENU_W: f64 = 144.0;
pub const MENU_ROW: f64 = 32.0;
pub const MENU_PAD: f64 = 4.0;

/// Where the menu opened at `at` lies: below and right of the pointer, moved as far as the screen needs.
pub fn menu_rect(at: Point, screen: (f64, f64)) -> Rect {
    let h = ENTRIES.len() as f64 * MENU_ROW + 2.0 * MENU_PAD;
    // The pointer starts inside the menu, so leaving it is a move the person made.
    let x = (at.x - MENU_PAD).min(screen.0 - MENU_W).max(0.0);
    let y = (at.y - MENU_PAD).min(screen.1 - h).max(0.0);
    Rect::new(x.round(), y.round(), MENU_W, h)
}

/// The row of the entry numbered `i` in a menu at `menu`.
pub fn row_rect(menu: Rect, i: usize) -> Rect {
    Rect::new(
        menu.x + MENU_PAD,
        menu.y + MENU_PAD + i as f64 * MENU_ROW,
        menu.w - 2.0 * MENU_PAD,
        MENU_ROW,
    )
}

/// The entry under `p`.
pub fn entry_at(menu: Rect, p: Point) -> Option<Entry> {
    ENTRIES
        .iter()
        .enumerate()
        .find(|(i, _)| row_rect(menu, *i).contains(p))
        .map(|(_, (e, _))| *e)
}

/// Finds double clicks among presses.
#[derive(Default)]
pub struct DoubleClick {
    last: Option<(u64, Point)>,
}

impl DoubleClick {
    /// A press at `now` milliseconds at `p`. True when it is the second of a double click; a third press starts
    /// over.
    pub fn press(&mut self, now: u64, p: Point) -> bool {
        let double = self.last.is_some_and(|(t, q)| {
            now.saturating_sub(t) <= DOUBLE_MS && (p.x - q.x).hypot(p.y - q.y) <= DOUBLE_DISTANCE
        });
        self.last = if double { None } else { Some((now, p)) };
        double
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64) = (1920.0, 1080.0);

    #[test]
    fn a_big_picture_starts_at_half_the_screen_and_centered() {
        // 3440 x 1440 fits 960 x 540 by width: 960 / 2.38889 = 401.86.
        let p = Pin::new(3440, 1440, 1.0, SCREEN);
        assert_eq!((p.w, p.h), (960.0, 402.0));
        assert_eq!((p.pos.x, p.pos.y), (480.0, 339.0));
    }

    #[test]
    fn a_small_picture_keeps_its_natural_size_at_the_screens_scale() {
        let p = Pin::new(200, 100, 2.0, SCREEN);
        assert_eq!((p.w, p.h), (100.0, 50.0));
        assert_eq!((p.pos.x, p.pos.y), (910.0, 515.0));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_in_place() {
        let mut p = Pin::new(100, 50, 1.0, SCREEN);
        p.pos = Point::new(10.0, 10.0);
        // The pin's center, one step up: 100 * 1.1 = 110 wide, 55 high.
        p.zoom(1.0, Point::new(60.0, 35.0));
        assert_eq!((p.w, p.h), (110.0, 55.0));
        assert_eq!((p.pos.x, p.pos.y), (5.0, 7.5));
        // A corner stays put too.
        let mut q = Pin::new(100, 50, 1.0, SCREEN);
        q.pos = Point::new(500.0, 500.0);
        q.zoom(1.0, Point::new(500.0, 500.0));
        assert_eq!((q.pos.x, q.pos.y), (500.0, 500.0));
    }

    #[test]
    fn scrolling_down_shrinks_and_the_size_stops_at_48_and_at_the_screen() {
        let mut p = Pin::new(200, 100, 1.0, SCREEN);
        p.zoom(-1.0, Point::new(100.0, 50.0));
        assert_eq!(p.w, 182.0); // 200 / 1.1 = 181.8
        p.zoom(-100.0, Point::new(100.0, 50.0));
        assert_eq!((p.w, p.h), (48.0, 24.0));
        p.zoom(100.0, Point::new(100.0, 50.0));
        // Twice as wide as high: 1080 high would be 2160 wide, so the screen's width limits it.
        assert_eq!((p.w, p.h), (1920.0, 960.0));
    }

    #[test]
    fn a_tall_picture_stops_at_48_on_its_long_side() {
        let mut p = Pin::new(100, 400, 1.0, SCREEN);
        p.zoom(-100.0, Point::new(0.0, 0.0));
        assert_eq!((p.w, p.h), (12.0, 48.0));
    }

    #[test]
    fn dragging_puts_the_grabbed_point_under_the_pointer() {
        let mut p = Pin::new(200, 100, 1.0, SCREEN);
        p.drag(Point::new(10.0, 10.0), Point::new(300.0, 200.0));
        assert_eq!((p.pos.x, p.pos.y), (290.0, 190.0));
    }

    #[test]
    fn the_pin_cannot_be_dragged_off_the_screen_entirely() {
        let mut p = Pin::new(200, 100, 1.0, SCREEN);
        p.drag(Point::new(0.0, 0.0), Point::new(-5000.0, -5000.0));
        assert_eq!((p.pos.x, p.pos.y), (-160.0, -60.0));
        p.drag(Point::new(0.0, 0.0), Point::new(9000.0, 9000.0));
        assert_eq!((p.pos.x, p.pos.y), (1880.0, 1040.0));
    }

    #[test]
    fn the_close_button_sits_in_the_top_right_corner_and_stays_on_a_tiny_pin() {
        let r = close_rect(Rect::new(100.0, 50.0, 200.0, 100.0));
        assert_eq!((r.x, r.y, r.w, r.h), (262.0, 56.0, 32.0, 32.0));
        let tiny = close_rect(Rect::new(0.0, 0.0, 48.0, 12.0));
        assert_eq!((tiny.x, tiny.y, tiny.w, tiny.h), (36.0, 0.0, 12.0, 12.0));
    }

    #[test]
    fn the_menu_opens_under_the_pointer_and_stays_on_the_screen() {
        // Three rows of 32 and 4 above and below: 104 high.
        let m = menu_rect(Point::new(500.0, 300.0), SCREEN);
        assert_eq!((m.x, m.y, m.w, m.h), (496.0, 296.0, 144.0, 104.0));
        let corner = menu_rect(Point::new(1919.0, 1079.0), SCREEN);
        assert_eq!((corner.x, corner.y), (1776.0, 976.0));
        assert_eq!(entry_at(m, Point::new(550.0, 310.0)), Some(Entry::Copy));
        assert_eq!(entry_at(m, Point::new(550.0, 340.0)), Some(Entry::MarkUp));
        assert_eq!(entry_at(m, Point::new(550.0, 370.0)), Some(Entry::Close));
        assert_eq!(entry_at(m, Point::new(550.0, 298.0)), None);
    }

    #[test]
    fn a_double_click_is_two_presses_close_in_time_and_place() {
        let mut d = DoubleClick::default();
        assert!(!d.press(0, Point::new(10.0, 10.0)));
        assert!(d.press(300, Point::new(12.0, 11.0)));
        // The pair is used up.
        assert!(!d.press(400, Point::new(12.0, 11.0)));
        assert!(d.press(500, Point::new(12.0, 11.0)));
        assert!(!d.press(2000, Point::new(0.0, 0.0)));
        assert!(!d.press(2401, Point::new(0.0, 0.0)));
        assert!(!d.press(3000, Point::new(0.0, 0.0)));
        assert!(!d.press(3100, Point::new(50.0, 0.0)));
        assert!(d.press(3400, Point::new(50.0, 0.0)));
    }

    #[test]
    fn zooming_out_and_back_in_keeps_the_picture_shape() {
        let mut p = Pin::new(1000, 700, 1.0, SCREEN);
        let at = Point::new(960.0, 540.0);
        for _ in 0..40 {
            p.zoom(-1.0, at);
        }
        for _ in 0..40 {
            p.zoom(1.0, at);
        }
        let off = (p.w / p.h) / (1000.0 / 700.0) - 1.0;
        assert!(
            off.abs() < 0.005,
            "{}x{} is {:.1}% off",
            p.w,
            p.h,
            off * 100.0
        );
    }

    #[test]
    fn small_scroll_steps_add_up_on_a_small_pin() {
        let mut p = Pin::new(400, 300, 1.0, SCREEN);
        let at = Point::new(960.0, 540.0);
        for _ in 0..30 {
            p.zoom(-1.0, at);
        }
        let before = p.w;
        for _ in 0..100 {
            p.zoom(0.066, at);
        }
        assert!(p.w > before * 1.2, "{before} grew to {}", p.w);
    }

    #[test]
    fn a_thin_pin_never_gets_a_zero_side() {
        let mut p = Pin::new(4, 900, 1.0, SCREEN);
        p.zoom(-20.0, Point::new(960.0, 540.0));
        assert!(p.rect().w >= 1.0 && p.rect().h >= 1.0, "{}x{}", p.w, p.h);
    }

    #[test]
    fn a_smaller_screen_shrinks_the_pin_to_fit_and_keeps_its_shape() {
        // 1000 x 700 starts at 685 x 480 on 1920 x 1080 (half the height); on 800 x 600 it is 800 wide at most.
        let mut p = Pin::new(1000, 700, 1.0, (1920.0, 1080.0));
        for _ in 0..20 {
            p.zoom(1.0, Point::new(960.0, 540.0));
        }
        p.set_screen((800.0, 600.0));
        assert_eq!((p.w, p.h), (800.0, 560.0));
        assert!(p.pos.x >= KEEP_VISIBLE - p.w && p.pos.x <= 800.0 - KEEP_VISIBLE);
    }
}
