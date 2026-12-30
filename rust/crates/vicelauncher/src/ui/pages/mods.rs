use super::super::pad::PadFocusExt;
use crate::ui::language::{ParentElement, as_is};
use gpui::prelude::*;
use gpui::{
    AnimationExt as _, AnyElement, Context, Div, FontWeight, Img, IntoElement, ObjectFit, Role,
    SharedString, Stateful, div, img, px, rgb, svg,
};
use std::collections::BTreeMap;
use std::time::Duration;

use super::super::actions::{DialogAction, DialogState, NEW_MODS_FOR, REPO_URL, SearchTarget};
use super::super::app::LauncherApp;
use super::super::art;
use super::super::dropdown;
use super::super::palette::Palette;
use super::super::widgets;

use vl_services::mod_info::{self, LastRun};
use vl_services::mods::{InstalledMod, ModAnswer, ModEntry, ModSort};

fn sort_label(sort: ModSort) -> &'static str {
    match sort {
        ModSort::MostUsed => "Most used",
        ModSort::MostStars => "Most stars",
        ModSort::Newest => "Newest",
        ModSort::Name => "A to Z",
    }
}

/// What the setting for new mods can be.
const NEW_MOD_VERSIONS: [(&str, &str); 4] = [
    ("", "Native and Classic"),
    ("current", "The version I play"),
    ("native", "Native only"),
    ("classic", "Classic only"),
];

/// What the page says on a Mac.
pub const NO_MAC_MODS: &str = "Mods are made for Windows and Linux ports, and no Mac port takes them yet. You can look through them here.";
const MENU_WIDTH: f32 = 236.0;
const CARD_HEIGHT: f32 = 320.0;
const CARD_GAP: f32 = 12.0;
/// Rows kept ready above and below the window, also for the controller to move to.
const SPARE_ROWS: usize = 2;

/// The rows of cards to draw when `above` pixels of the grid are scrolled away. Drawing all of
/// them made the page stutter.
fn rows_to_draw(rows: usize, above: f32, window: f32) -> std::ops::Range<usize> {
    let row = CARD_HEIGHT + CARD_GAP;
    let first = (above.max(0.0) / row) as usize;
    let last = ((above + window).max(0.0) / row).ceil() as usize;
    let end = (last + SPARE_ROWS).min(rows);
    first.saturating_sub(SPARE_ROWS).min(end)..end
}

fn nice(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Installed-manifest port ids plus the runner catalogue's ids, with catalogue display names.
/// Installed ports as (id, name).
pub fn installed_ports(app: &LauncherApp) -> Vec<(String, String)> {
    if vl_services::mac::ON_MAC {
        return Vec::new();
    }
    fn push(ports: &mut Vec<(String, String)>, app: &LauncherApp, raw_id: &str) {
        let id = raw_id.trim();
        if id.is_empty()
            || ports
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(id))
        {
            return;
        }
        let name = app
            .ports
            .find(id)
            .map(|row| row.name.trim())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                app.snapshot
                    .catalog
                    .runners
                    .iter()
                    .find(|runner| runner.id.eq_ignore_ascii_case(id))
                    .map(|runner| runner.name.trim())
                    .filter(|name| !name.is_empty())
            })
            .unwrap_or(id)
            .to_owned();
        ports.push((id.to_owned(), name));
    }

    let mut ports = Vec::new();
    for row in &app.ports.rows {
        if row.installed {
            push(&mut ports, app, &row.id);
        }
    }
    for id in &app.mods.installed_ports {
        push(&mut ports, app, id);
    }
    ports
}

/// What players say about a mod on a port, from the Vice Board.
fn players(app: &LauncherApp, entry: &ModEntry, port_id: &str) -> Option<(i64, i64)> {
    app.play
        .community
        .mod_on_port(&entry.id, &app.board_id(port_id))
}

/// The answers of PortWatch's testers and of the players together.
fn answer(app: &LauncherApp, entry: &ModEntry, id: &str, name: &str) -> Option<ModAnswer> {
    let testers = entry.answer_for(id, name).cloned();
    let Some((yes, n)) = players(app, entry, id) else {
        return testers;
    };
    let mut both = testers.unwrap_or_default();
    both.yes += yes;
    both.n += n;
    Some(both)
}

fn answer_rank(answer: Option<&ModAnswer>) -> u8 {
    match answer {
        None => 2,
        Some(answer) if answer.works() => 0,
        Some(answer) if answer.broken() => 3,
        Some(_) => 1,
    }
}

fn answer_status(answer: Option<&ModAnswer>, _p: &Palette) -> (String, widgets::Tone) {
    match answer {
        None => ("Not tested".to_owned(), widgets::Tone::Neutral),
        Some(answer) if answer.works() => (
            format!(
                "Works \u{00b7} {}/{}{}",
                answer.yes,
                answer.n,
                if answer.n < 3 { " early" } else { "" }
            ),
            widgets::Tone::Success,
        ),
        Some(answer) if answer.broken() => (
            format!("Reported broken \u{00b7} {}/{}", answer.yes, answer.n),
            widgets::Tone::Danger,
        ),
        Some(answer) => (
            format!("Testing \u{00b7} {}/{}", answer.yes, answer.n),
            widgets::Tone::Warning,
        ),
    }
}

fn rank_ports<'a>(
    app: &LauncherApp,
    entry: &ModEntry,
    ports: &'a [(String, String)],
) -> Vec<&'a (String, String)> {
    let mut ranked: Vec<&(String, String)> = ports.iter().collect();
    ranked.sort_by(|a, b| {
        answer_rank(answer(app, entry, &a.0, &a.1).as_ref())
            .cmp(&answer_rank(answer(app, entry, &b.0, &b.1).as_ref()))
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    ranked
}

/// The Mods tab: PortWatch's catalogue or one mod's detail page.
pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    if let Some(view) = &app.mod_settings {
        return detail_root(super::super::mod_settings::render(app, view, p, cx), p);
    }
    if let Some(id) = app.mods_detail.as_deref()
        && let Some(entry) = app
            .mods
            .mods
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id.trim()))
    {
        return render_detail(app, entry, p, cx);
    }
    render_catalogue(app, p, cx)
}

fn page_root(body: impl IntoElement, p: &Palette) -> AnyElement {
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.window))
        .child(widgets::glow(p, widgets::Glow::SessionsViolet))
        .child(widgets::glow(p, widgets::Glow::SessionsPink))
        .child(body)
        .into_any_element()
}

fn add_file_button(p: &Palette, cx: &mut Context<LauncherApp>) -> Stateful<Div> {
    widgets::secondary_icon_button_sized(
        "mods-add-file",
        "icons/plus.svg",
        "Add a mod file\u{2026}",
        p,
        13.0,
        12.0,
        8.0,
    )
    .w_full()
    .on_click(cx.listener(move |this, _, _, cx| {
        if vl_services::mac::ON_MAC {
            this.show_info("No mods on a Mac yet", NO_MAC_MODS);
            cx.notify();
            return;
        }
        let ports = installed_ports(this);
        if ports.is_empty() {
            this.show_info(
                "No installed port",
                "Install a port first, then add a mod to it.",
            );
            cx.notify();
            return;
        }
        this.pick_file_then(
            "Choose a mod file or zip",
            &[
                ("Mods", &["zip", "dll", "asi", "luau"]),
                ("All files", &["*"]),
            ],
            cx,
            |this, source, cx| {
                let dialog = this.custom_mod_dialog(source);
                this.open_dialog_later(dialog, cx);
            },
        );
    }))
    .pad_focus()
}

