use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb, svg};

use super::super::app::LauncherApp;
use super::super::palette::{Palette, THEME_OPTIONS, palette};
use super::super::state::SettingsPage;
use super::super::widgets;
use vl_core::theme::normalize_theme;

fn help(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .text_size(px(11.0))
        .line_height(px(16.0))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn card(p: &Palette) -> Div {
    widgets::panel_card(p, 12.0).p(px(16.0)).flex().flex_col()
}

fn card_title(title: &'static str, p: &Palette) -> Div {
    div()
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .child(title)
}

fn toggle_row(label: impl Into<SharedString>, desc: &'static str, on: bool, p: &Palette) -> Div {
    let mut text_col = div().flex_1().min_w(px(0.0)).flex().flex_col().child(
        div()
            .text_size(px(13.0))
            .text_color(rgb(p.text))
            .child(label.into()),
    );
    if !desc.is_empty() {
        text_col = text_col.child(
            div()
                .mt(px(2.0))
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
        .py(px(6.0))
        .child(text_col)
        .child(widgets::switch(on, p))
}

fn segment(label: &'static str, active: bool, p: &Palette) -> Div {
    div()
        .px(px(13.0))
        .py(px(4.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(if active {
            rgb(p.line)
        } else {
            gpui::rgba(0x00000000)
        })
        .bg(if active {
            rgb(p.panel2)
        } else {
            gpui::rgba(0x00000000)
        })
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if active { p.text } else { p.muted }))
        .child(label)
}

fn segment_row(labels: &[(&'static str, bool)], p: &Palette) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .self_start()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.play_card));
    for (label, active) in labels {
        row = row.child(segment(label, *active, p));
    }
    row
}

fn path_box(path: String, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(7.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(rgb(p.line))
        .font_family(super::super::fonts::mono())
        .text_size(px(11.0))
        .text_color(rgb(p.muted))
        .truncate()
        .child(path)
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
                .mb(px(5.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(row)
        .child(div().mt(px(4.0)).child(help(note, p)))
}

fn hw_row(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .flex()
        .items_start()
        .py(px(2.5))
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
                .text_size(px(12.0))
                .text_color(rgb(p.text))
                .child(value),
        )
}

fn theme_card(
    id: &'static str,
    name: &'static str,
    selected: bool,
    system_dark: bool,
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
        .w(px(171.0))
        .flex()
        .flex_col()
        .rounded(px(10.0))
        .overflow_hidden()
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(if selected { rgb(p.accent) } else { rgb(p.line) })
        .hover(|style| style.border_color(rgb(p.accent)))
        .active(|style| style.opacity(0.85))
        .child(
            div()
                .w_full()
                .h(px(62.0))
                .bg(rgb(preview.window))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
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
                        .gap(px(5.0))
                        .child(
                            div()
                                .w(px(34.0))
                                .h_full()
                                .rounded(px(4.0))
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
                                        .rounded(px(4.0))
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
                .px(px(10.0))
                .py(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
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
        this.shell.set_theme_pref(&pref);
        cx.notify();
    }))
}

fn page_general(app: &LauncherApp, p: &Palette) -> Div {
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

    let folders = card(p)
        .child(card_title("Folders", p))
        .child(div().h(px(10.0)))
        .child(folder_row(
            "GAME FOLDER",
            game,
            "GTA VI's folder is only ever read; the launcher never changes game files.",
            Some(
                div()
                    .child(widgets::secondary_button_sized(
                        "set-game-folder",
                        "Change",
                        p,
                        11.5,
                        12.0,
                        5.0,
                    ))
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
                    .gap(px(6.0))
                    .child(widgets::secondary_button_sized(
                        "set-ports-folder",
                        "Change",
                        p,
                        11.5,
                        12.0,
                        5.0,
                    ))
                    .child(widgets::ghost_button_sized(
                        "open-ports-folder",
                        "Open",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    ))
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
                    .gap(px(6.0))
                    .child(widgets::secondary_button_sized(
                        "set-output-folder",
                        "Change",
                        p,
                        11.5,
                        12.0,
                        5.0,
                    ))
                    .child(widgets::ghost_button_sized(
                        "open-output-folder",
                        "Open",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    ))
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
                    .gap(px(6.0))
                    .child(widgets::secondary_button_sized(
                        "set-cache-folder",
                        "Change",
                        p,
                        11.5,
                        12.0,
                        5.0,
                    ))
                    .child(widgets::ghost_button_sized(
                        "reset-cache-folder",
                        "Default",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    ))
                    .child(widgets::ghost_button_sized(
                        "open-cache-folder",
                        "Open",
                        p,
                        11.5,
                        10.0,
                        5.0,
                    ))
                    .into_any_element(),
            ),
            p,
        ));

    let opens_on = card(p)
        .child(card_title("Opens on", p))
        .child(div().h(px(10.0)))
        .child(segment_row(
            &[("Play", !start_ports), ("Ports", start_ports)],
            p,
        ))
        .child(div().mt(px(10.0)).child(help(
            "Play opens with the last port or a recommendation. Ports opens on the list.",
            p,
        )));

    let port_starts = card(p)
        .child(card_title("When a port starts", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Minimise the launcher when a port starts",
            "",
            settings.boolean("minimiseOnLaunch", false),
            p,
        ))
        .child(toggle_row(
            "Show the console window while a port runs",
            "",
            settings.boolean("showConsole", true),
            p,
        ))
        .child(toggle_row(
            "Notify me when a new port looks strong on this PC",
            "Only for ports that fit your graphics card and run at a usable frame rate.",
            settings.boolean("notifyNewPorts", true),
            p,
        ))
        .child(toggle_row(
            "Keep running in the tray when I close the window",
            "Updates keep checking while it is closed. Open it from the tray icon, or Exit there.",
            settings.boolean("keepInTray", false),
            p,
        ));

    let privacy = card(p)
        .child(card_title("Privacy", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Share anonymous counts and reviews with the Vice Board",
            "CPU, RAM and GPU, the port, and how it ran. No name, no account, no address. Details on the board's privacy page.",
            share,
            p,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(folders)
        .child(opens_on)
        .child(port_starts)
        .child(privacy)
}

fn page_appearance(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    system_dark: bool,
) -> Div {
    let current = normalize_theme(&app.shell.theme_pref);
    let mut cards = div().flex().flex_wrap().gap(px(10.0)).pt(px(4.0));
    for (id, name) in THEME_OPTIONS {
        let selected = current == id;
        cards = cards.child(theme_card(id, name, selected, system_dark, p, cx));
    }
    let current_name = THEME_OPTIONS
        .iter()
        .find(|(id, _)| *id == current)
        .map(|(_, name)| *name)
        .unwrap_or("Dark");
    let theme = card(p).child(card_title("Theme", p)).child(cards).child(
        div().mt(px(10.0)).child(help(
            format!(
                "{current_name}. Dark, Light and System follow the desktop; five extra palettes are built in: Nord, Tokyo Night, Catppuccin Mocha, Gruvbox Dark and Ros\u{00e9} Pine Dawn."
            ),
            p,
        )),
    );

    let motion = card(p)
        .child(card_title("Motion", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Reduce motion",
            "Turns off tab and page transition animations.",
            app.snapshot.settings.reduce_motion(),
            p,
        ));

    let winter = card(p)
        .child(card_title("Winter", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Christmas decorations",
            "Santa hat, lights and snowflakes. Automatically off from January 2; this setting returns on November 15.",
            app.snapshot.settings.christmas_decorations(),
            p,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(theme)
        .child(motion)
        .child(winter)
}

fn page_updates(app: &LauncherApp, p: &Palette) -> Div {
    let settings = &app.snapshot.settings;
    let interval = settings.integer("checkIntervalMinutes", 60);
    let intervals = [
        ("Never", 0_i64),
        ("15 min", 15),
        ("30 min", 30),
        ("1 h", 60),
        ("3 h", 180),
        ("6 h", 360),
    ];
    let labels: Vec<(&'static str, bool)> = intervals
        .iter()
        .map(|(label, minutes)| (*label, *minutes == interval))
        .collect();
    let last_checked = settings
        .string("lastCheckUtc")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "Not checked yet.".to_owned());

    card(p)
        .child(
            div()
                .mb(px(6.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("CHECK FOR UPDATES"),
        )
        .child(segment_row(&labels, p))
        .child(div().h(px(10.0)))
        .child(toggle_row(
            "Check when the launcher starts",
            "",
            settings.boolean("checkOnStart", true),
            p,
        ))
        .child(toggle_row(
            "Update installed ports automatically",
            "",
            settings.boolean("autoUpdatePorts", false),
            p,
        ))
        .child(toggle_row(
            "Install ViceLauncher updates automatically",
            "Automatic app updates download, install and restart in one step. Both are off by default.",
            settings.boolean("autoUpdateApp", false),
            p,
        ))
        .child(
            div()
                .mt(px(10.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(widgets::secondary_icon_button_sized(
                    "updates-check-now",
                    "icons/refresh.svg",
                    "Check now",
                    p,
                    12.5,
                    12.0,
                    6.0,
                ))
                .child(help(format!("Last checked: {last_checked}"), p)),
        )
}

fn page_runtime(app: &LauncherApp, p: &Palette) -> Div {
    let settings = &app.snapshot.settings;
    let gpu_choice = settings
        .string("gpuAdapter")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("Automatic - the best card here")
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
                .mb(px(5.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("GRAPHICS CARD"),
        )
        .child(div().self_start().child(widgets::field_box(
            gpu_choice,
            420.0,
            true,
            p,
        )))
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

    let dependencies = card(p)
        .child(card_title("Dependencies", p))
        .child(div().h(px(8.0)))
        .child(help(
            "An install can ask for Git, Rust or the Microsoft Visual C++ runtime. The launcher checks them when an install starts, and can fetch the ones it is allowed to install.",
            p,
        ))
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(widgets::secondary_icon_button_sized(
                    "runtime-check-again",
                    "icons/check.svg",
                    "Check again",
                    p,
                    12.5,
                    12.0,
                    6.0,
                ))
                .child(widgets::ghost_icon_button(
                    "runtime-packs",
                    "icons/package.svg",
                    "Runtime packs",
                    p,
                )),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(this_pc)
        .child(dependencies)
}

fn page_saves(app: &LauncherApp, p: &Palette) -> Div {
    let settings = &app.snapshot.settings;
    let keep = settings.integer("autoSaveKeep", 5);

    card(p)
        .child(card_title("Automatic backups", p))
        .child(div().h(px(6.0)))
        .child(toggle_row(
            "Back up saves automatically",
            "A zip of the port's saves folder, made without asking. It appears in the port's save manager, where you can restore, export or delete it.",
            settings.boolean("autoSaveBackups", true),
            p,
        ))
        .child(
            div().ml(px(22.0)).child(toggle_row(
                "Before each Play",
                "The state you started from, so a crash or a bad save cannot lose it.",
                settings.boolean("autoSaveBefore", true),
                p,
            )),
        )
        .child(
            div().ml(px(22.0)).child(toggle_row(
                "After each session",
                "The state you finished with. Off by default, because a session that corrupts its own saves would replace a good backup after a while.",
                settings.boolean("autoSaveAfter", false),
                p,
            )),
        )
        .child(
            div()
                .ml(px(22.0))
                .mt(px(6.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .mb(px(5.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.muted))
                        .child("KEEP THE LAST"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(widgets::field_box(keep.to_string(), 90.0, true, p))
                        .child(help("backups per port", p)),
                ),
        )
        .child(
            div().ml(px(22.0)).mt(px(12.0)).child(help(
                "Whatever the switches say, a port's saves are backed up once more automatically before that port is updated or reinstalled.",
                p,
            )),
        )
}

fn page_statistics(app: &LauncherApp, p: &Palette) -> Div {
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

    let recording = card(p)
        .child(card_title("Recording", p))
        .child(div().h(px(6.0)))
        .child(toggle_row(
            "Keep a report of every play session",
            "The average, median, 5% and 1% lows, the time in each frame-rate band, peak memory and what the build itself reported. The first two minutes are left out of the figures. The last 20 sessions per port stay on this PC.",
            settings.boolean("sessionReports", true),
            p,
        ))
        .child(toggle_row(
            "Sample CPU, RAM and VRAM during a session",
            "Every five seconds, without a package. Their peaks and the CPU average go in the report.",
            settings.boolean("sessionSystem", true),
            p,
        ))
        .child(toggle_row(
            "Take screenshots while a port runs",
            "At 960 pixels wide, kept on this PC with the report. When you share a report you pick which of them go with it, up to five.",
            settings.boolean("sessionScreenshots", true),
            p,
        ))
        .child(
            div()
                .mt(px(4.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(help("One every", p))
                .child(widgets::field_box(minutes_text, 70.0, false, p))
                .child(help("minutes", p)),
        )
        .child(
            div().mt(px(6.0)).child(help(
                "Decimals work: 0.5 is every 30 seconds. At most 60 stay per session, so a very short interval stops at the sixtieth.",
                p,
            )),
        );

    let sharing = card(p)
        .child(card_title("Sharing", p))
        .child(div().h(px(8.0)))
        .child(help(
            "Every report has a Share button in the Statistics tab. Port reports are anonymous only: with the switch above off, Share offers to turn it on first. The share window lists the version, GPU, CPU, RAM and playtime that go with it, and lets you tick up to five of the session's screenshots. The rest stay here, and a report is only sent when you press Share.",
            p,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(recording)
        .child(sharing)
}

fn page_advanced(app: &LauncherApp, p: &Palette) -> Div {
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
        "A https:// proxy address is not supported. Use http://host:port; one HTTP proxy carries HTTPS sites too."
    } else {
        "Enter the proxy address, for example http://127.0.0.1:8080."
    };
    let proxy_field = if proxy_url.is_empty() {
        "System proxy".to_owned()
    } else {
        proxy_url
    };
    let mcp_on = settings.boolean("mcpEnabled", false);
    let raw_port = settings.integer("mcpPort", 8765);
    let mcp_port = if (1024..=65535).contains(&raw_port) {
        raw_port
    } else {
        8765
    };
    let mcp_url = format!("http://127.0.0.1:{mcp_port}/mcp");
    let mcp_hint = if mcp_on {
        format!("On. Listening on 127.0.0.1:{mcp_port}.")
    } else {
        "Off. Nothing is listening.".to_owned()
    };
    let logs = local_root.join("logs").display().to_string();

    let proxy = card(p)
        .child(card_title("Network proxy", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Use a proxy for the launcher's HTTP and HTTPS traffic",
            "",
            proxy_on,
            p,
        ))
        .child(
            div()
                .ml(px(22.0))
                .mt(px(4.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(help("Address", p))
                .child(widgets::field_box(proxy_field, 320.0, false, p)),
        )
        .child(div().ml(px(22.0)).mt(px(6.0)).child(help(proxy_hint, p)))
        .child(
            div().ml(px(22.0)).mt(px(4.0)).child(help(
                "Use http://host:port. One HTTP proxy carries HTTPS sites too. Credentials can be in the address: http://user:pass@host:port. Left off, the system proxy is used as before.",
                p,
            )),
        );

    let mcp = card(p)
        .child(card_title("MCP control (Claude, OpenCode)", p))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Allow Claude / OpenCode to control ViceLauncher over a local MCP server",
            "",
            mcp_on,
            p,
        ))
        .child(
            div()
                .ml(px(22.0))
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
                .child(widgets::ghost_icon_button(
                    "mcp-copy-prompt",
                    "icons/star.svg",
                    "Copy prompt",
                    p,
                )),
        )
        .child(div().ml(px(22.0)).mt(px(6.0)).child(help(mcp_hint, p)))
        .child(
            div().ml(px(22.0)).mt(px(4.0)).child(help(
                "The server listens on 127.0.0.1 only and stops when this is switched off or the launcher closes. Copy prompt gives Claude Code and OpenCode ready-to-paste configs and explains the port, console, log, install, repair and settings tools.",
                p,
            )),
        );

    let sources = card(p)
        .child(card_title("Port source", p))
        .child(div().h(px(8.0)))
        .child(help(
            "Ports come from PortWatch (portwatch-vi.xyz): its tracker and Lab data files are read directly and refreshed automatically.",
            p,
        ))
        .child(div().h(px(4.0)))
        .child(toggle_row(
            "Show old PortWatch / legacy ports",
            "Old ports from before the PortWatch switch. Installed ports always stay in the list, even with this off.",
            settings.boolean("legacyPortsEnabled", false),
            p,
        ))
        .child(toggle_row(
            "Remove all outdated Build Watch ports",
            "Hides every Build Watch-only port, including old runner entries not on PortWatch. Installed ports always stay in the list. When PortWatch and Build Watch list the same port, PortWatch wins.",
            settings.boolean("hideBuildwatchPorts", false),
            p,
        ));

    let logs_card = card(p)
        .child(card_title("Debug logs", p))
        .child(div().h(px(8.0)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(path_box(logs, p))
                .child(widgets::ghost_icon_button(
                    "open-logs-folder",
                    "icons/folder.svg",
                    "Open",
                    p,
                )),
        )
        .child(div().mt(px(6.0)).child(help(
            "One file per launch with app, system, port and error output. The last five are kept.",
            p,
        )));

    let about = card(p)
        .child(card_title("About", p))
        .child(div().h(px(6.0)))
        .child(help(
            format!(
                "ViceLauncher {} - {}",
                env!("CARGO_PKG_VERSION"),
                local_root.display()
            ),
            p,
        ))
        .child(
            div().mt(px(6.0)).child(help(
                "Five tabs: Play, Ports, Mods, Statistics and Settings. The Mods tab is the built-in mod manager: browse PortWatch's catalogue, add, update, repair or remove mods per port, add your own mod file, and launch with or without mods.",
                p,
            )),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(proxy)
        .child(mcp)
        .child(sources)
        .child(logs_card)
        .child(about)
}

fn page_heading(page: SettingsPage) -> (&'static str, &'static str) {
    match page {
        SettingsPage::General => (
            "General",
            "The folders and what happens when you press Play.",
        ),
        SettingsPage::Appearance => ("Appearance", "Themes, motion and seasonal decorations."),
        SettingsPage::Updates => (
            "Updates",
            "When the launcher looks for newer builds, and whether it installs them.",
        ),
        SettingsPage::Runtime => (
            "Runtime",
            "The card the fit score is worked out for, and the tools an install needs.",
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

pub fn render(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    system_dark: bool,
) -> AnyElement {
    let current = app.shell.settings_page;

    let mut nav = div()
        .w(px(176.0))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(rgb(p.line))
        .p(px(10.0))
        .child(
            div()
                .px(px(8.0))
                .py(px(8.0))
                .child(widgets::eyebrow("SETTINGS", p)),
        );
    for page in SettingsPage::ALL {
        let active = page == current;
        nav = nav.child(
            div()
                .id(SharedString::from(format!("settings-nav-{}", page.id())))
                .role(Role::Button)
                .aria_label(page.label())
                .cursor_pointer()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(7.0))
                .bg(rgb(if active { p.panel2 } else { p.window }))
                .border_1()
                .border_color(rgb(if active { p.line } else { p.window }))
                .text_size(px(13.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if active { p.text } else { p.tab }))
                .hover(|style| style.bg(rgb(p.panel2)))
                .active(|style| style.opacity(0.8))
                .child(page.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.shell.select_settings_page(page);
                    cx.notify();
                })),
        );
    }

    let body = match current {
        SettingsPage::General => page_general(app, p),
        SettingsPage::Appearance => page_appearance(app, p, cx, system_dark),
        SettingsPage::Updates => page_updates(app, p),
        SettingsPage::Runtime => page_runtime(app, p),
        SettingsPage::Saves => page_saves(app, p),
        SettingsPage::Statistics => page_statistics(app, p),
        SettingsPage::Advanced => page_advanced(app, p),
    };
    let (title, subtitle) = page_heading(current);

    let content = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .id(SharedString::from(format!(
            "settings-scroll-{}",
            current.id()
        )))
        .overflow_y_scroll()
        .p(px(22.0))
        .child(
            div()
                .max_w(px(760.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .child(div().mt(px(2.0)).child(help(subtitle, p)))
                .child(div().mt(px(14.0)).child(body)),
        );

    div()
        .size_full()
        .flex()
        .child(nav)
        .child(content)
        .into_any_element()
}
