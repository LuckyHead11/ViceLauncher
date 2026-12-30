pub mod actions;
pub mod app;
pub mod art;
pub mod assets;
pub mod carry_saves;
pub mod console_window;
pub mod controller_art;
pub mod controller_diagram;
pub mod controller_mesh;
pub mod controller_model;
pub mod controllers_mapping;
pub mod dialogs;
pub mod dropdown;
pub mod failure;
pub mod festive;
pub mod find_ports;
pub mod fonts;
pub mod glance;
pub mod glow_assets;
pub mod icons;
pub mod language;
pub mod layout_editor;
pub mod lifecycle;
mod mcp_tools;
pub mod mod_settings;
pub mod mod_votes;
pub mod onboarding;
mod onboarding_tour;
pub mod options;
pub mod pad;
pub mod pages;
pub mod palette;
pub mod palette_extra;
mod panels;
mod pc_check;
pub mod port_screen;
pub mod quick_find;
pub mod review;
pub mod reviews;
pub mod save_manager;
pub mod setup;
pub mod share;
pub mod state;
pub mod text_edit;
pub mod toast;
pub mod tools;
pub mod update_screen;
pub mod whats_new;
pub mod widgets;
pub mod window_icon;

/// Opens the single ViceLauncher window.
pub fn run() {
    app::run_with_demo(false);
}

/// Opens ViceLauncher with the simulated demo controller already active.
pub fn run_with_demo(demo: bool) {
    app::run_with_demo(demo);
}
