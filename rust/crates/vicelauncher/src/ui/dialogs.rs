//! Modal dialogs: prompts, confirms and review forms drawn over the main window.
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb};

use super::actions::{PrimaryAction, modal_backdrop};
use super::app::LauncherApp;
use super::palette::Palette;
use super::text_edit::TextEdit;
use super::widgets;

#[allow(clippy::too_many_arguments)]
fn field_box(
    id: SharedString,
    label: &str,
    value: &str,
    edit: TextEdit,
    active: bool,
    multiline: bool,
    p: &Palette,
    reduce_motion: bool,
) -> gpui::Stateful<Div> {
    let height = if multiline { 110.0 } else { 32.0 };
    let content = if multiline {
        widgets::text_with_caret(
            SharedString::from(format!("{id}-text")),
            value,
            edit,
            active,
            12.5,
            p,
            reduce_motion,
        )
    } else {
        widgets::single_line_with_caret(
            SharedString::from(format!("{id}-text")),
            value,
            edit,
            active,
            12.5,
            70,
            p,
            reduce_motion,
        )
    };
    div()
        .id(id)
        .w_full()
        .mb(px(8.0))
        .flex()
        .flex_col()
        .cursor_text()
        .child(
            div()
                .mb(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label.to_owned()),
        )
        .child(
            div()
                .w_full()
                .min_h(px(height))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(rgb(p.play_card))
                .border_1()
                .border_color(if active { rgb(p.accent) } else { rgb(p.line) })
                .text_size(px(13.0))
                .text_color(rgb(if value.is_empty() { p.muted } else { p.text }))
                .whitespace_normal()
                .overflow_hidden()
                .child(content),
        )
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(dialog) = app.dialog.clone() else {
        return div().into_any_element();
    };
    let mut card = div().flex().flex_col().child(
        div()
            .text_size(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(dialog.title.clone()),
    );
    if !dialog.body.trim().is_empty() {
        card = card.child(
            div()
                .mt(px(4.0))
                .mb(px(4.0))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(rgb(p.muted))
                .child(dialog.body.clone()),
        );
    }
    if !dialog.choices.is_empty() {
        let mut choices = div().flex().flex_col().gap(px(4.0)).mb(px(8.0));
        for (label, value) in &dialog.choices {
            let value = value.clone();
            choices = choices.child(
                div()
                    .id(SharedString::from(format!("dialog-choice-{label}")))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .px(px(12.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgb(p.panel2))
                    .border_1()
                    .border_color(rgb(p.line))
                    .text_size(px(13.0))
                    .text_color(rgb(p.text))
                    .hover(|style| style.border_color(rgb(p.muted)))
                    .child(label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_dialog_option(value.clone(), window, cx);
                    }))
                    .pad_focus_ring(6.0),
            );
        }
        card = card.child(choices);
    }
    let reduce_motion = cx.reduce_motion();
    for (index, field) in dialog.fields.iter().enumerate() {
        let active = dialog.active_field == index && dialog.action.is_some();
        let multiline = dialog.multiline.get(index).copied().unwrap_or(false);
        let id = SharedString::from(format!("dialog-field-{index}"));
        let shown = if dialog.field_masked(index) {
            "\u{2022}".repeat(field.value.chars().count())
        } else {
            field.value.clone()
        };
        let box_el = field_box(
            id,
            &field.label,
            &shown,
            dialog.edit,
            active,
            multiline,
            p,
            reduce_motion,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.dialog_pick_field(index, cx);
        }))
        .pad_focus_ring(6.0);
        card = card.child(box_el);
    }
    if !dialog.fields.is_empty() && dialog.action.is_some() {
        card = card.child(
            div()
                .mb(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("Type to edit · Tab switches fields · Enter confirms · Esc closes"),
        );
    }
    let mut buttons = div()
        .mt(px(8.0))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0));
    if let Some(setting) = dialog.never {
        buttons = buttons
            .child(
                widgets::ghost_button_sized(
                    "dialog-never",
                    "Do not show again",
                    p,
                    12.5,
                    12.0,
                    6.0,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_setting(setting, serde_json::json!(true), cx);
                    this.close_dialog(window, cx);
                }))
                .pad_focus(),
            )
            .child(div().flex_1());
    }
    if dialog.action.is_some() {
        buttons = buttons.child(
            widgets::ghost_button_sized(
                "dialog-cancel",
                dialog.cancel_label.clone(),
                p,
                12.5,
                12.0,
                6.0,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_dialog(window, cx);
            }))
            .pad_focus(),
        );
        // A list without a text field is answered by picking from it.
        let only_list = !dialog.choices.is_empty() && dialog.fields.is_empty();
        let label = dialog.confirm_label.clone();
        buttons = buttons.children((!only_list).then(|| {
            if dialog.danger {
                widgets::danger_button("dialog-confirm", label, p)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.submit_dialog(window, cx);
                    }))
                    .pad_focus()
                    .into_any_element()
            } else {
                app.primary_button_ext(
                    "dialog-confirm",
                    label,
                    None,
                    p,
                    13.0,
                    16.0,
                    8.0,
                    None,
                    PrimaryAction::SubmitDialog,
                    cx,
                )
            }
        }));
    } else {
        buttons = buttons.child(
            widgets::secondary_button_sized("dialog-close", "Close", p, 12.5, 14.0, 7.0)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_dialog(window, cx);
                }))
                .pad_focus(),
        );
    }
    card = card.child(buttons);

    modal_backdrop(p, card).into_any_element()
}
