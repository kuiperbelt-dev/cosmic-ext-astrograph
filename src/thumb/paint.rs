//! Draws a screen's stack of cards into a pixel buffer, in the COSMIC theme's colors.

use std::collections::HashMap;

use super::image::Image;
use super::layout::{PAD, TIP_PAD, note_rect, picture_rect, tip_rect};
use super::state::{Note, View};
use crate::geometry::Rect;
use crate::overlay::bar_paint::{Painter, SMALL_PX, on_color};
use crate::overlay::canvas::{Canvas, FRect, Rgba};
use crate::overlay::icons::Icons;
use crate::overlay::text::Text;
use crate::overlay::theme::{PANEL_ALPHA, Rgb, Theme};

/// A card's picture: its natural size in logical pixels, and the pixels at the screen's resolution.
pub struct Picture {
    pub logical: (f64, f64),
    pub pixels: Image,
}

fn rgba(c: Rgb, a: u8) -> Rgba {
    [c[0], c[1], c[2], a]
}

/// Width and height of a button's icon, in logical pixels.
const ICON: f64 = 20.0;
/// How strong the icons are on a card the pointer is not over.
const RESTING: f32 = 0.72;

fn card_radius(theme: &Theme) -> f32 {
    theme.radius + 2.0
}

/// The corner radius of a card's picture, `w` x `h` real pixels, in the same pixels. Its curve runs inside the card's
/// own, and a tiny or thin picture keeps its shape.
pub fn picture_radius(theme: &Theme, w: usize, h: usize, scale: f64) -> f32 {
    let radius = (card_radius(theme) - PAD as f32).clamp(2.0, 12.0) * scale as f32;
    radius.min(w.min(h) as f32 / 8.0)
}

/// `a` with `share` of the way back from `b`.
fn mix(a: Rgb, b: Rgb, share: f32) -> Rgb {
    std::array::from_fn(|i| {
        (f32::from(a[i]) * share + f32::from(b[i]) * (1.0 - share)).round() as u8
    })
}

/// `label` if it is at most `room` wide, else as much of its start as fits with "…" after it.
fn shortened(label: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    if width(label) <= room {
        return label.to_owned();
    }
    let mut kept: Vec<char> = label.chars().collect();
    while !kept.is_empty() {
        kept.pop();
        let text = kept.iter().collect::<String>().trim_end().to_owned() + "…";
        if width(&text) <= room {
            return text;
        }
    }
    String::new()
}

/// Where the picture of `card` goes in device pixels, and its size.
pub fn picture_pixels(card: Rect, logical: (f64, f64), scale: f64) -> (i32, i32, usize, usize) {
    let r = picture_rect(card, logical.0, logical.1);
    (
        (r.x * scale).round() as i32,
        (r.y * scale).round() as i32,
        (r.w * scale).round().max(1.0) as usize,
        (r.h * scale).round().max(1.0) as usize,
    )
}

/// Paints every view into `canvas`, whose pixels are `scale` times the logical ones.
pub fn paint(
    canvas: &mut Canvas,
    views: &[View],
    pictures: &HashMap<u32, &Picture>,
    theme: &Theme,
    text: &Text,
    icons: &mut Icons,
    scale: f64,
) {
    canvas.clear();
    let painter = Painter { theme, text, scale };
    let s = scale as f32;
    let fr = |r: Rect| {
        FRect::new(
            r.x as f32 * s,
            r.y as f32 * s,
            r.w as f32 * s,
            r.h as f32 * s,
        )
    };
    let radius = card_radius(theme) * s;
    let line = scale.round().max(1.0) as f32;
    for v in views {
        let card = fr(v.card);
        canvas.fill_rrect(card, radius, rgba(theme.panel, PANEL_ALPHA));
        if v.deleted {
            let edge = if v.hovered {
                rgba(theme.accent, 255)
            } else {
                rgba(theme.text, 46)
            };
            canvas.stroke_rrect(card, radius, line, edge);
            for (button, rect, under_pointer) in &v.buttons {
                let b = fr(*rect);
                let round = theme.radius.min(6.0) * s;
                let ink = if *under_pointer {
                    canvas.fill_rrect(b, round, rgba(theme.accent, 255));
                    on_color(theme.accent)
                } else {
                    canvas.stroke_rrect(b, round, line, rgba(theme.text, 90));
                    theme.text
                };
                painter.put_text(canvas, &button.label(), b, None, SMALL_PX, rgba(ink, 255));
                let left = fr(Rect::new(v.card.x, v.card.y, rect.x - v.card.x, v.card.h));
                painter.put_text(
                    canvas,
                    &fl!("deleted"),
                    left,
                    None,
                    SMALL_PX,
                    rgba(theme.text, 255),
                );
            }
            continue;
        }
        if let Some(pic) = pictures.get(&v.id) {
            let (x, y, _, _) = picture_pixels(v.card, pic.logical, scale);
            let (w, h) = (pic.pixels.w, pic.pixels.h);
            canvas.blit_premultiplied_bgra(x, y, &pic.pixels.bgra, w, h);
            // Shows where the picture ends when it has the card's color.
            canvas.stroke_rrect(
                FRect::new(x as f32, y as f32, w as f32, h as f32),
                picture_radius(theme, w, h, scale),
                line,
                rgba(theme.text, 46),
            );
        }
        if let Some(note) = v.note.map(Note::words) {
            let note = note.as_str();
            let width = text.advance(note, SMALL_PX * s) / s;
            let strip = fr(note_rect(v.card, f64::from(width)));
            let round = theme.radius.min(6.0) * s;
            canvas.fill_rrect(strip, round, rgba(theme.panel, 250));
            canvas.stroke_rrect(strip, round, line, rgba(theme.text, 60));
            painter.put_text(canvas, note, strip, None, SMALL_PX, rgba(theme.text, 255));
        }
        if v.hovered {
            canvas.stroke_rrect(card, radius, 2.0 * line, rgba(theme.accent, 255));
        } else {
            canvas.stroke_rrect(card, radius, line, rgba(theme.text, 46));
        }
        for (button, rect, under_pointer) in &v.buttons {
            let b = fr(*rect);
            let ink = if *under_pointer {
                canvas.fill_rrect(b, theme.radius.max(2.0) * s, rgba(theme.accent, 255));
                on_color(theme.accent)
            } else if v.hovered {
                theme.text
            } else {
                mix(theme.text, theme.panel, RESTING)
            };
            let px = (ICON * scale).round() as u32;
            let left = |at: f32, room: f32| (at + (room - px as f32) / 2.0).round() as i32;
            if let Some(icon) = button.icon() {
                canvas.blit_premultiplied_rgba(
                    left(b.x, b.w),
                    left(b.y, b.h),
                    icons.get(icon, ink, px),
                    px as usize,
                    px as usize,
                );
            }
        }
        if let Some((button, rect, _)) = v.buttons.iter().find(|b| b.2) {
            let width = |t: &str| text.advance(t, SMALL_PX * s) / s;
            let name = button.label();
            let tip = tip_rect(v.card, *rect, f64::from(width(&name)));
            let label = shortened(&name, (tip.w - 2.0 * TIP_PAD) as f32, width);
            let t = fr(tip);
            let round = theme.radius.min(6.0) * s;
            canvas.fill_rrect(t, round, rgba(theme.panel, 250));
            canvas.stroke_rrect(t, round, line, rgba(theme.text, 60));
            painter.put_text(canvas, &label, t, None, SMALL_PX, rgba(theme.text, 255));
        }
    }
}
