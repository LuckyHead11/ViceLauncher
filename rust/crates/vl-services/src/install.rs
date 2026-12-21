//! Install, update, uninstall, launch and stop engines (ported from the C# client).

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::progress::Reporter;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};
use vl_core::recipe::{FlagSpec, PrepFile, Recipe};
use vl_core::settings::Settings;
use zip::ZipArchive;

const EXPECTED_GAME_EXE_BYTES: u64 = 120_181_760;
const MIN_GAME_EXE_BYTES: u64 = 50 << 20;
const KNOWN_GAME_EXES: [&str; 3] = ["game_scarlett_master.exe", "GTA6.exe", "Default.exe"];
const PROTECTED_NAMES: [&str; 9] = [
    "lost+found",
    "config.msi",
    "system volume information",
    "$recycle.bin",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "dumpstack.log.tmp",
    "thumbs.db",
];

// ---------------------------------------------------------------------------------------- state

fn get_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn state_phase(value: &Value) -> String {
    get_text(value, "phase")
        .filter(|phase| !phase.trim().is_empty())
        .unwrap_or_else(|| "NotInstalled".to_owned())
}

fn is_ready_phase(phase: &str) -> bool {
    matches!(phase, "Ready" | "Running" | "Stopped")
}

fn state_can_launch(state: &Value) -> bool {
    let phase = state_phase(state);
    if !is_ready_phase(&phase) {
        return false;
    }
    get_text(state, "exe")
        .map(|exe| !exe.trim().is_empty() && Path::new(&exe).is_file())
        .unwrap_or(false)
}

fn update_state(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    keys: &[(&str, Value)],
) -> Result<(), String> {
    crate::store::update_state(local_root, settings, port_id, keys)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn map_setting(settings: &Settings, key: &str, port_id: &str) -> String {
    settings
        .raw(key)
        .and_then(Value::as_object)
        .and_then(|map| {
            map.get(port_id).or_else(|| {
                map.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(port_id))
                    .map(|(_, v)| v)
            })
        })
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

// ---------------------------------------------------------------------------------------- log

struct InstallLog<'a> {
    progress: &'a Reporter,
    file: Option<File>,
}

impl<'a> InstallLog<'a> {
    fn new(progress: &'a Reporter, path: &Path) -> Self {
        let file = OpenOptions::new().create(true).append(true).open(path).ok();
        Self { progress, file }
    }

    fn line(&mut self, text: impl AsRef<str>) {
        let text = text.as_ref();
        if let Some(file) = self.file.as_mut() {
            let _ = writeln!(file, "{text}");
        }
        self.progress.log(text);
    }

    fn progress(&self, percent: Option<f64>, detail: impl Into<String>) {
        self.progress.progress(percent, detail);
    }

    fn download(
        &mut self,
        url: &str,
        dest: &Path,
        settings: &Settings,
        expected: u64,
    ) -> Result<(), String> {
        let reporter = self.progress;
        let mut last_error = String::new();
        for attempt in 1..=3 {
            let mut last_pct = -5.0_f64;
            let mut last_bucket = u64::MAX;
            let result = crate::net::download_to(url, dest, Some(settings), &mut |done, total| {
                let total = total
                    .filter(|value| *value > 0)
                    .or_else(|| (expected > 0).then_some(expected));
                if let Some(total) = total {
                    let pct = (done as f64 * 100.0 / total as f64).clamp(0.0, 100.0);
                    if pct - last_pct >= 1.0 {
                        last_pct = pct;
                        reporter.progress(
                            Some(pct),
                            format!("Downloading — {} of {}", megabytes(done), megabytes(total)),
                        );
                    }
                } else {
                    let bucket = done / (1024 * 1024);
                    if bucket != last_bucket {
                        last_bucket = bucket;
                        reporter.progress(None, format!("Downloading — {}", megabytes(done)));
                    }
                }
            });
            match result {
                Ok(()) => return Ok(()),
                Err(error) => {
                    last_error = error;
                    if attempt < 3 {
                        self.line(format!(
                            "Download interrupted ({last_error}); retrying {} of 3.",
                            attempt + 1
                        ));
                        thread::sleep(Duration::from_secs(2 * attempt as u64));
                    }
                }
            }
        }
        self.line(format!("Download failed after 3 attempts: {last_error}"));
        Err(format!(
            "The download connection failed after 3 attempts: {last_error}"
        ))
    }
}

fn megabytes(bytes: u64) -> String {
    let value = bytes as f64;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", value / 1024.0 / 1024.0 / 1024.0)
    } else {
        format!("{:.1} MB", value / 1024.0 / 1024.0)
    }
}

// ---------------------------------------------------------------------------------------- install

/// Installs or updates one port. Keeps `state.json` and `<port>/app`, `game`, `archive`, `logs` in sync.
pub fn install(
    local_root: &Path,
    _assets: Option<&AssetLayout>,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    if id.is_empty() {
        return Err("A port id is required.".to_owned());
    }
    crate::store::ensure_port_dirs(local_root, settings, id);
    let log_path = crate::store::logs_dir(local_root, settings, id).join("install.log");
    let mut log = InstallLog::new(progress, &log_path);

    let state = crate::store::load_state(local_root, settings, id);
    let previous_phase = state_phase(&state);
    let was_runnable = is_ready_phase(&previous_phase) && state_can_launch(&state);

    let game_folder_raw = settings
        .game_folder()
        .map(str::trim)
        .filter(|folder| !folder.is_empty())
        .map(str::to_owned);
    let game_root = game_folder_raw
        .as_deref()
        .map(crate::store::expand_env)
        .map(PathBuf::from)
        .filter(|path| path.is_dir());

    let validation = (|| -> Result<(), String> {
        if recipe.source.kind.trim() == "url" {
            // A hosted file needs no repository, only its URL.
        } else if matches!(recipe.source.kind.trim(), "git" | "release")
            && recipe.repo.trim().is_empty()
        {
            return Err(
                "This build is private: its author publishes no repository or download, so the launcher cannot install it. Open its page for a link the author offers."
                    .to_owned(),
            );
        }
        if game_root.is_none() {
            return Err("No GTA VI folder selected.".to_owned());
        }
        Ok(())
    })();

    if let Err(error) = validation {
        log.line(format!("FAILED: {error}"));
        let phase = if was_runnable {
            previous_phase
        } else {
            "Failed".to_owned()
        };
        let _ = update_state(
            local_root,
            settings,
            id,
            &[
                ("lastError", Value::String(error.clone())),
                ("phase", Value::String(phase)),
            ],
        );
        return Err(error);
    }

    if let Err(error) = update_state(
        local_root,
        settings,
        id,
        &[("phase", Value::String("Fetching".to_owned()))],
    ) {
        log.line(format!("FAILED: {error}"));
        return Err(error);
    }

    log.line(format!("Installing {id} from {}", recipe.repo.trim()));
    let game_root = game_root.expect("validated above");
    let game_root_raw = game_folder_raw.expect("validated above");

    let result = run_install(
        local_root,
        settings,
        id,
        recipe,
        &game_root_raw,
        &game_root,
        &state,
        &mut log,
    );

    match result {
        Ok(outcome) => {
            let snapshot = outcome.snapshot;
            update_state(
                local_root,
                settings,
                id,
                &[
                    ("phase", Value::String("Ready".to_owned())),
                    ("lastError", Value::Null),
                    ("installedAt", Value::String(crate::store::now_iso())),
                    ("gameRoot", Value::String(game_root_raw)),
                    ("exe", outcome.exe.map(Value::String).unwrap_or(Value::Null)),
                    (
                        "workDir",
                        outcome.work_dir.map(Value::String).unwrap_or(Value::Null),
                    ),
                    (
                        "installedRef",
                        outcome
                            .installed_ref
                            .clone()
                            .map(Value::String)
                            .unwrap_or(Value::Null),
                    ),
                    ("refKind", Value::String(outcome.ref_kind)),
                    ("snapshot", snapshot),
                ],
            )?;
            log.progress(Some(100.0), "Ready");
            log.line("Install finished.");
            let was_installed = is_ready_phase(&previous_phase) && was_runnable;
            let verb = if was_installed {
                "Updated"
            } else {
                "Installed"
            };
            Ok(match outcome.installed_ref.as_deref() {
                Some(reference) if !reference.is_empty() => {
                    format!("{verb} {id} ({reference})")
                }
                _ => format!("{verb} {id}"),
            })
        }
        Err(error) => {
            let phase = if was_runnable {
                previous_phase
            } else {
                "Failed".to_owned()
            };
            log.line(format!("FAILED: {error}"));
            let _ = update_state(
                local_root,
                settings,
                id,
                &[
                    ("lastError", Value::String(error.clone())),
                    ("phase", Value::String(phase)),
                ],
            );
            Err(error)
        }
    }
}

struct InstallOutcome {
    installed_ref: Option<String>,
    ref_kind: String,
    exe: Option<String>,
    work_dir: Option<String>,
    snapshot: Value,
}

#[allow(clippy::too_many_arguments)]
fn run_install(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    game_root_raw: &str,
    game_root: &Path,
    state: &Value,
    log: &mut InstallLog<'_>,
) -> Result<InstallOutcome, String> {
    crate::store::ensure_port_dirs(local_root, settings, port_id);
    let app = crate::store::app_dir(local_root, settings, port_id);
    let game_dir = crate::store::game_dir(local_root, settings, port_id);
    let _archive = crate::store::archive_dir(local_root, settings, port_id);

    // 1. the game tree, hardlinked into the workspace
    let snapshot_empty = state
        .get("snapshot")
        .and_then(Value::as_array)
        .map(Vec::is_empty)
        .unwrap_or(true);
    let game_dir_empty = fs::read_dir(&game_dir)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true);
    let old_game_root = get_text(state, "gameRoot").unwrap_or_default();
    let mut snapshot = state.get("snapshot").cloned().unwrap_or_else(|| json!([]));

    if snapshot_empty || game_dir_empty || !old_game_root.eq_ignore_ascii_case(game_root_raw) {
        log.progress(None, "Linking game files");
        if game_dir.exists() {
            clear_dir(&game_dir)?;
        }
        fs::create_dir_all(&game_dir)
            .map_err(|error| format!("{}: {error}", game_dir.display()))?;

        let result = link_game_files(game_root, &game_dir, &recipe.writable, &mut |done| {
            log.progress(None, format!("Linking game files · {done}"));
        })?;
        log.line(format!(
            "Linked {} files, copied {} of {}.",
            result.linked, result.copied, result.total
        ));
        if result.copied > 0 {
            log.line(format!(
                "Copied {} file(s) instead of linking — that uses real disk space.",
                result.copied
            ));
        }
        if result.skipped > 0 {
            log.line(format!(
                "Skipped {} protected or unreadable file(s).",
                result.skipped
            ));
        }
        snapshot = serde_json::to_value(snapshot_dir(game_root))
            .map_err(|error| format!("could not store the game snapshot: {error}"))?;
    }

    // 2. the port itself
    let kind = recipe.source.kind.trim();
    let (installed_ref, ref_kind) = match kind {
        "url" => (
            Some(install_url(local_root, settings, port_id, recipe, log)?),
            "url".to_owned(),
        ),
        "release" => (
            Some(install_release(local_root, settings, port_id, recipe, log)?),
            "release".to_owned(),
        ),
        "git" => {
            install_git(local_root, settings, port_id, recipe, log)?;
            (run_git_head(&app), "git".to_owned())
        }
        "manual" => {
            return Err("This port has no automatic install; open its repository.".to_owned());
        }
        other => {
            return Err(format!("Unknown source type '{other}' in the recipe."));
        }
    };

    // 3. whatever the project needs before it runs
    prep(settings, recipe, &app, &game_dir, log)?;

    let exe = resolve_port_path(local_root, settings, port_id, &recipe.run.exe)
        .map(|path| path.to_string_lossy().into_owned());
    let work_dir = resolve_port_path(local_root, settings, port_id, &recipe.run.working_dir)
        .map(|path| path.to_string_lossy().into_owned());

    Ok(InstallOutcome {
        installed_ref,
        ref_kind,
        exe,
        work_dir,
        snapshot,
    })
}

fn resolve_port_path(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    relative: &str,
) -> Option<PathBuf> {
    if relative.trim().is_empty() {
        return None;
    }
    let port = crate::store::port_dir(local_root, settings, port_id);
    let app = crate::store::app_dir(local_root, settings, port_id);
    let replaced = relative
        .replace("{port}", &port.to_string_lossy())
        .replace("{app}", &app.to_string_lossy());
    let replaced = if cfg!(windows) {
        replaced
    } else {
        replaced.replace('\\', "/")
    };
    let path = PathBuf::from(replaced);
    Some(if path.is_absolute() {
        path
    } else {
        port.join(path)
    })
}

fn dest_dir(local_root: &Path, settings: &Settings, port_id: &str, recipe: &Recipe) -> PathBuf {
    if recipe.source.dest.trim().eq_ignore_ascii_case("game") {
        crate::store::game_dir(local_root, settings, port_id)
    } else {
        crate::store::app_dir(local_root, settings, port_id)
    }
}

