use gpui::prelude::*;
use gpui::{
    AnimationExt as _, AnyElement, Context, Div, FontWeight, PathBuilder, Role, SharedString,
    canvas, div, point, px, rgb,
};

use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::palette_extra::extra;
use super::super::state::Tab;
use super::super::widgets::{self, Glow};
use vl_services::sessions::{self, BandTone, SessionBand, SessionReport, SystemSample};

const MONO: &str = "Cascadia Mono";

fn mono(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    let text: SharedString = text.into();
    div()
        .font_family(MONO)
        .text_size(px(size))
        .text_color(rgb(color))
        .child(text)
}

fn caps(text: impl Into<SharedString>, size: f32, p: &Palette) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .child(text)
}

fn build_text(report: &SessionReport) -> &str {
    let trimmed = report.build.trim();
    if trimmed.is_empty() {
        "unknown"
    } else {
        trimmed
    }
}

fn page_root(p: &Palette, scroll_id: &'static str, content: Div) -> AnyElement {
    div()
        .relative()
        .size_full()
        .child(widgets::glow(p, Glow::SessionsViolet))
        .child(widgets::glow(p, Glow::SessionsPink))
        .child(
            div()
                .id(scroll_id)
                .size_full()
                .overflow_y_scroll()
                .child(content),
        )
        .into_any_element()
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    if let Some(key) = app.sessions_detail.as_deref()
        && let Some(report) = app.sessions.reports.iter().find(|row| row.key == key)
    {
        return render_detail(app, report, p, cx);
    }
    render_home(app, p, cx)
}

// ------------------------------------------------------------------------------------ statistics home

fn filter_group(label: &'static str, field: impl gpui::IntoElement, p: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .mr(px(12.0))
        .mb(px(8.0))
        .child(widgets::eyebrow(label, p))
        .child(div().mt(px(5.0)).child(field))
}

fn summary_cell(value: String, label: &'static str, color: u32, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(10.0))
        .child(
            mono(value, 23.0, color)
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis(),
        )
        .child(widgets::eyebrow(label, p).mt(px(2.0)))
}

fn port_header_cell(text: &'static str, width: Option<f32>, p: &Palette) -> Div {
    let cell = div()
        .text_size(px(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .whitespace_nowrap();
    match width {
        Some(width) => cell
            .w(px(width))
            .text_align(gpui::TextAlign::Right)
            .child(text),
        None => cell.flex_1().min_w(px(0.0)).child(text),
    }
}

fn port_value(text: String, width: f32, color: u32, p: &Palette) -> Div {
    let _ = p;
    mono(text, 11.5, color)
        .w(px(width))
        .text_align(gpui::TextAlign::Right)
        .whitespace_nowrap()
}

fn port_header_row(p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .child(port_header_cell("PORT", None, p))
        .child(port_header_cell("RUNS", Some(58.0), p))
        .child(port_header_cell("AVG FPS", Some(74.0), p))
        .child(port_header_cell("1% LOW", Some(74.0), p))
        .child(port_header_cell("PLAYED", Some(104.0), p))
        .child(port_header_cell("LAST RUN", Some(92.0), p))
}

fn port_data_row(group: &sessions::PortGroup, p: &Palette) -> Div {
    let avg = if group.avg_fps > 0.0 {
        format!("{:.1}", group.avg_fps)
    } else {
        "—".to_owned()
    };
    let low = if group.low1_fps > 0.0 {
        format!("{:.1}", group.low1_fps)
    } else {
        "—".to_owned()
    };
    div()
        .flex()
        .items_center()
        .w_full()
        .rounded(px(6.0))
        .px(px(10.0))
        .py(px(6.0))
        .hover(|style| style.bg(rgb(p.panel2)))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(group.name.clone()),
        )
        .child(port_value(group.runs.to_string(), 58.0, p.text, p))
        .child(port_value(avg, 74.0, p.accent, p))
        .child(port_value(low, 74.0, p.text, p))
        .child(port_value(
            sessions::duration_text(group.played_seconds),
            104.0,
            p.text,
            p,
        ))
        .child(port_value(group.last_short.clone(), 92.0, p.text, p))
}

fn mini_stat(value: String, label: &'static str, accent: bool, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(6.0))
        .child(
            mono(value, 12.5, if accent { p.accent } else { p.text })
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis(),
        )
        .child(widgets::eyebrow(label, p).mt(px(2.0)))
}

fn peak_text(peak: f64) -> String {
    sessions::optional_decimal_text(peak)
}

fn chart_spec_for_fps(report: &SessionReport, height: f32, p: &Palette) -> ChartSpec {
    let samples: Vec<(f64, f64)> = report
        .samples
        .iter()
        .filter(|sample| sample.at.is_finite() && sample.fps.is_finite())
        .map(|sample| (sample.at, sample.fps))
        .collect();
    let peak = samples.iter().map(|&(_, fps)| fps).fold(0.0_f64, f64::max);
    let last_at = samples.iter().map(|&(at, _)| at).fold(0.0_f64, f64::max);
    ChartSpec {
        points: samples,
        span: report.seconds.max(last_at).max(1.0),
        max: (peak * 1.08).max(10.0),
        height,
        stroke: p.accent,
        grid: p.line,
        reference: Some((report.median_fps, p.accent, 0.95)),
        average: Some((report.avg_fps, p.text, 120.0 / 255.0)),
        low: Some((report.low1_fps, p.danger, 150.0 / 255.0)),
        marks: report.shot_seconds.clone(),
    }
}

fn chart_block(report: &SessionReport, compact: bool, p: &Palette) -> Div {
    let valid = report
        .samples
        .iter()
        .filter(|sample| sample.at.is_finite() && sample.fps.is_finite())
        .count();
    if valid < 2 {
        let height = if compact { 86.0 } else { 128.0 };
        return div().w_full().mt(px(10.0)).child(
            div()
                .w_full()
                .h(px(height))
                .rounded(px(6.0))
                .bg(rgb(p.panel2))
                .border_1()
                .border_color(rgb(p.line))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(p.muted))
                        .child("No frame data in this session"),
                ),
        );
    }

    let peak = report
        .samples
        .iter()
        .filter(|sample| sample.at.is_finite() && sample.fps.is_finite())
        .map(|sample| sample.fps)
        .fold(0.0_f64, f64::max);
    let height = if compact { 64.0 } else { 190.0 };
    let mut block = div().flex().flex_col().w_full();
    if compact {
        block = block.mt(px(10.0));
    }
    block = block
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .mb(px(5.0))
                .child(
                    mono(format!("peak {} fps", peak_text(peak)), 11.0, p.muted)
                        .whitespace_nowrap(),
                )
                .child(
                    mono(
                        format!("median {:.1} fps", report.median_fps),
                        11.0,
                        p.accent,
                    )
                    .whitespace_nowrap(),
                ),
        )
        .child(chart_element(chart_spec_for_fps(report, height, p)));

    if !compact {
        block = block.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .mt(px(6.0))
                .child(mono("0:00", 11.0, p.muted))
                .child(mono(sessions::clock_text(report.seconds), 11.0, p.muted)),
        );
        let marks = report.shot_seconds.len();
        if marks > 0 {
            let text = if marks == 1 {
                "1 screenshot, marked on the timeline".to_owned()
            } else {
                format!("{marks} screenshots, marked on the timeline")
            };
            block = block.child(mono(text, 11.0, p.muted).mt(px(2.0)));
        }
    }
    block
}

