use std::collections::HashMap;
use std::env;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext, Bounds, Context, Div, FocusHandle,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, QuitMode, Render, Role,
    ScrollHandle, SharedString, TaskExt, TitlebarOptions, Window, WindowAppearance, WindowBounds,
    WindowOptions, div, img, px, rgb, size, svg,
};

use super::actions::{
    Activity, DialogState, InstallQueueState, PendingInstall, PortsFilter, PortsSort,
    PrimaryAction, SearchTarget, StatusMessage, TaskView, ToolsView,
};
use super::palette::{Palette, palette};
use super::palette_extra::extra;
use super::save_manager::SaveManagerView;
use super::state::{ShellState, Tab};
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
    pub(super) save_manager_seq: std::cell::Cell<u64>,
    pub(super) primary_hover: Option<&'static str>,
    pub(super) primary_pressed: Option<&'static str>,
    pub(super) primary_motion:
        std::cell::RefCell<std::collections::HashMap<&'static str, PrimaryAnim>>,
    last_tab: std::cell::Cell<Option<Tab>>,
    was_save_manager: std::cell::Cell<bool>,
    pub(super) tx: Sender<AppEvent>,
    pub(super) rx: Receiver<AppEvent>,
    pub(super) tasks: HashMap<String, TaskView>,
    pub(super) port_progress: HashMap<String, super::actions::PortProgress>,
    pub(super) log_lines: Vec<String>,
    pub(super) status_message: Option<StatusMessage>,
    pub(super) status_seq: u64,
    pub(super) dialog: Option<DialogState>,
    pub(super) dialog_needs_focus: bool,
    pub(super) input_focus: FocusHandle,
    pub(super) tools: Option<ToolsView>,
    pub(super) ports_filter: PortsFilter,
    pub(super) ports_sort: PortsSort,
    pub(super) ports_show_incompatible: bool,
    pub(super) ports_search: String,
    pub(super) mods_search: String,
    pub(super) mods_sort: ModSort,
    pub(super) mods_show_installed: bool,
    pub(super) mods_show_works: bool,
    pub(super) mods_chosen_port: Option<String>,
    pub(super) search_target: Option<SearchTarget>,
    pub(super) port_updates: HashMap<String, PortUpdateInfo>,
    pub(super) port_update_results:
        std::sync::Arc<std::sync::Mutex<HashMap<String, PortUpdateInfo>>>,
    pub(super) sessions_filter_port: Option<String>,
    pub(super) sessions_filter_range: u8,
    pub(super) sessions_sort: u8,
    pub(super) app_update: Option<vl_services::updater::AppUpdateInfo>,
    pub(super) update_result:
        std::sync::Arc<std::sync::Mutex<Option<vl_services::updater::AppUpdateInfo>>>,
    pub(super) last_auto_check: u128,
    pub(super) last_running_check: u128,
    pub(super) running_cache: std::collections::HashSet<String>,
    pub(super) deps: Vec<vl_services::deps::DepItem>,
    pub(super) last_system_dark: std::cell::Cell<bool>,
    pub(super) activities: Vec<Activity>,
    pub(super) activity_keys: HashMap<String, u64>,
    pub(super) next_activity_id: u64,
    pub(super) activity_expanded: bool,
    pub(super) install_queue: Option<InstallQueueState>,
    pub(super) pending_installs: std::collections::VecDeque<PendingInstall>,
    pub(super) options_view: Option<super::options::OptionsView>,
    pub(super) launch_menu: Option<String>,
    pub(super) failure_view: Option<super::failure::FailureView>,
    pub(super) review_view: Option<super::review::ReviewView>,
    pub(super) console_window: Option<gpui::WindowHandle<super::console_window::ConsoleView>>,
    pub(super) started_background: bool,
}

#[derive(Clone, Copy)]
pub(super) struct PrimaryAnim {
    target: f32,
    from: f32,
    seq: u64,
}

