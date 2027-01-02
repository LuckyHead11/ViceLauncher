//! Save Manager and save import/export actions (ported from C# `SaveManager.cs` / `PortTools.cs`).

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::progress::Reporter;
use crate::store;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vl_core::recipe::Recipe;
use vl_core::settings::Settings;
use zip::write::FileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub fn save_dir(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
) -> PathBuf {
    folder_for(
        local_root,
        settings,
        port_id,
        recipe_for(catalog, port_id.trim()),
    )
}

/// The save folder picked by the player for a port, if any.
pub fn chosen_save_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
) -> Option<PathBuf> {
    let id = port_id.trim();
    let custom = settings
        .raw("saveOverrides")
        .and_then(Value::as_object)?
        .iter()
        .find_map(|(key, value)| {
            key.eq_ignore_ascii_case(id)
                .then(|| value.as_str())
                .flatten()
        })
        .map(str::trim)
        .filter(|custom| !custom.is_empty())?;
    Some(absolute_path(&store::expand_save_env(
        &store::port_dir(local_root, settings, id),
        custom,
    )))
}

/// The variable that makes a port use another data folder (recipe `dataEnv`).
pub(crate) fn data_env(recipe: &Recipe) -> Option<&str> {
    recipe.extra.get("dataEnv").and_then(Value::as_str)
}

/// The data folder above `<title id>/saves`.
pub(crate) fn data_folder(saves: &Path) -> Option<&Path> {
    let title = saves.parent()?;
    let named = |path: &Path, name: &str| {
        path.file_name()
            .is_some_and(|found| found.eq_ignore_ascii_case(name))
    };
    (named(saves, "saves") && named(title, "7952987A"))
        .then(|| title.parent())
        .flatten()
}

/// What to tell a port so that it really uses the save folder the player picked: its variable
/// and the data folder. `Err` when the port cannot be told.
pub fn chosen_data_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
) -> Option<Result<(String, PathBuf), String>> {
    let chosen = chosen_save_folder(local_root, settings, port_id)?;
    Some(match (data_env(recipe), data_folder(&chosen)) {
        (Some(key), Some(data)) => Ok((key.to_owned(), data.to_path_buf())),
        (None, _) => Err(
            "This port has no setting for its save folder, so it keeps using its own.".to_owned(),
        ),
        (_, None) => Err(format!(
            "The port keeps using its own save folder: the one you picked has to end in {}.",
            Path::new("7952987A").join("saves").display()
        )),
    })
}

/// The port's own save folder, when it has newer saves than the folder the player picked and the
/// player was not asked about them yet. Up to 3.0.0 a picked folder never reached the port, so
/// what was played since is in the port's own one.
pub fn saves_left_behind(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
) -> Option<PathBuf> {
    chosen_data_folder(local_root, settings, port_id, recipe)?.ok()?;
    let chosen = chosen_save_folder(local_root, settings, port_id)?;
    let own = own_folder(local_root, settings, port_id, Some(recipe));
    let asked = settings
        .raw("saveFolderAsked")
        .and_then(|asked| asked.get(port_id.trim()))
        .and_then(Value::as_str)
        .is_some_and(|asked| same_path(Path::new(asked), &chosen));
    (!asked && !same_path(&own, &chosen) && newest_file(&own) > newest_file(&chosen)).then_some(own)
}

fn newest_file(dir: &Path) -> Option<SystemTime> {
    collect_files(dir)
        .ok()?
        .into_iter()
        .filter_map(|(_, path)| fs::metadata(path).ok()?.modified().ok())
        .max()
}

/// Remembers that the player was asked about the saves left in the port's own folder, for the
/// folder picked now. `asked: false` forgets it.
pub fn set_asked_about_saves(
    local_root: &Path,
    port_id: &str,
    asked: bool,
) -> Result<Settings, String> {
    let id = port_id.trim();
    store::update_settings(local_root, |settings| {
        let mut all = settings
            .raw("saveFolderAsked")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        all.remove(id);
        if asked && let Some(chosen) = chosen_save_folder(local_root, settings, id) {
            all.insert(id.to_owned(), json!(chosen.to_string_lossy()));
        }
        settings.set("saveFolderAsked", Value::Object(all));
    })
    .map_err(|error| error.to_string())
}

/// Where a port keeps its saves: the folder the player picked, else the one the port itself uses.
pub(crate) fn folder_for(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: Option<&Recipe>,
) -> PathBuf {
    chosen_save_folder(local_root, settings, port_id)
        .unwrap_or_else(|| own_folder(local_root, settings, port_id, recipe))
}

/// The folder the port uses when nobody tells it otherwise.
fn own_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: Option<&Recipe>,
) -> PathBuf {
    let id = port_id.trim();
    let resolve = |saves: &str| recipe_folder(local_root, settings, id, saves);
    let Some(recipe) = recipe else {
        return resolve("");
    };
    // The port's own data folder option.
    if let Some(key) = data_env(recipe) {
        let options = store::load_options(local_root, settings, id);
        let text = |key: &str| options.get(key).and_then(Value::as_str).map(str::trim);
        if text(key) == Some("1")
            && let Some(data) = text(&format!("{key}:value"))
            && Path::new(data).is_absolute()
        {
            return normalize_absolute(&Path::new(data).join("7952987A").join("saves"));
        }
    }
    // Folders the port prefers as soon as their data folder is there.
    for first in recipe
        .extra
        .get("savesFirst")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let folder = resolve(first);
        if data_folder(&folder).is_some_and(Path::is_dir) {
            return folder;
        }
    }
    let folder = resolve(&recipe.saves);
    // An older place the port keeps using while only that one has saves.
    if let Some(kept) = recipe.extra.get("savesKept").and_then(Value::as_str)
        && !has_files(&folder)
    {
        let kept = resolve(kept);
        if has_files(&kept) {
            return kept;
        }
    }
    folder
}

fn recipe_folder(local_root: &Path, settings: &Settings, id: &str, saves: &str) -> PathBuf {
    let relative = match saves.trim() {
        "" => "game/Saves",
        saves => saves,
    };
    if relative.contains('%')
        || relative.contains('$')
        || relative.starts_with('~')
        || Path::new(relative).is_absolute()
    {
        return absolute_path(&store::expand_save_env(
            &store::port_dir(local_root, settings, id),
            relative,
        ));
    }

    let port = normalize_absolute(&absolute_or_current(&store::port_dir(
        local_root, settings, id,
    )));
    let place = |relative: &str| {
        normalize_absolute(&absolute_or_current(&store::port_path(
            local_root,
            settings,
            id,
            Path::new(relative),
        )))
    };
    let full = place(relative);
    let own = store::own_copy(settings, id).map(|own| normalize_absolute(&own.folder));
    if is_inside(&full, &port) || own.is_some_and(|own| is_inside(&full, &own)) {
        full
    } else {
        place("game/Saves")
    }
}

/// Names of the other installed ports that keep their saves in the same folder.
pub fn save_folder_owners(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
) -> Vec<String> {
    let dir = save_dir(local_root, settings, catalog, port_id);
    installed_sharing(local_root, settings, catalog, port_id, &dir)
        .into_iter()
        .map(|id| port_name(catalog, &id))
        .collect()
}

fn installed_sharing(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    dir: &Path,
) -> Vec<String> {
    let mut ids: Vec<&str> = catalog
        .runners
        .iter()
        .map(|runner| runner.id.as_str())
        .chain(catalog.recipes.iter().map(|recipe| recipe.id.as_str()))
        .collect();
    ids.sort_unstable();
    ids.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    ids.into_iter()
        .filter(|id| !id.eq_ignore_ascii_case(port_id.trim()))
        .filter(|id| store::port_dir(local_root, settings, id).is_dir())
        .filter(|id| same_path(&save_dir(local_root, settings, catalog, id), dir))
        .map(str::to_owned)
        .collect()
}

/// The running port, if any, that would write over saves replaced in `dir`.
fn running_owner(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    dir: &Path,
) -> Option<String> {
    if !crate::install::any_running() {
        return None;
    }
    std::iter::once(port_id.trim().to_owned())
        .chain(installed_sharing(
            local_root, settings, catalog, port_id, dir,
        ))
        .find(|id| crate::install::is_running(id))
        .map(|id| port_name(catalog, &id))
}

pub fn capture(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    name: &str,
    note: &str,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let folder = save_dir(local_root, settings, catalog, id);
    if !has_files(&folder) {
        return Err("This port has no saves to keep yet.".to_owned());
    }
    let root = library_root(local_root, id);
    let mut slot = new_slot(&root, name, note)?;
    let target = root.join(text(&slot, "archive"));
    zip_dir(&folder, &target)?;
    let bytes = file_len(&target);
    if let Some(object) = slot.as_object_mut() {
        object.insert("bytes".to_owned(), json!(bytes));
    }
    add_slot(&root, &slot)?;
    let slot_name = text(&slot, "name");
    let message = format!(
        "Kept “{slot_name}” ({}).",
        crate::save_manager::size_text(bytes)
    );
    progress.progress(Some(100.0), message.clone());
    Ok(message)
}

#[allow(clippy::too_many_arguments)]
pub fn import(
    local_root: &Path,
    _settings: &Settings,
    _catalog: &Catalog,
    port_id: &str,
    source: &Path,
    name: &str,
    note: &str,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let root = library_root(local_root, id);
    let (slot_name, _) = import_into(&root, source, name, note)?;
    let message = format!("Added “{slot_name}” to your saves.");
    progress.progress(Some(100.0), message.clone());
    Ok(message)
}

pub fn apply_slot(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    slot: &str,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let root = library_root(local_root, id);
    let entries = load_entries(&root.join("slots.json"), "slots");
    let index = find_index(&entries, slot)
        .ok_or_else(|| "That save's archive is missing from the library.".to_owned())?;
    let entry = &entries[index];
    let archive = text(entry, "archive");
    let source = root.join(&archive);
    if archive.is_empty() || !source.is_file() {
        return Err("That save's archive is missing from the library.".to_owned());
    }
    let name = {
        let name = text(entry, "name");
        if name.is_empty() {
            "Save".to_owned()
        } else {
            name
        }
    };
    let backup = import_saves(local_root, settings, catalog, id, &source, progress)?;
    if backup.is_empty() {
        Ok(format!("Restored “{name}”."))
    } else {
        Ok(format!(
            "Restored “{name}”. The previous saves are at {}.",
            file_name_str(Path::new(&backup))
        ))
    }
}

pub fn export_slot(
    local_root: &Path,
    _settings: &Settings,
    _catalog: &Catalog,
    port_id: &str,
    slot: &str,
    target: &Path,
) -> Result<String, String> {
    let root = library_root(local_root, port_id);
    let entries = load_entries(&root.join("slots.json"), "slots");
    let index = find_index(&entries, slot)
        .ok_or_else(|| "That save's archive is missing from the library.".to_owned())?;
    let archive = text(&entries[index], "archive");
    let source = root.join(&archive);
    if archive.is_empty() || !source.is_file() {
        return Err("That save's archive is missing from the library.".to_owned());
    }
    copy_overwrite(&source, target)?;
    Ok(format!("Exported to {}", target.display()))
}

pub fn rename_slot(
    local_root: &Path,
    _settings: &Settings,
    _catalog: &Catalog,
    port_id: &str,
    slot: &str,
    new_name: &str,
    note: &str,
) -> Result<String, String> {
    let root = library_root(local_root, port_id);
    let _guard = library_lock();
    let mut entries = load_entries(&root.join("slots.json"), "slots");
    let Some(index) = find_index(&entries, slot) else {
        // Mirrors SaveManager.Rename, which returns without changing anything.
        return Ok("Renamed.".to_owned());
    };
    let name = if new_name.trim().is_empty() {
        text(&entries[index], "name")
    } else {
        new_name.trim().to_owned()
    };
    if let Some(object) = entries[index].as_object_mut() {
        object.insert("name".to_owned(), Value::String(name));
        object.insert("note".to_owned(), Value::String(note.trim().to_owned()));
    }
    save_entries(&root.join("slots.json"), "slots", &entries)?;
    Ok("Renamed.".to_owned())
}

