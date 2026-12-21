use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, PathBuilder, Role,
    SharedString, Stateful, canvas, div, linear_color_stop, linear_gradient, point, px, rgb, rgba,
    svg,
};
use std::time::Duration;

use super::super::actions::{
    DialogAction, DialogState, PortProgress, PortsFilter, PortsSort, PrimaryAction, SearchTarget,
};
use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::palette_extra::{ThemeExtra, extra};
use super::super::state::Tab;
use super::super::widgets;
use vl_services::ports::PortRow;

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
                .mb(px(6.0))
                .flex()
                .items_start()
                .gap(px(7.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(rgb(color))
                        .child("–"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .whitespace_normal()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.text))
                        .child(line.clone()),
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
    label: &'static str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    f: impl Fn(&mut LauncherApp, &mut gpui::Window, &mut Context<LauncherApp>) + 'static,
) -> Stateful<Div> {
    mini_ghost(label, p)
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .on_click(cx.listener(move |this, _, window, cx| {
            f(this, window, cx);
            cx.notify();
        }))
}

fn install_bar(
    progress: Option<f64>,
    anim_id: SharedString,
    p: &Palette,
    theme: &ThemeExtra,
) -> Div {
    let track = div()
        .w_full()
        .h(px(4.0))
        .mt(px(4.0))
        .rounded(px(2.0))
        .overflow_hidden()
        .bg(rgb(p.panel2));
    match progress {
        Some(progress) => {
            let fraction = (progress / 100.0).clamp(0.0, 1.0) as f32;
            track.child(
                div()
                    .relative()
                    .h_full()
                    .w(gpui::relative(fraction))
                    .overflow_hidden()
                    .child(widgets::gradient_strip_rounded(
                        theme.progress,
                        90.0,
                        0.0,
                        false,
                        p,
                    )),
            )
        }
        None => track.child(widgets::indeterminate_progress_bar(
            anim_id,
            theme.progress,
            p,
        )),
    }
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
        .gap(px(9.0))
        .px(px(8.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .hover(|style| style.bg(rgb(p.panel2)))
        .active(|style| style.opacity(0.8))
        .child(
            div()
                .flex_none()
                .size(px(24.0))
                .rounded(px(6.0))
                .bg(widgets::with_alpha(p.accent, 0x22))
                .flex()
                .items_center()
                .justify_center()
                .child(svg().path(icon).size(px(12.0)).text_color(rgb(p.accent))),
        )
        .child(
            div()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(label),
                )
                .child(
                    div()
                        .mt(px(1.0))
                        .text_size(px(10.5))
                        .text_color(rgb(p.muted))
                        .child(hint),
                ),
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            f(this, window, cx);
            cx.notify();
        }))
}

