//! Launcher self-update and per-port release/update checks (`UpdateChecker.cs`, `AppUpdater.cs`).

use crate::catalog::Catalog;
use crate::install::is_archive;
use crate::net;
use crate::progress::Reporter;
use crate::self_replace;
use crate::store;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use vl_core::recipe::{Recipe, SourceSpec};
use vl_core::settings::Settings;

/// The launcher's own repository, the same constant `AppUpdater.Repo` uses.
pub const APP_REPO: &str = "LuckyHead11/ViceLauncher";
/// The copy of the repository that is asked when GitHub does not answer.
const APP_MIRROR: &str = "https://git.gtahub.st";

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
    /// `UpdateStatus.VersionDetail`: one line like `installed v1 · latest v2 · update available`.
    pub version_detail: String,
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

/// The last version of the older client, the one before the rewrite in Rust.
pub const LEGACY_VERSION: &str = "2.6.5";

pub fn check_app_update(settings: &Settings) -> Result<AppUpdateInfo, String> {
    app_release(settings, "latest")
}

/// The older client, for a person who wants to go back to it.
pub fn legacy_release(settings: &Settings) -> Result<AppUpdateInfo, String> {
    let info = app_release(settings, &format!("tags/v{LEGACY_VERSION}"))?;
    if info.asset_url.is_empty() {
        return Err(format!(
            "ViceLauncher {LEGACY_VERSION} has no download for this system."
        ));
    }
    Ok(info)
}

/// Where a person downloads the older client by hand.
pub fn legacy_page() -> String {
    format!("https://github.com/{APP_REPO}/releases/tag/v{LEGACY_VERSION}")
}

fn app_release(settings: &Settings, which: &str) -> Result<AppUpdateInfo, String> {
    app_release_from(which, |url| net::get_json(url, Some(settings)))
}

/// GitHub first. When that fails in any way, a removed repository included, the copy on GTA HUB.
fn app_release_from(
    which: &str,
    ask: impl Fn(&str) -> Result<Value, String>,
) -> Result<AppUpdateInfo, String> {
    let github = format!("https://api.github.com/repos/{APP_REPO}/releases/{which}");
    let error = match ask(&github) {
        Ok(root) => return Ok(app_release_info(&root)),
        Err(error) => error,
    };
    let mirror = format!("{APP_MIRROR}/api/v1/repos/{APP_REPO}");
    if let Ok(root) = ask(&format!("{mirror}/releases/{which}")) {
        let info = app_release_info(&root);
        if !info.version.is_empty() {
            return Ok(info);
        }
    }
    // The copy always has the tags, but not always the files. A tag still tells that there is a
    // newer version, and its page is offered instead of a download.
    if which == "latest"
        && let Ok(tags) = ask(&format!("{mirror}/tags?limit=50"))
        && let Some(tag) = newest_tag(&tags)
    {
        return Ok(AppUpdateInfo {
            available: is_app_update(&tag),
            page_url: format!("{APP_MIRROR}/{APP_REPO}/src/tag/{tag}"),
            name: format!("ViceLauncher {}", normalize_tag(&tag)),
            version: tag,
            ..AppUpdateInfo::default()
        });
    }
    Err(error)
}

fn newest_tag(tags: &Value) -> Option<String> {
    tags.as_array()?
        .iter()
        .filter_map(|tag| tag.get("name").and_then(Value::as_str))
        .filter(|name| {
            name.strip_prefix('v')
                .is_some_and(|rest| rest.split('.').all(|part| part.parse::<u32>().is_ok()))
        })
        .max_by_key(|name| version_parts(name))
        .map(str::to_owned)
}

/// A development build is numbered below every published version, and those are still the older
/// client: offering one would replace this program with it.
fn is_app_update(tag: &str) -> bool {
    env!("CARGO_PKG_VERSION_PRE").is_empty() && version_newer(tag, env!("CARGO_PKG_VERSION"))
}

fn app_release_info(root: &Value) -> AppUpdateInfo {
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if tag.is_empty() {
        return AppUpdateInfo::default();
    }
    let assets = parse_app_assets(root);
    let kind = install_kind();
    let picked = if crate::mac::ON_MAC {
        select_mac_asset(&assets)
    } else {
        select_app_asset(&assets, cfg!(target_os = "linux"), kind)
    };
    let picked = match picked {
        Some(picked) => picked,
        // Without its own package the new version is still told about, with the page to get it.
        None if matches!(kind, InstallKind::Folder(_)) => AssetChoice::default(),
        None => return AppUpdateInfo::default(),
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
    AppUpdateInfo {
        available: is_app_update(&tag),
        version: tag,
        name,
        notes,
        page_url,
        asset_name: picked.name,
        asset_url: picked.url,
        size: picked.size,
        digest: picked.digest,
    }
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
                        progress.progress(Some(value), format!("Downloading {label}: {value:.0}%"));
                    }
                }
                None => progress.progress(None, format!("Downloading {label}: {done} bytes")),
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

/// What happens after [`apply_and_restart`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// A helper waits for this process to end, and then starts the new version.
    Restarting,
    /// It is in place, and the person opens it again.
    NextStart,
}

/// How this copy got here, which decides what a new version is downloaded as.
#[derive(Debug, PartialEq, Eq)]
enum InstallKind {
    /// By the Windows installer.
    Installer,
    AppImage,
    /// The `.app` of a Mac.
    MacApp,
    /// Unpacked from the portable zip, or from the Linux archive, into this folder.
    Folder(PathBuf),
    /// A deb or rpm package, or a build of the source: replaced by hand.
    Manual,
}

/// Stays the same while the launcher runs, and is asked for every frame.
fn install_kind() -> &'static InstallKind {
    static KIND: OnceLock<InstallKind> = OnceLock::new();
    KIND.get_or_init(|| {
        if cfg!(target_os = "linux")
            && std::env::var_os("APPIMAGE").is_some_and(|value| !value.is_empty())
        {
            return InstallKind::AppImage;
        }
        let Ok(exe) = std::env::current_exe() else {
            return InstallKind::Manual;
        };
        if cfg!(target_os = "macos") {
            return own_bundle(&exe).map_or(InstallKind::Manual, |_| InstallKind::MacApp);
        }
        if cfg!(target_os = "windows") && was_installed(&exe) {
            return InstallKind::Installer;
        }
        self_replace::replaceable_folder(&exe).map_or(InstallKind::Manual, InstallKind::Folder)
    })
}

pub fn can_update_itself() -> bool {
    *install_kind() != InstallKind::Manual
}

/// The older client has other files in its package, so a plain folder is not turned into it.
pub fn can_revert_itself() -> bool {
    matches!(
        install_kind(),
        InstallKind::Installer | InstallKind::AppImage
    )
}

/// Makes a finished download ready for [`apply_and_restart`], which only has to be quick then.
pub fn prepare_app_update(package: &Path, version: &str) -> Result<PathBuf, String> {
    let InstallKind::Folder(folder) = install_kind() else {
        return Ok(package.to_path_buf());
    };
    let staged = self_replace::stage(package, folder, version);
    let _ = fs::remove_file(package);
    staged
}

