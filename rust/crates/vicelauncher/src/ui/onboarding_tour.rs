//! The page of first-run setup that shows what the launcher can do: one card for each feature, with
//! a small working picture of it drawn from the same parts as the real pages.

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, SharedString, div, px, relative, rgb, svg};
use vl_core::controller::{ControllerKind, InputId, PadState};

use super::palette::Palette;
use super::palette_extra::extra;
use super::widgets::{self, chart_ink, gradient_bar, with_alpha};

const STAGE: f32 = 112.0;

pub(super) fn render(updated: bool, p: &Palette) -> AnyElement {
    let mut new = vec![
        card(
            "Any controller, by itself",
            "PS5, PS4, Xbox, Switch, Steam and other controllers are found and ready to use.",
            pad(p),
            p,
        ),
        card(
            "Buttons your way",
            "Any button can be another button, a key or the mouse. Each port can have its own set.",
            remap(p),
            p,
        ),
        card(
            "One save, every port",
            "Play on in another port where you stopped. Each save is backed up first.",
            sync(p),
            p,
        ),
        card(
            "See how far you are",
            "Your story progress is read straight from the save.",
            story(p),
            p,
        ),
        card(
            "Mods with a switch",
            "Turn a mod on or off for each port. It is put back after an update.",
            mods(p),
            p,
        ),
        card(
            "Two ports side by side",
            "Compare score, progress and what players say before you choose.",
            compare(p),
            p,
        ),
        card(
            "Find anything",
            "Press Ctrl and K to jump to a port, a page or a setting.",
            find(p),
            p,
        ),
        card(
            "Your look",
            "Fourteen themes, bigger text, high contrast and less motion.",
            look(p),
            p,
        ),
    ];
    // Mac ports read controllers by themselves and take no mods.
    if vl_services::mac::ON_MAC {
        new.remove(4);
        new.drain(..2);
    }
    let known = vec![
        card(
            "Finds the best port for your PC",
            "Every port gets a score for your graphics card, processor and memory.",
            fit(p),
            p,
        ),
        card(
            "Install and update in one press",
            "Downloads, builds and keeps your settings. What changed is shown after each update.",
            install(p),
            p,
        ),
        card(
            "Knows which ports move forward",
            "PortWatch checks each port every day. An arrow shows what got better.",
            watch(p),
            p,
        ),
        card(
            "How it really ran",
            "Frame rate, time played and memory for every session you play.",
            stats(p),
            p,
        ),
        card(
            "Tells you what went wrong",
            "When a port closes by itself, you get the likely reason and the fix.",
            failure(p),
            p,
        ),
        card(
            "What other players say",
            "Live player numbers and reviews from people with a PC like yours.",
            players(p),
            p,
        ),
    ];
    // Someone new sees the basics first; someone who updated sees what they do not know yet.
    let groups = if updated {
        [("NEW IN THIS VERSION", new), ("STILL HERE", known)]
    } else {
        [("PICK, INSTALL AND PLAY", known), ("MAKE IT YOURS", new)]
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .children(
            groups
                .into_iter()
                .map(|(heading, cards)| group(heading, cards, p)),
        )
        .into_any_element()
}

fn group(heading: &'static str, cards: Vec<Div>, p: &Palette) -> Div {
    let mut list = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(widgets::eyebrow(heading, p));
    let mut cards = cards.into_iter();
    while let Some(left) = cards.next() {
        list = list.child(
            div()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(16.0))
                .child(left)
                .children(cards.next()),
        );
    }
    list
}

fn card(title: &'static str, line: &'static str, stage: Div, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .rounded(px(16.0))
        .overflow_hidden()
        .bg(rgb(p.play_card))
        .map(|card| widgets::raised(card, p))
        .child(gradient_bar(extra(p.id).rail, p).w_full().h(px(3.0)))
        .child(
            div()
                .w_full()
                .h(px(STAGE))
                .px(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(with_alpha(p.panel2, 0x90))
                .child(stage),
        )
        .child(
            div()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.muted))
                        .child(line),
                ),
        )
}

fn text(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(value.into())
}

