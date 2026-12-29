//! Controllers tab: live tester, buttons, sticks, mouse, profiles and setup.
use super::super::pad::PadFocusExt;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb, svg};

use super::super::app::LauncherApp;
use super::super::controller_diagram;
use super::super::controller_model;
use super::super::controllers_mapping;
use super::super::dropdown;
use super::super::palette::Palette;
use super::super::state::ControllersPage;
use super::super::widgets::{self, Tone};
use super::{accent_button, segments, stepper, switch_row};
use vl_core::controller::{
    ControllerKind, ControllerProfile, InputId, MOUSE_SPEED, MouseSource, OutputState, PAD_TARGETS,
    PadState, StickTuning, TILT_RANGE, TiltControl, TiltUse, apply_profile, output_label,
};
use vl_services::controllers::drivers::DriverStatus;
use vl_services::controllers::profiles::{self, DEFAULT_PROFILE};
use vl_services::controllers::{ControllersSnapshot, DeviceSnapshot, PairState};

const MENU_WIDTH: f32 = 236.0;
const PLOT: f32 = 148.0;

fn selected(app: &LauncherApp) -> Option<&DeviceSnapshot> {
    let devices = &app.controllers_view.devices;
    app.controllers_selected
        .as_deref()
        .and_then(|id| devices.iter().find(|device| device.id == id))
        .or_else(|| devices.first())
}

fn dirty(app: &LauncherApp) -> bool {
    !app.controller_draft.same_mappings(&app.controller_loaded)
}

/// What a profile changes, in a few words.
fn profile_summary(profile: &ControllerProfile) -> String {
    let mut parts = Vec::new();
    match profile
        .remap_count()
        .saturating_sub(usize::from(has_mouse(profile)))
    {
        0 => {}
        1 => parts.push("1 button changed".to_owned()),
        count => parts.push(format!("{count} buttons changed")),
    }
    if !profile.sticks.is_off() {
        parts.push("sticks tuned".to_owned());
    }
    if has_mouse(profile) {
        parts.push("mouse control".to_owned());
    }
    if profile.tilt.is_some() {
        parts.push("tilt control".to_owned());
    }
    if parts.is_empty() {
        "Nothing changed".to_owned()
    } else {
        parts.join("  \u{00b7}  ")
    }
}

fn has_mouse(profile: &ControllerProfile) -> bool {
    profile.mouse.is_some_and(|mouse| mouse.button.is_some())
}

fn title(text: &'static str, line: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .min_w(px(0.0))
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(text),
        )
        .child(widgets::meta_text(line, p).max_w(px(720.0)))
}

fn panel(p: &Palette) -> Div {
    widgets::panel_card(p, 16.0)
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
}

// ------------------------------------------------------------------------------------ side menu

fn side_menu(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let chosen = selected(app).map(|device| device.id.as_str());
    let mut menu = div()
        .id("controllers-menu")
        .flex_none()
        .w(px(MENU_WIDTH))
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(16.0))
        .border_r_1()
        .border_color(rgb(p.line));
    for device in &app.controllers_view.devices {
        let on = chosen == Some(device.id.as_str());
        let id = device.id.clone();
        let line = match device.state.battery {
            _ if device.kind == ControllerKind::Switch2JoyConLeft => {
                "Looking for the right one".to_owned()
            }
            _ if device.kind == ControllerKind::Switch2JoyConRight => {
                "Looking for the left one".to_owned()
            }
            Some(level) => format!("{}  \u{00b7}  {level}%", device.connection),
            None => device.connection.clone(),
        };
        menu = menu.child(
            div()
                .id(SharedString::from(format!("device-{}", device.id)))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Show {}", device.name)))
                .cursor_pointer()
                .p(px(12.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(rgb(if on { p.accent } else { p.line }))
                .hover(|style| style.bg(rgb(p.panel2)))
                .child(
                    svg()
                        .flex_none()
                        .path("icons/controller.svg")
                        .size(px(16.0))
                        .text_color(rgb(if on { p.accent } else { p.muted })),
                )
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
                                .child(device.name.clone()),
                        )
                        .child(widgets::meta_text(line, p).truncate()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.controllers_selected = Some(id.clone());
                    this.controllers_seen = 0;
                    cx.notify();
                }))
                .pad_focus_ring(10.0),
        );
    }
    if app.controllers_view.devices.is_empty() {
        menu = menu.child(widgets::meta_text("No controller connected", p).p(px(12.0)));
    }
    // With automatic pairing on there is nothing to press.
    if !auto_pair(app) {
        let searching = app.controllers_view.pairing == PairState::Searching;
        let pair = widgets::secondary_icon_button_sized(
            "controllers-pair",
            "icons/plus.svg",
            if searching {
                "Waiting for a controller"
            } else {
                "Pair Switch 2 controller"
            },
            p,
            13.0,
            12.0,
            8.0,
        );
        let pair = pair.mt(px(8.0));
        menu = menu.child(if searching {
            widgets::disabled(pair)
        } else {
            pair.on_click(cx.listener(|this, _, _, cx| this.pair_controller(cx)))
                .pad_focus()
        });
    }
    menu = menu.child(search_line(app, p)).child(div().h(px(8.0)));
    for page in ControllersPage::ALL {
        let icon = match page {
            ControllersPage::Live => "icons/controller.svg",
            ControllersPage::Buttons => "icons/ports.svg",
            ControllersPage::Sticks => "icons/sliders.svg",
            ControllersPage::Mouse => "icons/monitor.svg",
            ControllersPage::Tilt => "icons/refresh.svg",
            ControllersPage::Profiles => "icons/save.svg",
            ControllersPage::Setup => "icons/wrench.svg",
        };
        let on = app.controllers_page == page;
        // The page needs a look when a driver is missing.
        let alert =
            page == ControllersPage::Setup && app.controllers_drivers.iter().any(|item| !item.ok);
        menu = menu.child(
            div()
                .id(SharedString::from(format!(
                    "controllers-page-{}",
                    page.label()
                )))
                .role(Role::Button)
                .aria_label(page.label())
                .cursor_pointer()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(10.0))
                .when(on, |this| this.bg(widgets::with_alpha(p.accent, 0x22)))
                .when(!on, |this| this.hover(|style| style.bg(rgb(p.panel2))))
                .text_size(px(13.0))
                .font_weight(if on {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if on { p.text } else { p.tab }))
                .child(
                    svg()
                        .flex_none()
                        .path(icon)
                        .size(px(16.0))
                        .text_color(rgb(if on { p.accent } else { p.muted })),
                )
                .child(div().flex_1().child(page.label()))
                .when(alert, |this| {
                    this.child(
                        svg()
                            .flex_none()
                            .path("icons/alert.svg")
                            .size(px(12.0))
                            .text_color(rgb(p.warn)),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_controllers_page(page, cx);
                }))
                .pad_focus_ring(10.0),
        );
    }
    menu.child(div().flex_1().min_h(px(16.0)))
        .child(
            div()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(rgb(p.panel2))
                .child(widgets::eyebrow("PROFILE IN USE", p))
                .child(
                    div()
                        .mt(px(4.0))
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(app.controller_loaded.name.clone()),
                )
                .child(widgets::meta_text(
                    profile_summary(&app.controller_loaded),
                    p,
                )),
        )
        .into_any_element()
}

