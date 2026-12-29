//! Ports the player already has: taken over from Americas Launcher or from folders picked one by
//! one, or found by a search.
use super::pad::PadFocusExt;

use std::collections::HashSet;
use std::path::PathBuf;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb, svg};
use vl_core::count_text;
use vl_services::americas;
use vl_services::cache::human_bytes;
use vl_services::custom_import::{self, Custom, Script};
use vl_services::own_ports;
use vl_services::progress::RefreshKind;

use super::actions::{DialogAction, DialogState, PrimaryAction};
use super::app::LauncherApp;
use super::palette::Palette;
use super::palette_extra::extra;
use super::port_screen::{self, card, line};
use super::widgets::{self, Tone};

pub const IMPORT_TASK: &str = "import-americas";
const FIND_TASK: &str = "find-ports";
/// Two columns from this window width on.
const WIDE: f32 = 1040.0;

#[derive(Debug, Clone, Default)]
pub struct FindView {
    /// What Americas Launcher has; `None` while it is being read.
    americas: Option<Result<americas::Found, String>>,
    /// Its folder, when the player picked one.
    picked: Option<PathBuf>,
    /// The ports that are not ticked.
    left_out: HashSet<String>,
    /// What the search found; `None` before the first one.
    pub(super) found: Option<Vec<own_ports::Found>>,
    custom: Custom,
    /// Where the options of the custom import come from.
    options_from: String,
}

/// The folders of a custom import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Port,
    Saves,
    Cache,
}

impl FindView {
    fn ticked(&self) -> usize {
        match &self.americas {
            Some(Ok(found)) => found
                .ports
                .iter()
                .filter(|port| !self.left_out.contains(&port.port_id))
                .count(),
            _ => 0,
        }
    }
}

impl LauncherApp {
    pub fn open_find_ports(&mut self, cx: &mut Context<Self>) {
        self.leave_port_screen(cx);
        self.find_view = Some(FindView {
            found: self
                .found_ports
                .lock()
                .ok()
                .and_then(|found| (*found).clone()),
            ..FindView::default()
        });
        self.read_americas(cx);
    }