pub fn delete_slot(
    local_root: &Path,
    _settings: &Settings,
    _catalog: &Catalog,
    port_id: &str,
    slot: &str,
) -> Result<String, String> {
    let root = library_root(local_root, port_id);
    let _guard = library_lock();
    let mut entries = load_entries(&root.join("slots.json"), "slots");
    let (name, archive) = match find_index(&entries, slot) {
        Some(index) => {
            let entry = entries.remove(index);
            save_entries(&root.join("slots.json"), "slots", &entries)?;
            let name = {
                let name = text(&entry, "name");
                if name.is_empty() {
                    slot.trim().to_owned()
                } else {
                    name
                }
            };
            (name, text(&entry, "archive"))
        }
        None => (slot.trim().to_owned(), slot.trim().to_owned()),
    };
    if !archive.is_empty() {
        let _ = fs::remove_file(root.join(archive));
    }
    Ok(format!("Deleted “{name}”."))
}

pub fn add_premade(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    assets: Option<&AssetLayout>,
    port_id: &str,
    name: &str,
) -> Result<String, String> {
    let id = port_id.trim();
    let trimmed = name.trim();
    let layout = assets.ok_or_else(|| "No pre-made save is available.".to_owned())?;
    let mut source: Option<PathBuf> = None;
    for dir in crate::save_manager::saves_dirs(layout.root(), id) {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut zips: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
            })
            .collect();
        zips.sort();
        if let Some(found) = zips.into_iter().find(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.eq_ignore_ascii_case(trimmed))
        }) {
            source = Some(found);
            break;
        }
    }
    let root = library_root(local_root, id);
    let slot_name = match source {
        Some(source) => import_into(&root, &source, trimmed, "Pre-made save.")?.0,
        None => {
            let online = crate::save_manager::online_premades()
                .into_iter()
                .find(|save| save.name.eq_ignore_ascii_case(trimmed))
                .ok_or_else(|| format!("Could not find the pre-made save “{trimmed}”."))?;
            let file = root.join("premade-download.zip");
            let added =
                crate::net::download_to(&online.url(), &file, Some(settings), &mut |_, _| {})
                    .and_then(|()| crate::updater::verify_sha256_file(&file, &online.sha256))
                    .and_then(|()| {
                        import_into(&root, &file, trimmed, "Pre-made save.").map(|(name, _)| name)
                    });
            let _ = fs::remove_file(&file);
            added?
        }
    };
    let _ = catalog;
    Ok(format!(
        "Added “{slot_name}” to your saves. Press Restore on it to use it."
    ))
}

pub fn add_other(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    other_port: &str,
    slot: &str,
) -> Result<String, String> {
    let id = port_id.trim();
    let other_id = other_port.trim();
    let other_root = library_root(local_root, other_id);
    let entries = load_entries(&other_root.join("slots.json"), "slots");
    let index = find_index(&entries, slot)
        .ok_or_else(|| "That save's archive is missing from the other port.".to_owned())?;
    let entry = &entries[index];
    let archive = text(entry, "archive");
    let source = other_root.join(&archive);
    if archive.is_empty() || !source.is_file() {
        return Err("That save's archive is missing from the other port.".to_owned());
    }
    let name = text(entry, "name");
    let note = text(entry, "note");
    let root = library_root(local_root, id);
    let (slot_name, _) = import_into(&root, &source, &name, &note)?;
    let other_name = port_name(catalog, other_id);
    let _ = settings;
    Ok(format!(
        "Added “{slot_name}” from {other_name}. Press Restore on it to use it."
    ))
}

pub fn apply_auto(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    archive: &str,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let auto_dir = auto_dir(local_root, id);
    let entries = load_entries(&auto_dir.join("backups.json"), "backups");
    let index = find_index(&entries, archive)
        .ok_or_else(|| "That backup is missing from the library.".to_owned())?;
    let archive = text(&entries[index], "archive");
    let source = auto_dir.join(&archive);
    if archive.is_empty() || !source.is_file() {
        return Err("That backup is missing from the library.".to_owned());
    }
    let backup = import_saves(local_root, settings, catalog, id, &source, progress)?;
    if backup.is_empty() {
        Ok("Restored the backup.".to_owned())
    } else {
        Ok(format!(
            "Restored the backup. The previous saves are at {}.",
            file_name_str(Path::new(&backup))
        ))
    }
}

pub fn export_auto(
    local_root: &Path,
    _settings: &Settings,
    port_id: &str,
    archive: &str,
    target: &Path,
) -> Result<String, String> {
    let auto_dir = auto_dir(local_root, port_id.trim());
    let entries = load_entries(&auto_dir.join("backups.json"), "backups");
    let index = find_index(&entries, archive)
        .ok_or_else(|| "That backup is missing from the library.".to_owned())?;
    let archive = text(&entries[index], "archive");
    let source = auto_dir.join(&archive);
    if archive.is_empty() || !source.is_file() {
        return Err("That backup is missing from the library.".to_owned());
    }
    copy_overwrite(&source, target)?;
    Ok(format!("Exported to {}", target.display()))
}

pub fn delete_auto(
    local_root: &Path,
    _settings: &Settings,
    port_id: &str,
    archive: &str,
) -> Result<String, String> {
    let auto_dir = auto_dir(local_root, port_id.trim());
    let _guard = library_lock();
    let mut entries = load_entries(&auto_dir.join("backups.json"), "backups");
    let archive = match find_index(&entries, archive) {
        Some(index) => {
            let entry = entries.remove(index);
            save_entries(&auto_dir.join("backups.json"), "backups", &entries)?;
            text(&entry, "archive")
        }
        None => archive.trim().to_owned(),
    };
    if !archive.is_empty() {
        let _ = fs::remove_file(auto_dir.join(archive));
    }
    Ok("Backup deleted.".to_owned())
}

/// Sets (Some) or clears (None) a per-port save folder override in settings.json.
pub fn set_save_folder(
    local_root: &Path,
    _catalog: &Catalog,
    port_id: &str,
    folder: Option<&str>,
) -> Result<Settings, String> {
    let id = port_id.trim();
    let settings = store::load_settings(local_root);
    if let Some(folder) = folder.map(str::trim).filter(|folder| !folder.is_empty()) {
        let candidate = PathBuf::from(store::expand_env(folder));
        if let Some(reason) = unsafe_save_folder(local_root, &settings, id, &candidate) {
            return Err(reason);
        }
    }
    crate::carry_saves::forget(local_root, id)?;
    store::update_settings(local_root, |settings| {
        let mut overrides: Map<String, Value> = settings
            .raw("saveOverrides")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        overrides.retain(|key, _| !key.eq_ignore_ascii_case(id));
        if let Some(folder) = folder.map(str::trim).filter(|folder| !folder.is_empty()) {
            overrides.insert(id.to_owned(), Value::String(folder.to_owned()));
        }
        settings.set("saveOverrides", Value::Object(overrides));
    })
    .map_err(|error| error.to_string())
}

pub fn auto_backup(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    reason: &str,
    keep: usize,
) -> Result<Option<String>, String> {
    let id = port_id.trim();
    let folder = save_dir(local_root, settings, catalog, id);
    if !has_files(&folder) {
        return Ok(None);
    }

    let dir = auto_dir(local_root, id);
    fs::create_dir_all(&dir)
        .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
    let archive = reserve_archive(&dir, now_secs())?;
    let target = dir.join(&archive);
    zip_dir(&folder, &target)?;
    let bytes = file_len(&target);
    let id_text = archive.trim_end_matches(".zip").to_owned();
    let backup = json!({
        "id": id_text,
        "created": store::now_iso(),
        "archive": archive,
        "bytes": bytes,
        "reason": reason,
    });

    let _guard = library_lock();
    let backups_path = dir.join("backups.json");
    let mut library = load_entries(&backups_path, "backups");
    library.push(backup);
    save_entries(&backups_path, "backups", &library)?;

    let keep = keep.max(1);
    let mut order: Vec<usize> = (0..library.len()).collect();
    // The backup just made always stays: it is what the caller is about to rely on.
    order.sort_by_key(|&index| {
        std::cmp::Reverse((
            index + 1 == library.len(),
            store::parse_iso_unix(&text(&library[index], "created")),
            index,
        ))
    });
    if order.len() > keep {
        let prune: HashSet<usize> = order[keep..].iter().copied().collect();
        let mut kept = Vec::with_capacity(keep);
        for (index, entry) in library.into_iter().enumerate() {
            if prune.contains(&index) {
                let old = text(&entry, "archive");
                if !old.is_empty() {
                    let _ = fs::remove_file(dir.join(old));
                }
            } else {
                kept.push(entry);
            }
        }
        save_entries(&backups_path, "backups", &kept)?;
    }
    Ok(Some(archive))
}

/// PortTools "Export saves": zips the port's save folder into output/saves.
pub fn export_saves_zip(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
) -> Result<String, String> {
    let id = port_id.trim();
    let dir = save_dir(local_root, settings, catalog, id);
    if !dir.is_dir() {
        return Err("There are no saves to export yet.".to_owned());
    }
    let target_dir = store::save_exports_dir(local_root, settings);
    fs::create_dir_all(&target_dir)
        .map_err(|error| format!("Could not create {}: {error}", target_dir.display()))?;
    let stamp = timestamp_millis();
    let mut target = target_dir.join(format!("{id}-{stamp}.zip"));
    let mut suffix = 1;
    while target.exists() {
        target = target_dir.join(format!("{id}-{stamp}-{suffix}.zip"));
        suffix += 1;
    }
    zip_dir(&dir, &target)?;
    Ok(target.to_string_lossy().into_owned())
}