/// Removes what the last update of a plain folder left behind.
pub fn clean_up_after_update() {
    if let InstallKind::Folder(folder) = install_kind() {
        self_replace::clean_up(folder);
    }
}

/// The `.app` this program runs from. Not when macOS runs a temporary copy, which it does for an
/// app that was opened where it was downloaded.
fn own_bundle(exe: &Path) -> Option<PathBuf> {
    if exe
        .components()
        .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return None;
    }
    let bundle = exe.ancestors().nth(3)?;
    (crate::mac::is_app(bundle) && exe.starts_with(bundle.join("Contents/MacOS")))
        .then(|| bundle.to_path_buf())
}

/// The installer leaves its uninstaller beside the program. The portable version has none, and
/// running the installer for it would add a second copy somewhere else.
fn was_installed(exe: &Path) -> bool {
    exe.parent()
        .is_some_and(|folder| folder.join("unins000.exe").is_file())
}

/// 3.2 to 3.3 is a major update; 3.3.1 to 3.3.2 only fixes things.
pub fn is_major_update(new: &str, current: &str) -> bool {
    let step = |version: &str| {
        let parts = version_parts(version);
        (parts[0], parts.get(1).copied().unwrap_or(0))
    };
    step(new) > step(current)
}

pub fn apply_and_restart(setup_path: &Path) -> Result<Applied, String> {
    if matches!(install_kind(), InstallKind::Folder(_)) {
        // Asked before the swap: afterwards Linux gives the place the old program went to.
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        self_replace::swap(setup_path, &exe)?;
        return Ok(restart_platform(&exe));
    }
    if !setup_path.is_file() {
        return Err(format!("installer not found: {}", setup_path.display()));
    }
    let setup = std::path::absolute(setup_path).unwrap_or_else(|_| setup_path.to_path_buf());
    apply_platform(&setup)
}

/// Waits until the launcher is gone, runs the installer if there is one, and starts the launcher
/// again whether that worked or not.
#[cfg(target_os = "windows")]
fn windows_update_script(pid: u32, setup: Option<&Path>, exe: &Path) -> String {
    let quoted = |path: &Path| path.display().to_string().replace('%', "%%");
    let (setup, exe) = (setup.map(quoted), quoted(exe));
    let mut lines = vec![
        "@echo off".to_owned(),
        // This file is UTF-8, and a Windows user name in the paths may need it.
        "chcp 65001 >nul".to_owned(),
        "set sys=%SystemRoot%\\System32".to_owned(),
        "set tries=0".to_owned(),
        ":wait".to_owned(),
        format!(
            "\"%sys%\\tasklist.exe\" /fi \"PID eq {pid}\" /nh | \"%sys%\\find.exe\" \" {pid} \" >nul || goto gone"
        ),
        "set /a tries+=1".to_owned(),
        "if %tries% geq 40 goto gone".to_owned(),
        "\"%sys%\\ping.exe\" -n 2 127.0.0.1 >nul".to_owned(),
        "goto wait".to_owned(),
        ":gone".to_owned(),
    ];
    if let Some(setup) = &setup {
        lines.push(format!("start /wait \"\" \"{setup}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS"));
    }
    lines.push(format!("start \"\" \"{exe}\""));
    if let Some(setup) = &setup {
        // The setup is ~50 MB; do not leave it in %TEMP% after a successful update.
        lines.push("\"%sys%\\ping.exe\" -n 6 127.0.0.1 >nul".to_owned());
        lines.push(format!("del /q \"{setup}\" 2>nul"));
    }
    lines.join("\r\n") + "\r\n"
}

#[cfg(target_os = "windows")]
fn apply_platform(setup: &Path) -> Result<Applied, String> {
    let exe = std::env::current_exe()
        .ok()
        .filter(|exe| was_installed(exe))
        .ok_or_else(|| {
            "this copy cannot update itself; download the new release from the page".to_owned()
        })?;
    let folder = setup
        .parent()
        .ok_or_else(|| "the installer has no folder".to_owned())?;
    run_update_script(folder, Some(setup), &exe)?;
    Ok(Applied::Restarting)
}

/// The new version is in place already.
#[cfg(target_os = "windows")]
fn restart_platform(exe: &Path) -> Applied {
    match run_update_script(&std::env::temp_dir(), None, exe) {
        Ok(()) => Applied::Restarting,
        Err(_) => Applied::NextStart,
    }
}

