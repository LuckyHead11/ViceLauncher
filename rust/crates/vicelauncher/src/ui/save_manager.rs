//! Save Manager screen (the WPF `SaveManagerWindow` view).

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb};

pub use vl_services::save_manager::{SaveManagerView, SaveSlotRow};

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
        .px(px(9.0))
        .py(px(4.0))
        .ml(px(5.0))
        .rounded(px(8.0))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .active(|style| style.opacity(0.72))
        .child(label);
    button = match kind {
        0 => button
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .text_color(rgb(p.text))
            .hover(|style| style.border_color(rgb(p.accent)).opacity(0.86)),
        1 => button
            .border_1()
            .border_color(gpui::rgba(0x00000000))
            .text_color(rgb(p.muted))
            .hover(|style| style.border_color(rgb(p.accent)).opacity(0.86)),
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
        .px(px(14.0))
        .py(px(11.0))
        .pr(px(12.0))
        .mb(px(7.0))
        .hover(|style| style.border_color(rgb(p.accent)))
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
                            .mt(px(3.0))
                            .text_size(px(11.5))
                            .text_color(rgb(p.muted))
                            .child(detail),
                    )
                }),
        )
        .child(actions)
        .into_any_element()
}

fn title_with_badge(name: String, badge_text: Option<String>, p: &Palette) -> Div {
    let mut row = div().flex().items_center();
    if let Some(text) = badge_text {
        row = row.child(badge(text, p));
    }
    row.child(
        div()
            .min_w(px(0.0))
            .truncate()
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(name),
    )
}

fn slot_list_row(
    section: &'static str,
    index: usize,
    row: &SaveSlotRow,
    p: &Palette,
) -> AnyElement {
    let buttons = vec![
        small_button(format!("save-{section}-{index}-restore"), "Restore", 0, p).into_any_element(),
        small_button(format!("save-{section}-{index}-export"), "Export…", 1, p).into_any_element(),
        small_button(format!("save-{section}-{index}-rename"), "Rename…", 1, p).into_any_element(),
        small_button(format!("save-{section}-{index}-delete"), "Delete", 2, p).into_any_element(),
    ];
    let title = div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .truncate()
        .child(row.name.clone());
    row_shell(
        format!("save-{section}-row-{index}"),
        title,
        row.detail.clone(),
        buttons,
        p,
    )
}

fn add_row(
    section: &'static str,
    index: usize,
    port_badge: Option<String>,
    row: &SaveSlotRow,
    p: &Palette,
) -> AnyElement {
    let title = title_with_badge(row.name.clone(), port_badge, p);
    let buttons = vec![
        small_button(
            format!("save-{section}-{index}-add"),
            "Add to my saves",
            0,
            p,
        )
        .into_any_element(),
    ];
    row_shell(
        format!("save-{section}-row-{index}"),
        title,
        row.detail.clone(),
        buttons,
        p,
    )
}

fn auto_row(section: &'static str, index: usize, row: &SaveSlotRow, p: &Palette) -> AnyElement {
    let buttons = vec![
        small_button(format!("save-{section}-{index}-restore"), "Restore", 0, p).into_any_element(),
        small_button(format!("save-{section}-{index}-export"), "Export…", 1, p).into_any_element(),
        small_button(format!("save-{section}-{index}-delete"), "Delete", 2, p).into_any_element(),
    ];
    row_shell(
        format!("save-{section}-row-{index}"),
        title_with_badge(row.name.clone(), Some("AUTO".to_owned()), p),
        row.detail.clone(),
        buttons,
        p,
    )
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = &app.save_manager else {
        return div().size_full().into_any_element();
    };
    let data = &view.data;

    let header = div()
        .flex()
        .flex_col()
        .bg(rgb(p.play_card))
        .border_b_1()
        .border_color(rgb(p.line))
        .px(px(26.0))
        .pt(px(20.0))
        .pb(px(16.0))
        .child(widgets::eyebrow("SAVE MANAGER", p))
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(26.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(data.port_name.clone()),
        )
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .max_w(px(640.0))
                        .min_w(px(0.0))
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(7.0))
                        .bg(rgb(p.panel2))
                        .border_1()
                        .border_color(rgb(p.line))
                        .font_family(super::fonts::mono())
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .truncate()
                        .child(data.folder_text.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .when(data.has_chosen, |this| {
                            this.child(
                                widgets::ghost_button_sized(
                                    "save-use-recipe",
                                    "Use recipe folder",
                                    p,
                                    11.0,
                                    8.0,
                                    3.0,
                                )
                                .mr(px(6.0)),
                            )
                        })
                        .child(
                            widgets::ghost_icon_button(
                                "save-change",
                                "icons/folder.svg",
                                "Change",
                                p,
                            )
                            .text_size(px(11.5)),
                        ),
                ),
        );

    let actions = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(26.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(app.primary_button(
                    "save-current",
                    "Save current",
                    Some("icons/save.svg"),
                    p,
                    13.0,
                    16.0,
                    7.0,
                    None,
                    None,
                    cx,
                ))
                .child(widgets::secondary_icon_button_sized(
                    "save-import-zip",
                    "icons/package.svg",
                    "Import zip",
                    p,
                    13.0,
                    12.0,
                    6.0,
                ))
                .child(widgets::secondary_icon_button_sized(
                    "save-import-folder",
                    "icons/folder.svg",
                    "Import folder",
                    p,
                    13.0,
                    12.0,
                    6.0,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(widgets::ghost_icon_button(
                    "save-my-folder",
                    "icons/folder.svg",
                    "My saves folder",
                    p,
                ))
                .child(widgets::ghost_icon_button(
                    "save-open-folder",
                    "icons/folder.svg",
                    "Open save folder",
                    p,
                )),
        );

    let mut library = div()
        .flex()
        .flex_col()
        .pl(px(26.0))
        .pr(px(44.0))
        .pt(px(18.0))
        .pb(px(22.0));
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
    if data.slots.is_empty() {
        library = library.child(widgets::empty_note(
            "icons/save.svg",
            "Nothing kept yet. \u{201c}Save current\u{201d} keeps this port's save folder as one.",
            p,
        ));
    } else {
        for (index, row) in data.slots.iter().enumerate() {
            library = library.child(slot_list_row("slots", index, row, p));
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
            library = library.child(auto_row("autos", index, row, p));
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
            library = library.child(add_row("premades", index, Some("READY".to_owned()), row, p));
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
            library = library.child(add_row("others", index, Some(other_name.clone()), row, p));
        }
    }

    let footer = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(26.0))
        .py(px(9.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(""),
        )
        .child(
            widgets::ghost_button_sized("save-close", "Close", p, 13.0, 12.0, 5.0).on_click(
                cx.listener(|this, _, _, cx| {
                    this.save_manager = None;
                    cx.notify();
                }),
            ),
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
        .child(header)
        .child(actions)
        .child(
            div()
                .id("save-manager-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .child(library),
        )
        .child(footer)
        .into_any_element()
}
