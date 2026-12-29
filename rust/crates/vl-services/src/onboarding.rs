//! First-run onboarding rules: game-folder checks, shallow game search, ports-folder
//! validation, folder persistence and the existing anonymous-data consent contract.

use crate::store;
use serde_json::Value;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};
use vl_core::paths::{WorkspaceError, validate_workspace};
use vl_core::settings::Settings;

const KNOWN_GAME_EXES_LOWER: [&str; 3] = ["game_scarlett_master.exe", "gta6.exe", "default.exe"];
const MAX_FIND_VISITED: usize = 20_000;
const FIND_MAX_DEPTH: usize = 3;
const READY_PORTS: &str = "Ready. Ports will be installed in subfolders here.";

/// Raise it when an update should walk everyone through setup once more.
pub const SETUP_VERSION: i64 = 1;
const SETUP_KEY: &str = "setupVersion";
/// Raise it when an update has something new that everyone should see once.
pub const NEWS_VERSION: i64 = 2;
const NEWS_KEY: &str = "newsVersion";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupKind {
    /// Nothing is set up on this PC yet.
    New,
    /// Folders and settings came along from an older version.
    Updated,
    /// Setup is done; only what is new in this version is shown.
    News,
}

/// The setup to show at start, if any.
pub fn setup_due(settings: &Settings) -> Option<SetupKind> {
    if settings.game_folder().is_none() {
        Some(SetupKind::New)
    } else if settings.integer(SETUP_KEY, 0) < SETUP_VERSION {
        Some(SetupKind::Updated)
    } else if settings.integer(NEWS_KEY, 0) < NEWS_VERSION {
        Some(SetupKind::News)
    } else {
        None
    }
}

/// The page for carrying saves over came with version 1.
pub fn knows_saves_page(settings: &Settings) -> bool {
    settings.integer(NEWS_KEY, 0) >= 1
}

/// Setup is done and the folders in use stay exactly as they are.
pub fn keep_folders(local_root: &Path) -> Result<Settings, String> {
    store::update_settings(local_root, mark_seen).map_err(|error| error.to_string())
}

