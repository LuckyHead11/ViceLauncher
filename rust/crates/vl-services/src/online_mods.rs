//! Installing the multiplayer mods into a port and joining a server with them. Each mod comes from
//! its maker's own site; the launcher carries none of them.
//!
//! VI:MP and AmericasM have their own setup programs, which the launcher runs. FasterMP and
//! LeonidaMP are files beside the port: they go in when a server is joined and come out again
//! before the port's next start, so a game alone stays a game alone.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vl_core::settings::Settings;

use crate::online::{Join, Server};
use crate::progress::Reporter;

pub const NAME: &str = "onlineName";

const VIMP_PAGE: &str = "https://vimp.app/download";
const VIMP_FILES: &str = "https://updates.vimp.app/download/";
const AMERICASM_LIST: &str = "https://americasm.tech/platform/v1/downloads";
const FASTERMP_FILES: &str = "https://fastermp.app/downloads/";
const LEONIDA_LIST: &str = "https://leonidamp.org/download/launcher-versions.json";
const LEONIDA_FILES: &str = "https://leonidamp.org/download/";
const LEONIDA_SERVERS: &str = "https://leonidamp.org/leonidamp/v1/servers";

/// What the window does once a server is ready to be joined.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// The mod starts the game itself, or the running game was told where to go.
    Done,
    /// The port has to be started now.
    Play,
}

/// The port families a mod runs in (see `ModLayout`).
fn families(mod_id: &str) -> &'static [&'static str] {
    match mod_id {
        "fastermp" => &["larp", "vodka", "victory"],
        "vimp" => &["larp", "vodka"],
        "americasm" => &["larp", "vodka", "victory"],
        "leonidamp" => &["larp", "vodka", "coroq"],
        _ => &[],
    }
}

/// Installing is Windows only: none of the four mods has a client we can place elsewhere.
pub const SUPPORTED: bool = cfg!(target_os = "windows");

pub fn runs_in(local_root: &Path, settings: &Settings, mod_id: &str, port_id: &str) -> bool {
    let (family, ..) = crate::mods_actions::online_target(local_root, settings, port_id);
    // victory-bogdy never loads FasterMP's files, and AmericasM does not know its program.
    families(mod_id).contains(&family.as_str())
        && !(matches!(mod_id, "fastermp" | "americasm")
            && port_id.eq_ignore_ascii_case("victory-bogdy"))
}

fn store_dir(local_root: &Path, mod_id: &str) -> PathBuf {
    local_root.join("online").join(mod_id)
}

fn record_path(local_root: &Path, port_id: &str) -> PathBuf {
    local_root
        .join("online")
        .join(format!("port-{}.json", port_id.trim().to_lowercase()))
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    make_parent(path)?;
    std::fs::write(path, value.to_string()).map_err(|e| format!("{}: {e}", path.display()))
}

fn make_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(parent) => {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))
        }
        None => Ok(()),
    }
}

/// The mod is set up for this port.
pub fn installed(local_root: &Path, settings: &Settings, mod_id: &str, port_id: &str) -> bool {
    match mod_id {
        // AmericasM is set up in one folder at a time.
        "americasm" => crate::online::link_command("americasm").is_some_and(|command| {
            let app = crate::store::app_dir(local_root, settings, port_id);
            names_folder(&command, &app.to_string_lossy())
        }),
        "vimp" => {
            let record = read_json(&store_dir(local_root, mod_id).join("installed.json"));
            record["ports"]
                .as_array()
                .is_some_and(|ports| ports.iter().any(|p| p.as_str() == Some(port_id)))
        }
        _ => store_dir(local_root, mod_id).join("files").is_dir(),
    }
}

fn names_folder(command: &str, folder: &str) -> bool {
    let plain = |text: &str| text.replace('/', "\\").to_lowercase();
    plain(command).contains(&format!("{}\\", plain(folder).trim_end_matches('\\')))
}

/// The name to play as. Never the name of the PC or of the Windows user, which two of the mods
/// would take by themselves.
pub fn player_name(settings: &Settings) -> String {
    let chosen = clean_name(settings.string(NAME).unwrap_or_default());
    if !chosen.is_empty() {
        return chosen;
    }
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.subsec_nanos());
    format!("Player-{:04}", seed % 10_000)
}

