//! Ports whose own menu writes a settings file the launcher also writes:
//! victory-bogdy (`VICTORY_FORCE_*` variables) and ports with recipe `settingsIni`
//! (for example CNF 2.0's `settings.ini`). The launcher's options go into the file so
//! its menu shows them, and what was changed in that menu comes back into the options.
//! Sent the other way, the old values would win over the menu at every start.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use vl_core::recipe::{FlagSpec, Recipe};
use vl_core::settings::Settings;

use crate::store;

const PORT: &str = "victory-bogdy";
const PREFIX: &str = "VICTORY_FORCE_";
/// Where the port's state keeps what the launcher wrote last.
const SENT: &str = "sentSettings";

/// The setting an option stands for. The start script reads the console itself.
fn key_of(option: &str) -> Option<String> {
    let key = option.strip_prefix(PREFIX)?.to_ascii_lowercase();
    (key != "picture_mode").then_some(key)
}

/// `key = value` of a line, without comments and sections.
fn pair(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with([';', '#', '[']) {
        return None;
    }
    line.split_once('=')
        .map(|(key, value)| (key.trim(), value.trim()))
}

fn value_in<'a>(file: &'a str, key: &str) -> Option<&'a str> {
    file.lines()
        .filter_map(pair)
        .find(|(known, _)| known.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

/// Takes over what was changed in the port's menu since the launcher wrote the file. An option
/// that was changed in the launcher meanwhile stays.
fn read_back(file: &str, sent: &mut Map<String, Value>, options: &mut Map<String, Value>) -> usize {
    let mut taken = 0;
    for option in sent.keys().cloned().collect::<Vec<_>>() {
        let (Some(key), Some(before)) = (key_of(&option), sent[&option].as_str()) else {
            continue;
        };
        let Some(now) = value_in(file, &key).filter(|now| *now != before) else {
            continue;
        };
        let slot = format!("{option}:value");
        let on = options.get(&option).and_then(Value::as_str) != Some("0");
        let here = options.get(&slot).and_then(Value::as_str);
        if !on || here.is_some_and(|here| here != before) {
            continue;
        }
        if now.eq_ignore_ascii_case("default") {
            options.remove(&option);
            options.remove(&slot);
            sent.remove(&option);
        } else {
            options.insert(option.clone(), json!("1"));
            options.insert(slot, json!(now));
            sent[&option] = json!(now);
        }
        taken += 1;
    }
    taken
}

/// Moves the options from the environment into the file. Settings the file does not list yet
/// stay in the environment.
fn send(file: &str, env: &mut BTreeMap<String, String>, sent: &mut Map<String, Value>) -> String {
    let mut out = String::with_capacity(file.len());
    let mut now = Map::new();
    for line in file.split_inclusive('\n') {
        let known = pair(line).and_then(|(key, value)| {
            let option = format!("{PREFIX}{}", key.to_ascii_uppercase());
            key_of(&option).map(|_| (option, key, value))
        });
        let Some((option, key, value)) = known else {
            out.push_str(line);
            continue;
        };
        let wanted = match env.remove(&option) {
            Some(wanted) => {
                now.insert(option, json!(wanted.trim()));
                wanted
            }
            // The option was put back to its default in the launcher.
            None if sent.get(&option).and_then(Value::as_str) == Some(value) => {
                "default".to_owned()
            }
            None => {
                out.push_str(line);
                continue;
            }
        };
        let end = &line[line.trim_end_matches(['\r', '\n']).len()..];
        out.push_str(&format!("{key} = {}{end}", wanted.trim()));
    }
    *sent = now;
    out
}

fn file_of(local_root: &Path, settings: &Settings, id: &str, recipe: &Recipe) -> Option<PathBuf> {
    if !id.eq_ignore_ascii_case(PORT) {
        return None;
    }
    let saves = crate::saves_ops::folder_for(local_root, settings, id, Some(recipe));
    Some(saves.parent()?.join("settings.ini"))
}

fn sent_before(local_root: &Path, settings: &Settings, id: &str) -> Map<String, Value> {
    store::load_state(local_root, settings, id)
        .get(SENT)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn remember(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    sent: Map<String, Value>,
) -> Result<(), String> {
    store::update_state(local_root, settings, id, &[(SENT, Value::Object(sent))])
        .map(|_| ())
        .map_err(|error| error.to_string())
}

// ------------------------------------------------------------------ generic settings.ini

fn is_ini(flag: &FlagSpec) -> bool {
    flag.kind.trim().eq_ignore_ascii_case("Ini")
}

fn flag_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(if *flag { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn ini_section(flag: &FlagSpec) -> String {
    flag.extra
        .get("iniSection")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn ini_path(local_root: &Path, settings: &Settings, id: &str, recipe: &Recipe) -> Option<PathBuf> {
    let raw = recipe.settings_ini.trim();
    if raw.is_empty() {
        return None;
    }
    let app = store::app_dir(local_root, settings, id);
    let port = store::port_dir(local_root, settings, id);
    let filled = raw
        .replace("{app}", &app.to_string_lossy())
        .replace("{port}", &port.to_string_lossy());
    let path = store::expand_env(&filled);
    (!path.trim().is_empty()).then(|| PathBuf::from(path))
}

fn ini_active(flag: &FlagSpec, options: &Map<String, Value>) -> bool {
    let key = flag.key.trim();
    match options.get(key).and_then(flag_text) {
        Some(stored) => stored == "1",
        None => flag_text(&flag.default).is_some_and(|text| !text.trim().is_empty()),
    }
}

/// The value the launcher would write for an INI option, or `None` when it leaves the line alone.
fn ini_current(flag: &FlagSpec, options: &Map<String, Value>) -> Option<String> {
    if !ini_active(flag, options) {
        return None;
    }
    let slot = format!("{}:value", flag.key.trim());
    options
        .get(&slot)
        .and_then(flag_text)
        .or_else(|| flag_text(&flag.default).filter(|text| !text.trim().is_empty()))
        .or_else(|| flag_text(&flag.value).filter(|text| !text.trim().is_empty()))
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn parse_ini(text: &str) -> BTreeMap<(String, String), String> {
    let mut values = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if !key.is_empty() {
                values.insert(
                    (section.clone(), key.to_ascii_lowercase()),
                    value.trim().to_owned(),
                );
            }
        }
    }
    values
}

fn line_ending(line: &str) -> &str {
    if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

/// Rewrites selected keys in an INI text, keeping comments and other lines as they are.
/// `None` removes the line; missing keys are added to their section.
fn set_ini_values(text: &str, updates: &[(String, String, Option<String>)]) -> String {
    if updates.is_empty() {
        return text.to_owned();
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut pending: BTreeMap<(String, String), (String, Option<String>, bool)> = BTreeMap::new();
    for (section, key, value) in updates {
        pending.insert(
            (section.to_ascii_lowercase(), key.to_ascii_lowercase()),
            (key.trim().to_owned(), value.clone(), false),
        );
    }
    let parse_header = |line: &str| -> Option<String> {
        let trimmed = line.trim();
        trimmed
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .map(|name| name.trim().to_ascii_lowercase())
    };
    let mut blocks: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    for line in text.split_inclusive('\n') {
        if let Some(section) = parse_header(line) {
            blocks.push((section, vec![line.to_owned()]));
        } else if let Some((_, lines)) = blocks.last_mut() {
            lines.push(line.to_owned());
        }
    }
    for (section, lines) in &mut blocks {
        let mut kept = Vec::with_capacity(lines.len());
        for line in lines.drain(..) {
            let Some((key, _)) = pair(&line) else {
                kept.push(line);
                continue;
            };
            let lookup = (section.clone(), key.to_ascii_lowercase());
            let Some((canonical, value, handled)) = pending.get_mut(&lookup) else {
                kept.push(line);
                continue;
            };
            *handled = true;
            if let Some(value) = value {
                let end = line_ending(&line);
                let end = if end.is_empty() { eol } else { end };
                kept.push(format!("{canonical} = {value}{end}"));
            }
        }
        *lines = kept;
    }
    for ((section, _), (key, value, handled)) in pending.iter_mut() {
        if *handled {
            continue;
        }
        let Some(value) = value else {
            continue;
        };
        let at = blocks
            .iter()
            .position(|(name, _)| *name == *section)
            .unwrap_or_else(|| {
                let mut lines = Vec::new();
                if !section.is_empty() {
                    lines.push(format!("[{section}]{eol}"));
                }
                blocks.push((section.clone(), lines));
                blocks.len() - 1
            });
        let lines = &mut blocks[at].1;
        if let Some(last) = lines.last_mut()
            && !last.ends_with('\n')
        {
            last.push_str(eol);
        }
        lines.push(format!("{key} = {value}{eol}"));
    }
    blocks.into_iter().flat_map(|(_, lines)| lines).collect()
}

fn take_ini_changes(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    path: &Path,
) -> Result<usize, String> {
    let Ok(file) = fs::read_to_string(path) else {
        return Ok(0);
    };
    let values = parse_ini(&file);
    let mut sent = sent_before(local_root, settings, id);
    let mut options = store::load_options(local_root, settings, id);
    let flags = store::effective_flags(local_root, settings, id, recipe);
    let mut taken = 0;
    let mut changed = false;
    for flag in flags.iter().filter(|flag| is_ini(flag)) {
        let key = flag.key.trim().to_owned();
        if key.is_empty() {
            continue;
        }
        let section = ini_section(flag);
        let file_value = values.get(&(section, key.to_ascii_lowercase())).cloned();
        let before = sent.get(&key).and_then(Value::as_str).map(str::to_owned);
        let explicit = options.contains_key(&format!("{key}:value"));
        let current = ini_current(flag, &options);
        match (&before, &file_value) {
            (Some(before), Some(now)) if now != before => {
                // Changed in the port's menu while the launcher kept what was sent.
                if !current.as_deref().is_some_and(|value| value != before) {
                    options.insert(key.clone(), json!("1"));
                    options.insert(format!("{key}:value"), json!(now));
                    sent.insert(key.clone(), json!(now));
                    taken += 1;
                    changed = true;
                }
            }
            (Some(before), None) => {
                // Removed in the port's menu: it is back at the game's own value.
                let default = flag_text(&flag.default).unwrap_or_default();
                if !current.as_deref().is_some_and(|value| value != before)
                    && !default.trim().is_empty()
                    && default != *before
                {
                    options.insert(key.clone(), json!("1"));
                    options.insert(format!("{key}:value"), json!(default));
                    sent.insert(key.clone(), json!(default));
                    taken += 1;
                    changed = true;
                }
            }
            (None, Some(now)) => {
                // First sync with an existing file: keep what the port already had unless the
                // launcher has an explicit choice of its own.
                if !explicit && current.as_deref() != Some(now.as_str()) {
                    options.insert(key.clone(), json!("1"));
                    options.insert(format!("{key}:value"), json!(now));
                    sent.insert(key.clone(), json!(now));
                    taken += 1;
                    changed = true;
                }
            }
            _ => {}
        }
    }
    if taken > 0 {
        store::save_options(local_root, settings, id, &options)
            .map_err(|error| error.to_string())?;
    }
    if changed {
        remember(local_root, settings, id, sent)?;
    }
    Ok(taken)
}

fn hand_over_ini(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    flags: &[FlagSpec],
    options: &Map<String, Value>,
    path: &Path,
) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let sent = sent_before(local_root, settings, id);
    let mut updates = Vec::new();
    let mut now = Map::new();
    for flag in flags.iter().filter(|flag| is_ini(flag)) {
        let key = flag.key.trim();
        if key.is_empty() {
            continue;
        }
        let section = ini_section(flag);
        match ini_current(flag, options) {
            Some(value) => {
                updates.push((section, key.to_owned(), Some(value.clone())));
                now.insert(key.to_owned(), json!(value));
            }
            None if sent.contains_key(key) => {
                updates.push((section, key.to_owned(), None));
            }
            None => {}
        }
    }
    let text = set_ini_values(&existing, &updates);
    if text != existing || !path.is_file() {
        store::atomic_write(path, text.as_bytes()).map_err(|error| error.to_string())?;
    }
    remember(local_root, settings, id, now)?;
    Ok(())
}

/// After a session, and before the next in case the launcher was closed in between.
pub(crate) fn take_menu_changes(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
) -> Result<usize, String> {
    if let Some(path) = ini_path(local_root, settings, id, recipe) {
        return take_ini_changes(local_root, settings, id, recipe, &path);
    }
    let Some(path) = file_of(local_root, settings, id, recipe) else {
        return Ok(0);
    };
    let mut sent = sent_before(local_root, settings, id);
    let Some(file) = fs::read_to_string(path).ok().filter(|_| !sent.is_empty()) else {
        return Ok(0);
    };
    let mut options = store::load_options(local_root, settings, id);
    let taken = read_back(&file, &mut sent, &mut options);
    if taken > 0 {
        store::save_options(local_root, settings, id, &options)
            .map_err(|error| error.to_string())?;
        remember(local_root, settings, id, sent)?;
    }
    Ok(taken)
}

/// Before a start. A port that never ran has no file yet and gets its options the old way.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hand_over(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    flags: &[FlagSpec],
    options: &Map<String, Value>,
    env: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if let Some(path) = ini_path(local_root, settings, id, recipe) {
        return hand_over_ini(local_root, settings, id, flags, options, &path);
    }
    let Some(path) = file_of(local_root, settings, id, recipe) else {
        return Ok(());
    };
    let Ok(file) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let (mut rest, mut sent) = (env.clone(), sent_before(local_root, settings, id));
    let text = send(&file, &mut rest, &mut sent);
    if text != file {
        store::atomic_write(&path, text.as_bytes()).map_err(|error| error.to_string())?;
    }
    remember(local_root, settings, id, sent)?;
    *env = rest;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn options_and_the_ports_own_menu_keep_each_other_up_to_date() {
        let file = "; upscaler = a comment\r\n[picture]\r\nupscaler = default\r\nvsync = off\r\n";
        let mut env: BTreeMap<String, String> = [
            ("VICTORY_FORCE_UPSCALER", "fsr"),
            ("VICTORY_FORCE_NEW_ONE", "1"),
            ("VICTORY_FORCE_PICTURE_MODE", "series-s"),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .into();
        let mut sent = Map::new();
        let file = send(file, &mut env, &mut sent);
        assert_eq!(
            file,
            "; upscaler = a comment\r\n[picture]\r\nupscaler = fsr\r\nvsync = off\r\n"
        );
        assert_eq!(env.len(), 2, "what the file does not list stays: {env:?}");

        // Changed in the menu: the option follows.
        let menu = file.replace("= fsr", "= xess");
        let mut options = Map::new();
        options.insert("VICTORY_FORCE_UPSCALER".into(), json!("1"));
        options.insert("VICTORY_FORCE_UPSCALER:value".into(), json!("fsr"));
        assert_eq!(read_back(&menu, &mut sent, &mut options), 1);
        assert_eq!(options["VICTORY_FORCE_UPSCALER:value"], "xess");
        assert_eq!(read_back(&menu, &mut sent, &mut options), 0);

        // Changed in both: the launcher's choice is the one the player made last there.
        options["VICTORY_FORCE_UPSCALER:value"] = json!("off");
        assert_eq!(read_back(&file, &mut sent, &mut options), 0);

        // Reset in the launcher: the file goes back to the port's default.
        let reset = send(&menu, &mut BTreeMap::new(), &mut sent);
        assert!(reset.contains("upscaler = default\r\n"), "{reset}");
        assert!(sent.is_empty() && reset.contains("vsync = off"));
    }

    #[test]
    fn ini_rewrite_keeps_comments_sections_and_other_lines() {
        let text = "; top\r\nupscaler = auto\r\n\r\n[picture]\r\ntex_lod_scale_global = 1\r\n; note\r\nvignette = on\r\n";
        let updates = vec![
            (
                "".to_owned(),
                "upscaler".to_owned(),
                Some("dlss".to_owned()),
            ),
            ("picture".to_owned(), "vignette".to_owned(), None),
            (
                "picture".to_owned(),
                "shadow_soft_shadows".to_owned(),
                Some("high".to_owned()),
            ),
            (
                "controller".to_owned(),
                "accelerator_speed_hold".to_owned(),
                Some("off".to_owned()),
            ),
        ];
        let out = set_ini_values(text, &updates);
        assert!(out.contains("; top\r\nupscaler = dlss\r\n"));
        assert!(out.contains("[picture]\r\ntex_lod_scale_global = 1\r\n; note\r\n"));
        assert!(!out.contains("vignette"));
        assert!(out.contains("shadow_soft_shadows = high\r\n"));
        assert!(out.contains("[controller]\r\naccelerator_speed_hold = off\r\n"));
    }

    #[test]
    fn ini_values_parse_sections_and_comments() {
        let text = "; c\nupscaler = auto\n[picture]\nresolution = 1920x1080\n; resolution = 1280x720\n[experimental]\ncoarse_fog = off\n";
        let map = parse_ini(text);
        assert_eq!(
            map.get(&("".to_owned(), "upscaler".to_owned()))
                .map(String::as_str),
            Some("auto")
        );
        assert_eq!(
            map.get(&("picture".to_owned(), "resolution".to_owned()))
                .map(String::as_str),
            Some("1920x1080")
        );
        assert_eq!(
            map.get(&("experimental".to_owned(), "coarse_fog".to_owned()))
                .map(String::as_str),
            Some("off")
        );
    }

    fn ini_flag(key: &str, default: &str, section: &str) -> FlagSpec {
        FlagSpec {
            key: key.to_owned(),
            label: key.to_owned(),
            kind: "Ini".to_owned(),
            default: json!(default),
            value: json!(default),
            section: "Options".to_owned(),
            extra: if section.is_empty() {
                Map::new()
            } else {
                Map::from_iter([("iniSection".to_owned(), json!(section))])
            },
            ..FlagSpec::default()
        }
    }

    #[test]
    fn ini_port_adopts_existing_values_and_syncs_both_ways() {
        let root = std::env::temp_dir().join(format!(
            "vl-port-settings-ini-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let ini_path = root.join("cnf").join("settings.ini");
        fs::create_dir_all(ini_path.parent().unwrap()).unwrap();
        fs::write(
            &ini_path,
            "; keep me\nupscaler = fsr\n[picture]\ntex_lod_scale_global = 0.5\n",
        )
        .unwrap();
        let settings = Settings::empty();
        let id = "cnf-v2";
        let mut recipe = Recipe {
            id: id.to_owned(),
            settings_ini: ini_path.to_string_lossy().into_owned(),
            ..Recipe::default()
        };
        recipe.flags = vec![
            ini_flag("upscaler", "auto", ""),
            ini_flag("resolution", "desktop", ""),
            ini_flag("tex_lod_scale_global", "", "picture"),
            ini_flag("coarse_fog", "off", "experimental"),
        ];

        // First launch: keeps what the port's existing file had, fills the rest with defaults.
        let taken = take_menu_changes(&root, &settings, id, &recipe).unwrap();
        assert_eq!(taken, 2);
        let mut env = BTreeMap::new();
        let options = store::load_options(&root, &settings, id);
        let flags = store::effective_flags(&root, &settings, id, &recipe);
        hand_over(&root, &settings, id, &recipe, &flags, &options, &mut env).unwrap();
        let written = fs::read_to_string(&ini_path).unwrap();
        assert!(written.contains("; keep me\n"));
        assert!(written.contains("upscaler = fsr\n"));
        assert!(written.contains("resolution = desktop\n"));
        assert!(written.contains("[picture]\ntex_lod_scale_global = 0.5\n"));
        assert!(written.contains("[experimental]\ncoarse_fog = off\n"));

        // Changed in the port's own menu: comes back into the launcher's options.
        fs::write(
            &ini_path,
            written.replace("upscaler = fsr", "upscaler = dlss"),
        )
        .unwrap();
        assert_eq!(take_menu_changes(&root, &settings, id, &recipe).unwrap(), 1);
        let options = store::load_options(&root, &settings, id);
        assert_eq!(options["upscaler:value"], "dlss");
        // A launcher change made before the next start wins over a file that was not changed again.
        let mut options = options;
        options["upscaler:value"] = json!("fsr");
        store::save_options(&root, &settings, id, &options).unwrap();
        let flags = store::effective_flags(&root, &settings, id, &recipe);
        hand_over(&root, &settings, id, &recipe, &flags, &options, &mut env).unwrap();
        assert!(
            fs::read_to_string(&ini_path)
                .unwrap()
                .contains("upscaler = fsr\n")
        );
        // Clearing an optional override removes the line the launcher wrote before.
        let mut options = store::load_options(&root, &settings, id);
        options.remove("tex_lod_scale_global");
        options.remove("tex_lod_scale_global:value");
        store::save_options(&root, &settings, id, &options).unwrap();
        let flags = store::effective_flags(&root, &settings, id, &recipe);
        hand_over(&root, &settings, id, &recipe, &flags, &options, &mut env).unwrap();
        assert!(
            !fs::read_to_string(&ini_path)
                .unwrap()
                .contains("tex_lod_scale_global")
        );
        let _ = fs::remove_dir_all(root);
    }
}
