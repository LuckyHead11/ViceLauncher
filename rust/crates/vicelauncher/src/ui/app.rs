use super::pad::PadFocusExt;
use std::collections::HashMap;
use std::env;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext, Bounds, Context, Div, FocusHandle,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, QuitMode, Render, Role,
    ScrollHandle, SharedString, TaskExt, TitlebarOptions, Window, WindowAppearance, WindowBounds,
    WindowOptions, div, img, px, rgb, size, svg,
};
use vl_core::controller::{ControllerProfile, InputId};
use vl_services::controllers::ControllerService;
use vl_services::controllers::drivers::DriverStatus;

use super::actions::{
    Activity, DialogState, InstallQueueState, PendingInstall, PortsFilter, PortsSort,
    PrimaryAction, SearchTarget, StatusMessage, TaskView, ToolsView,
};
use super::palette::{Palette, accessible_palette};
use super::palette_extra::extra;
use super::save_manager::SaveManagerView;
use super::state::{SettingsPage, ShellState, Tab};
use super::text_edit::{LINE, TextEdit};
use super::{assets::AppAssets, pages, widgets};
use std::time::Duration;
use vl_services::mods::ModSort;
use vl_services::progress::AppEvent;
use vl_services::startup::{StartupSnapshot, load_startup};
use vl_services::updater::PortUpdateInfo;

pub struct LauncherApp {
    pub(super) snapshot: StartupSnapshot,
    pub(super) shell: ShellState,
    pub(super) ports: vl_services::ports::PortsSnapshot,
    pub(super) mods: vl_services::mods::ModsSnapshot,
    pub(super) sessions: vl_services::sessions::SessionsSnapshot,
    pub(super) hovered_tab: Option<Tab>,
    pub(super) mods_detail: Option<String>,
    /// The mod whose settings are open.
    pub(super) mod_settings: Option<super::mod_settings::ModSettingsView>,
    pub(super) mod_reports: vl_services::mod_info::ModReports,
    pub(super) mod_reports_asked: u64,
    pub(super) sessions_detail: Option<String>,
    pub(super) save_manager: Option<SaveManagerView>,
    pub(super) play: vl_services::play::PlaySnapshot,
    pub(super) expanded_release: Option<usize>,
    pub(super) ports_scroll: ScrollHandle,
    pub(super) ports_scrolled_for: std::cell::RefCell<Option<String>>,
    pub(super) page_anim_key: std::cell::RefCell<String>,
    pub(super) page_anim_seq: std::cell::Cell<u64>,
    pub(super) ports_anim_key: std::cell::RefCell<Option<String>>,
    pub(super) ports_anim_seq: std::cell::Cell<u64>,
    pub(super) primary_hover: Option<&'static str>,
    pub(super) primary_pressed: Option<&'static str>,
    pub(super) primary_motion:
        std::cell::RefCell<std::collections::HashMap<&'static str, PrimaryAnim>>,
    last_tab: std::cell::Cell<Option<Tab>>,
    was_port_screen: std::cell::Cell<bool>,
    pub(super) tx: Sender<AppEvent>,
    pub(super) rx: Receiver<AppEvent>,
    pub(super) tasks: HashMap<String, TaskView>,
    pub(super) port_progress: HashMap<String, super::actions::PortProgress>,
    pub(super) log_lines: Vec<String>,
    pub(super) status_message: Option<StatusMessage>,
    pub(super) status_seq: u64,
    pub(super) dialog: Option<DialogState>,
    pub(super) dialog_queue: std::collections::VecDeque<DialogState>,
    pub(super) main_window: Option<gpui::AnyWindowHandle>,
    pub(super) tray: Option<vl_platform::desktop::Notifier>,
    pub(super) tray_tx: Sender<vl_platform::desktop::TrayCommand>,
    pub(super) tray_rx: Receiver<vl_platform::desktop::TrayCommand>,
    pub(super) hidden_to_tray: bool,
    /// The launcher minimised itself for the game, so it comes back when the game ends.
    pub(super) auto_minimised: bool,
    /// The process of the port that was started last.
    pub(super) game_pid: u32,
    pub(super) home_hold: super::lifecycle::HomeHold,
    /// The player left a running port for the launcher with the HOME button.
    pub(super) away_from_game: bool,
    pub(super) input_paused: bool,
    pub(super) quitting: bool,
    pub(super) game_active: bool,
    pub(super) deps_due: bool,
    pub(super) check_misses: u32,
    pub(super) check_retry_at: i64,
    /// Width of the window, for layouts that change columns.
    pub(super) window_width: std::cell::Cell<f32>,
    /// What the launcher has put into the Steam library.
    pub(super) steam: vl_services::steam::Added,
    pub(super) mod_sets: Vec<vl_services::mod_sets::ModSet>,
    /// A text field was in use in the last frame.
    pub(super) was_typing: bool,
    pub(super) ports_sort_up: bool,
    /// The graphics cards of this PC, read once in the background.
    pub(super) gpu_adapters: Vec<(String, i32)>,
    pub(super) mcp: super::mcp_tools::Mcp,
    pub(super) quick_find: Option<super::quick_find::QuickFind>,
    /// Whether the launcher was in front when it was last looked at.
    pub(super) window_front: std::rc::Rc<std::cell::Cell<Option<bool>>>,
    pub(super) controller_front: bool,
    pub(super) settings_search: String,
    pub(super) toasts: std::collections::VecDeque<super::toast::Toast>,
    pub(super) share_view: Option<super::share::ShareView>,
    pub(super) dialog_needs_focus: bool,
    pub(super) input_focus: FocusHandle,
    pub(super) tools: Option<ToolsView>,
    pub(super) find_view: Option<super::find_ports::FindView>,
    pub(super) layout_view: Option<super::layout_editor::LayoutView>,
    /// The less common buttons on a port's page are shown.
    pub(super) port_more: bool,
    pub(super) ports_filter: PortsFilter,
    pub(super) ports_sort: PortsSort,
    pub(super) ports_show_incompatible: bool,
    pub(super) ports_search: String,
    pub(super) mods_search: String,
    pub(super) online: pages::online::OnlineView,
    pub(super) mods_sort: ModSort,
    pub(super) mods_show_installed: bool,
    pub(super) mods_show_works: bool,
    pub(super) mods_chosen_port: Option<String>,
    pub(super) mods_kind: Option<String>,
    /// Port shown next to the open one on its page.
    pub(super) compare_with: Option<String>,
    pub(super) mods_page_key: std::cell::RefCell<String>,
    /// When the shown list of mods changed last, for the entrance of its cards.
    pub(super) mods_opened: std::cell::Cell<std::time::Instant>,
    pub(super) mods_scroll: ScrollHandle,
    pub(super) mod_images_loading: bool,
    pub(super) mod_images_attempted: std::collections::HashSet<String>,
    pub(super) search_target: Option<SearchTarget>,
    pub(super) search_edit: TextEdit,
    pub(super) port_updates: HashMap<String, PortUpdateInfo>,
    pub(super) port_update_results:
        std::sync::Arc<std::sync::Mutex<HashMap<String, PortUpdateInfo>>>,
    pub(super) sessions_filter_port: Option<String>,
    pub(super) sessions_filter_range: u8,
    pub(super) sessions_sort: u8,
    pub(super) app_update: Option<vl_services::updater::AppUpdateInfo>,
    /// What the last search for ports on this PC found.
    pub(super) found_ports:
        std::sync::Arc<std::sync::Mutex<Option<Vec<vl_services::own_ports::Found>>>>,
    /// The reports on the project pages of the ports that were looked up, by port id.
    pub(super) port_issues:
        std::sync::Arc<std::sync::Mutex<HashMap<String, Vec<vl_services::port_issues::PortIssue>>>>,
    pub(super) update_screen: super::update_screen::UpdateScreen,
    pub(super) update_result:
        std::sync::Arc<std::sync::Mutex<Option<vl_services::updater::AppUpdateInfo>>>,
    pub(super) last_auto_check: u128,
    pub(super) last_running_check: u128,
    pub(super) running_cache: std::collections::HashSet<String>,
    pub(super) deps: Vec<vl_services::deps::DepItem>,
    /// Found together with `deps`; only Linux has any.
    pub(super) protons: Vec<vl_services::proton::ProtonInstall>,
    pub(super) onboarding: Option<super::onboarding::OnboardingState>,
    pub(super) last_system_dark: std::cell::Cell<bool>,
    pub(super) activities: Vec<Activity>,
    pub(super) activity_keys: HashMap<String, u64>,
    pub(super) next_activity_id: u64,
    pub(super) activity_expanded: bool,
    pub(super) install_queue: Option<InstallQueueState>,
    pub(super) pending_installs: std::collections::VecDeque<PendingInstall>,
    pub(super) options_view: Option<super::options::OptionsView>,
    pub(super) launch_menu: Option<String>,
    pub(super) open_dropdown: Option<SharedString>,
    pub(super) failure_view: Option<super::failure::FailureView>,
    pub(super) review_view: Option<super::review::ReviewView>,
    pub(super) mod_votes: Option<super::mod_votes::ModVotesView>,
    pub(super) reviews_view: Option<super::reviews::ReviewsView>,
    pub(super) whats_new: std::collections::VecDeque<super::whats_new::WhatsNewView>,
    pub(super) console_window: Option<gpui::WindowHandle<super::console_window::ConsoleView>>,
    pub(super) pump_started: bool,
    pub(super) cache_report: Option<vl_services::cache::CacheReport>,
    pub(super) cache_loading: bool,
    pub(super) started_background: bool,
    pub(super) controllers: ControllerService,
    pub(super) controllers_view: vl_services::controllers::ControllersSnapshot,
    pub(super) controllers_drivers: Vec<DriverStatus>,
    pub(super) controllers_selected: Option<String>,
    pub(super) controllers_demo: bool,
    pub(super) controller_profiles: Vec<ControllerProfile>,
    pub(super) controller_loaded: ControllerProfile,
    pub(super) controller_draft: ControllerProfile,
    pub(super) controllers_page: super::state::ControllersPage,
    /// Buttons pressed since the button check was started, as input bits.
    pub(super) controllers_seen: u32,
    /// The last press of a button test. The launcher ignores the controller while it runs.
    pub(super) controllers_testing: Option<std::time::Instant>,
    /// The port that is running, so its own profile can be used.
    pub(super) controller_port: Option<String>,
    pub(super) controller_rule_port: Option<String>,
    /// Away from Live view, or with unsaved changes: Back and tab switches check first.
    pub(super) controller_mapping_open: bool,
    pub(super) controller_picker: Option<InputId>,
    /// Which kind of replacement the Buttons page offers for a button: button, key or off.
    pub(super) controller_target_tab: Option<(InputId, u8)>,
    /// Waiting for the next controller button press to bind as the mouse-control hold button.
    pub(super) controller_capturing: bool,
    /// Waiting for a button press that opens that button on the Buttons page.
    pub(super) controller_finding: bool,
    /// Two sessions picked to compare, by key.
    pub(super) sessions_compare: Vec<String>,
}

