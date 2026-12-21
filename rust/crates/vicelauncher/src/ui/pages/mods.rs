use gpui::prelude::*;
use gpui::{
    AnimationExt as _, AnyElement, Context, Div, FontWeight, IntoElement, ObjectFit, Role,
    SharedString, div, img, px, relative, rgb, svg,
};

use super::super::actions::{DialogAction, DialogState, REPO_URL, SearchTarget};
use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::palette_extra::extra;
use super::super::widgets;

use vl_services::mods::{ModAnswer, ModEntry, ModSort};

fn sort_label(sort: ModSort) -> &'static str {
    match sort {
        ModSort::MostUsed => "Most used",
        ModSort::MostStars => "Most stars",
        ModSort::Newest => "Newest",
        ModSort::Name => "Name",
    }
}

/// WPF's BannerGradient: violet -> pink at 60% -> amber, top-left to bottom-right.
const BANNER_GRADIENT: [(u32, f32); 3] = [(0x5B3FE0, 0.0), (0xC93F8C, 0.6), (0xF29A6B, 1.0)];

fn nice(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Installed-manifest port ids plus the runner catalogue's ids, with catalogue display names.
fn installed_ports(app: &LauncherApp) -> Vec<(String, String)> {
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

fn rank_ports<'a>(entry: &ModEntry, ports: &'a [(String, String)]) -> Vec<&'a (String, String)> {
    let mut ranked: Vec<&(String, String)> = ports.iter().collect();
    ranked.sort_by(|a, b| {
        answer_rank(entry.answer_for(&a.0, &a.1))
            .cmp(&answer_rank(entry.answer_for(&b.0, &b.1)))
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    ranked
}

/// The Mods tab: PortWatch's catalogue or one mod's detail page.
pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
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

fn summary_cell(value: String, label: &'static str, color: u32, muted: u32) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(
            div()
                .font_family(super::super::fonts::mono())
                .text_size(px(23.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(value),
        )
        .child(
            div()
                .mt(px(2.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(muted))
                .child(label),
        )
}

fn summary_strip(app: &LauncherApp, ports: &[(String, String)], p: &Palette) -> Div {
    let extra_tokens = extra(p.id);
    let installable = app.mods.installable_count();
    let works = app
        .mods
        .mods
        .iter()
        .filter(|entry| entry.installable)
        .filter(|entry| ports.iter().any(|(id, name)| entry.works_on(id, name)))
        .count();
    let installed = app.mods.installed.len();
    let with_mods = app.mods.installed_ports.len();
    let mods_label = if with_mods == 1 {
        "PORT WITH MODS"
    } else {
        "PORTS WITH MODS"
    };

    widgets::gradient_frame(extra_tokens.session_accent, 14.0, 1.0, p)
        .w_full()
        .child(
            div()
                .w_full()
                .rounded(px(13.0))
                .bg(rgb(p.panel))
                .px(px(18.0))
                .py(px(14.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(summary_cell(
                    installable.to_string(),
                    "INSTALLABLE MODS",
                    p.accent,
                    p.muted,
                ))
                .child(summary_cell(
                    works.to_string(),
                    "WORK ON YOUR PC",
                    p.success,
                    p.muted,
                ))
                .child(summary_cell(
                    installed.to_string(),
                    "INSTALLED",
                    extra_tokens.chart2,
                    p.muted,
                ))
                .child(summary_cell(
                    with_mods.to_string(),
                    mods_label,
                    p.muted,
                    p.muted,
                )),
        )
}

fn labelled_col(caption: &'static str, child: impl IntoElement, p: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .child(widgets::eyebrow(caption, p))
        .child(div().mt(px(5.0)).child(child))
}

fn toolbar(
    app: &LauncherApp,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let search_active = app.search_target == Some(SearchTarget::Mods);
    let search_text = if app.mods_search.is_empty() && !search_active {
        "Search mods".to_owned()
    } else {
        app.mods_search.clone()
    };
    let show_label = if app.mods_show_installed {
        "Installed"
    } else if app.mods_show_works {
        "Works on my ports"
    } else {
        "All mods"
    };
    let chosen_port = app
        .mods_chosen_port
        .clone()
        .or_else(|| ports.first().map(|(id, _)| id.clone()));

    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(10.0))
        .child(labelled_col(
            "SEARCH",
            div()
                .id("mods-search")
                .role(Role::Button)
                .aria_label("Search mods")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.search_target = Some(SearchTarget::Mods);
                    window.focus(&this.input_focus, cx);
                    cx.notify();
                }))
                .child(
                    widgets::field_box(search_text, 250.0, false, p)
                        .border_color(if search_active { rgb(p.accent) } else { rgb(p.line) }),
                ),
            p,
        ))
        .child(labelled_col(
            "SORT",
            div()
                .id("mods-sort")
                .role(Role::Button)
                .aria_label("Sort mods")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.mods_sort = match this.mods_sort {
                        ModSort::MostUsed => ModSort::MostStars,
                        ModSort::MostStars => ModSort::Newest,
                        ModSort::Newest => ModSort::Name,
                        ModSort::Name => ModSort::MostUsed,
                    };
                    cx.notify();
                }))
                .child(widgets::field_box(sort_label(app.mods_sort), 150.0, true, p)),
            p,
        ))
        .child(labelled_col(
            "SHOW",
            div()
                .id("mods-show")
                .role(Role::Button)
                .aria_label("Filter mods")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.mods_show_installed {
                        this.mods_show_installed = false;
                        this.mods_show_works = false;
                    } else if this.mods_show_works {
                        this.mods_show_installed = true;
                        this.mods_show_works = false;
                    } else {
                        this.mods_show_installed = false;
                        this.mods_show_works = true;
                    }
                    cx.notify();
                }))
                .child(widgets::field_box(show_label, 190.0, true, p)),
            p,
        ))
        .child(labelled_col(
            " ",
            widgets::secondary_icon_button_sized(
                "mods-add-file",
                "icons/plus.svg",
                "Add a mod file\u{2026}",
                p,
                13.0,
                12.0,
                8.0,
            )
            .h(px(30.0))
            .min_h(px(30.0))
            .py(px(0.0))
            .on_click(cx.listener(move |this, _, window, cx| {
                let ports = installed_ports(this);
                if ports.is_empty() {
                    this.show_info("No installed port", "Install a port first, then add a mod to it.");
                    cx.notify();
                    return;
                }
                let Some(source) = this.pick_file(
                    "Choose a mod file or zip",
                    &[("Mods", &["zip", "dll", "asi", "luau"]), ("All files", &["*"])],
                ) else {
                    return;
                };
                let preferred = this
                    .mods_chosen_port
                    .clone()
                    .filter(|id| ports.iter().any(|(port, _)| port.eq_ignore_ascii_case(id)))
                    .unwrap_or_else(|| ports.first().map(|(id, _)| id.clone()).unwrap_or_default());
                let list = ports
                    .iter()
                    .map(|(id, name)| format!("{id} ({name})"))
                    .collect::<Vec<_>>()
                    .join(", ");
                this.open_dialog(
                    DialogState::prompt(
                        "Add a mod file",
                        format!("Enter the port id to add this file to. Installed ports: {list}"),
                        &["Port id", "Mod name"],
                        &[&preferred, ""],
                        "Add mod",
                        DialogAction::CustomModPick { source },
                    ),
                    window,
                    cx,
                );
            })),
            p,
        ))
        .child(labelled_col(
            " ",
            widgets::secondary_icon_button_sized(
                "mods-suggest",
                "icons/lightbulb.svg",
                "Suggest a mod",
                p,
                13.0,
                12.0,
                8.0,
            )
            .h(px(30.0))
            .min_h(px(30.0))
            .py(px(0.0))
            .on_click(cx.listener(|this, _, _, cx| {
                let url = format!(
                    "{REPO_URL}/issues/new?title={}&body={}",
                    "[Mod Suggestion] ",
                    "**Mod name:**%0A%0A**Port and build it is for:**%0A%0A**Link:**%0A%0A**What it does:**%0A"
                );
                if let Err(error) = vl_platform::open_url(&url) {
                    this.show_info("Could not open GitHub", error);
                    cx.notify();
                }
            })),
            p,
        ))
        .child(labelled_col(
            " ",
            widgets::ghost_icon_button("mods-refresh", "icons/refresh.svg", "Refresh", p)
                .h(px(30.0))
                .min_h(px(30.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_mods_live(cx);
                })),
            p,
        ))
        .child(div().size(px(0.0)).child(chosen_port.unwrap_or_default()))
}

