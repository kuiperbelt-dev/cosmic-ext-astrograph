//! Conversion of small hand-written pictures. The upright image in most tests is
//!
//! ```text
//! A B C
//! D E F
//! ```
//!
//! and each transform's picture is written out by hand from the definition on `Transform`.

use super::*;

/// Colors of the letters A to F: (10,11,12), (20,21,22) and so on.
fn rgb_of(letter: char) -> [u8; 3] {
    let n = (letter as u8 - b'A' + 1) * 10;
    [n, n + 1, n + 2]
}

/// A picture of `rows` (letters, one string per row) in Xrgb8888, which stores blue, green, red, padding.
fn letters(rows: &[&str], transform: Transform) -> Picture {
    let width = rows[0].len() as u32;
    let mut bytes = Vec::new();
    for row in rows {
        for letter in row.chars() {
            let [r, g, b] = rgb_of(letter);
            bytes.extend_from_slice(&[b, g, r, 0]);
        }
    }
    Picture::from_bytes(
        &bytes,
        width,
        rows.len() as u32,
        width * 4,
        PixelFormat::Xrgb8888,
        transform,
    )
    .unwrap()
}

#[test]
fn a_picture_with_row_padding_skips_the_padding() {
    // 2x2, stride 12 (4 spare bytes per row filled with 0xEE that must never show up).
    let [a, b, c, d] = ['A', 'B', 'C', 'D'].map(rgb_of);
    let px = |p: [u8; 3]| [p[2], p[1], p[0], 0];
    let mut bytes = Vec::new();
    for (l, r) in [(a, b), (c, d)] {
        bytes.extend_from_slice(&px(l));
        bytes.extend_from_slice(&px(r));
        bytes.extend_from_slice(&[0xEE; 4]);
    }
    let picture =
        Picture::from_bytes(&bytes, 2, 2, 12, PixelFormat::Xrgb8888, Transform::Normal).unwrap();
    let image = to_rgb(&picture).unwrap();
    assert_eq!(image.data, [a, b, c, d].concat());
}

fn one_pixel(format: PixelFormat, word: u32) -> Picture {
    Picture::from_bytes(&word.to_le_bytes(), 1, 1, 4, format, Transform::Normal).unwrap()
}

#[test]
fn eight_bit_formats_put_the_channels_in_order() {
    // Memory bytes of Argb8888 and Xrgb8888 run blue, green, red, then alpha or padding; Abgr8888 and
    // Xbgr8888 run red, green, blue, then alpha or padding.
    let argb = Picture::from_bytes(
        &[30, 20, 10, 255],
        1,
        1,
        4,
        PixelFormat::Argb8888,
        Transform::Normal,
    )
    .unwrap();
    let xrgb = Picture::from_bytes(
        &[30, 20, 10, 7],
        1,
        1,
        4,
        PixelFormat::Xrgb8888,
        Transform::Normal,
    )
    .unwrap();
    let abgr = Picture::from_bytes(
        &[10, 20, 30, 255],
        1,
        1,
        4,
        PixelFormat::Abgr8888,
        Transform::Normal,
    )
    .unwrap();
    let xbgr = Picture::from_bytes(
        &[10, 20, 30, 7],
        1,
        1,
        4,
        PixelFormat::Xbgr8888,
        Transform::Normal,
    )
    .unwrap();
    for picture in [argb, xrgb, abgr, xbgr] {
        assert_eq!(
            to_rgb(&picture).unwrap().data,
            [10, 20, 30],
            "{:?}",
            picture.format()
        );
    }
}

#[test]
fn ten_bit_formats_scale_to_eight_bits() {
    // Abgr2101010: red in the low 10 bits, then green, blue, and alpha in the top 2.
    let (r, g, b) = (1023u32, 512u32, 3u32);
    let word = 3 << 30 | b << 20 | g << 10 | r;
    assert_eq!(
        to_rgb(&one_pixel(PixelFormat::Abgr2101010, word))
            .unwrap()
            .data,
        [255, 128, 1]
    );
    assert_eq!(
        to_rgb(&one_pixel(PixelFormat::Xbgr2101010, word))
            .unwrap()
            .data,
        [255, 128, 1]
    );
    // Argb2101010: blue in the low 10 bits, green, red, alpha on top.
    let word = 3 << 30 | r << 20 | g << 10 | b;
    assert_eq!(
        to_rgb(&one_pixel(PixelFormat::Argb2101010, word))
            .unwrap()
            .data,
        [255, 128, 1]
    );
    assert_eq!(
        to_rgb(&one_pixel(PixelFormat::Xrgb2101010, word))
            .unwrap()
            .data,
        [255, 128, 1]
    );
}

