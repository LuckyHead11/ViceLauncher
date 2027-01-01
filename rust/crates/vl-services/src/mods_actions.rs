//! Mod catalogue refresh, install, remove and verify (ported from C# `Mods.cs`).

use crate::assets::AssetLayout;
use crate::mods::{ModEntry, ModsSnapshot, image_cache_key, small_image_name};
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
use vl_core::count_text;
use vl_core::settings::Settings;

const CATALOGUE_URL: &str = "https://portwatch-vi.xyz/data/mods.json";
/// How long a cached catalogue stays fresh for callers that do not force a refresh.
const CATALOGUE_TTL_SECS: i64 = 3 * 3600;
/// shortcut: refresh caches at most this many missing banners, the rest load lazily; raise if the Mods page feels slow
/// Wide enough for the big picture on top of the Mods page.
const BANNER_WIDTH: u32 = 800;
/// A picture above any of these is not worth what it costs to fetch or to open.
const MAX_BANNER_BYTES: u64 = 20 << 20;
const MAX_BANNER_MEMORY: u64 = 256 << 20;
const MAX_BANNER_SIDE: u32 = 12_000;

pub fn refresh_catalogue(
    local_root: &Path,
    _assets: Option<&AssetLayout>,
    settings: &Settings,
    progress: &Reporter,
    force: bool,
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
        force,
        &|body| parse_catalogue(body.trim_start_matches('\u{feff}')).is_ok(),
    )
    .map_err(|error| format!("the catalogue could not be read: {error}"))?;
    if let Some(error) = &info.stale_error {
        progress.log(format!("kept the previous catalogue ({error})"));
    }
    let clean = text.trim_start_matches('\u{feff}');
    let (_, listed) = parse_catalogue(clean)?;

    let summary = format!("{listed} mods cached");
    progress.progress(Some(100.0), summary.as_str());
    Ok(summary)
}

/// Writes a reduced still copy of a picture. Pictures come as large as 40 MB or as animations, and
/// the Mods page would stall on them. False when it could not be read or written.
fn shrink_banner(from: &Path, to: &Path) -> bool {
    let Ok(bytes) = fs::read(from) else {
        return false;
    };
    // By content, as the names have no ending.
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes));
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_BANNER_MEMORY);
    limits.max_image_width = Some(MAX_BANNER_SIDE);
    limits.max_image_height = Some(MAX_BANNER_SIDE);
    reader.limits(limits);
    let decoded = reader
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.decode().ok());
    let Some(full) = decoded else {
        // An SVG or another small file the page can draw as it is.
        return bytes.len() < 500_000 && crate::store::atomic_write(to, &bytes).is_ok();
    };
    let small = if full.width() > BANNER_WIDTH {
        full.thumbnail(BANNER_WIDTH, BANNER_WIDTH * 2)
    } else {
        full
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let written = if small.color().has_alpha() {
        small.write_to(&mut out, image::ImageFormat::Png)
    } else {
        small
            .into_rgb8()
            .write_to(&mut out, image::ImageFormat::Jpeg)
    };
    written.is_ok() && crate::store::atomic_write(to, out.get_ref()).is_ok()
}

/// Some mods name a video or a huge animation as their picture: those are given up early.
fn fetch_banner(url: &str, path: &Path, settings: &Settings) -> bool {
    let too_big = std::cell::Cell::new(false);
    net::download_to_with_cancel(
        url,
        path,
        Some(settings),
        &mut |done, total| too_big.set(done.max(total.unwrap_or(0)) > MAX_BANNER_BYTES),
        &|| too_big.get(),
    )
    .is_ok()
}

/// Downloads any missing banner images for the installable catalogue, calling `on_ready` after
/// each new image lands so the Mods page can show it without waiting for the whole list.
pub fn cache_missing_banners(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    mut on_ready: impl FnMut(),
) -> Result<usize, String> {
    let snapshot = ModsSnapshot::load(local_root, assets);
    let image_dir = local_root.join("cache").join("mod-images");
    let mut seen = HashSet::new();
    let mut pending: Vec<(String, PathBuf)> = Vec::new();
    for entry in snapshot.mods.iter().filter(|entry| entry.installable) {
        let url = entry.image.trim();
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || !seen.insert(url.to_owned())
        {
            continue;
        }
        if !image_dir.join(small_image_name(url)).is_file() {
            pending.push((url.to_owned(), image_dir.join(image_cache_key(url))));
        }
    }
    if pending.is_empty() {
        return Ok(0);
    }
    // Two at a time leave the connection to the game and to downloads of ports.
    let workers = 2usize.min(pending.len());
    let mut queues: Vec<Vec<(String, PathBuf)>> = (0..workers).map(|_| Vec::new()).collect();
    for (index, item) in pending.into_iter().enumerate() {
        queues[index % workers].push(item);
    }
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let mut downloaded = 0usize;
    std::thread::scope(|scope| {
        for queue in queues {
            let tx = tx.clone();
            let settings = settings.clone();
            scope.spawn(move || {
                for (url, path) in queue {
                    // Older versions kept the pictures as they came.
                    let there = path.is_file() || fetch_banner(&url, &path, &settings);
                    if there {
                        let small = path.with_file_name(small_image_name(&url));
                        let shrunk = shrink_banner(&path, &small);
                        let _ = fs::remove_file(&path);
                        if shrunk {
                            let _ = tx.send(());
                        }
                    }
                }
            });
        }
        drop(tx);
        for () in rx {
            downloaded += 1;
            on_ready();
        }
    });
    Ok(downloaded)
}

