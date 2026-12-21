//! Runtime actions and app-level UI state: background tasks, dialogs, search and settings writes.
#![allow(clippy::type_complexity)]

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, Div, KeyDownEvent, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    px, size,
};
use serde_json::{Value, json};

use super::app::LauncherApp;
use super::palette::Palette;
use super::widgets;
use vl_services::progress::{AppEvent, RefreshKind, Reporter};

pub const BOARD_URL: &str = "https://vice.kirbybirdies.com";
pub const BOARD_SITE: &str = "https://luckyhead11.github.io/ViceLauncher/";
pub const REPO_URL: &str = "https://github.com/LuckyHead11/ViceLauncher";
pub const REPO_SLUG: &str = "LuckyHead11/ViceLauncher";

#[derive(Debug, Clone)]
pub struct TaskView {
    pub label: String,
    pub detail: String,
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PortProgress {
    Determinate(f64),
    Indeterminate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Activity {
    pub id: u64,
    pub key: String,
    pub title: String,
    pub detail: String,
    pub percent: Option<f64>,
    pub state: ActivityState,
    pub started_at: f64,
    pub ended_at: Option<f64>,
}

/// One port waiting for the active install to finish before it starts.
#[derive(Clone)]
pub struct PendingInstall {
    pub port_id: String,
    pub name: String,
    pub recipe: vl_core::recipe::Recipe,
}

fn pop_next_pending(
    queue: &mut std::collections::VecDeque<PendingInstall>,
    is_installed: impl Fn(&str) -> bool,
) -> Option<PendingInstall> {
    while let Some(pending) = queue.pop_front() {
        if is_installed(&pending.port_id) {
            continue;
        }
        return Some(pending);
    }
    None
}

#[derive(Clone)]
pub struct InstallQueueState {
    pub paused: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub skip: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub label: String,
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_secs_f64())
        .unwrap_or(0.0)
}

#[derive(Debug, Clone)]
pub struct StatusMessage {
    pub text: String,
    pub ok: bool,
    pub seq: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortsFilter {
    All,
    Installed,
    Update,
    Custom,
}

impl PortsFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Installed => "Installed",
            Self::Update => "Update",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortsSort {
    Fit,
    Speed,
    Graphics,
    Progress,
    Reviews,
}

impl PortsSort {
    pub const ALL: [PortsSort; 5] = [
        PortsSort::Fit,
        PortsSort::Speed,
        PortsSort::Graphics,
        PortsSort::Progress,
        PortsSort::Reviews,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fit => "FIT",
            Self::Speed => "SPEED",
            Self::Graphics => "GRAPHICS",
            Self::Progress => "PROGRESS",
            Self::Reviews => "REVIEWS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTarget {
    Ports,
    Mods,
}

#[derive(Debug, Clone)]
pub struct DialogField {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub enum DialogAction {
    CaptureSave { port_id: String },
    ImportSave { port_id: String, source: PathBuf },
    RenameSlot { port_id: String, slot: String },
    DeleteSlot { port_id: String, slot: String },
    DeleteAuto { port_id: String, archive: String },
    Review { port_id: String, stars: i64 },
    CustomMod { port_id: String, source: PathBuf },
    CustomModPick { source: PathBuf },
    Uninstall { port_id: String },
    ProxyAddress,
    ShotMinutes,
    SaveKeep,
    GpuAdapter,
    LaunchArgs { port_id: String },
    SavePreset { port_id: String },
    RepoOverride { port_id: String },
    AddRunner,
    PinVersion { port_id: String, tag: String },
    OptionValue { port_id: String, key: String },
    InstallAppUpdate,
    EnvVars { port_id: String },
    ShaderCommand { port_id: String },
    PickVersion { port_id: String },
    PinAsset { port_id: String },
    PickModPort,
    SetOptionRaw { port_id: String, key: String },
    SaveOptionPreset { port_id: String },
}

#[derive(Debug, Clone)]
pub struct DialogState {
    pub title: String,
    pub body: String,
    pub fields: Vec<DialogField>,
    pub confirm_label: String,
    pub danger: bool,
    pub action: Option<DialogAction>,
    pub active_field: usize,
    pub select_stars: Option<i64>,
    pub choice_field: bool,
    pub choices: Vec<(String, String)>,
    pub choice_submits: bool,
    pub multiline: Vec<bool>,
    pub cursor: usize,
}

impl DialogState {
    pub fn info(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            fields: Vec::new(),
            confirm_label: "Close".to_owned(),
            danger: false,
            action: None,
            active_field: 0,
            select_stars: None,
            choice_field: false,
            choices: Vec::new(),
            choice_submits: false,
            multiline: Vec::new(),
            cursor: 0,
        }
    }

    pub fn prompt(
        title: impl Into<String>,
        body: impl Into<String>,
        labels: &[&str],
        values: &[&str],
        confirm: impl Into<String>,
        action: DialogAction,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            fields: labels
                .iter()
                .enumerate()
                .map(|(index, label)| DialogField {
                    label: (*label).to_owned(),
                    value: values.get(index).copied().unwrap_or("").to_owned(),
                })
                .collect(),
            confirm_label: confirm.into(),
            danger: false,
            action: Some(action),
            active_field: 0,
            select_stars: None,
            choice_field: false,
            choices: Vec::new(),
            choice_submits: false,
            multiline: vec![false; labels.len()],
            cursor: values
                .first()
                .map(|value| value.chars().count())
                .unwrap_or(0),
        }
    }

    pub fn with_choices(mut self, choices: Vec<(String, String)>) -> Self {
        self.choices = choices;
        self.choice_submits = true;
        self
    }

    pub fn with_multiline(mut self, indexes: &[usize]) -> Self {
        for index in indexes {
            if let Some(slot) = self.multiline.get_mut(*index) {
                *slot = true;
            }
        }
        self
    }

    pub fn active_multiline(&self) -> bool {
        self.multiline
            .get(self.active_field)
            .copied()
            .unwrap_or(false)
    }