/// PortTools "Import saves": replaces the port's saves from a zip or folder, backing up first.
pub fn import_saves(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    source: &Path,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let dir = save_dir(local_root, settings, catalog, id);
    if let Some(reason) = unsafe_save_folder(local_root, settings, id, &dir) {
        return Err(reason);
    }
    if same_path(source, &dir) {
        return Err("That is the save folder itself.".to_owned());
    }
    if let Some(name) = running_owner(local_root, settings, catalog, id, &dir) {
        return Err(format!(
            "{name} is running and uses this save folder. Close it first."
        ));
    }
    if !source.is_dir() && !source.is_file() {
        return Err("That file or folder does not exist.".to_owned());
    }

    let backup = if dir.is_dir() && has_entries(&dir) {
        export_saves_zip(local_root, settings, catalog, id)?
    } else {
        String::new()
    };

    replace_save_dir_from_source(&dir, source).map_err(|error| {
        if backup.is_empty() {
            error
        } else {
            format!("{error}\n\nA copy of the saves you had is at {backup}.")
        }
    })?;
    crate::carry_saves::forget(local_root, id)?;

    let message = format!(
        "Saves imported into {}{}",
        dir.display(),
        if backup.is_empty() {
            ".".to_owned()
        } else {
            format!("; previous saves saved to {backup}")
        }
    );
    progress.log(message);
    Ok(backup)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveSyncAssignment {
    pub port_id: String,
    pub archive: String,
}

pub fn save_sync_enabled(settings: &Settings) -> bool {
    settings
        .raw("saveSync")
        .and_then(|value| value.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub fn save_sync_assignment(settings: &Settings, port_id: &str) -> Option<SaveSyncAssignment> {
    let entry = save_sync_assignments(settings)
        .into_iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(port_id.trim()))
        .map(|(_, value)| value)?;
    let port_id = text(&entry, "port");
    let archive = text(&entry, "archive");
    (!port_id.is_empty() && !archive.is_empty()).then_some(SaveSyncAssignment { port_id, archive })
}

pub fn set_save_sync_enabled(local_root: &Path, enabled: bool) -> Result<Settings, String> {
    write_save_sync(local_root, |on, _| *on = enabled)
}

pub fn set_save_sync_assignment(
    local_root: &Path,
    port_id: &str,
    source: Option<(&str, &str)>,
) -> Result<Settings, String> {
    let id = port_id.trim();
    if !vl_core::paths::is_valid_port_id(id) {
        return Err("That port id is not safe.".to_owned());
    }
    let entry = source
        .map(|(source_port, archive)| save_sync_entry(source_port, archive))
        .transpose()?;
    write_save_sync(local_root, |_, assignments| {
        assignments.retain(|key, _| !key.eq_ignore_ascii_case(id));
        if let Some(entry) = entry {
            assignments.insert(id.to_owned(), entry);
        }
    })
}

pub fn set_save_sync_all(
    local_root: &Path,
    ports: &[String],
    source: Option<(&str, &str)>,
) -> Result<Settings, String> {
    let entry = source
        .map(|(source_port, archive)| save_sync_entry(source_port, archive))
        .transpose()?;
    write_save_sync(local_root, |_, assignments| {
        let Some(entry) = entry else {
            return;
        };
        for port in ports {
            let id = port.trim();
            if !vl_core::paths::is_valid_port_id(id) {
                continue;
            }
            assignments.retain(|key, _| !key.eq_ignore_ascii_case(id));
            assignments.insert(id.to_owned(), entry.clone());
        }
    })
}

pub fn sync_port_save(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let name = port_name(catalog, id);
    let assignment = save_sync_assignment(settings, id)
        .ok_or_else(|| format!("No save is chosen for {name} yet. Pick one in Save sync."))?;
    if !vl_core::paths::is_valid_port_id(&assignment.port_id)
        || !safe_archive_name(&assignment.archive)
    {
        return Err("The save chosen for this port is not valid.".to_owned());
    }
    let source_root = library_root(local_root, &assignment.port_id);
    let source = source_root.join(&assignment.archive);
    if !source.is_file() {
        return Err(format!(
            "The save chosen for {name} is missing from the library. Choose another save."
        ));
    }
    let slot_name = load_entries(&source_root.join("slots.json"), "slots")
        .into_iter()
        .find(|entry| text(entry, "archive").eq_ignore_ascii_case(&assignment.archive))
        .map(|entry| {
            let slot_name = text(&entry, "name");
            if slot_name.is_empty() {
                "Save".to_owned()
            } else {
                slot_name
            }
        })
        .unwrap_or_else(|| "Save".to_owned());
    let backup = place_saves(
        local_root,
        settings,
        catalog,
        id,
        &source,
        "before save sync",
    )?;
    let message = match backup {
        Some(archive) if !archive.is_empty() => {
            format!("Synced {name} with “{slot_name}”. Previous saves backed up as {archive}.")
        }
        _ => format!("Synced {name} with “{slot_name}”."),
    };
    progress.progress(Some(100.0), message.clone());
    Ok(message)
}

/// Save sync just before a port starts: takes over the newest saves of the other installed ports.
/// Ports only share when the same save was chosen for them. One without a choice joins the others.
pub(crate) fn sync_before_play(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    progress: &Reporter,
) {
    if !save_sync_enabled(settings) {
        return;
    }
    let id = port_id.trim();
    let choice = |id: &str| {
        save_sync_assignment(settings, id).map(|chosen| (chosen.port_id, chosen.archive))
    };
    let own = save_dir(local_root, settings, catalog, id);
    let others: Vec<String> = catalog
        .runners
        .iter()
        .map(|runner| runner.id.clone())
        .chain(catalog.recipes.iter().map(|recipe| recipe.id.clone()))
        .filter(|other| !other.eq_ignore_ascii_case(id))
        .filter(|other| crate::install::is_installed(local_root, settings, other))
        .collect();
    let choices: Vec<_> = others
        .iter()
        .map(String::as_str)
        .chain([id])
        .filter_map(choice)
        .collect();
    // One port with a save of its own is left alone: the player may want to replay from there.
    let all_share =
        choices.len() != 1 && choices.iter().all(|chosen| Some(chosen) == choices.first());
    let now = crate::save_progress::story(&own);
    let newest = others
        .iter()
        .filter(|other| all_share || choice(other) == choice(id))
        .filter(|other| !crate::install::is_running(other))
        .filter_map(|other| {
            let folder = save_dir(local_root, settings, catalog, other);
            let story = crate::save_progress::story(&folder);
            (story.has_saves() && !same_path(&folder, &own)).then_some((other, folder, story))
        })
        .max_by_key(|(_, _, story)| story.saved_at_unix);
    let Some((other, folder, story)) = newest else {
        return;
    };
    if story.saved_at_unix <= now.saved_at_unix {
        return;
    }
    let from = port_name(catalog, other);
    // A new game that was only tried out in another port must not replace a long one.
    if story.progress < now.progress {
        progress.log(format!(
            "Save sync: {from} has newer saves, but this port is further in the story, so it keeps its own."
        ));
        return;
    }
    match place_saves(
        local_root,
        settings,
        catalog,
        id,
        &folder,
        "before save sync",
    ) {
        Ok(_) => progress.log(format!(
            "Save sync: took over the newest saves from {from}."
        )),
        Err(error) => progress.log(format!(
            "Save sync: could not take over the saves from {from}: {error}"
        )),
    }
}

/// Puts a save of a port's own library in its save folder. Returns the backup of what was there.
pub(crate) fn place_kept(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    archive: &str,
    reason: &str,
) -> Result<Option<String>, String> {
    if !safe_archive_name(archive) {
        return Err("That save is not valid.".to_owned());
    }
    let source = library_root(local_root, port_id).join(archive);
    if !source.is_file() {
        return Err("That save is no longer in the library.".to_owned());
    }
    place_saves(local_root, settings, catalog, port_id, &source, reason)
}

/// Replaces the saves of a port, with a backup of what was there.
fn place_saves(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    id: &str,
    source: &Path,
    reason: &str,
) -> Result<Option<String>, String> {
    let dir = save_dir(local_root, settings, catalog, id);
    if let Some(reason) = unsafe_save_folder(local_root, settings, id, &dir) {
        return Err(reason);
    }
    if let Some(name) = running_owner(local_root, settings, catalog, id, &dir) {
        return Err(format!(
            "{name} is running and uses this save folder. Close it first."
        ));
    }
    let keep = settings.integer("autoSaveKeep", 5).max(0) as usize;
    let backup = auto_backup(local_root, settings, catalog, id, reason, keep)?;
    replace_save_dir_from_source(&dir, source)?;
    crate::carry_saves::forget(local_root, id)?;
    Ok(backup)
}

fn save_sync_assignments(settings: &Settings) -> Map<String, Value> {
    settings
        .raw("saveSync")
        .and_then(|value| value.get("assignments"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn save_sync_entry(source_port: &str, archive: &str) -> Result<Value, String> {
    let source_port = source_port.trim();
    let archive = archive.trim();
    if !vl_core::paths::is_valid_port_id(source_port) || !safe_archive_name(archive) {
        return Err("That save cannot be used for syncing.".to_owned());
    }
    Ok(json!({"port": source_port, "archive": archive}))
}

fn write_save_sync(
    local_root: &Path,
    change: impl FnOnce(&mut bool, &mut Map<String, Value>),
) -> Result<Settings, String> {
    store::update_settings(local_root, |settings| {
        let mut enabled = save_sync_enabled(settings);
        let mut assignments = save_sync_assignments(settings);
        change(&mut enabled, &mut assignments);
        let mut sync = settings
            .raw("saveSync")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        sync.insert("enabled".to_owned(), Value::Bool(enabled));
        sync.insert("assignments".to_owned(), Value::Object(assignments));
        settings.set("saveSync", Value::Object(sync));
    })
    .map_err(|error| error.to_string())
}

fn safe_archive_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && Path::new(name).components().count() == 1
}

/// Rejects save folders whose replacement would wipe the game, a port install, the launcher's
/// own data or a user profile folder the player meant to keep.
pub(crate) fn unsafe_save_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    dir: &Path,
) -> Option<String> {
    let dir = normalize_absolute(&absolute_or_current(dir));
    if dir.parent().is_none() || dir.as_os_str().is_empty() {
        return Some("That folder is the root of the drive.".to_owned());
    }
    let id = port_id.trim();
    let mut protected = vec![
        normalize_absolute(&absolute_or_current(local_root)),
        normalize_absolute(&absolute_or_current(&store::output_root(
            local_root, settings,
        ))),
        normalize_absolute(&absolute_or_current(&local_root.join("saves"))),
        normalize_absolute(&absolute_or_current(&crate::ports::workspace_path(
            local_root, settings,
        ))),
        normalize_absolute(&absolute_or_current(&store::port_dir(
            local_root, settings, id,
        ))),
        normalize_absolute(&absolute_or_current(&store::game_dir(
            local_root, settings, id,
        ))),
        normalize_absolute(&absolute_or_current(&vl_platform::data_home())),
    ];
    if let Some(game) = settings
        .game_folder()
        .map(store::expand_env)
        .filter(|folder| !folder.trim().is_empty())
    {
        protected.push(PathBuf::from(game.trim()));
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
        && !home.trim().is_empty()
    {
        let home = PathBuf::from(home.trim());
        for name in [
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Videos",
            "Music",
            "OneDrive",
            "OneDrive/Desktop",
            "OneDrive/Documents",
            "OneDrive/Pictures",
        ] {
            protected.push(home.join(name));
        }
        protected.push(home);
    }
    for key in ["LOCALAPPDATA", "APPDATA", "XDG_DATA_HOME"] {
        if let Ok(path) = std::env::var(key)
            && !path.trim().is_empty()
        {
            protected.push(PathBuf::from(path.trim()));
        }
    }
    for root in &protected {
        let root = normalize_absolute(&absolute_or_current(root));
        if same_path(&dir, &root) || is_inside(&root, &dir) {
            return Some(format!(
                "{} holds the game, a port or launcher/user data. Pick a saves folder of its own.",
                dir.display()
            ));
        }
    }
    None
}

fn replace_save_dir_from_source(dir: &Path, source: &Path) -> Result<(), String> {
    let temp = temp_path("saves");
    let result: Result<(), String> = (|| {
        fs::create_dir_all(&temp)
            .map_err(|error| format!("Could not create {}: {error}", temp.display()))?;
        let from = if source.is_dir() {
            copy_tree(source, &temp)?;
            temp.clone()
        } else {
            extract_zip(source, &temp)?;
            let mut top: Vec<PathBuf> = fs::read_dir(&temp)
                .map_err(|error| format!("Could not read {}: {error}", temp.display()))?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect();
            top.sort();
            let dest_is_saves = file_name_str(dir).eq_ignore_ascii_case("saves");
            if dest_is_saves
                && top.len() == 1
                && top[0].is_dir()
                && file_name_str(&top[0]).eq_ignore_ascii_case("saves")
            {
                top[0].clone()
            } else {
                temp.clone()
            }
        };
        if !has_files(&from) {
            return Err("There are no save files in there. Nothing was changed.".to_owned());
        }
        let converted = convert_save_layout(&from, dir)?;
        let result = swap_folder(converted.as_deref().unwrap_or(&from), dir);
        if let Some(path) = converted {
            let _ = fs::remove_dir_all(path);
        }
        result
    })();
    let _ = fs::remove_dir_all(&temp);
    result
}

/// CNF 2.0 keeps its saves under its own `GameSave` folder in a different layout from the
/// VIctory-lineage ports: `<container hash>\v<N>\{0 (header), 1 (data), manifest}` with the
/// header first and a manifest that names each blob. The standard layout is
/// `0009000000000001\00000000-...\<Container>~<hash>\v<N>\{0 (data), 1 (header), manifest}`.
fn is_cnf_v2_save_folder(dir: &Path) -> bool {
    let scid = file_name_str(dir);
    let Some(parent) = dir.parent() else {
        return false;
    };
    let title = file_name_str(parent);
    let Some(grandparent) = parent.parent() else {
        return false;
    };
    let game_save = file_name_str(grandparent);
    scid.eq_ignore_ascii_case("scid-00000000-0000-0000-0000-00007952987a")
        && title.eq_ignore_ascii_case("000900002C4E0001")
        && game_save.eq_ignore_ascii_case("GameSave")
}

#[derive(Clone)]
struct SaveManifest {
    name: String,
    display: String,
    blobs: Vec<String>,
    cnf: bool,
}

fn manifest_u32(data: &[u8], at: &mut usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let bytes = data.get(*at..end)?;
    *at = end;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn manifest_string(data: &[u8], at: &mut usize) -> Option<String> {
    let len = manifest_u32(data, at)? as usize;
    let end = at.checked_add(len)?;
    let bytes = data.get(*at..end)?;
    *at = end;
    String::from_utf8(bytes.to_vec()).ok()
}

fn parse_save_manifest(data: &[u8]) -> Option<SaveManifest> {
    let mut at = 0;
    let name = manifest_string(data, &mut at)?;
    let display = manifest_string(data, &mut at)?;
    let mut cnf_at = at;
    if let Some(count) = manifest_u32(data, &mut cnf_at)
        && (1..=64).contains(&count)
    {
        let mut blobs = Vec::with_capacity(count as usize);
        let mut ok = true;
        for _ in 0..count {
            match manifest_string(data, &mut cnf_at) {
                Some(blob) => blobs.push(blob),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && cnf_at == data.len() {
            return Some(SaveManifest {
                name,
                display,
                blobs,
                cnf: true,
            });
        }
    }
    let mut standard_at = at;
    let mut blobs = Vec::new();
    while standard_at < data.len() {
        blobs.push(manifest_string(data, &mut standard_at)?);
    }
    (!blobs.is_empty()).then_some(SaveManifest {
        name,
        display,
        blobs,
        cnf: false,
    })
}

fn push_manifest_string(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

fn cnf_manifest_bytes(container: &str, display: &str) -> Vec<u8> {
    let blobs = ["Save Game Header", "Save Game Data"];
    let mut out = Vec::new();
    push_manifest_string(&mut out, container);
    push_manifest_string(&mut out, display);
    out.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
    for blob in blobs {
        push_manifest_string(&mut out, blob);
    }
    out
}

fn standard_manifest_bytes(container: &str, display: &str) -> Vec<u8> {
    let mut out = Vec::new();
    push_manifest_string(&mut out, container);
    push_manifest_string(&mut out, display);
    for blob in ["Save Game Data", "Save Game Header"] {
        push_manifest_string(&mut out, blob);
    }
    out
}

fn container_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        paths.sort();
        for path in paths {
            let name = file_name_str(&path);
            if let Some((container, hash)) = name.split_once('~') {
                if !container.trim().is_empty() && !hash.trim().is_empty() {
                    out.push(path);
                }
                continue;
            }
            stack.push(path);
        }
    }
    out
}

fn newest_version_dir(container: &Path) -> Option<PathBuf> {
    let mut best: Option<(i32, PathBuf)> = None;
    for entry in fs::read_dir(container).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(number) = file_name_str(&path)
            .strip_prefix(['v', 'V'])
            .and_then(|rest| rest.parse::<i32>().ok())
        else {
            continue;
        };
        if best.as_ref().is_none_or(|(have, _)| number > *have) {
            best = Some((number, path));
        }
    }
    best.map(|(_, path)| path)
}

fn blob_files(version_dir: &Path, manifest: Option<&SaveManifest>) -> Option<(PathBuf, PathBuf)> {
    let find = |wanted: &str| {
        manifest.and_then(|manifest| {
            manifest
                .blobs
                .iter()
                .position(|blob| blob.eq_ignore_ascii_case(wanted))
                .map(|index| version_dir.join(index.to_string()))
                .filter(|path| path.is_file())
        })
    };
    let header = find("Save Game Header");
    let data = find("Save Game Data");
    if let (Some(header), Some(data)) = (header, data) {
        return Some((header, data));
    }
    let mut numeric: Vec<(u32, PathBuf)> = fs::read_dir(version_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let number = file_name_str(&path).parse::<u32>().ok()?;
            path.is_file().then_some((number, path))
        })
        .collect();
    numeric.sort_by_key(|(number, _)| *number);
    let header = numeric
        .iter()
        .find(|(_, path)| {
            fs::metadata(path)
                .map(|meta| meta.len() == 296)
                .unwrap_or(false)
        })
        .map(|(_, path)| path.clone())?;
    let data = numeric
        .iter()
        .find(|(_, path)| *path != header)
        .map(|(_, path)| path.clone())?;
    Some((header, data))
}

fn convert_standard_to_cnf(source: &Path, dest: &Path) -> Result<usize, String> {
    let mut converted = 0;
    for container_dir in container_dirs(source) {
        let name = file_name_str(&container_dir).to_owned();
        let Some((container, hash)) = name.split_once('~') else {
            continue;
        };
        let (container, hash) = (container.trim(), hash.trim());
        if container.is_empty() || hash.is_empty() {
            continue;
        }
        let Some(version_dir) = newest_version_dir(&container_dir) else {
            continue;
        };
        let manifest = fs::read(version_dir.join("manifest"))
            .ok()
            .and_then(|data| parse_save_manifest(&data));
        let Some((header, data)) = blob_files(&version_dir, manifest.as_ref()) else {
            continue;
        };
        let out = dest.join(hash).join("v1");
        fs::create_dir_all(&out)
            .map_err(|error| format!("Could not create {}: {error}", out.display()))?;
        fs::copy(&header, out.join("0"))
            .map_err(|error| format!("Could not copy {}: {error}", header.display()))?;
        fs::copy(&data, out.join("1"))
            .map_err(|error| format!("Could not copy {}: {error}", data.display()))?;
        let display = manifest
            .as_ref()
            .map(|manifest| manifest.display.trim())
            .filter(|display| !display.is_empty())
            .unwrap_or(container);
        fs::write(out.join("manifest"), cnf_manifest_bytes(container, display))
            .map_err(|error| format!("Could not write {}: {error}", out.display()))?;
        converted += 1;
    }
    Ok(converted)
}

fn cnf_containers(root: &Path) -> Vec<(PathBuf, String, SaveManifest)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return out;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    for hash_dir in paths {
        let hash = file_name_str(&hash_dir).to_owned();
        if hash.contains('~') {
            continue;
        }
        let Some(version_dir) = newest_version_dir(&hash_dir) else {
            continue;
        };
        let Some(manifest) = fs::read(version_dir.join("manifest"))
            .ok()
            .and_then(|data| parse_save_manifest(&data))
        else {
            continue;
        };
        if manifest.cnf
            && manifest
                .blobs
                .iter()
                .any(|blob| blob.eq_ignore_ascii_case("Save Game Header"))
            && manifest
                .blobs
                .iter()
                .any(|blob| blob.eq_ignore_ascii_case("Save Game Data"))
        {
            out.push((version_dir, hash, manifest));
        }
    }
    out
}

fn convert_cnf_to_standard(source: &Path, dest: &Path) -> Result<usize, String> {
    let mut converted = 0;
    for (version_dir, hash, manifest) in cnf_containers(source) {
        let container = manifest.name.trim();
        if container.is_empty() || hash.is_empty() {
            continue;
        }
        let Some((header, data)) = blob_files(&version_dir, Some(&manifest)) else {
            continue;
        };
        let out = dest
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join(format!("{container}~{hash}"))
            .join("v1");
        fs::create_dir_all(&out)
            .map_err(|error| format!("Could not create {}: {error}", out.display()))?;
        fs::copy(&data, out.join("0"))
            .map_err(|error| format!("Could not copy {}: {error}", data.display()))?;
        fs::copy(&header, out.join("1"))
            .map_err(|error| format!("Could not copy {}: {error}", header.display()))?;
        let display = if manifest.display.trim().is_empty() {
            container
        } else {
            manifest.display.trim()
        };
        fs::write(
            out.join("manifest"),
            standard_manifest_bytes(container, display),
        )
        .map_err(|error| format!("Could not write {}: {error}", out.display()))?;
        converted += 1;
    }
    Ok(converted)
}

fn convert_save_layout(source: &Path, dest_folder: &Path) -> Result<Option<PathBuf>, String> {
    if is_cnf_v2_save_folder(dest_folder) {
        if container_dirs(source).is_empty() {
            return Ok(None);
        }
        let out = temp_path("saves-cnf");
        fs::create_dir_all(&out)
            .map_err(|error| format!("Could not create {}: {error}", out.display()))?;
        let count = convert_standard_to_cnf(source, &out);
        match count {
            Ok(0) => {
                let _ = fs::remove_dir_all(&out);
                Err("No compatible save containers were found to convert for CNF 2.0.".to_owned())
            }
            Ok(_) => Ok(Some(out)),
            Err(error) => {
                let _ = fs::remove_dir_all(&out);
                Err(error)
            }
        }
    } else if !cnf_containers(source).is_empty() {
        let out = temp_path("saves-standard");
        fs::create_dir_all(&out)
            .map_err(|error| format!("Could not create {}: {error}", out.display()))?;
        let count = convert_cnf_to_standard(source, &out);
        match count {
            Ok(0) => {
                let _ = fs::remove_dir_all(&out);
                Err("No compatible save containers were found to convert.".to_owned())
            }
            Ok(_) => Ok(Some(out)),
            Err(error) => {
                let _ = fs::remove_dir_all(&out);
                Err(error)
            }
        }
    } else {
        Ok(None)
    }
}

/// GTA's language setting in `SettingsProfileSettings` is the joaat hash of a short code such as
/// `en` or `fr`, stored as the `$data` string of key `$0x4b62d3b2`.
fn joaat_lower(text: &str) -> u32 {
    let mut hash: u32 = 0;
    for byte in text.bytes() {
        let byte = byte.to_ascii_lowercase() as u32;
        hash = hash.wrapping_add(byte);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > haystack.len() || needle.is_empty() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}

pub(crate) const GAME_LANGUAGE_CODES: [&str; 14] = [
    "en", "fr", "de", "it", "es", "es-mx", "pt", "pt-br", "ru", "pl", "ko", "ja", "zh-cn", "zh-tw",
];

fn profile_language_range(data: &[u8]) -> Option<std::ops::Range<usize>> {
    const KEY: &[u8] = b"\"$0x4b62d3b2\"";
    const DATA: &[u8] = b"\"$data\"";
    let key_at = find_bytes(data, KEY, 0)?;
    let data_at = find_bytes(data, DATA, key_at)?;
    let hex_at = find_bytes(data, b"0x", data_at)?;
    let start = hex_at + 2;
    let slot = data.get(start..start + 8)?;
    slot.iter()
        .all(u8::is_ascii_hexdigit)
        .then_some(start..start + 8)
}

fn patch_profile_language(data: &mut [u8], code: &str) -> bool {
    let Some(range) = profile_language_range(data) else {
        return false;
    };
    let hash = format!("{:08x}", joaat_lower(code.trim()));
    data[range].copy_from_slice(hash.as_bytes());
    true
}

/// The language currently saved in a profile, when it is one of our choices.
pub(crate) fn current_game_language(save_dir: &Path) -> Option<String> {
    let file = profile_data_file(save_dir)?;
    let data = fs::read(file).ok()?;
    let range = profile_language_range(&data)?;
    let text = std::str::from_utf8(&data[range]).ok()?;
    let hash = u32::from_str_radix(text, 16).ok()?;
    GAME_LANGUAGE_CODES
        .iter()
        .find(|code| joaat_lower(code) == hash)
        .map(|code| (*code).to_owned())
}

fn profile_data_file(save_dir: &Path) -> Option<PathBuf> {
    let blob = |version_dir: &Path| -> Option<PathBuf> {
        let manifest = fs::read(version_dir.join("manifest"))
            .ok()
            .and_then(|data| parse_save_manifest(&data));
        if let Some(manifest) = &manifest
            && let Some(index) = manifest
                .blobs
                .iter()
                .position(|blob| blob.eq_ignore_ascii_case("Save Game Data"))
        {
            let path = version_dir.join(index.to_string());
            if path.is_file() {
                return Some(path);
            }
        }
        ["0", "1"].into_iter().find_map(|name| {
            let path = version_dir.join(name);
            let data = fs::read(&path).ok()?;
            find_bytes(&data, b"\"$0x4b62d3b2\"", 0).map(|_| path)
        })
    };
    let mut best: Option<(i32, PathBuf)> = None;
    // CNF 2.0 layout: direct hash folder with a manifest naming the profile container.
    if let Ok(entries) = fs::read_dir(save_dir) {
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        dirs.sort();
        for hash_dir in dirs {
            let Some(version_dir) = newest_version_dir(&hash_dir) else {
                continue;
            };
            let manifest = fs::read(version_dir.join("manifest"))
                .ok()
                .and_then(|data| parse_save_manifest(&data));
            let is_profile = manifest.as_ref().is_some_and(|manifest| {
                manifest
                    .name
                    .trim()
                    .eq_ignore_ascii_case("SettingsProfileSettings")
            });
            if !is_profile {
                continue;
            }
            let version = file_name_str(&version_dir)
                .strip_prefix(['v', 'V'])
                .and_then(|rest| rest.parse::<i32>().ok())
                .unwrap_or(0);
            if best.as_ref().is_none_or(|(have, _)| version > *have)
                && let Some(path) = blob(&version_dir)
            {
                best = Some((version, path));
            }
        }
    }
    if best.is_some() {
        return best.map(|(_, path)| path);
    }
    // Standard layout, in case the folder has not been converted yet.
    for container in container_dirs(save_dir) {
        if !file_name_str(&container)
            .to_ascii_lowercase()
            .starts_with("settingsprofilesettings~")
        {
            continue;
        }
        let Some(version_dir) = newest_version_dir(&container) else {
            continue;
        };
        let version = file_name_str(&version_dir)
            .strip_prefix(['v', 'V'])
            .and_then(|rest| rest.parse::<i32>().ok())
            .unwrap_or(0);
        if best.as_ref().is_none_or(|(have, _)| version > *have)
            && let Some(path) = blob(&version_dir)
        {
            best = Some((version, path));
        }
    }
    best.map(|(_, path)| path)
}

/// Sets the language stored in the live CNF 2.0 save profile. Returns false when the profile
/// (or its language entry) is not there yet.
fn normalize_language_code(code: &str) -> String {
    let lower = code.trim().to_ascii_lowercase().replace('_', "-");
    match lower.as_str() {
        "en-us" | "en-gb" | "en" => "en",
        "fr-fr" | "fr" => "fr",
        "de-de" | "de" => "de",
        "it-it" | "it" => "it",
        "es-es" | "es" => "es",
        "es-mx" => "es-mx",
        "pt-br" => "pt-br",
        "pt-pt" | "pt" => "pt",
        "ru-ru" | "ru" => "ru",
        "pl-pl" | "pl" => "pl",
        "ko-kr" | "ko" => "ko",
        "ja-jp" | "ja" => "ja",
        "zh-cn" => "zh-cn",
        "zh-tw" => "zh-tw",
        other => other,
    }
    .to_owned()
}

pub(crate) fn set_game_language(save_dir: &Path, code: &str) -> Result<bool, String> {
    let code = normalize_language_code(code);
    if code.is_empty() {
        return Ok(false);
    }
    let Some(file) = profile_data_file(save_dir) else {
        return Ok(false);
    };
    let mut data =
        fs::read(&file).map_err(|error| format!("Could not read {}: {error}", file.display()))?;
    let original = data.clone();
    if !patch_profile_language(&mut data, &code) {
        return Ok(false);
    }
    if data != original {
        store::atomic_write(&file, &data).map_err(|error| error.to_string())?;
    }
    Ok(true)
}

/// Puts a full copy of `from` in the place of `dir`, or leaves `dir` exactly as it was.
fn swap_folder(from: &Path, dir: &Path) -> Result<(), String> {
    // A linked save folder stays a link: its target is what gets replaced.
    let dir = &fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let sibling = |suffix: &str| {
        let mut name = dir.file_name().unwrap_or_default().to_os_string();
        name.push(suffix);
        dir.with_file_name(name)
    };
    let (new, old) = (sibling(".vl-new"), sibling(".vl-old"));
    let changed = |error: io::Error| {
        format!(
            "Could not replace {}: {error}. The saves there were not changed; close the game and try again.",
            dir.display()
        )
    };
    if old.is_dir() && !dir.exists() {
        // A crash between the two renames below: the saves are still in the old folder.
        fs::rename(&old, dir).map_err(changed)?;
    }
    for leftover in [&new, &old] {
        if leftover.exists() {
            fs::remove_dir_all(leftover).map_err(changed)?;
        }
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }
    if let Err(error) = copy_tree(from, &new) {
        let _ = fs::remove_dir_all(&new);
        return Err(error);
    }
    let had_saves = dir.exists();
    if had_saves && let Err(error) = fs::rename(dir, &old) {
        let _ = fs::remove_dir_all(&new);
        return Err(changed(error));
    }
    if let Err(error) = fs::rename(&new, dir) {
        if had_saves {
            let _ = fs::rename(&old, dir);
        }
        let _ = fs::remove_dir_all(&new);
        return Err(changed(error));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

// ------------------------------------------------------------------ helpers

/// Held while a library index is read, changed and written back.
fn library_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn library_root(local_root: &Path, port_id: &str) -> PathBuf {
    local_root.join("saves").join(port_id.trim())
}

fn auto_dir(local_root: &Path, port_id: &str) -> PathBuf {
    library_root(local_root, port_id).join("auto")
}

fn recipe_for<'a>(catalog: &'a Catalog, port_id: &str) -> Option<&'a Recipe> {
    let id = port_id.trim();
    catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
        .map(|runner| &runner.recipe)
        .filter(|recipe| !recipe.id.is_empty())
        .or_else(|| {
            catalog
                .recipes
                .iter()
                .find(|recipe| recipe.id.eq_ignore_ascii_case(id))
        })
}

pub(crate) fn port_name(catalog: &Catalog, id: &str) -> String {
    catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
        .map(|runner| runner.name.trim())
        .filter(|name| !name.is_empty())
        .or_else(|| {
            catalog
                .recipes
                .iter()
                .find(|recipe| recipe.id.eq_ignore_ascii_case(id))
                .map(|recipe| recipe.display.trim())
                .filter(|name| !name.is_empty())
        })
        .unwrap_or(id)
        .to_owned()
}

fn normalize_absolute(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn absolute_path(raw: &str) -> PathBuf {
    let path = PathBuf::from(raw);
    let joined = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&path))
            .unwrap_or(path)
    };
    normalize_absolute(&joined)
}

fn is_inside(full: &Path, root: &Path) -> bool {
    let full = full.to_string_lossy();
    let root = root.to_string_lossy();
    let sep = std::path::MAIN_SEPARATOR;
    let trimmed = root.trim_end_matches(['/', '\\']);
    let prefix = if trimmed.is_empty() {
        sep.to_string()
    } else {
        format!("{trimmed}{sep}")
    };
    if cfg!(target_os = "windows") {
        full.to_lowercase().starts_with(&prefix.to_lowercase())
    } else {
        full.starts_with(&prefix)
    }
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let a = normalize_absolute(&absolute_or_current(a));
    let b = normalize_absolute(&absolute_or_current(b));
    if cfg!(target_os = "windows") {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

fn absolute_or_current(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

fn file_name_str(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_secs() as i64)
        .unwrap_or(0)
}

fn stamp_text(secs: i64) -> String {
    let iso = store::iso_seconds(secs);
    if iso.len() < 19 {
        return "19700101-000000".to_owned();
    }
    format!(
        "{}{}{}-{}{}{}",
        &iso[0..4],
        &iso[5..7],
        &iso[8..10],
        &iso[11..13],
        &iso[14..16],
        &iso[17..19]
    )
}

fn timestamp_millis() -> String {
    let span = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}-{:03}",
        stamp_text(span.as_secs() as i64),
        span.subsec_millis()
    )
}

fn default_name(secs: i64) -> String {
    let iso = store::local_iso(secs);
    let date =
        crate::save_manager::date_text(secs + vl_platform::clock::local_offset_seconds(secs));
    let mut parts = date.split(' ');
    let short = match (parts.next(), parts.next()) {
        (Some(day), Some(month)) => format!("{day} {month}"),
        _ => date,
    };
    if iso.len() >= 16 {
        format!("Save {short} {}", &iso[11..16])
    } else {
        format!("Save {short}")
    }
}

/// Creates the next free archive of this second, so two saves at once never share a file.
fn reserve_archive(dir: &Path, secs: i64) -> Result<String, String> {
    let stamp = stamp_text(secs);
    let mut archive = format!("{stamp}.zip");
    let mut n = 2;
    loop {
        let target = dir.join(&archive);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(_) => return Ok(archive),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                archive = format!("{stamp}-{n}.zip");
                n += 1;
            }
            Err(error) => return Err(format!("Could not create {}: {error}", target.display())),
        }
    }
}

