use crate::ui::language::{ParentElement, as_is};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationElement, AnimationExt as _, AnimationPhase, AnyElement, BoxShadow, Div,
    FontWeight, ObjectFit, Rgba, Role, SharedString, SpringAnimation, SpringConfig, Stateful, div,
    img, linear_color_stop, linear_gradient, px, rgb, rgba, svg,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::palette::Palette;
use super::text_edit::TextEdit;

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

/// Seconds one sweep of a bar without a known length takes.
const SWEEP_SECONDS: f32 = 1.6;

/// Where every such bar is in its sweep now. They share one clock, so bars that are on screen
/// together move together, whenever each of them appeared.
fn sweep_phase() -> f32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let passed = START.get_or_init(std::time::Instant::now).elapsed();
    ((passed.as_millis() % (SWEEP_SECONDS * 1000.0) as u128) as f32) / (SWEEP_SECONDS * 1000.0)
}

const GLIDE_TIME: Duration = Duration::from_millis(220);

/// The filled part of a bar on its way to a new length.
#[derive(Debug, Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    /// Tells one move from the next.
    run: usize,
}

impl Glide {
    fn at(&self, now: Instant) -> f32 {
        let passed = now.duration_since(self.start).as_secs_f32();
        let left = 1.0 - (passed / GLIDE_TIME.as_secs_f32()).min(1.0);
        self.to + (self.from - self.to) * left.powi(3)
    }

    /// Heads for `to` from wherever the bar is now.
    fn head_for(&mut self, to: f32, now: Instant) {
        if to != self.to {
            *self = Self {
                from: self.at(now),
                to,
                start: now,
                run: self.run + 1,
            };
        }
    }
}

thread_local! {
    /// How long every bar was drawn last, by its id. There are only as many as there are bars.
    static GLIDES: RefCell<HashMap<SharedString, Glide>> = RefCell::new(HashMap::new());
}

/// Draws the filled part of a bar `share` (0 to 1) of its track wide. When that changes, it
/// glides there; the first time it is simply there. `every_frame` is for a short move after a
/// click; bars that move on their own for minutes get by with 60 pictures a second.
pub fn glide_width(
    id: impl Into<SharedString>,
    share: f32,
    every_frame: bool,
    fill: Div,
) -> AnyElement {
    let (id, now) = (id.into(), Instant::now());
    let glide = GLIDES.with_borrow_mut(|glides| {
        let glide = glides.entry(id.clone()).or_insert(Glide {
            from: share,
            to: share,
            start: now,
            run: 0,
        });
        glide.head_for(share, now);
        *glide
    });
    let fill = fill.w(gpui::relative(glide.at(now)));
    if glide.from == glide.to || now.duration_since(glide.start) >= GLIDE_TIME {
        return fill.into_any_element();
    }
    let timing = Animation::new(GLIDE_TIME);
    fill.with_animation(
        SharedString::from(format!("{id}-glide-{}", glide.run)),
        if every_frame {
            timing
        } else {
            timing.with_max_fps(60.0)
        },
        // By its own clock: drawn anew half way, it must not start over.
        move |el, t| {
            let share = if t < 1.0 {
                glide.at(Instant::now())
            } else {
                glide.to
            };
            el.w(gpui::relative(share))
        },
    )
    .into_any_element()
}

