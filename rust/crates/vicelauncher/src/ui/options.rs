//! Launch options: a list of groups on the left, a search box above it, and one plain row for
//! each setting on the right.
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb, svg};
use serde_json::{Map, Value};

use super::actions::{DialogAction, DialogState, SearchTarget};
use super::app::LauncherApp;
use super::palette::Palette;
use super::port_screen::{self, Part, card, line};
use super::widgets;
use vl_core::recipe::{FlagSpec, Recipe};
use vl_services::option_groups::{self, Group};
use vl_services::option_menu::{self, Recommendation};
use vl_services::quality;

/// Ports with no more options than this open on the full list.
const SHORT_LIST: usize = 12;
/// Fewer common options than this are not worth a page of their own.
const MIN_COMMON: usize = 4;
/// More choices than this go into a dropdown.
const MAX_CHIPS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Common,
    Of(Group),
    Changed,
    All,
    Presets,
    Copy,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Self::Common => "Most used",
            Self::Of(group) => group.label(),
            Self::Changed => "Changed by you",
            Self::All => "All options",
            Self::Presets => "Presets and reset",
            Self::Copy => "Copy and share",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Common => "The settings most people come here for.",
            Self::Of(group) => group.about(),
            Self::Changed => "Everything you set yourself. The arrow puts one back to normal.",
            Self::All => "Every option this port has.",
            Self::Presets => "Keep a set of options under a name, or start over.",
            Self::Copy => {
                "Give your other ports the same picture and controls, or send your setup to a friend."
            }
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Common => "icons/star.svg",
            Self::Of(Group::Picture) => "icons/monitor.svg",
            Self::Of(Group::Upscaling) => "icons/chart.svg",
            Self::Of(Group::Speed) => "icons/cpu.svg",
            Self::Of(Group::Controls) => "icons/controller.svg",
            Self::Of(Group::Game) => "icons/play.svg",
            Self::Of(Group::Mods) => "icons/mods.svg",
            Self::Of(Group::Fixes) => "icons/alert.svg",
            Self::Of(Group::Advanced) => "icons/wrench.svg",
            Self::Changed => "icons/check.svg",
            Self::All => "icons/sliders.svg",
            Self::Presets => "icons/save.svg",
            Self::Copy => "icons/arrow-up-right.svg",
        }
    }
}

#[derive(Debug, Clone)]
pub struct OptionsView {
    pub port_id: String,
    /// `None` until one is picked; which page opens first depends on the port.
    pub page: Option<Page>,
    pub query: String,
}

impl OptionsView {
    pub fn new(port_id: impl Into<String>) -> Self {
        Self {
            port_id: port_id.into(),
            page: None,
            query: String::new(),
        }
    }
}

pub(super) fn is_changed(options: &Map<String, Value>, key: &str) -> bool {
    let value_key = format!("{key}:value");
    options
        .keys()
        .any(|name| name.eq_ignore_ascii_case(key) || name.eq_ignore_ascii_case(&value_key))
}

/// The pages this port needs, with how many options each holds.
fn pages(flags: &[FlagSpec], options: &Map<String, Value>) -> Vec<(Page, usize)> {
    let count = |test: &dyn Fn(&FlagSpec) -> bool| flags.iter().filter(|flag| test(flag)).count();
    let mut pages = Vec::new();
    let common = count(&option_groups::is_common);
    if flags.len() > SHORT_LIST && common >= MIN_COMMON {
        pages.push((Page::Common, common));
    }
    if flags.len() > SHORT_LIST {
        for group in Group::ALL {
            let held = count(&|flag| option_groups::group_of(flag) == group);
            if held > 0 {
                pages.push((Page::Of(group), held));
            }
        }
    }
    pages.push((Page::All, flags.len()));
    pages.push((
        Page::Changed,
        count(&|flag| is_changed(options, flag.key.trim())),
    ));
    pages
}

fn shows(page: Page, flag: &FlagSpec, options: &Map<String, Value>) -> bool {
    match page {
        Page::Common => option_groups::is_common(flag),
        Page::Of(group) => option_groups::group_of(flag) == group,
        Page::Changed => is_changed(options, flag.key.trim()),
        Page::All => true,
        Page::Presets | Page::Copy => false,
    }
}

fn recommended_active(
    recommendation: &Recommendation,
    options: &Map<String, Value>,
    preset: &str,
) -> bool {
    !recommendation.options.is_empty()
        && preset.is_empty()
        && recommendation.options.iter().all(|(key, value)| {
            options
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .and_then(|(_, stored)| match stored {
                    Value::String(text) => Some(text.as_str()),
                    Value::Bool(on) => Some(if *on { "1" } else { "0" }),
                    _ => None,
                })
                == Some(value.as_str())
        })
}