#[derive(Clone, Copy)]
pub(super) struct PrimaryAnim {
    target: f32,
    from: f32,
    seq: u64,
}

impl LauncherApp {
    pub fn new(mut snapshot: StartupSnapshot, demo_start: bool, cx: &mut Context<Self>) -> Self {
        let should_ping = !snapshot.settings.boolean("boardPinged", false);
        if should_ping {
            let install = vl_services::board::install_id(&snapshot.local_root, &snapshot.settings);
            snapshot
                .settings
                .set("installId", serde_json::Value::String(install));
        }
        let shell = ShellState::initial(&snapshot.settings);
        let ports = vl_services::ports::PortsSnapshot::load(
            &snapshot.local_root,
            &snapshot.settings,
            &snapshot.catalog,
            snapshot.assets.as_ref(),
        );
        let mods =
            vl_services::mods::ModsSnapshot::load(&snapshot.local_root, snapshot.assets.as_ref());
        let mod_sets = vl_services::mod_sets::load(&snapshot.local_root).unwrap_or_default();
        let sessions = vl_services::sessions::SessionsSnapshot::load(&snapshot.local_root);
        let play = vl_services::play::load(&snapshot.local_root);
        let controller_profiles =
            vl_services::controllers::profiles::list_profiles(&snapshot.local_root);
        let controller_loaded = vl_services::controllers::profiles::load_active(
            &snapshot.local_root,
            &snapshot.settings,
        );
        let controller_draft = controller_loaded.clone();
        let controllers_drivers = vl_services::controllers::drivers::statuses();
        // Each check runs programs, so only setup waits for them.
        let setup = vl_services::onboarding::setup_due(&snapshot.settings);
        let first_run = setup.is_some();
        if first_run
            && snapshot.settings.string("language").is_none()
            && let Some(language) = super::language::for_locale(&vl_platform::locale())
            && let Ok(settings) =
                vl_services::store::set_setting(&snapshot.local_root, "language", language.into())
        {
            snapshot.settings = settings;
        }
        let deps = if first_run && setup != Some(vl_services::onboarding::SetupKind::News) {
            vl_services::deps::check()
        } else {
            Vec::new()
        };
        let onboarding = first_run.then(|| {
            super::onboarding::OnboardingState::new(
                &snapshot.local_root,
                &snapshot.settings,
                &deps,
                &controllers_drivers,
            )
        });
        let controllers = ControllerService::start(
            snapshot.local_root.clone(),
            controller_loaded.clone(),
            vl_services::controllers::uses_steam_input(&snapshot.settings),
            demo_start,
        );
        controllers.set_auto_pair(snapshot.settings.boolean("controllerAutoPair", true));
        controllers.set_direct(vl_services::controllers::passes_through(&snapshot.settings));
        let input_focus = cx.focus_handle();
        let (tx, rx) = std::sync::mpsc::channel();
        let (tray_tx, tray_rx) = std::sync::mpsc::channel();
        {
            // Mods a crash left parked come back before anything can be played.
            let root = snapshot.local_root.clone();
            let settings = snapshot.settings.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                vl_services::mods_actions::unpark_stranded(&root, &settings);
                let _ = tx.send(AppEvent::ModsChanged);
            });
        }
        vl_services::board::start_presence(snapshot.local_root.clone());
        if should_ping {
            let root = snapshot.local_root.clone();
            let settings = snapshot.settings.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                let ok = vl_services::board::record_launcher_ping(&root, &settings);
                let _ = tx.send(AppEvent::Done {
                    task: "bg:launcher-ping".to_owned(),
                    port: None,
                    ok,
                    message: String::new(),
                    refresh: vl_services::progress::RefreshKind::None,
                });
            });
        }
        super::pad::set_enabled(snapshot.settings.boolean("controllerUiNavigation", true));
        Self {
            snapshot,
            shell,
            ports,
            mods,
            sessions,
            hovered_tab: None,
            mods_detail: None,
            mod_settings: None,
            mod_reports: Default::default(),
            mod_reports_asked: 0,
            sessions_detail: None,
            save_manager: None,
            play,
            expanded_release: None,
            ports_scroll: ScrollHandle::new(),
            ports_scrolled_for: std::cell::RefCell::new(None),
            page_anim_key: std::cell::RefCell::new(String::new()),
            page_anim_seq: std::cell::Cell::new(0),
            ports_anim_key: std::cell::RefCell::new(None),
            ports_anim_seq: std::cell::Cell::new(0),
            primary_hover: None,
            primary_pressed: None,
            primary_motion: std::cell::RefCell::new(std::collections::HashMap::new()),
            last_tab: std::cell::Cell::new(None),
            was_port_screen: std::cell::Cell::new(false),
            tx,
            rx,
            tasks: HashMap::new(),
            port_progress: HashMap::new(),
            log_lines: Vec::new(),
            status_message: None,
            status_seq: 0,
            dialog: None,
            dialog_queue: std::collections::VecDeque::new(),
            main_window: None,
            tray: None,
            tray_tx,
            tray_rx,
            hidden_to_tray: false,
            auto_minimised: false,
            game_pid: 0,
            home_hold: Default::default(),
            away_from_game: false,
            input_paused: false,
            quitting: false,
            game_active: false,
            deps_due: false,
            check_misses: 0,
            check_retry_at: 0,
            window_width: std::cell::Cell::new(1240.0),
            steam: vl_services::steam::added(),
            mod_sets,
            was_typing: false,
            ports_sort_up: false,
            gpu_adapters: Vec::new(),
            mcp: Default::default(),
            quick_find: None,
            window_front: Default::default(),
            controller_front: false,
            settings_search: String::new(),
            toasts: Default::default(),
            share_view: None,
            dialog_needs_focus: false,
            input_focus,
            tools: None,
            find_view: None,
            layout_view: None,
            port_more: false,
            ports_filter: PortsFilter::All,
            ports_sort: PortsSort::Fit,
            ports_show_incompatible: true,
            ports_search: String::new(),
            mods_search: String::new(),
            online: pages::online::OnlineView::default(),
            mods_sort: ModSort::MostStars,
            mods_show_installed: false,
            mods_show_works: false,
            mods_chosen_port: None,
            mods_kind: None,
            compare_with: None,
            mods_page_key: std::cell::RefCell::new(String::new()),
            mods_opened: std::cell::Cell::new(std::time::Instant::now()),
            mods_scroll: ScrollHandle::new(),
            mod_images_loading: false,
            mod_images_attempted: std::collections::HashSet::new(),
            search_target: None,
            search_edit: TextEdit::default(),
            port_updates: HashMap::new(),
            port_update_results: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
            sessions_filter_port: None,
            sessions_filter_range: 0,
            sessions_sort: 0,
            app_update: None,
            found_ports: Default::default(),
            port_issues: Default::default(),
            update_screen: Default::default(),
            update_result: std::sync::Arc::new(std::sync::Mutex::new(None)),
            last_auto_check: vl_services::store::now_unix().max(0) as u128,
            last_running_check: 0,
            running_cache: std::collections::HashSet::new(),
            deps,
            protons: Vec::new(),
            onboarding,
            last_system_dark: std::cell::Cell::new(true),
            activities: Vec::new(),
            activity_keys: HashMap::new(),
            next_activity_id: 0,
            activity_expanded: false,
            install_queue: None,
            pending_installs: std::collections::VecDeque::new(),
            options_view: None,
            launch_menu: None,
            open_dropdown: None,
            failure_view: None,
            review_view: None,
            mod_votes: None,
            reviews_view: None,
            whats_new: std::collections::VecDeque::new(),
            console_window: None,
            pump_started: false,
            cache_report: None,
            cache_loading: false,
            started_background: false,
            controllers,
            controllers_view: vl_services::controllers::ControllersSnapshot::default(),
            controllers_drivers,
            controllers_selected: None,
            controllers_demo: demo_start,
            controller_profiles,
            controller_loaded,
            controller_draft,
            controllers_page: Default::default(),
            controllers_seen: 0,
            controllers_testing: None,
            controller_port: None,
            controller_rule_port: None,
            controller_mapping_open: false,
            controller_picker: None,
            controller_target_tab: None,
            controller_capturing: false,
            controller_finding: false,
            sessions_compare: Vec::new(),
        }
    }

    pub fn handle_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        super::pad::mark_user_input();
        if self.update_screen.open {
            match event.keystroke.key.as_str() {
                "escape" => self.close_update_screen(cx),
                "enter" => self.update_screen_go(cx),
                _ => {}
            }
            return;
        }
        if !self.whats_new.is_empty() {
            if matches!(event.keystroke.key.as_str(), "escape" | "enter" | "space") {
                self.close_whats_new(cx);
            }
            return;
        }
        // The same order as they are drawn: the one on top gets the key.
        if self.failure_view.is_some() && self.onboarding.is_none() {
            if event.keystroke.key == "escape" {
                self.close_failure_view(cx);
            }
            return;
        }
        if self.review_view.is_some() {
            self.review_key(event, cx);
            return;
        }
        if self.mod_votes.is_some() {
            if event.keystroke.key == "escape" {
                self.close_mod_votes(cx);
            }
            return;
        }
        if self.reviews_view.is_some() {
            if event.keystroke.key == "escape" {
                self.close_reviews(cx);
            }
            return;
        }
        if self.share_view.is_some() {
            match event.keystroke.key.as_str() {
                "escape" => self.close_share(cx),
                "enter" => self.send_share(cx),
                _ => {}
            }
            return;
        }
        if self.dialog.is_some() {
            self.dialog_key(event, window, cx);
            return;
        }
        if self.onboarding.is_some() {
            self.onboarding_key(event, window, cx);
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.quick_find.is_some() && !(key == "k" && shortcut_key(&event.keystroke.modifiers)) {
            self.quick_find_key(event, cx);
            return;
        }
        if key == "k" && shortcut_key(&event.keystroke.modifiers) && !self.controller_capturing {
            self.toggle_quick_find(cx);
            return;
        }
        if self.controller_capturing {
            if key == "escape" {
                self.controller_capturing = false;
                self.controller_finding = false;
                cx.notify();
            }
            return;
        }
        if self.layout_view.is_some() && self.layout_key(event, cx) {
            return;
        }
        if key == "escape" && self.back_step(cx) {
            return;
        }
        // With nothing left to close, the controller's Back leads to the first tab.
        if key == "escape"
            && super::pad::dispatching()
            && self.search_target.is_none()
            && self.shell.active_tab != Tab::Play
        {
            self.request_select_tab(Tab::Play, cx);
            return;
        }
        let Some(target) = self.search_target else {
            return;
        };
        match key {
            "escape" | "enter" => {
                self.search_target = None;
                cx.notify();
            }
            _ => {
                let mut edit = self.search_edit;
                if let Some(text) = self.search_text(target) {
                    edit.press(text, event, LINE, cx);
                }
                self.search_edit = edit;
                cx.notify();
            }
        }
    }

    /// Lets the player type into a search box.
    pub(super) fn focus_search(
        &mut self,
        target: SearchTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_target = Some(target);
        self.search_edit = self
            .search_text(target)
            .map(|text| TextEdit::at_end(text))
            .unwrap_or_default();
        window.focus(&self.input_focus, cx);
        cx.notify();
    }

    fn search_text(&mut self, target: SearchTarget) -> Option<&mut String> {
        Some(match target {
            SearchTarget::Ports => &mut self.ports_search,
            SearchTarget::Mods => &mut self.mods_search,
            SearchTarget::Online => &mut self.online.search,
            SearchTarget::OnlineName => &mut self.online.name,
            SearchTarget::Settings => &mut self.settings_search,
            SearchTarget::Options => &mut self.options_view.as_mut()?.query,
        })
    }

    /// Escape / controller B: step back out of the topmost overlay or subview.
    /// Returns true when something was closed. Modal dialogs and review are handled
    /// earlier by `handle_key`.
    pub fn back_step(&mut self, cx: &mut Context<Self>) -> bool {
        if self.quick_find.take().is_some() || self.open_dropdown.take().is_some() {
            super::pad::reset_focus();
            cx.notify();
            return true;
        }
        if self.update_screen.open {
            self.close_update_screen(cx);
            return true;
        }
        if !self.whats_new.is_empty() {
            self.close_whats_new(cx);
            super::pad::reset_focus();
            return true;
        }
        if self.failure_view.is_some() {
            self.close_failure_view(cx);
            super::pad::reset_focus();
            return true;
        }
        if self.mod_votes.is_some() {
            self.close_mod_votes(cx);
            return true;
        }
        if self.share_view.is_some() {
            self.close_share(cx);
            return true;
        }
        if self.launch_menu.take().is_some() {
            cx.notify();
            return true;
        }
        if let Some(view) = self.options_view.as_mut() {
            // A search is one step of its own.
            let typing = self.search_target.take().is_some();
            if typing || !view.query.is_empty() {
                view.query.clear();
                cx.notify();
                return true;
            }
        }
        if self.port_screen_open() {
            self.leave_port_screen(cx);
            return true;
        }
        if self.controllers_testing.take().is_some() {
            cx.notify();
            return true;
        }
        if self.controller_mapping_open {
            if self.controller_picker.take().is_some() {
                super::pad::reset_focus();
                cx.notify();
                return true;
            }
            super::pad::reset_focus();
            self.request_close_controller_mapping(None, cx);
            return true;
        }
        if self.shell.active_tab == Tab::Mods
            && (self.mod_settings.take().is_some() || self.mods_detail.take().is_some())
        {
            super::pad::reset_focus();
            cx.notify();
            return true;
        }
        if self.shell.active_tab == Tab::Online && self.online.close_details() {
            super::pad::reset_focus();
            cx.notify();
            return true;
        }
        if self.shell.active_tab == Tab::Statistics && self.sessions_compare.len() == 2 {
            self.sessions_compare.clear();
            super::pad::reset_focus();
            cx.notify();
            return true;
        }
        if self.shell.active_tab == Tab::Statistics && self.sessions_detail.take().is_some() {
            super::pad::reset_focus();
            cx.notify();
            return true;
        }
        if self.shell.active_tab == Tab::Settings && self.shell.settings_page != SettingsPage::Home
        {
            self.shell.select_settings_page(SettingsPage::Home);
            super::pad::reset_focus();
            cx.notify();
            return true;
        }
        if self.shell.active_tab == Tab::Play && self.expanded_release.take().is_some() {
            cx.notify();
            return true;
        }
        if self.activity_expanded {
            self.activity_expanded = false;
            cx.notify();
            return true;
        }
        if self.search_target.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }

    /// Primary action: rounded gradient outline (2px) + panel fill, with a
    /// spring-like hover lift (scale 1.03, 160 ms out / 220 ms in) and press
    /// squash (0.98, 80 ms). GPUI 0.3 has no div transform, so the scale is
    /// emulated by growing padding while negative margins keep layout stable.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn primary_button_ext(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        p: &Palette,
        font_size: f32,
        pad_x: f32,
        pad_y: f32,
        min_width: Option<f32>,
        action: PrimaryAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label: SharedString = label.into();
        let target = if self.primary_pressed == Some(id) {
            -0.65
        } else if self.primary_hover == Some(id) {
            1.0
        } else {
            0.0
        };
        let (from, target, seq, animate) = {
            let mut map = self.primary_motion.borrow_mut();
            let entry = map.entry(id).or_insert(PrimaryAnim {
                target,
                from: target,
                seq: 0,
            });
            if (entry.target - target).abs() > 0.001 {
                entry.from = entry.target;
                entry.target = target;
                entry.seq += 1;
            }
            (
                entry.from,
                entry.target,
                entry.seq,
                (entry.from - entry.target).abs() > 0.001,
            )
        };
        let (duration_ms, ease_out) = if target < 0.0 {
            (80u64, true)
        } else if target > from {
            (160u64, true)
        } else {
            (220u64, false)
        };
        let animate = animate && !cx.reduce_motion();
        let extra_x = ((label.chars().count() as f32 * 0.42 + 2.0) / 2.0).clamp(2.0, 10.0);
        let extra_y = 1.2_f32;
        let base_x = (pad_x - 2.0).max(0.0);
        let base_y = (pad_y - 2.0).max(0.0);
        let outline = extra(p.id).outline;
        let ease: fn(f32) -> f32 = if ease_out {
            ease_out_cubic
        } else {
            ease_in_cubic
        };

        let wrap_visual = |inner: AnyElement, fill: bool| -> Div {
            let mut visual = div()
                .relative()
                .rounded(px(8.0))
                .p(px(2.0))
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .w_full()
                        .h_full()
                        .child(widgets::gradient_strip_corners(
                            outline,
                            90.0,
                            false,
                            (8.0, 8.0, 8.0, 8.0),
                            p,
                        )),
                )
                .child(inner);
            if fill {
                visual = visual.size_full();
            }
            if let Some(width) = min_width {
                visual = visual.min_w(px(width));
            }
            visual
        };

        // Invisible sizer fixes the layout footprint so hover/press never move neighbours.
        let mut sizer_inner = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .px(px(base_x))
            .py(px(base_y))
            .rounded(px(6.0))
            .bg(rgb(p.panel))
            .text_color(rgb(p.text))
            .text_size(px(super::widgets::type_size(font_size)))
            .font_weight(FontWeight::SEMIBOLD);
        if let Some(path) = icon {
            sizer_inner = sizer_inner.child(
                svg()
                    .path(path)
                    .size(px(font_size + 3.0))
                    .text_color(rgb(p.text))
                    .mr(px(8.0)),
            );
        }
        sizer_inner = sizer_inner.child(label.clone());
        let sizer = wrap_visual(sizer_inner.into_any_element(), false);

        let group: SharedString = id.into();
        let value_at = move |u: f32| from + (target - from) * u;
        let font_at = move |v: f32| font_size + 0.9 * v;

        let mut layer_inner = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(base_x))
            .py(px(base_y))
            .rounded(px(6.0))
            .bg(rgb(p.panel))
            .text_color(rgb(p.text))
            .font_weight(FontWeight::SEMIBOLD)
            .group_hover(group.clone(), move |style| style.bg(rgb(p.panel2)));
        if let Some(path) = icon {
            layer_inner = layer_inner.child(
                svg()
                    .path(path)
                    .size(px(font_size + 3.0))
                    .text_color(rgb(p.text))
                    .mr(px(8.0)),
            );
        }
        layer_inner = layer_inner.child(label.clone());
        let layer_inner: AnyElement = if animate {
            layer_inner
                .with_animation(
                    SharedString::from(format!("primary-inner-{id}-{seq}")),
                    Animation::new(Duration::from_millis(duration_ms))
                        .with_easing(ease)
                        .with_max_fps(60.0),
                    move |el, u| el.text_size(px(font_at(value_at(u)))),
                )
                .into_any_element()
        } else {
            layer_inner
                .text_size(px(font_at(target)))
                .into_any_element()
        };

        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .flex()
            .child(wrap_visual(layer_inner, true));
        let layer: AnyElement = if animate {
            layer
                .with_animation(
                    SharedString::from(format!("primary-layer-{id}-{seq}")),
                    Animation::new(Duration::from_millis(duration_ms))
                        .with_easing(ease)
                        .with_max_fps(60.0),
                    move |el, u| {
                        let v = value_at(u);
                        el.top(px(-extra_y * v))
                            .bottom(px(-extra_y * v))
                            .left(px(-extra_x * v))
                            .right(px(-extra_x * v))
                    },
                )
                .into_any_element()
        } else {
            layer
                .top(px(-extra_y * target))
                .bottom(px(-extra_y * target))
                .left(px(-extra_x * target))
                .right(px(-extra_x * target))
                .into_any_element()
        };

        // The listener shell keeps one stable element id across hover and press;
        // only the inner visual layers animate, so clicks are never lost mid-press.
        let mut root = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .cursor_pointer()
            .group(group)
            .relative()
            .flex()
            .child(sizer.opacity(0.0))
            .child(layer)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.primary_hover = Some(id);
                } else {
                    if this.primary_hover == Some(id) {
                        this.primary_hover = None;
                    }
                    if this.primary_pressed == Some(id) {
                        this.primary_pressed = None;
                    }
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.primary_pressed = Some(id);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseUpEvent, _, cx| {
                    if this.primary_pressed == Some(id) {
                        this.primary_pressed = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseUpEvent, _, cx| {
                    if this.primary_pressed == Some(id) {
                        this.primary_pressed = None;
                        cx.notify();
                    }
                }),
            );
        root = root
            .on_click(cx.listener(move |this, _, window, cx| {
                match &action {
                    PrimaryAction::SubmitDialog => this.submit_dialog(window, cx),
                    PrimaryAction::ClosePortScreen => this.leave_port_screen(cx),
                    PrimaryAction::ImportAmericas => this.import_americas(cx),
                    PrimaryAction::ImportCustom => this.import_custom(cx),
                    PrimaryAction::CarrySaves => this.carry_saves(cx),
                    PrimaryAction::PortPrimary(port) => {
                        this.port_primary(port, cx);
                    }
                    PrimaryAction::PortUpdateNow(port) => {
                        this.update_now(port, cx);
                    }
                    PrimaryAction::CloseWhatsNew => {
                        this.close_whats_new(cx);
                    }
                    PrimaryAction::CaptureSave(port) => {
                        if this.save_manager.is_none() {
                            this.open_save_manager(port);
                        }
                        this.capture_save_dialog(window, cx);
                    }
                    PrimaryAction::OnboardingNext => this.onboarding_advance(cx),
                    PrimaryAction::OnboardingInstall => this.onboarding_install_packs(cx),
                    PrimaryAction::OnboardingShare => this.onboarding_share(cx),
                    PrimaryAction::OnboardingEnter => this.onboarding_enter(cx),
                    PrimaryAction::SendShare => this.send_share(cx),
                    PrimaryAction::ShowPorts => this.select_app_tab(Tab::Ports, cx),
                }
                cx.notify();
            }))
            .pad_main();
        root.into_any_element()
    }

    fn system_dark(window: &Window) -> bool {
        matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        )
    }

    pub(super) fn palette_for(&self, window: &Window) -> &'static Palette {
        let settings = &self.snapshot.settings;
        accessible_palette(
            &self.shell.theme_pref,
            Self::system_dark(window),
            settings.boolean("highContrast", false),
            settings.boolean("colorBlindStatus", false),
            settings.boolean("reduceEffects", false),
        )
    }

    pub(super) fn open_save_manager(&mut self, port_id: &str) {
        self.open_dropdown = None;
        self.search_target = None;
        self.launch_menu = None;
        self.options_view = None;
        self.tools = None;
        self.save_manager = Some(self.load_save_manager(port_id));
        super::pad::reset_focus();
    }

    pub(super) fn load_save_manager(&self, port_id: &str) -> SaveManagerView {
        let installed: Vec<(String, String)> = self
            .ports
            .rows
            .iter()
            .filter(|row| row.installed)
            .map(|row| (row.id.clone(), row.name.clone()))
            .collect();
        SaveManagerView::load(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
            &self.snapshot.catalog,
            self.snapshot.assets.as_ref(),
            &installed,
        )
    }

    pub(super) fn ensure_pump(&mut self, cx: &mut Context<Self>) {
        if self.pump_started {
            return;
        }
        self.pump_started = true;
        self.start_pump(cx);
    }

    fn header(&self, p: &Palette, festive: bool, cx: &mut Context<Self>, _maximized: bool) -> Div {
        let left = div()
            .id("titlebar-drag-left")
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .pl(px(16.0))
            .child(
                img(if festive {
                    "logo-christmas.png"
                } else {
                    "logo.png"
                })
                .size(px(24.0)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .ml(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .child("VICE"),
                    )
                    .child(
                        div()
                            .ml(px(4.0))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.tab))
                            .child("LAUNCHER"),
                    ),
            );
        #[cfg(target_os = "windows")]
        let left = left.window_control_area(gpui::WindowControlArea::Drag);
        #[cfg(target_os = "linux")]
        let left = left.on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _: &MouseDownEvent, window, _| window.start_window_move()),
        );
        #[cfg(target_os = "macos")]
        let left = left
            .pl(px(MAC_BUTTONS))
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                drag_mac_window(event, window);
            });

        let mut tabs = div().flex().items_center().h_full();
        for tab in Tab::ALL {
            let active = self.shell.active_tab == tab;
            let hovered = self.hovered_tab == Some(tab);
            let hover_target = if active { 0.35_f32 } else { 0.55_f32 };
            let hover_bg = div()
                .absolute()
                .top(px(6.0))
                .bottom(px(6.0))
                .left(px(3.0))
                .right(px(3.0))
                .rounded(px(10.0))
                .bg(rgb(p.panel2));
            let hover_layer: AnyElement = if hovered {
                let id = SharedString::from(format!("tab-hover-{}-{active}", tab.id()));
                hover_bg
                    .with_animation(
                        id,
                        Animation::new(Duration::from_millis(140))
                            .with_easing(ease_out_cubic)
                            .with_max_fps(60.0),
                        move |el, t| el.opacity(hover_target * t),
                    )
                    .into_any_element()
            } else {
                hover_bg.opacity(0.0).into_any_element()
            };

            let target = if active {
                44.0
            } else if hovered {
                32.0
            } else {
                26.0
            };
            let fill: AnyElement = if active {
                div()
                    .size_full()
                    .child(widgets::gradient_strip_rounded(
                        if festive {
                            extra(p.id).festive
                        } else {
                            extra(p.id).tab_line
                        },
                        90.0,
                        2.0,
                        false,
                        p,
                    ))
                    .into_any_element()
            } else {
                div()
                    .size_full()
                    .rounded(px(2.0))
                    .bg(rgb(p.tab))
                    .opacity(if hovered { 0.85 } else { 0.55 })
                    .into_any_element()
            };
            let line: AnyElement = if target > 26.0 {
                let from = 26.0_f32;
                let duration = if active { 320 } else { 170 };
                let ease: fn(f32) -> f32 = if active {
                    ease_out_back
                } else {
                    ease_out_cubic
                };
                let id = SharedString::from(format!("tab-line-{}-{}", tab.id(), target as u32));
                div()
                    .w(px(from))
                    .h(px(4.0))
                    .mt(px(4.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .child(fill)
                    .with_animation(
                        id,
                        Animation::new(Duration::from_millis(duration))
                            .with_easing(ease)
                            .with_max_fps(60.0),
                        move |el, t| el.w(px((from + (target - from) * t).max(0.0))),
                    )
                    .into_any_element()
            } else {
                div()
                    .w(px(26.0))
                    .h(px(4.0))
                    .mt(px(4.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .child(fill)
                    .into_any_element()
            };
            let color = if active || hovered { p.text } else { p.tab };
            let item = div()
                .id(SharedString::from(format!("tab-{}", tab.id())))
                .relative()
                .role(Role::Tab)
                .aria_label(tab.label())
                .cursor_pointer()
                .min_w(px(84.0))
                .h(px(52.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .active(|style| style.opacity(0.8))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(hover_layer)
                .child(div().relative().child(tab.label()))
                .child(line)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.hovered_tab = Some(tab);
                    } else if this.hovered_tab == Some(tab) {
                        this.hovered_tab = None;
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.controller_mapping_open {
                        let dirty = !this.controller_draft.same_mappings(&this.controller_loaded);
                        if dirty {
                            let next = (tab != Tab::Controllers).then_some(tab);
                            this.request_close_controller_mapping(next, cx);
                            return;
                        }
                        this.close_controller_mapping(cx);
                    }
                    this.select_app_tab(tab, cx);
                }));
            tabs = tabs.child(item);
        }

        let stop_button: Option<AnyElement> = self.running_port_id().map(|port_id| {
            widgets::danger_button("header-stop", "Stop", p)
                .mr(px(8.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stop_port(&port_id, cx);
                }))
                .pad_focus()
                .into_any_element()
        });
        #[cfg(target_os = "windows")]
        let right = {
            let mut right = div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex()
                .justify_end()
                .items_center()
                .child(
                    div()
                        .id("titlebar-drag-right")
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex()
                        .justify_end()
                        .items_center()
                        .window_control_area(gpui::WindowControlArea::Drag),
                );
            if let Some(button) = stop_button {
                right = right.child(button);
            }
            right.child(window_controls(p, _maximized))
        };
        #[cfg(not(target_os = "windows"))]
        let right = {
            let mut right = div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex()
                .justify_end()
                .items_center();
            #[cfg(target_os = "macos")]
            {
                right = right.child(
                    div()
                        .flex_1()
                        .h_full()
                        .on_mouse_down(MouseButton::Left, |event, window, _| {
                            drag_mac_window(event, window)
                        }),
                );
            }
            if let Some(button) = stop_button {
                right = right.child(button);
            }
            #[cfg(not(target_os = "macos"))]
            {
                right = right.child(window_controls_linux(
                    p,
                    _maximized,
                    Self::allow_main_close,
                    cx,
                ));
            }
            right
        };

        div()
            .h(px(52.0))
            .w_full()
            .flex()
            .items_center()
            .bg(rgb(p.panel))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(left)
            .child(tabs)
            .child(right)
    }

    fn activity_panel(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.activities.is_empty() {
            return div().into_any_element();
        }
        let mut visible: Vec<Activity> = self.activities.clone();
        visible.sort_by(|a, b| {
            a.started_at
                .partial_cmp(&b.started_at)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.id.cmp(&b.id))
        });
        let active: Vec<&Activity> = visible
            .iter()
            .filter(|activity| activity.state == super::actions::ActivityState::Running)
            .collect();
        let summary = if !active.is_empty() {
            if active.len() == 1 {
                let title = active[0].title.trim();
                if title.is_empty() {
                    "1 TASK RUNNING".to_owned()
                } else {
                    title.to_uppercase()
                }
            } else {
                format!("{} TASKS RUNNING", active.len())
            }
        } else if let Some(last) = visible.last() {
            let prefix = match last.state {
                super::actions::ActivityState::Done => "Done: ",
                super::actions::ActivityState::Cancelled => "Cancelled: ",
                super::actions::ActivityState::Failed => "Failed: ",
                super::actions::ActivityState::Running => "",
            };
            format!("{prefix}{}", last.title).to_uppercase()
        } else {
            String::new()
        };
        let mut percent_text = String::new();
        let mut overall: Option<f64> = None;
        let mut indeterminate = false;
        if !active.is_empty() {
            if active.len() == 1 {
                let only = active[0];
                let position = match only.percent {
                    Some(percent) => format!("{percent:.0}%"),
                    None => "Working…".to_owned(),
                };
                let detail = only.detail.trim();
                percent_text = if detail.is_empty() {
                    position
                } else {
                    format!("{detail} · {position}")
                };
                match only.percent {
                    Some(percent) => overall = Some(percent.clamp(0.0, 100.0)),
                    None => indeterminate = true,
                }
            } else {
                let known: Vec<f64> = active
                    .iter()
                    .filter_map(|activity| activity.percent)
                    .collect();
                let avg = known.iter().sum::<f64>() / known.len().max(1) as f64;
                indeterminate = known.is_empty();
                overall = Some(avg.clamp(0.0, 100.0));
                percent_text = if indeterminate {
                    "Working…".to_owned()
                } else {
                    format!("{avg:.0}%")
                };
            }
        }

        let mut header_right = div().flex().items_center();
        if let Some(queue) = &self.install_queue {
            let paused = queue.paused.load(std::sync::atomic::Ordering::SeqCst);
            header_right = header_right
                .child(
                    widgets::ghost_button_sized(
                        "queue-pause",
                        if paused { "Resume" } else { "Pause" },
                        p,
                        11.0,
                        7.0,
                        2.0,
                    )
                    .on_click(cx.listener({
                        let paused = queue.paused.clone();
                        move |this, _, _, cx| {
                            let next = !paused.load(std::sync::atomic::Ordering::SeqCst);
                            paused.store(next, std::sync::atomic::Ordering::SeqCst);
                            this.set_status(
                                if next {
                                    "Queue paused. The install in flight is not interrupted."
                                } else {
                                    "Queue resumed."
                                },
                                true,
                                cx,
                            );
                        }
                    }))
                    .pad_focus(),
                )
                .child(
                    widgets::ghost_button_sized("queue-skip", "Skip", p, 11.0, 7.0, 2.0)
                        .on_click(cx.listener({
                            let skip = queue.skip.clone();
                            move |this, _, _, cx| {
                                let current = this.port_progress.keys().next().cloned();
                                if let Some(port) = current {
                                    this.cancel_install_port(&port, cx);
                                    return;
                                }
                                skip.store(true, std::sync::atomic::Ordering::SeqCst);
                                this.set_status("Skipping the next port in the queue.", true, cx);
                            }
                        }))
                        .pad_focus(),
                )
                .child(
                    widgets::ghost_button_sized("queue-stop", "Stop", p, 11.0, 7.0, 2.0)
                        .on_click(cx.listener({
                            let stop = queue.stop.clone();
                            move |this, _, _, cx| {
                                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                                this.set_status(
                                    "Stopping the queue after the current port.",
                                    true,
                                    cx,
                                );
                            }
                        }))
                        .pad_focus(),
                );
        }
        header_right = header_right
            .when(!percent_text.is_empty(), |this| {
                this.child(
                    div()
                        .mr(px(8.0))
                        .font_family(super::fonts::mono())
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(percent_text),
                )
            })
            .child(
                widgets::ghost_button_sized(
                    "activity-toggle",
                    if self.activity_expanded {
                        "Collapse"
                    } else {
                        "Expand"
                    },
                    p,
                    11.0,
                    8.0,
                    2.0,
                )
                .min_h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.activity_expanded = !this.activity_expanded;
                    cx.notify();
                }))
                .pad_focus(),
            );

        let header = div()
            .mb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_family(super::fonts::mono())
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child(summary),
            )
            .child(header_right);

        let mut panel = div()
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(p.panel))
            .border_t_1()
            .border_color(rgb(p.line))
            .px(px(16.0))
            .pt(px(8.0))
            .pb(px(8.0))
            .child(header);
        if !active.is_empty() {
            let track = widgets::progress_track(
                SharedString::from("activity-sweep"),
                if indeterminate { None } else { overall },
                4.0,
                extra(p.id).progress,
                p,
            )
            .mb(px(4.0));
            panel = panel.child(track);
        }
        if self.activity_expanded {
            let mut rows = div()
                .id("activity-scroll")
                .max_h(px(132.0))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for activity in &visible {
                let (status_text, status_color) = match activity.state {
                    super::actions::ActivityState::Done => ("Done".to_owned(), p.muted),
                    super::actions::ActivityState::Failed => ("Failed".to_owned(), p.danger),
                    super::actions::ActivityState::Cancelled => ("Cancelled".to_owned(), p.muted),
                    super::actions::ActivityState::Running => (
                        match activity.percent {
                            Some(percent) => format!("{percent:.0}%"),
                            None => "Working…".to_owned(),
                        },
                        p.muted,
                    ),
                };
                let detail_color = if activity.state == super::actions::ActivityState::Failed {
                    p.danger
                } else {
                    p.muted
                };
                rows = rows.child(
                    div()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .pt(px(4.0))
                        .pb(px(4.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .mb(px(4.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .truncate()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.text))
                                        .child(activity.title.clone()),
                                )
                                .child(
                                    div()
                                        .ml(px(8.0))
                                        .font_family(super::fonts::mono())
                                        .text_size(px(11.0))
                                        .text_color(rgb(status_color))
                                        .child(status_text),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(rgb(detail_color))
                                .child(activity.detail.clone()),
                        ),
                );
            }
            panel = panel.child(rows);
        }
        panel.into_any_element()
    }

    /// Names what is on screen for the controller focus, which each page and dialog keeps.
    fn pad_place(&self, modal: bool, menu: bool) -> String {
        let page = if let Some(state) = &self.onboarding {
            format!(
                "start {}{}",
                state.step.index(),
                if state.privacy_ask { " ask" } else { "" }
            )
        } else if self.save_manager.is_some() {
            "saves".to_owned()
        } else if let Some(view) = &self.options_view {
            format!("options {:?}", view.page)
        } else if self.tools.is_some() {
            "tools".to_owned()
        } else if self.find_view.is_some() {
            "find".to_owned()
        } else if self.layout_view.is_some() {
            "layout".to_owned()
        } else {
            let part = match self.shell.active_tab {
                Tab::Controllers => self.controllers_page.label(),
                Tab::Settings => self.shell.settings_page.id(),
                Tab::Mods if self.mod_settings.is_some() => "settings",
                Tab::Mods if self.mods_detail.is_some() => "detail",
                Tab::Statistics if self.sessions_detail.is_some() => "detail",
                _ => "",
            };
            format!("{} {part}", self.shell.active_tab.label())
        };
        format!(
            "{page}{}{}",
            if modal { " dialog" } else { "" },
            if menu { " menu" } else { "" }
        )
    }

    /// What the buttons do here, named as they are printed on the controller in use.
    pub(super) fn pad_hint_bar(&self, p: &Palette) -> Div {
        let keys = super::pad::glyphs(self.controller_kind());
        let item = |key: &'static str, label: SharedString| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(rgb(p.panel2))
                        .border_1()
                        .border_color(rgb(p.line))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(p.text))
                        .child(key),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(p.muted))
                        .child(label),
                )
        };
        let focused = super::pad::focused_id().unwrap_or_default();
        let select: SharedString = if focused.starts_with("port-row-") {
            "Choose this port".into()
        } else if focused == "port-launch" {
            self.shell
                .selected_port
                .as_ref()
                .and_then(|id| self.ports.rows.iter().find(|row| &row.id == id))
                .map(|row| format!("{} {}", self.port_primary_state(row).label, row.name))
                .unwrap_or_else(|| "Press".to_owned())
                .into()
        } else {
            "Press".into()
        };
        let mut items: Vec<(&'static str, SharedString)> =
            vec![(keys.select, select), (keys.back, "Back".into())];
        if self.open_dropdown.is_none() && self.launch_menu.is_none() {
            if super::pad::has_main() {
                items.push((keys.main, "Go to main button".into()));
            }
            if self.modal_open() || self.port_screen_open() {
                items.push((keys.done, "Done".into()));
            }
            if !self.modal_open() && self.onboarding.is_none() {
                items.push((keys.tabs, "Tabs".into()));
                items.push((
                    keys.sections,
                    if matches!(self.shell.active_tab, Tab::Controllers | Tab::Settings) {
                        "Pages"
                    } else {
                        "Scroll a page"
                    }
                    .into(),
                ));
                items.push((keys.settings, "Settings".into()));
            }
            items.push(("Right stick", "Scroll".into()));
        }
        div()
            .min_h(px(32.0))
            .w_full()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_x(px(16.0))
            .gap_y(px(4.0))
            .py(px(4.0))
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .children(items.into_iter().map(|(key, label)| item(key, label)))
    }

    fn controller_indicator(&self, p: &Palette) -> Option<Div> {
        let devices = &self.controllers_view.devices;
        if devices.is_empty() {
            return None;
        }
        let real = devices
            .iter()
            .filter(|device| device.id != vl_services::controllers::demo::DEMO_ID)
            .count();
        let label = if real == 0 {
            "Demo controller".to_owned()
        } else if real == 1 {
            "Controller connected".to_owned()
        } else {
            format!("{real} controllers connected")
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .mr(px(8.0))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(99.0))
                .bg(widgets::with_alpha(p.success, 0x22))
                .border_1()
                .border_color(widgets::with_alpha(p.success, 0x77))
                .flex_none()
                .child(
                    svg()
                        .path("icons/check.svg")
                        .size(px(12.0))
                        .text_color(rgb(p.success)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.success))
                        .child(label),
                ),
        )
    }

    fn status_bar(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (left, is_error) = if let Some(message) = &self.status_message {
            (message.text.clone(), !message.ok)
        } else if let Some(error) = &self.snapshot.catalog_error {
            (format!("Catalogue: {error}"), true)
        } else if let Some(error) = &self.snapshot.settings_error {
            (format!("Settings: {error}"), true)
        } else {
            // The number of ports and the last check are on the right.
            (String::new(), false)
        };
        let checking_label = if self.tasks.contains_key("bg:update-check") {
            let installed = self.ports.rows.iter().filter(|row| row.installed).count();
            Some(format!("Checking {installed} installed ports…"))
        } else if self.tasks.contains_key("updates") {
            Some("Checking for updates…".to_owned())
        } else if self
            .tasks
            .keys()
            .any(|task| task.starts_with("update-check:"))
        {
            Some("Checking this port's repository…".to_owned())
        } else {
            self.tasks.get("bg:ports-refresh").map(|task| {
                if task.label.starts_with("Refreshing") {
                    "Checking PortWatch…".to_owned()
                } else {
                    "Reading the port list…".to_owned()
                }
            })
        };
        let checked_percent = self
            .tasks
            .iter()
            .find(|(task, _)| {
                matches!(
                    task.as_str(),
                    "bg:update-check" | "updates" | "bg:ports-refresh"
                ) || task.starts_with("update-check:")
            })
            .and_then(|(_, task)| task.percent);
        // Under the ports, not in the title bar: there it ran over the tabs of a small window.
        let tracker = div()
            .ml(px(12.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(11.0));
        let tracker = match checking_label {
            Some(label) => {
                tracker
                    .text_color(rgb(p.text))
                    .child(label)
                    .child(div().w(px(64.0)).child(widgets::progress_track(
                        SharedString::from("status-check-sweep"),
                        checked_percent,
                        3.0,
                        extra(p.id).progress,
                        p,
                    )))
            }
            None => tracker.text_color(rgb(p.muted)).child(catalog_tracker_text(
                &self.snapshot.settings,
                self.ports.rows.len(),
            )),
        };
        let update_button: Option<AnyElement> = self
            .app_update
            .as_ref()
            .filter(|_| !self.tasks.contains_key("app-update"))
            .map(|info| {
                widgets::ghost_button_sized(
                    "status-update",
                    if self.update_screen.ready.is_some() {
                        "Restart to update".to_owned()
                    } else {
                        format!("Update launcher · {}", info.version)
                    },
                    p,
                    11.0,
                    8.0,
                    2.0,
                )
                .mr(px(8.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.offer_app_update();
                    cx.notify();
                }))
                .pad_focus()
                .into_any_element()
            });
        let color = if is_error { p.danger } else { p.muted };
        div()
            .h(px(32.0))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(16.0))
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.window))
            .text_size(px(11.0))
            .text_color(rgb(color))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(left))
            .child(
                div()
                    .flex()
                    .items_center()
                    .children(update_button)
                    .when(self.controller_indicator(p).is_some(), |style| {
                        style.child(self.controller_indicator(p).unwrap())
                    })
                    .child(
                        div()
                            .id("status-find")
                            .role(Role::Button)
                            .aria_label("Find anything")
                            .cursor_pointer()
                            .rounded(px(6.0))
                            .px(px(8.0))
                            .py(px(2.0))
                            .text_color(rgb(p.muted))
                            .hover(|style| style.bg(rgb(p.panel2)).text_color(rgb(p.text)))
                            .child("Find anything  ·  Ctrl K")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_quick_find(cx)))
                            .pad_focus_ring(6.0),
                    )
                    .child(
                        div()
                            .id("status-suggest")
                            .role(Role::Button)
                            .aria_label("Suggest")
                            .cursor_pointer()
                            .rounded(px(6.0))
                            .px(px(8.0))
                            .py(px(2.0))
                            .text_color(rgb(p.muted))
                            .hover(|style| style.bg(rgb(p.panel2)).text_color(rgb(p.text)))
                            .child("Suggest")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let url = format!("{}/issues/new", super::actions::REPO_URL);
                                if let Err(error) = vl_platform::open_url(&url) {
                                    this.show_info("Could not open the link", error);
                                    cx.notify();
                                }
                            }))
                            .pad_focus_ring(6.0),
                    )
                    .child(
                        div()
                            .id("status-star")
                            .role(Role::Button)
                            .aria_label("Star on GitHub")
                            .cursor_pointer()
                            .rounded(px(6.0))
                            .px(px(8.0))
                            .py(px(2.0))
                            .text_color(rgb(p.muted))
                            .hover(|style| style.bg(rgb(p.panel2)).text_color(rgb(p.text)))
                            .child("★ Star on GitHub")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(error) = vl_platform::open_url(super::actions::REPO_URL)
                                {
                                    this.show_info("Could not open the link", error);
                                    cx.notify();
                                }
                            }))
                            .pad_focus_ring(6.0),
                    )
                    .child(tracker),
            )
    }
}

