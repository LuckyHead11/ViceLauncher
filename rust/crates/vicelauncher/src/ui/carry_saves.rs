//! Carrying saves over from other launchers: a page of setup, the first thing to see after an
//! update, and a screen of its own.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::ui::language::{ParentElement, as_is};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, PathBuilder, Role, SharedString, canvas, div, img,
    linear_color_stop, linear_gradient, point, px, relative, rgb, svg,
};
use vl_core::count_text;
use vl_services::carry_saves::{self, Found, Source, Target};
use vl_services::layout;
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
        "Ports",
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
        "Controllers and keys",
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
        "Saves and settings",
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
        "How it runs",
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
        "Mods",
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
        "The launcher",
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

/// What is new and can be shown here: nothing reads the frames of a port on a Mac.
fn news() -> Vec<&'static (&'static str, &'static str, &'static str)> {
    NEWS.iter()
        .filter(|(_, head, _)| {
            !(vl_services::mac::ON_MAC
                && ["Frame rates for every port", "Find my best settings"].contains(head))
        })
        .collect()
}

impl LauncherApp {
    /// Goes up or down in the list of what is new.
    pub(super) fn step_news(&mut self, step: isize, cx: &mut Context<Self>) {
        let last = news().len() + SINCE_3_0.len() - 1;
        if let Some(state) = self.onboarding.as_mut() {
            state.news_at = state.news_at.saturating_add_signed(step).min(last);
        }
        cx.notify();
    }
}

/// The first page after an update, which leads to the look at this PC: a list of what is new,
/// and beside it one thing at a time, large and with a picture.
pub(super) fn news_page(
    app: &LauncherApp,
    festive: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let new = news();
    let last = new.len() + SINCE_3_0.len() - 1;
    let at = app
        .onboarding
        .as_ref()
        .map_or(0, |state| state.news_at)
        .min(last);

    let mut list = div().w_full().flex().flex_col().gap(px(2.0));
    let entries = new
        .iter()
        .map(|(icon, head, _)| (*icon, *head))
        .chain(SINCE_3_0.iter().map(|(icon, head, _)| (*icon, *head)));
    for (index, (icon, head)) in entries.enumerate() {
        if index == 0 || index == new.len() {
            list = list.child(
                widgets::eyebrow(
                    if index == 0 {
                        "NEW IN 3.1"
                    } else {
                        "SINCE 3.0"
                    },
                    p,
                )
                .px(px(12.0))
                .pt(px(if index == 0 { 0.0 } else { 16.0 }))
                .pb(px(4.0)),
            );
        }
        list = list.child(news_row(index, icon, head, index == at, p, cx));
    }
    let rail = div()
        .flex_none()
        .w(px(296.0))
        .h_full()
        .flex()
        .flex_col()
        .px(px(12.0))
        .pt(px(24.0))
        .bg(widgets::with_alpha(p.panel, 0xE6))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(12.0))
                .mb(px(20.0))
                .child(
                    img(onboarding::logo_path(festive))
                        .flex_none()
                        .size(px(40.0)),
                )
                .child(
                    div()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(p.text))
                                .child("ViceLauncher"),
                        )
                        .child(widgets::meta_text(env!("CARGO_PKG_VERSION"), p)),
                ),
        )
        .child(
            div()
                .id("news-list")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .pb(px(16.0))
                .child(list),
        );

    let stage = match new.get(at) {
        Some((_, head, line)) => news_stage(app, at, head, line, p).into_any_element(),
        None => news_group(at, &SINCE_3_0[at - new.len()], p),
    };
    let foot = div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            widgets::meta_text("Next is a quick look at your PC. It changes nothing.", p)
                .flex_1()
                .min_w(px(0.0)),
        )
        .when(at < last, |foot| {
            foot.child(
                widgets::secondary_button_sized("news-next", "Next", p, 13.0, 20.0, 8.0)
                    .flex_none()
                    .on_click(cx.listener(|this, _, _, cx| this.step_news(1, cx)))
                    .pad_focus(),
            )
        })
        .child(div().flex_none().child(app.primary_button_ext(
            "news-check",
            "Check my PC",
            None,
            p,
            13.0,
            24.0,
            8.0,
            None,
            PrimaryAction::OnboardingNext,
            cx,
        )));
    div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .child(rail)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex()
                .justify_center()
                .px(px(40.0))
                .pt(px(onboarding::DRAG_HEIGHT))
                .pb(px(24.0))
                .child(
                    div()
                        .size_full()
                        .max_w(px(860.0))
                        .flex()
                        .flex_col()
                        .gap(px(24.0))
                        .child(stage)
                        .child(foot),
                ),
        )
}

