//! TrueKeys, a keyboard and mouse mod by FiveNine. It lives in the game folder and works in every
//! port that loads the game's own libraries. Its own program does the changes there and undoes
//! them; this module fetches that program and keeps ports out of its way.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use vl_core::settings::Settings;

use crate::progress::Reporter;

pub const PAGE: &str = "https://github.com/FiveNine/truekeys";
/// The version ViceLauncher put in last.
pub const VERSION_KEY: &str = "trueKeysVersion";
const LATEST: &str = "https://api.github.com/repos/FiveNine/truekeys/releases/latest";
const PROGRAM: &str = if cfg!(windows) {
    "truekeys.exe"
} else {
    "truekeys"
};
const BINDINGS: &str = "truekeys.ini";

/// Stands for the path of [`keys_off_file`].
pub(crate) const KEYS_OFF: &str = "{keysOff}";

/// The game's own library, which TrueKeys keeps under this name while it stands in for it.
const KEPT_LIBRARY: &str = "amd_fidelityfx_loader_xbox_original.dll";
/// The same for PengVIn, which does not load that one.
const KEPT_FOR_PENGVIN: &str = "vcruntime140_1_original.dll";

fn folder(local_root: &Path) -> PathBuf {
    local_root.join("tools").join("truekeys")
}

/// The program, when it was fetched.
pub fn program(local_root: &Path) -> Option<PathBuf> {
    Some(folder(local_root).join(PROGRAM)).filter(|file| file.is_file())
}

/// Whether TrueKeys is in the game folder, no matter who put it there.
pub fn installed(settings: &Settings) -> bool {
    settings
        .game_folder()
        .is_some_and(|game| is_in(Path::new(game)))
}

fn is_in(game: &Path) -> bool {
    game.join(BINDINGS).is_file() && game.join(KEPT_LIBRARY).is_file()
}

/// A key file that turns only the own keyboard mode of a port off.
pub(crate) fn keys_off_file(local_root: &Path) -> std::io::Result<PathBuf> {
    let file = folder(local_root).join("port-keys-off.ini");
    std::fs::create_dir_all(folder(local_root))?;
    std::fs::write(&file, "Enabled = 0\n")?;
    Ok(file)
}

/// Game files that TrueKeys replaces, so they are no sign of damage.
pub(crate) fn replaces(game: &Path, file: &str) -> bool {
    original(game, file).is_some()
}

/// The copy TrueKeys keeps of a file it stands in for, which it loads itself.
pub(crate) fn is_kept(file: &str) -> bool {
    [KEPT_LIBRARY, KEPT_FOR_PENGVIN]
        .iter()
        .any(|kept| file.eq_ignore_ascii_case(kept))
}

/// The game's own file, kept by TrueKeys while it stands in for it.
pub(crate) fn original(game: &Path, file: &str) -> Option<PathBuf> {
    let kept = match file.to_ascii_lowercase().as_str() {
        "amd_fidelityfx_loader_xbox.dll" => KEPT_LIBRARY,
        "vcruntime140_1.dll" => KEPT_FOR_PENGVIN,
        _ => return None,
    };
    Some(game.join(kept)).filter(|path| path.is_file())
}

/// What a port has to be told while the JF PC Native Controls mod is on. It turns the keyboard
/// mode of the other ports off by itself; larp-more-better reads these before it loads mods.
pub(crate) fn for_native_controls(
    port_id: &str,
) -> (
    &'static [(&'static str, &'static str)],
    Option<&'static str>,
) {
    let keys: &[_] = if port_id.trim().eq_ignore_ascii_case("larp-more-better") {
        &[
            ("LARP_CONTROLS", "pad"),
            ("LARP_NATIVE_KBM_PASSTHROUGH", "1"),
            ("LARP_PROMPTS", "xbox"),
            ("LARP_MAP_MOUSE", "0"),
            ("LARP_MOUSE_CAMERA", "off"),
            ("LARP_VEHICLE_AUTO_CENTER", "on"),
        ]
    } else {
        &[]
    };
    (
        keys,
        Some("JF PC Native Controls handles the keyboard and mouse."),
    )
}

