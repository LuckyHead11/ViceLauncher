//! The offer of a new ViceLauncher version: what changed, how big a step it is, the download, and
//! the restart into it. A major update fills the screen; a bug fix gets a small window.

use std::path::PathBuf;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, px, rgb, rgba, svg};
use serde_json::json;
use vl_services::updater::{self, AppUpdateInfo};

use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::palette_extra::extra;
use super::widgets;

const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(super) const LEGACY_TASK: &str = "legacy-app";

#[derive(Debug, Default)]
pub struct UpdateScreen {
    pub open: bool,
    /// The finished download, waiting for the restart.
    pub ready: Option<PathBuf>,
    pub error: Option<String>,
}

impl LauncherApp {
    /// Shows the update that a check found.
    pub fn offer_app_update(&mut self) {
        if self.app_update.is_some() {
            self.update_screen.open = true;
            super::pad::reset_focus();
        }
    }

    /// What a finished check does with a newer version.
    pub(super) fn app_update_found(
        &mut self,
        info: AppUpdateInfo,
        asked: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .app_update
            .as_ref()
            .is_some_and(|known| known.version != info.version)
        {
            self.update_screen.ready = None;
        }
        self.app_update = Some(info.clone());
        self.update_screen.open |= asked;
        // The error screen recommends the update itself, and setup comes first.
        if !asked && (self.failure_view.is_some() || self.onboarding.is_some()) {
            return;
        }
        if self.snapshot.settings.boolean("autoUpdateApp", false)
            && updater::can_update_itself()
            && !info.asset_url.is_empty()
            // One that failed before waits for a click.
            && self.snapshot.settings.string("updateTried") != Some(info.version.as_str())
        {
            self.start_app_update_download(cx);
            return;
        }
        // The header keeps offering it; the screen comes by itself once a version.
        let seen = self.snapshot.settings.string("updateOffered") == Some(info.version.as_str());
        if asked || !seen {
            self.set_setting("updateOffered", json!(info.version), cx);
            self.offer_app_update();
        }
    }

