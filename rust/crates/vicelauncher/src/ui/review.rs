//! The public review form, ported from the WPF ReviewWindow: verdict, progress stage,
//! optional fps/resolution, fixed issue checkboxes and the machine note.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, KeyDownEvent, Role, SharedString, div, px, rgb, rgba};

use vl_services::progress::RefreshKind;

use super::app::LauncherApp;
use super::palette::Palette;

pub const VERDICTS: [(i64, &str); 5] = [
    (1, "Broken"),
    (2, "Poor"),
    (3, "Playable"),
    (4, "Good"),
    (5, "Great"),
];

pub const STAGES: [(&str, &str); 4] = [
    ("menu", "Menu only"),
    ("prologue", "Prologue"),
    ("ingame", "In-game"),
    ("mission", "Missions"),
];

pub const ISSUES: [(&str, &str); 10] = [
    ("crash", "Crashes"),
    ("fps", "Very low fps"),
    ("stutter", "Stutter"),
    ("black", "Black screen"),
    ("missing", "Missing faces"),
    ("stretched", "Stretched shapes"),
    ("lighting", "Lighting"),
    ("audio", "Audio"),
    ("controller", "Controller"),
    ("loading", "Stuck loading"),
];

#[derive(Debug, Clone, Default)]
pub struct ReviewView {
    pub port_id: String,
    pub port_name: String,
    pub build: String,
    pub verdict: i64,
    pub stage: Option<&'static str>,
    pub fps: String,
    pub resolution: String,
    pub issues: Vec<&'static str>,
    pub error: Option<String>,
    pub sending: bool,
    pub active_field: Option<usize>,
}

impl LauncherApp {
    pub fn open_review_view(
        &mut self,
        port_id: &str,
        port_name: &str,
        build: &str,
        cx: &mut Context<Self>,
    ) {
        self.review_view = Some(ReviewView {
            port_id: port_id.to_owned(),
            port_name: port_name.to_owned(),
            build: build.to_owned(),
            ..Default::default()
        });
        self.failure_view = None;
        self.dialog = None;
        self.dialog_needs_focus = true;
        cx.notify();
    }

    pub fn close_review_view(&mut self, cx: &mut Context<Self>) {
        if self.review_view.as_ref().is_some_and(|view| view.sending) {
            return;
        }
        self.review_view = None;
        cx.notify();
    }

    pub fn review_set_verdict(&mut self, score: i64, cx: &mut Context<Self>) {
        if let Some(view) = self.review_view.as_mut() {
            view.verdict = score;
            view.error = None;
        }
        cx.notify();
    }

    pub fn review_set_stage(&mut self, stage: &'static str, cx: &mut Context<Self>) {
        if let Some(view) = self.review_view.as_mut() {
            view.stage = Some(stage);
            view.error = None;
        }
        cx.notify();
    }

    pub fn review_toggle_issue(&mut self, issue: &'static str, cx: &mut Context<Self>) {
        if let Some(view) = self.review_view.as_mut() {
            if let Some(index) = view.issues.iter().position(|known| *known == issue) {
                view.issues.remove(index);
            } else {
                view.issues.push(issue);
            }
            view.error = None;
        }
        cx.notify();
    }

    pub fn review_focus_field(&mut self, field: usize, cx: &mut Context<Self>) {
        if let Some(view) = self.review_view.as_mut() {
            view.active_field = Some(field);
        }
        cx.notify();
    }