fn session_card(
    report: &SessionReport,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let key = report.key.clone();
    let aria = if report.has_frames() {
        format!(
            "{}, {}, average {:.1} fps, median {:.1} fps. Open the full report.",
            report.port_name, report.started_text, report.avg_fps, report.median_fps
        )
    } else {
        format!(
            "{}, {}, no frame data. Open the full report.",
            report.port_name, report.started_text
        )
    };
    let mut top = div().flex().items_center().w_full().child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(report.port_name.clone()),
    );
    if !report.shots.is_empty() {
        let label = if report.shots.len() == 1 {
            "1 shot".to_owned()
        } else {
            format!("{} shots", report.shots.len())
        };
        top = top.child(widgets::chip(label, p.muted, p).px(px(6.0)).ml(px(8.0)));
    }

    let has = report.has_frames();
    let avg_value = if has {
        format!("{:.1} fps", report.avg_fps)
    } else {
        "—".to_owned()
    };
    let median_value = if has {
        format!("{:.1} fps", report.median_fps)
    } else {
        "—".to_owned()
    };
    let low_value = if has {
        format!("{:.1} fps", report.low1_fps)
    } else {
        "—".to_owned()
    };

    widgets::panel_card(p, 10.0)
        .id(SharedString::from(format!("session-card-{}", report.key)))
        .role(Role::Button)
        .aria_label(aria)
        .cursor_pointer()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(12.0))
        .mb(px(12.0))
        .px(px(13.0))
        .pt(px(11.0))
        .pb(px(12.0))
        .hover(|style| style.border_color(rgb(p.accent)).bg(rgb(p.panel2)))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.sessions_detail = Some(key.clone());
            cx.notify();
        }))
        .child(widgets::gradient_bar(extra(p.id).session_accent, p).mb(px(9.0)))
        .child(top)
        .child(
            widgets::meta_text(
                format!("{} · played {}", report.started_text, report.duration_text),
                p,
            )
            .mt(px(2.0)),
        )
        .child(widgets::meta_text(format!("build {}", build_text(report)), p).mt(px(2.0)))
        .child(chart_block(report, true, p))
        .child(
            div()
                .flex()
                .w_full()
                .mt(px(10.0))
                .child(mini_stat(avg_value, "AVERAGE", false, p))
                .child(mini_stat(median_value, "MEDIAN", true, p))
                .child(mini_stat(low_value, "1% LOW", false, p)),
        )
}