fn install_url(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<String, String> {
    let address = recipe.source.url.trim();
    if address.is_empty() || !address.contains("://") {
        return Err("This port has no download address in its recipe.".to_owned());
    }
    let mut name = file_name_from_url(address);
    if name.trim().is_empty() {
        name = format!("{port_id}.zip");
    }

    let archive = crate::store::archive_dir(local_root, settings, port_id);
    fs::create_dir_all(&archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    let file = archive.join(&name);
    let expected = normalize_sha256(&recipe.source.sha256);

    let reuse = file.is_file()
        && expected
            .as_deref()
            .is_some_and(|digest| digest_matches(&file, digest));
    if reuse {
        log.line("Using the archived copy.");
    } else {
        log.progress(None, format!("Downloading {name}"));
        log.download(address, &file, settings, 0)?;
    }

    if let Some(expected) = expected.as_deref()
        && !digest_matches(&file, expected)
    {
        let _ = fs::remove_file(&file);
        return Err(
            "The download does not match the checksum its recipe carries. Nothing was installed."
                .to_owned(),
        );
    }
    log.line(if expected.is_some() {
        "SHA-256 matches the recipe."
    } else {
        "Downloaded; the recipe carries no checksum."
    });

    let dest = dest_dir(local_root, settings, port_id, recipe);
    fs::create_dir_all(&dest).map_err(|error| format!("{}: {error}", dest.display()))?;

    if is_zip(&name) {
        log.progress(None, format!("Extracting {name}"));
        extract_flat(&file, &dest, log)?;
    } else {
        log.progress(None, format!("Placing {name}"));
        place_single(&file, &dest, &name)?;
    }
    Ok(format!("board:{name}"))
}

fn install_release(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<String, String> {
    let pinned = map_setting(settings, "portVersions", port_id);
    let preferred = map_setting(settings, "portAssets", port_id);
    let tag_glob = if pinned.is_empty() {
        recipe
            .source
            .extra
            .get("tag")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned()
    } else {
        pinned
    };
    let asset = resolve_release(
        &recipe.repo,
        &recipe.source.asset,
        &tag_glob,
        &preferred,
        settings,
    )?;
    let _ = (&asset.notes, &asset.html_url);
    log.line(format!(
        "Release asset: {} ({})",
        asset.name,
        megabytes(asset.size)
    ));

    let archive = crate::store::archive_dir(local_root, settings, port_id);
    fs::create_dir_all(&archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    let file_name = Path::new(&asset.name)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(&asset.name)
        .to_owned();
    let file = archive.join(&file_name);

    let was_cached = fs::metadata(&file)
        .map(|meta| meta.len() == asset.size)
        .unwrap_or(false);
    if was_cached {
        log.line("Using the archived copy.");
    } else {
        log.progress(None, format!("Downloading {}", asset.name));
        log.download(&asset.url, &file, settings, asset.size)?;
    }

    let downloaded_len = fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
    if asset.size > 0 && downloaded_len != asset.size {
        let _ = fs::remove_file(&file);
        return Err(format!(
            "The download is incomplete ({downloaded_len} of {} bytes). Nothing was installed.",
            asset.size
        ));
    }

    let digest = asset
        .digest
        .as_deref()
        .map(str::trim)
        .filter(|digest| !digest.is_empty());
    if let Some(digest) = digest {
        if !digest_matches(&file, digest) {
            if was_cached {
                log.line("The archived copy does not match the published checksum; downloading it again.");
                let _ = fs::remove_file(&file);
                log.progress(None, format!("Downloading {}", asset.name));
                log.download(&asset.url, &file, settings, asset.size)?;
            }
            if !digest_matches(&file, digest) {
                let _ = fs::remove_file(&file);
                return Err(
                    "The downloaded file does not match the checksum GitHub publishes for this release. Nothing was installed — try again, and do not run that file by hand."
                        .to_owned(),
                );
            }
        }
        log.line("SHA-256 matches the published digest.");
    } else {
        log.line("No published checksum for this asset; size only.");
    }

    let dest = dest_dir(local_root, settings, port_id, recipe);
    fs::create_dir_all(&dest).map_err(|error| format!("{}: {error}", dest.display()))?;

    if is_zip(&asset.name) {
        log.progress(None, format!("Extracting {}", asset.name));
        extract_flat(&file, &dest, log)?;
    } else {
        log.progress(None, format!("Placing {}", asset.name));
        place_single(&file, &dest, &file_name)?;
    }
    Ok(asset.tag)
}

fn place_single(file: &Path, dest: &Path, name: &str) -> Result<(), String> {
    let target = dest.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        remove_path(&target)?;
    }
    fs::copy(file, &target)
        .map(|_| ())
        .map_err(|error| format!("{}: {error}", target.display()))
}

fn is_zip(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

fn file_name_from_url(url: &str) -> String {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let without_query = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);
    without_query
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn install_git(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    log.progress(None, "Checking git");
    let app = crate::store::app_dir(local_root, settings, port_id);
    fs::create_dir_all(&app).map_err(|error| format!("{}: {error}", app.display()))?;
    if recipe.repo.trim().is_empty() {
        return Err(
            "This port has no repository to clone. Open its page, or set a repository link in Tools."
                .to_owned(),
        );
    }
    let url = clone_url(recipe);
    if url.trim().is_empty() || url.to_ascii_lowercase().contains("github.com/.git") {
        return Err(
            "This port has no repository to clone. Open its page, or set a repository link in Tools."
                .to_owned(),
        );
    }
    let has_git = app.join(".git").is_dir() && app.join(".git").join("HEAD").is_file();
    log.progress(
        None,
        if has_git {
            "Updating source".to_owned()
        } else {
            format!("Cloning {}", recipe.repo.trim())
        },
    );

    if !has_git {
        clear_dir(&app)?;
    }
    let mut env = BTreeMap::new();
    env.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());

    if has_git {
        let reset = ["reset", "--hard", "-q", "HEAD"].map(str::to_owned);
        if let Err(error) =
            run_argv_streaming("git", &reset, &app, &env, &mut |line| log.line(line))
        {
            log.line(format!("Could not reset the checkout: {error}"));
        }
    }

    let argv: Vec<String> = if has_git {
        vec!["pull".to_owned(), "--ff-only".to_owned()]
    } else {
        vec![
            "clone".to_owned(),
            "--depth".to_owned(),
            "1".to_owned(),
            "--branch".to_owned(),
            recipe.branch.trim().to_owned(),
            url,
            app.to_string_lossy().into_owned(),
        ]
    };
    let code = run_argv_streaming("git", &argv, &app, &env, &mut |line| log.line(line))?;
    if code != 0 {
        if let Err(error) = clear_dir(&app) {
            log.line(format!("Could not clear the checkout: {error}"));
        }
        return Err(format!(
            "git exited with {code}. The checkout was cleared; Retry starts clean."
        ));
    }
    Ok(())
}

fn clone_url(recipe: &Recipe) -> String {
    if let Some(clone) = recipe
        .extra
        .get("clone")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let trimmed = clone.trim_end_matches('/');
        return if trimmed.to_ascii_lowercase().ends_with(".git") {
            trimmed.to_owned()
        } else {
            format!("{trimmed}.git")
        };
    }
    let repo = recipe.repo.trim().trim_end_matches('/');
    if repo.is_empty() {
        return String::new();
    }
    if repo.to_ascii_lowercase().starts_with("rad:") {
        let raw = repo[4..].trim();
        let (id, host) = match raw.split_once('@') {
            Some((id, host)) => {
                let host = host.trim();
                (
                    id.trim(),
                    if host.is_empty() {
                        "iris.radicle.network"
                    } else {
                        host
                    },
                )
            }
            None => (raw, "iris.radicle.network"),
        };
        if id.is_empty() {
            return String::new();
        }
        return format!("https://{host}/rad:{id}.git");
    }
    let has_scheme = repo.contains("://");
    let is_forge_path = if has_scheme {
        false
    } else {
        let parts: Vec<&str> = repo.split('/').filter(|part| !part.is_empty()).collect();
        parts.len() >= 3 && parts[0].contains('.')
    };
    let base = if has_scheme {
        repo.to_owned()
    } else if is_forge_path {
        format!("https://{repo}")
    } else {
        format!("https://github.com/{repo}")
    };
    if base.to_ascii_lowercase().ends_with(".git") {
        base
    } else {
        format!("{base}.git")
    }
}

fn run_git_head(app: &Path) -> Option<String> {
    let env = BTreeMap::from([("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned())]);
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(app)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .envs(&env)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

// ---------------------------------------------------------------------------------------- prep

/// Writes the small helper files a recipe carries (launcher scripts, game-dir.txt, ...).
/// Also runs before launch so an updated recipe repairs scripts written by an older install.
fn write_recipe_files(
    app: &Path,
    recipe: &Recipe,
    game_dir: &Path,
    game_exe: Option<&str>,
) -> Vec<String> {
    let port_root = app.parent().unwrap_or(app);
    let game_text = game_dir.to_string_lossy();
    let port_text = port_root.to_string_lossy();
    let mut warnings = Vec::new();
    for file in &recipe.files {
        if file.path.trim().is_empty() {
            continue;
        }
        let Some(target) = safe_join(app, &file.path) else {
            warnings.push(format!("Skipping unsafe recipe file path {}.", file.path));
            continue;
        };
        if let Some(parent) = target.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            warnings.push(format!("{}: {error}", parent.display()));
            continue;
        }
        let text = file
            .text
            .replace("{game}", &game_text)
            .replace("{gameExe}", game_exe.unwrap_or(""))
            .replace("{port}", &port_text);
        if let Err(error) = fs::write(&target, text) {
            warnings.push(format!("{}: {error}", target.display()));
        }
    }
    warnings
}

fn prep(
    settings: &Settings,
    recipe: &Recipe,
    app: &Path,
    game_dir: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let game_exe = find_game_exe(game_dir).map(|path| path.to_string_lossy().into_owned());
    for warning in write_recipe_files(app, recipe, game_dir, game_exe.as_deref()) {
        log.line(warning);
    }

    fetch_prep_files(app, recipe, settings, log)?;

    let kind = recipe.prep.kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "" | "none" => Ok(()),
        "cargo" => prep_cargo(settings, recipe, app, log),
        "setup-cmd" => prep_setup_cmd(recipe, app, game_dir, log),
        _ => Err(format!(
            "This port needs a '{kind}' build step, which this launcher build cannot run yet."
        )),
    }
}

fn command_succeeds(program: &str, args: &[&str]) -> bool {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn find_cargo() -> Option<String> {
    if command_succeeds("cargo", &["--version"]) {
        return Some("cargo".to_owned());
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    let local = home.join(".cargo").join("bin").join("cargo.exe");
    local
        .is_file()
        .then(|| local.to_string_lossy().into_owned())
}

fn find_mingw_gcc() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("x86_64-w64-mingw32-gcc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Packages"),
        );
    }
    roots.push(PathBuf::from(r"C:\msys64\mingw64\bin"));
    roots.push(PathBuf::from(r"C:\mingw64\bin"));
    for root in roots {
        let direct = root.join("x86_64-w64-mingw32-gcc.exe");
        if direct.is_file() {
            return Some(direct);
        }
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let candidate = entry
                    .path()
                    .join("mingw64")
                    .join("bin")
                    .join("x86_64-w64-mingw32-gcc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn cargo_jobs(ram_gb: i32) -> usize {
    let cores = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(4)
        .max(1);
    let by_ram = ((ram_gb.max(0) as usize) / 8).max(1);
    cores.min(by_ram).max(1)
}

fn cargo_build_argv(prep_args: &str, jobs: usize) -> Vec<String> {
    let mut extra = prep_args.trim().to_owned();
    if !extra.contains("--jobs") && !extra.contains(" -j") {
        extra = format!("{extra} --jobs {jobs}").trim().to_owned();
    }
    let mut argv = vec!["build".to_owned()];
    if !extra.contains("--profile") {
        argv.push("--release".to_owned());
    }
    argv.extend(extra.split_whitespace().map(str::to_owned));
    argv
}

fn prep_build_env(
    kind: &str,
    app: &Path,
    log: &mut InstallLog<'_>,
) -> (BTreeMap<String, String>, bool) {
    let mut env = BTreeMap::new();
    let cargo = find_cargo();
    let gcc = find_mingw_gcc();
    let gnu_ready = cargo.as_deref().is_some_and(|cargo| {
        command_succeeds(cargo, &["+stable-x86_64-pc-windows-gnu", "--version"])
    });
    if let (Some(gcc), true) = (gcc, gnu_ready)
        && let Some(mingw_bin) = gcc.parent()
    {
        let old_path = std::env::var("PATH").unwrap_or_default();
        let joined = std::env::join_paths(
            std::iter::once(mingw_bin.to_path_buf()).chain(std::env::split_paths(&old_path)),
        )
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|_| format!("{};{old_path}", mingw_bin.display()));
        env.insert(
            "RUSTUP_TOOLCHAIN".to_owned(),
            "stable-x86_64-pc-windows-gnu".to_owned(),
        );
        env.insert("PATH".to_owned(), joined);
        env.insert(
            "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER".to_owned(),
            gcc.to_string_lossy().into_owned(),
        );
        log.line(format!(
            "Building with Rust's GNU toolchain via {}.",
            gcc.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("mingw gcc")
        ));
        if kind == "setup-cmd"
            && let Ok(entries) = fs::read_dir(app)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if ext != "ps1" && ext != "cmd" {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(&path)
                    && text.contains("x86_64-pc-windows-msvc")
                {
                    let patched = text.replace("x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu");
                    if fs::write(&path, patched).is_ok() {
                        log.line(format!(
                                "Auto-fix: {} pinned the MSVC target; switched to the GNU target for this PC.",
                                path.file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or("script")
                            ));
                    }
                }
            }
        }
        return (env, true);
    }
    (env, false)
}

fn prep_cargo(
    settings: &Settings,
    recipe: &Recipe,
    app: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    log.progress(None, "Checking Rust");
    let Some(cargo) = find_cargo() else {
        return Err(
            "Rust is not installed. Install it from https://rustup.rs, then press Retry install."
                .to_owned(),
        );
    };
    let (mut env, _gnu) = prep_build_env("cargo", app, log);
    if !command_succeeds(&cargo, &["--version"]) {
        return Err(
            "Rust's cargo could not be started. Install Rust from https://rustup.rs, then press Retry install."
                .to_owned(),
        );
    }
    if recipe.prep.dxc {
        log.progress(None, "Checking the DirectX Shader Compiler");
        let Some(dxc) = crate::deps::find_dxc() else {
            return Err(
                "This port's build needs the DirectX Shader Compiler (dxc.exe), and it could not be found. Install the Windows SDK, or set DXC to a dxc.exe path.".to_owned(),
            );
        };
        env.insert("DXC".to_owned(), dxc.to_string_lossy().into_owned());
        if let Some(dir) = dxc.parent() {
            let old_path = env
                .get("PATH")
                .cloned()
                .or_else(|| std::env::var("PATH").ok())
                .unwrap_or_default();
            let joined = std::env::join_paths(
                std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&old_path)),
            )
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|_| format!("{};{old_path}", dir.display()));
            env.insert("PATH".to_owned(), joined);
        }
    }
    env.insert(
        "CARGO_TARGET_DIR".to_owned(),
        app.join("target").to_string_lossy().into_owned(),
    );
    let rig = crate::score::detect_rig(settings.string("gpuAdapter"));
    let jobs = cargo_jobs(rig.ram_gb);
    let argv = cargo_build_argv(&recipe.prep.args, jobs);
    log.progress(None, "Building with cargo");
    log.line(format!("cargo {}", argv.join(" ")));
    let code = run_argv_streaming(&cargo, &argv, app, &env, |line| {
        let short: String = line.chars().take(90).collect();
        if !short.trim().is_empty() {
            log.progress(None, short);
        }
        log.line(line);
    })?;
    if code != 0 {
        return Err(format!("cargo exited with {code}. See the log."));
    }
    Ok(())
}

