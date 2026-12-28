//! Ports the player already has: the launcher starts them where they are, without a second copy
//! of the port and without links to the game files.

use crate::catalog::Catalog;
use crate::install;
use crate::store::{self, OwnCopy};
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vl_core::recipe::Recipe;
use vl_core::settings::Settings;

/// The state of the copy ViceLauncher installed itself, set aside while the player's is used.
const OWN_STATE: &str = "state.launcher.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub port_id: String,
    pub name: String,
    pub folder: PathBuf,
}

/// The port's program below its folder, and whether that folder is the game's.
fn program_of(recipe: &Recipe) -> Option<(bool, String)> {
    let program = recipe
        .extra
        .get("program")
        .and_then(Value::as_str)
        .unwrap_or(&recipe.run.exe)
        .trim()
        .replace('\\', "/");
    if !program.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    match program.split_once('/') {
        Some(("app", rest)) => Some((false, rest.to_owned())),
        Some(("game", rest)) => Some((true, rest.to_owned())),
        _ => None,
    }
}

/// True for a port that can run from a folder the player picks.
pub fn supported(recipe: &Recipe) -> bool {
    program_of(recipe).is_some()
}

/// True when a new version is only a file or an archive, which can go into the player's folder.
/// What is built from source stays the player's own work.
pub fn can_update(recipe: &Recipe) -> bool {
    matches!(recipe.source.kind.trim(), "release" | "url")
        && !matches!(recipe.prep.kind.trim(), "cargo" | "setup-cmd")
}

/// The port's folder, when `file` is its program.
fn root_of(file: &Path, program: &str) -> Option<PathBuf> {
    let mut at = file;
    for part in program.split('/').rev() {
        let name = at.file_name()?.to_str()?.to_lowercase();
        if !crate::updater::glob_match(&name, &part.to_lowercase()) {
            return None;
        }
        at = at.parent()?;
    }
    Some(at.to_path_buf())
}

/// Visits the files below `roots`, the nearest first, until `visit` returns false.
fn walk(
    roots: Vec<PathBuf>,
    depth: usize,
    skip: impl Fn(&Path) -> bool,
    mut visit: impl FnMut(&Path) -> bool,
) {
    let mut seen = HashSet::new();
    let mut queue: VecDeque<(PathBuf, usize)> = roots.into_iter().map(|root| (root, 0)).collect();
    while let Some((dir, level)) = queue.pop_front() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if level < depth && !skip(&path) {
                    queue.push_back((path, level + 1));
                }
            } else if !visit(&path) {
                return;
            }
        }
    }
}

/// The port inside a folder the player picked: its folder and its program.
pub(crate) fn find_in(folder: &Path, recipe: &Recipe) -> Option<(PathBuf, PathBuf)> {
    let (_, program) = program_of(recipe)?;
    let mut found = None;
    walk(
        vec![folder.to_path_buf()],
        3,
        |_| false,
        |file| {
            found = root_of(file, &program).map(|root| (root, file.to_path_buf()));
            found.is_none()
        },
    );
    // A build someone else made comes without its source folders around it. Only a port that is
    // started directly can run like that.
    found.or_else(|| {
        let name = program.strip_prefix("target/release/")?;
        let file = folder.join(name);
        (recipe.run.exe.to_ascii_lowercase().ends_with(".exe") && file.is_file())
            .then(|| (folder.to_path_buf(), file))
    })
}

fn clean(path: &Path) -> PathBuf {
    // `C:\` has to keep its separator.
    let text = path.to_string_lossy();
    let short = text.trim_end_matches(['/', '\\']);
    if short.is_empty() || short.ends_with(':') {
        path.to_path_buf()
    } else {
        PathBuf::from(short)
    }
}

fn inside(path: &Path, parent: &Path) -> bool {
    let lower = |path: &Path| {
        let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if cfg!(windows) {
            PathBuf::from(real.to_string_lossy().to_lowercase())
        } else {
            real
        }
    };
    lower(path).starts_with(lower(parent))
}