fn render_home(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let reports = app.visible_sessions();
    let all_count = app.sessions.reports.len();
    let hint = if reports.is_empty() && all_count > 0 {
        "No session matches these filters.".to_owned()
    } else {
        sessions::home_hint(&reports)
    };
    let ex = extra(p.id);
    let session_ports = app.session_ports();
    let port_label = app
        .sessions_filter_port
        .as_deref()
        .and_then(|id| {
            session_ports
                .iter()
                .find(|(port, _)| port.eq_ignore_ascii_case(id))
                .map(|(_, name)| name.clone())
        })
        .unwrap_or_else(|| "All ports".to_owned());
    let range_label = match app.sessions_filter_range {
        1 => "Last 7 days",
        2 => "Last 30 days",
        _ => "All time",
    };
    let sort_label = match app.sessions_sort {
        1 => "Oldest first",
        2 => "Best average",
        3 => "Longest",
        _ => "Newest first",
    };

    let mut content = div()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(18.0))
        .pl(px(28.0))
        .pr(px(16.0))
        .pb(px(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .child(widgets::eyebrow("PLAY HISTORY", p))
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(26.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Statistics"),
                )
                .child(widgets::meta_text(hint, p).mt(px(5.0)).w_full()),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .w_full()
                .mt(px(12.0))
                .child(filter_group(
                    "PORT",
                    div()
                        .id("sessions-filter-port")
                        .role(Role::Button)
                        .aria_label("Filter by port")
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let ports = this.session_ports();
                            let next = match this.sessions_filter_port.as_deref().and_then(|id| {
                                ports
                                    .iter()
                                    .position(|(port, _)| port.eq_ignore_ascii_case(id))
                            }) {
                                None => ports.first().map(|(id, _)| id.clone()),
                                Some(index) if index + 1 < ports.len() => {
                                    Some(ports[index + 1].0.clone())
                                }
                                Some(_) => None,
                            };
                            this.sessions_filter_port = next;
                            cx.notify();
                        }))
                        .child(widgets::field_box(port_label, 190.0, true, p)),
                    p,
                ))
                .child(filter_group(
                    "RANGE",
                    div()
                        .id("sessions-filter-range")
                        .role(Role::Button)
                        .aria_label("Filter by time range")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sessions_filter_range = (this.sessions_filter_range + 1) % 3;
                            cx.notify();
                        }))
                        .child(widgets::field_box(range_label, 130.0, true, p)),
                    p,
                ))
                .child(filter_group(
                    "SORT",
                    div()
                        .id("sessions-sort")
                        .role(Role::Button)
                        .aria_label("Sort sessions")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sessions_sort = (this.sessions_sort + 1) % 4;
                            cx.notify();
                        }))
                        .child(widgets::field_box(sort_label, 150.0, true, p)),
                    p,
                )),
        );

    if !reports.is_empty() {
        let totals = sessions::summary(&reports);
        let avg = if totals.avg_fps > 0.0 {
            format!("{:.1} fps", totals.avg_fps)
        } else {
            "—".to_owned()
        };
        let low = if totals.low1_fps > 0.0 {
            format!("{:.1} fps", totals.low1_fps)
        } else {
            "—".to_owned()
        };
        let cells = div()
            .flex()
            .items_start()
            .w_full()
            .child(summary_cell(totals.runs.to_string(), "RUNS", ex.chart3, p))
            .child(summary_cell(
                sessions::duration_text(totals.total_seconds),
                "TIME PLAYED",
                ex.chart2,
                p,
            ))
            .child(summary_cell(avg, "AVERAGE FPS", p.accent, p))
            .child(summary_cell(low, "WEIGHTED 1% LOW", p.warn, p))
            .child(summary_cell(
                totals.ports.to_string(),
                if totals.ports == 1 { "PORT" } else { "PORTS" },
                p.muted,
                p,
            ));
        let inner = div()
            .relative()
            .w_full()
            .rounded(px(13.0))
            .bg(rgb(p.panel))
            .px(px(18.0))
            .py(px(14.0))
            .child(cells);
        let strip = widgets::gradient_frame(ex.session_accent, 14.0, 1.0, p).child(inner);
        content = content.child(div().mt(px(2.0)).mb(px(10.0)).mr(px(12.0)).child(strip));

        let groups = sessions::port_groups(&reports);
        if groups.len() >= 2 {
            let mut rows = div().flex().flex_col().w_full().child(port_header_row(p));
            for group in &groups {
                rows = rows.child(port_data_row(group, p));
            }
            let card = widgets::panel_card(p, 10.0)
                .flex()
                .flex_col()
                .w_full()
                .px(px(14.0))
                .py(px(4.0))
                .child(rows);
            content = content.child(
                div()
                    .mt(px(2.0))
                    .mb(px(10.0))
                    .mr(px(12.0))
                    .child(widgets::eyebrow("PORTS ON THIS PC", p).mb(px(6.0)))
                    .child(card),
            );
        }
    }

    content = content.child(div().w_full().mb(px(10.0)).child(widgets::divider(p)));

    if reports.is_empty() {
        let open_ports = widgets::secondary_icon_button(
            "sessions-open-ports",
            "icons/ports.svg",
            "Open Ports",
            p,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.shell.select_tab(Tab::Ports);
            cx.notify();
        }));
        let card = widgets::empty_state(
            "icons/ports.svg",
            "No sessions yet",
            "Press Play on any port. When it closes, its frame times, the time in each band, its memory and the build's own notes are kept here.",
            p,
        )
        .child(div().mt(px(14.0)).flex().child(open_ports));
        content = content.child(
            div()
                .w_full()
                .max_w(px(640.0))
                .mr(px(12.0))
                .mb(px(12.0))
                .child(card),
        );
    } else {
        let mut grid = div().flex().flex_col().w_full();
        let page_seq = app.page_anim_seq.get();
        let mut card_index = 0usize;
        for chunk in reports.chunks(3) {
            let mut row = div().flex().w_full().items_start();
            for slot in 0..3 {
                if let Some(report) = chunk.get(slot) {
                    let card = session_card(report, p, cx).with_animation(
                        SharedString::from(format!("session-card-in-{}-{}", report.key, page_seq)),
                        widgets::stagger_animation(card_index),
                        |el, v| el.opacity(v).top(px(6.0 * (1.0 - v))),
                    );
                    row = row.child(card);
                    card_index += 1;
                } else {
                    row = row.child(div().flex_1().min_w(px(0.0)).mr(px(12.0)).mb(px(12.0)));
                }
            }
            grid = grid.child(row);
        }
        content = content.child(grid);
    }

    page_root(p, "sessions-home-scroll", content)
}