fn suggest_button(p: &Palette, cx: &mut Context<LauncherApp>) -> Stateful<Div> {
    widgets::secondary_icon_button_sized(
                "mods-suggest",
                "icons/lightbulb.svg",
                "Suggest a mod",
                p,
                13.0,
                12.0,
                8.0,
            )
            .w_full()
            .on_click(cx.listener(|this, _, _, cx| {
                let url = format!(
                    "{REPO_URL}/issues/new?title={}&body={}",
                    "%5BMod%20Suggestion%5D%20",
                    "**Mod%20name:**%0A%0A**Port%20and%20build%20it%20is%20for:**%0A%0A**Link:**%0A%0A**What%20it%20does:**%0A"
                );
                if let Err(error) = vl_platform::open_url(&url) {
                    this.show_info("Could not open GitHub", error);
                    cx.notify();
                }
            })).pad_focus()
}

/// The menu on the left: what to look at, which port it is for, and the kinds of mod.
fn side_menu(
    app: &LauncherApp,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let item =
        |id: String, label: String, count: Option<usize>, icon: Option<&'static str>, on: bool| {
            div()
                .id(SharedString::from(id))
                .role(Role::Button)
                .aria_label(label.clone())
                .cursor_pointer()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(10.0))
                .when(on, |this| this.bg(widgets::with_alpha(p.accent, 0x22)))
                .when(!on, |this| this.hover(|style| style.bg(rgb(p.panel2))))
                .text_size(px(13.0))
                .font_weight(if on {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if on { p.text } else { p.tab }))
                .when_some(icon, |this, icon| {
                    this.child(
                        svg()
                            .flex_none()
                            .path(icon)
                            .size(px(16.0))
                            .text_color(rgb(if on { p.accent } else { p.muted })),
                    )
                })
                .child(div().flex_1().min_w(px(0.0)).truncate().child(label))
                .children(count.map(|count| widgets::meta_text(count.to_string(), p)))
        };
    let heading = |text: &'static str| {
        div()
            .mt(px(16.0))
            .mb(px(4.0))
            .px(px(12.0))
            .child(widgets::eyebrow(text, p))
    };
    let mine = app.mods_show_installed;
    let mut menu = div()
        .id("mods-menu")
        .flex_none()
        .w(px(MENU_WIDTH))
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .p(px(16.0))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(
            item(
                "mods-view-discover".to_owned(),
                "Discover".to_owned(),
                Some(app.mods.mods.len()),
                Some("icons/search.svg"),
                !mine,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.mods_show_installed = false;
                cx.notify();
            }))
            .pad_focus_ring(10.0),
        )
        .child(
            item(
                "mods-view-mine".to_owned(),
                "Installed".to_owned(),
                Some(app.mods.installed.len()),
                Some("icons/mods.svg"),
                mine,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.mods_show_installed = true;
                cx.notify();
            }))
            .pad_focus_ring(10.0),
        );

    if !ports.is_empty() {
        menu = menu.child(heading("FOR PORT")).child(
            item(
                "mods-port-any".to_owned(),
                "Any port".to_owned(),
                // These count the mods you have, which says nothing while discovering.
                mine.then_some(app.mods.installed.len()),
                None,
                app.mods_chosen_port.is_none(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.mods_chosen_port = None;
                this.mods_show_works = false;
                cx.notify();
            }))
            .pad_focus_ring(10.0),
        );
        for (id, name) in ports {
            let on = app
                .mods_chosen_port
                .as_deref()
                .is_some_and(|chosen| chosen.eq_ignore_ascii_case(id));
            let count = mine.then(|| app.mods.on_port(id).count());
            let port = id.clone();
            menu = menu.child(
                item(format!("mods-port-{id}"), name.clone(), count, None, on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mods_chosen_port = Some(port.clone());
                        cx.notify();
                    }))
                    .pad_focus_ring(10.0),
            );
        }
    }

    // Tequila, Suspect and Vodka Continued come in two versions that read the same mods folder.
    let two_versions = app.ports.rows.iter().any(|row| {
        row.native.is_some()
            && match app.mods_chosen_port.as_deref() {
                Some(chosen) => row.id.eq_ignore_ascii_case(chosen),
                None => ports.iter().any(|(id, _)| id.eq_ignore_ascii_case(&row.id)),
            }
    });
    if two_versions && !mine {
        let chosen = app.snapshot.settings.string(NEW_MODS_FOR).unwrap_or("");
        menu = menu.child(heading("NEW MODS ARE FOR"));
        for (value, label) in NEW_MOD_VERSIONS {
            menu = menu.child(
                item(
                    format!("mods-for-{value}"),
                    label.to_owned(),
                    None,
                    None,
                    chosen == value,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_setting(NEW_MODS_FOR, value.into(), cx);
                }))
                .pad_focus_ring(10.0),
            );
        }
    }

    if !mine {
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for entry in &app.mods.mods {
            *kinds.entry(nice(&entry.category)).or_default() += 1;
        }
        menu = menu.child(heading("KIND")).child(
            item(
                "mods-kind-all".to_owned(),
                "Everything".to_owned(),
                Some(app.mods.mods.len()),
                None,
                app.mods_kind.is_none(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.mods_kind = None;
                cx.notify();
            }))
            .pad_focus_ring(10.0),
        );
        for (kind, count) in kinds.into_iter().filter(|(kind, _)| !kind.is_empty()) {
            let on = app.mods_kind.as_deref() == Some(kind.as_str());
            let pick = kind.clone();
            menu = menu.child(
                item(format!("mods-kind-{kind}"), kind, Some(count), None, on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mods_kind = Some(pick.clone());
                        cx.notify();
                    }))
                    .pad_focus_ring(10.0),
            );
        }
    }
    menu.child(div().flex_1().min_h(px(16.0)))
        .child(add_file_button(p, cx))
        .child(suggest_button(p, cx).mt(px(8.0)))
        .child(
            widgets::ghost_icon_button("mods-refresh", "icons/refresh.svg", "Refresh list", p)
                .w_full()
                .on_click(cx.listener(|this, _, _, cx| this.refresh_mods_live(true, cx)))
                .pad_focus(),
        )
        .into_any_element()
}

fn search_and_sort(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let active = app.search_target == Some(SearchTarget::Mods);
    let text = if active {
        widgets::single_line_with_caret(
            "mods-search-text",
            &app.mods_search,
            app.search_edit,
            true,
            13.0,
            40,
            p,
            cx.reduce_motion(),
        )
    } else if app.mods_search.is_empty() {
        div().text_color(rgb(p.muted)).child("Search mods")
    } else {
        div().child(app.mods_search.clone())
    };
    let works = app.mods_show_works;
    let search = div()
        .id("mods-search")
        .role(Role::Button)
        .aria_label("Search mods")
        .cursor_text()
        .flex_1()
        .min_w(px(160.0))
        .h(px(36.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(if active { p.accent } else { p.line }))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(
            svg()
                .flex_none()
                .path("icons/search.svg")
                .size(px(16.0))
                .text_color(rgb(p.muted)),
        )
        .child(text)
        .on_click(cx.listener(|this, _, window, cx| {
            this.focus_search(SearchTarget::Mods, window, cx);
        }))
        .pad_focus_ring(10.0);
    let only_working = div()
        .id("mods-only-working")
        .role(Role::Button)
        .aria_label("Only mods that work")
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(widgets::switch("mods-only-working-switch", works, p))
        .child("Only ones that work")
        .on_click(cx.listener(|this, _, _, cx| {
            this.mods_show_works = !this.mods_show_works;
            cx.notify();
        }))
        .pad_focus_ring(10.0);
    let sorts = [
        ModSort::MostStars,
        ModSort::MostUsed,
        ModSort::Newest,
        ModSort::Name,
    ];
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(16.0))
        .child(search)
        .child(only_working)
        .child(dropdown::choice(
            app,
            "mods-sort",
            150.0,
            sort_label(app.mods_sort),
            "Sort mods",
            sorts
                .iter()
                .map(|sort| (sort_label(*sort).to_owned(), *sort == app.mods_sort))
                .collect(),
            p,
            cx,
            move |this, index, cx| {
                if let Some(sort) = sorts.get(index) {
                    this.mods_sort = *sort;
                }
                cx.notify();
            },
        ))
}