    /// Why the launcher cannot restart right now.
    fn restart_blocked(&self) -> Option<&'static str> {
        if self.running_port_id().is_some() || vl_services::install::session_open() {
            Some("A game is running. Close it first, because the update restarts ViceLauncher.")
        } else if self.is_install_busy() || vl_services::install::any_installing() {
            Some(
                "An install is running. Let it finish first, because the update restarts ViceLauncher.",
            )
        } else {
            None
        }
    }

    /// The main button: download, restart, or the release page where neither works.
    pub fn update_screen_go(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.app_update.clone() else {
            self.close_update_screen(cx);
            return;
        };
        if self.tasks.contains_key("app-update") {
            return;
        }
        if !updater::can_update_itself() || info.asset_url.trim().is_empty() {
            self.open_release_page(&info.page_url, cx);
        } else if self.update_screen.ready.is_some() {
            self.apply_app_update(cx);
        } else {
            self.start_app_update_download(cx);
        }
    }

    fn open_release_page(&mut self, url: &str, cx: &mut Context<Self>) {
        self.update_screen.error = vl_platform::open_url(url)
            .err()
            .map(|error| format!("The page did not open: {error}"));
        cx.notify();
    }

    pub fn start_app_update_download(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.app_update.clone() else {
            return;
        };
        if self.tasks.contains_key("app-update") {
            return;
        }
        self.update_screen.error = None;
        self.update_screen.ready = None;
        let settings = self.snapshot.settings.clone();
        let target = std::env::temp_dir().join(if info.asset_name.trim().is_empty() {
            "ViceLauncher-Setup.exe"
        } else {
            info.asset_name.trim()
        });
        self.start_task(
            "app-update",
            format!("Downloading ViceLauncher {}", info.version),
            None,
            vl_services::progress::RefreshKind::None,
            cx,
            move |reporter| {
                let package = updater::download_app_update(&info, &target, &settings, reporter)?;
                updater::prepare_app_update(&package, &info.version)
                    .map(|path| path.to_string_lossy().into_owned())
            },
        );
    }

    /// The download ended: `message` is the file, or what went wrong.
    pub(super) fn app_update_downloaded(
        &mut self,
        ok: bool,
        message: String,
        cx: &mut Context<Self>,
    ) {
        if ok {
            self.update_screen.ready = Some(PathBuf::from(message));
            let wanted =
                self.update_screen.open || self.snapshot.settings.boolean("autoUpdateApp", false);
            if wanted && self.restart_blocked().is_none() {
                self.apply_app_update(cx);
            } else if !self.update_screen.open {
                self.toast(
                    "The ViceLauncher update is ready. Restart from the top bar when it suits you.",
                    None,
                    cx,
                );
            }
        } else {
            self.update_screen.error = Some(format!("The download did not work: {message}"));
            if !self.update_screen.open {
                self.toast("The ViceLauncher update could not be downloaded.", None, cx);
            }
        }
        cx.notify();
    }

    fn apply_app_update(&mut self, cx: &mut Context<Self>) {
        if self.restart_blocked().is_some() {
            cx.notify();
            return;
        }
        let Some(path) = self.update_screen.ready.take() else {
            return;
        };
        if let Some(info) = &self.app_update {
            let version = json!(info.version);
            self.set_setting("updateTried", version, cx);
            self.set_setting("updateFailed", json!(""), cx);
        }
        match updater::apply_and_restart(&path) {
            Ok(updater::Applied::Restarting) => self.quit(cx),
            Ok(updater::Applied::NextStart) => {
                self.app_update = None;
                self.update_screen.open = false;
                self.show_info(
                    "Update installed",
                    "Close ViceLauncher and open it again to use the new version.",
                );
            }
            Err(error) => {
                self.update_screen.open = true;
                self.update_screen.error = Some(format!("The update could not start: {error}"));
            }
        }
        cx.notify();
    }

    /// Asks before the older client replaces this one.
    pub(super) fn ask_revert_to_legacy(&mut self, cx: &mut Context<Self>) {
        let old = updater::LEGACY_VERSION;
        let how = if updater::can_revert_itself() {
            "It is downloaded, checked and installed, and then opens by itself."
        } else {
            "Its download page opens, because this copy cannot replace itself."
        };
        self.queue_dialog(super::actions::DialogState::confirm(
            "Revert to legacy?",
            format!(
                "ViceLauncher {old} is the version from before the rewrite in Rust. {how}\n\nYour ports, saves, mods and main settings stay. What only this version has, such as controller profiles, graphics presets and save sync, does not work there.\n\nTo come back, install the newest version from {old}. Updating the launcher by itself is switched off, so that this does not happen on its own."
            ),
            "Revert to legacy",
            true,
            super::actions::DialogAction::RevertToLegacy,
        ));
        cx.notify();
    }

    pub(super) fn revert_to_legacy(&mut self, cx: &mut Context<Self>) {
        if !updater::can_revert_itself() {
            if let Err(error) = vl_platform::open_url(&updater::legacy_page()) {
                self.show_info("The page did not open", error);
            }
            return;
        }
        if self.restart_blocked().is_some() {
            self.legacy_blocked();
            return;
        }
        if self.tasks.contains_key(LEGACY_TASK) || self.tasks.contains_key("app-update") {
            return;
        }
        let settings = self.snapshot.settings.clone();
        self.start_task(
            LEGACY_TASK,
            format!("Downloading ViceLauncher {}", updater::LEGACY_VERSION),
            None,
            vl_services::progress::RefreshKind::None,
            cx,
            move |reporter| {
                let info = updater::legacy_release(&settings)?;
                let target = std::env::temp_dir().join(info.asset_name.trim());
                updater::download_app_update(&info, &target, &settings, reporter)
                    .map(|path| path.to_string_lossy().into_owned())
            },
        );
    }

    fn legacy_blocked(&mut self) {
        self.show_info(
            "Not right now",
            "A game or an install is running. Let it finish, then press Revert to legacy again.",
        );
    }

    /// The older client is here, or `message` says why not.
    pub(super) fn legacy_downloaded(&mut self, ok: bool, message: String, cx: &mut Context<Self>) {
        if !ok {
            self.show_info("ViceLauncher was not changed", message);
        } else if self.restart_blocked().is_some() {
            self.legacy_blocked();
        } else {
            // Left on, the older client would install this version again right away.
            let auto = self.snapshot.settings.boolean("autoUpdateApp", false);
            self.set_setting("autoUpdateApp", json!(false), cx);
            match updater::apply_and_restart(std::path::Path::new(&message)) {
                Ok(updater::Applied::Restarting) => self.quit(cx),
                Ok(updater::Applied::NextStart) => self.show_info(
                    "The legacy version is installed",
                    "Close ViceLauncher and open it again to use it.",
                ),
                Err(error) => {
                    self.set_setting("autoUpdateApp", json!(auto), cx);
                    self.show_info("ViceLauncher was not changed", error);
                }
            }
        }
        cx.notify();
    }

    /// Says after the restart how the update went.
    pub(super) fn report_last_update(&mut self, cx: &mut Context<Self>) {
        updater::clean_up_after_update();
        let Some(tried) = self
            .snapshot
            .settings
            .string("updateTried")
            .map(str::to_owned)
        else {
            return;
        };
        if updater::version_newer(&tried, VERSION) {
            // Kept, so that an automatic update does not fail again at every start.
            if self.snapshot.settings.string("updateFailed") != Some(tried.as_str()) {
                self.set_setting("updateFailed", json!(tried), cx);
                self.toast(
                    format!("The update to {tried} did not finish, so this is still {VERSION}. You can try again from the top bar."),
                    None,
                    cx,
                );
            }
        } else if !tried.is_empty() {
            self.set_setting("updateTried", json!(""), cx);
            self.toast(format!("ViceLauncher is now version {VERSION}."), None, cx);
        }
    }

    pub fn close_update_screen(&mut self, cx: &mut Context<Self>) {
        self.update_screen.open = false;
        super::pad::reset_focus();
        cx.notify();
    }
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(info) = app.app_update.clone() else {
        return div().into_any_element();
    };
    let major = updater::is_major_update(&info.version, VERSION);
    let task = app.tasks.get("app-update");
    let blocked = app.restart_blocked();
    let ready = app.update_screen.ready.is_some();
    let itself = updater::can_update_itself() && !info.asset_url.trim().is_empty();

    let (kind, icon, about) = if major {
        (
            "Major update",
            "icons/star.svg",
            "New features and bigger changes. Your ports, saves, mods and settings stay as they are.",
        )
    } else {
        (
            "Bug fix update",
            "icons/wrench.svg",
            "Fixes and small improvements. Your ports, saves, mods and settings stay as they are.",
        )
    };
    let label = |text: String| {
        div()
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(text)
    };
    let mut side = div()
        .id("update-side")
        .flex_none()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(if major { 16.0 } else { 8.0 }))
        .when(major, |side| {
            side.w(px(330.0))
                .h_full()
                .overflow_y_scroll()
                .bg(rgb(p.panel))
                .border_r_1()
                .border_color(rgb(p.line))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    svg()
                        .path(icon)
                        .size(px(16.0))
                        .text_color(rgb(widgets::chart_ink(p))),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(kind),
                ),
        )
        .child(
            div()
                .text_size(px(if major { 32.0 } else { 24.0 }))
                .line_height(px(if major { 38.0 } else { 30.0 }))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(p.text))
                .child(format!(
                    "ViceLauncher {}",
                    info.version.trim_start_matches(['v', 'V'])
                )),
        )
        .child(label(format!("You have {VERSION}.")))
        .child(
            div()
                .text_size(px(13.0))
                .line_height(px(20.0))
                .text_color(rgb(p.text))
                .child(about),
        );
    if itself && info.size > 0 && task.is_none() && !ready {
        side = side.child(label(format!(
            "{:.0} MB to download, checked before it is installed.",
            info.size as f64 / 1_048_576.0
        )));
    }
    if let Some(task) = task {
        side = side.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(widgets::progress_track(
                    SharedString::from("update-progress"),
                    task.percent,
                    6.0,
                    extra(p.id).progress,
                    p,
                ))
                .child(label(task.detail.clone()))
                .child(label(
                    "ViceLauncher restarts by itself when the download is done.".to_owned(),
                )),
        );
    } else if let Some(why) = blocked.filter(|_| itself) {
        side = side.child(label(why.to_owned()));
    }
    if let Some(error) = &app.update_screen.error {
        side = side.child(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    svg()
                        .path("icons/alert.svg")
                        .flex_none()
                        .size(px(14.0))
                        .text_color(rgb(p.warn)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(rgb(p.text))
                        .child(error.clone()),
                ),
        );
    }
    let mut buttons = div()
        .flex()
        .gap(px(8.0))
        .map(|row| if major { row.flex_col() } else { row });
    if task.is_none() {
        let text = if !itself {
            "Open the download page"
        } else if ready {
            "Restart and update"
        } else if app.update_screen.error.is_some() {
            "Try again"
        } else {
            "Update now"
        };
        let button = widgets::action_button("update-go", Some("icons/download.svg"), text, true, p);
        buttons = buttons.child(if itself && blocked.is_some() {
            widgets::disabled(button).into_any_element()
        } else {
            button
                .on_click(cx.listener(|this, _, _, cx| this.update_screen_go(cx)))
                .pad_focus()
                .into_any_element()
        });
    }
    // The large screen has this beside the notes.
    if !major && itself && app.update_screen.error.is_some() && !info.page_url.is_empty() {
        let page_url = info.page_url.clone();
        buttons = buttons.child(
            widgets::action_button("update-page", None, "Release page", false, p)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_release_page(&page_url, cx);
                }))
                .pad_focus(),
        );
    }
    buttons = buttons.child(
        widgets::action_button(
            "update-later",
            None,
            if task.is_some() {
                "Keep using ViceLauncher"
            } else {
                "Later"
            },
            false,
            p,
        )
        .on_click(cx.listener(|this, _, _, cx| this.close_update_screen(cx)))
        .pad_focus(),
    );

    let notes = if info.notes.trim().is_empty() {
        "This release came without patch notes."
    } else {
        info.notes.as_str()
    };
    if !major {
        let card = div()
            .w(px(520.0))
            .max_w(gpui::relative(0.94))
            .max_h(gpui::relative(0.8))
            .flex()
            .flex_col()
            .rounded(px(16.0))
            .bg(rgb(p.window))
            .map(|card| widgets::floating(card, p))
            .overflow_hidden()
            .child(side)
            .child(
                div()
                    .id("update-notes")
                    .flex_initial()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .px(px(24.0))
                    .child(super::whats_new::markdown_body(notes, p)),
            )
            .child(buttons.flex_none().p(px(24.0)));
        return div()
            .id("update-screen")
            .occlude()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .child(card)
            .into_any_element();
    }
    let side = side.child(div().flex_1()).child(buttons);
    let page_url = info.page_url.clone();
    let main = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_none()
                .px(px(24.0))
                .pt(px(24.0))
                .pb(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("What changed"),
                )
                .when(!page_url.is_empty(), |row| {
                    row.child(
                        widgets::ghost_button_sized(
                            "update-page",
                            "Release page",
                            p,
                            12.5,
                            12.0,
                            6.0,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_release_page(&page_url, cx);
                        }))
                        .pad_focus(),
                    )
                }),
        )
        .child(
            div()
                .id("update-notes")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .px(px(24.0))
                .pb(px(24.0))
                .child(
                    div()
                        .max_w(px(820.0))
                        .child(super::whats_new::markdown_body(notes, p)),
                ),
        );

    div()
        .id("update-screen")
        .occlude()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .bg(rgb(p.window))
        .child(side)
        .child(main)
        .into_any_element()
}
