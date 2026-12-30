//! Whether a mod worked on a port: when to ask the player, and the answer for the Vice Board.
//! What other players answered is read by `community`.

use crate::{board, mods, store};
use serde_json::{Map, Value, json};
use std::path::Path;
use vl_core::settings::Settings;

/// The setting that switches the question off.
pub const SETTING: &str = "askAboutMods";
const ASKED: &str = "modsAsked";
const DAY: i64 = 24 * 60 * 60;
/// More would not fit on one screen; the others are asked about after a later run.
const MOST: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub mod_id: String,
    pub name: String,
    pub version: String,
}

/// The mods of a port to ask about now. None while sharing is off, as nothing could be sent.
pub fn due(local_root: &Path, settings: &Settings, port_id: &str, now: i64) -> Vec<Question> {
    if !board::can_share(settings)
        || !settings.boolean(SETTING, true)
        || board::is_user_runner(local_root, port_id)
    {
        return Vec::new();
    }
    let state = store::load_state(local_root, settings, port_id);
    let build = state["installedRef"].as_str().unwrap_or("");
    let installed = mods::installed(local_root);
    mods::listed_on_port(local_root, port_id)
        .into_iter()
        // The loader is there for every mod, and nobody picked it.
        .filter(|id| id != "vise")
        .filter_map(|id| {
            let entry = installed.iter().find(|entry| {
                entry.mod_id.eq_ignore_ascii_case(&id)
                    && entry.port_id.eq_ignore_ascii_case(port_id)
            })?;
            is_due(&state[ASKED][&id], &entry.version, build, now).then(|| Question {
                name: if entry.name.is_empty() {
                    id.clone()
                } else {
                    entry.name.clone()
                },
                version: entry.version.clone(),
                mod_id: id,
            })
        })
        .take(MOST)
        .collect()
}

/// A new version of the mod is a new question. A new build of the port is one after two weeks,
/// as some ports have a build each day. Who did not answer is asked again after a week.
fn is_due(asked: &Value, version: &str, build: &str, now: i64) -> bool {
    let Some(at) = asked["at"].as_i64() else {
        return true;
    };
    if asked["version"].as_str() != Some(version) {
        return true;
    }
    let passed = now - at;
    if asked["answered"].as_bool() == Some(true) {
        passed >= 14 * DAY && asked["build"].as_str() != Some(build)
    } else {
        passed >= 7 * DAY
    }
}

/// Keeps that these were asked about, so the next run does not ask again.
pub fn remember(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    questions: &[Question],
    answered: bool,
    now: i64,
) {
    let state = store::load_state(local_root, settings, port_id);
    let mut asked: Map<String, Value> = state[ASKED].as_object().cloned().unwrap_or_default();
    for question in questions {
        asked.insert(
            question.mod_id.clone(),
            json!({
                "version": question.version,
                "build": state["installedRef"].as_str().unwrap_or(""),
                "at": now,
                "answered": answered,
            }),
        );
    }
    let _ = store::update_state(local_root, settings, port_id, &[(ASKED, asked.into())]);
}

/// Sends the answers. `board_port` is the id the board lists the port under.
pub fn send(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    board_port: &str,
    answers: &[(Question, bool)],
) -> Result<String, String> {
    let state = store::load_state(local_root, settings, port_id);
    let body = json!({
        "install": board::install_id(local_root, settings),
        "port": board_port,
        "build": state["installedRef"].as_str().unwrap_or(""),
        "answers": answers
            .iter()
            .map(|(question, works)| {
                json!({"mod": question.mod_id, "works": works, "version": question.version})
            })
            .collect::<Vec<_>>(),
    });
    let url = format!("{}/api/mods", board::base_url(settings));
    match board::post_json(settings, &url, &body) {
        Ok((status, _)) if (200..300).contains(&status) => {
            Ok("Thanks. Other players see your answer on the mod's page.".to_owned())
        }
        Ok((status, text)) => Err(board::server_says(&text)
            .filter(|_| status == 422)
            .unwrap_or_else(|| format!("The board did not take the answer ({status})."))),
        Err(_) => Err("The board could not be reached, so nothing was sent.".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_until_something_changed() {
        let asked =
            |answered: bool| json!({"version": "1", "build": "a", "at": 0, "answered": answered});
        assert!(is_due(&Value::Null, "1", "a", 0));
        // Answered: only another version, or another build after two weeks.
        assert!(!is_due(&asked(true), "1", "a", 90 * DAY));
        assert!(!is_due(&asked(true), "1", "b", 13 * DAY));
        assert!(is_due(&asked(true), "1", "b", 14 * DAY));
        assert!(is_due(&asked(true), "2", "a", 1));
        // Put off: a week.
        assert!(!is_due(&asked(false), "1", "b", 6 * DAY));
        assert!(is_due(&asked(false), "1", "a", 7 * DAY));
    }

    #[test]
    fn asks_about_listed_mods_only_while_sharing_is_on() {
        let root = std::env::temp_dir().join(format!("vl-votes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, text) in [
            (
                "cache/mods.json",
                r#"{"mods":[{"id":"vise","name":"VISE"},{"id":"trainer","name":"T"}]}"#,
            ),
            (
                "mods/installed.json",
                r#"[{"ModId":"vise","PortId":"darner"},{"ModId":"trainer","Name":"Trainer","PortId":"darner"},
                    {"ModId":"my-own-file","PortId":"darner"}]"#,
            ),
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let settings = |json: &str| Settings::parse(json).unwrap();
        let on = settings(r#"{"shareData":true}"#);
        let due_now = due(&root, &on, "darner", 5);
        assert_eq!(due_now.len(), 1);
        assert_eq!(due_now[0].name, "Trainer");
        assert!(due(&root, &settings("{}"), "darner", 5).is_empty());
        let off = settings(r#"{"shareData":true,"askAboutMods":false}"#);
        assert!(due(&root, &off, "darner", 5).is_empty());
        remember(&root, &on, "darner", &due_now, true, 5);
        assert!(due(&root, &on, "darner", 6).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}
