//! Keeps the version of a port that an update replaced, so a bad update can be undone without
//! downloading the old one again.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vl_core::recipe::Recipe;
use vl_core::settings::Settings;

use crate::catalog::Catalog;
use crate::install::{copy_newer, is_installing, is_running_anywhere, remove_path};
use crate::progress::Reporter;
use crate::store;

/// The kept version, in the port's folder.
pub(crate) const FOLDER: &str = "previous";
/// What an install sets aside until it has worked.
pub(crate) const STAGE: &str = "previous.new";
const FILE: &str = "previous.json";
/// The files the installed version brought, from the folder it was unpacked into.
const SHIPPED: &str = "shipped.json";
/// The version the player went back from; updating everything leaves such a port alone.
pub(crate) const LEFT: &str = "leftRef";
/// What `state.json` says about the installed version.
const STATE: [&str; 5] = ["installedRef", "refKind", "exe", "workDir", "installedAt"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Files and folders the update replaced or added, from the port's folder. One that is not
    /// here did not exist in the other version.
    entries: Vec<PathBuf>,
    /// The source, for a port that is a git checkout.
    commit: Option<String>,
    state: Map<String, Value>,
}

/// Collects what one install replaces.
#[derive(Debug)]
pub(crate) struct Keeper {
    port: PathBuf,
    kept: Kept,
}

impl Keeper {
    /// `None` for a port whose old version cannot be put back by moving files.
    pub(crate) fn new(port: PathBuf, recipe: &Recipe, state: &Value) -> Option<Self> {
        // Such a setup also builds outside the port's folder.
        if recipe.prep.kind.trim().eq_ignore_ascii_case("setup-cmd") {
            return None;
        }
        let state: Map<String, Value> = STATE
            .iter()
            .filter_map(|key| Some(((*key).to_owned(), state.get(key)?.clone())))
            .collect();
        state.get("installedRef")?.as_str()?;
        let _ = remove_path(&port.join(STAGE));
        Some(Self {
            port,
            kept: Kept {
                state,
                ..Kept::default()
            },
        })
    }

    /// Moves what is at `target` out of the way of the new version, if anything is.
    pub(crate) fn set_aside(&mut self, target: &Path) -> Result<(), String> {
        let entry = self.entry(target)?;
        if fs::symlink_metadata(target).is_ok() {
            rename(target, &self.port.join(STAGE).join(&entry))?;
        }
        self.add(entry);
        Ok(())
    }

    /// The old program was renamed to `aside` during the install, maybe within a folder that has
    /// been set aside since.
    pub(crate) fn keep_program(&mut self, aside: &Path, program: &Path) -> Result<(), String> {
        let stage = self.port.join(STAGE);
        let entry = self.entry(program)?;
        let moved = stage.join(self.entry(aside)?);
        if moved.is_file() {
            return rename(&moved, &stage.join(entry));
        }
        if aside.is_file() {
            rename(aside, &stage.join(&entry))?;
            self.add(entry);
        }
        Ok(())
    }

    /// For a port that is a git checkout: the commit, and copies of what was built from it.
    pub(crate) fn keep_checkout(&mut self, app: &Path) -> Result<(), String> {
        let commit = self.kept.state.get("installedRef").and_then(Value::as_str);
        let Some(commit) = commit.filter(|commit| is_commit(commit)).map(str::to_owned) else {
            return Ok(());
        };
        // The reference keeps git from clearing the commit away.
        if !git(app, &["update-ref", &reference(&commit), &commit]) {
            return Ok(());
        }
        self.kept.commit = Some(commit);
        self.keep_built(app)
    }

    /// Copies the finished programs of a cargo build. The build itself goes on in its folder.
    pub(crate) fn keep_built(&mut self, app: &Path) -> Result<(), String> {
        for profile in folders(&app.join("target")) {
            for file in fs::read_dir(&profile).into_iter().flatten().flatten() {
                let path = file.path();
                if !path.is_file() || is_build_note(&path) {
                    continue;
                }
                let entry = self.entry(&path)?;
                let copy = self.port.join(STAGE).join(&entry);
                make_parent(&copy)?;
                fs::copy(&path, &copy).map_err(|error| format!("{}: {error}", copy.display()))?;
                self.add(entry);
            }
        }
        Ok(())
    }