pub fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        .take(16)
        .collect();
    // A leading dash would be read as an option by the mod's program.
    name.trim().trim_start_matches('-').to_owned()
}

fn fetch(
    url: &str,
    dest: &Path,
    settings: &Settings,
    sha256: Option<&str>,
    progress: &Reporter,
) -> Result<(), String> {
    make_parent(dest)?;
    let label = dest
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    crate::net::download_to_with_cancel(
        url,
        dest,
        Some(settings),
        &mut |done, total| {
            let percent = total
                .filter(|t| *t > 0)
                .map(|t| done as f64 * 100.0 / t as f64);
            progress.progress(percent, format!("Downloading {label}"));
        },
        &|| false,
    )?;
    if let Some(expected) = sha256
        && !crate::updater::sha256_file(dest)?.eq_ignore_ascii_case(expected)
    {
        let _ = std::fs::remove_file(dest);
        return Err(format!(
            "{label} is not the file its maker published. Try again later."
        ));
    }
    if crate::virus::wanted(settings) {
        crate::virus::check_download(dest, &label)?;
    }
    Ok(())
}

/// The checksum of `name` in a `SHA256SUMS.txt`.
fn sum_of<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let (sum, file) = (parts.next()?, parts.next()?.trim_start_matches('*'));
        (file == name && sum.len() == 64).then_some(sum)
    })
}

/// A file of `sums` whose name starts and ends like this.
fn named<'a>(sums: &'a str, start: &str, end: &str) -> Option<&'a str> {
    sums.split_whitespace()
        .map(|word| word.trim_start_matches('*'))
        .find(|word| word.starts_with(start) && word.ends_with(end))
}

fn unzip(zip: &Path, dir: &Path) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", zip.display());
    let _ = std::fs::remove_dir_all(dir);
    let file = std::fs::File::open(zip).map_err(|e| fail(&e))?;
    let mut archive = ::zip::ZipArchive::new(file).map_err(|e| fail(&e))?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| fail(&e))?;
        let name = entry.name().replace('\\', "/");
        if name.ends_with('/') {
            continue;
        }
        let Some(target) = inside(dir, &name) else {
            return Err(fail(&"a file in it leads out of its folder"));
        };
        make_parent(&target)?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| fail(&e))?;
        std::fs::write(&target, bytes).map_err(|e| fail(&e))?;
    }
    Ok(())
}

fn inside(dir: &Path, name: &str) -> Option<PathBuf> {
    name.split('/')
        .all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains(':'))
        .then(|| {
            name.split('/')
                .fold(dir.to_path_buf(), |path, part| path.join(part))
        })
}