fn news_row(
    index: usize,
    icon: &'static str,
    head: &'static str,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    div()
        .id(SharedString::from(format!("news-row-{index}")))
        .role(Role::Button)
        .aria_label(head)
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .map(|row| {
            if on {
                row.bg(widgets::with_alpha(p.accent, 0x26))
            } else {
                row.hover(|style| style.bg(rgb(p.panel2)))
            }
        })
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(16.0))
                .text_color(rgb(if on { p.accent } else { p.muted })),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(13.0))
                .when(on, |label| label.font_weight(FontWeight::SEMIBOLD))
                .text_color(rgb(p.text))
                .child(head),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(state) = this.onboarding.as_mut() {
                state.news_at = index;
            }
            cx.notify();
        }))
        .pad_focus_ring(10.0)
        .into_any_element()
}

fn news_title(head: &'static str, p: &Palette) -> Div {
    div()
        .text_size(px(28.0))
        .line_height(px(34.0))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(p.text))
        .child(head)
}

/// One new thing: its picture, and what it is.
fn news_stage(
    app: &LauncherApp,
    index: usize,
    head: &'static str,
    line: &'static str,
    p: &Palette,
) -> Div {
    let picture = div()
        .size_full()
        .relative()
        .overflow_hidden()
        .rounded(px(20.0))
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.play_card))
        .when(!p.reduced_effects, |picture| {
            picture.bg(linear_gradient(
                135.0,
                linear_color_stop(widgets::with_alpha(p.accent, 0x40), 0.0),
                linear_color_stop(widgets::with_alpha(widgets::chart_ink(p), 0x26), 1.0),
            ))
        })
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .child(news_picture(app, head, p));
    div()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(24.0))
        .child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .max_h(px(400.0))
                .w_full()
                .flex()
                .child(widgets::rise(picture, format!("news-picture-{index}"), 0)),
        )
        .child(
            div().flex_none().child(onboarding::enter(
                2,
                &format!("news-{index}"),
                div().child(news_title(head, p)).child(
                    div()
                        .mt(px(8.0))
                        .max_w(px(640.0))
                        .text_size(px(16.0))
                        .line_height(px(24.0))
                        .text_color(rgb(p.muted))
                        .child(line),
                ),
            )),
        )
}

/// The bigger changes from 3.0.1 to 3.0.9 about one subject.
fn news_group(index: usize, (_, title, lines): &NewsGroup, p: &Palette) -> AnyElement {
    let mut rows = div().w_full().flex().flex_col();
    for pair in lines.chunks(2) {
        let mut row = div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(40.0))
            .py(px(20.0))
            .border_t_1()
            .border_color(rgb(p.line));
        for (head, line) in pair {
            row = row.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .line_height(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(*head),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(13.0))
                            .line_height(px(20.0))
                            .text_color(rgb(p.muted))
                            .child(*line),
                    ),
            );
        }
        rows = rows.child(row);
    }
    div()
        .id(SharedString::from(format!("news-group-{index}")))
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .child(onboarding::enter(
            0,
            &format!("news-{index}"),
            div()
                .pt(px(24.0))
                .flex()
                .flex_col()
                .gap(px(20.0))
                .child(news_title(title, p))
                .child(rows),
        ))
        .into_any_element()
}

/// A small card on the picture.
fn sheet(width: f32, p: &Palette) -> Div {
    widgets::floating(div(), p)
        .w(px(width))
        .max_w_full()
        .rounded(px(16.0))
        .bg(rgb(p.panel))
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
}

fn sheet_line(icon: &'static str, color: u32, text: AnyElement, value: String, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(16.0))
        .text_color(rgb(p.text))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(18.0))
                .text_color(rgb(color)),
        )
        .child(div().flex_1().min_w(px(0.0)).truncate().child(text))
        .child(
            div()
                .flex_none()
                .max_w(px(220.0))
                .truncate()
                .text_color(rgb(p.muted))
                .child(as_is(value)),
        )
}

/// A large button on the picture. It is only drawn.
fn drawn_button(label: &'static str, main: bool, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .flex()
        .justify_center()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .map(|button| {
            if main {
                button.bg(rgb(p.accent)).text_color(rgb(p.accent_text))
            } else {
                button.bg(rgb(p.panel2)).text_color(rgb(p.text))
            }
        })
        .child(label)
}

