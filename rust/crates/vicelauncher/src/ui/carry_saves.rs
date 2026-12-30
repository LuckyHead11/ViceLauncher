//! Carrying saves over from other launchers: a page of setup, the first thing to see after an
//! update, and a screen of its own.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Role, SharedString, div, img, px, relative, rgb, svg,
};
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
        "The launcher now runs on macOS too, with WinMac, larp-macos and BareMetalVI.",
    ),
    (
        "icons/cpu.svg",
        "A check of your PC",
        "Shows what would stop a port or slow it down, and how to fix it.",
    ),
    (
        "icons/sliders.svg",
        "Pages you arrange yourself",
        "Drag and resize the panels of Play and of the ports' pages, and save presets. Every port you installed can have its own layout.",
    ),
    (
        "icons/star.svg",
        "Find my best settings",
        "Short test flights through the city pick the graphics preset that holds your frame rate. It is in a port's options.",
    ),
    (
        "icons/arrow-up-right.svg",
        "Setup codes",
        "Send your options and mods for a port to a friend as a short code.",
    ),
    (
        "icons/mods.svg",
        "Do these mods work?",
        "After you played with a mod, say whether it worked. Every mod shows what other players said for each port.",
    ),
    (
        "icons/refresh.svg",
        "Go back after a bad update",
        "The version before an update is kept. One press on the port's page brings it back, and your saves stay.",
    ),
    (
        "icons/chart.svg",
        "Frame rates for every port",
        "Also for ports that show none. Real and generated frames are two lines in one chart.",
    ),
    (
        "icons/ports.svg",
        "Ports that were taken down",
        "Tequila is back for a week. A setting lists every other port PortWatch took down.",
    ),
];

/// An icon, a heading, and the changes under it.
type NewsGroup = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Every bigger change from 3.0.1 to 3.0.9.
const SINCE_3_0: [NewsGroup; 6] = [
    (
        "icons/ports.svg",
        "PORTS",
        &[
            (
                "Native or Classic",
                "Pick the engine of Tequila, Suspect and Vodka Continued above the Play button.",
            ),
            (
                "Ports you already have",
                "Start them from any folder, or bring them over from Americas Launcher.",
            ),
            (
                "Suspect 3 and newer victory-bogdy",
                "victory-bogdy now comes from its makers, with all of its options.",
            ),
            (
                "Ports that leave PortWatch",
                "They stay in your list for a week, or for good if you want.",
            ),
            (
                "Ports you have not installed",
                "Their page shows what PortWatch, its testers and the reviews say, so you can choose.",
            ),
            (
                "Is it me or the port?",
                "A port's page shows the problems other players report.",
            ),
        ],
    ),
    (
        "icons/controller.svg",
        "CONTROLLERS AND KEYS",
        &[
            (
                "Almost every controller",
                "PlayStation 4, Steam Controllers, older Nintendo ones and most other brands.",
            ),
            (
                "Gyro aiming on a button",
                "Hold it or press it once, and aim by moving the controller.",
            ),
            (
                "Steam Input",
                "Choose if Steam, the launcher or the port reads your controller.",
            ),
            (
                "TrueKeys for keyboard and mouse",
                "Real keys instead of a pretend controller. Under Input, Setup.",
            ),
        ],
    ),
    (
        "icons/save.svg",
        "SAVES AND SETTINGS",
        &[
            (
                "Carry over your saves",
                "From another launcher or port, with how far each one is in the story.",
            ),
            (
                "Your save folder counts",
                "Ports now really use the folder you pick.",
            ),
            (
                "Copy settings between ports",
                "Give your other ports the same picture and controls, and undo it if you like.",
            ),
            (
                "Editions you own",
                "Turn on the Ultimate Edition once, for every port that can use it.",
            ),
        ],
    ),
    (
        "icons/chart.svg",
        "HOW IT RUNS",
        &[
            (
                "Your own numbers first",
                "Statistics ranks your ports by how they run on your PC.",
            ),
            (
                "Compare by your frame rate",
                "Two ports side by side, with the speed you had in both.",
            ),
            (
                "DLSS and frame generation",
                "Missing files are fetched for Vodka Continued, VODKA and Tequila.",
            ),
            (
                "Graphics in the ports list",
                "Each port's graphics score stands next to its frame rate.",
            ),
        ],
    ),
    (
        "icons/mods.svg",
        "MODS",
        &[
            (
                "Mod settings",
                "Change a mod with switches and values instead of looking for its file.",
            ),
            (
                "Did my mod load?",
                "After you played, a mod says if the port loaded it.",
            ),
            (
                "Big mods",
                "Mods with thousands of files no longer freeze the launcher.",
            ),
            (
                "Mods for Native or Classic",
                "Say which version of a port a mod is for. It waits while you play the other one.",
            ),
        ],
    ),
    (
        "icons/star.svg",
        "THE LAUNCHER",
        &[
            (
                "Seven languages",
                "Also German, Spanish, French, Portuguese, Russian and Chinese.",
            ),
            (
                "Clearer error pages",
                "They start with the first error and say what to try.",
            ),
            (
                "Screenshot size",
                "Session screenshots can be as large as the game.",
            ),
            (
                "Calm movement",
                "Bars and sliders glide to their new value.",
            ),
        ],
    ),
];

