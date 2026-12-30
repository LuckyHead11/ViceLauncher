//! Two ways to a good setup: a test that finds the best graphics preset for this PC, and a code
//! that carries a port's options and mods to a friend.
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, FontWeight, div, px, rgb};
use vl_core::count_text;
use vl_core::recipe::{FlagSpec, Recipe};
use vl_services::best_settings::{self, Outcome};
use vl_services::progress::RefreshKind;
use vl_services::quality;
use vl_services::setup_code::{self, Setup};

use super::actions::{DialogAction, DialogState};
use super::app::LauncherApp;
use super::dropdown;
use super::palette::Palette;
use super::palette_extra::extra;
use super::port_screen::{card, line, port_name};
use super::widgets;

fn task(port_id: &str) -> String {
    format!("best:{port_id}")
}

impl LauncherApp {
    /// The frame rate the player wants to keep.
    fn wanted_rate(&self) -> u32 {
        let saved = self
            .snapshot
            .settings
            .integer(best_settings::GOAL_SETTING, 60);
        best_settings::GOALS
            .into_iter()
            .find(|goal| i64::from(*goal) == saved)
            .unwrap_or(60)
    }

    fn find_best_settings(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if self.play_task_running() || self.is_installing_port(port_id) {
            self.show_info(
                "The port is busy",
                "Close the game, or wait for the install to finish, then start the test.",
            );
            cx.notify();
            return;
        }
        super::pad::set_game_active(true, &self.controllers_view);
        self.game_active = true;
        self.away_from_game = false;
        self.controllers.set_game_active(true);
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let rig = self.ports.rig.clone();
        let goal = self.wanted_rate();
        let id = port_id.to_owned();
        let label = format!("Testing the graphics of {}", port_name(self, port_id));
        self.start_task(
            &task(port_id),
            label,
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                best_settings::run(&root, &settings, &catalog, &id, &rig, goal, reporter)
            },
        );
    }

    fn stop_best_settings(&mut self, port_id: &str, cx: &mut Context<Self>) {
        best_settings::cancel();
        if vl_services::install::is_running(port_id) {
            self.stop_port(port_id, cx);
        }
        cx.notify();
    }

    fn copy_setup_code(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let made = setup_code::make(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            &self.snapshot.catalog,
            self.snapshot.assets.as_ref(),
            port_id,
        );
        match made {
            Ok(made) => {
                cx.write_to_clipboard(ClipboardItem::new_string(made.code));
                let mut text = format!(
                    "The code holds {} and {}. Send it to a friend, who picks \u{201c}Use a code\u{201d}.",
                    count_text(made.options, "option"),
                    count_text(made.mods, "mod")
                );
                if made.left_out > 0 {
                    text.push_str(&format!(
                        "\n\n{} only fit this PC and stay out of it: folders, launch arguments, the editions you own, or mods that are not in the list.",
                        count_text(made.left_out, "thing")
                    ));
                }
                self.show_info("Setup code copied", text);
            }
            Err(error) => self.show_info("No setup code", error),
        }
        cx.notify();
    }

    pub(super) fn ask_setup_code(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        // Most people have just copied it.
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| setup_code::read(text).is_ok())
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        self.open_dialog(
            DialogState::prompt(
                "Use a setup code",
                "Paste the code a friend sent you. You see what it changes before anything happens.",
                &["Setup code"],
                &[&copied],
                "Look at it",
                DialogAction::ReadSetupCode,
            ),
            window,
            cx,
        );
    }

    /// Shows what a code would change.
    pub(super) fn show_setup_code(&mut self, code: &str, cx: &mut Context<Self>) {
        let setup = setup_code::read(code);
        let plan = setup.and_then(|setup| {
            let plan = setup_code::plan(
                &self.snapshot.local_root,
                &self.snapshot.settings,
                &self.snapshot.catalog,
                self.snapshot.assets.as_ref(),
                &setup,
            )?;
            Ok((setup, plan))
        });
        let (setup, plan) = match plan {
            Ok(both) => both,
            Err(error) => {
                self.queue_dialog(DialogState::info("Use a setup code", error));
                cx.notify();
                return;
            }
        };
        let name = port_name(self, &plan.port);
        if !plan.installed {
            self.queue_dialog(DialogState::info(
                format!("A setup for {name}"),
                format!("Install {name} first, then use the code again."),
            ));
            cx.notify();
            return;
        }
        if plan.changes.is_empty() && plan.mods.is_empty() {
            self.queue_dialog(DialogState::info(
                format!("A setup for {name}"),
                "You have the same options and mods already.",
            ));
            cx.notify();
            return;
        }
        const SHOWN: usize = 12;
        let mut parts = Vec::new();
        if !plan.build.is_empty() {
            parts.push(format!(
                "Made with version {}.",
                vl_services::updater::short(&plan.build)
            ));
        }
        if !plan.changes.is_empty() {
            let mut text = "These options change:".to_owned();
            for (label, value) in plan.changes.iter().take(SHOWN) {
                text.push_str(&format!("\n{label}: {value}"));
            }
            if plan.changes.len() > SHOWN {
                text.push_str(&format!("\nand {} more", plan.changes.len() - SHOWN));
            }
            parts.push(text);
        }
        if !plan.mods.is_empty() {
            let names: Vec<&str> = plan.mods.iter().map(|(_, name, _)| name.as_str()).collect();
            parts.push(format!("These mods are added:\n{}", names.join("\n")));
        }
        if plan.unknown > 0 {
            parts.push(format!(
                "{} in the code are left out, because your launcher does not know them.",
                count_text(plan.unknown, "thing")
            ));
        }
        parts.push(
            "Your options from before stay as a preset, and your other mods stay as they are."
                .to_owned(),
        );
        self.queue_dialog(DialogState::confirm(
            format!("A setup for {name}"),
            parts.join("\n\n"),
            "Use this setup",
            false,
            DialogAction::ApplySetup { setup },
        ));
        cx.notify();
    }

    pub(super) fn apply_setup_code(&mut self, setup: Setup, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let assets = self.snapshot.assets.clone();
        self.start_task(
            "setup-code",
            "Using a setup code",
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                let plan = setup_code::plan(&root, &settings, &catalog, assets.as_ref(), &setup)?;
                setup_code::apply(&root, &settings, assets.as_ref(), &plan, reporter)
            },
        );
    }
}

