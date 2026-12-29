//! One port's tools as plain lines: what each one does, and a button. Lines sit in cards named
//! after what the person wants to get done.
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, div, px, rgb, svg};

use super::actions::{DialogAction, DialogState};
use super::app::LauncherApp;
use super::options::Page;
use super::palette::Palette;
use super::palette_extra::extra;
use super::port_screen::{self, Part, card, line};
use super::widgets;
use vl_services::progress::{RefreshKind, Reporter};

/// Two columns from this window width on.
const WIDE: f32 = 1040.0;

fn group(icon: &'static str, color: u32, title: &'static str, lines: Vec<Div>, p: &Palette) -> Div {
    card(p)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(16.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(
                    svg()
                        .flex_none()
                        .path(icon)
                        .size(px(16.0))
                        .text_color(rgb(color)),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                ),
        )
        .children(lines)
}

type Click = Box<dyn Fn(&mut LauncherApp, &mut gpui::Window, &mut Context<LauncherApp>)>;

/// The button at the end of a line; without `on_click` it is greyed out.
fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    on_click: Option<Click>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let button = widgets::secondary_button_sized(id, label, p, 13.0, 12.0, 4.0)
        .min_w(px(88.0))
        .flex_none();
    match on_click {
        Some(click) => button
            .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
            .pad_focus(),
        None => widgets::disabled(button),
    }
}

fn when(on: bool, click: Click) -> Option<Click> {
    on.then_some(click)
}

impl LauncherApp {
    /// Opens a folder in the file manager, making it first when it is not there yet.
    fn open_tool_folder(&mut self, dir: &std::path::Path, cx: &mut Context<Self>) {
        let _ = std::fs::create_dir_all(dir);
        self.open_tool_path(dir, cx);
    }

    fn open_tool_path(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        match vl_platform::open_path(path) {
            Ok(()) => self.set_status(format!("Opened {}", path.display()), true, cx),
            Err(error) => {
                self.show_info("Could not open it", error);
                cx.notify();
            }
        }
    }

