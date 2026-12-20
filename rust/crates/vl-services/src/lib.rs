//! Runtime services for the Rust ViceLauncher. No UI types live here.

pub mod assets;
pub mod catalog;
mod error;
pub mod mods;
pub mod ports;
pub mod selftest;
pub mod sessions;
pub mod startup;

pub use error::ServiceError;
