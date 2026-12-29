//! Mac ports. Each is a Mac app of its own that leads the player through its first setup, so the
//! launcher fetches it, checks that this Mac can run it, opens it and follows it until it closes.

use std::path::Path;
#[cfg(any(target_os = "macos", test))]
use std::path::PathBuf;

use serde_json::Value;
use vl_core::recipe::Recipe;

/// Whether this program is the Mac version of the launcher.
pub const ON_MAC: bool = cfg!(target_os = "macos");

/// What a port asks of a Mac, and what a Mac has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mac {
    /// 3 for every M3, also Pro, Max and Ultra. 0 when it is not known.
    pub chip: u32,
    /// The first number of the macOS version. 0 when it is not known.
    pub macos: u32,
    pub ram_gb: u32,
}

/// Whether a path names a Mac app, which is a folder.
pub fn is_app(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
}

/// Whether this port is a Mac app.
pub fn is_mac_port(recipe: &Recipe) -> bool {
    is_app(Path::new(recipe.run.exe.trim()))
}

/// 5 for "Apple M5 Pro".
#[cfg(any(target_os = "macos", test))]
fn chip_number(brand: &str) -> u32 {
    brand
        .split_whitespace()
        .find_map(|word| word.strip_prefix('M')?.parse().ok())
        .unwrap_or(0)
}

/// What `macNeeds` of a recipe asks for.
pub fn needs(recipe: &Recipe) -> Mac {
    let wanted = recipe.extra.get("macNeeds");
    let number = |key: &str| {
        wanted
            .and_then(|needs| needs.get(key))
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(0)
    };
    Mac {
        chip: number("chip"),
        macos: number("macos"),
        ram_gb: number("ram"),
    }
}

/// Why this port cannot run on this Mac at all. What is not known about a Mac never blocks.
pub fn blocked(recipe: &Recipe, mac: &Mac) -> Option<String> {
    let needs = needs(recipe);
    if mac.chip > 0 && mac.chip < needs.chip {
        return Some(format!(
            "It needs an M{} chip or newer, and this Mac has an M{}.",
            needs.chip, mac.chip
        ));
    }
    if mac.macos > 0 && mac.macos < needs.macos {
        return Some(format!(
            "It needs macOS {} or newer, and this Mac has macOS {}. Update macOS in System Settings first.",
            needs.macos, mac.macos
        ));
    }
    None
}

/// What runs, but not well.
pub fn short_of_memory(recipe: &Recipe, mac: &Mac) -> Option<String> {
    let needs = needs(recipe);
    (mac.ram_gb > 0 && mac.ram_gb < needs.ram_gb).then(|| {
        format!(
            "Its makers ask for {} GB of memory and this Mac has {} GB, so expect stutters.",
            needs.ram_gb, mac.ram_gb
        )
    })
}

/// The folder in an unpacked download that holds the port: a single folder around everything is
/// left out, but an app is itself a folder and stays.
#[cfg(any(target_os = "macos", test))]
fn content_root(unpacked: &Path) -> PathBuf {
    let mut entries = std::fs::read_dir(unpacked)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        // Finder's own leftovers.
        .filter(|path| {
            path.file_name()
                .is_none_or(|name| name != "__MACOSX" && name != ".DS_Store")
        });
    match (entries.next(), entries.next()) {
        (Some(only), None) if only.is_dir() && !is_app(&only) => only,
        _ => unpacked.to_path_buf(),
    }
}

/// Whether a release tag such as `launcher-v0.3.3` is the version an app gives itself.
pub fn is_version(tag: &str, version: &str) -> bool {
    let (tag, version) = (tag.trim(), version.trim());
    !version.is_empty()
        && tag
            .strip_suffix(version)
            .is_some_and(|before| !before.ends_with(|c: char| c.is_ascii_digit() || c == '.'))
}

/// The version an installed app gives itself. Mac ports update themselves too, so the one the
/// launcher installed is not always the one that is there.
#[cfg(target_os = "macos")]
pub fn app_version(app: &Path) -> Option<String> {
    let list = app.join("Contents/Info.plist");
    output(
        "/usr/bin/plutil",
        &[
            "-extract",
            "CFBundleShortVersionString",
            "raw",
            list.to_str()?,
        ],
    )
}

