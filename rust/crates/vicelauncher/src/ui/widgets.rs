use gpui::prelude::*;
use gpui::{
    Div, FontWeight, Role, SharedString, Stateful, div, linear_color_stop, linear_gradient, px,
    rgb, svg,
};

use super::palette::Palette;

/// Primary action: the Windows theme's gradient-outlined panel button.
pub fn primary_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    let outline = linear_gradient(
        90.0,
        linear_color_stop(rgb(palette.tab_line[0]), 0.0),
        linear_color_stop(rgb(palette.tab_line[3]), 1.0),
    );
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .rounded(px(10.0))
        .p(px(2.0))
        .bg(outline)
        .hover(|style| style.opacity(0.92))
        .active(|style| style.opacity(0.8))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .min_h(px(36.0))
                .px(px(20.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(rgb(palette.panel))
                .text_color(rgb(palette.text))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
}

/// Secondary action: filled panel2 with a thin line border.
pub fn secondary_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px(px(16.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(palette.panel2))
        .border_1()
        .border_color(rgb(palette.line))
        .text_color(rgb(palette.text))
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(label)
}

/// Secondary action with a 14px theme-coloured SVG before the label.
pub fn secondary_icon_button(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(palette.panel2))
        .border_1()
        .border_color(rgb(palette.line))
        .text_color(rgb(palette.text))
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(
            svg()
                .path(icon_path)
                .size(px(14.0))
                .text_color(rgb(palette.accent)),
        )
        .child(label)
}

pub fn card(palette: &Palette) -> Div {
    div()
        .bg(rgb(palette.play_card))
        .border_1()
        .border_color(rgb(palette.line))
        .rounded(px(16.0))
}

pub fn eyebrow(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(palette.muted))
        .child(text.into())
}

pub fn meta_text(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(11.5))
        .text_color(rgb(palette.muted))
        .child(text.into())
}

/// One of the four quick-play tiles under the last-played card.
pub fn quick_tile(
    id: &'static str,
    heading: impl Into<SharedString>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let heading = heading.into();
    let title = title.into();
    let detail = detail.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(title.clone())
        .cursor_pointer()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap_1()
        .p(px(14.0))
        .min_h(px(92.0))
        .rounded(px(12.0))
        .bg(rgb(palette.play_card))
        .border_1()
        .border_color(rgb(palette.line))
        .hover(|style| style.border_color(rgb(palette.accent)))
        .active(|style| style.opacity(0.82))
        .child(eyebrow(heading, palette))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text))
                .child(title),
        )
        .child(meta_text(detail, palette))
}