fn prep_setup_cmd(
    recipe: &Recipe,
    app: &Path,
    game_dir: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let setup = app.join("Setup.cmd");
    if !setup.is_file() {
        return Err("Setup.cmd is missing from the source.".to_owned());
    }
    let (env, _gnu) = prep_build_env("setup-cmd", app, log);
    let game_exe = find_game_exe(game_dir)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let port_dir = app.parent().unwrap_or(app);
    let args = recipe
        .prep
        .args
        .replace("{game}", &game_dir.to_string_lossy())
        .replace("{gameExe}", &game_exe)
        .replace("{port}", &port_dir.to_string_lossy());
    log.progress(None, "Running Setup.cmd");
    log.line(if args.trim().is_empty() {
        "Setup.cmd".to_owned()
    } else {
        format!("Setup.cmd {args}")
    });
    #[cfg(target_os = "windows")]
    {
        let command_line = format!("/c \"Setup.cmd {args} < NUL\"");
        let code = run_argv_streaming_raw("cmd.exe", &command_line, app, &env, |line| {
            log.line(line);
        })?;
        if code != 0 {
            return Err(format!("Setup.cmd exited with {code}. See the log."));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (&setup, &env);
        Err("Setup.cmd builds require Windows.".to_owned())
    }
}

fn fetch_prep_files(
    app: &Path,
    recipe: &Recipe,
    settings: &Settings,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    for file in &recipe.prep.files {
        let rel = file.path.trim();
        if rel.is_empty() || file.url.trim().is_empty() {
            continue;
        }
        if prep_file_windows_only(file) && vl_platform::current_os() != vl_platform::Os::Windows {
            continue;
        }
        let Some(target) = safe_join(app, rel) else {
            log.line(format!("Skipping unsafe prep file path {rel}."));
            continue;
        };
        let name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(rel)
            .to_owned();
        let expected = normalize_sha256(&file.sha256);
        if expected
            .as_deref()
            .is_some_and(|digest| digest_matches(&target, digest))
        {
            log.line(format!("{name} is already there and matches its checksum."));
            continue;
        }
        log.progress(None, format!("Fetching {name}"));
        log.line(format!(
            "Fetching {name}, which this port supplies separately from its source."
        ));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        log.progress(None, format!("Downloading {name}"));
        log.download(file.url.trim(), &target, settings, 0)?;
        if let Some(expected) = expected.as_deref() {
            if !digest_matches(&target, expected) {
                let _ = fs::remove_file(&target);
                return Err(format!(
                    "{name} did not match the checksum this port publishes for it. The file was deleted."
                ));
            }
            log.line("SHA-256 matches the published digest.");
        }
    }
    Ok(())
}

fn prep_file_windows_only(file: &PrepFile) -> bool {
    file.extra
        .get("windowsOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------- archive

fn extract_flat(zip_path: &Path, dest: &Path, log: &mut InstallLog<'_>) -> Result<(), String> {
    let temp = PathBuf::from(format!(
        "{}.extract",
        dest.to_string_lossy().trim_end_matches(['/', '\\'])
    ));
    if fs::symlink_metadata(&temp).is_ok() {
        remove_path(&temp)?;
    }
    fs::create_dir_all(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;

    let result = (|| -> Result<(), String> {
        let file =
            File::open(zip_path).map_err(|error| format!("{}: {error}", zip_path.display()))?;
        let mut archive =
            ZipArchive::new(file).map_err(|error| format!("{}: {error}", zip_path.display()))?;
        let mut skipped = 0usize;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| format!("{}: {error}", zip_path.display()))?;
            let raw_name = entry.name().to_owned();
            let Some(rel) = safe_zip_rel(&raw_name) else {
                skipped += 1;
                continue;
            };
            if is_junk_zip_entry(&rel, &raw_name) {
                continue;
            }
            let target = temp.join(&rel);
            if entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\') {
                fs::create_dir_all(&target)
                    .map_err(|error| format!("{}: {error}", target.display()))?;
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            let mut output =
                File::create(&target).map_err(|error| format!("{}: {error}", target.display()))?;
            io::copy(&mut entry, &mut output)
                .map_err(|error| format!("{}: {error}", target.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Some(mode) = entry.unix_mode() {
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o777));
                }
            }
        }
        if skipped > 0 {
            log.line(format!("Skipped {skipped} unsafe path(s) in the archive."));
        }

        // A zip that wraps everything in one folder gets flattened, so exe paths in recipes stay true.
        let entries: Vec<PathBuf> = fs::read_dir(&temp)
            .map_err(|error| format!("{}: {error}", temp.display()))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        let source = if entries.len() == 1 && entries[0].is_dir() {
            log.line(format!(
                "Flattening {} into the port folder.",
                entries[0]
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("folder")
            ));
            entries[0].clone()
        } else {
            temp.clone()
        };

        let source_entries: Vec<PathBuf> = fs::read_dir(&source)
            .map_err(|error| format!("{}: {error}", source.display()))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        for entry in source_entries {
            let name = entry
                .file_name()
                .ok_or_else(|| format!("invalid archive entry {}", entry.display()))?;
            let target = dest.join(name);
            if fs::symlink_metadata(&target).is_ok() {
                remove_path(&target)?;
            }
            if let Err(error) = fs::rename(&entry, &target) {
                // On a filesystem that refuses renames, fall back to a bounded copy and delete.
                copy_path(&entry, &target).map_err(|copy_error| {
                    format!(
                        "{}: {error}; {}: {copy_error}",
                        entry.display(),
                        target.display()
                    )
                })?;
                remove_path(&entry)?;
            }
        }
        Ok(())
    })();

    if fs::symlink_metadata(&temp).is_ok() {
        let _ = remove_path(&temp);
    }
    result
}

fn safe_zip_rel(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return None;
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn is_junk_zip_entry(rel: &Path, raw: &str) -> bool {
    if raw
        .split(['/', '\\'])
        .any(|part| part.eq_ignore_ascii_case("__MACOSX"))
    {
        return true;
    }
    rel.file_name()
        .and_then(|name| name.to_str())
        .map(|name| {
            name.eq_ignore_ascii_case(".DS_Store")
                || name.eq_ignore_ascii_case("Thumbs.db")
                || name.eq_ignore_ascii_case("desktop.ini")
        })
        .unwrap_or(false)
}

fn copy_path(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_path(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(from, to).map(|_| ())
    }
}

// ---------------------------------------------------------------------------------------- game files

fn is_protected_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PROTECTED_NAMES.contains(&lower.as_str()) || lower.starts_with(".trash-")
}

fn all_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if is_protected_name(&name) {
                continue;
            }
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file() || (file_type.is_symlink() && path.is_file()) {
                files.push(path);
            }
        }
    }
    files
}

fn all_files_sorted(root: &Path) -> Vec<PathBuf> {
    let mut files = all_files(root);
    files.sort();
    files
}

fn clear_dir(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
        remove_path(&entry.path())?;
    }
    Ok(())
}

