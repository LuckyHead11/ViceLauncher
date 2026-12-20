use gpui::prelude::*;
use gpui::{
    Div, FontWeight, ObjectFit, Role, SharedString, Stateful, div, img, linear_color_stop,
    linear_gradient, px, rgb, svg,
};

use super::palette::Palette;
use super::palette_extra::extra;

/// Maps a multi-stop theme gradient onto GPUI's two-stop primitive as contiguous flex segments.
pub fn gradient_strip(stops: &[(u32, f32)], angle: f32, vertical: bool, p: &Palette) -> Div {
    let mut root = div().flex().w_full().h_full().overflow_hidden();
    if stops.is_empty() {
        return root.bg(rgb(p.window));
    }
    if stops[0].1 > 0.0 {
        root = root.child(div().h_full().flex_grow(stops[0].1).bg(rgb(stops[0].0)));
    }
    for pair in stops.windows(2) {
        let (c1, p1) = pair[0];
        let (c2, p2) = pair[1];
        let width = (p2 - p1).max(0.0);
        if width > 0.0 {
            root = root.child(div().h_full().flex_grow(width).bg(linear_gradient(
                angle,
                linear_color_stop(rgb(c1), 0.0),
                linear_color_stop(rgb(c2), 1.0),
            )));
        }
    }
    if let Some((c, pos)) = stops.last().copied()
        && pos < 1.0
    {
        root = root.child(div().h_full().flex_grow(1.0 - pos).bg(rgb(c)));
    }
    let _ = vertical;
    root
}

/// A left→right gradient bar with rounded corners.
pub fn gradient_bar(stops: &[(u32, f32)], p: &Palette) -> Div {
    div()
        .relative()
        .w_full()
        .rounded(px(2.0))
        .overflow_hidden()
        .child(
            div()
                .h(px(3.0))
                .child(gradient_strip(stops, 90.0, false, p)),
        )
}

/// An absolutely positioned gradient fill for a `relative()` parent.
pub fn gradient_fill(stops: &[(u32, f32)], angle: f32, p: &Palette) -> Div {
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w_full()
        .h_full()
        .child(gradient_strip(stops, angle, false, p))
}

/// Panel-coloured card with a gradient border (summary strips and primary rings).
pub fn gradient_frame(stops: &[(u32, f32)], radius: f32, thickness: f32, p: &Palette) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .p(px(thickness))
        .overflow_hidden()
        .child(gradient_fill(stops, 90.0, p))
}

#[derive(Debug, Clone, Copy)]
pub enum Glow {
    SessionsViolet,
    SessionsPink,
    PlayViolet,
    PlayPink,
    PlayAmber,
}

impl Glow {
    fn file(self) -> &'static str {
        match self {
            Self::SessionsViolet => "sessions_glow",
            Self::SessionsPink => "sessions_glow_pink",
            Self::PlayViolet => "play_violet",
            Self::PlayPink => "play_pink",
            Self::PlayAmber => "play_amber",
        }
    }
}

/// Full-bleed radial wash derived from the active theme's RadialGradientBrush.
pub fn glow(p: &Palette, kind: Glow) -> gpui::Img {
    let path = SharedString::from(format!("glow/{}/{}.png", p.id, kind.file()));
    img(path)
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .object_fit(ObjectFit::Fill)
}

pub fn primary_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    primary_button_sized(id, label, palette, 13.0, 22.0, 9.0, None)
}

/// Primary action: theme outline gradient (2px), panel fill, hover Panel2.
pub fn primary_button_sized(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
    min_width: Option<f32>,
) -> Stateful<Div> {
    let label = label.into();
    let outline = extra(palette.id).outline;
    let mut root = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .group(id)
        .relative()
        .rounded(px(8.0))
        .p(px(2.0))
        .overflow_hidden()
        .active(|style| style.opacity(0.72));
    if let Some(width) = min_width {
        root = root.min_w(px(width));
    }
    root.child(gradient_fill(outline, 90.0, palette)).child(
        div()
            .group_hover(id, |style| style.bg(rgb(palette.panel2)))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .px(px((pad_x - 2.0).max(0.0)))
            .py(px((pad_y - 2.0).max(0.0)))
            .rounded(px(6.0))
            .bg(rgb(palette.panel))
            .text_color(rgb(palette.text))
            .text_size(px(font_size))
            .font_weight(FontWeight::SEMIBOLD)
            .child(label),
    )
}

