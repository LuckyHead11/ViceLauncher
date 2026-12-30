//! The error screen: what happened, newer versions to try first, fixes, and only then a report.
use super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px, rgb, svg};
use vl_services::failure as svc;

use super::app::LauncherApp;
use super::palette::Palette;
use super::widgets;

const CHECK_PORT: &str = "bg:update-check-failed-port";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureFix {
    RetryInstall,
    TryAgain,
    TurnOffMod,
    PlayWithoutMods,
    OpenPortFolder,
    OpenLatestLog,
    CheckTools,
    InstallVcRuntime,
}

impl FailureFix {
    fn label(self) -> &'static str {
        match self {
            Self::RetryInstall => "Retry install",
            Self::TryAgain => "Try again",
            Self::TurnOffMod => "Turn off this mod",
            Self::PlayWithoutMods => "Play without mods",
            Self::OpenPortFolder => "Open port folder",
            Self::OpenLatestLog => "Open latest log",
            Self::CheckTools => "Check tools",
            Self::InstallVcRuntime => "Install VC++ runtime",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::RetryInstall => "Download and install the port again.",
            Self::TryAgain => "Start the port once more.",
            Self::TurnOffMod => "Turn off the mod that was named, and keep its files.",
            Self::PlayWithoutMods => "Start once with every mod off, to see if one is the cause.",
            Self::OpenPortFolder => "Look at the files of the port.",
            Self::OpenLatestLog => "Read what the port wrote last.",
            Self::CheckTools => "See if the runtime packs and tools are all there.",
            Self::InstallVcRuntime => "Install the Microsoft runtime that the port needs.",
        }
    }

    fn primary(self) -> bool {
        matches!(
            self,
            Self::RetryInstall | Self::TryAgain | Self::TurnOffMod | Self::InstallVcRuntime
        )
    }
}

#[derive(Debug, Clone)]
pub struct FailureView {
    pub port_id: String,
    pub title: String,
    pub header: String,
    pub subtitle: String,
    pub details: String,
    pub status: String,
    pub offer_issue: bool,
    pub external_url: String,
    pub port_report_url: String,
    pub fixes: Vec<FailureFix>,
    /// The mod that the port's last output blames.
    pub mod_id: Option<String>,
}

fn repo_web_url(repo: &str, homepage: &str) -> Option<String> {
    let trimmed = repo.trim();
    let url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else if let Some(rest) = trimmed.strip_prefix("rad:") {
        let (id, host) = rest
            .split_once('@')
            .map(|(id, host)| (id.trim(), host.trim()))
            .unwrap_or((rest.trim(), "iris.radicle.network"));
        if id.is_empty() {
            homepage.trim().to_owned()
        } else {
            format!("https://{host}/rad:{id}")
        }
    } else if !trimmed.is_empty() {
        super::actions::repo_web(trimmed)
    } else {
        homepage.trim().to_owned()
    };
    (!url.is_empty()).then_some(url)
}

impl LauncherApp {
    pub fn show_failure_view(&mut self, view: FailureView, cx: &mut Context<Self>) {
        self.look_for_newer(&view.port_id, cx);
        self.failure_view = Some(view);
        self.dialog_needs_focus = true;
        self.review_view = None;
        self.search_target = None;
        self.launch_menu = None;
    }

    /// An error that a newer version fixes is not worth a report, so both are looked up now.
    fn look_for_newer(&mut self, port_id: &str, cx: &mut Context<Self>) {
        self.start_app_update_check(cx);
        let Some(row) = self.ports.find(port_id).filter(|row| row.installed) else {
            return;
        };
        let (id, installed) = (row.id.clone(), row.installed_ref.clone());
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let results = self.port_update_results.clone();
        self.start_task(
            CHECK_PORT,
            "Checking for a newer version of the port",
            None,
            vl_services::progress::RefreshKind::None,
            cx,
            move |_| {
                if let Ok(info) = vl_services::updater::check_port_update(
                    &local_root,
                    &settings,
                    &catalog,
                    &id,
                    &installed,
                ) && let Ok(mut map) = results.lock()
                {
                    map.insert(id, info);
                }
                Ok(String::new())
            },
        );
    }

