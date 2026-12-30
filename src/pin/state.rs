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

pub const ENTRIES: [Entry; 3] = [Entry::Copy, Entry::MarkUp, Entry::Close];

impl Entry {
    pub fn label(self) -> String {
        match self {
            Entry::Copy => fl!("copy"),
            Entry::MarkUp => fl!("mark-up"),
            Entry::Close => fl!("close"),
        }
    }
}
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
        .map(|(_, e)| *e)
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
    fn the_pin_cannot_be_dragged_off_the_screen_entirely() {
        let mut p = Pin::new(200, 100, 1.0, SCREEN);
        p.drag(Point::new(0.0, 0.0), Point::new(-5000.0, -5000.0));
        assert_eq!((p.pos.x, p.pos.y), (-160.0, -60.0));
        p.drag(Point::new(0.0, 0.0), Point::new(9000.0, 9000.0));
        assert_eq!((p.pos.x, p.pos.y), (1880.0, 1040.0));
    }

    #[test]
    fn a_thin_pin_never_gets_a_zero_side() {
        let mut p = Pin::new(4, 900, 1.0, SCREEN);
        p.zoom(-20.0, Point::new(960.0, 540.0));
        assert!(p.rect().w >= 1.0 && p.rect().h >= 1.0, "{}x{}", p.w, p.h);
    }
}