fn catalog_tracker_text(settings: &vl_core::settings::Settings, rows: usize) -> String {
    let updated = settings
        .string("lastCheckUtc")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(vl_services::ports::ago_text)
        .filter(|text| !text.is_empty());
    match updated {
        Some(ago) => format!("{rows} ports · checked {ago}"),
        None => format!("{rows} ports · not checked yet"),
    }
}

#[cfg(target_os = "windows")]
fn window_control_button(
    id: &'static str,
    area: gpui::WindowControlArea,
    label: &'static str,
    icon: &'static str,
    p: &Palette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .window_control_area(area)
        .flex_none()
        .w(px(40.0))
        .h(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(p.panel2)))
        .active(|style| style.bg(rgb(p.panel2)).opacity(0.8))
        .child(svg().path(icon).size(px(12.0)).text_color(rgb(p.text)))
}

/// The room macOS needs for its own three window buttons.
#[cfg(target_os = "macos")]
const MAC_BUTTONS: f32 = 84.0;

/// Moves the window with the header, and does what the player set for a double click on a title.
#[cfg(target_os = "macos")]
fn drag_mac_window(event: &MouseDownEvent, window: &mut Window) {
    if event.click_count == 2 {
        window.titlebar_double_click();
    } else {
        window.start_window_move();
    }
}

