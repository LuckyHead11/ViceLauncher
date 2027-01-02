//! Reads story progress from SARC save headers, ported from AmericasLauncher's
//! `SaveScanner`. The layout is `saves/<user>/<profile>/<container>/v<N>/{0, 1, manifest}`;
//! the 296-byte header file `1` holds the save time, story progress and slot title.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

const HEADER_SIZE: usize = 296;
const TIME_OFFSET: usize = 16;
const PROGRESS_OFFSET: usize = 24;
const TITLE_OFFSET: usize = 36;
/// 2020-01-01T00:00:00Z, the earliest header time treated as real.
const MIN_SANE_UNIX: i64 = 1_577_836_800;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveSlot {
    pub container: String,
    pub version: i32,
    pub title: String,
    pub saved_at_unix: Option<i64>,
    pub progress: f64,
    pub is_autosave: bool,
}

/// What a saves folder or backup zip holds. `progress` is 0..1.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveSummary {
    pub slots: Vec<SaveSlot>,
    pub saved_at_unix: Option<i64>,
    pub progress: f64,
    pub title: String,
    pub file_count: usize,
    pub bytes: u64,
    pub last_write_unix: Option<i64>,
}

impl SaveSummary {
    pub fn has_saves(&self) -> bool {
        !self.slots.is_empty()
    }

    pub fn progress_text(&self) -> Option<String> {
        self.has_saves().then(|| format_progress(self.progress))
    }
}

/// "37.9%": one decimal, or "100%" once the story is done.
pub fn format_progress(progress: f64) -> String {
    if progress >= 0.9995 {
        "100%".to_owned()
    } else {
        let rounded = (progress * 1000.0).round() / 10.0;
        format!("{rounded:.1}%")
    }
}

pub fn scan_folder(saves: &Path) -> SaveSummary {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut newest: Option<i64> = None;
    walk_files(saves, &mut files, &mut bytes, &mut newest);
    summarize(read_slots(saves), files, bytes, newest)
}

/// The story progress alone, for a list of ports: no file of the folder is counted.
pub fn story(saves: &Path) -> SaveSummary {
    summarize(read_slots(saves), 0, 0, None)
}

pub fn read_slots(saves: &Path) -> Vec<SaveSlot> {
    let mut dirs = Vec::new();
    collect_save_dirs(saves, &mut dirs);
    let mut slots = Vec::new();
    for dir in dirs {
        let Some((version, folder)) = newest_version(&dir) else {
            continue;
        };
        if let Some(slot) = read_version_slot(&folder, &container_name(&dir), version, None) {
            slots.push(slot);
        }
    }
    slots
}

/// A save container's manifest: its own name, the display name and the blob names in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Manifest {
    name: String,
    #[allow(dead_code)]
    display: String,
    blobs: Vec<String>,
}