// ------------------------------------------------------------------------------------ report detail

fn stat_big_cell(value: String, label: &'static str, accent: bool, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(12.0))
        .child(
            mono(value, 24.0, if accent { p.accent } else { p.text })
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis(),
        )
        .child(widgets::eyebrow(label, p).mt(px(3.0)))
}

fn stat_fact_cell(value: String, label: &'static str, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(12.0))
        .child(
            mono(value, 13.0, p.text)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis(),
        )
        .child(widgets::eyebrow(label, p).mt(px(2.0)))
}

fn stat_band(report: &SessionReport, p: &Palette) -> Div {
    let has = report.has_frames();
    let fps = |value: f64| {
        if has {
            format!("{value:.1} fps")
        } else {
            "—".to_owned()
        }
    };
    let frames = if report.frames > 0 {
        sessions::count_text(report.frames)
    } else {
        "—".to_owned()
    };
    let memory = if report.peak_working_set > 0 {
        sessions::bytes_text(report.peak_working_set)
    } else {
        "—".to_owned()
    };
    let ram = if report.peak_ram_percent > 0.0 {
        format!("{:.1}%", report.peak_ram_percent)
    } else {
        "—".to_owned()
    };
    let vram = if report.peak_vram_gb > 0.0 {
        format!("{:.1} GB", report.peak_vram_gb)
    } else {
        "—".to_owned()
    };
    let cpu = if report.avg_cpu_percent > 0.0 {
        format!("{:.1}%", report.avg_cpu_percent)
    } else {
        "—".to_owned()
    };

    widgets::panel_card(p, 14.0)
        .flex()
        .flex_col()
        .w_full()
        .mt(px(16.0))
        .px(px(16.0))
        .py(px(14.0))
        .child(
            div()
                .flex()
                .items_start()
                .w_full()
                .child(stat_big_cell(fps(report.avg_fps), "AVERAGE", false, p))
                .child(stat_big_cell(fps(report.median_fps), "MEDIAN", true, p))
                .child(stat_big_cell(fps(report.low5_fps), "5% LOW", false, p))
                .child(stat_big_cell(fps(report.low1_fps), "1% LOW", false, p))
                .child(stat_big_cell(frames, "FRAMES", false, p)),
        )
        .child(
            div()
                .w_full()
                .mt(px(12.0))
                .mb(px(10.0))
                .child(widgets::divider(p)),
        )
        .child(
            div()
                .flex()
                .items_start()
                .w_full()
                .child(stat_fact_cell(
                    report.duration_text.clone(),
                    "TIME PLAYED",
                    p,
                ))
                .child(stat_fact_cell(memory, "PEAK MEMORY", p))
                .child(stat_fact_cell(ram, "PEAK RAM", p))
                .child(stat_fact_cell(vram, "PEAK VRAM", p))
                .child(stat_fact_cell(cpu, "AVERAGE CPU", p)),
        )
}

