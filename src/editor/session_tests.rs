use super::*;
use crate::editor::io::{self, Format, SaveError};

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
};

fn white(w: u32, h: u32) -> Picture {
    Picture {
        width: w,
        height: h,
        channels: 3,
        data: vec![255; (w * h * 3) as usize],
        format: Format::Png,
        color_chunks: vec![],
    }
}

/// A 200 x 100 picture in a 200 x 100 window: window pixels are picture pixels.
fn session() -> Session {
    let mut s = Session::new(
        white(200, 100),
        PathBuf::from("/nonexistent/a.png"),
        Text::load(None).expect("font"),
    );
    s.fit_margin = 0.0;
    s.resize(200.0, 100.0);
    s
}

fn drag(s: &mut Session, from: (f32, f32), to: (f32, f32), mods: Mods) {
    s.press(from.0, from.1, Button::Left);
    s.motion((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, mods);
    s.release(to.0, to.1, mods);
}

fn ch(c: char) -> Key<'static> {
    Key::Char {
        typed: Box::leak(c.to_string().into_boxed_str()),
        letter: c,
    }
}

fn p(x: f32, y: f32) -> Pt {
    Pt::new(x, y)
}

#[test]
fn a_rectangle_is_drawn_by_dragging_and_one_undo_removes_it() {
    let mut s = session();
    s.set_tool(Tool::Rect);
    drag(&mut s, (10.0, 10.0), (60.0, 40.0), NONE);
    assert_eq!(s.doc.marks.len(), 1);
    assert_eq!(
        s.doc.marks[0].shape,
        Shape::Rect {
            a: p(10.0, 10.0),
            b: p(60.0, 40.0)
        }
    );
    assert!(s.dirty());
    s.key(CTRL, ch('z'));
    assert!(s.doc.marks.is_empty());
    assert!(!s.dirty());
}

#[test]
fn select_moves_a_mark_and_one_undo_puts_it_back() {
    let mut s = session();
    s.set_tool(Tool::Rect);
    drag(&mut s, (20.0, 20.0), (80.0, 60.0), NONE);
    s.key(NONE, ch('s'));
    assert_eq!(s.tool, Tool::Select);
    drag(&mut s, (50.0, 20.0), (70.0, 35.0), NONE); // on the top edge
    assert_eq!(
        s.doc.marks[0].shape,
        Shape::Rect {
            a: p(40.0, 35.0),
            b: p(100.0, 75.0)
        }
    );
    assert_eq!(s.selected, Some(s.doc.marks[0].id));
    s.undo();
    assert_eq!(
        s.doc.marks[0].shape,
        Shape::Rect {
            a: p(20.0, 20.0),
            b: p(80.0, 60.0)
        }
    );
}

#[test]
fn typing_into_text_keeps_tool_letters_and_copy_and_save_act_on_the_picture() {
    let mut s = session();
    s.set_tool(Tool::Text);
    s.press(20.0, 20.0, Button::Left);
    s.release(20.0, 20.0, NONE);
    assert!(s.editing_text());
    for c in ['s', 'b', 'x'] {
        assert!(s.key(NONE, ch(c)).is_empty());
    }
    s.key(NONE, Key::Enter);
    s.key(NONE, ch('y'));
    s.key(NONE, Key::Backspace);
    s.key(NONE, ch('z'));
    assert_eq!(s.tool, Tool::Text, "typing never switches the tool");
    // Ctrl+C finishes the text and asks the interface to copy: the typed text is in the picture.
    assert_eq!(s.key(CTRL, ch('c')), vec![Cmd::Copy]);
    assert!(!s.editing_text());
    assert!(matches!(&s.doc.marks[0].shape, Shape::Text { text, .. } if text == "sbx\nz"));
    // The finished text is one undo step.
    s.undo();
    assert!(s.doc.marks.is_empty());
}

