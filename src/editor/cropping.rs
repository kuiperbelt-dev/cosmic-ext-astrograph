//! The crop under way: a frame with handles on its edges and corners that changes nothing until it is applied.
//! Applied, only the part it keeps is shown, and Undo brings the rest back.

use super::Session;
use crate::editor::keys::Tool;
use crate::editor::marks::{Pt, Rect};
use crate::editor::render;

/// Which edges a handle moves: -1 the left or top one, 1 the right or bottom one, 0 neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropHandle {
    pub x: i8,
    pub y: i8,
}

const fn handle(x: i8, y: i8) -> CropHandle {
    CropHandle { x, y }
}

/// The corners first, so that they win a tie with an edge.
const HANDLES: [CropHandle; 8] = [
    handle(-1, -1),
    handle(1, -1),
    handle(-1, 1),
    handle(1, 1),
    handle(0, -1),
    handle(0, 1),
    handle(-1, 0),
    handle(1, 0),
];

/// Each handle of the frame `r` and where it is.
pub fn handles(r: Rect) -> [(CropHandle, Pt); 8] {
    let along = |a: f32, b: f32, side: i8| match side {
        -1 => a,
        1 => b,
        _ => (a + b) / 2.0,
    };
    HANDLES.map(|h| (h, Pt::new(along(r.x0, r.x1, h.x), along(r.y0, r.y1, h.y))))
}

/// The handle nearest `p` within `reach` of it.
pub fn handle_at(r: Rect, p: Pt, reach: f32) -> Option<CropHandle> {
    handles(r)
        .into_iter()
        .filter(|(_, at)| (at.x - p.x).abs() <= reach && (at.y - p.y).abs() <= reach)
        .min_by(|(_, a), (_, b)| a.dist(p).total_cmp(&b.dist(p)))
        .map(|(h, _)| h)
}

/// The frame `r` with the edges of `h` moved to `to`, inside a picture `w` x `h`. Pulled past the far edge, the
/// frame turns over.
pub fn drag_handle(r: Rect, h: CropHandle, to: Pt, w: f32, height: f32) -> Rect {
    let to = Pt::new(to.x.clamp(0.0, w), to.y.clamp(0.0, height));
    let mut a = Pt::new(r.x0, r.y0);
    let mut b = Pt::new(r.x1, r.y1);
    match h.x {
        -1 => a.x = to.x,
        1 => b.x = to.x,
        _ => {}
    }
    match h.y {
        -1 => a.y = to.y,
        1 => b.y = to.y,
        _ => {}
    }
    Rect::from_corners(a, b)
}

impl Session {
    fn whole(&self) -> Rect {
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: self.pic.width as f32,
            y1: self.pic.height as f32,
        }
    }

    /// The frame of the crop under way, while the crop tool is picked.
    pub fn crop_frame(&self) -> Option<Rect> {
        (self.tool == Tool::Crop).then(|| self.cropping.unwrap_or_else(|| self.whole()))
    }

    /// The crop as it would be if the frame were applied now; a frame around the whole picture is no crop.
    pub(super) fn chosen_crop(&self) -> Option<Rect> {
        match self.crop_frame() {
            Some(frame) => (frame != self.whole()).then_some(frame),
            None => self.doc.crop,
        }
    }

    /// Puts the frame back on the crop the picture has.
    pub(super) fn reset_crop_frame(&mut self) {
        self.cropping =
            (self.tool == Tool::Crop).then(|| self.doc.crop.unwrap_or_else(|| self.whole()));
    }

    /// Ends the crop tool, keeping what the frame holds.
    pub fn apply_crop(&mut self) {
        if self.tool == Tool::Crop {
            self.set_tool(self.crop_from);
        }
    }

    /// Ends the crop tool and leaves the picture as it was.
    pub fn cancel_crop(&mut self) {
        if self.tool == Tool::Crop {
            self.drag = None;
            self.reset_crop_frame();
            self.set_tool(self.crop_from);
        }
    }

    /// The part of the picture the window shows, in whole pixels: everything while the frame is being chosen,
    /// else what the crop keeps.
    pub(super) fn kept(&self) -> Rect {
        if self.tool == Tool::Crop || self.doc.crop.is_none() {
            return self.whole();
        }
        let (x, y, w, h) = render::crop_pixels(&self.doc, self.pic.width, self.pic.height);
        Rect {
            x0: x as f32,
            y0: y as f32,
            x1: (x + w) as f32,
            y1: (y + h) as f32,
        }
    }

    /// The size the viewport fits and pans over.
    pub(super) fn kept_size(&self) -> (u32, u32) {
        let k = self.kept();
        (k.width() as u32, k.height() as u32)
    }

    /// Fits the window again if what it shows is no longer `was`.
    pub(super) fn refit(&mut self, was: Rect) {
        if self.kept() != was {
            let (w, h) = self.kept_size();
            self.viewport.fit(w, h);
        }
    }
}