    /// Reads what Americas Launcher has, in the background: its caches can be large.
    pub(super) fn read_americas(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.find_view.as_mut() else {
            return;
        };
        let picked = view.picked.clone();
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let ids: Vec<String> = self.ports.rows.iter().map(|row| row.id.clone()).collect();
        cx.spawn(async move |this, cx| {
            let from = picked.clone();
            let mut read =
                cx.background_executor()
                    .spawn(async move {
                        americas::read(&root, &settings, &catalog, &ids, from.as_deref())
                    })
                    .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(view) = app.find_view.as_mut().filter(|view| view.picked == picked) {
                    // Ports that are taken over already need a tick to be done again.
                    if let Ok(found) = &mut read {
                        for port in &mut found.ports {
                            if let Some(row) = app.ports.find(&port.port_id) {
                                port.name = row.name.clone();
                            }
                        }
                        view.left_out = found
                            .ports
                            .iter()
                            .filter(|port| port.in_use)
                            .map(|port| port.port_id.clone())
                            .collect();
                    }
                    view.americas = Some(read);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pick_americas_folder(&mut self, cx: &mut Context<Self>) {
        let start = self
            .find_view
            .as_ref()
            .and_then(|view| view.picked.clone())
            .unwrap_or_else(vl_platform::data_home);
        self.pick_folder_then(
            "Choose the Americas Launcher folder",
            Some(start.to_string_lossy().into_owned()),
            cx,
            |this, folder, cx| {
                if let Some(view) = this.find_view.as_mut() {
                    view.picked = Some(folder);
                    view.americas = None;
                }
                this.read_americas(cx);
            },
        );
    }

    pub(super) fn import_americas(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.find_view else { return };
        let Some(Ok(found)) = &view.americas else {
            return;
        };
        let mut found = found.clone();
        found
            .ports
            .retain(|port| !view.left_out.contains(&port.port_id));
        if found.ports.is_empty() {
            return;
        }
        for port in &found.ports {
            self.leave_install_queue(&port.port_id);
        }
        let root = self.snapshot.local_root.clone();
        let mut settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        self.start_task(
            IMPORT_TASK,
            "Taking over ports from Americas Launcher",
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                let mut failed = Vec::new();
                for port in &found.ports {
                    reporter.progress(None, port.name.clone());
                    match americas::import(&root, &settings, &catalog, &found, port) {
                        Ok(changed) => settings = changed,
                        Err(error) => failed.push(format!("{}: {error}", port.name)),
                    }
                }
                let done = found.ports.len() - failed.len();
                if failed.is_empty() {
                    Ok(format!(
                        "Took over {} from Americas Launcher.",
                        count_text(done, "port")
                    ))
                } else {
                    Err(format!(
                        "Took over {}. Not taken over:\n{}",
                        count_text(done, "port"),
                        failed.join("\n")
                    ))
                }
            },
        );
    }

    fn pick_custom(&mut self, what: Pick, cx: &mut Context<Self>) {
        let start = self.find_view.as_ref().and_then(|view| {
            let custom = &view.custom;
            let own = match what {
                Pick::Port => &custom.folder,
                Pick::Saves => &custom.saves,
                Pick::Cache => &custom.cache,
            };
            own.as_ref().or(custom.folder.as_ref()).cloned()
        });
        self.pick_folder_then(
            match what {
                Pick::Port => "Choose the folder the port is in",
                Pick::Saves => "Choose the folder with its saves",
                Pick::Cache => "Choose its cache folder",
            },
            start.map(|folder| folder.to_string_lossy().into_owned()),
            cx,
            move |this, folder, cx| {
                let Some(view) = this.find_view.as_mut() else {
                    return;
                };
                let custom = &mut view.custom;
                match what {
                    Pick::Port => {
                        // What is next to the program is most likely its own.
                        custom.saves = custom_import::saves_in(&folder).or(custom.saves.take());
                        custom.cache = custom_import::cache_in(&folder).or(custom.cache.take());
                        custom.folder = Some(folder);
                    }
                    Pick::Saves => match custom_import::saves_in(&folder) {
                        Some(saves) => custom.saves = Some(saves),
                        None => this.show_info(
                            "No saves there",
                            "Pick the folder of the port's data, or the one named saves inside 7952987A. Single save files can be imported on the Saves page.",
                        ),
                    },
                    Pick::Cache => custom.cache = Some(folder),
                }
                cx.notify();
            },
        );
    }

    fn pick_custom_script(&mut self, cx: &mut Context<Self>) {
        self.pick_file_then(
            "Choose the file that starts the port",
            &[
                (
                    "Start scripts and text",
                    &["bat", "cmd", "ps1", "sh", "txt", "ini", "env"],
                ),
                ("All files", &["*"]),
            ],
            cx,
            |this, file, cx| {
                let name = file
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                this.set_custom_options(custom_import::read_script(&file), &name, cx);
            },
        );
    }

    pub(super) fn set_custom_options(
        &mut self,
        read: Result<Script, String>,
        from: &str,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(script) => {
                if let Some(view) = self.find_view.as_mut() {
                    view.custom.options = Some(script);
                    view.options_from = from.to_owned();
                }
            }
            Err(error) => self.show_info("Could not read the options", error),
        }
        cx.notify();
    }

    pub(super) fn import_custom(&mut self, cx: &mut Context<Self>) {
        let Some(custom) = self.find_view.as_ref().map(|view| view.custom.clone()) else {
            return;
        };
        self.leave_install_queue(&custom.port_id);
        let name = self
            .ports
            .find(&custom.port_id)
            .map_or(custom.port_id.clone(), |row| row.name.clone());
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        self.start_task(
            IMPORT_TASK,
            "Importing a port",
            None,
            RefreshKind::All,
            cx,
            move |_| {
                let (_, notes) = custom_import::import(&root, &settings, &catalog, &custom)?;
                if notes.is_empty() {
                    Ok(format!("Imported {name}."))
                } else {
                    Err(format!("Imported {name}, but:\n{}", notes.join("\n")))
                }
            },
        );
    }

    /// Ports that can run from a folder the player picks: id, name and where they are now.
    fn movable_ports(&self) -> Vec<(String, String, String, bool)> {
        self.ports
            .rows
            .iter()
            .filter(|row| !(cfg!(windows) && row.platform.eq_ignore_ascii_case("linux")))
            .filter(|row| vl_services::score::other_system(row).is_none())
            .filter(|row| row.recipe.as_ref().is_some_and(own_ports::supported))
            .map(|row| {
                let own = vl_services::store::own_copy(&self.snapshot.settings, &row.id);
                let place = match &own {
                    Some(own) => own.folder.display().to_string(),
                    None if row.installed => "In ViceLauncher's own folder".to_owned(),
                    None => "Not installed".to_owned(),
                };
                (row.id.clone(), row.name.clone(), place, own.is_some())
            })
            .collect()
    }
}

fn head(icon: &'static str, color: u32, title: &'static str, about: &str, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(16.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(20.0))
                .text_color(rgb(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .child(
                    div()
                        .mt(px(2.0))
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(rgb(p.muted))
                        .child(about.to_owned()),
                ),
        )
}

pub(super) fn button(
    id: impl Into<SharedString>,
    label: &'static str,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    click: impl Fn(&mut LauncherApp, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    let button = widgets::secondary_button_sized(id.into(), label, p, 13.0, 12.0, 4.0)
        .min_w(px(88.0))
        .flex_none();
    if on {
        button
            .on_click(cx.listener(move |this, _, _, cx| click(this, cx)))
            .pad_focus()
    } else {
        widgets::disabled(button)
    }
}

pub(super) fn tick(on: bool, p: &Palette) -> Div {
    div()
        .flex_none()
        .size(px(20.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(rgb(if on { p.accent } else { p.muted }))
        .when(on, |this| {
            this.bg(widgets::with_alpha(p.accent, 0x38)).child(
                svg()
                    .path("icons/check.svg")
                    .size(px(13.0))
                    .text_color(rgb(p.text)),
            )
        })
}

pub(super) fn fact(icon: &'static str, text: String, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(12.0))
                .text_color(rgb(p.muted)),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child(text),
        )
}

fn americas_port(
    port: &americas::Port,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let id = port.port_id.clone();
    let saves = match port.save_files {
        0 => "No saves yet".to_owned(),
        count => count_text(count, "save file"),
    };
    let cache = match port.cache_bytes {
        0 => "No cache yet".to_owned(),
        bytes => format!("{} of cache", human_bytes(bytes)),
    };
    let options = match port.options {
        0 => "Usual options".to_owned(),
        count => format!("{} set", count_text(count, "option")),
    };
    div()
        .id(SharedString::from(format!("al-port-{id}")))
        .role(Role::CheckBox)
        .aria_label(format!("Take over {}", port.name))
        .aria_selected(on)
        .cursor_pointer()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(16.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(widgets::with_alpha(p.line, 0x8C))
        .hover(|style| style.bg(widgets::with_alpha(p.accent, 0x12)))
        .child(tick(on, p))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(port.name.clone()),
                        )
                        .children(port.in_use.then(|| {
                            widgets::status_chip("Taken over", Tone::Success, p).flex_none()
                        })),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(port.folder.display().to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .child(fact("icons/save.svg", saves, p))
                        .child(fact("icons/package.svg", cache, p))
                        .child(fact("icons/sliders.svg", options, p)),
                ),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(view) = this.find_view.as_mut()
                && !view.left_out.remove(&id)
            {
                view.left_out.insert(id.clone());
            }
            cx.notify();
        }))
        .pad_focus_ring(8.0)
        .into_any_element()
}

pub(super) fn note(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .px(px(16.0))
        .py(px(12.0))
        .text_size(px(13.0))
        .line_height(px(18.0))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn americas_card(
    app: &LauncherApp,
    view: &FindView,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let busy = app.task_running(IMPORT_TASK);
    let ticked = view.ticked();
    let mut list = card(p).child(head(
        "icons/download.svg",
        p.accent,
        "Import from Americas Launcher",
        "Each port starts from where it is, with the same saves, the same cache and the same options.",
        p,
    ));
    match &view.americas {
        None => list = list.child(note("Looking for Americas Launcher\u{2026}", p)),
        Some(Err(reason)) => list = list.child(note(reason.clone(), p)),
        Some(Ok(found)) if found.ports.is_empty() => {
            list = list.child(note(
                format!(
                    "Americas Launcher is in {}, but none of the ports in it can be used here.",
                    found.home.display()
                ),
                p,
            ));
        }
        Some(Ok(found)) => {
            for port in &found.ports {
                let on = !view.left_out.contains(&port.port_id);
                list = list.child(americas_port(port, on, p, cx));
            }
        }
    }
    if let Some(Ok(found)) = &view.americas
        && !found.others.is_empty()
    {
        list = list.child(note(
            format!(
                "Not offered here, so they stay with Americas Launcher: {}.",
                found.others.join(", ")
            ),
            p,
        ));
    }
    let import: AnyElement = if ticked > 0 && !busy {
        app.primary_button_ext(
            "al-import",
            format!("Import {}", count_text(ticked, "port")),
            Some("icons/download.svg"),
            p,
            13.0,
            16.0,
            7.0,
            None,
            PrimaryAction::ImportAmericas,
            cx,
        )
    } else {
        let label = if busy { "Importing\u{2026}" } else { "Import" };
        widgets::disabled(widgets::secondary_button_sized(
            "al-import-off",
            label,
            p,
            13.0,
            16.0,
            7.0,
        ))
        .into_any_element()
    };
    list.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.0))
            .px(px(16.0))
            .py(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(rgb(p.muted))
                    .child(format!(
                        "Nothing is moved or deleted, and Americas Launcher keeps working. Options you had set here are kept as the preset \"{}\".",
                        americas::BEFORE
                    )),
            )
            .child(button(
                "al-folder",
                "Choose its folder",
                !busy,
                p,
                cx,
                |this, cx| this.pick_americas_folder(cx),
            ))
            .child(import),
    )
}