fn read_u32(data: &[u8], at: &mut usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let bytes = data.get(*at..end)?;
    *at = end;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn read_len_string(data: &[u8], at: &mut usize) -> Option<String> {
    let len = read_u32(data, at)? as usize;
    let end = at.checked_add(len)?;
    let bytes = data.get(*at..end)?;
    *at = end;
    String::from_utf8(bytes.to_vec()).ok()
}

/// Reads either the CNF 2.0 manifest (name, display, blob count, blob names) or the
/// VIctory-lineage one (name, display, blob names to the end).
fn parse_manifest(data: &[u8]) -> Option<Manifest> {
    let mut at = 0;
    let name = read_len_string(data, &mut at)?;
    let display = read_len_string(data, &mut at)?;
    let mut cnf_at = at;
    if let Some(count) = read_u32(data, &mut cnf_at)
        && count > 0
        && count <= 64
    {
        let mut blobs = Vec::with_capacity(count as usize);
        let mut ok = true;
        for _ in 0..count {
            match read_len_string(data, &mut cnf_at) {
                Some(blob) => blobs.push(blob),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && cnf_at == data.len() {
            return Some(Manifest {
                name,
                display,
                blobs,
            });
        }
    }
    let mut standard_at = at;
    let mut blobs = Vec::new();
    while standard_at < data.len() {
        blobs.push(read_len_string(data, &mut standard_at)?);
    }
    (!blobs.is_empty()).then_some(Manifest {
        name,
        display,
        blobs,
    })
}

fn header_blob_name(manifest: Option<&Manifest>) -> String {
    manifest
        .and_then(|manifest| {
            manifest
                .blobs
                .iter()
                .position(|blob| blob.eq_ignore_ascii_case("Save Game Header"))
        })
        .map(|index| index.to_string())
        .unwrap_or_else(|| "1".to_owned())
}

fn read_version_slot(
    folder: &Path,
    folder_container: &str,
    version: i32,
    file_time_override: Option<i64>,
) -> Option<SaveSlot> {
    let manifest = fs::read(folder.join("manifest"))
        .ok()
        .and_then(|data| parse_manifest(&data));
    let container = if folder_container.to_ascii_lowercase().starts_with("sarc") {
        folder_container.to_owned()
    } else {
        manifest
            .as_ref()
            .map(|manifest| manifest.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| folder_container.to_owned())
    };
    let header = folder.join(header_blob_name(manifest.as_ref()));
    let meta = fs::metadata(&header).ok()?;
    if !meta.is_file() || meta.len() != HEADER_SIZE as u64 {
        return None;
    }
    let file = File::open(&header).ok()?;
    let mut data = Vec::with_capacity(HEADER_SIZE);
    file.take(HEADER_SIZE as u64).read_to_end(&mut data).ok()?;
    let file_time = file_time_override.or_else(|| meta.modified().ok().and_then(system_time_unix));
    parse_header(&data, &container, version, file_time)
}

fn zip_data(archive: &mut ZipArchive<File>, index: usize, limit: u64) -> Option<Vec<u8>> {
    let entry = archive.by_index(index).ok()?;
    if entry.size() > limit {
        return None;
    }
    let mut data = Vec::with_capacity(entry.size() as usize);
    entry.take(limit).read_to_end(&mut data).ok()?;
    Some(data)
}

pub fn scan_zip(zip_path: &Path) -> SaveSummary {
    let Ok(file) = File::open(zip_path) else {
        return SaveSummary::default();
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return SaveSummary::default();
    };
    struct ZipEntry {
        name: String,
        index: usize,
        modified: Option<i64>,
    }
    let mut entries = Vec::new();
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut newest: Option<i64> = None;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        files += 1;
        bytes = bytes.saturating_add(entry.size());
        let modified = zip_datetime_unix(entry.last_modified());
        if let Some(seconds) = modified {
            newest = Some(newest.map_or(seconds, |current| current.max(seconds)));
        }
        entries.push(ZipEntry {
            name,
            index,
            modified,
        });
    }
    let by_name: HashMap<String, (usize, Option<i64>)> = entries
        .iter()
        .map(|entry| {
            (
                entry.name.to_ascii_lowercase(),
                (entry.index, entry.modified),
            )
        })
        .collect();
    let mut best: HashMap<String, (i32, SaveSlot)> = HashMap::new();
    let mut from_manifest: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Manifests name the header blob, which is 0 in CNF 2.0's GameSave layout and 1 in the
    // VIctory-lineage layout.
    for entry in &entries {
        let parts: Vec<&str> = entry.name.split('/').collect();
        if parts.len() < 3 || !parts[parts.len() - 1].eq_ignore_ascii_case("manifest") {
            continue;
        }
        let Some(version) = parse_version(parts[parts.len() - 2]) else {
            continue;
        };
        let container_folder = parts[parts.len() - 3];
        let dir = parts[..parts.len() - 1].join("/");
        let Some(manifest_data) = zip_data(&mut archive, entry.index, 1 << 20) else {
            continue;
        };
        let manifest = parse_manifest(&manifest_data);
        let header_path = format!("{dir}/{}", header_blob_name(manifest.as_ref()));
        let Some((header_index, file_time)) = by_name.get(&header_path.to_ascii_lowercase()) else {
            continue;
        };
        let Some(data) = zip_data(&mut archive, *header_index, HEADER_SIZE as u64) else {
            continue;
        };
        if data.len() != HEADER_SIZE {
            continue;
        }
        let container = if container_folder.to_ascii_lowercase().starts_with("sarc") {
            container_name(Path::new(container_folder))
        } else {
            manifest
                .as_ref()
                .map(|manifest| manifest.name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| container_folder.to_owned())
        };
        let Some(slot) = parse_header(&data, &container, version, *file_time) else {
            continue;
        };
        let key = parts[..parts.len() - 2].join("/").to_ascii_lowercase();
        if best.get(&key).is_none_or(|have| version > have.0) {
            from_manifest.insert(key.clone());
            best.insert(key, (version, slot));
        }
    }
    // Older archives have no manifest; the header is file "1" of an SARC container.
    for entry in &entries {
        let parts: Vec<&str> = entry.name.split('/').collect();
        if parts.len() < 3 || parts[parts.len() - 1] != "1" {
            continue;
        }
        let container_folder = parts[parts.len() - 3];
        if !container_folder.to_ascii_lowercase().starts_with("sarc") {
            continue;
        }
        let Some(version) = parse_version(parts[parts.len() - 2]) else {
            continue;
        };
        let key = parts[..parts.len() - 2].join("/").to_ascii_lowercase();
        if from_manifest.contains(&key) {
            continue;
        }
        let Some(data) = zip_data(&mut archive, entry.index, HEADER_SIZE as u64) else {
            continue;
        };
        if data.len() != HEADER_SIZE {
            continue;
        }
        let container = container_name(Path::new(container_folder));
        if best.get(&key).is_none_or(|have| version > have.0)
            && let Some(slot) = parse_header(&data, &container, version, entry.modified)
        {
            best.insert(key, (version, slot));
        }
    }
    let slots = best.into_values().map(|(_, slot)| slot).collect();
    summarize(slots, files, bytes, newest)
}

/// Parses one 296-byte save header. `None` when the bytes are not a header.
pub fn parse_header(
    data: &[u8],
    container: &str,
    version: i32,
    file_time_unix: Option<i64>,
) -> Option<SaveSlot> {
    if data.len() != HEADER_SIZE {
        return None;
    }
    let seconds = i64::from_le_bytes(data[TIME_OFFSET..TIME_OFFSET + 8].try_into().ok()?);
    let now = now_unix();
    let saved_at = if seconds >= MIN_SANE_UNIX && seconds <= now.saturating_add(86_400) {
        Some(seconds)
    } else {
        file_time_unix
    };
    let fraction = u32::from_le_bytes(data[PROGRESS_OFFSET..PROGRESS_OFFSET + 4].try_into().ok()?);
    let progress = fraction as f64 / 4_294_967_296.0;
    let mut units = Vec::new();
    let mut offset = TITLE_OFFSET;
    while offset + 2 <= HEADER_SIZE {
        units.push(u16::from_le_bytes([data[offset], data[offset + 1]]));
        offset += 2;
    }
    let mut title = String::from_utf16_lossy(&units);
    if let Some(nul) = title.find('\0') {
        title.truncate(nul);
    }
    title = title.trim().to_owned();
    let mut is_autosave = false;
    for prefix in ["(Autosave)", "(Auto)"] {
        if title
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            title = title[prefix.len()..].trim().to_owned();
            is_autosave = true;
            break;
        }
    }
    if container.ends_with("15") {
        is_autosave = true;
    }
    Some(SaveSlot {
        container: container.to_owned(),
        version,
        title,
        saved_at_unix: saved_at,
        progress,
        is_autosave,
    })
}

fn summarize(
    mut slots: Vec<SaveSlot>,
    files: usize,
    bytes: u64,
    newest: Option<i64>,
) -> SaveSummary {
    if slots.is_empty() {
        return SaveSummary {
            slots,
            saved_at_unix: None,
            progress: 0.0,
            title: String::new(),
            file_count: files,
            bytes,
            last_write_unix: newest,
        };
    }
    let latest = slots
        .iter()
        .max_by_key(|slot| slot.saved_at_unix.unwrap_or(i64::MIN))
        .cloned()
        .unwrap_or_default();
    let progress = slots.iter().map(|slot| slot.progress).fold(0.0, f64::max);
    slots.sort_by_key(|slot| slot.container.to_lowercase());
    SaveSummary {
        slots,
        saved_at_unix: latest.saved_at_unix,
        progress,
        title: latest.title,
        file_count: files,
        bytes,
        last_write_unix: newest,
    }
}

fn walk_files(dir: &Path, files: &mut usize, bytes: &mut u64, newest: &mut Option<i64>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk_files(&entry.path(), files, bytes, newest);
        } else {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            *files += 1;
            *bytes = bytes.saturating_add(meta.len());
            if let Some(seconds) = meta.modified().ok().and_then(system_time_unix) {
                *newest = Some(newest.map_or(seconds, |current| current.max(seconds)));
            }
        }
    }
}

