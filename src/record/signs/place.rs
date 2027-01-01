//! Where the border and the pill go: pure arithmetic on whole logical pixels of one screen.
//!
//! The recorder crops the screen's picture to the region's pixels, rounding its edges outward. Nothing of ours may
//! reach into those pixels, so the border and the pill stay outside [`hole`].

use crate::geometry::Rect;
use crate::overlay::IRect;

/// Thickness of the line around a recorded region.
pub const BORDER: i32 = 2;
/// Between the border and the pill.
const GAP: i32 = 8;
/// Between a screen's bottom edge and a pill that has a screen to itself.
const MARGIN: i32 = 24;

/// The smallest rectangle of whole logical pixels holding every real pixel the recording takes, at `scale` real
/// pixels per logical pixel. Where the scale puts the edge or the border's thickness between real pixels it keeps
/// one real pixel more, so that the compositor's rounding of a surface's place and size cannot reach inside.
pub fn hole(region: &Rect, scale: f64) -> IRect {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    // Logical values a hair off a whole real pixel count as that pixel.
    let snap = |v: f64| (v * 1e6).round() / 1e6;
    let thick = snap(f64::from(BORDER) * scale).fract() == 0.0;
    let low = |edge: f64| {
        let pixel = snap(edge * scale).floor();
        let at = snap(pixel / scale).floor();
        let exact = thick && snap(at * scale).fract() == 0.0;
        (if exact {
            at
        } else {
            snap((pixel - 1.0) / scale).floor()
        }) as i32
    };
    let high = |edge: f64| {
        let pixel = snap(edge * scale).ceil();
        let at = snap(pixel / scale).ceil();
        let exact = thick && snap(at * scale).fract() == 0.0;
        (if exact {
            at
        } else {
            snap((pixel + 1.0) / scale).ceil()
        }) as i32
    };
    let (x, y) = (low(region.x), low(region.y));
    IRect::new(x, y, high(region.right()) - x, high(region.bottom()) - y)
}

/// The border's top, bottom, left and right lines around `hole`. A side with no room on the screen is `None`.
pub fn strips(hole: IRect, screen: (i32, i32)) -> [Option<IRect>; 4] {
    let bounds = IRect::new(0, 0, screen.0, screen.1);
    let wide = hole.w + 2 * BORDER;
    [
        IRect::new(hole.x - BORDER, hole.y - BORDER, wide, BORDER),
        IRect::new(hole.x - BORDER, hole.bottom(), wide, BORDER),
        IRect::new(hole.x - BORDER, hole.y, BORDER, hole.h),
        IRect::new(hole.right(), hole.y, BORDER, hole.h),
    ]
    .map(|strip| strip.clip(&bounds))
}

/// The pill's place beside a region on the region's own screen: below it, else above, else right, else left.
/// `None` when it fits nowhere outside the region.
fn beside(hole: IRect, screen: (i32, i32), size: (i32, i32)) -> Option<(i32, i32)> {
    let (w, h) = size;
    let bounds = IRect::new(0, 0, screen.0, screen.1);
    let center = (hole.x + (hole.w - w) / 2).clamp(0, (screen.0 - w).max(0));
    let level = (hole.bottom() - h).clamp(0, (screen.1 - h).max(0));
    let away = BORDER + GAP;
    [
        (center, hole.bottom() + away),
        (center, hole.y - away - h),
        (hole.right() + away, level),
        (hole.x - away - w, level),
    ]
    .into_iter()
    .find(|&(x, y)| IRect::new(x, y, w, h).inside(&bounds))
}

/// The screen and place of the pill. `home` is the recorded screen's index; `hole` the recorded region on it, or
/// `None` for a whole screen. A pill that has no room outside the recording on `home` goes to the bottom center of
/// another screen; with no other screen there is none. While a `window` is recorded it goes to `home` in any case.
pub fn pill(
    screens: &[(i32, i32)],
    home: usize,
    hole: Option<IRect>,
    window: bool,
    size: (i32, i32),
) -> Option<(usize, i32, i32)> {
    if let Some(hole) = hole
        && let Some((x, y)) = beside(hole, *screens.get(home)?, size)
    {
        return Some((home, x, y));
    }
    let (other, &(w, h)) = screens
        .iter()
        .enumerate()
        .find(|(i, _)| (*i == home) == window)?;
    Some((
        other,
        ((w - size.0) / 2).max(0),
        (h - size.1 - MARGIN).max(0),
    ))
}

/// Where a pill at `from` that is dragged to `to` goes: it stays on the screen and never enters the region or
/// its border, sliding along them instead.
pub fn dragged(
    from: (i32, i32),
    to: (i32, i32),
    size: (i32, i32),
    screen: (i32, i32),
    hole: Option<IRect>,
) -> (i32, i32) {
    let keep = hole.map(|r| {
        IRect::new(
            r.x - BORDER,
            r.y - BORDER,
            r.w + 2 * BORDER,
            r.h + 2 * BORDER,
        )
    });
    let to = (
        to.0.clamp(0, (screen.0 - size.0).max(0)),
        to.1.clamp(0, (screen.1 - size.1).max(0)),
    );
    let free =
        |&(x, y): &(i32, i32)| keep.is_none_or(|k| !IRect::new(x, y, size.0, size.1).overlaps(&k));
    [to, (to.0, from.1), (from.0, to.1)]
        .into_iter()
        .find(free)
        .unwrap_or(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_stays_out_of_the_recorded_pixels() {
        let size = (200, 48);
        let one = [(1000, 800)];
        let two = [(1000, 800), (1920, 1080)];
        let region = |x, y, w, h| Some(IRect::new(x, y, w, h));
        // Below, then above when the region reaches the bottom.
        assert_eq!(
            pill(&one, 0, region(300, 100, 400, 300), false, size),
            Some((0, 400, 410))
        );
        assert_eq!(
            pill(&one, 0, region(300, 500, 400, 300), false, size),
            Some((0, 400, 442))
        );
        // The full height: right of it.
        assert_eq!(
            pill(&one, 0, region(100, 0, 400, 800), false, size),
            Some((0, 510, 752))
        );
        // No room: the other screen's bottom center, or no pill.
        assert_eq!(
            pill(&two, 0, region(0, 0, 1000, 800), false, size),
            Some((1, 860, 1008))
        );
        assert_eq!(pill(&one, 0, region(0, 0, 1000, 800), false, size), None);
        assert_eq!(pill(&one, 0, None, false, size), None);
        // Dragged at the region, it stops outside.
        let hole = region(300, 100, 400, 300);
        assert_eq!(
            dragged((400, 410), (420, 200), size, one[0], hole),
            (420, 410)
        );
        // A region at a scale of 1.5 keeps the real pixels it touches.
        assert_eq!(
            hole_of(101.0, 101.0, 100.0, 100.0, 1.5),
            (100, 100, 102, 102)
        );
        // At 1.25 the border is two and a half pixels thick, which may be drawn as three.
        assert_eq!(
            hole_of(100.0, 100.0, 300.0, 200.0, 1.25),
            (99, 99, 302, 202)
        );
    }

    fn hole_of(x: f64, y: f64, w: f64, h: f64, scale: f64) -> (i32, i32, i32, i32) {
        let r = hole(&Rect::new(x, y, w, h), scale);
        (r.x, r.y, r.w, r.h)
    }
}
