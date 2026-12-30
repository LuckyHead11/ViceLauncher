//! Drawn cover art. No port ships artwork, so each one gets its own coastal night scene, worked
//! out from its id: the same port always looks the same, and no two look alike.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::ui::language::ParentElement;
use gpui::prelude::*;
use gpui::{
    Div, FontWeight, ObjectFit, PathBuilder, RenderImage, canvas, div, img, linear_color_stop,
    linear_gradient, point, px, rgb,
};

use super::palette::Palette;
use super::palette_extra::{Radial, extra};
use super::widgets::with_alpha;

type Rgb = [f32; 3];

/// Sky top, sky middle, horizon glow, sun top, sun bottom.
const SCENES: [[u32; 5]; 8] = [
    [0x1B1040, 0x8A2A8C, 0xFF7A59, 0xFFE27A, 0xFF3D81],
    [0x071A3A, 0x17558F, 0x5CE0D8, 0xF7FFD1, 0x33C9E6],
    [0x2A0B2E, 0xB32A5B, 0xFFB35C, 0xFFF0A8, 0xFF6A3D],
    [0x0B0F2E, 0x4530A8, 0xE255C8, 0xFFD0F2, 0xB14BFF],
    [0x04211F, 0x0E6E63, 0xF4C95D, 0xFFF3B8, 0xF58B3B],
    [0x120A28, 0x33246F, 0x5AA8FF, 0xE4F1FF, 0x6F7BFF],
    [0x30080F, 0xA32138, 0xFF9466, 0xFFE6B0, 0xF0415E],
    [0x101629, 0x3D4F86, 0xF5A3B7, 0xFFF1E6, 0xF56D91],
];

/// Painted pictures by name and size.
type Covers = HashMap<(String, (u32, u32)), Arc<RenderImage>>;

thread_local! {
    static COVERS: RefCell<Covers> = RefCell::new(HashMap::new());
}

struct Dice(u64);

impl Dice {
    fn new(text: &str) -> Self {
        let hash = text
            .trim()
            .to_lowercase()
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            });
        Self(hash | 1)
    }

    /// 0 up to 1.
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }
}

fn color(value: u32) -> Rgb {
    [16, 8, 0].map(|shift| ((value >> shift) & 0xFF) as f32)
}

fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    let amount = amount.clamp(0.0, 1.0);
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * amount)
}

struct Scene {
    width: usize,
    height: usize,
    pixels: Vec<Rgb>,
}

impl Scene {
    /// A soft round dot; palms are drawn as rows of them.
    fn dot(&mut self, x: f32, y: f32, radius: f32, ink: Rgb) {
        let (left, right) = (
            (x - radius - 1.0).max(0.0) as usize,
            (x + radius + 2.0).max(0.0) as usize,
        );
        let (top, bottom) = (
            (y - radius - 1.0).max(0.0) as usize,
            (y + radius + 2.0).max(0.0) as usize,
        );
        for row in top..bottom.min(self.height) {
            for column in left..right.min(self.width) {
                let away = (column as f32 - x).hypot(row as f32 - y);
                let cover = (radius + 0.5 - away).clamp(0.0, 1.0);
                let pixel = &mut self.pixels[row * self.width + column];
                *pixel = mix(*pixel, ink, cover);
            }
        }
    }

    fn palm(&mut self, x: f32, base: f32, tall: f32, lean: f32, ink: Rgb) {
        let trunk = |t: f32| (x + lean * t * t, base - tall * t);
        for step in 0..=160 {
            let t = step as f32 / 160.0;
            let (at_x, at_y) = trunk(t);
            self.dot(at_x, at_y, tall * (0.028 - 0.014 * t), ink);
        }
        let (top_x, top_y) = trunk(1.0);
        for frond in 0..9 {
            let angle = std::f32::consts::PI * (0.02 + 0.12 * frond as f32);
            let reach = tall * 0.46;
            for step in 0..=70 {
                let t = step as f32 / 70.0;
                let droop = tall * 0.34 * t * t;
                let at_x = top_x + angle.cos() * reach * t;
                let at_y = top_y - angle.sin() * reach * 0.62 * t + droop;
                self.dot(at_x, at_y, tall * 0.030 * (1.0 - t * 0.85), ink);
            }
        }
    }
}

