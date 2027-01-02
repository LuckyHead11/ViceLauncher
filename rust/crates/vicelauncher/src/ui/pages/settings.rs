use super::super::pad::PadFocusExt;
use crate::ui::language::ParentElement;
use gpui::prelude::*;

use gpui::{
    AnimationExt as _, AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, Window,
    div, px, rgb, svg,
};
use serde_json::{Value, json};

use super::super::actions::{DialogAction, DialogState, SearchTarget};
use super::super::app::LauncherApp;
use super::super::art;
use super::super::dropdown;
use super::super::palette::{Palette, THEME_OPTIONS, palette};
use super::super::quick_find::{find_settings, icon_tile};
use super::super::state::SettingsPage;
use super::super::widgets::{self, Tone};
use vl_core::theme::normalize_theme;

/// Where GitHub hands out personal access tokens, for the button next to the token field.
const GITHUB_TOKEN_PAGE: &str = "https://github.com/settings/tokens";

fn clickable(
    id: &'static str,
    child: impl gpui::IntoElement,
    cx: &mut Context<LauncherApp>,
    f: impl Fn(&mut LauncherApp, &mut Window, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .cursor_pointer()
        .hover(|style| style.opacity(0.88))
        .child(child)
        .on_click(cx.listener(move |this, _, window, cx| {
            f(this, window, cx);
            cx.notify();
        }))
        .pad_focus()
}

fn help(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .text_size(px(11.0))
        .line_height(px(16.0))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn card(p: &Palette) -> Div {
    widgets::panel_card(p, 16.0).p(px(16.0)).flex().flex_col()
}

fn card_title(title: &'static str, p: &Palette) -> Div {
    div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .child(title)
}

fn toggle_row(
    key: &'static str,
    label: impl Into<SharedString>,
    desc: &'static str,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let mut text_col = div().flex_1().min_w(px(0.0)).flex().flex_col().child(
        div()
            .text_size(px(13.0))
            .text_color(rgb(p.text))
            .child(label.into()),
    );
    if !desc.is_empty() {
        text_col = text_col.child(
            div()
                .mt(px(4.0))
                .max_w(px(560.0))
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(rgb(p.muted))
                .child(desc),
        );
    }
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .px(px(12.0))
        .mx(px(-12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .child(text_col)
        .child(widgets::switch(
            SharedString::from(format!("setting-{key}")),
            on,
            p,
        ))
        .id(SharedString::from(format!("toggle-{key}")))
        .role(Role::Button)
        .aria_label(match key {
            "minimiseOnLaunch" => "Minimise the launcher when a port starts",
            "ownsUltimateEdition" => "Ultimate Edition",
            "ownsViceCityPack" => "Vintage Vice City Pack",
            "homeReturns" => "Hold HOME for 5 seconds to leave the game for the launcher",
            "showConsole" => "Enable the console window",
            "useMirrors" => "Use a copy when GitHub no longer has a port",
            "notifyNewPorts" => "Tell me about new ports",
            vl_services::ports::REMOVED_PORTS => "List every port PortWatch took down",
            "keepInTray" => "Keep running in the tray when I close the window",
            "shareData" => "Share anonymous counts and reviews with the Vice Board",
            vl_services::mod_votes::SETTING => "Ask whether my mods worked",
            "reduceMotion" => "Reduce motion",
            "highContrast" => "High contrast",
            "colorBlindStatus" => "Colour-blind friendly status colours",
            "boldText" => "Bold text",
            "reduceEffects" => "Reduce background effects",
            "christmasDecorations" => "Christmas decorations",
            "checkOnStart" => "Check when the launcher starts",
            "virusCheck" => "Check every download for viruses",
            "autoUpdatePorts" => "Update installed ports automatically",
            "autoUpdateApp" => "Install ViceLauncher updates automatically",
            "autoSaveBackups" => "Back up saves automatically",
            "autoSaveBefore" => "Before each Play",
            "autoSaveAfter" => "After each session",
            "sessionReports" => "Keep a report of every play session",
            vl_services::frames::SETTING => "Measure the frame rate of every port",
            "sessionSystem" => "Sample CPU, RAM and VRAM during a session",
            "sessionScreenshots" => "Take screenshots while a port runs",
            "proxyEnabled" => "Use a proxy for the launcher's HTTP and HTTPS traffic",
            "mcpEnabled" => {
                "Allow Claude / OpenCode to control ViceLauncher over a local MCP server"
            }
            "controllerUiNavigation" => "Let the controller control the launcher",
            other => other,
        })
        .cursor_pointer()
        .hover(|style| style.bg(rgb(p.panel2)))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.toggle_setting(key, cx);
        }))
        .pad_focus()
}

