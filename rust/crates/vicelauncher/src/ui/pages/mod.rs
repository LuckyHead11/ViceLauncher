use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb};

use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::widgets;

pub mod controllers;
pub mod mods;
pub mod online;
pub mod play;
pub mod ports;
pub mod sessions;
pub mod settings;

/// A page's main action.
pub(crate) fn accent_button(
    id: &'static str,
    label: impl Into<SharedString>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    on_click: impl Fn(&mut LauncherApp, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex_none()
        .px(px(16.0))
        .py(px(8.0))
        .map(|button| widgets::primary_frame(button, p))
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.9))
        .active(|style| style.opacity(0.75))
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, cx);
            cx.notify();
        }))
        .pad_main()
}

/// A few choices side by side, one of them picked.
pub(crate) fn segments(
    id: &'static str,
    options: &[(&'static str, bool)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    pick: impl Fn(&mut LauncherApp, usize, &mut Context<LauncherApp>) + Clone + 'static,
) -> Div {
    let mut row = div()
        .flex()
        .flex_none()
        .p(px(4.0))
        .gap(px(4.0))
        .rounded(px(10.0))
        .bg(rgb(p.panel2));
    for (index, (label, on)) in options.iter().enumerate() {
        let (label, on, pick) = (*label, *on, pick.clone());
        row = row.child(
            div()
                .id(SharedString::from(format!("{id}-{index}")))
                .role(Role::Button)
                .aria_label(label)
                .cursor_pointer()
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .text_size(px(13.0))
                .font_weight(if on {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if on { p.accent_text } else { p.tab }))
                .when(on, |this| this.bg(rgb(p.accent)))
                .when(!on, |this| this.hover(|style| style.bg(rgb(p.line))))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    pick(this, index, cx);
                    cx.notify();
                }))
                .pad_focus_ring(6.0),
        );
    }
    row
}

/// A setting with a value, moved in steps so a mouse and a controller can both use it.
/// `fraction` is how far along its range the value is.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stepper(
    id: &'static str,
    label: &'static str,
    value: String,
    fraction: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    change: impl Fn(&mut LauncherApp, f32) + Clone + 'static,
) -> Div {
    let button = |text: &'static str, name: &str, direction: f32| {
        let change = change.clone();
        div()
            .id(SharedString::from(format!("{id}-{name}")))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{label}: {name}")))
            .cursor_pointer()
            .flex_none()
            .size(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .bg(rgb(p.panel2))
            .text_size(px(16.0))
            .text_color(rgb(p.text))
            .hover(|style| style.bg(rgb(p.line)))
            .active(|style| style.opacity(0.72))
            .child(text)
            .on_click(cx.listener(move |this, _, _, cx| {
                change(this, direction);
                cx.notify();
            }))
            .pad_focus_ring(6.0)
    };
    let less = button("\u{2212}", "less", -1.0);
    let more = button("+", "more", 1.0);
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(label),
        )
        .child(less)
        .child(
            div()
                .flex_none()
                .w(px(72.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(value)
                .child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(rgb(p.line))
                        .child(widgets::glide_width(
                            format!("{id}-bar"),
                            fraction.clamp(0.0, 1.0),
                            true,
                            div()
                                .h_full()
                                .rounded(px(2.0))
                                .bg(rgb(widgets::chart_ink(p))),
                        )),
                ),
        )
        .child(more)
}

/// A switch with its name, for a setting inside a card.
pub(crate) fn switch_row(
    id: &'static str,
    label: &'static str,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    flip: impl Fn(&mut LauncherApp, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .py(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(label)
        .child(widgets::switch(
            SharedString::from(format!("{id}-switch")),
            on,
            p,
        ))
        .on_click(cx.listener(move |this, _, _, cx| {
            flip(this, cx);
            cx.notify();
        }))
        .pad_focus_ring(6.0)
}