/// Makes a port run from `picked`. Returns the new settings and whether the port is there already;
/// if not, the next install puts it there.
pub fn use_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    picked: &Path,
) -> Result<(Settings, bool), String> {
    let id = port_id.trim();
    let (in_game, program) = program_of(recipe)
        .ok_or_else(|| "This port can only run from ViceLauncher's own folder.".to_owned())?;
    if install::is_running_anywhere(local_root, settings, id) || install::is_installing(id) {
        return Err("Stop the port, or wait for its install to finish, first.".to_owned());
    }
    let picked = clean(picked);
    if !picked.is_dir() {
        return Err("That folder does not exist.".to_owned());
    }
    let workspace = crate::ports::workspace_path(local_root, settings);
    let refused = |folder: &Path| {
        if folder.parent().is_none() {
            Some("Pick the folder the port is in, not the whole drive.".to_owned())
        } else if inside(folder, &workspace) || inside(folder, local_root) {
            Some(
                "That folder belongs to ViceLauncher. Pick one where you put the port yourself."
                    .to_owned(),
            )
        } else {
            None
        }
    };
    if let Some(reason) = refused(&picked) {
        return Err(reason);
    }
    let found = find_in(&picked, recipe);
    let name = program.rsplit('/').next().unwrap_or(&program);
    let (folder, file) = match &found {
        Some((folder, file)) => (folder.clone(), file.clone()),
        None => {
            let room = if in_game {
                install::holds_game(&picked)
            } else {
                fs::read_dir(&picked).is_ok_and(|mut entries| entries.next().is_none())
            };
            if !room || !can_update(recipe) {
                return Err(if in_game && can_update(recipe) {
                    format!(
                        "{name} is not in that folder, and it is not a game folder to put it in. Nothing was changed."
                    )
                } else if can_update(recipe) {
                    format!(
                        "{name} is not in that folder. Pick the folder it is in, or an empty one to install the port there. Nothing was changed."
                    )
                } else {
                    format!("{name} is not in that folder. Nothing was changed.")
                });
            }
            (picked.clone(), picked.join(&program))
        }
    };
    if let Some(reason) = refused(&folder) {
        return Err(reason);
    }
    // The name of the program can change with each version.
    let file = if program.contains('*') {
        folder.join(&program)
    } else {
        file
    };

    // The state of the launcher's own install waits until the player goes back to it.
    let had_own = store::load_state(local_root, settings, id)["refKind"] == "own";
    let state = store::state_path(local_root, settings, id);
    if !had_own && launcher_copy(local_root, settings, id) && state.is_file() {
        fs::copy(&state, state.with_file_name(OWN_STATE))
            .map_err(|error| format!("{}: {error}", state.display()))?;
    }
    let settings = store::update_settings(local_root, |settings| {
        let mut all = settings
            .raw("portFolders")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        all.retain(|key, _| !key.eq_ignore_ascii_case(id));
        all.insert(
            id.to_owned(),
            json!({
                "folder": folder.to_string_lossy(),
                "program": file.to_string_lossy(),
                "in": if in_game { "game" } else { "app" },
            }),
        );
        settings.set("portFolders", Value::Object(all));
    })
    .map_err(|error| error.to_string())?;
    write_state(local_root, &settings, id, recipe, found.is_some())?;
    Ok((settings, found.is_some()))
}

