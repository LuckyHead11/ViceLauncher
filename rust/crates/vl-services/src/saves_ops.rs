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
    let id = port_id.trim();
    if let Some(overrides) = settings.raw("saveOverrides").and_then(Value::as_object)
        && let Some(custom) = overrides
            .iter()
            .find_map(|(key, value)| {
                key.eq_ignore_ascii_case(id)
                    .then(|| value.as_str())
                    .flatten()
            })
            .map(str::trim)
            .filter(|custom| !custom.is_empty())
    {
        return absolute_path(&store::expand_env(custom));
    }

    let relative = recipe_for(catalog, id)
        .map(|recipe| recipe.saves.trim())
        .filter(|saves| !saves.is_empty())
        .unwrap_or("game/Saves");
    if relative.contains('%') {
        return absolute_path(&store::expand_env(relative));
    }

    let port = normalize_absolute(&absolute_or_current(&store::port_dir(
        local_root, settings, id,
    )));
    let full = normalize_absolute(&port.join(relative));
    if is_inside(&full, &port) {
        full
    } else {
        port.join("game").join("Saves")
    }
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
    let slot_name = import_into(&root, source, name, note)?;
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
    let source = source.ok_or_else(|| format!("Could not find the pre-made save “{trimmed}”."))?;
    let root = library_root(local_root, id);
    let slot_name = import_into(&root, &source, trimmed, "Pre-made save.")?;
    let _ = settings;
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
    let slot_name = import_into(&root, &source, &name, &note)?;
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
    let mut settings = store::load_settings(local_root);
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
    store::save_settings(local_root, &settings).map_err(|error| error.to_string())?;
    Ok(settings)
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
    let secs = now_secs();
    let stamp = stamp_text(secs);
    let mut archive = format!("{stamp}.zip");
    let mut n = 2;
    while dir.join(&archive).exists() {
        archive = format!("{stamp}-{n}.zip");
        n += 1;
    }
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

    let backups_path = dir.join("backups.json");
    let mut library = load_entries(&backups_path, "backups");
    library.push(backup);
    save_entries(&backups_path, "backups", &library)?;

    let keep = keep.max(1);
    let mut order: Vec<usize> = (0..library.len()).collect();
    order.sort_by(|&a, &b| text(&library[b], "created").cmp(&text(&library[a], "created")));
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
    let target = target_dir.join(format!("{id}-{}.zip", timestamp_millis()));
    if target.exists() {
        let _ = fs::remove_file(&target);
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
    if same_path(source, &dir) {
        return Err("That is the save folder itself.".to_owned());
    }
    if !source.is_dir() && !source.is_file() {
        return Err("That file or folder does not exist.".to_owned());
    }

    let backup = if dir.is_dir() && has_entries(&dir) {
        export_saves_zip(local_root, settings, catalog, id)?
    } else {
        String::new()
    };

    fs::create_dir_all(&dir)
        .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
    // An import replaces the slot, it does not merge into it.
    clear_dir(&dir);

    if source.is_dir() {
        copy_tree(source, &dir)?;
    } else {
        let temp = temp_path("saves");
        let result: Result<(), String> = (|| {
            fs::create_dir_all(&temp)
                .map_err(|error| format!("Could not create {}: {error}", temp.display()))?;
            extract_zip(source, &temp)?;
            let mut top: Vec<PathBuf> = fs::read_dir(&temp)
                .map_err(|error| format!("Could not read {}: {error}", temp.display()))?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect();
            top.sort();
            let dest_is_saves = file_name_str(&dir).eq_ignore_ascii_case("saves");
            let from = if dest_is_saves
                && top.len() == 1
                && top[0].is_dir()
                && file_name_str(&top[0]).eq_ignore_ascii_case("saves")
            {
                top[0].clone()
            } else {
                temp.clone()
            };
            copy_tree(&from, &dir)
        })();
        let _ = fs::remove_dir_all(&temp);
        result?;
    }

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

// ------------------------------------------------------------------ helpers

fn library_root(local_root: &Path, port_id: &str) -> PathBuf {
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

fn port_name(catalog: &Catalog, id: &str) -> String {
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

fn same_path(a: &Path, b: &Path) -> bool {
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
    let iso = store::iso_seconds(secs);
    let date = crate::save_manager::date_text(secs);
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

fn new_slot(root: &Path, name: &str, note: &str) -> Result<Value, String> {
    fs::create_dir_all(root)
        .map_err(|error| format!("Could not create {}: {error}", root.display()))?;
    let secs = now_secs();
    let stamp = stamp_text(secs);
    let mut archive = format!("{stamp}.zip");
    let mut n = 2;
    while root.join(&archive).exists() {
        archive = format!("{stamp}-{n}.zip");
        n += 1;
    }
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

fn import_into(root: &Path, source: &Path, name: &str, note: &str) -> Result<String, String> {
    if !source.is_dir() && !source.is_file() {
        return Err("That file or folder is not there.".to_owned());
    }
    let mut slot = new_slot(root, name, note)?;
    let target = root.join(text(&slot, "archive"));
    let result = if source.is_dir() {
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
    Ok(text(&slot, "name"))
}

fn load_entries(path: &Path, key: &str) -> Vec<Value> {
    store::read_json(path)
        .and_then(|value| value.get(key).and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

fn save_entries(path: &Path, key: &str, entries: &[Value]) -> Result<(), String> {
    let mut root = Map::new();
    root.insert(key.to_owned(), Value::Array(entries.to_vec()));
    let text =
        serde_json::to_string_pretty(&Value::Object(root)).map_err(|error| error.to_string())?;
    store::atomic_write(path, text.as_bytes()).map_err(|error| error.to_string())
}

fn add_slot(root: &Path, slot: &Value) -> Result<(), String> {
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

fn clear_dir(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                let _ = fs::remove_dir_all(&path);
            }
            _ => {
                let _ = fs::remove_file(&path);
            }
        }
    }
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

fn collect_files(root: &Path) -> io::Result<Vec<(PathBuf, PathBuf)>> {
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
    FileOptions::default().compression_method(CompressionMethod::Deflated)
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
        let Some(relative) = entry.enclosed_name().map(Path::to_path_buf) else {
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
}