fn compare_cell(label: &'static str, run: f64, base: f64, delta: f64, p: &Palette) -> Div {
    let color = if delta >= 0.0 { p.success } else { p.danger };
    div()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(10.0))
        .child(
            mono(sessions::delta_text(delta), 19.0, color)
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis(),
        )
        .child(widgets::eyebrow(label, p).mt(px(2.0)))
        .child(widgets::meta_text(format!("run {run:.1} · port {base:.1}"), p).mt(px(2.0)))
}

fn compare_card(report: &SessionReport, compare: sessions::CompareBand, p: &Palette) -> Div {
    widgets::panel_card(p, 14.0)
        .flex()
        .flex_col()
        .w_full()
        .mt(px(8.0))
        .px(px(14.0))
        .py(px(14.0))
        .child(widgets::eyebrow(
            format!(
                "THIS RUN VS {} · {} RUNS",
                report.port_name.to_uppercase(),
                compare.runs
            ),
            p,
        ))
        .child(
            widgets::meta_text("The port's own runs, weighted by how long each lasted.", p)
                .mt(px(2.0)),
        )
        .child(
            div()
                .flex()
                .items_start()
                .w_full()
                .mt(px(10.0))
                .child(compare_cell(
                    "AVERAGE",
                    report.avg_fps,
                    compare.avg_fps,
                    compare.avg_delta,
                    p,
                ))
                .child(compare_cell(
                    "1% LOW",
                    report.low1_fps,
                    compare.low1_fps,
                    compare.low1_delta,
                    p,
                ))
                .child(compare_cell(
                    "MEDIAN",
                    report.median_fps,
                    compare.median_fps,
                    compare.median_delta,
                    p,
                )),
        )
}

fn section(title: &'static str, sub: Option<String>, card: Div, p: &Palette) -> Div {
    let mut outer = div()
        .flex()
        .flex_col()
        .w_full()
        .mt(px(20.0))
        .child(widgets::eyebrow(title, p).mb(px(2.0)));
    if let Some(sub) = sub {
        outer = outer.child(widgets::meta_text(sub, p).w_full());
    }
    outer.child(card.mt(px(8.0)))
}

fn fmt_percent(value: f64) -> String {
    format!("{value:.0}%")
}

fn fmt_gb(value: f64) -> String {
    format!("{value:.1} GB")
}

fn metric_card(
    title: &'static str,
    color: u32,
    points: Vec<(f64, f64)>,
    span: f64,
    format: fn(f64) -> String,
    p: &Palette,
) -> Option<Div> {
    if points.is_empty() {
        return None;
    }
    let peak = points
        .iter()
        .map(|&(_, value)| value)
        .filter(|value| value.is_finite())
        .fold(0.0_f64, f64::max);
    if peak <= 0.0 {
        return None;
    }
    let average = points
        .iter()
        .map(|&(_, value)| if value.is_finite() { value } else { 0.0 })
        .sum::<f64>()
        / points.len() as f64;
    let spec = ChartSpec {
        points,
        span,
        max: (peak * 1.12).max(1.0),
        height: 92.0,
        stroke: color,
        grid: p.line,
        reference: Some((average, p.text, 240.0 / 255.0)),
        average: None,
        low: None,
        marks: Vec::new(),
    };
    Some(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .mr(px(10.0))
            .mb(px(10.0))
            .rounded(px(8.0))
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .px(px(11.0))
            .pt(px(9.0))
            .pb(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .child(widgets::eyebrow(title, p))
                    .child(
                        mono(
                            format!("peak {} · avg {}", format(peak), format(average)),
                            11.0,
                            p.muted,
                        )
                        .whitespace_nowrap(),
                    ),
            )
            .child(div().mt(px(7.0)).w_full().child(chart_element(spec))),
    )
}

fn band_color(label: &str, p: &Palette) -> u32 {
    match sessions::band_tone(label) {
        BandTone::Danger => p.danger,
        BandTone::Warn => p.warn,
        BandTone::Accent => p.accent,
        BandTone::Success => p.success,
    }
}

