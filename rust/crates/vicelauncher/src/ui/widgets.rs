use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, Div, FontWeight, ObjectFit, Rgba, Role, SharedString, Stateful,
    div, img, linear_color_stop, linear_gradient, px, rgb, rgba, svg,
};
use std::time::Duration;

use super::palette::Palette;

type StripSpec = (f32, Option<u32>, Option<(u32, u32)>);

/// Maps a multi-stop theme gradient onto GPUI's two-stop primitive as contiguous
/// flex segments. `corners` is `(top_left, top_right, bottom_left, bottom_right)`
/// in pixels; each segment rounds only the corners it actually touches, because
/// GPUI's `overflow_hidden` clips to a rectangle rather than the rounded shape.
pub fn gradient_strip_corners(
    stops: &[(u32, f32)],
    angle: f32,
    vertical: bool,
    corners: (f32, f32, f32, f32),
    p: &Palette,
) -> Div {
    let mut root = if vertical {
        div().flex().flex_col().w_full().h_full()
    } else {
        div().flex().w_full().h_full()
    };
    if stops.is_empty() {
        return round_corners(root.bg(rgb(p.window)), corners);
    }
    let mut specs: Vec<StripSpec> = Vec::new();
    if stops[0].1 > 0.0 {
        specs.push((stops[0].1, Some(stops[0].0), None));
    }
    for pair in stops.windows(2) {
        let (c1, p1) = pair[0];
        let (c2, p2) = pair[1];
        let width = (p2 - p1).max(0.0);
        if width > 0.0 {
            specs.push((width, None, Some((c1, c2))));
        }
    }
    if let Some((c, pos)) = stops.last().copied()
        && pos < 1.0
    {
        specs.push((1.0 - pos, Some(c), None));
    }
    let count = specs.len();
    for (index, (grow, solid, grad)) in specs.into_iter().enumerate() {
        let mut segment = if vertical {
            div().w_full().flex_grow(grow)
        } else {
            div().h_full().flex_grow(grow)
        };
        segment = match (solid, grad) {
            (Some(color), _) => segment.bg(rgb(color)),
            (_, Some((c1, c2))) => segment.bg(linear_gradient(
                angle,
                linear_color_stop(rgb(c1), 0.0),
                linear_color_stop(rgb(c2), 1.0),
            )),
            _ => segment,
        };
        let first = index == 0;
        let last = index + 1 == count;
        let (tl, tr, bl, br) = corners;
        let local = if vertical {
            (
                if first { tl } else { 0.0 },
                if first { tr } else { 0.0 },
                if last { bl } else { 0.0 },
                if last { br } else { 0.0 },
            )
        } else {
            (
                if first { tl } else { 0.0 },
                if last { tr } else { 0.0 },
                if first { bl } else { 0.0 },
                if last { br } else { 0.0 },
            )
        };
        root = root.child(round_corners(segment, local));
    }
    root
}

fn round_corners(el: Div, corners: (f32, f32, f32, f32)) -> Div {
    let (tl, tr, bl, br) = corners;
    el.rounded_tl(px(tl))
        .rounded_tr(px(tr))
        .rounded_bl(px(bl))
        .rounded_br(px(br))
}

/// A gradient strip whose four outer corners are rounded.
pub fn gradient_strip_rounded(
    stops: &[(u32, f32)],
    angle: f32,
    radius: f32,
    vertical: bool,
    p: &Palette,
) -> Div {
    gradient_strip_corners(stops, angle, vertical, (radius, radius, radius, radius), p)
}

const INDETERMINATE_BAR_FRACTION: f32 = 0.24;

fn indeterminate_position(t: f32) -> f32 {
    let travel = 1.0 - INDETERMINATE_BAR_FRACTION;
    (0.5 - 0.5 * (t * std::f32::consts::TAU).cos()) * travel
}

/// Indeterminate progress: a small gradient bar that sweeps from the left edge to the
/// right edge and back, instead of flashing the whole track.
pub fn indeterminate_progress_bar(
    anim_id: SharedString,
    stops: &'static [(u32, f32)],
    p: &Palette,
) -> Div {
    div().relative().w_full().h_full().flex_none().child(
        div()
            .absolute()
            .top(px(0.0))
            .bottom(px(0.0))
            .left(gpui::relative(0.0))
            .w(gpui::relative(INDETERMINATE_BAR_FRACTION))
            .rounded(px(2.0))
            .overflow_hidden()
            .child(gradient_strip_rounded(stops, 90.0, 2.0, false, p))
            .with_animation(
                anim_id,
                Animation::new(Duration::from_millis(1600))
                    .repeat()
                    .with_max_fps(60.0),
                move |el, t| el.left(gpui::relative(indeterminate_position(t))),
            ),
    )
}