fn write_state(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    ready: bool,
) -> Result<(), String> {
    let own = store::own_copy(settings, id).ok_or("no folder is set for this port")?;
    store::ensure_port_dirs(local_root, settings, id);
    let exe = if ready {
        install::own_copy_program(local_root, settings, id, recipe, &own)
    } else {
        Value::Null
    };
    let phase = if ready { "Ready" } else { "NotInstalled" };
    let at = if ready {
        json!(store::now_iso())
    } else {
        Value::Null
    };
    store::update_state(
        local_root,
        settings,
        id,
        &[
            ("phase", json!(phase)),
            ("exe", exe),
            ("workDir", Value::Null),
            ("installedAt", at),
            (
                "installedRef",
                ready
                    .then(|| noted_version(&own))
                    .flatten()
                    .map_or(Value::Null, Value::String),
            ),
            ("refKind", json!("own")),
            ("lastError", Value::Null),
            ("gameRoot", Value::Null),
            ("snapshot", json!([])),
            ("scannedUtc", Value::Null),
            ("scanNote", Value::Null),
            ("shadersPreparedFor", Value::Null),
        ],
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

/// The file in which Americas Launcher keeps the version of a port it installed, and that version.
/// Each of its installers has its own file.
fn version_note(own: &OwnCopy) -> Option<(PathBuf, String)> {
    let program = own.program.file_name()?.to_str()?;
    [
        ".al-release.txt",
        ".launcher-source",
        "installed-version.txt",
    ]
    .into_iter()
    .find_map(|name| {
        let path = own.folder.join(name);
        let note = fs::read_to_string(&path).ok()?;
        let line = |key: &str| {
            note.lines()
                .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))
                .map(str::trim)
        };
        let tag = if name == "installed-version.txt" {
            note.lines().map(str::trim).find(|line| !line.is_empty())
        } else {
            line("tag")
        };
        let ours = line("exe").is_none_or(|exe| exe.eq_ignore_ascii_case(program))
            && (name != ".al-release.txt" || line("exe").is_some());
        let tag = tag.filter(|tag| ours && !tag.is_empty() && tag.len() <= 80)?;
        Some((path, tag.to_owned()))
    })
}

fn noted_version(own: &OwnCopy) -> Option<String> {
    version_note(own).map(|(_, tag)| tag)
}

/// Tells Americas Launcher which version ViceLauncher put into a folder both use.
pub(crate) fn note_version(own: &OwnCopy, version: &str) {
    let Some((path, old)) = version_note(own) else {
        return;
    };
    // Some of its files leave out the "v".
    let new = if old.starts_with(|c: char| c.is_ascii_digit()) {
        version.trim_start_matches('v')
    } else {
        version
    };
    if version.starts_with("board:") || crate::updater::same_release_tag(&old, new) {
        return;
    }
    if let Ok(note) = fs::read_to_string(&path) {
        let _ = fs::write(&path, note.replacen(&old, new, 1));
    }
}

/// Takes over the versions of ports that Americas Launcher updated since.
pub(crate) fn read_versions(local_root: &Path, settings: &Settings) {
    let ids = settings
        .raw("portFolders")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|all| all.keys());
    for id in ids {
        let Some((path, tag)) = store::own_copy(settings, id).and_then(|own| version_note(&own))
        else {
            continue;
        };
        let state = store::load_state(local_root, settings, id);
        let known = state["installedRef"].as_str().unwrap_or_default();
        let since = state["installedAt"]
            .as_str()
            .and_then(store::parse_iso_unix);
        let Some(since) = since.filter(|_| !crate::updater::same_release_tag(known, &tag)) else {
            continue;
        };
        let newer = fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .is_some_and(|at| at.as_secs() as i64 > since);
        if install::is_installing(id) || !(newer || known.is_empty()) {
            continue;
        }
        let mut changes = vec![("installedRef", json!(tag))];
        if newer {
            // Other files than the ones that were checked and prepared.
            changes.extend([
                ("installedAt", json!(store::now_iso())),
                ("scannedUtc", Value::Null),
                ("shadersPreparedFor", Value::Null),
            ]);
        }
        let _ = store::update_state(local_root, settings, id, &changes);
    }
}