    /// The install did not work: puts back what it replaced.
    pub(crate) fn roll_back(self) -> Result<(), String> {
        let stage = self.port.join(STAGE);
        // Source that did not build stays, so that trying again goes on from there.
        if self.kept.commit.is_none() {
            swap(&self.port, &stage, &self.kept.entries)?;
        }
        remove_path(&stage)
    }

    /// The install worked: what it replaced is the version to go back to.
    pub(crate) fn finish(self, installed: &str) -> Result<(), String> {
        let stage = self.port.join(STAGE);
        let old = self.kept.state.get("installedRef").and_then(Value::as_str);
        let nothing = self.kept.entries.is_empty() && self.kept.commit.is_none();
        // The same version once more is a repair, and leaves the one before it alone.
        if old == Some(installed) || nothing {
            return if stage.exists() {
                remove_path(&stage)
            } else {
                Ok(())
            };
        }
        let folder = self.port.join(FOLDER);
        if folder.exists() {
            let older = read(&folder).and_then(|older| older.commit);
            if let Some(older) = older.filter(|older| Some(older) != self.kept.commit.as_ref()) {
                git(
                    &self.port.join("app"),
                    &["update-ref", "-d", &reference(&older)],
                );
            }
            remove_path(&folder)?;
        }
        fs::create_dir_all(&stage).map_err(|error| format!("{}: {error}", stage.display()))?;
        write(&stage, &self.kept)?;
        rename(&stage, &folder)
    }

    fn entry(&self, path: &Path) -> Result<PathBuf, String> {
        path.strip_prefix(&self.port)
            .map(Path::to_path_buf)
            .map_err(|_| format!("{} is not in the port's folder.", path.display()))
    }

    fn add(&mut self, entry: PathBuf) {
        if !self.kept.entries.contains(&entry) {
            self.kept.entries.push(entry);
        }
    }
}

/// Sets aside what the last version brought and this one does not, so that it is not loaded along
/// with the new files, and remembers what this one brought. Files of the player are in neither.
// shortcut: after going back a version, the list is still the newer one's, so files only the older
// one had stay at the next update. Keep the list with each version if that causes trouble.
pub(crate) fn clear_dropped(
    port: &Path,
    dest: &Path,
    placed: &[PathBuf],
    program: Option<&Path>,
    keeper: &mut Option<Keeper>,
) {
    let list = port.join(SHIPPED);
    if let Some(keeper) = keeper {
        let last: Vec<PathBuf> = store::read_json(&list)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        // Windows does not tell `A.dll` from `a.dll`.
        let name = |path: &Path| path.to_string_lossy().to_lowercase();
        let now: std::collections::HashSet<String> = placed.iter().map(|path| name(path)).collect();
        for path in last.iter().filter(|path| is_inside(path)) {
            let old = dest.join(path);
            if !now.contains(&name(path)) && Some(old.as_path()) != program && old.is_file() {
                // One that is in use stays, which is no reason to fail the update.
                let _ = keeper.set_aside(&old);
            }
        }
    }
    if let Ok(text) = serde_json::to_vec(placed) {
        let _ = store::atomic_write(&list, &text);
    }
}

/// The version an update of this port replaced, when it is still here.
pub(crate) fn kept_version(port: &Path) -> Option<String> {
    read(&port.join(FOLDER))?
        .state
        .get("installedRef")?
        .as_str()
        .map(str::to_owned)
}

/// True when the player went back from this version.
pub fn went_back_from(local_root: &Path, settings: &Settings, id: &str, version: &str) -> bool {
    store::load_state(local_root, settings, id)
        .get(LEFT)
        .and_then(Value::as_str)
        .is_some_and(|left| crate::updater::same_release_tag(left, version))
}