fn banner(entry: &ModEntry, height: f32, p: &Palette) -> Div {
    let mut banner = div().relative().w_full().h(px(height)).child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .child(widgets::gradient_strip_corners(
                &BANNER_GRADIENT,
                135.0,
                false,
                (13.0, 13.0, 0.0, 0.0),
                p,
            )),
    );
    if let Some(path) = &entry.image_path {
        banner = banner.child(
            img(path.clone())
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded_tl(px(13.0))
                .rounded_tr(px(13.0)),
        );
    }
    banner
}

fn mod_card(
    app: &LauncherApp,
    entry: &ModEntry,
    index: usize,
    page_seq: u64,
    ports: &[(String, String)],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let works: Vec<&str> = ports
        .iter()
        .filter(|(id, name)| entry.works_on(id, name))
        .map(|(_, name)| name.as_str())
        .collect();
    let broken: Vec<&str> = ports
        .iter()
        .filter(|(id, name)| entry.answer_for(id, name).is_some_and(ModAnswer::broken))
        .map(|(_, name)| name.as_str())
        .collect();
    let installed_on: Vec<&str> = ports
        .iter()
        .filter(|(id, _)| app.mods.is_installed(id, &entry.id))
        .map(|(_, name)| name.as_str())
        .collect();

    let (compat_label, compat_tone, compat_detail) = if !works.is_empty() {
        (
            "Works",
            widgets::Tone::Success,
            format!(
                "on {}",
                works.iter().take(4).copied().collect::<Vec<_>>().join(", ")
            ),
        )
    } else if !broken.is_empty() {
        (
            "Broken",
            widgets::Tone::Danger,
            format!(
                "on {}",
                broken
                    .iter()
                    .take(3)
                    .copied()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    } else {
        (
            "Not tested",
            widgets::Tone::Neutral,
            "no tester answer yet".to_owned(),
        )
    };

    let banner = banner(entry, 112.0, p).child(
        div()
            .absolute()
            .top(px(9.0))
            .left(px(10.0))
            .right(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(widgets::pill(nice(&entry.category)))
            .child(widgets::pill(format!("\u{2605} {}", entry.stars))),
    );

    let mut body = div()
        .flex_1()
        .pt(px(11.0))
        .pb(px(14.0))
        .px(px(15.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(15.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(entry.name.clone()),
        )
        .child(
            div()
                .mt(px(2.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(format!("by {}", entry.owner())),
        )
        .child(
            div()
                .mt(px(7.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(entry.blurb().to_owned()),
        )
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(widgets::status_chip(compat_label, compat_tone, p))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(compat_detail),
                ),
        );
    if !installed_on.is_empty() {
        body = body.child(
            div()
                .mt(px(6.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(widgets::status_chip("Installed", widgets::Tone::Info, p))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.0))
                        .text_color(rgb(extra(p.id).chart2))
                        .child(format!("on {}", installed_on.join(", "))),
                ),
        );
    }

    let installed = !installed_on.is_empty();
    let mut card = div()
        .id(SharedString::from(format!("mod-card-{}", entry.id)))
        .role(Role::Button)
        .aria_label(SharedString::from(format!("Open {}", entry.name)))
        .cursor_pointer()
        .relative()
        .flex()
        .flex_col()
        .flex_basis(relative(0.32))
        .flex_grow(1.0)
        .min_w(px(0.0))
        .rounded(px(14.0))
        .overflow_hidden()
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(p.line))
        .child(banner)
        .child(body);
    if installed {
        card = card.border_2().border_color(rgb(p.success));
    }
    card = card.hover(move |style| {
        style
            .border_color(rgb(if installed { p.success } else { p.accent }))
            .bg(rgb(p.panel2))
    });
    let id = entry.id.clone();
    card.on_click(cx.listener(move |this, _, _, cx| {
        this.mods_detail = Some(id.clone());
        cx.notify();
    }))
    .with_animation(
        SharedString::from(format!("mod-card-in-{}-{}", entry.id, page_seq)),
        widgets::stagger_animation(index),
        |el, v| el.opacity(v).top(px(6.0 * (1.0 - v))),
    )
    .into_any_element()
}

fn render_catalogue(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let ports = installed_ports(app);
    let chosen_port = app
        .mods_chosen_port
        .clone()
        .filter(|id| ports.iter().any(|(port, _)| port.eq_ignore_ascii_case(id)))
        .or_else(|| ports.first().map(|(id, _)| id.clone()));
    let shown: Vec<&ModEntry> = app
        .mods
        .catalogue(&app.mods_search, None, app.mods_sort)
        .into_iter()
        .filter(|entry| {
            if app.mods_show_installed {
                ports
                    .iter()
                    .any(|(id, _)| app.mods.is_installed(id, &entry.id))
            } else if app.mods_show_works {
                match chosen_port.as_deref() {
                    Some(id) => {
                        let name = ports
                            .iter()
                            .find(|(port, _)| port.eq_ignore_ascii_case(id))
                            .map(|(_, name)| name.as_str())
                            .unwrap_or("");
                        entry.works_on(id, name)
                    }
                    None => ports.iter().any(|(id, name)| entry.works_on(id, name)),
                }
            } else {
                true
            }
        })
        .collect();
    let count = app.mods.mods.len();
    let hint = if count == 0 {
        "The mod catalogue could not be read. Check the connection and press Refresh.".to_owned()
    } else if app.mods.offline {
        format!(
            "{count} mods, from the copy saved with the launcher (the live one could not be read)."
        )
    } else {
        format!(
            "{count} mods from PortWatch \u{2014} add one to an installed port and it lands in that port's mods folder."
        )
    };

    let mut cards = div().flex().flex_wrap().items_stretch().gap(px(12.0));
    let page_seq = app.page_anim_seq.get();
    for (index, entry) in shown.iter().enumerate() {
        cards = cards.child(mod_card(app, entry, index, page_seq, &ports, p, cx));
    }
    if shown.is_empty() {
        cards = cards.child(widgets::empty_state(
            "icons/mods.svg",
            "No mods in this catalogue",
            "The shipped fallback copy could not be read either. Check the connection and press Refresh.",
            p,
        ));
    }

    let content = div()
        .w_full()
        .pt(px(18.0))
        .pb(px(14.0))
        .pl(px(28.0))
        .pr(px(16.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("PORTWATCH \u{00b7} COMMUNITY MODS", p))
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(26.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child("Mods"),
        )
        .child(
            div()
                .mt(px(5.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(hint),
        )
        .child(div().mt(px(12.0)).child(summary_strip(app, &ports, p)))
        .child(div().mt(px(12.0)).child(toolbar(app, &ports, p, cx)))
        .child(div().mt(px(12.0)).mb(px(10.0)).child(widgets::divider(p)))
        .child(
            div()
                .mb(px(6.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(format!("ALL MODS \u{00b7} {} SHOWN", shown.len())),
        )
        .child(cards);

    let scroll = div()
        .id("mods-scroll")
        .relative()
        .size_full()
        .overflow_y_scroll()
        .child(content);
    page_root(scroll, p)
}

fn detail_row(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .py(px(3.0))
        .flex()
        .items_start()
        .child(
            div()
                .w(px(92.0))
                .flex_shrink_0()
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .text_color(rgb(p.text))
                .child(value),
        )
}

fn note_card(text: String, p: &Palette) -> Div {
    widgets::panel_card(p, 14.0)
        .w_full()
        .px(px(18.0))
        .py(px(14.0))
        .child(
            div()
                .text_size(px(11.5))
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
    let ranked = rank_ports(entry, &ports);

    let top = div()
        .flex()
        .items_center()
        .justify_between()
        .mb(px(14.0))
        .child(
            widgets::secondary_icon_button("mods-back", "icons/arrow-left.svg", "All mods", p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.mods_detail = None;
                    cx.notify();
                })),
        )
        .child(
            widgets::secondary_icon_button(
                "mod-open-github",
                "icons/github.svg",
                "Open on GitHub",
                p,
            )
            .on_click(cx.listener({
                let repo = entry.repo.clone();
                move |this, _, _, cx| {
                    let url = if repo.starts_with("http://") || repo.starts_with("https://") {
                        repo.clone()
                    } else {
                        format!("https://github.com/{repo}")
                    };
                    if repo.trim().is_empty() {
                        this.show_info("No repository", "This mod has no repository link.");
                    } else if let Err(error) = vl_platform::open_url(&url) {
                        this.show_info("Could not open the link", error);
                    }
                    cx.notify();
                }
            })),
        );

    let mut pills = div()
        .mt(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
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

    let mut hero_body = div()
        .pt(px(18.0))
        .pb(px(20.0))
        .px(px(22.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(32.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(entry.name.clone()),
        )
        .child(pills);
    let lead = entry.lead_text();
    if !lead.trim().is_empty() {
        hero_body = hero_body.child(
            div()
                .mt(px(14.0))
                .text_size(px(14.0))
                .line_height(px(21.0))
                .text_color(rgb(p.muted))
                .child(lead.to_owned()),
        );
    }
    let hero = widgets::panel_card(p, 14.0)
        .w_full()
        .mb(px(16.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(banner(entry, 200.0, p))
        .child(hero_body);

    let mut content = div()
        .w_full()
        .pt(px(16.0))
        .pb(px(26.0))
        .pl(px(28.0))
        .pr(px(28.0))
        .flex()
        .flex_col()
        .child(top)
        .child(hero);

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
                "{} Use Open on GitHub for its own instructions.",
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
    let about = widgets::panel_card(p, 14.0)
        .w_full()
        .mb(px(12.0))
        .pt(px(16.0))
        .pb(px(18.0))
        .px(px(18.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("ABOUT", p))
        .child(
            div()
                .mt(px(9.0))
                .text_size(px(13.0))
                .line_height(px(20.0))
                .text_color(rgb(p.muted))
                .child(entry.about_text().to_owned()),
        );

    let mut compat = widgets::panel_card(p, 14.0)
        .w_full()
        .py(px(16.0))
        .px(px(18.0))
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("COMPATIBILITY", p))
                .child(widgets::meta_text("on your installed ports", p)),
        );
    if ranked.is_empty() {
        compat = compat.child(
            div()
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child("No port is installed yet. Install one, then come back."),
        );
    } else {
        let mut grid = div().flex().flex_col().gap(px(7.0));
        for pair in ranked.chunks(2) {
            let mut row = div().flex().items_center().gap(px(18.0));
            for port in pair {
                let (id, name) = (&port.0, &port.1);
                let answer = entry.answer_for(id, name);
                let (text, tone) = answer_status(answer, p);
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
                                .mr(px(7.0)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .font_family(super::super::fonts::mono())
                                .text_size(px(12.0))
                                .text_color(rgb(p.text))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(name.clone()),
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
        .or_else(|| ranked.first().copied());
    let install_copy = if ports.is_empty() {
        "Install a port first; the mod goes into that port's own mods folder."
    } else {
        "Pick the port this mod should go into. Click the box to change it."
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

    let mut install = widgets::panel_card(p, 14.0)
        .w_full()
        .mb(px(12.0))
        .pt(px(16.0))
        .pb(px(18.0))
        .px(px(18.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("INSTALL", p))
        .child(
            div()
                .mt(px(7.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(install_copy),
        )
        .child(
            div()
                .id("mod-port-pick")
                .role(Role::Button)
                .aria_label("Choose install port")
                .cursor_pointer()
                .mt(px(12.0))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if chosen_list.is_empty() {
                        return;
                    }
                    let current = this
                        .mods_chosen_port
                        .clone()
                        .filter(|id| {
                            chosen_list
                                .iter()
                                .any(|(port, _)| port.eq_ignore_ascii_case(id))
                        })
                        .unwrap_or_else(|| chosen_list[0].0.clone());
                    let choices: Vec<(String, String)> = chosen_list
                        .iter()
                        .map(|(id, name)| {
                            let mark = if id.eq_ignore_ascii_case(&current) {
                                "✓ "
                            } else {
                                ""
                            };
                            (format!("{mark}{name} ({id})"), id.clone())
                        })
                        .collect();
                    let dialog = DialogState::prompt(
                        "Choose a port",
                        "The mod is installed into that port's own mods folder.",
                        &["Port id"],
                        &[&current],
                        "Use port",
                        DialogAction::PickModPort,
                    )
                    .with_choices(choices);
                    this.open_dialog(dialog, window, cx);
                }))
                .child(widgets::field_box(chosen_name, 316.0, true, p)),
        );
    if let Some((id, name)) = chosen {
        let (text, tone) = answer_status(entry.answer_for(id, name), p);
        install = install.child(
            div()
                .mt(px(8.0))
                .flex()
                .child(widgets::status_chip(text, tone, p)),
        );
    }

    let install_icon = if installed_on_chosen {
        "icons/check.svg"
    } else {
        "icons/download.svg"
    };
    let mut install_button = div()
        .id("mod-install")
        .role(Role::Button)
        .aria_label(install_label)
        .cursor_pointer()
        .w_full()
        .h(px(38.0))
        .mt(px(12.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .bg(rgb(p.success))
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.success_text))
        .child(
            svg()
                .path(install_icon)
                .size(px(15.0))
                .text_color(rgb(p.success_text))
                .mr(px(7.0)),
        )
        .child(install_label);
    if let Some((port_id, _)) = chosen {
        let port_id = port_id.clone();
        let mod_id = entry.id.clone();
        install_button = install_button
            .hover(|style| style.opacity(0.92))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.install_mod_action(&mod_id, &port_id, cx);
            }));
    } else {
        install_button = install_button.opacity(0.55);
    }
    let mut remove_button =
        widgets::danger_icon_button("mod-remove", "icons/trash.svg", "Remove from this port", p)
            .w_full()
            .mt(px(6.0));
    if let Some((port_id, _)) = chosen {
        let port_id = port_id.clone();
        let mod_id = entry.id.clone();
        remove_button = remove_button.on_click(cx.listener(move |this, _, _, cx| {
            if this.mods.is_installed(&port_id, &mod_id) {
                this.remove_mod_action(&mod_id, &port_id, cx);
            } else {
                this.show_info(
                    "Not installed there",
                    "This mod is not installed on that port.",
                );
                cx.notify();
            }
        }));
    } else {
        remove_button = remove_button.opacity(0.5);
    }
    let mut verify_button =
        widgets::ghost_button_sized("mod-verify", "Verify files", p, 12.0, 10.0, 5.0)
            .w_full()
            .mt(px(4.0));
    if let Some((port_id, _)) = chosen {
        let port_id = port_id.clone();
        let mod_id = entry.id.clone();
        verify_button = verify_button.on_click(cx.listener(move |this, _, _, cx| {
            if this.mods.is_installed(&port_id, &mod_id) {
                this.verify_mod_action(&mod_id, &port_id, cx);
            } else {
                this.show_info(
                    "Not installed there",
                    "This mod is not installed on that port.",
                );
                cx.notify();
            }
        }));
    } else {
        verify_button = verify_button.opacity(0.5);
    }
    install = install
        .child(install_button)
        .child(remove_button)
        .child(verify_button);
    if let Some(note) = rule_note {
        install = install.child(
            div()
                .mt(px(8.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(note),
        );
    }

    let category = nice(&entry.category);
    let mut details = widgets::panel_card(p, 14.0)
        .w_full()
        .py(px(16.0))
        .px(px(18.0))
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
