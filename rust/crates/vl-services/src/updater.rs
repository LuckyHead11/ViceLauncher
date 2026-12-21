//! Launcher self-update and per-port release/update checks (`UpdateChecker.cs`, `AppUpdater.cs`).

use crate::catalog::Catalog;
use crate::net;
use crate::progress::Reporter;
use crate::store;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use vl_core::recipe::{Recipe, SourceSpec};
use vl_core::settings::Settings;

/// The launcher's own repository, the same constant `AppUpdater.Repo` uses.
pub const APP_REPO: &str = "LuckyHead11/ViceLauncher";

#[derive(Debug, Clone, Default)]
pub struct AppUpdateInfo {
    pub available: bool,
    pub version: String,
    pub name: String,
    pub notes: String,
    pub page_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub size: u64,
    /// GitHub release asset `digest`, e.g. `sha256:<hex>`.
    pub digest: Option<String>,
}

/// One file carried by a release, for the release/asset picker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateAssetInfo {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PortUpdateInfo {
    pub latest: String,
    pub latest_name: String,
    pub published: String,
    pub update_available: bool,
    pub notes: String,
    pub url: String,
    pub releases: Vec<PortReleaseInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct PortReleaseInfo {
    pub tag: String,
    pub name: String,
    pub prerelease: bool,
    pub published: String,
    pub notes: String,
    pub url: String,
    pub assets: Vec<UpdateAssetInfo>,
}

#[derive(Debug, Clone, Default)]
struct AssetChoice {
    name: String,
    url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Debug, Clone)]
struct ReleaseItem {
    info: PortReleaseInfo,
    assets: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct EffectiveSource {
    kind: String,
    asset: String,
    tag: String,
}

/// Short status line for a failed update check (`GitHubApi.UnavailableMessage`).
pub fn unavailable_message(error: &str) -> String {
    if net::is_rate_limit_error(error) {
        format!("Could not check · {error}")
    } else {
        format!("Could not check just now · {error}")
    }
}

pub fn check_app_update(settings: &Settings) -> Result<AppUpdateInfo, String> {
    let url = format!("https://api.github.com/repos/{APP_REPO}/releases/latest");
    let root = match net::get_json(&url, Some(settings)) {
        Ok(value) => value,
        // GitHub answers 404 when a repository has no published release yet.
        Err(error) if error.contains("HTTP 404") => return Ok(AppUpdateInfo::default()),
        Err(error) => return Err(error),
    };
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if tag.is_empty() {
        return Ok(AppUpdateInfo::default());
    }
    let assets = parse_app_assets(&root);
    let in_appimage = std::env::var_os("APPIMAGE").is_some_and(|value| !value.is_empty());
    let Some(picked) = select_app_asset(&assets, cfg!(target_os = "linux"), in_appimage) else {
        return Ok(AppUpdateInfo::default());
    };
    let name = root
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let notes = root
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let page_url = root
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://github.com/{APP_REPO}/releases"));
    let available = version_newer(&tag, env!("CARGO_PKG_VERSION"));
    Ok(AppUpdateInfo {
        available,
        version: tag,
        name,
        notes,
        page_url,
        asset_name: picked.name,
        asset_url: picked.url,
        size: picked.size,
        digest: picked.digest,
    })
}

pub fn download_app_update(
    info: &AppUpdateInfo,
    target: &Path,
    settings: &Settings,
    progress: &Reporter,
) -> Result<PathBuf, String> {
    if info.asset_url.trim().is_empty() {
        return Err("no installer asset to download".to_owned());
    }
    let dest = if target.is_dir() {
        let name = info.asset_name.trim();
        if name.is_empty() {
            return Err("no installer file name for the target folder".to_owned());
        }
        target.join(name)
    } else {
        target.to_path_buf()
    };
    let label = if info.version.trim().is_empty() {
        info.asset_name.trim().to_owned()
    } else {
        format!("ViceLauncher {}", info.version.trim())
    };
    progress.progress(Some(0.0), "Starting the download…");
    let expected = info.size;
    let mut last_percent = -1_i64;
    let result = net::download_to_resume(
        &info.asset_url,
        &dest,
        Some(settings),
        &mut |done, total| {
            let total = total.or((expected > 0).then_some(expected));
            let percent = total
                .filter(|value| *value > 0)
                .map(|value| (done as f64 * 100.0 / value as f64).min(100.0));
            match percent {
                Some(value) => {
                    let whole = value.round() as i64;
                    if whole != last_percent {
                        last_percent = whole;
                        progress
                            .progress(Some(value), format!("Downloading {label} — {value:.0}%"));
                    }
                }
                None => progress.progress(None, format!("Downloading {label} — {done} bytes")),
            }
        },
    );
    if let Err(error) = result {
        let _ = fs::remove_file(&dest);
        return Err(error);
    }
    if expected > 0 {
        let length = fs::metadata(&dest)
            .map_err(|error| format!("{}: {error}", dest.display()))?
            .len();
        if length != expected {
            let _ = fs::remove_file(&dest);
            return Err("The download was incomplete.".to_owned());
        }
    }
    if let Some(digest) = info.digest.as_deref()
        && let Err(error) = verify_digest(&dest, digest)
    {
        let _ = fs::remove_file(&dest);
        return Err(error);
    }
    progress.progress(Some(100.0), format!("Downloaded {label}"));
    Ok(dest)
}

/// Lower-case hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let mut out = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

/// Verifies a file against a GitHub asset digest (`sha256:<hex>`). Other algorithms are not
/// published by GitHub yet, so they pass through unchecked.
pub fn verify_digest(path: &Path, digest: &str) -> Result<(), String> {
    let digest = digest.trim();
    let lower = digest.to_ascii_lowercase();
    let Some(hex) = lower.strip_prefix("sha256:") else {
        return Ok(());
    };
    verify_sha256_file(path, hex)
}

/// Verifies a file's SHA-256 against a 64-character hex digest.
pub fn verify_sha256_file(path: &Path, expected_hex: &str) -> Result<(), String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.is_empty() {
        return Ok(());
    }
    let actual = sha256_file(path)?;
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "{} did not match its SHA-256 digest (expected {expected}, got {actual})",
            path.display()
        ))
    }
}

