//! The error-report popup, ported from the WPF ErrorReportWindow: shows the details/log,
//! classifies the failure, offers fixes, diagnostics and a prefilled GitHub issue.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, Role, SharedString, div, px, rgb, rgba};
use vl_services::failure as svc;
use vl_services::progress::{RefreshKind, Reporter};

use super::app::LauncherApp;
use super::palette::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureFix {
    RetryInstall,
    TryAgain,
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
            Self::OpenPortFolder => "Open port folder",
            Self::OpenLatestLog => "Open latest log",
            Self::CheckTools => "Check tools",
            Self::InstallVcRuntime => "Install VC++ runtime",
        }
    }

    fn primary(self) -> bool {
        matches!(
            self,
            Self::RetryInstall | Self::TryAgain | Self::InstallVcRuntime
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
}

fn fail_button(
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
        .min_h(px(32.0))
        .px(px(13.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.86))
        .active(|style| style.opacity(0.72))
        .child(label)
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
        format!("https://github.com/{trimmed}")
    } else {
        homepage.trim().to_owned()
    };
    (!url.is_empty()).then_some(url)
}

impl LauncherApp {
    pub fn show_failure_view(&mut self, view: FailureView) {
        self.failure_view = Some(view);
        self.dialog_needs_focus = true;
        self.review_view = None;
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
        _cx: &mut Context<Self>,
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
                self.show_failure_view(FailureView {
                    port_id,
                    title,
                    header: "Something went wrong".to_owned(),
                    subtitle: format!(
                        "Install failed for {name}. A prefilled report is ready - nothing is sent until you submit it on GitHub."
                    ),
                    details: body,
                    status: String::new(),
                    offer_issue: true,
                    external_url: String::new(),
                    port_report_url: String::new(),
                    fixes: Vec::new(),
                });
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
            self.show_failure_view(FailureView {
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
            });
            return true;
        }
        // Launch failed before the process could run.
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
        self.show_failure_view(FailureView {
            port_id,
            title,
            header: "Something went wrong".to_owned(),
            subtitle: format!(
                "Launch failed for {name}. A prefilled report is ready - nothing is sent until you submit it on GitHub."
            ),
            details,
            status: String::new(),
            offer_issue: true,
            external_url: String::new(),
            port_report_url: String::new(),
            fixes,
        });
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
        let info = svc::classify(exit_code, output);
        if info.offer_issue() {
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
                &svc::tail(output, 40),
                &settings,
                &rig,
                &local_root,
            );
            self.show_failure_view(FailureView {
                port_id: port_id.to_owned(),
                title,
                header: "Something went wrong".to_owned(),
                subtitle: format!(
                    "Launch failed for {name}. A prefilled report is ready - nothing is sent until you submit it on GitHub."
                ),
                details: body,
                status: String::new(),
                offer_issue: true,
                external_url: String::new(),
                port_report_url: String::new(),
                fixes: Vec::new(),
            });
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
        let header = if info.kind == svc::FailureKind::Port {
            "This is the port, not the launcher"
        } else {
            "A dependency is missing, not a launcher bug"
        };
        let mut fixes = Vec::new();
        if info.needs_vc_runtime {
            fixes.push(FailureFix::InstallVcRuntime);
        }
        fixes.push(FailureFix::TryAgain);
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
        self.show_failure_view(FailureView {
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
        });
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
                self.shell.select_tab(super::state::Tab::Settings);
            }
            FailureFix::InstallVcRuntime => {
                let reporter = Reporter::new(self.tx.clone(), "deps:vcredist", None);
                self.tasks.insert(
                    "deps:vcredist".to_owned(),
                    super::actions::TaskView {
                        label: "Installing Visual C++ runtime".to_owned(),
                        detail: "Starting…".to_owned(),
                        percent: None,
                    },
                );
                self.activity_start("deps:vcredist", "Installing Visual C++ runtime");
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let result = vl_services::deps::install("vcredist", &reporter);
                        reporter.done(
                            result.map(|_| "Visual C++ runtime installed.".to_owned()),
                            RefreshKind::None,
                        );
                        drop(tx);
                    })
                    .detach();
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

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.failure_view.clone() else {
        return div().into_any_element();
    };
    let label = if view.offer_issue {
        "WHAT WOULD BE SENT"
    } else {
        "DETAILS"
    };
    let body = div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_none()
                .px(px(24.0))
                .pt(px(20.0))
                .child(
                    div()
                        .text_size(px(19.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(view.header.clone()),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .max_w(px(640.0))
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(rgb(p.muted))
                        .child(view.subtitle.clone()),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .px(px(24.0))
                .pt(px(14.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .mb(px(6.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.muted))
                        .child(label),
                )
                .child(
                    div()
                        .id("failure-details-scroll")
                        .flex_1()
                        .min_h(px(180.0))
                        .overflow_y_scroll()
                        .rounded(px(8.0))
                        .bg(rgb(p.panel))
                        .border_1()
                        .border_color(rgb(p.line))
                        .p(px(10.0))
                        .font_family(super::fonts::mono())
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(rgb(p.text))
                        .whitespace_normal()
                        .child(view.details.clone()),
                )
                .when(view.offer_issue, |this| {
                    this.child(
                        div()
                            .mt(px(8.0))
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(rgb(p.muted))
                            .child("Your user name, game folder and ports folder are replaced with placeholders. GitHub opens in your browser so you can read and edit it before submitting."),
                    )
                }),
        )
        .child(
            div()
                .flex_none()
                .mt(px(14.0))
                .border_t_1()
                .border_color(rgb(p.line))
                .px(px(24.0))
                .py(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .min_h(px(16.0))
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(view.status.clone()),
                )
                .child({
                    let mut row = div().flex().flex_wrap().items_center().justify_end().gap(px(8.0));
                    for (index, fix) in view.fixes.iter().enumerate() {
                        let fix = *fix;
                        row = row.child(
                            fail_button(
                                SharedString::from(format!("failure-fix-{index}")),
                                fix.label(),
                                fix.primary(),
                                p,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_failure_fix(fix, cx);
                            })),
                        );
                    }
                    row = row
                        .child(
                            fail_button(
                                SharedString::from("failure-close"),
                                "Close",
                                false,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_failure_view(cx);
                            })),
                        )
                        .child(
                            fail_button(
                                SharedString::from("failure-copy"),
                                "Copy details",
                                false,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.failure_action_copy(cx);
                            })),
                        );
                    if view.offer_issue {
                        row = row.child(
                            fail_button(
                                SharedString::from("failure-search"),
                                "Search issues",
                                false,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.failure_action_search(cx);
                            })),
                        );
                    }
                    if !view.port_report_url.is_empty() {
                        row = row.child(
                            fail_button(
                                SharedString::from("failure-port-report"),
                                "File it here",
                                false,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.failure_action_port_report(cx);
                            })),
                        );
                    }
                    row = row.child(
                        fail_button(
                            SharedString::from("failure-diagnostics"),
                            "Save diagnostics",
                            false,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.failure_action_diagnostics(cx);
                        })),
                    );
                    if !view.offer_issue {
                        if !view.external_url.is_empty() {
                            row = row.child(
                                fail_button(
                                    SharedString::from("failure-port-page"),
                                    "Open port page",
                                    true,
                                    p,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.failure_action_open_issue(cx);
                                })),
                            );
                        }
                    } else {
                        row = row.child(
                            fail_button(
                                SharedString::from("failure-issue"),
                                "Open GitHub issue",
                                true,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.failure_action_open_issue(cx);
                            })),
                        );
                    }
                    row
                }),
        );

    div()
        .id("failure-backdrop")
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
            body.w(px(720.0))
                .max_w(gpui::relative(0.94))
                .h(px(520.0))
                .max_h(gpui::relative(0.92))
                .rounded(px(14.0))
                .bg(rgb(p.window))
                .border_1()
                .border_color(rgb(p.line)),
        )
        .into_any_element()
}