    pub fn confirm(
        title: impl Into<String>,
        body: impl Into<String>,
        confirm: impl Into<String>,
        danger: bool,
        action: DialogAction,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            fields: Vec::new(),
            confirm_label: confirm.into(),
            danger,
            action: Some(action),
            active_field: 0,
            select_stars: None,
            choice_field: false,
            choices: Vec::new(),
            choice_submits: false,
            multiline: Vec::new(),
            cursor: 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToolsView {
    pub port_id: String,
    pub port_name: String,
    pub prefs: vl_services::store::PortPrefs,
    pub available: bool,
    pub logs: Vec<String>,
    pub repo_override: String,
    pub releases: Vec<vl_services::updater::PortReleaseInfo>,
    pub update_available: bool,
    pub latest: String,
    pub installed_ref: String,
    pub shaders_prepared: bool,
    pub running: bool,
}

impl LauncherApp {
    pub fn start_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(90))
                    .await;
                let Ok(()) = this.update(cx, |app, cx| app.pump_events(cx)) else {
                    break;
                };
            }
        })
        .detach();
    }

    pub fn activity_start(&mut self, key: &str, title: impl Into<String>) -> u64 {
        if let Some(id) = self.activity_keys.get(key).copied()
            && let Some(activity) = self.activities.iter_mut().find(|item| item.id == id)
        {
            activity.title = title.into();
            activity.state = ActivityState::Running;
            activity.ended_at = None;
            activity.percent = None;
            activity.detail = "Starting…".to_owned();
            activity.started_at = now_secs();
            return id;
        }
        self.next_activity_id += 1;
        let id = self.next_activity_id;
        self.activities.push(Activity {
            id,
            key: key.to_owned(),
            title: title.into(),
            detail: "Starting…".to_owned(),
            percent: None,
            state: ActivityState::Running,
            started_at: now_secs(),
            ended_at: None,
        });
        self.activity_keys.insert(key.to_owned(), id);
        id
    }

    fn port_name_for_task(&self, task: &str, port: Option<&str>) -> String {
        let id = port
            .map(str::to_owned)
            .or_else(|| {
                task.split_once(':')
                    .map(|(_, rest)| rest.split(':').next().unwrap_or("").to_owned())
            })
            .unwrap_or_default();
        self.ports
            .find(&id)
            .map(|row| row.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(id)
    }

    pub fn activity_for_task(&mut self, task: &str, port: Option<&str>) -> u64 {
        if let Some(id) = self.activity_keys.get(task).copied() {
            return id;
        }
        let (prefix, rest) = task.split_once(':').unwrap_or(("", task));
        let title = match prefix {
            "install" => format!("Installing {}", self.port_name_for_task(task, port)),
            "update" => format!("Updating {}", self.port_name_for_task(task, port)),
            "uninstall" => format!("Uninstalling {}", self.port_name_for_task(task, port)),
            "mod-install" => {
                let port_id = rest.split(':').nth(1).unwrap_or(rest);
                format!(
                    "Adding mod to {}",
                    self.port_name_for_task(task, Some(port_id))
                )
            }
            "mod-remove" => {
                let port_id = rest.split(':').nth(1).unwrap_or(rest);
                format!(
                    "Removing mod from {}",
                    self.port_name_for_task(task, Some(port_id))
                )
            }
            "mod-custom" => format!(
                "Adding custom mod to {}",
                self.port_name_for_task(task, port)
            ),
            "save-apply" => "Restoring save".to_owned(),
            "save-capture" => "Saving current save".to_owned(),
            "save-import" => "Importing save".to_owned(),
            "launch" => format!("Launching {}", self.port_name_for_task(task, port)),
            "update-check" => format!("Checking {}", self.port_name_for_task(task, port)),
            "review" => format!("Reviewing {}", self.port_name_for_task(task, port)),
            "share" => "Sharing the session".to_owned(),
            "scan" => format!("Scanning {}", self.port_name_for_task(task, port)),
            "dep" => format!("Installing {rest}"),
            _ if task == "updates" => "Checking for updates".to_owned(),
            _ if task == "tools" => "Working on port tools".to_owned(),
            _ if task == "mods-refresh" => "Refreshing mods".to_owned(),
            _ if task == "bg:ports-refresh" => "Refreshing ports".to_owned(),
            _ if task == "bg:play-refresh" => "Refreshing the board".to_owned(),
            _ if task == "bg:update-check" => "Checking for port updates".to_owned(),
            _ if task == "bg:app-update" => "Checking for app update".to_owned(),
            _ if task == "app-update" => "Downloading ViceLauncher update".to_owned(),
            _ => task.to_owned(),
        };
        self.activity_start(task, title)
    }

    fn activity_finish(&mut self, task: &str, port: Option<&str>, ok: bool, message: &str) {
        if task == "bg:install-all" {
            return;
        }
        let id = self.activity_for_task(task, port);
        let now = now_secs();
        if let Some(activity) = self.activities.iter_mut().find(|item| item.id == id) {
            if activity.state != ActivityState::Running {
                return;
            }
            activity.state = if ok {
                ActivityState::Done
            } else {
                ActivityState::Failed
            };
            if ok {
                activity.percent = Some(100.0);
            }
            if !message.trim().is_empty() {
                activity.detail = message.trim().to_owned();
            }
            activity.ended_at = Some(now);
        }
    }

    pub fn pump_events(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(event) = self.rx.try_recv() {
            changed = true;
            match event {
                AppEvent::Progress {
                    task,
                    port,
                    percent,
                    detail,
                } => {
                    if let Some(view) = self.tasks.get_mut(&task) {
                        view.detail = detail.clone();
                        if percent.is_some() {
                            view.percent = percent;
                        }
                    } else if task.starts_with("install:")
                        && let Some(view) = self.tasks.get_mut("bg:install-all")
                    {
                        view.detail = detail.clone();
                        if percent.is_some() {
                            view.percent = percent;
                        }
                    }
                    if task != "bg:install-all" {
                        let id = self.activity_for_task(&task, port.as_deref());
                        if let Some(activity) =
                            self.activities.iter_mut().find(|item| item.id == id)
                        {
                            if !detail.trim().is_empty() {
                                activity.detail = detail.clone();
                            }
                            if percent.is_some() {
                                activity.percent = percent;
                            }
                        }
                    }
                    if let Some(port) = port {
                        let progress = match percent {
                            Some(value) => PortProgress::Determinate(value),
                            None => PortProgress::Indeterminate,
                        };
                        self.port_progress.insert(port, progress);
                    }
                }
                AppEvent::Log { task, line } => {
                    self.log_lines.push(format!("[{task}] {line}"));
                    if self.log_lines.len() > 400 {
                        self.log_lines.drain(0..100);
                    }
                }
                AppEvent::LaunchFailed {
                    port,
                    exit_code,
                    elapsed_secs,
                    output,
                } => {
                    self.show_launch_failure(&port, exit_code, elapsed_secs, &output, cx);
                }
                AppEvent::Done {
                    task,
                    port,
                    ok,
                    message,
                    refresh,
                } => {
                    let was_install = task.starts_with("install:");
                    let was_bg_install = task == "bg:install-all";
                    self.tasks.remove(&task);
                    if let Some(port) = &port {
                        self.port_progress.remove(port);
                    }
                    self.activity_finish(&task, port.as_deref(), ok, &message);
                    if task == "bg:install-all" {
                        self.install_queue = None;
                    }
                    if !message.trim().is_empty() {
                        self.status_seq += 1;
                        self.status_message = Some(StatusMessage {
                            text: message.clone(),
                            ok,
                            seq: self.status_seq,
                        });
                    }
                    let quiet = task.starts_with("bg:");
                    let mut handled = false;
                    if task.starts_with("review:") {
                        if ok {
                            self.review_view = None;
                            if !message.trim().is_empty() {
                                self.dialog = Some(DialogState::info("Review", message.clone()));
                                self.dialog_needs_focus = true;
                            }
                        } else if let Some(view) = self.review_view.as_mut() {
                            view.sending = false;
                            view.error = Some(message.clone());
                        }
                        handled = true;
                    }
                    if task == "updates" && ok {
                        let info = self
                            .update_result
                            .lock()
                            .ok()
                            .and_then(|guard| guard.clone())
                            .filter(|info| info.available);
                        if let Some(info) = info {
                            self.app_update = Some(info.clone());
                            let body = format!(
                                "{}\n\n{}",
                                if info.notes.trim().is_empty() {
                                    "A newer ViceLauncher is ready to download."
                                } else {
                                    info.notes.trim()
                                },
                                if info.asset_name.is_empty() {
                                    "No installer asset was listed for this platform."
                                } else {
                                    &info.asset_name
                                }
                            );
                            if self.snapshot.settings.boolean("autoUpdateApp", false)
                                && !info.asset_url.is_empty()
                            {
                                self.start_app_update_download(info, cx);
                            } else {
                                self.dialog = Some(DialogState::confirm(
                                    format!("ViceLauncher {} is available", info.version),
                                    body,
                                    "Download & install",
                                    false,
                                    DialogAction::InstallAppUpdate,
                                ));
                                self.dialog_needs_focus = true;
                            }
                            handled = true;
                        } else if !message.trim().is_empty() {
                            self.dialog = Some(DialogState::info("Updates", message.clone()));
                            self.dialog_needs_focus = true;
                            handled = true;
                        }
                    }
                    if !ok && !quiet && !message.trim().is_empty() && !handled {
                        if task.starts_with("update-check:") {
                            let title = if vl_services::net::is_rate_limit_error(&message) {
                                "GitHub limit reached"
                            } else {
                                "Could not check for an update"
                            };
                            self.dialog = Some(DialogState::info(title, message));
                            self.dialog_needs_focus = true;
                        } else if !self.handle_task_failure(&task, port.as_deref(), &message, cx) {
                            self.dialog = Some(DialogState::info("Could not finish that", message));
                            self.dialog_needs_focus = true;
                        }
                    } else if !handled && task == "app-update" && ok && !message.trim().is_empty() {
                        self.dialog = Some(DialogState::info("Update", message));
                        self.dialog_needs_focus = true;
                    }
                    if task == "bg:app-update" && ok {
                        let info = self
                            .update_result
                            .lock()
                            .ok()
                            .and_then(|guard| guard.clone())
                            .filter(|info| info.available);
                        if let Some(info) = info {
                            self.app_update = Some(info.clone());
                            if self.snapshot.settings.boolean("autoUpdateApp", false)
                                && !info.asset_url.is_empty()
                            {
                                self.start_app_update_download(info, cx);
                            } else {
                                let body = format!(
                                    "{}\n\n{}",
                                    if info.notes.trim().is_empty() {
                                        "A newer ViceLauncher is ready to download."
                                    } else {
                                        info.notes.trim()
                                    },
                                    if info.asset_name.is_empty() {
                                        "No installer asset was listed for this platform."
                                    } else {
                                        &info.asset_name
                                    }
                                );
                                self.dialog = Some(DialogState::confirm(
                                    format!("ViceLauncher {} is available", info.version),
                                    body,
                                    "Download & install",
                                    false,
                                    DialogAction::InstallAppUpdate,
                                ));
                                self.dialog_needs_focus = true;
                            }
                        }
                    }
                    if task.starts_with("launch:") && ok {
                        if self.snapshot.settings.boolean("showConsole", true) {
                            self.open_console(cx);
                        }
                        if self.snapshot.settings.boolean("minimiseOnLaunch", false)
                            && let Some(handle) = cx.windows().into_iter().next()
                        {
                            let _ = handle.update(cx, |_, window, _| window.minimize_window());
                        }
                    }
                    if (task.starts_with("bg:update-check") || task.starts_with("update-check:"))
                        && let Ok(map) = self.port_update_results.lock()
                    {
                        for (id, info) in map.iter() {
                            self.port_updates.insert(id.clone(), info.clone());
                        }
                    }
                    self.apply_refresh(refresh);
                    if was_install || was_bg_install {
                        self.start_next_queued_install(cx);
                    }
                    if task == "bg:ports-refresh" && ok {
                        if self.snapshot.settings.boolean("autoUpdatePorts", false)
                            && !self.tasks.contains_key("bg:install-all")
                            && self.ports.rows.iter().any(|row| row.installed)
                        {
                            self.install_all_ports(true, cx);
                        }
                        self.spawn_port_update_checks(cx);
                    }
                    if task == "bg:install-all" && ok {
                        self.spawn_port_update_checks(cx);
                    }
                    if (task.starts_with("install:") || task.starts_with("uninstall:"))
                        && ok
                        && !self.tasks.contains_key("bg:install-all")
                    {
                        self.spawn_port_update_checks(cx);
                    }
                }
            }
        }
        let now = vl_services::store::now_unix().max(0) as u128;
        if now.saturating_sub(self.last_auto_check) >= 60 {
            self.last_auto_check = now;
            let minutes = self.snapshot.settings.integer("checkIntervalMinutes", 60);
            if minutes > 0 {
                let last = self
                    .snapshot
                    .settings
                    .string("lastCheckUtc")
                    .and_then(vl_services::store::parse_iso_unix)
                    .unwrap_or(0);
                let due = now as i64 - last >= minutes.saturating_mul(60);
                if due
                    && !self.tasks.contains_key("bg:ports-refresh")
                    && !self.tasks.contains_key("updates")
                {
                    self.refresh_ports_live(false, cx);
                    self.start_app_update_check(cx);
                }
            }
        }
        let now = vl_services::store::now_unix().max(0) as u128;
        if now.saturating_sub(self.last_running_check) >= 2 {
            self.last_running_check = now;
            let now_running = self
                .ports
                .rows
                .iter()
                .filter(|row| row.installed && vl_services::install::is_running(&row.id))
                .map(|row| row.id.to_lowercase())
                .collect::<std::collections::HashSet<String>>();
            // A port that exited between two checks, or a stale "Running" phase, needs a reload
            // even when the set of live registry entries never changed.
            let stale_phase =
                self.ports.rows.iter().any(|row| {
                    row.phase == "Running" && !vl_services::install::is_running(&row.id)
                });
            if now_running != self.running_cache || stale_phase {
                self.running_cache = now_running;
                self.reload_ports();
                self.reload_play();
                self.reload_tools();
                cx.notify();
            }
        }
        let now_secs_value = now_secs();
        let before = self.activities.len();
        self.activities.retain(|activity| {
            activity.state == ActivityState::Running
                || activity.ended_at.unwrap_or(activity.started_at) > now_secs_value - 4.0
        });
        if self.activities.len() != before {
            changed = true;
            let keep: std::collections::HashSet<u64> =
                self.activities.iter().map(|activity| activity.id).collect();
            self.activity_keys.retain(|_, id| keep.contains(id));
            if self.activities.is_empty() {
                self.activity_expanded = false;
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub fn start_app_update_check(&mut self, cx: &mut Context<Self>) {
        if self.tasks.contains_key("bg:app-update") || self.tasks.contains_key("updates") {
            return;
        }
        let settings = self.snapshot.settings.clone();
        let update_result = self.update_result.clone();
        let task = "bg:app-update";
        self.tasks.insert(
            task.to_owned(),
            TaskView {
                label: "Checking for launcher updates".to_owned(),
                detail: "Checking the latest release…".to_owned(),
                percent: None,
            },
        );
        self.activity_start(task, "Checking for app update");
        let reporter = Reporter::new(self.tx.clone(), task, None);
        reporter.progress(None, "Checking the latest release…");
        cx.background_executor()
            .spawn(async move {
                let result = vl_services::updater::check_app_update(&settings);
                let message = match result {
                    Ok(info) if info.available => {
                        if let Ok(mut guard) = update_result.lock() {
                            *guard = Some(info.clone());
                        }
                        format!("ViceLauncher {} is available.", info.version)
                    }
                    Ok(_) => "ViceLauncher is up to date.".to_owned(),
                    Err(error) => vl_services::updater::unavailable_message(&error),
                };
                reporter.done(Ok(message), RefreshKind::None);
            })
            .detach();
        cx.notify();
    }

    pub fn start_app_update_download(
        &mut self,
        info: vl_services::updater::AppUpdateInfo,
        cx: &mut Context<Self>,
    ) {
        if self.tasks.contains_key("app-update") {
            return;
        }
        let settings = self.snapshot.settings.clone();
        let file_name = if info.asset_name.trim().is_empty() {
            "ViceLauncher-Setup.exe".to_owned()
        } else {
            info.asset_name.trim().to_owned()
        };
        let target = std::env::temp_dir().join(file_name);
        self.start_task(
            "app-update",
            format!("Downloading ViceLauncher {}", info.version),
            None,
            RefreshKind::Settings,
            cx,
            move |reporter| {
                let downloaded =
                    vl_services::updater::download_app_update(&info, &target, &settings, reporter)?;
                vl_services::updater::apply_and_restart(&downloaded)
            },
        );
    }

    pub fn apply_refresh(&mut self, refresh: RefreshKind) {
        match refresh {
            RefreshKind::None => {}
            RefreshKind::Ports => self.reload_ports(),
            RefreshKind::Mods => self.reload_mods(),
            RefreshKind::Saves => self.reload_save_manager(),
            RefreshKind::Sessions => self.reload_sessions(),
            RefreshKind::Play => {
                self.reload_play();
                self.reload_ports();
            }
            RefreshKind::Settings => {
                self.reload_settings();
                self.deps = vl_services::deps::check();
                self.reload_ports();
                self.reload_tools();
            }
            RefreshKind::All => {
                self.reload_everything();
                self.reload_tools();
            }
        }
        if self.tasks.is_empty() && self.dialog.is_some() && self.dialog_needs_focus {
            // rendered next frame; focus is applied there
        }
    }

    pub fn reload_settings(&mut self) {
        let root = self.snapshot.local_root.clone();
        self.snapshot.settings = vl_services::store::load_settings(&root);
        self.snapshot.settings_error = None;
        self.shell.theme_pref = {
            let theme = self.snapshot.settings.theme().trim();
            if theme.is_empty() {
                "dark".to_owned()
            } else {
                theme.to_owned()
            }
        };
        self.sync_settings_state();
    }

    pub fn reload_settings_and_all(&mut self) {
        self.reload_settings();
        self.reload_ports();
        self.reload_mods();
        self.reload_sessions();
        self.reload_play();
        self.reload_save_manager();
    }

    pub fn reload_everything(&mut self) {
        self.reload_settings_and_all();
    }

    pub fn reload_ports(&mut self) {
        self.ports = vl_services::ports::PortsSnapshot::load(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            &self.snapshot.catalog,
            self.snapshot.assets.as_ref(),
        );
    }

    pub fn reload_mods(&mut self) {
        self.mods = vl_services::mods::ModsSnapshot::load(
            &self.snapshot.local_root,
            self.snapshot.assets.as_ref(),
        );
    }

    pub fn reload_sessions(&mut self) {
        self.sessions = vl_services::sessions::SessionsSnapshot::load(&self.snapshot.local_root);
    }

    pub fn reload_play(&mut self) {
        self.play = vl_services::play::load(&self.snapshot.local_root);
    }

    pub fn reload_save_manager(&mut self) {
        if let Some(view) = &self.save_manager {
            let port_id = view.data.port_id.clone();
            self.open_save_manager(&port_id);
        }
    }

    pub fn reload_tools(&mut self) {
        let Some(tools) = &self.tools else { return };
        let port_id = tools.port_id.clone();
        let catalog = self.snapshot.catalog.clone();
        let Some(recipe) = vl_services::store::recipe_for_id(&catalog, &port_id) else {
            return;
        };
        let root = &self.snapshot.local_root;
        let settings = &self.snapshot.settings;
        let prefs = vl_services::store::load_prefs(root, settings, &port_id);
        let state = vl_services::store::load_state(root, settings, &port_id);
        let logs_dir = vl_services::store::logs_dir(root, settings, &port_id);
        let mut logs: Vec<String> = std::fs::read_dir(&logs_dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|entry| entry.path().is_file())
                    .filter_map(|entry| {
                        let modified = entry.metadata().ok()?.modified().ok()?;
                        Some((modified, entry.file_name().to_string_lossy().to_string()))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
            .map(|(time, name)| {
                let _ = time;
                name
            })
            .collect();
        logs.sort();
        let repo_override = settings
            .raw("repoOverrides")
            .and_then(|value| value.as_object())
            .and_then(|map| {
                map.iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(&port_id))
                    .and_then(|(_, value)| value.as_str())
            })
            .unwrap_or("")
            .to_owned();
        let planted = state.get("shadersPreparedFor").and_then(Value::as_str);
        let installed_ref = state
            .get("installedRef")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let shaders_prepared = planted.is_some_and(|value| {
            !value.trim().is_empty() && value.eq_ignore_ascii_case(&installed_ref)
        });
        let name = self
            .ports
            .find(&port_id)
            .map(|row| row.name.clone())
            .unwrap_or_else(|| port_id.clone());
        let _ = recipe;
        if let Some(tools) = self.tools.as_mut() {
            tools.port_name = name;
            tools.prefs = prefs;
            tools.logs = logs;
            tools.repo_override = repo_override;
            tools.installed_ref = installed_ref;
            tools.shaders_prepared = shaders_prepared;
            tools.running = vl_services::install::is_running(&port_id);
        }
    }

    pub fn set_setting(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let console_disabled = key == "showConsole" && value.as_bool() == Some(false);
        match vl_services::store::set_setting(&root, key, value) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.snapshot.settings_error = None;
                self.sync_settings_state();
                if console_disabled {
                    self.close_console_window(cx);
                }
                cx.notify();
            }
            Err(error) => {
                self.show_info("Could not save the setting", error.to_string());
                cx.notify();
            }
        }
    }

    pub fn toggle_setting(&mut self, key: &str, cx: &mut Context<Self>) {
        let current = self.snapshot.settings.boolean(key, false);
        self.set_setting(key, Value::Bool(!current), cx);
    }

    /// Keeps derived shell fields in step when settings change.
    pub fn sync_settings_state(&mut self) {
        self.shell.set_theme_pref(self.snapshot.settings.theme());
        if let Some(id) = self.snapshot.settings.favorite_port() {
            let _ = id;
        }
    }

    pub fn status_seq_next(&mut self) -> u64 {
        self.status_seq += 1;
        self.status_seq
    }

    pub fn set_status(&mut self, text: impl Into<String>, ok: bool, cx: &mut Context<Self>) {
        self.status_seq += 1;
        self.status_message = Some(StatusMessage {
            text: text.into(),
            ok,
            seq: self.status_seq,
        });
        cx.notify();
    }

    pub fn show_info(&mut self, title: impl Into<String>, body: impl Into<String>) {
        self.dialog = Some(DialogState::info(title, body));
        self.dialog_needs_focus = true;
    }

    pub fn open_dialog(
        &mut self,
        dialog: DialogState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut dialog = dialog;
        dialog.cursor = dialog
            .fields
            .get(dialog.active_field)
            .map(|field| field.value.chars().count())
            .unwrap_or(0);
        self.dialog = Some(dialog);
        self.dialog_needs_focus = true;
        window.focus(&self.input_focus, cx);
        cx.notify();
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        window.focus(&self.input_focus, cx);
        cx.notify();
    }

    /// Starts a background task; the closure runs off the UI thread with a progress reporter.
    pub fn start_task<F>(
        &mut self,
        task: &str,
        label: impl Into<String>,
        port: Option<&str>,
        refresh: RefreshKind,
        cx: &mut Context<Self>,
        work: F,
    ) where
        F: FnOnce(&Reporter) -> Result<String, String> + Send + 'static,
    {
        if self.tasks.contains_key(task) {
            return;
        }
        let label = label.into();
        self.activity_start(task, label.clone());
        self.tasks.insert(
            task.to_owned(),
            TaskView {
                label,
                detail: String::new(),
                percent: None,
            },
        );
        if let Some(port) = port {
            self.port_progress
                .insert(port.to_owned(), PortProgress::Indeterminate);
        }
        let reporter = Reporter::new(self.tx.clone(), task, port.map(str::to_owned));
        cx.background_executor()
            .spawn(async move {
                let done = reporter.clone();
                let result = work(&reporter);
                done.done(result, refresh);
            })
            .detach();
        cx.notify();
    }

    pub fn task_running(&self, task: &str) -> bool {
        self.tasks.contains_key(task)
    }

    pub fn spawn_port_update_checks(&mut self, cx: &mut Context<Self>) {
        if self.tasks.contains_key("bg:update-check") {
            return;
        }
        let rows: Vec<(String, String, String)> = self
            .ports
            .rows
            .iter()
            .filter(|row| row.installed)
            .filter(|row| {
                vl_services::store::recipe_for_id(&self.snapshot.catalog, &row.id).is_some()
            })
            .map(|row| (row.id.clone(), row.name.clone(), row.installed_ref.clone()))
            .collect();
        if rows.is_empty() {
            return;
        }
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let results = self.port_update_results.clone();
        self.tasks.insert(
            "bg:update-check".to_owned(),
            TaskView {
                label: "Checking for port updates".to_owned(),
                detail: "Checking installed ports…".to_owned(),
                percent: None,
            },
        );
        self.activity_start("bg:update-check", "Checking for port updates");
        let reporter = Reporter::new(self.tx.clone(), "bg:update-check", None);
        reporter.progress(None, "Checking installed ports…");
        cx.background_executor()
            .spawn(async move {
                let chunk = rows.len().div_ceil(4).max(1);
                let mut handles = Vec::new();
                for part in rows.chunks(chunk) {
                    let part = part.to_vec();
                    let settings = settings.clone();
                    let catalog = catalog.clone();
                    let results = results.clone();
                    handles.push(std::thread::spawn(move || {
                        let mut updates = 0usize;
                        let mut failed = 0usize;
                        let mut rate_error: Option<String> = None;
                        for (id, _name, installed_ref) in part {
                            match vl_services::updater::check_port_update(
                                &settings,
                                &catalog,
                                &id,
                                &installed_ref,
                            ) {
                                Ok(info) => {
                                    if info.update_available {
                                        updates += 1;
                                    }
                                    if let Ok(mut guard) = results.lock() {
                                        guard.insert(id.clone(), info);
                                    }
                                }
                                Err(error) => {
                                    failed += 1;
                                    if rate_error.is_none()
                                        && vl_services::net::is_rate_limit_error(&error)
                                    {
                                        rate_error = Some(error);
                                    }
                                }
                            }
                        }
                        (updates, failed, rate_error)
                    }));
                }
                let mut updates = 0usize;
                let mut failed = 0usize;
                let mut rate_error: Option<String> = None;
                for handle in handles {
                    let (u, f, r) = handle.join().unwrap_or((0, 0, None));
                    updates += u;
                    failed += f;
                    if rate_error.is_none() {
                        rate_error = r;
                    }
                }
                let (ok, message) = if let Some(rate) = rate_error {
                    if updates > 0 {
                        (
                            true,
                            format!(
                                "{updates} port update(s) available. {failed} could not be checked · {rate}"
                            ),
                        )
                    } else {
                        (
                            false,
                            format!("Could not check installed ports · {rate}"),
                        )
                    }
                } else if failed > 0 {
                    if updates > 0 {
                        (
                            true,
                            format!(
                                "{updates} port update(s) available. {failed} port(s) could not be checked."
                            ),
                        )
                    } else {
                        (
                            false,
                            format!("Could not check installed ports — {failed} port(s) failed."),
                        )
                    }
                } else if updates == 0 {
                    (true, "Installed ports are up to date.".to_owned())
                } else {
                    (true, format!("{updates} port update(s) available."))
                };
                reporter.done(
                    if ok { Ok(message) } else { Err(message) },
                    RefreshKind::None,
                );
            })
            .detach();
    }

    pub fn port_progress(&self, port_id: &str) -> Option<PortProgress> {
        self.port_progress
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(port_id))
            .map(|(_, value)| *value)
    }

    // ---- settings helpers that need a window/cx -------------------------------------------------

    pub fn pick_folder(&self, title: &str, start: Option<&str>) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(start) = start.filter(|text| !text.trim().is_empty()) {
            let path = std::path::Path::new(start);
            if path.is_dir() {
                dialog = dialog.set_directory(path);
            }
        }
        dialog.pick_folder()
    }

    pub fn pick_file(&self, title: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        for (name, extensions) in filters {
            dialog = dialog.add_filter((*name).to_owned(), extensions);
        }
        dialog.pick_file()
    }

    pub fn pick_save_file(&self, title: &str, default_name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(default_name)
            .save_file()
    }

    // ---- ports actions ---------------------------------------------------------------------------

    pub fn port_primary(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if vl_services::install::is_running(port_id) {
            self.stop_port(port_id, cx);
            return;
        }
        let Some(row) = self.ports.find(port_id).cloned() else {
            return;
        };
        if row.installed {
            self.launch_port(port_id, false, cx);
        } else if let Some(recipe) = row.recipe.clone() {
            self.install_port(port_id, &recipe, cx);
        } else {
            self.show_info(
                "No install recipe",
                format!("{} has no install recipe in this build.", row.name),
            );
            cx.notify();
        }
    }

    pub fn queued_install_position(&self, port_id: &str) -> Option<usize> {
        self.pending_installs
            .iter()
            .position(|pending| pending.port_id.eq_ignore_ascii_case(port_id))
            .map(|index| index + 1)
    }

    fn install_task_running(&self) -> bool {
        self.tasks
            .keys()
            .any(|task| task.starts_with("install:") || task == "bg:install-all")
    }

    pub fn is_install_busy(&self) -> bool {
        self.install_task_running() || !self.pending_installs.is_empty()
    }

    pub fn install_port(
        &mut self,
        port_id: &str,
        recipe: &vl_core::recipe::Recipe,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .ports
            .find(port_id)
            .map(|row| row.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| port_id.to_owned());
        if self.queued_install_position(port_id).is_some() {
            self.set_status(format!("{name} is already Waiting in Queue."), true, cx);
            return;
        }
        if self.is_install_busy() {
            self.pending_installs.push_back(PendingInstall {
                port_id: port_id.to_owned(),
                name: name.clone(),
                recipe: recipe.clone(),
            });
            self.set_status(format!("{name} is Waiting in Queue."), true, cx);
            cx.notify();
            return;
        }
        self.begin_install(port_id, recipe.clone(), name, cx);
    }

    fn begin_install(
        &mut self,
        port_id: &str,
        recipe: vl_core::recipe::Recipe,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let local_root = self.snapshot.local_root.clone();
        let assets = self.snapshot.assets.clone();
        let settings = self.snapshot.settings.clone();
        let id = port_id.to_owned();
        let task = format!("install:{port_id}");
        let label = format!("Installing {name}");
        self.start_task(
            &task,
            label,
            Some(port_id),
            RefreshKind::All,
            cx,
            move |reporter| {
                vl_services::install::install(
                    &local_root,
                    assets.as_ref(),
                    &settings,
                    &id,
                    &recipe,
                    reporter,
                )
            },
        );
    }

    pub fn start_next_queued_install(&mut self, cx: &mut Context<Self>) {
        if self.install_task_running() {
            return;
        }
        let ports = &self.ports;
        let Some(pending) = pop_next_pending(&mut self.pending_installs, |id| {
            ports.find(id).is_some_and(|row| row.installed)
        }) else {
            cx.notify();
            return;
        };
        self.begin_install(&pending.port_id, pending.recipe, pending.name, cx);
    }

    pub fn launch_port(&mut self, port_id: &str, without_mods: bool, cx: &mut Context<Self>) {
        self.launch_menu = None;
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let id = port_id.to_owned();
        let task = format!("launch:{port_id}");
        let name = self
            .ports
            .find(port_id)
            .map(|row| row.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| port_id.to_owned());
        let label = if without_mods {
            format!("Launching {name} without mods")
        } else {
            format!("Launching {name}")
        };
        // A launch can block while it waits for the port; run it on a background thread but
        // report completion with a Play refresh so the last-played card updates.
        self.start_task(&task, label, None, RefreshKind::All, cx, move |reporter| {
            vl_services::install::launch(
                &local_root,
                &settings,
                &catalog,
                &id,
                without_mods,
                reporter,
            )
        });
    }

    pub fn running_port_id(&self) -> Option<String> {
        self.ports
            .rows
            .iter()
            .find(|row| vl_services::install::is_running(&row.id) || row.phase == "Running")
            .map(|row| row.id.clone())
    }

    pub fn stop_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        match vl_services::install::stop(port_id) {
            Ok(message) => {
                self.running_cache.remove(&port_id.to_lowercase());
                self.set_status(message, true, cx);
                self.reload_ports();
                self.reload_play();
                self.reload_tools();
            }
            Err(error) => {
                self.show_info("Could not stop the port", error);
                cx.notify();
            }
        }
    }

    pub fn uninstall_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let id = port_id.to_owned();
        let task = format!("uninstall:{port_id}");
        let name = self
            .ports
            .find(port_id)
            .map(|row| row.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| port_id.to_owned());
        self.start_task(
            &task,
            format!("Uninstalling {name}"),
            Some(port_id),
            RefreshKind::All,
            cx,
            move |_reporter| vl_services::install::uninstall(&local_root, &settings, &id),
        );
    }

    pub fn handle_dropped_files(
        &mut self,
        paths: &gpui::ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = paths.paths();
        let Some(source) = files.first().cloned() else {
            return;
        };
        if !source.exists() {
            return;
        }
        let ext = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_lowercase();
        if let Some(view) = &self.save_manager {
            let port_id = view.data.port_id.clone();
            if source.is_file() && ext == "zip" {
                let default_name = source
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Imported save".to_owned());
                self.open_dialog(
                    DialogState::prompt(
                        "Import save",
                        format!("Import {}", source.display()),
                        &["Name", "Note"],
                        &[&default_name, ""],
                        "Import",
                        DialogAction::ImportSave {
                            port_id,
                            source: source.clone(),
                        },
                    ),
                    window,
                    cx,
                );
                return;
            }
            if source.is_dir() {
                self.open_dialog(
                    DialogState::prompt(
                        "Import save folder",
                        format!("Import {}", source.display()),
                        &["Name", "Note"],
                        &["Imported save", ""],
                        "Import",
                        DialogAction::ImportSave {
                            port_id,
                            source: source.clone(),
                        },
                    ),
                    window,
                    cx,
                );
                return;
            }
        }
        if matches!(ext.as_str(), "zip" | "dll" | "asi" | "luau") || source.is_dir() {
            let ports = {
                let mut list: Vec<(String, String)> = Vec::new();
                for row in &self.ports.rows {
                    if row.installed {
                        list.push((row.id.clone(), row.name.clone()));
                    }
                }
                for id in &self.mods.installed_ports {
                    if !list.iter().any(|(known, _)| known.eq_ignore_ascii_case(id)) {
                        list.push((id.clone(), id.clone()));
                    }
                }
                list
            };
            if ports.is_empty() {
                self.show_info(
                    "No installed port",
                    "Install a port first, then drop a mod zip or file onto the window.",
                );
                cx.notify();
                return;
            }
            let preferred = self
                .mods_chosen_port
                .clone()
                .filter(|id| ports.iter().any(|(port, _)| port.eq_ignore_ascii_case(id)))
                .unwrap_or_else(|| ports[0].0.clone());
            let list = ports
                .iter()
                .map(|(id, name)| format!("{id} ({name})"))
                .collect::<Vec<_>>()
                .join(", ");
            let default_name = source
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| "Custom mod".to_owned());
            self.open_dialog(
                DialogState::prompt(
                    "Add a mod file",
                    format!(
                        "Dropped {}. Pick the port it belongs to. Installed ports: {list}",
                        source
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ),
                    &["Port id", "Mod name"],
                    &[&preferred, &default_name],
                    "Add mod",
                    DialogAction::CustomModPick {
                        source: source.clone(),
                    },
                ),
                window,
                cx,
            );
            return;
        }
        self.set_status(format!("Dropped {}", source.display()), true, cx);
    }

    pub fn open_console(&mut self, cx: &mut Context<Self>) {
        if !self.snapshot.settings.boolean("showConsole", true) {
            self.show_info(
                "Console is disabled",
                "Turn on Enable the console window in Settings → General to open it.",
            );
            cx.notify();
            return;
        }
        let theme_pref = self.snapshot.settings.theme().to_owned();
        let system_dark = self.last_system_dark.get();
        #[cfg(target_os = "linux")]
        let window_icon = {
            let base = self
                .snapshot
                .assets
                .as_ref()
                .map(|layout| layout.root().to_path_buf())
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .and_then(|exe| exe.parent().map(PathBuf::from))
                })
                .unwrap_or_else(|| self.snapshot.local_root.clone());
            super::window_icon::load_window_icon(&base, false)
        };
        let bounds = Bounds::centered(None, size(px(1380.0), px(860.0)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(480.0), px(320.0))),
                app_id: Some(super::window_icon::APP_ID.to_owned()),
                #[cfg(target_os = "linux")]
                icon: window_icon,
                titlebar: Some(TitlebarOptions {
                    title: Some("Console".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    super::console_window::ConsoleView::new(theme_pref.clone(), system_dark, cx)
                });
                let weak = view.downgrade();
                window.on_window_should_close(&*cx, move |_window, cx| {
                    weak.update(cx, |view, cx| view.allow_close(cx))
                        .unwrap_or(true)
                });
                view
            },
        );
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = opening.await {
                let _ = this.update(cx, |app, _| app.console_window = Some(handle));
            }
        })
        .detach();
    }

    pub fn close_console_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.console_window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    pub fn refresh_deps(&mut self, cx: &mut Context<Self>) {
        self.deps = vl_services::deps::check();
        let ok = self.deps.iter().filter(|item| item.ok).count();
        self.set_status(
            format!("Dependencies checked: {ok}/{} ready", self.deps.len()),
            true,
            cx,
        );
    }

    pub fn install_dep(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let task = format!("dep:{id}");
        self.start_task(
            &task,
            format!("Installing {name}"),
            None,
            RefreshKind::Settings,
            cx,
            move |reporter| vl_services::deps::install(&id, reporter),
        );
    }

    pub fn refresh_ports_live(&mut self, force: bool, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let assets = self.snapshot.assets.clone();
        self.start_task(
            "bg:ports-refresh",
            if force {
                "Refreshing ports"
            } else {
                "Loading ports"
            },
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                vl_services::catalogue_sync::refresh_ports_cached(
                    &local_root,
                    &settings,
                    assets.as_ref(),
                    reporter,
                    force,
                )
            },
        );
    }

    pub fn refresh_play_live(&mut self, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        if self.tasks.contains_key("bg:play-refresh") {
            return;
        }
        self.start_task(
            "bg:play-refresh",
            "Refreshing the board",
            None,
            RefreshKind::Play,
            cx,
            move |reporter| vl_services::board::refresh_play(&local_root, &settings, reporter),
        );
    }

    pub fn install_all_ports(&mut self, update_only: bool, cx: &mut Context<Self>) {
        if self.tasks.contains_key("bg:install-all") {
            return;
        }
        let catalog = self.snapshot.catalog.clone();
        let rows = self.ports.rows.clone();
        let settings = self.snapshot.settings.clone();
        let local_root = self.snapshot.local_root.clone();
        let assets = self.snapshot.assets.clone();
        let task = "bg:install-all";
        let label = if update_only {
            "Updating installed ports"
        } else {
            "Installing all ports"
        };
        let paused = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let skip = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.install_queue = Some(InstallQueueState {
            paused: paused.clone(),
            skip: skip.clone(),
            stop: stop.clone(),
            label: label.to_owned(),
        });
        self.tasks.insert(
            task.to_owned(),
            TaskView {
                label: label.to_owned(),
                detail: "Preparing the queue…".to_owned(),
                percent: None,
            },
        );
        let reporter = Reporter::new(self.tx.clone(), task, None);
        reporter.progress(None, "Preparing the queue…");
        cx.background_executor()
            .spawn(async move {
                use std::sync::atomic::Ordering;
                let mut done_count = 0usize;
                let mut failed = 0usize;
                let mut skipped = 0usize;
                for row in rows {
                    let Some(recipe) = vl_services::store::recipe_for_id(&catalog, &row.id) else {
                        continue;
                    };
                    if update_only {
                        if !row.installed {
                            continue;
                        }
                        let info = vl_services::updater::check_port_update(
                            &settings,
                            &catalog,
                            &row.id,
                            &row.installed_ref,
                        );
                        match info {
                            Ok(info) if info.update_available => {}
                            Ok(_) => continue,
                            Err(_) => continue,
                        }
                    } else if row.installed {
                        continue;
                    }
                    loop {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        if !paused.load(Ordering::SeqCst) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if skip.swap(false, Ordering::SeqCst) {
                        skipped += 1;
                        continue;
                    }
                    let verb = if update_only { "update" } else { "install" };
                    let child = reporter.child(format!("{verb}:{}", row.id), Some(row.id.clone()));
                    let result = vl_services::install::install(
                        &local_root,
                        assets.as_ref(),
                        &settings,
                        &row.id,
                        &recipe,
                        &child,
                    );
                    let ok = result.is_ok();
                    child.clone().done(result, RefreshKind::Ports);
                    if ok {
                        done_count += 1;
                    } else {
                        failed += 1;
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
                let message = if stop.load(Ordering::SeqCst) {
                    format!("Queue stopped: {done_count} done, {failed} failed, {skipped} skipped")
                } else if failed > 0 {
                    format!("{done_count} done, {failed} failed, {skipped} skipped")
                } else if done_count == 0 && skipped == 0 {
                    "Nothing to do".to_owned()
                } else {
                    format!("{done_count} port(s) finished")
                };
                reporter.done(Ok(message), RefreshKind::All);
            })
            .detach();
        cx.notify();
    }

    pub fn dismiss_notice(
        &mut self,
        port_id: &str,
        notice: &vl_services::ports::Notice,
        cx: &mut Context<Self>,
    ) {
        let local_root = self.snapshot.local_root.clone();
        let port_id = port_id.to_owned();
        let notice = notice.clone();
        match vl_services::catalogue_sync::dismiss_notice(&local_root, &port_id, &notice) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.reload_ports();
                cx.notify();
            }
            Err(error) => {
                self.show_info("Could not dismiss the notice", error);
                cx.notify();
            }
        }
    }

    pub fn visible_ports(&self) -> Vec<&vl_services::ports::PortRow> {
        let query = self.ports_search.trim().to_lowercase();
        let windows = cfg!(target_os = "windows");
        let mut rows: Vec<&vl_services::ports::PortRow> = self
            .ports
            .rows
            .iter()
            .filter(|row| {
                if !self.ports_show_incompatible
                    && !row.installed
                    && !vl_services::score::supported_here(row, &self.ports.rig, windows)
                {
                    return false;
                }
                match self.ports_filter {
                    PortsFilter::All => true,
                    PortsFilter::Installed => row.installed,
                    PortsFilter::Update => self
                        .port_updates
                        .get(&row.id)
                        .is_some_and(|info| info.update_available),
                    PortsFilter::Custom => row.recipe.is_none(),
                }
            })
            .filter(|row| {
                query.is_empty()
                    || row.name.to_lowercase().contains(&query)
                    || row.id.to_lowercase().contains(&query)
                    || row.repo.to_lowercase().contains(&query)
                    || row.approach.to_lowercase().contains(&query)
            })
            .collect();
        match self.ports_sort {
            PortsSort::Fit => rows.sort_by(|a, b| {
                b.score
                    .unwrap_or(-1)
                    .cmp(&a.score.unwrap_or(-1))
                    .then_with(|| {
                        b.percent
                            .partial_cmp(&a.percent)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
            PortsSort::Speed => rows.sort_by(|a, b| {
                b.fps
                    .partial_cmp(&a.fps)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
            PortsSort::Graphics => rows.sort_by(|a, b| {
                b.render
                    .partial_cmp(&a.render)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
            PortsSort::Progress => rows.sort_by(|a, b| {
                b.percent
                    .partial_cmp(&a.percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
            PortsSort::Reviews => rows.sort_by(|a, b| {
                b.verified
                    .cmp(&a.verified)
                    .then_with(|| {
                        b.manual_score
                            .unwrap_or(0.0)
                            .partial_cmp(&a.manual_score.unwrap_or(0.0))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
        }
        rows
    }

    pub fn option_value(&self, port_id: &str, key: &str, default: &str) -> String {
        let options = vl_services::store::load_options(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
        );
        if let Some(value) = options
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .and_then(|(_, value)| value.as_str())
        {
            return value.to_owned();
        }
        let _ = port_id;
        default.to_owned()
    }

    pub fn set_port_option(
        &mut self,
        port_id: &str,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut options = vl_services::store::load_options(&root, &settings, port_id);
        options.retain(|name, _| !name.eq_ignore_ascii_case(key));
        options.insert(key.to_owned(), Value::String(value.to_owned()));
        match vl_services::store::save_options(&root, &settings, port_id, &options) {
            Ok(()) => {
                self.set_status(format!("Option {key} saved"), true, cx);
                cx.notify();
            }
            Err(error) => {
                self.show_info("Could not save the option", error.to_string());
                cx.notify();
            }
        }
    }

    pub fn set_launch_option_enabled(
        &mut self,
        port_id: &str,
        key: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut options = vl_services::store::load_options(&root, &settings, port_id);
        options.retain(|name, _| !name.eq_ignore_ascii_case(key));
        options.insert(
            key.to_owned(),
            Value::String(if enabled { "1" } else { "0" }.to_owned()),
        );
        if !enabled {
            let value_key = format!("{key}:value");
            options.retain(|name, _| !name.eq_ignore_ascii_case(&value_key));
        }
        if let Err(error) = vl_services::store::save_options(&root, &settings, port_id, &options) {
            self.show_info("Could not save the option", error.to_string());
        }
        self.clear_active_preset(port_id);
        cx.notify();
    }

    pub fn set_launch_option_value(
        &mut self,
        port_id: &str,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut options = vl_services::store::load_options(&root, &settings, port_id);
        options.retain(|name, _| {
            !name.eq_ignore_ascii_case(key) && !name.eq_ignore_ascii_case(&format!("{key}:value"))
        });
        options.insert(key.to_owned(), Value::String("1".to_owned()));
        options.insert(
            format!("{key}:value"),
            Value::String(value.trim().to_owned()),
        );
        if let Err(error) = vl_services::store::save_options(&root, &settings, port_id, &options) {
            self.show_info("Could not save the option", error.to_string());
        }
        self.clear_active_preset(port_id);
        cx.notify();
    }

    pub fn clear_launch_option(&mut self, port_id: &str, key: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut options = vl_services::store::load_options(&root, &settings, port_id);
        let value_key = format!("{key}:value");
        options.retain(|name, _| {
            !name.eq_ignore_ascii_case(key) && !name.eq_ignore_ascii_case(&value_key)
        });
        if let Err(error) = vl_services::store::save_options(&root, &settings, port_id, &options) {
            self.show_info("Could not reset the option", error.to_string());
        }
        self.clear_active_preset(port_id);
        cx.notify();
    }

    fn clear_active_preset(&mut self, port_id: &str) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut prefs = vl_services::store::load_prefs(&root, &settings, port_id);
        if !prefs.active_preset.is_empty() {
            prefs.active_preset.clear();
            let _ = vl_services::store::save_prefs(&root, &settings, port_id, &prefs);
        }
    }

    pub fn save_launch_options(
        &mut self,
        port_id: &str,
        options_map: &std::collections::BTreeMap<String, String>,
        clear_active_preset: bool,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut map = serde_json::Map::new();
        for (key, value) in options_map {
            map.insert(key.clone(), Value::String(value.clone()));
        }
        if let Err(error) = vl_services::store::save_options(&root, &settings, port_id, &map) {
            self.show_info("Could not save the options", error.to_string());
            cx.notify();
            return;
        }
        if clear_active_preset {
            let mut prefs = vl_services::store::load_prefs(&root, &settings, port_id);
            if !prefs.active_preset.is_empty() {
                prefs.active_preset.clear();
                let _ = vl_services::store::save_prefs(&root, &settings, port_id, &prefs);
            }
        }
        cx.notify();
    }

    pub fn apply_recommended_options(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
        else {
            self.show_info("No recipe", "This port has no install recipe.");
            cx.notify();
            return;
        };
        let rig = self.ports.rig.clone();
        let recommendation = vl_services::option_menu::recommended_for(&recipe, &rig);
        self.save_launch_options(port_id, &recommendation.options, true, cx);
        let gpu = if rig.gpu_name.trim().is_empty() {
            "your hardware".to_owned()
        } else {
            rig.gpu_name.clone()
        };
        self.set_status(format!("Recommended options applied for {gpu}."), true, cx);
    }

    pub fn reset_launch_options(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let empty = std::collections::BTreeMap::new();
        self.save_launch_options(port_id, &empty, true, cx);
        self.set_status("Launch options reset to the recipe defaults.", true, cx);
    }

    pub fn activate_launch_preset(&mut self, port_id: &str, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut prefs = vl_services::store::load_prefs(&root, &settings, port_id);
        let was_active = prefs.active_preset.eq_ignore_ascii_case(name);
        let next_active = if was_active { "" } else { name };
        // Every profile replaces the whole option set: a profile without an option
        // snapshot (Default, shipped presets) falls back to the recipe defaults.
        let preset_options = prefs
            .presets
            .iter()
            .find(|preset| {
                preset
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|preset_name| preset_name.eq_ignore_ascii_case(name))
            })
            .and_then(|preset| preset.get("options"))
            .and_then(Value::as_object)
            .cloned();
        let mut map = serde_json::Map::new();
        if !was_active && let Some(options) = preset_options {
            for (key, value) in options {
                if let Some(text) = value.as_str() {
                    map.insert(key, Value::String(text.to_owned()));
                } else {
                    map.insert(key, value.clone());
                }
            }
        }
        let _ = vl_services::store::save_options(&root, &settings, port_id, &map);
        prefs.active_preset = next_active.to_owned();
        let _ = vl_services::store::save_prefs(&root, &settings, port_id, &prefs);
        self.set_status(
            if next_active.is_empty() {
                "Preset cleared.".to_owned()
            } else {
                format!("Preset {next_active} active.")
            },
            true,
            cx,
        );
        cx.notify();
    }

    pub fn save_option_preset(&mut self, port_id: &str, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut prefs = vl_services::store::load_prefs(&root, &settings, port_id);
        let current = vl_services::store::load_options(&root, &settings, port_id);
        let options_value = Value::Object(
            current
                .iter()
                .filter_map(|(key, value)| match value {
                    Value::String(text) => Some((key.clone(), Value::String(text.clone()))),
                    Value::Bool(flag) => Some((
                        key.clone(),
                        Value::String(if *flag { "1" } else { "0" }.to_owned()),
                    )),
                    Value::Number(number) => Some((key.clone(), Value::String(number.to_string()))),
                    _ => None,
                })
                .collect(),
        );
        let mut replaced = false;
        for preset in prefs.presets.iter_mut() {
            if preset
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|existing| existing.eq_ignore_ascii_case(name))
            {
                if let Some(object) = preset.as_object_mut() {
                    object.insert("options".to_owned(), options_value.clone());
                    if !object.contains_key("args") {
                        object.insert("args".to_owned(), Value::String(String::new()));
                    }
                    if !object.contains_key("env") {
                        object.insert("env".to_owned(), Value::Object(serde_json::Map::new()));
                    }
                }
                replaced = true;
                break;
            }
        }
        if !replaced {
            prefs.presets.push(json!({
                "name": name,
                "args": "",
                "env": {},
                "options": options_value,
            }));
        }
        prefs.active_preset = name.to_owned();
        match vl_services::store::save_prefs(&root, &settings, port_id, &prefs) {
            Ok(()) => {
                self.set_status(format!("Preset {name} saved"), true, cx);
            }
            Err(error) => {
                self.show_info("Could not save the preset", error.to_string());
            }
        }
        cx.notify();
    }

    pub fn copy_port_log(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let dir = vl_services::store::logs_dir(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
        );
        let latest = std::fs::read_dir(&dir).ok().and_then(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| {
                    let modified = entry.metadata().ok()?.modified().ok()?;
                    Some((modified, entry.path()))
                })
                .max_by_key(|(time, _)| *time)
                .map(|(_, path)| path)
        });
        let Some(path) = latest else {
            self.show_info("No log yet", "This port has no log file yet.");
            cx.notify();
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let tail: String = {
                    let mut start = text.len().saturating_sub(8000);
                    while start < text.len() && !text.is_char_boundary(start) {
                        start += 1;
                    }
                    text[start..].to_owned()
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(tail));
                self.set_status(
                    format!(
                        "Copied the latest log to the clipboard ({})",
                        path.display()
                    ),
                    true,
                    cx,
                );
                cx.notify();
            }
            Err(error) => {
                self.show_info("Could not read the log", error.to_string());
                cx.notify();
            }
        }
    }

    pub fn toggle_pin(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let pinned = self
            .snapshot
            .settings
            .favorite_port()
            .is_some_and(|id| id.eq_ignore_ascii_case(port_id));
        let value = if pinned {
            Value::Null
        } else {
            Value::String(port_id.to_owned())
        };
        self.set_setting("favoritePort", value, cx);
        let msg = if pinned {
            format!("{port_id} unpinned")
        } else {
            format!("{port_id} pinned to Play")
        };
        self.set_status(msg, true, cx);
    }

    pub fn open_repo(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.ports.find(port_id) else {
            return;
        };
        let overridden = self
            .snapshot
            .settings
            .raw("repoOverrides")
            .and_then(|value| value.as_object())
            .and_then(|map| {
                map.iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(port_id))
                    .and_then(|(_, value)| value.as_str())
                    .map(str::to_owned)
            })
            .filter(|text| !text.trim().is_empty());
        let repo = overridden
            .unwrap_or_else(|| row.repo.clone())
            .trim()
            .to_owned();
        let recipe_home = row
            .recipe
            .as_ref()
            .map(|recipe| recipe.homepage.trim().to_owned())
            .unwrap_or_default();
        let url = if repo.starts_with("http://") || repo.starts_with("https://") {
            repo
        } else if !repo.is_empty() {
            format!("https://github.com/{repo}")
        } else if !recipe_home.is_empty() {
            recipe_home
        } else {
            self.show_info(
                "No repository link",
                "This port has no repository link yet.",
            );
            cx.notify();
            return;
        };
        match vl_platform::open_url(&url) {
            Ok(()) => self.set_status(format!("Opened {url}"), true, cx),
            Err(error) => {
                self.show_info("Could not open the link", error);
                cx.notify();
            }
        }
    }

    pub fn open_desktop_shortcut(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let Some(row) = self.ports.find(port_id).cloned() else {
            return;
        };
        let state = vl_services::store::load_state(&local_root, &settings, port_id);
        let exe = state
            .get("exe")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(PathBuf::from);
        let Some(exe) = exe else {
            self.show_info(
                "Not installed yet",
                "Install the port first; the shortcut points at the installed program.",
            );
            cx.notify();
            return;
        };
        let work_dir = state
            .get("workDir")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| vl_services::store::port_dir(&local_root, &settings, port_id));
        match vl_platform::create_desktop_shortcut(&row.name, &exe, "", &work_dir) {
            Ok(path) => self.set_status(format!("Shortcut saved to {}", path.display()), true, cx),
            Err(error) => {
                self.show_info("Could not create the shortcut", error);
                cx.notify();
            }
        }
    }

    pub fn open_port_folder(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        match vl_services::install::open_port_folder(&local_root, &settings, port_id) {
            Ok(path) => self.set_status(format!("Opened {path}"), true, cx),
            Err(error) => {
                self.show_info("Could not open the folder", error);
                cx.notify();
            }
        }
    }

    pub fn scan_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let id = port_id.to_owned();
        let task = format!("scan:{port_id}");
        self.start_task(&task, format!("Scanning {port_id}"), None, RefreshKind::None, cx, move |reporter| {
            let dir = vl_services::store::port_dir(&local_root, &settings, &id);
            if !dir.exists() {
                return Err("Install the port first.".to_owned());
            }
            reporter.progress(None, "Running Microsoft Defender scan");
            #[cfg(target_os = "windows")]
            {
                let script = "$ErrorActionPreference='Stop'; Start-MpScan -ScanType CustomScan -ScanPath $env:VL_SCAN_PATH; 'Scan finished'";
                let output = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", script])
                    .env("VL_SCAN_PATH", &dir)
                    .output()
                    .map_err(|error| format!("could not start Windows Defender: {error}"))?;
                if output.status.success() {
                    Ok("Windows Defender scan finished with no threats found.".to_owned())
                } else {
                    let text = String::from_utf8_lossy(&output.stderr);
                    Err(format!("Defender scan failed: {}", text.trim()))
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = dir;
                Err("Windows Defender is only available on Windows.".to_owned())
            }
        });
    }

    pub fn check_port_update_action(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let installed_ref = self
            .ports
            .find(port_id)
            .map(|row| row.installed_ref.clone())
            .unwrap_or_default();
        let id = port_id.to_owned();
        let task = format!("update-check:{port_id}");
        let results = self.port_update_results.clone();
        self.start_task(
            &task,
            format!("Checking releases for {port_id}"),
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                reporter.progress(None, "Reading releases");
                let info = vl_services::updater::check_port_update(
                    &settings,
                    &catalog,
                    &id,
                    &installed_ref,
                )?;
                let text = if info.update_available {
                    format!("New release available: {}", info.latest)
                } else if !info.latest.is_empty() {
                    format!(
                        "Up to date ({}). Latest release: {}",
                        installed_ref, info.latest
                    )
                } else {
                    "No release information for this port.".to_owned()
                };
                if let Ok(mut guard) = results.lock() {
                    guard.insert(id.clone(), info);
                }
                Ok(text)
            },
        );
    }

    // ---- mods actions ----------------------------------------------------------------------------

    pub fn refresh_mods_live(&mut self, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let assets = self.snapshot.assets.clone();
        self.start_task(
            "mods-refresh",
            "Refreshing mods",
            None,
            RefreshKind::Mods,
            cx,
            move |reporter| {
                vl_services::mods_actions::refresh_catalogue(
                    &local_root,
                    assets.as_ref(),
                    &settings,
                    reporter,
                )
            },
        );
    }

    pub fn install_mod_action(&mut self, mod_id: &str, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let assets = self.snapshot.assets.clone();
        let mod_id = mod_id.to_owned();
        let port_id = port_id.to_owned();
        let task = format!("mod-install:{mod_id}:{port_id}");
        self.start_task(
            &task,
            format!("Adding mod to {port_id}"),
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                vl_services::mods_actions::install(
                    &local_root,
                    &settings,
                    assets.as_ref(),
                    &port_id,
                    &mod_id,
                    reporter,
                )
            },
        );
    }

    pub fn remove_mod_action(&mut self, mod_id: &str, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mod_id = mod_id.to_owned();
        let port_id = port_id.to_owned();
        let task = format!("mod-remove:{mod_id}:{port_id}");
        self.start_task(
            &task,
            format!("Removing mod from {port_id}"),
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                vl_services::mods_actions::remove(
                    &local_root,
                    &settings,
                    &port_id,
                    &mod_id,
                    reporter,
                )
            },
        );
    }

    pub fn verify_mod_action(&mut self, mod_id: &str, port_id: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mod_id = mod_id.to_owned();
        let port_id = port_id.to_owned();
        match vl_services::mods_actions::verify(&root, &settings, &port_id, &mod_id) {
            Ok(message) => {
                self.set_status(message.clone(), true, cx);
                self.show_info(format!("Verify {mod_id} on {port_id}"), message);
                cx.notify();
            }
            Err(error) => {
                self.show_info("Mod check failed", error);
                cx.notify();
            }
        }
    }

    pub fn install_custom_mod_action(
        &mut self,
        port_id: &str,
        source: PathBuf,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let assets = self.snapshot.assets.clone();
        let port_id = port_id.to_owned();
        let name = name.to_owned();
        let task = format!("mod-custom:{port_id}");
        self.start_task(
            &task,
            format!("Adding custom mod to {port_id}"),
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                vl_services::mods_actions::install_custom(
                    &local_root,
                    &settings,
                    assets.as_ref(),
                    &port_id,
                    &source,
                    &name,
                    reporter,
                )
            },
        );
    }

    // ---- save manager actions --------------------------------------------------------------------

    pub fn with_save_manager_port<F>(&self, f: F)
    where
        F: FnOnce(&str),
    {
        if let Some(view) = &self.save_manager {
            f(&view.data.port_id);
        }
    }

    pub fn capture_save_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        let default_name = format!("Save {}", view.data.slots.len() + 1);
        self.open_dialog(
            DialogState::prompt(
                "Save current",
                "Give this save a name and an optional note. The port's save folder is zipped into your saves library.",
                &["Name", "Note"],
                &[&default_name, ""],
                "Save",
                DialogAction::CaptureSave { port_id },
            ),
            window,
            cx,
        );
    }

    pub fn import_save_zip_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        let Some(source) = self.pick_file("Import a save zip", &[("Save zip", &["zip"])]) else {
            return;
        };
        if source.is_file() {
            self.open_dialog(
                DialogState::prompt(
                    "Import save",
                    format!(
                        "Import {}",
                        source.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    &["Name", "Note"],
                    &["Imported save", ""],
                    "Import",
                    DialogAction::ImportSave { port_id, source },
                ),
                window,
                cx,
            );
        }
    }

    pub fn import_save_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        let Some(source) = self.pick_folder("Import a save folder", None) else {
            return;
        };
        self.open_dialog(
            DialogState::prompt(
                "Import save folder",
                format!("Import {}", source.display()),
                &["Name", "Note"],
                &["Imported save", ""],
                "Import",
                DialogAction::ImportSave { port_id, source },
            ),
            window,
            cx,
        );
    }

    pub fn change_save_folder_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        let catalog = self.snapshot.catalog.clone();
        let current = vl_services::saves_ops::save_dir(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            &catalog,
            &port_id,
        );
        let start = current.to_string_lossy().to_string();
        let Some(folder) = self.pick_folder("Choose the port's save folder", Some(&start)) else {
            return;
        };
        let root = self.snapshot.local_root.clone();
        match vl_services::saves_ops::set_save_folder(
            &root,
            &catalog,
            &port_id,
            Some(&folder.to_string_lossy()),
        ) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.reload_save_manager();
                self.set_status(format!("Save folder set to {}", folder.display()), true, cx);
            }
            Err(error) => {
                self.show_info("Could not change the save folder", error);
                cx.notify();
            }
        }
    }

    pub fn use_recipe_save_folder(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        let catalog = self.snapshot.catalog.clone();
        let root = self.snapshot.local_root.clone();
        match vl_services::saves_ops::set_save_folder(&root, &catalog, &port_id, None) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.reload_save_manager();
                self.set_status("Using the recipe's save folder", true, cx);
            }
            Err(error) => {
                self.show_info("Could not reset the save folder", error);
                cx.notify();
            }
        }
    }

    pub fn apply_save_slot(
        &mut self,
        port_id: &str,
        slot: &str,
        auto: bool,
        cx: &mut Context<Self>,
    ) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let assets = self.snapshot.assets.clone();
        let port_id = port_id.to_owned();
        let slot = slot.to_owned();
        let task = format!("save-apply:{port_id}");
        self.start_task(
            &task,
            "Restoring save",
            None,
            RefreshKind::Saves,
            cx,
            move |reporter| {
                if auto {
                    vl_services::saves_ops::apply_auto(
                        &local_root,
                        &settings,
                        &catalog,
                        &port_id,
                        &slot,
                        reporter,
                    )
                } else {
                    let _ = &assets;
                    vl_services::saves_ops::apply_slot(
                        &local_root,
                        &settings,
                        &catalog,
                        &port_id,
                        &slot,
                        reporter,
                    )
                }
            },
        );
    }

    pub fn export_save_slot(
        &mut self,
        port_id: &str,
        slot: &str,
        auto: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.pick_save_file("Export save", &format!("{slot}.zip")) else {
            return;
        };
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let result = if auto {
            vl_services::saves_ops::export_auto(&root, &settings, port_id, slot, &target)
        } else {
            vl_services::saves_ops::export_slot(&root, &settings, &catalog, port_id, slot, &target)
        };
        match result {
            Ok(message) => self.set_status(message, true, cx),
            Err(error) => {
                self.show_info("Could not export the save", error);
                cx.notify();
            }
        }
    }

    pub fn delete_save_slot_action(
        &mut self,
        port_id: &str,
        slot: &str,
        auto: bool,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let result = if auto {
            vl_services::saves_ops::delete_auto(&root, &settings, port_id, slot)
        } else {
            vl_services::saves_ops::delete_slot(&root, &settings, &catalog, port_id, slot)
        };
        match result {
            Ok(message) => {
                self.reload_save_manager();
                self.set_status(message, true, cx);
            }
            Err(error) => {
                self.show_info("Could not delete the save", error);
                cx.notify();
            }
        }
    }

    pub fn add_premade_slot(&mut self, port_id: &str, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let assets = self.snapshot.assets.clone();
        match vl_services::saves_ops::add_premade(
            &root,
            &settings,
            &catalog,
            assets.as_ref(),
            port_id,
            name,
        ) {
            Ok(message) => {
                self.reload_save_manager();
                self.set_status(message, true, cx);
            }
            Err(error) => {
                self.show_info("Could not add the save", error);
                cx.notify();
            }
        }
    }

    pub fn add_other_slot(
        &mut self,
        port_id: &str,
        other_port: &str,
        slot: &str,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        match vl_services::saves_ops::add_other(
            &root, &settings, &catalog, port_id, other_port, slot,
        ) {
            Ok(message) => {
                self.reload_save_manager();
                self.set_status(message, true, cx);
            }
            Err(error) => {
                self.show_info("Could not copy the save", error);
                cx.notify();
            }
        }
    }

    // ---- tools -----------------------------------------------------------------------------------

    pub fn open_tools(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let name = self
            .ports
            .find(port_id)
            .map(|row| row.name.clone())
            .unwrap_or_else(|| port_id.to_owned());
        let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
        else {
            self.show_info(
                "No install recipe",
                "This port has no tools without a recipe.",
            );
            cx.notify();
            return;
        };
        let _ = recipe;
        self.tools = Some(ToolsView {
            port_id: port_id.to_owned(),
            port_name: name,
            ..Default::default()
        });
        self.reload_tools();
        cx.notify();
    }

    pub fn tools_action<F>(
        &mut self,
        label: &str,
        refresh: RefreshKind,
        cx: &mut Context<Self>,
        work: F,
    ) where
        F: FnOnce(&Reporter) -> Result<String, String> + Send + 'static,
    {
        self.start_task("tools", label, None, refresh, cx, work);
    }

    // ---- play / sessions / updates ---------------------------------------------------------------

    pub fn session_ports(&self) -> Vec<(String, String)> {
        let mut ports: Vec<(String, String)> = Vec::new();
        for report in &self.sessions.reports {
            let id = if report.port_id.trim().is_empty() {
                report.port_name.trim().to_owned()
            } else {
                report.port_id.trim().to_owned()
            };
            if id.is_empty()
                || ports
                    .iter()
                    .any(|(known, _)| known.eq_ignore_ascii_case(&id))
            {
                continue;
            }
            let name = if report.port_name.trim().is_empty() {
                id.clone()
            } else {
                report.port_name.trim().to_owned()
            };
            ports.push((id, name));
        }
        ports.sort_by_key(|(_, name)| name.to_lowercase());
        ports
    }

    pub fn visible_sessions(&self) -> Vec<vl_services::sessions::SessionReport> {
        let now = vl_services::store::now_unix() as f64;
        let window = match self.sessions_filter_range {
            1 => Some(7.0 * 86400.0),
            2 => Some(30.0 * 86400.0),
            _ => None,
        };
        let mut reports: Vec<vl_services::sessions::SessionReport> = self
            .sessions
            .reports
            .iter()
            .filter(|report| match self.sessions_filter_port.as_deref() {
                Some(port) => {
                    report.port_id.eq_ignore_ascii_case(port)
                        || report.port_name.eq_ignore_ascii_case(port)
                }
                None => true,
            })
            .filter(|report| match window {
                Some(seconds) if report.started > 0.0 => now - report.started <= seconds,
                _ => true,
            })
            .cloned()
            .collect();
        match self.sessions_sort {
            1 => reports.sort_by(|a, b| {
                a.started
                    .partial_cmp(&b.started)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            2 => reports.sort_by(|a, b| {
                b.avg_fps
                    .partial_cmp(&a.avg_fps)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            3 => reports.sort_by(|a, b| {
                b.seconds
                    .partial_cmp(&a.seconds)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            _ => reports.sort_by(|a, b| {
                b.started
                    .partial_cmp(&a.started)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }
        reports
    }

    pub fn share_session_action(
        &mut self,
        report: &vl_services::sessions::SessionReport,
        cx: &mut Context<Self>,
    ) {
        let share_on = self
            .snapshot
            .settings
            .raw("shareData")
            .and_then(Value::as_bool)
            == Some(true);
        if !share_on {
            self.show_info(
                "Sharing is off",
                "Turn on “Share anonymous counts and reviews with the Vice Board” in Settings → General before sharing a session.",
            );
            cx.notify();
            return;
        }
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let report = report.clone();
        let task = format!("share:{}", report.key);
        self.start_task(
            &task,
            "Sharing the session",
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                reporter.progress(None, "Sending the report");
                let shots: Vec<vl_services::board::SessionShot> = report
                    .shots
                    .iter()
                    .take(5)
                    .enumerate()
                    .map(|(index, path)| {
                        let resolved = if std::path::Path::new(path).is_absolute() {
                            PathBuf::from(path)
                        } else {
                            local_root.join(path)
                        };
                        vl_services::board::SessionShot {
                            path: resolved.to_string_lossy().to_string(),
                            at: report.shot_seconds.get(index).copied().unwrap_or(0.0),
                        }
                    })
                    .filter(|shot| std::path::Path::new(&shot.path).is_file())
                    .collect();
                vl_services::board::share_session(&local_root, &settings, &report, &shots)
            },
        );
    }

    pub fn submit_review_action(
        &mut self,
        port_id: &str,
        stars: i64,
        build: &str,
        cx: &mut Context<Self>,
    ) {
        let share_on = self
            .snapshot
            .settings
            .raw("shareData")
            .and_then(Value::as_bool)
            == Some(true);
        if !share_on {
            self.show_info(
                "Sharing is off",
                "Turn on sharing in Settings → General before sending a review to the Vice Board.",
            );
            cx.notify();
            return;
        }
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let port_id = port_id.to_owned();
        let build = build.to_owned();
        let task = format!("review:{port_id}");
        self.start_task(
            &task,
            format!("Sending review for {port_id}"),
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                reporter.progress(None, "Sending the review");
                let request = vl_services::board::ReviewRequest {
                    port: port_id.clone(),
                    verdict: stars,
                    build: (!build.trim().is_empty()).then_some(build.clone()),
                    ..Default::default()
                };
                vl_services::board::submit_review(&local_root, &settings, &request)
            },
        );
    }

    pub fn check_updates_action(&mut self, cx: &mut Context<Self>) {
        if self.tasks.contains_key("updates") {
            return;
        }
        let local_root = self.snapshot.local_root.clone();
        self.tasks.insert(
            "updates".to_owned(),
            TaskView {
                label: "Checking for updates".to_owned(),
                detail: "Checking launcher and ports…".to_owned(),
                percent: None,
            },
        );
        self.activity_start("updates", "Checking for updates");
        let reporter = Reporter::new(self.tx.clone(), "updates", None);
        reporter.progress(None, "Checking launcher and ports…");
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let rows = self.ports.rows.clone();
        let update_result = self.update_result.clone();
        cx.background_executor()
            .spawn(async move {
                let app = vl_services::updater::check_app_update(&settings);
                let now = vl_services::store::now_iso();
                let _ = vl_services::store::set_setting(
                    &local_root,
                    "lastCheckUtc",
                    Value::String(now),
                );
                let mut lines = Vec::new();
                match app {
                    Ok(info) if info.available => {
                        lines.push(format!("ViceLauncher {} is available.", info.version));
                        if let Ok(mut guard) = update_result.lock() {
                            *guard = Some(info);
                        }
                    }
                    Ok(_) => {
                        lines.push("ViceLauncher is up to date.".to_owned());
                    }
                    Err(error) => lines.push(format!(
                        "App updates: {}",
                        vl_services::updater::unavailable_message(&error)
                    )),
                }
                let mut updates = 0;
                let mut failed = 0;
                let mut rate_error: Option<String> = None;
                for row in rows.iter().filter(|row| row.installed) {
                    match vl_services::updater::check_port_update(
                        &settings,
                        &catalog,
                        &row.id,
                        &row.installed_ref,
                    ) {
                        Ok(info) => {
                            if info.update_available {
                                updates += 1;
                                lines.push(format!("{}: {} is available.", row.name, info.latest));
                            }
                        }
                        Err(error) => {
                            failed += 1;
                            if rate_error.is_none() && vl_services::net::is_rate_limit_error(&error)
                            {
                                rate_error = Some(error);
                            }
                        }
                    }
                }
                if let Some(rate) = rate_error {
                    lines.push(format!(
                        "Could not check {failed} installed port(s) · {rate}"
                    ));
                } else if failed > 0 {
                    lines.push(format!("Could not check {failed} installed port(s)."));
                } else if updates == 0 {
                    lines.push("Installed ports are up to date.".to_owned());
                }
                reporter.done(Ok(lines.join("\n")), RefreshKind::Settings);
            })
            .detach();
        cx.notify();
    }

    // ---- dialog handling -------------------------------------------------------------------------

    fn insert_text_at_cursor(value: &mut String, cursor: &mut usize, text: &str) {
        let byte = value
            .char_indices()
            .nth(*cursor)
            .map(|(index, _)| index)
            .unwrap_or(value.len());
        value.insert_str(byte, text);
        *cursor += text.chars().count();
    }

    pub fn dialog_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        match key {
            "escape" => {
                self.dialog = None;
                window.focus(&self.input_focus, cx);
                cx.notify();
            }
            "enter" if !dialog.active_multiline() || ctrl => {
                if dialog.action.is_some() {
                    self.submit_dialog(window, cx);
                } else {
                    self.dialog = None;
                    window.focus(&self.input_focus, cx);
                    cx.notify();
                }
            }
            "enter" => {
                if dialog.action.is_some()
                    && let Some(field) = dialog.fields.get_mut(dialog.active_field)
                {
                    let mut cursor = dialog.cursor;
                    Self::insert_text_at_cursor(&mut field.value, &mut cursor, "\n");
                    dialog.cursor = cursor;
                    cx.notify();
                }
            }
            "backspace" => {
                if let Some(field) = dialog.fields.get_mut(dialog.active_field)
                    && dialog.cursor > 0
                {
                    let start = field
                        .value
                        .char_indices()
                        .nth(dialog.cursor - 1)
                        .map(|(index, _)| index)
                        .unwrap_or(0);
                    let end = field
                        .value
                        .char_indices()
                        .nth(dialog.cursor)
                        .map(|(index, _)| index)
                        .unwrap_or(field.value.len());
                    field.value.replace_range(start..end, "");
                    dialog.cursor -= 1;
                }
                cx.notify();
            }
            "delete" => {
                if let Some(field) = dialog.fields.get_mut(dialog.active_field) {
                    let count = field.value.chars().count();
                    if dialog.cursor < count {
                        let start = field
                            .value
                            .char_indices()
                            .nth(dialog.cursor)
                            .map(|(index, _)| index)
                            .unwrap_or(field.value.len());
                        let end = field
                            .value
                            .char_indices()
                            .nth(dialog.cursor + 1)
                            .map(|(index, _)| index)
                            .unwrap_or(field.value.len());
                        field.value.replace_range(start..end, "");
                    }
                }
                cx.notify();
            }
            "left" => {
                dialog.cursor = dialog.cursor.saturating_sub(1);
                cx.notify();
            }
            "right" => {
                let count = dialog
                    .fields
                    .get(dialog.active_field)
                    .map(|field| field.value.chars().count())
                    .unwrap_or(0);
                dialog.cursor = (dialog.cursor + 1).min(count);
                cx.notify();
            }
            "home" => {
                dialog.cursor = 0;
                cx.notify();
            }
            "end" => {
                dialog.cursor = dialog
                    .fields
                    .get(dialog.active_field)
                    .map(|field| field.value.chars().count())
                    .unwrap_or(0);
                cx.notify();
            }
            "up" if dialog.active_multiline() => {
                if let Some(field) = dialog.fields.get(dialog.active_field) {
                    let before: String = field.value.chars().take(dialog.cursor).collect();
                    if let Some(newline) = before.rfind('\n') {
                        let col = before.len() - newline - 1;
                        let prev_start = before[..newline].rfind('\n').map(|i| i + 1).unwrap_or(0);
                        dialog.cursor = before[..prev_start].chars().count()
                            + col.min(before[newline + 1..].chars().count());
                    } else {
                        dialog.cursor = 0;
                    }
                }
                cx.notify();
            }
            "down" if dialog.active_multiline() => {
                if let Some(field) = dialog.fields.get(dialog.active_field) {
                    let total = field.value.chars().count();
                    let after: String = field.value.chars().skip(dialog.cursor).collect();
                    if let Some(newline) = after.find('\n') {
                        let before: String = field.value.chars().take(dialog.cursor).collect();
                        let col = before
                            .rsplit('\n')
                            .next()
                            .map(|s| s.chars().count())
                            .unwrap_or(0);
                        let rest = &after[newline + 1..];
                        let line_len = rest
                            .split('\n')
                            .next()
                            .map(|s| s.chars().count())
                            .unwrap_or(0);
                        dialog.cursor = (dialog.cursor
                            + after[..newline + 1].chars().count()
                            + col.min(line_len))
                        .min(total);
                    } else {
                        dialog.cursor = total;
                    }
                }
                cx.notify();
            }
            "space" => {
                if dialog.action.is_some()
                    && let Some(field) = dialog.fields.get_mut(dialog.active_field)
                {
                    let mut cursor = dialog.cursor;
                    Self::insert_text_at_cursor(&mut field.value, &mut cursor, " ");
                    dialog.cursor = cursor;
                    cx.notify();
                }
            }
            "tab" => {
                let count = dialog.fields.len();
                if count > 0 {
                    dialog.active_field = (dialog.active_field + 1) % count;
                    dialog.cursor = dialog
                        .fields
                        .get(dialog.active_field)
                        .map(|field| field.value.chars().count())
                        .unwrap_or(0);
                }
                cx.notify();
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    && dialog.action.is_some()
                    && let Some(field) = dialog.fields.get_mut(dialog.active_field)
                {
                    let mut cursor = dialog.cursor;
                    Self::insert_text_at_cursor(&mut field.value, &mut cursor, &text);
                    dialog.cursor = cursor;
                }
                cx.notify();
            }
            "a" if ctrl => {
                dialog.cursor = 0;
                cx.notify();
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
                    && dialog.action.is_some()
                    && let Some(field) = dialog.fields.get_mut(dialog.active_field)
                {
                    let mut cursor = dialog.cursor;
                    Self::insert_text_at_cursor(&mut field.value, &mut cursor, text);
                    dialog.cursor = cursor;
                    cx.notify();
                }
            }
        }
    }

    pub fn submit_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        window.focus(&self.input_focus, cx);
        let Some(action) = dialog.action else {
            cx.notify();
            return;
        };
        let value = |index: usize| -> String {
            dialog
                .fields
                .get(index)
                .map(|field| field.value.trim().to_owned())
                .unwrap_or_default()
        };
        match action {
            DialogAction::CaptureSave { port_id } => {
                let name = value(0);
                let note = value(1);
                let name = if name.is_empty() {
                    "Save".to_owned()
                } else {
                    name
                };
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                let task = format!("save-capture:{port_id}");
                self.start_task(
                    &task,
                    "Saving current save",
                    None,
                    RefreshKind::Saves,
                    cx,
                    move |reporter| {
                        vl_services::saves_ops::capture(
                            &root, &settings, &catalog, &port_id, &name, &note, reporter,
                        )
                    },
                );
            }
            DialogAction::ImportSave { port_id, source } => {
                let name = value(0);
                let note = value(1);
                let name = if name.is_empty() {
                    "Imported save".to_owned()
                } else {
                    name
                };
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                let task = format!("save-import:{port_id}");
                self.start_task(
                    &task,
                    "Importing save",
                    None,
                    RefreshKind::Saves,
                    cx,
                    move |reporter| {
                        vl_services::saves_ops::import(
                            &root, &settings, &catalog, &port_id, &source, &name, &note, reporter,
                        )
                    },
                );
            }
            DialogAction::RenameSlot { port_id, slot } => {
                let new_name = value(0);
                let note = value(1);
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                match vl_services::saves_ops::rename_slot(
                    &root, &settings, &catalog, &port_id, &slot, &new_name, &note,
                ) {
                    Ok(message) => {
                        self.reload_save_manager();
                        self.set_status(message, true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not rename the save", error);
                        cx.notify();
                    }
                }
            }
            DialogAction::DeleteSlot { port_id, slot } => {
                self.delete_save_slot_action(&port_id, &slot, false, cx);
            }
            DialogAction::DeleteAuto { port_id, archive } => {
                self.delete_save_slot_action(&port_id, &archive, true, cx);
            }
            DialogAction::Review { port_id, stars } => {
                let build = value(0);
                let stars = dialog.select_stars.unwrap_or(stars);
                self.submit_review_action(&port_id, stars, &build, cx);
            }
            DialogAction::CustomMod { port_id, source } => {
                let name = value(0);
                let name = if name.is_empty() {
                    "Custom mod".to_owned()
                } else {
                    name
                };
                self.install_custom_mod_action(&port_id, source, &name, cx);
            }
            DialogAction::CustomModPick { source } => {
                let port_id = value(0);
                let name = value(1);
                if port_id.is_empty() {
                    self.show_info(
                        "Pick a port",
                        "Enter the id of an installed port for this mod.",
                    );
                    cx.notify();
                    return;
                }
                let name = if name.is_empty() {
                    source
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Custom mod".to_owned())
                } else {
                    name
                };
                self.install_custom_mod_action(&port_id, source, &name, cx);
            }
            DialogAction::Uninstall { port_id } => {
                self.uninstall_port(&port_id, cx);
            }
            DialogAction::ProxyAddress => {
                let url = value(0);
                let valid =
                    url.starts_with("http://") && url.len() > 7 && !url[7..].starts_with('/');
                if !valid {
                    self.dialog = Some(DialogState::info(
                        "That address is not supported",
                        "Use http://host:port (for example http://127.0.0.1:8080). One HTTP proxy carries HTTPS sites too.",
                    ));
                    self.dialog_needs_focus = true;
                    cx.notify();
                    return;
                }
                self.set_setting("proxyUrl", Value::String(url), cx);
                self.set_status("Proxy address saved", true, cx);
            }
            DialogAction::ShotMinutes => {
                let raw = value(0);
                match raw.parse::<f64>() {
                    Ok(minutes) if minutes > 0.0 && minutes <= 1440.0 => {
                        self.set_setting("sessionShotMinutes", json!(minutes), cx);
                        self.set_status("Screenshot interval saved", true, cx);
                    }
                    _ => {
                        self.show_info(
                            "Use a positive number",
                            "Enter the minutes between screenshots, for example 12 or 0.5.",
                        );
                        cx.notify();
                    }
                }
            }
            DialogAction::SaveKeep => {
                let raw = value(0);
                match raw.parse::<i64>() {
                    Ok(keep) if (1..=50).contains(&keep) => {
                        self.set_setting("autoSaveKeep", json!(keep), cx);
                        self.set_status("Backup limit saved", true, cx);
                    }
                    _ => {
                        self.show_info(
                            "Use a whole number",
                            "Enter how many automatic backups to keep per port (1 to 50).",
                        );
                        cx.notify();
                    }
                }
            }
            DialogAction::GpuAdapter => {
                let raw = value(0);
                let value = if raw.is_empty() {
                    Value::Null
                } else {
                    Value::String(raw)
                };
                self.set_setting("gpuAdapter", value, cx);
                self.reload_ports();
                self.set_status("Graphics card preference saved", true, cx);
            }
            DialogAction::LaunchArgs { port_id } => {
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let mut prefs = vl_services::store::load_prefs(&root, &settings, &port_id);
                prefs.args = value(0);
                match vl_services::store::save_prefs(&root, &settings, &port_id, &prefs) {
                    Ok(()) => {
                        self.reload_tools();
                        self.set_status("Launch arguments saved", true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the arguments", error.to_string());
                        cx.notify();
                    }
                }
            }
            DialogAction::SavePreset { port_id } => {
                let name = value(0);
                if name.is_empty() {
                    self.show_info("A preset needs a name", "Enter a name for this preset.");
                    cx.notify();
                    return;
                }
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let mut prefs = vl_services::store::load_prefs(&root, &settings, &port_id);
                let entry = json!({
                    "name": prefs.active_preset.clone(),
                    "args": prefs.args.clone(),
                    "env": prefs.env.clone(),
                });
                let mut entry = entry;
                entry["name"] = Value::String(name.clone());
                prefs.presets.retain(|preset| {
                    preset
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_lowercase()
                        != name.to_lowercase()
                });
                prefs.presets.push(entry);
                prefs.active_preset = name.clone();
                match vl_services::store::save_prefs(&root, &settings, &port_id, &prefs) {
                    Ok(()) => {
                        self.reload_tools();
                        self.set_status(format!("Preset {name} saved"), true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the preset", error.to_string());
                        cx.notify();
                    }
                }
            }
            DialogAction::RepoOverride { port_id } => {
                let raw = value(0);
                let mut settings = self.snapshot.settings.clone();
                let mut map = settings
                    .raw("repoOverrides")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                map.retain(|key, _| !key.eq_ignore_ascii_case(&port_id));
                if !raw.is_empty() {
                    map.insert(port_id.clone(), Value::String(raw));
                }
                settings.set("repoOverrides", Value::Object(map));
                match vl_services::store::save_settings(&self.snapshot.local_root, &settings) {
                    Ok(()) => {
                        self.snapshot.settings = settings;
                        self.reload_tools();
                        self.reload_ports();
                        self.set_status("Repository link saved", true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the repository link", error.to_string());
                        cx.notify();
                    }
                }
            }
            DialogAction::AddRunner => {
                let name = value(0);
                let repo = value(1);
                let exe = value(2);
                match crate::ui::actions::save_user_runner(
                    &self.snapshot.local_root,
                    &name,
                    &repo,
                    &exe,
                ) {
                    Ok(message) => {
                        if let Some(assets) = &self.snapshot.assets
                            && let Ok(catalog) = vl_services::catalog::load_catalog_with_local(
                                assets,
                                &self.snapshot.local_root,
                            )
                        {
                            self.snapshot.catalog = catalog;
                        }
                        self.reload_ports();
                        self.set_status(message, true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the runner", error);
                        cx.notify();
                    }
                }
            }
            DialogAction::PinVersion { port_id, tag } => {
                let root = self.snapshot.local_root.clone();
                let new_tag = value(0);
                let _ = tag;
                let tag = if new_tag.is_empty() {
                    None
                } else {
                    Some(new_tag)
                };
                match vl_services::updater::set_port_version(&root, &port_id, tag.as_deref()) {
                    Ok(settings) => {
                        self.snapshot.settings = settings;
                        self.reload_ports();
                        self.set_status("Port version saved", true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not pin the version", error);
                        cx.notify();
                    }
                }
            }
            DialogAction::PickVersion { port_id } => {
                let root = self.snapshot.local_root.clone();
                let new_tag = value(0);
                let tag = if new_tag.is_empty() {
                    None
                } else {
                    Some(new_tag)
                };
                match vl_services::updater::set_port_version(&root, &port_id, tag.as_deref()) {
                    Ok(settings) => {
                        self.snapshot.settings = settings;
                        self.reload_ports();
                        self.set_status(
                            if tag.is_some() {
                                "Port version pinned"
                            } else {
                                "Port version follows releases"
                            },
                            true,
                            cx,
                        );
                    }
                    Err(error) => {
                        self.show_info("Could not pin the version", error);
                        cx.notify();
                    }
                }
            }
            DialogAction::PinAsset { port_id } => {
                let root = self.snapshot.local_root.clone();
                let raw = value(0);
                let asset = if raw.is_empty() { None } else { Some(raw) };
                match vl_services::updater::set_port_asset(&root, &port_id, asset.as_deref()) {
                    Ok(settings) => {
                        self.snapshot.settings = settings;
                        self.reload_ports();
                        self.set_status("Port asset preference saved", true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the asset", error);
                        cx.notify();
                    }
                }
            }
            DialogAction::PickModPort => {
                let port = value(0);
                if !port.is_empty() {
                    self.mods_chosen_port = Some(port);
                }
            }
            DialogAction::SetOptionRaw { port_id, key } => {
                let raw = dialog
                    .fields
                    .first()
                    .map(|field| field.value.trim().to_owned())
                    .unwrap_or_default();
                if raw.is_empty() {
                    self.clear_launch_option(&port_id, &key, cx);
                    self.set_status(format!("{key} reset to default"), true, cx);
                } else {
                    self.set_launch_option_value(&port_id, &key, &raw, cx);
                    self.set_status(format!("{key} = {raw}"), true, cx);
                }
            }
            DialogAction::SaveOptionPreset { port_id } => {
                let name = value(0);
                if name.is_empty() {
                    self.show_info("A preset needs a name", "Enter a name for this preset.");
                    cx.notify();
                    return;
                }
                self.save_option_preset(&port_id, &name, cx);
            }
            DialogAction::OptionValue { port_id, key } => {
                let raw = value(0);
                self.set_port_option(&port_id, &key, &raw, cx);
            }
            DialogAction::InstallAppUpdate => {
                if let Some(info) = self.app_update.clone() {
                    if info.asset_url.trim().is_empty() {
                        self.show_info(
                            "No installer available",
                            "This release does not include an installer for this platform. Open the release page instead.",
                        );
                    } else {
                        self.start_app_update_download(info, cx);
                    }
                }
            }
            DialogAction::EnvVars { port_id } => {
                let raw = dialog
                    .fields
                    .first()
                    .map(|field| field.value.clone())
                    .unwrap_or_default();
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let mut prefs = vl_services::store::load_prefs(&root, &settings, &port_id);
                prefs.env.clear();
                for line in raw.lines() {
                    if let Some((key, value)) = line.split_once('=') {
                        let key = key.trim();
                        if !key.is_empty() {
                            prefs.env.insert(key.to_owned(), value.trim().to_owned());
                        }
                    }
                }
                match vl_services::store::save_prefs(&root, &settings, &port_id, &prefs) {
                    Ok(()) => {
                        self.reload_tools();
                        self.set_status("Environment variables saved", true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the environment", error.to_string());
                        cx.notify();
                    }
                }
            }
            DialogAction::ShaderCommand { port_id } => {
                let exe = value(0);
                let args = dialog
                    .fields
                    .get(1)
                    .map(|field| field.value.trim().to_owned())
                    .unwrap_or_default();
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let mut prefs = vl_services::store::load_prefs(&root, &settings, &port_id);
                prefs.shader_exe = exe;
                prefs.shader_args = args;
                match vl_services::store::save_prefs(&root, &settings, &port_id, &prefs) {
                    Ok(()) => {
                        self.reload_tools();
                        self.set_status("Shader warm-up command saved", true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the shader command", error.to_string());
                        cx.notify();
                    }
                }
            }
        }
        cx.notify();
    }

    pub fn dialog_pick_field(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.as_mut() {
            dialog.active_field = index;
            dialog.cursor = dialog
                .fields
                .get(index)
                .map(|field| field.value.chars().count())
                .unwrap_or(0);
        }
        cx.notify();
    }

    pub fn choose_dialog_option(
        &mut self,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let submit = self
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.choice_submits && dialog.action.is_some());
        if let Some(dialog) = self.dialog.as_mut()
            && let Some(field) = dialog.fields.get_mut(0)
        {
            field.value = value;
            dialog.cursor = field.value.chars().count();
        }
        if submit {
            self.submit_dialog(window, cx);
        } else {
            cx.notify();
        }
    }
}

/// Saves a simple user runner under `<local_root>/runners/<id>.json`.
pub fn save_user_runner(
    local_root: &std::path::Path,
    name: &str,
    repo: &str,
    exe: &str,
) -> Result<String, String> {
    let name = name.trim();
    let repo = repo.trim();
    let exe = exe.trim();
    if name.is_empty() || repo.is_empty() || exe.is_empty() {
        return Err("A name, a repository and an executable are required.".to_owned());
    }
    let slug: String = {
        let mut slug = String::new();
        let mut last_dash = false;
        for ch in name.to_lowercase().chars() {
            if ch.is_ascii_alphanumeric() {
                slug.push(ch);
                last_dash = false;
            } else if !last_dash {
                slug.push('-');
                last_dash = true;
            }
        }
        slug.trim_matches('-').to_owned()
    };
    if slug.is_empty() {
        return Err("That name has no letters or digits to make an id from.".to_owned());
    }
    let dir = local_root.join("runners");
    std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let entry = json!({
        "id": slug,
        "name": name,
        "repo": repo,
        "branch": "main",
        "approach": "Custom runner",
        "gpu": [],
        "notes": "",
        "recipe": {
            "id": slug,
            "repo": repo,
            "branch": "main",
            "source": { "type": "release", "asset": "*.zip", "dest": "app" },
            "run": { "exe": exe, "args": "", "workingDir": "" }
        }
    });
    let path = dir.join(format!("{slug}.json"));
    vl_services::store::atomic_write(
        &path,
        serde_json::to_string_pretty(&entry)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|error| error.to_string())?;
    Ok(format!("Runner {slug} saved"))
}

#[derive(Debug, Clone)]
pub enum PrimaryAction {
    None,
    OpenPort(String),
    PortPrimary(String),
    Play(String),
    CaptureSave(String),
    ImportSaveZip(String),
    ImportSaveFolder(String),
    CloseTools,
    CloseOptions,
}

/// Styles the modal overlay so every dialog looks the same.
pub fn modal_backdrop(p: &Palette, card: impl IntoElement) -> gpui::Stateful<Div> {
    div()
        .id("modal-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000080))
        .child(
            div()
                .w(px(480.0))
                .max_w(gpui::relative(0.92))
                .max_h(gpui::relative(0.88))
                .id("modal-scroll")
                .overflow_y_scroll()
                .child(
                    widgets::panel_card(p, 14.0)
                        .p(px(20.0))
                        .flex()
                        .flex_col()
                        .child(card),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_runner_is_saved_with_slugged_id_and_recipe() {
        let dir = std::env::temp_dir().join(format!(
            "vl-runner-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|span| span.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(save_user_runner(&dir, "", "owner/repo", "game.exe").is_err());
        assert!(save_user_runner(&dir, "My Port!", "owner/repo", "game.exe").is_ok());
        let path = dir.join("runners").join("my-port.json");
        let raw = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["id"], "my-port");
        assert_eq!(value["recipe"]["run"]["exe"], "game.exe");
        let mut catalog = vl_services::catalog::Catalog::default();
        let runner: vl_core::runner::Runner = serde_json::from_value(value).unwrap();
        catalog.runners.push(runner);
        assert_eq!(catalog.runners.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn queued_installs_keep_order_and_skip_ports_already_installed() {
        let mut queue = std::collections::VecDeque::new();
        for id in ["done-port", "second", "third"] {
            queue.push_back(PendingInstall {
                port_id: id.to_owned(),
                name: id.to_owned(),
                recipe: vl_core::recipe::Recipe::default(),
            });
        }
        let first = pop_next_pending(&mut queue, |id| id == "done-port").expect("second queued");
        assert_eq!(first.port_id, "second");
        let next = pop_next_pending(&mut queue, |_| false).expect("third queued");
        assert_eq!(next.port_id, "third");
        assert!(pop_next_pending(&mut queue, |_| false).is_none());
    }

    #[test]
    fn dialog_prompt_and_confirm_shapes() {
        let confirm = DialogState::confirm("Title", "Body", "Do it", true, DialogAction::AddRunner);
        assert_eq!(confirm.fields.len(), 0);
        assert!(confirm.danger);
        assert!(confirm.action.is_some());
        let prompt = DialogState::prompt(
            "Title",
            "Body",
            &["Name", "Note"],
            &["a", ""],
            "Save",
            DialogAction::AddRunner,
        );
        assert_eq!(prompt.fields.len(), 2);
        assert_eq!(prompt.fields[0].value, "a");
        assert_eq!(prompt.fields[1].value, "");
        let info = DialogState::info("Title", "Body");
        assert!(info.action.is_none());
    }
}
