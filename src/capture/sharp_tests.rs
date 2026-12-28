//! The window under test is 8x8 logical pixels of plain gray, and its screens are at scale 2. What the screen really
//! shows is a fine pattern: columns of 60 and 140 in turn, which are 100 on average. So a 60 or 140 in the result is
//! a real pixel, and a 100 comes from the window's own picture.

use super::*;

const OPAQUE_GRAY: Rgba = [100, 100, 100, 255];
const RED: Rgba = [255, 0, 0, 255];
fn picture(w: u32, h: u32, at: impl Fn(u32, u32) -> Rgba) -> Picture {
    let bytes: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let [r, g, b, a] = at(i % w, i / w);
            [b, g, r, a]
        })
        .collect();
    Picture::from_bytes(
        &bytes,
        w,
        h,
        w * 4,
        PixelFormat::Argb8888,
        Transform::Normal,
    )
    .unwrap()
}

fn gray() -> Picture {
    picture(8, 8, |_, _| OPAQUE_GRAY)
}

/// The fine pattern, starting with 60 at even columns.
fn fine(x: u32) -> Rgba {
    let v = if x.is_multiple_of(2) { 60 } else { 140 };
    [v, v, v, 255]
}

/// Row `y` of a 16 pixels wide result, red channel.
fn row(picture: &Picture, y: u32) -> Vec<u8> {
    let rect = PixelRect::new(0, y, 16, 1);
    let line = premultiplied(picture, rect).unwrap();
    line.iter().map(|px| px[0]).collect()
}

fn view(screen: &Picture, at: (i64, i64)) -> View<'_> {
    View {
        plain: screen,
        shown: screen,
        at,
    }
}

fn result(own: &Picture, views: &[View]) -> (Picture, f64) {
    sharpen(own, own, (16, 16), views).unwrap()
}

const REAL: [u8; 16] = [
    60, 140, 60, 140, 60, 140, 60, 140, 60, 140, 60, 140, 60, 140, 60, 140,
];

#[test]
fn a_window_in_plain_sight_gets_every_pixel_from_its_screen() {
    let screen = picture(24, 24, |x, _| fine(x));
    let (sharp, share) = result(&gray(), &[view(&screen, (2, 4))]);
    assert_eq!(sharp.upright_size(), (16, 16));
    assert_eq!(share, 1.0);
    for y in 0..16 {
        assert_eq!(row(&sharp, y), REAL, "row {y}");
    }
}

#[test]
fn what_covers_the_window_is_not_in_the_picture() {
    // Red covers the right half, columns 8 to 15. Two logical pixels beside it are left out as well.
    let screen = picture(16, 16, |x, _| if x < 8 { fine(x) } else { RED });
    let (sharp, share) = result(&gray(), &[view(&screen, (0, 0))]);
    for y in 0..16 {
        assert_eq!(
            row(&sharp, y),
            [
                60, 140, 60, 140, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100
            ],
            "row {y}"
        );
    }
    assert_eq!(share, 0.25);
}
