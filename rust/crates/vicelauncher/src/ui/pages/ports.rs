use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb, rgba,
};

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
        .font_family("Cascadia Mono")
        .text_size(px(size))
        .text_color(rgb(color))
        .child(text.into())
}

fn mini_ghost(label: &'static str, p: &Palette) -> Div {
    div()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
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
        outer = outer
            .p(px(1.5))
            .child(widgets::gradient_fill(GOLD_RING, 45.0, p));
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
    if row.verified {
        name_line = name_line.child(
            div()
                .ml(px(5.0))
                .text_size(px(10.0))
                .text_color(rgb(p.success))
                .child("▲"),
        );
    }
    if row.notice.is_some() {
        name_line = name_line.child(
            div()
                .ml(px(6.0))
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(2.0))
                .bg(rgb(p.warn))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(p.window))
                .child("!"),
        );
    }
    name_line = name_line
        .child(
            div()
                .ml(px(8.0))
                .mr(px(4.0))
                .font_family("Cascadia Mono")
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("FIT"),
        )
        .child(mono(
            row.score
                .map(|score| score.to_string())
                .unwrap_or_else(|| "—".to_owned()),
            11.0,
            p.text,
        ));

    let mut chips = div().mt(px(5.0)).flex().items_center();
    let mut first_chip = true;
    let mut labels = row.gpu_labels.clone();
    if row.is_native_linux() && !labels.iter().any(|label| label == "NATIVE LINUX") {
        labels.push("NATIVE LINUX".to_owned());
    }
    for label in &labels {
        let mut chip = row_chip(label, gpu_color(label, theme, p), p);
        if !first_chip {
            chip = chip.ml(px(4.0));
        }
        first_chip = false;
        chips = chips.child(chip);
    }
    chips = chips.child(
        div()
            .ml(px(5.0))
            .font_family("Cascadia Mono")
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(format!("{:.1}%", row.progress)),
    );

    let rank = div()
        .w(px(26.0))
        .pt(px(7.0))
        .self_start()
        .font_family("Cascadia Mono")
        .text_size(px(11.0))
        .text_color(rgb(p.muted))
        .child(format!("{:02}", index + 1));

    let mut inner = div()
        .relative()
        .w_full()
        .min_h(px(54.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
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
        })
        .child(rank)
        .child(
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
                .child(widgets::gradient_strip(theme.rail, 180.0, true, p)),
        );
    }
    outer = outer.child(inner);
    outer.on_click(cx.listener(move |this, _, _, cx| {
        this.shell.select_port(&click_id);
        cx.notify();
    }))
}

fn metric_cell(
    label: &'static str,
    value: impl Into<SharedString>,
    sub: &'static str,
    strong: bool,
    first: bool,
    p: &Palette,
) -> Div {
    let mut cell = div().flex_1().min_w(px(0.0)).px(px(18.0)).flex().flex_col();
    if !first {
        cell = cell.border_l_1().border_color(rgb(p.line)).pl(px(24.0));
    }
    cell.child(
        div()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.muted))
            .child(label),
    )
    .child(
        div()
            .text_size(px(26.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if strong { p.text } else { p.muted }))
            .child(value.into()),
    )
    .child(
        div()
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(sub),
    )
}

