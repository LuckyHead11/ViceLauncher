use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, IntoElement, div, px, rgb};

use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::state::{play_button_label, port_subtitle, port_title, quick_runners};
use super::super::widgets;
use super::super::widgets::Glow;

fn stat(value: &'static str, label: &'static str, p: &Palette) -> Div {
    div()
        .w(px(165.0))
        .pb(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(22.0))
                .font_family("Cascadia Mono")
                .text_color(rgb(p.text))
                .child(value),
        )
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
}

fn stat_owned(value: String, label: &'static str, p: &Palette) -> Div {
    div()
        .w(px(165.0))
        .pb(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(22.0))
                .font_family("Cascadia Mono")
                .text_color(rgb(p.text))
                .child(value),
        )
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let selected = app.shell.selected_port.as_deref();
    let selected_title = selected.map(|id| port_title(&app.snapshot.catalog, id));
    let title = selected_title
        .clone()
        .unwrap_or_else(|| "No port selected".to_owned());
    let subtitle = selected
        .map(|id| {
            let base = port_subtitle(&app.snapshot.catalog, id);
            match app.ports.find(id) {
                Some(row) if row.installed => {
                    format!("Installed ? fit {} ? {base}", row.score.unwrap_or(0))
                }
                Some(row) => format!("Not installed ? fit {} ? {base}", row.score.unwrap_or(0)),
                None => base,
            }
        })
        .unwrap_or_else(|| "Open Ports to choose a build from the catalogue.".to_owned());
    let selected_row = selected.and_then(|id| app.ports.find(id));
    let fit_text = selected_row
        .and_then(|row| row.score)
        .map(|score| format!("{score} / 100"))
        .unwrap_or_else(|| "?".to_owned());
    let playtime_text = selected_row
        .filter(|row| row.playtime_seconds >= 60.0)
        .map(|row| format!("{} min", (row.playtime_seconds / 60.0).round() as i64))
        .unwrap_or_else(|| "?".to_owned());

    let mut play_button =
        widgets::primary_button("play-now", play_button_label(selected_title.as_deref()), p);
    if let Some(id) = selected.map(str::to_owned) {
        play_button = play_button.on_click(cx.listener(move |this, _, _, cx| {
            this.shell.open_port(&id);
            cx.notify();
        }));
    }

    let left = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow("LAST PLAYED", p))
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(40.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(title.clone()),
        )
        .child(div().mt(px(8.0)).child(widgets::meta_text(subtitle, p)))
        .child(
            div()
                .mt(px(20.0))
                .flex()
                .items_center()
                .gap_2()
                .child(play_button)
                .child(widgets::secondary_icon_button(
                    "play-github",
                    "github.svg",
                    "GitHub",
                    p,
                )),
        )
        .child(div().mt(px(12.0)).child(widgets::meta_text(
            "Starts with the flags the port's own documentation gives. Settings and saves stay put.",
            p,
        )));

    let stats = div()
        .w(px(330.0))
        .flex()
        .flex_wrap()
        .child(stat_owned(fit_text, "FIT FOR THIS PC", p))
        .child(stat("—", "BOARD RATING", p))
        .child(stat("—", "LAST PLAYED", p))
        .child(stat_owned(playtime_text, "PLAYTIME", p));

    let last_card = widgets::card(p)
        .px(px(24.0))
        .py(px(20.0))
        .flex()
        .items_center()
        .child(left)
        .child(stats);

    let quick = quick_runners(&app.snapshot.catalog, selected);
    let mut row = div().flex().gap_2();
    if quick.is_empty() {
        row = row.child(widgets::meta_text("No runners in the loaded catalogue.", p));
    } else {
        for (index, runner) in quick.into_iter().enumerate() {
            let heading = match index {
                0 => "BEST FOR YOUR PC",
                1 => "TRENDING NOW",
                _ => "MORE TO PLAY",
            };
            let id = runner.id.clone();
            let title = if runner.name.trim().is_empty() {
                runner.id.clone()
            } else {
                runner.name.clone()
            };
            let detail = if runner.approach.trim().is_empty() {
                runner.id.clone()
            } else {
                format!("{} · {}", runner.id, runner.approach.trim())
            };
            let tile_id: &'static str = match index {
                0 => "quick-0",
                1 => "quick-1",
                2 => "quick-2",
                _ => "quick-3",
            };
            let tile = widgets::quick_tile(tile_id, heading, title, detail, p).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.shell.open_port(&id);
                    cx.notify();
                }),
            );
            row = row.child(tile);
        }
    }

    let quick_section = div()
        .pt(px(18.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("QUICK PLAY", p))
                .child(widgets::meta_text(
                    "Choose a port to open its card in Ports, with every action.",
                    p,
                )),
        )
        .child(row.pt(px(8.0)));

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
                    div().w_full().flex().justify_center().child(
                        div()
                            .w_full()
                            .max_w(px(1180.0))
                            .px(px(44.0))
                            .pt(px(22.0))
                            .pb(px(28.0))
                            .child(last_card)
                            .child(quick_section),
                    ),
                ),
        )
        .into_any_element()
}
