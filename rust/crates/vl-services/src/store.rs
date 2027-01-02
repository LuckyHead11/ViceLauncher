//! Persistent local state shared by every runtime action: settings, port state, prefs, atomic writes.

use crate::ServiceError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use vl_core::recipe::{FlagSpec, Recipe};
use vl_core::settings::Settings;

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_secs() as i64)
        .unwrap_or(0)
}

/// UTC timestamp in the same shape C# wrote (`2026-12-20T12:34:56.789Z`).
pub fn now_iso() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_millis() as i64)
        .unwrap_or(0);
    let seconds = millis.div_euclid(1000);
    let ms = millis.rem_euclid(1000);
    format!("{}.{:03}Z", iso_seconds(seconds), ms)
}

pub fn iso_seconds(unix: i64) -> String {
    let days = unix.div_euclid(86400);
    let rem = unix.rem_euclid(86400);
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
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The PC's wall-clock time for a unix time, in the `iso_seconds` shape.
pub fn local_iso(unix: i64) -> String {
    iso_seconds(unix + vl_platform::clock::local_offset_seconds(unix))
}

/// The UTC offset an ISO time carries: `Some(0)` for `Z`, `None` when it has none.
pub fn iso_offset_seconds(raw: &str) -> Option<i64> {
    let zone = raw.trim().get(19..)?;
    let zone = zone.trim_start_matches(|ch: char| ch == '.' || ch.is_ascii_digit());
    if zone.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let sign = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = zone.chars().filter(char::is_ascii_digit).collect();
    let hours: i64 = digits.get(0..2)?.parse().ok()?;
    let minutes: i64 = digits.get(2..4).unwrap_or("0").parse().ok()?;
    Some(sign * (hours * 3600 + minutes * 60))
}

/// Unix seconds from the ISO forms C# and Python wrote. A time without an offset is UTC.
pub fn parse_iso_unix(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if raw.len() < 19 {
        return None;
    }
    if let Ok(number) = raw.parse::<i64>() {
        return Some(number);
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: i64 = raw.get(5..7)?.parse().ok()?;
    let day: i64 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let offset = iso_offset_seconds(raw).unwrap_or(0);
    Some(days * 86400 + hour * 3600 + minute * 60 + second - offset)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), ServiceError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ServiceError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    // Two threads may save the same file at once, so every write gets its own temporary name.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "{}.{}-{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        std::process::id(),
        WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let io = |source| ServiceError::Io {
        path: path.to_path_buf(),
        source,
    };
    {
        let mut file = fs::File::create(&tmp).map_err(io)?;
        file.write_all(bytes).map_err(io)?;
        file.sync_all().map_err(io)?;
    }
    // `rename` replaces the old file in one step, so a crash never leaves it missing.
    fs::rename(&tmp, path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        io(error)
    })
}

pub fn read_json(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()
}

pub fn settings_path(local_root: &Path) -> PathBuf {
    local_root.join("settings.json")
}

/// Reads settings, falling back to the `.bak` copy like the WPF client.
pub fn load_settings(local_root: &Path) -> Settings {
    let path = settings_path(local_root);
    if let Ok(raw) = fs::read(&path) {
        if let Ok(settings) = Settings::parse(&String::from_utf8_lossy(&raw)) {
            return settings;
        }
        // Keep the corrupt file: the next save would overwrite it, or move it over a good backup.
        let _ = fs::rename(&path, local_root.join("settings.json.broken"));
    }
    let backup = local_root.join("settings.json.bak");
    fs::read_to_string(&backup)
        .ok()
        .and_then(|raw| Settings::parse(&raw).ok())
        .unwrap_or_default()
}

pub fn save_settings(local_root: &Path, settings: &Settings) -> Result<(), ServiceError> {
    let path = settings_path(local_root);
    if let Ok(existing) = fs::read(&path) {
        let _ = fs::write(local_root.join("settings.json.bak"), existing);
    }
    atomic_write(&path, settings.to_json_pretty().as_bytes())
}

/// Reads the settings, lets `change` edit them and saves the whole document losslessly.
pub fn update_settings(
    local_root: &Path,
    change: impl FnOnce(&mut Settings),
) -> Result<Settings, ServiceError> {
    // Background tasks and the UI both change settings; neither may undo the other.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut settings = load_settings(local_root);
    change(&mut settings);
    save_settings(local_root, &settings)?;
    Ok(settings)
}

