//! Puts ports and the launcher into the Steam library as non-Steam games, with artwork.
//!
//! Steam keeps them in `userdata/<account>/config/shortcuts.vdf`, a small binary file, and their
//! pictures beside it in `grid`. Entries of other programs are kept exactly as they are.

use std::fs;
use std::path::{Path, PathBuf};

/// The pictures of one entry, as PNG files.
#[derive(Debug, Clone, Default)]
pub struct Artwork {
    /// 600 by 900, the library tile.
    pub portrait: Vec<u8>,
    /// 920 by 430, the wide tile.
    pub wide: Vec<u8>,
    /// 1920 by 620, behind the game page.
    pub hero: Vec<u8>,
    /// The title on a clear background, drawn over the hero.
    pub logo: Vec<u8>,
    pub icon: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Map(Vec<(String, Item)>),
    Text(Vec<u8>),
    Int(u32),
    /// Types Steam does not use here today: kept as the bytes they are.
    Raw(u8, [u8; 8]),
}

fn read_text(bytes: &[u8], at: &mut usize) -> Result<Vec<u8>, String> {
    let rest = bytes.get(*at..).unwrap_or_default();
    let len = rest
        .iter()
        .position(|byte| *byte == 0)
        .ok_or("it ends in the middle of a name")?;
    *at += len + 1;
    Ok(rest[..len].to_vec())
}

fn read_fixed<const N: usize>(bytes: &[u8], at: &mut usize) -> Result<[u8; N], String> {
    let part = bytes
        .get(*at..*at + N)
        .and_then(|part| part.try_into().ok())
        .ok_or("it ends in the middle of a value")?;
    *at += N;
    Ok(part)
}

fn read_map(bytes: &[u8], at: &mut usize, depth: usize) -> Result<Vec<(String, Item)>, String> {
    if depth > 16 {
        return Err("it is nested too deeply".to_owned());
    }
    let mut out = Vec::new();
    loop {
        let [kind] = read_fixed::<1>(bytes, at)?;
        if kind == 8 {
            return Ok(out);
        }
        let key =
            String::from_utf8(read_text(bytes, at)?).map_err(|_| "a field name is not text")?;
        let item = match kind {
            0 => Item::Map(read_map(bytes, at, depth + 1)?),
            1 => Item::Text(read_text(bytes, at)?),
            2 => Item::Int(u32::from_le_bytes(read_fixed(bytes, at)?)),
            3 | 4 | 6 => {
                let four: [u8; 4] = read_fixed(bytes, at)?;
                let mut wide = [0; 8];
                wide[..4].copy_from_slice(&four);
                Item::Raw(kind, wide)
            }
            7 | 10 => Item::Raw(kind, read_fixed(bytes, at)?),
            other => return Err(format!("it holds a value of an unknown kind ({other})")),
        };
        out.push((key, item));
    }
}

fn write_map(entries: &[(String, Item)], out: &mut Vec<u8>) {
    for (key, item) in entries {
        out.push(match item {
            Item::Map(_) => 0,
            Item::Text(_) => 1,
            Item::Int(_) => 2,
            Item::Raw(kind, _) => *kind,
        });
        out.extend(key.as_bytes());
        out.push(0);
        match item {
            Item::Map(inner) => write_map(inner, out),
            Item::Text(text) => {
                out.extend(text);
                out.push(0);
            }
            Item::Int(value) => out.extend(value.to_le_bytes()),
            Item::Raw(kind, wide) => {
                out.extend(&wide[..if matches!(kind, 7 | 10) { 8 } else { 4 }]);
            }
        }
    }
    out.push(8);
}

type Entry = Vec<(String, Item)>;

/// The entries of a shortcuts file. An empty or missing file has none.
fn parse(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut at = 0;
    let root = read_map(bytes, &mut at, 0)?;
    let Some((_, Item::Map(list))) = root
        .into_iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("shortcuts"))
    else {
        return Err("it holds no list of shortcuts".to_owned());
    };
    list.into_iter()
        .map(|(_, item)| match item {
            Item::Map(entry) => Ok(entry),
            _ => Err("an entry is not a shortcut".to_owned()),
        })
        .collect()
}

fn write(entries: Vec<Entry>) -> Vec<u8> {
    let list = entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| (index.to_string(), Item::Map(entry)))
        .collect();
    let mut out = Vec::new();
    write_map(&[("shortcuts".to_owned(), Item::Map(list))], &mut out);
    out
}

