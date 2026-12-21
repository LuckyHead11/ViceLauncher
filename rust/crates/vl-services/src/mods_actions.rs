//! Mod catalogue refresh, install, remove and verify (ported from C# `Mods.cs`).

use crate::assets::AssetLayout;
use crate::mods::ModsSnapshot;
use crate::net;
use crate::progress::Reporter;
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vl_core::settings::Settings;

const CATALOGUE_URL: &str = "https://portwatch-vi.xyz/data/mods.json";
/// How long a cached catalogue stays fresh for callers that do not force a refresh.
const CATALOGUE_TTL_SECS: i64 = 3 * 3600;
/// shortcut: refresh caches at most this many missing banners, the rest load lazily; raise if the Mods page feels slow
const MAX_BANNER_DOWNLOADS: usize = 12;

pub fn refresh_catalogue(
    local_root: &Path,
    _assets: Option<&AssetLayout>,
    settings: &Settings,
    progress: &Reporter,
) -> Result<String, String> {
    progress.progress(None, "Reading PortWatch's mod catalogue…");
    let cache = local_root.join("cache").join("mods.json");
    // The Refresh button always asks the network, but with the stored ETag so an unchanged
    // catalogue is a 304 and the cached copy is kept when the network is down.
    let (text, info) = net::get_text_cached_with(
        CATALOGUE_URL,
        Some(settings),
        &cache,
        CATALOGUE_TTL_SECS,
        true,
        &|body| parse_catalogue(body.trim_start_matches('\u{feff}')).is_ok(),
    )
    .map_err(|error| format!("the catalogue could not be read: {error}"))?;
    if let Some(error) = &info.stale_error {
        progress.log(format!("kept the previous catalogue ({error})"));
    }
    let clean = text.trim_start_matches('\u{feff}');
    let (root, listed) = parse_catalogue(clean)?;

    let urls = banner_urls(&root);
    let image_dir = local_root.join("cache").join("mod-images");
    let mut attempted = 0usize;
    let mut downloaded = 0usize;
    for url in urls {
        if attempted >= MAX_BANNER_DOWNLOADS {
            break;
        }
        let path = image_dir.join(image_cache_key(&url));
        if path.is_file() {
            continue;
        }
        attempted += 1;
        progress.progress(None, format!("Caching banner image {attempted}…"));
        if net::download_to(&url, &path, Some(settings), &mut |_, _| {}).is_ok() {
            downloaded += 1;
        }
    }
    let mut summary = format!("{listed} mods cached");
    if downloaded > 0 {
        let _ = write!(summary, "; {downloaded} banner image(s) downloaded");
    }
    progress.progress(Some(100.0), summary.as_str());
    Ok(summary)
}

pub fn install(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    port_id: &str,
    mod_id: &str,
    progress: &Reporter,
) -> Result<String, String> {
    let wanted = mod_id.trim();
    let snapshot = ModsSnapshot::load(local_root, assets);
    let Some(module) = snapshot
        .mods
        .iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(wanted))
    else {
        return Err(format!("{wanted} is not in the mod catalogue."));
    };
    if !module.installable {
        return Err(
            "This is a launcher or tool, not a mod that drops into a port's mods folder."
                .to_owned(),
        );
    }
    progress.progress(None, format!("Preparing {}…", module.name));

    let rules = load_mod_rules(assets);
    let rule = rules.get(&module.id.to_lowercase());
    if let Some(rule) = rule
        && rule.blocked
    {
        return Err(blocked_reason(rule));
    }

    let layout = ModLayout::for_port(local_root, settings, port_id);
    if layout.family == "pengvin" {
        return Err(format!(
            "PengVIn loads its own native Linux .so mods from {} (the Mods page in PengVIn). Windows .dll/.asi mods do not work in PengVIn.",
            layout.mods_dir.display()
        ));
    }
    if let Some(rule) = rule
        && !family_allowed(rule, &layout.family)
    {
        let names = rule
            .families
            .iter()
            .map(|family| family_label(family))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "This mod is built for {names} only; {} is not one of them.",
            family_label(&layout.family)
        ));
    }
    let kind = rule.map(ModRule::kind).unwrap_or("auto");
    let requires = rule.and_then(|rule| rule.requires.as_deref());
    let mut notes: Vec<String> = Vec::new();

    // Dependencies: install the loader the mod needs so the click produces a working mod.
    if (kind == "vise" || requires == Some("vise")) && !layout.has_vise() {
        progress.progress(None, "Installing the VISE mod loader…");
        ensure_vise(local_root, settings, port_id, &layout, progress)?;
        notes.push("VISE mod loader installed on this port".to_owned());
    }
    if requires == Some("vicehook") && !layout.has_vice_hook() {
        progress.progress(None, "Installing ViceHook…");
        ensure_vice_hook(settings, &layout, progress)?;
        notes.push("ViceHook installed on this port".to_owned());
    }
    if requires == Some("vicehook")
        && layout.family != "minixs"
        && let Some(loader_dir) = &layout.loader_dir
        && !loader_dir.join("xinput1_4.dll").is_file()
    {
        progress.progress(None, "Installing the ViceHook loader…");
        ensure_vice_hook_loader(settings, &layout, progress)?;
    }
    if requires == Some("kerosene") && !layout.has_kerosene() {
        return Err(
            "This is a Kerosene addon: install Kerosene on this port first (Mods > Kerosene), then add this."
                .to_owned(),
        );
    }
    if layout.family == "darner" {
        ensure_darner_mods_setting();
    }

    progress.progress(
        None,
        format!("Finding the latest release of {}…", module.name),
    );
    let release = resolve_release(settings, &module.repo)?;
    let temp = TempDir::new("vice-mod")?;
    let asset_name = if kind == "kerosene" {
        pick_kerosene_asset(&release, &layout.family)?
    } else if kind == "vise-bundle" {
        let pattern = rule
            .and_then(|rule| rule.asset.as_deref())
            .unwrap_or("VISE-Runner-Bundle-*-windows-x64.zip");
        pick_asset(&release, pattern)?.name.clone()
    } else {
        pick_main_asset(&release, rule, &layout.family)?
    };
    let Some(asset) = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(&asset_name))
    else {
        return Err(format!(
            "Release {} does not carry {asset_name}.",
            release.tag
        ));
    };
    let file = temp.path().join(&asset.name);
    progress.progress(None, format!("Downloading {}…", asset.name));
    download_with_progress(&asset.url, &file, settings, progress, &asset.name)?;

    let mut plan: Vec<PlannedFile> = Vec::new();
    if asset.name.to_lowercase().ends_with(".zip") {
        progress.progress(None, format!("Extracting {}…", asset.name));
        let root = extract_root(&file, temp.path())?;
        if kind == "auto" && requires.is_none() && !layout.has_vise() && has_vise_shape(&root) {
            progress.progress(None, "Installing the VISE mod loader…");
            ensure_vise(local_root, settings, port_id, &layout, progress)?;
            notes.push("VISE mod loader installed on this port".to_owned());
        }
        build_zip_plan(rule, kind, &layout, &root, &mut plan)?;
    } else {
        let staged = temp.path().join("single");
        fs::create_dir_all(&staged).map_err(|error| format!("{}: {error}", staged.display()))?;
        let staged_file = staged.join(&asset.name);
        fs::copy(&file, &staged_file)
            .map_err(|error| format!("{} -> {}: {error}", file.display(), staged_file.display()))?;
        if kind == "vise" {
            let dest = if asset.name.to_lowercase().ends_with(".luau") {
                "scripts"
            } else {
                "plugins"
            };
            plan.push(PlannedFile {
                source: staged_file,
                dest: dest.to_owned(),
                rel: asset.name.clone(),
            });
        } else if kind == "mods" || kind == "auto" {
            plan.push(PlannedFile {
                source: staged_file,
                dest: "mods".to_owned(),
                rel: asset.name.clone(),
            });
        } else if let Some(rule) = rule
            && !rule.variants.is_empty()
        {
            apply_variant(rule, &layout.family, &staged, &mut plan, Some(&staged_file))?;
        } else {
            return Err("That release file is not a zip or a mod file.".to_owned());
        }
    }

    // Extra release files a mod needs beside its main archive (e.g. local_achievements.pak).
    if let Some(rule) = rule {
        for extra in &rule.extra_assets {
            let extra_asset = pick_asset(&release, &extra.asset)?;
            let extra_name = extra_asset.name.clone();
            let extra_url = extra_asset.url.clone();
            let extra_file = temp.path().join(format!("extra-{extra_name}"));
            progress.progress(None, format!("Downloading {extra_name}…"));
            download_with_progress(&extra_url, &extra_file, settings, progress, &extra_name)?;
            plan.push(PlannedFile {
                source: extra_file,
                dest: extra.dest.clone(),
                rel: extra.to.clone().unwrap_or(extra_name),
            });
        }
    }
    if plan.is_empty() {
        return Err("No installable files were found in that release for this port.".to_owned());
    }

    // Same mod reinstalled: its own previous files are free to replace.
    let mut replace_ids: HashSet<String> = rule
        .map(|rule| rule.replaces.iter().map(|id| id.to_lowercase()).collect())
        .unwrap_or_default();
    replace_ids.insert(module.id.to_lowercase());
    let installed = read_installed(local_root)?;
    let previous_index = installed.iter().position(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(&module.id)
    });
    let replaced_indices: HashSet<usize> = installed
        .iter()
        .enumerate()
        .filter(|(index, entry)| {
            Some(*index) != previous_index
                && entry.port_id.eq_ignore_ascii_case(port_id)
                && replace_ids.contains(&entry.mod_id.to_lowercase())
        })
        .map(|(index, _)| index)
        .collect();
    let mut claimed: HashMap<String, String> = HashMap::new();
    for (index, other) in installed.iter().enumerate() {
        if Some(index) == previous_index || replaced_indices.contains(&index) {
            continue;
        }
        if !other.port_id.eq_ignore_ascii_case(port_id) {
            continue;
        }
        for key in keys_of(other) {
            claimed.insert(key, other.mod_id.clone());
        }
    }

    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut copied: Vec<PlannedFile> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let planned = plan.len();
    for (index, item) in plan.iter().enumerate() {
        if index == 0 || index % 8 == 0 || index == planned - 1 {
            progress.progress(
                Some((index + 1) as f64 * 100.0 / planned as f64),
                format!("Copying files — {} of {planned}", index + 1),
            );
        }
        let Some(dir) = layout.dir_for(&item.dest) else {
            return Err(format!(
                "This port has no {} folder for {}.",
                item.dest,
                base_name(&item.rel)
            ));
        };
        let rel = normalize_rel(&item.rel);
        if rel.is_empty()
            || rel.starts_with("..")
            || rel.split('/').any(|part| part == "..")
            || Path::new(&rel).is_absolute()
        {
            return Err(format!(
                "The release carries an unsafe file path: {}",
                item.rel
            ));
        }
        let key = path_key(&item.dest, &rel);
        let target = dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if item.dest == "vise" && rel.eq_ignore_ascii_case("vise.ini") && target.is_file() {
            skipped.push(rel);
            continue;
        }
        if let Some(owner) = claimed.get(&key)
            && !rule.is_some_and(|rule| rule.overwrite)
        {
            skipped.push(format!("{rel} (owned by {owner})"));
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::copy(&item.source, &target).map_err(|error| {
            format!("{} -> {}: {error}", item.source.display(), target.display())
        })?;
        let list = map.entry(item.dest.clone()).or_default();
        if !list.iter().any(|known| known.eq_ignore_ascii_case(&rel)) {
            list.push(rel.clone());
        }
        copied.push(PlannedFile {
            source: item.source.clone(),
            dest: item.dest.clone(),
            rel,
        });
    }
    if copied.is_empty() {
        let reason = if skipped.is_empty() {
            "the release had no files for this port.".to_owned()
        } else {
            skipped
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join("; ")
        };
        return Err(format!("Nothing was copied: {reason}"));
    }

    // Kerosene must actually end up with its menu .asi and ViceHook.dll; say so if not.
    if kind == "kerosene" {
        let mod_files = map.get("mods").cloned().unwrap_or_default();
        let has_menu = mod_files
            .iter()
            .any(|file| file.to_lowercase().ends_with(".asi") && !file.contains('/'));
        let has_hook = mod_files
            .iter()
            .any(|file| file.eq_ignore_ascii_case("ViceHook.dll"));
        if !has_menu || !has_hook {
            return Err(
                "The Kerosene package did not contain its menu and ViceHook.dll.".to_owned(),
            );
        }
        if let Some(loader_dir) = &layout.loader_dir
            && !matches!(layout.family.as_str(), "minixs" | "victory" | "darner")
        {
            let has_loader = copied.iter().any(|entry| {
                entry.dest == "loader"
                    && base_name(&entry.rel).eq_ignore_ascii_case("xinput1_4.dll")
            }) || loader_dir.join("xinput1_4.dll").is_file();
            if !has_loader {
                return Err(
                    "The Kerosene package did not contain its xinput1_4.dll loader.".to_owned(),
                );
            }
        }
    }

    // Files dropped by the new version (or written by the old installer to the wrong folder) go away.
    let new_keys: HashSet<String> = copied
        .iter()
        .map(|entry| path_key(&entry.dest, &entry.rel))
        .collect();
    let mut removed_indices = replaced_indices.clone();
    if let Some(index) = previous_index {
        removed_indices.insert(index);
    }
    if !removed_indices.is_empty() {
        progress.progress(None, "Removing old files…");
        for index in &removed_indices {
            delete_files(&layout, &installed[*index], &new_keys);
        }
    }
    let mut kept: Vec<InstalledEntry> = installed
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !removed_indices.contains(index))
        .map(|(_, entry)| entry)
        .collect();
    let flat: Vec<String> = map
        .iter()
        .flat_map(|(dest, rels)| rels.iter().map(move |rel| format!("{dest}:{rel}")))
        .collect();
    kept.push(InstalledEntry {
        mod_id: module.id.clone(),
        name: module.name.clone(),
        version: release.tag.clone(),
        port_id: port_id.trim().to_owned(),
        source: module.repo.clone(),
        installed_at: store::now_iso(),
        files: flat,
        layout_version: 2,
        file_map: map,
        hashes: BTreeMap::new(),
    });
    save_installed(local_root, &kept)?;
    if let Some(rule) = rule
        && !rule.note.trim().is_empty()
    {
        notes.insert(0, rule.note.trim().to_owned());
    }
    progress.progress(Some(100.0), "Done");
    let mut summary = format!(
        "{} file(s) added to {} ({})",
        copied.len(),
        layout.mods_dir.display(),
        release.tag
    );
    if !skipped.is_empty() {
        let _ = write!(
            summary,
            " · {} file(s) kept or owned by another mod",
            skipped.len()
        );
    }
    if !notes.is_empty() {
        let _ = write!(summary, " · {}", notes.join(" · "));
    }
    Ok(summary)
}

