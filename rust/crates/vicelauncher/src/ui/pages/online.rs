//! The Online page: servers of the multiplayer mods in one list, and the way into each.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::pad::PadFocusExt;
use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, Div, FontWeight, Role, SharedString, Stateful, div, px,
    rgb, svg,
};
use serde_json::json;
use vl_core::settings::Settings;
use vl_services::online::{self, Access, Join, Listing, MODES, MODS, Mod, Server};
use vl_services::online_mods::{self, Next};
use vl_services::progress::RefreshKind;

use super::super::actions::SearchTarget;
use super::super::app::LauncherApp;
use super::super::dropdown;
use super::super::palette::Palette;
use super::super::widgets::{self, Tone};

/// How often the player counts are read again while the page is open.
const EVERY: Duration = Duration::from_secs(60);
/// Rows shown at first, and added by "Show more".
const ROWS: usize = 40;
/// The one install or join that can run at a time.
pub(in crate::ui) const TASK: &str = "online:join";
/// The port picked for each mod, by the mod's id.
const PORTS: &str = "onlinePorts";

/// The state of the Online page.
#[derive(Debug, Default)]
pub struct OnlineView {
    pub(in crate::ui) search: String,
    list: Listing,
    loading: bool,
    failed: bool,
    asked: Option<Instant>,
    /// Counts the timers, so that only the newest one reads the list again.
    timer: u64,
    /// The mod, kind of game and language to show, or all of them.
    only_mod: Option<&'static str>,
    mode: Option<&'static str>,
    lang: Option<String>,
    only_free: bool,
    /// The server whose details are open.
    open: Option<String>,
    more: usize,
    /// The name the player joins under.
    pub(in crate::ui) name: String,
    /// The installed ports, and which mod is ready in which of them.
    ports: Vec<(String, String)>,
    runs: HashSet<(&'static str, String)>,
    ready: HashSet<(&'static str, String)>,
    /// What the running task asks for when it is done.
    after: Arc<Mutex<Option<(String, Next)>>>,
}

impl OnlineView {
    pub(in crate::ui) fn never_asked(&self) -> bool {
        self.asked.is_none()
    }

    /// The port a mod is joined with: the chosen one if the mod runs in it, else the first that fits.
    fn port_for<'a>(&'a self, mod_id: &'static str, chosen: Option<&'a str>) -> Option<&'a str> {
        let fits = |id: &str| self.runs.contains(&(mod_id, id.to_owned()));
        chosen.filter(|id| fits(id)).or_else(|| {
            self.ports
                .iter()
                .map(|(id, _)| id.as_str())
                .find(|id| fits(id))
        })
    }

    /// The mod can be joined without installing anything first.
    fn is_ready(&self, mod_id: &'static str, port: Option<&str>) -> bool {
        port.is_some_and(|port| self.ready.contains(&(mod_id, port.to_owned())))
    }

    /// Closes the open server; false when none was open.
    pub(in crate::ui) fn close_details(&mut self) -> bool {
        self.open.take().is_some()
    }

    /// The servers that match, the player's favourites first.
    fn shown(&self, favorites: &[String]) -> Vec<&Server> {
        let query = self.search.trim().to_lowercase();
        let mut shown: Vec<&Server> = self
            .list
            .servers
            .iter()
            .filter(|server| self.only_mod.is_none_or(|id| server.on.id == id))
            .filter(|server| self.mode.is_none_or(|mode| server.mode == mode))
            .filter(|server| {
                self.lang
                    .as_ref()
                    .is_none_or(|lang| server.langs.contains(lang))
            })
            .filter(|server| !self.only_free || server.free())
            .filter(|server| {
                query.is_empty()
                    || server.name.to_lowercase().contains(&query)
                    || server.about.to_lowercase().contains(&query)
            })
            .collect();
        shown.sort_by_key(|server| !favorites.contains(&server.id));
        shown
    }
}

