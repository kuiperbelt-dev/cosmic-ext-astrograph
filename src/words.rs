//! Words for kinds that more than one window shows.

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