/// The parts of the first page after an update. Each one fits the window without scrolling.
const NEWS_TABS: [&str; 4] = [
    "New in 3.1",
    "Ports and controllers",
    "Saves and speed",
    "Mods and launcher",
];

/// The first page after an update, which leads to the look at this PC. Its head and its button
/// stay in place, and only the changes between them scroll in a very low window.
pub(super) fn news_page(
    app: &LauncherApp,
    festive: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let tab = app.onboarding.as_ref().map_or(0, |state| state.news_tab);
    let head = div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(
            img(onboarding::logo_path(festive))
                .flex_none()
                .size(px(48.0)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .line_height(px(34.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(p.text))
                        .child(format!("ViceLauncher {}", env!("CARGO_PKG_VERSION"))),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.muted))
                        .child("Everything new since 3.0"),
                ),
        );
    let tabs = NEWS_TABS.map(|label| (label, NEWS_TABS[tab] == label));
    let tabs = super::pages::segments("news-tab", &tabs, p, cx, |this, index, _| {
        if let Some(state) = this.onboarding.as_mut() {
            state.news_tab = index;
        }
    })
    .self_start();

    let mut changes = div().w_full().flex().flex_col().gap(px(24.0));
    if tab == 0 {
        // Nothing reads the frames of a port on a Mac.
        let news = NEWS.iter().filter(|(_, head, _)| {
            !(vl_services::mac::ON_MAC
                && ["Frame rates for every port", "Find my best settings"].contains(head))
        });
        changes = changes.child(news_columns(news.map(|(icon, head, line)| {
            div()
                .flex()
                .gap(px(12.0))
                .child(news_icon(icon, p))
                .child(news_text(head, line, p).flex_1().min_w(px(0.0)))
        })));
    } else {
        for (icon, title, lines) in SINCE_3_0.iter().skip((tab - 1) * 2).take(2) {
            changes = changes.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(news_icon(icon, p).mt(px(0.0)))
                            .child(widgets::eyebrow(*title, p)),
                    )
                    .child(news_columns(
                        lines.iter().map(|(head, line)| news_text(head, line, p)),
                    )),
            );
        }
    }
    let foot = div()
        .flex()
        .items_center()
        .gap(px(24.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(rgb(p.muted))
                .child("First a quick look at your PC, so you know that it is ready to play. It takes a few seconds and changes nothing."),
        )
        .child(div().flex_none().child(app.primary_button_ext(
            "news-check",
            "Check my PC",
            None,
            p,
            16.0,
            24.0,
            12.0,
            Some(220.0),
            PrimaryAction::OnboardingNext,
            cx,
        )));
    div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .justify_center()
        .px(px(40.0))
        .pt(px(onboarding::DRAG_HEIGHT + 12.0))
        .pb(px(32.0))
        .child(
            div()
                .size_full()
                .max_w(px(1080.0))
                .flex()
                .flex_col()
                .gap(px(20.0))
                .child(div().flex_none().child(onboarding::enter(0, "news", head)))
                .child(div().flex_none().child(onboarding::enter(1, "news", tabs)))
                .child(
                    div()
                        .id(SharedString::from(format!("news-scroll-{tab}")))
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .overflow_y_scroll()
                        .child(onboarding::enter(
                            2,
                            &format!("news-{tab}"),
                            onboarding::card(p).child(changes),
                        )),
                )
                .child(div().flex_none().child(onboarding::enter(4, "news", foot))),
        )
}

/// Three in a row, each as wide as the others.
fn news_columns(parts: impl Iterator<Item = Div>) -> Div {
    let parts: Vec<Div> = parts.collect();
    let mut rows = div().w_full().flex().flex_col().gap(px(16.0));
    let mut parts = parts.into_iter().peekable();
    while parts.peek().is_some() {
        let mut row = div().w_full().flex().items_start().gap(px(24.0));
        for _ in 0..3 {
            let part = parts.next().unwrap_or_else(div);
            row = row.child(div().flex_1().min_w(px(0.0)).child(part));
        }
        rows = rows.child(row);
    }
    rows
}

fn news_icon(icon: &'static str, p: &Palette) -> gpui::Svg {
    svg()
        .flex_none()
        .mt(px(2.0))
        .path(icon)
        .size(px(16.0))
        .text_color(rgb(widgets::chart_ink(p)))
}

fn news_text(head: &'static str, line: &'static str, p: &Palette) -> Div {
    div()
        .text_size(px(13.0))
        .line_height(px(18.0))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(head),
        )
        .child(div().text_color(rgb(p.muted)).child(line))
}