    fn set_failure_status(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(view) = self.failure_view.as_mut() {
            view.status = text.into();
        }
        cx.notify();
    }

    pub fn handle_task_failure(
        &mut self,
        task: &str,
        port: Option<&str>,
        message: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let prefix = task.split(':').next().unwrap_or("");
        let port_id = port
            .map(str::to_owned)
            .or_else(|| {
                task.split_once(':')
                    .map(|(_, rest)| rest.split(':').next().unwrap_or("").to_owned())
            })
            .unwrap_or_default();
        if port_id.is_empty() {
            return false;
        }
        let is_launch = prefix == "launch";
        let is_install = matches!(prefix, "install" | "update");
        if !is_launch && !is_install {
            return false;
        }
        let row = self.ports.find(&port_id).cloned();
        let name = row
            .as_ref()
            .map(|row| row.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| port_id.clone());
        let repo = row
            .as_ref()
            .map(|row| row.repo.trim().to_owned())
            .unwrap_or_default();
        let homepage = row
            .as_ref()
            .and_then(|row| row.recipe.as_ref())
            .map(|recipe| recipe.homepage.trim().to_owned())
            .unwrap_or_default();
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let rig = self.ports.rig.clone();
        let mut log_tail = svc::task_log_tail(&self.log_lines, task, 80);
        if log_tail.trim().is_empty() {
            log_tail = svc::port_log_fallback_tail(&local_root, &settings, &port_id, 80);
        }
        let log_tail_for_body = if log_tail.trim().is_empty() {
            String::new()
        } else {
            log_tail.clone()
        };
        if is_install {
            let info = svc::classify_install(message);
            if info.offer_issue() {
                let stage = "Install failed";
                let title = svc::issue_title(stage, &name);
                let body = svc::issue_body(
                    stage,
                    &port_id,
                    &name,
                    &repo,
                    message,
                    &svc::tail(&log_tail_for_body, 40),
                    &settings,
                    &rig,
                    &local_root,
                );
                self.show_failure_view(
FailureView {
                    port_id,
                    title,
                    header: "Something went wrong".to_owned(),
                    subtitle: format!(
                        "{name} did not install. Try the steps below first. If it keeps happening, a report is ready to send."
                    ),
                    details: body,
                    status: String::new(),
                    offer_issue: true,
                    external_url: String::new(),
                    port_report_url: String::new(),
                    fixes: Vec::new(),
                    mod_id: None,
                },
cx,
);
                return true;
            }
            let stripped = svc::strip(message);
            let mut details = format!(
                "Install failed for {name} ({repo}).\n\n{}.\n\n{}\n\n{}\n\nError:\n{}",
                info.reason,
                info.explanation,
                info.advice,
                stripped.trim()
            );
            if !log_tail_for_body.trim().is_empty() {
                details.push_str(&format!(
                    "\n\nLog (last lines, colour codes removed):\n{}",
                    svc::tail(&log_tail_for_body, 80)
                ));
            }
            let header = if info.kind == svc::FailureKind::Port {
                "This is the project, not the launcher"
            } else {
                "This is the machine or the network, not the launcher"
            };
            let mut fixes = vec![
                FailureFix::RetryInstall,
                FailureFix::OpenPortFolder,
                FailureFix::OpenLatestLog,
                FailureFix::CheckTools,
            ];
            if info.needs_vc_runtime {
                fixes.insert(0, FailureFix::InstallVcRuntime);
            }
            self.show_failure_view(
                FailureView {
                    port_id,
                    title: format!("Install failed for {name}"),
                    header: header.to_owned(),
                    subtitle: format!("{} {}", info.explanation, info.advice),
                    details,
                    status: String::new(),
                    offer_issue: false,
                    external_url: repo_web_url(&repo, &homepage).unwrap_or_default(),
                    port_report_url: String::new(),
                    fixes,
                    mod_id: None,
                },
                cx,
            );
            return true;
        }
        // Launch failed before the process could run.
        let game_folder = message.contains(svc::CHECK_GAME_FOLDER);
        let stage = "Launch failed";
        let title = svc::issue_title(stage, &name);
        let body = svc::issue_body(
            stage,
            &port_id,
            &name,
            &repo,
            message,
            &svc::tail(&log_tail_for_body, 40),
            &settings,
            &rig,
            &local_root,
        );
        let mut details = body.clone();
        if !log_tail_for_body.trim().is_empty() {
            details.push_str(&format!(
                "\nLast output, colour codes removed:\n{}",
                svc::tail(&log_tail_for_body, 80)
            ));
        }
        let installed = row.as_ref().is_some_and(|row| row.installed);
        let mut fixes = Vec::new();
        if installed {
            fixes.push(FailureFix::TryAgain);
        }
        fixes.push(FailureFix::OpenPortFolder);
        fixes.push(FailureFix::OpenLatestLog);
        self.show_failure_view(
FailureView {
            port_id,
            title,
            header: if game_folder {
                "The game was not found"
            } else {
                "Something went wrong"
            }
            .to_owned(),
            subtitle: if game_folder {
                message.to_owned()
            } else {
                format!(
                    "{name} did not start. Try the steps below first. If it keeps happening, a report is ready to send."
                )
            },
            details,
            status: String::new(),
            offer_issue: !game_folder,
            external_url: String::new(),
            port_report_url: String::new(),
            fixes,
            mod_id: None,
        },
cx,
);
        true
    }