/// Whoever finishes setup has seen what is new as well.
fn mark_seen(settings: &mut Settings) {
    settings.set(SETUP_KEY, Value::from(SETUP_VERSION));
    settings.set(NEWS_KEY, Value::from(NEWS_VERSION));
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameScan {
    pub folder: String,
    pub file_count: u64,
    pub total_bytes: u64,
    pub rpf_count: u64,
    pub has_config: bool,
    pub exe: Option<String>,
}

impl GameScan {
    pub fn looks_like_game(&self) -> bool {
        self.exe.is_some() || self.has_config || self.rpf_count > 0
    }

    /// Matches WPF/GTK `GameFolderScan.Summary`: exe, `.rpf` count, files and GB.
    pub fn summary(&self) -> String {
        if !self.looks_like_game() {
            return "No GTA VI files found in this folder.".to_owned();
        }
        let mut parts = Vec::new();
        if let Some(exe) = &self.exe
            && let Some(name) = Path::new(exe).file_name().and_then(|name| name.to_str())
        {
            parts.push(name.to_owned());
        }
        if self.rpf_count > 0 {
            parts.push(format!("{} .rpf", self.rpf_count));
        }
        parts.push(format!("{} files", self.file_count));
        parts.push(format!(
            "{:.1} GB",
            self.total_bytes as f64 / 1024.0 / 1024.0 / 1024.0
        ));
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameFolderCheck {
    Empty,
    Missing,
    NotAFolder,
    Root,
    Ready(GameScan),
}

impl GameFolderCheck {
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Empty => Some("Pick the folder that holds GTA VI to continue."),
            Self::Missing => Some("That folder does not exist."),
            Self::NotAFolder => Some("That path is not a folder."),
            Self::Root => {
                Some("Pick the folder that holds the game files, not the root of the system.")
            }
            Self::Ready(_) => None,
        }
    }

    pub fn ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    pub fn scan(&self) -> Option<&GameScan> {
        match self {
            Self::Ready(scan) => Some(scan),
            _ => None,
        }
    }
}

/// Trims whitespace and surrounding double quotes, and expands a leading `~`.
pub fn clean_folder_input(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    if (trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\"))
        && let Some(home) = home_dir()
    {
        let rest = trimmed
            .trim_start_matches('~')
            .trim_start_matches(['/', '\\']);
        if rest.is_empty() {
            return home.to_string_lossy().into_owned();
        }
        return home.join(rest).to_string_lossy().into_owned();
    }
    trimmed.to_owned()
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let key = "USERPROFILE";
    #[cfg(not(windows))]
    let key = "HOME";
    std::env::var_os(key)
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

/// Validates a games folder and scans it. Blocking filesystem work belongs on a background thread.
pub fn check_game_folder(raw: &str) -> GameFolderCheck {
    let cleaned = clean_folder_input(raw);
    if cleaned.is_empty() {
        return GameFolderCheck::Empty;
    }
    #[cfg(windows)]
    if is_bare_windows_drive(&cleaned) {
        return GameFolderCheck::Missing;
    }
    let path = Path::new(&cleaned);
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return GameFolderCheck::NotAFolder,
        Err(_) => return GameFolderCheck::Missing,
    }
    let absolute = absolute_lexical(path);
    if !has_normal_component(&absolute) {
        return GameFolderCheck::Root;
    }
    GameFolderCheck::Ready(scan_game_folder(&absolute, &cleaned))
}

#[cfg(windows)]
fn is_bare_windows_drive(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn has_normal_component(path: &Path) -> bool {
    path.components()
        .any(|component| matches!(component, Component::Normal(_)))
}

fn scan_game_folder(folder: &Path, display: &str) -> GameScan {
    let mut scan = GameScan {
        folder: display.to_owned(),
        ..Default::default()
    };
    let mut pending = vec![folder.to_path_buf()];
    let mut known: Option<(usize, PathBuf)> = None;
    let mut fallback: Option<(u64, PathBuf)> = None;

    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let name = entry.file_name();
            let lower = name.to_string_lossy().to_ascii_lowercase();
            scan.file_count += 1;
            scan.total_bytes = scan.total_bytes.saturating_add(metadata.len());
            if lower.ends_with(".rpf") {
                scan.rpf_count += 1;
            }
            if lower == "microsoftgame.config" {
                scan.has_config = true;
            }
            let path = entry.path();
            if let Some(index) = KNOWN_GAME_EXES_LOWER
                .iter()
                .position(|known_name| *known_name == lower)
            {
                let replace = known.as_ref().is_none_or(|(current, _)| index < *current);
                if replace {
                    known = Some((index, path.clone()));
                }
            } else if lower.ends_with(".exe") {
                let size = metadata.len();
                let replace = fallback
                    .as_ref()
                    .is_none_or(|(current, _)| size >= *current);
                if replace {
                    fallback = Some((size, path));
                }
            }
        }
    }

    scan.exe = known
        .map(|(_, path)| path)
        .or_else(|| fallback.map(|(_, path)| path))
        .map(|path| path.to_string_lossy().into_owned());
    scan
}

/// Shallow, bounded search for a known game executable under `roots`, matching `Find it`.
pub fn find_game_in_roots(roots: &[PathBuf], skip: &[&str], timeout: Duration) -> Option<String> {
    let started = Instant::now();
    let mut visited = 0usize;
    for root in roots {
        if started.elapsed() >= timeout {
            return None;
        }
        if let Some(found) = walk_for_game(root, 0, skip, timeout, started, &mut visited) {
            return Some(found.to_string_lossy().into_owned());
        }
    }
    None
}

fn walk_for_game(
    dir: &Path,
    depth: usize,
    skip: &[&str],
    timeout: Duration,
    started: Instant,
    visited: &mut usize,
) -> Option<PathBuf> {
    if started.elapsed() >= timeout || *visited >= MAX_FIND_VISITED {
        return None;
    }
    *visited += 1;
    let entries = fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        if started.elapsed() >= timeout || *visited >= MAX_FIND_VISITED {
            return None;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth >= FIND_MAX_DEPTH {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip
                .iter()
                .any(|ignored| ignored.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            subdirs.push(entry.path());
        } else if kind.is_file() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if KNOWN_GAME_EXES_LOWER.contains(&name.as_str()) {
                return Some(dir.to_path_buf());
            }
        }
    }
    for subdir in subdirs {
        if let Some(found) = walk_for_game(&subdir, depth + 1, skip, timeout, started, visited) {
            return Some(found);
        }
    }
    None
}

/// Searches home, mounted drives and (on Windows) ready drive letters for the game folder.
pub fn find_game_folder(timeout: Duration) -> Option<String> {
    let mut roots = Vec::new();
    if let Some(home) = home_dir() {
        roots.push(home);
    }
    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if root.is_dir() && !roots.iter().any(|existing| existing == &root) {
                roots.push(root);
            }
        }
    }
    #[cfg(not(windows))]
    {
        roots.push(PathBuf::from("/mnt"));
        roots.push(PathBuf::from("/media"));
        if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
            for line in mounts.lines() {
                let Some(mount) = line.split_whitespace().nth(1) else {
                    continue;
                };
                // External drives and SD cards sit under /run/media on Fedora, Arch and SteamOS.
                if !mount.starts_with('/')
                    || !mount.starts_with("/run/media/")
                        && ["/proc", "/sys", "/dev", "/run", "/snap", "/boot"]
                            .iter()
                            .any(|prefix| {
                                mount == *prefix || mount.starts_with(&format!("{prefix}/"))
                            })
                {
                    continue;
                }
                let path = PathBuf::from(mount);
                if path.is_dir() && !roots.iter().any(|existing| existing == &path) {
                    roots.push(path);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    roots.push(PathBuf::from("/Volumes"));
    #[cfg(windows)]
    let skip = [
        "Windows",
        "Program Files",
        "Program Files (x86)",
        "ProgramData",
        "$Recycle.Bin",
        "System Volume Information",
        "Recovery",
        "PerfLogs",
        "Users",
        "AppData",
        "$WinREAgent",
    ];
    #[cfg(not(windows))]
    let skip = [
        "proc",
        "sys",
        "dev",
        "run",
        "snap",
        "tmp",
        ".cache",
        "node_modules",
        "target",
        "AppData",
        "Windows",
        "System Volume Information",
        "lost+found",
        // macOS asks for permission before a program may look into these.
        "Library",
        "Pictures",
        "Music",
        "Movies",
    ];
    find_game_in_roots(&roots, &skip, timeout)
}

/// Validates the ports folder against the chosen game folder. Returns the ready message or reason.
pub fn check_ports_folder(game_raw: &str, ports_raw: &str) -> Result<String, String> {
    let game_clean = clean_folder_input(game_raw);
    let ports_clean = clean_folder_input(ports_raw);
    if ports_clean.is_empty() {
        return Err("Pick a folder for ports.".to_owned());
    }
    if game_clean.is_empty() || !Path::new(&game_clean).is_dir() {
        return Err("Pick a valid game folder first.".to_owned());
    }
    let game = absolute_lexical(Path::new(&game_clean));
    let ports = absolute_lexical(Path::new(&ports_clean));
    if !has_normal_component(&ports) {
        return Err("Pick a folder for ports, not a whole drive.".to_owned());
    }
    let root = volume_root(&ports);
    if let Err(error) = validate_workspace(&ports, Some(&game), &root) {
        return Err(match error {
            WorkspaceError::ContainsGame => {
                "That folder contains your game folder. Choose a folder beside it instead."
                    .to_owned()
            }
            other => other.to_string(),
        });
    }
    if ports.starts_with(&game) {
        return Err(
            "This folder is inside your game folder. Choose a folder beside it instead.".to_owned(),
        );
    }
    if !same_filesystem(&game, &ports) {
        #[cfg(windows)]
        let message = "This folder is on another drive. Pick one on the game's drive. Hardlinks cannot cross drives.";
        #[cfg(not(windows))]
        let message = "This folder is on another filesystem. Pick one on the game's filesystem. Hardlinks cannot cross filesystems.";
        return Err(message.to_owned());
    }
    Ok(READY_PORTS.to_owned())
}

/// Suggested default ports folder for the chosen game folder.
pub fn suggest_ports_folder(local_root: &Path, game_raw: &str) -> String {
    let game = clean_folder_input(game_raw);
    if game.is_empty() {
        return String::new();
    }
    let mut settings = Settings::empty();
    settings.set("gameFolder", Value::String(game));
    crate::ports::workspace_path(local_root, &settings)
        .to_string_lossy()
        .into_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyAnswer {
    Share,
    Refuse,
    Later,
}

/// Applies one anonymous-data consent answer with the existing WPF/GTK semantics.
pub fn record_privacy(local_root: &Path, answer: PrivacyAnswer) -> Result<Settings, String> {
    let settings = store::update_settings(local_root, |settings| {
        settings.set(
            "shareAskedVersion",
            Value::String(env!("CARGO_PKG_VERSION").to_owned()),
        );
        match answer {
            PrivacyAnswer::Share => settings.set("shareData", Value::Bool(true)),
            PrivacyAnswer::Refuse => settings.set("shareData", Value::Bool(false)),
            PrivacyAnswer::Later => {}
        }
    })
    .map_err(|error| error.to_string())?;
    if matches!(answer, PrivacyAnswer::Share) {
        let _ = crate::board::install_id(local_root, &settings);
    }
    Ok(store::load_settings(local_root))
}

/// Validates both folders, creates the ports folder and saves `gameFolder`/`workspaceRoot`.
pub fn save_folders(
    local_root: &Path,
    game_raw: &str,
    ports_raw: &str,
) -> Result<Settings, String> {
    let game_clean = clean_folder_input(game_raw);
    let ports_clean = clean_folder_input(ports_raw);
    let check = check_game_folder(&game_clean);
    if !check.ready() {
        return Err(check
            .reason()
            .unwrap_or("Pick the folder that holds GTA VI to continue.")
            .to_owned());
    }
    // A folder above the game's own is easy to pick, and some ports then miss half of the files.
    let game_clean = crate::install::game_content_dir(Path::new(&game_clean))
        .to_string_lossy()
        .into_owned();
    check_ports_folder(&game_clean, &ports_clean)?;

    let game_abs = absolute_lexical(Path::new(&game_clean));
    let ports_abs = absolute_lexical(Path::new(&ports_clean));
    fs::create_dir_all(&ports_abs)
        .map_err(|error| format!("Could not create the ports folder: {error}"))?;

    let suggested = suggest_ports_folder(local_root, &game_clean);
    let suggested_abs = absolute_lexical(Path::new(&suggested));
    let workspace = if same_path(&ports_abs, &suggested_abs) {
        Value::Null
    } else {
        Value::String(ports_abs.to_string_lossy().into_owned())
    };
    store::update_settings(local_root, |settings| {
        settings.set(
            "gameFolder",
            Value::String(game_abs.to_string_lossy().into_owned()),
        );
        settings.set("workspaceRoot", workspace);
        mark_seen(settings);
    })
    .map_err(|error| error.to_string())
}

fn absolute_lexical(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Path::new(std::path::MAIN_SEPARATOR_STR)),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(name) => normalized.push(name),
        }
    }
    normalized
}