fn remove_path(path: &Path) -> Result<(), String> {
    remove_tree(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[allow(clippy::permissions_set_readonly_false)]
fn remove_tree(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if meta.is_dir() && !meta.file_type().is_symlink() {
        let mut permissions = meta.permissions();
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
        for entry in fs::read_dir(path)? {
            remove_tree(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        let mut permissions = meta.permissions();
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
        fs::remove_file(path)
    }
}

fn safe_join(base: &Path, raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    if normalized.trim().is_empty() || normalized.starts_with('/') {
        return None;
    }
    let mut out = base.to_path_buf();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

fn glob_match(rel_path: &str, pattern: &str) -> bool {
    let rel = rel_path.replace('\\', "/");
    let pat = pattern.replace('\\', "/");
    if let Some(prefix) = pat.strip_suffix("/**") {
        let rel_lower = rel.to_ascii_lowercase();
        let prefix_lower = prefix.to_ascii_lowercase();
        return rel_lower.starts_with(&format!("{prefix_lower}/"));
    }
    let rel_chars: Vec<char> = rel.to_ascii_lowercase().chars().collect();
    let pat_chars: Vec<char> = pat.to_ascii_lowercase().chars().collect();
    if wildcard_match(&rel_chars, &pat_chars) {
        return true;
    }
    let file_name = rel.rsplit('/').next().unwrap_or(&rel);
    let file_chars: Vec<char> = file_name.to_ascii_lowercase().chars().collect();
    wildcard_match(&file_chars, &pat_chars)
}

fn wildcard_match(text: &[char], pattern: &[char]) -> bool {
    let n = text.len();
    let m = pattern.len();
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[n][m] = true;
    for i in (0..=n).rev() {
        for j in (0..=m).rev() {
            if j == m {
                dp[i][j] = i == n;
                continue;
            }
            dp[i][j] = match pattern[j] {
                '*' => {
                    if j + 1 < m && pattern[j + 1] == '*' {
                        dp[i][j + 2] || (i < n && dp[i + 1][j])
                    } else {
                        dp[i][j + 1] || (i < n && text[i] != '/' && dp[i + 1][j])
                    }
                }
                '?' => i < n && dp[i + 1][j + 1],
                ch => i < n && text[i] == ch && dp[i + 1][j + 1],
            };
        }
    }
    dp[0][0]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LinkResult {
    linked: u64,
    copied: u64,
    total: u64,
    skipped: u64,
}

fn link_game_files(
    src_root: &Path,
    dst_root: &Path,
    writable: &[String],
    progress: &mut dyn FnMut(u64),
) -> Result<LinkResult, String> {
    let files = all_files(src_root);
    let total = files.len() as u64;
    let mut linked = 0u64;
    let mut copied = 0u64;
    let mut skipped = 0u64;
    let mut done = 0u64;

    for src in &files {
        done += 1;
        let Ok(rel) = src.strip_prefix(src_root) else {
            skipped += 1;
            continue;
        };
        let dst = dst_root.join(rel);
        if let Some(parent) = dst.parent()
            && let Err(_) = fs::create_dir_all(parent)
        {
            if !dst.exists() {
                skipped += 1;
            }
            if done.is_multiple_of(20) {
                progress(done);
            }
            continue;
        }
        if dst.exists() {
            if done.is_multiple_of(20) {
                progress(done);
            }
            continue;
        }
        let rel_text = rel.to_string_lossy();
        let force_copy = writable
            .iter()
            .any(|pattern| glob_match(&rel_text, pattern));
        if force_copy {
            match fs::copy(src, &dst) {
                Ok(_) => copied += 1,
                Err(_) => {
                    let _ = fs::remove_file(&dst);
                    if !dst.exists() {
                        skipped += 1;
                    }
                }
            }
        } else {
            match fs::hard_link(src, &dst) {
                Ok(()) => linked += 1,
                Err(_) => match fs::copy(src, &dst) {
                    Ok(_) => copied += 1,
                    Err(_) => {
                        let _ = fs::remove_file(&dst);
                        if !dst.exists() {
                            skipped += 1;
                        }
                    }
                },
            }
        }
        if done.is_multiple_of(20) {
            progress(done);
        }
    }
    progress(done);
    Ok(LinkResult {
        linked,
        copied,
        total,
        skipped,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileStamp {
    rel: String,
    size: u64,
    mtime: i64,
}

fn file_ticks(meta: &fs::Metadata) -> i64 {
    const EPOCH_TICKS: i128 = 621_355_968_000_000_000;
    let nanos: i128 = match meta.modified() {
        Ok(modified) => match modified.duration_since(UNIX_EPOCH) {
            Ok(span) => span.as_secs() as i128 * 1_000_000_000 + span.subsec_nanos() as i128,
            Err(error) => {
                let span = error.duration();
                -(span.as_secs() as i128 * 1_000_000_000 + span.subsec_nanos() as i128)
            }
        },
        Err(_) => 0,
    };
    (EPOCH_TICKS + nanos.div_euclid(100)) as i64
}

fn snapshot_dir(dir: &Path) -> Vec<FileStamp> {
    let mut out = Vec::new();
    for file in all_files_sorted(dir) {
        let Ok(meta) = fs::metadata(&file) else {
            continue;
        };
        let Ok(rel) = file.strip_prefix(dir) else {
            continue;
        };
        out.push(FileStamp {
            rel: rel.to_string_lossy().into_owned(),
            size: meta.len(),
            mtime: file_ticks(&meta),
        });
    }
    out
}

fn is_64bit_pe(path: &Path) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let mut head = [0u8; 0x40];
    file.read_exact(&mut head).ok()?;
    if head[0] != b'M' || head[1] != b'Z' {
        return None;
    }
    let offset = u32::from_le_bytes(head[0x3c..0x40].try_into().ok()?) as u64;
    if offset == 0 || offset > (1 << 30) {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut pe = [0u8; 26];
    file.read_exact(&mut pe).ok()?;
    if &pe[0..4] != b"PE\0\0" {
        return None;
    }
    match u16::from_le_bytes([pe[24], pe[25]]) {
        0x20B => Some(true),
        0x10B => Some(false),
        _ => None,
    }
}

fn game_exe_rank(path: &Path) -> (u8, bool, u64) {
    let bits = match is_64bit_pe(path) {
        Some(true) => 2,
        None => 1,
        Some(false) => 0,
    };
    let size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    (bits, size == EXPECTED_GAME_EXE_BYTES, size)
}

fn best_game_candidate<'a>(
    candidates: impl IntoIterator<Item = &'a PathBuf>,
) -> Option<&'a PathBuf> {
    let mut best: Option<&PathBuf> = None;
    let mut best_rank = (0u8, false, 0u64);
    for file in candidates {
        let rank = game_exe_rank(file);
        if best.is_none() || rank > best_rank {
            best = Some(file);
            best_rank = rank;
        }
    }
    best
}

fn find_game_exe(game_dir: &Path) -> Option<PathBuf> {
    if !game_dir.is_dir() {
        return None;
    }
    let files = all_files(game_dir);
    let mut fallback: Option<PathBuf> = None;
    for name in KNOWN_GAME_EXES {
        let same: Vec<&PathBuf> = files
            .iter()
            .filter(|file| {
                file.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .collect();
        if same.is_empty() {
            continue;
        }
        let Some(pick) = best_game_candidate(same) else {
            continue;
        };
        if is_64bit_pe(pick) == Some(true) {
            return Some(pick.clone());
        }
        if fallback.is_none() {
            fallback = Some(pick.clone());
        }
    }
    let others: Vec<&PathBuf> = files
        .iter()
        .filter(|file| {
            file.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".exe"))
        })
        .collect();
    if let Some(pick) = best_game_candidate(others) {
        if is_64bit_pe(pick) == Some(true) {
            return Some(pick.clone());
        }
        if fallback.is_none() {
            fallback = Some(pick.clone());
        }
    }
    fallback
}

fn find_real_game_exe(game_folder: &str, min_bytes: u64) -> Option<PathBuf> {
    let game_folder = game_folder.trim();
    if game_folder.is_empty() || !Path::new(game_folder).is_dir() {
        return None;
    }
    let root = PathBuf::from(game_folder);
    let mut roots: Vec<(PathBuf, usize)> = vec![(root.clone(), 3)];
    if let Some(parent) = root.parent()
        && !parent.as_os_str().is_empty()
        && parent.as_os_str().to_string_lossy() != root.as_os_str().to_string_lossy()
    {
        roots.push((parent.to_path_buf(), 2));
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut best: Option<PathBuf> = None;
    let mut best_size = 0u64;
    for (start, max_depth) in roots {
        let mut queue = VecDeque::from([(start, 0usize)]);
        while let Some((dir, depth)) = queue.pop_front() {
            if !seen.insert(dir.clone()) {
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    if depth >= max_depth || file_type.is_symlink() {
                        continue;
                    }
                    queue.push_back((path, depth + 1));
                    continue;
                }
                if !entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("game_scarlett_master.exe")
                {
                    continue;
                }
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                let size = meta.len();
                if size < min_bytes || is_64bit_pe(&path) != Some(true) {
                    continue;
                }
                if size == EXPECTED_GAME_EXE_BYTES {
                    return Some(path);
                }
                if best.is_none() || size > best_size {
                    best_size = size;
                    best = Some(path);
                }
            }
        }
        if best.is_some() {
            return best;
        }
    }
    best
}

// ---------------------------------------------------------------------------------------- release API

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseAsset {
    name: String,
    url: String,
    size: u64,
    tag: String,
    digest: Option<String>,
    notes: String,
    html_url: String,
}

fn repo_parts(repo: &str) -> Option<(String, String, String)> {
    let text = repo.trim();
    if text.is_empty() {
        return None;
    }
    let text = match text.find("://") {
        Some(index) => &text[index + 3..],
        None => text,
    };
    let text = text.trim_end_matches('/');
    let parts: Vec<&str> = text.split('/').filter(|part| !part.is_empty()).collect();
    let (host, owner, name) = match parts.len() {
        2 => ("github.com".to_owned(), parts[0], parts[1]),
        len if len >= 3 => (parts[0].to_ascii_lowercase(), parts[1], parts[2]),
        _ => return None,
    };
    let name = strip_git_suffix(name);
    if host.is_empty() || owner.is_empty() || name.is_empty() {
        return None;
    }
    Some((host, owner.to_owned(), name.to_owned()))
}

fn strip_git_suffix(name: &str) -> String {
    if name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".git") {
        name[..name.len() - 4].to_owned()
    } else {
        name.to_owned()
    }
}

fn is_gitea_host(host: &str) -> bool {
    matches!(host, "git.gtahub.st" | "git.larpcity.xyz" | "codeberg.org")
}

fn resolve_release(
    repo: &str,
    glob: &str,
    tag_glob: &str,
    preferred: &str,
    settings: &Settings,
) -> Result<ReleaseAsset, String> {
    let repo = repo.trim();
    let (host, owner, name) = repo_parts(repo)
        .ok_or_else(|| format!("Could not work out the release host for {repo}."))?;
    if is_gitea_host(&host) {
        return resolve_gitea_release(&host, &owner, &name, repo, glob, tag_glob, settings);
    }
    let wanted = tag_glob.trim();
    let url = if wanted.is_empty() {
        format!("https://api.github.com/repos/{owner}/{name}/releases/latest")
    } else {
        format!("https://api.github.com/repos/{owner}/{name}/releases?per_page=50")
    };
    let root = crate::net::get_json(&url, Some(settings)).map_err(|error| {
        if error.contains("HTTP 404") {
            "This project or its latest release is gone — repositories like these get taken down. Nothing was installed."
                .to_owned()
        } else {
            error
        }
    })?;

    let release: &Value = if wanted.is_empty() {
        if !root.is_object() {
            return Err(format!("GitHub did not return a release for {repo}."));
        }
        &root
    } else {
        let items = root
            .as_array()
            .ok_or_else(|| format!("GitHub did not return a release list for {repo}."))?;
        let mut tags: Vec<String> = Vec::new();
        let mut found: Option<&Value> = None;
        for item in items {
            if item.get("draft").and_then(Value::as_bool).unwrap_or(false) {
                continue;
            }
            let tag = item.get("tag_name").and_then(Value::as_str).unwrap_or("");
            if tag.is_empty() {
                continue;
            }
            tags.push(tag.to_owned());
            if found.is_some() {
                continue;
            }
            if !glob_match(tag, wanted) {
                continue;
            }
            let carries = item
                .get("assets")
                .and_then(Value::as_array)
                .map(|assets| {
                    assets.iter().any(|asset| {
                        let name = asset.get("name").and_then(Value::as_str).unwrap_or("");
                        let address = asset
                            .get("browser_download_url")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        !name.is_empty() && !address.is_empty() && glob_match(name, glob)
                    })
                })
                .unwrap_or(false);
            if !carries {
                continue;
            }
            found = Some(item);
        }
        match found {
            Some(item) => item,
            None => {
                return Err(if tags.is_empty() {
                    format!("GitHub returned no releases for {repo}. Try again in a moment.")
                } else {
                    format!(
                        "No release of {repo} matches \"{wanted}\". The newest are: {}.",
                        tags.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
                    )
                });
            }
        }
    };

    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| "This release has no downloadable files.".to_owned())?;
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let notes = release
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let page_url = release
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let candidates: Vec<ReleaseAsset> = assets
        .iter()
        .filter_map(|asset| {
            let name = asset.get("name").and_then(Value::as_str)?.to_owned();
            let url = asset
                .get("browser_download_url")
                .and_then(Value::as_str)?
                .to_owned();
            if name.is_empty() || url.is_empty() {
                return None;
            }
            Some(ReleaseAsset {
                name,
                url,
                size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
                tag: tag.clone(),
                digest: asset
                    .get("digest")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                notes: notes.clone(),
                html_url: page_url.clone(),
            })
        })
        .collect();
    if candidates.is_empty() {
        return Err("This release has no downloadable files.".to_owned());
    }
    choose_github_asset(&candidates, glob, preferred).ok_or_else(|| {
        format!(
            "Release {tag} of {repo} has no asset matching \"{glob}\". It has: {}.",
            candidates
                .iter()
                .map(|asset| asset.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

fn choose_github_asset(
    candidates: &[ReleaseAsset],
    glob: &str,
    preferred: &str,
) -> Option<ReleaseAsset> {
    let mut chosen: Option<&ReleaseAsset> = candidates
        .iter()
        .find(|asset| glob_match(&asset.name, glob));
    if chosen.is_none() {
        let zips: Vec<&ReleaseAsset> = candidates
            .iter()
            .filter(|asset| is_zip(&asset.name))
            .collect();
        if zips.len() == 1 {
            chosen = Some(zips[0]);
        }
    }
    if preferred.trim().is_empty() {
        return chosen.cloned();
    }
    let chosen = chosen?;
    let same: Vec<&ReleaseAsset> = candidates
        .iter()
        .filter(|asset| glob_match(&asset.name, glob))
        .collect();
    if same.len() <= 1 {
        return Some(chosen.clone());
    }
    let preferred = preferred.trim();
    let kind = asset_kind(preferred);
    let mut sorted = same;
    sorted.sort_by(|a, b| {
        let a_kind = u8::from(asset_kind(&a.name) == kind);
        let b_kind = u8::from(asset_kind(&b.name) == kind);
        b_kind
            .cmp(&a_kind)
            .then_with(|| {
                asset_affinity(&b.name, preferred).cmp(&asset_affinity(&a.name, preferred))
            })
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });
    sorted.first().map(|asset| (*asset).clone())
}

fn resolve_gitea_release(
    host: &str,
    owner: &str,
    name: &str,
    repo: &str,
    glob: &str,
    tag_glob: &str,
    settings: &Settings,
) -> Result<ReleaseAsset, String> {
    let url = format!("https://{host}/api/v1/repos/{owner}/{name}/releases?limit=50");
    let root = crate::net::get_json(&url, Some(settings)).map_err(|error| {
        if error.contains("HTTP 404") {
            "This project or its releases are gone. Nothing was installed.".to_owned()
        } else {
            error
        }
    })?;
    let items = root
        .as_array()
        .ok_or_else(|| format!("This host did not return a release list for {repo}."))?;
    let wanted = tag_glob.trim();
    let mut tags: Vec<String> = Vec::new();
    let mut stable: Option<ReleaseAsset> = None;
    let mut fallback: Option<ReleaseAsset> = None;
    let mut zip_stable: Option<ReleaseAsset> = None;
    let mut zip_fallback: Option<ReleaseAsset> = None;

    for item in items {
        if item.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let tag = item.get("tag_name").and_then(Value::as_str).unwrap_or("");
        if tag.is_empty() {
            continue;
        }
        tags.push(tag.to_owned());
        let pre = item
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !wanted.is_empty() && !glob_match(tag, wanted) {
            continue;
        }
        let Some(assets) = item.get("assets").and_then(Value::as_array) else {
            continue;
        };
        let notes = item
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let page_url = item
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mut zips: Vec<ReleaseAsset> = Vec::new();
        let mut matched = false;
        for asset in assets {
            let Some(asset_name) = asset.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(address) = asset.get("browser_download_url").and_then(Value::as_str) else {
                continue;
            };
            if asset_name.is_empty() || address.is_empty() {
                continue;
            }
            let found = ReleaseAsset {
                name: asset_name.to_owned(),
                url: address.to_owned(),
                size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
                tag: tag.to_owned(),
                digest: None,
                notes: notes.clone(),
                html_url: page_url.clone(),
            };
            if is_zip(&found.name) {
                zips.push(found.clone());
            }
            if !glob_match(&found.name, glob) {
                continue;
            }
            matched = true;
            if !wanted.is_empty() {
                return Ok(found);
            }
            if !pre && stable.is_none() {
                stable = Some(found.clone());
            }
            if fallback.is_none() {
                fallback = Some(found);
            }
            break;
        }
        if !matched && zips.len() == 1 {
            if !pre && zip_stable.is_none() {
                zip_stable = Some(zips[0].clone());
            }
            if zip_fallback.is_none() {
                zip_fallback = Some(zips[0].clone());
            }
        }
        if wanted.is_empty() && stable.is_some() {
            break;
        }
    }

    stable
        .or(fallback)
        .or(zip_stable)
        .or(zip_fallback)
        .ok_or_else(|| {
            if tags.is_empty() {
                format!("This host returned no releases for {repo}. Try again in a moment.")
            } else {
                format!(
                    "No release of {repo} has a file matching \"{glob}\" on its channel. The newest are: {}.",
                    tags.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
                )
            }
        })
}

fn asset_kind(asset: &str) -> String {
    let name = asset.to_ascii_lowercase();
    let vendor = if name.contains("nvidia") {
        "nvidia"
    } else if name.contains("amd") && !name.contains("amd64") {
        "amd"
    } else if name.contains("arc") {
        "intel-arc"
    } else if name.contains("intel") {
        "intel"
    } else {
        ""
    };
    let os = if name.contains("linux") {
        "linux"
    } else if name.contains("windows") || name.contains("win64") || name.contains("win32") {
        "windows"
    } else {
        ""
    };
    format!("{vendor}|{os}")
}

fn asset_affinity(candidate: &str, preferred: &str) -> usize {
    fn words(name: &str) -> HashSet<String> {
        name.to_ascii_lowercase()
            .split(['-', '_', '.', ' ', '(', ')', '+', '[', ']'])
            .filter(|word| word.len() > 1 && !word.chars().all(|ch| ch.is_ascii_digit()))
            .map(str::to_owned)
            .collect()
    }
    let a = words(candidate);
    let b = words(preferred);
    a.intersection(&b).count()
}

// ---------------------------------------------------------------------------------------- hashing

fn normalize_sha256(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    Some(lower.strip_prefix("sha256:").unwrap_or(&lower).to_owned())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

fn digest_matches(path: &Path, digest: &str) -> bool {
    let raw = digest.trim();
    if raw.is_empty() {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    let expected = lower.strip_prefix("sha256:").unwrap_or(&lower);
    if expected.len() != 64 {
        return false;
    }
    sha256_file(path)
        .map(|actual| actual.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------- uninstall

/// Deletes the installed port files and marks it NotInstalled.
pub fn uninstall(local_root: &Path, settings: &Settings, port_id: &str) -> Result<String, String> {
    let id = port_id.trim();
    if is_running(id) {
        return Err("Stop the port first, then uninstall it.".to_owned());
    }
    let dir = crate::store::port_dir(local_root, settings, id);
    if dir.exists() {
        let entries = fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
            if entry.file_name() == "state.json" {
                continue;
            }
            remove_path(&entry.path())?;
        }
    }
    update_state(
        local_root,
        settings,
        id,
        &[
            ("phase", Value::String("NotInstalled".to_owned())),
            ("lastError", Value::Null),
            ("exe", Value::Null),
            ("workDir", Value::Null),
            ("installedRef", Value::Null),
            ("installedAt", Value::Null),
            ("refKind", Value::Null),
            ("snapshot", json!([])),
            ("pid", Value::Null),
            ("shadersPreparedFor", Value::Null),
            ("shadersPreparedAt", Value::Null),
        ],
    )?;
    Ok(format!(
        "{id} uninstalled — its port files, links and downloads are gone."
    ))
}

// ---------------------------------------------------------------------------------------- launch

#[derive(Clone)]
struct RunningEntry {
    pid: u32,
    alive: Arc<AtomicBool>,
    local_root: PathBuf,
    settings: Settings,
}

fn registry() -> &'static Mutex<HashMap<String, RunningEntry>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, RunningEntry>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn registry_key(port_id: &str) -> String {
    port_id.trim().to_ascii_lowercase()
}

#[derive(Debug, Clone)]
struct LaunchFlag {
    key: String,
    kind: String,
    checked: bool,
    value: Option<String>,
    off_value: Option<String>,
}

fn json_flag_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(if *flag { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(number.to_string()),
        other => Some(other.to_string()),
    }
}

fn resolve_flags(recipe: &Recipe, options: &Map<String, Value>) -> Vec<LaunchFlag> {
    recipe
        .flags
        .iter()
        .map(|flag| resolve_flag(flag, options))
        .collect()
}

fn resolve_flag(flag: &FlagSpec, options: &Map<String, Value>) -> LaunchFlag {
    let key = flag.key.trim().to_owned();
    let kind = if flag.kind.trim().is_empty() {
        "Switch".to_owned()
    } else {
        flag.kind.trim().to_owned()
    };
    let default_text = json_flag_text(&flag.default);
    let checked = match options.get(&key).and_then(json_flag_text) {
        Some(stored) => stored == "1",
        None => default_text.as_deref() == Some("1"),
    };
    let model_value = json_flag_text(&flag.value);
    let stored_value = options
        .get(&format!("{key}:value"))
        .and_then(json_flag_text);
    let value = match stored_value {
        Some(stored) => Some(stored),
        None => {
            if model_value
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
                && default_text
                    .as_deref()
                    .map(str::trim)
                    .map(str::is_empty)
                    .unwrap_or(true)
            {
                model_value
            } else {
                default_text
            }
        }
    };
    let value = if kind.eq_ignore_ascii_case("Switch") {
        None
    } else {
        value
    };
    let off_value = json_flag_text(&flag.off_value).filter(|value| !value.trim().is_empty());
    LaunchFlag {
        key,
        kind,
        checked,
        value,
        off_value,
    }
}

fn quote_arg(value: &str) -> String {
    if !value.contains(' ') && !value.contains('"') && !value.ends_with('\\') {
        return value.to_owned();
    }
    let mut escaped = value.replace('"', "\\\"");
    if escaped.ends_with('\\') {
        escaped.push('\\');
    }
    format!("\"{escaped}\"")
}

fn build_args(
    recipe: &Recipe,
    flags: &[LaunchFlag],
    game_dir: &Path,
    game_exe: Option<&str>,
) -> Result<String, String> {
    if recipe.run.args.contains("{gameExe}") && game_exe.is_none() {
        return Err(
            "Could not find the game executable in the folder you selected. Check that the folder holds the Xbox install."
                .to_owned(),
        );
    }
    let text = recipe
        .run
        .args
        .replace("{game}", &game_dir.to_string_lossy())
        .replace("{gameExe}", game_exe.unwrap_or(""))
        .replace("{port}", "");

    let mut parts: Vec<String> = Vec::new();
    if !text.trim().is_empty() {
        parts.push(text.trim().to_owned());
    }
    for flag in flags {
        if flag.kind.eq_ignore_ascii_case("Env") {
            continue;
        }
        if !flag.checked || !flag.key.starts_with('-') {
            continue;
        }
        if flag.kind.eq_ignore_ascii_case("Value")
            && flag
                .value
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
        {
            let value = flag.value.as_deref().unwrap_or("");
            if flag.key.contains("{value}") {
                parts.push(flag.key.replace("{value}", &quote_arg(value)));
            } else {
                parts.push(format!("{} {}", flag.key, quote_arg(value)));
            }
        } else if flag.kind.eq_ignore_ascii_case("Switch") {
            parts.push(flag.key.clone());
        }
    }
    Ok(parts.join(" "))
}

fn env_set(env: &mut BTreeMap<String, String>, key: &str, value: &str) {
    if let Some(existing) = env
        .keys()
        .find(|existing| existing.eq_ignore_ascii_case(key))
        .cloned()
    {
        env.remove(&existing);
    }
    env.insert(key.to_owned(), value.to_owned());
}

fn env_has(env: &BTreeMap<String, String>, key: &str) -> bool {
    env.keys()
        .any(|existing| existing.eq_ignore_ascii_case(key))
}

fn build_env(flags: &[LaunchFlag]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for flag in flags {
        if !flag.kind.eq_ignore_ascii_case("Env") {
            continue;
        }
        if flag.checked {
            if let Some(value) = flag.value.as_deref()
                && !value.trim().is_empty()
            {
                env_set(&mut env, &flag.key, value);
            }
        } else if let Some(off_value) = flag.off_value.as_deref()
            && !off_value.trim().is_empty()
        {
            env_set(&mut env, &flag.key, off_value);
        }
    }
    env
}

#[derive(Debug, Clone, Default)]
struct LaunchPreset {
    name: String,
    env: BTreeMap<String, String>,
    args: String,
}

fn preset_from_value(value: &Value) -> Option<LaunchPreset> {
    let object = value.as_object()?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let args = object
        .get("args")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let mut env = BTreeMap::new();
    if let Some(map) = object.get("env").and_then(Value::as_object) {
        for (key, value) in map {
            if let Some(text) = json_flag_text(value) {
                env_set(&mut env, key, &text);
            }
        }
    }
    Some(LaunchPreset { name, env, args })
}

fn active_preset(prefs: &crate::store::PortPrefs, recipe: &Recipe) -> Option<LaunchPreset> {
    let active = prefs.active_preset.trim();
    if !active.is_empty()
        && let Some(found) = prefs
            .presets
            .iter()
            .filter_map(preset_from_value)
            .find(|preset| preset.name.eq_ignore_ascii_case(active))
    {
        return Some(found);
    }
    recipe
        .extra
        .get("presets")
        .and_then(Value::as_array)
        .map(|presets| {
            presets
                .iter()
                .filter_map(preset_from_value)
                .find(|preset| preset.name.eq_ignore_ascii_case(active))
        })
        .unwrap_or(None)
}

fn launch_extra_args(prefs: &crate::store::PortPrefs, recipe: &Recipe) -> String {
    let preset = active_preset(prefs, recipe);
    let args = preset
        .as_ref()
        .map(|preset| preset.args.trim())
        .filter(|args| !args.is_empty())
        .unwrap_or_else(|| prefs.args.trim());
    args.to_owned()
}

fn launch_env(
    settings: &Settings,
    recipe: &Recipe,
    flags: &[LaunchFlag],
    prefs: &crate::store::PortPrefs,
) -> BTreeMap<String, String> {
    let mut env = build_env(flags);
    // Flag environment values that are checked without a value activate with "1".
    for flag in flags {
        if flag.kind.eq_ignore_ascii_case("Env") && flag.checked && !flag.key.is_empty() {
            let value = flag
                .value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("1");
            env_set(&mut env, &flag.key, value);
        }
    }
    for (key, value) in &prefs.env {
        env_set(&mut env, key, value);
    }
    if let Some(preset) = active_preset(prefs, recipe) {
        for (key, value) in &preset.env {
            env_set(&mut env, key, value);
        }
    }
    let gpu_env = recipe
        .extra
        .get("gpuEnv")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let gpu_adapter = settings.string("gpuAdapter").map(str::trim).unwrap_or("");
    if !gpu_env.is_empty() && !gpu_adapter.is_empty() && !env_has(&env, gpu_env) {
        env_set(&mut env, gpu_env, gpu_adapter);
    }
    let log_level = settings
        .string("logLevel")
        .map(str::trim)
        .unwrap_or("normal");
    if !log_level.eq_ignore_ascii_case("normal")
        && !log_level.is_empty()
        && !env_has(&env, "RUST_LOG")
    {
        env_set(&mut env, "RUST_LOG", log_level);
    }
    if let Some(cache) = settings
        .string("cacheFolder")
        .map(str::trim)
        .filter(|cache| !cache.is_empty())
    {
        let cache = crate::store::expand_env(cache);
        let _ = fs::create_dir_all(&cache);
        env_set(&mut env, "LARP_CACHE_DIR", &cache);
    }
    env
}

fn script_host(exe: &str, args: &str) -> (String, String) {
    let lower = exe.to_ascii_lowercase();
    if lower.ends_with(".cmd") || lower.ends_with(".bat") {
        let line = format!(
            "\"{exe}\"{}",
            if args.trim().is_empty() {
                String::new()
            } else {
                format!(" {args}")
            }
        );
        return ("cmd.exe".to_owned(), format!("/c \"{line}\""));
    }
    if lower.ends_with(".ps1") {
        let line = format!(
            "-NoProfile -ExecutionPolicy Bypass -File \"{exe}\"{}",
            if args.trim().is_empty() {
                String::new()
            } else {
                format!(" {args}")
            }
        );
        return ("powershell.exe".to_owned(), line);
    }
    (exe.to_owned(), args.to_owned())
}

#[cfg(not(windows))]
fn split_command_line(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut started = false;
    let mut chars = args.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                started = true;
            }
            '\\' if in_quotes && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            ch if ch.is_whitespace() && !in_quotes => {
                if started || !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            ch => {
                current.push(ch);
                started = true;
            }
        }
    }
    if started || !current.is_empty() {
        out.push(current);
    }
    out
}

fn command_for(program: &str, args: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if !args.is_empty() {
            command.raw_arg(args);
        }
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    {
        if !args.is_empty() {
            command.args(split_command_line(args));
        }
    }
    command
}

fn sync_shared_saves(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    push: bool,
    mut log: impl FnMut(String),
) {
    if !settings.boolean("sharedSaves", false) {
        return;
    }
    let local = crate::saves_ops::save_dir(local_root, settings, catalog, port_id);
    if local.as_os_str().is_empty() {
        return;
    }
    let shared = crate::store::shared_saves_dir(local_root, settings);
    if local == shared {
        return;
    }
    let (from, to) = if push {
        (&local, &shared)
    } else {
        (&shared, &local)
    };
    if !from.is_dir() {
        return;
    }
    match copy_newer(from, to) {
        Ok(()) => log(if push {
            "Shared saves updated.".to_owned()
        } else {
            "Shared saves copied in.".to_owned()
        }),
        Err(error) => log(format!(
            "Could not copy shared saves {}: {error}",
            if push { "back" } else { "in" }
        )),
    }
}

fn copy_newer(from: &Path, to: &Path) -> Result<(), String> {
    let mut stack = vec![from.to_path_buf()];
    fs::create_dir_all(to).map_err(|error| format!("{}: {error}", to.display()))?;
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
            let path = entry.path();
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let rel = path.strip_prefix(from).map_err(|error| error.to_string())?;
            let target = to.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            let up_to_date = fs::metadata(&target)
                .ok()
                .and_then(|existing| existing.modified().ok())
                .zip(meta.modified().ok())
                .map(|(existing, source)| existing >= source)
                .unwrap_or(false);
            if up_to_date {
                continue;
            }
            fs::copy(&path, &target).map_err(|error| format!("{}: {error}", target.display()))?;
            if let Ok(modified) = meta.modified()
                && let Ok(file) = OpenOptions::new().write(true).open(&target)
            {
                let _ = file.set_times(fs::FileTimes::new().set_modified(modified));
            }
        }
    }
    Ok(())
}

/// Launches an installed port. `without_mods` parks installed mods for this run.
pub fn launch(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    without_mods: bool,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let state = crate::store::load_state(local_root, settings, id);
    let phase = state_phase(&state);
    if !is_ready_phase(&phase) {
        return Err(format!("{id} is not installed yet. Install it first."));
    }
    if is_running(id) {
        return Err(format!("{id} is already running."));
    }
    let recipe = crate::store::recipe_for_id(catalog, id)
        .ok_or_else(|| format!("No recipe for port '{id}' in this build."))?;

    let exe = resolve_port_path(local_root, settings, id, &recipe.run.exe)
        .filter(|path| path.is_file())
        .or_else(|| {
            get_text(&state, "exe")
                .map(PathBuf::from)
                .filter(|path| path.is_file())
        })
        .ok_or_else(|| format!("No executable for {id} yet. Install it first."))?;
    let work = resolve_port_path(local_root, settings, id, &recipe.run.working_dir)
        .or_else(|| {
            get_text(&state, "workDir")
                .filter(|work| !work.trim().is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| crate::store::port_dir(local_root, settings, id));
    fs::create_dir_all(&work).map_err(|error| format!("{}: {error}", work.display()))?;

    let game_dir = crate::store::game_dir(local_root, settings, id);
    let mut game_exe = find_game_exe(&game_dir);
    if game_exe.is_none() && recipe.run.args.contains("{gameExe}") {
        // The port's game folder can still be empty before an install has linked it; fall back to
        // the folder the player chose so the game executable resolves.
        if let Some(folder) = settings
            .game_folder()
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
            .map(crate::store::expand_env)
        {
            let folder = Path::new(&folder);
            game_exe = find_real_game_exe(&folder.to_string_lossy(), MIN_GAME_EXE_BYTES)
                .or_else(|| find_game_exe(folder));
        }
    }
    if let Some(found) = &game_exe
        && is_64bit_pe(found) == Some(false)
    {
        let real = settings
            .game_folder()
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
            .map(crate::store::expand_env)
            .and_then(|folder| find_real_game_exe(&folder, MIN_GAME_EXE_BYTES));
        if let Some(real) = real {
            progress.log(format!(
                "Auto-fix: {} in the chosen folder is a 32-bit installer or repack shortcut, so this run uses the 64-bit game at {}.",
                found
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("the game executable"),
                real.display()
            ));
            game_exe = Some(real);
        } else {
            return Err(format!(
                "{} in the chosen game folder is a 32-bit program (an installer or repack shortcut), but the ports only load the 64-bit game. Choose the folder that holds the real game_scarlett_master.exe (about 115 MB).",
                found
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("The game executable")
            ));
        }
    }
    let game_exe_text = game_exe
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());
    if !recipe.files.is_empty() {
        let app_dir = crate::store::app_dir(local_root, settings, id);
        let _ = fs::create_dir_all(&app_dir);
        for warning in write_recipe_files(&app_dir, &recipe, &game_dir, game_exe_text.as_deref()) {
            progress.log(format!("Helper file: {warning}"));
        }
    }

    let prefs = crate::store::load_prefs(local_root, settings, id);
    let options = crate::store::load_options(local_root, settings, id);
    let flags = resolve_flags(&recipe, &options);
    let mut args = build_args(&recipe, &flags, &game_dir, game_exe_text.as_deref())?;
    let preset = active_preset(&prefs, &recipe);
    if let Some(preset) = &preset
        && !preset.name.trim().is_empty()
    {
        progress.log(format!("Preset: {}", preset.name));
    }
    let extra = launch_extra_args(&prefs, &recipe);
    if !extra.is_empty() {
        args = if args.is_empty() {
            extra
        } else {
            format!("{args} {extra}")
        };
    }

    let mut env = launch_env(settings, &recipe, &flags, &prefs);
    if without_mods {
        env_set(&mut env, "LARP_NO_MODS", "1");
    }

    sync_shared_saves(local_root, settings, catalog, id, false, |line| {
        progress.log(line);
    });
    if settings.boolean("autoSaveBackups", false) && settings.boolean("autoSaveBefore", false) {
        let keep = settings.integer("autoSaveKeep", 5).max(0) as usize;
        match crate::saves_ops::auto_backup(local_root, settings, catalog, id, "before play", keep)
        {
            Ok(Some(path)) if !path.is_empty() => {
                progress.log(format!("Save backup kept before play: {path}."));
            }
            Ok(_) => {}
            Err(error) => progress.log(format!("Could not back up the saves: {error}")),
        }
    }

    let logs = crate::store::logs_dir(local_root, settings, id);
    let _ = fs::create_dir_all(&logs);
    let log_path = logs.join("launch.log");
    let log_start = fs::metadata(&log_path).map(|meta| meta.len()).unwrap_or(0);
    let mut log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|error| format!("{}: {error}", log_path.display()))?;
    let (program, launch_args) = script_host(&exe.to_string_lossy(), &args);
    let _ = writeln!(
        log_file,
        "\n> {}{}",
        exe.display(),
        if args.is_empty() {
            String::new()
        } else {
            format!(" {args}")
        }
    );

    if without_mods {
        match crate::mods_actions::park_mods(local_root, settings, id) {
            Ok(token) if !token.trim().is_empty() => {
                progress.log(format!("Starting without mods: {token}"));
            }
            Ok(_) => {}
            Err(error) => progress.log(format!("Could not park mods: {error}")),
        }
    }

    // Always live while a port runs: the console reads it even when reports are off.
    let rig = crate::score::detect_rig(settings.string("gpuAdapter"));
    let console_build = get_text(&state, "installedRef")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| phase.clone());
    let machine_gpu = if rig.gpu_name.trim().is_empty() {
        "Unknown GPU".to_owned()
    } else {
        rig.gpu_name.clone()
    };
    let port_name = catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
        .map(|runner| runner.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .or_else(|| {
            let display = recipe.display.trim();
            (!display.is_empty()).then(|| display.to_owned())
        })
        .unwrap_or_else(|| id.to_owned());
    crate::console::begin(
        local_root,
        settings,
        id,
        &port_name,
        &console_build,
        &machine_gpu,
        &cpu_display_name(),
        f64::from(rig.ram_gb),
        f64::from(rig.vram_gb),
    );

    let mut command = command_for(&program, &launch_args);
    command
        .current_dir(&work)
        .envs(&env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            crate::console::finish(-1);
            if without_mods {
                crate::mods_actions::unpark_mods(local_root, settings, id);
            }
            let message = format!("Could not start {}: {error}", exe.display());
            progress.log(&message);
            return Err(message);
        }
    };
    let pid = child.id();
    // Ports ask first-run questions on stdin ("Download DLSS now? [Y/n]"); hand them the recipe's
    // answer if it has one, then close the pipe so a prompt nobody sees gets EOF instead of hanging.
    if let Some(mut stdin) = child.stdin.take() {
        if let Some(answer) = recipe.run.extra.get("stdin").and_then(Value::as_str)
            && !answer.is_empty()
        {
            let _ = writeln!(stdin, "{answer}");
        }
        drop(stdin);
    }
    let log_file = Arc::new(Mutex::new(log_file));
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn_console_reader(stdout, log_file.clone()));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn_console_reader(stderr, log_file.clone()));
    }
    crate::console::attach(pid);

    let alive = Arc::new(AtomicBool::new(true));
    if let Ok(mut map) = registry().lock() {
        map.insert(
            registry_key(id),
            RunningEntry {
                pid,
                alive: alive.clone(),
                local_root: local_root.to_path_buf(),
                settings: settings.clone(),
            },
        );
    }

    let old_runs = state
        .get("runs")
        .and_then(Value::as_i64)
        .or_else(|| state.get("Runs").and_then(Value::as_i64))
        .unwrap_or(0);
    if let Err(error) = update_state(
        local_root,
        settings,
        id,
        &[
            ("phase", Value::String("Running".to_owned())),
            ("runs", json!(old_runs + 1)),
            ("lastRunUtc", Value::String(crate::store::now_iso())),
            ("pid", json!(pid)),
        ],
    ) {
        let _ = vl_platform::stop_process_tree(pid);
        let _ = child.wait();
        for reader in readers {
            let _ = reader.join();
        }
        crate::console::finish(-1);
        alive.store(false, Ordering::SeqCst);
        if let Ok(mut map) = registry().lock()
            && map
                .get(&registry_key(id))
                .is_some_and(|entry| entry.pid == pid)
        {
            map.remove(&registry_key(id));
        }
        if without_mods {
            crate::mods_actions::unpark_mods(local_root, settings, id);
        }
        return Err(error);
    }

    let waiter = Waiter {
        local_root: local_root.to_path_buf(),
        settings: settings.clone(),
        catalog: catalog.clone(),
        port_id: id.to_owned(),
        key: registry_key(id),
        pid,
        started: Instant::now(),
        alive,
        without_mods,
        progress: progress.clone(),
        readers,
        log_path,
        log_start,
    };
    thread::spawn(move || waiter.wait_for(child));

    Ok(format!("{id} started (pid {pid})."))
}

fn cpu_display_name() -> String {
    #[cfg(target_os = "windows")]
    {
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()
    }
    #[cfg(target_os = "linux")]
    {
        fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|raw| {
                raw.lines()
                    .find(|line| line.starts_with("model name"))
                    .and_then(|line| line.split_once(':'))
                    .map(|(_, value)| value.trim().to_owned())
            })
            .unwrap_or_default()
    }
}

struct Waiter {
    local_root: PathBuf,
    settings: Settings,
    catalog: Catalog,
    port_id: String,
    key: String,
    pid: u32,
    started: Instant,
    alive: Arc<AtomicBool>,
    without_mods: bool,
    progress: Reporter,
    readers: Vec<thread::JoinHandle<()>>,
    log_path: PathBuf,
    log_start: u64,
}

impl Waiter {
    fn wait_for(self, mut child: Child) {
        let status = child.wait();
        // Drain the piped output so the last lines and frame readings land before the session closes.
        for reader in self.readers {
            let _ = reader.join();
        }
        let exit_code = status.ok().and_then(|status| status.code()).unwrap_or(-1);
        let elapsed = self.started.elapsed();
        let user_stopped = !self.alive.load(Ordering::SeqCst);
        let output = fs::File::open(&self.log_path)
            .ok()
            .and_then(|mut file| {
                file.seek(SeekFrom::Start(self.log_start)).ok()?;
                let mut text = String::new();
                let _ = file.read_to_string(&mut text);
                Some(text)
            })
            .unwrap_or_default();

        let current = crate::store::load_state(&self.local_root, &self.settings, &self.port_id);
        let current_pid = current.get("pid").and_then(Value::as_u64);
        if current_pid.is_none() || current_pid == Some(self.pid as u64) {
            let previous = current
                .get("playtimeSeconds")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let played = elapsed.as_secs() as i64;
            if let Err(error) = update_state(
                &self.local_root,
                &self.settings,
                &self.port_id,
                &[
                    ("phase", Value::String("Stopped".to_owned())),
                    ("playtimeSeconds", json!(previous + played)),
                    ("lastExitCode", json!(exit_code)),
                    ("pid", Value::Null),
                ],
            ) {
                self.progress
                    .log(format!("Could not update the port state: {error}"));
            }
        }

        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut map) = registry().lock()
            && map
                .get(&self.key)
                .is_some_and(|entry| entry.pid == self.pid)
        {
            map.remove(&self.key);
        }
        crate::console::finish(exit_code);

        sync_shared_saves(
            &self.local_root,
            &self.settings,
            &self.catalog,
            &self.port_id,
            true,
            |line| self.progress.log(line),
        );
        if self.settings.boolean("autoSaveBackups", false)
            && self.settings.boolean("autoSaveAfter", false)
        {
            let keep = self.settings.integer("autoSaveKeep", 5).max(0) as usize;
            match crate::saves_ops::auto_backup(
                &self.local_root,
                &self.settings,
                &self.catalog,
                &self.port_id,
                "after play",
                keep,
            ) {
                Ok(Some(path)) if !path.is_empty() => self
                    .progress
                    .log(format!("Save backup kept after play: {path}.")),
                Ok(_) => {}
                Err(error) => self
                    .progress
                    .log(format!("Could not back up the saves: {error}")),
            }
        }
        if self.without_mods {
            crate::mods_actions::unpark_mods(&self.local_root, &self.settings, &self.port_id);
        }
        if exit_code != 0 && !user_stopped {
            let _ = self
                .progress
                .sender()
                .send(crate::progress::AppEvent::LaunchFailed {
                    port: self.port_id.clone(),
                    exit_code,
                    elapsed_secs: elapsed.as_secs(),
                    output,
                });
        }
    }
}

pub fn stop(port_id: &str) -> Result<String, String> {
    let id = port_id.trim();
    let key = registry_key(id);
    let entry = {
        let map = registry()
            .lock()
            .map_err(|_| "process registry unavailable".to_owned())?;
        map.get(&key).cloned()
    };
    if let Some(entry) = entry {
        crate::console::mark_stopping(id);
        if let Err(error) = vl_platform::stop_process_tree(entry.pid) {
            crate::console::clear_stopping(id);
            return Err(error);
        }
        entry.alive.store(false, Ordering::SeqCst);
        if let Ok(mut map) = registry().lock()
            && map
                .get(&key)
                .is_some_and(|current| current.pid == entry.pid)
        {
            map.remove(&key);
        }
        let _ = update_state(
            &entry.local_root,
            &entry.settings,
            id,
            &[
                ("phase", Value::String("Stopped".to_owned())),
                ("pid", Value::Null),
            ],
        );
        return Ok(format!("Stopped {id}."));
    }

    let local_root = vl_platform::app_local_root();
    let settings = crate::store::load_settings(&local_root);
    let state = crate::store::load_state(&local_root, &settings, id);
    let pid = state
        .get("pid")
        .and_then(Value::as_u64)
        .filter(|pid| *pid > 0 && *pid <= u32::MAX as u64)
        .ok_or_else(|| format!("{id} is not running."))? as u32;
    crate::console::mark_stopping(id);
    if let Err(error) = vl_platform::stop_process_tree(pid) {
        crate::console::clear_stopping(id);
        return Err(error);
    }
    let _ = update_state(
        &local_root,
        &settings,
        id,
        &[
            ("phase", Value::String("Stopped".to_owned())),
            ("pid", Value::Null),
        ],
    );
    Ok(format!("Stopped {id}."))
}

pub fn is_running(port_id: &str) -> bool {
    let key = registry_key(port_id);
    let Ok(mut map) = registry().lock() else {
        return false;
    };
    match map.get(&key) {
        Some(entry) if entry.alive.load(Ordering::SeqCst) => true,
        Some(_) => {
            map.remove(&key);
            false
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------------------- repair

/// Repairs missing hardlinks in `<port>/game` from the configured game folder.
pub fn repair_links(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let game_raw = settings
        .game_folder()
        .map(str::trim)
        .filter(|folder| !folder.is_empty())
        .ok_or_else(|| "Set the game folder first.".to_owned())?;
    let game_root = PathBuf::from(crate::store::expand_env(game_raw));
    if !game_root.is_dir() {
        return Err("Set the game folder first.".to_owned());
    }
    let game_dir = crate::store::game_dir(local_root, settings, id);
    fs::create_dir_all(&game_dir).map_err(|error| format!("{}: {error}", game_dir.display()))?;
    let result = link_game_files(&game_root, &game_dir, &recipe.writable, &mut |done| {
        progress.progress(None, format!("Linking game files · {done}"));
    })?;
    let snapshot = serde_json::to_value(snapshot_dir(&game_root))
        .map_err(|error| format!("could not store the game snapshot: {error}"))?;
    update_state(
        local_root,
        settings,
        id,
        &[
            ("snapshot", snapshot),
            ("gameRoot", Value::String(game_raw.to_owned())),
        ],
    )?;
    progress.log(format!(
        "Repair: linked {} missing file(s), copied {}, skipped {}.",
        result.linked, result.copied, result.skipped
    ));
    let message = if result.linked == 0 && result.copied == 0 {
        "every game file for this port is already in place.".to_owned()
    } else {
        format!(
            "re-linked {} and copied {} missing file(s).",
            result.linked, result.copied
        )
    };
    progress.progress(Some(100.0), message.clone());
    Ok(message)
}

// ---------------------------------------------------------------------------------------- shaders

fn parse_shader_env(raw: &str) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(at) = line.find('=')
            && at > 0
        {
            let key = line[..at].trim();
            let value = line[at + 1..].trim();
            if !key.is_empty() {
                env_set(&mut env, key, value);
            }
        }
    }
    env
}

fn shader_command(
    recipe: &Recipe,
    prefs: &crate::store::PortPrefs,
) -> Option<(String, String, String)> {
    if let Some(shader) = recipe.extra.get("shaderPrep").and_then(Value::as_object) {
        let exe = shader
            .get("exe")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !exe.is_empty() {
            let args = shader
                .get("args")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let env = shader
                .get("env")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            return Some((exe.to_owned(), args, env));
        }
    }
    if !prefs.shader_exe.trim().is_empty() {
        return Some((
            prefs.shader_exe.trim().to_owned(),
            prefs.shader_args.clone(),
            String::new(),
        ));
    }
    None
}

/// Runs the port's shader warm-up command (recipe `shaderPrep` or prefs override).
pub fn prepare_shaders(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let prefs = crate::store::load_prefs(local_root, settings, id);
    let (exe_text, args, env_text) = shader_command(recipe, &prefs).ok_or_else(|| {
        "No warm-up command is known for this port. Set one under Shaders if the port documents it."
            .to_owned()
    })?;
    let exe = resolve_port_path(local_root, settings, id, &exe_text)
        .filter(|path| path.is_file())
        .ok_or_else(|| "The shader warm-up program is missing from this install.".to_owned())?;
    let game = settings.game_folder().map(str::trim).unwrap_or("");
    let port_root = crate::store::port_dir(local_root, settings, id);
    let args = args
        .replace("{game}", game)
        .replace("{port}", &port_root.to_string_lossy());
    let env = parse_shader_env(&env_text);

    let log_path = crate::store::logs_dir(local_root, settings, id).join("shaders.log");
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut log = InstallLog::new(progress, &log_path);
    log.progress(None, "Preparing shaders…");
    let (program, launch_args) = script_host(&exe.to_string_lossy(), &args);
    let code = run_argv_streaming_raw(&program, &launch_args, &port_root, &env, &mut |line| {
        log.line(line)
    })?;

    if code == 0 {
        let state = crate::store::load_state(local_root, settings, id);
        let installed = get_text(&state, "installedRef").unwrap_or_default();
        update_state(
            local_root,
            settings,
            id,
            &[
                ("shadersPreparedFor", Value::String(installed)),
                ("shadersPreparedAt", Value::String(crate::store::now_iso())),
            ],
        )?;
        Ok("Shader warm-up finished.".to_owned())
    } else {
        Err(format!("Shader warm-up exited with {code}."))
    }
}

// ---------------------------------------------------------------------------------------- folder / processes

/// Opens the port's save folder (or override) in the desktop file manager.
pub fn open_port_folder(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
) -> Result<String, String> {
    let dir = crate::store::port_dir(local_root, settings, port_id.trim());
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    vl_platform::open_path(&dir)?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Pipes one child stream into `launch.log` and the live console/session recorder.
fn spawn_console_reader<R: Read + Send + 'static>(
    mut reader: R,
    log: Arc<Mutex<File>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut pending: Vec<u8> = Vec::new();
        let handle_line = |line: &str| {
            if let Ok(mut file) = log.lock() {
                let _ = writeln!(file, "{line}");
            }
            crate::console::feed_line(line);
        };
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(read) => {
                    pending.extend_from_slice(&buf[..read]);
                    while let Some(pos) = pending.iter().position(|byte| *byte == b'\n') {
                        let mut line: Vec<u8> = pending.drain(..=pos).collect();
                        line.pop();
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        handle_line(&String::from_utf8_lossy(&line));
                    }
                }
                Err(_) => break,
            }
        }
        if !pending.is_empty() {
            let text = String::from_utf8_lossy(&pending)
                .trim_end_matches(['\r', '\n'])
                .to_owned();
            if !text.is_empty() {
                handle_line(&text);
            }
        }
    })
}