#[test]
fn rgba_turns_premultiplied_colors_into_straight_ones() {
    // Half-transparent red stored premultiplied: red 64 at alpha 128 is red 127.5, rounded to 128.
    let argb = Picture::from_bytes(
        &[0, 0, 64, 128],
        1,
        1,
        4,
        PixelFormat::Argb8888,
        Transform::Normal,
    )
    .unwrap();
    assert_eq!(to_rgba(&argb).unwrap().data, [128, 0, 0, 128]);
    // Fully transparent pixels carry no color.
    let clear = Picture::from_bytes(
        &[9, 9, 9, 0],
        1,
        1,
        4,
        PixelFormat::Argb8888,
        Transform::Normal,
    )
    .unwrap();
    assert_eq!(to_rgba(&clear).unwrap().data, [0, 0, 0, 0]);
    // Opaque pixels are untouched.
    let opaque = Picture::from_bytes(
        &[3, 2, 1, 255],
        1,
        1,
        4,
        PixelFormat::Argb8888,
        Transform::Normal,
    )
    .unwrap();
    assert_eq!(to_rgba(&opaque).unwrap().data, [1, 2, 3, 255]);
    // to_rgb keeps the stored colors.
    assert_eq!(to_rgb(&argb).unwrap().data, [64, 0, 0]);
}

#[test]
fn memory_too_small_for_the_picture_is_an_error() {
    let short = Picture::from_bytes(&[0; 15], 2, 2, 8, PixelFormat::Xrgb8888, Transform::Normal);
    assert!(matches!(short, Err(Error::BadPicture(_))), "{short:?}");
    let narrow_stride =
        Picture::from_bytes(&[0; 64], 4, 2, 8, PixelFormat::Xrgb8888, Transform::Normal);
    assert!(matches!(narrow_stride, Err(Error::BadPicture(_))));
    let empty = Picture::from_bytes(&[0; 4], 0, 1, 4, PixelFormat::Xrgb8888, Transform::Normal);
    assert!(matches!(empty, Err(Error::BadPicture(_))));
}

#[test]
fn upright_pixel_reads_each_letter_through_every_transform() {
    let cases: [(&[&str], Transform); 8] = [
        (&["ABC", "DEF"], Transform::Normal),
        (&["CF", "BE", "AD"], Transform::Rotate90),
        (&["FED", "CBA"], Transform::Rotate180),
        (&["DA", "EB", "FC"], Transform::Rotate270),
        (&["CBA", "FED"], Transform::Flipped),
        (&["DEF", "ABC"], Transform::Flipped180),
        (&["AD", "BE", "CF"], Transform::Flipped90),
        (&["FC", "EB", "DA"], Transform::Flipped270),
    ];
    for (rows, transform) in cases {
        let picture = letters(rows, transform);
        let map = picture.map().unwrap();
        let whole: Vec<u8> = "ABCDEF".chars().flat_map(rgb_of).collect();
        assert_eq!(to_rgb(&picture).unwrap().data, whole, "{transform:?}");
        for (i, letter) in "ABCDEF".chars().enumerate() {
            let (x, y) = (i as u32 % 3, i as u32 / 3);
            let [r, g, b] = rgb_of(letter);
            assert_eq!(
                upright_pixel(&picture, map.as_slice(), x, y),
                Some([r, g, b, 255]),
                "{transform:?} ({x}, {y})"
            );
        }
        assert_eq!(upright_pixel(&picture, map.as_slice(), 3, 0), None);
        assert_eq!(upright_pixel(&picture, map.as_slice(), 0, 2), None);
    }
}
