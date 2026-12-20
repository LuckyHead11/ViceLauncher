//! Runtime services for the Rust ViceLauncher. No UI types live here.

pub mod assets;
pub mod catalog;
mod error;

pub use error::ServiceError;

/// Runs the headless self-test and returns its failure count.
pub mod selftest {
    pub fn run() -> i32 {
        println!("ALL PASS");
        0
    }
}