#[cfg(not(target_os = "macos"))]
pub fn app_version(_app: &Path) -> Option<String> {
    None
}

/// How an app is started and followed. `open -W` ends when the app does. Starting the program
/// inside it instead would make macOS ask for file access in the launcher's name.
pub fn start_command(app: &Path) -> (String, String) {
    (
        "/usr/bin/open".to_owned(),
        format!("-W \"{}\"", app.display()),
    )
}

/// The Mac this runs on.
#[cfg(target_os = "macos")]
pub fn this_mac() -> Mac {
    static KNOWN: std::sync::OnceLock<Mac> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| Mac {
        chip: chip_number(&chip_name()),
        macos: output("/usr/bin/sw_vers", &["-productVersion"])
            .and_then(|version| version.split('.').next()?.parse().ok())
            .unwrap_or(0),
        ram_gb: output("/usr/sbin/sysctl", &["-n", "hw.memsize"])
            .and_then(|bytes| bytes.parse::<u64>().ok())
            .map_or(0, |bytes| (bytes >> 30) as u32),
    })
}

#[cfg(not(target_os = "macos"))]
pub fn this_mac() -> Mac {
    Mac::default()
}

/// Such as "Apple M5 Pro".
#[cfg(target_os = "macos")]
pub fn chip_name() -> String {
    output("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"])
        .unwrap_or_else(|| "Apple silicon".to_owned())
}

#[cfg(target_os = "macos")]
fn output(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Whether the Intel translator that most Mac ports run through is installed.
#[cfg(target_os = "macos")]
pub fn has_rosetta() -> bool {
    Path::new("/Library/Apple/usr/libexec/oah/libRosettaRuntime").exists()
}

#[cfg(target_os = "macos")]
fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    Err(text
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or(program)
        .trim()
        .to_owned())
}

/// Unpacks a Mac app. Links and rights inside an app are part of its signature, and macOS does not
/// start one that lost them, so Apple's own tool does this.
#[cfg(target_os = "macos")]
pub fn unpack(zip: &Path, dest: &Path) -> Result<(), String> {
    run(
        "/usr/bin/ditto",
        &["-x".as_ref(), "-k".as_ref(), zip.as_ref(), dest.as_ref()],
    )
    .map_err(|error| format!("The download could not be unpacked: {error}"))
}

/// Whether macOS accepts the app's signature. Without a valid one it does not start.
#[cfg(target_os = "macos")]
pub fn check_signature(app: &Path) -> Result<(), String> {
    run("/usr/bin/codesign", &["--verify".as_ref(), app.as_ref()])
}

/// Unpacks a port's download over what is there. The apps and the folders in `replaced` are
/// swapped whole; everything else stays, because ports keep their engine, settings and saves
/// beside their app. `clear_way` takes away what is swapped, or keeps it for going back.
// shortcut: files inside other folders are overwritten and not kept, until a port needs those too.
#[cfg(target_os = "macos")]
pub fn place(
    zip: &Path,
    dest: &Path,
    app: &Path,
    replaced: &[String],
    mut clear_way: impl FnMut(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let temp = dest.with_extension("unpack");
    let clear = |path: &Path| match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(_) => Ok(()),
    };
    let failed = |path: &Path, error: std::io::Error| format!("{}: {error}", path.display());
    clear(&temp).map_err(|error| failed(&temp, error))?;
    std::fs::create_dir_all(&temp).map_err(|error| failed(&temp, error))?;
    let result = (|| {
        unpack(zip, &temp)?;
        let source = content_root(&temp);
        let name = app
            .file_name()
            .ok_or_else(|| "The recipe names no app.".to_owned())?;
        let fresh = source.join(name);
        if !fresh.is_dir() {
            return Err(format!(
                "The download has no {} in it. Its makers may have changed how they pack it.",
                name.to_string_lossy()
            ));
        }
        check_signature(&fresh).map_err(|error| {
            format!("macOS would not start this download, because its signature is damaged ({error}). Nothing was changed.")
        })?;
        std::fs::create_dir_all(dest).map_err(|error| failed(dest, error))?;
        for entry in std::fs::read_dir(&source)
            .map_err(|error| failed(&source, error))?
            .flatten()
        {
            let from = entry.path();
            let to = dest.join(entry.file_name());
            let whole = !from.is_dir()
                || is_app(&from)
                || replaced
                    .iter()
                    .any(|name| entry.file_name().eq_ignore_ascii_case(name));
            if whole {
                clear_way(&to)?;
            }
            if std::fs::symlink_metadata(&to).is_err() && std::fs::rename(&from, &to).is_ok() {
                continue;
            }
            run("/usr/bin/ditto", &[from.as_ref(), to.as_ref()])?;
        }
        Ok(())
    })();
    let _ = clear(&temp);
    result
}