fn volume_root(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let mut root = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => root.push(prefix.as_os_str()),
                Component::RootDir => {
                    root.push("\\");
                    break;
                }
                _ => break,
            }
        }
        if root.as_os_str().is_empty() {
            root.push("\\");
        }
        root
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        PathBuf::from("/")
    }
}

#[cfg(windows)]
fn same_filesystem(a: &Path, b: &Path) -> bool {
    volume_root(a)
        .to_string_lossy()
        .eq_ignore_ascii_case(&volume_root(b).to_string_lossy())
}

/// Nothing is linked for a Mac port, so its folder can be on any drive.
#[cfg(target_os = "macos")]
fn same_filesystem(_a: &Path, _b: &Path) -> bool {
    true
}

#[cfg(all(unix, not(target_os = "macos")))]
fn same_filesystem(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let left = fs::metadata(existing_ancestor(a)).ok();
    let right = fs::metadata(existing_ancestor(b)).ok();
    match (left, right) {
        (Some(left), Some(right)) => left.dev() == right.dev(),
        _ => true,
    }
}

#[cfg(not(any(windows, unix)))]
fn same_filesystem(_a: &Path, _b: &Path) -> bool {
    true
}

#[cfg(all(unix, not(target_os = "macos")))]
fn existing_ancestor(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    loop {
        if current.exists() {
            return current;
        }
        if !current.pop() {
            return current;
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}
