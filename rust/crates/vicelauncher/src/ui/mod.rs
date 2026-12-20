use gpui::{
    App, AppContext, Bounds, Context, IntoElement, QuitMode, Render, Styled, TaskExt,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, px, size,
};

pub mod assets;
pub mod palette;
pub mod state;
pub mod widgets;

struct LauncherShell;

impl Render for LauncherShell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(gpui::rgb(0x111316))
    }
}

/// Opens the single ViceLauncher window.
pub fn run() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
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
                |_, cx| cx.new(|_| LauncherShell),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