/// `engine` is the version of the port a new mod is for: "native", "classic", or empty for both.
pub fn install(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    port_id: &str,
    mod_id: &str,
    engine: &str,
    progress: &Reporter,
) -> Result<String, String> {
    no_mac_mods()?;
    let _guard = manifest_lock();
    must_be_closed(port_id)?;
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
    // It takes native Linux mods only, whatever a mod needs on the other ports.
    let pengvin = layout.family == "pengvin";
    if let Some(rule) = rule
        && !(pengvin && rule.assets.contains_key("pengvin"))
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
    let kind = match rule {
        _ if pengvin => "mods",
        Some(rule) => rule.kind(),
        None => guess_kind(module),
    };
    let requires = rule
        .and_then(|rule| rule.requires.as_deref())
        .filter(|_| !pengvin);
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
        ensure_darner_mods_setting(&layout);
    }

    progress.progress(
        None,
        format!("Finding the latest release of {}…", module.name),
    );
    let mut release = if module.repo_url.is_empty() {
        resolve_release(settings, &module.repo)?
    } else {
        resolve_other_release(settings, module)?
    };
    // Some projects give each kind of port a release of its own, and only one of them is the latest.
    if module.repo_url.is_empty()
        && let Some(pattern) = rule.and_then(|rule| family_asset(rule, &layout.family))
        && pick_asset(&release, pattern).is_err()
        && let Ok(other) = newest_release_with(settings, &module.repo, pattern)
    {
        release = other;
    }
    let temp = TempDir::new("vice-mod")?;
    let asset_name = if pengvin {
        pick_pengvin_asset(&release, rule).ok_or_else(|| {
            format!(
                "{} has no version for PengVIn, which only loads native Linux mods. Windows .dll and .asi mods do not work in it.",
                module.name
            )
        })?
    } else if kind == "kerosene" {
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
    if is_mod_archive(&asset.name) {
        progress.progress(None, format!("Extracting {}…", asset.name));
        let mut root = extract_root(&file, temp.path())?;
        if pengvin {
            // Each of its mods keeps a folder of its own.
            root = pengvin_root(&temp.path().join("x"));
        } else if rule.is_none_or(|rule| rule.copy.is_empty() && rule.variants.is_empty())
            && matches!(kind, "auto" | "mods" | "vise")
        {
            root = payload_root(&root);
        }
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
    use_newest_vice_hook(&mut plan, settings, &layout, &temp, progress)?;
    // Ports only load .dll files themselves: an .asi in the mods folder is ViceHook's to load.
    if !pengvin
        && !layout.has_vice_hook()
        && plan
            .iter()
            .any(|item| item.dest == "mods" && item.rel.to_lowercase().ends_with(".asi"))
        && !plan
            .iter()
            .any(|item| is_vice_hook(&normalize_rel(&item.rel)))
    {
        progress.progress(None, "Installing ViceHook…");
        ensure_vice_hook(settings, &layout, progress)?;
        notes.push("ViceHook installed on this port".to_owned());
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
    let mut own_config: Vec<String> = Vec::new();
    let mut kept_out_by: Vec<String> = Vec::new();
    let before = previous_index.map(|index| keys_of(&installed[index]));
    let mut added = NewFiles::default();
    let planned = plan.len();
    for (index, item) in plan.iter().enumerate() {
        if index == 0 || index % 8 == 0 || index == planned - 1 {
            progress.progress(
                Some((index + 1) as f64 * 100.0 / planned as f64),
                format!("Copying files: {} of {planned}", index + 1),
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
            // The user's own settings: kept, and still part of this mod.
            if !claimed.contains_key(&key) {
                own_config.push(rel.clone());
            }
            skipped.push(rel);
            continue;
        }
        if let Some(owner) = claimed.get(&key)
            && !rule.is_some_and(|rule| rule.overwrite)
        {
            if !is_shared_loader(&target) && !kept_out_by.contains(owner) {
                kept_out_by.push(owner.clone());
            }
            skipped.push(format!("{rel} (owned by {owner})"));
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        // The player's settings from the version before, in the port or set aside.
        let had = (crate::mod_info::is_settings_file(&rel)
            && before.as_ref().is_some_and(|keys| keys.contains(&key)))
        .then(|| {
            let aside = off_dir(local_root, port_id, &module.id)
                .join(&item.dest)
                .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            fs::read_to_string(&target)
                .or_else(|_| fs::read_to_string(aside))
                .ok()
        })
        .flatten();
        added.note(&target, &dir);
        fs::copy(&item.source, &target).map_err(|error| {
            format!("{} -> {}: {error}", item.source.display(), target.display())
        })?;
        if let Some(had) = had
            && let Ok(new) = fs::read_to_string(&target)
        {
            store::atomic_write(&target, crate::mod_info::keep_values(&had, &new).as_bytes())
                .map_err(|error| error.to_string())?;
        }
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
    let mut new_keys: HashSet<String> = copied
        .iter()
        .map(|entry| path_key(&entry.dest, &entry.rel))
        .collect();
    for rel in own_config {
        new_keys.insert(path_key("vise", &rel));
        map.entry("vise".to_owned()).or_default().push(rel);
    }
    let mut removed_indices = replaced_indices.clone();
    if let Some(index) = previous_index {
        removed_indices.insert(index);
    }
    if !removed_indices.is_empty() {
        progress.progress(None, "Removing old files…");
        for index in &removed_indices {
            let old = &installed[*index];
            if off_dir(local_root, port_id, &old.mod_id).is_dir() {
                forget_off(local_root, port_id, &old.mod_id);
            } else {
                delete_files(&layout, old, &new_keys);
            }
        }
    }
    let engine = previous_index.map_or_else(
        || engine.to_owned(),
        |index| installed[index].engine.clone(),
    );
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
        kept_out_by,
        engine,
        waiting: false,
    });
    save_installed(local_root, &kept)?;
    added.keep();
    forget_off(local_root, port_id, &module.id);
    if let Some(rule) = rule
        && !rule.note.trim().is_empty()
    {
        notes.insert(0, rule.note.trim().to_owned());
    }
    progress.progress(Some(100.0), "Done");
    let mut summary = format!(
        "{} added to {} ({})",
        count_text(copied.len(), "file"),
        layout.mods_dir.display(),
        release.tag
    );
    if !skipped.is_empty() {
        let _ = write!(
            summary,
            " · {} kept or owned by another mod",
            count_text(skipped.len(), "file")
        );
    }
    if !notes.is_empty() {
        let _ = write!(summary, " · {}", notes.join(" · "));
    }
    Ok(summary)
}

/// Mods are Windows and Linux libraries, which no Mac port loads.
fn no_mac_mods() -> Result<(), String> {
    if crate::mac::ON_MAC && !cfg!(test) {
        return Err("No Mac port takes mods yet.".to_owned());
    }
    Ok(())
}

pub fn install_custom(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    source: &Path,
    name: &str,
    engine: &str,
    progress: &Reporter,
) -> Result<String, String> {
    no_mac_mods()?;
    let _guard = manifest_lock();
    must_be_closed(port_id)?;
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
    let custom_id = id.clone();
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
    if is_mod_archive(&source_name) {
        progress.progress(None, format!("Extracting {source_name}…"));
        let temp = TempDir::new("vice-mod-c")?;
        let root = payload_root(&extract_root(source, temp.path())?);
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
    let mut added = NewFiles::default();
    let total = plan.len();
    for (index, item) in plan.iter().enumerate() {
        if index == 0 || index % 8 == 0 || index == total - 1 {
            progress.progress(
                Some((index + 1) as f64 * 100.0 / total as f64),
                format!("Copying files: {} of {total}", index + 1),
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
            added.note(&target, &folder);
            fs::copy(&item.source, &target).map_err(|error| {
                format!("{} -> {}: {error}", item.source.display(), target.display())
            })?;
        }
        files.push(rel);
    }
    if files.is_empty() {
        return Err(if skipped.is_empty() {
            "No files found to add."
        } else {
            "Another mod on this port already has these files. Remove it first."
        }
        .to_owned());
    }
    if let Some(index) = previous_index {
        progress.progress(None, "Removing old files…");
        let keep: HashSet<String> = files.iter().map(|file| path_key("mods", file)).collect();
        if !off_dir(local_root, port_id, &custom_id).is_dir() {
            delete_files(&layout, &installed[index], &keep);
        }
    }
    let engine = previous_index.map_or_else(
        || engine.to_owned(),
        |index| installed[index].engine.clone(),
    );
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
        kept_out_by: Vec::new(),
        engine,
        waiting: false,
    });
    save_installed(local_root, &kept)?;
    added.keep();
    forget_off(local_root, port_id, &custom_id);
    progress.progress(Some(100.0), "Done");
    let mut summary = format!(
        "{} added to {} (custom)",
        count_text(files.len(), "file"),
        folder.display()
    );
    if !skipped.is_empty() {
        let _ = write!(
            summary,
            " · {} owned by another mod",
            count_text(skipped.len(), "file")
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
    let _guard = manifest_lock();
    must_be_closed(port_id)?;
    progress.progress(None, "Finding the mod's files…");
    let mut installed = read_installed(local_root)?;
    let Some(index) = installed.iter().position(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(mod_id)
    }) else {
        return Ok("Removed 0 files".to_owned());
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
    let mut locked = 0usize;
    progress.progress(
        (total > 0).then_some(0.0),
        format!("Removing files: 0 of {total}"),
    );
    // A switched-off mod has no files in the port; anything at those paths now is someone else's.
    let off = off_dir(local_root, port_id, mod_id).is_dir();
    for (index, (full, stop_at)) in targets.iter().enumerate() {
        if !off && full.is_file() {
            if try_delete_file(full, stop_at) {
                removed += 1;
            } else {
                locked += 1;
            }
        }
        if index == 0 || (index + 1) % 32 == 0 || index + 1 == total {
            progress.progress(
                Some((index + 1) as f64 * 100.0 / total as f64),
                format!("Removing files: {} of {total}", index + 1),
            );
        }
    }
    if locked > 0 {
        // Keep the mod listed: its files are still there and it can be removed again.
        return Err(format!(
            "Could not remove {}: still in use. Close the game and try again.",
            count_text(locked, "file")
        ));
    }
    installed.remove(index);
    save_installed(local_root, &installed)?;
    forget_off(local_root, port_id, mod_id);
    progress.progress(
        Some(100.0),
        format!("Removed {}", count_text(removed, "file")),
    );
    Ok(format!("Removed {}", count_text(removed, "file")))
}

/// A running game holds some of its mod files open, and a session without mods has them set aside.
fn must_be_closed(port_id: &str) -> Result<(), String> {
    if crate::install::is_running(port_id) {
        return Err("Close the port before changing its mods.".to_owned());
    }
    Ok(())
}

/// Where a switched-off mod keeps its files. The folder being there is what "off" means.
pub fn off_dir(local_root: &Path, port_id: &str, mod_id: &str) -> PathBuf {
    let safe = |text: &str| -> String {
        text.trim()
            .to_lowercase()
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect()
    };
    local_root
        .join("mods")
        .join("off")
        .join(safe(port_id))
        .join(safe(mod_id))
}

/// Switches one mod on or off by moving its files in or out of the port. Files are copied first
/// and only then removed, so a failure part way leaves the mod as it was.
pub fn set_enabled(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    mod_id: &str,
    on: bool,
) -> Result<String, String> {
    let _guard = manifest_lock();
    must_be_closed(port_id)?;
    let done = switch(local_root, settings, port_id, mod_id, on)?;
    // Now it is off or on because the player said so.
    change_entry(local_root, port_id, mod_id, |entry| entry.waiting = false)?;
    Ok(done)
}

/// Changes one mod's entry; the caller holds the lock.
fn change_entry(
    local_root: &Path,
    port_id: &str,
    mod_id: &str,
    change: impl Fn(&mut InstalledEntry),
) -> Result<(), String> {
    let mut installed = read_installed(local_root)?;
    let before = installed.clone();
    for entry in &mut installed {
        if entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(mod_id)
        {
            change(entry);
        }
    }
    if installed == before {
        return Ok(());
    }
    save_installed(local_root, &installed)
}

/// Says which version of the port a mod is for. The files move at the next start.
pub fn set_engine(
    local_root: &Path,
    port_id: &str,
    mod_id: &str,
    engine: &str,
) -> Result<(), String> {
    let _guard = manifest_lock();
    must_be_closed(port_id)?;
    change_entry(local_root, port_id, mod_id, |entry| {
        entry.engine = engine.to_owned();
    })
}

/// Sets aside the mods that are for the port's other version and brings back those for this one.
/// Gives back a line for each mod that moved, or could not.
pub(crate) fn sort_for_engine(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    native: bool,
) -> Result<Vec<String>, String> {
    let _guard = manifest_lock();
    let mut lines = Vec::new();
    for entry in read_installed(local_root)? {
        if !entry.port_id.eq_ignore_ascii_case(port_id) {
            continue;
        }
        let fits = entry.engine.is_empty() || (entry.engine == "native") == native;
        let aside = off_dir(local_root, port_id, &entry.mod_id).is_dir();
        // One the player switched off stays off.
        if fits != aside || (aside && !entry.waiting) {
            continue;
        }
        match switch(local_root, settings, port_id, &entry.mod_id, fits) {
            Ok(_) => {
                change_entry(local_root, port_id, &entry.mod_id, |entry| {
                    entry.waiting = !fits;
                })?;
                lines.push(if fits {
                    format!("{} is back; it is for this version.", entry.name)
                } else {
                    format!("{} is left out; it is for the other version.", entry.name)
                });
            }
            Err(error) => lines.push(format!("{}: {error}", entry.name)),
        }
    }
    Ok(lines)
}

/// The port's mods as (id, is it on). One that waits for the port's other version counts as on.
pub(crate) fn switched_on(local_root: &Path, port_id: &str) -> Result<Vec<(String, bool)>, String> {
    Ok(read_installed(local_root)?
        .into_iter()
        .filter(|entry| entry.port_id.eq_ignore_ascii_case(port_id))
        .map(|entry| {
            let on = entry.waiting || !off_dir(local_root, port_id, &entry.mod_id).is_dir();
            (entry.mod_id, on)
        })
        .collect())
}

fn switch(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    mod_id: &str,
    on: bool,
) -> Result<String, String> {
    let installed = read_installed(local_root)?;
    let Some(entry) = installed.iter().find(|entry| {
        entry.port_id.eq_ignore_ascii_case(port_id) && entry.mod_id.eq_ignore_ascii_case(mod_id)
    }) else {
        return Err(format!("{mod_id} is not installed on {port_id}."));
    };
    if entry.layout_version < 2 {
        return Err(
            "An older version added this mod. Remove it and add it again first.".to_owned(),
        );
    }
    let off = off_dir(local_root, port_id, mod_id);
    if off.is_dir() != on {
        return Ok(format!(
            "{} is already {}",
            entry.name,
            if on { "on" } else { "off" }
        ));
    }
    let layout = ModLayout::for_port(local_root, settings, port_id);
    // (in the port, set aside, folder the port copy belongs to)
    let mut files: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
    for (dest, rels) in &entry.file_map {
        let Some(dir) = layout.dir_for(dest) else {
            continue;
        };
        for rel in rels {
            let rel = normalize_rel(rel);
            if rel.split('/').any(|part| part == "..") {
                return Err(format!("{rel} is not a safe file path."));
            }
            let rel = rel.replace('/', std::path::MAIN_SEPARATOR_STR);
            files.push((dir.join(&rel), off.join(dest).join(&rel), dir.clone()));
        }
    }
    let copy = |from: &Path, to: &Path| -> Result<(), String> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::copy(from, to)
            .map(|_| ())
            .map_err(|error| format!("{}: {error}", to.display()))
    };

    if on {
        let waiting: Vec<_> = files
            .iter()
            .filter(|(_, aside, _)| aside.is_file())
            .collect();
        if let Some((live, _, _)) = waiting.iter().find(|(live, _, _)| live.exists()) {
            return Err(format!(
                "{} is in the port already, from another mod or an update. Remove this mod and add it again.",
                live.display()
            ));
        }
        for (index, (live, aside, _)) in waiting.iter().enumerate() {
            if let Err(error) = copy(aside, live) {
                for (live, _, dir) in &waiting[..=index] {
                    try_delete_file(live, dir);
                }
                return Err(format!("Could not switch the mod on. {error}"));
            }
        }
        fs::remove_dir_all(&off).map_err(|error| format!("{}: {error}", off.display()))?;
        return Ok(format!("{} is on", entry.name));
    }

    let live: Vec<_> = files.iter().filter(|(live, _, _)| live.is_file()).collect();
    if live.is_empty() {
        return Err("None of this mod's files are in the port. Add it again.".to_owned());
    }
    for (from, to, _) in &live {
        if let Err(error) = copy(from, to) {
            let _ = fs::remove_dir_all(&off);
            return Err(format!("Could not switch the mod off. {error}"));
        }
    }
    for (index, (from, _, dir)) in live.iter().enumerate() {
        if !try_delete_file(from, dir) {
            // In use: put back what already left.
            let mut whole = true;
            for (from, aside, _) in &live[..index] {
                whole &= copy(aside, from).is_ok();
            }
            if whole {
                let _ = fs::remove_dir_all(&off);
            }
            return Err("A file of this mod is in use. Close the game and try again.".to_owned());
        }
    }
    Ok(format!("{} is off", entry.name))
}

/// A mod that was removed or added afresh has nothing left to switch back on.
fn forget_off(local_root: &Path, port_id: &str, mod_id: &str) {
    let _ = fs::remove_dir_all(off_dir(local_root, port_id, mod_id));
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
                "installed by an older version into the wrong folder, reinstall it".to_owned(),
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
            Ok(format!(
                "ok, {} present",
                count_text(entry.files.len(), "file")
            ))
        } else {
            Err(format!("{} missing", count_text(missing, "file")))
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
            if !crate::mod_info::is_settings_file(rel)
                && let Some(expected) = entry.hashes.get(&path_key(dest, rel))
                && !file_sha256(&full)
                    .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected.trim()))
            {
                changed.push(format!("{dest}:{rel}"));
            }
        }
    }
    if gone.is_empty() && changed.is_empty() {
        let count: usize = entry.file_map.values().map(Vec::len).sum();
        Ok(format!("ok, {} present", count_text(count, "file")))
    } else {
        let mut parts: Vec<String> = Vec::new();
        if !gone.is_empty() {
            parts.push(format!(
                "{} missing ({})",
                count_text(gone.len(), "file"),
                gone.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        if !changed.is_empty() {
            parts.push(format!(
                "{} changed ({})",
                count_text(changed.len(), "file"),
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
    // An earlier session may have left mods parked. They go back first, so the folder about to be
    // renamed holds everything and nothing parked is ever overwritten.
    unpark_mods(local_root, settings, port_id)?;
    let layout = ModLayout::for_port(local_root, settings, port_id);
    let mut dirs = vec![layout.mods_dir.clone()];
    if layout.has_vise() {
        dirs.push(layout.vise_plugins_dir.clone());
        dirs.push(layout.vise_scripts_dir.clone());
    }
    let mut parked: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut failed = None;
    for dir in dirs {
        if !seen.insert(dir.to_string_lossy().to_lowercase()) || !dir.is_dir() {
            continue;
        }
        let off = append_off(&dir);
        match fs::rename(&dir, &off) {
            Ok(()) => parked.push(off.display().to_string()),
            Err(error) => failed = Some(format!("{}: {error}", dir.display())),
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
    if let Some(error) = failed {
        let _ = unpark_mods(local_root, settings, port_id);
        return Err(format!("Could not set the mods aside. {error}"));
    }
    Ok(parked.join("\n"))
}

/// Puts parked mods back. Safe to call at any time while the port is not running.
pub fn unpark_mods(local_root: &Path, settings: &Settings, port_id: &str) -> Result<(), String> {
    let layout = ModLayout::for_port(local_root, settings, port_id);
    crate::best_settings::clear(&layout.mods_dir)?;
    let state = store::load_state(local_root, settings, port_id);
    let recorded = state.get("modsParked").and_then(Value::as_array);
    let mut candidates: Vec<PathBuf> = recorded
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .collect();
    for dir in [
        layout.mods_dir,
        layout.vise_plugins_dir,
        layout.vise_scripts_dir,
    ] {
        candidates.push(append_off(&dir));
    }
    let mut seen = HashSet::new();
    for off in candidates {
        if !seen.insert(off.to_string_lossy().to_lowercase()) || !off.is_dir() {
            continue;
        }
        let Some(dir) = strip_off(&off) else {
            continue;
        };
        merge_back(&off, &dir).map_err(|error| {
            format!(
                "Could not put the mods back from {}: {error}",
                off.display()
            )
        })?;
    }
    if recorded.is_some() {
        store::update_state(
            local_root,
            settings,
            port_id,
            &[("modsParked", Value::Null)],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The folder a port loads the graphics test from, for the ports that load programs from there.
pub(crate) fn test_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
) -> Option<PathBuf> {
    let layout = ModLayout::for_port(local_root, settings, port_id);
    // Darner needs its mods switched on in a file of its own first.
    (!matches!(layout.family.as_str(), "pengvin" | "darner" | "unknown")).then_some(layout.mods_dir)
}

/// Puts mods back for every port whose last "launch without mods" was cut short.
pub fn unpark_stranded(local_root: &Path, settings: &Settings) {
    for dir in dir_entries(&crate::ports::workspace_path(local_root, settings)) {
        let Some(id) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let parked = dir.is_dir()
            && store::load_state(local_root, settings, id)
                .get("modsParked")
                .is_some_and(Value::is_array);
        if parked && !crate::install::is_running(id) {
            let _ = unpark_mods(local_root, settings, id);
        }
    }
}

/// Moves a parked folder back. When the port or the user made a new folder meanwhile, both sets are
/// kept: files only the parked set has move in, and an older copy of a file that is in both goes to
/// `<folder>.replaced` instead of being deleted.
fn merge_back(off: &Path, dir: &Path) -> io::Result<()> {
    if !dir.exists() {
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        return fs::rename(off, dir);
    }
    let mut replaced = dir.file_name().unwrap_or_default().to_os_string();
    replaced.push(".replaced");
    let replaced = dir.with_file_name(replaced);
    for file in files_under(off) {
        let Ok(rel) = file.strip_prefix(off) else {
            continue;
        };
        let mut target = dir.join(rel);
        if target.exists() {
            if fs::read(&target).ok() == fs::read(&file).ok() {
                fs::remove_file(&file)?;
                continue;
            }
            target = replaced.join(rel);
            let _ = fs::remove_file(&target);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&file, &target)?;
    }
    fs::remove_dir_all(off)
}

/// Mod installs and removals each rewrite `installed.json`; one at a time, or entries get lost.
fn manifest_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

/// Copies files recorded in installed.json for this port under its folder into a temp stash
/// before an update re-extracts the folders, so installed mods and loaders survive.
pub fn stash_port_files(local_root: &Path, settings: &Settings, port_id: &str) -> Option<PathBuf> {
    let installed = read_installed(local_root).ok()?;
    let layout = ModLayout::for_port(local_root, settings, port_id);
    let port_root = store::port_dir(local_root, settings, port_id);
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_nanos())
        .unwrap_or(0);
    let safe_id: String = port_id
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .collect();
    let stash = std::env::temp_dir().join(format!(
        "vl-mod-stash-{}-{safe_id}-{unique}",
        std::process::id()
    ));
    let mut copied = 0usize;
    for full in recorded_port_files(&installed, &layout, port_id) {
        let Ok(rel) = full.strip_prefix(&port_root) else {
            continue;
        };
        if !full.is_file() {
            continue;
        }
        let dest = stash.join(rel);
        if let Some(parent) = dest.parent()
            && fs::create_dir_all(parent).is_err()
        {
            continue;
        }
        if fs::copy(&full, &dest).is_ok() {
            copied += 1;
        }
    }
    if copied == 0 {
        let _ = fs::remove_dir_all(&stash);
        return None;
    }
    Some(stash)
}

/// Restores stashed mod files that an update extraction removed, then deletes the stash.
pub fn restore_port_files(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    stash: Option<&Path>,
) {
    let Some(stash) = stash else {
        return;
    };
    if let Ok(installed) = read_installed(local_root) {
        let layout = ModLayout::for_port(local_root, settings, port_id);
        let port_root = store::port_dir(local_root, settings, port_id);
        for full in recorded_port_files(&installed, &layout, port_id) {
            if full.exists() {
                continue;
            }
            let Ok(rel) = full.strip_prefix(&port_root) else {
                continue;
            };
            let saved = stash.join(rel);
            if !saved.is_file() {
                continue;
            }
            if let Some(parent) = full.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(&saved, &full);
        }
    }
    let _ = fs::remove_dir_all(stash);
}

fn recorded_port_files(
    installed: &[InstalledEntry],
    layout: &ModLayout,
    port_id: &str,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in installed {
        if !entry.port_id.eq_ignore_ascii_case(port_id.trim()) {
            continue;
        }
        if entry.layout_version >= 2 {
            for (dest, rels) in &entry.file_map {
                let Some(dir) = layout.dir_for(dest) else {
                    continue;
                };
                for rel in rels {
                    files.push(
                        dir.join(normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR)),
                    );
                }
            }
        } else {
            for dir in layout.legacy_mods_dirs() {
                for rel in &entry.files {
                    files.push(
                        dir.join(normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR)),
                    );
                }
            }
        }
    }
    files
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
        "vodka" => "Vodka, Tequila and Suspect",
        "whiskey" => "Whiskey",
        "minixs" => "MiniXS",
        "shadder" => "SHADDER",
        "victory" => "VIctory",
        "darner" => "Darner",
        "coroq" => "Coroq",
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
    /// Mods whose files were there first, so this one could not bring its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    kept_out_by: Vec<String>,
    /// The version of the port it is for: "native", "classic", or empty for both.
    #[serde(skip_serializing_if = "String::is_empty")]
    engine: String,
    /// Set aside only because the port plays its other version.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    waiting: bool,
}

/// A mod that is switched on, with the full paths of its files.
#[derive(Debug, Clone, Default)]
pub(crate) struct LiveMod {
    pub mod_id: String,
    pub name: String,
    pub files: Vec<PathBuf>,
    pub kept_out_by: Vec<String>,
    pub mods_dir: PathBuf,
    /// Where the port's programs are; some mods write their settings there.
    pub program_dirs: Vec<PathBuf>,
    pub local_appdata: PathBuf,
}

/// The mods that are switched on, by port id.
pub(crate) fn live_mods(local_root: &Path, settings: &Settings) -> BTreeMap<String, Vec<LiveMod>> {
    let mut layouts: HashMap<String, ModLayout> = HashMap::new();
    let mut out: BTreeMap<String, Vec<LiveMod>> = BTreeMap::new();
    for entry in read_installed(local_root).unwrap_or_default() {
        let port = entry.port_id.trim().to_lowercase();
        if entry.layout_version < 2 || off_dir(local_root, &port, &entry.mod_id).is_dir() {
            continue;
        }
        let layout = layouts
            .entry(port.clone())
            .or_insert_with(|| ModLayout::for_port(local_root, settings, &port));
        let mut files = Vec::new();
        for (dest, rels) in &entry.file_map {
            if let Some(dir) = layout.dir_for(dest) {
                files.extend(rels.iter().map(|rel| {
                    dir.join(normalize_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR))
                }));
            }
        }
        let mut program_dirs = vec![layout.app_dir.clone()];
        for dir in layout.loader_dir.iter().chain([&layout.vise_dir]) {
            if !program_dirs.contains(dir) {
                program_dirs.push(dir.clone());
            }
        }
        out.entry(port).or_default().push(LiveMod {
            mod_id: entry.mod_id,
            name: entry.name,
            files,
            kept_out_by: entry.kept_out_by,
            mods_dir: layout.mods_dir.clone(),
            program_dirs,
            local_appdata: layout.local_appdata.clone(),
        });
    }
    out
}

/// Loaders that many mods bring along; one copy serves them all.
pub(crate) fn is_shared_loader(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        ["ViceHook.dll", "xinput1_4.dll", "vise_core.dll"]
            .iter()
            .any(|loader| name.eq_ignore_ascii_case(loader))
    })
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

/// Id, name and files of every mod on a port.
pub(crate) fn installed_files(
    local_root: &Path,
    port_id: &str,
) -> Result<Vec<(String, String, Vec<String>)>, String> {
    Ok(read_installed(local_root)?
        .into_iter()
        .filter(|entry| entry.port_id.eq_ignore_ascii_case(port_id))
        .map(|entry| {
            let files = if entry.file_map.is_empty() {
                entry.files
            } else {
                entry.file_map.into_values().flatten().collect()
            };
            (entry.mod_id, entry.name, files)
        })
        .collect())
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

/// Files an install added. Dropping this takes them away again, unless the install was recorded.
#[derive(Default)]
struct NewFiles(Vec<(PathBuf, PathBuf)>);

impl NewFiles {
    /// Call before writing `target`. A file that is already there is not ours to remove.
    fn note(&mut self, target: &Path, dir: &Path) {
        if !target.exists() {
            self.0.push((target.to_path_buf(), dir.to_path_buf()));
        }
    }

    fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for NewFiles {
    fn drop(&mut self) {
        for (file, dir) in &self.0 {
            try_delete_file(file, dir);
        }
    }
}

/// Deletes a file and the folders it leaves empty. False when the file is still there.
fn try_delete_file(full: &Path, stop_at: &Path) -> bool {
    if full.is_file() && fs::remove_file(full).is_err() {
        return false;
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
    true
}

// ---------------------------------------------------------------- port layout

/// The program that runs the port's game. A port's settings window often sits beside it, which a
/// multiplayer mod would otherwise pick.
pub(crate) fn online_program(app: &Path) -> Option<PathBuf> {
    ["bin/larp.exe"]
        .iter()
        .chain(&VODKA_PROGRAMS)
        .chain(&["larp.exe"])
        .map(|name| app.join(name))
        .find(|path| path.is_file())
}

const VODKA_PROGRAMS: [&str; 5] = [
    "vodka.exe",
    "vodka-continued.exe",
    "tequila.exe",
    "victory-suspect.exe",
    "suspect-classic.exe",
];

/// The port's family, its own folder and the folder its loader reads native mods from.
pub(crate) fn online_target(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
) -> (String, PathBuf, PathBuf) {
    let layout = ModLayout::for_port(local_root, settings, port_id);
    let app = store::app_dir(local_root, settings, port_id);
    let plugins = match &layout.loader_dir {
        Some(loader) => loader.join("mods"),
        None => layout.mods_dir.clone(),
    };
    (layout.family, app, plugins)
}

#[derive(Debug, Clone)]
struct ModLayout {
    family: String,
    app_dir: PathBuf,
    local_appdata: PathBuf,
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
        // On Linux the Windows ports see %LOCALAPPDATA% inside their Proton prefix.
        let local = if cfg!(target_os = "linux") {
            port_dir
                .join("compatdata")
                .join("pfx")
                .join("drive_c")
                .join("users")
                .join("steamuser")
                .join("AppData")
                .join("Local")
        } else {
            vl_platform::data_home()
        };
        let pengvin_data = std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(PathBuf::from)
                    .unwrap_or_else(vl_platform::data_home)
                    .join(".local")
                    .join("share")
            });
        let id = port_id.to_lowercase();
        let game_dir = store::game_dir(local_root, settings, port_id);
        let bin_dir = app.join("bin");
        let mut exe_dir = app.clone();
        let mods_dir: PathBuf;
        let mut loader_dir: Option<PathBuf> = None;
        let mut family = "unknown".to_owned();

        if id == "pengvin" {
            // PengVIn has its own native .so mod loader and builds its mods from source.
            family = "pengvin".to_owned();
            mods_dir = pengvin_data.join("PengVIn").join("mods");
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
        } else if VODKA_PROGRAMS.iter().any(|exe| app.join(exe).is_file()) {
            exe_dir = app.clone();
            family = "vodka".to_owned();
            mods_dir = app.join("mods");
            loader_dir = Some(app.clone());
        } else if app.join("whiskey.exe").is_file() {
            exe_dir = app.clone();
            family = "whiskey".to_owned();
            mods_dir = app.join("mods");
            loader_dir = Some(app.clone());
        } else if id == "coroq" {
            // The engine only looks here, and COROQ_MODS tells it to load what it finds.
            exe_dir = app.join("native");
            family = "coroq".to_owned();
            mods_dir = local.join("Coroq").join("mods");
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
        } else if app.join("victory-amd.exe").is_file() {
            // victory-bogdy reads the folder beside its program, not the one the others share.
            family = "victory".to_owned();
            mods_dir = app.join("mods");
        } else if let Some(victory_exe) = find_victory_exe(&port_dir, &game_dir, &app) {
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
            local_appdata: local,
            mods_dir,
            loader_dir,
            vise_dir,
            vise_plugins_dir,
            vise_scripts_dir,
        }
    }
}

/// Whether JF PC Native Controls is switched on in a port, no matter who put it there.
pub(crate) fn native_controls_on(local_root: &Path, settings: &Settings, port_id: &str) -> bool {
    ModLayout::for_port(local_root, settings, port_id)
        .mods_dir
        .join("native_input.dll")
        .is_file()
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

fn find_victory_exe(port_dir: &Path, game_dir: &Path, app: &Path) -> Option<PathBuf> {
    [
        app.join("target")
            .join("foxhound-windows-x64")
            .join("Foxhound.exe"),
        app.join("target")
            .join("foxhound-windows-x64")
            .join("foxhound.exe"),
        port_dir.join("runtime").join("victory-play.exe"),
        port_dir.join("runtime").join("victory.exe"),
        game_dir.join("victory.exe"),
        game_dir.join("Foxhound.exe"),
        game_dir.join("foxhound.exe"),
        game_dir.join("OceanDrive.exe"),
        game_dir.join("revictory.exe"),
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
    // A pattern may hold several alternatives separated by '|' (e.g. a renamed release asset).
    pattern
        .split('|')
        .filter(|alternative| !alternative.is_empty())
        .any(|alternative| glob_match_one(alternative, text))
}

fn glob_match_one(pattern: &str, text: &str) -> bool {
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

/// Parts of VISE and ViceHook that some mods bring along.
const LOADER_FILES: [&str; 5] = [
    "xinput1_4.dll",
    "vise_core.dll",
    "vise.ini",
    "vicehook.dll",
    "vicehook.ini",
];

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

fn has_ext(path: &Path, wanted: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| wanted.iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

/// Many archives wrap the mod in folders of their own, beside an installer, its source or its
/// tests. This is the folder a player would copy from; `root` itself when nothing looks like one.
fn payload_root(root: &Path) -> PathBuf {
    let mut level = vec![root.to_path_buf()];
    for _ in 0..4 {
        let mut next = Vec::new();
        for dir in level {
            let mut folders = Vec::new();
            for path in dir_entries(&dir) {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if path.is_file() {
                    if has_ext(&path, &["asi", "dll", "luau"])
                        && !LOADER_FILES.contains(&name.as_str())
                    {
                        return dir;
                    }
                } else if matches!(name.as_str(), "mods" | "plugins" | "scripts" | "packages") {
                    let files = files_under(&path);
                    if (name == "mods" && !files.is_empty())
                        || files
                            .iter()
                            .any(|file| has_ext(file, &["asi", "dll", "luau"]))
                    {
                        return dir;
                    }
                } else if !JUNK_DIRS.contains(&name.as_str())
                    && !matches!(name.as_str(), "optional" | "installer" | "extras")
                {
                    folders.push(path);
                }
            }
            next.extend(folders);
        }
        level = next;
    }
    root.to_path_buf()
}

/// The folder that holds a PengVIn mod's own folder, the one with `mod.toml` in it.
fn pengvin_root(root: &Path) -> PathBuf {
    files_under(root)
        .into_iter()
        .filter(|file| {
            file.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("mod.toml"))
                && file
                    .parent()
                    .is_some_and(|dir| dir_entries(dir).iter().any(|path| has_ext(path, &["so"])))
        })
        .filter_map(|file| Some(file.parent()?.parent()?.to_path_buf()))
        .min_by_key(|dir| dir.components().count())
        .filter(|dir| dir.starts_with(root))
        .unwrap_or_else(|| root.to_path_buf())
}

/// What a mod without a rule most likely is, from its own words.
fn guess_kind(module: &ModEntry) -> &'static str {
    let about = format!("{} {}", module.summary, module.lead).to_lowercase();
    let says = |word: &str| {
        about
            .split(|ch: char| !ch.is_alphanumeric())
            .any(|part| part == word)
    };
    if says("vise") && !says("vicehook") {
        "vise"
    } else {
        "auto"
    }
}

fn has_vise_shape(root: &Path) -> bool {
    [
        "plugins",
        "scripts",
        "packages",
        "bin/plugins",
        "bin/scripts",
    ]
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
    // VISE reads these beside itself. A package keeps its own folder: they all call their
    // script main.luau.
    let mut content = 0usize;
    for (prefix, name) in [
        ("mods", "mods"),
        ("bin/mods", "mods"),
        ("packages", "packages"),
        ("bin/packages", "packages"),
    ] {
        let dir = root.join(prefix.replace('/', std::path::MAIN_SEPARATOR_STR));
        for file in files_under(&dir) {
            let rel = format!("{name}/{}", rel_of(&dir, &file));
            content += 1;
            if name == "packages" {
                scripts += 1;
            }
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
    let folders_named = plugins + scripts > 0;
    let mut stems: Vec<String> = Vec::new();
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
        if LOADER_FILES.contains(&lower.as_str()) {
            // ViceLauncher installs VISE itself, in its newest version.
            continue;
        }
        let stem = lower.rsplit_once('.').map_or("", |(stem, _)| stem);
        if lower.ends_with(".asi") || lower.ends_with(".dll") {
            stems.push(stem.to_owned());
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
    // The folders loose files need: a script's own modules, a plugin's data.
    if !folders_named {
        for path in dir_entries(root) {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            let dest = if stems.contains(&lower) {
                "plugins"
            } else if scripts > 0
                && !JUNK_DIRS.contains(&lower.as_str())
                && !matches!(
                    lower.as_str(),
                    "mods" | "packages" | "bin" | "extras" | "optional"
                )
            {
                "scripts"
            } else {
                continue;
            };
            for file in files_under(&path) {
                let rel = format!("{name}/{}", rel_of(&path, &file));
                plan.push(PlannedFile {
                    source: file,
                    dest: dest.to_owned(),
                    rel,
                });
            }
        }
    }
    if plan.is_empty() || (plugins == 0 && scripts == 0 && content == 0) {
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
        let missing = rule
            .copy
            .iter()
            .find_map(|copy| add_copy_pattern(root, copy, plan).err());
        let Some(missing) = missing else {
            return Ok(());
        };
        // The author moved the files. Read the archive like one without copy steps.
        plan.clear();
        let root = payload_root(root);
        if kind == "mods" {
            auto_mods_plan(&root, plan);
        } else if kind == "vise" {
            return auto_vise_plan(&root, plan);
        }
        return if plan.is_empty() {
            Err(missing)
        } else {
            Ok(())
        };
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ReleaseAsset {
    name: String,
    url: String,
    size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
            if let Some(message) = net::github_rate_limit_message(
                &url,
                code,
                response.header("X-RateLimit-Remaining"),
                response.header("X-RateLimit-Reset"),
                response.header("Retry-After"),
            ) {
                return Err(message);
            }
            if code == 404 {
                // Only test versions so far: GitHub calls none of those the latest.
                return newest_release_with(settings, repo, "*");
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
    read_release(&root)
}

/// The newest release, test versions too, with a file that fits `pattern`.
fn newest_release_with(settings: &Settings, repo: &str, pattern: &str) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=5");
    let list = net::get_json(&url, Some(settings))?;
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.get("draft").and_then(Value::as_bool) != Some(true))
        .filter_map(|item| read_release(item).ok())
        .find(|release| pick_asset(release, pattern).is_ok())
        .ok_or_else(|| format!("{repo} has no release to download yet."))
}

/// The newest release of a mod that lives on GitLab, Codeberg or another Forgejo site.
fn resolve_other_release(settings: &Settings, module: &ModEntry) -> Result<Release, String> {
    let repo = module.repo.trim();
    let host = module
        .repo_url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    let none = || format!("{} has no release to download yet.", module.name);
    if host == "gitlab.com" {
        let url = format!(
            "https://gitlab.com/api/v4/projects/{}/releases?per_page=5",
            repo.replace('/', "%2F")
        );
        let list = net::get_json(&url, Some(settings))?;
        return list
            .as_array()
            .into_iter()
            .flatten()
            .find_map(gitlab_release)
            .ok_or_else(none);
    }
    if !matches!(module.forge.as_str(), "codeberg" | "codefloe" | "gtahub") || host.is_empty() {
        return Err(format!(
            "{} is not on a site ViceLauncher can download from. Open its page instead.",
            module.name
        ));
    }
    let url = format!("https://{host}/api/v1/repos/{repo}/releases?limit=5");
    let list = net::get_json(&url, Some(settings))?;
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.get("draft").and_then(Value::as_bool) != Some(true))
        .find_map(|item| read_release(item).ok())
        .ok_or_else(none)
}

/// GitLab's releases link to files kept anywhere, under any label: the address has the name.
fn gitlab_release(item: &Value) -> Option<Release> {
    let assets: Vec<ReleaseAsset> = item
        .get("assets")?
        .get("links")?
        .as_array()?
        .iter()
        .filter_map(|link| {
            let url = link.get("url").and_then(Value::as_str)?;
            // A link to the page that shows a file, instead of the file.
            let url = url.replace("/-/blob/", "/-/raw/");
            let path = url.split(['?', '#']).next()?;
            let name = path.rsplit('/').next()?.replace("%20", " ");
            (url.starts_with("https://") && name.contains('.')).then_some(ReleaseAsset {
                name,
                url,
                size: 0,
            })
        })
        .collect();
    (!assets.is_empty()).then(|| Release {
        tag: json_str(item, "tag_name"),
        assets,
    })
}

fn read_release(root: &Value) -> Result<Release, String> {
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
                "{name}: {:.1} MB of {:.1} MB",
                done as f64 / 1_048_576.0,
                total as f64 / 1_048_576.0
            ),
            None => format!("{name}: {:.1} MB", done as f64 / 1_048_576.0),
        };
        progress.progress(percent, detail);
    })?;
    if crate::virus::wanted(settings) {
        progress.progress(Some(100.0), format!("{name}: checking for viruses"));
        crate::virus::check_download(dest, name)?;
    }
    progress.progress(Some(100.0), format!("{name}: done"));
    Ok(())
}

fn pick_asset<'a>(release: &'a Release, pattern: &str) -> Result<&'a ReleaseAsset, String> {
    // "local-*.zip" also fits a Linux build beside the Windows one, so that one comes last
    // unless the pattern asks for it.
    let asked = pattern.to_lowercase();
    let other_system = |asset: &&ReleaseAsset| {
        let name = asset.name.to_lowercase();
        ["linux", "macos", "pengvin"]
            .iter()
            .any(|system| name.contains(system) && !asked.contains(system))
    };
    if let Some(hit) = release
        .assets
        .iter()
        .filter(|asset| glob_match(pattern, &asset.name))
        .min_by_key(other_system)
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

/// The file of a release that is made for a kind of port, for a mod with several.
fn family_asset<'a>(rule: &'a ModRule, family: &str) -> Option<&'a str> {
    let key = match family {
        "pengvin" => return rule.assets.get("pengvin").map(String::as_str),
        "victory" | "darner" => "victory",
        _ => "larp",
    };
    rule.assets
        .get(family)
        .or_else(|| rule.assets.get(key))
        .or_else(|| rule.assets.values().next())
        .map(String::as_str)
}

fn pick_main_asset(
    release: &Release,
    rule: Option<&ModRule>,
    family: &str,
) -> Result<String, String> {
    if let Some(rule) = rule {
        if let Some(pattern) = family_asset(rule, family) {
            return Ok(pick_asset(release, pattern)?.name.clone());
        }
        if let Some(asset) = rule
            .asset
            .as_deref()
            .filter(|asset| !asset.trim().is_empty())
        {
            // A new release often renames its zip. The usual choice below still finds it.
            if let Ok(hit) = pick_asset(release, asset) {
                return Ok(hit.name.clone());
            }
        }
        if !rule.variants.is_empty() && !rule.variants.contains_key(family) {
            return Err(variant_family_error(rule, family));
        }
    }
    let zip = release
        .assets
        .iter()
        .filter(|asset| asset.name.to_lowercase().ends_with(".zip"))
        .max_by_key(|asset| {
            let lower = asset.name.to_lowercase();
            (
                !["source", "linux", "pengvin", "macos", "setup"]
                    .iter()
                    .any(|other| lower.contains(other)),
                lower.contains("mod"),
                asset.size,
            )
        });
    if let Some(zip) = zip {
        return Ok(zip.name.clone());
    }
    let ends = |wanted: &[&str]| {
        release
            .assets
            .iter()
            .find(|asset| has_ext(Path::new(&asset.name), wanted))
            .map(|asset| asset.name.clone())
    };
    ends(&["asi", "dll", "luau"])
        .or_else(|| ends(&["vmod", "7z", "rar"]))
        .ok_or_else(|| "That release has no zip, dll, asi or luau file to install.".to_owned())
}

/// The file for PengVIn: the rule's, or the one that says so in its name.
fn pick_pengvin_asset(release: &Release, rule: Option<&ModRule>) -> Option<String> {
    if let Some(pattern) = rule.and_then(|rule| rule.assets.get("pengvin")) {
        return Some(pick_asset(release, pattern).ok()?.name.clone());
    }
    release
        .assets
        .iter()
        .find(|asset| asset.name.to_lowercase().contains("pengvin") && is_mod_archive(&asset.name))
        .map(|asset| asset.name.clone())
}

fn is_mod_archive(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".zip", ".vmod", ".rar", ".7z", ".tar.gz", ".tgz"]
        .iter()
        .any(|ext| lower.ends_with(ext))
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
    let mut added = NewFiles::default();
    for item in &plan {
        let rel = normalize_rel(&item.rel);
        let key = path_key("vise", &rel);
        let target = layout
            .vise_dir
            .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if rel.eq_ignore_ascii_case("vise.ini") && target.is_file() {
            if !claimed.contains(&key) {
                map.entry("vise".to_owned()).or_default().push(rel);
            }
            keep.insert(key);
            continue;
        }
        if claimed.contains(&key) {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        added.note(&target, &layout.vise_dir);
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
        // A loader serves every mod, whichever version of the port that one is for.
        ..InstalledEntry::default()
    });
    save_installed(local_root, &kept)?;
    added.keep();
    Ok(())
}

const VICE_HOOK_BUNDLE: &str =
    "https://github.com/0x000NULL/vicehook/releases/latest/download/vicehook-bundle.json";

/// The newest ViceHook release, unpacked: file name in the mods folder and where it is now.
fn vice_hook_release(
    settings: &Settings,
    temp: &TempDir,
    progress: &Reporter,
) -> Result<Vec<(String, PathBuf)>, String> {
    progress.progress(None, "Finding the ViceHook release…");
    let bundle = net::get_json(VICE_HOOK_BUNDLE, Some(settings))?;
    let url = bundle["zip"]["url"].as_str().unwrap_or("");
    let sha = bundle["zip"]["sha256"].as_str().unwrap_or("");
    if !url.starts_with("https://github.com/0x000NULL/vicehook/releases/") || sha.len() != 64 {
        return Err("The ViceHook release list has a format this launcher cannot read.".to_owned());
    }
    let file = temp.path().join("vicehook.zip");
    download_with_progress(url, &file, settings, progress, "ViceHook")?;
    crate::updater::verify_sha256_file(&file, sha)?;
    let dir = temp.path().join("vicehook");
    extract_zip(&file, &dir)?;
    vice_hook_files(&bundle, &dir)
}

fn vice_hook_files(bundle: &Value, dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    if bundle["schema"].as_i64() != Some(1) {
        return Err("This ViceHook release needs a newer launcher.".to_owned());
    }
    let mut files = Vec::new();
    for entry in bundle["files"].as_array().into_iter().flatten() {
        let text = |key: &str| entry[key].as_str().unwrap_or("");
        let (path, sha) = (normalize_rel(text("path")), text("sha256"));
        let Some(name) = text("to").strip_prefix("mods/") else {
            continue;
        };
        if name.is_empty()
            || name.contains(['/', '\\', ':'])
            || path.contains(':')
            || path.split('/').any(|part| part == "..")
            || sha.len() != 64
        {
            return Err("The ViceHook release lists an unsafe file.".to_owned());
        }
        // The files are at the top of the zip, or in one folder named after it.
        let mut source = dir.join(&path);
        if !source.is_file()
            && let [only] = dir_entries(dir).as_slice()
        {
            source = only.join(&path);
        }
        crate::updater::verify_sha256_file(&source, sha)?;
        files.push((name.to_owned(), source));
    }
    if !files.iter().any(|(name, _)| is_vice_hook(name)) {
        return Err("The ViceHook download did not contain ViceHook.dll.".to_owned());
    }
    Ok(files)
}

fn is_vice_hook(rel: &str) -> bool {
    rel.eq_ignore_ascii_case("ViceHook.dll")
}

fn ensure_vice_hook(
    settings: &Settings,
    layout: &ModLayout,
    progress: &Reporter,
) -> Result<(), String> {
    let temp = TempDir::new("vice-hook")?;
    let files = vice_hook_release(settings, &temp, progress)?;
    copy_vice_hook(&files, &layout.mods_dir)
}

/// ViceHook.dll always, and its menu and script files only where the player already has them.
fn copy_vice_hook(files: &[(String, PathBuf)], mods_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(mods_dir).map_err(|error| format!("{}: {error}", mods_dir.display()))?;
    for (name, source) in files {
        let target = mods_dir.join(name);
        if is_vice_hook(name) || target.is_file() {
            fs::copy(source, &target).map_err(|error| format!("{}: {error}", target.display()))?;
        }
    }
    Ok(())
}

/// Mods ship the ViceHook.dll of their own release day. Use the newest one instead; without it,
/// keep the one the player has.
fn use_newest_vice_hook(
    plan: &mut [PlannedFile],
    settings: &Settings,
    layout: &ModLayout,
    temp: &TempDir,
    progress: &Reporter,
) -> Result<(), String> {
    let Some(item) = plan
        .iter_mut()
        .find(|item| item.dest == "mods" && is_vice_hook(&normalize_rel(&item.rel)))
    else {
        return Ok(());
    };
    match vice_hook_release(settings, temp, progress) {
        Ok(files) => {
            if let Some((_, source)) = files.into_iter().find(|(name, _)| is_vice_hook(name)) {
                item.source = source;
            }
        }
        Err(error) => {
            progress.log(format!("ViceHook was not updated: {error}"));
            let current = layout.mods_dir.join("ViceHook.dll");
            if current.is_file() {
                let kept = temp.path().join("kept-ViceHook.dll");
                fs::copy(&current, &kept)
                    .map_err(|error| format!("{}: {error}", current.display()))?;
                item.source = kept;
            }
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

fn ensure_darner_mods_setting(layout: &ModLayout) {
    let dir = layout.local_appdata.join("darner");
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
        let Some(rel) = store::safe_zip_path(entry.name()) else {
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
    if has_ext(zip_path, &["zip", "vmod"]) {
        extract_zip(zip_path, &x)?;
    } else {
        crate::install::unpack_with_tar(zip_path, &x)?;
    }
    let entries = dir_entries(&x);
    if entries.len() == 1 && entries[0].is_dir() {
        let name = entries[0]
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !matches!(
            name.as_str(),
            "mods" | "bin" | "plugins" | "scripts" | "packages"
        ) {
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
    fn port_update_stash_keeps_recorded_mod_files() {
        let root = temp_root("mod-stash");
        let local = root.join("local");
        let workspace = root.join("ports");
        let settings = Settings::parse(&format!(
            "{{\"workspaceRoot\":{}}}",
            serde_json::json!(workspace)
        ))
        .expect("settings");
        let mod_file = workspace
            .join("demo")
            .join("app")
            .join("mods")
            .join("custom.dll");
        write(&workspace, "demo/app/mods/custom.dll", "mod bytes");
        let mut file_map = BTreeMap::new();
        file_map.insert("mods".to_owned(), vec!["custom.dll".to_owned()]);
        save_installed(
            &local,
            &[InstalledEntry {
                mod_id: "custom".to_owned(),
                port_id: "demo".to_owned(),
                layout_version: 2,
                file_map,
                ..Default::default()
            }],
        )
        .unwrap();

        let kept = stash_port_files(&local, &settings, "demo").expect("something to stash");
        fs::remove_file(&mod_file).unwrap();
        restore_port_files(&local, &settings, "demo", Some(kept.as_path()));
        assert_eq!(fs::read_to_string(&mod_file).unwrap(), "mod bytes");
        assert!(!kept.exists(), "stash is cleaned up after restore");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parked_mods_are_merged_back_and_never_deleted() {
        let root = temp_root("park");
        let settings = Settings::empty();
        let mods = ModLayout::for_port(&root, &settings, "vodka").mods_dir;
        write(&mods, "a.asi", "a");
        write(&mods, "shared.ini", "old");
        park_mods(&root, &settings, "vodka").unwrap();
        assert!(!mods.exists());
        // The launcher died; a new mods folder appeared before the next launch without mods.
        write(&mods, "b.asi", "b");
        write(&mods, "shared.ini", "new");
        park_mods(&root, &settings, "vodka").unwrap();
        unpark_mods(&root, &settings, "vodka").unwrap();
        let read = |path: PathBuf| fs::read_to_string(path).unwrap();
        assert_eq!(read(mods.join("a.asi")), "a");
        assert_eq!(read(mods.join("b.asi")), "b");
        assert_eq!(read(mods.join("shared.ini")), "new");
        assert_eq!(
            read(mods.with_file_name("mods.replaced").join("shared.ini")),
            "old"
        );
        assert!(!append_off(&mods).exists());
        let _ = fs::remove_dir_all(&root);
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
    fn catalogue_validation_and_picture_names() {
        let (_, count) = parse_catalogue(
            r#"{"mods":[
                {"id":"one","gh":{"image":"https://x/a.png"}},
                {"id":"two","hidden":true},
                {"id":"","gh":{}},
                {"id":"three","gh":{"image":"https://x/a.png"}}
            ]}"#,
        )
        .unwrap();
        assert_eq!(count, 2);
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
    fn a_large_picture_is_kept_small_and_a_broken_one_is_not_kept() {
        let root = temp_root("banner");
        fs::create_dir_all(&root).unwrap();
        let (from, to) = (root.join("full"), root.join("small"));
        image::RgbImage::new(2400, 1200)
            .save_with_format(&from, image::ImageFormat::Png)
            .unwrap();
        assert!(shrink_banner(&from, &to));
        let small = image::load_from_memory(&fs::read(&to).unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (800, 400));

        fs::remove_file(&to).unwrap();
        fs::write(&from, vec![0u8; 600_000]).unwrap();
        assert!(!shrink_banner(&from, &to) && !to.exists());
        let _ = fs::remove_dir_all(root);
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
            local_appdata: PathBuf::from("local"),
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
        // The Linux build of a mod must not win just by being listed first.
        let both = Release {
            tag: "v6".to_owned(),
            assets: ["local-6-linux-test.zip", "local-6.zip"]
                .map(|name| ReleaseAsset {
                    name: name.to_owned(),
                    url: String::new(),
                    size: 1,
                })
                .to_vec(),
        };
        let picked = |pattern| pick_asset(&both, pattern).unwrap().name.as_str();
        assert_eq!(picked("local-*.zip"), "local-6.zip");
        assert_eq!(picked("local-*linux*.zip"), "local-6-linux-test.zip");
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

        write(
            &local,
            "ports/vodka-continued/app/vodka-continued.exe",
            "exe",
        );
        let continued = make("vodka-continued");
        assert_eq!(continued.family, "vodka");
        assert_eq!(
            continued.mods_dir,
            local.join("ports/vodka-continued/app/mods")
        );

        for (id, exe) in [
            ("recompdev-tequila", "tequila.exe"),
            ("suspect", "suspect-classic.exe"),
        ] {
            write(&local, &format!("ports/{id}/app/{exe}"), "exe");
            let port = make(id);
            assert_eq!(port.family, "vodka");
            assert_eq!(port.mods_dir, local.join(format!("ports/{id}/app/mods")));
        }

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

        write(&local, "ports/victory-bogdy/app/victory-amd.exe", "exe");
        let bogdy = make("victory-bogdy");
        assert_eq!(bogdy.family, "victory");
        assert_eq!(bogdy.mods_dir, local.join("ports/victory-bogdy/app/mods"));

        let coroq = make("coroq");
        assert_eq!(coroq.family, "coroq");
        assert!(coroq.mods_dir.ends_with(Path::new("Coroq").join("mods")));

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
        let summary =
            install_custom(&local, &settings, "cnf", &loose, "Loose Mod", "", &progress).unwrap();
        assert!(summary.contains("1 file added"));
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
        let summary =
            install_custom(&local, &settings, "cnf", &zip_path, "My Mod", "", &progress).unwrap();
        assert!(summary.contains("2 files added"), "{summary}");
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
        let summary =
            install_custom(&local, &settings, "cnf", &other_zip, "Other", "", &progress).unwrap();
        assert!(summary.contains("1 file added"), "{summary}");
        assert!(summary.contains("1 file owned by another mod"), "{summary}");
        assert_eq!(
            fs::read_to_string(layout.mods_dir.join("mod.dll")).unwrap(),
            "dll"
        );
        assert!(layout.mods_dir.join("extra.dll").is_file());

        // Removing the first mod removes only its files and cleans its empty folders.
        let summary = remove(&local, &settings, "cnf", "custom-mymod", &progress).unwrap();
        assert_eq!(summary, "Removed 2 files");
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
            "Removed 0 files"
        );

        // Missing file detection and optional recorded hashes.
        fs::remove_file(layout.mods_dir.join("extra.dll")).unwrap();
        let error = verify(&local, &settings, "cnf", "custom-other").unwrap_err();
        assert!(error.contains("1 file missing"), "{error}");

        let mut entries = read_installed(&local).unwrap();
        let hash = file_sha256(&loose).unwrap();
        entries[0].hashes.insert("mods|loose.asi".to_owned(), hash);
        save_installed(&local, &entries).unwrap();
        assert!(verify(&local, &settings, "cnf", "custom-loose").is_ok());
        fs::write(layout.mods_dir.join("Loose.asi"), "tampered").unwrap();
        let error = verify(&local, &settings, "cnf", "custom-loose").unwrap_err();
        assert!(error.contains("1 file changed"), "{error}");

        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(source_dir);
    }

    #[test]
    fn a_failed_install_takes_its_files_away_again() {
        let local = temp_root("halfway");
        let source = temp_root("halfway-source");
        let settings = Settings::empty();
        let (progress, _rx) = reporter();
        let mods = ModLayout::for_port(&local, &settings, "cnf").mods_dir;
        // A folder in the way of the second file stops the copy halfway.
        fs::create_dir_all(mods.join("b.dll")).unwrap();
        fs::write(mods.join("mine.ini"), "mine").unwrap();
        let zip = source.join("Pack.zip");
        make_zip(&zip, &[("a.dll", "a"), ("b.dll", "b")]);
        install_custom(&local, &settings, "cnf", &zip, "Pack", "", &progress).unwrap_err();
        assert!(!mods.join("a.dll").exists());
        assert!(mods.join("mine.ini").is_file());
        assert!(read_installed(&local).unwrap().is_empty());
        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(source);
    }

    #[test]
    fn a_mod_switches_off_and_on_without_losing_files() {
        let local = temp_root("switch");
        let source = temp_root("switch-source");
        let settings = Settings::empty();
        let (progress, _rx) = reporter();
        let zip = source.join("Pack.zip");
        make_zip(&zip, &[("Pack/a.dll", "a"), ("Pack/data/b.bin", "b")]);
        install_custom(&local, &settings, "cnf", &zip, "Pack", "", &progress).unwrap();
        let mods = ModLayout::for_port(&local, &settings, "cnf").mods_dir;
        let off = || ModsSnapshot::load(&local, None).installed[0].off;
        assert!(!off());

        set_enabled(&local, &settings, "cnf", "custom-pack", false).unwrap();
        assert!(off());
        assert!(!mods.join("a.dll").exists() && !mods.join("data/b.bin").exists());

        // A file that turned up meanwhile is never overwritten.
        write(&mods, "a.dll", "other");
        assert!(set_enabled(&local, &settings, "cnf", "custom-pack", true).is_err());
        assert_eq!(fs::read_to_string(mods.join("a.dll")).unwrap(), "other");
        fs::remove_file(mods.join("a.dll")).unwrap();

        set_enabled(&local, &settings, "cnf", "custom-pack", true).unwrap();
        assert!(!off());
        assert_eq!(fs::read_to_string(mods.join("a.dll")).unwrap(), "a");
        assert_eq!(fs::read_to_string(mods.join("data/b.bin")).unwrap(), "b");

        // Removing a switched-off mod takes its set-aside files too.
        set_enabled(&local, &settings, "cnf", "custom-pack", false).unwrap();
        write(&mods, "a.dll", "other");
        remove(&local, &settings, "cnf", "custom-pack", &progress).unwrap();
        assert_eq!(fs::read_to_string(mods.join("a.dll")).unwrap(), "other");
        assert!(!off_dir(&local, "cnf", "custom-pack").exists());
    }

    #[test]
    fn a_mod_for_one_version_waits_while_the_other_one_plays() {
        let local = temp_root("engine");
        let source = temp_root("engine-source");
        let settings = Settings::empty();
        let (progress, _rx) = reporter();
        for name in ["Pack", "Other"] {
            let zip = source.join(format!("{name}.zip"));
            make_zip(&zip, &[(&format!("{name}.dll"), "a")]);
            install_custom(&local, &settings, "cnf", &zip, name, "native", &progress).unwrap();
        }
        let mods = ModLayout::for_port(&local, &settings, "cnf").mods_dir;
        set_enabled(&local, &settings, "cnf", "custom-other", false).unwrap();
        let pack = || {
            let all = ModsSnapshot::load(&local, None).installed;
            let one = all.iter().find(|entry| entry.name == "Pack").unwrap();
            (one.off, one.waiting)
        };

        assert_eq!(
            sort_for_engine(&local, &settings, "cnf", false)
                .unwrap()
                .len(),
            1
        );
        assert!(!mods.join("Pack.dll").exists());
        assert_eq!(pack(), (false, true), "still on, it only waits");
        assert!(
            sort_for_engine(&local, &settings, "cnf", false)
                .unwrap()
                .is_empty()
        );

        // Only the one that waited comes back, not the one that was switched off by hand.
        sort_for_engine(&local, &settings, "cnf", true).unwrap();
        assert!(mods.join("Pack.dll").exists() && !mods.join("Other.dll").exists());
        assert_eq!(pack(), (false, false));

        // Switched off by hand while it waits, it stays off.
        sort_for_engine(&local, &settings, "cnf", false).unwrap();
        set_enabled(&local, &settings, "cnf", "custom-pack", false).unwrap();
        sort_for_engine(&local, &settings, "cnf", true).unwrap();
        assert_eq!(pack(), (true, false));

        // For both versions again.
        set_engine(&local, "cnf", "custom-pack", "").unwrap();
        set_enabled(&local, &settings, "cnf", "custom-pack", true).unwrap();
        assert!(
            sort_for_engine(&local, &settings, "cnf", false)
                .unwrap()
                .is_empty()
        );
        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(source);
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

        unpark_mods(&local, &settings, "cnf").unwrap();
        assert!(layout.mods_dir.join("mod.asi").is_file());
        assert!(layout.vise_plugins_dir.join("p.asi").is_file());
        assert!(layout.vise_scripts_dir.join("s.luau").is_file());
        assert!(!append_off(&layout.mods_dir).exists());
        let state = store::load_state(&local, &settings, "cnf");
        assert!(state.get("modsParked").is_none());

        // A stray .off folder is still restored even without state.
        let _ = fs::rename(&layout.mods_dir, append_off(&layout.mods_dir));
        assert!(!layout.mods_dir.exists());
        unpark_mods(&local, &settings, "cnf").unwrap();
        assert!(layout.mods_dir.join("mod.asi").is_file());
        let _ = fs::remove_dir_all(local);
    }

    #[test]
    fn vice_hook_comes_from_its_own_release_and_is_checked() {
        let root = temp_root("vicehook");
        write(&root, "zip/bin/ViceHook.dll", "new");
        write(&root, "zip/bin/ViceMenu.asi", "menu");
        write(&root, "mods/ViceHook.dll", "old");
        let zip = root.join("zip");
        let entry = |name: &str| {
            serde_json::json!({
                "path": format!("bin/{name}"),
                "to": format!("mods/{name}"),
                "sha256": file_sha256(&zip.join("bin").join(name)).unwrap(),
            })
        };
        let mut bundle = serde_json::json!({
            "schema": 1,
            "files": [entry("ViceHook.dll"), entry("ViceMenu.asi")],
        });
        let files = vice_hook_files(&bundle, &zip).unwrap();
        let mods = root.join("mods");
        copy_vice_hook(&files, &mods).unwrap();
        assert_eq!(
            fs::read_to_string(mods.join("ViceHook.dll")).unwrap(),
            "new"
        );
        assert!(
            !mods.join("ViceMenu.asi").exists(),
            "nobody asked for a menu"
        );

        bundle["files"][0]["to"] = "mods/../evil.dll".into();
        assert!(vice_hook_files(&bundle, &zip).is_err());
        bundle["files"][0] = entry("ViceHook.dll");
        write(&root, "zip/bin/ViceHook.dll", "changed");
        assert!(vice_hook_files(&bundle, &zip).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn vicex_takes_the_file_made_for_the_port() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let rules = load_mod_rules(Some(&AssetLayout::from_root(repo)));
        let asset = |name: &str| ReleaseAsset {
            name: name.to_owned(),
            ..Default::default()
        };
        let release = Release {
            assets: vec![
                asset("SHA256SUMS.txt"),
                asset("ViceX-PengVIn-2.1.1.zip"),
                asset("ViceX-2.1.1.zip"),
            ],
            ..Default::default()
        };
        let pick = |family| pick_main_asset(&release, rules.get("vicex"), family).unwrap();
        for family in ["larp", "vodka", "darner", "victory"] {
            assert_eq!(pick(family), "ViceX-2.1.1.zip");
        }
        assert_eq!(pick("pengvin"), "ViceX-PengVIn-2.1.1.zip");
        // Here each kind of port has a release of its own.
        let lively = &rules["lively-npcs"];
        for (family, file, other) in [
            (
                "vodka",
                "lively-npcs-vise-1.6.0.zip",
                "lively-npcs-1.6.0.tar.gz",
            ),
            (
                "pengvin",
                "lively-npcs-1.6.0.tar.gz",
                "lively-npcs-vise-1.6.0.zip",
            ),
        ] {
            let pattern = family_asset(lively, family).unwrap();
            assert!(glob_match(pattern, file) && !glob_match(pattern, other));
        }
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
            "",
            &progress,
        )
        .unwrap_err();
        assert_eq!(error, "Use the installer.");
        let error = install(
            &local,
            &settings,
            Some(&layout),
            "cnf",
            "tool",
            "",
            &progress,
        )
        .unwrap_err();
        assert!(error.contains("not a mod that drops into a port's mods folder"));
        let error = install(
            &local,
            &settings,
            Some(&layout),
            "cnf",
            "nope",
            "",
            &progress,
        )
        .unwrap_err();
        assert!(error.contains("not in the mod catalogue"));
        let error = install(
            &local,
            &settings,
            Some(&layout),
            "pengvin",
            "blocked-mod",
            "",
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
            "",
            &progress,
        )
        .unwrap_err();
        assert!(error.contains("built for Vodka, Tequila and Suspect only"));
        assert!(error.contains("larp / LarpCity"));

        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(assets_root);
    }

    #[test]
    fn mods_are_read_from_the_shapes_authors_really_ship() {
        let base = temp_root("shapes");
        let layout = ModLayout {
            family: "larp".to_owned(),
            app_dir: base.clone(),
            local_appdata: base.clone(),
            mods_dir: base.join("m"),
            loader_dir: None,
            vise_dir: base.clone(),
            vise_plugins_dir: base.clone(),
            vise_scripts_dir: base.clone(),
        };
        let vise = |name: &str, files: &[&str]| {
            let root = base.join(name);
            for file in files {
                write(&root, file, "x");
            }
            let mut plan = Vec::new();
            build_zip_plan(None, "vise", &layout, &payload_root(&root), &mut plan).unwrap();
            let mut found: Vec<String> = plan
                .iter()
                .map(|item| format!("{}:{}", item.dest, item.rel))
                .collect();
            found.sort();
            found
        };
        // A pack with models only, inside bin.
        assert_eq!(
            vise("models", &["bin/mods/stream/a.zdr"]),
            ["vise:mods/stream/a.zdr"]
        );
        // Packages keep their own folder: each one has a main.luau.
        assert_eq!(
            vise("packages", &["packages/shop/scripts/main.luau"]),
            ["vise:packages/shop/scripts/main.luau"]
        );
        // The mod sits in a folder beside its installer.
        assert_eq!(
            vise("wrapped", &["install.cmd", "payload/plugins/a.asi"]),
            ["plugins:a.asi"]
        );
        // A loose script with the folder it loads.
        assert_eq!(
            vise("loose", &["ride.luau", "lib/ride.luau"]),
            ["scripts:lib/ride.luau", "scripts:ride.luau"]
        );

        // A rule from an older release: the zip has a new name and the files have moved.
        let rule = ModRule {
            kind: "mods".to_owned(),
            asset: Some("Old-1.0.zip".to_owned()),
            copy: vec![CopyRule {
                src: "build/Old.asi".to_owned(),
                dest: "mods".to_owned(),
                to: None,
            }],
            ..Default::default()
        };
        let release = Release {
            tag: "v2".to_owned(),
            assets: vec![ReleaseAsset {
                name: "New-2.0.zip".to_owned(),
                url: String::new(),
                size: 1,
            }],
        };
        assert_eq!(
            pick_main_asset(&release, Some(&rule), "larp").unwrap(),
            "New-2.0.zip"
        );
        let root = base.join("moved");
        write(&root, "New.asi", "x");
        let mut plan = Vec::new();
        build_zip_plan(Some(&rule), "mods", &layout, &root, &mut plan).unwrap();
        assert_eq!(plan[0].rel, "New.asi");
        let _ = fs::remove_dir_all(base);
    }
}
