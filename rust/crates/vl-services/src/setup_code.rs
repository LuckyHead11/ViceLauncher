//! A short text that carries a port's options and mods to another player.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vl_core::count_text;
use vl_core::recipe::{FlagSpec, Recipe};
use vl_core::settings::Settings;

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::mods::{ModEntry, ModsSnapshot};
use crate::option_menu;
use crate::progress::Reporter;
use crate::store;

/// The preset that brings the options back from before the last code.
pub const BACKUP: &str = "Before the setup code";
const PREFIX: &str = "VICE1-";
/// No real setup comes near this.
const MOST_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub port: String,
    pub build: String,
    /// The option's name to "0", "1", or either with "=value" behind it.
    pub options: BTreeMap<String, String>,
    /// A mod's id, with "@native" or "@classic" when it is for one version of the port only.
    pub mods: Vec<String>,
    /// Options that are not named stay the port's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Made {
    pub code: String,
    pub options: usize,
    pub mods: usize,
    /// Options and mods that only make sense on this PC.
    pub left_out: usize,
}

/// What a code would change here.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub port: String,
    pub build: String,
    pub installed: bool,
    /// The options that end up different, and their value then.
    pub changes: Vec<(String, String)>,
    pub options: Map<String, Value>,
    /// Mods to add or switch on: id, name, version of the port.
    pub mods: Vec<(String, String, String)>,
    /// Options and mods this launcher does not know.
    pub unknown: usize,
}

/// A code comes from anywhere, so nothing that could name a file, a program or an address passes.
fn may_travel(key: &str, value: &str) -> bool {
    const LOCAL: [&str; 12] = [
        "DIR", "PATH", "FILE", "FOLDER", "HOME", "ROOT", "DLL", "DLLS", "EXE", "LOG", "MODS",
        "SAVE",
    ];
    let named = key
        .to_ascii_uppercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|part| LOCAL.contains(&part));
    let drive = value.as_bytes().get(1) == Some(&b':') && value.as_bytes()[0].is_ascii_alphabetic();
    !named
        && !drive
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || " .,:%+-_".contains(ch))
        && !value.contains("..")
}

