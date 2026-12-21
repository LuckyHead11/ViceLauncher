//! Read-only Save Manager view: named slots, automatic backups, pre-made saves,
//! and saves kept by other ports.

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use vl_core::recipe::Recipe;
use vl_core::settings::Settings;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveSlotRow {
    pub name: String,
    pub detail: String,
    pub created: String,
    /// Archive file name in the port's library (`auto/` for automatic backups).
    pub archive: String,
    /// For saves kept by another port, that port's id; empty otherwise.
    pub other_port: String,
    /// The user's note kept with the slot, when there is one.
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct SaveManagerData {
    pub port_id: String,
    pub port_name: String,
    pub folder_text: String,
    pub has_chosen: bool,
    pub slots: Vec<SaveSlotRow>,
    pub autos: Vec<SaveSlotRow>,
    pub premades: Vec<SaveSlotRow>,
    pub others: Vec<(String, SaveSlotRow)>,
}

#[derive(Debug, Clone)]
pub struct SaveManagerView {
    pub data: SaveManagerData,
}

impl SaveManagerView {
    pub fn load(
        local_root: &Path,
        settings: &Settings,
        port_id: &str,
        catalog: &Catalog,
        assets: Option<&AssetLayout>,
    ) -> Self {
        let port_id = port_id.trim().to_owned();
        let runner = catalog
            .runners
            .iter()
            .find(|runner| runner.id.eq_ignore_ascii_case(&port_id));
        let recipe: Option<&Recipe> = runner
            .map(|runner| &runner.recipe)
            .filter(|recipe| !recipe.id.is_empty())
            .or_else(|| {
                catalog
                    .recipes
                    .iter()
                    .find(|recipe| recipe.id.eq_ignore_ascii_case(&port_id))
            });
        let port_name = runner
            .map(|runner| runner.name.trim())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                recipe
                    .map(|r| r.display.trim())
                    .filter(|name| !name.is_empty())
            })
            .unwrap_or(&port_id)
            .to_owned();

        let (folder_text, has_chosen) = save_folder(local_root, settings, &port_id, recipe);
        let saves_root = local_root.join("saves");

        let mut slots: Vec<SaveSlotRow> =
            json_array(&saves_root.join(&port_id).join("slots.json"), "slots")
                .into_iter()
                .filter_map(|slot| {
                    let archive = text(&slot, "archive");
                    if archive.is_empty() || !saves_root.join(&port_id).join(&archive).is_file() {
                        return None;
                    }
                    let name = text(&slot, "name");
                    let note = text(&slot, "note");
                    let created_raw = text(&slot, "created");
                    let bytes = slot.get("bytes").and_then(Value::as_u64).unwrap_or(0);
                    let detail = slot_detail(&created_raw, bytes, &note);
                    Some(SaveSlotRow {
                        name: if name.is_empty() {
                            "Save".to_owned()
                        } else {
                            name
                        },
                        detail,
                        created: created_raw,
                        archive,
                        other_port: String::new(),
                        note,
                    })
                })
                .collect();
        slots.sort_by(|a, b| b.created.cmp(&a.created));

        let auto_dir = saves_root.join(&port_id).join("auto");
        let mut autos: Vec<SaveSlotRow> = json_array(&auto_dir.join("backups.json"), "backups")
            .into_iter()
            .filter_map(|backup| {
                let archive = text(&backup, "archive");
                if archive.is_empty() || !auto_dir.join(&archive).is_file() {
                    return None;
                }
                let created_raw = text(&backup, "created");
                let reason = text(&backup, "reason");
                let bytes = backup.get("bytes").and_then(Value::as_u64).unwrap_or(0);
                let name = if reason.trim().is_empty() {
                    "Automatic backup".to_owned()
                } else {
                    capitalize(reason.trim())
                };
                let detail = slot_detail(&created_raw, bytes, &reason);
                Some(SaveSlotRow {
                    name,
                    detail,
                    created: created_raw,
                    archive,
                    other_port: String::new(),
                    note: reason,
                })
            })
            .collect();
        autos.sort_by(|a, b| b.created.cmp(&a.created));

        let mut premades = Vec::new();
        if let Some(root) = assets.map(AssetLayout::root) {
            let mut seen = std::collections::HashSet::new();
            for dir in saves_dirs(root, &port_id) {
                let Ok(entries) = fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.filter_map(Result::ok) {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) != Some("zip") {
                        continue;
                    }
                    let name = path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or("Save")
                        .to_owned();
                    if !seen.insert(name.to_lowercase()) {
                        continue;
                    }
                    let meta = entry.metadata().ok();
                    let bytes = meta.as_ref().map(|meta| meta.len()).unwrap_or(0);
                    let made = meta
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                        .map(|span| date_text(span.as_secs() as i64))
                        .unwrap_or_default();
                    let detail = if made.is_empty() {
                        format!("Made · {}", size_text(bytes))
                    } else {
                        format!("Made {made} · {}", size_text(bytes))
                    };
                    premades.push(SaveSlotRow {
                        name,
                        detail,
                        created: made,
                        archive: path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("")
                            .to_owned(),
                        other_port: String::new(),
                        note: String::new(),
                    });
                }
            }
        }
        premades.sort_by_key(|row| row.name.to_lowercase());

        let mut others: Vec<((String, String), String, SaveSlotRow)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&saves_root) {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect();
            dirs.sort();
            for dir in dirs {
                let other_id = dir
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("")
                    .to_owned();
                if other_id.is_empty() || other_id.eq_ignore_ascii_case(&port_id) {
                    continue;
                }
                let other_name = catalog
                    .runners
                    .iter()
                    .find(|runner| runner.id.eq_ignore_ascii_case(&other_id))
                    .map(|runner| runner.name.trim())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&other_id)
                    .to_owned();
                for slot in json_array(&dir.join("slots.json"), "slots") {
                    let archive = text(&slot, "archive");
                    if archive.is_empty() || !dir.join(&archive).is_file() {
                        continue;
                    }
                    let name = text(&slot, "name");
                    let note = text(&slot, "note");
                    let created_raw = text(&slot, "created");
                    let bytes = slot.get("bytes").and_then(Value::as_u64).unwrap_or(0);
                    let detail = slot_detail(&created_raw, bytes, &note);
                    let created = created_raw.clone();
                    others.push((
                        (created, other_id.clone()),
                        other_name.clone(),
                        SaveSlotRow {
                            name: if name.is_empty() {
                                "Save".to_owned()
                            } else {
                                name
                            },
                            detail,
                            created: created_raw,
                            archive,
                            other_port: other_id.clone(),
                            note: note.clone(),
                        },
                    ));
                }
            }
        }
        others.sort_by(|a, b| b.0.0.cmp(&a.0.0).then_with(|| a.0.1.cmp(&b.0.1)));
        let others = others
            .into_iter()
            .map(|(_, port_name, slot)| (port_name, slot))
            .collect();

        Self {
            data: SaveManagerData {
                port_id,
                port_name,
                folder_text,
                has_chosen,
                slots,
                autos,
                premades,
                others,
            },
        }
    }
}

