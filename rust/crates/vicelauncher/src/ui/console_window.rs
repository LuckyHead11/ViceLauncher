//! Detached session console, mirroring the WPF `ConsoleWindow`: output on the left and the live
//! performance dashboard (frame rate, bands, CPU, GPU, memory, VRAM, session facts) on the right.

use std::time::Duration;

/// Linux does not tell how busy the graphics card is so far.
const CARD_MEASURED: bool = cfg!(not(target_os = "linux"));

use crate::ui::language::{ParentElement, as_is};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, PathBuilder, Render,
    SharedString, canvas, div, point, px, rgb,
};

use super::actions::modal_backdrop;
use super::palette::{Palette, palette};
use super::widgets;
use vl_services::console::{ConsoleSnapshot, snapshot};

pub struct ConsoleView {
    theme_pref: String,
    system_dark: bool,
    sidebar: bool,
    copied: bool,
    close_prompt: bool,
    allow_close: bool,
    snap: Option<ConsoleSnapshot>,
    output_scroll: gpui::ScrollHandle,
    last_output_lines: usize,
}

impl ConsoleView {
    pub fn new(theme_pref: String, system_dark: bool, cx: &mut Context<Self>) -> Self {
        let snap = snapshot();
        let last_output_lines = snap.as_ref().map_or(0, |state| state.line_count);
        let output_scroll = gpui::ScrollHandle::new();
        if last_output_lines > 0 {
            output_scroll.scroll_to_bottom();
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let next = snapshot();
                let running = next
                    .as_ref()
                    .is_some_and(|state| state.running && !state.finished);
                if this
                    .update(cx, |view, cx| {
                        let lines = next.as_ref().map_or(0, |state| state.line_count);
                        // Follow new output, unless the player scrolled up to read.
                        let left =
                            view.output_scroll.max_offset().y + view.output_scroll.offset().y;
                        if lines != view.last_output_lines && left < px(48.0) {
                            view.output_scroll.scroll_to_bottom();
                        }
                        view.last_output_lines = lines;
                        view.snap = next;
                        if !running {
                            view.close_prompt = false;
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            theme_pref,
            system_dark,
            sidebar: true,
            copied: false,
            close_prompt: false,
            allow_close: false,
            snap,
            output_scroll,
            last_output_lines,
        }
    }

    /// Called from the window's close request: while the port runs, show a warning first.
    pub fn allow_close(&mut self, cx: &mut Context<Self>) -> bool {
        let running = self
            .snap
            .as_ref()
            .is_some_and(|state| state.running && !state.finished);
        if !close_needs_prompt(running, self.allow_close) {
            return true;
        }
        if !self.close_prompt {
            self.close_prompt = true;
            cx.notify();
        }
        false
    }
}

fn close_needs_prompt(running: bool, allow_close: bool) -> bool {
    running && !allow_close
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// One-shot entrance animation with a small delay, so window sections cascade in.
fn enter_animation(duration_ms: u64, delay_ms: u64) -> Animation {
    let delay = (delay_ms as f32 / duration_ms as f32).clamp(0.0, 0.95);
    Animation::new(Duration::from_millis(duration_ms))
        .with_easing(move |t| {
            let local = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
            ease_out_cubic(local)
        })
        .with_max_fps(60.0)
}

fn mono(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .font_family(super::fonts::mono())
        .text_size(px(super::widgets::type_size(size)))
        .text_color(rgb(color))
        .child(text.into())
}

fn card(p: &Palette) -> Div {
    widgets::panel_card(p, 16.0)
        .px(px(16.0))
        .py(px(12.0))
        .mb(px(12.0))
        .flex()
        .flex_col()
}

/// `second` is a dashed line on the same scale, or empty.
fn chart(
    values: &[f64],
    second: &[f64],
    max: f64,
    colors: (u32, u32),
    grid: u32,
    height: f32,
) -> AnyElement {
    let lines = [(values.to_vec(), colors.0), (second.to_vec(), colors.1)];
    let max = max.max(1.0);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if width <= 2.0 || h <= 2.0 {
                return;
            }
            let origin = bounds.origin;
            let at = |x: f32, y: f32| origin + point(px(x), px(y));
            let mut grid_builder = PathBuilder::stroke(px(1.0));
            for index in 1..=2 {
                let y = h * index as f32 / 3.0;
                grid_builder.move_to(at(0.0, y));
                grid_builder.line_to(at(width, y));
            }
            if let Ok(path) = grid_builder.build() {
                window.paint_path(path, rgb(grid));
            }
            for (place, (values, color)) in lines.iter().enumerate() {
                if values.len() < 2 {
                    continue;
                }
                let mut line = PathBuilder::stroke(px(1.6));
                if place == 1 {
                    line = line.dash_array(&[px(6.0), px(3.0)]);
                }
                for (index, value) in values.iter().enumerate() {
                    let x = index as f32 / (values.len() - 1) as f32 * width;
                    let y = h - 1.5 - (value / max).clamp(0.0, 1.0) as f32 * (h - 3.0);
                    if index == 0 {
                        line.move_to(at(x, y));
                    } else {
                        line.line_to(at(x, y));
                    }
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, rgb(*color));
                }
            }
        },
    )
    .w_full()
    .h(px(height))
    .into_any_element()
}

fn plot(
    values: &[f64],
    second: &[f64],
    max: f64,
    max_label: &str,
    color: u32,
    p: &Palette,
    height: f32,
) -> Div {
    div()
        .mt(px(8.0))
        .flex()
        .items_start()
        .child(
            div()
                .w(px(38.0))
                .h(px(height))
                .mr(px(8.0))
                .flex()
                .flex_col()
                .justify_between()
                .items_end()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(max_label.to_owned())
                .child("0"),
        )
        .child(div().flex_1().min_w(px(0.0)).child(chart(
            values,
            second,
            max,
            (color, p.warn),
            p.line,
            height,
        )))
}

fn stat_cell(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(mono(value, 13.5, p.text).mt(px(4.0)))
}

fn system_card(
    title: &'static str,
    value: String,
    detail: String,
    history: &[f64],
    color: u32,
    p: &Palette,
) -> Div {
    card(p)
        .flex_1()
        .min_w(px(0.0))
        .mr(px(4.0))
        .mb(px(8.0))
        .px(px(16.0))
        .py(px(12.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(title),
        )
        .child(mono(value, 13.5, p.text).mt(px(4.0)))
        .child(plot(history, &[], 100.0, "100%", color, p, 48.0))
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(detail),
        )
}

fn info_row(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .mt(px(4.0))
        .flex()
        .items_start()
        .child(
            div()
                .w(px(88.0))
                .flex_none()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .font_family(super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child(value),
        )
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        "—".to_owned()
    } else if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", bytes / (1 << 20))
    }
}