/// Roof line of one row of buildings, as heights per column.
fn skyline(dice: &mut Dice, width: usize, low: f32, high: f32, block: f32) -> Vec<f32> {
    let mut roofs = Vec::with_capacity(width);
    while roofs.len() < width {
        let wide = dice.between(block * 0.5, block * 1.4).max(2.0) as usize;
        let mut tall = dice.between(low, high);
        if dice.roll() < 0.18 {
            tall *= 1.35;
        }
        let gap = if dice.roll() < 0.3 { wide / 3 } else { 0 };
        roofs.extend(std::iter::repeat_n(tall, wide));
        roofs.extend(std::iter::repeat_n(low * 0.5, gap));
    }
    roofs.truncate(width);
    roofs
}

/// One scene as BGRA bytes, the order the renderer takes.
fn paint(id: &str, width: usize, height: usize) -> Vec<u8> {
    let mut dice = Dice::new(id);
    for _ in 0..4 {
        dice.roll();
    }
    let scene_index = (dice.roll() * SCENES.len() as f32) as usize % SCENES.len();
    let [top, middle, glow, sun_top, sun_bottom] = SCENES[scene_index].map(color);
    let (w, h) = (width as f32, height as f32);
    let horizon = h * dice.between(0.66, 0.76);
    let square = width < height * 2;
    let sun_x = w * if square {
        dice.between(0.35, 0.65)
    } else {
        dice.between(0.58, 0.82)
    };
    let sun_r = h * dice.between(0.24, 0.33);
    let sun_y = horizon - sun_r * dice.between(0.35, 0.85);
    let block = h * 0.13;
    let far = skyline(&mut dice, width, h * 0.05, h * 0.17, block);
    let near = skyline(&mut dice, width, h * 0.03, h * 0.12, block * 1.3);
    let ink = mix(top, [6.0, 6.0, 14.0], 0.72);
    let far_ink = mix(middle, top, 0.62);

    let sky = |x: f32, y: f32| -> Rgb {
        let t = (y / horizon).clamp(0.0, 1.0);
        let mut pixel = if t < 0.6 {
            mix(top, middle, t / 0.6)
        } else {
            mix(middle, glow, (t - 0.6) / 0.4)
        };
        let away = (x - sun_x).hypot(y - sun_y);
        pixel = mix(
            pixel,
            sun_bottom,
            0.55 * (-(away / sun_r - 1.0).max(0.0) * 1.5).exp(),
        );
        let cover = (sun_r + 0.5 - away).clamp(0.0, 1.0);
        if cover > 0.0 {
            let down = (y - sun_y + sun_r) / (2.0 * sun_r);
            // Bands cut the lower half and widen towards the water.
            let band = ((down - 0.45) * 11.0).fract();
            let cut = if down > 0.45 && band < 0.12 + (down - 0.45) * 0.7 {
                0.0
            } else {
                1.0
            };
            pixel = mix(pixel, mix(sun_top, sun_bottom, down), cover * cut);
        }
        pixel
    };

    let mut scene = Scene {
        width,
        height,
        pixels: Vec::with_capacity(width * height),
    };
    for row in 0..height {
        let y = row as f32;
        for column in 0..width {
            let x = column as f32;
            let pixel = if y < horizon {
                let up = horizon - y;
                if up < near[column] {
                    ink
                } else if up < far[column] {
                    // Lit windows on a loose grid.
                    let cell = (column / 5 * 7919 + row / 5 * 104_729) % 97;
                    let lit = column % 5 < 2 && row % 5 < 2 && cell < 17 && up > 3.0;
                    if lit {
                        mix(far_ink, sun_top, 0.7)
                    } else {
                        far_ink
                    }
                } else {
                    let base = sky(x, y);
                    let star = ((column * 73_856_093) ^ (row * 19_349_663)) % 1009 == 0;
                    if star && y < horizon * 0.5 {
                        mix(base, [255.0; 3], 0.6)
                    } else {
                        base
                    }
                }
            } else {
                let depth = (y - horizon) / (h - horizon);
                let ripple = ((y * 1.9).sin() * 3.0 + (y * 0.7 + x * 0.05).sin() * 2.0) * depth;
                let mirrored = horizon - (y - horizon) * 1.7;
                let water = mix(
                    sky(x + ripple * 2.0, mirrored.max(0.0)),
                    ink,
                    0.42 + 0.35 * depth,
                );
                let path = (-((x + ripple * 4.0 - sun_x) / (sun_r * (0.5 + depth))).powi(2)).exp();
                let shine = path * (0.5 + 0.5 * (y * 2.3 + (x * 0.09).sin()).sin());
                mix(water, sun_top, 0.5 * shine * (1.0 - depth * 0.5))
            };
            scene.pixels.push(pixel);
        }
    }

    let palms = if square {
        1
    } else {
        2 + (dice.roll() * 3.0) as usize
    };
    for index in 0..palms {
        let x = if square {
            w * dice.between(0.12, 0.3)
        } else if index % 2 == 0 {
            w * dice.between(0.88, 0.97)
        } else {
            w * dice.between(0.44, 0.56)
        };
        let tall = h * dice.between(0.5, 0.78);
        let lean = tall * dice.between(-0.22, 0.22);
        scene.palm(x, h + 2.0, tall, lean, ink);
    }

    scene
        .pixels
        .iter()
        .flat_map(|[r, g, b]| [*b as u8, *g as u8, *r as u8, 255])
        .collect()
}

