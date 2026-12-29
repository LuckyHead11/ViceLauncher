use super::super::pad::PadFocusExt;
use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, PathBuilder, Role, SharedString, canvas, div, point, px,
    rgb,
};

use super::super::app::LauncherApp;
use super::super::dropdown;
use super::super::palette::Palette;
use super::super::palette_extra::extra;
use super::super::state::Tab;
use super::super::widgets::{self, Glow};
use vl_services::sessions::{
    self, BandTone, PlayBucket, SessionBand, SessionReport, Steadiness, SystemSample,
};

fn mono(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    let text: SharedString = text.into();
    div()
        .font_family(super::super::fonts::mono())
        .text_size(px(super::super::widgets::type_size(size)))
        .text_color(rgb(color))
        .child(text)
}

fn build_text(report: &SessionReport) -> String {
    vl_services::updater::short(&report.build)
}

fn page_root(p: &Palette, scroll_id: &'static str, content: impl IntoElement) -> AnyElement {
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
    let run = |key: &String| app.sessions.reports.iter().find(|row| row.key == *key);
    if let [first, second] = app.sessions_compare.as_slice()
        && let (Some(first), Some(second)) = (run(first), run(second))
    {
        return render_compare(first, second, p, cx);
    }
    render_home(app, p, cx)
}

// ------------------------------------------------------------------------------------ statistics home

fn big(text: impl Into<SharedString>, p: &Palette) -> Div {
    mono(text, 32.0, p.text)
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
}

pub(in crate::ui) fn fps_text(value: f64) -> String {
    if value > 0.0 {
        format!("{value:.0} fps")
    } else {
        "\u{2014}".to_owned()
    }
}

/// Lays invisible columns over a chart; pointing at one says what it stands for.
fn hoverable(id: &str, chart: AnyElement, columns: Vec<String>, p: &Palette) -> Div {
    let mut row = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex();
    for (index, text) in columns.into_iter().enumerate() {
        row = row.child(
            div()
                .id(SharedString::from(format!("{id}-{index}")))
                .flex_1()
                .h_full()
                .hover(|style| style.bg(widgets::with_alpha(p.text, 0x18)))
                .tooltip(super::ports::tip(text, p)),
        );
    }
    div().relative().w_full().child(chart).child(row)
}

/// Play time, one bar per day or week.
pub(in crate::ui) fn play_bars(buckets: &[PlayBucket], height: f32, p: &Palette) -> Div {
    let most = buckets
        .iter()
        .map(|bucket| bucket.seconds)
        .fold(0.0, f64::max);
    let mut bars = div().flex().items_end().gap(px(4.0)).h(px(height));
    for (index, bucket) in buckets.iter().enumerate() {
        let share = if most > 0.0 {
            (bucket.seconds / most) as f32
        } else {
            0.0
        };
        let played = bucket.runs > 0;
        let text = if played {
            format!(
                "{}: {} in {} {}",
                bucket.label,
                sessions::duration_text(bucket.seconds),
                bucket.runs,
                if bucket.runs == 1 {
                    "session"
                } else {
                    "sessions"
                }
            )
        } else {
            format!("{}: nothing played", bucket.label)
        };
        bars = bars.child(
            div()
                .id(SharedString::from(format!("play-bar-{index}")))
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .justify_end()
                .rounded(px(4.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .tooltip(super::ports::tip(text, p))
                .child(
                    div()
                        .w_full()
                        .h(px(if played {
                            (share * height).max(6.0)
                        } else {
                            2.0
                        }))
                        .rounded(px(if played { 4.0 } else { 1.0 }))
                        .bg(rgb(if played {
                            widgets::chart_ink(p)
                        } else {
                            p.line
                        })),
                ),
        );
    }
    let label = |bucket: Option<&PlayBucket>| {
        widgets::meta_text(
            bucket
                .map(|bucket| bucket.label.clone())
                .unwrap_or_default(),
            p,
        )
    };
    div().w_full().child(bars).child(
        div()
            .mt(px(4.0))
            .flex()
            .justify_between()
            .child(label(buckets.first()))
            .child(label(buckets.last())),
    )
}

/// How long was played, with the change from the time before and a bar chart.
fn play_time(app: &LauncherApp, reports: &[SessionReport], p: &Palette) -> Div {
    let now = vl_services::store::now_unix();
    let (days, step, period) = match app.sessions_filter_range {
        1 => (7, 1, "IN THE LAST 7 DAYS"),
        2 => (30, 1, "IN THE LAST 30 DAYS"),
        3 => (91, 7, "IN THE LAST 13 WEEKS"),
        _ => (182, 7, "IN TOTAL"),
    };
    let total: f64 = reports.iter().map(|report| report.seconds.max(0.0)).sum();
    let same_port = |report: &&SessionReport| match app.sessions_filter_port.as_deref() {
        Some(port) => {
            report.port_id.eq_ignore_ascii_case(port) || report.port_name.eq_ignore_ascii_case(port)
        }
        None => true,
    };
    let today = sessions::local_day(now as f64);
    let before: f64 = app
        .sessions
        .reports
        .iter()
        .filter(same_port)
        .filter(|report| {
            report.started > 0.0
                && (days..days * 2).contains(&(today - sessions::local_day(report.started)))
        })
        .map(|report| report.seconds.max(0.0))
        .sum();
    let change = if app.sessions_filter_range == 0 || before <= 0.0 {
        String::new()
    } else if total >= before {
        format!(
            "{} more than the time before",
            sessions::duration_text(total - before)
        )
    } else {
        format!(
            "{} less than the time before",
            sessions::duration_text(before - total)
        )
    };
    let streak = sessions::streak_days(&app.sessions.reports, now);
    let fact = |value: String, label: &'static str| {
        div()
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(value),
            )
            .child(widgets::meta_text(label, p))
    };
    widgets::panel_card(p, 16.0)
        .w_full()
        .p(px(24.0))
        .flex()
        .gap(px(24.0))
        .child(
            div()
                .flex_none()
                .w(px(250.0))
                .flex()
                .flex_col()
                .child(widgets::eyebrow(format!("PLAYED {period}"), p))
                .child(big(sessions::duration_text(total), p).mt(px(4.0)))
                .when(!change.is_empty(), |this| {
                    this.child(widgets::meta_text(change, p))
                })
                .child(div().flex_1().min_h(px(12.0)))
                .child(
                    div()
                        .flex()
                        .gap(px(24.0))
                        .child(fact(
                            reports.len().to_string(),
                            if reports.len() == 1 {
                                "session"
                            } else {
                                "sessions"
                            },
                        ))
                        .child(fact(
                            streak.to_string(),
                            if streak == 1 {
                                "day in a row"
                            } else {
                                "days in a row"
                            },
                        )),
                ),
        )
        .child(div().flex_1().min_w(px(0.0)).child(play_bars(
            &sessions::play_buckets(reports, now, days, step),
            120.0,
            p,
        )))
}