/// A mod's own picture, or a drawn one when it has none, filling its parent.
fn picture(entry: &ModEntry, corners: (f32, f32)) -> Img {
    let (top, bottom) = corners;
    match &entry.image_path {
        Some(path) => img(path.clone()),
        None => art::strip(&entry.id, 0.0),
    }
    .absolute()
    .top(px(0.0))
    .left(px(0.0))
    .size_full()
    .object_fit(ObjectFit::Cover)
    .rounded_t(px(top))
    .rounded_b(px(bottom))
}

/// The port a mod goes to when it is added straight from the list.
fn target_port<'a>(
    app: &LauncherApp,
    entry: &ModEntry,
    ports: &'a [(String, String)],
) -> Option<&'a (String, String)> {
    app.mods_chosen_port
        .as_deref()
        .and_then(|id| ports.iter().find(|(port, _)| port.eq_ignore_ascii_case(id)))
        .or_else(|| rank_ports(app, entry, ports).into_iter().next())
}

/// Adds the mod to its target port, or says why there is nothing to press.
fn add_button(
    app: &LauncherApp,
    place: &'static str,
    entry: &ModEntry,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    if let Some(why) = app.mods.by_hand(entry) {
        return widgets::status_chip(why, widgets::Tone::Neutral, p).into_any_element();
    }
    let Some((port_id, port_name)) = target_port(app, entry, ports) else {
        return div().into_any_element();
    };
    let task = format!("mod-install:{}:{port_id}", entry.id);
    let id = SharedString::from(format!("mod-add-{place}-{}", entry.id));
    if app.tasks.contains_key(&task) {
        return widgets::disabled(widgets::secondary_icon_button_sized(
            id,
            "icons/download.svg",
            "Adding\u{2026}",
            p,
            13.0,
            12.0,
            4.0,
        ))
        .into_any_element();
    }
    if app.mods.is_installed(port_id, &entry.id) {
        return widgets::status_chip("Added", widgets::Tone::Success, p).into_any_element();
    }
    let (port, module) = (port_id.clone(), entry.id.clone());
    widgets::secondary_icon_button_sized(id, "icons/plus.svg", "Add", p, 13.0, 12.0, 4.0)
        .tooltip(super::ports::tip(&format!("Add to {port_name}"), p))
        .on_click(cx.listener(move |this, _, _, cx| {
            // The card under the button would open the mod's page.
            cx.stop_propagation();
            this.install_mod_action(&module, &port, cx);
        }))
        .pad_focus()
        .into_any_element()
}

fn players_line(app: &LauncherApp, entry: &ModEntry, id: &str, p: &Palette) -> Option<Div> {
    let (yes, n) = players(app, entry, id)?;
    Some(widgets::meta_text(
        format!("{yes} of {n} players say it works"),
        p,
    ))
}

/// How a mod does on this PC's ports, in a few words.
fn verdict(
    app: &LauncherApp,
    entry: &ModEntry,
    ports: &[(String, String)],
) -> (String, widgets::Tone) {
    let names = |wanted: fn(&ModAnswer) -> bool| {
        ports
            .iter()
            .filter(|(id, name)| answer(app, entry, id, name).as_ref().is_some_and(wanted))
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
    };
    let works = names(ModAnswer::works);
    if !works.is_empty() {
        return (
            format!("Works on {}", works.join(", ")),
            widgets::Tone::Success,
        );
    }
    let broken = names(ModAnswer::broken);
    if !broken.is_empty() {
        return (
            format!("Broken on {}", broken.join(", ")),
            widgets::Tone::Danger,
        );
    }
    ("Not tested yet".to_owned(), widgets::Tone::Neutral)
}

fn verdict_line(
    app: &LauncherApp,
    entry: &ModEntry,
    ports: &[(String, String)],
    p: &Palette,
) -> Div {
    let (text, tone) = verdict(app, entry, ports);
    div()
        .min_w(px(0.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(11.0))
        .text_color(rgb(p.muted))
        .child(
            div()
                .flex_none()
                .size(px(8.0))
                .rounded_full()
                .bg(rgb(widgets::tone_color(tone, p))),
        )
        .child(div().min_w(px(0.0)).truncate().child(text))
}

/// The big picture at the top of Discover: the first mod of the list.
fn spotlight(
    app: &LauncherApp,
    entry: &ModEntry,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let id = entry.id.clone();
    div()
        .relative()
        .w_full()
        .h(px(260.0))
        .rounded(px(16.0))
        .bg(rgb(p.panel))
        .map(|card| widgets::raised(card, p))
        .child(picture(entry, (15.0, 15.0)))
        .child(art::shade(15.0, p))
        .child(
            div()
                .relative()
                .size_full()
                .p(px(24.0))
                .flex()
                .flex_col()
                .justify_end()
                .child(widgets::eyebrow(
                    match app.mods_sort {
                        ModSort::MostUsed => "MOST USED RIGHT NOW",
                        ModSort::MostStars => "MOST STARRED",
                        ModSort::Newest => "JUST LISTED",
                        ModSort::Name => "FIRST IN THE LIST",
                    },
                    p,
                ))
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(32.0))
                        .line_height(px(40.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .truncate()
                        .child(as_is(entry.name.clone())),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .max_w(px(560.0))
                        .max_h(px(36.0))
                        .overflow_hidden()
                        .text_size(px(13.0))
                        .text_color(rgb(p.tab))
                        .child(as_is(entry.blurb().to_owned())),
                )
                .child(
                    div()
                        .mt(px(12.0))
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(add_button(app, "top", entry, ports, p, cx))
                        .child(
                            widgets::secondary_button_sized(
                                "mod-spotlight-open",
                                "Details",
                                p,
                                13.0,
                                12.0,
                                4.0,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mods_detail = Some(id.clone());
                                super::super::pad::reset_focus();
                                cx.notify();
                            }))
                            .pad_focus(),
                        )
                        .child(verdict_line(app, entry, ports, p)),
                ),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn mod_card(
    app: &LauncherApp,
    entry: &ModEntry,
    index: usize,
    entrance: Option<u64>,
    card_width: f32,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let id = entry.id.clone();
    let line = if entry.stars > 0 {
        format!("{}  \u{00b7}  \u{2605} {}", entry.owner(), entry.stars)
    } else {
        entry.owner().to_owned()
    };
    div()
        .id(SharedString::from(format!("mod-card-{}", entry.id)))
        .role(Role::Button)
        .aria_label(SharedString::from(format!("Open {}", entry.name)))
        .cursor_pointer()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(card_width))
        .h(px(CARD_HEIGHT))
        .rounded(px(16.0))
        .bg(rgb(p.panel))
        .map(|card| widgets::raised(card, p))
        .hover(|style| style.border_color(rgb(p.muted)).bg(rgb(p.panel2)))
        .active(|style| style.opacity(0.9))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(150.0))
                .child(picture(entry, (15.0, 0.0)))
                .child(
                    div()
                        .absolute()
                        .top(px(12.0))
                        .left(px(12.0))
                        .child(widgets::pill(nice(&entry.category))),
                ),
        )
        .child(
            div()
                .flex_1()
                .p(px(16.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(as_is(entry.name.clone())),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(line),
                )
                .child(
                    div()
                        .mt(px(8.0))
                        .h(px(36.0))
                        .overflow_hidden()
                        .text_size(px(13.0))
                        .text_color(rgb(p.tab))
                        .child(as_is(entry.blurb().to_owned())),
                )
                .child(
                    div()
                        .mt(px(12.0))
                        .min_h(px(32.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(verdict_line(app, entry, ports, p).flex_1())
                        .child(
                            div()
                                .flex_none()
                                .child(add_button(app, "card", entry, ports, p, cx)),
                        ),
                ),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.mods_detail = Some(id.clone());
            super::super::pad::reset_focus();
            cx.notify();
        }))
        .pad_focus_ring(16.0)
        .map(|card| match entrance {
            Some(seq) => card
                .with_animation(
                    SharedString::from(format!("mod-card-in-{}-{seq}", entry.id)),
                    widgets::stagger_animation(index),
                    |el, v| el.opacity(v).top(px(12.0 * (1.0 - v))),
                )
                .into_any_element(),
            None => card.into_any_element(),
        })
}