const SQUARE: (u32, u32) = (112, 112);
const WIDE: (u32, u32) = (960, 260);

fn cover(id: &str, size: (u32, u32)) -> Arc<RenderImage> {
    COVERS.with(|covers| {
        covers
            .borrow_mut()
            .entry((id.to_owned(), size))
            .or_insert_with(|| {
                let (width, height) = size;
                let buffer = image::RgbaImage::from_raw(
                    width,
                    height,
                    paint(id, width as usize, height as usize),
                )
                .unwrap_or_else(|| image::RgbaImage::new(width, height));
                Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
            })
            .clone()
    })
}

/// One soft light of a theme. Each theme places and stretches its own a little differently.
pub fn glow(theme: &str, radial: &Radial) -> Arc<RenderImage> {
    let name = format!("glow-{theme}-{:?}", radial);
    COVERS.with(|covers| {
        covers
            .borrow_mut()
            .entry((name, WIDE))
            .or_insert_with(|| {
                let mut dice = Dice::new(theme);
                let (cx, cy) = (
                    radial.cx + dice.between(-0.09, 0.09),
                    radial.cy + dice.between(-0.06, 0.06),
                );
                let (rx, ry) = (
                    radial.rx * dice.between(0.85, 1.2),
                    radial.ry * dice.between(0.85, 1.2),
                );
                let [r, g, b] = color(radial.rgb).map(|part| part as u8);
                let (width, height) = (192u32, 120u32);
                let mut bytes = Vec::with_capacity((width * height * 4) as usize);
                for y in 0..height {
                    for x in 0..width {
                        let away = ((x as f32 / width as f32 - cx) / rx)
                            .hypot((y as f32 / height as f32 - cy) / ry);
                        let light = (1.0 - away).clamp(0.0, 1.0);
                        // A little noise hides the steps between neighbouring alphas.
                        let alpha = f32::from(radial.alpha) * light * light * (3.0 - 2.0 * light)
                            + dice.roll()
                            - 0.5;
                        bytes.extend([b, g, r, alpha.clamp(0.0, 255.0).round() as u8]);
                    }
                }
                let buffer = image::RgbaImage::from_raw(width, height, bytes)
                    .unwrap_or_else(|| image::RgbaImage::new(width, height));
                Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
            })
            .clone()
    })
}

