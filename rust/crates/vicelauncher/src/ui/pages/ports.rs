use super::super::pad::PadFocusExt;
use crate::ui::language::{ParentElement, as_is};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, MouseButton, PathBuilder,
    Role, SharedString, Stateful, canvas, div, linear_color_stop, linear_gradient, point, px, rgb,
    rgba, svg,
};
use std::time::Duration;

use super::super::actions::{
    DialogAction, DialogState, PortProgress, PortsFilter, PortsSort, PrimaryAction, PrimaryDoes,
    SearchTarget,
};
use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::palette_extra::{ThemeExtra, extra};
use super::super::widgets;
use vl_services::layout::{Page, Target};
use vl_services::ports::PortRow;

/// Rounding of a row in the list, and of the gold line around the best one.
const ROW_RADIUS: f32 = 8.0;

fn about_list(title: &'static str, items: &[String], color: u32, p: &Palette) -> Div {
    let mut col = div().flex_1().min_w(px(0.0)).flex().flex_col().child(
        div()
            .mb(px(8.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(color))
            .child(title),
    );
    for line in items.iter().take(4) {
        col = col.child(
            div()
                .mb(px(4.0))
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(color))
                        .child("–"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .whitespace_normal()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.text))
                        .child(as_is(line.clone())),
                ),
        );
    }
    if items.len() > 4 {
        col = col.child(
            div()
                .pl(px(16.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(format!("+{} more", items.len() - 4)),
        );
    }
    col
}

fn mini_action(
    id: &'static str,
    label: impl Into<SharedString>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    f: impl Fn(&mut LauncherApp, &mut gpui::Window, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    mini_ghost(label.clone(), p)
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .on_click(cx.listener(move |this, _, window, cx| {
            f(this, window, cx);
            cx.notify();
        }))
        .pad_focus()
}

/// A small button that is only a picture; what it does is in its tooltip.
fn icon_action(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    f: impl Fn(&mut LauncherApp, &mut gpui::Window, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex_none()
        .size(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .hover(|style| style.bg(rgb(p.panel2)))
        .child(svg().path(icon).size(px(14.0)).text_color(rgb(p.text)))
        .tooltip(tip(label, p))
        .on_click(cx.listener(move |this, _, window, cx| {
            f(this, window, cx);
            cx.notify();
        }))
        .pad_focus_ring(6.0)
}

fn install_bar(
    progress: Option<f64>,
    anim_id: SharedString,
    p: &Palette,
    theme: &ThemeExtra,
) -> Div {
    widgets::progress_track(anim_id, progress, 4.0, theme.progress, p).mt(px(4.0))
}

fn launch_menu_item(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    hint: &'static str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    f: impl Fn(&mut LauncherApp, &mut gpui::Window, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .hover(|style| style.bg(rgb(p.panel2)))
        .active(|style| style.opacity(0.8))
        .child(
            div()
                .flex_none()
                .size(px(24.0))
                .rounded(px(6.0))
                .bg(widgets::with_alpha(widgets::chart_ink(p), 0x22))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(icon)
                        .size(px(12.0))
                        .text_color(rgb(widgets::chart_ink(p))),
                ),
        )
        .child(
            div()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(label),
                )
                .child(
                    div()
                        .mt(px(1.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(hint),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                f(this, window, cx);
                cx.notify();
            }),
        )
        .pad_menu_focus()
}

pub(super) fn launch_dropdown(
    row_id: &str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let mods_id = row_id.to_owned();
    let bare_id = row_id.to_owned();
    div()
        .id("port-launch-dropdown")
        .occlude()
        .absolute()
        .top(px(50.0))
        .left(px(0.0))
        .w(px(256.0))
        .rounded(px(16.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(widgets::with_alpha(p.accent, 0x55))
        .p(px(4.0))
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(8.0))
                .pt(px(4.0))
                .pb(px(4.0))
                .child(widgets::eyebrow("LAUNCH", p)),
        )
        .child(launch_menu_item(
            "port-launch-with-mods",
            "icons/play.svg",
            "Launch with mods",
            "Starts the port as installed.",
            p,
            cx,
            move |this, _, cx| {
                this.launch_port(&mods_id, false, cx);
            },
        ))
        .child(launch_menu_item(
            "port-launch-without-mods",
            "icons/package.svg",
            "Launch without mods",
            "Parks installed mods for this run.",
            p,
            cx,
            move |this, _, cx| {
                this.launch_port(&bare_id, true, cx);
            },
        ))
        .with_animation(
            "port-launch-dropdown-open",
            Animation::new(Duration::from_millis(150))
                .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                .with_max_fps(60.0),
            |el, t| el.opacity(t).top(px(50.0 - 8.0 * (1.0 - t))),
        )
        .into_any_element()
}

/// Perimeter sampler for the rounded border, parameterised by arc length so the highlight
/// travels at a steady speed around straight edges and corners alike.
struct RingPath {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    total: f32,
}

impl RingPath {
    fn new(w: f32, h: f32, inset: f32, r: f32) -> Self {
        let r = r
            .max(0.0)
            .min((w - inset * 2.0) / 2.0)
            .min((h - inset * 2.0) / 2.0);
        let x0 = inset;
        let y0 = inset;
        let x1 = w - inset;
        let y1 = h - inset;
        let top = (x1 - x0 - 2.0 * r).max(0.0);
        let side = (y1 - y0 - 2.0 * r).max(0.0);
        let arc = std::f32::consts::FRAC_PI_2 * r;
        Self {
            x0,
            y0,
            x1,
            y1,
            r,
            total: 2.0 * top + 2.0 * side + 4.0 * arc,
        }
    }

    fn point_at(&self, s: f32) -> (f32, f32) {
        let total = self.total.max(0.001);
        let mut s = s.rem_euclid(total);
        let top = (self.x1 - self.x0 - 2.0 * self.r).max(0.0);
        let side = (self.y1 - self.y0 - 2.0 * self.r).max(0.0);
        let arc = std::f32::consts::FRAC_PI_2 * self.r;
        let radius = self.r.max(0.001);
        if s <= top {
            return (self.x0 + self.r + s, self.y0);
        }
        s -= top;
        if s <= arc {
            let a = -std::f32::consts::FRAC_PI_2 + s / radius;
            return (
                self.x1 - self.r + self.r * a.cos(),
                self.y0 + self.r + self.r * a.sin(),
            );
        }
        s -= arc;
        if s <= side {
            return (self.x1, self.y0 + self.r + s);
        }
        s -= side;
        if s <= arc {
            let a = s / radius;
            return (
                self.x1 - self.r + self.r * a.cos(),
                self.y1 - self.r + self.r * a.sin(),
            );
        }
        s -= arc;
        if s <= top {
            return (self.x1 - self.r - s, self.y1);
        }
        s -= top;
        if s <= arc {
            let a = std::f32::consts::FRAC_PI_2 + s / radius;
            return (
                self.x0 + self.r + self.r * a.cos(),
                self.y1 - self.r + self.r * a.sin(),
            );
        }
        s -= arc;
        if s <= side {
            return (self.x0, self.y1 - self.r - s);
        }
        s -= side;
        let a = std::f32::consts::PI + s / radius;
        (
            self.x0 + self.r + self.r * a.cos(),
            self.y0 + self.r + self.r * a.sin(),
        )
    }
}

const GOLD_DEEP: u32 = 0xA8741A;
const GOLD_MID: u32 = 0xF0B73F;
const GOLD_LIGHT: u32 = 0xFFF1C2;
const GOLD_STEPS: usize = 24;

/// The gold at step 0 (deep) to `GOLD_STEPS` (light).
fn gold_step(step: usize) -> u32 {
    let t = step.min(GOLD_STEPS) as f32 / GOLD_STEPS as f32;
    let (from, to, share) = if t < 0.5 {
        (GOLD_DEEP, GOLD_MID, t * 2.0)
    } else {
        (GOLD_MID, GOLD_LIGHT, t * 2.0 - 1.0)
    };
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        ((a + (b - a) * share).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// How light the gold is at a spot on the way round: two soft highlights opposite each other that
/// travel with `phase`. Both run from 0 to 1 and meet themselves again without a seam.
fn gold_light(spot: f32, phase: f32) -> f32 {
    let wave = 0.5 + 0.5 * (std::f32::consts::TAU * 2.0 * (spot - phase)).cos();
    0.12 + 0.88 * wave * wave
}

/// The outline of the port that is furthest along: one gold line in which the light slowly walks
/// round, with a faint glow.
fn best_gold_ring(anim_id: SharedString) -> impl IntoElement {
    const WIDTH: f32 = 2.0;
    const PIECES: usize = 240;
    let clock = std::rc::Rc::new(std::cell::Cell::new(0.0f32));
    let paint_clock = clock.clone();
    let ring = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w < 24.0 || h < 24.0 {
                return;
            }
            let origin = bounds.origin;
            let ring = RingPath::new(w, h, WIDTH / 2.0, ROW_RADIUS - WIDTH / 2.0);
            let points: Vec<(f32, f32)> = (0..PIECES)
                .map(|piece| ring.point_at(ring.total * piece as f32 / PIECES as f32))
                .collect();
            let at = |piece: usize| {
                let (x, y) = points[piece % PIECES];
                origin + point(px(x), px(y))
            };
            let line = |width: f32| {
                PathBuilder::fill().with_style(gpui::PathStyle::Stroke(gpui::StrokeOptions {
                    line_width: width,
                    line_cap: gpui::LineCap::Round,
                    line_join: gpui::LineJoin::Round,
                    miter_limit: 4.0,
                }))
            };
            for (width, alpha) in [(8.0f32, 0x14u32), (4.0, 0x22)] {
                let mut glow = line(width);
                glow.move_to(at(0));
                for piece in 1..PIECES {
                    glow.line_to(at(piece));
                }
                glow.close();
                if let Ok(path) = glow.build() {
                    window.paint_path(path, rgba((GOLD_MID << 8) | alpha));
                }
            }
            // One path for each shade, so a frame paints a handful of paths and not hundreds.
            let phase = paint_clock.get();
            let mut shades: Vec<Option<PathBuilder>> = (0..=GOLD_STEPS).map(|_| None).collect();
            let mut previous = None;
            for piece in 0..PIECES {
                let light = gold_light((piece as f32 + 0.5) / PIECES as f32, phase);
                let step = (light * GOLD_STEPS as f32).round() as usize;
                let path = shades[step.min(GOLD_STEPS)].get_or_insert_with(|| line(WIDTH));
                if previous != Some(step) {
                    path.move_to(at(piece));
                }
                path.line_to(at(piece + 1));
                previous = Some(step);
            }
            for (step, path) in shades.into_iter().enumerate() {
                if let Some(Ok(path)) = path.map(PathBuilder::build) {
                    window.paint_path(path, rgb(gold_step(step)));
                }
            }
        },
    )
    .absolute()
    .top(px(0.0))
    .left(px(0.0))
    .w_full()
    .h_full();
    ring.with_animation(
        anim_id,
        Animation::new(Duration::from_millis(9000))
            .repeat()
            .with_max_fps(60.0),
        move |el, t| {
            clock.set(t);
            el
        },
    )
}

pub(super) fn local_badge(row: &PortRow, p: &Palette) -> Div {
    div()
        .flex_none()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(px(6.0))
        .bg(widgets::with_alpha(p.warn, 0x26))
        .border_1()
        .border_color(widgets::with_alpha(p.warn, 0x66))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.warn))
        .child(if vl_services::ports::unmaintained(row) {
            "NOT MAINTAINED"
        } else if row.taken_down {
            "TAKEN DOWN"
        } else if row.leaves_in.is_some() {
            "RECENTLY REMOVED"
        } else {
            "NOT ON PORTWATCH"
        })
}

fn progress_ease(t: f32) -> f32 {
    let t = ((t - 0.28) / 0.72).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn count_percent(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        "0%".to_owned()
    } else {
        vl_services::score::percent_text(value)
    }
}

/// A soft white glint that crosses the filled part of the progress bar.
fn sheen_strip() -> Div {
    let clear = rgba(0xFFFFFF00);
    let tint = rgba(0xFFFFFF2E);
    div()
        .flex()
        .w_full()
        .h_full()
        .child(div().w(px(18.0)).h_full().bg(linear_gradient(
            90.0,
            linear_color_stop(clear, 0.0),
            linear_color_stop(tint, 1.0),
        )))
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.0,
            linear_color_stop(tint, 0.0),
            linear_color_stop(clear, 1.0),
        )))
}