/// How busy the graphics part of the chip is in percent, and the memory it uses in bytes.
#[cfg(target_os = "macos")]
pub fn graphics_use() -> (f64, f64) {
    vl_platform::command("/usr/sbin/ioreg")
        .args(["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"])
        .output()
        .map(|output| read_graphics_use(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

#[cfg(any(target_os = "macos", test))]
fn read_graphics_use(text: &str) -> (f64, f64) {
    let number = |name: &str| {
        let after = text.split_once(&format!("\"{name}\"="))?.1;
        let end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        after[..end].parse::<f64>().ok()
    };
    (
        number("Device Utilization %")
            .unwrap_or_default()
            .min(100.0),
        number("In use system memory").unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_use_is_read_from_the_system() {
        let text = r#""PerformanceStatistics" = {"In use system memory (driver)"=0,"Alloc system memory"=9,"Device Utilization %"=37,"In use system memory"=2147483648}"#;
        assert_eq!(read_graphics_use(text), (37.0, 2_147_483_648.0));
        assert_eq!(read_graphics_use(""), (0.0, 0.0));
    }

    fn recipe(raw: &str) -> Recipe {
        vl_core::recipe::parse_recipe(raw).unwrap()
    }

    #[test]
    fn chips_are_told_by_their_number() {
        assert_eq!(chip_number("Apple M5 Pro"), 5);
        assert_eq!(chip_number("Apple M1 (Virtual)"), 1);
        assert_eq!(chip_number("Apple M10"), 10);
        assert_eq!(chip_number("Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz"), 0);
        assert_eq!(chip_number("Apple processor"), 0);
    }

    #[test]
    fn a_mac_that_is_too_old_is_named_with_the_reason() {
        let port = recipe(r#"{"id":"x","macNeeds":{"chip":3,"macos":27,"ram":24}}"#);
        let mac = |chip, macos, ram_gb| Mac {
            chip,
            macos,
            ram_gb,
        };
        assert!(blocked(&port, &mac(2, 27, 32)).unwrap().contains("M3"));
        assert!(
            blocked(&port, &mac(5, 26, 32))
                .unwrap()
                .contains("macOS 27")
        );
        assert_eq!(blocked(&port, &mac(3, 27, 16)), None);
        assert!(short_of_memory(&port, &mac(3, 27, 16)).is_some());
        assert_eq!(short_of_memory(&port, &mac(3, 27, 24)), None);
        // Nothing known about the Mac, or nothing asked by the port.
        assert_eq!(blocked(&port, &Mac::default()), None);
        assert_eq!(blocked(&recipe(r#"{"id":"y"}"#), &mac(1, 15, 8)), None);
    }

    #[test]
    fn a_folder_around_everything_is_left_out_but_an_app_is_not() {
        let root = std::env::temp_dir().join(format!("vl-mac-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("wrapped/WinMac/WinMac.app")).unwrap();
        std::fs::create_dir_all(root.join("wrapped/__MACOSX")).unwrap();
        std::fs::create_dir_all(root.join("bare/Play.app")).unwrap();
        assert_eq!(
            content_root(&root.join("wrapped")),
            root.join("wrapped/WinMac")
        );
        assert_eq!(content_root(&root.join("bare")), root.join("bare"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_tag_is_matched_to_the_version_of_an_app() {
        for (tag, version, same) in [
            ("v0.1.21", "0.1.21", true),
            ("launcher-v0.3.3", "0.3.3", true),
            ("v3.3", "3.3", true),
            ("v0.1.21", "1.21", false),
            ("v13.3", "3.3", false),
            ("v0.1.22", "0.1.21", false),
            ("v3.3", "", false),
        ] {
            assert_eq!(is_version(tag, version), same, "{tag} {version}");
        }
    }

    #[test]
    fn the_mac_ports_we_ship_are_complete() {
        let raw = include_str!("../../../../runners-macos.json");
        let runners = vl_core::runner::parse_runners(raw).unwrap();
        assert_eq!(runners.len(), 3);
        for runner in &runners {
            let recipe = &runner.recipe;
            assert_eq!(runner.id, recipe.id);
            assert_eq!(runner.repo, recipe.repo);
            assert!(is_mac_port(recipe), "{}", runner.id);
            assert!(crate::ports::always_listed(recipe), "{}", runner.id);
            assert_eq!(recipe.source.kind, "release");
            assert!(recipe.source.asset.ends_with(".zip"));
            assert!(!recipe.saves.is_empty());
            let needs = needs(recipe);
            assert!(needs.chip >= 1 && needs.macos >= 15, "{}", runner.id);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_mac_is_known() {
        let mac = this_mac();
        assert!(
            mac.chip >= 1 && mac.macos >= 15 && mac.ram_gb >= 4,
            "{mac:?}"
        );
    }

    /// A signed app that writes a file and stays open until it is told to close.
    #[cfg(target_os = "macos")]
    fn sample_app(folder: &Path, text: &str) {
        use std::os::unix::fs::PermissionsExt;
        let app = folder.join("Port/Sample.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Sample</string><key>CFBundleIdentifier</key><string>test.vicelauncher.sample</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>"#,
        )
        .unwrap();
        let program = app.join("Contents/MacOS/Sample");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(app.join("Contents/Resources/version"), text).unwrap();
        std::os::unix::fs::symlink("version", app.join("Contents/Resources/link")).unwrap();
        std::fs::write(folder.join("Port/engine.txt"), text).unwrap();
        run(
            "/usr/bin/codesign",
            &[
                "--force".as_ref(),
                "--sign".as_ref(),
                "-".as_ref(),
                app.as_ref(),
            ],
        )
        .unwrap();
        run(
            "/usr/bin/ditto",
            &[
                "-c".as_ref(),
                "-k".as_ref(),
                "--keepParent".as_ref(),
                folder.join("Port").as_ref(),
                folder.join("port.zip").as_ref(),
            ],
        )
        .unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_update_swaps_the_app_and_keeps_what_the_port_made() {
        let root = std::env::temp_dir().join(format!("vl mac place {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dest = root.join("ports/sample/app");
        let app = dest.join("Sample.app");
        for version in ["one", "two"] {
            let made = root.join(version);
            sample_app(&made, version);
            let mut asked = Vec::new();
            place(&made.join("port.zip"), &dest, &app, &[], |old| {
                asked.push(old.to_path_buf());
                let kept = root.join("kept").join(old.file_name().unwrap());
                std::fs::create_dir_all(root.join("kept")).unwrap();
                if old.exists() {
                    std::fs::rename(old, kept).unwrap();
                }
                Ok(())
            })
            .unwrap();
            // The app and the loose file can be put back; the player's own file is left alone.
            asked.sort();
            assert_eq!(asked, [app.clone(), dest.join("engine.txt")]);
            check_signature(&app).unwrap();
            let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
            assert_eq!(read(app.join("Contents/Resources/link")), version);
            assert_eq!(read(dest.join("engine.txt")), version);
            std::fs::write(dest.join("save.dat"), "mine").unwrap_or_default();
            assert_eq!(read(dest.join("save.dat")), "mine");
        }
        let old = root.join("kept/Sample.app");
        check_signature(&old).unwrap();
        assert_eq!(
            std::fs::read_to_string(old.join("Contents/Resources/link")).unwrap(),
            "one"
        );
        // A download without the app changes nothing.
        let wrong = place(
            &root.join("two/port.zip"),
            &dest,
            &dest.join("Other.app"),
            &[],
            |_| panic!("nothing may be taken away"),
        );
        assert!(wrong.unwrap_err().contains("Other.app"));
        assert!(app.is_dir() && !dest.with_extension("unpack").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