pub fn install_custom(
    local_root: &Path,
    settings: &Settings,
    _assets: Option<&AssetLayout>,
    port_id: &str,
    source: &Path,
    name: &str,
    progress: &Reporter,
) -> Result<String, String> {
    progress.progress(None, "Preparing the mod file…");
    let layout = ModLayout::for_port(local_root, settings, port_id);
    if layout.family == "pengvin" {
        return Err(format!(
            "PengVIn loads its own native Linux .so mods from {} (the Mods page in PengVIn). Windows .dll/.asi mods do not work in PengVIn.",
            layout.mods_dir.display()
        ));
    }
    if !source.exists() {
        return Err(format!("{} does not exist.", source.display()));
    }
    let folder = layout.mods_dir.clone();
    fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("mod")
        .to_lowercase();
    let id = format!("custom-{stem}");
    let installed = read_installed(local_root)?;
    let previous_index = installed.iter().position(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(&id)
    });
    let claimed: HashSet<String> = installed
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != previous_index)
        .filter(|(_, entry)| entry.port_id.eq_ignore_ascii_case(port_id))
        .flat_map(|(_, entry)| keys_of(entry))
        .collect();

    let mut plan: Vec<PlannedFile> = Vec::new();
    let source_name = source
        .file_name()
        .and_then(|file_name| file_name.to_str())
        .unwrap_or("mod")
        .to_owned();
    let _cleanup;
    if source_name.to_lowercase().ends_with(".zip") {
        progress.progress(None, format!("Extracting {source_name}…"));
        let temp = TempDir::new("vice-mod-c")?;
        let root = extract_root(source, temp.path())?;
        auto_mods_plan(&root, &mut plan);
        _cleanup = Some(temp);
    } else {
        _cleanup = None;
        plan.push(PlannedFile {
            source: source.to_path_buf(),
            dest: "mods".to_owned(),
            rel: source_name,
        });
    }

    let mut files: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let total = plan.len();
    for (index, item) in plan.iter().enumerate() {
        if index == 0 || index % 8 == 0 || index == total - 1 {
            progress.progress(
                Some((index + 1) as f64 * 100.0 / total as f64),
                format!("Copying files — {} of {total}", index + 1),
            );
        }
        let rel = normalize_rel(&item.rel);
        if rel.is_empty()
            || rel.starts_with("..")
            || rel.split('/').any(|part| part == "..")
            || Path::new(&rel).is_absolute()
        {
            return Err(format!("The mod carries an unsafe file path: {}", item.rel));
        }
        if claimed.contains(&path_key("mods", &rel)) {
            skipped.push(rel);
            continue;
        }
        let target = folder.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        if !same_path(&item.source, &target) {
            fs::copy(&item.source, &target).map_err(|error| {
                format!("{} -> {}: {error}", item.source.display(), target.display())
            })?;
        }
        files.push(rel);
    }
    if files.is_empty() && skipped.is_empty() {
        return Err("No files found to add.".to_owned());
    }
    if let Some(index) = previous_index {
        progress.progress(None, "Removing old files…");
        let keep: HashSet<String> = files.iter().map(|file| path_key("mods", file)).collect();
        delete_files(&layout, &installed[index], &keep);
    }
    let mut kept: Vec<InstalledEntry> = installed
        .into_iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != previous_index)
        .map(|(_, entry)| entry)
        .collect();
    let map: BTreeMap<String, Vec<String>> = BTreeMap::from([("mods".to_owned(), files.clone())]);
    let flat = files.iter().map(|file| format!("mods:{file}")).collect();
    kept.push(InstalledEntry {
        mod_id: id,
        name: name.to_owned(),
        version: "custom".to_owned(),
        port_id: port_id.trim().to_owned(),
        source: source.display().to_string(),
        installed_at: store::now_iso(),
        files: flat,
        layout_version: 2,
        file_map: map,
        hashes: BTreeMap::new(),
    });
    save_installed(local_root, &kept)?;
    progress.progress(Some(100.0), "Done");
    let mut summary = format!(
        "{} file(s) added to {} (custom)",
        files.len(),
        folder.display()
    );
    if !skipped.is_empty() {
        let _ = write!(
            summary,
            " · {} file(s) belong to another mod",
            skipped.len()
        );
    }
    Ok(summary)
}

pub fn remove(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    mod_id: &str,
    progress: &Reporter,
) -> Result<String, String> {
    progress.progress(None, "Finding the mod's files…");
    let mut installed = read_installed(local_root)?;
    let Some(index) = installed.iter().position(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(mod_id)
    }) else {
        return Ok("Removed 0 file(s)".to_owned());
    };
    let layout = ModLayout::for_port(local_root, settings, port_id);
    let mut targets: Vec<(PathBuf, PathBuf)> = Vec::new();
    let entry = &installed[index];
    if entry.layout_version >= 2 {
        for (dest, rels) in &entry.file_map {
            let Some(dir) = layout.dir_for(dest) else {
                continue;
            };
            for rel in rels {
                let norm = normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR);
                targets.push((dir.join(norm), dir.clone()));
            }
        }
    } else {
        let mut seen = HashSet::new();
        for dir in layout.legacy_mods_dirs() {
            if !seen.insert(dir.to_string_lossy().to_lowercase()) {
                continue;
            }
            for rel in &entry.files {
                let norm = normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR);
                targets.push((dir.join(norm), dir.clone()));
            }
        }
    }
    let total = targets.len();
    let mut removed = 0usize;
    progress.progress(
        (total > 0).then_some(0.0),
        format!("Removing files — 0 of {total}"),
    );
    for (index, (full, stop_at)) in targets.iter().enumerate() {
        if full.is_file() {
            try_delete_file(full, stop_at);
            removed += 1;
        }
        if index == 0 || (index + 1) % 32 == 0 || index + 1 == total {
            progress.progress(
                Some((index + 1) as f64 * 100.0 / total as f64),
                format!("Removing files — {} of {total}", index + 1),
            );
        }
    }
    installed.remove(index);
    save_installed(local_root, &installed)?;
    progress.progress(Some(100.0), format!("Removed {removed} file(s)"));
    Ok(format!("Removed {removed} file(s)"))
}

pub fn verify(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    mod_id: &str,
) -> Result<String, String> {
    let installed = read_installed(local_root)?;
    let Some(entry) = installed.iter().find(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(mod_id)
    }) else {
        return Err(format!("{mod_id} is not installed on {port_id}."));
    };
    let layout = ModLayout::for_port(local_root, settings, port_id);
    if entry.layout_version < 2 {
        if matches!(layout.family.as_str(), "victory" | "darner" | "minixs") {
            return Err(
                "installed by an older version into the wrong folder — reinstall it".to_owned(),
            );
        }
        // shortcut: rule-based legacy diagnosis needs the AssetLayout, which this signature lacks
        let legacy = layout.legacy_mods_dirs();
        let missing = entry
            .files
            .iter()
            .filter(|file| {
                let norm = normalize_rel(file).replace('/', std::path::MAIN_SEPARATOR_STR);
                !legacy.iter().any(|dir| dir.join(&norm).is_file())
            })
            .count();
        return if missing == 0 {
            Ok(format!("ok — {} file(s) present", entry.files.len()))
        } else {
            Err(format!("{missing} file(s) missing"))
        };
    }
    let mut gone: Vec<String> = Vec::new();
    let mut changed: Vec<String> = Vec::new();
    for (dest, rels) in &entry.file_map {
        let Some(dir) = layout.dir_for(dest) else {
            gone.extend(rels.iter().map(|rel| format!("{dest}:{rel}")));
            continue;
        };
        for rel in rels {
            let full = dir.join(normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR));
            if !full.is_file() {
                gone.push(format!("{dest}:{rel}"));
                continue;
            }
            if let Some(expected) = entry.hashes.get(&path_key(dest, rel))
                && !file_sha256(&full)
                    .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected.trim()))
            {
                changed.push(format!("{dest}:{rel}"));
            }
        }
    }
    if gone.is_empty() && changed.is_empty() {
        let count: usize = entry.file_map.values().map(Vec::len).sum();
        Ok(format!("ok — {count} file(s) present"))
    } else {
        let mut parts: Vec<String> = Vec::new();
        if !gone.is_empty() {
            parts.push(format!(
                "{} file(s) missing ({})",
                gone.len(),
                gone.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        if !changed.is_empty() {
            parts.push(format!(
                "{} file(s) changed ({})",
                changed.len(),
                changed
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Err(parts.join("; "))
    }
}

/// Parks installed mods for a launch without mods and returns the stash token.
pub fn park_mods(local_root: &Path, settings: &Settings, port_id: &str) -> Result<String, String> {
    let layout = ModLayout::for_port(local_root, settings, port_id);
    let mut dirs = vec![layout.mods_dir.clone()];
    if layout.has_vise() {
        dirs.push(layout.vise_plugins_dir.clone());
        dirs.push(layout.vise_scripts_dir.clone());
    }
    let mut parked: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        if !seen.insert(dir.to_string_lossy().to_lowercase()) || !dir.is_dir() {
            continue;
        }
        let off = append_off(&dir);
        if off.is_dir() {
            let _ = fs::remove_dir_all(&off);
        }
        if fs::rename(&dir, &off).is_ok() {
            parked.push(off.display().to_string());
        }
    }
    let stored = if parked.is_empty() {
        Value::Null
    } else {
        Value::Array(
            parked
                .iter()
                .map(|path| Value::String(path.clone()))
                .collect(),
        )
    };
    store::update_state(local_root, settings, port_id, &[("modsParked", stored)])
        .map_err(|error| error.to_string())?;
    Ok(parked.join("\n"))
}

pub fn unpark_mods(local_root: &Path, settings: &Settings, port_id: &str) {
    let layout = ModLayout::for_port(local_root, settings, port_id);
    let mut candidates: Vec<PathBuf> = Vec::new();
    let state = store::load_state(local_root, settings, port_id);
    if let Some(items) = state.get("modsParked").and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.as_str() {
                candidates.push(PathBuf::from(text));
            }
        }
    }
    for dir in [
        layout.mods_dir,
        layout.vise_plugins_dir,
        layout.vise_scripts_dir,
    ] {
        candidates.push(append_off(&dir));
    }
    let mut seen = HashSet::new();
    for off in candidates {
        if !seen.insert(off.to_string_lossy().to_lowercase()) {
            continue;
        }
        let Some(dir) = strip_off(&off) else {
            continue;
        };
        if off.is_dir() && !dir.exists() {
            if let Some(parent) = dir.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::rename(&off, &dir);
        }
    }
    let _ = store::update_state(
        local_root,
        settings,
        port_id,
        &[("modsParked", Value::Null)],
    );
}

// ---------------------------------------------------------------- catalogue / rules

fn parse_catalogue(text: &str) -> Result<(Value, usize), String> {
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("the catalogue was not valid JSON: {error}"))?;
    let Some(items) = root.get("mods").and_then(Value::as_array) else {
        return Err("the catalogue carried no mods".to_owned());
    };
    let listed = items
        .iter()
        .filter(|item| {
            item.get("hidden").is_none()
                && item
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| !id.trim().is_empty())
        })
        .count();
    if listed == 0 {
        return Err("the catalogue carried no mods".to_owned());
    }
    Ok((root, listed))
}