fn owned_key(recipe: &Recipe) -> &str {
    recipe
        .extra
        .get("ownedEnv")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn text(options: &Map<String, Value>, key: &str) -> Option<String> {
    match options.get(key)? {
        Value::String(text) => Some(text.trim().to_owned()),
        Value::Bool(on) => Some(if *on { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn encode(setup: &Setup) -> Result<String, String> {
    let raw = serde_json::to_vec(setup).map_err(|error| error.to_string())?;
    let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let packed = packer
        .write_all(&raw)
        .and_then(|()| packer.finish())
        .map_err(|error| error.to_string())?;
    Ok(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(packed)))
}

/// Reads a code, also one with the words of a chat message around it.
pub fn read(message: &str) -> Result<Setup, String> {
    const BAD: &str = "This is not a whole setup code. Copy all of it, from VICE1- to the end.";
    let at = message.find(PREFIX).ok_or(BAD)?;
    let code: String = message[at + PREFIX.len()..]
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || "-_".contains(*ch))
        .collect();
    let packed = URL_SAFE_NO_PAD.decode(code).map_err(|_| BAD)?;
    let mut raw = Vec::new();
    flate2::read::DeflateDecoder::new(packed.as_slice())
        .take(MOST_BYTES)
        .read_to_end(&mut raw)
        .map_err(|_| BAD)?;
    serde_json::from_slice::<Setup>(&raw)
        .ok()
        .filter(|setup| !setup.port.trim().is_empty())
        .ok_or_else(|| BAD.to_owned())
}

fn collect_options(
    recipe: &Recipe,
    flags: &[FlagSpec],
    options: &Map<String, Value>,
) -> (BTreeMap<String, String>, usize) {
    let mut out = BTreeMap::new();
    let mut left_out = 0;
    for flag in flags {
        let key = flag.key.trim();
        let Some(on) = text(options, key) else {
            continue;
        };
        let value = text(options, &format!("{key}:value")).unwrap_or_default();
        if key.eq_ignore_ascii_case(owned_key(recipe)) || !may_travel(key, &value) {
            left_out += 1;
            continue;
        }
        let on = if on == "1" { "1" } else { "0" };
        out.insert(
            key.to_owned(),
            if value.is_empty() {
                on.to_owned()
            } else {
                format!("{on}={value}")
            },
        );
    }
    (out, left_out)
}

/// The code for a port as it is set up now.
pub fn make(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    assets: Option<&AssetLayout>,
    id: &str,
) -> Result<Made, String> {
    let recipe = store::recipe_for_id(catalog, id)
        .ok_or_else(|| format!("No recipe for port '{id}' in this build."))?;
    let flags = store::effective_flags(local_root, settings, id, &recipe);
    let saved = store::load_options(local_root, settings, id);
    let prefs = store::load_prefs(local_root, settings, id);
    let (options, mut left_out) = collect_options(&recipe, &flags, &saved);
    left_out += prefs.env.len() + usize::from(!prefs.args.trim().is_empty());
    let snapshot = ModsSnapshot::load(local_root, assets);
    let mut mods = Vec::new();
    for entry in snapshot
        .installed
        .iter()
        .filter(|entry| entry.port_id.eq_ignore_ascii_case(id) && (!entry.off || entry.waiting))
    {
        if known_mod(&snapshot, &entry.mod_id).is_none() {
            left_out += 1;
            continue;
        }
        mods.push(if entry.engine.is_empty() {
            entry.mod_id.clone()
        } else {
            format!("{}@{}", entry.mod_id, entry.engine)
        });
    }
    if options.is_empty() && mods.is_empty() {
        return Err(
            "There is nothing to share yet: this port has its standard options and no mods."
                .to_owned(),
        );
    }
    let setup = Setup {
        port: id.to_owned(),
        build: store::load_state(local_root, settings, id)
            .get("installedRef")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        options,
        mods,
        exact: saved.contains_key(crate::install::EXACT_KEY),
    };
    Ok(Made {
        code: encode(&setup)?,
        options: setup.options.len(),
        mods: setup.mods.len(),
        left_out,
    })
}

/// Only mods of the list can travel: a code never says where to download something.
fn known_mod<'a>(snapshot: &'a ModsSnapshot, id: &str) -> Option<&'a ModEntry> {
    snapshot.mods.iter().find(|entry| {
        entry.id.eq_ignore_ascii_case(id)
            && entry.installable
            && !snapshot
                .rules
                .get(&entry.id.to_lowercase())
                .is_some_and(|rule| rule.blocked)
    })
}

fn plan_options(
    recipe: &Recipe,
    flags: &[FlagSpec],
    now: &Map<String, Value>,
    setup: &Setup,
) -> (Map<String, Value>, Vec<(String, String)>, usize) {
    let mut wanted = Map::new();
    let mut unknown = 0;
    if setup.exact {
        wanted.insert(crate::install::EXACT_KEY.to_owned(), Value::from("1"));
    }
    for (key, state) in &setup.options {
        let (on, value) = state
            .split_once('=')
            .map_or((state.as_str(), ""), |(on, value)| (on, value.trim()));
        let known = flags.iter().any(|flag| flag.key.trim() == key)
            && !key.eq_ignore_ascii_case(owned_key(recipe))
            && may_travel(key, value)
            && matches!(on, "0" | "1");
        if !known {
            unknown += 1;
            continue;
        }
        wanted.insert(key.clone(), Value::from(on));
        if !value.is_empty() {
            wanted.insert(format!("{key}:value"), Value::from(value));
        }
    }
    // What belongs to this PC stays: folders, files, and the editions the player owns.
    for flag in flags {
        let key = flag.key.trim();
        let value_key = format!("{key}:value");
        let value = text(now, &value_key).unwrap_or_default();
        if key.eq_ignore_ascii_case(owned_key(recipe)) || !may_travel(key, &value) {
            for name in [key, value_key.as_str()] {
                if let Some(own) = now.get(name) {
                    wanted.insert(name.to_owned(), own.clone());
                }
            }
        }
    }
    let changes = flags
        .iter()
        .filter_map(|flag| {
            let then = option_menu::resolve_state(flag, &wanted);
            let shown = |(on, value): &(bool, Option<String>)| match value {
                _ if !on => "Off".to_owned(),
                Some(value) if !option_menu::is_toggle(flag) && !value.trim().is_empty() => {
                    option_menu::choice_label(flag, value)
                }
                _ => "On".to_owned(),
            };
            let (before, after) = (shown(&option_menu::resolve_state(flag, now)), shown(&then));
            (before != after).then(|| (flag.label.trim().to_owned(), after))
        })
        .collect();
    (wanted, changes, unknown)
}

pub fn plan(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    assets: Option<&AssetLayout>,
    setup: &Setup,
) -> Result<Plan, String> {
    let port = catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(setup.port.trim()))
        .map(|runner| runner.id.clone())
        .ok_or("This code is for a port your launcher does not know. Update ViceLauncher first.")?;
    let recipe = store::recipe_for_id(catalog, &port)
        .ok_or_else(|| format!("No recipe for port '{port}' in this build."))?;
    let flags = store::effective_flags(local_root, settings, &port, &recipe);
    let now = store::load_options(local_root, settings, &port);
    let (options, changes, mut unknown) = plan_options(&recipe, &flags, &now, setup);
    let snapshot = ModsSnapshot::load(local_root, assets);
    let mut mods = Vec::new();
    for wanted in &setup.mods {
        let (id, engine) = wanted.split_once('@').unwrap_or((wanted, ""));
        let engine = if matches!(engine, "native" | "classic") {
            engine
        } else {
            ""
        };
        let Some(entry) = known_mod(&snapshot, id) else {
            unknown += 1;
            continue;
        };
        let there = snapshot.installed.iter().any(|have| {
            have.port_id.eq_ignore_ascii_case(&port)
                && have.mod_id.eq_ignore_ascii_case(id)
                && (!have.off || have.waiting)
        });
        if !there {
            mods.push((entry.id.clone(), entry.name.clone(), engine.to_owned()));
        }
    }
    Ok(Plan {
        installed: crate::install::is_installed(local_root, settings, &port),
        port,
        build: setup
            .build
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || ".-_+ ".contains(*ch))
            .take(40)
            .collect(),
        changes,
        options,
        mods,
        unknown,
    })
}