fn new_slot(root: &Path, name: &str, note: &str) -> Result<Value, String> {
    fs::create_dir_all(root)
        .map_err(|error| format!("Could not create {}: {error}", root.display()))?;
    let secs = now_secs();
    let archive = reserve_archive(root, secs)?;
    let id = archive.trim_end_matches(".zip").to_owned();
    let clean_name = name.trim();
    let name = if clean_name.is_empty() {
        default_name(secs)
    } else {
        clean_name.to_owned()
    };
    Ok(json!({
        "id": id,
        "name": name,
        "note": note.trim(),
        "created": store::now_iso(),
        "archive": archive,
        "bytes": 0,
    }))
}

/// Copies saves into a port's library. Returns the name of the new save and its archive.
pub(crate) fn keep_copy(
    local_root: &Path,
    port_id: &str,
    source: &Path,
    name: &str,
    note: &str,
) -> Result<(String, String), String> {
    import_into(&library_root(local_root, port_id), source, name, note)
}

fn import_into(
    root: &Path,
    source: &Path,
    name: &str,
    note: &str,
) -> Result<(String, String), String> {
    if !source.is_dir() && !source.is_file() {
        return Err("That file or folder is not there.".to_owned());
    }
    let mut slot = new_slot(root, name, note)?;
    let target = root.join(text(&slot, "archive"));
    let result = if source.is_dir() && !has_files(source) {
        Err("There are no save files in that folder.".to_owned())
    } else if source.is_dir() {
        zip_dir(&save_base(source), &target)
    } else {
        write_normalized(source, &target)
    };
    if let Err(error) = result {
        let _ = fs::remove_file(&target);
        return Err(error);
    }
    let bytes = file_len(&target);
    if let Some(object) = slot.as_object_mut() {
        object.insert("bytes".to_owned(), json!(bytes));
    }
    add_slot(root, &slot)?;
    Ok((text(&slot, "name"), text(&slot, "archive")))
}