#[cfg(target_os = "windows")]
fn run_update_script(folder: &Path, setup: Option<&Path>, exe: &Path) -> Result<(), String> {
    let script = folder.join("apply-update.cmd");
    fs::write(
        &script,
        windows_update_script(std::process::id(), setup, exe),
    )
    .map_err(|error| format!("{}: {error}", script.display()))?;
    vl_platform::command("cmd.exe")
        .arg("/c")
        .arg(&script)
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("could not start the updater: {error}"))?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_platform(setup: &Path) -> Result<Applied, String> {
    use std::os::unix::fs::PermissionsExt;

    let target = std::env::var("APPIMAGE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            "this copy cannot update itself; download the new release from the page".to_owned()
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
    let placed = fs::copy(setup, &temp)
        .and_then(|_| fs::set_permissions(&temp, fs::Permissions::from_mode(0o755)))
        .and_then(|()| fs::rename(&temp, &target));
    if let Err(error) = placed {
        let _ = fs::remove_file(&temp);
        return Err(format!("{}: {error}", target.display()));
    }
    let _ = fs::remove_file(setup);
    Ok(restart_platform(&target))
}

/// The new version is in place already.
#[cfg(target_os = "linux")]
fn restart_platform(target: &Path) -> Applied {
    use std::os::unix::process::CommandExt;

    // Steam ends everything it started once the launcher closes, so it has to open the new one.
    if crate::device::steam_mode() {
        return Applied::NextStart;
    }
    let mut again = std::process::Command::new("sh");
    again
        .args([
            "-c",
            "n=0; while kill -0 \"$1\" 2>/dev/null && [ $n -lt 200 ]; do sleep 0.2; n=$((n+1)); done; exec \"$2\"",
            "sh",
        ])
        .arg(std::process::id().to_string())
        .arg(target)
        .current_dir("/")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    if std::env::var_os("VICELAUNCHER_SETTLED").is_some() {
        again.env_remove("GPUI_X11_SCALE_FACTOR");
    }
    // They describe the copy that is closing.
    for name in ["VICELAUNCHER_SETTLED", "APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        again.env_remove(name);
    }
    match again.spawn() {
        Ok(_) => Applied::Restarting,
        Err(_) => Applied::NextStart,
    }
}

#[cfg(target_os = "macos")]
fn apply_platform(setup: &Path) -> Result<Applied, String> {
    use std::os::unix::process::CommandExt;

    let bundle = std::env::current_exe()
        .ok()
        .and_then(|exe| own_bundle(&exe))
        .ok_or(
            "Move ViceLauncher to your Applications folder and open it there, then update again.",
        )?;
    swap_bundle(setup, &bundle)?;
    let _ = fs::remove_file(setup);
    let mut again = std::process::Command::new("/bin/sh");
    again
        .args([
            "-c",
            "n=0; while kill -0 \"$1\" 2>/dev/null && [ $n -lt 200 ]; do sleep 0.2; n=$((n+1)); done; exec /usr/bin/open \"$2\"",
            "sh",
        ])
        .arg(std::process::id().to_string())
        .arg(&bundle)
        .current_dir("/")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    Ok(match again.spawn() {
        Ok(_) => Applied::Restarting,
        Err(_) => Applied::NextStart,
    })
}

/// Puts the app from `zip` in the place of `bundle`. The old one comes back when that fails.
#[cfg(target_os = "macos")]
fn swap_bundle(zip: &Path, bundle: &Path) -> Result<(), String> {
    let folder = bundle.parent().ok_or("the app has no folder")?;
    let name = bundle.file_name().ok_or("the app has no name")?;
    // Beside the app, so that both renames stay on one disk.
    let work = folder.join(format!(".vicelauncher-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    let result = (|| {
        fs::create_dir_all(work.join("new"))
            .map_err(|error| format!("{}: {error}", folder.display()))?;
        crate::mac::unpack(zip, &work.join("new"))?;
        let fresh = work.join("new").join("ViceLauncher.app");
        if !fresh.join("Contents/MacOS/vicelauncher").is_file() {
            return Err("the update has no ViceLauncher app in it".to_owned());
        }
        crate::mac::check_signature(&fresh)
            .map_err(|error| format!("the update is damaged: {error}"))?;
        let old = work.join("old.app");
        fs::rename(bundle, &old).map_err(|error| format!("{}: {error}", bundle.display()))?;
        fs::rename(&fresh, folder.join(name)).map_err(|error| {
            let _ = fs::rename(&old, bundle);
            format!("{}: {error}", bundle.display())
        })
    })();
    let _ = fs::remove_dir_all(&work);
    result
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn restart_platform(_exe: &Path) -> Applied {
    Applied::NextStart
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
    let json = match net::get_json(&api, Some(settings)) {
        Ok(json) => json,
        Err(error) => {
            let copy = crate::mirrors::find(&repo, settings).ok_or(error)?;
            net::get_json(&api_url(&copy), Some(settings))?
        }
    };
    Ok(parse_releases_value(&json)
        .into_iter()
        .map(|item| item.info)
        .collect())
}

pub fn check_port_update(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    installed_ref: &str,
) -> Result<PortUpdateInfo, String> {
    let (mut recipe, repo) = resolve_port_repo(settings, catalog, port_id)?;
    let own = crate::store::own_copy(settings, port_id);
    if own.is_some() && !crate::own_ports::can_update(&recipe) {
        return Ok(PortUpdateInfo {
            url: web_url(&recipe, &repo),
            version_detail: "your own copy, which you update yourself".to_owned(),
            ..Default::default()
        });
    }
    if let Some(own) = own.filter(|_| installed_ref.trim().is_empty()) {
        let mut info = check_repo_update(local_root, settings, &recipe, &repo, port_id, "")?;
        match crate::own_ports::version_of(&own, &info.releases) {
            Some(tag) => {
                let _ = crate::store::update_state(
                    local_root,
                    settings,
                    port_id,
                    &[("installedRef", Value::String(tag.clone()))],
                );
                return check_repo_update(local_root, settings, &recipe, &repo, port_id, &tag);
            }
            None => {
                info.update_available = false;
                info.version_detail = format!(
                    "the version of your copy is not known · latest {}",
                    info.latest
                );
                return Ok(info);
            }
        }
    }
    let result = check_repo_update(local_root, settings, &recipe, &repo, port_id, installed_ref);
    if result.is_err()
        && let Some(copy) = crate::mirrors::find(&repo, settings)
    {
        recipe.extra.remove("clone");
        return check_repo_update(local_root, settings, &recipe, &copy, port_id, installed_ref);
    }
    result.map(|info| updated_by_itself(local_root, settings, &recipe, port_id, info))
}

/// Mac ports bring an updater of their own. When one has already fetched the newest version, that
/// is written down and there is nothing left to offer.
fn updated_by_itself(
    local_root: &Path,
    settings: &Settings,
    recipe: &Recipe,
    port_id: &str,
    mut info: PortUpdateInfo,
) -> PortUpdateInfo {
    if !info.update_available || !crate::mac::is_mac_port(recipe) {
        return info;
    }
    let app = crate::store::port_path(
        local_root,
        settings,
        port_id,
        Path::new(recipe.run.exe.trim()),
    );
    if crate::mac::app_version(&app)
        .is_some_and(|version| crate::mac::is_version(&info.latest, &version))
    {
        info.update_available = false;
        info.version_detail = format!("{} is the newest", info.latest);
        let _ = crate::store::update_state(
            local_root,
            settings,
            port_id,
            &[("installedRef", Value::String(info.latest.clone()))],
        );
    }
    info
}

/// GitHub answers 60 questions an hour, and every port is one. So an answer is kept a few minutes,
/// for a port that is not installed some hours, and longer while GitHub refuses to answer.
pub(crate) fn port_json(
    local_root: &Path,
    settings: &Settings,
    api: &str,
    installed: &str,
) -> Result<Value, String> {
    let name: String = api
        .trim_start_matches("https://")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let cache = local_root.join("cache").join("port-versions");
    fs::create_dir_all(&cache).map_err(|error| format!("{}: {error}", cache.display()))?;
    let keep = if installed.is_empty() { 6 * 3600 } else { 300 };
    let (text, info) = net::get_text_cached_with(
        api,
        Some(settings),
        &cache.join(format!("{name}.json")),
        keep,
        false,
        &|text| serde_json::from_str::<Value>(text).is_ok(),
    )?;
    // Any other failure can mean that the port has moved, which the caller looks into.
    if let Some(error) = info
        .stale_error
        .filter(|error| !net::is_rate_limit_error(error))
    {
        return Err(error);
    }
    serde_json::from_str(&text).map_err(|error| format!("{api}: invalid JSON: {error}"))
}

fn check_repo_update(
    local_root: &Path,
    settings: &Settings,
    recipe: &Recipe,
    repo: &str,
    port_id: &str,
    installed_ref: &str,
) -> Result<PortUpdateInfo, String> {
    let source = effective_source(recipe, cfg!(target_os = "linux"));
    let kind = source.kind.to_ascii_lowercase();
    let installed = installed_ref.trim();
    let fallback = PortUpdateInfo {
        url: web_url(recipe, repo),
        ..Default::default()
    };
    if kind == "url" {
        let address = recipe.source.url.trim();
        if address.is_empty() || !address.contains("://") {
            return Ok(fallback);
        }
        let clean = address
            .split('#')
            .next()
            .unwrap_or(address)
            .split('?')
            .next()
            .unwrap_or(address);
        let mut name = clean.rsplit('/').next().unwrap_or("").trim().to_owned();
        if name.is_empty() {
            name = format!(
                "{}.zip",
                if recipe.id.trim().is_empty() {
                    port_id
                } else {
                    recipe.id.trim()
                }
            );
        }
        // While the makers' page does not answer, the build the recipe names is the newest known.
        if let Some(glob) = followed(recipe)
            && let Ok(json) = port_json(local_root, settings, &api_url(repo), installed)
        {
            let releases = parse_releases_value(&json);
            if let Some(build) = newest_parts(&releases, glob) {
                let behind = !same_release_tag(&build.tag, installed)
                    && installed.trim_start_matches("board:") != build.name
                    && version_in(installed) <= version_in(&build.tag);
                return Ok(PortUpdateInfo {
                    latest: build.tag,
                    update_available: behind,
                    url: web_url(recipe, repo),
                    releases: releases.into_iter().map(|item| item.info).collect(),
                    ..Default::default()
                });
            }
        }
        let sha = recipe.source.sha256.trim().to_ascii_lowercase();
        if sha.is_empty() {
            return Ok(fallback);
        }
        let archive = crate::store::archive_dir(local_root, settings, port_id).join(&name);
        // The download may have been cleaned up since: then its name has to do.
        let up_to_date = if archive.is_file() {
            verify_sha256_file(&archive, &sha).is_ok()
        } else {
            installed.trim_start_matches("board:") == name
                // A newer copy, such as one from another launcher, is not taken back.
                || version_in(installed) > version_in(&name)
        };
        let behind = !up_to_date;
        return Ok(PortUpdateInfo {
            latest: name,
            update_available: behind,
            url: web_url(recipe, repo),
            version_detail: if behind {
                "this build comes from a file the launcher downloads; the recipe now names a different one"
                    .to_owned()
            } else {
                "matches the file the recipe downloads".to_owned()
            },
            ..Default::default()
        });
    }
    if repo.is_empty() {
        return Ok(fallback);
    }
    if kind == "release" {
        let api = api_url(repo);
        if api.is_empty() {
            return Ok(PortUpdateInfo {
                url: release_page_url(repo),
                ..Default::default()
            });
        }
        let json = port_json(local_root, settings, &api, installed)?;
        let releases = parse_releases_value(&json);
        let chosen = pick_release(&releases, &source.asset, &source.tag);
        let all: Vec<PortReleaseInfo> = releases.iter().map(|item| item.info.clone()).collect();
        let Some(hit) = chosen else {
            return Ok(PortUpdateInfo {
                url: release_page_url(repo),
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
            release_page_url(repo)
        } else {
            hit.info.url.clone()
        };
        let published_label = if hit.info.published.trim().is_empty() {
            String::new()
        } else {
            relative_date(&hit.info.published)
        };
        let latest_label = if published_label.is_empty() {
            latest.clone()
        } else {
            format!("{latest} · {published_label}")
        };
        let installed_label = if installed.is_empty() {
            "an older release"
        } else {
            installed
        };
        return Ok(PortUpdateInfo {
            latest,
            latest_name: hit.info.name.clone(),
            published: hit.info.published.clone(),
            update_available,
            notes: hit.info.notes.clone(),
            url,
            releases: all,
            version_detail: update_detail(installed_label, &latest_label, update_available),
        });
    }
    if kind == "git" || kind.is_empty() {
        let branch = if recipe.branch.trim().is_empty() {
            "main"
        } else {
            recipe.branch.trim()
        };
        let github =
            try_parts(repo).filter(|(host, _, _)| host == "github.com" || host == "www.github.com");
        let Some((_, owner, name)) = github else {
            let mut chosen = recipe.clone();
            chosen.repo = repo.to_owned();
            let Some(sha) = remote_head(&crate::install::clone_url(&chosen), branch) else {
                return Ok(fallback);
            };
            let update_available = !installed.is_empty() && !same_commit(&sha, installed);
            let short = |sha: &str| sha.chars().take(7).collect::<String>();
            let version_detail = update_detail(&short(installed), &short(&sha), update_available);
            return Ok(PortUpdateInfo {
                latest: sha,
                update_available,
                version_detail,
                ..fallback
            });
        };
        let api = format!("https://api.github.com/repos/{owner}/{name}/commits/{branch}");
        let json = port_json(local_root, settings, &api, installed)?;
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
        let latest_short = short(&sha);
        let published_label = if published.trim().is_empty() {
            String::new()
        } else {
            relative_date(&published)
        };
        let latest_label = if published_label.is_empty() {
            latest_short
        } else {
            format!("{latest_short} · {published_label}")
        };
        let version_detail = if installed.is_empty() {
            String::new()
        } else {
            update_detail(&short(installed), &latest_label, update_available)
        };
        return Ok(PortUpdateInfo {
            latest: sha,
            latest_name,
            published,
            update_available,
            notes: message.to_owned(),
            url: format!("https://github.com/{owner}/{name}/commits/{branch}"),
            releases: Vec::new(),
            version_detail,
        });
    }
    Ok(fallback)
}

/// The newest commit of a branch on any git host, without a checkout.
fn remote_head(url: &str, branch: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    let output = vl_platform::command("git")
        .args(["ls-remote", "--heads", url, branch])
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(net::proxy_env())
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let wanted = format!("refs/heads/{branch}");
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(_, name)| name.trim() == wanted)
        .map(|(sha, _)| sha.trim().to_owned())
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
    store::update_settings(local_root, |settings| {
        let mut map: Map<String, Value> = settings
            .raw(map_key)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        map.retain(|key, _| !key.eq_ignore_ascii_case(id));
        if let Some(text) = value.map(str::trim).filter(|text| !text.is_empty()) {
            map.insert(id.to_owned(), Value::String(text.to_owned()));
        }
        settings.set(map_key, Value::Object(map));
    })
    .map_err(|error| error.to_string())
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

/// The Mac version, and nothing when a release has none.
fn select_mac_asset(assets: &[AssetChoice]) -> Option<AssetChoice> {
    assets
        .iter()
        .find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.contains("macos") && lower.ends_with(".zip")
        })
        .cloned()
}

/// Every package so far is for x86-64, which its name does not always say. One for ARM would.
fn fits_processor(name: &str, arm: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.contains("arm64") || lower.contains("aarch64")) == arm
}

fn select_app_asset(
    assets: &[AssetChoice],
    linux: bool,
    kind: &InstallKind,
) -> Option<AssetChoice> {
    let assets: Vec<&AssetChoice> = assets
        .iter()
        .filter(|asset| fits_processor(&asset.name, cfg!(target_arch = "aarch64")))
        .collect();
    if matches!(kind, InstallKind::Folder(_)) {
        // An installer would add a second copy somewhere else.
        let system = if linux { "linux" } else { "portable-win" };
        return assets
            .into_iter()
            .find(|asset| {
                let lower = asset.name.to_ascii_lowercase();
                lower.ends_with(".zip") && lower.contains(system)
            })
            .cloned();
    }
    if !linux {
        if let Some(hit) = assets.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(".exe") && lower.contains("setup")
        }) {
            return Some((*hit).clone());
        }
        return assets
            .into_iter()
            .find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
            .cloned();
    }
    let preferred: &[&str] = if *kind == InstallKind::AppImage {
        &[".appimage", ".tar.gz", ".zip"]
    } else {
        &[".tar.gz", ".appimage", ".zip"]
    };
    for extension in preferred {
        if let Some(hit) = assets.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(extension) && lower.contains("linux")
        }) {
            return Some((*hit).clone());
        }
    }
    assets.first().map(|asset| (*asset).clone())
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

