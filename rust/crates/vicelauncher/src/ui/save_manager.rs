//! Save Manager screen (the WPF `SaveManagerWindow` view).
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb};

pub use vl_services::save_manager::{SaveManagerView, SaveSlotRow, SaveSyncPortRow};

use super::app::LauncherApp;
use super::palette::Palette;
use super::widgets;

fn small_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: u8,
    p: &Palette,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let mut button = div()
        .id(id.into())
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(27.0))
        .px(px(8.0))
        .py(px(4.0))
        .ml(px(4.0))
        .rounded(px(10.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .active(|style| style.opacity(0.72))
        .child(label);
    button = match kind {
        0 => button
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .text_color(rgb(p.text))
            .hover(|style| style.border_color(rgb(p.muted)).opacity(0.86)),
        1 => button
            .border_1()
            .border_color(gpui::rgba(0x00000000))
            .text_color(rgb(p.muted))
            .hover(|style| style.border_color(rgb(p.muted)).opacity(0.86)),
        _ => button
            .border_1()
            .border_color(rgb(p.danger))
            .text_color(rgb(p.danger))
            .hover(|style| style.opacity(0.86)),
    };
    button
}

fn badge(text: impl Into<SharedString>, p: &Palette) -> Div {
    let text = text.into();
    let tone = match text.as_ref() {
        "AUTO" => widgets::Tone::Info,
        "READY" => widgets::Tone::Success,
        _ => widgets::Tone::Neutral,
    };
    widgets::status_chip(text, tone, p).mr(px(8.0))
}

fn section_head(
    _id: &'static str,
    title: &'static str,
    count: Option<String>,
    first: bool,
    p: &Palette,
) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_between()
        .mt(px(if first { 0.0 } else { 24.0 }))
        .mb(px(8.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(title),
        );
    if let Some(count) = count {
        row = row.child(widgets::meta_text(count, p));
    }
    row
}

fn row_shell(
    id: String,
    title_row: Div,
    detail: String,
    buttons: Vec<AnyElement>,
    p: &Palette,
) -> AnyElement {
    let mut actions = div().flex_none().flex().items_center().ml(px(12.0));
    for button in buttons {
        actions = actions.child(button);
    }
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .rounded(px(10.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(p.line))
        .px(px(16.0))
        .py(px(12.0))
        .pr(px(12.0))
        .mb(px(8.0))
        .hover(|style| style.border_color(rgb(p.muted)))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(title_row)
                .when(!detail.is_empty(), |this| {
                    this.child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(detail),
                    )
                }),
        )
        .child(actions)
        .into_any_element()
}

fn story_chip(progress: &str, p: &Palette) -> Div {
    widgets::status_chip(format!("STORY {progress}"), widgets::Tone::Info, p).mr(px(8.0))
}

fn section_note(text: &'static str, p: &Palette) -> Div {
    div()
        .mb(px(8.0))
        .text_size(px(11.0))
        .line_height(px(16.0))
        .text_color(rgb(p.muted))
        .child(text)
}

fn sync_card(
    data: &vl_services::save_manager::SaveManagerData,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let enabled = data.sync_enabled;
    div()
        .id("save-sync-toggle")
        .role(Role::Button)
        .aria_label("Sync saves across all ports")
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(16.0))
        .py(px(12.0))
        .mb(px(8.0))
        .rounded(px(10.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(if enabled {
            widgets::with_alpha(p.success, 0x88)
        } else {
            rgb(p.line)
        })
        .hover(|style| style.opacity(0.92))
        .on_click(cx.listener(|this, _, _, cx| this.toggle_save_sync(cx)))
        .pad_focus()
        .child(widgets::switch("save-sync-switch", enabled, p))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if enabled { p.success } else { p.text }))
                        .child(if enabled {
                            "Save sync is ON"
                        } else {
                            "Sync saves across all ports"
                        }),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(if enabled {
                            "Before a port starts, it takes over your newest saves from the other ports. Its own are backed up first."
                        } else {
                            "Play on with the same saves in every port."
                        }),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.warn))
                        .child(if enabled {
                            "Ports only share with ports that use the same chosen save. A port that is further in the story keeps its own."
                        } else {
                            "Warning: turning this on overwrites each port's save with the chosen save. Backups are kept first."
                        }),
                ),
        )
}