// ------------------------------------------------------------------------------------ live

/// Where a stick is: the ring is what the controller sends, the dot is what the game gets.
fn stick_plot(raw: (f32, f32), out: (f32, f32), dead: f32, p: &Palette) -> Div {
    let spot = |(x, y): (f32, f32), size: f32| {
        let reach = (PLOT - 16.0) / 2.0;
        div()
            .absolute()
            .left(px(PLOT / 2.0 + x.clamp(-1.0, 1.0) * reach - size / 2.0))
            .top(px(PLOT / 2.0 - y.clamp(-1.0, 1.0) * reach - size / 2.0))
            .size(px(size))
            .rounded_full()
    };
    let edge = dead * (PLOT - 16.0);
    let line = || div().absolute().bg(rgb(p.line));
    div()
        .relative()
        .flex_none()
        .size(px(PLOT))
        .rounded_full()
        .bg(rgb(p.panel2))
        .child(
            line()
                .left(px(PLOT / 2.0))
                .top(px(8.0))
                .w(px(1.0))
                .h(px(PLOT - 16.0)),
        )
        .child(
            line()
                .top(px(PLOT / 2.0))
                .left(px(8.0))
                .h(px(1.0))
                .w(px(PLOT - 16.0)),
        )
        .when(edge > 1.0, |plot| {
            plot.child(
                div()
                    .absolute()
                    .left(px((PLOT - edge) / 2.0))
                    .top(px((PLOT - edge) / 2.0))
                    .size(px(edge))
                    .rounded_full()
                    .bg(widgets::with_alpha(p.warn, 0x28))
                    .border_1()
                    .border_color(rgb(p.warn)),
            )
        })
        .child(spot(raw, 16.0).border_2().border_color(rgb(p.muted)))
        .child(spot(out, 8.0).bg(rgb(widgets::chart_ink(p))))
}

fn number_line(label: &'static str, value: String, p: &Palette) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(px(8.0))
        .child(widgets::meta_text(label, p))
        .child(
            div()
                .font_family(super::super::fonts::mono())
                .text_size(px(11.0))
                .text_color(rgb(p.text))
                .child(value),
        )
}

fn trigger_bar(label: &'static str, value: f32, p: &Palette) -> Div {
    div()
        .child(number_line(label, format!("{:.0}%", value * 100.0), p))
        .child(
            div()
                .mt(px(4.0))
                .h(px(8.0))
                .w_full()
                .rounded(px(4.0))
                .bg(rgb(p.panel2))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(value.clamp(0.0, 1.0)))
                        .rounded(px(4.0))
                        .bg(rgb(widgets::chart_ink(p))),
                ),
        )
}

/// The controller's input with the lean on top, as the engine sends it on. Its button is the one of
/// the saved profile, which the engine follows.
fn tilted(device: &DeviceSnapshot, profile: &ControllerProfile) -> PadState {
    let mut state = device.state.clone();
    if let (Some(control), Some(tilt), Some(from)) = (&profile.tilt, &device.tilt, device.tilt_from)
    {
        control.apply(&mut state, tilt, from);
    }
    state
}

/// What the game sees right now, as a line of button names.
fn game_gets(out: &OutputState) -> String {
    let names: Vec<String> = PAD_TARGETS
        .iter()
        .filter(|button| out.is_down(**button))
        .map(|button| output_label(*button).to_owned())
        .chain(out.keys.iter().map(|key| format!("Key {}", key.label())))
        .collect();
    if names.is_empty() {
        "Nothing pressed".to_owned()
    } else {
        names.join(" + ")
    }
}

fn live_page(
    app: &LauncherApp,
    device: &DeviceSnapshot,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let state = &device.state;
    let draft = &app.controller_draft;
    let sticks = draft.sticks.clean();
    let out = apply_profile(&tilted(device, draft), draft);
    let id = device.id.clone();
    let hero = panel(p)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(device.name.clone()),
                        )
                        .child(widgets::meta_text(
                            match state.battery {
                                Some(level) => {
                                    format!("{}  \u{00b7}  {level}% battery", device.connection)
                                }
                                None => device.connection.clone(),
                            },
                            p,
                        )),
                )
                .child(
                    widgets::secondary_button("controller-disconnect", "Disconnect", p)
                        .flex_none()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.disconnect_controller(&id, cx);
                            cx.notify();
                        }))
                        .pad_focus(),
                ),
        )
        .child(sight_line(device, app.controllers_view.steam_input, p, cx))
        .child(div().w_full().flex().justify_center().child(
            controller_diagram::controller_diagram(device.kind, state, p),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(widgets::eyebrow("THE GAME GETS", p))
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(game_gets(&out)),
                ),
        );

    let stick = |label: &'static str, raw: (f32, f32), sent: (f32, f32), dead: f32| {
        panel(p)
            .flex_1()
            .min_w(px(180.0))
            .items_center()
            .child(widgets::eyebrow(label, p))
            .child(stick_plot(raw, sent, dead, p))
            .child(
                div()
                    .w_full()
                    .child(number_line(
                        "Controller",
                        format!("{:+.2}  {:+.2}", raw.0, raw.1),
                        p,
                    ))
                    .child(number_line(
                        "Game",
                        format!("{:+.2}  {:+.2}", sent.0, sent.1),
                        p,
                    )),
            )
    };
    // Each stick's own output, before a swap moves it to the other side.
    let shaped = StickTuning {
        swap: false,
        ..sticks
    }
    .apply((state.left_x, state.left_y), (state.right_x, state.right_y));
    let mut plots = div().flex().flex_wrap().gap(px(12.0));
    if device.kind != ControllerKind::Switch2JoyConRight {
        plots = plots.child(stick(
            "LEFT STICK",
            (state.left_x, state.left_y),
            shaped.0,
            sticks.left_dead,
        ));
    }
    if device.kind != ControllerKind::Switch2JoyConLeft {
        plots = plots.child(stick(
            if device.kind == ControllerKind::Steam2015 {
                "RIGHT TRACKPAD"
            } else {
                "RIGHT STICK"
            },
            (state.right_x, state.right_y),
            shaped.1,
            sticks.right_dead,
        ));
    }
    let on_pad: Vec<InputId> = InputId::ALL
        .into_iter()
        .filter(|input| input.present_on(device.kind))
        .collect();
    let left_over: Vec<&str> = on_pad
        .iter()
        .filter(|input| app.controllers_seen & input.bit() == 0)
        .map(|input| input.label(device.kind))
        .collect();
    let checked = on_pad.len() - left_over.len();
    let testing = app.controllers_testing.is_some();
    let check = panel(p)
        .flex_1()
        .min_w(px(220.0))
        .child(widgets::eyebrow("TRIGGERS", p))
        .child(trigger_bar(InputId::L2.label(device.kind), out.l2, p))
        .child(trigger_bar(InputId::R2.label(device.kind), out.r2, p))
        .child(widgets::divider(p))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(widgets::eyebrow("BUTTON CHECK", p))
                .child(
                    widgets::secondary_button_sized(
                        "controller-check",
                        if testing {
                            "Stop"
                        } else if app.controllers_seen == 0 {
                            "Test buttons"
                        } else {
                            "Test again"
                        },
                        p,
                        13.0,
                        12.0,
                        4.0,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_button_test(cx)))
                    .pad_focus(),
                ),
        )
        .child(widgets::meta_text(
            if !testing && checked == 0 {
                "Press every button once to see if they all work. The launcher ignores the controller during the test."
                    .to_owned()
            } else if left_over.is_empty() {
                format!("All {checked} buttons work.")
            } else {
                format!(
                    "{checked} of {} pressed. Still to try: {}.",
                    on_pad.len(),
                    left_over.join(", ")
                )
            },
            p,
        ))
        .when(testing, |card| {
            card.child(widgets::meta_text(
                "The test ends 5 seconds after your last press.",
                p,
            ))
        });
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(title(
            "Live view",
            "Press anything to see it light up. The ring is your stick, the dot is what the game gets.",
            p,
        ))
        .child(hero)
        .child(plots.child(check))
}