pub(crate) fn load_entries(path: &Path, key: &str) -> Vec<Value> {
    if let Some(entries) =
        store::read_json(path).and_then(|value| value.get(key).and_then(Value::as_array).cloned())
    {
        return entries;
    }
    match fs::read(path) {
        // Unreadable for now (or not there yet): leave the file alone.
        Err(_) => return Vec::new(),
        Ok(_) => {
            let _ = fs::copy(path, path.with_extension("json.broken"));
        }
    }
    // A damaged index must not hide the archives that are still beside it.
    let Some(Ok(files)) = path.parent().map(fs::read_dir) else {
        return Vec::new();
    };
    let mut entries: Vec<Value> = files
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|file| {
            file.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .map(|file| {
            let archive = file_name_str(&file).to_owned();
            let id = archive.trim_end_matches(".zip").to_owned();
            let made = fs::metadata(&file)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |span| span.as_secs() as i64);
            json!({
                "id": id,
                "name": format!("Recovered {id}"),
                "note": "",
                "reason": "recovered backup",
                "created": format!("{}Z", store::iso_seconds(made)),
                "archive": archive,
                "bytes": file_len(&file),
            })
        })
        .collect();
    entries.sort_by_key(|entry| text(entry, "archive"));
    entries
}

fn save_entries(path: &Path, key: &str, entries: &[Value]) -> Result<(), String> {
    let mut root = Map::new();
    root.insert(key.to_owned(), Value::Array(entries.to_vec()));
    let text =
        serde_json::to_string_pretty(&Value::Object(root)).map_err(|error| error.to_string())?;
    store::atomic_write(path, text.as_bytes()).map_err(|error| error.to_string())
}

fn add_slot(root: &Path, slot: &Value) -> Result<(), String> {
    let _guard = library_lock();
    let path = root.join("slots.json");
    let mut entries = load_entries(&path, "slots");
    entries.push(slot.clone());
    save_entries(&path, "slots", &entries)
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn matches_key(entry: &Value, slot: &str) -> bool {
    let needle = slot.trim();
    if needle.is_empty() {
        return false;
    }
    let archive = text(entry, "archive");
    let id = text(entry, "id");
    (!archive.is_empty() && archive.eq_ignore_ascii_case(needle))
        || (!id.is_empty() && id.eq_ignore_ascii_case(needle))
}

fn find_index(entries: &[Value], slot: &str) -> Option<usize> {
    let needle = slot.trim();
    if needle.is_empty() {
        return None;
    }
    entries
        .iter()
        .position(|entry| matches_key(entry, needle))
        .or_else(|| {
            entries.iter().position(|entry| {
                let name = text(entry, "name");
                !name.is_empty() && name.eq_ignore_ascii_case(needle)
            })
        })
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn has_files(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            if has_files(&path) {
                return true;
            }
        } else if path.is_file() {
            return true;
        }
    }
    false
}

fn has_entries(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false)
}

/// The folder to zip: the folder itself, or its single "saves" child.
fn save_base(folder: &Path) -> PathBuf {
    if file_name_str(folder).eq_ignore_ascii_case("saves") {
        return folder.to_path_buf();
    }
    if let Ok(mut entries) = fs::read_dir(folder) {
        let first = entries.next();
        if entries.next().is_none()
            && let Some(entry) = first.and_then(Result::ok)
        {
            let path = entry.path();
            if path.is_dir() && file_name_str(&path).eq_ignore_ascii_case("saves") {
                return path;
            }
        }
    }
    folder.to_path_buf()
}

