//! Linux Proton/Wine launch adapter, ported from `linux/vicelauncher/services/proton.py`.
//!
//! Finds installed Proton builds, decides whether a port needs Windows compatibility, builds the
//! command and environment, prepares the isolated prefix once per Proton/settings signature, and
//! cleans up its wineserver.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vl_core::settings::Settings;

const WINDOWS_EXTENSIONS: [&str; 5] = [".exe", ".bat", ".cmd", ".msi", ".com"];
const KNOWN_RUNTIMES: [(&str, &str); 4] = [
    ("1070560", "SteamLinuxRuntime"),
    ("1391110", "SteamLinuxRuntime_soldier"),
    ("1628350", "SteamLinuxRuntime_sniper"),
    ("4183110", "SteamLinuxRuntime_4"),
];
const SYSTEM_COMPAT_DIRS: [&str; 2] = [
    "/usr/share/steam/compatibilitytools.d",
    "/usr/local/share/steam/compatibilitytools.d",
];
const PREFIX_MARKER: &str = ".vicelauncher-prefix.json";
const FAILED_LIST: &str = ".vicelauncher-proton-failed";
const SIGNATURE_PREFIXES: [&str; 5] = [
    "PROTON_",
    "DXVK_",
    "VKD3D_",
    "WINEDLLOVERRIDES",
    "STEAM_COMPAT_CONFIG",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamRuntime {
    pub appid: String,
    pub name: String,
    pub path: PathBuf,
    pub entry_point: Option<PathBuf>,
}

impl SteamRuntime {
    pub fn present(&self) -> bool {
        self.entry_point.as_ref().is_some_and(|path| path.is_file())
    }

    fn label(&self) -> String {
        if self.present() {
            self.name.clone()
        } else if let Some((_, name)) = KNOWN_RUNTIMES
            .iter()
            .find(|(appid, _)| *appid == self.appid)
        {
            format!("{name} missing")
        } else {
            format!("app {} missing", self.appid)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtonInstall {
    pub name: String,
    pub path: PathBuf,
    pub script: PathBuf,
    pub version: String,
    pub source: String,
    pub require_appid: Option<String>,
    pub runtime: Option<SteamRuntime>,
    pub wine: Option<PathBuf>,
    pub wineserver: Option<PathBuf>,
    pub steam_root: Option<PathBuf>,
}

impl ProtonInstall {
    pub fn noop_exe(&self) -> Option<PathBuf> {
        [
            "files/lib/wine/x86_64-windows/cmd.exe",
            "files/lib64/wine/x86_64-windows/cmd.exe",
            "dist/lib64/wine/x86_64-windows/cmd.exe",
            "files/lib64/wine/cmd.exe",
            "dist/lib64/wine/cmd.exe",
        ]
        .iter()
        .map(|rel| self.path.join(rel))
        .find(|path| path.is_file())
    }

    fn runtime_ok(&self) -> bool {
        self.require_appid.is_none() || self.runtime.as_ref().is_some_and(SteamRuntime::present)
    }
}

#[derive(Debug, Clone, Default)]
pub struct LaunchPlan {
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub uses_proton: bool,
    pub proton: Option<ProtonInstall>,
    pub compatdata: Option<PathBuf>,
    pub wineserver: Option<PathBuf>,
    pub runner: String,
    pub notes: Vec<String>,
    /// One-off Proton prefix preparation, run before `argv`.
    pub setup_argv: Option<Vec<String>>,
    /// Steam-style command, used when the prepared overrides are unavailable.
    pub classic_argv: Option<Vec<String>>,
    pub signature: String,
}

impl LaunchPlan {
    pub fn label(&self) -> String {
        if !self.uses_proton {
            return "Native Linux".to_owned();
        }
        if self.runner == "umu" {
            return "Proton · umu-run".to_owned();
        }
        if self.runner == "wine" {
            return format!(
                "Wine · {}",
                self.argv.first().map(String::as_str).unwrap_or("wine")
            );
        }
        let name = self
            .proton
            .as_ref()
            .map(|proton| proton.name.as_str())
            .unwrap_or("Proton");
        format!(
            "Proton · {name}{}",
            if self.runner == "slr" { " · SLR" } else { "" }
        )
    }

    pub fn wineprefix(&self) -> Option<PathBuf> {
        self.compatdata.as_ref().map(|path| path.join("pfx"))
    }
}

/// `MZ` / `#!` / ELF detection, plus Windows extensions when the file is not recognised.
pub fn binary_kind(path: &Path) -> &'static str {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    if fs::File::open(path)
        .and_then(|file| file.take(4).read_to_end(&mut bytes))
        .is_err()
    {
        return "unknown";
    }
    if bytes.starts_with(b"MZ") {
        "pe"
    } else if bytes.starts_with(b"\x7fELF") {
        "elf"
    } else if bytes.starts_with(b"#!") {
        "script"
    } else {
        "unknown"
    }
}

/// True when the target is a Windows program; `mode` is `auto`, `proton` or `native`.
pub fn needs_proton(exe: &Path, mode: &str) -> bool {
    let mode = mode.trim().to_ascii_lowercase();
    if mode == "proton" {
        return true;
    }
    if mode == "native" {
        return false;
    }
    match binary_kind(exe) {
        "pe" => true,
        "elf" | "script" => false,
        _ => {
            let lower = exe.to_string_lossy().to_ascii_lowercase();
            WINDOWS_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
        }
    }
}

/// An absolute Linux path as Wine sees it through its `Z:` drive.
pub fn to_wine_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let absolute = if text.starts_with('/') {
        text
    } else {
        let cwd = std::env::current_dir()
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        format!("{}/{}", cwd.trim_end_matches('/'), text)
    };
    format!("Z:{}", absolute.replace('/', "\\"))
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn expand_home(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if (trimmed == "~" || trimmed.starts_with("~/"))
        && let Some(home) = home_dir()
    {
        let rest = trimmed.trim_start_matches('~').trim_start_matches('/');
        return if rest.is_empty() {
            home
        } else {
            home.join(rest)
        };
    }
    PathBuf::from(trimmed)
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn real_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| absolute(path))
}

// ------------------------------------------------------------------------------------------ VDF

#[derive(Debug, Clone, PartialEq)]
enum Vdf {
    Str(String),
    Block(Vec<(String, Vdf)>),
}

fn parse_vdf(text: &str) -> Vdf {
    let mut tokens: Vec<(char, String)> = Vec::new();
    for raw in text.lines() {
        let mut chars = raw.chars().peekable();
        while let Some(&ch) = chars.peek() {
            if ch.is_whitespace() {
                chars.next();
                continue;
            }
            if ch == '/' {
                let mut look = chars.clone();
                look.next();
                if look.peek() == Some(&'/') {
                    break;
                }
            }
            if ch == '"' || ch == '{' || ch == '}' {
                chars.next();
                if ch == '"' {
                    let mut value = String::new();
                    while let Some(c) = chars.next() {
                        if c == '\\' {
                            if let Some(next) = chars.next() {
                                value.push(next);
                            }
                        } else if c == '"' {
                            break;
                        } else {
                            value.push(c);
                        }
                    }
                    tokens.push(('s', value));
                } else {
                    tokens.push((ch, ch.to_string()));
                }
                continue;
            }
            let mut token = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                    break;
                }
                token.push(c);
                chars.next();
            }
            if !token.is_empty() {
                tokens.push(('s', token));
            }
        }
    }

    fn block(tokens: &[(char, String)], pos: &mut usize) -> Vec<(String, Vdf)> {
        let mut out = Vec::new();
        while *pos < tokens.len() {
            let (kind, value) = &tokens[*pos];
            if kind == &'}' {
                *pos += 1;
                return out;
            }
            if kind != &'s' {
                *pos += 1;
                continue;
            }
            let key = value.clone();
            *pos += 1;
            if *pos >= tokens.len() {
                break;
            }
            let (next_kind, next_value) = &tokens[*pos];
            if next_kind == &'{' {
                *pos += 1;
                out.push((key, Vdf::Block(block(tokens, pos))));
            } else if next_kind == &'s' {
                out.push((key, Vdf::Str(next_value.clone())));
                *pos += 1;
            }
        }
        out
    }

    let mut pos = 0;
    Vdf::Block(block(&tokens, &mut pos))
}

