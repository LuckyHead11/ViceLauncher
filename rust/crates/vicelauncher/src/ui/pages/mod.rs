use gpui::prelude::*;
use gpui::{AnyElement, div, px, rgb};

use super::palette::Palette;
use super::widgets;

pub mod mods;
pub mod play;
pub mod ports;
pub mod sessions;
pub mod settings;

/// Centre card used for tabs whose services have not landed in the shell phase.
pub fn placeholder(eyebrow: &'static str, title: &'static str, p: &Palette) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            widgets::card(p)
                .p(px(28.0))
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(widgets::eyebrow(eyebrow, p))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .child(widgets::meta_text(
                    "This screen is a shell placeholder until its services phase.",
                    p,
                )),
        )
        .into_any_element()
}