fn capitalize(raw: &str) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn slot_detail(created_raw: &str, bytes: u64, note: &str) -> String {
    let created = display_time(created_raw);
    let mut parts = vec![created, size_text(bytes)];
    if !note.trim().is_empty() {
        parts.push(note.trim().to_owned());
    }
    parts.retain(|part| !part.is_empty());
    parts.join(" · ")
}

pub(crate) fn saves_dirs(root: &Path, port_id: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let common = root.join("Saves").join("common");
    dirs.push(common);
    if !port_id.is_empty() {
        dirs.push(root.join("Saves").join(port_id));
    }
    dirs
}

fn json_array(path: &Path, key: &str) -> Vec<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).ok())
        .and_then(|value| value.get(key).and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn save_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: Option<&Recipe>,
) -> (String, bool) {
    if let Some(overrides) = settings.raw("saveOverrides").and_then(Value::as_object)
        && let Some(override_path) = overrides.iter().find_map(|(key, value)| {
            key.eq_ignore_ascii_case(port_id)
                .then(|| value.as_str())
                .flatten()
        })
    {
        return (
            format!("{}  (chosen by you)", expand_path(override_path)),
            true,
        );
    }
    let relative = recipe
        .map(|recipe| recipe.saves.trim())
        .filter(|saves| !saves.is_empty())
        .unwrap_or("game/Saves");
    if relative.contains('%') {
        return (expand_path(relative), false);
    }
    let port_dir = crate::ports::workspace_path(local_root, settings).join(port_id);
    let port_text = port_dir.to_string_lossy();
    let full = format!(
        "{}/{}",
        port_text.trim_end_matches(['/', '\\']),
        relative.trim_start_matches(['/', '\\'])
    );
    let resolved = normalize_path(&full);
    let root = normalize_path(&format!("{}/", port_text.trim_end_matches(['/', '\\'])));
    if resolved.starts_with(&root) {
        let display = if cfg!(target_os = "windows") {
            resolved.replace('/', "\\")
        } else {
            resolved
        };
        (display, false)
    } else {
        let fallback = format!("{}", port_dir.join("game").join("Saves").display());
        let display = if cfg!(target_os = "windows") {
            fallback.replace('/', "\\")
        } else {
            fallback
        };
        (display, false)
    }
}

