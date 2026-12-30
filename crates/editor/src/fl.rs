//! Looks up the editor's strings in the Fluent files under `i18n/`. English only.

use std::sync::LazyLock;

use i18n_embed::fluent::{FluentLanguageLoader, fluent_language_loader};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Localizations;

pub static LANGUAGE_LOADER: LazyLock<FluentLanguageLoader> =
    LazyLock::new(|| cosmic_ext_astrograph::fl::load(fluent_language_loader!(), &Localizations));

/// The text of a message, with optional `name = value` arguments.
macro_rules! fl {
    ($message_id:literal) => {{ i18n_embed_fl::fl!($crate::fl::LANGUAGE_LOADER, $message_id) }};
    ($message_id:literal, $($args:expr),*) => {{
        i18n_embed_fl::fl!($crate::fl::LANGUAGE_LOADER, $message_id, $($args), *)
    }};
}