/// What a port has to be told while TrueKeys is there, and a line for its log. `played` is the
/// folder with the game files this port runs with.
pub fn for_port(
    settings: &Settings,
    port_id: &str,
    exe: &Path,
    played: &Path,
    native_engine: bool,
) -> (
    &'static [(&'static str, &'static str)],
    Option<&'static str>,
) {
    if !installed(settings) {
        return (&[], None);
    }
    // Never turn a port's own controls off for a TrueKeys that this port does not load.
    if !is_in(played) {
        return (
            &[],
            Some(
                "TrueKeys is not in the game files of this port, so its own keyboard and mouse controls are used. Use Tools > Repair game files to add it.",
            ),
        );
    }
    const ON: Option<&str> = Some("TrueKeys handles the keyboard and mouse.");
    match port_id.trim().to_ascii_lowercase().as_str() {
        // Their own keyboard mode changes the same places in the game. TrueKeys gets the mouse from
        // the game's window, so the port must not take it on a thread of its own; the ports' own
        // launchers set that too.
        "vodka" | "vodka-continued" => (&[("LARP_MNK", "0"), ("LARP_MOUSE_RAW_THREAD", "0")], ON),
        "victory-bogdy" => (
            &[
                ("BOGDY_MNK_BINDINGS", KEYS_OFF),
                ("BOGDY_MOUSE_RAW_THREAD", "0"),
            ],
            ON,
        ),
        // shortcut: only the option is known here, read menu_style.ini too if players pick the
        // engine in the game's own menu.
        "recompdev-tequila" if native_engine => (
            &[],
            Some(
                "Tequila's Native engine does not load TrueKeys, so the port's own keyboard and mouse controls are used.",
            ),
        ),
        // Its loader does not start the library TrueKeys stands in for.
        "suspect" if native_engine => (
            &[],
            Some("Suspect Native brings its own TrueKeys, which handles the keyboard and mouse."),
        ),
        // Since 0.7.1 LARP_MNK=0 keeps every key from the game there, and most TrueKeys keys go
        // through the game's own keyboard. Enabled = 0 turns only the port's own mode off.
        "recompdev-tequila" => (
            &[
                ("LARP_MNK_BINDINGS", KEYS_OFF),
                ("LARP_MOUSE_RAW_THREAD", "0"),
            ],
            ON,
        ),
        // shortcut: 0.9 does not load TrueKeys but turns its own keyboard mode off when it sees the
        // files, drop this once TrueKeys supports it (FiveNine/truekeys#293).
        "larp-more-better" if !has_bridge(exe) => (
            &[("LARP_NATIVE_KBM_PASSTHROUGH", "0"), ("LARP_TRUEKEYS", "0")],
            Some(
                "TrueKeys does not work in larp-more-better yet, so the port's own keyboard and mouse controls are used.",
            ),
        ),
        "pengvin"
            if !settings
                .game_folder()
                .is_some_and(|game| Path::new(game).join(KEPT_FOR_PENGVIN).is_file()) =>
        {
            (
                &[],
                Some("TrueKeys is not set up for PengVIn yet. Press Update under Input, Setup."),
            )
        }
        _ => (&[], ON),
    }
}

/// An add-on some players use to start TrueKeys in larp-more-better.
fn has_bridge(exe: &Path) -> bool {
    exe.with_file_name("mods").join("tk_bridge.dll").is_file()
}

/// Name, address and checksum of the download for this system. Without a checksum it is not used.
fn asset(release: &Value, windows: bool) -> Option<(String, String, String)> {
    release["assets"].as_array()?.iter().find_map(|item| {
        let name = item["name"].as_str()?;
        let wanted = if windows {
            name.starts_with("truekeys-") && name.ends_with("-windows.zip")
        } else {
            name == "truekeys"
        };
        let digest = item["digest"].as_str()?.strip_prefix("sha256:")?;
        (wanted && digest.len() == 64).then(|| {
            Some((
                name.to_owned(),
                item["browser_download_url"].as_str()?.to_owned(),
                digest.to_owned(),
            ))
        })?
    })
}