fn band_section(bands: &[&SessionBand], p: &Palette) -> Div {
    let shown: Vec<&SessionBand> = bands
        .iter()
        .copied()
        .filter(|band| band.percent > 0.05)
        .collect();
    let mut bar = div().flex().items_center().w_full().h(px(12.0));
    for (index, band) in shown.iter().enumerate() {
        let mut segment = div()
            .h(px(12.0))
            .rounded(px(2.0))
            .bg(rgb(band_color(&band.label, p)))
            .flex_grow(band.percent.max(0.05) as f32);
        if index + 1 < shown.len() {
            segment = segment.mr(px(2.0));
        }
        bar = bar.child(segment);
    }
    let mut legend = div().flex().flex_wrap().items_center().w_full().mt(px(9.0));
    for band in bands {
        let color = band_color(&band.label, p);
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .mr(px(20.0))
                .mt(px(4.0))
                .child(
                    div()
                        .size(px(7.0))
                        .rounded(px(3.5))
                        .bg(rgb(color))
                        .mr(px(6.0)),
                )
                .child(mono(format!("{} fps", band.label), 11.0, p.text).whitespace_nowrap())
                .child(
                    mono(
                        format!(
                            "{} s · {}%",
                            sessions::optional_decimal_text(band.seconds),
                            sessions::optional_decimal_text(band.percent)
                        ),
                        11.0,
                        p.muted,
                    )
                    .ml(px(4.0))
                    .whitespace_nowrap(),
                ),
        );
    }
    let card = widgets::panel_card(p, 10.0)
        .flex()
        .flex_col()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .child(bar)
        .child(legend);
    let measured: f64 = bands.iter().map(|band| band.seconds.max(0.0)).sum();
    let sub = format!(
        "{} measured · a reading stands for the time until the next one.",
        sessions::duration_text(measured)
    );
    section("TIME IN EACH FRAME-RATE BAND", Some(sub), card, p)
}