    pub fn show_launch_failure(
        &mut self,
        port_id: &str,
        exit_code: i32,
        elapsed_secs: u64,
        output: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.ports.find(port_id).cloned() else {
            return;
        };
        let name = if row.name.trim().is_empty() {
            port_id.to_owned()
        } else {
            row.name.clone()
        };
        let repo = row.repo.trim().to_owned();
        let homepage = row
            .recipe
            .as_ref()
            .map(|recipe| recipe.homepage.trim().to_owned())
            .unwrap_or_default();
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let rig = self.ports.rig.clone();
        let mut info = svc::classify(exit_code, output);
        let mods_on = self.mods.on_port(port_id).any(|item| !item.off);
        let suspect = vl_services::mod_sets::suspect(&local_root, port_id, output);
        if let Some(suspect) = &suspect {
            info.explanation = format!(
                "The mod {} is named in the last thing the port wrote: \u{201c}{}\u{201d}",
                suspect.name, suspect.line
            );
            info.advice =
                "Turn it off and play again. Its files are kept, and the Installed page under Mods switches it back on."
                    .to_owned();
        }
        if info.offer_issue() && suspect.is_none() {
            let cleaned_output = svc::strip(output);
            let last_line = cleaned_output
                .split('\n')
                .rev()
                .map(|line| line.trim())
                .find(|line| !line.is_empty())
                .unwrap_or("no output")
                .to_owned();
            let stage = "Launch failed";
            let title = svc::issue_title(stage, &name);
            let error = format!("Exit code {exit_code}: {last_line}");
            let body = svc::issue_body(
                stage,
                port_id,
                &name,
                &repo,
                &error,
                &svc::crash_lines(output, 3000),
                &settings,
                &rig,
                &local_root,
            );
            self.show_failure_view(
FailureView {
                port_id: port_id.to_owned(),
                title,
                header: "Something went wrong".to_owned(),
                subtitle: format!(
                    "{name} did not start. Try the steps below first. If it keeps happening, a report is ready to send."
                ),
                details: body,
                status: String::new(),
                offer_issue: true,
                external_url: String::new(),
                port_report_url: String::new(),
                fixes: if mods_on {
                    vec![FailureFix::PlayWithoutMods]
                } else {
                    Vec::new()
                },
                mod_id: None,
            },
cx,
);
            self.dialog_needs_focus = true;
            cx.notify();
            return;
        }
        let code = exit_code as u32;
        let history = svc::history_note(&local_root, exit_code, output);
        let mut details = format!(
            "Launch failed for {name} ({repo}).\nExit code {exit_code} (0x{code:08X}) - {}.\nRan for {elapsed_secs} seconds.\n\n{}\n\n{}",
            info.reason, info.explanation, info.advice
        );
        if let Some(history) = history {
            details.push_str(&format!("\n\n{history}\n"));
        }
        let tail = svc::tail(output, 300);
        details.push_str("\n\nLast output, colour codes removed:\n");
        details.push_str(if tail.trim().is_empty() {
            "(no output)"
        } else {
            &tail
        });
        let header = if suspect.is_some() {
            "A mod probably stopped the game"
        } else if info.kind == svc::FailureKind::Port {
            "This is the port, not the launcher"
        } else {
            "A dependency is missing, not a launcher bug"
        };
        let mut fixes = Vec::new();
        if info.needs_vc_runtime {
            fixes.push(FailureFix::InstallVcRuntime);
        }
        if suspect.is_some() {
            fixes.push(FailureFix::TurnOffMod);
        }
        fixes.push(FailureFix::TryAgain);
        if mods_on {
            fixes.push(FailureFix::PlayWithoutMods);
        }
        fixes.push(FailureFix::OpenPortFolder);
        fixes.push(FailureFix::OpenLatestLog);
        let port_report_url = svc::port_crash_url(
            port_id,
            &name,
            exit_code,
            output,
            &settings,
            &rig,
            &local_root,
        );
        self.show_failure_view(
            FailureView {
                port_id: port_id.to_owned(),
                title: format!("Launch failed for {name}"),
                header: header.to_owned(),
                subtitle: format!("{} {}", info.explanation, info.advice),
                details,
                status: String::new(),
                offer_issue: false,
                external_url: repo_web_url(&repo, &homepage).unwrap_or_default(),
                port_report_url,
                fixes,
                mod_id: suspect.map(|suspect| suspect.mod_id),
            },
            cx,
        );
        self.dialog_needs_focus = true;
        cx.notify();
    }