fn mini_ghost(label: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(px(6.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .cursor_pointer()
        .rounded(px(6.0))
        .px(px(8.0))
        .py(px(4.0))
        .hover(|style| style.bg(rgb(p.panel2)).text_color(rgb(p.text)))
        .child(label.into())
}

/// Which graphics cards and systems a port runs on, in one sentence.
fn runs_on(row: &PortRow) -> String {
    let cards = if row.gpu_labels.is_empty() {
        "any graphics card".to_owned()
    } else {
        row.gpu_labels.join(", ")
    };
    let system = if row.mac_only() {
        "Mac"
    } else if row.linux_only() {
        "Linux only"
    } else if row.linux_good || row.linux_badge {
        "Windows and Linux"
    } else {
        "Windows"
    };
    format!("Runs on {cards} · {system}")
}

/// The cards and systems a port runs on, as short labels with their colours.
fn row_labels(row: &PortRow, p: &Palette) -> Vec<(String, u32)> {
    let theme = extra(p.id);
    let ink = widgets::chart_ink(p);
    let mut labels: Vec<(String, u32)> = row
        .gpu_labels
        .iter()
        .map(|label| label.trim().to_ascii_uppercase())
        // The system has a label of its own below.
        .filter(|label| !label.is_empty() && !label.contains("LINUX"))
        .map(|label| {
            let color = match label.as_str() {
                "NVIDIA" => theme.nvidia,
                "AMD" => theme.amd,
                "INTEL" => theme.intel,
                _ => p.muted,
            };
            (label, color)
        })
        .collect();
    if labels.is_empty() {
        labels.push(("Any card".to_owned(), p.muted));
    }
    if row.mac_only() {
        labels.push(("Mac".to_owned(), ink));
    } else if row.linux_only() {
        labels.push(("Linux only".to_owned(), ink));
    } else if row.linux_good || row.linux_badge {
        labels.push(("Linux".to_owned(), ink));
    }
    labels
}

pub(super) fn linux_badge(row: &PortRow, p: &Palette) -> Option<Div> {
    if row.linux_only() {
        Some(row_chip("LINUX ONLY", widgets::chart_ink(p), p))
    } else if row.linux_good || row.linux_badge {
        Some(row_chip("LINUX", widgets::chart_ink(p), p))
    } else {
        None
    }
}

/// A small themed tooltip.
pub(in crate::ui) fn tip(
    text: impl Into<SharedString>,
    p: &Palette,
) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let text = text.into();
    let (bg, border, fg) = (p.panel2, p.line, p.text);
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| TipView {
            text,
            bg,
            border,
            fg,
        })
        .into()
    }
}

struct TipView {
    text: SharedString,
    bg: u32,
    border: u32,
    fg: u32,
}

impl gpui::Render for TipView {
    fn render(&mut self, _window: &mut gpui::Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(rgb(self.bg))
            .border_1()
            .border_color(rgb(self.border))
            .text_size(px(11.0))
            .text_color(rgb(self.fg))
            .max_w(px(360.0))
            .child(self.text.clone())
    }
}

pub(super) fn portwatch_badge(id: SharedString, p: &Palette) -> Stateful<Div> {
    let bg = p.panel2;
    let border = p.line;
    let fg = p.text;
    div()
        .id(id)
        .flex_none()
        .size(px(18.0))
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path("icons/check.svg")
                .size(px(13.0))
                .text_color(rgb(0xF472B6)),
        )
        .tooltip(move |_, cx| {
            cx.new(|_| TipView {
                text: "Verified by PortWatch".into(),
                bg,
                border,
                fg,
            })
            .into()
        })
}

fn row_chip(label: &str, color: u32, p: &Palette) -> Div {
    div()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(px(3.0))
        .bg(rgb(p.panel2))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(SharedString::from(label.to_ascii_uppercase()))
}

/// A port's main button in whatever state it is in.
pub(super) fn primary_for(
    app: &LauncherApp,
    id: &'static str,
    row: &PortRow,
    label: Option<String>,
    (font_size, pad_x, pad_y, min_width): (f32, f32, f32, f32),
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let state = app.port_primary_state(row);
    let icon = match state.does {
        PrimaryDoes::Stop | PrimaryDoes::Cancel => "icons/stop.svg",
        PrimaryDoes::Launch => "icons/play.svg",
        PrimaryDoes::OpenRepo => "icons/github.svg",
        PrimaryDoes::Install | PrimaryDoes::Update => "icons/download.svg",
    };
    let label = label.unwrap_or_else(|| state.label.clone());
    if state.enabled {
        return app.primary_button_ext(
            id,
            label,
            Some(icon),
            p,
            font_size,
            pad_x,
            pad_y,
            Some(min_width),
            PrimaryAction::PortPrimary(row.id.clone()),
            cx,
        );
    }
    let button = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .min_w(px(min_width))
        .px(px(pad_x))
        .py(px(pad_y))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .border_2()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
        .opacity(0.55)
        .text_size(px(super::super::widgets::type_size(font_size)))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .child(label);
    if state.tip.is_empty() {
        button.into_any_element()
    } else {
        button.tooltip(tip(state.tip, p)).into_any_element()
    }
}

/// The width of the number columns: frame rate, progress and fit.
const FPS_WIDTH: f32 = 34.0;
const GRAPHICS_WIDTH: f32 = 40.0;
const DONE_WIDTH: f32 = 40.0;
const FIT_WIDTH: f32 = 34.0;

/// A number under its column heading; a gap is a dash.
fn row_number(
    id: String,
    value: Option<String>,
    width: f32,
    about: String,
    p: &Palette,
) -> Stateful<Div> {
    let known = value.is_some();
    div()
        .id(SharedString::from(id))
        .flex_none()
        .w(px(width))
        .flex()
        .justify_end()
        .text_size(px(13.0))
        .text_color(rgb(if known { p.tab } else { p.muted }))
        .child(value.unwrap_or_else(|| "\u{2013}".to_owned()))
        .tooltip(tip(about, p))
}

/// What a row knows about itself besides the port.
struct RowState {
    selected: bool,
    best: bool,
    local: bool,
    queued: bool,
    needs_update: bool,
    /// The graphics card or system of this PC cannot run it.
    blocked: bool,
    progress: Option<PortProgress>,
    /// Leaves the frame rate out on a small screen.
    narrow: bool,
    /// Counts up whenever the page opens, so the bars fill again.
    page_seq: u64,
}

/// What is going on with a port right now, in a word or two. Nothing to say is the usual case.
fn row_news(row: &PortRow, state: &RowState, p: &Palette) -> Option<(String, u32)> {
    if state.queued {
        Some(("In queue".to_owned(), p.warn))
    } else if let Some(progress) = state.progress {
        Some((
            match progress {
                PortProgress::Determinate(value) => format!("{}%", value.round() as i64),
                PortProgress::Indeterminate => "Working\u{2026}".to_owned(),
            },
            p.text,
        ))
    } else if row.phase == "Running" || vl_services::install::is_running(&row.id) {
        Some(("Running".to_owned(), p.success))
    } else if state.needs_update {
        Some(("Update ready".to_owned(), p.warn))
    } else if state.blocked {
        Some(("Won't run here".to_owned(), p.danger))
    } else {
        None
    }
}

fn port_row(
    row: &PortRow,
    index: usize,
    state: &RowState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let theme = extra(p.id);
    let click_id = row.id.clone();
    let selected = state.selected;
    let mark = |key: &str| SharedString::from(format!("port-{key}-{}", row.id));

    let mut name_line = div().flex().items_center().gap(px(4.0)).child(
        div()
            .min_w(px(0.0))
            .truncate()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if state.blocked { p.muted } else { p.text }))
            .child(row.name.clone()),
    );
    if !state.local {
        name_line = name_line.child(portwatch_badge(mark("portwatch"), p));
    }
    if row.trend != 0 {
        let up = row.trend > 0;
        name_line = name_line.child(
            div()
                .id(mark("trend"))
                .flex_none()
                .text_size(px(11.0))
                .text_color(rgb(if up { p.success } else { p.danger }))
                .child(if up { "▲" } else { "▼" })
                .tooltip(tip(
                    if up {
                        "PortWatch progress is up since yesterday"
                    } else {
                        "PortWatch progress is down since yesterday"
                    },
                    p,
                )),
        );
    }
    for (show, key, icon, color, about) in [
        (
            state.best,
            "best",
            "icons/star.svg",
            GOLD_MID,
            "Furthest along of all ports that run on this PC",
        ),
        (
            row.recipe.is_none(),
            "support",
            "icons/alert.svg",
            p.warn,
            "Not fully supported yet, so expect issues",
        ),
    ] {
        if show {
            name_line = name_line.child(
                div()
                    .id(mark(key))
                    .flex_none()
                    .child(svg().path(icon).size(px(12.0)).text_color(rgb(color)))
                    .tooltip(tip(about, p)),
            );
        }
    }

    // News first, then what it runs on: plain words in their own colour, no boxes around them.
    let mut second = div()
        .id(mark("labels"))
        .mt(px(2.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(11.0))
        .tooltip(tip(runs_on(row), p));
    if let Some((news, color)) = row_news(row, state, p) {
        second = second.child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(news),
        );
    }
    for (label, color) in row_labels(row, p) {
        second = second.child(div().flex_none().text_color(rgb(color)).child(label));
    }
    if state.local {
        second = second.child(
            div()
                .flex_none()
                .text_color(rgb(p.warn))
                .child(if row.taken_down {
                    "Taken down"
                } else if row.leaves_in.is_some() {
                    "Recently removed"
                } else {
                    "Not on PortWatch"
                }),
        );
    }

    let mut names = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(name_line)
        .child(second);
    if let Some(progress) = state.progress {
        let value = match progress {
            PortProgress::Determinate(value) => Some(value),
            PortProgress::Indeterminate => None,
        };
        names = names.child(install_bar(value, mark("bar"), p, theme));
    }

    let fit = row
        .has_build()
        .then(|| row.score.unwrap_or(0).clamp(0, 100));
    let fit_color = match fit {
        Some(70..) => p.success,
        Some(40..) => p.warn,
        _ => p.danger,
    };
    let full = FIT_WIDTH * fit.unwrap_or(0) as f32 / 100.0;
    let fit_cell = div()
        .id(mark("fit"))
        .flex_none()
        .w(px(FIT_WIDTH))
        .flex()
        .flex_col()
        .items_end()
        .text_size(px(15.0))
        .line_height(px(18.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if fit.is_some() && !state.blocked {
            p.text
        } else {
            p.muted
        }))
        .child(fit.map_or("\u{2013}".to_owned(), |fit| fit.to_string()))
        .child(
            div()
                .mt(px(3.0))
                .w_full()
                .h(px(3.0))
                .rounded(px(1.5))
                .bg(rgb(p.line))
                .child(
                    div()
                        .h_full()
                        .rounded(px(1.5))
                        .bg(rgb(fit_color))
                        .with_animation(
                            SharedString::from(format!(
                                "port-fit-in-{}-{}",
                                row.id, state.page_seq
                            )),
                            widgets::stagger_animation(index + 4),
                            move |el, t| el.w(px(full * t)),
                        ),
                ),
        )
        .tooltip(tip(
            match fit {
                Some(fit) => format!("Fit for your PC: {fit} of 100"),
                None => "No playable build yet, so no fit score".to_owned(),
            },
            p,
        ));

    let done = row.percent.round().clamp(0.0, 100.0) as i64;
    let fps = row.fps.round() as i64;
    let mut line = div()
        .id(SharedString::from(format!("port-row-{}", row.id)))
        .role(Role::Button)
        .aria_label(row.name.clone())
        .cursor_pointer()
        .relative()
        .flex_none()
        .w_full()
        .min_h(px(50.0))
        .py(px(6.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded(px(ROW_RADIUS))
        .when(selected, |line| line.bg(rgb(p.panel2)))
        .when(!selected, |line| {
            line.hover(|style| style.bg(widgets::with_alpha(p.panel2, 0x99)))
        })
        .active(|style| style.opacity(0.85))
        .child(names);
    if !state.narrow {
        line = line.child(row_number(
            format!("port-fps-{}", row.id),
            (fps > 0).then(|| fps.to_string()),
            FPS_WIDTH,
            if fps > 0 {
                format!("About {fps} frames per second in community tests")
            } else {
                "Nobody has measured its frame rate yet".to_owned()
            },
            p,
        ));
        let graphics = row.graphics;
        line = line.child(row_number(
            format!("port-graphics-{}", row.id),
            (graphics > 0).then(|| format!("{graphics}%")),
            GRAPHICS_WIDTH,
            if graphics > 0 {
                format!("Graphics are {graphics}% right in community tests")
            } else {
                "Nobody has rated its graphics yet".to_owned()
            },
            p,
        ));
    }
    line = line
        .child(row_number(
            format!("port-done-{}", row.id),
            (done > 0).then(|| format!("{done}%")),
            DONE_WIDTH,
            if done > 0 {
                format!("PortWatch puts this port at {done}% of a finished game")
            } else {
                "PortWatch has not tested it yet".to_owned()
            },
            p,
        ))
        .child(fit_cell);
    if selected {
        line = line.child(
            div()
                .absolute()
                .left(px(0.0))
                .w(px(3.0))
                .rounded(px(1.5))
                .bg(rgb(p.accent))
                .with_animation(
                    mark("chosen"),
                    Animation::new(Duration::from_millis(200))
                        .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                        .with_max_fps(60.0),
                    // Grows out of the middle of the row.
                    |el, t| el.top(px(25.0 - 15.0 * t)).bottom(px(25.0 - 15.0 * t)),
                ),
        );
    }
    if state.best {
        line = line.my(px(4.0)).child(best_gold_ring(mark("best-ring")));
    }
    line.on_click(cx.listener(move |this, _, _, cx| {
        this.shell.select_port(&click_id);
        this.remember_selected_port(&click_id, cx);
        cx.notify();
    }))
    .pad_focus_ring(ROW_RADIUS)
}

/// The heading over a number column. A click sorts by it, a second one turns the order round.
fn sort_heading(
    app: &LauncherApp,
    sort: PortsSort,
    label: &'static str,
    width: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let active = app.ports_sort == sort;
    div()
        .id(SharedString::from(format!("ports-sort-{label}")))
        .role(Role::Button)
        .aria_label(format!("Sort by {label}"))
        .cursor_pointer()
        .relative()
        .flex_none()
        .w(px(width))
        .py(px(4.0))
        .flex()
        .justify_end()
        .text_color(rgb(if active { p.text } else { p.muted }))
        .when(active, |head| {
            head.font_weight(FontWeight::SEMIBOLD).child(
                svg()
                    .flex_none()
                    .path("icons/chevron-down.svg")
                    .size(px(10.0))
                    .mt(px(3.0))
                    .mr(px(1.0))
                    .text_color(rgb(p.text))
                    .when(app.ports_sort_up, |arrow| {
                        arrow.with_transformation(gpui::Transformation::rotate(gpui::percentage(
                            0.5,
                        )))
                    }),
            )
        })
        .hover(|style| style.text_color(rgb(p.text)))
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.sort_ports_by(sort);
            cx.notify();
        }))
        .pad_focus_ring(4.0)
}