fn vdf_get<'a>(value: &'a Vdf, keys: &[&str]) -> Option<&'a Vdf> {
    let mut current = value;
    for wanted in keys {
        let Vdf::Block(entries) = current else {
            return None;
        };
        let (_, next) = entries
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(wanted))?;
        current = next;
    }
    Some(current)
}

fn vdf_text(value: Option<&Vdf>) -> Option<&str> {
    match value {
        Some(Vdf::Str(text)) => Some(text),
        _ => None,
    }
}

fn read_vdf(path: &Path) -> Vdf {
    fs::read_to_string(path)
        .map(|text| parse_vdf(&text))
        .unwrap_or(Vdf::Block(Vec::new()))
}

// ----------------------------------------------------------------------------------- discovery

pub(crate) fn steam_roots() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(extra) = std::env::var_os("VICELAUNCHER_STEAM_ROOTS") {
        candidates
            .extend(std::env::split_paths(&extra).filter(|path| !path.as_os_str().is_empty()));
    } else if let Some(home) = home_dir() {
        let xdg_data = std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share"));
        #[cfg(target_os = "macos")]
        candidates.push(home.join("Library/Application Support/Steam"));
        candidates.extend([
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            home.join(".steam/root"),
            home.join(".steam/debian-installation"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
            home.join("snap/steam/common/.local/share/Steam"),
            xdg_data.join("Steam"),
        ]);
    }
    let mut seen = std::collections::HashSet::new();
    let mut roots = Vec::new();
    for candidate in candidates {
        let real = real_path(&candidate);
        if !seen.insert(real.clone()) {
            continue;
        }
        if real.join("steamapps").is_dir() || real.join("compatibilitytools.d").is_dir() {
            roots.push(real);
        }
    }
    roots
}

/// The account number Steam marks as the last one signed in.
pub(crate) fn most_recent_steam_account(root: &Path) -> Option<u64> {
    let users = read_vdf(&root.join("config").join("loginusers.vdf"));
    let Some(Vdf::Block(users)) = vdf_get(&users, &["users"]) else {
        return None;
    };
    let (id, _) = users
        .iter()
        .find(|(_, user)| vdf_text(vdf_get(user, &["MostRecent"])) == Some("1"))?;
    // Folders are named after the lower half of the long account id.
    id.parse::<u64>().ok().map(|id| id & 0xFFFF_FFFF)
}