fn kv_line(label: &'static str, value: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .py(px(2.0))
        .child(
            div()
                .w(px(60.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .font_family("Cascadia Mono")
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child(value.into()),
        )
}

fn duration_words(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!("{} h {:02} min", seconds / 3600, (seconds % 3600) / 60)
    } else if seconds >= 60 {
        format!("{} min {:02} s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds} s")
    }
}

fn render_detail(
    app: &LauncherApp,
    row: &PortRow,
    index: usize,
    p: &Palette,
    _cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let theme = extra(p.id);
    let mut content = div().flex().flex_col();

    let title_row = div()
        .flex()
        .items_start()
        .justify_between()
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(row.name.clone()),
        )
        .child(mono(format!("{:02}", index + 1), 11.0, p.muted));
    content = content.child(title_row);

    let mut meta_bits = Vec::new();
    if !row.gpu_labels.is_empty() {
        meta_bits.push(row.gpu_labels.join("/"));
    }
    if !row.repo.is_empty() {
        meta_bits.push(row.repo.clone());
    }
    if !row.approach.is_empty() {
        meta_bits.push(row.approach.clone());
    }
    if !meta_bits.is_empty() {
        content = content.child(
            div()
                .mt(px(7.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(meta_bits.join(" · ")),
        );
    }
    content = content.child(
        div()
            .mt(px(4.0))
            .text_size(px(11.5))
            .text_color(rgb(p.muted))
            .child(if row.installed {
                "installed on this PC · catalogue loaded"
            } else {
                "not installed · catalogue entry"
            }),
    );

    if let Some(notice) = &row.notice {
        let mut note_text = notice.text.clone();
        if !notice.link.is_empty() {
            note_text.push(' ');
        }
        let warning = div()
            .mt(px(12.0))
            .mb(px(14.0))
            .max_w(px(720.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(rgb(p.warn))
            .bg(rgb(p.panel))
            .px(px(14.0))
            .py(px(11.0))
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .w(px(18.0))
                    .h(px(17.0))
                    .rounded(px(2.0))
                    .bg(rgb(p.warn))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(p.window))
                    .child("!"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(notice.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(p.muted))
                            .child(note_text),
                    )
                    .when(!notice.link.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(p.accent))
                                .child(notice.link.clone()),
                        )
                    }),
            )
            .child(mini_ghost("Dismiss", p));
        content = content.child(warning);
    }

    let primary_label = if row.installed { "Launch" } else { "Install" };
    let mut actions = div()
        .mt(px(14.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(widgets::primary_button("port-launch", primary_label, p))
        .child(widgets::secondary_button("port-mods", "Mods", p));
    if row.installed {
        actions = actions
            .child(widgets::secondary_button(
                "port-launch-bare",
                "Launch without mods",
                p,
            ))
            .child(widgets::secondary_button("port-saves", "Save manager", p));
    }
    actions = actions
        .child(widgets::ghost_button("port-pin", "★ Pin to Play", p))
        .child(widgets::ghost_button("port-tools", "Tools", p));
    content = content.child(actions);
    content = content.child(div().mb(px(10.0)).child(widgets::divider(p)));

    let mut links = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(widgets::ghost_button("port-open-folder", "Open folder", p))
        .child(widgets::ghost_button(
            "port-shortcut",
            "Desktop shortcut",
            p,
        ))
        .child(widgets::secondary_icon_button(
            "port-github",
            "github.svg",
            "GitHub",
            p,
        ))
        .child(widgets::ghost_button("port-review", "Review", p));
    if row.installed {
        links = links.child(widgets::danger_button("port-uninstall", "Uninstall", p));
    }
    content = content.child(links);

    if row.playtime_seconds >= 60.0 {
        content = content.child(
            div()
                .mt(px(10.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(format!(
                    "{} played · {} runs",
                    duration_words(row.playtime_seconds),
                    row.runs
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
            .mb(px(12.0))
            .text_size(px(11.5))
            .text_color(rgb(if row.shaders_prepared {
                p.success
            } else {
                p.muted
            }))
            .child(shader),
    );

    let fit_sub = match row.score.unwrap_or(0) {
        s if s >= 85 => "Strong match",
        s if s >= 70 => "Good match",
        s if s >= 50 => "Playable",
        _ => "Not rated",
    };
    let speed_value = if row.fps > 0.0 {
        format!("{:.0} fps", row.fps)
    } else {
        "—".to_owned()
    };
    let graphics_value = if row.graphics > 0 {
        format!("{}%", row.graphics)
    } else {
        "—".to_owned()
    };
    let progress = div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(24.0))
        .border_l_1()
        .border_color(rgb(p.line))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("PROGRESS"),
        )
        .child(
            div()
                .text_size(px(26.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(format!("{:.1}%", row.progress)),
        )
        .child(
            div()
                .w(px(120.0))
                .h(px(4.0))
                .mt(px(5.0))
                .mb(px(2.0))
                .rounded(px(2.0))
                .overflow_hidden()
                .child(widgets::gradient_strip(theme.progress, 90.0, false, p)),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("to a finished port"),
        );

    let metrics = div()
        .border_t_1()
        .border_b_1()
        .border_color(rgb(p.line))
        .py(px(14.0))
        .mb(px(16.0))
        .flex()
        .w_full()
        .child(metric_cell(
            "FIT FOR THIS PC",
            row.score
                .map(|score| score.to_string())
                .unwrap_or_else(|| "—".to_owned()),
            fit_sub,
            true,
            true,
            p,
        ))
        .child(progress)
        .child(metric_cell(
            "SPEED",
            speed_value,
            "on the test rig",
            false,
            false,
            p,
        ))
        .child(metric_cell(
            "GRAPHICS",
            graphics_value,
            "Close to the console",
            false,
            false,
            p,
        ))
        .child(metric_cell(
            "MEMORY USE",
            "—",
            "VRAM · RAM",
            false,
            false,
            p,
        ));
    content = content.child(metrics);

    let gpu_text = if row.gpu_labels.is_empty() {
        "this PC".to_owned()
    } else {
        row.gpu_labels.join("/")
    };
    let fps_part = if row.fps > 0.0 {
        format!("{:.0} fps, ", row.fps)
    } else {
        String::new()
    };
    let reason = format!(
        "built for {gpu_text} · {fps_part}{:.0}% of the way",
        row.progress
    );
    content = content.child(
        div()
            .mt(px(-6.0))
            .mb(px(16.0))
            .max_w(px(720.0))
            .text_size(px(11.5))
            .text_color(rgb(p.muted))
            .child(reason),
    );

    // ABOUT THIS BUILD + side card.
    let side = {
        let mut side = widgets::panel_card(p, 10.0)
            .w(px(300.0))
            .p(px(16.0))
            .pt(px(14.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("VERSION"),
            )
            .child(kv_line(
                "Installed",
                if row.installed {
                    if row.installed_ref.is_empty() {
                        "installed".to_owned()
                    } else {
                        row.installed_ref.clone()
                    }
                } else {
                    "not installed".to_owned()
                },
                p,
            ))
            .child(kv_line("Latest", "not checked yet", p));
        if let Some(recipe) = &row.recipe
            && recipe.source.kind.eq_ignore_ascii_case("release")
        {
            side = side
                .child(div().mt(px(8.0)).child(widgets::field_box(
                    "Latest",
                    268.0,
                    true,
                    p,
                )))
                .child(
                    div()
                        .mt(px(6.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child("The next install takes the newest stable release and its default build. Changing versions can break saves or settings."),
                );
        }
        side = side.child(div().my(px(10.0)).child(widgets::divider(p)));
        let game = app
            .snapshot
            .settings
            .game_folder()
            .map(str::to_owned)
            .unwrap_or_else(|| "not set — open Settings and pick it".to_owned());
        side = side
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("GAME FOLDER"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .font_family("Cascadia Mono")
                    .text_size(px(11.0))
                    .text_color(rgb(if app.snapshot.settings.game_folder().is_some() {
                        p.muted
                    } else {
                        p.warn
                    }))
                    .child(game),
            )
            .child(div().my(px(10.0)).child(widgets::divider(p)))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("STATE"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(11.5))
                    .text_color(rgb(p.muted))
                    .child(if row.installed {
                        format!("{} · {} runs", row.installed_ref, row.runs)
                    } else {
                        "Not installed on this PC.".to_owned()
                    }),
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
        "No summary in the catalogue for this build.".to_owned()
    };
    content = content.child(
        div()
            .flex()
            .items_start()
            .gap_8()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(widgets::eyebrow("ABOUT THIS BUILD", p))
                    .child(
                        div()
                            .mt(px(8.0))
                            .max_w(px(640.0))
                            .text_size(px(12.5))
                            .text_color(rgb(p.text))
                            .child(summary),
                    ),
            )
            .child(side),
    );

    // Options.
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
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(box_el)
                            .child(mono(label, 12.0, p.text)),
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
    let best_id = rows.first().map(|row| row.id.as_str());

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

    let mut list = div()
        .id("ports-list")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px(px(10.0))
        .py(px(2.0));
    for (index, row) in rows.iter().enumerate() {
        let selected = selected_id_ref.is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
        let best = best_id.is_some_and(|id| id.eq_ignore_ascii_case(&row.id))
            && cfg!(target_os = "windows");
        list = list.child(port_row(row, index, selected, best, p, cx));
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
                    .px(px(28.0))
                    .pt(px(16.0))
                    .pb(px(24.0))
                    .child(render_detail(app, row, index, p, cx)),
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
