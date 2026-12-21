use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, PathBuilder, Role, SharedString, Stateful, canvas, div,
    point, px, rgb,
};

use super::super::actions::{BOARD_SITE, PrimaryAction, REPO_URL};
use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::state::quick_runners;
use super::super::widgets::{self, Glow};
use vl_services::play::{BoardActivity, ReleaseItem, TrendItem};
use vl_services::ports::{self, PortRow};

fn mono(text: impl Into<SharedString>, size: f32, p: &Palette) -> Div {
    div()
        .font_family(super::super::fonts::mono())
        .text_size(px(size))
        .text_color(rgb(p.text))
        .child(text.into())
}

fn meta(text: impl Into<SharedString>, size: f32, p: &Palette) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn small_ghost(
    id: &'static str,
    label: impl Into<SharedString>,
    font_size: f32,
    p: &Palette,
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
        .px(px(4.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .text_size(px(font_size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.accent))
        .hover(|style| style.bg(rgb(p.panel2)).opacity(0.9))
        .active(|style| style.opacity(0.72))
        .child(label)
}

fn stat_value(value: String, label: &'static str, bottom_margin: bool, p: &Palette) -> Div {
    let mut cell = div()
        .w(px(151.0))
        .flex()
        .flex_col()
        .child(mono(value, 22.0, p))
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        );
    if bottom_margin {
        cell = cell.mb(px(16.0));
    }
    cell
}

fn activity_chart(activity: &BoardActivity, p: &Palette) -> AnyElement {
    let online = activity.online.clone();
    let playing = activity.playing.clone();
    let peak = activity.peak.max(4) as f64;
    let accent = p.accent;
    let pink = p.chart_pink;
    let grid = p.chart_grid;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if width <= 2.0 || height <= 2.0 {
                return;
            }
            let origin = bounds.origin;
            let at = |x: f32, y: f32| origin + point(px(x), px(y));

            let mut grid_builder = PathBuilder::stroke(px(1.0));
            for index in 1..=2 {
                let y = height * index as f32 / 3.0;
                grid_builder.move_to(at(0.0, y));
                grid_builder.line_to(at(width, y));
            }
            if let Ok(path) = grid_builder.build() {
                window.paint_path(path, rgb(grid));
            }

            let mut draw = |values: &[f64], color: u32, thickness: f32| {
                if values.len() < 2 {
                    return;
                }
                let mut builder = PathBuilder::stroke(px(thickness));
                for (index, value) in values.iter().enumerate() {
                    let x = index as f32 / (values.len() - 1) as f32 * width;
                    let y = height - 4.0 - (value / peak).clamp(0.0, 1.0) as f32 * (height - 8.0);
                    if index == 0 {
                        builder.move_to(at(x, y));
                    } else {
                        builder.line_to(at(x, y));
                    }
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, rgb(color));
                }
            };
            draw(&online, accent, 1.6);
            draw(&playing, pink, 1.2);
        },
    )
    .w_full()
    .h(px(104.0))
    .into_any_element()
}

fn strip_release_body(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                let mut tag = String::new();
                while let Some(&next) = chars.peek() {
                    chars.next();
                    if next == '>' {
                        break;
                    }
                    tag.push(next);
                }
                let tag = tag.trim().to_ascii_lowercase();
                if tag.starts_with("br")
                    || tag.starts_with("/p")
                    || tag.starts_with("/div")
                    || tag.starts_with("/li")
                {
                    text.push('\n');
                }
            }
            _ => text.push(c),
        }
    }
    let decoded = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&ldquo;", "\"")
        .replace("&rdquo;", "\"")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–");
    let mut lines: Vec<String> = Vec::new();
    for raw_line in decoded.lines() {
        let mut line = raw_line.trim().trim_start_matches('#').trim().to_owned();
        if line.starts_with("![") || line.starts_with('|') {
            continue;
        }
        line = line.replace("**", "").replace("__", "").replace('`', "");
        if line.eq_ignore_ascii_case("Downloads") {
            break;
        }
        if line.starts_with("- ") || line.starts_with("* ") {
            line = format!("• {}", &line[2..]);
        }
        if line.is_empty() {
            if lines.last().is_some_and(|last| !last.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(line);
        }
    }
    let joined = lines.join("\n");
    let trimmed = joined.trim();
    if trimmed.chars().count() > 1100 {
        let short: String = trimmed.chars().take(1097).collect();
        format!("{}…", short.trim_end())
    } else {
        trimmed.to_owned()
    }
}