fn title_with_badge(
    name: String,
    badge_text: Option<String>,
    progress: Option<&str>,
    p: &Palette,
) -> Div {
    let mut row = div().flex().items_center();
    if let Some(text) = badge_text {
        row = row.child(badge(text, p));
    }
    if let Some(progress) = progress {
        row = row.child(story_chip(progress, p));
    }
    row.child(
        div()
            .min_w(px(0.0))
            .truncate()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(name),
    )
}

fn slot_list_row(
    app: &LauncherApp,
    section: &'static str,
    index: usize,
    row: &SaveSlotRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let port_id = app
        .save_manager
        .as_ref()
        .map(|view| view.data.port_id.clone())
        .unwrap_or_default();
    let archive = if row.archive.is_empty() {
        row.name.clone()
    } else {
        row.archive.clone()
    };
    let slot = archive.clone();
    let restore = small_button(format!("save-{section}-{index}-restore"), "Restore", 0, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            let created = row.created.clone();
            move |this, _, _, cx| {
                this.confirm_restore_save(&port_id, &slot, false, &created, cx);
            }
        }))
        .pad_focus()
        .into_any_element();
    let export = small_button(format!("save-{section}-{index}-export"), "Export…", 1, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            move |this, _, _, cx| this.export_save_slot(&port_id, &slot, false, cx)
        }))
        .pad_focus()
        .into_any_element();
    let rename = small_button(format!("save-{section}-{index}-rename"), "Rename…", 1, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            let name = row.name.clone();
            let note = row.note.clone();
            move |this, _, window, cx| {
                this.open_dialog(
                    super::actions::DialogState::prompt(
                        format!("Rename {name}"),
                        "Changes the name and note shown for this save.",
                        &["Name", "Note"],
                        &[&name, &note],
                        "Save",
                        super::actions::DialogAction::RenameSlot {
                            port_id: port_id.clone(),
                            slot: slot.clone(),
                        },
                    ),
                    window,
                    cx,
                );
            }
        }))
        .pad_focus()
        .into_any_element();
    let delete = small_button(format!("save-{section}-{index}-delete"), "Delete", 2, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            let name = row.name.clone();
            move |this, _, window, cx| {
                this.open_dialog(
                    super::actions::DialogState::confirm(
                        format!("Delete {name}?"),
                        "This removes the zip from your saves library. The current save folder is not changed.",
                        "Delete",
                        true,
                        super::actions::DialogAction::DeleteSlot {
                            port_id: port_id.clone(),
                            slot: slot.clone(),
                        },
                    ),
                    window,
                    cx,
                );
            }
        })).pad_focus()
        .into_any_element();
    let title = title_with_badge(row.name.clone(), None, row.progress.as_deref(), p);
    row_shell(
        format!("save-{section}-row-{index}"),
        title,
        row.detail.clone(),
        vec![restore, export, rename, delete],
        p,
    )
}

fn add_row(
    app: &LauncherApp,
    section: &'static str,
    index: usize,
    port_badge: Option<String>,
    row: &SaveSlotRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let port_id = app
        .save_manager
        .as_ref()
        .map(|view| view.data.port_id.clone())
        .unwrap_or_default();
    let progress = if section == "premades" {
        None
    } else {
        row.progress.as_deref()
    };
    let title = title_with_badge(row.name.clone(), port_badge, progress, p);
    let add = small_button(
        format!("save-{section}-{index}-add"),
        "Add to my saves",
        0,
        p,
    )
    .on_click(cx.listener({
        let port_id = port_id.clone();
        let row = row.clone();
        move |this, _, _, cx| {
            if section == "premades" {
                this.add_premade_slot(&port_id, &row.name, cx);
            } else {
                let other = row.other_port.clone();
                let slot = if row.archive.is_empty() {
                    row.name.clone()
                } else {
                    row.archive.clone()
                };
                this.add_other_slot(&port_id, &other, &slot, cx);
            }
        }
    }))
    .pad_focus()
    .into_any_element();
    row_shell(
        format!("save-{section}-row-{index}"),
        title,
        row.detail.clone(),
        vec![add],
        p,
    )
}