/// A bar in its track: filled to `percent`, or sweeping while nothing can say how far it is.
pub fn progress_track(
    id: SharedString,
    percent: Option<f64>,
    height: f32,
    stops: &'static [(u32, f32)],
    p: &Palette,
) -> Div {
    let track = div()
        .relative()
        .w_full()
        .h(px(height))
        .rounded(px(height / 2.0))
        .overflow_hidden()
        .bg(rgb(p.panel2));
    match percent {
        Some(percent) => {
            let share = (percent / 100.0).clamp(0.0, 1.0) as f32;
            // Less than before is the next job, which starts where it starts.
            GLIDES.with_borrow_mut(|glides| {
                if glides.get(&id).is_some_and(|glide| share < glide.to) {
                    glides.remove(&id);
                }
            });
            let fill = div()
                .h_full()
                .rounded(px(height / 2.0))
                .overflow_hidden()
                .child(gradient_strip_rounded(stops, 90.0, height / 2.0, false, p));
            track.child(glide_width(id, share, false, fill))
        }
        None => {
            GLIDES.with_borrow_mut(|glides| glides.remove(&id));
            track.child(indeterminate_progress_bar(id, stops, p))
        }
    }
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
                move |el, _| el.left(gpui::relative(indeterminate_position(sweep_phase()))),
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
    if p.reduced_effects {
        return div()
            .relative()
            .rounded(px(radius))
            .p(px(thickness))
            .bg(rgb(p.line));
    }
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

/// Full-bleed radial wash derived from the active theme's RadialGradientBrush.
pub fn glow(p: &Palette, kind: Glow) -> gpui::Img {
    let extra = super::palette_extra::extra(p.id);
    let radial = match kind {
        Glow::SessionsViolet => &extra.sessions_glow,
        Glow::SessionsPink => &extra.sessions_glow_pink,
        Glow::PlayViolet => &extra.play_violet,
        Glow::PlayPink => &extra.play_pink,
        Glow::PlayAmber => &extra.play_amber,
    };
    img(super::art::glow(p.id, radial))
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .object_fit(ObjectFit::Fill)
        .opacity(if p.reduced_effects { 0.0 } else { 1.0 })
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
        Tone::Info => chart_ink(p),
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
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(99.0))
        .bg(with_alpha(color, 0x24))
        .border_1()
        .border_color(with_alpha(color, 0x66))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(
            div()
                .size(px(5.0))
                .rounded(px(99.0))
                .bg(rgb(color))
                .mr(px(4.0)),
        )
        .child(text.into())
}

/// Switch look for settings and option rows. The stable `id` keeps the spring state
/// across renders, so a toggle slides and eases its colours instead of snapping.
pub fn switch(id: impl Into<SharedString>, on: bool, p: &Palette) -> impl IntoElement {
    let id = id.into();
    let config = SpringConfig::new(520.0, 34.0, 1.0);
    let off_bg = rgb(p.panel2);
    let on_bg = rgb(p.accent);
    let off_border = rgb(p.line);
    let on_border = rgb(p.accent);
    let off_knob = rgb(p.muted);
    let on_knob = rgb(p.accent_text);
    const KNOB_TRAVEL: f32 = 14.0;

    let knob = div()
        .relative()
        .size(px(14.0))
        .rounded(px(99.0))
        .with_spring(
            SharedString::from(format!("switch-knob-{id}")),
            SpringAnimation::new(config).to(on),
            move |el, phase: AnimationPhase| {
                let t = phase.clamp(0.0..=1.0).0;
                el.left(px(KNOB_TRAVEL * t))
                    .bg(phase.interpolate_clamped(off_knob, on_knob))
            },
        );

    div()
        .flex_none()
        .w(px(34.0))
        .h(px(18.0))
        .rounded(px(99.0))
        .border_1()
        .flex()
        .items_center()
        .px(px(2.0))
        .with_spring(
            SharedString::from(format!("switch-track-{id}")),
            SpringAnimation::new(config).to(on),
            move |el: Div, phase: AnimationPhase| {
                el.bg(phase.interpolate_clamped(off_bg, on_bg))
                    .border_color(phase.interpolate_clamped(off_border, on_border))
            },
        )
        .child(knob)
}

