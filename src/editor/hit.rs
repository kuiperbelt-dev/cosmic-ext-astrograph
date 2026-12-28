//! Which mark is under the pointer, which handle of the selected mark is, and what dragging a handle does.

use super::constrain;
use super::marks::{Doc, Mark, Measure, Pt, Rect, Shape};

/// Distance from `p` to the segment `a`-`b`.
pub fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (vx, vy) = (b.x - a.x, b.y - a.y);
    let len2 = vx * vx + vy * vy;
    if len2 == 0.0 {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * vx + (p.y - a.y) * vy) / len2).clamp(0.0, 1.0);
    p.dist(Pt::new(a.x + t * vx, a.y + t * vy))
}

fn near_polyline(pts: &[Pt], p: Pt, reach: f32) -> bool {
    match pts {
        [] => false,
        [one] => one.dist(p) <= reach,
        _ => pts
            .windows(2)
            .any(|w| dist_to_segment(p, w[0], w[1]) <= reach),
    }
}

/// True when `p` is on `mark`, allowing `tol` pixels around its drawn outline. Outlines (rectangle, ellipse) are
/// hit on the line itself; text, steps and redactions on their whole box.
pub fn hit(mark: &Mark, p: Pt, tol: f32, m: &dyn Measure) -> bool {
    let reach = mark.stroke_width() / 2.0 + tol;
    match &mark.shape {
        Shape::Arrow { from, to } | Shape::Line { from, to } => {
            dist_to_segment(p, *from, *to) <= reach
        }
        Shape::Rect { a, b } => {
            let r = Rect::from_corners(*a, *b);
            let corners = [
                Pt::new(r.x0, r.y0),
                Pt::new(r.x1, r.y0),
                Pt::new(r.x1, r.y1),
                Pt::new(r.x0, r.y1),
            ];
            (0..4).any(|i| dist_to_segment(p, corners[i], corners[(i + 1) % 4]) <= reach)
        }
        Shape::Ellipse { a, b } => {
            let r = Rect::from_corners(*a, *b);
            let (rx, ry) = ((r.width() / 2.0).max(0.5), (r.height() / 2.0).max(0.5));
            let c = r.center();
            let d = ((p.x - c.x) / rx).hypot((p.y - c.y) / ry);
            (d - 1.0).abs() * rx.min(ry) <= reach
        }
        Shape::Pen { pts } | Shape::Highlight { pts } => near_polyline(pts, p, reach),
        Shape::Text { .. } | Shape::Redact { .. } => mark.bounds(m).grow(tol).contains(p),
        Shape::Step { at } => at.dist(p) <= mark.step_radius() + tol,
    }
}

/// The id of the topmost mark under `p`.
pub fn topmost(doc: &Doc, p: Pt, tol: f32, m: &dyn Measure) -> Option<u32> {
    doc.marks
        .iter()
        .rev()
        .find(|mark| hit(mark, p, tol, m))
        .map(|mark| mark.id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The handles a selected mark shows: its two ends for a line or arrow, else the corners of its box.
pub fn handles(mark: &Mark, m: &dyn Measure) -> Vec<(Handle, Pt)> {
    if let Shape::Arrow { from, to } | Shape::Line { from, to } = &mark.shape {
        return vec![(Handle::Start, *from), (Handle::End, *to)];
    }
    let b = mark.bounds(m);
    vec![
        (Handle::TopLeft, Pt::new(b.x0, b.y0)),
        (Handle::TopRight, Pt::new(b.x1, b.y0)),
        (Handle::BottomLeft, Pt::new(b.x0, b.y1)),
        (Handle::BottomRight, Pt::new(b.x1, b.y1)),
    ]
}

pub fn handle_at(mark: &Mark, p: Pt, tol: f32, m: &dyn Measure) -> Option<Handle> {
    handles(mark, m)
        .into_iter()
        .find(|(_, at)| at.dist(p) <= tol)
        .map(|(h, _)| h)
}

const MIN_SIZE: f32 = 1.0;
const MIN_TEXT: f32 = 6.0;

/// Moves `handle` of `mark` to `to`. With `shift` a line keeps to 45 degree angles and a box stays square.
pub fn drag_handle(mark: &mut Mark, handle: Handle, to: Pt, shift: bool, m: &dyn Measure) {
    if let Shape::Arrow { from, to: end } | Shape::Line { from, to: end } = &mut mark.shape {
        match handle {
            Handle::Start => {
                *from = if shift {
                    constrain::straight(*end, to)
                } else {
                    to
                }
            }
            _ => {
                *end = if shift {
                    constrain::straight(*from, to)
                } else {
                    to
                }
            }
        }
        return;
    }
    let old = mark.bounds(m);
    let fixed = match handle {
        Handle::TopLeft => Pt::new(old.x1, old.y1),
        Handle::TopRight => Pt::new(old.x0, old.y1),
        Handle::BottomLeft => Pt::new(old.x1, old.y0),
        _ => Pt::new(old.x0, old.y0),
    };
    let to = if shift {
        constrain::square(fixed, to)
    } else {
        to
    };
    let mut new = Rect::from_corners(fixed, to);
    new.x1 = new.x1.max(new.x0 + MIN_SIZE);
    new.y1 = new.y1.max(new.y0 + MIN_SIZE);
    fit_to(mark, &old, &new);
}

/// Stretches `mark` from the box `old` to the box `new`.
fn fit_to(mark: &mut Mark, old: &Rect, new: &Rect) {
    let (corner_a, corner_b) = (Pt::new(new.x0, new.y0), Pt::new(new.x1, new.y1));
    match &mut mark.shape {
        Shape::Rect { a, b } | Shape::Ellipse { a, b } | Shape::Redact { a, b } => {
            *a = corner_a;
            *b = corner_b;
        }
        Shape::Pen { pts } | Shape::Highlight { pts } => {
            let map = |v: f32, o0: f32, o1: f32, n0: f32, n1: f32| {
                if o1 - o0 <= 0.0 {
                    (n0 + n1) / 2.0
                } else {
                    n0 + (v - o0) / (o1 - o0) * (n1 - n0)
                }
            };
            for p in pts.iter_mut() {
                *p = Pt::new(
                    map(p.x, old.x0, old.x1, new.x0, new.x1),
                    map(p.y, old.y0, old.y1, new.y0, new.y1),
                );
            }
        }
        Shape::Text { at, .. } => {
            let ratio = new.height() / old.height().max(MIN_SIZE);
            mark.style.text_size = (mark.style.text_size * ratio).max(MIN_TEXT);
            *at = corner_a;
        }
        Shape::Step { at } => {
            let ratio = new.width() / old.width().max(MIN_SIZE);
            mark.style.text_size = (mark.style.text_size * ratio).max(MIN_TEXT);
            *at = new.center();
        }
        Shape::Arrow { .. } | Shape::Line { .. } => {}
    }
}