fn chip(
    id: SharedString,
    label: impl Into<SharedString>,
    selected: bool,
    p: &Palette,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .min_h(px(32.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(if selected { p.accent } else { p.line }))
        .bg(if selected {
            widgets::with_alpha(p.accent, 0x2E)
        } else {
            rgb(p.panel)
        })
        .text_size(px(13.0))
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if selected { p.text } else { p.muted }))
        .hover(|style| style.border_color(rgb(p.muted)).text_color(rgb(p.text)))
        .active(|style| style.opacity(0.75))
        .when(selected, |this| {
            this.child(
                svg()
                    .flex_none()
                    .path("icons/check.svg")
                    .size(px(12.0))
                    .text_color(rgb(p.accent)),
            )
        })
        .child(label)
}

fn value_dialog(port_id: &str, key: &str, label: &str, about: &str, now: &str) -> DialogState {
    DialogState::prompt(
        label.to_owned(),
        format!("{about}\n\nLeave this empty to go back to the port's own setting."),
        &["Value"],
        &[now],
        "Save",
        DialogAction::SetOptionRaw {
            port_id: port_id.to_owned(),
            key: key.to_owned(),
        },
    )
}

/// Everything a row needs that is the same for the whole list.
struct List<'a> {
    port_id: &'a str,
    options: &'a Map<String, Value>,
    recommendation: &'a Recommendation,
    /// The option's real name helps when following a guide.
    show_keys: bool,
    /// The option for the editions the player owns, which Settings fills in until it is set here.
    owned_key: &'a str,
}

fn option_row(
    app: &LauncherApp,
    list: &List<'_>,
    index: usize,
    flag: &FlagSpec,
    first: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let key = flag.key.trim().to_owned();
    let port_id = list.port_id.to_owned();
    let label = if flag.label.trim().is_empty() {
        key.clone()
    } else {
        flag.label.trim().to_owned()
    };
    let (on, value) = option_menu::resolve_state(flag, list.options);
    let value = value.unwrap_or_default().trim().to_owned();
    let changed = is_changed(list.options, &key);
    let mut about = if flag.desc.trim().is_empty() {
        "The port's documentation does not explain this one.".to_owned()
    } else {
        sentence(flag.desc.trim())
    };

    let from_settings = key.eq_ignore_ascii_case(list.owned_key);
    if from_settings {
        let settings = &app.snapshot.settings;
        about.push_str(
            match (
                settings.boolean("ownsUltimateEdition", false),
                settings.boolean("ownsViceCityPack", false),
            ) {
                (true, true) => "\nSettings has: both.",
                (true, false) => "\nSettings has: Ultimate Edition.",
                (false, true) => "\nSettings has: Vice City Pack.",
                (false, false) => "\nSettings has: none.",
            },
        );
    }

    let mut advice = String::new();
    let control: AnyElement = if option_menu::is_toggle(flag) {
        let wanted = match list.recommendation.options.get(&key).map(String::as_str) {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        };
        if let Some(wanted) = wanted
            && wanted != on
        {
            advice = format!(
                "Suggested for this PC: {}",
                if wanted { "on" } else { "off" }
            );
        }
        let next = !on;
        let click_key = key.clone();
        let click_port = port_id.clone();
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if on { p.success } else { p.muted }))
                    .child(if on { "On" } else { "Off" }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("opt-toggle-{index}")))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .child(widgets::switch(
                        SharedString::from(format!("option-{port_id}-{index}")),
                        on,
                        p,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_launch_option_enabled(&click_port, &click_key, next, cx);
                    }))
                    .pad_focus(),
            )
            .into_any_element()
    } else if let Some(choices) = option_menu::choices_for(flag) {
        let wanted = list
            .recommendation
            .options
            .get(&format!("{key}:value"))
            .map(String::as_str);
        let picked = choices
            .iter()
            .position(|choice| on && value.eq_ignore_ascii_case(&choice.value));
        let custom = on && picked.is_none();
        if let Some(choice) = picked.map(|at| &choices[at])
            && !choice.hint.is_empty()
        {
            about = format!("{about}\nNow: {}. {}.", choice.label, choice.hint);
        } else if custom {
            about = format!("{about}\nNow: your own value, {value}.");
        }
        if let Some(wanted) = wanted
            && !(on && value.eq_ignore_ascii_case(wanted))
            && let Some(choice) = choices.iter().find(|choice| choice.value == wanted)
        {
            advice = format!("Suggested for this PC: {}", choice.label);
        }
        // 0 is the port's own setting, the last one opens a box to type in.
        let pick = {
            let (key, port_id, label) = (key.clone(), port_id.clone(), label.clone());
            let (desc, value) = (flag.desc.trim().to_owned(), value.clone());
            let choices = choices.clone();
            move |this: &mut LauncherApp, at: usize, cx: &mut Context<LauncherApp>| {
                if at == 0 {
                    this.clear_launch_option(&port_id, &key, cx);
                } else if let Some(choice) = choices.get(at - 1) {
                    this.set_launch_option_value(&port_id, &key, &choice.value, cx);
                } else {
                    this.open_dialog_later(value_dialog(&port_id, &key, &label, &desc, &value), cx);
                }
            }
        };
        let mut entries: Vec<(String, bool)> = vec![("Port's own setting".to_owned(), !on)];
        entries.extend(choices.iter().enumerate().map(|(at, choice)| {
            let star = if wanted == Some(&*choice.value) {
                "★ "
            } else {
                ""
            };
            (format!("{star}{}", choice.label), picked == Some(at))
        }));
        entries.push((
            if custom {
                format!("Your own: {value}")
            } else {
                "Type a value…".to_owned()
            },
            custom,
        ));
        if choices.len() <= MAX_CHIPS {
            entries[0].0 = if from_settings {
                "As in Settings"
            } else {
                "Normal"
            }
            .to_owned();
            if !custom {
                entries[choices.len() + 1].0 = "Other…".to_owned();
            }
            let mut row = div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(4.0))
                .max_w(px(460.0));
            for (at, (text, selected)) in entries.into_iter().enumerate() {
                let pick = pick.clone();
                row = row.child(
                    chip(
                        SharedString::from(format!("opt-{index}-choice-{at}")),
                        text,
                        selected,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| pick(this, at, cx)))
                    .pad_focus(),
                );
            }
            row.into_any_element()
        } else {
            let now = entries
                .iter()
                .find(|(_, selected)| *selected)
                .map_or_else(String::new, |(text, _)| text.clone());
            super::dropdown::choice(
                app,
                SharedString::from(format!("opt-pick-{index}")),
                224.0,
                now,
                label.clone(),
                entries,
                p,
                cx,
                pick,
            )
            .into_any_element()
        }
    } else {
        let now = if !on {
            "Not set".to_owned()
        } else if value.is_empty() {
            "(empty)".to_owned()
        } else {
            value.clone()
        };
        let dialog = value_dialog(&port_id, &key, &label, flag.desc.trim(), &value);
        div()
            .id(SharedString::from(format!("opt-raw-{index}")))
            .role(Role::Button)
            .aria_label(format!("Change {label}"))
            .cursor_pointer()
            .w(px(224.0))
            .h(px(32.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .rounded(px(6.0))
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .hover(|style| style.border_color(rgb(p.muted)))
            .text_size(px(13.0))
            .text_color(rgb(if on { p.text } else { p.muted }))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(now))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child("Type…"),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_dialog(dialog.clone(), window, cx);
            }))
            .pad_focus_ring(6.0)
            .into_any_element()
    };

    let mut row = line(label.clone(), about, first, p);
    let mut side = div().flex_none().flex().flex_col().items_end().gap(px(4.0));
    side = side.child(control);
    if !advice.is_empty() {
        side = side.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(
                    svg()
                        .flex_none()
                        .path("icons/star.svg")
                        .size(px(11.0))
                        .text_color(rgb(p.warn)),
                )
                .child(advice),
        );
    }
    if list.show_keys {
        side = side.child(
            div()
                .max_w(px(260.0))
                .truncate()
                .font_family(super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(p.muted))
                .child(key.clone()),
        );
    }
    row = row.child(side);
    // The same width on every row, so the controls line up whether or not this one was changed.
    row.child(div().flex_none().w(px(32.0)).when(changed, |slot| {
        slot.child(
            div()
                .id(SharedString::from(format!("opt-undo-{index}")))
                .role(Role::Button)
                .aria_label(format!("Put {label} back to normal"))
                .tooltip(super::pages::ports::tip(
                    "Changed by you. Press to put it back",
                    p,
                ))
                .cursor_pointer()
                .size(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(
                    svg()
                        .path("icons/refresh.svg")
                        .size(px(14.0))
                        .text_color(rgb(p.warn)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.clear_launch_option(&port_id, &key, cx);
                }))
                .pad_focus(),
        )
    }))
}