/// Centered placeholder card for empty catalogues, lists and reports.
pub fn empty_state(
    icon_path: &'static str,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    p: &Palette,
) -> Div {
    let body: SharedString = body.into();
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(24.0))
        .py(px(24.0))
        .child(
            div()
                .relative()
                .child(super::art::thumb(icon_path, 112.0, 16.0))
                .child(
                    div()
                        .absolute()
                        .right(px(-12.0))
                        .bottom(px(-12.0))
                        .size(px(40.0))
                        .rounded(px(10.0))
                        .bg(rgb(p.panel2))
                        .map(|badge| raised(badge, p))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path(icon_path).size(px(20.0)).text_color(rgb(p.text))),
                ),
        )
        .child(
            div()
                .mt(px(24.0))
                .max_w(px(440.0))
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .text_align(gpui::TextAlign::Center)
                .child(title.into()),
        )
        .when(!body.is_empty(), |this| {
            this.child(
                div()
                    .mt(px(4.0))
                    .max_w(px(440.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .text_align(gpui::TextAlign::Center)
                    .child(body),
            )
        })
}

/// Inline empty row for secondary sections such as Save Manager lists.
pub fn empty_note(icon_path: &'static str, text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(12.0))
        .rounded(px(10.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(rgb(p.line))
        .child(
            svg()
                .path(icon_path)
                .size(px(15.0))
                .text_color(rgb(chart_ink(p))),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .whitespace_normal()
                .line_height(px(16.0))
                .text_size(px(11.0))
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerFilled,
}

/// The gradient outline every main action wears. Call it before adding the label.
pub fn primary_frame(button: Stateful<Div>, p: &Palette) -> Stateful<Div> {
    let layer = || div().absolute().top(px(0.0)).left(px(0.0)).size_full();
    button
        .relative()
        .rounded(px(8.0))
        .text_color(rgb(p.text))
        .child(layer().child(gradient_strip_corners(
            super::palette_extra::extra(p.id).outline,
            90.0,
            false,
            (8.0, 8.0, 8.0, 8.0),
            p,
        )))
        .child(
            layer()
                .p(px(2.0))
                .child(div().size_full().rounded(px(6.0)).bg(rgb(p.panel))),
        )
}

/// The one shape behind every secondary, ghost and danger button (`BtnBase` in Common.xaml):
/// radius 8, at least 32 px high, and only its outline changes on hover.
#[allow(clippy::too_many_arguments)]
fn flat_button(
    id: SharedString,
    kind: ButtonKind,
    icon_path: Option<&'static str>,
    label: SharedString,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    let (text, icon, border, hover_border) = match kind {
        ButtonKind::Primary => (palette.text, palette.text, rgba(0x00000000), palette.accent),
        ButtonKind::Secondary => (
            palette.text,
            palette.muted,
            rgb(palette.line),
            palette.muted,
        ),
        ButtonKind::Ghost => (
            palette.muted,
            palette.muted,
            rgba(0x00000000),
            palette.muted,
        ),
        ButtonKind::Danger => (
            palette.danger,
            palette.danger,
            rgb(palette.danger),
            palette.danger,
        ),
        ButtonKind::DangerFilled => (
            palette.window,
            palette.window,
            rgb(palette.danger),
            palette.danger,
        ),
    };
    let danger_wash = rgb(palette.danger).opacity(0.12);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px(px(space(pad_x)))
        .py(px(space(pad_y)))
        .rounded(px(10.0))
        .border_1()
        .border_color(border)
        .whitespace_nowrap()
        .text_color(rgb(text))
        .text_size(px(type_size(font_size)))
        .when(kind == ButtonKind::Secondary, |this| {
            this.bg(rgb(palette.panel2))
        })
        .when(kind == ButtonKind::DangerFilled, |this| {
            this.bg(rgb(palette.danger))
        })
        .when(kind == ButtonKind::Primary, |this| {
            primary_frame(this.border_0(), palette)
        })
        .when(
            kind != ButtonKind::Secondary && kind != ButtonKind::Ghost,
            |this| this.font_weight(FontWeight::SEMIBOLD),
        )
        .hover(move |style| {
            let style = style.border_color(rgb(hover_border)).opacity(0.86);
            if kind == ButtonKind::Danger {
                style.bg(danger_wash)
            } else {
                style
            }
        })
        .active(|style| style.opacity(0.72))
        .when_some(icon_path, |this, path| {
            this.gap(px(8.0)).child(
                svg()
                    .flex_none()
                    .path(path)
                    .size(px(font_size + 1.5))
                    .text_color(rgb(icon)),
            )
        })
        .child(label)
}

/// How a control that cannot be used right now looks; give it no click handler.
pub fn disabled(button: Stateful<Div>) -> Stateful<Div> {
    button.opacity(0.38).cursor_default()
}

/// A dialog's button: filled for the main action, the secondary look for the rest.
pub fn action_button(
    id: impl Into<SharedString>,
    icon_path: Option<&'static str>,
    label: impl Into<SharedString>,
    primary: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let kind = if primary {
        ButtonKind::Primary
    } else {
        ButtonKind::Secondary
    };
    flat_button(
        id.into(),
        kind,
        icon_path,
        label.into(),
        palette,
        13.0,
        12.0,
        6.0,
    )
}

/// Secondary action: Panel2 fill, 1px line border.
pub fn secondary_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    secondary_button_sized(id, label, palette, 13.0, 16.0, 8.0)
}

pub fn secondary_button_sized(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::Secondary,
        None,
        label.into(),
        palette,
        font_size,
        pad_x,
        pad_y,
    )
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
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::Secondary,
        Some(icon_path),
        label.into(),
        palette,
        font_size,
        pad_x,
        pad_y,
    )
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
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::Ghost,
        Some(icon_path),
        label.into(),
        palette,
        font_size,
        pad_x,
        pad_y,
    )
}

