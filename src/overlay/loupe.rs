//! The magnifier: a square showing `CELLS` x `CELLS` real pixels around the pointer, each enlarged to a block of
//! one flat color (no smoothing), with the middle pixel marked. Drawn straight from the captured picture.

/// Pixels shown across and down. Odd, so one pixel is in the middle.
pub const CELLS: i32 = 15;
/// Side of the magnifier on screen, in logical pixels. A whole number of real pixels at every 1/120 scale.
pub const LOGICAL_SIDE: i32 = 120;

const FRAME: [u8; 3] = [24, 24, 24];
const RIM: [u8; 3] = [255, 255, 255];
const MARK_OUTER: [u8; 3] = [0, 0, 0];
const MARK_INNER: [u8; 3] = [255, 255, 255];

/// Sizes of the magnifier in real pixels at one scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// Width and height of the whole buffer.
    pub side: i32,
    /// Thickness of the rim and of the center mark's lines.
    pub line: i32,
    /// Side of one enlarged pixel.
    pub cell: i32,
    /// Where the grid of cells starts, from the left and top.
    pub margin: i32,
}

impl Geometry {
    pub fn new(scale: f64) -> Geometry {
        let side = (f64::from(LOGICAL_SIDE) * scale).round() as i32;
        let line = (scale.round() as i32).max(1);
        let cell = ((side - 2 * line) / CELLS).max(1);
        let margin = (side - cell * CELLS) / 2;
        Geometry {
            side,
            line,
            cell,
            margin,
        }
    }
}

/// Draws the magnifier into `out`, `side` x `side` pixels of ARGB8888 (bytes blue, green, red, alpha) with no
/// padding between rows. `pixel(x, y)` gives the color of the real pixel at (x, y) in the picture, `None`
/// outside it; `center` is the pixel in the middle.
pub fn render(
    out: &mut [u8],
    geometry: &Geometry,
    center: (i64, i64),
    pixel: impl Fn(i64, i64) -> Option<[u8; 3]>,
) {
    let Geometry {
        side,
        line,
        cell,
        margin,
    } = *geometry;
    let side_u = side as usize;
    assert!(out.len() >= side_u * side_u * 4, "buffer too small");
    let mut put = |x: i32, y: i32, c: [u8; 3]| {
        let at = (y as usize * side_u + x as usize) * 4;
        out[at..at + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
    };
    for y in 0..side {
        for x in 0..side {
            let rim = x < line || y < line || x >= side - line || y >= side - line;
            put(x, y, if rim { RIM } else { FRAME });
        }
    }
    let half = CELLS / 2;
    for j in 0..CELLS {
        for i in 0..CELLS {
            let Some(color) = pixel(
                center.0 + i64::from(i - half),
                center.1 + i64::from(j - half),
            ) else {
                continue;
            };
            let (x0, y0) = (margin + i * cell, margin + j * cell);
            for y in y0..(y0 + cell).min(side) {
                for x in x0..(x0 + cell).min(side) {
                    let edge = i == half
                        && j == half
                        && [(x - x0, y - y0), (x0 + cell - 1 - x, y0 + cell - 1 - y)]
                            .iter()
                            .any(|(a, b)| *a < 2 * line || *b < 2 * line);
                    let c = if edge {
                        let depth = (x - x0)
                            .min(y - y0)
                            .min(x0 + cell - 1 - x)
                            .min(y0 + cell - 1 - y);
                        if depth < line { MARK_OUTER } else { MARK_INNER }
                    } else {
                        color
                    };
                    put(x, y, c);
                }
            }
        }
    }
}