fn library_folders(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    let vdf = read_vdf(&root.join("steamapps").join("libraryfolders.vdf"));
    if let Some(Vdf::Block(folders)) =
        vdf_get(&vdf, &["libraryfolders"]).or_else(|| vdf_get(&vdf, &["LibraryFolders"]))
    {
        for (_, value) in folders {
            let path = match value {
                Vdf::Block(_) => vdf_text(vdf_get(value, &["path"])),
                Vdf::Str(text) if text.contains('/') => Some(text.as_str()),
                _ => None,
            };
            if let Some(path) = path.filter(|path| !path.is_empty()) {
                libs.push(PathBuf::from(path));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for lib in libs {
        let real = real_path(&lib);
        if seen.insert(real.clone()) && real.join("steamapps").is_dir() {
            out.push(real);
        }
    }
    out
}

fn is_valid_proton_dir(dir: &Path) -> bool {
    dir.join("proton").is_file()
        && (dir.join("toolmanifest.vdf").is_file()
            || dir.join("files/bin/wine").is_file()
            || dir.join("dist/bin/wine").is_file())
}

fn first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|path| path.is_file()).cloned()
}

fn resolve_runtime(appid: &str, libraries: &[PathBuf]) -> SteamRuntime {
    for lib in libraries {
        let acf = read_vdf(
            &lib.join("steamapps")
                .join(format!("appmanifest_{appid}.acf")),
        );
        if let Some(installdir) =
            vdf_text(vdf_get(&acf, &["AppState", "installdir"])).filter(|name| !name.is_empty())
        {
            let path = lib.join("steamapps").join("common").join(installdir);
            let entry = path.join("_v2-entry-point");
            if entry.is_file() {
                return SteamRuntime {
                    appid: appid.to_owned(),
                    name: installdir.to_owned(),
                    path,
                    entry_point: Some(entry),
                };
            }
        }
    }
    if let Some((_, folder)) = KNOWN_RUNTIMES.iter().find(|(id, _)| *id == appid) {
        for lib in libraries {
            let path = lib.join("steamapps").join("common").join(folder);
            let entry = path.join("_v2-entry-point");
            if entry.is_file() {
                return SteamRuntime {
                    appid: appid.to_owned(),
                    name: (*folder).to_owned(),
                    path,
                    entry_point: Some(entry),
                };
            }
        }
    }
    let name = KNOWN_RUNTIMES
        .iter()
        .find(|(id, _)| *id == appid)
        .map(|(_, name)| (*name).to_owned())
        .unwrap_or_else(|| format!("app {appid}"));
    SteamRuntime {
        appid: appid.to_owned(),
        name,
        path: PathBuf::new(),
        entry_point: None,
    }
}

fn read_version_file(dir: &Path) -> String {
    fs::read_to_string(dir.join("version"))
        .ok()
        .and_then(|text| text.split_whitespace().last().map(str::to_owned))
        .unwrap_or_default()
}

fn display_name(dir: &Path) -> String {
    let vdf = read_vdf(&dir.join("compatibilitytool.vdf"));
    if let Some(Vdf::Block(tools)) = vdf_get(&vdf, &["compatibilitytools", "compat_tools"]) {
        for (_, value) in tools {
            if let Some(name) = vdf_text(vdf_get(value, &["display_name"]))
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                return name.to_owned();
            }
        }
    }
    dir.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Proton")
        .to_owned()
}

fn make_install(
    dir: &Path,
    source: &str,
    libraries: &[PathBuf],
    steam_root: Option<&Path>,
) -> ProtonInstall {
    let manifest = read_vdf(&dir.join("toolmanifest.vdf"));
    let require_appid = vdf_text(vdf_get(&manifest, &["manifest", "require_tool_appid"]))
        .filter(|appid| !appid.is_empty())
        .map(str::to_owned);
    let runtime = require_appid
        .as_deref()
        .map(|appid| resolve_runtime(appid, libraries));
    ProtonInstall {
        name: display_name(dir),
        path: dir.to_path_buf(),
        script: dir.join("proton"),
        version: read_version_file(dir),
        source: source.to_owned(),
        require_appid,
        runtime,
        wine: first_existing(&[dir.join("files/bin/wine"), dir.join("dist/bin/wine")]),
        wineserver: first_existing(&[
            dir.join("files/bin/wineserver"),
            dir.join("dist/bin/wineserver"),
        ]),
        steam_root: steam_root.map(Path::to_path_buf),
    }
}

fn client_install_path(proton: Option<&ProtonInstall>, fallback: &Path) -> PathBuf {
    if let Some(root) = proton
        .and_then(|proton| proton.steam_root.clone())
        .or_else(|| steam_roots().into_iter().next())
    {
        return root;
    }
    if let Some(proton) = proton {
        let real = real_path(&proton.path);
        if let Some(parent) = real.parent()
            && parent.file_name().and_then(|name| name.to_str()) == Some("compatibilitytools.d")
            && let Some(root) = parent.parent()
        {
            return root.to_path_buf();
        }
    }
    fallback.to_path_buf()
}

fn version_numbers(text: &str) -> (i64, i64, i64) {
    let token = text.split_whitespace().last().unwrap_or("");
    let numbers: Vec<i64> = token
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<i64>().ok())
        .filter(|value| *value < 100_000)
        .take(3)
        .collect();
    (
        numbers.first().copied().unwrap_or(0),
        numbers.get(1).copied().unwrap_or(0),
        numbers.get(2).copied().unwrap_or(0),
    )
}

fn rank_key(proton: &ProtonInstall) -> (u8, u8, (i64, i64, i64), i64) {
    let name = proton.name.to_ascii_lowercase();
    let version = proton.version.to_ascii_lowercase();
    let mut numbers = version_numbers(&proton.version);
    if numbers == (0, 0, 0) {
        numbers = version_numbers(&proton.name);
    }
    let (tier, ver) = if name.contains("experimental") || version.starts_with("experimental") {
        (3, numbers)
    } else if name.starts_with("ge-proton") || version.starts_with("ge-proton") {
        (2, numbers)
    } else if name.contains("hotfix") || version.starts_with("hotfix") {
        (1, (9, 99, 0))
    } else if name.starts_with("proton") {
        (1, numbers)
    } else {
        (0, numbers)
    };
    let beta = i64::from(name.contains("beta"));
    (u8::from(proton.runtime_ok()), tier, ver, -beta)
}