/// Destructive action with a danger-tinted SVG before the label.
pub fn danger_icon_button(
    id: &'static str,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::Danger,
        Some(icon_path),
        label.into(),
        palette,
        13.0,
        12.0,
        8.0,
    )
}

/// Quiet action: muted text, transparent, outline ring appears on hover.
pub fn ghost_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    ghost_button_sized(id, label, palette, 13.0, 10.0, 6.0)
}

pub fn ghost_button_sized(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    palette: &Palette,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::Ghost,
        None,
        label.into(),
        palette,
        font_size,
        pad_x,
        pad_y,
    )
}

/// Destructive action with a danger outline.
pub fn danger_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::Danger,
        None,
        label.into(),
        palette,
        13.0,
        16.0,
        8.0,
    )
}

/// A solid red button, for a step that replaces the launcher itself.
pub fn danger_button_filled(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    flat_button(
        id.into(),
        ButtonKind::DangerFilled,
        None,
        label.into(),
        palette,
        13.0,
        16.0,
        8.0,
    )
}

/// Card columns for a grid of this width (`MainWindow.UpdateColumns`): 3, 2 or 1.
pub fn card_columns(width: f32) -> usize {
    if width >= 900.0 {
        3
    } else if width >= 560.0 {
        2
    } else {
        1
    }
}

pub fn card(palette: &Palette) -> Div {
    raised(div(), palette)
        .bg(rgb(palette.play_card))
        .rounded(px(16.0))
}

/// Ordinary panel card.
pub fn panel_card(palette: &Palette, radius: f32) -> Div {
    raised(div(), palette)
        .bg(rgb(palette.panel))
        .rounded(px(radius))
}

fn shadow(palette: &Palette, down: f32, blur: f32, dark: u8, light: u8) -> Vec<BoxShadow> {
    let alpha = if palette.dark { dark } else { light };
    vec![
        BoxShadow::new(px(0.0), px(down), with_alpha(0x000000, alpha).into()).blur_radius(px(blur)),
    ]
}

/// The middle of the three levels: a card on the page. The shadow marks its edge, so the outline
/// only shows where shadows are turned off, for high contrast and reduced effects. The outline
/// keeps its pixel either way, which lets a hover or a selection colour it in.
pub fn raised<E: Styled>(el: E, palette: &Palette) -> E {
    let el = el.border_1();
    if palette.reduced_effects {
        el.border_color(rgb(palette.line))
    } else {
        el.border_color(with_alpha(palette.line, 0x00))
            .shadow(shadow(palette, 3.0, 14.0, 0x4A, 0x1C))
    }
}