fn looks_like_save_container(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if parse_version(&name).is_none() {
            continue;
        }
        let version = entry.path();
        if version.join("manifest").is_file()
            || version.join("0").is_file()
            || version.join("1").is_file()
        {
            return true;
        }
    }
    false
}

fn collect_save_dirs(root: &Path, out: &mut Vec<PathBuf>) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_dir() {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            // SARC folders are the VIctory-lineage containers; CNF 2.0 names its folders after
            // an FNV-1a hash and keeps the container name in each version's manifest.
            if name.starts_with("sarc") || looks_like_save_container(&path) {
                out.push(path.clone());
            }
            stack.push(path);
        }
    }
}

fn newest_version(container: &Path) -> Option<(i32, PathBuf)> {
    let entries = fs::read_dir(container).ok()?;
    let mut best: Option<(i32, PathBuf)> = None;
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(version) = parse_version(&name) else {
            continue;
        };
        if best.as_ref().is_none_or(|(old, _)| version > *old) {
            best = Some((version, entry.path()));
        }
    }
    best
}

fn parse_version(name: &str) -> Option<i32> {
    let mut chars = name.chars();
    match chars.next() {
        Some('v') | Some('V') => chars.as_str().parse::<i32>().ok(),
        _ => None,
    }
}

/// "SARC0015~f3ad35e1a05a7da0" -> "SARC0015".
fn container_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .trim_end_matches(['/', '\\']);
    match name.find('~') {
        Some(index) if index > 0 => name[..index].to_owned(),
        _ => name.to_owned(),
    }
}