fn search_box(
    app: &LauncherApp,
    query: &str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let active = app.search_target == Some(SearchTarget::Options);
    let text = if active {
        widgets::single_line_with_caret(
            "options-search-text",
            query,
            query.chars().count(),
            true,
            12.5,
            18,
            p,
            app.snapshot.settings.reduce_motion(),
        )
    } else if query.is_empty() {
        div().child("Search options")
    } else {
        div().child(query.to_owned())
    };
    div()
        .id("options-search")
        .role(Role::Button)
        .aria_label("Search options")
        .cursor_text()
        .flex_none()
        .h(px(34.0))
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
        .text_color(rgb(if query.is_empty() { p.muted } else { p.text }))
        .child(
            svg()
                .flex_none()
                .path("icons/search.svg")
                .size(px(14.0))
                .text_color(rgb(p.muted)),
        )
        .child(text)
        .on_click(cx.listener(|this, _, window, cx| {
            this.search_target = Some(SearchTarget::Options);
            window.focus(&this.input_focus, cx);
            cx.notify();
        }))
        .pad_focus_ring(10.0)
}

fn nav_item(
    page: Page,
    count: Option<usize>,
    active: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("options-nav-{}", page.label())))
        .role(Role::Button)
        .aria_label(page.label())
        .cursor_pointer()
        .flex_none()
        .min_h(px(34.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded(px(10.0))
        .when(active, |this| this.bg(widgets::with_alpha(p.accent, 0x22)))
        .when(!active, |this| this.hover(|style| style.bg(rgb(p.panel2))))
        .text_size(px(13.0))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if active { p.text } else { p.tab }))
        .child(
            svg()
                .flex_none()
                .path(page.icon())
                .size(px(14.0))
                .text_color(rgb(if active { p.accent } else { p.muted })),
        )
        .child(div().flex_1().min_w(px(0.0)).truncate().child(page.label()))
        .when_some(count, |this, count| {
            this.child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(rgb(if page == Page::Changed && count > 0 {
                        p.warn
                    } else {
                        p.muted
                    }))
                    .child(count.to_string()),
            )
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.search_target = None;
            this.open_dropdown = None;
            if let Some(view) = this.options_view.as_mut() {
                view.page = Some(page);
                view.query.clear();
            }
            cx.notify();
        }))
        .pad_focus_ring(10.0)
}

