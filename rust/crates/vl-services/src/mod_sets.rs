//! Named sets of mods a player can swap between, and finding the mod behind a crash.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vl_core::count_text;

use serde::{Deserialize, Serialize};
use vl_core::settings::Settings;

use crate::mods_actions::{self, off_dir};
use crate::progress::Reporter;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModSet {
    pub port: String,
    pub name: String,
    /// The mods that are on in this set; every other mod of the port is off.
    pub on: Vec<String>,
}

fn sets_path(local_root: &Path) -> PathBuf {
    local_root.join("mods").join("sets.json")
}

/// Every saved set, of all ports.
pub fn load(local_root: &Path) -> Result<Vec<ModSet>, String> {
    let path = sets_path(local_root);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn store(local_root: &Path, sets: &[ModSet]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(sets).map_err(|error| error.to_string())?;
    crate::store::atomic_write(&sets_path(local_root), text.as_bytes())
        .map_err(|error| error.to_string())
}

fn same(set: &ModSet, port_id: &str, name: &str) -> bool {
    set.port.eq_ignore_ascii_case(port_id) && set.name.to_lowercase() == name.trim().to_lowercase()
}

/// The port's mods as (id, is it on).
fn mods_of(local_root: &Path, port_id: &str) -> Result<Vec<(String, bool)>, String> {
    mods_actions::switched_on(local_root, port_id)
}

/// Saves the mods that are on now under a name. A set with that name is replaced.
pub fn save(local_root: &Path, port_id: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the set a name.".to_owned());
    }
    let on: Vec<String> = mods_of(local_root, port_id)?
        .into_iter()
        .filter_map(|(id, on)| on.then_some(id))
        .collect();
    let mut sets = load(local_root)?;
    let entry = ModSet {
        port: port_id.to_owned(),
        name: name.to_owned(),
        on,
    };
    match sets.iter_mut().find(|set| same(set, port_id, name)) {
        Some(set) => *set = entry,
        None => sets.push(entry),
    }
    store(local_root, &sets)?;
    Ok(format!("Saved the set {name}"))
}

pub fn delete(local_root: &Path, port_id: &str, name: &str) -> Result<String, String> {
    let mut sets = load(local_root)?;
    sets.retain(|set| !same(set, port_id, name));
    store(local_root, &sets)?;
    Ok(format!("Deleted the set {}. Its mods stay.", name.trim()))
}

/// Whether the port's mods are on and off exactly as the set says.
pub fn is_current<'a>(set: &ModSet, mods: impl Iterator<Item = (&'a str, bool)>) -> bool {
    let wanted: HashSet<String> = set.on.iter().map(|id| id.to_lowercase()).collect();
    let mut found = 0;
    for (id, on) in mods {
        if on != wanted.contains(&id.to_lowercase()) {
            return false;
        }
        found += usize::from(on);
    }
    found == wanted.len()
}

/// Switches a port to exactly these mods. When one switch fails, the earlier ones are undone.
pub fn apply(
    local_root: &Path,
    settings: &Settings,
    set: &ModSet,
    progress: &Reporter,
) -> Result<String, String> {
    let wanted: HashSet<String> = set.on.iter().map(|id| id.to_lowercase()).collect();
    let mods = mods_of(local_root, &set.port)?;
    let missing = wanted.len()
        - mods
            .iter()
            .filter(|(id, _)| wanted.contains(&id.to_lowercase()))
            .count();
    let mut changes: Vec<(String, bool)> = mods
        .into_iter()
        .filter_map(|(id, on)| {
            let want = wanted.contains(&id.to_lowercase());
            (want != on).then_some((id, want))
        })
        .collect();
    // Off first, so two mods that bring the same file can trade places.
    changes.sort_by_key(|(_, on)| *on);
    let switch =
        |id: &str, on: bool| mods_actions::set_enabled(local_root, settings, &set.port, id, on);
    for (index, (id, on)) in changes.iter().enumerate() {
        progress.progress(
            Some(index as f64 * 100.0 / changes.len() as f64),
            format!("Switching mod {} of {}", index + 1, changes.len()),
        );
        if let Err(error) = switch(id, *on) {
            let stuck = changes[..index]
                .iter()
                .rev()
                .filter(|(id, on)| switch(id, !on).is_err())
                .count();
            return Err(if stuck == 0 {
                format!("{error} Your mods are as they were.")
            } else {
                format!(
                    "{error} {} could not be switched back; check Installed under Mods.",
                    count_text(stuck, "mod")
                )
            });
        }
    }
    let mut text = format!("{} is on", set.name);
    if missing > 0 {
        text.push_str(&format!(
            ". {} no longer on this port",
            count_text(missing, "mod")
        ));
    }
    Ok(text)
}