/// One of the best runs; a click opens it.
fn record_tile(
    id: &'static str,
    heading: &'static str,
    value: String,
    report: &SessionReport,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let key = report.key.clone();
    widgets::panel_card(p, 16.0)
        .id(id)
        .role(Role::Button)
        .aria_label(SharedString::from(format!(
            "{heading}: {value} on {}",
            report.port_name
        )))
        .cursor_pointer()
        .flex_1()
        .min_w(px(180.0))
        .p(px(16.0))
        .hover(|style| style.border_color(rgb(p.muted)))
        .active(|style| style.opacity(0.85))
        .child(widgets::eyebrow(heading, p))
        .child(
            mono(value, 24.0, p.text)
                .mt(px(4.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            widgets::meta_text(
                format!("{}  \u{00b7}  {}", report.port_name, report.started_short),
                p,
            )
            .truncate(),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.open_session(&key, cx)))
        .pad_focus_ring(16.0)
}

fn records(reports: &[SessionReport], p: &Palette, cx: &mut Context<LauncherApp>) -> Option<Div> {
    // A two-minute test should not hold a record.
    let best = |value: fn(&SessionReport) -> f64| {
        reports
            .iter()
            .filter(|report| report.seconds >= 180.0 && value(report) > 0.0)
            .max_by(|a, b| value(a).total_cmp(&value(b)))
    };
    let evenness = |report: &SessionReport| {
        if report.avg_fps > 0.0 {
            report.low1_fps / report.avg_fps
        } else {
            0.0
        }
    };
    let longest = best(|report| report.seconds)?;
    let mut row = div().flex().flex_wrap().gap(px(12.0)).child(record_tile(
        "record-longest",
        "LONGEST SESSION",
        sessions::duration_text(longest.seconds),
        longest,
        p,
        cx,
    ));
    if let Some(report) = best(|report| report.avg_fps) {
        row = row.child(record_tile(
            "record-fastest",
            "BEST AVERAGE",
            fps_text(report.avg_fps),
            report,
            p,
            cx,
        ));
    }
    if let Some(report) = best(evenness) {
        row = row.child(record_tile(
            "record-smoothest",
            "SMOOTHEST",
            fps_text(report.low1_fps),
            report,
            p,
            cx,
        ));
    }
    Some(row)
}

/// Time per port as bars; a click narrows the page to that port.
fn port_bars(
    app: &LauncherApp,
    groups: &[sessions::PortGroup],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let most = groups
        .iter()
        .map(|group| group.played_seconds)
        .fold(1.0, f64::max);
    let mut card = widgets::panel_card(p, 16.0)
        .flex_1()
        .min_w(px(340.0))
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(widgets::eyebrow("TIME ON EACH PORT", p));
    for group in groups.iter().take(6) {
        let id = group.port_id.clone();
        let on = app.sessions_filter_port.is_some();
        card = card.child(
            div()
                .id(SharedString::from(format!("sessions-port-{id}")))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Show only {}", group.name)))
                .cursor_pointer()
                // The bars start under the heading; only the hover reaches further out.
                .p(px(8.0))
                .mx(px(-8.0))
                .rounded(px(6.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .text_size(px(13.0))
                        .text_color(rgb(p.text))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(group.name.clone()),
                        )
                        .child(sessions::duration_text(group.played_seconds))
                        .child(
                            div()
                                .w(px(64.0))
                                .text_align(gpui::TextAlign::Right)
                                .text_color(rgb(p.muted))
                                .child(fps_text(group.avg_fps)),
                        ),
                )
                .child(widgets::glide_width(
                    format!("sessions-bar-{id}"),
                    (group.played_seconds / most).clamp(0.01, 1.0) as f32,
                    true,
                    div()
                        .mt(px(4.0))
                        .h(px(8.0))
                        .rounded(px(4.0))
                        .bg(rgb(widgets::chart_ink(p))),
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sessions_filter_port = (!on).then(|| id.clone());
                    cx.notify();
                }))
                .pad_focus_ring(6.0),
        );
    }
    card
}