/// Puts new servers in the order of the list on screen, so that no row moves away under the mouse.
fn keep_order(new: &mut [Server], old: &[Server]) {
    let places: HashMap<&str, usize> = old
        .iter()
        .enumerate()
        .map(|(place, server)| (server.id.as_str(), place))
        .collect();
    new.sort_by_key(|server| {
        places
            .get(server.id.as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });
}

impl LauncherApp {
    /// Reads the list again. `quiet` is for the timer: it keeps the order of the rows.
    pub(in crate::ui) fn refresh_online(&mut self, quiet: bool, cx: &mut Context<Self>) {
        if self.online.loading {
            return;
        }
        self.online.loading = true;
        self.online.asked = Some(Instant::now());
        let settings = self.snapshot.settings.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { online::fetch(&settings) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let view = &mut app.online;
                view.loading = false;
                view.failed = result.is_err();
                match result {
                    Ok(mut list) => {
                        if quiet {
                            keep_order(&mut list.servers, &view.list.servers);
                        }
                        view.list = list;
                    }
                    Err(error) => eprintln!("server list: {error}"),
                }
                app.scan_online_ports();
                app.plan_online_refresh(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn plan_online_refresh(&mut self, cx: &mut Context<Self>) {
        self.online.timer += 1;
        let timer = self.online.timer;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let wait = this.update(cx, |app, cx| {
                    let here = app.shell.active_tab == super::super::state::Tab::Online;
                    if !here || app.online.timer != timer {
                        return false;
                    }
                    if app.running_port_id().is_some() {
                        // Nothing in the background while a game runs.
                        return true;
                    }
                    app.refresh_online(true, cx);
                    false
                });
                if !matches!(wait, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Which installed ports each mod runs in, and where it is already set up.
    fn scan_online_ports(&mut self) {
        let ports = super::mods::installed_ports(self);
        let (root, settings) = (&self.snapshot.local_root, &self.snapshot.settings);
        let view = &mut self.online;
        view.runs.clear();
        view.ready.clear();
        for item in &MODS {
            for (port, _) in &ports {
                if online_mods::runs_in(root, settings, item.id, port) {
                    view.runs.insert((item.id, port.clone()));
                    if online_mods::installed(root, settings, item.id, port) {
                        view.ready.insert((item.id, port.clone()));
                    }
                }
            }
        }
        view.ports = ports;
        if view.name.is_empty() {
            view.name = settings
                .string(online_mods::NAME)
                .map(str::to_owned)
                .unwrap_or_default();
        }
    }

    fn chosen_port(&self, mod_id: &'static str) -> Option<String> {
        self.online
            .port_for(mod_id, picked(&self.snapshot.settings, mod_id))
            .map(str::to_owned)
    }

    /// Installs what is missing and joins, beside the window.
    fn start_join(&mut self, server: &Server, port: String, cx: &mut Context<Self>) {
        // Saved, so that a player who typed no name keeps the same made-up one.
        let mut name = online_mods::clean_name(&self.online.name);
        if name.is_empty() {
            name = online_mods::player_name(&self.snapshot.settings);
        }
        self.online.name = name.clone();
        self.set_setting(online_mods::NAME, json!(name), cx);
        let local_root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let after = self.online.after.clone();
        let server = server.clone();
        let label = format!("Joining {}", server.name);
        self.start_task(TASK, label, None, RefreshKind::None, cx, move |reporter| {
            let next = online_mods::join(&local_root, &settings, &server, &port, reporter)?;
            let said = match next {
                Next::Done => format!("Opening {}\u{2026}", server.on.name),
                Next::Play => "Starting the game".to_owned(),
            };
            if let Ok(mut after) = after.lock() {
                *after = Some((port, next));
            }
            Ok(said)
        });
    }

    /// The join task ended: the port is started here when the mod does not start it itself.
    pub(in crate::ui) fn online_joined(&mut self, ok: bool, cx: &mut Context<Self>) {
        let after = self.online.after.lock().ok().and_then(|mut a| a.take());
        self.scan_online_ports();
        self.online.list.installed = online::installed_mods();
        if let Some((port, next)) = after
            && ok
            && next != Next::Done
        {
            self.launch_port(&port, false, cx);
        }
    }

    fn copy_online(&mut self, text: &str, said: &'static str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.toast(said, None, cx);
    }

    /// `agreed` is the button that says what gets installed; without it, nothing is downloaded.
    fn join_server(&mut self, server: &Server, agreed: bool, cx: &mut Context<Self>) {
        // The details say what to do next, or what to do when nothing opens.
        self.online.open = Some(server.id.clone());
        if online_mods::SUPPORTED && server.join != Join::CopyName {
            let mod_id = server.on.id;
            let port = self.chosen_port(mod_id);
            let ready = self.online.is_ready(mod_id, port.as_deref());
            if !ready && port.is_none() {
                self.toast(
                    format!("Install a port that runs {} first", server.on.name),
                    None,
                    cx,
                );
            } else if self.task_running(TASK) {
                self.toast("Wait for the other one to finish", None, cx);
            } else if ready || agreed {
                self.start_join(server, port.unwrap_or_default(), cx);
            }
            cx.notify();
            return;
        }
        let opened = match &server.join {
            Join::CopyName | Join::Sixm(..) => {
                self.copy_online(&server.name, "Server name copied", cx);
                return;
            }
            Join::Address(_) => {
                let address = server.address.as_deref().unwrap_or_default();
                self.copy_online(address, "Address copied", cx);
                return;
            }
            Join::App(..) if !self.online.list.installed.contains(&server.on.id) => {
                self.toast(
                    format!("{} is not installed on this PC", server.on.name),
                    None,
                    cx,
                );
                return;
            }
            // These start a game of their own.
            _ if self.running_port_id().is_some() => {
                self.show_info(
                    "The game is running",
                    "Close the game before you join a server.",
                );
                cx.notify();
                return;
            }
            Join::App(scheme, link) => vl_platform::open_app_link(scheme, link),
            Join::Page(link) => vl_platform::open_url(link),
        };
        match opened {
            Ok(()) => self.toast(format!("Opening {}\u{2026}", server.on.name), None, cx),
            Err(error) => self.show_info(format!("Could not open {}", server.on.name), error),
        }
        cx.notify();
    }

    fn star_server(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut stars = online::favorites(&self.snapshot.settings);
        if stars.iter().any(|star| star == id) {
            stars.retain(|star| star != id);
        } else {
            stars.push(id.to_owned());
        }
        self.set_setting(online::FAVORITES, json!(stars), cx);
    }

    fn open_online_link(&mut self, link: &str, cx: &mut Context<Self>) {
        if let Err(error) = vl_platform::open_url(link) {
            self.show_info("Could not open the website", error);
            cx.notify();
        }
    }
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let view = &app.online;
    let content = div()
        .w_full()
        .max_w(px(1120.0))
        .mx_auto()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(header(view, p, cx))
        .when(online_mods::SUPPORTED, |page| page.child(setup(app, p, cx)))
        .child(mods(view, p, cx))
        .when_some(chosen(view), |page, item| page.child(about_mod(item, p, cx)))
        .child(filters(app, p, cx))
        .child(list(app, p, cx))
        .child(widgets::meta_text(
            "The servers and their player counts come from PortWatch. Players run them, not ViceLauncher, and each multiplayer mod is a program of its own with its own settings.",
            p,
        ));
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.window))
        .child(widgets::glow(p, widgets::Glow::SessionsViolet))
        .child(widgets::glow(p, widgets::Glow::SessionsPink))
        .child(
            div()
                .id("online-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(content),
        )
        .into_any_element()
}

/// Each mod's own colour, on its tile and its servers.
fn tint(mod_id: &str) -> u32 {
    match mod_id {
        "fastermp" => 0x00F5_A524,
        "vimp" => 0x00E8_4C8B,
        "americasm" => 0x004F_8CF7,
        _ => 0x0033_C481,
    }
}

fn dot(mod_id: &str) -> Div {
    div()
        .flex_none()
        .size(px(8.0))
        .rounded(px(4.0))
        .bg(rgb(tint(mod_id)))
}

/// The player's name and the port to play in.
fn setup(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let view = &app.online;
    let active = app.search_target == Some(SearchTarget::OnlineName);
    let text = if active {
        widgets::single_line_with_caret(
            "online-name-text",
            &view.name,
            app.search_edit,
            true,
            13.0,
            16,
            p,
            cx.reduce_motion(),
        )
    } else if view.name.is_empty() {
        div().text_color(rgb(p.muted)).child("Your player name")
    } else {
        div().child(view.name.clone())
    };
    let name = div()
        .id("online-name")
        .role(Role::Button)
        .aria_label("Your player name")
        .cursor_text()
        .w(px(200.0))
        .h(px(36.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(if active { p.accent } else { p.line }))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(text)
        .on_click(cx.listener(|this, _, window, cx| {
            this.focus_search(SearchTarget::OnlineName, window, cx);
        }))
        .pad_focus_ring(10.0);
    let row = widgets::panel_card(p, 16.0)
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(widgets::meta_text("Your name", p))
        .child(name);
    row.when(view.ports.is_empty(), |row| {
        row.child(widgets::meta_text("Install a port to play online", p))
    })
}

fn picked<'a>(settings: &'a Settings, mod_id: &str) -> Option<&'a str> {
    settings.raw(PORTS)?.get(mod_id)?.as_str()
}

/// Which of the ports the mod runs in to play with.
fn port_choice(
    app: &LauncherApp,
    mod_id: &'static str,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Option<Div> {
    let view = &app.online;
    let port = view.port_for(mod_id, picked(&app.snapshot.settings, mod_id))?;
    let fits: Vec<&(String, String)> = view
        .ports
        .iter()
        .filter(|(id, _)| view.runs.contains(&(mod_id, id.clone())))
        .collect();
    let options = fits
        .iter()
        .map(|(id, name)| (name.clone(), id == port))
        .collect();
    let label = fits.iter().find(|(id, _)| id == port)?.1.clone();
    let ids: Vec<String> = fits.iter().map(|(id, _)| id.clone()).collect();
    let row = div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(widgets::meta_text("Play with", p))
        .child(dropdown::choice(
            app,
            "online-port",
            220.0,
            label,
            "Port to play with",
            options,
            p,
            cx,
            move |this, index, cx| {
                let Some(id) = ids.get(index) else {
                    return;
                };
                let mut ports = this
                    .snapshot
                    .settings
                    .raw(PORTS)
                    .and_then(|value| value.as_object().cloned())
                    .unwrap_or_default();
                ports.insert(mod_id.to_owned(), json!(id));
                this.set_setting(PORTS, json!(ports), cx);
            },
        ));
    Some(row)
}

fn chosen(view: &OnlineView) -> Option<&'static Mod> {
    let id = view.only_mod?;
    MODS.iter().find(|item| item.id == id)
}

fn header(view: &OnlineView, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let playing: u64 = view.list.servers.iter().map(|server| server.players).sum();
    let line = if view.list.servers.is_empty() {
        "Find a server and join it".to_owned()
    } else {
        format!(
            "{playing} playing on {} servers right now",
            view.list.servers.len()
        )
    };
    let refresh = widgets::ghost_icon_button("online-refresh", "icons/refresh.svg", "Refresh", p);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Play online"),
                )
                .child(widgets::meta_text(line, p)),
        )
        .child(if view.loading {
            widgets::disabled(refresh)
        } else {
            refresh
                .on_click(cx.listener(|this, _, _, cx| this.refresh_online(false, cx)))
                .pad_focus()
        })
}

/// One tile for each multiplayer mod. Pressing it shows only its servers.
fn mods(view: &OnlineView, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let mut row = div().w_full().flex().gap(px(12.0));
    for item in &MODS {
        let on = view.only_mod == Some(item.id);
        let servers = || view.list.servers.iter().filter(|s| s.on.id == item.id);
        let (count, playing) = (servers().count(), servers().map(|s| s.players).sum::<u64>());
        let line = if view.list.missing.contains(&item.id) && count == 0 {
            "List not available".to_owned()
        } else {
            vl_core::count_text(count, "server")
        };
        row = row.child(
            widgets::panel_card(p, 16.0)
                .id(SharedString::from(format!("online-mod-{}", item.id)))
                .role(Role::Button)
                .aria_label(item.name)
                .cursor_pointer()
                .flex_1()
                .min_w(px(0.0))
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .when(on, |tile| {
                    tile.border_color(rgb(p.accent))
                        .bg(widgets::with_alpha(p.accent, 0x1C))
                })
                .when(!on, |tile| tile.hover(|style| style.bg(rgb(p.panel2))))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(dot(item.id))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(item.name),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if playing > 0 { p.text } else { p.muted }))
                                .child(playing.to_string()),
                        )
                        .child(widgets::meta_text("playing", p)),
                )
                .child(widgets::meta_text(line, p))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let view = &mut this.online;
                    view.only_mod = (view.only_mod != Some(item.id)).then_some(item.id);
                    view.more = 0;
                    cx.notify();
                }))
                .pad_focus_ring(16.0),
        );
    }
    row
}