/// The test for the best preset, with its last result.
pub(super) fn best_card(
    app: &LauncherApp,
    port_id: &str,
    recipe: &Recipe,
    flags: &[FlagSpec],
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    const TITLE: &str = "Find my best settings";
    let (root, settings) = (&app.snapshot.local_root, &app.snapshot.settings);
    let id = port_id.to_owned();
    if let Some(running) = app.tasks.get(&task(port_id)) {
        let detail = if running.detail.trim().is_empty() {
            "Getting ready".to_owned()
        } else {
            running.detail.clone()
        };
        return card(p)
            .child(
                line(TITLE, detail, true, p).child(
                    widgets::secondary_button_sized("best-stop", "Stop", p, 13.0, 12.0, 4.0)
                        .flex_none()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.stop_best_settings(&id, cx);
                        }))
                        .pad_focus(),
                ),
            )
            .child(
                div().px(px(16.0)).pb(px(12.0)).child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .overflow_hidden()
                        .bg(rgb(p.panel2))
                        .child(widgets::indeterminate_progress_bar(
                            "best-settings".into(),
                            extra(p.id).progress,
                            p,
                        )),
                ),
            );
    }
    let state = vl_services::store::load_state(root, settings, port_id);
    let installed = app.ports.find(port_id).is_some_and(|row| row.installed);
    let reason = if installed {
        best_settings::unavailable(root, settings, port_id, recipe, flags, &app.ports.rig)
    } else {
        Some("Install this port first.")
    };
    if let Some(reason) = reason {
        return card(p).child(line(TITLE, reason, true, p));
    }
    let goal = app.wanted_rate();
    let mut out = card(p).child(
        line(
            TITLE,
            "Pick the frame rate you want. The game opens up to three times, flies through the city by itself and closes again, about 3 minutes each time. The first one takes longer when the port still has to make its shaders. Then the best preset that holds your frame rate is set. Your saves and mods are not used.",
            true,
            p,
        )
        .child(dropdown::choice(
            app,
            "best-goal",
            96.0,
            format!("{goal} fps"),
            "Frame rate to reach",
            best_settings::GOALS
                .iter()
                .map(|rate| (format!("{rate} fps"), *rate == goal))
                .collect(),
            p,
            cx,
            |this, index, cx| {
                this.set_setting(
                    best_settings::GOAL_SETTING,
                    best_settings::GOALS[index].into(),
                    cx,
                );
            },
        ))
        .child(
            widgets::secondary_button_sized("best-start", "Start the test", p, 13.0, 12.0, 4.0)
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| this.find_best_settings(&id, cx)))
                .pad_focus(),
        ),
    );
    if let Some(last) = best_settings::last(&state) {
        out = results(app, out, port_id, &last, p, cx);
    }
    // The benchmark's authors ask for this line.
    out.child(
        div().px(px(16.0)).pb(px(12.0)).child(
            widgets::meta_text("Powered by VIrage (GPL-3.0-or-later)", p)
                .id("best-virage")
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(p.text)))
                .on_click(|_, _, _| {
                    let _ = vl_platform::open_url(best_settings::PROJECT);
                })
                .pad_focus(),
        ),
    )
}