fn row() -> Div {
    div().flex().items_center().gap(px(8.0))
}

fn column() -> Div {
    div().w_full().flex().flex_col().gap(px(8.0))
}

fn icon(path: &'static str, size: f32, color: u32) -> gpui::Svg {
    svg()
        .flex_none()
        .path(path)
        .size(px(size))
        .text_color(rgb(color))
}

fn bar(share: f32, height: f32, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .h(px(height))
        .rounded(px(height / 2.0))
        .overflow_hidden()
        .bg(rgb(p.line))
        .child(
            div()
                .h_full()
                .w(relative(share))
                .rounded(px(height / 2.0))
                .overflow_hidden()
                .child(gradient_bar(extra(p.id).progress, p).size_full()),
        )
}

fn key(label: &'static str, p: &Palette) -> Div {
    text(label, 13.0, p.text)
        .px(px(12.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(p.line))
        .font_weight(FontWeight::SEMIBOLD)
}

fn fit(p: &Palette) -> Div {
    let line = |name: &'static str, share: f32| {
        row()
            .child(text(name, 11.0, p.muted).w(px(64.0)))
            .child(bar(share, 6.0, p))
    };
    row()
        .w_full()
        .gap(px(24.0))
        .child(
            div()
                .flex_none()
                .child(super::art::fit_gauge(Some(93), 84.0, p)),
        )
        .child(
            column()
                .child(line("Graphics", 0.94))
                .child(line("Processor", 0.86))
                .child(line("Memory", 0.72)),
        )
}

fn pad(p: &Palette) -> Div {
    let state = PadState {
        left_x: 0.7,
        left_y: 0.5,
        ..PadState::default()
            .press(InputId::South)
            .press(InputId::DpadUp)
    };
    div().child(super::controller_diagram::controller_diagram_sized(
        ControllerKind::Ps5,
        &state,
        170.0,
        p,
    ))
}

fn install(p: &Palette) -> Div {
    column()
        .child(
            row()
                .child(icon("icons/download.svg", 16.0, chart_ink(p)))
                .child(text("Installing", 13.0, p.text).font_weight(FontWeight::SEMIBOLD))
                .child(div().flex_1())
                .child(text("64%", 13.0, p.text)),
        )
        .child(row().child(bar(0.64, 8.0, p)))
        .child(text(
            "Your game files are only read, never changed.",
            11.0,
            p.muted,
        ))
}

fn sync(p: &Palette) -> Div {
    let port = |name: &'static str| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .child(icon("icons/save.svg", 24.0, chart_ink(p)))
            .child(text(name, 13.0, p.text).font_weight(FontWeight::SEMIBOLD))
            .child(text("Mission 14", 11.0, p.muted))
    };
    row()
        .gap(px(16.0))
        .child(port("One port"))
        .child(gradient_bar(extra(p.id).rail, p).w(px(56.0)).h(px(3.0)))
        .child(icon("icons/refresh.svg", 16.0, p.success))
        .child(gradient_bar(extra(p.id).rail, p).w(px(56.0)).h(px(3.0)))
        .child(port("Another"))
}

fn story(p: &Palette) -> Div {
    column()
        .child(
            row()
                .items_end()
                .child(text("38%", 32.0, p.text).font_weight(FontWeight::BOLD))
                .child(text("of the story", 13.0, p.muted).pb(px(4.0))),
        )
        .child(row().child(bar(0.38, 8.0, p)))
}

fn watch(p: &Palette) -> Div {
    let line = |name: &'static str, share: f32, better: bool| {
        row()
            .child(text(name, 13.0, p.text).w(px(72.0)))
            .child(bar(share, 6.0, p))
            .child(text(if better { "▲" } else { "" }, 11.0, p.success).w(px(12.0)))
    };
    column()
        .child(line("Graphics", 0.82, true))
        .child(line("Missions", 0.55, true))
        .child(line("Sound", 0.68, false))
}

fn mods(p: &Palette) -> Div {
    let line = |id: &'static str, name: &'static str, on: bool| {
        row()
            .child(icon("icons/mods.svg", 16.0, p.muted))
            .child(text(name, 13.0, p.text))
            .child(div().flex_1())
            .child(widgets::switch(id, on, p))
    };
    column()
        .child(line("tour-mod-one", "Sharper roads", true))
        .child(line("tour-mod-two", "More traffic", false))
}

