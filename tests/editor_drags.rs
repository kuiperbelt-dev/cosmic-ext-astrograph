//! Pointer drags, saving, undo and text typing interleave without losing or doubling marks.

mod editor_common;

use cosmic_ext_astrograph::editor::keys::Tool;
use cosmic_ext_astrograph::editor::session::Button;
use editor_common::*;

#[test]
fn saving_in_the_middle_of_a_drag_leaves_nothing_to_undo() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("a.png");
    write_png(&path, 200, 100, [255; 3]);
    let mut s = open(&path);
    s.set_tool(Tool::Redact);
    drag(&mut s, (20.0, 20.0), (80.0, 60.0));
    s.set_tool(Tool::Select);
    s.press(50.0, 40.0, Button::Left);
    s.motion(60.0, 40.0, NONE);
    s.save(None).unwrap();
    s.release(60.0, 40.0, NONE);
    assert!(
        !s.can_undo(),
        "undo brings the old marks back over the saved picture"
    );
}

#[test]
fn saving_in_the_middle_of_a_crop_does_not_crop_twice() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("a.png");
    write_png(&path, 200, 100, [255; 3]);
    let mut s = open(&path);
    s.set_tool(Tool::Crop);
    s.press(20.0, 20.0, Button::Left);
    s.motion(120.0, 80.0, NONE);
    s.save(None).unwrap();
    s.release(120.0, 80.0, NONE);
    let saved = image::image_dimensions(&path).unwrap();
    assert_eq!(saved, (100, 60));
    s.save(None).unwrap();
    assert_eq!(image::image_dimensions(&path).unwrap(), saved);
    s.undo();
    s.save(None).unwrap();
    assert_eq!(image::image_dimensions(&path).unwrap(), (200, 100));
}