fn results(
    app: &LauncherApp,
    mut out: Div,
    port_id: &str,
    last: &Outcome,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mut tried = last.tried.clone();
    tried.sort_by_key(|(level, _)| *level);
    for (level, got) in tried {
        let picked = level == last.picked;
        let about = match got {
            Some(got) => format!("{:.0} fps, slowest moments {:.0} fps", got.fps, got.low),
            None => "The game did not get through the test with this one.".to_owned(),
        };
        out = out.child(
            line(quality::LEVELS[level], about, false, p).when(picked, |row| {
                row.child(
                    div()
                        .flex_none()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.success))
                        .child(format!("Best for {} fps", last.goal)),
                )
            }),
        );
    }
    let prefs =
        vl_services::store::load_prefs(&app.snapshot.local_root, &app.snapshot.settings, port_id);
    let undo = prefs
        .presets
        .iter()
        .any(|preset| preset["name"].as_str() == Some(best_settings::BACKUP))
        && prefs.active_preset != best_settings::BACKUP;
    let id = port_id.to_owned();
    out.when(undo, |out| {
        out.child(
            line(
                "Options from before the test",
                "They are kept as a preset.",
                false,
                p,
            )
            .child(
                widgets::ghost_button_sized("best-undo", "Bring them back", p, 13.0, 12.0, 4.0)
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_launch_preset(&id, best_settings::BACKUP, cx);
                    }))
                    .pad_focus(),
            ),
        )
    })
}

pub(super) fn code_card(port_id: &str, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let id = port_id.to_owned();
    card(p)
        .child(
            line(
                "Share this setup",
                "A short code with your options and mods for this port, to send to a friend. No names, folders or files are in it.",
                true,
                p,
            )
            .child(
                widgets::secondary_button_sized("setup-copy", "Copy the code", p, 13.0, 12.0, 4.0)
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_setup_code(&id, cx)))
                    .pad_focus(),
            ),
        )
        .child(
            line(
                "Got a code?",
                "It sets the options and adds the mods of a friend. You see all changes first.",
                false,
                p,
            )
            .child(
                widgets::secondary_button_sized("setup-use", "Use a code", p, 13.0, 12.0, 4.0)
                    .flex_none()
                    .on_click(cx.listener(|this, _, window, cx| this.ask_setup_code(window, cx)))
                    .pad_focus(),
            ),
        )
}
