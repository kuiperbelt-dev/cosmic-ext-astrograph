use super::*;
use crate::editor::io::Format;
use crate::editor::marks::{Doc, Pt, RedactStyle, Shape, Style};
use crate::editor::render;
use crate::overlay::text::Text;
use std::sync::atomic::AtomicBool;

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

fn black_text(doc: &mut Doc, x: f32, y: f32, text: &str, size: f32) {
    let style = Style {
        color: [0, 0, 0],
        text_size: size,
        ..Style::default()
    };
    doc.add(
        Shape::Text {
            at: Pt::new(x, y),
            text: text.into(),
        },
        style,
    );
}

/// A white picture with each line of text in black, `size` pixels tall, one line per row of `line` pixels.
pub(crate) fn lines(w: u32, lines: &[&str], size: f32, line: f32) -> Picture {
    let h = (line * lines.len() as f32 + 40.0) as u32;
    let mut doc = Doc::default();
    for (i, t) in lines.iter().enumerate() {
        black_text(&mut doc, 20.0, 20.0 + line * i as f32, t, size);
    }
    let font = Text::load(None).expect("a font is installed");
    render::export(&white(w, h), &doc, &font)
}

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

fn fake(dir: &Path, name: &str, script: &str) -> PathBuf {
    let p = dir.join(name);
    crate::test_script::write(&p, script);
    p
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("astro-ocr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn reads_the_words_of_a_picture() {
    let pic = lines(
        700,
        &["Invoice 4821 is overdue", "Pay the balance today"],
        32.0,
        60.0,
    );
    let got = recognize(&pic, &never()).expect("tesseract reads it");
    assert_eq!(
        got.lines().filter(|l| !l.is_empty()).collect::<Vec<_>>(),
        ["Invoice 4821 is overdue", "Pay the balance today"]
    );
}

#[test]
fn a_redacted_word_is_not_in_the_output() {
    let mut doc = Doc::default();
    black_text(&mut doc, 20.0, 20.0, "Account number", 32.0);
    black_text(&mut doc, 20.0, 90.0, "TOPSECRET", 32.0);
    black_text(&mut doc, 20.0, 160.0, "Thank you", 32.0);
    doc.add(
        Shape::Redact {
            a: Pt::new(10.0, 80.0),
            b: Pt::new(400.0, 140.0),
        },
        Style {
            color: [0, 0, 0],
            redact: RedactStyle::Solid,
            ..Style::default()
        },
    );
    let font = Text::load(None).unwrap();
    // Without the redaction the word is readable, so its absence below is the redaction's doing.
    let mut plain = Doc::default();
    black_text(&mut plain, 20.0, 90.0, "TOPSECRET", 32.0);
    let shown = recognize(&render::export(&white(500, 220), &plain, &font), &never()).unwrap();
    assert_eq!(shown, "TOPSECRET");

    let flat = render::export(&white(500, 220), &doc, &font);
    let got = recognize(&flat, &never()).unwrap();
    assert!(!got.to_uppercase().contains("SECRET"), "got {got:?}");
    assert!(got.contains("Account number"), "got {got:?}");
    assert!(got.contains("Thank you"), "got {got:?}");
}

#[test]
fn an_area_reads_only_what_is_inside_it() {
    let pic = lines(
        700,
        &["Top line here", "Middle line here", "Bottom line here"],
        32.0,
        60.0,
    );
    let area = region(&pic, 0, 60, 700, 60);
    assert_eq!(recognize(&area, &never()).unwrap(), "Middle line here");
}

#[test]
fn without_tesseract_the_error_names_the_package() {
    let empty = scratch("none");
    let got = recognize_on(Some(empty.as_os_str()), &white(10, 10), &never());
    assert_eq!(got, Err(Error::Missing));
    let words = crate::words::ocr_error(&Error::Missing);
    assert!(words.contains("tesseract-ocr"), "{words}");
}

#[test]
fn a_failing_tesseract_is_an_error_not_empty_text() {
    let d = scratch("fail");
    let p = fake(&d, "tesseract", "cat >/dev/null; echo oops >&2; exit 3");
    let got = recognize_with(&p, &white(10, 10), &never());
    assert!(matches!(got, Err(Error::Failed(_))), "{got:?}");
}