fn zip_datetime_unix(date: zip::DateTime) -> Option<i64> {
    let year = i64::from(date.year());
    let month = i64::from(date.month());
    let day = i64::from(date.day());
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(
        days * 86_400
            + i64::from(date.hour()) * 3_600
            + i64::from(date.minute()) * 60
            + i64::from(date.second()),
    )
}

fn system_time_unix(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(span) => i64::try_from(span.as_secs()).ok(),
        Err(error) => Some(-i64::try_from(error.duration().as_secs()).unwrap_or(i64::MAX)),
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::FileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn header(time: i64, progress: u32, title: &str) -> Vec<u8> {
        let mut data = vec![0u8; HEADER_SIZE];
        data[TIME_OFFSET..TIME_OFFSET + 8].copy_from_slice(&time.to_le_bytes());
        data[PROGRESS_OFFSET..PROGRESS_OFFSET + 4].copy_from_slice(&progress.to_le_bytes());
        let mut units = title.encode_utf16().collect::<Vec<_>>();
        units.push(0);
        for (index, unit) in units.iter().enumerate() {
            let offset = TITLE_OFFSET + index * 2;
            if offset + 2 > HEADER_SIZE {
                break;
            }
            data[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        }
        data
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "vl-save-progress-{tag}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn format_progress_matches_reference() {
        assert_eq!(format_progress(0.0), "0.0%");
        assert_eq!(format_progress(0.12658), "12.7%");
        assert_eq!(format_progress(0.379), "37.9%");
        assert_eq!(format_progress(0.31), "31.0%");
        assert_eq!(format_progress(0.9994), "99.9%");
        assert_eq!(format_progress(0.9995), "100%");
        assert_eq!(format_progress(1.0), "100%");
    }

    #[test]
    fn header_parses_time_progress_and_title() {
        let data = header(
            1_796_000_000,
            (0.379 * 4_294_967_296.0) as u32,
            "The End of the Road",
        );
        let slot = parse_header(&data, "SARC0004", 7, None).unwrap();
        assert_eq!(slot.container, "SARC0004");
        assert_eq!(slot.version, 7);
        assert_eq!(slot.title, "The End of the Road");
        assert_eq!(slot.saved_at_unix, Some(1_796_000_000));
        assert!((slot.progress - 0.379).abs() < 1e-6);
        assert!(!slot.is_autosave);

        let auto = header(1_796_000_000, 0, "(Autosave) Dubious Provenance");
        let slot = parse_header(&auto, "SARC0015", 1, None).unwrap();
        assert_eq!(slot.title, "Dubious Provenance");
        assert!(slot.is_autosave);
        assert_eq!(parse_header(&auto[..10], "SARC0015", 1, None), None);
    }

    #[test]
    fn folder_scan_picks_newest_version_and_max_progress() {
        let root = temp_dir("folder");
        let profile = root.join("user").join("profile");
        let container = profile.join("SARC0001~abc");
        fs::create_dir_all(container.join("v1")).unwrap();
        fs::create_dir_all(container.join("v2")).unwrap();
        fs::write(
            container.join("v1").join("1"),
            header(1_790_000_000, (0.20 * 4_294_967_296.0) as u32, "Old"),
        )
        .unwrap();
        fs::write(
            container.join("v2").join("1"),
            header(1_796_000_000, (0.70 * 4_294_967_296.0) as u32, "Newer"),
        )
        .unwrap();
        let auto = profile.join("SARC0015~def");
        fs::create_dir_all(auto.join("v3")).unwrap();
        fs::write(
            auto.join("v3").join("1"),
            header(1_795_000_000, (0.50 * 4_294_967_296.0) as u32, "Autosave"),
        )
        .unwrap();

        let summary = scan_folder(&root);
        assert_eq!(summary.slots.len(), 2);
        assert_eq!(summary.slots[0].container, "SARC0001");
        assert_eq!(summary.slots[0].version, 2);
        assert_eq!(summary.slots[0].title, "Newer");
        assert_eq!(summary.slots[1].container, "SARC0015");
        assert!(summary.slots[1].is_autosave);
        assert_eq!(summary.title, "Newer");
        assert!((summary.progress - 0.70).abs() < 1e-6);
        assert_eq!(summary.progress_text().as_deref(), Some("70.0%"));
        assert_eq!(summary.file_count, 3);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn zip_scan_matches_folder_scan_and_ignores_non_headers() {
        let root = temp_dir("zip");
        let zip_path = root.join("save.zip");
        let mut writer = ZipWriter::new(File::create(&zip_path).unwrap());
        let options = FileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in [
            (
                "saves/user/profile/SARC0000~a/v1/1",
                header(
                    1_790_000_000,
                    (0.126 * 4_294_967_296.0) as u32,
                    "(Auto) Bye bye Don",
                ),
            ),
            (
                "saves/user/profile/SARC0000~a/v9/1",
                header(
                    1_796_000_000,
                    (0.80 * 4_294_967_296.0) as u32,
                    "The End of the Road",
                ),
            ),
            (
                "saves/user/profile/SARC0015~b/v2/1",
                header(
                    1_795_000_000,
                    (0.50 * 4_294_967_296.0) as u32,
                    "(Autosave) Dubious Provenance",
                ),
            ),
            ("saves/user/profile/SARC0015~b/v2/0", vec![1, 2, 3]),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(&data).unwrap();
        }
        writer.finish().unwrap();

        let summary = scan_zip(&zip_path);
        assert_eq!(summary.slots.len(), 2);
        assert_eq!(summary.file_count, 4);
        let first = &summary.slots[0];
        assert_eq!(first.container, "SARC0000");
        assert_eq!(first.version, 9);
        assert_eq!(first.title, "The End of the Road");
        assert_eq!(summary.title, "The End of the Road");
        assert!((summary.progress - 0.80).abs() < 1e-6);
        assert_eq!(summary.saved_at_unix, Some(1_796_000_000));
        assert!(!scan_zip(&root.join("missing.zip")).has_saves());
        let junk = root.join("junk.zip");
        fs::write(&junk, b"not a zip").unwrap();
        assert!(!scan_zip(&junk).has_saves());
        let _ = fs::remove_dir_all(root);
    }

    fn cnf_manifest(name: &str, display: &str, blobs: &[&str]) -> Vec<u8> {
        fn string(out: &mut Vec<u8>, text: &str) {
            out.extend_from_slice(&(text.len() as u32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
        let mut out = Vec::new();
        string(&mut out, name);
        string(&mut out, display);
        out.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
        for blob in blobs {
            string(&mut out, blob);
        }
        out
    }

    #[test]
    fn cnf_v2_game_save_layout_is_read_like_the_standard_one() {
        let root = temp_dir("cnf-v2");
        let provider = root
            .join("GameSave")
            .join("000900002C4E0001")
            .join("scid-00000000-0000-0000-0000-00007952987a");
        let container = provider.join("333dc56ddffd8ea0");
        let v1 = container.join("v1");
        fs::create_dir_all(&v1).unwrap();
        fs::write(
            v1.join("manifest"),
            cnf_manifest(
                "SARC0004",
                "Fictional checkpoint",
                &["Save Game Header", "Save Game Data"],
            ),
        )
        .unwrap();
        fs::write(
            v1.join("0"),
            header(
                1_796_000_000,
                (0.42 * 4_294_967_296.0) as u32,
                "The Long Way",
            ),
        )
        .unwrap();
        fs::write(v1.join("1"), b"data").unwrap();
        fs::create_dir_all(container.join("v2.tmp")).unwrap();
        fs::write(container.join("v2.tmp").join("manifest"), b"half written").unwrap();
        let deleted = provider.join("444dc56ddffd8ea0.deleted");
        fs::create_dir_all(deleted.join("v1")).unwrap();
        fs::write(deleted.join("v1").join("manifest"), b"gone").unwrap();

        let summary = scan_folder(&root);
        assert_eq!(summary.slots.len(), 1, "{summary:?}");
        let slot = &summary.slots[0];
        assert_eq!(slot.container, "SARC0004");
        assert_eq!(slot.version, 1);
        assert_eq!(slot.title, "The Long Way");
        assert_eq!(slot.saved_at_unix, Some(1_796_000_000));
        assert!((slot.progress - 0.42).abs() < 1e-6);

        let zip_path = root.join("cnf.zip");
        let mut writer = ZipWriter::new(File::create(&zip_path).unwrap());
        let options = FileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in [
            (
                "333dc56ddffd8ea0/v1/manifest",
                cnf_manifest(
                    "SARC0004",
                    "Fictional checkpoint",
                    &["Save Game Header", "Save Game Data"],
                ),
            ),
            (
                "333dc56ddffd8ea0/v1/0",
                header(
                    1_796_000_000,
                    (0.42 * 4_294_967_296.0) as u32,
                    "The Long Way",
                ),
            ),
            ("333dc56ddffd8ea0/v1/1", b"data".to_vec()),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(&data).unwrap();
        }
        writer.finish().unwrap();
        let zipped = scan_zip(&zip_path);
        assert_eq!(zipped.slots.len(), 1, "{zipped:?}");
        assert_eq!(zipped.slots[0].container, "SARC0004");
        assert_eq!(zipped.slots[0].title, "The Long Way");
        assert_eq!(zipped.progress_text().as_deref(), Some("42.0%"));
        let _ = fs::remove_dir_all(root);
    }
}