/// True when a periodic check whose last run is stored in `key` (ISO time or unix seconds)
/// is due. The interval comes from `minutes_key` in settings, or `default_minutes`.
pub fn interval_due(
    settings: &Settings,
    now_unix: i64,
    key: &str,
    minutes_key: &str,
    default_minutes: i64,
) -> bool {
    let minutes = settings
        .raw(minutes_key)
        .and_then(|value| match value {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        })
        .filter(|minutes| minutes.is_finite() && *minutes > 0.0)
        .map(|minutes| minutes as i64)
        .unwrap_or(default_minutes);
    if minutes <= 0 {
        return true;
    }
    let Some(last) = settings.string(key).and_then(|raw| {
        let raw = raw.trim();
        raw.parse::<i64>()
            .ok()
            .or_else(|| store::parse_iso_unix(raw))
    }) else {
        return true;
    };
    now_unix < last || now_unix.saturating_sub(last) >= minutes.saturating_mul(60)
}

pub fn apply_and_restart(setup_path: &Path) -> Result<String, String> {
    if !setup_path.is_file() {
        return Err(format!("installer not found: {}", setup_path.display()));
    }
    let setup = std::path::absolute(setup_path).unwrap_or_else(|_| setup_path.to_path_buf());
    apply_platform(&setup)
}

#[cfg(target_os = "windows")]
fn apply_platform(setup: &Path) -> Result<String, String> {
    use std::os::windows::process::CommandExt;

    let local = std::env::var("LOCALAPPDATA")
        .map_err(|_| "could not find the local app data folder".to_owned())?;
    let exe = Path::new(&local)
        .join("Programs")
        .join("ViceLauncher")
        .join("ViceLauncher.exe");
    let folder = setup
        .parent()
        .ok_or_else(|| "the installer has no folder".to_owned())?;
    let script = folder.join("apply-update.cmd");
    let body = [
        "@echo off".to_owned(),
        "timeout /t 2 /nobreak >nul".to_owned(),
        format!(
            "start /wait \"\" \"{}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS",
            setup.display()
        ),
        format!("start \"\" \"{}\"", exe.display()),
        // The setup is ~50 MB; do not leave it in %TEMP% after a successful update.
        "timeout /t 20 /nobreak >nul".to_owned(),
        format!("del /q \"{}\" 2>nul", setup.display()),
    ]
    .join("\r\n")
        + "\r\n";
    fs::write(&script, body).map_err(|error| format!("{}: {error}", script.display()))?;
    std::process::Command::new("cmd.exe")
        .arg("/c")
        .arg(&script)
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|error| format!("could not start the updater: {error}"))?;
    Ok("Updating ViceLauncher and restarting…".to_owned())
}

#[cfg(target_os = "linux")]
fn apply_platform(setup: &Path) -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;

    let target = std::env::var("APPIMAGE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            "this build cannot update itself; download the new release from the page".to_owned()
        })?;
    let target = PathBuf::from(target);
    let name = setup
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if !name.to_ascii_lowercase().ends_with(".appimage") {
        return Err("the update file is not an AppImage".to_owned());
    }
    let folder = target
        .parent()
        .ok_or_else(|| "the AppImage has no folder".to_owned())?;
    let temp = folder.join(format!(
        ".vicelauncher-update-{}.AppImage",
        std::process::id()
    ));
    fs::copy(setup, &temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("{}: {error}", temp.display()))?;
    if let Err(error) = fs::rename(&temp, &target) {
        let _ = fs::remove_file(&temp);
        return Err(format!("{}: {error}", target.display()));
    }
    Ok("Update installed; it takes effect the next time you open ViceLauncher".to_owned())
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn apply_platform(_setup: &Path) -> Result<String, String> {
    Err("updating is not supported on this system".to_owned())
}

fn resolve_port_repo(
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
) -> Result<(Recipe, String), String> {
    let id = port_id.trim();
    let recipe =
        store::recipe_for_id(catalog, id).ok_or_else(|| format!("no recipe for port {id}"))?;
    let mut repo = recipe.repo.trim().to_owned();
    if repo.is_empty() {
        repo = catalog
            .runners
            .iter()
            .find(|runner| runner.id.eq_ignore_ascii_case(id))
            .map(|runner| runner.repo.trim().to_owned())
            .unwrap_or_default();
    }
    if let Some(chosen) = repo_override(settings, id) {
        repo = chosen;
    }
    Ok((recipe, repo))
}

/// Every release a release-based port offers, with its assets, for a version/asset picker.
pub fn releases_for_port(
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
) -> Result<Vec<PortReleaseInfo>, String> {
    let (recipe, repo) = resolve_port_repo(settings, catalog, port_id)?;
    let source = effective_source(&recipe, cfg!(target_os = "linux"));
    if !source.kind.eq_ignore_ascii_case("release") || repo.is_empty() {
        return Ok(Vec::new());
    }
    let api = api_url(&repo);
    if api.is_empty() {
        return Ok(Vec::new());
    }
    let json = net::get_json(&api, Some(settings))?;
    Ok(parse_releases_value(&json)
        .into_iter()
        .map(|item| item.info)
        .collect())
}