/// Sets the options and adds the mods. Mods the player has besides stay as they are.
pub fn apply(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    plan: &Plan,
    progress: &Reporter,
) -> Result<String, String> {
    if crate::install::is_running(&plan.port) {
        return Err("Close the port first.".to_owned());
    }
    if !plan.changes.is_empty() {
        crate::option_sync::replace_options(
            local_root,
            settings,
            &plan.port,
            BACKUP,
            &plan.options,
        )?;
    }
    let installed = ModsSnapshot::load(local_root, assets).installed;
    let mut failed = Vec::new();
    for (id, name, engine) in &plan.mods {
        let there = installed.iter().any(|have| {
            have.port_id.eq_ignore_ascii_case(&plan.port) && have.mod_id.eq_ignore_ascii_case(id)
        });
        let done = if there {
            crate::mods_actions::set_enabled(local_root, settings, &plan.port, id, true)
        } else {
            crate::mods_actions::install(
                local_root, settings, assets, &plan.port, id, engine, progress,
            )
        };
        if let Err(error) = done {
            failed.push(format!("{name}: {error}"));
        }
    }
    if failed.is_empty() {
        Ok("The setup is in place.".to_owned())
    } else {
        Err(format!(
            "The options are set, but {} could not be added.\n\n{}",
            count_text(failed.len(), "mod"),
            failed.join("\n")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flags() -> Vec<FlagSpec> {
        serde_json::from_value(json!([
            {"key": "LARP_RESOLUTION", "label": "Resolution", "kind": "Env", "value": "1920x1080"},
            {"key": "LARP_HDR", "label": "HDR", "kind": "Env", "value": "1"},
            {"key": "LARP_MFG_UNLOCKER_DLL", "label": "File", "kind": "Env"},
            {"key": "LARP_OWNED", "label": "Editions", "kind": "Env"}
        ]))
        .unwrap()
    }

    fn recipe() -> Recipe {
        serde_json::from_value(json!({"id": "x", "ownedEnv": "LARP_OWNED"})).unwrap()
    }

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn a_setup_reaches_the_other_player() {
        let mine = map(json!({
            "LARP_RESOLUTION": "1", "LARP_RESOLUTION:value": "2560x1440",
            "LARP_MFG_UNLOCKER_DLL": "1", "LARP_MFG_UNLOCKER_DLL:value": "C:\\Users\\me\\x.dll",
            "LARP_OWNED": "1", "LARP_OWNED:value": "9PN4LLBR8RCH"
        }));
        let (options, left_out) = collect_options(&recipe(), &flags(), &mine);
        assert_eq!(left_out, 2, "{options:?}");
        let setup = Setup {
            port: "x".into(),
            options,
            mods: vec!["kerosene@classic".into()],
            ..Setup::default()
        };
        let code = encode(&setup).unwrap();
        assert!(code.starts_with(PREFIX) && !code.contains("me"), "{code}");
        assert_eq!(read(&format!("try this: `{code}` :)")).unwrap(), setup);
        assert!(read(&code[..code.len() - 6]).is_err());
        assert!(read("hello").is_err());

        let theirs = map(json!({
            "LARP_HDR": "1", "LARP_OWNED": "1", "LARP_OWNED:value": "9PLVSSH8849X"
        }));
        let (then, changes, unknown) = plan_options(&recipe(), &flags(), &theirs, &setup);
        assert_eq!(unknown, 0);
        assert_eq!(then["LARP_RESOLUTION:value"], "2560x1440");
        assert_eq!(then["LARP_OWNED:value"], "9PLVSSH8849X");
        assert!(!then.contains_key("LARP_HDR"));
        assert_eq!(changes.len(), 2, "{changes:?}");
    }

    #[test]
    fn a_code_cannot_bring_files_or_unknown_options() {
        let mut setup = Setup {
            port: "x".into(),
            ..Setup::default()
        };
        for (key, state) in [
            ("LARP_MFG_UNLOCKER_DLL", "1=evil.dll"),
            ("LARP_RESOLUTION", "1=\\\\evil\\share"),
            ("LARP_HDR", "1=1\" --run calc"),
            ("PATH", "1=x"),
            ("LARP_OWNED", "1=9PN4LLBR8RCH"),
        ] {
            setup.options.insert(key.into(), state.into());
        }
        let (then, _, unknown) = plan_options(&recipe(), &flags(), &Map::new(), &setup);
        assert_eq!((then.len(), unknown), (0, 5), "{then:?}");
        assert!(may_travel("X", "16:9") && !may_travel("X", "C:evil"));
    }
}