/// True when files ViceLauncher installed for this port are in its ports folder.
pub fn launcher_copy(local_root: &Path, settings: &Settings, id: &str) -> bool {
    let port = store::port_dir(local_root, settings, id);
    ["app", "game"]
        .iter()
        .any(|leaf| fs::read_dir(port.join(leaf)).is_ok_and(|mut entries| entries.next().is_some()))
}

/// Deletes the copy ViceLauncher installed, after the player switched to their own. Its saves are
/// kept in the library first.
pub fn remove_launcher_copy(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
) -> Result<String, String> {
    let id = port_id.trim();
    if store::own_copy(settings, id).is_none() {
        return Err("This port uses that copy. Nothing was removed.".to_owned());
    }
    if install::is_running_anywhere(local_root, settings, id) || install::is_installing(id) {
        return Err("Stop the port, or wait for its install to finish, first.".to_owned());
    }
    // As it was before the switch, so the saves inside that copy are the ones found.
    let mut before = settings.clone();
    forget_in(&mut before, id);
    let keep = settings.integer("autoSaveKeep", 5).clamp(1, 50) as usize;
    crate::saves_ops::auto_backup(local_root, &before, catalog, id, "before uninstall", keep)
        .map_err(|error| {
            format!("Nothing was removed: the saves could not be backed up first ({error})")
        })?;
    let port = store::port_dir(local_root, settings, id);
    for leaf in ["app", "game"] {
        install::remove_path(&port.join(leaf))?;
    }
    let _ = fs::remove_file(port.join(OWN_STATE));
    Ok("ViceLauncher's own copy was removed. Your folder was not touched.".to_owned())
}

fn forget_in(settings: &mut Settings, id: &str) {
    let mut all = settings
        .raw("portFolders")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    all.retain(|key, _| !key.eq_ignore_ascii_case(id));
    settings.set("portFolders", Value::Object(all));
}

/// Stops using the player's folder, which stays as it is. A copy ViceLauncher installed earlier is
/// used again.
pub(crate) fn forget(local_root: &Path, settings: &Settings, id: &str) -> Result<String, String> {
    let port = store::port_dir(local_root, settings, id);
    let before = port.join(OWN_STATE);
    let back = before.is_file() && launcher_copy(local_root, settings, id);
    if back {
        fs::rename(&before, port.join("state.json"))
            .map_err(|error| format!("{}: {error}", port.display()))?;
    } else {
        install::remove_path(&port)?;
    }
    store::update_settings(local_root, |settings| forget_in(settings, id))
        .map_err(|error| error.to_string())?;
    Ok(if back {
        format!("{id} uses the copy ViceLauncher installed again. Your own folder was not touched.")
    } else {
        format!("{id} was taken out of ViceLauncher. Your own folder was not touched.")
    })
}

/// A new game folder can move the ports folder, and with it what was known about these ports.
pub fn restore(local_root: &Path, settings: &Settings, catalog: &Catalog) {
    let ids: Vec<String> = settings
        .raw("portFolders")
        .and_then(Value::as_object)
        .map(|all| all.keys().cloned().collect())
        .unwrap_or_default();
    for id in ids {
        if store::state_path(local_root, settings, &id).is_file() {
            continue;
        }
        if let (Some(own), Some(recipe)) = (
            store::own_copy(settings, &id),
            store::recipe_for_id(catalog, &id),
        ) {
            let ready = find_in(&own.folder, &recipe).is_some();
            let _ = write_state(local_root, settings, &id, &recipe, ready);
        }
    }
}

/// The release the player's copy came from, when its program is a file of that release itself.
pub(crate) fn version_of(
    own: &OwnCopy,
    releases: &[crate::updater::PortReleaseInfo],
) -> Option<String> {
    let name = own.program.file_name()?.to_str()?;
    let size = fs::metadata(&own.program).ok()?.len();
    releases
        .iter()
        .find(|release| {
            release.assets.iter().any(|asset| {
                asset.name.eq_ignore_ascii_case(name)
                    && asset.size == size
                    && asset.digest.as_deref().is_none_or(|digest| {
                        crate::updater::verify_digest(&own.program, digest).is_ok()
                    })
            })
        })
        .map(|release| release.tag.clone())
}