/// The top level: menus, dialogs and messages over everything else.
pub fn floating<E: Styled>(el: E, palette: &Palette) -> E {
    if palette.reduced_effects {
        el.border_1().border_color(rgb(palette.muted))
    } else {
        el.border_1()
            .border_color(with_alpha(palette.line, 0xAA))
            .shadow(shadow(palette, 16.0, 44.0, 0x90, 0x38))
    }
}

/// The nearest of the four text sizes: 11 small, 13 body, 16 heading, 24 title. 32 is kept for
/// the big fit and FPS numbers.
pub fn type_size(size: f32) -> f32 {
    match size {
        ..=11.5 => 11.0,
        ..=14.5 => 13.0,
        ..=18.0 => 16.0,
        ..=30.0 => 24.0,
        _ => 32.0,
    }
}

/// The nearest step of the 4, 8, 12, 16, 24 spacing scale.
pub fn space(size: f32) -> f32 {
    match size {
        ..=5.5 => 4.0,
        ..=9.5 => 8.0,
        ..=14.0 => 12.0,
        ..=19.0 => 16.0,
        _ => 24.0,
    }
}

/// Colour for charts and small pictograms. The accent stays free for the main action and for
/// what is selected.
pub fn chart_ink(palette: &Palette) -> u32 {
    super::palette_extra::extra(palette.id).chart2
}

/// A grey shape standing in for something that is still loading.
pub fn skeleton(id: impl Into<SharedString>, width: f32, height: f32, p: &Palette) -> AnyElement {
    div()
        .flex_none()
        .max_w_full()
        .w(px(width))
        .h(px(height))
        .rounded(px((height / 2.0).min(10.0)))
        .bg(rgb(p.line))
        .with_animation(
            id.into(),
            Animation::new(Duration::from_millis(1400))
                .repeat()
                .with_max_fps(30.0),
            |el, t| el.opacity(0.45 + 0.35 * (t * std::f32::consts::TAU).cos().abs()),
        )
        .into_any_element()
}

/// Skeleton of a list: a picture and two lines of text per row.
pub fn skeleton_rows(id: &str, count: usize, side: f32, p: &Palette) -> Div {
    let mut list = div().w_full().flex().flex_col().gap(px(12.0));
    for index in 0..count {
        let part = |name: &str| SharedString::from(format!("{id}-{index}-{name}"));
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(skeleton(part("picture"), side, side, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(skeleton(
                            part("name"),
                            150.0 - (index % 3) as f32 * 24.0,
                            10.0,
                            p,
                        ))
                        .child(skeleton(
                            part("line"),
                            96.0 + (index % 2) as f32 * 22.0,
                            8.0,
                            p,
                        )),
                ),
        );
    }
    list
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
        .text_size(px(11.0))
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
        .px(px(4.0))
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
    field_box_with(
        div()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(text.into()),
        width,
        arrow,
        p,
    )
}

/// Same field shell, with custom content inside (for editable search boxes with a caret).
pub fn field_box_with(
    content: impl gpui::IntoElement,
    width: f32,
    arrow: bool,
    p: &Palette,
) -> Div {
    let mut field = div()
        .h(px(32.0))
        .w(px(width))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(6.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .child(content),
        );
    if arrow {
        field = field.child(
            svg()
                .flex_none()
                .path("icons/chevron-down.svg")
                .size(px(12.0))
                .ml(px(8.0))
                .text_color(rgb(p.muted)),
        );
    }
    field
}

/// Half a second on, half a second off, like a desktop text caret.
pub fn caret_blink_opacity(t: f32) -> f32 {
    if t.rem_euclid(1.0) < 0.5 { 1.0 } else { 0.0 }
}