fn path_box(path: String, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(6.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(rgb(p.line))
        .font_family(super::super::fonts::mono())
        .text_size(px(11.0))
        .text_color(rgb(p.muted))
        .truncate()
        .child(path)
}

/// The last four characters of a saved token, so it can be recognised without showing it.
fn masked_token(token: &str) -> String {
    let count = token.chars().count();
    let tail: String = token.chars().skip(count.saturating_sub(4)).collect();
    format!("\u{2022}\u{2022}\u{2022}\u{2022}{tail}")
}

fn folder_row(
    label: &'static str,
    path: String,
    note: &'static str,
    actions: Option<AnyElement>,
    p: &Palette,
) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(path_box(path, p));
    if let Some(actions) = actions {
        row = row.child(actions);
    }
    div()
        .flex()
        .flex_col()
        .mb(px(12.0))
        .child(
            div()
                .mb(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(row)
        .child(div().mt(px(4.0)).child(help(note, p)))
}

fn dependency_report() -> String {
    // Asking a Mac for Git or Rust opens Apple's offer to install its developer tools.
    if vl_services::mac::ON_MAC {
        return vl_services::deps::check()
            .iter()
            .map(|item| {
                format!(
                    "{} {}: {}",
                    if item.ok { "✓" } else { "✗" },
                    item.name,
                    item.detail
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut lines = Vec::new();
    for (name, program, args) in [
        ("Git", "git", ["--version"].as_slice()),
        ("Rust", "rustc", ["--version"].as_slice()),
        ("Cargo", "cargo", ["--version"].as_slice()),
    ] {
        let output = vl_platform::command(program).args(args).output();
        match output {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                lines.push(format!("✓ {name}: {text}"));
            }
            _ => lines.push(format!("✗ {name}: not found on PATH")),
        }
    }
    if cfg!(target_os = "windows") {
        lines
            .push("Visual C++ runtime: checked automatically when an install needs it.".to_owned());
        lines.push(
            "\nGit is installed from git-scm.com/download/win; Rust from rustup.rs; the Microsoft Visual C++ runtime from aka.ms/vs/17/release/vc_redist.x64.exe.\nUse Install above for a one-click setup."
                .to_owned(),
        );
    }
    lines.join("\n")
}

fn hw_row(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .flex()
        .items_start()
        .py(px(2.0))
        .child(
            div()
                .w(px(108.0))
                .flex_none()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(value),
        )
}

pub(crate) fn theme_card(
    id: &'static str,
    name: &'static str,
    selected: bool,
    system_dark: bool,
    width: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> impl IntoElement {
    let preview = palette(id, system_dark);
    let pref = id.to_owned();
    let mut card = div()
        .id(SharedString::from(format!("theme-{id}")))
        .role(Role::Button)
        .aria_label(name)
        .cursor_pointer()
        .relative()
        .w(px(width))
        .flex()
        .flex_col()
        .rounded(px(10.0))
        .overflow_hidden()
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(if selected { rgb(p.accent) } else { rgb(p.line) })
        .hover(|style| style.border_color(rgb(p.muted)))
        .active(|style| style.opacity(0.85))
        .child(
            div()
                .w_full()
                .h(px(62.0))
                .rounded_t(px(9.0))
                .bg(rgb(preview.window))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(div().size(px(8.0)).rounded(px(2.0)).bg(rgb(preview.accent)))
                        .child(
                            div()
                                .w(px(26.0))
                                .h(px(4.0))
                                .rounded(px(2.0))
                                .bg(rgb(preview.text))
                                .opacity(0.75),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(4.0))
                                .rounded(px(2.0))
                                .bg(rgb(preview.panel)),
                        )
                        .child(
                            div()
                                .w(px(14.0))
                                .h(px(4.0))
                                .rounded(px(2.0))
                                .bg(rgb(preview.muted))
                                .opacity(0.7),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .gap(px(4.0))
                        .child(
                            div()
                                .w(px(34.0))
                                .h_full()
                                .rounded(px(6.0))
                                .bg(rgb(preview.panel))
                                .border_1()
                                .border_color(rgb(preview.line)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(14.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(preview.panel2))
                                        .border_1()
                                        .border_color(rgb(preview.line)),
                                )
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .h(px(4.0))
                                        .rounded(px(2.0))
                                        .bg(rgb(preview.accent)),
                                )
                                .child(
                                    div()
                                        .w(px(22.0))
                                        .h(px(4.0))
                                        .rounded(px(2.0))
                                        .bg(rgb(preview.line)),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(12.0))
                .py(px(8.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(name),
                ),
        );
    if selected {
        card = card.child(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .size(px(16.0))
                .rounded(px(99.0))
                .bg(rgb(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path("icons/check.svg")
                        .size(px(10.0))
                        .text_color(rgb(p.accent_text)),
                ),
        );
    }
    card.on_click(cx.listener(move |this, _, _, cx| {
        let theme = normalize_theme(&pref);
        this.set_setting("theme", Value::String(theme.to_owned()), cx);
        cx.notify();
    }))
    .pad_focus_ring(10.0)
}

fn page_general(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let local_root = &app.snapshot.local_root;
    let game = settings.game_folder().unwrap_or("not set").to_owned();
    let ports = app.ports.workspace.display().to_string();
    let output = settings
        .string("outputFolder")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| local_root.join("output").display().to_string());
    let cache = settings
        .string("cacheFolder")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("Port default")
        .to_owned();
    let start_ports = settings
        .string("startTab")
        .is_some_and(|tab| tab.eq_ignore_ascii_case("ports"));
    let share = settings.raw("shareData").and_then(|value| value.as_bool()) == Some(true);

    let own_folders = settings
        .raw("portFolders")
        .and_then(Value::as_object)
        .map_or(0, |all| all.len());

    let folders = card(p)
        .child(card_title("Folders", p))
        .child(div().h(px(10.0)))
        .child(folder_row(
            "GAME FOLDER",
            game,
            "GTA VI's folder is only ever read; the launcher never changes game files.",
            Some(
                div()
                    .child(
                        widgets::secondary_button_sized(
                            "set-game-folder",
                            "Change",
                            p,
                            11.5,
                            12.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let start = this.snapshot.settings.game_folder().map(str::to_owned);
                            this.pick_folder_then(
                                "Choose the GTA VI game folder",
                                start,
                                cx,
                                move |this, folder, cx| {
                            if !folder.is_dir() {
                                this.show_info("Pick the game folder", "That folder does not exist.");
                                cx.notify();
                                return;
                            }
                            if is_drive_root(&folder) {
                                this.show_info(
                                    "Pick the game folder",
                                    "The folder has to hold the game files, not be the drive itself.",
                                );
                                cx.notify();
                                return;
                            }
                            // One folder too high is easy to pick, and some ports then miss files.
                            let folder_text = vl_services::install::game_content_dir(&folder)
                                .to_string_lossy()
                                .trim_end_matches(['\\', '/'])
                                .to_owned();
                            let root = this.snapshot.local_root.clone();
                            let old_settings = this.snapshot.settings.clone();
                            let _ = vl_services::store::set_setting(
                                &root,
                                "gameFolder",
                                Value::String(folder_text.clone()),
                            );
                            let _ = vl_services::store::set_setting(
                                &root,
                                "workspaceRoot",
                                Value::Null,
                            );
                            // Every stored state holds absolute paths from the old folder: an install no longer matches.
                            let row_ids: Vec<String> = this
                                .ports
                                .rows
                                .iter()
                                .map(|row| row.id.clone())
                                .collect();
                            for id in row_ids {
                                let state_path = vl_services::store::state_path(
                                    &root,
                                    &old_settings,
                                    &id,
                                );
                                if !state_path.is_file()
                                    || vl_services::store::own_copy(&old_settings, &id).is_some()
                                {
                                    continue;
                                }
                                let state =
                                    vl_services::store::load_state(&root, &old_settings, &id);
                                let same = state
                                    .get("gameRoot")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .map(|text| text.trim_end_matches(['\\', '/']))
                                    .is_some_and(|text| {
                                        text.eq_ignore_ascii_case(&folder_text)
                                    });
                                if !same {
                                    let _ = vl_services::store::update_state(
                                        &root,
                                        &old_settings,
                                        &id,
                                        &[
                                            ("phase", Value::String("NotInstalled".to_owned())),
                                            ("lastError", Value::Null),
                                            ("exe", Value::Null),
                                            ("workDir", Value::Null),
                                            ("gameRoot", Value::Null),
                                            ("snapshot", serde_json::json!([])),
                                        ],
                                    );
                                }
                            }
                            this.snapshot.settings = vl_services::store::load_settings(&root);
                            vl_services::own_ports::restore(
                                &root,
                                &this.snapshot.settings,
                                &this.snapshot.catalog,
                            );
                            this.reload_ports();
                            this.set_status(format!("Game folder set to {}", folder.display()), true, cx);
                                },
                            );
                        })).pad_focus(),
                    )
                    .into_any_element(),
            ),
            p,
        ))
        .child(folder_row(
            "PORTS FOLDER",
            ports,
            "Ports install here. It sits on the game's drive, and your game files are only ever read.",
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        widgets::secondary_button_sized(
                            "set-ports-folder",
                            "Change",
                            p,
                            11.5,
                            12.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let start = Some(this.ports.workspace.to_string_lossy().to_string());
                            this.pick_folder_then(
                                "Choose the ports folder",
                                start,
                                cx,
                                move |this, folder, cx| {
                            let game_folder: Option<std::path::PathBuf> = this
                                .snapshot
                                .settings
                                .game_folder()
                                .map(vl_services::store::expand_env)
                                .map(std::path::PathBuf::from);
                            if let Some(game) = game_folder.as_deref()
                                && !same_volume(&folder, game)
                            {
                                this.show_info(
                                    "Ports folder",
                                    "The ports folder has to be on the game's drive, because port files are hardlinked to it.",
                                );
                                cx.notify();
                                return;
                            }
                            let volume_root = volume_root_of(&folder);
                            match vl_core::paths::validate_workspace(
                                &folder,
                                game_folder.as_deref(),
                                &volume_root,
                            ) {
                                Ok(()) => {
                                    this.set_setting(
                                        "workspaceRoot",
                                        Value::String(folder.to_string_lossy().to_string()),
                                        cx,
                                    );
                                    this.reload_ports();
                                    this.set_status(format!("Ports folder set to {}", folder.display()), true, cx);
                                }
                                Err(error) => {
                                    this.show_info("That folder cannot hold ports", error.to_string());
                                    cx.notify();
                                }
                            }
                                },
                            );
                        })).pad_focus(),
                    )
                    .child(
                        widgets::ghost_button_sized(
                            "open-ports-folder",
                            "Open",
                            p,
                            11.5,
                            10.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let dir = this.ports.workspace.clone();
                            let _ = std::fs::create_dir_all(&dir);
                            match vl_platform::open_path(&dir) {
                                Ok(()) => this.set_status(format!("Opened {}", dir.display()), true, cx),
                                Err(error) => {
                                    this.show_info("Could not open the ports folder", error);
                                    cx.notify();
                                }
                            }
                        })).pad_focus(),
                    )
                    .into_any_element(),
            ),
            p,
        ))
        .child(folder_row(
            "PORTS YOU ALREADY HAVE",
            match own_folders {
                0 => "None in use".to_owned(),
                count => format!("{} in a folder of your own", vl_core::count_text(count, "port")),
            },
            "Take ports over from Americas Launcher, search this PC for more, or give any port another folder.",
            Some(
                widgets::secondary_button_sized("open-find-ports", "Open", p, 11.5, 12.0, 5.0)
                    .on_click(cx.listener(|this, _, _, cx| this.open_find_ports(cx)))
                    .pad_focus()
                    .into_any_element(),
            ),
            p,
        ))
        .child(folder_row(
            "SETUP CODE",
            "From a friend".to_owned(),
            "Sets the options and adds the mods of a friend. To make a code of your own, open a port's options, Copy and share.",
            Some(
                widgets::secondary_button_sized("open-setup-code", "Use a code", p, 11.5, 12.0, 5.0)
                    .on_click(cx.listener(|this, _, window, cx| this.ask_setup_code(window, cx)))
                    .pad_focus()
                    .into_any_element(),
            ),
            p,
        ))
        .child(folder_row(
            "OUTPUT FOLDER",
            output,
            "Run reports, save exports and shared saves go here.",
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        widgets::secondary_button_sized(
                            "set-output-folder",
                            "Change",
                            p,
                            11.5,
                            12.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let start = Some(vl_services::store::output_root(
                                &this.snapshot.local_root,
                                &this.snapshot.settings,
                            )
                            .to_string_lossy()
                            .to_string());
                            this.pick_folder_then(
                                "Choose the output folder",
                                start,
                                cx,
                                move |this, folder, cx| {
                            let old_root = vl_services::store::output_root(
                                &this.snapshot.local_root,
                                &this.snapshot.settings,
                            );
                            if let Err(error) = vl_services::saves_ops::move_shared(&old_root, &folder) {
                                this.show_info("The output folder stays where it is", format!("The shared saves could not be moved. {error}"));
                                cx.notify();
                                return;
                            }
                            this.set_setting(
                                "outputFolder",
                                Value::String(folder.to_string_lossy().to_string()),
                                cx,
                            );
                            this.set_status(format!("Output folder set to {}", folder.display()), true, cx);
                                },
                            );
                        })).pad_focus(),
                    )
                    .child(
                        widgets::ghost_button_sized(
                            "open-output-folder",
                            "Open",
                            p,
                            11.5,
                            10.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let dir = vl_services::store::output_root(
                                &this.snapshot.local_root,
                                &this.snapshot.settings,
                            );
                            let _ = std::fs::create_dir_all(&dir);
                            match vl_platform::open_path(&dir) {
                                Ok(()) => this.set_status(format!("Opened {}", dir.display()), true, cx),
                                Err(error) => {
                                    this.show_info("Could not open the output folder", error);
                                    cx.notify();
                                }
                            }
                        })).pad_focus(),
                    )
                    .into_any_element(),
            ),
            p,
        ))
        .child(folder_row(
            "CACHE FOLDER",
            cache,
            "Port caches (shaders, pipelines and images) go here. Empty keeps the port's default.",
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        widgets::secondary_button_sized(
                            "set-cache-folder",
                            "Change",
                            p,
                            11.5,
                            12.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let start = this
                                .snapshot
                                .settings
                                .string("cacheFolder")
                                .map(str::to_owned);
                            this.pick_folder_then(
                                "Choose the port cache folder",
                                start,
                                cx,
                                move |this, folder, cx| {
                            this.set_setting(
                                "cacheFolder",
                                Value::String(folder.to_string_lossy().to_string()),
                                cx,
                            );
                            this.set_status(format!("Cache folder set to {}", folder.display()), true, cx);
                                },
                            );
                        })).pad_focus(),
                    )
                    .child(
                        widgets::ghost_button_sized(
                            "reset-cache-folder",
                            "Default",
                            p,
                            11.5,
                            10.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_setting("cacheFolder", Value::Null, cx);
                            this.set_status("Cache folder reset to the port default", true, cx);
                        })).pad_focus(),
                    )
                    .child(
                        widgets::ghost_button_sized(
                            "open-cache-folder",
                            "Open",
                            p,
                            11.5,
                            10.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let dir = this
                                .snapshot
                                .settings
                                .string("cacheFolder")
                                .map(str::trim)
                                .filter(|text| !text.is_empty())
                                .map(std::path::PathBuf::from);
                            match dir {
                                Some(dir) => {
                                    let _ = std::fs::create_dir_all(&dir);
                                    match vl_platform::open_path(&dir) {
                                        Ok(()) => this.set_status(format!("Opened {}", dir.display()), true, cx),
                                        Err(error) => {
                                            this.show_info("Could not open the cache folder", error);
                                            cx.notify();
                                        }
                                    }
                                }
                                None => {
                                    this.show_info("Cache folder is the port default", "Set a cache folder first if you want one shared place for shaders and pipelines.");
                                    cx.notify();
                                }
                            }
                        })).pad_focus(),
                    )
                    .into_any_element(),
            ),
            p,
        ));

    let opens_on = card(p)
        .child(card_title("Opens on", p))
        .child(div().h(px(10.0)))
        .child(
            super::segments(
                "start-tab",
                &[("Play", !start_ports), ("Ports", start_ports)],
                p,
                cx,
                |this, index, cx| {
                    this.set_setting("startTab", json!(["play", "ports"][index.min(1)]), cx)
                },
            )
            .self_start(),
        )
        .child(div().mt(px(8.0)).child(help(
            "Play opens with the last port or a recommendation. Ports opens on the list.",
            p,
        )));

    let port_starts = card(p)
        .child(card_title("When a port starts", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "minimiseOnLaunch",
            "Minimise the launcher when a port starts",
            "The launcher steps aside so the game keeps focus; the console and controllers stay live.",
            settings.boolean("minimiseOnLaunch", true),
            p,
            cx,
        ))
        .child(toggle_row(
            "homeReturns",
            "Hold HOME for 5 seconds to leave the game for the launcher",
            if vl_services::mac::ON_MAC {
                "HOME on a Switch controller, the Xbox button or the PS button. The game is hidden and keeps running, and ViceLauncher comes to the front. Hold it again to go back."
            } else {
                "HOME on a Switch controller, the Xbox button or the PS button. The game is minimized and keeps running, and ViceLauncher comes to the front. Hold it again to go back. Not in Steam\u{2019}s Game Mode."
            },
            settings.boolean("homeReturns", true),
            p,
            cx,
        ))
        .child(toggle_row(
            "showConsole",
            "Enable the console window",
            "Opens the live output and performance window when a port runs. Off disables the console completely, including the Tools button.",
            settings.boolean("showConsole", true),
            p,
            cx,
        ))
        .child(toggle_row(
            "notifyNewPorts",
            "Tell me about new ports",
            "Shows a card in the corner for every new port. Ones that suit this PC also send a desktop notification.",
            settings.boolean("notifyNewPorts", true),
            p,
            cx,
        ))
        .child(toggle_row(
            vl_services::ports::REMOVED_PORTS,
            "List every port PortWatch took down",
            "Adds them back to your ports list. There may have been reasons a port was taken down, so proceed with caution.",
            settings.boolean(vl_services::ports::REMOVED_PORTS, false),
            p,
            cx,
        ))
        .when(vl_platform::desktop::SUPPORTS_TRAY, |this| {
            this.child(toggle_row(
                "keepInTray",
                "Keep running in the tray when I close the window",
                "Updates keep checking while it is closed. Open it from the tray icon, or Exit there.",
                settings.boolean("keepInTray", false),
                p,
                cx,
            ))
        });

    let controller = card(p)
        .child(card_title("Controller", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "controllerUiNavigation",
            "Let the controller control the launcher",
            "When off, the controller still plays games and drives the live diagram on the Input tab, but its buttons, sticks and triggers no longer move focus or click anything in the launcher.",
            settings.boolean("controllerUiNavigation", true),
            p,
            cx,
        ));

    let screen = match settings.string("bigScreen") {
        Some("on") => "on",
        Some("off") => "off",
        _ => "auto",
    };
    let screens = super::segments(
        "big-screen",
        &[
            ("In Steam\u{2019}s Game Mode", screen == "auto"),
            ("Always", screen == "on"),
            ("Never", screen == "off"),
        ],
        p,
        cx,
        |this, index, cx| this.choose_big_screen(["auto", "on", "off"][index.min(2)], cx),
    )
    .self_start();
    let in_steam = app.steam.has(None);
    let steam = card(p)
        .child(card_title(
            if vl_services::mac::ON_MAC {
                "Steam"
            } else {
                "Steam and Steam Deck"
            },
            p,
        ))
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    widgets::secondary_icon_button_sized(
                        "settings-steam",
                        if in_steam {
                            "icons/check.svg"
                        } else {
                            "icons/plus.svg"
                        },
                        if in_steam {
                            "Take ViceLauncher out of Steam"
                        } else {
                            "Add ViceLauncher to Steam"
                        },
                        p,
                        12.5,
                        12.0,
                        6.0,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_steam(None, cx)))
                    .pad_focus(),
                )
                .child(div().flex_1().min_w(px(0.0)).child(help(
                    "Starts it from your library or Game Mode. Each installed port has its own button on the Ports page.",
                    p,
                ))),
        )
        .child(
            div()
                .mt(px(16.0))
                .mb(px(4.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child("Full screen"),
        )
        .child(screens)
        .child(div().mt(px(8.0)).child(help(
            if cfg!(target_os = "linux") {
                "Text and buttons are larger in full screen, from the next start on."
            } else {
                "Game Mode is Steam\u{2019}s own full-screen view, also called Big Picture."
            },
            p,
        )));

    let editions = card(p)
        .child(card_title("Editions you own", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "ownsUltimateEdition",
            "Ultimate Edition",
            "Its extra cars, clothes, weapons and shops.",
            settings.boolean("ownsUltimateEdition", false),
            p,
            cx,
        ))
        .child(toggle_row(
            "ownsViceCityPack",
            "Vintage Vice City Pack",
            "The bonus for buying the game before 20 November 2026.",
            settings.boolean("ownsViceCityPack", false),
            p,
            cx,
        ))
        .child(div().mt(px(8.0)).child(help(
            "A port runs without the store, so it cannot look up what you bought. Turn on only what you own. It works from the next start in GIMZZY, VODKA, Vodka Continued, Vodka RDNA, Tequila, Suspect, SHADDER, AMER, Darner, Clancy, victory-bogdy, VIctory-xmem, VIctory-MA and Drop It Like It\u{2019}s Hot. The other ports have no way to be told. A choice in a port\u{2019}s own options wins.",
            p,
        )));

    let privacy = card(p)
        .child(card_title("Privacy", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "shareData",
                    "Share anonymous counts and reviews with the Vice Board",
            "CPU, RAM and GPU, the port, how it ran and which listed mods were on. No name, no account, no address. Details on the board's privacy page.",
            share,
            p, cx,
        ))
        .when(share, |card| {
            card.child(toggle_row(
                vl_services::mod_votes::SETTING,
                "Ask whether my mods worked",
                "After you played with a mod, a short question. The answers show everyone which mods work on which port.",
                settings.boolean(vl_services::mod_votes::SETTING, true),
                p,
                cx,
            ))
        });

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(folders)
        // No Mac port can be told which editions someone owns.
        .when(!vl_services::mac::ON_MAC, |page| page.child(editions))
        .child(opens_on)
        .child(port_starts)
        .child(steam)
        .child(controller)
        .child(privacy)
}

fn page_appearance(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    system_dark: bool,
) -> Div {
    let current = normalize_theme(&app.shell.theme_pref);
    let mut cards = div().flex().flex_wrap().gap(px(8.0)).pt(px(4.0));
    for (id, name) in THEME_OPTIONS {
        let selected = current == id;
        cards = cards.child(theme_card(id, name, selected, system_dark, 190.0, p, cx));
    }
    let theme = card(p)
        .child(card_title("Theme", p))
        .child(cards)
        .child(div().mt(px(8.0)).child(help(
            "System changes between dark and light together with your desktop.",
            p,
        )));

    let in_season = vl_services::festive::in_season_today();
    let winter = card(p)
        .child(card_title("Winter", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "christmasDecorations",
                    "Christmas decorations",
            "Santa hat, lights and snowflakes. Automatically off from January 2; this setting returns on November 15.",
            app.snapshot.settings.christmas_decorations(),
            p, cx,
        ));

    let arrange =
        |id: &'static str, icon, label: &'static str, page, cx: &mut Context<LauncherApp>| {
            widgets::secondary_icon_button(id, icon, label, p)
                .on_click(cx.listener(move |this, _, _, cx| this.edit_layout(page, cx)))
                .pad_focus()
        };
    let layouts = card(p)
        .child(card_title("Layout of your pages", p))
        .child(div().mt(px(4.0)).child(help(
            "Drag the panels where you want them, make them larger or smaller, and save presets. Every port you installed can have a layout of its own.",
            p,
        )))
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .child(arrange(
                    "settings-layout-play",
                    "icons/play.svg",
                    "Arrange the Play page",
                    vl_services::layout::Page::Play,
                    cx,
                ))
                .child(arrange(
                    "settings-layout-port",
                    "icons/ports.svg",
                    "Arrange the port page",
                    vl_services::layout::Page::Port,
                    cx,
                )),
        );

    let language = card(p)
        .child(card_title("Language", p))
        .child(div().mt(px(8.0)).child(super::super::dropdown::language(
            app,
            "settings-language",
            p,
            cx,
        )))
        .child(
            div()
                .mt(px(8.0))
                .child(help("Texts without a translation stay in English.", p)),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(language)
        .child(theme)
        .child(layouts)
        .when(in_season, |this| this.child(winter))
}

fn page_accessibility(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let motion = card(p)
        .child(card_title("Motion", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "reduceMotion",
            "Reduce motion",
            "Turns off transitions, springs and decorative motion across the launcher.",
            settings.reduce_motion(),
            p,
            cx,
        ));
    let vision = card(p)
        .child(card_title("Vision", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "highContrast",
            "High contrast",
            "Strengthens borders and secondary text, and hides colour washes behind pages.",
            settings.boolean("highContrast", false),
            p,
            cx,
        ))
        .child(toggle_row(
            "colorBlindStatus",
            "Colour-blind friendly status colours",
            "Uses blue-green, orange and yellow instead of green and red for success, errors and warnings.",
            settings.boolean("colorBlindStatus", false),
            p,
            cx,
        ))
        .child(toggle_row(
            "reduceEffects",
            "Reduce background effects",
            "Turns off the coloured glow washes and gradient card frames behind content.",
            settings.boolean("reduceEffects", false),
            p,
            cx,
        ));
    let text = card(p)
        .child(card_title("Text", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "boldText",
            "Bold text",
            "Draws body text and labels in a heavier weight.",
            settings.boolean("boldText", false),
            p,
            cx,
        ));
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(motion)
        .child(vision)
        .child(text)
}

fn page_updates(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let interval = settings.integer("checkIntervalMinutes", 60);
    const INTERVALS: [(&str, i64); 6] = [
        ("Never", 0),
        ("15 min", 15),
        ("30 min", 30),
        ("1 h", 60),
        ("3 h", 180),
        ("6 h", 360),
    ];
    let interval_row = super::segments(
        "updates-interval",
        &INTERVALS.map(|(label, minutes)| (label, minutes == interval)),
        p,
        cx,
        |this, index, cx| {
            if let Some((label, minutes)) = INTERVALS.get(index) {
                this.set_setting("checkIntervalMinutes", json!(minutes), cx);
                this.set_status(format!("Checks set to {label}"), true, cx);
            }
        },
    )
    .self_start();
    let checking = app.tasks.contains_key("bg:ports-refresh") || app.tasks.contains_key("updates");
    let last_checked = if checking {
        "Checking…".to_owned()
    } else {
        settings
            .string("lastCheckUtc")
            .map(vl_services::ports::ago_text)
            .filter(|text| !text.is_empty())
            .map_or_else(
                || "Not checked yet.".to_owned(),
                |ago| format!("Last checked {ago}."),
            )
    };

    card(p)
        .child(
            card_title("Check for updates", p).mb(px(8.0)),
        )
        .child(interval_row)
        .child(div().h(px(10.0)))
        .child(toggle_row(
            "checkOnStart",
                    "Check when the launcher starts",
            "",
            settings.boolean("checkOnStart", true),
            p, cx,
        ))
        .child(toggle_row(
            "autoUpdatePorts",
                    "Update installed ports automatically",
            "",
            settings.boolean("autoUpdatePorts", false),
            p, cx,
        ))
        .child(toggle_row(
            "autoUpdateApp",
                    "Install ViceLauncher updates automatically",
            "Downloads, installs and restarts in one step.",
            settings.boolean("autoUpdateApp", false),
            p, cx,
        ))
        .child(toggle_row(
            "virusCheck",
            "Check every download for viruses",
            if cfg!(target_os = "windows") {
                "Microsoft Defender looks at each port and mod before it is installed."
            } else if vl_services::mac::ON_MAC {
                "ClamAV looks at each port before it is installed, if it is on this Mac. The port's signature is always checked."
            } else {
                "ClamAV looks at each port and mod before it is installed. It has to be on this PC."
            },
            settings.boolean("virusCheck", true),
            p,
            cx,
        ))
        .child(toggle_row(
            "useMirrors",
            "Use a copy when GitHub no longer has a port",
            "Installs and updates it from GTA HUB instead. Someone else keeps those copies, and they carry no checksum to compare with.",
            settings.boolean("useMirrors", true),
            p,
            cx,
        ))
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    widgets::secondary_icon_button_sized(
                        "updates-check-now",
                        "icons/refresh.svg",
                        "Check now",
                        p,
                        12.5,
                        12.0,
                        6.0,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.check_updates_action(cx);
                    })).pad_focus(),
                )
                .child(help(last_checked, p)),
        )
}