fn list_dir_sorted(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// Every valid Proton build on this machine, best first.
pub fn discover_protons(roots: Option<&[PathBuf]>, system_dirs: &[&str]) -> Vec<ProtonInstall> {
    let roots = roots.map(<[PathBuf]>::to_vec).unwrap_or_else(steam_roots);
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in &roots {
        for lib in library_folders(root) {
            if !libraries.contains(&lib) {
                libraries.push(lib);
            }
        }
    }
    let primary_root = roots.first().cloned();
    let mut found: BTreeMap<PathBuf, ProtonInstall> = BTreeMap::new();
    let mut consider = |dir: &Path, source: &str, root: Option<&Path>| {
        let real = real_path(dir);
        if found.contains_key(&real) || !real.is_dir() || !is_valid_proton_dir(&real) {
            return;
        }
        found.insert(
            real.clone(),
            make_install(&real, source, &libraries, root.or(primary_root.as_deref())),
        );
    };
    for root in &roots {
        for dir in list_dir_sorted(&root.join("compatibilitytools.d")) {
            consider(&dir, "compatibilitytools.d", Some(root));
        }
    }
    for sysdir in system_dirs {
        let sysdir = sysdir.trim_end_matches('/');
        let root = Path::new(sysdir)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        // Steam's own folder where there is one, as Steam itself passes it to these.
        let root = primary_root.as_deref().or(root);
        for dir in list_dir_sorted(Path::new(sysdir)) {
            consider(&dir, "system", root);
        }
    }
    for lib in &libraries {
        let owner = roots
            .iter()
            .find(|root| library_folders(root).contains(lib))
            .or(primary_root.as_ref());
        for dir in list_dir_sorted(&lib.join("steamapps").join("common")) {
            consider(&dir, "steam", owner.map(PathBuf::as_path));
        }
    }
    let mut protons: Vec<ProtonInstall> = found.into_values().collect();
    protons.sort_by_key(|left| std::cmp::Reverse(rank_key(left)));
    protons
}

/// The compatibility tool picked in Steam for all other titles, by Steam's own name for it.
fn steam_default_tool(roots: &[PathBuf]) -> Option<String> {
    roots.iter().find_map(|root| {
        let config = read_vdf(&root.join("config").join("config.vdf"));
        let keys = [
            "InstallConfigStore",
            "Software",
            "Valve",
            "Steam",
            "CompatToolMapping",
            "0",
            "name",
        ];
        vdf_text(vdf_get(&config, &keys))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    })
}

/// Whether Steam means this Proton by `tool`, for example `proton_9` or `GE-Proton10-1`.
fn answers_to(proton: &ProtonInstall, tool: &str) -> bool {
    let tool = tool.to_ascii_lowercase();
    let folder = proton
        .path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if folder == tool {
        return true;
    }
    let vdf = read_vdf(&proton.path.join("compatibilitytool.vdf"));
    if let Some(Vdf::Block(tools)) = vdf_get(&vdf, &["compatibilitytools", "compat_tools"])
        && tools.iter().any(|(key, _)| key.eq_ignore_ascii_case(&tool))
    {
        return true;
    }
    // Valve's own have no such file: proton_9 is "Proton 9.0", proton_513 is "Proton 5.13".
    let Some(rest) = tool
        .strip_prefix("proton_")
        .filter(|_| proton.source == "steam" && folder.starts_with("proton"))
    else {
        return false;
    };
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    let (wanted, here) = (digits(rest), digits(&folder));
    if wanted.is_empty() {
        folder.contains(rest)
    } else {
        here == wanted || here == format!("{wanted}0")
    }
}

/// Steam's default first, then best first; those that failed for this port come last.
fn auto_order(
    protons: &[ProtonInstall],
    steam_default: Option<&str>,
    failed: &[String],
) -> Vec<ProtonInstall> {
    let mut order = protons.to_vec();
    order.sort_by_key(|proton| {
        (
            failed.contains(&failure_line(proton)),
            !steam_default.is_some_and(|tool| answers_to(proton, tool)),
        )
    });
    order
}

/// With the version, so an updated Proton gets another chance.
fn failure_line(proton: &ProtonInstall) -> String {
    format!("{}|{}", proton.path.display(), proton.version)
}

fn failed_protons(compatdata: &Path) -> Vec<String> {
    fs::read_to_string(compatdata.join(FAILED_LIST))
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Remembers that this plan's Proton could not set up the port. True when the launcher may take
/// another one: the person did not choose it, and one is left that has not failed.
pub fn try_another(settings: &Settings, plan: &LaunchPlan, protons: &[ProtonInstall]) -> bool {
    let (Some(proton), Some(compatdata)) = (&plan.proton, &plan.compatdata) else {
        return false;
    };
    if is_chosen(settings, proton) {
        return false;
    }
    let list = compatdata.join(FAILED_LIST);
    let mut failed = failed_protons(compatdata);
    failed.push(failure_line(proton));
    if protons
        .iter()
        .all(|proton| failed.contains(&failure_line(proton)))
    {
        // Nothing worked, so the next start begins from the top again.
        let _ = fs::remove_file(list);
        return false;
    }
    fs::write(list, failed.join("\n")).is_ok()
}

pub fn discover() -> Vec<ProtonInstall> {
    discover_protons(None, &SYSTEM_COMPAT_DIRS)
}

/// Whether this is the Proton picked in Settings.
pub fn is_chosen(settings: &Settings, proton: &ProtonInstall) -> bool {
    let want = settings.string("protonVersion").unwrap_or("").trim();
    !want.is_empty()
        && !want.eq_ignore_ascii_case("auto")
        && (proton.name == want || proton.path == real_path(&expand_home(want)))
}

/// The Proton picked in Settings, if it is still there.
pub fn pick_proton(settings: &Settings, protons: &[ProtonInstall]) -> Option<ProtonInstall> {
    let want = settings
        .string("protonVersion")
        .unwrap_or("auto")
        .trim()
        .to_owned();
    if !want.is_empty() && !want.eq_ignore_ascii_case("auto") {
        let expanded = expand_home(&want);
        let real = real_path(&expanded);
        if let Some(proton) = protons
            .iter()
            .find(|proton| proton.path == real || proton.name == want)
        {
            return Some(proton.clone());
        }
        if real.is_dir() && is_valid_proton_dir(&real) {
            let roots = steam_roots();
            let mut libraries: Vec<PathBuf> = Vec::new();
            for root in &roots {
                for lib in library_folders(root) {
                    if !libraries.contains(&lib) {
                        libraries.push(lib);
                    }
                }
            }
            return Some(make_install(
                &real,
                "manual",
                &libraries,
                roots.first().map(PathBuf::as_path),
            ));
        }
    }
    None
}

// ------------------------------------------------------------------------------------ tools/gpu

fn has_nvidia_gpu() -> bool {
    if Path::new("/proc/driver/nvidia/version").exists() {
        return true;
    }
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let vendor = entry.path().join("device").join("vendor");
            if let Ok(text) = fs::read_to_string(&vendor)
                && text.trim().eq_ignore_ascii_case("0x10de")
            {
                return true;
            }
        }
    }
    false
}

