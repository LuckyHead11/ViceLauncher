pub mod app;
pub mod assets;
pub mod pages;
pub mod palette;
pub mod state;
pub mod widgets;

/// Opens the single ViceLauncher window.
pub fn run() {
    app::run();
}
