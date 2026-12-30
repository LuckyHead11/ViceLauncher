//! The panels of the Play page and of a port's page, drawn on the grid the player arranged.

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb};
use vl_services::layout::{self, Layout, Page, Panel, Placed};
use vl_services::ports::PortRow;
use vl_services::sessions::{self, SessionReport};

use super::actions::{BOARD_SITE, REPO_URL};
use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::pages::{play, ports, sessions as stats};
use super::palette::Palette;
use super::reviews;
use super::state::Tab;
use super::widgets;

/// Height of a row and the space between two of them.
const ROW: f32 = 40.0;
pub(super) const GAP: f32 = 16.0;
/// From the top of a row to the top of the next one.
pub(super) const PITCH: f32 = ROW + GAP;
/// Narrower than this, the panels stand one below the other.
pub(super) const NARROW: f32 = 760.0;
/// What the frame of a panel takes from its height: padding and title.
const FRAME: f32 = 60.0;

/// What stands on the right of a panel's title, and what is in the panel.
pub(super) type Body = (Option<AnyElement>, Div);

/// How wide the panels of a page are together.
pub(super) fn width(app: &LauncherApp, page: Page) -> f32 {
    let window = app.window_width.get();
    match page {
        Page::Play => (window - 88.0).min(1180.0),
        Page::Port => window - ports::rail_width(app) - 48.0,
    }
}

/// The height of a panel that is this many rows high.
pub(super) fn height(rows: i32) -> f32 {
    rows as f32 * PITCH - GAP
}

/// A panel with its frame, as high as its rows. The page and the editor both show this.
#[allow(clippy::too_many_arguments)]
pub(super) fn card(
    app: &LauncherApp,
    page: Page,
    panel: &'static Panel,
    rows: i32,
    row: Option<&PortRow>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let high = height(rows);
    let (action, body) = body(app, page, panel, row, high - FRAME, p, cx);
    // Panels share the ids of their buttons. Without one of their own, two panels with the same
    // button side by side give one accessibility id twice, which stops a debug build.
    frame(panel, action, body, p)
        .id(SharedString::from(format!("card-{}", panel.id)))
        .min_h(px(high))
}

/// The grid the panels stand on. Something invisible in each row keeps it at its height; without
/// it, a high panel would stretch the rows of the ones beside it. `strut` makes these.
pub(super) fn lines(rows: i32, strut: impl Fn(usize) -> Div) -> Div {
    div()
        .w_full()
        .grid()
        .grid_cols(layout::COLUMNS as u16)
        .gap(px(GAP))
        .children((0..rows.max(0)).map(|row| {
            strut(row as usize)
                .h(px(ROW))
                .col_start(1)
                .col_end(2)
                .row_start(row as i16 + 1)
                .row_end(row as i16 + 2)
        }))
}

/// Puts something where a layout has a panel.
pub(super) fn place(el: Div, item: &Placed) -> Div {
    let cell = |at: i32| at as i16 + 1;
    el.relative()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .col_start(cell(item.x))
        .col_end(cell(item.x + item.w))
        .row_start(cell(item.y))
        .row_end(cell(item.y + item.h))
}

/// Every panel of a layout in its place. `row` is the port the panels are about.
#[allow(clippy::too_many_arguments)]
pub(super) fn grid(
    app: &LauncherApp,
    page: Page,
    layout: &Layout,
    width: f32,
    row: Option<&PortRow>,
    anim: &str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let narrow = width < NARROW;
    let mut grid = if narrow {
        div().w_full().flex().flex_col().gap(px(GAP))
    } else {
        lines(layout::rows(layout), |_| div())
    };
    for (index, item) in layout.iter().enumerate() {
        let Some(panel) = layout::find(item.id) else {
            continue;
        };
        let card = card(app, page, panel, item.h, row, p, cx);
        let spot = if narrow {
            div().relative().min_w(px(0.0)).flex().flex_col().w_full()
        } else {
            place(div(), item)
        };
        grid = grid.child(widgets::rise(
            spot.child(card),
            format!("panel-{}-{anim}", item.id),
            index,
        ));
    }
    if layout.is_empty() {
        grid = div().w_full().child(
            widgets::empty_state("icons/sliders.svg", "This page has no panels.", "", p).child(
                div().mt(px(16.0)).child(
                    widgets::secondary_button("panels-empty", "Choose panels", p)
                        .on_click(cx.listener(move |this, _, _, cx| this.edit_layout(page, cx)))
                        .pad_focus(),
                ),
            ),
        );
    }
    grid
}

