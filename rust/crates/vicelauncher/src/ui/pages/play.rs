use super::super::pad::PadFocusExt;
use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, PathBuilder, Role, SharedString, Styled, canvas, div,
    point, px, rgb,
};

use super::super::actions::{PrimaryAction, PrimaryDoes, REPO_URL};
use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::widgets::{self, Glow};
use vl_services::layout::{Page, Target};
use vl_services::play::{BoardActivity, ReleaseItem};
use vl_services::ports::{self, PortRow};
use vl_services::sessions;

/// One button id for each row of Your ports, which is also how many rows there are.
const PORT_BUTTONS: [&str; 8] = [
    "play-mine-0",
    "play-mine-1",
    "play-mine-2",
    "play-mine-3",
    "play-mine-4",
    "play-mine-5",
    "play-mine-6",
    "play-mine-7",
];

fn mono(text: impl Into<SharedString>, size: f32, p: &Palette) -> Div {
    div()
        .font_family(super::super::fonts::mono())
        .text_size(px(super::super::widgets::type_size(size)))
        .text_color(rgb(p.text))
        .child(text.into())
}

fn meta(text: impl Into<SharedString>, size: f32, p: &Palette) -> Div {
    div()
        .text_size(px(super::super::widgets::type_size(size)))
        .text_color(rgb(p.muted))
        .child(text.into())
}

pub(in crate::ui) fn stat_value(value: String, label: &'static str, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .child(mono(value, 16.0, p).truncate())
        .child(
            div()
                .mt(px(4.0))
                .truncate()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
}

fn activity_chart(activity: &BoardActivity, height: f32, p: &Palette) -> AnyElement {
    let online = activity.online.clone();
    let playing = activity.playing.clone();
    let peak = activity.peak.max(4) as f64;
    let accent = widgets::chart_ink(p);
    let pink = p.chart_pink;
    let grid = p.chart_grid;
    let lines = canvas(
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
                let mut area = PathBuilder::fill();
                area.move_to(at(0.0, height));
                for (index, value) in values.iter().enumerate() {
                    let x = index as f32 / (values.len() - 1) as f32 * width;
                    let y = height - 4.0 - (value / peak).clamp(0.0, 1.0) as f32 * (height - 8.0);
                    area.line_to(at(x, y));
                }
                area.line_to(at(width, height));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, widgets::with_alpha(color, 0x30));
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
    .absolute()
    .size_full();

    // One invisible column per reading: hovering it marks the time and says its numbers.
    let count = activity.online.len();
    let mut columns = div().relative().size_full().flex();
    for (index, online) in activity.online.iter().enumerate() {
        let ago = hours_ago(index, count);
        let playing = activity.playing.get(index).copied().unwrap_or(0.0);
        columns = columns.child(
            div()
                .id(SharedString::from(format!("board-hour-{index}")))
                .flex_1()
                .h_full()
                .hover(|style| style.bg(widgets::with_alpha(p.text, 0x18)))
                .tooltip(super::ports::tip(
                    &format!("{ago}: {online:.0} online, {playing:.0} playing"),
                    p,
                )),
        );
    }
    let axis = div()
        .mt(px(4.0))
        .flex()
        .justify_between()
        .children(["48 h ago", "36 h", "24 h", "12 h", "now"].map(|text| meta(text, 11.0, p)));
    div()
        .w_full()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .child(lines)
                .child(columns),
        )
        .child(axis)
        .into_any_element()
}

/// When a reading was taken, for `count` readings spread over the last 48 hours.
fn hours_ago(index: usize, count: usize) -> String {
    let left = count.saturating_sub(index + 1) as f64;
    let hours = (48.0 * left / count.saturating_sub(1).max(1) as f64).round();
    if hours < 1.0 {
        "Now".to_owned()
    } else {
        format!("{hours:.0} h ago")
    }
}