impl LauncherApp {
    pub fn new(snapshot: StartupSnapshot, cx: &mut Context<Self>) -> Self {
        let shell = ShellState::initial(&snapshot.settings);
        let ports = vl_services::ports::PortsSnapshot::load(
            &snapshot.local_root,
            &snapshot.settings,
            &snapshot.catalog,
            snapshot.assets.as_ref(),
        );
        let mods =
            vl_services::mods::ModsSnapshot::load(&snapshot.local_root, snapshot.assets.as_ref());
        let sessions = vl_services::sessions::SessionsSnapshot::load(&snapshot.local_root);
        let play = vl_services::play::load(&snapshot.local_root);
        let input_focus = cx.focus_handle();
        let (tx, rx) = std::sync::mpsc::channel();
        Self {
            snapshot,
            shell,
            ports,
            mods,
            sessions,
            hovered_tab: None,
            mods_detail: None,
            sessions_detail: None,
            save_manager: None,
            play,
            expanded_release: Some(0),
            ports_scroll: ScrollHandle::new(),
            ports_scrolled_for: std::cell::RefCell::new(None),
            page_anim_key: std::cell::RefCell::new(String::new()),
            page_anim_seq: std::cell::Cell::new(0),
            ports_anim_key: std::cell::RefCell::new(None),
            ports_anim_seq: std::cell::Cell::new(0),
            save_manager_seq: std::cell::Cell::new(0),
            primary_hover: None,
            primary_pressed: None,
            primary_motion: std::cell::RefCell::new(std::collections::HashMap::new()),
            last_tab: std::cell::Cell::new(None),
            was_save_manager: std::cell::Cell::new(false),
            tx,
            rx,
            tasks: HashMap::new(),
            port_progress: HashMap::new(),
            log_lines: Vec::new(),
            status_message: None,
            status_seq: 0,
            dialog: None,
            dialog_needs_focus: false,
            input_focus,
            tools: None,
            ports_filter: PortsFilter::All,
            ports_sort: PortsSort::Fit,
            ports_show_incompatible: true,
            ports_search: String::new(),
            mods_search: String::new(),
            mods_sort: ModSort::MostUsed,
            mods_show_installed: false,
            mods_show_works: false,
            mods_chosen_port: None,
            search_target: None,
            port_updates: HashMap::new(),
            port_update_results: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
            sessions_filter_port: None,
            sessions_filter_range: 0,
            sessions_sort: 0,
            app_update: None,
            update_result: std::sync::Arc::new(std::sync::Mutex::new(None)),
            last_auto_check: vl_services::store::now_unix().max(0) as u128,
            last_running_check: 0,
            running_cache: std::collections::HashSet::new(),
            deps: vl_services::deps::check(),
            last_system_dark: std::cell::Cell::new(true),
            activities: Vec::new(),
            activity_keys: HashMap::new(),
            next_activity_id: 0,
            activity_expanded: false,
            install_queue: None,
            pending_installs: std::collections::VecDeque::new(),
            options_view: None,
            launch_menu: None,
            failure_view: None,
            review_view: None,
            console_window: None,
            started_background: false,
        }
    }