/// The ports in the order they run best on this PC, with both frame rates as bars.
fn ranking(groups: &[sessions::PortGroup], p: &Palette) -> Option<Div> {
    let mut ranked: Vec<(&sessions::PortGroup, u32)> = groups
        .iter()
        .filter_map(|group| Some((group, group.score?)))
        .collect();
    if ranked.len() < 2 {
        return None;
    }
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.0.avg_fps.total_cmp(&a.0.avg_fps))
    });
    let most = ranked
        .iter()
        .map(|(group, _)| group.avg_fps.max(group.low1_fps))
        .fold(1.0, f64::max);
    let ink = widgets::chart_ink(p);
    let low_ink = super::super::palette_extra::extra(p.id).chart3;
    let key = |color: u32, name: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(div().size(px(8.0)).rounded(px(2.0)).bg(rgb(color)))
            .child(widgets::meta_text(name, p))
    };
    let mut card = widgets::panel_card(p, 16.0)
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(12.0))
                .child(widgets::eyebrow("WHAT RUNS BEST ON YOUR PC", p).flex_1())
                .child(key(ink, "Average"))
                .child(key(low_ink, "Slowest 1%")),
        );
    for (place, (group, score)) in ranked.into_iter().enumerate() {
        let bar = |name: &str, value: f64, color: u32| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(0.0)).child(widgets::glide_width(
                    format!("sessions-rank-{name}-{}", group.port_id),
                    (value / most).clamp(0.01, 1.0) as f32,
                    true,
                    div().h(px(8.0)).rounded(px(4.0)).bg(rgb(color)),
                )))
                .child(
                    div()
                        .flex_none()
                        .w(px(64.0))
                        .text_size(px(11.0))
                        .text_align(gpui::TextAlign::Right)
                        .text_color(rgb(p.muted))
                        .child(fps_text(value)),
                )
        };
        let stutter = group
            .stutter
            .map(|share| format!("{:.1}% of the time with stutters", share * 100.0));
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(20.0))
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.muted))
                        .child((place + 1).to_string()),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(210.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(group.name.clone()),
                        )
                        .children(stutter.map(|text| widgets::meta_text(text, p).truncate())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(bar("avg", group.avg_fps, ink))
                        .child(bar("low", group.low1_fps, low_ink)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(56.0))
                        .text_align(gpui::TextAlign::Right)
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(score.to_string()),
                        )
                        .child(widgets::meta_text("score", p)),
                ),
        );
    }
    Some(card.child(widgets::meta_text(
        "Only your own sessions count. Half of the score is the average frame rate, the rest is the slowest 1% and how rarely it stutters. 100 is a steady 60 fps.",
        p,
    )))
}

/// Average FPS run by run for the port played most, so a change for better or worse shows.
fn fps_trend(
    reports: &[SessionReport],
    groups: &[sessions::PortGroup],
    p: &Palette,
) -> Option<Div> {
    let group = groups.first()?;
    let body = trend_body(reports, &group.port_id, 150.0, p)?;
    Some(
        widgets::panel_card(p, 16.0)
            .flex_1()
            .min_w(px(340.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(widgets::eyebrow("AVERAGE FPS, RUN BY RUN", p))
            .child(
                div()
                    .truncate()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(group.name.clone()),
            )
            .child(body),
    )
}

/// The runs of one port as a line; `None` with fewer than two measured ones.
pub(in crate::ui) fn trend_body(
    reports: &[SessionReport],
    port_id: &str,
    height: f32,
    p: &Palette,
) -> Option<Div> {
    let mut runs: Vec<&SessionReport> = reports
        .iter()
        .filter(|report| report.port_id.eq_ignore_ascii_case(port_id) && report.avg_fps > 0.0)
        .collect();
    if runs.len() < 2 {
        return None;
    }
    runs.sort_by(|a, b| a.started.total_cmp(&b.started));
    let peak = runs
        .iter()
        .map(|run| run.avg_fps.max(run.generated_fps))
        .fold(0.0, f64::max);
    let last = runs.len() - 1;
    // Half a column in, so every point sits in the middle of the column that names it.
    let points = |value: fn(&SessionReport) -> f64| -> Vec<(f64, f64)> {
        runs.iter()
            .enumerate()
            .map(|(index, run)| (index as f64 + 0.5, value(run)))
            .collect()
    };
    let (span, max) = (runs.len() as f64, (peak * 1.15).max(10.0));
    let chart = chart_element(ChartSpec {
        points: points(|run| run.avg_fps),
        span,
        max,
        height,
        stroke: widgets::chart_ink(p),
        grid: p.line,
        reference: None,
        average: None,
        low: None,
        marks: Vec::new(),
    });
    let made = runs.iter().any(|run| run.generated_fps >= 0.5);
    let chart = if made {
        with_dashed(chart, points(|run| run.generated_fps), span, max, p.warn)
    } else {
        chart
    };
    let names = runs
        .iter()
        .map(|run| {
            let own = format!("{}: {:.0} fps on average", run.started_short, run.avg_fps);
            if run.generated_fps >= 0.5 {
                format!("{own} and {:.0} generated frames", run.generated_fps)
            } else {
                own
            }
        })
        .collect();
    Some(
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(if made {
                frame_legend(runs[last].avg_fps, runs[last].generated_fps, p)
            } else {
                widgets::meta_text(format!("latest {}", fps_text(runs[last].avg_fps)), p)
            })
            .child(hoverable("fps-trend", chart, names, p))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(widgets::meta_text(runs[0].started_short.clone(), p))
                    .child(widgets::meta_text(runs[last].started_short.clone(), p)),
            ),
    )
}

/// The word and its colour for how even a run was.
pub(in crate::ui) fn steadiness_tag(report: &SessionReport, p: &Palette) -> Option<Div> {
    let steady = sessions::steadiness(report)?;
    let color = match steady {
        Steadiness::Smooth => p.success,
        Steadiness::Dips => p.warn,
        Steadiness::Stutters => p.danger,
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(div().size(px(8.0)).rounded_full().bg(rgb(color)))
            .child(steady.label()),
    )
}

fn frame_points(report: &SessionReport) -> Vec<(f64, f64)> {
    report
        .samples
        .iter()
        .filter(|sample| sample.at.is_finite() && sample.fps.is_finite())
        .map(|sample| (sample.at, sample.fps))
        .collect()
}

/// The generated frames over time, or nothing for a session without any.
fn generated_points(report: &SessionReport) -> Vec<(f64, f64)> {
    if report.samples.iter().all(|sample| sample.generated < 0.5) {
        return Vec::new();
    }
    report
        .samples
        .iter()
        .filter(|sample| sample.at.is_finite() && sample.generated.is_finite())
        .map(|sample| (sample.at, sample.generated))
        .collect()
}

fn session_row(
    app: &LauncherApp,
    report: &SessionReport,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let key = report.key.clone();
    let points = frame_points(report);
    let generated = generated_points(report);
    let peak = points
        .iter()
        .chain(&generated)
        .map(|&(_, fps)| fps)
        .fold(0.0, f64::max);
    let line = div().flex_none().w(px(110.0)).h(px(36.0));
    let line = if points.len() >= 2 {
        let end = points.last().map_or(0.0, |&(at, _)| at);
        let span = report.seconds.max(end).max(1.0);
        let max = (peak * 1.08).max(10.0);
        let chart = chart_element(ChartSpec {
            points,
            span,
            max,
            height: 36.0,
            stroke: widgets::chart_ink(p),
            grid: p.panel,
            reference: None,
            average: None,
            low: None,
            marks: Vec::new(),
        });
        line.child(with_dashed(chart, generated, span, max, p.warn))
    } else {
        line.flex()
            .items_center()
            .child(widgets::meta_text("No FPS data", p))
    };
    let number = |value: String, label: &'static str| {
        div()
            .flex_none()
            .w(px(84.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(value),
            )
            .child(widgets::meta_text(label, p))
    };
    let picked = app.sessions_compare.contains(&report.key);
    let pick = report.key.clone();
    let shots = match report.shots.len() {
        0 => String::new(),
        1 => "  \u{00b7}  1 screenshot".to_owned(),
        count => format!("  \u{00b7}  {count} screenshots"),
    };
    div()
        .id(SharedString::from(format!("session-{}", report.key)))
        .role(Role::Button)
        .aria_label(SharedString::from(format!(
            "{}, {}, {}. Open the report.",
            report.port_name,
            report.started_text,
            fps_text(report.avg_fps)
        )))
        .cursor_pointer()
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .gap(px(16.0))
        .rounded(px(10.0))
        .when(picked, |row| row.bg(widgets::with_alpha(p.accent, 0x22)))
        .hover(|style| style.bg(rgb(p.panel2)))
        .child(line)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(report.port_name.clone()),
                )
                .child(
                    widgets::meta_text(
                        format!(
                            "{}  \u{00b7}  build {}{shots}",
                            report.started_text,
                            build_text(report)
                        ),
                        p,
                    )
                    .truncate(),
                ),
        )
        .child(
            div()
                .flex_none()
                .w(px(80.0))
                .children(steadiness_tag(report, p)),
        )
        .child(number(fps_text(report.avg_fps), "average"))
        .child(number(fps_text(report.low1_fps), "slowest 1%"))
        .child(number(report.duration_text.clone(), "played"))
        .child(
            widgets::ghost_button_sized(
                SharedString::from(format!("session-pick-{}", report.key)),
                if picked { "Picked" } else { "Compare" },
                p,
                13.0,
                12.0,
                4.0,
            )
            .flex_none()
            .min_w(px(84.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.pick_session(&pick, cx);
            }))
            .pad_focus(),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.open_session(&key, cx)))
        .pad_focus_ring(10.0)
}