fn banner_urls(root: &Value) -> Vec<String> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    if let Some(items) = root.get("mods").and_then(Value::as_array) {
        for item in items {
            let Some(url) = item
                .get("gh")
                .and_then(|gh| gh.get("image"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let url = url.trim();
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                continue;
            }
            if seen.insert(url.to_owned()) {
                urls.push(url.to_owned());
            }
        }
    }
    urls
}

fn image_cache_key(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    let mut key = String::with_capacity(64);
    for byte in digest {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CopyRule {
    src: String,
    dest: String,
    to: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct VariantRule {
    src: String,
    dest: String,
    to: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ExtraAssetRule {
    asset: String,
    dest: String,
    to: Option<String>,
}

/// One catalogue mod's install recipe, read from Data/mod-rules.json.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ModRule {
    kind: String,
    requires: Option<String>,
    families: Vec<String>,
    asset: Option<String>,
    assets: BTreeMap<String, String>,
    copy: Vec<CopyRule>,
    variants: BTreeMap<String, VariantRule>,
    extra_assets: Vec<ExtraAssetRule>,
    replaces: Vec<String>,
    overwrite: bool,
    note: String,
    blocked: bool,
}

impl ModRule {
    fn kind(&self) -> &str {
        if self.kind.is_empty() {
            "auto"
        } else {
            &self.kind
        }
    }
}

fn load_mod_rules(assets: Option<&AssetLayout>) -> BTreeMap<String, ModRule> {
    let mut map = BTreeMap::new();
    let Some(assets) = assets else {
        return map;
    };
    for path in [
        assets.data_dir().join("mod-rules.json"),
        assets.root().join("mod-rules.json"),
    ] {
        if !path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(root) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
            continue;
        };
        let Some(entries) = root.get("mods").and_then(Value::as_object) else {
            continue;
        };
        for (id, value) in entries {
            if value.is_object() {
                map.insert(id.to_lowercase(), parse_rule(value));
            }
        }
        if !map.is_empty() {
            break;
        }
    }
    map
}

fn parse_rule(value: &Value) -> ModRule {
    let kind = {
        let raw = json_str(value, "kind");
        if raw.trim().is_empty() {
            "auto".to_owned()
        } else {
            raw.trim().to_owned()
        }
    };
    let requires = opt_str(value, "requires");
    let asset = opt_str(value, "asset");
    let families = value
        .get("families")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|family| family.trim().to_lowercase())
                .filter(|family| !family.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let assets = value
        .get("assets")
        .and_then(Value::as_object)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(key, pattern)| {
                    pattern
                        .as_str()
                        .map(|pattern| (key.trim().to_lowercase(), pattern.trim().to_owned()))
                })
                .filter(|(_, pattern)| !pattern.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let copy = value
        .get("copy")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.is_object())
                .map(|item| CopyRule {
                    src: json_str(item, "src"),
                    dest: rule_dest(item),
                    to: opt_str(item, "to"),
                })
                .filter(|rule| !rule.src.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    let variants = value
        .get("variants")
        .and_then(Value::as_object)
        .map(|entries| {
            entries
                .iter()
                .filter(|(_, variant)| variant.is_object())
                .map(|(family, variant)| {
                    (
                        family.trim().to_lowercase(),
                        VariantRule {
                            src: json_str(variant, "src"),
                            dest: rule_dest(variant),
                            to: opt_str(variant, "to"),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let extra_assets = value
        .get("extraAssets")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.is_object())
                .map(|item| ExtraAssetRule {
                    asset: json_str(item, "asset"),
                    dest: rule_dest(item),
                    to: opt_str(item, "to"),
                })
                .filter(|rule| !rule.asset.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    let replaces = value
        .get("replaces")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|id| id.trim().to_lowercase())
                .filter(|id| !id.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let note = json_str(value, "note");
    let flag = value
        .get("blocked")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let lower_kind = kind.trim().to_ascii_lowercase();
    let blocked = flag
        || matches!(
            lower_kind.as_str(),
            "manual" | "external" | "no-release" | "blocked"
        );
    ModRule {
        kind,
        requires,
        families,
        asset,
        assets,
        copy,
        variants,
        extra_assets,
        replaces,
        overwrite: value
            .get("overwrite")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        note,
        blocked,
    }
}

fn rule_dest(value: &Value) -> String {
    let raw = json_str(value, "dest");
    let dest = raw.trim().to_lowercase();
    if dest.is_empty() {
        "mods".to_owned()
    } else {
        dest
    }
}

fn json_str(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn opt_str(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn family_allowed(rule: &ModRule, family: &str) -> bool {
    rule.families.is_empty()
        || rule
            .families
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(family))
}

fn family_label(family: &str) -> &'static str {
    match family {
        "larp" => "larp / LarpCity",
        "dilih" => "DILIH",
        "vodka" => "Vodka",
        "whiskey" => "Whiskey",
        "minixs" => "MiniXS",
        "shadder" => "SHADDER",
        "victory" => "VIctory",
        "darner" => "Darner",
        "pengvin" => "PengVIn",
        _ => "this port",
    }
}

fn blocked_reason(rule: &ModRule) -> String {
    if !rule.note.trim().is_empty() {
        return rule.note.trim().to_owned();
    }
    match rule.kind.as_str() {
        "no-release" => "No GitHub release file to download; see the repository.".to_owned(),
        "external" => {
            "This is a separate program or installer, not a mod for a port's mods folder."
                .to_owned()
        }
        _ => "This mod has to be installed following its own instructions on GitHub.".to_owned(),
    }
}

// ---------------------------------------------------------------- installed manifest

/// PascalCase to match C# `System.Text.Json` so both clients read the same `installed.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct InstalledEntry {
    mod_id: String,
    name: String,
    version: String,
    port_id: String,
    source: String,
    installed_at: String,
    files: Vec<String>,
    layout_version: i32,
    file_map: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    hashes: BTreeMap<String, String>,
}

fn manifest_path(local_root: &Path) -> PathBuf {
    local_root.join("mods").join("installed.json")
}

fn read_installed(local_root: &Path) -> Result<Vec<InstalledEntry>, String> {
    let path = manifest_path(local_root);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let text = raw.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<InstalledEntry>>(text).map_err(|error| {
        format!(
            "{} is not valid installed-mods JSON: {error}",
            path.display()
        )
    })
}

fn save_installed(local_root: &Path, entries: &[InstalledEntry]) -> Result<(), String> {
    let path = manifest_path(local_root);
    let text = serde_json::to_string_pretty(entries).map_err(|error| error.to_string())?;
    store::atomic_write(&path, text.as_bytes()).map_err(|error| error.to_string())
}

fn keys_of(entry: &InstalledEntry) -> Vec<String> {
    if entry.layout_version >= 2 {
        entry
            .file_map
            .iter()
            .flat_map(|(dest, rels)| rels.iter().map(move |rel| path_key(dest, rel)))
            .collect()
    } else {
        entry
            .files
            .iter()
            .map(|rel| path_key("mods", rel))
            .collect()
    }
}

fn path_key(dest: &str, rel: &str) -> String {
    format!(
        "{}|{}",
        dest.to_lowercase(),
        normalize_rel(rel).to_lowercase()
    )
}

fn normalize_rel(rel: &str) -> String {
    rel.replace('\\', "/").trim_matches('/').to_owned()
}

fn base_name(text: &str) -> &str {
    text.rsplit(['/', '\\']).next().unwrap_or(text)
}

fn combine_rel(first: &str, second: &str) -> String {
    let a = normalize_rel(first);
    let b = normalize_rel(second);
    if a.is_empty() {
        b
    } else if b.is_empty() {
        a
    } else {
        format!("{a}/{b}")
    }
}

fn delete_files(layout: &ModLayout, entry: &InstalledEntry, keep: &HashSet<String>) {
    if entry.layout_version >= 2 {
        for (dest, rels) in &entry.file_map {
            let Some(dir) = layout.dir_for(dest) else {
                continue;
            };
            for rel in rels {
                if keep.contains(&path_key(dest, rel)) {
                    continue;
                }
                let full = dir.join(normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR));
                try_delete_file(&full, &dir);
            }
        }
        return;
    }
    let mut seen = HashSet::new();
    for dir in layout.legacy_mods_dirs() {
        if !seen.insert(dir.to_string_lossy().to_lowercase()) {
            continue;
        }
        let same_mods = path_eq_ignore_case(&dir, &layout.mods_dir);
        for rel in &entry.files {
            let norm = normalize_rel(rel);
            if same_mods && keep.contains(&path_key("mods", &norm)) {
                continue;
            }
            let full = dir.join(norm.replace('/', std::path::MAIN_SEPARATOR_STR));
            try_delete_file(&full, &dir);
        }
    }
}

fn path_eq_ignore_case(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
}

fn try_delete_file(full: &Path, stop_at: &Path) {
    if full.is_file() {
        let _ = fs::remove_file(full);
    }
    let stop = stop_at
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase();
    let mut dir = full.parent();
    while let Some(current) = dir {
        let text = current
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase();
        if text.len() <= stop.len() || !text.starts_with(&stop) {
            break;
        }
        let empty = fs::read_dir(current)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        if empty && fs::remove_dir(current).is_ok() {
            dir = current.parent();
        } else {
            break;
        }
    }
}

// ---------------------------------------------------------------- port layout

#[derive(Debug, Clone)]
struct ModLayout {
    family: String,
    app_dir: PathBuf,
    mods_dir: PathBuf,
    loader_dir: Option<PathBuf>,
    vise_dir: PathBuf,
    vise_plugins_dir: PathBuf,
    vise_scripts_dir: PathBuf,
}

impl ModLayout {
    fn has_vise(&self) -> bool {
        self.vise_dir.join("vise_core.dll").is_file()
    }

    fn has_vice_hook(&self) -> bool {
        self.mods_dir.join("ViceHook.dll").is_file()
    }

    fn has_kerosene(&self) -> bool {
        self.mods_dir.join("Kerosene.asi").is_file()
    }

    fn dir_for(&self, dest: &str) -> Option<PathBuf> {
        match dest.to_lowercase().as_str() {
            "mods" => Some(self.mods_dir.clone()),
            "exemods" => Some(match &self.loader_dir {
                Some(loader) => loader.join("mods"),
                None => self.mods_dir.clone(),
            }),
            "loader" => self.loader_dir.clone(),
            "plugins" => Some(self.vise_plugins_dir.clone()),
            "scripts" => Some(self.vise_scripts_dir.clone()),
            "vise" => Some(self.vise_dir.clone()),
            _ => None,
        }
    }

    fn legacy_mods_dirs(&self) -> Vec<PathBuf> {
        vec![
            self.app_dir.join("bin").join("mods"),
            self.app_dir.join("mods"),
            self.app_dir.join("game").join("mods"),
        ]
    }

    fn for_port(local_root: &Path, settings: &Settings, port_id: &str) -> Self {
        let port_id = port_id.trim();
        let app = store::app_dir(local_root, settings, port_id);
        let port_dir = store::port_dir(local_root, settings, port_id);
        let local = vl_platform::data_home();
        let id = port_id.to_lowercase();
        let game_dir = port_dir.join("game");
        let bin_dir = app.join("bin");
        let mut exe_dir = app.clone();
        let mods_dir: PathBuf;
        let mut loader_dir: Option<PathBuf> = None;
        let mut family = "unknown".to_owned();

        if id == "pengvin" {
            // PengVIn has its own native .so mod loader and builds its mods from source.
            family = "pengvin".to_owned();
            mods_dir = local.join("PengVIn").join("mods");
        } else if bin_dir.join("larp.exe").is_file() {
            exe_dir = bin_dir.clone();
            family = if id == "larp-dilih" || app.join("dilih-stable.exe").is_file() {
                "dilih"
            } else {
                "larp"
            }
            .to_owned();
            mods_dir = app.join("mods");
            loader_dir = Some(exe_dir.clone());
        } else if app.join("vodka.exe").is_file() {
            exe_dir = app.clone();
            family = "vodka".to_owned();
            mods_dir = app.join("mods");
            loader_dir = Some(app.clone());
        } else if app.join("whiskey.exe").is_file() {
            exe_dir = app.clone();
            family = "whiskey".to_owned();
            mods_dir = app.join("mods");
            loader_dir = Some(app.clone());
        } else if app.join("MiniXS.exe").is_file() {
            exe_dir = app.clone();
            family = "minixs".to_owned();
            mods_dir = local.join("larp").join("mods");
        } else if dir_has_exe(&app.join("engine")) {
            exe_dir = app.join("engine");
            family = "shadder".to_owned();
            mods_dir = exe_dir.join("mods");
            loader_dir = Some(exe_dir.clone());
        } else if game_dir.join("darner.exe").is_file() {
            exe_dir = game_dir.clone();
            family = "darner".to_owned();
            mods_dir = local.join("darner").join("mods");
        } else if let Some(victory_exe) = find_victory_exe(&port_dir, &app) {
            exe_dir = victory_exe
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| app.clone());
            family = "victory".to_owned();
            mods_dir = local.join("victory").join("mods");
        } else if id.contains("darner") {
            exe_dir = if game_dir.is_dir() {
                game_dir.clone()
            } else {
                app.clone()
            };
            family = "darner".to_owned();
            mods_dir = local.join("darner").join("mods");
        } else if id.contains("victory")
            || id.contains("foxhound")
            || id.contains("dexnom")
            || id.contains("oceandrive")
            || id.contains("revictory")
        {
            exe_dir = if game_dir.is_dir() {
                game_dir.clone()
            } else {
                app.clone()
            };
            family = "victory".to_owned();
            mods_dir = local.join("victory").join("mods");
        } else if id == "minixs" || id.starts_with("minixs") {
            exe_dir = app.clone();
            family = "minixs".to_owned();
            mods_dir = local.join("larp").join("mods");
        } else if app.join("larp.exe").is_file() {
            exe_dir = app.clone();
            family = "larp".to_owned();
            mods_dir = app.join("mods");
            loader_dir = Some(app.clone());
        } else if id == "cnf"
            || id.starts_with("cnf")
            || id.contains("gimzzy")
            || id.contains("larp")
            || id == "bandaid"
            || id.contains("justcity")
        {
            exe_dir = if bin_dir.is_dir() {
                bin_dir.clone()
            } else {
                app.clone()
            };
            family = if id == "larp-dilih" { "dilih" } else { "larp" }.to_owned();
            mods_dir = app.join("mods");
            if family == "larp" {
                loader_dir = Some(exe_dir.clone());
            }
        } else {
            exe_dir = if bin_dir.is_dir() {
                bin_dir.clone()
            } else {
                app.clone()
            };
            mods_dir = app.join("mods");
        }

        let dilih = family == "dilih";
        let dilih_vise = bin_dir.join("vise");
        let vise_dir = if dilih && dilih_vise.is_dir() {
            dilih_vise
        } else {
            exe_dir.clone()
        };
        let vise_plugins_dir = vise_dir.join("plugins");
        let vise_scripts_dir = vise_dir.join("scripts");
        Self {
            family,
            app_dir: app,
            mods_dir,
            loader_dir,
            vise_dir,
            vise_plugins_dir,
            vise_scripts_dir,
        }
    }
}

fn dir_has_exe(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    dir_entries(dir).iter().any(|path| {
        path.is_file()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    })
}

fn find_victory_exe(port_dir: &Path, app: &Path) -> Option<PathBuf> {
    [
        app.join("target")
            .join("foxhound-windows-x64")
            .join("Foxhound.exe"),
        app.join("target")
            .join("foxhound-windows-x64")
            .join("foxhound.exe"),
        port_dir.join("runtime").join("victory-play.exe"),
        port_dir.join("runtime").join("victory.exe"),
        port_dir.join("game").join("victory.exe"),
        port_dir.join("game").join("Foxhound.exe"),
        port_dir.join("game").join("foxhound.exe"),
        port_dir.join("game").join("OceanDrive.exe"),
        port_dir.join("game").join("revictory.exe"),
        app.join("victory.exe"),
        app.join("revictory.exe"),
        app.join("Foxhound.exe"),
        app.join("OceanDrive.exe"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

// ---------------------------------------------------------------- plan builders

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedFile {
    source: PathBuf,
    dest: String,
    rel: String,
}

fn dir_entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    paths
}

fn files_under(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for path in dir_entries(dir) {
            if path.is_dir() {
                walk(&path, out);
            } else if path.is_file() {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    if root.is_dir() {
        walk(root, &mut out);
    }
    out
}

fn rel_of(root: &Path, full: &Path) -> String {
    let relative = full.strip_prefix(root).unwrap_or(full);
    relative
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("/")
}

fn wildcard_base(pattern: &str) -> String {
    let Some(star) = pattern.find(['*', '?']) else {
        return String::new();
    };
    match pattern[..star].rfind('/') {
        Some(slash) => pattern[..slash].to_owned(),
        None => String::new(),
    }
}

/// Case-insensitive glob where `*`/`?` stay inside a path segment and `**` crosses `/`.
fn glob_match(pattern: &str, text: &str) -> bool {
    enum Token {
        Star,
        DoubleStar,
        Any,
        Char(char),
    }
    let mut tokens: Vec<Token> = Vec::new();
    let lower_pattern = pattern.to_lowercase();
    let mut chars = lower_pattern.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '*' => {
                if chars.peek() == Some(&'*') {
                    chars.next();
                    tokens.push(Token::DoubleStar);
                } else {
                    tokens.push(Token::Star);
                }
            }
            '?' => tokens.push(Token::Any),
            other => tokens.push(Token::Char(other)),
        }
    }
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let rows = tokens.len() + 1;
    let cols = text.len() + 1;
    let mut dp = vec![vec![false; cols]; rows];
    dp[tokens.len()][text.len()] = true;
    for i in (0..tokens.len()).rev() {
        for j in (0..=text.len()).rev() {
            dp[i][j] = match tokens[i] {
                Token::DoubleStar => dp[i + 1][j] || (j < text.len() && dp[i][j + 1]),
                Token::Star => dp[i + 1][j] || (j < text.len() && text[j] != '/' && dp[i][j + 1]),
                Token::Any => j < text.len() && text[j] != '/' && dp[i + 1][j + 1],
                Token::Char(expected) => j < text.len() && text[j] == expected && dp[i + 1][j + 1],
            };
        }
    }
    dp[0][0]
}

fn is_junk_file(name: &str) -> bool {
    let lower = base_name(name).to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".pdb") {
        return true;
    }
    if lower.ends_with(".txt")
        || lower.ends_with(".cmd")
        || lower.ends_with(".bat")
        || lower.ends_with(".ps1")
        || lower.ends_with(".sh")
    {
        let stem = lower
            .rsplit_once('.')
            .map_or(lower.as_str(), |(stem, _)| stem);
        return [
            "readme",
            "license",
            "licence",
            "changelog",
            "notice",
            "credits",
            "third",
            "contributing",
            "install",
            "uninstall",
            "build",
            "playtest",
            "testing",
            "security",
            "support",
        ]
        .iter()
        .any(|prefix| stem.starts_with(prefix));
    }
    ["license", "licence", "notice", "readme", "changelog"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

const JUNK_DIRS: [&str; 20] = [
    "source",
    "src",
    "tests",
    "test",
    "tools",
    "docs",
    "doc",
    "screenshots",
    "assets",
    "setup",
    "patches",
    ".github",
    ".git",
    "licenses",
    "licence",
    "license",
    "examples",
    "__pycache__",
    "sdk",
    "upstream",
];

fn auto_mods_plan(root: &Path, plan: &mut Vec<PlannedFile>) {
    let entries = dir_entries(root);
    if let Some(mods) = entries.iter().find(|path| {
        path.is_dir()
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("mods"))
    }) {
        for file in files_under(mods) {
            let rel = rel_of(mods, &file);
            plan.push(PlannedFile {
                source: file,
                dest: "mods".to_owned(),
                rel,
            });
        }
        return;
    }
    for entry in entries {
        let Some(name) = entry
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        if entry.is_dir() {
            if JUNK_DIRS.contains(&name.to_lowercase().as_str()) {
                continue;
            }
            for file in files_under(&entry) {
                let rel = normalize_rel(&format!("{name}/{}", rel_of(&entry, &file)));
                plan.push(PlannedFile {
                    source: file,
                    dest: "mods".to_owned(),
                    rel,
                });
            }
        } else if entry.is_file() {
            if is_junk_file(&name) {
                continue;
            }
            plan.push(PlannedFile {
                source: entry,
                dest: "mods".to_owned(),
                rel: name,
            });
        }
    }
}

fn has_vise_shape(root: &Path) -> bool {
    ["plugins", "scripts", "bin/plugins", "bin/scripts"]
        .iter()
        .any(|rel| {
            root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR))
                .is_dir()
        })
}

fn auto_vise_plan(root: &Path, plan: &mut Vec<PlannedFile>) -> Result<(), String> {
    let mut plugins = 0usize;
    let mut scripts = 0usize;
    for (prefix, dest) in [
        ("plugins", "plugins"),
        ("scripts", "scripts"),
        ("bin/plugins", "plugins"),
        ("bin/scripts", "scripts"),
    ] {
        let dir = root.join(prefix.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !dir.is_dir() {
            continue;
        }
        for file in files_under(&dir) {
            let rel = rel_of(&dir, &file);
            plan.push(PlannedFile {
                source: file,
                dest: dest.to_owned(),
                rel,
            });
            if dest == "plugins" {
                plugins += 1;
            } else {
                scripts += 1;
            }
        }
    }
    let mods = root.join("mods");
    if mods.is_dir() {
        for file in files_under(&mods) {
            let rel = format!("mods/{}", rel_of(&mods, &file));
            plan.push(PlannedFile {
                source: file,
                dest: "vise".to_owned(),
                rel,
            });
        }
    }
    let bin = root.join("bin");
    if bin.is_dir() {
        for path in dir_entries(&bin) {
            if path.is_file()
                && path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("vise.ini"))
            {
                plan.push(PlannedFile {
                    source: path,
                    dest: "vise".to_owned(),
                    rel: "vise.ini".to_owned(),
                });
            }
        }
    }
    // Loose plugins/scripts at the root (e.g. a plain .asi or .luau plugin zip).
    for path in dir_entries(root) {
        if !path.is_file() {
            continue;
        }
        let Some(name) = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        let lower = name.to_lowercase();
        if lower.ends_with(".asi") || lower.ends_with(".dll") {
            plan.push(PlannedFile {
                source: path,
                dest: "plugins".to_owned(),
                rel: name,
            });
            plugins += 1;
        } else if lower.ends_with(".luau") {
            plan.push(PlannedFile {
                source: path,
                dest: "scripts".to_owned(),
                rel: name,
            });
            scripts += 1;
        } else if lower.ends_with(".ini") && plugins > 0 {
            plan.push(PlannedFile {
                source: path,
                dest: "plugins".to_owned(),
                rel: name,
            });
        }
    }
    if plan.is_empty() || (plugins == 0 && scripts == 0) {
        return Err(
            "This release does not contain VISE plugins or scripts in a known layout (plugins\\, scripts\\ or .asi/.luau files)."
                .to_owned(),
        );
    }
    Ok(())
}

fn vise_bundle_plan(root: &Path, plan: &mut Vec<PlannedFile>) {
    for file in files_under(root) {
        let rel = rel_of(root, &file);
        let lower = rel.to_lowercase();
        if lower.starts_with("install-vise.") || lower == "readme.md" || lower == "sha256sums.txt" {
            continue;
        }
        if lower.contains("/.disabled/") || lower.ends_with("/readme.txt") {
            continue;
        }
        let top = lower.split('/').next().unwrap_or("");
        if matches!(
            top,
            "xinput1_4.dll"
                | "vise_core.dll"
                | "vise.ini"
                | "vicehook.dll"
                | "vise-bundle.json"
                | "profiles"
                | "plugins"
                | "scripts"
                | "mods"
        ) {
            plan.push(PlannedFile {
                source: file,
                dest: "vise".to_owned(),
                rel,
            });
        }
    }
}

fn add_copy_pattern(
    root: &Path,
    rule: &CopyRule,
    plan: &mut Vec<PlannedFile>,
) -> Result<(), String> {
    let src = normalize_rel(&rule.src);
    let has_wild = src.contains('*') || src.contains('?');
    let files: Vec<(PathBuf, String)> = files_under(root)
        .into_iter()
        .map(|file| {
            let rel = rel_of(root, &file);
            (file, rel)
        })
        .collect();
    let matched: Vec<&(PathBuf, String)> = files
        .iter()
        .filter(|(_, rel)| glob_match(&src, rel))
        .collect();
    if !has_wild {
        let Some(first) = matched.first() else {
            return Err(format!(
                "The release file '{src}' is missing from the archive."
            ));
        };
        let to = match rule.to.as_deref() {
            Some(to) if !to.trim().is_empty() => normalize_rel(to),
            _ => base_name(&src).to_owned(),
        };
        plan.push(PlannedFile {
            source: first.0.clone(),
            dest: rule.dest.clone(),
            rel: to,
        });
        return Ok(());
    }
    if matched.is_empty() {
        return Err(format!("The release carries no files matching '{src}'."));
    }
    let base_dir = wildcard_base(&src);
    for (abs, rel) in matched {
        let stripped = if !base_dir.is_empty()
            && rel.len() > base_dir.len() + 1
            && rel[..base_dir.len()].eq_ignore_ascii_case(&base_dir)
            && rel.as_bytes()[base_dir.len()] == b'/'
        {
            rel[base_dir.len() + 1..].to_owned()
        } else {
            rel.clone()
        };
        let to = match rule.to.as_deref() {
            Some(to) if !to.trim().is_empty() => combine_rel(to, &stripped),
            _ => stripped,
        };
        plan.push(PlannedFile {
            source: abs.clone(),
            dest: rule.dest.clone(),
            rel: to,
        });
    }
    Ok(())
}

fn apply_variant(
    rule: &ModRule,
    family: &str,
    root: &Path,
    plan: &mut Vec<PlannedFile>,
    direct_file: Option<&Path>,
) -> Result<(), String> {
    let Some(variant) = rule.variants.get(family) else {
        return Err(variant_family_error(rule, family));
    };
    let src = normalize_rel(&variant.src);
    let full = direct_file
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.join(src.replace('/', std::path::MAIN_SEPARATOR_STR)));
    if !full.is_file() {
        return Err(format!(
            "The release file '{src}' is missing from the archive."
        ));
    }
    let rel = variant
        .to
        .clone()
        .unwrap_or_else(|| base_name(&src).to_owned());
    plan.push(PlannedFile {
        source: full,
        dest: variant.dest.clone(),
        rel,
    });
    Ok(())
}

fn variant_family_error(rule: &ModRule, family: &str) -> String {
    let names = rule
        .variants
        .keys()
        .map(|key| family_label(key))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "This mod is built for {names} only; {} is not one of them.",
        family_label(family)
    )
}

fn build_zip_plan(
    rule: Option<&ModRule>,
    kind: &str,
    layout: &ModLayout,
    root: &Path,
    plan: &mut Vec<PlannedFile>,
) -> Result<(), String> {
    if kind == "kerosene" {
        let mods_root = root.join("mods");
        if mods_root.is_dir() {
            for file in files_under(&mods_root) {
                let rel = rel_of(&mods_root, &file);
                plan.push(PlannedFile {
                    source: file,
                    dest: "mods".to_owned(),
                    rel,
                });
            }
        }
        if layout.loader_dir.is_some()
            && !matches!(layout.family.as_str(), "minixs" | "victory" | "darner")
        {
            let bin = root.join("bin");
            if bin.is_dir() {
                for path in dir_entries(&bin) {
                    if let Some(name) = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned)
                        && path.is_file()
                    {
                        plan.push(PlannedFile {
                            source: path,
                            dest: "loader".to_owned(),
                            rel: name,
                        });
                    }
                }
            }
        }
        return Ok(());
    }
    if kind == "vise-bundle" {
        vise_bundle_plan(root, plan);
        return Ok(());
    }
    if let Some(rule) = rule
        && !rule.variants.is_empty()
    {
        apply_variant(rule, &layout.family, root, plan, None)?;
        return Ok(());
    }
    if let Some(rule) = rule
        && !rule.copy.is_empty()
    {
        for copy in &rule.copy {
            add_copy_pattern(root, copy, plan)?;
        }
        return Ok(());
    }
    if kind == "vise" {
        return auto_vise_plan(root, plan);
    }
    if kind == "mods" {
        auto_mods_plan(root, plan);
        return Ok(());
    }
    // No rule: infer the layout from the archive's shape.
    if has_vise_shape(root) {
        return auto_vise_plan(root, plan);
    }
    auto_mods_plan(root, plan);
    Ok(())
}

// ---------------------------------------------------------------- releases / assets

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseAsset {
    name: String,
    url: String,
    size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    tag: String,
    assets: Vec<ReleaseAsset>,
}

fn resolve_release(settings: &Settings, repo: &str) -> Result<Release, String> {
    let repo = repo.trim();
    if repo.is_empty() {
        return Err("This mod has no repository to download from.".to_owned());
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let request = net::agent(Some(settings))
        .get(&url)
        .set("Accept", "application/vnd.github+json");
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let remaining = response.header("X-RateLimit-Remaining").unwrap_or("");
            if code == 429 || remaining.trim() == "0" {
                return Err(rate_limit_message(&response));
            }
            if code == 404 {
                return Err(format!("{repo} has no published GitHub release."));
            }
            return Err(format!(
                "GitHub returned {code} for {repo}'s latest release."
            ));
        }
        Err(error) => return Err(format!("{url}: {error}")),
    };
    let text = response
        .into_string()
        .map_err(|error| format!("{url}: {error}"))?;
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("{url}: invalid JSON: {error}"))?;
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let mut assets = Vec::new();
    if let Some(items) = root.get("assets").and_then(Value::as_array) {
        for item in items {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let url = item
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let size = item.get("size").and_then(Value::as_i64).unwrap_or(0);
            if !name.is_empty() && !url.is_empty() {
                assets.push(ReleaseAsset { name, url, size });
            }
        }
    }
    if assets.is_empty() {
        return Err("That release has no files to install.".to_owned());
    }
    Ok(Release { tag, assets })
}

