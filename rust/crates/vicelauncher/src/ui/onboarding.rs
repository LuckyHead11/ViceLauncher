//! First-run onboarding: pure step/pack state plus the GPUI flow rendered inside the main window.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, KeyDownEvent, Role,
    SharedString, Window, div, img, px, relative, rgb, svg,
};
use serde_json::Value;
use vl_core::settings::Settings;
use vl_services::controllers::drivers::DriverStatus;
use vl_services::deps::DepItem;
use vl_services::onboarding::{self, GameFolderCheck, PrivacyAnswer, SetupKind};
use vl_services::pc_check::Check;

use super::actions::{BOARD_SITE, PrimaryAction};
use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::palette::{Palette, THEME_OPTIONS};
use super::widgets::{self, Glow, Tone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingStep {
    Language,
    Welcome,
    Tour,
    Folders,
    Saves,
    Runtime,
    Check,
    Controller,
    Privacy,
    Theme,
    Accessibility,
    Features,
}

impl OnboardingStep {
    pub const ALL: [Self; 12] = [
        Self::Language,
        Self::Welcome,
        Self::Tour,
        Self::Folders,
        Self::Saves,
        Self::Runtime,
        Self::Check,
        Self::Controller,
        Self::Privacy,
        Self::Theme,
        Self::Accessibility,
        Self::Features,
    ];

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|step| *step == self)
            .unwrap_or_default()
    }

    pub fn total(self) -> usize {
        Self::ALL.len()
    }

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub fn previous(self) -> Option<Self> {
        self.index()
            .checked_sub(1)
            .and_then(|index| Self::ALL.get(index).copied())
    }

    /// The name in the list of steps.
    pub fn label(self) -> &'static str {
        match self {
            Self::Language => "Language",
            Self::Welcome => "Welcome",
            Self::Tour => "What is inside",
            Self::Folders => "Your game",
            Self::Saves => "Your saves",
            Self::Runtime => "What ports need",
            Self::Check if vl_services::mac::ON_MAC => "Your Mac",
            Self::Check => "Your PC",
            Self::Controller => "Controller",
            Self::Privacy => "Anonymous stats",
            Self::Theme => "Look",
            Self::Accessibility => "Comfort",
            Self::Features => "Ready",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Language => "Choose your language",
            Self::Welcome => "Welcome to ViceLauncher",
            Self::Tour => "Everything it can do",
            Self::Folders => "Where is your game?",
            Self::Saves => "Carry over your saves",
            Self::Runtime => "What ports need to run",
            Self::Check if vl_services::mac::ON_MAC => "Is your Mac ready?",
            Self::Check => "Is your PC ready?",
            Self::Controller => "Turn on your controller",
            Self::Privacy => "Share how ports run?",
            Self::Theme => "Choose your look",
            Self::Accessibility => "Make it comfortable",
            Self::Features => "You are ready to play",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Language => "You can change it later in Settings, under Appearance.",
            Self::Welcome => {
                "Every port, mod, save and controller in one place. Setup takes about two minutes."
            }
            Self::Tour => "A look around before you start. All of it is ready once setup is done.",
            Self::Folders => {
                "Ports read the game files from your own copy. Nothing in that folder is ever changed."
            }
            Self::Saves => {
                "Played in another launcher or port before? Bring your progress along and go on where you stopped."
            }
            Self::Runtime => {
                "Ticked parts are installed for you. Without the recommended ones some ports do not start."
            }
            Self::Check => {
                "A quick look before you play, so nothing gets in the way later. Nothing is changed or sent."
            }
            Self::Controller => {
                "The launcher keeps looking and connects it by itself. No controller? Just continue."
            }
            Self::Privacy => {
                "It helps everyone pick a port that runs well on their PC. No report is sent unless you say yes."
            }
            Self::Theme => "It changes right away. There is more in Settings later.",
            Self::Accessibility => "Everything here is optional and can be changed at any time.",
            Self::Features => "This is what you chose. You can still change any of it.",
        }
    }

    /// What a page says to someone who already used an older version.
    fn updated_text(self) -> Option<(&'static str, &'static str, &'static str)> {
        Some(match self {
            Self::Welcome => (
                "Welcome",
                "Welcome back",
                "ViceLauncher has been rebuilt from the ground up. Your ports, saves and settings came along. Have a quick look through them, then play.",
            ),
            Self::Tour => (
                "What is new",
                "What is new",
                "The new things come first. What you already knew is still here below.",
            ),
            Self::Folders => (
                "Your folders",
                "Are these still right?",
                "Filled in from your old version. If nothing has moved, just continue.",
            ),
            Self::Runtime => (
                "What ports need",
                "What ports need to run",
                "Anything you already have is left alone. Only missing parts are ticked.",
            ),
            Self::Privacy => (
                "Anonymous stats",
                "Share how ports run?",
                "The answer you gave before is still chosen. Keep it, or pick the other one.",
            ),
            Self::Theme => (
                "Look",
                "Your look came along",
                "The theme you had is chosen. Try another one, it changes right away.",
            ),
            Self::Features => (
                "Ready",
                "You are up to date",
                "Your ports, saves and play time are right where you left them.",
            ),
            Self::Language | Self::Saves | Self::Check | Self::Controller | Self::Accessibility => {
                return None;
            }
        })
    }

    pub fn skip_label(self) -> &'static str {
        match self {
            Self::Saves | Self::Runtime | Self::Controller | Self::Accessibility => "Skip for now",
            _ => "Skip setup",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingField {
    GameFolder,
    PortsFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackKind {
    Dep,
    Driver,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackItem {
    pub kind: PackKind,
    pub id: String,
    pub name: String,
    pub detail: String,
    pub optional: bool,
    pub installed: bool,
    pub installable: bool,
    pub checked: bool,
}

impl PackItem {
    pub fn can_toggle(&self) -> bool {
        !self.installed && self.installable
    }
}

#[derive(Debug, Clone)]
pub struct OnboardingState {
    pub step: OnboardingStep,
    pub step_anim_seq: u64,
    /// 1 for forward, -1 for back, 0 on the first frame.
    pub step_anim_dir: i8,
    pub needs_focus: bool,
    pub game_folder: String,
    pub ports_folder: String,
    pub ports_edited: bool,
    pub active_field: OnboardingField,
    pub cursor: usize,
    pub scan_seq: u64,
    pub scanning: bool,
    pub game_check: GameFolderCheck,
    pub ports_check: Option<Result<String, String>>,
    pub finding: bool,
    pub privacy_answer: Option<PrivacyAnswer>,
    /// Showing what the numbers are for, after a first No. That No is already saved.
    pub privacy_ask: bool,
    privacy_asked: bool,
    pub packs: Vec<PackItem>,
    pub notice: Option<(String, bool)>,
    pub folder_dialog_open: bool,
    /// Coming from an older version, with folders and settings already there.
    pub updated: bool,
    /// Setup was done before: only what is new and the saves page are shown.
    pub news: bool,
    /// The last page of `news`.
    news_end: OnboardingStep,
    /// Which part of the changes is shown on its first page.
    pub(super) news_tab: usize,
    /// The player opened one page by a button.
    pub by_hand: bool,
    /// What the look at this PC found; `None` while it goes on.
    pub checks: Option<Vec<Check>>,
    pub check_seq: u64,
    /// Where setup was left with a skip, which still shows the look at this PC once.
    pub skipped_from: Option<OnboardingStep>,
    pub(super) saves: super::carry_saves::CarryView,
    /// The game and ports folder that were already in use.
    saved_folders: Option<(String, String)>,
}

impl OnboardingState {
    pub fn new(
        local_root: &Path,
        settings: &Settings,
        deps: &[DepItem],
        drivers: &[DriverStatus],
    ) -> Self {
        let game_folder = settings.game_folder().unwrap_or("").trim().to_owned();
        let (ports_folder, ports_edited) = match settings.workspace_root() {
            Some(root) => (root.trim().to_owned(), true),
            None if !game_folder.is_empty() => (
                onboarding::suggest_ports_folder(local_root, &game_folder),
                false,
            ),
            None => (String::new(), false),
        };
        let ports_check = (!ports_folder.is_empty())
            .then(|| onboarding::check_ports_folder(&game_folder, &ports_folder));
        let cursor = game_folder.chars().count();
        let privacy_answer = match settings.raw("shareData").and_then(Value::as_bool) {
            Some(true) => Some(PrivacyAnswer::Share),
            Some(false) => Some(PrivacyAnswer::Refuse),
            None => None,
        };
        let due = onboarding::setup_due(settings);
        let updated = due == Some(SetupKind::Updated);
        let news = due == Some(SetupKind::News);
        let saved_folders = (updated || news).then(|| (game_folder.clone(), ports_folder.clone()));
        let mut state = Self {
            step: if news {
                OnboardingStep::Welcome
            } else {
                OnboardingStep::Language
            },
            step_anim_seq: 0,
            step_anim_dir: 0,
            needs_focus: true,
            game_folder,
            ports_folder,
            ports_edited,
            active_field: OnboardingField::GameFolder,
            cursor,
            scan_seq: 0,
            scanning: false,
            game_check: GameFolderCheck::Empty,
            ports_check,
            finding: false,
            privacy_answer,
            privacy_ask: false,
            privacy_asked: false,
            packs: Vec::new(),
            notice: None,
            folder_dialog_open: false,
            updated,
            news,
            news_tab: 0,
            news_end: if onboarding::knows_saves_page(settings) {
                OnboardingStep::Check
            } else {
                OnboardingStep::Saves
            },
            by_hand: false,
            checks: None,
            check_seq: 0,
            skipped_from: None,
            saves: Default::default(),
            saved_folders,
        };
        state.refresh_packs(deps, drivers);
        state
    }

    pub fn refresh_packs(&mut self, deps: &[DepItem], drivers: &[DriverStatus]) {
        let previous: HashMap<(PackKind, String), bool> = self
            .packs
            .iter()
            .map(|pack| ((pack.kind, pack.id.clone()), pack.checked))
            .collect();
        let mut packs = Vec::with_capacity(deps.len() + drivers.len());

        for dep in deps {
            let installable = !dep.ok && dep.installable;
            let checked = installable
                && previous
                    .get(&(PackKind::Dep, dep.id.clone()))
                    .copied()
                    // Someone without administrator rights cannot finish this one.
                    .unwrap_or_else(|| {
                        let asks = [vl_services::deps::NV_HEAP, vl_services::deps::FRAMES];
                        !asks.contains(&dep.id.as_str()) || vl_platform::is_administrator()
                    });
            packs.push(PackItem {
                kind: PackKind::Dep,
                id: dep.id.clone(),
                name: dep.name.clone(),
                detail: dep.detail.clone(),
                optional: dep.id == vl_services::deps::FRAMES,
                installed: dep.ok,
                installable,
                checked,
            });
        }

        for driver in drivers {
            let installable = !driver.ok && driver.installable;
            let checked = installable
                && previous
                    .get(&(PackKind::Driver, driver.id.to_owned()))
                    .copied()
                    .unwrap_or(false);
            packs.push(PackItem {
                kind: PackKind::Driver,
                id: driver.id.to_owned(),
                name: driver.title.clone(),
                detail: driver.detail.clone(),
                optional: true,
                installed: driver.ok,
                installable,
                checked,
            });
        }

        self.packs = packs;
    }

    pub fn toggle_pack(&mut self, kind: PackKind, id: &str) -> bool {
        let Some(pack) = self
            .packs
            .iter_mut()
            .find(|pack| pack.kind == kind && pack.id == id)
        else {
            return false;
        };
        if !pack.can_toggle() {
            return false;
        }
        pack.checked = !pack.checked;
        true
    }

    pub fn selected_packs(&self) -> Vec<(PackKind, String, String)> {
        self.packs
            .iter()
            .filter(|pack| pack.checked && pack.can_toggle())
            .filter(|pack| matches!(pack.kind, PackKind::Dep | PackKind::Driver))
            .map(|pack| (pack.kind, pack.id.clone(), pack.name.clone()))
            .collect()
    }

    pub fn selected_count(&self) -> usize {
        self.selected_packs().len()
    }

    pub fn label_of(&self, step: OnboardingStep) -> &'static str {
        match step.updated_text() {
            Some((label, ..)) if self.updated => label,
            _ => step.label(),
        }
    }

    pub fn title(&self) -> &'static str {
        if self.privacy_ask {
            return "Your numbers matter to everyone here";
        }
        match self.step.updated_text() {
            Some((_, title, _)) if self.updated => title,
            _ => self.step.title(),
        }
    }

    pub fn subtitle(&self) -> &'static str {
        if self.privacy_ask {
            return "Sharing is off, as you chose. Before you go on, this is what it would be used for.";
        }
        match self.step.updated_text() {
            // Someone who was never asked has no earlier answer to keep.
            Some(_) if self.step == OnboardingStep::Privacy && self.privacy_answer.is_none() => {
                self.step.subtitle()
            }
            Some((.., subtitle)) if self.updated => subtitle,
            _ => self.step.subtitle(),
        }
    }

    /// After a No: shows what sharing is for, once. False when that was already seen.
    pub fn ask_privacy_once(&mut self) -> bool {
        if self.privacy_asked {
            return false;
        }
        self.go_to(OnboardingStep::Privacy, 1);
        self.privacy_asked = true;
        self.privacy_ask = true;
        true
    }

    /// Both folders are the ones the older version used.
    pub fn keeps_folders(&self) -> bool {
        self.saved_folders
            .as_ref()
            .is_some_and(|(game, ports)| *game == self.game_folder && *ports == self.ports_folder)
    }

    fn ports_moved(&self) -> bool {
        self.saved_folders
            .as_ref()
            .is_some_and(|(_, ports)| *ports != self.ports_folder)
    }

    /// Why the folders cannot be used yet. Folders already in use are never refused.
    pub fn folders_problem(&self) -> Option<String> {
        if self.keeps_folders() {
            return None;
        }
        if self.scanning {
            return Some("Checking your game folder…".to_owned());
        }
        if !self.game_check.ready() {
            return Some(
                self.game_check
                    .reason()
                    .unwrap_or("Pick a valid game folder.")
                    .to_owned(),
            );
        }
        match &self.ports_check {
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(error.clone()),
            None => Some("Pick a folder for ports.".to_owned()),
        }
    }

    pub fn has_notice(&self) -> bool {
        self.notice.is_some()
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    pub fn set_folder_text(
        &mut self,
        field: OnboardingField,
        text: &str,
        local_root: &Path,
    ) -> bool {
        self.notice = None;
        match field {
            OnboardingField::GameFolder => {
                self.game_folder = text.to_owned();
                if !self.ports_edited {
                    self.ports_folder = if self.game_folder.trim().is_empty() {
                        String::new()
                    } else {
                        onboarding::suggest_ports_folder(local_root, &self.game_folder)
                    };
                }
                self.refresh_ports_check();
                true
            }
            OnboardingField::PortsFolder => {
                self.ports_folder = text.to_owned();
                self.ports_edited = true;
                self.refresh_ports_check();
                false
            }
        }
    }

    fn refresh_ports_check(&mut self) {
        self.ports_check = (!self.ports_folder.trim().is_empty())
            .then(|| onboarding::check_ports_folder(&self.game_folder, &self.ports_folder));
    }

    pub fn ports_ready(&self) -> bool {
        matches!(self.ports_check, Some(Ok(_)))
    }

    pub fn begin_scan(&mut self) -> u64 {
        self.scan_seq += 1;
        self.scanning = true;
        self.scan_seq
    }

    pub fn finish_scan(&mut self, seq: u64, check: GameFolderCheck) -> bool {
        if seq != self.scan_seq || !self.scanning {
            return false;
        }
        self.scanning = false;
        self.game_check = check;
        true
    }

    /// Nothing but one page, for whoever comes back to it.
    pub fn only(&mut self, step: OnboardingStep) {
        self.news = true;
        self.news_end = step;
        self.by_hand = true;
        self.step = step;
    }

    /// Setup is skipped, but not the look at this PC.
    pub fn skip_to_check(&mut self) {
        self.skipped_from = Some(self.step);
        self.go_to(OnboardingStep::Check, 1);
    }

    /// Continuing from here opens the launcher.
    pub fn at_end(&self) -> bool {
        self.step == OnboardingStep::Features
            || self.skipped_from.is_some()
            || (self.news && self.step == self.news_end)
    }

    pub fn advance(&mut self) -> bool {
        let next = match self.step {
            _ if self.at_end() => None,
            OnboardingStep::Welcome if self.news => Some(OnboardingStep::Check),
            OnboardingStep::Check if self.news => Some(OnboardingStep::Saves),
            step => step.next(),
        };
        let Some(next) = next else {
            return false;
        };
        self.go_to(next, 1);
        true
    }

    /// Returns to a step that is already done.
    pub fn return_to(&mut self, step: OnboardingStep) -> bool {
        if step.index() >= self.step.index() {
            return false;
        }
        self.go_to(step, -1);
        true
    }

    pub fn back(&mut self) -> bool {
        if self.privacy_ask {
            self.go_to(OnboardingStep::Privacy, -1);
            return true;
        }
        if let Some(step) = self.skipped_from.take() {
            self.go_to(step, -1);
            return true;
        }
        let previous = match self.step {
            _ if self.by_hand => None,
            OnboardingStep::Welcome if self.news => None,
            OnboardingStep::Check if self.news => Some(OnboardingStep::Welcome),
            OnboardingStep::Saves if self.news => Some(OnboardingStep::Check),
            step => step.previous(),
        };
        let Some(previous) = previous else {
            return false;
        };
        self.go_to(previous, -1);
        true
    }

    fn go_to(&mut self, next: OnboardingStep, direction: i8) {
        self.step = next;
        self.step_anim_seq += 1;
        self.step_anim_dir = direction;
        self.privacy_ask = false;
        self.notice = None;
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn tab_label_kind(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Dep => "dep",
        PackKind::Driver => "driver",
    }
}

pub(super) fn logo_path(festive: bool) -> &'static str {
    if festive {
        "logo-christmas.png"
    } else {
        "logo.png"
    }
}

const RAIL_WIDTH: f32 = 264.0;
/// Kept free of anything to click, so the window can be moved by it.
pub(super) const DRAG_HEIGHT: f32 = 44.0;
const CONTENT_WIDTH: f32 = 760.0;

/// First-run setup: a welcome page, then one job per page beside a list of the steps.
pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(state) = app.onboarding.as_ref() else {
        return div().into_any_element();
    };
    let reduce = app.snapshot.settings.reduce_motion();
    let festive = vl_services::festive::active(&app.snapshot.settings);
    let welcome = state.step == OnboardingStep::Welcome;
    let language = state.step == OnboardingStep::Language;
    let page = if language {
        language_page(app, state, festive, p, cx)
    } else if welcome && state.news {
        super::carry_saves::news_page(app, festive, p, cx)
    } else if welcome {
        welcome_page(app, state, festive, p, cx)
    } else {
        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .child(step_page(app, state, p, cx, reduce))
            .child(footer(app, state, p, cx))
    };
    let body = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .when(
            !language && !welcome && !state.news && state.skipped_from.is_none(),
            |row| row.child(rail(state, festive, p, cx, reduce)),
        )
        .child(page);
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(p.window))
        .text_color(rgb(p.text))
        .child(widgets::glow(p, Glow::PlayViolet))
        .child(widgets::glow(p, Glow::PlayPink))
        .child(widgets::glow(p, Glow::PlayAmber))
        .child(drag_strip(cx))
        .child(body)
        .when(super::pad::is_in_use(), |root| {
            root.child(app.pad_hint_bar(p))
        })
        .into_any_element()
}

