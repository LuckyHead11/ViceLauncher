//! Launch options menu: curated human-readable pickers per section, raw input, presets and a
//! hardware-aware recommended preset.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, div, px, rgb, svg};
use serde_json::Value;

use super::actions::{DialogAction, DialogState, PrimaryAction};
use super::app::LauncherApp;
use super::palette::Palette;
use super::palette_extra::extra;
use super::widgets::{self, Glow};
use vl_core::recipe::{FlagSpec, Recipe};
use vl_services::option_menu::{self, MenuChoice};

#[derive(Debug, Clone)]
pub struct OptionsView {
    pub port_id: String,
}

fn icon_tile(icon: &'static str, color: u32) -> Div {
    div()
        .flex_none()
        .size(px(32.0))
        .rounded(px(9.0))
        .bg(widgets::with_alpha(color, 0x24))
        .border_1()
        .border_color(widgets::with_alpha(color, 0x55))
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(icon).size(px(16.0)).text_color(rgb(color)))
}

fn card(p: &Palette, width: Option<f32>) -> Div {
    let mut c = widgets::panel_card(p, 14.0)
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(p.play_card));
    if let Some(width) = width {
        c = c.w(px(width)).flex_none();
    } else {
        c = c.w_full();
    }
    c
}

fn card_accent(p: &Palette) -> Div {
    div().w_full().px(px(14.0)).pt(px(2.0)).child(
        div()
            .w_full()
            .h(px(3.0))
            .rounded(px(1.5))
            .overflow_hidden()
            .child(widgets::gradient_strip_rounded(
                extra(p.id).session_accent,
                90.0,
                1.5,
                false,
                p,
            )),
    )
}

fn card_header(
    icon: &'static str,
    color: u32,
    title: String,
    subtitle: String,
    trailing: Option<AnyElement>,
    p: &Palette,
) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .px(px(18.0))
        .pt(px(16.0))
        .pb(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(11.0))
                .min_w(px(0.0))
                .child(icon_tile(icon, color))
                .child(
                    div()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(title),
                        )
                        .child(
                            div()
                                .mt(px(2.0))
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(rgb(p.muted))
                                .child(subtitle),
                        ),
                ),
        );
    if let Some(trailing) = trailing {
        row = row.child(trailing);
    }
    row
}

fn hint(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .text_size(px(11.0))
        .line_height(px(16.0))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn summary_cell(value: String, label: &'static str, color: u32, p: &Palette) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .font_family(super::fonts::mono())
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .truncate()
                .child(value),
        )
        .child(
            div()
                .mt(px(3.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.muted))
                .child(label),
        )
}

fn small_icon_button(
    id: SharedString,
    icon: &'static str,
    label: &'static str,
    danger: bool,
    p: &Palette,
) -> gpui::Stateful<Div> {
    let color = if danger { p.danger } else { p.muted };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(28.0))
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(gpui::rgba(0x00000000))
        .hover(move |style| {
            style
                .border_color(rgb(if danger { p.danger } else { p.accent }))
                .opacity(0.88)
        })
        .active(|style| style.opacity(0.7))
        .child(svg().path(icon).size(px(12.5)).text_color(rgb(color)))
}

fn action_button(
    id: &'static str,
    icon: &'static str,
    label: impl Into<SharedString>,
    secondary: bool,
    p: &Palette,
) -> gpui::Stateful<Div> {
    let label: SharedString = label.into();
    let button = if secondary {
        widgets::secondary_icon_button_sized(id, icon, label, p, 12.0, 11.0, 7.0)
    } else {
        widgets::ghost_icon_button_sized(id, icon, label, p, 12.0, 10.0, 6.0)
    };
    button.min_h(px(32.0))
}

fn choice_chip(
    id: SharedString,
    label: impl Into<SharedString>,
    selected: bool,
    p: &Palette,
) -> gpui::Stateful<Div> {
    let label: SharedString = label.into();
    let make = |hover: Option<SharedString>, fill: bool| -> Div {
        let mut chip = div()
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(27.0))
            .px(px(9.0))
            .py(px(3.0))
            .rounded(px(99.0))
            .bg(if selected {
                widgets::with_alpha(p.accent, 0x2E)
            } else {
                rgb(p.panel)
            })
            .border_1()
            .border_color(rgb(if selected { p.accent } else { p.line }))
            .text_size(px(11.5))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(rgb(if selected { p.text } else { p.muted }));
        if fill {
            chip = chip.size_full();
        }
        if let Some(group) = hover {
            let label_group = group.clone();
            chip.group_hover(group, move |style| {
                style.border_color(rgb(p.accent)).text_color(rgb(p.text))
            })
            .child(
                div()
                    .group_hover(label_group, move |style| style.text_size(px(12.5)))
                    .text_size(px(11.5))
                    .child(label.clone()),
            )
        } else {
            chip.child(label.clone())
        }
    };
    let group = id;
    let sizer = make(None, false);
    let visual = make(Some(group.clone()), true);
    widgets::hover_scale_shell(group, 3.0, 1.5, sizer, visual)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .active(|style| style.opacity(0.75))
}