fn strip_release_body(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // Only a real tag: "fps < 30" is text.
            '<' if chars
                .peek()
                .is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!')) =>
            {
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

/// Installed ports for the list below the one on top, the last played first.
fn my_ports<'a>(rows: &'a [PortRow], shown: Option<&str>) -> Vec<&'a PortRow> {
    let mut mine: Vec<&PortRow> = rows
        .iter()
        .filter(|row| row.installed && !shown.is_some_and(|id| row.id.eq_ignore_ascii_case(id)))
        .collect();
    // Never played has no time and goes last.
    mine.sort_by(|a, b| {
        b.last_run_utc
            .cmp(&a.last_run_utc)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    mine
}

/// Ports to try next that can be installed from here, each for a reason of its own.
fn suggestions<'a>(
    rows: &'a [PortRow],
    shown: Option<&str>,
    verdict: impl Fn(&str) -> Option<f64>,
) -> Vec<(&'static str, &'a PortRow)> {
    let open: Vec<&PortRow> = rows
        .iter()
        .filter(|row| {
            !row.installed
                && !row.taken_down
                && !shown.is_some_and(|id| row.id.eq_ignore_ascii_case(id))
                && row
                    .recipe
                    .as_ref()
                    .is_some_and(|recipe| !recipe.source.kind.eq_ignore_ascii_case("manual"))
                && !(cfg!(target_os = "windows") && row.linux_only())
                && vl_services::score::other_system(row).is_none()
        })
        .collect();
    let mut picks: Vec<(&'static str, &PortRow)> = Vec::with_capacity(3);
    let mut add = |reason: &'static str, value: &dyn Fn(&PortRow) -> f64| {
        let best = open
            .iter()
            .copied()
            .filter(|row| value(row) > 0.0 && !picks.iter().any(|(_, pick)| pick.id == row.id))
            .max_by(|a, b| value(a).total_cmp(&value(b)));
        if let Some(row) = best {
            picks.push((reason, row));
        }
    };
    add("Fits your PC best", &|row| {
        f64::from(row.score.unwrap_or(0))
    });
    add("Rated highest by players", &|row| {
        verdict(&row.id).unwrap_or(0.0)
    });
    add("Furthest along", &|row| row.percent);
    picks
}

/// How much was played in the last seven days, one bar for each.
pub(in crate::ui) fn week_body(app: &LauncherApp, height: f32, p: &Palette) -> Div {
    let now = vl_services::store::now_unix();
    let days = sessions::play_buckets(&app.sessions.reports, now, 7, 1);
    let total: f64 = days.iter().map(|day| day.seconds).sum();
    let runs: usize = days.iter().map(|day| day.runs).sum();
    let streak = sessions::streak_days(&app.sessions.reports, now);
    let line = match (runs, streak) {
        (0, _) => "Play a port and your week shows up here.".to_owned(),
        (runs, 0 | 1) => format!("{runs} session{}", if runs == 1 { "" } else { "s" }),
        (runs, streak) => format!(
            "{runs} session{}, {streak} days in a row",
            if runs == 1 { "" } else { "s" }
        ),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(32.0))
                .line_height(px(40.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(if total > 0.0 {
                    sessions::duration_text(total)
                } else {
                    "0 min".to_owned()
                }),
        )
        .child(widgets::meta_text(line, p))
        .child(div().flex_1().min_h(px(12.0)))
        .child(super::sessions::play_bars(
            &days,
            (height - 96.0).max(48.0),
            p,
        ))
}

/// The part of a list row that opens the port, with whatever button the row has beside it.
fn list_row(
    id: SharedString,
    row: &PortRow,
    line: String,
    button: Option<AnyElement>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let open_id = row.id.clone();
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(format!("Open {} in Ports", row.name))
                .cursor_pointer()
                .flex_1()
                .min_w(px(0.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(
                    div()
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(row.name.clone()),
                )
                .child(widgets::meta_text(line, p).truncate())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.shell.open_port(&open_id);
                    cx.notify();
                }))
                .pad_focus_ring(10.0),
        )
        .children(button)
}

