//! Where the player arranges the panels of the Play page and of the ports' pages: the
//! page itself to drag and resize on, the panels to choose from, and presets.

use crate::ui::language::ParentElement;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, CursorStyle, Div, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Role, ScrollHandle,
    SharedString, Stateful, canvas, div, point, px, relative, rgb, svg,
};
use serde_json::Value;
use vl_services::layout::{self, Change, Layout, Page, Panel, Placed, Target};
use vl_services::ports::PortRow;

use super::actions::{DialogAction, DialogState};
use super::app::LauncherApp;
use super::pad::PadFocusExt;
use super::palette::Palette;
use super::panels::{self, GAP, PITCH};
use super::{dropdown, pages, port_screen, widgets};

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
    /// Its size, and how far the pointer is from its top left corner, or from the lower right
    /// one while it is resized.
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
    /// Where the page and the top of each of its rows are in the window.
    area: Rc<Cell<Bounds<Pixels>>>,
    tops: Rc<RefCell<Vec<f32>>>,
    scroll: ScrollHandle,
    /// Where each panel was before the last change, so it glides from there.
    before: HashMap<&'static str, Placed>,
    seq: usize,
    /// The list on the left lies over the page, in a window that is too narrow for both.
    open: bool,
    /// The list on the left shows the presets.
    presets: bool,
    /// The finished page is shown instead of the editor.
    preview: bool,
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
            tops: Rc::default(),
            scroll: ScrollHandle::new(),
            before: HashMap::new(),
            seq: 0,
            open: false,
            presets: false,
            preview: false,
        };
        if page == Page::Port {
            view.target = self.port_target(view.port.as_deref());
        }
        self.layout_view = Some(view);
        cx.notify();
    }

    /// The port the panels of the edited page are about.
    fn layout_row(&self, view: &LayoutView) -> Option<&PortRow> {
        match &view.target {
            Target::Play => pages::play::shown_port(self),
            Target::Port(id) => self.ports.find(id),
            Target::Ports => view
                .port
                .as_deref()
                .and_then(|id| self.ports.find(id))
                .or_else(|| self.ports.rows.iter().find(|row| row.installed)),
        }
    }

    fn toggle_layout_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.layout_view.as_mut() {
            view.preview = !view.preview;
            view.hold = None;
            view.before.clear();
        }
        self.open_dropdown = None;
        super::pad::reset_focus();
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
        if view.preview {
            if keys.key == "escape" {
                self.toggle_layout_preview(cx);
                return true;
            }
            return false;
        }
        if keys.key == "escape" && (view.hold.take().is_some() || view.selected.take().is_some()) {
            cx.notify();
            return true;
        }
        if keys.key == "escape" && std::mem::take(&mut view.open) {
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
        let place = base.iter().find(|item| item.id == panel.id);
        let grab = place.map_or(point(px(24.0), px(16.0)), |item| {
            event.position
                - if resize {
                    view.corner(item.x + item.w, item.y + item.h) - point(px(GAP), px(GAP))
                } else {
                    view.corner(item.x, item.y)
                }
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
            // The list makes room for what was taken from it.
            view.open &= !hold.new;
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

    /// From one column to the next.
    fn column(&self) -> f32 {
        ((f32::from(self.area.get().size.width) + GAP) / layout::COLUMNS as f32).max(1.0)
    }

    /// Where a cell of the grid begins in the window.
    fn corner(&self, x: i32, y: i32) -> Point<Pixels> {
        let area = self.area.get();
        let tops = self.tops.borrow();
        point(
            area.origin.x + px(x as f32 * self.column()),
            px(tops
                .get(y.max(0) as usize)
                .copied()
                .unwrap_or(f32::from(area.origin.y) + y as f32 * PITCH)),
        )
    }

    fn row_at(&self, y: Pixels) -> i32 {
        nearest_row(&self.tops.borrow(), f32::from(y))
    }

    /// The page with the held panel where the pointer has it.
    fn next(&self, hold: &Hold) -> Layout {
        let area = self.area.get();
        let column = |x: Pixels| (f32::from(x - area.origin.x) / self.column()).round() as i32;
        let corner = hold.at - hold.grab;
        if hold.resize {
            let Some(item) = hold.base.iter().find(|item| item.id == hold.id) else {
                return hold.base.clone();
            };
            return layout::put(
                &hold.base,
                Placed {
                    w: (column(corner.x + px(GAP)) - item.x).min(layout::COLUMNS - item.x),
                    h: self.row_at(corner.y + px(GAP)) - item.y,
                    ..item.clone()
                },
            );
        }
        // Over the list on the left it is taken off the page.
        if hold.at.x < area.origin.x {
            return layout::remove(&hold.base, hold.id);
        }
        layout::put(
            &hold.base,
            Placed {
                id: hold.id,
                x: column(corner.x),
                y: self.row_at(corner.y),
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

/// The real panel, only to look at.
fn face(
    app: &LauncherApp,
    view: &LayoutView,
    panel: &'static Panel,
    rows: i32,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let row = app.layout_row(view);
    super::pad::without_targets(|| panels::card(app, view.target.page(), panel, rows, row, p, cx))
}

/// Lies over a panel and takes the pointer, so the panel's own buttons do nothing here.
fn cover(handle: Stateful<Div>, cx: &mut Context<LauncherApp>) -> Div {
    // The focus ring makes the handle `relative`, so its place is given by a box around it.
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .child(
            handle
                .size_full()
                .block_mouse_except_scroll()
                // For a click that ends before the next frame, and for the controller.
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.drop_panel(cx)),
                ),
        )
}

fn tile(
    app: &LauncherApp,
    view: &LayoutView,
    item: &Placed,
    panel: &'static Panel,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> AnyElement {
    let spot = panels::place(div(), item);
    // The held one is drawn where the pointer is, see `floating`; here is where it would drop.
    if view
        .hold
        .as_ref()
        .is_some_and(|hold| hold.id == item.id && hold.moved && !hold.resize)
    {
        return spot
            .child(
                div()
                    .flex_1()
                    .rounded(px(16.0))
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(p.accent))
                    .bg(widgets::with_alpha(p.accent, 0x18)),
            )
            .into_any_element();
    }
    let on = view.selected == Some(item.id);
    let handle = div()
        .id(SharedString::from(format!("layout-tile-{}", item.id)))
        .group("layout-tile")
        .role(Role::Button)
        .aria_label(panel.name)
        .rounded(px(16.0))
        .border_1()
        .border_color(if on {
            rgb(p.accent)
        } else {
            widgets::with_alpha(p.accent, 0)
        })
        .cursor(CursorStyle::OpenHand)
        .hover(|style| style.border_color(rgb(p.accent)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.hold_panel(panel, false, event, cx);
            }),
        )
        .pad_focus_ring(16.0)
        .when(on, |card| {
            let id = item.id;
            card.child(
                div()
                    .id("layout-tile-remove")
                    .absolute()
                    .top(px(8.0))
                    .right(px(8.0))
                    .size(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .bg(rgb(p.panel2))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.line)))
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
                            .size(px(10.0))
                            .text_color(rgb(p.text)),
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
                    .size(px(28.0))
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
                            .bottom(px(5.0))
                            .right(px(5.0))
                            .size(px(12.0))
                            .border_b_2()
                            .border_r_2()
                            .rounded_br(px(8.0))
                            .border_color(if on {
                                rgb(p.accent)
                            } else {
                                widgets::with_alpha(p.muted, 0x66)
                            })
                            .group_hover("layout-tile", |style| style.border_color(rgb(p.accent))),
                    ),
            )
        });
    let spot = spot
        .child(face(app, view, panel, item.h, p, cx))
        .child(cover(handle, cx));
    let from = view
        .before
        .get(item.id)
        .filter(|from| (from.x, from.y) != (item.x, item.y));
    let Some(from) = from else {
        return spot.into_any_element();
    };
    let way = (
        (from.x - item.x) as f32 * view.column(),
        (from.y - item.y) as f32 * PITCH,
    );
    spot.with_animation(
        SharedString::from(format!("layout-glide-{}-{}", item.id, view.seq)),
        Animation::new(Duration::from_millis(140))
            .with_easing(|t| 1.0 - (1.0 - t).powi(3))
            .with_max_fps(60.0),
        move |el, t| el.left(px(way.0 * (1.0 - t))).top(px(way.1 * (1.0 - t))),
    )
    .into_any_element()
}