fn section_style(section: &str, p: &Palette) -> (&'static str, u32) {
    let lower = section.to_lowercase();
    let ex = extra(p.id);
    if lower.contains("profile") || lower.contains("console") {
        ("icons/ports.svg", p.accent)
    } else if lower.contains("frame generation")
        || lower.contains("upscal")
        || lower.contains("shader")
    {
        ("icons/play.svg", ex.chart3)
    } else if lower.contains("picture") || lower.contains("display") || lower.contains("graphics") {
        ("icons/monitor.svg", ex.chart2)
    } else if lower.contains("performance") || lower.contains("before") {
        ("icons/refresh.svg", ex.chart1)
    } else if lower.contains("memory") {
        ("icons/package.svg", ex.chart4)
    } else if lower.contains("input") || lower.contains("controls") || lower.contains("files") {
        ("icons/monitor.svg", p.warn)
    } else if lower.contains("mod") {
        ("icons/mods.svg", ex.chart2)
    } else if lower.contains("runtime") {
        ("icons/package.svg", p.accent)
    } else if lower.contains("diagnostic") || lower.contains("fix") || lower.contains("fixes") {
        ("icons/alert.svg", p.warn)
    } else {
        ("icons/wrench.svg", p.accent)
    }
}

fn title_case(raw: &str) -> String {
    let mut chars = raw.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Options".to_owned(),
    }
}