/// The top edge moves the window, as a title bar would.
fn drag_strip(cx: &mut Context<LauncherApp>) -> gpui::Stateful<Div> {
    let strip = div()
        .id("onboarding-drag")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(DRAG_HEIGHT));
    #[cfg(target_os = "windows")]
    {
        let _ = cx;
        strip.window_control_area(gpui::WindowControlArea::Drag)
    }
    #[cfg(not(target_os = "windows"))]
    {
        strip.on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|_, _: &gpui::MouseDownEvent, window, _| window.start_window_move()),
        )
    }
}

pub(super) fn gradient_bar(height: f32, p: &Palette) -> Div {
    div().h(px(height)).child(widgets::gradient_strip_rounded(
        super::palette_extra::extra(p.id).progress,
        90.0,
        height / 2.0,
        false,
        p,
    ))
}

// ------------------------------------------------------------------------------------ rail

/// The language and the welcome come before the list of steps.
const NOT_LISTED: usize = 2;

/// The steps on the left: what is done, where you are and what is still to come.
fn rail(
    state: &OnboardingState,
    festive: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    reduce: bool,
) -> Div {
    let now = state.step.index();
    let mut list = div().flex().flex_col().gap(px(4.0));
    for step in OnboardingStep::ALL.into_iter().skip(NOT_LISTED) {
        list = list.child(rail_step(step, state, p, cx));
    }
    let left = state.step.total() - 1 - now;
    div()
        .flex_none()
        .w(px(RAIL_WIDTH))
        .h_full()
        .flex()
        .flex_col()
        .px(px(16.0))
        .pt(px(24.0))
        .pb(px(24.0))
        .bg(widgets::with_alpha(p.panel, 0xE6))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(8.0))
                .mb(px(24.0))
                .child(img(logo_path(festive)).size(px(32.0)))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(p.text))
                        .child("ViceLauncher"),
                ),
        )
        .child(
            div()
                .id("onboarding-steps")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .child(list),
        )
        .child(
            div()
                .flex_none()
                .px(px(8.0))
                .pt(px(16.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(widgets::meta_text(
                    match left {
                        0 => "Last step".to_owned(),
                        1 => "One more step after this".to_owned(),
                        left => format!("{left} more steps after this"),
                    },
                    p,
                ))
                .child(progress_bar(state, p, reduce)),
        )
}

fn rail_step(
    step: OnboardingStep,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let now = state.step.index();
    let index = step.index();
    let number = (index + 1 - NOT_LISTED).to_string();
    let done = index < now;
    let here = index == now;
    let ink = widgets::chart_ink(p);
    let mark = div()
        .flex_none()
        .size(px(24.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .font_weight(FontWeight::BOLD)
        .map(|mark| {
            if done {
                mark.bg(widgets::with_alpha(ink, 0x2E)).child(
                    svg()
                        .path("icons/check.svg")
                        .size(px(12.0))
                        .text_color(rgb(ink)),
                )
            } else if here {
                mark.bg(rgb(p.accent))
                    .text_color(rgb(p.accent_text))
                    .child(number)
            } else {
                mark.border_1()
                    .border_color(rgb(p.line))
                    .text_color(rgb(p.muted))
                    .child(number)
            }
        });
    let row = div()
        .id(SharedString::from(format!("onboarding-step-{index}")))
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(8.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .when(here, |row| row.bg(widgets::with_alpha(p.accent, 0x1C)))
        .child(mark)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(13.0))
                .font_weight(if here {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if here || done { p.text } else { p.muted }))
                .child(state.label_of(step)),
        );
    if done {
        row.role(Role::Button)
            .aria_label(SharedString::from(format!(
                "Back to {}",
                state.label_of(step)
            )))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(p.panel2)))
            .on_click(cx.listener(move |this, _, _, cx| this.onboarding_return_to(step, cx)))
            .pad_focus_ring(10.0)
            .into_any_element()
    } else {
        row.into_any_element()
    }
}