    pub fn review_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let Some(view) = self.review_view.as_mut() else {
            return;
        };
        match key {
            "escape" => {
                if !view.sending {
                    self.review_view = None;
                    cx.notify();
                }
            }
            "tab" => {
                view.active_field = Some(match view.active_field {
                    Some(0) => 1,
                    _ => 0,
                });
                cx.notify();
            }
            "backspace" => {
                if let Some(field) = view.active_field {
                    let text = if field == 0 {
                        &mut view.fps
                    } else {
                        &mut view.resolution
                    };
                    text.pop();
                    cx.notify();
                }
            }
            "v" if ctrl => {
                if let Some(field) = view.active_field
                    && let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                {
                    let target = if field == 0 {
                        &mut view.fps
                    } else {
                        &mut view.resolution
                    };
                    for c in text.chars() {
                        if field == 0 {
                            if c.is_ascii_digit() && target.chars().count() < 4 {
                                target.push(c);
                            }
                        } else if !c.is_control() && target.chars().count() < 20 {
                            target.push(c);
                        }
                    }
                    cx.notify();
                }
            }
            _ => {
                let typed = event
                    .keystroke
                    .key_char
                    .as_deref()
                    .or_else(|| (key.chars().count() == 1).then_some(key));
                if let Some(text) = typed
                    && !ctrl
                    && !event.keystroke.modifiers.alt
                    && let Some(field) = view.active_field
                {
                    let target = if field == 0 {
                        &mut view.fps
                    } else {
                        &mut view.resolution
                    };
                    match text.chars().next() {
                        Some(c) if field == 0 => {
                            if c.is_ascii_digit() && target.chars().count() < 4 {
                                target.push(c);
                            }
                        }
                        Some(c) if !c.is_control() && target.chars().count() < 20 => target.push(c),
                        _ => {}
                    }
                    cx.notify();
                }
            }
        }
    }

    pub fn review_send(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.review_view.clone() else {
            return;
        };
        if view.sending {
            return;
        }
        let fail = |this: &mut Self, message: &str, cx: &mut Context<Self>| {
            if let Some(view) = this.review_view.as_mut() {
                view.error = Some(message.to_owned());
            }
            cx.notify();
        };
        if view.verdict == 0 {
            fail(self, "Pick how it ran first.", cx);
            return;
        }
        let fps = if view.fps.trim().is_empty() {
            None
        } else {
            match view.fps.trim().parse::<i64>() {
                Ok(value) if (1..=2000).contains(&value) => Some(value),
                _ => {
                    fail(
                        self,
                        "Frames per second should be a number between 1 and 2000, or left empty.",
                        cx,
                    );
                    return;
                }
            }
        };
        let share_on = self
            .snapshot
            .settings
            .raw("shareData")
            .and_then(|value| value.as_bool())
            == Some(true);
        if !share_on {
            fail(
                self,
                "Turn on sharing in Settings → General before sending a review to the Vice Board.",
                cx,
            );
            return;
        }
        if let Some(view) = self.review_view.as_mut() {
            view.sending = true;
            view.error = None;
            view.active_field = None;
        }
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let request = vl_services::board::ReviewRequest {
            port: view.port_id.clone(),
            verdict: view.verdict,
            reached: view.stage.map(str::to_owned),
            fps,
            resolution: (!view.resolution.trim().is_empty())
                .then(|| view.resolution.trim().to_owned()),
            issues: view
                .issues
                .iter()
                .map(|issue| (*issue).to_owned())
                .collect(),
            build: (!view.build.trim().is_empty()).then(|| view.build.trim().to_owned()),
        };
        let port_id = view.port_id.clone();
        let task = format!("review:{port_id}");
        self.start_task(
            &task,
            format!("Sending review for {port_id}"),
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                reporter.progress(None, "Sending the review");
                vl_services::board::submit_review(&local_root, &settings, &request)
            },
        );
        cx.notify();
    }
}

fn choice_button(
    id: SharedString,
    label: &'static str,
    selected: bool,
    min_width: f32,
    p: &Palette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(min_width))
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(4.0))
        .rounded(px(7.0))
        .bg(rgb(if selected { p.accent } else { p.panel }))
        .border_1()
        .border_color(rgb(if selected { p.accent } else { p.line }))
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if selected { p.accent_text } else { p.text }))
        .hover(|style| style.opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(label)
}

fn input_box(
    id: SharedString,
    value: &str,
    active: bool,
    p: &Palette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Button)
        .cursor_text()
        .w_full()
        .h(px(32.0))
        .px(px(9.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(if active { p.accent } else { p.line }))
        .text_size(px(12.5))
        .text_color(rgb(if value.is_empty() { p.muted } else { p.text }))
        .child(if active && value.is_empty() {
            "|".to_owned()
        } else if active {
            format!("{value}|")
        } else if value.is_empty() {
            "Optional".to_owned()
        } else {
            value.to_owned()
        })
}