fn field<'a>(entry: &'a Entry, name: &str) -> Option<&'a Item> {
    entry
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, item)| item)
}

fn text_of(entry: &Entry, name: &str) -> String {
    match field(entry, name) {
        Some(Item::Text(text)) => String::from_utf8_lossy(text).into_owned(),
        _ => String::new(),
    }
}

fn set(entry: &mut Entry, name: &str, item: Item) {
    match entry
        .iter_mut()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
    {
        Some((_, old)) => *old = item,
        None => entry.push((name.to_owned(), item)),
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |mut crc, byte| {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
        crc
    })
}

/// The number Steam files a non-Steam game and its pictures under.
fn app_id(exe: &str, name: &str) -> u32 {
    crc32(format!("{exe}{name}").as_bytes()) | 0x8000_0000
}

/// What the launcher is started with for a port, or for itself.
fn launch_options(port_id: Option<&str>) -> String {
    match port_id {
        Some(id) => format!("--run \"{id}\""),
        None => "--steam".to_owned(),
    }
}

/// Our entry for this port: the same start options, run by a ViceLauncher.
fn is_ours(entry: &Entry, options: &str) -> bool {
    text_of(entry, "LaunchOptions") == options
        && text_of(entry, "Exe")
            .to_lowercase()
            .contains("vicelauncher")
}

// ------------------------------------------------------------------------------ finding Steam

#[cfg(target_os = "windows")]
fn roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(path) = crate::score::registry_text("Software\\Valve\\Steam", "SteamPath") {
        out.push(PathBuf::from(path.replace('/', "\\")));
    }
    for name in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(name) {
            out.push(PathBuf::from(base).join("Steam"));
        }
    }
    out
}

#[cfg(not(target_os = "windows"))]
fn roots() -> Vec<PathBuf> {
    crate::proton::steam_roots()
}

/// Steam in a Flatpak or Snap runs shut off from the rest of the system.
fn is_boxed(root: &Path) -> bool {
    let text = root.to_string_lossy();
    text.contains("/.var/app/") || text.contains("/snap/")
}

/// The `config` folder of the account that used Steam last.
fn account_config(root: &Path) -> Option<PathBuf> {
    let mut accounts: Vec<(std::time::SystemTime, u64, PathBuf)> =
        fs::read_dir(root.join("userdata"))
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let id: u64 = entry.file_name().to_str()?.parse().ok()?;
                let config = entry.path().join("config");
                if id == 0 || !config.is_dir() {
                    return None;
                }
                let used = fs::metadata(config.join("localconfig.vdf"))
                    .and_then(|meta| meta.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                Some((used, id, config))
            })
            .collect();
    accounts.sort();
    if let Some(recent) = crate::proton::most_recent_steam_account(root)
        && let Some((_, _, config)) = accounts.iter().find(|(_, id, _)| *id == recent)
    {
        return Some(config.clone());
    }
    accounts.pop().map(|(_, _, config)| config)
}

fn find_config() -> Result<PathBuf, String> {
    let mut boxed = false;
    let mut seen = false;
    for root in roots() {
        if !root.is_dir() {
            continue;
        }
        if is_boxed(&root) {
            boxed = true;
            continue;
        }
        seen = true;
        if let Some(config) = account_config(&root) {
            return Ok(config);
        }
    }
    Err(if seen {
        "Sign in to Steam once on this computer, then try again."
    } else if boxed {
        "Steam is installed as a Flatpak or Snap here, and that kind cannot start other programs. Install Steam from your system's own packages to use this."
    } else {
        "Steam was not found on this computer."
    }
    .to_owned())
}

pub fn is_running() -> bool {
    let wanted = if cfg!(target_os = "windows") {
        "steam.exe"
    } else if crate::mac::ON_MAC {
        "steam_osx"
    } else {
        "steam"
    };
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::All);
    system
        .processes()
        .values()
        .any(|process| process.name().eq_ignore_ascii_case(wanted))
}

// ------------------------------------------------------------------------------ adding, removing

fn read_entries(config: &Path) -> Result<Vec<Entry>, String> {
    let path = config.join("shortcuts.vdf");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    parse(&bytes).map_err(|error| {
        format!("Steam's list of added games could not be read, so it was left alone: {error}.")
    })
}

