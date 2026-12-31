//! The frame shared by a port's Options and Tools screens: a way back, the port's name, a switch
//! between the two, and one line at the bottom for what just happened.
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, px, rgb, svg};

use super::actions::PrimaryAction;
use super::app::LauncherApp;
use super::options::OptionsView;
use super::palette::Palette;
use super::state::Tab;
use super::widgets::{self, Glow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Options,
    Tools,
}

pub fn back_label(tab: Tab) -> &'static str {
    match tab {
        Tab::Play => "Back to Play",
        Tab::Ports => "Back to Ports",
        Tab::Mods => "Back to Mods",
        Tab::Online => "Back to Online",
        Tab::Controllers => "Back to Input",
        Tab::Statistics => "Back to Stats",
        Tab::Settings => "Back to Settings",
    }
}

pub fn back_button(
    id: &'static str,
    app: &LauncherApp,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    widgets::secondary_icon_button_sized(
        id,
        "icons/arrow-left.svg",
        back_label(app.shell.active_tab),
        p,
        12.0,
        11.0,
        5.0,
    )
    .flex_none()
    .on_click(cx.listener(|this, _, _, cx| {
        this.leave_port_screen(cx);
    }))
    .pad_focus()
}

impl LauncherApp {
    /// Closes whichever of Options, Tools and the Save manager is open, so the tab shows again.
    pub(super) fn leave_port_screen(&mut self, cx: &mut Context<Self>) {
        self.options_view = None;
        self.tools = None;
        self.save_manager = None;
        self.find_view = None;
        self.layout_view = None;
        self.search_target = None;
        self.open_dropdown = None;
        self.launch_menu = None;
        self.refresh_engines();
        super::pad::reset_focus();
        cx.notify();
    }

    pub(super) fn open_options(&mut self, port_id: &str, cx: &mut Context<Self>) {
        self.leave_port_screen(cx);
        self.options_view = Some(OptionsView::new(port_id));
    }

    /// The id the Vice Board lists a port under, for the engine it plays.
    pub(super) fn board_id(&self, port_id: &str) -> String {
        let native = self
            .ports
            .rows
            .iter()
            .any(|row| row.id == port_id && row.native == Some(true));
        vl_services::board::board_port(port_id, "", native).0
    }

    /// True while a screen lies over the selected tab.
    pub(super) fn port_screen_open(&self) -> bool {
        self.options_view.is_some()
            || self.tools.is_some()
            || self.save_manager.is_some()
            || self.find_view.is_some()
            || self.layout_view.is_some()
    }
}

fn part_button(
    part: Part,
    now: Part,
    port_id: &str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let (id, label, icon) = match part {
        Part::Options => ("port-part-options", "Options", "icons/sliders.svg"),
        Part::Tools => ("port-part-tools", "Tools", "icons/wrench.svg"),
    };
    let on = part == now;
    let port_id = port_id.to_owned();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .min_h(px(32.0))
        .px(px(16.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded(px(8.0))
        .text_size(px(13.0))
        .font_weight(if on {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if on { p.text } else { p.muted }))
        .when(on, |this| this.bg(widgets::with_alpha(p.accent, 0x2E)))
        .when(!on, |this| {
            this.hover(|style| style.text_color(rgb(p.text)))
        })
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(14.0))
                .text_color(rgb(if on { p.accent } else { p.muted })),
        )
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            if on {
                return;
            }
            match part {
                Part::Options => this.open_options(&port_id, cx),
                Part::Tools => {
                    let before = this.options_view.take();
                    this.open_tools(&port_id, cx);
                    // A port without a recipe has no tools, so its options stay open.
                    if this.tools.is_none() {
                        this.options_view = before;
                    }
                }
            }
            cx.notify();
        }))
        .pad_focus()
}

pub fn port_name(app: &LauncherApp, port_id: &str) -> String {
    app.ports
        .find(port_id)
        .map(|row| row.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| port_id.to_owned())
}

/// The services start a message with the port's id ("cnf is already running"); show its name.
pub fn with_port_name(app: &LauncherApp, message: String) -> String {
    match message.split_once(' ') {
        Some((id, rest)) if app.ports.find(id).is_some() => {
            format!("{} {rest}", port_name(app, id))
        }
        _ => message,
    }
}

/// The whole screen around `body`.
pub fn frame(
    app: &LauncherApp,
    part: Part,
    port_id: &str,
    chips: Vec<Div>,
    body: impl IntoElement,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let parts = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.0))
        .p(px(3.0))
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(p.line))
        .child(part_button(Part::Options, part, port_id, p, cx))
        .child(part_button(Part::Tools, part, port_id, p, cx));
    let (hint, done_id) = match part {
        Part::Options => (
            "Changes count from the next time you start this port.",
            "options-done",
        ),
        Part::Tools => ("These only touch this port.", "tools-done"),
    };
    shell(
        app,
        port_name(app, port_id),
        chips,
        Some(parts),
        hint,
        done_id,
        body,
        p,
        cx,
    )
}

/// A screen over the selected tab: a way back, a title, and a line for what just happened.
#[allow(clippy::too_many_arguments)]
pub fn shell(
    app: &LauncherApp,
    title: String,
    chips: Vec<Div>,
    side: Option<Div>,
    hint: &'static str,
    done_id: &'static str,
    body: impl IntoElement,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let header = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.0))
        .px(px(24.0))
        .py(px(12.0))
        .bg(rgb(p.play_card))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(back_button("port-screen-back", app, p, cx))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                )
                .children(chips.into_iter().map(|chip| chip.flex_none())),
        )
        .children(side);
    let (note, color) = match app.status_message.as_ref() {
        Some(message) => (
            SharedString::from(message.text.clone()),
            if message.ok { p.muted } else { p.danger },
        ),
        None => (hint.into(), p.muted),
    };
    let footer = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .px(px(24.0))
        .py(px(8.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(11.0))
                .text_color(rgb(color))
                .child(note),
        )
        .child(app.primary_button_ext(
            done_id,
            "Done",
            Some("icons/check.svg"),
            p,
            13.0,
            20.0,
            7.0,
            Some(108.0),
            PrimaryAction::ClosePortScreen,
            cx,
        ));
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.window))
        .child(widgets::glow(p, Glow::SessionsViolet))
        .child(widgets::glow(p, Glow::SessionsPink))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .child(widgets::drop_open(header, "port-screen-in-head"))
                .child(div().flex_1().min_h(px(0.0)).child(body))
                .child(footer),
        )
        .into_any_element()
}

/// One line of a card: what it is, what it does, and its controls on the right.
pub fn line(
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    first: bool,
    p: &Palette,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(16.0))
        .px(px(16.0))
        .py(px(12.0))
        .when(!first, |this| {
            this.border_t_1()
                .border_color(widgets::with_alpha(p.line, 0x8C))
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title.into()),
                )
                .child(
                    div()
                        .mt(px(2.0))
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(rgb(p.muted))
                        .child(about.into()),
                ),
        )
}

pub fn card(p: &Palette) -> Div {
    widgets::panel_card(p, 16.0)
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(p.play_card))
}
