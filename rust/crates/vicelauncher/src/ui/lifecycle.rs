//! The launcher's own life: its window, the tray, closing, and what follows a finished run.

use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Window};
use serde_json::{Value, json};
use vl_platform::desktop::{Notifier, SUPPORTS_TRAY, TrayCommand};

use super::actions::{DialogAction, DialogState};
use super::app::LauncherApp;
use vl_core::controller::InputId;
use vl_core::count_text;

const REVIEW_AFTER_SECS: u64 = 60;

/// Seconds spent in the launcher so far, when the star is asked for next, and never again.
const LAUNCHER_SECS: &str = "launcherSeconds";
const STAR_NEXT: &str = "starNextAt";
pub(super) const STAR_NEVER: &str = "starNever";
const STAR_FIRST: i64 = 15 * 60;
const STAR_EVERY: i64 = 2 * 60 * 60;

/// First after 15 minutes, then at two hours, then every two hours.
fn star_after(asked_at: i64) -> i64 {
    if asked_at < STAR_EVERY {
        STAR_EVERY
    } else {
        asked_at + STAR_EVERY
    }
}

/// A review is asked for once for each port, from people who share.
fn asks_review(ran_secs: u64, runs: i64, review_asked: bool, sharing: bool) -> bool {
    ran_secs >= REVIEW_AFTER_SECS && runs > 2 && !review_asked && sharing
}

const HOME_HOLD: Duration = Duration::from_secs(5);

/// How long the HOME button has been down.
#[derive(Debug, Default)]
pub(super) struct HomeHold {
    since: Option<Instant>,
    done: bool,
}

impl HomeHold {
    /// True once for each long press, while the button is still held.
    fn held(&mut self, down: bool, now: Instant) -> bool {
        if !down {
            *self = Self::default();
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let due = !self.done && now.duration_since(since) >= HOME_HOLD;
        self.done |= due;
        due
    }
}

fn native_handle(window: &Window) -> Option<isize> {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        None
    }
}

impl LauncherApp {
    // ---- dialogs ---------------------------------------------------------------------------

    /// Shows a dialog now, or after the one on screen: a background task must never replace a
    /// question the player is answering.
    pub(super) fn queue_dialog(&mut self, dialog: DialogState) {
        if self.dialog.is_none() {
            self.dialog = Some(dialog);
            self.dialog_needs_focus = true;
            return;
        }
        let same = |other: &DialogState| other.title == dialog.title && other.body == dialog.body;
        if !self.dialog.as_ref().is_some_and(same) && !self.dialog_queue.iter().any(same) {
            self.dialog_queue.push_back(dialog);
        }
    }

    /// Brings up the next waiting dialog once nothing else covers the window.
    pub(super) fn show_waiting_dialog(&mut self) -> bool {
        if self.modal_open() {
            return false;
        }
        self.dialog = self.dialog_queue.pop_front();
        self.dialog_needs_focus |= self.dialog.is_some();
        self.dialog.is_some()
    }

    pub(super) fn modal_open(&self) -> bool {
        self.dialog.is_some()
            || self.update_screen.open
            || self.failure_view.is_some()
            || self.review_view.is_some()
            || self.mod_votes.is_some()
            || self.reviews_view.is_some()
            || self.share_view.is_some()
            || self.quick_find.is_some()
            || !self.whats_new.is_empty()
    }

    // ---- window ----------------------------------------------------------------------------

    /// Runs `work` on the launcher's own window, never on the console window.
    pub(super) fn with_main_window(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        if let Some(handle) = self.main_window {
            cx.defer(move |cx| {
                let _ = cx.update_window(handle, |_, window, cx| work(window, cx));
            });
        }
    }

    pub(super) fn show_main_window(&mut self, cx: &mut Context<Self>) {
        self.hidden_to_tray = false;
        self.with_main_window(cx, |window, _| {
            if let Some(handle) = native_handle(window) {
                vl_platform::desktop::set_window_visible(handle, true);
            }
            window.activate_window();
        });
    }