fn avg(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

fn elapsed_text(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!(
        "{:02}:{:02}:{:02} elapsed",
        total / 3600,
        (total % 3600) / 60,
        total % 60
    )
}

fn dashboard(snap: &ConsoleSnapshot, p: &Palette) -> Div {
    let extra = super::palette_extra::extra(p.id);
    let fps_current = snap.fps_current.max(0.0);
    let has_generated = snap.generated_samples.iter().any(|value| *value >= 0.5);
    // Both lines have to fit, also when the scene just got heavier.
    let highest = if has_generated {
        let all = snap.fps_samples.iter().chain(&snap.generated_samples);
        all.copied().fold(fps_current, f64::max)
    } else {
        fps_current
    };
    let fps_ceiling = (highest * 1.2 / 30.0).ceil() * 30.0;
    let fps_max = 60.0_f32.max(fps_ceiling as f32);
    let frame_ms = if fps_current > 0.0 {
        format!("{:.1} ms / frame", 1000.0 / fps_current)
    } else {
        "— ms / frame".to_owned()
    };
    let dash = |value: f64| {
        if value > 0.0 {
            format!("{value:.1}")
        } else {
            "—".to_owned()
        }
    };

    // Frame rate card.
    let mut fps_card = card(p).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("FRAME RATE"),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("LIVE"),
            ),
    );
    fps_card = fps_card.child(
        div()
            .mt(px(4.0))
            .flex()
            .items_end()
            .child(mono(
                if fps_current > 0.0 {
                    format!("{fps_current:.0}")
                } else {
                    "—".to_owned()
                },
                42.0,
                widgets::chart_ink(p),
            ))
            .child(
                div()
                    .ml(px(8.0))
                    .mb(px(8.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.muted))
                    .child("fps"),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .mb(px(8.0))
                    .child(mono(frame_ms, 11.0, p.muted)),
            ),
    );
    if has_generated {
        fps_card = fps_card.child(super::pages::sessions::frame_legend(
            fps_current,
            snap.generated_current,
            p,
        ));
    }
    fps_card = fps_card.child(plot(
        &snap.fps_samples,
        if has_generated {
            &snap.generated_samples
        } else {
            &[]
        },
        fps_max as f64,
        &format!("{fps_max:.0}"),
        widgets::chart_ink(p),
        p,
        108.0,
    ));
    fps_card = fps_card.child(
        div()
            .mt(px(12.0))
            .flex()
            .child(stat_cell("AVG FPS", dash(snap.fps_avg), p))
            .child(stat_cell("MEDIAN", dash(snap.fps_median), p))
            .child(stat_cell("1% LOW", dash(snap.fps_low1), p))
            .child(stat_cell("5% LOW", dash(snap.fps_low5), p)),
    );
    let has_fps = snap.fps_avg > 0.0;
    fps_card = fps_card.child(
        div()
            .mt(px(8.0))
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(if has_fps {
                format!(
                    "{} readings  ·  {:.0} s measured",
                    snap.fps_samples.len(),
                    snap.elapsed_seconds.max(0.0)
                )
            } else {
                "Waiting for the first frames.".to_owned()
            }),
    );
    fps_card = fps_card.child(
        div()
            .mt(px(12.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.muted))
            .child("TIME IN BANDS"),
    );
    let has_bands = snap.bands.iter().any(|(_, percent)| *percent > 0.0);
    if !has_bands {
        fps_card = fps_card.child(
            div()
                .mt(px(4.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("Frame-rate readings will fill this in."),
        );
    } else {
        let colors = [
            p.danger,
            p.danger,
            p.warn,
            p.warn,
            extra.chart2,
            widgets::chart_ink(p),
            p.success,
        ];
        let mut bar = div()
            .mt(px(4.0))
            .w_full()
            .h(px(10.0))
            .rounded(px(6.0))
            .overflow_hidden()
            .flex()
            .bg(rgb(p.panel2));
        let mut legend = div().mt(px(8.0)).flex().flex_wrap();
        for (index, (label, percent)) in snap.bands.iter().enumerate() {
            if *percent <= 0.0 {
                continue;
            }
            let color = colors[index.min(colors.len() - 1)];
            bar = bar.child(
                div()
                    .h_full()
                    .flex_grow(percent.max(0.5) as f32)
                    .bg(rgb(color)),
            );
            legend = legend.child(
                div()
                    .mr(px(8.0))
                    .mb(px(4.0))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .size(px(8.0))
                            .rounded(px(2.0))
                            .bg(rgb(color))
                            .mr(px(4.0)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(label.clone()),
                    )
                    .child(mono(format!(" {percent:.0}%"), 11.0, p.muted)),
            );
        }
        fps_card = fps_card.child(bar).child(legend);
    }

    // System cards 2x2.
    let cpu_avg = avg(&snap.cpu_history);
    let gpu_avg = avg(&snap.gpu_history);
    let ram_avg = avg(&snap.ram_history);
    let vram_avg = avg(&snap.vram_history);
    let ram_line = if snap.ram_total_gb > 0.0 {
        format!(
            "{:.1} / {:.1} GB  ·  {:.0}%",
            snap.ram_used_gb,
            snap.ram_total_gb,
            snap.ram_used_gb * 100.0 / snap.ram_total_gb
        )
    } else {
        format!("{:.1} GB", snap.ram_used_gb)
    };
    let vram_line = if !CARD_MEASURED {
        "\u{2014}".to_owned()
    } else if snap.vram_total_gb > 0.0 {
        format!(
            "{:.1} / {:.1} GB  ·  {:.0}%",
            snap.vram_used_gb,
            snap.vram_total_gb,
            snap.vram_used_gb * 100.0 / snap.vram_total_gb
        )
    } else {
        format!("{:.1} GB", snap.vram_used_gb)
    };
    let sys_row1 = div()
        .flex()
        .gap(px(8.0))
        .child(system_card(
            "CPU",
            format!("{:.0}%", snap.cpu_percent),
            format!("avg {cpu_avg:.0}%  ·  peak {:.0}%", snap.cpu_peak),
            &snap.cpu_history,
            extra.chart1,
            p,
        ))
        .child(system_card(
            "GPU",
            if CARD_MEASURED {
                format!("{:.0}%", snap.gpu_percent)
            } else {
                "\u{2014}".to_owned()
            },
            if CARD_MEASURED {
                format!("avg {gpu_avg:.0}%  ·  peak {:.0}%", snap.gpu_peak)
            } else {
                "Not measured on Linux".to_owned()
            },
            &snap.gpu_history,
            extra.chart3,
            p,
        ));
    let sys_row2 = div()
        .flex()
        .gap(px(8.0))
        .child(system_card(
            "MEMORY",
            ram_line,
            format!(
                "avg {ram_avg:.0}%  ·  peak {:.0}% ({:.1} GB)",
                snap.ram_percent_peak,
                snap.ram_used_gb
                    .max(snap.ram_total_gb * snap.ram_percent_peak / 100.0)
            ),
            &snap.ram_history,
            extra.chart2,
            p,
        ))
        .child(system_card(
            "GPU MEMORY",
            vram_line,
            if CARD_MEASURED {
                format!(
                    "avg {vram_avg:.0}%  ·  peak {:.0}% ({:.1} GB)",
                    snap.vram_percent_peak,
                    snap.vram_used_gb
                        .max(snap.vram_total_gb * snap.vram_percent_peak / 100.0)
                )
            } else {
                "Not measured on Linux".to_owned()
            },
            &snap.vram_history,
            extra.chart4,
            p,
        ));

    let rig = [snap.gpu.trim(), snap.cpu.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    let session = card(p)
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("SESSION"),
        )
        .child(info_row("Started", snap.started_clock.clone(), p))
        .child(info_row(
            "Build",
            if snap.build.trim().is_empty() {
                "—".to_owned()
            } else {
                snap.build.clone()
            },
            p,
        ))
        .child(info_row(
            "Hardware",
            if rig.is_empty() {
                "—".to_owned()
            } else {
                rig
            },
            p,
        ))
        .child(info_row(
            "Game memory",
            format!("{} current", format_bytes(snap.game_memory_bytes)),
            p,
        ));

    div()
        .flex()
        .flex_col()
        .child(fps_card)
        .child(sys_row1)
        .child(sys_row2)
        .child(session)
}

impl Render for ConsoleView {
    fn render(&mut self, _window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(&self.theme_pref, self.system_dark);
        let snap = self.snap.clone().unwrap_or_default();
        let running = snap.running;
        let finished = snap.finished || !running;
        let dot_color = if snap.status.eq_ignore_ascii_case("STOPPED") {
            p.warn
        } else if finished && snap.exit_code != 0 {
            p.danger
        } else if running {
            p.success
        } else {
            p.muted
        };
        let badge = if snap.status.trim().is_empty() {
            if running { "LIVE" } else { "FINISHED" }
        } else {
            snap.status.as_str()
        };
        let port_name = if snap.port_name.trim().is_empty() {
            "Console".to_owned()
        } else {
            snap.port_name.clone()
        };
        _window.set_window_title(&format!("{port_name} · console"));

        let header = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(p.panel))
            .border_b_1()
            .border_color(rgb(p.line))
            .px(px(24.0))
            .py(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded(px(99.0))
                                    .bg(rgb(dot_color))
                                    .mr(px(8.0)),
                            )
                            .child(
                                div()
                                    .mr(px(12.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.muted))
                                    .child(badge.to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(px(24.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child(port_name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .flex()
                            .items_center()
                            .child(mono(elapsed_text(snap.elapsed_seconds), 12.0, p.text))
                            .when(!snap.build.trim().is_empty(), |this| {
                                this.child(
                                    div()
                                        .ml(px(12.0))
                                        .text_size(px(11.0))
                                        .text_color(rgb(p.muted))
                                        .child(format!("build {}", snap.build.trim())),
                                )
                            })
                            .when(
                                !snap.gpu.trim().is_empty() || !snap.cpu.trim().is_empty(),
                                |this| {
                                    let rig = [snap.gpu.trim(), snap.cpu.trim()]
                                        .into_iter()
                                        .filter(|part| !part.is_empty())
                                        .collect::<Vec<_>>()
                                        .join("  ·  ");
                                    this.child(
                                        div()
                                            .ml(px(12.0))
                                            .text_size(px(11.0))
                                            .text_color(rgb(p.muted))
                                            .child(rig),
                                    )
                                },
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        widgets::secondary_button_sized(
                            "console-graphs",
                            if self.sidebar {
                                "Hide sidebar"
                            } else {
                                "Show sidebar"
                            },
                            p,
                            12.0,
                            12.0,
                            5.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sidebar = !this.sidebar;
                            cx.notify();
                        })),
                    )
                    .child(
                        if running {
                            widgets::secondary_button_sized(
                                "console-stop",
                                "Stop",
                                p,
                                13.0,
                                24.0,
                                8.0,
                            )
                        } else {
                            widgets::ghost_button_sized(
                                "console-stop",
                                "Stopped",
                                p,
                                13.0,
                                24.0,
                                8.0,
                            )
                        }
                        .min_w(px(96.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.snap.as_ref().is_some_and(|snap| snap.finished) {
                                let _ = vl_services::console::stop();
                            }
                            cx.notify();
                        })),
                    )
                    .child({
                        #[cfg(target_os = "linux")]
                        {
                            super::app::window_controls_linux(
                                p,
                                _window.is_maximized(),
                                |this, _, cx| this.allow_close(cx),
                                cx,
                            )
                        }
                        #[cfg(not(target_os = "linux"))]
                        {
                            div()
                        }
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .h(px(2.0))
                    .overflow_hidden()
                    .child(
                        div().h_full().bg(rgb(p.accent)).with_animation(
                            "console-enter-accent",
                            Animation::new(Duration::from_millis(560))
                                .with_easing(ease_out_cubic)
                                .with_max_fps(60.0),
                            |el, t| el.w(gpui::relative(t)),
                        ),
                    ),
            )
            .with_animation("console-enter-header", enter_animation(260, 0), |el, t| {
                el.opacity(t).top(px(-8.0 * (1.0 - t)))
            });

        let stats_text = {
            let mut parts = vec![if snap.line_count == 1 {
                "1 line".to_owned()
            } else {
                format!("{} lines", snap.line_count)
            }];
            if snap.warn_count > 0 {
                parts.push(vl_core::count_text(snap.warn_count, "warning"));
            }
            if snap.error_count > 0 {
                parts.push(vl_core::count_text(snap.error_count, "error"));
            }
            parts.join("  ·  ")
        };
        let output_all = snap.lines.join("\n");
        let output_header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(24.0))
            .pt(px(12.0))
            .pb(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.muted))
                            .child("OUTPUT"),
                    )
                    .child(
                        div()
                            .ml(px(12.0))
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(stats_text),
                    ),
            )
            .child(
                widgets::ghost_button_sized(
                    "console-copy",
                    if self.copied { "Copied" } else { "Copy output" },
                    p,
                    11.5,
                    10.0,
                    4.0,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(output_all.clone()));
                    this.copied = true;
                    cx.notify();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        let _ = this.update(cx, |this, cx| {
                            this.copied = false;
                            cx.notify();
                        });
                    })
                    .detach();
                })),
            );
        let output_body = widgets::panel_card(p, 16.0)
            .id("console-output-scroll")
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .track_scroll(&self.output_scroll)
            .child(
                div()
                    .p(px(16.0))
                    .font_family(super::fonts::mono())
                    .text_size(px(13.0))
                    .text_color(rgb(p.text))
                    .flex()
                    .flex_col()
                    .children(if snap.lines.is_empty() {
                        vec![div().child("")]
                    } else {
                        snap.lines
                            .iter()
                            .map(|line| {
                                div()
                                    .w_full()
                                    .whitespace_normal()
                                    .child(as_is(line.clone()))
                            })
                            .collect()
                    }),
            );
        let output_col = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .px(px(24.0))
            .pb(px(24.0))
            .child(output_header)
            .child(output_body);

        let body = div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .child(output_col)
            .when(self.sidebar, |this| {
                this.child(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(452.0))
                        .h_full()
                        .border_l_1()
                        .border_color(rgb(p.line))
                        .child(
                            div()
                                .id("console-sidebar-scroll")
                                .size_full()
                                .overflow_y_scroll()
                                .px(px(24.0))
                                .pt(px(16.0))
                                .pb(px(24.0))
                                .child(dashboard(&snap, p)),
                        )
                        .with_animation(
                            "console-enter-sidebar",
                            enter_animation(420, 90),
                            |el, t| el.right(px(-16.0 * (1.0 - t))),
                        ),
                )
            })
            .with_animation("console-enter-body", enter_animation(340, 50), |el, t| {
                el.opacity(t).top(px(10.0 * (1.0 - t)))
            });

        let footer = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(rgb(p.line))
            .px(px(24.0))
            .py(px(8.0))
            .child(div().text_size(px(11.0)).text_color(rgb(p.muted)).child(
                if snap.status.trim().is_empty() {
                    if running {
                        "Running.".to_owned()
                    } else {
                        "Process exited.".to_owned()
                    }
                } else {
                    snap.status.clone()
                },
            ))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child("Stop ends the game. Live readings refresh every second."),
            )
            .with_animation(
                "console-enter-footer",
                enter_animation(320, 140),
                |el, t| el.opacity(t).top(px(6.0 * (1.0 - t))),
            );

        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.window))
            .text_color(rgb(p.text))
            .font_family(super::fonts::ui())
            .line_height(gpui::relative(1.333))
            .text_size(px(13.0))
            .child(header)
            .child(body)
            .child(footer);
        if self.close_prompt {
            let card = div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Close the console?"),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .mb(px(12.0))
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.muted))
                        .child(
                            "Closing this window will also shut down the running program and end the game session.",
                        ),
                )
                .child(
                    div()
                        .mt(px(8.0))
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            widgets::ghost_button_sized(
                                "console-close-cancel",
                                "Cancel",
                                p,
                                12.5,
                                12.0,
                                6.0,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_prompt = false;
                                cx.notify();
                            })),
                        )
                        .child(
                            widgets::danger_button("console-close-confirm", "Stop and close", p)
                                .on_click(cx.listener(|this, _, window, _cx| {
                                    let _ = vl_services::console::stop();
                                    this.allow_close = true;
                                    this.close_prompt = false;
                                    window.remove_window();
                                })),
                        ),
                );
            root = root.child(modal_backdrop(p, card));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::close_needs_prompt;

    #[test]
    fn console_close_warns_only_while_the_port_is_running() {
        assert!(close_needs_prompt(true, false));
        assert!(!close_needs_prompt(true, true));
        assert!(!close_needs_prompt(false, false));
    }
}