fn progress_bar(state: &OnboardingState, p: &Palette, reduce: bool) -> Div {
    let last = (state.step.total() - 1).max(1) as f32;
    let at = |index: f32| (index / last).clamp(0.0, 1.0);
    let index = state.step.index() as f32;
    let fraction = at(index);
    let from = at(index - f32::from(state.step_anim_dir));
    let fill = gradient_bar(4.0, p).w(relative(fraction));
    let fill: AnyElement = if !reduce && state.step_anim_seq > 0 && (fraction - from).abs() > 0.001
    {
        fill.with_animation(
            SharedString::from(format!("onboarding-progress-{}", state.step_anim_seq)),
            Animation::new(Duration::from_millis(420))
                .with_easing(ease_out_cubic)
                .with_max_fps(60.0),
            move |el, t| el.w(relative(from + (fraction - from) * t)),
        )
        .into_any_element()
    } else {
        fill.into_any_element()
    };
    div()
        .w_full()
        .h(px(4.0))
        .rounded(px(2.0))
        .overflow_hidden()
        .bg(rgb(p.panel2))
        .child(fill)
}

// ------------------------------------------------------------------------------------ pages

/// One part of a page coming in after the one before it.
pub(super) fn enter(index: usize, id: &str, part: Div) -> AnyElement {
    div()
        .w_full()
        .relative()
        .child(part)
        .with_animation(
            SharedString::from(format!("onboarding-{id}-{index}")),
            widgets::stagger_animation(index),
            |el, t| el.opacity(t).top(px(12.0 * (1.0 - t))),
        )
        .into_any_element()
}

const HIGHLIGHTS: [(&str, &str, &str); 3] = [
    (
        "icons/ports.svg",
        "Every port",
        "Install, update and play with one click. The launcher tells you which one suits your PC.",
    ),
    (
        "icons/save.svg",
        "Your progress",
        "Saves are backed up and can move with you from one port to the next.",
    ),
    (
        "icons/controller.svg",
        "Your controller",
        "PS5, PS4, Xbox, Switch, Steam and other controllers connect by themselves, with every button yours to change.",
    ),
];

const UPDATE_HIGHLIGHTS: [(&str, &str, &str); 3] = [
    (
        "icons/controller.svg",
        "Controllers",
        "PS5, PS4, Xbox, Switch, Steam and other controllers connect by themselves, with every button yours to change.",
    ),
    (
        "icons/save.svg",
        "Saves that travel",
        "Play on in another port where you stopped, and see how far the story is.",
    ),
    (
        "icons/search.svg",
        "Find anything",
        "Ctrl and K jumps to any port, page or setting.",
    ),
];

/// What the older version left behind, so it is clear that nothing was lost.
fn kept_card(app: &LauncherApp, state: &OnboardingState, p: &Palette) -> Div {
    let installed: Vec<&str> = app
        .ports
        .rows
        .iter()
        .filter(|row| row.installed)
        .map(|row| row.name.as_str())
        .collect();
    let ports = match installed.as_slice() {
        [] => "None installed".to_owned(),
        [one] => (*one).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    };
    let played: f64 = app.ports.rows.iter().map(|row| row.playtime_seconds).sum();
    let mut list = card(p).child(widgets::eyebrow("KEPT FROM YOUR OLD VERSION", p));
    for (icon, label, value) in [
        ("icons/folder.svg", "Game", state.game_folder.clone()),
        (
            "icons/package.svg",
            "Ports folder",
            state.ports_folder.clone(),
        ),
        ("icons/ports.svg", "Installed ports", ports),
        (
            "icons/play.svg",
            "Time played",
            if played >= 60.0 {
                vl_services::sessions::duration_text(played)
            } else {
                "Nothing yet".to_owned()
            },
        ),
        (
            "icons/palette.svg",
            "Look",
            theme_name(&app.shell.theme_pref).to_owned(),
        ),
    ] {
        list = list.child(fact_row(icon, label, value, p));
    }
    list
}

fn theme_name(pref: &str) -> &'static str {
    let theme = vl_core::theme::normalize_theme(pref);
    THEME_OPTIONS
        .iter()
        .find(|(id, _)| *id == theme)
        .map_or("System", |(_, name)| *name)
}

fn welcome_page(
    app: &LauncherApp,
    state: &OnboardingState,
    festive: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let hero = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(img(logo_path(festive)).size(px(if state.updated { 72.0 } else { 112.0 })))
        .when(state.updated, |hero| {
            hero.child(
                div()
                    .mt(px(16.0))
                    .px(px(12.0))
                    .py(px(4.0))
                    .rounded_full()
                    .bg(widgets::with_alpha(widgets::chart_ink(p), 0x2A))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(p.text))
                    .child("NEW VERSION"),
            )
        })
        .child(
            div()
                .mt(px(16.0))
                .text_size(px(32.0))
                .line_height(px(40.0))
                .font_weight(FontWeight::BOLD)
                .text_align(gpui::TextAlign::Center)
                .text_color(rgb(p.text))
                .child(state.title()),
        )
        .child(gradient_bar(4.0, p).mt(px(12.0)).w(px(96.0)))
        .child(
            div()
                .mt(px(16.0))
                .max_w(px(660.0))
                .text_size(px(16.0))
                .line_height(px(24.0))
                .text_align(gpui::TextAlign::Center)
                .text_color(rgb(p.muted))
                .child(state.subtitle()),
        );
    let mut points = div().w_full().flex().gap(px(24.0));
    for (icon, head, line) in if state.updated {
        UPDATE_HIGHLIGHTS
    } else {
        HIGHLIGHTS
    } {
        points = points.child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .child(
                    svg()
                        .path(icon)
                        .size(px(24.0))
                        .text_color(rgb(widgets::chart_ink(p))),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(head),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_align(gpui::TextAlign::Center)
                        .text_color(rgb(p.muted))
                        .child(line),
                ),
        );
    }
    let actions = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(app.primary_button_ext(
            "onboarding-get-started",
            if state.updated {
                "See what is new"
            } else {
                "Get started"
            },
            None,
            p,
            16.0,
            24.0,
            12.0,
            Some(220.0),
            PrimaryAction::OnboardingNext,
            cx,
        ))
        .child(
            widgets::ghost_button(
                "onboarding-skip-setup",
                if state.updated {
                    "Not now, ask me next time"
                } else {
                    state.step.skip_label()
                },
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| this.onboarding_skip_setup(cx)))
            .pad_focus(),
        )
        .child(
            widgets::ghost_button("onboarding-welcome-back", "Back", p)
                .on_click(cx.listener(|this, _, _, cx| this.onboarding_back(cx)))
                .pad_focus(),
        );
    let content = div()
        .flex()
        .flex_col()
        .gap(px(if state.updated { 24.0 } else { 40.0 }))
        .child(enter(0, "welcome", hero))
        .when(state.updated, |page| {
            page.child(enter(1, "welcome-kept", kept_card(app, state, p)))
        })
        .child(enter(2, "welcome", points))
        .child(enter(4, "welcome", actions));
    centered_page("onboarding-welcome-scroll", content)
}

/// A page without the list of steps beside it.
fn centered_page(id: &'static str, content: Div) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .pt(px(DRAG_HEIGHT))
        .child(
            div().id(id).size_full().overflow_y_scroll().child(
                div()
                    .min_h_full()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .px(px(24.0))
                    .pt(px(4.0))
                    .pb(px(48.0))
                    .child(content.w_full().max_w(px(CONTENT_WIDTH))),
            ),
        )
}