fn rate_limit_message(response: &ureq::Response) -> String {
    let mut when = String::new();
    if let Some(epoch) = response
        .header("X-RateLimit-Reset")
        .and_then(|value| value.trim().parse::<i64>().ok())
    {
        let rem = epoch.rem_euclid(86400);
        when = format!(
            " It resets at {:02}:{:02} UTC.",
            rem / 3600,
            (rem % 3600) / 60
        );
    } else if let Some(seconds) = response
        .header("Retry-After")
        .and_then(|value| value.trim().parse::<i64>().ok())
    {
        when = format!(" Try again in {} min.", ((seconds + 59) / 60).max(1));
    }
    format!(
        "GitHub's hourly request limit is used up (60 requests an hour, shared by the whole connection).{when} Try again then."
    )
}

fn download_with_progress(
    url: &str,
    dest: &Path,
    settings: &Settings,
    progress: &Reporter,
    name: &str,
) -> Result<(), String> {
    let mut last_report: Option<Instant> = None;
    net::download_to(url, dest, Some(settings), &mut |done, total| {
        let now = Instant::now();
        let due = last_report
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(120))
            || total.is_some_and(|total| done >= total);
        if !due {
            return;
        }
        last_report = Some(now);
        let percent = total
            .filter(|total| *total > 0)
            .map(|total| (done as f64 * 100.0 / total as f64).min(100.0));
        let detail = match total.filter(|total| *total > 0) {
            Some(total) => format!(
                "{name} — {:.1} MB of {:.1} MB",
                done as f64 / 1_048_576.0,
                total as f64 / 1_048_576.0
            ),
            None => format!("{name} — {:.1} MB", done as f64 / 1_048_576.0),
        };
        progress.progress(percent, detail);
    })?;
    progress.progress(Some(100.0), format!("{name} — done"));
    Ok(())
}

