//! Per-port tools view (the WPF `PortToolsWindow`), restyled to match the app's visual language:
//! launch presets, saves, shader warm-up, file checks, repository override, logs and console.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb, svg};

use super::actions::{DialogAction, DialogState, PrimaryAction};
use super::app::LauncherApp;
use super::palette::Palette;
use super::palette_extra::extra;
use super::widgets::{self, Glow};

struct ToolsData {
    port_id: String,
    port_name: String,
    exe: String,
    installed_ref: String,
    installed: bool,
    running: bool,
    shaders_prepared: bool,
    repo_override: String,
    save_dir: std::path::PathBuf,
    logs: Vec<String>,
    update_available: bool,
    latest: String,
    prefs: vl_services::store::PortPrefs,
}

fn icon_tile(icon: &'static str, color: u32) -> Div {
    div()
        .flex_none()
        .size(px(32.0))
        .rounded(px(9.0))
        .bg(widgets::with_alpha(color, 0x24))
        .border_1()
        .border_color(widgets::with_alpha(color, 0x55))
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(icon).size(px(16.0)).text_color(rgb(color)))
}

fn card(p: &Palette, width: Option<f32>) -> Div {
    let mut c = widgets::panel_card(p, 14.0)
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(p.play_card));
    if let Some(width) = width {
        c = c.w(px(width)).flex_none();
    } else {
        c = c.w_full();
    }
    c
}

fn card_accent(p: &Palette) -> Div {
    div()
        .w_full()
        .h(px(3.0))
        .child(widgets::gradient_strip_rounded(
            extra(p.id).session_accent,
            90.0,
            0.0,
            false,
            p,
        ))
}

fn card_header(
    icon: &'static str,
    color: u32,
    title: &'static str,
    subtitle: &'static str,
    trailing: Option<AnyElement>,
    p: &Palette,
) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .px(px(18.0))
        .pt(px(16.0))
        .pb(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(11.0))
                .child(icon_tile(icon, color))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(title),
                        )
                        .child(
                            div()
                                .mt(px(2.0))
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(rgb(p.muted))
                                .child(subtitle),
                        ),
                ),
        );
    if let Some(trailing) = trailing {
        row = row.child(trailing);
    }
    row
}