/// A left->right gradient bar with rounded corners.
pub fn gradient_bar(stops: &[(u32, f32)], p: &Palette) -> Div {
    div().w_full().child(
        div()
            .h(px(3.0))
            .child(gradient_strip_rounded(stops, 90.0, 2.0, false, p)),
    )
}

/// Panel-coloured card with a gradient border (summary strips and primary rings).
pub fn gradient_frame(stops: &[(u32, f32)], radius: f32, thickness: f32, p: &Palette) -> Div {
    div().relative().rounded(px(radius)).p(px(thickness)).child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .child(gradient_strip_corners(
                stops,
                90.0,
                false,
                (radius, radius, radius, radius),
                p,
            )),
    )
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

/// Packs a palette hex and an alpha byte into an RGBA colour.
pub fn with_alpha(color: u32, alpha: u8) -> Rgba {
    rgba((color << 8) | alpha as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Info,
    Warning,
    Danger,
    Neutral,
}

pub fn tone_color(tone: Tone, p: &Palette) -> u32 {
    match tone {
        Tone::Success => p.success,
        Tone::Info => p.accent,
        Tone::Warning => p.warn,
        Tone::Danger => p.danger,
        Tone::Neutral => p.muted,
    }
}

/// Compact tinted status pill with a leading coloured dot.
pub fn status_chip(text: impl Into<SharedString>, tone: Tone, p: &Palette) -> Div {
    let color = tone_color(tone, p);
    div()
        .flex()
        .items_center()
        .flex_none()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(99.0))
        .bg(with_alpha(color, 0x24))
        .border_1()
        .border_color(with_alpha(color, 0x66))
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(
            div()
                .size(px(5.0))
                .rounded(px(99.0))
                .bg(rgb(color))
                .mr(px(5.0)),
        )
        .child(text.into())
}

/// Read-only switch look for settings and option rows.
pub fn switch(on: bool, p: &Palette) -> Div {
    let track = div()
        .flex_none()
        .w(px(34.0))
        .h(px(18.0))
        .rounded(px(99.0))
        .bg(if on { rgb(p.accent) } else { rgb(p.panel2) })
        .border_1()
        .border_color(if on { rgb(p.accent) } else { rgb(p.line) })
        .flex()
        .items_center()
        .px(px(2.0));
    let knob = div().size(px(14.0)).rounded(px(99.0)).bg(if on {
        rgb(p.accent_text)
    } else {
        rgb(p.muted)
    });
    if on {
        track.justify_end().child(knob)
    } else {
        track.justify_start().child(knob)
    }
}