pub fn check_port_update(
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    installed_ref: &str,
) -> Result<PortUpdateInfo, String> {
    let (recipe, repo) = resolve_port_repo(settings, catalog, port_id)?;
    let source = effective_source(&recipe, cfg!(target_os = "linux"));
    let kind = source.kind.to_ascii_lowercase();
    let installed = installed_ref.trim();
    let fallback = PortUpdateInfo {
        url: web_url(&recipe, &repo),
        ..Default::default()
    };
    if kind == "url" || repo.is_empty() {
        return Ok(fallback);
    }
    if kind == "release" {
        let api = api_url(&repo);
        if api.is_empty() {
            return Ok(PortUpdateInfo {
                url: release_page_url(&repo),
                ..Default::default()
            });
        }
        let json = net::get_json(&api, Some(settings))?;
        let releases = parse_releases_value(&json);
        let chosen = if source.tag.is_empty() {
            pick_release(&releases, &source.asset, "")
        } else {
            channel_release(&releases, &source.tag, &source.asset)
        };
        let all: Vec<PortReleaseInfo> = releases.iter().map(|item| item.info.clone()).collect();
        let Some(hit) = chosen else {
            return Ok(PortUpdateInfo {
                url: release_page_url(&repo),
                releases: all,
                ..Default::default()
            });
        };
        let latest = hit.info.tag.clone();
        let update_available = if installed.is_empty() {
            true
        } else {
            !same_release_tag(&latest, installed)
        };
        let url = if hit.info.url.trim().is_empty() {
            release_page_url(&repo)
        } else {
            hit.info.url.clone()
        };
        return Ok(PortUpdateInfo {
            latest,
            latest_name: hit.info.name.clone(),
            published: hit.info.published.clone(),
            update_available,
            notes: hit.info.notes.clone(),
            url,
            releases: all,
        });
    }
    if kind == "git" || kind.is_empty() {
        let Some((host, owner, name)) = try_parts(&repo) else {
            return Ok(fallback);
        };
        if host != "github.com" && host != "www.github.com" {
            return Ok(fallback);
        }
        let branch = if recipe.branch.trim().is_empty() {
            "main"
        } else {
            recipe.branch.trim()
        };
        let api = format!("https://api.github.com/repos/{owner}/{name}/commits/{branch}");
        let json = net::get_json(&api, Some(settings))?;
        let sha = json
            .get("sha")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if sha.is_empty() {
            return Ok(fallback);
        }
        let commit = json.get("commit");
        let published = commit
            .and_then(|value| value.get("committer"))
            .and_then(|value| value.get("date"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let message = commit
            .and_then(|value| value.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let latest_name = message.lines().next().unwrap_or("").trim().to_owned();
        let update_available = !installed.is_empty() && !same_commit(&sha, installed);
        return Ok(PortUpdateInfo {
            latest: sha,
            latest_name,
            published,
            update_available,
            notes: message.to_owned(),
            url: format!("https://github.com/{owner}/{name}/commits/{branch}"),
            releases: Vec::new(),
        });
    }
    Ok(fallback)
}

/// Stores or clears a per-port pinned release tag in settings.json.
pub fn set_port_version(
    local_root: &Path,
    port_id: &str,
    tag: Option<&str>,
) -> Result<Settings, String> {
    update_port_map(local_root, "portVersions", port_id, tag)
}

/// Stores or clears a per-port preferred asset file name in settings.json.
pub fn set_port_asset(
    local_root: &Path,
    port_id: &str,
    asset: Option<&str>,
) -> Result<Settings, String> {
    update_port_map(local_root, "portAssets", port_id, asset)
}

fn update_port_map(
    local_root: &Path,
    map_key: &str,
    port_id: &str,
    value: Option<&str>,
) -> Result<Settings, String> {
    let id = port_id.trim();
    if id.is_empty() {
        return Err("port id is empty".to_owned());
    }
    let mut settings = store::load_settings(local_root);
    let existing = settings.raw(map_key).and_then(Value::as_object).cloned();
    let mut map: Map<String, Value> = existing.clone().unwrap_or_default();
    let existing_key = map.keys().find(|key| key.eq_ignore_ascii_case(id)).cloned();
    let cleaned = value.map(str::trim).filter(|text| !text.is_empty());
    match cleaned {
        Some(text) => {
            if let Some(key) = existing_key
                && key != id
            {
                map.remove(&key);
            }
            map.insert(id.to_owned(), Value::String(text.to_owned()));
        }
        None => {
            if let Some(key) = existing_key {
                map.remove(&key);
            }
        }
    }
    if existing.is_none() && cleaned.is_none() {
        return Ok(settings);
    }
    settings.set(map_key, Value::Object(map));
    store::save_settings(local_root, &settings).map_err(|error| error.to_string())?;
    Ok(settings)
}

fn parse_app_assets(root: &Value) -> Vec<AssetChoice> {
    let Some(items) = root.get("assets").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("name").and_then(Value::as_str)?.trim();
            let url = item
                .get("browser_download_url")
                .and_then(Value::as_str)?
                .trim();
            if name.is_empty() || url.is_empty() {
                return None;
            }
            let size = item.get("size").and_then(Value::as_u64).unwrap_or(0);
            let digest = asset_digest(item);
            Some(AssetChoice {
                name: name.to_owned(),
                url: url.to_owned(),
                size,
                digest,
            })
        })
        .collect()
}

fn asset_digest(item: &Value) -> Option<String> {
    item.get("digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|digest| !digest.is_empty())
        .map(str::to_owned)
}

fn select_app_asset(assets: &[AssetChoice], linux: bool, in_appimage: bool) -> Option<AssetChoice> {
    if !linux {
        if let Some(hit) = assets.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(".exe") && lower.contains("setup")
        }) {
            return Some(hit.clone());
        }
        return assets
            .iter()
            .find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
            .cloned();
    }
    let preferred: &[&str] = if in_appimage {
        &[".appimage", ".tar.gz", ".zip"]
    } else {
        &[".tar.gz", ".appimage", ".zip"]
    };
    for extension in preferred {
        if let Some(hit) = assets.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(extension) && lower.contains("linux")
        }) {
            return Some(hit.clone());
        }
    }
    assets.first().cloned()
}