fn site_button(
    id: String,
    item: &'static Mod,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    widgets::secondary_icon_button_sized(
        id,
        "icons/arrow-up-right.svg",
        format!("Get {}", item.name),
        p,
        13.0,
        12.0,
        8.0,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        cx.stop_propagation();
        this.open_online_link(item.site, cx);
    }))
    .pad_focus()
}

/// How the chosen mod is joined, and where to get it.
fn about_mod(item: &'static Mod, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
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
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(item.how),
        )
        .child(site_button("online-get".to_owned(), item, p, cx))
}

fn filters(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let view = &app.online;
    let active = app.search_target == Some(SearchTarget::Online);
    let text = if active {
        widgets::single_line_with_caret(
            "online-search-text",
            &view.search,
            app.search_edit,
            true,
            13.0,
            40,
            p,
            cx.reduce_motion(),
        )
    } else if view.search.is_empty() {
        div().text_color(rgb(p.muted)).child("Search servers")
    } else {
        div().child(view.search.clone())
    };
    let search = div()
        .id("online-search")
        .role(Role::Button)
        .aria_label("Search servers")
        .cursor_text()
        .flex_1()
        .min_w(px(160.0))
        .h(px(36.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(if active { p.accent } else { p.line }))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(
            svg()
                .flex_none()
                .path("icons/search.svg")
                .size(px(16.0))
                .text_color(rgb(p.muted)),
        )
        .child(text)
        .on_click(cx.listener(|this, _, window, cx| {
            this.focus_search(SearchTarget::Online, window, cx);
        }))
        .pad_focus_ring(10.0);

    let mut modes = vec![("All types".to_owned(), view.mode.is_none())];
    modes.extend(
        MODES
            .iter()
            .map(|(id, name)| ((*name).to_owned(), view.mode == Some(*id))),
    );
    let mut langs: Vec<String> = view
        .list
        .servers
        .iter()
        .flat_map(|server| server.langs.iter().cloned())
        .collect();
    langs.sort();
    langs.dedup();
    let mut languages = vec![("All languages".to_owned(), view.lang.is_none())];
    languages.extend(
        langs
            .iter()
            .map(|lang| (lang.clone(), view.lang.as_ref() == Some(lang))),
    );
    let picked = |options: &[(String, bool)]| {
        options
            .iter()
            .find(|(_, on)| *on)
            .map(|(name, _)| name.clone())
            // A language that no server on the list has any more.
            .unwrap_or_else(|| view.lang.clone().unwrap_or_default())
    };
    let (mode_label, lang_label) = (picked(&modes), picked(&languages));
    let only_free = div()
        .id("online-free")
        .role(Role::Button)
        .aria_label("Only servers anyone can join")
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .text_color(rgb(p.text))
        .child(widgets::switch("online-free-switch", view.only_free, p))
        .child("Free to join")
        .tooltip(super::ports::tip(
            "Hides servers that are full or need a password or a whitelist",
            p,
        ))
        .on_click(cx.listener(|this, _, _, cx| {
            this.online.only_free = !this.online.only_free;
            this.online.more = 0;
            cx.notify();
        }))
        .pad_focus_ring(10.0);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(search)
        .child(only_free)
        .child(dropdown::choice(
            app,
            "online-mode",
            150.0,
            mode_label,
            "Type of server",
            modes,
            p,
            cx,
            |this, index, _| {
                this.online.mode = index
                    .checked_sub(1)
                    .and_then(|at| MODES.get(at))
                    .map(|m| m.0);
                this.online.more = 0;
            },
        ))
        .child(dropdown::choice(
            app,
            "online-lang",
            150.0,
            lang_label,
            "Language of the server",
            languages,
            p,
            cx,
            move |this, index, _| {
                this.online.lang = index.checked_sub(1).and_then(|at| langs.get(at)).cloned();
                this.online.more = 0;
            },
        ))
}

fn list(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let view = &app.online;
    if view.list.servers.is_empty() {
        return if view.loading || view.never_asked() {
            widgets::skeleton_rows("online-loading", 6, 40.0, p).into_any_element()
        } else if view.failed {
            widgets::empty_state(
                "icons/alert.svg",
                "Could not load the server list",
                "Check your connection, then refresh the list.",
                p,
            )
            .into_any_element()
        } else {
            widgets::empty_state("icons/monitor.svg", "No servers online right now", "", p)
                .into_any_element()
        };
    }
    let favorites = online::favorites(&app.snapshot.settings);
    let shown = view.shown(&favorites);
    if shown.is_empty() {
        return widgets::empty_state("icons/search.svg", "No server matches this search.", "", p)
            .child(
                div().mt(px(16.0)).child(
                    widgets::secondary_button("online-clear", "Show all servers", p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let view = &mut this.online;
                            view.search.clear();
                            view.only_mod = None;
                            view.mode = None;
                            view.lang = None;
                            view.only_free = false;
                            cx.notify();
                        }))
                        .pad_focus(),
                ),
            )
            .into_any_element();
    }
    let limit = ROWS + view.more;
    let left = shown.len().saturating_sub(limit);
    let mut rows = div().w_full().flex().flex_col().gap(px(8.0));
    if view.failed {
        rows = rows.child(widgets::empty_note(
            "icons/alert.svg",
            "The list could not be read again. These are the servers from before.",
            p,
        ));
    }
    for server in shown.into_iter().take(limit) {
        let star = favorites.contains(&server.id);
        rows = rows.child(row(app, server, star, p, cx));
    }
    rows.when(left > 0, |rows| {
        rows.child(
            div().flex().justify_center().child(
                widgets::secondary_button("online-more", format!("Show more ({left})"), p)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.online.more += ROWS;
                        cx.notify();
                    }))
                    .pad_focus(),
            ),
        )
    })
    .into_any_element()
}

