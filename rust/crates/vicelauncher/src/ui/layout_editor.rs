//! Where the player arranges the panels of the Play page and of the ports' pages: a small copy
//! of the page to drag and resize on, the panels to choose from, and presets.

use crate::ui::language::ParentElement;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, CursorStyle, Div, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, Role,
    ScrollHandle, SharedString, Stateful, canvas, div, point, px, relative, rgb, svg,
};
use serde_json::Value;
use vl_services::layout::{self, Change, Layout, Page, Panel, Placed, Sketch, Target};

use super::actions::{DialogAction, DialogState};
use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::{dropdown, pages, port_screen, widgets};

/// Height of one row of the small copy.
const ROW: f32 = 30.0;
const SIDE: f32 = 272.0;
const UNDO_LIMIT: usize = 50;

/// A panel under the pointer, being moved or resized.
#[derive(Clone)]
struct Hold {
    id: &'static str,
    resize: bool,
    /// Taken from the list on the left, so the page does not have it yet.
    new: bool,
    /// The page before, which everything is worked out from while the pointer moves.
    base: Layout,
    /// Where the page would be if it were let go now.
    next: Layout,
    /// Its size, and how far the pointer is from its top left corner.
    size: (i32, i32),
    grab: Point<Pixels>,
    start: Point<Pixels>,
    at: Point<Pixels>,
    moved: bool,
}

#[derive(Clone)]
pub struct LayoutView {
    target: Target,
    /// The port the editor was opened from, or the one picked last.
    port: Option<String>,
    selected: Option<&'static str>,
    hold: Option<Hold>,
    undo: Vec<(Target, Value)>,
    /// Where the small copy is in the window.
    area: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    /// Where each panel was before the last change, so it glides from there.
    before: HashMap<&'static str, Placed>,
    seq: usize,
}

/// One way the selected panel can change.
#[derive(Clone, Copy)]
enum Step {
    Move(i32, i32),
    Size(i32, i32),
    Remove,
}

impl LauncherApp {
    /// Opens the editor for the Play page or for the page of the port that is selected.
    pub(super) fn edit_layout(&mut self, page: Page, cx: &mut Context<Self>) {
        self.leave_port_screen(cx);
        // Only installed ports have a page to arrange.
        let port = self
            .shell
            .selected_port
            .clone()
            .filter(|id| self.ports.find(id).is_some_and(|row| row.installed));
        let mut view = LayoutView {
            target: Target::Play,
            port,
            selected: None,
            hold: None,
            undo: Vec::new(),
            area: Rc::default(),
            scroll: ScrollHandle::new(),
            before: HashMap::new(),
            seq: 0,
        };
        if page == Page::Port {
            view.target = self.port_target(view.port.as_deref());
        }
        self.layout_view = Some(view);
        cx.notify();
    }

    /// A port with a layout of its own shows that one, any other the one for all ports.
    fn port_target(&self, port: Option<&str>) -> Target {
        match port {
            Some(id) if layout::has_own(&self.snapshot.settings, id) => Target::Port(id.to_owned()),
            _ => Target::Ports,
        }
    }

    fn edited_layout(&self) -> Layout {
        self.layout_view.as_ref().map_or_else(Vec::new, |view| {
            layout::current(&self.snapshot.settings, &view.target)
        })
    }

    /// Saves a change and keeps what was there for Undo.
    fn change_layouts(&mut self, (key, value): Change, cx: &mut Context<Self>) {
        let old = self.snapshot.settings.raw(key).cloned().unwrap_or_default();
        if old == value {
            return;
        }
        let shown = self.edited_layout();
        if let Some(view) = self.layout_view.as_mut() {
            view.undo.push((view.target.clone(), old));
            if view.undo.len() > UNDO_LIMIT {
                view.undo.remove(0);
            }
            view.glide_from(&shown);
        }
        self.set_setting(key, value, cx);
    }

    fn save_layout(&mut self, next: Option<&Layout>, cx: &mut Context<Self>) {
        let Some(view) = &self.layout_view else {
            return;
        };
        let change = layout::save(&self.snapshot.settings, &view.target, next);
        self.change_layouts(change, cx);
    }