/// Centered placeholder card for empty catalogues, lists and reports.
pub fn empty_state(
    icon_path: &'static str,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    p: &Palette,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(22.0))
        .py(px(28.0))
        .rounded(px(14.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .size(px(42.0))
                .rounded(px(12.0))
                .bg(with_alpha(p.accent, 0x22))
                .border_1()
                .border_color(with_alpha(p.accent, 0x55))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(icon_path)
                        .size(px(20.0))
                        .text_color(rgb(p.accent)),
                ),
        )
        .child(
            div()
                .mt(px(12.0))
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(4.0))
                .max_w(px(440.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .text_align(gpui::TextAlign::Center)
                .child(body.into()),
        )
}

/// Inline empty row for secondary sections such as Save Manager lists.
pub fn empty_note(icon_path: &'static str, text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(11.0))
        .rounded(px(10.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(rgb(p.line))
        .child(
            svg()
                .path(icon_path)
                .size(px(15.0))
                .text_color(rgb(p.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .whitespace_normal()
                .line_height(px(16.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(text.into()),
        )
}

/// A layout-stable hover shell: the invisible sizer fixes the button's footprint, and
/// the visible copy grows around it on hover/press without moving neighbours.
pub fn hover_scale_shell(
    id: impl Into<SharedString>,
    grow_x: f32,
    grow_y: f32,
    sizer: Div,
    visual: Div,
) -> Stateful<Div> {
    let group: SharedString = id.into();
    let hover_group = group.clone();
    div()
        .id(group.clone())
        .group(group)
        .relative()
        .flex()
        .child(sizer.opacity(0.0))
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .group_hover(hover_group, move |style| {
                    style
                        .top(px(-grow_y))
                        .bottom(px(-grow_y))
                        .left(px(-grow_x))
                        .right(px(-grow_x))
                })
                .flex()
                .child(visual.size_full()),
        )
}

fn hover_grow(label: &str, extra: f32) -> (f32, f32) {
    let grow_x = (label.chars().count() as f32 * 0.26 + extra).clamp(2.0, 10.0);
    (grow_x, 1.5)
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
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut base = div()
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
            .font_weight(FontWeight::SEMIBOLD);
        if fill {
            base = base.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            base.group_hover(group, move |style| {
                style.border_color(rgb(palette.accent)).opacity(0.86)
            })
            .child(
                div()
                    .group_hover(label_group, move |style| {
                        style.text_size(px(font_size + 1.0))
                    })
                    .text_size(px(font_size))
                    .child(label.clone()),
            )
        } else {
            base.text_size(px(font_size)).child(label.clone())
        }
    };
    let group: SharedString = id.into();
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    let (grow_x, grow_y) = hover_grow(&label, 1.2);
    hover_scale_shell(group, grow_x, grow_y, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.72))
}

/// Secondary action with a theme-coloured SVG before the label.
pub fn secondary_icon_button(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    secondary_icon_button_sized(id, icon_path, label, palette, 12.5, 12.0, 8.0)
}

pub fn secondary_icon_button_sized(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    let label = label.into();
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut base = div()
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
            .font_weight(FontWeight::SEMIBOLD);
        if fill {
            base = base.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            base.group_hover(group, move |style| {
                style.border_color(rgb(palette.accent)).opacity(0.86)
            })
            .child(
                svg()
                    .path(icon_path)
                    .size(px(font_size + 1.5))
                    .text_color(rgb(palette.accent)),
            )
            .child(
                div()
                    .ml(px(7.0))
                    .group_hover(label_group, move |style| {
                        style.text_size(px(font_size + 1.0))
                    })
                    .text_size(px(font_size))
                    .child(label.clone()),
            )
        } else {
            base.text_size(px(font_size))
                .child(
                    svg()
                        .path(icon_path)
                        .size(px(font_size + 1.5))
                        .text_color(rgb(palette.accent)),
                )
                .child(div().ml(px(7.0)).child(label.clone()))
        }
    };
    let group: SharedString = id.into();
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    let (grow_x, grow_y) = hover_grow(&label, 2.4);
    hover_scale_shell(group, grow_x, grow_y, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.72))
}

/// Quiet action with a theme-coloured SVG before the label.
pub fn ghost_icon_button(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    ghost_icon_button_sized(id, icon_path, label, palette, 13.0, 10.0, 6.0)
}

pub fn ghost_icon_button_sized(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    let label = label.into();
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut base = div()
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(32.0))
            .px(px(pad_x))
            .py(px(pad_y))
            .rounded(px(8.0))
            .border_1()
            .border_color(rgba(0x00000000))
            .text_color(rgb(palette.muted))
            .text_size(px(font_size))
            .font_weight(FontWeight::SEMIBOLD);
        if fill {
            base = base.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            base.group_hover(group, move |style| {
                style.border_color(rgb(palette.accent)).opacity(0.86)
            })
            .child(
                svg()
                    .path(icon_path)
                    .size(px(font_size + 1.5))
                    .text_color(rgb(palette.accent)),
            )
            .child(
                div()
                    .ml(px(7.0))
                    .group_hover(label_group, move |style| {
                        style.text_size(px(font_size + 1.0))
                    })
                    .text_size(px(font_size))
                    .child(label.clone()),
            )
        } else {
            base.text_size(px(font_size))
                .child(
                    svg()
                        .path(icon_path)
                        .size(px(font_size + 1.5))
                        .text_color(rgb(palette.accent)),
                )
                .child(div().ml(px(7.0)).child(label.clone()))
        }
    };
    let group: SharedString = id.into();
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    let (grow_x, grow_y) = hover_grow(&label, 2.4);
    hover_scale_shell(group, grow_x, grow_y, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.72))
}