fn render_detail(
    app: &LauncherApp,
    report: &SessionReport,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let ex = extra(p.id);
    let mut content = div()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(16.0))
        .pl(px(28.0))
        .pr(px(28.0))
        .pb(px(26.0));

    let back =
        widgets::secondary_icon_button("session-back", "icons/arrow-left.svg", "All sessions", p)
            .on_click(cx.listener(|this, _, _, cx| {
                this.sessions_detail = None;
                cx.notify();
            }));
    content = content.child(div().flex().mb(px(12.0)).child(back));

    // Header: the port title on the left, the visual share action on the right.
    content = content.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(30.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(report.port_name.clone()),
            )
            .child(
                div().ml(px(12.0)).child(
                    widgets::secondary_icon_button(
                        "session-share",
                        "icons/arrow-up-right.svg",
                        "Share to the Vice Board",
                        p,
                    )
                    .on_click(cx.listener({
                        let report = report.clone();
                        move |this, _, _, cx| {
                            this.share_session_action(&report, cx);
                        }
                    })),
                ),
            ),
    );
    content = content.child(
        widgets::meta_text(
            format!(
                "{} · played {} · build {}",
                report.started_text,
                report.duration_text,
                build_text(report)
            ),
            p,
        )
        .mt(px(6.0))
        .w_full(),
    );
    if !report.machine.trim().is_empty() {
        content = content.child(
            widgets::meta_text(report.machine.clone(), p)
                .mt(px(2.0))
                .w_full(),
        );
    }

    let mut caveats: Vec<String> = Vec::new();
    if report.whole_session {
        caveats.push(
            "This session was shorter than the two-minute warm-up, so every reading counts."
                .to_owned(),
        );
    } else if report.skip_seconds > 0.0 {
        caveats.push(format!(
            "The first {} minutes are left out of every figure above: {:.1} minutes were measured.",
            sessions::optional_decimal_text((report.skip_seconds / 60.0).floor()),
            report.measured_seconds / 60.0
        ));
    }
    if !report.has_frames() {
        caveats.push(
            "The launcher could not read the frames and this build did not print frame times, so only the time, memory and notes are here."
                .to_owned(),
        );
    }
    if !caveats.is_empty() {
        let mut block = div().flex().flex_col().w_full().mt(px(8.0));
        for line in caveats {
            block = block.child(widgets::meta_text(line, p).mt(px(2.0)).w_full());
        }
        content = content.child(block);
    }

    content = content.child(stat_band(report, p));

    if let Some(compare) = sessions::compare_band(&app.sessions.reports, report) {
        content = content.child(compare_card(report, compare, p));
    }

    // Frame rate over the session, with its chart or the empty-card wording.
    let fps_card = widgets::panel_card(p, 10.0)
        .flex()
        .flex_col()
        .w_full()
        .px(px(14.0))
        .pt(px(10.0))
        .pb(px(12.0))
        .child(chart_block(report, false, p));
    let fps_sub = format!(
        "average {:.1} fps · the slowest 1% ran at {:.1} fps",
        report.avg_fps, report.low1_fps
    );
    content = content.child(section(
        "FRAME RATE OVER THE SESSION",
        Some(fps_sub),
        fps_card,
        p,
    ));

    // Machine over the session: one small graph per reading the report kept.
    let systems: &[SystemSample] = &report.system_samples;
    if !systems.is_empty() {
        let span = report
            .seconds
            .max(systems.last().map(|sample| sample.at).unwrap_or(0.0))
            .max(1.0);
        let mut cards: Vec<Div> = Vec::new();
        let cpu_points: Vec<(f64, f64)> = systems.iter().map(|s| (s.at, s.cpu)).collect();
        if let Some(card) = metric_card("CPU", ex.chart1, cpu_points, span, fmt_percent, p) {
            cards.push(card);
        }
        let ram_points: Vec<(f64, f64)> = systems.iter().map(|s| (s.at, s.ram)).collect();
        if let Some(card) = metric_card("MEMORY", ex.chart2, ram_points, span, fmt_percent, p) {
            cards.push(card);
        }
        let vram_points: Vec<(f64, f64)> = systems.iter().map(|s| (s.at, s.vram)).collect();
        if let Some(card) = metric_card("GPU MEMORY", ex.chart4, vram_points, span, fmt_gb, p) {
            cards.push(card);
        }
        if !cards.is_empty() {
            let shown = cards.len();
            let mut row = div().flex().w_full().items_start();
            for card in cards {
                row = row.child(card);
            }
            for _ in shown..3 {
                row = row.child(div().flex_1().min_w(px(0.0)).mr(px(10.0)).mb(px(10.0)));
            }
            let card = widgets::panel_card(p, 10.0)
                .flex()
                .flex_col()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .child(row);
            content = content.child(section(
                "MACHINE OVER THE SESSION",
                Some(
                    "Every five seconds while the port ran, each with its peak and average."
                        .to_owned(),
                ),
                card,
                p,
            ));
        }
    }

    let bands: Vec<&SessionBand> = report
        .bands
        .iter()
        .filter(|band| band.seconds > 0.0)
        .collect();
    if !bands.is_empty() {
        content = content.child(band_section(&bands, p));
    }

    if !report.build_notes.is_empty() {
        let mut notes = div().flex().flex_col().w_full();
        for note in &report.build_notes {
            notes = notes.child(
                widgets::meta_text(format!("·  {note}"), p)
                    .mt(px(2.0))
                    .mb(px(2.0))
                    .w_full(),
            );
        }
        let card = widgets::panel_card(p, 10.0)
            .flex()
            .flex_col()
            .w_full()
            .px(px(14.0))
            .py(px(10.0))
            .child(notes);
        content = content.child(section("WHAT THE RUN REPORTED", None, card, p));
    }

    if !report.shots.is_empty() {
        let mut flow = div().flex().flex_wrap().w_full().mt(px(4.0));
        for (index, _name) in report.shots.iter().enumerate() {
            let caption = report
                .shot_seconds
                .get(index)
                .map(|seconds| format!("{} into the session", sessions::clock_text(*seconds)))
                .unwrap_or_else(|| format!("Screenshot {}", index + 1));
            flow = flow.child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(230.0))
                    .mr(px(8.0))
                    .mb(px(8.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.panel))
                    .p(px(4.0))
                    .child(
                        div()
                            .w_full()
                            .h(px(126.0))
                            .rounded(px(4.0))
                            .bg(rgb(p.panel2))
                            .border_1()
                            .border_color(rgb(p.line))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(caps("SCREENSHOT", 11.0, p)),
                    )
                    .child(
                        widgets::meta_text(caption, p)
                            .mt(px(5.0))
                            .ml(px(2.0))
                            .text_size(px(11.0)),
                    ),
            );
        }
        let card = widgets::panel_card(p, 10.0)
            .flex()
            .flex_col()
            .w_full()
            .px(px(14.0))
            .py(px(10.0))
            .child(flow);
        let count = report.shots.len();
        let sub = format!("{count} kept · marked on the frame-rate graph");
        content = content.child(section("SCREENSHOTS", Some(sub), card, p));
    }

    page_root(p, "session-detail-scroll", content)
}

// ------------------------------------------------------------------------------------ chart painting

struct ChartSpec {
    points: Vec<(f64, f64)>,
    span: f64,
    max: f64,
    height: f32,
    stroke: u32,
    grid: u32,
    reference: Option<(f64, u32, f32)>,
    average: Option<(f64, u32, f32)>,
    low: Option<(f64, u32, f32)>,
    marks: Vec<f64>,
}

