//! The question after a run with mods: did they work? The answers go to the Vice Board.

use crate::ui::language::{ParentElement, as_is};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, px, rgb};
use serde_json::json;
use vl_services::mod_votes::{self, Question};
use vl_services::progress::RefreshKind;

use super::actions::modal_backdrop_sized;
use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::widgets;

pub(super) const TASK: &str = "mod-answers:";

#[derive(Debug, Clone)]
pub struct ModVotesView {
    port_id: String,
    port_name: String,
    /// Each mod with the answer picked for it.
    rows: Vec<(Question, Option<bool>)>,
    pub(super) sending: bool,
    pub(super) error: Option<String>,
}

impl LauncherApp {
    /// Asks about the mods of a port that just ran; false when there is nothing to ask.
    pub(super) fn ask_about_mods(&mut self, port_id: &str, cx: &mut Context<Self>) -> bool {
        let questions = mod_votes::due(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
            vl_services::store::now_unix(),
        );
        if questions.is_empty() {
            return false;
        }
        self.mod_votes = Some(ModVotesView {
            port_id: port_id.to_owned(),
            port_name: super::port_screen::port_name(self, port_id),
            rows: questions
                .into_iter()
                .map(|question| (question, None))
                .collect(),
            sending: false,
            error: None,
        });
        self.dialog_needs_focus = true;
        super::pad::reset_focus();
        cx.notify();
        true
    }

    pub(super) fn close_mod_votes(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.mod_votes.take_if(|view| !view.sending) else {
            return;
        };
        let questions: Vec<Question> = view.rows.into_iter().map(|row| row.0).collect();
        mod_votes::remember(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            &view.port_id,
            &questions,
            false,
            vl_services::store::now_unix(),
        );
        super::pad::reset_focus();
        cx.notify();
    }

    fn pick_mod_vote(&mut self, index: usize, works: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.mod_votes.as_mut().filter(|view| !view.sending)
            && let Some((_, answer)) = view.rows.get_mut(index)
        {
            // A second press takes the answer back.
            *answer = (*answer != Some(works)).then_some(works);
            view.error = None;
            cx.notify();
        }
    }

    pub(super) fn send_mod_votes(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.mod_votes.as_mut().filter(|view| !view.sending) else {
            return;
        };
        let mut answers = Vec::new();
        let mut left = Vec::new();
        for (question, answer) in &view.rows {
            match answer {
                Some(works) => answers.push((question.clone(), *works)),
                None => left.push(question.clone()),
            }
        }
        if answers.is_empty() {
            view.error = Some("Pick an answer for at least one mod first.".to_owned());
            cx.notify();
            return;
        }
        view.sending = true;
        view.error = None;
        let port_id = view.port_id.clone();
        let label = format!("Sending your answer about {}", view.port_name);
        let board_port = self.board_id(&port_id);
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        self.start_task(
            &format!("{TASK}{port_id}"),
            label,
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                reporter.progress(None, "Sending the answer");
                let sent =
                    mod_votes::send(&local_root, &settings, &port_id, &board_port, &answers)?;
                let now = vl_services::store::now_unix();
                let answered: Vec<Question> = answers.into_iter().map(|answer| answer.0).collect();
                mod_votes::remember(&local_root, &settings, &port_id, &answered, true, now);
                mod_votes::remember(&local_root, &settings, &port_id, &left, false, now);
                Ok(sent)
            },
        );
        cx.notify();
    }
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = &app.mod_votes else {
        return div().into_any_element();
    };
    let mut list = widgets::panel_card(p, 16.0)
        .w_full()
        .px(px(16.0))
        .flex()
        .flex_col();
    for (index, (question, answer)) in view.rows.iter().enumerate() {
        let choice = |works: bool, label: &'static str, cx: &mut Context<LauncherApp>| {
            super::review::choice_button(
                SharedString::from(format!("mod-vote-{index}-{works}")),
                label,
                *answer == Some(works),
                64.0,
                p,
            )
            .aria_label(format!(
                "{}: {}",
                question.name,
                super::language::say(label)
            ))
            .on_click(cx.listener(move |this, _, _, cx| this.pick_mod_vote(index, works, cx)))
            .pad_focus()
        };
        list = list.child(
            div()
                .py(px(12.0))
                .when(index > 0, |row| row.border_t_1().border_color(rgb(p.line)))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(as_is(question.name.clone())),
                        )
                        .when(!question.version.is_empty(), |text| {
                            text.child(
                                div()
                                    .truncate()
                                    .text_size(px(11.0))
                                    .text_color(rgb(p.muted))
                                    .child(as_is(question.version.clone())),
                            )
                        }),
                )
                .child(choice(true, "It works", cx))
                .child(choice(false, "It does not work", cx)),
        );
    }
    let card = div()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(if view.rows.len() == 1 {
                    "Did the mod work?"
                } else {
                    "Did the mods work?"
                }),
        )
        .child(
            widgets::meta_text(
                format!(
                    "You just played {} with them on. Your answer is anonymous and shows other players which mods work there.",
                    view.port_name
                ),
                p,
            )
            .mt(px(4.0))
            .mb(px(16.0)),
        )
        .child(list)
        .children(view.error.clone().map(|error| {
            div()
                .mt(px(8.0))
                .text_size(px(13.0))
                .text_color(rgb(p.warn))
                .child(error)
        }))
        .child(
            div()
                .mt(px(16.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .when(view.sending, |row| row.opacity(0.6))
                .child(
                    widgets::ghost_button_sized(
                        "mod-votes-never",
                        "Do not ask again",
                        p,
                        13.0,
                        12.0,
                        6.0,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_setting(mod_votes::SETTING, json!(false), cx);
                        this.close_mod_votes(cx);
                    }))
                    .pad_focus(),
                )
                .child(div().flex_1())
                .child(
                    widgets::action_button("mod-votes-later", None, "Not now", false, p)
                        .on_click(cx.listener(|this, _, _, cx| this.close_mod_votes(cx)))
                        .pad_focus(),
                )
                .child(
                    widgets::action_button(
                        "mod-votes-send",
                        None,
                        if view.sending { "Sending…" } else { "Send" },
                        true,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.send_mod_votes(cx)))
                    .pad_focus(),
                ),
        );
    modal_backdrop_sized(p, card, 560.0).into_any_element()
}
