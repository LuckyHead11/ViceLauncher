//! Seasonal ornament layer: string lights and sparse snowflakes, drawn above
//! the main window like the WPF `FestiveOverlay`. The Santa hat is part of the
//! `logo-christmas.png` header asset, not painted here.

use std::cell::Cell;
use std::f32::consts::PI;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, BorderStyle, Bounds, Corners, Edges, PathBuilder,
    Pixels, Window, canvas, div, point, px, quad, rgb, rgba,
};

use super::palette::Palette;

#[derive(Clone, Copy)]
struct Flake {
    x: f32,
    y: f32,
    radius: f32,
    vy: f32,
    sway: f32,
    phase: f32,
    sway_speed: f32,
    angle: f32,
    spin: f32,
    alpha: f32,
}

fn make_flakes() -> Vec<Flake> {
    let mut state: u32 = 20_261_220;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((state >> 8) as f32) / ((1u32 << 24) as f32)
    };
    let mut flakes = Vec::with_capacity(22);
    for _ in 0..22 {
        flakes.push(Flake {
            x: next(),
            y: -0.25 + next() * 1.15,
            radius: 3.0 + next() * 4.0,
            vy: 24.0 + next() * 31.0,
            sway: 8.0 + next() * 18.0,
            phase: next() * std::f32::consts::TAU,
            sway_speed: 0.8 + next() * 1.0,
            angle: next() * std::f32::consts::TAU,
            spin: -1.2 + next() * 2.4,
            alpha: 0.75 + next() * 0.4,
        });
    }
    flakes
}

fn flakes() -> &'static [Flake] {
    static FLAKES: OnceLock<Vec<Flake>> = OnceLock::new();
    FLAKES.get_or_init(make_flakes)
}

fn cord_y(x: f32) -> f32 {
    4.4 + 1.25 * (x / 46.0 + 0.35).sin()
}

fn is_dark(window_color: u32) -> bool {
    let r = ((window_color >> 16) & 0xff) as f32;
    let g = ((window_color >> 8) & 0xff) as f32;
    let b = (window_color & 0xff) as f32;
    (0.299 * r + 0.587 * g + 0.114 * b) < 128.0
}

fn paint_scene(bounds: Bounds<Pixels>, window: &mut Window, dark: bool, elapsed: f32) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width < 140.0 || height < 120.0 {
        return;
    }
    let origin = bounds.origin;
    let at = |x: f32, y: f32| origin + point(px(x), px(y));

    // Snow: the same six-armed crystal WPF draws, drifting and turning.
    let flakes = flakes();
    let scale = (width / 1320.0).clamp(0.82, 1.22);
    let (sr, sg, sb, base_alpha) = if dark {
        (232u32, 241u32, 255u32, 56.0f32)
    } else {
        (94u32, 120u32, 150u32, 43.0f32)
    };
    for flake in flakes {
        let top = -(flake.radius + 15.0);
        let bottom = height + flake.radius + 8.0;
        let range = bottom - top;
        let raw_y = flake.y * height + flake.vy * elapsed;
        let cy = if raw_y > bottom {
            top + (raw_y - top).rem_euclid(range)
        } else {
            raw_y
        };
        if !(-12.0..=height + 12.0).contains(&cy) {
            continue;
        }
        let cx =
            width * flake.x + (flake.phase + flake.sway_speed * elapsed).sin() * flake.sway * scale;
        let radius = flake.radius * scale;
        let angle = flake.angle + flake.spin * elapsed;
        let alpha = (base_alpha * flake.alpha).round().clamp(0.0, 255.0) as u32;
        let mut builder = PathBuilder::stroke(px(1.05));
        for arm in 0..3 {
            let arm_angle = PI * arm as f32 / 3.0 + angle;
            let dx = arm_angle.cos() * radius;
            let dy = arm_angle.sin() * radius;
            builder.move_to(at(cx - dx, cy - dy));
            builder.line_to(at(cx + dx, cy + dy));
            for sign in [-1.0f32, 1.0] {
                let bx = cx + sign * dx * 0.56;
                let by = cy + sign * dy * 0.56;
                for branch in [-1.0f32, 1.0] {
                    let branch_angle = arm_angle + branch * 0.72;
                    builder.move_to(at(bx, by));
                    builder.line_to(at(
                        bx + sign * branch_angle.cos() * radius * 0.28,
                        by + sign * branch_angle.sin() * radius * 0.28,
                    ));
                }
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, rgba((sr << 24) | (sg << 16) | (sb << 8) | alpha));
        }
    }

    // String lights along the top edge: sagging cord plus red, gold and green bulbs.
    let (cr, cg, cb, ca) = if dark {
        (154u32, 162u32, 173u32, 105u32)
    } else {
        (95u32, 102u32, 114u32, 88u32)
    };
    let mut cord = PathBuilder::stroke(px(1.0));
    cord.move_to(at(0.0, cord_y(0.0)));
    let mut x = 4.0f32;
    while x <= width + 4.0 {
        cord.line_to(at(x, cord_y(x)));
        x += 4.0;
    }
    if let Ok(path) = cord.build() {
        window.paint_path(path, rgba((cr << 24) | (cg << 16) | (cb << 8) | ca));
    }
    const BULBS: [u32; 3] = [0xE15A64, 0xF2C46A, 0x62B580];
    let mut x = 22.0f32;
    let mut index = 0usize;
    while x < width - 10.0 {
        let y = cord_y(x) + 4.1;
        window.paint_quad(quad(
            Bounds::new(at(x - 2.25, y - 2.65), gpui::size(px(4.5), px(5.3))),
            Corners::all(px(2.25)),
            rgb(BULBS[index % BULBS.len()]),
            Edges::default(),
            gpui::transparent_black(),
            BorderStyle::default(),
        ));
        window.paint_quad(quad(
            Bounds::new(
                at(x - 0.65 - 0.65, y - 0.75 - 0.65),
                gpui::size(px(1.3), px(1.3)),
            ),
            Corners::all(px(0.65)),
            rgba(0xFFFFFF5A),
            Edges::default(),
            gpui::transparent_black(),
            BorderStyle::default(),
        ));
        x += 42.0;
        index += 1;
    }
}

/// Full-window, non-interactive overlay. When Reduce Motion is on, snow is
/// drawn still (the WPF timer stops too).
pub fn overlay(p: &Palette, reduce_motion: bool) -> AnyElement {
    let dark = is_dark(p.window);
    let clock = Rc::new(Cell::new(0.0f32));
    let paint_clock = clock.clone();
    let scene = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint_scene(bounds, window, dark, paint_clock.get()),
    )
    .size_full();
    let scene: AnyElement = if reduce_motion {
        scene.into_any_element()
    } else {
        let anim_clock = clock.clone();
        scene
            .with_animation(
                "festive-overlay-snow",
                Animation::new(Duration::from_secs(86_400))
                    .repeat()
                    .with_max_fps(30.0),
                move |el, t| {
                    anim_clock.set(t * 86_400.0);
                    el
                },
            )
            .into_any_element()
    };
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .child(scene)
        .into_any_element()
}