/// A thin, softly rounded caret. It blinks unless reduced motion is requested.
pub fn blinking_caret(
    anim_id: impl Into<SharedString>,
    height: f32,
    p: &Palette,
    reduce_motion: bool,
) -> gpui::AnyElement {
    let caret = div()
        .flex_none()
        .w(px(1.5))
        .h(px(height.max(10.0)))
        .rounded(px(0.75))
        .bg(rgb(p.text))
        .mx(px(0.5));
    if reduce_motion {
        caret.into_any_element()
    } else {
        caret
            .with_animation(
                anim_id.into(),
                Animation::new(Duration::from_millis(1060))
                    .repeat()
                    .with_max_fps(30.0),
                |el, t| el.opacity(caret_blink_opacity(t)),
            )
            .into_any_element()
    }
}

/// Keeps the cursor in view for a long single-line value, using ellipses at the cut ends.
pub fn caret_window(text: &str, cursor: usize, max_chars: usize) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let max_chars = max_chars.max(8);
    if chars.len() <= max_chars {
        return (text.to_owned(), cursor);
    }
    let mut start = cursor.saturating_sub(max_chars / 2);
    if start + max_chars > chars.len() {
        start = chars.len().saturating_sub(max_chars);
    }
    let end = (start + max_chars).min(chars.len());
    let mut shown = String::new();
    let mut shown_cursor = cursor - start;
    if start > 0 {
        shown.push('…');
        shown_cursor += 1;
    }
    shown.extend(chars[start..end].iter());
    if end < chars.len() {
        shown.push('…');
    }
    (shown, shown_cursor)
}

/// Text with a thin blinking caret at the editing position, and the selection behind it.
pub fn text_with_caret(
    anim_id: impl Into<SharedString>,
    text: &str,
    edit: TextEdit,
    active: bool,
    font_size: f32,
    p: &Palette,
    reduce_motion: bool,
) -> Div {
    if !active {
        return div().child(as_is(text.to_owned()));
    }
    let chars: Vec<char> = text.chars().collect();
    let cursor = edit.cursor.min(chars.len());
    let (from, to) = edit.selection();
    let caret_height = (font_size * 1.12).max(10.0);
    let caret_id = SharedString::from(format!("{}-caret", anim_id.into()));
    let mut col = div().flex().flex_col().w_full();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.chars().count();
        let (left, right) = (from.clamp(start, end), to.clamp(start, end));
        let mut row = div()
            .flex()
            .items_center()
            .min_h(px(caret_height + 2.0))
            .whitespace_nowrap();
        // The caret stands at one end of the selection.
        let caret_after = if cursor == from { 0 } else { 1 };
        for (index, (a, b)) in [(start, left), (left, right), (right, end)]
            .into_iter()
            .enumerate()
        {
            if a < b {
                let part = chars[a..b].iter().collect::<String>();
                row = row.child(
                    div()
                        .flex_none()
                        .when(index == 1, |part| part.bg(with_alpha(p.accent, 0x66)))
                        .child(as_is(part)),
                );
            }
            if index == caret_after && (start..=end).contains(&cursor) {
                row = row.child(blinking_caret(
                    caret_id.clone(),
                    caret_height,
                    p,
                    reduce_motion,
                ));
            }
        }
        col = col.child(row);
        start = end + 1;
    }
    col
}

/// Single-line editable text that keeps the caret visible and blinking.
#[allow(clippy::too_many_arguments)]
pub fn single_line_with_caret(
    anim_id: impl Into<SharedString>,
    text: &str,
    edit: TextEdit,
    active: bool,
    font_size: f32,
    max_chars: usize,
    p: &Palette,
    reduce_motion: bool,
) -> Div {
    if !active {
        return div().child(as_is(text.to_owned()));
    }
    let (shown, cursor) = caret_window(text, edit.cursor, max_chars);
    let edit = edit.shifted(cursor, shown.chars().count());
    text_with_caret(anim_id, &shown, edit, true, font_size, p, reduce_motion)
}

/// How far something travels when it arrives.
const RISE: f32 = 12.0;

/// The timing of things that arrive one after another: each takes 240 ms and starts 26 ms after
/// the one before it. From the tenth on they come together, so a long list never keeps waiting.
pub fn stagger_animation(index: usize) -> Animation {
    let delay_ms = (index.min(10) as u64) * 26;
    let total_ms = 240 + delay_ms;
    let delay = delay_ms as f32 / total_ms as f32;
    Animation::new(Duration::from_millis(total_ms))
        .with_easing(move |t| {
            let local = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
            1.0 - (1.0 - local).powi(3)
        })
        .with_max_fps(60.0)
}

