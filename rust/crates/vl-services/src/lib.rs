//! Runtime services for the Rust ViceLauncher. No UI types live here.

pub mod assets;
pub mod board;
pub mod catalog;
pub mod catalogue_sync;
pub mod console;
pub mod deps;
mod error;
pub mod failure;
pub mod festive;
pub mod install;
pub mod mods;
pub mod mods_actions;
pub mod net;
pub mod option_menu;
pub mod play;
pub mod ports;
pub mod progress;
pub mod repo_info;
pub mod save_manager;
pub mod saves_ops;
pub mod score;
pub mod selftest;
pub mod sessions;
pub mod startup;
pub mod store;
pub mod updater;

pub use error::ServiceError;