/// Fetches the newest version of the program and gives back its version.
fn fetch(local_root: &Path, settings: &Settings, progress: &Reporter) -> Result<String, String> {
    progress.progress(None, "Looking for the newest TrueKeys");
    let release = crate::net::get_json(LATEST, Some(settings))?;
    let version = release["tag_name"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_owned();
    let (name, url, digest) = asset(&release, cfg!(windows))
        .ok_or("The newest TrueKeys release has no download for this system.")?;
    let folder = folder(local_root);
    let file = folder.join(format!("{name}.download"));
    crate::net::download_to(&url, &file, Some(settings), &mut |done, total| {
        progress.progress(
            total
                .filter(|total| *total > 0)
                .map(|total| done as f64 * 100.0 / total as f64),
            "Downloading TrueKeys",
        );
    })?;
    let ready = crate::updater::verify_sha256_file(&file, &digest).and_then(|()| {
        if crate::virus::wanted(settings)
            && let Some(why) = crate::virus::check_download(&file, "TrueKeys")?
        {
            progress.log(format!("Not checked for viruses: {why}."));
        }
        unpack(&file, &folder)
    });
    let _ = std::fs::remove_file(&file);
    ready.map(|()| version)
}

#[cfg(windows)]
fn unpack(file: &Path, folder: &Path) -> Result<(), String> {
    let error = |error: &dyn std::fmt::Display| format!("TrueKeys could not be unpacked: {error}");
    let mut archive = std::fs::File::open(file)
        .map_err(|e| error(&e))
        .and_then(|file| zip::ZipArchive::new(file).map_err(|e| error(&e)))?;
    let mut found = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| error(&e))?;
        let name = entry.name().replace('\\', "/").to_ascii_lowercase();
        // Only these names, so nothing in the archive decides where a file goes.
        let Some(wanted) = [PROGRAM, "truekeys.dll", "license.txt", "third-party.txt"]
            .into_iter()
            .find(|wanted| name.rsplit('/').next() == Some(wanted))
        else {
            continue;
        };
        let target = folder.join(wanted);
        std::fs::File::create(&target)
            .and_then(|mut out| std::io::copy(&mut entry, &mut out))
            .map_err(|e| error(&e))?;
        found += usize::from(wanted == PROGRAM || wanted == "truekeys.dll");
    }
    if found == 2 {
        Ok(())
    } else {
        Err("The TrueKeys download is not complete.".to_owned())
    }
}

#[cfg(not(windows))]
fn unpack(file: &Path, folder: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let target = folder.join(PROGRAM);
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
        .and_then(|()| std::fs::rename(file, target))
        .map_err(|error| format!("TrueKeys could not be unpacked: {error}"))
}

/// Runs its program without a window.
fn run(program: &Path, args: &[&str], game: &Path, progress: &Reporter) -> Result<(), String> {
    let output = vl_platform::command(program)
        .arg(args[0])
        .arg(game)
        .args(&args[1..])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            format!("TrueKeys did not start ({error}). An antivirus program may have blocked it.")
        })?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        progress.log(format!("TrueKeys: {line}"));
    }
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    let error = error.trim().trim_start_matches("error: ");
    Err(if error.is_empty() {
        "TrueKeys could not change the game folder. Close the game and check that you may write to its folder.".to_owned()
    } else {
        format!("TrueKeys said: {error}")
    })
}

fn game(settings: &Settings) -> Result<PathBuf, String> {
    if crate::install::any_running() {
        return Err("Close the port that is running first.".to_owned());
    }
    settings
        .game_folder()
        .map(PathBuf::from)
        .filter(|game| game.is_dir())
        .ok_or_else(|| "Choose your game folder in Settings first.".to_owned())
}

