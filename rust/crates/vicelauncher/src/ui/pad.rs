//! Gamepad navigation for the whole launcher: spatial focus ring, synthetic clicks,
//! back/escape and scrolling. Every clickable element adds `.pad_focus()` so it is
//! measured during paint and can be reached with a controller.

use super::palette::Palette;
use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, ScrollDelta, ScrollEvent, ScrollSource, Stateful, TouchPhase, Window, canvas,
    div, point, px,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use vl_core::controller::{ControllerKind, InputId, PadState};
use vl_services::controllers::ControllersSnapshot;
use vl_services::controllers::demo::DEMO_ID;

const FIRST_REPEAT: Duration = Duration::from_millis(350);
const REPEAT: Duration = Duration::from_millis(110);
/// The right stick pushed all the way scrolls this far in a second.
const SCROLL_SPEED: f32 = 1700.0;
/// Mouse movement up to this many pixels is not taken for a hand on the mouse.
const MOUSE_SLACK: f32 = 4.0;
/// How long a new page or dialog ignores the select button.
const SETTLE: Duration = Duration::from_millis(300);
/// How long to wait for the main button after a port was chosen.
const JUMP_TIME: Duration = Duration::from_millis(600);
/// Room left around a target that is scrolled into view.
const REVEAL_ROOM: f32 = 16.0;
/// The header with the tabs; a page starts below it.
const HEADER: f32 = 64.0;
const SETUP_STEPS: f32 = 264.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PadRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PadRect {
    pub(crate) fn from_bounds(bounds: Bounds<Pixels>) -> Self {
        Self {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            w: f32::from(bounds.size.width),
            h: f32::from(bounds.size.height),
        }
    }

    pub(crate) fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    fn intersect(&self, other: &Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 1.0 && h > 1.0).then_some(Self { x, y, w, h })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PadOutput {
    Click {
        x: f32,
        y: f32,
    },
    /// Moves the content under the point; positive `dy` shows what is further down.
    Scroll {
        dy: f32,
        x: f32,
        y: f32,
    },
    Back,
    Finish,
    PrevTab,
    NextTab,
    /// The triggers: the page before or after this one in a side menu, or a screenful.
    Section {
        next: bool,
        x: f32,
        y: f32,
    },
    Settings,
    FocusChanged,
}

#[derive(Default)]
struct NavState {
    // Fresh each render/paint cycle.
    scope: u64,
    next_index: usize,
    target_count: usize,
    bounds: HashMap<usize, PadRect>,
    /// The part of the window each target may paint in, such as its scrolling list.
    clips: HashMap<usize, PadRect>,
    /// The main action of the page, such as Play or Continue.
    main: Option<usize>,
    ids: HashMap<usize, ElementId>,
    accent: u32,
    viewport: (f32, f32),
    modal: bool,
    collecting: bool,
    /// An open drop-down takes the whole controller until it closes.
    menu: bool,
    /// False when "controllerUiNavigation" is off: the pad never drives the launcher UI.
    ui_disabled: bool,
    /// True while a launched port owns the controller: the engine still feeds the game, but the
    /// pad never moves focus or clicks the launcher.
    game_active: bool,
    // Persisted between frames.
    focus: Option<usize>,
    /// The focused element itself: its number changes when a list above it does.
    focus_id: Option<ElementId>,
    /// Where the focus was painted last, to land next to it when it goes away.
    last_rect: Option<PadRect>,
    /// The page, dialog or menu on screen, and where the focus was left in each.
    place: String,
    places: HashMap<String, ElementId>,
    /// What the select button pressed last, until the focus moves on. When the press changes the
    /// page and the same thing is still there, the focus stays on it.
    pressed: Option<ElementId>,
    /// Where the focus was left on this page, for when what was pressed is not on it.
    left_at: Option<ElementId>,
    /// How often each name was used this frame: rows may share one, and must stay apart.
    seen: HashMap<ElementId, usize>,
    high_contrast: bool,
    /// When the page or dialog on screen came up. A press meant for the one before must not land
    /// on whatever has taken its place.
    place_since: Option<Instant>,
    /// Set after a port was chosen: the focus goes to the main button until this time.
    main_until: Option<Instant>,
    /// What B returns to after such a jump.
    came_from: Option<ElementId>,
    mouse_at: Option<(f32, f32)>,
    in_use: bool,
    previous_buttons: u32,
    capture_prev: u32,
    held_dir: Option<Direction>,
    dir_repeat_at: Option<Instant>,
    scrolled_at: Option<Instant>,
    /// The page follows the focus until the stick scrolls away from it.
    follow: bool,
    /// Triggers held down, so one pull counts once.
    triggers: (bool, bool),
    /// The focused target being scrolled into view, where it was, and tries without movement.
    reveal: Option<(usize, f32, u8)>,
}

/// Scroll attempts that may leave a target where it is before the pad stops asking.
const REVEAL_TRIES: u8 = 4;

impl NavState {
    /// Where a target may show: its scrolling area cut to the window.
    fn clip(&self, index: usize) -> PadRect {
        let window = PadRect {
            x: 0.0,
            y: 0.0,
            w: self.viewport.0,
            h: self.viewport.1,
        };
        self.clips
            .get(&index)
            .and_then(|clip| clip.intersect(&window))
            .unwrap_or(window)
    }

    fn focus_on(&mut self, index: usize) {
        self.focus = Some(index);
        self.follow = true;
        self.pressed = None;
        self.left_at = None;
        self.focus_id = self.ids.get(&index).cloned();
        self.last_rect = self.bounds.get(&index).copied();
        if let Some(id) = &self.focus_id {
            self.places.insert(self.place.clone(), id.clone());
        }
    }

    fn drop_focus(&mut self) {
        self.focus = None;
        self.focus_id = None;
        self.last_rect = None;
        self.pressed = None;
        self.left_at = None;
    }

    /// Lets go of everything held, so nothing repeats when the pad is back in charge.
    fn release(&mut self) {
        self.held_dir = None;
        self.dir_repeat_at = None;
        self.scrolled_at = None;
        self.triggers = (true, true);
    }

    /// True when some of the target can be seen, so the person can follow the focus to it.
    fn visible(&self, index: usize) -> bool {
        self.bounds
            .get(&index)
            .is_some_and(|rect| rect.intersect(&self.clip(index)).is_some())
    }

    /// The point a wheel turn should land on: the list that holds the focus, or the page.
    fn scroll_point(&self) -> (f32, f32) {
        self.focus
            .filter(|index| self.bounds.contains_key(index))
            .map_or((self.viewport.0 * 0.5, self.viewport.1 * 0.5), |index| {
                self.clip(index).center()
            })
    }
}

thread_local! {
    static NAV: RefCell<NavState> = RefCell::new(NavState::default());
    static DISPATCHING: Cell<bool> = const { Cell::new(false) };
}

/// Starts a render frame. Called once at the top of the launcher's render. `place` names what is
/// on screen, so each page and dialog keeps its own focus. When a modal overlay or a menu is open
/// only its own clickables become navigation targets.
pub(crate) fn begin_frame(
    p: &Palette,
    modal: bool,
    menu: bool,
    place: String,
    high_contrast: bool,
) {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.high_contrast = high_contrast;
        state.seen.clear();
        state.scope = state.scope.wrapping_add(1);
        state.next_index = 0;
        state.target_count = 0;
        state.bounds.clear();
        state.clips.clear();
        state.ids.clear();
        state.main = None;
        state.accent = p.accent;
        state.collecting = !modal && !menu;
        state.modal = modal;
        state.menu = menu;
        if state.place != place {
            let left = std::mem::replace(&mut state.place, place);
            if let Some(id) = state.focus_id.take() {
                state.places.insert(left, id);
            }
            state.place_since = Some(Instant::now());
            state.main_until = None;
            state.came_from = None;
            state.focus = None;
            state.last_rect = None;
            // After a No to sharing, nothing may stay chosen from the question before.
            let pressed = state
                .pressed
                .clone()
                .filter(|_| !state.place.ends_with(" ask"));
            let left_at = state.places.get(&state.place).cloned();
            state.focus_id = pressed.or_else(|| left_at.clone());
            state.left_at = left_at;
        } else if state.focus_id.is_some() {
            // Found again by its id while the page is built.
            state.focus = None;
        }
    });
}

