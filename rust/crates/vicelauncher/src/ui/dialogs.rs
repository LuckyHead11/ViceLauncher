//! Modal dialogs: prompts, confirms and review forms drawn over the main window.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb};

use super::actions::{DialogAction, DialogState, modal_backdrop};
use super::app::LauncherApp;
use super::palette::Palette;
use super::widgets;

fn field_box(
    id: SharedString,
    label: &str,
    value: &str,
    active: bool,
    multiline: bool,
    p: &Palette,
) -> gpui::Stateful<Div> {
    let height = if multiline { 110.0 } else { 32.0 };
    div()
        .id(id)
        .w_full()
        .mb(px(10.0))
        .flex()
        .flex_col()
        .cursor_pointer()
        .child(
            div()
                .mb(px(4.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label.to_owned()),
        )
        .child(
            div()
                .w_full()
                .min_h(px(height))
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .bg(rgb(p.play_card))
                .border_1()
                .border_color(if active { rgb(p.accent) } else { rgb(p.line) })
                .text_size(px(12.5))
                .text_color(rgb(if value.is_empty() { p.muted } else { p.text }))
                .whitespace_normal()
                .child(value.to_owned()),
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
                .mt(px(6.0))
                .mb(px(4.0))
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(rgb(p.muted))
                .child(dialog.body.clone()),
        );
    }
    if let Some(selected) = dialog.select_stars
        && matches!(dialog.action, Some(DialogAction::Review { .. }))
    {
        let mut stars = div().flex().items_center().gap(px(4.0)).my(px(8.0));
        for star in 1..=5 {
            let on = star <= selected;
            let color = if on { p.warn } else { p.muted };
            stars = stars.child(
                div()
                    .id(SharedString::from(format!("dialog-star-{star}")))
                    .role(Role::Button)
                    .aria_label(format!("{star} star(s)"))
                    .cursor_pointer()
                    .px(px(2.0))
                    .text_size(px(24.0))
                    .text_color(rgb(color))
                    .hover(|style| style.opacity(0.8))
                    .child("★")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(dialog) = this.dialog.as_mut() {
                            dialog.select_stars = Some(star);
                            if let Some(DialogAction::Review { stars, .. }) = dialog.action.as_mut()
                            {
                                *stars = star;
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        card = card.child(stars);
    }
    if !dialog.choices.is_empty() {
        let mut choices = div().flex().flex_col().gap(px(4.0)).mb(px(10.0));
        for (label, value) in &dialog.choices {
            let value = value.clone();
            choices = choices.child(
                div()
                    .id(SharedString::from(format!("dialog-choice-{label}")))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(rgb(p.panel2))
                    .border_1()
                    .border_color(rgb(p.line))
                    .text_size(px(12.0))
                    .text_color(rgb(p.text))
                    .hover(|style| style.border_color(rgb(p.accent)))
                    .child(label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_dialog_option(value.clone(), window, cx);
                    })),
            );
        }
        card = card.child(choices);
    }
    for (index, field) in dialog.fields.iter().enumerate() {
        let active = dialog.active_field == index && dialog.action.is_some();
        let multiline = dialog.multiline.get(index).copied().unwrap_or(false);
        let shown = if active {
            let mut text: String = field.value.chars().take(dialog.cursor).collect();
            text.push('▌');
            text.extend(field.value.chars().skip(dialog.cursor));
            text
        } else {
            field.value.clone()
        };
        let id = SharedString::from(format!("dialog-field-{index}"));
        let box_el = field_box(id, &field.label, &shown, active, multiline, p).on_click(
            cx.listener(move |this, _, _, cx| {
                this.dialog_pick_field(index, cx);
            }),
        );
        card = card.child(box_el);
    }
    if !dialog.fields.is_empty() && dialog.action.is_some() {
        card = card.child(
            div()
                .mb(px(8.0))
                .text_size(px(10.5))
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
    if dialog.action.is_some() {
        buttons = buttons.child(
            widgets::ghost_button_sized("dialog-cancel", "Cancel", p, 12.5, 12.0, 6.0).on_click(
                cx.listener(|this, _, window, cx| {
                    this.close_dialog(window, cx);
                }),
            ),
        );
        let label = dialog.confirm_label.clone();
        let danger = dialog.danger;
        let confirm = if danger {
            widgets::danger_button("dialog-confirm", label, p)
        } else {
            widgets::secondary_button_sized("dialog-confirm", label, p, 12.5, 14.0, 7.0)
        };
        buttons = buttons.child(confirm.on_click(cx.listener(|this, _, window, cx| {
            this.submit_dialog(window, cx);
        })));
    } else {
        buttons = buttons.child(
            widgets::secondary_button_sized("dialog-close", "Close", p, 12.5, 14.0, 7.0).on_click(
                cx.listener(|this, _, window, cx| {
                    this.close_dialog(window, cx);
                }),
            ),
        );
    }
    card = card.child(buttons);

    modal_backdrop(p, card).into_any_element()
}

pub fn _dialog_placeholder(_: &DialogState) {}
