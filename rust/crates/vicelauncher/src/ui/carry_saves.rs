//! Carrying saves over from other launchers: a page of setup, the first thing to see after an
//! update, and a screen of its own.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, relative, rgb, svg};
use vl_core::count_text;
use vl_services::carry_saves::{self, Found, Source, Target};
use vl_services::save_progress::format_progress;

use super::actions::PrimaryAction;
use super::app::LauncherApp;
use super::find_ports::{button, fact, note, tick};
use super::onboarding::{self, OnboardingState};
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::palette_extra::extra;
use super::widgets::{self, Tone};

#[derive(Debug, Clone, Default)]
pub struct CarryView {
    /// `None` while the folders are being read.
    found: Option<Found>,
    /// What the player added, which a new look at the folders does not find.
    picked: Vec<Source>,
    chosen: usize,
    ticked: HashSet<String>,
    pub(super) busy: bool,
}

impl CarryView {
    fn source(&self) -> Option<&Source> {
        self.found.as_ref()?.sources.get(self.chosen)
    }

    /// The ports that get the chosen saves.
    pub fn ports(&self) -> Vec<String> {
        let (Some(found), Some(_)) = (&self.found, self.source()) else {
            return Vec::new();
        };
        found
            .targets
            .iter()
            .filter(|target| self.ticked.contains(&target.port_id))
            .map(|target| target.port_id.clone())
            .collect()
    }

    /// Shows what was found, with the saves in `place` chosen, or else the newest.
    pub fn show(&mut self, mut found: Found, place: Option<PathBuf>) {
        for source in self.picked.iter().rev() {
            if !found
                .sources
                .iter()
                .any(|known| known.place == source.place)
            {
                found.sources.insert(0, source.clone());
            }
        }
        let at = place.and_then(|place| {
            found
                .sources
                .iter()
                .position(|source| source.place == place)
        });
        self.found = Some(found);
        self.choose(at.unwrap_or(0));
    }

    /// Ticks the ports that have no saves yet. One with its own waits for the player's tick.
    pub fn choose(&mut self, at: usize) {
        self.chosen = at;
        self.ticked.clear();
        let Some(found) = &self.found else { return };
        let Some(source) = found.sources.get(at) else {
            return;
        };
        self.ticked = found
            .targets
            .iter()
            .filter(|target| !target.has_saves() && !target.waiting && !target.uses(source))
            .map(|target| target.port_id.clone())
            .collect();
    }

    pub fn toggle(&mut self, id: &str) {
        if !self.ticked.remove(id) {
            self.ticked.insert(id.to_owned());
        }
    }
}

impl LauncherApp {
    /// The page by itself, for someone who comes back to it later.
    pub(super) fn open_carry_saves(&mut self, cx: &mut Context<Self>) {
        let mut state =
            OnboardingState::new(&self.snapshot.local_root, &self.snapshot.settings, &[], &[]);
        state.only(super::onboarding::OnboardingStep::Saves);
        self.onboarding = Some(state);
        super::pad::reset_focus();
        cx.notify();
    }

    fn carry_ports(&self) -> Vec<(String, String)> {
        self.ports
            .rows
            .iter()
            .filter(|row| !(cfg!(windows) && row.platform.eq_ignore_ascii_case("linux")))
            .filter(|row| vl_services::score::other_system(row).is_none())
            .map(|row| (row.id.clone(), row.name.clone()))
            .collect()
    }