fn field_label(text: &'static str, p: &Palette) -> Div {
    div()
        .mb(px(4.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .child(text)
}

fn side_divider(p: &Palette) -> Div {
    div()
        .mt(px(12.0))
        .mb(px(8.0))
        .w_full()
        .h(px(1.0))
        .bg(rgb(p.line))
}

fn metric_cell(
    label: &'static str,
    value: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    strong: bool,
    first: bool,
    p: &Palette,
) -> Div {
    let mut cell = div()
        .flex_1()
        .min_w(px(108.0))
        .mb(px(4.0))
        .flex()
        .flex_col();
    if first {
        cell = cell.pr(px(12.0));
    } else {
        cell = cell.border_l_1().border_color(rgb(p.line)).px(px(12.0));
    }
    cell.child(field_label(label, p))
        .child(
            div()
                .font_family(super::super::fonts::mono())
                .text_size(px(22.0))
                .line_height(px(40.0))
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if strong { p.text } else { p.muted }))
                .child(value.into()),
        )
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(sub.into()),
        )
}

/// A quiet bordered line for facts that need no answer.
fn plain_notice(text: impl Into<SharedString>, p: &Palette) -> Div {
    let text: SharedString = text.into();
    div()
        .mb(px(12.0))
        .max_w(px(1200.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(text)
}

/// The box a warning about a port sits in, with its icon.
fn warning_box(p: &Palette) -> Div {
    div()
        .mb(px(12.0))
        .max_w(px(1200.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(widgets::with_alpha(p.warn, 0x66))
        .bg(widgets::with_alpha(p.warn, 0x16))
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_start()
        .child(
            div()
                .flex_none()
                .size(px(24.0))
                .mr(px(12.0))
                .rounded(px(6.0))
                .bg(widgets::with_alpha(p.warn, 0x30))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path("icons/alert.svg")
                        .size(px(14.0))
                        .text_color(rgb(p.warn)),
                ),
        )
}

fn taken_down_warning(p: &Palette) -> Div {
    warning_box(p).child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("Taken down from PortWatch"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .child("There may have been reasons this port was taken down. Proceed with caution. Its download can be gone too."),
            ),
    )
}

/// Says that PortWatch dropped the port, and until when it is still in the list.
fn removed_warning(days: i64, kept: bool, installed: bool, p: &Palette) -> Div {
    let next = if kept {
        "You keep it, so it stays in your list for good.".to_owned()
    } else if installed {
        "It stays in your list as long as it is installed. Press Keep in list to keep it after that too."
            .to_owned()
    } else if days == 1 {
        "It leaves your list in 1 day. Press Keep in list if you want it to stay.".to_owned()
    } else {
        format!("It leaves your list in {days} days. Press Keep in list if you want it to stay.")
    };
    warning_box(p).child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("Recently removed from PortWatch"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .child("PortWatch took this port off its list, so its figures here are the last known ones."),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .child(next),
            ),
    )
}

/// For a port PortWatch lists that has no recipe here yet.
fn support_warning(local: bool, p: &Palette) -> Div {
    warning_box(p).child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("Not fully supported yet"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .child(if local {
                        "This port has not yet been fully supported by this launcher, so expect issues."
                    } else {
                        "This port has not yet been fully supported by this launcher, so expect issues. A launcher update will add it."
                    }),
            ),
    )
}