fn port_filter(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let ports = app.session_ports();
    let is = |id: &str| {
        app.sessions_filter_port
            .as_deref()
            .is_some_and(|chosen| chosen.eq_ignore_ascii_case(id))
    };
    let label = ports
        .iter()
        .find(|(id, _)| is(id))
        .map_or("All ports".to_owned(), |(_, name)| name.clone());
    let options = std::iter::once(("All ports".to_owned(), app.sessions_filter_port.is_none()))
        .chain(ports.iter().map(|(id, name)| (name.clone(), is(id))))
        .collect();
    let ids: Vec<String> = ports.into_iter().map(|(id, _)| id).collect();
    dropdown::choice(
        app,
        "sessions-filter-port",
        190.0,
        label,
        "Filter by port",
        options,
        p,
        cx,
        move |this, index, _| {
            this.sessions_filter_port = index
                .checked_sub(1)
                .and_then(|index| ids.get(index).cloned());
        },
    )
}

fn sort_menu(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    const SORTS: [&str; 5] = [
        "Newest first",
        "Oldest first",
        "Best average",
        "Longest first",
        "Smoothest first",
    ];
    let chosen = usize::from(app.sessions_sort).min(SORTS.len() - 1);
    dropdown::choice(
        app,
        "sessions-sort",
        150.0,
        SORTS[chosen],
        "Sort sessions",
        SORTS
            .iter()
            .enumerate()
            .map(|(index, label)| ((*label).to_owned(), index == chosen))
            .collect(),
        p,
        cx,
        |this, index, _| this.sessions_sort = index as u8,
    )
}