fn custom_card(
    app: &LauncherApp,
    view: &FindView,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let busy = app.task_running(IMPORT_TASK);
    let custom = &view.custom;
    let ports = app.movable_ports();
    let chosen = ports.iter().find(|(id, ..)| *id == custom.port_id);
    let choices = ports
        .iter()
        .map(|(id, name, ..)| (name.clone(), *id == custom.port_id))
        .collect();
    let ids: Vec<String> = ports.iter().map(|(id, ..)| id.clone()).collect();
    let label = chosen.map_or("Choose a port".to_owned(), |(_, name, ..)| name.clone());
    let port = super::dropdown::choice(
        app,
        "custom-which",
        220.0,
        label,
        "Port to import",
        choices,
        p,
        cx,
        move |this, index, cx| {
            if let (Some(view), Some(id)) = (this.find_view.as_mut(), ids.get(index)) {
                view.custom.port_id = id.clone();
            }
            cx.notify();
        },
    );
    let mut list = card(p)
        .child(head(
            "icons/sliders.svg",
            extra(p.id).chart2,
            "Custom import",
            "Pick every part yourself. What you do not pick stays as it is now.",
            p,
        ))
        .child(line("Port", "Which port this is.", true, p).child(port.flex_none()));

    let movable = chosen.is_none_or(|(id, ..)| {
        vl_services::store::recipe_for_id(&app.snapshot.catalog, id)
            .is_some_and(|recipe| custom_import::cache_env(id, &recipe).is_some())
    });
    let place = chosen.map_or("Not chosen".to_owned(), |(_, _, place, _)| {
        format!("Not chosen. Now: {place}")
    });
    for (what, id, title, folder, none, on) in [
        (
            Pick::Port,
            "port",
            "Port folder",
            &custom.folder,
            place,
            true,
        ),
        (
            Pick::Saves,
            "saves",
            "Saves",
            &custom.saves,
            "Not chosen".to_owned(),
            true,
        ),
        (
            Pick::Cache,
            "cache",
            "Cache",
            &custom.cache,
            if movable {
                "Not chosen".to_owned()
            } else {
                "This port cannot use another cache folder.".to_owned()
            },
            movable,
        ),
    ] {
        let about = folder
            .as_ref()
            .map_or(none, |folder| folder.display().to_string());
        let mut row = line(title, about, false, p);
        if folder.is_some() {
            row = row.child(button(
                format!("custom-{id}-clear"),
                "Clear",
                true,
                p,
                cx,
                move |this, cx| {
                    if let Some(view) = this.find_view.as_mut() {
                        match what {
                            Pick::Port => view.custom.folder = None,
                            Pick::Saves => view.custom.saves = None,
                            Pick::Cache => view.custom.cache = None,
                        }
                    }
                    cx.notify();
                },
            ));
        }
        list = list.child(row.child(button(
            format!("custom-{id}"),
            if folder.is_some() { "Change" } else { "Choose" },
            on,
            p,
            cx,
            move |this, cx| this.pick_custom(what, cx),
        )));
    }

    let about = match &custom.options {
        None => "Not chosen. Use the script that starts the port now, or type them.".to_owned(),
        Some(script) => {
            let mut about = format!(
                "{}: {} and {}.",
                view.options_from,
                count_text(script.env.len(), "variable"),
                count_text(script.args.len(), "word"),
            );
            if !script.left_out.is_empty() {
                about.push_str(&format!(" Left out: {}", script.left_out.join("; ")));
            }
            about
        }
    };
    let mut options = line("Options", about, false, p);
    if custom.options.is_some() {
        options = options.child(button(
            "custom-options-clear",
            "Clear",
            true,
            p,
            cx,
            |this, cx| {
                if let Some(view) = this.find_view.as_mut() {
                    view.custom.options = None;
                }
                cx.notify();
            },
        ));
    }
    list = list.child(
        options
            .child(button(
                "custom-options-type",
                "Type",
                true,
                p,
                cx,
                |this, cx| {
                    this.queue_dialog(
                        DialogState::prompt(
                            "Options",
                            "Type or paste NAME=value lines, or the line that starts the port. Enter adds a line, Ctrl+Enter saves.",
                            &["Options"],
                            &[""],
                            "Use them",
                            DialogAction::CustomOptions,
                        )
                        .with_multiline(&[0]),
                    );
                    cx.notify();
                },
            ))
            .child(button(
                "custom-options-file",
                "From a file",
                true,
                p,
                cx,
                |this, cx| this.pick_custom_script(cx),
            )),
    );

    let picked = custom.folder.is_some()
        || custom.saves.is_some()
        || custom.cache.is_some()
        || custom.options.is_some();
    let import: AnyElement = if chosen.is_some() && picked && !busy {
        app.primary_button_ext(
            "custom-import",
            "Import".to_owned(),
            Some("icons/download.svg"),
            p,
            13.0,
            16.0,
            7.0,
            None,
            PrimaryAction::ImportCustom,
            cx,
        )
    } else {
        let label = if busy { "Importing\u{2026}" } else { "Import" };
        widgets::disabled(widgets::secondary_button_sized(
            "custom-import-off",
            label,
            p,
            13.0,
            16.0,
            7.0,
        ))
        .into_any_element()
    };
    list.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.0))
            .px(px(16.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(widgets::with_alpha(p.line, 0x8C))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(rgb(p.muted))
                    .child(format!(
                        "Nothing is moved or deleted. New options replace the ones set here, which are kept as the preset \"{}\".",
                        custom_import::BEFORE
                    )),
            )
            .child(import),
    )
}

