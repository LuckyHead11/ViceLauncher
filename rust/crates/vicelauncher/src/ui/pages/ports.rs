use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, Role, SharedString,
    Stateful, div, linear_color_stop, linear_gradient, px, rgb, rgba, svg,
};
use std::time::Duration;

use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::palette_extra::{ThemeExtra, extra};
use super::super::widgets;
use vl_services::ports::PortRow;

const GOLD_RING: &[(u32, f32)] = &[
    (0x7A4E0E, 0.0),
    (0xE9A93C, 0.32),
    (0xFFF4C9, 0.5),
    (0xE9A93C, 0.68),
    (0x7A4E0E, 1.0),
];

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
    match label {
        "NVIDIA" => theme.nvidia,
        "AMD" => theme.amd,
        "INTEL" => theme.intel,
        "NATIVE LINUX" => p.accent,
        _ => p.muted,
    }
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
        .child(SharedString::from(label.to_owned()))
}

fn port_row(
    row: &PortRow,
    index: usize,
    anim_seq: u64,
    selected: bool,
    best: bool,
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
        .rounded(px(4.0))
        .active(|style| style.opacity(0.85))
        .hover(|style| style.bg(rgb(p.panel)));

    if best {
        outer = outer.p(px(1.5)).child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .w_full()
                .h_full()
                .child(widgets::gradient_strip_corners(
                    GOLD_RING,
                    45.0,
                    false,
                    (4.0, 4.0, 4.0, 4.0),
                    p,
                )),
        );
    }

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
    chips = chips.child(
        div()
            .ml(px(5.0))
            .font_family(super::super::fonts::mono())
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(vl_services::score::percent_text(row.percent)),
    );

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
        .rounded(px(4.0))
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
    inner = inner.child(rank).child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .py(px(4.0))
            .child(name_line)
            .child(chips),
    );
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
                            )),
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
            .child(
                div()
                    .flex_none()
                    .ml(px(10.0))
                    .child(mini_ghost("Dismiss", p)),
            );
        content = content.child(warning);
    }

    // ---- actions (BuildActions) ----
    let mut installed_mods = 0usize;
    for installed in &app.mods.installed {
        if installed.port_id.eq_ignore_ascii_case(&row.id) {
            installed_mods += 1;
        }
    }
    let primary_label = if row.installed {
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
    let mut primary_row = div()
        .mb(px(8.0))
        .flex()
        .flex_wrap()
        .items_center()
        .child(app.primary_button(
            "port-launch",
            primary_label,
            Some(if row.installed {
                "icons/play.svg"
            } else {
                "icons/download.svg"
            }),
            p,
            13.5,
            24.0,
            10.0,
            Some(138.0),
            None,
            cx,
        ))
        .child(
            widgets::secondary_icon_button("port-mods", "icons/mods.svg", "Mods", p).ml(px(8.0)),
        );
    if row.installed {
        primary_row = primary_row
            .child(
                widgets::secondary_button("port-launch-bare", "Launch without mods", p).ml(px(8.0)),
            )
            .child(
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
            .ml(px(8.0)),
        )
        .child(
            widgets::ghost_icon_button("port-tools", "icons/wrench.svg", "Tools", p).ml(px(16.0)),
        );
    content = content.child(primary_row);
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
        .child(widgets::ghost_icon_button(
            "port-open-folder",
            "icons/folder.svg",
            "Open folder",
            p,
        ))
        .child(
            widgets::ghost_icon_button("port-shortcut", "icons/monitor.svg", "Desktop shortcut", p)
                .ml(px(8.0)),
        );
    if !row.repo.trim().is_empty()
        || row
            .recipe
            .as_ref()
            .is_some_and(|r| !r.homepage.trim().is_empty())
    {
        secondary_row = secondary_row.child(
            widgets::secondary_icon_button("port-github", "icons/github.svg", "GitHub", p)
                .ml(px(8.0)),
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
            widgets::ghost_icon_button("port-review", "icons/star.svg", "Review", p).ml(px(8.0)),
        );
    }
    if row.installed {
        secondary_row = secondary_row.child(
            widgets::danger_icon_button("port-uninstall", "icons/trash.svg", "Uninstall", p)
                .ml(px(8.0)),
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
            .child(version_line("Latest", "not checked yet", p));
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
            side = side
                .child(div().mt(px(8.0)).child(widgets::field_box("Latest", 268.0, true, p)))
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
            .child(div().text_size(px(11.5)).text_color(rgb(p.muted)).child(
                if let Some(pinned) = pinned {
                    format!("Pinned to {pinned} · Latest follows releases")
                } else {
                    "Not checked yet.".to_owned()
                },
            ))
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
                    .self_start(),
            );
        side
    };
    let summary = if !row.summary.trim().is_empty() {
        row.summary.trim().to_owned()
    } else if let Some(recipe) = &row.recipe
        && !recipe.notes.trim().is_empty()
    {
        recipe.notes.trim().to_owned()
    } else {
        String::new()
    };
    let left = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(8.0))
                .child(widgets::eyebrow("ABOUT THIS BUILD", p)),
        )
        .when(!summary.is_empty(), |this| {
            this.child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(p.text))
                    .child(summary),
            )
        });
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
            .child(mini_ghost("Copy log", p)),
    );
    let mut rendered_flags = 0;
    if let Some(recipe) = &row.recipe {
        for flag in &recipe.flags {
            let is_switch = flag.kind.eq_ignore_ascii_case("switch") || flag.kind.is_empty();
            let on = flag
                .value
                .as_str()
                .map(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"))
                .unwrap_or(false)
                || flag
                    .default
                    .as_str()
                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
            let box_el = if is_switch {
                if on {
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
                }
            } else {
                widgets::field_box(
                    flag.value
                        .as_str()
                        .or(flag.default.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    150.0,
                    false,
                    p,
                )
            };
            let label = if flag.key.trim().is_empty() {
                flag.label.trim().to_owned()
            } else {
                flag.key.trim().to_owned()
            };
            let desc = if !flag.desc.trim().is_empty() {
                flag.desc.trim().to_owned()
            } else {
                flag.label.trim().to_owned()
            };
            content = content.child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .flex_col()
                    .child(
                        div().flex().items_center().gap_2().child(box_el).child(
                            div()
                                .font_family(super::super::fonts::mono())
                                .text_size(px(12.0))
                                .text_color(rgb(p.text))
                                .child(label),
                        ),
                    )
                    .child(
                        div()
                            .ml(px(24.0))
                            .mt(px(3.0))
                            .text_size(px(11.5))
                            .text_color(rgb(p.muted))
                            .child(desc),
                    ),
            );
            rendered_flags += 1;
        }
        if rendered_flags == 0 {
            content = content.child(
                div()
                    .mt(px(10.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child("No documented flags found for this build."),
            );
        }
        if !recipe.notes.trim().is_empty() {
            content = content.child(
                div()
                    .mt(px(10.0))
                    .max_w(px(720.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child(recipe.notes.trim().to_owned()),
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
    let rows = &app.ports.rows;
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
    let best_id = rows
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
                .child(mono(format!("{} ports", rows.len()), 11.0, p.muted)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(mini_ghost("Refresh", p))
                .child(mini_ghost("Install all", p))
                .child(mini_ghost("Update all", p))
                .child(mini_ghost("+ Runner", p)),
        );

    let search = div().h(px(34.0)).px(px(14.0)).pb(px(4.0)).child(
        div()
            .w_full()
            .h(px(26.0))
            .px(px(8.0))
            .py(px(2.0))
            .flex()
            .items_center()
            .rounded(px(4.0))
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .text_size(px(12.0))
            .text_color(rgb(p.muted))
            .child("Search ports"),
    );

    let filters = div().h(px(36.0)).px(px(14.0)).pt(px(5.0)).child(
        div()
            .flex()
            .items_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(rgb(p.line))
            .p(px(2.0))
            .child(segment("All", true, p))
            .child(segment("Installed", false, p))
            .child(segment("Update", false, p))
            .child(segment("Custom", false, p)),
    );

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
    for (label, active) in [
        ("FIT", true),
        ("SPEED", false),
        ("GRAPHICS", false),
        ("PROGRESS", false),
        ("REVIEWS", false),
    ] {
        let text = if active {
            format!("{label} ▾")
        } else {
            label.to_owned()
        };
        sort_row = sort_row.child(
            div()
                .mr(px(7.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if active { p.text } else { p.tab }))
                .child(text),
        );
    }

    let incompat = div()
        .h(px(30.0))
        .px(px(14.0))
        .flex()
        .items_center()
        .gap(px(9.0))
        .child(
            div()
                .w(px(15.0))
                .h(px(15.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.panel)),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child("Show incompatible"),
        );

    let selected_index =
        selected_id_ref.and_then(|id| rows.iter().position(|row| row.id.eq_ignore_ascii_case(id)));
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
    for (index, row) in rows.iter().enumerate() {
        let selected = selected_id_ref.is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
        let best = best_id.is_some_and(|id| id.eq_ignore_ascii_case(&row.id))
            && cfg!(target_os = "windows");
        let row_el = port_row(row, index, ports_anim_seq, selected, best, p, cx).with_animation(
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
        && let Some((index, row)) = rows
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
                        if rows.is_empty() {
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
                            .child(if rows.is_empty() {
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