/// Everything added to this PC's ports, each with a switch.
fn my_mods(
    app: &LauncherApp,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let query = app.mods_search.trim().to_lowercase();
    let mut page = div().w_full().flex().flex_col().gap(px(16.0));
    let mut any = false;
    for (port_id, port_name) in ports {
        if app
            .mods_chosen_port
            .as_deref()
            .is_some_and(|chosen| !chosen.eq_ignore_ascii_case(port_id))
        {
            continue;
        }
        let mut mods: Vec<&InstalledMod> = app
            .mods
            .on_port(port_id)
            .filter(|item| query.is_empty() || item.name.to_lowercase().contains(&query))
            .collect();
        if mods.is_empty() {
            continue;
        }
        any = true;
        mods.sort_by_key(|item| item.name.to_lowercase());
        let on = mods.iter().filter(|item| !item.off).count();
        let running = vl_services::install::is_running(port_id);
        let mut card = widgets::panel_card(p, 16.0)
            .w_full()
            .p(px(16.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(port_name.clone()),
                    )
                    .child(widgets::meta_text(
                        if running {
                            "Close the port to change its mods".to_owned()
                        } else {
                            format!("{on} of {} on", mods.len())
                        },
                        p,
                    )),
            );
        card = card.child(set_row(app, port_id, port_name, running, p, cx));
        for item in mods {
            card = card.child(my_mod_row(app, item, running, p, cx));
        }
        page = page.child(card);
    }
    if let Some((port_id, port_name)) = ports.iter().find(|(id, _)| {
        app.mods_chosen_port
            .as_deref()
            .is_some_and(|chosen| chosen.eq_ignore_ascii_case(id))
    }) {
        let mut others = app.mods.elsewhere(port_id);
        others.retain(|(entry, _)| query.is_empty() || entry.name.to_lowercase().contains(&query));
        if !others.is_empty() {
            any = true;
            page = page.child(from_other_ports(
                app, port_id, port_name, &others, ports, p, cx,
            ));
        }
    }
    if !any {
        let (line, button) = if query.is_empty() {
            (
                "Mods you add show up here, each with its own switch.",
                "Find a mod",
            )
        } else {
            ("None of your mods matches this search.", "Clear search")
        };
        let searching = !query.is_empty();
        page = page.child(
            widgets::empty_state("icons/mods.svg", line, "", p).child(
                div().mt(px(16.0)).child(
                    widgets::secondary_button("mods-mine-empty", button, p)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mods_search.clear();
                            this.mods_show_installed = searching;
                            cx.notify();
                        }))
                        .pad_focus(),
                ),
            ),
        );
    }
    page
}

/// Mods you use on other ports, one press away from this one.
fn from_other_ports(
    app: &LauncherApp,
    port_id: &str,
    port_name: &str,
    others: &[(&ModEntry, Vec<&str>)],
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let running = vl_services::install::is_running(port_id);
    let mut card = widgets::panel_card(p, 16.0)
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(8.0))
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child("On your other ports"),
        );
    for (entry, on) in others {
        let names = on
            .iter()
            .map(|id| {
                ports
                    .iter()
                    .find(|(port, _)| port.eq_ignore_ascii_case(id))
                    .map_or(*id, |(_, name)| name.as_str())
            })
            .collect::<Vec<_>>()
            .join(", ");
        let busy = app
            .tasks
            .contains_key(&format!("mod-install:{}:{port_id}", entry.id));
        let add = widgets::secondary_icon_button_sized(
            SharedString::from(format!("mod-also-{port_id}-{}", entry.id)),
            "icons/plus.svg",
            format!("Add to {port_name}"),
            p,
            13.0,
            12.0,
            4.0,
        );
        card = card.child(
            div()
                .py(px(12.0))
                .border_t_1()
                .border_color(rgb(p.line))
                .flex()
                .items_center()
                .gap(px(12.0))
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
                                .child(as_is(entry.name.clone())),
                        )
                        .child(widgets::meta_text(format!("On {names}"), p).truncate()),
                )
                .child(if running || busy {
                    widgets::disabled(add)
                } else {
                    let (module, port) = (entry.id.clone(), port_id.to_owned());
                    add.on_click(cx.listener(move |this, _, _, cx| {
                        this.install_mod_action(&module, &port, cx);
                    }))
                    .pad_focus()
                }),
        );
    }
    card
}