fn chart_element(spec: ChartSpec) -> AnyElement {
    let ChartSpec {
        points,
        span,
        max,
        height,
        stroke,
        grid,
        reference,
        average,
        low,
        marks,
    } = spec;
    let span = if span.is_finite() && span > 0.0 {
        span
    } else {
        1.0
    };
    let max = if max.is_finite() && max > 0.0 {
        max
    } else {
        1.0
    };

    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if width <= 1.0 || height <= 1.0 {
                return;
            }
            let origin = bounds.origin;
            let at = |x: f32, y: f32| origin + point(px(x), px(y));
            let grid_color = rgb(grid);

            let mut grid_builder = PathBuilder::stroke(px(1.0));
            grid_builder.move_to(at(0.0, height - 0.5));
            grid_builder.line_to(at(width, height - 0.5));
            if points.len() >= 2 {
                grid_builder.move_to(at(0.0, 0.5));
                grid_builder.line_to(at(width, 0.5));
            } else {
                for index in 1..=3 {
                    let y = (height * index as f32 / 4.0).floor() + 0.5;
                    grid_builder.move_to(at(0.0, y));
                    grid_builder.line_to(at(width, y));
                }
            }
            if let Ok(path) = grid_builder.build() {
                window.paint_path(path, grid_color);
            }

            let mapped: Vec<(f32, f32)> = points
                .iter()
                .filter(|&&(at_value, value)| at_value.is_finite() && value.is_finite())
                .map(|&(at_value, value)| {
                    let x = (at_value / span).clamp(0.0, 1.0) as f32 * width;
                    let y = height - 1.0 - (value / max).clamp(0.0, 1.0) as f32 * (height - 2.0);
                    (x, y)
                })
                .collect();
            if mapped.len() < 2 {
                return;
            }

            let mut fill_builder = PathBuilder::fill();
            fill_builder.move_to(at(mapped[0].0, height));
            for &(x, y) in &mapped {
                fill_builder.line_to(at(x, y));
            }
            fill_builder.line_to(at(mapped[mapped.len() - 1].0, height));
            fill_builder.close();
            if let Ok(path) = fill_builder.build() {
                window.paint_path(path, rgb(stroke).alpha(34.0 / 255.0));
            }

            if !marks.is_empty() {
                let mut mark_builder = PathBuilder::stroke(px(1.0));
                for mark in &marks {
                    if !mark.is_finite() {
                        continue;
                    }
                    let x = (mark / span).clamp(0.0, 1.0) as f32 * width;
                    mark_builder.move_to(at(x, height - 1.0));
                    mark_builder.line_to(at(x, height - 7.0));
                }
                if let Ok(path) = mark_builder.build() {
                    window.paint_path(path, grid_color);
                }
            }

            {
                let mut draw_level =
                    |value: f64, color: u32, alpha: f32, thickness: f32, dash: &[f32]| {
                        if !value.is_finite() || value <= 0.0 {
                            return;
                        }
                        let y =
                            height - 1.0 - (value / max).clamp(0.0, 1.0) as f32 * (height - 2.0);
                        let mut builder = PathBuilder::stroke(px(thickness));
                        if dash.len() >= 2 {
                            builder = builder.dash_array(&[px(dash[0]), px(dash[1])]);
                        }
                        builder.move_to(at(0.0, y));
                        builder.line_to(at(width, y));
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, rgb(color).alpha(alpha));
                        }
                    };
                let apart = max * 0.005;
                let reference_value = reference.map(|(value, _, _)| value).unwrap_or(0.0);
                if let Some((value, color, alpha)) = reference {
                    draw_level(value, color, alpha, 1.2, &[5.0, 3.0]);
                }
                if let Some((value, color, alpha)) = average
                    && (value - reference_value).abs() > apart
                {
                    draw_level(value, color, alpha, 1.0, &[2.0, 4.0]);
                }
                let average_value = average.map(|(value, _, _)| value).unwrap_or(0.0);
                if let Some((value, color, alpha)) = low
                    && (value - reference_value).abs() > apart
                    && (value - average_value).abs() > apart
                {
                    draw_level(value, color, alpha, 1.0, &[6.0, 4.0]);
                }
            }

            let mut line_builder = PathBuilder::stroke(px(1.6));
            line_builder.move_to(at(mapped[0].0, mapped[0].1));
            for &(x, y) in &mapped[1..] {
                line_builder.line_to(at(x, y));
            }
            if let Ok(path) = line_builder.build() {
                window.paint_path(path, rgb(stroke));
            }
        },
    )
    .w_full()
    .h(px(height))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::palette::palette;

    #[test]
    fn peak_text_drops_a_trailing_zero_decimal() {
        assert_eq!(peak_text(60.0), "60");
        assert_eq!(peak_text(60.5), "60.5");
        assert_eq!(peak_text(1002.0), "1002");
        assert_eq!(peak_text(f64::NAN), "—");
    }

    #[test]
    fn band_colors_follow_the_reference_thresholds() {
        let p = palette("dark", true);
        assert_eq!(band_color("<15", p), p.danger);
        assert_eq!(band_color("15-20", p), p.warn);
        assert_eq!(band_color("20-25", p), p.accent);
        assert_eq!(band_color("25-30", p), p.accent);
        assert_eq!(band_color("30-40", p), p.success);
        assert_eq!(band_color("40-60", p), p.success);
        assert_eq!(band_color("60+", p), p.success);
    }
}