/// Reports are only kept for each port's last 20 runs, which the page says once.
fn render_home(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let reports = app.visible_sessions();
    let range = app.sessions_filter_range;
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Statistics"),
                )
                .child(widgets::meta_text(
                    "Counts the last 20 sessions of each port.",
                    p,
                )),
        )
        .child(super::segments(
            "sessions-range",
            &[
                ("7 days", range == 1),
                ("30 days", range == 2),
                ("13 weeks", range == 3),
                ("All", range == 0),
            ],
            p,
            cx,
            |this, index, _| this.sessions_filter_range = [1, 2, 3, 0][index.min(3)],
        ))
        .child(port_filter(app, p, cx));
    let mut content = div()
        .flex()
        .flex_col()
        .w_full()
        .p(px(24.0))
        .gap(px(12.0))
        .child(header);

    if app.sessions.reports.is_empty() {
        content = content.child(
            widgets::empty_state(
                "icons/chart.svg",
                "Play a port and your first session shows up here.",
                "",
                p,
            )
            .child(
                div().mt(px(16.0)).child(
                    widgets::secondary_button("sessions-open-ports", "Open Ports", p)
                        .on_click(cx.listener(|this, _, _, cx| this.select_app_tab(Tab::Ports, cx)))
                        .pad_focus(),
                ),
            ),
        );
        return page_root(p, "sessions-home-scroll", content);
    }
    if reports.is_empty() {
        content = content.child(
            widgets::empty_state("icons/chart.svg", "Nothing played in this time.", "", p).child(
                div().mt(px(16.0)).child(
                    widgets::secondary_button("sessions-clear-filters", "Show everything", p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sessions_filter_port = None;
                            this.sessions_filter_range = 0;
                            cx.notify();
                        }))
                        .pad_focus(),
                ),
            ),
        );
        return page_root(p, "sessions-home-scroll", content);
    }

    let mut groups = sessions::port_groups(&reports);
    groups.sort_by(|a, b| b.played_seconds.total_cmp(&a.played_seconds));
    content = content
        .child(widgets::rise(
            play_time(app, &reports, p),
            format!("statistics-in-time-{range}"),
            0,
        ))
        .children(
            records(&reports, p, cx)
                .map(|tiles| widgets::rise(tiles, format!("statistics-in-records-{range}"), 2)),
        )
        .children(
            ranking(&groups, p)
                .map(|card| widgets::rise(card, format!("statistics-in-ranking-{range}"), 3)),
        )
        .child(widgets::rise(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.0))
                .child(port_bars(app, &groups, p, cx))
                .children(fps_trend(&reports, &groups, p)),
            format!("statistics-in-ports-{range}"),
            4,
        ))
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Sessions"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .when(app.sessions_compare.len() == 1, |row| {
                            row.child(widgets::meta_text("Pick a second one to compare", p))
                        })
                        .child(sort_menu(app, p, cx)),
                ),
        );
    let mut list = widgets::panel_card(p, 16.0).p(px(4.0)).flex().flex_col();
    for (at, report) in reports.iter().enumerate() {
        list = list.child(widgets::rise(
            session_row(app, report, p, cx),
            format!("session-in-{range}-{}", report.key),
            at + 5,
        ));
    }
    let list = widgets::rise(list, format!("statistics-in-list-{range}"), 5);
    page_root(p, "sessions-home-scroll", content.child(list))
}

// ------------------------------------------------------------------------------------ two sessions

/// Two runs over each other: the first as a filled line, the second dashed.
fn overlay(
    first: &SessionReport,
    second: &SessionReport,
    colors: (u32, u32),
    p: &Palette,
) -> AnyElement {
    let (one, two) = (frame_points(first), frame_points(second));
    let all = || one.iter().chain(&two);
    let span = all().map(|&(at, _)| at).fold(1.0, f64::max);
    let max = (all().map(|&(_, fps)| fps).fold(0.0, f64::max) * 1.08).max(10.0);
    let under = chart_element(ChartSpec {
        points: one.clone(),
        span,
        max,
        height: 220.0,
        stroke: colors.0,
        grid: p.line,
        reference: None,
        average: None,
        low: None,
        marks: Vec::new(),
    });
    with_dashed(under, two, span, max, colors.1)
}