/// Collapses `.` and `..` segments in a slash-separated path.
fn normalize_path(raw: &str) -> String {
    let absolute = raw.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in raw.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

fn expand_path(raw: &str) -> String {
    let mut out = raw.trim().to_owned();
    for (key, value) in [
        ("%LOCALAPPDATA%", std::env::var("LOCALAPPDATA").ok()),
        ("%APPDATA%", std::env::var("APPDATA").ok()),
        ("%USERPROFILE%", std::env::var("USERPROFILE").ok()),
        ("%HOME%", std::env::var("HOME").ok()),
    ] {
        if let Some(value) = value {
            out = out.replace(key, &value);
        }
    }
    if cfg!(target_os = "windows") {
        out = out.replace('/', "\\");
    }
    out
}

pub(crate) fn size_text(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
    } else if bytes >= 1 << 10 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn display_time(raw: &str) -> String {
    let raw = raw.trim();
    if raw.len() < 16 || raw.as_bytes().get(4) != Some(&b'-') {
        return raw.to_owned();
    }
    let year = &raw[0..4];
    let month: usize = raw[5..7].parse().unwrap_or(0);
    let day: usize = raw[8..10].parse().unwrap_or(0);
    let hour = &raw[11..13];
    let minute = &raw[14..16];
    let Some(month_name) = MONTHS.get(month.saturating_sub(1)) else {
        return raw.to_owned();
    };
    format!("{day} {month_name} {year}, {hour}:{minute}")
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Local calendar date from Unix seconds, e.g. "20 Dec 2026".
pub(crate) fn date_text(seconds: i64) -> String {
    let days = seconds.div_euclid(86400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    let Some(month_name) = MONTHS.get(month.saturating_sub(1) as usize) else {
        return String::new();
    };
    format!("{day} {month_name} {year}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_detail_matches_wpf_order() {
        assert_eq!(
            slot_detail("2026-12-06T21:49:55.97-06:00", 1530395, "Pre-made save."),
            "6 Dec 2026, 21:49 · 1.5 MB · Pre-made save."
        );
        assert_eq!(
            slot_detail("2026-12-06T21:49:55.97-06:00", 1530395, ""),
            "6 Dec 2026, 21:49 · 1.5 MB"
        );
    }

    #[test]
    fn size_text_matches_wpf_rounding() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(1536), "1 KB");
        assert_eq!(size_text(1530395), "1.5 MB");
        assert_eq!(size_text(2789650), "2.7 MB");
        assert_eq!(size_text(1 << 30), "1.0 GB");
    }

    #[test]
    fn save_folder_joins_the_port_dir_like_wpf() {
        let settings = Settings::parse(r#"{"workspaceRoot":"/tmp/vl-ports"}"#).unwrap();
        let recipe = Recipe {
            saves: "app/data/7952987A/saves".to_owned(),
            ..Default::default()
        };
        let (folder, chosen) = save_folder(
            Path::new("/tmp/vl-local"),
            &settings,
            "larp-more-better",
            Some(&recipe),
        );
        let normalized = folder.replace('\\', "/");
        assert!(!chosen);
        assert!(
            normalized.ends_with("larp-more-better/app/data/7952987A/saves"),
            "{folder}"
        );
        assert!(normalized.starts_with("/tmp/vl-ports/"), "{folder}");
    }

    #[test]
    fn capitalize_keeps_rest() {
        assert_eq!(capitalize("before play"), "Before play");
        assert_eq!(capitalize(""), "");
    }

    #[test]
    fn load_exposes_archive_and_other_port_identifiers() {
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = std::env::temp_dir().join(format!("vl-svm-{}-{unique}", std::process::id()));
        let demo = temp.join("saves").join("demo");
        fs::create_dir_all(demo.join("auto")).unwrap();
        fs::write(demo.join("20261220-120000.zip"), b"x").unwrap();
        fs::write(
            demo.join("slots.json"),
            r#"{"slots":[{"id":"20261220-120000","name":"A","note":"n","created":"2026-12-20T12:00:00Z","archive":"20261220-120000.zip","bytes":3}]}"#,
        )
        .unwrap();
        fs::write(demo.join("auto").join("20261220-130000.zip"), b"y").unwrap();
        fs::write(
            demo.join("auto").join("backups.json"),
            r#"{"backups":[{"id":"20261220-130000","created":"2026-12-20T13:00:00Z","archive":"20261220-130000.zip","bytes":3,"reason":"before play"}]}"#,
        )
        .unwrap();
        let other = temp.join("saves").join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("20261220-140000.zip"), b"z").unwrap();
        fs::write(
            other.join("slots.json"),
            r#"{"slots":[{"id":"20261220-140000","name":"O","note":"","created":"2026-12-20T14:00:00Z","archive":"20261220-140000.zip","bytes":3}]}"#,
        )
        .unwrap();

        let view =
            SaveManagerView::load(&temp, &Settings::empty(), "demo", &Catalog::default(), None);
        assert_eq!(view.data.slots[0].archive, "20261220-120000.zip");
        assert_eq!(view.data.slots[0].other_port, "");
        assert_eq!(view.data.autos[0].archive, "20261220-130000.zip");
        assert_eq!(view.data.others.len(), 1);
        assert_eq!(view.data.others[0].1.archive, "20261220-140000.zip");
        assert_eq!(view.data.others[0].1.other_port, "other");
        let _ = fs::remove_dir_all(temp);
    }
}