    pub fn run_failure_fix(&mut self, fix: FailureFix, cx: &mut Context<Self>) {
        let Some(view) = self.failure_view.take() else {
            return;
        };
        let port_id = view.port_id;
        match fix {
            FailureFix::RetryInstall => {
                if let Some(recipe) =
                    vl_services::store::recipe_for_id(&self.snapshot.catalog, &port_id)
                {
                    self.install_port(&port_id, &recipe, cx);
                } else {
                    self.show_info("No recipe", "This port has no install recipe.");
                }
            }
            FailureFix::TryAgain => {
                self.launch_port(&port_id, false, cx);
            }
            FailureFix::TurnOffMod => {
                if let Some(mod_id) = view.mod_id {
                    self.switch_mod_action(&mod_id, &port_id, false, cx);
                }
            }
            FailureFix::PlayWithoutMods => {
                self.launch_port(&port_id, true, cx);
            }
            FailureFix::OpenPortFolder => {
                self.open_port_folder(&port_id, cx);
            }
            FailureFix::OpenLatestLog => {
                let local_root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                match svc::latest_port_log(&local_root, &settings, &port_id) {
                    Some(path) => {
                        if let Err(error) = vl_platform::open_path(&path) {
                            self.show_info("Could not open the log", error);
                        }
                    }
                    None => self.show_info("No log yet", "This port has no log file yet."),
                }
            }
            FailureFix::CheckTools => {
                self.options_view = None;
                self.tools = None;
                self.select_app_tab(super::state::Tab::Settings, cx);
            }
            FailureFix::InstallVcRuntime => {
                self.install_dep("vcredist", "Visual C++ runtime", cx);
            }
        }
        cx.notify();
    }

    pub fn failure_action_open_issue(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.failure_view.clone() else {
            return;
        };
        let result = if !view.external_url.is_empty() {
            vl_platform::open_url(&view.external_url)
        } else {
            svc::open_issue(&view.title, &view.details)
        };
        match result {
            Ok(()) => {
                let message = if view.external_url.is_empty() {
                    "Opened in your browser. Review it, then submit."
                } else {
                    "Opened the port page in your browser."
                };
                self.set_failure_status(message, cx);
            }
            Err(error) => {
                self.set_failure_status(format!("Could not open the browser: {error}"), cx)
            }
        }
    }

    pub fn failure_action_search(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.failure_view.clone() else {
            return;
        };
        let url = svc::search_issues_url(&view.details, &view.title);
        match vl_platform::open_url(&url) {
            Ok(()) => self.set_failure_status(
                "Opened the issue search - check the list before filing a new one.",
                cx,
            ),
            Err(error) => {
                self.set_failure_status(format!("Could not open the browser: {error}"), cx)
            }
        }
    }