/// Every installed port but the one on top, each ready to start from here.
pub(in crate::ui) fn ports_body(
    app: &LauncherApp,
    height: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mine = other_ports(app);
    let fits = ((height / 56.0) as usize).clamp(1, PORT_BUTTONS.len());
    let mut list = div().w_full().flex().flex_col().gap(px(4.0));
    for (row, button_id) in mine.iter().take(fits).zip(PORT_BUTTONS) {
        let mut facts = vec![
            row.last_run_utc
                .as_deref()
                .map(ports::ago_text)
                .filter(|text| !text.is_empty())
                .map_or_else(
                    || "Not played yet".to_owned(),
                    |ago| format!("Played {ago}"),
                ),
        ];
        if row.playtime_seconds >= 60.0 {
            facts.push(format!(
                "{} in total",
                sessions::duration_text(row.playtime_seconds)
            ));
        }
        if let Some(live) = app.play.board_port(&row.id).filter(|port| port.playing > 0) {
            facts.push(format!("{} playing now", live.playing));
        }
        let button =
            super::ports::primary_for(app, button_id, row, None, (13.0, 16.0, 6.0, 116.0), p, cx);
        list = list.child(list_row(
            SharedString::from(format!("play-mine-{}", row.id)),
            row,
            facts.join("   ·   "),
            Some(button),
            p,
            cx,
        ));
    }
    if mine.is_empty() {
        return widgets::empty_note(
            "icons/ports.svg",
            "Other ports you install show up here, ready to start.",
            p,
        );
    }
    let left = mine.len().saturating_sub(fits);
    list.when(left > 0, |list| {
        list.child(
            widgets::meta_text(format!("{left} more in Ports"), p)
                .px(px(12.0))
                .pt(px(4.0)),
        )
    })
}

/// The installed ports besides the one on top.
pub(in crate::ui) fn other_ports(app: &LauncherApp) -> Vec<&PortRow> {
    my_ports(&app.ports.rows, shown_port(app).map(|row| row.id.as_str()))
}

pub(in crate::ui) fn worth_trying(app: &LauncherApp) -> Vec<(&'static str, &PortRow)> {
    let now = vl_services::store::now_unix();
    let shown = shown_port(app).map(|row| row.id.as_str());
    suggestions(&app.ports.rows, shown, |id| {
        app.play
            .community
            .week(&app.board_id(id), now)
            .filter(|week| week.count >= 5)
            .map(|week| week.verdict)
    })
}

pub(in crate::ui) fn try_body(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let picks = worth_trying(app);
    if picks.is_empty() {
        return meta(
            if app.ports.rows.is_empty() {
                "Suggestions appear once the list of ports arrives."
            } else {
                "You have every port that can be installed from here."
            },
            11.0,
            p,
        );
    }
    let mut list = div().w_full().flex().flex_col().gap(px(4.0));
    for (reason, row) in picks {
        let line = match row.score {
            Some(score) if score > 0 => format!("{reason}   ·   fit {score}"),
            _ => reason.to_owned(),
        };
        list = list.child(list_row(
            SharedString::from(format!("play-try-{}", row.id)),
            row,
            line,
            None,
            p,
            cx,
        ));
    }
    list
}

pub(in crate::ui) fn shown_port(app: &LauncherApp) -> Option<&PortRow> {
    let settings = &app.snapshot.settings;
    top_port(
        &app.ports.rows,
        settings.favorite_port(),
        &settings.recent_ports(),
    )
}

/// The port on top of the page: the pinned one, else the last played, else the installed or listed
/// one that fits best.
fn top_port<'a>(rows: &'a [PortRow], pinned: Option<&str>, recent: &[&str]) -> Option<&'a PortRow> {
    let find = |id: &str| rows.iter().find(|row| row.id.eq_ignore_ascii_case(id));
    let best = |installed: bool| {
        rows.iter()
            .filter(|row| row.installed || !(installed || row.taken_down))
            .max_by_key(|row| row.score.unwrap_or(0))
    };
    pinned
        .and_then(find)
        .filter(|row| row.installed)
        .or_else(|| recent.iter().find_map(|id| find(id)))
        .or_else(|| best(true))
        .or_else(|| best(false))
}