/// Writes one settings key and saves the whole document losslessly.
pub fn set_setting(local_root: &Path, key: &str, value: Value) -> Result<Settings, ServiceError> {
    update_settings(local_root, |settings| settings.set(key, value))
}

pub fn port_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    crate::ports::workspace_path(local_root, settings).join(id.trim())
}

/// A copy of a port that is the player's own: ViceLauncher starts it where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnCopy {
    pub folder: PathBuf,
    pub program: PathBuf,
    /// The port sits between the game's files instead of in a folder of its own.
    in_game: bool,
}

impl OwnCopy {
    /// True when the folder holds more than the port, so nothing may be done to it as a whole.
    pub fn is_shared(&self, settings: &Settings) -> bool {
        self.in_game
            || crate::install::holds_game(&self.folder)
            || settings
                .game_folder()
                .is_some_and(|game| Path::new(expand_env(game).trim()).starts_with(&self.folder))
    }
}

pub fn own_copy(settings: &Settings, id: &str) -> Option<OwnCopy> {
    let entry = settings
        .raw("portFolders")
        .and_then(Value::as_object)?
        .iter()
        .find_map(|(key, value)| key.eq_ignore_ascii_case(id.trim()).then_some(value))?;
    let path = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    Some(OwnCopy {
        folder: path("folder")?,
        program: path("program")?,
        in_game: entry.get("in").and_then(Value::as_str) == Some("game"),
    })
}

pub fn app_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    match own_copy(settings, id) {
        Some(own) if !own.in_game => own.folder,
        _ => port_dir(local_root, settings, id).join("app"),
    }
}

/// The game files a port was linked to, or the player's folder for a port that sits in the game.
pub fn game_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    match own_copy(settings, id) {
        Some(own) if own.in_game => own.folder,
        _ => port_dir(local_root, settings, id).join("game"),
    }
}

/// A path of a recipe, such as `app\\port.exe`, for this port.
pub(crate) fn port_path(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    relative: &Path,
) -> PathBuf {
    for (leaf, dir) in [
        ("app", app_dir as fn(&Path, &Settings, &str) -> PathBuf),
        ("game", game_dir),
    ] {
        if let Ok(rest) = relative.strip_prefix(leaf) {
            let dir = dir(local_root, settings, id);
            // Joining nothing would add a separator.
            return if rest.as_os_str().is_empty() {
                dir
            } else {
                dir.join(rest)
            };
        }
    }
    port_dir(local_root, settings, id).join(relative)
}

pub fn archive_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    port_dir(local_root, settings, id).join("archive")
}

pub fn logs_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    port_dir(local_root, settings, id).join("logs")
}

pub fn ensure_port_dirs(local_root: &Path, settings: &Settings, id: &str) -> Vec<PathBuf> {
    let mut dirs = vec![
        archive_dir(local_root, settings, id),
        logs_dir(local_root, settings, id),
    ];
    if own_copy(settings, id).is_none() {
        dirs.push(app_dir(local_root, settings, id));
        dirs.push(game_dir(local_root, settings, id));
    }
    for dir in &dirs {
        let _ = fs::create_dir_all(dir);
    }
    dirs
}

pub fn output_root(local_root: &Path, settings: &Settings) -> PathBuf {
    settings
        .string("outputFolder")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| local_root.join("output"))
}

pub fn reports_dir(local_root: &Path, settings: &Settings) -> PathBuf {
    output_root(local_root, settings).join("reports")
}

pub fn save_exports_dir(local_root: &Path, settings: &Settings) -> PathBuf {
    output_root(local_root, settings).join("saves")
}

pub fn shared_saves_dir(local_root: &Path, settings: &Settings) -> PathBuf {
    output_root(local_root, settings).join("shared-saves")
}

/// Expands a save-folder pattern for one port. Under Proton the Windows user profile lives inside
/// the port's own prefix, so the profile tokens point there instead of at this PC's profile.
pub fn expand_save_env(port_dir: &Path, raw: &str) -> String {
    if cfg!(target_os = "windows") {
        return expand_env(raw);
    }
    let user = port_dir.join("compatdata/pfx/drive_c/users/steamuser");
    let mut out = raw.trim().replace('\\', "/");
    for (token, folder) in [
        ("%LOCALAPPDATA%", user.join("AppData/Local")),
        ("%APPDATA%", user.join("AppData/Roaming")),
        ("%DOCUMENTS%", user.join("Documents")),
        ("%USERPROFILE%", user.clone()),
    ] {
        out = replace_ignore_case(&out, token, &folder.to_string_lossy());
    }
    let out = expand_env(&out);
    if out.contains('%') {
        port_dir.join("saves").to_string_lossy().into_owned()
    } else {
        out
    }
}