fn heading(title: impl Into<SharedString>, about: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(13.0))
                .text_color(rgb(p.muted))
                .child(about.into()),
        )
}

fn suggestion_card(
    app: &LauncherApp,
    port_id: &str,
    recommendation: &Recommendation,
    active: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let rig = &app.ports.rig;
    let gpu = rig.gpu_name.trim();
    let title = if gpu.is_empty() || gpu.eq_ignore_ascii_case("Unknown GPU") {
        "Suggested for this PC".to_owned()
    } else {
        format!("Suggested for your {gpu}")
    };
    let mut about = recommendation
        .summary
        .iter()
        .map(|(label, value)| format!("{label}: {value}"))
        .collect::<Vec<_>>()
        .join("  ·  ");
    about.push_str(if active {
        "\nYou are using these."
    } else {
        "\nThis replaces the options you set yourself."
    });
    let port_id = port_id.to_owned();
    card(p).child(
        line(title, about, true, p).child(
            widgets::secondary_icon_button(
                "opt-apply-recommended",
                if active {
                    "icons/check.svg"
                } else {
                    "icons/star.svg"
                },
                if active { "In use" } else { "Use these" },
                p,
            )
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.apply_recommended_options(&port_id, cx);
            }))
            .pad_focus(),
        ),
    )
}

/// Five stops from the most frames to the best picture. Click or drag along it.
fn quality_card(
    app: &LauncherApp,
    port_id: &str,
    flags: &[FlagSpec],
    options: &Map<String, Value>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let rig = &app.ports.rig;
    let title = "Graphics preset";
    if quality::options_for(flags, rig, 0).options.is_empty() {
        return card(p).child(line(
            title,
            "This port has no picture options a preset could set.",
            true,
            p,
        ));
    }
    let current = quality::current(options, flags, rig);
    let about = match current {
        Some(level) => quality::options_for(flags, rig, level)
            .summary
            .iter()
            .map(|(label, value)| format!("{label}: {value}"))
            .collect::<Vec<_>>()
            .join("  \u{b7}  "),
        None => "Pick one to set the picture options for your card. It replaces the picture options you set before and keeps the rest.".to_owned(),
    };
    let count = quality::LEVELS.len();
    // The stops sit in the middle of equal columns.
    let place = move |level: f32| (level + 0.5) / count as f32;
    let track = |width: f32, color: u32| {
        div()
            .absolute()
            .top(px(10.0))
            .left(gpui::relative(place(0.0)))
            .w(gpui::relative(width))
            .h(px(4.0))
            .rounded(px(2.0))
            .bg(rgb(color))
    };
    let slider = div()
        .relative()
        .w_full()
        .h(px(52.0))
        .child(track(1.0 - 1.0 / count as f32, p.panel2));
    // Drawn over the stops.
    let mut front = div().absolute().inset_0();
    if let Some(level) = current {
        let level = level as f32;
        let knob = div()
            .absolute()
            .top(px(-8.0))
            .right(px(-10.0))
            .size(px(20.0))
            .rounded(px(99.0))
            .bg(rgb(p.accent))
            .border_4()
            .border_color(rgb(p.accent_text))
            .shadow_md();
        // The knob is the end of the filled part, so the two always move as one.
        front = front.child(widgets::glide_width(
            format!("quality-{port_id}"),
            level / count as f32,
            true,
            div()
                .absolute()
                .left(gpui::relative(place(0.0)))
                .top(px(10.0))
                .h(px(4.0))
                .bg(rgb(p.accent))
                .child(knob),
        ));
    }
    let mut stops = div().absolute().inset_0().flex();
    for (level, name) in quality::LEVELS.into_iter().enumerate() {
        let on = current == Some(level);
        let passed = current.is_some_and(|current| level < current);
        let (click_id, drag_id) = (port_id.to_owned(), port_id.to_owned());
        // The one in use lies under the knob.
        let dot = div().size(px(10.0)).rounded(px(99.0));
        let dot = dot
            .bg(rgb(if on || passed { p.accent } else { p.line }))
            .when(on, |dot| dot.opacity(0.0));
        stops = stops.child(
            div()
                .id(SharedString::from(format!("quality-{level}")))
                .role(Role::RadioButton)
                .aria_label(if on {
                    format!("{name}, in use")
                } else {
                    name.to_owned()
                })
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .child(div().h(px(24.0)).flex().items_center().child(dot))
                .child(
                    div()
                        .mt(px(4.0))
                        .max_w_full()
                        .truncate()
                        .text_size(px(12.0))
                        .font_weight(if on {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgb(if on { p.text } else { p.muted }))
                        .child(name),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_quality(&click_id, level, cx);
                }))
                .on_mouse_move(
                    cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                        if event.pressed_button == Some(gpui::MouseButton::Left) && !on {
                            this.apply_quality(&drag_id, level, cx);
                        }
                    }),
                )
                .pad_focus_ring(10.0),
        );
    }
    card(p)
        .child(
            line(title, about, true, p).child(
                div()
                    .flex_none()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if current.is_some() { p.text } else { p.muted }))
                    .child(current.map_or("Custom", |level| quality::LEVELS[level])),
            ),
        )
        .child(
            div()
                .px(px(16.0))
                .pt(px(4.0))
                .pb(px(12.0))
                .child(slider.child(stops).child(front)),
        )
}