fn pick_asset<'a>(release: &'a Release, pattern: &str) -> Result<&'a ReleaseAsset, String> {
    if let Some(hit) = release
        .assets
        .iter()
        .find(|asset| glob_match(pattern, &asset.name))
    {
        return Ok(hit);
    }
    let names = release
        .assets
        .iter()
        .map(|asset| asset.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Release {} has no file matching '{pattern}'. Files: {names}.",
        release.tag
    ))
}

fn pick_kerosene_asset(release: &Release, family: &str) -> Result<String, String> {
    let suffix = if matches!(family, "victory" | "darner") {
        "-victory-darner.zip"
    } else {
        "-larp.zip"
    };
    if let Some(hit) = release.assets.iter().find(|asset| {
        let lower = asset.name.to_lowercase();
        lower.ends_with(suffix) && lower.ends_with(".zip")
    }) {
        return Ok(hit.name.clone());
    }
    let names = release
        .assets
        .iter()
        .map(|asset| asset.name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Release {} has no {} file; it provides {names}.",
        release.tag,
        suffix.trim_start_matches('-')
    ))
}

fn pick_main_asset(
    release: &Release,
    rule: Option<&ModRule>,
    family: &str,
) -> Result<String, String> {
    if let Some(rule) = rule {
        if !rule.assets.is_empty() {
            let key = if matches!(family, "victory" | "darner") {
                "victory"
            } else {
                "larp"
            };
            let pattern = rule
                .assets
                .get(key)
                .or_else(|| rule.assets.values().next())
                .map(String::as_str)
                .unwrap_or("");
            return Ok(pick_asset(release, pattern)?.name.clone());
        }
        if let Some(asset) = rule
            .asset
            .as_deref()
            .filter(|asset| !asset.trim().is_empty())
        {
            return Ok(pick_asset(release, asset)?.name.clone());
        }
        if !rule.variants.is_empty() && !rule.variants.contains_key(family) {
            return Err(variant_family_error(rule, family));
        }
    }
    let zip = release
        .assets
        .iter()
        .filter(|asset| asset.name.to_lowercase().ends_with(".zip"))
        .max_by_key(|asset| (asset.name.to_lowercase().contains("mod"), asset.size));
    if let Some(zip) = zip {
        return Ok(zip.name.clone());
    }
    let single = release.assets.iter().find(|asset| {
        let lower = asset.name.to_lowercase();
        lower.ends_with(".asi") || lower.ends_with(".dll") || lower.ends_with(".luau")
    });
    if let Some(single) = single {
        return Ok(single.name.clone());
    }
    Err("That release has no zip, dll, asi or luau file to install.".to_owned())
}

// ---------------------------------------------------------------- dependencies

