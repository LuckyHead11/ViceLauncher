//! Per-port tools view (the WPF `PortToolsWindow`): launch presets, saves, logs, repair and shaders.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px, rgb};

use super::actions::{DialogAction, DialogState};
use super::app::LauncherApp;
use super::palette::Palette;
use super::widgets;

fn section(title: &'static str, p: &Palette) -> Div {
    div()
        .mb(px(6.0))
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .child(title)
}

fn card(p: &Palette) -> Div {
    widgets::panel_card(p, 12.0)
        .p(px(14.0))
        .mb(px(12.0))
        .flex()
        .flex_col()
}

fn line(text: String, p: &Palette) -> Div {
    div()
        .text_size(px(11.5))
        .text_color(rgb(p.muted))
        .child(text)
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(tools) = app.tools.clone() else {
        return div().into_any_element();
    };
    let port_id = tools.port_id.clone();
    let state =
        vl_services::store::load_state(&app.snapshot.local_root, &app.snapshot.settings, &port_id);
    let exe = state
        .get("exe")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_owned();
    let _ = &tools;
    let running = tools.running;

    // Header.
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(26.0))
        .pt(px(18.0))
        .pb(px(14.0))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex()
                .flex_col()
                .child(widgets::eyebrow("PORT TOOLS", p))
                .child(
                    div()
                        .mt(px(3.0))
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(tools.port_name.clone()),
                ),
        )
        .child(
            widgets::ghost_button_sized("tools-close", "Done", p, 13.0, 12.0, 5.0).on_click(
                cx.listener(|this, _, _, cx| {
                    this.tools = None;
                    cx.notify();
                }),
            ),
        );

    let mut body = div()
        .id("tools-scroll")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px(px(26.0))
        .py(px(16.0))
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(12.0));

    // Column 1: launch presets.
    let env_text = tools
        .prefs
        .env
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("\n");
    let shader_exe = tools.prefs.shader_exe.clone();
    let shader_args = tools.prefs.shader_args.clone();
    let mut presets = card(p)
        .w(px(360.0))
        .child(section("LAUNCH PRESETS", p))
        .child(line(
            if tools.prefs.active_preset.trim().is_empty() {
                "No preset selected — the recipe defaults are used.".to_owned()
            } else {
                format!("Active preset: {}", tools.prefs.active_preset)
            },
            p,
        ));
    if tools.prefs.presets.is_empty() {
        presets = presets.child(line("No presets saved for this port yet.".to_owned(), p));
    } else {
        for (index, preset) in tools.prefs.presets.iter().enumerate() {
            let name = preset
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("Preset")
                .to_owned();
            let args = preset
                .get("args")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_owned();
            let active = name.eq_ignore_ascii_case(&tools.prefs.active_preset);
            presets = presets.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .py(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child(name.clone()),
                            )
                            .child(line(
                                if args.trim().is_empty() {
                                    "No extra arguments".to_owned()
                                } else {
                                    args
                                },
                                p,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                widgets::secondary_button_sized(
                                    if active {
                                        "tools-preset-active"
                                    } else {
                                        "tools-preset-use"
                                    },
                                    if active { "Active" } else { "Use" },
                                    p,
                                    11.0,
                                    8.0,
                                    3.0,
                                )
                                .on_click(cx.listener({
                                    let name = name.clone();
                                    let port_id = port_id.clone();
                                    move |this, _, _, cx| {
                                        let root = this.snapshot.local_root.clone();
                                        let settings = this.snapshot.settings.clone();
                                        let mut prefs = vl_services::store::load_prefs(
                                            &root, &settings, &port_id,
                                        );
                                        prefs.active_preset =
                                            if prefs.active_preset.eq_ignore_ascii_case(&name) {
                                                String::new()
                                            } else {
                                                name.clone()
                                            };
                                        if let Err(error) = vl_services::store::save_prefs(
                                            &root, &settings, &port_id, &prefs,
                                        ) {
                                            this.show_info(
                                                "Could not save the preset",
                                                error.to_string(),
                                            );
                                        } else {
                                            this.reload_tools();
                                            this.set_status(
                                                if prefs.active_preset.is_empty() {
                                                    "Preset cleared".to_owned()
                                                } else {
                                                    format!("Preset {} active", prefs.active_preset)
                                                },
                                                true,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }
                                })),
                            )
                            .child(
                                widgets::ghost_button_sized(
                                    "tools-preset-delete",
                                    "×",
                                    p,
                                    12.0,
                                    7.0,
                                    2.0,
                                )
                                .on_click(cx.listener({
                                    let name = name.clone();
                                    let port_id = port_id.clone();
                                    move |this, _, _, cx| {
                                        let root = this.snapshot.local_root.clone();
                                        let settings = this.snapshot.settings.clone();
                                        let mut prefs = vl_services::store::load_prefs(
                                            &root, &settings, &port_id,
                                        );
                                        prefs.presets.retain(|preset| {
                                            preset
                                                .get("name")
                                                .and_then(|value| value.as_str())
                                                .unwrap_or("")
                                                .to_lowercase()
                                                != name.to_lowercase()
                                        });
                                        if prefs.active_preset.eq_ignore_ascii_case(&name) {
                                            prefs.active_preset.clear();
                                        }
                                        let _ = vl_services::store::save_prefs(
                                            &root, &settings, &port_id, &prefs,
                                        );
                                        this.reload_tools();
                                        cx.notify();
                                    }
                                })),
                            ),
                    ),
            );
            let _ = index;
        }
    }
    presets = presets
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    widgets::secondary_button_sized("tools-save-preset", "Save current as preset…", p, 11.5, 10.0, 5.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            move |this, _, window, cx| {
                                this.open_dialog(
                                    DialogState::prompt(
                                        "Save preset",
                                        "Names the current launch arguments and environment variables as a reusable preset.",
                                        &["Preset name"],
                                        &[""],
                                        "Save",
                                        DialogAction::SavePreset { port_id: port_id.clone() },
                                    ),
                                    window,
                                    cx,
                                );
                            }
                        })),
                )
                .child(
                    widgets::ghost_button_sized("tools-edit-args", "Launch arguments…", p, 11.5, 8.0, 4.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            let args = tools.prefs.args.clone();
                            move |this, _, window, cx| {
                                this.open_dialog(
                                    DialogState::prompt(
                                        "Extra launch arguments",
                                        "Added after the recipe's own arguments when no preset overrides them.",
                                        &["Arguments"],
                                        &[&args],
                                        "Save",
                                        DialogAction::LaunchArgs { port_id: port_id.clone() },
                                    ),
                                    window,
                                    cx,
                                );
                            }
                        })),
                )
                .child(
                    widgets::ghost_button_sized("tools-edit-env", "Environment…", p, 11.5, 8.0, 4.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            let env_text = env_text.clone();
                            move |this, _, window, cx| {
                                let mut dialog = DialogState::prompt(
                                    "Environment variables",
                                    "One KEY=VALUE per line (Enter adds a line, Ctrl+Enter saves). These are set for this port when it launches.",
                                    &["Variables"],
                                    &[&env_text],
                                    "Save",
                                    DialogAction::EnvVars { port_id: port_id.clone() },
                                )
                                .with_multiline(&[0]);
                                if let Some(field) = dialog.fields.first_mut() {
                                    field.value = env_text.clone();
                                }
                                this.open_dialog(dialog, window, cx);
                            }
                        })),
                )
                .child(
                    widgets::ghost_button_sized("tools-edit-shader", "Shader command…", p, 11.5, 8.0, 4.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            let shader_exe = shader_exe.clone();
                            let shader_args = shader_args.clone();
                            move |this, _, window, cx| {
                                this.open_dialog(
                                    DialogState::prompt(
                                        "Shader warm-up command",
                                        "Program and arguments used by Prepare shaders when the recipe does not define its own.",
                                        &["Program", "Arguments"],
                                        &[&shader_exe, &shader_args],
                                        "Save",
                                        DialogAction::ShaderCommand { port_id: port_id.clone() },
                                    ),
                                    window,
                                    cx,
                                );
                            }
                        })),
                ),
        );

    // Column 2: saves & reports.
    let save_dir = vl_services::saves_ops::save_dir(
        &app.snapshot.local_root,
        &app.snapshot.settings,
        &app.snapshot.catalog,
        &port_id,
    );
    let output_root =
        vl_services::store::output_root(&app.snapshot.local_root, &app.snapshot.settings);
    let saves = card(p)
        .w(px(360.0))
        .child(section("SAVES & REPORTS", p))
        .child(line(format!("Save folder: {}", save_dir.display()), p))
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    widgets::secondary_button_sized(
                        "tools-export-saves",
                        "Export saves",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            let root = this.snapshot.local_root.clone();
                            let settings = this.snapshot.settings.clone();
                            let catalog = this.snapshot.catalog.clone();
                            let id = port_id.clone();
                            this.start_task(
                                "tools",
                                "Exporting saves",
                                None,
                                vl_services::progress::RefreshKind::None,
                                cx,
                                move |_reporter| {
                                    vl_services::saves_ops::export_saves_zip(
                                        &root, &settings, &catalog, &id,
                                    )
                                },
                            );
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized(
                        "tools-import-saves-zip",
                        "Import zip",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            let Some(source) =
                                this.pick_file("Import saves zip", &[("Save zip", &["zip"])])
                            else {
                                return;
                            };
                            let root = this.snapshot.local_root.clone();
                            let settings = this.snapshot.settings.clone();
                            let catalog = this.snapshot.catalog.clone();
                            let id = port_id.clone();
                            this.start_task(
                                "tools",
                                "Importing saves",
                                None,
                                vl_services::progress::RefreshKind::Saves,
                                cx,
                                move |reporter| {
                                    vl_services::saves_ops::import_saves(
                                        &root, &settings, &catalog, &id, &source, reporter,
                                    )
                                },
                            );
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized(
                        "tools-import-saves-folder",
                        "Import folder",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            let Some(source) = this.pick_folder("Import saves folder", None) else {
                                return;
                            };
                            let root = this.snapshot.local_root.clone();
                            let settings = this.snapshot.settings.clone();
                            let catalog = this.snapshot.catalog.clone();
                            let id = port_id.clone();
                            this.start_task(
                                "tools",
                                "Importing saves",
                                None,
                                vl_services::progress::RefreshKind::Saves,
                                cx,
                                move |reporter| {
                                    vl_services::saves_ops::import_saves(
                                        &root, &settings, &catalog, &id, &source, reporter,
                                    )
                                },
                            );
                        }
                    })),
                )
                .child(
                    widgets::ghost_button_sized(
                        "tools-open-saves",
                        "Open saves folder",
                        p,
                        11.5,
                        8.0,
                        4.0,
                    )
                    .on_click(cx.listener({
                        let save_dir = save_dir.clone();
                        move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&save_dir);
                            match vl_platform::open_path(&save_dir) {
                                Ok(()) => this.set_status(
                                    format!("Opened {}", save_dir.display()),
                                    true,
                                    cx,
                                ),
                                Err(error) => {
                                    this.show_info("Could not open the save folder", error);
                                    cx.notify();
                                }
                            }
                        }
                    })),
                ),
        )
        .child(div().mt(px(8.0)).child(section("LOGS & OUTPUT", p)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    widgets::ghost_button_sized("tools-open-logs", "Open logs", p, 11.5, 8.0, 4.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            move |this, _, _, cx| {
                                let dir = vl_services::store::logs_dir(
                                    &this.snapshot.local_root,
                                    &this.snapshot.settings,
                                    &port_id,
                                );
                                let _ = std::fs::create_dir_all(&dir);
                                match vl_platform::open_path(&dir) {
                                    Ok(()) => this.set_status(
                                        format!("Opened {}", dir.display()),
                                        true,
                                        cx,
                                    ),
                                    Err(error) => {
                                        this.show_info("Could not open the logs folder", error);
                                        cx.notify();
                                    }
                                }
                            }
                        })),
                )
                .child(
                    widgets::ghost_button_sized(
                        "tools-open-latest-log",
                        "Latest log",
                        p,
                        11.5,
                        8.0,
                        4.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            let dir = vl_services::store::logs_dir(
                                &this.snapshot.local_root,
                                &this.snapshot.settings,
                                &port_id,
                            );
                            let latest = std::fs::read_dir(&dir).ok().and_then(|entries| {
                                entries
                                    .filter_map(Result::ok)
                                    .filter(|entry| entry.path().is_file())
                                    .filter_map(|entry| {
                                        let meta = entry.metadata().ok()?;
                                        Some((meta.modified().ok()?, entry.path()))
                                    })
                                    .max_by_key(|(time, _)| *time)
                                    .map(|(_, path)| path)
                            });
                            match latest {
                                Some(path) => match vl_platform::open_path(&path) {
                                    Ok(()) => this.set_status(
                                        format!("Opened {}", path.display()),
                                        true,
                                        cx,
                                    ),
                                    Err(error) => {
                                        this.show_info("Could not open the log", error);
                                        cx.notify();
                                    }
                                },
                                None => {
                                    this.show_info(
                                        "No logs yet",
                                        "This port has not written a log file yet.",
                                    );
                                    cx.notify();
                                }
                            }
                        }
                    })),
                )
                .child(
                    widgets::ghost_button_sized(
                        "tools-open-reports",
                        "Reports folder",
                        p,
                        11.5,
                        8.0,
                        4.0,
                    )
                    .on_click(cx.listener({
                        let dir = vl_services::store::reports_dir(
                            &app.snapshot.local_root,
                            &app.snapshot.settings,
                        );
                        move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&dir);
                            match vl_platform::open_path(&dir) {
                                Ok(()) => {
                                    this.set_status(format!("Opened {}", dir.display()), true, cx)
                                }
                                Err(error) => {
                                    this.show_info("Could not open the reports folder", error);
                                    cx.notify();
                                }
                            }
                        }
                    })),
                )
                .child(
                    widgets::ghost_button_sized(
                        "tools-open-exports",
                        "Exports folder",
                        p,
                        11.5,
                        8.0,
                        4.0,
                    )
                    .on_click(cx.listener({
                        let dir = output_root.join("saves");
                        move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&dir);
                            match vl_platform::open_path(&dir) {
                                Ok(()) => {
                                    this.set_status(format!("Opened {}", dir.display()), true, cx)
                                }
                                Err(error) => {
                                    this.show_info("Could not open the exports folder", error);
                                    cx.notify();
                                }
                            }
                        }
                    })),
                ),
        );

    // Column 3: install & diagnostics.
    let repo_current = tools.repo_override.clone();
    let mut install = card(p)
        .w(px(360.0))
        .child(section("INSTALL", p))
        .child(line(
            if tools.installed_ref.is_empty() {
                "No installed build recorded.".to_owned()
            } else {
                format!("Installed: {}", tools.installed_ref)
            },
            p,
        ))
        .child(line(
            format!(
                "Program: {}",
                if exe.is_empty() { "not resolved" } else { &exe }
            ),
            p,
        ))
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    widgets::secondary_button_sized(
                        "tools-shortcut",
                        "Desktop shortcut",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            this.open_desktop_shortcut(&port_id, cx);
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized(
                        "tools-repair",
                        "Repair links",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            let root = this.snapshot.local_root.clone();
                            let settings = this.snapshot.settings.clone();
                            let catalog = this.snapshot.catalog.clone();
                            let id = port_id.clone();
                            let Some(recipe) = vl_services::store::recipe_for_id(&catalog, &id)
                            else {
                                this.show_info("No recipe", "This port has no install recipe.");
                                cx.notify();
                                return;
                            };
                            this.start_task(
                                "tools",
                                "Repairing links",
                                None,
                                vl_services::progress::RefreshKind::Ports,
                                cx,
                                move |reporter| {
                                    vl_services::install::repair_links(
                                        &root, &settings, &id, &recipe, reporter,
                                    )
                                },
                            );
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized(
                        "tools-shaders",
                        "Prepare shaders",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            let root = this.snapshot.local_root.clone();
                            let settings = this.snapshot.settings.clone();
                            let catalog = this.snapshot.catalog.clone();
                            let id = port_id.clone();
                            let Some(recipe) = vl_services::store::recipe_for_id(&catalog, &id)
                            else {
                                this.show_info("No recipe", "This port has no install recipe.");
                                cx.notify();
                                return;
                            };
                            this.start_task(
                                "tools",
                                "Preparing shaders",
                                None,
                                vl_services::progress::RefreshKind::Ports,
                                cx,
                                move |reporter| {
                                    vl_services::install::prepare_shaders(
                                        &root, &settings, &id, &recipe, reporter,
                                    )
                                },
                            );
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized(
                        "tools-check",
                        "Check update",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            this.check_port_update_action(&port_id, cx);
                        }
                    })),
                )
                .child(
                    if running {
                        widgets::danger_button("tools-stop", "Stop port", p)
                    } else {
                        widgets::ghost_button_sized("tools-stop", "Stop port", p, 11.5, 8.0, 4.0)
                    }
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        move |this, _, _, cx| {
                            this.stop_port(&port_id, cx);
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized(
                        "tools-console",
                        if vl_services::console::active() {
                            "Open console"
                        } else {
                            "Console"
                        },
                        p,
                        11.5,
                        10.0,
                        5.0,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if vl_services::console::snapshot().is_some() {
                            this.open_console(cx);
                        } else {
                            this.show_info(
                                "No console session",
                                "Launch a port first; its console opens automatically when Show the console window is on.",
                            );
                            cx.notify();
                        }
                    })),
                )
                .child(
                    widgets::secondary_button_sized("tools-pause", "Pause", p, 11.5, 10.0, 5.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            move |this, _, _, cx| {
                                let state = vl_services::store::load_state(
                                    &this.snapshot.local_root,
                                    &this.snapshot.settings,
                                    &port_id,
                                );
                                let pid = state
                                    .get("pid")
                                    .and_then(|value| value.as_u64())
                                    .map(|value| value as u32);
                                match pid {
                                    Some(pid) => match vl_platform::suspend_process(pid) {
                                        Ok(()) => this.set_status("Port paused", true, cx),
                                        Err(error) => {
                                            this.show_info("Could not pause the port", error);
                                            cx.notify();
                                        }
                                    },
                                    None => {
                                        this.show_info("Port is not running", "Launch the port first.");
                                        cx.notify();
                                    }
                                }
                            }
                        })),
                )
                .child(
                    widgets::secondary_button_sized("tools-resume", "Resume", p, 11.5, 10.0, 5.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            move |this, _, _, cx| {
                                let state = vl_services::store::load_state(
                                    &this.snapshot.local_root,
                                    &this.snapshot.settings,
                                    &port_id,
                                );
                                let pid = state
                                    .get("pid")
                                    .and_then(|value| value.as_u64())
                                    .map(|value| value as u32);
                                match pid {
                                    Some(pid) => match vl_platform::resume_process(pid) {
                                        Ok(()) => this.set_status("Port resumed", true, cx),
                                        Err(error) => {
                                            this.show_info("Could not resume the port", error);
                                            cx.notify();
                                        }
                                    },
                                    None => {
                                        this.show_info("Port is not running", "Launch the port first.");
                                        cx.notify();
                                    }
                                }
                            }
                        })),
                ),
        )
        .child(div().mt(px(8.0)).child(line(
            if tools.shaders_prepared {
                "Shaders are prepared for the installed build.".to_owned()
            } else {
                "Shaders are not prepared for the installed build yet.".to_owned()
            },
            p,
        )));

    // Repository override.
    let repo_card = card(p)
        .w(px(360.0))
        .child(section("PORT SOURCE", p))
        .child(line(
            if repo_current.trim().is_empty() {
                "Using the shipped repository link.".to_owned()
            } else {
                format!("Override: {}", repo_current)
            },
            p,
        ))
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    widgets::secondary_button_sized("tools-repo-change", "Change repository…", p, 11.5, 10.0, 5.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            let current = repo_current.clone();
                            move |this, _, window, cx| {
                                this.open_dialog(
                                    DialogState::prompt(
                                        "Repository link",
                                        "An owner/name pair or a full URL that replaces the shipped repository. Leave empty to use the shipped link.",
                                        &["Repository"],
                                        &[&current],
                                        "Save",
                                        DialogAction::RepoOverride { port_id: port_id.clone() },
                                    ),
                                    window,
                                    cx,
                                );
                            }
                        })),
                )
                .child(
                    widgets::ghost_button_sized("tools-repo-clear", "Clear", p, 11.5, 8.0, 4.0)
                        .on_click(cx.listener({
                            let port_id = port_id.clone();
                            move |this, _, _, cx| {
                                let mut settings = this.snapshot.settings.clone();
                                let mut map = settings
                                    .raw("repoOverrides")
                                    .and_then(|value| value.as_object())
                                    .cloned()
                                    .unwrap_or_default();
                                map.retain(|key, _| !key.eq_ignore_ascii_case(&port_id));
                                settings.set("repoOverrides", serde_json::Value::Object(map));
                                match vl_services::store::save_settings(&this.snapshot.local_root, &settings) {
                                    Ok(()) => {
                                        this.snapshot.settings = settings;
                                        this.reload_tools();
                                        this.reload_ports();
                                        this.set_status("Repository override cleared", true, cx);
                                    }
                                    Err(error) => {
                                        this.show_info("Could not save", error.to_string());
                                        cx.notify();
                                    }
                                }
                            }
                        })),
                ),
        );

    install = install.child(div().mt(px(8.0)).child(line(
        if let Some(entry) = tools.logs.last() {
            format!("Latest log: {entry}")
        } else {
            "No port logs yet.".to_owned()
        },
        p,
    )));

    body = body
        .child(presets)
        .child(saves)
        .child(install)
        .child(repo_card);

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(p.window))
        .text_color(rgb(p.text))
        .child(header)
        .child(body)
        .into_any_element()
}
