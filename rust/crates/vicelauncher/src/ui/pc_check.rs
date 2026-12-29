//! The look at this PC: a page of setup, and a page of its own from Settings, Runtime.

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, px, rgb, svg};
use vl_services::mac::ON_MAC;
use vl_services::pc_check::{self, Check, Level};

use super::app::LauncherApp;
use super::onboarding::{self, OnboardingState, OnboardingStep};
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::widgets::{self, Tone};

impl LauncherApp {
    /// The page by itself, for someone who comes back to it later.
    pub(super) fn open_pc_check(&mut self, cx: &mut Context<Self>) {
        let mut state =
            OnboardingState::new(&self.snapshot.local_root, &self.snapshot.settings, &[], &[]);
        state.only(OnboardingStep::Check);
        self.onboarding = Some(state);
        super::pad::reset_focus();
        self.start_pc_check(cx);
        cx.notify();
    }

    /// Looks at this PC, when that page is open.
    pub(super) fn start_pc_check(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self
            .onboarding
            .as_mut()
            .filter(|state| state.step == OnboardingStep::Check)
        else {
            return;
        };
        state.checks = None;
        state.check_seq += 1;
        let seq = state.check_seq;
        let (game, ports) = (state.game_folder.clone(), state.ports_folder.clone());
        let settings = self.snapshot.settings.clone();
        let mac_ports: Vec<_> = self
            .ports
            .rows
            .iter()
            .filter(|row| row.mac_only())
            .filter_map(|row| row.recipe.clone())
            .collect();
        cx.spawn(async move |this, cx| {
            let checks = cx
                .background_executor()
                .spawn(async move { pc_check::run(&settings, &game, &ports, &mac_ports) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(state) = app
                    .onboarding
                    .as_mut()
                    .filter(|state| state.check_seq == seq)
                {
                    state.checks = Some(checks);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn pc_check_seen(&mut self) {
        if let Ok(settings) =
            vl_services::store::set_setting(&self.snapshot.local_root, pc_check::SEEN, true.into())
        {
            self.snapshot.settings = settings;
        }
    }
}

pub(super) fn step(
    app: &LauncherApp,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let Some(checks) = &state.checks else {
        return onboarding::card(p)
            .items_center()
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(if ON_MAC {
                        "Looking at your Mac"
                    } else {
                        "Looking at your PC"
                    }),
            )
            .child(
                div()
                    .w(px(240.0))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(rgb(p.panel2))
                    .child(widgets::indeterminate_progress_bar(
                        SharedString::from("pc-check"),
                        super::palette_extra::extra(p.id).progress,
                        p,
                    )),
            )
            .into_any_element();
    };
    let count = |level: Level| checks.iter().filter(|check| check.level == level).count();
    let (problems, notes) = (count(Level::Problem), count(Level::Note));
    let (icon, tone, text) = match (problems, notes) {
        (0, 0) => (
            "icons/check.svg",
            Tone::Success,
            if ON_MAC {
                "Your Mac is ready for every Mac port.".to_owned()
            } else {
                "Your PC is ready for every port.".to_owned()
            },
        ),
        (0, notes) => (
            "icons/check.svg",
            Tone::Success,
            format!(
                "Ready to play. {} could be better.",
                vl_core::count_text(notes, "thing")
            ),
        ),
        (problems, _) => (
            "icons/alert.svg",
            Tone::Warning,
            format!(
                "{} can stop ports from running. You can go on and fix it later.",
                vl_core::count_text(problems, "thing")
            ),
        ),
    };
    let mut list = onboarding::card(p).gap(px(0.0)).py(px(8.0));
    for (index, check) in checks.iter().enumerate() {
        list = list.child(row(app, index, check, p, cx));
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(onboarding::status_line(icon, tone, text, p)),
                )
                .child(
                    widgets::secondary_icon_button(
                        "pc-check-again",
                        "icons/refresh.svg",
                        "Check again",
                        p,
                    )
                    .flex_none()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.start_pc_check(cx);
                        cx.notify();
                    }))
                    .pad_focus(),
                ),
        )
        .child(list)
        .into_any_element()
}

fn row(
    app: &LauncherApp,
    index: usize,
    check: &Check,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    // The words differ too, so the colour is never all there is.
    let (icon, word, tone) = match check.level {
        Level::Good => ("icons/check.svg", "Good", Tone::Success),
        Level::Note => ("icons/lightbulb.svg", "Could be better", Tone::Warning),
        Level::Problem => ("icons/alert.svg", "Needs a fix", Tone::Danger),
    };
    let color = rgb(widgets::tone_color(tone, p));
    let mut row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0))
        .py(px(12.0))
        .when(index > 0, |row| row.border_t_1().border_color(rgb(p.line)))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(16.0))
                .text_color(color),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .text_size(px(13.0))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(check.name.clone()),
                        )
                        .child(
                            div()
                                .min_w(px(0.0))
                                .text_color(rgb(p.muted))
                                .child(check.found.clone()),
                        ),
                )
                .when(!check.advice.is_empty(), |text| {
                    text.child(widgets::meta_text(check.advice.clone(), p))
                }),
        );
    if let Some(id) = check.install.clone() {
        let name = check.name.clone();
        let busy = app.tasks.contains_key(&format!("dep:{id}"));
        row = row.child(if busy {
            widgets::meta_text("Installing\u{2026}", p)
                .flex_none()
                .into_any_element()
        } else {
            widgets::secondary_button_sized(
                format!("pc-check-install-{id}"),
                if id == vl_services::deps::NV_HEAP {
                    "Fix"
                } else {
                    "Install"
                },
                p,
                12.5,
                12.0,
                6.0,
            )
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.install_dep(&id, &name, cx);
                cx.notify();
            }))
            .pad_focus()
            .into_any_element()
        });
    } else {
        row = row.child(
            div()
                .flex_none()
                .text_size(px(11.0))
                .text_color(color)
                .child(word),
        );
    }
    row.into_any_element()
}
