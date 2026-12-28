//! Where the overlay's small surfaces go: the dimmed areas, the border, the label and the magnifier. Pure
//! arithmetic on whole logical pixels, which is what a subsurface can sit on.

use crate::geometry::{Point, Rect};

/// A rectangle on whole logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// The part inside `bounds`, `None` when nothing is left.
    pub fn clip(&self, bounds: &IRect) -> Option<IRect> {
        let x0 = self.x.max(bounds.x);
        let y0 = self.y.max(bounds.y);
        let x1 = self.right().min(bounds.right());
        let y1 = self.bottom().min(bounds.bottom());
        (x1 > x0 && y1 > y0).then(|| IRect::new(x0, y0, x1 - x0, y1 - y0))
    }

    pub fn inside(&self, bounds: &IRect) -> bool {
        self.x >= bounds.x
            && self.y >= bounds.y
            && self.right() <= bounds.right()
            && self.bottom() <= bounds.bottom()
    }

    pub fn overlaps(&self, other: &IRect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

/// Thickness in logical pixels of the accent line around the lit area, and of the dark line outside it.
pub const ACCENT_WIDTH: i32 = 2;
pub const OUTLINE_WIDTH: i32 = 1;

/// The lit rectangle on whole logical pixels: each edge rounds to the nearest pixel, and it is at least one
/// pixel in each direction. `None` when it lies wholly outside the screen.
pub fn lit_rect(rect: &Rect, screen: (i32, i32)) -> Option<IRect> {
    let x0 = rect.x.round() as i32;
    let y0 = rect.y.round() as i32;
    let x1 = (rect.right().round() as i32).max(x0 + 1);
    let y1 = (rect.bottom().round() as i32).max(y0 + 1);
    IRect::new(x0, y0, x1 - x0, y1 - y0).clip(&IRect::new(0, 0, screen.0, screen.1))
}

/// Four rectangles that together cover a ring, in the order top, bottom, left, right.
pub type Ring = [Option<IRect>; 4];

/// Everything drawn on one screen besides the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The dimmed area: the screen minus the lit rectangle.
    pub dim: Ring,
    /// A line of `ACCENT_WIDTH` just outside the lit rectangle.
    pub accent: Ring,
    /// A line of `OUTLINE_WIDTH` outside the accent line, dark so the border reads on light content too.
    pub outline: Ring,
}

/// The dimmed area and the border for a screen of `screen` logical pixels. Without a lit rectangle the whole
/// screen is dimmed and there is no border.
pub fn frame(screen: (i32, i32), lit: Option<IRect>) -> Frame {
    let bounds = IRect::new(0, 0, screen.0, screen.1);
    let Some(lit) = lit else {
        return Frame {
            dim: [bounds.clip(&bounds), None, None, None],
            accent: [None; 4],
            outline: [None; 4],
        };
    };
    let (w, h) = screen;
    let side = |r: IRect| r.clip(&bounds);
    let dim = [
        side(IRect::new(0, 0, w, lit.y)),
        side(IRect::new(0, lit.bottom(), w, h - lit.bottom())),
        side(IRect::new(0, lit.y, lit.x, lit.h)),
        side(IRect::new(lit.right(), lit.y, w - lit.right(), lit.h)),
    ];
    let ring = |inner: IRect, width: i32| -> Ring {
        let outer = IRect::new(
            inner.x - width,
            inner.y - width,
            inner.w + 2 * width,
            inner.h + 2 * width,
        );
        [
            side(IRect::new(outer.x, outer.y, outer.w, width)),
            side(IRect::new(outer.x, inner.bottom(), outer.w, width)),
            side(IRect::new(outer.x, inner.y, width, inner.h)),
            side(IRect::new(inner.right(), inner.y, width, inner.h)),
        ]
    };
    let accent_outer = IRect::new(
        lit.x - ACCENT_WIDTH,
        lit.y - ACCENT_WIDTH,
        lit.w + 2 * ACCENT_WIDTH,
        lit.h + 2 * ACCENT_WIDTH,
    );
    Frame {
        dim,
        accent: ring(lit, ACCENT_WIDTH),
        outline: ring(accent_outer, OUTLINE_WIDTH),
    }
}