/// Builds something that is only to be looked at: nothing in it can be chosen with a controller.
pub(crate) fn without_targets<T>(build: impl FnOnce() -> T) -> T {
    let before = NAV.with(|nav| std::mem::replace(&mut nav.borrow_mut().collecting, false));
    let built = build();
    NAV.with(|nav| nav.borrow_mut().collecting = before);
    built
}

/// Called right before a modal overlay is rendered so its controls become the only targets.
pub(crate) fn collect_modal_targets() {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.collecting = !state.menu;
    });
}

pub(crate) fn set_viewport(width: f32, height: f32) {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.viewport = (width, height);
    });
}

pub(crate) fn is_in_use() -> bool {
    NAV.with(|nav| {
        let state = nav.borrow();
        state.in_use && !state.ui_disabled && !state.game_active
    })
}

/// True when the page on screen marked its main action.
pub(crate) fn has_main() -> bool {
    NAV.with(|nav| nav.borrow().main.is_some())
}

/// Freezes launcher UI input while a game is launching or running, while keeping the controller
/// engine (remaps, virtual pad, mouse control) feeding the game. Baselines the current pad state
/// so a button held through the launch or during play never fires when the launcher returns.
pub(crate) fn set_game_active(active: bool, snapshot: &ControllersSnapshot) -> bool {
    let raw_buttons = merged_pad(snapshot).map(|pad| pad.buttons).unwrap_or(0);
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        let transitioned = state.game_active != active;
        state.game_active = active;
        // Called on every tick: without a game the baseline must stay as it is, or no button
        // press would ever count as new.
        if transitioned || active {
            state.capture_prev = raw_buttons;
            state.previous_buttons = raw_buttons;
            // The focus itself is kept, so it is still there after the game.
            state.in_use = false;
            state.release();
        }
        transitioned
    })
}

/// Enables or disables gamepad control of the launcher UI itself.
/// Controller input still works for games, remapping, mouse control and the live diagram.
pub(crate) fn set_enabled(enabled: bool) {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.ui_disabled = !enabled;
        if !enabled {
            state.in_use = false;
            state.drop_focus();
            state.release();
            state.previous_buttons = 0;
        }
    });
}

/// Hides the controller focus ring once the mouse really moves.
pub(crate) fn mark_mouse(position: gpui::Point<Pixels>) {
    if DISPATCHING.with(Cell::get) {
        return;
    }
    let now = (f32::from(position.x), f32::from(position.y));
    // The system repeats the position of a mouse nobody touches whenever the page under it
    // changes, and a desk shakes. Neither may take the focus away from the controller.
    let moved = NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        let Some((x, y)) = state.mouse_at else {
            state.mouse_at = Some(now);
            return false;
        };
        let far = (now.0 - x).hypot(now.1 - y) > MOUSE_SLACK;
        if far || !state.in_use {
            state.mouse_at = Some(now);
        }
        far
    });
    if moved {
        mark_user_input();
    }
}

/// The name of the focused element while a controller is in use.
pub(crate) fn focused_id() -> Option<String> {
    NAV.with(|nav| {
        let state = nav.borrow();
        if !state.in_use || state.ui_disabled || state.game_active {
            return None;
        }
        state.focus_id.as_ref().map(ToString::to_string)
    })
}

/// Moves the focus to the main button of the page once it is on screen.
pub(crate) fn go_to_main() {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.main_until = Some(Instant::now() + JUMP_TIME);
        state.came_from = state.focus_id.clone();
    });
}

/// Mouse/keyboard input hides the controller focus ring until the pad moves again.
pub(crate) fn mark_user_input() {
    if DISPATCHING.with(Cell::get) {
        return;
    }
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.in_use = false;
        state.release();
    });
}

/// Forgets the focus of the dialog on screen, so what comes after it starts on its own button.
/// A page keeps its focus: whatever changes on it, the person is still where they pressed.
pub(crate) fn reset_focus() {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        if state.modal || state.menu {
            state.drop_focus();
        }
    });
}

/// The buttons in the hint bar, named as they are printed on the controller in use.
pub(crate) struct Glyphs {
    pub select: &'static str,
    pub back: &'static str,
    pub main: &'static str,
    pub done: &'static str,
    pub tabs: &'static str,
    pub sections: &'static str,
    pub settings: &'static str,
}

pub(crate) fn glyphs(kind: ControllerKind) -> Glyphs {
    match kind {
        ControllerKind::Ps5 | ControllerKind::Ps4 => Glyphs {
            select: "Cross",
            back: "Circle",
            main: "Square",
            done: "Triangle",
            tabs: "L1 / R1",
            sections: "L2 / R2",
            settings: "Options",
        },
        ControllerKind::Steam => Glyphs {
            select: "A",
            back: "B",
            main: "X",
            done: "Y",
            tabs: "L1 / R1",
            sections: "L2 / R2",
            settings: "Menu",
        },
        ControllerKind::Steam2015 => Glyphs {
            settings: "Start",
            ..glyphs(ControllerKind::Xbox)
        },
        kind if kind.is_switch() => Glyphs {
            select: "A",
            back: "B",
            main: "X",
            done: "Y",
            tabs: "L / R",
            sections: "ZL / ZR",
            settings: "+",
        },
        _ => Glyphs {
            select: "A",
            back: "B",
            main: "X",
            done: "Y",
            tabs: "LB / RB",
            sections: "LT / RT",
            settings: "Menu",
        },
    }
}

fn record_bounds(scope: u64, index: usize, bounds: PadRect, clip: PadRect) {
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        if state.scope == scope {
            state.bounds.insert(index, bounds);
            state.clips.insert(index, clip);
            if state.focus == Some(index) {
                state.last_rect = Some(bounds);
            }
        }
    });
}

/// High-contrast inner hairline so the ring stays visible on accent-coloured buttons.
fn ring_inner(accent: u32) -> u32 {
    let r = ((accent >> 16) & 0xFF) as f32;
    let g = ((accent >> 8) & 0xFF) as f32;
    let b = (accent & 0xFF) as f32;
    let luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    if luminance > 0.62 { 0x111316 } else { 0xFFFFFF }
}

