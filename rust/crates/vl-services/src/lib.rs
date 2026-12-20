//! Runtime services for the Rust ViceLauncher. No UI types live here.

pub mod assets;
pub mod catalog;
mod error;
pub mod selftest;
pub mod startup;

pub use error::ServiceError;