const AUTOMATIC_GPU: &str = "Automatic · the best card here";
const AUTOMATIC_PROTON: &str = "Automatic · the default in Steam";

/// Which Proton runs the Windows ports; only Linux has a choice here.
fn proton_card(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let chosen = app
        .protons
        .iter()
        .find(|proton| vl_services::proton::is_chosen(settings, proton));
    card(p)
        .child(card_title("Proton", p))
        .child(div().h(px(8.0)))
        .child(dropdown::choice(
            app,
            "runtime-proton",
            420.0,
            chosen.map_or(AUTOMATIC_PROTON.to_owned(), |proton| proton.name.clone()),
            "Proton version",
            std::iter::once((AUTOMATIC_PROTON.to_owned(), chosen.is_none()))
                .chain(app.protons.iter().map(|proton| {
                    (
                        proton.name.clone(),
                        chosen.is_some_and(|chosen| chosen.path == proton.path),
                    )
                }))
                .collect(),
            p,
            cx,
            |this, index, cx| {
                let value = index
                    .checked_sub(1)
                    .and_then(|index| this.protons.get(index))
                    .map_or(Value::Null, |proton| {
                        Value::String(proton.path.to_string_lossy().into_owned())
                    });
                this.set_setting("protonVersion", value, cx);
                this.set_status("Proton choice saved", true, cx);
            },
        ))
        .child(div().mt(px(8.0)).child(help(
            "Windows ports run with this. Automatic takes the default compatibility tool from Steam's settings, or the best Proton here if Steam has none, and tries another one if it cannot set up a port. Restart Steam after changing its default, so the change is saved.",
            p,
        )))
}