/// Extension for clickable elements: registers the element for pad focus, records its
/// painted bounds and draws the focus ring while the controller is being used.
pub(crate) trait PadFocusExt {
    fn pad_focus(self) -> Self;
    /// Like `pad_focus`, using the element's own corner radius for the ring.
    fn pad_focus_ring(self, radius: f32) -> Self;
    /// Like `pad_focus`, for the choices of an open menu.
    fn pad_menu_focus(self) -> Self;
    /// Like `pad_focus`, for the main action of a page or dialog.
    fn pad_main(self) -> Self;
}

impl PadFocusExt for Stateful<Div> {
    fn pad_focus(self) -> Self {
        self.pad_focus_radius(8.0, Part::Normal)
    }

    fn pad_menu_focus(self) -> Self {
        self.pad_focus_radius(6.0, Part::Menu)
    }

    fn pad_main(self) -> Self {
        self.pad_focus_radius(10.0, Part::Main)
    }

    fn pad_focus_ring(self, radius: f32) -> Self {
        self.pad_focus_radius(radius, Part::Normal)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Normal,
    Menu,
    Main,
}

trait PadFocusRadius {
    fn pad_focus_radius(self, radius: f32, part: Part) -> Self;
}

impl PadFocusRadius for Stateful<Div> {
    fn pad_focus_radius(mut self, radius: f32, part: Part) -> Self {
        let id = self.interactivity().element_id.clone();
        let target = NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            if !state.collecting && !(state.menu && part == Part::Menu) {
                return None;
            }
            let index = state.next_index;
            state.next_index += 1;
            state.target_count = state.next_index;
            if part == Part::Main && state.main.is_none() {
                state.main = Some(index);
            }
            if let Some(id) = id {
                let before = state.seen.entry(id.clone()).or_default();
                *before += 1;
                let id = match *before {
                    1 => id,
                    count => ElementId::from(gpui::SharedString::from(format!("{id}#{count}"))),
                };
                if state.focus.is_none() && state.focus_id.as_ref() == Some(&id) {
                    state.focus = Some(index);
                }
                state.ids.insert(index, id);
            }
            let focused = state.in_use && !state.ui_disabled && state.focus == Some(index);
            Some((
                state.scope,
                index,
                focused,
                state.accent,
                state.high_contrast,
            ))
        });
        let Some((scope, index, focused, accent, high_contrast)) = target else {
            return self;
        };
        let mut element = self.relative().child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            record_bounds(
                                scope,
                                index,
                                PadRect::from_bounds(bounds),
                                PadRect::from_bounds(window.content_mask().bounds),
                            );
                        },
                    )
                    .size_full(),
                ),
        );
        if focused {
            let inner = ring_inner(accent);
            let inner_radius = (radius - 2.0).max(0.5);
            // A quiet outline; the high-contrast setting keeps the strong one. The hairline inside
            // it is what shows on a button that has the accent colour itself.
            let (fill, line, glow, hairline) = if high_contrast {
                (0x26, 0xFF, 0xB0, 0xFF)
            } else if part == Part::Main {
                (0x00, 0xA0, 0x40, 0xA0)
            } else {
                (0x12, 0xA0, 0x30, 0x48)
            };
            let ring = div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .rounded(px(radius))
                .bg(super::widgets::with_alpha(accent, fill));
            let ring = if high_contrast {
                ring.border_3()
            } else {
                ring.border_2()
            };
            element = element.child(
                ring.border_color(super::widgets::with_alpha(accent, line))
                    .shadow(vec![gpui::BoxShadow {
                        color: super::widgets::with_alpha(accent, glow).into(),
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(10.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                    .child(
                        div()
                            .absolute()
                            .top(px(1.0))
                            .left(px(1.0))
                            .right(px(1.0))
                            .bottom(px(1.0))
                            .rounded(px(inner_radius))
                            .border_1()
                            .border_color(super::widgets::with_alpha(inner, hairline)),
                    ),
            );
        }
        element
    }
}

// ---------------------------------------------------------------- input handling

fn pick_stronger(current: f32, next: f32) -> f32 {
    if next.abs() > current.abs() {
        next
    } else {
        current
    }
}

/// Merges input from every connected physical pad so any of them can drive the UI.
fn merged_pad(snapshot: &ControllersSnapshot) -> Option<PadState> {
    let mut any = false;
    let mut merged = PadState::default();
    for device in &snapshot.devices {
        if device.id == DEMO_ID {
            continue;
        }
        any = true;
        let state = &device.state;
        merged.buttons |= state.buttons;
        merged.left_x = pick_stronger(merged.left_x, state.left_x);
        merged.left_y = pick_stronger(merged.left_y, state.left_y);
        merged.right_x = pick_stronger(merged.right_x, state.right_x);
        merged.right_y = pick_stronger(merged.right_y, state.right_y);
        merged.l2 = merged.l2.max(state.l2);
        merged.r2 = merged.r2.max(state.r2);
    }
    any.then_some(merged)
}

/// Starts listening for the next newly pressed physical button (mouse-control binding).
pub(crate) fn arm_capture(snapshot: &ControllersSnapshot) {
    let raw_buttons = merged_pad(snapshot).map(|pad| pad.buttons).unwrap_or(0);
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        state.capture_prev = raw_buttons;
        state.previous_buttons = raw_buttons;
        state.in_use = true;
    });
}

/// What the button that is waited for is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Capture {
    /// Every button counts, so B and the triggers can be found too.
    Any,
    /// B cancels.
    Tilt,
    /// B cancels, and the triggers stay reserved for the mouse buttons.
    Mouse,
}

/// Result of polling a controller while waiting for a button.
pub(crate) enum CaptureOutcome {
    Button(InputId),
    /// Face B (back) pressed: leave the button unbound.
    Cancel,
}

/// Returns the first newly pressed physical button while waiting for one,
/// or `Cancel` when Back (B / Circle, flipped for Nintendo layouts) is pressed.
pub(crate) fn capture_input(
    snapshot: &ControllersSnapshot,
    wanted: Capture,
) -> Option<CaptureOutcome> {
    if NAV.with(|nav| nav.borrow().game_active) {
        return None;
    }
    let raw_buttons = merged_pad(snapshot).map(|pad| pad.buttons).unwrap_or(0);
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        let rising = raw_buttons & !state.capture_prev;
        let rising_nav = raw_buttons & !state.previous_buttons;
        state.capture_prev = raw_buttons;
        state.previous_buttons = raw_buttons;
        state.in_use = true;
        if wanted != Capture::Any && rising_nav & InputId::East.bit() != 0 {
            return Some(CaptureOutcome::Cancel);
        }
        for input in InputId::ALL {
            if wanted == Capture::Mouse && matches!(input, InputId::L2 | InputId::R2) {
                continue;
            }
            if rising & input.bit() != 0 {
                return Some(CaptureOutcome::Button(input));
            }
        }
        None
    })
}