pub(in crate::ui) fn version_line(
    label: &'static str,
    value: impl Into<SharedString>,
    p: &Palette,
) -> Div {
    div()
        .flex()
        .items_center()
        .mb(px(4.0))
        .child(
            div()
                .mr(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .font_family(super::super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child(value.into()),
        )
}

fn phase_chip(row: &PortRow) -> (String, widgets::Tone) {
    match row.phase.as_str() {
        "Running" => ("Running".to_owned(), widgets::Tone::Success),
        "Ready" => ("Ready".to_owned(), widgets::Tone::Success),
        "Stopped" => ("Stopped".to_owned(), widgets::Tone::Neutral),
        "Failed" => ("Install failed".to_owned(), widgets::Tone::Danger),
        "Cancelled" => ("Install cancelled".to_owned(), widgets::Tone::Warning),
        "NotInstalled" | "" => ("Not installed".to_owned(), widgets::Tone::Neutral),
        other => (other.to_owned(), widgets::Tone::Neutral),
    }
}

fn state_line(row: &PortRow) -> String {
    let mut line = match row.phase.as_str() {
        "NotInstalled" | "" => "Not installed".to_owned(),
        "Ready" => "Ready to launch".to_owned(),
        "Running" => "Running".to_owned(),
        "Stopped" => "Stopped".to_owned(),
        "Failed" => "Last install failed".to_owned(),
        "Cancelled" => "Install cancelled".to_owned(),
        other => other.to_owned(),
    };
    if let Some(at) = row.installed_at.as_deref() {
        let ago = vl_services::ports::ago_text(at);
        if !ago.is_empty() {
            line.push_str(&format!(" · installed {ago}"));
        }
    }
    if !row.installed_ref.trim().is_empty() {
        line.push('\n');
        line.push_str(row.installed_ref.trim());
    }
    line
}

/// C# `UpdateText()`: the UPDATES line in the detail side card.
fn updates_text(
    pinned: &str,
    checking: bool,
    needs_update: bool,
    installed: bool,
    info: Option<&vl_services::updater::PortUpdateInfo>,
) -> String {
    if !pinned.is_empty() {
        return format!("Pinned to {pinned} · Latest follows releases");
    }
    if checking {
        return "Checking this port's repository…".to_owned();
    }
    if needs_update {
        return "A newer build is available above.".to_owned();
    }
    if !installed && info.is_some() {
        return "Installing takes the latest version.".to_owned();
    }
    match info {
        Some(info) if info.version_detail.trim().is_empty() => "Up to date".to_owned(),
        Some(info) => info.version_detail.trim().to_owned(),
        None => "Not checked yet.".to_owned(),
    }
}

/// This port next to another one, with the better number of each pair picked out.
pub(in crate::ui) fn compare_body(
    app: &LauncherApp,
    row: &PortRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let others: Vec<&PortRow> = app
        .ports
        .rows
        .iter()
        .filter(|other| !other.id.eq_ignore_ascii_case(&row.id))
        .collect();
    let other = app
        .compare_with
        .as_deref()
        .and_then(|id| {
            others
                .iter()
                .find(|other| other.id.eq_ignore_ascii_case(id))
        })
        .copied();
    let ids: Vec<String> = others.iter().map(|other| other.id.clone()).collect();
    let options = std::iter::once(("Nothing".to_owned(), other.is_none()))
        .chain(others.iter().map(|candidate| {
            (
                candidate.name.clone(),
                other.is_some_and(|other| other.id == candidate.id),
            )
        }))
        .collect();
    let mut card = div().w_full().flex().flex_col().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(widgets::meta_text("Compare with", p))
            .child(super::super::dropdown::choice(
                app,
                "port-compare",
                220.0,
                other.map_or("Pick a port".to_owned(), |other| other.name.clone()),
                "Compare with another port",
                options,
                p,
                cx,
                move |this, index, cx| {
                    this.compare_with = index
                        .checked_sub(1)
                        .and_then(|index| ids.get(index).cloned());
                    cx.notify();
                },
            )),
    );
    let Some(other) = other else {
        return card;
    };
    let line = |label: &'static str, left: String, right: String, winner: Winner| {
        let cell = |text: String, best: bool| {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .font_weight(if best {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if best { p.text } else { p.muted }))
                .child(div().min_w(px(0.0)).truncate().child(text))
                .when(best, |this| {
                    this.child(
                        svg()
                            .flex_none()
                            .path("icons/check.svg")
                            .size(px(12.0))
                            .text_color(rgb(p.success)),
                    )
                })
        };
        div()
            .py(px(8.0))
            .border_t_1()
            .border_color(rgb(p.line))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .w(px(110.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(label),
            )
            .child(cell(left, winner == Winner::Left))
            .child(cell(right, winner == Winner::Right))
    };
    let number = |value: f64, unit: &str| {
        if value > 0.0 {
            format!("{value:.0}{unit}")
        } else {
            "\u{2014}".to_owned()
        }
    };
    let memory = |value: f64| {
        if value > 0.0 {
            format!("{} GB", vl_services::score::gb_text(value))
        } else {
            "\u{2014}".to_owned()
        }
    };
    let cards = |row: &PortRow| {
        if row.gpu_labels.is_empty() {
            "Any card".to_owned()
        } else {
            row.gpu_labels.join(", ")
        }
    };
    let fit = |row: &PortRow| f64::from(row.score.filter(|_| row.has_build()).unwrap_or(0));
    card = card
        .child(
            line("", row.name.clone(), other.name.clone(), Winner::Nobody)
                .border_t_0()
                .mt(px(8.0)),
        )
        .child(line(
            "Fit for this PC",
            number(fit(row), ""),
            number(fit(other), ""),
            higher(fit(row), fit(other)),
        ))
        .child(line(
            "Speed on this PC",
            number(own_speed(app, row), " fps"),
            number(own_speed(app, other), " fps"),
            higher(own_speed(app, row), own_speed(app, other)),
        ))
        .child(line(
            "Speed for others",
            number(row.fps, " fps"),
            number(other.fps, " fps"),
            higher(row.fps, other.fps),
        ))
        .child(line(
            "Finished",
            number(row.percent, "%"),
            number(other.percent, "%"),
            higher(row.percent, other.percent),
        ))
        .child(line(
            "Video memory",
            memory(row.vram_gb),
            memory(other.vram_gb),
            higher(other.vram_gb, row.vram_gb),
        ))
        .child(line(
            "Memory",
            memory(row.ram_gb),
            memory(other.ram_gb),
            higher(other.ram_gb, row.ram_gb),
        ))
        .child(line(
            "Graphics cards",
            cards(row),
            cards(other),
            Winner::Nobody,
        ));
    card
}

/// What was measured while playing it here; 0 when nothing was.
fn own_speed(app: &LauncherApp, row: &PortRow) -> f64 {
    vl_services::sessions::port_groups(&app.sessions.reports)
        .iter()
        .find(|group| group.port_id.eq_ignore_ascii_case(&row.id))
        .map_or(0.0, |group| group.avg_fps)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Winner {
    Left,
    Right,
    Nobody,
}

/// Which side has the higher number; give the sides the other way round where less is better. A side that was never measured makes it no contest.
fn higher(left: f64, right: f64) -> Winner {
    if left <= 0.0 || right <= 0.0 || (left - right).abs() < 0.05 {
        Winner::Nobody
    } else if left > right {
        Winner::Left
    } else {
        Winner::Right
    }
}

/// What PortWatch measured, and why it fits this PC or not.
pub(in crate::ui) fn measured_body(
    app: &LauncherApp,
    row: &PortRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let theme = extra(p.id);
    let reduce_motion = cx.reduce_motion();
    let anim_seq = app.ports_anim_seq.get();
    let has_build = row.has_build();
    let fit = row.score.unwrap_or(0);
    let progress_cell = {
        let target = (96.0 * row.percent.clamp(0.0, 100.0) / 100.0) as f32;
        div()
            .flex_1()
            .min_w(px(108.0))
            .mb(px(4.0))
            .px(px(12.0))
            .border_l_1()
            .border_color(rgb(p.line))
            .flex()
            .flex_col()
            .child(field_label("PROGRESS", p))
            .child(if row.percent > 0.0 {
                let percent = row.percent;
                div()
                    .font_family(super::super::fonts::mono())
                    .text_size(px(22.0))
                    .line_height(px(32.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .with_animation(
                        SharedString::from(format!("port-progress-text-{}-{}", row.id, anim_seq)),
                        Animation::new(Duration::from_millis(620))
                            .with_easing(progress_ease)
                            .with_max_fps(60.0),
                        move |el, t| el.child(count_percent(percent * t as f64)),
                    )
                    .into_any_element()
            } else {
                div()
                    .font_family(super::super::fonts::mono())
                    .text_size(px(22.0))
                    .line_height(px(32.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("—")
                    .into_any_element()
            })
            .child(
                div()
                    .w(px(96.0))
                    .h(px(4.0))
                    .mt(px(4.0))
                    .mb(px(4.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(rgb(p.panel2))
                    .child(
                        div()
                            .relative()
                            .h_full()
                            .w(px(0.0))
                            .overflow_hidden()
                            .rounded(px(2.0))
                            .child(widgets::gradient_strip_rounded(
                                theme.progress,
                                90.0,
                                2.0,
                                false,
                                p,
                            ))
                            .when(!reduce_motion, |this| {
                                this.child(
                                    div()
                                        .absolute()
                                        .top(px(0.0))
                                        .bottom(px(0.0))
                                        .left(px(-36.0))
                                        .w(px(36.0))
                                        .child(sheen_strip())
                                        .with_animation(
                                            SharedString::from(format!(
                                                "port-progress-glint-{}-{}",
                                                row.id, anim_seq
                                            )),
                                            Animation::new(Duration::from_millis(620))
                                                .with_easing(progress_ease)
                                                .with_max_fps(60.0),
                                            |el, t| el.left(px(-36.0 + 150.0 * t)),
                                        ),
                                )
                            })
                            .with_animation(
                                SharedString::from(format!(
                                    "port-progress-{}-{}",
                                    row.id, anim_seq
                                )),
                                Animation::new(Duration::from_millis(620))
                                    .with_easing(progress_ease)
                                    .with_max_fps(60.0),
                                move |el, delta| el.w(px(target * delta)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child("to a finished port"),
            )
    };
    let (memory_value, memory_sub, memory_strong) = if row.vram_gb > 0.0 {
        (
            format!("{} GB", vl_services::score::gb_text(row.vram_gb)),
            if row.ram_gb > 0.0 {
                format!("VRAM · {} GB RAM", vl_services::score::gb_text(row.ram_gb))
            } else {
                "VRAM used on the test rig".to_owned()
            },
            true,
        )
    } else if row.ram_gb > 0.0 {
        (
            format!("{} GB", vl_services::score::gb_text(row.ram_gb)),
            "RAM used on the test rig".to_owned(),
            true,
        )
    } else {
        ("—".to_owned(), "not measured".to_owned(), false)
    };
    let metrics = div()
        .w_full()
        .max_w(px(1200.0))
        .flex()
        .flex_wrap()
        .child(metric_cell(
            "FIT FOR THIS PC",
            if has_build {
                fit.to_string()
            } else {
                "—".to_owned()
            },
            if vl_services::score::other_system(row).is_some() {
                "no Mac version"
            } else if has_build {
                vl_services::score::fit_label(fit)
            } else {
                "no playable build"
            },
            has_build,
            true,
            p,
        ))
        .child(progress_cell)
        .child(metric_cell(
            "SPEED",
            if has_build {
                if row.fps > 0.0 {
                    format!("{:.0} fps", row.fps)
                } else {
                    "—".to_owned()
                }
            } else {
                "—".to_owned()
            },
            if !has_build {
                "no playable build"
            } else if row.fps > 0.0 {
                "on the test rig"
            } else {
                "not measured"
            },
            has_build && row.fps > 0.0,
            false,
            p,
        ))
        .child(metric_cell(
            "GRAPHICS",
            if has_build && row.render > 0.0 {
                format!("{:.0}%", row.render * 100.0)
            } else {
                "—".to_owned()
            },
            if has_build {
                vl_services::score::render_label(row.render)
            } else {
                "no playable build"
            },
            has_build,
            false,
            p,
        ))
        .child(metric_cell(
            "MEMORY USE",
            memory_value,
            memory_sub,
            memory_strong,
            false,
            p,
        ));
    div().w_full().child(metrics).child(
        div()
            .mt(px(8.0))
            .max_w(px(720.0))
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(vl_services::score::fit_reason(row, &app.ports.rig, fit)),
    )
}

/// Width of the version field, which fits the narrowest place of the panel.
const COPY_FIELD: f32 = 214.0;

/// The installed copy: its version, updates, folder and malware check.
pub(in crate::ui) fn copy_body(
    app: &LauncherApp,
    row: &PortRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let update_info = app
        .port_updates
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(&row.id))
        .map(|(_, info)| info.clone());
    let pinned = super::super::actions::pinned_tag(&app.snapshot.settings, &row.id);
    let needs_update = app.port_needs_update(row);
    let checking = app.port_checking(row);

    let latest_text = update_info
        .as_ref()
        .map(|info| {
            if info.latest.trim().is_empty() {
                "not checked yet".to_owned()
            } else {
                vl_services::updater::short(&info.latest)
            }
        })
        .unwrap_or_else(|| "not checked yet".to_owned());
    let update_text = updates_text(
        &pinned,
        checking,
        needs_update,
        row.installed,
        update_info.as_ref(),
    );
    {
        let mut side = div()
            .w_full()
            .flex()
            .flex_col()
            .child(field_label("VERSION", p))
            .child(version_line(
                "Installed",
                if !row.installed {
                    "not installed".to_owned()
                } else if row.installed_ref.trim().is_empty() {
                    "version unknown".to_owned()
                } else {
                    vl_services::updater::short(row.installed_ref.trim())
                },
                p,
            ))
            .child(version_line("Latest", latest_text.clone(), p));
        if !pinned.is_empty() {
            side = side.child(version_line("Pinned", pinned.clone(), p));
        }
        if row.installed && !row.mac_only() {
            side = side.child(version_line(
                "Shaders",
                if row.shaders_prepared {
                    "prepared"
                } else {
                    "made while you play"
                },
                p,
            ));
        }
        if let Some(previous) = row.previous.as_ref().filter(|_| {
            row.installed && vl_services::store::own_copy(&app.snapshot.settings, &row.id).is_none()
        }) {
            let id = row.id.clone();
            side = side
                .child(
                    widgets::secondary_button_sized(
                        "port-go-back",
                        format!("Go back to {}", vl_services::updater::short(previous)),
                        p,
                        13.0,
                        12.0,
                        5.0,
                    )
                    .mt(px(8.0))
                    .self_start()
                    .on_click(cx.listener(move |this, _, _, cx| this.go_back_port(&id, cx)))
                    .pad_focus(),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(if row.mac_only() {
                            "Kept from before the last update, so nothing is downloaded. Your saves stay as they are. This port can also update itself when you open it."
                        } else {
                            "Kept from before the last update, so nothing is downloaded. Your saves stay as they are."
                        }),
                );
        }
        if row
            .recipe
            .as_ref()
            .is_some_and(|recipe| recipe.source.kind.eq_ignore_ascii_case("release"))
        {
            let id = row.id.clone();
            side = side
                .child(match update_info.as_ref().filter(|info| !info.releases.is_empty()) {
                    Some(info) => {
                        let tags: Vec<String> = info
                            .releases
                            .iter()
                            .map(|release| release.tag.clone())
                            .collect();
                        let options = std::iter::once((
                            format!("Latest ({latest_text})"),
                            pinned.is_empty(),
                        ))
                        .chain(tags.iter().map(|tag| (tag.clone(), *tag == pinned)))
                        .collect();
                        super::super::dropdown::choice(
                            app,
                            "port-version",
                            COPY_FIELD,
                            if pinned.is_empty() {
                                format!("Latest ({latest_text})")
                            } else {
                                pinned.clone()
                            },
                            "Choose the release to install",
                            options,
                            p,
                            cx,
                            move |this, index, cx| {
                                let tag = index
                                    .checked_sub(1)
                                    .and_then(|index| tags.get(index))
                                    .cloned()
                                    .unwrap_or_default();
                                this.pin_port_version(&id, &tag, cx);
                            },
                        )
                        .mt(px(8.0))
                        .into_any_element()
                    }
                    None => div()
                        .id("port-check-update")
                        .role(Role::Button)
                        .aria_label("Check for a newer release")
                        .cursor_pointer()
                        .mt(px(8.0))
                        .hover(|style| style.opacity(0.85))
                        .child(widgets::field_box(
                            if update_info.is_some() {
                                format!("Latest ({latest_text})")
                            } else {
                                "Check for releases".to_owned()
                            },
                            COPY_FIELD,
                            true,
                            p,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.check_port_update_action(&id, cx);
                        })).pad_focus()
                        .into_any_element(),
                })
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child("The next install takes the newest stable release and its default build. Changing versions can break saves or settings."),
                );
        } else {
            side = side.child(
                div()
                    .mt(px(4.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(if row.recipe.is_none() {
                        "No install recipe, so there is no release list."
                    } else {
                        "This port installs a fixed package; there is no release list to choose from."
                    }),
            );
        }
        side = side.child(side_divider(p));
        let game = app
            .snapshot
            .settings
            .game_folder()
            .map(str::to_owned)
            .unwrap_or_else(|| "not set, open Settings and pick it".to_owned());
        side = side
            .child(field_label("GAME FOLDER", p))
            .child(
                div()
                    .mb(px(4.0))
                    .font_family(super::super::fonts::mono())
                    .text_size(px(11.0))
                    .text_color(rgb(if app.snapshot.settings.game_folder().is_some() {
                        p.muted
                    } else {
                        p.warn
                    }))
                    .id("port-game-folder")
                    .truncate()
                    .tooltip(tip(game.clone(), p))
                    .child(game),
            )
            .child(side_divider(p))
            .child(field_label("UPDATES", p))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(update_text),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        widgets::ghost_button_sized(
                            "port-pin-version",
                            "Pick version …",
                            p,
                            11.0,
                            2.0,
                            2.0,
                        )
                        .on_click(cx.listener({
                            let id = row.id.clone();
                            let releases = update_info
                                .as_ref()
                                .map(|info| info.releases.clone())
                                .unwrap_or_default();
                            move |this, _, window, cx| {
                                let current = this
                                    .snapshot
                                    .settings
                                    .raw("portVersions")
                                    .and_then(|value| value.as_object())
                                    .and_then(|map| {
                                        map.iter()
                                            .find(|(key, _)| key.eq_ignore_ascii_case(&id))
                                            .and_then(|(_, value)| value.as_str())
                                    })
                                    .unwrap_or("")
                                    .to_owned();
                                let mut choices = vec![(
                                    "Latest stable (follow releases)".to_owned(),
                                    String::new(),
                                )];
                                for release in &releases {
                                    let label = if release.name.trim().is_empty()
                                        || release.name.eq_ignore_ascii_case(&release.tag)
                                    {
                                        release.tag.clone()
                                    } else {
                                        format!("{} · {}", release.tag, release.name.trim())
                                    };
                                    choices.push((label, release.tag.clone()));
                                }
                                let dialog = DialogState::prompt(
                                    "Pin a release",
                                    if releases.is_empty() {
                                        "Enter a release tag, or leave empty to follow the recipe's newest stable release. Press the Latest row to check and list releases first."
                                    } else {
                                        "Pick a release below or type a tag. Leave empty to follow the recipe's newest stable release."
                                    },
                                    &["Release tag"],
                                    &[&current],
                                    "Save",
                                    DialogAction::PickVersion { port_id: id.clone() },
                                )
                                .with_choices(choices);
                                this.open_dialog(dialog, window, cx);
                            }
                        })).pad_focus(),
                    )
                    .child(
                        widgets::ghost_button_sized(
                            "port-pin-asset",
                            "Asset …",
                            p,
                            11.0,
                            2.0,
                            2.0,
                        )
                        .on_click(cx.listener({
                            let id = row.id.clone();
                            move |this, _, window, cx| {
                                let current = this
                                    .snapshot
                                    .settings
                                    .raw("portAssets")
                                    .and_then(|value| value.as_object())
                                    .and_then(|map| {
                                        map.iter()
                                            .find(|(key, _)| key.eq_ignore_ascii_case(&id))
                                            .and_then(|(_, value)| value.as_str())
                                    })
                                    .unwrap_or("")
                                    .to_owned();
                                let mut choices = vec![(
                                    "Let the recipe pick".to_owned(),
                                    String::new(),
                                )];
                                let mut seen_names = std::collections::HashSet::new();
                                if let Some(info) = this
                                    .port_updates
                                    .iter()
                                    .find(|(key, _)| key.eq_ignore_ascii_case(&id))
                                    .map(|(_, info)| info)
                                {
                                    for release in &info.releases {
                                        for asset in &release.assets {
                                            if asset.name.trim().is_empty()
                                                || !seen_names.insert(asset.name.to_lowercase())
                                            {
                                                continue;
                                            }
                                            let size = if asset.size >= 1 << 20 {
                                                format!(
                                                    "{:.1} MB",
                                                    asset.size as f64 / (1u64 << 20) as f64
                                                )
                                            } else {
                                                String::new()
                                            };
                                            let label = if size.is_empty() {
                                                asset.name.clone()
                                            } else {
                                                format!("{}  ·  {size}", asset.name)
                                            };
                                            choices.push((label, asset.name.clone()));
                                        }
                                    }
                                }
                                let dialog = DialogState::prompt(
                                    "Preferred release asset",
                                    if choices.len() > 1 {
                                        "Pick an asset from the checked releases, or type its file name. Leave empty to let the recipe pick."
                                    } else {
                                        "Enter the asset file name to always pick from releases (for example a specific AMD/NVIDIA or Windows/Linux zip), or leave empty to let the recipe pick. Press the Latest row first to list release assets."
                                    },
                                    &["Asset file name"],
                                    &[&current],
                                    "Save",
                                    DialogAction::PinAsset { port_id: id.clone() },
                                )
                                .with_choices(choices);
                                this.open_dialog(dialog, window, cx);
                            }
                        })).pad_focus(),
                    ),
            )
            .child(side_divider(p))
            .child(field_label("STATE", p))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(state_line(row)),
            )
            .child(side_divider(p))
            .child(field_label("MALWARE CHECK", p))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(match row.scanned_at.as_deref().map(vl_services::ports::ago_text) {
                        Some(ago) => format!("No threats found · checked {ago}"),
                        None if row.installed && !row.scan_note.is_empty() => {
                            format!("Not checked, because {}.", row.scan_note)
                        }
                        None if row.installed => "Not checked yet.".to_owned(),
                        None if cfg!(target_os = "windows") => {
                            "Microsoft Defender checks the port before it is installed."
                                .to_owned()
                        }
                        None if row.mac_only() => {
                            "macOS must accept the port's signature before it is installed."
                                .to_owned()
                        }
                        None => "ClamAV checks the port before it is installed, if you have it."
                            .to_owned(),
                    }),
            )
            .when(row.installed, |side| side.child(
                widgets::secondary_button_sized("port-scan", "Scan now", p, 13.0, 12.0, 5.0)
                    .mt(px(8.0))
                    .self_start()
                    .on_click({
                        let id = row.id.clone();
                        cx.listener(move |this, _, _, cx| this.scan_port(&id, cx))
                    }).pad_focus(),
            ));
        side
    }
}

pub(in crate::ui) fn summary_of(row: &PortRow) -> String {
    if !row.summary.trim().is_empty() {
        row.summary.trim().to_owned()
    } else if let Some(recipe) = &row.recipe {
        let notes = recipe.notes.trim();
        if !notes.is_empty() && !vl_services::ports::is_placeholder_notes(notes) {
            notes.to_owned()
        } else {
            String::new()
        }
    } else {
        String::new()
    }
}

pub(in crate::ui) fn about_body(app: &LauncherApp, row: &PortRow, p: &Palette) -> Div {
    let summary = summary_of(row);
    let (derived_pros, derived_cons) = vl_services::score::pros_cons(row, &app.ports.rig);
    let pros = if !row.highlights.is_empty() {
        row.highlights.clone()
    } else {
        derived_pros
    };
    let cons = if !row.blockers.is_empty() {
        row.blockers.clone()
    } else {
        derived_cons
    };
    let mut left = div().min_w(px(0.0)).flex().flex_col();
    if !summary.is_empty() {
        left = left.child(
            div()
                .whitespace_normal()
                .line_height(px(19.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(as_is(summary.clone())),
        );
    }
    if !pros.is_empty() || !cons.is_empty() {
        let mut lists = div()
            .mt(px(16.0))
            .w_full()
            .flex()
            .items_start()
            .gap(px(24.0));
        if !pros.is_empty() {
            lists = lists.child(about_list("PROS", &pros, p.success, p));
        }
        if !cons.is_empty() {
            lists = lists.child(about_list("CONS", &cons, p.warn, p));
        }
        left = left.child(lists);
    }
    left
}

pub(in crate::ui) fn options_body(
    app: &LauncherApp,
    row: &PortRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let summary = summary_of(row);
    let mut content = div().w_full();
    if let Some(recipe) = &row.recipe {
        let root = app.snapshot.local_root.clone();
        let settings = app.snapshot.settings.clone();
        let prefs = vl_services::store::load_prefs(&root, &settings, &row.id);
        let options = vl_services::store::load_options(&root, &settings, &row.id);
        let effective_flags =
            vl_services::store::effective_flags(&root, &settings, &row.id, recipe);
        let total = effective_flags.len();
        let changed = effective_flags
            .iter()
            .filter(|flag| {
                let key = flag.key.trim();
                options.keys().any(|name| {
                    name.eq_ignore_ascii_case(key)
                        || name.eq_ignore_ascii_case(&format!("{key}:value"))
                })
            })
            .count();
        let rig = &app.ports.rig;
        let rec = vl_services::option_menu::recommended_for(recipe, rig);
        let options_summary = if total == 0 {
            "No documented flags for this build. Launch arguments and environment variables stay in Tools."
                .to_owned()
        } else if changed == 0 && prefs.active_preset.trim().is_empty() {
            format!(
                "{} · using recipe defaults",
                vl_core::count_text(total, "setting")
            )
        } else if !prefs.active_preset.trim().is_empty() {
            format!(
                "{} · preset {} · {changed} changed",
                vl_core::count_text(total, "setting"),
                prefs.active_preset.trim()
            )
        } else {
            format!(
                "{} · {changed} changed from defaults",
                vl_core::count_text(total, "setting")
            )
        };
        let rec_line = if rec.summary.is_empty() {
            "Open the options menu to pick choices, raw values or presets.".to_owned()
        } else {
            format!(
                "Recommended for {}: {}",
                if rig.gpu_name.trim().is_empty() {
                    "your PC"
                } else {
                    rig.gpu_name.trim()
                },
                rec.summary
                    .iter()
                    .take(3)
                    .map(|(label, value)| format!("{label} {value}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            )
        };
        let port_id = row.id.clone();
        content = content.child(
            div().flex().flex_col().gap(px(8.0)).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(rgb(p.muted))
                                    .child(options_summary),
                            )
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(rgb(p.muted))
                                    .child(rec_line),
                            ),
                    )
                    .child(
                        widgets::secondary_icon_button(
                            "port-open-options",
                            "icons/sliders.svg",
                            "Open options",
                            p,
                        )
                        .flex_none()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_options(&port_id, cx);
                            this.search_target = None;
                            this.launch_menu = None;
                            super::super::pad::reset_focus();
                            cx.notify();
                        }))
                        .pad_focus(),
                    ),
            ),
        );
        let recipe_notes = recipe.notes.trim();
        if !recipe_notes.is_empty()
            && !vl_services::ports::is_placeholder_notes(recipe_notes)
            && recipe_notes != summary
        {
            content = content.child(
                div()
                    .mt(px(8.0))
                    .max_w(px(720.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(as_is(recipe_notes.to_owned())),
            );
        }
    } else {
        content = content.child(
            div()
                .mt(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("No install recipe for this port in this build."),
        );
    }

    content
}

fn render_detail(
    app: &LauncherApp,
    row: &PortRow,
    anim_seq: u64,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> (Div, Div) {
    let theme = extra(p.id);
    let local = app
        .ports
        .installed_only
        .contains(&row.id.trim().to_lowercase());
    let queue_pos = app.queued_install_position(&row.id);
    let mut content = div().flex().flex_col();
    // The button in the corner, which only installed ports have, takes this much.
    let corner = if row.installed { 168.0 } else { 0.0 };

    // ---- header (BuildHeader) ----
    let mut meta_bits = vec![if row.gpu_labels.is_empty() {
        "Any card".to_owned()
    } else {
        row.gpu_labels.join("/")
    }];
    if !row.approach.trim().is_empty() {
        meta_bits.push(row.approach.trim().to_owned());
    }
    if !row.repo.trim().is_empty() {
        meta_bits.push(row.repo.trim().to_owned());
    }
    let mut head = div().relative().flex().flex_col().child(
        div()
            .mb(px(12.0))
            .pr(px(110.0 + corner))
            .flex()
            .flex_col()
            .child(
                div().flex().items_end().justify_between().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .min_w(px(0.0))
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(row.name.clone()),
                        )
                        .child(widgets::status_chip(
                            phase_chip(row).0,
                            phase_chip(row).1,
                            p,
                        ))
                        .when(queue_pos.is_some(), |this| {
                            this.child(widgets::status_chip("In queue", widgets::Tone::Warning, p))
                        })
                        .when(local, |this| this.child(local_badge(row, p)))
                        .when(!local, |this| {
                            this.child(div().ml(px(4.0)).child(portwatch_badge(
                                SharedString::from(format!("portwatch-detail-{}", row.id)),
                                p,
                            )))
                        })
                        .when_some(linux_badge(row, p), |this, chip| this.child(chip)),
                ),
            )
            .child(
                div()
                    .mt(px(8.0))
                    .max_w(px(900.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(meta_bits.join("   ·   ")),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(app.play.live_line(&app.board_id(&row.id))),
            ),
    );
    head = head.child(
        super::super::art::fit_gauge(row.score.filter(|_| row.has_build()), 92.0, p)
            .absolute()
            .top(px(20.0))
            .right(px(28.0 + corner)),
    );

    // ---- notices (BuildNotice) ----
    let kept = vl_services::ports::is_kept(&app.snapshot.settings, &row.id);
    if let Some(days) = row.leaves_in {
        content = content.child(removed_warning(days, kept, row.installed, p));
    }
    if row.taken_down {
        content = content.child(taken_down_warning(p));
    }
    if let Some(notice) = &row.notice {
        let warning = warning_box(p)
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
                            .text_color(rgb(p.text))
                            .child(notice.title.clone()),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(notice.text.clone()),
                    )
                    .when(!notice.link.is_empty() && !notice.url.is_empty(), |this| {
                        this.child(
                            div()
                                .mt(px(4.0))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .id("port-notice-link")
                                .role(Role::Button)
                                .aria_label(notice.link.clone())
                                .cursor_pointer()
                                .hover(|style| style.opacity(0.8))
                                .on_click(cx.listener({
                                    let url = notice.url.clone();
                                    move |this, _, _, cx| {
                                        if let Err(error) = vl_platform::open_url(&url) {
                                            this.show_info("Could not open the link", error);
                                            cx.notify();
                                        }
                                    }
                                }))
                                .child(notice.link.clone())
                                .pad_focus(),
                        )
                    }),
            )
            .child(div().flex_none().ml(px(8.0)).child(mini_action(
                "port-notice-dismiss",
                "Dismiss",
                p,
                cx,
                {
                    let id = row.id.clone();
                    let notice = notice.clone();
                    move |this, _, cx| this.dismiss_notice(&id, &notice, cx)
                },
            )));
        content = content.child(warning);
    }

    if cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
        content = content.child(plain_notice(
            "NATIVE LINUX: this build runs on Linux only. It is listed here so you can see it, but it cannot be installed or launched from Windows.",
            p,
        ));
    }
    if vl_services::score::other_system(row).is_some() {
        content = content.child(plain_notice(
            "This port has no Mac version. It is listed so you can follow it, but it cannot be installed or started here.",
            p,
        ));
    } else if let Some(reason) = vl_services::score::mac_block(row) {
        content = content.child(plain_notice(reason, p));
    } else if let Some(reason) = row
        .recipe
        .as_ref()
        .filter(|_| row.mac_only())
        .and_then(|recipe| vl_services::mac::short_of_memory(recipe, &vl_services::mac::this_mac()))
    {
        content = content.child(plain_notice(reason, p));
    }
    if row.recipe.is_none() {
        content = content.child(support_warning(local, p));
    }

    // ---- actions (BuildActions) ----
    let running = vl_services::install::is_running(&row.id) || row.phase == "Running";
    let installing = app.is_installing_port(&row.id);
    let primary = app.port_primary_state(row);
    let pinned = app
        .snapshot
        .settings
        .favorite_port()
        .is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
    let launch_menu_open = app.launch_menu.as_deref() == Some(row.id.as_str());
    let launch_button = primary_for(
        app,
        "port-launch",
        row,
        None,
        (13.5, 24.0, 10.0, 138.0),
        p,
        cx,
    );
    let mut launch_group = div().relative().flex().items_center().child(launch_button);
    if primary.does == PrimaryDoes::Launch && !row.mac_only() {
        let toggle_id = row.id.clone();
        let out_id = row.id.clone();
        launch_group = launch_group.child(
            div()
                .id("port-launch-menu")
                .role(Role::Button)
                .aria_label("Launch menu")
                .cursor_pointer()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .ml(px(4.0))
                .w(px(30.0))
                .min_h(px(42.0))
                .rounded(px(10.0))
                .bg(rgb(p.panel2))
                .border_1()
                .border_color(if launch_menu_open {
                    rgb(p.accent)
                } else {
                    rgb(p.line)
                })
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .hover(|style| style.border_color(rgb(p.muted)).bg(rgb(p.panel)))
                .active(|style| style.opacity(0.75))
                .child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .size(px(12.0))
                        .text_color(rgb(p.text)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.launch_menu = if this.launch_menu.as_deref() == Some(toggle_id.as_str()) {
                        None
                    } else {
                        Some(toggle_id.clone())
                    };
                    cx.notify();
                }))
                .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                    if this.launch_menu.as_deref() == Some(out_id.as_str()) {
                        this.launch_menu = None;
                        cx.notify();
                    }
                }))
                .pad_focus(),
        );
    }
    if let Some(native) = row.native.filter(|_| row.installed) {
        let id = row.id.clone();
        let about = match (native, running) {
            (_, true) => "A change counts from the next start.",
            (false, _) => "Classic is the tested version.",
            (true, _) if row.id == "suspect" => {
                "Native is still experimental. It is downloaded on the first start, which can take 15 minutes or more. Its options are under F1 in the game."
            }
            (true, _) => {
                "Native is still experimental. Its first start gets the game ready, which can take half an hour or more."
            }
        };
        head = head.child(
            div()
                .mb(px(12.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(super::segments(
                    "port-engine",
                    &[("Classic", !native), ("Native", native)],
                    p,
                    cx,
                    move |this, index, cx| this.choose_engine(&id, index == 1, cx),
                ))
                .child(
                    div()
                        .min_w(px(0.0))
                        .max_w(px(520.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(about),
                ),
        );
        #[cfg(target_os = "windows")]
        if native && !running && row.id == "suspect" && app.port_progress(&row.id).is_none() {
            let id = row.id.clone();
            head = head.child(div().mb(px(12.0)).flex().child(super::segments(
                "port-prepare-shaders",
                &[("Prepare shaders now", false)],
                p,
                cx,
                move |this, _, cx| this.prepare_shaders(&id, cx),
            )));
        }
    }
    let mut primary_row = div()
        .relative()
        .mb(px(8.0))
        .flex()
        .flex_wrap()
        .items_center()
        .child(launch_group)
        // A Mac port has its options in its own app.
        .when(row.installed && !row.mac_only(), |this| {
            this.child(
                widgets::secondary_icon_button("port-options", "icons/sliders.svg", "Options", p)
                    .ml(px(8.0))
                    .on_click({
                        let id = row.id.clone();
                        cx.listener(move |this, _, _, cx| {
                            this.launch_menu = None;
                            this.search_target = None;
                            this.open_options(&id, cx);
                            super::super::pad::reset_focus();
                            cx.notify();
                        })
                    })
                    .pad_focus(),
            )
        });
    // A failed or stopped install leaves a folder worth looking at.
    let has_folder = row.installed || matches!(row.phase.as_str(), "Failed" | "Cancelled");
    if row.installed || pinned {
        primary_row = primary_row.child(
            widgets::ghost_button(
                "port-pin",
                if pinned {
                    "★ Pinned"
                } else {
                    "☆ Pin to Play"
                },
                p,
            )
            .ml(px(8.0))
            .on_click({
                let id = row.id.clone();
                cx.listener(move |this, _, _, cx| {
                    this.toggle_pin(&id, cx);
                })
            })
            .pad_focus(),
        );
    }
    if has_folder {
        primary_row = primary_row.child(
            widgets::ghost_icon_button("port-tools", "icons/wrench.svg", "Tools", p)
                .ml(px(16.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.open_tools(&id, cx);
                    })
                })
                .pad_focus(),
        );
    }
    if row.installed {
        primary_row = primary_row.child(
            widgets::ghost_icon_button("port-saves", "icons/save.svg", "Save manager", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.open_save_manager(&id);
                        cx.notify();
                    })
                })
                .pad_focus(),
        );
    }
    if launch_menu_open {
        // Deferred so later siblings in the detail panel cannot paint over the menu.
        primary_row = primary_row.child(gpui::deferred(launch_dropdown(&row.id, p, cx)));
    }
    let mut secondary_row = div()
        .flex()
        .flex_wrap()
        .gap(px(8.0))
        .mt(px(4.0))
        .mb(px(16.0))
        .items_center()
        .when(row.installed && !row.mac_only(), |bar| {
            bar.child(
                widgets::ghost_icon_button("port-mods", "icons/mods.svg", "Mods", p)
                    .on_click({
                        let id = row.id.clone();
                        cx.listener(move |this, _, _, cx| {
                            this.show_mods_of(&id, cx);
                        })
                    })
                    .pad_focus(),
            )
        })
        .when(has_folder, |bar| {
            let id = row.id.clone();
            bar.child(
                widgets::ghost_icon_button(
                    "port-open-folder",
                    "icons/folder.svg",
                    "Open folder",
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_port_folder(&id, cx)))
                .pad_focus(),
            )
        })
        .when(
            !row.installed
                && !installing
                && !(cfg!(windows) && row.platform.eq_ignore_ascii_case("linux"))
                && vl_services::score::other_system(row).is_none()
                && row
                    .recipe
                    .as_ref()
                    .is_some_and(vl_services::own_ports::supported),
            |bar| {
                let id = row.id.clone();
                bar.child(
                    widgets::ghost_icon_button(
                        "port-have-it",
                        "icons/folder.svg",
                        "I have it already",
                        p,
                    )
                    .tooltip(tip(
                        "Pick the folder this port is in. It starts from there, and nothing is copied.",
                        p,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_port_folder(&id, cx)))
                    .pad_focus(),
                )
            },
        )
        .when(row.installed, |bar| {
            let id = row.id.clone();
            bar.child(
                widgets::ghost_icon_button(
                    "port-shortcut",
                    "icons/monitor.svg",
                    "Desktop shortcut",
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_desktop_shortcut(&id, cx)))
                .pad_focus(),
            )
        })
        .when(row.installed || app.steam.has(Some(&row.id)), |bar| {
            let added = app.steam.has(Some(&row.id));
            let id = row.id.clone();
            bar.child(
                widgets::ghost_icon_button(
                    "port-steam",
                    if added {
                        "icons/check.svg"
                    } else {
                        "icons/plus.svg"
                    },
                    if added {
                        "In Steam \u{00b7} take out"
                    } else {
                        "Add to Steam"
                    },
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_steam(Some(&id), cx);
                }))
                .pad_focus(),
            )
        });
    secondary_row = secondary_row.child(
        widgets::ghost_icon_button(
            "port-keep",
            if kept {
                "icons/check.svg"
            } else {
                "icons/save.svg"
            },
            if kept { "Kept in list" } else { "Keep in list" },
            p,
        )
        .tooltip(tip(
            if kept {
                "This port stays in your list on this PC, even when PortWatch removes it. Press to undo."
            } else {
                "Keeps this port in your list on this PC for good, even when PortWatch removes it."
            },
            p,
        ))
        .on_click({
            let id = row.id.clone();
            cx.listener(move |this, _, _, cx| this.toggle_kept(&id, cx))
        })
        .pad_focus(),
    );
    let share = app
        .snapshot
        .settings
        .raw("shareData")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if share && row.installed {
        secondary_row = secondary_row.child(
            widgets::ghost_icon_button("port-review", "icons/plus.svg", "Write a review", p)
                .on_click({
                    let id = row.id.clone();
                    let name = row.name.clone();
                    let build = row.installed_ref.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.open_review_view(&id, &name, &build, cx);
                    })
                })
                .pad_focus(),
        );
    }
    let own = vl_services::store::own_copy(&app.snapshot.settings, &row.id);
    if row.installed && (running || installing) {
        secondary_row = secondary_row.child(
            widgets::disabled(widgets::danger_icon_button(
                "port-uninstall",
                "icons/trash.svg",
                "Uninstall",
                p,
            ))
            .tooltip(tip("Stop the port, or wait for its install, first.", p)),
        );
    } else if row.installed || own.is_some() {
        secondary_row = secondary_row.child(
            widgets::danger_icon_button("port-uninstall", "icons/trash.svg", if own.is_some() { "Stop using this copy" } else { "Uninstall" }, p)
                .on_click({
                    let id = row.id.clone();
                    let name = row.name.clone();
                    // A runner the player added, or one we list ourselves, stays in the list.
                    let installed_only = local
                        && !kept
                        && row.leaves_in.is_none()
                        && !row.taken_down
                        && row.approach != "Custom runner"
                        && !row
                            .recipe
                            .as_ref()
                            .is_some_and(vl_services::ports::always_listed);
                    cx.listener(move |this, _, window, cx| {
                        let body = if installed_only {
                            "This removes the port's installed files and links. Its saves are kept in the save library first, so they can be restored after a reinstall. Your GTA VI folder and keepsakes stay untouched. Warning: this port is not on PortWatch's list. Once uninstalled, it disappears from the list and cannot be installed again from this launcher unless PortWatch lists it later."
                        } else {
                            "This removes the port's installed files and links. Its saves are kept in the save library first, so they can be restored after a reinstall. Your GTA VI folder and keepsakes stay untouched."
                        };
                        let own = own.as_ref().map(|own| {
                            format!(
                                "ViceLauncher forgets {}, with its options and logs. The folder itself, and the port in it, stay as they are.",
                                own.folder.display()
                            )
                        });
                        let verb = if own.is_some() { "Stop using" } else { "Uninstall" };
                        this.open_dialog(
                            DialogState::confirm(
                                format!("{verb} {}?", if own.is_some() { format!("your copy of {name}") } else { name.clone() }),
                                own.unwrap_or_else(|| body.to_owned()),
                                verb,
                                true,
                                DialogAction::Uninstall { port_id: id.clone() },
                            ),
                            window,
                            cx,
                        );
                    })
                }).pad_focus(),
        );
    }
    if !row.repo.trim().is_empty()
        || row
            .recipe
            .as_ref()
            .is_some_and(|r| !r.homepage.trim().is_empty())
    {
        primary_row = primary_row.child(
            widgets::secondary_icon_button("port-github", "icons/github.svg", "GitHub", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| this.open_repo(&id, cx))
                })
                .pad_focus(),
        );
    }
    let more_open = app.port_more || !row.installed;
    if row.installed {
        primary_row = primary_row.child(
            widgets::ghost_icon_button(
                "port-more",
                "icons/chevron-down.svg",
                if app.port_more { "Less" } else { "More" },
                p,
            )
            .ml(px(8.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.port_more = !this.port_more;
                cx.notify();
            }))
            .pad_focus(),
        );
    }
    head = head.child(primary_row);
    if more_open {
        head = head.child(widgets::drop_open(
            secondary_row,
            format!("port-more-{}", row.id),
        ));
    }
    if let Some(position) = queue_pos {
        head = head.child(
            div()
                .mb(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(if position == 1 {
                    "Starts as soon as the current download finishes.".to_owned()
                } else {
                    format!("Position {position} in the install queue.")
                }),
        );
    } else if let Some(progress) = app.port_progress(&row.id) {
        let detail = app
            .tasks
            .iter()
            .find(|(task, _)| task.ends_with(&format!(":{}", row.id)))
            .map(|(_, task)| {
                if task.detail.trim().is_empty() {
                    task.label.to_string()
                } else {
                    format!("{} · {}", task.label, task.detail)
                }
            })
            .unwrap_or_else(|| "Working…".to_owned());
        let bar_id = SharedString::from(format!("port-detail-bar-{}", row.id));
        let line = match progress {
            PortProgress::Determinate(value) => {
                format!("{}% · {detail}", value.round() as i64)
            }
            PortProgress::Indeterminate => detail,
        };
        let bar = install_bar(
            match progress {
                PortProgress::Determinate(value) => Some(value),
                PortProgress::Indeterminate => None,
            },
            bar_id,
            p,
            theme,
        );
        head = head.child(
            div()
                .mb(px(8.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(p.text))
                        .child(line),
                )
                .child(bar),
        );
    }

    let update_info = app
        .port_updates
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(&row.id))
        .map(|(_, info)| info.clone());
    let needs_update = app.port_needs_update(row);

    // C# BuildUpdateBox: an installed, unpinned port whose check found a newer build.
    if needs_update && let Some(info) = update_info.as_ref() {
        let url_source = row
            .recipe
            .as_ref()
            .is_some_and(|recipe| recipe.source.kind.eq_ignore_ascii_case("url"));
        let subtitle = if url_source {
            "this build is a download the launcher keeps; the recipe now names a different file"
                .to_owned()
        } else {
            let installed = if row.installed_ref.trim().is_empty() {
                "an older release".to_owned()
            } else {
                vl_services::updater::short(row.installed_ref.trim())
            };
            format!(
                "installed {installed} · latest {}",
                vl_services::updater::short(&info.latest)
            )
        };
        let open_id = row.id.clone();
        let update_card = widgets::panel_card(p, 16.0)
            .mb(px(16.0))
            .max_w(px(900.0))
            .px(px(16.0))
            .py(px(12.0))
            .border_color(rgb(p.warn))
            .flex()
            .flex_col()
            .items_start()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("An update is available"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .mb(px(8.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(subtitle),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        widgets::secondary_button("port-open-release", "Open release", p)
                            .mr(px(8.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_port_release(&open_id, cx);
                            }))
                            .pad_focus(),
                    )
                    .child(app.primary_button_ext(
                        "port-update-now",
                        "Update now",
                        None,
                        p,
                        13.0,
                        18.0,
                        7.0,
                        None,
                        PrimaryAction::PortUpdateNow(row.id.clone()),
                        cx,
                    )),
            );
        content = content.child(update_card);
    }

    let width = super::super::panels::width(app, Page::Port);
    let anim = format!("port-{}-{anim_seq}", row.id);
    content = content.child(if row.installed {
        let layout =
            vl_services::layout::current(&app.snapshot.settings, &Target::Port(row.id.clone()));
        super::super::panels::grid(app, Page::Port, &layout, width, Some(row), &anim, p, cx)
    } else {
        super::super::panels::before_install(app, row, width, &anim, p, cx)
    });

    (head, content)
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let visible = app.visible_ports();
    let rows_all = &app.ports.rows;
    let selected_id = app.shell.selected_port.clone();
    let selected_id_ref = selected_id.as_deref();
    let ports_anim_seq = {
        let mut current = app.ports_anim_key.borrow_mut();
        if *current != selected_id {
            *current = selected_id.clone();
            app.ports_anim_seq.set(app.ports_anim_seq.get() + 1);
        }
        app.ports_anim_seq.get()
    };
    let best_id = rows_all
        .iter()
        .filter(|row| {
            row.percent > 0.0
                && !row.taken_down
                && !row.repo.is_empty()
                && vl_services::score::supported_here(
                    row,
                    &app.ports.rig,
                    cfg!(target_os = "windows"),
                )
        })
        .max_by(|a, b| {
            a.percent
                .partial_cmp(&b.percent)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|row| row.id.as_str());

    let search_active = app.search_target == Some(SearchTarget::Ports);
    let search_text = if app.ports_search.is_empty() && !search_active {
        format!("Search {} ports", rows_all.len())
    } else {
        app.ports_search.clone()
    };
    let search_content = if search_active {
        widgets::single_line_with_caret(
            SharedString::from("ports-search-text"),
            &app.ports_search,
            app.search_edit,
            true,
            12.0,
            26,
            p,
            app.snapshot.settings.reduce_motion(),
        )
    } else {
        div().child(search_text)
    };
    let search = div()
        .id("ports-search")
        .role(Role::Button)
        .aria_label("Search ports")
        .cursor_text()
        .flex_1()
        .min_w(px(0.0))
        .h(px(34.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(if search_active { p.accent } else { p.line }))
        .text_size(px(13.0))
        .text_color(rgb(if app.ports_search.is_empty() {
            p.muted
        } else {
            p.text
        }))
        .child(
            svg()
                .flex_none()
                .path("icons/search.svg")
                .size(px(13.0))
                .text_color(rgb(p.muted)),
        )
        .child(search_content)
        .on_click(cx.listener(|this, _, window, cx| {
            this.focus_search(SearchTarget::Ports, window, cx);
        }))
        .pad_focus_ring(10.0);
    // Everything about the list as a whole sits on one line; the page's tab already names it.
    let header = div()
        .flex_none()
        .w_full()
        .pl(px(12.0))
        .pr(px(8.0))
        .pt(px(12.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(search)
        .child(icon_action(
            "ports-refresh",
            "icons/refresh.svg",
            "Refresh the list",
            p,
            cx,
            |this, _, cx| this.refresh_ports_live(true, cx),
        ).ml(px(4.0)))
        .child(icon_action(
            "ports-find",
            "icons/folder.svg",
            "Ports you already have: import them or choose their folders",
            p,
            cx,
            |this, _, cx| this.open_find_ports(cx),
        ))
        .child(icon_action(
            "ports-add-runner",
            "icons/plus.svg",
            "Add a runner",
            p,
            cx,
            |this, window, cx| {
                this.open_dialog(
                    DialogState::prompt(
                        "Add a runner",
                        "A custom runner joins the port list with the same actions. Name, repository (owner/name or URL) and the program to run are required.",
                        &["Name", "Repository", "Executable"],
                        &["", "", ""],
                        "Save runner",
                        DialogAction::AddRunner,
                    ),
                    window,
                    cx,
                );
            },
        ));

    let narrow = rail_width(app) < 340.0;
    let updates = rows_all
        .iter()
        .filter(|row| app.port_needs_update(row))
        .count();
    let update_all = (updates > 0 && !app.tasks.contains_key("bg:install-all")).then(|| {
        div().flex_none().w_full().px(px(12.0)).pt(px(8.0)).child(
            widgets::secondary_button_sized(
                "ports-update-all-top",
                format!("Update all ({})", vl_core::count_text(updates, "port")),
                p,
                13.0,
                12.0,
                7.0,
            )
            .w_full()
            .on_click(cx.listener(|this, _, _, cx| this.install_all_ports(true, cx))),
        )
    });
    let mut filters = div()
        .flex_none()
        .w_full()
        .mt(px(8.0))
        .px(px(20.0))
        .flex()
        .gap(px(if narrow { 10.0 } else { 18.0 }))
        .border_b_1()
        .border_color(rgb(p.line));
    for filter in [
        PortsFilter::All,
        PortsFilter::Installed,
        PortsFilter::Update,
        PortsFilter::Custom,
    ] {
        let active = app.ports_filter == filter;
        let count = match filter {
            PortsFilter::All => rows_all.len(),
            PortsFilter::Installed => rows_all.iter().filter(|row| row.installed).count(),
            PortsFilter::Update => updates,
            PortsFilter::Custom => rows_all.iter().filter(|row| row.recipe.is_none()).count(),
        };
        // An empty group is not worth a place, unless the person is looking at it.
        if count == 0 && !active && filter != PortsFilter::All {
            continue;
        }
        filters = filters.child(
            div()
                .id(SharedString::from(format!(
                    "ports-filter-{}",
                    filter.label()
                )))
                .role(Role::Button)
                .aria_label(filter.label())
                .cursor_pointer()
                .relative()
                .flex_none()
                .py(px(8.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(px(13.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if active { p.text } else { p.muted }))
                .hover(|style| style.text_color(rgb(p.text)))
                .child(filter.label())
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(p.muted))
                        .child(count.to_string()),
                )
                .when(active, |tab| {
                    tab.child(
                        div()
                            .absolute()
                            .bottom(px(-1.0))
                            .left(px(0.0))
                            .h(px(2.0))
                            .bg(rgb(p.accent))
                            .with_animation(
                                SharedString::from(format!("ports-filter-line-{}", filter.label())),
                                Animation::new(Duration::from_millis(200))
                                    .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                                    .with_max_fps(60.0),
                                |el, t| el.w(gpui::relative(t)),
                            ),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ports_filter = filter;
                    cx.notify();
                }))
                .pad_focus_ring(4.0),
        );
    }

    let sort_name = |sort: PortsSort| match sort {
        PortsSort::Fit => "Fit for this PC",
        PortsSort::Speed => "Frame rate",
        PortsSort::Graphics => "Graphics",
        PortsSort::Progress => "How finished it is",
        PortsSort::Reviews => "Reviews",
    };
    // The columns say themselves when they set the order; the other two are named here.
    let order = match app.ports_sort {
        PortsSort::Graphics | PortsSort::Reviews => {
            format!("By {}", sort_name(app.ports_sort).to_lowercase())
        }
        _ => "Sort".to_owned(),
    };
    let sort_menu = super::super::dropdown::choice_on(
        app,
        "ports-sort",
        168.0,
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .py(px(4.0))
            .text_color(rgb(p.muted))
            .hover(|style| style.text_color(rgb(p.text)))
            .child(order)
            .child(
                svg()
                    .path("icons/chevron-down.svg")
                    .size(px(10.0))
                    .text_color(rgb(p.muted)),
            ),
        "Sort ports",
        PortsSort::ALL
            .into_iter()
            .map(|sort| (sort_name(sort).to_owned(), sort == app.ports_sort))
            .collect(),
        p,
        cx,
        |this, index, _| {
            this.sort_ports_by(PortsSort::ALL[index.min(PortsSort::ALL.len() - 1)]);
        },
    );
    let headings = div()
        .flex_none()
        .w_full()
        .px(px(20.0))
        .pt(px(4.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(11.0))
        .child(div().flex_1().min_w(px(0.0)).flex().child(sort_menu))
        .when(!narrow, |row| {
            row.child(sort_heading(app, PortsSort::Speed, "Fps", FPS_WIDTH, p, cx))
                .child(sort_heading(
                    app,
                    PortsSort::Graphics,
                    "Gfx",
                    GRAPHICS_WIDTH,
                    p,
                    cx,
                ))
        })
        .child(sort_heading(
            app,
            PortsSort::Progress,
            "Done",
            DONE_WIDTH,
            p,
            cx,
        ))
        .child(sort_heading(app, PortsSort::Fit, "Fit", FIT_WIDTH, p, cx));

    let windows = cfg!(target_os = "windows");
    let blocked = |row: &PortRow| {
        !row.installed
            && vl_services::score::other_system(row).is_none()
            && !vl_services::score::supported_here(row, &app.ports.rig, windows)
    };
    let blocked_count = rows_all.iter().filter(|row| blocked(row)).count();
    let mut all_actions = div()
        .flex_none()
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .flex()
        .flex_wrap()
        .items_center()
        .border_t_1()
        .border_color(rgb(p.line));
    if blocked_count > 0 {
        let shown = app.ports_show_incompatible;
        all_actions = all_actions.child(
            mini_action(
                "ports-show-incompatible",
                format!(
                    "{} {blocked_count} that won't run here",
                    if shown { "Hide" } else { "Show" }
                ),
                p,
                cx,
                |this, _, _| this.ports_show_incompatible = !this.ports_show_incompatible,
            )
            .tooltip(tip("Ports made for another graphics card or system", p)),
        );
    }
    all_actions = all_actions.child(div().flex_1());
    if rows_all.iter().any(|row| row.installed) {
        all_actions = all_actions.child(
            mini_action(
                "ports-update-all",
                "Update all",
                p,
                cx,
                |this, _, cx| this.install_all_ports(true, cx),
            )
            .tooltip(tip(
                "Checks every installed port and updates the ones that are behind. Versions you chose yourself stay.",
                p,
            )),
        );
    }
    all_actions = all_actions.child(mini_action(
        "ports-install-all",
        "Install all",
        p,
        cx,
        |this, _, cx| this.request_install_all(cx),
    ));

    // The full list is in two parts, each with a heading when both have something in them.
    let here = visible.iter().filter(|row| row.installed).count();
    let split = app.ports_filter == PortsFilter::All && here > 0 && here < visible.len();
    let selected_index = selected_id_ref.and_then(|id| {
        visible
            .iter()
            .position(|row| row.id.eq_ignore_ascii_case(id))
    });
    if let Some(index) = selected_index {
        let mut scrolled = app.ports_scrolled_for.borrow_mut();
        let id = selected_id_ref.unwrap_or_default();
        if scrolled.as_deref() != Some(id) {
            let headings = match (split, index < here) {
                (false, _) => 0,
                (true, true) => 1,
                (true, false) => 2,
            };
            app.ports_scroll.scroll_to_item(index + headings);
            *scrolled = Some(id.to_owned());
        }
    }
    let mut list = div()
        .id("ports-list")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .track_scroll(&app.ports_scroll)
        .px(px(8.0))
        // Room for the glow of a gold line on the first row.
        .pt(px(4.0))
        .pb(px(8.0));
    let page_seq = app.page_anim_seq.get();
    if visible.is_empty() {
        list = if app.ports.rows.is_empty() && app.tasks.contains_key("bg:ports-refresh") {
            list.child(
                widgets::skeleton_rows("ports-loading", 8, 42.0, p)
                    .px(px(12.0))
                    .py(px(12.0)),
            )
        } else {
            list.child(
                div()
                    .px(px(12.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .child(if app.ports.rows.is_empty() {
                        "The list is empty. Press refresh to read it again."
                    } else {
                        "No port matches this search."
                    })
                    .when(!app.ports.rows.is_empty(), |note| {
                        note.child(
                            widgets::secondary_button("ports-empty-clear", "Show all ports", p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ports_search.clear();
                                    this.ports_filter = PortsFilter::All;
                                    cx.notify();
                                }))
                                .pad_focus(),
                        )
                    }),
            )
        };
    }
    for (index, row) in visible.iter().enumerate() {
        let selected = selected_id_ref.is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
        let best = best_id.is_some_and(|id| id.eq_ignore_ascii_case(&row.id))
            && !cfg!(target_os = "linux");
        let arrival = format!("{page_seq}-{}", app.ports_filter.label());
        if split && (index == 0 || index == here) {
            let (title, count) = if index == 0 {
                ("On this PC", here)
            } else {
                ("Not installed", visible.len() - here)
            };
            list = list.child(widgets::slide(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .pt(px(if index == 0 { 4.0 } else { 16.0 }))
                    .pb(px(4.0))
                    .flex()
                    .gap(px(4.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(title),
                    )
                    .child(count.to_string()),
                format!("ports-part-{title}-{arrival}"),
                index,
            ));
        }
        let state = RowState {
            selected,
            best,
            local: app
                .ports
                .installed_only
                .contains(&row.id.trim().to_lowercase()),
            queued: app.queued_install_position(&row.id).is_some(),
            needs_update: app.port_needs_update(row),
            blocked: blocked(row),
            progress: app.port_progress(&row.id),
            narrow,
            page_seq,
        };
        list = list.child(widgets::slide(
            port_row(row, index, &state, p, cx),
            format!("port-row-in-{}-{arrival}", row.id),
            index,
        ));
    }

    let rail = div()
        .flex_none()
        .w(px(rail_width(app)))
        .min_w(px(300.0))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(rgb(p.line))
        .child(header)
        .children(update_all)
        .child(filters)
        .child(headings)
        .child(list)
        .child(all_actions);

    let detail = if let Some(selected) = selected_id_ref
        && let Some(row) = rows_all
            .iter()
            .find(|row| row.id.eq_ignore_ascii_case(selected))
    {
        let (head, body) = render_detail(app, row, ports_anim_seq, p, cx);
        // The picture and the buttons stay; everything below them scrolls.
        div()
            .id("port-detail")
            .flex_1()
            .min_w(px(420.0))
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(super::super::art::backdrop(&row.id, p))
                    .child(head.pl(px(24.0)).pr(px(24.0)).pt(px(24.0)).pb(px(12.0)))
                    .when(row.installed, |head| {
                        head.child(super::super::panels::customize_gear(Page::Port, p, cx))
                    }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("port-body-{}", row.id)))
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(
                        body.pl(px(24.0))
                            .pr(px(24.0))
                            .pt(px(16.0))
                            .pb(px(24.0))
                            .with_animation(
                                SharedString::from(format!(
                                    "port-detail-{}-{}",
                                    row.id, ports_anim_seq
                                )),
                                widgets::stagger_animation(0),
                                |el, t| el.opacity(t).top(px(12.0 * (1.0 - t))),
                            ),
                    ),
            )
    } else {
        div()
            .id("port-detail-empty")
            .flex_1()
            .min_w(px(420.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                widgets::panel_card(p, 16.0)
                    .p(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(widgets::eyebrow(
                        if rows_all.is_empty() {
                            "NO PORTS LISTED"
                        } else {
                            "NO PORT SELECTED"
                        },
                        p,
                    ))
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(13.0))
                            .text_color(rgb(p.text))
                            .child(if rows_all.is_empty() {
                                "Nothing to list. The port catalogue could not be read."
                            } else {
                                "Choose a port from the list."
                            }),
                    ),
            )
    };

    div()
        .relative()
        .size_full()
        .flex()
        .child(rail)
        .child(detail)
        .into_any_element()
}

/// The list gives way to the port beside it on a small screen.
pub(in crate::ui) fn rail_width(app: &LauncherApp) -> f32 {
    if app.window_width.get() < 1120.0 {
        300.0
    } else {
        344.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparing_needs_both_numbers() {
        assert_eq!(higher(60.0, 30.0), Winner::Left);
        assert_eq!(higher(30.0, 60.0), Winner::Right);
        assert_eq!(higher(60.0, 60.0), Winner::Nobody);
        assert_eq!(higher(60.0, 0.0), Winner::Nobody);
        // This port needs 6 GB and the other 8: with the sides the other way round, this one wins.
        assert_eq!(higher(8.0, 6.0), Winner::Left);
    }

    #[test]
    fn updates_side_text_matches_the_windows_states() {
        let current = vl_services::updater::PortUpdateInfo {
            update_available: false,
            version_detail: "installed v1 · latest v1 · up to date".to_owned(),
            ..Default::default()
        };
        assert_eq!(
            updates_text("v1.0", true, true, true, Some(&current)),
            "Pinned to v1.0 · Latest follows releases"
        );
        assert_eq!(
            updates_text("", true, false, true, None),
            "Checking this port's repository…"
        );
        assert_eq!(
            updates_text("", false, true, true, Some(&current)),
            "A newer build is available above."
        );
        assert_eq!(
            updates_text("", false, false, true, Some(&current)),
            "installed v1 · latest v1 · up to date"
        );
        let blank = vl_services::updater::PortUpdateInfo::default();
        assert_eq!(
            updates_text("", false, false, true, Some(&blank)),
            "Up to date"
        );
        assert_eq!(
            updates_text("", false, false, true, None),
            "Not checked yet."
        );
        assert_eq!(
            updates_text("", false, false, false, Some(&current)),
            "Installing takes the latest version."
        );
    }

    #[test]
    fn the_gold_line_has_no_seam_and_goes_from_deep_to_light() {
        assert_eq!(gold_step(0), GOLD_DEEP);
        assert_eq!(gold_step(GOLD_STEPS / 2), GOLD_MID);
        assert_eq!(gold_step(GOLD_STEPS), GOLD_LIGHT);
        for spot in [0.0, 0.2, 0.7] {
            // Once round the row, and once round the clock.
            assert!((gold_light(spot, 0.3) - gold_light(spot + 1.0, 0.3)).abs() < 1e-4);
            assert!((gold_light(spot, 0.0) - gold_light(spot, 1.0)).abs() < 1e-4);
            assert!((0.0..=1.0).contains(&gold_light(spot, 0.3)));
        }
        assert!(gold_light(0.3, 0.3) > gold_light(0.55, 0.3));
    }

    #[test]
    fn a_row_names_every_card_once_and_its_system_last() {
        let p = &super::super::super::palette::PALETTES[0];
        let names = |row: &PortRow| -> Vec<String> {
            row_labels(row, p)
                .into_iter()
                .map(|(label, _)| label)
                .collect()
        };
        let mut row = PortRow {
            gpu_labels: vec!["nvidia".to_owned(), "AMD".to_owned(), "Linux".to_owned()],
            linux_good: true,
            ..PortRow::default()
        };
        assert_eq!(names(&row), ["NVIDIA", "AMD", "Linux"]);
        row.linux_good = false;
        assert_eq!(names(&row), ["NVIDIA", "AMD"]);
    }

    #[test]
    fn ring_path_walks_around_the_border_in_one_direction() {
        let path = RingPath::new(240.0, 80.0, 1.6, 4.4);
        let start = path.point_at(0.0);
        let end = path.point_at(path.total);
        assert!((start.0 - end.0).abs() < 1e-3 && (start.1 - end.1).abs() < 1e-3);
        let quarter = path.point_at(path.total * 0.25);
        let half = path.point_at(path.total * 0.5);
        let three = path.point_at(path.total * 0.75);
        // Top edge -> bottom-right corner -> bottom edge, clockwise and never reversing.
        let inset = 1.6;
        assert!(quarter.1 - inset < 1e-3 && quarter.0 > start.0);
        assert!((half.0 - (240.0 - inset - 4.4)).abs() < 1e-3);
        assert!((half.1 - (80.0 - inset)).abs() < 1e-3);
        assert!((three.1 - (80.0 - inset)).abs() < 1e-3 && three.0 < half.0);
    }

    #[test]
    fn progress_ease_holds_then_fills_monotonically() {
        assert_eq!(progress_ease(0.0), 0.0);
        assert_eq!(progress_ease(0.28), 0.0);
        let mid = progress_ease(0.5);
        let end = progress_ease(1.0);
        assert!(mid > 0.0 && mid < end);
        assert_eq!(end, 1.0);
    }

    #[test]
    fn count_up_formats_zero_and_final_percent() {
        assert_eq!(count_percent(0.0), "0%");
        assert_eq!(count_percent(-1.0), "0%");
        assert_eq!(count_percent(46.2), "46.2%");
        assert_eq!(count_percent(92.4), "92.4%");
        assert_eq!(count_percent(92.0), "92%");
    }
}