/// The saved sets of one port: press one to switch to it.
fn set_row(
    app: &LauncherApp,
    port_id: &str,
    port_name: &str,
    running: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let now = || {
        app.mods
            .on_port(port_id)
            .map(|item| (item.mod_id.as_str(), !item.off))
    };
    let locked = running
        || app.tasks.keys().any(|task| {
            task == &format!("mod-set:{port_id}")
                || (task.starts_with("mod-") && task.ends_with(&format!(":{port_id}")))
        });
    let chip = |id: String, label: String, on: bool| {
        div()
            .id(SharedString::from(id))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Mod set {label}")))
            .flex_none()
            .px(px(12.0))
            .py(px(4.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(if on { p.accent } else { p.line }))
            .bg(rgb(p.panel2))
            .text_size(px(13.0))
            .text_color(rgb(if on { p.text } else { p.tab }))
            .when(on, |this| {
                this.child(
                    svg()
                        .flex_none()
                        .path("icons/check.svg")
                        .size(px(12.0))
                        .text_color(rgb(p.accent)),
                )
            })
            .child(label)
    };
    let none_on = !now().any(|(_, on)| on);
    let mut row = div()
        .mb(px(12.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(widgets::meta_text("Sets".to_owned(), p));
    let mut current = none_on.then_some(None);
    let sets = app
        .mod_sets
        .iter()
        .filter(|set| set.port.eq_ignore_ascii_case(port_id));
    let choices = sets
        .map(|set| {
            let on = vl_services::mod_sets::is_current(set, now());
            (Some(set.name.clone()), on)
        })
        .chain([(None, none_on)]);
    for (index, (name, on)) in choices.enumerate() {
        let label = name.clone().unwrap_or_else(|| "No mods".to_owned());
        let on = on && (name.is_none() || !none_on);
        if on {
            current = Some(name.clone());
        }
        let item = chip(format!("mod-set-{port_id}-{index}"), label, on);
        row = row.child(if locked {
            item.opacity(0.5)
        } else {
            let port = port_id.to_owned();
            item.cursor_pointer()
                .hover(|style| style.text_color(rgb(p.text)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.use_mod_set(&port, name.as_deref(), cx);
                }))
                .pad_focus_ring(10.0)
        });
    }
    match current {
        // What is on now has no name yet.
        None => {
            let (port, shown) = (port_id.to_owned(), port_name.to_owned());
            row.child(
                widgets::ghost_button_sized(
                    SharedString::from(format!("mod-set-save-{port_id}")),
                    "Save as a set",
                    p,
                    13.0,
                    12.0,
                    4.0,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_dialog(
                        DialogState::prompt(
                            "Save a mod set",
                            format!("Remembers which mods are on for {shown}, so one press brings them back."),
                            &["Name"],
                            &[""],
                            "Save",
                            DialogAction::SaveModSet {
                                port_id: port.clone(),
                            },
                        ),
                        window,
                        cx,
                    );
                }))
                .pad_focus(),
            )
        }
        Some(Some(name)) => {
            let port = port_id.to_owned();
            row.child(
                widgets::ghost_button_sized(
                    SharedString::from(format!("mod-set-delete-{port_id}")),
                    "Delete this set",
                    p,
                    13.0,
                    12.0,
                    4.0,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.delete_mod_set(&port, &name, cx);
                }))
                .pad_focus(),
            )
        }
        Some(None) => row,
    }
}

fn my_mod_row(
    app: &LauncherApp,
    item: &InstalledMod,
    running: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let entry = app
        .mods
        .mods
        .iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(&item.mod_id));
    let key = format!("{}-{}", item.port_id, item.mod_id);
    let name = if item.name.trim().is_empty() {
        item.mod_id.clone()
    } else {
        item.name.clone()
    };
    let update = entry.filter(|entry| is_newer(&entry.release_tag, &item.version));
    let busy = ["mod-install", "mod-remove", "mod-switch"]
        .iter()
        .any(|task| {
            app.tasks
                .contains_key(&format!("{task}:{}:{}", item.mod_id, item.port_id))
        });
    let locked = running || busy || app.tasks.contains_key(&format!("mod-set:{}", item.port_id));
    let ids = || (item.mod_id.clone(), item.port_id.clone());
    let detail = match update {
        Some(entry) => format!("{}  \u{00b7}  {} is out", item.version, entry.release_tag),
        None => item.version.clone(),
    };

    let title = name.clone();
    let mut toggle = div()
        .id(SharedString::from(format!("mod-switch-{key}")))
        .role(Role::Button)
        .aria_label(SharedString::from(format!("Turn {name} on or off")))
        .flex_none()
        .child(widgets::switch(
            SharedString::from(format!("mod-switch-knob-{key}")),
            !item.off,
            p,
        ));
    if locked {
        toggle = toggle.opacity(0.5);
    } else {
        let (module, port) = ids();
        let turn_on = item.off;
        toggle = toggle
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.switch_mod_action(&module, &port, turn_on, cx);
            }))
            .pad_focus_ring(10.0);
    }
    let report = app
        .mod_reports
        .get(&mod_info::key(&item.port_id, &item.mod_id));
    let mut row = div()
        .py(px(12.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(toggle)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if item.off { p.muted } else { p.text }))
                        .child(name),
                )
                .child(
                    widgets::meta_text(
                        if item.waiting {
                            let other = if item.engine == "native" {
                                "Native"
                            } else {
                                "Classic"
                            };
                            format!("Waits until you play {other}  \u{00b7}  {detail}")
                        } else if item.off {
                            format!("Off  \u{00b7}  {detail}")
                        } else {
                            detail
                        },
                        p,
                    )
                    .truncate(),
                )
                .children(
                    report
                        .into_iter()
                        .flat_map(report_lines)
                        .map(|(text, tone)| {
                            div()
                                .mt(px(4.0))
                                .text_size(px(11.0))
                                .text_color(rgb(widgets::tone_color(tone, p)))
                                .child(text)
                        }),
                ),
        );
    let two_versions = app
        .ports
        .rows
        .iter()
        .any(|row| row.native.is_some() && row.id.eq_ignore_ascii_case(&item.port_id));
    // The loader is there for every mod.
    if two_versions && !locked && !item.mod_id.eq_ignore_ascii_case("vise") {
        const VERSIONS: [(&str, &str); 3] = [
            ("", "Native and Classic"),
            ("native", "Native only"),
            ("classic", "Classic only"),
        ];
        let now = VERSIONS
            .iter()
            .find(|(value, _)| *value == item.engine)
            .map_or(VERSIONS[0].1, |(_, label)| label);
        let (module, port) = ids();
        row = row.child(dropdown::choice(
            app,
            format!("mod-version-{key}"),
            170.0,
            now,
            "Which version of the port this mod is for",
            VERSIONS
                .iter()
                .map(|(value, label)| ((*label).to_owned(), *value == item.engine))
                .collect(),
            p,
            cx,
            move |this, index, cx| {
                if let Some((value, _)) = VERSIONS.get(index) {
                    this.set_mod_engine(&module, &port, value, cx);
                }
            },
        ));
    }
    if let Some(entry) = entry {
        let id = entry.id.clone();
        row = row.child(
            widgets::ghost_button_sized(
                SharedString::from(format!("mod-about-{key}")),
                "About",
                p,
                13.0,
                12.0,
                4.0,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mods_detail = Some(id.clone());
                super::super::pad::reset_focus();
                cx.notify();
            }))
            .pad_focus(),
        );
    }
    if report.is_some_and(|report| report.has_settings) {
        let ((module, port), title) = (ids(), title.clone());
        row = row.child(
            widgets::ghost_icon_button_sized(
                SharedString::from(format!("mod-settings-{key}")),
                "icons/sliders.svg",
                "Settings",
                p,
                13.0,
                12.0,
                4.0,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_mod_settings(&module, &port, &title, cx);
            }))
            .pad_focus(),
        );
    }
    if update.is_some() && !locked {
        let (module, port) = ids();
        row = row.child(
            widgets::secondary_icon_button_sized(
                SharedString::from(format!("mod-update-{key}")),
                "icons/download.svg",
                "Update",
                p,
                13.0,
                12.0,
                4.0,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.install_mod_action(&module, &port, cx);
            }))
            .pad_focus(),
        );
    }
    if !item.off && !item.waiting {
        let (module, port) = ids();
        row = row.child(
            widgets::ghost_button_sized(
                SharedString::from(format!("mod-check-{key}")),
                "Check files",
                p,
                13.0,
                12.0,
                4.0,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.verify_mod_action(&module, &port, cx);
            }))
            .pad_focus(),
        );
    }
    let remove = widgets::ghost_icon_button_sized(
        SharedString::from(format!("mod-drop-{key}")),
        "icons/trash.svg",
        "Remove",
        p,
        13.0,
        12.0,
        4.0,
    );
    row.child(if locked {
        widgets::disabled(remove)
    } else {
        let (module, port) = ids();
        remove
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remove_mod_action(&module, &port, cx);
            }))
            .pad_focus()
    })
}