/// PATH plus the user tool folders a desktop-launched app often misses.
pub fn tool_path(base: Option<&str>) -> String {
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(home) = home_dir() {
        folders.push(
            std::env::var_os("CARGO_HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".cargo"))
                .join("bin"),
        );
        folders.push(PathBuf::from("/home/linuxbrew/.linuxbrew/bin"));
        folders.push(home.join(".linuxbrew/bin"));
        folders.push(home.join(".local/bin"));
    }
    folders.extend([
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/local/sbin"),
        PathBuf::from("/usr/sbin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/sbin"),
        PathBuf::from("/bin"),
    ]);
    let current = base
        .map(str::to_owned)
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default();
    let mut parts: Vec<String> = std::env::split_paths(&current)
        .map(|path| path.to_string_lossy().into_owned())
        .filter(|part| !part.is_empty())
        .collect();
    for folder in folders {
        let text = folder.to_string_lossy().into_owned();
        if !parts.contains(&text) && folder.is_dir() {
            parts.push(text);
        }
    }
    std::env::join_paths(parts)
        .map(|joined| joined.to_string_lossy().into_owned())
        .unwrap_or(current)
}

fn which(name: &str) -> Option<PathBuf> {
    if name == "proton" {
        return None;
    }
    let path = tool_path(None);
    std::env::split_paths(&path)
        .map(|folder| folder.join(name))
        .find(|candidate| candidate.is_file())
}

// ----------------------------------------------------------------------------------- command

fn parse_env_pairs(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in text.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                } else if ch.is_whitespace() {
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                } else {
                    current.push(ch);
                }
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    for item in tokens {
        let Some((key, value)) = item.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let mut chars = key.chars();
        let valid = chars
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if valid {
            out.insert(key.to_owned(), value.to_owned());
        }
    }
    out
}

fn unique_paths(paths: &[Option<PathBuf>]) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for path in paths.iter().flatten() {
        let absolute = absolute(path);
        if seen.insert(absolute.clone()) {
            out.push(absolute);
        }
    }
    out
}

pub fn prefix_signature(proton: &ProtonInstall, env: &BTreeMap<String, String>) -> String {
    let mut switches = Map::new();
    for (key, value) in env {
        if SIGNATURE_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
        {
            switches.insert(key.clone(), Value::String(value.clone()));
        }
    }
    let mut root = Map::new();
    root.insert(
        "proton".to_owned(),
        Value::String(proton.path.to_string_lossy().into_owned()),
    );
    root.insert("version".to_owned(), Value::String(proton.version.clone()));
    root.insert("env".to_owned(), Value::Object(switches));
    serde_json::to_string(&Value::Object(root)).unwrap_or_default()
}

fn env_dump_path(compatdata: &Path) -> PathBuf {
    compatdata.join("vicelauncher-env.txt")
}

fn prefix_overrides(compatdata: &Path, signature: &str) -> Option<String> {
    if !compatdata.join("pfx").is_dir() {
        return None;
    }
    let raw = fs::read_to_string(compatdata.join(PREFIX_MARKER)).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    if value.get("signature").and_then(Value::as_str) != Some(signature) {
        return None;
    }
    value
        .get("overrides")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub fn parse_env_dump(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.replace('\r', "").lines() {
        if line.starts_with('=') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_ascii_uppercase();
            if !key.is_empty() {
                out.insert(key, value.to_owned());
            }
        }
    }
    out
}

/// After the setup step, read Proton's environment dump, record its DLL overrides and apply them.
pub fn mark_prefix_ready(plan: &mut LaunchPlan) -> bool {
    if plan.proton.is_none() {
        return false;
    }
    let Some(compatdata) = plan.compatdata.clone() else {
        return false;
    };
    let dump = env_dump_path(&compatdata);
    let Ok(text) = fs::read_to_string(&dump) else {
        return false;
    };
    let _ = fs::remove_file(&dump);
    let env = parse_env_dump(&text);
    let Some(overrides) = env
        .get("WINEDLLOVERRIDES")
        .filter(|value| !value.trim().is_empty())
        .cloned()
    else {
        return false;
    };
    let marker = serde_json::json!({"signature": plan.signature, "overrides": overrides});
    if let Ok(text) = serde_json::to_string_pretty(&marker) {
        let _ = fs::write(compatdata.join(PREFIX_MARKER), text);
    }
    plan.env.insert("WINEDLLOVERRIDES".to_owned(), overrides);
    true
}