/// Shown on Live view while nothing is connected.
fn searching(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let gone = app.controllers_view.disconnected.len();
    let by_steam = app.controllers_view.steam_input;
    let looking = auto_pair(app) && !by_steam;
    panel(p)
        .items_center()
        .p(px(24.0))
        .child(controller_diagram::controller_diagram(
            app.controller_kind(),
            &PadState::default(),
            p,
        ))
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(if by_steam {
                    "Steam handles the controllers"
                } else if looking {
                    "Looking for controllers"
                } else {
                    "No controller connected"
                }),
        )
        .child(
            widgets::meta_text(
                if by_steam {
                    "Steam Input is on, so ViceLauncher leaves them alone. Set buttons, paddles and gyro in Steam, or change who reads the controller in Setup."
                } else if looking {
                    "Plug one in with a cable, or put it in pairing mode and it connects by itself."
                } else {
                    "Plug one in with a cable, or pair it with the button on the left. Automatic pairing is off."
                },
                p,
            )
            .max_w(px(470.0))
            .text_align(gpui::TextAlign::Center),
        )
        .when(!by_steam, |card| {
            card.child(div().w_full().max_w(px(520.0)).child(pair_steps(p)))
        })
        .when(looking, |card| {
            card.child(
                div()
                    .w(px(240.0))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(rgb(p.panel2))
                    .child(widgets::indeterminate_progress_bar(
                        SharedString::from("controllers-searching"),
                        super::super::palette_extra::extra(p.id).progress,
                        p,
                    )),
            )
        })
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .when(gone > 0, |row| {
                    row.child(
                        widgets::secondary_button(
                            "controllers-reconnect-empty",
                            format!("Reconnect ({gone})"),
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.reconnect_controllers(cx)))
                        .pad_focus(),
                    )
                })
                .child(
                    widgets::secondary_button("controllers-demo-empty", "Try a pretend one", p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_controller_demo(true, cx);
                            cx.notify();
                        }))
                        .pad_focus(),
                ),
        )
}

// ------------------------------------------------------------------------------------ sticks

fn percent(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

/// One step of 2%, without the crumbs that adding 0.02 over and over leaves behind.
fn nudge(value: f32, direction: f32) -> f32 {
    (((value * 100.0 + direction * 2.0) / 2.0).round() * 0.02).clamp(0.0, 0.5)
}

fn sticks_page(
    app: &LauncherApp,
    device: Option<&DeviceSnapshot>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let tuning = app.controller_draft.sticks.clean();
    let state = device
        .map(|device| device.state.clone())
        .unwrap_or_default();
    let raw = ((state.left_x, state.left_y), (state.right_x, state.right_y));
    let shaped = StickTuning {
        swap: false,
        ..tuning
    }
    .apply(raw.0, raw.1);
    let left = panel(p)
        .flex_1()
        .min_w(px(280.0))
        .child(widgets::eyebrow("LEFT STICK", p))
        .child(div().flex().justify_center().child(stick_plot(
            raw.0,
            shaped.0,
            tuning.left_dead,
            p,
        )))
        .child(stepper(
            "stick-left-dead",
            "Dead zone",
            percent(tuning.left_dead),
            tuning.left_dead * 2.0,
            p,
            cx,
            |this, way| {
                let sticks = &mut this.controller_draft.sticks;
                sticks.left_dead = nudge(sticks.left_dead, way);
            },
        ))
        .child(switch_row(
            "stick-left-flip",
            "Flip up and down",
            tuning.flip_left_y,
            p,
            cx,
            |this, _| this.controller_draft.sticks.flip_left_y ^= true,
        ));
    let right = panel(p)
        .flex_1()
        .min_w(px(280.0))
        .child(widgets::eyebrow("RIGHT STICK", p))
        .child(div().flex().justify_center().child(stick_plot(
            raw.1,
            shaped.1,
            tuning.right_dead,
            p,
        )))
        .child(stepper(
            "stick-right-dead",
            "Dead zone",
            percent(tuning.right_dead),
            tuning.right_dead * 2.0,
            p,
            cx,
            |this, way| {
                let sticks = &mut this.controller_draft.sticks;
                sticks.right_dead = nudge(sticks.right_dead, way);
            },
        ))
        .child(switch_row(
            "stick-right-flip",
            "Flip up and down",
            tuning.flip_right_y,
            p,
            cx,
            |this, _| this.controller_draft.sticks.flip_right_y ^= true,
        ));
    let feel = if tuning.curve > 1.2 {
        0
    } else if tuning.curve < 0.9 {
        2
    } else {
        1
    };
    let drift = {
        let button = widgets::secondary_button("stick-fix-drift", "Fix drift", p).flex_none();
        if device.is_some() {
            button
                .on_click(cx.listener(|this, _, _, cx| this.fix_stick_drift(cx)))
                .pad_focus()
        } else {
            widgets::disabled(button)
        }
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(title(
            "Sticks and triggers",
            "The shaded middle is the dead zone: movement inside it is ignored.",
            p,
        ))
        .child(
            panel(p).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child("Does the camera or your character move alone?"),
                            )
                            .child(widgets::meta_text(
                                "Let go of both sticks and press Fix drift. It sets each dead zone just past where the stick rests.",
                                p,
                            )),
                    )
                    .child(drift),
            ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.0))
                .child(left)
                .child(right),
        )
        .child(
            panel(p)
                .child(widgets::eyebrow("BOTH", p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(rgb(p.text))
                                        .child("Stick feel"),
                                )
                                .child(widgets::meta_text(
                                    "Fine helps with aiming, Quick turns faster.",
                                    p,
                                )),
                        )
                        .child(segments(
                            "stick-feel",
                            &[("Fine", feel == 0), ("Even", feel == 1), ("Quick", feel == 2)],
                            p,
                            cx,
                            |this, index, _| {
                                this.controller_draft.sticks.curve = [1.6, 1.0, 0.7][index.min(2)];
                            },
                        )),
                )
                .child(stepper(
                    "trigger-dead",
                    "Trigger dead zone",
                    percent(tuning.trigger_dead),
                    tuning.trigger_dead * 2.0,
                    p,
                    cx,
                    |this, way| {
                        let sticks = &mut this.controller_draft.sticks;
                        sticks.trigger_dead = nudge(sticks.trigger_dead, way);
                    },
                ))
                .child(switch_row(
                    "stick-swap",
                    "Swap the left and right stick",
                    tuning.swap,
                    p,
                    cx,
                    |this, _| this.controller_draft.sticks.swap ^= true,
                )),
        )
}

