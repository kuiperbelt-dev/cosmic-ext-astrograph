//! Reading the text in the picture and putting it on the clipboard.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use cosmic_ext_astrograph::editor::marks::Rect;
use cosmic_ext_astrograph::editor::session::RenderJob;
use cosmic_ext_astrograph::ocr;

/// Why no text was read.
#[derive(Clone, Debug)]
pub enum Fail {
    OutsidePicture,
    Ocr(ocr::Error),
}

/// Reads the text in the result of `job`, or in `area` of it. Blocks until done or canceled, so call it from a
/// blocking context. The pixels read are the flattened result: a redaction is already drawn in, so what it hides is
/// not read. The text is copied by the window, and only if the picture has not changed since.
pub fn read(job: &RenderJob, area: Option<Rect>, cancel: &Arc<AtomicBool>) -> Result<String, Fail> {
    let pic = job.text_picture(area).ok_or(Fail::OutsidePicture)?;
    ocr::recognize(&pic, cancel).map_err(|e| {
        if !matches!(e, ocr::Error::Canceled) {
            cosmic_ext_log::warning!("text-read-failed", "Reading the text failed: {e:?}");
        }
        Fail::Ocr(e)
    })
}