/// The first question of the setup. The one of the PC is chosen already, when there is one for it.
fn language_page(
    app: &LauncherApp,
    state: &OnboardingState,
    festive: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let current = super::language::index_of(app.snapshot.settings.string("language"));
    let hero = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(img(logo_path(festive)).size(px(72.0)))
        .child(
            div()
                .mt(px(16.0))
                .text_size(px(32.0))
                .line_height(px(40.0))
                .font_weight(FontWeight::BOLD)
                .text_align(gpui::TextAlign::Center)
                .text_color(rgb(p.text))
                .child(state.title()),
        )
        .child(
            div()
                .mt(px(8.0))
                .text_size(px(16.0))
                .line_height(px(22.0))
                .text_align(gpui::TextAlign::Center)
                .text_color(rgb(p.muted))
                .child(state.subtitle()),
        );
    let mut rows = div()
        .w_full()
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(8.0));
    for (index, (code, name, _)) in super::language::LANGUAGES.into_iter().enumerate() {
        let on = index == current;
        rows =
            rows.child(
                div()
                    .id(SharedString::from(format!("onboarding-language-{code}")))
                    .role(Role::Button)
                    .aria_label(name)
                    .cursor_pointer()
                    .w(px(240.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(16.0))
                    .py(px(12.0))
                    .rounded(px(10.0))
                    .bg(rgb(p.panel2))
                    .border_1()
                    .border_color(rgb(if on { p.accent } else { p.line }))
                    .when(!on, |row| {
                        row.hover(|style| style.border_color(rgb(p.muted)))
                    })
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(if on {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(p.text))
                            .child(super::language::as_is(name)),
                    )
                    .child(
                        // Keeps its room, so that nothing moves when another one is picked.
                        svg()
                            .path("icons/check.svg")
                            .size(px(16.0))
                            .text_color(rgb(widgets::chart_ink(p)))
                            .opacity(if on { 1.0 } else { 0.0 }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_setting("language", code.into(), cx)
                    }))
                    .pad_focus(),
            );
    }
    let next = div()
        .w_full()
        .flex()
        .justify_center()
        .child(app.primary_button_ext(
            "onboarding-language-next",
            "Continue",
            None,
            p,
            16.0,
            24.0,
            12.0,
            Some(220.0),
            PrimaryAction::OnboardingNext,
            cx,
        ));
    let content = div()
        .flex()
        .flex_col()
        .gap(px(32.0))
        .child(enter(0, "language", hero))
        .child(enter(1, "language", rows))
        .child(enter(2, "language", next));
    centered_page("onboarding-language-scroll", content)
}

fn step_page(
    app: &LauncherApp,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    reduce: bool,
) -> Div {
    let heading = div()
        .w_full()
        .child(
            div()
                .text_size(px(32.0))
                .line_height(px(40.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(p.text))
                .child(state.title()),
        )
        .child(
            div()
                .mt(px(4.0))
                .max_w(px(720.0))
                .text_size(px(16.0))
                .line_height(px(22.0))
                .text_color(rgb(p.muted))
                .child(state.subtitle()),
        );
    let content = div()
        .w_full()
        .max_w(px(CONTENT_WIDTH))
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(heading)
        .child(step_content(app, state, p, cx));
    div()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .pt(px(DRAG_HEIGHT))
        .flex()
        .flex_col()
        .child(
            div()
                .id(SharedString::from(format!(
                    "onboarding-scroll-{}",
                    state.step.index()
                )))
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .overflow_y_scroll()
                .px(px(40.0))
                .pt(px(12.0))
                .pb(px(24.0))
                // Without the list of steps beside it, the page belongs in the middle.
                .child(
                    div()
                        .w_full()
                        .when(state.news || state.skipped_from.is_some(), |page| {
                            page.max_w(px(CONTENT_WIDTH)).mx_auto()
                        })
                        .child(animated_step(content.into_any_element(), state, reduce)),
                ),
        )
        .child(notice_bar(state, p))
}

fn animated_step(content: AnyElement, state: &OnboardingState, reduce: bool) -> AnyElement {
    let holder = div().w_full().relative().child(content);
    if reduce || state.step_anim_seq == 0 {
        return holder.into_any_element();
    }
    let offset = f32::from(state.step_anim_dir) * 24.0;
    holder
        .with_animation(
            SharedString::from(format!("onboarding-step-in-{}", state.step_anim_seq)),
            Animation::new(Duration::from_millis(260))
                .with_easing(ease_out_cubic)
                .with_max_fps(60.0),
            move |el, t| el.left(px((1.0 - t) * offset)).opacity(t),
        )
        .into_any_element()
}

fn step_content(
    app: &LauncherApp,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    match state.step {
        OnboardingStep::Language | OnboardingStep::Welcome => div().into_any_element(),
        OnboardingStep::Tour => super::onboarding_tour::render(state.updated, p),
        OnboardingStep::Folders => folders_step(state, p, cx),
        OnboardingStep::Saves => super::carry_saves::step(state, p, cx),
        OnboardingStep::Runtime => runtime_step(app, state, p, cx),
        OnboardingStep::Check => super::pc_check::step(app, state, p, cx),
        OnboardingStep::Controller => controller_step(app, p, cx),
        OnboardingStep::Privacy if state.privacy_ask => privacy_ask_step(p, cx),
        OnboardingStep::Privacy => privacy_step(state, p, cx),
        OnboardingStep::Theme => theme_step(app, p, cx),
        OnboardingStep::Accessibility => accessibility_step(app, p, cx),
        OnboardingStep::Features => ready_step(app, state, p, cx),
    }
}

/// The controller that is connected, moving along with the real one, or how to connect one.
fn controller_step(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let view = &app.controllers_view;
    let auto = app.snapshot.settings.boolean("controllerAutoPair", true);
    let page = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .children(super::pages::controllers::pair_banner(view, auto, p, cx));
    let note = view.note.trim();
    let page = page.when(!note.is_empty(), |page| {
        page.child(status_line(
            "icons/alert.svg",
            Tone::Warning,
            note.to_owned(),
            p,
        ))
    });
    let card = card(p).items_center();
    let Some(device) = view.devices.first() else {
        return page
            .child(
                card.child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Looking for controllers"),
                )
                .child(
                    div()
                        .w(px(240.0))
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .overflow_hidden()
                        .bg(rgb(p.panel2))
                        .child(widgets::indeterminate_progress_bar(
                            SharedString::from("onboarding-controller-search"),
                            super::palette_extra::extra(p.id).progress,
                            p,
                        )),
                )
                .child(widgets::meta_text(
                    "Plug it in, or put it in pairing mode:",
                    p,
                ))
                .child(super::pages::controllers::pair_steps(p)),
            )
            .into_any_element();
    };
    page.child(
        card.child(super::controller_diagram::controller_diagram_sized(
            device.kind,
            &device.state,
            420.0,
            p,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    svg()
                        .path("icons/check.svg")
                        .size(px(16.0))
                        .text_color(rgb(p.success)),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(format!("{} is connected", device.name)),
                ),
        )
        .child(widgets::meta_text(
            "Move the sticks to see it follow. You can change every button in the Input tab.",
            p,
        )),
    )
    .into_any_element()
}

pub(super) fn card(p: &Palette) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .p(px(24.0))
        .rounded(px(16.0))
        .bg(rgb(p.play_card))
        .map(|card| widgets::raised(card, p))
}

fn fact_row(icon: &'static str, label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(16.0))
                .text_color(rgb(widgets::chart_ink(p))),
        )
        .child(
            div()
                .flex_none()
                .w(px(120.0))
                .text_size(px(13.0))
                .text_color(rgb(p.muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(value),
        )
}

fn summary_row(
    icon: &'static str,
    label: &'static str,
    value: String,
    step: OnboardingStep,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    fact_row(icon, label, value, p).child(
        widgets::ghost_button_sized(
            SharedString::from(format!("onboarding-change-{}", step.index())),
            "Change",
            p,
            13.0,
            12.0,
            4.0,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.onboarding_return_to(step, cx)))
        .pad_focus(),
    )
}

const FIRST_STEPS: [(&str, &str, &str); 3] = [
    (
        "icons/star.svg",
        "Pick a port",
        "Ports shows what fits your PC best. Install it and press Play.",
    ),
    (
        "icons/save.svg",
        "Bring your progress",
        "Open Saves on a port to copy saves you already have.",
    ),
    (
        "icons/search.svg",
        "Find anything",
        "Press Ctrl+K and type a port, a setting or something to do.",
    ),
];