/// The button in the top right corner of a page, to the editor for that page.
pub(super) fn customize_gear(page: Page, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let button = div()
        .id("panels-customize")
        .role(Role::Button)
        .aria_label("Arrange this page")
        .size(px(36.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        // White on every theme and picture; the shade behind it keeps it visible on light ones.
        .bg(widgets::with_alpha(
            0x000000,
            if p.dark { 0x40 } else { 0x99 },
        ))
        .cursor_pointer()
        .hover(|style| style.bg(widgets::with_alpha(0x000000, 0xB0)))
        .active(|style| style.opacity(0.7))
        .child(
            gpui::svg()
                .flex_none()
                .path("icons/gear.svg")
                .size(px(24.0))
                .text_color(rgb(0xFFFFFF)),
        )
        .tooltip(ports::tip("Arrange this page", p))
        .on_click(cx.listener(move |this, _, _, cx| this.edit_layout(page, cx)))
        .pad_focus_ring(10.0);
    // The focus ring makes the button `relative`, so its place is given by a box around it.
    div()
        .absolute()
        .top(px(12.0))
        .right(px(16.0))
        .child(button)
        .into_any_element()
}

/// The page of a port that is not installed: what PortWatch, its testers and the reviews say
/// about it, without anything that needs a copy of it. Panels with nothing to say are left out.
pub(super) fn before_install(
    app: &LauncherApp,
    row: &PortRow,
    width: f32,
    anim: &str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let board = app.board_id(&row.id);
    let community = &app.play.community;
    let shows = |id: &str| match id {
        "tests" => row.watch.reports > 0,
        "looks" => !row.watch.features.is_empty(),
        "groups" => !row.watch.speeds.is_empty(),
        "problems" => {
            !community.reviews_of(&board).is_empty()
                || vl_services::port_issues::available(&row.repo)
        }
        "players" => community
            .week(&board, vl_services::store::now_unix())
            .is_some(),
        "typical" => reviews::typical_body(app, &board, p).is_some(),
        "cards" => !community.cards(&board).is_empty(),
        "live" => app.play.board_port(&board).is_some(),
        _ => true,
    };
    // Each with the height its list may fill.
    let main = [
        ("measured", 0.0),
        ("tests", 0.0),
        ("about", 0.0),
        ("looks", 0.0),
        ("reviews", 380.0),
        ("problems", 0.0),
        ("compare", 0.0),
    ];
    let side = [
        ("needs", 0.0),
        ("reach", 0.0),
        ("typical", 0.0),
        ("players", 0.0),
        ("groups", 0.0),
        ("cards", 220.0),
        ("live", 0.0),
        ("project", 0.0),
    ];
    let mut index = 0;
    let mut column = |ids: &[(&str, f32)], cx: &mut Context<LauncherApp>| {
        let mut column = div().min_w(px(0.0)).flex().flex_col().gap(px(GAP));
        for (id, height) in ids {
            let Some(panel) = layout::find(id).filter(|_| shows(id)) else {
                continue;
            };
            let (action, body) = body(app, Page::Port, panel, Some(row), *height, p, cx);
            column = column.child(widgets::rise(
                div()
                    .relative()
                    .w_full()
                    .child(frame(panel, action, body, p)),
                format!("panel-{id}-{anim}"),
                index,
            ));
            index += 1;
        }
        column
    };
    let (main, side) = (column(&main, cx), column(&side, cx));
    let page = div().w_full().flex().gap(px(GAP));
    if width < NARROW {
        page.flex_col().child(main.w_full()).child(side.w_full())
    } else {
        page.items_start()
            .child(main.flex_1())
            .child(side.flex_none().w(px((width - 2.0 * GAP) / 3.0)))
    }
}

fn frame(panel: &Panel, action: Option<AnyElement>, body: Div, p: &Palette) -> Div {
    let card = widgets::panel_card(p, 16.0)
        .w_full()
        .flex_1()
        .p(px(GAP))
        .flex()
        .flex_col();
    // The Play button speaks for itself.
    if panel.id == "continue" {
        return card.child(body.flex_1());
    }
    card.child(
        div()
            .mb(px(8.0))
            .min_h(px(20.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(panel.name),
            )
            .children(action),
    )
    .child(body.flex_1())
}

fn link(
    id: &'static str,
    label: &'static str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    go: impl Fn(&mut LauncherApp, &mut Context<LauncherApp>) + 'static,
) -> Option<AnyElement> {
    Some(
        widgets::ghost_button_sized(id, label, p, 11.0, 8.0, 2.0)
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| {
                go(this, cx);
                cx.notify();
            }))
            .pad_focus()
            .into_any_element(),
    )
}

fn web(this: &mut LauncherApp, url: &str) {
    if let Err(error) = vl_platform::open_url(url) {
        this.show_info("Could not open the link", error);
    }
}

fn note(icon: &'static str, text: impl Into<SharedString>, p: &Palette) -> Div {
    div().w_full().child(widgets::empty_note(icon, text, p))
}

fn list() -> Div {
    div().w_full().flex().flex_col().gap(px(4.0))
}

/// A name with a value on the right and a bar below, for amounts next to each other.
fn bar(
    id: String,
    name: impl IntoElement,
    value: String,
    share: f32,
    color: u32,
    p: &Palette,
) -> Div {
    div()
        .w_full()
        .py(px(4.0))
        .child(
            div()
                .flex()
                .justify_between()
                .gap(px(8.0))
                .text_size(px(12.0))
                .text_color(rgb(p.text))
                .child(div().flex_1().min_w(px(0.0)).truncate().child(name))
                .child(div().flex_none().text_color(rgb(p.muted)).child(value)),
        )
        .child(
            div()
                .mt(px(4.0))
                .h(px(8.0))
                .w_full()
                .rounded(px(4.0))
                .bg(rgb(p.panel2))
                .child(widgets::glide_width(
                    id,
                    share.clamp(0.0, 1.0),
                    true,
                    div().h_full().rounded(px(4.0)).bg(rgb(color)),
                )),
        )
}

fn reports_of(app: &LauncherApp, port_id: &str) -> Vec<SessionReport> {
    let mut reports: Vec<_> = app
        .sessions
        .reports
        .iter()
        .filter(|report| report.port_id.eq_ignore_ascii_case(port_id))
        .cloned()
        .collect();
    reports.sort_by(|a, b| b.started.total_cmp(&a.started));
    reports
}

/// How many entries of this height fit, and at least two.
fn fits(height: f32, each: f32) -> usize {
    ((height / each) as usize).max(2)
}

fn body(
    app: &LauncherApp,
    page: Page,
    panel: &'static Panel,
    row: Option<&PortRow>,
    height: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Body {
    let stats_link = |cx: &mut Context<LauncherApp>| {
        link("panel-stats", "Statistics", p, cx, |this, cx| {
            this.request_select_tab(Tab::Statistics, cx);
        })
    };
    match panel.id {
        "continue" => return (None, play::continue_body(app, p, cx)),
        "ports" => return (None, play::ports_body(app, height, p, cx)),
        "week" => return (stats_link(cx), play::week_body(app, height, p)),
        "try" => return (None, play::try_body(app, p, cx)),
        "trending" => return (None, play::trending_body(app, p, cx)),
        "board" => {
            let action = link("panel-board", "Vice Board \u{2197}", p, cx, |this, _| {
                web(this, BOARD_SITE);
            });
            return (action, play::board_body(app, height, p, cx));
        }
        "releases" => {
            let action = link(
                "panel-releases",
                "All releases \u{2197}",
                p,
                cx,
                |this, _| {
                    web(this, &format!("{REPO_URL}/releases"));
                },
            );
            return (action, play::releases_body(app, p, cx));
        }
        "totals" => return (stats_link(cx), totals(app, p)),
        "most" => return (stats_link(cx), most(app, height, p)),
        "stories" => return (None, stories(app, height, p)),
        "updates" => return (None, updates(app, height, p, cx)),
        "pc" => return this_pc(app, p, cx),
        "pads" => return pads(app, p, cx),
        "last_session" | "sessions" if page == Page::Play => {
            let mut all = app.sessions.reports.clone();
            all.sort_by(|a, b| b.started.total_cmp(&a.started));
            return if panel.id == "sessions" {
                (stats_link(cx), session_list(&all, true, height, p, cx))
            } else {
                last_session(all.first(), true, height, p, cx)
            };
        }
        "reviews" if page == Page::Play => {
            return (None, all_reviews(app, height, p));
        }
        _ => {}
    }
    let Some(row) = row else {
        return (
            None,
            note(
                "icons/ports.svg",
                "This fills up once the list of ports arrives.",
                p,
            ),
        );
    };
    let id = row.id.clone();
    let mut done = match panel.id {
        "last_session" => {
            let own = reports_of(app, &row.id);
            return last_session(own.first(), false, height, p, cx);
        }
        "sessions" => (
            stats_link(cx),
            session_list(&reports_of(app, &row.id), false, height, p, cx),
        ),
        "speed" => (
            stats_link(cx),
            stats::trend_body(&app.sessions.reports, &row.id, (height - 56.0).max(60.0), p)
                .unwrap_or_else(|| {
                    note(
                        "icons/chart.svg",
                        "After two measured sessions, you see here whether it gets faster.",
                        p,
                    )
                }),
        ),
        "own" => (
            stats_link(cx),
            reviews::own_numbers(app, row, p).unwrap_or_else(|| {
                note(
                    "icons/chart.svg",
                    "Your own numbers show up after your first measured session.",
                    p,
                )
            }),
        ),
        "time" => (stats_link(cx), time_played(app, row, height, p)),
        "measured" => (None, ports::measured_body(app, row, p, cx)),
        "needs" => (None, needs(app, row, p)),
        "tests" => (None, tests(row, p)),
        "reach" => (None, reach(row, p)),
        "looks" => (None, looks(row, p)),
        "groups" => (None, groups(row, p)),
        "project" => (None, project(row, p)),
        "players" => players(app, row, p, cx),
        "typical" => (
            None,
            reviews::typical_body(app, &app.board_id(&row.id), p).unwrap_or_else(|| {
                note(
                    "icons/cpu.svg",
                    "Too few players with a card like yours have shared their speed.",
                    p,
                )
            }),
        ),
        "cards" => (None, cards(app, row, height, p)),
        "reviews" => {
            let community = &app.play.community;
            let mut body = div().w_full();
            let found = community.reviews_of(&app.board_id(&row.id));
            if found.is_empty() {
                body = note("icons/star.svg", "Nobody has reviewed this port yet.", p);
            }
            for (index, review) in found.iter().take(fits(height, 74.0)).enumerate() {
                body = body.child(reviews::review_row(review, index == 0, p));
            }
            (reviews_link(app, row, p, cx), body)
        }
        "live" => (None, live(app, row, p)),
        "problems" => reviews::problems_body(app, row, p, cx).unwrap_or_else(|| {
            (
                None,
                note("icons/check.svg", "Nobody has named a problem yet.", p),
            )
        }),
        "about" => (None, ports::about_body(app, row, p)),
        "copy" => (None, ports::copy_body(app, row, p, cx)),
        "news" => (None, news(app, row, p)),
        "options" => (
            None,
            if row.mac_only() {
                note(
                    "icons/sliders.svg",
                    "This port has its options in its own app.",
                    p,
                )
            } else if row.recipe.is_some() {
                ports::options_body(app, row, p, cx)
            } else {
                note("icons/sliders.svg", "This port has no options here.", p)
            },
        ),
        "saves" => {
            let action = row
                .installed
                .then(|| {
                    link("panel-saves", "Save manager", p, cx, move |this, _| {
                        this.open_save_manager(&id);
                    })
                })
                .flatten();
            (action, saves(row, p))
        }
        "mods" if row.mac_only() => (
            None,
            note("icons/mods.svg", "Mac ports take no mods from here.", p),
        ),
        "mods" => {
            let action = row
                .installed
                .then(|| {
                    link("panel-mods", "Open Mods", p, cx, move |this, cx| {
                        this.show_mods_of(&id, cx);
                    })
                })
                .flatten();
            (action, mods(app, row, height, p))
        }
        "compare" => (None, ports::compare_body(app, row, p, cx)),
        // Not reached: a test holds that every panel is drawn above.
        _ => (None, div()),
    };
    // On the Play page, these are about the port on top; say so.
    if page == Page::Play {
        done.1 = div()
            .w_full()
            .child(
                widgets::meta_text(row.name.clone(), p)
                    .mb(px(8.0))
                    .truncate(),
            )
            .child(done.1);
    }
    done
}

fn last_session(
    report: Option<&SessionReport>,
    named: bool,
    height: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Body {
    let Some(report) = report else {
        return (
            None,
            note(
                "icons/chart.svg",
                "Play it once, and the FPS of your session show up here.",
                p,
            ),
        );
    };
    let key = report.key.clone();
    let action = link(
        "panel-last-session",
        "Full report",
        p,
        cx,
        move |this, cx| {
            this.show_session(&key, cx);
        },
    );
    let mut line = vec![
        report.started_short.clone(),
        report.duration_text.clone(),
        stats::fps_text(report.avg_fps),
    ];
    if named {
        line.insert(0, report.port_name.clone());
    }
    let body = div()
        .w_full()
        .child(
            div()
                .mb(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(widgets::meta_text(line.join("  \u{b7}  "), p).truncate())
                .children(stats::steadiness_tag(report, p)),
        )
        .child(stats::chart_block(report, (height - 100.0).max(80.0), p));
    (action, body)
}

fn session_list(
    reports: &[SessionReport],
    named: bool,
    height: f32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    if reports.is_empty() {
        return note("icons/chart.svg", "Your sessions show up here.", p);
    }
    let mut body = list();
    for report in reports.iter().take(fits(height, 48.0)) {
        let key = report.key.clone();
        let fps = stats::fps_text(report.avg_fps);
        let when = format!("{}  \u{b7}  {}", report.started_text, report.duration_text);
        body = body.child(
            div()
                .id(SharedString::from(format!("panel-session-{}", report.key)))
                .role(Role::Button)
                .aria_label(SharedString::from(format!(
                    "{}, {}, {fps}. Open the report.",
                    report.port_name, report.started_text
                )))
                .cursor_pointer()
                .w_full()
                .px(px(8.0))
                .py(px(4.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .rounded(px(8.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(rgb(p.text))
                                .child(if named {
                                    report.port_name.clone()
                                } else {
                                    report.started_text.clone()
                                }),
                        )
                        .child(
                            widgets::meta_text(
                                if named {
                                    when
                                } else {
                                    report.duration_text.clone()
                                },
                                p,
                            )
                            .truncate(),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(fps),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.show_session(&key, cx)))
                .pad_focus(),
        );
    }
    body
}

fn time_played(app: &LauncherApp, row: &PortRow, height: f32, p: &Palette) -> Div {
    let runs = reports_of(app, &row.id);
    let days = sessions::play_buckets(&runs, vl_services::store::now_unix(), 14, 1);
    let last = row
        .last_run_utc
        .as_deref()
        .map(vl_services::ports::ago_text)
        .filter(|text| !text.is_empty())
        .map_or_else(
            || "Not played yet".to_owned(),
            |ago| format!("Played {ago}"),
        );
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(sessions::duration_text(row.playtime_seconds)),
        )
        .child(widgets::meta_text(
            format!("{last}  \u{b7}  {}", vl_core::count_text(row.runs, "start")),
            p,
        ))
        .child(div().flex_1().min_h(px(8.0)))
        .child(stats::play_bars(&days, (height - 96.0).max(40.0), p))
}

fn needs(app: &LauncherApp, row: &PortRow, p: &Palette) -> Div {
    if vl_services::score::other_system(row).is_some() {
        return note("icons/cpu.svg", "This port has no Mac version.", p);
    }
    let rig = &app.ports.rig;
    let mut body = div().w_full();
    let mut any = false;
    for (id, name, need, have) in [
        ("vram", "Video memory", row.vram_gb, rig.vram_gb),
        ("ram", "Memory", row.ram_gb, rig.ram_gb),
    ] {
        if need <= 0.0 || have <= 0 {
            continue;
        }
        any = true;
        let share = (need / f64::from(have)) as f32;
        let enough = share <= 1.0;
        body = body
            .child(bar(
                format!("panel-needs-{id}"),
                name,
                format!("{need:.1} of {have} GB"),
                share,
                if enough {
                    widgets::chart_ink(p)
                } else {
                    p.danger
                },
                p,
            ))
            .when(!enough, |body| {
                body.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(p.danger))
                        .child("More than your PC has."),
                )
            });
    }
    if !any {
        return note(
            "icons/cpu.svg",
            "Nobody has measured yet how much memory it needs.",
            p,
        );
    }
    let gpu = rig.gpu_name.trim();
    body.when(!gpu.is_empty(), |body| {
        body.child(widgets::meta_text(gpu.to_owned(), p).mt(px(4.0)).truncate())
    })
}

fn tests(row: &PortRow, p: &Palette) -> Div {
    let watch = &row.watch;
    if watch.reports <= 0 {
        return note(
            "icons/chart.svg",
            "Nobody has tested it for PortWatch yet.",
            p,
        );
    }
    let mut body = div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap(px(16.0))
        .child(reviews::figure(watch.testers.to_string(), "Testers", p))
        .child(reviews::figure(watch.reports.to_string(), "Reports", p));
    if watch.proven > 0 {
        body = body.child(reviews::figure(watch.proven.to_string(), "With proof", p));
    }
    if let Some(works) = watch.works {
        body = body.child(reviews::figure(
            format!("{:.0}%", works * 100.0),
            "Say it works",
            p,
        ));
    }
    if let Some(crashes) = watch.crashes_per_hour {
        body = body.child(reviews::figure(
            format!("{crashes:.1}"),
            "Crashes per hour",
            p,
        ));
    }
    if let Some((low, high)) = watch.fps_range {
        body = body.child(reviews::figure(
            format!("{low:.0} to {high:.0}"),
            "FPS on the test PC",
            p,
        ));
    }
    body
}

fn reach(row: &PortRow, p: &Palette) -> Div {
    let mut body = div().w_full();
    for (label, done) in [
        ("Loads the game", row.loads),
        ("Starts up", row.boots),
        ("Reaches the menu", row.menu),
        ("Opens the world", row.world),
        ("Can be played", row.playable),
    ] {
        body = body.child(ports::version_line(
            label,
            if done >= 1.0 {
                "\u{2713} yes"
            } else if done > 0.0 {
                "only partly"
            } else {
                "not yet"
            },
            p,
        ));
    }
    let percent = |share: f64| format!("{:.0}%", share * 100.0);
    if row.story > 0.0 {
        body = body.child(ports::version_line("Story", percent(row.story), p));
    }
    // Once it can be played, the groundwork says nothing new.
    if let Some(groundwork) = row.groundwork.filter(|_| row.playable < 1.0) {
        for (label, share) in [
            ("Loader", groundwork.loader),
            ("Shaders", groundwork.shaders),
            ("Graphics", groundwork.graphics),
            ("Proven to work", groundwork.proven),
        ] {
            body = body.child(ports::version_line(label, percent(share), p));
        }
    }
    body
}

pub(super) const FEATURES: [(&str, &str); 11] = [
    ("lighting", "Lighting"),
    ("shadows", "Shadows"),
    ("textures", "Textures"),
    ("characters", "Characters"),
    ("vegetation", "Plants"),
    ("water", "Water"),
    ("sky", "Sky"),
    ("reflections", "Reflections"),
    ("raytracing", "Ray tracing"),
    ("vehicles", "Vehicles"),
    ("hud", "Menus and map"),
];

fn looks(row: &PortRow, p: &Palette) -> Div {
    if row.watch.features.is_empty() {
        return note("icons/eye.svg", "Nobody has rated the picture yet.", p);
    }
    let mut body = div().w_full().grid().grid_cols(2).gap_x(px(24.0));
    for (id, share) in &row.watch.features {
        body = body.child(bar(
            format!("panel-looks-{id}"),
            reviews::label_of(&FEATURES, id),
            format!("{:.0}%", share * 100.0),
            *share as f32,
            widgets::chart_ink(p),
            p,
        ));
    }
    body
}

fn groups(row: &PortRow, p: &Palette) -> Div {
    let speeds = &row.watch.speeds;
    if speeds.is_empty() {
        return note("icons/cpu.svg", "Nobody has measured its speed yet.", p);
    }
    let most = speeds.iter().map(|&(_, fps, _)| fps).fold(1.0, f64::max);
    let mut body = div().w_full();
    for (name, fps, reports) in speeds {
        body = body.child(bar(
            format!("panel-groups-{name}"),
            super::language::as_is(name.clone()),
            format!("{fps:.0} fps, {}", vl_core::count_text(*reports, "report")),
            (fps / most) as f32,
            widgets::chart_ink(p),
            p,
        ));
    }
    body
}

fn project(row: &PortRow, p: &Palette) -> Div {
    let watch = &row.watch;
    let mut lines = Vec::new();
    let seen = if row.verified || watch.verification == "portwatch" {
        "PortWatch"
    } else if watch.reports > 0 {
        "its testers"
    } else if watch.verification == "self-reported" {
        "its makers only"
    } else {
        ""
    };
    if !seen.is_empty() {
        lines.push(("Seen running by", seen.to_owned()));
    }
    if watch.stars > 0 {
        lines.push(("GitHub stars", watch.stars.to_string()));
        lines.push(("Forks", watch.forks.to_string()));
    }
    let changed = vl_services::ports::ago_text(&watch.pushed_at);
    if !changed.is_empty() {
        lines.push(("Last change", changed));
    }
    if !watch.proven_on.is_empty() {
        lines.push(("Also runs", watch.proven_on.clone()));
    }
    if lines.is_empty() {
        return note(
            "icons/github.svg",
            "PortWatch knows nothing about the project yet.",
            p,
        );
    }
    div().w_full().children(
        lines
            .into_iter()
            .map(|(label, value)| ports::version_line(label, value, p)),
    )
}

fn reviews_link(
    app: &LauncherApp,
    row: &PortRow,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Option<AnyElement> {
    let (id, name) = (app.board_id(&row.id), row.name.clone());
    if app.play.community.reviews_of(&id).is_empty() {
        return None;
    }
    link("panel-reviews", "All reviews", p, cx, move |this, cx| {
        this.open_reviews(&id, &name, cx);
    })
}

fn players(app: &LauncherApp, row: &PortRow, p: &Palette, cx: &mut Context<LauncherApp>) -> Body {
    let board = app.board_id(&row.id);
    let action = link("panel-players", "All reviews", p, cx, {
        let (id, name) = (board.clone(), row.name.clone());
        move |this, cx| this.open_reviews(&id, &name, cx)
    })
    .filter(|_| !app.play.community.reviews_of(&board).is_empty());
    let Some(week) = app
        .play
        .community
        .week(&board, vl_services::store::now_unix())
    else {
        return (
            action,
            note(
                "icons/star.svg",
                "No reviews this week. A rating counts the last seven days only.",
                p,
            ),
        );
    };
    let mut body = div().w_full().child(
        div()
            .mb(px(4.0))
            .flex()
            .items_end()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(format!("{:.1} / 5", week.verdict)),
            )
            .child(
                widgets::meta_text(
                    if week.count == 1 {
                        "1 review this week".to_owned()
                    } else {
                        format!("{} reviews this week", week.count)
                    },
                    p,
                )
                .pb(px(4.0)),
            ),
    );
    for stars in (1..=5).rev() {
        let count = week.stars[stars - 1];
        body = body.child(
            div()
                .py(px(3.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(24.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(format!("{stars} \u{2605}")),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(8.0))
                        .rounded(px(4.0))
                        .bg(rgb(p.panel2))
                        .child(widgets::glide_width(
                            format!("panel-stars-{stars}"),
                            count as f32 / week.count.max(1) as f32,
                            true,
                            div()
                                .h_full()
                                .rounded(px(4.0))
                                .bg(rgb(widgets::chart_ink(p))),
                        )),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(24.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(count.to_string()),
                ),
        );
    }
    (action, body)
}

fn cards(app: &LauncherApp, row: &PortRow, height: f32, p: &Palette) -> Div {
    let found = app.play.community.cards(&app.board_id(&row.id));
    let most = found.iter().map(|&(_, fps, _)| fps).fold(1.0, f64::max);
    if found.is_empty() {
        return note(
            "icons/cpu.svg",
            "No review of this port has named its speed yet.",
            p,
        );
    }
    let mine = app.ports.rig.gpu_name.trim();
    let mut body = div().w_full();
    for (index, (gpu, fps, count)) in found.iter().take(fits(height, 36.0)).enumerate() {
        let own = vl_services::community::same_card(mine, gpu);
        body = body.child(bar(
            format!("panel-card-{index}"),
            if own {
                format!("{gpu} (yours)")
            } else {
                gpu.clone()
            },
            if *count == 1 {
                format!("{fps:.0} fps, 1 review")
            } else {
                format!("{fps:.0} fps, {count} reviews")
            },
            (fps / most) as f32,
            if own { p.accent } else { widgets::chart_ink(p) },
            p,
        ));
    }
    body
}

fn all_reviews(app: &LauncherApp, height: f32, p: &Palette) -> Div {
    let found = app.play.community.newest(fits(height, 92.0));
    if found.is_empty() {
        return note(
            "icons/star.svg",
            "Reviews show up here once the Vice Board has answered.",
            p,
        );
    }
    let mut body = div().w_full();
    for (index, review) in found.into_iter().enumerate() {
        body = body.child(
            widgets::meta_text(super::port_screen::port_name(app, &review.port), p)
                .when(index > 0, |name| {
                    name.pt(px(8.0)).border_t_1().border_color(rgb(p.line))
                }),
        );
        body = body.child(reviews::review_row(review, true, p).pt(px(0.0)));
    }
    body
}

fn live(app: &LauncherApp, row: &PortRow, p: &Palette) -> Div {
    let Some(playing) = app
        .play
        .board_port(&app.board_id(&row.id))
        .map(|port| port.playing)
    else {
        return widgets::meta_text("The Vice Board has not counted this port yet.", p);
    };
    reviews::figure(
        playing.to_string(),
        if playing == 1 {
            "person in the port"
        } else {
            "people in the port"
        },
        p,
    )
}

fn news(app: &LauncherApp, row: &PortRow, p: &Palette) -> Div {
    let info = app
        .port_updates
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(&row.id))
        .map(|(_, info)| info);
    match info.filter(|info| !info.notes.trim().is_empty()) {
        Some(info) => div()
            .w_full()
            .child(widgets::meta_text(vl_services::updater::short(&info.latest), p).mb(px(8.0)))
            .child(super::whats_new::markdown_body(&info.notes, p)),
        None => note(
            "icons/package.svg",
            "The notes show up after a check for updates.",
            p,
        ),
    }
}

fn saves(row: &PortRow, p: &Palette) -> Div {
    match &row.save_story {
        Some((text, progress, title)) => div()
            .w_full()
            .child(bar(
                "panel-story".to_owned(),
                "Story",
                text.clone(),
                (*progress / 100.0) as f32,
                widgets::chart_ink(p),
                p,
            ))
            .when(!title.trim().is_empty(), |body| {
                body.child(widgets::meta_text(title.clone(), p).mt(px(4.0)))
            }),
        None => note(
            "icons/save.svg",
            if row.installed {
                "No story progress in your saves yet."
            } else {
                "Your saves show up here once the port is installed."
            },
            p,
        ),
    }
}

fn mods(app: &LauncherApp, row: &PortRow, height: f32, p: &Palette) -> Div {
    let mods: Vec<_> = app.mods.on_port(&row.id).collect();
    if mods.is_empty() {
        return note("icons/mods.svg", "No mods on this port.", p);
    }
    let shown = fits(height, 28.0);
    let mut body = list();
    for entry in mods.iter().take(shown) {
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .py(px(2.0))
                .text_size(px(12.0))
                .text_color(rgb(if entry.off { p.muted } else { p.text }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(super::language::as_is(entry.name.clone())),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(p.muted))
                        .child(if entry.off { "Off" } else { "On" }),
                ),
        );
    }
    body.when(mods.len() > shown, |body| {
        body.child(widgets::meta_text(
            format!("And {} more.", mods.len() - shown),
            p,
        ))
    })
}

fn totals(app: &LauncherApp, p: &Palette) -> Div {
    let reports = &app.sessions.reports;
    let sum = sessions::summary(reports);
    let streak = sessions::streak_days(reports, vl_services::store::now_unix());
    div().w_full().flex().flex_wrap().gap(px(16.0)).children(
        [
            (sum.runs.to_string(), "SESSIONS"),
            (sessions::duration_text(sum.total_seconds), "TIME PLAYED"),
            (sum.ports.to_string(), "PORTS"),
            (stats::fps_text(sum.avg_fps), "AVERAGE"),
            (streak.to_string(), "DAYS IN A ROW"),
        ]
        .map(|(value, label)| play::stat_value(value, label, p).min_w(px(96.0))),
    )
}

fn most(app: &LauncherApp, height: f32, p: &Palette) -> Div {
    let mut groups = sessions::port_groups(&app.sessions.reports);
    groups.sort_by(|a, b| b.played_seconds.total_cmp(&a.played_seconds));
    let Some(longest) = groups.first().map(|group| group.played_seconds.max(1.0)) else {
        return note("icons/chart.svg", "Your sessions show up here.", p);
    };
    let mut body = div().w_full();
    for group in groups.iter().take(fits(height, 36.0)) {
        body = body.child(bar(
            format!("panel-most-{}", group.port_id),
            super::language::as_is(group.name.clone()),
            sessions::duration_text(group.played_seconds),
            (group.played_seconds / longest) as f32,
            widgets::chart_ink(p),
            p,
        ));
    }
    body
}

fn stories(app: &LauncherApp, height: f32, p: &Palette) -> Div {
    let mut found: Vec<_> = app
        .ports
        .rows
        .iter()
        .filter_map(|row| row.save_story.as_ref().map(|story| (row, story)))
        .collect();
    found.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    if found.is_empty() {
        return note(
            "icons/save.svg",
            "How far you are shows up here after your first save.",
            p,
        );
    }
    let mut body = div().w_full();
    for (row, (text, progress, _)) in found.into_iter().take(fits(height, 36.0)) {
        body = body.child(bar(
            format!("panel-stories-{}", row.id),
            super::language::as_is(row.name.clone()),
            text.clone(),
            (*progress / 100.0) as f32,
            widgets::chart_ink(p),
            p,
        ));
    }
    body
}

fn updates(app: &LauncherApp, height: f32, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let found: Vec<_> = app
        .ports
        .rows
        .iter()
        .filter(|row| app.port_needs_update(row))
        .collect();
    if found.is_empty() {
        return note("icons/check.svg", "All your ports are up to date.", p);
    }
    let shown = fits(height, 40.0);
    let mut body = list();
    for row in found.iter().take(shown) {
        let id = row.id.clone();
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(13.0))
                        .text_color(rgb(p.text))
                        .child(super::language::as_is(row.name.clone())),
                )
                .child(if app.is_installing_port(&row.id) {
                    widgets::meta_text("Updating\u{2026}", p).into_any_element()
                } else {
                    widgets::secondary_button_sized(
                        format!("panel-update-{id}"),
                        "Update",
                        p,
                        11.0,
                        12.0,
                        4.0,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| this.update_now(&id, cx)))
                    .pad_focus()
                    .into_any_element()
                }),
        );
    }
    body.when(found.len() > shown, |body| {
        body.child(widgets::meta_text(
            format!("And {} more.", found.len() - shown),
            p,
        ))
    })
}