    fn undo_layout(&mut self, cx: &mut Context<Self>) {
        let shown = self.edited_layout();
        let Some(view) = self.layout_view.as_mut() else {
            return;
        };
        if let Some((target, value)) = view.undo.pop() {
            view.target = target;
            view.selected = None;
            view.glide_from(&shown);
            self.set_setting(layout::KEY, value, cx);
        }
    }

    fn pick_layout(&mut self, target: Target, cx: &mut Context<Self>) {
        if let Some(view) = self.layout_view.as_mut() {
            if let Target::Port(id) = &target {
                view.port = Some(id.clone());
            }
            view.target = target;
            view.selected = None;
            view.hold = None;
            view.before.clear();
        }
        cx.notify();
    }

    pub(super) fn save_layout_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(page) = self.layout_view.as_ref().map(|view| view.target.page()) else {
            return;
        };
        let shown = self.edited_layout();
        match layout::save_preset(&self.snapshot.settings, page, name, &shown) {
            Ok(change) => {
                self.change_layouts(change, cx);
                self.set_status("Preset saved.", true, cx);
            }
            Err(error) => {
                self.show_info("Could not save the preset", error);
                cx.notify();
            }
        }
    }

    fn step_layout(&mut self, step: Step, cx: &mut Context<Self>) {
        let shown = self.edited_layout();
        let Some(id) = self.layout_view.as_ref().and_then(|view| view.selected) else {
            return;
        };
        let Some(item) = shown.iter().find(|item| item.id == id) else {
            return;
        };
        let next = match step {
            Step::Move(x, y) => layout::nudge(&shown, id, x, y),
            Step::Size(w, h) => layout::put(
                &shown,
                Placed {
                    // At the right edge it grows to the left.
                    x: item.x.min(layout::COLUMNS - item.w - w).max(0),
                    w: item.w + w,
                    h: item.h + h,
                    ..item.clone()
                },
            ),
            Step::Remove => {
                if let Some(view) = self.layout_view.as_mut() {
                    view.selected = None;
                }
                layout::remove(&shown, id)
            }
        };
        self.save_layout(Some(&next), cx);
    }

    /// Keys of the editor. True when the key did something.
    pub(super) fn layout_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.layout_view.as_mut() else {
            return false;
        };
        let keys = &event.keystroke;
        if keys.key == "escape" && (view.hold.take().is_some() || view.selected.take().is_some()) {
            cx.notify();
            return true;
        }
        if super::pad::dispatching() {
            return false;
        }
        if keys.key == "z" && keys.modifiers.control {
            self.undo_layout(cx);
            return true;
        }
        if view.selected.is_none() {
            return false;
        }
        let (x, y) = match keys.key.as_str() {
            "left" => (-1, 0),
            "right" => (1, 0),
            "up" => (0, -1),
            "down" => (0, 1),
            "delete" => {
                self.step_layout(Step::Remove, cx);
                return true;
            }
            _ => return false,
        };
        let step = if keys.modifiers.shift {
            Step::Size(x, y)
        } else {
            Step::Move(x, y)
        };
        self.step_layout(step, cx);
        true
    }

    fn hold_panel(
        &mut self,
        panel: &'static Panel,
        resize: bool,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let base = self.edited_layout();
        let Some(view) = self.layout_view.as_mut() else {
            return;
        };
        let area = view.area.get();
        let place = base.iter().find(|item| item.id == panel.id);
        let grab = place.map_or(point(px(24.0), px(16.0)), |item| {
            event.position
                - area.origin
                - point(
                    area.size.width * (item.x as f32 / layout::COLUMNS as f32),
                    px(item.y as f32 * ROW),
                )
        });
        view.selected = place.map(|item| item.id);
        view.hold = Some(Hold {
            id: panel.id,
            resize,
            new: place.is_none(),
            next: base.clone(),
            size: place.map_or((panel.w.1, panel.h.1), |item| (item.w, item.h)),
            base,
            grab,
            start: event.position,
            at: event.position,
            moved: false,
        });
        cx.notify();
    }

    fn drag_panel(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(view) = self.layout_view.as_mut() else {
            return;
        };
        let Some(mut hold) = view.hold.clone() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            // It was let go outside the window.
            self.drop_panel(cx);
            return;
        }
        hold.at = event.position;
        let way = event.position - hold.start;
        hold.moved |= f32::from(way.x).abs() + f32::from(way.y).abs() > 4.0;
        if hold.moved {
            view.scroll_at(event.position);
            let next = view.next(&hold);
            if next != hold.next {
                let shown = std::mem::replace(&mut hold.next, next);
                view.glide_from(&shown);
            }
        }
        view.hold = Some(hold);
        cx.notify();
    }

    fn drop_panel(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.layout_view.as_mut() else {
            return;
        };
        let Some(hold) = view.hold.take() else {
            return;
        };
        let next = if hold.moved {
            hold.next
        } else if hold.new {
            layout::find(hold.id).map_or(hold.next, |panel| layout::add(&hold.base, panel))
        } else {
            cx.notify();
            return;
        };
        view.selected = next
            .iter()
            .find(|item| item.id == hold.id)
            .map(|item| item.id);
        self.save_layout(Some(&next), cx);
        // It is already where the pointer left it.
        if let Some(view) = self.layout_view.as_mut()
            && hold.moved
        {
            view.before.clear();
        }
        cx.notify();
    }
}

