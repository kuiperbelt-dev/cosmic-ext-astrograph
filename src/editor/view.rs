//! What the window shows of the picture: the zoom, the pan, and the picture resampled to the window's size.

use resvg::tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

use super::io::Picture;
use super::marks::Pt;
use super::render::View;

const MAX_SCALE: f32 = 32.0;
const MIN_ZOOM: f32 = 0.2;

/// Zoom and pan over a picture in a window of a given size.
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    /// 1 fits the picture in the window (never larger than actual size); more zooms in.
    pub zoom: f32,
    /// The picture pixel at the middle of the window.
    pub center: Pt,
    /// Space kept free on every side while the picture is fitted to the window.
    pub margin: f32,
}

impl Viewport {
    pub fn new(pic_w: u32, pic_h: u32) -> Viewport {
        Viewport {
            width: 1.0,
            height: 1.0,
            zoom: 1.0,
            center: Pt::new(pic_w as f32 / 2.0, pic_h as f32 / 2.0),
            margin: 0.0,
        }
    }

    /// Window pixels per picture pixel.
    pub fn scale(&self, pic_w: u32, pic_h: u32) -> f32 {
        let fit = ((self.width - 2.0 * self.margin) / pic_w as f32)
            .min((self.height - 2.0 * self.margin) / pic_h as f32)
            .clamp(0.01, 1.0);
        (fit * self.zoom).clamp(0.01, MAX_SCALE)
    }

    pub fn view(&self, pic_w: u32, pic_h: u32) -> View {
        let s = self.scale(pic_w, pic_h);
        View {
            scale: s,
            ox: self.center.x * s - self.width / 2.0,
            oy: self.center.y * s - self.height / 2.0,
        }
    }

    /// Zooms by `factor` keeping the picture pixel under window point (`x`, `y`) where it is.
    pub fn zoom_at(&mut self, x: f32, y: f32, factor: f32, pic_w: u32, pic_h: u32) {
        let before = self.view(pic_w, pic_h).to_picture(Pt::new(x, y));
        let fit = self.scale(pic_w, pic_h) / self.zoom;
        let max_zoom = MAX_SCALE / fit.max(0.01);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, max_zoom);
        let s = self.scale(pic_w, pic_h);
        self.center = Pt::new(
            before.x - (x - self.width / 2.0) / s,
            before.y - (y - self.height / 2.0) / s,
        );
        self.clamp_center(pic_w, pic_h);
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32, pic_w: u32, pic_h: u32) {
        let s = self.scale(pic_w, pic_h);
        self.center = Pt::new(self.center.x - dx / s, self.center.y - dy / s);
        self.clamp_center(pic_w, pic_h);
    }

    pub fn fit(&mut self, pic_w: u32, pic_h: u32) {
        self.zoom = 1.0;
        self.center = Pt::new(pic_w as f32 / 2.0, pic_h as f32 / 2.0);
    }

    /// Keeps the middle of the window on the picture.
    fn clamp_center(&mut self, pic_w: u32, pic_h: u32) {
        self.center.x = self.center.x.clamp(0.0, pic_w as f32);
        self.center.y = self.center.y.clamp(0.0, pic_h as f32);
    }
}

/// The picture resampled for the window: rebuilt when the view changes, not when marks do.
pub struct Display {
    key: Option<(View, u32, u32)>,
    base: Vec<u8>,
    source: Option<Pixmap>,
    mips: Vec<Pixmap>,
}

impl Display {
    pub fn new() -> Display {
        Display {
            key: None,
            base: Vec::new(),
            source: None,
            mips: Vec::new(),
        }
    }

    /// The window-sized straight-alpha RGBA pixels of the picture under `bg` for this view.
    pub fn base(&mut self, pic: &Picture, view: View, w: u32, h: u32, bg: [u8; 3]) -> &[u8] {
        if self.key != Some((view, w, h)) || self.base.len() != (w * h * 4) as usize {
            self.rebuild(pic, view, w, h, bg);
            self.key = Some((view, w, h));
        }
        &self.base
    }

    /// Forgets the picture's resampled copies (after the picture itself changed).
    pub fn reset(&mut self) {
        *self = Display::new();
    }

    fn level(&mut self, pic: &Picture, level: usize) -> &Pixmap {
        if self.source.is_none() {
            let mut data = Vec::with_capacity((pic.width * pic.height * 4) as usize);
            let c = pic.channels as usize;
            for px in pic.data.chunks_exact(c) {
                let a = if c == 4 { u32::from(px[3]) } else { 255 };
                let pm = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
                data.extend_from_slice(&[pm(px[0]), pm(px[1]), pm(px[2]), a as u8]);
            }
            let size = IntSize::from_wh(pic.width, pic.height).expect("picture size");
            self.source = Pixmap::from_vec(data, size);
        }
        while self.mips.len() < level {
            let prev = if self.mips.is_empty() {
                self.source.as_ref()
            } else {
                self.mips.last()
            };
            let half = prev.map(halve).expect("source exists");
            self.mips.push(half);
        }
        if level == 0 {
            self.source.as_ref().expect("source")
        } else {
            &self.mips[level - 1]
        }
    }

    fn rebuild(&mut self, pic: &Picture, view: View, w: u32, h: u32, bg: [u8; 3]) {
        let mut target = Pixmap::new(w.max(1), h.max(1)).expect("window size");
        target.fill(resvg::tiny_skia::Color::from_rgba8(
            bg[0], bg[1], bg[2], 255,
        ));
        let (level, s) = mip_level(view.scale, pic.width, pic.height);
        let src = self.level(pic, level);
        let quality = if view.scale >= 2.0 {
            FilterQuality::Nearest
        } else {
            FilterQuality::Bilinear
        };
        let paint = PixmapPaint {
            quality,
            ..PixmapPaint::default()
        };
        let tf = Transform::from_row(s, 0.0, 0.0, s, -view.ox, -view.oy);
        target.draw_pixmap(0, 0, src.as_ref(), &paint, tf, None);
        self.base = unpremultiply(target.data());
    }
}

impl Default for Display {
    fn default() -> Display {
        Display::new()
    }
}

/// How many times to halve a `w` x `h` picture shown at `scale`, and the scale left for the last resampling
/// step: the picture is halved until that step shrinks it by no more than a factor of two.
fn mip_level(scale: f32, w: u32, h: u32) -> (usize, f32) {
    let mut level = 0;
    let mut s = scale;
    while s < 0.5 && (w >> (level + 1)) > 1 && (h >> (level + 1)) > 1 {
        s *= 2.0;
        level += 1;
    }
    (level, s)
}

fn unpremultiply(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for px in out.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

/// The pixmap at half width and height, each pixel the average of four.
fn halve(src: &Pixmap) -> Pixmap {
    let (w, h) = ((src.width() / 2).max(1), (src.height() / 2).max(1));
    let mut out = Pixmap::new(w, h).expect("half size");
    let stride = src.width() as usize * 4;
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let d = src.data();
    let o = out.data_mut();
    for y in 0..h as usize {
        for x in 0..w as usize {
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            for c in 0..4 {
                let sum = u32::from(d[y0 * stride + x0 * 4 + c])
                    + u32::from(d[y0 * stride + x1 * 4 + c])
                    + u32::from(d[y1 * stride + x0 * 4 + c])
                    + u32::from(d[y1 * stride + x1 * 4 + c]);
                o[(y * w as usize + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    out
}
