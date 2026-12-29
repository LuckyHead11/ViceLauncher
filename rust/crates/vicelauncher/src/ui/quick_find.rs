//! Finding things by typing: the Ctrl+K window, and the list of settings it shares with Settings.

use super::pad::PadFocusExt;
use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, KeyDownEvent, Role, SharedString, div, px, rgb, svg};

use super::actions::PrimaryDoes;
use super::app::LauncherApp;
use super::palette::{Palette, THEME_OPTIONS};
use super::state::{SettingsPage, Tab};
use super::widgets;

const MOST: usize = 9;

/// Every setting by the words on its row, the page it is on, and other words people try.
pub const SETTINGS: [(&str, SettingsPage, &str); 38] = [
    ("Game folder", SettingsPage::General, "gta vi path location"),
    (
        "Ports folder",
        SettingsPage::General,
        "workspace install path location",
    ),
    (
        "Output folder",
        SettingsPage::General,
        "reports exports path",
    ),
    (
        "Cache folder",
        SettingsPage::General,
        "shader pipeline path",
    ),
    ("Opens on", SettingsPage::General, "start tab play ports"),
    (
        "Minimise when a port starts",
        SettingsPage::General,
        "launch window focus",
    ),
    (
        "Console window",
        SettingsPage::General,
        "output performance live",
    ),
    (
        "New port notifications",
        SettingsPage::General,
        "notify alert",
    ),
    (
        "Keep running in the tray",
        SettingsPage::General,
        "close background",
    ),
    (
        "Controller moves the launcher",
        SettingsPage::General,
        "gamepad navigation",
    ),
    (
        "Editions you own",
        SettingsPage::General,
        "ultimate edition vintage vice city pack dlc bonus",
    ),
    (
        "Anonymous sharing",
        SettingsPage::General,
        "privacy vice board reviews data",
    ),
    (
        "Language",
        SettingsPage::Appearance,
        "translation english deutsch german español spanish français french português portuguese русский russian chinese 中文 语言",
    ),
    (
        "Theme",
        SettingsPage::Appearance,
        "colour color dark light nord dracula look",
    ),
    (
        "Layout of your pages",
        SettingsPage::Appearance,
        "panels widgets arrange customize customise drag drop grid resize preset play page port",
    ),
    (
        "Christmas decorations",
        SettingsPage::Appearance,
        "winter snow lights festive",
    ),
    (
        "Reduce motion",
        SettingsPage::Accessibility,
        "animation transitions",
    ),
    (
        "High contrast",
        SettingsPage::Accessibility,
        "borders vision",
    ),
    (
        "Colour-blind status colours",
        SettingsPage::Accessibility,
        "color vision",
    ),
    (
        "Reduce background effects",
        SettingsPage::Accessibility,
        "glow banner gradient",
    ),
    ("Bold text", SettingsPage::Accessibility, "font weight"),
    (
        "Check for updates on start",
        SettingsPage::Updates,
        "refresh interval",
    ),
    (
        "Install port updates by itself",
        SettingsPage::Updates,
        "automatic auto update",
    ),
    ("Launcher updates", SettingsPage::Updates, "app version"),
    (
        "Graphics card",
        SettingsPage::Runtime,
        "gpu adapter fit nvidia amd intel",
    ),
    (
        "Runtime packs",
        SettingsPage::Runtime,
        "git python visual c++ dependencies install nvidia shader heap crash",
    ),
    (
        "Clear caches",
        SettingsPage::Cache,
        "shader disk space delete reset",
    ),
    (
        "Automatic save backups",
        SettingsPage::Saves,
        "before after",
    ),
    ("How many backups to keep", SettingsPage::Saves, "limit"),
    (
        "Session reports",
        SettingsPage::Statistics,
        "fps record stats",
    ),
    (
        "Session screenshots",
        SettingsPage::Statistics,
        "pictures interval",
    ),
    (
        "CPU, RAM and VRAM sampling",
        SettingsPage::Statistics,
        "system hardware",
    ),
    ("Network proxy", SettingsPage::Advanced, "http address"),
    (
        "MCP control",
        SettingsPage::Advanced,
        "claude opencode assistant server",
    ),
    ("Port source", SettingsPage::Advanced, "portwatch source"),
    ("Logs", SettingsPage::Advanced, "debug trace level"),
    ("About", SettingsPage::Advanced, "version licence"),
    (
        "Revert to legacy",
        SettingsPage::Advanced,
        "old version downgrade go back 2.6.5",
    ),
];