fn auto_row(
    app: &LauncherApp,
    section: &'static str,
    index: usize,
    row: &SaveSlotRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let port_id = app
        .save_manager
        .as_ref()
        .map(|view| view.data.port_id.clone())
        .unwrap_or_default();
    let archive = if row.archive.is_empty() {
        row.name.clone()
    } else {
        row.archive.clone()
    };
    let slot = archive.clone();
    let restore = small_button(format!("save-{section}-{index}-restore"), "Restore", 0, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            let created = row.created.clone();
            move |this, _, _, cx| {
                this.confirm_restore_save(&port_id, &slot, true, &created, cx);
            }
        }))
        .pad_focus()
        .into_any_element();
    let export = small_button(format!("save-{section}-{index}-export"), "Export…", 1, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            move |this, _, _, cx| this.export_save_slot(&port_id, &slot, true, cx)
        }))
        .pad_focus()
        .into_any_element();
    let delete = small_button(format!("save-{section}-{index}-delete"), "Delete", 2, p)
        .on_click(cx.listener({
            let port_id = port_id.clone();
            let slot = slot.clone();
            let name = row.name.clone();
            move |this, _, window, cx| {
                this.open_dialog(
                    super::actions::DialogState::confirm(
                        format!("Delete {name}?"),
                        "This removes the automatic backup zip from disk.",
                        "Delete",
                        true,
                        super::actions::DialogAction::DeleteAuto {
                            port_id: port_id.clone(),
                            archive: slot.clone(),
                        },
                    ),
                    window,
                    cx,
                );
            }
        }))
        .pad_focus()
        .into_any_element();
    row_shell(
        format!("save-{section}-row-{index}"),
        title_with_badge(
            row.name.clone(),
            Some("AUTO".to_owned()),
            row.progress.as_deref(),
            p,
        ),
        row.detail.clone(),
        vec![restore, export, delete],
        p,
    )
}