fn search_card(
    app: &LauncherApp,
    view: &FindView,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let busy = app.task_running(FIND_TASK);
    let looking = app
        .tasks
        .get(FIND_TASK)
        .map(|task| task.detail.clone())
        .unwrap_or_default();
    let label = match (&view.found, busy) {
        (_, true) => "Searching\u{2026}",
        (Some(_), _) => "Search again",
        (None, _) => "Search",
    };
    let mut list = card(p).child(
        head(
            "icons/search.svg",
            extra(p.id).chart1,
            "Search this PC",
            "Looks for ports you installed another way. It takes up to a minute and a half.",
            p,
        )
        .child(button("find-search", label, !busy, p, cx, |this, cx| {
            this.scan_for_ports(cx);
        })),
    );
    if busy {
        return list.child(note(
            if looking.is_empty() {
                "Looking through your folders\u{2026}".to_owned()
            } else {
                looking
            },
            p,
        ));
    }
    match &view.found {
        None => {}
        Some(found) if found.is_empty() => {
            list = list.child(note(
                "No other ports were found. The search knows a port by the name of its program, and some ports share one. Those you can choose yourself in the list of ports.",
                p,
            ));
        }
        Some(found) => {
            for (index, item) in found.iter().enumerate() {
                let (id, folder) = (item.port_id.clone(), item.folder.clone());
                list = list.child(
                    line(
                        item.name.clone(),
                        item.folder.display().to_string(),
                        index == 0,
                        p,
                    )
                    .child(button(
                        format!("find-use-{index}"),
                        "Use it",
                        true,
                        p,
                        cx,
                        move |this, cx| this.use_port_folder(&id, &folder, cx),
                    )),
                );
            }
        }
    }
    list
}