/// Short tag or commit for the UI (`UpdateChecker.Short`): 7 chars, `unknown` when empty.
pub fn short(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "unknown".to_owned();
    }
    let body = if trimmed
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("board:"))
    {
        &trimmed[6..]
    } else {
        trimmed
    };
    // Ports that come as a file are known by its name: show the version in it.
    if is_archive(body)
        && let Some(version) = body
            .split(['-', '_'])
            .find(|part| part.starts_with(['v', 'V']) && part.contains('.'))
            .filter(|part| part[1..].starts_with(|c: char| c.is_ascii_digit()))
    {
        return version.to_owned();
    }
    // Only a commit hash is cut; a cut version number or file name reads as another one.
    if body.chars().all(|c| c.is_ascii_hexdigit()) {
        body.chars().take(7).collect()
    } else {
        body.to_owned()
    }
}

fn update_detail(installed: &str, latest: &str, behind: bool) -> String {
    format!(
        "installed {installed} · latest {latest} · {}",
        if behind {
            "update available"
        } else {
            "up to date"
        }
    )
}

pub(crate) fn same_release_tag(left: &str, right: &str) -> bool {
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
/// The file name of the builds a `url` recipe follows (`source.newest`), as its makers publish them
/// in parts. Launchers before 3.0.8 only know the build the recipe names.
fn followed(recipe: &Recipe) -> Option<&str> {
    recipe.source.extra.get("newest")?.as_str()
}

#[derive(Debug, PartialEq)]
struct NewestBuild {
    tag: String,
    /// The name of the joined file.
    name: String,
    parts: Vec<String>,
    sums: String,
}

fn newest_parts(releases: &[ReleaseItem], glob: &str) -> Option<NewestBuild> {
    releases
        .iter()
        .filter(|release| !release.info.prerelease)
        .find_map(|release| {
            let assets = &release.info.assets;
            let sums = assets.iter().find(|asset| asset.name == "SHA256SUMS.txt")?;
            let first = assets.iter().find_map(|asset| {
                let name = asset.name.strip_suffix(".001")?;
                glob_match(name, glob).then_some(name)
            })?;
            let parts: Vec<String> = (1..)
                .map_while(|number| {
                    let name = format!("{first}.{number:03}");
                    let part = assets.iter().find(|asset| asset.name == name)?;
                    Some(part.url.clone())
                })
                .collect();
            Some(NewestBuild {
                tag: release.info.tag.clone(),
                name: first.to_owned(),
                parts,
                sums: sums.url.clone(),
            })
        })
}

/// The recipe with the newest build its makers published, and that build's version. `None` for a
/// recipe that does not follow them.
pub(crate) fn newest_build(
    settings: &Settings,
    recipe: &Recipe,
) -> Result<Option<(Recipe, String)>, String> {
    let Some(glob) = followed(recipe) else {
        return Ok(None);
    };
    let json = net::get_json(&api_url(&recipe.repo), Some(settings))?;
    let build = newest_parts(&parse_releases_value(&json), glob)
        .ok_or("no release has a build for this port")?;
    let sums = net::get_text(&build.sums, Some(settings))?;
    let sha = sums
        .lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim().trim_start_matches('*') == build.name)
        .map(|(sha, _)| sha.to_owned())
        .ok_or("the release has no checksum for its build")?;
    let mut recipe = recipe.clone();
    let whole = build.parts[0].trim_end_matches(".001").to_owned();
    recipe.source.url = whole;
    recipe.source.sha256 = sha;
    recipe
        .source
        .extra
        .insert("parts".to_owned(), serde_json::json!(build.parts));
    Ok(Some((recipe, build.tag)))
}