// shortcut: six folders deep and 90 seconds, raise them when ports are reported as not found.
const SCAN_DEPTH: usize = 6;
const SCAN_TIME: Duration = Duration::from_secs(90);

fn scan_roots(settings: &Settings) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(game) = settings.game_folder().map(store::expand_env) {
        let game = PathBuf::from(game.trim());
        roots.extend(game.parent().map(Path::to_path_buf));
        roots.push(game);
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        roots.extend(["Desktop", "Downloads", "Documents", "Games"].map(|name| home.join(name)));
        roots.push(home);
    }
    roots.push(vl_platform::data_home());
    for disk in sysinfo::Disks::new_with_refreshed_list().list() {
        let mount = disk.mount_point();
        // The rest of a Linux system disk holds no games.
        if cfg!(windows)
            || ["/mnt", "/media", "/run/media", "/home"]
                .iter()
                .any(|start| mount.starts_with(start))
        {
            roots.push(mount.to_path_buf());
        }
    }
    roots.retain(|root| root.is_dir());
    roots
}

fn not_worth_a_look(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return true;
    };
    let name = name.to_ascii_lowercase();
    let build_part = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|parent| parent.eq_ignore_ascii_case("target"))
        && name != "release";
    build_part
        || (name.starts_with('.') && name != ".local")
        || name.starts_with('$')
        || matches!(
            name.as_str(),
            "windows"
                | "windows.old"
                | "winsxs"
                | "system volume information"
                | "programdata"
                | "node_modules"
                | "packages"
                | "temp"
                | "tmp"
                | "microsoft"
                | "site-packages"
                | "__pycache__"
                | "deps"
                | "incremental"
                | "compatdata"
        )
}

/// Looks for ports the player put on this PC without ViceLauncher.
pub fn scan(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    ids: &[String],
    looking: impl FnMut(&str),
) -> Vec<Found> {
    scan_in(
        scan_roots(settings),
        local_root,
        settings,
        catalog,
        ids,
        looking,
    )
}

fn scan_in(
    roots: Vec<PathBuf>,
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    ids: &[String],
    mut looking: impl FnMut(&str),
) -> Vec<Found> {
    // Forks share program names. A name that says nothing about the port is left to the player.
    let mut known: Vec<(String, String)> = Vec::new();
    let recipes = catalog
        .runners
        .iter()
        .map(|runner| (&runner.id, &runner.recipe))
        .chain(catalog.recipes.iter().map(|recipe| (&recipe.id, recipe)));
    for (id, recipe) in recipes {
        if let Some((_, program)) = program_of(recipe)
            && !known
                .iter()
                .any(|(_, other)| other.eq_ignore_ascii_case(id))
        {
            known.push((program.to_lowercase(), id.clone()));
        }
    }
    let shared = |program: &str| known.iter().filter(|(other, _)| other == program).count() > 1;
    let workspace = crate::ports::workspace_path(local_root, settings);
    let started = Instant::now();
    let mut found: Vec<Found> = Vec::new();
    let mut files = 0usize;
    walk(
        roots,
        SCAN_DEPTH,
        |dir| not_worth_a_look(dir) || dir == workspace || dir == local_root,
        |file| {
            files += 1;
            if files.is_multiple_of(4000) {
                looking(&file.parent().unwrap_or(file).to_string_lossy());
            }
            if file
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            {
                // `target/release/vodka.exe` says more than `vodka.exe`.
                let best = known
                    .iter()
                    .filter_map(|(program, id)| Some((program, id, root_of(file, program)?)))
                    .max_by_key(|(program, _, _)| program.matches('/').count());
                if let Some((program, id, folder)) = best
                    && !shared(program)
                    && ids.iter().any(|wanted| wanted.eq_ignore_ascii_case(id))
                    && folder.parent().is_some()
                    && store::own_copy(settings, id).is_none_or(|own| own.folder != folder)
                    && !found
                        .iter()
                        .any(|item| item.port_id == *id && item.folder == folder)
                {
                    found.push(Found {
                        port_id: id.clone(),
                        name: port_name(catalog, id),
                        folder,
                    });
                }
            }
            started.elapsed() < SCAN_TIME
        },
    );
    found.sort_by(|a, b| (&a.name, &a.folder).cmp(&(&b.name, &b.folder)));
    found
}