fn page_runtime(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let gpu_choice = settings
        .string("gpuAdapter")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(AUTOMATIC_GPU)
        .to_owned();
    let rig = &app.ports.rig;
    let gpu_name = if rig.gpu_name.trim().is_empty() {
        "Not detected".to_owned()
    } else if rig.gpu_vendor.trim().is_empty() {
        rig.gpu_name.clone()
    } else {
        format!("{} ({})", rig.gpu_name, rig.gpu_vendor)
    };
    let vram = if rig.vram_gb > 0 {
        format!("{} GB", rig.vram_gb)
    } else {
        "Unknown".to_owned()
    };
    let ram = if rig.ram_gb > 0 {
        format!("{} GB", rig.ram_gb)
    } else {
        "Unknown".to_owned()
    };

    let this_pc = card(p)
        .child(card_title("This PC", p))
        .child(div().h(px(10.0)))
        .child(
            div()
                .mb(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("GRAPHICS CARD"),
        )
        .child(dropdown::choice(
            app,
            "runtime-gpu",
            420.0,
            gpu_choice.clone(),
            "Graphics card",
            std::iter::once((AUTOMATIC_GPU.to_owned(), gpu_choice == AUTOMATIC_GPU))
                .chain(app.gpu_adapters.iter().map(|(name, memory)| {
                    (
                        if *memory > 0 {
                            format!("{name} · {memory} GB")
                        } else {
                            name.clone()
                        },
                        gpu_choice.eq_ignore_ascii_case(name),
                    )
                }))
                .collect(),
            p,
            cx,
            |this, index, cx| {
                let value = index
                    .checked_sub(1)
                    .and_then(|index| this.gpu_adapters.get(index))
                    .map_or(Value::Null, |(name, _)| Value::String(name.clone()));
                this.set_setting("gpuAdapter", value, cx);
                this.reload_ports();
                this.set_status("Graphics card preference saved", true, cx);
            },
        ))
        .child(
            div().mt(px(8.0)).child(help(
                "The fit score is worked out for this card, and a port that can choose its own adapter is told to use it. Automatic takes the card this PC is most likely to run the game on.",
                p,
            )),
        )
        .child(div().mt(px(12.0)).child(hw_row("Graphics card", gpu_name, p)))
        .child(hw_row("Video memory", vram, p))
        .child(hw_row("System memory", ram, p))
        .child(
            div().mt(px(8.0)).child(help(
                "The fit score on each port comes from this hardware, the port's GPU target and its measured frame rate.",
                p,
            )),
        );

    let mut deps_card = card(p)
        .child(card_title("Dependencies", p))
        .child(div().h(px(8.0)))
        .child(help(
            if cfg!(target_os = "windows") {
            "An install can ask for Git, Rust, the Microsoft Visual C++ runtime or DXC. Missing pieces can be installed here in one click, or are fetched automatically when an install asks for them. The NVIDIA shader heap, which LARP ports crash without, is also fixed when the launcher starts, after one permission prompt, if your Windows account is an administrator."
        } else if vl_services::mac::ON_MAC {
            "Most Mac ports run through Rosetta, which Apple gives away. Each port sets up everything else by itself the first time you open it."
        } else {
            "An install can ask for Git, Rust or other tools. Missing pieces can be installed here, or are fetched automatically when an install asks for them."
        },
            p,
        ));
    for dep in &app.deps {
        let (word, tone) = if dep.ok {
            ("READY", widgets::Tone::Success)
        } else if dep.id == vl_services::deps::FRAMES {
            ("OPTIONAL", widgets::Tone::Neutral)
        } else {
            ("MISSING", widgets::Tone::Danger)
        };
        let mut row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .py(px(4.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_none()
                            .w(px(76.0))
                            .flex()
                            .child(widgets::status_chip(word, tone, p)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(rgb(p.text))
                                    .child(dep.name.clone()),
                            )
                            .child(help(dep.detail.clone(), p)),
                    ),
            );
        if !dep.ok && dep.installable {
            let id = dep.id.clone();
            let name = dep.name.clone();
            row = row.child(
                widgets::secondary_button_sized(
                    SharedString::from(format!("runtime-install-{}", dep.id)),
                    if dep.id == vl_services::deps::NV_HEAP {
                        "Fix"
                    } else {
                        "Install"
                    },
                    p,
                    11.5,
                    10.0,
                    5.0,
                )
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.install_dep(&id, &name, cx);
                }))
                .pad_focus(),
            );
        }
        deps_card = deps_card.child(row);
    }
    let dependencies = deps_card.child(
        div()
            .mt(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                widgets::secondary_icon_button_sized(
                    "runtime-check-again",
                    "icons/refresh.svg",
                    "Check again",
                    p,
                    12.5,
                    12.0,
                    6.0,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_deps(cx);
                }))
                .pad_focus(),
            )
            .child(
                widgets::secondary_icon_button_sized(
                    "runtime-pc-check",
                    "icons/monitor.svg",
                    "Check my whole PC",
                    p,
                    12.5,
                    12.0,
                    6.0,
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_pc_check(cx)))
                .pad_focus(),
            )
            .child(
                widgets::ghost_icon_button(
                    "runtime-packs",
                    "icons/package.svg",
                    "Runtime packs",
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_deps(cx);
                    // Three programs run for this, so not on the UI thread.
                    cx.spawn(async move |this, cx| {
                        let report = cx
                            .background_executor()
                            .spawn(async { dependency_report() })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.show_info("Runtime packs", report);
                            cx.notify();
                        });
                    })
                    .detach();
                }))
                .pad_focus(),
            ),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(this_pc)
        .children(cfg!(target_os = "linux").then(|| proton_card(app, p, cx)))
        .child(dependencies)
}