fn fmt_flag_value(flag: &FlagSpec, value: Option<&str>) -> String {
    if let Some(value) = value
        && !value.trim().is_empty()
    {
        return value.trim().to_owned();
    }
    match &flag.value {
        Value::String(s) if !s.trim().is_empty() => s.trim().to_owned(),
        Value::Bool(b) => if *b { "1" } else { "0" }.to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

struct PresetRow {
    name: String,
    detail: String,
    is_user: bool,
}

pub fn render(app: &mut LauncherApp, p: &Palette, cx: &mut Context<LauncherApp>) -> AnyElement {
    let Some(view) = app.options_view.clone() else {
        return div().into_any_element();
    };
    let port_id = view.port_id.clone();
    let root = app.snapshot.local_root.clone();
    let settings = app.snapshot.settings.clone();
    let rig = app.ports.rig.clone();
    let catalog = app.snapshot.catalog.clone();
    let port_name = app
        .ports
        .find(&port_id)
        .map(|row| row.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| port_id.clone());
    let recipe: Option<Recipe> = vl_services::store::recipe_for_id(&catalog, &port_id);
    let prefs = vl_services::store::load_prefs(&root, &settings, &port_id);
    let options = vl_services::store::load_options(&root, &settings, &port_id);

    let Some(recipe) = recipe else {
        let header = div()
            .flex()
            .flex_col()
            .px(px(28.0))
            .pt(px(20.0))
            .pb(px(14.0))
            .child(widgets::eyebrow("LAUNCH OPTIONS", p))
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(28.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(port_name),
            );
        let done = div()
            .flex()
            .items_center()
            .justify_end()
            .px(px(28.0))
            .py(px(10.0))
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .child(app.primary_button_ext(
                "options-done",
                "Done",
                Some("icons/check.svg"),
                p,
                13.0,
                20.0,
                7.0,
                Some(108.0),
                PrimaryAction::CloseOptions,
                cx,
            ));
        return div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(p.window))
            .child(widgets::glow(p, Glow::SessionsViolet))
            .child(widgets::glow(p, Glow::SessionsPink))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(div().flex_1().flex().items_center().justify_center().child(
                        widgets::empty_state(
                            "icons/wrench.svg",
                            "No launch options for this port",
                            "This port has no install recipe or documented flags in this build.",
                            p,
                        ),
                    ))
                    .child(done),
            )
            .into_any_element();
    };

    let recommendation = option_menu::recommended_for(&recipe, &rig);
    let flags = &recipe.flags;
    let modified_count = flags
        .iter()
        .filter(|flag| {
            let key = flag.key.trim();
            options.keys().any(|name| {
                name.eq_ignore_ascii_case(key) || name.eq_ignore_ascii_case(&format!("{key}:value"))
            })
        })
        .count();
    let recommended_active = !recommendation.options.is_empty()
        && prefs.active_preset.trim().is_empty()
        && recommendation.options.iter().all(|(key, value)| {
            options
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .and_then(|(_, stored)| match stored {
                    Value::String(text) => Some(text.as_str()),
                    Value::Bool(b) => Some(if *b { "1" } else { "0" }),
                    _ => None,
                })
                == Some(value.as_str())
        });

    // ---- header ----
    let header = div()
        .flex()
        .items_end()
        .justify_between()
        .gap(px(16.0))
        .px(px(28.0))
        .pt(px(20.0))
        .pb(px(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            svg()
                                .path("icons/wrench.svg")
                                .size(px(13.0))
                                .text_color(rgb(p.accent)),
                        )
                        .child(widgets::eyebrow("LAUNCH OPTIONS", p)),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(28.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .truncate()
                        .child(port_name.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.5))
                        .text_color(rgb(p.muted))
                        .child(
                            "Pick options in plain language. Every setting also takes a raw value.",
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .when(!prefs.active_preset.trim().is_empty(), |this| {
                    this.child(widgets::status_chip(
                        format!("Preset · {}", prefs.active_preset.trim()),
                        widgets::Tone::Info,
                        p,
                    ))
                })
                .child(widgets::status_chip(
                    if modified_count == 0 {
                        "Recipe defaults".to_owned()
                    } else {
                        format!("{modified_count} changed")
                    },
                    if modified_count == 0 {
                        widgets::Tone::Neutral
                    } else {
                        widgets::Tone::Warning
                    },
                    p,
                ))
                .when(recommended_active, |this| {
                    this.child(widgets::status_chip(
                        "Recommended tuned",
                        widgets::Tone::Success,
                        p,
                    ))
                }),
        );

    // ---- summary strip ----
    let gpu_text = if rig.gpu_name.trim().is_empty() {
        "Not detected".to_owned()
    } else {
        rig.gpu_name.clone()
    };
    let strip_inner = div()
        .relative()
        .w_full()
        .rounded(px(13.0))
        .bg(rgb(p.panel))
        .py(px(12.0))
        .pr(px(16.0))
        .flex()
        .items_center()
        .child(summary_cell(gpu_text, "GRAPHICS CARD", p.text, p))
        .child(summary_cell(
            if rig.vram_gb > 0 {
                format!("{} GB", rig.vram_gb)
            } else {
                "—".to_owned()
            },
            "VRAM",
            p.accent,
            p,
        ))
        .child(summary_cell(
            if rig.ram_gb > 0 {
                format!("{} GB", rig.ram_gb)
            } else {
                "—".to_owned()
            },
            "SYSTEM RAM",
            p.text,
            p,
        ))
        .child(summary_cell(
            if prefs.active_preset.trim().is_empty() {
                "None".to_owned()
            } else {
                prefs.active_preset.trim().to_owned()
            },
            "ACTIVE PRESET",
            p.accent,
            p,
        ))
        .child(summary_cell(
            format!("{modified_count} / {}", flags.len()),
            "CHANGED",
            if modified_count == 0 { p.muted } else { p.warn },
            p,
        ));
    let strip = widgets::gradient_frame(extra(p.id).session_accent, 14.0, 1.0, p)
        .w_full()
        .child(strip_inner);

    // ---- recommended card ----
    let mut rec_content = div().flex().flex_col().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.0))
                    .child(icon_tile("icons/star.svg", p.warn))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child("Recommended for your PC"),
                            )
                            .child(
                                div()
                                    .mt(px(1.0))
                                    .text_size(px(10.5))
                                    .text_color(rgb(p.muted))
                                    .child(
                                        if rig.gpu_name.trim().is_empty()
                                            || rig.gpu_name.eq_ignore_ascii_case("Unknown GPU")
                                        {
                                            "Automatic picks".to_owned()
                                        } else {
                                            format!(
                                                "{} · {} GB VRAM · {} GB RAM",
                                                rig.gpu_name.trim(),
                                                rig.vram_gb,
                                                rig.ram_gb
                                            )
                                        },
                                    ),
                            ),
                    ),
            )
            .when(recommended_active, |this| {
                this.child(widgets::status_chip("Active", widgets::Tone::Success, p))
            }),
    );
    if recommendation.summary.is_empty() {
        rec_content = rec_content.child(
            div()
                .mt(px(10.0))
                .child(hint(
                    "This port has no curated hardware tuning yet. Pick options below or save your own preset.",
                    p,
                )),
        );
    } else {
        let mut list = div().mt(px(12.0)).flex().flex_col().gap(px(5.0));
        for (label, value) in recommendation.summary.iter().take(7) {
            list = list.child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(88.0))
                            .flex_none()
                            .text_size(px(10.5))
                            .text_color(rgb(p.muted))
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(value.clone()),
                    ),
            );
        }
        rec_content = rec_content.child(list);
    }
    rec_content = rec_content.child(
        div().mt(px(12.0)).flex().items_center().gap(px(6.0)).child(
            action_button(
                "opt-apply-recommended",
                "icons/star.svg",
                if recommended_active {
                    "Apply again"
                } else {
                    "Use recommended"
                },
                true,
                p,
            )
            .on_click(cx.listener({
                let port_id = port_id.clone();
                move |this, _, _, cx| {
                    this.apply_recommended_options(&port_id, cx);
                }
            })),
        ),
    );
    let rec_card = if recommended_active {
        widgets::gradient_frame(extra(p.id).outline, 14.0, 1.0, p)
            .w_full()
            .child(
                div()
                    .relative()
                    .w_full()
                    .rounded(px(13.0))
                    .bg(rgb(p.panel))
                    .p(px(16.0))
                    .child(rec_content),
            )
    } else {
        card(p, Some(278.0)).p(px(16.0)).child(rec_content)
    };

    // ---- presets card ----
    let mut preset_rows: Vec<PresetRow> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();
    for preset in &prefs.presets {
        let name = preset
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Preset")
            .trim()
            .to_owned();
        if name.is_empty()
            || seen_names
                .iter()
                .any(|known| known.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        seen_names.push(name.clone());
        let options_count = preset
            .get("options")
            .and_then(Value::as_object)
            .map(|map| map.len())
            .unwrap_or(0);
        let args = preset.get("args").and_then(Value::as_str).unwrap_or("");
        let env_count = preset
            .get("env")
            .and_then(Value::as_object)
            .map(|map| map.len())
            .unwrap_or(0);
        let mut bits = Vec::new();
        if options_count > 0 {
            bits.push(format!(
                "{options_count} option{}",
                if options_count == 1 { "" } else { "s" }
            ));
        }
        if !args.trim().is_empty() {
            bits.push("arguments".to_owned());
        }
        if env_count > 0 {
            bits.push(format!("{env_count} env"));
        }
        if bits.is_empty() {
            bits.push("no extra settings".to_owned());
        }
        preset_rows.push(PresetRow {
            name,
            detail: format!("Your preset · {}", bits.join(" · ")),
            is_user: true,
        });
    }
    if let Some(recipe_presets) = recipe.extra.get("presets").and_then(Value::as_array) {
        for preset in recipe_presets {
            let name = preset
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Preset")
                .trim()
                .to_owned();
            if name.is_empty()
                || seen_names
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            seen_names.push(name.clone());
            let args = preset.get("args").and_then(Value::as_str).unwrap_or("");
            let env_count = preset
                .get("env")
                .and_then(Value::as_object)
                .map(|map| map.len())
                .unwrap_or(0);
            let detail = if !args.trim().is_empty() {
                format!("Shipped preset · {}", args.trim())
            } else if env_count > 0 {
                format!("Shipped preset · {env_count} env")
            } else {
                "Shipped preset".to_owned()
            };
            preset_rows.push(PresetRow {
                name,
                detail,
                is_user: false,
            });
        }
    }

    let mut presets_body = div()
        .px(px(16.0))
        .pb(px(16.0))
        .flex()
        .flex_col()
        .gap(px(8.0));
    presets_body = presets_body.child(div().w_full().h(px(1.0)).bg(rgb(p.line)).opacity(0.55));
    // Built-in Default profile: clears every option back to the recipe defaults.
    {
        let default_active = options.is_empty() && prefs.active_preset.trim().is_empty();
        let port_reset = port_id.clone();
        let mut row = div()
            .relative()
            .w_full()
            .rounded(px(10.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(if default_active {
                widgets::with_alpha(p.accent, 0x88)
            } else {
                rgb(p.line)
            })
            .px(px(11.0))
            .py(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0));
        if default_active {
            row = row.child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(7.0))
                    .bottom(px(7.0))
                    .w(px(3.0))
                    .rounded(px(1.5))
                    .overflow_hidden()
                    .child(widgets::gradient_strip_rounded(
                        extra(p.id).rail,
                        180.0,
                        1.5,
                        true,
                        p,
                    )),
            );
        }
        row = row
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("Default"),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .truncate()
                            .text_size(px(10.5))
                            .text_color(rgb(p.muted))
                            .child("Every setting at the recipe defaults"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .when(default_active, |this| {
                        this.child(widgets::status_chip("Active", widgets::Tone::Success, p))
                    })
                    .child(
                        div()
                            .id("opt-preset-default")
                            .role(Role::Button)
                            .aria_label("Use the default profile")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_h(px(28.0))
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(8.0))
                            .bg(rgb(p.panel2))
                            .border_1()
                            .border_color(rgb(p.line))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .hover(|style| style.border_color(rgb(p.accent)).opacity(0.86))
                            .child("Reset")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.reset_launch_options(&port_reset, cx);
                            })),
                    ),
            );
        presets_body = presets_body.child(row);
    }
    if preset_rows.is_empty() {
        presets_body = presets_body.child(widgets::empty_note(
            "icons/save.svg",
            "No saved presets yet. Tune the options and save them for one-click reuse.",
            p,
        ));
    } else {
        for (index, preset) in preset_rows.iter().enumerate() {
            let active = prefs
                .active_preset
                .trim()
                .eq_ignore_ascii_case(&preset.name);
            let mut row = div()
                .relative()
                .w_full()
                .rounded(px(10.0))
                .bg(rgb(p.panel))
                .border_1()
                .border_color(if active {
                    widgets::with_alpha(p.accent, 0x88)
                } else {
                    rgb(p.line)
                })
                .px(px(11.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0));
            if active {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(7.0))
                        .bottom(px(7.0))
                        .w(px(3.0))
                        .rounded(px(1.5))
                        .overflow_hidden()
                        .child(widgets::gradient_strip_rounded(
                            extra(p.id).rail,
                            180.0,
                            1.5,
                            true,
                            p,
                        )),
                );
            }
            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .child(preset.name.clone()),
                        )
                        .child(
                            div()
                                .mt(px(2.0))
                                .truncate()
                                .text_size(px(10.5))
                                .text_color(rgb(p.muted))
                                .child(preset.detail.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .when(active, |this| {
                            this.child(widgets::status_chip("Active", widgets::Tone::Success, p))
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("opt-preset-use-{index}")))
                                .role(Role::Button)
                                .aria_label(if active {
                                    "Deactivate preset"
                                } else {
                                    "Use preset"
                                })
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .min_h(px(28.0))
                                .px(px(9.0))
                                .py(px(3.0))
                                .rounded(px(8.0))
                                .bg(rgb(p.panel2))
                                .border_1()
                                .border_color(rgb(p.line))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .hover(|style| style.border_color(rgb(p.accent)).opacity(0.86))
                                .child(if active { "Clear" } else { "Use" })
                                .on_click(cx.listener({
                                    let name = preset.name.clone();
                                    let port_id = port_id.clone();
                                    move |this, _, _, cx| {
                                        this.activate_launch_preset(&port_id, &name, cx);
                                    }
                                })),
                        )
                        .when(preset.is_user, |this| {
                            this.child(
                                small_icon_button(
                                    SharedString::from(format!("opt-preset-delete-{index}")),
                                    "icons/trash.svg",
                                    "Delete preset",
                                    true,
                                    p,
                                )
                                .on_click(cx.listener({
                                    let name = preset.name.clone();
                                    let port_id = port_id.clone();
                                    let root = root.clone();
                                    let settings = settings.clone();
                                    move |this, _, _, cx| {
                                        let mut prefs = vl_services::store::load_prefs(
                                            &root, &settings, &port_id,
                                        );
                                        prefs.presets.retain(|preset| {
                                            preset
                                                .get("name")
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_lowercase()
                                                != name.to_lowercase()
                                        });
                                        if prefs.active_preset.eq_ignore_ascii_case(&name) {
                                            prefs.active_preset.clear();
                                        }
                                        let _ = vl_services::store::save_prefs(
                                            &root, &settings, &port_id, &prefs,
                                        );
                                        this.set_status("Preset deleted.", true, cx);
                                        cx.notify();
                                    }
                                })),
                            )
                        }),
                );
            presets_body = presets_body.child(row);
        }
    }
    let presets_actions = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            action_button(
                "opt-save-preset",
                "icons/plus.svg",
                "Save current as preset…",
                true,
                p,
            )
            .on_click(cx.listener({
                let port_id = port_id.clone();
                move |this, _, window, cx| {
                    this.open_dialog(
                        DialogState::prompt(
                            "Save options preset",
                            "Stores the current option picks under a name you can reapply in one click.",
                            &["Preset name"],
                            &[""],
                            "Save preset",
                            DialogAction::SaveOptionPreset {
                                port_id: port_id.clone(),
                            },
                        ),
                        window,
                        cx,
                    );
                }
            })),
        )
        .child(
            action_button("opt-reset", "icons/trash.svg", "Reset all to defaults", false, p)
                .on_click(cx.listener({
                    let port_id = port_id.clone();
                    move |this, _, _, cx| {
                        this.reset_launch_options(&port_id, cx);
                    }
                })),
        );
    let presets_card = card(p, Some(278.0))
        .child(card_accent(p))
        .child(card_header(
            "icons/save.svg",
            extra(p.id).chart2,
            "Presets".to_owned(),
            "One-click option sets for this port.".to_owned(),
            None,
            p,
        ))
        .child(
            presets_body.child(
                div()
                    .px(px(16.0))
                    .pb(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(presets_actions),
            ),
        );

    let tips_card = card(p, Some(278.0)).px(px(16.0)).py(px(14.0)).flex().flex_col().gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon_tile("icons/lightbulb.svg", p.warn))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child("Good to know"),
                ),
        )
        .child(hint(
            "★ marks the pick Recommended would choose on this PC. Use Raw… on any setting to type an exact value. Changed options apply at the next launch; presets only store options, while launch arguments and environment stay in Tools.",
            p,
        ));

    let sidebar = div()
        .flex_none()
        .w(px(278.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(rec_card)
        .child(presets_card)
        .child(tips_card);

    // ---- sections ----
    let mut sections: Vec<(String, Vec<(usize, &FlagSpec)>)> = Vec::new();
    for (index, flag) in flags.iter().enumerate() {
        let section = if flag.section.trim().is_empty() {
            "Options".to_owned()
        } else {
            title_case(&flag.section)
        };
        if let Some(existing) = sections.iter_mut().find(|(name, _)| name == &section) {
            existing.1.push((index, flag));
        } else {
            sections.push((section, vec![(index, flag)]));
        }
    }

    let mut main_col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(16.0));
    if flags.is_empty() {
        main_col = main_col.child(card(p, None).p(px(20.0)).child(widgets::empty_note(
            "icons/wrench.svg",
            "This port has no documented launch flags. You can still use launch arguments and environment variables in Tools.",
            p,
        )));
    }

    for (section_name, section_flags) in &sections {
        let (icon, color) = section_style(section_name, p);
        let section_modified = section_flags
            .iter()
            .filter(|(_, flag)| {
                let key = flag.key.trim();
                options.keys().any(|name| {
                    name.eq_ignore_ascii_case(key)
                        || name.eq_ignore_ascii_case(&format!("{key}:value"))
                })
            })
            .count();
        let mut body = div().px(px(18.0)).pb(px(16.0)).flex().flex_col();
        for (row_index, (flag_index, flag)) in section_flags.iter().enumerate() {
            let key = flag.key.trim().to_owned();
            let (checked, current_value) = option_menu::resolve_state(flag, &options);
            let toggle = option_menu::is_toggle(flag);
            let choices = option_menu::choices_for(flag);
            let rec_key_value = recommendation.options.get(&format!("{key}:value")).cloned();
            let rec_toggle = recommendation.options.get(&key).cloned();
            let is_modified = options.keys().any(|name| {
                name.eq_ignore_ascii_case(&key)
                    || name.eq_ignore_ascii_case(&format!("{key}:value"))
            });
            let display_label = if flag.label.trim().is_empty() {
                key.clone()
            } else {
                flag.label.trim().to_owned()
            };
            let mut description = flag.desc.trim().to_owned();
            if description.is_empty() {
                description = "Documented launch option for this build.".to_owned();
            }

            let mut status_line: String;
            let control: AnyElement;
            if toggle {
                let next_on = !checked;
                let rec_text = match rec_toggle.as_deref() {
                    Some("1") => Some(true),
                    Some("0") => Some(false),
                    _ => None,
                };
                let star = rec_text == Some(checked);
                control = div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if checked { p.success } else { p.muted }))
                            .when(star, |this| {
                                this.child(
                                    svg()
                                        .path("icons/star.svg")
                                        .size(px(11.0))
                                        .text_color(rgb(p.warn)),
                                )
                            })
                            .child(if checked { "On" } else { "Off" }),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("opt-toggle-{flag_index}")))
                            .role(Role::Button)
                            .aria_label(display_label.clone())
                            .cursor_pointer()
                            .child(widgets::switch(checked, p))
                            .on_click(cx.listener({
                                let port_id = port_id.clone();
                                let key = key.clone();
                                move |this, _, _, cx| {
                                    this.set_launch_option_enabled(&port_id, &key, next_on, cx);
                                }
                            })),
                    )
                    .into_any_element();
                status_line = if checked {
                    "Enabled for this launch".to_owned()
                } else {
                    "Recipe default (off)".to_owned()
                };
                if let (Some(rec), Some(model)) = (rec_text, toggle_value(flag))
                    && rec != checked
                    && !model.is_empty()
                {
                    status_line = format!(
                        "{status_line} · ★ recommended {}",
                        if rec { "on" } else { "off" }
                    );
                }
            } else if let Some(choices) = choices {
                let mut row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(5.0))
                    .max_w(px(440.0));
                let default_selected = !checked;
                row = row.child(
                    choice_chip(
                        SharedString::from(format!("opt-default-{flag_index}")),
                        "Default",
                        default_selected,
                        p,
                    )
                    .on_click(cx.listener({
                        let port_id = port_id.clone();
                        let key = key.clone();
                        move |this, _, _, cx| {
                            this.clear_launch_option(&port_id, &key, cx);
                        }
                    })),
                );
                for (choice_index, choice) in choices.iter().enumerate() {
                    let selected = checked && current_value.as_deref() == Some(choice.value);
                    let recommended = rec_key_value.as_deref() == Some(choice.value);
                    let label = if recommended {
                        format!("★ {}", choice.label)
                    } else {
                        choice.label.to_owned()
                    };
                    let key_click = key.clone();
                    let port_click = port_id.clone();
                    let value_click = choice.value.to_owned();
                    row = row.child(
                        choice_chip(
                            SharedString::from(format!("opt-{flag_index}-choice-{choice_index}")),
                            label,
                            selected,
                            p,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_launch_option_value(&port_click, &key_click, &value_click, cx);
                        })),
                    );
                }
                if let Some(choice) = choices
                    .iter()
                    .find(|choice| checked && current_value.as_deref() == Some(choice.value))
                {
                    status_line = if choice.hint.is_empty() {
                        format!("Using {}", choice.label)
                    } else {
                        format!("Using {} — {}", choice.label, choice.hint)
                    };
                } else if checked {
                    let raw = current_value.clone().unwrap_or_default();
                    status_line = format!("Using raw value {raw}");
                } else {
                    status_line = "Using recipe default".to_owned();
                }
                let raw_current = fmt_flag_value(flag, current_value.as_deref());
                let key_click = key.clone();
                let port_click = port_id.clone();
                let label_for_dialog = display_label.clone();
                let desc_for_dialog = description.clone();
                row = row.child(
                    choice_chip(
                        SharedString::from(format!("opt-raw-{flag_index}")),
                        "Raw…",
                        checked
                            && !choices
                                .iter()
                                .any(|choice| Some(choice.value) == current_value.as_deref()),
                        p,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_dialog(
                            DialogState::prompt(
                                format!("Raw value — {label_for_dialog}"),
                                format!(
                                    "{desc_for_dialog}\n\nLeave empty to use the recipe default."
                                ),
                                &["Value"],
                                &[&raw_current],
                                "Save",
                                DialogAction::SetOptionRaw {
                                    port_id: port_click.clone(),
                                    key: key_click.clone(),
                                },
                            ),
                            window,
                            cx,
                        );
                    })),
                );
                control = row.into_any_element();
            } else {
                let raw_current = fmt_flag_value(flag, current_value.as_deref());
                let value_text = if checked {
                    if raw_current.trim().is_empty() {
                        "(empty)".to_owned()
                    } else {
                        raw_current.clone()
                    }
                } else {
                    "Default".to_owned()
                };
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .max_w(px(440.0))
                    .child(
                        div()
                            .max_w(px(190.0))
                            .truncate()
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .bg(rgb(p.panel))
                            .border_1()
                            .border_color(rgb(p.line))
                            .font_family(super::fonts::mono())
                            .text_size(px(11.0))
                            .text_color(rgb(if checked { p.text } else { p.muted }))
                            .child(value_text.clone()),
                    );
                let key_click = key.clone();
                let port_click = port_id.clone();
                let label_for_dialog = display_label.clone();
                let desc_for_dialog = description.clone();
                let raw_for_dialog = raw_current.clone();
                row = row.child(
                    choice_chip(
                        SharedString::from(format!("opt-raw-{flag_index}")),
                        "Raw…",
                        checked,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_dialog(
                            DialogState::prompt(
                                format!("Raw value — {label_for_dialog}"),
                                format!(
                                    "{desc_for_dialog}\n\nLeave empty to use the recipe default."
                                ),
                                &["Value"],
                                &[&raw_for_dialog],
                                "Save",
                                DialogAction::SetOptionRaw {
                                    port_id: port_click.clone(),
                                    key: key_click.clone(),
                                },
                            ),
                            window,
                            cx,
                        );
                    })),
                );
                if checked {
                    let key_click = key.clone();
                    let port_click = port_id.clone();
                    row = row.child(
                        choice_chip(
                            SharedString::from(format!("opt-clear-{flag_index}")),
                            "Default",
                            false,
                            p,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.clear_launch_option(&port_click, &key_click, cx);
                        })),
                    );
                }
                control = row.into_any_element();
                status_line = if checked {
                    format!(
                        "Using raw value {}",
                        if raw_current.is_empty() {
                            "(empty)"
                        } else {
                            &raw_current
                        }
                    )
                } else {
                    "Using recipe default".to_owned()
                };
            }

            let row = div()
                .py(px(12.0))
                .flex()
                .items_start()
                .justify_between()
                .gap(px(18.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.text))
                                        .child(display_label),
                                )
                                .when(is_modified, |this| {
                                    this.child(widgets::status_chip(
                                        "Changed",
                                        widgets::Tone::Warning,
                                        p,
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .mt(px(3.0))
                                .max_w(px(600.0))
                                .child(hint(description, p)),
                        )
                        .child(
                            div()
                                .mt(px(5.0))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(7.0))
                                .child(
                                    div()
                                        .font_family(super::fonts::mono())
                                        .text_size(px(10.5))
                                        .text_color(rgb(p.muted))
                                        .opacity(0.85)
                                        .child(key.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(rgb(if is_modified {
                                            p.accent
                                        } else {
                                            p.muted
                                        }))
                                        .child(format!("· {status_line}")),
                                ),
                        ),
                )
                .child(div().flex_none().flex().justify_end().child(control));
            if row_index > 0 {
                body = body.child(div().w_full().h(px(1.0)).bg(rgb(p.line)).opacity(0.45));
            }
            body = body.child(row);
        }
        let trailing = if section_modified > 0 {
            Some(
                widgets::status_chip(
                    format!("{section_modified} changed"),
                    widgets::Tone::Warning,
                    p,
                )
                .into_any_element(),
            )
        } else {
            None
        };
        let subtitle = format!(
            "{} setting{} · {}",
            section_flags.len(),
            if section_flags.len() == 1 { "" } else { "s" },
            if section_modified == 0 {
                "recipe defaults".to_owned()
            } else {
                format!("{section_modified} changed")
            }
        );
        main_col = main_col.child(
            card(p, None)
                .child(card_accent(p))
                .child(card_header(
                    icon,
                    color,
                    section_name.clone(),
                    subtitle,
                    trailing,
                    p,
                ))
                .child(body),
        );
    }

    let scroll_content = div()
        .w_full()
        .flex()
        .justify_center()
        .px(px(28.0))
        .pt(px(16.0))
        .pb(px(24.0))
        .child(
            div()
                .w_full()
                .max_w(px(1180.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(strip)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(16.0))
                        .child(sidebar)
                        .child(main_col),
                ),
        );
    let body = div()
        .id("options-scroll")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .child(scroll_content);

    let status_text = app
        .status_message
        .as_ref()
        .map(|message| message.text.clone())
        .unwrap_or_else(|| "Options apply the next time this port launches.".to_owned());
    let status_color = app
        .status_message
        .as_ref()
        .map(|message| if message.ok { p.muted } else { p.danger })
        .unwrap_or(p.muted);
    let footer = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .px(px(28.0))
        .py(px(10.0))
        .border_t_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(11.5))
                .text_color(rgb(status_color))
                .child(status_text),
        )
        .child(app.primary_button_ext(
            "options-done",
            "Done",
            Some("icons/check.svg"),
            p,
            13.0,
            20.0,
            7.0,
            Some(108.0),
            PrimaryAction::CloseOptions,
            cx,
        ));

    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.window))
        .child(widgets::glow(p, Glow::SessionsViolet))
        .child(widgets::glow(p, Glow::SessionsPink))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .child(header)
                .child(body)
                .child(footer),
        )
        .into_any_element()
}

fn toggle_value(flag: &FlagSpec) -> Option<String> {
    match &flag.value {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[allow(dead_code)]
fn _choices_len(choices: &[MenuChoice]) -> usize {
    choices.len()
}