fn spawn_reader<R: Read + Send + 'static>(mut reader: R, tx: mpsc::Sender<String>) {
    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(read) => {
                    pending.extend_from_slice(&buf[..read]);
                    while let Some(pos) = pending.iter().position(|byte| *byte == b'\n') {
                        let mut line: Vec<u8> = pending.drain(..=pos).collect();
                        if line.last() == Some(&b'\n') {
                            line.pop();
                        }
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
                    }
                }
                Err(_) => break,
            }
        }
        if !pending.is_empty() {
            let text = String::from_utf8_lossy(&pending)
                .trim_end_matches(['\r', '\n'])
                .to_owned();
            if !text.is_empty() {
                let _ = tx.send(text);
            }
        }
    });
}

fn wait_with_streamed_output(
    mut command: Command,
    program: &str,
    mut on_line: impl FnMut(String),
) -> Result<i32, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    let (tx, rx) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        spawn_reader(stdout, tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_reader(stderr, tx.clone());
    }
    drop(tx);
    for line in rx {
        on_line(line);
    }
    let status = child
        .wait()
        .map_err(|error| format!("{program}: {error}"))?;
    Ok(status.code().unwrap_or(-1))
}

fn run_argv_streaming(
    program: &str,
    argv: &[String],
    workdir: &Path,
    env: &BTreeMap<String, String>,
    on_line: impl FnMut(String),
) -> Result<i32, String> {
    let mut command = Command::new(program);
    command.args(argv).current_dir(workdir).envs(env);
    wait_with_streamed_output(command, program, on_line)
}