fn ready_step(
    app: &LauncherApp,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let theme = theme_name(&app.shell.theme_pref);
    let or_missing = |text: &str| {
        if text.trim().is_empty() {
            "Not chosen yet".to_owned()
        } else {
            text.to_owned()
        }
    };
    let controller = app
        .controllers_view
        .devices
        .first()
        .map_or_else(|| "None yet".to_owned(), |device| device.name.clone());
    let chosen = card(p)
        .child(summary_row(
            "icons/folder.svg",
            "Game",
            or_missing(&state.game_folder),
            OnboardingStep::Folders,
            p,
            cx,
        ))
        .child(summary_row(
            "icons/controller.svg",
            "Controller",
            controller,
            OnboardingStep::Controller,
            p,
            cx,
        ))
        .child(summary_row(
            "icons/chart.svg",
            "Anonymous stats",
            if state.privacy_answer == Some(PrivacyAnswer::Share) {
                "Shared".to_owned()
            } else {
                "Not shared".to_owned()
            },
            OnboardingStep::Privacy,
            p,
            cx,
        ))
        .child(summary_row(
            "icons/palette.svg",
            "Look",
            theme.to_owned(),
            OnboardingStep::Theme,
            p,
            cx,
        ));
    let mut next = div().w_full().flex().gap(px(24.0));
    for (icon, head, line) in FIRST_STEPS {
        next = next.child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    svg()
                        .path(icon)
                        .size(px(16.0))
                        .text_color(rgb(widgets::chart_ink(p))),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(head),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(rgb(p.muted))
                        .child(line),
                ),
        );
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(chosen)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(widgets::eyebrow("GOOD FIRST STEPS", p))
                .child(next),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn path_field(
    id: &'static str,
    value: &str,
    placeholder: &str,
    active: bool,
    cursor: usize,
    field: OnboardingField,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let color = if value.is_empty() { p.muted } else { p.text };
    let reduce_motion = cx.reduce_motion();
    let body = if active {
        if value.is_empty() {
            div()
                .flex()
                .items_center()
                .child(widgets::blinking_caret(
                    SharedString::from(format!("{id}-caret")),
                    13.0,
                    p,
                    reduce_motion,
                ))
                .child(
                    div()
                        .ml(px(4.0))
                        .text_color(rgb(p.muted))
                        .child(placeholder.to_owned()),
                )
        } else {
            widgets::single_line_with_caret(
                SharedString::from(format!("{id}-text")),
                value,
                cursor,
                true,
                11.5,
                70,
                p,
                reduce_motion,
            )
        }
    } else if value.is_empty() {
        div().text_color(rgb(p.muted)).child(placeholder.to_owned())
    } else {
        div()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(value.to_owned())
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(match field {
            OnboardingField::GameFolder => "Game folder path",
            OnboardingField::PortsFolder => "Ports folder path",
        })
        .flex_1()
        .min_w(px(0.0))
        .h(px(36.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(12.0))
        .rounded(px(10.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(rgb(if active { p.accent } else { p.line }))
        .cursor_text()
        .hover(|style| style.border_color(rgb(p.muted)))
        .child(
            svg()
                .path("icons/folder.svg")
                .size(px(14.0))
                .text_color(rgb(if active { p.accent } else { p.muted })),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .font_family(super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(color))
                .child(body),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.onboarding_focus_field(field, cx)))
        .pad_focus_ring(10.0)
}

pub(super) fn status_line(
    icon: &'static str,
    tone: Tone,
    text: impl Into<SharedString>,
    p: &Palette,
) -> Div {
    let color = widgets::tone_color(tone, p);
    let text_color = if tone == Tone::Neutral {
        p.muted
    } else {
        color
    };
    let icon_el: AnyElement = if icon.is_empty() {
        div().into_any_element()
    } else {
        svg()
            .path(icon)
            .size(px(13.0))
            .flex_none()
            .mt(px(1.0))
            .text_color(rgb(color))
            .into_any_element()
    };
    div()
        .flex()
        .items_start()
        .gap(px(8.0))
        .child(icon_el)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(rgb(text_color))
                .whitespace_normal()
                .child(text.into()),
        )
}

fn game_status_line(state: &OnboardingState, p: &Palette) -> Div {
    if state.finding {
        return div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(84.0))
                    .h(px(3.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(rgb(p.panel2))
                    .child(widgets::indeterminate_progress_bar(
                        SharedString::from("onboarding-finding"),
                        super::palette_extra::extra(p.id).progress,
                        p,
                    )),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child("Looking for GTA VI…"),
            );
    }
    if state.scanning {
        return div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(84.0))
                    .h(px(3.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(rgb(p.panel2))
                    .child(widgets::indeterminate_progress_bar(
                        SharedString::from("onboarding-scanning"),
                        super::palette_extra::extra(p.id).progress,
                        p,
                    )),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(p.muted))
                    .child("Checking game files…"),
            );
    }
    if state.keeps_folders()
        && let Some(reason) = state.game_check.reason()
        && state.game_check != GameFolderCheck::Empty
    {
        return status_line(
            "icons/alert.svg",
            Tone::Warning,
            format!("{reason} You can continue and connect that drive later."),
            p,
        );
    }
    match &state.game_check {
        GameFolderCheck::Empty => status_line("", Tone::Neutral, "Choose your GTA VI folder.", p),
        GameFolderCheck::Missing | GameFolderCheck::NotAFolder | GameFolderCheck::Root => {
            status_line(
                "icons/alert.svg",
                Tone::Danger,
                state
                    .game_check
                    .reason()
                    .unwrap_or("Pick a valid game folder."),
                p,
            )
        }
        GameFolderCheck::Ready(scan) => {
            if scan.looks_like_game() {
                status_line("icons/check.svg", Tone::Success, scan.summary(), p)
            } else {
                status_line(
                    "icons/alert.svg",
                    Tone::Warning,
                    format!(
                        "{} You can continue, but installs need the real game folder.",
                        scan.summary()
                    ),
                    p,
                )
            }
        }
    }
}

fn ports_status_line(state: &OnboardingState, p: &Palette) -> Div {
    if state.ports_folder.trim().is_empty() {
        let text = if state.game_folder.trim().is_empty() {
            "Suggested after you pick your game."
        } else {
            "Suggested beside your game."
        };
        return status_line("", Tone::Neutral, text, p);
    }
    if state.keeps_folders() {
        return status_line(
            "icons/check.svg",
            Tone::Success,
            "The folder you already use. Your installed ports stay in it.",
            p,
        );
    }
    match &state.ports_check {
        Some(Ok(_)) if state.ports_moved() => status_line(
            "icons/alert.svg",
            Tone::Warning,
            "A new folder. Ports you already installed stay in the old one and will not show here.",
            p,
        ),
        Some(Ok(message)) => status_line("icons/check.svg", Tone::Success, message.clone(), p),
        Some(Err(error)) => status_line("icons/alert.svg", Tone::Danger, error.clone(), p),
        None => status_line("", Tone::Neutral, "Pick a folder for ports.", p),
    }
}

fn folder_block_shell(
    label: &'static str,
    about: &'static str,
    row: Div,
    status: Div,
    p: &Palette,
) -> Div {
    card(p)
        .child(
            div()
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(label),
                )
                .child(widgets::meta_text(about, p)),
        )
        .child(row)
        .child(status)
}

fn folders_step(state: &OnboardingState, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let game_active = state.active_field == OnboardingField::GameFolder;
    let game_buttons = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .child(
            widgets::secondary_button_sized(
                "onboarding-find-it",
                if state.finding {
                    "Looking…"
                } else {
                    "Find game"
                },
                p,
                11.5,
                10.0,
                5.0,
            )
            .on_click(cx.listener(|this, _, _, cx| this.onboarding_find_game(cx)))
            .pad_focus(),
        )
        .child(
            widgets::secondary_button_sized(
                "onboarding-browse-game",
                "Browse…",
                p,
                11.5,
                10.0,
                5.0,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.onboarding_browse_folder(OnboardingField::GameFolder, cx);
            }))
            .pad_focus(),
        );
    let game_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(path_field(
            "onboarding-game-field",
            &state.game_folder,
            "Choose your GTA VI folder…",
            game_active,
            state.cursor,
            OnboardingField::GameFolder,
            p,
            cx,
        ))
        .child(game_buttons);
    let game_block = folder_block_shell(
        "GTA VI folder",
        "Where you installed the game. Find game looks in the usual places for you.",
        game_row,
        game_status_line(state, p),
        p,
    );

    let ports_active = state.active_field == OnboardingField::PortsFolder;
    let ports_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(path_field(
            "onboarding-ports-field",
            &state.ports_folder,
            "Choose where ports install…",
            ports_active,
            state.cursor,
            OnboardingField::PortsFolder,
            p,
            cx,
        ))
        .child(
            widgets::secondary_button_sized(
                "onboarding-browse-ports",
                "Browse…",
                p,
                11.5,
                10.0,
                5.0,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.onboarding_browse_folder(OnboardingField::PortsFolder, cx);
            }))
            .pad_focus(),
        );
    let ports_block = folder_block_shell(
        "Ports folder",
        "Where new ports go. A folder beside the game is suggested.",
        ports_row,
        ports_status_line(state, p),
        p,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(game_block)
        .child(ports_block)
        .into_any_element()
}

fn privacy_bullet(icon: &'static str, tone: Tone, text: &'static str, p: &Palette) -> Div {
    let color = widgets::tone_color(tone, p);
    div()
        .flex()
        .items_start()
        .gap(px(8.0))
        .child(
            svg()
                .path(icon)
                .size(px(13.0))
                .flex_none()
                .mt(px(1.0))
                .text_color(rgb(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(rgb(p.text))
                .whitespace_normal()
                .child(text),
        )
}

/// One of the two answers, with what it means.
fn privacy_choice(
    id: &'static str,
    head: &'static str,
    list: [(&'static str, &'static str); 3],
    answer: PrivacyAnswer,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    let on = state.privacy_answer == Some(answer);
    let mut points = div().flex().flex_col().gap(px(8.0));
    for (icon, text) in list {
        points = points.child(privacy_bullet(icon, Tone::Neutral, text, p));
    }
    card(p)
        .id(id)
        .role(Role::Button)
        .aria_label(head)
        .cursor_pointer()
        .flex_1()
        .min_w(px(0.0))
        .border_2()
        .border_color(rgb(if on { p.accent } else { p.line }))
        .when(!on, |card| {
            card.hover(|style| style.border_color(rgb(p.muted)))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(head),
                )
                .when(on, |row| {
                    row.child(
                        svg()
                            .flex_none()
                            .path("icons/check.svg")
                            .size(px(16.0))
                            .text_color(rgb(p.accent)),
                    )
                }),
        )
        .child(points)
        .on_click(cx.listener(move |this, _, _, cx| match answer {
            PrivacyAnswer::Share => this.onboarding_share(cx),
            _ => this.onboarding_refuse(cx),
        }))
        .pad_focus_ring(16.0)
}

/// What the shared numbers do for other players, and why they cannot be turned against anyone.
fn privacy_ask_step(p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let column = |head: &'static str, points: [(&'static str, &'static str, &'static str); 3]| {
        let mut list = card(p)
            .flex_1()
            .min_w(px(0.0))
            .child(widgets::eyebrow(head, p));
        for (icon, title, line) in points {
            list = list.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.0))
                    .child(
                        svg()
                            .flex_none()
                            .path(icon)
                            .size(px(16.0))
                            .mt(px(2.0))
                            .text_color(rgb(widgets::chart_ink(p))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child(title),
                            )
                            .child(widgets::meta_text(line, p)),
                    ),
            );
        }
        list
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(12.0))
                .child(column(
                    "WHY IT HELPS",
                    [
                        (
                            "icons/cpu.svg",
                            "Players with a PC like yours",
                            "They can see which port runs well before they install it.",
                        ),
                        (
                            "icons/wrench.svg",
                            "The people who make ports",
                            "They can see which cards and systems their port is played on.",
                        ),
                        (
                            "icons/chart.svg",
                            "Every PC counts",
                            "The fewer people have your parts, the more your numbers help.",
                        ),
                    ],
                ))
                .child(column(
                    "WHY IT IS SAFE",
                    [
                        (
                            "icons/eye.svg",
                            "Nobody knows it is you",
                            "It goes under a random number. No name, account or IP address is kept.",
                        ),
                        (
                            "icons/folder.svg",
                            "Your files stay yours",
                            "Your saves, game folder and logs are never sent.",
                        ),
                        (
                            "icons/sliders.svg",
                            "You can stop any time",
                            "One switch in Settings turns it off again.",
                        ),
                    ],
                )),
        )
        .child(
            card(p).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child("It is all public on the Vice Board"),
                            )
                            .child(widgets::meta_text(
                                "Anyone can look at the results there, you too, whether you share or not.",
                                p,
                            )),
                    )
                    .child(
                        widgets::secondary_button("onboarding-open-board", "Open the Vice Board", p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.onboarding_open_link(BOARD_SITE.to_owned(), cx);
                            }))
                            .pad_focus(),
                    )
                    .child(
                        widgets::ghost_button("onboarding-privacy-page", "Read the details", p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.onboarding_open_link(format!("{BOARD_SITE}privacy.html"), cx);
                            }))
                            .pad_focus(),
                    ),
            ),
        )
        .child(widgets::meta_text(
            "Either answer is fine. Everything in the launcher works the same.",
            p,
        ))
        .into_any_element()
}