/// The port on top with its Play button.
pub(in crate::ui) fn continue_body(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let cached = &app.play;
    let recent = app.snapshot.settings.recent_ports();
    let play_row = shown_port(app);
    let play_id = play_row.map(|row| row.id.as_str());

    let cache_matches = !cached.title.is_empty()
        // Kept words are for before the list has arrived; a port that is here speaks for itself.
        && play_id.is_none();

    let (eyebrow, title, status, hint, button_label, board, last, time, repo_visible) =
        if cache_matches {
            (
                cached.eyebrow.clone(),
                cached.title.clone(),
                cached.status.clone(),
                cached.hint.clone(),
                cached.button.clone(),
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
            let is_pinned = app
                .snapshot
                .settings
                .favorite_port()
                .is_some_and(|id| id.eq_ignore_ascii_case(&row.id));
            let eyebrow = if is_pinned {
                "PINNED"
            } else if is_recent {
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
                sessions::duration_text(row.playtime_seconds)
            } else {
                "—".to_owned()
            };
            (
                eyebrow.to_owned(),
                title,
                status,
                hint.to_owned(),
                button,
                cached
                    .community
                    .week(&app.board_id(&row.id), vl_services::store::now_unix())
                    .map_or_else(|| "—".to_owned(), |week| format!("{:.1} / 5", week.verdict)),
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
                false,
            )
        };

    let click_port = play_row.map(|row| row.id.clone());
    let primary = play_row.map(|row| app.port_primary_state(row));
    let can_launch = primary
        .as_ref()
        .is_some_and(|state| state.does == PrimaryDoes::Launch);
    let play_button = match (play_row, primary) {
        (Some(row), Some(state)) => {
            // Play and Install name the port here; every other state speaks for itself.
            let named = state.enabled
                && (can_launch || state.label == "Install" && state.does == PrimaryDoes::Install);
            super::ports::primary_for(
                app,
                "play-now",
                row,
                named.then_some(button_label),
                (15.0, 28.0, 11.0, 190.0),
                p,
                cx,
            )
        }
        _ => app.primary_button_ext(
            "play-now",
            "Open Ports",
            Some("icons/ports.svg"),
            p,
            15.0,
            28.0,
            11.0,
            Some(190.0),
            PrimaryAction::ShowPorts,
            cx,
        ),
    };

    let play_menu_open = play_id.is_some() && app.launch_menu.as_deref() == play_id;
    let mut play_group = div().relative().flex().items_center().child(play_button);
    if let Some(row) = play_row
        && can_launch
        && !row.mac_only()
    {
        let toggle_id = row.id.clone();
        let out_id = row.id.clone();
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
                .w(px(30.0))
                .min_h(px(44.0))
                .rounded(px(10.0))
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
                .hover(|style| style.border_color(rgb(p.muted)).bg(rgb(p.panel)))
                .active(|style| style.opacity(0.75))
                .child(
                    gpui::svg()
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
    let mut button_row = div()
        .relative()
        .mt(px(24.0))
        .flex()
        .items_center()
        .child(play_group);
    // A Mac port has its options in its own app.
    if let Some(row) = play_row.filter(|row| row.installed && !row.mac_only()) {
        let options_id = row.id.clone();
        button_row = button_row.child(
            div().ml(px(8.0)).child(
                widgets::secondary_icon_button("play-options", "icons/sliders.svg", "Options", p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.launch_menu = None;
                        this.search_target = None;
                        this.open_options(&options_id, cx);
                        cx.notify();
                    }))
                    .pad_focus(),
            ),
        );
    }
    if repo_visible {
        let repo_port = click_port.clone();
        button_row = button_row.child(
            div().ml(px(8.0)).child(
                widgets::secondary_icon_button("play-github", "icons/github.svg", "GitHub", p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(port) = &repo_port {
                            this.open_repo(port, cx);
                        }
                    }))
                    .pad_focus(),
            ),
        );
    }
    if play_menu_open
        && let Some(row) = play_row
        && row.installed
    {
        button_row = button_row.child(gpui::deferred(super::ports::launch_dropdown(
            &row.id, p, cx,
        )));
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
        if app
            .ports
            .installed_only
            .contains(&row.id.trim().to_lowercase())
        {
            eyebrow_row = eyebrow_row.child(super::ports::local_badge(row, p));
        } else {
            eyebrow_row = eyebrow_row.child(super::ports::portwatch_badge(
                SharedString::from(format!("portwatch-play-{}", row.id)),
                p,
            ));
        }
        if let Some(chip) = super::ports::linux_badge(row, p) {
            eyebrow_row = eyebrow_row.child(chip);
        }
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
                .text_size(px(32.0))
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(title),
        )
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(13.0))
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

    let live = play_id
        .and_then(|id| cached.board_port(id))
        .map_or_else(|| "\u{2014}".to_owned(), |port| port.playing.to_string());
    let stats = div()
        .w_full()
        .mt(px(24.0))
        .pt(px(16.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .flex()
        .gap(px(16.0))
        .children(
            play_row
                .and_then(|row| row.save_story.as_ref())
                .map(|(text, _, _)| stat_value(text.clone(), "YOUR STORY", p)),
        )
        .children(
            [
                (last, "LAST PLAYED"),
                (time, "TIME PLAYED"),
                (live, "PLAYING NOW"),
                (board, "RATING THIS WEEK"),
            ]
            .map(|(value, label)| stat_value(value, label, p)),
        );
    let score = play_row
        .filter(|row| row.has_build())
        .and_then(|row| row.score);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_start()
                .child(left)
                .child(super::super::art::fit_gauge(score, 104.0, p).ml(px(24.0))),
        )
        .child(div().flex_1())
        .child(stats)
}