/// Words of a title on as few lines as fit `longest` characters each.
fn title_lines(title: &str, longest: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in title.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= longest => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// The title as white letters on a clear picture, in the lower left corner.
fn title_svg(title: &str, width: u32, height: u32, shade: bool) -> String {
    let (w, h) = (width as f32, height as f32);
    let longest = if width < height { 11 } else { 18 };
    let lines = title_lines(title, longest);
    let widest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1) as f32;
    // A bold letter is about 0.64 of its size wide.
    let size = (w * 0.86 / (widest * 0.64))
        .min(h * if width < height { 0.13 } else { 0.26 })
        .min(h * 0.8 / (lines.len().max(1) as f32 * 1.1));
    let mut text = String::new();
    for (index, line) in lines.iter().enumerate() {
        let y = h * 0.93 - (lines.len() - 1 - index) as f32 * size * 1.1;
        let line = line
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        text.push_str(&format!(
            r##"<text x="{:.1}" y="{y:.1}" font-size="{size:.1}" font-weight="700" fill="#ffffff" font-family="Segoe UI, Inter, Noto Sans, Cantarell, sans-serif">{line}</text>"##,
            w * 0.07
        ));
    }
    let back = if shade {
        r##"<defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0.4" stop-color="#080612" stop-opacity="0"/><stop offset="1" stop-color="#080612" stop-opacity="0.9"/></linearGradient></defs><rect width="100%" height="100%" fill="url(#s)"/>"##
    } else {
        ""
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{back}{text}</svg>"#
    )
}

/// Draws `over` on a BGRA picture (or on nothing) and packs it as a PNG file.
fn png(mut under: Vec<u8>, over: Option<&RenderImage>, width: u32, height: u32) -> Vec<u8> {
    if let Some(over) = over.and_then(|over| over.as_bytes(0))
        && over.len() == under.len()
    {
        for (base, top) in under
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(over.as_chunks::<4>().0)
        {
            let cover = f32::from(top[3]) / 255.0;
            if base[3] == 0 {
                *base = *top;
            } else {
                for part in 0..3 {
                    let mixed =
                        f32::from(base[part]) * (1.0 - cover) + f32::from(top[part]) * cover;
                    base[part] = mixed.round() as u8;
                }
            }
        }
    }
    for pixel in under.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut file = std::io::Cursor::new(Vec::new());
    let packed = image::RgbaImage::from_raw(width, height, under)
        .is_some_and(|picture| picture.write_to(&mut file, image::ImageFormat::Png).is_ok());
    if packed {
        file.into_inner()
    } else {
        Vec::new()
    }
}

/// The pictures Steam shows for a port: the same drawn scene, in each of its sizes.
pub fn steam_artwork(
    id: &str,
    title: &str,
    renderer: &gpui::SvgRenderer,
) -> vl_services::steam::Artwork {
    let scene = |width: u32, height: u32| paint(id, width as usize, height as usize);
    let words = |width: u32, height: u32, shade: bool| {
        // The renderer draws at twice the size it is asked for.
        renderer
            .render_single_frame(title_svg(title, width, height, shade).as_bytes(), 0.5)
            .ok()
    };
    let titled = |width, height| {
        png(
            scene(width, height),
            words(width, height, true).as_deref(),
            width,
            height,
        )
    };
    vl_services::steam::Artwork {
        portrait: titled(600, 900),
        wide: titled(920, 430),
        hero: png(scene(1920, 620), None, 1920, 620),
        logo: png(
            vec![0; 800 * 300 * 4],
            words(800, 300, false).as_deref(),
            800,
            300,
        ),
        icon: png(scene(256, 256), None, 256, 256),
    }
}