    /// Looks for saves in the background: there can be many files.
    pub(super) fn read_carry_saves(&mut self, cx: &mut Context<Self>) {
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let ports = self.carry_ports();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { carry_saves::find(&root, &settings, &catalog, &ports) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(state) = app.onboarding.as_mut() {
                    let place = state.saves.source().map(|source| source.place.clone());
                    state.saves.show(found, place);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add_carry_source(&mut self, picked: PathBuf, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_mut() else {
            return;
        };
        state.saves.busy = true;
        state.clear_notice();
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        let ports = self.carry_ports();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(
                    async move { carry_saves::pick(&root, &settings, &catalog, &ports, &picked) },
                )
                .await;
            let _ = this.update(cx, |app, cx| {
                app.show_carry_source(read);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_carry_source(&mut self, read: Result<Vec<Source>, String>) {
        let Some(state) = self.onboarding.as_mut() else {
            return;
        };
        state.saves.busy = false;
        match read {
            Ok(sources) => {
                let place = sources.first().map(|source| source.place.clone());
                let view = &mut state.saves;
                view.picked
                    .retain(|old| !sources.iter().any(|new| new.place == old.place));
                view.picked.splice(0..0, sources);
                if let Some(found) = view.found.take() {
                    view.show(found, place);
                }
            }
            Err(error) => state.notice = Some((error, false)),
        }
    }

    pub(super) fn carry_saves(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_mut() else {
            return;
        };
        let ports = state.saves.ports();
        let Some(source) = state.saves.source().cloned() else {
            return;
        };
        if ports.is_empty() || state.saves.busy {
            return;
        }
        state.saves.busy = true;
        state.clear_notice();
        let root = self.snapshot.local_root.clone();
        let settings = self.snapshot.settings.clone();
        let catalog = self.snapshot.catalog.clone();
        cx.spawn(async move |this, cx| {
            let (done, settings) = cx
                .background_executor()
                .spawn(async move {
                    let done = carry_saves::carry(&root, &settings, &catalog, &source, &ports);
                    (done, vl_services::store::load_settings(&root))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.snapshot.settings = settings;
                if let Some(state) = app.onboarding.as_mut() {
                    state.saves.busy = false;
                    state.notice = Some((done_text(&done), done.failed.is_empty()));
                }
                app.read_carry_saves(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn done_text(done: &carry_saves::Carried) -> String {
    let mut parts = Vec::new();
    if done.now > 0 {
        let ports = count_text(done.now, "port");
        parts.push(match done.now {
            1 => format!("{ports} has these saves now."),
            _ => format!("{ports} have these saves now."),
        });
    }
    if done.later > 0 {
        let ports = count_text(done.later, "port");
        parts.push(match done.later {
            1 => format!("{ports} gets them the first time you press Play."),
            _ => format!("{ports} get them the first time you press Play."),
        });
    }
    if !done.failed.is_empty() {
        parts.push(format!("Not copied: {}", done.failed.join(" ")));
    }
    parts.join(" ")
}

fn ago(source: &Source) -> Option<String> {
    source
        .newest()
        .map(|at| vl_services::ports::ago_text(&vl_services::store::iso_seconds(at)))
}

/// How far the story is, or how many files there are when that cannot be read.
fn story_text(source: &Source) -> String {
    if source.story.has_saves() {
        format!("{} of the story", format_progress(source.story.progress))
    } else {
        count_text(source.story.file_count, "save file")
    }
}

fn story_bar(id: String, source: &Source, p: &Palette) -> Option<Div> {
    source.story.has_saves().then(|| {
        widgets::progress_track(
            id.into(),
            Some(source.story.progress * 100.0),
            6.0,
            extra(p.id).progress,
            p,
        )
    })
}

fn source_row(
    index: usize,
    source: &Source,
    on: bool,
    newest: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let dot = div()
        .flex_none()
        .size(px(20.0))
        .rounded_full()
        .border_1()
        .border_color(rgb(if on { p.accent } else { p.muted }))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |dot| {
            dot.child(div().size(px(10.0)).rounded_full().bg(rgb(p.accent)))
        });
    div()
        .id(SharedString::from(format!("carry-source-{index}")))
        .role(Role::RadioButton)
        .aria_label(format!("Saves from {}", source.name))
        .aria_selected(on)
        .cursor_pointer()
        .w_full()
        .flex()
        .items_center()
        .gap(px(16.0))
        .px(px(16.0))
        .py(px(12.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(rgb(if on { p.accent } else { p.line }))
        .bg(if on {
            widgets::with_alpha(p.accent, 0x18)
        } else {
            widgets::with_alpha(p.panel, 0x80)
        })
        .hover(|style| style.bg(widgets::with_alpha(p.accent, 0x20)))
        .child(dot)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(source.name.clone()),
                        )
                        .children(newest.then(|| widgets::status_chip("Newest", Tone::Success, p))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .children(ago(source).map(|ago| {
                            fact("icons/save.svg", format!("Last saved {ago}"), p).flex_none()
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(rgb(p.muted))
                                .child(source.place.display().to_string()),
                        ),
                ),
        )
        .child(
            div()
                .flex_none()
                .w(px(168.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(story_text(source)),
                )
                .children(story_bar(format!("carry-story-{index}"), source, p)),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(state) = this.onboarding.as_mut() {
                state.saves.choose(index);
            }
            cx.notify();
        }))
        .pad_focus_ring(12.0)
        .into_any_element()
}

fn target_row(
    target: &Target,
    uses: bool,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let state = if uses {
        "Uses these saves already".to_owned()
    } else if target.has_saves() && target.story.has_saves() {
        format!(
            "Has its own, {} of the story",
            format_progress(target.story.progress)
        )
    } else if target.has_saves() {
        "Has its own saves".to_owned()
    } else if target.waiting {
        "Saves are ready for its first start".to_owned()
    } else if target.installed {
        "No saves yet".to_owned()
    } else {
        "Not installed, gets them on its first start".to_owned()
    };
    let row = div()
        .id(SharedString::from(format!("carry-port-{}", target.port_id)))
        .role(Role::CheckBox)
        .aria_label(target.name.clone())
        .aria_selected(on || uses)
        .w(relative(0.5))
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(8.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .child(tick(on || uses, p))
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
                        .child(target.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(rgb(if target.waiting && !on {
                            p.success
                        } else {
                            p.muted
                        }))
                        .child(state),
                ),
        );
    if uses {
        return row.opacity(0.7).into_any_element();
    }
    let id = target.port_id.clone();
    row.cursor_pointer()
        .hover(|style| style.bg(widgets::with_alpha(p.accent, 0x12)))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(state) = this.onboarding.as_mut() {
                state.saves.toggle(&id);
            }
            cx.notify();
        }))
        .pad_focus_ring(10.0)
        .into_any_element()
}

/// The page: which saves, then which ports get them.
pub(super) fn step(
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let view = &state.saves;
    let mut sources = div().w_full().flex().flex_col().gap(px(8.0)).child(
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(widgets::eyebrow("1. SAVES TO CARRY OVER", p).flex_1())
            .child(button(
                "carry-folder",
                "Choose a folder",
                !view.busy,
                p,
                cx,
                |this, cx| {
                    this.pick_folder_then(
                        "Choose a launcher, a port or a saves folder",
                        Some(vl_platform::data_home().to_string_lossy().into_owned()),
                        cx,
                        |this, folder, cx| this.add_carry_source(folder, cx),
                    );
                },
            ))
            .child(button(
                "carry-zip",
                "Choose a zip",
                !view.busy,
                p,
                cx,
                |this, cx| {
                    this.pick_file_then(
                        "Choose a zip with saves",
                        &[("Zip files", &["zip"])],
                        cx,
                        |this, file, cx| this.add_carry_source(file, cx),
                    );
                },
            )),
    );
    let Some(found) = &view.found else {
        return onboarding::card(p)
            .child(note("Looking for saves on this PC\u{2026}", p))
            .into_any_element();
    };
    let newest = (found.sources.len() > 1)
        .then(|| found.sources.iter().filter_map(Source::newest).max())
        .flatten()
        .and_then(|at| {
            found
                .sources
                .iter()
                .position(|source| source.newest() == Some(at))
        });
    for (index, source) in found.sources.iter().enumerate() {
        sources = sources.child(source_row(
            index,
            source,
            index == view.chosen,
            newest == Some(index),
            p,
            cx,
        ));
    }
    let Some(source) = view.source() else {
        return sources
            .child(onboarding::card(p).child(note(
                "No saves were found on this PC. If you played somewhere else, choose that folder or a zip. If not, just continue.",
                p,
            )))
            .into_any_element();
    };
    let mut ports = div().w_full().flex().flex_wrap();
    for target in &found.targets {
        ports = ports.child(target_row(
            target,
            target.uses(source),
            view.ticked.contains(&target.port_id),
            p,
            cx,
        ));
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(sources)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(widgets::eyebrow("2. PORTS THAT GET THEM", p))
                .child(
                    onboarding::card(p)
                        .p(px(8.0))
                        .child(ports),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    svg()
                        .flex_none()
                        .path("icons/check.svg")
                        .size(px(14.0))
                        .text_color(rgb(p.success)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.muted))
                        .child("Your saves are copied, so the other launcher keeps its own. Saves a port already has are backed up before they are replaced."),
                ),
        )
        .into_any_element()
}

// ------------------------------------------------------------------ new in this version

const NEWS: [(&str, &str, &str); 9] = [
    (
        "icons/monitor.svg",
        "ViceLauncher on the Mac",
        "With WinMac, larp-macos and BareMetalVI.",
    ),
    (
        "icons/sliders.svg",
        "Pages you arrange yourself",
        "Drag and resize every panel.",
    ),
    (
        "icons/star.svg",
        "Find my best settings",
        "Short test flights pick the right preset.",
    ),
    (
        "icons/cpu.svg",
        "A check of your PC",
        "Shows what would stop or slow a port.",
    ),
    (
        "icons/chart.svg",
        "Frame rates for every port",
        "Real and generated ones in one chart.",
    ),
    (
        "icons/refresh.svg",
        "Go back after a bad update",
        "One press brings the old version back.",
    ),
    (
        "icons/mods.svg",
        "Do these mods work?",
        "See what other players say.",
    ),
    (
        "icons/arrow-up-right.svg",
        "Setup codes",
        "Send your options and mods to a friend.",
    ),
    (
        "icons/ports.svg",
        "Ports that were taken down",
        "Tequila is back for a week.",
    ),
];

/// An icon, a heading, and the changes under it.
type NewsGroup = (&'static str, &'static str, &'static [&'static str]);

/// Every bigger change from 3.0.1 to 3.0.9.
const SINCE_3_0: [NewsGroup; 6] = [
    (
        "icons/ports.svg",
        "Ports",
        &[
            "Native or Classic",
            "Ports you already have",
            "Suspect 3 and newer victory-bogdy",
            "Ports that leave PortWatch",
            "Ports you have not installed",
            "Is it me or the port?",
        ],
    ),
    (
        "icons/controller.svg",
        "Controllers and keys",
        &[
            "Almost every controller",
            "Gyro aiming on a button",
            "Steam Input",
            "TrueKeys for keyboard and mouse",
        ],
    ),
    (
        "icons/save.svg",
        "Saves and settings",
        &[
            "Carry over your saves",
            "Your save folder counts",
            "Copy settings between ports",
            "Editions you own",
        ],
    ),
    (
        "icons/chart.svg",
        "How it runs",
        &[
            "Your own numbers first",
            "Compare by your frame rate",
            "DLSS and frame generation",
            "Graphics in the ports list",
        ],
    ),
    (
        "icons/mods.svg",
        "Mods",
        &[
            "Mod settings",
            "Did my mod load?",
            "Big mods",
            "Mods for Native or Classic",
        ],
    ),
    (
        "icons/star.svg",
        "The launcher",
        &[
            "Seven languages",
            "Clearer error pages",
            "Screenshot size",
            "Calm movement",
        ],
    ),
];

impl LauncherApp {
    /// Shows what is new in this version, or what came with the ones before it.
    pub(super) fn show_older_news(&mut self, older: bool, cx: &mut Context<Self>) {
        if let Some(state) = self.onboarding.as_mut() {
            state.older_news = older;
        }
        cx.notify();
    }
}

/// The first page after an update, which leads to the look at this PC: a wide picture with the
/// name of the version, and under it what is new in a few words each.
pub(super) fn news_page(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let older = app
        .onboarding
        .as_ref()
        .is_some_and(|state| state.older_news);
    let (title, line) = if older {
        ("Everything since 3.0", "What came with 3.0.1 to 3.0.9.")
    } else {
        ("ViceLauncher 3.1", "The biggest update since 3.0.")
    };
    let tiles: Vec<Div> = if older {
        SINCE_3_0
            .iter()
            .map(|(icon, head, lines)| {
                let lines = lines.iter().map(|line| div().mt(px(3.0)).child(*line));
                news_tile(icon, head, div().children(lines), p)
            })
            .collect()
    } else {
        // Nothing reads the frames of a port on a Mac.
        NEWS.iter()
            .filter(|(_, head, _)| {
                !(vl_services::mac::ON_MAC
                    && ["Frame rates for every port", "Find my best settings"].contains(head))
            })
            .map(|(icon, head, line)| news_tile(icon, head, div().mt(px(2.0)).child(*line), p))
            .collect()
    };
    let mut rows = Vec::new();
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        let mut row = div().w_full().flex().gap(px(40.0));
        for _ in 0..3 {
            // An empty place keeps the columns of a short last row.
            row = row.child(div().flex_1().min_w(px(0.0)).children(tiles.next()));
        }
        rows.push(row);
    }

    let banner = div()
        .relative()
        .flex_none()
        .w_full()
        .h(relative(if older { 0.26 } else { 0.42 }))
        .overflow_hidden()
        .child(super::art::sunset(p))
        .child(
            div()
                .absolute()
                .left(px(NEWS_SIDE))
                .bottom(px(24.0))
                .child(onboarding::enter(
                    0,
                    if older { "older-title" } else { "news-title" },
                    div()
                        .child(
                            div()
                                .text_size(px(if older { 40.0 } else { 64.0 }))
                                .line_height(px(if older { 46.0 } else { 70.0 }))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(p.text))
                                .child(title),
                        )
                        .child(
                            div()
                                .my(px(12.0))
                                .w(px(200.0))
                                .h(px(4.0))
                                .child(widgets::gradient_bar(extra(p.id).tab_line, p)),
                        )
                        .child(
                            div()
                                .text_size(px(16.0))
                                .line_height(px(24.0))
                                .text_color(rgb(p.text))
                                .child(line),
                        ),
                )),
        );
    let list = div()
        .id(if older { "older-list" } else { "news-list" })
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .px(px(NEWS_SIDE))
        .child(
            // In the middle while there is room, and from the top when it has to scroll.
            div().w_full().my_auto().child(onboarding::enter(
                1,
                if older { "older-tiles" } else { "news-tiles" },
                div().w_full().children(rows),
            )),
        );
    let foot = div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .gap(px(16.0))
        .px(px(NEWS_SIDE))
        .pt(px(12.0))
        .pb(px(28.0))
        .child(
            widgets::meta_text("First a quick look at your PC. It changes nothing.", p)
                .flex_1()
                .min_w(px(0.0)),
        )
        .child(
            widgets::secondary_button_sized(
                "news-older",
                if older {
                    "Back to 3.1"
                } else {
                    "Everything since 3.0"
                },
                p,
                13.0,
                16.0,
                10.0,
            )
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| this.show_older_news(!older, cx)))
            .pad_focus(),
        )
        .child(div().flex_none().child(app.primary_button_ext(
            "news-check",
            "Check my PC",
            None,
            p,
            16.0,
            28.0,
            10.0,
            None,
            PrimaryAction::OnboardingNext,
            cx,
        )));
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(p.window))
        .child(banner)
        .child(list)
        .child(foot)
}

/// Free space on both sides of the page.
const NEWS_SIDE: f32 = 64.0;

fn news_tile(icon: &'static str, head: &'static str, text: Div, p: &Palette) -> Div {
    div()
        .py(px(14.0))
        .flex()
        .gap(px(16.0))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(24.0))
                .text_color(rgb(widgets::chart_ink(p))),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(head),
                )
                .child(
                    text.text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.muted)),
                ),
        )
}