/// The panel under the pointer.
fn floating(
    app: &LauncherApp,
    view: &LayoutView,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Option<AnyElement> {
    let hold = view
        .hold
        .as_ref()
        .filter(|hold| hold.moved && !hold.resize)?;
    let panel = layout::find(hold.id)?;
    Some(
        gpui::deferred(
            gpui::anchored().position(hold.at - hold.grab).child(
                div()
                    .w(px(hold.size.0 as f32 * view.column() - GAP))
                    .h(px(panels::height(hold.size.1)))
                    .flex()
                    .flex_col()
                    .child(
                        widgets::floating(face(app, view, panel, hold.size.1, p, cx), p)
                            .border_color(rgb(p.accent)),
                    ),
            ),
        )
        .into_any_element(),
    )
}

/// The row that begins closest to `y`. A panel with much to say makes its rows higher, so they are
/// measured instead of counted.
fn nearest_row(tops: &[f32], y: f32) -> i32 {
    tops.iter()
        .enumerate()
        .min_by(|a, b| (a.1 - y).abs().total_cmp(&(b.1 - y).abs()))
        .map_or(0, |(row, _)| row as i32)
}

/// A layout as a small drawing of its page.
pub(super) fn sketch(layout: &Layout, height: f32, p: &Palette) -> Div {
    let rows = layout::rows(layout).max(1) as f32;
    let columns = layout::COLUMNS as f32;
    let mut picture = div().relative().w_full().h(px(height));
    for item in layout {
        // The Play button and the charts stand out, like on the page.
        let color = match item.id {
            "continue" => widgets::with_alpha(p.accent, 0xC0),
            "week" | "last_session" | "speed" | "board" | "time" | "most" | "cards" => {
                widgets::with_alpha(widgets::chart_ink(p), 0x80)
            }
            _ => widgets::with_alpha(p.muted, 0x44),
        };
        picture = picture.child(
            div()
                .absolute()
                .left(relative(item.x as f32 / columns))
                .top(relative(item.y as f32 / rows))
                .w(relative(item.w as f32 / columns))
                .h(relative(item.h as f32 / rows))
                .p(px(1.5))
                .child(div().size_full().rounded(px(3.0)).bg(color)),
        );
    }
    picture
}

/// A preset as a small drawing of its page.
fn preset_card(
    id: String,
    name: AnyElement,
    layout: &Layout,
    on: bool,
    p: &Palette,
) -> Stateful<Div> {
    widgets::panel_card(p, 12.0)
        .id(SharedString::from(id))
        .role(Role::Button)
        .cursor_pointer()
        .relative()
        .min_w(px(0.0))
        .p(px(10.0))
        .when(on, |card| card.border_color(rgb(p.accent)))
        .hover(|style| style.border_color(rgb(p.accent)))
        .child(sketch(layout, 84.0, p))
        .child(
            div()
                .mt(px(8.0))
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
    let mut cards = div().w_full().grid().grid_cols(2).gap(px(8.0));
    for (index, preset) in layout::presets(page).enumerate() {
        let made = preset.layout();
        cards = cards.child(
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
            .pad_focus_ring(12.0),
        );
    }
    for (index, (name, made)) in layout::own_presets(&app.snapshot.settings, page)
        .into_iter()
        .enumerate()
    {
        let gone = name.clone();
        cards = cards.child(
            preset_card(
                format!("layout-own-{index}"),
                super::language::as_is(name.clone()).into_any_element(),
                &made,
                made == *shown,
                p,
            )
            .aria_label(name)
            .on_click(cx.listener(move |this, _, _, cx| this.save_layout(Some(&made), cx)))
            .pad_focus_ring(12.0)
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
                    .bg(rgb(p.panel2))
                    .hover(|style| style.bg(rgb(p.line)))
                    .tooltip(pages::ports::tip("Delete this preset", p))
                    .child(
                        svg()
                            .path("icons/trash.svg")
                            .size(px(12.0))
                            .text_color(rgb(p.text)),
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
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(cards)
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

/// Whose page it is.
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
    bar.child(div().flex_1())
        .when((!single || own) && !view.preview, |bar| {
            bar.child(
                widgets::ghost_button_sized(
                    "layout-reset",
                    if single {
                        "Use the one for all ports"
                    } else {
                        "Back to standard"
                    },
                    p,
                    13.0,
                    12.0,
                    6.0,
                )
                .on_click(cx.listener(|this, _, _, cx| this.save_layout(None, cx)))
                .pad_focus(),
            )
        })
}

/// Undo and the way to the finished page and back.
fn head_buttons(
    view: &LayoutView,
    beside: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let undo = widgets::secondary_button("layout-undo", "Undo", p);
    let (icon, label) = if view.preview {
        ("icons/sliders.svg", "Back to editing")
    } else {
        ("icons/eye.svg", "Preview")
    };
    div()
        .flex_none()
        .flex()
        .gap(px(8.0))
        .when(!view.preview && !beside, |row| {
            row.child(
                widgets::secondary_icon_button("layout-list", "icons/plus.svg", "Add panels", p)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(view) = this.layout_view.as_mut() {
                            view.open = !view.open;
                        }
                        cx.notify();
                    }))
                    .pad_focus(),
            )
        })
        .when(!view.preview, |row| {
            row.child(if view.undo.is_empty() {
                widgets::disabled(undo)
            } else {
                undo.on_click(cx.listener(|this, _, _, cx| this.undo_layout(cx)))
                    .pad_focus()
            })
        })
        .child(
            widgets::secondary_icon_button("layout-preview", icon, label, p)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_layout_preview(cx)))
                .pad_focus(),
        )
}