/// A small square picture, for pages with nothing on them.
pub fn thumb(id: &str, side: f32, radius: f32) -> gpui::Img {
    img(cover(id, SQUARE))
        .flex_none()
        .size(px(side))
        .rounded(px(radius))
        .object_fit(ObjectFit::Cover)
}

/// The wide picture of a port, for the top of a tile.
pub fn strip(id: &str, height: f32) -> gpui::Img {
    img(cover(id, WIDE))
        .w_full()
        .h(px(height))
        .object_fit(ObjectFit::Cover)
}

/// Fills its parent with a port's picture, faded so text on the left and below stays readable.
pub fn backdrop(id: &str, p: &Palette) -> Div {
    faded(img(cover(id, WIDE)).object_fit(ObjectFit::Cover), 0.0, p)
}

/// The wide sunset over the city on the welcome page, faded where the title stands.
pub fn sunset(p: &Palette) -> Div {
    if p.reduced_effects {
        return layer(0.0).bg(rgb(p.panel));
    }
    let tint = |alpha: u8| with_alpha(p.window, alpha);
    layer(0.0)
        .child(
            // This name draws the orange sun on violet.
            img(cover("vicelauncher-3.1-19", (1280, 420)))
                .object_fit(ObjectFit::Cover)
                .size_full(),
        )
        .child(layer(0.0).bg(linear_gradient(
            90.0,
            linear_color_stop(tint(0xD8), 0.1),
            linear_color_stop(tint(0x00), 0.62),
        )))
        .child(layer(0.0).bg(linear_gradient(
            180.0,
            linear_color_stop(tint(0x00), 0.45),
            linear_color_stop(tint(0xFF), 1.0),
        )))
}

/// The same for a card with round corners. A picture is only rounded at its own edge, so
/// this one is painted close to the size of the card and never cropped.
pub fn card_backdrop(id: &str, radius: f32, width: f32, height: f32, p: &Palette) -> Div {
    let size = (((width / 100.0).round() as u32).max(1) * 100, height as u32);
    faded(img(cover(id, size)).object_fit(ObjectFit::Fill), radius, p)
}

fn faded(picture: gpui::Img, radius: f32, p: &Palette) -> Div {
    let base = layer(radius).overflow_hidden();
    if p.reduced_effects {
        return base.bg(rgb(p.panel));
    }
    // Rounder than the shade over it, so no edge of the picture shows at the corners.
    let inside = if radius > 0.0 { radius + 4.0 } else { 0.0 };
    base.child(picture.size_full().rounded(px(inside)))
        .child(shade(radius, p))
}

fn layer(radius: f32) -> Div {
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .rounded(px(radius))
}

/// Darkens a picture on the left and below, where the text goes.
pub fn shade(radius: f32, p: &Palette) -> Div {
    let tint = |alpha: u8| with_alpha(p.window, alpha);
    layer(radius)
        .child(layer(radius).bg(linear_gradient(
            90.0,
            linear_color_stop(tint(0xF4), 0.18),
            linear_color_stop(tint(0x20), 0.95),
        )))
        .child(layer(radius).bg(linear_gradient(
            180.0,
            linear_color_stop(tint(0x00), 0.35),
            linear_color_stop(tint(0xF0), 1.0),
        )))
}