fn run_argv_streaming_raw(
    program: &str,
    args: &str,
    workdir: &Path,
    env: &BTreeMap<String, String>,
    on_line: impl FnMut(String),
) -> Result<i32, String> {
    let mut command = command_for(program, args);
    command.current_dir(workdir).envs(env);
    wait_with_streamed_output(command, program, on_line)
}

pub fn _touch_catalog(_catalog: &Catalog) {}

#[cfg(test)]
mod tests {
    use super::*;
    use vl_core::recipe::{FlagSpec, Recipe, RunSpec};

    fn flag(key: &str, kind: &str, default: &str) -> FlagSpec {
        FlagSpec {
            key: key.to_owned(),
            kind: kind.to_owned(),
            default: Value::String(default.to_owned()),
            ..FlagSpec::default()
        }
    }

    #[test]
    fn script_host_wraps_batch_and_powershell_files() {
        let (file, args) = script_host("app\\run.cmd", "play \"{game}\"");
        assert_eq!(file, "cmd.exe");
        assert_eq!(args, "/c \"\"app\\run.cmd\" play \"{game}\"\"");
        let (file, args) = script_host("C:\\port\\run.PS1", "");
        assert_eq!(file, "powershell.exe");
        assert_eq!(
            args,
            "-NoProfile -ExecutionPolicy Bypass -File \"C:\\port\\run.PS1\""
        );
        assert_eq!(
            script_host("game\\victory.exe", "play \"x\""),
            ("game\\victory.exe".to_owned(), "play \"x\"".to_owned())
        );
    }