/// The selected panel's buttons, which do without dragging. They float over the page.
fn selected_bar(
    view: &LayoutView,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let bar = widgets::floating(div(), p)
        .occlude()
        .max_w_full()
        .rounded(px(14.0))
        .bg(rgb(p.panel))
        .px(px(12.0))
        .py(px(6.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(4.0));
    let chosen = view.selected.and_then(|id| {
        let item = shown.iter().find(|item| item.id == id)?;
        Some((layout::find(id)?, item))
    });
    let Some((panel, item)) = chosen else {
        return bar.child(widgets::meta_text(
            "Drag a panel to move it, and its lower right corner to resize it. Drag it to the left to take it off.",
            p,
        ));
    };
    let key = |id: &'static str, label: &'static str, about: &'static str, step: Step| {
        widgets::ghost_button_sized(id, label, p, 13.0, 8.0, 4.0)
            .flex_none()
            .aria_label(about)
            .tooltip(pages::ports::tip(about, p))
            .on_click(cx.listener(move |this, _, _, cx| this.step_layout(step, cx)))
            .pad_focus()
    };
    let split = || {
        div()
            .flex_none()
            .mx(px(4.0))
            .w(px(1.0))
            .h(px(18.0))
            .bg(rgb(p.line))
    };
    let size = |label: &'static str, value: i32| {
        div()
            .flex_none()
            .flex()
            .gap(px(4.0))
            .text_size(px(11.0))
            .text_color(rgb(p.muted))
            .child(label)
            .child(
                div()
                    .min_w(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(value.to_string()),
            )
    };
    let mut bar = bar
        .child(
            div()
                .mr(px(4.0))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(panel.name),
        )
        .child(split())
        .child(key(
            "layout-left",
            "\u{2190}",
            "Move left",
            Step::Move(-1, 0),
        ))
        .child(key(
            "layout-right",
            "\u{2192}",
            "Move right",
            Step::Move(1, 0),
        ))
        .child(key("layout-up", "\u{2191}", "Move up", Step::Move(0, -1)))
        .child(key(
            "layout-down",
            "\u{2193}",
            "Move down",
            Step::Move(0, 1),
        ));
    if panel.w.0 < panel.w.2 {
        bar = bar
            .child(split())
            .child(size("Width", item.w))
            .child(key(
                "layout-narrow",
                "\u{2212}",
                "One column less",
                Step::Size(-1, 0),
            ))
            .child(key("layout-wide", "+", "One column more", Step::Size(1, 0)));
    }
    if panel.h.0 < panel.h.2 {
        bar = bar
            .child(split())
            .child(size("Height", item.h))
            .child(key(
                "layout-short",
                "\u{2212}",
                "One row less",
                Step::Size(0, -1),
            ))
            .child(key("layout-tall", "+", "One row more", Step::Size(0, 1)));
    }
    bar.child(split()).child(key(
        "layout-remove",
        "Take off",
        "Take it off the page",
        Step::Remove,
    ))
}