/// What the last run of the port and the other mods say about this one.
fn report_lines(report: &mod_info::ModReport) -> Vec<(String, widgets::Tone)> {
    use widgets::Tone;
    let mut lines = Vec::new();
    match &report.last_run {
        Some(LastRun::Loaded) => {
            lines.push(("Loaded the last time you played".into(), Tone::Success))
        }
        Some(LastRun::PassedTo(host)) => lines.push((
            format!("Found the last time you played, and passed on to {host}"),
            Tone::Success,
        )),
        Some(LastRun::Failed(why)) => lines.push((
            format!("Did not load the last time you played: {why}"),
            Tone::Danger,
        )),
        Some(LastRun::Missing) => lines.push((
            "The port did not load it the last time you played".into(),
            Tone::Warning,
        )),
        None => {}
    }
    if !report.shares_with.is_empty() {
        lines.push((
            format!(
                "Brings the same files as {}, so one of them may not work",
                report.shares_with.join(", ")
            ),
            Tone::Warning,
        ));
    }
    lines
}

/// Whether the listed version has higher numbers than the one here. Names without numbers, such
/// as "nightly", never count as newer.
fn is_newer(listed: &str, here: &str) -> bool {
    let numbers = |text: &str| -> Vec<u64> {
        text.split(|c: char| !c.is_ascii_digit())
            .filter_map(|part| part.parse().ok())
            .collect()
    };
    let (listed, here) = (numbers(listed), numbers(here));
    !here.is_empty() && listed > here
}

fn render_catalogue(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let ports = installed_ports(app);
    let chosen_port = app
        .mods_chosen_port
        .clone()
        .filter(|id| ports.iter().any(|(port, _)| port.eq_ignore_ascii_case(id)));
    let works_port = chosen_port.clone();
    let shown: Vec<&ModEntry> = app
        .mods
        .catalogue(&app.mods_search, None, app.mods_sort)
        .into_iter()
        .filter(|entry| {
            app.mods_kind
                .as_deref()
                .is_none_or(|kind| nice(&entry.category) == kind)
        })
        .filter(|entry| {
            if app.mods_show_works {
                let works = |id: &str, name: &str| {
                    answer(app, entry, id, name).is_some_and(|answer| answer.works())
                };
                match works_port.as_deref() {
                    Some(id) => {
                        let name = ports
                            .iter()
                            .find(|(port, _)| port.eq_ignore_ascii_case(id))
                            .map(|(_, name)| name.as_str())
                            .unwrap_or("");
                        works(id, name)
                    }
                    None => ports.iter().any(|(id, name)| works(id, name)),
                }
            } else {
                true
            }
        })
        .collect();
    let count = app.mods.mods.len();
    let page_seq = app.page_anim_seq.get();
    let catalogue_key = format!(
        "{page_seq}|{}|{:?}|{:?}|{}|{}",
        app.mods_search,
        app.mods_sort,
        app.mods_kind,
        app.mods_show_works,
        chosen_port.as_deref().unwrap_or("")
    );
    {
        let mut key = app.mods_page_key.borrow_mut();
        if *key != catalogue_key {
            // The part after the page's number: coming back from a mod keeps the place.
            if key.split_once('|').map(|(_, list)| list)
                != catalogue_key.split_once('|').map(|(_, list)| list)
            {
                app.mods_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
            }
            *key = catalogue_key;
            app.mods_opened.set(std::time::Instant::now());
        }
    }
    // Cards that scroll into view later are simply there.
    let entrance =
        (app.mods_opened.get().elapsed() < Duration::from_millis(700)).then_some(page_seq);
    let total = shown.len();
    let top_pick = shown
        .first()
        .filter(|_| app.mods_search.trim().is_empty())
        .map(|entry| spotlight(app, entry, &ports, p, cx));

    // Window less the menu and the page padding.
    let grid = app.window_width.get() - MENU_WIDTH - 48.0;
    let columns = widgets::card_columns(grid);
    // One pixel spare, so rounding never drops the last card of a row.
    let card_width = ((grid - CARD_GAP * (columns - 1) as f32) / columns as f32 - 1.0).floor();
    let rows = total.div_ceil(columns);
    // What stands above the cards: the heading, the search row and the big picture.
    // shortcut: about right, the spare rows cover the rest; measure it if that part grows.
    let head = if top_pick.is_some() { 430.0 } else { 154.0 }
        + if vl_services::mac::ON_MAC { 60.0 } else { 0.0 };
    let scrolled = -f32::from(app.mods_scroll.offset().y);
    // Not known before the page was drawn once; then as tall as a large screen.
    let window = match f32::from(app.mods_scroll.bounds().size.height) {
        height if height > 0.0 => height,
        _ => 1400.0,
    };
    let drawn = rows_to_draw(rows, scrolled - head, window);
    let row_height = CARD_HEIGHT + CARD_GAP;
    let mut cards = div()
        .flex()
        .flex_col()
        .gap(px(CARD_GAP))
        .pt(px(drawn.start as f32 * row_height))
        .pb(px((rows - drawn.end) as f32 * row_height));
    for row in drawn {
        let start = row * columns;
        let mut line = div().flex().gap(px(CARD_GAP));
        for (column, entry) in shown[start..(start + columns).min(total)]
            .iter()
            .enumerate()
        {
            line = line.child(mod_card(
                app,
                entry,
                start + column,
                entrance,
                card_width,
                &ports,
                p,
                cx,
            ));
        }
        cards = cards.child(line);
    }
    if shown.is_empty() {
        let (line, button) = if count == 0 {
            (
                "The mod list could not be read.",
                widgets::secondary_icon_button(
                    "mods-empty-refresh",
                    "icons/refresh.svg",
                    "Refresh",
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| this.refresh_mods_live(true, cx))),
            )
        } else {
            (
                "No mod matches this search.",
                widgets::secondary_button("mods-empty-clear", "Show all mods", p).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.mods_search.clear();
                        this.mods_kind = None;
                        this.mods_show_works = false;
                        cx.notify();
                    }),
                ),
            )
        };
        cards = cards.child(
            widgets::empty_state("icons/mods.svg", line, "", p)
                .child(div().mt(px(16.0)).child(button.pad_focus())),
        );
    }

    let mine = app.mods_show_installed;
    let line = if mine {
        "Switch a mod off to test without it. Its files are kept and come back when you switch it on."
            .to_owned()
    } else if app.mods.offline {
        "Showing the copy saved with the launcher; the live list could not be read.".to_owned()
    } else {
        format!(
            "{} from PortWatch",
            vl_core::count_text(total, "community mod")
        )
    };
    let content = div()
        .w_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(if mine {
                            "Installed mods"
                        } else {
                            "Discover mods"
                        }),
                )
                .child(widgets::meta_text(line, p)),
        )
        .when(vl_services::mac::ON_MAC, |page| {
            page.child(note_card(NO_MAC_MODS.to_owned(), p))
        })
        .child(search_and_sort(app, p, cx))
        .map(|page| {
            if mine {
                page.child(my_mods(app, &ports, p, cx))
            } else {
                page.when_some(top_pick, |page, pick| page.child(pick))
                    .child(cards)
            }
        });
    let scroll = div()
        .id(if mine {
            "mods-mine-scroll"
        } else {
            "mods-scroll"
        })
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_y_scroll()
        .when(!mine, |page| page.track_scroll(&app.mods_scroll))
        .child(content);
    page_root(
        div()
            .relative()
            .size_full()
            .flex()
            .child(side_menu(app, &ports, p, cx))
            .child(scroll),
        p,
    )
}