/// Whether the key that goes with shortcuts is held: Command on a Mac, Ctrl elsewhere.
pub(super) fn shortcut_key(modifiers: &gpui::Modifiers) -> bool {
    if vl_services::mac::ON_MAC {
        modifiers.platform
    } else {
        modifiers.control
    }
}

/// Whether Alt keeps a key from typing. On a Mac, Option types characters such as @ and {.
pub(super) fn alt_blocks(modifiers: &gpui::Modifiers) -> bool {
    modifiers.alt && !vl_services::mac::ON_MAC
}

#[cfg(target_os = "linux")]
pub(super) fn window_controls_linux<T: 'static>(
    p: &Palette,
    maximized: bool,
    on_close: fn(&mut T, &mut Window, &mut Context<T>) -> bool,
    cx: &mut Context<T>,
) -> Div {
    let max_icon = if maximized {
        "icons/win-restore.svg"
    } else {
        "icons/win-maximize.svg"
    };
    let max_label = if maximized { "Restore" } else { "Maximize" };
    let control = |id: &'static str, label: &'static str, icon: &'static str| {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .w(px(40.0))
            .h(px(32.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(p.panel2)))
            .active(|style| style.bg(rgb(p.panel2)).opacity(0.8))
            .child(svg().path(icon).size(px(12.0)).text_color(rgb(p.text)))
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(2.0))
        .pr(px(8.0))
        .child(
            control("win-min", "Minimize", "icons/win-minimize.svg")
                .on_click(cx.listener(|_, _, window, _| window.minimize_window())),
        )
        .child(
            control("win-max", max_label, max_icon).on_click(cx.listener(|_, _, window, cx| {
                window.zoom_window();
                cx.notify();
            })),
        )
        .child(
            div()
                .id("win-close")
                .role(Role::Button)
                .aria_label("Close")
                .group("win-close")
                .flex_none()
                .w(px(40.0))
                .h(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|style| style.bg(gpui::rgb(0xE81123)))
                .active(|style| style.bg(gpui::rgb(0xC50F1F)))
                .child(
                    svg()
                        .path("icons/win-close.svg")
                        .size(px(12.0))
                        .text_color(rgb(p.text))
                        .group_hover("win-close", |style| style.text_color(gpui::white())),
                )
                // The compositor never asks for this button, so ask what the close request asks.
                .on_click(cx.listener(move |this, _, window, cx| {
                    if on_close(this, window, cx) {
                        window.remove_window();
                    }
                })),
        )
}