// ------------------------------------------------------------------------------------ mouse

/// A setting inside a card: its name, what it does, and its control.
fn setting_row(label: &'static str, line: &'static str, control: Div, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(p.text))
                        .child(label),
                )
                .child(widgets::meta_text(line, p)),
        )
        .child(control)
}

/// Shows the chosen button and waits for a press to change it. `none` is what no button means, and
/// `clear` goes back to that.
fn button_picker(
    waiting: bool,
    button: Option<InputId>,
    kind: ControllerKind,
    (none, clear): (&'static str, &'static str),
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mut row = div().flex().flex_none().items_center().gap(px(8.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if waiting { p.warn } else { p.text }))
            .child(match (waiting, button) {
                (true, _) => "Press a button on the controller",
                (false, Some(button)) => button.label(kind),
                (false, None) => none,
            }),
    );
    if waiting {
        return row.child(
            widgets::secondary_button("capture-cancel", "Cancel", p)
                .on_click(cx.listener(|this, _, _, cx| this.cancel_controller_capture(cx)))
                .pad_focus(),
        );
    }
    let label = if button.is_some() {
        "Change"
    } else {
        "Pick a button"
    };
    row = row.child(
        widgets::secondary_button("capture-bind", label, p)
            .on_click(cx.listener(|this, _, _, cx| {
                this.begin_controller_capture(cx);
                cx.notify();
            }))
            .pad_focus(),
    );
    row.children(button.map(|_| {
        widgets::ghost_button("capture-clear", clear, p)
            .on_click(cx.listener(|this, _, _, cx| this.clear_controller_capture(cx)))
            .pad_focus()
    }))
}

/// Hold the button, or press it once for on and once more for off.
fn hold_or_toggle(
    toggle: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
    set: impl Fn(&mut LauncherApp, bool) + Clone + 'static,
) -> Div {
    setting_row(
        "How the button works",
        "Hold it, or press it once for on and again for off.",
        segments(
            "capture-toggle",
            &[("Hold", !toggle), ("Toggle", toggle)],
            p,
            cx,
            move |this, index, _| set(this, index == 1),
        ),
        p,
    )
}

fn mouse_page(
    app: &LauncherApp,
    kind: ControllerKind,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let mouse = app.controller_draft.mouse;
    let button = mouse.and_then(|mouse| mouse.button);
    let source = mouse.map_or(MouseSource::LeftStick, |mouse| mouse.source);
    let speed = mouse.map_or(1.0, |mouse| mouse.sensitivity());
    let hold = button_picker(
        app.controller_capturing,
        button,
        kind,
        ("Off", "Turn off"),
        p,
        cx,
    );
    let mut card = panel(p).child(setting_row(
        "Button for the mouse",
        "With it, the controller moves the mouse. Save the profile, then try it right here.",
        hold,
        p,
    ));
    if let Some(mouse) = mouse.filter(|mouse| mouse.button.is_some()) {
        card = card.child(hold_or_toggle(mouse.toggle, p, cx, |this, toggle| {
            if let Some(mouse) = this.controller_draft.mouse.as_mut() {
                mouse.toggle = toggle;
            }
        }));
    }
    // Xbox controllers have no motion sensor, so the choice only shows to get away from tilt.
    if kind != ControllerKind::Xbox || source != MouseSource::LeftStick {
        card = card.child(setting_row(
            "Move with",
            "The left stick, tilting the controller, or both at once.",
            segments(
                "mouse-source",
                &[
                    ("Left stick", source == MouseSource::LeftStick),
                    ("Tilt", source == MouseSource::Gyro),
                    ("Both", source == MouseSource::Both),
                ],
                p,
                cx,
                |this, index, cx| {
                    this.set_controller_mouse_source(
                        [MouseSource::LeftStick, MouseSource::Gyro, MouseSource::Both]
                            [index.min(2)],
                        cx,
                    );
                },
            ),
            p,
        ));
    }
    if source.uses_stick() {
        // The same switch as on the Sticks page: the stick is flipped everywhere or nowhere.
        card = card.child(switch_row(
            "mouse-flip-stick",
            "Flip the stick up and down, in games too",
            app.controller_draft.sticks.flip_left_y,
            p,
            cx,
            |this, _| this.controller_draft.sticks.flip_left_y ^= true,
        ));
    }
    if kind != ControllerKind::Xbox
        && let Some(mouse) = mouse.filter(|mouse| mouse.source.uses_tilt())
    {
        card = card.child(switch_row(
            "mouse-flip-tilt",
            "Flip tilt up and down",
            mouse.flip_tilt,
            p,
            cx,
            |this, _| {
                if let Some(mouse) = this.controller_draft.mouse.as_mut() {
                    mouse.flip_tilt ^= true;
                }
            },
        ));
    }
    if mouse.is_some() {
        card = card.child(stepper(
            "mouse-speed",
            "Speed",
            percent(speed),
            (speed - MOUSE_SPEED.0) / (MOUSE_SPEED.1 - MOUSE_SPEED.0),
            p,
            cx,
            |this, way| {
                if let Some(mouse) = this.controller_draft.mouse.as_mut() {
                    mouse.step_sensitivity(way);
                }
            },
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(title(
            "Mouse control",
            format!(
                "For menus that need a mouse. While it is on, {} is left click and {} is right click.",
                InputId::L2.label(kind),
                InputId::R2.label(kind)
            ),
            p,
        ))
        .child(card)
}

// ------------------------------------------------------------------------------------ tilt

fn tilt_page(
    app: &LauncherApp,
    device: Option<&DeviceSnapshot>,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    let page = div().flex().flex_col().gap(px(12.0)).child(title(
        "Tilt control",
        "Lean the controller to steer or to look around. The one below turns with yours.",
        p,
    ));
    let Some((device, tilt)) = device.and_then(|device| Some((device, device.tilt?))) else {
        let line = match device.map(|device| device.kind) {
            None => "Connect a PlayStation, Switch 2 or Steam Controller to use this.",
            Some(ControllerKind::Xbox) => {
                "Xbox controllers have no motion sensor, so they cannot do this. PlayStation, Switch 2 and Steam Controllers can."
            }
            Some(_) => {
                "This controller is not sending any motion yet. Move it, or connect it again."
            }
        };
        return page.child(panel(p).child(widgets::meta_text(line, p)));
    };
    let leveling = tilt.leveling || device.left_tilt.is_some_and(|left| left.leveling);
    let id = device.id.clone();
    let level = widgets::secondary_button(
        "tilt-level",
        if leveling {
            "Waiting for it to lie still"
        } else {
            "Set level"
        },
        p,
    )
    .flex_none();
    let level = if leveling {
        widgets::disabled(level)
    } else {
        level
            .on_click(cx.listener(move |this, _, _, cx| this.level_controller(&id, cx)))
            .pad_focus()
    };
    let lean = |degrees: f32, more: &str, less: &str| match degrees.round() as i32 {
        0 => "Level".to_owned(),
        turn if turn > 0 => format!("{turn}\u{00b0} {more}"),
        turn => format!("{}\u{00b0} {less}", -turn),
    };
    let model = panel(p)
        .child(
            div()
                .w_full()
                .flex()
                .justify_center()
                .overflow_hidden()
                .child(controller_model::controller_model(
                    device.kind,
                    tilt.turn,
                    device.left_tilt.map(|left| left.turn),
                    &device.state,
                    p,
                )),
        )
        .child(number_line("Side to side", lean(tilt.right, "right", "left"), p))
        .child(number_line(
            "Front to back",
            lean(tilt.forward, "forward", "back"),
            p,
        ))
        .child(widgets::divider(p))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child("Does it lean or turn by itself?"),
                        )
                        .child(widgets::meta_text(
                            if device.kind == ControllerKind::Switch2JoyConPair {
                                "Put both Joy-Cons on a flat surface, press Set level and let go for a second. Games follow the right one."
                            } else {
                                "Put the controller on a flat surface, press Set level and let go for a second."
                            },
                            p,
                        )),
                )
                .child(level),
        );
    let control = app.controller_draft.tilt;
    let moves = control.map(|control| control.moves);
    let mut card = panel(p).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(p.text))
                            .child("In games, leaning it"),
                    )
                    .child(widgets::meta_text(
                        "Steering is the left stick, left and right. Looking around is the right stick. The sticks keep working.",
                        p,
                    )),
            )
            .child(segments(
                "tilt-moves",
                &[
                    ("Does nothing", moves.is_none()),
                    ("Steers", moves == Some(TiltUse::Steer)),
                    ("Looks around", moves == Some(TiltUse::Look)),
                ],
                p,
                cx,
                |this, index, _| {
                    let old = this.controller_draft.tilt;
                    this.controller_capturing = false;
                    this.controller_draft.tilt = [None, Some(TiltUse::Steer), Some(TiltUse::Look)]
                        [index.min(2)]
                    .map(|moves| TiltControl {
                        moves,
                        ..old.unwrap_or(TiltControl::new(moves))
                    });
                },
            )),
    );
    if let Some(control) = control {
        let picker = button_picker(
            app.controller_capturing,
            control.button,
            device.kind,
            ("Always on", "Always on"),
            p,
            cx,
        );
        card = card.child(setting_row(
            "Only with a button",
            if control.moves == TiltUse::Look {
                "Aims only while the button is on, from how you hold it then. The button keeps its usual job, so the aim trigger works well."
            } else {
                "Steers only while the button is on. The button keeps its usual job."
            },
            picker,
            p,
        ));
        if control.button.is_some() {
            card = card.child(hold_or_toggle(control.toggle, p, cx, |this, toggle| {
                if let Some(control) = this.controller_draft.tilt.as_mut() {
                    control.toggle = toggle;
                }
            }));
        }
        let (low, high) = TILT_RANGE;
        card = card.child(stepper(
            "tilt-range",
            "Lean for a full push",
            format!("{:.0}\u{00b0}", control.range()),
            (control.range() - low) / (high - low),
            p,
            cx,
            |this, way| {
                if let Some(control) = this.controller_draft.tilt.as_mut() {
                    control.range += way * 5.0;
                    control.range = control.range();
                }
            },
        ));
    }
    page.child(model).child(card)
}