struct PresetRow {
    name: String,
    detail: String,
    is_user: bool,
}

fn preset_rows(presets: &[Value], recipe: &Recipe) -> Vec<PresetRow> {
    let shipped = recipe.extra.get("presets").and_then(Value::as_array);
    let all = presets
        .iter()
        .map(|preset| (preset, true))
        .chain(shipped.into_iter().flatten().map(|preset| (preset, false)));
    let mut rows: Vec<PresetRow> = Vec::new();
    for (preset, is_user) in all {
        let name = preset
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Preset")
            .trim()
            .to_owned();
        if name.is_empty() || rows.iter().any(|row| row.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let size = |field: &str| {
            preset
                .get(field)
                .and_then(Value::as_object)
                .map_or(0, Map::len)
        };
        let args = preset.get("args").and_then(Value::as_str).unwrap_or("");
        let mut parts = Vec::new();
        match size("options") {
            0 => {}
            1 => parts.push("1 option".to_owned()),
            count => parts.push(format!("{count} options")),
        }
        if !args.trim().is_empty() {
            parts.push(format!("arguments {}", args.trim()));
        }
        match size("env") {
            0 => {}
            1 => parts.push("1 variable".to_owned()),
            count => parts.push(format!("{count} variables")),
        }
        if parts.is_empty() {
            parts.push("the port's own settings".to_owned());
        }
        rows.push(PresetRow {
            name,
            detail: format!(
                "{}: {}",
                if is_user {
                    "Saved by you"
                } else {
                    "Comes with the port"
                },
                parts.join(", ")
            ),
            is_user,
        });
    }
    rows
}

/// One row for each other installed port, with what would change there before anything does.
fn copy_page(
    app: &LauncherApp,
    port_id: &str,
    flags: &[FlagSpec],
    options: &Map<String, Value>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    use vl_services::option_sync;
    let (root, settings) = (&app.snapshot.local_root, &app.snapshot.settings);
    let shared = option_sync::shared(flags, options);
    let note = |text: &'static str| {
        card(p)
            .p(px(24.0))
            .child(widgets::empty_note("icons/arrow-up-right.svg", text, p))
    };
    if shared.is_empty() {
        return note(
            "Nothing to copy yet. Set something other ports have too, such as the resolution, the upscaler or the frame rate cap.",
        );
    }
    let mut list = card(p);
    let mut first = true;
    for row in app
        .ports
        .rows
        .iter()
        .filter(|row| row.installed && !row.id.eq_ignore_ascii_case(port_id))
    {
        let Some(plan) =
            option_sync::plan_for(root, settings, &app.snapshot.catalog, &shared, &row.id)
        else {
            continue;
        };
        let undo = vl_services::store::load_prefs(root, settings, &row.id)
            .presets
            .iter()
            .any(|preset| preset.get("name").and_then(Value::as_str) == Some(option_sync::BACKUP));
        let about = if plan.changes.is_empty() {
            "Has the same settings already.".to_owned()
        } else {
            plan.changes
                .iter()
                .map(|(topic, value)| format!("{topic}: {value}"))
                .collect::<Vec<_>>()
                .join("  \u{b7}  ")
        };
        let missing = (!plan.missing.is_empty())
            .then(|| format!("Not possible there: {}", plan.missing.join(", ")));
        let id = row.id.clone();
        let mut entry = line(row.name.clone(), about, first, p);
        if undo {
            let id = id.clone();
            entry = entry.child(
                widgets::ghost_button_sized(
                    SharedString::from(format!("opt-copy-undo-{id}")),
                    "Undo",
                    p,
                    13.0,
                    12.0,
                    4.0,
                )
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.activate_launch_preset(&id, option_sync::BACKUP, cx);
                }))
                .pad_focus(),
            );
        }
        let button = widgets::secondary_button_sized(
            SharedString::from(format!("opt-copy-{id}")),
            "Copy",
            p,
            13.0,
            12.0,
            4.0,
        )
        .flex_none();
        entry = entry.child(if plan.changes.is_empty() {
            widgets::disabled(button)
        } else {
            let from = port_id.to_owned();
            button
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.copy_port_settings(&from, &id, cx);
                }))
                .pad_focus()
        });
        list = list.child(entry);
        list = list.children(missing.map(|text| {
            widgets::meta_text(text, p)
                .px(px(16.0))
                .pb(px(12.0))
                .mt(px(-4.0))
        }));
        first = false;
    }
    if first {
        return note("Install a second port first, then you can give it the settings of this one.");
    }
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(list)
        .child(widgets::meta_text(
            "Only settings you changed yourself are copied, and only where the other port has the same choice. Its options from before stay in its presets.",
            p,
        ))
}