fn row(
    app: &LauncherApp,
    server: &Server,
    star: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let view = &app.online;
    let open = view.open.as_ref() == Some(&server.id);
    let part = |name: &str| SharedString::from(format!("online-{name}-{}", server.id));
    let mode = MODES
        .iter()
        .find(|(id, _)| *id == server.mode)
        .map(|(_, name)| (*name).to_owned());
    // Each piece is a text of its own, so that the words among them can be translated.
    let mut facts = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(dot(server.on.id))
        .child(widgets::meta_text(server.on.name, p));
    for text in mode
        .into_iter()
        .chain((!server.langs.is_empty()).then(|| server.langs.join(" ")))
    {
        facts = facts
            .child(widgets::meta_text("\u{b7}", p))
            .child(widgets::meta_text(text, p));
    }
    let port = view.port_for(server.on.id, picked(&app.snapshot.settings, server.on.id));
    let ready = view.is_ready(server.on.id, port);
    let label = if !online_mods::SUPPORTED || ready || server.join == Join::CopyName {
        "Join"
    } else {
        "Set up"
    };
    let (toggle, stars, joins) = (server.id.clone(), server.id.clone(), server.clone());
    let full = server.max > 0 && server.players >= server.max;
    let share = if server.max > 0 {
        (server.players as f32 / server.max as f32).min(1.0)
    } else {
        0.0
    };
    let players = div()
        .flex_none()
        .w(px(84.0))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if server.players > 0 { p.text } else { p.muted }))
                .child(format!("{}/{}", server.players, server.max)),
        )
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(rgb(p.line))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(share))
                        .rounded(px(2.0))
                        .bg(rgb(if full { p.warn } else { widgets::chart_ink(p) })),
                ),
        );
    let star_label = if star {
        "Remove from favorites"
    } else {
        "Keep this server at the top"
    };
    let star_button = div()
        .id(part("star"))
        .role(Role::Button)
        .aria_label(star_label)
        .cursor_pointer()
        .flex_none()
        .size(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .hover(|style| style.bg(rgb(p.line)))
        .child(
            svg()
                .path("icons/star.svg")
                .size(px(16.0))
                .text_color(rgb(if star { p.accent } else { p.muted })),
        )
        .tooltip(super::ports::tip(star_label, p))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.star_server(&stars, cx);
        }))
        .pad_focus_ring(6.0);
    let line = div()
        .id(part("row"))
        .role(Role::Button)
        .aria_label(server.name.clone())
        .cursor_pointer()
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .gap(px(16.0))
        .rounded(px(10.0))
        .hover(|style| style.bg(rgb(p.panel2)))
        .child(star_button)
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
                .child(facts),
        )
        .when(server.access != Access::Open, |line| {
            line.child(widgets::status_chip(
                if server.access == Access::Password {
                    "Password"
                } else {
                    "Whitelist"
                },
                Tone::Neutral,
                p,
            ))
        })
        .child(players)
        .child(
            widgets::secondary_button_sized(part("join"), label, p, 13.0, 16.0, 8.0)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.join_server(&joins, false, cx);
                }))
                .pad_focus(),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            let view = &mut this.online;
            view.open = (view.open.as_ref() != Some(&toggle)).then(|| toggle.clone());
            cx.notify();
        }))
        .pad_focus_ring(10.0);
    widgets::panel_card(p, 10.0)
        .w_full()
        .when(open, |card| card.border_color(rgb(p.accent)))
        .child(line)
        .when(open, |card| card.child(details(app, server, p, cx)))
}