/// A zip entry's path inside the folder it is extracted to. Some Windows tools write `\` between
/// folders; `..`, absolute and drive paths are refused.
pub(crate) fn safe_zip_path(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.starts_with('/') {
        return None;
    }
    let mut path = PathBuf::new();
    for part in name.split('/').filter(|part| !matches!(*part, "" | ".")) {
        if part == ".." || part.contains(':') || part.contains('\0') {
            return None;
        }
        path.push(part);
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

/// Expands `%VARS%` and `~` in a user- or recipe-supplied path.
pub fn expand_env(raw: &str) -> String {
    let mut out = raw.trim().to_owned();
    if let Some(rest) = out.strip_prefix("~/").or_else(|| out.strip_prefix("~\\")) {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        out = format!("{home}/{rest}");
    }
    let xdg_data_home = std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .map(|home| format!("{home}/.local/share"))
                .unwrap_or_default()
        });
    if !xdg_data_home.is_empty() {
        out = out.replace("${XDG_DATA_HOME}", &xdg_data_home);
        out = out.replace("$XDG_DATA_HOME", &xdg_data_home);
    }
    for (key, value) in [
        ("%LOCALAPPDATA%", std::env::var("LOCALAPPDATA").ok()),
        ("%APPDATA%", std::env::var("APPDATA").ok()),
        ("%USERPROFILE%", std::env::var("USERPROFILE").ok()),
        ("%HOME%", std::env::var("HOME").ok()),
        ("%DOCUMENTS%", documents_dir()),
        (
            "%TEMP%",
            std::env::var("TEMP").or_else(|_| std::env::var("TMP")).ok(),
        ),
    ] {
        if let Some(value) = value {
            out = replace_ignore_case(&out, key, &value);
        }
    }
    // Expand any remaining %NAME% from the environment.
    let mut result = String::new();
    let mut rest = out.as_str();
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%')
            && end > 0
            && !after[..end].contains(['/', '\\', ' '])
        {
            let name = &after[..end];
            if let Ok(value) = std::env::var(name) {
                result.push_str(&rest[..start]);
                result.push_str(&value);
                rest = &after[end + 1..];
                continue;
            }
        }
        result.push_str(&rest[..start + 1]);
        rest = after;
    }
    result.push_str(rest);
    result
}

fn replace_ignore_case(text: &str, needle: &str, value: &str) -> String {
    // ASCII-only folding keeps byte offsets identical to `text`, so slicing stays on char boundaries.
    let lower = text.to_ascii_lowercase();
    let needle_lower = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while let Some(found) = lower[index..].find(&needle_lower) {
        let at = index + found;
        out.push_str(&text[index..at]);
        out.push_str(value);
        index = at + needle.len();
    }
    out.push_str(&text[index..]);
    out
}