pub(crate) fn collect_files(root: &Path) -> io::Result<Vec<(PathBuf, PathBuf)>> {
    let mut out = Vec::new();
    collect_files_into(root, Path::new(""), &mut out)?;
    Ok(out)
}

fn collect_files_into(
    root: &Path,
    rel: &Path,
    out: &mut Vec<(PathBuf, PathBuf)>,
) -> io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(root)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let child = rel.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_files_into(&path, &child, out)?;
        } else if file_type.is_file() || path.is_file() {
            out.push((child, path));
        }
    }
    Ok(())
}

fn zip_name(rel: &Path) -> String {
    rel.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn zip_options() -> FileOptions {
    // A save folder can hold a file of more than 4 GB.
    FileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true)
}

fn zip_dir(folder: &Path, target: &Path) -> Result<(), String> {
    let result = (|| {
        let files = collect_files(folder)
            .map_err(|error| format!("Could not read {}: {error}", folder.display()))?;
        let file = File::create(target)
            .map_err(|error| format!("Could not create {}: {error}", target.display()))?;
        let mut writer = ZipWriter::new(file);
        for (rel, path) in files {
            let name = zip_name(&rel);
            if name.is_empty() {
                continue;
            }
            writer
                .start_file(name, zip_options())
                .map_err(|error| format!("Could not write the save archive: {error}"))?;
            let mut input = File::open(&path)
                .map_err(|error| format!("Could not open {}: {error}", path.display()))?;
            io::copy(&mut input, &mut writer)
                .map_err(|error| format!("Could not write the save archive: {error}"))?;
        }
        writer
            .finish()
            .map_err(|error| format!("Could not finish the save archive: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

/// Rewrites an archive with its one "saves" folder removed, and no traversal paths.
fn write_normalized(source: &Path, target: &Path) -> Result<(), String> {
    let result: Result<(), String> = (|| {
        let file = File::open(source)
            .map_err(|error| format!("That archive could not be opened: {error}"))?;
        if file.metadata().map(|meta| meta.len() == 0).unwrap_or(false) {
            return Err("That archive is empty.".to_owned());
        }
        let mut archive = ZipArchive::new(file)
            .map_err(|error| format!("That archive could not be read: {error}"))?;
        if archive.is_empty() {
            return Err("That archive is empty.".to_owned());
        }

        let mut names: Vec<(usize, String)> = Vec::new();
        for index in 0..archive.len() {
            let entry = archive
                .by_index(index)
                .map_err(|error| format!("That archive could not be read: {error}"))?;
            if entry.name().is_empty() || entry.is_dir() {
                continue;
            }
            names.push((index, entry.name().replace('\\', "/")));
        }

        let prefix = !names.is_empty()
            && names.iter().all(|(_, name)| {
                name.get(..6)
                    .is_some_and(|head| head.eq_ignore_ascii_case("saves/"))
            });

        let file = File::create(target)
            .map_err(|error| format!("Could not create {}: {error}", target.display()))?;
        let mut output = ZipWriter::new(file);
        let mut written = 0usize;
        for (index, name) in names {
            let mut name = name;
            if prefix {
                name = name[6..].to_owned();
            }
            let name = name.trim_start_matches('/');
            if name.is_empty() || !safe_zip_name(name) {
                continue;
            }
            let mut entry = archive
                .by_index(index)
                .map_err(|error| format!("That archive could not be read: {error}"))?;
            output
                .start_file(name, zip_options())
                .map_err(|error| format!("Could not write the save archive: {error}"))?;
            io::copy(&mut entry, &mut output)
                .map_err(|error| format!("Could not write the save archive: {error}"))?;
            written += 1;
        }
        if written == 0 {
            return Err("That archive has no save files in it.".to_owned());
        }
        output
            .finish()
            .map_err(|error| format!("Could not finish the save archive: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

fn safe_zip_name(name: &str) -> bool {
    !name.starts_with('/')
        && !(name.len() > 1 && name.as_bytes()[1] == b':')
        && !name.split('/').any(|part| part == "..")
}

fn extract_zip(source: &Path, dest: &Path) -> Result<(), String> {
    let file =
        File::open(source).map_err(|error| format!("That archive could not be opened: {error}"))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("That archive could not be read: {error}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("That archive could not be read: {error}"))?;
        let Some(relative) = store::safe_zip_path(entry.name()) else {
            return Err("That archive has a file outside its folders.".to_owned());
        };
        let out = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&out)
                .map_err(|error| format!("Could not create {}: {error}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
        }
        let mut target = File::create(&out)
            .map_err(|error| format!("Could not create {}: {error}", out.display()))?;
        io::copy(&mut entry, &mut target)
            .map_err(|error| format!("Could not extract {}: {error}", out.display()))?;
    }
    Ok(())
}

/// Takes the shared saves along to a new output folder, also when it is on another drive.
pub fn move_shared(old_output: &Path, new_output: &Path) -> Result<(), String> {
    let (old, new) = (
        old_output.join("shared-saves"),
        new_output.join("shared-saves"),
    );
    if !old.is_dir() || new.exists() {
        return Ok(());
    }
    fs::create_dir_all(new_output)
        .map_err(|error| format!("Could not create {}: {error}", new_output.display()))?;
    if fs::rename(&old, &new).is_ok() {
        return Ok(());
    }
    // Copied under another name first, so a copy that stops halfway is never taken for the saves.
    let half = new_output.join("shared-saves.part");
    copy_tree(&old, &half)?;
    fs::rename(&half, &new)
        .map_err(|error| format!("Could not create {}: {error}", new.display()))?;
    // The old copy is only spare now.
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let files = collect_files(from)
        .map_err(|error| format!("Could not read {}: {error}", from.display()))?;
    for (rel, path) in files {
        let target = to.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
        }
        fs::copy(&path, &target)
            .map_err(|error| format!("Could not copy {}: {error}", path.display()))?;
    }
    Ok(())
}

fn copy_overwrite(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| format!("Could not write {}: {error}", to.display()))
}

fn temp_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("vl-{tag}-{}-{nanos}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::Reporter;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn temp_root(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "vl-saves-test-{tag}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn reporter() -> Reporter {
        let (tx, _rx) = channel();
        Reporter::new(tx, "saves", None)
    }

    fn settings_for(workspace: &Path) -> Settings {
        Settings::parse(&format!(
            "{{\"workspaceRoot\":{}}}",
            json!(workspace.to_string_lossy())
        ))
        .unwrap()
    }

    fn catalog_for(ports: &[(&str, &str, &str)]) -> Catalog {
        Catalog {
            recipes: ports
                .iter()
                .map(|(id, saves, display)| Recipe {
                    id: (*id).to_owned(),
                    saves: (*saves).to_owned(),
                    display: (*display).to_owned(),
                    ..Default::default()
                })
                .collect(),
            runners: Vec::new(),
        }
    }

    fn zip_files(path: &Path, files: &[(&str, &str)]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        for (name, content) in files {
            writer.start_file(*name, zip_options()).unwrap();
            std::io::Write::write_all(&mut writer, content.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    fn read_zip(path: &Path) -> Vec<(String, String)> {
        let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
        let mut out = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            if entry.is_dir() {
                continue;
            }
            let mut content = String::new();
            std::io::Read::read_to_string(&mut entry, &mut content).unwrap();
            out.push((entry.name().to_owned(), content));
        }
        out.sort();
        out
    }

    #[test]
    #[ignore = "downloads a pre-made save"]
    fn a_pre_made_save_is_downloaded_when_it_is_added() {
        let root = temp_root("premade");
        let assets = AssetLayout::from_root(root.join("assets"));
        add_premade(
            &root,
            &Settings::default(),
            &Catalog::default(),
            Some(&assets),
            "demo",
            "Chapter 1 - Jason House",
        )
        .unwrap();
        let library = library_root(&root, "demo");
        assert_eq!(load_entries(&library.join("slots.json"), "slots").len(), 1);
        assert!(!library.join("premade-download.zip").exists());
    }

    #[test]
    fn zip_names_are_safe() {
        assert!(safe_zip_name("saves/file.txt"));
        assert!(safe_zip_name("a/b/c"));
        assert!(!safe_zip_name("/absolute"));
        assert!(!safe_zip_name("C:/windows"));
        assert!(!safe_zip_name("a/../b"));
        assert!(!safe_zip_name(".."));
    }

    #[test]
    fn save_base_strips_only_single_saves_wrapper() {
        let root = temp_root("base");
        let saves = root.join("Saves");
        fs::create_dir_all(&saves).unwrap();
        assert_eq!(save_base(&saves), saves);

        let parent = root.join("wrapper");
        fs::create_dir_all(parent.join("saves")).unwrap();
        assert_eq!(save_base(&parent), parent.join("saves"));

        let mixed = root.join("mixed");
        fs::create_dir_all(mixed.join("saves")).unwrap();
        fs::write(mixed.join("extra.txt"), "x").unwrap();
        assert_eq!(save_base(&mixed), mixed);

        let other = root.join("other");
        fs::create_dir_all(other.join("profile")).unwrap();
        assert_eq!(save_base(&other), other);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn write_normalized_strips_saves_prefix_and_unsafe_entries() {
        let root = temp_root("normalize");
        let source = root.join("source.zip");
        zip_files(
            &source,
            &[
                ("saves/a.txt", "one"),
                ("saves/sub/b.txt", "two"),
                ("saves/../evil.txt", "bad"),
            ],
        );
        let target = root.join("target.zip");
        write_normalized(&source, &target).unwrap();
        let entries = read_zip(&target);
        assert_eq!(
            entries,
            vec![
                ("a.txt".to_owned(), "one".to_owned()),
                ("sub/b.txt".to_owned(), "two".to_owned()),
            ]
        );

        let empty = root.join("empty.zip");
        ZipWriter::new(File::create(&empty).unwrap())
            .finish()
            .unwrap();
        assert_eq!(
            write_normalized(&empty, &root.join("out.zip")),
            Err("That archive is empty.".to_owned())
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn save_dir_follows_the_folder_the_port_really_uses() {
        let root = temp_root("savesreal");
        let workspace = root.join("ports");
        let settings = settings_for(&workspace);
        let mut catalog = catalog_for(&[("demo", "app/new/7952987A/saves", "Demo")]);
        let recipe = catalog
            .recipes
            .iter_mut()
            .chain(catalog.runners.iter_mut().map(|runner| &mut runner.recipe))
            .find(|recipe| recipe.id == "demo")
            .unwrap();
        for (key, value) in [
            ("savesFirst", json!(["app/data/7952987A/saves"])),
            ("savesKept", json!("app/old/7952987A/saves")),
            ("dataEnv", json!("DEMO_DATA_DIR")),
        ] {
            recipe.extra.insert(key.to_owned(), value);
        }
        let recipe = recipe.clone();
        let port = normalize_absolute(&workspace.join("demo"));
        let at = |name: &str| port.join("app").join(name).join("7952987A").join("saves");
        let found = |settings: &Settings| save_dir(&root, settings, &catalog, "demo");
        assert_eq!(found(&settings), at("new"));

        fs::create_dir_all(at("old")).unwrap();
        assert_eq!(found(&settings), at("new"));
        fs::write(at("old").join("slot"), b"x").unwrap();
        assert_eq!(found(&settings), at("old"));
        fs::create_dir_all(at("new")).unwrap();
        fs::write(at("new").join("slot"), b"x").unwrap();
        assert_eq!(found(&settings), at("new"));
        fs::create_dir_all(port.join("app/data")).unwrap();
        assert_eq!(found(&settings), at("data"));

        let data = root.join("mine");
        let options = json!({"DEMO_DATA_DIR": "1", "DEMO_DATA_DIR:value": data.to_string_lossy()});
        store::save_options(&root, &settings, "demo", options.as_object().unwrap()).unwrap();
        assert_eq!(
            found(&settings),
            normalize_absolute(&data.join("7952987A").join("saves"))
        );

        let pick = |folder: &Path| {
            Settings::parse(
                &json!({
                    "workspaceRoot": workspace.to_string_lossy(),
                    "saveOverrides": {"demo": folder.to_string_lossy()}
                })
                .to_string(),
            )
            .unwrap()
        };
        assert!(chosen_data_folder(&root, &settings, "demo", &recipe).is_none());
        let chosen = pick(&root.join("other/7952987A/saves"));
        assert_eq!(
            chosen_data_folder(&root, &chosen, "demo", &recipe),
            Some(Ok((
                "DEMO_DATA_DIR".to_owned(),
                normalize_absolute(&root.join("other"))
            )))
        );
        // Newer saves in the port's own folder are offered once per picked folder.
        let left = |settings: &Settings| saves_left_behind(&root, settings, "demo", &recipe);
        let own = data.join("7952987A").join("saves");
        assert_eq!(left(&chosen), None);
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("slot"), b"new").unwrap();
        assert_eq!(left(&chosen), Some(normalize_absolute(&own)));
        fs::write(root.join("settings.json"), chosen.to_json_pretty()).unwrap();
        let asked = set_asked_about_saves(&root, "demo", true).unwrap();
        assert_eq!(left(&asked), None);
        let again = set_asked_about_saves(&root, "demo", false).unwrap();
        assert!(left(&again).is_some());
        import_saves(&root, &again, &catalog, "demo", &own, &reporter()).unwrap();
        assert_eq!(left(&again), None);
        assert!(own.join("slot").is_file());
        assert!(root.join("other/7952987A/saves/slot").is_file());

        let odd = pick(&root.join("other"));
        assert!(matches!(
            chosen_data_folder(&root, &odd, "demo", &recipe),
            Some(Err(_))
        ));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn save_dir_honours_override_recipe_and_containment() {
        let root = temp_root("savedir");
        let workspace = root.join("ports");
        let settings = settings_for(&workspace);
        let catalog = catalog_for(&[("demo", "app/data/saves", "Demo")]);

        let good = save_dir(&root, &settings, &catalog, "demo");
        assert_eq!(
            good,
            normalize_absolute(&workspace.join("demo").join("app/data/saves"))
        );

        let chosen = root.join("chosen");
        let override_settings = Settings::parse(&format!(
            "{{\"workspaceRoot\":{},\"saveOverrides\":{{\"DEMO\":{}}}}}",
            json!(workspace.to_string_lossy()),
            json!(chosen.to_string_lossy())
        ))
        .unwrap();
        assert_eq!(
            save_dir(&root, &override_settings, &catalog, "demo"),
            normalize_absolute(&chosen)
        );

        let escape = catalog_for(&[("demo", "../../outside", "Demo")]);
        assert_eq!(
            save_dir(&root, &settings, &escape, "demo"),
            normalize_absolute(&workspace.join("demo").join("game").join("Saves"))
        );

        let default = catalog_for(&[("demo", "", "Demo")]);
        assert_eq!(
            save_dir(&root, &settings, &default, "demo"),
            normalize_absolute(&workspace.join("demo").join("game").join("Saves"))
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unsafe_save_folders_and_bad_archives_leave_user_data_intact() {
        let root = temp_root("guards");
        let local = root.join("local");
        fs::create_dir_all(&local).unwrap();
        let catalog = catalog_for(&[("demo", "game/Saves", "Demo")]);
        for bad in [&local, &store::output_root(&local, &Settings::empty())] {
            let error = set_save_folder(&local, &catalog, "demo", Some(&bad.to_string_lossy()))
                .expect_err("protected folders must be refused as save folders");
            assert!(error.contains("Pick a saves folder"), "{error}");
        }

        let live = root.join("live-saves");
        fs::create_dir_all(&live).unwrap();
        fs::write(live.join("keep.txt"), "precious").unwrap();
        let broken = root.join("broken.zip");
        fs::write(&broken, b"not a zip").unwrap();
        assert!(replace_save_dir_from_source(&live, &broken).is_err());
        assert_eq!(
            fs::read_to_string(live.join("keep.txt")).unwrap(),
            "precious"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cnf_v2_restores_standard_saves_in_its_game_save_layout() {
        let root = temp_root("cnf-layout");
        let header = {
            let mut data = vec![0u8; 296];
            data[16..24].copy_from_slice(&1_796_000_000_i64.to_le_bytes());
            data[24..28].copy_from_slice(&((0.2_f64 * 4_294_967_296.0) as u32).to_le_bytes());
            let units: Vec<u16> = "Reward".encode_utf16().collect();
            for (index, unit) in units.iter().enumerate() {
                let offset = 36 + index * 2;
                data[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
            }
            data
        };
        let data = b"save data".to_vec();
        let source = root.join("standard");
        let version = source
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join("SARC0000~f3a9b4e1a0576c96")
            .join("v17");
        fs::create_dir_all(&version).unwrap();
        fs::write(version.join("0"), &data).unwrap();
        fs::write(version.join("1"), &header).unwrap();
        fs::write(
            version.join("manifest"),
            standard_manifest_bytes("SARC0000", "SARC0000"),
        )
        .unwrap();

        let cnf = root
            .join("GameSave")
            .join("000900002C4E0001")
            .join("scid-00000000-0000-0000-0000-00007952987a");
        fs::create_dir_all(&cnf).unwrap();
        fs::write(cnf.join("stale.txt"), "old").unwrap();
        replace_save_dir_from_source(&cnf, &source).unwrap();

        let out = cnf.join("f3a9b4e1a0576c96").join("v1");
        assert_eq!(fs::read(out.join("0")).unwrap(), header);
        assert_eq!(fs::read(out.join("1")).unwrap(), data);
        assert!(!cnf.join("stale.txt").exists());
        assert!(!cnf.join("0009000000000001").exists());
        let manifest = parse_save_manifest(&fs::read(out.join("manifest")).unwrap()).unwrap();
        assert!(manifest.cnf);
        assert_eq!(manifest.name, "SARC0000");
        assert_eq!(manifest.blobs, ["Save Game Header", "Save Game Data"]);
        let summary = crate::save_progress::scan_folder(&cnf);
        assert_eq!(summary.title, "Reward");
        assert!((summary.progress - 0.2).abs() < 0.001);

        // A saved CNF folder already in CNF format is restored unchanged.
        let already = root
            .join("GameSave")
            .join("000900002C4E0001")
            .join("scid-00000000-0000-0000-0000-00007952987a");
        replace_save_dir_from_source(&already, &cnf).unwrap();
        assert_eq!(
            fs::read(already.join("f3a9b4e1a0576c96").join("v1").join("0")).unwrap(),
            header
        );

        // Restoring CNF saves into another port converts them back to the standard layout.
        let other = root.join("other").join("game").join("Saves");
        replace_save_dir_from_source(&other, &cnf).unwrap();
        let converted = other
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join("SARC0000~f3a9b4e1a0576c96")
            .join("v1");
        assert_eq!(fs::read(converted.join("0")).unwrap(), data);
        assert_eq!(fs::read(converted.join("1")).unwrap(), header);
        let manifest = parse_save_manifest(&fs::read(converted.join("manifest")).unwrap()).unwrap();
        assert!(!manifest.cnf);
        assert_eq!(manifest.blobs, ["Save Game Data", "Save Game Header"]);
        assert!(!other.join("f3a9b4e1a0576c96").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cnf_v2_profile_language_follows_the_option() {
        assert_eq!(joaat_lower("en"), 0x0865_9ed8);
        assert_eq!(joaat_lower("fr"), 0xaa17_6149);
        let root = temp_root("cnf-language");
        let saves = root
            .join("GameSave")
            .join("000900002C4E0001")
            .join("scid-00000000-0000-0000-0000-00007952987a");
        let version = saves.join("0b4e25fca06268d0").join("v1");
        fs::create_dir_all(&version).unwrap();
        fs::write(
            version.join("manifest"),
            cnf_manifest_bytes("SettingsProfileSettings", "SettingsProfileSettings"),
        )
        .unwrap();
        fs::write(version.join("0"), vec![0u8; 296]).unwrap();
        let profile = b"ASAV\0\0\0{\r\n\t\"$0x8c1c3948\": {\r\n\t\t\"$0x6b34fe60\": {\r\n\t\t\t\"$0x4b62d3b2\": {\r\n\t\t\t\t\"$data\": \"0xaa176149\"\r\n\t\t\t}\r\n\t\t}\r\n\t}\r\n}";
        fs::write(version.join("1"), profile).unwrap();

        assert_eq!(current_game_language(&saves).as_deref(), Some("fr"));
        assert!(set_game_language(&saves, "en").unwrap());
        let changed = fs::read(version.join("1")).unwrap();
        assert_eq!(changed.len(), profile.len());
        assert!(changed.windows(10).any(|part| part == b"0x08659ed8"));
        assert!(!changed.windows(10).any(|part| part == b"0xaa176149"));
        assert_eq!(current_game_language(&saves).as_deref(), Some("en"));
        assert!(set_game_language(&saves, "fr").unwrap());
        assert_eq!(fs::read(version.join("1")).unwrap(), profile);
        assert!(!set_game_language(&root.join("empty"), "en").unwrap());

        // The same profile in the standard port layout (VODKA, Suspect, ...) is patched too.
        let standard = root.join("standard");
        let container = standard
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join("SettingsProfileSettings~0b4e25fca06268d0")
            .join("v5");
        fs::create_dir_all(&container).unwrap();
        fs::write(
            container.join("manifest"),
            standard_manifest_bytes("SettingsProfileSettings", "SettingsProfileSettings"),
        )
        .unwrap();
        fs::write(container.join("0"), profile).unwrap();
        fs::write(container.join("1"), vec![0u8; 296]).unwrap();
        assert_eq!(
            current_game_language(&standard).as_deref(),
            Some("fr"),
            "standard layout detected too"
        );
        assert!(set_game_language(&standard, "zh-CN").unwrap());
        let changed = fs::read(container.join("0")).unwrap();
        assert!(changed.windows(10).any(|part| part == b"0x137fa7ac"));
        assert!(!changed.windows(10).any(|part| part == b"0xaa176149"));
        assert_eq!(current_game_language(&standard).as_deref(), Some("zh-cn"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn shared_saves_move_with_the_output_folder() {
        let root = temp_root("move-shared");
        let (old, new) = (root.join("old"), root.join("new"));
        fs::create_dir_all(old.join("shared-saves/demo")).unwrap();
        fs::write(old.join("shared-saves/demo/a.sav"), "one").unwrap();
        move_shared(&old, &new).unwrap();
        let moved = new.join("shared-saves/demo/a.sav");
        assert_eq!(fs::read_to_string(&moved).unwrap(), "one");
        assert!(!old.join("shared-saves").exists());
        // Saves that are already in the new place are never replaced.
        fs::create_dir_all(old.join("shared-saves/demo")).unwrap();
        fs::write(old.join("shared-saves/demo/a.sav"), "two").unwrap();
        move_shared(&old, &new).unwrap();
        assert_eq!(fs::read_to_string(&moved).unwrap(), "one");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn library_actions_round_trip() {
        let root = temp_root("actions");
        let local = root.join("local");
        let workspace = root.join("ports");
        let settings = settings_for(&workspace);
        let catalog = catalog_for(&[
            ("demo", "game/Saves", "Demo"),
            ("other", "game/Saves", "Other"),
        ]);
        let progress = reporter();

        let demo_saves = normalize_absolute(&workspace.join("demo").join("game").join("Saves"));
        fs::create_dir_all(demo_saves.join("sub")).unwrap();
        fs::write(demo_saves.join("a.txt"), "one").unwrap();
        fs::write(demo_saves.join("sub").join("b.txt"), "two").unwrap();

        // capture
        let message = capture(
            &local, &settings, &catalog, "demo", "First", "my note", &progress,
        )
        .unwrap();
        assert!(message.contains("First"), "{message}");
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        assert_eq!(slots.len(), 1);
        let archive = text(&slots[0], "archive");
        assert!(archive.ends_with(".zip"));
        assert_eq!(text(&slots[0], "note"), "my note");
        assert!(slots[0].get("bytes").and_then(Value::as_u64).unwrap() > 0);
        let archive_path = local.join("saves/demo").join(&archive);
        assert_eq!(
            read_zip(&archive_path),
            vec![
                ("a.txt".to_owned(), "one".to_owned()),
                ("sub/b.txt".to_owned(), "two".to_owned()),
            ]
        );

        // capture with no saves
        assert_eq!(
            capture(&local, &settings, &catalog, "empty", "", "", &progress),
            Err("This port has no saves to keep yet.".to_owned())
        );

        // restore replaces saves and backs up the previous ones
        fs::write(demo_saves.join("a.txt"), "changed").unwrap();
        fs::remove_file(demo_saves.join("sub").join("b.txt")).unwrap();
        let restored =
            apply_slot(&local, &settings, &catalog, "demo", &archive, &progress).unwrap();
        assert!(restored.contains("First"), "{restored}");
        assert_eq!(fs::read_to_string(demo_saves.join("a.txt")).unwrap(), "one");
        assert_eq!(
            fs::read_to_string(demo_saves.join("sub").join("b.txt")).unwrap(),
            "two"
        );
        assert!(
            local
                .join("output/saves")
                .read_dir()
                .map(|mut entries| entries.next().is_some())
                .unwrap_or(false)
        );

        // export
        let exported = root.join("exported.zip");
        export_slot(&local, &settings, &catalog, "demo", &archive, &exported).unwrap();
        assert_eq!(read_zip(&exported), read_zip(&archive_path));
        assert!(
            export_saves_zip(&local, &settings, &catalog, "demo")
                .unwrap()
                .ends_with(".zip")
        );

        // import zip and folder
        let imported = import(
            &local, &settings, &catalog, "demo", &exported, "Imported", "", &progress,
        )
        .unwrap();
        assert!(imported.contains("Imported"), "{imported}");
        let folder = root.join("manual");
        fs::create_dir_all(folder.join("saves")).unwrap();
        fs::write(folder.join("saves").join("x.txt"), "x").unwrap();
        import(
            &local,
            &settings,
            &catalog,
            "demo",
            &folder,
            "From folder",
            "n",
            &progress,
        )
        .unwrap();
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        assert_eq!(slots.len(), 3);
        let folder_slot = slots
            .iter()
            .find(|slot| text(slot, "name") == "From folder")
            .unwrap();
        assert_eq!(
            read_zip(&local.join("saves/demo").join(text(folder_slot, "archive"))),
            vec![("x.txt".to_owned(), "x".to_owned())]
        );
        assert_eq!(
            import(
                &local,
                &settings,
                &catalog,
                "demo",
                &root.join("missing.zip"),
                "x",
                "",
                &progress
            ),
            Err("That file or folder is not there.".to_owned())
        );
        let empty_zip = root.join("empty.zip");
        ZipWriter::new(File::create(&empty_zip).unwrap())
            .finish()
            .unwrap();
        assert_eq!(
            import(
                &local, &settings, &catalog, "demo", &empty_zip, "x", "", &progress
            ),
            Err("That archive is empty.".to_owned())
        );

        // rename
        rename_slot(
            &local, &settings, &catalog, "demo", &archive, "Renamed", "new note",
        )
        .unwrap();
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        let renamed = slots
            .iter()
            .find(|slot| text(slot, "archive") == archive)
            .unwrap();
        assert_eq!(text(renamed, "name"), "Renamed");
        assert_eq!(text(renamed, "note"), "new note");

        // pre-made and other-port saves
        let assets_root = root.join("assets");
        let premade_zip = assets_root.join("Saves").join("common").join("Premade.zip");
        zip_files(&premade_zip, &[("saves/p1.txt", "p")]);
        let layout = AssetLayout::from_root(&assets_root);
        let premade_msg = add_premade(
            &local,
            &settings,
            &catalog,
            Some(&layout),
            "demo",
            "Premade",
        )
        .unwrap();
        assert!(premade_msg.contains("Premade"), "{premade_msg}");
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        let premade_slot = slots
            .iter()
            .find(|slot| text(slot, "name") == "Premade")
            .unwrap();
        assert_eq!(text(premade_slot, "note"), "Pre-made save.");
        assert_eq!(
            read_zip(&local.join("saves/demo").join(text(premade_slot, "archive"))),
            vec![("p1.txt".to_owned(), "p".to_owned())]
        );

        let other_saves = normalize_absolute(&workspace.join("other").join("game").join("Saves"));
        fs::create_dir_all(&other_saves).unwrap();
        fs::write(other_saves.join("o.txt"), "other").unwrap();
        capture(
            &local,
            &settings,
            &catalog,
            "other",
            "Other Save",
            "",
            &progress,
        )
        .unwrap();
        let other_slots = load_entries(&local.join("saves/other/slots.json"), "slots");
        let other_archive = text(&other_slots[0], "archive");
        let other_msg =
            add_other(&local, &settings, &catalog, "demo", "other", &other_archive).unwrap();
        assert!(other_msg.contains("Other Save"), "{other_msg}");
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        assert!(slots.iter().any(|slot| text(slot, "name") == "Other Save"));

        // automatic backups keep the newest entries
        for (index, reason) in ["first", "second", "third"].iter().enumerate() {
            fs::write(demo_saves.join("a.txt"), format!("auto {index}")).unwrap();
            assert!(
                auto_backup(&local, &settings, &catalog, "demo", reason, 2)
                    .unwrap()
                    .is_some()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let autos = load_entries(&local.join("saves/demo/auto/backups.json"), "backups");
        assert_eq!(autos.len(), 2);
        assert!(autos.iter().all(|entry| text(entry, "reason") != "first"));
        assert_eq!(
            fs::read_dir(local.join("saves/demo/auto")).unwrap().count(),
            3
        );
        let auto_archive = text(&autos[0], "archive");
        let auto_msg = apply_auto(
            &local,
            &settings,
            &catalog,
            "demo",
            &auto_archive,
            &progress,
        )
        .unwrap();
        assert!(auto_msg.contains("Restored the backup"), "{auto_msg}");
        let auto_export = root.join("auto-export.zip");
        export_auto(&local, &settings, "demo", &auto_archive, &auto_export).unwrap();
        assert!(auto_export.is_file());
        delete_auto(&local, &settings, "demo", &auto_archive).unwrap();
        assert_eq!(
            load_entries(&local.join("saves/demo/auto/backups.json"), "backups").len(),
            1
        );

        // export/import saves folder
        let exported_zip = export_saves_zip(&local, &settings, &catalog, "demo").unwrap();
        let previous = fs::read_to_string(demo_saves.join("a.txt")).unwrap();
        let import_folder = root.join("replace");
        fs::create_dir_all(&import_folder).unwrap();
        fs::write(import_folder.join("r.txt"), "replacement").unwrap();
        let backup = import_saves(
            &local,
            &settings,
            &catalog,
            "demo",
            &import_folder,
            &progress,
        )
        .unwrap();
        assert!(!backup.is_empty());
        assert_eq!(
            fs::read_to_string(demo_saves.join("r.txt")).unwrap(),
            "replacement"
        );
        assert!(!demo_saves.join("a.txt").exists());
        let backup_zip = import_saves(
            &local,
            &settings,
            &catalog,
            "demo",
            Path::new(exported_zip.as_str()),
            &progress,
        )
        .unwrap();
        assert!(!backup_zip.is_empty());
        assert_eq!(
            fs::read_to_string(demo_saves.join("a.txt")).unwrap(),
            previous
        );
        assert_eq!(
            import_saves(&local, &settings, &catalog, "demo", &demo_saves, &progress),
            Err("That is the save folder itself.".to_owned())
        );

        // save folder override settings
        let updated = set_save_folder(&local, &catalog, "demo", Some("C:/chosen")).unwrap();
        assert_eq!(
            updated
                .raw("saveOverrides")
                .and_then(Value::as_object)
                .map(|map| map.len()),
            Some(1)
        );
        let updated = set_save_folder(&local, &catalog, "DEMO", Some("C:/second")).unwrap();
        let overrides = updated
            .raw("saveOverrides")
            .and_then(Value::as_object)
            .unwrap();
        assert_eq!(overrides.len(), 1);
        assert_eq!(
            overrides.get("DEMO").and_then(Value::as_str),
            Some("C:/second")
        );
        let cleared = set_save_folder(&local, &catalog, "demo", None).unwrap();
        assert!(
            cleared
                .raw("saveOverrides")
                .and_then(Value::as_object)
                .is_some_and(|map| map.is_empty())
        );
        let reloaded = store::load_settings(&local);
        assert!(reloaded.raw("saveOverrides").is_some());

        // delete a slot
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        let other_slot = slots
            .iter()
            .find(|slot| text(slot, "name") == "Other Save")
            .unwrap();
        let other_archive = text(other_slot, "archive");
        delete_slot(&local, &settings, &catalog, "demo", &other_archive).unwrap();
        assert!(!local.join("saves/demo").join(&other_archive).exists());
        assert!(
            !load_entries(&local.join("saves/demo/slots.json"), "slots")
                .iter()
                .any(|slot| text(slot, "archive") == other_archive)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn save_sync_applies_choice_and_backs_up_each_port() {
        let root = temp_root("sync");
        let local = root.join("local");
        let workspace = root.join("ports");
        let settings = settings_for(&workspace);
        let catalog = catalog_for(&[
            ("demo", "game/Saves", "Demo"),
            ("other", "game/Saves", "Other"),
        ]);
        let progress = reporter();
        store::save_settings(&local, &settings).unwrap();

        let demo_saves = normalize_absolute(&workspace.join("demo").join("game").join("Saves"));
        fs::create_dir_all(&demo_saves).unwrap();
        fs::write(demo_saves.join("shared.txt"), "shared").unwrap();
        capture(&local, &settings, &catalog, "demo", "Shared", "", &progress).unwrap();
        let slots = load_entries(&local.join("saves/demo/slots.json"), "slots");
        let archive = text(&slots[0], "archive");

        let other_saves = normalize_absolute(&workspace.join("other").join("game").join("Saves"));
        fs::create_dir_all(&other_saves).unwrap();
        fs::write(other_saves.join("old.txt"), "old").unwrap();

        let updated = set_save_sync_enabled(&local, true).unwrap();
        assert!(save_sync_enabled(&updated));
        let updated = set_save_sync_assignment(&local, "other", Some(("demo", &archive))).unwrap();
        assert_eq!(
            save_sync_assignment(&updated, "other"),
            Some(SaveSyncAssignment {
                port_id: "demo".to_owned(),
                archive: archive.clone(),
            })
        );

        let message = sync_port_save(&local, &updated, &catalog, "other", &progress).unwrap();
        assert!(message.contains("Other"), "{message}");
        assert!(message.contains("Shared"), "{message}");
        assert_eq!(
            fs::read_to_string(other_saves.join("shared.txt")).unwrap(),
            "shared"
        );
        assert!(!other_saves.join("old.txt").exists());

        let autos = load_entries(&local.join("saves/other/auto/backups.json"), "backups");
        assert_eq!(autos.len(), 1);
        assert_eq!(text(&autos[0], "reason"), "before save sync");
        let backup_archive = text(&autos[0], "archive");
        assert_eq!(
            read_zip(&local.join("saves/other/auto").join(&backup_archive)),
            vec![("old.txt".to_owned(), "old".to_owned())]
        );

        let all = set_save_sync_all(
            &local,
            &["demo".to_owned(), "other".to_owned()],
            Some(("demo", &archive)),
        )
        .unwrap();
        assert_eq!(save_sync_assignment(&all, "demo").unwrap().archive, archive);
        assert_eq!(
            save_sync_assignment(&all, "other").unwrap().archive,
            archive
        );
        let cleared = set_save_sync_assignment(&local, "other", None).unwrap();
        assert_eq!(save_sync_assignment(&cleared, "other"), None);
        let disabled = set_save_sync_enabled(&local, false).unwrap();
        assert!(!save_sync_enabled(&disabled));
        assert_eq!(
            set_save_sync_assignment(&local, "../evil", Some(("demo", &archive))),
            Err("That port id is not safe.".to_owned())
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn two_backups_in_one_second_get_their_own_file() {
        let dir = temp_root("reserve");
        let first = reserve_archive(&dir, 0).unwrap();
        let second = reserve_archive(&dir, 0).unwrap();
        assert_ne!(first, second);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_sync_missing_source_leaves_port_untouched() {
        let root = temp_root("sync-missing");
        let local = root.join("local");
        let workspace = root.join("ports");
        let settings = settings_for(&workspace);
        let catalog = catalog_for(&[("other", "game/Saves", "Other")]);
        let progress = reporter();
        store::save_settings(&local, &settings).unwrap();
        let updated =
            set_save_sync_assignment(&local, "other", Some(("demo", "missing.zip"))).unwrap();
        let other_saves = normalize_absolute(&workspace.join("other").join("game").join("Saves"));
        fs::create_dir_all(&other_saves).unwrap();
        fs::write(other_saves.join("keep.txt"), "keep").unwrap();
        assert!(sync_port_save(&local, &updated, &catalog, "other", &progress).is_err());
        assert_eq!(
            fs::read_to_string(other_saves.join("keep.txt")).unwrap(),
            "keep"
        );
        assert_eq!(
            load_entries(&local.join("saves/other/auto/backups.json"), "backups").len(),
            0
        );
        let _ = fs::remove_dir_all(root);
    }
}
