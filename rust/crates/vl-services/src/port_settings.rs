//! victory-bogdy keeps its settings in a file its own menu (F10) writes too. The launcher's
//! options go into that file, so the menu shows them, and what was changed in the menu comes
//! back into the options. Sent the other way they would win over the menu at every start.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use vl_core::recipe::Recipe;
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

/// After a session, and before the next in case the launcher was closed in between.
pub(crate) fn take_menu_changes(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
) -> Result<usize, String> {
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
pub(crate) fn hand_over(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    env: &mut BTreeMap<String, String>,
) -> Result<(), String> {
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
}