fn page_cache(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let loading = app.cache_loading || app.cache_report.is_none();
    let report = app.cache_report.as_ref();
    let human = vl_services::cache::human_bytes;
    let running = app.running_port_id();
    let total = report.map(|report| report.total_bytes).unwrap_or(0);
    let count = report.map(|report| report.entries.len()).unwrap_or(0);

    let refresh =
        widgets::secondary_icon_button("cache-refresh", "icons/refresh.svg", "Refresh", p);
    let refresh = if loading {
        widgets::disabled(refresh)
    } else {
        refresh
            .on_click(cx.listener(|this, _, _, cx| this.refresh_cache_report(cx)))
            .pad_focus()
    };

    let reset = widgets::danger_icon_button("cache-reset-all", "icons/trash.svg", "Reset all", p);
    let reset = if !loading && total > 0 && count > 0 {
        reset
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(running) = this.running_port_id() {
                    this.show_info(
                        "A port is running",
                        format!("Stop {} before clearing port caches.", super::super::port_screen::port_name(this, &running)),
                    );
                    cx.notify();
                    return;
                }
                let Some(report) = this.cache_report.as_ref() else {
                    return;
                };
                let folders: usize = report.entries.iter().map(|entry| entry.dirs.len()).sum();
                let body = format!(
                    "Removes {} of cached downloads, shaders and pipelines across {}. Saves, settings, installed ports and game files are not touched. Ports rebuild or download their caches again when needed.",
vl_services::cache::human_bytes(report.total_bytes),
vl_core::count_text(folders, "location"));
                this.open_dialog(
                    DialogState::confirm(
                        "Reset all port caches?",
                        body,
                        "Reset all",
                        true,
                        DialogAction::ResetCaches,
                    ),
                    window,
                    cx,
                );
            }))
            .pad_focus()
    } else {
        widgets::disabled(reset)
    };

    let total_label = if loading {
        "…".to_owned()
    } else {
        human(total)
    };
    let summary = card(p).child(
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(card_title("Port caches", p))
                    .child(
                        div().mt(px(4.0)).child(help(
                            "Per-port download, shader and pipeline caches. Clearing them never touches saves, settings, installed ports or game files.",
                            p,
                        )),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .font_family(super::super::fonts::mono())
                                    .text_size(px(24.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(if loading { p.muted } else { p.text }))
                                    .child(total_label),
                            )
                            .child(help(
                                if loading { "scanning" } else { "on disk" },
                                p,
                            )),
                    )
                    .child(div().flex().items_center().gap(px(8.0)).child(refresh).child(reset)),
            ),
    );

    let list: Div = if loading {
        card(p).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .py(px(24.0))
                .child(widgets::skeleton_rows("cache-loading", 4, 30.0, p)),
        )
    } else if let Some(report) = report {
        let mut list = card(p)
            .child(card_title("By port", p))
            .child(div().h(px(8.0)));
        if report.entries.is_empty() {
            list = list.child(widgets::empty_state(
                "icons/trash.svg",
                "No port caches yet",
                "Download or play a port and its shader, pipeline and download caches will appear here.",
                p,
            ));
        } else {
            for entry in &report.entries {
                let blocked = running
                    .as_deref()
                    .is_some_and(|id| entry.shared || entry.id.eq_ignore_ascii_case(id));
                let can_clear = entry.bytes > 0;
                let id = entry.id.clone();
                let name = entry.name.clone();
                let is_shared = entry.shared;
                let bytes = entry.bytes;

                let mut badges = div().flex().items_center().gap(px(4.0)).flex_none();
                if entry.shared {
                    badges = badges.child(widgets::status_chip("SHARED", Tone::Neutral, p));
                }
                if entry.installed {
                    badges = badges.child(widgets::status_chip("INSTALLED", Tone::Info, p));
                }
                if blocked {
                    badges = badges.child(widgets::status_chip("RUNNING", Tone::Warning, p));
                }

                let mut details: Vec<String> = entry
                    .dirs
                    .iter()
                    .filter(|dir| dir.bytes > 0)
                    .map(|dir| format!("{} ({})", dir.label, human(dir.bytes)))
                    .collect();
                if details.is_empty() && !entry.dirs.is_empty() {
                    details.push("Empty cache folder".to_owned());
                }
                let has_details = !details.is_empty();
                let details = details.join("  ·  ");
                let detail_text = if !details.is_empty() {
                    details
                } else if entry.shared {
                    entry.note.clone()
                } else {
                    "No cached downloads or runtime caches yet.".to_owned()
                };
                let paths = entry
                    .dirs
                    .iter()
                    .map(|dir| dir.path.display().to_string())
                    .collect::<Vec<_>>()
                    .join("  ·  ");

                let mut info = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child(name.clone()),
                            )
                            .child(badges),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(rgb(p.muted))
                            .whitespace_normal()
                            .child(detail_text),
                    );
                if !entry.note.is_empty() && has_details && is_shared {
                    info = info.child(
                        div()
                            .text_size(px(11.0))
                            .line_height(px(14.5))
                            .text_color(rgb(p.muted))
                            .whitespace_normal()
                            .child(entry.note.clone()),
                    );
                }
                if !paths.is_empty() {
                    info = info.child(
                        div()
                            .mt(px(1.0))
                            .font_family(super::super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .truncate()
                            .child(paths),
                    );
                }

                let action: AnyElement = if can_clear && !blocked {
                    let button_id = SharedString::from(format!("cache-delete-{}", entry.id));
                    div()
                        .id(button_id)
                        .role(Role::Button)
                        .aria_label(format!("Delete {name} cache"))
                        .cursor_pointer()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(rgb(p.danger))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.danger))
                        .hover(|style| style.bg(widgets::with_alpha(p.danger, 0x18)))
                        .active(|style| style.opacity(0.75))
                        .child(
                            svg()
                                .path("icons/trash.svg")
                                .size(px(12.0))
                                .text_color(rgb(p.danger)),
                        )
                        .child("Delete")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(running) = this.running_port_id()
                                && (is_shared || id.eq_ignore_ascii_case(&running))
                            {
                                this.show_info(
                                    "A port is running",
                                    format!("Stop {} before clearing this cache.", super::super::port_screen::port_name(this, &running)),
                                );
                                cx.notify();
                                return;
                            }
                            let title = if name.to_ascii_lowercase().ends_with("cache") {
                                format!("Clear {name}?")
                            } else {
                                format!("Clear {name} cache?")
                            };
                            let body = format!(
                                "Removes {} of cached files. Saves, settings, installed ports and game files are not touched; the port rebuilds or downloads what it needs.",
                                vl_services::cache::human_bytes(bytes)
                            );
                            this.open_dialog(
                                DialogState::confirm(
                                    title,
                                    body,
                                    "Delete cache",
                                    true,
                                    DialogAction::ClearPortCache { port_id: id.clone() },
                                ),
                                window,
                                cx,
                            );
                        }))
                        .pad_focus()
                        .into_any_element()
                } else {
                    div()
                        .flex_none()
                        .px(px(12.0))
                        .py(px(4.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .opacity(0.7)
                        .child(if blocked {
                            "Stop port"
                        } else if entry.shared {
                            ""
                        } else {
                            "No cache"
                        })
                        .into_any_element()
                };

                list = list.child(
                    div()
                        .w_full()
                        .mt(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .bg(rgb(p.play_card))
                        .border_1()
                        .border_color(rgb(p.line))
                        .child(
                            div()
                                .flex_none()
                                .size(px(30.0))
                                .rounded(px(10.0))
                                .bg(widgets::with_alpha(widgets::chart_ink(p), 0x22))
                                .border_1()
                                .border_color(widgets::with_alpha(widgets::chart_ink(p), 0x55))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    svg()
                                        .path(if entry.shared {
                                            "icons/wrench.svg"
                                        } else {
                                            "icons/package.svg"
                                        })
                                        .size(px(14.0))
                                        .text_color(rgb(widgets::chart_ink(p))),
                                ),
                        )
                        .child(info)
                        .child(
                            div()
                                .flex_none()
                                .font_family(super::super::fonts::mono())
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if bytes > 0 { p.text } else { p.muted }))
                                .child(human(bytes)),
                        )
                        .child(action),
                );
            }
        }
        list
    } else {
        card(p)
    };

    let note = card(p)
        .child(card_title("What is counted", p))
        .child(div().h(px(6.0)))
        .child(help(
            "Download archives kept in each port's workspace; cache folders such as cache, cache-* and *-cache under a port's Local AppData / AppData folder; and the shared LARP and VIctory engine caches. Saves, settings, installed apps and game files are never removed.",
            p,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(summary)
        .child(list)
        .child(note)
}

const KEEP_CHOICES: [i64; 4] = [3, 5, 10, 20];

fn page_saves(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let keep = settings.integer("autoSaveKeep", 5);
    let backups = settings.boolean("autoSaveBackups", true);

    card(p)
        .child(card_title("Automatic backups", p))
        .child(div().h(px(6.0)))
        .child(toggle_row(
            "autoSaveBackups",
                    "Back up saves automatically",
            "A zip of the port's saves folder, made without asking. It appears in the port's save manager, where you can restore, export or delete it.",
            settings.boolean("autoSaveBackups", true),
            p, cx,
        ))
        .child(
            div().ml(px(24.0)).when(!backups, |this| this.opacity(0.45)).child(toggle_row(
                "autoSaveBefore",
                    "Before each Play",
                "The state you started from, so a crash or a bad save cannot lose it.",
                settings.boolean("autoSaveBefore", true),
                p, cx,
            )),
        )
        .child(
            div().ml(px(24.0)).when(!backups, |this| this.opacity(0.45)).child(toggle_row(
                "autoSaveAfter",
                    "After each session",
                "The state you finished with. Off by default, because a session that corrupts its own saves would replace a good backup after a while.",
                settings.boolean("autoSaveAfter", false),
                p, cx,
            )),
        )
        .child(
            div()
                .ml(px(24.0))
                .mt(px(4.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .mb(px(4.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.muted))
                        .child("KEEP THE LAST"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(dropdown::choice(
                            app,
                            "saves-keep",
                            90.0,
                            keep.to_string(),
                            "Automatic backups to keep",
                            KEEP_CHOICES
                                .iter()
                                .map(|count| (count.to_string(), *count == keep))
                                .collect(),
                            p,
                            cx,
                            |this, index, cx| {
                                if let Some(count) = KEEP_CHOICES.get(index) {
                                    this.set_setting("autoSaveKeep", json!(count), cx);
                                    this.set_status("Backup limit saved", true, cx);
                                }
                            },
                        ))
                        .child(help("backups per port", p)),
                ),
        )
        .child(
            div().ml(px(24.0)).mt(px(12.0)).child(help(
                "Whatever the switches say, a port's saves are backed up once more automatically before that port is updated or reinstalled.",
                p,
            )),
        )
}

fn page_statistics(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let minutes = settings
        .raw("sessionShotMinutes")
        .and_then(|value| {
            value
                .as_f64()
                .or_else(|| value.as_i64().map(|number| number as f64))
        })
        .unwrap_or(12.0);
    let minutes_text = if (minutes - minutes.round()).abs() < 0.001 {
        format!("{minutes:.0}")
    } else {
        format!("{minutes}")
    };

    const SKIPS: [(&str, i64); 7] = [
        ("Nothing", 0),
        ("2 min", 2),
        ("5 min", 5),
        ("10 min", 10),
        ("15 min", 15),
        ("20 min", 20),
        ("30 min", 30),
    ];
    let skip = settings.integer(
        vl_services::console::SKIP_SETTING,
        vl_services::console::SKIP_MINUTES,
    );
    let start = card(p)
        .child(card_title("Leave out the start of a session", p))
        .child(div().h(px(10.0)))
        .child(
            super::segments(
                "stats-skip",
                &SKIPS.map(|(label, minutes)| (label, minutes == skip)),
                p,
                cx,
                |this, index, cx| {
                    if let Some((_, minutes)) = SKIPS.get(index) {
                        this.set_setting(
                            vl_services::console::SKIP_SETTING,
                            json!(minutes),
                            cx,
                        );
                    }
                },
            )
            .self_start(),
        )
        .child(div().mt(px(8.0)).child(help(
            "Loading, menus and new shaders pull the figures down, so these first minutes count for no frame rate. A shorter session counts in full. Changes apply from the next session on; the time played always counts.",
            p,
        )));

    let recording = card(p)
        .child(card_title("Recording", p))
        .child(div().h(px(6.0)))
        .child(toggle_row(
            "sessionReports",
                    "Keep a report of every play session",
            "The average, median, 5% and 1% lows, the time in each frame-rate band, peak memory and what the build itself reported. The last 20 sessions per port stay on this PC.",
            settings.boolean("sessionReports", true),
            p, cx,
        ))
        .when(vl_services::mac::ON_MAC, |card| {
            card.child(help(
                "Frame rates are not measured on a Mac. Only ports that tell their frame rate have one.",
                p,
            ))
        })
        .when(!vl_services::mac::ON_MAC, |card| card.child(toggle_row(
            vl_services::frames::SETTING,
            "Measure the frame rate of every port",
            if cfg!(windows) {
                "Reads the frames with PresentMon and shows generated frames apart from real ones. It needs the frame counter from Settings, Runtime. Off, or without it, only ports that tell their frame rate have one."
            } else {
                "Reads the frames with MangoHud, which stays hidden. If you use MangoHud yourself, your own settings stay as they are. Off, or without it, only ports that tell their frame rate have one."
            },
            settings.boolean(vl_services::frames::SETTING, true),
            p, cx,
        )))
        .child(toggle_row(
            "sessionSystem",
                    "Sample CPU, RAM and VRAM during a session",
            "Every five seconds. Their peaks and the CPU average go in the report.",
            settings.boolean("sessionSystem", true),
            p, cx,
        ))
        .child(toggle_row(
            "sessionScreenshots",
                    "Take screenshots while a port runs",
            "Kept on this PC with the report. When you share a report you pick which of them go with it, up to five.",
            settings.boolean("sessionScreenshots", true),
            p, cx,
        ))
        .child(
            div()
                .mt(px(4.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(help("One every", p))
                .child(clickable(
                    "stats-shot-minutes",
                    widgets::field_box(minutes_text.clone(), 70.0, false, p),
                    cx,
                    move |this, window, cx| {
                        this.open_dialog(
                            DialogState::prompt(
                                "Screenshot interval",
                                "How often a screenshot is taken while a port runs, in minutes. Decimals work: 0.5 is every 30 seconds.",
                                &["Minutes"],
                                &[&minutes_text],
                                "Save",
                                DialogAction::ShotMinutes,
                            ),
                            window,
                            cx,
                        );
                    },
                ))
                .child(help("minutes", p)),
        )
        .child(
            div().mt(px(4.0)).child(help(
                format!(
                    "About {} in an hour. Decimals work: 0.5 is every 30 seconds. At most 60 stay per session, so a very short interval stops at the sixtieth.",
                    (60.0 / vl_services::session_shots::interval_minutes(settings)).floor().min(60.0)
                ),
                p,
            )),
        );

    let widths = vl_services::session_shots::WIDTHS;
    let width = vl_services::session_shots::kept_width(settings);
    let recording = recording
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(help("Screenshot size", p))
                .child(super::segments(
                    "stats-shot-width",
                    &[
                        ("960 px", width == widths[0]),
                        ("1080p", width == widths[1]),
                        ("1440p", width == widths[2]),
                        ("As in the game", width == widths[3]),
                    ],
                    p,
                    cx,
                    move |this, index, cx| {
                        let width = widths[index.min(3)];
                        this.set_setting(
                            vl_services::session_shots::WIDTH_SETTING,
                            width.into(),
                            cx,
                        );
                    },
                )),
        )
        .child(div().mt(px(4.0)).child(help(
            "Counts from the next session. Larger pictures take more space, and big ones are made smaller when you share them.",
            p,
        )));

    let sharing = card(p)
        .child(card_title("Sharing", p))
        .child(div().h(px(8.0)))
        .child(help(
            "Every report has a Share button in the Statistics tab. Port reports are anonymous only, so anonymous sharing has to be on in Settings, General. The share window lists the version, GPU, CPU, RAM and playtime that go with it, and lets you tick up to five of the session's screenshots. The rest stay here, and a report is only sent when you press Share.",
            p,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(recording)
        .child(start)
        .child(sharing)
}

fn page_advanced(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let settings = &app.snapshot.settings;
    let local_root = &app.snapshot.local_root;
    let proxy_on = settings.boolean("proxyEnabled", false);
    let proxy_url = settings
        .string("proxyUrl")
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let proxy_valid =
        proxy_url.starts_with("http://") && proxy_url.len() > 7 && !proxy_url[7..].starts_with('/');
    let proxy_hint = if !proxy_on {
        "Off. The launcher uses the system proxy, if one is set."
    } else if proxy_valid {
        "On. The launcher and its install tools go through this proxy."
    } else if proxy_url.starts_with("https://") {
        "An https:// proxy address is not supported. Use http://host:port; one HTTP proxy carries HTTPS sites too."
    } else {
        "Enter the proxy address, for example http://127.0.0.1:8080."
    };
    let proxy_field = if proxy_url.is_empty() {
        "System proxy".to_owned()
    } else {
        proxy_url.clone()
    };
    let mcp_on = settings.boolean("mcpEnabled", false);
    let mcp_url = vl_services::mcp::url(vl_services::mcp::configured_port(settings));
    let mcp_hint = app.mcp_status();
    let logs = local_root.join("logs").display().to_string();

    let proxy = card(p)
        .child(card_title("Network proxy", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "proxyEnabled",
                    "Use a proxy for the launcher's HTTP and HTTPS traffic",
            "",
            proxy_on,
            p, cx,
        ))
        .child(
            div()
                .ml(px(24.0))
                .mt(px(4.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(help("Address", p))
                .child(clickable(
                    "proxy-address",
                    widgets::field_box(proxy_field.clone(), 320.0, false, p),
                    cx,
                    move |this, window, cx| {
                        this.open_dialog(
                            DialogState::prompt(
                                "Proxy address",
                                "Use http://host:port (an HTTP proxy carries HTTPS sites too). Credentials can be in the address: http://user:pass@host:port.",
                                &["Address"],
                                &[&proxy_url],
                                "Save",
                                DialogAction::ProxyAddress,
                            ),
                            window,
                            cx,
                        );
                    },
                )),
        )
        .child(div().ml(px(24.0)).mt(px(4.0)).child(help(proxy_hint, p)))
        .child(
            div().ml(px(24.0)).mt(px(4.0)).child(help(
                "Use http://host:port. One HTTP proxy carries HTTPS sites too. Credentials can be in the address: http://user:pass@host:port. Left off, the system proxy is used as before.",
                p,
            )),
        );

    let saved_token = vl_services::net::github_token(settings);
    let token_field = match &saved_token {
        Some(token) => format!("Saved \u{00b7} {}", masked_token(token)),
        None => "Not set".to_owned(),
    };
    let token_hint = if saved_token.is_some() {
        "On. Requests to api.github.com carry this token, so GitHub gives this PC 5,000 requests an hour instead of the 60 an hour its network address shares with everyone behind the same router, carrier or VPN."
    } else {
        "Off. The launcher shares GitHub's 60 requests an hour with everyone behind the same router, carrier or VPN, and installs stop with a limit error once that is used up."
    };
    let storage_note = if vl_platform::secret::PROTECTS_AT_REST {
        "Create one at github.com/settings/tokens (classic, with no scopes ticked). The token is kept encrypted in settings.json for this account, is sent only to api.github.com, and is hidden from logs and reports."
    } else {
        "Create one at github.com/settings/tokens (classic, with no scopes ticked). The token is kept in settings.json on this PC as plain text, is sent only to api.github.com, and is hidden from logs and reports."
    };
    let token = card(p)
        .child(card_title("GitHub token", p))
        .child(div().h(px(4.0)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(help("Token", p))
                .child(clickable(
                    "github-token",
                    widgets::field_box(token_field, 320.0, false, p),
                    cx,
                    move |this, window, cx| {
                        let initial = saved_token.clone().unwrap_or_default();
                        this.open_dialog(
                            DialogState::prompt(
                                "GitHub token",
                                "Paste a GitHub personal access token. No scopes are needed: it only signs the launcher's public GitHub API reads. Leave the field empty and save to remove the saved token.",
                                &["Token"],
                                &[&initial],
                                "Save",
                                DialogAction::GithubToken,
                            )
                            .with_masked(&[0]),
                            window,
                            cx,
                        );
                    },
                ))
                .child(
                    clickable(
                        "github-token-page",
                        widgets::secondary_button_sized(
                            "github-token-page-button",
                            "Open GitHub token page",
                            p,
                            11.5,
                            12.0,
                            5.0,
                        ),
                        cx,
                        move |this, _, cx| match vl_platform::open_url(GITHUB_TOKEN_PAGE) {
                            Ok(()) => this.set_status(
                                "Opened github.com/settings/tokens in your browser",
                                true,
                                cx,
                            ),
                            Err(error) => {
                                this.show_info("Could not open the browser", error);
                                cx.notify();
                            }
                        },
                    )
                    .pad_focus(),
                ),
        )
        .child(
            div()
                .ml(px(24.0))
                .mt(px(4.0))
                .child(help(token_hint, p)),
        )
        .child(
            div()
                .ml(px(24.0))
                .mt(px(4.0))
                .child(help(storage_note, p)),
        );

    let mcp = card(p)
        .child(card_title("MCP control (Claude, OpenCode)", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "mcpEnabled",
                    "Allow Claude / OpenCode to control ViceLauncher over a local MCP server",
            "",
            mcp_on,
            p, cx,
        ))
        .child(
            div()
                .ml(px(24.0))
                .mt(px(4.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(path_box(mcp_url, p)),
                )
                .child(
                    widgets::ghost_icon_button(
                        "mcp-copy-prompt",
                        "icons/star.svg",
                        "Copy prompt",
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let port = vl_services::mcp::configured_port(&this.snapshot.settings);
                        let prompt = vl_services::mcp::prompt(port);
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(prompt));
                        this.set_status(format!("MCP prompt copied (http://127.0.0.1:{port}/mcp)"), true, cx);
                    })).pad_focus(),
                ),
        )
        .child(div().ml(px(24.0)).mt(px(4.0)).child(help(mcp_hint, p)))
        .child(
            div().ml(px(24.0)).mt(px(4.0)).child(help(
                "The server listens on 127.0.0.1 only and stops when this is switched off or the launcher closes. Copy prompt gives Claude Code and OpenCode ready-to-paste configs and explains the port, console, log, install, repair and settings tools.",
                p,
            )),
        );

    let sources = card(p)
        .child(card_title("Port source", p))
        .child(div().h(px(8.0)))
        .child(help(
            "Ports come from PortWatch (portwatch-vi.xyz): its tracker and Lab data files are read directly and refreshed automatically. Installed ports always stay in the list.",
            p,
        ))
;

    let logs_card = card(p)
        .child(card_title("Debug logs", p))
        .child(div().h(px(8.0)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(path_box(logs.clone(), p))
                .child(
                    widgets::ghost_icon_button("open-logs-folder", "icons/folder.svg", "Open", p)
                        .on_click(cx.listener({
                            let dir = local_root.join("logs");
                            move |this, _, _, cx| {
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
                        }))
                        .pad_focus(),
                ),
        )
        .child(div().mt(px(4.0)).child(help(
            "One file per launch with app, system, port and error output. The last five are kept.",
            p,
        )));

    let about = card(p)
        .child(card_title("About", p))
        .child(div().h(px(6.0)))
        .child(help(
            format!(
                "ViceLauncher {}  \u{00b7}  {}",
                env!("CARGO_PKG_VERSION"),
                local_root.display()
            ),
            p,
        ))
        .child(
            div().mt(px(4.0)).child(help(
                "Six tabs: Play, Ports, Mods, Input, Stats and Settings. The Mods tab is the built-in mod manager: browse PortWatch's catalogue, add, update, repair or remove mods per port, add your own mod file, and launch with or without mods.",
                p,
            )),
        );

    let going_back = app.tasks.get(crate::ui::update_screen::LEGACY_TASK);
    let revert = widgets::danger_button_filled("revert-to-legacy", "Revert to legacy", p);
    let legacy = card(p)
        .child(card_title("Legacy version", p))
        .child(div().h(px(8.0)))
        .child(help(
            format!(
                "If this version does not work for you, go back to ViceLauncher {}, the last one before the rewrite in Rust. Your ports, saves and mods stay.",
                vl_services::updater::LEGACY_VERSION
            ),
            p,
        ))
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(if going_back.is_some() {
                    widgets::disabled(revert)
                } else {
                    revert
                        .on_click(cx.listener(|this, _, _, cx| this.ask_revert_to_legacy(cx)))
                        .pad_focus()
                })
                .children(going_back.map(|task| help(task.detail.clone(), p))),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(proxy)
        .child(token)
        .child(mcp)
        .child(sources)
        .child(logs_card)
        .child(about)
        .child(legacy)
}

fn page_heading(page: SettingsPage) -> (&'static str, &'static str) {
    match page {
        SettingsPage::Home => ("Settings", "Everything in one place."),
        SettingsPage::General => (
            "General",
            "The folders and what happens when you press Play.",
        ),
        SettingsPage::Appearance => (
            "Appearance",
            "Language, themes, page layouts and seasonal decorations.",
        ),
        SettingsPage::Accessibility => (
            "Accessibility",
            "Motion, contrast, status colours, text weight and background effects.",
        ),
        SettingsPage::Updates => (
            "Updates",
            "When the launcher looks for newer builds, and whether it installs them.",
        ),
        SettingsPage::Runtime => (
            "Runtime",
            "The card the fit score is worked out for, and the tools an install needs.",
        ),
        SettingsPage::Cache => (
            "Cache",
            "Each port's shader, pipeline and download cache, and the space it takes.",
        ),
        SettingsPage::Saves => (
            "Saves",
            "Automatic backups of each port's save folder, kept with the launcher.",
        ),
        SettingsPage::Statistics => (
            "Statistics",
            "What the launcher records while a port runs, and what a shared report can carry.",
        ),
        SettingsPage::Advanced => ("Advanced", "The switches most people never touch."),
    }
}

const GROUPS: [(&str, &[SettingsPage]); 3] = [
    (
        "LAUNCHER",
        &[
            SettingsPage::General,
            SettingsPage::Appearance,
            SettingsPage::Accessibility,
        ],
    ),
    (
        "PORTS",
        &[
            SettingsPage::Updates,
            SettingsPage::Runtime,
            SettingsPage::Saves,
            SettingsPage::Statistics,
        ],
    ),
    ("SYSTEM", &[SettingsPage::Cache, SettingsPage::Advanced]),
];

/// What a page is set to right now, for its tile on the overview.
fn page_state(app: &LauncherApp, page: SettingsPage) -> String {
    let settings = &app.snapshot.settings;
    let on = |key, default, yes: &str, no: &str| {
        if settings.boolean(key, default) {
            yes.to_owned()
        } else {
            no.to_owned()
        }
    };
    match page {
        SettingsPage::Home => String::new(),
        SettingsPage::General => match settings.game_folder() {
            Some(folder) => format!("Game in {folder}"),
            None => "Game folder not set".to_owned(),
        },
        SettingsPage::Appearance => {
            let current = normalize_theme(&app.shell.theme_pref);
            THEME_OPTIONS
                .iter()
                .find(|(id, _)| *id == current)
                .map_or_else(String::new, |(_, name)| format!("{name} theme"))
        }
        SettingsPage::Accessibility => {
            let count = [
                "reduceMotion",
                "highContrast",
                "colorBlindStatus",
                "reduceEffects",
                "boldText",
            ]
            .iter()
            .filter(|key| settings.boolean(key, false))
            .count();
            match count {
                0 => "Standard".to_owned(),
                count => format!("{count} of 5 aids on"),
            }
        }
        SettingsPage::Updates => on(
            "autoUpdatePorts",
            false,
            "Ports update by themselves",
            "You choose when to update",
        ),
        SettingsPage::Runtime => {
            let card = app.ports.rig.gpu_name.trim();
            if card.is_empty() {
                "Graphics card and tools".to_owned()
            } else {
                card.to_owned()
            }
        }
        SettingsPage::Cache => app.cache_report.as_ref().map_or_else(
            || "Shader and download caches".to_owned(),
            |report| {
                format!(
                    "{} in use",
                    vl_services::cache::human_bytes(report.total_bytes)
                )
            },
        ),
        SettingsPage::Saves => {
            if settings.boolean("autoSaveBackups", true) {
                format!("Keeps the last {}", settings.integer("autoSaveKeep", 5))
            } else {
                "Backups are off".to_owned()
            }
        }
        SettingsPage::Statistics => on(
            "sessionReports",
            true,
            "Recording sessions",
            "Not recording",
        ),
        SettingsPage::Advanced => on(
            "mcpEnabled",
            false,
            "Assistant control is on",
            "Proxy, assistants, sources, logs",
        ),
    }
}

fn search_box(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Stateful<Div> {
    let active = app.search_target == Some(SearchTarget::Settings);
    let text = if active {
        widgets::single_line_with_caret(
            "settings-search-text",
            &app.settings_search,
            app.search_edit,
            true,
            12.5,
            20,
            p,
            app.snapshot.settings.reduce_motion(),
        )
    } else if app.settings_search.is_empty() {
        div().child("Search settings")
    } else {
        div().child(app.settings_search.clone())
    };
    div()
        .id("settings-search")
        .role(Role::Button)
        .aria_label("Search settings")
        .cursor_text()
        .h(px(34.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(if active { p.accent } else { p.line }))
        .text_size(px(13.0))
        .text_color(rgb(if app.settings_search.is_empty() {
            p.muted
        } else {
            p.text
        }))
        .child(
            svg()
                .flex_none()
                .path("icons/search.svg")
                .size(px(14.0))
                .text_color(rgb(p.muted)),
        )
        .child(text)
        .on_click(cx.listener(|this, _, window, cx| {
            this.focus_search(SearchTarget::Settings, window, cx);
        }))
        .pad_focus_ring(10.0)
}

fn nav_item(
    page: SettingsPage,
    active: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let label = if page == SettingsPage::Home {
        "Overview"
    } else {
        page.label()
    };
    div()
        .id(SharedString::from(format!("settings-nav-{}", page.id())))
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .px(px(12.0))
        .py(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded(px(10.0))
        .when(active, |this| this.bg(widgets::with_alpha(p.accent, 0x22)))
        .when(!active, |this| this.hover(|style| style.bg(rgb(p.panel2))))
        .text_size(px(13.0))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if active { p.text } else { p.tab }))
        .child(
            svg()
                .flex_none()
                .path(page.icon())
                .size(px(16.0))
                .text_color(rgb(if active { p.accent } else { p.muted })),
        )
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| this.open_settings_page(page, cx)))
        .pad_focus_ring(10.0)
}

/// The overview: a banner, one tile per page with what it is set to, and the themes.
fn page_home(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    system_dark: bool,
) -> Div {
    let installed = app.ports.rows.iter().filter(|row| row.installed).count();
    // Window less the menu, the padding and the edges.
    let width = (app.window_width.get() - 228.0 - 48.0 - 2.0).min(1080.0);
    let banner = div()
        .relative()
        .h(px(150.0))
        .rounded(px(16.0))
        .map(|card| widgets::raised(card, p))
        .child(art::card_backdrop("settings", 17.0, width, 150.0, p))
        .child(
            div()
                .relative()
                .size_full()
                .px(px(24.0))
                .flex()
                .flex_col()
                .justify_center()
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Make it yours"),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(13.0))
                        .text_color(rgb(p.tab))
                        .child(format!(
                            "ViceLauncher {}  ·  {} installed",
                            env!("CARGO_PKG_VERSION"),
                            vl_core::count_text(installed, "port")
                        )),
                ),
        );

    let columns = if width >= 780.0 { 3 } else { 2 };
    let tile_width = ((width - 12.0 * (columns - 1) as f32) / columns as f32 - 1.0).floor();
    let mut tiles = div().mt(px(16.0)).flex().flex_wrap().gap(px(12.0));
    for (index, page) in SettingsPage::ALL.into_iter().enumerate() {
        tiles = tiles.child(
            div()
                .id(SharedString::from(format!("settings-tile-{}", page.id())))
                .role(Role::Button)
                .aria_label(page.label())
                .cursor_pointer()
                .relative()
                .w(px(tile_width))
                .p(px(16.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .rounded(px(16.0))
                .bg(rgb(p.panel))
                .map(|tile| widgets::raised(tile, p))
                .hover(|style| style.border_color(rgb(p.muted)).bg(rgb(p.panel2)))
                .active(|style| style.opacity(0.85))
                .child(icon_tile(page.icon(), 42.0, p))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(page.label()),
                        )
                        .child(
                            div()
                                .mt(px(4.0))
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(rgb(p.muted))
                                .child(page_state(app, page)),
                        ),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_settings_page(page, cx)))
                .pad_focus_ring(16.0)
                .with_animation(
                    SharedString::from(format!(
                        "settings-tile-in-{}-{}",
                        page.id(),
                        app.page_anim_seq.get()
                    )),
                    widgets::stagger_animation(index),
                    |el, t| el.opacity(t).top(px(12.0 * (1.0 - t))),
                ),
        );
    }

    let current = normalize_theme(&app.shell.theme_pref);
    let mut themes = div().mt(px(12.0)).flex().flex_wrap().gap(px(8.0));
    let across = (width / 180.0).floor().max(1.0);
    let card_width = ((width - 8.0 * (across - 1.0)) / across - 1.0).floor();
    for (id, name) in THEME_OPTIONS {
        themes = themes.child(theme_card(
            id,
            name,
            current == id,
            system_dark,
            card_width,
            p,
            cx,
        ));
    }
    div().flex().flex_col().child(banner).child(tiles).child(
        div()
            .mt(px(24.0))
            .child(widgets::eyebrow("PICK A LOOK", p))
            .child(themes),
    )
}

fn search_results(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let found = find_settings(&app.settings_search);
    if found.is_empty() {
        return widgets::empty_state(
            "icons/search.svg",
            "No setting matches",
            "Try another word, such as folder, theme or backup.",
            p,
        );
    }
    let mut list = div().flex().flex_col().gap(px(8.0));
    for (index, (title, page)) in found.into_iter().enumerate() {
        list = list.child(
            div()
                .id(SharedString::from(format!("settings-found-{index}")))
                .role(Role::Button)
                .aria_label(title)
                .cursor_pointer()
                .px(px(16.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .rounded(px(16.0))
                .bg(rgb(p.panel))
                .map(|tile| widgets::raised(tile, p))
                .hover(|style| style.border_color(rgb(p.muted)))
                .child(icon_tile(page.icon(), 32.0, p))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .child(widgets::meta_text(page.label(), p))
                .on_click(cx.listener(move |this, _, _, cx| this.open_settings_page(page, cx)))
                .pad_focus_ring(16.0),
        );
    }
    list
}

pub fn render(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    system_dark: bool,
) -> AnyElement {
    let current = app.shell.settings_page;
    let searching = !app.settings_search.trim().is_empty();

    let mut nav = div()
        .id("settings-menu")
        .flex_none()
        .w(px(228.0))
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .border_r_1()
        .border_color(rgb(p.line))
        .p(px(16.0))
        .child(search_box(app, p, cx).mb(px(8.0)))
        .child(nav_item(
            SettingsPage::Home,
            !searching && current == SettingsPage::Home,
            p,
            cx,
        ));
    for (heading, pages) in GROUPS {
        nav = nav.child(
            div()
                .mt(px(12.0))
                .mb(px(4.0))
                .px(px(12.0))
                .child(widgets::eyebrow(heading, p)),
        );
        for page in pages {
            nav = nav.child(nav_item(*page, !searching && *page == current, p, cx));
        }
    }

    let body = if searching {
        search_results(app, p, cx)
    } else {
        match current {
            SettingsPage::Home => page_home(app, p, cx, system_dark),
            SettingsPage::General => page_general(app, p, cx),
            SettingsPage::Appearance => page_appearance(app, p, cx, system_dark),
            SettingsPage::Accessibility => page_accessibility(app, p, cx),
            SettingsPage::Updates => page_updates(app, p, cx),
            SettingsPage::Runtime => page_runtime(app, p, cx),
            SettingsPage::Cache => page_cache(app, p, cx),
            SettingsPage::Saves => page_saves(app, p, cx),
            SettingsPage::Statistics => page_statistics(app, p, cx),
            SettingsPage::Advanced => page_advanced(app, p, cx),
        }
    };
    let home = !searching && current == SettingsPage::Home;
    let (title, subtitle) = if searching {
        ("Search", "Settings that match what you typed.")
    } else {
        page_heading(current)
    };
    let heading = div()
        .mb(px(16.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(icon_tile(
            if searching {
                "icons/search.svg"
            } else {
                current.icon()
            },
            46.0,
            p,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .child(help(subtitle, p)),
        );
    let view = if searching { "search" } else { current.id() };
    let content = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .id(SharedString::from(format!("settings-scroll-{view}")))
        .overflow_y_scroll()
        .px(px(24.0))
        .py(px(24.0))
        .child(
            div()
                .max_w(px(if home { 1080.0 } else { 820.0 }))
                .flex()
                .flex_col()
                .when(!home, |this| this.child(heading))
                .child(body)
                .with_animation(
                    SharedString::from(format!("settings-in-{view}")),
                    widgets::stagger_animation(0),
                    move |el, t| {
                        // The first page moves its tiles one by one, so it only fades.
                        let way = if home { 0.0 } else { 12.0 };
                        el.opacity(t).top(px(way * (1.0 - t)))
                    },
                ),
        );

    div()
        .size_full()
        .flex()
        .child(nav)
        .child(content)
        .into_any_element()
}

fn is_drive_root(path: &std::path::Path) -> bool {
    !path
        .components()
        .any(|component| matches!(component, std::path::Component::Normal(_)))
}

fn volume_root_of(path: &std::path::Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, PathBuf};
        let mut root = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => root.push(prefix.as_os_str()),
                Component::RootDir => {
                    root.push("\\");
                    break;
                }
                _ => break,
            }
        }
        if root.as_os_str().is_empty() {
            PathBuf::from("\\")
        } else {
            root
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        std::path::PathBuf::from("/")
    }
}

#[cfg(unix)]
fn nearest_existing(path: &std::path::Path) -> std::path::PathBuf {
    let mut current = path.to_path_buf();
    loop {
        if std::fs::metadata(&current).is_ok() {
            return current;
        }
        match current.parent() {
            Some(parent) if parent != current && !parent.as_os_str().is_empty() => {
                current = parent.to_path_buf();
            }
            _ => return current,
        }
    }
}

#[cfg(unix)]
fn same_volume(first: &std::path::Path, second: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (
        std::fs::metadata(nearest_existing(first)),
        std::fs::metadata(nearest_existing(second)),
    ) {
        (Ok(a), Ok(b)) => a.dev() == b.dev(),
        _ => true,
    }
}

#[cfg(windows)]
fn same_volume(first: &std::path::Path, second: &std::path::Path) -> bool {
    let root = |path: &std::path::Path| {
        path.components()
            .next()
            .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    let left = root(first);
    !left.is_empty() && left == root(second)
}

#[cfg(not(any(unix, windows)))]
fn same_volume(_first: &std::path::Path, _second: &std::path::Path) -> bool {
    true
}