/// Fades in while moving up into place. It plays once for each `id`; a new `id` plays it again.
pub fn rise<E: IntoElement + Styled + 'static>(
    el: E,
    id: impl Into<SharedString>,
    index: usize,
) -> AnimationElement<E> {
    el.with_animation(id.into(), stagger_animation(index), |el, t| {
        el.opacity(t).top(px(RISE * (1.0 - t)))
    })
}

/// Fades in while moving in from the left, for menus and lists along the side.
pub fn slide<E: IntoElement + Styled + 'static>(
    el: E,
    id: impl Into<SharedString>,
    index: usize,
) -> AnimationElement<E> {
    el.with_animation(id.into(), stagger_animation(index), |el, t| {
        el.opacity(t).left(px(-RISE * (1.0 - t)))
    })
}

/// A menu dropping open from the control above it.
pub fn drop_open<E: IntoElement + Styled + 'static>(
    el: E,
    id: impl Into<SharedString>,
) -> AnimationElement<E> {
    el.with_animation(
        id.into(),
        Animation::new(Duration::from_millis(150))
            .with_easing(|t| 1.0 - (1.0 - t).powi(3))
            .with_max_fps(60.0),
        |el, t| el.opacity(t).top(px(-8.0 * (1.0 - t))),
    )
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
    fn a_bar_glides_on_from_where_it_is() {
        let start = Instant::now();
        let after = |share: f32| start + GLIDE_TIME.mul_f32(share);
        let mut glide = Glide {
            from: 0.2,
            to: 0.2,
            start,
            run: 0,
        };
        glide.head_for(0.6, start);
        assert!((glide.at(start) - 0.2).abs() < 1e-4 && glide.run == 1);
        let half = glide.at(after(0.5));
        assert!(half > 0.4 && half < 0.6);
        // The same value again changes nothing; a new one takes over without a jump.
        glide.head_for(0.6, after(0.5));
        assert_eq!(glide.run, 1);
        glide.head_for(0.9, after(0.5));
        assert!((glide.at(after(0.5)) - half).abs() < 1e-4);
        assert!((glide.at(after(1.5)) - 0.9).abs() < 1e-4);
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
    fn caret_blinks_half_the_time_and_stays_inside_a_long_value() {
        assert_eq!(caret_blink_opacity(0.0), 1.0);
        assert_eq!(caret_blink_opacity(0.49), 1.0);
        assert_eq!(caret_blink_opacity(0.5), 0.0);
        assert_eq!(caret_blink_opacity(1.0), 1.0);
        let long: String = "abcdefghijklmnopqrstuvwxyz0123456789".to_owned();
        let (shown, cursor) = caret_window(&long, 18, 12);
        assert!(shown.chars().count() <= 14);
        assert_eq!(shown.chars().nth(cursor), Some('s'));
        assert!(shown.starts_with('…'));
        assert!(shown.ends_with('…'));
        let (tail, cursor) = caret_window(&long, 35, 12);
        assert_eq!(tail.chars().nth(cursor), Some('9'));
        let (short, cursor) = caret_window("abc", 1, 12);
        assert_eq!((short.as_str(), cursor), ("abc", 1));
    }

    #[test]
    fn stagger_holds_early_items_then_reveals_and_finishes() {
        let first = stagger_animation(0);
        assert_eq!((first.easing)(0.0), 0.0);
        assert_eq!((first.easing)(1.0), 1.0);
        let last = stagger_animation(8);
        let delay = 208.0 / 448.0;
        assert_eq!((last.easing)(delay * 0.5), 0.0);
        assert!((last.easing)(delay + (1.0 - delay) * 0.5) > 0.5);
        assert_eq!((last.easing)(1.0), 1.0);
    }
}