    pub fn handle_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() {
            self.dialog_key(event, window, cx);
            return;
        }
        if self.review_view.is_some() {
            self.review_key(event, cx);
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape" && self.failure_view.is_some() {
            self.close_failure_view(cx);
            return;
        }
        if key == "escape" && self.launch_menu.is_some() {
            self.launch_menu = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.options_view.is_some() {
            self.options_view = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.tools.is_some() {
            self.tools = None;
            cx.notify();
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
            "backspace" => {
                match target {
                    SearchTarget::Ports => {
                        self.ports_search.pop();
                    }
                    SearchTarget::Mods => {
                        self.mods_search.pop();
                    }
                }
                cx.notify();
            }
            "space" => {
                match target {
                    SearchTarget::Ports => self.ports_search.push(' '),
                    SearchTarget::Mods => self.mods_search.push(' '),
                }
                cx.notify();
            }
            "v" if event.keystroke.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    match target {
                        SearchTarget::Ports => self.ports_search.push_str(text.trim()),
                        SearchTarget::Mods => self.mods_search.push_str(text.trim()),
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
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                {
                    match target {
                        SearchTarget::Ports => self.ports_search.push_str(text),
                        SearchTarget::Mods => self.mods_search.push_str(text),
                    }
                    cx.notify();
                }
            }
        }
    }

    /// Primary action: rounded gradient outline (2px) + panel fill, with a
    /// spring-like hover lift (scale 1.03, 160 ms out / 220 ms in) and press
    /// squash (0.98, 80 ms). GPUI 0.3 has no div transform, so the scale is
    /// emulated by growing padding while negative margins keep layout stable.
    #[allow(clippy::too_many_arguments)]
    #[allow(dead_code)]
    pub(super) fn primary_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        p: &Palette,
        font_size: f32,
        pad_x: f32,
        pad_y: f32,
        min_width: Option<f32>,
        click_port: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let action = match click_port {
            Some(port) => PrimaryAction::OpenPort(port),
            None => PrimaryAction::None,
        };
        self.primary_button_ext(
            id, label, icon, p, font_size, pad_x, pad_y, min_width, action, cx,
        )
    }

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
            .text_size(px(font_size))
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
        root = root.on_click(cx.listener(move |this, _, window, cx| {
            match &action {
                PrimaryAction::None => {}
                PrimaryAction::CloseTools => {
                    this.tools = None;
                }
                PrimaryAction::CloseOptions => {
                    this.options_view = None;
                }
                PrimaryAction::OpenPort(port) => {
                    this.shell.open_port(port);
                }
                PrimaryAction::PortPrimary(port) | PrimaryAction::Play(port) => {
                    this.port_primary(port, cx);
                }
                PrimaryAction::CaptureSave(port) => {
                    if this.save_manager.is_none() {
                        this.open_save_manager(port);
                    }
                    this.capture_save_dialog(window, cx);
                }
                PrimaryAction::ImportSaveZip(port) => {
                    if this.save_manager.is_none() {
                        this.open_save_manager(port);
                    }
                    this.import_save_zip_dialog(window, cx);
                }
                PrimaryAction::ImportSaveFolder(port) => {
                    if this.save_manager.is_none() {
                        this.open_save_manager(port);
                    }
                    this.import_save_folder_dialog(window, cx);
                }
            }
            cx.notify();
        }));
        root.into_any_element()
    }

    fn system_dark(window: &Window) -> bool {
        matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        )
    }

    pub(super) fn palette_for(&self, window: &Window) -> &'static Palette {
        palette(&self.shell.theme_pref, Self::system_dark(window))
    }

    pub(super) fn open_save_manager(&mut self, port_id: &str) {
        let view = SaveManagerView::load(
            &self.snapshot.local_root,
            &self.snapshot.settings,
            port_id,
            &self.snapshot.catalog,
            self.snapshot.assets.as_ref(),
        );
        self.save_manager_seq.set(self.save_manager_seq.get() + 1);
        self.save_manager = Some(view);
    }

    fn header(&self, p: &Palette, festive: bool, cx: &mut Context<Self>, _maximized: bool) -> Div {
        let left = div()
            .id("titlebar-drag-left")
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .pl(px(18.0))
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
                    .ml(px(10.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .child("VICE"),
                    )
                    .child(
                        div()
                            .ml(px(5.0))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.tab))
                            .child("LAUNCHER"),
                    ),
            );
        #[cfg(target_os = "windows")]
        let left = left.window_control_area(gpui::WindowControlArea::Drag);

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
                .rounded(px(8.0))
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
                    .mt(px(5.0))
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
                    .mt(px(5.0))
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
                .min_w(px(94.0))
                .h(px(52.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .active(|style| style.opacity(0.8))
                .text_size(px(11.5))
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
                    this.shell.select_tab(tab);
                    this.tools = None;
                    this.options_view = None;
                    if tab == Tab::Play {
                        this.refresh_play_live(cx);
                    }
                    if tab == Tab::Statistics {
                        this.reload_sessions();
                    }
                    if tab == Tab::Mods {
                        this.reload_mods();
                    }
                    cx.notify();
                }));
            tabs = tabs.child(item);
        }

        let status = if self.snapshot.settings_error.is_some() {
            "settings issue".to_owned()
        } else if self.snapshot.catalog_error.is_some() {
            "catalogue issue".to_owned()
        } else {
            "checked just now".to_owned()
        };
        let status_text = div()
            .w(px(150.0))
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .text_align(gpui::TextAlign::Right)
            .child(status);
        let stop_button: Option<AnyElement> = self.running_port_id().map(|port_id| {
            widgets::danger_button("header-stop", "Stop", p)
                .mr(px(10.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stop_port(&port_id, cx);
                }))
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
                        .pr(px(10.0))
                        .window_control_area(gpui::WindowControlArea::Drag)
                        .child(status_text),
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
                .flex()
                .justify_end()
                .items_center()
                .pr(px(18.0));
            if let Some(button) = stop_button {
                right = right.child(button);
            }
            right.child(status_text)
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
            } else if active.iter().any(|activity| activity.percent.is_none()) {
                indeterminate = true;
                percent_text = "Working.".to_owned();
            } else {
                let avg = active
                    .iter()
                    .map(|activity| activity.percent.unwrap_or(0.0))
                    .sum::<f64>()
                    / active.len() as f64;
                overall = Some(avg.clamp(0.0, 100.0));
                percent_text = format!("{avg:.0}%");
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
                    })),
                )
                .child(
                    widgets::ghost_button_sized("queue-skip", "Skip", p, 11.0, 7.0, 2.0).on_click(
                        cx.listener({
                            let skip = queue.skip.clone();
                            move |this, _, _, cx| {
                                skip.store(true, std::sync::atomic::Ordering::SeqCst);
                                this.set_status("Skipping the next port in the queue.", true, cx);
                            }
                        }),
                    ),
                )
                .child(
                    widgets::ghost_button_sized("queue-stop", "Stop", p, 11.0, 7.0, 2.0).on_click(
                        cx.listener({
                            let stop = queue.stop.clone();
                            move |this, _, _, cx| {
                                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                                this.set_status(
                                    "Stopping the queue after the current port.",
                                    true,
                                    cx,
                                );
                            }
                        }),
                    ),
                );
        }
        header_right = header_right
            .when(!percent_text.is_empty(), |this| {
                this.child(
                    div()
                        .mr(px(10.0))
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
                })),
            );

        let header = div()
            .mb(px(5.0))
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
            .px(px(18.0))
            .pt(px(8.0))
            .pb(px(10.0))
            .child(header);
        if !active.is_empty() {
            let bar_theme = extra(p.id).progress;
            let mut track = div()
                .relative()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .overflow_hidden()
                .bg(rgb(p.panel2))
                .mb(px(6.0))
                .flex();
            if indeterminate {
                track = track.child(widgets::indeterminate_progress_bar(
                    SharedString::from("activity-sweep"),
                    bar_theme,
                    p,
                ));
            } else {
                let percent = overall.unwrap_or(0.0).clamp(0.0, 100.0) as f32;
                let fill = div()
                    .h_full()
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .flex_grow(percent.max(0.0001))
                    .child(div().size_full().child(widgets::gradient_strip_corners(
                        bar_theme,
                        90.0,
                        false,
                        (2.0, 2.0, 2.0, 2.0),
                        p,
                    )));
                track = track.child(fill);
                let remainder = (100.0 - percent).max(0.0001);
                track = track.child(div().h_full().flex_grow(remainder));
            }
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
                        .pt(px(5.0))
                        .pb(px(3.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .mb(px(2.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .truncate()
                                        .text_size(px(12.0))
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

    fn status_bar(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (left, is_error) = if let Some(message) = &self.status_message {
            (message.text.clone(), !message.ok)
        } else if let Some(error) = &self.snapshot.catalog_error {
            (format!("Catalogue: {error}"), true)
        } else if let Some(error) = &self.snapshot.settings_error {
            (format!("Settings: {error}"), true)
        } else {
            (
                format!(
                    "{} ports · checked {}",
                    self.ports.rows.len(),
                    self.snapshot
                        .settings
                        .string("lastCheckUtc")
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(vl_services::ports::ago_text)
                        .filter(|text| !text.is_empty())
                        .unwrap_or_else(|| "just now".to_owned()),
                ),
                false,
            )
        };
        let color = if is_error { p.danger } else { p.muted };
        div()
            .h(px(32.0))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(18.0))
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.window))
            .text_size(px(11.5))
            .text_color(rgb(color))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(left))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("status-suggest")
                            .role(Role::Button)
                            .aria_label("Suggest")
                            .cursor_pointer()
                            .rounded(px(6.0))
                            .px(px(7.0))
                            .py(px(2.0))
                            .text_color(rgb(p.muted))
                            .hover(|style| style.bg(rgb(p.panel2)).text_color(rgb(p.accent)))
                            .child("Suggest")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let url = format!("{}/issues/new", super::actions::REPO_URL);
                                if let Err(error) = vl_platform::open_url(&url) {
                                    this.show_info("Could not open the link", error);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .id("status-star")
                            .role(Role::Button)
                            .aria_label("Star on GitHub")
                            .cursor_pointer()
                            .rounded(px(6.0))
                            .px(px(7.0))
                            .py(px(2.0))
                            .text_color(rgb(p.accent))
                            .hover(|style| style.bg(rgb(p.panel2)))
                            .child("★ Star on GitHub")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(error) = vl_platform::open_url(super::actions::REPO_URL)
                                {
                                    this.show_info("Could not open the link", error);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .ml(px(12.0))
                            .font_family(super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(p.muted))
                            .child(catalog_tracker_text(
                                &self.snapshot.settings,
                                self.ports.rows.len(),
                            )),
                    ),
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
        Some(ago) => format!("{rows} ports · {ago}"),
        None => format!("{rows} ports"),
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
        .pr(px(6.0))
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
        let p = self.palette_for(window);
        self.last_system_dark.set(Self::system_dark(window));
        let sm_open = self.save_manager.is_some();
        let tab_changed = self.last_tab.get() != Some(self.shell.active_tab);
        if sm_open != self.was_save_manager.get() || tab_changed {
            self.primary_hover = None;
            self.primary_pressed = None;
            self.primary_motion.borrow_mut().clear();
            self.last_tab.set(Some(self.shell.active_tab));
            self.was_save_manager.set(sm_open);
        }
        if self.save_manager.is_some() {
            window.set_window_title("Save manager");
            let body = super::save_manager::render(self, p, cx);
            let body = div().size_full().child(body).with_animation(
                SharedString::from(format!("save-manager-fade-{}", self.save_manager_seq.get())),
                Animation::new(Duration::from_millis(160))
                    .with_easing(ease_out_cubic)
                    .with_max_fps(60.0),
                |el, t| el.opacity(t),
            );
            let mut root = div().relative().size_full().child(body);
            if self.failure_view.is_some() {
                root = root.child(super::failure::render(self, p, cx));
            } else if self.review_view.is_some() {
                root = root.child(super::review::render(self, p, cx));
            } else if self.dialog.is_some() {
                if self.dialog_needs_focus {
                    self.dialog_needs_focus = false;
                    window.focus(&self.input_focus, cx);
                }
                root = root.child(super::dialogs::render(self, p, cx));
            }
            #[cfg(target_os = "windows")]
            {
                root = root.child(window_overlay(p, window.is_maximized()));
            }
            let root = root.track_focus(&self.input_focus).on_key_down(cx.listener(
                |this, event: &KeyDownEvent, window, cx| {
                    this.handle_key(event, window, cx);
                },
            ));
            return root
                .font_family(super::fonts::ui())
                .line_height(gpui::relative(1.333))
                .text_size(px(13.0))
                .bg(rgb(p.window))
                .text_color(rgb(p.text));
        }
        window.set_window_title("ViceLauncher");
        if self.shell.active_tab != Tab::Ports {
            *self.ports_anim_key.borrow_mut() = None;
        }
        let detail_key = format!(
            "{}:{}",
            self.mods_detail.as_deref().unwrap_or(""),
            self.sessions_detail.as_deref().unwrap_or("")
        );
        let page_key = format!("{}-{detail_key}", self.shell.active_tab.id());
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
            self.start_pump(cx);
            if self.snapshot.settings.boolean("checkOnStart", true) {
                self.refresh_ports_live(false, cx);
            }
            self.refresh_play_live(cx);
        }
        if self.dialog_needs_focus {
            self.dialog_needs_focus = false;
            window.focus(&self.input_focus, cx);
        } else if self.search_target.is_some() && !self.input_focus.is_focused(window) {
            window.focus(&self.input_focus, cx);
        }
        let body: AnyElement = if self.options_view.is_some() {
            super::options::render(self, p, cx)
        } else if self.tools.is_some() {
            super::tools::render(self, p, cx)
        } else {
            match self.shell.active_tab {
                Tab::Play => pages::play::render(self, p, cx),
                Tab::Ports => pages::ports::render(self, p, cx),
                Tab::Mods => pages::mods::render(self, p, cx),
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
        let reduce_motion = self.snapshot.settings.reduce_motion();
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(super::fonts::ui())
            .line_height(gpui::relative(1.333))
            .text_size(px(13.0))
            .bg(rgb(p.window))
            .text_color(rgb(p.text))
            .child(self.header(p, festive, cx, window.is_maximized()))
            .child(div().flex_1().min_h(px(0.0)).child(page))
            .child(self.activity_panel(p, cx))
            .child(self.status_bar(p, cx));
        if self.failure_view.is_some() {
            root = root.child(super::failure::render(self, p, cx));
        } else if self.review_view.is_some() {
            root = root.child(super::review::render(self, p, cx));
        } else if self.dialog.is_some() {
            root = root.child(super::dialogs::render(self, p, cx));
        }
        if festive {
            root = root.child(super::festive::overlay(p, reduce_motion));
        }
        root.track_focus(&self.input_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
            }))
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.handle_dropped_files(paths, window, cx);
                }),
            )
    }
}

pub fn run() {
    let local_root = vl_platform::app_local_root();
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| local_root.clone());
    let snapshot = load_startup(&local_root, &exe_dir);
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
            cx.set_reduce_motion(reduce_motion);
            let bounds = Bounds::centered(None, size(px(1240.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(980.0), px(520.0))),
                    app_id: Some(super::window_icon::APP_ID.to_owned()),
                    #[cfg(target_os = "linux")]
                    icon: window_icon,
                    titlebar: Some(TitlebarOptions {
                        title: Some("ViceLauncher".into()),
                        appears_transparent: cfg!(target_os = "windows"),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |_, cx| cx.new(|cx| LauncherApp::new(snapshot, cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