    pub fn failure_action_port_report(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.failure_view.clone() else {
            return;
        };
        if view.port_report_url.is_empty() {
            return;
        }
        match vl_platform::open_url(&view.port_report_url) {
            Ok(()) => self.set_failure_status(
                "Opened the port-crash form with the exit code and log filled in.",
                cx,
            ),
            Err(error) => {
                self.set_failure_status(format!("Could not open the browser: {error}"), cx)
            }
        }
    }

    pub fn failure_action_copy(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.failure_view.clone() else {
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(view.details));
        self.set_failure_status("Details copied.", cx);
    }

    pub fn failure_action_diagnostics(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.failure_view.clone() else {
            return;
        };
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let message =
            match svc::save_diagnostics(&local_root, &settings, &view.port_id, &view.details) {
                Some(path) => format!("Saved to {}", path.display()),
                None => "Could not write the diagnostics file.".to_owned(),
            };
        self.set_failure_status(message, cx);
    }

    pub fn close_failure_view(&mut self, cx: &mut Context<Self>) {
        self.failure_view = None;
        cx.notify();
    }
}

/// What to update before a report is worth sending.
struct Newer {
    text: String,
    /// The port to update; `None` is the launcher itself.
    port: Option<String>,
}

fn newer_versions(app: &LauncherApp, port_id: &str) -> Vec<Newer> {
    let mut found = Vec::new();
    if let Some(info) = &app.app_update {
        found.push(Newer {
            text: format!(
                "ViceLauncher {} is out. You have {}.",
                info.version.trim_start_matches(['v', 'V']),
                env!("CARGO_PKG_VERSION")
            ),
            port: None,
        });
    }
    if let Some(row) = app.ports.find(port_id).filter(|row| row.installed)
        && let Some(info) = app
            .port_update_info(port_id)
            .filter(|info| info.update_available)
    {
        found.push(Newer {
            text: format!(
                "{} {} is out. You have {}.",
                row.name,
                vl_services::updater::short(&info.latest),
                vl_services::updater::short(row.installed_ref.trim())
            ),
            port: Some(port_id.to_owned()),
        });
    }
    found
}