pub(super) fn launch_dropdown(
    row_id: &str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let mods_id = row_id.to_owned();
    let bare_id = row_id.to_owned();
    div()
        .id("port-launch-dropdown")
        .occlude()
        .absolute()
        .top(px(50.0))
        .left(px(0.0))
        .w(px(256.0))
        .rounded(px(12.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(widgets::with_alpha(p.accent, 0x55))
        .p(px(5.0))
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(8.0))
                .pt(px(3.0))
                .pb(px(5.0))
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
}

fn gold_sweep(t: f32) -> f32 {
    t.rem_euclid(1.0)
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

fn shortest_wrap(delta: f32, total: f32) -> f32 {
    let half = total / 2.0;
    let mut d = delta % total;
    if d > half {
        d -= total;
    } else if d < -half {
        d += total;
    }
    d
}

fn best_gold_ring(anim_id: SharedString) -> impl IntoElement {
    let clock = std::rc::Rc::new(std::cell::Cell::new(0.0f32));
    let paint_clock = clock.clone();
    let ring = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w < 12.0 || h < 12.0 {
                return;
            }
            let origin = bounds.origin;
            let add_rect =
                |builder: &mut PathBuilder, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
                    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
                    let k = r * 0.552_284_8;
                    let at = |x: f32, y: f32| origin + point(px(x), px(y));
                    builder.move_to(at(x0 + r, y0));
                    builder.line_to(at(x1 - r, y0));
                    builder.cubic_bezier_to(at(x1, y0 + r), at(x1 - r + k, y0), at(x1, y0 + r - k));
                    builder.line_to(at(x1, y1 - r));
                    builder.cubic_bezier_to(at(x1 - r, y1), at(x1, y1 - r + k), at(x1 - r + k, y1));
                    builder.line_to(at(x0 + r, y1));
                    builder.cubic_bezier_to(at(x0, y1 - r), at(x0 + r - k, y1), at(x0, y1 - r + k));
                    builder.line_to(at(x0, y0 + r));
                    builder.cubic_bezier_to(at(x0 + r, y0), at(x0, y0 + r - k), at(x0 + r - k, y0));
                    builder.close();
                };
            let build = || -> Option<gpui::Path> {
                let mut builder = PathBuilder::fill();
                add_rect(&mut builder, 0.6, 0.6, w - 0.6, h - 0.6, 5.4);
                add_rect(&mut builder, 2.6, 2.6, w - 2.6, h - 2.6, 3.4);
                builder.build().ok()
            };
            // Soft halo around the rounded border.
            let build_halo = |width: f32| -> Option<gpui::Path> {
                let style = gpui::PathStyle::Stroke(gpui::StrokeOptions {
                    line_width: width,
                    line_cap: gpui::LineCap::Round,
                    line_join: gpui::LineJoin::Round,
                    miter_limit: 4.0,
                });
                let mut builder = PathBuilder::fill().with_style(style);
                add_rect(&mut builder, 1.2, 1.2, w - 1.2, h - 1.2, 5.0);
                builder.build().ok()
            };
            if let Some(path) = build_halo(10.0) {
                window.paint_path(path, rgba(0xFFB73312));
            }
            if let Some(path) = build_halo(5.0) {
                window.paint_path(path, rgba(0xFFC24D20));
            }
            // Base gold border with a diagonal warm gradient (dark corner to bright gold).
            if let Some(path) = build() {
                window.paint_path(
                    path,
                    linear_gradient(
                        45.0,
                        linear_color_stop(rgb(0x7A4E0E), 0.0),
                        linear_color_stop(rgb(0xE2A132), 0.58),
                    ),
                );
            }
            // Specular glint travelling around the rounded border by arc length, so it spins
            // smoothly in one direction through corners and straight edges.
            const SAMPLES: usize = 160;
            const BANDS: usize = 24;
            let path = RingPath::new(w, h, 1.6, 4.4);
            let phase = gold_sweep(paint_clock.get());
            let head = phase * path.total;
            let points: Vec<(f32, f32)> = (0..SAMPLES)
                .map(|i| path.point_at(path.total * i as f32 / SAMPLES as f32))
                .collect();
            let at = |x: f32, y: f32| origin + point(px(x), px(y));
            for (width, color, max_alpha, spread) in [
                (2.2f32, 0xFFF8E2u32, 0.95f32, 0.11f32),
                (4.8f32, 0xFFC24Du32, 0.28f32, 0.09f32),
            ] {
                let tail = (path.total * spread).max(8.0);
                let mut buckets: Vec<PathBuilder> = (0..=BANDS)
                    .map(|_| {
                        PathBuilder::fill().with_style(gpui::PathStyle::Stroke(
                            gpui::StrokeOptions {
                                line_width: width,
                                line_cap: gpui::LineCap::Round,
                                line_join: gpui::LineJoin::Round,
                                miter_limit: 4.0,
                            },
                        ))
                    })
                    .collect();
                let mut previous = 0usize;
                for (i, &(x0, y0)) in points.iter().enumerate() {
                    let (x1, y1) = points[(i + 1) % SAMPLES];
                    let mid = path.total * (i as f32 + 0.5) / SAMPLES as f32;
                    let d = shortest_wrap(mid - head, path.total);
                    let intensity = (-(d * d) / (tail * tail * 0.5)).exp();
                    let band = ((intensity * BANDS as f32).ceil() as usize).min(BANDS);
                    if band == 0 {
                        previous = 0;
                        continue;
                    }
                    let builder = &mut buckets[band];
                    if band != previous || i == 0 {
                        builder.move_to(at(x0, y0));
                    }
                    builder.line_to(at(x1, y1));
                    previous = band;
                }
                for (band, builder) in buckets.into_iter().enumerate().skip(1) {
                    if let Ok(built) = builder.build() {
                        let alpha = (band as f32 / BANDS as f32 * max_alpha * 255.0)
                            .round()
                            .clamp(0.0, 255.0) as u32;
                        window.paint_path(built, rgba((color << 8) | alpha));
                    }
                }
            }
        },
    )
    .absolute()
    .top(px(0.0))
    .left(px(0.0))
    .w_full()
    .h_full();
    let anim_clock = clock;
    ring.with_animation(
        anim_id,
        Animation::new(Duration::from_millis(3800))
            .repeat()
            .with_max_fps(60.0),
        move |el, t| {
            anim_clock.set(t);
            el
        },
    )
}

pub(super) fn local_badge(p: &Palette) -> Div {
    div()
        .flex_none()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .bg(widgets::with_alpha(p.warn, 0x26))
        .border_1()
        .border_color(widgets::with_alpha(p.warn, 0x66))
        .text_size(px(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.warn))
        .child("LOCAL")
}