// ------------------------------------------------------------------------------------ profiles

fn profiles_page(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    // Loading another profile would throw away what is being edited.
    let locked = dirty(app);
    let new = widgets::secondary_icon_button(
        "controllers-new-profile",
        "icons/plus.svg",
        "New profile",
        p,
    )
    .flex_none();
    let mut list = panel(p);
    for (index, profile) in app.controller_profiles.iter().enumerate() {
        let name = profile.name.clone();
        let on = name.eq_ignore_ascii_case(&app.controller_loaded.name);
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .when(index > 0, |row| {
                row.pt(px(12.0)).border_t_1().border_color(rgb(p.line))
            })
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
                            .child(name.clone()),
                    )
                    .child(widgets::meta_text(profile_summary(profile), p)),
            );
        if on {
            row = row.child(widgets::status_chip("In use", Tone::Success, p));
        } else {
            let load = widgets::secondary_button_sized(
                SharedString::from(format!("profile-load-{name}")),
                "Use",
                p,
                13.0,
                12.0,
                4.0,
            );
            let pick = name.clone();
            row = row.child(if locked {
                widgets::disabled(load)
            } else {
                load.on_click(cx.listener(move |this, _, _, cx| {
                    this.load_controller_profile(&pick, cx);
                    cx.notify();
                }))
                .pad_focus()
            });
        }
        if !name.eq_ignore_ascii_case(DEFAULT_PROFILE) {
            let drop = widgets::ghost_icon_button_sized(
                SharedString::from(format!("profile-delete-{name}")),
                "icons/trash.svg",
                "Delete",
                p,
                13.0,
                12.0,
                4.0,
            );
            row = row.child(if locked {
                widgets::disabled(drop)
            } else {
                drop.on_click(cx.listener(move |this, _, _, cx| {
                    this.prompt_delete_controller_profile(&name);
                    cx.notify();
                }))
                .pad_focus()
            });
        }
        list = list.child(row);
    }
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .child(title(
                    "Profiles",
                    if locked {
                        "Save or undo your changes first, then you can switch profiles."
                    } else {
                        "A profile keeps your buttons, sticks and mouse settings together."
                    },
                    p,
                ))
                .child(if locked {
                    widgets::disabled(new)
                } else {
                    new.on_click(cx.listener(|this, _, _, cx| {
                        this.open_controller_new_dialog();
                        cx.notify();
                    }))
                    .pad_focus()
                }),
        )
        .child(list)
        .child(port_rules(app, p, cx))
}

/// Which port switches to which profile while it runs.
fn port_rules(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let ports: Vec<(String, String)> = app
        .ports
        .rows
        .iter()
        .filter(|row| row.installed)
        .map(|row| (row.id.clone(), row.name.clone()))
        .collect();
    let rules = profiles::port_profiles(&app.snapshot.settings);
    let mut card = panel(p)
        .child(widgets::eyebrow("A PROFILE FOR EACH PORT", p))
        .child(widgets::meta_text(
            "The port switches to its profile when it starts and back when you quit.",
            p,
        ));
    if ports.is_empty() {
        return card.child(widgets::meta_text("Install a port first.", p));
    }
    for (port, profile) in &rules {
        let name = ports
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(port))
            .map_or(port.as_str(), |(_, name)| name.as_str());
        let port = port.clone();
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(format!("{name} uses {profile}")),
                )
                .child(
                    widgets::ghost_button_sized(
                        SharedString::from(format!("port-rule-drop-{port}")),
                        "Remove",
                        p,
                        13.0,
                        12.0,
                        4.0,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_controller_port_profile(&port, None, cx);
                    }))
                    .pad_focus(),
                ),
        );
    }
    let chosen = app
        .controller_rule_port
        .as_deref()
        .and_then(|id| ports.iter().find(|(port, _)| port.eq_ignore_ascii_case(id)))
        .unwrap_or(&ports[0])
        .clone();
    let ids: Vec<String> = ports.iter().map(|(id, _)| id.clone()).collect();
    let names: Vec<String> = app
        .controller_profiles
        .iter()
        .map(|profile| profile.name.clone())
        .collect();
    let current = rules
        .iter()
        .find(|(port, _)| port.eq_ignore_ascii_case(&chosen.0))
        .map(|(_, name)| name.clone());
    card.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .text_size(px(13.0))
            .text_color(rgb(p.text))
            .child("When I play")
            .child(dropdown::choice(
                app,
                "port-rule-port",
                190.0,
                chosen.1.clone(),
                "Port",
                ports
                    .iter()
                    .map(|(id, name)| (name.clone(), *id == chosen.0))
                    .collect(),
                p,
                cx,
                move |this, index, _| this.controller_rule_port = ids.get(index).cloned(),
            ))
            .child("use")
            .child(dropdown::choice(
                app,
                "port-rule-profile",
                190.0,
                current
                    .clone()
                    .unwrap_or_else(|| "the profile in use".to_owned()),
                "Profile",
                names
                    .iter()
                    .map(|name| (name.clone(), current.as_deref() == Some(name.as_str())))
                    .collect(),
                p,
                cx,
                move |this, index, cx| {
                    if let Some(name) = names.get(index) {
                        this.set_controller_port_profile(&chosen.0, Some(name), cx);
                    }
                },
            )),
    )
}