/// Players online and in a game over the last two days.
pub(in crate::ui) fn board_body(
    app: &LauncherApp,
    height: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let (activity_line, chart) = if let Some(activity) = &app.play.activity {
        (
            format!(
                "{} online   ·   {} playing   ·   peak {}",
                activity.online_now, activity.playing_now, activity.peak
            ),
            activity_chart(activity, (height - 68.0).max(80.0), p),
        )
    } else {
        (
            if app.tasks.contains_key("bg:play-refresh") {
                String::new()
            } else {
                "The board cannot be reached right now".to_owned()
            },
            div()
                .w_full()
                .h(px(104.0))
                .flex()
                .items_center()
                .justify_center()
                .when(app.tasks.contains_key("bg:play-refresh"), |this| {
                    this.items_end().gap(px(8.0)).children(
                        [38.0, 62.0, 50.0, 84.0, 70.0, 96.0, 58.0, 76.0, 44.0]
                            .into_iter()
                            .enumerate()
                            .map(|(index, height)| {
                                widgets::skeleton(
                                    format!("play-board-loading-{index}"),
                                    36.0,
                                    height,
                                    p,
                                )
                            }),
                    )
                })
                .when(!app.tasks.contains_key("bg:play-refresh"), |this| {
                    this.child(
                        widgets::secondary_icon_button(
                            "play-board-retry",
                            "icons/refresh.svg",
                            "Try again",
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_play_live(cx)))
                        .pad_focus(),
                    )
                })
                .into_any_element(),
        )
    };
    let legend = div()
        .mb(px(8.0))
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
                        .bg(rgb(widgets::chart_ink(p)))
                        .mr(px(4.0)),
                )
                .child(meta("Online", 11.0, p))
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(2.0))
                        .ml(px(12.0))
                        .mr(px(4.0))
                        .bg(rgb(p.chart_pink)),
                )
                .child(meta("Playing", 11.0, p)),
        )
        .child(meta(activity_line, 11.0, p));
    div().w_full().child(legend).child(chart)
}

pub(in crate::ui) fn trending_body(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mut trend_rows = div().w_full().flex().flex_col();
    if app.play.trending.is_empty() && app.tasks.contains_key("bg:play-refresh") {
        trend_rows = trend_rows.child(widgets::skeleton_rows("trend-loading", 3, 24.0, p));
    } else if app.play.trending.is_empty() {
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
                    .py(px(4.0))
                    .mb(px(4.0))
                    .rounded(px(10.0))
                    .hover(|style| style.bg(rgb(p.panel2)))
                    .child(
                        div()
                            .text_size(px(13.0))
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
                    }))
                    .pad_focus(),
            );
        }
    }
    trend_rows
}