impl LayoutView {
    fn glide_from(&mut self, shown: &Layout) {
        self.before = shown.iter().map(|item| (item.id, item.clone())).collect();
        self.seq += 1;
    }

    /// The page with the held panel where the pointer has it.
    fn next(&self, hold: &Hold) -> Layout {
        let area = self.area.get();
        let column = (f32::from(area.size.width) / layout::COLUMNS as f32).max(1.0);
        let cells = |way: Pixels, each: f32| (f32::from(way) / each).round() as i32;
        if hold.resize {
            let way = hold.at - hold.start;
            let Some(item) = hold.base.iter().find(|item| item.id == hold.id) else {
                return hold.base.clone();
            };
            return layout::put(
                &hold.base,
                Placed {
                    w: (item.w + cells(way.x, column)).min(layout::COLUMNS - item.x),
                    h: item.h + cells(way.y, ROW),
                    ..item.clone()
                },
            );
        }
        // Over the list on the left it is taken off the page.
        if hold.at.x < area.origin.x {
            return layout::remove(&hold.base, hold.id);
        }
        let corner = hold.at - hold.grab - area.origin;
        layout::put(
            &hold.base,
            Placed {
                id: hold.id,
                x: cells(corner.x, column),
                y: cells(corner.y, ROW),
                w: hold.size.0,
                h: hold.size.1,
            },
        )
    }

    /// Near the upper or lower edge the page moves along.
    fn scroll_at(&self, at: Point<Pixels>) {
        let (view, mut offset) = (self.scroll.bounds(), self.scroll.offset());
        if at.y < view.top() + px(32.0) {
            offset.y = (offset.y + px(12.0)).min(px(0.0));
        } else if at.y > view.bottom() - px(32.0) {
            offset.y -= px(12.0);
        } else {
            return;
        }
        self.scroll.set_offset(offset);
    }
}

fn tiny(
    id: impl Into<SharedString>,
    label: &'static str,
    about: &'static str,
    p: &Palette,
) -> Stateful<Div> {
    widgets::secondary_button_sized(id, label, p, 13.0, 10.0, 4.0)
        .flex_none()
        .aria_label(about)
        .tooltip(pages::ports::tip(about, p))
}

