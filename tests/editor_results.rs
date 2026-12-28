//! What the editor shows and writes: drawing order, translucency, the window after a save, colors, and who
//! owns the clipboard picture.

mod editor_common;

use std::fs;

use cosmic_ext_astrograph::editor::io::{self, Format};
use cosmic_ext_astrograph::editor::keys::Tool;
use editor_common::*;

fn at(s: &mut cosmic_ext_astrograph::editor::session::Session, x: usize, y: usize) -> [u8; 3] {
    let (w, _, frame) = s.frame();
    let i = (y * w as usize + x) * 4;
    [frame[i], frame[i + 1], frame[i + 2]]
}

#[test]
fn after_a_save_the_window_shows_the_saved_pixels() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("a.png");
    write_png(&path, 100, 50, [255; 3]);
    let mut s = open(&path);
    s.set_tool(Tool::Redact);
    s.style.color = [0, 0, 0];
    drag(&mut s, (20.0, 10.0), (60.0, 40.0));
    assert_eq!(at(&mut s, 40, 25), [0, 0, 0]);
    s.save(None).unwrap();
    assert_eq!(at(&mut s, 40, 25), [0, 0, 0], "the old pixels are back");
    assert_eq!(at(&mut s, 80, 25), [255; 3]);
}

#[test]
fn saving_under_a_new_name_continues_with_that_file() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (d.path().join("a.png"), d.path().join("b.png"));
    write_png(&a, 40, 20, [255; 3]);
    let before = fs::read(&a).unwrap();
    let mut s = open(&a);
    redact_all(&mut s);
    assert_eq!(s.save(Some(b.clone())).unwrap(), b);
    assert_eq!(s.path, b);
    s.set_tool(Tool::Line);
    drag(&mut s, (5.0, 5.0), (30.0, 5.0));
    assert_eq!(
        s.save(None).unwrap(),
        b,
        "the next save goes to the new file"
    );
    assert_eq!(fs::read(&a).unwrap(), before, "the original is untouched");
}

#[test]
fn a_save_hands_back_the_png_for_the_clipboard_from_the_same_drawing() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("a.png");
    write_png(&path, 40, 20, [255; 3]);
    let mut s = open(&path);
    redact_all(&mut s);
    let job = s.begin_save(None, false, true).unwrap();
    let done = job.run();
    let written = fs::read(&path).unwrap();
    let mut done = done;
    let png = done.0.as_mut().unwrap().png.take().unwrap();
    assert_eq!(png, written, "the clipboard gets the bytes of the file");
    s.finish_save(done).unwrap();

    // A JPEG file still gives the clipboard a PNG, of the same pixels.
    let jpg = d.path().join("a.jpg");
    fs::write(
        &jpg,
        io::encode(&picture(40, 20, [255; 3], Format::Jpeg)).unwrap(),
    )
    .unwrap();
    let mut s = open(&jpg);
    redact_all(&mut s);
    let mut done = s.begin_save(None, false, true).unwrap().run();
    let png = done.0.as_mut().unwrap().png.take().unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    assert_eq!(&fs::read(&jpg).unwrap()[..2], b"\xff\xd8");
    s.finish_save(done).unwrap();
}