// ------------------------------------------------------------------------------ behind a crash

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspect {
    pub mod_id: String,
    pub name: String,
    /// The line of the port's output that names it.
    pub line: String,
}

/// File names that many mods share, so they say nothing about which one it was.
const COMMON: [&str; 14] = [
    "main.lua",
    "init.lua",
    "main.luau",
    "init.luau",
    "config.lua",
    "config.ini",
    "config.json",
    "settings.ini",
    "settings.json",
    "manifest.json",
    "mod.json",
    "readme.txt",
    "readme.md",
    "license.txt",
];

const TROUBLE: [&str; 14] = [
    "error",
    "fail",
    "exception",
    "crash",
    "panic",
    "fault",
    "violation",
    "unhandled",
    "traceback",
    "cannot",
    "could not",
    "abort",
    "corrupt",
    "+0x",
];

/// Whether `word` stands on its own in `line`; both are lowercase.
fn names(line: &str, word: &str) -> bool {
    let part = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '-');
    line.match_indices(word).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(part)
            && !line[at + word.len()..].chars().next().is_some_and(part)
    })
}

/// The switched-on mod that the port's last output blames. A mod counts when a line about an
/// error names it or one of its files, or when it is in the very last lines before the end.
pub fn suspect(local_root: &Path, port_id: &str, output: &str) -> Option<Suspect> {
    let mods: Vec<(String, String, Vec<String>)> =
        mods_actions::installed_files(local_root, port_id)
            .ok()?
            .into_iter()
            .filter(|(id, _, _)| !off_dir(local_root, port_id, id).is_dir())
            .collect();
    let mut words: HashMap<String, HashSet<usize>> = HashMap::new();
    for (index, (id, name, files)) in mods.iter().enumerate() {
        let files = files.iter().filter_map(|file| {
            let base = file.rsplit(['/', '\\']).next()?.to_lowercase();
            (base.contains('.') && base.len() >= 6 && !COMMON.contains(&base.as_str()))
                .then_some(base)
        });
        // Short or plain names ("Map", "Trainer") would match ordinary log lines.
        let titles = [id, name]
            .into_iter()
            .map(|title| title.trim().to_lowercase())
            .filter(|title| title.chars().count() >= 8);
        for word in files.chain(titles) {
            words.entry(word).or_default().insert(index);
        }
    }
    let text = crate::failure::strip(output);
    let lines: Vec<&str> = text
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(400)
        .collect();
    for (back, line) in lines.iter().enumerate() {
        let low = line.to_lowercase();
        if back >= 3 && !TROUBLE.iter().any(|word| low.contains(word)) {
            continue;
        }
        let hits: HashSet<usize> = words
            .iter()
            .filter(|(word, owners)| owners.len() == 1 && names(&low, word))
            .flat_map(|(_, owners)| owners.iter().copied())
            .collect();
        if hits.len() == 1
            && let Some((id, name, _)) = hits.iter().next().and_then(|index| mods.get(*index))
        {
            let mut short: String = line.chars().take(200).collect();
            if line.chars().count() > 200 {
                short.push('\u{2026}');
            }
            return Some(Suspect {
                mod_id: id.clone(),
                name: if name.trim().is_empty() {
                    id.clone()
                } else {
                    name.clone()
                },
                line: short,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "vl-modsets-{tag}-{}-{}",
            std::process::id(),
            crate::store::now_unix()
        ));
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("ports/cnf/app/bin/larp.exe", "exe");
        write("ports/cnf/app/mods/traffic.asi", "t");
        write("ports/cnf/app/mods/night_sky.dll", "n");
        write("ports/cnf/app/mods/config.ini", "c");
        write(
            "mods/installed.json",
            r#"[
              {"ModId":"traffic","Name":"Traffic","PortId":"cnf","LayoutVersion":2,"FileMap":{"mods":["traffic.asi","config.ini"]}},
              {"ModId":"night-sky","Name":"Night Sky Deluxe","PortId":"cnf","LayoutVersion":2,"FileMap":{"mods":["night_sky.dll"]}}
            ]"#,
        );
        root
    }

    fn on(root: &Path) -> Vec<String> {
        mods_of(root, "cnf")
            .unwrap()
            .into_iter()
            .filter_map(|(id, on)| on.then_some(id))
            .collect()
    }

    #[test]
    fn a_set_brings_back_the_mods_it_was_saved_with() {
        let root = setup("swap");
        let settings = Settings::empty();
        let (tx, _rx) = std::sync::mpsc::channel();
        let progress = Reporter::new(tx, "t".to_owned(), None);
        save(&root, "cnf", "Everything").unwrap();
        mods_actions::set_enabled(&root, &settings, "cnf", "traffic", false).unwrap();
        save(&root, "cnf", " Quiet ").unwrap();
        let sets = load(&root).unwrap();
        assert_eq!(sets[1].name, "Quiet");
        assert_eq!(sets[1].on, ["night-sky"]);
        assert!(is_current(
            &sets[1],
            [("traffic", false), ("night-sky", true)].into_iter()
        ));
        assert!(!is_current(
            &sets[0],
            [("traffic", false), ("night-sky", true)].into_iter()
        ));

        apply(&root, &settings, &sets[0], &progress).unwrap();
        assert_eq!(on(&root), ["traffic", "night-sky"]);
        apply(&root, &settings, &sets[1], &progress).unwrap();
        assert_eq!(on(&root), ["night-sky"]);

        // The same name replaces the set; deleting it leaves the mods alone.
        save(&root, "cnf", "everything").unwrap();
        assert_eq!(load(&root).unwrap().len(), 2);
        delete(&root, "cnf", "QUIET").unwrap();
        assert_eq!(load(&root).unwrap().len(), 1);
        assert_eq!(on(&root), ["night-sky"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_swap_puts_the_mods_back() {
        let root = setup("undo");
        let settings = Settings::empty();
        let (tx, _rx) = std::sync::mpsc::channel();
        let progress = Reporter::new(tx, "t".to_owned(), None);
        mods_actions::set_enabled(&root, &settings, "cnf", "night-sky", false).unwrap();
        // Another file took its place, so it cannot be switched on again.
        fs::write(root.join("ports/cnf/app/mods/night_sky.dll"), "other").unwrap();
        let set = ModSet {
            port: "cnf".to_owned(),
            name: "Night".to_owned(),
            on: vec!["night-sky".to_owned()],
        };
        let error = apply(&root, &settings, &set, &progress).unwrap_err();
        assert!(error.contains("as they were"), "{error}");
        assert_eq!(on(&root), ["traffic"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_crash_output_names_the_mod() {
        let root = setup("blame");
        let who = |output: &str| suspect(&root, "cnf", output).map(|hit| hit.mod_id);
        let quiet = "\nshutting down\nbye\nend\n";
        assert_eq!(
            who("loaded traffic.asi\nException in night_sky.dll+0x1f2\nend").as_deref(),
            Some("night-sky")
        );
        assert_eq!(
            who(&format!("error: Night Sky Deluxe stopped{quiet}")).as_deref(),
            Some("night-sky")
        );
        // Being loaded is not a crime, and neither is a file name many mods share.
        assert_eq!(who(&format!("loaded traffic.asi{quiet}")), None);
        assert_eq!(who(&format!("error in config.ini{quiet}")), None);
        assert_eq!(who(&format!("error: traffic is heavy{quiet}")), None);
        // The last thing the port did before it ended.
        assert_eq!(
            who("starting\nloading traffic.asi").as_deref(),
            Some("traffic")
        );
        // A mod that is off had nothing to do with it.
        mods_actions::set_enabled(&root, &Settings::empty(), "cnf", "traffic", false).unwrap();
        assert_eq!(who("starting\nloading traffic.asi"), None);
        let _ = fs::remove_dir_all(root);
    }
}