    fn open_latest_log(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let dir = vl_services::store::logs_dir(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
        );
        let latest = std::fs::read_dir(&dir).ok().and_then(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
                .max_by_key(|(time, _)| *time)
                .map(|(_, path)| path)
        });
        match latest {
            Some(path) => self.open_tool_path(&path, cx),
            None => {
                self.show_info("No logs yet", "This port has not written a log yet.");
                cx.notify();
            }
        }
    }

    fn import_saves_from(
        &mut self,
        port_id: &str,
        source: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let id = port_id.to_owned();
        self.start_task(
            "tools",
            "Importing saves",
            None,
            RefreshKind::Saves,
            cx,
            move |reporter| {
                vl_services::saves_ops::import_saves(
                    &root, &settings, &catalog, &id, &source, reporter,
                )
            },
        );
    }

    /// Runs one of the installer's jobs on this port, off the UI thread.
    fn recipe_task(
        &mut self,
        label: &'static str,
        port_id: &str,
        cx: &mut Context<Self>,
        job: fn(
            &std::path::Path,
            &vl_core::settings::Settings,
            &str,
            &vl_core::recipe::Recipe,
            &Reporter,
        ) -> Result<String, String>,
    ) {
        let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
        else {
            self.show_info(
                "This port has no tools",
                "ViceLauncher has no setup details for this port yet.",
            );
            cx.notify();
            return;
        };
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let id = port_id.to_owned();
        self.start_task(
            "tools",
            label,
            None,
            RefreshKind::Ports,
            cx,
            move |reporter| job(&root, &settings, &id, &recipe, reporter),
        );
    }

    fn freeze_port(&mut self, port_id: &str, freeze: bool, cx: &mut Context<Self>) {
        let state = vl_services::store::load_state(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
        );
        let Some(pid) = state.get("pid").and_then(|value| value.as_u64()) else {
            self.show_info("This port is not running", "Start the port first.");
            cx.notify();
            return;
        };
        let done = if freeze {
            vl_platform::suspend_process(pid as u32)
        } else {
            vl_platform::resume_process(pid as u32)
        };
        match done {
            Ok(()) => self.set_status(
                if freeze {
                    "The game is frozen. Press Continue to go on."
                } else {
                    "The game goes on."
                },
                true,
                cx,
            ),
            Err(error) => {
                self.show_info(
                    if freeze {
                        "Could not freeze the game"
                    } else {
                        "Could not continue the game"
                    },
                    error,
                );
                cx.notify();
            }
        }
    }

    fn open_console_or_explain(&mut self, cx: &mut Context<Self>) {
        if !self.snapshot.settings.boolean("showConsole", true) {
            self.show_info(
                "The console is turned off",
                "Turn on the console window under Settings, General.",
            );
        } else if vl_services::console::snapshot().is_some() {
            self.open_console(true, cx);
        } else {
            self.show_info(
                "Nothing to show yet",
                "The console shows what a port prints while it runs. Start a port first.",
            );
        }
        cx.notify();
    }

    fn clear_repo_override(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let mut map = self
            .snapshot
            .settings
            .raw("repoOverrides")
            .and_then(|value| value.as_object())
            .cloned()
            .unwrap_or_default();
        map.retain(|key, _| !key.eq_ignore_ascii_case(port_id));
        match vl_services::store::set_setting(
            &self.snapshot.local_root,
            "repoOverrides",
            serde_json::Value::Object(map),
        ) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.reload_tools();
                self.reload_ports();
                self.set_status("Back to the original link", true, cx);
            }
            Err(error) => {
                self.show_info("Could not save", error.to_string());
                cx.notify();
            }
        }
    }
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(tools) = app.tools.clone() else {
        return div().into_any_element();
    };
    let id = tools.port_id.clone();
    let (root, settings) = (&app.snapshot.local_root, &app.snapshot.settings);
    let state = vl_services::store::load_state(root, settings, &id);
    let phase = state
        .get("phase")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let installed = ["ready", "running", "stopped", "installed"]
        .iter()
        .any(|known| phase.eq_ignore_ascii_case(known));
    // Another ViceLauncher, or this one before a restart, may have started it.
    let running = vl_services::install::is_running(&id)
        || (tools.running && phase.eq_ignore_ascii_case("running"));
    let save_dir = vl_services::saves_ops::save_dir(root, settings, &app.snapshot.catalog, &id);
    let logs_dir = vl_services::store::logs_dir(root, settings, &id);
    let reports_dir = vl_services::store::reports_dir(root, settings);
    let exports_dir = vl_services::store::save_exports_dir(root, settings);
    let build = tools.installed_ref.trim().to_owned();
    let in_steam = app.steam.has(Some(&id));
    let ink = widgets::chart_ink(p);
    let ex = extra(p.id);
    const FIRST: &str = "Install this port first.";
    let need = |text: &str| -> String {
        if installed {
            text.to_owned()
        } else {
            FIRST.to_owned()
        }
    };

    // ---- while it runs ----
    let live = running.then(|| {
        let (freeze, go_on, stop) = (id.clone(), id.clone(), id.clone());
        group(
            "icons/play.svg",
            p.success,
            "Running now",
            vec![
                line(
                    "Freeze the game",
                    "Holds the game where it is, so the PC has room for something else.",
                    true,
                    p,
                )
                .child(button(
                    "tools-pause",
                    "Freeze",
                    Some(Box::new(move |this, _, cx| {
                        this.freeze_port(&freeze, true, cx);
                    })),
                    p,
                    cx,
                ))
                .child(button(
                    "tools-resume",
                    "Continue",
                    Some(Box::new(move |this, _, cx| {
                        this.freeze_port(&go_on, false, cx);
                    })),
                    p,
                    cx,
                )),
                line(
                    "Close the game",
                    "Ends it at once. Anything not saved in the game is lost.",
                    false,
                    p,
                )
                .child(
                    widgets::danger_icon_button("tools-stop", "icons/stop.svg", "Close it", p)
                        .flex_none()
                        .on_click(cx.listener(move |this, _, _, cx| this.stop_port(&stop, cx)))
                        .pad_focus(),
                ),
            ],
            p,
        )
    });

    // ---- fix and update ----
    let (check, update) = (id.clone(), id.clone());
    let mut version = line(
        "Version",
        if !installed {
            FIRST.to_owned()
        } else {
            let have = if build.is_empty() {
                "Installed".to_owned()
            } else {
                format!("You have {}", vl_services::updater::short(&build))
            };
            if tools.update_available {
                format!("{have}. Version {} is out.", tools.latest)
            } else if tools.latest.trim().is_empty() {
                format!("{have}. Not checked for a newer one yet.")
            } else {
                format!("{have}. That is the newest.")
            }
        },
        true,
        p,
    );
    version = if tools.update_available && installed {
        version.child(button(
            "tools-update",
            "Update",
            Some(Box::new(move |this, _, cx| this.update_now(&update, cx))),
            p,
            cx,
        ))
    } else {
        version.child(button(
            "tools-check",
            "Check",
            when(
                installed,
                Box::new(move |this, _, cx| this.check_port_update_action(&check, cx)),
            ),
            p,
            cx,
        ))
    };
    let (repair, shaders, log) = (id.clone(), id.clone(), id.clone());
    let missing: Vec<&str> = tools
        .runtimes
        .iter()
        .filter(|(_, there)| !there)
        .map(|(path, _)| path.as_str())
        .collect();
    let runtimes = match (tools.runtimes.len(), missing.len()) {
        (0, _) => "This port brings its own files, or gets them by itself.".to_owned(),
        (all, 0) => format!("DLSS, FSR, Direct3D and the like. All {all} files are there."),
        (_, few @ 1..=3) => format!(
            "{} missing: {}",
            vl_core::count_text(few, "file"),
            missing.join(", ")
        ),
        (_, many) => format!(
            "{many} files missing: {} and {} more",
            missing[..2].join(", "),
            many - 2
        ),
    };
    let check_runtimes = id.clone();
    let fix = group(
        "icons/wrench.svg",
        ink,
        "Fix and update",
        vec![
            version,
            line(
                "Repair game files",
                need("Puts back missing links to your game files. Try this when a port will not start."),
                false,
                p,
            )
            .child(button(
                "tools-repair",
                "Repair",
                when(
                    installed,
                    Box::new(move |this, _, cx| {
                        this.recipe_task(
                            "Repairing links",
                            &repair,
                            cx,
                            vl_services::install::repair_links,
                        );
                    }),
                ),
                p,
                cx,
            )),
            line("Runtime files", need(&runtimes), false, p).child(button(
                "tools-runtimes",
                if missing.is_empty() { "Check" } else { "Get them" },
                when(
                    installed && !tools.runtimes.is_empty(),
                    Box::new(move |this, _, cx| {
                        this.recipe_task(
                            "Checking runtime files",
                            &check_runtimes,
                            cx,
                            vl_services::install::check_runtimes,
                        );
                    }),
                ),
                p,
                cx,
            )),
            line(
                "Prepare shaders",
                need(if tools.shaders_prepared {
                    "Done for this version. Run it again after changing graphics drivers."
                } else {
                    "Not done for this version yet. It takes a while, and the game stutters less after it."
                }),
                false,
                p,
            )
            .child(button(
                "tools-shaders",
                if tools.shaders_prepared {
                    "Run again"
                } else {
                    "Prepare"
                },
                when(
                    installed,
                    Box::new(move |this, _, cx| {
                        this.recipe_task(
                            "Preparing shaders",
                            &shaders,
                            cx,
                            vl_services::install::prepare_shaders,
                        );
                    }),
                ),
                p,
                cx,
            )),
            line(
                "See what went wrong",
                if tools.logs.is_empty() {
                    "The latest log shows up here after the first start."
                } else {
                    "The latest log, or the console with what the port prints right now."
                },
                false,
                p,
            )
            .child(button(
                "tools-open-latest-log",
                "Latest log",
                when(
                    !tools.logs.is_empty(),
                    Box::new(move |this, _, cx| this.open_latest_log(&log, cx)),
                ),
                p,
                cx,
            ))
            .child(button(
                "tools-console",
                "Console",
                Some(Box::new(|this, _, cx| this.open_console_or_explain(cx))),
                p,
                cx,
            )),
        ],
        p,
    );

    // ---- saves ----
    let (manager, export, zip, folder) = (id.clone(), id.clone(), id.clone(), id.clone());
    let saves = group(
        "icons/save.svg",
        ex.chart2,
        "Saves",
        vec![
            line(
                "Save manager",
                need("Keep several saves, go back to an older one and see story progress."),
                true,
                p,
            )
            .child(button(
                "tools-save-manager",
                "Open",
                when(
                    installed,
                    Box::new(move |this, _, _| this.open_save_manager(&manager)),
                ),
                p,
                cx,
            )),
            line(
                "Copy saves out",
                "Packs this port's saves into one zip file.",
                false,
                p,
            )
            .child(button(
                "tools-export-saves",
                "Export zip",
                Some(Box::new(move |this, _, cx| {
                    let root = this.snapshot.local_root.clone();
                    let settings = this.snapshot.settings.clone();
                    let catalog = this.snapshot.catalog.clone();
                    let id = export.clone();
                    this.start_task(
                        "tools",
                        "Exporting saves",
                        None,
                        RefreshKind::None,
                        cx,
                        move |_| {
                            vl_services::saves_ops::export_saves_zip(
                                &root, &settings, &catalog, &id,
                            )
                        },
                    );
                })),
                p,
                cx,
            )),
            line(
                "Bring saves in",
                "The saves you have now are backed up first. You can also drop a zip on this window.",
                false,
                p,
            )
            .child(button(
                "tools-import-saves-zip",
                "From zip",
                Some(Box::new(move |this, _, cx| {
                    let id = zip.clone();
                    this.pick_file_then(
                        "Import saves from a zip",
                        &[("Save zip", &["zip"])],
                        cx,
                        move |this, source, cx| this.import_saves_from(&id, source, cx),
                    );
                })),
                p,
                cx,
            ))
            .child(button(
                "tools-import-saves-folder",
                "From folder",
                Some(Box::new(move |this, _, cx| {
                    let id = folder.clone();
                    this.pick_folder_then(
                        "Import saves from a folder",
                        None,
                        cx,
                        move |this, source, cx| this.import_saves_from(&id, source, cx),
                    );
                })),
                p,
                cx,
            )),
        ],
        p,
    );

    // ---- how it starts ----
    let args = tools.prefs.args.trim().to_owned();
    let env_text = tools
        .prefs
        .env
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (args_id, env_id, shader_id, presets_id) = (id.clone(), id.clone(), id.clone(), id.clone());
    let (shader_exe, shader_args) = (
        tools.prefs.shader_exe.clone(),
        tools.prefs.shader_args.clone(),
    );
    let start = group(
        "icons/sliders.svg",
        ex.chart3,
        "How it starts",
        vec![
            line(
                "Presets",
                match tools.prefs.active_preset.trim() {
                    "" => "Keep options, arguments and variables together under a name.".to_owned(),
                    name => format!("Using {name}."),
                },
                true,
                p,
            )
            .child(button(
                "tools-presets",
                "Open",
                Some(Box::new(move |this, _, cx| {
                    this.open_options(&presets_id, cx);
                    if let Some(view) = this.options_view.as_mut() {
                        view.page = Some(Page::Presets);
                    }
                })),
                p,
                cx,
            )),
            line(
                "Launch arguments",
                if args.is_empty() {
                    "Extra words passed to the port when it starts. None set.".to_owned()
                } else {
                    format!("Now: {args}")
                },
                false,
                p,
            )
            .child(button(
                "tools-edit-args",
                "Change",
                Some(Box::new(move |this, window, cx| {
                    this.open_dialog(
                        DialogState::prompt(
                            "Launch arguments",
                            "Added after the port's own arguments, unless a preset replaces them.",
                            &["Arguments"],
                            &[&args],
                            "Save",
                            DialogAction::LaunchArgs {
                                port_id: args_id.clone(),
                            },
                        ),
                        window,
                        cx,
                    );
                })),
                p,
                cx,
            )),
            line(
                "Environment variables",
                match tools.prefs.env.len() {
                    0 => "Settings some guides ask for, written as NAME=value. None set.".to_owned(),
                    1 => "1 variable set for this port.".to_owned(),
                    count => format!("{count} variables set for this port."),
                },
                false,
                p,
            )
            .child(button(
                "tools-edit-env",
                "Change",
                Some(Box::new(move |this, window, cx| {
                    let mut dialog = DialogState::prompt(
                        "Environment variables",
                        "One NAME=value on each line. Enter adds a line, Ctrl+Enter saves.",
                        &["Variables"],
                        &[&env_text],
                        "Save",
                        DialogAction::EnvVars {
                            port_id: env_id.clone(),
                        },
                    )
                    .with_multiline(&[0]);
                    if let Some(field) = dialog.fields.first_mut() {
                        field.value = env_text.clone();
                    }
                    this.open_dialog(dialog, window, cx);
                })),
                p,
                cx,
            )),
            line(
                "Shader command",
                if shader_exe.trim().is_empty() {
                    "Only for ports that do not bring their own way to prepare shaders.".to_owned()
                } else {
                    format!("Now: {} {}", shader_exe.trim(), shader_args.trim())
                },
                false,
                p,
            )
            .child(button(
                "tools-edit-shader",
                "Change",
                Some(Box::new(move |this, window, cx| {
                    this.open_dialog(
                        DialogState::prompt(
                            "Shader command",
                            "Prepare shaders runs this program when the port has no way of its own.",
                            &["Program", "Arguments"],
                            &[&shader_exe, &shader_args],
                            "Save",
                            DialogAction::ShaderCommand {
                                port_id: shader_id.clone(),
                            },
                        ),
                        window,
                        cx,
                    );
                })),
                p,
                cx,
            )),
        ],
        p,
    );

    // ---- shortcuts ----
    let (shortcut, steam) = (id.clone(), id.clone());
    let shortcuts = group(
        "icons/arrow-up-right.svg",
        ex.chart1,
        "Start it from somewhere else",
        vec![
            line(
                "Desktop shortcut",
                need("Starts this port without opening ViceLauncher first."),
                true,
                p,
            )
            .child(button(
                "tools-shortcut",
                "Create",
                when(
                    installed,
                    Box::new(move |this, _, cx| this.open_desktop_shortcut(&shortcut, cx)),
                ),
                p,
                cx,
            )),
            line(
                "Steam library",
                if in_steam {
                    "This port is in your Steam library.".to_owned()
                } else {
                    need("Shows this port in Steam with artwork. Restart Steam to see it.")
                },
                false,
                p,
            )
            .child(button(
                "tools-steam",
                if in_steam { "Take out" } else { "Add" },
                when(
                    installed || in_steam,
                    Box::new(move |this, _, cx| this.toggle_steam(Some(&steam), cx)),
                ),
                p,
                cx,
            )),
        ],
        p,
    );

    // ---- folders ----
    let port_folder = id.clone();
    let change_folder = id.clone();
    let own = vl_services::store::own_copy(settings, &id);
    let place = match &own {
        Some(own) => format!("Your own copy: {}", own.folder.display()),
        None => need("Where this port is installed."),
    };
    let can_move = vl_services::store::recipe_for_id(&app.snapshot.catalog, &id)
        .is_some_and(|recipe| vl_services::own_ports::supported(&recipe));
    let mut folders = vec![
        line("Port files", place, true, p)
            .children(can_move.then(|| {
                button(
                    "tools-own-folder",
                    if own.is_some() {
                        "Change"
                    } else {
                        "Use my copy"
                    },
                    Some(Box::new(move |this, _, cx| {
                        this.pick_port_folder(&change_folder, cx);
                    })),
                    p,
                    cx,
                )
            }))
            .child(button(
                "tools-open-port",
                "Open",
                when(
                    installed || own.is_some(),
                    Box::new(move |this, _, cx| this.open_port_folder(&port_folder, cx)),
                ),
                p,
                cx,
            )),
    ];
    for (button_id, title, dir) in [
        ("tools-open-saves", "Saves", save_dir),
        ("tools-open-logs", "Logs", logs_dir),
        ("tools-open-reports", "Session reports", reports_dir),
        ("tools-open-exports", "Exported saves", exports_dir),
    ] {
        folders.push(
            line(title, dir.display().to_string(), false, p).child(button(
                button_id,
                "Open",
                Some(Box::new(move |this, _, cx| this.open_tool_folder(&dir, cx))),
                p,
                cx,
            )),
        );
    }
    // A Mac port repairs itself, prepares its own shaders and has its options in its own app.
    let mac = vl_services::store::recipe_for_id(&app.snapshot.catalog, &id)
        .is_some_and(|recipe| vl_services::mac::is_mac_port(&recipe));
    let folders = group("icons/folder.svg", p.warn, "Folders", folders, p);

    // ---- where it comes from ----
    let custom = tools.repo_override.trim().to_owned();
    let (change, original) = (id.clone(), id.clone());
    let mut link = line(
        "Download link",
        if custom.is_empty() {
            "Uses the port's own project page. Change it when the project has moved.".to_owned()
        } else {
            format!("Now: {custom}")
        },
        true,
        p,
    );
    if !custom.is_empty() {
        link = link.child(button(
            "tools-repo-clear",
            "Use original",
            Some(Box::new(move |this, _, cx| {
                this.clear_repo_override(&original, cx);
            })),
            p,
            cx,
        ));
    }
    let source = group(
        "icons/github.svg",
        ink,
        "Where it comes from",
        vec![link.child(button(
            "tools-repo-change",
            "Change",
            Some(Box::new(move |this, window, cx| {
                this.open_dialog(
                    DialogState::prompt(
                        "Download link",
                        "The project as owner/name, or its full address. Leave it empty to use the original.",
                        &["Project"],
                        &[&custom],
                        "Save",
                        DialogAction::RepoOverride {
                            port_id: change.clone(),
                        },
                    ),
                    window,
                    cx,
                );
            })),
            p,
            cx,
        ))],
        p,
    );

    let column = |side: usize, cards: Vec<Div>| {
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .children(cards.into_iter().enumerate().map(move |(at, card)| {
                widgets::rise(card, format!("tools-in-{side}-{at}"), at * 2 + side)
            }))
    };
    let right = if mac {
        vec![folders, source]
    } else {
        vec![start, folders, source]
    };
    let content = if app.window_width.get() >= WIDE {
        let mut left: Vec<Div> = live.into_iter().collect();
        left.extend([fix, saves, shortcuts]);
        div()
            .flex()
            .items_start()
            .gap(px(16.0))
            .child(column(0, left))
            .child(column(1, right))
    } else {
        let mut all: Vec<Div> = live.into_iter().collect();
        all.extend([fix, saves]);
        // How it starts comes before the shortcuts here.
        let mut right = right;
        if !mac {
            all.push(right.remove(0));
        }
        all.push(shortcuts);
        all.extend(right);
        div().flex().child(column(0, all))
    };
    let body = div()
        .id("tools-scroll")
        .size_full()
        .overflow_y_scroll()
        .px(px(24.0))
        .py(px(20.0))
        .flex()
        .justify_center()
        .items_start()
        .child(content.w_full().max_w(px(1240.0)));

    let chip = if running {
        widgets::status_chip("Running", widgets::Tone::Success, p)
    } else if installed {
        widgets::status_chip("Installed", widgets::Tone::Success, p)
    } else {
        widgets::status_chip("Not installed", widgets::Tone::Neutral, p)
    };
    port_screen::frame(app, Part::Tools, &id, vec![chip], body, p, cx)
}