fn stats(p: &Palette) -> Div {
    const BARS: [f32; 14] = [
        0.42, 0.55, 0.5, 0.63, 0.7, 0.66, 0.78, 0.6, 0.74, 0.86, 0.8, 0.92, 0.84, 0.95,
    ];
    row()
        .w_full()
        .gap(px(24.0))
        .child(
            div()
                .child(text("58", 32.0, p.text).font_weight(FontWeight::BOLD))
                .child(text("frames a second", 11.0, p.muted)),
        )
        .child(
            div()
                .flex_1()
                .h(px(72.0))
                .flex()
                .items_end()
                .gap(px(4.0))
                .children(BARS.into_iter().map(|share| {
                    div()
                        .flex_1()
                        .h(relative(share))
                        .rounded_t(px(2.0))
                        .bg(rgb(chart_ink(p)))
                })),
        )
}

fn remap(p: &Palette) -> Div {
    let line = |from: &'static str, to: &'static str| {
        row()
            .gap(px(12.0))
            .child(key(from, p))
            .child(icon("icons/chevron-right.svg", 13.0, p.muted))
            .child(key(to, p))
    };
    row()
        .gap(px(24.0))
        .child(line("L3", "Shift"))
        .child(line("R1", "Mouse"))
}

fn compare(p: &Palette) -> Div {
    let line = |name: &'static str, left: f32, right: f32| {
        row()
            .child(
                div().flex_1().flex().justify_end().child(
                    div()
                        .h(px(8.0))
                        .w(relative(left))
                        .rounded(px(4.0))
                        .bg(rgb(chart_ink(p))),
                ),
            )
            .child(
                text(name, 11.0, p.muted)
                    .w(px(64.0))
                    .text_align(gpui::TextAlign::Center),
            )
            .child(
                div().flex_1().child(
                    div()
                        .h(px(8.0))
                        .w(relative(right))
                        .rounded(px(4.0))
                        .bg(rgb(p.muted)),
                ),
            )
    };
    column()
        .child(line("Score", 0.92, 0.7))
        .child(line("Progress", 0.6, 0.85))
        .child(line("Players", 0.75, 0.4))
}

fn failure(p: &Palette) -> Div {
    column()
        .child(
            row().child(icon("icons/alert.svg", 16.0, p.warn)).child(
                text("A game file is missing", 13.0, p.text).font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .child(
            row()
                .child(icon("icons/wrench.svg", 16.0, chart_ink(p)))
                .child(text(
                    "Check your game folder, then try again.",
                    13.0,
                    p.muted,
                )),
        )
}

fn players(p: &Palette) -> Div {
    let star = |on: bool| icon("icons/star.svg", 20.0, if on { p.warn } else { p.line });
    column()
        .items_center()
        .child(
            row()
                .gap(px(4.0))
                .children([true, true, true, true, false].map(star)),
        )
        .child(text("4 of 5 from players with your card", 13.0, p.text))
        .child(
            row()
                .child(div().size(px(8.0)).rounded(px(4.0)).bg(rgb(p.success)))
                .child(text("People playing right now", 11.0, p.muted)),
        )
}

fn find(p: &Palette) -> Div {
    column()
        .child(
            row()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.line))
                .child(icon("icons/search.svg", 16.0, p.muted))
                .child(text("saves", 13.0, p.text)),
        )
        .child(row().child(key("Ctrl", p)).child(key("K", p)).child(text(
            "opens it anywhere",
            11.0,
            p.muted,
        )))
}

fn look(p: &Palette) -> Div {
    row()
        .gap(px(12.0))
        .children(super::palette::PALETTES.iter().take(6).map(|theme| {
            div()
                .size(px(44.0))
                .rounded(px(10.0))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(theme.panel))
                .flex()
                .flex_col()
                .justify_end()
                .child(div().h(px(14.0)).w_full().bg(rgb(theme.accent)))
        }))
}