/// The panels that are not on the page yet, or the presets.
fn side(
    app: &LauncherApp,
    view: &LayoutView,
    taking_off: bool,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let page = view.target.page();
    let list = if view.presets {
        presets(app, page, shown, p, cx)
    } else {
        panels(app, view, page, shown, p, cx)
    };
    div()
        .relative()
        .flex_none()
        .w(px(pages::ports::rail_width(app)))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.play_card))
        .child(
            div()
                .flex_none()
                .flex()
                .p(px(16.0))
                .pb(px(12.0))
                .child(pages::segments(
                    "layout-side-tab",
                    &[("Panels to add", !view.presets), ("Presets", view.presets)],
                    p,
                    cx,
                    |this, index, _| {
                        if let Some(view) = this.layout_view.as_mut() {
                            view.presets = index == 1;
                        }
                    },
                )),
        )
        .child(
            div()
                .id(if view.presets {
                    "layout-side-presets"
                } else {
                    "layout-side"
                })
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .px(px(16.0))
                .pt(px(4.0))
                .pb(px(16.0))
                .child(list),
        )
        .when(taking_off, |side| {
            side.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .bg(widgets::with_alpha(p.play_card, 0xE6))
                    .child(
                        svg()
                            .path("icons/trash.svg")
                            .size(px(24.0))
                            .text_color(rgb(p.accent)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("Let go to take it off"),
                    ),
            )
        })
}