#[cfg(target_os = "windows")]
fn window_controls(p: &Palette, maximized: bool) -> Div {
    let max_icon = if maximized {
        "icons/win-restore.svg"
    } else {
        "icons/win-maximize.svg"
    };
    let max_label = if maximized { "Restore" } else { "Maximize" };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(2.0))
        .pr(px(8.0))
        .child(window_control_button(
            "win-min",
            gpui::WindowControlArea::Min,
            "Minimize",
            "icons/win-minimize.svg",
            p,
        ))
        .child(window_control_button(
            "win-max",
            gpui::WindowControlArea::Max,
            max_label,
            max_icon,
            p,
        ))
        .child(
            div()
                .id("win-close")
                .role(Role::Button)
                .aria_label("Close")
                .window_control_area(gpui::WindowControlArea::Close)
                .group("win-close")
                .flex_none()
                .w(px(40.0))
                .h(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|style| style.bg(gpui::rgb(0xE81123)))
                .active(|style| style.bg(gpui::rgb(0xC50F1F)))
                .child(
                    svg()
                        .path("icons/win-close.svg")
                        .size(px(12.0))
                        .text_color(rgb(p.text))
                        .group_hover("win-close", |style| style.text_color(gpui::white())),
                ),
        )
}

#[cfg(target_os = "windows")]
fn window_overlay(p: &Palette, maximized: bool) -> Div {
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w_full()
        .h(px(36.0))
        .flex()
        .items_center()
        .justify_end()
        .child(
            div()
                .id("titlebar-drag-overlay")
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .window_control_area(gpui::WindowControlArea::Drag),
        )
        .child(window_controls(p, maximized))
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

/// WPF's BackEase(Amplitude=0.45, EaseOut) for the selected tab underline.
fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

impl Render for LauncherApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window_width
            .set(f32::from(window.viewport_size().width));
        let reduce_motion = self.snapshot.settings.reduce_motion();
        let bold_text = self.snapshot.settings.boolean("boldText", false);
        let root_weight = if bold_text {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        };
        cx.set_reduce_motion(reduce_motion);
        super::language::select(self.snapshot.settings.string("language"));
        let p = self.palette_for(window);
        let modal = self.modal_open();
        let menu = self.open_dropdown.is_some() || self.launch_menu.is_some();
        super::pad::begin_frame(
            p,
            modal,
            menu,
            self.pad_place(modal, menu),
            self.snapshot.settings.boolean("highContrast", false),
        );
        let viewport = window.viewport_size();
        super::pad::set_viewport(f32::from(viewport.width), f32::from(viewport.height));
        self.last_system_dark.set(Self::system_dark(window));
        self.window_front.set(Some(window.is_window_active()));
        if self.onboarding.is_some() {
            // Onboarding runs runtime-pack installs in background tasks, so the event pump must be
            // alive before the shell appears; normal network checks still wait for setup to end.
            self.ensure_pump(cx);
            if self
                .onboarding
                .as_ref()
                .is_some_and(|state| state.needs_focus)
            {
                if let Some(state) = self.onboarding.as_mut() {
                    state.needs_focus = false;
                }
                window.focus(&self.input_focus, cx);
                self.onboarding_check_saved(cx);
                self.read_carry_saves(cx);
            }
            window.set_window_title(match &self.onboarding {
                Some(state) if state.by_hand => "Carry over saves",
                Some(state) if state.updated || state.news => "ViceLauncher was updated",
                _ => "Set up ViceLauncher",
            });
            let body = super::onboarding::render(self, p, cx);
            #[allow(unused_mut)]
            let mut root = div().relative().size_full().child(body);
            #[cfg(target_os = "windows")]
            {
                root = root.child(window_overlay(p, window.is_maximized()));
            }
            #[cfg(target_os = "linux")]
            {
                root = root.child(div().absolute().top(px(8.0)).right(px(8.0)).child(
                    window_controls_linux(p, window.is_maximized(), Self::allow_main_close, cx),
                ));
            }
            if self.dialog.is_some() {
                if self.dialog_needs_focus {
                    self.dialog_needs_focus = false;
                    window.focus(&self.input_focus, cx);
                }
                super::pad::collect_modal_targets();
                root = root.child(super::dialogs::render(self, p, cx));
            }
            let root = root
                .track_focus(&self.input_focus)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.handle_key(event, window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, _| super::pad::mark_user_input()),
                )
                .on_mouse_move(cx.listener(|_, event: &gpui::MouseMoveEvent, _, _| {
                    super::pad::mark_mouse(event.position);
                }));
            return root
                .font_family(super::fonts::ui())
                .font_weight(root_weight)
                .line_height(gpui::relative(1.333))
                .text_size(px(13.0))
                .bg(rgb(p.window))
                .text_color(rgb(p.text));
        }
        let screen_open = self.port_screen_open();
        let tab_changed = self.last_tab.get() != Some(self.shell.active_tab);
        if screen_open != self.was_port_screen.get() || tab_changed {
            self.primary_hover = None;
            self.primary_pressed = None;
            self.primary_motion.borrow_mut().clear();
            self.last_tab.set(Some(self.shell.active_tab));
            self.was_port_screen.set(screen_open);
        }
        window.set_window_title("ViceLauncher");
        if self.shell.active_tab != Tab::Ports {
            *self.ports_anim_key.borrow_mut() = None;
        }
        let detail_key = format!(
            "{}:{}:{}",
            self.mods_detail.as_deref().unwrap_or(""),
            if self.sessions_compare.len() == 2 {
                "compare"
            } else {
                self.sessions_detail.as_deref().unwrap_or("")
            },
            self.controllers_page.label()
        );
        let screen = if self.save_manager.is_some() {
            "saves"
        } else if self.options_view.is_some() {
            "options"
        } else if self.tools.is_some() {
            "tools"
        } else if self.find_view.is_some() {
            "find"
        } else if self.layout_view.is_some() {
            "layout"
        } else {
            ""
        };
        let page_key = format!("{}-{screen}-{detail_key}", self.shell.active_tab.id());
        let page_seq = {
            let mut current = self.page_anim_key.borrow_mut();
            if *current != page_key {
                *current = page_key.clone();
                self.page_anim_seq.set(self.page_anim_seq.get() + 1);
            }
            self.page_anim_seq.get()
        };
        let system_dark = Self::system_dark(window);
        if !self.started_background {
            self.started_background = true;
            self.ensure_pump(cx);
            self.auto_setup_controllers(cx);
            self.check_deps(false, cx);
            self.report_last_update(cx);
            cx.spawn(async move |this, cx| {
                let cards = cx
                    .background_executor()
                    .spawn(async { vl_services::score::gpu_adapters() })
                    .await;
                let _ = this.update(cx, |app, _| {
                    vl_services::debug_log::write(
                        "app",
                        &format!(
                            "graphics cards: {cards:?}, using {}",
                            app.ports.rig.gpu_name
                        ),
                    );
                    app.gpu_adapters = cards;
                });
            })
            .detach();
            if self.snapshot.settings.boolean("keepInTray", false)
                && vl_platform::desktop::SUPPORTS_TRAY
            {
                self.ensure_tray();
            }
            if self.snapshot.settings.boolean("checkOnStart", true) {
                self.refresh_ports_live(false, cx);
                self.refresh_mods_live(false, cx);
                self.start_app_update_check(cx);
            }
            self.refresh_play_live(cx);
        }
        if self.options_view.is_none() && self.tools.is_none() && self.shell.active_tab == Tab::Mods
        {
            self.ensure_mod_images(cx);
        }
        // Also when the launcher starts on this tab.
        if self.shell.active_tab == Tab::Online && self.online.never_asked() {
            self.refresh_online(false, cx);
        }
        if self.dialog_needs_focus {
            self.dialog_needs_focus = false;
            window.focus(&self.input_focus, cx);
        } else if self.search_target.is_some() && !self.input_focus.is_focused(window) {
            window.focus(&self.input_focus, cx);
        }
        let typing = self.search_target.is_some()
            || self.quick_find.is_some()
            || self
                .dialog
                .as_ref()
                .is_some_and(|dialog| !dialog.fields.is_empty() && !dialog.choice_submits);
        if typing && !self.was_typing && vl_services::device::steam_mode() {
            vl_services::device::open_keyboard();
        }
        self.was_typing = typing;
        let body: AnyElement = if self.save_manager.is_some() {
            super::save_manager::render(self, p, cx)
        } else if self.options_view.is_some() {
            super::options::render(self, p, cx)
        } else if self.tools.is_some() {
            super::tools::render(self, p, cx)
        } else if self.find_view.is_some() {
            super::find_ports::render(self, p, cx)
        } else if self.layout_view.is_some() {
            super::layout_editor::render(self, p, cx)
        } else {
            match self.shell.active_tab {
                Tab::Play => pages::play::render(self, p, cx),
                Tab::Ports => pages::ports::render(self, p, cx),
                Tab::Mods => pages::mods::render(self, p, cx),
                Tab::Online => pages::online::render(self, p, cx),
                Tab::Controllers => pages::controllers::render(self, p, cx),
                Tab::Statistics => pages::sessions::render(self, p, cx),
                Tab::Settings => pages::settings::render(self, p, cx, system_dark),
            }
        };
        let page = div().size_full().child(body).with_animation(
            SharedString::from(format!("page-{}-{page_seq}", page_key)),
            Animation::new(Duration::from_millis(140))
                .with_easing(ease_out_cubic)
                .with_max_fps(60.0),
            |el, t| el.opacity(t),
        );
        let festive = vl_services::festive::active(&self.snapshot.settings);
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(super::fonts::ui())
            .font_weight(root_weight)
            .line_height(gpui::relative(1.333))
            .text_size(px(13.0))
            .bg(rgb(p.window))
            .text_color(rgb(p.text))
            .child(self.header(p, festive, cx, window.is_maximized()))
            .child(div().flex_1().min_h(px(0.0)).child(page))
            .child(self.activity_panel(p, cx))
            .when(super::pad::is_in_use(), |style| {
                style.child(self.pad_hint_bar(p))
            })
            // A low screen has room for one bar; button hints matter more unless there is news.
            .when(
                !(super::pad::is_in_use()
                    && window.viewport_size().height < px(700.0)
                    && self.status_message.is_none()
                    && self.app_update.is_none()),
                |style| style.child(self.status_bar(p, cx)),
            );
        if self.failure_view.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::failure::render(self, p, cx));
        } else if self.review_view.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::review::render(self, p, cx));
        } else if self.mod_votes.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::mod_votes::render(self, p, cx));
        } else if self.reviews_view.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::reviews::render(self, p, cx));
        } else if self.share_view.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::share::render(self, p, cx));
        } else if self.dialog.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::dialogs::render(self, p, cx));
        } else if self.quick_find.is_some() {
            super::pad::collect_modal_targets();
            root = root.child(super::quick_find::render(self, p, cx));
        } else if !self.toasts.is_empty() {
            root = root.child(super::toast::render(self, p, cx));
        }
        if !self.whats_new.is_empty() {
            super::pad::collect_modal_targets();
            root = root.child(super::whats_new::render(self, p, cx));
        }
        if self.update_screen.open {
            super::pad::collect_modal_targets();
            root = root.child(super::update_screen::render(self, p, cx));
        }
        if festive {
            root = root.child(super::festive::overlay(p, reduce_motion));
        }
        root.track_focus(&self.input_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, _| super::pad::mark_user_input()),
            )
            .on_mouse_move(cx.listener(|_, event: &gpui::MouseMoveEvent, _, _| {
                super::pad::mark_mouse(event.position);
            }))
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.handle_dropped_files(paths, window, cx);
                }),
            )
    }
}