/// The numbers of the first version in a tag or file name: `victory-v3.2.0-x64.zip` is 3, 2, 0.
fn version_in(text: &str) -> Vec<u64> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|piece| piece.trim_matches('.'))
        .find(|piece| piece.contains('.'))
        .map(|piece| piece.split('.').filter_map(|n| n.parse().ok()).collect())
        .unwrap_or_default()
}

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

pub(crate) fn is_zip(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

/// A small package that only works on top of a full one, unless the recipe asks for such a file.
fn is_patch(name: &str, glob: &str) -> bool {
    let (name, glob) = (name.to_lowercase(), glob.to_lowercase());
    ["dropin", "drop-in", "patch", "update", "upgrade"]
        .iter()
        .any(|word| name.contains(word) && !glob.contains(word))
}

/// The words of a file name that can tell one port from another.
fn name_words(name: &str) -> Vec<String> {
    const PLAIN: [&str; 26] = [
        "zip",
        "rar",
        "tar",
        "exe",
        "win",
        "win64",
        "win32",
        "windows",
        "linux",
        "x64",
        "x86",
        "x86_64",
        "amd64",
        "nvidia",
        "amd",
        "intel",
        "arc",
        "full",
        "universal",
        "portable",
        "release",
        "latest",
        "stable",
        "beta",
        "dev",
        "test",
    ];
    name.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| {
            word.len() >= 3
                && !word
                    .trim_start_matches('v')
                    .starts_with(|c: char| c.is_ascii_digit())
                && !PLAIN.contains(word)
        })
        .map(str::to_owned)
        .collect()
}

/// The one archive that must be the port when no name fits the recipe: projects rename their
/// downloads. `related` also asks for a word the two names share. None when it is not clear.
fn renamed_asset<'a>(names: &'a [String], glob: &str, related: bool) -> Option<&'a String> {
    let squash = |text: &str| -> String {
        text.to_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect()
    };
    let kind = crate::install::asset_kind(glob);
    let (vendor, os) = kind.split_once('|').unwrap_or_default();
    // A port that is one program, not a package.
    let program = glob.to_lowercase().ends_with(".exe");
    let whole = squash(glob);
    let words = name_words(glob);
    let mut found = names.iter().filter(|name| {
        let lower = name.to_lowercase();
        let kind = crate::install::asset_kind(name);
        let (its_vendor, its_os) = kind.split_once('|').unwrap_or_default();
        (is_archive(name) || (program && lower.ends_with(".exe")))
            && !is_patch(name, glob)
            && ![
                "source",
                "src",
                "symbols",
                "pdb",
                "debug",
                "macos",
                "darwin",
                "setup",
                "installer",
                "launcher",
            ]
            .iter()
            .any(|word| lower.split(['-', '_', '.', ' ']).any(|part| part == *word))
            && (its_vendor.is_empty() || its_vendor == vendor)
            && (its_os == os || its_os.is_empty() || (os.is_empty() && its_os == "windows"))
            && (!related
                || words.iter().any(|word| squash(name).contains(word))
                || name_words(name).iter().any(|word| whole.contains(word)))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The file of a release the recipe installs, among names that fit it or one that was renamed.
pub(crate) fn release_file<'a>(names: &'a [String], glob: &str) -> Option<&'a String> {
    names
        .iter()
        .find(|name| glob_match(name, glob) && !is_patch(name, glob))
        .or_else(|| renamed_asset(names, glob, true))
}