// ------------------------------------------------------------------------------------ setup

fn driver_row(driver: &DriverStatus, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let id = driver.id;
    let mut card = panel(p)
        .gap(px(8.0))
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
                        .child(driver.title.clone()),
                )
                .child(widgets::status_chip(
                    if driver.ok { "Ready" } else { "Needs setup" },
                    if driver.ok {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                    p,
                )),
        )
        .child(widgets::meta_text(driver.detail.clone(), p))
        .child(widgets::meta_text(driver.note.clone(), p));
    if let Some(action) = driver.action.clone() {
        let label = action.clone();
        card = card.child(
            div().flex().child(
                widgets::secondary_button_sized(
                    SharedString::from(format!("driver-install-{id}")),
                    action,
                    p,
                    13.0,
                    12.0,
                    8.0,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.install_controller_driver(id, &label, cx);
                    cx.notify();
                }))
                .pad_focus(),
            ),
        );
    }
    card
}

/// Whether the launcher or Steam reads the controllers. Both at once press everything twice.
fn reader_card(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    use vl_services::controllers::READER_KEY;
    let chosen = app.snapshot.settings.string(READER_KEY).unwrap_or("auto");
    let help = match chosen {
        "steam" => {
            "Steam handles every controller it knows, and ViceLauncher only passes on what Steam makes of them. This needs ports started from Steam."
        }
        "port" => {
            "The port gets your controller as it is, so PlayStation controllers keep their button names, light bar and triggers where a port supports them. Button changes, tilt control and paddles set here do nothing in the game."
        }
        "launcher" => {
            "ViceLauncher reads controllers itself, with the buttons, paddles and gyro you set here. Close Steam while you play, or turn Steam Input off for the port."
        }
        _ => {
            "Steam handles them when Steam started the port or ViceLauncher with Steam Input on. Otherwise ViceLauncher reads them itself."
        }
    };
    panel(p)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgb(p.text))
                                .child("Who reads the controller"),
                        )
                        .child(widgets::meta_text(help, p)),
                )
                .child(
                    segments(
                        "controller-reader",
                        &[
                            ("Automatic", !matches!(chosen, "steam" | "launcher" | "port")),
                            ("ViceLauncher", chosen == "launcher"),
                            ("Steam Input", chosen == "steam"),
                            ("The port", chosen == "port"),
                        ],
                        p,
                        cx,
                        |this, index, cx| {
                            let reader = ["auto", "launcher", "steam", "port"][index.min(3)];
                            this.set_setting(READER_KEY, serde_json::json!(reader), cx);
                        },
                    )
                    .flex_none(),
                ),
        )
        .child(widgets::meta_text(
            "To use a Steam Input layout: open the port on the Ports page and press Add to Steam, restart Steam, then start it from your Steam library. Every port has its own layout there.",
            p,
        ))
}

/// TrueKeys, for players without a controller.
fn truekeys_card(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    use vl_services::truekeys;
    let settings = &app.snapshot.settings;
    let installed = truekeys::installed(settings);
    let busy = app.tasks.contains_key("truekeys");
    let version = settings
        .string(truekeys::VERSION_KEY)
        .filter(|_| installed)
        .unwrap_or_default();
    let button = |id: &'static str, label: &'static str| {
        widgets::secondary_button_sized(id, label, p, 13.0, 12.0, 8.0).pad_focus()
    };
    let mut buttons = div().flex().flex_wrap().gap(px(8.0));
    if busy {
        buttons = buttons.child(widgets::meta_text("Working\u{2026}", p));
    } else if installed {
        buttons = buttons
            .child(
                button("truekeys-update", "Update")
                    .on_click(cx.listener(|this, _, _, cx| this.change_truekeys(true, cx))),
            )
            .when(
                truekeys::program(&app.snapshot.local_root).is_some(),
                |row| {
                    row.child(button("truekeys-keys", "Change keys").on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Err(error) = truekeys::open(&this.snapshot.local_root) {
                                this.show_info("TrueKeys did not open", error);
                            }
                            cx.notify();
                        },
                    )))
                },
            )
            .child(
                button("truekeys-remove", "Remove")
                    .on_click(cx.listener(|this, _, _, cx| this.ask_truekeys(false, cx))),
            );
    } else {
        buttons = buttons.child(
            button("truekeys-install", "Install")
                .on_click(cx.listener(|this, _, _, cx| this.ask_truekeys(true, cx))),
        );
    }
    buttons = buttons.child(
        button("truekeys-page", "About TrueKeys").on_click(cx.listener(|this, _, _, cx| {
            if let Err(error) = vl_platform::open_url(truekeys::PAGE) {
                this.set_status(error.to_string(), false, cx);
            }
        })),
    );
    panel(p)
        .gap(px(8.0))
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
                        .child("Keyboard and mouse with TrueKeys"),
                )
                .when(installed, |row| {
                    row.child(widgets::status_chip(
                        SharedString::from(format!("Installed {version}").trim().to_owned()),
                        Tone::Success,
                        p,
                    ))
                }),
        )
        .child(widgets::meta_text(
            "Most ports turn your keyboard into a pretend controller. With this mod every key does its own thing in the game, and the game shows your keys in its hints.",
            p,
        ))
        .child(widgets::meta_text(
            "It works for all ports that load the game's own libraries, such as VODKA, Darner, Coroq and PengVIn. larp-more-better 0.9 does not work with it yet and keeps its own keyboard controls. A controller still works too.",
            p,
        ))
        .children(truekeys::overlay_key(settings).map(|key| overlay_key_row(app, key, p, cx)))
        .child(buttons)
}