/// What opens below a server: about it, how to join, and its links.
fn details(app: &LauncherApp, server: &Server, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let text =
        |text: String, color: u32| div().text_size(px(13.0)).text_color(rgb(color)).child(text);
    let mut facts = Vec::new();
    if server.peak > 0 {
        facts.push(format!("Most players so far: {}", server.peak));
    }
    if let Some(uptime) = server.uptime {
        facts.push(format!("Online {uptime}% of the time"));
    }
    if !server.version.is_empty() {
        facts.push(format!("Version {}", server.version));
    }
    let entry = match server.access {
        Access::Open => None,
        Access::Password => Some("You need the server's password."),
        Access::Whitelist => Some("You have to be accepted first. Ask in the server's community."),
    };
    let view = &app.online;
    let missing = !online_mods::SUPPORTED
        && matches!(server.join, Join::App(..))
        && !view.list.installed.contains(&server.on.id);
    let port = view.port_for(server.on.id, picked(&app.snapshot.settings, server.on.id));
    let choice = (online_mods::SUPPORTED && server.join != Join::CopyName)
        .then(|| port_choice(app, server.on.id, p, cx))
        .flatten();
    let setup = online_mods::SUPPORTED
        && server.join != Join::CopyName
        && !view.is_ready(server.on.id, port);
    let mut buttons = div().flex().flex_wrap().gap(px(8.0));
    let copies = [
        (
            "name",
            "Copy name",
            "Server name copied",
            Some(&server.name),
        ),
        (
            "address",
            "Copy address",
            "Address copied",
            server.address.as_ref(),
        ),
    ];
    for (id, label, said, value) in copies {
        let Some(value) = value.cloned() else {
            continue;
        };
        buttons = buttons.child(
            widgets::secondary_button_sized(format!("online-copy-{id}"), label, p, 13.0, 12.0, 8.0)
                .on_click(cx.listener(move |this, _, _, cx| this.copy_online(&value, said, cx)))
                .pad_focus(),
        );
    }
    // The community is on Fluxer or on Discord.
    for (id, label, link) in [
        ("invite", "Community", server.invite.as_ref()),
        ("web", "Website", server.website.as_ref()),
    ] {
        let Some(link) = link.cloned() else {
            continue;
        };
        buttons = buttons.child(
            widgets::secondary_icon_button_sized(
                format!("online-{id}"),
                "icons/arrow-up-right.svg",
                label,
                p,
                13.0,
                12.0,
                8.0,
            )
            .tooltip(super::ports::tip(&link, p))
            .on_click(cx.listener(move |this, _, _, cx| this.open_online_link(&link, cx)))
            .pad_focus(),
        );
    }
    buttons = buttons.child(site_button("online-row-get".to_owned(), server.on, p, cx));
    let mut line = div().flex().flex_wrap().gap(px(16.0));
    for fact in facts {
        line = line.child(widgets::meta_text(fact, p));
    }
    div()
        .px(px(16.0))
        .pb(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(widgets::divider(p))
        .when(!server.about.is_empty(), |this| {
            this.child(text(server.about.clone(), p.muted))
        })
        .child(line)
        .when(missing, |this| {
            this.child(text(
                format!("{} is not installed on this PC", server.on.name),
                p.warn,
            ))
        })
        .child(text(server.on.how.to_owned(), p.text))
        .when_some(entry, |this, entry| {
            this.child(text(entry.to_owned(), p.text))
        })
        .when_some(choice, |this, choice| this.child(choice))
        .when(setup, |this| {
            if port.is_none() {
                let line = format!("Install a port that runs {} first", server.on.name);
                return this.child(text(line, p.warn));
            }
            let mut this = this.child(text(
                "The mod is downloaded from its own site. It is made by others, not by ViceLauncher."
                    .to_owned(),
                p.muted,
            ));
            if server.on.id == "americasm" {
                this = this.child(text(
                    "AmericasM publishes no checksum for its setup program, which comes from GTA Hub."
                        .to_owned(),
                    p.warn,
                ));
            }
            let joins = server.clone();
            this.child(
                div().flex().child(
                    widgets::secondary_button_sized(
                        "online-install",
                        "Install and join",
                        p,
                        13.0,
                        16.0,
                        8.0,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.join_server(&joins, true, cx)))
                    .pad_focus(),
                ),
            )
        })
        .child(buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(id: &str, players: u64) -> Server {
        Server {
            id: id.to_owned(),
            on: &MODS[0],
            name: format!("Server {id}"),
            about: String::new(),
            players,
            max: 10,
            peak: 0,
            uptime: None,
            mode: "racing".to_owned(),
            langs: vec!["DE".to_owned()],
            access: Access::Open,
            version: String::new(),
            address: None,
            join: Join::CopyName,
            invite: None,
            website: None,
        }
    }

    #[test]
    fn filters_narrow_the_list_and_favorites_come_first() {
        let mut view = OnlineView::default();
        view.list.servers = vec![server("a", 10), server("b", 5), server("c", 1)];
        let ids = |view: &OnlineView, stars: &[String]| -> String {
            view.shown(stars).iter().map(|s| s.id.as_str()).collect()
        };
        assert_eq!(ids(&view, &["c".to_owned()]), "cab");
        view.only_free = true;
        assert_eq!(ids(&view, &[]), "bc", "a is full");
        view.search = " SERVER B".to_owned();
        assert_eq!(ids(&view, &[]), "b");
        view.lang = Some("FR".to_owned());
        assert_eq!(ids(&view, &[]), "");
    }

    #[test]
    fn the_chosen_port_counts_only_where_the_mod_runs() {
        let mut view = OnlineView {
            ports: ["a", "b"].map(|id| (id.to_owned(), id.to_owned())).to_vec(),
            ..OnlineView::default()
        };
        view.runs.insert(("vimp", "b".to_owned()));
        assert_eq!(view.port_for("vimp", Some("a")), Some("b"));
        assert_eq!(view.port_for("fastermp", Some("a")), None);
        view.runs.insert(("vimp", "a".to_owned()));
        assert_eq!(view.port_for("vimp", Some("b")), Some("b"));
        assert!(!view.is_ready("vimp", Some("b")));
    }

    #[test]
    fn new_counts_keep_the_rows_where_they_are() {
        let old = [server("a", 3), server("b", 2)];
        let mut new = [server("new", 9), server("b", 8), server("a", 1)];
        keep_order(&mut new, &old);
        assert_eq!(new.each_ref().map(|s| s.id.as_str()), ["a", "b", "new"]);
    }
}