fn direction_input(state: &PadState, held: Option<Direction>) -> Option<Direction> {
    let down = |input: InputId| state.is_down(input);
    if down(InputId::DpadUp) {
        return Some(Direction::Up);
    }
    if down(InputId::DpadDown) {
        return Some(Direction::Down);
    }
    if down(InputId::DpadLeft) {
        return Some(Direction::Left);
    }
    if down(InputId::DpadRight) {
        return Some(Direction::Right);
    }
    if let Some(direction) = held {
        let value = match direction {
            Direction::Up => state.left_y,
            Direction::Down => -state.left_y,
            Direction::Left => -state.left_x,
            Direction::Right => state.left_x,
        };
        if value > 0.3 {
            return Some(direction);
        }
    }
    let threshold = if held.is_some() { 0.35 } else { 0.55 };
    let (x, y) = (state.left_x, state.left_y);
    if x.abs() >= y.abs() {
        if x.abs() > threshold {
            Some(if x > 0.0 {
                Direction::Right
            } else {
                Direction::Left
            })
        } else {
            None
        }
    } else if y.abs() > threshold {
        Some(if y > 0.0 {
            Direction::Up
        } else {
            Direction::Down
        })
    } else {
        None
    }
}

/// Where the focus starts: the main action of a dialog or setup page, or else the first thing on
/// the page, reading from the top left.
fn default_target(state: &NavState) -> Option<usize> {
    if let Some(main) = state.main
        // After a No to sharing, a second press must not land on the button that says yes.
        && (state.modal || state.place.starts_with("start") && !state.place.ends_with(" ask"))
        && state.visible(main)
    {
        return Some(main);
    }
    // Setup keeps its list of steps on the left; the page is beside it.
    let beside = if state.place.starts_with("start") && !state.modal {
        SETUP_STEPS
    } else {
        0.0
    };
    let first = |below: f32, left: f32| {
        state
            .bounds
            .iter()
            .filter(|(index, rect)| rect.y >= below && rect.x >= left && state.visible(**index))
            .min_by(|(a_index, a), (b_index, b)| {
                // Things on one line differ a little in height: compare whole lines.
                let line = |rect: &PadRect| (rect.y / 28.0).floor();
                line(a)
                    .total_cmp(&line(b))
                    .then(a.x.total_cmp(&b.x))
                    .then(a_index.cmp(b_index))
            })
            .map(|(index, _)| *index)
    };
    let below = if state.modal || state.menu {
        0.0
    } else {
        HEADER
    };
    first(below, beside)
        .or_else(|| first(0.0, 0.0))
        .or_else(|| state.bounds.keys().min().copied())
}

/// The focus went away with its row or button: take what is now closest to that spot.
fn nearest_target(state: &NavState) -> Option<usize> {
    let (x, y) = state.last_rect?.center();
    let far = |rect: &PadRect| {
        let (cx, cy) = rect.center();
        (cx - x).powi(2) + (cy - y).powi(2)
    };
    state
        .bounds
        .iter()
        .filter(|(index, _)| state.visible(**index))
        .min_by(|(a_index, a), (b_index, b)| far(a).total_cmp(&far(b)).then(a_index.cmp(b_index)))
        .map(|(index, _)| *index)
}

fn ensure_focus(state: &mut NavState) -> Option<usize> {
    if let Some(index) = state.focus
        && state.bounds.contains_key(&index)
        && (state.follow || state.visible(index))
    {
        return Some(index);
    }
    let left_at = state.left_at.take().and_then(|id| {
        let known = state.ids.iter().find(|(_, known)| **known == id)?;
        state.bounds.contains_key(known.0).then_some(*known.0)
    });
    // A press that opened a page without the pressed thing on it lands on its main button.
    let opened = state
        .main
        .filter(|main| state.pressed.is_some() && state.last_rect.is_none() && state.visible(*main))
        .filter(|_| !state.place.ends_with(" ask"));
    let index = left_at
        .or_else(|| nearest_target(state))
        .or(opened)
        .or_else(|| default_target(state))?;
    state.focus_on(index);
    Some(index)
}

/// How far a target is in one direction, or none when it is not there. What lies straight ahead
/// wins over what is merely close, so the focus runs along rows and columns.
fn distance(from: &PadRect, to: &PadRect, direction: Direction) -> Option<f32> {
    let (ahead, gap, aside, off) = match direction {
        Direction::Right | Direction::Left => {
            let right = direction == Direction::Right;
            let ahead = to.center().0 - from.center().0;
            let gap = if right {
                to.x - (from.x + from.w)
            } else {
                from.x - (to.x + to.w)
            };
            let aside = (to.y - (from.y + from.h)).max(from.y - (to.y + to.h));
            (
                if right { ahead } else { -ahead },
                gap,
                aside,
                (to.center().1 - from.center().1).abs(),
            )
        }
        Direction::Down | Direction::Up => {
            let down = direction == Direction::Down;
            let ahead = to.center().1 - from.center().1;
            let gap = if down {
                to.y - (from.y + from.h)
            } else {
                from.y - (to.y + to.h)
            };
            let aside = (to.x - (from.x + from.w)).max(from.x - (to.x + to.w));
            // A wide row covers many columns: its near edge counts, not its middle.
            (
                if down { ahead } else { -ahead },
                gap,
                aside,
                (to.x - from.x)
                    .abs()
                    .min((to.center().0 - from.center().0).abs()),
            )
        }
    };
    if ahead <= 3.0 || gap < -(from.w.min(from.h).min(to.w).min(to.h) * 0.5) {
        return None;
    }
    let gap = gap.max(0.0);
    if aside < 0.0 {
        return Some(gap + off * 0.15);
    }
    // Sideways only to things on nearly the same line; up and down may change column.
    let sideways = matches!(direction, Direction::Left | Direction::Right);
    if sideways && aside > gap.max(48.0) {
        return None;
    }
    Some(gap + aside * 2.0 + 60.0)
}

fn move_focus(state: &mut NavState, direction: Direction) -> Option<PadOutput> {
    let before = state.focus;
    let focus = ensure_focus(state)?;
    if before != Some(focus) {
        return Some(PadOutput::FocusChanged);
    }
    let current = *state.bounds.get(&focus)?;
    let clip = state.clips.get(&focus).copied();
    let mut best: Option<(f32, usize)> = None;
    for (&index, rect) in &state.bounds {
        if index == focus || rect.w <= 2.0 || rect.h <= 2.0 {
            continue;
        }
        // Scrolled-out things of another list only seem to be there.
        if !state.visible(index) && state.clips.get(&index).copied() != clip {
            continue;
        }
        if let Some(score) = distance(&current, rect, direction)
            && best.is_none_or(|(least, held)| (score, index) < (least, held))
        {
            best = Some((score, index));
        }
    }
    if let Some((_, index)) = best {
        state.focus_on(index);
        return Some(PadOutput::FocusChanged);
    }
    // Nothing more to go to, but there may be more to read.
    let dy = match direction {
        Direction::Down => 120.0,
        Direction::Up => -120.0,
        _ => return None,
    };
    let (x, y) = state.scroll_point();
    Some(PadOutput::Scroll { dy, x, y })
}