/// The chart with a second, dashed line on the same scales.
fn with_dashed(
    chart: AnyElement,
    points: Vec<(f64, f64)>,
    span: f64,
    max: f64,
    color: u32,
) -> AnyElement {
    let over = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let at = |&(x, y): &(f64, f64)| {
                bounds.origin
                    + point(
                        px((x / span) as f32 * width),
                        px(height - 1.0 - (y / max) as f32 * (height - 2.0)),
                    )
            };
            if points.len() < 2 {
                return;
            }
            let mut line = PathBuilder::stroke(px(2.0)).dash_array(&[px(6.0), px(3.0)]);
            line.move_to(at(&points[0]));
            for next in &points[1..] {
                line.line_to(at(next));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .absolute()
    .top(px(0.0))
    .left(px(0.0))
    .size_full();
    div()
        .relative()
        .w_full()
        .child(chart)
        .child(over)
        .into_any_element()
}

/// Names the two lines of a chart that shows generated frames beside the game's own.
pub(in crate::ui) fn frame_legend(fps: f64, generated: f64, p: &Palette) -> Div {
    let mark = |color: u32, parts: usize| {
        let mut mark = div().flex_none().w(px(20.0)).flex().justify_between();
        for _ in 0..parts {
            mark = mark.child(
                div()
                    .w(px(if parts == 1 { 20.0 } else { 8.0 }))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(rgb(color)),
            );
        }
        mark
    };
    let entry = |mark: Div, text: String| {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(mark)
            .child(widgets::meta_text(text, p))
    };
    div()
        .flex()
        .flex_wrap()
        .gap(px(16.0))
        .child(entry(
            mark(widgets::chart_ink(p), 1),
            format!("FPS {fps:.0}"),
        ))
        .child(entry(
            mark(p.warn, 2),
            format!("Generated frames {generated:.0}"),
        ))
}

fn render_compare(
    first: &SessionReport,
    second: &SessionReport,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let colors = (widgets::chart_ink(p), p.warn);
    let head = |report: &SessionReport, mark: Div| {
        div()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div().flex().items_center().gap(px(8.0)).child(mark).child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(report.port_name.clone()),
                ),
            )
            .child(
                widgets::meta_text(
                    format!(
                        "{}  \u{00b7}  build {}",
                        report.started_text,
                        build_text(report)
                    ),
                    p,
                )
                .truncate(),
            )
    };
    let whole = div()
        .flex_none()
        .w(px(24.0))
        .h(px(4.0))
        .rounded(px(2.0))
        .bg(rgb(colors.0));
    let dash = || {
        div()
            .w(px(8.0))
            .h(px(4.0))
            .rounded(px(2.0))
            .bg(rgb(colors.1))
    };
    let dashed = div()
        .flex_none()
        .w(px(24.0))
        .flex()
        .justify_between()
        .child(dash())
        .child(dash());

    let line = |label: &'static str, left: String, right: String, better: Option<bool>| {
        let cell = |text: String, best: bool| {
            div()
                .flex_1()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .text_color(rgb(if best { p.text } else { p.muted }))
                .when(best, |this| this.font_weight(FontWeight::SEMIBOLD))
                .child(text)
                .when(best, |this| {
                    this.child(
                        gpui::svg()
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
            .child(widgets::meta_text(label, p).flex_none().w(px(130.0)))
            .child(cell(left, better == Some(true)))
            .child(cell(right, better == Some(false)))
    };
    let more = |a: f64, b: f64| (a > 0.0 && b > 0.0 && (a - b).abs() >= 0.5).then_some(a > b);
    let less = |a: f64, b: f64| more(b, a);
    let share = |value: f64| {
        if value > 0.0 {
            format!("{value:.0}%")
        } else {
            "\u{2014}".to_owned()
        }
    };
    let memory = |report: &SessionReport| {
        if report.peak_working_set > 0 {
            sessions::bytes_text(report.peak_working_set)
        } else {
            "\u{2014}".to_owned()
        }
    };
    let gb = |report: &SessionReport| report.peak_working_set as f64 / 1024f64.powi(3);
    let word =
        |report: &SessionReport| sessions::steadiness(report).map_or("\u{2014}", Steadiness::label);
    let table = widgets::panel_card(p, 16.0)
        .p(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .pb(px(12.0))
                .flex()
                .child(div().flex_none().w(px(130.0)))
                .child(head(first, whole))
                .child(head(second, dashed)),
        )
        .child(line(
            "Average",
            fps_text(first.avg_fps),
            fps_text(second.avg_fps),
            more(first.avg_fps, second.avg_fps),
        ))
        .when(
            first.generated_fps.max(second.generated_fps) >= 0.5,
            |table| {
                table.child(line(
                    "Generated frames",
                    fps_text(first.generated_fps),
                    fps_text(second.generated_fps),
                    None,
                ))
            },
        )
        .child(line(
            "Slowest 1%",
            fps_text(first.low1_fps),
            fps_text(second.low1_fps),
            more(first.low1_fps, second.low1_fps),
        ))
        .child(line(
            "Feel",
            word(first).to_owned(),
            word(second).to_owned(),
            None,
        ))
        .child(line(
            "Played",
            first.duration_text.clone(),
            second.duration_text.clone(),
            None,
        ))
        .child(line(
            "Most memory used",
            memory(first),
            memory(second),
            less(gb(first), gb(second)),
        ))
        .child(line(
            "Processor",
            share(first.avg_cpu_percent),
            share(second.avg_cpu_percent),
            less(first.avg_cpu_percent, second.avg_cpu_percent),
        ));
    let chart = widgets::panel_card(p, 16.0)
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(widgets::eyebrow("FPS OVER TIME", p))
        .child(
            if frame_points(first).len() >= 2 || frame_points(second).len() >= 2 {
                overlay(first, second, colors, p)
            } else {
                widgets::meta_text("Neither session has FPS data.", p).into_any_element()
            },
        );
    page_root(
        p,
        "sessions-compare-scroll",
        div()
            .w_full()
            .p(px(24.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div().flex().child(
                    widgets::secondary_icon_button(
                        "sessions-compare-back",
                        "icons/arrow-left.svg",
                        "All sessions",
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sessions_compare.clear();
                        super::super::pad::reset_focus();
                        cx.notify();
                    }))
                    .pad_focus(),
                ),
            )
            .child(
                div()
                    .text_size(px(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("Two sessions, side by side"),
            )
            .child(table)
            .child(chart),
    )
}

// ------------------------------------------------------------------------------------ one session's chart

fn peak_text(peak: f64) -> String {
    sessions::optional_decimal_text(peak)
}

pub(in crate::ui) fn chart_block(report: &SessionReport, height: f32, p: &Palette) -> Div {
    let points = frame_points(report);
    if points.len() < 2 {
        return div()
            .w_full()
            .h(px(height.min(128.0)))
            .flex()
            .items_center()
            .justify_center()
            .child(widgets::meta_text("No FPS data in this session", p));
    }
    let generated = generated_points(report);
    let peak = points.iter().map(|&(_, fps)| fps).fold(0.0, f64::max);
    let highest = generated.iter().map(|&(_, fps)| fps).fold(peak, f64::max);
    let end = points.last().map_or(0.0, |&(at, _)| at);
    let span = report.seconds.max(end).max(1.0);
    let max = (highest * 1.08).max(10.0);
    // Each column names the reading nearest to its middle.
    const COLUMNS: usize = 90;
    let names = (0..COLUMNS)
        .filter_map(|index| {
            let middle = (index as f64 + 0.5) / COLUMNS as f64 * span;
            report
                .samples
                .iter()
                .min_by(|a, b| (a.at - middle).abs().total_cmp(&(b.at - middle).abs()))
                .map(|sample| {
                    let time = sessions::clock_text(sample.at);
                    if generated.is_empty() {
                        format!("{time}: {:.0} fps", sample.fps)
                    } else {
                        format!(
                            "{time}: {:.0} fps and {:.0} generated frames",
                            sample.fps, sample.generated
                        )
                    }
                })
        })
        .collect();
    let chart = chart_element(ChartSpec {
        points,
        span,
        max,
        height,
        stroke: widgets::chart_ink(p),
        grid: p.line,
        reference: Some((report.median_fps, widgets::chart_ink(p), 0.95)),
        average: Some((report.avg_fps, p.text, 120.0 / 255.0)),
        low: Some((report.low1_fps, p.danger, 150.0 / 255.0)),
        marks: report.shot_seconds.clone(),
    });
    let legend =
        (!generated.is_empty()).then(|| frame_legend(report.avg_fps, report.generated_fps, p));
    let chart = with_dashed(chart, generated, span, max, p.warn);
    let marks = match report.shot_seconds.len() {
        0 => String::new(),
        1 => "1 screenshot, marked at the bottom".to_owned(),
        count => format!("{count} screenshots, marked at the bottom"),
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .children(legend)
        .child(
            div()
                .flex()
                .justify_between()
                .child(mono(format!("peak {} fps", peak_text(peak)), 11.0, p.muted))
                .child(mono(
                    format!(
                        "dashed: average {:.0}, middle {:.0}, slowest 1% {:.0} in red",
                        report.avg_fps, report.median_fps, report.low1_fps
                    ),
                    11.0,
                    p.muted,
                )),
        )
        .child(hoverable("session-fps", chart, names, p))
        .child(
            div()
                .flex()
                .justify_between()
                .child(mono("0:00", 11.0, p.muted))
                .child(mono(marks, 11.0, p.muted))
                .child(mono(sessions::clock_text(report.seconds), 11.0, p.muted)),
        )
}

// ------------------------------------------------------------------------------------ report detail

/// The run's main number, what it felt like, and everything else it measured.
fn report_top(report: &SessionReport, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let some = |shown: bool, text: String| if shown { text } else { "\u{2014}".to_owned() };
    let facts = [
        ("Middle", fps_text(report.median_fps)),
        ("Slowest 5%", fps_text(report.low5_fps)),
        ("Slowest 1%", fps_text(report.low1_fps)),
        ("Played", report.duration_text.clone()),
        (
            "Most memory",
            some(
                report.peak_working_set > 0,
                sessions::bytes_text(report.peak_working_set),
            ),
        ),
        (
            "PC memory full",
            some(
                report.peak_ram_percent > 0.0,
                format!("{:.0}%", report.peak_ram_percent),
            ),
        ),
        (
            "Video memory",
            some(
                report.peak_vram_gb > 0.0,
                format!("{:.1} GB", report.peak_vram_gb),
            ),
        ),
        (
            "Processor",
            some(
                report.avg_cpu_percent > 0.0,
                format!("{:.0}%", report.avg_cpu_percent),
            ),
        ),
    ];
    let mut grid = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_wrap()
        .gap(px(8.0));
    for (label, value) in facts {
        grid = grid.child(
            div()
                // Four to a line, so the second line matches the first.
                .flex_1()
                .flex_basis(gpui::relative(0.22))
                .min_w(px(110.0))
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(rgb(p.panel2))
                .child(mono(value, 16.0, p.text).font_weight(FontWeight::SEMIBOLD))
                .child(widgets::meta_text(label, p)),
        );
    }
    let share = report.clone();
    widgets::panel_card(p, 16.0)
        .w_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(report.port_name.clone()),
                        )
                        .child(widgets::meta_text(
                            format!(
                                "{}  \u{00b7}  build {}",
                                report.started_text,
                                build_text(report)
                            ),
                            p,
                        ))
                        .when(!report.machine.trim().is_empty(), |this| {
                            this.child(widgets::meta_text(report.machine.clone(), p))
                        }),
                )
                .child(
                    widgets::secondary_icon_button(
                        "session-share",
                        "icons/arrow-up-right.svg",
                        "Share to the Vice Board",
                        p,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.share_session_action(&share, cx);
                    }))
                    .pad_focus(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(24.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(170.0))
                        .child(widgets::eyebrow("AVERAGE", p))
                        .child(big(fps_text(report.avg_fps), p))
                        .children(steadiness_tag(report, p)),
                )
                .child(grid),
        )
}