fn detail_row(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .py(px(4.0))
        .flex()
        .items_start()
        .child(
            div()
                .w(px(92.0))
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(value),
        )
}

fn note_card(text: String, p: &Palette) -> Div {
    widgets::panel_card(p, 16.0)
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(text),
        )
}

fn render_detail(
    app: &LauncherApp,
    entry: &ModEntry,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let ports = installed_ports(app);
    let ranked = rank_ports(app, entry, &ports);

    let top = div()
        .flex()
        .items_center()
        .justify_between()
        .mb(px(12.0))
        .child(
            widgets::secondary_icon_button("mods-back", "icons/arrow-left.svg", "All mods", p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.mods_detail = None;
                    super::super::pad::reset_focus();
                    cx.notify();
                }))
                .pad_focus(),
        )
        .child(
            widgets::secondary_icon_button(
                "mod-open-github",
                "icons/github.svg",
                if entry.repo_url.is_empty() {
                    "Open on GitHub"
                } else {
                    "Open its page"
                },
                p,
            )
            .on_click(cx.listener({
                let url = entry.web_url();
                move |this, _, _, cx| {
                    if url.is_empty() {
                        this.show_info("No repository", "This mod has no repository link.");
                    } else if let Err(error) = vl_platform::open_url(&url) {
                        this.show_info("Could not open the link", error);
                    }
                    cx.notify();
                }
            }))
            .pad_focus(),
        );

    let mut pills = div()
        .mt(px(8.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(widgets::pill(nice(&entry.category)));
    if entry.stars > 0 {
        pills = pills.child(widgets::pill(format!("\u{2605} {}", entry.stars)));
    }
    if !entry.licence.trim().is_empty() {
        pills = pills.child(widgets::pill(entry.licence.clone()));
    }
    if !entry.release_tag.trim().is_empty() {
        pills = pills.child(widgets::pill(entry.release_tag.clone()));
    }

    let hero = div()
        .relative()
        .w_full()
        .h(px(300.0))
        .mb(px(16.0))
        .rounded(px(16.0))
        .bg(rgb(p.panel))
        .map(|card| widgets::raised(card, p))
        .child(picture(entry, (15.0, 15.0)))
        .child(art::shade(15.0, p))
        .child(
            div()
                .relative()
                .size_full()
                .p(px(24.0))
                .flex()
                .flex_col()
                .justify_end()
                .child(
                    div()
                        .text_size(px(32.0))
                        .line_height(px(40.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .truncate()
                        .child(as_is(entry.name.clone())),
                )
                .child(widgets::meta_text(format!("by {}", entry.owner()), p))
                .child(pills),
        );
    let lead = entry.lead_text().trim().to_owned();

    let mut content = div()
        .w_full()
        .pt(px(16.0))
        .pb(px(24.0))
        .pl(px(24.0))
        .pr(px(24.0))
        .flex()
        .flex_col()
        .child(top)
        .child(hero)
        .when(!lead.is_empty(), |this| {
            this.child(
                div()
                    .mb(px(16.0))
                    .max_w(px(820.0))
                    .text_size(px(16.0))
                    .text_color(rgb(p.tab))
                    .child(lead),
            )
        });

    if !entry.installable {
        content = content.child(note_card(
            "This is a launcher or tool, not a mod that drops into a port, so it is opened from its repository."
                .to_owned(),
            p,
        ));
        return detail_root(content, p);
    }
    if let Some(rule) = app.mods.rule(&entry.id)
        && rule.blocked
    {
        content = content.child(note_card(
            format!(
                "{} Its own page has the instructions.",
                rule.blocked_reason()
            ),
            p,
        ));
        return detail_root(content, p);
    }
    let rule_note = app
        .mods
        .rule(&entry.id)
        .map(|rule| rule.note.trim())
        .filter(|note| !note.is_empty())
        .map(str::to_owned);

    // ---- left column: about + compatibility ----
    let about = widgets::panel_card(p, 16.0)
        .w_full()
        .mb(px(12.0))
        .pt(px(16.0))
        .pb(px(16.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("ABOUT", p))
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(13.0))
                .line_height(px(20.0))
                .text_color(rgb(p.muted))
                .child(as_is(entry.about_text().to_owned())),
        );

    let mut compat = widgets::panel_card(p, 16.0)
        .w_full()
        .py(px(16.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("COMPATIBILITY", p))
                .child(widgets::meta_text("on your installed ports", p)),
        );
    if ranked.is_empty() {
        compat = compat.child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child("No port is installed yet. Install one, then come back."),
        );
    } else {
        let mut grid = div().flex().flex_col().gap(px(8.0));
        for pair in ranked.chunks(2) {
            let mut row = div().flex().items_center().gap(px(16.0));
            for port in pair {
                let (id, name) = (&port.0, &port.1);
                let (text, tone) = answer_status(answer(app, entry, id, name).as_ref(), p);
                let color = widgets::tone_color(tone, p);
                row = row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .size(px(7.0))
                                .flex_shrink_0()
                                .rounded(px(99.0))
                                .bg(rgb(color))
                                .mr(px(8.0)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(
                                    div()
                                        .font_family(super::super::fonts::mono())
                                        .text_size(px(13.0))
                                        .text_color(rgb(p.text))
                                        .truncate()
                                        .child(name.clone()),
                                )
                                .children(players_line(app, entry, id, p)),
                        )
                        .child(
                            div()
                                .ml(px(8.0))
                                .flex_shrink_0()
                                .child(widgets::status_chip(text, tone, p)),
                        ),
                );
            }
            grid = grid.child(row);
        }
        compat = compat.child(grid);
    }

    let left = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(about)
        .child(compat);

    // ---- right column: install + details ----
    let chosen = app
        .mods_chosen_port
        .as_deref()
        .and_then(|id| {
            ranked
                .iter()
                .find(|(port, _)| port.eq_ignore_ascii_case(id))
                .copied()
        })
        .or_else(|| {
            ranked
                .iter()
                .find(|(port, _)| app.mods.is_installed(port, &entry.id))
                .copied()
        })
        .or_else(|| ranked.first().copied());
    let install_copy = if vl_services::mac::ON_MAC {
        NO_MAC_MODS
    } else if ports.is_empty() {
        "Install a port first; the mod goes into that port's own mods folder."
    } else {
        "Pick the port this mod should go into from the list."
    };
    let chosen_name = chosen
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| "No installed port".to_owned());
    let installed_on_chosen = chosen.is_some_and(|(id, _)| app.mods.is_installed(id, &entry.id));
    let install_label = if installed_on_chosen {
        "Reinstall"
    } else {
        "Download and add"
    };
    let chosen_list: Vec<(String, String)> = ranked
        .iter()
        .map(|(id, name)| (id.clone(), name.clone()))
        .collect();
    let port_options: Vec<(String, bool)> = chosen_list
        .iter()
        .map(|(id, name)| {
            (
                format!("{name} ({id})"),
                chosen.is_some_and(|(chosen_id, _)| chosen_id.eq_ignore_ascii_case(id)),
            )
        })
        .collect();

    let mut install = widgets::panel_card(p, 16.0)
        .w_full()
        .mb(px(12.0))
        .pt(px(16.0))
        .pb(px(16.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("INSTALL", p))
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(install_copy),
        )
        .child(
            dropdown::choice(
                app,
                "mod-port-pick",
                316.0,
                chosen_name,
                "Choose install port",
                port_options,
                p,
                cx,
                move |this, index, cx| {
                    if let Some((id, _)) = chosen_list.get(index) {
                        this.mods_chosen_port = Some(id.clone());
                    }
                    cx.notify();
                },
            )
            .mt(px(12.0)),
        );
    if let Some((id, name)) = chosen {
        let (text, tone) = answer_status(answer(app, entry, id, name).as_ref(), p);
        install = install.children(players_line(app, entry, id, p)).child(
            div()
                .mt(px(8.0))
                .flex()
                .child(widgets::status_chip(text, tone, p)),
        );
    }

    let install_icon = if installed_on_chosen {
        "icons/refresh.svg"
    } else {
        "icons/download.svg"
    };
    let mut install_button =
        widgets::action_button("mod-install", Some(install_icon), install_label, true, p)
            .w_full()
            .mt(px(12.0));
    if let Some((port_id, _)) = chosen {
        let port_id = port_id.clone();
        let mod_id = entry.id.clone();
        install_button = install_button
            .on_click(cx.listener(move |this, _, _, cx| {
                this.install_mod_action(&mod_id, &port_id, cx);
            }))
            .pad_focus();
    } else {
        install_button = widgets::disabled(install_button);
    }
    let version = chosen.filter(|(id, _)| {
        app.ports
            .rows
            .iter()
            .any(|row| row.native.is_some() && row.id.eq_ignore_ascii_case(id))
    });
    // The loader is there for every mod.
    if let Some((port_id, _)) = version.filter(|_| !entry.id.eq_ignore_ascii_case("vise")) {
        let there = app
            .mods
            .on_port(port_id)
            .find(|item| item.mod_id.eq_ignore_ascii_case(&entry.id));
        // A mod that is there has its own version; before that, it is the one for new mods.
        let choices: Vec<(&'static str, &'static str)> = NEW_MOD_VERSIONS
            .into_iter()
            .filter(|(value, _)| there.is_none() || *value != "current")
            .collect();
        let now = there.map_or_else(
            || app.snapshot.settings.string(NEW_MODS_FOR).unwrap_or(""),
            |item| item.engine.as_str(),
        );
        let label = choices
            .iter()
            .find(|(value, _)| *value == now)
            .map_or(choices[0].1, |(_, label)| *label);
        let target = there.map(|item| (item.mod_id.clone(), item.port_id.clone()));
        install = install.child(
            dropdown::choice(
                app,
                "mod-version-pick",
                316.0,
                label,
                "Which version of the port this mod is for",
                choices
                    .iter()
                    .map(|(value, label)| ((*label).to_owned(), *value == now))
                    .collect(),
                p,
                cx,
                move |this, index, cx| {
                    let Some((value, _)) = choices.get(index) else {
                        return;
                    };
                    match &target {
                        Some((module, port)) => this.set_mod_engine(module, port, value, cx),
                        None => this.set_setting(NEW_MODS_FOR, (*value).into(), cx),
                    }
                },
            )
            .mt(px(8.0)),
        );
    }
    // Removing and checking need the mod to be there.
    let on_port = chosen.filter(|_| installed_on_chosen);
    let mut remove_button =
        widgets::danger_icon_button("mod-remove", "icons/trash.svg", "Remove from this port", p)
            .w_full()
            .mt(px(4.0));
    if let Some((port_id, _)) = on_port {
        let port_id = port_id.clone();
        let mod_id = entry.id.clone();
        remove_button = remove_button
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.mods.is_installed(&port_id, &mod_id) {
                    this.remove_mod_action(&mod_id, &port_id, cx);
                } else {
                    this.show_info(
                        "Not installed there",
                        "This mod is not installed on that port.",
                    );
                    cx.notify();
                }
            }))
            .pad_focus();
    } else {
        remove_button = widgets::disabled(remove_button);
    }
    let mut verify_button =
        widgets::ghost_button_sized("mod-verify", "Verify files", p, 12.0, 10.0, 5.0)
            .w_full()
            .mt(px(4.0));
    if let Some((port_id, _)) = on_port {
        let port_id = port_id.clone();
        let mod_id = entry.id.clone();
        verify_button = verify_button
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.mods.is_installed(&port_id, &mod_id) {
                    this.verify_mod_action(&mod_id, &port_id, cx);
                } else {
                    this.show_info(
                        "Not installed there",
                        "This mod is not installed on that port.",
                    );
                    cx.notify();
                }
            }))
            .pad_focus();
    } else {
        verify_button = widgets::disabled(verify_button);
    }
    install = install
        .child(install_button)
        .child(remove_button)
        .child(verify_button);
    if let Some(note) = rule_note {
        install = install.child(
            div()
                .mt(px(8.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(note),
        );
    }

    let category = nice(&entry.category);
    let mut details = widgets::panel_card(p, 16.0)
        .w_full()
        .py(px(16.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .child(div().mb(px(8.0)).child(widgets::eyebrow("DETAILS", p)));
    if !category.is_empty() {
        details = details.child(detail_row("Category", category, p));
    }
    details = details.child(detail_row("Stars", entry.stars.to_string(), p));
    if !entry.licence.trim().is_empty() {
        details = details.child(detail_row("Licence", entry.licence.clone(), p));
    }
    if !entry.repo.trim().is_empty() {
        details = details.child(detail_row("Repository", entry.repo.clone(), p));
    }
    if !entry.release_tag.trim().is_empty() {
        details = details.child(detail_row("Release", entry.release_tag.clone(), p));
    }

    let right = div()
        .w(px(352.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(install)
        .child(details);
    content = content.child(
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(16.0))
            .child(left)
            .child(right),
    );

    detail_root(content, p)
}

fn detail_root(content: Div, p: &Palette) -> AnyElement {
    let scroll = div()
        .id("mod-detail-scroll")
        .relative()
        .size_full()
        .overflow_y_scroll()
        .child(content);
    page_root(scroll, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_near_the_window_are_drawn() {
        let row = CARD_HEIGHT + CARD_GAP;
        assert_eq!(rows_to_draw(0, 0.0, 800.0), 0..0);
        assert_eq!(rows_to_draw(100, -430.0, 800.0), 0..4);
        assert_eq!(rows_to_draw(100, 10.0 * row, 2.0 * row), 8..14);
        // Scrolled to the end, or past it after the list got shorter.
        assert_eq!(rows_to_draw(100, 98.0 * row, 2.0 * row), 96..100);
        assert_eq!(rows_to_draw(3, 98.0 * row, 2.0 * row), 3..3);
    }

    #[test]
    fn only_higher_version_numbers_count_as_an_update() {
        assert!(is_newer("v1.10.0", "v1.9.2"));
        assert!(!is_newer("v1.9.2", "1.9.2"));
        assert!(!is_newer("v1.0", "v2.0"));
        assert!(!is_newer("v2.0", "custom"));
        assert!(!is_newer("nightly", "v1.0"));
    }
}