/// Where to press a target. Only the visible part takes a click, and a button that sits on top of
/// it must not be pressed instead.
fn press_point(state: &NavState, focus: usize) -> Option<(f32, f32)> {
    let rect = state.bounds.get(&focus)?;
    let seen = rect.intersect(&state.clip(focus))?;
    let size = rect.w * rect.h;
    let free = |(x, y): (f32, f32)| {
        !state.bounds.iter().any(|(index, other)| {
            *index != focus
                && other.w * other.h < size
                && x >= other.x
                && x <= other.x + other.w
                && y >= other.y
                && y <= other.y + other.h
        })
    };
    let at = |across: f32, down: f32| (seen.x + seen.w * across, seen.y + seen.h * down);
    [0.5, 0.25, 0.75, 0.1, 0.9]
        .into_iter()
        .flat_map(|down| [0.5, 0.25, 0.75, 0.08, 0.92].map(|across| at(across, down)))
        .find(|point| free(*point))
        .or(Some(at(0.5, 0.5)))
}

/// Scrolls the list just far enough to show the whole focused target.
fn offscreen_scroll(state: &mut NavState) -> Option<PadOutput> {
    if !state.in_use || !state.follow || state.viewport.0 <= 1.0 || state.viewport.1 <= 1.0 {
        return None;
    }
    let index = state.focus?;
    let rect = *state.bounds.get(&index)?;
    let clip = state.clip(index);
    let room = REVEAL_ROOM.min((clip.h - rect.h).max(0.0) / 2.0);
    let above = clip.y + room - rect.y;
    let below = rect.y + rect.h + room - (clip.y + clip.h);
    let dy = if above > 1.0 {
        -above
    } else if below > 1.0 {
        // Never push the top of something taller than the list out of it.
        below.min(rect.y - clip.y - room)
    } else {
        0.0
    };
    if dy.abs() <= 1.0 {
        state.reveal = None;
        return None;
    }
    let tries = match state.reveal {
        Some((known, last, tries)) if known == index && (last - rect.y).abs() < 0.5 => tries + 1,
        _ => 0,
    };
    state.reveal = Some((index, rect.y, tries.min(REVEAL_TRIES)));
    if tries >= REVEAL_TRIES {
        // Nothing moved: the target cannot be scrolled into view, so the pad stays usable.
        return None;
    }
    let (x, y) = clip.center();
    Some(PadOutput::Scroll { dy, x, y })
}

pub(crate) fn poll(
    snapshot: &ControllersSnapshot,
    now: Instant,
    mouse_mode: bool,
) -> Option<PadOutput> {
    if NAV.with(|nav| {
        let state = nav.borrow();
        state.ui_disabled || state.game_active
    }) {
        return None;
    }
    let Some(pad) = merged_pad(snapshot) else {
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.previous_buttons = 0;
            state.release();
            state.in_use = false;
        });
        return None;
    };
    NAV.with(|nav| {
        let mut state = nav.borrow_mut();
        let buttons = pad.buttons;
        let previous = std::mem::replace(&mut state.previous_buttons, buttons);
        if mouse_mode {
            // The mouse-control button is held: the controller is driving the pointer,
            // not the launcher (and triggers are mouse clicks, not scrolling).
            state.release();
            state.main_until = None;
            return None;
        }
        if let Some(until) = state.main_until {
            if now > until {
                state.main_until = None;
            } else if let Some(main) = state.main.filter(|index| state.bounds.contains_key(index)) {
                state.main_until = None;
                state.focus_on(main);
                return Some(PadOutput::FocusChanged);
            }
        }
        let rising = |input: InputId| buttons & input.bit() != 0 && previous & input.bit() == 0;
        let active = buttons != 0
            || pad.left_x.abs() > 0.25
            || pad.left_y.abs() > 0.25
            || pad.right_x.abs() > 0.25
            || pad.right_y.abs() > 0.25
            || pad.l2 > 0.2
            || pad.r2 > 0.2;
        let waking = active && !state.in_use;
        if active {
            state.in_use = true;
        }
        if !state.in_use {
            return None;
        }

        let triggers = (pad.l2 > 0.5, pad.r2 > 0.5);
        let held = std::mem::replace(&mut state.triggers, triggers);

        // A button press may not be lost to scrolling the focus into view.
        if buttons & !previous == 0
            && let Some(scroll) = offscreen_scroll(&mut state)
        {
            return Some(scroll);
        }

        if buttons & !previous != 0 {
            state.pressed = None;
        }

        // Face/system buttons take priority over directions.
        let button_intent = if rising(InputId::East) {
            let back = state.came_from.take().and_then(|id| {
                let list = state.ids.iter().find(|(_, known)| **known == id)?;
                Some(*list.0)
            });
            if let Some(index) = back
                && state.focus == state.main
                && state.bounds.contains_key(&index)
            {
                state.focus_on(index);
                return Some(PadOutput::FocusChanged);
            }
            Some(PadOutput::Back)
        } else if rising(InputId::South) {
            Some(PadOutput::Click { x: 0.0, y: 0.0 }) // resolved below
        } else if rising(InputId::West) {
            // Goes to the main action without pressing it.
            let main = state
                .main
                .filter(|index| state.bounds.contains_key(index))?;
            state.focus_on(main);
            Some(PadOutput::FocusChanged)
        } else if rising(InputId::L1) {
            Some(PadOutput::PrevTab)
        } else if rising(InputId::R1) {
            Some(PadOutput::NextTab)
        } else if rising(InputId::Start) {
            Some(PadOutput::Settings)
        } else if rising(InputId::North) {
            Some(PadOutput::Finish)
        } else {
            None
        };

        // Direction repeat.
        let direction = direction_input(&pad, state.held_dir);
        let mut direction_press: Option<Direction> = None;
        match (state.held_dir, direction) {
            (None, Some(dir)) => {
                state.held_dir = Some(dir);
                state.dir_repeat_at = Some(now + FIRST_REPEAT);
                direction_press = Some(dir);
            }
            (Some(old), Some(dir)) if old != dir => {
                state.held_dir = Some(dir);
                state.dir_repeat_at = Some(now + FIRST_REPEAT);
                direction_press = Some(dir);
            }
            (Some(_), Some(dir)) => {
                if state.dir_repeat_at.is_none_or(|at| now >= at) {
                    direction_press = Some(dir);
                    state.dir_repeat_at = Some(now + REPEAT);
                }
            }
            (Some(_), None) => {
                state.held_dir = None;
                state.dir_repeat_at = None;
            }
            (None, None) => {}
        }

        // The further the right stick is pushed, the faster the page moves.
        let push = -pad.right_y;
        let scroll = if push.abs() > 0.2 {
            let passed = state
                .scrolled_at
                .map_or(0.016, |at| now.saturating_duration_since(at).as_secs_f32())
                .clamp(0.0, 0.05);
            state.scrolled_at = Some(now);
            let pace = ((push.abs() - 0.2) / 0.8).min(1.0).powi(2);
            Some(push.signum() * (pace * SCROLL_SPEED * passed).max(1.0))
        } else {
            state.scrolled_at = None;
            None
        };

        if let Some(intent) = button_intent {
            return match intent {
                PadOutput::Click { .. } => {
                    // A press only counts once the person can see what it is on.
                    let before = state.focus;
                    let focus = ensure_focus(&mut state)?;
                    if waking || before != Some(focus) {
                        return Some(PadOutput::FocusChanged);
                    }
                    if state
                        .place_since
                        .is_some_and(|since| now.saturating_duration_since(since) < SETTLE)
                    {
                        return Some(PadOutput::FocusChanged);
                    }
                    let (x, y) = press_point(&state, focus)?;
                    state.pressed = state.focus_id.clone();
                    Some(PadOutput::Click { x, y })
                }
                other => Some(other),
            };
        }
        let pulled = match (triggers.0 && !held.0, triggers.1 && !held.1) {
            (_, true) => Some(true),
            (true, false) => Some(false),
            _ => None,
        };
        if let Some(next) = pulled {
            let (x, y) = state.scroll_point();
            state.follow = false;
            state.pressed = None;
            return Some(PadOutput::Section { next, x, y });
        }
        if let Some(dir) = direction_press {
            return move_focus(&mut state, dir);
        }
        if let Some(dy) = scroll {
            let (x, y) = state.scroll_point();
            state.follow = false;
            return Some(PadOutput::Scroll { dy, x, y });
        }
        if state.focus.is_none() && state.target_count > 0 && ensure_focus(&mut state).is_some() {
            return Some(PadOutput::FocusChanged);
        }
        None
    })
}