/// TrueKeys holds the mouse, so a window over the game needs a key that lets it go.
fn overlay_key_row(
    app: &LauncherApp,
    key: String,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    use vl_services::truekeys::OVERLAY_KEYS;
    let name = |key: &str| if key.is_empty() { "Off" } else { key }.to_owned();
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
                        .text_size(px(13.0))
                        .text_color(rgb(p.text))
                        .child("Key that frees the mouse"),
                )
                .child(widgets::meta_text(
                    "Mouse stuck when you open the port's own menu? Press this key in the game to get the cursor, and once more to play on. For ports with an F10 menu, F10 should do both at once.",
                    p,
                )),
        )
        .child(super::super::dropdown::choice(
            app,
            "truekeys-overlay-key",
            120.0,
            name(&key),
            "Key that frees the mouse",
            OVERLAY_KEYS
                .iter()
                .map(|known| (name(known), known.eq_ignore_ascii_case(&key)))
                .collect(),
            p,
            cx,
            |this, index, cx| {
                let key = OVERLAY_KEYS.get(index).copied().unwrap_or("");
                match vl_services::truekeys::set_overlay_key(&this.snapshot.settings, key) {
                    Ok(()) => this.set_status("Saved. It counts from the next start.", true, cx),
                    Err(error) => {
                        this.show_info("Could not change the key", error);
                        cx.notify();
                    }
                }
            },
        ))
}

fn setup_page(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let gone = app.controllers_view.disconnected.len();
    let mut page = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(title(
            "Setup",
            if vl_services::mac::ON_MAC {
                "How the launcher uses your controller."
            } else {
                "What this PC needs so changed buttons reach your games."
            },
            p,
        ))
        .child(
            panel(p)
                .child(switch_row(
                    "controllers-ui-navigation",
                    "Use the controller to move around the launcher",
                    app.snapshot
                        .settings
                        .boolean("controllerUiNavigation", true),
                    p,
                    cx,
                    |this, cx| this.toggle_setting("controllerUiNavigation", cx),
                ))
                .child(switch_row(
                    "controllers-auto-pair",
                    "Pair any controller in pairing mode with this PC",
                    auto_pair(app),
                    p,
                    cx,
                    |this, cx| this.toggle_setting("controllerAutoPair", cx),
                ))
                .child(widgets::meta_text(
                    "A controller remembers one device. Turn this off before you pair a controller with your console or phone nearby.",
                    p,
                ))
                .child(switch_row(
                    "controllers-demo-toggle",
                    "Show a pretend controller, to try things out",
                    app.controllers_demo,
                    p,
                    cx,
                    |this, cx| this.set_controller_demo(!this.controllers_demo, cx),
                ))
                .when(gone > 0, |card| {
                    card.child(
                        div().flex().child(
                            widgets::secondary_button(
                                "controllers-reconnect",
                                format!("Reconnect ({gone})"),
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.reconnect_controllers(cx)))
                            .pad_focus(),
                        ),
                    )
                }),
        );
    page = page
        // TrueKeys is a mod for Windows and Linux ports, and Mac ports always read by themselves.
        .when(!vl_services::mac::ON_MAC, |page| {
            page.child(truekeys_card(app, p, cx))
                .child(reader_card(app, p, cx))
        });
    for driver in &app.controllers_drivers {
        page = page.child(driver_row(driver, p, cx));
    }
    let summary = vl_services::controllers::linux_input_summary();
    page.when(!summary.is_empty(), |page| {
        page.child(widgets::meta_text(summary, p))
    })
    .child(widgets::meta_text(
        "Switch 2 support uses the protocol from CareyScott/switch2controllerpc (MIT), Steam Controller support that from SDL (zlib), and other controllers the button layouts of SDL_GameControllerDB (zlib). Changed buttons work in games while ViceLauncher is open.",
        p,
    ))
}

// ------------------------------------------------------------------------------------ shell