fn ensure_vise(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    layout: &ModLayout,
    progress: &Reporter,
) -> Result<(), String> {
    progress.progress(None, "Finding the VISE loader release…");
    let release = resolve_release(settings, "letilav0/VISE")?;
    let name = pick_asset(&release, "VISE-Runner-Bundle-*-windows-x64.zip")?
        .name
        .clone();
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(&name))
        .ok_or_else(|| format!("Release {} does not carry {name}.", release.tag))?;
    let temp = TempDir::new("vice-vise")?;
    let file = temp.path().join(&name);
    progress.progress(None, format!("Downloading {name}…"));
    download_with_progress(&asset.url, &file, settings, progress, &name)?;
    progress.progress(None, format!("Extracting {name}…"));
    let root = extract_root(&file, temp.path())?;
    let mut plan = Vec::new();
    vise_bundle_plan(&root, &mut plan);
    if plan.is_empty() {
        return Err("The VISE bundle was empty.".to_owned());
    }
    fs::create_dir_all(&layout.vise_dir)
        .map_err(|error| format!("{}: {error}", layout.vise_dir.display()))?;
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let installed = read_installed(local_root)?;
    let previous_index = installed.iter().position(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case("vise")
    });
    let claimed: HashSet<String> = installed
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != previous_index)
        .filter(|(_, entry)| {
            entry.port_id.eq_ignore_ascii_case(port_id)
                && !entry.mod_id.eq_ignore_ascii_case("vise")
        })
        .flat_map(|(_, entry)| keys_of(entry))
        .collect();
    let mut keep: HashSet<String> = HashSet::new();
    for item in &plan {
        let rel = normalize_rel(&item.rel);
        let key = path_key("vise", &rel);
        let target = layout
            .vise_dir
            .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if rel.eq_ignore_ascii_case("vise.ini") && target.is_file() {
            keep.insert(key);
            continue;
        }
        if claimed.contains(&key) {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::copy(&item.source, &target).map_err(|error| {
            format!("{} -> {}: {error}", item.source.display(), target.display())
        })?;
        map.entry("vise".to_owned()).or_default().push(rel);
        keep.insert(key);
    }
    if let Some(index) = previous_index {
        delete_files(layout, &installed[index], &keep);
    }
    let mut kept: Vec<InstalledEntry> = installed
        .into_iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != previous_index)
        .map(|(_, entry)| entry)
        .collect();
    let files = map
        .get("vise")
        .map(|rels| rels.iter().map(|rel| format!("vise:{rel}")).collect())
        .unwrap_or_default();
    kept.push(InstalledEntry {
        mod_id: "vise".to_owned(),
        name: "VISE".to_owned(),
        version: release.tag.clone(),
        port_id: port_id.trim().to_owned(),
        source: "letilav0/VISE".to_owned(),
        installed_at: store::now_iso(),
        files,
        layout_version: 2,
        file_map: map,
        hashes: BTreeMap::new(),
    });
    save_installed(local_root, &kept)?;
    Ok(())
}

fn ensure_vice_hook(
    settings: &Settings,
    layout: &ModLayout,
    progress: &Reporter,
) -> Result<(), String> {
    progress.progress(None, "Finding the ViceHook release…");
    let release = resolve_release(settings, "ACDevkit/Kerosene")?;
    let name = pick_kerosene_asset(&release, &layout.family)?;
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(&name))
        .ok_or_else(|| format!("Release {} does not carry {name}.", release.tag))?;
    let temp = TempDir::new("vice-hook")?;
    let file = temp.path().join(&name);
    progress.progress(None, format!("Downloading {name}…"));
    download_with_progress(&asset.url, &file, settings, progress, &name)?;
    progress.progress(None, format!("Extracting {name}…"));
    let root = extract_root(&file, temp.path())?;
    let hook = root.join("mods").join("ViceHook.dll");
    if !hook.is_file() {
        return Err("The ViceHook download did not contain ViceHook.dll.".to_owned());
    }
    fs::create_dir_all(&layout.mods_dir)
        .map_err(|error| format!("{}: {error}", layout.mods_dir.display()))?;
    fs::copy(&hook, layout.mods_dir.join("ViceHook.dll"))
        .map_err(|error| format!("{}: {error}", hook.display()))?;
    if let Some(loader_dir) = &layout.loader_dir
        && !matches!(layout.family.as_str(), "minixs" | "victory" | "darner")
    {
        let loader = root.join("bin").join("xinput1_4.dll");
        if loader.is_file() {
            fs::create_dir_all(loader_dir)
                .map_err(|error| format!("{}: {error}", loader_dir.display()))?;
            fs::copy(&loader, loader_dir.join("xinput1_4.dll"))
                .map_err(|error| format!("{}: {error}", loader.display()))?;
        }
    }
    Ok(())
}

fn ensure_vice_hook_loader(
    settings: &Settings,
    layout: &ModLayout,
    progress: &Reporter,
) -> Result<(), String> {
    progress.progress(None, "Finding the ViceHook loader release…");
    let release = resolve_release(settings, "ACDevkit/Kerosene")?;
    let name = pick_kerosene_asset(&release, &layout.family)?;
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(&name))
        .ok_or_else(|| format!("Release {} does not carry {name}.", release.tag))?;
    let temp = TempDir::new("vice-hook-l")?;
    let file = temp.path().join(&name);
    progress.progress(None, format!("Downloading {name}…"));
    download_with_progress(&asset.url, &file, settings, progress, &name)?;
    progress.progress(None, format!("Extracting {name}…"));
    let root = extract_root(&file, temp.path())?;
    let loader = root.join("bin").join("xinput1_4.dll");
    if loader.is_file()
        && let Some(loader_dir) = &layout.loader_dir
    {
        fs::create_dir_all(loader_dir)
            .map_err(|error| format!("{}: {error}", loader_dir.display()))?;
        fs::copy(&loader, loader_dir.join("xinput1_4.dll"))
            .map_err(|error| format!("{}: {error}", loader.display()))?;
    }
    Ok(())
}

fn ensure_darner_mods_setting() {
    let dir = vl_platform::data_home().join("darner");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("darner-settings.txt");
    let text = fs::read_to_string(&path).unwrap_or_default();
    if text
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case("DARNER_MODS=1"))
    {
        return;
    }
    let sep = if !text.is_empty() && !text.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let _ = fs::write(&path, format!("{text}{sep}DARNER_MODS=1\n"));
}

// ---------------------------------------------------------------- archive / fs helpers

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Result<Self, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|span| span.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file =
        fs::File::open(zip_path).map_err(|error| format!("{}: {error}", zip_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("{}: {error}", zip_path.display()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("{}: {error}", zip_path.display()))?;
        let Some(rel) = entry.enclosed_name().map(Path::to_path_buf) else {
            return Err(format!(
                "The archive carries an unsafe file path: {}",
                entry.name()
            ));
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            let mut target =
                fs::File::create(&out).map_err(|error| format!("{}: {error}", out.display()))?;
            io::copy(&mut entry, &mut target)
                .map_err(|error| format!("{}: {error}", out.display()))?;
        }
    }
    Ok(())
}

/// Extracts a release zip to a temp folder and returns the folder after unwrapping one wrapper directory.
fn extract_root(zip_path: &Path, temp: &Path) -> Result<PathBuf, String> {
    let x = temp.join("x");
    if x.is_dir() {
        let _ = fs::remove_dir_all(&x);
    }
    fs::create_dir_all(&x).map_err(|error| format!("{}: {error}", x.display()))?;
    extract_zip(zip_path, &x)?;
    let entries = dir_entries(&x);
    if entries.len() == 1 && entries[0].is_dir() {
        let name = entries[0]
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !matches!(name.as_str(), "mods" | "bin" | "plugins" | "scripts") {
            return Ok(entries[0].clone());
        }
    }
    Ok(x)
}