fn mono(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .font_family(super::super::fonts::mono())
        .text_size(px(size))
        .text_color(rgb(color))
        .child(text.into())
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

/// A soft accent highlight that sweeps across the selected port row once.
fn shimmer_sweep(p: &Palette) -> Div {
    let clear = rgba(p.accent << 8);
    let tint = rgba((p.accent << 8) | 0x26);
    div()
        .flex()
        .w_full()
        .h_full()
        .child(div().w(px(72.0)).h_full().bg(linear_gradient(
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

fn mini_ghost(label: &'static str, p: &Palette) -> Div {
    div()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .cursor_pointer()
        .rounded(px(6.0))
        .px(px(8.0))
        .py(px(3.0))
        .hover(|style| style.bg(rgb(p.panel2)).opacity(0.9))
        .child(label)
}

fn segment(label: &'static str, active: bool, p: &Palette) -> Div {
    let mut item = div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(3.0))
        .text_size(px(11.5))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if active { p.text } else { p.tab }))
        .child(label);
    if active {
        item = item.bg(rgb(p.panel2)).border_1().border_color(rgb(p.line));
    }
    item
}

fn gpu_color(label: &str, theme: &ThemeExtra, p: &Palette) -> u32 {
    match label.to_ascii_uppercase().as_str() {
        "NVIDIA" => theme.nvidia,
        "AMD" => theme.amd,
        "INTEL" => 0x7CC4FF,
        "NATIVE LINUX" => p.accent,
        _ => p.muted,
    }
}

struct VerifiedTip {
    bg: u32,
    border: u32,
    fg: u32,
}

impl gpui::Render for VerifiedTip {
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
            .child("Verified by PortWatch")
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
        .tooltip(move |_, cx| cx.new(|_| VerifiedTip { bg, border, fg }).into())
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

#[allow(clippy::too_many_arguments)]
fn port_row(
    row: &PortRow,
    index: usize,
    anim_seq: u64,
    selected: bool,
    best: bool,
    local: bool,
    progress: Option<PortProgress>,
    queued: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let theme = extra(p.id);
    let click_id = row.id.clone();
    let mut outer = div()
        .id(SharedString::from(format!("port-row-{}", row.id)))
        .role(Role::Button)
        .aria_label(row.name.clone())
        .cursor_pointer()
        .relative()
        .w_full()
        .rounded(px(6.0))
        .active(|style| style.opacity(0.85))
        .hover(|style| style.bg(rgb(p.panel)));

    let name_color = if row.installed { p.text } else { p.muted };
    let mut name_line = div().flex().items_center().child(
        div()
            .max_w(px(196.0))
            .truncate()
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(name_color))
            .child(row.name.clone()),
    );
    if row.trend > 0 {
        name_line = name_line.child(
            div()
                .ml(px(5.0))
                .text_size(px(11.0))
                .text_color(rgb(p.success))
                .child("▲"),
        );
    } else if row.trend < 0 {
        name_line = name_line.child(
            div()
                .ml(px(5.0))
                .text_size(px(11.0))
                .text_color(rgb(p.danger))
                .child("▼"),
        );
    }
    name_line = name_line
        .child(
            div()
                .ml(px(8.0))
                .mr(px(4.0))
                .font_family(super::super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("FIT"),
        )
        .child(
            div()
                .font_family(super::super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child(if row.has_build() {
                    row.score.unwrap_or(0).to_string()
                } else {
                    "-".to_owned()
                }),
        );

    let mut chips = div().mt(px(5.0)).flex().items_center();
    let mut first_chip = true;
    let mut labels = row.gpu_labels.clone();
    if row.is_native_linux() && !labels.iter().any(|label| label == "NATIVE LINUX") {
        labels.push("NATIVE LINUX".to_owned());
    }
    for label in &labels {
        let mut chip = row_chip(label, gpu_color(label, theme, p), p)
            .px(px(4.0))
            .py(px(0.0));
        if !first_chip {
            chip = chip.ml(px(4.0));
        }
        first_chip = false;
        chips = chips.child(chip);
    }
    if local {
        chips = chips.child(local_badge(p).ml(px(5.0)));
    }
    chips = chips.child(
        div()
            .ml(px(5.0))
            .font_family(super::super::fonts::mono())
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(vl_services::score::percent_text(row.percent)),
    );
    if let Some(PortProgress::Determinate(progress)) = progress {
        chips = chips.child(
            div()
                .ml(px(6.0))
                .font_family(super::super::fonts::mono())
                .text_size(px(10.5))
                .text_color(rgb(p.accent))
                .child(format!("{}%", progress.round() as i64)),
        );
    }
    if queued {
        chips = chips.child(div().ml(px(5.0)).child(widgets::status_chip(
            "Waiting in Queue",
            widgets::Tone::Warning,
            p,
        )));
    }

    let rank = div()
        .w(px(26.0))
        .pt(px(7.0))
        .self_start()
        .font_family(super::super::fonts::mono())
        .text_size(px(11.0))
        .text_color(rgb(p.muted))
        .child(format!("{:02}", index + 1));

    let mut inner = div()
        .relative()
        .w_full()
        .min_h(px(54.0))
        .pl(px(16.0))
        .pr(px(10.0))
        .flex()
        .items_center()
        .rounded(px(5.0))
        .overflow_hidden()
        .border_1()
        .border_color(if selected {
            rgb(p.line)
        } else {
            rgba(0x00000000)
        })
        .bg(if selected {
            rgb(p.panel2)
        } else {
            rgba(0x00000000)
        });
    if selected {
        inner = inner.child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .w_full()
                .h_full()
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .left(px(-150.0))
                        .w(px(150.0))
                        .child(shimmer_sweep(p))
                        .with_animation(
                            SharedString::from(format!("port-shimmer-{}-{}", row.id, anim_seq)),
                            Animation::new(Duration::from_millis(720))
                                .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                                .with_max_fps(60.0),
                            |el, t| el.left(px(-150.0 + 480.0 * t)),
                        ),
                ),
        );
    }
    let mut info_col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .py(px(4.0))
        .child(name_line)
        .child(chips);
    if let Some(progress) = progress {
        let value = match progress {
            PortProgress::Determinate(value) => Some(value),
            PortProgress::Indeterminate => None,
        };
        info_col = info_col.child(install_bar(
            value,
            SharedString::from(format!("port-row-bar-{}", row.id)),
            p,
            theme,
        ));
    }
    inner = inner.child(rank).child(info_col);
    if !local {
        inner = inner.child(div().flex_none().pr(px(4.0)).child(portwatch_badge(
            SharedString::from(format!("portwatch-row-{}", row.id)),
            p,
        )));
    }
    if selected {
        inner = inner.child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(7.0))
                .bottom(px(7.0))
                .w(px(3.0))
                .rounded(px(1.5))
                .overflow_hidden()
                .child(widgets::gradient_strip_rounded(
                    theme.rail, 180.0, 1.5, true, p,
                )),
        );
    }
    outer = outer.child(inner);
    if best {
        outer = outer.child(best_gold_ring(SharedString::from(format!(
            "port-best-ring-{}",
            row.id
        ))));
    }
    outer.on_click(cx.listener(move |this, _, _, cx| {
        this.shell.select_port(&click_id);
        cx.notify();
    }))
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
        .mb(px(10.0))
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
    let mut cell = div().flex_1().min_w(px(0.0)).flex().flex_col();
    if first {
        cell = cell.pr(px(18.0));
    } else {
        cell = cell.border_l_1().border_color(rgb(p.line)).px(px(18.0));
    }
    cell.child(field_label(label, p))
        .child(
            div()
                .font_family(super::super::fonts::mono())
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if strong { p.text } else { p.muted }))
                .child(value.into()),
        )
        .child(
            div()
                .mt(px(2.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(sub.into()),
        )
}

fn version_line(label: &'static str, value: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .mb(px(3.0))
        .child(
            div()
                .mr(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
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

fn playtime_text(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds < 60 {
        "—".to_owned()
    } else if seconds < 3600 {
        format!("{} min", seconds / 60)
    } else {
        let hours = seconds as f64 / 3600.0;
        if hours < 10.0 {
            format!("{hours:.1} h")
        } else {
            format!("{hours:.0} h")
        }
    }
}

fn counts(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn render_detail(
    app: &LauncherApp,
    row: &PortRow,
    index: usize,
    anim_seq: u64,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let theme = extra(p.id);
    let local = app
        .ports
        .installed_only
        .contains(&row.id.trim().to_lowercase());
    let queue_pos = app.queued_install_position(&row.id);
    let mut content = div().flex().flex_col();

    // ---- header (BuildHeader) ----
    let mut meta_bits = vec![if row.gpu_labels.is_empty() {
        "any GPU".to_owned()
    } else {
        row.gpu_labels.join("/")
    }];
    if !row.approach.trim().is_empty() {
        meta_bits.push(row.approach.trim().to_owned());
    }
    if !row.repo.trim().is_empty() {
        meta_bits.push(row.repo.trim().to_owned());
    }
    content = content.child(
        div()
            .mb(px(10.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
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
                                this.child(widgets::status_chip(
                                    "Waiting in Queue",
                                    widgets::Tone::Warning,
                                    p,
                                ))
                            })
                            .when(local, |this| this.child(local_badge(p)))
                            .when(!local, |this| {
                                this.child(div().ml(px(5.0)).child(portwatch_badge(
                                    SharedString::from(format!("portwatch-detail-{}", row.id)),
                                    p,
                                )))
                            }),
                    )
                    .child(
                        div()
                            .pb(px(4.0))
                            .font_family(super::super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(format!("{:02}", index + 1)),
                    ),
            )
            .child(
                div()
                    .mt(px(7.0))
                    .max_w(px(900.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child(meta_bits.join("   ·   ")),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child("reading the board."),
            ),
    );

    // ---- notices (BuildNotice) ----
    if let Some(notice) = &row.notice {
        let warning = div()
            .mb(px(14.0))
            .max_w(px(720.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(widgets::with_alpha(p.warn, 0x66))
            .bg(widgets::with_alpha(p.warn, 0x16))
            .px(px(14.0))
            .py(px(12.0))
            .flex()
            .items_start()
            .child(
                div()
                    .flex_none()
                    .size(px(24.0))
                    .mr(px(11.0))
                    .rounded(px(7.0))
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
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(notice.title.clone()),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(11.5))
                            .text_color(rgb(p.muted))
                            .child(notice.text.clone()),
                    )
                    .when(!notice.link.is_empty(), |this| {
                        this.child(
                            div()
                                .mt(px(3.0))
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.accent))
                                .child(notice.link.clone()),
                        )
                    }),
            )
            .child(div().flex_none().ml(px(10.0)).child(mini_action(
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

    // ---- actions (BuildActions) ----
    let running = vl_services::install::is_running(&row.id) || row.phase == "Running";
    let mut installed_mods = 0usize;
    for installed in &app.mods.installed {
        if installed.port_id.eq_ignore_ascii_case(&row.id) {
            installed_mods += 1;
        }
    }
    let primary_label = if running {
        "Stop".to_owned()
    } else if queue_pos.is_some() {
        "Waiting in Queue".to_owned()
    } else if row.installed {
        if installed_mods > 0 {
            format!(
                "Launch ({} {})",
                installed_mods,
                if installed_mods == 1 { "mod" } else { "mods" }
            )
        } else {
            "Launch".to_owned()
        }
    } else {
        "Install".to_owned()
    };
    let pinned = app
        .snapshot
        .settings
        .favorite_port()
        .is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
    let launch_menu_open = app.launch_menu.as_deref() == Some(row.id.as_str());
    let launch_button = app.primary_button_ext(
        "port-launch",
        primary_label,
        Some(if row.installed && !running {
            "icons/play.svg"
        } else {
            "icons/download.svg"
        }),
        p,
        13.5,
        24.0,
        10.0,
        Some(138.0),
        PrimaryAction::PortPrimary(row.id.clone()),
        cx,
    );
    let mut launch_group = div().relative().flex().items_center().child(launch_button);
    if row.installed && !running {
        let toggle_id = row.id.clone();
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
                .rounded(px(8.0))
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
                .hover(|style| style.border_color(rgb(p.accent)).bg(rgb(p.panel)))
                .active(|style| style.opacity(0.75))
                .child("▾")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.launch_menu = if this.launch_menu.as_deref() == Some(toggle_id.as_str()) {
                        None
                    } else {
                        Some(toggle_id.clone())
                    };
                    cx.notify();
                })),
        );
    }
    let mut primary_row = div()
        .relative()
        .mb(px(8.0))
        .flex()
        .flex_wrap()
        .items_center()
        .child(launch_group)
        .child(
            widgets::secondary_icon_button("port-options", "icons/wrench.svg", "Options", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.launch_menu = None;
                        this.options_view = Some(super::super::options::OptionsView {
                            port_id: id.clone(),
                        });
                        cx.notify();
                    })
                }),
        )
        .child(
            widgets::secondary_icon_button("port-mods", "icons/mods.svg", "Mods", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.launch_menu = None;
                        this.mods_chosen_port = Some(id.clone());
                        this.mods_detail = None;
                        this.shell.select_tab(Tab::Mods);
                        this.reload_mods();
                        cx.notify();
                    })
                }),
        );
    if row.installed {
        primary_row = primary_row.child(
            widgets::secondary_icon_button("port-saves", "icons/save.svg", "Save manager", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.open_save_manager(&id);
                        cx.notify();
                    })
                }),
        );
    }
    primary_row = primary_row
        .child(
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
            }),
        )
        .child(
            widgets::ghost_icon_button("port-tools", "icons/wrench.svg", "Tools", p)
                .ml(px(16.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.open_tools(&id, cx);
                    })
                }),
        );
    if launch_menu_open {
        primary_row = primary_row.child(launch_dropdown(&row.id, p, cx));
    }
    content = content.child(primary_row);
    if let Some(position) = queue_pos {
        content = content.child(
            div()
                .mb(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(widgets::status_chip(
                    "Waiting in Queue",
                    widgets::Tone::Warning,
                    p,
                ))
                .child(div().text_size(px(11.5)).text_color(rgb(p.muted)).child(
                    if position == 1 {
                        "Starts as soon as the current download finishes.".to_owned()
                    } else {
                        format!("Position {position} in the install queue.")
                    },
                )),
        );
    } else if let Some(progress) = app.port_progress(&row.id) {
        let detail = app
            .tasks
            .iter()
            .find(|(task, _)| task.ends_with(&format!(":{}", row.id)))
            .map(|(_, task)| format!("{} · {}", task.label, task.detail))
            .unwrap_or_else(|| "Working…".to_owned());
        let bar_id = SharedString::from(format!("port-detail-bar-{}", row.id));
        let line = match progress {
            PortProgress::Determinate(value) => {
                format!("{}% — {detail}", value.round() as i64)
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
        content = content.child(
            div()
                .mb(px(8.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(p.accent))
                        .child(line),
                )
                .child(bar),
        );
    }
    content = content.child(
        div()
            .mb(px(10.0))
            .w_full()
            .h(px(1.0))
            .bg(rgb(p.line))
            .opacity(0.6),
    );

    let mut secondary_row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .child(
            widgets::ghost_icon_button("port-open-folder", "icons/folder.svg", "Open folder", p)
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| this.open_port_folder(&id, cx))
                }),
        )
        .child(
            widgets::ghost_icon_button("port-shortcut", "icons/monitor.svg", "Desktop shortcut", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| this.open_desktop_shortcut(&id, cx))
                }),
        );
    if !row.repo.trim().is_empty()
        || row
            .recipe
            .as_ref()
            .is_some_and(|r| !r.homepage.trim().is_empty())
    {
        secondary_row = secondary_row.child(
            widgets::secondary_icon_button("port-github", "icons/github.svg", "GitHub", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    cx.listener(move |this, _, _, cx| this.open_repo(&id, cx))
                }),
        );
    }
    let share = app
        .snapshot
        .settings
        .raw("shareData")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if share && row.installed {
        secondary_row = secondary_row.child(
            widgets::ghost_icon_button("port-review", "icons/star.svg", "Review", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    let name = row.name.clone();
                    let build = row.installed_ref.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.open_review_view(&id, &name, &build, cx);
                    })
                }),
        );
    }
    if row.installed {
        secondary_row = secondary_row.child(
            widgets::danger_icon_button("port-uninstall", "icons/trash.svg", "Uninstall", p)
                .ml(px(8.0))
                .on_click({
                    let id = row.id.clone();
                    let name = row.name.clone();
                    let installed_only = app
                        .ports
                        .installed_only
                        .contains(&row.id.trim().to_lowercase());
                    cx.listener(move |this, _, window, cx| {
                        let body = if installed_only {
                            "This removes the port's installed files and links. Your GTA VI folder and keepsakes stay untouched. Warning: this port is not on PortWatch's list — once uninstalled, it disappears from the list and cannot be installed again from this launcher unless PortWatch lists it later."
                        } else {
                            "This removes the port's installed files and links. Your GTA VI folder and keepsakes stay untouched."
                        };
                        this.open_dialog(
                            DialogState::confirm(
                                format!("Uninstall {name}?"),
                                body,
                                "Uninstall",
                                true,
                                DialogAction::Uninstall { port_id: id.clone() },
                            ),
                            window,
                            cx,
                        );
                    })
                }),
        );
    }
    content = content.child(secondary_row);

    if row.playtime_seconds >= 60.0 {
        content = content.child(
            div()
                .mt(px(10.0))
                .mb(px(12.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(format!(
                    "{} played  ·  {}",
                    playtime_text(row.playtime_seconds),
                    counts(row.runs.max(0) as usize, "run")
                )),
        );
    }

    let shader = if row.shaders_prepared {
        "Shaders are prepared for this build."
    } else {
        "Shaders are not prepared for this build. The first launch compiles them as it plays; Prepare shaders does it in one go."
    };
    content = content.child(
        div()
            .mt(px(8.0))
            .text_size(px(11.5))
            .text_color(rgb(p.muted))
            .child(shader),
    );

    // ---- metrics band (BuildStatusBand) ----
    let has_build = row.has_build();
    let fit = row.score.unwrap_or(0);
    let progress_cell = {
        let target = (120.0 * row.percent.clamp(0.0, 100.0) / 100.0) as f32;
        div()
            .flex_1()
            .min_w(px(0.0))
            .px(px(18.0))
            .border_l_1()
            .border_color(rgb(p.line))
            .flex()
            .flex_col()
            .child(field_label("PROGRESS", p))
            .child(if row.percent > 0.0 {
                let percent = row.percent;
                div()
                    .text_size(px(26.0))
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
                    .text_size(px(26.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("-")
                    .into_any_element()
            })
            .child(
                div()
                    .w(px(120.0))
                    .h(px(4.0))
                    .mt(px(6.0))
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
                            .child(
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
        ("-".to_owned(), "not measured".to_owned(), false)
    };
    let metrics = div()
        .w_full()
        .max_w(px(1200.0))
        .flex()
        .child(metric_cell(
            "FIT FOR THIS PC",
            if has_build {
                fit.to_string()
            } else {
                "-".to_owned()
            },
            if has_build {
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
                format!("{:.0} fps", row.fps)
            } else {
                "-".to_owned()
            },
            if has_build {
                "on the test rig"
            } else {
                "no playable build"
            },
            false,
            false,
            p,
        ))
        .child(metric_cell(
            "GRAPHICS",
            if has_build && row.render > 0.0 {
                format!("{:.0}%", row.render * 100.0)
            } else {
                "-".to_owned()
            },
            if has_build {
                vl_services::score::render_label(row.render)
            } else {
                "no playable build"
            },
            false,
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
    content = content.child(
        div()
            .w_full()
            .border_t_1()
            .border_b_1()
            .border_color(rgb(p.line))
            .py(px(14.0))
            .mb(px(16.0))
            .flex()
            .flex_col()
            .child(metrics)
            .child(
                div()
                    .mt(px(10.0))
                    .max_w(px(720.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child(vl_services::score::fit_reason(row, &app.ports.rig, fit)),
            ),
    );

    // ---- about this build (BuildBody / BuildAbout / BuildSideCard) ----
    let update_info = app
        .port_updates
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(&row.id))
        .map(|(_, info)| info.clone());
    let latest_text = update_info
        .as_ref()
        .map(|info| {
            if info.latest.trim().is_empty() {
                "no releases".to_owned()
            } else {
                info.latest.clone()
            }
        })
        .unwrap_or_else(|| "not checked yet".to_owned());
    let update_text = match &update_info {
        Some(info) if info.update_available => format!(
            "Update available: {} · Latest follows releases",
            info.latest
        ),
        Some(info) => format!("Up to date (latest {})", info.latest),
        None if pinned => "Pinned · Latest follows releases".to_owned(),
        None => "Not checked yet. Click Latest to check.".to_owned(),
    };
    let side = {
        let mut side = widgets::panel_card(p, 10.0)
            .flex_none()
            .w(px(300.0))
            .px(px(16.0))
            .py(px(14.0))
            .flex()
            .flex_col()
            .child(field_label("VERSION", p))
            .child(version_line(
                "Installed",
                if row.installed {
                    if row.installed_ref.trim().is_empty() {
                        "installed".to_owned()
                    } else {
                        row.installed_ref.trim().to_owned()
                    }
                } else {
                    "not installed".to_owned()
                },
                p,
            ))
            .child(version_line("Latest", latest_text.clone(), p));
        let pinned = app
            .snapshot
            .settings
            .raw("portVersions")
            .and_then(|map| map.get(row.id.as_str()))
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(pinned) = pinned {
            side = side.child(version_line("Pinned", pinned.to_owned(), p));
        }
        if row
            .recipe
            .as_ref()
            .is_some_and(|recipe| recipe.source.kind.eq_ignore_ascii_case("release"))
        {
            let id = row.id.clone();
            side = side
                .child(
                    div()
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
                            268.0,
                            true,
                            p,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.check_port_update_action(&id, cx);
                        })),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child("The next install takes the newest stable release and its default build. Changing versions can break saves or settings."),
                );
        } else {
            side = side.child(
                div()
                    .mt(px(6.0))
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
            .unwrap_or_else(|| "not set — open Settings and pick it".to_owned());
        side = side
            .child(field_label("GAME FOLDER", p))
            .child(
                div()
                    .mb(px(2.0))
                    .font_family(super::super::fonts::mono())
                    .text_size(px(11.0))
                    .text_color(rgb(if app.snapshot.settings.game_folder().is_some() {
                        p.muted
                    } else {
                        p.warn
                    }))
                    .child(game),
            )
            .child(side_divider(p))
            .child(field_label("UPDATES", p))
            .child(
                div()
                    .text_size(px(11.5))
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
                                        format!("{} — {}", release.tag, release.name.trim())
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
                        })),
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
                        })),
                    ),
            )
            .child(side_divider(p))
            .child(field_label("STATE", p))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child(state_line(row)),
            )
            .child(side_divider(p))
            .child(field_label("MALWARE CHECK", p))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child("Not checked yet. Windows Defender scans the port's own programs."),
            )
            .child(
                widgets::secondary_button_sized("port-scan", "Scan now", p, 13.0, 12.0, 5.0)
                    .mt(px(10.0))
                    .self_start()
                    .on_click({
                        let id = row.id.clone();
                        cx.listener(move |this, _, _, cx| this.scan_port(&id, cx))
                    }),
            );
        side
    };
    let summary = if !row.summary.trim().is_empty() {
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
    };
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
    let mut left = div().flex_1().min_w(px(0.0)).flex().flex_col().child(
        div()
            .mb(px(8.0))
            .child(widgets::eyebrow("ABOUT THIS BUILD", p)),
    );
    if !summary.is_empty() {
        left = left.child(
            div()
                .whitespace_normal()
                .line_height(px(19.0))
                .text_size(px(12.5))
                .text_color(rgb(p.text))
                .child(summary.clone()),
        );
    }
    if !pros.is_empty() || !cons.is_empty() {
        let mut lists = div()
            .mt(px(18.0))
            .w_full()
            .flex()
            .items_start()
            .gap(px(28.0));
        if !pros.is_empty() {
            lists = lists.child(about_list("PROS", &pros, p.success, p));
        }
        if !cons.is_empty() {
            lists = lists.child(about_list("CONS", &cons, p.warn, p));
        }
        left = left.child(lists);
    }
    content = content.child(
        div()
            .flex()
            .items_start()
            .gap(px(32.0))
            .child(left)
            .child(side),
    );

    // ---- options (BuildOptionsBlock) ----
    content = content.child(div().my(px(20.0)).child(widgets::divider(p)));
    content = content.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(widgets::eyebrow("OPTIONS · APPLIED AT LAUNCH", p))
            .child(mini_action("port-copy-log", "Copy log", p, cx, {
                let id = row.id.clone();
                move |this, _, cx| this.copy_port_log(&id, cx)
            })),
    );
    if let Some(recipe) = &row.recipe {
        let root = app.snapshot.local_root.clone();
        let settings = app.snapshot.settings.clone();
        let prefs = vl_services::store::load_prefs(&root, &settings, &row.id);
        let options = vl_services::store::load_options(&root, &settings, &row.id);
        let total = recipe.flags.len();
        let changed = recipe
            .flags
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
            "No documented flags for this build — launch arguments and environment variables stay in Tools."
                .to_owned()
        } else if changed == 0 && prefs.active_preset.trim().is_empty() {
            format!(
                "{total} setting{} · using recipe defaults",
                if total == 1 { "" } else { "s" }
            )
        } else if !prefs.active_preset.trim().is_empty() {
            format!(
                "{total} setting{} · preset {} · {changed} changed",
                if total == 1 { "" } else { "s" },
                prefs.active_preset.trim()
            )
        } else {
            format!(
                "{total} setting{} · {changed} changed from defaults",
                if total == 1 { "" } else { "s" }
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
            div()
                .mt(px(12.0))
                .max_w(px(760.0))
                .rounded(px(13.0))
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.line))
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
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
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.text))
                                        .child("Launch options"),
                                )
                                .child(
                                    div()
                                        .mt(px(3.0))
                                        .text_size(px(11.5))
                                        .text_color(rgb(p.muted))
                                        .child(options_summary),
                                )
                                .child(
                                    div()
                                        .mt(px(3.0))
                                        .text_size(px(11.0))
                                        .text_color(rgb(p.muted))
                                        .child(rec_line),
                                ),
                        )
                        .child(
                            div()
                                .id("port-open-options")
                                .role(Role::Button)
                                .aria_label("Open options")
                                .cursor_pointer()
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(7.0))
                                .min_h(px(34.0))
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(9.0))
                                .bg(rgb(p.accent))
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(p.accent_text))
                                .hover(|style| style.opacity(0.9))
                                .active(|style| style.opacity(0.75))
                                .child(
                                    svg()
                                        .path("icons/wrench.svg")
                                        .size(px(13.0))
                                        .text_color(rgb(p.accent_text)),
                                )
                                .child("Open options")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.options_view = Some(super::super::options::OptionsView {
                                        port_id: port_id.clone(),
                                    });
                                    cx.notify();
                                })),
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
                    .mt(px(10.0))
                    .max_w(px(720.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child(recipe_notes.to_owned()),
            );
        }
    } else {
        content = content.child(
            div()
                .mt(px(10.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child("No install recipe for this port in this build."),
        );
    }

    content.into_any_element()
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

    let header = div()
        .h(px(50.0))
        .w_full()
        .flex()
        .flex_col()
        .pl(px(16.0))
        .pr(px(10.0))
        .pt(px(4.0))
        .child(
            div()
                .h(px(20.0))
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("ALL PORTS", p))
                .child(mono(format!("{} ports", rows_all.len()), 11.0, p.muted)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(mini_action("ports-refresh", "Refresh", p, cx, |this, _, cx| {
                    this.refresh_ports_live(true, cx);
                }))
                .child(mini_action("ports-install-all", "Install all", p, cx, |this, _, cx| {
                    this.install_all_ports(false, cx);
                }))
                .child(mini_action("ports-update-all", "Update all", p, cx, |this, _, cx| {
                    this.install_all_ports(true, cx);
                }))
                .child(mini_action("ports-add-runner", "+ Runner", p, cx, |this, window, cx| {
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
                })),
        );

    let search_active = app.search_target == Some(SearchTarget::Ports);
    let search_text = if app.ports_search.is_empty() && !search_active {
        "Search ports".to_owned()
    } else {
        app.ports_search.clone()
    };
    let search = div().h(px(34.0)).px(px(14.0)).pb(px(4.0)).child(
        div()
            .id("ports-search")
            .role(Role::Button)
            .aria_label("Search ports")
            .cursor_pointer()
            .w_full()
            .h(px(26.0))
            .px(px(8.0))
            .py(px(2.0))
            .flex()
            .items_center()
            .rounded(px(4.0))
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(if search_active {
                rgb(p.accent)
            } else {
                rgb(p.line)
            })
            .text_size(px(12.0))
            .text_color(rgb(if app.ports_search.is_empty() {
                p.muted
            } else {
                p.text
            }))
            .child(search_text)
            .on_click(cx.listener(|this, _, window, cx| {
                this.search_target = Some(SearchTarget::Ports);
                window.focus(&this.input_focus, cx);
                cx.notify();
            })),
    );

    let mut filter_row = div()
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(rgb(p.line))
        .p(px(2.0));
    for filter in [
        PortsFilter::All,
        PortsFilter::Installed,
        PortsFilter::Update,
        PortsFilter::Custom,
    ] {
        let active = app.ports_filter == filter;
        let id = SharedString::from(format!("ports-filter-{}", filter.label()));
        filter_row = filter_row.child(
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(filter.label())
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ports_filter = filter;
                    cx.notify();
                }))
                .child(segment(filter.label(), active, p)),
        );
    }
    let filters = div().h(px(36.0)).px(px(14.0)).pt(px(5.0)).child(filter_row);

    let mut sort_row = div()
        .h(px(26.0))
        .px(px(14.0))
        .pt(px(6.0))
        .flex()
        .items_center()
        .child(
            div()
                .mr(px(7.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("SORT"),
        );
    for sort in PortsSort::ALL {
        let active = app.ports_sort == sort;
        let text = if active {
            format!("{} ▾", sort.label())
        } else {
            sort.label().to_owned()
        };
        sort_row = sort_row.child(
            div()
                .id(SharedString::from(format!("ports-sort-{}", sort.label())))
                .role(Role::Button)
                .aria_label(sort.label())
                .cursor_pointer()
                .mr(px(7.0))
                .px(px(3.0))
                .rounded(px(4.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if active { p.text } else { p.tab }))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ports_sort = sort;
                    cx.notify();
                })),
        );
    }

    let incompat_checked = app.ports_show_incompatible;
    let incompat = div()
        .id("ports-show-incompatible")
        .role(Role::Button)
        .aria_label("Show incompatible")
        .cursor_pointer()
        .h(px(30.0))
        .px(px(14.0))
        .flex()
        .items_center()
        .gap(px(9.0))
        .child(if incompat_checked {
            div()
                .w(px(15.0))
                .h(px(15.0))
                .rounded(px(3.0))
                .bg(rgb(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(rgb(p.accent_text))
                .child("✓")
        } else {
            div()
                .w(px(15.0))
                .h(px(15.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.panel))
        })
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child("Show incompatible"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.ports_show_incompatible = !this.ports_show_incompatible;
            cx.notify();
        }));

    let selected_index = selected_id_ref.and_then(|id| {
        visible
            .iter()
            .position(|row| row.id.eq_ignore_ascii_case(id))
    });
    if let Some(index) = selected_index {
        let mut scrolled = app.ports_scrolled_for.borrow_mut();
        let id = selected_id_ref.unwrap_or_default();
        if scrolled.as_deref() != Some(id) {
            app.ports_scroll.scroll_to_item(index);
            *scrolled = Some(id.to_owned());
        }
    }
    let mut list = div()
        .id("ports-list")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .track_scroll(&app.ports_scroll)
        .px(px(10.0))
        .py(px(2.0));
    let page_seq = app.page_anim_seq.get();
    if visible.is_empty() {
        list = list.child(
            div()
                .px(px(8.0))
                .py(px(14.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(if app.ports.rows.is_empty() {
                    "Nothing to list — press Refresh once the trackers answer."
                } else {
                    "No ports match this filter."
                }),
        );
    }
    for (index, row) in visible.iter().enumerate() {
        let selected = selected_id_ref.is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
        let best = best_id.is_some_and(|id| id.eq_ignore_ascii_case(&row.id))
            && cfg!(target_os = "windows");
        let progress = app.port_progress(&row.id);
        let local = app
            .ports
            .installed_only
            .contains(&row.id.trim().to_lowercase());
        let queued = app.queued_install_position(&row.id).is_some();
        let row_el = port_row(
            row,
            index,
            ports_anim_seq,
            selected,
            best,
            local,
            progress,
            queued,
            p,
            cx,
        )
        .with_animation(
            SharedString::from(format!("port-row-in-{}-{}", row.id, page_seq)),
            widgets::stagger_animation(index),
            |el, v| el.opacity(v).top(px(6.0 * (1.0 - v))),
        );
        list = list.child(row_el);
    }

    let rail = div()
        .w(px(344.0))
        .min_w(px(300.0))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(rgb(p.line))
        .child(header)
        .child(search)
        .child(filters)
        .child(sort_row)
        .child(incompat)
        .child(list);

    let detail = if let Some(selected) = selected_id_ref
        && let Some((index, row)) = rows_all
            .iter()
            .enumerate()
            .find(|(_, row)| row.id.eq_ignore_ascii_case(selected))
    {
        div()
            .id("port-detail")
            .flex_1()
            .min_w(px(420.0))
            .h_full()
            .overflow_y_scroll()
            .child(
                div()
                    .pl(px(28.0))
                    .pr(px(46.0))
                    .pt(px(16.0))
                    .pb(px(24.0))
                    .child(
                        div()
                            .child(render_detail(app, row, index, ports_anim_seq, p, cx))
                            .with_animation(
                                SharedString::from(format!(
                                    "port-detail-{}-{}",
                                    row.id, ports_anim_seq
                                )),
                                Animation::new(Duration::from_millis(130))
                                    .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                                    .with_max_fps(60.0),
                                |el, t| el.opacity(t),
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
                widgets::panel_card(p, 10.0)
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
                            .mt(px(6.0))
                            .text_size(px(13.0))
                            .text_color(rgb(p.text))
                            .child(if rows_all.is_empty() {
                                "Nothing to list — the port catalogue could not be read."
                            } else {
                                "Choose a port above."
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gold_ring_sweep_moves_with_the_animation_clock() {
        assert_eq!(gold_sweep(0.0), 0.0);
        assert!((gold_sweep(0.25) - 0.25).abs() < 1e-6);
        assert!((gold_sweep(0.75) - 0.75).abs() < 1e-6);
        assert_eq!(gold_sweep(1.0), 0.0);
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
        let wrapped = shortest_wrap(0.9 * path.total, path.total);
        assert!((wrapped + 0.1 * path.total).abs() < 1e-3);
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
