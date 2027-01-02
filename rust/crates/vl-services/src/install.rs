//! Install, update, uninstall, launch and stop engines (ported from the C# client).

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::progress::Reporter;
use crate::updater::{glob_match, is_zip, sha256_file};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};
use vl_core::count_text;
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

/// The port can be played.
pub(crate) fn is_installed(local_root: &Path, settings: &Settings, id: &str) -> bool {
    is_ready_phase(&state_phase(&crate::store::load_state(
        local_root, settings, id,
    )))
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

pub const INSTALL_CANCELLED: &str = "Install cancelled.";

#[derive(Default)]
struct InstallCancel {
    cancelled: AtomicBool,
    child: Mutex<Option<u32>>,
}

impl InstallCancel {
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(INSTALL_CANCELLED.to_owned())
        } else {
            Ok(())
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let pid = self.child.lock().ok().and_then(|guard| *guard);
        if let Some(pid) = pid {
            let _ = vl_platform::stop_process_tree(pid);
        }
    }

    fn set_child(&self, pid: u32) {
        if let Ok(mut guard) = self.child.lock() {
            *guard = Some(pid);
        }
    }

    fn clear_child(&self) {
        if let Ok(mut guard) = self.child.lock() {
            *guard = None;
        }
    }
}

fn install_cancels() -> &'static Mutex<HashMap<String, Arc<InstallCancel>>> {
    static CANCELS: OnceLock<Mutex<HashMap<String, Arc<InstallCancel>>>> = OnceLock::new();
    CANCELS.get_or_init(|| Mutex::new(HashMap::new()))
}

struct CancelGuard {
    key: String,
    state: Arc<InstallCancel>,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = install_cancels().lock()
            && map
                .get(&self.key)
                .is_some_and(|state| Arc::ptr_eq(state, &self.state))
        {
            map.remove(&self.key);
        }
    }
}

/// Cancels an active install or setup process for this port.
pub fn cancel_install(port_id: &str) -> Result<String, String> {
    let id = port_id.trim();
    if id.is_empty() {
        return Err("A port id is required.".to_owned());
    }
    let state = install_cancels()
        .lock()
        .ok()
        .and_then(|map| map.get(&registry_key(id)).cloned())
        .ok_or_else(|| format!("{id} is not installing."))?;
    state.cancel();
    Ok(format!("{id}: cancelling…"))
}

/// Why a cargo build failed. Its last lines are often only warnings, so the reason is picked out
/// while the build runs.
#[derive(Default)]
struct BuildError {
    error: Option<String>,
    symbol: Option<String>,
}

impl BuildError {
    fn read(&mut self, line: &str) {
        let line = line.trim();
        let slot = if line.starts_with("error:") || line.starts_with("error[") {
            &mut self.error
        } else if line.contains("undefined reference to")
            || line.contains("unresolved external")
            // The linker's own words; rustc only says that linking failed.
            || (["ld.exe:", "/ld:", "ld: "].iter().any(|name| line.contains(name))
                && !line.contains("warning"))
        {
            &mut self.symbol
        } else {
            return;
        };
        slot.get_or_insert_with(|| line.chars().take(300).collect());
    }

    /// Visual Studio's `link.exe` is missing, or another program of that name was found.
    #[cfg(any(target_os = "windows", test))]
    fn needs_other_linker(&self) -> bool {
        self.error
            .as_deref()
            .is_some_and(|error| error.contains("`link.exe`"))
    }

    fn message(&self, code: i32) -> String {
        let mut out = format!("cargo exited with {code}. See the log.");
        for line in [&self.error, &self.symbol].into_iter().flatten() {
            out.push('\n');
            out.push_str(line);
        }
        out
    }
}

struct InstallLog<'a> {
    progress: &'a Reporter,
    file: Option<File>,
    cancel: Arc<InstallCancel>,
    /// The share of the whole job the current step fills, in percent.
    range: Cell<(f64, f64)>,
    /// What the bar shows now; it never goes back.
    shown: Cell<f64>,
    /// The port is built on this PC, which takes most of the time.
    builds: Cell<bool>,
    /// How many downloads the virus check found clean.
    clean: usize,
    /// Why a download could not be checked for viruses.
    unchecked: Option<String>,
    /// Takes what an update replaces, to go back to it later.
    keeper: Option<crate::previous::Keeper>,
}

/// A line in which cargo or git says how far it is: percent and what it is doing.
fn step_of(line: &str) -> Option<(f64, String)> {
    let line = line.trim_start_matches("\u{1b}[K").trim();
    if line.starts_with("Building [") {
        let (_, rest) = line.split_once("] ")?;
        let (count, what) = rest.split_once(':').unwrap_or((rest, ""));
        let (done, total) = count.trim().split_once('/')?;
        let (done, total): (f64, f64) = (done.parse().ok()?, total.parse().ok()?);
        if total <= 0.0 {
            return None;
        }
        let what: String = what.trim().chars().take(60).collect();
        return Some((
            (done * 100.0 / total).clamp(0.0, 100.0),
            format!("Building {done:.0} of {total:.0} {what}")
                .trim_end()
                .to_owned(),
        ));
    }
    // git downloads, unpacks and then writes the files.
    let line = line.strip_prefix("remote: ").unwrap_or(line);
    let (name, rest) = line.split_once(':')?;
    let (from, to, label) = match name {
        "Receiving objects" => (0.0, 80.0, "Downloading the source"),
        "Resolving deltas" => (80.0, 90.0, "Unpacking the source"),
        "Updating files" => (90.0, 100.0, "Writing the source files"),
        _ => return None,
    };
    let done: f64 = rest.split_once('%')?.0.trim().parse().ok()?;
    Some((from + (to - from) * done / 100.0, label.to_owned()))
}

impl<'a> InstallLog<'a> {
    fn new(progress: &'a Reporter, path: &Path) -> Self {
        Self::with_cancel(progress, path, Arc::new(InstallCancel::default()))
    }

    fn with_cancel(progress: &'a Reporter, path: &Path, cancel: Arc<InstallCancel>) -> Self {
        let file = OpenOptions::new().create(true).append(true).open(path).ok();
        Self {
            progress,
            file,
            cancel,
            range: Cell::new((0.0, 100.0)),
            shown: Cell::new(0.0),
            builds: Cell::new(false),
            clean: 0,
            unchecked: None,
            keeper: None,
        }
    }

    /// Before anything of a download is unpacked or run.
    fn virus_check(&mut self, file: &Path, name: &str, settings: &Settings) -> Result<(), String> {
        if !crate::virus::wanted(settings) {
            self.unchecked = Some("the virus check is turned off in Settings".to_owned());
            return Ok(());
        }
        self.cancel.check()?;
        self.progress(Some(100.0), format!("Checking {name} for viruses"));
        match crate::virus::check_download(file, name)? {
            None => {
                self.clean += 1;
                self.line(format!("Virus check: no threats found in {name}."));
            }
            Some(why) => {
                self.line(format!(
                    "Virus check: {name} was not checked, because {why}."
                ));
                self.unchecked = Some(why);
            }
        }
        self.cancel.check()
    }

    fn line(&mut self, text: impl AsRef<str>) {
        let text = text.as_ref();
        if let Some((percent, detail)) = step_of(text) {
            self.progress(Some(percent), detail);
            return;
        }
        // Logs are copied into reports and issues; a GitHub token typed by the user never is.
        let text = crate::net::redact_secrets(text);
        if let Some(file) = self.file.as_mut() {
            let _ = writeln!(file, "{text}");
        }
        self.progress.log(text);
    }

    /// The next step runs from `from` to `to` percent of the whole job.
    fn stage(&self, from: f64, to: f64) {
        self.range.set((from, to));
    }

    fn unpacking(&self) {
        let (from, to) = if self.builds.get() {
            (25.0, 32.0)
        } else {
            (75.0, 92.0)
        };
        self.stage(from, to);
    }

    /// The next step takes `share` of what is left to do.
    fn next(&self, share: f64) {
        let from = self.shown.get();
        self.stage(from, from + (98.0 - from).max(0.0) * share);
    }

    /// `percent` is how far the current step is; the bar shows the whole job.
    fn progress(&self, percent: Option<f64>, detail: impl Into<String>) {
        let (from, to) = self.range.get();
        let share = percent.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0;
        let now = (from + (to - from) * share).max(self.shown.get());
        self.shown.set(now);
        self.progress.progress(Some(now), detail);
    }

