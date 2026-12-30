//! Copies the settings ports have in common (resolution, upscaler, frame rate cap and the like)
//! from one port to another. Ports name and write them differently, so each setting is read into
//! one shared form first, and only written where the other port has a matching choice.

use crate::option_menu;
use serde_json::{Map, Value, json};
use std::path::Path;
use vl_core::recipe::FlagSpec;
use vl_core::settings::Settings;

use crate::catalog::Catalog;
use crate::store;

/// The preset that brings a port's options back from before the last copy.
pub const BACKUP: &str = "Before the last copy";

/// A shared setting, and the names the recipes give it.
const TOPICS: &[(&str, &[&str])] = &[
    (
        "Resolution",
        &["output resolution", "output size", "resolution override"],
    ),
    ("Screen mode", &["display mode"]),
    ("VSync", &["vsync"]),
    ("HDR", &["hdr10 output"]),
    (
        "HDR menu brightness",
        &[
            "hdr menu brightness",
            "hdr paper white",
            "hdr paper white (nits)",
        ],
    ),
    (
        "HDR peak brightness",
        &["hdr peak brightness", "hdr peak brightness (nits)"],
    ),
    ("Upscaler", &["upscaler"]),
    ("Upscaler quality", &["upscaler quality", "dlss mode"]),
    (
        "Frame generation",
        &["frame generation", "dlss frame generation"],
    ),
    ("Frame generator", &["frame generator"]),
    (
        "Frame rate cap",
        &["frame rate cap", "frame-rate cap", "frame rate"],
    ),
    ("Texture detail", &["texture detail"]),
    ("Ray tracing", &["ray tracing"]),
    ("Button prompts", &["button prompts"]),
    ("Input mode", &["input mode"]),
    ("Mouse sensitivity", &["mouse sensitivity"]),
    ("Aiming sensitivity", &["aim-down-sights sensitivity"]),
    ("Game language", &["game language"]),
    ("Menu language", &["menu language", "interface language"]),
    (
        "Skip the intro",
        &["skip the intro", "skip the intro movie"],
    ),
];

fn topic(flag: &FlagSpec) -> Option<&'static str> {
    let label = flag.label.trim().to_lowercase();
    // Named "Ray tracing" too, but it picks who builds the data for it.
    if flag.key.contains("BVH") {
        return None;
    }
    TOPICS
        .iter()
        .find(|(_, names)| names.contains(&label.as_str()))
        .map(|(topic, _)| *topic)
}

/// One form for the ways ports write the same value.
fn shared_form(topic: &str, value: &str) -> String {
    let text = value.trim().to_lowercase().replace('_', " ");
    if matches!(topic, "VSync" | "HDR" | "Ray tracing" | "Skip the intro") {
        return match text.as_str() {
            "1" | "on" | "true" | "hardware" => "on".to_owned(),
            "0" | "off" | "false" => "off".to_owned(),
            _ => text,
        };
    }
    let known = match (topic, text.as_str()) {
        ("Resolution", "720" | "720p") => "1280x720",
        ("Resolution", "1080" | "1080p") => "1920x1080",
        ("Resolution", "1440" | "1440p") => "2560x1440",
        ("Resolution", "2160" | "2160p" | "4k") => "3840x2160",
        ("Upscaler quality", "dlaa" | "native") => "native",
        ("Upscaler quality", "ultraperformance") => "ultra performance",
        ("Upscaler quality", "ultraquality") => "ultra quality",
        ("Texture detail", "0") => "full",
        ("Texture detail", "1") => "1 level down",
        ("Texture detail", "2") => "2 levels down",
        ("Frame rate cap", "unlocked" | "unlimited" | "off" | "0" | "1000") => "no cap",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    match text.parse::<f64>() {
        Ok(number) if topic == "Frame generation" => format!("{number}x"),
        Ok(number) if number.is_finite() => number.to_string(),
        _ => text,
    }
}

/// A shared setting of a port, as the player set it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shared {
    pub topic: &'static str,
    /// In the shared form.
    value: String,
    /// In the port's own words.
    pub label: String,
}

fn read(flag: &FlagSpec, options: &Map<String, Value>) -> Option<Shared> {
    let topic = topic(flag)?;
    let key = flag.key.trim();
    let set = |name: &str| options.keys().any(|known| known.eq_ignore_ascii_case(name));
    if !set(key) && !set(&format!("{key}:value")) {
        return None;
    }
    let (on, value) = option_menu::resolve_state(flag, options);
    let value = value.unwrap_or_default();
    if option_menu::is_toggle(flag) {
        let value = if on { "on" } else { "off" };
        return Some(Shared {
            topic,
            value: value.to_owned(),
            label: if on { "On" } else { "Off" }.to_owned(),
        });
    }
    // Switched off, it leaves the choice to the port: nothing to copy.
    (on && !value.trim().is_empty()).then(|| Shared {
        topic,
        label: option_menu::choice_label(flag, &value),
        value: shared_form(topic, &value),
    })
}