/// Swaps the installed version with the kept one, so going back can be undone the same way. The
/// saves stay the ones in use.
pub fn go_back(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    id: &str,
    progress: &Reporter,
) -> Result<String, String> {
    if is_running_anywhere(local_root, settings, id) {
        return Err("Stop the port first.".to_owned());
    }
    if is_installing(id) {
        return Err("Wait for the install to finish first.".to_owned());
    }
    if store::own_copy(settings, id).is_some() {
        return Err(
            "This is your own copy of the port, which the launcher does not change.".into(),
        );
    }
    let port = store::port_dir(local_root, settings, id);
    let folder = port.join(FOLDER);
    let mut kept = read(&folder).ok_or("The version before this one is not kept any more.")?;
    progress.progress(None, "Backing up the saves");
    let keep = settings.integer("autoSaveKeep", 5).max(0) as usize;
    crate::saves_ops::auto_backup(local_root, settings, catalog, id, "before update", keep)
        .map_err(|error| {
            format!("Nothing was changed: the saves could not be backed up first ({error})")
        })?;

    progress.progress(None, "Putting the other version in place");
    let app = store::app_dir(local_root, settings, id);
    let now = store::load_state(local_root, settings, id);
    let left = now
        .get("installedRef")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if let Some(commit) = &kept.commit {
        let there = is_commit(&left) && git(&app, &["update-ref", &reference(&left), &left]);
        if !there || !git(&app, &["reset", "--hard", "-q", commit]) {
            return Err("Nothing was changed: git could not go back to that version.".to_owned());
        }
    }
    let mods = crate::mods_actions::stash_port_files(local_root, settings, id);
    let swapped = swap(&port, &folder, &kept.entries);
    if swapped.is_err() && kept.commit.is_some() {
        git(&app, &["reset", "--hard", "-q", &left]);
    }
    if swapped.is_ok() {
        let saves = crate::saves_ops::save_dir(local_root, settings, catalog, id);
        if let Ok(inside) = saves.strip_prefix(&port)
            && folder.join(inside).is_dir()
        {
            // They were in a folder that changed places.
            if let Err(error) = copy_newer(&folder.join(inside), &saves) {
                progress.log(format!(
                    "The newest saves were not copied: {error}. Save manager has a backup."
                ));
            }
        }
    }
    crate::mods_actions::restore_port_files(local_root, settings, id, mods.as_deref());
    swapped?;

    let mut keys: Vec<(&str, Value)> = STATE
        .iter()
        .map(|key| (*key, kept.state.get(*key).cloned().unwrap_or(Value::Null)))
        .collect();
    keys.push((LEFT, Value::String(left.clone())));
    store::update_state(local_root, settings, id, &keys).map_err(|error| error.to_string())?;
    let back = kept
        .state
        .get("installedRef")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    kept.state = STATE
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), now.get(key)?.clone())))
        .collect();
    if kept.commit.is_some() {
        kept.commit = Some(left);
    }
    write(&folder, &kept)?;
    Ok(format!(
        "{} is in place again.",
        crate::updater::short(&back)
    ))
}

/// Lets each entry change places between the two folders. All of them do, or none.
fn swap(port: &Path, other: &Path, entries: &[PathBuf]) -> Result<(), String> {
    for (done, entry) in entries.iter().enumerate() {
        if let Err(error) = swap_one(port, other, entry) {
            for entry in entries[..done].iter().rev() {
                swap_one(port, other, entry)?;
            }
            return Err(format!("{error}. Close the port and try again."));
        }
    }
    Ok(())
}

fn swap_one(port: &Path, other: &Path, entry: &Path) -> Result<(), String> {
    let (here, there) = (port.join(entry), other.join(entry));
    let between = other.join("between");
    let exists = |path: &Path| fs::symlink_metadata(path).is_ok();
    let was_here = exists(&here);
    if was_here {
        rename(&here, &between)?;
    }
    if exists(&there)
        && let Err(error) = rename(&there, &here)
    {
        if was_here {
            rename(&between, &here)?;
        }
        return Err(error);
    }
    if was_here {
        rename(&between, &there)?;
    }
    Ok(())
}

fn rename(from: &Path, to: &Path) -> Result<(), String> {
    make_parent(to)?;
    fs::rename(from, to).map_err(|error| format!("{}: {error}", from.display()))
}

fn make_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(parent) => {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))
        }
        None => Ok(()),
    }
}

fn read(folder: &Path) -> Option<Kept> {
    let kept: Kept = serde_json::from_value(store::read_json(&folder.join(FILE))?).ok()?;
    // The file could have been changed by hand; nothing outside the port's folder is moved.
    let safe = kept.entries.iter().all(|entry| is_inside(entry))
        && kept.commit.as_deref().is_none_or(is_commit);
    safe.then_some(kept)
}

fn is_inside(entry: &Path) -> bool {
    entry
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
}

fn write(folder: &Path, kept: &Kept) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(kept).map_err(|error| error.to_string())?;
    store::atomic_write(&folder.join(FILE), &text).map_err(|error| error.to_string())
}