#[allow(clippy::too_many_arguments)]
pub fn build_proton_command(
    exe_path: &Path,
    argv: &[String],
    settings: &Settings,
    port_dir: &Path,
    workdir: &Path,
    game_folder: Option<&Path>,
    workspace_root: Option<&Path>,
    flag_env: &BTreeMap<String, String>,
    protons: Option<&[ProtonInstall]>,
    nvidia: Option<bool>,
    proton_override: Option<&ProtonInstall>,
) -> Result<LaunchPlan, String> {
    let compatdata = port_dir.join("compatdata");
    fs::create_dir_all(&compatdata)
        .map_err(|error| format!("{}: {error}", compatdata.display()))?;
    let discovered: Vec<ProtonInstall> = protons
        .map(<[ProtonInstall]>::to_vec)
        .unwrap_or_else(discover);
    let mut proton = proton_override
        .cloned()
        .or_else(|| pick_proton(settings, &discovered));
    let mut notes: Vec<String> = Vec::new();
    if proton.is_none() {
        let tool = steam_default_tool(&steam_roots());
        proton = auto_order(&discovered, tool.as_deref(), &failed_protons(&compatdata))
            .into_iter()
            .next();
        if let (Some(tool), Some(used)) = (&tool, &proton)
            && !answers_to(used, tool)
        {
            notes.push(if discovered.iter().any(|proton| answers_to(proton, tool)) {
                format!(
                    "Steam's default Proton ({tool}) could not set up this port before, so {} is used.",
                    used.name
                )
            } else {
                format!(
                    "Steam's default Proton ({tool}) is not installed, so {} is used. Install it from your Steam library.",
                    used.name
                )
            });
        }
    }
    let mut env: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let want = settings.string("protonVersion").unwrap_or("").trim();
    if let Some(used) = &proton
        && proton_override.is_none()
        && !want.is_empty()
        && !want.eq_ignore_ascii_case("auto")
        && !is_chosen(settings, used)
    {
        notes.push(format!(
            "The Proton chosen in Settings ({want}) was not found, so {} is used.",
            used.name
        ));
    }
    let steam_root = client_install_path(proton.as_ref(), &compatdata);
    env.insert(
        "STEAM_COMPAT_DATA_PATH".to_owned(),
        compatdata.to_string_lossy().into_owned(),
    );
    // Proton's setup_prefix reads this unconditionally; on a Steam-less machine use its own
    // root when discovered from /usr/share/steam, otherwise an existing fallback directory (#323).
    env.insert(
        "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_owned(),
        steam_root.to_string_lossy().into_owned(),
    );
    env.insert(
        "STEAM_COMPAT_INSTALL_PATH".to_owned(),
        absolute(workdir).to_string_lossy().into_owned(),
    );
    for key in ["STEAM_COMPAT_APP_ID", "SteamAppId", "SteamGameId"] {
        env.insert(key.to_owned(), "0".to_owned());
    }
    let home = home_dir().map(|path| real_path(&path));
    let game_real = game_folder.map(real_path);
    let mut mounts: Vec<Option<PathBuf>> = vec![
        game_folder.map(Path::to_path_buf),
        game_real,
        workspace_root.map(Path::to_path_buf),
        Some(port_dir.to_path_buf()),
        Some(compatdata.clone()),
        Some(absolute(workdir)),
    ];
    if let (Some(proton), Some(home)) = (&proton, &home)
        && !proton.path.starts_with(home)
    {
        mounts.push(Some(proton.path.clone()));
    }
    env.insert(
        "STEAM_COMPAT_MOUNTS".to_owned(),
        unique_paths(&mounts)
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(":"),
    );
    let nvidia = nvidia.unwrap_or_else(has_nvidia_gpu);
    if nvidia {
        if settings.boolean("protonEnableNvapi", true) {
            env.insert("PROTON_ENABLE_NVAPI".to_owned(), "1".to_owned());
            env.insert("PROTON_HIDE_NVIDIA_GPU".to_owned(), "0".to_owned());
        }
        for (key, value) in [
            ("VKD3D_DISABLE_EXTENSIONS", "VK_NV_raw_access_chains"),
            ("VKD3D_CONFIG", "no_descriptor_heap"),
            ("__GL_SHADER_DISK_CACHE", "1"),
            ("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1"),
            ("__GL_SHADER_DISK_CACHE_SIZE", "4294967296"),
        ] {
            env.entry(key.to_owned())
                .or_insert_with(|| value.to_owned());
        }
    }
    env.extend(parse_env_pairs(
        settings.string("protonExtraEnv").unwrap_or(""),
    ));
    env.extend(flag_env.clone());

    if let Some(proton) = proton
        && proton.script.is_file()
    {
        let slr = proton
            .runtime
            .as_ref()
            .filter(|runtime| runtime.present())
            .cloned();
        let mut tool_paths = vec![proton.path.to_string_lossy().into_owned()];
        if let Some(slr) = &slr {
            tool_paths.push(slr.path.to_string_lossy().into_owned());
        }
        env.insert("STEAM_COMPAT_TOOL_PATHS".to_owned(), tool_paths.join(":"));
        let use_slr = slr.is_some() && settings.boolean("protonUseSlr", true);
        let (mut base, runner) = if use_slr {
            let slr = slr.as_ref().expect("checked above");
            (
                vec![
                    slr.entry_point
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    "--verb=waitforexitandrun".to_owned(),
                    "--".to_owned(),
                    proton.script.to_string_lossy().into_owned(),
                ],
                "slr",
            )
        } else {
            if proton.require_appid.is_some() && slr.is_none() {
                let label = proton
                    .runtime
                    .as_ref()
                    .map(|runtime| runtime.label())
                    .unwrap_or_else(|| "its runtime".to_owned());
                notes.push(format!(
                    "{} wants {label}; running it without the container. Install the runtime in Steam (it installs with any game that uses this Proton).",
                    proton.name
                ));
            }
            (vec![proton.script.to_string_lossy().into_owned()], "proton")
        };
        base.retain(|part| !part.is_empty());
        let exe_text = absolute(exe_path).to_string_lossy().into_owned();
        let mut classic = base.clone();
        classic.push("waitforexitandrun".to_owned());
        classic.push(exe_text.clone());
        classic.extend(argv.iter().cloned());
        let noop = proton.noop_exe();
        let capture = settings.boolean("protonCaptureOutput", true) && noop.is_some();
        let signature = prefix_signature(&proton, &env);
        let mut setup: Option<Vec<String>> = None;
        let command = if capture {
            if let Some(overrides) = prefix_overrides(&compatdata, &signature) {
                env.insert("WINEDLLOVERRIDES".to_owned(), overrides);
            } else {
                let mut setup_argv = base.clone();
                setup_argv.extend([
                    "waitforexitandrun".to_owned(),
                    noop.as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    "/c".to_owned(),
                    "set".to_owned(),
                    ">".to_owned(),
                    to_wine_path(&env_dump_path(&compatdata)),
                ]);
                setup = Some(setup_argv);
            }
            let mut cmd = base.clone();
            cmd.extend(["runinprefix".to_owned(), exe_text.clone()]);
            cmd.extend(argv.iter().cloned());
            cmd
        } else {
            if settings.boolean("protonCaptureOutput", true) {
                notes.push(format!(
                    "{} has no built-in cmd.exe; running through steam.exe, so the port's own output is not shown.",
                    proton.name
                ));
            }
            classic.clone()
        };
        return Ok(LaunchPlan {
            argv: command,
            env,
            uses_proton: true,
            proton: Some(proton.clone()),
            compatdata: Some(compatdata),
            wineserver: proton.wineserver,
            runner: runner.to_owned(),
            notes,
            setup_argv: setup,
            classic_argv: Some(classic),
            signature,
        });
    }

    if let Some(umu) = which("umu-run") {
        let mut plan_env = env;
        plan_env.insert(
            "WINEPREFIX".to_owned(),
            compatdata.join("pfx").to_string_lossy().into_owned(),
        );
        plan_env
            .entry("GAMEID".to_owned())
            .or_insert_with(|| "0".to_owned());
        let mut cmd = vec![umu.to_string_lossy().into_owned()];
        cmd.push(absolute(exe_path).to_string_lossy().into_owned());
        cmd.extend(argv.iter().cloned());
        return Ok(LaunchPlan {
            argv: cmd,
            env: plan_env,
            uses_proton: true,
            proton: None,
            compatdata: Some(compatdata),
            wineserver: None,
            runner: "umu".to_owned(),
            notes: vec!["No Steam Proton found; using umu-run.".to_owned()],
            setup_argv: None,
            classic_argv: None,
            signature: String::new(),
        });
    }

    if let Some(wine) = which("wine") {
        let prefix = compatdata.join("pfx");
        let _ = fs::create_dir_all(&prefix);
        let mut plan_env = env;
        plan_env.insert(
            "WINEPREFIX".to_owned(),
            prefix.to_string_lossy().into_owned(),
        );
        let mut cmd = vec![wine.to_string_lossy().into_owned()];
        cmd.push(absolute(exe_path).to_string_lossy().into_owned());
        cmd.extend(argv.iter().cloned());
        return Ok(LaunchPlan {
            argv: cmd,
            env: plan_env,
            uses_proton: true,
            proton: None,
            compatdata: Some(compatdata),
            wineserver: which("wineserver"),
            runner: "wine".to_owned(),
            notes: vec!["No Steam Proton found; using the system Wine.".to_owned()],
            setup_argv: None,
            classic_argv: None,
            signature: String::new(),
        });
    }

    Err(
        "This port is a Windows program and needs Proton, but no Proton was found. In Steam, open Library, search for \"Proton Experimental\" (or any Proton) and install it, then launch again. A Proton you installed elsewhere (e.g. GE-Proton in ~/.steam/root/compatibilitytools.d) can be picked in Settings, under Runtime."
            .to_owned(),
    )
}