// ---------------------------------------------------------------- event dispatch

fn with_dispatch<R>(work: impl FnOnce() -> R) -> R {
    let previous = DISPATCHING.with(|flag| flag.replace(true));
    let result = work();
    DISPATCHING.with(|flag| flag.set(previous));
    result
}

/// True while an event made up from a controller button is being handled.
pub(crate) fn dispatching() -> bool {
    DISPATCHING.with(Cell::get)
}

pub(crate) fn dispatch_click(window: &mut Window, cx: &mut App, x: f32, y: f32) {
    let position = point(px(x), px(y));
    with_dispatch(|| {
        let _ = window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Default::default(),
            }),
            cx,
        );
        let _ = window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        let _ = window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Default::default(),
                click_count: 1,
            }),
            cx,
        );
    });
    dispatch_mouse_away(window, cx);
}

/// Takes the pointer off the page, so nothing but the focus looks chosen.
pub(crate) fn dispatch_mouse_away(window: &mut Window, cx: &mut App) {
    with_dispatch(|| {
        let _ = window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(-10.0), px(-10.0)),
                pressed_button: None,
                modifiers: Default::default(),
            }),
            cx,
        );
    });
}

pub(crate) fn dispatch_scroll(window: &mut Window, cx: &mut App, dy: f32, x: f32, y: f32) {
    with_dispatch(|| {
        let _ = window.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: point(px(x), px(y)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-dy))),
                modifiers: Default::default(),
                touch_phase: TouchPhase::Moved,
                source: ScrollSource::Pointer,
            }),
            cx,
        );
    });
}

pub(crate) fn dispatch_back(window: &mut Window, cx: &mut App) {
    with_dispatch(|| {
        if let Ok(keystroke) = gpui::Keystroke::parse("escape") {
            let _ = window.dispatch_keystroke(keystroke, cx);
        }
    });
}

