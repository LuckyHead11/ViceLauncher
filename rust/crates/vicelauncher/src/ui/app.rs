use std::env;
use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Div, FontWeight, IntoElement, QuitMode, Render,
    Role, SharedString, TaskExt, TitlebarOptions, Window, WindowAppearance, WindowBounds,
    WindowOptions, div, img, px, rgb, size,
};

use super::palette::{Palette, palette};
use super::palette_extra::extra;
use super::state::{ShellState, Tab};
use super::{assets::AppAssets, pages, widgets};
use vl_services::startup::{StartupSnapshot, load_startup};

pub struct LauncherApp {
    pub(super) snapshot: StartupSnapshot,
    pub(super) shell: ShellState,
    pub(super) ports: vl_services::ports::PortsSnapshot,
    pub(super) mods: vl_services::mods::ModsSnapshot,
    pub(super) sessions: vl_services::sessions::SessionsSnapshot,
    pub(super) mods_detail: Option<String>,
    pub(super) sessions_detail: Option<String>,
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
        Self {
            snapshot,
            shell,
            ports,
            mods,
            sessions,
            mods_detail: None,
            sessions_detail: None,
        }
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

    fn header(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let left = div()
            .flex_1()
            .flex()
            .items_center()
            .pl(px(18.0))
            .child(img("logo.png").size(px(24.0)))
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

        let mut tabs = div().flex().items_center().h_full();
        for tab in Tab::ALL {
            let active = self.shell.active_tab == tab;
            let line = if active {
                div()
                    .relative()
                    .w(px(52.0))
                    .h(px(4.0))
                    .mt(px(5.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .child(widgets::gradient_strip(
                        extra(p.id).tab_line,
                        90.0,
                        false,
                        p,
                    ))
            } else {
                div()
                    .w(px(52.0))
                    .h(px(4.0))
                    .mt(px(5.0))
                    .rounded(px(2.0))
                    .bg(rgb(p.muted))
                    .opacity(0.55)
            };
            let color = if active { p.text } else { p.tab };
            let item = div()
                .id(SharedString::from(format!("tab-{}", tab.id())))
                .role(Role::Tab)
                .aria_label(tab.label())
                .cursor_pointer()
                .min_w(px(94.0))
                .h(px(52.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .hover(|style| style.bg(rgb(p.panel2)))
                .active(|style| style.opacity(0.8))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(tab.label())
                .child(line)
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
        let right = div()
            .flex_1()
            .flex()
            .justify_end()
            .items_center()
            .pr(px(18.0))
            .child(
                div()
                    .w(px(170.0))
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .text_align(gpui::TextAlign::Right)
                    .child(status),
            );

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

impl Render for LauncherApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette_for(window);
        let system_dark = Self::system_dark(window);
        let body: AnyElement = match self.shell.active_tab {
            Tab::Play => pages::play::render(self, p, cx),
            Tab::Ports => pages::ports::render(self, p, cx),
            Tab::Mods => pages::mods::render(self, p, cx),
            Tab::Statistics => pages::sessions::render(self, p, cx),
            Tab::Settings => pages::settings::render(self, p, cx, system_dark),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family("Segoe UI")
            .text_size(px(13.0))
            .bg(rgb(p.window))
            .text_color(rgb(p.text))
            .child(self.header(p, cx))
            .child(div().flex_1().min_h(px(0.0)).child(body))
            .child(self.status_bar(p))
    }
}

pub fn run() {
    let local_root = vl_platform::app_local_root();
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| local_root.clone());
    let snapshot = load_startup(&local_root, &exe_dir);
    let assets_base = snapshot
        .assets
        .as_ref()
        .map(|layout| layout.root().to_path_buf())
        .unwrap_or(exe_dir);

    gpui_platform::application()
        .with_assets(AppAssets::new(assets_base))
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1240.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(980.0), px(520.0))),
                    app_id: Some("io.github.luckyhead11.ViceLauncher".to_owned()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("ViceLauncher".into()),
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
