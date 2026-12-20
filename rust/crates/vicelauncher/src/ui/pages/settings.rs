use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb};

use super::super::app::LauncherApp;
use super::super::palette::{Palette, THEME_OPTIONS, palette};
use super::super::widgets;
use vl_core::theme::normalize_theme;

const SETTINGS_PAGES: [&str; 7] = [
    "General",
    "Appearance",
    "Updates",
    "Runtime",
    "Saves",
    "Statistics",
    "Advanced",
];

fn checkbox(checked: bool, label: &'static str, p: &Palette) -> Div {
    let box_el = if checked {
        div()
            .size(px(16.0))
            .rounded(px(4.0))
            .bg(rgb(p.accent))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(rgb(p.accent_text))
            .child("✓")
    } else {
        div()
            .size(px(16.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
    };
    div().flex().items_center().gap_2().child(box_el).child(
        div()
            .text_size(px(13.0))
            .text_color(rgb(p.text))
            .child(label),
    )
}

fn card_title(title: &'static str, p: &Palette) -> Div {
    div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .child(title)
}

fn theme_chip(
    id: &'static str,
    name: &'static str,
    selected: bool,
    system_dark: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> impl IntoElement {
    let preview = palette(id, system_dark);
    let pref = id.to_owned();
    div()
        .id(SharedString::from(format!("theme-{id}")))
        .role(Role::Button)
        .aria_label(name)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_2()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(if selected { p.panel2 } else { p.panel }))
        .border_1()
        .border_color(rgb(if selected { p.accent } else { p.line }))
        .hover(|style| style.bg(rgb(p.panel2)))
        .active(|style| style.opacity(0.82))
        .child(
            div()
                .relative()
                .size(px(20.0))
                .rounded(px(4.0))
                .bg(rgb(preview.window))
                .border_1()
                .border_color(rgb(preview.line))
                .child(
                    div()
                        .absolute()
                        .right(px(3.0))
                        .bottom(px(3.0))
                        .size(px(6.0))
                        .rounded(px(3.0))
                        .bg(rgb(preview.accent)),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(name),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.shell.set_theme_pref(&pref);
            cx.notify();
        }))
}

pub fn render(
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    system_dark: bool,
) -> AnyElement {
    let current = normalize_theme(&app.shell.theme_pref);

    let mut nav = div()
        .w(px(176.0))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(rgb(p.line))
        .p(px(10.0))
        .child(
            div()
                .px(px(8.0))
                .py(px(8.0))
                .child(widgets::eyebrow("SETTINGS", p)),
        );
    for page in SETTINGS_PAGES {
        let active = page == "Appearance";
        nav = nav.child(
            div()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(6.0))
                .bg(rgb(if active { p.panel2 } else { p.window }))
                .border_1()
                .border_color(rgb(if active { p.line } else { p.window }))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(page),
        );
    }

    let mut chips = div().flex().flex_wrap().gap_2().pt(px(8.0));
    for (id, name) in THEME_OPTIONS {
        let selected = normalize_theme(&app.shell.theme_pref) == id;
        chips = chips.child(theme_chip(id, name, selected, system_dark, p, cx));
    }
    let current_name = THEME_OPTIONS
        .iter()
        .find(|(id, _)| *id == current)
        .map(|(_, name)| *name)
        .unwrap_or("Dark");

    let theme_card = widgets::panel_card(p, 10.0)
        .p(px(18.0))
        .flex()
        .flex_col()
        .child(card_title("Theme", p))
        .child(chips)
        .child(
            div().mt(px(10.0)).child(widgets::meta_text(
                format!(
                    "{current_name}. Dark, Light and System follow the desktop, five extra palettes are built in: Nord, Tokyo Night, Catppuccin Mocha, Gruvbox Dark and Rosé Pine Dawn."
                ),
                p,
            )),
        );

    let motion_card = widgets::panel_card(p, 10.0)
        .p(px(18.0))
        .flex()
        .flex_col()
        .child(card_title("Motion", p))
        .child(div().mt(px(10.0)).child(checkbox(
            app.snapshot.settings.reduce_motion(),
            "Reduce motion",
            p,
        )))
        .child(div().mt(px(8.0)).ml(px(24.0)).child(widgets::meta_text(
            "Turns off tab and page transition animations.",
            p,
        )));

    let winter_card = widgets::panel_card(p, 10.0)
        .p(px(18.0))
        .flex()
        .flex_col()
        .child(card_title("Winter", p))
        .child(
            div().mt(px(10.0)).child(checkbox(
                app.snapshot.settings.christmas_decorations(),
                "Christmas decorations",
                p,
            )),
        )
        .child(
            div()
                .mt(px(8.0))
                .ml(px(24.0))
                .child(widgets::meta_text(
                    "Santa hat, lights and snowflakes. Automatically off from January 2; this setting returns on November 15.",
                    p,
                )),
        );

    let content = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .id("settings-scroll")
        .overflow_y_scroll()
        .p(px(22.0))
        .child(
            div()
                .max_w(px(760.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Appearance"),
                )
                .child(div().mt(px(-10.0)).child(widgets::meta_text(
                    "Themes, motion and seasonal decorations.",
                    p,
                )))
                .child(theme_card)
                .child(motion_card)
                .child(winter_card),
        );

    div()
        .size_full()
        .flex()
        .child(nav)
        .child(content)
        .into_any_element()
}