/// Numeric version components (`v1.5.2` -> `[1, 5, 2]`), matching the Linux client's parser.
fn version_parts(raw: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in raw.trim().trim_start_matches(['v', 'V']).chars() {
        if ch.is_ascii_digit() {
            current.push(ch);
        } else if !current.is_empty() {
            out.push(current.parse().unwrap_or(0));
            current.clear();
            if out.len() == 4 {
                break;
            }
        }
    }
    if out.len() < 4 && !current.is_empty() {
        out.push(current.parse().unwrap_or(0));
    }
    out.truncate(4);
    if out.is_empty() {
        out.push(0);
    }
    out
}

/// True when `candidate` is a newer dotted version than `current`.
pub fn version_newer(candidate: &str, current: &str) -> bool {
    let left = version_parts(candidate);
    let right = version_parts(current);
    let count = left.len().max(right.len());
    for index in 0..count {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

/// Release tags compare without a leading `v` and case-insensitively.
pub fn normalize_tag(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['v', 'V'])
        .to_ascii_lowercase()
}

fn same_release_tag(left: &str, right: &str) -> bool {
    let left = normalize_tag(left);
    let right = normalize_tag(right);
    !left.is_empty() && left == right
}

fn same_commit(left: &str, right: &str) -> bool {
    let left = left.trim().to_ascii_lowercase();
    let right = right.trim().to_ascii_lowercase();
    !left.is_empty() && !right.is_empty() && (left.starts_with(&right) || right.starts_with(&left))
}

fn source_tag(spec: &SourceSpec) -> &str {
    spec.extra
        .get("tag")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
}

/// On Linux a recipe that ships its own Linux package swaps in `sourceLinux`.
fn effective_source(recipe: &Recipe, linux: bool) -> EffectiveSource {
    let mut out = EffectiveSource {
        kind: recipe.source.kind.trim().to_owned(),
        asset: recipe.source.asset.trim().to_owned(),
        tag: source_tag(&recipe.source).to_owned(),
    };
    if linux && let Some(Value::Object(extra)) = recipe.extra.get("sourceLinux") {
        let pick = |key: &str| {
            extra
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        if let Some(kind) = pick("type") {
            out.kind = kind.to_owned();
        }
        if let Some(asset) = pick("asset") {
            out.asset = asset.to_owned();
        }
        if let Some(tag) = pick("tag") {
            out.tag = tag.to_owned();
        }
    }
    if out.asset.is_empty() {
        out.asset = "*".to_owned();
    }
    out
}

fn parse_releases_value(root: &Value) -> Vec<ReleaseItem> {
    let Some(items) = root.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(object) = item.as_object() else {
            continue;
        };
        if object
            .get("draft")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let tag = object
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if tag.is_empty() {
            continue;
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(tag.as_str())
            .to_owned();
        let prerelease = object
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let published = object
            .get("published_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let notes = object
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let url = object
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let mut assets = Vec::new();
        let mut asset_info = Vec::new();
        if let Some(list) = object.get("assets").and_then(Value::as_array) {
            for asset in list {
                let (asset_name, asset_url, asset_size) = match asset {
                    Value::String(text) => (Some(text.as_str()), "", 0),
                    Value::Object(map) => (
                        map.get("name").and_then(Value::as_str),
                        map.get("browser_download_url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim(),
                        map.get("size").and_then(Value::as_u64).unwrap_or(0),
                    ),
                    _ => (None, "", 0),
                };
                if let Some(asset_name) = asset_name.map(str::trim)
                    && !asset_name.is_empty()
                {
                    assets.push(asset_name.to_owned());
                    asset_info.push(UpdateAssetInfo {
                        name: asset_name.to_owned(),
                        url: asset_url.to_owned(),
                        size: asset_size,
                        digest: asset_digest(asset),
                    });
                }
            }
        }
        out.push(ReleaseItem {
            info: PortReleaseInfo {
                tag,
                name,
                prerelease,
                published,
                notes,
                url,
                assets: asset_info,
            },
            assets,
        });
    }
    out
}

fn is_zip(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

fn single_zip(assets: &[String]) -> bool {
    assets.iter().filter(|name| is_zip(name)).count() == 1
}

/// The newest release on a recipe's channel that carries a file it can install.
fn channel_release<'a>(
    releases: &'a [ReleaseItem],
    tag_glob: &str,
    asset_glob: &str,
) -> Option<&'a ReleaseItem> {
    releases
        .iter()
        .find(|item| {
            glob_match(&item.info.tag, tag_glob)
                && item.assets.iter().any(|name| glob_match(name, asset_glob))
        })
        .or_else(|| {
            releases
                .iter()
                .find(|item| glob_match(&item.info.tag, tag_glob) && single_zip(&item.assets))
        })
}

/// The newest stable release that carries a file the recipe can install.
fn pick_release<'a>(
    releases: &'a [ReleaseItem],
    asset_glob: &str,
    channel: &str,
) -> Option<&'a ReleaseItem> {
    let mut carrying: Vec<&ReleaseItem> = releases
        .iter()
        .filter(|item| item.assets.iter().any(|name| glob_match(name, asset_glob)))
        .collect();
    if carrying.is_empty() {
        carrying = releases
            .iter()
            .filter(|item| single_zip(&item.assets))
            .collect();
    }
    let channel = channel.trim();
    if !channel.is_empty() {
        return carrying
            .into_iter()
            .find(|item| glob_match(&item.info.tag, channel));
    }
    carrying
        .iter()
        .copied()
        .find(|item| !item.info.prerelease)
        .or_else(|| carrying.first().copied())
}

/// `owner/name` or `host/owner/name` split into host, owner and name.
fn try_parts(repo: &str) -> Option<(String, String, String)> {
    let text = repo.trim();
    if text.is_empty() {
        return None;
    }
    let text = match text.find("://") {
        Some(at) => &text[at + 3..],
        None => text,
    };
    let text = text.trim_end_matches('/');
    let parts: Vec<&str> = text.split('/').collect();
    let (host, owner, name) = match parts.len() {
        2 => ("github.com".to_owned(), parts[0], parts[1]),
        count if count >= 3 => (parts[0].to_ascii_lowercase(), parts[1], parts[2]),
        _ => return None,
    };
    let name = strip_git_suffix(name);
    if host.is_empty() || owner.is_empty() || name.is_empty() {
        return None;
    }
    Some((host, owner.to_owned(), name.to_owned()))
}

fn is_gitea(repo: &str) -> bool {
    try_parts(repo).is_some_and(|(host, _, _)| {
        host.eq_ignore_ascii_case("git.gtahub.st")
            || host.eq_ignore_ascii_case("git.larpcity.xyz")
            || host.eq_ignore_ascii_case("codeberg.org")
    })
}

fn api_url(repo: &str) -> String {
    let Some((host, owner, name)) = try_parts(repo) else {
        return String::new();
    };
    if is_gitea(repo) {
        format!("https://{host}/api/v1/repos/{owner}/{name}/releases?limit=50")
    } else {
        format!("https://api.github.com/repos/{owner}/{name}/releases?per_page=40")
    }
}

fn strip_git_suffix(text: &str) -> &str {
    if text.len() >= 4 && text.as_bytes()[text.len() - 4..].eq_ignore_ascii_case(b".git") {
        &text[..text.len() - 4]
    } else {
        text
    }
}

fn release_page_url(repo: &str) -> String {
    let trimmed = repo.trim().trim_end_matches('/');
    let trimmed = strip_git_suffix(trimmed);
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains("://") {
        return format!("{trimmed}/releases");
    }
    if trimmed.split('/').count() >= 3 {
        format!("https://{trimmed}/releases")
    } else {
        format!("https://github.com/{trimmed}/releases")
    }
}

fn web_url(recipe: &Recipe, repo: &str) -> String {
    let homepage = recipe.homepage.trim();
    if !homepage.is_empty() {
        return homepage.to_owned();
    }
    let trimmed = repo.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    let base = if trimmed.contains("://") {
        trimmed.to_owned()
    } else if trimmed.split('/').count() >= 3
        && trimmed
            .split('/')
            .next()
            .is_some_and(|first| first.contains('.'))
    {
        format!("https://{trimmed}")
    } else {
        format!("https://github.com/{trimmed}")
    };
    strip_git_suffix(&base).to_owned()
}

fn repo_override(settings: &Settings, port_id: &str) -> Option<String> {
    let id = port_id.trim();
    let map = settings.raw("repoOverrides")?.as_object()?;
    map.iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(id))
        .and_then(|(_, value)| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Case-insensitive glob with `*`, `**` and `?`, matching a full path or its file name.
pub fn glob_match(rel_path: &str, pattern: &str) -> bool {
    let rel = rel_path.replace('\\', "/");
    let pat = pattern.replace('\\', "/");
    if let Some(prefix) = pat.strip_suffix("/**") {
        let start = format!("{}/", prefix.to_ascii_lowercase());
        return rel.to_ascii_lowercase().starts_with(&start);
    }
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    wildcard_match(&rel, &pat) || wildcard_match(name, &pat)
}

enum GlobToken {
    Any,
    AnyDir,
    One,
    Lit(char),
}

fn wildcard_match(text: &str, pattern: &str) -> bool {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let pattern: Vec<char> = pattern.chars().flat_map(char::to_lowercase).collect();
    let mut tokens = Vec::new();
    let mut chars = pattern.into_iter().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '*' => {
                if chars.peek() == Some(&'*') {
                    while chars.peek() == Some(&'*') {
                        chars.next();
                    }
                    tokens.push(GlobToken::Any);
                } else {
                    tokens.push(GlobToken::AnyDir);
                }
            }
            '?' => tokens.push(GlobToken::One),
            other => tokens.push(GlobToken::Lit(other)),
        }
    }
    let mut dp = vec![vec![false; tokens.len() + 1]; text.len() + 1];
    dp[0][0] = true;
    for (j, token) in tokens.iter().enumerate() {
        if matches!(token, GlobToken::Any | GlobToken::AnyDir) {
            dp[0][j + 1] = dp[0][j];
        }
    }
    for (i, ch) in text.iter().enumerate() {
        for (j, token) in tokens.iter().enumerate() {
            dp[i + 1][j + 1] = match token {
                GlobToken::Any => dp[i + 1][j] || dp[i][j + 1],
                GlobToken::AnyDir => dp[i + 1][j] || (dp[i][j + 1] && *ch != '/'),
                GlobToken::One => dp[i][j],
                GlobToken::Lit(lit) => dp[i][j] && ch == lit,
            };
        }
    }
    dp[text.len()][tokens.len()]
}