fn same_path(a: &Path, b: &Path) -> bool {
    let absolute = |path: &Path| {
        let full = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        full.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    absolute(a) == absolute(b)
}

fn file_sha256(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

fn append_off(dir: &Path) -> PathBuf {
    match dir.file_name() {
        Some(name) => {
            let mut off = name.to_os_string();
            off.push(".off");
            dir.with_file_name(off)
        }
        None => PathBuf::from(format!("{}.off", dir.display())),
    }
}

fn strip_off(off: &Path) -> Option<PathBuf> {
    let text = off.to_string_lossy();
    let bytes = text.as_bytes();
    if bytes.len() > 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".off") {
        Some(PathBuf::from(&text[..text.len() - 4]))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::AppEvent;
    use std::sync::mpsc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "vl-mods-actions-{tag}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, relative: &str, text: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn reporter() -> (Reporter, mpsc::Receiver<AppEvent>) {
        let (tx, rx) = mpsc::channel();
        (Reporter::new(tx, "test", None), rx)
    }

    fn make_zip(path: &Path, entries: &[(&str, &str)]) {
        let file = fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        for (name, content) in entries {
            let options = zip::write::FileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file(*name, options).unwrap();
            io::Write::write_all(&mut writer, content.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    fn repo_assets() -> AssetLayout {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        AssetLayout::from_root(repo)
    }

    #[test]
    fn glob_and_path_helpers_match_the_reference() {
        assert!(glob_match("*.zip", "mod.zip"));
        assert!(glob_match("*.zip", "MOD.ZIP"));
        assert!(!glob_match("*.zip", "dir/mod.zip"));
        assert!(glob_match("**/*.zip", "a/b/c.zip"));
        assert!(!glob_match("**/*.zip", "c.zip"));
        assert!(glob_match("MozaWheelBridge.asi", "mozawheelbridge.asi"));
        assert!(glob_match("vise.ini", "VISE.INI"));
        assert!(glob_match("plugin.?ll", "plugin.dll"));
        assert!(!glob_match("plugin.?ll", "plugin/all"));
        assert!(glob_match(
            "VISE-Runner-Bundle-*-windows-x64.zip",
            "VISE-Runner-Bundle-1.2-windows-x64.zip"
        ));
        assert_eq!(wildcard_base("x3viceStuff/**"), "x3viceStuff");
        assert_eq!(wildcard_base("payload/plugins/**"), "payload/plugins");
        assert_eq!(wildcard_base("*.dll"), "");
        assert_eq!(wildcard_base("plain.dll"), "");

        assert_eq!(normalize_rel("\\a\\b/"), "a/b");
        assert_eq!(normalize_rel(" /x/y/ "), " /x/y/ ");
        assert_eq!(path_key("Mods", "\\A/B/"), "mods|a/b");
        assert_eq!(combine_rel("x", ""), "x");
        assert_eq!(combine_rel("", "y"), "y");
        assert_eq!(combine_rel("a/", "/b"), "a/b");
        assert_eq!(base_name("a/b\\C.dll"), "C.dll");
    }

    #[test]
    fn junk_detection_matches_reference() {
        assert!(is_junk_file("README.md"));
        assert!(is_junk_file("foo.pdb"));
        assert!(is_junk_file("install.cmd"));
        assert!(is_junk_file("uninstall.bat"));
        assert!(is_junk_file("readme_en.txt"));
        assert!(is_junk_file("changelog.txt"));
        assert!(is_junk_file("LICENSE"));
        assert!(is_junk_file("notice.ps1"));
        assert!(!is_junk_file("mod.dll"));
        assert!(!is_junk_file("data.txt"));
        assert!(!is_junk_file("installed.dll"));
        assert!(!is_junk_file("plugin.dll"));
        // The reference's prefix check also catches names like changelog.dll.
        assert!(is_junk_file("changelog.dll"));
    }

    #[test]
    fn catalogue_validation_and_banner_urls() {
        let (root, count) = parse_catalogue(
            r#"{"mods":[
                {"id":"one","gh":{"image":"https://x/a.png"}},
                {"id":"two","hidden":true},
                {"id":"","gh":{}},
                {"id":"three","gh":{"image":"https://x/a.png"}}
            ]}"#,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(banner_urls(&root), ["https://x/a.png"]);
        assert!(parse_catalogue(r#"{"mods":[{"hidden":true}]}"#).is_err());
        assert!(parse_catalogue(r#"{"mods":[]}"#).is_err());
        assert!(parse_catalogue("[broken").is_err());
        assert!(parse_catalogue("\u{feff}{\"mods\":[{\"id\":\"ok\"}]}").is_ok());

        let key = image_cache_key("abc");
        assert_eq!(
            key,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(image_cache_key("a"), image_cache_key("b"));
    }

    #[test]
    fn plan_builders_follow_reference_layout_selection() {
        let root = temp_root("plans");
        write(&root, "mods/a.dll", "a");
        write(&root, "mods/data/b.bin", "b");
        write(&root, "readme.md", "readme");
        write(&root, "src/code.c", "code");
        let mut plan = Vec::new();
        auto_mods_plan(&root, &mut plan);
        let rels: Vec<(&str, &str)> = plan
            .iter()
            .map(|item| (item.dest.as_str(), item.rel.as_str()))
            .collect();
        assert_eq!(rels, [("mods", "a.dll"), ("mods", "data/b.bin")]);

        let flat = temp_root("flat");
        write(&flat, "readme.md", "readme");
        write(&flat, "tool.dll", "dll");
        write(&flat, "data/x.bin", "x");
        write(&flat, "src/ignored.c", "c");
        write(&flat, "install.txt", "i");
        let mut plan = Vec::new();
        auto_mods_plan(&flat, &mut plan);
        let rels: Vec<&str> = plan.iter().map(|item| item.rel.as_str()).collect();
        assert_eq!(rels, ["data/x.bin", "tool.dll"]);

        let vise = temp_root("vise");
        write(&vise, "plugins/p.asi", "p");
        write(&vise, "scripts/s.luau", "s");
        write(&vise, "bin/vise.ini", "i");
        write(&vise, "bin/plugins/bp.dll", "bp");
        write(&vise, "mods/m.dll", "m");
        write(&vise, "loose.dll", "l");
        write(&vise, "loose.ini", "li");
        assert!(has_vise_shape(&vise));
        let mut plan = Vec::new();
        auto_vise_plan(&vise, &mut plan).unwrap();
        let mut rows: Vec<(&str, &str)> = plan
            .iter()
            .map(|item| (item.dest.as_str(), item.rel.as_str()))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            [
                ("plugins", "bp.dll"),
                ("plugins", "loose.dll"),
                ("plugins", "loose.ini"),
                ("plugins", "p.asi"),
                ("scripts", "s.luau"),
                ("vise", "mods/m.dll"),
                ("vise", "vise.ini"),
            ]
        );

        let empty = temp_root("empty");
        write(&empty, "readme.md", "r");
        let mut plan = Vec::new();
        let error = auto_vise_plan(&empty, &mut plan).unwrap_err();
        assert!(error.contains("VISE plugins or scripts"));
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(flat);
        let _ = fs::remove_dir_all(vise);
        let _ = fs::remove_dir_all(empty);
    }

    #[test]
    fn copy_patterns_variants_and_zip_plan_follow_rules() {
        let root = temp_root("copy");
        write(&root, "payload/plugins/p.asi", "p");
        write(&root, "payload/plugins/sub/q.ini", "q");
        write(&root, "payload/scripts/s.luau", "s");
        write(&root, "data/config.txt", "c");
        write(&root, "for-VODKA/vicki-mod.dll", "v");
        write(&root, "MozaWheelBridge.asi", "a");

        let mut plan = Vec::new();
        add_copy_pattern(
            &root,
            &CopyRule {
                src: "payload/plugins/**".to_owned(),
                dest: "plugins".to_owned(),
                to: None,
            },
            &mut plan,
        )
        .unwrap();
        let rels: Vec<&str> = plan.iter().map(|item| item.rel.as_str()).collect();
        assert_eq!(rels, ["p.asi", "sub/q.ini"]);

        let mut plan = Vec::new();
        add_copy_pattern(
            &root,
            &CopyRule {
                src: "data/**".to_owned(),
                dest: "mods".to_owned(),
                to: Some("Menyoo".to_owned()),
            },
            &mut plan,
        )
        .unwrap();
        assert_eq!(plan[0].rel, "Menyoo/config.txt");

        let mut plan = Vec::new();
        add_copy_pattern(
            &root,
            &CopyRule {
                src: "MozaWheelBridge.asi".to_owned(),
                dest: "mods".to_owned(),
                to: Some("Renamed.asi".to_owned()),
            },
            &mut plan,
        )
        .unwrap();
        assert_eq!(plan[0].rel, "Renamed.asi");
        assert_eq!(plan[0].dest, "mods");

        let missing = add_copy_pattern(
            &root,
            &CopyRule {
                src: "nope.dll".to_owned(),
                dest: "mods".to_owned(),
                to: None,
            },
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(missing.contains("missing from the archive"));

        let mut variants = BTreeMap::new();
        variants.insert(
            "larp".to_owned(),
            VariantRule {
                src: "for-CNF/winmm.dll".to_owned(),
                dest: "loader".to_owned(),
                to: Some("winmm.dll".to_owned()),
            },
        );
        variants.insert(
            "vodka".to_owned(),
            VariantRule {
                src: "for-VODKA/vicki-mod.dll".to_owned(),
                dest: "mods".to_owned(),
                to: None,
            },
        );
        let rule = ModRule {
            kind: "mods".to_owned(),
            variants,
            ..ModRule::default()
        };
        let layout = ModLayout {
            family: "vodka".to_owned(),
            app_dir: PathBuf::from("ports/vodka/app"),
            mods_dir: PathBuf::from("ports/vodka/app/mods"),
            loader_dir: Some(PathBuf::from("ports/vodka/app")),
            vise_dir: PathBuf::from("ports/vodka/app"),
            vise_plugins_dir: PathBuf::from("ports/vodka/app/plugins"),
            vise_scripts_dir: PathBuf::from("ports/vodka/app/scripts"),
        };
        let mut plan = Vec::new();
        build_zip_plan(Some(&rule), "mods", &layout, &root, &mut plan).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].dest, "mods");
        assert_eq!(plan[0].rel, "vicki-mod.dll");

        let error = apply_variant(&rule, "larp", &root, &mut Vec::new(), None).unwrap_err();
        assert!(error.contains("missing from the archive"));
        let error = apply_variant(&rule, "darner", &root, &mut Vec::new(), None).unwrap_err();
        assert!(error.contains("This mod is built for"));
        assert!(error.contains("larp / LarpCity, Vodka"));
        assert!(error.contains("Darner is not one of them"));

        // Kerosene package plan: mods folder plus top-level bin loader files.
        let kerosene = temp_root("kero");
        write(&kerosene, "mods/Kerosene.asi", "a");
        write(&kerosene, "mods/ViceHook.dll", "h");
        write(&kerosene, "bin/xinput1_4.dll", "l");
        write(&kerosene, "bin/ignored/other.txt", "x");
        let layout = ModLayout {
            family: "larp".to_owned(),
            ..layout
        };
        let mut plan = Vec::new();
        build_zip_plan(None, "kerosene", &layout, &kerosene, &mut plan).unwrap();
        let rows: Vec<(&str, &str)> = plan
            .iter()
            .map(|item| (item.dest.as_str(), item.rel.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("mods", "Kerosene.asi"),
                ("mods", "ViceHook.dll"),
                ("loader", "xinput1_4.dll")
            ]
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(kerosene);
    }

    #[test]
    fn bundled_rules_parse_like_the_reference() {
        let rules = load_mod_rules(Some(&repo_assets()));
        assert!(rules.len() > 80);
        let kerosene = rules.get("kerosene").unwrap();
        assert_eq!(kerosene.kind(), "kerosene");
        assert_eq!(kerosene.assets.get("larp").unwrap(), "*-larp.zip");
        assert_eq!(
            kerosene.assets.get("victory").unwrap(),
            "*-victory-darner.zip"
        );
        assert!(family_allowed(kerosene, "larp"));
        assert!(!family_allowed(kerosene, "whiskey"));

        let fruit = rules
            .get("fruitbowl-custom-apps-ifruit-irl-compani")
            .unwrap();
        assert_eq!(fruit.copy.len(), 2);
        assert_eq!(fruit.copy[0].src, "payload/plugins/**");
        assert_eq!(fruit.copy[0].dest, "plugins");
        assert_eq!(fruit.copy[1].dest, "scripts");

        let x3 = rules.get("x3vice").unwrap();
        assert_eq!(x3.copy[1].to.as_deref(), Some("x3viceStuff"));

        let menu = rules.get("vice-menu").unwrap();
        assert!(menu.overwrite);
        assert_eq!(menu.replaces, ["kerosene"]);

        let local = rules.get("local-achievements").unwrap();
        assert_eq!(local.extra_assets.len(), 1);
        assert_eq!(local.extra_assets[0].asset, "local_achievements.pak");
        assert_eq!(local.extra_assets[0].dest, "mods");

        let manual = rules.get("minepunk-vi-gta-vi-minecraft").unwrap();
        assert!(manual.blocked);
        assert!(blocked_reason(manual).contains("Multi-part"));
        let external = rules.get("vexar-discordport-vi").unwrap();
        assert!(external.blocked);
        assert!(blocked_reason(external).contains("separate desktop app"));
        let bare = ModRule {
            kind: "no-release".to_owned(),
            ..ModRule::default()
        };
        assert_eq!(
            blocked_reason(&bare),
            "No GitHub release file to download; see the repository."
        );
        assert_eq!(family_label("larp"), "larp / LarpCity");
        assert_eq!(family_label("victory"), "VIctory");
        assert_eq!(family_label("unknown"), "this port");
    }

    #[test]
    fn release_asset_picking_matches_reference() {
        let release = Release {
            tag: "v1.2".to_owned(),
            assets: vec![
                ReleaseAsset {
                    name: "Kerosene-0.10-larp.zip".to_owned(),
                    url: "u1".to_owned(),
                    size: 10,
                },
                ReleaseAsset {
                    name: "Kerosene-0.10-victory-darner.zip".to_owned(),
                    url: "u2".to_owned(),
                    size: 11,
                },
                ReleaseAsset {
                    name: "helper-mod-big.zip".to_owned(),
                    url: "u3".to_owned(),
                    size: 99,
                },
                ReleaseAsset {
                    name: "other.zip".to_owned(),
                    url: "u4".to_owned(),
                    size: 500,
                },
                ReleaseAsset {
                    name: "readme.txt".to_owned(),
                    url: "u5".to_owned(),
                    size: 1,
                },
            ],
        };
        assert_eq!(
            pick_kerosene_asset(&release, "larp").unwrap(),
            "Kerosene-0.10-larp.zip"
        );
        assert_eq!(
            pick_kerosene_asset(&release, "victory").unwrap(),
            "Kerosene-0.10-victory-darner.zip"
        );
        assert_eq!(
            pick_kerosene_asset(&release, "darner").unwrap(),
            "Kerosene-0.10-victory-darner.zip"
        );
        // No zips: the error lists the release's files.
        let only_docs = Release {
            tag: "v2".to_owned(),
            assets: vec![ReleaseAsset {
                name: "notes.pdf".to_owned(),
                url: "u".to_owned(),
                size: 1,
            }],
        };
        let error = pick_kerosene_asset(&only_docs, "larp").unwrap_err();
        assert!(error.contains("no larp.zip file"));
        assert!(error.contains("notes.pdf"));
        assert!(pick_asset(&only_docs, "*.zip").is_err());

        // Rule asset map: larp uses the larp pattern, victory uses the victory pattern.
        let rule = ModRule {
            assets: BTreeMap::from([
                ("larp".to_owned(), "*-larp.zip".to_owned()),
                ("victory".to_owned(), "*-victory-darner.zip".to_owned()),
            ]),
            ..ModRule::default()
        };
        assert_eq!(
            pick_main_asset(&release, Some(&rule), "larp").unwrap(),
            "Kerosene-0.10-larp.zip"
        );
        assert_eq!(
            pick_main_asset(&release, Some(&rule), "darner").unwrap(),
            "Kerosene-0.10-victory-darner.zip"
        );

        // No rule: prefer a zip whose name mentions mod, then size.
        let fallback = Release {
            tag: "v3".to_owned(),
            assets: vec![
                ReleaseAsset {
                    name: "huge.zip".to_owned(),
                    url: "u1".to_owned(),
                    size: 900,
                },
                ReleaseAsset {
                    name: "Small-Mod.zip".to_owned(),
                    url: "u2".to_owned(),
                    size: 5,
                },
            ],
        };
        assert_eq!(
            pick_main_asset(&fallback, None, "larp").unwrap(),
            "Small-Mod.zip"
        );

        let single = Release {
            tag: "v4".to_owned(),
            assets: vec![ReleaseAsset {
                name: "plugin.asi".to_owned(),
                url: "u".to_owned(),
                size: 4,
            }],
        };
        assert_eq!(
            pick_main_asset(&single, None, "larp").unwrap(),
            "plugin.asi"
        );
        assert_eq!(
            pick_main_asset(&only_docs, None, "larp").unwrap_err(),
            "That release has no zip, dll, asi or luau file to install."
        );

        let variants = ModRule {
            variants: BTreeMap::from([(
                "vodka".to_owned(),
                VariantRule {
                    src: "for-VODKA/vicki-mod.dll".to_owned(),
                    dest: "mods".to_owned(),
                    to: None,
                },
            )]),
            ..ModRule::default()
        };
        assert_eq!(
            pick_main_asset(&release, Some(&variants), "vodka").unwrap(),
            "helper-mod-big.zip"
        );
        assert!(
            pick_main_asset(&release, Some(&variants), "larp")
                .unwrap_err()
                .contains("built for")
        );
    }

    #[test]
    fn layout_matches_reference_branches() {
        let local = temp_root("layout");
        let settings = Settings::empty();
        let make = |port: &str| ModLayout::for_port(&local, &settings, port);

        let cnf = make("cnf");
        // The cnf id branch makes it larp even before any exe is present.
        assert_eq!(cnf.family, "larp");
        assert_eq!(
            cnf.mods_dir,
            local.join("ports").join("cnf").join("app").join("mods")
        );
        assert_eq!(
            cnf.loader_dir.as_deref(),
            Some(local.join("ports/cnf/app").as_path())
        );

        write(&local, "ports/cnf/app/bin/larp.exe", "exe");
        let cnf = make("cnf");
        assert_eq!(cnf.family, "larp");
        assert_eq!(
            cnf.loader_dir.as_deref(),
            Some(local.join("ports/cnf/app/bin").as_path())
        );
        assert_eq!(cnf.mods_dir, local.join("ports/cnf/app/mods"));
        assert_eq!(cnf.vise_dir, local.join("ports/cnf/app/bin"));

        write(&local, "ports/cnf-amd/app/bin/larp.exe", "exe");
        let amd = make("cnf-amd");
        assert_eq!(amd.family, "larp");
        assert_eq!(amd.mods_dir, local.join("ports/cnf-amd/app/mods"));

        write(&local, "ports/larp-dilih/app/bin/larp.exe", "exe");
        write(&local, "ports/larp-dilih/app/bin/vise/vise_core.dll", "v");
        let dilih = make("larp-dilih");
        assert_eq!(dilih.family, "dilih");
        assert_eq!(dilih.vise_dir, local.join("ports/larp-dilih/app/bin/vise"));
        assert_eq!(dilih.vise_plugins_dir, dilih.vise_dir.join("plugins"));

        write(&local, "ports/vodka/app/vodka.exe", "exe");
        let vodka = make("vodka");
        assert_eq!(vodka.family, "vodka");
        assert_eq!(
            vodka.loader_dir.as_deref(),
            Some(local.join("ports/vodka/app").as_path())
        );
        assert_eq!(vodka.mods_dir, local.join("ports/vodka/app/mods"));
        assert_eq!(vodka.vise_dir, local.join("ports/vodka/app"));

        write(&local, "ports/test-shadder/app/engine/game.exe", "exe");
        let shadder = make("test-shadder");
        assert_eq!(shadder.family, "shadder");
        assert_eq!(
            shadder.mods_dir,
            local.join("ports/test-shadder/app/engine/mods")
        );

        write(&local, "ports/fox/game/level.rpf", "x");
        let victory = make("fox");
        // No victory exe or victory-named id yet: unknown fallback keeps app/mods.
        assert_eq!(victory.family, "unknown");
        assert_eq!(victory.mods_dir, local.join("ports/fox/app/mods"));
        write(&local, "ports/fox/runtime/victory-play.exe", "exe");
        let victory = make("fox");
        assert_eq!(victory.family, "victory");
        assert!(
            victory
                .mods_dir
                .ends_with(Path::new("victory").join("mods"))
        );

        let mini = make("minixs");
        assert_eq!(mini.family, "minixs");
        assert!(mini.mods_dir.ends_with(Path::new("larp").join("mods")));
        let pengvin = make("pengvin");
        assert_eq!(pengvin.family, "pengvin");
        assert!(
            pengvin
                .mods_dir
                .ends_with(Path::new("PengVIn").join("mods"))
        );
        assert_eq!(pengvin.dir_for("mods"), Some(pengvin.mods_dir.clone()));
        assert_eq!(pengvin.dir_for("exemods"), Some(pengvin.mods_dir.clone()));
        assert_eq!(pengvin.dir_for("nope"), None);
        let _ = fs::remove_dir_all(local);
    }

    #[test]
    fn custom_install_zip_verify_remove_and_manifest_schema() {
        let local = temp_root("custom");
        let source_dir = temp_root("source");
        let settings = Settings::empty();
        let (progress, _rx) = reporter();

        // A plain single-file custom mod.
        let loose = write(&source_dir, "Loose.asi", "loose");
        let summary = install_custom(
            &local,
            &settings,
            None,
            "cnf",
            &loose,
            "Loose Mod",
            &progress,
        )
        .unwrap();
        assert!(summary.contains("1 file(s) added"));
        assert!(summary.contains("(custom)"));
        let layout = ModLayout::for_port(&local, &settings, "cnf");
        assert_eq!(
            fs::read_to_string(layout.mods_dir.join("Loose.asi")).unwrap(),
            "loose"
        );

        // A zip with junk files and a wrapper folder.
        let zip_path = source_dir.join("MyMod.zip");
        make_zip(
            &zip_path,
            &[
                ("MyMod/mod.dll", "dll"),
                ("MyMod/readme.md", "readme"),
                ("MyMod/data/a.bin", "bin"),
            ],
        );
        let summary = install_custom(
            &local, &settings, None, "cnf", &zip_path, "My Mod", &progress,
        )
        .unwrap();
        assert!(summary.contains("2 file(s) added"), "{summary}");
        assert!(layout.mods_dir.join("mod.dll").is_file());
        assert_eq!(
            fs::read_to_string(layout.mods_dir.join("data/a.bin")).unwrap(),
            "bin"
        );
        assert!(!layout.mods_dir.join("readme.md").exists());

        // PascalCase manifest keys that mods.rs and the C# client read.
        let raw = fs::read_to_string(local.join("mods").join("installed.json")).unwrap();
        assert!(raw.contains("\"ModId\": \"custom-mymod\""), "{raw}");
        assert!(raw.contains("\"PortId\": \"cnf\""));
        assert!(raw.contains("\"Version\": \"custom\""));
        assert!(raw.contains("\"LayoutVersion\": 2"));
        assert!(raw.contains("\"FileMap\""));
        assert!(raw.contains("\"Files\""));

        let snapshot = ModsSnapshot::load(&local, None);
        assert_eq!(snapshot.installed.len(), 2);
        assert_eq!(snapshot.installed_ports, ["cnf"]);
        assert!(snapshot.is_installed("cnf", "custom-loose"));
        assert!(snapshot.is_installed("CNF", "CUSTOM-MYMOD"));
        assert!(
            verify(&local, &settings, "cnf", "custom-mymod")
                .unwrap()
                .contains("ok")
        );
        assert!(verify(&local, &settings, "cnf", "missing").is_err());

        // A second mod cannot overwrite files claimed by the first one.
        let other_zip = source_dir.join("Other.zip");
        make_zip(&other_zip, &[("mod.dll", "steal"), ("extra.dll", "extra")]);
        let summary = install_custom(
            &local, &settings, None, "cnf", &other_zip, "Other", &progress,
        )
        .unwrap();
        assert!(summary.contains("1 file(s) added"), "{summary}");
        assert!(
            summary.contains("1 file(s) belong to another mod"),
            "{summary}"
        );
        assert_eq!(
            fs::read_to_string(layout.mods_dir.join("mod.dll")).unwrap(),
            "dll"
        );
        assert!(layout.mods_dir.join("extra.dll").is_file());

        // Removing the first mod removes only its files and cleans its empty folders.
        let summary = remove(&local, &settings, "cnf", "custom-mymod", &progress).unwrap();
        assert_eq!(summary, "Removed 2 file(s)");
        assert!(!layout.mods_dir.join("mod.dll").exists());
        assert!(!layout.mods_dir.join("data").exists());
        assert!(layout.mods_dir.join("extra.dll").is_file());
        assert!(verify(&local, &settings, "cnf", "custom-mymod").is_err());
        assert!(
            verify(&local, &settings, "cnf", "custom-other")
                .unwrap()
                .contains("ok")
        );

        // Removing an absent mod reports zero.
        assert_eq!(
            remove(&local, &settings, "cnf", "nope", &progress).unwrap(),
            "Removed 0 file(s)"
        );

        // Missing file detection and optional recorded hashes.
        fs::remove_file(layout.mods_dir.join("extra.dll")).unwrap();
        let error = verify(&local, &settings, "cnf", "custom-other").unwrap_err();
        assert!(error.contains("1 file(s) missing"), "{error}");

        let mut entries = read_installed(&local).unwrap();
        let hash = file_sha256(&loose).unwrap();
        entries[0].hashes.insert("mods|loose.asi".to_owned(), hash);
        save_installed(&local, &entries).unwrap();
        assert!(verify(&local, &settings, "cnf", "custom-loose").is_ok());
        fs::write(layout.mods_dir.join("Loose.asi"), "tampered").unwrap();
        let error = verify(&local, &settings, "cnf", "custom-loose").unwrap_err();
        assert!(error.contains("1 file(s) changed"), "{error}");

        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(source_dir);
    }

    #[test]
    fn park_and_unpark_move_and_restore_folders() {
        let local = temp_root("park");
        let settings = Settings::empty();
        write(&local, "ports/cnf/app/bin/larp.exe", "exe");
        write(&local, "ports/cnf/app/mods/mod.asi", "m");
        write(&local, "ports/cnf/app/bin/vise_core.dll", "core");
        write(&local, "ports/cnf/app/bin/plugins/p.asi", "p");
        write(&local, "ports/cnf/app/bin/scripts/s.luau", "s");
        let layout = ModLayout::for_port(&local, &settings, "cnf");
        assert!(layout.has_vise());

        let token = park_mods(&local, &settings, "cnf").unwrap();
        assert!(token.contains(".off"), "{token}");
        assert_eq!(token.lines().count(), 3);
        assert!(!layout.mods_dir.exists());
        assert!(!layout.vise_plugins_dir.exists());
        assert!(!layout.vise_scripts_dir.exists());
        assert!(append_off(&layout.mods_dir).is_dir());

        unpark_mods(&local, &settings, "cnf");
        assert!(layout.mods_dir.join("mod.asi").is_file());
        assert!(layout.vise_plugins_dir.join("p.asi").is_file());
        assert!(layout.vise_scripts_dir.join("s.luau").is_file());
        assert!(!append_off(&layout.mods_dir).exists());
        let state = store::load_state(&local, &settings, "cnf");
        assert!(state.get("modsParked").is_none());

        // A stray .off folder is still restored even without state.
        let _ = fs::rename(&layout.mods_dir, append_off(&layout.mods_dir));
        assert!(!layout.mods_dir.exists());
        unpark_mods(&local, &settings, "cnf");
        assert!(layout.mods_dir.join("mod.asi").is_file());
        let _ = fs::remove_dir_all(local);
    }

    #[test]
    fn install_rejects_unknown_uninstallable_and_blocked_without_network() {
        let local = temp_root("blocked-local");
        let assets_root = temp_root("blocked-assets");
        write(
            &assets_root,
            "Data/mods-fallback.json",
            r#"{"mods":[
                {"id":"blocked-mod","name":"Blocked","repo":"x/blocked","category":"menus"},
                {"id":"tool","name":"Tool","repo":"x/tool","category":"vise"}
            ]}"#,
        );
        write(
            &assets_root,
            "Data/mod-rules.json",
            r#"{"mods":{"blocked-mod":{"kind":"manual","note":"Use the installer."}}}"#,
        );
        let layout = AssetLayout::from_root(&assets_root);
        let settings = Settings::empty();
        let (progress, _rx) = reporter();

        let error = install(
            &local,
            &settings,
            Some(&layout),
            "cnf",
            "blocked-mod",
            &progress,
        )
        .unwrap_err();
        assert_eq!(error, "Use the installer.");
        let error =
            install(&local, &settings, Some(&layout), "cnf", "tool", &progress).unwrap_err();
        assert!(error.contains("not a mod that drops into a port's mods folder"));
        let error =
            install(&local, &settings, Some(&layout), "cnf", "nope", &progress).unwrap_err();
        assert!(error.contains("not in the mod catalogue"));
        let error = install(
            &local,
            &settings,
            Some(&layout),
            "pengvin",
            "blocked-mod",
            &progress,
        )
        .unwrap_err();
        assert_eq!(error, "Use the installer.");

        // Family restriction is checked before any download.
        write(
            &assets_root,
            "Data/mod-rules.json",
            r#"{"mods":{"blocked-mod":{"kind":"mods","asset":"x.zip","families":["vodka"]}}}"#,
        );
        let error = install(
            &local,
            &settings,
            Some(&layout),
            "cnf",
            "blocked-mod",
            &progress,
        )
        .unwrap_err();
        assert!(error.contains("built for Vodka only"));
        assert!(error.contains("larp / LarpCity"));

        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(assets_root);
    }
}