/// The size the window had when it was last closed, never smaller than its minimum.
fn window_size(settings: &vl_core::settings::Settings) -> gpui::Size<gpui::Pixels> {
    let stored = |index: usize| {
        settings
            .raw("rustWindowSize")
            .and_then(|value| value.get(index))
            .and_then(serde_json::Value::as_f64)
            .map(|value| value as f32)
    };
    size(
        px(stored(0).unwrap_or(1240.0).clamp(980.0, 8000.0)),
        px(stored(1).unwrap_or(800.0).clamp(520.0, 8000.0)),
    )
}

#[cfg(target_os = "macos")]
gpui::actions!(vicelauncher, [QuitLauncher]);

/// macOS gives a program without this menu no way to quit from the keyboard.
#[cfg(target_os = "macos")]
fn mac_menu(cx: &mut App) {
    cx.bind_keys([gpui::KeyBinding::new("cmd-q", QuitLauncher, None)]);
    cx.set_menus([gpui::Menu::new("ViceLauncher")
        .items([gpui::MenuItem::action("Quit ViceLauncher", QuitLauncher)])]);
}

pub fn run_with_demo(demo: bool) {
    let local_root = vl_platform::app_local_root();
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| local_root.clone());
    let snapshot = load_startup(&local_root, &exe_dir);
    vl_services::debug_log::start(&snapshot.local_root, &snapshot.settings);
    let start_size = window_size(&snapshot.settings);
    let big_screen = vl_services::device::big_screen(&snapshot.settings);
    let reduce_motion = snapshot.settings.reduce_motion();
    #[cfg(target_os = "linux")]
    let festive_icon = vl_services::festive::active(&snapshot.settings);
    let assets_base = snapshot
        .assets
        .as_ref()
        .map(|layout| layout.root().to_path_buf())
        .unwrap_or(exe_dir);
    #[cfg(target_os = "linux")]
    super::window_icon::sync_linux_icon(&assets_base, festive_icon);
    #[cfg(target_os = "linux")]
    let window_icon = super::window_icon::load_window_icon(&assets_base, festive_icon);

    gpui_platform::application()
        .with_assets(AppAssets::new(assets_base))
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            super::fonts::init(&cx.text_system().all_font_names());
            #[cfg(target_os = "macos")]
            mac_menu(cx);
            cx.set_reduce_motion(reduce_motion);
            let bounds = Bounds::centered(None, start_size, cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(if big_screen {
                        WindowBounds::Fullscreen(bounds)
                    } else {
                        WindowBounds::Windowed(bounds)
                    }),
                    window_min_size: Some(size(px(980.0), px(520.0))),
                    app_id: Some(super::window_icon::APP_ID.to_owned()),
                    #[cfg(target_os = "linux")]
                    icon: window_icon,
                    titlebar: Some(TitlebarOptions {
                        title: Some("ViceLauncher".into()),
                        appears_transparent: cfg!(any(target_os = "windows", target_os = "macos")),
                        traffic_light_position: cfg!(target_os = "macos")
                            .then(|| gpui::point(px(18.0), px(19.0))),
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let app = cx.new(|cx| LauncherApp::new(snapshot, demo, cx));
                    let handle = window.window_handle();
                    app.update(cx, |app, _| app.main_window = Some(handle));
                    #[cfg(target_os = "macos")]
                    {
                        let weak = app.downgrade();
                        cx.on_action(move |_: &QuitLauncher, cx| {
                            if weak.update(cx, |app, cx| app.quit(cx)).is_err() {
                                cx.quit();
                            }
                        });
                    }
                    let weak = app.downgrade();
                    window.on_window_should_close(&*cx, move |window, cx| {
                        weak.update(cx, |app, cx| app.allow_main_close(window, cx))
                            .unwrap_or(true)
                    });
                    app
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