fn panels(
    app: &LauncherApp,
    view: &LayoutView,
    page: Page,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mut menu = div().w_full().flex().flex_col().gap(px(8.0));
    let mut left = 0;
    for panel in layout::PANELS {
        if !panel.on(page) || shown.iter().any(|item| item.id == panel.id) {
            continue;
        }
        left += 1;
        let handle = div()
            .id(SharedString::from(format!("layout-add-{}", panel.id)))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Add {}", panel.name)))
            .rounded(px(16.0))
            .border_1()
            .border_color(widgets::with_alpha(p.accent, 0))
            .cursor(CursorStyle::OpenHand)
            .hover(|style| style.border_color(rgb(p.accent)))
            .tooltip(pages::ports::tip(panel.about, p))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.hold_panel(panel, false, event, cx);
                }),
            )
            .pad_focus_ring(16.0)
            .child(
                div()
                    .absolute()
                    .bottom(px(8.0))
                    .right(px(8.0))
                    .size(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(p.panel2))
                    .child(
                        svg()
                            .path("icons/plus.svg")
                            .size(px(12.0))
                            .text_color(rgb(p.accent)),
                    ),
            );
        menu = menu.child(
            div()
                .relative()
                .flex_none()
                .w_full()
                .max_h(px(panels::height(panel.h.1)))
                .overflow_hidden()
                .rounded(px(16.0))
                .flex()
                .flex_col()
                .child(face(app, view, panel, panel.h.1, p, cx))
                .child(cover(handle, cx)),
        );
    }
    menu.when(left == 0, |menu| {
        menu.child(widgets::meta_text("Every panel is on the page.", p))
    })
}

fn board(
    app: &LauncherApp,
    view: &LayoutView,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let page = view.target.page();
    let area = view.area.clone();
    let dragging = view.hold.as_ref().is_some_and(|hold| hold.moved);
    // Room below to drop on, and for the floating buttons.
    let rows = layout::rows(shown) + 4;
    view.tops.borrow_mut().resize(rows as usize, f32::MAX);
    let mut grid = panels::lines(rows, |row| {
        let tops = view.tops.clone();
        div().child(
            canvas(
                move |bounds, _, _| {
                    if let Some(top) = tops.borrow_mut().get_mut(row) {
                        *top = f32::from(bounds.top());
                    }
                },
                |_, (), _, _| {},
            )
            .size_full(),
        )
    });
    for item in shown {
        if let Some(panel) = layout::find(item.id) {
            grid = grid.child(tile(app, view, item, panel, p, cx));
        }
    }
    let content = div()
        .relative()
        .flex_none()
        // A narrow window shows the panels below each other, which leaves nothing to arrange.
        .w(px(panels::width(app, page).max(panels::NARROW)))
        .child(
            canvas(move |bounds, _, _| area.set(bounds), |_, (), _, _| {})
                .absolute()
                .size_full(),
        )
        // The columns show while they matter.
        .when(dragging, |content| {
            content.child(div().absolute().size_full().flex().gap(px(GAP)).children(
                (0..layout::COLUMNS).map(|_| {
                    div()
                        .flex_1()
                        .h_full()
                        .rounded(px(8.0))
                        .bg(widgets::with_alpha(p.accent, 0x0E))
                }),
            ))
        })
        .child(grid);
    div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .child(
            div()
                .id("layout-board")
                .size_full()
                .overflow_scroll()
                .track_scroll(&view.scroll)
                .child(
                    div()
                        .min_w_full()
                        .flex()
                        .justify_center()
                        .p(px(24.0))
                        .child(content),
                ),
        )
        // Out of the way of what is being dragged.
        .when(!dragging, |board| {
            board.child(
                div()
                    .absolute()
                    .bottom(px(12.0))
                    .left(px(12.0))
                    .right(px(12.0))
                    .flex()
                    .justify_center()
                    .child(selected_bar(view, shown, p, cx)),
            )
        })
        .children(floating(app, view, p, cx))
}

