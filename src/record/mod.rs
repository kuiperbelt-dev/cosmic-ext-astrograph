//! Recording: what happens between the selection and the finished file.
//!
//! The pictures are captured and encoded by a program of its own (`crates/recorder`), which the service starts for
//! each recording. This module runs that program and shows that a recording is on.

pub mod session;
pub mod shrink;
pub mod signs;
pub mod trim;

pub use session::{Recordings, Wanted};