/// The shared settings the player set in a port. What was never touched stays the port's own.
pub fn shared(flags: &[FlagSpec], options: &Map<String, Value>) -> Vec<Shared> {
    let mut found: Vec<Shared> = Vec::new();
    for setting in flags.iter().filter_map(|flag| read(flag, options)) {
        if found.iter().all(|known| known.topic != setting.topic) {
            found.push(setting);
        }
    }
    found
}

/// How a port writes a value; `None` when it has nothing that means the same.
fn write(flag: &FlagSpec, setting: &Shared) -> Option<Vec<(String, String)>> {
    let key = flag.key.trim().to_owned();
    if option_menu::is_toggle(flag) {
        let on = match setting.value.as_str() {
            "on" => "1",
            "off" => "0",
            _ => return None,
        };
        return Some(vec![(key, on.to_owned())]);
    }
    let value = match option_menu::choices_for(flag) {
        Some(choices) => choices
            .into_iter()
            .find(|choice| shared_form(setting.topic, &choice.value) == setting.value)?
            .value
            .into_owned(),
        None => free_text(flag, setting)?,
    };
    Some(vec![
        (key.clone(), "1".to_owned()),
        (format!("{key}:value"), value),
    ])
}

/// For options without a list, only values that cannot be misread are copied.
fn free_text(flag: &FlagSpec, setting: &Shared) -> Option<String> {
    let example = flag.value.as_str().unwrap_or("").trim().to_lowercase();
    if setting.topic != "Resolution" {
        return setting
            .value
            .parse::<f64>()
            .is_ok()
            .then(|| setting.value.clone());
    }
    if example.contains('x') {
        return Some(setting.value.clone());
    }
    let (width, height) = setting.value.split_once('x')?;
    let (width, height): (u32, u32) = (width.parse().ok()?, height.parse().ok()?);
    if width * 9 != height * 16 {
        return None;
    }
    if example.ends_with('p') {
        Some(format!("{height}p"))
    } else {
        example.parse::<u32>().is_ok().then(|| height.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// What would change, with the value it gets.
    pub changes: Vec<(&'static str, String)>,
    pub same: usize,
    /// Settings the other port does not have, or not with this value.
    pub missing: Vec<&'static str>,
    options: Map<String, Value>,
}

pub fn plan(settings: &[Shared], flags: &[FlagSpec], options: &Map<String, Value>) -> Plan {
    let mut plan = Plan {
        options: options.clone(),
        ..Plan::default()
    };
    for setting in settings {
        let written = flags
            .iter()
            .filter(|flag| topic(flag) == Some(setting.topic))
            .find_map(|flag| Some((flag, write(flag, setting)?)));
        let Some((flag, written)) = written else {
            plan.missing.push(setting.topic);
            continue;
        };
        if read(flag, options).is_some_and(|now| now.value == setting.value) {
            plan.same += 1;
            continue;
        }
        for (key, value) in written {
            plan.options
                .retain(|known, _| !known.eq_ignore_ascii_case(&key));
            plan.options.insert(key, Value::String(value));
        }
        plan.changes.push((setting.topic, setting.label.clone()));
    }
    plan
}

/// What copying from one port to another would do.
pub fn plan_for(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    shared: &[Shared],
    to: &str,
) -> Option<Plan> {
    let recipe = store::recipe_for_id(catalog, to)?;
    let flags = store::effective_flags(local_root, settings, to, &recipe);
    let options = store::load_options(local_root, settings, to);
    Some(plan(shared, &flags, &options))
}

/// Copies the settings and gives back how many changed. The options from before stay as a preset.
pub fn copy(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    shared: &[Shared],
    to: &str,
) -> Result<usize, String> {
    let plan = plan_for(local_root, settings, catalog, shared, to)
        .ok_or_else(|| format!("{to} has no options here."))?;
    if plan.changes.is_empty() {
        return Ok(0);
    }
    replace_options(local_root, settings, to, BACKUP, &plan.options)?;
    Ok(plan.changes.len())
}

/// Gives a port other options and keeps the ones from before as the preset `backup`.
pub(crate) fn replace_options(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    backup: &str,
    options: &Map<String, Value>,
) -> Result<(), String> {
    let mut prefs = store::load_prefs(local_root, settings, id);
    prefs
        .presets
        .retain(|preset| preset.get("name").and_then(Value::as_str) != Some(backup));
    prefs.presets.push(json!({
        "name": backup,
        "args": prefs.args.clone(),
        "env": prefs.env.clone(),
        "options": store::load_options(local_root, settings, id),
    }));
    prefs.active_preset.clear();
    store::save_prefs(local_root, settings, id, &prefs).map_err(|error| error.to_string())?;
    store::save_options(local_root, settings, id, options).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        crate::catalog::load_catalog(&crate::assets::AssetLayout::from_root(repo)).unwrap()
    }

    fn options(all: &[(&str, &str)]) -> Map<String, Value> {
        all.iter()
            .map(|(key, value)| ((*key).to_owned(), json!(value)))
            .collect()
    }

    #[test]
    fn settings_reach_ports_that_write_them_differently() {
        let catalog = catalog();
        let flags = |id: &str| store::recipe_for_id(&catalog, id).unwrap().flags;
        let vodka = options(&[
            ("LARP_RESOLUTION", "1"),
            ("LARP_RESOLUTION:value", "3440x1440"),
            ("LARP_VSYNC", "1"),
            ("LARP_HDR", "1"),
            ("LARP_HDR:value", "off"),
            ("LARP_FRAME_GENERATION", "1"),
            ("LARP_FRAME_GENERATION:value", "3x"),
            ("LARP_UPSCALER", "1"),
            ("LARP_UPSCALER:value", "dlss"),
            ("LARP_FRAME_RATE", "0"),
        ]);
        let shared = shared(&flags("vodka"), &vodka);
        assert_eq!(shared.len(), 5, "{shared:?}");

        let suspect = plan(&shared, &flags("suspect"), &Map::new());
        assert_eq!(suspect.options["SUSPECT_HDR:value"], "0");
        assert_eq!(suspect.options["SUSPECT_RESOLUTION:value"], "3440x1440");
        assert!(suspect.missing.contains(&"VSync"));
        // Copied once, there is nothing left to do.
        let again = plan(&shared, &flags("suspect"), &suspect.options);
        assert!(again.changes.is_empty() && again.same == suspect.changes.len());

        // victory-bogdy has no DLSS, Coroq no ultrawide: those stay as they are.
        let bogdy = plan(&shared, &flags("victory-bogdy"), &Map::new());
        assert_eq!(bogdy.options["VICTORY_FORCE_VSYNC:value"], "on");
        assert_eq!(bogdy.missing, ["Upscaler"]);
        let coroq = plan(&shared, &flags("coroq"), &Map::new());
        assert!(coroq.missing.contains(&"Resolution"));
    }

    #[test]
    fn a_resolution_is_written_the_way_the_port_reads_it() {
        let flag = |value: &str| FlagSpec {
            key: "X_RES".to_owned(),
            label: "Output size".to_owned(),
            kind: "Env".to_owned(),
            value: json!(value),
            ..FlagSpec::default()
        };
        let set = |value: &str| Shared {
            topic: "Resolution",
            value: value.to_owned(),
            label: String::new(),
        };
        assert_eq!(
            free_text(&flag("1440p"), &set("3840x2160")).unwrap(),
            "2160p"
        );
        assert_eq!(free_text(&flag("1440"), &set("1920x1080")).unwrap(), "1080");
        assert_eq!(free_text(&flag("1440"), &set("3440x1440")), None);
        assert_eq!(free_text(&flag(""), &set("1920x1080")), None);
        assert_eq!(shared_form("Resolution", "4K"), "3840x2160");
        assert_eq!(shared_form("Mouse sensitivity", "1.0"), "1");
    }

    #[test]
    fn a_copy_can_be_undone() {
        let root = std::env::temp_dir().join(format!("vl-option-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let settings =
            Settings::parse(&json!({"workspaceRoot": root.join("ports")}).to_string()).unwrap();
        let catalog = catalog();
        let before = options(&[("SUSPECT_HDR", "1"), ("SUSPECT_HDR:value", "1")]);
        store::save_options(&root, &settings, "suspect", &before).unwrap();
        let set = [Shared {
            topic: "HDR",
            value: "off".to_owned(),
            label: "Off".to_owned(),
        }];
        let copied = |set: &[Shared]| copy(&root, &settings, &catalog, set, "suspect");
        assert_eq!(copied(&set), Ok(1));
        assert_eq!(copied(&set), Ok(0));
        let now = store::load_options(&root, &settings, "suspect");
        assert_eq!(now["SUSPECT_HDR:value"], "0");
        let prefs = store::load_prefs(&root, &settings, "suspect");
        assert_eq!(prefs.presets[0]["name"], BACKUP);
        assert_eq!(prefs.presets[0]["options"], Value::Object(before));
        let _ = std::fs::remove_dir_all(&root);
    }
}