fn port_name(catalog: &Catalog, id: &str) -> String {
    catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
        .map(|runner| runner.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(id: &str, exe: &str) -> Recipe {
        serde_json::from_value(json!({
            "id": id,
            "source": {"type": "release", "asset": "x", "dest": if exe.starts_with("game") { "game" } else { "app" }},
            "prep": {"type": "none"},
            "run": {"exe": exe, "args": "", "workingDir": ""},
        }))
        .unwrap()
    }

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn setup(name: &str) -> (Temp, PathBuf, PathBuf, Settings) {
        let root = std::env::temp_dir().join(format!("vl-own-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (local, game) = (root.join("local"), root.join("Game"));
        write(&game.join("game_scarlett_master.exe"));
        fs::create_dir_all(&local).unwrap();
        let settings = Settings::parse(
            &json!({"workspaceRoot": root.join("ports"), "gameFolder": game}).to_string(),
        )
        .unwrap();
        store::save_settings(&local, &settings).unwrap();
        (Temp(root), local, game, settings)
    }

    #[test]
    fn a_port_in_the_game_folder_is_used_there_and_left_alone_when_given_up() {
        let (_temp, local, game, settings) = setup("game");
        let darner = recipe("darner", "game\\darner.exe");
        // Not there yet: the next install goes into the game folder.
        let (pending, ready) = use_folder(&local, &settings, "darner", &darner, &game).unwrap();
        assert!(!ready);
        assert_eq!(store::game_dir(&local, &pending, "darner"), game);

        write(&game.join("darner.exe"));
        let (settings, ready) = use_folder(&local, &settings, "darner", &darner, &game).unwrap();
        assert!(ready);
        let state = store::load_state(&local, &settings, "darner");
        assert_eq!(state["phase"], "Ready");
        assert_eq!(
            state["exe"],
            json!(game.join("darner.exe").to_string_lossy())
        );
        // No second game folder.
        let port = store::port_dir(&local, &settings, "darner");
        assert!(!port.join("game").exists() && !port.join("app").exists());

        install::uninstall(&local, &settings, "darner").unwrap();
        assert!(game.join("darner.exe").is_file());
        assert!(game.join("game_scarlett_master.exe").is_file());
        assert!(!port.exists());
        assert!(store::own_copy(&store::load_settings(&local), "darner").is_none());
    }

    #[test]
    fn the_copy_the_launcher_installed_comes_back() {
        let (temp, local, _game, settings) = setup("back");
        let port = recipe("coroq", "app\\native\\coroq-engine.exe");
        let own = store::app_dir(&local, &settings, "coroq");
        write(&own.join("native/coroq-engine.exe"));
        store::update_state(
            &local,
            &settings,
            "coroq",
            &[("phase", json!("Ready")), ("installedRef", json!("v1"))],
        )
        .unwrap();
        let mine = temp.0.join("mine");
        write(&mine.join("native/coroq-engine.exe"));
        fs::write(
            mine.join(".al-release.txt"),
            "tag=v0.9\nexe=coroq-engine.exe\n",
        )
        .unwrap();
        // Any level of the port's folder can be picked.
        for picked in [temp.0.join("mine"), mine.join("native")] {
            let (now, ready) = use_folder(&local, &settings, "coroq", &port, &picked).unwrap();
            assert!(ready);
            assert_eq!(store::app_dir(&local, &now, "coroq"), mine);
            assert_eq!(
                store::load_state(&local, &now, "coroq")["installedRef"],
                "v0.9"
            );
        }
        // The other launcher updated it, then ViceLauncher did.
        let now = store::load_settings(&local);
        let version = || store::load_state(&local, &now, "coroq")["installedRef"].clone();
        fs::remove_file(mine.join(".al-release.txt")).unwrap();
        let note = mine.join("installed-version.txt");
        fs::write(&note, "0.9.1\n").unwrap();
        let set = |at: &str| {
            store::update_state(&local, &now, "coroq", &[("installedAt", json!(at))]).unwrap();
            read_versions(&local, &now);
        };
        set("2099-01-01T00:00:00Z");
        assert_eq!(version(), "v0.9");
        set("2020-01-01T00:00:00Z");
        assert_eq!(version(), "0.9.1");
        note_version(&store::own_copy(&now, "coroq").unwrap(), "v0.9.2");
        assert_eq!(fs::read_to_string(&note).unwrap(), "0.9.2\n");
        install::uninstall(&local, &now, "coroq").unwrap();
        let now = store::load_settings(&local);
        assert_eq!(store::app_dir(&local, &now, "coroq"), own);
        assert_eq!(
            store::load_state(&local, &now, "coroq")["installedRef"],
            "v1"
        );
        assert!(mine.join("native/coroq-engine.exe").is_file());

        // Switched again, and this time the other copy goes.
        let (now, _) = use_folder(&local, &now, "coroq", &port, &mine).unwrap();
        let catalog = Catalog {
            recipes: vec![port],
            runners: Vec::new(),
        };
        remove_launcher_copy(&local, &now, &catalog, "coroq").unwrap();
        assert!(!own.exists() && mine.join("native/coroq-engine.exe").is_file());
    }

    #[test]
    fn folders_without_the_port_are_refused() {
        let (temp, local, game, settings) = setup("refuse");
        let vodka = recipe("vodka", "app\\vodka.exe");
        assert!(use_folder(&local, &settings, "vodka", &vodka, &game).is_err());
        write(&temp.0.join("ports/vodka/app/vodka.exe"));
        assert!(
            use_folder(
                &local,
                &settings,
                "vodka",
                &vodka,
                &temp.0.join("ports/vodka/app")
            )
            .is_err()
        );
        let empty = temp.0.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(
            !use_folder(&local, &settings, "vodka", &vodka, &empty)
                .unwrap()
                .1
        );
        assert!(store::own_copy(&store::load_settings(&local), "vodka").is_some());
    }

    #[test]
    fn the_scan_names_only_ports_it_can_tell_apart() {
        let (temp, local, game, settings) = setup("scan");
        let catalog = Catalog {
            recipes: vec![
                recipe("darner", "game\\darner.exe"),
                recipe("vodka", "app\\vodka.exe"),
                recipe("vodka-rdna", "app\\target\\release\\vodka.exe"),
                recipe("a", "app\\bin\\larp.exe"),
                recipe("b", "app\\bin\\larp.exe"),
            ],
            runners: Vec::new(),
        };
        write(&game.join("darner.exe"));
        write(&temp.0.join("x/VODKA.exe"));
        write(&temp.0.join("y/target/release/vodka.exe"));
        write(&temp.0.join("z/bin/larp.exe"));
        write(&temp.0.join("ports/vodka/app/vodka.exe"));
        let ids: Vec<String> = catalog.recipes.iter().map(|r| r.id.clone()).collect();
        let found = scan_in(
            vec![temp.0.clone()],
            &local,
            &settings,
            &catalog,
            &ids,
            |_| {},
        );
        let found: Vec<_> = found
            .iter()
            .map(|f| (f.port_id.as_str(), f.folder.clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("darner", game),
                ("vodka", temp.0.join("x")),
                ("vodka-rdna", temp.0.join("y"))
            ]
        );
    }
}