pub fn secondary_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    secondary_button_sized(id, label, palette, 13.0, 16.0, 8.0)
}

/// Secondary action: Panel2 fill, 1px line border.
pub fn secondary_button_sized(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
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
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(8.0))
        .bg(rgb(palette.panel2))
        .border_1()
        .border_color(rgb(palette.line))
        .text_color(rgb(palette.text))
        .text_size(px(font_size))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.border_color(rgb(palette.accent)).opacity(0.86))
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
        .min_h(px(34.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(palette.panel2))
        .border_1()
        .border_color(rgb(palette.line))
        .text_color(rgb(palette.text))
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.border_color(rgb(palette.accent)).opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(
            svg()
                .path(icon_path)
                .size(px(14.0))
                .text_color(rgb(palette.accent)),
        )
        .child(div().ml(px(7.0)).child(label))
}

pub fn ghost_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    ghost_button_sized(id, label, palette, 13.0, 10.0, 6.0)
}

/// Quiet action: muted text, transparent, outline ring appears on hover.
pub fn ghost_button_sized(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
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
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(8.0))
        .border_1()
        .border_color(gpui::rgba(0x00000000))
        .text_color(rgb(palette.muted))
        .text_size(px(font_size))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.border_color(rgb(palette.accent)).opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(label)
}

pub fn danger_button(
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
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(palette.danger))
        .text_color(rgb(palette.danger))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.86).bg(rgb(palette.danger).opacity(0.12)))
        .active(|style| style.opacity(0.72).bg(rgb(palette.danger).opacity(0.2)))
        .child(label)
}

pub fn card(palette: &Palette) -> Div {
    div()
        .bg(rgb(palette.play_card))
        .border_1()
        .border_color(rgb(palette.line))
        .rounded(px(16.0))
}

/// Ordinary panel card: PanelBrush, 1px LineBrush.
pub fn panel_card(palette: &Palette, radius: f32) -> Div {
    div()
        .bg(rgb(palette.panel))
        .border_1()
        .border_color(rgb(palette.line))
        .rounded(px(radius))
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

pub fn divider(palette: &Palette) -> Div {
    div()
        .w_full()
        .h(px(1.0))
        .bg(rgb(palette.line))
        .opacity(0.65)
}

pub fn chip(text: impl Into<SharedString>, color: u32, p: &Palette) -> Div {
    div()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(3.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(text.into())
}

pub fn pill(text: impl Into<SharedString>) -> Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(99.0))
        .bg(gpui::rgba(0x000000B3))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui::white())
        .child(text.into())
}

/// Read-only dropdown/input look used by the shell's visual parity pass.
pub fn field_box(text: impl Into<SharedString>, width: f32, arrow: bool, p: &Palette) -> Div {
    div()
        .h(px(30.0))
        .w(px(width))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(4.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(12.0))
        .text_color(rgb(p.text))
        .child(text.into())
        .when(arrow, |this| {
            this.child(
                div()
                    .text_size(px(10.0))
                    .text_color(rgb(p.muted))
                    .child("▾"),
            )
        })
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
        .min_h(px(44.0))
        .flex()
        .flex_col()
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(12.0))
        .bg(rgb(palette.play_card))
        .border_1()
        .border_color(rgb(palette.line))
        .hover(|style| style.border_color(rgb(palette.accent)))
        .active(|style| style.bg(rgb(palette.panel2)))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.muted))
                .child(heading),
        )
        .child(
            div()
                .mt(px(5.0))
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(title),
        )
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(11.0))
                .text_color(rgb(palette.muted))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(detail),
        )
        .child(
            div()
                .mt(px(9.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("Open in Ports"),
        )
}

/// A 220px "recently played" tile on Play: same PlayTile chrome, shorter copy.
pub fn recent_tile(
    id: &'static str,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let title = title.into();
    let detail = detail.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(title.clone())
        .cursor_pointer()
        .flex()
        .flex_col()
        .w(px(220.0))
        .min_h(px(44.0))
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(12.0))
        .bg(rgb(palette.play_card))
        .border_1()
        .border_color(rgb(palette.line))
        .hover(|style| style.border_color(rgb(palette.accent)))
        .active(|style| style.bg(rgb(palette.panel2)))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(title),
        )
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(11.0))
                .text_color(rgb(palette.muted))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(detail),
        )
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("Open in Ports"),
        )
}
