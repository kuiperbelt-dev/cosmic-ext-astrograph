//! What one screen shows for a given selection state: the lit rectangle and its border, the magnifier and the
//! size label. Pure, so the choices are tested without a compositor.

use super::layout::{self, Frame, IRect};
use super::loupe::LOGICAL_SIDE;
use crate::geometry::Rect;
use crate::select::{Mode, View};

/// Everything to draw on one screen besides its picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub frame: Frame,
    /// Where the magnifier goes and the real pixel at its middle.
    pub loupe: Option<(IRect, (i64, i64))>,
    /// Where the size label goes and its text.
    pub label: Option<(IRect, String)>,
}

/// The size label's text: width and height in real pixels, with a multiplication sign.
pub fn label_text(w: u32, h: u32) -> String {
    format!("{w} \u{d7} {h}")
}

/// What is wanted beside the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Show<'a> {
    /// Whether the magnifier is wanted at all; without it the size label takes its place beside the pointer.
    pub magnifier: bool,
    /// False while the pointer is over another surface (a toolbar, say).
    pub pointer_inside: bool,
    /// Say how to select, for someone who has not taken a picture yet.
    pub hint: bool,
    /// Where the picture will go, in a word or two.
    pub to: Option<&'a str>,
    /// The toolbar's parts on this screen, which the magnifier and the label stay out from under.
    pub avoid: &'a [IRect],
}

/// What the line at the pointer says to someone who has not taken a picture yet.
pub const HINT: &str = "Drag to select";

/// The plan for screen `screen`. `logical` is the screen's size in logical pixels, `pixels` the size of its
/// picture in real pixels.
/// `label_size` gives the logical size of a label with that text.
pub fn plan(
    view: &View,
    screen: usize,
    logical: (i32, i32),
    scale: f64,
    pixels: (u32, u32),
    show: Show<'_>,
    label_size: impl Fn(&str) -> (i32, i32),
) -> Plan {
    let shown: Option<Rect> = match (&view.region, &view.window) {
        (Some((s, r)), _) if *s == screen => Some(*r),
        (None, Some(w)) if w.screen == screen => Some(w.rect),
        _ => None,
    };
    let lit = shown.and_then(|r| layout::lit_rect(&r, logical));
    let frame = layout::frame(logical, lit);

    let here = view.pointer_screen == screen && show.pointer_inside;
    let loupe_center =
        (show.magnifier && here && view.mode == Mode::Region && pixels.0 > 0 && pixels.1 > 0).then(
            || {
                let cell =
                    |v: f64, size: u32| ((v * scale).floor() as i64).clamp(0, i64::from(size) - 1);
                (
                    cell(view.pointer.x, pixels.0),
                    cell(view.pointer.y, pixels.1),
                )
            },
        );
    let size = (here && shown.is_some())
        .then(|| view.size_px.map(|(w, h)| label_text(w, h)))
        .flatten();
    let nothing_yet = here && shown.is_none() && !view.dragging && view.mode == Mode::Region;
    let text = size.or_else(|| (show.hint && nothing_yet).then(|| HINT.to_owned()));
    let text = match (text, show.to.filter(|_| here)) {
        (Some(text), Some(to)) => Some(format!("{text} \u{b7} {to}")),
        (None, Some(to)) if nothing_yet => Some(to.to_owned()),
        (text, _) => text,
    };
    let label_logical = text.as_deref().map(&label_size);
    let placed = layout::place(
        view.pointer,
        logical,
        loupe_center.map(|_| (LOGICAL_SIDE, LOGICAL_SIDE)),
        label_logical,
        show.avoid,
    );
    Plan {
        frame,
        loupe: placed.loupe.zip(loupe_center),
        label: placed.label.zip(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;

    fn view(
        mode: Mode,
        pointer: Point,
        region: Option<(usize, Rect)>,
        size: Option<(u32, u32)>,
    ) -> View {
        View {
            mode,
            pointer_screen: 0,
            pointer,
            region,
            window: None,
            size_px: size,
            dragging: region.is_some(),
            ctrl: false,
        }
    }

    const FIXED: fn(&str) -> (i32, i32) = |_| (90, 24);

    #[test]
    fn dragging_shows_label_in_real_pixels_and_the_border() {
        let region = Rect::new(100.0, 100.0, 200.0, 100.0);
        let v = view(
            Mode::Region,
            Point::new(300.0, 200.0),
            Some((0, region)),
            Some((250, 125)),
        );
        let p = plan(
            &v,
            0,
            (1000, 600),
            1.25,
            (1250, 750),
            Show {
                magnifier: true,
                pointer_inside: true,
                hint: false,
                to: None,
                avoid: &[],
            },
            FIXED,
        );
        assert_eq!(
            p.label.as_ref().map(|l| l.1.as_str()),
            Some("250 \u{d7} 125")
        );
        assert_eq!(p.frame.accent[0], Some(IRect::new(98, 98, 204, 2)));
        // magnifier center: pointer 300, 200 at 1.25 is real pixel 375, 250
        assert_eq!(p.loupe.map(|l| l.1), Some((375, 250)));
    }
}