fn documents_dir() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE")
            .ok()
            .map(|profile| format!("{profile}\\Documents"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME")
            .ok()
            .map(|home| format!("{home}/Documents"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PortPrefs {
    pub active_preset: String,
    pub presets: Vec<Value>,
    pub env: std::collections::BTreeMap<String, String>,
    pub args: String,
    pub shader_exe: String,
    pub shader_args: String,
}

pub fn prefs_path(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    port_dir(local_root, settings, id).join("prefs.json")
}

pub fn load_prefs(local_root: &Path, settings: &Settings, id: &str) -> PortPrefs {
    let path = prefs_path(local_root, settings, id);
    if let Some(value) = read_json(&path)
        && let Ok(prefs) = serde_json::from_value::<PortPrefs>(value)
    {
        return prefs;
    }
    if path.is_file() {
        let _ = fs::rename(&path, path.with_extension("json.bak"));
    }
    PortPrefs::default()
}

pub fn save_prefs(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    prefs: &PortPrefs,
) -> Result<(), ServiceError> {
    let text = serde_json::to_string_pretty(prefs).unwrap_or_else(|_| "{}".to_owned());
    atomic_write(&prefs_path(local_root, settings, id), text.as_bytes())
}

pub fn state_path(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    port_dir(local_root, settings, id).join("state.json")
}

pub fn load_state(local_root: &Path, settings: &Settings, id: &str) -> Value {
    read_json(&state_path(local_root, settings, id)).unwrap_or_else(|| Value::Object(Map::new()))
}

pub fn save_state(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    state: &Value,
) -> Result<(), ServiceError> {
    let text = serde_json::to_string_pretty(state).unwrap_or_else(|_| "{}".to_owned());
    atomic_write(&state_path(local_root, settings, id), text.as_bytes())
}

/// Updates keys in `state.json` while preserving everything else.
pub fn update_state(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    keys: &[(&str, Value)],
) -> Result<Value, ServiceError> {
    // An install, a scan and a running port all write here; none may undo another.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut state = load_state(local_root, settings, id);
    if !state.is_object() {
        state = Value::Object(Map::new());
    }
    let object = state.as_object_mut().expect("object just ensured");
    for (key, value) in keys {
        if value.is_null() {
            object.remove(*key);
        } else {
            object.insert((*key).to_owned(), value.clone());
        }
    }
    save_state(local_root, settings, id, &state)?;
    Ok(state)
}

pub fn load_options(local_root: &Path, settings: &Settings, id: &str) -> Map<String, Value> {
    read_json(&port_dir(local_root, settings, id).join("options.json"))
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

pub fn save_options(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    options: &Map<String, Value>,
) -> Result<(), ServiceError> {
    let text = serde_json::to_string_pretty(options).unwrap_or_else(|_| "{}".to_owned());
    atomic_write(
        &port_dir(local_root, settings, id).join("options.json"),
        text.as_bytes(),
    )
}

/// Looks up the recipe for a port, preferring runners (they carry the shipped recipe).
/// Falls back to the `_generic` recipe (with the id substituted), else a manual recipe.
pub fn recipe_for_id(catalog: &crate::catalog::Catalog, id: &str) -> Option<Recipe> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    if let Some(recipe) = catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
        .map(|runner| runner.recipe.clone())
        .filter(|recipe| !recipe.id.is_empty())
        .or_else(|| {
            catalog
                .recipes
                .iter()
                .find(|recipe| recipe.id.eq_ignore_ascii_case(id))
                .cloned()
        })
    {
        return Some(recipe);
    }
    if let Some(mut generic) = catalog
        .recipes
        .iter()
        .find(|recipe| recipe.id.eq_ignore_ascii_case("_generic"))
        .cloned()
    {
        generic.id = id.to_owned();
        return Some(generic);
    }
    Some(Recipe {
        id: id.to_owned(),
        source: vl_core::recipe::SourceSpec {
            kind: "manual".to_owned(),
            ..Default::default()
        },
        ..Recipe::default()
    })
}

pub fn flag_cache_path(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    port_dir(local_root, settings, id).join("flags.json")
}

pub fn flag_cache_exists(local_root: &Path, settings: &Settings, id: &str) -> bool {
    flag_cache_path(local_root, settings, id).is_file()
}

pub fn load_flag_cache(local_root: &Path, settings: &Settings, id: &str) -> Vec<FlagSpec> {
    read_json(&flag_cache_path(local_root, settings, id))
        .and_then(|value| serde_json::from_value::<Vec<FlagSpec>>(value).ok())
        .unwrap_or_default()
}

pub fn save_flag_cache(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    flags: &[FlagSpec],
) -> Result<(), ServiceError> {
    let text = serde_json::to_string_pretty(flags).unwrap_or_else(|_| "[]".to_owned());
    atomic_write(&flag_cache_path(local_root, settings, id), text.as_bytes())
}

/// Cached/user edits come first so an entry added to flags.json (including an existing key) wins.
pub fn merge_flags(cached: Vec<FlagSpec>, recipe: &[FlagSpec]) -> Vec<FlagSpec> {
    let mut merged = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for flag in cached.into_iter().chain(recipe.iter().cloned()) {
        let key = flag.key.trim().to_ascii_lowercase();
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        merged.push(flag);
    }
    merged
}

pub fn effective_flags(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
) -> Vec<FlagSpec> {
    let mut flags = merge_flags(load_flag_cache(local_root, settings, id), &recipe.flags);
    let save_dir = crate::saves_ops::folder_for(local_root, settings, id, Some(recipe));
    let current_language = crate::saves_ops::current_game_language(&save_dir);
    ensure_game_language(&mut flags, current_language.as_deref());
    if let Some(key) = recipe.extra.get("ownedEnv").and_then(Value::as_str)
        && !flags
            .iter()
            .any(|flag| flag.key.trim().eq_ignore_ascii_case(key))
    {
        flags.push(owned_flag(key));
    }
    flags
}

const GAME_LANGUAGE_CHOICES: [&str; 14] = [
    "en|English",
    "fr|French",
    "de|German",
    "it|Italian",
    "es|Spanish",
    "es-mx|Spanish (Mexico)",
    "pt|Portuguese",
    "pt-br|Portuguese (Brazil)",
    "ru|Russian",
    "pl|Polish",
    "ko|Korean",
    "ja|Japanese",
    "zh-cn|Chinese (Simplified)",
    "zh-tw|Chinese (Traditional)",
];

const GAME_LANGUAGE_DESC: &str = "Language of the game's text and menus. By default it follows the language already set in the game; pick another here to change it, and the launcher writes it into the save profile before each start. Type Other to use another short language code the game knows.";

/// Every port gets the same save-profile game language option. A port that already lists one
/// under its own environment variable keeps that key/choice history but works the same way.
/// Without a saved choice, the default follows the language already in the game's profile.
fn ensure_game_language(flags: &mut Vec<FlagSpec>, current: Option<&str>) {
    let default = current
        .filter(|code| {
            GAME_LANGUAGE_CHOICES.iter().any(|choice| {
                choice
                    .split_once('|')
                    .is_some_and(|(value, _)| value == *code)
            })
        })
        .unwrap_or("en")
        .to_owned();
    let is_language = |flag: &FlagSpec| {
        let key = flag.key.trim().to_ascii_lowercase();
        key == "vl_game_language"
            || key.contains("game_language")
            || flag.label.trim().eq_ignore_ascii_case("Game language")
    };
    let existing: Vec<usize> = flags
        .iter()
        .enumerate()
        .filter(|(_, flag)| is_language(flag))
        .map(|(index, _)| index)
        .collect();
    let choices: Vec<Value> = GAME_LANGUAGE_CHOICES
        .iter()
        .map(|choice| Value::String((*choice).to_owned()))
        .collect();
    if let Some(&first) = existing.first() {
        let mut flag = flags[first].clone();
        for &index in existing.iter().skip(1).rev() {
            flags.remove(index);
        }
        if flag.key.trim().is_empty() {
            flag.key = "VL_GAME_LANGUAGE".to_owned();
        }
        flag.label = "Game language".to_owned();
        flag.desc = GAME_LANGUAGE_DESC.to_owned();
        flag.kind = "Language".to_owned();
        flag.default = Value::String(default.clone());
        flag.value = Value::String(default);
        flag.off_value = Value::Null;
        flag.section = "Language".to_owned();
        flag.extra
            .insert("group".to_owned(), Value::String("In the game".to_owned()));
        flag.extra
            .insert("choices".to_owned(), Value::Array(choices));
        flags[first] = flag;
    } else {
        flags.push(FlagSpec {
            key: "VL_GAME_LANGUAGE".to_owned(),
            label: "Game language".to_owned(),
            desc: GAME_LANGUAGE_DESC.to_owned(),
            kind: "Language".to_owned(),
            default: Value::String(default.clone()),
            value: Value::String(default),
            section: "Language".to_owned(),
            extra: Map::from_iter([
                ("group".to_owned(), Value::String("In the game".to_owned())),
                ("choices".to_owned(), Value::Array(choices)),
            ]),
            ..FlagSpec::default()
        });
    }
}

/// "Editions you own" for a port that can be told but does not list the option itself.
fn owned_flag(key: &str) -> FlagSpec {
    FlagSpec {
        key: key.to_owned(),
        label: "Editions you own".to_owned(),
        desc: "Tells the game which bought extras this copy has. Pick only what you own."
            .to_owned(),
        kind: "Env".to_owned(),
        value: Value::String("9PN4LLBR8RCH".to_owned()),
        section: "In the game".to_owned(),
        extra: serde_json::Map::from_iter([
            ("group".to_owned(), "In the game".into()),
            (
                "choices".to_owned(),
                serde_json::json!([
                    "9PN4LLBR8RCH|Ultimate Edition",
                    "9PLVSSH8849X|Vice City Pack",
                    "9PN4LLBR8RCH,9PLVSSH8849X|Both"
                ]),
            ),
        ]),
        ..FlagSpec::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_round_trips() {
        let raw = "2026-12-20T12:34:56.789Z";
        let parsed = parse_iso_unix(raw).unwrap();
        assert_eq!(iso_seconds(parsed), "2026-12-20T12:34:56");
        assert!(parse_iso_unix("2026-12-20T12:34:56").is_some());
    }

    #[test]
    fn expand_env_replaces_known_and_unknown_tokens() {
        let temp = std::env::var("TEMP").unwrap_or_default();
        assert!(expand_env("%TEMP%/x").starts_with(&temp.replace('/', "\\")) || temp.is_empty());
        assert_eq!(expand_env("%VL_NO_SUCH_VAR%/x"), "%VL_NO_SUCH_VAR%/x");
        let expected_root = std::env::var("XDG_DATA_HOME")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "{}/.local/share",
                    std::env::var("HOME")
                        .or_else(|_| std::env::var("USERPROFILE"))
                        .unwrap_or_default()
                )
            })
            .replace('\\', "/");
        assert_eq!(
            expand_env("$XDG_DATA_HOME/PengVIn/saves").replace('\\', "/"),
            format!("{expected_root}/PengVIn/saves")
        );
        assert_eq!(
            expand_env("${XDG_DATA_HOME}/x").replace('\\', "/"),
            format!("{expected_root}/x")
        );
    }

    #[test]
    fn iso_offsets_are_applied() {
        let utc = parse_iso_unix("2026-12-24T00:30:00Z").unwrap();
        assert_eq!(parse_iso_unix("2026-12-24T10:30:00+10:00"), Some(utc));
        assert_eq!(
            parse_iso_unix("2026-12-23T18:30:00.1234567-06:00"),
            Some(utc)
        );
        assert_eq!(parse_iso_unix("2026-12-24T00:30:00"), Some(utc));
        assert_eq!(iso_offset_seconds("2026-12-24T00:30:00"), None);
    }

    #[test]
    fn zip_paths_accept_backslashes_and_refuse_escapes() {
        assert_eq!(
            safe_zip_path("mods\\a.dll"),
            Some(PathBuf::from("mods").join("a.dll"))
        );
        for bad in ["../a", "a/../../b", "/etc/x", "C:\\x", "..\\x", ""] {
            assert_eq!(safe_zip_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn corrupt_settings_recover_from_backup_and_keep_broken_copy() {
        let root = std::env::temp_dir().join(format!(
            "vl-store-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|span| span.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("settings.json"), "{not json").unwrap();
        fs::write(root.join("settings.json.bak"), r#"{"theme":"nord"}"#).unwrap();
        let settings = load_settings(&root);
        assert_eq!(settings.theme(), "nord");
        assert!(root.join("settings.json.broken").is_file());
        assert!(!root.join("settings.json").exists());
        save_settings(&root, &settings).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("settings.json.bak")).unwrap(),
            r#"{"theme":"nord"}"#
        );
        // With both damaged the settings start over, and the damaged file is still kept.
        fs::write(root.join("settings.json"), "{half").unwrap();
        fs::write(root.join("settings.json.bak"), "").unwrap();
        load_settings(&root);
        assert_eq!(
            fs::read_to_string(root.join("settings.json.broken")).unwrap(),
            "{half"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn recipe_lookup_falls_back_to_generic_and_manual() {
        let generic = Recipe {
            id: "_generic".to_owned(),
            ..Recipe::default()
        };
        let catalog = crate::catalog::Catalog {
            recipes: vec![generic],
            runners: Vec::new(),
        };
        let fallback = recipe_for_id(&catalog, "unknown-port").unwrap();
        assert_eq!(fallback.id, "unknown-port");
        let empty = crate::catalog::Catalog::default();
        let manual = recipe_for_id(&empty, "other").unwrap();
        assert_eq!(manual.source.kind, "manual");
        assert!(recipe_for_id(&empty, " ").is_none());
    }

    #[test]
    fn effective_flags_put_cached_entries_first_and_override_recipe() {
        let root = std::env::temp_dir().join(format!(
            "vl-store-flags-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|span| span.as_nanos())
                .unwrap_or(0)
        ));
        let settings = Settings::empty();
        let cached = FlagSpec {
            key: "LARP_A".to_owned(),
            label: "Cached".to_owned(),
            ..Default::default()
        };
        save_flag_cache(&root, &settings, "demo", &[cached]).unwrap();
        assert!(flag_cache_exists(&root, &settings, "demo"));
        assert_eq!(load_flag_cache(&root, &settings, "demo").len(), 1);
        let recipe_a = FlagSpec {
            key: "larp_a".to_owned(),
            label: "Recipe".to_owned(),
            ..Default::default()
        };
        let recipe_b = FlagSpec {
            key: "--extra".to_owned(),
            label: "Extra".to_owned(),
            ..Default::default()
        };
        let recipe = Recipe {
            flags: vec![recipe_a, recipe_b],
            ..Recipe::default()
        };
        let merged = effective_flags(&root, &settings, "demo", &recipe);
        let mut owns = recipe.clone();
        owns.extra
            .insert("ownedEnv".to_owned(), "DEMO_OWNED".into());
        let with_editions = effective_flags(&root, &settings, "demo", &owns);
        assert_eq!(with_editions.len(), merged.len() + 1);
        let editions = with_editions.last().unwrap();
        assert_eq!(
            crate::option_groups::group_of(editions),
            crate::option_groups::Group::Game
        );
        assert_eq!(
            crate::option_menu::choices_for(editions).map(|choices| choices.len()),
            Some(3)
        );
        owns.flags.push(owned_flag("DEMO_OWNED"));
        assert_eq!(
            effective_flags(&root, &settings, "demo", &owns).len(),
            with_editions.len()
        );
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].label, "Cached");
        assert_eq!(merged[1].key, "--extra");
        assert_eq!(merged[2].key, "VL_GAME_LANGUAGE");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_port_gets_the_same_game_language_option() {
        let root = std::env::temp_dir().join(format!(
            "vl-store-language-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|span| span.as_nanos())
                .unwrap_or(0)
        ));
        let settings = Settings::empty();
        let plain = Recipe {
            flags: vec![FlagSpec {
                key: "LARP_LANGUAGE".to_owned(),
                label: "Interface language".to_owned(),
                kind: "Env".to_owned(),
                value: Value::String("auto".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let flags = effective_flags(&root, &settings, "plain", &plain);
        let language = flags
            .iter()
            .find(|flag| flag.key == "VL_GAME_LANGUAGE")
            .expect("every port gets Game language");
        assert_eq!(language.label, "Game language");
        assert_eq!(language.kind, "Language");
        assert_eq!(language.default, Value::String("en".to_owned()));
        assert_eq!(
            crate::option_menu::choices_for(language).map(|choices| choices.len()),
            Some(14)
        );
        assert_eq!(
            crate::option_groups::group_of(language),
            crate::option_groups::Group::Game
        );
        assert!(flags.iter().any(|flag| flag.key == "LARP_LANGUAGE"));

        let existing = Recipe {
            flags: vec![
                FlagSpec {
                    key: "LARP_GAME_LANGUAGE".to_owned(),
                    label: "Game language".to_owned(),
                    kind: "Env".to_owned(),
                    default: Value::String(String::new()),
                    ..Default::default()
                },
                FlagSpec {
                    key: "LARP_LANGUAGE".to_owned(),
                    label: "Interface language".to_owned(),
                    kind: "Env".to_owned(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let flags = effective_flags(&root, &settings, "existing", &existing);
        let language: Vec<&FlagSpec> = flags
            .iter()
            .filter(|flag| flag.label == "Game language")
            .collect();
        assert_eq!(language.len(), 1);
        assert_eq!(language[0].key, "LARP_GAME_LANGUAGE");
        assert_eq!(language[0].kind, "Language");
        assert_eq!(language[0].default, Value::String("en".to_owned()));

        let mut followed = Vec::new();
        ensure_game_language(&mut followed, Some("fr"));
        assert_eq!(followed[0].default, Value::String("fr".to_owned()));
        assert_eq!(followed[0].value, Value::String("fr".to_owned()));
        let mut unsupported = Vec::new();
        ensure_game_language(&mut unsupported, Some("xx"));
        assert_eq!(unsupported[0].default, Value::String("en".to_owned()));
        let _ = fs::remove_dir_all(root);
    }
}