/// A rough picture of what a panel holds.
fn sketch(kind: Sketch, p: &Palette) -> Div {
    let ink = widgets::with_alpha(p.muted, 0x55);
    let area = div().w_full().flex_1().min_h(px(0.0)).overflow_hidden();
    let line = |share: f32| div().h(px(4.0)).w(relative(share)).rounded(px(2.0)).bg(ink);
    match kind {
        Sketch::Line => area.child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let mut path = PathBuilder::stroke(px(1.5));
                    for (index, y) in [0.7, 0.4, 0.55, 0.2, 0.45, 0.3, 0.5].iter().enumerate() {
                        let at = bounds.origin
                            + point(
                                bounds.size.width * (index as f32 / 6.0),
                                bounds.size.height * *y,
                            );
                        if index == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, ink);
                    }
                },
            )
            .size_full(),
        ),
        Sketch::Bars => {
            area.flex()
                .items_end()
                .gap(px(4.0))
                .children([0.4, 0.75, 0.5, 1.0, 0.65, 0.85].map(|high: f32| {
                    div()
                        .flex_1()
                        .max_w(px(18.0))
                        .h(relative(high))
                        .rounded(px(2.0))
                        .bg(ink)
                }))
        }
        Sketch::Figures => area.flex().gap(px(16.0)).children([0, 1, 2].map(|_| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(div().w(px(28.0)).h(px(10.0)).rounded(px(2.0)).bg(ink))
                .child(div().w(px(20.0)).h(px(4.0)).rounded(px(2.0)).bg(ink))
        })),
        Sketch::List => area
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children([0.9, 0.7, 0.85, 0.6, 0.8].map(line)),
        Sketch::Text => area
            .flex()
            .flex_col()
            .gap(px(5.0))
            .children([1.0, 0.95, 1.0, 0.6].map(line)),
        Sketch::Play => area
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(line(0.5))
            .child(
                div()
                    .w(px(64.0))
                    .h(px(18.0))
                    .rounded(px(5.0))
                    .bg(rgb(p.accent)),
            )
            .child(line(0.8)),
    }
}

/// Puts a tile at a place of the grid, which may lie between two cells while it glides.
fn placed<E: Styled>(el: E, x: f32, y: f32, w: f32, h: f32) -> E {
    let columns = layout::COLUMNS as f32;
    el.left(relative(x / columns))
        .top(px(y * ROW))
        .w(relative(w / columns))
        .h(px(h * ROW))
}

fn tile(
    view: &LayoutView,
    item: &Placed,
    panel: &'static Panel,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let held = view.hold.as_ref().filter(|hold| hold.id == item.id);
    let on = view.selected == Some(item.id);
    let card = div()
        .id(SharedString::from(format!("layout-tile-{}", item.id)))
        .role(Role::Button)
        .aria_label(panel.name)
        .relative()
        .size_full()
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(if on { p.accent } else { p.line }))
        .cursor(if held.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        })
        .hover(|style| style.border_color(rgb(p.accent)))
        .px(px(10.0))
        .py(px(7.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex_none()
                .pr(px(16.0))
                .truncate()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(panel.name),
        )
        .child(sketch(panel.sketch, p))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.hold_panel(panel, false, event, cx);
            }),
        )
        .pad_focus_ring(10.0)
        .when(on, |card| {
            let id = item.id;
            card.child(
                div()
                    .id("layout-tile-remove")
                    .absolute()
                    .top(px(3.0))
                    .right(px(3.0))
                    .size(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.panel2)))
                    .tooltip(pages::ports::tip("Take it off the page", p))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(view) = this.layout_view.as_mut() {
                                view.selected = Some(id);
                            }
                            this.step_layout(Step::Remove, cx);
                        }),
                    )
                    .child(
                        svg()
                            .path("icons/win-close.svg")
                            .size(px(9.0))
                            .text_color(rgb(p.muted)),
                    ),
            )
        })
        .when(panel.resizes(), |card| {
            card.child(
                div()
                    .id(SharedString::from(format!("layout-size-{}", item.id)))
                    .absolute()
                    .bottom(px(0.0))
                    .right(px(0.0))
                    .size(px(20.0))
                    .cursor(CursorStyle::ResizeUpLeftDownRight)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.hold_panel(panel, true, event, cx);
                        }),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(4.0))
                            .right(px(4.0))
                            .size(px(8.0))
                            .border_b_2()
                            .border_r_2()
                            .rounded_br(px(3.0))
                            .border_color(rgb(if on { p.accent } else { p.muted })),
                    ),
            )
        });
    let (x, y, w, h) = (item.x as f32, item.y as f32, item.w as f32, item.h as f32);
    let place = div().absolute().p(px(4.0)).child(card);
    // The held one is drawn where the pointer is; see `floating`.
    if held.is_some_and(|hold| hold.moved && !hold.resize) {
        return placed(place, x, y, w, h).opacity(0.0).into_any_element();
    }
    let from = view.before.get(item.id).filter(|from| *from != item);
    let Some(from) = from else {
        return placed(place, x, y, w, h).into_any_element();
    };
    let (fx, fy, fw, fh) = (from.x as f32, from.y as f32, from.w as f32, from.h as f32);
    place
        .with_animation(
            SharedString::from(format!("layout-glide-{}-{}", item.id, view.seq)),
            Animation::new(Duration::from_millis(140))
                .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                .with_max_fps(60.0),
            move |el, t| {
                let at = |from: f32, to: f32| from + (to - from) * t;
                placed(el, at(fx, x), at(fy, y), at(fw, w), at(fh, h))
            },
        )
        .into_any_element()
}