/// Relative time text like the Windows client: `5 min ago`, `2 h ago`, `3 d ago`, `20 Dec`.
pub fn relative_date(raw: &str) -> String {
    let Some(when) = store::parse_iso_unix(raw) else {
        return String::new();
    };
    relative_from_unix(when, store::now_unix())
}

fn relative_from_unix(when: i64, now: i64) -> String {
    let span = now - when;
    if span < 3600 {
        return format!("{} min ago", (span / 60).max(1));
    }
    if span < 86_400 {
        return format!("{} h ago", span / 3600);
    }
    if span < 7 * 86_400 {
        return format!("{} d ago", span / 86_400);
    }
    // shortcut: uses the UTC date, not the local timezone; add a date library when local dates matter
    let iso = store::iso_seconds(when);
    let day = iso
        .get(8..10)
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0);
    let month = iso
        .get(5..7)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match MONTHS.get(month.saturating_sub(1)) {
        Some(name) => format!("{day} {name}"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, url: &str, size: u64) -> AssetChoice {
        AssetChoice {
            name: name.to_owned(),
            url: url.to_owned(),
            size,
            digest: None,
        }
    }

    #[test]
    fn sha256_verification_matches_a_known_file_digest() {
        let root = temp_root("sha");
        let path = root.join("abc.txt");
        fs::write(&path, b"abc").unwrap();
        let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_file(&path).unwrap(), known);
        assert!(verify_sha256_file(&path, known).is_ok());
        assert!(verify_sha256_file(&path, &known.to_ascii_uppercase()).is_ok());
        assert!(verify_digest(&path, &format!("sha256:{known}")).is_ok());
        assert!(verify_digest(&path, "sha256:0000").is_err());
        assert!(
            verify_digest(&path, "md5:whatever").is_ok(),
            "other algorithms pass through"
        );
        assert!(verify_sha256_file(&path, "  ").is_ok());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn release_assets_carry_url_size_and_digest() {
        let parsed = releases(
            r#"[{"tag_name":"v1","assets":[
                {"name":"a.zip","browser_download_url":"https://x/a.zip","size":42,
                 "digest":"sha256:abc123"},
                {"name":"b.zip"}]}]"#,
        );
        let assets = &parsed[0].info.assets;
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].name, "a.zip");
        assert_eq!(assets[0].url, "https://x/a.zip");
        assert_eq!(assets[0].size, 42);
        assert_eq!(assets[0].digest.as_deref(), Some("sha256:abc123"));
        assert_eq!(assets[1].name, "b.zip");
        assert_eq!(assets[1].digest, None);
        assert_eq!(
            parsed[0].assets,
            vec!["a.zip".to_owned(), "b.zip".to_owned()]
        );
    }

    #[test]
    fn interval_due_reads_the_last_check_and_interval() {
        let settings =
            Settings::parse(r#"{"lastAppCheckUtc":"2026-12-20T00:00:00Z","checkMinutes":60}"#)
                .unwrap();
        let base = store::parse_iso_unix("2026-12-20T00:00:00Z").unwrap();
        assert!(!interval_due(
            &settings,
            base + 30 * 60,
            "lastAppCheckUtc",
            "checkMinutes",
            30
        ));
        assert!(interval_due(
            &settings,
            base + 60 * 60,
            "lastAppCheckUtc",
            "checkMinutes",
            30
        ));
        // Missing key is always due.
        assert!(interval_due(
            &settings,
            base,
            "missingKey",
            "checkMinutes",
            60
        ));
        // Default interval when minutes_key is absent or invalid.
        assert!(!interval_due(
            &settings,
            base + 20 * 60,
            "lastAppCheckUtc",
            "absentKey",
            30
        ));
        assert!(interval_due(
            &settings,
            base + 30 * 60,
            "lastAppCheckUtc",
            "absentKey",
            30
        ));
        // Unix seconds in settings work too.
        let numeric = Settings::parse(r#"{"lastAppCheckUtc":"1000"}"#).unwrap();
        assert!(interval_due(
            &numeric,
            1000 + 120,
            "lastAppCheckUtc",
            "x",
            2
        ));
        assert!(!interval_due(
            &numeric,
            1000 + 60,
            "lastAppCheckUtc",
            "x",
            2
        ));
        // Clock moved backwards: do not stay blocked forever.
        assert!(interval_due(
            &settings,
            base - 1,
            "lastAppCheckUtc",
            "checkMinutes",
            60
        ));
    }

    fn releases(raw: &str) -> Vec<ReleaseItem> {
        parse_releases_value(&serde_json::from_str::<Value>(raw).unwrap())
    }

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vl-updater-{name}-{}-{}",
            std::process::id(),
            store::now_unix()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rate_limit_errors_use_the_could_not_check_line() {
        let error = "GitHub rate limit reached (60 requests an hour per connection). It resets at 13:00 UTC.";
        let line = unavailable_message(error);
        assert_eq!(line, format!("Could not check · {error}"));
        assert_eq!(
            unavailable_message("HTTP 500"),
            "Could not check just now · HTTP 500"
        );
    }

    #[test]
    fn compares_dotted_versions_like_the_clients() {
        assert!(version_newer("v1.5.2", "0.1.0-dev"));
        assert!(version_newer("2.0", "1.9.9"));
        assert!(!version_newer("v1.5.0", "1.5.0"));
        assert!(!version_newer("1.5", "1.5.0"));
        assert!(!version_newer("v0.1.0", "0.1.0-dev"));
        assert!(!version_newer("1.2", "1.10"));
    }

    #[test]
    fn picks_the_windows_setup_installer_then_any_exe() {
        let assets = vec![
            asset("ViceLauncher-portable.exe", "https://x/portable", 1),
            asset("ViceLauncher-1.5-Setup.exe", "https://x/setup", 2),
        ];
        let picked = select_app_asset(&assets, false, false).unwrap();
        assert_eq!(picked.name, "ViceLauncher-1.5-Setup.exe");
        assert_eq!(picked.url, "https://x/setup");
        assert_eq!(picked.size, 2);

        let plain = vec![asset("ViceLauncher.exe", "https://x/app", 3)];
        assert_eq!(
            select_app_asset(&plain, false, false).unwrap().name,
            "ViceLauncher.exe"
        );
        assert!(select_app_asset(&[asset("notes.txt", "https://x/t", 1)], false, false).is_none());
    }

    #[test]
    fn picks_the_linux_asset_matching_the_install_kind() {
        let assets = vec![
            asset("ViceLauncher-1.5-linux-x86_64.AppImage", "https://x/a", 10),
            asset("ViceLauncher-1.5-linux-x86_64.tar.gz", "https://x/t", 11),
        ];
        assert_eq!(
            select_app_asset(&assets, true, false).unwrap().name,
            "ViceLauncher-1.5-linux-x86_64.tar.gz"
        );
        assert_eq!(
            select_app_asset(&assets, true, true).unwrap().name,
            "ViceLauncher-1.5-linux-x86_64.AppImage"
        );
    }

    #[test]
    fn parses_releases_skipping_drafts_and_preferring_tag_for_empty_names() {
        let parsed = releases(
            r#"[{"tag_name":"v2","name":"Two","prerelease":true,"published_at":"2026-12-01T10:00:00Z","body":"notes","html_url":"https://x/2","assets":[{"name":"a.zip"}]},
                {"tag_name":"v1","name":"","assets":[{"name":"b.zip"},{"name":"c.zip"}]},
                {"tag_name":"draft","draft":true},
                {"tag_name":""}]"#,
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].info.tag, "v2");
        assert!(parsed[0].info.prerelease);
        assert_eq!(parsed[0].info.published, "2026-12-01T10:00:00Z");
        assert_eq!(parsed[0].info.notes, "notes");
        assert_eq!(parsed[0].info.url, "https://x/2");
        assert_eq!(parsed[0].assets, vec!["a.zip".to_owned()]);
        assert_eq!(parsed[1].info.name, "v1");
        assert_eq!(parsed[1].assets.len(), 2);
    }

    #[test]
    fn channel_release_takes_the_newest_release_carrying_the_package() {
        let list = releases(
            r#"[{"tag_name":"v1.3.1-rc.3-test1","assets":[{"name":"larp-v1.3.1-rc.3-test1-windows-nvidia-UPDATE.zip"}]},
                {"tag_name":"v1.3.1-linux-rc.2","assets":[{"name":"larp-v1.3.1-linux-rc.2-linux-FULL.zip"}]},
                {"tag_name":"v1.3.1-rc.2","assets":[{"name":"larp-v1.3.1-rc.2-windows-FULL.zip"}]},
                {"tag_name":"v1.3.0","assets":[{"name":"larp-v1.3.0-linux-linux-FULL.zip"}]}]"#,
        );
        let hit = channel_release(&list, "*", "larp-*-linux-FULL.zip").unwrap();
        assert_eq!(hit.info.tag, "v1.3.1-linux-rc.2");
    }

    #[test]
    fn pick_release_prefers_stable_and_handles_a_renamed_single_zip() {
        let list = releases(
            r#"[{"tag_name":"v2","prerelease":true,"assets":[{"name":"larp-amd-2.zip"}]},
                {"tag_name":"v1","assets":[{"name":"larp-amd-1.zip"}]}]"#,
        );
        assert_eq!(
            pick_release(&list, "larp-amd-*.zip", "").unwrap().info.tag,
            "v1"
        );

        let renamed =
            releases(r#"[{"tag_name":"v1.4","assets":[{"name":"dilih-stable-1.4.zip"}]}]"#);
        assert_eq!(
            pick_release(&renamed, "Larp-dilih-*.zip", "")
                .unwrap()
                .info
                .tag,
            "v1.4"
        );

        let ambiguous =
            releases(r#"[{"tag_name":"v9","assets":[{"name":"one.zip"},{"name":"two.zip"}]}]"#);
        assert!(pick_release(&ambiguous, "Larp-dilih-*.zip", "").is_none());
    }

    #[test]
    fn glob_match_matches_nested_paths_and_file_names() {
        assert!(glob_match("Saves/slot1.zip", "Saves/**"));
        assert!(glob_match("victory.log", "*.log"));
        assert!(glob_match("logs/victory.log", "*.log"));
        assert!(!glob_match("levels.rpf", "*.log"));
        assert!(glob_match("larp-amd-4.6.1.zip", "larp-amd-*.zip"));
        assert!(glob_match(
            "larp-v1.3.1-linux-rc.2-linux-FULL.zip",
            "larp-*-linux-FULL.zip"
        ));
        assert!(!glob_match(
            "larp-v1.3.1-rc.2-windows-FULL.zip",
            "larp-*-linux-FULL.zip"
        ));
    }

    #[test]
    fn release_tags_ignore_a_leading_v_and_case() {
        assert!(same_release_tag("v1.3.0", "1.3.0"));
        assert!(same_release_tag("V1.3.0", "v1.3.0"));
        assert!(!same_release_tag("v1.3.0", "v1.2.0"));
        assert!(same_commit("abcdef1234567890", "abcdef1"));
        assert!(same_commit("abcdef1", "abcdef1234567890"));
        assert!(!same_commit("abcdef1", "1234567"));
    }

    #[test]
    fn repo_parts_and_release_api_urls_follow_the_clients() {
        assert!(is_gitea("git.gtahub.st/gimzzy/GimzzyLarp"));
        assert!(!is_gitea("owner/name"));
        assert_eq!(
            api_url("git.gtahub.st/gimzzy/GimzzyLarp"),
            "https://git.gtahub.st/api/v1/repos/gimzzy/GimzzyLarp/releases?limit=50"
        );
        assert!(is_gitea("https://git.larpcity.xyz/larpcity/larp"));
        assert_eq!(
            api_url("https://git.larpcity.xyz/larpcity/larp"),
            "https://git.larpcity.xyz/api/v1/repos/larpcity/larp/releases?limit=50"
        );
        assert_eq!(
            api_url("owner/name"),
            "https://api.github.com/repos/owner/name/releases?per_page=40"
        );
        assert_eq!(
            release_page_url("owner/name"),
            "https://github.com/owner/name/releases"
        );
        assert_eq!(
            release_page_url("https://git.larpcity.xyz/larpcity/larp.git"),
            "https://git.larpcity.xyz/larpcity/larp/releases"
        );
    }

    #[test]
    fn effective_source_swaps_in_linux_source_only_on_linux() {
        let recipe: Recipe = serde_json::from_str(
            r#"{"id":"cnf","source":{"type":"release","asset":"larp-*-windows-FULL.zip"},
                "sourceLinux":{"type":"release","tag":"*","asset":"larp-*-linux-FULL.zip"}}"#,
        )
        .unwrap();
        let windows = effective_source(&recipe, false);
        assert_eq!(windows.tag, "");
        assert_eq!(windows.asset, "larp-*-windows-FULL.zip");
        let linux = effective_source(&recipe, true);
        assert_eq!(linux.kind, "release");
        assert_eq!(linux.tag, "*");
        assert_eq!(linux.asset, "larp-*-linux-FULL.zip");
    }

    #[test]
    fn repo_overrides_lookup_is_case_insensitive() {
        let settings =
            Settings::parse(r#"{"repoOverrides":{"Gimzzy":"https://git.example.test/gimzzy/vi"}}"#)
                .unwrap();
        assert_eq!(
            repo_override(&settings, "gimzzy").as_deref(),
            Some("https://git.example.test/gimzzy/vi")
        );
        assert!(repo_override(&settings, "other").is_none());
    }

    #[test]
    fn port_version_and_asset_maps_are_updated_case_insensitively() {
        let root = temp_root("maps");
        fs::write(
            store::settings_path(&root),
            r#"{"theme":"dark","portVersions":{"PortA":"v1","keep":"x"}}"#,
        )
        .unwrap();

        let settings = set_port_version(&root, "porta", Some(" v2 ")).unwrap();
        let versions = settings.raw("portVersions").unwrap().as_object().unwrap();
        assert_eq!(versions.get("porta").and_then(Value::as_str), Some("v2"));
        assert!(!versions.contains_key("PortA"));
        assert_eq!(versions.get("keep").and_then(Value::as_str), Some("x"));
        assert_eq!(settings.string("theme"), Some("dark"));

        let settings = set_port_version(&root, "PORTA", None).unwrap();
        let versions = settings.raw("portVersions").unwrap().as_object().unwrap();
        assert!(!versions.keys().any(|key| key.eq_ignore_ascii_case("porta")));
        assert!(versions.contains_key("keep"));

        let settings = set_port_asset(&root, "porta", Some("larp-amd-1.zip")).unwrap();
        let assets = settings.raw("portAssets").unwrap().as_object().unwrap();
        assert_eq!(
            assets.get("porta").and_then(Value::as_str),
            Some("larp-amd-1.zip")
        );
        let settings = set_port_asset(&root, "porta", Some("   ")).unwrap();
        let assets = settings.raw("portAssets").unwrap().as_object().unwrap();
        assert!(assets.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn relative_dates_match_the_windows_labels() {
        let when = store::parse_iso_unix("2026-12-20T00:00:00Z").unwrap();
        assert_eq!(relative_from_unix(when, when + 30), "1 min ago");
        assert_eq!(relative_from_unix(when, when + 5 * 60), "5 min ago");
        assert_eq!(relative_from_unix(when, when + 2 * 3600), "2 h ago");
        assert_eq!(relative_from_unix(when, when + 3 * 86_400), "3 d ago");
        assert_eq!(relative_from_unix(when, when + 30 * 86_400), "20 Dec");
        assert_eq!(relative_date("not a date"), "");
    }
}