/// How well `text` answers `query`; every word has to be somewhere in it.
pub fn rank(query: &str, title: &str, extra: &str) -> Option<u32> {
    let extra = format!("{extra} {}", super::language::say(title)).to_lowercase();
    let title = title.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .try_fold(0, |sum, word| {
            let points = if title.starts_with(word) {
                0
            } else if title.split_whitespace().any(|part| part.starts_with(word)) {
                1
            } else if title.contains(word) {
                2
            } else if extra.contains(word) {
                4
            } else {
                return None;
            };
            Some(sum + points)
        })
}

pub fn find_settings(query: &str) -> Vec<(&'static str, SettingsPage)> {
    let mut found: Vec<_> = SETTINGS
        .iter()
        .filter_map(|(title, page, extra)| {
            let words = format!("{extra} {}", page.label());
            Some((rank(query, title, &words)?, *title, *page))
        })
        .collect();
    found.sort_by_key(|(points, _, _)| *points);
    found
        .into_iter()
        .map(|(_, title, page)| (title, page))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
enum Go {
    Port(String),
    Launch(String),
    Tab(Tab),
    Setting(SettingsPage),
    Theme(&'static str),
    Refresh,
    UpdateAll,
}

#[derive(Debug, Clone)]
struct Hit {
    title: String,
    detail: String,
    icon: &'static str,
    go: Go,
}

#[derive(Debug, Clone, Default)]
pub struct QuickFind {
    query: String,
    selected: usize,
}

impl LauncherApp {
    pub(super) fn toggle_quick_find(&mut self, cx: &mut Context<Self>) {
        self.quick_find = match self.quick_find {
            Some(_) => None,
            None => Some(QuickFind::default()),
        };
        self.open_dropdown = None;
        self.launch_menu = None;
        self.dialog_needs_focus = true;
        super::pad::reset_focus();
        cx.notify();
    }

    fn quick_hits(&self) -> Vec<Hit> {
        let query = self
            .quick_find
            .as_ref()
            .map_or("", |find| find.query.trim());
        let mut hits: Vec<(u32, Hit)> = Vec::new();
        let mut add = |bias: u32, extra: &str, hit: Hit| {
            if let Some(points) = rank(query, &hit.title, extra) {
                hits.push((points * 10 + bias, hit));
            }
        };
        let hit = |title: &str, detail: &str, icon, go| Hit {
            title: title.to_owned(),
            detail: detail.to_owned(),
            icon,
            go,
        };
        for row in &self.ports.rows {
            if row.installed && self.port_primary_state(row).does == PrimaryDoes::Launch {
                add(
                    0,
                    &format!("{} launch start", row.id),
                    hit(
                        &format!("Play {}", row.name),
                        "Start this port",
                        "icons/play.svg",
                        Go::Launch(row.id.clone()),
                    ),
                );
            }
            // An empty search is a short menu, not the whole list.
            if !query.is_empty() {
                add(
                    1,
                    &row.id,
                    hit(
                        &row.name,
                        if row.installed {
                            "Port · installed"
                        } else {
                            "Port"
                        },
                        "icons/ports.svg",
                        Go::Port(row.id.clone()),
                    ),
                );
            }
        }
        for (title, icon, tab) in [
            ("Play", "icons/play.svg", Tab::Play),
            ("Ports", "icons/ports.svg", Tab::Ports),
            ("Mods", "icons/mods.svg", Tab::Mods),
            ("Controllers", "icons/controller.svg", Tab::Controllers),
            ("Statistics", "icons/chart.svg", Tab::Statistics),
            ("Settings", "icons/sliders.svg", Tab::Settings),
        ] {
            if !tab.is_shown() {
                continue;
            }
            add(
                2,
                "page tab open go",
                hit(title, "Page", icon, Go::Tab(tab)),
            );
        }
        add(
            2,
            "reload trackers check",
            hit(
                "Refresh the port list",
                "Action",
                "icons/refresh.svg",
                Go::Refresh,
            ),
        );
        add(
            2,
            "upgrade newest",
            hit(
                "Update all ports",
                "Action",
                "icons/download.svg",
                Go::UpdateAll,
            ),
        );
        if !query.is_empty() {
            for (title, page, extra) in SETTINGS {
                add(
                    3,
                    extra,
                    hit(
                        title,
                        &format!("Settings · {}", page.label()),
                        page.icon(),
                        Go::Setting(page),
                    ),
                );
            }
            for (id, name) in THEME_OPTIONS {
                add(
                    4,
                    "theme colour color look",
                    hit(
                        &format!("{name} theme"),
                        "Switch theme",
                        "icons/palette.svg",
                        Go::Theme(id),
                    ),
                );
            }
        }
        hits.sort_by_key(|(points, _)| *points);
        hits.into_iter().take(MOST).map(|(_, hit)| hit).collect()
    }

    pub(super) fn quick_find_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let count = self.quick_hits().len();
        let paste =
            super::app::shortcut_key(&event.keystroke.modifiers) && event.keystroke.key == "v";
        let pasted = paste
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(find) = self.quick_find.as_mut() else {
            return;
        };
        let modifiers = &event.keystroke.modifiers;
        // AltGr arrives as Ctrl+Alt and types a character.
        let modified = super::app::shortcut_key(modifiers) != super::app::alt_blocks(modifiers);
        match event.keystroke.key.as_str() {
            "escape" => self.quick_find = None,
            "up" => find.selected = find.selected.checked_sub(1).unwrap_or(count.max(1) - 1),
            "down" | "tab" => find.selected = (find.selected + 1) % count.max(1),
            "enter" => {
                let index = find.selected;
                self.quick_go(index, cx);
            }
            "backspace" => {
                find.query.pop();
                find.selected = 0;
            }
            "space" => find.query.push(' '),
            key => {
                let typed = event
                    .keystroke
                    .key_char
                    .clone()
                    .or_else(|| (key.chars().count() == 1).then(|| key.to_owned()))
                    .filter(|_| !modified);
                if let Some(text) = pasted.or(typed) {
                    find.query.push_str(text.lines().next().unwrap_or_default());
                    find.selected = 0;
                }
            }
        }
        cx.notify();
    }

    fn quick_go(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(hit) = self.quick_hits().into_iter().nth(index) else {
            return;
        };
        self.quick_find = None;
        self.save_manager = None;
        match hit.go {
            Go::Port(id) => {
                self.select_app_tab(Tab::Ports, cx);
                self.shell.select_port(&id);
                self.remember_selected_port(&id, cx);
            }
            Go::Launch(id) => self.launch_port(&id, false, cx),
            Go::Tab(tab) => self.select_app_tab(tab, cx),
            Go::Setting(page) => self.open_settings_page(page, cx),
            Go::Theme(id) => self.set_setting("theme", serde_json::json!(id), cx),
            Go::Refresh => self.refresh_ports_live(true, cx),
            Go::UpdateAll => {
                if let Some(reason) = self.install_all_blocked() {
                    self.set_status(reason, true, cx);
                } else {
                    self.install_all_ports(true, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn open_settings_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.shell.active_tab != Tab::Settings {
            self.select_app_tab(Tab::Settings, cx);
        }
        self.settings_search.clear();
        self.search_target = None;
        if page == SettingsPage::Cache {
            self.open_cache_page(cx);
        } else {
            self.shell.select_settings_page(page);
        }
        super::pad::reset_focus();
        cx.notify();
    }
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(find) = &app.quick_find else {
        return div().into_any_element();
    };
    let hits = app.quick_hits();
    let field = div()
        .h(px(54.0))
        .px(px(16.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            svg()
                .flex_none()
                .path("icons/search.svg")
                .size(px(18.0))
                .text_color(rgb(p.muted)),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(16.0))
                .text_color(rgb(p.text))
                .child(widgets::single_line_with_caret(
                    "quick-find-text",
                    &find.query,
                    find.query.chars().count(),
                    true,
                    15.0,
                    50,
                    p,
                    app.snapshot.settings.reduce_motion(),
                )),
        )
        .when(find.query.is_empty(), |this| {
            this.child(widgets::meta_text("Ports, settings, themes and actions", p))
        });
    let mut list = div().p(px(8.0)).flex().flex_col().gap(px(2.0));
    if hits.is_empty() {
        list = list.child(
            div()
                .p(px(16.0))
                .text_color(rgb(p.muted))
                .child("Nothing matches. Try a port's name, or a word such as theme or folder."),
        );
    }
    for (index, hit) in hits.into_iter().enumerate() {
        let active = index == find.selected;
        let picture = icon_tile(hit.icon, 34.0, p);
        list = list.child(
            div()
                .id(SharedString::from(format!("quick-hit-{index}")))
                .role(Role::Button)
                .aria_label(hit.title.clone())
                .cursor_pointer()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .rounded(px(10.0))
                .when(active, |this| this.bg(rgb(p.panel2)))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(picture)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(hit.title),
                )
                .child(widgets::meta_text(hit.detail, p))
                .on_click(cx.listener(move |this, _, _, cx| this.quick_go(index, cx)))
                .pad_focus(),
        );
    }
    let hint = div()
        .px(px(16.0))
        .py(px(8.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .child(widgets::meta_text(
            "Up and Down to choose  ·  Enter to open  ·  Esc to close",
            p,
        ));
    div()
        .id("quick-find")
        .occlude()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .pt(px(90.0))
        .bg(gpui::rgba(0x00000088))
        .on_click(cx.listener(|this, _, _, cx| {
            this.quick_find = None;
            cx.notify();
        }))
        .child(
            widgets::panel_card(p, 16.0)
                .id("quick-find-card")
                .occlude()
                .w(px(620.0))
                .map(|card| widgets::floating(card, p))
                .flex()
                .flex_col()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(field)
                .child(list)
                .child(hint),
        )
        .into_any_element()
}

/// An icon on a soft square in the theme's colour.
pub fn icon_tile(icon: &'static str, side: f32, p: &Palette) -> gpui::Div {
    div()
        .flex_none()
        .size(px(side))
        .rounded(px(side * 0.27))
        .bg(widgets::with_alpha(widgets::chart_ink(p), 0x26))
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path(icon)
                .size(px(side * 0.52))
                .text_color(rgb(widgets::chart_ink(p))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_found_by_their_words_and_by_other_words() {
        let first = |query| find_settings(query).first().copied();
        assert_eq!(first("theme"), Some(("Theme", SettingsPage::Appearance)));
        assert_eq!(first("gpu"), Some(("Graphics card", SettingsPage::Runtime)));
        assert_eq!(
            first("claude"),
            Some(("MCP control", SettingsPage::Advanced))
        );
        assert!(find_settings("zebra").is_empty());
        assert_eq!(find_settings("").len(), SETTINGS.len());
    }

    #[test]
    fn a_title_that_starts_with_the_word_comes_first() {
        assert!(rank("lar", "LARP", "") < rank("lar", "Play LARP", ""));
        assert_eq!(rank("play zebra", "Play LARP", ""), None);
    }
}