fn pick_tiles<'a>(
    app: &'a LauncherApp,
    usable: &[&'a PortRow],
    play_row: Option<&'a PortRow>,
    trends: &'a [TrendItem],
) -> Vec<(&'static str, &'a PortRow, Option<&'a TrendItem>)> {
    let mut used: HashSet<String> = HashSet::new();
    let mut picks = Vec::with_capacity(4);
    let play_id = play_row.map(|row| row.id.as_str()).unwrap_or("");

    let push_tile = |picks: &mut Vec<(&'static str, &'a PortRow, Option<&'a TrendItem>)>,
                     used: &mut HashSet<String>,
                     kicker: &'static str,
                     row: Option<&'a PortRow>| {
        let Some(row) = row else { return };
        if row.id.eq_ignore_ascii_case(play_id) || !used.insert(row.id.to_lowercase()) {
            return;
        }
        let trend = trends
            .iter()
            .find(|trend| trend.id.eq_ignore_ascii_case(&row.id));
        picks.push((kicker, row, trend));
    };

    let fit = |row: &&PortRow| row.score.unwrap_or(0);
    let best_installed = usable
        .iter()
        .copied()
        .filter(|row| !row.id.eq_ignore_ascii_case(play_id) && row.installed)
        .max_by_key(fit);
    let best_any = usable
        .iter()
        .copied()
        .filter(|row| !row.id.eq_ignore_ascii_case(play_id))
        .max_by_key(fit);
    push_tile(
        &mut picks,
        &mut used,
        "BEST FOR YOUR PC",
        best_installed.or(best_any),
    );

    let pinned = app
        .snapshot
        .settings
        .favorite_port()
        .and_then(|id| app.ports.find(id))
        .filter(|row| !row.id.eq_ignore_ascii_case(play_id));
    push_tile(&mut picks, &mut used, "PINNED", pinned);

    let trending = trends.iter().find_map(|trend| {
        usable
            .iter()
            .copied()
            .find(|row| row.id.eq_ignore_ascii_case(&trend.id))
    });
    push_tile(&mut picks, &mut used, "TRENDING NOW", trending);

    let mut more: Vec<&PortRow> = usable
        .iter()
        .copied()
        .filter(|row| !row.id.eq_ignore_ascii_case(play_id))
        .collect();
    more.sort_by(|a, b| {
        b.installed
            .cmp(&a.installed)
            .then_with(|| b.score.unwrap_or(0).cmp(&a.score.unwrap_or(0)))
    });
    for row in more {
        if picks.len() >= 4 {
            break;
        }
        push_tile(&mut picks, &mut used, "MORE TO PLAY", Some(row));
    }
    picks
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let cached = &app.play;
    let recent = app.snapshot.settings.recent_ports();
    let play_row = recent
        .iter()
        .find_map(|id| app.ports.find(id))
        .or_else(|| {
            app.ports
                .rows
                .iter()
                .filter(|row| row.installed)
                .max_by_key(|row| row.score.unwrap_or(0))
        })
        .or_else(|| {
            app.ports
                .rows
                .iter()
                .max_by_key(|row| row.score.unwrap_or(0))
        });
    let play_id = play_row.map(|row| row.id.as_str());

    let cache_matches = !cached.title.is_empty()
        && match (cached.port_id.as_deref(), play_id) {
            (Some(cached_id), Some(live_id)) => cached_id.eq_ignore_ascii_case(live_id),
            (None, Some(_)) => false,
            _ => true,
        };

    let (eyebrow, title, status, hint, button_label, fit, board, last, time, repo_visible) =
        if cache_matches {
            (
                cached.eyebrow.clone(),
                cached.title.clone(),
                cached.status.clone(),
                cached.hint.clone(),
                cached.button.clone(),
                cached.fit.clone(),
                cached.board.clone(),
                cached.last.clone(),
                cached.time.clone(),
                cached.repo_visible,
            )
        } else if let Some(row) = play_row {
            let title = row.name.clone();
            let is_recent = recent
                .first()
                .is_some_and(|first| first.eq_ignore_ascii_case(&row.id));
            let eyebrow = if is_recent {
                "LAST PLAYED"
            } else if row.installed {
                "READY TO PLAY"
            } else {
                "RECOMMENDED FOR YOUR PC"
            };
            let mut facts = vec![
                if row.installed {
                    "Installed"
                } else {
                    "Not installed"
                }
                .to_owned(),
            ];
            if row.percent > 0.0 {
                facts.push(format!("{:.0}% built", row.percent));
            }
            if row.has_build() && row.score.unwrap_or(0) > 0 {
                facts.push(format!("{} / 100 fit", row.score.unwrap_or(0)));
            }
            let status = facts.join("   ·   ");
            let hint = if row.installed {
                "Starts with the flags the port's own documentation gives. Settings and saves stay put."
            } else {
                "Installs into your ports folder and links the game files, never copies them."
            };
            let button = if row.installed {
                format!("Play {title}")
            } else {
                format!("Install {title}")
            };
            let last = row
                .last_run_utc
                .as_deref()
                .map(ports::ago_text)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "never".to_owned());
            let time = if row.playtime_seconds >= 60.0 {
                let minutes = (row.playtime_seconds / 60.0).round() as i64;
                if minutes >= 60 {
                    format!("{} h {} min", minutes / 60, minutes % 60)
                } else {
                    format!("{minutes} min")
                }
            } else {
                "—".to_owned()
            };
            (
                eyebrow.to_owned(),
                title,
                status,
                hint.to_owned(),
                button,
                row.score
                    .map(|score| format!("{score} / 100"))
                    .unwrap_or_else(|| "—".to_owned()),
                "—".to_owned(),
                last,
                time,
                !row.repo.is_empty(),
            )
        } else {
            (
                "NO PORTS YET".to_owned(),
                "Reading the trackers".to_owned(),
                "The list appears here as soon as it arrives.".to_owned(),
                String::new(),
                "Play".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
                false,
            )
        };

    let click_port = play_row.map(|row| row.id.clone());
    let play_icon = if play_row.is_none_or(|row| row.installed) {
        "icons/play.svg"
    } else {
        "icons/download.svg"
    };
    let action = match &click_port {
        Some(port) => PrimaryAction::Play(port.clone()),
        None => PrimaryAction::None,
    };
    let play_button = app.primary_button_ext(
        "play-now",
        button_label,
        Some(play_icon),
        p,
        15.0,
        28.0,
        11.0,
        Some(190.0),
        action,
        cx,
    );

    let play_menu_open = play_id.is_some() && app.launch_menu.as_deref() == play_id;
    let mut play_group = div().relative().flex().items_center().child(play_button);
    if let Some(row) = play_row
        && row.installed
    {
        let toggle_id = row.id.clone();
        play_group = play_group.child(
            div()
                .id("play-launch-menu")
                .role(Role::Button)
                .aria_label("Launch menu")
                .cursor_pointer()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .ml(px(4.0))
                .w(px(32.0))
                .min_h(px(44.0))
                .rounded(px(8.0))
                .bg(rgb(p.panel2))
                .border_1()
                .border_color(if play_menu_open {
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
        if play_menu_open {
            let mods_id = row.id.clone();
            let bare_id = row.id.clone();
            let item = |id: &'static str, label: &'static str, hint: &'static str| {
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(label)
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .hover(|style| style.bg(rgb(p.panel)))
                    .active(|style| style.opacity(0.8))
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
                    )
            };
            play_group = play_group.child(
                div()
                    .id("play-launch-dropdown")
                    .occlude()
                    .absolute()
                    .top(px(48.0))
                    .left(px(0.0))
                    .w(px(250.0))
                    .rounded(px(11.0))
                    .bg(rgb(p.panel2))
                    .border_1()
                    .border_color(rgb(p.line))
                    .p(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        item(
                            "play-with-mods",
                            "Launch with mods",
                            "Starts the port as installed.",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.launch_port(&mods_id, false, cx);
                        })),
                    )
                    .child(
                        item(
                            "play-without-mods",
                            "Launch without mods",
                            "Parks installed mods for this run.",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.launch_port(&bare_id, true, cx);
                        })),
                    ),
            );
        }
    }
    let mut button_row = div().mt(px(20.0)).flex().items_center().child(play_group);
    if let Some(row) = play_row {
        let options_id = row.id.clone();
        button_row = button_row.child(
            div().ml(px(8.0)).child(
                widgets::secondary_icon_button("play-options", "icons/wrench.svg", "Options", p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.launch_menu = None;
                        this.options_view = Some(super::super::options::OptionsView {
                            port_id: options_id.clone(),
                        });
                        cx.notify();
                    })),
            ),
        );
    }
    if repo_visible {
        let repo_port = click_port.clone();
        button_row = button_row.child(
            div().ml(px(10.0)).child(
                widgets::secondary_icon_button("play-github", "icons/github.svg", "GitHub", p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(port) = &repo_port {
                            this.open_repo(port, cx);
                        }
                    })),
            ),
        );
    }

    let mut eyebrow_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(widgets::eyebrow(eyebrow, p));
    if let Some(row) = play_row {
        eyebrow_row = eyebrow_row.child(widgets::status_chip(
            if row.installed {
                "Installed"
            } else {
                "Not installed"
            },
            if row.installed {
                widgets::Tone::Success
            } else {
                widgets::Tone::Neutral
            },
            p,
        ));
    }

    let left = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(eyebrow_row)
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(40.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(title),
        )
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(12.5))
                .text_color(rgb(p.muted))
                .child(status),
        )
        .child(button_row)
        .child(
            div()
                .mt(px(12.0))
                .max_w(px(560.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(hint),
        );

    let stats = div()
        .flex_none()
        .w(px(330.0))
        .pl(px(28.0))
        .pt(px(2.0))
        .flex()
        .flex_wrap()
        .child(stat_value(fit, "FIT FOR THIS PC", true, p))
        .child(stat_value(board, "BOARD RATING", true, p))
        .child(stat_value(last, "LAST PLAYED", false, p))
        .child(stat_value(time, "PLAYTIME", false, p));

    let last_card = widgets::card(p)
        .px(px(24.0))
        .py(px(20.0))
        .flex()
        .items_center()
        .child(left)
        .child(stats);

    // Quick play.
    let usable: Vec<&PortRow> = app
        .ports
        .rows
        .iter()
        .filter(|row| row.recipe.is_some() || !row.repo.is_empty())
        .collect();
    let picks = pick_tiles(app, &usable, play_row, &app.play.trending);
    let mut tiles = div().mt(px(8.0)).flex().gap(px(9.0));
    if picks.is_empty() {
        if let Some(text) = if app.ports.rows.is_empty() {
            Some("No ports yet. They appear here once the trackers answer.")
        } else {
            None
        } {
            tiles = tiles.child(meta(text, 11.0, p));
        } else {
            let fallback = quick_runners(&app.snapshot.catalog, app.shell.selected_port.as_deref());
            for (index, runner) in fallback.into_iter().enumerate() {
                let id = runner.id.clone();
                let title = if runner.name.trim().is_empty() {
                    runner.id.clone()
                } else {
                    runner.name.clone()
                };
                let tile_id: &'static str = match index {
                    0 => "quick-0",
                    1 => "quick-1",
                    2 => "quick-2",
                    _ => "quick-3",
                };
                tiles = tiles.child(
                    widgets::quick_tile(tile_id, "MORE TO PLAY", title, &runner.id, p).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.shell.open_port(&id);
                            cx.notify();
                        }),
                    ),
                );
            }
        }
    } else {
        for (index, (kicker, row, trend)) in picks.into_iter().enumerate() {
            let mut detail = String::from(if row.installed {
                "Installed"
            } else {
                "Not installed"
            });
            if let Some(score) = row.score
                && score > 0
            {
                detail.push_str(&format!("   ·   fit {score}"));
            }
            if let Some(trend) = trend
                && trend.delta > 0
            {
                detail.push_str(&format!("   ·   +{} playing", trend.delta));
            }
            let tile_id: &'static str = match index {
                0 => "quick-0",
                1 => "quick-1",
                2 => "quick-2",
                _ => "quick-3",
            };
            let id = row.id.clone();
            tiles = tiles.child(
                widgets::quick_tile(tile_id, kicker, row.name.clone(), detail, p).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.shell.open_port(&id);
                        cx.notify();
                    }),
                ),
            );
        }
    }

    let quick_section = div()
        .mt(px(18.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("QUICK PLAY", p))
                .child(meta(
                    "Choose a port to open its card in Ports, with every action.",
                    11.0,
                    p,
                )),
        )
        .child(tiles);

    // Vice Board activity + trending.
    let (activity_line, chart) = if let Some(activity) = &app.play.activity {
        (
            format!(
                "{} online   ·   {} playing   ·   peak {}",
                activity.online_now, activity.playing_now, activity.peak
            ),
            activity_chart(activity, p),
        )
    } else {
        (
            "the board cannot be reached right now".to_owned(),
            div().w_full().h(px(104.0)).into_any_element(),
        )
    };
    let board_header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(widgets::eyebrow("VICE BOARD · LAST 48 HOURS", p))
        .child(
            div()
                .flex()
                .items_center()
                .child(meta(activity_line, 11.0, p))
                .child(div().ml(px(8.0)).child(
                    small_ghost("play-board-link", "Vice Board ↗", 11.0, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Err(error) = vl_platform::open_url(BOARD_SITE) {
                                this.show_info("Could not open the link", error);
                                cx.notify();
                            }
                        },
                    )),
                )),
        );
    let legend = div()
        .mt(px(8.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .size(px(8.0))
                        .rounded_full()
                        .bg(rgb(p.accent))
                        .mr(px(5.0)),
                )
                .child(meta("Online", 11.0, p))
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(2.0))
                        .ml(px(14.0))
                        .mr(px(5.0))
                        .bg(rgb(p.chart_pink)),
                )
                .child(meta("Playing", 11.0, p)),
        )
        .child(meta("48 h ago · now · peak on the right", 11.0, p));
    let board_card = widgets::card(p)
        .flex_1()
        .min_w(px(0.0))
        .rounded(px(12.0))
        .px(px(14.0))
        .py(px(12.0))
        .child(board_header)
        .child(div().mt(px(10.0)).child(chart))
        .child(legend);

    let mut trend_rows = div().mt(px(8.0)).flex().flex_col();
    if app.play.trending.is_empty() {
        trend_rows = trend_rows.child(meta(
            "No port is gaining players over the last day.",
            11.0,
            p,
        ));
    } else {
        for trend in &app.play.trending {
            let (name, id) = app
                .ports
                .find(&trend.id)
                .map(|row| (row.name.clone(), row.id.clone()))
                .unwrap_or_else(|| {
                    (
                        if trend.name.is_empty() {
                            trend.id.clone()
                        } else {
                            trend.name.clone()
                        },
                        trend.id.clone(),
                    )
                });
            trend_rows = trend_rows.child(
                div()
                    .id(SharedString::from(format!("trend-{}", trend.id)))
                    .role(Role::Button)
                    .aria_label(format!("Open {name} in Ports"))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.0))
                    .py(px(5.0))
                    .mb(px(2.0))
                    .rounded(px(8.0))
                    .hover(|style| style.bg(rgb(p.panel2)))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(name),
                    )
                    .child(
                        div()
                            .ml(px(12.0))
                            .font_family(super::super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(p.success))
                            .child(format!(
                                "+{} playing  ·  {} now",
                                trend.delta, trend.playing
                            )),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.shell.open_port(&id);
                        cx.notify();
                    })),
            );
        }
    }
    let trending_card = widgets::card(p)
        .flex_none()
        .w(px(300.0))
        .ml(px(12.0))
        .rounded(px(12.0))
        .px(px(14.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("TRENDING · LAST 24 HOURS", p))
        .child(trend_rows);

    let board_section = div()
        .mt(px(18.0))
        .flex()
        .child(board_card)
        .child(trending_card);

    // What's new.
    let mut whats_new = div().mt(px(18.0));
    if !app.play.releases.is_empty() {
        whats_new = whats_new.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("WHAT'S NEW", p))
                .child(
                    div()
                        .id("all-releases")
                        .role(Role::Button)
                        .aria_label("All releases")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_h(px(32.0))
                        .px(px(4.0))
                        .py(px(0.0))
                        .rounded(px(6.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.muted))
                        .hover(|style| style.bg(rgb(p.panel2)).opacity(0.86))
                        .child("All releases ↗")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let url = format!("{REPO_URL}/releases");
                            if let Err(error) = vl_platform::open_url(&url) {
                                this.show_info("Could not open the releases page", error);
                                cx.notify();
                            }
                        })),
                ),
        );
        let mut list = div().flex().flex_col();
        for (
            index,
            ReleaseItem {
                tag,
                name,
                date,
                body,
                url,
            },
        ) in app.play.releases.iter().enumerate()
        {
            let expanded = app.expanded_release == Some(index);
            let head = div()
                .id(SharedString::from(format!("release-head-{}", index)))
                .role(Role::Button)
                .aria_label(format!("Toggle release notes for {name}"))
                .cursor_pointer()
                .flex()
                .items_center()
                .w_full()
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(
                    div()
                        .flex_none()
                        .mr(px(12.0))
                        .font_family(super::super::fonts::mono())
                        .text_size(px(11.0))
                        .text_color(rgb(p.accent))
                        .child(tag.clone()),
                )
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
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .ml(px(10.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(if date.is_empty() {
                            String::new()
                        } else {
                            format!("· {date}")
                        }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.expanded_release = if this.expanded_release == Some(index) {
                        None
                    } else {
                        Some(index)
                    };
                    cx.notify();
                }));
            let mut note_row = div().mb(px(6.0)).flex().flex_col().child(head);
            if expanded {
                let body_text = strip_release_body(body);
                if !body_text.is_empty() {
                    note_row = note_row.child(
                        div()
                            .mt(px(6.0))
                            .mx(px(2.0))
                            .mb(px(8.0))
                            .text_size(px(12.5))
                            .text_color(rgb(p.text))
                            .child(body_text),
                    );
                }
                let release_url = if url.trim().is_empty() {
                    format!("{REPO_URL}/releases")
                } else {
                    url.clone()
                };
                note_row = note_row.child(
                    div()
                        .id(SharedString::from(format!("release-open-{index}")))
                        .role(Role::Button)
                        .aria_label("Open release on GitHub")
                        .cursor_pointer()
                        .mx(px(2.0))
                        .mb(px(4.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.accent))
                        .hover(|style| style.opacity(0.8))
                        .child("Open on GitHub ↗")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Err(error) = vl_platform::open_url(&release_url) {
                                this.show_info("Could not open the release", error);
                                cx.notify();
                            }
                        })),
                );
            }
            list = list.child(note_row);
        }
        whats_new = whats_new.child(
            widgets::card(p)
                .mt(px(8.0))
                .rounded(px(12.0))
                .px(px(6.0))
                .py(px(4.0))
                .child(list),
        );
    }

    // Recently played tiles.
    let recent_rows: Vec<&PortRow> = recent
        .iter()
        .filter_map(|id| app.ports.find(id))
        .filter(|row| {
            play_id.is_none_or(|play_id| !row.id.eq_ignore_ascii_case(play_id))
                && (row.recipe.is_some() || !row.repo.is_empty())
        })
        .take(3)
        .collect();
    let mut recent_row = div().mt(px(8.0)).flex().gap(px(9.0));
    if recent_rows.is_empty() {
        recent_row = recent_row.child(div().flex_1().child(widgets::empty_note(
            "icons/play.svg",
            "Nothing else yet. Play another port and it lands here.",
            p,
        )));
    } else {
        for (index, row) in recent_rows.iter().enumerate() {
            let mut detail = String::from(if row.installed {
                "Installed"
            } else {
                "Not installed"
            });
            if let Some(last) = row.last_run_utc.as_deref().map(ports::ago_text)
                && !last.is_empty()
            {
                detail.push_str(&format!("   ·   {last}"));
            }
            let tile_id: &'static str = match index {
                0 => "recent-0",
                1 => "recent-1",
                _ => "recent-2",
            };
            let id = row.id.clone();
            recent_row = recent_row.child(
                widgets::recent_tile(tile_id, row.name.clone(), detail, p).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.shell.open_port(&id);
                        cx.notify();
                    },
                )),
            );
        }
    }
    let recent_section = div()
        .mt(px(18.0))
        .child(widgets::eyebrow("RECENTLY PLAYED", p))
        .child(recent_row);

    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(widgets::glow(p, Glow::PlayViolet))
        .child(widgets::glow(p, Glow::PlayPink))
        .child(widgets::glow(p, Glow::PlayAmber))
        .child(
            div()
                .id("play-scroll")
                .relative()
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .pl(px(44.0))
                        .pr(px(62.0))
                        .pt(px(22.0))
                        .pb(px(28.0))
                        .child(
                            div()
                                .w_full()
                                .max_w(px(1180.0))
                                .flex()
                                .flex_col()
                                .child(last_card)
                                .child(quick_section)
                                .child(board_section)
                                .child(whats_new)
                                .child(recent_section),
                        ),
                ),
        )
        .into_any_element()
}