fn compare_cell(label: &'static str, run: f64, base: f64, delta: f64, p: &Palette) -> Div {
    let color = if delta >= 0.0 { p.success } else { p.danger };
    div()
        .flex_1()
        .min_w(px(0.0))
        .mr(px(8.0))
        .child(
            mono(sessions::delta_text(delta), 19.0, color)
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis(),
        )
        .child(widgets::eyebrow(label, p).mt(px(4.0)))
        .child(widgets::meta_text(format!("run {run:.1} · port {base:.1}"), p).mt(px(4.0)))
}

fn compare_card(report: &SessionReport, compare: sessions::CompareBand, p: &Palette) -> Div {
    widgets::panel_card(p, 16.0)
        .flex()
        .flex_col()
        .w_full()
        .mt(px(8.0))
        .px(px(16.0))
        .py(px(12.0))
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
                .mt(px(4.0)),
        )
        .child(
            div()
                .flex()
                .items_start()
                .w_full()
                .mt(px(8.0))
                .child(compare_cell(
                    "AVERAGE",
                    report.avg_fps,
                    compare.avg_fps,
                    compare.avg_delta,
                    p,
                ))
                .child(compare_cell(
                    "SLOWEST 1%",
                    report.low1_fps,
                    compare.low1_fps,
                    compare.low1_delta,
                    p,
                ))
                .child(compare_cell(
                    "MIDDLE",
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
        .mt(px(24.0))
        .child(widgets::eyebrow(title, p).mb(px(4.0)));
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
            .mr(px(8.0))
            .mb(px(8.0))
            .rounded(px(10.0))
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .px(px(12.0))
            .pt(px(8.0))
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
            .child(div().mt(px(8.0)).w_full().child(chart_element(spec))),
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
            segment = segment.mr(px(4.0));
        }
        bar = bar.child(segment);
    }
    let mut legend = div().flex().flex_wrap().items_center().w_full().mt(px(8.0));
    for band in bands {
        let color = band_color(&band.label, p);
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .mr(px(24.0))
                .mt(px(4.0))
                .child(
                    div()
                        .size(px(7.0))
                        .rounded(px(3.5))
                        .bg(rgb(color))
                        .mr(px(8.0)),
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
    let card = widgets::panel_card(p, 16.0)
        .flex()
        .flex_col()
        .w_full()
        .px(px(16.0))
        .py(px(8.0))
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
        .pl(px(24.0))
        .pr(px(24.0))
        .pb(px(24.0));

    let back =
        widgets::secondary_icon_button("session-back", "icons/arrow-left.svg", "All sessions", p)
            .on_click(cx.listener(|this, _, _, cx| {
                this.sessions_detail = None;
                super::super::pad::reset_focus();
                cx.notify();
            }))
            .pad_focus();
    content = content.child(div().flex().mb(px(12.0)).child(back));

    content = content.child(report_top(report, p, cx));

    let mut caveats: Vec<String> = Vec::new();
    if report.whole_session {
        caveats.push(
            "This session ended before the minutes that are normally left out, so every reading counts."
                .to_owned(),
        );
    } else if report.skip_seconds > 0.0 {
        caveats.push(format!(
            "The first {} minutes are left out of every figure here: {:.1} minutes were measured.",
            sessions::optional_decimal_text((report.skip_seconds / 60.0).floor()),
            report.measured_seconds / 60.0
        ));
    }
    if !report.has_frames() {
        caveats.push(
            if vl_services::mac::ON_MAC {
                "Frame rates are not measured on a Mac and this build did not print its own, so only the time, memory and notes are here."
            } else {
                "The launcher could not read the frames and this build did not print frame times, so only the time, memory and notes are here. The frame counter in Settings, Runtime reads the frames of every port."
            }
            .to_owned(),
        );
    }
    if !caveats.is_empty() {
        let mut block = div().flex().flex_col().w_full().mt(px(8.0));
        for line in caveats {
            block = block.child(widgets::meta_text(line, p).mt(px(4.0)).w_full());
        }
        content = content.child(block);
    }

    // Frame rate over the session, with its chart or the empty-card wording.
    let fps_card = widgets::panel_card(p, 16.0)
        .flex()
        .flex_col()
        .w_full()
        .px(px(16.0))
        .pt(px(8.0))
        .pb(px(12.0))
        .child(chart_block(report, 220.0, p));
    let fps_sub = report.has_frames().then(|| {
        format!(
            "average {:.1} fps · the slowest 1% ran at {:.1} fps",
            report.avg_fps, report.low1_fps
        )
    });
    content = content.child(section("FRAME RATE OVER THE SESSION", fps_sub, fps_card, p));

    if let Some(compare) = sessions::compare_band(&app.sessions.reports, report) {
        content = content.child(compare_card(report, compare, p));
    }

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
                row = row.child(div().flex_1().min_w(px(0.0)).mr(px(8.0)).mb(px(8.0)));
            }
            let card = widgets::panel_card(p, 16.0)
                .flex()
                .flex_col()
                .w_full()
                .px(px(16.0))
                .py(px(8.0))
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
                    .mt(px(4.0))
                    .mb(px(4.0))
                    .w_full(),
            );
        }
        let card = widgets::panel_card(p, 16.0)
            .flex()
            .flex_col()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .child(notes);
        content = content.child(section("WHAT THE RUN REPORTED", None, card, p));
    }

    if !report.shots.is_empty() {
        let mut flow = div().flex().flex_wrap().w_full().mt(px(4.0));
        for (index, name) in report.shots.iter().enumerate() {
            let caption =
                super::super::share::shot_caption(report.shot_seconds.get(index).copied(), index);
            let file =
                vl_services::session_shots::path(&app.snapshot.local_root, &report.port_id, name);
            let picture = match file.clone() {
                Some(file) => gpui::img(file)
                    .w_full()
                    .h(px(126.0))
                    .rounded(px(6.0))
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element(),
                None => div()
                    .w_full()
                    .h(px(126.0))
                    .rounded(px(6.0))
                    .bg(rgb(p.panel2))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(widgets::meta_text("This picture is gone", p))
                    .into_any_element(),
            };
            flow = flow.child(
                div()
                    .id(SharedString::from(format!("session-shot-{index}")))
                    .role(Role::Button)
                    .aria_label(format!("Open {caption}"))
                    .when(file.is_some(), |this| {
                        this.cursor_pointer()
                            .hover(|style| style.border_color(rgb(p.muted)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Err(error)) = file.as_deref().map(vl_platform::open_path) {
                            this.show_info("Could not open the screenshot", error);
                            cx.notify();
                        }
                    }))
                    .flex()
                    .flex_col()
                    .w(px(230.0))
                    .mr(px(8.0))
                    .mb(px(8.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.panel))
                    .p(px(4.0))
                    .child(picture)
                    .child(
                        widgets::meta_text(caption, p)
                            .mt(px(4.0))
                            .ml(px(4.0))
                            .text_size(px(11.0)),
                    )
                    .pad_focus(),
            );
        }
        let card = widgets::panel_card(p, 16.0)
            .flex()
            .flex_col()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .child(flow);
        let count = report.shots.len();
        let sub = format!("{count} kept · marked on the frame-rate graph");
        content = content.child(section("SCREENSHOTS", Some(sub), card, p));
    }

    page_root(
        p,
        "session-detail-scroll",
        widgets::rise(content, format!("session-detail-in-{}", report.key), 0),
    )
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
