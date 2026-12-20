use std::env;
use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext, Bounds, Context, Div, FontWeight,
    IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, QuitMode, Render, Role, ScrollHandle,
    SharedString, TaskExt, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions,
    div, img, px, rgb, size, svg,
};

use super::palette::{Palette, palette};
use super::palette_extra::extra;
use super::save_manager::SaveManagerView;
use super::state::{ShellState, Tab};
use super::{assets::AppAssets, pages, widgets};
use std::time::Duration;
use vl_services::startup::{StartupSnapshot, load_startup};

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
}

#[derive(Clone, Copy)]
pub(super) struct PrimaryAnim {
    target: f32,
    from: f32,
    seq: u64,
}

impl LauncherApp {
    pub fn new(snapshot: StartupSnapshot) -> Self {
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
        }
    }

    /// Primary action: rounded gradient outline (2px) + panel fill, with a
    /// spring-like hover lift (scale 1.03, 160 ms out / 220 ms in) and press
    /// squash (0.98, 80 ms). GPUI 0.3 has no div transform, so the scale is
    /// emulated by growing padding while negative margins keep layout stable.
    #[allow(clippy::too_many_arguments)]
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
        let extra_x = (min_width.unwrap_or(150.0) * 0.015).clamp(1.6, 3.0);
        let extra_y = 0.6_f32;
        let base_x = (pad_x - 2.0).max(0.0);
        let base_y = (pad_y - 2.0).max(0.0);

        let mut inner = div()
            .group_hover(id, |style| style.bg(rgb(p.panel2)))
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
            inner = inner.child(
                svg()
                    .path(path)
                    .size(px(font_size + 3.0))
                    .text_color(rgb(p.text))
                    .mr(px(8.0)),
            );
        }
        let inner = inner.child(label.clone());
        let ease: fn(f32) -> f32 = if ease_out {
            ease_out_cubic
        } else {
            ease_in_cubic
        };
        let inner: AnyElement = if animate {
            inner
                .with_animation(
                    SharedString::from(format!("primary-inner-{id}-{seq}")),
                    Animation::new(Duration::from_millis(duration_ms))
                        .with_easing(ease)
                        .with_max_fps(60.0),
                    move |el, u| {
                        let v = from + (target - from) * u;
                        el.px(px((base_x + extra_x * v).max(0.0)))
                            .py(px((base_y + extra_y * v).max(0.0)))
                    },
                )
                .into_any_element()
        } else {
            inner.into_any_element()
        };

        let outline = extra(p.id).outline;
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
        if let Some(width) = min_width {
            visual = visual.min_w(px(width));
        }
        let visual: AnyElement = if animate {
            visual
                .with_animation(
                    SharedString::from(format!("primary-outer-{id}-{seq}")),
                    Animation::new(Duration::from_millis(duration_ms))
                        .with_easing(ease)
                        .with_max_fps(60.0),
                    move |el, u| {
                        let v = from + (target - from) * u;
                        el.ml(px(-extra_x * v))
                            .mr(px(-extra_x * v))
                            .mt(px(-extra_y * v))
                            .mb(px(-extra_y * v))
                    },
                )
                .into_any_element()
        } else {
            visual.into_any_element()
        };

        // The listener shell keeps one stable element id across hover and press;
        // only the inner visual layers animate, so clicks are never lost mid-press.
        let mut root = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .cursor_pointer()
            .group(id)
            .flex()
            .child(visual)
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
        if let Some(port) = click_port {
            root = root.on_click(cx.listener(move |this, _, _, cx| {
                this.shell.open_port(&port);
                cx.notify();
            }));
        }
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
        #[cfg(target_os = "windows")]
        let right = div()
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
            )
            .child(window_controls(p, _maximized));
        #[cfg(not(target_os = "windows"))]
        let right = div()
            .flex_1()
            .flex()
            .justify_end()
            .items_center()
            .pr(px(18.0))
            .child(status_text);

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

    fn status_bar(&self, p: &Palette) -> Div {
        let (left, is_error) = if let Some(error) = &self.snapshot.catalog_error {
            (format!("Catalogue: {error}"), true)
        } else if let Some(error) = &self.snapshot.settings_error {
            (format!("Settings: {error}"), true)
        } else {
            (
                format!(
                    "{} ports in the catalogue · checked just now",
                    self.snapshot.catalog.runners.len()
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
            .px(px(14.0))
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .text_size(px(11.0))
            .text_color(rgb(color))
            .child(left)
            .child("Suggest   ★ Star on GitHub   checked just now")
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
            #[cfg(target_os = "windows")]
            {
                root = root.child(window_overlay(p, window.is_maximized()));
            }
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
        let body: AnyElement = match self.shell.active_tab {
            Tab::Play => pages::play::render(self, p, cx),
            Tab::Ports => pages::ports::render(self, p, cx),
            Tab::Mods => pages::mods::render(self, p, cx),
            Tab::Statistics => pages::sessions::render(self, p, cx),
            Tab::Settings => pages::settings::render(self, p, cx, system_dark),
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
            .child(self.status_bar(p));
        if festive {
            root = root.child(super::festive::overlay(p, reduce_motion));
        }
        root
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
    let assets_base = snapshot
        .assets
        .as_ref()
        .map(|layout| layout.root().to_path_buf())
        .unwrap_or(exe_dir);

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
                    app_id: Some("io.github.luckyhead11.ViceLauncher".to_owned()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("ViceLauncher".into()),
                        appears_transparent: cfg!(target_os = "windows"),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |_, cx| cx.new(|_| LauncherApp::new(snapshot)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