/// A ring that fills with the fit score.
pub fn fit_gauge(score: Option<i32>, side: f32, p: &Palette) -> Div {
    let stops = extra(p.id).progress;
    let share = score.unwrap_or(0).clamp(0, 100) as f32 / 100.0;
    let track = p.line;
    let ring = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = side * 0.095;
            let radius = side / 2.0 - width / 2.0 - 1.0;
            let at = |t: f32| {
                let angle = std::f32::consts::TAU * t - std::f32::consts::FRAC_PI_2;
                bounds.origin
                    + point(
                        px(side / 2.0 + radius * angle.cos()),
                        px(side / 2.0 + radius * angle.sin()),
                    )
            };
            let mut arc = |from: f32, to: f32, ink: u32| {
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(at(from));
                for step in 1..=8 {
                    path.line_to(at(from + (to - from) * step as f32 / 8.0));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(ink));
                }
            };
            for piece in 0..12 {
                arc(piece as f32 / 12.0, (piece as f32 + 1.02) / 12.0, track);
            }
            let pieces = (share * 60.0).ceil() as usize;
            for piece in 0..pieces {
                let from = piece as f32 / 60.0;
                let to = ((piece as f32 + 1.1) / 60.0).min(share);
                arc(from, to, stop_color(stops, from));
            }
        },
    )
    .absolute()
    .size_full();
    div()
        .relative()
        .flex_none()
        .size(px(side))
        .rounded(px(side / 2.0))
        .bg(with_alpha(p.window, 0xD8))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(ring)
        .child(
            div()
                .text_size(px(side * 0.29))
                .line_height(px(side * 0.32))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.text))
                .child(score.map_or("—".to_owned(), |score| score.to_string())),
        )
        .child(
            div()
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child("FIT"),
        )
}

fn stop_color(stops: &[(u32, f32)], t: f32) -> u32 {
    let pair = stops
        .windows(2)
        .find(|pair| t <= pair[1].1)
        .or_else(|| stops.windows(2).last());
    let Some([(from, start), (to, end)]) = pair else {
        return stops.first().map_or(0xFFFFFF, |stop| stop.0);
    };
    let mixed = mix(
        color(*from),
        color(*to),
        (t - start) / (end - start).max(0.001),
    );
    (mixed[0] as u32) << 16 | (mixed[1] as u32) << 8 | mixed[2] as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_keeps_its_picture_and_shares_it_with_no_other() {
        let first = paint("larp", 160, 48);
        assert_eq!(first.len(), 160 * 48 * 4);
        assert_eq!(first, paint(" LARP ", 160, 48));
        assert_ne!(first, paint("vodka", 160, 48));
        assert!(first.chunks(4).all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn steam_pictures_have_their_sizes_and_the_title() {
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        let art = steam_artwork("larp", "Larp & <Friends> of Vice", &renderer);
        let read = |bytes: &[u8]| image::load_from_memory(bytes).unwrap().to_rgba8();
        assert_eq!(read(&art.portrait).dimensions(), (600, 900));
        assert_eq!(read(&art.wide).dimensions(), (920, 430));
        assert_eq!(read(&art.hero).dimensions(), (1920, 620));
        let logo = read(&art.logo);
        let inked = logo.pixels().filter(|pixel| pixel[3] > 200).count();
        assert!((2_000..120_000).contains(&inked), "{inked}");
        // The letters stay clear of the edges.
        assert!(logo.enumerate_pixels().all(|(x, y, pixel)| {
            pixel[3] == 0 || ((8..792).contains(&x) && (4..296).contains(&y))
        }));
        assert_eq!(title_lines("Larp & Friends", 11), ["Larp &", "Friends"]);
    }

    #[test]
    fn every_theme_has_its_own_intel_colour_and_glow() {
        use super::super::palette_extra::THEME_EXTRAS;
        for (index, theme) in THEME_EXTRAS.iter().enumerate() {
            for other in &THEME_EXTRAS[index + 1..] {
                assert_ne!(theme.intel, other.intel, "{} and {}", theme.id, other.id);
                assert_ne!(
                    theme.play_violet.rgb, other.play_violet.rgb,
                    "{} and {}",
                    theme.id, other.id
                );
            }
        }
    }

    #[test]
    fn gauge_colours_follow_the_theme_stops() {
        let stops = [(0x000000, 0.0), (0x0000FF, 0.5), (0xFF0000, 1.0)];
        assert_eq!(stop_color(&stops, 0.0), 0x000000);
        assert_eq!(stop_color(&stops, 0.5), 0x0000FF);
        assert_eq!(stop_color(&stops, 1.0), 0xFF0000);
    }
}
