use super::super::pad::PadFocusExt;
use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, div, px, rgb};

use super::super::app::LauncherApp;
use super::super::palette::Palette;
use super::super::widgets::{self, Tone};
use vl_services::multiplayer::{self, Server};

const AMERICASM: &str = "AmericasM";

/// The server list of the Online page.
#[derive(Debug, Default)]
pub struct OnlineView {
    servers: Vec<Server>,
    installed: bool,
    loading: bool,
    /// The list was asked for since the start.
    asked: bool,
    failed: bool,
}

impl LauncherApp {
    /// Loads the list the first time the page shows, also when the launcher starts on it.
    pub(in crate::ui) fn ensure_online(&mut self, cx: &mut Context<Self>) {
        if !self.online.asked {
            self.refresh_online(cx);
        }
    }

    pub(in crate::ui) fn refresh_online(&mut self, cx: &mut Context<Self>) {
        if self.online.loading {
            return;
        }
        self.online.loading = true;
        self.online.asked = true;
        let settings = self.snapshot.settings.clone();
        cx.spawn(async move |this, cx| {
            let (servers, installed) = cx
                .background_executor()
                .spawn(async move { (multiplayer::servers(&settings), multiplayer::installed()) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.online.loading = false;
                app.online.installed = installed;
                app.online.failed = servers.is_err();
                match servers {
                    Ok(servers) => app.online.servers = servers,
                    Err(error) => eprintln!("server list: {error}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn join_server(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.running_port_id().is_some() {
            self.show_info(
                "The game is running",
                "Close the game before you join a server.",
            );
        } else if let Err(error) = multiplayer::join(id) {
            self.show_info("Could not open AmericasM", error);
        } else {
            self.toast("Opening AmericasM\u{2026}", None, cx);
        }
        cx.notify();
    }
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let view = &app.online;
    let list: AnyElement = if view.servers.is_empty() && view.loading {
        widgets::skeleton_rows("online-loading", 6, 40.0, p).into_any_element()
    } else if view.failed {
        widgets::empty_state(
            "icons/alert.svg",
            "Could not load the server list",
            "Check your connection, then refresh the list.",
            p,
        )
        .into_any_element()
    } else if view.servers.is_empty() {
        widgets::empty_state("icons/monitor.svg", "No servers online right now", "", p)
            .into_any_element()
    } else {
        let mut rows = div().w_full().flex().flex_col().gap(px(8.0));
        for server in &view.servers {
            rows = rows.child(row(server, view.installed, p, cx));
        }
        rows.into_any_element()
    };
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(widgets::glow(p, widgets::Glow::SessionsViolet))
        .child(widgets::glow(p, widgets::Glow::SessionsPink))
        .child(
            div()
                .id("online-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .max_w(px(960.0))
                        .mx_auto()
                        .p(px(24.0))
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(header(view, p, cx))
                        .when(view.asked && !view.loading && !view.installed, |this| {
                            this.child(get_it(p, cx))
                        })
                        .child(list),
                ),
        )
        .into_any_element()
}

fn header(view: &OnlineView, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let playing: u64 = view.servers.iter().map(|server| server.players).sum();
    div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Multiplayer"),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(13.0))
                        .text_color(rgb(p.muted))
                        .child(
                            "Servers run by players, on AmericasM: a separate program with its own settings.",
                        ),
                ),
        )
        .when(!view.servers.is_empty(), |this| {
            this.child(widgets::meta_text(
                format!("{} servers online \u{b7} {playing} playing", view.servers.len()),
                p,
            ))
        })
        .child(
            widgets::ghost_icon_button("online-refresh", "icons/refresh.svg", "Refresh list", p)
                .on_click(cx.listener(|this, _, _, cx| this.refresh_online(cx)))
                .pad_focus(),
        )
}

/// Shown while AmericasM is not on this PC.
fn get_it(p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let text = if cfg!(target_os = "windows") {
        "Install it from its website, then join a server from here."
    } else {
        "Joining from the launcher works on Windows only for now."
    };
    widgets::panel_card(p, 16.0)
        .w_full()
        .p(px(16.0))
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("AmericasM is not installed"),
                )
                .child(widgets::meta_text(text, p)),
        )
        .child(super::accent_button(
            "online-get",
            "Open its website",
            p,
            cx,
            |this, _| {
                if let Err(error) = vl_platform::open_url(multiplayer::DOWNLOAD_PAGE) {
                    this.show_info("Could not open the website", error);
                }
            },
        ))
}

fn row(server: &Server, installed: bool, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let about = if server.version.is_empty() {
        AMERICASM.to_owned()
    } else {
        format!("{AMERICASM} {}", server.version)
    };
    let id = server.id.clone();
    let join: Stateful<Div> = widgets::secondary_button_sized(
        gpui::SharedString::from(format!("online-join-{}", server.id)),
        "Join",
        p,
        13.0,
        16.0,
        8.0,
    );
    widgets::panel_card(p, 10.0)
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(server.name.clone()),
                )
                .child(widgets::meta_text(about, p)),
        )
        .when(server.whitelist, |this| {
            this.child(widgets::status_chip("Whitelist", Tone::Neutral, p))
        })
        .child(
            div()
                .flex_none()
                .text_size(px(13.0))
                .text_color(rgb(if server.players > 0 { p.text } else { p.muted }))
                .child(format!("{}/{}", server.players, server.max_players)),
        )
        .child(if installed {
            join.on_click(cx.listener(move |this, _, _, cx| this.join_server(&id, cx)))
                .pad_focus()
        } else {
            widgets::disabled(join)
        })
}