/// `wineserver -k` for the port's prefix so no Wine process outlives Stop.
pub fn kill_wineserver(plan: &LaunchPlan) -> bool {
    if !plan.uses_proton {
        return false;
    }
    let Some(prefix) = plan.wineprefix() else {
        return false;
    };
    let Some(server) = plan.wineserver.as_ref().filter(|path| path.is_file()) else {
        return false;
    };
    Command::new(server)
        .arg("-k")
        .envs(&plan.env)
        .env("WINEPREFIX", prefix)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Adds a Proton's Wine bin to a native port's PATH when the host has no wine/wineserver.
pub fn native_tool_path(protons: &[ProtonInstall], path: &str) -> String {
    let has = |name: &str| std::env::split_paths(path).any(|folder| folder.join(name).is_file());
    if has("wine") && has("wineserver") {
        return path.to_owned();
    }
    for proton in protons {
        if let (Some(wine), Some(server)) = (&proton.wine, &proton.wineserver)
            && wine.is_file()
            && server.is_file()
            && let Some(folder) = wine.parent()
        {
            let mut parts = vec![folder.to_string_lossy().into_owned()];
            parts.extend(
                std::env::split_paths(path).map(|path| path.to_string_lossy().into_owned()),
            );
            return std::env::join_paths(parts)
                .map(|joined| joined.to_string_lossy().into_owned())
                .unwrap_or_else(|_| path.to_owned());
        }
    }
    path.to_owned()
}

pub fn describe(protons: &[ProtonInstall]) -> Vec<String> {
    protons
        .iter()
        .map(|proton| {
            let runtime = proton
                .runtime
                .as_ref()
                .map(SteamRuntime::label)
                .unwrap_or_else(|| "no runtime needed".to_owned());
            format!(
                "{} [{}] · {} · needs {} → {} · {}",
                proton.name,
                if proton.version.is_empty() {
                    "?"
                } else {
                    &proton.version
                },
                proton.source,
                proton.require_appid.as_deref().unwrap_or("-"),
                runtime,
                proton.path.display()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wine_paths_and_binary_detection_work() {
        assert_eq!(
            to_wine_path(Path::new("/home/u/a b/c.exe")),
            "Z:\\home\\u\\a b\\c.exe"
        );
        let root = std::env::temp_dir().join(format!("vl-proton-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let cmd = root.join("run.cmd");
        fs::write(&cmd, "@echo off\r\n").unwrap();
        assert!(needs_proton(&cmd, "auto"));
        assert!(!needs_proton(&cmd, "native"));
        assert!(needs_proton(&cmd, "proton"));
        let script = root.join("run.sh");
        fs::write(&script, "#!/bin/sh\necho ok\n").unwrap();
        assert!(!needs_proton(&script, "auto"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vdf_parser_reads_library_root_without_a_vdf_library() {
        let text = r#"
            "libraryfolders"
            {
                "0" { "path" "/tmp/steam" }
                "1" { "path" "/mnt/games/SteamLibrary" }
            }
        "#;
        let parsed = parse_vdf(text);
        assert_eq!(
            vdf_text(vdf_get(&parsed, &["libraryfolders", "0", "path"])),
            Some("/tmp/steam")
        );
        assert_eq!(
            vdf_text(vdf_get(&parsed, &["LibraryFolders", "1", "path"])),
            Some("/mnt/games/SteamLibrary")
        );
    }

    #[test]
    fn proton_plan_prepares_prefix_and_maps_paths() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("vl-proton-plan-{}-{unique}", std::process::id()));
        let dir = root.join("Proton Test");
        fs::create_dir_all(dir.join("files/bin")).unwrap();
        fs::create_dir_all(dir.join("files/lib64/wine/x86_64-windows")).unwrap();
        fs::write(dir.join("proton"), "#!/bin/sh\n").unwrap();
        fs::write(dir.join("toolmanifest.vdf"), "\"manifest\" { }\n").unwrap();
        fs::write(dir.join("files/bin/wine"), "").unwrap();
        fs::write(dir.join("files/bin/wineserver"), "").unwrap();
        fs::write(dir.join("files/lib64/wine/x86_64-windows/cmd.exe"), "").unwrap();
        let proton = make_install(&dir, "test", &[], None);
        let port_dir = root.join("ports/demo");
        let work = port_dir.join("app");
        fs::create_dir_all(&work).unwrap();
        let settings =
            Settings::parse(r#"{"protonCaptureOutput":true,"protonUseSlr":false}"#).unwrap();
        let argv = vec!["run".to_owned(), "Z:\\tmp\\game.exe".to_owned()];
        let mut plan = build_proton_command(
            &work.join("run.cmd"),
            &argv,
            &settings,
            &port_dir,
            &work,
            Some(&root),
            Some(&root),
            &BTreeMap::new(),
            Some(std::slice::from_ref(&proton)),
            Some(false),
            Some(&proton),
        )
        .expect("proton plan");
        assert!(plan.uses_proton);
        assert_eq!(plan.runner, "proton");
        assert!(plan.setup_argv.is_some());
        assert!(
            plan.argv
                .iter()
                .any(|arg| arg == "runinprefix" || arg == "waitforexitandrun")
        );
        assert!(plan.env.contains_key("STEAM_COMPAT_DATA_PATH"));
        let compat = plan.compatdata.clone().unwrap();
        fs::create_dir_all(compat.join("pfx")).unwrap();
        fs::write(
            env_dump_path(&compat),
            "WINEDLLOVERRIDES=d3d12=n;dxgi=n\r\n",
        )
        .unwrap();
        assert!(mark_prefix_ready(&mut plan));
        assert_eq!(
            plan.env.get("WINEDLLOVERRIDES").map(String::as_str),
            Some("d3d12=n;dxgi=n")
        );
        assert!(prefix_overrides(&compat, &plan.signature).is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn steams_default_proton_comes_first_and_failed_ones_last() {
        let root = std::env::temp_dir().join(format!("vl-proton-order-{}", std::process::id()));
        let common = root.join("steamapps/common");
        let tools = root.join("compatibilitytools.d");
        for dir in [
            common.join("Proton - Experimental"),
            common.join("Proton 9.0 (Beta)"),
            tools.join("cachy"),
        ] {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("proton"), "").unwrap();
            fs::write(dir.join("toolmanifest.vdf"), "").unwrap();
        }
        fs::write(
            tools.join("cachy/compatibilitytool.vdf"),
            r#""compatibilitytools" { "compat_tools" { "proton-cachyos" { "display_name" "proton-cachyos-11.0 (native)" } } }"#,
        )
        .unwrap();
        fs::create_dir_all(root.join("config")).unwrap();
        fs::write(
            root.join("config/config.vdf"),
            r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" { "0" { "name" "proton_9" "config" "" "priority" "75" } } } } } }"#,
        )
        .unwrap();
        let roots = [root.clone()];
        let tool = steam_default_tool(&roots);
        assert_eq!(tool.as_deref(), Some("proton_9"));
        let found = discover_protons(Some(&roots), &[]);
        assert_eq!(found.len(), 3);
        let first = |tool: Option<&str>, failed: &[String]| {
            auto_order(&found, tool, failed)[0].name.clone()
        };
        assert_eq!(first(tool.as_deref(), &[]), "Proton 9.0 (Beta)");
        assert_eq!(
            first(Some("proton-cachyos"), &[]),
            "proton-cachyos-11.0 (native)"
        );
        let experimental = first(Some("proton_experimental"), &[]);
        assert_eq!(experimental, "Proton - Experimental");
        let failed: Vec<String> = found
            .iter()
            .filter(|proton| proton.name == experimental)
            .map(failure_line)
            .collect();
        assert_ne!(first(Some("proton_experimental"), &failed), experimental);

        let plan = |name: &str| LaunchPlan {
            proton: found.iter().find(|proton| proton.name == name).cloned(),
            compatdata: Some(root.clone()),
            ..LaunchPlan::default()
        };
        let auto = Settings::parse("{}").unwrap();
        let chosen = Settings::parse(r#"{"protonVersion":"Proton - Experimental"}"#).unwrap();
        assert!(!try_another(&chosen, &plan(&experimental), &found));
        assert!(try_another(&auto, &plan(&experimental), &found));
        assert!(try_another(&auto, &plan("Proton 9.0 (Beta)"), &found));
        assert!(!try_another(
            &auto,
            &plan("proton-cachyos-11.0 (native)"),
            &found
        ));
        assert!(failed_protons(&root).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn env_pairs_and_dump_parse() {
        let pairs = parse_env_pairs("PROTON_FOO=1 BAR=\"two words\" BAD");
        assert_eq!(pairs.get("PROTON_FOO").map(String::as_str), Some("1"));
        assert_eq!(pairs.get("BAR").map(String::as_str), Some("two words"));
        assert!(!pairs.contains_key("BAD"));
        let dump = parse_env_dump("=C:=C:\\\r\nPath=x\r\nWINEDLLOVERRIDES=d3d12=n;dxgi=n\r\n");
        assert_eq!(
            dump.get("WINEDLLOVERRIDES").map(String::as_str),
            Some("d3d12=n;dxgi=n")
        );
    }

    #[test]
    fn system_proton_gets_its_steam_root_and_client_path() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("vl-proton-system-{}-{unique}", std::process::id()));
        let steam_root = root.join("SystemSteam");
        let compat_dir = steam_root.join("compatibilitytools.d");
        let dir = compat_dir.join("proton-cachyos-slr");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("proton"), "#!/bin/sh\n").unwrap();
        fs::write(dir.join("toolmanifest.vdf"), "\"manifest\" { }\n").unwrap();
        let compat_text = compat_dir.to_string_lossy().into_owned();
        let found = discover_protons(Some(&[]), &[compat_text.as_str()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "proton-cachyos-slr");
        assert_eq!(found[0].steam_root.as_deref(), Some(steam_root.as_path()));
        let port_dir = root.join("ports/demo");
        let work = port_dir.join("app");
        fs::create_dir_all(&work).unwrap();
        let settings =
            Settings::parse(r#"{"protonCaptureOutput":false,"protonUseSlr":false}"#).unwrap();
        let plan = build_proton_command(
            &work.join("x.exe"),
            &[],
            &settings,
            &port_dir,
            &work,
            Some(&root),
            Some(&root),
            &BTreeMap::new(),
            Some(&found),
            Some(false),
            Some(&found[0]),
        )
        .expect("proton plan");
        assert_eq!(
            plan.env
                .get("STEAM_COMPAT_CLIENT_INSTALL_PATH")
                .map(String::as_str),
            Some(steam_root.to_string_lossy().as_ref())
        );
        let _ = fs::remove_dir_all(&root);
    }
}