fn save_entries(config: &Path, entries: Vec<Entry>) -> Result<(), String> {
    let path = config.join("shortcuts.vdf");
    if path.is_file() {
        let kept = config.join("shortcuts.vdf.vicelauncher-backup");
        fs::copy(&path, &kept).map_err(|error| format!("{}: {error}", kept.display()))?;
    }
    crate::store::atomic_write(&path, &write(entries)).map_err(|error| error.to_string())
}

fn picture_names(id: u32) -> [String; 5] {
    [
        format!("{id}p.png"),
        format!("{id}.png"),
        format!("{id}_hero.png"),
        format!("{id}_logo.png"),
        format!("{id}_icon.png"),
    ]
}

fn add_to(
    config: &Path,
    launcher: &Path,
    port_id: Option<&str>,
    name: &str,
    art: &Artwork,
) -> Result<(), String> {
    let mut entries = read_entries(config)?;
    let exe = format!("\"{}\"", launcher.display());
    let folder = launcher.parent().unwrap_or(Path::new("."));
    let options = launch_options(port_id);
    let index = match entries.iter().position(|entry| is_ours(entry, &options)) {
        Some(index) => index,
        None => {
            entries.push(vec![("appid".to_owned(), Item::Int(app_id(&exe, name)))]);
            entries.len() - 1
        }
    };
    let entry = &mut entries[index];
    // An entry keeps its number, and with it its play time and place in collections.
    let id = match field(entry, "appid") {
        Some(Item::Int(id)) if *id != 0 => *id,
        _ => app_id(&exe, name),
    };
    let grid = config.join("grid");
    fs::create_dir_all(&grid).map_err(|error| format!("{}: {error}", grid.display()))?;
    let names = picture_names(id);
    let icon = grid.join(&names[4]);
    let pictures = [&art.portrait, &art.wide, &art.hero, &art.logo, &art.icon];
    for (file, bytes) in names.iter().zip(pictures) {
        if !bytes.is_empty() {
            let path = grid.join(file);
            fs::write(&path, bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }

    let text = |value: String| Item::Text(value.into_bytes());
    set(entry, "appid", Item::Int(id));
    set(entry, "AppName", text(name.to_owned()));
    set(entry, "Exe", text(exe));
    set(entry, "StartDir", text(format!("\"{}\"", folder.display())));
    set(
        entry,
        "icon",
        text(if art.icon.is_empty() {
            String::new()
        } else {
            icon.display().to_string()
        }),
    );
    set(entry, "LaunchOptions", text(options));
    for (key, item) in [
        ("ShortcutPath", text(String::new())),
        ("IsHidden", Item::Int(0)),
        ("AllowDesktopConfig", Item::Int(1)),
        ("AllowOverlay", Item::Int(1)),
        ("OpenVR", Item::Int(0)),
        ("Devkit", Item::Int(0)),
        ("DevkitGameID", text(String::new())),
        ("DevkitOverrideAppID", Item::Int(0)),
        ("LastPlayTime", Item::Int(0)),
        ("FlatpakAppID", text(String::new())),
        ("tags", Item::Map(Vec::new())),
    ] {
        if field(entry, key).is_none() {
            entry.push((key.to_owned(), item));
        }
    }
    save_entries(config, entries)
}

fn remove_from(config: &Path, port_id: Option<&str>) -> Result<bool, String> {
    let mut entries = read_entries(config)?;
    let options = launch_options(port_id);
    let before = entries.len();
    let mut ids = Vec::new();
    entries.retain(|entry| {
        let ours = is_ours(entry, &options);
        if ours && let Some(Item::Int(id)) = field(entry, "appid") {
            ids.push(*id);
        }
        !ours
    });
    if entries.len() == before {
        return Ok(false);
    }
    save_entries(config, entries)?;
    for id in ids {
        for name in picture_names(id) {
            let _ = fs::remove_file(config.join("grid").join(name));
        }
    }
    Ok(true)
}

fn restart_hint(done: &str) -> String {
    if is_running() {
        format!("{done}. Restart Steam to see the change.")
    } else {
        format!("{done}.")
    }
}

/// Adds a port, or the launcher itself, to Steam. Doing it again refreshes the entry.
pub fn add(port_id: Option<&str>, name: &str, art: &Artwork) -> Result<String, String> {
    let config = find_config()?;
    let launcher = crate::ports::launcher_file()?;
    add_to(&config, &launcher, port_id, name, art)?;
    Ok(restart_hint(&format!("{name} is in your Steam library")))
}

pub fn remove(port_id: Option<&str>, name: &str) -> Result<String, String> {
    remove_from(&find_config()?, port_id)?;
    Ok(restart_hint(&format!(
        "{name} is no longer in your Steam library"
    )))
}

/// The start options of every entry the launcher put into Steam.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Added(Vec<String>);

impl Added {
    pub fn has(&self, port_id: Option<&str>) -> bool {
        self.0.contains(&launch_options(port_id))
    }
}

/// What is in Steam now; nothing when Steam is not here.
pub fn added() -> Added {
    let entries = find_config().and_then(|config| read_entries(&config));
    Added(
        entries
            .unwrap_or_default()
            .iter()
            .map(|entry| (entry, text_of(entry, "LaunchOptions")))
            .filter(|(entry, options)| is_ours(entry, options))
            .map(|(_, options)| options)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vl-steam-{tag}-{}-{}",
            std::process::id(),
            crate::store::now_unix()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn other() -> Vec<u8> {
        let mut bytes = b"\x00shortcuts\x00\x000\x00".to_vec();
        bytes.extend(b"\x02appid\x00\x01\x02\x03\x84");
        bytes.extend(b"\x01AppName\x00Other game\x00\x01Exe\x00\"C:\\other.exe\"\x00");
        bytes.extend(b"\x01LaunchOptions\x00--steam\x00");
        bytes.extend(b"\x07Future\x00\x01\x02\x03\x04\x05\x06\x07\x08");
        bytes.extend(b"\x00tags\x00\x010\x00favorite\x00\x08\x08\x08\x08");
        bytes
    }

    #[test]
    fn crc_matches_the_standard() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn other_programs_entries_survive_byte_for_byte() {
        assert_eq!(write(parse(&other()).unwrap()), other());
        assert!(parse(&other()[..40]).is_err());
        assert!(parse(b"\x00shortcuts\x00\x09x\x00\x08\x08").is_err());
        assert!(parse(b"").unwrap().is_empty());
    }

    #[test]
    fn a_port_is_added_once_and_removed_cleanly() {
        let config = temp("add");
        fs::write(config.join("shortcuts.vdf"), other()).unwrap();
        let art = Artwork {
            portrait: b"p".to_vec(),
            icon: b"i".to_vec(),
            ..Default::default()
        };
        let first = Path::new("/old/ViceLauncher.AppImage");
        add_to(&config, first, Some("cnf"), "LarpCity", &art).unwrap();
        let entries = read_entries(&config).unwrap();
        assert_eq!(entries.len(), 2);
        let Some(Item::Int(id)) = field(&entries[1], "appid") else {
            panic!("no appid");
        };
        let id = *id;
        assert!(id >= 0x8000_0000);
        assert!(config.join("grid").join(format!("{id}p.png")).is_file());

        // A moved launcher and a new name change the entry, not its number.
        let second = Path::new("/new/ViceLauncher.AppImage");
        add_to(&config, second, Some("cnf"), "LarpCity 2", &art).unwrap();
        add_to(&config, second, None, "ViceLauncher", &art).unwrap();
        let entries = read_entries(&config).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(field(&entries[1], "appid"), Some(&Item::Int(id)));
        assert_eq!(text_of(&entries[1], "AppName"), "LarpCity 2");
        assert_eq!(
            text_of(&entries[1], "Exe"),
            "\"/new/ViceLauncher.AppImage\""
        );
        assert_eq!(text_of(&entries[1], "LaunchOptions"), "--run \"cnf\"");

        assert!(remove_from(&config, Some("cnf")).unwrap());
        assert!(!remove_from(&config, Some("cnf")).unwrap());
        assert!(!config.join("grid").join(format!("{id}p.png")).exists());
        // The other program also starts with --steam and is not ours to take.
        assert!(remove_from(&config, None).unwrap());
        assert_eq!(fs::read(config.join("shortcuts.vdf")).unwrap(), other());
        let _ = fs::remove_dir_all(config);
    }

    #[test]
    fn a_file_we_cannot_read_is_left_alone() {
        let config = temp("broken");
        fs::write(config.join("shortcuts.vdf"), b"nonsense").unwrap();
        let error = add_to(
            &config,
            Path::new("/x/vicelauncher"),
            None,
            "ViceLauncher",
            &Artwork::default(),
        )
        .unwrap_err();
        assert!(error.contains("left alone"), "{error}");
        assert_eq!(fs::read(config.join("shortcuts.vdf")).unwrap(), b"nonsense");
        let _ = fs::remove_dir_all(config);
    }
}
