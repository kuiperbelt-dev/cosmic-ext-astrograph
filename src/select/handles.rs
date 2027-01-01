//! The eight handles of a video region, which is adjusted before it is recorded: where they are, what a press
//! grabs, and what dragging that does to the region.

use crate::geometry::{Point, Rect};

/// How far from a handle's middle a press still takes it, in logical pixels.
const REACH: f64 = 12.0;

/// What a press takes hold of: the edges that follow the pointer, each -1 (left or top), 0 (neither) or 1 (right
/// or bottom). Neither axis is the whole region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grab {
    pub x: i8,
    pub y: i8,
}

impl Grab {
    /// The region itself, which keeps its size.
    pub const MOVE: Grab = Grab { x: 0, y: 0 };
}

/// The corners and edge middles, row by row from the top left.
pub const HANDLES: [Grab; 8] = [
    Grab { x: -1, y: -1 },
    Grab { x: 0, y: -1 },
    Grab { x: 1, y: -1 },
    Grab { x: -1, y: 0 },
    Grab { x: 1, y: 0 },
    Grab { x: -1, y: 1 },
    Grab { x: 0, y: 1 },
    Grab { x: 1, y: 1 },
];

fn coordinate(side: i8, start: f64, length: f64) -> f64 {
    start + length * f64::from(side + 1) / 2.0
}

/// What a press at `p` takes of `region`: the nearest handle in reach, else the region when `p` is inside it.
/// Inward a handle reaches a third of the region at most, so a small region can still be moved.
pub fn grab_at(region: &Rect, p: Point) -> Option<Grab> {
    let reach = |side: i8, d: f64, length: f64| {
        let inward = match side {
            -1 => d > 0.0,
            1 => d < 0.0,
            _ => false,
        };
        let limit = if inward || side == 0 {
            REACH.min(length / 3.0)
        } else {
            REACH
        };
        d.abs() <= limit
    };
    HANDLES
        .into_iter()
        .filter_map(|g| {
            let dx = p.x - coordinate(g.x, region.x, region.w);
            let dy = p.y - coordinate(g.y, region.y, region.h);
            (reach(g.x, dx, region.w) && reach(g.y, dy, region.h)).then(|| (g, dx.hypot(dy)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
        .or_else(|| region.contains(p).then_some(Grab::MOVE))
}

/// `start` after the pointer went `(dx, dy)` with `grab` held. An edge stops at the screen's `bounds` and may be
/// dragged past the opposite one.
pub fn drag(grab: Grab, start: Rect, (dx, dy): (f64, f64), bounds: &Rect) -> Rect {
    if grab == Grab::MOVE {
        return start.translated_within(bounds, dx, dy);
    }
    let edges = |side: i8, from: f64, to: f64, d: f64, min: f64, max: f64| match side {
        -1 => ((from + d).clamp(min, max), to),
        1 => (from, (to + d).clamp(min, max)),
        _ => (from, to),
    };
    let (left, right) = edges(grab.x, start.x, start.right(), dx, bounds.x, bounds.right());
    let (top, bottom) = edges(
        grab.y,
        start.y,
        start.bottom(),
        dy,
        bounds.y,
        bounds.bottom(),
    );
    Rect::from_points(Point::new(left, top), Point::new(right, bottom))
}