fn folders(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// Files cargo leaves beside the program that nothing needs to run.
fn is_build_note(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with('.')
        || ["d", "pdb", "rlib", "lib", "exp"].iter().any(|kind| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(kind))
        })
}

fn is_commit(text: &str) -> bool {
    text.len() >= 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn reference(commit: &str) -> String {
    format!("refs/vicelauncher/{commit}")
}

fn git(folder: &Path, args: &[&str]) -> bool {
    vl_platform::command("git")
        .args(args)
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|output| output.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn port(name: &str) -> PathBuf {
        let port = std::env::temp_dir().join(format!("vl-previous-{name}-{}", std::process::id()));
        let _ = remove_path(&port);
        fs::create_dir_all(port.join("app/bin")).unwrap();
        port
    }

    fn put(path: PathBuf, text: &str) {
        make_parent(&path).unwrap();
        fs::write(path, text).unwrap();
    }

    fn text(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    fn keeper(port: &Path) -> Keeper {
        let state = json!({"installedRef": "v1", "phase": "Ready"});
        Keeper::new(port.to_path_buf(), &Recipe::default(), &state).unwrap()
    }

    #[test]
    fn both_versions_of_a_port_change_places() {
        let port = port("swap");
        let app = port.join("app");
        put(app.join("bin/port.exe.old"), "old program");
        put(app.join("bin/engine.dll"), "old engine");
        put(app.join("mine.txt"), "mine");
        let mut keeper = keeper(&port);
        keeper.set_aside(&app.join("bin")).unwrap();
        keeper.set_aside(&app.join("extra.dll")).unwrap();
        keeper
            .keep_program(&app.join("bin/port.exe.old"), &app.join("bin/port.exe"))
            .unwrap();
        put(app.join("bin/port.exe"), "new program");
        put(app.join("extra.dll"), "only in the new one");
        keeper.finish("v2").unwrap();

        assert_eq!(kept_version(&port).as_deref(), Some("v1"));
        let folder = port.join(FOLDER);
        let entries = read(&folder).unwrap().entries;
        swap(&port, &folder, &entries).unwrap();
        assert_eq!(text(app.join("bin/port.exe")), "old program");
        assert_eq!(text(app.join("bin/engine.dll")), "old engine");
        assert!(!app.join("extra.dll").exists());
        assert_eq!(text(app.join("mine.txt")), "mine");
        swap(&port, &folder, &entries).unwrap();
        assert_eq!(text(app.join("bin/port.exe")), "new program");
        assert!(!app.join("bin/engine.dll").exists());
        assert_eq!(text(app.join("extra.dll")), "only in the new one");
        remove_path(&port).unwrap();
    }

    #[test]
    fn an_update_that_fails_leaves_the_old_version() {
        let port = port("failed");
        let app = port.join("app");
        put(app.join("port.exe"), "old");
        let mut keeper = keeper(&port);
        keeper.set_aside(&app.join("port.exe")).unwrap();
        put(app.join("port.exe"), "half");
        keeper.roll_back().unwrap();
        assert_eq!(text(app.join("port.exe")), "old");
        assert!(!port.join(STAGE).exists() && kept_version(&port).is_none());
        remove_path(&port).unwrap();
    }

    #[test]
    fn installing_the_same_version_again_keeps_the_one_before_it() {
        let port = port("repair");
        put(port.join("app/port.exe"), "v0");
        let mut first = keeper(&port);
        first.set_aside(&port.join("app/port.exe")).unwrap();
        first.finish("v2").unwrap();
        let mut again = keeper(&port);
        again.set_aside(&port.join("app/bin")).unwrap();
        again.finish("v1").unwrap();
        assert_eq!(text(port.join("previous/app/port.exe")), "v0");
        assert!(!port.join(STAGE).exists());
        remove_path(&port).unwrap();
    }

    #[test]
    fn a_list_that_leads_out_of_the_port_is_not_read() {
        let port = port("outside");
        let folder = port.join(FOLDER);
        for bad in ["../other", "app/../../other"] {
            put(
                folder.join(FILE),
                &json!({"entries": [bad], "state": {"installedRef": "v1"}}).to_string(),
            );
            assert!(kept_version(&port).is_none(), "{bad}");
        }
        remove_path(&port).unwrap();
    }
}