/// Whether two plain version numbers belong to one line of versions and `tag` is the higher. A
/// project that starts numbering anew, such as from dates to 1.0, does not count.
fn later_in_line(tag: &str, than: &str) -> bool {
    let plain = |tag: &str| -> Option<Vec<u64>> {
        normalize_tag(tag)
            .split('.')
            .map(|part| part.parse().ok())
            .collect()
    };
    let (Some(a), Some(b)) = (plain(tag), plain(than)) else {
        return false;
    };
    a.len() > 1 && b.len() > 1 && a[0].abs_diff(b[0]) <= 1 && a > b
}

/// The newest release that carries a file the recipe can install, on its channel when it names
/// one, else a stable one before a test version. The update check and the installer both ask here.
fn pick_release<'a>(
    releases: &'a [ReleaseItem],
    asset_glob: &str,
    channel: &str,
) -> Option<&'a ReleaseItem> {
    let channel = channel.trim();
    let newest = |fits: &dyn Fn(&ReleaseItem) -> bool| {
        let mut carrying = releases
            .iter()
            .filter(|item| channel.is_empty() || glob_match(&item.info.tag, channel))
            .filter(|item| fits(item));
        let first = carrying.next()?;
        if !channel.is_empty() {
            return Some(first);
        }
        let newest = if first.info.prerelease {
            carrying.find(|item| !item.info.prerelease)
        } else {
            Some(first)
        };
        let Some(newest) = newest else {
            return Some(first);
        };
        // A later fix for an older version (0.8.4 after 0.9.1) is not the newest version.
        let stable = carrying.filter(|item| !item.info.prerelease);
        Some(stable.fold(newest, |best, item| {
            if later_in_line(&item.info.tag, &best.info.tag) {
                item
            } else {
                best
            }
        }))
    };
    newest(&|item| release_file(&item.assets, asset_glob).is_some())
        .or_else(|| newest(&|item| renamed_asset(&item.assets, asset_glob, false).is_some()))
        // An exact version the player pinned, whatever it carries.
        .or_else(|| {
            releases
                .iter()
                .find(|item| !channel.is_empty() && item.info.tag == channel)
        })
}

/// The release the installer takes from `repo`: the pinned `channel`, or the same newest one the
/// update check names.
pub(crate) fn release_to_install(
    repo: &str,
    asset_glob: &str,
    channel: &str,
    settings: &Settings,
) -> Result<PortReleaseInfo, String> {
    let api = api_url(repo);
    if api.is_empty() {
        return Err(format!("Could not work out the release host for {repo}."));
    }
    let json = net::get_json(&api, Some(settings)).map_err(|error| {
        if error.contains("HTTP 404") || error.contains("HTTP 451") {
            "This project or its latest release is gone. Repositories like these get taken down. Nothing was installed."
                .to_owned()
        } else {
            error
        }
    })?;
    let releases = parse_releases_value(&json);
    if let Some(hit) = pick_release(&releases, asset_glob, channel) {
        return Ok(hit.info.clone());
    }
    // A pinned version can be older than the newest ones the host lists.
    let channel = channel.trim();
    if !channel.is_empty()
        && !channel.contains(['*', '?', '|'])
        && let Some((base, _)) = api.split_once('?')
        && let Ok(json) = net::get_json(&format!("{base}/tags/{channel}"), Some(settings))
        && let Some(item) = parse_releases_value(&Value::Array(vec![json])).pop()
    {
        return Ok(item.info);
    }
    let newest: Vec<&str> = releases
        .iter()
        .take(8)
        .map(|item| item.info.tag.as_str())
        .collect();
    Err(if newest.is_empty() {
        format!("{repo} has no releases yet, or its host returned none. Try again later.")
    } else if channel.is_empty() {
        format!(
            "No release of {repo} has a file this launcher knows how to install. The newest are: {}.",
            newest.join(", ")
        )
    } else {
        format!(
            "No release of {repo} matches \"{channel}\". The newest are: {}.",
            newest.join(", ")
        )
    })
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
    // victory-bogdy's makers keep their projects below a folder of their site.
    if let [host, folder @ "git", owner, name] = parts[..] {
        return Some((
            format!("{}/{folder}", host.to_ascii_lowercase()),
            owner.to_owned(),
            strip_git_suffix(name).to_owned(),
        ));
    }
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
        // Asking GitHub about a project of another host would find someone else's.
        host != "github.com" && host != "www.github.com"
    })
}