fn folders_card(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let mut list = card(p).child(head(
        "icons/folder.svg",
        p.warn,
        "Choose a folder for any port",
        "Pick the folder a port is in. An empty folder works too: the next install goes there.",
        p,
    ));
    for (index, (id, name, place, own)) in app.movable_ports().into_iter().enumerate() {
        list = list.child(line(name, place, index == 0, p).child(button(
            format!("find-folder-{id}"),
            if own { "Change" } else { "Choose" },
            true,
            p,
            cx,
            move |this, cx| this.pick_port_folder(&id, cx),
        )));
    }
    list
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.find_view.clone() else {
        return div().into_any_element();
    };
    // Americas Launcher is a Windows program.
    let americas = cfg!(windows).then(|| americas_card(app, &view, p, cx));
    let search = search_card(app, &view, p, cx);
    let folders = folders_card(app, p, cx);
    let column = |side: usize, cards: Vec<Div>| {
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .children(cards.into_iter().enumerate().map(move |(at, card)| {
                widgets::rise(card, format!("find-in-{side}-{at}"), at * 2 + side)
            }))
    };
    let mut left: Vec<Div> = americas.into_iter().collect();
    left.push(
        card(p).child(
            head(
                "icons/save.svg",
                p.success,
                "Only the saves",
                "Copy saves from another launcher or port to as many ports as you like.",
                p,
            )
            .border_b_0()
            .child(button(
                "find-carry-saves",
                "Carry over saves",
                true,
                p,
                cx,
                |this, cx| this.open_carry_saves(cx),
            )),
        ),
    );
    left.push(custom_card(app, &view, p, cx));
    left.push(search);
    let content = if app.window_width.get() >= WIDE {
        div()
            .flex()
            .items_start()
            .gap(px(16.0))
            .child(column(0, left))
            .child(column(1, vec![folders]))
    } else {
        left.push(folders);
        div().flex().child(column(0, left))
    };
    let body = div()
        .id("find-scroll")
        .size_full()
        .overflow_y_scroll()
        .px(px(24.0))
        .py(px(20.0))
        .flex()
        .justify_center()
        .items_start()
        .child(content.w_full().max_w(px(1240.0)));
    port_screen::shell(
        app,
        "Ports you already have".to_owned(),
        Vec::new(),
        None,
        "Ports start from the folder they are in. Nothing is copied.",
        "find-done",
        body,
        p,
        cx,
    )
}