    #[test]
    fn quote_matches_windows_rules() {
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(quote_arg("two words"), "\"two words\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote_arg("C:\\dir\\"), "\"C:\\dir\\\\\"");
    }

    #[test]
    fn build_args_replaces_tokens_and_applies_flags() {
        let mut recipe = Recipe {
            run: RunSpec {
                args: "run \"{gameExe}\" \"{game}\" {port}".to_owned(),
                ..RunSpec::default()
            },
            ..Recipe::default()
        };
        let flags = vec![
            LaunchFlag {
                key: "--windowed".to_owned(),
                kind: "Switch".to_owned(),
                checked: true,
                value: None,
                off_value: None,
            },
            LaunchFlag {
                key: "--res".to_owned(),
                kind: "Value".to_owned(),
                checked: true,
                value: Some("1920x1080".to_owned()),
                off_value: None,
            },
            LaunchFlag {
                key: "--name={value}".to_owned(),
                kind: "Value".to_owned(),
                checked: true,
                value: Some("my port".to_owned()),
                off_value: None,
            },
            LaunchFlag {
                key: "IGNORED".to_owned(),
                kind: "Env".to_owned(),
                checked: true,
                value: Some("1".to_owned()),
                off_value: None,
            },
            LaunchFlag {
                key: "--off".to_owned(),
                kind: "Switch".to_owned(),
                checked: false,
                value: None,
                off_value: None,
            },
        ];
        let args = build_args(
            &recipe,
            &flags,
            Path::new("C:\\games\\gta"),
            Some("C:\\games\\gta\\game.exe"),
        )
        .unwrap();
        assert_eq!(
            args,
            "run \"C:\\games\\gta\\game.exe\" \"C:\\games\\gta\" --windowed --res 1920x1080 --name=\"my port\""
        );

        recipe.run.args = "run \"{gameExe}\"".to_owned();
        assert!(build_args(&recipe, &[], Path::new("g"), None).is_err());
    }

