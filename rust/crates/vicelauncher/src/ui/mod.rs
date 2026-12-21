pub mod actions;
pub mod app;
pub mod assets;
pub mod console_window;
pub mod dialogs;
pub mod failure;
pub mod festive;
pub mod fonts;
pub mod glow_assets;
pub mod icons;
pub mod options;
pub mod pages;
pub mod palette;
pub mod palette_extra;
pub mod review;
pub mod save_manager;
pub mod state;
pub mod tools;
pub mod widgets;
pub mod window_icon;

/// Opens the single ViceLauncher window.
pub fn run() {
    app::run();
}
