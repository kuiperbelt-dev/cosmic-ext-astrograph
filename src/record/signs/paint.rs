//! The pill: a dot, the time, Pause or Resume, and Stop. Sizes are logical pixels; [`draw`] scales them.

use std::time::Duration;

use crate::geometry::{Point, Rect};
use crate::overlay::canvas::{Canvas, FRect, Rgba};
use crate::overlay::text::Text;
use crate::overlay::theme::{PANEL_ALPHA, Rgb, Theme};

const FONT: f32 = 14.0;
const DOT: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Pause, or Resume while paused.
    Pause,
    Stop,
}

/// What the pill says.
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// The time recorded, and whether it stands still.
    Time {
        time: String,
        paused: bool,
    },
    Saving,
}

/// `0:07`, `12:34`, `1:02:03`.
pub fn clock(length: Duration) -> String {
    let s = length.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Where the parts of the pill are.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub size: (i32, i32),
    dot: Rect,
    time_x: f64,
    pub pause: Rect,
    pub stop: Rect,
}

impl Layout {
    /// The layout for a time as long as `time`. It depends on the number of digits only, so the pill keeps its size
    /// while the time runs, and it fits Pause and Resume in the same button.
    pub fn new(time: &str, theme: &Theme, text: &Text) -> Layout {
        let width = |s: &str| f64::from(text.advance(s, FONT)).ceil();
        let digits: String = time
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        let pad = f64::from(theme.space.xxs);
        let gap = f64::from(theme.space.xs);
        let button_h = f64::from(theme.space.l);
        let button = |label: f64| label + 2.0 * f64::from(theme.space.s);
        let pause_w = button(width(&fl!("record-pause")).max(width(&fl!("record-resume"))));
        let stop_w = button(width(&fl!("record-stop")));
        let height = button_h + 2.0 * pad;
        let dot = Rect::new(pad + gap / 2.0, (height - DOT) / 2.0, DOT, DOT);
        let time_x = dot.right() + gap;
        let pause = Rect::new(time_x + width(&digits) + gap, pad, pause_w, button_h);
        let stop = Rect::new(pause.right() + pad, pad, stop_w, button_h);
        Layout {
            size: ((stop.right() + pad).ceil() as i32, height.ceil() as i32),
            dot,
            time_x,
            pause,
            stop,
        }
    }

    pub fn button_at(&self, p: Point) -> Option<Button> {
        if self.pause.contains(p) {
            Some(Button::Pause)
        } else if self.stop.contains(p) {
            Some(Button::Stop)
        } else {
            None
        }
    }
}

fn solid([r, g, b]: Rgb) -> Rgba {
    [r, g, b, 255]
}

/// Halfway between the theme's text and panel colors: what stands still.
pub fn gray(theme: &Theme) -> Rgb {
    std::array::from_fn(|i| ((u16::from(theme.text[i]) + u16::from(theme.panel[i])) / 2) as u8)
}

pub fn draw(
    canvas: &mut Canvas,
    layout: &Layout,
    face: &Face,
    hover: Option<Button>,
    theme: &Theme,
    text: &Text,
    scale: f64,
) {
    canvas.clear();
    let s = scale as f32;
    let real = |r: Rect| {
        FRect::new(
            r.x as f32 * s,
            r.y as f32 * s,
            r.w as f32 * s,
            r.h as f32 * s,
        )
    };
    let whole = FRect::new(0.0, 0.0, canvas.w as f32, canvas.h as f32);
    let [pr, pg, pb] = theme.panel;
    let [tr, tg, tb] = theme.text;
    let radius = whole.h / 2.0;
    canvas.fill_rrect(whole, radius, [pr, pg, pb, PANEL_ALPHA]);
    canvas.stroke_rrect(whole, radius, s.max(1.0), [tr, tg, tb, 70]);
    let size = FONT * s;
    let (ascent, descent) = text.vertical(size);
    let baseline = (whole.h + ascent + descent) / 2.0;
    let (time, paused) = match face {
        Face::Saving => {
            let label = fl!("record-saving");
            let x = (whole.w - text.advance(&label, size)) / 2.0;
            text.paint(canvas, x, baseline, &label, size, solid(theme.text));
            return;
        }
        Face::Time { time, paused } => (time, *paused),
    };
    let dot = if paused {
        gray(theme)
    } else {
        theme.destructive
    };
    canvas.fill_rrect(real(layout.dot), DOT as f32 * s, solid(dot));
    let x = layout.time_x as f32 * s;
    text.paint(canvas, x, baseline, time, size, solid(theme.text));
    let pause = if paused {
        fl!("record-resume")
    } else {
        fl!("record-pause")
    };
    for (button, rect, label) in [
        (Button::Pause, layout.pause, pause),
        (Button::Stop, layout.stop, fl!("record-stop")),
    ] {
        let r = real(rect);
        let alpha = if hover == Some(button) { 64 } else { 36 };
        canvas.fill_rrect(r, r.h / 2.0, [tr, tg, tb, alpha]);
        let x = r.x + (r.w - text.advance(&label, size)) / 2.0;
        text.paint(canvas, x, baseline, &label, size, solid(theme.text));
    }
}
