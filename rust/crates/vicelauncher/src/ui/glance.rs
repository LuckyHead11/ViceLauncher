//! What the cards of the layout editor show: the real figures of each panel, in small.

use crate::ui::language::ParentElement;
use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{Div, FontWeight, PathBuilder, canvas, div, point, px, relative, rgb};
use vl_core::count_text;
use vl_services::layout::{self, Page, Panel};
use vl_services::ports::{PortRow, ago_text};
use vl_services::sessions::{self, SessionReport, duration_text};

use super::app::LauncherApp;
use super::language::as_is;
use super::pages::{play, ports, sessions as stats};
use super::palette::Palette;
use super::widgets;

/// The most points a small line is drawn from.
const POINTS: usize = 60;

pub(super) enum Glance {
    /// The port on top: its name and when it was played.
    Play(String, String),
    /// Large values with what they are.
    Figures(Vec<(String, &'static str)>),
    /// Names with a value and a share of the longest bar.
    Bars(Names, Vec<(String, String, f32)>),
    /// A bar for each day, and what they come to.
    Days(String, Vec<f32>),
    /// What a line says, and its points.
    Line(String, Vec<f32>),
    Rows(Names, Vec<(String, String)>),
    Words(String),
    /// There is nothing to show yet, and why.
    Empty(&'static str),
}

/// Whether the names are the launcher's words, or those of ports and mods.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Names {
    Ours,
    Theirs,
}
use Names::{Ours, Theirs};

/// Every panel of a page, read once: the editor draws them again with each move of the pointer.
pub(super) fn all(
    app: &LauncherApp,
    page: Page,
    row: Option<&PortRow>,
) -> HashMap<&'static str, Glance> {
    layout::PANELS
        .iter()
        .filter(|panel| panel.on(page))
        .map(|panel| (panel.id, read(app, page, panel, row)))
        .collect()
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn played(row: &PortRow) -> String {
    row.last_run_utc
        .as_deref()
        .map(ago_text)
        .filter(|text| !text.is_empty())
        .map_or_else(
            || "Not played yet".to_owned(),
            |ago| format!("Played {ago}"),
        )
}

/// `rows`, or why there are none.
fn filled<T>(rows: Vec<T>, make: impl FnOnce(Vec<T>) -> Glance, empty: &'static str) -> Glance {
    if rows.is_empty() {
        Glance::Empty(empty)
    } else {
        make(rows)
    }
}

/// Fewer points, each the middle of the ones it stands for.
fn thin(points: &[f64]) -> Vec<f32> {
    let each = points.len().div_ceil(POINTS).max(1);
    points
        .chunks(each)
        .map(|part| (part.iter().sum::<f64>() / part.len() as f64) as f32)
        .collect()
}

fn read(app: &LauncherApp, page: Page, panel: &Panel, row: Option<&PortRow>) -> Glance {
    let now = vl_services::store::now_unix();
    let all = &app.sessions.reports;
    let community = &app.play.community;
    let names = |id: &str| super::port_screen::port_name(app, id);
    match panel.id {
        "week" => {
            let days = sessions::play_buckets(all, now, 7, 1);
            let total: f64 = days.iter().map(|day| day.seconds).sum();
            return Glance::Days(
                duration_text(total),
                days.iter().map(|day| day.seconds as f32).collect(),
            );
        }
        "try" => {
            let picks = play::worth_trying(app);
            return filled(
                picks
                    .into_iter()
                    .map(|(reason, row)| (row.name.clone(), reason.to_owned()))
                    .collect(),
                |rows| Glance::Rows(Theirs, rows),
                "You have every port that can be installed from here.",
            );
        }
        "trending" => {
            let rows = app
                .play
                .trending
                .iter()
                .map(|trend| {
                    let known = app.ports.find(&trend.id).is_some() || trend.name.is_empty();
                    let name = if known {
                        names(&trend.id)
                    } else {
                        trend.name.clone()
                    };
                    (name, format!("+{}", trend.delta))
                })
                .collect();
            return filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "No port is gaining players over the last day.",
            );
        }
        "board" => {
            return match &app.play.activity {
                Some(activity) => Glance::Line(
                    format!("{} online", activity.online_now),
                    thin(&activity.online),
                ),
                None => Glance::Empty("The board cannot be reached right now"),
            };
        }
        "releases" => {
            let rows = app
                .play
                .releases
                .iter()
                .map(|release| (release.name.clone(), release.date.clone()))
                .collect();
            return filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "The news appear once the launcher has read them.",
            );
        }
        "totals" => {
            let sum = sessions::summary(all);
            return Glance::Figures(vec![
                (sum.runs.to_string(), "Sessions"),
                (duration_text(sum.total_seconds), "Time played"),
                (sum.ports.to_string(), "Ports"),
                (stats::fps_text(sum.avg_fps), "Average"),
                (sessions::streak_days(all, now).to_string(), "Days in a row"),
            ]);
        }
        "most" => {
            let mut groups = sessions::port_groups(all);
            groups.sort_by(|a, b| b.played_seconds.total_cmp(&a.played_seconds));
            let longest = groups
                .first()
                .map_or(1.0, |group| group.played_seconds.max(1.0));
            let bars = groups
                .into_iter()
                .map(|group| {
                    let share = (group.played_seconds / longest) as f32;
                    (group.name, duration_text(group.played_seconds), share)
                })
                .collect();
            return filled(
                bars,
                |bars| Glance::Bars(Theirs, bars),
                "Your sessions show up here.",
            );
        }
        "stories" => {
            let mut bars: Vec<_> = app
                .ports
                .rows
                .iter()
                .filter_map(|row| {
                    let (text, progress, _) = row.save_story.as_ref()?;
                    Some((row.name.clone(), text.clone(), (*progress / 100.0) as f32))
                })
                .collect();
            bars.sort_by(|a, b| b.2.total_cmp(&a.2));
            return filled(
                bars,
                |bars| Glance::Bars(Theirs, bars),
                "How far you are shows up here after your first save.",
            );
        }
        "ports" => {
            let rows = play::other_ports(app)
                .into_iter()
                .map(|row| (row.name.clone(), played(row)))
                .collect();
            return filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "Install another port, and it shows up here.",
            );
        }
        "updates" => {
            let rows = app
                .ports
                .rows
                .iter()
                .filter(|row| app.port_needs_update(row))
                .map(|row| (row.name.clone(), "Update".to_owned()))
                .collect();
            return filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "All your ports are up to date.",
            );
        }
        "pc" => {
            let rig = &app.ports.rig;
            let mut rows = Vec::new();
            if !rig.gpu_name.trim().is_empty() {
                rows.push(("Graphics card".to_owned(), rig.gpu_name.trim().to_owned()));
            }
            // A Mac has one memory for everything.
            if rig.vram_gb > 0 && !vl_services::mac::ON_MAC {
                rows.push(("Video memory".to_owned(), format!("{} GB", rig.vram_gb)));
            }
            if rig.ram_gb > 0 {
                rows.push(("Memory".to_owned(), format!("{} GB", rig.ram_gb)));
            }
            return filled(
                rows,
                |rows| Glance::Rows(Ours, rows),
                "Unknown graphics card",
            );
        }
        "pads" => {
            let rows = app
                .controllers_view
                .devices
                .iter()
                .map(|device| {
                    let value = match device.state.battery {
                        Some(level) => format!("{level}% battery"),
                        None => device.connection.clone(),
                    };
                    (device.name.clone(), value)
                })
                .collect();
            return filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "No controller is connected.",
            );
        }
        "reviews" if page == Page::Play => {
            let rows = community
                .newest(8)
                .into_iter()
                .map(|review| (names(&review.port), format!("{} / 5", review.verdict)))
                .collect();
            return filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "Reviews show up here once the Vice Board has answered.",
            );
        }
        _ => {}
    }
    let Some(row) = row else {
        return Glance::Empty("This fills up once the list of ports arrives.");
    };
    let mut runs: Vec<&SessionReport> = all
        .iter()
        .filter(|report| {
            // On the Play page, sessions are those of every port.
            (page == Page::Play && matches!(panel.id, "last_session" | "sessions"))
                || report.port_id.eq_ignore_ascii_case(&row.id)
        })
        .collect();
    runs.sort_by(|a, b| b.started.total_cmp(&a.started));
    let board = app.board_id(&row.id);
    let watch = &row.watch;
    match panel.id {
        "continue" => Glance::Play(row.name.clone(), played(row)),
        "last_session" => match runs.first() {
            Some(run) => {
                let fps: Vec<f64> = run
                    .samples
                    .iter()
                    .map(|sample| sample.fps)
                    .filter(|fps| fps.is_finite())
                    .collect();
                Glance::Line(stats::fps_text(run.avg_fps), thin(&fps))
            }
            None => Glance::Empty("Play it once, and the FPS of your session show up here."),
        },
        "speed" => {
            let fps: Vec<f64> = runs
                .iter()
                .rev()
                .map(|run| run.avg_fps)
                .filter(|fps| *fps > 0.0)
                .collect();
            match fps.last() {
                Some(last) if fps.len() > 1 => Glance::Line(stats::fps_text(*last), thin(&fps)),
                _ => Glance::Empty(
                    "After two measured sessions, you see here whether it gets faster.",
                ),
            }
        }
        "own" => {
            let own: Vec<_> = runs.iter().map(|run| (*run).clone()).collect();
            let group = sessions::port_groups(&own)
                .into_iter()
                .next()
                .filter(|group| group.avg_fps > 0.0);
            let Some(group) = group else {
                return Glance::Empty(
                    "Your own numbers show up after your first measured session.",
                );
            };
            let mut figures = vec![(stats::fps_text(group.avg_fps), "Average")];
            if group.low1_fps > 0.0 {
                figures.push((stats::fps_text(group.low1_fps), "1% low"));
            }
            if let Some(share) = group.stutter {
                figures.push((format!("{:.1}%", share * 100.0), "Time with stutters"));
            }
            if let Some(score) = group.score {
                figures.push((score.to_string(), "Your score"));
            }
            Glance::Figures(figures)
        }
        "sessions" => {
            let rows = runs
                .iter()
                .take(12)
                .map(|run| {
                    let name = if page == Page::Play {
                        &run.port_name
                    } else {
                        &run.started_text
                    };
                    (name.clone(), stats::fps_text(run.avg_fps))
                })
                .collect();
            filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "Your sessions show up here.",
            )
        }
        "time" => {
            let own: Vec<_> = runs.iter().map(|run| (*run).clone()).collect();
            Glance::Days(
                duration_text(row.playtime_seconds),
                sessions::play_buckets(&own, now, 14, 1)
                    .iter()
                    .map(|day| day.seconds as f32)
                    .collect(),
            )
        }
        "measured" => {
            let known = |value: f64, text: String| {
                if value > 0.0 {
                    text
                } else {
                    "\u{2014}".to_owned()
                }
            };
            Glance::Figures(vec![
                (
                    known(row.fit().into(), row.score.unwrap_or(0).to_string()),
                    "Fit",
                ),
                (
                    known(row.percent, format!("{:.0}%", row.percent)),
                    "Progress",
                ),
                (stats::fps_text(row.fps), "Speed"),
                (
                    known(row.graphics.into(), format!("{}%", row.graphics)),
                    "Graphics",
                ),
            ])
        }
        "needs" => {
            let rig = &app.ports.rig;
            let bars = [
                ("Video memory", row.vram_gb, rig.vram_gb),
                ("Memory", row.ram_gb, rig.ram_gb),
            ]
            .into_iter()
            .filter(|&(_, need, have)| need > 0.0 && have > 0)
            .map(|(name, need, have)| {
                (
                    name.to_owned(),
                    format!("{need:.1} of {have} GB"),
                    (need / f64::from(have)) as f32,
                )
            })
            .collect();
            filled(
                bars,
                |bars| Glance::Bars(Ours, bars),
                "Nobody has measured yet how much memory it needs.",
            )
        }
        "tests" if watch.reports > 0 => {
            let mut figures = vec![
                (watch.testers.to_string(), "Testers"),
                (watch.reports.to_string(), "Reports"),
            ];
            if let Some(works) = watch.works {
                figures.push((percent(works), "Say it works"));
            }
            if let Some(crashes) = watch.crashes_per_hour {
                figures.push((format!("{crashes:.1}"), "Crashes per hour"));
            }
            Glance::Figures(figures)
        }
        "tests" => Glance::Empty("Nobody has tested it for PortWatch yet."),
        "reach" => Glance::Bars(
            Ours,
            [
                ("Loads the game", row.loads),
                ("Starts up", row.boots),
                ("Reaches the menu", row.menu),
                ("Opens the world", row.world),
                ("Can be played", row.playable),
                ("Story", row.story),
            ]
            .map(|(name, share)| (name.to_owned(), percent(share), share as f32))
            .into(),
        ),
        "looks" => {
            let bars = watch
                .features
                .iter()
                .map(|(id, share)| {
                    let name = super::reviews::label_of(&super::panels::FEATURES, id);
                    (name, percent(*share), *share as f32)
                })
                .collect();
            filled(
                bars,
                |bars| Glance::Bars(Ours, bars),
                "Nobody has rated the picture yet.",
            )
        }
        "groups" | "cards" => {
            let speeds: Vec<(String, f64)> = if panel.id == "groups" {
                let speeds = watch.speeds.iter();
                speeds.map(|(name, fps, _)| (name.clone(), *fps)).collect()
            } else {
                let cards = community.cards(&board).into_iter();
                cards.map(|(name, fps, _)| (name, fps)).collect()
            };
            let most = speeds.iter().map(|speed| speed.1).fold(1.0, f64::max);
            let bars = speeds
                .into_iter()
                .map(|(name, fps)| (name, stats::fps_text(fps), (fps / most) as f32))
                .collect();
            filled(
                bars,
                |bars| Glance::Bars(Theirs, bars),
                "Nobody has measured its speed yet.",
            )
        }
        "project" => {
            let mut rows = Vec::new();
            if watch.stars > 0 {
                rows.push(("GitHub stars".to_owned(), watch.stars.to_string()));
                rows.push(("Forks".to_owned(), watch.forks.to_string()));
            }
            let changed = ago_text(&watch.pushed_at);
            if !changed.is_empty() {
                rows.push(("Last change".to_owned(), changed));
            }
            if !watch.proven_on.is_empty() {
                rows.push(("Also runs".to_owned(), watch.proven_on.clone()));
            }
            filled(
                rows,
                |rows| Glance::Rows(Ours, rows),
                "PortWatch knows nothing about the project yet.",
            )
        }
        "players" => match community.week(&board, now) {
            Some(week) => Glance::Bars(
                Theirs,
                std::iter::once((
                    format!("{:.1} / 5", week.verdict),
                    count_text(week.count, "review"),
                    (week.verdict / 5.0) as f32,
                ))
                .chain((1..=5).rev().map(|stars| {
                    let count = week.stars[stars - 1];
                    (
                        format!("{stars} \u{2605}"),
                        count.to_string(),
                        count as f32 / week.count.max(1) as f32,
                    )
                }))
                .collect(),
            ),
            None => {
                Glance::Empty("No reviews this week. A rating counts the last seven days only.")
            }
        },
        "typical" => {
            let typical = community
                .typical(&board, app.ports.rig.gpu_name.trim(), now)
                .and_then(|typical| {
                    let fps = typical
                        .fps
                        .filter(|fps| fps.count >= vl_services::community::ENOUGH)?;
                    Some((typical, fps))
                });
            let Some((typical, fps)) = typical else {
                return Glance::Empty(
                    "Too few players with a card like yours have shared their speed.",
                );
            };
            let mut figures = vec![
                (stats::fps_text(fps.middle), "Average"),
                (format!("{:.0} to {:.0}", fps.low, fps.high), "Usual range"),
            ];
            if let Some(low) = typical.low1 {
                figures.push((stats::fps_text(low), "1% low"));
            }
            Glance::Figures(figures)
        }
        "reviews" => {
            let rows = community
                .reviews_of(&board)
                .into_iter()
                .take(12)
                .map(|review| {
                    let card = review.gpu.trim();
                    let card = if card.is_empty() { &review.os } else { card };
                    (card.to_owned(), format!("{} / 5", review.verdict))
                })
                .collect();
            filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "Nobody has reviewed this port yet.",
            )
        }
        "live" => match app.play.board_port(&board) {
            Some(port) => Glance::Figures(vec![(
                port.playing.to_string(),
                if port.playing == 1 {
                    "person in the port"
                } else {
                    "people in the port"
                },
            )]),
            None => Glance::Empty("The Vice Board has not counted this port yet."),
        },
        "problems" => {
            let mut rows: Vec<(String, usize)> = super::review::ISSUES
                .iter()
                .map(|(id, label)| {
                    let reviews = community.reviews_of(&board);
                    let named = reviews
                        .iter()
                        .filter(|review| review.issues.iter().any(|issue| issue == id));
                    ((*label).to_owned(), named.count())
                })
                .filter(|(_, count)| *count > 0)
                .collect();
            rows.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            let rows = rows
                .into_iter()
                .map(|(label, count)| (label, count_text(count, "review")))
                .collect();
            filled(
                rows,
                |rows| Glance::Rows(Ours, rows),
                "Nobody has named a problem yet.",
            )
        }
        "about" => {
            let text = ports::summary_of(row);
            if text.is_empty() {
                Glance::Empty(panel.about)
            } else {
                Glance::Words(text)
            }
        }
        "copy" => {
            let short = |text: &str| vl_services::updater::short(text);
            let info = app
                .port_updates
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(&row.id))
                .map(|(_, info)| info)
                .filter(|info| !info.latest.trim().is_empty());
            Glance::Rows(
                Ours,
                vec![
                    (
                        "Installed".to_owned(),
                        if row.installed_ref.trim().is_empty() {
                            "\u{2014}".to_owned()
                        } else {
                            short(&row.installed_ref)
                        },
                    ),
                    (
                        "Newest".to_owned(),
                        info.map_or_else(
                            || "not checked yet".to_owned(),
                            |info| short(&info.latest),
                        ),
                    ),
                    (
                        "Time played".to_owned(),
                        duration_text(row.playtime_seconds),
                    ),
                    ("Starts".to_owned(), row.runs.to_string()),
                ],
            )
        }
        "news" => {
            let info = app
                .port_updates
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(&row.id))
                .map(|(_, info)| info.notes.trim())
                .filter(|notes| !notes.is_empty());
            match info {
                Some(notes) => Glance::Words(
                    notes
                        .lines()
                        .map(|line| line.trim_matches(|ch: char| "#*-_ ".contains(ch)))
                        .filter(|line| !line.is_empty())
                        .take(12)
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                None => Glance::Empty("The notes show up after a check for updates."),
            }
        }
        "options" => {
            let Some(recipe) = &row.recipe else {
                return Glance::Empty("This port has no options here.");
            };
            let (root, settings) = (&app.snapshot.local_root, &app.snapshot.settings);
            let options = vl_services::store::load_options(root, settings, &row.id);
            let flags = vl_services::store::effective_flags(root, settings, &row.id, recipe);
            let changed = flags
                .iter()
                .filter(|flag| super::options::is_changed(&options, flag.key.trim()))
                .count();
            Glance::Figures(vec![
                (flags.len().to_string(), "Options"),
                (changed.to_string(), "Changed"),
            ])
        }
        "saves" => match &row.save_story {
            Some((text, progress, _)) => Glance::Bars(
                Ours,
                vec![("Story".to_owned(), text.clone(), (*progress / 100.0) as f32)],
            ),
            None => Glance::Empty("No story progress in your saves yet."),
        },
        "mods" => {
            let rows = app
                .mods
                .on_port(&row.id)
                .map(|entry| {
                    let state = if entry.off { "Off" } else { "On" };
                    (entry.name.clone(), state.to_owned())
                })
                .collect();
            filled(
                rows,
                |rows| Glance::Rows(Theirs, rows),
                "No mods on this port.",
            )
        }
        "compare" => {
            let other = app
                .compare_with
                .as_deref()
                .and_then(|id| app.ports.find(id));
            let mut rows = vec![(row.name.clone(), stats::fps_text(row.fps))];
            rows.extend(other.map(|other| (other.name.clone(), stats::fps_text(other.fps))));
            Glance::Rows(Theirs, rows)
        }
        // Not reached: a test holds that every panel is read above.
        _ => Glance::Empty(panel.about),
    }
}

