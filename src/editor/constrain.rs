//! What Shift does while drawing, and how a pen stroke is smoothed.

use super::marks::Pt;

/// `to` moved to the nearest multiple of 45 degrees around `from`, keeping the length.
pub fn straight(from: Pt, to: Pt) -> Pt {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return to;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    Pt::new(from.x + len * angle.cos(), from.y + len * angle.sin())
}

/// `to` moved so the box from `corner` to it is square, growing to the longer side and keeping the drag's direction.
pub fn square(corner: Pt, to: Pt) -> Pt {
    let (dx, dy) = (to.x - corner.x, to.y - corner.y);
    let side = dx.abs().max(dy.abs());
    let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
    Pt::new(corner.x + sign(dx) * side, corner.y + sign(dy) * side)
}

/// Whether `p` is far enough from the last kept point to be worth keeping.
pub fn far_enough(last: Pt, p: Pt, min: f32) -> bool {
    last.dist(p) >= min
}

/// Rounds the corners of a stroke: two passes of cutting each corner at a quarter and three quarters of
/// its segments. The first and last points stay where they are.
pub fn smooth(pts: &[Pt]) -> Vec<Pt> {
    let mut cur = pts.to_vec();
    for _ in 0..2 {
        if cur.len() < 3 {
            break;
        }
        let mut next = Vec::with_capacity(cur.len() * 2);
        next.push(cur[0]);
        for w in cur.windows(2) {
            let (a, b) = (w[0], w[1]);
            next.push(Pt::new(0.75 * a.x + 0.25 * b.x, 0.75 * a.y + 0.25 * b.y));
            next.push(Pt::new(0.25 * a.x + 0.75 * b.x, 0.25 * a.y + 0.75 * b.y));
        }
        next.push(cur[cur.len() - 1]);
        cur = next;
    }
    cur
}