#[test]
fn ctrl_z_while_typing_drops_this_edit_and_empty_text_is_not_kept() {
    let mut s = session();
    s.set_tool(Tool::Text);
    s.press(20.0, 20.0, Button::Left);
    s.release(20.0, 20.0, NONE);
    s.key(NONE, ch('a'));
    s.key(CTRL, ch('z'));
    assert!(s.doc.marks.is_empty() && !s.editing_text() && !s.can_undo());
    s.press(20.0, 20.0, Button::Left);
    s.release(20.0, 20.0, NONE);
    s.key(NONE, Key::Escape);
    assert!(s.doc.marks.is_empty() && !s.can_undo(), "no text, no mark");
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

#[test]
fn a_crop_frame_is_dragged_and_adjusted_and_changes_nothing_until_it_is_applied() {
    let mut s = session();
    s.set_tool(Tool::Rect);
    s.set_tool(Tool::Crop);
    assert_eq!(s.crop_frame(), Some(rect(0.0, 0.0, 200.0, 100.0)));
    drag(&mut s, (-20.0, 10.0), (120.0, 140.0), NONE);
    assert_eq!(s.crop_frame(), Some(rect(0.0, 10.0, 120.0, 100.0)));
    assert_eq!(s.doc.crop, None);
    assert!(s.dirty(), "closing now would ask");
    // The right edge's handle moves that edge alone.
    drag(&mut s, (120.0, 55.0), (80.0, 70.0), NONE);
    assert_eq!(s.crop_frame(), Some(rect(0.0, 10.0, 80.0, 100.0)));
    // A stray click keeps the frame.
    s.press(50.0, 50.0, Button::Left);
    s.release(51.0, 51.0, NONE);
    assert_eq!(s.crop_frame(), Some(rect(0.0, 10.0, 80.0, 100.0)));
    s.key(NONE, Key::Enter);
    assert_eq!(s.doc.crop, Some(rect(0.0, 10.0, 80.0, 100.0)));
    assert_eq!((s.tool, s.crop_frame()), (Tool::Rect, None));
    let out = s.export();
    assert_eq!((out.width, out.height), (80, 90));
    s.undo();
    assert_eq!(s.doc.crop, None);
}

#[test]
fn escape_leaves_the_picture_as_it_was_and_a_copy_takes_the_frame_shown() {
    let mut s = session();
    s.set_tool(Tool::Crop);
    drag(&mut s, (200.0, 100.0), (50.0, 40.0), NONE);
    let out = s.export();
    assert_eq!((out.width, out.height), (50, 40));
    s.key(NONE, Key::Escape);
    assert_eq!(s.doc.crop, None);
    assert_eq!(s.tool, Tool::Arrow);
    assert!(!s.dirty() && !s.can_undo());
}

#[test]
fn saving_writes_flat_pixels_over_the_original_and_keeps_no_marks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    let mut pic = white(20, 10);
    pic.data[0..3].copy_from_slice(&[9, 8, 7]);
    std::fs::write(&path, io::encode(&pic).unwrap()).unwrap();
    let mut s = Session::new(
        io::open(&path).unwrap(),
        path.clone(),
        Text::load(None).expect("font"),
    );
    s.fit_margin = 0.0;
    s.resize(20.0, 10.0);
    s.set_tool(Tool::Redact);
    s.style.color = [1, 2, 3];
    drag(&mut s, (0.0, 0.0), (5.0, 5.0), NONE);
    assert!(s.has_redaction());
    assert_eq!(s.save(None).unwrap(), path);
    assert!(!s.dirty() && s.doc.marks.is_empty() && !s.can_undo() && !s.can_redo());
    let back = io::open(&path).unwrap();
    assert_eq!(&back.data[0..3], &[1, 2, 3]);
    assert_eq!(&back.data[3 * 20..3 * 20 + 3], &[1, 2, 3]);
    assert_eq!(&back.data[5 * 3..5 * 3 + 3], &[255, 255, 255]);
    assert_eq!(
        s.picture().data,
        back.data,
        "the session holds exactly what was saved"
    );
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.png"]);
}

/// A session on a 20 x 10 white file, one window pixel per picture pixel.
fn on_a_file(dir: &std::path::Path) -> (Session, std::path::PathBuf) {
    let path = dir.join("a.png");
    std::fs::write(&path, io::encode(&white(20, 10)).unwrap()).unwrap();
    let mut s = Session::new(
        io::open(&path).unwrap(),
        path.clone(),
        Text::load(None).expect("font"),
    );
    s.fit_margin = 0.0;
    s.resize(20.0, 10.0);
    (s, path)
}

#[test]
fn save_keeps_marks_and_undo_when_nothing_was_ever_covered() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, path) = on_a_file(dir.path());
    s.set_tool(Tool::Crop);
    drag(&mut s, (20.0, 10.0), (10.0, 8.0), NONE);
    s.save(None).unwrap();
    assert!(!s.dirty() && s.can_undo());
    assert_eq!(io::open(&path).unwrap().width, 10);
    // Saving again crops once, not twice.
    s.save(None).unwrap();
    assert_eq!(io::open(&path).unwrap().width, 10);
    s.undo();
    assert!(s.dirty());
    s.save(None).unwrap();
    let back = io::open(&path).unwrap();
    assert_eq!(
        (back.width, back.height),
        (20, 10),
        "the whole picture is back"
    );
}