fn sync_port_row(
    index: usize,
    row: &SaveSyncPortRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let port_id = row.port_id.clone();
    let choose_label = if row.key.is_empty() {
        "Choose save…"
    } else {
        "Change save…"
    };
    let choose = small_button(format!("save-sync-{index}-choose"), choose_label, 0, p)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_sync_save_dialog(&port_id, window, cx);
        }))
        .pad_focus()
        .into_any_element();
    let mut title = div().flex().items_center().gap(px(8.0)).child(
        div()
            .truncate()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(row.port_name.clone()),
    );
    if row.missing {
        title = title.child(widgets::status_chip("MISSING", widgets::Tone::Warning, p));
    }
    row_shell(
        format!("save-sync-row-{index}"),
        title,
        format!("Uses: {}", row.label),
        vec![choose],
        p,
    )
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = &app.save_manager else {
        return div().size_full().into_any_element();
    };
    let data = &view.data;
    let port_id = data.port_id.clone();
    let save_dir = vl_services::saves_ops::save_dir(
        &app.snapshot.local_root,
        &app.snapshot.settings,
        &app.snapshot.catalog,
        &port_id,
    );
    let my_saves_dir = app.snapshot.local_root.join("saves").join(&port_id);
    let status_text = app
        .status_message
        .as_ref()
        .map(|message| message.text.clone())
        .unwrap_or_default();
    let status_color = app
        .status_message
        .as_ref()
        .map(|message| if message.ok { p.muted } else { p.danger })
        .unwrap_or(p.muted);

    let mut header = div()
        .flex()
        .flex_col()
        .bg(rgb(p.play_card))
        .border_b_1()
        .border_color(rgb(p.line))
        .px(px(24.0))
        .pt(px(16.0))
        .pb(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(super::port_screen::back_button("save-back", app, p, cx))
                .when(data.sync_enabled, |this| {
                    this.child(widgets::status_chip(
                        "SAVE SYNC ON",
                        widgets::Tone::Success,
                        p,
                    ))
                }),
        )
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(widgets::eyebrow("SAVE MANAGER", p)),
        )
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(data.port_name.clone()),
        );
    if let Some(story) = &data.best_progress {
        let value = story.value.clamp(0.0, 1.0) as f32;
        let mut best_meta = story.source.clone();
        if !story.title.is_empty() {
            if !best_meta.is_empty() {
                best_meta.push_str(" · ");
            }
            best_meta.push_str(&story.title);
        }
        header = header.child(
            div()
                .mt(px(12.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(widgets::eyebrow("BEST SAVE", p))
                                .when(!best_meta.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_size(px(13.0))
                                            .text_color(rgb(p.muted))
                                            .child(best_meta),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(p.success))
                                .child(story.label.clone()),
                        ),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .w_full()
                        .h(px(8.0))
                        .rounded(px(99.0))
                        .bg(rgb(p.panel2))
                        .border_1()
                        .border_color(rgb(p.line))
                        .overflow_hidden()
                        .child(widgets::glide_width(
                            "saves-story",
                            value,
                            true,
                            div().h_full().rounded(px(99.0)).bg(rgb(p.success)),
                        )),
                ),
        );
    }
    header = header.child(
        div()
            .mt(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(widgets::eyebrow("SAVE FOLDER", p))
                    .child(
                        div()
                            .mt(px(4.0))
                            .max_w(px(640.0))
                            .min_w(px(0.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgb(p.panel2))
                            .border_1()
                            .border_color(rgb(p.line))
                            .font_family(super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .truncate()
                            .child(data.folder_text.clone()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(data.has_chosen, |this| {
                        this.child(
                            widgets::ghost_button_sized(
                                "save-use-recipe",
                                "Use the port's own folder",
                                p,
                                11.0,
                                8.0,
                                3.0,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.use_recipe_save_folder(cx);
                            }))
                            .pad_focus(),
                        )
                    })
                    .child(
                        widgets::secondary_icon_button_sized(
                            "save-change",
                            "icons/folder.svg",
                            "Change folder",
                            p,
                            11.5,
                            10.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.change_save_folder_dialog(window, cx);
                        }))
                        .pad_focus(),
                    ),
            ),
    );

    let actions = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(24.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(app.primary_button_ext(
                    "save-current",
                    "Save current",
                    Some("icons/save.svg"),
                    p,
                    13.0,
                    16.0,
                    7.0,
                    None,
                    super::actions::PrimaryAction::CaptureSave(port_id.clone()),
                    cx,
                ))
                .child(
                    widgets::secondary_icon_button_sized(
                        "save-import-zip",
                        "icons/package.svg",
                        "Import zip",
                        p,
                        13.0,
                        12.0,
                        6.0,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.import_save_zip_dialog(window, cx);
                    }))
                    .pad_focus(),
                )
                .child(
                    widgets::secondary_icon_button_sized(
                        "save-import-folder",
                        "icons/folder.svg",
                        "Import folder",
                        p,
                        13.0,
                        12.0,
                        6.0,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.import_save_folder_dialog(window, cx);
                    }))
                    .pad_focus(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    widgets::ghost_icon_button(
                        "save-my-folder",
                        "icons/folder.svg",
                        "My saves folder",
                        p,
                    )
                    .on_click(cx.listener({
                        let dir = my_saves_dir.clone();
                        move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&dir);
                            match vl_platform::open_path(&dir) {
                                Ok(()) => {
                                    this.set_status(format!("Opened {}", dir.display()), true, cx)
                                }
                                Err(error) => {
                                    this.show_info("Could not open the saves folder", error);
                                    cx.notify();
                                }
                            }
                        }
                    }))
                    .pad_focus(),
                )
                .child(
                    widgets::ghost_icon_button(
                        "save-open-folder",
                        "icons/folder.svg",
                        "Open save folder",
                        p,
                    )
                    .on_click(cx.listener({
                        let dir = save_dir.clone();
                        move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&dir);
                            match vl_platform::open_path(&dir) {
                                Ok(()) => {
                                    this.set_status(format!("Opened {}", dir.display()), true, cx)
                                }
                                Err(error) => {
                                    this.show_info("Could not open the save folder", error);
                                    cx.notify();
                                }
                            }
                        }
                    }))
                    .pad_focus(),
                ),
        );

    let mut library = div()
        .flex()
        .flex_col()
        .pl(px(24.0))
        .pr(px(24.0))
        .pt(px(16.0))
        .pb(px(24.0));
    library = library.child(section_head(
        "save-head-slots",
        "MY SAVES",
        Some(if data.slots.len() == 1 {
            "1 kept".to_owned()
        } else {
            format!("{} kept", data.slots.len())
        }),
        true,
        p,
    ));
    library = library.child(section_note(
        "Kept copies of this port's saves. Restore one to load it into the game.",
        p,
    ));
    if data.slots.is_empty() {
        library = library.child(
            widgets::empty_state(
                "icons/save.svg",
                "Keep a copy of your save before you try something risky.",
                "",
                p,
            )
            .child(
                div().mt(px(16.0)).child(
                    widgets::secondary_icon_button(
                        "save-empty-keep",
                        "icons/save.svg",
                        "Save current",
                        p,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.capture_save_dialog(window, cx);
                    }))
                    .pad_focus(),
                ),
            ),
        );
    } else {
        for (index, row) in data.slots.iter().enumerate() {
            library = library.child(slot_list_row(app, "slots", index, row, p, cx));
        }
    }

    library = library.child(section_head(
        "save-head-sync",
        "SAVE SYNC",
        Some(if data.sync_enabled {
            "ON".to_owned()
        } else {
            "OFF".to_owned()
        }),
        false,
        p,
    ));
    library = library.child(sync_card(data, p, cx));
    if data.sync_enabled {
        let sync_ports_count = data.sync_ports.len();
        let assigned_ports: Vec<String> = data
            .sync_ports
            .iter()
            .filter(|row| !row.key.is_empty() && !row.missing)
            .map(|row| row.port_id.clone())
            .collect();
        let sync_all = small_button("save-sync-all", "Sync all now", 0, p)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sync_save_ports_action(assigned_ports.clone(), cx);
            }))
            .pad_focus();
        library = library.child(
            div()
                .mb(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(rgb(p.muted))
                        .child(format!(
                            "Choose the save each of the {sync_ports_count} port{} should use. Choosing one replaces that port's save and backs up its old saves first.",
                            if sync_ports_count == 1 { "" } else { "s" }
                        )),
                )
                .child(sync_all),
        );
        if data.sync_choices.is_empty() {
            library = library.child(widgets::empty_note(
                "icons/save.svg",
                "No kept saves yet. Save a port's current save, then choose it here.",
                p,
            ));
        } else {
            for (index, row) in data.sync_ports.iter().enumerate() {
                library = library.child(sync_port_row(index, row, p, cx));
            }
        }
    }

    if !data.autos.is_empty() {
        library = library.child(section_head(
            "save-head-autos",
            "AUTOMATIC BACKUPS",
            Some(if data.autos.len() == 1 {
                "1 backup".to_owned()
            } else {
                format!("{} backups", data.autos.len())
            }),
            false,
            p,
        ));
        for (index, row) in data.autos.iter().enumerate() {
            library = library.child(auto_row(app, "autos", index, row, p, cx));
        }
    }

    library = library.child(section_head(
        "save-head-premades",
        "PRE-MADE SAVES",
        Some(if data.premades.len() == 1 {
            "1 ready".to_owned()
        } else {
            format!("{} ready", data.premades.len())
        }),
        false,
        p,
    ));
    if data.premades.is_empty() {
        library = library.child(widgets::empty_note(
            "icons/star.svg",
            "No pre-made saves ship with this port.",
            p,
        ));
    } else {
        for (index, row) in data.premades.iter().enumerate() {
            library = library.child(add_row(
                app,
                "premades",
                index,
                Some("READY".to_owned()),
                row,
                p,
                cx,
            ));
        }
    }

    if !data.others.is_empty() {
        library = library.child(section_head(
            "save-head-others",
            "SAVES IN OTHER PORTS",
            Some(if data.others.len() == 1 {
                "1 to copy".to_owned()
            } else {
                format!("{} to copy", data.others.len())
            }),
            false,
            p,
        ));
        for (index, (other_name, row)) in data.others.iter().enumerate() {
            library = library.child(add_row(
                app,
                "others",
                index,
                Some(other_name.clone()),
                row,
                p,
                cx,
            ));
        }
    }

    let footer = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(24.0))
        .py(px(8.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.0))
                .text_color(rgb(status_color))
                .truncate()
                .child(status_text),
        )
        .child(
            widgets::secondary_button_sized("save-close", "Done", p, 13.0, 20.0, 7.0)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.leave_port_screen(cx);
                }))
                .pad_focus(),
        );

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(p.window))
        .text_color(rgb(p.text))
        .font_family(super::fonts::ui())
        .line_height(gpui::relative(1.333))
        .text_size(px(13.0))
        .child(
            div()
                .id("save-manager-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                // All of it scrolls, so a low screen still shows the saves.
                .child(widgets::rise(header, "saves-in-head", 0))
                .child(widgets::rise(actions, "saves-in-actions", 2))
                .child(widgets::rise(library, "saves-in-library", 4)),
        )
        .child(footer)
        .into_any_element()
}