fn presets_page(
    port_id: &str,
    prefs: &vl_services::store::PortPrefs,
    recipe: &Recipe,
    untouched: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let active_name = prefs.active_preset.trim();
    let mut list = card(p);
    let rows = preset_rows(&prefs.presets, recipe);
    if rows.is_empty() {
        list = list.child(div().p(px(16.0)).child(widgets::empty_note(
            "icons/save.svg",
            "No presets yet. Set the options the way you like, then save them here.",
            p,
        )));
    }
    for (index, preset) in rows.into_iter().enumerate() {
        let active = active_name.eq_ignore_ascii_case(&preset.name);
        let mut row = line(preset.name.clone(), preset.detail, index == 0, p);
        if active {
            row = row.child(widgets::status_chip("In use", widgets::Tone::Success, p).flex_none());
        }
        let (use_port, use_name) = (port_id.to_owned(), preset.name.clone());
        row = row.child(
            widgets::secondary_button_sized(
                SharedString::from(format!("opt-preset-use-{index}")),
                if active { "Stop using" } else { "Use" },
                p,
                13.0,
                12.0,
                4.0,
            )
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.activate_launch_preset(&use_port, &use_name, cx);
            }))
            .pad_focus(),
        );
        if preset.is_user {
            let (port, name) = (port_id.to_owned(), preset.name);
            row = row.child(
                widgets::ghost_icon_button_sized(
                    SharedString::from(format!("opt-preset-delete-{index}")),
                    "icons/trash.svg",
                    "Delete",
                    p,
                    12.0,
                    8.0,
                    4.0,
                )
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.delete_launch_preset(&port, &name, cx);
                }))
                .pad_focus(),
            );
        }
        list = list.child(row);
    }
    let save_port = port_id.to_owned();
    let reset_port = port_id.to_owned();
    div().flex().flex_col().gap(px(16.0)).child(list).child(
        card(p)
            .child(
                line(
                    "Save what is set now",
                    "Keeps the options, launch arguments and environment variables under a name.",
                    true,
                    p,
                )
                .child(
                    widgets::secondary_icon_button(
                        "opt-save-preset",
                        "icons/plus.svg",
                        "Save as preset…",
                        p,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_dialog(
                            DialogState::prompt(
                                "Save a preset",
                                "Give this set of options a name.",
                                &["Preset name"],
                                &[""],
                                "Save",
                                DialogAction::SavePreset {
                                    port_id: save_port.clone(),
                                },
                            ),
                            window,
                            cx,
                        );
                    }))
                    .pad_focus(),
                ),
            )
            .child(
                line(
                    "Start over",
                    if untouched {
                        "Every option already has the port's own setting."
                    } else {
                        "Puts every option back to the port's own setting. Saved presets stay."
                    },
                    false,
                    p,
                )
                .child(if untouched {
                    widgets::disabled(widgets::secondary_icon_button(
                        "opt-reset",
                        "icons/refresh.svg",
                        "Reset all options",
                        p,
                    ))
                } else {
                    widgets::secondary_icon_button(
                        "opt-reset",
                        "icons/refresh.svg",
                        "Reset all options",
                        p,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reset_launch_options(&reset_port, cx);
                    }))
                    .pad_focus()
                }),
            ),
    )
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.options_view.clone() else {
        return div().into_any_element();
    };
    let port_id = view.port_id.as_str();
    let Some(recipe) = vl_services::store::recipe_for_id(&app.snapshot.catalog, port_id) else {
        let body = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(widgets::empty_state(
                "icons/sliders.svg",
                "This port has no options here",
                "ViceLauncher has no setup details for this port yet.",
                p,
            ));
        return port_screen::frame(app, Part::Options, port_id, Vec::new(), body, p, cx);
    };
    let (root, settings) = (&app.snapshot.local_root, &app.snapshot.settings);
    let prefs = vl_services::store::load_prefs(root, settings, port_id);
    let options = vl_services::store::load_options(root, settings, port_id);
    let flags = vl_services::store::effective_flags(root, settings, port_id, &recipe);
    let recommendation = option_menu::recommended_for(&recipe, &app.ports.rig);
    let suggested = recommended_active(&recommendation, &options, prefs.active_preset.trim());

    let pages = pages(&flags, &options);
    let changed = flags
        .iter()
        .filter(|flag| is_changed(&options, flag.key.trim()))
        .count();
    let landing = match pages[0].0 {
        Page::Common => Page::Common,
        _ => Page::All,
    };
    let page = view
        .page
        .filter(|page| {
            matches!(page, Page::Presets | Page::Copy)
                || pages.iter().any(|(known, _)| known == page)
        })
        .unwrap_or(landing);
    let query = view.query.trim();
    let searching = !query.is_empty();

    let mut nav = div()
        .id("options-nav")
        .flex_none()
        .w(px(228.0))
        .h_full()
        .overflow_y_scroll()
        .px(px(12.0))
        .py(px(16.0))
        .bg(rgb(p.play_card))
        .border_r_1()
        .border_color(rgb(p.line))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(search_box(app, &view.query, p, cx).mb(px(8.0)));
    for (at, (item, count)) in pages.iter().enumerate() {
        if *item == Page::All && pages.len() > 2 {
            nav = nav.child(
                div()
                    .flex_none()
                    .my(px(8.0))
                    .h(px(1.0))
                    .w_full()
                    .bg(rgb(p.line)),
            );
        }
        nav = nav.child(widgets::slide(
            nav_item(*item, Some(*count), !searching && *item == page, p, cx),
            format!("options-nav-in-{}", item.label()),
            at,
        ));
    }
    for (at, item) in [Page::Presets, Page::Copy].into_iter().enumerate() {
        nav = nav.child(widgets::slide(
            nav_item(item, None, !searching && page == item, p, cx),
            format!("options-nav-in-{}", item.label()),
            pages.len() + at,
        ));
    }
    // Every page brings its own content in; a search keeps still while the person types.
    let arrival = if searching { "search" } else { page.label() };

    let mut main = div()
        .w_full()
        .max_w(px(920.0))
        .flex()
        .flex_col()
        .gap(px(16.0));
    let owned_key = recipe
        .extra
        .get("ownedEnv")
        .and_then(Value::as_str)
        .unwrap_or("");
    // On the first page the editions have a card of their own, beside the graphics presets.
    let editions = (!searching && page == landing)
        .then(|| {
            flags
                .iter()
                .position(|flag| flag.key.trim().eq_ignore_ascii_case(owned_key))
        })
        .flatten();
    let list = List {
        port_id,
        options: &options,
        recommendation: &recommendation,
        show_keys: searching || page == Page::Of(Group::Advanced),
        owned_key,
    };
    let shown: Vec<(usize, &FlagSpec)> = flags
        .iter()
        .enumerate()
        .filter(|(index, flag)| {
            if editions == Some(*index) {
                false
            } else if searching {
                option_groups::matches(flag, query)
            } else {
                shows(page, flag, &options)
            }
        })
        .collect();
    let title = if searching {
        heading(
            match shown.len() {
                1 => "1 option found".to_owned(),
                count => format!("{count} options found"),
            },
            format!("Searching all groups for \u{201c}{query}\u{201d}."),
            p,
        )
    } else {
        heading(page.label(), page.about(), p)
    };
    main = main.child(widgets::rise(
        title,
        format!("options-in-{arrival}-title"),
        0,
    ));
    if !searching && page == landing {
        main = main.child(widgets::rise(
            quality_card(app, port_id, &flags, &options, p, cx),
            "options-in-quality",
            1,
        ));
        main = main.child(widgets::rise(
            super::setup::best_card(app, port_id, &recipe, &flags, p, cx),
            "options-in-best",
            1,
        ));
    }
    if let Some(index) = editions {
        main = main.child(widgets::rise(
            card(p).child(option_row(app, &list, index, &flags[index], true, p, cx)),
            "options-in-editions",
            1,
        ));
    }
    if !searching && page == landing && !recommendation.summary.is_empty() {
        main = main.child(widgets::rise(
            suggestion_card(app, port_id, &recommendation, suggested, p, cx),
            "options-in-suggestion",
            1,
        ));
    }
    if !searching && page == Page::Presets {
        let untouched = options.is_empty() && prefs.active_preset.trim().is_empty();
        main = main.child(widgets::rise(
            presets_page(port_id, &prefs, &recipe, untouched, p, cx),
            "options-in-presets",
            1,
        ));
    } else if !searching && page == Page::Copy {
        main = main.child(widgets::rise(
            super::setup::code_card(port_id, p, cx),
            "options-in-code",
            1,
        ));
        main = main.child(widgets::rise(
            copy_page(app, port_id, &flags, &options, p, cx),
            "options-in-copy",
            1,
        ));
    } else if shown.is_empty() {
        main = main.child(card(p).p(px(24.0)).child(widgets::empty_note(
            if searching {
                "icons/search.svg"
            } else {
                "icons/sliders.svg"
            },
            if searching {
                "Nothing matches. Try a shorter word, such as fps, mouse or HDR."
            } else if page == Page::Changed {
                "You have not changed anything."
            } else {
                "This port has no documented options. Launch arguments and environment variables are under Tools."
            },
            p,
        )));
    } else {
        // Long mixed lists keep the group names, so a setting's place can be learnt.
        let split = searching || matches!(page, Page::All | Page::Changed);
        if split && flags.len() > SHORT_LIST {
            for (place, group) in Group::ALL.into_iter().enumerate() {
                let mut section = card(p);
                let mut held = 0;
                for (index, flag) in shown
                    .iter()
                    .filter(|(_, flag)| option_groups::group_of(flag) == group)
                {
                    section = section.child(option_row(app, &list, *index, flag, held == 0, p, cx));
                    held += 1;
                }
                if held > 0 {
                    let id = format!("options-in-{arrival}-{}", group.label());
                    main = main
                        .child(widgets::rise(
                            widgets::eyebrow(group.label().to_uppercase(), p),
                            format!("{id}-name"),
                            place + 1,
                        ))
                        .child(widgets::rise(section, id, place + 1));
                }
            }
        } else {
            let mut section = card(p);
            for (at, (index, flag)) in shown.iter().enumerate() {
                section = section.child(widgets::rise(
                    option_row(app, &list, *index, flag, at == 0, p, cx),
                    format!("options-in-{arrival}-{}", flag.key),
                    at + 2,
                ));
            }
            main = main.child(widgets::rise(
                section,
                format!("options-in-{arrival}-card"),
                1,
            ));
        }
    }

    let body = div().size_full().flex().child(nav).child(
        div()
            // Its own id for each page, so every page starts at the top.
            .id(SharedString::from(format!(
                "options-scroll-{}",
                if searching { "search" } else { page.label() }
            )))
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_y_scroll()
            .px(px(24.0))
            .py(px(20.0))
            .child(main),
    );
    let mut chips = Vec::new();
    if !prefs.active_preset.trim().is_empty() {
        chips.push(widgets::status_chip(
            format!("Preset: {}", prefs.active_preset.trim()),
            widgets::Tone::Info,
            p,
        ));
    } else if changed > 0 {
        chips.push(widgets::status_chip(
            format!("{changed} changed"),
            widgets::Tone::Warning,
            p,
        ));
    }
    port_screen::frame(app, Part::Options, port_id, chips, body, p, cx)
}

