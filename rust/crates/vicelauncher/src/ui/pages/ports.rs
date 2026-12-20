use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb};

use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::state::{find_runner, port_subtitle, port_title};
use super::super::widgets;

fn kv(label: &'static str, value: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .pt(px(6.0))
        .flex()
        .flex_col()
        .child(widgets::eyebrow(label, p))
        .child(
            div()
                .mt(px(2.0))
                .text_size(px(12.5))
                .text_color(rgb(p.text))
                .child(value.into()),
        )
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let selected = app.shell.selected_port.as_deref();
    let runners = &app.snapshot.catalog.runners;

    let mut list = div()
        .id("ports-list")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px(px(12.0))
        .py(px(6.0));
    for (index, runner) in runners.iter().enumerate() {
        let active = selected.is_some_and(|id| id.eq_ignore_ascii_case(&runner.id));
        let title = if runner.name.trim().is_empty() {
            runner.id.clone()
        } else {
            runner.name.clone()
        };
        let meta = if runner.gpu.is_empty() {
            format!("{} · {}", runner.id, runner.approach)
        } else {
            format!(
                "{} · {} · {}",
                runner.id,
                runner.approach,
                runner.gpu.join(" / ")
            )
        };
        let id = runner.id.clone();
        let row = div()
            .id(SharedString::from(format!("port-row-{}", runner.id)))
            .role(Role::Button)
            .aria_label(title.clone())
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(rgb(if active { p.panel2 } else { p.panel }))
            .border_1()
            .border_color(rgb(if active { p.accent } else { p.panel }))
            .hover(|style| style.bg(rgb(p.panel2)))
            .active(|style| style.opacity(0.82))
            .child(
                div()
                    .w(px(24.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child(format!("{:02}", index + 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(meta),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shell.select_port(&id);
                cx.notify();
            }));
        list = list.child(row);
    }

    let left = div()
        .w(px(340.0))
        .h_full()
        .flex()
        .flex_col()
        .bg(rgb(p.panel))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(widgets::eyebrow("ALL PORTS", p))
                        .child(widgets::meta_text(format!("{} ports", runners.len()), p)),
                )
                .child(
                    div()
                        .h(px(34.0))
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .rounded(px(8.0))
                        .bg(rgb(p.panel2))
                        .border_1()
                        .border_color(rgb(p.line))
                        .text_size(px(12.0))
                        .text_color(rgb(p.muted))
                        .child("Search ports"),
                ),
        )
        .child(list);

    let detail = if let Some(id) = selected {
        let title = port_title(&app.snapshot.catalog, id);
        let subtitle = port_subtitle(&app.snapshot.catalog, id);
        let mut content = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(title),
            )
            .child(div().mt(px(4.0)).child(widgets::meta_text(subtitle, p)));

        if let Some(runner) = find_runner(&app.snapshot.catalog, id) {
            if !runner.notes.trim().is_empty() {
                content = content.child(
                    div()
                        .mt(px(12.0))
                        .text_size(px(13.0))
                        .text_color(rgb(p.text))
                        .child(runner.notes.trim().to_owned()),
                );
            }
            let recipe = &runner.recipe;
            let mut about = widgets::card(p)
                .mt(px(16.0))
                .p(px(16.0))
                .flex()
                .flex_col()
                .child(widgets::eyebrow("ABOUT THIS BUILD", p))
                .child(kv("PORT ID", runner.id.clone(), p))
                .child(kv("APPROACH", runner.approach.clone(), p));
            if !runner.gpu.is_empty() {
                about = about.child(kv("GPU", runner.gpu.join(" / "), p));
            }
            if !recipe.source.kind.trim().is_empty() {
                about = about.child(kv("SOURCE", recipe.source.kind.clone(), p));
            }
            if recipe.source.kind.eq_ignore_ascii_case("git") && !recipe.branch.trim().is_empty() {
                about = about.child(kv("BRANCH", recipe.branch.clone(), p));
            }
            content = content.child(about).child(
                div()
                    .mt(px(16.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(widgets::primary_button("port-launch", "Launch", p))
                    .child(widgets::secondary_button("port-mods", "Mods", p))
                    .child(widgets::secondary_button("port-saves", "Save manager", p))
                    .child(widgets::secondary_button("port-folder", "Open folder", p))
                    .child(widgets::secondary_icon_button(
                        "port-github",
                        "github.svg",
                        "GitHub",
                        p,
                    )),
            );
        } else {
            content = content.child(div().mt(px(12.0)).child(widgets::meta_text(
                "Not in the loaded runner catalogue; showing the saved selection.",
                p,
            )));
        }

        div()
            .id("port-detail")
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_y_scroll()
            .p(px(22.0))
            .child(content)
    } else {
        div()
            .id("port-detail-empty")
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                widgets::card(p)
                    .p(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(widgets::eyebrow("NO PORT SELECTED", p))
                    .child(
                        div()
                            .mt(px(6.0))
                            .text_size(px(13.0))
                            .text_color(rgb(p.text))
                            .child("Choose a port in the list."),
                    ),
            )
    };

    div()
        .size_full()
        .flex()
        .child(left)
        .child(detail)
        .into_any_element()
}