fn privacy_step(state: &OnboardingState, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(12.0))
                .child(privacy_choice(
                    "onboarding-share",
                    "Yes, share anonymously",
                    [
                        ("icons/cpu.svg", "Your PC's parts and how fast the port ran"),
                        ("icons/ports.svg", "Which port, and how far it got"),
                        (
                            "icons/monitor.svg",
                            if vl_services::mac::ON_MAC {
                                "That you play on a Mac"
                            } else {
                                "Your Linux version or Steam Deck, if you use one"
                            },
                        ),
                    ],
                    PrivacyAnswer::Share,
                    state,
                    p,
                    cx,
                ))
                .child(privacy_choice(
                    "onboarding-no-thanks",
                    "No, keep it to myself",
                    [
                        ("icons/eye.svg", "No reports about how ports run"),
                        ("icons/check.svg", "Everything in the launcher still works"),
                        ("icons/sliders.svg", "You can change this in Settings"),
                    ],
                    PrivacyAnswer::Refuse,
                    state,
                    p,
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    widgets::meta_text(
                        "Never shared, whatever you choose: your name, account, IP address, game folder, saves and logs.",
                        p,
                    )
                    .flex_1()
                    .min_w(px(0.0)),
                )
                .child(
                    widgets::ghost_button("onboarding-privacy-page", "Read the details", p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_open_link(format!("{BOARD_SITE}privacy.html"), cx);
                        }))
                        .pad_focus(),
                ),
        )
        .into_any_element()
}

fn theme_step(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let current = vl_core::theme::normalize_theme(&app.shell.theme_pref);
    let system_dark = app.last_system_dark.get();
    let mut cards = div().flex().flex_wrap().gap(px(8.0));
    for (id, name) in THEME_OPTIONS {
        cards = cards.child(super::pages::settings::theme_card(
            id,
            name,
            current == id,
            system_dark,
            183.0,
            p,
            cx,
        ));
    }
    cards.into_any_element()
}

fn accessibility_toggle_row(
    key: &'static str,
    label: &'static str,
    detail: &'static str,
    on: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(format!("onboarding-access-{key}")))
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(p.line))
        .hover(|style| style.border_color(rgb(p.muted)))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(label),
                )
                .child(
                    div()
                        .mt(px(1.0))
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(rgb(p.muted))
                        .whitespace_normal()
                        .child(detail),
                ),
        )
        .child(widgets::switch(
            SharedString::from(format!("onboarding-switch-{key}")),
            on,
            p,
        ))
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_setting(key, cx)))
        .pad_focus()
}

fn accessibility_card(title: &'static str, rows: Vec<AnyElement>, p: &Palette) -> Div {
    let mut body = div().flex().flex_col().gap(px(8.0));
    for row in rows {
        body = body.child(row);
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(12.0))
        .rounded(px(16.0))
        .bg(rgb(p.play_card))
        .map(|card| widgets::raised(card, p))
        .child(widgets::eyebrow(title, p))
        .child(body)
}

fn accessibility_step(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let settings = &app.snapshot.settings;
    let motion = accessibility_card(
        "MOTION",
        vec![
            accessibility_toggle_row(
                "reduceMotion",
                "Reduce motion",
                "Turn off transitions and decorative motion.",
                settings.reduce_motion(),
                p,
                cx,
            )
            .into_any_element(),
        ],
        p,
    );
    let vision = accessibility_card(
        "VISION",
        vec![
            accessibility_toggle_row(
                "highContrast",
                "High contrast",
                "Stronger borders and secondary text.",
                settings.boolean("highContrast", false),
                p,
                cx,
            )
            .into_any_element(),
            accessibility_toggle_row(
                "colorBlindStatus",
                "Colour-blind friendly status colours",
                "Blue, orange and yellow instead of green and red.",
                settings.boolean("colorBlindStatus", false),
                p,
                cx,
            )
            .into_any_element(),
            accessibility_toggle_row(
                "boldText",
                "Bold text",
                "Use a heavier text weight.",
                settings.boolean("boldText", false),
                p,
                cx,
            )
            .into_any_element(),
            accessibility_toggle_row(
                "reduceEffects",
                "Reduce background effects",
                "Hide the colourful background washes.",
                settings.boolean("reduceEffects", false),
                p,
                cx,
            )
            .into_any_element(),
        ],
        p,
    );
    div()
        .flex()
        .items_start()
        .gap(px(8.0))
        .child(div().flex_1().min_w(px(0.0)).child(motion))
        .child(div().flex_1().min_w(px(0.0)).child(vision))
        .into_any_element()
}

fn pack_control(pack: &PackItem, p: &Palette) -> AnyElement {
    if pack.installed {
        return div()
            .flex_none()
            .size(px(18.0))
            .rounded(px(99.0))
            .bg(widgets::with_alpha(p.success, 0x24))
            .border_1()
            .border_color(widgets::with_alpha(p.success, 0x66))
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .path("icons/check.svg")
                    .size(px(11.0))
                    .text_color(rgb(p.success)),
            )
            .into_any_element();
    }
    if pack.can_toggle() {
        let mut box_el = div()
            .flex_none()
            .size(px(18.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(if pack.checked {
                rgb(p.accent)
            } else {
                rgb(p.line)
            })
            .bg(if pack.checked {
                rgb(p.accent)
            } else {
                gpui::rgba(0x00000000)
            })
            .flex()
            .items_center()
            .justify_center();
        if pack.checked {
            box_el = box_el.child(
                svg()
                    .path("icons/check.svg")
                    .size(px(12.0))
                    .text_color(rgb(p.accent_text)),
            );
        }
        return box_el.into_any_element();
    }
    // Nothing to tick here, so it must not look like a box.
    svg()
        .path("icons/alert.svg")
        .flex_none()
        .size(px(18.0))
        .text_color(rgb(p.warn))
        .into_any_element()
}

fn pack_row(
    pack: &PackItem,
    can_toggle: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let kind = pack.kind;
    let id_for_click = pack.id.clone();
    let border = if pack.checked {
        widgets::with_alpha(p.accent, 0x88)
    } else {
        rgb(p.line)
    };
    let mut name_row = div().flex().items_center().gap(px(8.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(pack.name.clone()),
    );
    if pack.optional {
        name_row = name_row.child(widgets::status_chip("Optional", Tone::Neutral, p));
    }
    let mut row = div()
        .id(SharedString::from(format!(
            "onboarding-pack-{}-{}",
            tab_label_kind(pack.kind),
            pack.id
        )))
        .role(Role::Button)
        .aria_label(format!(
            "{} {}",
            pack.name,
            if !can_toggle {
                "missing"
            } else if pack.checked {
                "selected"
            } else {
                "not selected"
            }
        ))
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(rgb(p.play_card))
        .border_1()
        .border_color(border)
        .child(pack_control(pack, p))
        .child(
            div().flex_1().min_w(px(0.0)).child(name_row).child(
                div()
                    .mt(px(4.0))
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(rgb(p.muted))
                    .whitespace_normal()
                    .child(pack.detail.clone()),
            ),
        );
    if pack.installed {
        row = row.child(widgets::status_chip("Installed", Tone::Success, p));
    } else if !pack.installable {
        row = row.child(widgets::status_chip("Missing", Tone::Warning, p));
    }
    if can_toggle {
        row = row
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(p.muted)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.tasks.contains_key("onboarding-packs") {
                    return;
                }
                if let Some(state) = this.onboarding.as_mut() {
                    state.clear_notice();
                    if state.toggle_pack(kind, &id_for_click) {
                        cx.notify();
                    }
                }
            }))
            .pad_focus();
    }
    row.into_any_element()
}

fn task_progress_card(app: &LauncherApp, task_name: &str, p: &Palette) -> Option<Div> {
    let task = app.tasks.get(task_name)?;
    let stops = super::palette_extra::extra(p.id).progress;
    let bar = widgets::progress_track(
        SharedString::from(format!("onboarding-task-{task_name}")),
        task.percent,
        4.0,
        stops,
        p,
    );
    let pct = task
        .percent
        .map(|percent| format!("{percent:.0}%"))
        .unwrap_or_else(|| "Working…".to_owned());
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0))
            .mb(px(8.0))
            .rounded(px(10.0))
            .bg(widgets::with_alpha(p.accent, 0x16))
            .border_1()
            .border_color(widgets::with_alpha(p.accent, 0x66))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(task.label.clone()),
                    )
                    .child(
                        div()
                            .font_family(super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(p.accent))
                            .child(pct),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(rgb(p.panel2))
                    .child(bar),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(rgb(p.muted))
                    .whitespace_normal()
                    .child(task.detail.clone()),
            ),
    )
}