fn section(title: &'static str, p: &Palette) -> Div {
    div().flex().flex_col().gap(px(8.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(title),
    )
}

/// One line of advice with its button.
fn advice(text: impl Into<SharedString>, button: impl IntoElement, p: &Palette) -> Div {
    widgets::panel_card(p, 10.0)
        .p(px(12.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(rgb(p.text))
                .child(text.into()),
        )
        .child(div().flex_none().child(button))
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.failure_view.clone() else {
        return div().into_any_element();
    };
    let small = |text: String| {
        div()
            .text_size(px(11.0))
            .line_height(px(16.0))
            .text_color(rgb(p.muted))
            .child(text)
    };
    let newer = newer_versions(app, &view.port_id);
    let checking = ["bg:app-update", CHECK_PORT]
        .iter()
        .any(|task| app.tasks.contains_key(*task));
    let update_first = !newer.is_empty();

    let mut steps = section("Update first", p);
    for (index, item) in newer.iter().enumerate() {
        let port = item.port.clone();
        steps = steps.child(advice(
            item.text.clone(),
            widgets::action_button(
                SharedString::from(format!("failure-update-{index}")),
                Some("icons/download.svg"),
                "Update",
                true,
                p,
            )
            .on_click(cx.listener(move |this, _, _, cx| match &port {
                Some(port) => {
                    this.failure_view = None;
                    this.update_now(port, cx);
                }
                None => {
                    this.offer_app_update();
                    cx.notify();
                }
            }))
            .pad_focus(),
            p,
        ));
    }
    steps = steps.child(small(if update_first {
        "This may already be fixed in the newer version. Update and try again before you send a report."
            .to_owned()
    } else if checking {
        "Looking for newer versions…".to_owned()
    } else {
        "No newer version was found, so there is nothing to update.".to_owned()
    }));

    let mut fixes = section("Try this", p);
    for (index, fix) in view.fixes.iter().enumerate() {
        let fix = *fix;
        fixes = fixes.child(advice(
            fix.about(),
            widgets::action_button(
                SharedString::from(format!("failure-fix-{index}")),
                None,
                fix.label(),
                fix.primary() && !update_first,
                p,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.run_failure_fix(fix, cx)))
            .pad_focus(),
            p,
        ));
    }

    let mut report = section("Still broken?", p);
    let mut buttons = div().flex().flex_wrap().gap(px(8.0));
    if view.offer_issue {
        report = report.child(small(
            "Send a report to ViceLauncher. Look through the known issues first. GitHub opens in your browser, and nothing is sent until you submit it there. Your user name and folders are replaced with placeholders."
                .to_owned(),
        ));
        buttons = buttons
            .child(
                widgets::action_button(
                    "failure-search",
                    Some("icons/search.svg"),
                    "Known issues",
                    false,
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| this.failure_action_search(cx)))
                .pad_focus(),
            )
            .child(
                widgets::action_button(
                    "failure-issue",
                    Some("icons/github.svg"),
                    if update_first {
                        "Report it anyway"
                    } else {
                        "Report it"
                    },
                    !update_first && view.fixes.is_empty(),
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| this.failure_action_open_issue(cx)))
                .pad_focus(),
            );
    } else {
        report = report.child(small(
            "ViceLauncher cannot fix this one. The people who make the port can, so tell them."
                .to_owned(),
        ));
        if !view.external_url.is_empty() {
            buttons = buttons.child(
                widgets::action_button(
                    "failure-port-page",
                    Some("icons/arrow-up-right.svg"),
                    "Open the port's page",
                    false,
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| this.failure_action_open_issue(cx)))
                .pad_focus(),
            );
        }
        if !view.port_report_url.is_empty() {
            buttons = buttons.child(
                widgets::action_button(
                    "failure-port-report",
                    Some("icons/github.svg"),
                    "Send a crash report",
                    false,
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| this.failure_action_port_report(cx)))
                .pad_focus(),
            );
        }
    }
    report = report.child(buttons);

    let header = div()
        .flex_none()
        .px(px(24.0))
        .py(px(24.0))
        .border_b_1()
        .border_color(rgb(p.line))
        .flex()
        .items_start()
        .gap(px(16.0))
        .child(
            svg()
                .path("icons/alert.svg")
                .flex_none()
                .size(px(28.0))
                .text_color(rgb(p.warn)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(view.header.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .max_w(px(860.0))
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .text_color(rgb(p.muted))
                        .child(view.subtitle.clone()),
                ),
        )
        .child(
            widgets::action_button("failure-close", None, "Close", false, p)
                .flex_none()
                .on_click(cx.listener(|this, _, _, cx| this.close_failure_view(cx)))
                .pad_focus(),
        );

    let left = div()
        .id("failure-steps")
        .flex_none()
        .w(px(440.0))
        .h_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(24.0))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(steps)
        .when(!view.fixes.is_empty(), |left| left.child(fixes))
        .child(report);

    let right = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(if view.offer_issue {
                            "What the report says"
                        } else {
                            "Details"
                        }),
                )
                .child(
                    widgets::ghost_button("failure-copy", "Copy", p)
                        .on_click(cx.listener(|this, _, _, cx| this.failure_action_copy(cx)))
                        .pad_focus(),
                )
                .child(
                    widgets::ghost_button("failure-diagnostics", "Save to a file", p)
                        .on_click(cx.listener(|this, _, _, cx| this.failure_action_diagnostics(cx)))
                        .pad_focus(),
                ),
        )
        .child(
            div()
                .id("failure-details-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .rounded(px(10.0))
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.line))
                .p(px(12.0))
                .font_family(super::fonts::mono())
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(rgb(p.text))
                .whitespace_normal()
                .child(view.details.clone()),
        )
        .when(!view.status.is_empty(), |right| {
            right.child(small(view.status.clone()).flex_none())
        });

    div()
        .id("failure-backdrop")
        .occlude()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(p.window))
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .child(left)
                .child(right),
        )
        .into_any_element()
}