/// The panel under the pointer and the place it would drop into.
fn floating(view: &LayoutView, p: &Palette) -> Option<(AnyElement, Option<AnyElement>)> {
    let hold = view
        .hold
        .as_ref()
        .filter(|hold| hold.moved && !hold.resize)?;
    let panel = layout::find(hold.id)?;
    let area = view.area.get();
    let corner = hold.at - hold.grab;
    let width = area.size.width * (hold.size.0 as f32 / layout::COLUMNS as f32);
    let card = gpui::deferred(
        gpui::anchored().position(corner).child(
            div()
                .w(width)
                .h(px(hold.size.1 as f32 * ROW))
                .p(px(4.0))
                .child(
                    div()
                        .size_full()
                        .overflow_hidden()
                        .rounded(px(10.0))
                        .bg(rgb(p.panel))
                        .map(|card| widgets::floating(card, p))
                        .border_1()
                        .border_color(rgb(p.accent))
                        .px(px(10.0))
                        .py(px(7.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .cursor(CursorStyle::ClosedHand)
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(panel.name),
                        )
                        .child(sketch(panel.sketch, p)),
                ),
        ),
    )
    .into_any_element();
    let gap = hold
        .next
        .iter()
        .find(|item| item.id == hold.id)
        .map(|item| {
            placed(
                div().absolute().p(px(4.0)),
                item.x as f32,
                item.y as f32,
                item.w as f32,
                item.h as f32,
            )
            .child(
                div()
                    .size_full()
                    .rounded(px(10.0))
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(p.accent))
                    .bg(widgets::with_alpha(p.accent, 0x18)),
            )
            .into_any_element()
        });
    Some((card, gap))
}