fn runtime_step(
    app: &LauncherApp,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let busy = app.tasks.contains_key("onboarding-packs");
    let mut col = div().flex().flex_col();
    if let Some(progress) = task_progress_card(app, "onboarding-packs", p) {
        col = col.child(progress);
    }
    let recommended: Vec<&PackItem> = state
        .packs
        .iter()
        .filter(|pack| !pack.optional && !pack.installed)
        .collect();
    let optional: Vec<&PackItem> = state
        .packs
        .iter()
        .filter(|pack| pack.optional && !pack.installed && pack.can_toggle())
        .collect();
    if recommended.is_empty() && optional.is_empty() {
        return col
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .py(px(16.0))
                    .child(
                        svg()
                            .path("icons/check.svg")
                            .size(px(16.0))
                            .text_color(rgb(p.success)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(p.muted))
                            .child("Everything needed is already installed."),
                    ),
            )
            .into_any_element();
    }
    if !recommended.is_empty() {
        col = col.child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("RECOMMENDED"),
        );
        let mut stack = div().flex().flex_col().gap(px(8.0)).mt(px(4.0));
        for pack in recommended {
            stack = stack.child(pack_row(pack, !busy && pack.can_toggle(), p, cx));
        }
        col = col.child(stack);
    }
    if !optional.is_empty() {
        col = col.child(
            div()
                .mt(px(12.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("OPTIONAL"),
        );
        let mut stack = div().flex().flex_col().gap(px(8.0)).mt(px(4.0));
        for pack in optional {
            stack = stack.child(pack_row(pack, !busy && pack.can_toggle(), p, cx));
        }
        col = col.child(stack);
    }
    col.into_any_element()
}

fn notice_bar(state: &OnboardingState, p: &Palette) -> Div {
    let Some((message, ok)) = &state.notice else {
        return div();
    };
    let color = if *ok { p.success } else { p.danger };
    div()
        .mx(px(24.0))
        .mb(px(8.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(widgets::with_alpha(color, 0x16))
        .border_1()
        .border_color(widgets::with_alpha(color, 0x55))
        .flex()
        .items_start()
        .gap(px(8.0))
        .child(
            svg()
                .path(if *ok {
                    "icons/check.svg"
                } else {
                    "icons/alert.svg"
                })
                .size(px(14.0))
                .flex_none()
                .text_color(rgb(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(rgb(if *ok { p.text } else { p.danger }))
                .whitespace_normal()
                .child(message.clone()),
        )
}

fn disabled_action(label: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px(px(16.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(rgb(p.panel2))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.muted))
        .opacity(0.75)
        .child(label.into())
}

fn footer(
    app: &LauncherApp,
    state: &OnboardingState,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let step = state.step;
    let busy = app.tasks.contains_key("onboarding-packs");
    let packs = state.selected_count();
    let install = step == OnboardingStep::Runtime && packs > 0;
    let saves = match step {
        OnboardingStep::Saves => state.saves.ports().len(),
        _ => 0,
    };
    // Only a step with something to leave out offers to skip it.
    let skip = match step {
        OnboardingStep::Runtime if install && !busy => Some(true),
        OnboardingStep::Saves if saves > 0 && !state.saves.busy => Some(true),
        OnboardingStep::Folders if !state.updated => Some(false),
        _ => None,
    };
    let (id, label, action) = match step {
        OnboardingStep::Features => (
            "onboarding-enter",
            "Open ViceLauncher".to_owned(),
            PrimaryAction::OnboardingEnter,
        ),
        OnboardingStep::Privacy if state.privacy_ask => (
            "onboarding-share-after-all",
            "Share anonymously".to_owned(),
            PrimaryAction::OnboardingShare,
        ),
        OnboardingStep::Check if state.skipped_from.is_some() => (
            "onboarding-next",
            "Open ViceLauncher".to_owned(),
            PrimaryAction::OnboardingNext,
        ),
        _ if install => (
            "onboarding-install",
            format!("Install {packs} selected"),
            PrimaryAction::OnboardingInstall,
        ),
        _ if saves > 0 => (
            "onboarding-carry",
            format!("Copy to {}", vl_core::count_text(saves, "port")),
            PrimaryAction::CarrySaves,
        ),
        _ => (
            "onboarding-next",
            match (state.by_hand, state.news) {
                (true, _) => "Done",
                (_, true) if state.at_end() => "Open ViceLauncher",
                _ => "Continue",
            }
            .to_owned(),
            PrimaryAction::OnboardingNext,
        ),
    };
    // The answer itself moves on, so there is nothing to continue with before it is given.
    let waiting = step == OnboardingStep::Privacy && state.privacy_answer.is_none();
    let next = if busy && step == OnboardingStep::Runtime {
        disabled_action("Installing\u{2026}", p).into_any_element()
    } else if step == OnboardingStep::Saves && state.saves.busy {
        disabled_action("Working\u{2026}", p).into_any_element()
    } else if step == OnboardingStep::Check && state.checks.is_none() {
        disabled_action("Checking your PC\u{2026}", p).into_any_element()
    } else if waiting {
        disabled_action("Choose one to continue", p).into_any_element()
    } else {
        app.primary_button_ext(id, label, None, p, 13.0, 24.0, 8.0, Some(160.0), action, cx)
    };
    div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(40.0))
        .py(px(16.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .bg(widgets::with_alpha(p.panel, 0xB0))
        .child(
            widgets::ghost_button("onboarding-back", "Back", p)
                .on_click(cx.listener(|this, _, _, cx| this.onboarding_back(cx)))
                .pad_focus(),
        )
        .child(div().flex_1())
        .when(state.privacy_ask, |row| {
            row.child(
                widgets::secondary_button("onboarding-stay-off", "No, keep it off", p)
                    .on_click(cx.listener(|this, _, _, cx| this.onboarding_refuse(cx)))
                    .pad_focus(),
            )
        })
        .when_some(skip, |row, only_step| {
            row.child(
                widgets::ghost_button("onboarding-skip", step.skip_label(), p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if only_step {
                            this.onboarding_advance(cx);
                        } else {
                            this.onboarding_skip_setup(cx);
                        }
                    }))
                    .pad_focus(),
            )
        })
        .child(next)
}

impl LauncherApp {
    pub(super) fn onboarding_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.onboarding.as_ref() else {
            return;
        };
        let step = state.step;
        let active_field = state.active_field;
        let answered = matches!(
            state.privacy_answer,
            Some(PrivacyAnswer::Share) | Some(PrivacyAnswer::Refuse)
        );
        let asking = state.privacy_ask;
        let selected = state.selected_count();
        let key = event.keystroke.key.as_str();
        let ctrl = super::app::shortcut_key(&event.keystroke.modifiers);
        let alt = super::app::alt_blocks(&event.keystroke.modifiers);

        match key {
            "escape" => {
                self.onboarding_back(cx);
            }
            "enter" => match step {
                OnboardingStep::Language
                | OnboardingStep::Welcome
                | OnboardingStep::Tour
                | OnboardingStep::Folders
                | OnboardingStep::Check
                | OnboardingStep::Controller
                | OnboardingStep::Theme
                | OnboardingStep::Accessibility => self.onboarding_advance(cx),
                // Someone who just said No must press a button of their own choice.
                OnboardingStep::Privacy if answered && !asking => self.onboarding_advance(cx),
                OnboardingStep::Runtime
                    if !self.tasks.contains_key("onboarding-packs") && selected == 0 =>
                {
                    self.onboarding_advance(cx);
                }
                OnboardingStep::Saves if state.saves.ports().is_empty() => {
                    self.onboarding_advance(cx);
                }
                OnboardingStep::Features => self.onboarding_enter(cx),
                _ => {}
            },
            "tab" if step == OnboardingStep::Folders => {
                let next = if active_field == OnboardingField::GameFolder {
                    OnboardingField::PortsFolder
                } else {
                    OnboardingField::GameFolder
                };
                self.onboarding_set_active_field(next, cx);
            }
            "backspace" | "delete" | "left" | "right" | "home" | "end"
                if step == OnboardingStep::Folders =>
            {
                self.onboarding_edit_key(key, cx);
            }
            "v" if ctrl && step == OnboardingStep::Folders => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let single_line: String = text
                        .chars()
                        .filter(|ch| *ch != '\r' && *ch != '\n')
                        .collect();
                    self.onboarding_insert_text(&single_line, cx);
                }
            }
            _ if step == OnboardingStep::Folders && !ctrl && !alt => {
                let typed = event
                    .keystroke
                    .key_char
                    .as_deref()
                    .or_else(|| (key == "space").then_some(" "))
                    .or_else(|| (key.chars().count() == 1).then_some(key));
                if let Some(text) = typed {
                    self.onboarding_insert_text(text, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn onboarding_focus_field(
        &mut self,
        field: OnboardingField,
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self.onboarding.as_mut() {
            state.active_field = field;
            state.cursor = match field {
                OnboardingField::GameFolder => state.game_folder.chars().count(),
                OnboardingField::PortsFolder => state.ports_folder.chars().count(),
            };
        }
        cx.notify();
    }

    fn onboarding_set_active_field(&mut self, field: OnboardingField, cx: &mut Context<Self>) {
        self.onboarding_focus_field(field, cx);
    }

    fn onboarding_edit_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_ref() else {
            return;
        };
        let field = state.active_field;
        let mut chars: Vec<char> = match field {
            OnboardingField::GameFolder => state.game_folder.chars().collect(),
            OnboardingField::PortsFolder => state.ports_folder.chars().collect(),
        };
        let mut cursor = state.cursor.min(chars.len());
        let mut changed = false;
        match key {
            "backspace" if cursor > 0 => {
                chars.remove(cursor - 1);
                cursor -= 1;
                changed = true;
            }
            "delete" if cursor < chars.len() => {
                chars.remove(cursor);
                changed = true;
            }
            "left" => cursor = cursor.saturating_sub(1),
            "right" => cursor = (cursor + 1).min(chars.len()),
            "home" => cursor = 0,
            "end" => cursor = chars.len(),
            _ => {}
        }
        if changed {
            let text: String = chars.into_iter().collect();
            self.onboarding_apply_folder_cursor(field, &text, Some(cursor), cx);
        } else if let Some(state) = self.onboarding.as_mut() {
            state.cursor = cursor;
            cx.notify();
        }
    }

    fn onboarding_insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_ref() else {
            return;
        };
        let field = state.active_field;
        let mut chars: Vec<char> = match field {
            OnboardingField::GameFolder => state.game_folder.chars().collect(),
            OnboardingField::PortsFolder => state.ports_folder.chars().collect(),
        };
        let cursor = state.cursor.min(chars.len());
        let inserted: Vec<char> = text.chars().filter(|ch| !ch.is_control()).collect();
        let count = inserted.len();
        for (offset, ch) in inserted.into_iter().enumerate() {
            chars.insert(cursor + offset, ch);
        }
        let text: String = chars.into_iter().collect();
        self.onboarding_apply_folder_cursor(field, &text, Some(cursor + count), cx);
    }

    pub(super) fn onboarding_browse_folder(
        &mut self,
        field: OnboardingField,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.onboarding.as_ref() else {
            return;
        };
        // A synchronous native dialog blocks inside a GPUI input handler while the event pump
        // tries to borrow App again on its timer, panicking with "RefCell already borrowed".
        // Open the folder picker asynchronously on rfd's own thread and apply the result in a
        // queued GPUI update once its borrow has been released.
        if state.folder_dialog_open {
            return;
        }
        let start = match field {
            OnboardingField::GameFolder => state.game_folder.clone(),
            OnboardingField::PortsFolder => state.ports_folder.clone(),
        };
        let start = {
            let text = start.trim();
            if text.is_empty() {
                None
            } else {
                let path = std::path::PathBuf::from(text);
                path.is_dir().then_some(path)
            }
        };
        let title = match field {
            OnboardingField::GameFolder => {
                "Select the folder that holds your GTA VI install. It is only ever read."
            }
            OnboardingField::PortsFolder => "Select the folder where ports should install.",
        }
        .to_owned();
        if let Some(state) = self.onboarding.as_mut() {
            state.folder_dialog_open = true;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut dialog = rfd::AsyncFileDialog::new().set_title(super::language::say(&title));
            if let Some(path) = start.as_deref() {
                dialog = dialog.set_directory(path);
            }
            let picked = dialog
                .pick_folder()
                .await
                .map(|handle| handle.path().to_path_buf());
            let _ = this.update(cx, |app, cx| {
                if let Some(state) = app.onboarding.as_mut() {
                    state.folder_dialog_open = false;
                }
                if let Some(path) = picked {
                    let text = path.to_string_lossy().into_owned();
                    app.onboarding_apply_folder(field, &text, true, cx);
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn onboarding_apply_folder(
        &mut self,
        field: OnboardingField,
        text: &str,
        cursor_at_end: bool,
        cx: &mut Context<Self>,
    ) {
        let cursor = cursor_at_end.then(|| text.chars().count());
        self.onboarding_apply_folder_cursor(field, text, cursor, cx);
    }

    fn onboarding_apply_folder_cursor(
        &mut self,
        field: OnboardingField,
        text: &str,
        cursor: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let local_root = self.snapshot.local_root.clone();
        let mut scan_request = None;
        if let Some(state) = self.onboarding.as_mut() {
            state.active_field = field;
            let should_scan = state.set_folder_text(field, text, &local_root);
            if let Some(cursor) = cursor {
                state.cursor = cursor;
            }
            if should_scan {
                if onboarding::clean_folder_input(&state.game_folder).is_empty() {
                    state.scan_seq += 1;
                    state.scanning = false;
                    state.game_check = GameFolderCheck::Empty;
                } else {
                    let seq = state.begin_scan();
                    scan_request = Some((seq, state.game_folder.clone()));
                }
            }
        }
        if let Some((seq, folder)) = scan_request {
            self.spawn_onboarding_scan(seq, folder, cx);
        }
        cx.notify();
    }

    fn spawn_onboarding_scan(&self, seq: u64, folder: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(320))
                .await;
            let still_wanted = this
                .update(cx, |app, _| {
                    app.onboarding
                        .as_ref()
                        .is_some_and(|state| state.scanning && state.scan_seq == seq)
                })
                .unwrap_or(false);
            if !still_wanted {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { onboarding::check_game_folder(&folder) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(state) = app.onboarding.as_mut()
                    && state.finish_scan(seq, result)
                {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Looks at the game folder that came along from an older version.
    pub(super) fn onboarding_check_saved(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_mut().filter(|state| state.updated) else {
            return;
        };
        let seq = state.begin_scan();
        let folder = state.game_folder.clone();
        self.spawn_onboarding_scan(seq, folder, cx);
    }

    pub(super) fn onboarding_find_game(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_mut() else {
            return;
        };
        if state.finding {
            return;
        }
        state.finding = true;
        state.clear_notice();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { onboarding::find_game_folder(Duration::from_secs(20)) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(state) = app.onboarding.as_mut() {
                    state.finding = false;
                }
                if let Some(folder) = found {
                    app.onboarding_apply_folder(OnboardingField::GameFolder, &folder, true, cx);
                } else if let Some(state) = app.onboarding.as_mut() {
                    state.notice = Some((
                        "Could not find GTA VI automatically. Use Browse to point at the folder."
                            .to_owned(),
                        false,
                    ));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn onboarding_advance(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_ref() else {
            return;
        };
        let step = state.step;
        match step {
            OnboardingStep::Folders => {
                if let Some(problem) = state.folders_problem() {
                    self.onboarding_notice(problem, false, cx);
                    return;
                }
            }
            OnboardingStep::Privacy => {
                if !matches!(
                    state.privacy_answer,
                    Some(PrivacyAnswer::Share) | Some(PrivacyAnswer::Refuse)
                ) {
                    self.onboarding_notice("Choose one of the two first.", false, cx);
                    return;
                }
            }
            OnboardingStep::Saves if state.saves.busy => {
                self.onboarding_notice("Wait until the saves are done.", false, cx);
                return;
            }
            OnboardingStep::Check if state.checks.is_none() => {
                self.onboarding_notice("Still looking at your PC. This takes a moment.", false, cx);
                return;
            }
            OnboardingStep::Runtime if self.tasks.contains_key("onboarding-packs") => {
                self.onboarding_notice(
                    "Still installing the selected packs. Wait for them to finish.",
                    false,
                    cx,
                );
                return;
            }
            _ => {}
        }
        let (at_end, skipped) = (state.at_end(), state.skipped_from.is_some());
        if step == OnboardingStep::Check {
            self.pc_check_seen();
        }
        if skipped {
            self.onboarding_skip_setup(cx);
            return;
        }
        if at_end {
            self.onboarding_enter(cx);
            return;
        }
        let moved = self
            .onboarding
            .as_mut()
            .is_some_and(OnboardingState::advance);
        if moved {
            super::pad::reset_focus();
            self.start_pc_check(cx);
        }
        cx.notify();
    }

    pub(super) fn onboarding_return_to(&mut self, step: OnboardingStep, cx: &mut Context<Self>) {
        if self
            .onboarding
            .as_mut()
            .is_some_and(|state| state.return_to(step))
        {
            super::pad::reset_focus();
            self.start_pc_check(cx);
            cx.notify();
        }
    }

    pub(super) fn onboarding_back(&mut self, cx: &mut Context<Self>) {
        if self
            .onboarding
            .as_ref()
            .is_some_and(|state| state.by_hand && !state.saves.busy)
        {
            self.onboarding_enter(cx);
            return;
        }
        if self.onboarding.as_mut().is_some_and(OnboardingState::back) {
            super::pad::reset_focus();
            self.start_pc_check(cx);
            cx.notify();
        }
    }

    pub(super) fn onboarding_notice(
        &mut self,
        message: impl Into<String>,
        ok: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self.onboarding.as_mut() {
            state.notice = Some((message.into(), ok));
            cx.notify();
        }
    }

    fn finish_privacy(&mut self, answer: PrivacyAnswer, cx: &mut Context<Self>) {
        let local_root = self.snapshot.local_root.clone();
        match onboarding::record_privacy(&local_root, answer) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                let moved = if let Some(state) = self.onboarding.as_mut() {
                    state.privacy_answer = Some(answer);
                    state.clear_notice();
                    answer == PrivacyAnswer::Refuse && state.ask_privacy_once() || state.advance()
                } else {
                    false
                };
                if moved {
                    super::pad::reset_focus();
                }
                self.sync_settings_state();
                cx.notify();
            }
            Err(error) => {
                self.onboarding_notice(format!("Could not save that choice: {error}"), false, cx);
            }
        }
    }

    pub(super) fn onboarding_share(&mut self, cx: &mut Context<Self>) {
        self.finish_privacy(PrivacyAnswer::Share, cx);
    }

    pub(super) fn onboarding_refuse(&mut self, cx: &mut Context<Self>) {
        self.finish_privacy(PrivacyAnswer::Refuse, cx);
    }

    pub(super) fn onboarding_open_link(&mut self, url: String, cx: &mut Context<Self>) {
        if let Err(error) = vl_platform::open_url(&url) {
            self.show_info("Could not open the link", error);
        }
        cx.notify();
    }

    pub(super) fn onboarding_install_packs(&mut self, cx: &mut Context<Self>) {
        if self.tasks.contains_key("onboarding-packs") {
            return;
        }
        let selected = self
            .onboarding
            .as_ref()
            .map(OnboardingState::selected_packs)
            .unwrap_or_default();
        if selected.is_empty() {
            return;
        }
        if selected
            .iter()
            .any(|(_, id, _)| id == vl_services::deps::NV_HEAP)
        {
            self.nv_heap_asked(true);
        }
        if let Some(state) = self.onboarding.as_mut() {
            state.clear_notice();
        }
        cx.notify();
        self.start_task(
            "onboarding-packs",
            "Setting up runtime packs",
            None,
            vl_services::progress::RefreshKind::None,
            cx,
            move |reporter| {
                let total = selected.len();
                let mut done = 0usize;
                let mut errors = Vec::new();
                for (index, (kind, id, name)) in selected.into_iter().enumerate() {
                    reporter.progress(
                        Some(index as f64 / total as f64 * 100.0),
                        format!("Installing {name}…"),
                    );
                    let result = match kind {
                        PackKind::Dep => vl_services::deps::install(&id, reporter),
                        PackKind::Driver => {
                            vl_services::controllers::drivers::install(&id, reporter)
                        }
                    };
                    match result {
                        Ok(_) => done += 1,
                        Err(error) => errors.push(format!(
                            "{name}: {}",
                            error.lines().next().unwrap_or("install failed").trim()
                        )),
                    }
                }
                reporter.progress(Some(100.0), "Checking what was installed…".to_owned());
                if errors.is_empty() {
                    Ok(format!(
                        "Installed {done} of {total} selected pack{}.",
                        if total == 1 { "" } else { "s" }
                    ))
                } else {
                    Err(format!(
                        "{done} of {total} selected packs installed. {}",
                        errors.join(" ")
                    ))
                }
            },
        );
    }

    pub(super) fn onboarding_skip_setup(&mut self, cx: &mut Context<Self>) {
        if self.tasks.contains_key("onboarding-packs") {
            self.onboarding_notice(
                "Still installing the selected packs. Wait for them to finish or use Back.",
                false,
                cx,
            );
            return;
        }
        let seen = self
            .snapshot
            .settings
            .boolean(vl_services::pc_check::SEEN, false);
        let Some(state) = self.onboarding.as_mut() else {
            return;
        };
        if !seen {
            state.skip_to_check();
            super::pad::reset_focus();
            self.start_pc_check(cx);
            cx.notify();
            return;
        }
        // Skipping never writes folder choices: the next launch asks again until setup is finished.
        let message = if state.updated {
            "Your ports and settings work as before. This comes back the next time you open ViceLauncher."
        } else {
            "Setup skipped. It comes back the next time you open ViceLauncher."
        };
        self.leave_onboarding(None, message.to_owned(), true, cx);
    }

    pub(super) fn onboarding_enter(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.onboarding.as_ref() else {
            return;
        };
        if state.by_hand {
            self.onboarding = None;
            super::pad::reset_focus();
            self.reload_settings_and_all();
            cx.notify();
            return;
        }
        if let Some(problem) = state.folders_problem() {
            self.onboarding_notice(problem, false, cx);
            return;
        }
        let local_root = self.snapshot.local_root.clone();
        let saved = if state.keeps_folders() {
            onboarding::keep_folders(&local_root)
        } else {
            onboarding::save_folders(&local_root, &state.game_folder, &state.ports_folder)
        };
        let message = if state.updated || state.news {
            "Welcome back. Everything is where you left it."
        } else {
            "You're all set. Welcome to ViceLauncher."
        };
        match saved {
            Ok(settings) => self.leave_onboarding(Some(settings), message.to_owned(), true, cx),
            Err(error) => self.onboarding_notice(error, false, cx),
        }
    }

    fn leave_onboarding(
        &mut self,
        settings: Option<Settings>,
        message: String,
        ok: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = settings {
            self.snapshot.settings = settings;
        }
        // Unticked in setup is a no; the start would ask again.
        if self.onboarding.as_ref().is_some_and(|state| {
            state.packs.iter().any(|pack| {
                pack.id == vl_services::deps::NV_HEAP && pack.can_toggle() && !pack.checked
            })
        }) {
            self.nv_heap_asked(true);
        }
        self.onboarding = None;
        super::pad::reset_focus();
        self.primary_hover = None;
        self.primary_pressed = None;
        self.primary_motion.borrow_mut().clear();
        self.shell = super::state::ShellState::initial(&self.snapshot.settings);
        // The next frame starts the background work, which also checks the runtime packs.
        self.started_background = false;
        self.reload_settings_and_all();
        self.reload_tools();
        self.reload_controllers();
        super::pad::reset_focus();
        self.set_status(message, ok, cx);
    }
}