/// Where a project's open problem reports are asked for.
pub(crate) fn issues_api(repo: &str) -> Option<String> {
    let (host, owner, name) = try_parts(repo)?;
    if !is_gitea(repo) {
        return Some(format!(
            "https://api.github.com/repos/{owner}/{name}/issues?state=open&sort=updated&per_page=50"
        ));
    }
    // Radicle sites have no such list.
    (!host.contains("radicle")).then(|| {
        format!("https://{host}/api/v1/repos/{owner}/{name}/issues?state=open&type=issues&limit=50")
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

pub(crate) fn strip_git_suffix(text: &str) -> &str {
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
    // A pattern may hold several alternatives separated by '|' (e.g. a renamed release asset).
    for alternative in pattern.split('|') {
        let pat = alternative.replace('\\', "/");
        if pat.is_empty() {
            continue;
        }
        if let Some(prefix) = pat.strip_suffix("/**") {
            let start = format!("{}/", prefix.to_ascii_lowercase());
            if rel.to_ascii_lowercase().starts_with(&start) {
                return true;
            }
            continue;
        }
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        if wildcard_match(&rel, &pat) || wildcard_match(name, &pat) {
            return true;
        }
    }
    false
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
    let iso = store::local_iso(when);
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

    #[cfg(not(target_os = "macos"))]
    fn asset(name: &str, url: &str, size: u64) -> AssetChoice {
        AssetChoice {
            name: name.to_owned(),
            url: url.to_owned(),
            size,
            digest: None,
        }
    }

    #[test]
    fn the_update_check_asks_gta_hub_when_github_fails() {
        let release = |tag: &str, host: &str| {
            serde_json::json!({"tag_name": tag, "assets": [
                {"name": "ViceLauncher-Setup-99.0.0.exe", "browser_download_url": format!("https://{host}/setup.exe"), "size": 5},
                {"name": "ViceLauncher-99.0.0-linux-x86_64.tar.gz", "browser_download_url": format!("https://{host}/linux.tar.gz"), "size": 5},
                {"name": "ViceLauncher-99.0.0-macos-arm64.zip", "browser_download_url": format!("https://{host}/mac.zip"), "size": 5}
            ]})
        };
        let down = || Err::<Value, _>("HTTP 503".to_owned());
        let hub = |url: &str| url.starts_with("https://git.gtahub.st/api/v1/repos/LuckyHead11/");

        // GitHub answers: nobody else is asked.
        let info = app_release_from("latest", |url| {
            assert!(!hub(url));
            Ok(release("v99.0.0", "github.com"))
        });
        assert!(info.unwrap().asset_url.starts_with("https://github.com/"));

        let info = app_release_from("latest", |url| match url {
            _ if hub(url) => Ok(release("v99.0.0", "git.gtahub.st")),
            _ => down(),
        })
        .unwrap();
        assert!(info.available && info.asset_url.starts_with("https://git.gtahub.st/"));

        // Tags without files: the version is known, and there is a page instead of a download.
        let tags = |names: &'static [&'static str]| {
            move |url: &str| {
                if url.contains("/tags?") {
                    Ok(names
                        .iter()
                        .map(|name| serde_json::json!({"name": name}))
                        .collect())
                } else {
                    Err("HTTP 404".to_owned())
                }
            }
        };
        let info = app_release_from("latest", tags(&["v2.6.5", "v99.10.0", "v99.9.0", "vtest"]));
        let info = info.unwrap();
        assert!(info.available && info.asset_url.is_empty());
        assert_eq!(info.version, "v99.10.0");
        assert!(info.page_url.ends_with("/src/tag/v99.10.0"));
        assert!(
            !app_release_from("latest", tags(&["v2.6.5"]))
                .unwrap()
                .available
        );
        assert!(app_release_from("tags/v2.6.5", tags(&["v2.6.5"])).is_err());

        assert_eq!(
            app_release_from("latest", |_| down()).unwrap_err(),
            "HTTP 503"
        );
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

    // The Mac runs ARM and picks its package elsewhere.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn picks_the_windows_setup_installer_then_any_exe() {
        let assets = vec![
            asset("ViceLauncher-portable.exe", "https://x/portable", 1),
            asset("ViceLauncher-1.5-Setup.exe", "https://x/setup", 2),
        ];
        let picked = select_app_asset(&assets, false, &InstallKind::Installer).unwrap();
        assert_eq!(picked.name, "ViceLauncher-1.5-Setup.exe");
        assert_eq!(picked.url, "https://x/setup");
        assert_eq!(picked.size, 2);

        let plain = vec![asset("ViceLauncher.exe", "https://x/app", 3)];
        assert_eq!(
            select_app_asset(&plain, false, &InstallKind::Manual)
                .unwrap()
                .name,
            "ViceLauncher.exe"
        );
        let notes = [asset("notes.txt", "https://x/t", 1)];
        assert!(select_app_asset(&notes, false, &InstallKind::Installer).is_none());
    }

    // The Mac runs ARM and picks its package elsewhere.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn every_copy_picks_its_own_package_of_a_real_release() {
        let assets: Vec<AssetChoice> = [
            "SHA256SUMS-win-3.0.9.txt",
            "ViceLauncher-3.0.9-linux-aarch64.zip",
            "ViceLauncher-3.0.9-portable-win-arm64.zip",
            "ViceLauncher-3.0.9-linux-x86_64-SHA256SUMS.txt",
            "ViceLauncher-3.0.9-linux-x86_64.AppImage",
            "ViceLauncher-3.0.9-linux-x86_64.deb",
            "ViceLauncher-3.0.9-linux-x86_64.rpm",
            "ViceLauncher-3.0.9-linux-x86_64.tar.gz",
            "ViceLauncher-3.0.9-linux-x86_64.zip",
            "ViceLauncher-3.0.9-portable-win-x64.zip",
            "ViceLauncher-Setup-3.0.9.exe",
        ]
        .iter()
        .map(|name| asset(name, "https://x/", 1))
        .collect();
        let folder = InstallKind::Folder(PathBuf::from("app"));
        for (linux, copy, wanted) in [
            (
                false,
                &InstallKind::Installer,
                "ViceLauncher-Setup-3.0.9.exe",
            ),
            (false, &folder, "ViceLauncher-3.0.9-portable-win-x64.zip"),
            (
                true,
                &InstallKind::AppImage,
                "ViceLauncher-3.0.9-linux-x86_64.AppImage",
            ),
            (true, &folder, "ViceLauncher-3.0.9-linux-x86_64.zip"),
        ] {
            let picked = select_app_asset(&assets, linux, copy).unwrap();
            assert_eq!(picked.name, wanted);
        }
        // A folder never takes an installer instead.
        assert!(select_app_asset(&assets[10..], false, &folder).is_none());
        assert!(fits_processor("a-arm64.zip", true) && !fits_processor("a-x64.zip", true));
    }

    // The Mac runs ARM and picks its package elsewhere.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn picks_the_linux_asset_matching_the_install_kind() {
        let assets = vec![
            asset("ViceLauncher-1.5-linux-x86_64.AppImage", "https://x/a", 10),
            asset("ViceLauncher-1.5-linux-x86_64.tar.gz", "https://x/t", 11),
        ];
        assert_eq!(
            select_app_asset(&assets, true, &InstallKind::Manual)
                .unwrap()
                .name,
            "ViceLauncher-1.5-linux-x86_64.tar.gz"
        );
        assert_eq!(
            select_app_asset(&assets, true, &InstallKind::AppImage)
                .unwrap()
                .name,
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
    fn a_channel_takes_the_newest_release_carrying_the_package() {
        let list = releases(
            r#"[{"tag_name":"v1.3.1-rc.3-test1","assets":[{"name":"larp-v1.3.1-rc.3-test1-windows-nvidia-UPDATE.zip"}]},
                {"tag_name":"v1.3.1-linux-rc.2","assets":[{"name":"larp-v1.3.1-linux-rc.2-linux-FULL.zip"}]},
                {"tag_name":"v1.3.1-rc.2","assets":[{"name":"larp-v1.3.1-rc.2-windows-FULL.zip"}]},
                {"tag_name":"v1.3.0","assets":[{"name":"larp-v1.3.0-linux-linux-FULL.zip"}]}]"#,
        );
        let hit = pick_release(&list, "larp-*-linux-FULL.zip", "*").unwrap();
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
    fn a_renamed_download_does_not_hide_the_newest_release() {
        let glob = "larp-more-better-v*-universal.zip";
        let list = releases(
            r#"[{"tag_name":"v0.9.2","assets":[{"name":"LarpMoreBetter-0.9.2-dropin-from-0.9.1.zip"}]},
                {"tag_name":"v0.9.1","assets":[{"name":"LarpMoreBetter-0.9.1.zip"},{"name":"LarpMoreBetter-0.9.1-source.zip"},{"name":"SHA256SUMS.txt"}]},
                {"tag_name":"v0.6.3","assets":[{"name":"larp-more-better-v0.6.3-universal.zip"}]}]"#,
        );
        assert_eq!(pick_release(&list, glob, "").unwrap().info.tag, "v0.9.1");
        assert_eq!(
            release_file(&list[1].assets, glob).unwrap(),
            "LarpMoreBetter-0.9.1.zip"
        );
        // A pinned version is taken as it is.
        assert_eq!(
            pick_release(&list, glob, "v0.9.2").unwrap().info.tag,
            "v0.9.2"
        );

        // A fix for an older version came out last; numbering that started anew is followed.
        let order = releases(
            r#"[{"tag_name":"v0.8.4","assets":[{"name":"port-1.zip"}]},
                {"tag_name":"v0.9.1","assets":[{"name":"port-2.zip"}]},
                {"tag_name":"v2026.12.1","assets":[{"name":"port-3.zip"}]}]"#,
        );
        assert_eq!(
            pick_release(&order, "port-*.zip", "").unwrap().info.tag,
            "v0.9.1"
        );
        let program = ["SHA256SUMS.txt", "Darner-Setup.exe", "darner-2.exe"].map(str::to_owned);
        assert_eq!(
            release_file(&program, "darner.exe").unwrap(),
            "darner-2.exe"
        );

        // Another graphics card, system or project is not a renamed port.
        let other = releases(
            r#"[{"tag_name":"v4","assets":[{"name":"port-nvidia-4.zip"}]},
                {"tag_name":"v3","assets":[{"name":"port-linux-3.zip"}]},
                {"tag_name":"v2","assets":[{"name":"wallpapers.zip"}]},
                {"tag_name":"v1","assets":[{"name":"port-amd-1.zip"}]}]"#,
        );
        assert_eq!(
            pick_release(&other, "port-amd-*.zip", "").unwrap().info.tag,
            "v1"
        );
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
        assert!(!is_gitea("https://github.com/owner/name"));
        assert!(is_gitea("https://oceanport.site/owner/name"));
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
    fn a_port_in_parts_follows_its_makers_releases() {
        let asset = |name: &str| serde_json::json!({"name": name, "browser_download_url": format!("https://x/{name}")});
        let release = |tag: &str, names: &[&str]| serde_json::json!({"tag_name": tag, "assets": names.iter().map(|name| asset(name)).collect::<Vec<_>>()});
        let releases = parse_releases_value(&serde_json::json!([
            release(
                "v1.1.0-nvidia",
                &["SHA256SUMS.txt", "port-nvidia-1.1.0.zip.001"]
            ),
            release("launcher-v2.0", &["Launcher.exe"]),
            release(
                "v3.3.0",
                &[
                    "port-v3.3.0-x64.zip.002",
                    "port-v3.3.0-x64.zip.001",
                    "SHA256SUMS.txt"
                ]
            ),
            release("v3.2.0", &["port-v3.2.0-x64.zip.001", "SHA256SUMS.txt"]),
        ]));
        let build = newest_parts(&releases, "port-v*-x64.zip").unwrap();
        assert_eq!(
            (&*build.tag, &*build.name),
            ("v3.3.0", "port-v3.3.0-x64.zip")
        );
        assert_eq!(
            build.parts,
            [
                "https://x/port-v3.3.0-x64.zip.001",
                "https://x/port-v3.3.0-x64.zip.002"
            ]
        );
        assert!(version_in("v3.2.0-deluxe") < version_in("board:port-v3.10.0-x86-64.zip"));
        assert!(version_in("v3.2.0-deluxe") >= version_in("port-v3.2.0.zip"));
        assert_eq!(
            api_url("https://Site.xyz/git/owner/port"),
            "https://site.xyz/git/api/v1/repos/owner/port/releases?limit=50"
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
    fn short_matches_the_windows_labels() {
        assert_eq!(short(""), "unknown");
        assert_eq!(short("   "), "unknown");
        assert!(is_major_update("v3.3.0", "3.2.9"));
        assert!(is_major_update("4.0", "3.9.1"));
        assert!(!is_major_update("v3.3.2", "3.3.1"));
        assert_eq!(short("board:abcdef0123"), "abcdef0");
        assert_eq!(
            short("board:victory-bogdy-v3.1.0-windows-x64-x86-64-v3.zip"),
            "v3.1.0"
        );
        assert_eq!(short("BOARD:abcdef0123"), "abcdef0");
        assert_eq!(short("v1.3.1"), "v1.3.1");
        assert_eq!(short("V1.3.1-rc.2"), "V1.3.1-rc.2");
        assert_eq!(short("abcdef"), "abcdef");
        assert_eq!(
            update_detail("v1.2.0", "v1.3.0", true),
            "installed v1.2.0 · latest v1.3.0 · update available"
        );
        assert_eq!(
            update_detail("abc1234", "def5678", false),
            "installed abc1234 · latest def5678 · up to date"
        );
    }

    #[test]
    fn relative_dates_match_the_windows_labels() {
        // Noon in this PC's own time, so the day is the same everywhere.
        let noon = store::parse_iso_unix("2026-12-20T12:00:00Z").unwrap();
        let when = noon - vl_platform::clock::local_offset_seconds(noon);
        assert_eq!(relative_from_unix(when, when + 30), "1 min ago");
        assert_eq!(relative_from_unix(when, when + 5 * 60), "5 min ago");
        assert_eq!(relative_from_unix(when, when + 2 * 3600), "2 h ago");
        assert_eq!(relative_from_unix(when, when + 3 * 86_400), "3 d ago");
        assert_eq!(relative_from_unix(when, when + 30 * 86_400), "20 Dec");
        assert_eq!(relative_date("not a date"), "");
    }
}
/// Run by hand with `VL_UPDATE_SCRIPT` set to a file; an installer cannot run in a test.
#[test]
fn only_a_copy_from_the_installer_is_installed() {
    let dir = std::env::temp_dir().join(format!("vl-installed-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("ViceLauncher.exe");
    assert!(!was_installed(&exe));
    fs::write(dir.join("unins000.exe"), "").unwrap();
    assert!(was_installed(&exe));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(target_os = "windows")]
#[test]
fn the_update_script_waits_installs_and_starts_again() {
    let text = windows_update_script(
        4321,
        Some(Path::new("C:/T 100%/setup.exe")),
        Path::new("C:/A/ViceLauncher.exe"),
    );
    let wait = text.find("PID eq 4321").expect("waits");
    let install = text
        .find("start /wait \"\" \"C:/T 100%%/setup.exe\" /VERYSILENT")
        .expect("installs");
    let again = text
        .find("start \"\" \"C:/A/ViceLauncher.exe\"")
        .expect("starts again");
    assert!(wait < install && install < again);
    // A folder that was swapped already only waits and starts.
    let text_only = windows_update_script(4321, None, Path::new("C:/A/ViceLauncher.exe"));
    assert!(text_only.contains("PID eq 4321") && !text_only.contains("VERYSILENT"));
    assert!(text_only.ends_with("start \"\" \"C:/A/ViceLauncher.exe\"\r\n"));
    if let Some(path) = std::env::var_os("VL_UPDATE_SCRIPT") {
        fs::write(path, text).expect("written");
    }
}