/// A preset as a small drawing of its page.
fn preset_card(
    id: String,
    name: AnyElement,
    layout: &Layout,
    on: bool,
    p: &Palette,
) -> Stateful<Div> {
    let rows = layout::rows(layout).max(1) as f32;
    let columns = layout::COLUMNS as f32;
    let mut picture = div().relative().w_full().h(px(64.0));
    for item in layout {
        picture = picture.child(
            div()
                .absolute()
                .left(relative(item.x as f32 / columns))
                .top(relative(item.y as f32 / rows))
                .w(relative(item.w as f32 / columns))
                .h(relative(item.h as f32 / rows))
                .p(px(1.0))
                .child(
                    div()
                        .size_full()
                        .rounded(px(2.0))
                        .bg(if item.id == "continue" {
                            widgets::with_alpha(p.accent, 0xB0)
                        } else {
                            widgets::with_alpha(p.muted, 0x55)
                        }),
                ),
        );
    }
    div()
        .id(SharedString::from(id))
        .role(Role::Button)
        .cursor_pointer()
        .relative()
        .flex_none()
        .w(px(128.0))
        .p(px(8.0))
        .rounded(px(10.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(if on { p.accent } else { p.line }))
        .hover(|style| style.border_color(rgb(p.accent)))
        .child(picture)
        .child(
            div()
                .mt(px(6.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .when(on, |line| {
                    line.font_weight(FontWeight::SEMIBOLD).child(
                        svg()
                            .path("icons/check.svg")
                            .flex_none()
                            .size(px(10.0))
                            .text_color(rgb(p.accent)),
                    )
                })
                .child(div().flex_1().min_w(px(0.0)).truncate().child(name)),
        )
}

fn presets(
    app: &LauncherApp,
    page: Page,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mut row = div()
        .id("layout-presets")
        .flex()
        .gap(px(8.0))
        .overflow_x_scroll();
    for (index, preset) in layout::presets(page).enumerate() {
        let made = preset.layout();
        row = row.child(
            preset_card(
                format!("layout-preset-{index}"),
                preset.name.into_any_element(),
                &made,
                made == *shown,
                p,
            )
            .aria_label(preset.name)
            .tooltip(pages::ports::tip(preset.about, p))
            .on_click(cx.listener(move |this, _, _, cx| this.save_layout(Some(&made), cx)))
            .pad_focus_ring(10.0),
        );
    }
    for (index, (name, made)) in layout::own_presets(&app.snapshot.settings, page)
        .into_iter()
        .enumerate()
    {
        let gone = name.clone();
        row = row.child(
            preset_card(
                format!("layout-own-{index}"),
                super::language::as_is(name.clone()).into_any_element(),
                &made,
                made == *shown,
                p,
            )
            .aria_label(name)
            .on_click(cx.listener(move |this, _, _, cx| this.save_layout(Some(&made), cx)))
            .pad_focus_ring(10.0)
            .child(
                div()
                    .id(SharedString::from(format!("layout-own-delete-{index}")))
                    .role(Role::Button)
                    .aria_label("Delete this preset")
                    .absolute()
                    .top(px(4.0))
                    .right(px(4.0))
                    .size(px(22.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .bg(rgb(p.panel))
                    .hover(|style| style.bg(rgb(p.panel2)))
                    .tooltip(pages::ports::tip("Delete this preset", p))
                    .child(
                        svg()
                            .path("icons/trash.svg")
                            .size(px(12.0))
                            .text_color(rgb(p.muted)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let change = layout::delete_preset(&this.snapshot.settings, page, &gone);
                        this.change_layouts(change, cx);
                    }))
                    .pad_focus_ring(6.0),
            ),
        );
    }
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(widgets::eyebrow("PRESETS", p))
        .child(row)
}

/// Whose page it is, and what can be done with it as a whole.
fn toolbar(
    app: &LauncherApp,
    view: &LayoutView,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let page = view.target.page();
    let mut bar = div()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(pages::segments(
            "layout-page",
            &[
                ("Play page", page == Page::Play),
                ("Port page", page == Page::Port),
            ],
            p,
            cx,
            |this, index, cx| {
                let port = this.layout_view.as_ref().and_then(|view| view.port.clone());
                let target = if index == 0 {
                    Target::Play
                } else {
                    this.port_target(port.as_deref())
                };
                this.pick_layout(target, cx);
            },
        ));
    let mut own = false;
    if page == Page::Port {
        let settings = &app.snapshot.settings;
        let mut rows: Vec<_> = app.ports.rows.iter().filter(|row| row.installed).collect();
        rows.sort_by_key(|row| row.name.to_lowercase());
        let mut ids = vec![Target::Ports];
        let mut options = vec![("All ports".to_owned(), view.target == Target::Ports)];
        for row in rows {
            let target = Target::Port(row.id.clone());
            let on = view.target == target;
            options.push((
                if layout::has_own(settings, &row.id) {
                    format!("{} \u{b7} own layout", row.name)
                } else {
                    row.name.clone()
                },
                on,
            ));
            ids.push(target);
        }
        let label = match &view.target {
            Target::Port(id) => {
                own = layout::has_own(settings, id);
                port_screen::port_name(app, id)
            }
            _ => "All ports".to_owned(),
        };
        bar = bar.child(dropdown::choice(
            app,
            "layout-port",
            220.0,
            label,
            "Whose layout",
            options,
            p,
            cx,
            move |this, index, cx| {
                if let Some(target) = ids.get(index) {
                    this.pick_layout(target.clone(), cx);
                }
            },
        ));
        if let Target::Port(_) = &view.target {
            bar = bar.child(widgets::meta_text(
                if own {
                    "This port has its own layout."
                } else {
                    "Change something, and this port gets its own layout."
                },
                p,
            ));
        }
    }
    let single = matches!(view.target, Target::Port(_));
    let undo = widgets::secondary_button("layout-undo", "Undo", p);
    bar.child(div().flex_1())
        .child(if view.undo.is_empty() {
            widgets::disabled(undo)
        } else {
            undo.on_click(cx.listener(|this, _, _, cx| this.undo_layout(cx)))
                .pad_focus()
        })
        .when(!single || own, |bar| {
            bar.child(
                widgets::secondary_button(
                    "layout-reset",
                    if single {
                        "Use the one for all ports"
                    } else {
                        "Back to standard"
                    },
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| this.save_layout(None, cx)))
                .pad_focus(),
            )
        })
        .child(
            widgets::secondary_icon_button("layout-save", "icons/save.svg", "Save as preset", p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.queue_dialog(DialogState::prompt(
                        "Save as preset",
                        "It keeps which panels are on the page, where they are and how large.",
                        &["Name"],
                        &[""],
                        "Save",
                        DialogAction::SaveLayoutPreset,
                    ));
                    cx.notify();
                }))
                .pad_focus(),
        )
}

/// The selected panel's buttons, which do without dragging.
fn selected_bar(view: &LayoutView, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let bar = div()
        .flex_none()
        .min_h(px(36.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.0));
    let Some(panel) = view.selected.and_then(layout::find) else {
        return bar.child(widgets::meta_text(
            "Drag a panel to move it, and its lower right corner to resize it. Drag it to the left to take it off.",
            p,
        ));
    };
    let mut bar = bar.child(
        div()
            .mr(px(8.0))
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.text))
            .child(panel.name),
    );
    let mut steps = vec![
        ("layout-left", "\u{2190}", "Move left", Step::Move(-1, 0)),
        ("layout-right", "\u{2192}", "Move right", Step::Move(1, 0)),
        ("layout-up", "\u{2191}", "Move up", Step::Move(0, -1)),
        ("layout-down", "\u{2193}", "Move down", Step::Move(0, 1)),
    ];
    if panel.w.0 < panel.w.2 {
        steps.push((
            "layout-narrow",
            "Narrower",
            "One column less",
            Step::Size(-1, 0),
        ));
        steps.push(("layout-wide", "Wider", "One column more", Step::Size(1, 0)));
    }
    if panel.h.0 < panel.h.2 {
        steps.push(("layout-short", "Shorter", "One row less", Step::Size(0, -1)));
        steps.push(("layout-tall", "Taller", "One row more", Step::Size(0, 1)));
    }
    steps.push((
        "layout-remove",
        "Take off",
        "Take it off the page",
        Step::Remove,
    ));
    for (id, label, about, step) in steps {
        bar = bar.child(
            tiny(id, label, about, p)
                .on_click(cx.listener(move |this, _, _, cx| this.step_layout(step, cx)))
                .pad_focus(),
        );
    }
    bar
}