#[test]
fn save_is_final_once_something_was_covered_even_if_it_was_undone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, _) = on_a_file(dir.path());
    s.set_tool(Tool::Redact);
    drag(&mut s, (0.0, 0.0), (5.0, 5.0), NONE);
    s.undo();
    // A new mark drops the redo that held the redaction; the picture still had one.
    s.set_tool(Tool::Crop);
    drag(&mut s, (20.0, 10.0), (10.0, 8.0), NONE);
    s.save(None).unwrap();
    assert!(!s.can_undo() && !s.can_redo() && s.doc.crop.is_none());
    assert_eq!((s.picture().width, s.picture().height), (10, 8));
}

#[test]
fn covering_after_a_kept_save_bakes_everything_in_and_forgets_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, path) = on_a_file(dir.path());
    s.set_tool(Tool::Crop);
    drag(&mut s, (20.0, 10.0), (10.0, 8.0), NONE);
    s.save(None).unwrap();
    s.set_tool(Tool::Redact);
    s.style.color = [1, 2, 3];
    drag(&mut s, (0.0, 0.0), (5.0, 5.0), NONE);
    s.save(None).unwrap();
    assert!(!s.can_undo() && !s.can_redo() && s.doc.marks.is_empty());
    assert_eq!(s.picture().data, io::open(&path).unwrap().data);
    assert_eq!((s.picture().width, s.picture().height), (10, 8));
}

#[test]
fn a_failed_save_loses_nothing() {
    let mut s = session();
    s.set_tool(Tool::Rect);
    drag(&mut s, (10.0, 10.0), (60.0, 40.0), NONE);
    let err = s.save(None).unwrap_err();
    assert_eq!(err, SaveError::Vanished);
    assert_eq!(s.doc.marks.len(), 1);
    assert!(s.dirty());
    assert!(s.can_undo());
}

#[test]
fn the_frame_shows_the_marks_and_the_selection_but_the_export_shows_only_marks() {
    let mut s = session();
    s.set_tool(Tool::Redact);
    s.style.color = [0, 0, 0];
    drag(&mut s, (20.0, 20.0), (80.0, 60.0), NONE);
    s.set_tool(Tool::Select);
    s.press(50.0, 40.0, Button::Left);
    s.release(50.0, 40.0, NONE);
    let (w, h, frame) = s.frame();
    assert_eq!((w, h, frame.len()), (200, 100, 200 * 100 * 4));
    let at = |x: usize, y: usize| frame[(y * 200 + x) * 4..(y * 200 + x) * 4 + 3].to_vec();
    assert_eq!(at(50, 40), vec![0, 0, 0]);
    assert_eq!(at(150, 80), vec![255, 255, 255]);
    // The selection's outline is drawn 5 pixels outside the redaction's edge, in the accent color.
    assert_ne!(at(50, 15), vec![255, 255, 255]);
    let out = s.export();
    assert_eq!(
        &out.data[(15 * 200 + 50) * 3..(15 * 200 + 50) * 3 + 3],
        &[255, 255, 255]
    );
}

#[test]
fn redactions_are_reported_once_a_drag_ends_and_follow_move_and_undo() {
    let mut s = session();
    s.set_tool(Tool::Redact);
    s.press(20.0, 20.0, Button::Left);
    s.motion(60.0, 40.0, NONE);
    assert_eq!(s.redactions(), None, "nothing is settled mid-drag");
    s.release(60.0, 40.0, NONE);
    let drawn = s.redactions().unwrap();
    assert_eq!(drawn.len(), 1);
    s.set_tool(Tool::Rect);
    drag(&mut s, (100.0, 20.0), (140.0, 60.0), NONE);
    assert_eq!(s.redactions().unwrap(), drawn, "other marks do not count");
    s.set_tool(Tool::Select);
    drag(&mut s, (40.0, 30.0), (80.0, 50.0), NONE);
    let moved = s.redactions().unwrap();
    assert_ne!(moved, drawn);
    s.undo();
    assert_eq!(s.redactions().unwrap(), drawn);
}

#[test]
fn closing_loses_nothing_once_the_marks_are_copied() {
    let mut s = session();
    assert!(!s.lost_on_close());
    drag(&mut s, (20.0, 20.0), (80.0, 60.0), NONE);
    assert!(s.lost_on_close());
    let copy = s.result_doc();
    s.set_copied(Some(copy));
    assert!(!s.lost_on_close());
    drag(&mut s, (100.0, 20.0), (160.0, 60.0), NONE);
    assert!(
        s.lost_on_close(),
        "a mark drawn after the copy is nowhere else"
    );
    s.undo();
    assert!(!s.lost_on_close(), "back to what was copied");
    s.set_copied(None);
    assert!(s.lost_on_close());
}