/// Destructive action with a danger-tinted SVG before the label.
pub fn danger_icon_button(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut base = div()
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
            .font_weight(FontWeight::SEMIBOLD);
        if fill {
            base = base.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            base.group_hover(group, move |style| {
                style.opacity(0.86).bg(rgb(palette.danger).opacity(0.12))
            })
            .child(
                svg()
                    .path(icon_path)
                    .size(px(14.0))
                    .text_color(rgb(palette.danger)),
            )
            .child(
                div()
                    .ml(px(7.0))
                    .group_hover(label_group, move |style| style.text_size(px(13.5)))
                    .text_size(px(12.5))
                    .child(label.clone()),
            )
        } else {
            base.text_size(px(12.5))
                .child(
                    svg()
                        .path(icon_path)
                        .size(px(14.0))
                        .text_color(rgb(palette.danger)),
                )
                .child(div().ml(px(7.0)).child(label.clone()))
        }
    };
    let group: SharedString = id.into();
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    let (grow_x, grow_y) = hover_grow(&label, 2.4);
    hover_scale_shell(group, grow_x, grow_y, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.72))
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
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut base = div()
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
            .font_weight(FontWeight::SEMIBOLD);
        if fill {
            base = base.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            base.group_hover(group, move |style| {
                style.border_color(rgb(palette.accent)).opacity(0.86)
            })
            .child(
                div()
                    .group_hover(label_group, move |style| {
                        style.text_size(px(font_size + 1.0))
                    })
                    .text_size(px(font_size))
                    .child(label.clone()),
            )
        } else {
            base.text_size(px(font_size)).child(label.clone())
        }
    };
    let group: SharedString = id.into();
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    let (grow_x, grow_y) = hover_grow(&label, 1.2);
    hover_scale_shell(group, grow_x, grow_y, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.72))
}

pub fn danger_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut base = div()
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
            .font_weight(FontWeight::SEMIBOLD);
        if fill {
            base = base.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            base.group_hover(group, move |style| {
                style.opacity(0.86).bg(rgb(palette.danger).opacity(0.12))
            })
            .child(
                div()
                    .group_hover(label_group, move |style| style.text_size(px(13.5)))
                    .text_size(px(12.5))
                    .child(label.clone()),
            )
        } else {
            base.text_size(px(12.5)).child(label.clone())
        }
    };
    let group: SharedString = id.into();
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    let (grow_x, grow_y) = hover_grow(&label, 1.2);
    hover_scale_shell(group, grow_x, grow_y, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.72))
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
                .flex()
                .items_center()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("Open in Ports")
                .child(
                    svg()
                        .path("icons/arrow-up-right.svg")
                        .size(px(11.0))
                        .ml(px(4.0))
                        .text_color(rgb(palette.accent)),
                ),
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
                .flex()
                .items_center()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("Open in Ports")
                .child(
                    svg()
                        .path("icons/arrow-up-right.svg")
                        .size(px(11.0))
                        .ml(px(4.0))
                        .text_color(rgb(palette.accent)),
                ),
        )
}

/// Shared entrance animation for staggered lists: 140 ms rise per item with a
/// 16 ms stagger (capped at 8 items, so the whole reveal stays under ~270 ms).
pub fn stagger_animation(index: usize) -> Animation {
    let delay_ms = (index.min(8) as u64) * 16;
    let total_ms = 140 + delay_ms;
    let delay = delay_ms as f32 / total_ms as f32;
    Animation::new(Duration::from_millis(total_ms))
        .with_easing(move |t| {
            let local = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
            1.0 - (1.0 - local).powi(3)
        })
        .with_max_fps(60.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_alpha_appends_alpha_byte() {
        assert_eq!(with_alpha(0x112233, 0xFF), rgba(0x112233FF));
        assert_eq!(with_alpha(0x000000, 0x00), rgba(0x00000000));
    }

    #[test]
    fn indeterminate_bar_sweeps_out_and_back_inside_the_track() {
        let travel = 1.0 - INDETERMINATE_BAR_FRACTION;
        assert_eq!(indeterminate_position(0.0), 0.0);
        assert!((indeterminate_position(0.25) - travel * 0.5).abs() < 1e-5);
        assert!((indeterminate_position(0.5) - travel).abs() < 1e-5);
        assert!((indeterminate_position(0.75) - travel * 0.5).abs() < 1e-5);
        assert_eq!(indeterminate_position(1.0), 0.0);
    }

    #[test]
    fn stagger_holds_early_items_then_reveals_and_finishes() {
        let first = stagger_animation(0);
        assert_eq!((first.easing)(0.0), 0.0);
        assert_eq!((first.easing)(1.0), 1.0);
        let last = stagger_animation(8);
        let delay = 128.0 / 268.0;
        assert_eq!((last.easing)(delay * 0.5), 0.0);
        assert!((last.easing)(delay + (1.0 - delay) * 0.5) > 0.5);
        assert_eq!((last.easing)(1.0), 1.0);
    }
}