/// Puts the newest TrueKeys into the game folder, or updates it.
pub fn install(
    local_root: &Path,
    settings: &Settings,
    progress: &Reporter,
) -> Result<String, String> {
    let game = game(settings)?;
    let version = fetch(local_root, settings, progress)?;
    let program = program(local_root).ok_or(
        "TrueKeys was taken away after the download. An antivirus program may have done that.",
    )?;
    restore_bindings(local_root, &game);
    progress.progress(None, "Putting TrueKeys into the game folder");
    let mut args = vec!["--install"];
    if cfg!(target_os = "linux")
        && crate::ports::port_installed(
            &crate::ports::workspace_path(local_root, settings),
            "pengvin",
        )
    {
        args.push("--pengvin");
    }
    run(&program, &args, &game, progress)?;
    crate::store::set_setting(local_root, VERSION_KEY, json!(version))
        .map_err(|error| error.to_string())?;
    Ok(format!("TrueKeys {version} is installed."))
}

/// Takes TrueKeys out again. Its program deletes the bindings, so a copy is kept.
pub fn remove(
    local_root: &Path,
    settings: &Settings,
    progress: &Reporter,
) -> Result<String, String> {
    let game = game(settings)?;
    if program(local_root).is_none() {
        fetch(local_root, settings, progress)?;
    }
    let program = program(local_root).ok_or(
        "TrueKeys was taken away after the download. An antivirus program may have done that.",
    )?;
    if game.join(BINDINGS).is_file() {
        std::fs::copy(game.join(BINDINGS), folder(local_root).join(BINDINGS))
            .map_err(|error| format!("Your TrueKeys keys could not be kept: {error}"))?;
    }
    progress.progress(None, "Taking TrueKeys out of the game folder");
    run(&program, &["--uninstall"], &game, progress)?;
    Ok("TrueKeys is removed, and the game's own files are back. Your keys are kept for the next time.".to_owned())
}

/// Keys to choose from for [`set_overlay_key`]; the first one switches it off.
pub const OVERLAY_KEYS: [&str; 6] = ["", "F10", "F9", "F7", "Insert", "Home"];

/// The key that frees the mouse for a window over the game, such as a port's own F10 menu.
pub fn overlay_key(settings: &Settings) -> Option<String> {
    let game = settings.game_folder()?;
    let text = std::fs::read_to_string(Path::new(game).join(BINDINGS)).ok()?;
    let at = overlay_line(&text)?;
    let value = text.lines().nth(at)?.split_once('=')?.1;
    Some(value.trim().to_owned())
}

/// The line of `[options]` that sets the key.
fn overlay_line(text: &str) -> Option<usize> {
    let mut inside = false;
    text.lines().position(|line| {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[options]");
        }
        inside
            && line
                .split_once('=')
                .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case("overlay_key"))
    })
}

fn with_overlay_key(text: &str, key: &str) -> String {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let set = format!("overlay_key = {key}").trim_end().to_owned();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if let Some(at) = overlay_line(text) {
        lines[at] = set;
    } else if let Some(at) = lines
        .iter()
        .position(|line| line.trim().eq_ignore_ascii_case("[options]"))
    {
        lines.insert(at + 1, set);
    } else {
        lines.extend(["[options]".to_owned(), set]);
    }
    lines.join(end) + end
}

/// Changes that one line of the player's TrueKeys file.
pub fn set_overlay_key(settings: &Settings, key: &str) -> Result<(), String> {
    if !OVERLAY_KEYS.contains(&key) {
        return Err(format!("{key} cannot be used for this."));
    }
    let file = game(settings)?.join(BINDINGS);
    let text = std::fs::read_to_string(&file)
        .map_err(|error| format!("The TrueKeys keys could not be read: {error}"))?;
    crate::store::atomic_write(&file, with_overlay_key(&text, key).as_bytes())
        .map_err(|error| error.to_string())
}

fn restore_bindings(local_root: &Path, game: &Path) {
    let kept = folder(local_root).join(BINDINGS);
    if kept.is_file() && !game.join(BINDINGS).exists() {
        let _ = std::fs::copy(kept, game.join(BINDINGS));
    }
}

