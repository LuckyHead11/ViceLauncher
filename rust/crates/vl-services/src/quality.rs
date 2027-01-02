//! The five picture presets of every port, from the most frames to the best picture. A preset
//! sets the picture options the port really has and leaves all others alone.

use crate::option_menu::{self, Recommendation};
use crate::score::Rig;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use vl_core::recipe::FlagSpec;

pub const LEVELS: [&str; 5] = ["Ultra FPS", "FPS", "Balanced", "Quality", "Ultra Quality"];
/// Which preset was picked, kept beside the options. No flag starts with an `@`.
const LEVEL_KEY: &str = "@quality";
/// Forks name the same options after themselves.
const FAMILIES: [&str; 12] = [
    "LARP_", "CLANCY_", "VICTORY_", "DARNER_", "JAXE_", "GIMZZY_", "LEONIDA_", "VESPER_",
    "MINIXS_", "AMER_", "COROQ_", "SUSPECT_",
];

/// What a preset does with one option.
enum Set {
    To(&'static str),
    On,
    /// Not passed to the port, which then uses its own.
    Leave,
}
use Set::{Leave, On, To};

fn switch(on: bool) -> Set {
    if on { On } else { Leave }
}

struct Card {
    vram: i32,
    /// DLSS runs on it.
    rtx: bool,
    vendor: &'static str,
    /// It can draw frames in between.
    frames: bool,
}

/// Picture presets for CNF 2.0's settings.ini options (recipe flags of kind `Ini`).
fn cnf_rule(key: &str, level: usize, card: &Card) -> Option<Set> {
    let small = card.vram <= 8;
    let big = card.vram >= 16;
    let generate = level <= 2 && card.frames;
    let mode = [
        "performance",
        "performance",
        "balanced",
        "quality",
        "quality",
    ][level];
    let size = match level {
        0 | 1 => "1920x1080",
        2 if small => "1920x1080",
        4 if big => "3840x2160",
        _ => "2560x1440",
    };
    let quality = ["low", "low", "medium", "high", "ultra"][level];
    Some(match key {
        "resolution" => To(size),
        "upscaler" => To(if card.vendor == "NVIDIA" && card.rtx {
            "dlss"
        } else {
            "fsr"
        }),
        "upscaler_quality" => To(mode),
        "frame_generation" => To(if generate { "2x" } else { "off" }),
        "frame_generator" if generate => To(if card.vendor == "NVIDIA" && card.rtx {
            "dlss"
        } else {
            "fsr"
        }),
        "frame_generator" => Leave,
        "frame_rate_cap" => To(if level == 0 { "120" } else { "60" }),
        "reflex" if card.vendor == "NVIDIA" => To(if level <= 2 { "boost" } else { "on" }),
        "dlss_ray_reconstruction" => To(
            if level >= 3 && card.vendor == "NVIDIA" && card.rtx && big {
                "on"
            } else {
                "off"
            },
        ),
        "dlss_ray_reconstruction_model" => Leave,
        "full_resolution_reflections" => To(if level == 4 { "on" } else { "off" }),
        "rough_reflection_highlights"
        | "ray_traced_reflection_shadows"
        | "distant_tree_reflections"
        | "heat_haze"
        | "mirage" => To(if level >= 2 { "on" } else { "off" }),
        "bounced_light_detail"
        | "volumetrics_raymarch_quality"
        | "volumetrics_lighting_quality"
        | "mirror_quality"
        | "tree_quality"
        | "texture_streaming_quality"
        | "deepsurface_quality"
        | "water_simulation_quality"
        | "water_surface_wave_sim_quality"
        | "shadow_soft_shadows"
        | "shadow_alpha_shadow_quality"
        | "bvh_quality" => To(quality),
        "directional_shadow_quality" => To(["low", "low", "medium", "high", "ultra"][level]),
        "global_illumination_quality" => To(["low", "low", "medium", "high", "ultra"][level]),
        "local_shadow_quality" => To(match level {
            0 | 1 => "low",
            2 | 3 => "high",
            _ => "ultra",
        }),
        "ambient_lighting_quality" => To(match level {
            0 | 1 => "low",
            2 => "medium",
            _ => "ultra",
        }),
        "particle_lighting_quality" | "hair_quality" | "hair_simulation_quality" => {
            To(if level <= 2 { "low" } else { "high" })
        }
        "imposter_quality" => To(match level {
            0..=2 => "medium",
            3 => "high",
            _ => "ultra",
        }),
        "terrain_quality" => To(match level {
            0 | 1 => "low",
            2 => "medium",
            _ => "high",
        }),
        "decal_quality" => To(match level {
            0 | 1 => "low",
            2 | 3 => "high",
            _ => "ultra",
        }),
        "rt_directional_shadows"
        | "rt_dynamic_shadows"
        | "rt_local_shadows"
        | "rt_lod_light_shadows" => To(if level >= 2 { "on" } else { "off" }),
        "shadow_alpha_tinted_shadows" | "shadow_particle_shadows" => {
            To(if level >= 2 { "on" } else { "off" })
        }
        "shadow_grass_shadows" => To(if level >= 2 { "medium" } else { "low" }),
        "anisotropic_filtering" => {
            if level >= 3 {
                To("16")
            } else if level == 2 {
                To("8")
            } else {
                Leave
            }
        }
        "tex_lod_scale_global" => To(if level <= 1 && small { "0.5" } else { "1" }),
        "coarse_fog" => To(if level <= 1 { "on" } else { "off" }),
        _ => return None,
    })
}

/// What `level` (0 to 4) does with this option; `None` when it is not about the picture.
fn rule(flags: &[FlagSpec], flag: &FlagSpec, level: usize, card: &Card) -> Option<Set> {
    let key = flag.key.trim();
    if flag.kind.trim().eq_ignore_ascii_case("Ini") {
        return cnf_rule(key, level, card);
    }
    let has = |name: &str| flags.iter().any(|flag| flag.key.trim() == name);
    let example = flag.value.as_str().unwrap_or("").trim();
    let own = option_menu::own_choices(flag);
    let small = card.vram <= 8;
    let big = card.vram >= 16;
    let series_x = level >= 2 && big;
    let four_k = level == 4 && big;
    let generate = level <= 2 && card.frames;
    let console = To(if series_x { "series-x" } else { "series-s" });
    let mode = [
        "performance",
        "performance",
        "balanced",
        "quality",
        "quality",
    ][level];
    let size = match level {
        0 | 1 => "1920x1080",
        2 if small => "1920x1080",
        4 if big => "3840x2160",
        _ => "2560x1440",
    };
    let scale = match level {
        0 => "ultra performance",
        // Full size at 1440p; at 4K that costs far more than it shows.
        4 if !small && !big => "native",
        _ => mode,
    };

    match key {
        "--console" | "--console {value}" | "--set title.console={value}" => return Some(console),
        "--series-s" => return Some(switch(!series_x)),
        "--res {value}" => {
            return Some(To(match level {
                0 | 1 => "1080to1440",
                2 if small => "1080to1440",
                4 if big => "4k",
                _ => "1440",
            }));
        }
        "--dlss {value}" => {
            // Only some ports know the two outer modes.
            let knows = |word: &str| flag.desc.contains(word);
            return Some(To(match level {
                _ if !card.rtx => "off",
                0 if knows("ultraperformance") => "ultraperformance",
                4 if !small && !big && knows("dlaa") => "dlaa",
                _ => mode,
            }));
        }
        "--fsr {value}" => return Some(if card.rtx { Leave } else { To(mode) }),
        "--framegen {value}" => return Some(if generate { To("2") } else { Leave }),
        "--fps {value}" => return Some(To(if level == 0 { "120" } else { "60" })),
        "--no-rt" => return Some(switch(level < 2)),
        "--fsr-quality" => return Some(switch(four_k)),
        "--set VICTORY_BVH_BUILDER={value}" => {
            return Some(if level < 2 { To("0") } else { Leave });
        }
        "--set display.output={value}" => return Some(To(size)),
        "--set display.upscaler={value}" => {
            return Some(To(match card.vendor {
                "NVIDIA" if card.rtx => "dlss",
                "AMD" => "fsr4",
                "INTEL" => "xess",
                _ => "fsr3",
            }));
        }
        "--set display.upscaler_quality={value}" => {
            return Some(To(if level == 0 {
                "ultra_performance"
            } else {
                scale
            }));
        }
        "--set display.frame_generation={value}" => {
            return Some(To(match (generate, card.rtx) {
                (false, _) => "off",
                (true, true) => "full",
                (true, false) => "fsr",
            }));
        }
        "--set display.ray_tracing={value}" => {
            return Some(To(if four_k { "on" } else { "off" }));
        }
        "LMB_PROFILE" => {
            return Some(To(match card.vram {
                ..=6 => "low-end",
                24.. if level == 4 => "high-end-pc",
                _ if series_x => "series-x",
                _ => "series-s",
            }));
        }
        "VODKA_PROFILE" => return Some(if series_x { Leave } else { To("s") }),
        "CNF_PROFILE" | "CNF_AMD_PROFILE" | "MINIXS_SERIES_X" => return Some(switch(series_x)),
        "GIMZZY_SERIES_S" => return Some(switch(!series_x)),
        "JAXE_CONSOLE" => return Some(if series_x { Leave } else { To("s") }),
        "AMER_CONSOLE" => return Some(if series_x { To("series-x") } else { Leave }),
        // Above its designed 30 the whole game runs too fast.
        "JAXE_FRAME_RATE" => return None,
        "VESPER_PRESET" => return Some(To(["low", "low", "medium", "high", "high"][level])),
        "VESPER_HW_BVH" => return Some(To(if four_k { "1" } else { "0" })),
        "VICTORY_RT" => return Some(To(if level < 2 { "0" } else { "1" })),
        "VICTORY_FSR" => {
            return Some(if card.vendor == "AMD" {
                To(mode)
            } else {
                Leave
            });
        }
        "VICTORY_DLSS_MODE" => return Some(if card.rtx { To(mode) } else { Leave }),
        "VICTORY_FSR_4K" => return Some(if four_k { To("quality") } else { Leave }),
        _ => {}
    }

    if let Some(name) = key.strip_prefix("VICTORY_FORCE_") {
        return bogdy_rule(name, level, card, size, scale, generate);
    }

    let name = FAMILIES
        .iter()
        .find_map(|family| key.strip_prefix(family))?;
    let coroq = key.starts_with("COROQ_");
    let ships_dlss_frames = coroq || key.starts_with("SUSPECT_");
    Some(match name {
        // The port's own arguments for the same things win.
        "RESOLUTION" if has("--res {value}") => return None,
        "UPSCALER" | "UPSCALER_SCALE" if has("--dlss {value}") => return None,
        "FRAME_GENERATION" | "FRAME_GENERATOR" if has("--framegen {value}") => return None,
        "FRAME_RATE" if has("--fps {value}") => return None,
        "FRAME_GENERATOR" if !has(&format!("{}FRAME_GENERATION", name_family(key))) => {
            return None;
        }
        "RESOLUTION" => To(size),
        "UPSCALER" => To(match card.vendor {
            "NVIDIA" if card.rtx && !key.starts_with("JAXE_") => "dlss",
            "INTEL" => "xess",
            _ => "fsr",
        }),
        // Some ports take a number here.
        "UPSCALER_SCALE" if example.parse::<f64>().is_ok() => {
            To(["0.5", "0.5", "0.58", "0.6667", "0.6667"][level])
        }
        "UPSCALER_SCALE" if coroq && scale == "native" => To("dlaa"),
        "UPSCALER_SCALE" => To(scale),
        "RENDER_SCALE" => To(match name_family(key) {
            "VESPER_" => ["0.5", "0.6", "0.7", "0.85", "1.0"],
            _ => ["0.5", "0.5", "0.58", "0.6667", "0.8"],
        }[level]),
        "FRAME_GENERATION" if generate => To("2x"),
        "FRAME_GENERATION" if key.starts_with("JAXE_") => Leave,
        "FRAME_GENERATION" => To("off"),
        "FRAME_GENERATOR" if !generate => Leave,
        // Vodka ships only FSR's files for this.
        "FRAME_GENERATOR"
            if card.rtx && (own.is_none() || ships_dlss_frames) && !key.starts_with("JAXE_") =>
        {
            To("dlss")
        }
        "FRAME_GENERATOR" => To("fsr"),
        // Gimzzy stops at 60.
        "FRAME_RATE" | "FPS" if level == 0 && !flag.desc.contains("40 or 60") => To("120"),
        "FRAME_RATE" | "FPS" => To("60"),
        "TEXTURE_DETAIL" => match (level, small, example == "1") {
            (0, _, true) => To("2"),
            (0, _, false) => To("2 levels down"),
            (1, _, true) | (2, true, true) => To("1"),
            (1, _, false) | (2, true, false) => To("1 level down"),
            _ => Leave,
        },
        "TEXTURE_MAX" => match (level, small) {
            (0, _) => To("512"),
            (1, _) | (2, true) => To("1024"),
            _ => Leave,
        },
        // Only where the way to write it is known.
        "CROWD_DENSITY" | "TRAFFIC_DENSITY" if example.ends_with('%') => To([
            "50%",
            if coroq { "70%" } else { "75%" },
            "100%",
            "100%",
            "100%",
        ][level]),
        "DRAW_SCALE" | "DRAW_DISTANCE" if example.ends_with('%') => {
            To(["50%", "70%", "100%", "125%", "150%"][level])
        }
        "LOD_SCALE_DEFAULT" => To(["0.50", "0.75", "1.00", "1.00", "1.50"][level]),
        "ANISOTROPY" => {
            if level >= 3 {
                To("16")
            } else {
                Leave
            }
        }
        "ANISO_16" if own.is_some() => To(if level == 0 { "off" } else { "on" }),
        "ANISO_16" => switch(level > 0),
        "SHADOW_SMOOTHING" => To(if level < 2 { "off" } else { "on" }),
        "FULL_REFLECTIONS" => To(if level == 4 { "on" } else { "off" }),
        // Coroq counts the gaps between them, so less is more.
        "RT_Q3_PROBES" if coroq => return None,
        "RT_Q3_PROBES" => To(["8", "8", "16", "32", "32"][level]),
        _ => return None,
    })
}

/// victory-bogdy takes every row of its own settings file. Each level says all of them outright,
/// since one left alone would keep what that file holds.
fn bogdy_rule(
    name: &str,
    level: usize,
    card: &Card,
    size: &'static str,
    scale: &'static str,
    generate: bool,
) -> Option<Set> {
    let quality = ["low", "low", "medium", "high", "ultra"][level];
    Some(To(match name {
        "RESOLUTION" => size,
        "UPSCALER" if card.vendor == "INTEL" => "xess",
        "UPSCALER" => "fsr",
        "UPSCALER_MODE" => scale,
        "FRAME_GENERATION" if generate => "2x",
        "FRAME_GENERATION" => "off",
        "FRAME_RATE" if level == 0 => "120",
        "FRAME_RATE" => "60",
        "TEXTURE_DETAIL" => match (level, card.vram <= 8) {
            (0, _) => "2 levels down",
            (1, _) | (2, true) => "1 level down",
            _ => "full",
        },
        "ANISOTROPY" => ["4x", "8x", "16x", "16x", "16x"][level],
        "RAY_TRACING" => match (level, card.vram <= 8) {
            (0 | 1, _) => "off",
            (2, _) | (_, true) => "lite",
            _ => "full",
        },
        "DRAW_SCALE" => ["50%", "70%", "100%", "125%", "150%"][level],
        "CROWD_DENSITY" | "TRAFFIC_DENSITY" => ["50%", "75%", "100%", "100%", "100%"][level],
        "DIRECTIONAL_SHADOW_QUALITY" | "LOCAL_SHADOW_QUALITY" | "REFLECTION_QUALITY" => quality,
        _ => return None,
    }))
}

fn name_family(key: &str) -> &str {
    key.find('_').map_or(key, |end| &key[..=end])
}

/// What preset `level` sets for a port with these options on this PC. Every level names the same
/// options, so going from one to another leaves nothing behind.
pub fn options_for(flags: &[FlagSpec], rig: &Rig, level: usize) -> Recommendation {
    let vendor = option_menu::vendor(rig);
    let card = Card {
        // Nothing is known about the card: be careful.
        vram: if rig.vram_gb > 0 { rig.vram_gb } else { 8 },
        rtx: vendor == "NVIDIA" && rig.gpu_name.to_ascii_uppercase().contains("RTX"),
        vendor,
        frames: match vendor {
            "NVIDIA" => option_menu::is_rtx_40_or_50(rig),
            "AMD" => rig.vram_gb >= 12,
            _ => false,
        },
    };
    let mut out = Recommendation::default();
    for flag in flags {
        let key = flag.key.trim();
        let Some(set) = rule(flags, flag, level.min(LEVELS.len() - 1), &card) else {
            continue;
        };
        let shown = match set {
            To(value) => {
                // A port that lists its values takes no others.
                if option_menu::own_choices(flag)
                    .is_some_and(|known| known.iter().all(|choice| choice.value != value))
                {
                    continue;
                }
                out.options.insert(key.to_owned(), "1".to_owned());
                out.options.insert(format!("{key}:value"), value.to_owned());
                option_menu::choice_label(flag, value)
            }
            On => {
                out.options.insert(key.to_owned(), "1".to_owned());
                "On".to_owned()
            }
            Leave => {
                out.options.insert(key.to_owned(), "0".to_owned());
                continue;
            }
        };
        out.summary.push((flag.label.trim().to_owned(), shown));
    }
    out
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(on) => Some(if *on { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The options after picking `level`: its own over the ones there were.
pub fn apply(
    options: &Map<String, Value>,
    flags: &[FlagSpec],
    rig: &Rig,
    level: usize,
) -> BTreeMap<String, String> {
    let chosen = options_for(flags, rig, level).options;
    let governed = |name: &str| {
        let name = name.strip_suffix(":value").unwrap_or(name);
        chosen.keys().any(|key| key.eq_ignore_ascii_case(name))
    };
    let mut out: BTreeMap<String, String> = options
        .iter()
        .filter(|(name, _)| !governed(name))
        .filter_map(|(name, value)| Some((name.clone(), text(value)?)))
        .collect();
    out.extend(chosen);
    out.insert(LEVEL_KEY.to_owned(), level.to_string());
    out
}

/// The preset in use; `None` when none was picked, or an option it set was changed since.
pub fn current(options: &Map<String, Value>, flags: &[FlagSpec], rig: &Rig) -> Option<usize> {
    let level = text(options.get(LEVEL_KEY)?)?.parse::<usize>().ok()?;
    (level < LEVELS.len()
        && options_for(flags, rig, level)
            .options
            .iter()
            .all(|(key, value)| options.get(key).and_then(text).as_ref() == Some(value)))
    .then_some(level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rig(name: &str, vendor: &str, vram_gb: i32) -> Rig {
        Rig {
            gpu_name: name.to_owned(),
            gpu_vendor: vendor.to_owned(),
            vram_gb,
            ram_gb: 32,
        }
    }

    fn shipped() -> Vec<(String, Vec<FlagSpec>)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let read = |path: &std::path::Path| -> Value {
            let raw = std::fs::read_to_string(path).unwrap();
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap()
        };
        let flags = |value: &Value| -> Vec<FlagSpec> {
            serde_json::from_value(value.get("flags").cloned().unwrap_or(json!([]))).unwrap()
        };
        let mut out = Vec::new();
        for entry in std::fs::read_dir(root.join("Recipes")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|kind| kind == "json") {
                out.push((path.display().to_string(), flags(&read(&path))));
            }
        }
        let runners = read(&root.join("runners.json"));
        let list = runners
            .as_array()
            .or_else(|| runners["runners"].as_array())
            .unwrap();
        for runner in list {
            let holder = if runner["recipe"]["flags"].is_array() {
                &runner["recipe"]
            } else {
                runner
            };
            out.push((runner["id"].to_string(), flags(holder)));
        }
        out
    }

    #[test]
    fn every_level_of_every_port_sets_the_same_options() {
        let rigs = [
            rig("NVIDIA GeForce RTX 5070", "NVIDIA", 12),
            rig("NVIDIA GeForce RTX 3050", "NVIDIA", 6),
            rig("NVIDIA GeForce GTX 1070", "NVIDIA", 8),
            rig("AMD Radeon RX 9070 XT", "AMD", 16),
            rig("Unknown GPU", "", 0),
        ];
        let ports = shipped();
        let mut with_presets = 0;
        for (name, flags) in &ports {
            for rig in &rigs {
                let keys = |level| -> Vec<String> {
                    options_for(flags, rig, level)
                        .options
                        .into_keys()
                        .filter(|key| !key.ends_with(":value"))
                        .collect()
                };
                for level in 1..LEVELS.len() {
                    assert_eq!(keys(0), keys(level), "{name} on {}", rig.gpu_name);
                }
                with_presets += usize::from(!keys(0).is_empty());
            }
            if std::env::var_os("VL_SHOW_PRESETS").is_some() {
                for (level, shown) in LEVELS.iter().enumerate() {
                    let set = options_for(flags, &rigs[0], level);
                    if !set.options.is_empty() {
                        println!("{name} {shown}: {:?}", set.summary);
                    }
                }
            }
        }
        assert!(with_presets >= 20 * rigs.len(), "{with_presets}");
    }

    #[test]
    fn victory_bogdy_knows_every_value_a_preset_picks() {
        let ports = shipped();
        let (_, flags) = ports
            .iter()
            .find(|(name, _)| name.ends_with("victory-bogdy.json"))
            .unwrap();
        for rig in [
            rig("AMD Radeon RX 9070 XT", "AMD", 16),
            rig("AMD Radeon RX 6600", "AMD", 8),
            rig("Intel Arc B580", "INTEL", 12),
        ] {
            for level in 0..LEVELS.len() {
                let set = options_for(flags, &rig, level).options;
                // An unknown value would have been left out.
                assert_eq!(set.len(), 2 * 14, "{} {level}: {set:?}", rig.gpu_name);
            }
        }
    }

    #[test]
    fn a_preset_keeps_other_options_and_notices_a_change() {
        let flag = |key: &str| FlagSpec {
            key: key.to_owned(),
            kind: "Env".to_owned(),
            ..FlagSpec::default()
        };
        let flags = [
            flag("LARP_RESOLUTION"),
            flag("LARP_FRAME_GENERATION"),
            flag("LARP_FRAME_GENERATOR"),
            flag("LARP_CONTROLS"),
        ];
        let rig = rig("NVIDIA GeForce RTX 5070", "NVIDIA", 12);
        let before = json!({
            "LARP_CONTROLS": "1",
            "LARP_CONTROLS:value": "pad",
            "larp_resolution:value": "640x480",
            "LARP_FRAME_GENERATOR": "1",
            "LARP_FRAME_GENERATOR:value": "fsr",
            "@runtime": "proton"
        });
        let after = apply(before.as_object().unwrap(), &flags, &rig, 4);
        assert_eq!(after["LARP_CONTROLS:value"], "pad");
        assert_eq!(after["@runtime"], "proton");
        assert_eq!(after["LARP_RESOLUTION:value"], "2560x1440");
        assert!(!after.contains_key("larp_resolution:value"));
        assert_eq!(after["LARP_FRAME_GENERATOR"], "0");
        assert!(!after.contains_key("LARP_FRAME_GENERATOR:value"));

        let mut saved: Map<String, Value> = after
            .into_iter()
            .map(|(key, value)| (key, Value::String(value)))
            .collect();
        assert_eq!(current(&saved, &flags, &rig), Some(4));
        saved.insert("LARP_CONTROLS:value".to_owned(), json!("mnk"));
        assert_eq!(current(&saved, &flags, &rig), Some(4));
        saved.insert("LARP_RESOLUTION:value".to_owned(), json!("1280x720"));
        assert_eq!(current(&saved, &flags, &rig), None);
    }
}