/// Every file below `dir`.
fn files_in(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_in(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn find_file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let mut found = Vec::new();
    files_in(dir, &mut found);
    found
        .into_iter()
        .find(|path| {
            path.file_name()
                .is_some_and(|f| f.eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| format!("{name} is missing from the download. The mod may have changed."))
}

/// Downloads the mod's newest files, once for each version.
fn download(
    local_root: &Path,
    settings: &Settings,
    mod_id: &str,
    progress: &Reporter,
) -> Result<PathBuf, String> {
    let dir = store_dir(local_root, mod_id);
    let files = dir.join("files");
    let have = read_json(&dir.join("version.json"))["version"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    // The list of the newest version cannot be read: what is here still works.
    let latest = match latest(settings, mod_id) {
        Ok(latest) => latest,
        Err(_) if files.is_dir() => return Ok(files),
        Err(error) => return Err(error),
    };
    if have == latest.version && files.is_dir() {
        return Ok(files);
    }
    let staging = dir.join("new");
    let _ = std::fs::remove_dir_all(&staging);
    for file in &latest.files {
        let dest = dir.join(&file.name);
        fetch(&file.url, &dest, settings, file.sha256.as_deref(), progress)?;
        if file.name.ends_with(".zip") {
            unzip(&dest, &staging.join(file.name.trim_end_matches(".zip")))?;
            let _ = std::fs::remove_file(&dest);
        } else {
            let target = staging.join(&file.name);
            make_parent(&target)?;
            std::fs::rename(&dest, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        }
    }
    let _ = std::fs::remove_dir_all(&files);
    std::fs::rename(&staging, &files).map_err(|e| format!("{}: {e}", files.display()))?;
    write_json(
        &dir.join("version.json"),
        &json!({ "version": latest.version }),
    )?;
    Ok(files)
}

struct File {
    name: String,
    url: String,
    sha256: Option<String>,
}

struct Latest {
    version: String,
    files: Vec<File>,
}

fn latest(settings: &Settings, mod_id: &str) -> Result<Latest, String> {
    let text = |url: &str| crate::net::get_text(url, Some(settings));
    let changed = || "The mod's download page has another format now.".to_owned();
    match mod_id {
        "vimp" => {
            // The download page sends straight to the newest setup program; only its address is read.
            let sent = crate::net::agent(Some(settings))
                .head(VIMP_PAGE)
                .call()
                .map_err(|e| format!("VI:MP did not answer: {e}"))?;
            let version = vimp_version(sent.get_url()).ok_or_else(changed)?;
            let base = format!("{VIMP_FILES}{version}/");
            let name = format!("VI-MP-{version}-windows-x64.zip");
            let sums = text(&format!("{base}SHA256SUMS.txt"))?;
            let sum = sum_of(&sums, &name).ok_or_else(changed)?.to_owned();
            Ok(Latest {
                files: vec![File {
                    url: format!("{base}{name}"),
                    name,
                    sha256: Some(sum),
                }],
                version,
            })
        }
        "americasm" => {
            let list = crate::net::get_json(AMERICASM_LIST, Some(settings))?;
            let downloads = &list["downloads"];
            let file = downloads["files"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|file| file["id"] == "client-windows")
                .ok_or_else(changed)?;
            let url = file["url"]
                .as_str()
                .filter(|url| url.starts_with("https://"))
                .ok_or_else(changed)?;
            Ok(Latest {
                version: downloads["version"]
                    .as_str()
                    .ok_or_else(changed)?
                    .to_owned(),
                files: vec![File {
                    name: "AmericasM-Setup.exe".to_owned(),
                    url: url.to_owned(),
                    // The maker publishes none for the setup program.
                    sha256: file["sha256"]
                        .as_str()
                        .filter(|s| s.len() == 64)
                        .map(str::to_owned),
                }],
            })
        }
        "fastermp" => {
            let sums = text(&format!("{FASTERMP_FILES}SHA256SUMS.txt"))?;
            let name = named(&sums, "sixm-mod-", ".zip")
                .ok_or_else(changed)?
                .to_owned();
            let sum = sum_of(&sums, &name).ok_or_else(changed)?.to_owned();
            Ok(Latest {
                version: name.clone(),
                files: vec![File {
                    url: format!("{FASTERMP_FILES}{name}"),
                    name,
                    sha256: Some(sum),
                }],
            })
        }
        "leonidamp" => {
            let list = crate::net::get_json(LEONIDA_LIST, Some(settings))?;
            let newest = &list["versions"][0];
            let version = newest["version"].as_str().ok_or_else(changed)?.to_owned();
            let url = newest["adapter"]["url"]
                .as_str()
                .filter(|url| url.starts_with(LEONIDA_FILES))
                .ok_or_else(changed)?;
            let sum = newest["adapter"]["sha256"].as_str().ok_or_else(changed)?;
            Ok(Latest {
                files: vec![File {
                    name: "adapter.zip".to_owned(),
                    url: url.to_owned(),
                    sha256: Some(sum.to_owned()),
                }],
                version,
            })
        }
        _ => Err(format!("unknown mod: {mod_id}")),
    }
}

/// The version in the address of VI:MP's newest download, such as `v0.4.0`.
fn vimp_version(page: &str) -> Option<String> {
    let rest = page.split_once(VIMP_FILES)?.1;
    let version = rest.split_once('/')?.0;
    (version.starts_with('v')
        && version.len() < 24
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')))
    .then(|| version.to_owned())
}

fn run(command: &mut std::process::Command, what: &str) -> Result<(), String> {
    let out = command.output().map_err(|e| format!("{what}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(if out.stderr.is_empty() {
        &out.stdout
    } else {
        &out.stderr
    })
    .into_owned();
    let line = said
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default();
    Err(format!("{what} failed ({}). {line}", out.status))
}

/// Puts the mod on this PC and, where the mod works that way, into the port.
pub fn install(
    local_root: &Path,
    settings: &Settings,
    mod_id: &str,
    port_id: &str,
    progress: &Reporter,
) -> Result<String, String> {
    if !SUPPORTED {
        return Err("Multiplayer mods can be installed on Windows only for now.".to_owned());
    }
    if mod_id != "americasm" && !runs_in(local_root, settings, mod_id, port_id) {
        return Err("This mod does not run in that port.".to_owned());
    }
    let files = download(local_root, settings, mod_id, progress)?;
    let (_, app, _) = crate::mods_actions::online_target(local_root, settings, port_id);
    match mod_id {
        "vimp" => {
            // `vimp play` puts its client into the port and takes it out after the game. Here it
            // is only checked to be complete.
            find_file(&files, "vimp.exe")?;
            let path = store_dir(local_root, mod_id).join("installed.json");
            let mut ports = read_json(&path)["ports"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if !ports.iter().any(|p| p.as_str() == Some(port_id)) {
                ports.push(json!(port_id));
            }
            write_json(&path, &json!({ "ports": ports }))?;
        }
        "americasm" => {
            progress.progress(None, "Finish the AmericasM setup in its own window");
            let mut setup = std::process::Command::new(find_file(&files, "AmericasM-Setup.exe")?);
            if !port_id.is_empty() {
                setup.arg("--target").arg(&app);
            }
            run(&mut setup, "AmericasM setup")?;
        }
        _ => {}
    }
    Ok("The multiplayer mod is ready.".to_owned())
}

/// What goes beside the port for one online game, and what its start is told.
fn place(
    local_root: &Path,
    settings: &Settings,
    mod_id: &str,
    port_id: &str,
    env: &[(&str, &str)],
) -> Result<(), String> {
    // What an earlier join put there goes first, so it is all listed again.
    remove(local_root, settings, port_id);
    let (family, app, plugins) = crate::mods_actions::online_target(local_root, settings, port_id);
    let files = store_dir(local_root, mod_id).join("files");
    let mut wanted: Vec<(PathBuf, PathBuf)> = Vec::new();
    if mod_id == "fastermp" {
        for name in ["sixm.dll", "sixm_host.dll"] {
            wanted.push((find_file(&files, name)?, plugins.join(name)));
        }
    } else {
        let root = files.join("adapter");
        let mut all = Vec::new();
        files_in(&root, &mut all);
        for source in all {
            let Ok(below) = source.strip_prefix(&root) else {
                continue;
            };
            if let Some(target) = leonida_target(&app, below) {
                // Files of a Kerosene menu that is already there are the player's.
                if !(target.exists() && target.starts_with(app.join("mods").join("Kerosene"))) {
                    wanted.push((source, target));
                }
            }
        }
        if wanted.is_empty() {
            return Err("The LeonidaMP adapter has another layout now.".to_owned());
        }
    }
    let mut placed = Vec::new();
    let env: serde_json::Map<String, Value> = env
        .iter()
        .map(|(key, value)| ((*key).to_owned(), json!(value)))
        .collect();
    // Written as it goes, so a copy that fails half way is taken out again.
    for (source, target) in wanted {
        // A file that was there before is the player's own and stays.
        let ours = !target.exists();
        make_parent(&target)?;
        std::fs::copy(&source, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        if ours {
            placed.push(json!(target.to_string_lossy()));
        }
        let record = json!({ "armed": true, "files": placed, "env": env });
        write_json(&record_path(local_root, port_id), &record)?;
    }
    if family == "larp" {
        allow_mods(&app.join("user.env"));
    }
    Ok(())
}

/// Where a file of the LeonidaMP adapter goes in the port; the rest of the download is not placed.
fn leonida_target(app: &Path, below: &Path) -> Option<PathBuf> {
    if below.starts_with("mods") || below.starts_with("bin") {
        Some(app.join(below))
    } else if below.starts_with("Kerosene") || below.starts_with("eagle-eye") {
        Some(app.join("mods").join(below))
    } else {
        None
    }
}

/// LarpCity starts without any mod in Safe Mode, which a crash can switch on.
fn allow_mods(path: &Path) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        // A file that cannot be read as text is the player's: it is never replaced.
        Err(_) => return,
    };
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("LARP_SAFE_MODE"))
    {
        return;
    }
    let gap = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\r\n"
    };
    let _ = std::fs::write(path, format!("{text}{gap}LARP_SAFE_MODE=0\r\n"));
}

/// Runs before every start of a port. The start that a join asked for keeps the mod's files;
/// any later one takes them out. Returns what that first start has to be told.
pub(crate) fn tidy(local_root: &Path, settings: &Settings, port_id: &str) -> Vec<(String, String)> {
    let path = record_path(local_root, port_id);
    let mut record = read_json(&path);
    if record["armed"] == json!(true) {
        record["armed"] = json!(false);
        let _ = write_json(&path, &record);
        return record["env"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect();
    }
    remove(local_root, settings, port_id);
    Vec::new()
}

/// Takes a joined mod's files out of the port again.
fn remove(local_root: &Path, settings: &Settings, port_id: &str) {
    let path = record_path(local_root, port_id);
    let record = read_json(&path);
    let Some(files) = record["files"].as_array() else {
        return;
    };
    for file in files.iter().filter_map(Value::as_str) {
        let _ = std::fs::remove_file(file);
    }
    let _ = std::fs::remove_file(&path);
    let (_, app, _) = crate::mods_actions::online_target(local_root, settings, port_id);
    set_leonida(&app, None);
}

/// Writes the server FasterMP joins once the world is there, and the player's name. The first is
/// listed with the mod's files, so it goes when they do.
fn arm_fastermp(
    local_root: &Path,
    port_id: &str,
    server: &str,
    address: &str,
    print: &str,
    name: &str,
) -> Result<(), String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let dir = PathBuf::from(local).join("larp/mods-data/sixm");
    let join = dir.join("launch-join.txt");
    make_parent(&join)?;
    let write = |path: &Path, text: String| {
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    write(
        &join,
        format!("{address} {print} {}", fastermp_mode(server)),
    )?;
    if fastermp_name(name) {
        write(&dir.join("name.txt"), name.to_owned())?;
    }
    let record = record_path(local_root, port_id);
    let mut value = read_json(&record);
    if let Some(files) = value["files"].as_array_mut() {
        files.push(json!(join.to_string_lossy()));
    }
    write_json(&record, &value)
}

/// FasterMP joins only the entry of a server whose name says the same mode.
fn fastermp_mode(server: &str) -> &'static str {
    let name = server.to_ascii_lowercase();
    if name.ends_with("(story mode)") {
        "story"
    } else if name.ends_with("(free roam)") {
        "free"
    } else {
        "any"
    }
}

/// The names FasterMP accepts.
fn fastermp_name(name: &str) -> bool {
    (3..=16).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.ends_with(|c: char| c.is_ascii_alphanumeric())
        && !name.contains("  ")
        && !["player", "unnamed"].contains(&name.to_ascii_lowercase().as_str())
}

/// LeonidaMP's own settings beside the port: which server to join, or none.
fn set_leonida(app: &Path, server: Option<&[(&str, &str)]>) {
    let path = app.join("eagle-eye-mp.cfg");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if server.is_none() && old.is_empty() {
        return;
    }
    let _ = std::fs::write(&path, leonida_config(&old, server));
}

fn leonida_config(old: &str, server: Option<&[(&str, &str)]>) -> String {
    const OURS: [&str; 6] = [
        "enabled",
        "server",
        "name",
        "token",
        "transport",
        "pnet_public_key",
    ];
    let mut lines: Vec<String> = old
        .lines()
        .filter(|line| {
            !line
                .split_once('=')
                .is_some_and(|(key, _)| OURS.contains(&key.trim()))
        })
        .map(str::to_owned)
        .collect();
    match server {
        Some(values) => {
            lines.push("enabled=1".to_owned());
            lines.extend(values.iter().map(|(key, value)| format!("{key}={value}")));
        }
        None => lines.push("enabled=0".to_owned()),
    }
    lines.join("\r\n") + "\r\n"
}

/// Installs what is missing and points the mod at the server.
pub fn join(
    local_root: &Path,
    settings: &Settings,
    server: &Server,
    port_id: &str,
    progress: &Reporter,
) -> Result<Next, String> {
    let id = server.on.id;
    if crate::install::is_running_anywhere(local_root, settings, port_id) {
        return Err("Close the game before joining this server.".to_owned());
    }
    if !installed(local_root, settings, id, port_id) {
        install(local_root, settings, id, port_id, progress)?;
    }
    let (_, app, _) = crate::mods_actions::online_target(local_root, settings, port_id);
    let name = player_name(settings);
    match (&server.join, id) {
        (Join::App(scheme, link), "americasm") => {
            remove(local_root, settings, port_id);
            vl_platform::open_app_link(scheme, link)?;
            Ok(Next::Done)
        }
        (Join::Page(page), "americasm") => {
            let link = americasm_link(settings, page)?;
            remove(local_root, settings, port_id);
            vl_platform::open_app_link("americasm", &link)?;
            Ok(Next::Done)
        }
        (Join::App(_, link), "vimp") => {
            let address = link.trim_start_matches("vimp://connect/");
            let files = download(local_root, settings, id, progress)?;
            remove(local_root, settings, port_id);
            let program = crate::mods_actions::online_program(&app);
            let mut vimp = vl_platform::command(find_file(&files, "vimp.exe")?);
            vimp.args(["play", address, "--larp"])
                .arg(program.unwrap_or_else(|| app.clone()));
            let game = crate::store::game_dir(local_root, settings, port_id)
                .join("game_scarlett_master.exe");
            if game.is_file() {
                vimp.arg("--game").arg(game);
            }
            // What VI:MP says is kept, for when it does not start.
            if let Ok(log) = std::fs::File::create(store_dir(local_root, id).join("play.log"))
                && let Ok(same) = log.try_clone()
            {
                vimp.stdout(log).stderr(same);
            }
            vimp.args(["--name", &name])
                // VI:MP would send its logs to servers that ask for them.
                .args(["--vimp", "log_upload=0", "--vimp", "log_upload_previous=0"])
                .spawn()
                .map_err(|e| format!("VI:MP: {e}"))?;
            Ok(Next::Done)
        }
        (Join::Sixm(address, print), "fastermp") => {
            download(local_root, settings, id, progress)?;
            place(
                local_root,
                settings,
                id,
                port_id,
                &[
                    // VODKA and its forks load FasterMP only with this.
                    ("VODKA_PLAY_ONLINE", "1"),
                    ("SIXM_LAUNCH_JOIN", "1"),
                    ("FASTERMP_NO_ANALYTICS", "1"),
                ],
            )?;
            arm_fastermp(local_root, port_id, &server.name, address, print, &name)?;
            Ok(Next::Play)
        }
        (Join::Address(address), "leonidamp") => {
            download(local_root, settings, id, progress)?;
            let listed = crate::net::get_json(LEONIDA_SERVERS, Some(settings)).unwrap_or_default();
            let entry = listed["servers"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["address"].as_str() == Some(address))
                .cloned()
                .unwrap_or_default();
            if entry["signIn"].as_str() == Some("required") {
                return Err(
                    "This server needs a LeonidaMP account. Join it from LeonidaMP's own launcher."
                        .to_owned(),
                );
            }
            place(local_root, settings, id, port_id, &[])?;
            let mut values = vec![("server", address.as_str()), ("name", name.as_str())];
            let key = entry["pnetPublicKey"].as_str().filter(|key| {
                key.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            });
            if let Some(key) = key {
                values.extend([("transport", "pnet"), ("pnet_public_key", key)]);
            }
            set_leonida(&app, Some(&values));
            Ok(Next::Play)
        }
        _ => Err("This server gives nothing to join it with.".to_owned()),
    }
}

/// AmericasM's join page hands out the server's address only when Join is pressed.
fn americasm_link(settings: &Settings, page: &str) -> Result<String, String> {
    let code = page.rsplit('/').next().unwrap_or_default();
    let url = format!("https://americasm.tech/v1/join/{code}/connect");
    let answer = crate::net::agent(Some(settings))
        .post(&url)
        .call()
        .map_err(|e| format!("AmericasM did not answer: {e}"))?
        .into_string()
        .map_err(|e| format!("reading {url}: {e}"))?;
    let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
    answer["connect_url"]
        .as_str()
        .filter(|link| {
            link.strip_prefix("americasm://connect/")
                .is_some_and(crate::online::is_address)
        })
        .map(str::to_owned)
        .ok_or_else(|| "The server may have gone offline.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_versions_and_names_are_read() {
        let sum = "a".repeat(64);
        let sums = format!("{sum}  sixm-mod-p11.zip\n{sum} *x.exe\n");
        assert_eq!(named(&sums, "sixm-mod-", ".zip"), Some("sixm-mod-p11.zip"));
        assert_eq!(sum_of(&sums, "x.exe"), Some(sum.as_str()));
        assert_eq!(sum_of(&sums, "y.exe"), None);
        let page = format!("<a href=\"{VIMP_FILES}v0.4.0/VI-MP-Setup.exe\">");
        assert_eq!(vimp_version(&page).as_deref(), Some("v0.4.0"));
        assert_eq!(vimp_version(&format!("{VIMP_FILES}../x")), None);
        assert_eq!(clean_name(" -rf \"Jo_1\" "), "rf Jo_1");
        assert!(inside(Path::new("d"), "mods/a.dll").is_some());
        for bad in ["../a", "/a", "c:/a", "mods//a"] {
            assert!(inside(Path::new("d"), bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn fastermp_gets_the_mode_and_only_names_it_accepts() {
        assert_eq!(fastermp_mode("Pink (Story Mode)"), "story");
        assert_eq!(fastermp_mode("Pink (free roam)"), "free");
        assert_eq!(fastermp_mode("Pink"), "any");
        assert!(fastermp_name("Player-6100"));
        for bad in ["ab", "player", "_abc", "a  bc"] {
            assert!(!fastermp_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_mod_is_set_up_in_the_folder_its_link_names() {
        let command = r#""J:\ports\vodka-continued\app\AmericasM.exe" --connect-uri "%1""#;
        assert!(names_folder(command, "j:/ports/vodka-continued/app"));
        assert!(!names_folder(command, r"J:\ports\vodka"));
    }

    #[test]
    fn leonida_files_go_beside_the_port() {
        let at = |below: &str| leonida_target(Path::new("p"), Path::new(below));
        assert_eq!(at("mods/a.dll"), Some(Path::new("p").join("mods/a.dll")));
        assert_eq!(
            at("Kerosene/x"),
            Some(Path::new("p").join("mods").join("Kerosene/x"))
        );
        assert_eq!(at("README.txt"), None);
    }

    /// Reads each maker's list of downloads; run by hand with `--ignored`.
    #[test]
    #[ignore = "reads the mods' websites"]
    fn the_download_lists_are_read() {
        for id in ["fastermp", "vimp", "americasm", "leonidamp"] {
            let latest = latest(&Settings::default(), id).expect(id);
            for file in latest.files {
                println!("{id} {} {} {:?}", latest.version, file.url, file.sha256);
            }
        }
    }

    #[test]
    fn leonida_settings_keep_the_players_own_lines() {
        let old = "voice=1\r\nenabled=0\r\nserver=1.1.1.1:1\r\n";
        assert_eq!(
            leonida_config(old, Some(&[("server", "2.2.2.2:2")])),
            "voice=1\r\nenabled=1\r\nserver=2.2.2.2:2\r\n"
        );
        assert_eq!(leonida_config(old, None), "voice=1\r\nenabled=0\r\n");
    }
}