fn card_body(p: &Palette) -> Div {
    div()
        .px(px(18.0))
        .pb(px(18.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().w_full().h(px(1.0)).bg(rgb(p.line)).opacity(0.55))
}

fn hint(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .text_size(px(11.0))
        .line_height(px(16.0))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn path_box(text: impl Into<SharedString>, mono: bool, p: &Palette) -> Div {
    let mut b = div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(11.0))
        .text_color(rgb(p.muted))
        .truncate()
        .child(text.into());
    if mono {
        b = b.font_family(super::fonts::mono());
    }
    b
}

fn info_row(label: &'static str, value: String, mono: bool, p: &Palette) -> Div {
    let mut val = div()
        .flex_1()
        .min_w(px(0.0))
        .truncate()
        .text_size(px(11.5))
        .text_color(rgb(p.text))
        .child(value);
    if mono {
        val = val.font_family(super::fonts::mono()).text_size(px(11.0));
    }
    div()
        .flex()
        .items_start()
        .gap(px(8.0))
        .child(
            div()
                .w(px(92.0))
                .flex_none()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(val)
}

fn summary_cell(value: String, label: &'static str, color: u32, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .font_family(super::fonts::mono())
                .text_size(px(17.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .truncate()
                .child(value),
        )
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
}

fn small_icon_button(
    id: SharedString,
    icon: &'static str,
    label: &'static str,
    danger: bool,
    p: &Palette,
) -> gpui::Stateful<Div> {
    let color = if danger { p.danger } else { p.muted };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(28.0))
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(gpui::rgba(0x00000000))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .hover(move |style| {
            style
                .border_color(rgb(if danger { p.danger } else { p.accent }))
                .opacity(0.88)
        })
        .active(|style| style.opacity(0.7))
        .child(svg().path(icon).size(px(12.5)).text_color(rgb(color)))
}

fn action_button(
    id: &'static str,
    icon: &'static str,
    label: impl Into<SharedString>,
    secondary: bool,
    p: &Palette,
) -> gpui::Stateful<Div> {
    let label: SharedString = label.into();
    let button = if secondary {
        widgets::secondary_icon_button_sized(id, icon, label, p, 12.0, 11.0, 7.0)
    } else {
        widgets::ghost_icon_button_sized(id, icon, label, p, 12.0, 10.0, 6.0)
    };
    button.min_h(px(32.0))
}

fn load_tools_data(app: &LauncherApp) -> Option<ToolsData> {
    let tools = app.tools.as_ref()?;
    let port_id = tools.port_id.clone();
    let root = &app.snapshot.local_root;
    let settings = &app.snapshot.settings;
    let state = vl_services::store::load_state(root, settings, &port_id);
    let phase = state
        .get("phase")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let installed = matches!(
        phase.to_ascii_lowercase().as_str(),
        "ready" | "running" | "stopped" | "installed"
    );
    let exe = state
        .get("exe")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_owned();
    Some(ToolsData {
        port_id,
        port_name: tools.port_name.clone(),
        exe,
        installed_ref: tools.installed_ref.clone(),
        installed,
        running: tools.running,
        shaders_prepared: tools.shaders_prepared,
        repo_override: tools.repo_override.clone(),
        save_dir: vl_services::saves_ops::save_dir(
            root,
            settings,
            &app.snapshot.catalog,
            &tools.port_id,
        ),
        logs: tools.logs.clone(),
        update_available: tools.update_available,
        latest: tools.latest.clone(),
        prefs: tools.prefs.clone(),
    })
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(data) = load_tools_data(app) else {
        return div().into_any_element();
    };
    let port_id = data.port_id.clone();
    let accent = extra(p.id).session_accent;
    let env_text = data
        .prefs
        .env
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("\n");
    let env_count = data.prefs.env.len();
    let shader_exe = data.prefs.shader_exe.clone();
    let shader_args = data.prefs.shader_args.clone();
    let output_root =
        vl_services::store::output_root(&app.snapshot.local_root, &app.snapshot.settings);
    let logs_dir =
        vl_services::store::logs_dir(&app.snapshot.local_root, &app.snapshot.settings, &port_id);
    let latest_log = data.logs.last().cloned().unwrap_or_default();

    let state_label = if data.running {
        "Running".to_owned()
    } else if data.installed {
        "Ready".to_owned()
    } else {
        "Not installed".to_owned()
    };

    // ---- header ----
    let header = div()
        .flex()
        .items_end()
        .justify_between()
        .gap(px(16.0))
        .px(px(28.0))
        .pt(px(20.0))
        .pb(px(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            svg()
                                .path("icons/wrench.svg")
                                .size(px(13.0))
                                .text_color(rgb(p.accent)),
                        )
                        .child(widgets::eyebrow("PORT TOOLS", p)),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(28.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .truncate()
                        .child(data.port_name.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.5))
                        .text_color(rgb(p.muted))
                        .child("Presets, saves, shader warm-up and file checks for this port."),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .child(widgets::status_chip(
                    if data.installed {
                        if data.installed_ref.trim().is_empty() {
                            "Installed".to_owned()
                        } else {
                            format!("Installed · {}", data.installed_ref.trim())
                        }
                    } else {
                        "Not installed".to_owned()
                    },
                    if data.installed {
                        widgets::Tone::Success
                    } else {
                        widgets::Tone::Neutral
                    },
                    p,
                ))
                .child(widgets::status_chip(
                    if data.shaders_prepared {
                        "Shaders ready"
                    } else {
                        "Shaders not prepared"
                    },
                    if data.shaders_prepared {
                        widgets::Tone::Success
                    } else {
                        widgets::Tone::Warning
                    },
                    p,
                )),
        );

    // ---- summary strip ----
    let strip_inner = div()
        .relative()
        .w_full()
        .rounded(px(13.0))
        .bg(rgb(p.panel))
        .py(px(12.0))
        .pr(px(16.0))
        .flex()
        .items_center()
        .child(summary_cell(
            state_label.clone(),
            "STATE",
            if data.installed { p.success } else { p.muted },
            p,
        ))
        .child(summary_cell(
            if data.installed_ref.trim().is_empty() {
                "–".to_owned()
            } else {
                data.installed_ref.trim().to_owned()
            },
            "BUILD",
            p.text,
            p,
        ))
        .child(summary_cell(
            if data.shaders_prepared {
                "Prepared".to_owned()
            } else {
                "Pending".to_owned()
            },
            "SHADERS",
            if data.shaders_prepared {
                p.success
            } else {
                p.warn
            },
            p,
        ))
        .child(summary_cell(
            if data.update_available {
                data.latest.clone()
            } else if data.latest.trim().is_empty() {
                "Not checked".to_owned()
            } else {
                "Up to date".to_owned()
            },
            "UPDATES",
            if data.update_available {
                p.accent
            } else {
                p.muted
            },
            p,
        ));
    let strip = widgets::gradient_frame(accent, 14.0, 1.0, p)
        .w_full()
        .child(strip_inner);

    // ---- column 1: launch & presets ----
    let mut presets_body = card_body(p);
    if data.prefs.presets.is_empty() {
        presets_body = presets_body.child(widgets::empty_note(
            "icons/play.svg",
            "No presets yet. Set extra arguments or environment variables, then save them as a reusable preset.",
            p,
        ));
    } else {
        for (index, preset) in data.prefs.presets.iter().enumerate() {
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
            let env_count_preset = preset
                .get("env")
                .and_then(|value| value.as_object())
                .map(|map| map.len())
                .unwrap_or(0);
            let active = name.eq_ignore_ascii_case(&data.prefs.active_preset);
            let mut row = div()
                .relative()
                .w_full()
                .rounded(px(10.0))
                .bg(rgb(p.panel))
                .border_1()
                .border_color(if active {
                    widgets::with_alpha(p.accent, 0x88)
                } else {
                    rgb(p.line)
                })
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0));
            if active {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(8.0))
                        .bottom(px(8.0))
                        .w(px(3.0))
                        .rounded(px(1.5))
                        .overflow_hidden()
                        .child(widgets::gradient_strip_rounded(
                            extra(p.id).rail,
                            180.0,
                            1.5,
                            true,
                            p,
                        )),
                );
            }
            let mut meta_row = div().mt(px(2.0)).flex().items_center().gap(px(6.0));
            if !args.trim().is_empty() {
                meta_row = meta_row.child(
                    div()
                        .font_family(super::fonts::mono())
                        .text_size(px(10.5))
                        .text_color(rgb(p.muted))
                        .truncate()
                        .child(args.clone()),
                );
            }
            if env_count_preset > 0 {
                meta_row =
                    meta_row.child(widgets::chip(format!("{env_count_preset} env"), p.muted, p));
            }
            if args.trim().is_empty() && env_count_preset == 0 {
                meta_row = meta_row.child(hint("Recipe defaults", p));
            }
            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(active, |this| {
                            this.child(div().size(px(6.0)).rounded(px(99.0)).bg(rgb(p.success)))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.text))
                                        .child(name.clone()),
                                )
                                .child(meta_row),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("tools-preset-use-{index}")))
                                .role(Role::Button)
                                .aria_label(if active {
                                    "Deactivate preset"
                                } else {
                                    "Use preset"
                                })
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .min_h(px(28.0))
                                .px(px(if active { 9.0 } else { 10.0 }))
                                .py(px(3.0))
                                .rounded(px(if active { 99.0 } else { 8.0 }))
                                .bg(if active {
                                    widgets::with_alpha(p.success, 0x24)
                                } else {
                                    rgb(p.panel2)
                                })
                                .border_1()
                                .border_color(if active {
                                    widgets::with_alpha(p.success, 0x66)
                                } else {
                                    rgb(p.line)
                                })
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if active { p.success } else { p.text }))
                                .hover(|style| style.border_color(rgb(p.accent)).opacity(0.86))
                                .child(if active { "Active" } else { "Use" })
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
                            small_icon_button(
                                SharedString::from(format!("tools-preset-delete-{index}")),
                                "icons/trash.svg",
                                "Delete preset",
                                true,
                                p,
                            )
                            .on_click(cx.listener({
                                let name = name.clone();
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    let root = this.snapshot.local_root.clone();
                                    let settings = this.snapshot.settings.clone();
                                    let mut prefs =
                                        vl_services::store::load_prefs(&root, &settings, &port_id);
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
                                    this.set_status("Preset deleted", true, cx);
                                }
                            })),
                        ),
                );
        }
    }
    let presets_actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            action_button(
                "tools-save-preset",
                "icons/plus.svg",
                "Save current as preset…",
                true,
                p,
            )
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
                            DialogAction::SavePreset {
                                port_id: port_id.clone(),
                            },
                        ),
                        window,
                        cx,
                    );
                }
            })),
        )
        .child(
            action_button("tools-edit-args", "icons/monitor.svg", "Launch arguments…", false, p)
                .on_click(cx.listener({
                    let port_id = port_id.clone();
                    let args = data.prefs.args.clone();
                    move |this, _, window, cx| {
                        this.open_dialog(
                            DialogState::prompt(
                                "Extra launch arguments",
                                "Added after the recipe's own arguments when no preset overrides them.",
                                &["Arguments"],
                                &[&args],
                                "Save",
                                DialogAction::LaunchArgs {
                                    port_id: port_id.clone(),
                                },
                            ),
                            window,
                            cx,
                        );
                    }
                })),
        )
        .child(
            action_button(
                "tools-edit-env",
                "icons/ports.svg",
                &if env_count == 0 {
                    "Environment…".to_owned()
                } else {
                    format!("Environment ({env_count})…")
                },
                false,
                p,
            )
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
                        DialogAction::EnvVars {
                            port_id: port_id.clone(),
                        },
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
            action_button(
                "tools-edit-shader",
                "icons/refresh.svg",
                "Shader command…",
                false,
                p,
            )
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
                            DialogAction::ShaderCommand {
                                port_id: port_id.clone(),
                            },
                        ),
                        window,
                        cx,
                    );
                }
            })),
        );

    let launch_card = card(p, None)
        .child(card_accent(p))
        .child(card_header(
            "icons/play.svg",
            p.accent,
            "Launch & presets",
            "Extra arguments, environment variables and reusable presets.",
            None,
            p,
        ))
        .child(presets_body.child(presets_actions));

    // ---- column 1: saves ----
    let saves_card = card(p, None)
        .child(card_accent(p))
        .child(card_header(
            "icons/save.svg",
            extra(p.id).chart2,
            "Saves",
            "Importing backs up the current saves first. Drag a save zip onto the window to import it.",
            None,
            p,
        ))
        .child(
            card_body(p)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(svg().path("icons/folder.svg").size(px(13.0)).text_color(rgb(p.accent)))
                        .child(path_box(data.save_dir.display().to_string(), true, p)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            action_button(
                                "tools-export-saves",
                                "icons/package.svg",
                                "Export zip",
                                true,
                                p,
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
                            action_button("tools-import-saves-zip", "icons/package.svg", "Import zip", true, p)
                                .on_click(cx.listener({
                                    let port_id = port_id.clone();
                                    move |this, _, _, cx| {
                                        let Some(source) = this
                                            .pick_file("Import saves zip", &[("Save zip", &["zip"])])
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
                                                    &root, &settings, &catalog, &id, &source,
                                                    reporter,
                                                )
                                            },
                                        );
                                    }
                                })),
                        )
                        .child(
                            action_button(
                                "tools-import-saves-folder",
                                "icons/folder.svg",
                                "Import folder",
                                false,
                                p,
                            )
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    let Some(source) = this.pick_folder("Import saves folder", None)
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
                                                &root, &settings, &catalog, &id, &source,
                                                reporter,
                                            )
                                        },
                                    );
                                }
                            })),
                        )
                        .child(
                            action_button("tools-open-saves", "icons/folder.svg", "Open folder", false, p)
                                .on_click(cx.listener({
                                    let save_dir = data.save_dir.clone();
                                    move |this, _, _, cx| {
                                        let _ = std::fs::create_dir_all(&save_dir);
                                        match vl_platform::open_path(&save_dir) {
                                            Ok(()) => this.set_status(
                                                format!("Opened {}", save_dir.display()),
                                                true,
                                                cx,
                                            ),
                                            Err(error) => {
                                                this.show_info(
                                                    "Could not open the save folder",
                                                    error,
                                                );
                                                cx.notify();
                                            }
                                        }
                                    }
                                })),
                        ),
                ),
        );

    // ---- column 1: logs & output ----
    let latest_chip = if latest_log.trim().is_empty() {
        widgets::status_chip("No logs yet", widgets::Tone::Neutral, p)
    } else {
        widgets::status_chip("Logs available", widgets::Tone::Info, p)
    };
    let logs_card = card(p, None)
        .child(card_accent(p))
        .child(card_header(
            "icons/folder.svg",
            p.warn,
            "Logs & output",
            "One log file per launch; run reports and save exports live in your output folder.",
            Some(latest_chip.into_any_element()),
            p,
        ))
        .child(
            card_body(p)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(p.muted))
                                .child("Port logs"),
                        )
                        .child(path_box(logs_dir.display().to_string(), true, p)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(p.muted))
                                .child("Output"),
                        )
                        .child(path_box(output_root.display().to_string(), true, p)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            action_button(
                                "tools-open-logs",
                                "icons/folder.svg",
                                "Open log folder",
                                true,
                                p,
                            )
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
                            action_button(
                                "tools-open-latest-log",
                                "icons/package.svg",
                                "Latest log",
                                false,
                                p,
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
                            action_button(
                                "tools-open-reports",
                                "icons/ports.svg",
                                "Reports folder",
                                false,
                                p,
                            )
                            .on_click(cx.listener({
                                let dir = vl_services::store::reports_dir(
                                    &app.snapshot.local_root,
                                    &app.snapshot.settings,
                                );
                                move |this, _, _, cx| {
                                    let _ = std::fs::create_dir_all(&dir);
                                    match vl_platform::open_path(&dir) {
                                        Ok(()) => this.set_status(
                                            format!("Opened {}", dir.display()),
                                            true,
                                            cx,
                                        ),
                                        Err(error) => {
                                            this.show_info(
                                                "Could not open the reports folder",
                                                error,
                                            );
                                            cx.notify();
                                        }
                                    }
                                }
                            })),
                        )
                        .child(
                            action_button(
                                "tools-open-exports",
                                "icons/package.svg",
                                "Exports folder",
                                false,
                                p,
                            )
                            .on_click(cx.listener({
                                let dir = output_root.join("saves");
                                move |this, _, _, cx| {
                                    let _ = std::fs::create_dir_all(&dir);
                                    match vl_platform::open_path(&dir) {
                                        Ok(()) => this.set_status(
                                            format!("Opened {}", dir.display()),
                                            true,
                                            cx,
                                        ),
                                        Err(error) => {
                                            this.show_info(
                                                "Could not open the exports folder",
                                                error,
                                            );
                                            cx.notify();
                                        }
                                    }
                                }
                            })),
                        ),
                ),
        );

    // ---- column 2: install & diagnostics ----
    let exe_name = std::path::Path::new(&data.exe)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "not resolved".to_owned());
    let update_text = if data.update_available {
        format!("Update available: {}", data.latest)
    } else if data.latest.trim().is_empty() {
        "Not checked yet. Press Check update.".to_owned()
    } else {
        format!("Up to date · latest {}", data.latest)
    };
    let shader_text = if data.shaders_prepared {
        "Shaders are prepared for the installed build."
    } else {
        "Shaders are not prepared for the installed build yet. Prepare shaders warms them in one go."
    };
    let install_card = card(p, Some(382.0))
        .child(card_accent(p))
        .child(card_header(
            "icons/wrench.svg",
            extra(p.id).chart3,
            "Install & diagnostics",
            "Run tools, repair links, warm shaders and control the running port.",
            None,
            p,
        ))
        .child(
            card_body(p)
                .child(
                    div()
                        .rounded(px(10.0))
                        .bg(rgb(p.panel))
                        .border_1()
                        .border_color(rgb(p.line))
                        .px(px(12.0))
                        .py(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(info_row(
                            "Installed",
                            if data.installed {
                                if data.installed_ref.trim().is_empty() {
                                    "installed".to_owned()
                                } else {
                                    data.installed_ref.trim().to_owned()
                                }
                            } else {
                                "not installed".to_owned()
                            },
                            true,
                            p,
                        ))
                        .child(info_row("Program", exe_name, true, p))
                        .child(info_row("Updates", update_text, false, p))
                        .child(info_row(
                            "Shaders",
                            if data.shaders_prepared {
                                "prepared".to_owned()
                            } else {
                                "not prepared".to_owned()
                            },
                            false,
                            p,
                        )),
                )
                .child(hint(shader_text, p))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            action_button(
                                "tools-shaders",
                                "icons/refresh.svg",
                                "Prepare shaders",
                                true,
                                p,
                            )
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    let root = this.snapshot.local_root.clone();
                                    let settings = this.snapshot.settings.clone();
                                    let catalog = this.snapshot.catalog.clone();
                                    let id = port_id.clone();
                                    let Some(recipe) =
                                        vl_services::store::recipe_for_id(&catalog, &id)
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
                            action_button(
                                "tools-repair",
                                "icons/wrench.svg",
                                "Repair install",
                                false,
                                p,
                            )
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    let root = this.snapshot.local_root.clone();
                                    let settings = this.snapshot.settings.clone();
                                    let catalog = this.snapshot.catalog.clone();
                                    let id = port_id.clone();
                                    let Some(recipe) =
                                        vl_services::store::recipe_for_id(&catalog, &id)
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
                            action_button(
                                "tools-check",
                                "icons/refresh.svg",
                                "Check update",
                                false,
                                p,
                            )
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    this.check_port_update_action(&port_id, cx);
                                }
                            })),
                        )
                        .child(
                            action_button(
                                "tools-shortcut",
                                "icons/monitor.svg",
                                "Desktop shortcut",
                                false,
                                p,
                            )
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    this.open_desktop_shortcut(&port_id, cx);
                                }
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            action_button(
                                "tools-console",
                                "icons/monitor.svg",
                                if vl_services::console::active() {
                                    "Open console"
                                } else {
                                    "Console"
                                },
                                true,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.snapshot.settings.boolean("showConsole", true) {
                                    this.show_info(
                                        "Console is disabled",
                                        "Turn on Enable the console window in Settings → General to use it.",
                                    );
                                    cx.notify();
                                } else if vl_services::console::snapshot().is_some() {
                                    this.open_console(cx);
                                } else {
                                    this.show_info(
                                        "No console session",
                                        "Launch a port first; its console opens automatically when Enable the console window is on.",
                                    );
                                    cx.notify();
                                }
                            })),
                        )
                        .child(
                            action_button("tools-pause", "icons/play.svg", "Pause", false, p)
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
                                                this.show_info(
                                                    "Port is not running",
                                                    "Launch the port first.",
                                                );
                                                cx.notify();
                                            }
                                        }
                                    }
                                })),
                        )
                        .child(
                            action_button("tools-resume", "icons/play.svg", "Resume", false, p)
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
                                                    this.show_info(
                                                        "Could not resume the port",
                                                        error,
                                                    );
                                                    cx.notify();
                                                }
                                            },
                                            None => {
                                                this.show_info(
                                                    "Port is not running",
                                                    "Launch the port first.",
                                                );
                                                cx.notify();
                                            }
                                        }
                                    }
                                })),
                        )
                        .child(
                            if data.running {
                                widgets::danger_icon_button(
                                    "tools-stop",
                                    "icons/trash.svg",
                                    "Stop port",
                                    p,
                                )
                            } else {
                                action_button("tools-stop", "icons/trash.svg", "Stop port", false, p)
                            }
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                move |this, _, _, cx| {
                                    this.stop_port(&port_id, cx);
                                }
                            })),
                        ),
                ),
        );

    // ---- column 2: repository ----
    let repo_override_active = !data.repo_override.trim().is_empty();
    let repo_display = if repo_override_active {
        data.repo_override.clone()
    } else {
        "Using the shipped repository link".to_owned()
    };
    let repo_card = card(p, Some(382.0))
        .child(card_accent(p))
        .child(card_header(
            "icons/github.svg",
            p.accent,
            "Repository",
            "Point this port at another copy of its project when the listed repository is gone.",
            Some(
                widgets::status_chip(
                    if repo_override_active {
                        "Custom link"
                    } else {
                        "Shipped link"
                    },
                    if repo_override_active {
                        widgets::Tone::Info
                    } else {
                        widgets::Tone::Neutral
                    },
                    p,
                )
                .into_any_element(),
            ),
            p,
        ))
        .child(
            card_body(p)
                .child(path_box(repo_display, true, p))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            action_button(
                                "tools-repo-change",
                                "icons/github.svg",
                                "Change repository link",
                                true,
                                p,
                            )
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                let current = data.repo_override.clone();
                                move |this, _, window, cx| {
                                    this.open_dialog(
                                        DialogState::prompt(
                                            "Repository link",
                                            "An owner/name pair or a full URL that replaces the shipped repository. Leave empty to use the shipped link.",
                                            &["Repository"],
                                            &[&current],
                                            "Save",
                                            DialogAction::RepoOverride {
                                                port_id: port_id.clone(),
                                            },
                                        ),
                                        window,
                                        cx,
                                    );
                                }
                            })),
                        )
                        .when(repo_override_active, |this| {
                            this.child(
                                action_button(
                                    "tools-repo-clear",
                                    "icons/trash.svg",
                                    "Clear override",
                                    false,
                                    p,
                                )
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
                                        settings
                                            .set("repoOverrides", serde_json::Value::Object(map));
                                        match vl_services::store::save_settings(
                                            &this.snapshot.local_root,
                                            &settings,
                                        ) {
                                            Ok(()) => {
                                                this.snapshot.settings = settings;
                                                this.reload_tools();
                                                this.reload_ports();
                                                this.set_status(
                                                    "Repository override cleared",
                                                    true,
                                                    cx,
                                                );
                                            }
                                            Err(error) => {
                                                this.show_info("Could not save", error.to_string());
                                                cx.notify();
                                            }
                                        }
                                    }
                                })),
                            )
                        }),
                )
                .child(hint(
                    "Use another copy of this project when the listed repository is gone. An owner/name pair or a full URL both work; the shipped link can be restored.",
                    p,
                )),
        );

    // ---- layout ----
    let left_col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(launch_card)
        .child(saves_card)
        .child(logs_card);
    let right_col = div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(install_card)
        .child(repo_card);

    let scroll_content = div()
        .w_full()
        .flex()
        .justify_center()
        .px(px(28.0))
        .pt(px(16.0))
        .pb(px(24.0))
        .child(
            div()
                .w_full()
                .max_w(px(1180.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(strip)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(16.0))
                        .child(left_col)
                        .child(right_col),
                ),
        );

    let body = div()
        .id("tools-scroll")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .child(scroll_content);

    // ---- footer ----
    let status_text = app
        .status_message
        .as_ref()
        .map(|message| message.text.clone())
        .unwrap_or_else(|| "Changes apply to this port only.".to_owned());
    let status_color = app
        .status_message
        .as_ref()
        .map(|message| if message.ok { p.muted } else { p.danger })
        .unwrap_or(p.muted);
    let footer = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .px(px(28.0))
        .py(px(10.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(11.5))
                .text_color(rgb(status_color))
                .child(status_text),
        )
        .child(app.primary_button_ext(
            "tools-done",
            "Done",
            Some("icons/check.svg"),
            p,
            13.0,
            20.0,
            7.0,
            Some(108.0),
            PrimaryAction::CloseTools,
            cx,
        ));

    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.window))
        .child(widgets::glow(p, Glow::SessionsViolet))
        .child(widgets::glow(p, Glow::SessionsPink))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .child(header)
                .child(body)
                .child(footer),
        )
        .into_any_element()
}