fn review_button(
    id: SharedString,
    label: impl Into<SharedString>,
    primary: bool,
    p: &Palette,
) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    let style = if primary {
        div().bg(rgb(p.accent)).text_color(rgb(p.accent_text))
    } else {
        div()
            .bg(rgb(p.panel2))
            .border_1()
            .border_color(rgb(p.line))
            .text_color(rgb(p.text))
    };
    style
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(34.0))
        .px(px(15.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(label)
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.review_view.clone() else {
        return div().into_any_element();
    };
    let machine = vl_services::board::review_machine_line(&app.snapshot.settings);
    let public_line = format!(
        "This review is public, and shows the machine it ran on: {machine}. It carries no name and no address, and you can write another for this port tomorrow."
    );
    let mut card = div()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child("How did it run?"),
        )
        .child(
            div()
                .mt(px(6.0))
                .text_size(px(11.5))
                .text_color(rgb(p.muted))
                .child(format!("{} · {}", view.port_name, view.port_id)),
        )
        .child(
            div()
                .mt(px(16.0))
                .mb(px(7.0))
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child("How it ran"),
        );

    let mut verdict_row = div().flex().items_center().gap(px(6.0));
    for (score, label) in VERDICTS {
        let selected = view.verdict == score;
        let disabled = view.sending;
        verdict_row = verdict_row.child(
            choice_button(
                SharedString::from(format!("review-verdict-{score}")),
                label,
                selected,
                92.0,
                p,
            )
            .when(disabled, |this| this.opacity(0.55))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.review_view.as_ref().is_some_and(|view| view.sending) {
                    this.review_set_verdict(score, cx);
                }
            })),
        );
    }
    card = card.child(verdict_row);

    card = card.child(
        div()
            .mt(px(16.0))
            .mb(px(7.0))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child("How far it got"),
    );
    let mut stage_row = div().flex().items_center().gap(px(6.0));
    for (id, label) in STAGES {
        let selected = view.stage == Some(id);
        let disabled = view.sending;
        stage_row = stage_row.child(
            choice_button(
                SharedString::from(format!("review-stage-{id}")),
                label,
                selected,
                100.0,
                p,
            )
            .when(disabled, |this| this.opacity(0.55))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.review_view.as_ref().is_some_and(|view| view.sending) {
                    this.review_set_stage(id, cx);
                }
            })),
        );
    }
    card = card.child(stage_row);

    let fields = div()
        .mt(px(16.0))
        .flex()
        .items_start()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .mb(px(5.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child("Frames per second (optional)"),
                )
                .child(
                    input_box(
                        SharedString::from("review-fps"),
                        &view.fps,
                        view.active_field == Some(0),
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.review_focus_field(0, cx);
                    })),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .mb(px(5.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child("Resolution (optional)"),
                )
                .child(
                    input_box(
                        SharedString::from("review-resolution"),
                        &view.resolution,
                        view.active_field == Some(1),
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.review_focus_field(1, cx);
                    })),
                ),
        );
    card = card.child(fields);

    card = card.child(
        div()
            .mt(px(16.0))
            .mb(px(6.0))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child("What went wrong (optional)"),
    );
    let mut issues = div().flex().flex_wrap().gap_x(px(14.0)).gap_y(px(6.0));
    for (id, label) in ISSUES {
        let on = view.issues.contains(&id);
        let disabled = view.sending;
        issues = issues.child(
            div()
                .id(SharedString::from(format!("review-issue-{id}")))
                .role(Role::Button)
                .aria_label(label)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .when(disabled, |this| this.opacity(0.55))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.review_view.as_ref().is_some_and(|view| view.sending) {
                        this.review_toggle_issue(id, cx);
                    }
                }))
                .child(
                    div()
                        .flex_none()
                        .size(px(14.0))
                        .rounded(px(3.0))
                        .bg(rgb(if on { p.accent } else { p.panel }))
                        .border_1()
                        .border_color(rgb(if on { p.accent } else { p.line }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .text_color(rgb(p.accent_text))
                        .when(on, |this| this.child("✓")),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(p.text))
                        .child(label),
                ),
        );
    }
    card = card.child(issues);

    card = card.child(
        div()
            .mt(px(16.0))
            .rounded(px(8.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.line))
            .px(px(12.0))
            .py(px(10.0))
            .text_size(px(11.0))
            .line_height(px(17.0))
            .text_color(rgb(p.muted))
            .child(public_line),
    );

    if let Some(error) = &view.error {
        card = card.child(
            div()
                .mt(px(10.0))
                .text_size(px(12.0))
                .text_color(rgb(p.warn))
                .child(error.clone()),
        );
    }

    let mut buttons = div()
        .mt(px(16.0))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0));
    buttons = buttons.child(
        review_button(SharedString::from("review-cancel"), "Cancel", false, p)
            .when(view.sending, |this| this.opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_review_view(cx);
            })),
    );
    buttons = buttons.child(
        review_button(
            SharedString::from("review-send"),
            if view.sending {
                "Sending…"
            } else {
                "Send review"
            },
            true,
            p,
        )
        .min_w(px(150.0))
        .when(view.sending, |this| this.opacity(0.6))
        .on_click(cx.listener(|this, _, _, cx| {
            this.review_send(cx);
        })),
    );
    card = card.child(buttons);

    div()
        .id("review-backdrop")
        .occlude()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000080))
        .child(
            div()
                .w(px(620.0))
                .max_w(gpui::relative(0.94))
                .max_h(gpui::relative(0.94))
                .id("review-scroll")
                .overflow_y_scroll()
                .rounded(px(14.0))
                .bg(rgb(p.window))
                .border_1()
                .border_color(rgb(p.line))
                .p(px(24.0))
                .child(card),
        )
        .into_any_element()
}