fn this_pc(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Body {
    let rig = &app.ports.rig;
    let action = link("panel-pc-check", "Check this PC", p, cx, |this, cx| {
        this.open_pc_check(cx);
    });
    let gpu = rig.gpu_name.trim();
    let size = |gb: i32| {
        if gb > 0 {
            format!("{gb} GB")
        } else {
            "Unknown".to_owned()
        }
    };
    let body = div()
        .w_full()
        .child(
            div()
                .mb(px(8.0))
                .truncate()
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(if gpu.is_empty() {
                    "Unknown graphics card".to_owned()
                } else {
                    gpu.to_owned()
                }),
        )
        .child(
            div()
                .flex()
                .gap(px(24.0))
                // A Mac has one memory for everything.
                .when(!vl_services::mac::ON_MAC, |sizes| {
                    sizes.child(reviews::figure(size(rig.vram_gb), "Video memory", p))
                })
                .child(reviews::figure(size(rig.ram_gb), "Memory", p)),
        );
    (action, body)
}

fn pads(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Body {
    let action = link("panel-pads", "Open Input", p, cx, |this, cx| {
        this.request_select_tab(Tab::Controllers, cx);
    });
    let devices = &app.controllers_view.devices;
    if devices.is_empty() {
        return (
            action,
            note("icons/controller.svg", "No controller is connected.", p),
        );
    }
    let mut body = list();
    for device in devices {
        body = body.child(
            div()
                .flex()
                .justify_between()
                .gap(px(8.0))
                .py(px(2.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(super::language::as_is(device.name.clone())),
                )
                .child(div().flex_none().text_color(rgb(p.muted)).child(
                    match device.state.battery {
                        Some(level) => format!("{level}% battery"),
                        None => device.connection.clone(),
                    },
                )),
        );
    }
    (action, body)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_panel_is_drawn() {
        let source = include_str!("panels.rs");
        let drawing = source.split("#[cfg(test)]").next().unwrap();
        for panel in vl_services::layout::PANELS {
            assert!(
                drawing.contains(&format!("\"{}\" ", panel.id)),
                "{} has no body",
                panel.id
            );
        }
    }
}