    #[test]
    fn flags_apply_options_defaults_and_env_off_values() {
        let mut env_flag = flag("LARP_NO_MODS", "Env", "");
        env_flag.off_value = Value::String("0".to_owned());
        let mut recipe = Recipe {
            flags: vec![flag("--quality", "Value", "high"), env_flag],
            ..Recipe::default()
        };
        let mut options = Map::new();
        options.insert("--quality".to_owned(), Value::String("1".to_owned()));
        options.insert(
            "--quality:value".to_owned(),
            Value::String("ultra".to_owned()),
        );
        let flags = resolve_flags(&recipe, &options);
        assert!(flags[0].checked);
        assert_eq!(flags[0].value.as_deref(), Some("ultra"));
        assert!(!flags[1].checked);
        assert_eq!(flags[1].off_value.as_deref(), Some("0"));

        let env = build_env(&flags);
        assert_eq!(env.get("LARP_NO_MODS").map(String::as_str), Some("0"));
        let args = build_args(&recipe, &flags, Path::new("g"), None).unwrap();
        assert_eq!(args, "--quality ultra");

        options.insert("LARP_NO_MODS".to_owned(), Value::String("1".to_owned()));
        let flags = resolve_flags(&recipe, &options);
        let env = build_env(&flags);
        assert!(!env.contains_key("LARP_NO_MODS"));
        let mut settings = Settings::empty();
        settings.set("portAssets", json!({"p": "amd.zip"}));
        let prefs = crate::store::PortPrefs::default();
        recipe
            .extra
            .insert("gpuEnv".to_owned(), json!("VICTORY_D3D12_ADAPTER"));
        settings.set("gpuAdapter", json!("AMD Radeon"));
        settings.set("logLevel", json!("debug"));
        let env = launch_env(&settings, &recipe, &flags, &prefs);
        assert_eq!(env.get("LARP_NO_MODS").map(String::as_str), Some("1"));
        assert_eq!(
            env.get("VICTORY_D3D12_ADAPTER").map(String::as_str),
            Some("AMD Radeon")
        );
        assert_eq!(env.get("RUST_LOG").map(String::as_str), Some("debug"));
    }

    #[test]
    fn asset_selection_prefers_variant_and_affinity() {
        assert_eq!(asset_kind("VIctory-AMD-win64-1.2.zip"), "amd|windows");
        assert_eq!(asset_kind("build-linux.zip"), "|linux");
        assert_eq!(asset_kind("amd64-generic.zip"), "|");
        assert_eq!(
            asset_affinity("larp-amd-rx6000-2.1.zip", "larp-amd-rx6000-1.0.zip"),
            4
        );
        assert!(glob_match("game\\victory.exe", "game/victory.exe"));
        assert!(glob_match("logs/sub/a.txt", "logs/**"));
        assert!(glob_match("a/b/cargo.toml", "*.toml"));

        let asset = |name: &str, digest: Option<&str>| ReleaseAsset {
            name: name.to_owned(),
            url: format!("https://example.test/{name}"),
            size: 10,
            tag: "v1".to_owned(),
            digest: digest.map(str::to_owned),
            notes: String::new(),
            html_url: String::new(),
        };
        let candidates = vec![
            asset("port-nvidia-win64-2.0.zip", None),
            asset("port-amd-win64-2.0.zip", Some("sha256:abc")),
            asset("port-linux-2.0.tar.gz", None),
        ];
        let chosen =
            choose_github_asset(&candidates, "port-*-win64-*.zip", "port-amd-win64-1.0.zip")
                .unwrap();
        assert_eq!(chosen.name, "port-amd-win64-2.0.zip");
        let single = vec![asset("renamed-stable.zip", None)];
        assert_eq!(
            choose_github_asset(&single, "old-name-*.zip", "")
                .unwrap()
                .name,
            "renamed-stable.zip"
        );
        assert!(choose_github_asset(&single, "old-name-*.zip", "x.zip").is_some());
    }

    #[test]
    fn local_paths_and_zip_paths_are_bounded() {
        assert_eq!(
            safe_join(Path::new("app"), "game\\victory.exe"),
            Some(PathBuf::from("app/game/victory.exe"))
        );
        assert_eq!(safe_join(Path::new("app"), "../outside"), None);
        assert_eq!(safe_join(Path::new("app"), "C:\\evil"), None);
        assert_eq!(
            safe_zip_rel("dir\\file.txt"),
            Some(PathBuf::from("dir/file.txt"))
        );
        assert_eq!(safe_zip_rel("../evil"), None);
        assert!(is_junk_zip_entry(Path::new(".DS_Store"), ".DS_Store"));
    }

    #[test]
    fn launch_runs_a_script_streams_console_and_keeps_a_session_report() {
        use std::time::SystemTime;
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("vl-launch-{}-{unique}", std::process::id()));
        let workspace = root.join("ports");
        let port_id = "console-test";
        let app_dir = workspace.join(port_id).join("app");
        fs::create_dir_all(&app_dir).unwrap();

        let mut settings = Settings::empty();
        settings.set("workspaceRoot", json!(workspace.to_string_lossy()));
        settings.set("sessionReports", json!(true));
        settings.set("sessionSystem", json!(true));
        settings.set("gameFolder", json!(root.join("games").to_string_lossy()));

        #[cfg(target_os = "windows")]
        let (script_name, script) = (
            "run-test.cmd",
            "@echo off\r\necho 75 fps, 13.3 ms/frame\r\necho hello warning here\r\nping -n 3 127.0.0.1 >nul\r\necho 75 fps, 13.3 ms/frame\r\nexit /b 0\r\n",
        );
        #[cfg(target_os = "linux")]
        let (script_name, script) = (
            "run-test.sh",
            "#!/bin/sh\necho '75 fps, 13.3 ms/frame'\necho 'hello warning here'\nsleep 2\necho '75 fps, 13.3 ms/frame'\nexit 0\n",
        );
        let script_path = app_dir.join(script_name);
        fs::write(&script_path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&script_path).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&script_path, permissions).unwrap();
        }

        let recipe = Recipe {
            id: port_id.to_owned(),
            display: "Console Test".to_owned(),
            run: RunSpec {
                exe: format!("app/{script_name}"),
                args: String::new(),
                working_dir: "app".to_owned(),
                ..RunSpec::default()
            },
            ..Recipe::default()
        };
        let catalog = Catalog {
            recipes: vec![recipe],
            runners: Vec::new(),
        };
        update_state(
            &root,
            &settings,
            port_id,
            &[
                ("phase", Value::String("Ready".to_owned())),
                (
                    "exe",
                    Value::String(script_path.to_string_lossy().into_owned()),
                ),
            ],
        )
        .unwrap();

        let (tx, _rx) = mpsc::channel();
        let reporter = Reporter::new(tx, "launch", Some(port_id.to_owned()));
        let message = launch(&root, &settings, &catalog, port_id, false, &reporter)
            .expect("launch should start the script");
        assert!(message.contains("started (pid"), "{message}");

        let snap = crate::console::snapshot().expect("console session exists");
        assert_eq!(snap.port_id, port_id);
        assert_eq!(snap.port_name, "Console Test");
        assert!(crate::console::active());

        let deadline = Instant::now() + Duration::from_secs(15);
        let mut finished = None;
        while Instant::now() < deadline {
            let snap = crate::console::snapshot().expect("console session");
            if snap.finished {
                finished = Some(snap);
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let snap = finished.expect("console session should finish");
        assert!(!snap.running);
        assert!(!snap.stopped);
        assert_eq!(snap.exit_code, 0, "exit code");
        assert_eq!(snap.status, "Process exited.");
        assert!(
            snap.elapsed_seconds >= 1.5,
            "elapsed {}",
            snap.elapsed_seconds
        );
        assert!(snap.line_count >= 2, "lines {}", snap.line_count);
        assert!(snap.warn_count >= 1, "warnings {}", snap.warn_count);
        assert!(
            snap.lines
                .iter()
                .any(|line| line.contains("75 fps, 13.3 ms/frame"))
        );
        assert_eq!(snap.fps_current, 75.0);
        assert!((snap.fps_avg - 75.0).abs() < 1e-6, "avg {}", snap.fps_avg);
        assert_eq!(snap.fps_median, 75.0);
        assert_eq!(snap.fps_low1, 75.0);
        assert_eq!(snap.fps_low5, 75.0);
        assert!(snap.frames > 0, "estimated frames");
        assert!(
            snap.bands
                .iter()
                .any(|(label, percent)| label == "60+" && *percent == 100.0)
        );

        // state.json: the waiter moved Running -> Stopped and kept playtime and the exit code.
        let state = crate::store::load_state(&root, &settings, port_id);
        assert_eq!(get_text(&state, "phase").as_deref(), Some("Stopped"));
        assert_eq!(state.get("runs").and_then(Value::as_i64), Some(1));
        assert!(state.get("pid").is_none(), "pid cleared: {state}");
        assert_eq!(state.get("lastExitCode").and_then(Value::as_i64), Some(0));
        assert!(
            state
                .get("playtimeSeconds")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                >= 1
        );

        // The report is in the schema sessions.rs loads.
        let loaded = crate::sessions::SessionsSnapshot::load(&root);
        assert_eq!(loaded.reports.len(), 1, "one kept session");
        let report = &loaded.reports[0];
        assert_eq!(report.port_id, port_id);
        assert_eq!(report.port_name, "Console Test");
        assert_eq!(report.exit_code, 0);
        assert_eq!(report.avg_fps, 75.0);
        assert_eq!(report.low1_fps, 75.0);
        assert_eq!(report.samples.len(), 2);
        assert_eq!(report.samples[0].fps, 75.0);
        assert!(report.whole_session);
        assert!(report.seconds >= 1.5, "seconds {}", report.seconds);
        assert!(report.has_frames());
        assert_eq!(report.bands[6].label, "60+");
        assert_eq!(report.bands[6].percent, 100.0);
        assert!(report.shots.is_empty());
        assert_eq!(report.frame_source, "build");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn recipe_files_refresh_with_current_paths() {
        let app = std::env::temp_dir().join(format!(
            "vl-helpers-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&app).unwrap();
        let recipe = Recipe {
            files: vec![vl_core::recipe::FileSpec {
                path: "game-dir.txt".to_owned(),
                text: "{game}\r\n".to_owned(),
                extra: Default::default(),
            }],
            ..Recipe::default()
        };
        let game_dir = std::path::PathBuf::from(r"J:\ViceLauncher\ports\larp-more-better\game");
        let warnings = write_recipe_files(&app, &recipe, &game_dir, None);
        assert!(warnings.is_empty(), "{warnings:?}");
        let written = fs::read_to_string(app.join("game-dir.txt")).unwrap();
        assert_eq!(written.trim(), game_dir.to_string_lossy());
        let _ = fs::remove_dir_all(&app);
    }

    #[test]
    fn cargo_build_args_match_recipes() {
        assert_eq!(
            cargo_build_argv("--locked -p vice-tay", 3),
            vec![
                "build",
                "--release",
                "--locked",
                "-p",
                "vice-tay",
                "--jobs",
                "3"
            ]
        );
        assert_eq!(
            cargo_build_argv(
                "--locked --profile diag -p leonida --features diagnostics,mimalloc",
                2
            ),
            vec![
                "build",
                "--locked",
                "--profile",
                "diag",
                "-p",
                "leonida",
                "--features",
                "diagnostics,mimalloc",
                "--jobs",
                "2"
            ]
        );
        assert_eq!(
            cargo_build_argv("--locked -p victory --jobs 5", 2),
            vec![
                "build",
                "--release",
                "--locked",
                "-p",
                "victory",
                "--jobs",
                "5"
            ]
        );
        assert_eq!(cargo_jobs(8), 1);
        assert!((1..=2).contains(&cargo_jobs(16)));
    }

    #[test]
    fn cargo_prep_builds_a_small_crate() {
        let root = std::env::temp_dir().join(format!(
            "vl-cargo-prep-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let app = root.join("app");
        fs::create_dir_all(app.join("src")).unwrap();
        fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"prep_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(app.join("src").join("main.rs"), "fn main() {}\n").unwrap();
        let recipe = Recipe {
            prep: vl_core::recipe::PrepSpec {
                kind: "cargo".to_owned(),
                ..Default::default()
            },
            ..Recipe::default()
        };
        let (tx, _rx) = mpsc::channel();
        let reporter = Reporter::new(tx, "test", None);
        let mut log = InstallLog::new(&reporter, &root.join("install.log"));
        prep_cargo(&Settings::empty(), &recipe, &app, &mut log).expect("cargo prep");
        let exe = if cfg!(target_os = "windows") {
            app.join("target").join("release").join("prep_probe.exe")
        } else {
            app.join("target").join("release").join("prep_probe")
        };
        assert!(exe.is_file(), "built exe at {}", exe.display());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn larp_more_better_helper_uses_the_current_launcher() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runners.json");
        let raw = fs::read_to_string(&path).expect("runners.json");
        let runners = vl_core::runner::parse_runners(&raw).expect("runners parse");
        let runner = runners
            .iter()
            .find(|runner| runner.id == "larp-more-better")
            .expect("larp-more-better runner");
        let script = runner
            .recipe
            .files
            .iter()
            .find(|file| file.path == "run-vicelauncher.ps1")
            .map(|file| file.text.as_str())
            .expect("helper script");
        assert!(script.contains("larp-launcher.exe"));
        assert!(script.contains("--play"));
        assert!(!script.contains("bin\\launch.ps1"));
    }
}