fn news_picture(app: &LauncherApp, head: &str, p: &Palette) -> Div {
    match head {
        "ViceLauncher on the Mac" => {
            let dots = [0xFF5F57, 0xFEBC2E, 0x28C840]
                .map(|color| div().size(px(12.0)).rounded_full().bg(rgb(color)));
            let mut window =
                sheet(440.0, p).child(div().flex().gap(px(8.0)).mb(px(4.0)).children(dots));
            for name in ["WinMac", "larp-macos", "BareMetalVI"] {
                window = window.child(sheet_line(
                    "icons/check.svg",
                    p.success,
                    as_is(name.to_owned()).into_any_element(),
                    String::new(),
                    p,
                ));
            }
            window
        }
        "A check of your PC" => {
            let rig = &app.ports.rig;
            let size = |gb: i32| {
                if gb > 0 {
                    format!("{gb} GB")
                } else {
                    String::new()
                }
            };
            let ink = widgets::chart_ink(p);
            sheet(480.0, p)
                .child(sheet_line(
                    "icons/monitor.svg",
                    ink,
                    "Graphics card".into_any_element(),
                    rig.gpu_name.trim().to_owned(),
                    p,
                ))
                .child(sheet_line(
                    "icons/cpu.svg",
                    ink,
                    "Video memory".into_any_element(),
                    size(rig.vram_gb),
                    p,
                ))
                .child(sheet_line(
                    "icons/package.svg",
                    ink,
                    "Memory".into_any_element(),
                    size(rig.ram_gb),
                    p,
                ))
        }
        "Pages you arrange yourself" => {
            let shown = layout::current(&app.snapshot.settings, &layout::Target::Play);
            sheet(460.0, p).child(super::layout_editor::sketch(&shown, 220.0, p))
        }
        "Find my best settings" => {
            let mut bars = div()
                .w(px(560.0))
                .max_w_full()
                .flex()
                .items_end()
                .gap(px(12.0));
            for (level, name) in vl_services::quality::LEVELS.into_iter().enumerate() {
                let best = level == 3;
                bars = bars.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .when(best, |bar| {
                            bar.child(
                                svg()
                                    .path("icons/check.svg")
                                    .size(px(20.0))
                                    .text_color(rgb(p.accent)),
                            )
                        })
                        .child(
                            div()
                                .w_full()
                                .h(px(48.0 + 36.0 * level as f32))
                                .rounded(px(10.0))
                                .bg(if best {
                                    rgb(p.accent)
                                } else {
                                    widgets::with_alpha(p.text, 0x24)
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .whitespace_nowrap()
                                .text_size(px(13.0))
                                .when(best, |name| name.font_weight(FontWeight::SEMIBOLD))
                                .text_color(rgb(p.text))
                                .child(name),
                        ),
                );
            }
            bars
        }
        "Setup codes" => sheet(460.0, p).child(
            div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(as_is("VICE1-q7Zk3Vd9sLmA\u{2026}".to_owned())),
                )
                .child(
                    svg()
                        .flex_none()
                        .path("icons/arrow-up-right.svg")
                        .size(px(22.0))
                        .text_color(rgb(p.accent)),
                ),
        ),
        "Do these mods work?" => sheet(420.0, p)
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("Did the mod work?"),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(drawn_button("It works", true, p))
                    .child(drawn_button("It does not work", false, p)),
            ),
        "Go back after a bad update" => {
            let version = |label: &'static str, back: bool| {
                sheet(210.0, p)
                    .items_center()
                    .when(back, |card| card.border_color(rgb(p.accent)))
                    .when(!back, |card| card.opacity(0.6))
                    .child(
                        svg()
                            .path(if back {
                                "icons/check.svg"
                            } else {
                                "icons/win-close.svg"
                            })
                            .size(px(24.0))
                            .text_color(rgb(if back { p.success } else { p.muted })),
                    )
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(label),
                    )
            };
            div()
                .flex()
                .items_center()
                .gap(px(20.0))
                .child(version("Bad update", false))
                .child(
                    div()
                        .text_size(px(24.0))
                        .text_color(rgb(p.text))
                        .child("\u{2192}"),
                )
                .child(version("Version before", true))
        }
        "Frame rates for every port" => {
            let ink = widgets::chart_ink(p);
            let name = |label: &'static str, color: u32| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(13.0))
                    .text_color(rgb(p.text))
                    .child(div().w(px(16.0)).h(px(3.0)).rounded_full().bg(rgb(color)))
                    .child(label)
            };
            sheet(520.0, p)
                .child(
                    div()
                        .flex()
                        .gap(px(24.0))
                        .child(name("Generated frames", p.warn))
                        .child(name("Real frames", ink)),
                )
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(170.0))
                        .child(wave(0.22, p.warn))
                        .child(wave(0.68, ink)),
                )
        }
        // Tequila, one of the ports that were taken down.
        _ => div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .child(super::art::backdrop("tequila", p))
            .child(
                div()
                    .absolute()
                    .left(px(28.0))
                    .bottom(px(24.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(p.text))
                            .child(as_is("Tequila".to_owned())),
                    )
                    .child(widgets::status_chip("Back for a week", Tone::Success, p)),
            ),
    }
}

/// A frame rate over time, around a height from 0 at the top to 1.
fn wave(middle: f32, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let at = |step: usize| {
                let x = step as f32 / 60.0;
                let y = middle + 0.05 * (x * 21.0).sin() + 0.04 * (x * 47.0 + middle).cos();
                point(
                    bounds.left() + bounds.size.width * x,
                    bounds.top() + bounds.size.height * y,
                )
            };
            let mut line = PathBuilder::stroke(px(2.5));
            line.move_to(at(0));
            for step in 1..=60 {
                line.line_to(at(step));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .absolute()
    .size_full()
}