/// What games get to see of this controller, with a way to fix it when that is nothing.
fn sight_line(
    device: &DeviceSnapshot,
    by_steam: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Div {
    use vl_services::controllers::GameSight;
    let (icon, ink, text) = match device.sight {
        GameSight::Itself if by_steam => (
            "icons/check.svg",
            p.success,
            "Steam Input passes this controller on. Set its buttons, paddles and gyro in Steam.",
        ),
        GameSight::Itself => (
            "icons/check.svg",
            p.success,
            "Games can use this controller.",
        ),
        GameSight::Virtual if device.kind.is_steam() => (
            "icons/check.svg",
            p.success,
            "Games see it as an Xbox 360 controller while ViceLauncher is open. Close Steam while you play, or choose Steam Input in Setup, so nothing is pressed twice.",
        ),
        GameSight::Virtual => (
            "icons/check.svg",
            p.success,
            "Games see it as an Xbox 360 controller while ViceLauncher is open.",
        ),
        GameSight::Nothing => (
            "icons/alert.svg",
            p.warn,
            "Games cannot see this controller yet. It needs the virtual controller.",
        ),
    };
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            svg()
                .flex_none()
                .path(icon)
                .size(px(14.0))
                .text_color(rgb(ink)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(text),
        )
        .when(device.sight == GameSight::Nothing, |row| {
            row.child(accent_button(
                "controller-sight-fix",
                "Set it up",
                p,
                cx,
                |this, cx| {
                    if cfg!(target_os = "linux") {
                        this.fix_controller_permissions(cx);
                    } else {
                        this.controllers_page = ControllersPage::Setup;
                    }
                },
            ))
        })
}

fn notice(text: &str, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let fix = vl_services::controllers::needs_input_permission_fix(text);
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(widgets::with_alpha(p.warn, 0x1E))
        .child(
            svg()
                .path("icons/alert.svg")
                .size(px(16.0))
                .flex_none()
                .text_color(rgb(p.warn)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(rgb(p.text))
                .child(text.to_owned()),
        )
        .when(fix, |row| {
            row.child(accent_button(
                "controller-fix-permissions",
                "Fix",
                p,
                cx,
                |this, cx| this.fix_controller_permissions(cx),
            ))
        })
}

fn auto_pair(app: &LauncherApp) -> bool {
    app.snapshot.settings.boolean("controllerAutoPair", true)
}

/// One quiet line under the controllers: whether the launcher is looking for more.
fn search_line(app: &LauncherApp, p: &Palette) -> Div {
    let on = auto_pair(app);
    div()
        .px(px(12.0))
        .py(px(4.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            svg()
                .flex_none()
                .path(if on {
                    "icons/refresh.svg"
                } else {
                    "icons/alert.svg"
                })
                .size(px(12.0))
                .text_color(rgb(if on { widgets::chart_ink(p) } else { p.muted })),
        )
        .child(
            widgets::meta_text(
                if on {
                    "Looking for controllers"
                } else {
                    "Automatic pairing is off"
                },
                p,
            )
            .flex_1()
            .min_w(px(0.0)),
        )
}

/// How to put each kind of controller in pairing mode.
const PAIR_STEPS: [(&str, &str); 6] = [
    (
        "PS5",
        "Hold Create and the PS button until the light bar flashes.",
    ),
    (
        "PS4",
        "Hold Share and the PS button until the light bar flashes.",
    ),
    (
        "Xbox",
        "Hold the small pair button on the top edge until the Xbox button blinks fast.",
    ),
    (
        "Switch 2",
        "Hold the small sync button until the lights run back and forth.",
    ),
    (
        "Steam",
        "Plug it in, or use its puck or receiver. For Bluetooth, switch it on with Steam, B and R1 held, or Steam and Y on the one from 2015.",
    ),
    (
        "Others",
        "Hold the pairing button named in its manual until its light flashes, then press any button once. If it has an X, D and S mode, X is the best one on Windows.",
    ),
];

pub fn pair_steps(p: &Palette) -> Div {
    let mut list = div().w_full().flex().flex_col().gap(px(8.0));
    for (name, how) in PAIR_STEPS {
        list = list.child(
            div()
                .flex()
                .gap(px(12.0))
                .text_size(px(13.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(72.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_color(rgb(p.muted))
                        .child(how),
                ),
        );
    }
    list
}

/// What the search is doing right now, while there is something to say.
pub fn pair_banner(
    view: &ControllersSnapshot,
    auto: bool,
    p: &Palette,
    cx: &mut Context<LauncherApp>,
) -> Option<Div> {
    let state = &view.pairing;
    let missing = view
        .devices
        .iter()
        .find_map(|device| device.kind.other_half());
    let (icon, head, line) = match (state, missing) {
        (PairState::Idle | PairState::Searching, Some(half)) => (
            "icons/refresh.svg",
            if half == ControllerKind::Switch2JoyConLeft {
                "Looking for the left Joy-Con".to_owned()
            } else {
                "Looking for the right Joy-Con".to_owned()
            },
            if auto || *state == PairState::Searching {
                "Press a button on it. If it is new to this PC, hold its sync button instead. The two then work as one controller."
            } else {
                "Press a button on it. If it is new to this PC, press Pair Switch 2 controller and hold its sync button. The two then work as one controller."
            },
        ),
        (PairState::Idle, None) => return None,
        (PairState::Searching, None) if auto => return None,
        (PairState::Ready, _) => (
            "icons/controller.svg",
            "A Switch 2 controller is in pairing mode".to_owned(),
            "Use it on this PC? If you are pairing it with your console, leave this alone.",
        ),
        (PairState::Searching, None) => (
            "icons/refresh.svg",
            "Hold the sync button on the controller until its lights move".to_owned(),
            "It then belongs to this PC. To use it on your console again, pair it there again.",
        ),
        (PairState::Pairing(name), _) => (
            "icons/refresh.svg",
            format!("Pairing {name}"),
            "Keep it close to this PC. This takes a few seconds.",
        ),
        (PairState::Paired(name), _) => (
            "icons/check.svg",
            format!("{name} is paired with this PC"),
            "From now on it connects by itself when you switch it on.",
        ),
    };
    let ready = *state == PairState::Ready;
    Some(
        panel(p)
            .flex_row()
            .items_center()
            .child(
                svg()
                    .flex_none()
                    .path(icon)
                    .size(px(16.0))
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
                            .child(head),
                    )
                    .child(widgets::meta_text(line, p)),
            )
            .when(ready, |row| {
                row.child(accent_button(
                    "controllers-pair-found",
                    "Use on this PC",
                    p,
                    cx,
                    |this, cx| this.pair_controller(cx),
                ))
            }),
    )
}

/// Stays at the bottom of the page while there is something to save.
fn save_bar(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> Div {
    let new = app.controller_loaded.is_default_name();
    let copy = format!("{} copy", app.controller_draft.name);
    div()
        .flex_none()
        .px(px(24.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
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
                        .child(if new {
                            "Save these changes as a profile to use them".to_owned()
                        } else {
                            format!(
                                "Changes to \u{201c}{}\u{201d} are not saved yet",
                                app.controller_loaded.name
                            )
                        }),
                )
                .child(widgets::meta_text("Games get them once they are saved.", p)),
        )
        .child(
            widgets::ghost_button("mapping-revert", "Undo all", p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.revert_controller_draft(cx);
                    cx.notify();
                }))
                .pad_focus(),
        )
        .when(!new, |bar| {
            bar.child(
                widgets::secondary_button("mapping-save-as", "Save as new", p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_controller_save_dialog(copy.clone());
                        cx.notify();
                    }))
                    .pad_focus(),
            )
        })
        .child(accent_button("mapping-save", "Save", p, cx, |this, cx| {
            this.save_controller_draft(cx)
        }))
}

pub fn render(app: &LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let device = selected(app);
    let kind = device.map_or_else(|| app.controller_kind(), |device| device.kind);
    let page = match app.controllers_page {
        ControllersPage::Live => match device {
            Some(device) => live_page(app, device, p, cx),
            None => searching(app, p, cx),
        },
        ControllersPage::Buttons => div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(title(
                "Buttons",
                if kind.is_switch() {
                    "Choose a button on the left, then what it should do in games on the right. A, B, X and Y already do what is printed on them."
                } else {
                    "Choose a button on the left, then what it should do in games on the right."
                },
                p,
            ))
            .child(controllers_mapping::render(app, kind, device, p, cx)),
        ControllersPage::Sticks => sticks_page(app, device, p, cx),
        ControllersPage::Mouse => mouse_page(app, kind, p, cx),
        ControllersPage::Tilt => tilt_page(app, device, p, cx),
        ControllersPage::Profiles => profiles_page(app, p, cx),
        ControllersPage::Setup => setup_page(app, p, cx),
    };
    let note = app.controllers_view.note.trim();
    let content = div()
        .w_full()
        .max_w(px(1100.0))
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .children(pair_banner(&app.controllers_view, auto_pair(app), p, cx))
        .when(!note.is_empty(), |this| this.child(notice(note, p, cx)))
        // The virtual controller that carries changed buttons into a game needs a driver, which
        // macOS only takes from programs that Apple has approved.
        .when(
            vl_services::mac::ON_MAC
                && !matches!(
                    app.controllers_page,
                    ControllersPage::Live | ControllersPage::Setup
                ),
            |this| {
                this.child(notice(
                    "Mac ports read your controller themselves, so what you change here does not reach them. Change buttons in the port's own settings.",
                    p,
                    cx,
                ))
            },
        )
        .child(widgets::rise(
            page,
            format!("controllers-in-{}", app.controllers_page.label()),
            0,
        ));
    div()
        .size_full()
        .flex()
        .child(side_menu(app, p, cx))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(SharedString::from(format!(
                            "controllers-scroll-{}",
                            app.controllers_page.label()
                        )))
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .child(content),
                )
                .when(dirty(app), |column| column.child(save_bar(app, p, cx))),
        )
        .when(app.controllers_page == ControllersPage::Buttons, |row| {
            row.child(controllers_mapping::editor(app, kind, p, cx))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vl_core::controller::Target;

    #[test]
    fn dead_zone_steps_stay_even_and_in_range() {
        let mut value = 0.0;
        for _ in 0..30 {
            value = nudge(value, 1.0);
        }
        assert_eq!(percent(value), "50%");
        assert_eq!(percent(nudge(0.1, -1.0)), "8%");
        assert_eq!(nudge(0.0, -1.0), 0.0);
        // A value Fix drift left between two steps still moves.
        assert!(nudge(0.07, 1.0) > 0.07 && nudge(0.07, -1.0) < 0.07);
    }

    #[test]
    fn summaries_name_what_a_profile_changes() {
        let mut profile = ControllerProfile::new("Test");
        assert_eq!(profile_summary(&profile), "Nothing changed");
        profile.set_target(InputId::South, Target::Disabled);
        profile.sticks.swap = true;
        assert_eq!(
            profile_summary(&profile),
            "1 button changed  \u{00b7}  sticks tuned"
        );
        profile.tilt = Some(TiltControl::new(TiltUse::Steer));
        assert!(profile_summary(&profile).ends_with("tilt control"));
    }
}