    /// The close button: hides to the tray when that is on, otherwise closes everything.
    /// Returns true when the window may go.
    pub(super) fn allow_main_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.remember_window(window);
        if SUPPORTS_TRAY
            && self.snapshot.settings.boolean("keepInTray", false)
            && let Some(handle) = native_handle(window)
        {
            self.ensure_tray();
            if let Some(tray) = &self.tray {
                vl_platform::desktop::set_window_visible(handle, false);
                self.hidden_to_tray = true;
                tray.notify(&super::language::say("ViceLauncher is still running"), &super::language::say("Updates keep checking in the background. Open it from this icon, or choose Exit."));
                return false;
            }
        }
        self.quit(cx);
        true
    }

    fn remember_window(&self, window: &Window) {
        if let gpui::WindowBounds::Windowed(bounds) = window.window_bounds() {
            let size = json!([
                f32::from(bounds.size.width).round(),
                f32::from(bounds.size.height).round()
            ]);
            if self.snapshot.settings.raw("rustWindowSize") != Some(&size) {
                let _ = vl_services::store::set_setting(
                    &self.snapshot.local_root,
                    "rustWindowSize",
                    size,
                );
            }
        }
    }

    /// Stops what is running, lets it write its state, then ends the program. An open console
    /// window would otherwise keep it alive with no way back.
    pub(super) fn quit(&mut self, cx: &mut Context<Self>) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        vl_services::debug_log::write("app", "closing");
        self.tray = None;
        self.close_console_window(cx);
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .spawn(async {
                    vl_services::install::shutdown(Duration::from_secs(10));
                    vl_services::board::flush(Duration::from_secs(3));
                })
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    // ---- tray and notifications ------------------------------------------------------------

    pub(super) fn ensure_tray(&mut self) {
        if self.tray.is_none() {
            let commands = self.tray_tx.clone();
            self.tray = Notifier::start(move |command| {
                let _ = commands.send(command);
            });
        }
    }

    pub(super) fn announce_new_ports(
        &mut self,
        title: String,
        text: String,
        port: Option<String>,
        notice: Option<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        if !self.snapshot.settings.boolean("notifyNewPorts", true) {
            return;
        }
        self.new_ports_toast(title, text, port, cx);
        if let Some((title, body)) = notice {
            self.ensure_tray();
            if let Some(tray) = &self.tray {
                tray.notify(&super::language::say(&title), &super::language::say(&body));
            }
        }
    }

    pub(super) fn pump_tray(&mut self, cx: &mut Context<Self>) {
        while let Ok(command) = self.tray_rx.try_recv() {
            match command {
                TrayCommand::Open => self.show_main_window(cx),
                TrayCommand::CheckUpdates => self.refresh_ports_live(true, cx),
                TrayCommand::UpdateAll => {
                    if let Some(reason) = self.install_all_blocked() {
                        self.set_status(reason, true, cx);
                    } else {
                        self.install_all_ports(true, cx);
                    }
                }
                TrayCommand::Exit => self.quit(cx),
            }
        }
    }

    // ---- after a run -----------------------------------------------------------------------

    pub(super) fn port_exited(
        &mut self,
        port: &str,
        ran_secs: u64,
        tried_mods: bool,
        cx: &mut Context<Self>,
    ) {
        self.running_cache.remove(&port.to_lowercase());
        self.reload_ports();
        self.reload_play();
        self.reload_sessions();
        self.reload_tools();
        self.reload_mod_reports();
        if std::mem::take(&mut self.auto_minimised) && !self.hidden_to_tray {
            self.with_main_window(cx, |window, _| window.activate_window());
        }

        // One question is enough; the review is asked for after a later run.
        if tried_mods && self.ask_about_mods(port, cx) {
            return;
        }
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let state = vl_services::store::load_state(&root, &settings, port);
        let runs = state.get("runs").and_then(Value::as_i64).unwrap_or(0);
        let review_asked = state.get("reviewAsked").and_then(Value::as_bool) == Some(true);
        let sharing = settings.raw("shareData").and_then(Value::as_bool) == Some(true);
        if asks_review(ran_secs, runs, review_asked, sharing) {
            let _ = vl_services::store::update_state(
                &root,
                &settings,
                port,
                &[("reviewAsked", json!(true))],
            );
            let name = self
                .ports
                .find(port)
                .map_or_else(|| port.to_owned(), |row| row.name.clone());
            self.queue_dialog(
                DialogState::confirm(
                    format!("Review {name}"),
                    format!(
                        "You have run {name} {runs} times.\n\nWant to say how it ran? A review is one per port per day, and it shows the machine it ran on."
                    ),
                    "Write a review",
                    false,
                    DialogAction::OpenReview {
                        port_id: port.to_owned(),
                    },
                )
                .with_cancel("Not now"),
            );
        }
        cx.notify();
    }

    /// Counts a minute with the launcher open, and asks for a star when that is due.
    pub(super) fn count_launcher_minute(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.is_some() || self.hidden_to_tray {
            return;
        }
        let settings = &self.snapshot.settings;
        if settings.boolean(STAR_NEVER, false) {
            return;
        }
        let spent = settings.integer(LAUNCHER_SECS, 0).max(0) + 60;
        // Not in the middle of a game, nor where nobody sees it: then it waits.
        let ask = spent >= settings.integer(STAR_NEXT, STAR_FIRST)
            && !self.game_active
            && self.controller_front
            && !self.modal_open();
        let root = self.snapshot.local_root.clone();
        if let Ok(settings) = vl_services::store::set_setting(&root, LAUNCHER_SECS, json!(spent)) {
            self.snapshot.settings = settings;
        }
        if ask {
            self.set_setting(STAR_NEXT, json!(star_after(spent)), cx);
            self.queue_dialog(
                DialogState::confirm(
                    "Enjoying ViceLauncher?",
                    "Please give it a star on GitHub. It is free, takes a few seconds and helps other people find it.",
                    "Star on GitHub",
                    false,
                    DialogAction::StarRepo,
                )
                .with_cancel("Not now")
                .with_never(STAR_NEVER),
            );
            cx.notify();
        }
    }

    /// Holding HOME, Xbox or PS swaps between the running port and the launcher.
    pub(super) fn watch_home_button(&mut self, game_active: bool, cx: &mut Context<Self>) {
        let down = self.controllers_view.devices.iter().any(|device| {
            device.id != vl_services::controllers::demo::DEMO_ID
                && device.state.is_down(InputId::Guide)
        });
        if !self.home_hold.held(down, Instant::now())
            || !game_active
            || !self.snapshot.settings.boolean("homeReturns", true)
            // Game Mode shows one window at a time and has a menu of its own for this.
            || vl_services::device::steam_mode()
        {
            return;
        }
        if self.controller_front {
            self.away_from_game = false;
            vl_platform::restore_game_window(self.game_pid);
            return;
        }
        let found = vl_platform::minimize_game_window(self.game_pid);
        vl_services::debug_log::write(
            "controllers",
            &format!("HOME held: to the launcher, game window found: {found}"),
        );
        self.away_from_game = true;
        self.show_main_window(cx);
        self.set_status(
            "The game is waiting. Hold HOME for 5 seconds to go back.",
            true,
            cx,
        );
    }

    // ---- installs --------------------------------------------------------------------------

    /// Why a queue of installs or updates cannot start now.
    pub(super) fn install_all_blocked(&self) -> Option<&'static str> {
        if self.running_port_id().is_some() || vl_services::install::session_open() {
            Some("Stop the port first, then update.")
        } else if self.is_install_busy() {
            Some("An install is already running; wait for it to finish.")
        } else {
            None
        }
    }

    pub(super) fn request_install_all(&mut self, cx: &mut Context<Self>) {
        if let Some(reason) = self.install_all_blocked() {
            self.set_status(reason, true, cx);
            return;
        }
        let missing = self.ports.rows.iter().filter(|row| !row.installed);
        let (can, cannot): (Vec<_>, Vec<_>) = missing.partition(|row| row.recipe.is_some());
        if can.is_empty() {
            self.set_status(
                "Every port that can be installed is already installed.",
                true,
                cx,
            );
            return;
        }
        let skipped = if cannot.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nSkipping {}: no repository or no install recipe.",
                count_text(cannot.len(), "port")
            )
        };
        let body = format!(
            "Install {} one after another?\n\nEach one downloads or builds in turn; use the activity panel to skip the current port or stop the queue.{skipped}",
            count_text(can.len(), "port")
        );
        self.queue_dialog(DialogState::confirm(
            "Install all ports?",
            body,
            "Start installing",
            false,
            DialogAction::InstallAll,
        ));
        cx.notify();
    }

    /// Checks the runtime packs off the UI thread; each check runs programs.
    pub(super) fn check_deps(&mut self, announce: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let (deps, protons) = cx
                .background_executor()
                .spawn(async {
                    let protons = if cfg!(target_os = "linux") {
                        vl_services::proton::discover()
                    } else {
                        Vec::new()
                    };
                    (vl_services::deps::check(), protons)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.deps = deps;
                app.protons = protons;
                if announce {
                    let ok = app.deps.iter().filter(|item| item.ok).count();
                    app.set_status(
                        format!("Dependencies checked: {ok}/{} ready", app.deps.len()),
                        true,
                        cx,
                    );
                }
                app.set_nv_heap_once(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Starting the launcher does not raise the NVIDIA prompt again; Settings still offers it.
    pub(super) fn nv_heap_asked(&mut self, asked: bool) {
        if let Ok(settings) = vl_services::store::set_setting(
            &self.snapshot.local_root,
            NV_HEAP_ASKED,
            serde_json::json!(asked),
        ) {
            self.snapshot.settings = settings;
        }
    }

    /// Fixes a missing NVIDIA setting without being asked. Someone who says no to the Windows
    /// prompt is not asked again; Settings still offers it.
    fn set_nv_heap_once(&mut self, cx: &mut Context<Self>) {
        let Some(heap) = self
            .deps
            .iter()
            .find(|item| item.id == vl_services::deps::NV_HEAP)
            .cloned()
        else {
            return;
        };
        let asked = self.snapshot.settings.boolean(NV_HEAP_ASKED, false);
        // Setup lists this among its own packs.
        if self.onboarding.is_some() || heap.ok != asked {
            return;
        }
        // Someone without administrator rights cannot say yes, so they are not interrupted.
        if !heap.ok && !vl_platform::is_administrator() {
            return;
        }
        // Set again when a driver update drops the setting, so a fixed PC forgets the question.
        self.nv_heap_asked(!asked);
        if !heap.ok {
            self.install_dep(&heap.id, &heap.name, cx);
        }
    }
}

/// Not `nvHeapAsked`, which stood for a fix that needed larp-more-better installed.
const NV_HEAP_ASKED: &str = "nvHeapOffered";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_needs_sharing_and_a_few_runs() {
        assert!(asks_review(90, 3, false, true));
        assert!(!asks_review(30, 9, false, true));
        assert!(!asks_review(90, 2, false, true));
        assert!(!asks_review(90, 3, true, true));
        assert!(!asks_review(90, 3, false, false));
    }

    #[test]
    fn the_star_comes_at_two_hours_and_then_every_two() {
        assert_eq!(star_after(STAR_FIRST), 7200);
        assert_eq!(star_after(7200), 14400);
        assert_eq!(star_after(20000), 27200);
    }

    #[test]
    fn home_counts_once_after_five_seconds() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let mut hold = HomeHold::default();
        assert!(!hold.held(true, at(0)));
        assert!(!hold.held(true, at(4)));
        assert!(hold.held(true, at(5)));
        assert!(!hold.held(true, at(20)));
        assert!(!hold.held(false, at(21)));
        assert!(!hold.held(true, at(22)));
        assert!(hold.held(true, at(27)));
    }

    #[test]
    fn counts_read_naturally() {
        assert_eq!(count_text(1, "port"), "1 port");
        assert_eq!(count_text(4, "port"), "4 ports");
    }
}