/// How far the label and magnifier sit from the pointer, so the pointer is never under them.
pub const POINTER_GAP: i32 = 18;
/// Space between the magnifier and the label.
pub const STACK_GAP: i32 = 4;

/// Where the magnifier and the size label go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub loupe: Option<IRect>,
    pub label: Option<IRect>,
}

/// Puts the magnifier and the label next to the pointer, in one column on the first side of the pointer where
/// both fit on the screen: below and right, below and left, above and right, above and left. Below the pointer
/// the magnifier comes first and the label under it; above, the label comes first and the magnifier is the
/// nearer to the pointer. Nothing of the column goes under `avoid`, the toolbar's parts: where no side of the
/// pointer is free, the column goes above all of them. On a screen too small for it, it is pushed inside as far as
/// it goes.
pub fn place(
    pointer: Point,
    screen: (i32, i32),
    loupe: Option<(i32, i32)>,
    label: Option<(i32, i32)>,
    avoid: &[IRect],
) -> Placement {
    let sizes: Vec<(bool, (i32, i32))> = [loupe.map(|s| (true, s)), label.map(|s| (false, s))]
        .into_iter()
        .flatten()
        .collect();
    if sizes.is_empty() {
        return Placement::default();
    }
    let column_w = sizes.iter().map(|(_, s)| s.0).max().unwrap_or(0);
    let column_h =
        sizes.iter().map(|(_, s)| s.1).sum::<i32>() + STACK_GAP * (sizes.len() as i32 - 1);
    let (px, py) = (pointer.x.round() as i32, pointer.y.round() as i32);
    let bounds = IRect::new(0, 0, screen.0, screen.1);

    let mut column = None;
    for (below, right) in [(true, true), (true, false), (false, true), (false, false)] {
        let x = if right {
            px + POINTER_GAP
        } else {
            px - POINTER_GAP - column_w
        };
        let y = if below {
            py + POINTER_GAP
        } else {
            py - POINTER_GAP - column_h
        };
        let candidate = IRect::new(x, y, column_w, column_h);
        if candidate.inside(&bounds) && !avoid.iter().any(|a| a.overlaps(&candidate)) {
            column = Some((candidate, below, right));
            break;
        }
    }
    let (column, below, right) = column.unwrap_or_else(|| {
        let x = (px + POINTER_GAP).clamp(0, (screen.0 - column_w).max(0));
        let under = avoid.iter().map(|a| a.y - STACK_GAP - column_h).min();
        let y = under.map_or(py + POINTER_GAP, |above| above.min(py + POINTER_GAP));
        let y = y.clamp(0, (screen.1 - column_h).max(0));
        (IRect::new(x, y, column_w, column_h), true, true)
    });

    // Items from the top of the column down: loupe then label below the pointer, label then loupe above it.
    let mut order = sizes;
    if !below {
        order.reverse();
    }
    let mut placement = Placement::default();
    let mut y = column.y;
    for (is_loupe, (w, h)) in order {
        let x = if right { column.x } else { column.right() - w };
        let rect = IRect::new(x, y, w, h);
        if is_loupe {
            placement.loupe = Some(rect);
        } else {
            placement.label = Some(rect);
        }
        y += h + STACK_GAP;
    }
    placement
}

/// The smallest length of at least `len` logical pixels that is a whole number of real pixels at `scale`, so a
/// buffer drawn in real pixels fills the surface exactly. A scale with no such length within a few pixels
/// (an odd fraction) falls back to `len` itself.
pub fn snap_logical(len: i32, scale: f64) -> i32 {
    for extra in 0..=8 {
        let l = len + extra;
        let real = f64::from(l) * scale;
        if (real - real.round()).abs() < 1e-6 {
            return l;
        }
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_logical_finds_whole_real_pixels() {
        assert_eq!(snap_logical(101, 1.0), 101);
        assert_eq!(snap_logical(101, 1.25), 104); // 104 * 1.25 = 130
        assert_eq!(snap_logical(101, 1.5), 102); // 153
        assert_eq!(snap_logical(101, 2.0), 101);
        // 121/120 has no whole result within 8 pixels: the length stays
        assert_eq!(snap_logical(101, 121.0 / 120.0), 101);
    }
}
