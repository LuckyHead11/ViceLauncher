//! Runtime actions and app-level UI state: background tasks, dialogs, search and settings writes.
#![allow(clippy::type_complexity)]

use std::path::PathBuf;
use std::time::Duration;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Div, KeyDownEvent, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    px, size,
};
use serde_json::{Value, json};

use super::app::LauncherApp;
use super::palette::Palette;
use super::port_screen::port_name;
use super::state::{ControllersPage, SettingsPage, Tab};
use super::widgets;
use vl_core::controller::{
    ControllerKind, ControllerProfile, InputId, MouseControl, MouseSource, Target,
};
use vl_core::count_text;
use vl_services::controllers::DeviceSnapshot;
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
    /// Replaces an installed build, so being installed is no reason to skip it.
    pub update: bool,
}

fn pop_next_pending(
    queue: &mut std::collections::VecDeque<PendingInstall>,
    is_installed: impl Fn(&str) -> bool,
) -> Option<PendingInstall> {
    while let Some(pending) = queue.pop_front() {
        if !pending.update && is_installed(&pending.port_id) {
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

/// One entry from a per-port map in settings (`portVersions`, `portAssets`), case-insensitive.
pub fn port_map_value(
    settings: &vl_core::settings::Settings,
    map_key: &str,
    port_id: &str,
) -> String {
    let id = port_id.trim();
    settings
        .raw(map_key)
        .and_then(|value| value.as_object())
        .and_then(|map| {
            map.iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(id))
                .map(|(_, value)| value)
        })
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("")
        .to_owned()
}

pub fn pinned_tag(settings: &vl_core::settings::Settings, port_id: &str) -> String {
    port_map_value(settings, "portVersions", port_id)
}

pub fn pinned_asset(settings: &vl_core::settings::Settings, port_id: &str) -> String {
    port_map_value(settings, "portAssets", port_id)
}

/// A repository as a web address (`MainWindow.RepoWeb`).
pub fn repo_web(repo: &str) -> String {
    let repo = repo.trim();
    if repo.is_empty() {
        return String::new();
    }
    if repo.contains("://") {
        return repo.to_owned();
    }
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() >= 3 && parts[0].contains('.') {
        format!("https://{repo}")
    } else {
        format!("https://github.com/{repo}")
    }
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
            Self::Update => "Updates",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryDoes {
    Install,
    Launch,
    Update,
    Stop,
    Cancel,
    OpenRepo,
}

#[derive(Debug, Clone)]
pub struct PortPrimary {
    pub label: String,
    pub enabled: bool,
    pub tip: &'static str,
    pub does: PrimaryDoes,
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
    Settings,
    Options,
}

#[derive(Debug, Clone)]
pub struct DialogField {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub enum DialogAction {
    /// Options typed or pasted for a custom import.
    CustomOptions,
    SaveLayoutPreset,
    CaptureSave {
        port_id: String,
    },
    ImportSave {
        port_id: String,
        source: PathBuf,
    },
    /// Copies the saves of the port's own folder into the one the player picked.
    BringSaves {
        port_id: String,
        source: PathBuf,
    },
    RenameSlot {
        port_id: String,
        slot: String,
    },
    DeleteSlot {
        port_id: String,
        slot: String,
    },
    DeleteAuto {
        port_id: String,
        archive: String,
    },
    PickSyncSave {
        port_id: String,
    },
    ModSettingValue {
        file: PathBuf,
        setting: vl_services::mod_info::ModSetting,
    },
    CustomModPick {
        source: PathBuf,
    },
    Uninstall {
        port_id: String,
    },
    /// Deletes the copy ViceLauncher installed, after the player switched to their own.
    RemoveLauncherCopy {
        port_id: String,
    },
    InstallTrueKeys,
    RemoveTrueKeys,
    ProxyAddress,
    ShotMinutes,
    SaveKeep,
    GpuAdapter,
    LaunchArgs {
        port_id: String,
    },
    SavePreset {
        port_id: String,
    },
    SaveModSet {
        port_id: String,
    },
    RepoOverride {
        port_id: String,
    },
    AddRunner,
    EnvVars {
        port_id: String,
    },
    ShaderCommand {
        port_id: String,
    },
    PickVersion {
        port_id: String,
    },
    PinAsset {
        port_id: String,
    },
    SetOptionRaw {
        port_id: String,
        key: String,
    },
    ReadSetupCode,
    ApplySetup {
        setup: vl_services::setup_code::Setup,
    },
    SaveControllerProfile,
    NewControllerProfile,
    DeleteControllerProfile {
        name: String,
    },
    OverwriteControllerProfile {
        name: String,
    },
    DiscardControllerDraft {
        next_tab: Option<Tab>,
    },
    ClearPortCache {
        port_id: String,
    },
    ResetCaches,
    RevertToLegacy,
    InstallAll,
    OpenUrl {
        url: String,
    },
    StarRepo,
    OpenReview {
        port_id: String,
    },
    RestoreSave {
        port_id: String,
        slot: String,
        auto: bool,
    },
}

#[derive(Debug, Clone)]
pub struct DialogState {
    pub title: String,
    pub body: String,
    pub fields: Vec<DialogField>,
    pub confirm_label: String,
    pub cancel_label: String,
    /// The setting that "Do not show again" turns on, for a question that comes back.
    pub never: Option<&'static str>,
    pub danger: bool,
    pub action: Option<DialogAction>,
    pub active_field: usize,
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
            cancel_label: "Cancel".to_owned(),
            never: None,
            danger: false,
            action: None,
            active_field: 0,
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
            cancel_label: "Cancel".to_owned(),
            never: None,
            danger: false,
            action: Some(action),
            active_field: 0,
            choices: Vec::new(),
            choice_submits: false,
            multiline: vec![false; labels.len()],
            cursor: values
                .first()
                .map(|value| value.chars().count())
                .unwrap_or(0),
        }
    }

    pub fn with_cancel(mut self, label: impl Into<String>) -> Self {
        self.cancel_label = label.into();
        self
    }

    pub fn with_never(mut self, setting: &'static str) -> Self {
        self.never = Some(setting);
        self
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
            cancel_label: "Cancel".to_owned(),
            never: None,
            danger,
            action: Some(action),
            active_field: 0,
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
    /// Each runtime file the port needs on this PC, and whether it is there.
    pub runtimes: Vec<(String, bool)>,
    pub running: bool,
}

/// A button test ends after this long without a press.
const BUTTON_TEST_IDLE: std::time::Duration = std::time::Duration::from_secs(5);

impl LauncherApp {
    pub fn start_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let wait_ms = this.update(cx, |app, cx| {
                    app.pump_events(cx);
                    if app.shell.active_tab == Tab::Controllers
                        || !app.controllers_view.devices.is_empty()
                    {
                        33u64
                    } else {
                        90u64
                    }
                });
                let Ok(ms) = wait_ms else {
                    break;
                };
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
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
            "controller-driver" => "Setting up controller driver".to_owned(),
            _ if task == "controller-permissions" || task == "controller-autosetup" => {
                "Setting up controller drivers".to_owned()
            }
            _ if task == "updates" => "Checking for updates".to_owned(),
            _ if task == "tools" => "Working on port tools".to_owned(),
            _ if task == "mods-refresh" || task == "bg:mods-refresh" => {
                "Refreshing mods".to_owned()
            }
            _ if task == "bg:ports-refresh" => "Refreshing ports".to_owned(),
            _ if task == "bg:play-refresh" => "Refreshing the board".to_owned(),
            _ if task == "bg:update-check" => "Checking for port updates".to_owned(),
            _ if task == "bg:app-update" => "Checking for app update".to_owned(),
            _ if task == "app-update" => "Downloading ViceLauncher update".to_owned(),
            _ if task == super::update_screen::LEGACY_TASK => {
                "Downloading the legacy version".to_owned()
            }
            _ => task.to_owned(),
        };
        self.activity_start(task, title)
    }

    fn activity_finish(&mut self, task: &str, port: Option<&str>, ok: bool, message: &str) {
        if matches!(
            task,
            "bg:install-all" | "bg:mod-images" | "bg:launcher-ping"
        ) {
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
            } else if message == vl_services::install::INSTALL_CANCELLED {
                ActivityState::Cancelled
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

    /// The kind of controller to name buttons for: the one in use, or the last one that was.
    pub(super) fn controller_kind(&self) -> ControllerKind {
        let real = || {
            self.controllers_view
                .devices
                .iter()
                .filter(|device| device.id != vl_services::controllers::demo::DEMO_ID)
        };
        real()
            .find(|device| self.controllers_selected.as_ref() == Some(&device.id))
            .or_else(|| real().next())
            .map(|device| device.kind)
            .or_else(|| {
                let last = self.snapshot.settings.raw(LAST_CONTROLLER)?;
                serde_json::from_value(last.clone()).ok()
            })
            .unwrap_or(ControllerKind::Xbox)
    }

    pub fn pump_events(&mut self, cx: &mut Context<Self>) {
        let mut changed = self.show_waiting_dialog();
        let mut mods_changed = false;
        self.pump_tray(cx);
        self.pump_mcp(cx);
        let controller_snapshot = self.controllers.snapshot();
        if controller_snapshot != self.controllers_view {
            // A test stays with the controller it began on.
            let used = just_used(&self.controllers_view.devices, &controller_snapshot.devices)
                .filter(|_| self.controllers_testing.is_none())
                .map(|device| (device.id.clone(), device.kind));
            self.controllers_view = controller_snapshot;
            if let Some((id, kind)) = used {
                self.controllers_selected = Some(id);
                if self.snapshot.settings.raw(LAST_CONTROLLER) != Some(&serde_json::json!(kind))
                    && let Ok(settings) = vl_services::store::set_setting(
                        &self.snapshot.local_root,
                        LAST_CONTROLLER,
                        serde_json::json!(kind),
                    )
                {
                    self.snapshot.settings = settings;
                }
            }
            let shown = self.controllers_selected.as_deref();
            let devices = &self.controllers_view.devices;
            if let Some(device) = devices
                .iter()
                .find(|device| shown == Some(device.id.as_str()))
                .or_else(|| devices.first())
            {
                // Moving around the launcher is not a test.
                if self.controllers_testing.is_some() {
                    self.controllers_seen |= device.state.buttons;
                }
            }
            changed = true;
        }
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
                    } else if (task.starts_with("install:") || task.starts_with("update:"))
                        && let Some(view) = self.tasks.get_mut("bg:install-all")
                    {
                        view.detail = detail.clone();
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
                        // A step that cannot say how far it is keeps what is known, like the
                        // other bars for the same work do.
                        if let Some(value) = percent {
                            self.port_progress
                                .insert(port, PortProgress::Determinate(value));
                        } else {
                            self.port_progress
                                .entry(port)
                                .or_insert(PortProgress::Indeterminate);
                        }
                    }
                }
                AppEvent::Log { task, line } => {
                    self.log_lines.push(format!("[{task}] {line}"));
                    if self.log_lines.len() > 400 {
                        self.log_lines.drain(0..100);
                    }
                }
                AppEvent::ModReports { asked, reports } => {
                    if asked == self.mod_reports_asked {
                        self.mod_reports = reports;
                        cx.notify();
                    }
                }
                AppEvent::ModsChanged => {
                    mods_changed = true;
                }
                AppEvent::ReleaseInstalled { port, release } => {
                    self.whats_new
                        .push_back(super::whats_new::WhatsNewView { port, release });
                    self.dialog_needs_focus = true;
                }
                AppEvent::LaunchStarted { pid, .. } => {
                    self.game_pid = pid;
                    vl_platform::focus_game_window(pid);
                }
                AppEvent::NewPorts {
                    title,
                    text,
                    port,
                    notice,
                } => self.announce_new_ports(title, text, port, notice, cx),
                AppEvent::PortExited {
                    port,
                    elapsed_secs,
                    tried_mods,
                } => {
                    self.port_exited(&port, elapsed_secs, tried_mods, cx);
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
                    let mut message = super::port_screen::with_port_name(self, message);
                    let mut handled = false;
                    if task == "app-update" {
                        self.tasks.remove(&task);
                        self.app_update_downloaded(ok, message, cx);
                        message = String::new();
                        handled = true;
                    }
                    if task == super::update_screen::LEGACY_TASK {
                        self.tasks.remove(&task);
                        self.legacy_downloaded(ok, message, cx);
                        message = String::new();
                        handled = true;
                    }
                    let was_install = task.starts_with("install:");
                    let was_bg_install = task == "bg:install-all";
                    let cancelled = message == vl_services::install::INSTALL_CANCELLED;
                    if task == "bg:mod-images" {
                        self.mod_images_loading = false;
                    }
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
                            ok: ok || cancelled,
                            seq: self.status_seq,
                        });
                    }
                    let quiet = task.starts_with("bg:");
                    if ok && !quiet && !cancelled && !message.trim().is_empty() {
                        let about = was_install.then(|| port.clone()).flatten();
                        self.toast(message.clone(), about, cx);
                    }
                    handled |= cancelled;
                    if task == "bg:launcher-ping" {
                        if ok
                            && let Ok(settings) = vl_services::store::set_setting(
                                &self.snapshot.local_root,
                                "boardPinged",
                                json!(true),
                            )
                        {
                            self.snapshot.settings = settings;
                        }
                        handled = true;
                    }
                    if task.starts_with("dep:") {
                        self.start_pc_check(cx);
                    }
                    if task == "onboarding-packs" {
                        let deps = vl_services::deps::check();
                        let drivers = vl_services::controllers::drivers::statuses();
                        if let Some(state) = self.onboarding.as_mut() {
                            state.refresh_packs(&deps, &drivers);
                            state.notice = Some((message.clone(), ok));
                        }
                        self.deps = deps;
                        self.controllers_drivers = drivers;
                        handled = true;
                    }
                    if task == "cache-clear" || task == "cache-reset" {
                        self.cache_report = None;
                        self.cache_loading = false;
                        if self.shell.active_tab == Tab::Settings
                            && self.shell.settings_page == SettingsPage::Cache
                        {
                            self.refresh_cache_report(cx);
                        }
                        handled = true;
                    }
                    if task.starts_with("review:") {
                        if ok {
                            self.review_view = None;
                            if !message.trim().is_empty() {
                                self.queue_dialog(DialogState::info("Review", message.clone()));
                            }
                        } else if let Some(view) = self.review_view.as_mut() {
                            view.sending = false;
                            view.error = Some(message.clone());
                        }
                        handled = true;
                    }
                    if task.starts_with(super::mod_votes::TASK) {
                        if ok {
                            self.mod_votes = None;
                            super::pad::reset_focus();
                        } else if let Some(view) = self.mod_votes.as_mut() {
                            view.sending = false;
                            view.error = Some(message.clone());
                        }
                        handled = true;
                    }
                    if (task == "controller-driver"
                        || task == "controller-permissions"
                        || task == "controller-autosetup")
                        && !ok
                        && !message.trim().is_empty()
                    {
                        self.queue_dialog(DialogState::info("Driver setup", message.clone()));
                        handled = true;
                    }
                    if task == "find-ports" && ok {
                        let found = self
                            .found_ports
                            .lock()
                            .ok()
                            .and_then(|slot| (*slot).clone());
                        if let Some(view) = self.find_view.as_mut() {
                            view.found = found;
                        }
                        handled = true;
                    }
                    if task == super::find_ports::IMPORT_TASK {
                        // Also after an error: the other ports were taken over.
                        self.reload_everything();
                        self.read_americas(cx);
                    }
                    if task == "updates" && ok {
                        let info = self
                            .update_result
                            .lock()
                            .ok()
                            .and_then(|guard| guard.clone())
                            .filter(|info| info.available);
                        if let Some(info) = info {
                            self.app_update_found(info, true, cx);
                            handled = true;
                        } else if !message.trim().is_empty() {
                            self.queue_dialog(DialogState::info("Updates", message.clone()));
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
                            self.queue_dialog(DialogState::info(title, message));
                        } else if !self.handle_task_failure(&task, port.as_deref(), &message, cx) {
                            self.queue_dialog(DialogState::info("Could not finish that", message));
                        }
                    }
                    if task == "bg:app-update" && ok {
                        let info = self
                            .update_result
                            .lock()
                            .ok()
                            .and_then(|guard| guard.clone())
                            .filter(|info| info.available);
                        if let Some(info) = info {
                            self.app_update_found(info, false, cx);
                        }
                    }
                    if task.starts_with("launch:") && ok {
                        // Steam's Game Mode shows one window at a time, and that is the game.
                        let alone = vl_services::device::steam_mode();
                        if self.snapshot.settings.boolean("minimiseOnLaunch", true)
                            && !alone
                            && !self.hidden_to_tray
                        {
                            self.auto_minimised = true;
                            self.with_main_window(cx, |window, _| window.minimize_window());
                        }
                        if self.snapshot.settings.boolean("showConsole", true) && !alone {
                            self.open_console(false, cx);
                        }
                    }
                    if (task == "updates"
                        || task.starts_with("bg:update-check")
                        || task.starts_with("update-check:"))
                        && let Ok(map) = self.port_update_results.lock()
                    {
                        for (id, info) in map.iter() {
                            self.port_updates.insert(id.clone(), info.clone());
                        }
                    }
                    self.apply_refresh(refresh);
                    if task.starts_with("steam:") {
                        self.steam = vl_services::steam::added();
                    }
                    if std::mem::take(&mut self.deps_due) || (ok && (was_install || was_bg_install))
                    {
                        self.check_deps(false, cx);
                    }
                    if was_install || was_bg_install {
                        self.start_next_queued_install(cx);
                    }
                    if task == "bg:ports-refresh" && ok {
                        if self.snapshot.settings.boolean("autoUpdatePorts", false)
                            && self.install_all_blocked().is_none()
                            && self.ports.rows.iter().any(|row| row.installed)
                        {
                            self.install_all_ports(true, cx);
                        }
                        self.spawn_port_update_checks(cx);
                    }
                    if task == "bg:install-all" && ok {
                        self.spawn_port_update_checks(cx);
                    }
                    if was_install
                        && ok
                        && let Some(port) = &port
                    {
                        // What was known compared with the version from before.
                        self.port_updates.remove(port);
                        if let Ok(mut map) = self.port_update_results.lock() {
                            map.remove(port);
                        }
                    }
                    if (task.starts_with("install:") || task.starts_with("uninstall:"))
                        && ok
                        && !self.tasks.contains_key("bg:install-all")
                        && self.onboarding.is_none()
                    {
                        self.spawn_port_update_checks(cx);
                    }
                }
            }
        }
        let now = vl_services::store::now_unix().max(0) as u128;
        if now.saturating_sub(self.last_auto_check) >= 60 {
            self.last_auto_check = now;
            self.count_launcher_minute(cx);
            let minutes = self.snapshot.settings.integer("checkIntervalMinutes", 60);
            if minutes > 0 && self.onboarding.is_none() {
                let last = self
                    .snapshot
                    .settings
                    .string("lastCheckUtc")
                    .and_then(vl_services::store::parse_iso_unix)
                    .unwrap_or(0);
                let due = now as i64 - last >= minutes.saturating_mul(60);
                // A failed check leaves the old time: wait longer after each miss.
                let retry_due = now as i64 >= self.check_retry_at;
                if due
                    && retry_due
                    && !self.tasks.contains_key("bg:ports-refresh")
                    && !self.tasks.contains_key("updates")
                {
                    self.check_misses = (self.check_misses + 1).min(6);
                    self.check_retry_at = now as i64 + 60 * (1 << self.check_misses);
                    self.refresh_ports_live(false, cx);
                    self.refresh_mods_live(false, cx);
                    self.start_app_update_check(cx);
                } else if !due {
                    self.check_misses = 0;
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
        let game_active = self
            .tasks
            .keys()
            .any(|task| task.starts_with("launch:") || task.starts_with("best:"))
            || vl_services::install::any_running();
        if self.game_active != game_active {
            self.game_active = game_active;
            self.controllers.set_game_active(game_active);
        }
        if let Some(front) = self.window_front.get()
            && self.controller_front != front
        {
            self.controller_front = front;
            self.controllers.set_launcher_front(front);
            // Going back to the game by any way ends the visit.
            self.away_from_game &= front;
        }
        self.watch_home_button(game_active, cx);
        let visiting = game_active && self.away_from_game && self.controller_front;
        if self.input_paused != visiting {
            self.input_paused = visiting;
            self.controllers.set_paused(visiting);
        }
        let playing = if game_active {
            self.tasks
                .keys()
                .find_map(|task| task.strip_prefix("launch:").map(str::to_owned))
                .or_else(|| self.running_port_id())
                // Between the launch ending and the game showing up, keep what was playing.
                .or_else(|| self.controller_port.clone())
        } else {
            None
        };
        if self.controller_port != playing {
            self.controller_port = playing;
            self.push_controller_profile();
        }
        if super::pad::set_game_active(game_active && !visiting, &self.controllers_view) {
            changed = true;
        }
        let mouse_mode = self
            .controller_loaded
            .mouse
            .is_some_and(|mouse| mouse.button.is_some())
            && self.controllers_view.devices.iter().any(|device| {
                device.id != vl_services::controllers::demo::DEMO_ID && device.mouse_on
            });
        if let Some(last) = self.controllers_testing {
            let pressed = self
                .controllers_view
                .devices
                .iter()
                .any(|device| device.state.buttons != 0);
            if pressed {
                self.controllers_testing = Some(std::time::Instant::now());
            } else if last.elapsed() >= BUTTON_TEST_IDLE {
                self.controllers_testing = None;
                changed = true;
            }
        }
        let mouse_mode = mouse_mode || self.controllers_testing.is_some();
        if !game_active && self.controller_finding {
            if let Some(super::pad::CaptureOutcome::Button(input)) =
                super::pad::capture_input(&self.controllers_view, super::pad::Capture::Any)
            {
                self.controller_finding = false;
                self.controller_capturing = false;
                self.controller_picker = Some(input);
                self.controller_target_tab = None;
                changed = true;
            }
        } else if !game_active && self.controller_capturing {
            let for_tilt = self.controllers_page == ControllersPage::Tilt;
            let wanted = if for_tilt {
                super::pad::Capture::Tilt
            } else {
                super::pad::Capture::Mouse
            };
            match super::pad::capture_input(&self.controllers_view, wanted) {
                Some(super::pad::CaptureOutcome::Cancel) => {
                    self.controller_capturing = false;
                    self.set_status("Button unchanged.", true, cx);
                    changed = true;
                }
                Some(super::pad::CaptureOutcome::Button(input)) => {
                    self.controller_capturing = false;
                    if for_tilt {
                        if let Some(tilt) = self.controller_draft.tilt.as_mut() {
                            tilt.button = Some(input);
                        }
                    } else if self.controller_mapping_open {
                        let mouse = self
                            .controller_draft
                            .mouse
                            .get_or_insert_with(|| MouseControl::new(MouseSource::LeftStick));
                        mouse.button = Some(input);
                        let kind = self.controller_kind();
                        self.set_status(
                            format!("Mouse control button set to {}.", input.label(kind)),
                            true,
                            cx,
                        );
                    }
                    changed = true;
                }
                None => {}
            }
        } else if !game_active
            && let Some(output) = super::pad::poll(
                &self.controllers_view,
                std::time::Instant::now(),
                mouse_mode,
            )
        {
            changed = true;
            match output {
                super::pad::PadOutput::Click { x, y } => {
                    // Choosing a port goes on to its main button, which still needs its own press.
                    let chosen =
                        super::pad::focused_id().is_some_and(|id| id.starts_with("port-row-"));
                    self.with_main_window(cx, move |window, cx| {
                        super::pad::dispatch_click(window, cx, x, y);
                        if chosen {
                            super::pad::go_to_main();
                        }
                    });
                }
                super::pad::PadOutput::Scroll { dy, x, y } => {
                    self.with_main_window(cx, move |window, cx| {
                        super::pad::dispatch_scroll(window, cx, dy, x, y);
                    });
                }
                super::pad::PadOutput::Section { next, x, y } => {
                    if !self.pad_section(next, cx) {
                        self.with_main_window(cx, move |window, cx| {
                            let page = f32::from(window.viewport_size().height) * 0.6;
                            let dy = if next { page } else { -page };
                            super::pad::dispatch_scroll(window, cx, dy, x, y);
                        });
                    }
                }
                super::pad::PadOutput::Back => {
                    self.with_main_window(cx, super::pad::dispatch_back);
                }
                super::pad::PadOutput::Finish => {
                    let covered = self.update_screen.open
                        || !self.whats_new.is_empty()
                        || self.failure_view.is_some()
                        || self.review_view.is_some()
                        || self.mod_votes.is_some()
                        || self.reviews_view.is_some()
                        || self.share_view.is_some();
                    if self.dialog.is_some() && !covered {
                        self.with_main_window(cx, super::pad::dispatch_confirm);
                    } else {
                        self.pad_finish(cx);
                    }
                }
                // Shoulder buttons must not change the page under an open dialog.
                super::pad::PadOutput::PrevTab
                | super::pad::PadOutput::NextTab
                | super::pad::PadOutput::Settings
                    if self.modal_open() || self.onboarding.is_some() => {}
                super::pad::PadOutput::PrevTab => self.pad_cycle_tab(-1, cx),
                super::pad::PadOutput::NextTab => self.pad_cycle_tab(1, cx),
                super::pad::PadOutput::Settings => {
                    self.request_select_tab(Tab::Settings, cx);
                }
                super::pad::PadOutput::FocusChanged => {
                    // Only the focus may look chosen, not also what the mouse was left on.
                    self.with_main_window(cx, super::pad::dispatch_mouse_away);
                }
            }
        }
        if mods_changed {
            self.reload_mods();
            changed = true;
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
                self.deps_due = true;
                self.reload_ports();
                self.reload_tools();
            }
            RefreshKind::Controllers => self.reload_controllers(),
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
        self.mod_sets = vl_services::mod_sets::load(&self.snapshot.local_root).unwrap_or_default();
        self.reload_mod_reports();
    }

    pub fn reload_mod_reports(&mut self) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let tx = self.tx.clone();
        self.mod_reports_asked += 1;
        let asked = self.mod_reports_asked;
        // Big mods have thousands of files, and reading them took the window along.
        std::thread::spawn(move || {
            let reports = vl_services::mod_info::reports(&root, &settings);
            let _ = tx.send(AppEvent::ModReports { asked, reports });
        });
    }

    /// Fetches banners for installable mods that are not cached yet, batching UI refreshes.
    pub fn ensure_mod_images(&mut self, _cx: &mut Context<Self>) {
        if self.mod_images_loading {
            return;
        }
        let pending: Vec<String> = self
            .mods
            .mods
            .iter()
            .filter(|entry| {
                entry.image_path.is_none()
                    && (entry.image.trim().starts_with("https://")
                        || entry.image.trim().starts_with("http://"))
                    && !self.mod_images_attempted.contains(entry.image.trim())
            })
            .map(|entry| entry.image.trim().to_owned())
            .collect();
        if pending.is_empty() {
            return;
        }
        for url in pending {
            self.mod_images_attempted.insert(url);
        }
        self.mod_images_loading = true;
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let assets = self.snapshot.assets.clone();
        let tx = self.tx.clone();
        let ready_tx = tx.clone();
        std::thread::spawn(move || {
            let mut last_notify: Option<std::time::Instant> = None;
            let _ = vl_services::mods_actions::cache_missing_banners(
                &local_root,
                &settings,
                assets.as_ref(),
                move || {
                    if last_notify
                        .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(1))
                    {
                        last_notify = Some(std::time::Instant::now());
                        let _ = ready_tx.send(AppEvent::ModsChanged);
                    }
                },
            );
            let _ = tx.send(AppEvent::Done {
                task: "bg:mod-images".to_owned(),
                port: None,
                ok: true,
                message: String::new(),
                refresh: RefreshKind::Mods,
            });
        });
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
            self.save_manager = Some(self.load_save_manager(&port_id));
        }
    }

    /// Opens Settings → Cache and scans the cache inventory off the UI thread.
    pub fn open_cache_page(&mut self, cx: &mut Context<Self>) {
        self.shell.select_settings_page(SettingsPage::Cache);
        if !self.cache_loading {
            self.refresh_cache_report(cx);
        }
        cx.notify();
    }

    /// Recomputes the port cache inventory in the background so rendering never blocks on disk.
    pub fn refresh_cache_report(&mut self, cx: &mut Context<Self>) {
        if self.cache_loading {
            return;
        }
        self.cache_loading = true;
        self.cache_report = None;
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let rows = self.ports.rows.clone();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(
                    async move { vl_services::cache::collect(&root, &settings, &catalog, &rows) },
                )
                .await;
            let _ = this.update(cx, |app, cx| {
                app.cache_report = Some(report);
                app.cache_loading = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn ensure_cache_report(&mut self, cx: &mut Context<Self>) {
        if self.cache_loading || self.cache_report.is_some() {
            return;
        }
        self.refresh_cache_report(cx);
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
        let runtimes = vl_services::install::runtime_files(root, settings, &port_id, &recipe);
        let shaders_prepared = planted.is_some_and(|value| {
            !value.trim().is_empty() && value.eq_ignore_ascii_case(&installed_ref)
        });
        let name = self
            .ports
            .find(&port_id)
            .map(|row| row.name.clone())
            .unwrap_or_else(|| port_id.clone());
        let _ = recipe;
        let update = self.port_update_info(&port_id).cloned();
        let anywhere = vl_services::install::is_running_anywhere(root, settings, &port_id);
        if let Some(tools) = self.tools.as_mut() {
            tools.port_name = name;
            tools.prefs = prefs;
            tools.logs = logs;
            tools.repo_override = repo_override;
            tools.installed_ref = installed_ref;
            tools.shaders_prepared = shaders_prepared;
            tools.runtimes = runtimes;
            tools.update_available = update.as_ref().is_some_and(|info| info.update_available);
            tools.latest = update.map(|info| info.latest).unwrap_or_default();
            tools.running = anywhere;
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

    pub fn remember_selected_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if self
            .snapshot
            .settings
            .selected_port()
            .is_some_and(|id| id.eq_ignore_ascii_case(port_id))
        {
            return;
        }
        self.set_setting("selectedPort", Value::String(port_id.to_owned()), cx);
    }

    pub fn toggle_setting(&mut self, key: &str, cx: &mut Context<Self>) {
        // Keys the settings pages show on by default must treat an absent entry as true.
        let default = matches!(
            key,
            "christmasDecorations"
                | "checkOnStart"
                | "virusCheck"
                | "showConsole"
                | "minimiseOnLaunch"
                | "homeReturns"
                | "sessionReports"
                | "sessionScreenshots"
                | "sessionSystem"
                | vl_services::frames::SETTING
                | "autoSaveBackups"
                | "autoSaveBefore"
                | "notifyNewPorts"
                | vl_services::mod_votes::SETTING
                | "controllerUiNavigation"
                | "controllerAutoPair"
                | "useMirrors"
        );
        let current = self.snapshot.settings.boolean(key, default);
        self.set_setting(key, Value::Bool(!current), cx);
        if key == vl_services::ports::REMOVED_PORTS {
            self.reload_ports();
        }
    }

    /// Keeps derived shell fields in step when settings change.
    pub fn sync_settings_state(&mut self) {
        self.shell.set_theme_pref(self.snapshot.settings.theme());
        super::pad::set_enabled(
            self.snapshot
                .settings
                .boolean("controllerUiNavigation", true),
        );
        self.controllers
            .set_auto_pair(self.snapshot.settings.boolean("controllerAutoPair", true));
        self.controllers
            .set_steam_input(vl_services::controllers::uses_steam_input(
                &self.snapshot.settings,
            ));
        self.controllers
            .set_direct(vl_services::controllers::passes_through(
                &self.snapshot.settings,
            ));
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
        self.queue_dialog(DialogState::info(title, body));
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
        self.search_target = None;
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
        // Ports that are not installed are looked up once, to show their newest version.
        let mut rows: Vec<(String, String, bool)> = self
            .ports
            .rows
            .iter()
            .filter(|row| row.installed || self.port_update_info(&row.id).is_none())
            .filter(|row| {
                vl_services::store::recipe_for_id(&self.snapshot.catalog, &row.id).is_some()
            })
            .map(|row| (row.id.clone(), row.installed_ref.clone(), row.installed))
            .collect();
        rows.sort_by_key(|row| !row.2);
        if rows.is_empty() {
            return;
        }
        let local_root = self.snapshot.local_root.clone();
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
                let total = rows.len();
                let checked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let chunk = total.div_ceil(4).max(1);
                let mut handles = Vec::new();
                for part in rows.chunks(chunk) {
                    let part = part.to_vec();
                    let local_root = local_root.clone();
                    let settings = settings.clone();
                    let catalog = catalog.clone();
                    let results = results.clone();
                    let checked = checked.clone();
                    let reporter = reporter.clone();
                    handles.push(std::thread::spawn(move || {
                        let mut updates = 0usize;
                        let mut failed = 0usize;
                        let mut rate_error: Option<String> = None;
                        for (id, installed_ref, installed) in part {
                            match vl_services::updater::check_port_update(
                                &local_root,
                                &settings,
                                &catalog,
                                &id,
                                &installed_ref,
                            ) {
                                Ok(mut info) => {
                                    info.update_available &= installed;
                                    if info.update_available
                                        && pinned_tag(&settings, &id).is_empty()
                                    {
                                        updates += 1;
                                    }
                                    if let Ok(mut guard) = results.lock() {
                                        guard.insert(id.clone(), info);
                                    }
                                }
                                Err(error) if installed => {
                                    failed += 1;
                                    if rate_error.is_none()
                                        && vl_services::net::is_rate_limit_error(&error)
                                    {
                                        rate_error = Some(error);
                                    }
                                }
                                Err(_) => {}
                            }
                            let done =
                                checked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                            reporter.progress(
                                Some(done as f64 * 100.0 / total as f64),
                                format!("{done} of {total} ports checked"),
                            );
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
                                "{} available. {failed} could not be checked · {rate}",
                                count_text(updates, "port update")
                            ),
                        )
                    } else {
                        (false, format!("Could not check installed ports · {rate}"))
                    }
                } else if failed > 0 {
                    if updates > 0 {
                        (
                            true,
                            format!(
                                "{} available. {} could not be checked.",
                                count_text(updates, "port update"),
                                count_text(failed, "port")
                            ),
                        )
                    } else {
                        (
                            false,
                            format!(
                                "Could not check installed ports. {} failed.",
                                count_text(failed, "port")
                            ),
                        )
                    }
                } else if updates == 0 {
                    (true, "Installed ports are up to date.".to_owned())
                } else {
                    (
                        true,
                        format!("{} available.", count_text(updates, "port update")),
                    )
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

    // ---- async file/folder pickers -------------------------------------------------------------
    // A blocking rfd dialog runs its own modal loop while GPUI already holds its borrow, which
    // panics the event pump ("RefCell already borrowed"). Pickers run on rfd's async thread and
    // apply their result in a queued update.

    pub fn pick_folder_then<F>(
        &mut self,
        title: &'static str,
        start: Option<String>,
        cx: &mut Context<Self>,
        on_pick: F,
    ) where
        F: FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let mut dialog = rfd::AsyncFileDialog::new().set_title(super::language::say(title));
            if let Some(start) = start
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                let path = std::path::Path::new(start);
                if path.is_dir() {
                    dialog = dialog.set_directory(path);
                }
            }
            let picked = dialog
                .pick_folder()
                .await
                .map(|handle| handle.path().to_path_buf());
            let Some(folder) = picked else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                on_pick(app, folder, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_file_then<F>(
        &mut self,
        title: &'static str,
        filters: &'static [(&'static str, &'static [&'static str])],
        cx: &mut Context<Self>,
        on_pick: F,
    ) where
        F: FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let mut dialog = rfd::AsyncFileDialog::new().set_title(super::language::say(title));
            for (name, extensions) in filters {
                dialog = dialog.add_filter(*name, extensions);
            }
            let picked = dialog
                .pick_file()
                .await
                .map(|handle| handle.path().to_path_buf());
            let Some(file) = picked else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                on_pick(app, file, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_save_file_then<F>(
        &mut self,
        title: &'static str,
        default_name: String,
        cx: &mut Context<Self>,
        on_pick: F,
    ) where
        F: FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let picked = rfd::AsyncFileDialog::new()
                .set_title(super::language::say(title))
                .set_file_name(default_name)
                .save_file()
                .await
                .map(|handle| handle.path().to_path_buf());
            let Some(file) = picked else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                on_pick(app, file, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a dialog from an async callback; the next render pass moves keyboard focus to it.
    pub fn open_dialog_later(&mut self, dialog: DialogState, cx: &mut Context<Self>) {
        let mut dialog = dialog;
        dialog.cursor = dialog
            .fields
            .get(dialog.active_field)
            .map(|field| field.value.chars().count())
            .unwrap_or(0);
        self.queue_dialog(dialog);
        self.search_target = None;
        cx.notify();
    }

    // ---- ports actions ---------------------------------------------------------------------------

    pub fn port_update_info(&self, port_id: &str) -> Option<&vl_services::updater::PortUpdateInfo> {
        self.port_updates
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(port_id.trim()))
            .map(|(_, info)| info)
    }

    /// C# `PortRow.NeedsUpdate`: an installed, unpinned port the check says is behind.
    pub fn port_needs_update(&self, row: &vl_services::ports::PortRow) -> bool {
        row.installed
            && pinned_tag(&self.snapshot.settings, &row.id).is_empty()
            && !self.port_checking(row)
            && self
                .port_update_info(&row.id)
                .is_some_and(|info| info.update_available)
    }

    /// True while an update check covering this port is running (C# `UpdateState.Checking`).
    pub fn port_checking(&self, row: &vl_services::ports::PortRow) -> bool {
        self.tasks.contains_key(&format!("update-check:{}", row.id))
            || (row.installed
                && (self.tasks.contains_key("bg:update-check")
                    || self.tasks.contains_key("updates")))
    }

    pub fn open_port_release(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let url = self
            .port_update_info(port_id)
            .map(|info| info.url.trim().to_owned())
            .filter(|url| !url.is_empty())
            .or_else(|| {
                self.ports
                    .find(port_id)
                    .map(|row| repo_web(&row.repo))
                    .filter(|url| !url.is_empty())
            })
            .unwrap_or_default();
        if url.is_empty() {
            return;
        }
        match vl_platform::open_url(&url) {
            Ok(()) => self.set_status(format!("Opened {url}"), true, cx),
            Err(error) => {
                self.show_info("Could not open the release", error);
                cx.notify();
            }
        }
    }

    pub fn update_now(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if self.running_port_id().is_some() {
            self.set_status("A port is running. Stop it before updating.", true, cx);
            return;
        }
        let Some(recipe) = self.ports.find(port_id).and_then(|row| row.recipe.clone()) else {
            return;
        };
        self.install_port(port_id, &recipe, cx);
    }

    pub fn port_primary(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if vl_services::install::is_running(port_id) {
            self.stop_port(port_id, cx);
            return;
        }
        if self.is_installing_port(port_id) {
            self.cancel_install_port(port_id, cx);
            return;
        }
        let Some(row) = self.ports.find(port_id).cloned() else {
            return;
        };
        let state = self.port_primary_state(&row);
        if !state.enabled {
            if !state.tip.is_empty() {
                self.set_status(state.tip, true, cx);
            }
            return;
        }
        match state.does {
            PrimaryDoes::Stop => self.stop_port(port_id, cx),
            PrimaryDoes::Cancel => self.cancel_install_port(port_id, cx),
            PrimaryDoes::Launch => self.launch_port(port_id, false, cx),
            PrimaryDoes::Update => self.update_now(port_id, cx),
            PrimaryDoes::OpenRepo => self.open_repo(port_id, cx),
            PrimaryDoes::Install => {
                if let Some(recipe) = row.recipe.clone() {
                    self.install_port(port_id, &recipe, cx);
                }
            }
        }
    }

    /// True while this port's install or update task is running.
    pub fn is_installing_port(&self, port_id: &str) -> bool {
        self.tasks
            .contains_key(&format!("install:{}", port_id.trim()))
            || (self.tasks.contains_key("bg:install-all")
                && self
                    .port_progress
                    .keys()
                    .any(|key| key.eq_ignore_ascii_case(port_id.trim())))
    }

    pub fn cancel_install_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if self.leave_install_queue(port_id) {
            let name = port_name(self, port_id);
            self.set_status(format!("{name} left the queue."), true, cx);
            return;
        }
        match vl_services::install::cancel_install(port_id) {
            Ok(message) => {
                self.set_status(message, true, cx);
            }
            Err(error) => {
                self.show_info("Could not cancel the install", error);
                cx.notify();
            }
        }
    }

    pub(super) fn leave_install_queue(&mut self, port_id: &str) -> bool {
        let before = self.pending_installs.len();
        self.pending_installs
            .retain(|pending| !pending.port_id.eq_ignore_ascii_case(port_id));
        self.pending_installs.len() != before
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
        let name = port_name(self, port_id);
        if self.queued_install_position(port_id).is_some() {
            self.set_status(format!("{name} is already waiting in the queue."), true, cx);
            return;
        }
        if self.is_install_busy() {
            if self.is_installing_port(port_id) {
                self.set_status(format!("{name} is already being installed."), true, cx);
                return;
            }
            let update = self.ports.find(port_id).is_some_and(|row| row.installed);
            self.pending_installs.push_back(PendingInstall {
                update,
                port_id: port_id.to_owned(),
                name: name.clone(),
                recipe: recipe.clone(),
            });
            self.set_status(format!("{name} is waiting in the queue."), true, cx);
            cx.notify();
            return;
        }
        self.begin_install(port_id, recipe.clone(), name, cx);
    }

    pub(super) fn begin_install(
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

    /// A game runs, starts, or is about to: a graphics test opens it more than once.
    pub(super) fn play_task_running(&self) -> bool {
        vl_services::install::session_open()
            || self
                .tasks
                .keys()
                .any(|task| task.starts_with("launch:") || task.starts_with("best:"))
    }

    pub fn launch_port(&mut self, port_id: &str, without_mods: bool, cx: &mut Context<Self>) {
        self.launch_menu = None;
        if self.play_task_running() {
            self.set_status("A port is already running. Stop it first.", true, cx);
            return;
        }
        if self.is_installing_port(port_id) {
            self.set_status("Wait for the install to finish, then play.", true, cx);
            return;
        }
        if let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
            && let Some(own) = vl_services::saves_ops::saves_left_behind(
                &self.snapshot.local_root,
                &self.snapshot.settings,
                port_id,
                &recipe,
            )
        {
            match vl_services::saves_ops::set_asked_about_saves(
                &self.snapshot.local_root,
                port_id,
                true,
            ) {
                Ok(settings) => self.snapshot.settings = settings,
                Err(error) => {
                    self.show_info("Could not save your settings", error);
                    cx.notify();
                    return;
                }
            }
            let mut dialog = DialogState::confirm(
                "Newer saves in another folder",
                format!(
                    "{} has newer saves in its own folder than in the save folder you picked:\n\n{}\n\nCopy them into your folder? The saves in your folder now are backed up first, and nothing is deleted from the other folder. After that, press Play again.",
                    port_name(self, port_id),
                    own.display()
                ),
                "Copy them",
                false,
                DialogAction::BringSaves {
                    port_id: port_id.to_owned(),
                    source: own,
                },
            );
            dialog.cancel_label = "Keep my folder as it is".to_owned();
            self.open_dialog_later(dialog, cx);
            return;
        }
        super::pad::set_game_active(true, &self.controllers_view);
        // The virtual controller has to be there before the port looks for one.
        self.game_active = true;
        self.away_from_game = false;
        self.controllers.set_game_active(true);
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let id = port_id.to_owned();
        let task = format!("launch:{port_id}");
        let name = port_name(self, port_id);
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

    /// Closing a game can take a few seconds, so it happens beside the window.
    pub fn stop_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let id = port_id.to_owned();
        self.set_status(format!("Closing {}…", port_name(self, port_id)), true, cx);
        cx.spawn(async move |this, cx| {
            let target = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { vl_services::install::stop(&target) })
                .await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(message) => {
                    app.running_cache.remove(&id.to_lowercase());
                    let message = super::port_screen::with_port_name(app, message);
                    app.set_status(message, true, cx);
                    app.reload_ports();
                    app.reload_play();
                    app.reload_tools();
                    cx.notify();
                }
                Err(error) => {
                    app.show_info("The game did not close", error);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn uninstall_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        if vl_services::install::is_running(port_id) || self.is_installing_port(port_id) {
            self.show_info(
                "The port is busy",
                "Stop the port, or wait for its install to finish, then uninstall it.",
            );
            cx.notify();
            return;
        }
        self.leave_install_queue(port_id);
        let catalog = self.snapshot.catalog.clone();
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let id = port_id.to_owned();
        let task = format!("uninstall:{port_id}");
        let name = port_name(self, port_id);
        self.start_task(
            &task,
            format!("Uninstalling {name}"),
            Some(port_id),
            RefreshKind::All,
            cx,
            move |reporter| {
                // The saves go with the port's folder; keep a copy in the library first.
                let keep = settings.integer("autoSaveKeep", 5).clamp(1, 50) as usize;
                vl_services::saves_ops::auto_backup(
                    &local_root,
                    &settings,
                    &catalog,
                    &id,
                    "before uninstall",
                    keep,
                )
                .map_err(|error| {
                    format!("Nothing was removed: the saves could not be backed up first ({error})")
                })?;
                reporter.progress(None, "Removing the port's files");
                vl_services::install::uninstall(&local_root, &settings, &id)
            },
        );
    }

    /// Puts the version back that the last update replaced, or the newer one after that.
    pub fn go_back_port(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let catalog = self.snapshot.catalog.clone();
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let id = port_id.to_owned();
        self.start_task(
            &format!("go-back:{port_id}"),
            format!("Changing the version of {}", port_name(self, port_id)),
            Some(port_id),
            RefreshKind::Ports,
            cx,
            move |reporter| {
                vl_services::previous::go_back(&local_root, &settings, &catalog, &id, reporter)
            },
        );
    }

    /// Lets the player show where a port is that they put on this PC themselves.
    pub fn pick_port_folder(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let settings = &self.snapshot.settings;
        let start = vl_services::store::own_copy(settings, port_id)
            .map(|own| own.folder.to_string_lossy().into_owned())
            .or_else(|| settings.game_folder().map(str::to_owned));
        let id = port_id.to_owned();
        self.pick_folder_then(
            "Choose the folder this port is in",
            start,
            cx,
            move |this, folder, cx| this.use_port_folder(&id, &folder, cx),
        );
    }

    pub(super) fn use_port_folder(
        &mut self,
        port_id: &str,
        folder: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        let root = self.snapshot.local_root.clone();
        let name = port_name(self, port_id);
        let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
        else {
            return;
        };
        match vl_services::own_ports::use_folder(
            &root,
            &self.snapshot.settings,
            port_id,
            &recipe,
            folder,
        ) {
            Ok((settings, ready)) => {
                self.leave_install_queue(port_id);
                self.snapshot.settings = settings;
                self.reload_everything();
                self.reload_tools();
                // It is in its place now, so the search has nothing more to say about it.
                if let Ok(mut slot) = self.found_ports.lock()
                    && let Some(found) = slot.as_mut()
                {
                    found.retain(|item| item.port_id != port_id);
                    if let Some(view) = self.find_view.as_mut() {
                        view.found = Some(found.clone());
                    }
                }
                self.set_status(
                    if ready {
                        format!("{name} now starts from {}", folder.display())
                    } else {
                        format!("Press Install to put {name} in {}", folder.display())
                    },
                    true,
                    cx,
                );
                if ready {
                    self.check_port_update_action(port_id, cx);
                }
                if ready
                    && vl_services::own_ports::launcher_copy(
                        &root,
                        &self.snapshot.settings,
                        port_id,
                    )
                {
                    let mut dialog = DialogState::confirm(
                        format!("Remove the other copy of {name}?"),
                        format!(
                            "{name} now starts from your folder. The copy ViceLauncher installed is still there and is not used. Removing it also removes the mods inside it. Its saves are kept in the save library first."
                        ),
                        "Remove it",
                        true,
                        DialogAction::RemoveLauncherCopy {
                            port_id: port_id.to_owned(),
                        },
                    );
                    dialog.cancel_label = "Keep both".to_owned();
                    self.open_dialog_later(dialog, cx);
                }
            }
            Err(error) => {
                self.show_info(format!("{name} was not changed"), error);
                cx.notify();
            }
        }
    }

    /// Searches this PC for ports that were installed without ViceLauncher.
    pub fn scan_for_ports(&mut self, cx: &mut Context<Self>) {
        const TASK: &str = "find-ports";
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let ids: Vec<String> = self.ports.rows.iter().map(|row| row.id.clone()).collect();
        let results = self.found_ports.clone();
        self.start_task(
            TASK,
            "Looking for ports on this PC",
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                let found =
                    vl_services::own_ports::scan(&root, &settings, &catalog, &ids, |folder| {
                        reporter.progress(None, folder.to_owned());
                    });
                let count = found.len();
                if let Ok(mut slot) = results.lock() {
                    *slot = Some(found);
                }
                Ok(match count {
                    0 => "No other ports were found on this PC.".to_owned(),
                    count => format!("Found {}.", count_text(count, "port")),
                })
            },
        );
    }

    pub fn handle_dropped_files(
        &mut self,
        paths: &gpui::ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal_open() || self.onboarding.is_some() {
            return;
        }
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
        let save_port = self
            .save_manager
            .as_ref()
            .map(|view| view.data.port_id.clone())
            .or_else(|| {
                let port = self.tools.as_ref()?.port_id.clone();
                (source.is_file() && vl_services::save_progress::scan_zip(&source).has_saves())
                    .then_some(port)
            });
        if let Some(port_id) = save_port {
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
            if vl_services::mac::ON_MAC {
                self.show_info("No mods on a Mac yet", super::pages::mods::NO_MAC_MODS);
                cx.notify();
                return;
            }
            if super::pages::mods::installed_ports(self).is_empty() {
                self.show_info(
                    "No installed port",
                    "Install a port first, then drop a mod zip or file onto the window.",
                );
                cx.notify();
                return;
            }
            let dialog = self.custom_mod_dialog(source);
            self.open_dialog(dialog, window, cx);
            return;
        }
        self.set_status(format!("Dropped {}", source.display()), true, cx);
    }

    /// Asks which port a picked or dropped mod file is for.
    pub fn custom_mod_dialog(&self, source: PathBuf) -> DialogState {
        let ports = super::pages::mods::installed_ports(self);
        let preferred = ports
            .iter()
            .find(|(id, _)| {
                self.mods_chosen_port
                    .as_ref()
                    .is_some_and(|chosen| chosen.eq_ignore_ascii_case(id))
            })
            .or(ports.first())
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let file = source
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut dialog = DialogState::prompt(
            "Add a mod file",
            format!("Which port is {file} for?"),
            &["Port", "Mod name"],
            &[&preferred, &name],
            "Add mod",
            DialogAction::CustomModPick { source },
        )
        .with_choices(
            ports
                .into_iter()
                .map(|(_, name)| (name.clone(), name))
                .collect(),
        );
        dialog.choice_submits = false;
        dialog
    }

    /// Opens the console, or brings an open one forward when the player asked for it.
    pub fn open_console(&mut self, focus: bool, cx: &mut Context<Self>) {
        if let Some(handle) = self.console_window {
            let alive = handle
                .update(cx, |_, window, _| {
                    if focus {
                        window.activate_window();
                    }
                })
                .is_ok();
            if alive {
                return;
            }
            self.console_window = None;
        }
        if !self.snapshot.settings.boolean("showConsole", true) {
            self.show_info(
                "Console is disabled",
                "Turn on Enable the console window on the General page of Settings to open it.",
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
                focus,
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
        self.check_deps(true, cx);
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

    pub fn ask_truekeys(&mut self, install: bool, cx: &mut Context<Self>) {
        let dialog = if install {
            DialogState::confirm(
                "Install TrueKeys?",
                "TrueKeys has to be in your game folder. It puts its own file in place of amd_fidelityfx_loader_xbox.dll, keeps the game's file beside it, and adds a file with your keys. No other game file is changed, and Remove puts everything back.\n\nIt is made by FiveNine and downloaded from GitHub. Its makers say that some antivirus programs flag it by mistake. If you use Americas Launcher or another launcher with the same game folder, TrueKeys works there too.",
                "Install",
                false,
                DialogAction::InstallTrueKeys,
            )
        } else {
            DialogState::confirm(
                "Remove TrueKeys?",
                "The game's own files are put back, and ports use their own keyboard and mouse controls again. A copy of your keys is kept for the next time.",
                "Remove",
                false,
                DialogAction::RemoveTrueKeys,
            )
        };
        self.open_dialog_later(dialog, cx);
    }

    pub fn change_truekeys(&mut self, install: bool, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        self.start_task(
            "truekeys",
            if install {
                "Installing TrueKeys"
            } else {
                "Removing TrueKeys"
            },
            None,
            RefreshKind::Settings,
            cx,
            move |reporter| {
                if install {
                    vl_services::truekeys::install(&root, &settings, reporter)
                } else {
                    vl_services::truekeys::remove(&root, &settings, reporter)
                }
            },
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
        if let Some(reason) = self.install_all_blocked() {
            self.set_status(reason, true, cx);
            return;
        }
        let catalog = self.snapshot.catalog.clone();
        let mut rows = self.ports.rows.clone();
        if update_only {
            // A version the person chose stays.
            rows.retain(|row| {
                row.installed && pinned_tag(&self.snapshot.settings, &row.id).is_empty()
            });
        }
        let settings = self.snapshot.settings.clone();
        let local_root = self.snapshot.local_root.clone();
        let assets = self.snapshot.assets.clone();
        let task = "bg:install-all";
        let label = if update_only {
            "Updating all ports"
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
                let mut failed: Vec<String> = Vec::new();
                let mut unchecked: Vec<String> = Vec::new();
                let mut skipped = 0usize;
                let total = rows.len().max(1);
                for (index, row) in rows.into_iter().enumerate() {
                    let Some(recipe) = vl_services::store::recipe_for_id(&catalog, &row.id) else {
                        continue;
                    };
                    reporter.progress(
                        Some(index as f64 * 100.0 / total as f64),
                        format!("{} ({} of {total})", row.name, index + 1),
                    );
                    if update_only {
                        let info = vl_services::updater::check_port_update(
                            &local_root,
                            &settings,
                            &catalog,
                            &row.id,
                            &row.installed_ref,
                        );
                        match info {
                            // Nobody wants the version back they just went back from.
                            Ok(info)
                                if info.update_available
                                    && !vl_services::previous::went_back_from(
                                        &local_root,
                                        &settings,
                                        &row.id,
                                        &info.latest,
                                    ) => {}
                            Ok(_) => continue,
                            Err(_) => {
                                unchecked.push(row.name);
                                continue;
                            }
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
                    let cancelled = result
                        .as_ref()
                        .is_err_and(|error| error == vl_services::install::INSTALL_CANCELLED);
                    child.clone().done(result, RefreshKind::Ports);
                    if ok {
                        done_count += 1;
                    } else if cancelled {
                        skipped += 1;
                    } else {
                        failed.push(row.name);
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
                let mut parts = Vec::new();
                if stop.load(Ordering::SeqCst) {
                    parts.push("Stopped".to_owned());
                }
                if done_count > 0 {
                    let done = if update_only { "updated" } else { "installed" };
                    parts.push(format!("{} {done}", count_text(done_count, "port")));
                }
                if skipped > 0 {
                    parts.push(format!("{skipped} skipped"));
                }
                if !failed.is_empty() {
                    parts.push(format!("failed: {}", failed.join(", ")));
                }
                if !unchecked.is_empty() {
                    parts.push(format!("could not check: {}", unchecked.join(", ")));
                }
                let message = if !parts.is_empty() {
                    parts.join(" · ")
                } else if update_only {
                    "Every installed port is up to date".to_owned()
                } else {
                    "Nothing to install".to_owned()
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

    /// Pins a release tag for the next install; an empty tag follows releases again.
    pub fn pin_port_version(&mut self, port_id: &str, tag: &str, cx: &mut Context<Self>) {
        let tag = Some(tag.trim()).filter(|tag| !tag.is_empty());
        match vl_services::updater::set_port_version(&self.snapshot.local_root, port_id, tag) {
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

    /// Picking the order that is on already turns it round.
    pub fn sort_ports_by(&mut self, sort: PortsSort) {
        self.ports_sort_up = self.ports_sort == sort && !self.ports_sort_up;
        self.ports_sort = sort;
    }

    pub fn visible_ports(&self) -> Vec<&vl_services::ports::PortRow> {
        let query = self.ports_search.trim().to_lowercase();
        let windows = cfg!(target_os = "windows");
        let mut rows: Vec<&vl_services::ports::PortRow> = self
            .ports
            .rows
            .iter()
            .filter(|row| {
                // A Mac lists the ports for other systems too.
                if !self.ports_show_incompatible
                    && !row.installed
                    && vl_services::score::other_system(row).is_none()
                    && !vl_services::score::supported_here(row, &self.ports.rig, windows)
                {
                    return false;
                }
                match self.ports_filter {
                    PortsFilter::All => true,
                    PortsFilter::Installed => row.installed,
                    PortsFilter::Update => self.port_needs_update(row),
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
        if self.ports_sort_up {
            rows.reverse();
        }
        // The full list starts with what is on this PC; the order holds inside both parts.
        if self.ports_filter == PortsFilter::All {
            rows.sort_by_key(|row| !row.installed);
        }
        rows
    }

    /// What the main button of a port says and whether it works (`MainWindow.UpdateActions`).
    pub fn port_primary_state(&self, row: &vl_services::ports::PortRow) -> PortPrimary {
        let button = |label: &str, tip: &'static str| PortPrimary {
            label: label.to_owned(),
            enabled: true,
            tip,
            does: PrimaryDoes::Install,
        };
        if vl_services::install::is_running(&row.id) || row.phase == "Running" {
            return PortPrimary {
                does: PrimaryDoes::Stop,
                ..button("Stop", "")
            };
        }
        if self.is_installing_port(&row.id) {
            return PortPrimary {
                does: PrimaryDoes::Cancel,
                ..button("Cancel", "")
            };
        }
        if self.tasks.contains_key(&format!("uninstall:{}", row.id)) {
            return PortPrimary {
                enabled: false,
                ..button("Uninstalling…", "")
            };
        }
        if cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
            return PortPrimary {
                enabled: false,
                ..button(
                    "Linux only",
                    "This is a native Linux build; install it on a Linux machine.",
                )
            };
        }
        if let Some(systems) = vl_services::score::other_system(row) {
            return PortPrimary {
                enabled: false,
                ..button(systems, "This port has no Mac version.")
            };
        }
        if !row.installed && vl_services::score::mac_block(row).is_some() {
            return PortPrimary {
                enabled: false,
                ..button("Not for this Mac", "The port's page says what it needs.")
            };
        }
        if self.queued_install_position(&row.id).is_some() {
            return PortPrimary {
                does: PrimaryDoes::Cancel,
                ..button(
                    "Leave queue",
                    "This port is waiting for its turn to install",
                )
            };
        }
        if row.installed {
            let pin = pinned_tag(&self.snapshot.settings, &row.id);
            if !pin.is_empty() && !pin.eq_ignore_ascii_case(row.installed_ref.trim()) {
                return PortPrimary {
                    does: PrimaryDoes::Update,
                    ..button("Update", "Installs the release you picked")
                };
            }
            let mods = self
                .mods
                .installed
                .iter()
                .filter(|item| item.port_id.eq_ignore_ascii_case(&row.id))
                .count();
            let label = match mods {
                0 => "Launch".to_owned(),
                count => format!("Launch ({})", count_text(count, "mod")),
            };
            return PortPrimary {
                does: PrimaryDoes::Launch,
                ..button(&label, "")
            };
        }
        let recipe = row
            .recipe
            .as_ref()
            .filter(|recipe| !recipe.source.kind.eq_ignore_ascii_case("manual"));
        if recipe.is_none() {
            let linked = !row.repo.trim().is_empty()
                || row
                    .recipe
                    .as_ref()
                    .is_some_and(|recipe| !recipe.homepage.trim().is_empty());
            return if linked {
                PortPrimary {
                    does: PrimaryDoes::OpenRepo,
                    ..button(
                        "Open repository",
                        "This port has no automatic install: build it with the project's own steps.",
                    )
                }
            } else {
                PortPrimary {
                    enabled: false,
                    ..button(
                        "Not supported yet",
                        "PortWatch lists this build, but it has no public repository or install recipe yet.",
                    )
                }
            };
        }
        if self.snapshot.settings.game_folder().is_none() && !row.mac_only() {
            return PortPrimary {
                enabled: false,
                ..button("Install", "Pick your GTA VI game folder in Settings first.")
            };
        }
        if matches!(row.phase.as_str(), "Failed" | "Cancelled") {
            return button("Retry install", "");
        }
        button("Install", "")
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

    /// Plays a port's Native version from now on, or its Classic one.
    pub fn choose_engine(&mut self, port_id: &str, native: bool, cx: &mut Context<Self>) {
        let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
        else {
            return;
        };
        let Some(flag) = vl_services::install::engine_flag(&recipe) else {
            return;
        };
        let classic = flag.value.as_str().unwrap_or("classic");
        let (root, settings) = (&self.snapshot.local_root, &self.snapshot.settings);
        let mut options = vl_services::store::load_options(root, settings, port_id);
        options.insert(flag.key.clone(), Value::String("1".to_owned()));
        options.insert(
            format!("{}:value", flag.key),
            Value::String(if native { "native" } else { classic }.to_owned()),
        );
        if let Err(error) = vl_services::store::save_options(root, settings, port_id, &options) {
            self.show_info("Could not save the option", error.to_string());
        }
        self.refresh_engines();
        cx.notify();
    }

    /// Reads again which version each port plays; the options change it too.
    pub(super) fn refresh_engines(&mut self) {
        for row in &mut self.ports.rows {
            row.native = row.recipe.as_ref().and_then(|recipe| {
                vl_services::install::plays_native(
                    &self.snapshot.local_root,
                    &self.snapshot.settings,
                    &row.id,
                    recipe,
                )
            });
        }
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

    /// Picks one of the five picture presets for a port.
    pub fn apply_quality(&mut self, port_id: &str, level: usize, cx: &mut Context<Self>) {
        let (root, settings) = (&self.snapshot.local_root, &self.snapshot.settings);
        let Some(recipe) = vl_services::store::recipe_for_id(&self.snapshot.catalog, port_id)
        else {
            return;
        };
        let options = vl_services::store::load_options(root, settings, port_id);
        let flags = vl_services::store::effective_flags(root, settings, port_id, &recipe);
        let map = vl_services::quality::apply(&options, &flags, &self.ports.rig, level);
        self.save_launch_options(port_id, &map, true, cx);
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
        // A profile replaces the whole option set, and Default falls back to the recipe's own. A
        // saved preset that only carries arguments leaves the options as they are, and so does
        // switching a preset off.
        let saved = prefs.presets.iter().find(|preset| {
            preset
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|preset_name| preset_name.eq_ignore_ascii_case(name))
        });
        let keep_options =
            was_active || saved.is_some_and(|preset| preset.get("options").is_none());
        let preset_options = saved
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
        prefs.active_preset = next_active.to_owned();
        let saved = if keep_options {
            Ok(())
        } else {
            vl_services::store::save_options(&root, &settings, port_id, &map)
        }
        .and_then(|()| vl_services::store::save_prefs(&root, &settings, port_id, &prefs));
        if let Err(error) = saved {
            self.show_info("Could not change the preset", error.to_string());
            cx.notify();
            return;
        }
        self.reload_tools();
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

    pub fn delete_launch_preset(&mut self, port_id: &str, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mut prefs = vl_services::store::load_prefs(&root, &settings, port_id);
        prefs.presets.retain(|preset| {
            preset
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_lowercase()
                != name.to_lowercase()
        });
        if prefs.active_preset.eq_ignore_ascii_case(name) {
            prefs.active_preset.clear();
        }
        match vl_services::store::save_prefs(&root, &settings, port_id, &prefs) {
            Ok(()) => self.set_status(format!("Preset {name} deleted"), true, cx),
            Err(error) => {
                self.show_info("Could not delete the preset", error.to_string());
                cx.notify();
            }
        }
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
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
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
        let name = port_name(self, port_id);
        let msg = if pinned {
            format!("{name} unpinned")
        } else {
            format!("{name} pinned to Play")
        };
        self.set_status(msg, true, cx);
    }

    /// Keeps a port in the list of this PC, even when PortWatch no longer has it.
    pub fn toggle_kept(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let name = port_name(self, port_id);
        let mut ids = vl_services::ports::kept_ports(&self.snapshot.settings);
        let before = ids.len();
        ids.retain(|id| !id.eq_ignore_ascii_case(port_id));
        let keep = ids.len() == before;
        if keep {
            ids.push(port_id.to_owned());
        }
        self.set_setting(vl_services::ports::KEPT_PORTS, json!(ids), cx);
        if vl_services::ports::is_kept(&self.snapshot.settings, port_id) != keep {
            return;
        }
        self.reload_ports();
        let text = if keep {
            format!("{name} stays in your list for good")
        } else {
            format!("{name} follows PortWatch's list again")
        };
        self.set_status(text, true, cx);
    }

    /// Reads the open reports on a port's own project page.
    pub fn load_port_issues(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.ports.find(port_id) else {
            return;
        };
        let (id, repo, installed) = (
            row.id.to_lowercase(),
            row.repo.clone(),
            row.installed_ref.clone(),
        );
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let slot = self.port_issues.clone();
        self.start_task(
            "port-issues",
            "Reading the reports of this port",
            None,
            RefreshKind::None,
            cx,
            move |_| {
                let found = vl_services::port_issues::fetch(&root, &settings, &repo, &installed)?;
                let text = match found.len() {
                    0 => "No open reports.".to_owned(),
                    1 => "1 open report.".to_owned(),
                    count => format!("{count} open reports."),
                };
                if let Ok(mut slot) = slot.lock() {
                    slot.insert(id, found);
                }
                Ok(text)
            },
        );
    }

    /// Copies the shared settings of one port to another.
    pub fn copy_port_settings(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let (root, settings) = (&self.snapshot.local_root, &self.snapshot.settings);
        let catalog = &self.snapshot.catalog;
        let Some(recipe) = vl_services::store::recipe_for_id(catalog, from) else {
            return;
        };
        let flags = vl_services::store::effective_flags(root, settings, from, &recipe);
        let options = vl_services::store::load_options(root, settings, from);
        let shared = vl_services::option_sync::shared(&flags, &options);
        let name = port_name(self, to);
        match vl_services::option_sync::copy(root, settings, catalog, &shared, to) {
            Ok(count) => {
                self.reload_tools();
                let text = if count == 1 {
                    format!("1 setting copied to {name}")
                } else {
                    format!("{count} settings copied to {name}")
                };
                self.set_status(text, true, cx);
            }
            Err(error) => {
                self.show_info("Could not copy the settings", error);
                cx.notify();
            }
        }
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
        let url = if !repo.is_empty() {
            repo_web(&repo)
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
        let Some(row) = self.ports.find(port_id).cloned() else {
            return;
        };
        if !row.installed {
            self.show_info(
                "Not installed yet",
                "Install the port first; the shortcut starts it through ViceLauncher.",
            );
            cx.notify();
            return;
        }
        match vl_services::ports::create_shortcut(&row.id, &row.name) {
            Ok(path) => self.set_status(format!("Shortcut saved to {}", path.display()), true, cx),
            Err(error) => {
                self.show_info("Could not create the shortcut", error);
                cx.notify();
            }
        }
    }

    /// Puts a port, or the launcher itself, into the Steam library, or takes it out again.
    pub fn toggle_steam(&mut self, port_id: Option<&str>, cx: &mut Context<Self>) {
        let name = match port_id {
            Some(id) => match self.ports.find(id) {
                Some(row) if !row.name.trim().is_empty() => row.name.clone(),
                _ => id.to_owned(),
            },
            None => "ViceLauncher".to_owned(),
        };
        let taking_out = self.steam.has(port_id);
        let port_id = port_id.map(str::to_owned);
        let renderer = cx.svg_renderer();
        let logo = self
            .snapshot
            .assets
            .as_ref()
            .and_then(|assets| super::assets::resolve_asset_file(assets.root(), "logo.png"));
        self.start_task(
            &format!("steam:{}", port_id.as_deref().unwrap_or("launcher")),
            if taking_out {
                format!("Taking {name} out of Steam")
            } else {
                format!("Adding {name} to Steam")
            },
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                if taking_out {
                    return vl_services::steam::remove(port_id.as_deref(), &name);
                }
                reporter.progress(None, "Drawing the artwork");
                let mut art = super::art::steam_artwork(
                    port_id.as_deref().unwrap_or("vicelauncher"),
                    &name,
                    &renderer,
                );
                if port_id.is_none()
                    && let Some(icon) = logo.and_then(|path| std::fs::read(path).ok())
                {
                    art.icon = icon;
                }
                vl_services::steam::add(port_id.as_deref(), &name, &art)
            },
        );
    }

    /// Follows the full-screen choice at once; the larger text comes with the next start.
    pub fn choose_big_screen(&mut self, choice: &'static str, cx: &mut Context<Self>) {
        self.set_setting("bigScreen", json!(choice), cx);
        let wanted = vl_services::device::big_screen(&self.snapshot.settings);
        self.with_main_window(cx, move |window, _| {
            if window.is_fullscreen() != wanted {
                window.toggle_fullscreen();
            }
        });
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
        self.start_task(&task, format!("Scanning {}", port_name(self, port_id)), None, RefreshKind::None, cx, move |reporter| {
            let dir = match vl_services::store::own_copy(&settings, &id) {
                Some(own) if own.is_shared(&settings) && own.program.is_file() => own.program,
                _ => vl_services::store::app_dir(&local_root, &settings, &id),
            };
            if !dir.exists() {
                return Err("Install the port first.".to_owned());
            }
            reporter.progress(None, "Checking the port's files for viruses");
            match vl_services::virus::scan(&dir) {
                vl_services::virus::Verdict::Clean => {
                    let _ = vl_services::store::update_state(
                        &local_root,
                        &settings,
                        &id,
                        &[
                            ("scannedUtc", json!(vl_services::store::now_iso())),
                            ("scanNote", Value::Null),
                        ],
                    );
                    Ok("The virus check found no threats.".to_owned())
                }
                vl_services::virus::Verdict::Unchecked(why) => {
                    Err(format!("The virus check could not run: {why}."))
                }
                vl_services::virus::Verdict::Threat(found) => Err(format!(
                    "{found} in this port. Nothing was removed. Uninstall the port, or ask its author if this is a mistake."
                )),
            }
        });
    }

    pub fn check_port_update_action(&mut self, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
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
            format!("Checking releases for {}", port_name(self, port_id)),
            None,
            RefreshKind::None,
            cx,
            move |reporter| {
                reporter.progress(None, "Reading releases");
                let info = vl_services::updater::check_port_update(
                    &local_root,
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

    pub fn refresh_mods_live(&mut self, force: bool, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let assets = self.snapshot.assets.clone();
        self.start_task(
            if force {
                "mods-refresh"
            } else {
                "bg:mods-refresh"
            },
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
                    force,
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
        let engine = self.engine_for_new_mods(&port_id);
        let task = format!("mod-install:{mod_id}:{port_id}");
        self.start_task(
            &task,
            format!("Adding mod to {}", port_name(self, &port_id)),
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
                    &engine,
                    reporter,
                )
            },
        );
    }

    /// The version of a port that mods added now are for, from the choice beside the list.
    fn engine_for_new_mods(&self, port_id: &str) -> String {
        let native = self
            .ports
            .rows
            .iter()
            .find(|row| row.id.eq_ignore_ascii_case(port_id))
            .and_then(|row| row.native);
        let chosen = self.snapshot.settings.string(NEW_MODS_FOR).unwrap_or("");
        match (native, chosen) {
            (Some(_), "native" | "classic") => chosen,
            (Some(true), "current") => "native",
            (Some(false), "current") => "classic",
            _ => "",
        }
        .to_owned()
    }

    /// Says which version of a port a mod is for.
    pub fn set_mod_engine(
        &mut self,
        mod_id: &str,
        port_id: &str,
        engine: &str,
        cx: &mut Context<Self>,
    ) {
        match vl_services::mods_actions::set_engine(
            &self.snapshot.local_root,
            port_id,
            mod_id,
            engine,
        ) {
            Ok(()) => {
                for item in &mut self.mods.installed {
                    if item.port_id.eq_ignore_ascii_case(port_id)
                        && item.mod_id.eq_ignore_ascii_case(mod_id)
                    {
                        item.engine = engine.to_owned();
                    }
                }
            }
            Err(error) => self.show_info("Could not change the mod", error),
        }
        cx.notify();
    }

    pub fn remove_mod_action(&mut self, mod_id: &str, port_id: &str, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let mod_id = mod_id.to_owned();
        let port_id = port_id.to_owned();
        let task = format!("mod-remove:{mod_id}:{port_id}");
        self.start_task(
            &task,
            format!("Removing mod from {}", port_name(self, &port_id)),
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

    pub fn switch_mod_action(
        &mut self,
        mod_id: &str,
        port_id: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let (mod_id, port_id) = (mod_id.to_owned(), port_id.to_owned());
        self.start_task(
            &format!("mod-switch:{mod_id}:{port_id}"),
            if on {
                "Switching mod on"
            } else {
                "Switching mod off"
            },
            None,
            RefreshKind::All,
            cx,
            move |_| {
                vl_services::mods_actions::set_enabled(
                    &local_root,
                    &settings,
                    &port_id,
                    &mod_id,
                    on,
                )
            },
        );
    }

    /// Switches a port to a saved set; no name means every mod off.
    pub fn use_mod_set(&mut self, port_id: &str, name: Option<&str>, cx: &mut Context<Self>) {
        let set = match name {
            Some(name) => self
                .mod_sets
                .iter()
                .find(|set| set.port.eq_ignore_ascii_case(port_id) && set.name == name)
                .cloned(),
            None => Some(vl_services::mod_sets::ModSet {
                port: port_id.to_owned(),
                name: "No mods".to_owned(),
                on: Vec::new(),
            }),
        };
        let Some(set) = set else {
            return;
        };
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        self.start_task(
            &format!("mod-set:{port_id}"),
            format!("Switching to {}", set.name),
            None,
            RefreshKind::All,
            cx,
            move |reporter| vl_services::mod_sets::apply(&local_root, &settings, &set, reporter),
        );
    }

    pub fn delete_mod_set(&mut self, port_id: &str, name: &str, cx: &mut Context<Self>) {
        match vl_services::mod_sets::delete(&self.snapshot.local_root, port_id, name) {
            Ok(message) => {
                self.reload_mods();
                self.set_status(message, true, cx);
            }
            Err(error) => {
                self.show_info("Could not delete the set", error);
                cx.notify();
            }
        }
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
        let port_id = port_id.to_owned();
        let name = name.to_owned();
        let engine = self.engine_for_new_mods(&port_id);
        let task = format!("mod-custom:{port_id}");
        self.start_task(
            &task,
            format!("Adding custom mod to {}", port_name(self, &port_id)),
            None,
            RefreshKind::All,
            cx,
            move |reporter| {
                vl_services::mods_actions::install_custom(
                    &local_root,
                    &settings,
                    &port_id,
                    &source,
                    &name,
                    &engine,
                    reporter,
                )
            },
        );
    }

    // ---- save manager actions --------------------------------------------------------------------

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

    pub fn import_save_zip_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        self.pick_file_then(
            "Import a save zip",
            &[("Save zip", &["zip"])],
            cx,
            move |this, source, cx| {
                if source.is_file() {
                    this.open_dialog_later(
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
                        cx,
                    );
                }
            },
        );
    }

    pub fn import_save_folder_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let port_id = view.data.port_id.clone();
        self.pick_folder_then("Import a save folder", None, cx, move |this, source, cx| {
            this.open_dialog_later(
                DialogState::prompt(
                    "Import save folder",
                    format!("Import {}", source.display()),
                    &["Name", "Note"],
                    &["Imported save", ""],
                    "Import",
                    DialogAction::ImportSave { port_id, source },
                ),
                cx,
            );
        });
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
        self.pick_folder_then(
            "Choose the port's save folder",
            Some(start),
            cx,
            move |this, folder, cx| {
                let root = this.snapshot.local_root.clone();
                match vl_services::saves_ops::set_save_folder(
                    &root,
                    &catalog,
                    &port_id,
                    Some(&folder.to_string_lossy()),
                ) {
                    Ok(settings) => {
                        this.snapshot.settings = settings;
                        this.reload_save_manager();
                        this.set_status(
                            format!("Save folder set to {}", folder.display()),
                            true,
                            cx,
                        );
                    }
                    Err(error) => {
                        this.show_info("Could not change the save folder", error);
                        cx.notify();
                    }
                }
            },
        );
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

    /// Restoring replaces the live saves, so say whose they are first.
    pub fn confirm_restore_save(
        &mut self,
        port_id: &str,
        slot: &str,
        auto: bool,
        created: &str,
        cx: &mut Context<Self>,
    ) {
        let owners: Vec<String> = vl_services::saves_ops::save_folder_owners(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            &self.snapshot.catalog,
            port_id,
        )
        .into_iter()
        .filter(|owner| !owner.eq_ignore_ascii_case(port_id))
        .map(|owner| {
            self.ports
                .find(&owner)
                .map_or(owner.clone(), |row| row.name.clone())
        })
        .collect();
        let from = if created.trim().is_empty() {
            "this backup".to_owned()
        } else {
            format!("the backup from {}", created.trim())
        };
        let shared = if owners.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nThis save folder is also used by: {}. Restoring here replaces their saves too.",
                owners.join(", ")
            )
        };
        self.queue_dialog(DialogState::confirm(
            "Restore this save?",
            format!(
                "Replace this port's saves with {from}? The saves in place now are kept as a backup first.{shared}"
            ),
            "Restore",
            false,
            DialogAction::RestoreSave {
                port_id: port_id.to_owned(),
                slot: slot.to_owned(),
                auto,
            },
        ));
        cx.notify();
    }

    pub fn export_save_slot(
        &mut self,
        port_id: &str,
        slot: &str,
        auto: bool,
        cx: &mut Context<Self>,
    ) {
        let port_id = port_id.to_owned();
        let slot = slot.to_owned();
        let default_name = if slot.to_lowercase().ends_with(".zip") {
            slot.clone()
        } else {
            format!("{slot}.zip")
        };
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        self.pick_save_file_then("Export save", default_name, cx, move |this, target, cx| {
            let result = if auto {
                vl_services::saves_ops::export_auto(&root, &settings, &port_id, &slot, &target)
            } else {
                vl_services::saves_ops::export_slot(
                    &root, &settings, &catalog, &port_id, &slot, &target,
                )
            };
            match result {
                Ok(message) => this.set_status(message, true, cx),
                Err(error) => {
                    this.show_info("Could not export the save", error);
                    cx.notify();
                }
            }
        });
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
        let (port_id, name) = (port_id.to_owned(), name.to_owned());
        // It may have to be downloaded first; one at a time.
        const TASK: &str = "premade-save";
        if self.tasks.contains_key(TASK) {
            return;
        }
        let label = format!("Adding “{name}”…");
        self.tasks.insert(
            TASK.to_owned(),
            TaskView {
                label: label.clone(),
                detail: String::new(),
                percent: None,
            },
        );
        self.set_status(label, true, cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    vl_services::saves_ops::add_premade(
                        &root,
                        &settings,
                        &catalog,
                        assets.as_ref(),
                        &port_id,
                        &name,
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.tasks.remove(TASK);
                match result {
                    Ok(message) => {
                        app.reload_save_manager();
                        app.set_status(message, true, cx);
                    }
                    Err(error) => {
                        app.show_info("Could not add the save", error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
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

    pub fn toggle_save_sync(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let enabled = !view.data.sync_enabled;
        let choices = view.data.sync_choices.clone();
        let port_ids: Vec<String> = view
            .data
            .sync_ports
            .iter()
            .map(|row| row.port_id.clone())
            .collect();
        if enabled && choices.is_empty() {
            self.show_info(
                "No saves to sync yet",
                "Keep a port's current save first, then turn on Save sync.",
            );
            cx.notify();
            return;
        }
        let root = self.snapshot.local_root.clone();
        let result = if enabled && choices.len() == 1 {
            let choice = &choices[0];
            let parsed = choice
                .key
                .split_once('/')
                .map(|(owner, archive)| (owner.to_owned(), archive.to_owned()));
            match parsed {
                Some((owner, archive)) => {
                    vl_services::saves_ops::set_save_sync_enabled(&root, true).and_then(|_| {
                        vl_services::saves_ops::set_save_sync_all(
                            &root,
                            &port_ids,
                            Some((&owner, &archive)),
                        )
                    })
                }
                None => Err("That save cannot be used for syncing.".to_owned()),
            }
        } else {
            vl_services::saves_ops::set_save_sync_enabled(&root, enabled)
        };
        match result {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.reload_save_manager();
                if !enabled {
                    self.set_status("Save sync is OFF.", true, cx);
                    return;
                }
                let assigned: Vec<String> = self
                    .save_manager
                    .as_ref()
                    .map(|view| {
                        view.data
                            .sync_ports
                            .iter()
                            .filter(|row| !row.key.is_empty() && !row.missing)
                            .map(|row| row.port_id.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                if assigned.is_empty() {
                    self.set_status(
                        "Save sync is on. Choose which save each port should use.",
                        true,
                        cx,
                    );
                } else {
                    self.sync_save_ports_action(assigned, cx);
                }
            }
            Err(error) => {
                self.show_info("Could not change save sync", error);
                cx.notify();
            }
        }
    }

    pub fn open_sync_save_dialog(
        &mut self,
        port_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &self.save_manager else {
            return;
        };
        let Some(row) = view
            .data
            .sync_ports
            .iter()
            .find(|row| row.port_id.eq_ignore_ascii_case(port_id))
            .cloned()
        else {
            return;
        };
        let choices: Vec<(String, String)> = view
            .data
            .sync_choices
            .iter()
            .map(|choice| {
                let mark = if choice.key.eq_ignore_ascii_case(&row.key) {
                    "✓ "
                } else {
                    ""
                };
                (format!("{mark}{}", choice.label), choice.key.clone())
            })
            .collect();
        if choices.is_empty() {
            self.show_info(
                "No saves to sync yet",
                "Keep a port's current save first, then choose it here.",
            );
            cx.notify();
            return;
        }
        let current = if row.missing {
            row.key.clone()
        } else {
            row.label.clone()
        };
        let dialog = DialogState::prompt(
            format!("Choose save for {}", row.port_name),
            "Pick which kept save this port should use. Its current save folder is backed up automatically before it is replaced.",
            &["Save"],
            &[&current],
            "Use save",
            DialogAction::PickSyncSave {
                port_id: row.port_id.clone(),
            },
        )
        .with_choices(choices);
        self.open_dialog(dialog, window, cx);
    }

    pub fn sync_save_ports_action(&mut self, ports: Vec<String>, cx: &mut Context<Self>) {
        if ports.is_empty() {
            self.set_status("Choose a save for at least one port.", true, cx);
            return;
        }
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        self.start_task(
            "save-sync",
            "Syncing saves",
            None,
            RefreshKind::Saves,
            cx,
            move |reporter| {
                let mut synced = 0usize;
                let mut errors = Vec::new();
                for port in &ports {
                    match vl_services::saves_ops::sync_port_save(
                        &local_root,
                        &settings,
                        &catalog,
                        port,
                        reporter,
                    ) {
                        Ok(_) => synced += 1,
                        Err(error) => errors.push(error),
                    }
                }
                if errors.is_empty() {
                    Ok(if synced == 1 {
                        "Synced 1 port.".to_owned()
                    } else {
                        format!("Synced {synced} ports.")
                    })
                } else {
                    Err(errors.join(" "))
                }
            },
        );
    }

    // ---- tools -----------------------------------------------------------------------------------

    pub fn open_tools(&mut self, port_id: &str, cx: &mut Context<Self>) {
        self.search_target = None;
        self.launch_menu = None;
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
        self.options_view = None;
        self.save_manager = None;
        self.find_view = None;
        self.layout_view = None;
        self.tools = Some(ToolsView {
            port_id: port_id.to_owned(),
            port_name: name,
            ..Default::default()
        });
        super::pad::reset_focus();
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
        let today = vl_services::sessions::local_day(now);
        let window = match self.sessions_filter_range {
            1 => Some(7),
            2 => Some(30),
            3 => Some(91),
            _ => None,
        };
        let named = |report: &vl_services::sessions::SessionReport| {
            let mut report = report.clone();
            // A port has one name, also for runs from before it was renamed.
            if let Some(row) = self.ports.find(&report.port_id) {
                report.port_name = row.name.clone();
            }
            report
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
                Some(days) if report.started > 0.0 => {
                    today - vl_services::sessions::local_day(report.started) < days
                }
                _ => true,
            })
            .map(named)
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
            4 => {
                let evenness = |report: &vl_services::sessions::SessionReport| {
                    if report.avg_fps > 0.0 {
                        report.low1_fps / report.avg_fps
                    } else {
                        0.0
                    }
                };
                reports.sort_by(|a, b| evenness(b).total_cmp(&evenness(a)));
            }
            _ => reports.sort_by(|a, b| {
                b.started
                    .partial_cmp(&a.started)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }
        reports
    }

    /// Opens the Mods page on a port's own mods.
    pub(super) fn show_mods_of(&mut self, port_id: &str, cx: &mut Context<Self>) {
        self.launch_menu = None;
        self.mods_chosen_port = Some(port_id.to_owned());
        self.mods_detail = None;
        self.mod_settings = None;
        self.select_app_tab(Tab::Mods, cx);
    }

    /// Opens a session's report from another page.
    pub(super) fn show_session(&mut self, key: &str, cx: &mut Context<Self>) {
        self.select_app_tab(Tab::Statistics, cx);
        self.open_session(key, cx);
    }

    pub fn open_session(&mut self, key: &str, cx: &mut Context<Self>) {
        self.sessions_detail = Some(key.to_owned());
        self.sessions_compare.clear();
        super::pad::reset_focus();
        cx.notify();
    }

    /// Picks a session to compare, or puts it back. The second pick opens the comparison.
    pub fn pick_session(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.sessions_compare.iter().position(|known| known == key) {
            self.sessions_compare.remove(index);
        } else {
            self.sessions_compare.truncate(1);
            self.sessions_compare.push(key.to_owned());
            if self.sessions_compare.len() == 2 {
                super::pad::reset_focus();
            }
        }
        cx.notify();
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
        let port_results = self.port_update_results.clone();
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
                let installed: Vec<_> = rows.iter().filter(|row| row.installed).collect();
                for (index, row) in installed.iter().enumerate() {
                    reporter.progress(
                        Some((index + 1) as f64 * 100.0 / (installed.len() + 1) as f64),
                        format!("Checking {}", row.name),
                    );
                    match vl_services::updater::check_port_update(
                        &local_root,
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
                            if let Ok(mut guard) = port_results.lock() {
                                guard.insert(row.id.clone(), info);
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
                        "Could not check {} · {rate}",
                        count_text(failed, "installed port")
                    ));
                } else if failed > 0 {
                    lines.push(format!(
                        "Could not check {}.",
                        count_text(failed, "installed port")
                    ));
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
        let modifiers = event.keystroke.modifiers;
        // AltGr arrives as Ctrl+Alt and types a character.
        let alt_gr = modifiers.control && modifiers.alt && event.keystroke.key_char.is_some();
        let ctrl = super::app::shortcut_key(&modifiers) && !alt_gr;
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
                        let col = before[newline + 1..].chars().count();
                        let prev_start = before[..newline].rfind('\n').map(|i| i + 1).unwrap_or(0);
                        dialog.cursor = before[..prev_start].chars().count()
                            + col.min(before[prev_start..newline].chars().count());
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
                    let step = if modifiers.shift { count - 1 } else { 1 };
                    dialog.active_field = (dialog.active_field + step) % count;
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
                    && let multiline = dialog.active_multiline()
                    && let Some(field) = dialog.fields.get_mut(dialog.active_field)
                {
                    let text = if multiline {
                        text.replace("\r\n", "\n")
                    } else {
                        text.split(['\r', '\n']).collect::<Vec<_>>().join("")
                    };
                    let mut cursor = dialog.cursor;
                    Self::insert_text_at_cursor(&mut field.value, &mut cursor, &text);
                    dialog.cursor = cursor;
                }
                cx.notify();
            }
            // There is no text selection: these take the whole field.
            "c" | "x" if ctrl => {
                if let Some(field) = dialog.fields.get_mut(dialog.active_field)
                    && !field.value.is_empty()
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(field.value.clone()));
                    if key == "x" {
                        field.value.clear();
                        dialog.cursor = 0;
                    }
                }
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
                    && (alt_gr || !super::app::alt_blocks(&modifiers))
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
            DialogAction::CustomOptions => {
                self.set_custom_options(
                    vl_services::custom_import::parse(&value(0), None),
                    "Typed",
                    cx,
                );
            }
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
            DialogAction::BringSaves { port_id, source } => {
                let root = self.snapshot.local_root.clone();
                // Asked again if the copy fails.
                match vl_services::saves_ops::set_asked_about_saves(&root, &port_id, false) {
                    Ok(settings) => self.snapshot.settings = settings,
                    Err(error) => {
                        self.show_info("Could not save your settings", error);
                        cx.notify();
                        return;
                    }
                }
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                let task = format!("save-import:{port_id}");
                self.start_task(
                    &task,
                    "Copying saves",
                    None,
                    RefreshKind::Saves,
                    cx,
                    move |reporter| {
                        vl_services::saves_ops::import_saves(
                            &root, &settings, &catalog, &port_id, &source, reporter,
                        )
                        .map(|_| "Saves copied. Press Play to start.".to_owned())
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
            DialogAction::PickSyncSave { port_id } => {
                let raw = value(0);
                let key = self.save_manager.as_ref().and_then(|view| {
                    view.data
                        .sync_choices
                        .iter()
                        .find(|choice| {
                            choice.key.eq_ignore_ascii_case(&raw)
                                || choice.label.eq_ignore_ascii_case(&raw)
                        })
                        .map(|choice| choice.key.clone())
                });
                let Some(key) = key else {
                    self.show_info(
                        "Pick a save",
                        "Choose one of the saves listed in the dialog.",
                    );
                    cx.notify();
                    return;
                };
                let Some((owner, archive)) = key.split_once('/') else {
                    return;
                };
                let root = self.snapshot.local_root.clone();
                match vl_services::saves_ops::set_save_sync_assignment(
                    &root,
                    &port_id,
                    Some((owner, archive)),
                ) {
                    Ok(settings) => {
                        self.snapshot.settings = settings;
                        self.reload_save_manager();
                        self.sync_save_ports_action(vec![port_id], cx);
                    }
                    Err(error) => {
                        self.show_info("Could not choose the save", error);
                        cx.notify();
                    }
                }
            }
            DialogAction::ModSettingValue { file, setting } => {
                let value = dialog.fields.first().map(|field| field.value.clone());
                self.change_mod_setting(&file, &setting, &value.unwrap_or_default(), cx);
            }
            DialogAction::CustomModPick { source } => {
                let port = value(0);
                let name = value(1);
                let Some((port_id, _)) = super::pages::mods::installed_ports(self)
                    .into_iter()
                    .find(|(id, name)| {
                        id.eq_ignore_ascii_case(&port) || name.trim().eq_ignore_ascii_case(&port)
                    })
                else {
                    self.show_info(
                        "Pick a port",
                        "Choose one of your installed ports for this mod.",
                    );
                    cx.notify();
                    return;
                };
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
            DialogAction::RemoveLauncherCopy { port_id } => {
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                let task = format!("uninstall:{port_id}");
                self.start_task(
                    &task,
                    "Removing ViceLauncher's own copy",
                    None,
                    RefreshKind::All,
                    cx,
                    move |_| {
                        vl_services::own_ports::remove_launcher_copy(
                            &root, &settings, &catalog, &port_id,
                        )
                    },
                );
            }
            DialogAction::InstallTrueKeys => self.change_truekeys(true, cx),
            DialogAction::RemoveTrueKeys => self.change_truekeys(false, cx),
            DialogAction::ProxyAddress => {
                let raw = value(0).trim().to_owned();
                // Like AppProxy: an http:// proxy may be typed without its scheme.
                let url = if raw.contains("://") {
                    raw
                } else {
                    format!("http://{raw}")
                };
                let authority = url
                    .strip_prefix("http://")
                    .map(|rest| rest.split('/').next().unwrap_or(""))
                    .unwrap_or("");
                let host_port = authority
                    .rsplit_once('@')
                    .map_or(authority, |(_, host)| host);
                let (host, port) = match host_port.rsplit_once(':') {
                    Some((host, port)) => (host, Some(port)),
                    None => (host_port, None),
                };
                let valid = !host.is_empty()
                    && !host.chars().any(char::is_whitespace)
                    && port.is_none_or(|port| !port.is_empty() && port.parse::<u16>().is_ok());
                if !valid {
                    self.queue_dialog(DialogState::info(
                        "That address is not supported",
                        "Use http://host:port (for example http://127.0.0.1:8080). One HTTP proxy carries HTTPS sites too.",
                    ));
                    cx.notify();
                    return;
                }
                self.set_setting("proxyUrl", Value::String(url), cx);
                self.set_status("Proxy address saved", true, cx);
            }
            DialogAction::ShotMinutes => {
                let raw = value(0);
                match raw.parse::<f64>() {
                    Ok(minutes) if minutes.is_finite() && minutes > 0.0 => {
                        let minutes = (minutes.clamp(0.25, 120.0) * 100.0).round() / 100.0;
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
            DialogAction::SaveLayoutPreset => self.save_layout_preset(&value(0), cx),
            DialogAction::SaveModSet { port_id } => {
                match vl_services::mod_sets::save(&self.snapshot.local_root, &port_id, &value(0)) {
                    Ok(message) => {
                        self.reload_mods();
                        self.set_status(message, true, cx);
                    }
                    Err(error) => {
                        self.show_info("Could not save the set", error);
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
                entry["options"] =
                    Value::Object(vl_services::store::load_options(&root, &settings, &port_id));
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
                let mut map = self
                    .snapshot
                    .settings
                    .raw("repoOverrides")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                map.retain(|key, _| !key.eq_ignore_ascii_case(&port_id));
                if !raw.is_empty() {
                    map.insert(port_id.clone(), Value::String(raw));
                }
                match vl_services::store::set_setting(
                    &self.snapshot.local_root,
                    "repoOverrides",
                    Value::Object(map),
                ) {
                    Ok(settings) => {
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
            DialogAction::PickVersion { port_id } => {
                self.pin_port_version(&port_id, &value(0), cx);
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
            DialogAction::ReadSetupCode => self.show_setup_code(&value(0), cx),
            DialogAction::ApplySetup { setup } => self.apply_setup_code(setup, cx),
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
                let mut skipped = 0;
                for line in raw.lines().filter(|line| !line.trim().is_empty()) {
                    match line.split_once('=') {
                        Some((key, value)) if !key.trim().is_empty() => {
                            prefs
                                .env
                                .insert(key.trim().to_owned(), value.trim().to_owned());
                        }
                        _ => skipped += 1,
                    }
                }
                match vl_services::store::save_prefs(&root, &settings, &port_id, &prefs) {
                    Ok(()) => {
                        self.reload_tools();
                        if skipped == 0 {
                            self.set_status("Environment variables saved", true, cx);
                        } else {
                            self.set_status(
                                format!(
                                    "Saved, but {} left out: write each as NAME=value.",
                                    if skipped == 1 {
                                        "1 line was".to_owned()
                                    } else {
                                        format!("{skipped} lines were")
                                    }
                                ),
                                false,
                                cx,
                            );
                        }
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
            DialogAction::SaveControllerProfile => {
                let name = value(0);
                self.save_controller_profile_named(&name, cx);
            }
            DialogAction::NewControllerProfile => {
                let name = value(0);
                self.create_controller_profile(&name, cx);
            }
            DialogAction::DeleteControllerProfile { name } => {
                self.delete_controller_profile(&name, cx);
            }
            DialogAction::OverwriteControllerProfile { name } => {
                self.write_controller_profile_named(&name, cx);
            }
            DialogAction::DiscardControllerDraft { next_tab } => {
                self.close_controller_mapping(cx);
                if let Some(tab) = next_tab {
                    self.select_app_tab(tab, cx);
                }
            }
            DialogAction::InstallAll => self.install_all_ports(false, cx),
            DialogAction::RevertToLegacy => self.revert_to_legacy(cx),
            DialogAction::OpenUrl { url } => {
                if let Err(error) = vl_platform::open_url(&url) {
                    self.show_info("Could not open the link", error);
                }
            }
            DialogAction::StarRepo => {
                self.set_setting(super::lifecycle::STAR_NEVER, json!(true), cx);
                if let Err(error) = vl_platform::open_url(REPO_URL) {
                    self.show_info("Could not open the link", error);
                }
            }
            DialogAction::OpenReview { port_id } => {
                if let Some(row) = self.ports.find(&port_id) {
                    let (id, name, build) =
                        (row.id.clone(), row.name.clone(), row.installed_ref.clone());
                    self.open_review_view(&id, &name, &build, cx);
                }
            }
            DialogAction::RestoreSave {
                port_id,
                slot,
                auto,
            } => self.apply_save_slot(&port_id, &slot, auto, cx),
            DialogAction::ClearPortCache { .. } | DialogAction::ResetCaches
                if vl_services::install::any_installing() =>
            {
                self.show_info(
                    "An install is running",
                    "Wait for it to finish before clearing caches.",
                );
            }
            DialogAction::ClearPortCache { port_id } => {
                let entry = self
                    .cache_report
                    .as_ref()
                    .and_then(|report| report.find(&port_id))
                    .cloned();
                let shared = entry.as_ref().is_some_and(|entry| entry.shared);
                if let Some(running) = self.running_port_id()
                    && (shared || port_id.eq_ignore_ascii_case(&running))
                {
                    self.show_info(
                        "A port is running",
                        format!(
                            "Stop {} before clearing this cache.",
                            port_name(self, &running)
                        ),
                    );
                    cx.notify();
                    return;
                }
                let name = entry
                    .map(|entry| entry.name)
                    .unwrap_or_else(|| port_id.clone());
                let id = port_id.clone();
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                let rows = self.ports.rows.clone();
                self.start_task(
                    "cache-clear",
                    format!("Clearing {name} cache"),
                    None,
                    RefreshKind::None,
                    cx,
                    move |_| {
                        vl_services::cache::clear_entry(&root, &settings, &catalog, &rows, &id).map(
                            |freed| {
                                format!(
                                    "Cleared {} of {name} cache",
                                    vl_services::cache::human_bytes(freed)
                                )
                            },
                        )
                    },
                );
            }
            DialogAction::ResetCaches => {
                if let Some(running) = self.running_port_id() {
                    self.show_info(
                        "A port is running",
                        format!(
                            "Stop {} before clearing port caches.",
                            port_name(self, &running)
                        ),
                    );
                    cx.notify();
                    return;
                }
                let root = self.snapshot.local_root.clone();
                let settings = self.snapshot.settings.clone();
                let catalog = self.snapshot.catalog.clone();
                let rows = self.ports.rows.clone();
                self.start_task(
                    "cache-reset",
                    "Resetting port caches",
                    None,
                    RefreshKind::None,
                    cx,
                    move |_| {
                        vl_services::cache::reset_all(&root, &settings, &catalog, &rows).map(
                            |(freed, cleared)| {
                                if cleared == 0 {
                                    "No port caches left to clear.".to_owned()
                                } else {
                                    format!(
                                        "Cleared {} of port caches across {}",
                                        vl_services::cache::human_bytes(freed),
                                        count_text(cleared, "location")
                                    )
                                }
                            },
                        )
                    },
                );
            }
        }
        cx.notify();
    }

    /// Switches the main tab and runs that tab's refresh hooks.
    pub fn select_app_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.open_dropdown = None;
        self.search_target = None;
        self.launch_menu = None;
        super::pad::reset_focus();
        self.shell.select_tab(tab);
        self.tools = None;
        self.options_view = None;
        self.save_manager = None;
        self.find_view = None;
        self.layout_view = None;
        self.close_controller_mapping(cx);
        self.sessions_compare.clear();
        if tab == Tab::Play {
            self.refresh_play_live(cx);
        }
        if tab == Tab::Statistics {
            self.reload_sessions();
        }
        if tab == Tab::Mods {
            self.reload_mods();
            self.refresh_mods_live(false, cx);
        }
        if tab == Tab::Controllers {
            self.reload_controllers();
        }
        cx.notify();
    }

    pub fn pad_cycle_tab(&mut self, delta: i32, cx: &mut Context<Self>) {
        let current = self.shell.active_tab;
        let index = Tab::ALL.iter().position(|tab| *tab == current).unwrap_or(0) as i32;
        let count = Tab::ALL.len() as i32;
        let next = Tab::ALL[((index + delta).rem_euclid(count)) as usize];
        self.request_select_tab(next, cx);
    }

    /// The triggers step through the side menu of a page that has one.
    fn pad_section(&mut self, next: bool, cx: &mut Context<Self>) -> bool {
        if self.modal_open()
            || self.onboarding.is_some()
            || self.port_screen_open()
            || self.open_dropdown.is_some()
        {
            return false;
        }
        fn step<T: Copy + PartialEq>(all: &[T], now: T, next: bool) -> T {
            let at = all.iter().position(|item| *item == now).unwrap_or(0);
            let at = if next {
                (at + 1).min(all.len() - 1)
            } else {
                at.saturating_sub(1)
            };
            all[at]
        }
        match self.shell.active_tab {
            Tab::Controllers => {
                let page = step(&ControllersPage::ALL, self.controllers_page, next);
                self.open_controllers_page(page, cx);
            }
            Tab::Settings => {
                let mut all = vec![SettingsPage::Home];
                all.extend(SettingsPage::ALL);
                let page = step(&all, self.shell.settings_page, next);
                self.open_settings_page(page, cx);
            }
            _ => return false,
        }
        true
    }

    /// Tab switch that honours unsaved controller remaps like the header tab buttons do.
    pub fn request_select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.controller_mapping_open {
            self.request_close_controller_mapping(Some(tab), cx);
        } else {
            self.select_app_tab(tab, cx);
        }
    }

    /// Controller Y: finish whatever screen or overlay is open (Done, Close, Save, Send, confirm).
    pub fn pad_finish(&mut self, cx: &mut Context<Self>) -> bool {
        if self.update_screen.open {
            self.update_screen_go(cx);
            return true;
        }
        if !self.whats_new.is_empty() {
            self.close_whats_new(cx);
            return true;
        }
        if self.failure_view.is_some() {
            self.close_failure_view(cx);
            return true;
        }
        if self.review_view.is_some() {
            self.review_send(cx);
            return true;
        }
        if self.mod_votes.is_some() {
            self.send_mod_votes(cx);
            return true;
        }
        if self.reviews_view.is_some() {
            self.close_reviews(cx);
            return true;
        }
        if self.share_view.is_some() {
            self.send_share(cx);
            return true;
        }
        if self.launch_menu.is_some() {
            self.launch_menu = None;
            cx.notify();
            return true;
        }
        if self.port_screen_open() {
            self.leave_port_screen(cx);
            return true;
        }
        if self.controller_mapping_open {
            self.controller_capturing = false;
            if !self.controller_draft.same_mappings(&self.controller_loaded) {
                self.save_controller_draft(cx);
            }
            if self.controller_mapping_open
                && self.controller_draft.same_mappings(&self.controller_loaded)
            {
                self.close_controller_mapping(cx);
            }
            return true;
        }
        self.back_step(cx)
    }

    pub fn set_controller_mouse_source(&mut self, source: MouseSource, cx: &mut Context<Self>) {
        let mouse = self
            .controller_draft
            .mouse
            .get_or_insert_with(|| MouseControl::new(source));
        mouse.source = source;
        let needs_button = mouse.button.is_none();
        cx.notify();
        if needs_button {
            self.begin_controller_capture(cx);
        }
    }

    /// Waits for the button of the page that is open: tilt control or mouse control.
    pub fn begin_controller_capture(&mut self, cx: &mut Context<Self>) {
        if self.controllers_page != ControllersPage::Tilt && self.controller_draft.mouse.is_none() {
            self.controller_draft.mouse = Some(MouseControl::new(MouseSource::LeftStick));
        }
        self.controller_capturing = true;
        super::pad::arm_capture(&self.controllers_view);
        self.set_status(
            "Press a button on the controller (B or Esc cancels).",
            true,
            cx,
        );
    }

    pub fn cancel_controller_capture(&mut self, cx: &mut Context<Self>) {
        self.controller_capturing = false;
        cx.notify();
    }

    pub fn clear_controller_capture(&mut self, cx: &mut Context<Self>) {
        self.controller_capturing = false;
        if self.controllers_page == ControllersPage::Tilt {
            if let Some(tilt) = self.controller_draft.tilt.as_mut() {
                tilt.button = None;
            }
        } else if let Some(mouse) = self.controller_draft.mouse.as_mut() {
            mouse.button = None;
        }
        cx.notify();
    }

    pub fn reload_controllers(&mut self) {
        let root = self.snapshot.local_root.clone();
        self.controllers_drivers = vl_services::controllers::drivers::statuses();
        self.controller_profiles = vl_services::controllers::profiles::list_profiles(&root);
    }

    pub fn disconnect_controller(&mut self, id: &str, cx: &mut Context<Self>) {
        let name = self
            .controllers_view
            .devices
            .iter()
            .find(|device| device.id == id)
            .map(|device| device.name.clone())
            .unwrap_or_else(|| "Controller".to_owned());
        if id == vl_services::controllers::demo::DEMO_ID {
            self.set_controller_demo(false, cx);
            return;
        }
        self.controllers.disconnect(id);
        if self.controllers_selected.as_deref() == Some(id) {
            self.controllers_selected = None;
        }
        super::pad::reset_focus();
        self.set_status(format!("{name} disconnected from the launcher."), true, cx);
    }

    /// Claims the next Switch 2 controller in pairing mode for this PC.
    pub fn pair_controller(&mut self, cx: &mut Context<Self>) {
        self.controllers.pair();
        cx.notify();
    }

    pub fn reconnect_controllers(&mut self, cx: &mut Context<Self>) {
        self.controllers.reconnect();
        super::pad::reset_focus();
        self.set_status("Reconnecting controllers…", true, cx);
    }

    pub fn set_controller_demo(&mut self, on: bool, cx: &mut Context<Self>) {
        self.controllers_demo = on;
        self.controllers.set_demo(on);
        self.set_status(
            if on {
                "Demo controller on. Simulating a PS5 DualSense."
            } else {
                "Demo controller off."
            },
            true,
            cx,
        );
    }

    pub fn load_controller_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let Some(profile) = vl_services::controllers::profiles::find_profile(&root, name) else {
            self.show_info(
                "Profile not found",
                format!("No saved profile is called “{name}”."),
            );
            cx.notify();
            return;
        };
        match vl_services::controllers::profiles::set_active(&root, &profile.name) {
            Ok(settings) => self.snapshot.settings = settings,
            Err(error) => {
                self.show_info("Could not remember the loaded profile", error);
                cx.notify();
                return;
            }
        }
        self.controller_loaded = profile.clone();
        self.push_controller_profile();
        self.controller_draft = profile.clone();
        self.controller_picker = None;
        self.controller_capturing = false;
        self.controller_profiles = vl_services::controllers::profiles::list_profiles(&root);
        self.set_status(format!("Loaded profile · {}", profile.name), true, cx);
    }

    pub fn open_controller_save_dialog(&mut self, prefill: String) {
        let prefill = if prefill.trim().eq_ignore_ascii_case("Default") {
            String::new()
        } else {
            prefill.trim().to_owned()
        };
        self.queue_dialog(DialogState::prompt(
            "Save controller profile",
            "Name this remapping layout. It is saved with your other profiles, loaded right away, and can be loaded again any time.",
            &["Profile name"],
            &[prefill.as_str()],
            "Save & load",
            DialogAction::SaveControllerProfile,
        ));
    }

    pub fn open_controller_new_dialog(&mut self) {
        self.queue_dialog(DialogState::prompt(
            "New controller profile",
            "Give the new profile a name. It starts with every button doing its usual job, and opens on the Buttons page.",
            &["Profile name"],
            &[""],
            "Create profile",
            DialogAction::NewControllerProfile,
        ));
    }

    pub fn save_controller_profile_named(&mut self, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let trimmed = name.trim();
        // Overwriting a different saved profile needs an explicit confirmation first.
        if let Some(existing) = vl_services::controllers::profiles::find_profile(&root, trimmed)
            && !existing.is_default_name()
            && !existing
                .name
                .eq_ignore_ascii_case(&self.controller_loaded.name)
        {
            self.queue_dialog(DialogState::confirm(
                format!("Replace “{}”?", existing.name),
                "A saved profile with this name already exists. Replacing it overwrites its mappings.",
                "Replace profile",
                true,
                DialogAction::OverwriteControllerProfile {
                    name: existing.name,
                },
            ));
            cx.notify();
            return;
        }
        self.write_controller_profile_named(trimmed, cx);
    }

    pub fn write_controller_profile_named(&mut self, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let mut profile = self.controller_draft.clone();
        profile.name = name.trim().to_owned();
        match vl_services::controllers::profiles::save_profile(&root, profile) {
            Ok(saved) => {
                match vl_services::controllers::profiles::set_active(&root, &saved.name) {
                    Ok(settings) => self.snapshot.settings = settings,
                    Err(error) => {
                        self.show_info("Could not remember the loaded profile", error);
                        cx.notify();
                        return;
                    }
                }
                self.controller_loaded = saved.clone();
                self.push_controller_profile();
                self.controller_draft = saved.clone();
                self.controller_picker = None;
                self.controller_capturing = false;
                self.controller_profiles = vl_services::controllers::profiles::list_profiles(&root);
                self.set_status(format!("Saved & loaded profile · {}", saved.name), true, cx);
            }
            Err(error) => {
                let prefill = name.trim().to_owned();
                self.queue_dialog(DialogState::prompt(
                    "Save controller profile",
                    format!("Could not save “{prefill}”: {error}"),
                    &["Profile name"],
                    &[prefill.as_str()],
                    "Save & load",
                    DialogAction::SaveControllerProfile,
                ));
                cx.notify();
            }
        }
    }

    fn reopen_controller_new_dialog(&mut self, prefill: &str, error: String) {
        self.queue_dialog(DialogState::prompt(
            "New controller profile",
            error,
            &["Profile name"],
            &[prefill],
            "Create profile",
            DialogAction::NewControllerProfile,
        ));
    }

    pub fn create_controller_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let trimmed = name.trim();
        if let Err(error) = vl_services::controllers::profiles::validate_name(trimmed) {
            self.reopen_controller_new_dialog(trimmed, error);
            cx.notify();
            return;
        }
        if vl_services::controllers::profiles::find_profile(&root, trimmed).is_some() {
            self.reopen_controller_new_dialog(
                trimmed,
                format!("A saved profile named “{trimmed}” already exists. Pick another name."),
            );
            cx.notify();
            return;
        }
        match vl_services::controllers::profiles::save_profile(
            &root,
            ControllerProfile::new(trimmed),
        ) {
            Ok(saved) => {
                match vl_services::controllers::profiles::set_active(&root, &saved.name) {
                    Ok(settings) => self.snapshot.settings = settings,
                    Err(error) => {
                        self.show_info("Could not remember the loaded profile", error);
                        cx.notify();
                        return;
                    }
                }
                self.controller_loaded = saved.clone();
                self.push_controller_profile();
                self.controller_draft = saved.clone();
                self.controller_picker = None;
                self.controller_mapping_open = true;
                self.controllers_page = ControllersPage::Buttons;
                self.controller_profiles = vl_services::controllers::profiles::list_profiles(&root);
                self.set_status(
                    format!("Created & loaded profile · {}", saved.name),
                    true,
                    cx,
                );
            }
            Err(error) => {
                self.show_info("Could not create the profile", error);
                cx.notify();
            }
        }
    }

    pub fn prompt_delete_controller_profile(&mut self, name: &str) {
        self.queue_dialog(DialogState::confirm(
            format!("Delete “{name}”?"),
            "The saved remapping profile is removed from disk.",
            "Delete profile",
            true,
            DialogAction::DeleteControllerProfile {
                name: name.to_owned(),
            },
        ));
    }

    pub fn delete_controller_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        match vl_services::controllers::profiles::delete_profile(&root, name) {
            Ok(()) => {
                self.controller_profiles = vl_services::controllers::profiles::list_profiles(&root);
                for (port, _) in
                    vl_services::controllers::profiles::port_profiles(&self.snapshot.settings)
                        .into_iter()
                        .filter(|(_, profile)| profile.eq_ignore_ascii_case(name))
                {
                    self.set_controller_port_profile(&port, None, cx);
                }
                if self.controller_loaded.name.eq_ignore_ascii_case(name) {
                    self.load_controller_profile(
                        vl_services::controllers::profiles::DEFAULT_PROFILE,
                        cx,
                    );
                }
                self.set_status(format!("Deleted profile “{name}”."), true, cx);
            }
            Err(error) => {
                self.show_info("Could not delete the profile", error);
                cx.notify();
            }
        }
    }

    pub fn save_controller_draft(&mut self, cx: &mut Context<Self>) {
        if self.controller_loaded.is_default_name() {
            self.open_controller_save_dialog(String::new());
            cx.notify();
        } else {
            let name = self.controller_loaded.name.clone();
            self.save_controller_profile_named(&name, cx);
        }
    }

    /// Shows a page of the Controllers tab. Unsaved changes stay while moving between them.
    pub fn open_controllers_page(&mut self, page: ControllersPage, cx: &mut Context<Self>) {
        self.controllers_page = page;
        self.controllers_testing = None;
        self.controller_mapping_open = page != ControllersPage::Live
            || !self.controller_draft.same_mappings(&self.controller_loaded);
        self.controller_picker = None;
        self.controller_capturing = false;
        self.controller_finding = false;
        self.search_target = None;
        self.launch_menu = None;
        self.open_dropdown = None;
        super::pad::reset_focus();
        cx.notify();
    }

    /// Hands the running port's own profile to the controller, or the one in use.
    fn push_controller_profile(&mut self) {
        let own = self.controller_port.as_deref().and_then(|port| {
            vl_services::controllers::profiles::for_port(
                &self.snapshot.local_root,
                &self.snapshot.settings,
                port,
            )
        });
        self.controllers
            .set_profile(own.unwrap_or_else(|| self.controller_loaded.clone()));
    }

    pub fn set_controller_port_profile(
        &mut self,
        port_id: &str,
        name: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        match vl_services::controllers::profiles::set_port_profile(
            &self.snapshot.local_root,
            port_id,
            name,
        ) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.push_controller_profile();
            }
            Err(error) => self.show_info("Could not save", error),
        }
        cx.notify();
    }

    /// Waits for the shown controller to lie still, then takes that as level.
    pub fn level_controller(&mut self, id: &str, cx: &mut Context<Self>) {
        self.controllers.set_level(id);
        cx.notify();
    }

    /// Sets each dead zone just past where the untouched stick rests now.
    pub fn fix_stick_drift(&mut self, cx: &mut Context<Self>) {
        let shown = self.controllers_selected.as_deref();
        let devices = &self.controllers_view.devices;
        let Some(state) = devices
            .iter()
            .find(|device| shown == Some(device.id.as_str()))
            .or_else(|| devices.first())
            .map(|device| device.state.clone())
        else {
            return;
        };
        let left = state.left_x.hypot(state.left_y);
        let right = state.right_x.hypot(state.right_y);
        if left > 0.4 || right > 0.4 {
            self.set_status(
                "A stick is being pushed. Let go of both and try again.",
                false,
                cx,
            );
            return;
        }
        let zone = |rest: f32| ((rest * 100.0).ceil() + 4.0) / 100.0;
        self.controller_draft.sticks.left_dead = zone(left);
        self.controller_draft.sticks.right_dead = zone(right);
        self.set_status(
            format!(
                "Dead zones set to {:.0}% left and {:.0}% right.",
                zone(left) * 100.0,
                zone(right) * 100.0
            ),
            true,
            cx,
        );
    }

    /// Starts a fresh button test, or stops the one that runs.
    pub fn toggle_button_test(&mut self, cx: &mut Context<Self>) {
        self.controllers_testing = if self.controllers_testing.is_some() {
            None
        } else {
            self.controllers_seen = 0;
            Some(std::time::Instant::now())
        };
        cx.notify();
    }

    /// Starts or stops waiting for the press that opens a button on the Buttons page.
    pub fn toggle_find_button(&mut self, cx: &mut Context<Self>) {
        self.controller_finding = !self.controller_finding;
        self.controller_capturing = self.controller_finding;
        if self.controller_finding {
            super::pad::arm_capture(&self.controllers_view);
        }
        cx.notify();
    }

    pub fn request_close_controller_mapping(
        &mut self,
        next_tab: Option<Tab>,
        cx: &mut Context<Self>,
    ) {
        if !self.controller_draft.same_mappings(&self.controller_loaded) {
            self.queue_dialog(DialogState::confirm(
                "Discard unsaved mappings?",
                "Your edits to this profile have not been saved. Leaving now reloads the saved profile.",
                "Discard changes",
                true,
                DialogAction::DiscardControllerDraft { next_tab },
            ));
            cx.notify();
        } else {
            self.close_controller_mapping(cx);
            if let Some(tab) = next_tab {
                self.select_app_tab(tab, cx);
            }
        }
    }

    pub fn close_controller_mapping(&mut self, cx: &mut Context<Self>) {
        self.controllers_page = ControllersPage::Live;
        self.controllers_testing = None;
        self.controller_finding = false;
        self.controller_mapping_open = false;
        self.controller_picker = None;
        self.controller_capturing = false;
        self.controller_draft = self.controller_loaded.clone();
        super::pad::reset_focus();
        cx.notify();
    }

    pub fn set_controller_mapping(
        &mut self,
        input: InputId,
        target: Target,
        cx: &mut Context<Self>,
    ) {
        self.controller_draft.set_target(input, target);
        self.controller_picker = Some(input);
        cx.notify();
    }

    pub fn revert_controller_draft(&mut self, cx: &mut Context<Self>) {
        self.controller_draft = self.controller_loaded.clone();
        self.controller_picker = None;
        self.controller_capturing = false;
        self.set_status("Reverted unsaved mapping changes.", true, cx);
    }

    pub fn install_controller_driver(
        &mut self,
        id: &'static str,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_owned();
        self.start_task(
            "controller-driver",
            format!("Setting up {label}"),
            None,
            RefreshKind::Controllers,
            cx,
            move |reporter| vl_services::controllers::drivers::install(&id, reporter),
        );
    }

    pub fn fix_controller_permissions(&mut self, cx: &mut Context<Self>) {
        self.start_task(
            "controller-permissions",
            "Fixing controller permissions",
            None,
            RefreshKind::Controllers,
            cx,
            vl_services::controllers::fix_input_permissions,
        );
    }

    pub fn auto_setup_controllers(&mut self, cx: &mut Context<Self>) {
        // Game Mode cannot show the password question; the Controllers page still offers the setup.
        if vl_services::device::steam_mode() || !vl_services::controllers::auto_setup_needed() {
            return;
        }
        self.start_task(
            "controller-autosetup",
            "Setting up controller drivers",
            None,
            RefreshKind::Controllers,
            cx,
            vl_services::controllers::auto_setup_controllers,
        );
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
        if let Some(dialog) = self.dialog.as_mut() {
            dialog.cursor = value.chars().count();
            match dialog.fields.get_mut(0) {
                Some(field) => field.value = value,
                None => dialog.fields.push(DialogField {
                    label: String::new(),
                    value,
                }),
            }
        }
        if submit {
            self.submit_dialog(window, cx);
        } else {
            cx.notify();
        }
    }
}

/// The setting that remembers the kind of the last controller used.
const LAST_CONTROLLER: &str = "lastController";
/// The version of a port that mods added next are for: "native", "classic", "current" or empty.
pub(super) const NEW_MODS_FOR: &str = "newModsFor";

/// The controller that was just connected, or had a button pressed that was up before.
fn just_used<'a>(
    before: &[DeviceSnapshot],
    now: &'a [DeviceSnapshot],
) -> Option<&'a DeviceSnapshot> {
    now.iter()
        .filter(|device| device.id != vl_services::controllers::demo::DEMO_ID)
        .find(|device| {
            before
                .iter()
                .find(|old| old.id == device.id)
                .is_none_or(|old| device.state.buttons & !old.state.buttons != 0)
        })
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
    // The Windows and Linux clients keep the user runners as a list in runners/index.json.
    let index = dir.join("index.json");
    let mut list: Vec<Value> = match std::fs::read_to_string(&index) {
        Ok(raw) => serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|error| {
            format!(
                "{} is damaged ({error}). Fix or delete it first, so your other runners are not lost.",
                index.display()
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(format!("{}: {error}", index.display())),
    };
    list.retain(|item| {
        item.get("id")
            .and_then(Value::as_str)
            .is_none_or(|id| !id.eq_ignore_ascii_case(&slug))
    });
    list.push(entry);
    vl_services::store::atomic_write(
        &index,
        serde_json::to_string_pretty(&list)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|error| error.to_string())?;
    // Drop the old per-runner file this build used to write so the two lists cannot drift.
    let legacy = dir.join(format!("{slug}.json"));
    if legacy.is_file() {
        let _ = std::fs::remove_file(legacy);
    }
    Ok(format!("Runner {slug} saved"))
}

#[derive(Debug, Clone)]
pub enum PrimaryAction {
    SubmitDialog,
    PortPrimary(String),
    PortUpdateNow(String),
    CloseWhatsNew,
    CaptureSave(String),
    ClosePortScreen,
    ImportAmericas,
    ImportCustom,
    CarrySaves,
    OnboardingNext,
    OnboardingInstall,
    OnboardingShare,
    OnboardingEnter,
    SendShare,
    ShowPorts,
}

/// Styles the modal overlay so every dialog looks the same.
pub fn modal_backdrop(p: &Palette, card: impl IntoElement) -> gpui::Stateful<Div> {
    modal_backdrop_sized(p, card, 480.0)
}

pub fn modal_backdrop_sized(
    p: &Palette,
    card: impl IntoElement,
    width: f32,
) -> gpui::Stateful<Div> {
    div()
        .id("modal-backdrop")
        // Nothing under a dialog can be hovered, scrolled or clicked.
        .occlude()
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
                .w(px(width))
                .max_w(gpui::relative(0.92))
                .max_h(gpui::relative(0.88))
                .id("modal-scroll")
                // On the clipping box itself: a shadow on the card inside would be cut off.
                .rounded(px(16.0))
                .map(|frame| widgets::floating(frame, p))
                .overflow_y_scroll()
                .child(
                    widgets::panel_card(p, 16.0)
                        .p(px(24.0))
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
    fn the_controller_in_use_is_the_one_last_pressed_or_connected() {
        let device = |id: &str, pressed: bool| DeviceSnapshot {
            id: id.to_owned(),
            state: if pressed {
                vl_core::controller::PadState::default().press(InputId::South)
            } else {
                Default::default()
            },
            ..Default::default()
        };
        let used = |before: &[DeviceSnapshot], now: &[DeviceSnapshot]| {
            just_used(before, now).map(|device| device.id.clone())
        };
        let up = [device("a", false), device("b", false)];
        let down = [device("a", false), device("b", true)];
        assert_eq!(used(&up, &down).as_deref(), Some("b"));
        assert_eq!(used(&down, &down), None);
        assert_eq!(used(&down, &up), None);
        assert_eq!(used(&up[..1], &up).as_deref(), Some("b"));
        let demo = vl_services::controllers::demo::DEMO_ID;
        assert_eq!(used(&[], &[device(demo, true)]), None);
    }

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
        let path = dir.join("runners").join("index.json");
        let raw = std::fs::read_to_string(&path).unwrap();
        let list: Vec<Value> = serde_json::from_str(&raw).unwrap();
        let value = list[0].clone();
        assert_eq!(value["id"], "my-port");
        assert_eq!(value["recipe"]["run"]["exe"], "game.exe");
        assert!(!dir.join("runners").join("my-port.json").exists());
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
                update: false,
            });
        }
        queue.push_back(PendingInstall {
            update: true,
            ..queue[0].clone()
        });
        let first = pop_next_pending(&mut queue, |id| id == "done-port").expect("second queued");
        assert_eq!(first.port_id, "second");
        let next = pop_next_pending(&mut queue, |_| false).expect("third queued");
        assert_eq!(next.port_id, "third");
        let update = pop_next_pending(&mut queue, |_| true).expect("an update is never skipped");
        assert_eq!(update.port_id, "done-port");
        assert!(pop_next_pending(&mut queue, |_| false).is_none());
    }

    #[test]
    fn repo_web_and_port_maps_match_the_windows_helpers() {
        assert_eq!(repo_web(""), "");
        assert_eq!(repo_web("owner/name"), "https://github.com/owner/name");
        assert_eq!(
            repo_web("codeberg.org/owner/name"),
            "https://codeberg.org/owner/name"
        );
        assert_eq!(
            repo_web("https://example.test/o/n"),
            "https://example.test/o/n"
        );

        let settings = vl_core::settings::Settings::parse(
            r#"{"portVersions":{"PortA":" v1 "},"portAssets":{"porta":"amd.zip"}}"#,
        )
        .unwrap();
        assert_eq!(pinned_tag(&settings, "porta"), "v1");
        assert_eq!(pinned_asset(&settings, "PORTA"), "amd.zip");
        assert_eq!(pinned_tag(&settings, "missing"), "");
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