/// Opens its window, where every key can be changed.
pub fn open(local_root: &Path) -> Result<(), String> {
    let program = program(local_root).ok_or("Press Update first, to get the TrueKeys program.")?;
    std::process::Command::new(&program)
        .current_dir(folder(local_root))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|error| format!("TrueKeys did not start: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_download_with_a_checksum_is_used() {
        let sum = "a".repeat(64);
        let item = |name: &str, digest: Value| json!({"name": name, "browser_download_url": format!("https://x/{name}"), "digest": digest});
        let release = json!({"assets": [
            item("LICENSE.txt", json!(format!("sha256:{sum}"))),
            item("truekeys", json!(format!("sha256:{sum}"))),
            item("truekeys-0.6.3-windows.zip", json!(format!("sha256:{sum}"))),
        ]});
        assert_eq!(
            asset(&release, true).unwrap().0,
            "truekeys-0.6.3-windows.zip"
        );
        assert_eq!(asset(&release, false).unwrap().0, "truekeys");
        let none = json!({"assets": [item("truekeys", Value::Null)]});
        assert!(asset(&none, false).is_none());
    }

    #[test]
    fn the_overlay_key_changes_one_line_only() {
        let text = "[foot]\r\noverlay_key = no\r\n[Options]\r\nvodka = off\r\noverlay_key =\r\n[car]\r\nW = go\r\n";
        let set = with_overlay_key(text, "F10");
        assert_eq!(
            set,
            text.replace("overlay_key =\r\n", "overlay_key = F10\r\n")
        );
        assert_eq!(with_overlay_key(&set, ""), text);
        let missing = with_overlay_key("[options]\nvodka = off\n[car]\n", "F10");
        assert_eq!(
            missing,
            "[options]\noverlay_key = F10\nvodka = off\n[car]\n"
        );
        assert_eq!(with_overlay_key("", "F9"), "[options]\noverlay_key = F9\n");
    }

    #[test]
    fn ports_make_room_for_it_only_while_it_is_there() {
        let root = std::env::temp_dir().join(format!("vl-truekeys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("lmb/mods")).unwrap();
        let mut settings = Settings::default();
        settings.set("gameFolder", json!(root.to_string_lossy()));
        let exe = root.join("lmb/larp-launcher.exe");
        let keys = |settings: &Settings, id: &str| for_port(settings, id, &exe, &root, false).0;
        let library = "amd_fidelityfx_loader_xbox.dll";
        assert!(keys(&settings, "vodka").is_empty() && !replaces(&root, library));

        std::fs::write(root.join(BINDINGS), "[foot]\nW = go\n").unwrap();
        std::fs::write(root.join(KEPT_LIBRARY), "x").unwrap();
        assert_eq!(
            keys(&settings, "vodka"),
            [("LARP_MNK", "0"), ("LARP_MOUSE_RAW_THREAD", "0")]
        );
        assert_eq!(
            keys(&settings, "victory-bogdy")[0],
            ("BOGDY_MNK_BINDINGS", KEYS_OFF)
        );
        assert_eq!(
            keys(&settings, "recompdev-tequila")[0],
            ("LARP_MNK_BINDINGS", KEYS_OFF)
        );
        // Not loaded by this port: its own controls stay on.
        let empty = root.join("lmb");
        assert!(
            for_port(&settings, "vodka", &exe, &empty, false)
                .0
                .is_empty()
        );
        assert!(
            for_port(&settings, "recompdev-tequila", &exe, &root, true)
                .0
                .is_empty()
        );
        assert!(keys(&settings, "darner").is_empty());
        assert_eq!(keys(&settings, "larp-more-better").len(), 2);
        std::fs::write(root.join("lmb/mods/tk_bridge.dll"), "x").unwrap();
        assert!(keys(&settings, "larp-more-better").is_empty());
        assert!(replaces(&root, library) && !replaces(&root, "game.exe"));

        // Removing it deletes the keys in the game folder; the kept ones come back.
        let local = root.join("local");
        std::fs::create_dir_all(folder(&local)).unwrap();
        std::fs::rename(root.join(BINDINGS), folder(&local).join(BINDINGS)).unwrap();
        restore_bindings(&local, &root);
        assert!(root.join(BINDINGS).is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}