/// The panels that are not on the page yet.
fn side(
    view: &LayoutView,
    page: Page,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let taking_off = view.hold.as_ref().is_some_and(|hold| {
        hold.moved && !hold.new && !hold.next.iter().any(|item| item.id == hold.id)
    });
    let mut menu = div()
        .id("layout-side")
        .flex_none()
        .w(px(SIDE))
        .h_full()
        .overflow_y_scroll()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .border_r_1()
        .border_color(rgb(p.line))
        .when(taking_off, |menu| {
            menu.bg(widgets::with_alpha(p.accent, 0x18))
        })
        .child(div().mb(px(4.0)).child(widgets::eyebrow(
            if taking_off {
                "LET GO TO TAKE IT OFF"
            } else {
                "PANELS TO ADD"
            },
            p,
        )));
    let mut left = 0;
    for panel in layout::PANELS {
        if !panel.on(page) || shown.iter().any(|item| item.id == panel.id) {
            continue;
        }
        left += 1;
        menu = menu.child(
            div()
                .id(SharedString::from(format!("layout-add-{}", panel.id)))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Add {}", panel.name)))
                .cursor(CursorStyle::OpenHand)
                .flex_none()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.line))
                .hover(|style| style.border_color(rgb(p.accent)))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(panel.name),
                        )
                        .child(widgets::meta_text(panel.about, p)),
                )
                .child(
                    svg()
                        .path("icons/plus.svg")
                        .flex_none()
                        .size(px(12.0))
                        .text_color(rgb(p.muted)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.hold_panel(panel, false, event, cx);
                    }),
                )
                .pad_focus_ring(10.0),
        );
    }
    menu.when(left == 0, |menu| {
        menu.child(widgets::meta_text("Every panel is on the page.", p))
    })
}