    fn download(
        &mut self,
        url: &str,
        dest: &Path,
        settings: &Settings,
        expected: u64,
    ) -> Result<(), String> {
        self.cancel.check()?;
        let cancel = self.cancel.clone();
        let mut candidates = vec![url.to_owned()];
        candidates.extend(mirror_fallbacks(url));
        let mut last_error = String::new();
        for attempt in 1..=3 {
            for (index, candidate) in candidates.iter().enumerate() {
                cancel.check()?;
                let mut last_pct = -5.0_f64;
                let mut last_bucket = u64::MAX;
                let result = crate::net::download_to_with_cancel(
                    candidate,
                    dest,
                    Some(settings),
                    &mut |done, total| {
                        let total = total
                            .filter(|value| *value > 0)
                            .or_else(|| (expected > 0).then_some(expected));
                        if let Some(total) = total {
                            let pct = (done as f64 * 100.0 / total as f64).clamp(0.0, 100.0);
                            if pct - last_pct >= 1.0 {
                                last_pct = pct;
                                self.progress(
                                    Some(pct),
                                    format!(
                                        "Downloading: {} of {}",
                                        megabytes(done),
                                        megabytes(total)
                                    ),
                                );
                            }
                        } else {
                            let bucket = done / (1024 * 1024);
                            if bucket != last_bucket {
                                last_bucket = bucket;
                                self.progress(None, format!("Downloading: {}", megabytes(done)));
                            }
                        }
                    },
                    &|| cancel.is_cancelled(),
                );
                match result {
                    Ok(()) => {
                        if index > 0 {
                            self.line("Downloaded from GitHub after the mirror download failed.");
                        } else if attempt > 1 {
                            self.line("Download completed after retrying.");
                        }
                        return Ok(());
                    }
                    Err(error) => {
                        if cancel.is_cancelled() {
                            return Err(INSTALL_CANCELLED.to_owned());
                        }
                        last_error = error;
                        let _ = fs::remove_file(dest);
                        if index + 1 < candidates.len() {
                            self.line(format!(
                                "Mirror download failed ({last_error}); trying GitHub instead."
                            ));
                            continue;
                        }
                        if attempt < 3 {
                            self.line(format!(
                                "Download interrupted ({last_error}); retrying {} of 3.",
                                attempt + 1
                            ));
                            for _ in 0..(attempt * 20) {
                                cancel.check()?;
                                thread::sleep(Duration::from_millis(100));
                            }
                        }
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

/// Original GitHub download URLs for a Gitea/lucia.st mirror asset, when it has a GitHub form.
fn mirror_fallbacks(url: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some((_, rest)) = url.split_once("://") else {
        return out;
    };
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index + 1..]),
        None => (rest, ""),
    };
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or(authority)
        .split(':')
        .next()
        .unwrap_or(authority)
        .to_ascii_lowercase();
    let seg: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let mut add_github = |owner: &str, repo: &str, tag: &str, asset: &str| {
        // An owner with a dot is another host ("git.vodka.build"), not a GitHub name.
        if owner.is_empty()
            || owner.contains('.')
            || repo.is_empty()
            || tag.is_empty()
            || asset.is_empty()
        {
            return;
        }
        let fallback = format!("https://github.com/{owner}/{repo}/releases/download/{tag}/{asset}");
        if !fallback.eq_ignore_ascii_case(url) {
            out.push(fallback);
        }
    };
    if host == "git.gtahub.st" {
        if seg.len() >= 6
            && seg[0].eq_ignore_ascii_case("github")
            && seg[1].contains("--")
            && seg[2].eq_ignore_ascii_case("releases")
            && seg[3].eq_ignore_ascii_case("download")
        {
            let (owner, repo) = seg[1].split_once("--").unwrap_or(("", ""));
            add_github(owner, repo, seg[4], &seg[5..].join("/"));
        } else if seg.len() >= 5
            && seg[2].eq_ignore_ascii_case("releases")
            && seg[3].eq_ignore_ascii_case("download")
        {
            add_github(seg[0], seg[1], seg[4], &seg[5..].join("/"));
        }
    } else if host == "lucia.st" {
        if seg.len() >= 4 && seg[0].eq_ignore_ascii_case("releases") && seg[1].contains("--") {
            let (owner, repo) = seg[1].split_once("--").unwrap_or(("", ""));
            add_github(owner, repo, seg[2], &seg[3..].join("/"));
        }
    } else if host == "git.larpcity.xyz"
        && seg.len() >= 5
        && seg[2].eq_ignore_ascii_case("releases")
        && seg[3].eq_ignore_ascii_case("download")
    {
        add_github(seg[0], seg[1], seg[4], &seg[5..].join("/"));
    }
    out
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

/// The release a port update installed: what the What's New popup shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallRelease {
    pub tag: String,
    pub notes: String,
    pub url: String,
}

/// One install's result, with the release details the UI needs after an update.
#[derive(Debug, Clone, Default)]
pub struct InstallResult {
    pub message: String,
    pub was_update: bool,
    pub release: InstallRelease,
}

/// Installs or updates one port. Keeps `state.json` and `<port>/app`, `game`, `archive`, `logs` in sync.
pub fn install(
    local_root: &Path,
    assets: Option<&AssetLayout>,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<String, String> {
    install_with_result(local_root, assets, settings, port_id, recipe, progress)
        .map(|result| result.message)
}

/// Repo overrides saved from Tools apply to every fetch path, not only update checks.
fn repo_overridden_recipe(settings: &Settings, id: &str, recipe: &Recipe) -> Recipe {
    let Some(map) = settings.raw("repoOverrides").and_then(Value::as_object) else {
        return recipe.clone();
    };
    let Some(value) = map
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(id.trim()))
        .and_then(|(_, value)| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return recipe.clone();
    };
    let mut owned = recipe.clone();
    owned.repo = value.to_owned();
    owned
}

pub fn install_with_result(
    local_root: &Path,
    _assets: Option<&AssetLayout>,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<InstallResult, String> {
    let id = port_id.trim();
    if id.is_empty() {
        return Err("A port id is required.".to_owned());
    }
    if is_running_anywhere(local_root, settings, id) {
        return Err(format!("{id} is running. Stop it first."));
    }
    let recipe = repo_overridden_recipe(settings, id, recipe);
    crate::net::remember_proxy(settings);
    let cancel = Arc::new(InstallCancel::default());
    let cancel_key = registry_key(id);
    if let Ok(mut map) = install_cancels().lock() {
        if map.contains_key(&cancel_key) {
            return Err(format!("{id} is already being installed."));
        }
        map.insert(cancel_key.clone(), cancel.clone());
    }
    crate::store::ensure_port_dirs(local_root, settings, id);
    let _cancel_guard = CancelGuard {
        key: cancel_key,
        state: cancel.clone(),
    };
    let log_path = crate::store::logs_dir(local_root, settings, id).join("install.log");
    let mut log = InstallLog::with_cancel(progress, &log_path, cancel.clone());

    let state = crate::store::load_state(local_root, settings, id);
    let previous_phase = state_phase(&state);
    let was_runnable = is_ready_phase(&previous_phase) && state_can_launch(&state);

    let game_folder_raw = settings
        .game_folder()
        .map(str::trim)
        .filter(|folder| !folder.is_empty())
        .map(str::to_owned);
    // A Mac port asks for the game folder itself, so the launcher needs none and links nothing.
    let game_folder_raw = if crate::mac::is_mac_port(&recipe) {
        Some(String::new())
    } else {
        game_folder_raw
    };
    let game_root = game_folder_raw
        .as_deref()
        .map(crate::store::expand_env)
        .map(PathBuf::from)
        .filter(|path| path.is_dir() || crate::mac::is_mac_port(&recipe));

    let validation = (|| -> Result<(), String> {
        if crate::mac::ON_MAC && !cfg!(test) && !crate::mac::is_mac_port(&recipe) {
            return Err("This port has no Mac version, so it cannot be installed here.".to_owned());
        }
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

    // Keep the saves safe across an install or update, like the clients do. Some ports keep them in
    // the folder an update replaces, so without a copy nothing is touched.
    let save_catalog = crate::catalog::Catalog {
        recipes: vec![recipe.clone()],
        runners: Vec::new(),
    };
    let keep = settings.integer("autoSaveKeep", 5).max(0) as usize;
    let ready = validation.and_then(|()| {
        crate::saves_ops::auto_backup(
            local_root,
            settings,
            &save_catalog,
            id,
            "before update",
            keep,
        )
        .map_err(|error| {
            format!("Nothing was changed: the saves could not be backed up first ({error})")
        })
    });
    match ready {
        Ok(Some(path)) if !path.trim().is_empty() => {
            log.line(format!("Save backup kept before update: {path}."));
        }
        Ok(_) => {}
        Err(error) => {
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
    if was_runnable && crate::store::own_copy(settings, id).is_none() {
        let port = crate::store::port_dir(local_root, settings, id);
        let mut state = state.clone();
        // A Mac app updates itself too, so what is kept goes by the version it is now.
        if crate::mac::is_mac_port(&recipe)
            && let Some(app) = resolve_port_path(local_root, settings, id, &recipe.run.exe)
            && let Some(version) = crate::mac::app_version(&app)
            && !state["installedRef"]
                .as_str()
                .is_some_and(|tag| crate::mac::is_version(tag, &version))
        {
            state["installedRef"] = Value::String(version);
        }
        log.keeper = crate::previous::Keeper::new(port, &recipe, &state);
    }
    let game_root = game_root.expect("validated above");
    let game_root_raw = game_folder_raw.expect("validated above");

    let result = run_install(
        local_root,
        settings,
        id,
        &recipe,
        &game_root_raw,
        &game_root,
        &state,
        &mut log,
    );

    match result {
        Ok(outcome) => {
            let snapshot = outcome.snapshot;
            if let Some(keeper) = log.keeper.take()
                && let Err(error) = keeper.finish(outcome.installed_ref.as_deref().unwrap_or(""))
            {
                log.line(format!("The version before this one was not kept: {error}"));
            }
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
                    (
                        "scannedUtc",
                        if log.clean > 0 && log.unchecked.is_none() {
                            Value::String(crate::store::now_iso())
                        } else {
                            Value::Null
                        },
                    ),
                    (
                        "scanNote",
                        log.unchecked.clone().map_or(Value::Null, Value::String),
                    ),
                    (crate::previous::LEFT, Value::Null),
                ],
            )?;
            if let (Some(own), Some(version)) = (
                crate::store::own_copy(settings, id),
                outcome.installed_ref.as_deref(),
            ) {
                crate::own_ports::note_version(&own, version);
            }
            log.stage(0.0, 100.0);
            log.progress(Some(100.0), "Ready");
            log.line("Install finished.");
            let was_installed = is_ready_phase(&previous_phase) && was_runnable;
            let verb = if was_installed {
                "updated"
            } else {
                "installed"
            };
            let message = match outcome.installed_ref.as_deref() {
                Some(reference) if !reference.is_empty() => {
                    format!("{id} was {verb} ({reference}).")
                }
                _ => format!("{id} was {verb}."),
            };
            let result = InstallResult {
                message,
                was_update: was_installed,
                release: outcome.release,
            };
            if was_installed {
                progress.release_installed(result.release.clone());
            }
            Ok(result)
        }
        Err(error) => {
            if let Some(keeper) = log.keeper.take()
                && let Err(error) = keeper.roll_back()
            {
                log.line(format!(
                    "The version from before could not be put back: {error}"
                ));
            }
            let cancelled = cancel.is_cancelled();
            let error = if cancelled {
                INSTALL_CANCELLED.to_owned()
            } else {
                error
            };
            let phase = if was_runnable {
                previous_phase
            } else if cancelled {
                "Cancelled".to_owned()
            } else {
                "Failed".to_owned()
            };
            if cancelled {
                log.line("Install cancelled.");
            } else {
                log.line(format!("FAILED: {error}"));
            }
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

/// Downloads or clones a port's source into the normal cache/checkout without extracting,
/// linking, building or marking it installed. A later `install` reuses the cached download.
pub fn prefetch(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    if id.is_empty() {
        return Err("A port id is required.".to_owned());
    }
    let recipe = repo_overridden_recipe(settings, id, recipe);
    crate::net::remember_proxy(settings);
    crate::store::ensure_port_dirs(local_root, settings, id);
    let log_path = crate::store::logs_dir(local_root, settings, id).join("prefetch.log");
    let mut log = InstallLog::new(progress, &log_path);
    log.line(format!(
        "Prefetching {id} from {} ({})",
        recipe.repo.trim(),
        recipe.source.kind.trim()
    ));

    let size_text = |path: &Path| megabytes(fs::metadata(path).map(|meta| meta.len()).unwrap_or(0));
    match recipe.source.kind.trim() {
        "release" => {
            let fetched = fetch_release_archive(local_root, settings, id, &recipe, &mut log)?;
            let size = size_text(&fetched.file);
            let message = format!(
                "Downloaded {} ({size}). It installs once the required runtime packs are ready.",
                fetched.asset.name
            );
            log.progress(Some(100.0), "Downloaded");
            log.line(&message);
            Ok(message)
        }
        "url" => {
            let newest = newest_build(settings, &recipe, &mut log)?;
            let recipe = newest.as_ref().map_or(&recipe, |(recipe, _)| recipe);
            let (file, name) = fetch_url_archive(local_root, settings, id, recipe, &mut log)?;
            let size = size_text(&file);
            let message = format!(
                "Downloaded {name} ({size}). It installs once the required runtime packs are ready."
            );
            log.progress(Some(100.0), "Downloaded");
            log.line(&message);
            Ok(message)
        }
        "git" => {
            #[cfg(target_os = "windows")]
            if !command_succeeds("git", &["--version"]) {
                return Err(
                    "Git is needed to download this port's source. Install it on the Runtime packs page, then retry the download."
                        .to_owned(),
                );
            }
            install_git(local_root, settings, id, &recipe, &mut log)?;
            let message = format!(
                "Downloaded the source for {id}. It builds and installs once the required runtime packs are ready."
            );
            log.progress(Some(100.0), "Source downloaded");
            log.line(&message);
            Ok(message)
        }
        kind => Err(format!(
            "This port has no automatic download ({kind}). Pick another port, or install it later from Ports."
        )),
    }
}

struct InstallOutcome {
    installed_ref: Option<String>,
    ref_kind: String,
    exe: Option<String>,
    work_dir: Option<String>,
    snapshot: Value,
    release: InstallRelease,
}

struct ReleaseInstall {
    installed_ref: String,
    release: InstallRelease,
}

fn own_copy_missing(own: &crate::store::OwnCopy) -> String {
    format!(
        "Your copy of this port is not in {} any more. Connect that drive, or pick its folder again in Tools.",
        own.folder.display()
    )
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
    log.cancel.check()?;
    let builds = matches!(
        recipe.prep.kind.trim().to_ascii_lowercase().as_str(),
        "cargo" | "setup-cmd"
    );
    log.builds.set(builds);
    log.stage(1.0, 10.0);
    if crate::mac::is_mac_port(recipe) {
        return install_mac_port(local_root, settings, port_id, recipe, log);
    }
    let own = crate::store::own_copy(settings, port_id);
    if let Some(own) = &own {
        if !crate::own_ports::can_update(recipe) {
            return Err("This port is built from its source. Update your own copy yourself, or go back to ViceLauncher's folder in Tools.".to_owned());
        }
        if !own.folder.is_dir() {
            return Err(own_copy_missing(own));
        }
        log.line(format!(
            "Installing into your own folder, {}. No game files are linked.",
            own.folder.display()
        ));
    }
    crate::store::ensure_port_dirs(local_root, settings, port_id);
    let app = crate::store::app_dir(local_root, settings, port_id);
    let game_dir = play_game_dir(local_root, settings, port_id);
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

    if own.is_none()
        && (snapshot_empty || game_dir_empty || !old_game_root.eq_ignore_ascii_case(game_root_raw))
    {
        log.progress(None, "Linking game files");
        // If this is cut short, the next install links again instead of trusting half a folder.
        update_state(local_root, settings, port_id, &[("snapshot", json!([]))])?;
        if game_dir.exists() {
            clear_dir(&game_dir)?;
        }
        fs::create_dir_all(&game_dir)
            .map_err(|error| format!("{}: {error}", game_dir.display()))?;

        let cancel = log.cancel.clone();
        let result = link_game_files(
            game_root,
            &game_dir,
            &recipe.writable,
            &cancel,
            &mut |done, total| {
                log.progress(
                    Some(done as f64 * 100.0 / total.max(1) as f64),
                    format!("Linking game files, {done} of {total}"),
                );
            },
        )?;
        log.line(format!(
            "Linked {} files, copied {} of {}.",
            result.linked, result.copied, result.total
        ));
        if result.symlinked > 0 {
            log.line(format!(
                "Symlinked {}: this filesystem cannot hardlink. No space is used, but keep the game folder where it is.",
count_text(result.symlinked, "file")));
        }
        if result.copied > 0 {
            log.line(format!(
                "Copied {} instead of linking. That uses real disk space.",
                count_text(result.copied, "file")
            ));
        }
        if result.skipped > 0 {
            log.line(format!(
                "Skipped {}.",
                count_text(result.skipped, "protected or unreadable file")
            ));
        }
        snapshot = serde_json::to_value(snapshot_dir(game_root))
            .map_err(|error| format!("could not store the game snapshot: {error}"))?;
    }

    #[cfg(not(target_os = "windows"))]
    if port_id.eq_ignore_ascii_case("pengvin") {
        if find_game_exe(&game_dir).is_none()
            && let Some(real) = find_real_game_exe(game_root_raw, 0)
        {
            link_game_exe_into(&game_dir, &real, log);
        }
        ensure_pengvin_game_names(&game_content_dir(&game_dir), log);
    }

    // 2. the port itself
    log.cancel.check()?;
    let kind = recipe.source.kind.trim();
    let mut release = InstallRelease::default();
    log.stage(10.0, if builds { 25.0 } else { 75.0 });
    let (installed_ref, ref_kind) = match kind {
        "url" => {
            if builds && let Some(keeper) = &mut log.keeper {
                keeper.keep_built(&app)?;
            }
            (
                Some(install_url(local_root, settings, port_id, recipe, log)?),
                "url".to_owned(),
            )
        }
        "release" => {
            let installed = install_release(local_root, settings, port_id, recipe, log)?;
            release = installed.release;
            (Some(installed.installed_ref), "release".to_owned())
        }
        "git" => {
            if let Some(keeper) = &mut log.keeper {
                keeper.keep_checkout(&app)?;
            }
            install_git(local_root, settings, port_id, recipe, log)?;
            // What an earlier build left in target came from source that was checked then.
            for entry in fs::read_dir(&app).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name != ".git" && name != "target" && !entry.path().is_symlink() {
                    log.virus_check(&entry.path(), &name, settings)?;
                }
            }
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
    log.cancel.check()?;
    log.next(if builds { 0.1 } else { 0.5 });
    prep(settings, recipe, &app, &game_dir, log)?;
    log.cancel.check()?;
    #[cfg(not(target_os = "windows"))]
    if recipe
        .extra
        .get("linuxCompiler")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        log.next(0.5);
        log.progress(None, "Installing the shader compiler");
        ensure_linux_d3dcompiler(&app, settings, log)?;
        log.cancel.check()?;
    }

    // A port that rewrote one of the linked game files did so through the link: report it once here.
    let prior: Vec<FileStamp> = serde_json::from_value(snapshot.clone()).unwrap_or_default();
    if !prior.is_empty() {
        let changed = verify_game_folder(game_root, &prior);
        let damaged: Vec<&String> = changed.iter().filter(|rel| is_game_asset(rel)).collect();
        if !damaged.is_empty() {
            if recipe.prep.kind.trim() == "setup-cmd" {
                return Err(format!(
                    "The port's own setup changed {} of your game files: {}. Check them before playing.",
                    damaged.len(),
                    damaged
                        .iter()
                        .take(3)
                        .map(|rel| rel.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            log.line(format!(
                "WARNING: {} changed while installing ({}). The launcher only links the game files, so another program wrote them: the game running in another port, a backup or antivirus tool, or a script you ran. Check them if that was not you.",
count_text(damaged.len(), "game file"),
damaged
                    .iter()
                    .take(3)
                    .map(|rel| rel.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")));
            snapshot = serde_json::to_value(snapshot_dir(game_root))
                .map_err(|error| format!("could not store the game snapshot: {error}"))?;
        }
        let others: Vec<&String> = changed.iter().filter(|rel| !is_game_asset(rel)).collect();
        if !others.is_empty() {
            log.line(format!(
                "Note: {} in the game folder changed while installing ({}). None is a game archive or executable, so this is another program writing there, usually a mod.",
count_text(others.len(), "other file"),
others
                    .iter()
                    .take(3)
                    .map(|rel| rel.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")));
        }
    }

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
        release,
    })
}

/// Fetches a Mac port and puts its app in place. The app does the rest of its setup itself.
#[cfg(target_os = "macos")]
fn install_mac_port(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<InstallOutcome, String> {
    let mac = crate::mac::this_mac();
    if let Some(reason) = crate::mac::blocked(recipe, &mac) {
        return Err(reason);
    }
    if let Some(note) = crate::mac::short_of_memory(recipe, &mac) {
        log.line(note);
    }
    crate::store::ensure_port_dirs(local_root, settings, port_id);
    log.stage(5.0, 85.0);
    let fetched = fetch_release_archive(local_root, settings, port_id, recipe, log)?;
    log.cancel.check()?;
    log.stage(85.0, 99.0);
    log.progress(None, format!("Unpacking {}", fetched.asset.name));
    let dest = crate::store::app_dir(local_root, settings, port_id);
    let app = resolve_port_path(local_root, settings, port_id, &recipe.run.exe)
        .ok_or("This port's recipe names no app.")?;
    let replaced: Vec<String> = recipe
        .extra
        .get("macReplaces")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    let mut keeper = log.keeper.take();
    let placed = crate::mac::place(
        &fetched.file,
        &dest,
        &app,
        &replaced,
        |old| match &mut keeper {
            Some(keeper) => keeper.set_aside(old),
            None if std::fs::symlink_metadata(old).is_ok() => remove_path(old),
            None => Ok(()),
        },
    );
    log.keeper = keeper;
    placed?;
    log.line("Press Play to open it. The first time, it asks for your game folder and finishes its own setup.");
    Ok(InstallOutcome {
        installed_ref: Some(fetched.asset.tag.clone()),
        ref_kind: "release".to_owned(),
        exe: Some(app.to_string_lossy().into_owned()),
        work_dir: Some(dest.to_string_lossy().into_owned()),
        snapshot: json!([]),
        release: InstallRelease {
            tag: fetched.asset.tag,
            notes: fetched.asset.notes,
            url: fetched.asset.html_url,
        },
    })
}

#[cfg(not(target_os = "macos"))]
fn install_mac_port(
    _local_root: &Path,
    _settings: &Settings,
    _port_id: &str,
    _recipe: &Recipe,
    _log: &mut InstallLog<'_>,
) -> Result<InstallOutcome, String> {
    Err("This port runs on Macs only.".to_owned())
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
        crate::store::port_path(local_root, settings, port_id, &path)
    })
}

/// True when the game itself is in this folder.
pub(crate) fn holds_game(folder: &Path) -> bool {
    KNOWN_GAME_EXES
        .iter()
        .any(|name| folder.join(name).is_file())
}

/// The game files a port runs with. The player's own copy of a port uses the real ones.
fn play_game_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    match crate::store::own_copy(settings, id) {
        Some(own) if holds_game(&own.folder) => own.folder,
        Some(_) => settings
            .game_folder()
            .map(|folder| PathBuf::from(crate::store::expand_env(folder).trim()))
            .unwrap_or_default(),
        None => crate::store::game_dir(local_root, settings, id),
    }
}

/// What `state.json` names as the program of the player's own copy. A port that is started by a
/// helper file of its recipe gets that file.
pub(crate) fn own_copy_program(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    own: &crate::store::OwnCopy,
) -> Value {
    if !recipe.files.is_empty() {
        let app = crate::store::app_dir(local_root, settings, id);
        let game = play_game_dir(local_root, settings, id);
        write_recipe_files(&app, recipe, &game, None);
    }
    let exe = resolve_port_path(local_root, settings, id, &recipe.run.exe)
        .filter(|path| path.is_file())
        .unwrap_or_else(|| own.program.clone());
    json!(exe.to_string_lossy())
}

fn dest_dir(local_root: &Path, settings: &Settings, port_id: &str, recipe: &Recipe) -> PathBuf {
    if recipe.source.dest.trim().eq_ignore_ascii_case("game") {
        crate::store::game_dir(local_root, settings, port_id)
    } else {
        crate::store::app_dir(local_root, settings, port_id)
    }
}

struct FetchedRelease {
    asset: ReleaseAsset,
    file: PathBuf,
    file_name: String,
}

/// Downloads and verifies the archive only, so the normal install can reuse it.
fn install_url(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<String, String> {
    let newest = newest_build(settings, recipe, log)?;
    let recipe = newest.as_ref().map_or(recipe, |(recipe, _)| recipe);
    let (file, name) = fetch_url_archive(local_root, settings, port_id, recipe, log)?;
    let dest = dest_dir(local_root, settings, port_id, recipe);
    fs::create_dir_all(&dest).map_err(|error| format!("{}: {error}", dest.display()))?;

    if is_archive(&name) {
        log.unpacking();
        log.progress(None, format!("Extracting {name}"));
        unpack_port(local_root, settings, port_id, recipe, &file, &dest, log)?;
    } else {
        log.progress(None, format!("Placing {name}"));
        place_program(&file, &dest, &name, log)?;
    }
    Ok(newest.map_or_else(|| format!("board:{name}"), |(_, tag)| tag))
}

/// The newest build of a port whose recipe follows its makers' releases, and its version. While
/// their page does not answer, the build the recipe names is used.
fn newest_build(
    settings: &Settings,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<Option<(Recipe, String)>, String> {
    let newest = crate::updater::newest_build(settings, recipe);
    log.cancel.check()?;
    Ok(newest.unwrap_or_else(|error| {
        log.line(format!(
            "The newest version could not be looked up ({error}). Using the one ViceLauncher knows."
        ));
        None
    }))
}

/// A file its makers publish cut into parts (recipe `source.parts`), joined and checked.
fn download_parts(
    parts: &[&str],
    file: &Path,
    expected: Option<&str>,
    settings: &Settings,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let expected = expected
        .filter(|_| !parts.is_empty())
        .ok_or("no parts to download")?;
    let part_file = file.with_extension("part");
    let range = log.range.get();
    let step = (range.1 - range.0) / parts.len() as f64;
    let result = (|| {
        let failed = |error: std::io::Error| format!("{}: {error}", file.display());
        let mut whole = fs::File::create(file).map_err(failed)?;
        for (index, url) in parts.iter().enumerate() {
            let from = range.0 + step * index as f64;
            log.stage(from, from + step);
            log.line(format!("Part {} of {}", index + 1, parts.len()));
            log.download(url, &part_file, settings, 0)?;
            let mut part = fs::File::open(&part_file).map_err(failed)?;
            std::io::copy(&mut part, &mut whole).map_err(failed)?;
        }
        drop(whole);
        if digest_matches(file, expected) {
            Ok(())
        } else {
            Err("the joined file does not match its checksum".to_owned())
        }
    })();
    log.stage(range.0, range.1);
    let _ = fs::remove_file(&part_file);
    if result.is_err() {
        let _ = fs::remove_file(file);
    }
    result
}

/// The file behind a `file://` address, which a runner of the player's own can use.
fn local_file(address: &str) -> Option<PathBuf> {
    let path = address
        .get(..7)
        .filter(|scheme| scheme.eq_ignore_ascii_case("file://"))
        .map(|_| &address[7..])?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let code = (first == b'%')
            .then(|| std::str::from_utf8(tail.get(..2)?).ok())
            .flatten()
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        bytes.push(code.unwrap_or(first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    let path = String::from_utf8(bytes).ok()?;
    // file:///C:/packages/port.zip
    let drive = path.as_bytes().get(2) == Some(&b':');
    Some(PathBuf::from(if drive { &path[1..] } else { &path }))
}

fn fetch_url_archive(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<(PathBuf, String), String> {
    let address = recipe.source.url.trim();
    log.cancel.check()?;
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
    } else if let Some(local) = local_file(address) {
        log.progress(None, format!("Copying {name}"));
        fs::copy(&local, &file).map_err(|error| format!("{}: {error}", local.display()))?;
    } else {
        log.progress(None, format!("Downloading {name}"));
        let parts = recipe.source.extra.get("parts").and_then(Value::as_array);
        let parts: Vec<&str> = parts
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if let Err(error) = download_parts(&parts, &file, expected.as_deref(), settings, log) {
            log.cancel.check()?;
            if !parts.is_empty() {
                log.line(format!(
                    "The makers' own download did not work ({error}). Using the backup copy."
                ));
            }
            log.download(address, &file, settings, 0)?;
        }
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
    log.cancel.check()?;
    log.line(if expected.is_some() {
        "SHA-256 matches the recipe."
    } else {
        "Downloaded; the recipe carries no checksum."
    });
    log.virus_check(&file, &name, settings)?;

    Ok((file, name))
}

fn install_release(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<ReleaseInstall, String> {
    let fetched = fetch_release_archive(local_root, settings, port_id, recipe, log)?;
    let FetchedRelease {
        asset,
        file,
        file_name,
    } = fetched;
    let release = InstallRelease {
        tag: asset.tag.clone(),
        notes: asset.notes.clone(),
        url: asset.html_url.clone(),
    };
    let dest = dest_dir(local_root, settings, port_id, recipe);
    fs::create_dir_all(&dest).map_err(|error| format!("{}: {error}", dest.display()))?;

    if is_archive(&asset.name) {
        log.unpacking();
        log.progress(None, format!("Extracting {}", asset.name));
        unpack_port(local_root, settings, port_id, recipe, &file, &dest, log)?;
    } else {
        log.progress(None, format!("Placing {}", asset.name));
        // Under the name the recipe starts, also when the release names it otherwise.
        let glob = recipe.source.asset.trim();
        let plain = !glob.contains(['*', '?', '|', '[']) && glob.to_lowercase().ends_with(".exe");
        place_program(&file, &dest, if plain { glob } else { &file_name }, log)?;
    }
    Ok(ReleaseInstall {
        installed_ref: asset.tag,
        release,
    })
}

fn fetch_release_archive(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<FetchedRelease, String> {
    let fetched = fetch_release_from(local_root, settings, port_id, recipe, log);
    let Err(error) = &fetched else {
        return fetched;
    };
    let installed = get_text(
        &crate::store::load_state(local_root, settings, port_id),
        "installedRef",
    );
    // The second home can be some versions behind, so it never replaces a port that works.
    let Some(other) = second_home(recipe, error)
        .filter(|_| installed.is_none_or(|tag| tag.trim().is_empty()))
        .filter(|_| crate::mirrors::enabled(settings) && !log.cancel.is_cancelled())
    else {
        return fetched;
    };
    log.line(format!(
        "{} could not be reached ({error}). Trying the makers' second page: {}",
        recipe.repo.trim(),
        other.repo
    ));
    // Both problems count when neither page answers.
    fetch_release_from(local_root, settings, port_id, &other, log)
        .map_err(|second| format!("{error} Their second page did not work either: {second}"))
}

/// The recipe pointed at the other page its makers publish on, when the first one was out of reach.
fn second_home(recipe: &Recipe, error: &str) -> Option<Recipe> {
    let home = recipe.extra.get("secondHome")?.as_str()?.trim();
    if home.is_empty() || !crate::failure::out_of_reach(error) {
        return None;
    }
    let mut other = recipe.clone();
    other.repo = home.to_owned();
    other.extra.remove("clone");
    Some(other)
}

fn fetch_release_from(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<FetchedRelease, String> {
    log.cancel.check()?;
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
    let resolve =
        |repo: &str| resolve_release(repo, &recipe.source.asset, &tag_glob, &preferred, settings);
    let found = resolve(&recipe.repo);
    let asset = match from_copy(settings, recipe, log, &found) {
        Some(copy) => resolve(&copy.repo)?,
        None => found?,
    };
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
        // A recipe that is tied to one release can name the checksum of its file.
        .or((asset.tag
            == recipe
                .source
                .extra
                .get("tag")
                .and_then(Value::as_str)
                .unwrap_or(""))
        .then_some(recipe.source.sha256.as_str()))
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
                    "The downloaded file does not match the checksum published for this release. Nothing was installed. Try again, and do not run that file by hand."
                        .to_owned(),
                );
            }
        }
        log.line("SHA-256 matches the published digest.");
    } else {
        log.line("No published checksum for this asset; size only.");
    }
    log.virus_check(&file, &asset.name, settings)?;

    Ok(FetchedRelease {
        asset,
        file,
        file_name,
    })
}

/// Puts a downloaded package in place, keeping the files the player's mods added.
fn unpack_port(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    file: &Path,
    dest: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let kept = crate::mods_actions::stash_port_files(local_root, settings, port_id);
    let program = resolve_port_path(local_root, settings, port_id, &recipe.run.exe);
    let mut keeper = log.keeper.take();
    let mut placed = Vec::new();
    let result = replacing_program(dest, program.as_deref(), &mut keeper, |keeper| {
        placed = extract_flat(file, dest, keeper, log)?;
        Ok(())
    });
    if result.is_ok() && crate::store::own_copy(settings, port_id).is_none() {
        let port = crate::store::port_dir(local_root, settings, port_id);
        crate::previous::clear_dropped(&port, dest, &placed, program.as_deref(), &mut keeper);
    }
    log.keeper = keeper;
    crate::mods_actions::restore_port_files(local_root, settings, port_id, kept.as_deref());
    result
}

/// Runs `unpack` with the port's program set aside. A new version that renamed its program would
/// otherwise keep starting the old one, which nothing in the package replaces. A program outside
/// `dest`, the folder being filled, is not part of the package and stays as it is.
fn replacing_program(
    dest: &Path,
    program: Option<&Path>,
    keeper: &mut Option<crate::previous::Keeper>,
    unpack: impl FnOnce(&mut Option<crate::previous::Keeper>) -> Result<(), String>,
) -> Result<(), String> {
    let Some(program) = program.filter(|path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            && path.starts_with(dest)
            && path.is_file()
    }) else {
        return unpack(keeper);
    };
    let aside = program.with_extension("exe.old");
    let _ = fs::remove_file(&aside);
    fs::rename(program, &aside).map_err(|error| {
        format!(
            "{}: {error}. Close the port and try again.",
            program.display()
        )
    })?;
    let mut result = unpack(keeper);
    if result.is_err()
        && let Some(keeper) = keeper.take()
        && let Err(error) = keeper.roll_back()
    {
        result = result.map_err(|first| format!("{first} {error}"));
    }
    let renamed = result.is_ok() && find_port_executable(dest, program).is_some();
    if let Some(keeper) = keeper
        && (program.is_file() || renamed)
    {
        keeper.keep_program(&aside, program)?;
    } else if program.is_file() {
        let _ = fs::remove_file(&aside);
    } else if !renamed {
        fs::rename(&aside, program).map_err(|error| format!("{}: {error}", program.display()))?;
    }
    result
}

/// Saves an older version of the port kept in another folder, copied over once.
#[cfg(target_os = "linux")]
fn bring_old_saves(
    local_root: &Path,
    settings: &Settings,
    recipe: &Recipe,
    id: &str,
    old: &str,
    progress: &Reporter,
) {
    let folder = |recipe: Recipe| {
        let catalog = Catalog {
            recipes: vec![recipe],
            runners: Vec::new(),
        };
        crate::saves_ops::save_dir(local_root, settings, &catalog, id)
    };
    let new = folder(recipe.clone());
    let old = folder(Recipe {
        saves: old.to_owned(),
        saves_linux: String::new(),
        ..recipe.clone()
    });
    if new == old || new.is_dir() || !old.is_dir() {
        return;
    }
    match copy_newer(&old, &new) {
        Ok(()) => progress.log("Copied the saves of the older version."),
        Err(error) => progress.log(format!("The older saves were not copied: {error}")),
    }
}

/// Like [`place_single`], for the port itself: the file it replaces is kept.
fn place_program(
    file: &Path,
    dest: &Path,
    name: &str,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    if let Some(keeper) = &mut log.keeper {
        keeper.set_aside(&dest.join(name))?;
    }
    place_single(file, dest, name)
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
    let result = checkout(local_root, settings, port_id, recipe, log);
    match from_copy(settings, recipe, log, &result) {
        Some(copy) => checkout(local_root, settings, port_id, &copy, log),
        None => result,
    }
}

/// The same recipe pointed at a copy, when a fetch failed because GitHub no longer has the port.
fn from_copy<T>(
    settings: &Settings,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
    result: &Result<T, String>,
) -> Option<Recipe> {
    if result.is_ok() || log.cancel.is_cancelled() {
        return None;
    }
    let repo = crate::mirrors::find(&recipe.repo, settings)?;
    log.line(format!(
        "GitHub no longer has {}. Using the copy on GTA HUB: {repo}",
        recipe.repo.trim()
    ));
    let mut copy = recipe.clone();
    copy.repo = repo;
    copy.extra.remove("clone");
    Some(copy)
}

fn checkout(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    log.progress(None, "Checking git");
    // pkexec has no terminal for a package manager's [Y/n] prompt; ensure_linux_tools uses the
    // non-interactive install flags (apt-get install -y, dnf -y, pacman --noconfirm, zypper -n).
    #[cfg(not(target_os = "windows"))]
    ensure_linux_tools(&["git".to_owned()], log)?;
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
    let mut env = BTreeMap::new();
    env.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    // A cancelled clone leaves a .git folder without a commit; only a real checkout can be updated.
    let has_git = app.join(".git").is_dir() && run_git_head(&app).is_some();
    let branch = recipe.branch.trim().to_owned();
    let cancel = log.cancel.clone();
    // What git said about a server that is busy or out of reach, from the last command.
    let busy = std::cell::RefCell::new(None::<String>);
    let git = |argv: &[&str], log: &mut InstallLog<'_>| {
        let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        busy.take();
        run_argv_streaming_cancellable(
            "git",
            &argv,
            &app,
            &env,
            Some(cancel.as_ref()),
            &mut |line: String| {
                if server_trouble(&line) {
                    busy.replace(Some(line.trim().to_owned()));
                }
                log.line(line);
            },
        )
    };
    let no_answer = || {
        busy.borrow()
            .as_ref()
            .map(|said| format!("{NO_ANSWER} {url}. git said: {said}."))
    };

    if has_git {
        log.progress(None, "Updating source");
        // Follow the branch as it is upstream now, also after a force-push, a moved repository or
        // a changed repository link. `pull` would refuse all three for good.
        git(&["remote", "set-url", "origin", &url], log)?;
        let mut attempt = 1;
        loop {
            let code = git(
                &["fetch", "--progress", "--depth", "1", "origin", &branch],
                log,
            )?;
            if code == 0 {
                break;
            }
            let trouble = no_answer();
            if trouble.is_none() || attempt == GIT_TRIES {
                return Err(format!(
                    "{}git exited with {code}. The existing checkout was kept; Retry tries again.",
                    trouble.map(|text| format!("{text} ")).unwrap_or_default()
                ));
            }
            attempt += 1;
            wait_for_server(attempt, log)?;
        }
        let code = git(&["reset", "--hard", "-q", "FETCH_HEAD"], log)?;
        return if code == 0 {
            Ok(())
        } else {
            Err(format!(
                "git exited with {code} while updating the checkout. Retry tries again."
            ))
        };
    }

    log.progress(None, format!("Cloning {}", recipe.repo.trim()));
    clear_dir(&app)?;
    let target = app.to_string_lossy().into_owned();
    let mut attempt = 1;
    loop {
        let result = git(
            &[
                "clone",
                "--progress",
                "--depth",
                "1",
                "--branch",
                &branch,
                &url,
                &target,
            ],
            log,
        );
        if matches!(result, Ok(0)) {
            return Ok(());
        }
        if let Err(error) = clear_dir(&app) {
            log.line(format!("Could not clear the partial checkout: {error}"));
        }
        let code = result?;
        let trouble = no_answer();
        if trouble.is_none() || attempt == GIT_TRIES {
            return Err(format!(
                "{}git exited with {code}. The partial checkout was cleared; Retry starts clean.",
                trouble.map(|text| format!("{text} ")).unwrap_or_default()
            ));
        }
        attempt += 1;
        wait_for_server(attempt, log)?;
    }
}

const GIT_TRIES: u32 = 3;
/// Starts the error for a server that is busy or out of reach; `failure` looks for it.
pub(crate) const NO_ANSWER: &str = "No answer from";

/// Whether a line from git is about the server or the way to it, so a second try can help.
fn server_trouble(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    [
        "returned error: 5",
        "returned error: 429",
        "http 5",
        "could not resolve host",
        "failed to connect",
        "couldn't connect",
        "timed out",
        "connection was reset",
        "connection reset",
        "early eof",
        "unexpected disconnect",
        "remote end hung up",
    ]
    .iter()
    .any(|sign| line.contains(sign))
}

fn wait_for_server(attempt: u32, log: &mut InstallLog<'_>) -> Result<(), String> {
    let seconds = (attempt - 1) * 8;
    log.line(format!(
        "The server is busy or out of reach. Try {attempt} of {GIT_TRIES} starts in {seconds} seconds."
    ));
    for _ in 0..seconds * 10 {
        log.cancel.check()?;
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

pub(crate) fn clone_url(recipe: &Recipe) -> String {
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
    let output = vl_platform::command("git")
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
        if let Err(error) = fs::write(&target, &text) {
            warnings.push(format!("{}: {error}", target.display()));
        }
        #[cfg(unix)]
        if file.path.to_ascii_lowercase().ends_with(".sh") || text.starts_with("#!") {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = match fs::metadata(&target) {
                Ok(meta) => meta.permissions(),
                Err(_) => continue,
            };
            permissions.set_mode(permissions.mode() | 0o111);
            let _ = fs::set_permissions(&target, permissions);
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
    log.cancel.check()?;
    let game_exe = find_game_exe(game_dir).map(|path| path.to_string_lossy().into_owned());
    for warning in write_recipe_files(app, recipe, game_dir, game_exe.as_deref()) {
        log.line(warning);
    }
    log.cancel.check()?;

    fetch_prep_files(app, recipe, settings, log)?;
    for pack in runtime_packs(recipe, settings) {
        if let Err(error) = fetch_runtime_pack(app, &pack, true, settings, log) {
            // A cancelled install stops at the check below.
            log.line(format!(
                "{} could not be installed: {error} The port works without it. Runtime files, in the port's Tools, tries again.",
                pack.name
            ));
        }
    }
    log.cancel.check()?;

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
    vl_platform::command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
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
    let exe = if cfg!(windows) { "cargo.exe" } else { "cargo" };
    let local = home.join(".cargo").join("bin").join(exe);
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

/// The PATH build tools start from: this process's own plus freshly installed Git and Rust.
fn base_path() -> String {
    #[cfg(target_os = "windows")]
    if let Some(path) = vl_platform::tool_path() {
        return path;
    }
    std::env::var("PATH").unwrap_or_default()
}

/// Visual Studio's linker, which Rust's default Windows toolchain needs.
#[cfg(target_os = "windows")]
fn has_msvc_linker() -> bool {
    // Git's own usr/bin/link.exe is a different program.
    let on_path = std::env::split_paths(&base_path())
        .filter(|dir| !dir.to_string_lossy().to_ascii_lowercase().contains("git"))
        .any(|dir| dir.join("link.exe").is_file() && dir.join("cl.exe").is_file());
    if on_path {
        return true;
    }
    let Some(vswhere) = std::env::var_os("ProgramFiles(x86)")
        .map(|root| PathBuf::from(root).join("Microsoft Visual Studio/Installer/vswhere.exe"))
    else {
        return false;
    };
    vl_platform::command(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|output| {
            let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            !root.is_empty() && Path::new(&root).join("VC/Tools/MSVC").is_dir()
        })
}

/// Without Visual Studio's build tools, Rust can build with its GNU toolchain and a per-user MinGW,
/// neither of which needs administrator rights. Installs whichever is missing.
#[cfg(target_os = "windows")]
fn ensure_gnu_toolchain(cargo: &str, log: &mut InstallLog<'_>) -> Result<(), String> {
    let cancel = log.cancel.clone();
    let run = |program: &str, args: &[&str], log: &mut InstallLog<'_>| {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        run_argv_streaming_cancellable(
            program,
            &args,
            &std::env::temp_dir(),
            &BTreeMap::new(),
            Some(cancel.as_ref()),
            |line| log.line(line),
        )
    };
    if find_mingw_gcc().is_none() {
        log.next(0.1);
        log.progress(None, "Installing a compiler for this PC");
        log.line("No C++ build tools and no MinGW found. Installing a portable MinGW (per user)…");
        let result = run(
            "winget",
            &[
                "install",
                "--id",
                "BrechtSanders.WinLibs.POSIX.UCRT",
                "-e",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ],
            log,
        );
        log.cancel.check()?;
        if let Err(error) = result {
            log.line(format!("winget failed: {error}"));
        }
    }
    if !command_succeeds(cargo, &["+stable-x86_64-pc-windows-gnu", "--version"]) {
        log.next(0.1);
        log.progress(None, "Installing Rust's GNU toolchain");
        let result = run(
            "rustup",
            &[
                "toolchain",
                "install",
                "stable-x86_64-pc-windows-gnu",
                "--profile",
                "minimal",
            ],
            log,
        );
        log.cancel.check()?;
        if let Err(error) = result {
            log.line(format!("rustup failed: {error}"));
        }
    }
    if find_mingw_gcc().is_some()
        && command_succeeds(cargo, &["+stable-x86_64-pc-windows-gnu", "--version"])
    {
        Ok(())
    } else {
        Err("This port is built on your PC and needs a C++ linker. Install \"Desktop development with C++\" from the Visual Studio Build Tools, then press Retry install.".to_owned())
    }
}

/// Rust flags for the GNU Windows link: MinGW needs libuuid for the Windows SDK's IID_* symbols.
fn gnu_rustflags(existing: Option<&str>) -> String {
    let existing = existing.unwrap_or("").trim();
    if existing
        .split_whitespace()
        .any(|part| part == "link-arg=-luuid")
    {
        existing.to_owned()
    } else if existing.is_empty() {
        "-C link-arg=-luuid".to_owned()
    } else {
        format!("{existing} -C link-arg=-luuid")
    }
}

fn prep_build_env(
    kind: &str,
    app: &Path,
    msvc: bool,
    log: &mut InstallLog<'_>,
) -> Result<(BTreeMap<String, String>, bool), String> {
    #[cfg(not(target_os = "windows"))]
    let _ = msvc;
    let mut env = BTreeMap::new();
    let cargo = find_cargo();
    #[cfg(target_os = "windows")]
    {
        let Some(cargo) = cargo.as_deref() else {
            return Ok((env, false));
        };
        if msvc && has_msvc_linker() {
            return Ok((env, false));
        }
        ensure_gnu_toolchain(cargo, log)?;
    }
    let gcc = find_mingw_gcc();
    let gnu_ready = cargo.as_deref().is_some_and(|cargo| {
        command_succeeds(cargo, &["+stable-x86_64-pc-windows-gnu", "--version"])
    });
    if let (Some(gcc), true) = (gcc, gnu_ready)
        && let Some(mingw_bin) = gcc.parent()
    {
        let old_path = base_path();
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
        // MinGW's C++ links need IID_IUnknown and friends from libuuid; MSVC links uuid.lib
        // automatically. Without it a port whose C++ shim compares IIDs fails to link.
        env.insert(
            "RUSTFLAGS".to_owned(),
            gnu_rustflags(std::env::var("RUSTFLAGS").ok().as_deref()),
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
        return Ok((env, true));
    }
    Ok((env, false))
}

#[cfg(not(target_os = "windows"))]
fn linux_which(name: &str) -> Option<PathBuf> {
    which_in_tool_path(name).or_else(|| {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .find(|candidate| candidate.is_file())
        })
    })
}

#[cfg(not(target_os = "windows"))]
fn is_windows_target(app: &Path, run_exe: &str) -> bool {
    if run_exe.trim().to_ascii_lowercase().ends_with(".exe") {
        return true;
    }
    fn walk(dir: &Path, depth: usize) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if path.is_dir() {
                if matches!(name.as_str(), "target" | ".git" | "node_modules") {
                    continue;
                }
                if depth < 2 && walk(&path, depth + 1) {
                    return true;
                }
            } else if name == "cargo.toml"
                && let Ok(text) = fs::read_to_string(&path)
            {
                for line in text.lines() {
                    let trimmed = line.trim_start();
                    if ["windows =", "windows-sys =", "winapi ="]
                        .iter()
                        .any(|prefix| trimmed.starts_with(prefix))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
    walk(app, 0)
}

#[cfg(not(target_os = "windows"))]
fn ensure_linux_mingw(log: &mut InstallLog<'_>) -> Result<PathBuf, String> {
    if let Some(found) = linux_which("x86_64-w64-mingw32-gcc") {
        return Ok(found);
    }
    let family = linux_family();
    let package = linux_tool_package("x86_64-w64-mingw32-gcc", family)
        .unwrap_or("mingw64-gcc")
        .to_owned();
    if !linux_immutable() && which_in_tool_path("pkexec").is_some() {
        if let Err(error) = ensure_linux_tools(&["x86_64-w64-mingw32-gcc".to_owned()], log) {
            log.line(format!(
                "Could not install the GCC MinGW linker automatically: {error}"
            ));
        }
        if let Some(found) = linux_which("x86_64-w64-mingw32-gcc") {
            return Ok(found);
        }
    }
    if linux_immutable() {
        return Err(format!(
            "This system is an immutable image, so a GCC MinGW has to be layered in and the machine restarted: {}. After the restart, press Retry install. The portable LLVM/MinGW this launcher can download has no libgcc, which a Rust Windows build needs.",
            immutable_install_hint(&[package])
        ));
    }
    Err(format!(
        "A GCC MinGW (x86_64-w64-mingw32-gcc) with libgcc is missing. Install the GCC MinGW with: {}. Then press Retry install.",
        linux_install_hint(family, &[package])
    ))
}

/// The environment for `cargo build --target x86_64-pc-windows-gnu` with the MinGW linker.
#[cfg(not(target_os = "windows"))]
fn prepare_windows_target_linux(
    app: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(String, BTreeMap<String, String>), String> {
    let gcc = ensure_linux_mingw(log)?;
    let rustup = linux_which("rustup");
    let mut toolchain_name: Option<String> = None;
    let mut cargo = find_cargo().unwrap_or_else(|| "cargo".to_owned());
    if let Some(rustup) = &rustup {
        let active = || -> Option<String> {
            vl_platform::command(rustup)
                .args(["show", "active-toolchain"])
                .current_dir(app)
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| {
                    String::from_utf8_lossy(&output.stdout)
                        .split_whitespace()
                        .next()
                        .map(str::to_owned)
                })
        };
        let mut name = active();
        if name.is_none() {
            log.line("Resolving the Rust toolchain this port pins.");
            let _ = vl_platform::command(rustup)
                .arg("show")
                .current_dir(app)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            name = active();
        }
        toolchain_name = name;
        if let Ok(output) = vl_platform::command(rustup)
            .args(["which", "cargo"])
            .current_dir(app)
            .output()
            && output.status.success()
        {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if Path::new(&path).is_file() {
                cargo = path;
            }
        }
        let mut list_args = vec!["target", "list", "--installed"];
        if let Some(tc) = &toolchain_name {
            list_args.push("--toolchain");
            list_args.push(tc);
        }
        let installed = vl_platform::command(rustup)
            .args(&list_args)
            .current_dir(app)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        if !installed
            .lines()
            .any(|line| line.trim() == "x86_64-pc-windows-gnu")
        {
            log.line(format!(
                "Adding Rust's x86_64-pc-windows-gnu target{} (once).",
                toolchain_name
                    .as_deref()
                    .map(|name| format!(" to {name}"))
                    .unwrap_or_default()
            ));
            let mut add_args = vec!["target", "add"];
            if let Some(tc) = &toolchain_name {
                add_args.push("--toolchain");
                add_args.push(tc);
            }
            add_args.push("x86_64-pc-windows-gnu");
            let add_args: Vec<String> = add_args.into_iter().map(str::to_owned).collect();
            let cancel = log.cancel.clone();
            let code = run_argv_streaming_cancellable(
                &rustup.to_string_lossy(),
                &add_args,
                app,
                &BTreeMap::new(),
                Some(cancel.as_ref()),
                |line| log.line(line),
            )?;
            if code != 0 {
                return Err(format!(
                    "rustup target add x86_64-pc-windows-gnu exited with {code}. A proxy, an offline machine or a full disk is the usual cause; run that command by hand in the port's folder to see why, then press Retry install."
                ));
            }
        }
    }
    let cargo_dir = Path::new(&cargo)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let rustc = ["rustc", "rustc.exe"]
        .iter()
        .map(|name| cargo_dir.join(name))
        .find(|candidate| candidate.is_file())
        .map(|candidate| candidate.to_string_lossy().into_owned());
    let Some(rustc) = rustc else {
        return Err(
            "Could not find rustc next to the cargo that will build this port, so the two could come from different toolchains. Install Rust with rustup (`rustup default stable`) and retry; a distribution Rust package does not provide what a Windows build needs."
                .to_owned(),
        );
    };
    let target_libdir = vl_platform::command(&rustc)
        .args([
            "--print",
            "target-libdir",
            "--target",
            "x86_64-pc-windows-gnu",
        ])
        .current_dir(app)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default();
    if target_libdir.is_empty() || !Path::new(&target_libdir).is_dir() {
        let hint = if rustup.is_none() {
            "Rust here has no rustup, so nothing can add it: install rustup first (the `rustup` package, then `rustup default stable`). "
        } else {
            ""
        };
        let where_ = toolchain_name
            .as_deref()
            .map(|name| format!(" (the port uses {name})"))
            .unwrap_or_default();
        return Err(format!(
            "This port is a Windows program, so it is cross-compiled and needs Rust's x86_64-pc-windows-gnu standard library, which this Rust does not have{where_}. {hint}In the port's folder run `rustup target add{} x86_64-pc-windows-gnu` and press Retry install. Ports that ship a release .exe need no Rust at all.",
            toolchain_name
                .as_deref()
                .map(|name| format!(" --toolchain {name}"))
                .unwrap_or_default()
        ));
    }
    let toolchain_bin = Path::new(&rustc)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let mingw_bin = gcc.parent().map(Path::to_path_buf).unwrap_or_default();
    let old_path = crate::proton::tool_path(None);
    let parts: Vec<PathBuf> = [toolchain_bin, PathBuf::from(&old_path), mingw_bin]
        .into_iter()
        .filter(|part| !part.as_os_str().is_empty())
        .collect();
    let build_path = std::env::join_paths(&parts)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or(old_path);
    let mut env = BTreeMap::new();
    env.insert("PATH".to_owned(), build_path);
    env.insert("RUSTC".to_owned(), rustc);
    let gcc_text = gcc.to_string_lossy().into_owned();
    env.insert(
        "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER".to_owned(),
        gcc_text.clone(),
    );
    env.insert("CC_x86_64_pc_windows_gnu".to_owned(), gcc_text.clone());
    env.insert(
        "CXX_x86_64_pc_windows_gnu".to_owned(),
        gcc_text.replace("-gcc", "-g++"),
    );
    env.insert(
        "AR_x86_64_pc_windows_gnu".to_owned(),
        gcc_text.replace("-gcc", "-ar"),
    );
    env.insert(
        "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS".to_owned(),
        gnu_rustflags(None),
    );
    if let Some(tc) = &toolchain_name {
        env.insert("RUSTUP_TOOLCHAIN".to_owned(), tc.clone());
    }
    log.line(format!(
        "Cross-compiling for x86_64-pc-windows-gnu with {}.",
        gcc.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mingw gcc".to_owned())
    ));
    Ok((cargo, env))
}

#[cfg(not(target_os = "windows"))]
fn publish_windows_build(
    target_root: &Path,
    dest: &Path,
    log: &mut InstallLog<'_>,
) -> Result<usize, String> {
    let built = target_root.join("x86_64-pc-windows-gnu").join("release");
    fs::create_dir_all(dest).map_err(|error| format!("{}: {error}", dest.display()))?;
    let mut copied = 0usize;
    if let Ok(entries) = fs::read_dir(&built) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if extension != "exe" && extension != "dll" {
                continue;
            }
            let Some(name) = path.file_name() else {
                continue;
            };
            let target = dest.join(name);
            if fs::symlink_metadata(&target).is_ok() {
                let _ = fs::remove_file(&target);
            }
            if fs::copy(&path, &target).is_ok() {
                copied += 1;
            }
        }
    }
    if copied > 0 {
        log.line(format!(
            "Installed {copied} Windows binar{} into {}.",
            if copied == 1 { "y" } else { "ies" },
            dest.display()
        ));
    }
    Ok(copied)
}

/// Whether a build script of this source reads `DXC`, so it compiles shaders while building.
/// Left alone, such a script takes whatever the newest Windows SDK has, however old that is.
fn build_names_dxc(dir: &Path, depth: usize) -> bool {
    if fs::read_to_string(dir.join("build.rs")).is_ok_and(|text| text.contains("\"DXC\"")) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && name != "target"
            && !name.starts_with('.')
            && build_names_dxc(&entry.path(), depth - 1)
    })
}

/// A shader compiler that is new enough, fetched on Windows when this PC has none. Only a recipe
/// that `requires` it stops here without one; other builds may still have a way of their own.
fn shader_compiler(requires: bool, log: &mut InstallLog<'_>) -> Result<Option<PathBuf>, String> {
    let mut found = crate::deps::find_dxc();
    if found.is_none() {
        log.line("No recent enough DirectX Shader Compiler here, so the launcher gets one.");
        match crate::deps::install("dxc", log.progress) {
            Ok(done) => log.line(done),
            Err(error) => log.line(format!("Could not get it: {error}")),
        }
        log.cancel.check()?;
        found = crate::deps::find_dxc();
    }
    if found.is_none() {
        let missing = "This port's build needs a recent DirectX Shader Compiler (dxc), and none could be found. Install it from Settings, or set DXC to its path.";
        if requires {
            return Err(missing.to_owned());
        }
        log.line(missing);
    }
    Ok(found)
}

fn prep_cargo(
    settings: &Settings,
    recipe: &Recipe,
    app: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    log.cancel.check()?;
    log.next(0.1);
    log.progress(None, "Checking Rust");
    #[allow(unused_mut)]
    let Some(mut cargo) = find_cargo() else {
        return Err(
            "Rust is not installed. Install it from https://rustup.rs, then press Retry install."
                .to_owned(),
        );
    };
    let (mut env, _gnu) = prep_build_env("cargo", app, true, log)?;
    #[cfg(not(target_os = "windows"))]
    {
        let path = crate::proton::tool_path(None);
        if !path.is_empty() {
            env.insert("PATH".to_owned(), path);
        }
    }
    if !command_succeeds(&cargo, &["--version"]) {
        return Err(
            "Rust's cargo could not be started. Install Rust from https://rustup.rs, then press Retry install."
                .to_owned(),
        );
    }
    #[cfg(not(target_os = "windows"))]
    let windows_build = {
        let has_setup = app.join("setup.sh").is_file() || app.join("Setup.sh").is_file();
        let windows = !has_setup && is_windows_target(app, &recipe.run.exe);
        if windows {
            let (win_cargo, win_env) = prepare_windows_target_linux(app, log)?;
            cargo = win_cargo;
            env.extend(win_env);
        }
        windows
    };
    let dxc = if recipe.prep.dxc || build_names_dxc(app, 4) {
        log.progress(None, "Checking the DirectX Shader Compiler");
        shader_compiler(recipe.prep.dxc, log)?
    } else {
        None
    };
    if let Some(dxc) = dxc {
        log.line(format!("Shader compiler: {}", dxc.display()));
        env.insert("DXC".to_owned(), dxc.to_string_lossy().into_owned());
        if let Some(dir) = dxc.parent() {
            let old_path = env.get("PATH").cloned().unwrap_or_else(base_path);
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
    #[allow(unused_mut)]
    let mut argv = cargo_build_argv(&recipe.prep.args, jobs);
    #[cfg(not(target_os = "windows"))]
    if windows_build {
        argv.push("--target".to_owned());
        argv.push("x86_64-pc-windows-gnu".to_owned());
    }
    log.next(1.0);
    log.progress(None, "Building with cargo");
    log.line(format!("cargo {}", argv.join(" ")));
    let build = |env: &BTreeMap<String, String>, log: &mut InstallLog<'_>| {
        let mut why = BuildError::default();
        let cancel = log.cancel.clone();
        run_argv_streaming_cancellable(&cargo, &argv, app, env, Some(cancel.as_ref()), |line| {
            why.read(&line);
            let short: String = line.chars().take(90).collect();
            if !short.trim().is_empty() && step_of(&line).is_none() {
                log.progress(None, short);
            }
            log.line(line);
        })
        .map(|code| (code, why))
    };
    #[allow(unused_mut)]
    let (mut code, mut why) = build(&env, log)?;
    // Visual Studio is there, but Rust cannot use its linker.
    #[cfg(target_os = "windows")]
    if code != 0 && why.needs_other_linker() {
        log.line(
            "Visual Studio's linker does not work here. Building with the GNU toolchain instead.",
        );
        let (gnu, _) = prep_build_env("cargo", app, false, log)?;
        for (key, value) in gnu {
            // The shader compiler's folder stays on the path.
            let value = match env.get("PATH") {
                Some(path) if key == "PATH" => format!("{value};{path}"),
                _ => value,
            };
            env.insert(key, value);
        }
        (code, why) = build(&env, log)?;
    }
    if code != 0 {
        return Err(why.message(code));
    }
    #[cfg(not(target_os = "windows"))]
    if windows_build {
        publish_windows_build(
            &app.join("target"),
            &app.join("target").join("release"),
            log,
        )?;
    }
    Ok(())
}

fn prep_setup_cmd(
    recipe: &Recipe,
    app: &Path,
    game_dir: &Path,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    log.cancel.check()?;
    #[cfg(target_os = "windows")]
    {
        let setup = app.join("Setup.cmd");
        if !setup.is_file() {
            return Err("Setup.cmd is missing from the source.".to_owned());
        }
        let (env, _gnu) = prep_build_env("setup-cmd", app, true, log)?;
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
        log.next(1.0);
        log.progress(None, "Running Setup.cmd");
        log.line(if args.trim().is_empty() {
            "Setup.cmd".to_owned()
        } else {
            format!("Setup.cmd {args}")
        });
        let command_line = format!("/c \"Setup.cmd {args} < NUL\"");
        let cancel = log.cancel.clone();
        let code = run_argv_streaming_raw_cancellable(
            "cmd.exe",
            &command_line,
            app,
            &env,
            Some(cancel.as_ref()),
            |line| {
                log.line(line);
            },
        )?;
        if code != 0 {
            return Err(format!("Setup.cmd exited with {code}. See the log."));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let game_exe = find_game_exe(game_dir)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let port_dir = app.parent().unwrap_or(app).to_path_buf();
        let setup_sh = [app.join("setup.sh"), app.join("Setup.sh")]
            .into_iter()
            .find(|path| path.is_file());
        if let Some(setup_sh) = setup_sh {
            ensure_linux_setup_tools(recipe, log)?;
            let mut env = BTreeMap::new();
            let path = crate::proton::tool_path(None);
            if !path.is_empty() {
                env.insert("PATH".to_owned(), path);
            }
            let args: Vec<String> = split_command_line(&recipe.prep.args)
                .into_iter()
                .map(|token| {
                    token
                        .replace("{game}", &game_dir.to_string_lossy())
                        .replace("{gameExe}", &game_exe)
                        .replace("{port}", &port_dir.to_string_lossy())
                })
                .collect();
            let mut argv = vec![setup_sh.to_string_lossy().into_owned()];
            argv.extend(args.iter().cloned());
            log.next(1.0);
            log.progress(None, "Running setup.sh");
            log.line(if args.is_empty() {
                "setup.sh".to_owned()
            } else {
                format!("setup.sh {}", args.join(" "))
            });
            let mut seen: Vec<String> = Vec::new();
            let cancel = log.cancel.clone();
            let mut code = run_argv_streaming_cancellable(
                "bash",
                &argv,
                app,
                &env,
                Some(cancel.as_ref()),
                |line| {
                    seen.push(line.clone());
                    log.line(line);
                },
            )?;
            if code != 0
                && seen
                    .iter()
                    .any(|line| line.contains("has changes the patch does not"))
            {
                log.line(
                    "The fetched sources in deps/ carry changes from an earlier attempt; fetching them again cleanly.",
                );
                let deps = app.join("deps");
                if deps.exists() {
                    let _ = remove_tree(&deps);
                }
                seen.clear();
                code = run_argv_streaming_cancellable(
                    "bash",
                    &argv,
                    app,
                    &env,
                    Some(cancel.as_ref()),
                    |line| {
                        seen.push(line.clone());
                        log.line(line);
                    },
                )?;
            }
            if code != 0 {
                return Err(format!("setup.sh exited with {code}. See the log."));
            }
            return Ok(());
        }

        if !app.join("Cargo.toml").is_file() {
            return Err("Setup.cmd is Windows-only and this source has no setup.sh or Cargo.toml to build from on Linux.".to_owned());
        }
        log.progress(None, "Checking Rust");
        let Some(mut cargo) = find_cargo() else {
            return Err(
                "Rust is not installed. Install it from https://rustup.rs, then press Retry install."
                    .to_owned(),
            );
        };
        let mut env = BTreeMap::new();
        let path = crate::proton::tool_path(None);
        if !path.is_empty() {
            env.insert("PATH".to_owned(), path);
        }
        let windows_build = is_windows_target(app, &recipe.run.exe);
        if windows_build {
            let (win_cargo, win_env) = prepare_windows_target_linux(app, log)?;
            cargo = win_cargo;
            env.extend(win_env);
        }
        env.insert(
            "CARGO_TARGET_DIR".to_owned(),
            app.join("target").to_string_lossy().into_owned(),
        );
        log.next(1.0);
        log.progress(None, "Building the runtime with cargo");
        let attempts: [&[&str]; 3] = [
            &[
                "build",
                "--locked",
                "--release",
                "-p",
                "victory",
                "--features",
                "diagnostics",
                "--bins",
            ],
            &["build", "--locked", "--release", "-p", "victory", "--bins"],
            &["build", "--release", "--bins"],
        ];
        let mut why = BuildError::default();
        let mut last_code = 1;
        for (index, attempt) in attempts.iter().enumerate() {
            let mut argv: Vec<String> = attempt.iter().map(|part| (*part).to_owned()).collect();
            if windows_build {
                argv.push("--target".to_owned());
                argv.push("x86_64-pc-windows-gnu".to_owned());
            }
            log.line(format!("cargo {}", argv.join(" ")));
            let cancel = log.cancel.clone();
            why = BuildError::default();
            last_code = run_argv_streaming_cancellable(
                &cargo,
                &argv,
                app,
                &env,
                Some(cancel.as_ref()),
                |line| {
                    why.read(&line);
                    let short: String = line.chars().take(90).collect();
                    if !short.trim().is_empty() && step_of(&line).is_none() {
                        log.progress(None, short);
                    }
                    log.line(line);
                },
            )?;
            if last_code == 0 {
                break;
            }
            if index + 1 < attempts.len() {
                log.line("That build profile failed; trying a simpler one.");
            }
        }
        if last_code != 0 {
            return Err(why.message(last_code));
        }
        let runtime = port_dir.join("runtime");
        fs::create_dir_all(&runtime).map_err(|error| format!("{}: {error}", runtime.display()))?;
        let copied = if windows_build {
            publish_windows_build(&app.join("target"), &runtime, log)?
        } else {
            let built = app.join("target").join("release");
            let mut copied = 0usize;
            if let Ok(entries) = fs::read_dir(&built) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let Ok(mut file) = File::open(&path) else {
                        continue;
                    };
                    let mut head = [0u8; 4];
                    if file.read_exact(&mut head).is_err() || head != *b"\x7fELF" {
                        continue;
                    }
                    let Some(name) = path.file_name() else {
                        continue;
                    };
                    let target = runtime.join(name);
                    if target == path || fs::copy(&path, &target).is_ok() {
                        copied += 1;
                    }
                }
            }
            copied
        };
        if copied == 0 {
            return Err("The build finished but produced no executables to install.".to_owned());
        }
        if !game_exe.is_empty() {
            let path_text = crate::proton::to_wine_path(Path::new(&game_exe));
            let _ = fs::write(runtime.join("game-path.txt"), format!("{path_text}\n"));
            log.line(format!("Game path for the runtime: {path_text}"));
        }
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
fn which_in_tool_path(name: &str) -> Option<PathBuf> {
    // Some builds ask for a header instead of a program.
    if name.ends_with(".h") {
        return Some(Path::new("/usr/include").join(name)).filter(|path| path.is_file());
    }
    let path = crate::proton::tool_path(None);
    std::env::split_paths(&path)
        .map(|folder| folder.join(name))
        .find(|candidate| candidate.is_file())
}

#[cfg(not(target_os = "windows"))]
fn linux_family() -> &'static str {
    let mut id = String::new();
    let mut like = String::new();
    if let Ok(text) = fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"').to_ascii_lowercase();
            if key == "ID" {
                id = value;
            } else if key == "ID_LIKE" {
                like = value;
            }
        }
    }
    let ids = format!("{id} {like}");
    if ["fedora", "rhel", "centos", "nobara", "bazzite"]
        .iter()
        .any(|needle| ids.contains(needle))
    {
        "fedora"
    } else if ["debian", "ubuntu", "mint", "pop"]
        .iter()
        .any(|needle| ids.contains(needle))
    {
        "debian"
    } else if ["arch", "manjaro", "endeavour", "cachyos", "steamos"]
        .iter()
        .any(|needle| ids.contains(needle))
    {
        "arch"
    } else if ["suse", "opensuse"]
        .iter()
        .any(|needle| ids.contains(needle))
    {
        "suse"
    } else {
        "other"
    }
}

#[cfg(not(target_os = "windows"))]
fn linux_immutable() -> bool {
    if Path::new("/run/ostree-booted").exists() {
        return true;
    }
    let id = fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                line.strip_prefix("ID=")
                    .map(|value| value.trim().trim_matches('"').to_ascii_lowercase())
            })
        })
        .unwrap_or_default();
    [
        "bazzite",
        "silverblue",
        "kinoite",
        "sericea",
        "onyx",
        "aurora",
        "bluefin",
        "ublue-os",
        "fedora-atomic",
        "steamos",
    ]
    .contains(&id.as_str())
}

/// Whether the launcher can ask this system's package manager for something.
#[cfg(not(target_os = "windows"))]
pub(crate) fn can_install_linux_packages() -> bool {
    matches!(linux_family(), "fedora" | "debian" | "arch" | "suse")
        && !linux_immutable()
        && which_in_tool_path("pkexec").is_some()
}

/// Git or Rust, outside of a port's install.
#[cfg(not(target_os = "windows"))]
pub(crate) fn install_linux_dep(id: &str, progress: &Reporter) -> Result<(), String> {
    let log_path = std::env::temp_dir().join("vicelauncher-setup.log");
    let mut log = InstallLog::new(progress, &log_path);
    match id {
        "git" => ensure_linux_tools(&["git".to_owned()], &mut log),
        "rust" => ensure_linux_rust(&mut log).map(|_| ()),
        crate::deps::FRAMES => ensure_linux_tools(&["mangohud".to_owned()], &mut log),
        _ => Err(format!("unknown dependency: {id}")),
    }
    .map_err(|error| error.replace(", then press Retry install", ""))
}

#[cfg(not(target_os = "windows"))]
fn linux_tool_package(tool: &str, family: &str) -> Option<&'static str> {
    let (fedora, debian, arch, suse) = match tool {
        "mangohud" => ("mangohud", "mangohud", "mangohud", "mangohud"),
        "cc" | "gcc" | "clang" => ("gcc", "gcc", "gcc", "gcc"),
        "git" => ("git", "git", "git", "git"),
        "c++" => ("gcc-c++", "g++", "gcc", "gcc-c++"),
        "rustup" => ("rustup", "rustup", "rustup", "rustup"),
        "glslangValidator" => ("glslang", "glslang-tools", "glslang", "glslang"),
        "clang-cl" => ("clang", "clang", "clang", "clang"),
        "lld-link" => ("lld", "lld", "lld", "lld"),
        "llvm-lib" => ("llvm", "llvm", "llvm", "llvm"),
        "x86_64-w64-mingw32-gcc" => (
            "mingw64-gcc",
            "gcc-mingw-w64-x86-64",
            "mingw-w64-gcc",
            "cross-x86_64-w64-mingw32-gcc",
        ),
        "x86_64-w64-mingw32-g++" => (
            "mingw64-gcc-c++",
            "g++-mingw-w64-x86-64",
            "mingw-w64-gcc",
            "cross-x86_64-w64-mingw32-gcc-c++",
        ),
        "pkg-config" => (
            "pkgconf-pkg-config",
            "pkg-config",
            "pkgconf",
            "pkgconf-pkg-config",
        ),
        "ninja" => ("ninja-build", "ninja-build", "ninja", "ninja"),
        "make" => ("make", "make", "make", "make"),
        "cmake" => ("cmake", "cmake", "cmake", "cmake"),
        "vulkan/vulkan.h" => (
            "vulkan-headers",
            "libvulkan-dev",
            "vulkan-headers",
            "vulkan-headers",
        ),
        "gelf.h" => (
            "elfutils-libelf-devel",
            "libelf-dev",
            "libelf",
            "libelf-devel",
        ),
        "flex" => ("flex", "flex", "flex", "flex"),
        "bison" => ("bison", "bison", "bison", "bison"),
        "python3" => ("python3", "python3", "python", "python3"),
        "widl" => (
            "wine-devel",
            "mingw-w64-tools",
            "mingw-w64-tools",
            "mingw64-tools",
        ),
        "wine" => ("wine", "wine", "wine", "wine"),
        "bsdtar" => ("bsdtar", "libarchive-tools", "libarchive", "bsdtar"),
        "cabextract" => ("cabextract", "cabextract", "cabextract", "cabextract"),
        _ => return None,
    };
    Some(match family {
        "fedora" => fedora,
        "debian" => debian,
        "arch" => arch,
        "suse" => suse,
        _ => return None,
    })
}

#[cfg(not(target_os = "windows"))]
fn linux_recipe_list(recipe: &Recipe, key: &str) -> Vec<String> {
    recipe
        .extra
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|tool| tool.trim().to_owned())
                .filter(|tool| !tool.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// What a port's setup needs on this PC. `setupExtras` came with 3.1.0: launchers before it do not
/// know those names and would refuse to install.
#[cfg(not(target_os = "windows"))]
fn setup_tools(recipe: &Recipe) -> Vec<String> {
    let mut tools = linux_recipe_list(recipe, "setupTools");
    tools.extend(linux_recipe_list(recipe, "setupExtras"));
    tools
}

#[cfg(not(target_os = "windows"))]
fn linux_pkgconfig_cmd() -> Option<String> {
    which_in_tool_path("pkg-config")
        .or_else(|| which_in_tool_path("pkgconf"))
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(not(target_os = "windows"))]
fn linux_pkg_package(module: &str, family: &str) -> Option<&'static str> {
    let (fedora, debian, arch, suse) = match module {
        "libdrm" | "libdrm_amdgpu" => ("libdrm-devel", "libdrm-dev", "libdrm", "libdrm-devel"),
        "xcb" | "xcb-randr" => ("libxcb-devel", "libxcb1-dev", "libxcb", "libxcb-devel"),
        "xcb-dri3" => ("libxcb-devel", "libxcb-dri3-dev", "libxcb", "libxcb-devel"),
        "xcb-present" => (
            "libxcb-devel",
            "libxcb-present-dev",
            "libxcb",
            "libxcb-devel",
        ),
        "xcb-shm" => ("libxcb-devel", "libxcb-shm0-dev", "libxcb", "libxcb-devel"),
        "xcb-sync" => ("libxcb-devel", "libxcb-sync-dev", "libxcb", "libxcb-devel"),
        "xcb-xfixes" => (
            "libxcb-devel",
            "libxcb-xfixes0-dev",
            "libxcb",
            "libxcb-devel",
        ),
        "x11-xcb" => ("libX11-devel", "libx11-xcb-dev", "libx11", "libX11-devel"),
        "xshmfence" => (
            "libxshmfence-devel",
            "libxshmfence-dev",
            "libxshmfence",
            "libxshmfence-devel",
        ),
        "xrandr" => (
            "libXrandr-devel",
            "libxrandr-dev",
            "libxrandr",
            "libXrandr-devel",
        ),
        "wayland-client" | "wayland-server" => (
            "wayland-devel",
            "libwayland-dev",
            "wayland",
            "wayland-devel",
        ),
        "wayland-protocols" => (
            "wayland-protocols-devel",
            "wayland-protocols",
            "wayland-protocols",
            "wayland-protocols-devel",
        ),
        _ => return None,
    };
    Some(match family {
        "fedora" => fedora,
        "debian" => debian,
        "arch" => arch,
        "suse" => suse,
        _ => return None,
    })
}

#[cfg(not(target_os = "windows"))]
fn linux_pkgconfig_provider(family: &str) -> Option<&'static str> {
    match family {
        "fedora" => Some("pkgconf-pkg-config"),
        "debian" => Some("pkg-config"),
        "arch" => Some("pkgconf"),
        "suse" => Some("pkgconf"),
        _ => None,
    }
}

#[cfg(not(target_os = "windows"))]
fn linux_install_hint(family: &str, packages: &[String]) -> String {
    let joined = packages.join(" ");
    match family {
        "fedora" => format!("sudo dnf install -y {joined}"),
        "debian" => format!("sudo apt-get install -y {joined}"),
        "arch" => format!("sudo pacman -S --noconfirm {joined}"),
        "suse" => format!("sudo zypper --non-interactive install {joined}"),
        _ => format!("your package manager's install for {joined}"),
    }
}

/// SteamOS ships its libraries without the files a build needs, also those of the libraries these
/// ones build on. Installing a package again brings them back.
#[cfg(any(not(target_os = "windows"), test))]
fn steamos_packages(packages: &[String], has_headers: bool) -> Vec<String> {
    let mut all = packages.to_vec();
    let has = |start: &str| packages.iter().any(|name| name.starts_with(start));
    let mut add = |names: &[&str]| all.extend(names.iter().map(|name| (*name).to_owned()));
    if has("libx") {
        add(&["xorgproto", "libxau", "libxdmcp", "libxext", "libxrender"]);
    }
    if has("wayland") {
        add(&["libffi"]);
    }
    if !has_headers {
        add(&["glibc", "linux-api-headers"]);
    }
    let mut seen = HashSet::new();
    all.retain(|name| seen.insert(name.clone()));
    all
}

#[cfg(not(target_os = "windows"))]
fn immutable_install_hint(packages: &[String]) -> String {
    let mut id = String::new();
    let mut like = String::new();
    let mut variant = String::new();
    if let Ok(text) = fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"').to_ascii_lowercase();
            match key {
                "ID" => id = value,
                "ID_LIKE" => like = value,
                "VARIANT_ID" => variant = value,
                _ => {}
            }
        }
    }
    let ident = format!("{id} {like} {variant}");
    let joined = packages.join(" ");
    if ident.contains("steamos") {
        let joined =
            steamos_packages(packages, Path::new("/usr/include/stdio.h").is_file()).join(" ");
        format!(
            "sudo steamos-readonly disable && sudo pacman-key --init && sudo pacman-key --populate && sudo pacman -S --noconfirm {joined} && sudo steamos-readonly enable"
        )
    } else if ident.contains("fedora") || ident.contains("bazzite") || ident.contains("bluefin") {
        format!("sudo rpm-ostree install {joined}")
    } else {
        format!("the image's own layering command for {joined}")
    }
}

#[cfg(not(target_os = "windows"))]
fn immutable_setup_error(tools: &[String], modules: &[String]) -> Option<String> {
    if !linux_immutable() {
        return None;
    }
    let family = linux_family();
    let mut packages = std::collections::BTreeSet::new();
    for tool in tools {
        if tool == "rustup" || tool == "cargo-xwin" {
            continue;
        }
        if which_in_tool_path(tool).is_some() {
            continue;
        }
        if matches!(tool.as_str(), "cc" | "gcc" | "clang") {
            packages.insert("gcc".to_owned());
            continue;
        }
        if let Some(package) = linux_tool_package(tool, family) {
            packages.insert(package.to_owned());
        }
    }
    let cmd = linux_pkgconfig_cmd();
    for module in modules {
        if cmd
            .as_deref()
            .is_some_and(|command| command_succeeds(command, &["--exists", module]))
        {
            continue;
        }
        if cmd.is_none()
            && let Some(provider) = linux_pkgconfig_provider(family)
        {
            packages.insert(provider.to_owned());
        }
        if let Some(package) = linux_pkg_package(module, family) {
            packages.insert(package.to_owned());
        }
    }
    if packages.is_empty() {
        return None;
    }
    let packages: Vec<String> = packages.into_iter().collect();
    Some(format!(
        "This system is an immutable image, so the packages have to be layered into it and the machine restarted. Run: {} then reboot, and press Retry install.",
        immutable_install_hint(&packages)
    ))
}

#[cfg(not(target_os = "windows"))]
fn pkexec_install_packages(
    family: &str,
    packages: &[String],
    log: &mut InstallLog<'_>,
) -> Result<i32, String> {
    let manager = match family {
        "fedora" => "dnf",
        "debian" => "apt-get",
        "arch" => "pacman",
        "suse" => "zypper",
        _ => return Err("unknown package manager".to_owned()),
    };
    let mut args: Vec<String> = match family {
        "arch" => vec!["-S".to_owned(), "--noconfirm".to_owned()],
        "suse" => vec!["--non-interactive".to_owned(), "install".to_owned()],
        _ => vec!["install".to_owned(), "-y".to_owned()],
    };
    args.extend(packages.iter().cloned());
    let mut pkexec_argv = vec![manager.to_owned()];
    pkexec_argv.extend(args);
    let mut env = BTreeMap::new();
    let path = crate::proton::tool_path(None);
    if !path.is_empty() {
        env.insert("PATH".to_owned(), path);
    }
    let home = crate::proton::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let cancel = log.cancel.clone();
    run_argv_streaming_cancellable(
        "pkexec",
        &pkexec_argv,
        &home,
        &env,
        Some(cancel.as_ref()),
        |line| log.line(line),
    )
}

#[cfg(not(target_os = "windows"))]
fn ensure_linux_pkgconfig(modules: &[String], log: &mut InstallLog<'_>) -> Result<(), String> {
    if modules.is_empty() {
        return Ok(());
    }
    let cmd = linux_pkgconfig_cmd();
    let has = |module: &str| {
        cmd.as_deref()
            .is_some_and(|command| command_succeeds(command, &["--exists", module]))
    };
    let missing: Vec<String> = modules
        .iter()
        .filter(|module| !has(module))
        .cloned()
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let family = linux_family();
    let mut packages: Vec<String> = missing
        .iter()
        .filter_map(|module| linux_pkg_package(module, family).map(str::to_owned))
        .collect();
    packages.sort();
    packages.dedup();
    let provider = if cmd.is_none() {
        linux_pkgconfig_provider(family).map(str::to_owned)
    } else {
        None
    };
    if let Some(provider) = &provider
        && !packages.contains(provider)
    {
        packages.push(provider.clone());
        packages.sort();
    }
    let install_hint = linux_install_hint(family, &packages);
    if packages.is_empty() || !matches!(family, "fedora" | "debian" | "arch" | "suse") {
        return Err(format!(
            "Missing pkg-config modules: {}. Install their development packages, then press Retry install.",
            missing.join(", ")
        ));
    }
    if linux_immutable() {
        return Err(format!(
            "This system is an immutable image, so the packages have to be layered into it and the machine restarted. Run: {} then reboot, and press Retry install.",
            immutable_install_hint(&packages)
        ));
    }
    if which_in_tool_path("pkexec").is_none() {
        return Err(format!(
            "Missing pkg-config modules: {}. Install them with: {install_hint}",
            missing.join(", ")
        ));
    }
    if provider.is_some() {
        log.line("pkg-config itself is not installed, so it is added to the same install.");
    }
    log.line(format!(
        "Installing the development packages this build needs: {} (one password prompt).",
        packages.join(" ")
    ));
    let code = pkexec_install_packages(family, &packages, log)?;
    let cmd = linux_pkgconfig_cmd();
    let Some(cmd) = cmd else {
        return Err(format!(
            "pkg-config could not be installed (exit {code}). Install {} by hand, then press Retry install.",
            provider.unwrap_or_else(|| "pkg-config".to_owned())
        ));
    };
    let still: Vec<String> = missing
        .iter()
        .filter(|module| !command_succeeds(&cmd, &["--exists", module]))
        .cloned()
        .collect();
    if !still.is_empty() {
        return Err(format!(
            "Could not install the packages for {} (exit {code}; {cmd}). Install {install_hint}",
            still.join(", ")
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn ensure_linux_setup_tools(recipe: &Recipe, log: &mut InstallLog<'_>) -> Result<(), String> {
    let tools = setup_tools(recipe);
    let modules = linux_recipe_list(recipe, "setupPkgConfig");
    if let Some(error) = immutable_setup_error(&tools, &modules) {
        return Err(error);
    }
    ensure_linux_tools(&tools, log)?;
    ensure_linux_pkgconfig(&modules, log)
}

#[cfg(not(target_os = "windows"))]
fn ensure_linux_tools(tools: &[String], log: &mut InstallLog<'_>) -> Result<(), String> {
    if tools.is_empty() {
        return Ok(());
    }
    if tools.iter().any(|tool| tool == "rustup") {
        ensure_linux_rust(log)?;
    }
    let mut missing: Vec<String> = Vec::new();
    for tool in tools {
        if tool == "rustup" && find_cargo().is_some() {
            continue;
        }
        let found = if tool == "cc" {
            which_in_tool_path("cc")
                .or_else(|| which_in_tool_path("gcc"))
                .or_else(|| which_in_tool_path("clang"))
        } else {
            which_in_tool_path(tool)
        };
        if found.is_none() {
            missing.push(tool.clone());
        }
    }
    if missing.is_empty() {
        link_glslang(log);
        return Ok(());
    }
    let family = linux_family();
    let mut packages: Vec<String> = missing
        .iter()
        .filter_map(|tool| linux_tool_package(tool, family).map(str::to_owned))
        .collect();
    packages.sort();
    packages.dedup();
    if packages.is_empty() {
        return Err(format!(
            "Missing tools: {}. Install them, then press Retry install.",
            missing.join(", ")
        ));
    }
    if !matches!(family, "fedora" | "debian" | "arch" | "suse") {
        return Err(format!(
            "Missing tools: {}. Install them with your package manager, then press Retry install.",
            missing.join(", ")
        ));
    }
    let install_hint = linux_install_hint(family, &packages);
    if linux_immutable() {
        return Err(format!(
            "This system is an immutable image, so the packages have to be layered into it and the machine restarted. Run: {} then reboot, and press Retry install.",
            immutable_install_hint(&packages)
        ));
    }
    if which_in_tool_path("pkexec").is_none() {
        return Err(format!(
            "Missing tools: {}. Install them with: {install_hint}, then press Retry install.",
            missing.join(", ")
        ));
    }
    log.line(format!(
        "Installing the tools this build needs: {} (one password prompt).",
        packages.join(" ")
    ));
    let code = pkexec_install_packages(family, &packages, log)?;
    if code != 0 {
        return Err(format!(
            "Could not install {} (exit {code}). Install them with: {install_hint}, then press Retry install.",
            missing.join(", ")
        ));
    }
    let still: Vec<String> = missing
        .iter()
        .filter(|tool| {
            let found = if tool.as_str() == "cc" {
                which_in_tool_path("cc")
                    .or_else(|| which_in_tool_path("gcc"))
                    .or_else(|| which_in_tool_path("clang"))
            } else {
                which_in_tool_path(tool)
            };
            found.is_none()
        })
        .cloned()
        .collect();
    if !still.is_empty() {
        return Err(format!(
            "Could not install {} (exit {code}). Install them with: {install_hint}, then press Retry install.",
            still.join(", ")
        ));
    }
    link_glslang(log);
    Ok(())
}

#[cfg(not(target_os = "windows"))]
const D3DCOMPILER_DLL_SHA256: &str =
    "3e56c1a0867aa04cbca948b3664fcac5d51275865cd044a45a3fd6ce636ee914";
#[cfg(not(target_os = "windows"))]
const D3DCOMPILER_CAB_URL: &str = "https://download.microsoft.com/download/38ab8f6d-3676-4860-ae84-3361308b9d7f/KIT_BUNDLE_WINDOWSSDK_MEDIACREATION/Installers/61d57a7a82309cd161a854a6f4619e52.cab";
#[cfg(not(target_os = "windows"))]
const D3DCOMPILER_CAB_SHA256: &str =
    "d951f1eefc051643ed28a0ba8bee804097bb9d6e7ee309d5c1be04f8272c0486";
#[cfg(not(target_os = "windows"))]
const D3DCOMPILER_CAB_MEMBER: &str = "fil3585cb2ea5db13cc0838f8d06b5c9679";

/// Install Microsoft's verified x64 d3dcompiler_47.dll beside the port exe for ray tracing.
#[cfg(not(target_os = "windows"))]
const PENGVIN_GAME_NAMES: [&str; 8] = [
    "game_scarlett_master.exe",
    "shaders.rpf",
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "libHttpClient.GDK.dll",
    "Bink2Scarlett.dll",
    "amd_fidelityfx_upscaler_xbox.dll",
];

#[cfg(not(target_os = "windows"))]
fn pengvin_data_home() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(xdg);
    }
    crate::proton::home_dir()
        .map(|home| home.join(".local").join("share"))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

#[cfg(not(target_os = "windows"))]
fn pengvin_radv_path() -> PathBuf {
    pengvin_data_home()
        .join("PengVIn")
        .join("deps")
        .join("mesa-inst")
        .join("share")
        .join("vulkan")
        .join("icd.d")
        .join("radeon_icd.x86_64.json")
}

#[cfg(not(target_os = "windows"))]
fn link_game_exe_into(
    game_dir: &Path,
    exe_path: &Path,
    log: &mut InstallLog<'_>,
) -> Option<PathBuf> {
    let target = game_dir.join("game_scarlett_master.exe");
    if target.is_file() {
        return Some(target);
    }
    if fs::create_dir_all(game_dir).is_err() {
        return None;
    }
    if fs::symlink_metadata(&target).is_ok() {
        let _ = fs::remove_file(&target);
    }
    let linked = fs::hard_link(exe_path, &target).is_ok()
        || std::os::unix::fs::symlink(
            fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf()),
            &target,
        )
        .is_ok();
    if linked {
        log.line(format!(
            "Auto-fix: linked game_scarlett_master.exe from {} into the port workspace.",
            exe_path.display()
        ));
        Some(target)
    } else {
        log.line(format!(
            "Could not link game_scarlett_master.exe from {}.",
            exe_path.display()
        ));
        None
    }
}

#[cfg(not(target_os = "windows"))]
fn ensure_pengvin_game_names(game_dir: &Path, log: &mut InstallLog<'_>) {
    if !game_dir.is_dir() {
        return;
    }
    let files = all_files(game_dir);
    let root = fs::canonicalize(game_dir).unwrap_or_else(|_| game_dir.to_path_buf());
    for name in PENGVIN_GAME_NAMES {
        let target = game_dir.join(name);
        if target.is_file() {
            continue;
        }
        let source: Option<PathBuf> = if name == "game_scarlett_master.exe" {
            find_game_exe(game_dir)
        } else {
            let target_real = fs::canonicalize(&target).ok();
            files
                .iter()
                .filter(|candidate| {
                    candidate
                        .file_name()
                        .and_then(|file| file.to_str())
                        .is_some_and(|file| file.eq_ignore_ascii_case(name))
                        && fs::canonicalize(candidate).ok() != target_real
                        && candidate.is_file()
                })
                .max_by_key(|candidate| {
                    let in_root = candidate
                        .parent()
                        .and_then(|parent| fs::canonicalize(parent).ok())
                        .is_some_and(|parent| parent == root);
                    (
                        in_root,
                        fs::metadata(candidate).map(|meta| meta.len()).unwrap_or(0),
                    )
                })
                .cloned()
        };
        let Some(source) = source else {
            continue;
        };
        if fs::symlink_metadata(&target).is_ok() {
            let _ = fs::remove_file(&target);
        }
        let link_target = source
            .strip_prefix(game_dir)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| fs::canonicalize(&source).unwrap_or_else(|_| source.clone()));
        let made = std::os::unix::fs::symlink(&link_target, &target).is_ok()
            || fs::hard_link(&source, &target).is_ok();
        if made {
            log.line(format!(
                "PengVIn game file alias: {name} -> {}",
                link_target.display()
            ));
        } else {
            log.line(format!("Could not alias {name} for PengVIn."));
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn ensure_pengvin_runtime(
    local_root: &Path,
    settings: &Settings,
    recipe: &Recipe,
    exe: &Path,
    work: &Path,
    progress: &Reporter,
) -> Result<(), String> {
    let icd = pengvin_radv_path();
    if icd.is_file() || !exe.is_file() {
        return Ok(());
    }
    // PengVIn goes by the largest card, and NVIDIA's own driver needs no patched one.
    if crate::score::gpu_adapters()
        .first()
        .is_some_and(|(name, _)| name.to_ascii_uppercase().contains("NVIDIA"))
    {
        return Ok(());
    }
    progress.log(
        "PengVIn's patched RADV is missing; running pengvin setup (builds Mesa once, can take a while)…"
            .to_owned(),
    );
    let tools = setup_tools(recipe);
    let modules = linux_recipe_list(recipe, "setupPkgConfig");
    if let Some(error) = immutable_setup_error(&tools, &modules) {
        return Err(error);
    }
    let log_path = crate::store::logs_dir(local_root, settings, "pengvin").join("launch.log");
    let mut log = InstallLog::new(progress, &log_path);
    ensure_linux_tools(&tools, &mut log)?;
    ensure_linux_pkgconfig(&modules, &mut log)?;
    let mut env = BTreeMap::new();
    let path = crate::proton::tool_path(None);
    if !path.is_empty() {
        env.insert("PATH".to_owned(), path);
    }
    let argv = vec!["setup".to_owned()];
    let cancel = log.cancel.clone();
    let mut not_needed = false;
    let code = run_argv_streaming_cancellable(
        &exe.to_string_lossy(),
        &argv,
        work,
        &env,
        Some(cancel.as_ref()),
        |line| {
            not_needed |= line.contains("nothing to set up");
            log.line(line);
        },
    )?;
    if code == 0 && not_needed {
        return Ok(());
    }
    if code != 0 {
        return Err(format!(
            "pengvin setup exited with {code}. It names the missing tool or package in the log; install that, then launch again."
        ));
    }
    if !icd.is_file() {
        return Err(format!(
            "pengvin setup finished but left no patched RADV at {}",
            icd.display()
        ));
    }
    log.line("PengVIn's patched RADV is ready.");
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn ensure_linux_d3dcompiler(
    app: &Path,
    settings: &Settings,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let target = fs::read_dir(app)
        .ok()
        .and_then(|entries| {
            entries.flatten().find_map(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("d3dcompiler_47.dll")
                    .then(|| entry.path())
            })
        })
        .unwrap_or_else(|| app.join("d3dcompiler_47.dll"));
    if target.is_file() && digest_matches(&target, D3DCOMPILER_DLL_SHA256) {
        return Ok(());
    }
    ensure_linux_tools(&["cabextract".to_owned()], log)?;
    let Some(cabextract) = which_in_tool_path("cabextract") else {
        return Err(
            "cabextract is needed to unpack Microsoft's d3dcompiler_47.dll for VODKA's ray tracing. Install it with your package manager (apt install cabextract, dnf install -y cabextract, or pacman -S cabextract), then launch again."
                .to_owned(),
        );
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_nanos())
        .unwrap_or(0);
    let temp = std::env::temp_dir().join(format!("vl-d3dcompiler-{}-{nanos}", std::process::id()));
    let result = (|| -> Result<(), String> {
        fs::create_dir_all(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;
        let cab = temp.join("sdk.cab");
        log.line("Downloading Microsoft's Windows SDK cabinet for the shader compiler…");
        log.download(D3DCOMPILER_CAB_URL, &cab, settings, 0)?;
        if !digest_matches(&cab, D3DCOMPILER_CAB_SHA256) {
            return Err(
                "Microsoft's SDK cabinet did not match its pinned SHA-256. Nothing was installed."
                    .to_owned(),
            );
        }
        let mut env = BTreeMap::new();
        let path = crate::proton::tool_path(None);
        if !path.is_empty() {
            env.insert("PATH".to_owned(), path);
        }
        let argv: Vec<String> = vec![
            "-q".to_owned(),
            "-L".to_owned(),
            "-F".to_owned(),
            D3DCOMPILER_CAB_MEMBER.to_owned(),
            "-d".to_owned(),
            temp.to_string_lossy().into_owned(),
            cab.to_string_lossy().into_owned(),
        ];
        let cancel = log.cancel.clone();
        let code = run_argv_streaming_cancellable(
            &cabextract.to_string_lossy(),
            &argv,
            &temp,
            &env,
            Some(cancel.as_ref()),
            |line| log.line(line),
        )?;
        let member = temp.join(D3DCOMPILER_CAB_MEMBER);
        if code != 0 || !member.is_file() {
            return Err(format!(
                "cabextract could not unpack Microsoft's d3dcompiler_47.dll (exit {code}). Nothing was installed."
            ));
        }
        if !digest_matches(&member, D3DCOMPILER_DLL_SHA256) {
            return Err(
                "The unpacked d3dcompiler_47.dll did not match its pinned SHA-256. Nothing was installed."
                    .to_owned(),
            );
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        let _ = fs::remove_file(&target);
        fs::copy(&member, &target).map_err(|error| format!("{}: {error}", target.display()))?;
        log.line("Installed Microsoft's verified d3dcompiler_47.dll beside the port executable.");
        Ok(())
    })();
    let _ = remove_tree(&temp);
    result
}

#[cfg(not(target_os = "windows"))]
fn ensure_linux_rust(log: &mut InstallLog<'_>) -> Result<String, String> {
    if let Some(cargo) = find_cargo() {
        return Ok(cargo);
    }
    let home = crate::proton::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let mut env = BTreeMap::new();
    let path = crate::proton::tool_path(None);
    if !path.is_empty() {
        env.insert("PATH".to_owned(), path);
    }
    if let Some(rustup) = which_in_tool_path("rustup") {
        log.line("rustup is here but has no usable toolchain. Installing Rust stable (about 200 MB, once)…");
        let argv: Vec<String> = ["toolchain", "install", "stable", "--profile", "minimal"]
            .iter()
            .map(|part| (*part).to_owned())
            .collect();
        let cancel = log.cancel.clone();
        let code = run_argv_streaming_cancellable(
            &rustup.to_string_lossy(),
            &argv,
            &home,
            &env,
            Some(cancel.as_ref()),
            |line| log.line(line),
        )?;
        if code == 0 {
            let defaults: Vec<String> = ["default", "stable"]
                .iter()
                .map(|part| (*part).to_owned())
                .collect();
            let _ = run_argv_streaming_cancellable(
                &rustup.to_string_lossy(),
                &defaults,
                &home,
                &env,
                Some(cancel.as_ref()),
                |line| log.line(line),
            );
        }
        if let Some(cargo) = find_cargo() {
            return Ok(cargo);
        }
    }
    let target = if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let url = format!("https://static.rust-lang.org/rustup/dist/{target}/rustup-init");
    let work = std::env::temp_dir().join(format!("vl-rustup-{}", std::process::id()));
    let exe = work.join("rustup-init");
    let result = (|| -> Result<(), String> {
        fs::create_dir_all(&work).map_err(|error| format!("{}: {error}", work.display()))?;
        log.line(format!(
            "Rust is needed for this build and is not installed. Fetching rustup for {target}…"
        ));
        let cancel = log.cancel.clone();
        crate::net::download_to_with_cancel(&url, &exe, None, &mut |_, _| {}, &|| {
            cancel.is_cancelled()
        })?;
        let published = crate::net::get_text(&format!("{url}.sha256"), None)?;
        let expected = published.split_whitespace().next().unwrap_or("");
        if expected.is_empty() || !digest_matches(&exe, expected) {
            return Err(
                "The rustup download did not match its published SHA-256, so it was not run."
                    .to_owned(),
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&exe)
                .map_err(|error| format!("{}: {error}", exe.display()))?
                .permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&exe, permissions)
                .map_err(|error| format!("{}: {error}", exe.display()))?;
        }
        log.line("Installing Rust stable (about 200 MB, once, into ~/.cargo)…");
        let argv: Vec<String> = [
            "-y",
            "--profile",
            "minimal",
            "--default-toolchain",
            "stable",
            "--no-modify-path",
        ]
        .iter()
        .map(|part| (*part).to_owned())
        .collect();
        let code = run_argv_streaming_cancellable(
            &exe.to_string_lossy(),
            &argv,
            &home,
            &env,
            Some(cancel.as_ref()),
            |line| log.line(line),
        )?;
        if code != 0 {
            return Err(format!("the rustup installer exited with code {code}"));
        }
        Ok(())
    })();
    let _ = remove_tree(&work);
    result?;
    find_cargo().ok_or_else(|| {
        "Rust could not be installed automatically. Install it from https://rustup.rs, then press Retry install."
            .to_owned()
    })
}

#[cfg(not(target_os = "windows"))]
fn link_glslang(log: &mut InstallLog<'_>) {
    if which_in_tool_path("glslang").is_some() {
        return;
    }
    let Some(source) = which_in_tool_path("glslangValidator") else {
        return;
    };
    let Some(home) = crate::proton::home_dir() else {
        return;
    };
    let bin = home.join(".local").join("bin");
    let _ = fs::create_dir_all(&bin);
    let target = bin.join("glslang");
    if target.exists() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        if symlink(&source, &target).is_ok() {
            log.line("Linked the glslang command to glslangValidator.");
        }
    }
}

fn fetch_prep_files(
    app: &Path,
    recipe: &Recipe,
    settings: &Settings,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let (from, to) = log.range.get();
    let share = (to - from) / recipe.prep.files.len().max(1) as f64;
    for (index, file) in recipe.prep.files.iter().enumerate() {
        log.cancel.check()?;
        log.stage(
            from + share * index as f64,
            from + share * (index + 1) as f64,
        );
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
        log.virus_check(&target, &name, settings)?;
    }
    Ok(())
}

/// Files a port can use that come inside a large archive (recipe `runtimes`), such as NVIDIA's for
/// DLSS frame generation. They are apart from `prep.files`, which older launchers read too and
/// would save the whole archive for.
#[derive(serde::Deserialize)]
struct RuntimePack {
    name: String,
    url: String,
    sha256: String,
    files: Vec<PackedFile>,
    /// The series of RTX cards that use it.
    #[serde(default = "newer_cards")]
    cards: Vec<u8>,
    /// For `extraRuntimes`: what the player has to turn on first, `frames` or `neural`.
    #[serde(default)]
    when: String,
    /// For `extraRuntimes`: what the port is told once the files are there.
    #[serde(default)]
    env: BTreeMap<String, String>,
}

fn newer_cards() -> Vec<u8> {
    vec![40, 50]
}

#[derive(serde::Deserialize)]
struct PackedFile {
    path: String,
    member: String,
    sha256: String,
}

/// The packs this PC can use. All of them are for DLSS frame generation so far.
fn runtime_packs(recipe: &Recipe, settings: &Settings) -> Vec<RuntimePack> {
    packs_for_card(recipe, settings, "runtimes")
}

fn packs_for_card(recipe: &Recipe, settings: &Settings, list: &str) -> Vec<RuntimePack> {
    let Some(packs) = recipe.extra.get(list) else {
        return Vec::new();
    };
    // On Linux too: these ports run in Proton, which loads the same files.
    let rig = crate::score::detect_rig(settings.string("gpuAdapter"));
    let Some(series) = crate::option_menu::rtx_series(&rig) else {
        return Vec::new();
    };
    let mut packs: Vec<RuntimePack> = serde_json::from_value(packs.clone()).unwrap_or_default();
    packs.retain(|pack| pack.cards.contains(&series));
    packs
}

/// What the player chose, in the launcher's options or in the port's own menu (`saved`, the text
/// of its settings.ini). The options win, as they do in the port.
fn port_choice(
    env: &BTreeMap<String, String>,
    saved: &str,
    variable: &str,
    key: &str,
) -> Option<String> {
    let clean = |text: &str| text.trim().to_ascii_lowercase();
    env.iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(variable))
        .map(|(_, value)| clean(value))
        .filter(|value| !value.is_empty())
        .or_else(|| {
            saved
                .lines()
                .rev()
                .filter_map(|line| line.split_once('='))
                .find(|(name, _)| name.trim() == key)
                .and_then(|(_, value)| value.split([';', '#']).next())
                .map(clean)
        })
}

/// Whether the MFG Unlocker is needed for the frame generation the player chose. It hooks into
/// NVIDIA's files, so it is left out whenever it does nothing. RTX 40 cards make 2x without it.
fn wants_unlocker(series: u8, env: &BTreeMap<String, String>, saved: &str) -> bool {
    let choice = |variable: &str, key: &str| port_choice(env, saved, variable, key);
    let rate = choice("LARP_FRAME_GENERATION", "frame_generation").unwrap_or_default();
    let rate = rate.trim_end_matches('x').parse::<u8>().unwrap_or(0);
    let generator = choice("LARP_FRAME_GENERATOR", "frame_generator").unwrap_or_default();
    let off = |value: Option<String>| value.is_none_or(|value| matches!(&*value, "0" | "off"));
    let needed = match series {
        20 | 30 => (1..=4).contains(&rate),
        40 => (3..=4).contains(&rate),
        _ => false,
    };
    needed
        && !matches!(&*generator, "2" | "fsr" | "3" | "xess")
        && off(choice("LARP_XESS_FG", ""))
        // It brings its own frame generation, and the two crash together.
        && off(choice("LARP_DLSS_INT8", ""))
}

/// Files that only some players need (recipe `extraRuntimes`): fetched before the first start
/// after the player turned on what they are for. The port also runs without them.
fn add_chosen_runtimes(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    env: &mut BTreeMap<String, String>,
    progress: &Reporter,
) {
    let packs = packs_for_card(recipe, settings, "extraRuntimes");
    if packs.is_empty() {
        return;
    }
    let rig = crate::score::detect_rig(settings.string("gpuAdapter"));
    let series = crate::option_menu::rtx_series(&rig).unwrap_or(0);
    let saved = crate::saves_ops::folder_for(local_root, settings, id, Some(recipe))
        .parent()
        .and_then(|data| fs::read_to_string(data.join("settings.ini")).ok())
        .unwrap_or_default();
    let app = crate::store::app_dir(local_root, settings, id);
    let own = crate::store::own_copy(settings, id).is_some();
    let log_path = crate::store::logs_dir(local_root, settings, id).join("launch.log");
    let mut log = InstallLog::new(progress, &log_path);
    for pack in packs {
        let wanted = match &*pack.when {
            "frames" => wants_unlocker(series, env, &saved),
            "neural" => port_choice(env, &saved, "", "neural_rendering").as_deref() == Some("on"),
            _ => false,
        };
        if !wanted {
            continue;
        }
        let there = |app: &Path| {
            pack.files
                .iter()
                .all(|file| safe_join(app, &file.path).is_some_and(|path| path.is_file()))
        };
        // Nothing is put into the player's own folder without being asked.
        if !own && !there(&app) {
            let fetched =
                fetch_runtime_pack(&app, &pack, false, settings, &mut log).and_then(|()| {
                    pack.files
                        .iter()
                        .filter_map(|file| Some((safe_join(&app, &file.path)?, &file.path)))
                        .try_for_each(|(path, name)| log.virus_check(&path, name, settings))
                });
            if let Err(error) = fetched {
                log.line(format!("{} is not there yet: {error}", pack.name));
            }
        }
        if there(&app) {
            // Its own menu would otherwise open over the game the first time.
            let menu = app.join("RTX40MFG-UI.ini");
            if pack.when == "frames" && !own && !menu.exists() {
                let _ = fs::write(&menu, "[Overlay]\r\nFirstLaunchMenuShown=1\r\n");
            }
            for (key, path) in &pack.env {
                if let Some(path) = safe_join(&app, path)
                    && !env_has(env, key)
                {
                    let path = if cfg!(windows) {
                        path.to_string_lossy().into_owned()
                    } else {
                        crate::proton::to_wine_path(&path)
                    };
                    env_set(env, key, &path);
                }
            }
        }
    }
}

/// Puts the files of `pack` that are missing into `app`; with `verify`, damaged ones too.
fn fetch_runtime_pack(
    app: &Path,
    pack: &RuntimePack,
    verify: bool,
    settings: &Settings,
    log: &mut InstallLog<'_>,
) -> Result<(), String> {
    let wanted: Vec<(&PackedFile, PathBuf)> = pack
        .files
        .iter()
        .filter_map(|file| Some((file, safe_join(app, &file.path)?)))
        .filter(|(file, target)| {
            !target.is_file() || (verify && !digest_matches(target, &file.sha256))
        })
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    log.line(format!("Fetching {}, which this port can use.", pack.name));
    log.progress(None, format!("Downloading {}", pack.name));
    let archive = app.join(".runtime-download.zip");
    let result = (|| {
        log.download(&pack.url, &archive, settings, 0)?;
        if !digest_matches(&archive, &pack.sha256) {
            return Err(format!(
                "{} did not match its checksum and was deleted.",
                pack.name
            ));
        }
        // No virus check here: the checksum above proves it is the very file that was looked at, and
        // going through an archive this big takes long. Files that are not NVIDIA's own are
        // checked once unpacked.
        unpack_runtime_files(&archive, &wanted)
    })();
    let _ = fs::remove_file(&archive);
    result?;
    log.line(format!("{} is in place.", pack.name));
    Ok(())
}

fn unpack_runtime_files(archive: &Path, wanted: &[(&PackedFile, PathBuf)]) -> Result<(), String> {
    let file = File::open(archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    let mut zip =
        ZipArchive::new(file).map_err(|error| format!("{}: {error}", archive.display()))?;
    for (file, target) in wanted {
        let failed = |error: String| format!("{}: {error}", target.display());
        let mut part = target.clone().into_os_string();
        part.push(".part");
        let part = PathBuf::from(part);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| failed(error.to_string()))?;
        }
        let mut member = zip
            .by_name(&file.member)
            .map_err(|error| failed(error.to_string()))?;
        let copied = File::create(&part).and_then(|mut out| io::copy(&mut member, &mut out));
        let placed = match copied {
            Err(error) => Err(error.to_string()),
            Ok(_) if !digest_matches(&part, &file.sha256) => {
                Err("the file did not match its checksum".to_owned())
            }
            Ok(_) => fs::rename(&part, target).map_err(|error| error.to_string()),
        };
        if let Err(error) = placed {
            let _ = fs::remove_file(&part);
            return Err(failed(error));
        }
    }
    Ok(())
}

/// Every runtime file this PC needs for a port, and whether it is there.
pub fn runtime_files(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
) -> Vec<(String, bool)> {
    let app = crate::store::app_dir(local_root, settings, port_id.trim());
    let windows = vl_platform::current_os() == vl_platform::Os::Windows;
    let single = recipe
        .prep
        .files
        .iter()
        .filter(|file| windows || !prep_file_windows_only(file))
        .map(|file| file.path.clone());
    let packed = runtime_packs(recipe, settings)
        .into_iter()
        .flat_map(|pack| pack.files)
        .map(|file| file.path);
    single
        .chain(packed)
        .filter_map(|path| {
            let there = safe_join(&app, &path)?.is_file();
            Some((path, there))
        })
        .collect()
}

/// Checks every runtime file of a port against its checksum and fetches the bad and missing ones.
pub fn check_runtimes(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    if is_running_anywhere(local_root, settings, id) || is_installing(id) {
        return Err("Stop the port, or wait for its install to finish, first.".to_owned());
    }
    let missing = runtime_files(local_root, settings, id, recipe)
        .iter()
        .filter(|(_, there)| !there)
        .count();
    let app = crate::store::app_dir(local_root, settings, id);
    let log_path = crate::store::logs_dir(local_root, settings, id).join("install.log");
    let mut log = InstallLog::new(progress, &log_path);
    fetch_prep_files(&app, recipe, settings, &mut log)?;
    log.stage(0.0, 100.0);
    for pack in runtime_packs(recipe, settings) {
        fetch_runtime_pack(&app, &pack, true, settings, &mut log)?;
    }
    Ok(if missing == 0 {
        "All runtime files are there and match their checksums.".to_owned()
    } else {
        format!(
            "{} fetched. All runtime files are there now.",
            vl_core::count_text(missing, "missing file")
        )
    })
}

/// Before a start: brings what an earlier version of the launcher did not install. The port also
/// runs without it, so a failure is only noted.
fn add_missing_runtimes(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    progress: &Reporter,
) {
    // Nothing is put into the player's own folder without being asked.
    if crate::store::own_copy(settings, id).is_some() {
        return;
    }
    let app = crate::store::app_dir(local_root, settings, id);
    let log_path = crate::store::logs_dir(local_root, settings, id).join("launch.log");
    let mut log = InstallLog::new(progress, &log_path);
    for pack in runtime_packs(recipe, settings) {
        if let Err(error) = fetch_runtime_pack(&app, &pack, false, settings, &mut log) {
            log.line(format!("{} is not there yet: {error}", pack.name));
        }
    }
}

fn prep_file_windows_only(file: &PrepFile) -> bool {
    file.extra
        .get("windowsOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------- archive

/// Archives the system's own tar reads.
fn is_tar(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        ".rar", ".7z", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.zst",
    ]
    .iter()
    .any(|ending| name.ends_with(ending))
}

pub(crate) fn is_archive(name: &str) -> bool {
    is_zip(name) || is_tar(name)
}

/// Unpacks a .rar, .7z or .tar with libarchive's tar: part of Windows 10 and 11, one small package on Linux.
fn unpack_tar(archive: &Path, temp: &Path, log: &mut InstallLog<'_>) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let program = {
        // Not the first tar on the path: Git brings one that cannot read these.
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        format!(r"{windows}\System32\tar.exe")
    };
    #[cfg(not(target_os = "windows"))]
    let program = {
        ensure_linux_tools(&["bsdtar".to_owned()], log)?;
        which_in_tool_path("bsdtar").map_or_else(
            || "bsdtar".to_owned(),
            |path| path.to_string_lossy().into_owned(),
        )
    };
    let args = [
        "-xf".to_owned(),
        archive.to_string_lossy().into_owned(),
        "-C".to_owned(),
        temp.to_string_lossy().into_owned(),
    ];
    let cancel = log.cancel.clone();
    let mut last = String::new();
    let code = run_argv_streaming_cancellable(
        &program,
        &args,
        temp,
        &BTreeMap::new(),
        Some(&cancel),
        |line| {
            if !line.trim().is_empty() {
                last = line;
            }
        },
    )?;
    if code != 0 {
        return Err(format!(
            "The .rar file could not be unpacked. It may be damaged. {last}"
        ));
    }
    Ok(())
}

/// Unpacks a .7z, .rar or .tar.gz of a mod, without asking for anything.
pub(crate) fn unpack_with_tar(archive: &Path, dest: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let program = {
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        PathBuf::from(format!(r"{windows}\System32\tar.exe"))
    };
    #[cfg(not(target_os = "windows"))]
    let program = {
        let gzip = archive
            .extension()
            .is_some_and(|ext| ext == "gz" || ext == "tgz");
        which_in_tool_path("bsdtar")
            .or_else(|| gzip.then(|| PathBuf::from("tar")))
            .ok_or("This mod is packed as .7z or .rar. Install bsdtar (libarchive) first.")?
    };
    let args = [
        "-xf".to_owned(),
        archive.to_string_lossy().into_owned(),
        "-C".to_owned(),
        dest.to_string_lossy().into_owned(),
    ];
    let mut last = String::new();
    let code = run_argv_streaming_cancellable(
        &program.to_string_lossy(),
        &args,
        dest,
        &BTreeMap::new(),
        None,
        |line| last = line,
    )?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("The mod's archive could not be unpacked. {last}"))
    }
}

/// Puts `from` at `dest/rel`. A folder is filled and not replaced: what else is in it can be the
/// player's. `placed` gets the files.
fn fill(
    from: &Path,
    dest: &Path,
    rel: &Path,
    keeper: &mut Option<crate::previous::Keeper>,
    placed: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let target = dest.join(rel);
    let failed = |error: io::Error| format!("{}: {error}", target.display());
    let there = fs::symlink_metadata(&target).ok();
    let folder = fs::symlink_metadata(from).map_err(failed)?.is_dir();
    if !(folder && target.is_dir()) {
        if let Some(keeper) = keeper.as_mut().filter(|_| !folder || there.is_some()) {
            keeper.set_aside(&target)?;
        } else if there.is_some() {
            remove_path(&target)?;
        }
    }
    if folder {
        fs::create_dir_all(&target).map_err(failed)?;
        // A linked folder can be on another drive, where nothing can be moved aside from.
        let mut none = None;
        let linked = there.is_some_and(|meta| meta.file_type().is_symlink());
        let keeper = if linked { &mut none } else { keeper };
        for entry in fs::read_dir(from).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            fill(
                &entry.path(),
                dest,
                &rel.join(entry.file_name()),
                keeper,
                placed,
            )?;
        }
        return Ok(());
    }
    if let Err(error) = fs::rename(from, &target) {
        // On a filesystem that refuses renames, fall back to a copy.
        copy_path(from, &target).map_err(|copy_error| {
            format!(
                "{}: {error}; {}: {copy_error}",
                from.display(),
                target.display()
            )
        })?;
    }
    placed.push(rel.to_path_buf());
    Ok(())
}

/// Unpacks `zip_path` into `dest` and returns the files it had. Only files of the same name are
/// replaced.
fn extract_flat(
    zip_path: &Path,
    dest: &Path,
    keeper: &mut Option<crate::previous::Keeper>,
    log: &mut InstallLog<'_>,
) -> Result<Vec<PathBuf>, String> {
    log.cancel.check()?;
    let temp = PathBuf::from(format!(
        "{}.extract",
        dest.to_string_lossy().trim_end_matches(['/', '\\'])
    ));
    if fs::symlink_metadata(&temp).is_ok() {
        remove_path(&temp)?;
    }
    fs::create_dir_all(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;

    let result = (|| -> Result<Vec<PathBuf>, String> {
        if is_tar(&zip_path.to_string_lossy()) {
            unpack_tar(zip_path, &temp, log)?;
        } else {
            let file =
                File::open(zip_path).map_err(|error| format!("{}: {error}", zip_path.display()))?;
            let mut archive = ZipArchive::new(file)
                .map_err(|error| format!("{}: {error}", zip_path.display()))?;
            let mut skipped = 0usize;
            // Measured in packed bytes: one file can be most of the archive.
            let packed = fs::metadata(zip_path).map_or(1, |meta| meta.len()).max(1) as f64;
            let mut unpacked = 0.0f64;
            let count = archive.len();
            let mut buffer = vec![0u8; 256 * 1024];
            let mut told = 0.0f64;
            for index in 0..count {
                log.cancel.check()?;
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
                let mut output = File::create(&target)
                    .map_err(|error| format!("{}: {error}", target.display()))?;
                let (size, weight) = (entry.size().max(1), entry.compressed_size());
                let mut written = 0u64;
                loop {
                    log.cancel.check()?;
                    let read = entry
                        .read(&mut buffer)
                        .map_err(|error| format!("{}: {error}", target.display()))?;
                    if read == 0 {
                        break;
                    }
                    output
                        .write_all(&buffer[..read])
                        .map_err(|error| format!("{}: {error}", target.display()))?;
                    written += read as u64;
                    let part = (written as f64 / size as f64).min(1.0) * weight as f64;
                    let percent = (unpacked + part) * 100.0 / packed;
                    if percent >= told + 1.0 {
                        told = percent;
                        log.progress(
                            Some(percent),
                            format!("Extracting file {} of {count}", index + 1),
                        );
                    }
                }
                unpacked += weight as f64;
                #[cfg(unix)]
                set_extracted_unix_mode(&target, entry.unix_mode());
            }
            if skipped > 0 {
                log.line(format!(
                    "Skipped {} in the archive.",
                    count_text(skipped, "unsafe path")
                ));
            }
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

        let mut placed = Vec::new();
        fill(&source, dest, Path::new(""), keeper, &mut placed)?;
        Ok(placed)
    })();

    if fs::symlink_metadata(&temp).is_ok() {
        let _ = remove_path(&temp);
    }
    result
}

/// Keeps archive permissions but never leaves a script or ELF binary non-executable.
#[cfg(unix)]
fn set_extracted_unix_mode(path: &Path, archived: Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    let mut mode = archived
        .map(|mode| mode & 0o777)
        .filter(|mode| *mode != 0)
        .unwrap_or(0o644);
    let mut head = [0u8; 4];
    let read = File::open(path)
        .and_then(|mut file| file.read(&mut head))
        .unwrap_or(0);
    let head = &head[..read];
    if head.starts_with(b"#!") || head.starts_with(b"\x7fELF") {
        mode |= 0o111;
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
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

pub(crate) fn remove_path(path: &Path) -> Result<(), String> {
    remove_tree(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn remove_tree(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let real_dir = meta.is_dir() && !meta.file_type().is_symlink();
    make_deletable(path, &meta, real_dir);
    if real_dir {
        for entry in fs::read_dir(path)? {
            remove_tree(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        fs::remove_file(path).or_else(|error| {
            // Windows removes a link to a folder as a folder.
            if cfg!(windows) && meta.file_type().is_symlink() {
                fs::remove_dir(path)
            } else {
                Err(error)
            }
        })
    }
}

/// Windows refuses to delete read-only files. The flag sits on the file itself, which hardlinked
/// game files share, but clearing it there changes nothing the game or the user can notice.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn make_deletable(path: &Path, meta: &fs::Metadata, _real_dir: bool) {
    let mut permissions = meta.permissions();
    if permissions.readonly() && !meta.file_type().is_symlink() {
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
    }
}

/// Deleting a file needs write access to its folder only. Touching the file's own mode would change
/// the user's real game files, which the port's links share.
#[cfg(unix)]
fn make_deletable(path: &Path, meta: &fs::Metadata, real_dir: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode();
    if real_dir && mode & 0o700 != 0o700 {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LinkResult {
    linked: u64,
    copied: u64,
    symlinked: u64,
    total: u64,
    skipped: u64,
}

fn existing_ancestor(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    loop {
        if fs::metadata(&current).is_ok() {
            return current;
        }
        match current.parent() {
            Some(parent) if parent != current && !parent.as_os_str().is_empty() => {
                current = parent.to_path_buf();
            }
            _ => return current,
        }
    }
}

#[cfg(unix)]
fn same_volume(first: &Path, second: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (
        fs::metadata(existing_ancestor(first)),
        fs::metadata(existing_ancestor(second)),
    ) {
        (Ok(a), Ok(b)) => a.dev() == b.dev(),
        _ => true,
    }
}

#[cfg(windows)]
fn same_volume(first: &Path, second: &Path) -> bool {
    let root = |path: &Path| {
        let ancestor = existing_ancestor(path);
        let resolved = fs::canonicalize(&ancestor).unwrap_or(ancestor);
        resolved
            .components()
            .next()
            .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    let left = root(first);
    !left.is_empty() && left == root(second)
}

#[cfg(not(any(unix, windows)))]
fn same_volume(_first: &Path, _second: &Path) -> bool {
    true
}

fn link_game_files(
    src_root: &Path,
    dst_root: &Path,
    writable: &[String],
    cancel: &InstallCancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<LinkResult, String> {
    if !same_volume(src_root, dst_root) {
        return Err(format!(
            "The workspace has to sit on the game's volume ({}), not {}.",
            src_root.display(),
            dst_root.display()
        ));
    }
    let files = all_files(src_root);
    let total = files.len() as u64;
    let mut linked = 0u64;
    let mut copied = 0u64;
    #[allow(unused_mut)]
    let mut symlinked = 0u64;
    let mut skipped = 0u64;
    let mut done = 0u64;
    #[allow(unused_mut)]
    let mut can_hardlink = true;

    for src in &files {
        cancel.check()?;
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
                progress(done, total);
            }
            continue;
        }
        if dst.exists() {
            if done.is_multiple_of(20) {
                progress(done, total);
            }
            continue;
        }
        if fs::symlink_metadata(&dst).is_ok() {
            // A link whose game file moved away: the name is taken, so clear it before linking.
            let _ = fs::remove_file(&dst);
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
            let mut made = false;
            if can_hardlink {
                match fs::hard_link(src, &dst) {
                    Ok(()) => {
                        linked += 1;
                        made = true;
                    }
                    Err(error) => {
                        #[cfg(unix)]
                        {
                            // Filesystems like exFAT/FUSE refuse hardlinks: symlink so nothing is copied.
                            let unsupported = matches!(
                                error.raw_os_error(),
                                Some(
                                    libc::EPERM
                                        | libc::EACCES
                                        | libc::EXDEV
                                        | libc::ENOTSUP
                                        | libc::EMLINK
                                )
                            );
                            if !unsupported {
                                let _ = fs::remove_file(&dst);
                                if !dst.exists() {
                                    skipped += 1;
                                }
                                if done.is_multiple_of(20) {
                                    progress(done, total);
                                }
                                continue;
                            }
                            can_hardlink = false;
                            if std::os::unix::fs::symlink(
                                fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf()),
                                &dst,
                            )
                            .is_ok()
                            {
                                symlinked += 1;
                                made = true;
                            }
                        }
                        #[cfg(not(unix))]
                        {
                            let _ = error;
                        }
                    }
                }
            } else {
                #[cfg(unix)]
                {
                    if std::os::unix::fs::symlink(
                        fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf()),
                        &dst,
                    )
                    .is_ok()
                    {
                        symlinked += 1;
                        made = true;
                    }
                }
            }
            if !made && !dst.exists() {
                // A filesystem refused the link on platforms without symlinks: copy as a last resort.
                match fs::copy(src, &dst) {
                    Ok(_) => copied += 1,
                    Err(_) => {
                        let _ = fs::remove_file(&dst);
                        if !dst.exists() {
                            skipped += 1;
                        }
                    }
                }
            }
        }
        if done.is_multiple_of(20) {
            progress(done, total);
        }
    }
    progress(done, total);
    Ok(LinkResult {
        linked,
        copied,
        symlinked,
        total,
        skipped,
    })
}

#[derive(Debug, Clone, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileStamp {
    rel: String,
    size: u64,
    mtime: i64,
}

/// Brings the linked game files of a port up to date. Files in the game folder may have been
/// repaired, updated or changed by TrueKeys after the port was installed, and a link keeps the old
/// one. Returns the names it could not link.
fn refresh_game_links(game: &Path, linked: &Path, truekeys: bool) -> (u64, Vec<String>) {
    let (mut done, mut failed) = (0, Vec::new());
    for file in all_files(game) {
        let Ok(rel) = file.strip_prefix(game) else {
            continue;
        };
        let name = rel.to_string_lossy().to_ascii_lowercase();
        // Set by TrueKeys, or still there after it was removed.
        let swapped =
            crate::truekeys::replaces(game, &name) || crate::truekeys::replaces(linked, &name);
        // Saves, caches and settings stay the port's own.
        let wanted = swapped
            || name.contains("truekeys")
            || crate::truekeys::is_kept(&name)
            || name.ends_with(".rpf")
            || name.ends_with(".ttpf")
            || KNOWN_GAME_EXES
                .iter()
                .any(|exe| name.eq_ignore_ascii_case(exe));
        if !wanted {
            continue;
        }
        let source = if truekeys {
            None
        } else {
            crate::truekeys::original(game, &name)
        };
        let source = source.as_deref().unwrap_or(&file);
        let target = linked.join(rel);
        let stale = match (fs::metadata(source), fs::metadata(&target)) {
            (Ok(new), Ok(old)) => {
                (swapped && new.len() != old.len()) || file_ticks(&new) > file_ticks(&old)
            }
            (Ok(_), Err(_)) => true,
            (Err(_), _) => false,
        };
        if !stale {
            continue;
        }
        match relink(source, &target) {
            Ok(()) => done += 1,
            Err(_) => failed.push(rel.to_string_lossy().into_owned()),
        }
    }
    (done, failed)
}

/// The folder that holds the game's own files, at most two folders down. Someone who picks the
/// folder above it has every file in the port's folder, but not where a port looks for them.
pub fn game_content_dir(folder: &Path) -> PathBuf {
    let holds_game = |dir: &Path| {
        let names: Vec<String> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_file())
            .map(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase())
            .collect();
        ["appdata0.rpf", "game_scarlett_master.exe"]
            .iter()
            .all(|wanted| names.iter().any(|name| name == wanted))
    };
    let inside = |dir: &PathBuf| -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        found.sort();
        found
    };
    let mut level = vec![folder.to_path_buf()];
    for _ in 0..3 {
        if let Some(found) = level.iter().find(|dir| holds_game(dir)) {
            return found.clone();
        }
        level = level.iter().flat_map(inside).collect();
    }
    folder.to_path_buf()
}

/// Whether the first archive the game opens is in this folder.
fn has_archives(folder: &Path) -> bool {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            entry
                .file_name()
                .eq_ignore_ascii_case("appdata0.rpf")
                // A link whose target is gone does not count.
                && entry.path().is_file()
        })
}

/// Puts a new link in the place of `target`, which stays when that fails.
fn relink(source: &Path, target: &Path) -> std::io::Result<()> {
    /// shortcut: larger files are not copied before a start, copy them with progress when players
    /// on drives without links report it.
    const COPY_LIMIT: u64 = 200 * 1024 * 1024;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut aside = target.as_os_str().to_owned();
    aside.push(".vl-old");
    let aside = PathBuf::from(aside);
    let had = fs::symlink_metadata(target).is_ok();
    if had {
        let _ = fs::remove_file(&aside);
        fs::rename(target, &aside)?;
    }
    let link = fs::hard_link(source, target);
    #[cfg(unix)]
    let link = link.or_else(|_| std::os::unix::fs::symlink(source, target));
    let link = link.or_else(|error| {
        if fs::metadata(source)?.len() > COPY_LIMIT {
            return Err(error);
        }
        fs::copy(source, target).map(|_| ())
    });
    if had {
        if link.is_ok() {
            let _ = fs::remove_file(&aside);
        } else {
            let _ = fs::remove_file(target);
            fs::rename(&aside, target)?;
        }
    }
    link
}

fn is_game_asset(relative: &str) -> bool {
    let name = relative.replace('/', "\\").to_ascii_lowercase();
    name.ends_with(".rpf") || name.ends_with(".exe")
}

fn verify_game_folder(game_root: &Path, snapshot: &[FileStamp]) -> Vec<String> {
    let mut changed = Vec::new();
    for stamp in snapshot {
        if crate::truekeys::replaces(game_root, &stamp.rel) {
            continue;
        }
        let path = game_root.join(stamp.rel.replace('\\', "/"));
        let Ok(meta) = fs::metadata(&path) else {
            changed.push(stamp.rel.clone());
            continue;
        };
        if meta.len() != stamp.size || (file_ticks(&meta) - stamp.mtime).abs() > 20_000_000 {
            changed.push(stamp.rel.clone());
        }
    }
    changed
}

/// Game files that differ from what they were when this port was installed.
pub fn changed_game_files(local_root: &Path, settings: &Settings, port_id: &str) -> Vec<String> {
    let state = crate::store::load_state(local_root, settings, port_id);
    let stamps: Vec<FileStamp> = state
        .get("snapshot")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    match get_text(&state, "gameRoot") {
        Some(root) if !root.is_empty() => verify_game_folder(Path::new(&root), &stamps),
        _ => Vec::new(),
    }
}

/// Free space on the drive that holds `path`, in GB.
pub fn free_gb(path: &Path) -> Option<f64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space() as f64 / f64::from(1u32 << 30))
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

/// Why there is no game to start: the folder in Settings is not chosen, gone, or incomplete.
fn no_game_program(folder: Option<&str>) -> String {
    use crate::failure::CHECK_GAME_FOLDER;
    let folder = folder.map(str::trim).unwrap_or("");
    if folder.is_empty() {
        return format!("No game folder is chosen yet. {CHECK_GAME_FOLDER}");
    }
    let folder = crate::store::expand_env(folder);
    if !Path::new(&folder).is_dir() {
        return format!("The game folder {folder} is not there any more. {CHECK_GAME_FOLDER}");
    }
    format!(
        "There is no game_scarlett_master.exe in {folder}. Antivirus sometimes removes it, so look in its history too. {CHECK_GAME_FOLDER}"
    )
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

fn resolve_release(
    repo: &str,
    glob: &str,
    tag_glob: &str,
    preferred: &str,
    settings: &Settings,
) -> Result<ReleaseAsset, String> {
    let release = crate::updater::release_to_install(repo.trim(), glob, tag_glob, settings)?;
    let candidates: Vec<ReleaseAsset> = release
        .assets
        .iter()
        .filter(|asset| !asset.url.is_empty())
        .map(|asset| ReleaseAsset {
            name: asset.name.clone(),
            url: asset.url.clone(),
            size: asset.size,
            tag: release.tag.clone(),
            digest: asset.digest.clone(),
            notes: release.notes.clone(),
            html_url: release.url.clone(),
        })
        .collect();
    if candidates.is_empty() {
        return Err("This release has no downloadable files.".to_owned());
    }
    choose_github_asset(&candidates, glob, preferred).ok_or_else(|| {
        format!(
            "Release {} of {repo} has no file matching \"{glob}\". It has: {}.",
            release.tag,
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
    let mut same: Vec<&ReleaseAsset> = candidates
        .iter()
        .filter(|asset| glob_match(&asset.name, glob))
        .collect();
    // A drop-in update patch beside the full package is never the build to install from scratch.
    let full: Vec<&ReleaseAsset> = same
        .iter()
        .copied()
        .filter(|asset| !asset.name.to_ascii_lowercase().contains("dropin"))
        .collect();
    if !full.is_empty() {
        same = full;
    }
    let mut chosen: Option<&ReleaseAsset> = same.first().copied();
    if chosen.is_none() {
        let names: Vec<String> = candidates.iter().map(|asset| asset.name.clone()).collect();
        chosen = crate::updater::release_file(&names, glob)
            .and_then(|name| candidates.iter().find(|asset| asset.name == *name))
            .or_else(|| {
                let mut archives = candidates.iter().filter(|asset| is_archive(&asset.name));
                archives.next().filter(|_| archives.next().is_none())
            });
    }
    let chosen = chosen?;
    if preferred.trim().is_empty() || same.len() <= 1 {
        return Some(chosen.clone());
    }
    let preferred = preferred.trim();
    if let Some(exact) = same
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(preferred))
    {
        return Some((*exact).clone());
    }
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

pub(crate) fn asset_kind(asset: &str) -> String {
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

/// Deletes the whole port workspace (files, links, downloads, saves and state), like the clients.
pub fn uninstall(local_root: &Path, settings: &Settings, port_id: &str) -> Result<String, String> {
    let id = port_id.trim();
    if is_running_anywhere(local_root, settings, id) {
        return Err("Stop the port first, then uninstall it.".to_owned());
    }
    if is_installing(id) {
        return Err(
            "This port is being installed. Cancel that first, then uninstall it.".to_owned(),
        );
    }
    if crate::store::own_copy(settings, id).is_some() {
        return crate::own_ports::forget(local_root, settings, id);
    }
    stop_native_helper(&suspect_native_dir(local_root, settings, id));
    let dir = crate::store::port_dir(local_root, settings, id);
    if dir.exists() || fs::symlink_metadata(&dir).is_ok() {
        remove_path(&dir)?;
    }
    Ok(format!(
        "{id} was uninstalled. Its files, links and downloads are gone."
    ))
}

// ---------------------------------------------------------------------------------------- launch

#[derive(Clone)]
struct RunningEntry {
    pid: u32,
    alive: Arc<AtomicBool>,
    /// The user pressed Stop: the exit that follows is not a crash.
    stopping: Arc<AtomicBool>,
    proton_plan: Option<crate::proton::LaunchPlan>,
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

fn resolve_flags(flags: &[FlagSpec], options: &Map<String, Value>) -> Vec<LaunchFlag> {
    flags
        .iter()
        .map(|flag| resolve_flag(flag, options))
        .collect()
}

/// Options that were taken over from another launcher: what is not among them is not passed on at
/// all, so the port keeps its own setting.
pub(crate) const EXACT_KEY: &str = "@exact";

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
        None if options.contains_key(EXACT_KEY) => false,
        None => default_text.as_deref().is_some_and(|text| {
            text == "1"
                || text.eq_ignore_ascii_case("true")
                || ((kind.eq_ignore_ascii_case("Env")
                    || kind.eq_ignore_ascii_case("Ini")
                    || kind.eq_ignore_ascii_case("Language"))
                    && !text.trim().is_empty())
        }),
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
    let off_value = json_flag_text(&flag.off_value)
        .filter(|value| !value.trim().is_empty())
        .filter(|_| options.contains_key(&key) || !options.contains_key(EXACT_KEY));
    LaunchFlag {
        key,
        kind,
        checked,
        value,
        off_value,
    }
}

pub(crate) fn quote_arg(value: &str) -> String {
    if !value.contains(' ') && !value.contains('"') && !value.ends_with('\\') {
        return value.to_owned();
    }
    let mut escaped = value.replace('"', "\\\"");
    if escaped.ends_with('\\') {
        escaped.push('\\');
    }
    format!("\"{escaped}\"")
}

#[cfg(any(not(target_os = "linux"), test))]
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

/// Builds the launch argv token-by-token before substituting paths, so a path with spaces stays
/// one argument. `map_path` converts `{game}` / `{gameExe}` paths (Z:\... under Proton).
#[cfg(target_os = "linux")]
fn build_argv(
    recipe: &Recipe,
    flags: &[LaunchFlag],
    game_dir: &Path,
    game_exe: Option<&str>,
    map_path: &dyn Fn(&Path) -> String,
) -> Result<Vec<String>, String> {
    if recipe.run.args.contains("{gameExe}") && game_exe.is_none() {
        return Err(
            "Could not find the game executable in the folder you selected. Check that the folder holds the Xbox install."
                .to_owned(),
        );
    }
    let game = map_path(game_dir);
    let game_exe = game_exe
        .map(|path| map_path(Path::new(path)))
        .unwrap_or_default();
    let fill = |token: &str| {
        token
            .replace("{game}", &game)
            .replace("{gameExe}", &game_exe)
            .replace("{port}", "")
    };
    let mut argv: Vec<String> = split_command_line(&recipe.run.args)
        .into_iter()
        .map(|token| fill(&token))
        .filter(|token| !token.is_empty())
        .collect();
    for flag in flags {
        if flag.kind.eq_ignore_ascii_case("Env") {
            continue;
        }
        if !flag.checked || !flag.key.starts_with('-') {
            continue;
        }
        match flag.kind.to_ascii_lowercase().as_str() {
            "value" => {
                let Some(value) = flag
                    .value
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                else {
                    continue;
                };
                let tokens = split_command_line(&flag.key);
                if flag.key.contains("{value}") {
                    argv.extend(
                        tokens
                            .into_iter()
                            .map(|token| token.replace("{value}", value)),
                    );
                } else {
                    argv.extend(tokens);
                    argv.push(value.to_owned());
                }
            }
            "switch" => argv.extend(split_command_line(&flag.key)),
            _ => {}
        }
    }
    Ok(argv)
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

/// What a port's own launcher tells its engine (recipe `launchEnv`) and the switches it keeps in
/// a file beside it (`launchEnvFile`). Anything already set wins.
fn add_port_env(
    env: &mut BTreeMap<String, String>,
    recipe: &Recipe,
    folders: [(&str, &Path); 3],
    map_path: &dyn Fn(&Path) -> String,
) {
    let fill = |text: &str, map: &dyn Fn(&Path) -> String| {
        folders.iter().fold(text.to_owned(), |text, (token, dir)| {
            text.replace(token, &map(dir))
        })
    };
    if let Some(own) = recipe.extra.get("launchEnv").and_then(Value::as_object) {
        for (key, value) in own {
            if let Some(value) = value.as_str()
                && !env_has(env, key)
            {
                env_set(env, key, &fill(value, map_path));
            }
        }
    }
    if let Some(file) = recipe.extra.get("launchEnvFile").and_then(Value::as_str) {
        let path = fill(file, &|dir| dir.to_string_lossy().into_owned());
        let path = if cfg!(windows) {
            path
        } else {
            path.replace('\\', "/")
        };
        // Those files can only turn a switch off.
        for (key, value) in parse_shader_env(&fs::read_to_string(path).unwrap_or_default()) {
            if value == "0" && !env_has(env, &key) {
                env_set(env, &key, &value);
            }
        }
    }
}

/// The Microsoft Store numbers of the extras the player says they own, for ports that ask
/// (recipe `ownedEnv`).
fn owned_editions(settings: &Settings) -> Option<String> {
    let owned: Vec<&str> = [
        ("ownsUltimateEdition", "9PN4LLBR8RCH"),
        ("ownsViceCityPack", "9PLVSSH8849X"),
    ]
    .into_iter()
    .filter(|(key, _)| settings.boolean(key, false))
    .map(|(_, id)| id)
    .collect();
    (!owned.is_empty()).then(|| owned.join(","))
}

/// The options that choose between a port's Classic and Native version.
const ENGINE_KEYS: [&str; 3] = ["LARP_ENGINE", "SUSPECT_ENGINE", "VODKA_RENDERER"];

/// The option of a port that has a Classic and a Native version here.
pub fn engine_flag(recipe: &Recipe) -> Option<&FlagSpec> {
    recipe.flags.iter().find(|flag| {
        ENGINE_KEYS.contains(&flag.key.as_str())
            // Tequila picks its version itself; the others are other Windows programs.
            && (cfg!(windows) || flag.key == "LARP_ENGINE")
    })
}

/// Whether the player chose the Native version. `None` when the port has only one.
/// shortcut: only the option is read here, read the environment of presets too if players set the
/// version there.
pub fn plays_native(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
) -> Option<bool> {
    let flag = engine_flag(recipe)?;
    let chosen = resolve_flag(flag, &crate::store::load_options(local_root, settings, id));
    Some(chosen.checked && chosen.value.as_deref().is_some_and(is_native))
}

fn is_native(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("native")
}

/// Suspect Native, a program of its own that is not in Suspect's download. It lies beside the
/// port's folder, so an update of Classic leaves what it made of the game alone.
#[cfg(any(target_os = "windows", test))]
const SUSPECT_NATIVE: &str = "suspect-native.exe";

fn suspect_native_dir(local_root: &Path, settings: &Settings, id: &str) -> PathBuf {
    crate::store::port_dir(local_root, settings, id).join("native")
}

/// After a game, Suspect Native goes on preparing shaders, with its files in use. It stops by
/// itself when asked this way, and keeps what is made.
fn stop_native_helper(dir: &Path) {
    let game_files = dir.join("native");
    if !game_files.is_dir() || port_processes(dir).is_empty() {
        return;
    }
    let sign = game_files.join("preparing.stop");
    let _ = fs::write(&sign, b"");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut left = port_processes(dir);
    while !left.is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(200));
        left = port_processes(dir);
    }
    if !left.is_empty() {
        let _ = vl_platform::stop_processes(&left);
    }
    let _ = fs::remove_file(&sign);
}

/// Downloads Suspect Native, again after every update of the port.
#[cfg(target_os = "windows")]
fn fetch_suspect_native(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    build: &str,
    progress: &Reporter,
) -> Result<PathBuf, String> {
    let dir = suspect_native_dir(local_root, settings, id);
    let program = dir.join(SUSPECT_NATIVE);
    let made_for = dir.join("version.txt");
    if program.is_file() && fs::read_to_string(&made_for).is_ok_and(|text| text == build) {
        return Ok(program);
    }
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let log_path = crate::store::logs_dir(local_root, settings, id).join("launch.log");
    let mut log = InstallLog::new(progress, &log_path);
    let mut recipe = recipe.clone();
    recipe.source.asset = "Suspect-Native-*.exe".to_owned();
    let placed =
        fetch_release_archive(local_root, settings, id, &recipe, &mut log).and_then(|found| {
            if !glob_match(&found.asset.name, &recipe.source.asset) {
                return Err("this version of Suspect has no Native".to_owned());
            }
            place_single(&found.file, &dir, SUSPECT_NATIVE)?;
            fs::write(&made_for, build).map_err(|error| error.to_string())
        });
    match placed {
        Ok(()) => Ok(program),
        Err(error) if program.is_file() => {
            log.line(format!("Suspect Native was not updated: {error}"));
            Ok(program)
        }
        Err(error) => Err(format!("Suspect Native could not be downloaded: {error}")),
    }
}

/// The last line of `suspect-native run <game> --prepare`:
/// `prepared <all, first or part> <pipelines looked at> <still missing>`.
#[cfg(any(windows, test))]
fn prepared_message(line: &str) -> Option<String> {
    let mut words = line.strip_prefix("prepared ")?.split_whitespace();
    let how = words.next()?;
    Some(
        match how {
            "all" => "Suspect's shaders are ready.",
            "first" => {
                "The shaders known so far are ready. The game may make more while you first play."
            }
            _ => "Part of the shaders are ready. Prepare again after you have played.",
        }
        .to_owned(),
    )
}

/// Makes Suspect Native's shaders without opening the game. Cancel keeps what is made.
#[cfg(target_os = "windows")]
pub fn prepare_native_shaders(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    progress: &Reporter,
) -> Result<String, String> {
    use std::io::BufRead;

    let id = port_id.trim();
    let state = crate::store::load_state(local_root, settings, id);
    if !is_ready_phase(&state_phase(&state)) {
        return Err(format!("{id} is not installed yet. Install it first."));
    }
    if is_running_anywhere(local_root, settings, id) {
        return Err(format!("{id} is running. Stop it first."));
    }
    let _session = SessionClaim::take(id)?;
    let recipe = crate::store::recipe_for_id(catalog, id)
        .ok_or_else(|| format!("No recipe for port '{id}' in this build."))?;
    let game_dir = game_content_dir(&play_game_dir(local_root, settings, id));
    let game = find_game_exe(&game_dir)
        .or_else(|| {
            let folder = crate::store::expand_env(settings.game_folder()?.trim());
            find_game_exe(Path::new(&folder))
        })
        .ok_or_else(|| no_game_program(settings.game_folder()))?;

    let cancel = Arc::new(InstallCancel::default());
    let key = registry_key(id);
    if let Ok(mut map) = install_cancels().lock() {
        if map.contains_key(&key) {
            return Err(format!("{id} is being installed."));
        }
        map.insert(key.clone(), cancel.clone());
    }
    let _cancel_guard = CancelGuard {
        key,
        state: cancel.clone(),
    };

    let prefs = crate::store::load_prefs(local_root, settings, id);
    let options = crate::store::load_options(local_root, settings, id);
    let flags = resolve_flags(
        &crate::store::effective_flags(local_root, settings, id, &recipe),
        &options,
    );
    let mut env = launch_env(settings, &recipe, &flags, &prefs);
    env.remove("SUSPECT_ENGINE");
    let dir = suspect_native_dir(local_root, settings, id);
    stop_native_helper(&dir);
    let build = get_text(&state, "installedRef").unwrap_or_default();
    let program = fetch_suspect_native(local_root, settings, id, &recipe, &build, progress)?;
    cancel.check()?;
    let saves = match env.get("SUSPECT_DATA_DIR") {
        Some(data) => Path::new(data).join("7952987A").join("saves"),
        None => crate::saves_ops::folder_for(local_root, settings, id, Some(&recipe)),
    };
    let app = crate::store::app_dir(local_root, settings, id);
    suspect_native_env(&dir, &app, &game_dir, &saves, &mut env)?;

    let stop = dir.join("native").join("preload.quit");
    let _ = fs::remove_file(&stop);
    progress.progress(None, "Getting the shaders ready");
    let mut child = vl_platform::command(&program)
        .arg("run")
        .arg(&game)
        .arg("--prepare")
        .envs(&env)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Suspect Native could not be started: {error}"))?;
    let lines = child.stdout.take().ok_or("Suspect Native says nothing.")?;
    let finished = Arc::new(AtomicBool::new(false));
    // It stops by itself when this file appears, and keeps what is made.
    let watcher = thread::spawn({
        let (cancel, finished, stop) = (cancel.clone(), finished.clone(), stop.clone());
        move || {
            while !finished.load(Ordering::SeqCst) {
                if cancel.is_cancelled() {
                    if let Some(parent) = stop.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&stop, b"");
                    return;
                }
                thread::sleep(Duration::from_millis(200));
            }
        }
    });
    let (mut done, mut failed) = (None, None);
    for line in std::io::BufReader::new(lines).lines().map_while(Result::ok) {
        if let Some(message) = prepared_message(&line) {
            done = Some(message);
        } else if let Some(reason) = line.strip_prefix("failed: ") {
            failed = Some(reason.to_owned());
        } else if line.starts_with("step ") {
            progress.progress(None, &line);
        }
    }
    let status = child.wait();
    finished.store(true, Ordering::SeqCst);
    let _ = watcher.join();
    let _ = fs::remove_file(&stop);
    if cancel.is_cancelled() {
        return Ok("Stopped. The shaders made so far are kept.".to_owned());
    }
    match (done, failed) {
        (_, Some(reason)) => Err(format!("The shaders could not be prepared: {reason}")),
        (Some(message), None) => Ok(message),
        (None, None) => Err(format!(
            "Suspect Native ended before the shaders were ready ({}).",
            status.map_or_else(|error| error.to_string(), |status| status.to_string())
        )),
    }
}

/// What Suspect Native is told. It keeps its own settings and shaders, because both versions write
/// a `settings.ini` of their own, but plays the saves of Classic.
#[cfg(target_os = "windows")]
fn suspect_native_env(
    dir: &Path,
    app: &Path,
    game: &Path,
    saves: &Path,
    env: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let home = dir.join("home");
    let data = home.join("data");
    share_folder(&data.join("7952987A").join("saves"), saves)?;
    let folders = [
        ("SUSPECT_NATIVE_HOME", home.clone()),
        ("SUSPECT_NATIVE_DATA_DIR", data),
        ("SUSPECT_NATIVE_CACHE_DIR", home.join("cache-next")),
        ("SUSPECT_NATIVE_GAME_DIR", game.to_path_buf()),
        ("SUSPECT_NATIVE_MODS_DIR", app.join("mods")),
    ];
    for (key, folder) in folders {
        env_set(env, key, &folder.to_string_lossy());
    }
    env_set(env, "SUSPECT_NATIVE_UPDATE_CHECK", "0");
    // NVIDIA's files are not part of it; Classic brings the same ones.
    for (key, folder, file) in [
        ("SUSPECT_NATIVE_DLSS_PATH", "dlss", "nvngx_dlss.dll"),
        (
            "SUSPECT_NATIVE_STREAMLINE_DIR",
            "streamline",
            "sl.interposer.dll",
        ),
    ] {
        let folder = app.join(folder);
        if folder.join(file).is_file() {
            env_set(env, key, &folder.to_string_lossy());
        }
    }
    if let Some(owned) = env.get("SUSPECT_OWNED").cloned() {
        env_set(env, "SUSPECT_NATIVE_OWNED", &owned);
    }
    Ok(())
}

/// Makes `link` lead to `target`, without the rights a symbolic link needs on Windows.
#[cfg(target_os = "windows")]
fn share_folder(link: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let failed = |error: String| format!("{}: {error}", link.display());
    fs::create_dir_all(target).map_err(|error| format!("{}: {error}", target.display()))?;
    let leads_there = || match (fs::canonicalize(link), fs::canonicalize(target)) {
        (Ok(link), Ok(target)) => link == target,
        _ => false,
    };
    if leads_there() {
        return Ok(());
    }
    if fs::symlink_metadata(link).is_ok() {
        // Removes an older link or an empty folder, never one with saves in it.
        fs::remove_dir(link).map_err(|error| failed(error.to_string()))?;
    }
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|error| failed(error.to_string()))?;
    }
    let _ = vl_platform::command("cmd.exe")
        .raw_arg(format!(
            "/D /V:OFF /C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if leads_there() {
        Ok(())
    } else {
        Err(failed(
            "the saves could not be shared with Suspect Classic".to_owned(),
        ))
    }
}

/// The game Suspect Native started, among `(id, parent, program)` of what runs. Its helper, which
/// prepares shaders with the same program, is not the game.
#[cfg(any(target_os = "windows", test))]
fn native_game(running: &[(u32, Option<u32>, PathBuf)], starter: &Path) -> Option<u32> {
    let same = |a: &Path, b: &Path| {
        let plain = |path: &Path| {
            path.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_lowercase()
        };
        plain(a) == plain(b)
    };
    let game = starter.parent()?.join("native").join(starter.file_name()?);
    running
        .iter()
        .filter(|(_, _, program)| same(program, &game))
        .find(|(_, parent, _)| {
            !running
                .iter()
                .any(|(pid, _, program)| Some(*pid) == *parent && same(program, starter))
        })
        .map(|(pid, ..)| *pid)
}

/// Waits for the game a starter left behind, also when the game starts itself again, and returns
/// its exit code.
#[cfg(target_os = "windows")]
fn wait_for_native_game(starter: &Path) -> Option<i32> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    // Windows names a running program by its real place.
    let starter = fs::canonicalize(starter).ok()?;
    let mut system = System::new();
    let (mut code, mut since) = (None, Instant::now());
    while since.elapsed() < Duration::from_secs(3) {
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            ProcessRefreshKind::new().with_exe(UpdateKind::Always),
        );
        let running: Vec<(u32, Option<u32>, PathBuf)> = system
            .processes()
            .iter()
            .filter_map(|(pid, process)| {
                Some((
                    pid.as_u32(),
                    process.parent().map(|parent| parent.as_u32()),
                    process.exe()?.to_path_buf(),
                ))
            })
            .collect();
        if let Some(game) = native_game(&running, &starter) {
            crate::console::attach(game);
            code = vl_platform::wait_for_process(game).or(code);
            since = Instant::now();
        }
        thread::sleep(Duration::from_millis(250));
    }
    code
}

/// Vodka Continued brings a second renderer: another program, which takes the settings the normal
/// one gets as arguments from the environment, like the port's own launcher hands them over.
#[cfg(any(target_os = "windows", test))]
fn native_renderer(
    exe: &Path,
    app: &Path,
    game: &Path,
    flags: &[LaunchFlag],
    env: &mut BTreeMap<String, String>,
) -> Option<(PathBuf, String)> {
    let program = exe.with_file_name("native").join("vodka-native.exe");
    if !program.is_file() {
        return None;
    }
    for (flag, name) in [
        ("--console", "LARP_CONSOLE"),
        ("--stream-budget", "LARP_STREAM_BUDGET_MB"),
    ] {
        let value = flags
            .iter()
            .find(|one| one.checked && one.key == flag)
            .and_then(|one| one.value.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(value) = value {
            env.insert(name.to_owned(), value.to_owned());
        }
    }
    // It would keep saves of its own otherwise.
    env.entry("LARP_DATA_DIR".to_owned()).or_insert_with(|| {
        let own = app.join("data");
        let data = if own.is_dir() {
            own
        } else {
            vl_platform::data_home().join("larp").join("data")
        };
        data.to_string_lossy().into_owned()
    });
    env.insert(
        "VODKA_NATIVE_ROOT".to_owned(),
        app.join("cache")
            .join("native")
            .to_string_lossy()
            .into_owned(),
    );
    let args = format!("play \"{}\" --hosted --nvidia", game.display());
    Some((program, args))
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
    if let Some(owned_env) = recipe.extra.get("ownedEnv").and_then(Value::as_str)
        && let Some(owned) = owned_editions(settings)
        && !env_has(&env, owned_env)
    {
        env_set(&mut env, owned_env, &owned);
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
    // A cache folder chosen for this port alone wins over the one for all of them.
    if let Some(cache) = settings
        .string("cacheFolder")
        .map(str::trim)
        .filter(|cache| !cache.is_empty() && !env_has(&env, "LARP_CACHE_DIR"))
    {
        let cache = crate::store::expand_env(cache);
        let _ = fs::create_dir_all(&cache);
        env_set(&mut env, "LARP_CACHE_DIR", &cache);
    }
    #[cfg(target_os = "linux")]
    if let Some(linux_env) = recipe.extra.get("linuxEnv").and_then(Value::as_object) {
        for (key, value) in linux_env {
            let Some(text) = json_flag_text(value) else {
                continue;
            };
            if key == "WINEDLLOVERRIDES" {
                // Keep overrides exported before starting the launcher, and Proton's own ones.
                let current = std::env::var("WINEDLLOVERRIDES").unwrap_or_default();
                let mut parts: Vec<String> = current
                    .split(';')
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect();
                for token in text.split(';') {
                    if !token.is_empty() && !parts.iter().any(|part| part == token) {
                        parts.push(token.to_owned());
                    }
                }
                env_set(&mut env, key, &parts.join(";"));
            } else {
                env_set(&mut env, key, &text);
            }
        }
    }
    env
}

/// The arguments and variables a port would start with.
#[cfg(test)]
pub(crate) fn what_starts(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    id: &str,
    game_exe: &str,
) -> Result<(String, BTreeMap<String, String>), String> {
    let recipe = crate::store::recipe_for_id(catalog, id).ok_or("no recipe")?;
    let prefs = crate::store::load_prefs(local_root, settings, id);
    let options = crate::store::load_options(local_root, settings, id);
    let flags = crate::store::effective_flags(local_root, settings, id, &recipe);
    let flags = resolve_flags(&flags, &options);
    let args = build_args(&recipe, &flags, Path::new("game"), Some(game_exe))?;
    let extra = launch_extra_args(&prefs, &recipe);
    let mut env = launch_env(settings, &recipe, &flags, &prefs);
    if let Some(Ok((key, data))) =
        crate::saves_ops::chosen_data_folder(local_root, settings, id, &recipe)
    {
        env_set(&mut env, &key, &data.to_string_lossy());
    }
    Ok((format!("{args} {extra}").trim().to_owned(), env))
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
    if crate::mac::ON_MAC && crate::mac::is_app(Path::new(exe)) {
        return crate::mac::start_command(Path::new(exe));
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

pub(crate) fn split_command_line(args: &str) -> Vec<String> {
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

pub(crate) fn copy_newer(from: &Path, to: &Path) -> Result<(), String> {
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

/// A start that measures instead of playing (`best_settings`). The mods are set aside for it, and
/// nothing of it counts as a play session.
pub(crate) struct TestRun<'a> {
    pub options: &'a Map<String, Value>,
    pub env: &'a [(&'a str, String)],
    /// Fills the mods folder once the player's mods are out of it.
    pub place: &'a dyn Fn() -> Result<(), String>,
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
    start(
        local_root,
        settings,
        catalog,
        port_id,
        without_mods,
        None,
        progress,
    )
}

pub(crate) fn launch_test(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    test: TestRun<'_>,
    progress: &Reporter,
) -> Result<String, String> {
    start(
        local_root,
        settings,
        catalog,
        port_id,
        true,
        Some(test),
        progress,
    )
}

fn start(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    without_mods: bool,
    test: Option<TestRun<'_>>,
    progress: &Reporter,
) -> Result<String, String> {
    let id = port_id.trim();
    let state = crate::store::load_state(local_root, settings, id);
    let phase = state_phase(&state);
    if !is_ready_phase(&phase) {
        return Err(format!("{id} is not installed yet. Install it first."));
    }
    if is_running_anywhere(local_root, settings, id) {
        return Err(format!("{id} is already running."));
    }
    if is_installing(id) {
        return Err(format!(
            "{id} is being installed. Try again when that is done."
        ));
    }
    let session = SessionClaim::take(id)?;
    // A multiplayer mod stays in a port only for the game it was joined for.
    let online = crate::online_mods::tidy(local_root, settings, id);
    // A session without mods may have been cut short; the mods belong back before anything runs.
    crate::mods_actions::unpark_mods(local_root, settings, id)?;
    let recipe = crate::store::recipe_for_id(catalog, id)
        .ok_or_else(|| format!("No recipe for port '{id}' in this build."))?;
    if let Some(native) = plays_native(local_root, settings, id, &recipe) {
        for line in crate::mods_actions::sort_for_engine(local_root, settings, id, native)? {
            progress.log(line);
        }
    }
    if let Some(own) = crate::store::own_copy(settings, id) {
        // The program's name can carry a version, which is not known here.
        let named = !own.program.to_string_lossy().contains('*');
        if !own.folder.is_dir() || (named && !own.program.is_file()) {
            return Err(own_copy_missing(&own));
        }
        if settings
            .game_folder()
            .is_none_or(|game| game.trim().is_empty())
            && !holds_game(&own.folder)
        {
            return Err("Choose your game folder in Settings first.".to_owned());
        }
    }

    #[cfg(target_os = "linux")]
    if let Some(old) = recipe.extra.get("oldSavesLinux").and_then(Value::as_str) {
        bring_old_saves(local_root, settings, &recipe, id, old, progress);
    }

    let mac_port = crate::mac::is_mac_port(&recipe);
    if mac_port && !crate::mac::ON_MAC {
        return Err(format!("{id} runs on Macs only."));
    }
    if crate::mac::ON_MAC && !cfg!(test) && !mac_port {
        return Err(format!("{id} has no Mac version."));
    }
    let exe_override = resolve_port_path(local_root, settings, id, &recipe.run.exe)
        .filter(|path| path.is_file() || (mac_port && path.is_dir()));
    if mac_port && exe_override.is_none() {
        return Err(format!(
            "The app of {id} is not in its folder any more. Install it again; its saves and settings stay."
        ));
    }
    let exe = if let Some(path) = exe_override {
        path
    } else {
        // A port that declared its own Linux command needs the Linux package; the old state's
        // executable is the Windows .cmd and would fail under Proton.
        if cfg!(target_os = "linux") && recipe.extra.contains_key("runLinux") {
            return Err(format!(
                "{id} is missing its Linux launch files. Press Update to install the Linux package, then press Play."
            ));
        }
        let from_state = get_text(&state, "exe")
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        match from_state {
            Some(path) => path,
            None => {
                let port = crate::store::port_dir(local_root, settings, id);
                let discovered = find_port_executable(&port, Path::new(&recipe.run.exe))
                    .ok_or_else(|| format!("No executable for {id} yet. Install it first."))?;
                progress.log(format!(
                    "Auto-fix: the recipe path was missing, using {} from the port folder.",
                    discovered
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("an executable")
                ));
                discovered
            }
        }
    };
    let work = resolve_port_path(local_root, settings, id, &recipe.run.working_dir)
        .or_else(|| {
            get_text(&state, "workDir")
                .filter(|work| !work.trim().is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| crate::store::port_dir(local_root, settings, id));
    fs::create_dir_all(&work).map_err(|error| format!("{}: {error}", work.display()))?;
    #[cfg(not(target_os = "windows"))]
    if recipe
        .extra
        .get("linuxCompiler")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let app_dir = crate::store::app_dir(local_root, settings, id);
        let log_path = crate::store::logs_dir(local_root, settings, id).join("launch.log");
        let mut install_log = InstallLog::new(progress, &log_path);
        ensure_linux_d3dcompiler(&app_dir, settings, &mut install_log)?;
    }
    add_missing_runtimes(local_root, settings, id, &recipe, progress);
    #[cfg(not(target_os = "windows"))]
    if id.eq_ignore_ascii_case("pengvin") {
        ensure_pengvin_runtime(local_root, settings, &recipe, &exe, &work, progress)?;
    }

    let game_dir = play_game_dir(local_root, settings, id);
    // A mod that brings its own keyboard and mouse; TrueKeys would get in its way.
    let native_controls =
        !without_mods && crate::mods_actions::native_controls_on(local_root, settings, id);
    if let Some(game) = settings
        .game_folder()
        .map(str::trim)
        .filter(|game| !game.is_empty() && crate::store::own_copy(settings, id).is_none())
        .filter(|game| {
            get_text(&state, "gameRoot").is_some_and(|root| root.eq_ignore_ascii_case(game))
        })
        .map(|game| PathBuf::from(crate::store::expand_env(game)))
    {
        let (done, failed) = refresh_game_links(&game, &game_dir, !native_controls);
        if done > 0 {
            progress.log(format!(
                "Game files changed since the last start: {} linked again.",
                count_text(done, "file")
            ));
        }
        if !failed.is_empty() {
            progress.log(format!(
                "These game files are out of date for this port: {}. Update the port to link them again.",
                failed.join(", ")
            ));
        }
    }
    let port_dir = game_dir;
    let mut game_dir = game_content_dir(&port_dir);
    // The game stops at once without this file. The folder in Settings may have been chosen or
    // completed after the port was installed.
    if crate::store::own_copy(settings, id).is_none()
        && !has_archives(&game_dir)
        && settings.game_folder().is_some_and(|game| {
            has_archives(&game_content_dir(Path::new(&crate::store::expand_env(
                game.trim(),
            ))))
        })
    {
        progress.log("The port's game files are not complete. Linking them again.");
        match repair_links(local_root, settings, id, &recipe, progress) {
            Ok(done) => progress.log(done),
            Err(error) => progress.log(format!("Could not link the game files: {error}")),
        }
        game_dir = game_content_dir(&port_dir);
    }
    // An install from before this folder was looked for has PengVIn's names one level too high.
    #[cfg(not(target_os = "windows"))]
    if id.eq_ignore_ascii_case("pengvin")
        && game_dir != port_dir
        && crate::store::own_copy(settings, id).is_none()
    {
        let log_path = crate::store::logs_dir(local_root, settings, id).join("launch.log");
        ensure_pengvin_game_names(&game_dir, &mut InstallLog::new(progress, &log_path));
    }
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
    if game_exe.is_none() && recipe.run.args.contains("{gameExe}") {
        return Err(no_game_program(settings.game_folder()));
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

    // Between the flights of a test the file holds tested options, not the player's.
    let taken = match &test {
        Some(_) => Ok(0),
        None => crate::port_settings::take_menu_changes(local_root, settings, id, &recipe),
    };
    match taken {
        Ok(0) => {}
        Ok(count) => progress.log(format!(
            "{} from the port's own menu taken over.",
            count_text(count, "setting")
        )),
        Err(error) => progress.log(format!("Could not read the port's own settings: {error}")),
    }
    let mut prefs = crate::store::load_prefs(local_root, settings, id);
    let options = match &test {
        Some(test) => {
            // The tested options are played without the preset that is active now.
            prefs.active_preset.clear();
            test.options.clone()
        }
        None => crate::store::load_options(local_root, settings, id),
    };
    let cached_flags = crate::store::effective_flags(local_root, settings, id, &recipe);
    let flags = resolve_flags(&cached_flags, &options);
    #[cfg(not(target_os = "linux"))]
    let mut args = build_args(&recipe, &flags, &game_dir, game_exe_text.as_deref())?;
    #[cfg(target_os = "linux")]
    let use_proton = {
        let mode = options
            .get("@runtime")
            .and_then(Value::as_str)
            .unwrap_or("auto");
        crate::proton::needs_proton(&exe, mode)
    };
    #[cfg(target_os = "linux")]
    let mut argv = {
        let map_path = |path: &Path| {
            if use_proton {
                crate::proton::to_wine_path(path)
            } else {
                path.to_string_lossy().into_owned()
            }
        };
        build_argv(
            &recipe,
            &flags,
            &game_dir,
            game_exe_text.as_deref(),
            &map_path,
        )?
    };
    let preset = active_preset(&prefs, &recipe);
    if let Some(preset) = &preset
        && !preset.name.trim().is_empty()
    {
        progress.log(format!("Preset: {}", preset.name));
    }
    let extra = launch_extra_args(&prefs, &recipe);
    #[cfg(target_os = "linux")]
    if !extra.is_empty() {
        argv.extend(split_command_line(&extra));
    }
    #[cfg(not(target_os = "linux"))]
    if !extra.is_empty() {
        args = if args.is_empty() {
            extra
        } else {
            format!("{args} {extra}")
        };
    }

    let mut env = launch_env(settings, &recipe, &flags, &prefs);
    if let Some(language) = flags
        .iter()
        .find(|flag| flag.kind.eq_ignore_ascii_case("Language"))
        .and_then(|flag| flag.value.as_deref())
        .map(str::trim)
        .filter(|code| !code.is_empty())
    {
        let save_dir = crate::saves_ops::save_dir(local_root, settings, catalog, id);
        match crate::saves_ops::set_game_language(&save_dir, language) {
            Ok(true) => progress.log(format!("Game language set to {language}.")),
            Ok(false) => {}
            Err(error) => progress.log(format!("Could not set the game language: {error}")),
        }
    }
    if let Err(error) = crate::port_settings::hand_over(
        local_root,
        settings,
        id,
        &recipe,
        &cached_flags,
        &options,
        &mut env,
    ) {
        progress.log(format!(
            "Could not write the port's own settings, so your options count for this start only: {error}"
        ));
    }
    // A controller the launcher stands in for would otherwise be there twice, and games tend to
    // listen to the first one.
    #[cfg(target_os = "linux")]
    for (key, value) in crate::controllers::port_env() {
        env.entry(key.to_owned()).or_insert(value);
    }
    if let Some(test) = &test {
        // Options that would keep the test out, or look for it in another folder.
        env.retain(|key, _| !key.ends_with("_NO_MODS") && !key.ends_with("_MODS_DIR"));
        for (key, value) in test.env {
            env_set(&mut env, key, value);
        }
    } else if without_mods {
        env_set(&mut env, "LARP_NO_MODS", "1");
        for key in ["COROQ_MODS", "COROQ_LOAD_DLLS"] {
            // Empty: nothing is loaded.
            env_set(&mut env, key, "");
        }
    }
    if test.is_none() && !without_mods {
        for (key, value) in &online {
            env_set(&mut env, key, value);
        }
    }
    let map_path = |path: &Path| {
        #[cfg(target_os = "linux")]
        if use_proton {
            return crate::proton::to_wine_path(path);
        }
        path.to_string_lossy().into_owned()
    };
    let (keys, note) = if native_controls {
        crate::truekeys::for_native_controls(id)
    } else {
        let native_engine = ["LARP_ENGINE", "SUSPECT_ENGINE"]
            .iter()
            .any(|key| env.get(*key).is_some_and(|engine| is_native(engine)));
        crate::truekeys::for_port(settings, id, &exe, &game_dir, native_engine)
    };
    for (key, value) in keys {
        let file;
        let value = if *value == crate::truekeys::KEYS_OFF {
            match crate::truekeys::keys_off_file(local_root) {
                Ok(path) => {
                    file = map_path(&path);
                    &file
                }
                Err(error) => {
                    progress.log(format!(
                        "The port's own keyboard mode could not be turned off for TrueKeys: {error}"
                    ));
                    continue;
                }
            }
        } else {
            *value
        };
        if native_controls {
            // The game does not start with the port's own keyboard mode beside the mod's.
            env_set(&mut env, key, value);
        } else {
            env.entry((*key).to_owned())
                .or_insert_with(|| value.to_owned());
        }
    }
    if let Some(note) = note {
        progress.log(note);
    }
    let logs = crate::store::logs_dir(local_root, settings, id);
    // Figures left by a run that was cut short.
    let _ = fs::remove_file(logs.join(crate::console::LIVE_FILE));
    let left_behind = crate::saves_ops::saves_left_behind(local_root, settings, id, &recipe);
    match crate::saves_ops::chosen_data_folder(local_root, settings, id, &recipe) {
        // Not before the player was asked: the newest saves would seem to be gone.
        Some(Ok(_)) if left_behind.is_some() => progress.log(
            "The port's own folder has newer saves than the one you picked, so it is used until you press Play in ViceLauncher and choose.",
        ),
        Some(Ok((key, data))) => {
            env_set(&mut env, &key, &map_path(&data));
            progress.log(format!("Save folder: {} (chosen by you)", data.display()));
        }
        Some(Err(reason)) => progress.log(reason),
        None => {}
    }
    add_port_env(
        &mut env,
        &recipe,
        [
            ("{game}", &game_dir),
            ("{app}", &crate::store::app_dir(local_root, settings, id)),
            ("{logs}", &logs),
        ],
        &map_path,
    );
    add_chosen_runtimes(local_root, settings, id, &recipe, &mut env, progress);
    #[cfg(not(target_os = "linux"))]
    let command_line = format!(
        "{}{}",
        exe.display(),
        if args.is_empty() {
            String::new()
        } else {
            format!(" {args}")
        }
    );
    #[cfg(target_os = "linux")]
    let command_line = format!(
        "{}{}",
        exe.display(),
        if argv.is_empty() {
            String::new()
        } else {
            format!(" {}", argv.join(" "))
        }
    );
    #[cfg(target_os = "windows")]
    let (exe, args) = if env
        .remove("VODKA_RENDERER")
        .is_some_and(|chosen| is_native(&chosen))
    {
        let nvidia = crate::score::gpu_adapters()
            .iter()
            .any(|(name, _)| name.to_ascii_uppercase().contains("NVIDIA"));
        match native_renderer(&exe, &work, &game_dir, &flags, &mut env).filter(|_| nvidia) {
            Some(native) => {
                progress.log("Starting the port's native renderer. Mods are off in it, and its first start prepares shaders for about 15 minutes.");
                native
            }
            None => {
                progress.log("The native renderer needs an NVIDIA card and version 1.1.3 or newer of the port, so the normal one starts.");
                (exe, args)
            }
        }
    } else {
        (exe, args)
    };
    stop_native_helper(&suspect_native_dir(local_root, settings, id));
    #[cfg(target_os = "windows")]
    let mut follows: Option<PathBuf> = None;
    #[cfg(target_os = "windows")]
    let (exe, args) = if env
        .remove("SUSPECT_ENGINE")
        .is_some_and(|chosen| is_native(&chosen))
    {
        let build = get_text(&state, "installedRef").unwrap_or_default();
        let program = fetch_suspect_native(local_root, settings, id, &recipe, &build, progress)?;
        let saves = match env.get("SUSPECT_DATA_DIR") {
            Some(data) => Path::new(data).join("7952987A").join("saves"),
            None => crate::saves_ops::folder_for(local_root, settings, id, Some(&recipe)),
        };
        suspect_native_env(
            &suspect_native_dir(local_root, settings, id),
            &crate::store::app_dir(local_root, settings, id),
            &game_dir,
            &saves,
            &mut env,
        )?;
        let game = game_exe
            .as_ref()
            .ok_or("Choose your game folder in Settings first.")?;
        let console = flags
            .iter()
            .find(|flag| flag.key == "--console" && flag.checked)
            .and_then(|flag| flag.value.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| format!(" --console {}", quote_arg(value)))
            .unwrap_or_default();
        progress.log("Starting Suspect Native. Its first start gets the game ready, which can take 15 minutes or more.");
        follows = Some(program.clone());
        (program, format!("run \"{}\"{console}", game.display()))
    } else {
        (exe, args)
    };
    #[cfg(not(target_os = "windows"))]
    if settings.boolean(crate::frames::SETTING, true) {
        crate::frames::prepare(&logs, &mut env);
    }
    let report_env: Vec<(String, String)> = env
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    #[allow(unused_mut)]
    let mut proton_plan: Option<crate::proton::LaunchPlan> = None;
    #[cfg(target_os = "linux")]
    let protons = if use_proton {
        crate::proton::discover()
    } else {
        Vec::new()
    };
    #[cfg(target_os = "linux")]
    let plan_proton = || -> Result<crate::proton::LaunchPlan, String> {
        let port_root = crate::store::port_dir(local_root, settings, id);
        let workspace_root = port_root.parent().map(Path::to_path_buf);
        let game_folder = settings.game_folder().map(crate::store::expand_env);
        let game_folder = game_folder.as_deref().map(Path::new);
        let mut plan = crate::proton::build_proton_command(
            &exe,
            &argv,
            settings,
            &port_root,
            &work,
            game_folder,
            workspace_root.as_deref(),
            &env,
            Some(&protons),
            None,
            None,
        )?;
        for note in &plan.notes {
            progress.log(note);
        }
        let base_path = plan.env.get("PATH").map(String::as_str);
        let path = crate::proton::tool_path(base_path);
        if !path.is_empty() {
            plan.env.insert("PATH".to_owned(), path);
        }
        progress.log(format!("Runtime: {}", plan.label()));
        Ok(plan)
    };
    #[cfg(target_os = "linux")]
    if use_proton {
        proton_plan = Some(plan_proton()?);
    }

    crate::carry_saves::before_play(local_root, settings, catalog, id, progress)?;
    crate::saves_ops::sync_before_play(local_root, settings, catalog, id, progress);
    sync_shared_saves(local_root, settings, catalog, id, false, |line| {
        progress.log(line);
    });
    if settings.boolean("autoSaveBackups", true) && settings.boolean("autoSaveBefore", true) {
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

    let _ = fs::create_dir_all(&logs);
    let log_path = logs.join("launch.log");
    let log_start = fs::metadata(&log_path).map(|meta| meta.len()).unwrap_or(0);
    let mut log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|error| format!("{}: {error}", log_path.display()))?;
    #[cfg(not(target_os = "linux"))]
    let (program, launch_args) = script_host(&exe.to_string_lossy(), &args);
    #[cfg(not(target_os = "linux"))]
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
    #[cfg(target_os = "linux")]
    let _ = writeln!(
        log_file,
        "\n> {}{}",
        exe.display(),
        if argv.is_empty() {
            String::new()
        } else {
            format!(" {}", argv.join(" "))
        }
    );

    if without_mods {
        match crate::mods_actions::park_mods(local_root, settings, id) {
            Ok(token) if !token.trim().is_empty() => {
                progress.log(format!("Starting without mods: {token}"));
            }
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    if let Some(test) = &test
        && let Err(error) = (test.place)()
    {
        put_mods_back(local_root, settings, id, progress);
        return Err(error);
    }

    // Always live while a port runs: the console reads it even when reports are off.
    let rig = crate::score::detect_rig(settings.string("gpuAdapter"));
    let native = plays_native(local_root, settings, id, &recipe) == Some(true);
    let mut console_build = get_text(&state, "installedRef")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| phase.clone());
    if native {
        console_build.push_str(crate::board::NATIVE_BUILD);
    }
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
    let port_gpu = catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
        .map(|runner| runner.gpu.join("/"))
        .filter(|gpu| !gpu.trim().is_empty())
        .unwrap_or_else(|| machine_gpu.clone());
    crate::console::begin(
        local_root,
        settings,
        id,
        &port_name,
        &console_build,
        &machine_gpu,
        &port_gpu,
        &cpu_display_name(),
        f64::from(rig.ram_gb),
        f64::from(rig.vram_gb),
    );

    // Record this launch in the Play screen's recent list.
    let mut recent: Vec<String> = settings
        .recent_ports()
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    recent.retain(|value| !value.eq_ignore_ascii_case(id));
    recent.insert(0, id.to_owned());
    recent.truncate(4);
    let previous: Vec<String> = settings
        .recent_ports()
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    if recent != previous {
        let _ = crate::store::set_setting(local_root, "recentPorts", json!(recent));
    }

    #[cfg(target_os = "linux")]
    while let Some(plan) = proton_plan.as_mut() {
        let Err(error) = prepare_prefix(plan, &work, progress) else {
            break;
        };
        progress.log(&error);
        let next = if crate::proton::try_another(settings, plan, &protons) {
            progress.log("Trying the next Proton on this PC.");
            plan_proton()
        } else {
            Err(error)
        };
        match next {
            Ok(next) => proton_plan = Some(next),
            Err(error) => {
                crate::console::finish(-1);
                if without_mods {
                    put_mods_back(local_root, settings, id, progress);
                }
                return Err(error);
            }
        }
    }

    #[cfg(target_os = "linux")]
    let mut command = if let Some(plan) = &proton_plan
        && let Some(program) = plan.argv.first()
    {
        let mut command = Command::new(program);
        command.args(&plan.argv[1..]);
        command.current_dir(&work).envs(&plan.env);
        command
    } else {
        let mut command = Command::new(&exe);
        command.args(&argv);
        let mut native_env = env.clone();
        let path = crate::proton::tool_path(None);
        if !path.is_empty() {
            native_env.insert("PATH".to_owned(), path);
        }
        command.current_dir(&work).envs(&native_env);
        command
    };
    #[cfg(not(target_os = "linux"))]
    let mut command = {
        let mut command = command_for(&program, &launch_args);
        command.current_dir(&work).envs(&env);
        command
    };
    vl_platform::isolate_process_group(&mut command);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            crate::console::finish(-1);
            if without_mods {
                put_mods_back(local_root, settings, id, progress);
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
    let stopping = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = registry().lock() {
        map.insert(
            registry_key(id),
            RunningEntry {
                pid,
                alive: alive.clone(),
                stopping: stopping.clone(),
                proton_plan: proton_plan.clone(),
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
            ("runs", json!(old_runs + i64::from(test.is_none()))),
            (
                "lastRunUtc",
                match &test {
                    Some(_) => state.get("lastRunUtc").cloned().unwrap_or_default(),
                    None => Value::String(crate::store::now_iso()),
                },
            ),
            ("pid", json!(pid)),
            (
                "pidStarted",
                process_info(pid).map_or(Value::Null, |(started, _)| json!(started)),
            ),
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
            put_mods_back(local_root, settings, id, progress);
        }
        return Err(error);
    }

    if test.is_some() {
        // Some ports slow down behind other windows.
        vl_platform::focus_game_window(pid);
    } else {
        let _ = progress
            .sender()
            .send(crate::progress::AppEvent::LaunchStarted {
                port: id.to_owned(),
                pid,
            });

        crate::board::set_playing(Some(crate::board::Playing {
            id: id.to_owned(),
            name: port_name.clone(),
            gpu: port_gpu.clone(),
            playtime: state
                .get("playtimeSeconds")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            native,
        }));
    }

    let waiter = Waiter {
        local_root: local_root.to_path_buf(),
        settings: settings.clone(),
        catalog: catalog.clone(),
        port_id: id.to_owned(),
        port_name: port_name.clone(),
        port_gpu: port_gpu.clone(),
        key: registry_key(id),
        pid,
        started: Instant::now(),
        alive,
        stopping,
        _session: session,
        without_mods,
        progress: progress.clone(),
        readers,
        log_path,
        log_start,
        proton_plan,
        command: command_line,
        env: report_env,
        game_exe_for_retry: game_exe_text.clone(),
        native,
        test: test.is_some(),
        #[cfg(target_os = "windows")]
        follows,
    };
    thread::spawn(move || waiter.wait_for(child));

    Ok(format!("{id} started."))
}

/// Puts parked mods back, or says where they are when that fails.
fn put_mods_back(local_root: &Path, settings: &Settings, port_id: &str, progress: &Reporter) {
    if let Err(error) = crate::mods_actions::unpark_mods(local_root, settings, port_id) {
        progress.log(error);
    }
}

/// The exit code, or the negative signal number for a game that Linux ended.
fn exit_code_of(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return -signal;
        }
    }
    status.code().unwrap_or(-1)
}

/// Lets Proton make or update the port's prefix, where that is still to be done. After a failure
/// the prefix is as it was before.
#[cfg(target_os = "linux")]
fn prepare_prefix(
    plan: &mut crate::proton::LaunchPlan,
    work: &Path,
    progress: &Reporter,
) -> Result<(), String> {
    let (Some(setup), Some(compatdata)) = (plan.setup_argv.clone(), plan.compatdata.clone()) else {
        return Ok(());
    };
    let Some(program) = setup.first() else {
        return Ok(());
    };
    let proton_name = plan
        .proton
        .as_ref()
        .map_or_else(|| "Proton".to_owned(), |proton| proton.name.clone());
    progress.progress(
        None,
        format!("Preparing the Proton prefix with {proton_name} (once per Proton version)…"),
    );
    let pfx = compatdata.join("pfx");
    let run = || -> Result<i32, String> {
        let code = run_argv_streaming(program, &setup[1..], work, &plan.env, |line| {
            progress.log(line);
        })?;
        // 3 is "path not found" from the cmd.exe inside the prefix: it could not write down the
        // settings, but it ran, so the prefix itself is there.
        let made = pfx.join("system.reg").is_file()
            && pfx.join("drive_c/windows/system32/kernel32.dll").exists();
        Ok(if code == 3 && made { 0 } else { code })
    };
    let mut old_prefix: Option<PathBuf> = None;
    let mut result = run();
    if !matches!(result, Ok(0)) && pfx.is_dir() {
        progress.log("The Proton prefix could not be upgraded; resetting it and trying once more…");
        old_prefix = Some(set_prefix_aside(&pfx)?);
        result = run();
    }
    if !matches!(result, Ok(0)) {
        if pfx.is_dir() {
            let _ = remove_tree(&pfx);
        }
        restore_prefix(old_prefix, &pfx);
        let code = result?;
        return Err(format!(
            "{proton_name} could not create its prefix (exit code {code}). Its Proton files may be incomplete: verify or reinstall it in Steam, or pick another Proton in Settings, under Runtime. See the log."
        ));
    }
    if let Some(old) = &old_prefix {
        let users = |prefix: &Path| prefix.join("drive_c").join("users");
        match copy_prefix_users(&users(old), &users(&pfx)) {
            Ok(()) => {
                let _ = remove_tree(old);
                progress.log("Saves and settings moved into the new Proton prefix.");
            }
            Err(error) => progress.log(format!(
                "Could not move everything into the new Proton prefix ({error}). The old one is kept at {}.",
                old.display()
            )),
        }
    }
    if !crate::proton::mark_prefix_ready(plan)
        && let Some(classic) = plan.classic_argv.clone()
    {
        progress.log(
            "Could not read Proton's DLL overrides; launching through steam.exe this time (the port's own output is not shown).",
        );
        plan.argv = classic;
    }
    Ok(())
}

/// Moves a Proton prefix out of the way instead of deleting it: most ports keep their saves inside.
#[cfg(target_os = "linux")]
fn set_prefix_aside(pfx: &Path) -> Result<PathBuf, String> {
    let aside = pfx.with_file_name(format!("pfx.broken-{}", crate::store::now_unix()));
    fs::rename(pfx, &aside).map_err(|error| format!("{}: {error}", pfx.display()))?;
    Ok(aside)
}

#[cfg(target_os = "linux")]
fn restore_prefix(aside: Option<PathBuf>, pfx: &Path) {
    if let Some(aside) = aside {
        let _ = fs::rename(aside, pfx);
    }
}

/// Copies the user folders (saves, settings, mods in AppData) from a replaced prefix. Links are
/// skipped: Proton makes its own to the real home folder.
#[cfg(target_os = "linux")]
fn copy_prefix_users(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            // Where the new prefix links this folder to the real home, the files are already there.
            if !fs::symlink_metadata(&target).is_ok_and(|meta| meta.file_type().is_symlink()) {
                copy_prefix_users(&entry.path(), &target)?;
            }
        } else if kind.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn cpu_display_name() -> String {
    crate::score::cpu_name()
}

struct Waiter {
    local_root: PathBuf,
    settings: Settings,
    catalog: Catalog,
    port_id: String,
    port_name: String,
    port_gpu: String,
    key: String,
    pid: u32,
    started: Instant,
    alive: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    /// Released when this waiter is done, after the reports and backups.
    _session: SessionClaim,
    without_mods: bool,
    progress: Reporter,
    readers: Vec<thread::JoinHandle<()>>,
    log_path: PathBuf,
    log_start: u64,
    proton_plan: Option<crate::proton::LaunchPlan>,
    command: String,
    env: Vec<(String, String)>,
    game_exe_for_retry: Option<String>,
    native: bool,
    /// A run of the graphics test, which is no play session.
    test: bool,
    /// A program that ends while the game it started goes on.
    #[cfg(target_os = "windows")]
    follows: Option<PathBuf>,
}

/// The port's program when it is not where the recipe says: the one whose name is most like
/// `expected`, never the game's own.
fn find_port_executable(port: &Path, expected: &Path) -> Option<PathBuf> {
    if !port.is_dir() {
        return None;
    }
    // Recipes write Windows paths, which Linux does not split.
    let expected = expected.to_string_lossy().to_ascii_lowercase();
    let expected = expected.rsplit(['/', '\\']).next().unwrap_or("");
    let expected = expected.trim_end_matches(".exe");
    const NOISE: [&str; 7] = [
        "unins",
        "vcredist",
        "vc_redist",
        "unitycrash",
        "crashreport",
        "dxsetup",
        "dotnet",
    ];
    let mut best: Option<(i32, u64, PathBuf)> = None;
    // Windows' own programs in the port's Proton folder, and the version before this one.
    let not_here = [
        "compatdata",
        crate::previous::FOLDER,
        crate::previous::STAGE,
    ]
    .map(|folder| port.join(folder));
    for path in all_files(port) {
        if not_here.iter().any(|folder| path.starts_with(folder)) {
            continue;
        }
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if NOISE.iter().any(|noise| name.contains(noise))
            || KNOWN_GAME_EXES
                .iter()
                .any(|game| name.eq_ignore_ascii_case(game))
        {
            continue;
        }
        let mut score = 0;
        let stem = name.trim_end_matches(".exe");
        if expected.len() > 2 && (stem.contains(expected) || expected.contains(stem)) {
            score += 6;
        }
        if name.contains("engine") {
            score += 4;
        }
        if name.contains("play") {
            score += 3;
        }
        if name.contains("victory") || name.contains("kelvar") || name.contains("dexnom") {
            score += 2;
        }
        if name == "kelvaroq.exe" || name == "setup.exe" {
            score -= 3;
        }
        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let better = match &best {
            None => true,
            Some((best_score, best_size, _)) => {
                score > *best_score || (score == *best_score && size > *best_size)
            }
        };
        if better {
            best = Some((score, size, path));
        }
    }
    best.map(|(_, _, path)| path)
}

#[allow(clippy::too_many_arguments)]
fn write_run_report(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    name: &str,
    exit_code: i32,
    elapsed_secs: f64,
    command: &str,
    env: &[(String, String)],
    classification: &str,
    tail: &str,
) -> String {
    let dir = crate::store::reports_dir(local_root, settings);
    if fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let safe: String = id
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let iso = crate::store::now_iso();
    let digits: String = iso.chars().filter(char::is_ascii_digit).collect();
    let stamp = if digits.len() >= 14 {
        format!("{}-{}", &digits[0..8], &digits[8..14])
    } else {
        crate::store::now_unix().to_string()
    };
    let path = dir.join(format!("{safe}-{stamp}.txt"));
    let mut text = String::new();
    text.push_str(&format!("{name} · run report\n"));
    text.push_str(&format!(
        "when:       {}\n",
        iso.replace('T', " ").replace('Z', "")
    ));
    text.push_str(&format!("exit code:  {exit_code}\n"));
    text.push_str(&format!("ran for:    {elapsed_secs:.0} s\n"));
    text.push_str(&format!("result:     {classification}\n"));
    text.push_str(&format!("command:    {command}\n"));
    if !env.is_empty() {
        text.push_str("environment (may contain values you typed into a preset):\n");
        let mut sorted = env.to_vec();
        sorted.sort_by_key(|pair| pair.0.to_ascii_lowercase());
        for (key, value) in sorted {
            text.push_str(&format!("  {key}={value}\n"));
        }
    }
    text.push_str("\nlast output:\n");
    text.push_str(tail);
    if fs::write(&path, text).is_ok() {
        path.to_string_lossy().into_owned()
    } else {
        String::new()
    }
}

impl Waiter {
    fn wait_for(self, mut child: Child) {
        let status = child.wait();
        #[allow(unused_mut)]
        let mut exit_code = status.map_or(-1, exit_code_of);
        #[cfg(target_os = "windows")]
        let left_behind = self.follows.is_some();
        #[cfg(not(target_os = "windows"))]
        let left_behind = false;
        #[cfg(target_os = "windows")]
        if let Some(starter) = self.follows.as_deref().filter(|_| exit_code == 0) {
            exit_code = wait_for_native_game(starter).unwrap_or(0);
        }
        // Drain the piped output so the last lines and frame readings land before the session closes.
        // What such a starter leaves running can hold the pipes long after the game.
        for reader in self.readers.into_iter().filter(|_| !left_behind) {
            let _ = reader.join();
        }
        if let Some(plan) = &self.proton_plan {
            crate::proton::kill_wineserver(plan);
        }
        let elapsed = self.started.elapsed();
        let user_stopped = self.stopping.load(Ordering::SeqCst);
        let output = fs::File::open(&self.log_path)
            .ok()
            .and_then(|mut file| {
                file.seek(SeekFrom::Start(self.log_start)).ok()?;
                // Ports print paths and names in the PC's own code page as well as UTF-8.
                let mut bytes = Vec::new();
                let _ = file.read_to_end(&mut bytes);
                Some(String::from_utf8_lossy(&bytes).into_owned())
            })
            .unwrap_or_default();

        let current = crate::store::load_state(&self.local_root, &self.settings, &self.port_id);
        let current_pid = current.get("pid").and_then(Value::as_u64);
        if current_pid.is_none() || current_pid == Some(self.pid as u64) {
            let previous = current
                .get("playtimeSeconds")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let played = if self.test {
                0
            } else {
                elapsed.as_secs() as i64
            };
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
            if !self.test {
                crate::board::report_playtime(
                    &self.local_root,
                    &self.settings,
                    crate::board::Playing {
                        id: self.port_id.clone(),
                        name: self.port_name.clone(),
                        gpu: self.port_gpu.clone(),
                        playtime: previous + played,
                        native: self.native,
                    },
                    played,
                );
            }
        }

        crate::board::set_playing(None);
        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut map) = registry().lock()
            && map
                .get(&self.key)
                .is_some_and(|entry| entry.pid == self.pid)
        {
            map.remove(&self.key);
        }
        crate::console::finish(exit_code);

        // A port that wrote through a hardlink changed the game folder: report it once and refresh.
        let state_after = crate::store::load_state(&self.local_root, &self.settings, &self.port_id);
        if let Some(game_root) = state_after
            .get("gameRoot")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|root| !root.is_empty())
        {
            let stamps: Vec<FileStamp> = serde_json::from_value(
                state_after
                    .get("snapshot")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            )
            .unwrap_or_default();
            if !stamps.is_empty() {
                let changed = verify_game_folder(Path::new(game_root), &stamps);
                if !changed.is_empty() {
                    self.progress.log(format!(
                        "WARNING: {} changed since the last check: {}",
                        count_text(changed.len(), "game file"),
                        changed
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    if let Ok(snapshot) = serde_json::to_value(snapshot_dir(Path::new(game_root))) {
                        let _ = update_state(
                            &self.local_root,
                            &self.settings,
                            &self.port_id,
                            &[("snapshot", snapshot)],
                        );
                    }
                }
            }
        }
        let failure = if exit_code == 0 {
            None
        } else {
            Some(crate::failure::classify(exit_code, &output))
        };
        let classification = if user_stopped {
            "stopped by you".to_owned()
        } else if let Some(failure) = &failure {
            failure.reason.clone()
        } else {
            "exited normally".to_owned()
        };
        let report = write_run_report(
            &self.local_root,
            &self.settings,
            &self.port_id,
            &self.port_name,
            exit_code,
            elapsed.as_secs_f64(),
            &self.command,
            &self.env,
            &classification,
            &crate::failure::tail(&output, 300),
        );
        if !report.is_empty() {
            self.progress.log(format!("Run report: {report}"));
        }
        let _ = &self.game_exe_for_retry;
        // The options of a test are not the player's.
        if !self.test
            && let Some(recipe) = crate::store::recipe_for_id(&self.catalog, &self.port_id)
        {
            match crate::port_settings::take_menu_changes(
                &self.local_root,
                &self.settings,
                &self.port_id,
                &recipe,
            ) {
                Ok(0) => {}
                Ok(count) => self.progress.log(format!(
                    "{} from the port's own menu taken over.",
                    count_text(count, "setting")
                )),
                Err(error) => self
                    .progress
                    .log(format!("Could not read the port's own settings: {error}")),
            }
        }

        sync_shared_saves(
            &self.local_root,
            &self.settings,
            &self.catalog,
            &self.port_id,
            true,
            |line| self.progress.log(line),
        );
        if self.settings.boolean("autoSaveBackups", true)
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
            put_mods_back(
                &self.local_root,
                &self.settings,
                &self.port_id,
                &self.progress,
            );
        }
        if self.test {
            return;
        }
        let _ = self
            .progress
            .sender()
            .send(crate::progress::AppEvent::PortExited {
                port: self.port_id.clone(),
                elapsed_secs: elapsed.as_secs(),
                tried_mods: !self.without_mods
                    && (elapsed.as_secs() >= 60 || (exit_code != 0 && !user_stopped)),
            });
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
        // Closing the game of a test ends the whole test.
        crate::best_settings::cancel();
        // Set before the kill: the waiter wakes the moment the game dies and must already know that
        // this was the user, not a crash. It also writes the port's final state.
        entry.stopping.store(true, Ordering::SeqCst);
        let mut pids = vec![entry.pid];
        let local_root = vl_platform::app_local_root();
        pids.extend(processes_of(
            &local_root,
            &crate::store::load_settings(&local_root),
            id,
        ));
        if let Err(error) = vl_platform::stop_processes(&pids) {
            entry.stopping.store(false, Ordering::SeqCst);
            crate::console::clear_stopping(id);
            return Err(error);
        }
        if let Some(plan) = &entry.proton_plan {
            crate::proton::kill_wineserver(plan);
        }
        entry.alive.store(false, Ordering::SeqCst);
        return Ok(format!("{id} was closed."));
    }

    // Started by a desktop shortcut or by a launcher that has since closed.
    let local_root = vl_platform::app_local_root();
    let settings = crate::store::load_settings(&local_root);
    let state = crate::store::load_state(&local_root, &settings, id);
    let port = crate::store::port_dir(&local_root, &settings, id);
    let mut pids = processes_of(&local_root, &settings, id);
    pids.extend(live_saved_pid(&state, &port));
    let ran = !pids.is_empty();
    if ran {
        vl_platform::stop_processes(&pids)?;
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
    Ok(if ran {
        format!("{id} was closed.")
    } else {
        format!("{id} had already closed.")
    })
}

fn processes_of(local_root: &Path, settings: &Settings, id: &str) -> Vec<u32> {
    let mut pids = port_processes(&crate::store::port_dir(local_root, settings, id));
    if let Some(own) = crate::store::own_copy(settings, id) {
        // Between the game's files, only the port's own program is the port.
        pids.extend(port_processes(if own.is_shared(settings) {
            &own.program
        } else {
            &own.folder
        }));
    }
    pids
}

/// Processes that run a program out of this port's folder, or inside its Proton prefix. A port
/// often starts the real game from a small program that ends right away, so the id the launcher
/// started is not always the game.
fn port_processes(port_dir: &Path) -> Vec<u32> {
    if port_dir.as_os_str().is_empty() || !port_dir.exists() {
        return Vec::new();
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let real = fs::canonicalize(port_dir).unwrap_or_else(|_| port_dir.to_path_buf());
        let prefix = port_dir.join("compatdata");
        let prefix = prefix.as_os_str().as_bytes();
        let Ok(entries) = fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse::<u32>().ok()?;
                let ours = fs::read_link(entry.path().join("exe"))
                    .is_ok_and(|exe| exe.starts_with(&real) || exe.starts_with(port_dir))
                    || fs::read(entry.path().join("environ")).is_ok_and(|env| {
                        env.split(|byte| *byte == 0).any(|pair| {
                            [&b"STEAM_COMPAT_DATA_PATH="[..], &b"WINEPREFIX="[..]]
                                .iter()
                                .any(|key| {
                                    pair.strip_prefix(*key)
                                        .and_then(|value| value.strip_prefix(prefix))
                                        .is_some_and(|rest| {
                                            matches!(rest.first(), None | Some(b'/'))
                                        })
                                })
                        })
                    });
                ours.then_some(pid)
            })
            .collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let lower = |path: &Path| {
            PathBuf::from(
                path.to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .to_ascii_lowercase(),
            )
        };
        let folders = [
            lower(port_dir),
            fs::canonicalize(port_dir).map_or_else(|_| lower(port_dir), |path| lower(&path)),
        ];
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            ProcessRefreshKind::new().with_exe(UpdateKind::Always),
        );
        system
            .processes()
            .iter()
            .filter(|(_, process)| {
                process.exe().is_some_and(|exe| {
                    let exe = lower(exe);
                    folders.iter().any(|folder| exe.starts_with(folder))
                })
            })
            .map(|(pid, _)| pid.as_u32())
            .collect()
    }
}

/// The start time of a live process, or `None` when nothing has that id.
fn process_info(pid: u32) -> Option<(u64, Option<PathBuf>)> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        ProcessRefreshKind::new().with_exe(UpdateKind::Always),
    );
    let process = system.process(pid)?;
    Some((
        process.start_time(),
        process.exe().map(std::path::Path::to_path_buf),
    ))
}

/// The game process recorded in state.json, if it is still that process. Ids are reused, above all
/// after a restart, so the start time (or the program's folder, for older states) has to match.
pub(crate) fn live_saved_pid(state: &Value, port_dir: &Path) -> Option<u32> {
    let pid = state
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|pid| u32::try_from(pid).ok())
        .filter(|pid| *pid > 0)?;
    let (started, exe) = process_info(pid)?;
    let same = match state.get("pidStarted").and_then(Value::as_u64) {
        Some(recorded) => recorded.abs_diff(started) <= 2,
        None => {
            let port = fs::canonicalize(port_dir).unwrap_or_else(|_| port_dir.to_path_buf());
            exe.is_some_and(|exe| fs::canonicalize(&exe).unwrap_or(exe).starts_with(port))
        }
    };
    same.then_some(pid)
}

/// True when this port runs, also when another ViceLauncher process started it.
pub fn is_running_anywhere(local_root: &Path, settings: &Settings, port_id: &str) -> bool {
    is_running(port_id) || {
        let id = port_id.trim();
        let state = crate::store::load_state(local_root, settings, id);
        state_phase(&state) == "Running"
            && live_saved_pid(&state, &crate::store::port_dir(local_root, settings, id)).is_some()
    }
}

/// The one play session this process may have: from the start of a launch until the finished game's
/// reports, shared saves and backup are written.
struct SessionClaim;

fn session_slot() -> &'static Mutex<Option<String>> {
    static SLOT: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

impl SessionClaim {
    fn take(port_id: &str) -> Result<Self, String> {
        let mut slot = session_slot()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(other) = slot.as_deref() {
            return Err(if is_running(other) {
                format!("{other} is already running. Stop it first.")
            } else {
                format!("{other} is still being started or closed. Try again in a moment.")
            });
        }
        *slot = Some(port_id.trim().to_owned());
        Ok(Self)
    }
}

impl Drop for SessionClaim {
    fn drop(&mut self) {
        *session_slot()
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    }
}

/// True from the start of a launch until everything after the game's exit is written.
pub fn session_open() -> bool {
    session_slot()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .is_some()
}

/// Ends everything this process has going before the launcher closes: installs are cancelled, a
/// running port is stopped, and both get up to `wait` to write their state, reports and backups.
pub fn shutdown(wait: Duration) {
    let installs: Vec<Arc<InstallCancel>> = install_cancels()
        .lock()
        .map(|map| map.values().cloned().collect())
        .unwrap_or_default();
    for install in &installs {
        install.cancel();
    }
    let running: Vec<String> = registry()
        .lock()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    for id in running {
        let _ = stop(&id);
    }
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline && (session_open() || any_installing()) {
        thread::sleep(Duration::from_millis(50));
    }
}

/// True while an install or update of any port runs in this process.
pub fn any_installing() -> bool {
    install_cancels().lock().is_ok_and(|map| !map.is_empty())
}

pub(crate) fn is_installing(port_id: &str) -> bool {
    install_cancels()
        .lock()
        .is_ok_and(|map| map.contains_key(&registry_key(port_id)))
}

pub fn is_running(port_id: &str) -> bool {
    registry().lock().is_ok_and(|map| {
        map.get(&registry_key(port_id))
            .is_some_and(|entry| entry.alive.load(Ordering::SeqCst))
    })
}

/// True while any port process started by this launcher is running.
pub fn any_running() -> bool {
    registry()
        .lock()
        .is_ok_and(|map| map.values().any(|entry| entry.alive.load(Ordering::SeqCst)))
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
    if crate::store::own_copy(settings, id).is_some() {
        return Ok(
            "this port uses the game folder itself, so there are no links to repair.".to_owned(),
        );
    }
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
    let truekeys = !crate::mods_actions::native_controls_on(local_root, settings, id);
    let (refreshed, _) = refresh_game_links(&game_root, &game_dir, truekeys);
    let result = link_game_files(
        &game_root,
        &game_dir,
        &recipe.writable,
        &InstallCancel::default(),
        &mut |done, total| {
            progress.progress(
                Some(done as f64 * 100.0 / total.max(1) as f64),
                format!("Linking game files, {done} of {total}"),
            );
        },
    )?;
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
        "Repair: linked {}, copied {}, skipped {}.",
        count_text(refreshed + result.linked + result.symlinked, "missing file"),
        result.copied,
        result.skipped
    ));
    let relinked = refreshed + result.linked + result.symlinked;
    let mut message = if relinked == 0 && result.copied == 0 && result.skipped == 0 {
        "every game file for this port is already in place.".to_owned()
    } else {
        format!(
            "re-linked {relinked} and copied {}.",
            count_text(result.copied, "missing file")
        )
    };
    if result.skipped > 0 {
        message.push_str(&format!(
            " {} could not be linked; check that nothing else is using them.",
            count_text(result.skipped, "file")
        ));
    }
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
    let game = settings
        .game_folder()
        .map(crate::store::expand_env)
        .unwrap_or_default();
    let port_root = crate::store::port_dir(local_root, settings, id);
    let args = args
        .replace("{game}", game.trim())
        .replace("{port}", &port_root.to_string_lossy());
    let mut env = parse_shader_env(&env_text);
    let mut args = args;
    if recipe.extra.contains_key("launchEnv") {
        // The engine only finds these shaders again when it is started the same way.
        let options = crate::store::load_options(local_root, settings, id);
        let cached = crate::store::effective_flags(local_root, settings, id, recipe);
        let flags = resolve_flags(&cached, &options);
        if let Some(console) = flags
            .iter()
            .find(|flag| flag.key == "--console" && flag.checked)
            .and_then(|flag| flag.value.as_deref())
            .filter(|value| !value.trim().is_empty())
        {
            args = format!("{args} --console {console}");
        }
        for (key, value) in launch_env(settings, recipe, &flags, &prefs) {
            env.entry(key).or_insert(value);
        }
        add_port_env(
            &mut env,
            recipe,
            [
                ("{game}", Path::new(game.trim())),
                ("{app}", &crate::store::app_dir(local_root, settings, id)),
                ("{logs}", &crate::store::logs_dir(local_root, settings, id)),
            ],
            &|path| path.to_string_lossy().into_owned(),
        );
    }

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
    if let Some(own) = crate::store::own_copy(settings, port_id) {
        vl_platform::open_path(&own.folder)?;
        return Ok(own.folder.to_string_lossy().into_owned());
    }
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

/// Takes the finished lines out of `pending`. A program that redraws one line ends it with a
/// carriage return; those are only kept when they say how far it is.
fn take_lines(pending: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(at) = pending
        .iter()
        .position(|byte| matches!(byte, b'\n' | b'\r'))
    {
        let redraw = pending[at] == b'\r' && pending.get(at + 1) != Some(&b'\n');
        let text = String::from_utf8_lossy(&pending[..at]).into_owned();
        let step = redraw && step_of(&text).is_some();
        if redraw && !step && at + 1 == pending.len() {
            // Whether this is a redraw or half of a line end shows with the next byte.
            break;
        }
        let end = if pending[at] == b'\r' && !redraw {
            at + 2
        } else {
            at + 1
        };
        pending.drain(..end);
        if !redraw || step {
            lines.push(text.trim_start_matches("\u{1b}[K").to_owned());
        }
    }
    lines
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
                    for line in take_lines(&mut pending) {
                        let _ = tx.send(line);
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
    cancel: Option<&InstallCancel>,
    mut on_line: impl FnMut(String),
) -> Result<i32, String> {
    if let Some(cancel) = cancel {
        cancel.check()?;
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.envs(crate::net::proxy_env());
    // cargo only says how far it is on a terminal, unless it is told to.
    command
        .env("CARGO_TERM_PROGRESS_WHEN", "always")
        .env("CARGO_TERM_PROGRESS_WIDTH", "100");
    vl_platform::isolate_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    let pid = child.id();
    if let Some(cancel) = cancel {
        cancel.set_child(pid);
        if cancel.is_cancelled() {
            let _ = vl_platform::stop_process_tree(pid);
        }
    }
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
    let status = child.wait();
    if let Some(cancel) = cancel {
        cancel.clear_child();
        if cancel.is_cancelled() {
            return Err(INSTALL_CANCELLED.to_owned());
        }
    }
    let status = status.map_err(|error| format!("{program}: {error}"))?;
    Ok(status.code().unwrap_or(-1))
}

#[allow(dead_code)]
fn run_argv_streaming(
    program: &str,
    argv: &[String],
    workdir: &Path,
    env: &BTreeMap<String, String>,
    on_line: impl FnMut(String),
) -> Result<i32, String> {
    run_argv_streaming_cancellable(program, argv, workdir, env, None, on_line)
}

fn run_argv_streaming_cancellable(
    program: &str,
    argv: &[String],
    workdir: &Path,
    env: &BTreeMap<String, String>,
    cancel: Option<&InstallCancel>,
    on_line: impl FnMut(String),
) -> Result<i32, String> {
    let mut command = vl_platform::command(program);
    command.args(argv).current_dir(workdir).envs(env);
    wait_with_streamed_output(command, program, cancel, on_line)
}

fn run_argv_streaming_raw(
    program: &str,
    args: &str,
    workdir: &Path,
    env: &BTreeMap<String, String>,
    on_line: impl FnMut(String),
) -> Result<i32, String> {
    run_argv_streaming_raw_cancellable(program, args, workdir, env, None, on_line)
}

fn run_argv_streaming_raw_cancellable(
    program: &str,
    args: &str,
    workdir: &Path,
    env: &BTreeMap<String, String>,
    cancel: Option<&InstallCancel>,
    on_line: impl FnMut(String),
) -> Result<i32, String> {
    let mut command = command_for(program, args);
    command.current_dir(workdir).envs(env);
    wait_with_streamed_output(command, program, cancel, on_line)
}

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
    fn parts_are_joined_and_the_backup_is_used_when_they_are_wrong() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", server.local_addr().unwrap());
        thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                let mut request = [0_u8; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).into_owned();
                let body = match request.split(' ').nth(1).unwrap_or("") {
                    "/a.001" => "makers",
                    "/a.002" => " copy",
                    "/backup.bin" => "makers copy",
                    _ => "wrong",
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let root = std::env::temp_dir().join(format!("vl-parts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let whole = root.join("whole");
        fs::write(&whole, "makers copy").unwrap();
        let settings = Settings::parse(r#"{"virusCheck":false}"#).unwrap();
        let (tx, _events) = mpsc::channel();
        let reporter = Reporter::new(tx, "test", None);
        let mut recipe = Recipe::default();
        recipe.source.url = format!("{host}/backup.bin");
        recipe.source.sha256 = sha256_file(&whole).unwrap();
        for (id, second, backup_used) in [("good", "a.002", false), ("bad", "b.002", true)] {
            recipe.source.extra.insert(
                "parts".to_owned(),
                json!([format!("{host}/a.001"), format!("{host}/{second}")]),
            );
            let log_path = root.join(id);
            let mut log = InstallLog::new(&reporter, &log_path);
            let (file, name) = fetch_url_archive(&root, &settings, id, &recipe, &mut log).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), "makers copy");
            assert_eq!(name, "backup.bin");
            assert!(!file.with_extension("part").exists());
            assert_eq!(
                fs::read_to_string(&log_path)
                    .unwrap()
                    .contains("backup copy"),
                backup_used
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn build_scripts_that_compile_shaders_are_found() {
        let root = std::env::temp_dir().join(format!("vl-names-dxc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let script = "fn main() { std::env::var_os(\"DXC\"); }";
        std::fs::create_dir_all(root.join("target/x")).unwrap();
        std::fs::create_dir_all(root.join("apps/larp")).unwrap();
        std::fs::write(root.join("build.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("target/x/build.rs"), script).unwrap();
        assert!(!super::build_names_dxc(&root, 4));
        std::fs::write(root.join("apps/larp/build.rs"), script).unwrap();
        assert!(super::build_names_dxc(&root, 4));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_of_another_git_host_has_no_github_fallback() {
        assert!(mirror_fallbacks("https://git.gtahub.st/github/git.vodka.build--skuza--vodka/releases/download/v0.9.2/vodka-win64.zip").is_empty());
    }

    #[test]
    fn a_failed_build_names_its_error_and_not_the_warnings() {
        let mut why = BuildError::default();
        for line in [
            "warning: unused dependency",
            "error: linking with `gcc` failed: exit code: 1",
            "  = note: x.o: undefined reference to `IID_IUnknown'",
            "error: could not compile `vodka`",
        ] {
            why.read(line);
        }
        assert_eq!(
            why.message(101),
            "cargo exited with 101. See the log.\nerror: linking with `gcc` failed: exit code: 1\n= note: x.o: undefined reference to `IID_IUnknown'"
        );
    }

    #[test]
    fn a_failed_link_says_what_the_linker_said() {
        let read = |lines: &[&str]| {
            let mut why = BuildError::default();
            lines.iter().for_each(|line| why.read(line));
            why
        };
        let why = read(&[
            "error: linking with `gcc.exe` failed: exit code: 1",
            "  = note: C:/mingw64/bin/ld.exe: warning: section below image base",
            "  = note: C:/mingw64/bin/ld.exe: cannot find -lwindows: No such file or directory",
        ]);
        assert!(
            why.message(101)
                .ends_with("cannot find -lwindows: No such file or directory")
        );
        assert!(!why.needs_other_linker());
        assert!(read(&["error: linker `link.exe` not found"]).needs_other_linker());
    }

    #[test]
    fn gnu_link_adds_uuid_once() {
        assert_eq!(gnu_rustflags(None), "-C link-arg=-luuid");
        assert_eq!(gnu_rustflags(Some("")), "-C link-arg=-luuid");
        assert_eq!(
            gnu_rustflags(Some("-C opt-level=2")),
            "-C opt-level=2 -C link-arg=-luuid"
        );
        assert_eq!(
            gnu_rustflags(Some("-C link-arg=-luuid")),
            "-C link-arg=-luuid"
        );
    }

    #[test]
    fn repo_override_replaces_recipe_repo_for_installs() {
        let settings =
            Settings::parse(r#"{"repoOverrides":{"gimzzy":"https://git.example.test/gimzzy/vi"}}"#)
                .unwrap();
        let recipe = Recipe {
            id: "gimzzy".to_owned(),
            repo: "old/gimzzy".to_owned(),
            ..Recipe::default()
        };
        assert_eq!(
            repo_overridden_recipe(&settings, "GIMZZY", &recipe).repo,
            "https://git.example.test/gimzzy/vi"
        );
        assert_eq!(
            repo_overridden_recipe(&settings, "other", &recipe).repo,
            "old/gimzzy"
        );
    }

    #[test]
    fn progress_lines_of_cargo_and_git_are_read() {
        let (percent, text) =
            step_of("\u{1b}[K    Building [=====>          ] 50/200: gpui, serde").unwrap();
        assert_eq!(percent, 25.0);
        assert_eq!(text, "Building 50 of 200 gpui, serde");
        let (percent, _) = step_of("Receiving objects:  50% (10/20), 1.00 MiB | 2 MiB/s").unwrap();
        assert_eq!(percent, 40.0);
        assert!(step_of("Resolving deltas: 100% (5/5), done.").unwrap().0 > 89.0);
        assert!(step_of("   Compiling serde v1.0.0").is_none());
        assert!(step_of("Building [the docs]").is_none());
        assert!(step_of("error: 50% of things: failed").is_none());
    }

    #[test]
    fn redrawn_lines_only_count_as_progress() {
        let mut pending = b"one\r\n- spinner\r\\ spinner\rtwo\nBuilding [=>  ] 1/4: a\r".to_vec();
        assert_eq!(
            take_lines(&mut pending),
            ["one", "two", "Building [=>  ] 1/4: a"]
        );
        assert!(pending.is_empty());
        // Half of a Windows line end waits for the rest.
        let mut pending = b"three\r".to_vec();
        assert!(take_lines(&mut pending).is_empty());
        pending.push(b'\n');
        assert_eq!(take_lines(&mut pending), ["three"]);
    }

    #[test]
    fn the_bar_fills_once_and_never_goes_back() {
        let (tx, rx) = std::sync::mpsc::channel();
        let reporter = Reporter::new(tx, "install:x", Some("x".to_owned()));
        let log = InstallLog::new(
            &reporter,
            &std::env::temp_dir().join("vl-progress-test.log"),
        );
        log.stage(10.0, 60.0);
        log.progress(Some(50.0), "half of the download");
        log.progress(None, "a step of unknown length");
        log.stage(60.0, 90.0);
        log.progress(Some(0.0), "next step");
        log.next(1.0);
        log.progress(Some(100.0), "built");
        drop(log);
        let shown: Vec<f64> = rx
            .try_iter()
            .filter_map(|event| match event {
                crate::progress::AppEvent::Progress { percent, .. } => percent,
                _ => None,
            })
            .collect();
        assert_eq!(shown, [35.0, 35.0, 60.0, 98.0]);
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
    fn coroq_is_told_its_folders_and_what_the_player_set_wins() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let runners =
            vl_core::runner::parse_runners(&fs::read_to_string(root.join("runners.json")).unwrap())
                .unwrap();
        let recipe = &runners
            .iter()
            .find(|runner| runner.id == "coroq")
            .unwrap()
            .recipe;
        let dir = std::env::temp_dir().join(format!("vl-coroq-{}", std::process::id()));
        fs::create_dir_all(dir.join("native")).unwrap();
        fs::write(
            dir.join("native").join("engine-switches.txt"),
            "COROQ_VRAM_SPILL=0\r\nCOROQ_OTHER=1\r\n",
        )
        .unwrap();
        let folders = [
            ("{game}", Path::new("G")),
            ("{app}", dir.as_path()),
            ("{logs}", Path::new("L")),
        ];
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut env = BTreeMap::from([("COROQ_MODS".to_owned(), String::new())]);
        add_port_env(&mut env, recipe, folders, &text);
        assert_eq!(env["COROQ_GAME_DIR"], "G");
        assert_eq!(env["COROQ_DLSS_PATH"], text(&dir) + "\\native\\streamline");
        assert_eq!(env["COROQ_LIVE_FILE"], "L\\live.json");
        assert_eq!(env["COROQ_MODS"], "", "no mods stays no mods");
        assert_eq!(env["COROQ_VRAM_SPILL"], "0");
        assert!(!env.contains_key("COROQ_OTHER"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_unlocker_is_only_used_for_frames_it_is_needed_for() {
        let set = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect()
        };
        let none = set(&[]);
        let saved = "[video]\r\nframe_generation = 2x ; note\r\nneural_rendering=on\r\n";
        assert!(!wants_unlocker(30, &none, ""), "nothing chosen");
        assert!(
            wants_unlocker(30, &none, saved),
            "chosen in the port's menu"
        );
        assert!(!wants_unlocker(40, &none, saved), "2x works by itself");
        assert!(!wants_unlocker(50, &none, saved));
        let faster = set(&[("LARP_FRAME_GENERATION", "4x")]);
        assert!(wants_unlocker(40, &faster, saved));
        for other in [
            ("LARP_FRAME_GENERATION", "off"),
            ("LARP_FRAME_GENERATOR", "fsr"),
            ("LARP_XESS_FG", "2"),
            ("LARP_DLSS_INT8", "auto"),
        ] {
            assert!(!wants_unlocker(20, &set(&[other]), saved), "{other:?}");
        }
        let neural = port_choice(&none, saved, "", "neural_rendering");
        assert_eq!(neural.as_deref(), Some("on"));
    }

    #[test]
    fn vodka_continued_has_files_for_every_rtx_card() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let runners =
            vl_core::runner::parse_runners(&fs::read_to_string(root.join("runners.json")).unwrap())
                .unwrap();
        let recipe = &runners
            .iter()
            .find(|runner| runner.id == "vodka-continued")
            .unwrap()
            .recipe;
        let packs = |list: &str| -> Vec<RuntimePack> {
            serde_json::from_value(recipe.extra[list].clone()).unwrap()
        };
        assert_eq!(packs("runtimes")[0].cards, [20, 30, 40, 50]);
        let extra = packs("extraRuntimes");
        for card in [20, 30, 40, 50] {
            let neural: Vec<_> = extra
                .iter()
                .filter(|pack| pack.when == "neural" && pack.cards.contains(&card))
                .collect();
            assert_eq!(neural.len(), 1, "{card}");
        }
        let unlocker = extra.iter().find(|pack| pack.when == "frames").unwrap();
        assert_eq!(unlocker.cards, [20, 30, 40]);
        assert_eq!(unlocker.env["LARP_MFG_UNLOCKER"], unlocker.files[0].path);
        let rig = |name: &str| crate::score::Rig {
            gpu_name: name.to_owned(),
            gpu_vendor: "NVIDIA".to_owned(),
            ..Default::default()
        };
        for (name, series) in [
            ("NVIDIA GeForce RTX 2080 Ti", Some(20)),
            ("NVIDIA GeForce RTX 3060 Laptop GPU", Some(30)),
            ("NVIDIA GeForce RTX 5070", Some(50)),
            ("NVIDIA GeForce GTX 1660", None),
            ("NVIDIA RTX A2000", None),
        ] {
            assert_eq!(crate::option_menu::rtx_series(&rig(name)), series, "{name}");
        }
    }

    #[test]
    fn ports_are_told_where_their_dlss_files_are() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let runners =
            vl_core::runner::parse_runners(&fs::read_to_string(root.join("runners.json")).unwrap())
                .unwrap();
        for id in ["vodka-continued", "recompdev-tequila", "whiskey"] {
            let recipe = &runners
                .iter()
                .find(|runner| runner.id == id)
                .unwrap()
                .recipe;
            let mut env = BTreeMap::new();
            let folders = [
                ("{game}", Path::new("G")),
                ("{app}", Path::new("A")),
                ("{logs}", Path::new("L")),
            ];
            add_port_env(&mut env, recipe, folders, &|path| {
                path.to_string_lossy().into_owned()
            });
            assert_eq!(env["LARP_DLSS_PATH"], "A\\dlss", "{id}");
            assert!(
                recipe
                    .prep
                    .files
                    .iter()
                    .any(|file| file.path == "dlss/nvngx_dlss.dll")
            );
        }
        for id in ["vodka-continued", "vodka", "recompdev-tequila"] {
            let recipe = &runners
                .iter()
                .find(|runner| runner.id == id)
                .unwrap()
                .recipe;
            let packs: Vec<RuntimePack> =
                serde_json::from_value(recipe.extra["runtimes"].clone()).unwrap();
            let files: Vec<_> = packs[0].files.iter().map(|file| &file.path).collect();
            for name in ["sl.interposer.dll", "sl.dlss_g.dll", "nvngx_dlssg.dll"] {
                assert!(files.contains(&&format!("streamline/{name}")), "{id}");
            }
        }
    }

    #[test]
    fn a_runtime_file_that_does_not_match_is_not_put_in_place() {
        use sha2::{Digest, Sha256};
        let root = std::env::temp_dir().join(format!("vl-pack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let zip = root.join("pack.zip");
        let mut writer = zip::ZipWriter::new(File::create(&zip).unwrap());
        writer
            .start_file("bin/a.dll", zip::write::FileOptions::default())
            .unwrap();
        writer.write_all(b"new").unwrap();
        writer.finish().unwrap();
        let file = |sha256: String| PackedFile {
            path: "sl/a.dll".to_owned(),
            member: "bin/a.dll".to_owned(),
            sha256,
        };
        let target = root.join("sl/a.dll");
        let bad = file("00".repeat(32));
        assert!(unpack_runtime_files(&zip, &[(&bad, target.clone())]).is_err());
        assert_eq!(fs::read_dir(root.join("sl")).unwrap().count(), 0);
        let sum: String = Sha256::digest(b"new")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let good = file(sum);
        unpack_runtime_files(&zip, &[(&good, target.clone())]).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_native_renderer_gets_the_choices_and_the_same_saves() {
        let root = std::env::temp_dir().join(format!("vl-native-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let app = root.join("app");
        fs::create_dir_all(app.join("native")).unwrap();
        fs::create_dir_all(app.join("data")).unwrap();
        let exe = app.join("vodka-continued.exe");
        let flags = [LaunchFlag {
            key: "--console".to_owned(),
            kind: "Value".to_owned(),
            checked: true,
            value: Some("series-s".to_owned()),
            off_value: None,
        }];
        let mut env = BTreeMap::new();
        let mut start = || native_renderer(&exe, &app, Path::new("G"), &flags, &mut env);
        // A version of the port without it starts as always.
        assert!(start().is_none());
        fs::write(app.join("native/vodka-native.exe"), "").unwrap();
        let (program, args) = start().unwrap();
        assert!(program.ends_with("vodka-native.exe"));
        assert_eq!(args, "play \"G\" --hosted --nvidia");
        assert_eq!(env["LARP_CONSOLE"], "series-s");
        assert_eq!(Path::new(&env["LARP_DATA_DIR"]), app.join("data"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn steamos_gets_what_its_libraries_build_on() {
        let packages = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        let all = steamos_packages(&packages(&["libx11", "libxau", "wayland"]), false);
        assert_eq!(all.iter().filter(|name| *name == "libxau").count(), 1);
        for name in ["xorgproto", "libffi", "linux-api-headers"] {
            assert!(all.iter().any(|other| other == name), "{name}");
        }
        assert_eq!(steamos_packages(&packages(&["ninja"]), true), ["ninja"]);
    }

    #[test]
    fn the_last_line_of_a_shader_preparation_is_read() {
        assert!(prepared_message("prepared all 900 0").is_some_and(|m| m.contains("ready")));
        assert!(prepared_message("prepared part 900 30").is_some_and(|m| m.contains("again")));
        assert_eq!(prepared_message("step 2 of 5"), None);
    }

    #[test]
    fn the_game_of_suspect_native_is_not_its_helper() {
        let starter = Path::new("P").join("native").join(SUSPECT_NATIVE);
        let game = starter.with_file_name("native").join(SUSPECT_NATIVE);
        let game = |pid, parent| (pid, Some(parent), game.clone());
        let helper = (7, Some(1), starter.clone());
        let found = |running: &[_]| native_game(running, &starter);
        assert_eq!(found(&[helper.clone(), game(8, 7)]), None);
        // The starter (5) has ended.
        assert_eq!(found(&[helper, game(8, 7), game(6, 5)]), Some(6));
    }

    #[cfg(windows)]
    #[test]
    fn suspect_native_plays_the_saves_of_classic_and_deleting_it_keeps_them() {
        let root = std::env::temp_dir().join(format!("vl suspect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (dir, app, saves) = (root.join("native"), root.join("app"), root.join("my saves"));
        fs::create_dir_all(app.join("dlss")).unwrap();
        fs::write(app.join("dlss/nvngx_dlss.dll"), "").unwrap();
        let mut env = BTreeMap::from([("SUSPECT_OWNED".to_owned(), "A,B".to_owned())]);
        // The second start finds the link of the first, the third a folder picked since.
        for saves in [&saves, &saves, &root.join("other")] {
            suspect_native_env(&dir, &app, Path::new("G"), saves, &mut env).unwrap();
            let seen = Path::new(&env["SUSPECT_NATIVE_DATA_DIR"]).join("7952987A/saves/slot");
            fs::write(&seen, "1").unwrap();
            assert!(saves.join("slot").is_file());
        }
        assert_eq!(env["SUSPECT_NATIVE_OWNED"], "A,B");
        assert!(env.contains_key("SUSPECT_NATIVE_DLSS_PATH"));
        assert!(!env.contains_key("SUSPECT_NATIVE_STREAMLINE_DIR"));
        remove_path(&dir).unwrap();
        assert!(saves.join("slot").is_file() && root.join("other/slot").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn suspect_and_tequila_take_their_engine_and_know_the_game_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let runners =
            vl_core::runner::parse_runners(&fs::read_to_string(root.join("runners.json")).unwrap())
                .unwrap();
        for (id, prefix, files) in [
            (
                "suspect",
                "SUSPECT_",
                ["Suspect-v3.0.0-source.zip", "Suspect-Classic-3.0.0.zip"],
            ),
            (
                "recompdev-tequila",
                "LARP_",
                ["SHA256SUMS.txt", "tequila-win64.zip"],
            ),
        ] {
            let recipe = &runners
                .iter()
                .find(|runner| runner.id == id)
                .unwrap()
                .recipe;
            let engine = engine_flag(recipe);
            assert_eq!(engine.is_some(), cfg!(windows) || id != "suspect", "{id}");
            if let Some(engine) = engine {
                let chosen = |options: Value| {
                    let chosen = resolve_flag(engine, options.as_object().unwrap());
                    chosen.checked && is_native(&chosen.value.unwrap())
                };
                let key = &engine.key;
                assert!(!chosen(json!({})), "{id}");
                assert!(chosen(
                    json!({ key: "1", format!("{key}:value"): "native" })
                ));
            }
            let found = files.map(|name| glob_match(name, &recipe.source.asset));
            assert_eq!(found, [false, true], "{id}");
            let folders = [
                ("{game}", Path::new("G")),
                ("{app}", Path::new("A")),
                ("{logs}", Path::new("L")),
            ];
            let mut env = BTreeMap::new();
            add_port_env(&mut env, recipe, folders, &|path| {
                path.to_string_lossy().into_owned()
            });
            assert_eq!(env[&format!("{prefix}GAME_DIR")], "G");
            for flag in recipe
                .flags
                .iter()
                .filter(|flag| !flag.key.starts_with('-'))
            {
                assert!(flag.key.starts_with(prefix), "{id}: {}", flag.key);
            }
        }
    }

    #[test]
    fn shadder_takes_the_zip_and_the_rar_but_never_the_source() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let runners =
            vl_core::runner::parse_runners(&fs::read_to_string(root.join("runners.json")).unwrap())
                .unwrap();
        let glob = &runners
            .iter()
            .find(|runner| runner.id == "shadder")
            .unwrap()
            .recipe
            .source
            .asset;
        let names = ["SHADDER-v12.0-Source.rar", "SHADDER-v12.0-Windows.rar"];
        let found: Vec<_> = names.iter().filter(|name| glob_match(name, glob)).collect();
        assert_eq!(found, [&"SHADDER-v12.0-Windows.rar"]);
        assert!(glob_match("SHADDER-v11.5-Windows.zip", glob));
        assert!(is_archive("SHADDER-v12.0-Windows.RAR"));
        assert!(!is_archive("darner.exe"));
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
        assert!(no_game_program(None).starts_with("No game folder"));
        assert!(no_game_program(Some("not/there")).contains("not/there is not there any more"));
        assert!(no_game_program(Some(".")).starts_with("There is no game_scarlett_master.exe"));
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
        let flags = resolve_flags(&recipe.flags, &options);
        assert!(flags[0].checked);
        assert_eq!(flags[0].value.as_deref(), Some("ultra"));
        assert!(!flags[1].checked);
        assert_eq!(flags[1].off_value.as_deref(), Some("0"));

        let env = build_env(&flags);
        assert_eq!(env.get("LARP_NO_MODS").map(String::as_str), Some("0"));
        let args = build_args(&recipe, &flags, Path::new("g"), None).unwrap();
        assert_eq!(args, "--quality ultra");

        options.insert("LARP_NO_MODS".to_owned(), Value::String("1".to_owned()));
        let flags = resolve_flags(&recipe.flags, &options);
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
        let close = vec![
            asset("port-win-debug.zip", None),
            asset("port-win.zip", None),
        ];
        let chosen = choose_github_asset(&close, "*.zip", "port-win.zip").unwrap();
        assert_eq!(chosen.name, "port-win.zip");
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
        #[cfg(unix)]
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
        // Saves carried over before the port was installed go in when it starts.
        let old_saves = root.join("other/saves");
        fs::create_dir_all(&old_saves).unwrap();
        fs::write(old_saves.join("SGTA50000"), "progress").unwrap();
        let source = crate::carry_saves::Source {
            name: "Another launcher".to_owned(),
            place: old_saves,
            ..Default::default()
        };
        let ports = [port_id.to_owned()];
        let carried = crate::carry_saves::carry(&root, &settings, &catalog, &source, &ports);
        assert_eq!((carried.later, carried.failed), (1, vec![]));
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
        assert_eq!(message, "console-test started.");
        let placed = workspace.join(port_id).join("game/Saves/SGTA50000");
        assert_eq!(fs::read_to_string(placed).unwrap(), "progress");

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
    fn the_game_is_found_below_the_picked_folder() {
        let root = std::env::temp_dir().join(format!("vl-content-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("Grand Theft Auto VI").join("Content");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("Game_Scarlett_Master.exe"), b"x").unwrap();
        // Half of a game is not the game.
        assert_eq!(game_content_dir(&root), root);
        fs::write(game.join("appdata0.rpf"), b"x").unwrap();
        // The launcher puts a link to the program at the top; that alone does not count either.
        fs::write(root.join("game_scarlett_master.exe"), b"x").unwrap();
        assert_eq!(game_content_dir(&root), game);
        assert_eq!(game_content_dir(&game), game);
        assert_eq!(game_content_dir(&root.join("gone")), root.join("gone"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_blocked_server_leads_to_the_second_page() {
        let mut recipe = Recipe {
            repo: "https://one.test/a/b".to_owned(),
            ..Recipe::default()
        };
        let blocked = "https://one.test/x: Connection Failed (os error 10060)";
        assert!(second_home(&recipe, blocked).is_none());
        recipe
            .extra
            .insert("secondHome".to_owned(), json!("https://two.test/a/b"));
        assert_eq!(
            second_home(&recipe, blocked).unwrap().repo,
            "https://two.test/a/b"
        );
        assert!(second_home(&recipe, "https://one.test/x: HTTP 404").is_none());
        assert!(server_trouble("error: RPC failed; HTTP 503 curl 22"));
        assert!(!server_trouble(
            "fatal: Remote branch main not found in upstream origin"
        ));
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

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn setup_cmd_on_linux_runs_the_recipes_setup_sh() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("vl-setup-sh-{}-{unique}", std::process::id()));
        let app = root.join("app");
        let game = root.join("game");
        fs::create_dir_all(&app).unwrap();
        fs::create_dir_all(&game).unwrap();
        let recipe = Recipe {
            files: vec![vl_core::recipe::FileSpec {
                path: "setup.sh".to_owned(),
                text: "#!/usr/bin/env bash\nset -e\necho \"$1\" > setup-ran.txt\n".to_owned(),
                extra: Default::default(),
            }],
            prep: vl_core::recipe::PrepSpec {
                kind: "setup-cmd".to_owned(),
                args: "\"{game}\"".to_owned(),
                ..Default::default()
            },
            ..Recipe::default()
        };
        let (tx, _rx) = mpsc::channel();
        let reporter = Reporter::new(tx, "test", None);
        let mut log = InstallLog::new(&reporter, &root.join("install.log"));
        for warning in write_recipe_files(&app, &recipe, &game, None) {
            log.line(warning);
        }
        prep_setup_cmd(&recipe, &app, &game, &mut log).expect("setup.sh prep");
        let ran = fs::read_to_string(app.join("setup-ran.txt")).unwrap();
        assert_eq!(ran.trim(), game.to_string_lossy());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_update_stops_when_the_saves_cannot_be_backed_up() {
        let root = std::env::temp_dir().join(format!("vl-nobackup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let saves = root.join("ports/demo/app/saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot"), "progress").unwrap();
        // A file where the backup folder belongs.
        fs::write(root.join("saves"), "").unwrap();
        let settings = Settings::parse(
            &json!({"workspaceRoot": root.join("ports"), "gameFolder": root}).to_string(),
        )
        .unwrap();
        let recipe = Recipe {
            id: "demo".to_owned(),
            repo: "nobody/nothing".to_owned(),
            saves: "app/saves".to_owned(),
            ..Recipe::default()
        };
        let (tx, _rx) = mpsc::channel();
        let reporter = Reporter::new(tx, "test", None);
        let error = install(&root, None, &settings, "demo", &recipe, &reporter).unwrap_err();
        assert!(error.starts_with("Nothing was changed"), "{error}");
        assert!(saves.join("slot").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn release_2_6_4_recipes_carry_the_install_fixes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let runners =
            vl_core::runner::parse_runners(&fs::read_to_string(root.join("runners.json")).unwrap())
                .unwrap();
        let lmb = runners
            .iter()
            .find(|runner| runner.id == "larp-more-better")
            .unwrap();
        assert!(glob_match(
            "LarpMoreBetter-0.8.1.zip",
            &lmb.recipe.source.asset
        ));
        let pengvin = runners
            .iter()
            .find(|runner| runner.id == "pengvin")
            .unwrap();
        let pkgconfig = pengvin
            .recipe
            .extra
            .get("setupPkgConfig")
            .and_then(Value::as_array)
            .unwrap();
        assert!(
            pkgconfig
                .iter()
                .any(|module| module.as_str() == Some("wayland-client"))
        );
        assert!(
            pkgconfig
                .iter()
                .any(|module| module.as_str() == Some("xcb-dri3"))
        );
        let vodka = runners.iter().find(|runner| runner.id == "vodka").unwrap();
        assert_eq!(
            vodka
                .recipe
                .extra
                .get("linuxCompiler")
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            vodka
                .recipe
                .extra
                .get("linuxEnv")
                .and_then(Value::as_object)
                .and_then(|env| env.get("WINEDLLOVERRIDES"))
                .and_then(Value::as_str),
            Some("d3dcompiler_47=n")
        );
        let revive = vl_core::recipe::parse_recipe(
            &fs::read_to_string(root.join("Recipes").join("victoryx.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(revive.source.kind, "release");
        assert_eq!(
            revive.source.extra.get("tag").and_then(Value::as_str),
            Some("*")
        );
        assert!(glob_match(
            "ReVIve-AMD-dev-2026.12.16-124-6372f99.zip",
            &revive.source.asset
        ));
        assert!(!glob_match(
            "ReVIve-AMD-diagnostic-dev-2026.12.16-124-6372f99.zip",
            &revive.source.asset
        ));
        assert_eq!(revive.run.exe, "app\\revive-runtime.exe");
        let vesper = vl_core::recipe::parse_recipe(
            &fs::read_to_string(root.join("Recipes").join("vesper.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            vesper.extra.get("gpuEnv").and_then(Value::as_str),
            Some("VESPER_D3D12_ADAPTER")
        );
        assert!(
            vesper
                .extra
                .get("notice")
                .and_then(Value::as_object)
                .and_then(|notice| notice.get("text"))
                .and_then(Value::as_str)
                .is_some_and(|text| text.contains("Proton"))
        );
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn linux_git_uses_noninteractive_package_install_hint() {
        assert_eq!(linux_tool_package("git", "debian"), Some("git"));
        assert_eq!(linux_tool_package("git", "fedora"), Some("git"));
        assert_eq!(
            linux_install_hint("debian", &["git".to_owned()]),
            "sudo apt-get install -y git"
        );
        assert_eq!(
            linux_install_hint("fedora", &["git".to_owned()]),
            "sudo dnf install -y git"
        );
    }

    #[test]
    fn glob_patterns_accept_alternatives() {
        assert!(glob_match("b.zip", "a.zip|b.zip"));
        assert!(!glob_match("c.zip", "a.zip|b.zip"));
        assert!(glob_match(
            "ReVIve-AMD-dev-2026.12.16-124-6372f99.zip",
            "ReVIve-AMD-dev-*.zip|ReVIve-AMD-[0-9]*.zip"
        ));
        assert!(glob_match(
            "LarpMoreBetter-0.8.1.zip",
            "larp-more-better-v*-universal.zip|LarpMoreBetter-*.zip"
        ));
    }

    #[test]
    fn env_flag_with_default_is_on_until_turned_off() {
        let env_flag = flag("CNF_PROFILE", "Env", "x");
        let mut options = Map::new();
        let resolved = resolve_flag(&env_flag, &options);
        assert!(resolved.checked);
        assert_eq!(resolved.value.as_deref(), Some("x"));
        options.insert("CNF_PROFILE".to_owned(), Value::String("0".to_owned()));
        assert!(!resolve_flag(&env_flag, &options).checked);
        let truthy = flag("LARP_TRUTHY", "Switch", "true");
        assert!(resolve_flag(&truthy, &Map::new()).checked);
    }

    #[test]
    fn an_update_that_renamed_its_program_does_not_start_the_old_one() {
        let port = std::env::temp_dir().join(format!("vl-renamed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&port);
        let (app, game) = (port.join("app"), port.join("game"));
        fs::create_dir_all(&app).unwrap();
        fs::create_dir_all(&game).unwrap();
        let program = app.join("larp.exe");
        fs::write(&program, "old").unwrap();
        fs::write(game.join("GTA6.exe"), "a much larger file than any other").unwrap();

        // An unpack that fails, or brings no program, leaves the old one in place.
        assert!(
            replacing_program(&app, Some(&program), &mut None, |_| Err("no".to_owned())).is_err()
        );
        assert!(replacing_program(&app, Some(&program), &mut None, |_| Ok(())).is_ok());
        assert_eq!(fs::read_to_string(&program).unwrap(), "old");

        // One that is kept elsewhere is not the package's to replace.
        let elsewhere = port.join("other").join("launcher.exe");
        fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
        fs::write(&elsewhere, "mine").unwrap();
        let seen = |_: &mut Option<crate::previous::Keeper>| {
            assert!(elsewhere.is_file());
            Ok(())
        };
        replacing_program(&app, Some(&elsewhere), &mut None, seen).unwrap();
        fs::remove_dir_all(port.join("other")).unwrap();
        // Proton's programs do not count as the port's.
        let prefix = port.join("compatdata").join("pfx");
        fs::create_dir_all(&prefix).unwrap();
        fs::write(prefix.join("larp.exe"), "wine").unwrap();

        let unpack = |_: &mut Option<crate::previous::Keeper>| {
            fs::write(app.join("larp-engine.exe"), "new").unwrap();
            fs::write(app.join("crashreporter.exe"), "helper file").unwrap();
            Ok(())
        };
        replacing_program(&app, Some(&program), &mut None, unpack).unwrap();
        assert!(!program.exists());
        assert_eq!(
            find_port_executable(&port, Path::new("app\\larp.exe")),
            Some(app.join("larp-engine.exe"))
        );
        fs::remove_dir_all(&port).unwrap();
    }

    #[test]
    fn a_local_package_is_read_from_disk() {
        let path = |address: &str| local_file(address);
        assert_eq!(
            path("file:///home/me/my%20ports/port.zip"),
            Some(PathBuf::from("/home/me/my ports/port.zip"))
        );
        assert_eq!(
            path("FILE:///C:/ports/100%.zip"),
            Some(PathBuf::from("C:/ports/100%.zip"))
        );
        assert_eq!(path("https://example.test/port.zip"), None);
    }

    #[test]
    fn linked_game_files_follow_the_game_folder() {
        let root = std::env::temp_dir().join(format!("vl-relink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (game, linked) = (root.join("game"), root.join("port"));
        fs::create_dir_all(game.join("data")).unwrap();
        fs::create_dir_all(&linked).unwrap();
        let read = |name: &str| fs::read_to_string(linked.join(name)).unwrap_or_default();
        let age = |path: PathBuf, days: u64| {
            let time = std::time::SystemTime::now() - Duration::from_secs(days * 86_400);
            let file = fs::OpenOptions::new().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        };
        let loader = "amd_fidelityfx_loader_xbox.dll";
        fs::write(game.join("appdata0.rpf"), "whole").unwrap();
        fs::write(game.join("data.rpf"), "repaired").unwrap();
        fs::write(game.join("common.rpf"), "plain").unwrap();
        fs::write(game.join("data").join("save.dat"), "not yours").unwrap();
        fs::write(game.join(loader), "library").unwrap();
        fs::write(linked.join("data.rpf"), "broken").unwrap();
        fs::write(linked.join("common.rpf"), "changed by the player").unwrap();
        fs::write(linked.join(loader), "library").unwrap();
        age(linked.join("data.rpf"), 5);
        age(game.join("common.rpf"), 5);
        age(game.join(loader), 9);
        age(linked.join(loader), 9);

        assert_eq!(refresh_game_links(&game, &linked, true), (2, Vec::new()));
        assert_eq!(read("appdata0.rpf"), "whole");
        assert_eq!(read("data.rpf"), "repaired");
        assert_eq!(read("common.rpf"), "changed by the player");
        assert!(!linked.join("data").exists());
        assert_eq!(refresh_game_links(&game, &linked, true).0, 0);

        // TrueKeys stands in for one of the game's libraries, and gives it back.
        let kept = "amd_fidelityfx_loader_xbox_original.dll";
        fs::rename(game.join(loader), game.join(kept)).unwrap();
        fs::write(game.join(loader), "TrueKeys").unwrap();
        fs::write(game.join("truekeys.ini"), "W = go").unwrap();
        refresh_game_links(&game, &linked, true);
        assert_eq!(read(loader), "TrueKeys");
        assert_eq!(read("truekeys.ini"), "W = go");
        assert_eq!(read(kept), "library");
        refresh_game_links(&game, &linked, false);
        assert_eq!(read(loader), "library");
        refresh_game_links(&game, &linked, true);
        assert_eq!(read(loader), "TrueKeys");
        fs::rename(game.join(kept), game.join(loader)).unwrap();
        refresh_game_links(&game, &linked, true);
        assert_eq!(read(loader), "library");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropin_asset_is_never_chosen_over_the_full_package() {
        let asset = |name: &str| ReleaseAsset {
            name: name.to_owned(),
            url: format!("https://example.test/{name}"),
            size: 1,
            tag: "v1".to_owned(),
            digest: None,
            notes: String::new(),
            html_url: String::new(),
        };
        let candidates = vec![asset("port-v1-dropin.zip"), asset("port-v1-full.zip")];
        let chosen = choose_github_asset(&candidates, "*.zip", "").unwrap();
        assert_eq!(chosen.name, "port-v1-full.zip");
        let only_dropin = vec![asset("port-v1-dropin.zip")];
        assert_eq!(
            choose_github_asset(&only_dropin, "*.zip", "").unwrap().name,
            "port-v1-dropin.zip"
        );
    }

    #[test]
    fn unpacking_into_the_players_folder_keeps_their_files() {
        let root = std::env::temp_dir().join(format!("vl-merge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dest = root.join("mine");
        fs::create_dir_all(dest.join("mods")).unwrap();
        fs::write(dest.join("mods/own.asi"), "own").unwrap();
        fs::write(dest.join("port.exe"), "old").unwrap();
        let zip = root.join("port.zip");
        let mut writer = zip::ZipWriter::new(File::create(&zip).unwrap());
        for name in ["port.exe", "mods/new.asi"] {
            writer
                .start_file(name, zip::write::FileOptions::default())
                .unwrap();
            writer.write_all(b"new").unwrap();
        }
        writer.finish().unwrap();
        let (tx, _rx) = mpsc::channel();
        let reporter = Reporter::new(tx, "test", None);
        let log_path = root.join("log");
        extract_flat(
            &zip,
            &dest,
            &mut None,
            &mut InstallLog::new(&reporter, &log_path),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(dest.join("port.exe")).unwrap(), "new");
        assert!(dest.join("mods/own.asi").is_file() && dest.join("mods/new.asi").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_update_keeps_what_the_player_put_into_the_ports_folders() {
        let root = std::env::temp_dir().join(format!("vl-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let settings = Settings::empty();
        let port = crate::store::port_dir(&root, &settings, "demo");
        let app = crate::store::app_dir(&root, &settings, "demo");
        fs::create_dir_all(&app).unwrap();
        let mut recipe = Recipe::default();
        recipe.run.exe = "port.exe".to_owned();
        let (tx, _rx) = mpsc::channel();
        let reporter = Reporter::new(tx, "test", None);
        let log_path = root.join("log");
        let install = |version: &str, names: &[&str], update: bool| {
            let zip = root.join("port.zip");
            let mut writer = zip::ZipWriter::new(File::create(&zip).unwrap());
            for name in names {
                writer
                    .start_file(*name, zip::write::FileOptions::default())
                    .unwrap();
                writer.write_all(version.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
            let mut log = InstallLog::new(&reporter, &log_path);
            if update {
                let state = json!({"installedRef": "v1"});
                log.keeper = crate::previous::Keeper::new(port.clone(), &recipe, &state);
            }
            unpack_port(&root, &settings, "demo", &recipe, &zip, &app, &mut log).unwrap();
            if let Some(keeper) = log.keeper.take() {
                keeper.finish(version).unwrap();
            }
        };
        install(
            "v1",
            &["port.exe", "scripts/a.ps1", "scripts/old.luau"],
            false,
        );
        fs::create_dir_all(app.join("scripts/.data")).unwrap();
        fs::write(app.join("scripts/test.luau"), "mine").unwrap();
        fs::write(app.join("scripts/.data/saved"), "mine").unwrap();
        install("v2", &["port.exe", "scripts/a.ps1", "lua/new.luau"], true);

        let text = |path: &str| fs::read_to_string(port.join(path)).unwrap_or_default();
        assert_eq!(text("app/scripts/test.luau"), "mine");
        assert_eq!(text("app/scripts/.data/saved"), "mine");
        assert_eq!(text("app/scripts/a.ps1"), "v2");
        assert_eq!(text("app/lua/new.luau"), "v2");
        assert_eq!(text("app/port.exe"), "v2");
        // The new version no longer has it, and it is there again when the update is undone.
        assert!(!app.join("scripts/old.luau").exists());
        assert_eq!(text("previous/app/scripts/old.luau"), "v1");
        assert_eq!(text("previous/app/scripts/a.ps1"), "v1");
        assert_eq!(text("previous/app/port.exe"), "v1");
        assert!(!port.join("previous/app/scripts/test.luau").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_removes_the_whole_port_folder() {
        let root = std::env::temp_dir().join(format!(
            "vl-uninstall-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|span| span.as_nanos())
                .unwrap_or(0)
        ));
        let settings = Settings::empty();
        // Another test installs "demo" at the same time.
        let dir = crate::store::port_dir(&root, &settings, "uninstall-demo");
        fs::create_dir_all(dir.join("app")).unwrap();
        fs::write(dir.join("app").join("port.exe"), "x").unwrap();
        fs::write(dir.join("state.json"), r#"{"phase":"Ready"}"#).unwrap();
        uninstall(&root, &settings, "uninstall-demo").unwrap();
        assert!(!dir.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn owned_editions_reach_ports_that_ask() {
        let mut recipe = Recipe::default();
        let mut settings = Settings::empty();
        let mut prefs = crate::store::PortPrefs::default();
        recipe
            .extra
            .insert("ownedEnv".to_owned(), json!("LARP_OWNED"));
        assert!(!launch_env(&settings, &recipe, &[], &prefs).contains_key("LARP_OWNED"));
        settings.set("ownsUltimateEdition", json!(true));
        settings.set("ownsViceCityPack", json!(true));
        assert_eq!(
            launch_env(&settings, &recipe, &[], &prefs)["LARP_OWNED"],
            "9PN4LLBR8RCH,9PLVSSH8849X"
        );
        // A choice on the port's own page wins.
        prefs
            .env
            .insert("LARP_OWNED".to_owned(), "9PLVSSH8849X".to_owned());
        assert_eq!(
            launch_env(&settings, &recipe, &[], &prefs)["LARP_OWNED"],
            "9PLVSSH8849X"
        );
        recipe.extra.clear();
        prefs.env.clear();
        assert!(!launch_env(&settings, &recipe, &[], &prefs).contains_key("LARP_OWNED"));
    }

    #[test]
    fn linux_env_contains_recipe_env() {
        let mut recipe = Recipe::default();
        recipe.extra.insert(
            "linuxEnv".to_owned(),
            json!({"WINEDLLOVERRIDES": "d3dcompiler_47=n"}),
        );
        let settings = Settings::empty();
        let prefs = crate::store::PortPrefs::default();
        let env = launch_env(&settings, &recipe, &[], &prefs);
        if cfg!(target_os = "linux") {
            assert!(
                env.get("WINEDLLOVERRIDES")
                    .is_some_and(|value| value.contains("d3dcompiler_47=n"))
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cancel_install_stops_the_running_setup_command() {
        let cancel = Arc::new(InstallCancel::default());
        let worker_cancel = cancel.clone();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut command = Command::new("sh");
            command.args(["-c", "sleep 30"]);
            let result = wait_with_streamed_output(command, "sh", Some(&worker_cancel), |_| {});
            let _ = done_tx.send(result);
        });
        for _ in 0..50 {
            if cancel
                .child
                .lock()
                .ok()
                .is_some_and(|guard| guard.is_some())
            {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        cancel.cancel();
        let result = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("cancel should end the child promptly");
        assert_eq!(result, Err(INSTALL_CANCELLED.to_owned()));
        worker.join().unwrap();
    }
}