/// The news of the launcher itself.
pub(in crate::ui) fn releases_body(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    if app.play.releases.is_empty() {
        return widgets::meta_text("The news appear once the launcher has read them.", p);
    }
    let mut list = div().w_full().flex().flex_col();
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
            .py(px(4.0))
            .rounded(px(10.0))
            .hover(|style| style.bg(rgb(p.panel2)))
            .child(
                div()
                    .flex_none()
                    .mr(px(12.0))
                    .font_family(super::super::fonts::mono())
                    .text_size(px(11.0))
                    .text_color(rgb(p.text))
                    .child(tag.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .ml(px(8.0))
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
            }))
            .pad_focus();
        let mut note_row = div().mb(px(4.0)).flex().flex_col().child(head);
        if expanded {
            let body_text = strip_release_body(body);
            if !body_text.is_empty() {
                note_row = note_row.child(
                    div()
                        .mt(px(4.0))
                        .mx(px(4.0))
                        .mb(px(8.0))
                        .text_size(px(13.0))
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
                    .mx(px(4.0))
                    .mb(px(4.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .hover(|style| style.opacity(0.8))
                    .child("Open on GitHub ↗")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Err(error) = vl_platform::open_url(&release_url) {
                            this.show_info("Could not open the release", error);
                            cx.notify();
                        }
                    }))
                    .pad_focus(),
            );
        }
        list = list.child(note_row);
    }
    list
}

/// The colours behind the page.
pub(in crate::ui) fn glows(p: &Palette) -> [gpui::Img; 3] {
    [Glow::PlayViolet, Glow::PlayPink, Glow::PlayAmber].map(|glow| widgets::glow(p, glow))
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let layout = vl_services::layout::current(&app.snapshot.settings, &Target::Play);
    let width = super::super::panels::width(app, Page::Play);
    let grid = super::super::panels::grid(
        app,
        Page::Play,
        &layout,
        width,
        shown_port(app),
        &format!("play-{}", app.page_anim_seq.get()),
        p,
        cx,
    );
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .children(glows(p))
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
                        .px(px(44.0))
                        // Below the button to arrange the page.
                        .pt(px(56.0))
                        .pb(px(24.0))
                        .child(div().w_full().max_w(px(1180.0)).child(grid)),
                ),
        )
        .child(super::super::panels::customize_gear(Page::Play, p, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str, installed: bool, score: i32, percent: f64, last: Option<&str>) -> PortRow {
        PortRow {
            id: id.to_owned(),
            name: id.to_owned(),
            installed,
            score: Some(score),
            percent,
            last_run_utc: last.map(str::to_owned),
            recipe: Some(vl_core::recipe::Recipe::default()),
            ..PortRow::default()
        }
    }

    #[test]
    fn a_pinned_port_is_on_top_until_it_is_uninstalled() {
        let mut rows = [
            port("best", true, 99, 1.0, None),
            port("pinned", true, 1, 1.0, None),
            port("recent", true, 1, 1.0, Some("2026-12-24T10:00:00Z")),
        ];
        let top = |rows: &[PortRow], pin, recent: &[&str]| {
            top_port(rows, pin, recent).map(|row| row.id.clone())
        };
        assert_eq!(top(&rows, Some("PINNED"), &["recent"]).unwrap(), "pinned");
        assert_eq!(top(&rows, None, &["recent"]).unwrap(), "recent");
        assert_eq!(top(&rows, None, &[]).unwrap(), "best");
        rows[1].installed = false;
        assert_eq!(top(&rows, Some("pinned"), &["recent"]).unwrap(), "recent");
    }

    #[test]
    fn my_ports_start_with_the_last_played_and_leave_out_the_one_on_top() {
        let rows = [
            port("never", true, 1, 1.0, None),
            port("old", true, 1, 1.0, Some("2026-12-01T10:00:00Z")),
            port("new", true, 1, 1.0, Some("2026-12-20T10:00:00Z")),
            port("top", true, 1, 1.0, Some("2026-12-24T10:00:00Z")),
            port("absent", false, 99, 99.0, None),
        ];
        let ids: Vec<&str> = my_ports(&rows, Some("TOP"))
            .iter()
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(ids, ["new", "old", "never"]);
    }

    #[cfg(not(target_os = "macos"))] // There, only Mac ports get a score.
    #[test]
    fn suggestions_name_each_port_once_and_never_one_that_is_installed() {
        let rows = [
            port("mine", true, 100, 100.0, None),
            port("fit", false, 95, 98.0, None),
            port("far", false, 40, 97.0, None),
            port("liked", false, 30, 20.0, None),
        ];
        let picks = suggestions(&rows, None, |id| (id == "liked").then_some(4.8));
        let ids: Vec<&str> = picks.iter().map(|(_, row)| row.id.as_str()).collect();
        assert_eq!(ids, ["fit", "liked", "far"]);
        assert!(suggestions(&rows[..1], None, |_| None).is_empty());
    }
}