/// Starts a text with a capital, unless its first word is a value to type ("dlss, fsr or off").
fn sentence(text: &str) -> String {
    let first = text.split(' ').next().unwrap_or_default();
    if first.is_empty() || !first.chars().all(|c| c.is_ascii_lowercase()) {
        return text.to_owned();
    }
    format!("{}{}", first[..1].to_uppercase(), &text[1..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flag(key: &str, label: &str) -> FlagSpec {
        FlagSpec {
            key: key.to_owned(),
            label: label.to_owned(),
            ..FlagSpec::default()
        }
    }

    #[test]
    fn a_short_list_opens_whole_and_a_long_one_on_the_most_used() {
        let options = Map::new();
        let short = vec![flag("--rt", "Ray tracing"), flag("X_RELAY", "Relay")];
        assert_eq!(pages(&short, &options)[0], (Page::All, 2));

        let mut long: Vec<FlagSpec> = (0..20)
            .map(|n| flag(&format!("X_RELAY_{n}"), "Relay"))
            .collect();
        long.push(flag("--rt", "Ray tracing"));
        assert_eq!(pages(&long, &options)[0], (Page::Of(Group::Picture), 1));
        for label in ["Display mode", "VSync", "HDR10 output"] {
            long.push(flag("display.x", label));
        }
        let pages = pages(&long, &options);
        assert_eq!(pages[0], (Page::Common, 4));
        assert!(pages.contains(&(Page::Of(Group::Picture), 4)));
        assert!(pages.contains(&(Page::Of(Group::Advanced), 20)));
        assert!(!pages.iter().any(|(page, _)| *page == Page::Of(Group::Mods)));
    }

    #[test]
    fn sentences_get_a_capital_and_values_do_not() {
        assert_eq!(sentence("windowed or full"), "Windowed or full");
        assert_eq!(sentence("dlss, fsr or off"), "dlss, fsr or off");
        assert_eq!(sentence("30, 40"), "30, 40");
        assert_eq!(sentence(""), "");
    }

    #[test]
    fn changed_finds_switches_and_values() {
        let options = json!({ "--RT": "1", "LARP_LANGUAGE:value": "de" });
        let options = options.as_object().unwrap();
        assert!(is_changed(options, "--rt"));
        assert!(is_changed(options, "LARP_LANGUAGE"));
        assert!(!is_changed(options, "LARP"));
    }

    #[test]
    fn your_own_preset_wins_over_a_shipped_one_with_its_name() {
        let mut recipe = Recipe::default();
        recipe.extra.insert(
            "presets".to_owned(),
            json!([{ "name": "Fast", "args": "--fast" }, { "name": "Pretty" }]),
        );
        let rows = preset_rows(
            &[json!({ "name": "fast", "options": { "a": "1" } })],
            &recipe,
        );
        assert_eq!(rows.len(), 2);
        assert!(rows[0].is_user && rows[0].detail.contains("1 option"));
        assert!(!rows[1].is_user);
    }
}