pub(crate) fn dispatch_confirm(window: &mut Window, cx: &mut App) {
    with_dispatch(|| {
        if let Ok(mut keystroke) = gpui::Keystroke::parse("enter") {
            // Ctrl+Enter also submits multiline dialogs.
            keystroke.modifiers.control = true;
            let _ = window.dispatch_keystroke(keystroke, cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use vl_core::controller::ControllerKind;
    use vl_services::controllers::DeviceSnapshot;

    fn fresh() {
        NAV.with(|nav| {
            *nav.borrow_mut() = NavState::default();
        });
    }

    fn snapshot_with(state: PadState, id: &str) -> ControllersSnapshot {
        ControllersSnapshot {
            devices: vec![DeviceSnapshot {
                id: id.to_owned(),
                kind: ControllerKind::Ps5,
                name: "Test pad".to_owned(),
                connection: "Test".to_owned(),
                state,
                ..DeviceSnapshot::default()
            }],
            ..ControllersSnapshot::default()
        }
    }

    fn setup_grid() -> Instant {
        fresh();
        let now = Instant::now();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.scope = 1;
            state.next_index = 4;
            state.target_count = 4;
            state.viewport = (1200.0, 800.0);
            state.bounds.insert(
                0,
                PadRect {
                    x: 100.0,
                    y: 100.0,
                    w: 120.0,
                    h: 40.0,
                },
            );
            state.bounds.insert(
                1,
                PadRect {
                    x: 100.0,
                    y: 200.0,
                    w: 120.0,
                    h: 40.0,
                },
            );
            state.bounds.insert(
                2,
                PadRect {
                    x: 400.0,
                    y: 100.0,
                    w: 120.0,
                    h: 40.0,
                },
            );
            state.bounds.insert(
                3,
                PadRect {
                    x: 400.0,
                    y: 200.0,
                    w: 120.0,
                    h: 40.0,
                },
            );
            state.focus = Some(0);
            state.follow = true;
            state.in_use = true;
        });
        now
    }

    #[test]
    fn spatial_moves_follow_bounds() {
        let _now = setup_grid();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            assert_eq!(
                move_focus(&mut state, Direction::Right),
                Some(PadOutput::FocusChanged)
            );
            assert_eq!(state.focus, Some(2));
            assert_eq!(
                move_focus(&mut state, Direction::Down),
                Some(PadOutput::FocusChanged)
            );
            assert_eq!(state.focus, Some(3));
            assert_eq!(
                move_focus(&mut state, Direction::Left),
                Some(PadOutput::FocusChanged)
            );
            assert_eq!(state.focus, Some(1));
            assert_eq!(
                move_focus(&mut state, Direction::Up),
                Some(PadOutput::FocusChanged)
            );
            assert_eq!(state.focus, Some(0));
        });
    }

    #[test]
    fn empty_direction_falls_back_to_scrolling() {
        let _now = setup_grid();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.focus = Some(0);
            state.bounds.clear();
            let rect = PadRect {
                x: 100.0,
                y: 100.0,
                w: 120.0,
                h: 40.0,
            };
            state.bounds.insert(0, rect);
            match move_focus(&mut state, Direction::Down) {
                Some(PadOutput::Scroll { dy, .. }) if dy > 0.0 => {}
                other => panic!("expected scroll, got {other:?}"),
            }
            assert_eq!(move_focus(&mut state, Direction::Right), None);
        });
    }

    #[test]
    fn face_buttons_map_to_click_back_tabs_and_settings() {
        let now = setup_grid();
        // First press focuses default (A with no focus clicks it right away).
        let click_pad = PadState::default().press(InputId::South);
        let output = poll(&snapshot_with(click_pad, "xinput:0"), now, false);
        assert!(
            matches!(output, Some(PadOutput::Click { .. })),
            "{output:?}"
        );

        let _ = setup_grid();
        let back = poll(
            &snapshot_with(PadState::default().press(InputId::East), "xinput:0"),
            now,
            false,
        );
        assert_eq!(back, Some(PadOutput::Back));

        let _ = setup_grid();
        let next_tab = poll(
            &snapshot_with(PadState::default().press(InputId::R1), "xinput:0"),
            now,
            false,
        );
        assert_eq!(next_tab, Some(PadOutput::NextTab));

        let _ = setup_grid();
        let prev_tab = poll(
            &snapshot_with(PadState::default().press(InputId::L1), "xinput:0"),
            now,
            false,
        );
        assert_eq!(prev_tab, Some(PadOutput::PrevTab));

        let _ = setup_grid();
        let settings = poll(
            &snapshot_with(PadState::default().press(InputId::Start), "xinput:0"),
            now,
            false,
        );
        assert_eq!(settings, Some(PadOutput::Settings));

        let _ = setup_grid();
        let finish = poll(
            &snapshot_with(PadState::default().press(InputId::North), "xinput:0"),
            now,
            false,
        );
        assert_eq!(finish, Some(PadOutput::Finish));
    }

    #[test]
    fn idle_ticks_keep_button_edges_alive() {
        let now = setup_grid();
        let rest = snapshot_with(PadState::default(), "xinput:0");
        let pressed = snapshot_with(PadState::default().press(InputId::South), "xinput:0");
        assert_eq!(poll(&rest, now, false), None);
        // The event pump reports "no game" before every poll, also in the tick of the press.
        assert!(!set_game_active(false, &pressed));
        let output = poll(&pressed, now, false);
        assert!(
            matches!(output, Some(PadOutput::Click { .. })),
            "{output:?}"
        );
    }

    #[test]
    fn hidden_targets_scroll_their_own_list_and_are_never_clicked() {
        let now = setup_grid();
        let list = PadRect {
            x: 50.0,
            y: 300.0,
            w: 200.0,
            h: 300.0,
        };
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.clips.insert(0, list);
        });
        let rest = snapshot_with(PadState::default(), "xinput:0");
        // The target starts at 100 and belongs 16 below the top of the list at 300.
        let up = Some(PadOutput::Scroll {
            dy: -216.0,
            x: 150.0,
            y: 450.0,
        });
        for _ in 0..REVEAL_TRIES {
            assert_eq!(poll(&rest, now, false), up);
        }
        assert_eq!(poll(&rest, now, false), None, "a stuck list is not retried");
        let press = snapshot_with(PadState::default().press(InputId::South), "xinput:0");
        assert_eq!(poll(&press, now, false), None);
    }

    #[test]
    fn mouse_control_mode_freezes_launcher_navigation() {
        let now = setup_grid();
        NAV.with(|nav| nav.borrow_mut().in_use = true);
        let pad = PadState {
            r2: 1.0,
            buttons: InputId::R2.bit() | InputId::South.bit(),
            ..PadState::default()
        };
        let output = poll(&snapshot_with(pad, "xinput:0"), now, true);
        assert_eq!(output, None);
    }

    #[test]
    fn direction_repeats_after_delay_and_ignores_demo_pad() {
        let now = setup_grid();
        let pad = PadState::default().press(InputId::DpadDown);
        let snap = snapshot_with(pad, "xinput:0");
        // First press moves down (or focuses default when no focus); repeated press after delay repeats.
        let _ = poll(&snap, now, false);
        let _ = poll(&snap, now + FIRST_REPEAT + Duration::from_millis(10), false);
        NAV.with(|nav| {
            let state = nav.borrow();
            assert!(state.dir_repeat_at.is_some());
        });
        let _ = setup_grid();
        let demo = snapshot_with(PadState::default().press(InputId::South), DEMO_ID);
        assert_eq!(poll(&demo, now, false), None);
        assert!(!is_in_use());
    }

    #[test]
    fn one_trigger_pull_changes_the_section_once() {
        let now = setup_grid();
        let rest = snapshot_with(PadState::default(), "xinput:0");
        let _ = poll(&rest, now, false);
        let pull = snapshot_with(
            PadState {
                r2: 1.0,
                buttons: InputId::R2.bit(),
                ..PadState::default()
            },
            "xinput:0",
        );
        assert!(matches!(
            poll(&pull, now, false),
            Some(PadOutput::Section { next: true, .. })
        ));
        assert_eq!(poll(&pull, now, false), None);
    }

    #[test]
    fn the_right_stick_scrolls_faster_the_further_it_goes() {
        let now = setup_grid();
        let scroll = |y: f32| {
            let pad = PadState {
                right_y: y,
                ..PadState::default()
            };
            match poll(&snapshot_with(pad, "xinput:0"), now, false) {
                Some(PadOutput::Scroll { dy, .. }) => dy,
                other => panic!("{other:?}"),
            }
        };
        assert!(scroll(-0.4) > 0.0);
        NAV.with(|nav| nav.borrow_mut().scrolled_at = None);
        let full = scroll(-1.0);
        NAV.with(|nav| nav.borrow_mut().scrolled_at = None);
        assert!(full > scroll(-0.4));
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> PadRect {
        PadRect { x, y, w, h }
    }

    #[test]
    fn focus_starts_at_the_top_of_the_page_or_on_the_main_action() {
        let _now = setup_grid();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            // A header button is not where a page starts.
            state.bounds.insert(9, rect(20.0, 10.0, 60.0, 30.0));
            assert_eq!(default_target(&state), Some(0));
            state.main = Some(3);
            assert_eq!(default_target(&state), Some(0));
            state.modal = true;
            assert_eq!(default_target(&state), Some(3));
        });
    }

    #[test]
    fn a_press_never_lands_on_a_button_inside_the_card() {
        let mut state = NavState {
            viewport: (400.0, 400.0),
            ..NavState::default()
        };
        state.bounds.insert(0, rect(0.0, 0.0, 200.0, 100.0));
        state.bounds.insert(1, rect(60.0, 30.0, 80.0, 40.0));
        let (x, y) = press_point(&state, 0).unwrap();
        assert!(!(60.0..=140.0).contains(&x) || !(30.0..=70.0).contains(&y));
        assert_eq!(press_point(&state, 1), Some((100.0, 50.0)));
    }

    #[test]
    fn choosing_a_port_goes_to_its_button_and_back() {
        fresh();
        let now = setup_grid();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            for index in 0..state.target_count {
                state.ids.insert(index, ElementId::from(("grid", index)));
            }
            state.main = Some(state.target_count - 1);
            state.in_use = true;
            state.focus_on(0);
        });
        go_to_main();
        let idle = snapshot_with(PadState::default(), "pad");
        assert_eq!(poll(&idle, now, false), Some(PadOutput::FocusChanged));
        NAV.with(|nav| {
            let state = nav.borrow();
            assert_eq!(state.focus, state.main);
        });
        let back = snapshot_with(PadState::default().press(InputId::East), "pad");
        assert_eq!(poll(&back, now, false), Some(PadOutput::FocusChanged));
        NAV.with(|nav| assert_eq!(nav.borrow().focus, Some(0)));
    }

    /// Builds a page out of named buttons, the way a frame does.
    fn show(place: &str, modal: bool, names: &[&'static str]) {
        begin_frame(
            &super::super::palette::PALETTES[0],
            modal,
            false,
            place.to_owned(),
            false,
        );
        if modal {
            collect_modal_targets();
        }
        for name in names {
            let _ = div().id(*name).pad_focus();
        }
        set_viewport(1200.0, 800.0);
        let scope = NAV.with(|nav| nav.borrow().scope);
        for index in 0..names.len() {
            record_bounds(
                scope,
                index,
                rect(100.0, 100.0 + 60.0 * index as f32, 120.0, 40.0),
                rect(0.0, 0.0, 1200.0, 800.0),
            );
        }
    }

    fn press_select(now: Instant) -> Option<PadOutput> {
        let _ = poll(&snapshot_with(PadState::default(), "pad"), now, false);
        let down = snapshot_with(PadState::default().press(InputId::South), "pad");
        poll(&down, now, false)
    }

    fn focused_index() -> Option<usize> {
        NAV.with(|nav| ensure_focus(&mut nav.borrow_mut()))
    }

    #[test]
    fn a_press_leaves_the_focus_where_it_was() {
        fresh();
        let side = ["general", "look", "cache", "about"];
        show("Settings general", false, &side);
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.in_use = true;
            state.focus_on(2);
        });
        let later = Instant::now() + SETTLE * 2;
        assert!(matches!(press_select(later), Some(PadOutput::Click { .. })));

        // The press opens another page with the same menu beside it.
        reset_focus();
        show("Settings cache", false, &side);
        assert_eq!(focused_index(), Some(2));

        // A dialog starts on its own button, and closing it leads back to the opener.
        assert!(matches!(
            press_select(later + SETTLE * 4),
            Some(PadOutput::Click { .. })
        ));
        show("Settings cache dialog", true, &["ok", "cancel"]);
        assert_eq!(focused_index(), Some(0));
        reset_focus();
        show("Settings cache", false, &side);
        assert_eq!(focused_index(), Some(2));

        // The same page built again, with the pressed thing now named otherwise.
        show(
            "Settings cache",
            false,
            &["general", "look", "busy", "about"],
        );
        assert_eq!(focused_index(), Some(2));
        fresh();
    }

    #[test]
    fn rows_that_share_a_name_stay_apart() {
        fresh();
        show("Mods", false, &["remove", "remove", "remove"]);
        NAV.with(|nav| nav.borrow_mut().focus_on(2));
        show("Mods", false, &["remove", "remove", "remove"]);
        assert_eq!(focused_index(), Some(2));
        fresh();
    }

    #[test]
    fn a_mouse_that_lies_still_leaves_the_focus_alone() {
        fresh();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.in_use = true;
            state.mouse_at = Some((50.0, 50.0));
        });
        mark_mouse(point(px(50.0), px(50.0)));
        mark_mouse(point(px(52.0), px(51.0)));
        assert!(is_in_use());
        mark_mouse(point(px(80.0), px(50.0)));
        assert!(!is_in_use());
    }

    #[test]
    fn straight_ahead_wins_over_close_by() {
        let from = rect(100.0, 100.0, 120.0, 40.0);
        let same_row = rect(500.0, 100.0, 120.0, 40.0);
        let close_but_below = rect(230.0, 150.0, 120.0, 40.0);
        let ahead = distance(&from, &same_row, Direction::Right);
        assert!(ahead.is_some());
        assert!(distance(&from, &rect(230.0, 400.0, 120.0, 40.0), Direction::Right).is_none());
        // Down goes to the row under it, not back up or to the side.
        assert!(distance(&from, &close_but_below, Direction::Down).is_some());
        assert!(distance(&from, &same_row, Direction::Down).is_none());
        assert!(distance(&from, &same_row, Direction::Left).is_none());
    }

    #[test]
    fn scrolled_out_things_of_another_list_are_not_reachable() {
        let _now = setup_grid();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.focus = Some(0);
            // Target 1 sits right under it, but its own list shows nothing there.
            state.clips.insert(1, rect(100.0, 500.0, 300.0, 100.0));
            state.bounds.insert(4, rect(100.0, 300.0, 120.0, 40.0));
            let _ = move_focus(&mut state, Direction::Down);
            assert_eq!(state.focus, Some(4));
        });
    }

    #[test]
    fn a_row_that_goes_away_hands_over_to_its_neighbour() {
        let _now = setup_grid();
        NAV.with(|nav| {
            let mut state = nav.borrow_mut();
            state.focus_on(1);
            state.bounds.remove(&1);
            assert_eq!(ensure_focus(&mut state), Some(0));
        });
    }

    #[test]
    fn capture_binds_extra_buttons_and_b_cancels() {
        let rest = snapshot_with(PadState::default(), "xinput:0");
        fresh();
        arm_capture(&rest);
        let gl = snapshot_with(PadState::default().press(InputId::GL), "xinput:0");
        assert!(matches!(
            capture_input(&gl, Capture::Mouse),
            Some(CaptureOutcome::Button(InputId::GL))
        ));
        let _ = capture_input(&rest, Capture::Mouse);

        arm_capture(&rest);
        let back = snapshot_with(PadState::default().press(InputId::East), "xinput:0");
        assert!(matches!(
            capture_input(&back, Capture::Mouse),
            Some(CaptureOutcome::Cancel)
        ));

        // Only aiming can use a trigger: with mouse control they are the mouse buttons.
        let mut state = PadState::default();
        state.set_trigger(InputId::L2, 1.0);
        let pulled = snapshot_with(state, "xinput:0");
        let _ = capture_input(&rest, Capture::Mouse);
        assert!(capture_input(&pulled, Capture::Mouse).is_none());
        let _ = capture_input(&rest, Capture::Tilt);
        assert!(matches!(
            capture_input(&pulled, Capture::Tilt),
            Some(CaptureOutcome::Button(InputId::L2))
        ));
    }

    #[test]
    fn focus_ring_inner_line_contrasts_with_the_accent() {
        assert_eq!(ring_inner(0x9C86FF), 0xFFFFFF);
        assert_eq!(ring_inner(0xFFE066), 0x111316);
    }

    #[test]
    fn ui_navigation_can_be_disabled() {
        let now = setup_grid();
        NAV.with(|nav| nav.borrow_mut().in_use = true);
        let pad = snapshot_with(PadState::default().press(InputId::South), "xinput:0");
        set_enabled(false);
        assert_eq!(poll(&pad, now, false), None);
        assert!(!is_in_use());
        NAV.with(|nav| assert_eq!(nav.borrow().focus, None));
        set_enabled(true);
        fresh();
    }

    #[test]
    fn game_session_freezes_launcher_until_buttons_are_released() {
        let now = setup_grid();
        let held = snapshot_with(PadState::default().press(InputId::South), "xinput:0");
        assert!(set_game_active(true, &held));
        assert_eq!(poll(&held, now, false), None);
        assert!(!is_in_use());

        // Leaving the game while the button is still down must not click the launcher.
        assert!(set_game_active(false, &held));
        let after_game = poll(&held, now, false);
        assert!(
            !matches!(after_game, Some(PadOutput::Click { .. })),
            "{after_game:?}"
        );

        // Releasing and pressing again returns control to the launcher.
        let rest = snapshot_with(PadState::default(), "xinput:0");
        assert_eq!(poll(&rest, now, false), None);
        let clicked = poll(&held, now, false);
        assert!(
            matches!(clicked, Some(PadOutput::Click { .. })),
            "{clicked:?}"
        );
    }
}