/// How many entries of this height fit, and at least one.
fn fits(height: f32, each: f32) -> usize {
    ((height / each) as usize).max(1)
}

fn name(text: &str, names: Names, p: &Palette) -> Div {
    let el = div()
        .flex_1()
        .min_w(px(0.0))
        .truncate()
        .text_color(rgb(p.text));
    match names {
        Ours => el.child(text.to_owned()),
        Theirs => el.child(as_is(text.to_owned())),
    }
}

fn head(text: &str, p: &Palette) -> Div {
    div()
        .flex_none()
        .truncate()
        .text_size(px(16.0))
        .line_height(px(20.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .child(text.to_owned())
}

/// Draws it into `height` pixels.
pub(super) fn draw(glance: &Glance, height: f32, p: &Palette) -> Div {
    let area = div()
        .w_full()
        .h(px(height.max(0.0)))
        .overflow_hidden()
        .text_size(px(11.0))
        .line_height(px(16.0));
    let ink = widgets::chart_ink(p);
    match glance {
        Glance::Play(title, status) => area
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(8.0))
            .child(
                div()
                    .truncate()
                    .text_size(px(24.0))
                    .line_height(px(28.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(as_is(title.clone())),
            )
            .child(widgets::meta_text(status.clone(), p).truncate())
            .child(
                div()
                    .flex()
                    .w(px(88.0))
                    .h(px(26.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .bg(rgb(p.accent))
                    .text_color(rgb(p.accent_text))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Play"),
            ),
        Glance::Figures(figures) => area
            .flex()
            .flex_wrap()
            .gap_x(px(16.0))
            .gap_y(px(4.0))
            .children(figures.iter().map(|(value, label)| {
                div()
                    .flex_1()
                    .min_w(px(64.0))
                    .child(head(value, p))
                    .child(div().truncate().text_color(rgb(p.muted)).child(*label))
            })),
        Glance::Bars(names, bars) => area.flex().flex_col().gap(px(6.0)).children(
            bars.iter()
                .take(fits(height + 6.0, 28.0))
                .map(|(label, value, share)| {
                    div()
                        .flex_none()
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(name(label, *names, p))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(rgb(p.muted))
                                        .child(value.clone()),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(2.0))
                                .h(px(4.0))
                                .w_full()
                                .rounded(px(2.0))
                                .bg(rgb(p.panel2))
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(share.clamp(0.0, 1.0)))
                                        .rounded(px(2.0))
                                        .bg(rgb(ink)),
                                ),
                        )
                }),
        ),
        Glance::Days(total, days) => {
            let most = days.iter().copied().fold(0.0, f32::max);
            area.flex()
                .flex_col()
                .gap(px(8.0))
                .child(head(total, p))
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex()
                        .items_end()
                        .gap(px(4.0))
                        .children(days.iter().map(|seconds| {
                            let share = if most > 0.0 { seconds / most } else { 0.0 };
                            div()
                                .flex_1()
                                .min_h(px(3.0))
                                .h(relative(share))
                                .rounded(px(3.0))
                                .bg(rgb(if *seconds > 0.0 { ink } else { p.panel2 }))
                        })),
                )
        }
        Glance::Line(text, points) => area
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(head(text, p))
            .child(div().flex_1().min_h(px(0.0)).child(line(points, ink))),
        Glance::Rows(names, rows) => {
            area.flex()
                .flex_col()
                .children(rows.iter().take(fits(height, 20.0)).map(|(label, value)| {
                    div()
                        .flex_none()
                        .h(px(20.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(name(label, *names, p))
                        .child(
                            div()
                                .flex_none()
                                .max_w(relative(0.6))
                                .truncate()
                                .text_color(rgb(p.muted))
                                .child(value.clone()),
                        )
                }))
        }
        Glance::Words(text) => area.text_color(rgb(p.muted)).child(as_is(text.clone())),
        Glance::Empty(why) => area.text_color(rgb(p.muted)).child(*why),
    }
}

fn line(points: &[f32], ink: u32) -> impl IntoElement + use<> {
    let points = points.to_vec();
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let most = points.iter().copied().fold(0.0, f32::max) * 1.1;
            if points.len() < 2 || most <= 0.0 {
                return;
            }
            let last = (points.len() - 1) as f32;
            let at = |index: usize| {
                bounds.origin
                    + point(
                        bounds.size.width * (index as f32 / last),
                        bounds.size.height * (1.0 - points[index].max(0.0) / most),
                    )
            };
            let mut stroke = PathBuilder::stroke(px(1.5));
            let mut fill = PathBuilder::fill();
            fill.move_to(bounds.bottom_left());
            stroke.move_to(at(0));
            fill.line_to(at(0));
            for index in 1..points.len() {
                stroke.line_to(at(index));
                fill.line_to(at(index));
            }
            fill.line_to(bounds.bottom_right());
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, widgets::with_alpha(ink, 0x22));
            }
            if let Ok(path) = stroke.build() {
                window.paint_path(path, rgb(ink));
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_is_read() {
        let source = include_str!("glance.rs");
        let reading = source.split("#[cfg(test)]").next().unwrap();
        for panel in layout::PANELS {
            assert!(
                reading.contains(&format!("\"{}\" ", panel.id)),
                "{} shows nothing",
                panel.id
            );
        }
    }

    #[test]
    fn a_long_line_keeps_its_shape_with_fewer_points() {
        let points: Vec<f64> = (0..1000).map(f64::from).collect();
        let thin = thin(&points);
        assert!(thin.len() <= POINTS && thin[0] < 20.0 && *thin.last().unwrap() > 980.0);
        assert!(super::thin(&[]).is_empty());
    }
}