fn board(
    view: &LayoutView,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Stateful<Div> {
    let area = view.area.clone();
    let mut page = div()
        .relative()
        .w_full()
        // Room below to drop on.
        .h(px((layout::rows(shown) + 5) as f32 * ROW))
        .child(
            canvas(move |bounds, _, _| area.set(bounds), |_, (), _, _| {})
                .absolute()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .children((0..layout::COLUMNS).map(|_| {
                    div().flex_1().h_full().px(px(4.0)).child(
                        div()
                            .size_full()
                            .rounded(px(6.0))
                            .bg(widgets::with_alpha(p.muted, 0x0D)),
                    )
                })),
        );
    let (held, gap) = floating(view, p).unzip();
    page = page.children(gap.flatten());
    for item in shown {
        if let Some(panel) = layout::find(item.id) {
            page = page.child(tile(view, item, panel, p, cx));
        }
    }
    div()
        .id("layout-board")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .track_scroll(&view.scroll)
        .child(page)
        .children(held)
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.layout_view.clone() else {
        return div().into_any_element();
    };
    let app = &*app;
    let page = view.target.page();
    let shown = match &view.hold {
        Some(hold) if hold.moved => hold.next.clone(),
        _ => app.edited_layout(),
    };
    let body = div()
        .size_full()
        .flex()
        .on_mouse_move(cx.listener(|this, event, _, cx| this.drag_panel(event, cx)))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.drop_panel(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.drop_panel(cx)),
        )
        .child(widgets::slide(
            side(&view, page, &shown, p, cx).relative(),
            "layout-open-side",
            0,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(widgets::rise(
                    toolbar(app, &view, p, cx).relative(),
                    "layout-open-toolbar",
                    1,
                ))
                .child(widgets::rise(
                    presets(app, page, &shown, p, cx).relative(),
                    "layout-open-presets",
                    3,
                ))
                .child(widgets::rise(
                    selected_bar(&view, p, cx).relative(),
                    "layout-open-selected",
                    5,
                ))
                .child(widgets::rise(
                    board(&view, &shown, p, cx).relative(),
                    "layout-open-board",
                    6,
                )),
        );
    // The gear from the button turns once while the editor opens.
    let gear = div().child(
        gpui::svg()
            .path("icons/gear.svg")
            .size(px(24.0))
            .text_color(rgb(p.text))
            .with_animation(
                "layout-open-gear",
                gpui::Animation::new(std::time::Duration::from_millis(500))
                    .with_easing(|t| 1.0 - (1.0 - t).powi(3))
                    .with_max_fps(60.0),
                |gear, t| {
                    gear.with_transformation(gpui::Transformation::rotate(gpui::percentage(t)))
                },
            ),
    );
    port_screen::shell(
        app,
        "Arrange your pages".to_owned(),
        vec![gear],
        None,
        "Every change is saved at once.",
        "layout-done",
        body,
        p,
        cx,
    )
}