/// The page as it is with this layout, only to look at.
fn preview(
    app: &LauncherApp,
    view: &LayoutView,
    shown: &Layout,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let page = view.target.page();
    let width = panels::width(app, page);
    let row = app.layout_row(view);
    let grid = super::pad::without_targets(|| {
        super::panels::grid(app, page, shown, width, row, "preview", p, cx)
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .when(page == Page::Play, |back| {
            back.children(pages::play::glows(p))
        })
        .child(
            div()
                .relative()
                .flex_none()
                .px(px(24.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(toolbar(app, view, p, cx)),
        )
        .child(
            div()
                .id("layout-preview-page")
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .child(
                    div().w_full().flex().justify_center().py(px(24.0)).child(
                        div()
                            .relative()
                            .flex_none()
                            .w(px(width))
                            .child(grid)
                            // Its buttons do nothing here.
                            .child(
                                div()
                                    .id("layout-preview-cover")
                                    .absolute()
                                    .top(px(0.0))
                                    .left(px(0.0))
                                    .size_full()
                                    .block_mouse_except_scroll(),
                            ),
                    ),
                ),
        )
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
    // The page has its real width here. Where the list does not fit beside it, it lies over it.
    let beside = app.window_width.get()
        >= pages::ports::rail_width(app) + panels::width(app, page).max(panels::NARROW) + 48.0;
    let body = if view.preview {
        div().size_full().child(widgets::rise(
            preview(app, &view, &shown, p, cx).relative(),
            "layout-open-preview",
            0,
        ))
    } else {
        let moved = view.hold.as_ref().filter(|hold| hold.moved);
        // Over the list, a panel is taken off the page.
        let taking_off =
            moved.is_some_and(|hold| !hold.new && !hold.next.iter().any(|item| item.id == hold.id));
        let list = (beside || taking_off || (view.open && moved.is_none()))
            .then(|| side(app, &view, taking_off, &shown, p, cx));
        let (list, over) = if beside { (list, None) } else { (None, list) };
        div()
            .relative()
            .size_full()
            .flex()
            .when(page == Page::Play, |back| {
                back.children(pages::play::glows(p))
            })
            .children(list.map(|list| widgets::slide(list, "layout-open-side", 0)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .px(px(24.0))
                            .py(px(12.0))
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .child(toolbar(app, &view, p, cx)),
                    )
                    .child(widgets::rise(
                        board(app, &view, &shown, p, cx),
                        "layout-open-board",
                        1,
                    )),
            )
            .children(over.map(|list| {
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .h_full()
                    .occlude()
                    .child(widgets::slide(list, "layout-over-side", 0))
            }))
            // Follows the pointer everywhere while it holds a panel.
            .children(view.hold.as_ref().map(|hold| {
                div()
                    .id("layout-hold")
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .block_mouse_except_scroll()
                    .cursor(if hold.resize {
                        CursorStyle::ResizeUpLeftDownRight
                    } else {
                        CursorStyle::ClosedHand
                    })
                    .on_mouse_move(cx.listener(|this, event, _, cx| this.drag_panel(event, cx)))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.drop_panel(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.drop_panel(cx)),
                    )
            }))
    };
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
        Some(head_buttons(&view, beside, p, cx)),
        if view.preview {
            "This is how the page looks. Its buttons work once you are done."
        } else {
            "Every change is saved at once."
        },
        "layout-done",
        body,
        p,
        cx,
    )
}

#[cfg(test)]
mod tests {
    use super::nearest_row;

    #[test]
    fn a_panel_lands_on_the_nearest_row() {
        // The third row is higher than the others.
        let tops = [100.0, 156.0, 212.0, 400.0];
        assert_eq!(nearest_row(&tops, -50.0), 0);
        assert_eq!(nearest_row(&tops, 130.0), 1);
        assert_eq!(nearest_row(&tops, 300.0), 2);
        assert_eq!(nearest_row(&tops, 320.0), 3);
        assert_eq!(nearest_row(&tops, 900.0), 3);
        assert_eq!(nearest_row(&[], 900.0), 0);
    }
}
