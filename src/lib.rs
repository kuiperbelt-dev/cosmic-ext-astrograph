//! Screenshots for the COSMIC desktop.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;
#[macro_use]
pub mod fl;
pub mod capture;
pub mod carried;
pub mod client;
pub mod clipboard;
pub mod compose;
pub mod edit;
pub mod editor;
pub mod geometry;
pub mod keys;
pub mod keys_offer;
pub mod naming;
pub mod notify;
pub mod ocr;
pub mod overlay;
pub mod pin;
pub mod place;
pub mod portal;
pub mod record;
pub mod reveal;
pub mod save;
pub mod select;
pub mod serve;
pub mod service;
pub mod settings;
pub mod sound;
pub mod testing;
pub mod thumb;
pub mod words;

#[cfg(test)]
mod test_script;
