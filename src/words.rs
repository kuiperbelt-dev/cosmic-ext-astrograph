//! Words for kinds that more than one window shows.

use std::time::Duration;

use crate::ocr;

/// What to say when reading the text in a picture did not give any.
pub fn ocr_error(e: &ocr::Error) -> String {
    match e {
        ocr::Error::Missing => fl!("ocr-missing"),
        ocr::Error::NoText => fl!("ocr-no-text"),
        ocr::Error::Canceled => fl!("ocr-canceled"),
        ocr::Error::MissingLanguage => fl!("ocr-missing-language"),
        ocr::Error::Failed(_) => fl!("ocr-failed"),
    }
}

/// A length as a clock shows it: `0:07`, `12:34`, `1:02:03`.
pub fn clock(length: Duration) -> String {
    let s = length.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}
