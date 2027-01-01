//! Looks over the PC before anything is played: what ports ask for, what is here, and what to do
//! about the difference.

use std::path::Path;

use vl_core::recipe::Recipe;
use vl_core::settings::Settings;

use crate::deps::DepItem;
use crate::mac::Mac;

/// Set once the player has seen the result.
pub const SEEN: &str = "pcCheckSeen";
/// A driver this old misses fixes that ports of a new game need.
const OLD_DRIVER_DAYS: i64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Good,
    /// Playable, but something could be better.
    Note,
    /// Ports will not start or will crash.
    Problem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub level: Level,
    /// What this PC has.
    pub found: String,
    /// What to do, or nothing when all is well.
    pub advice: String,
    /// The missing part, when the launcher can install it.
    pub install: Option<String>,
}

/// What was read from this PC.
#[derive(Debug, Clone, Default)]
struct Facts {
    windows: bool,
    system: String,
    /// The Windows build number.
    build: Option<u32>,
    gpu: String,
    vram_gb: i32,
    driver: String,
    driver_days: Option<i64>,
    cpu: String,
    avx2: bool,
    ram_gb: i32,
    swap_gb: f64,
    /// Windows chooses the size of the page file itself.
    swap_managed: bool,
    /// Free space where ports are installed.
    free_gb: Option<f64>,
    /// The game or the ports are on a disk with moving parts.
    hard_disk: bool,
}

/// Reads this PC and judges it. Starts programs, so not on the UI thread. `ports_folder` is where
/// ports go, also before that is saved. On a Mac, only the `mac_ports` count.
pub fn run(
    settings: &Settings,
    game_folder: &str,
    ports_folder: &str,
    mac_ports: &[Recipe],
) -> Vec<Check> {
    let facts = read(settings, game_folder, ports_folder);
    let mut checks = if crate::mac::ON_MAC {
        judge_mac(&facts, &crate::mac::this_mac(), mac_ports)
    } else {
        judge(&facts)
    };
    checks.extend(parts(crate::deps::check()));
    // What needs a look comes first.
    checks.sort_by_key(|check| std::cmp::Reverse(check.level));
    checks
}

fn read(settings: &Settings, game_folder: &str, ports_folder: &str) -> Facts {
    let rig = crate::score::detect_rig(settings.string("gpuAdapter"));
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    let (driver, driver_days) = driver_of(&rig.gpu_name);
    let folders = [game_folder, ports_folder].map(|folder| crate::store::expand_env(folder.trim()));
    Facts {
        windows: cfg!(windows),
        system: sysinfo::System::long_os_version().unwrap_or_default(),
        build: sysinfo::System::kernel_version().and_then(|build| build.parse().ok()),
        gpu: rig.gpu_name,
        vram_gb: rig.vram_gb,
        driver,
        driver_days,
        cpu: crate::score::cpu_name(),
        #[cfg(target_arch = "x86_64")]
        avx2: std::arch::is_x86_feature_detected!("avx2"),
        #[cfg(not(target_arch = "x86_64"))]
        avx2: true,
        ram_gb: rig.ram_gb,
        swap_gb: system.total_swap() as f64 / f64::from(1u32 << 30),
        swap_managed: swap_managed(),
        free_gb: near(&folders[1]).and_then(crate::install::free_gb),
        hard_disk: folders
            .iter()
            .any(|folder| near(folder).is_some_and(on_hard_disk)),
    }
}

/// The folder, or the closest one above it that exists.
fn near(folder: &str) -> Option<&Path> {
    Path::new(folder)
        .ancestors()
        .find(|path| !path.as_os_str().is_empty() && path.is_dir())
}

fn on_hard_disk(path: &Path) -> bool {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .is_some_and(|disk| disk.kind() == sysinfo::DiskKind::HDD)
}

fn check(name: &str, level: Level, found: String, advice: &str) -> Check {
    Check {
        name: name.to_owned(),
        level,
        found,
        advice: advice.to_owned(),
        install: None,
    }
}

/// A Mac has one chip and one memory, and each port says what it asks of them.
fn judge_mac(facts: &Facts, mac: &Mac, ports: &[Recipe]) -> Vec<Check> {
    let mut out = vec![
        check("System", Level::Good, facts.system.clone(), ""),
        check("Chip", Level::Good, facts.cpu.clone(), ""),
        check(
            "Memory",
            Level::Good,
            if facts.ram_gb > 0 {
                format!("{} GB", facts.ram_gb)
            } else {
                "Could not be read".to_owned()
            },
            "",
        ),
    ];
    let none = !ports.is_empty()
        && ports
            .iter()
            .all(|port| crate::mac::blocked(port, mac).is_some());
    for port in ports {
        let (level, found, advice) = if let Some(reason) = crate::mac::blocked(port, mac) {
            let level = if none { Level::Problem } else { Level::Note };
            (level, "Does not run on this Mac", reason)
        } else if let Some(reason) = crate::mac::short_of_memory(port, mac) {
            (Level::Note, "Runs, but not well", reason)
        } else {
            (Level::Good, "Runs on this Mac", String::new())
        };
        out.push(check(&port.display, level, found.to_owned(), &advice));
    }
    if let Some(free) = facts.free_gb {
        out.push(check(
            "Free space for ports",
            match free {
                ..10.0 => Level::Problem,
                ..25.0 => Level::Note,
                _ => Level::Good,
            },
            format!("{free:.0} GB"),
            match free {
                ..10.0 => "Ports and their shaders need more. Free some space, or put ports on another drive in Settings.",
                ..25.0 => "Enough for one port. BareMetalVI needs about 20 GB.",
                _ => "",
            },
        ));
    }
    out.extend(hard_disk(facts));
    out
}

fn hard_disk(facts: &Facts) -> Option<Check> {
    facts.hard_disk.then(|| {
        check(
            "Drive",
            Level::Note,
            "Hard disk".to_owned(),
            "The city loads too slowly from a hard disk, so it stutters. Put the game and your ports on an SSD.",
        )
    })
}

fn judge(facts: &Facts) -> Vec<Check> {
    let mut out = Vec::new();

    let old_windows = facts.windows && facts.build.is_some_and(|build| build < 22_000);
    out.push(check(
        "System",
        if old_windows {
            Level::Note
        } else {
            Level::Good
        },
        facts.system.clone(),
        if old_windows {
            "Most ports run on Windows 10. A few, such as Suspect Native, need Windows 11."
        } else {
            ""
        },
    ));

    let named = !facts.gpu.is_empty() && !facts.gpu.to_ascii_lowercase().contains("unknown");
    let memory = if facts.vram_gb > 0 {
        format!("{}, {} GB", facts.gpu, facts.vram_gb)
    } else {
        facts.gpu.clone()
    };
    let (level, found, advice) = if !named {
        (
            Level::Problem,
            "No graphics card found".to_owned(),
            "Install the driver of your graphics card from NVIDIA, AMD or Intel, then check again.",
        )
    } else if before_ray_tracing(&facts.gpu) {
        (
            Level::Problem,
            memory,
            "Most ports need an RTX 20, Radeon RX 6000, Intel Arc or newer card. Look for a port with a mode without ray tracing.",
        )
    } else if (1..8).contains(&facts.vram_gb) {
        (
            Level::Note,
            memory,
            "Most ports ask for 8 GB of video memory. Use a low graphics preset, and pick a port with a high fit score.",
        )
    } else {
        (Level::Good, memory, "")
    };
    out.push(check("Graphics card", level, found, advice));

    if !facts.driver.is_empty() {
        let old = facts.driver_days.is_some_and(|days| days > OLD_DRIVER_DAYS);
        out.push(check(
            "Graphics driver",
            if old { Level::Note } else { Level::Good },
            match facts.driver_days {
                Some(days) if old => {
                    format!("{}, about {} months old", facts.driver, days / 30)
                }
                _ => facts.driver.clone(),
            },
            if old {
                "A newer driver can fix crashes and wrong pictures. Get it from the maker of your graphics card."
            } else {
                ""
            },
        ));
    }

    out.push(check(
        "Processor",
        if facts.avx2 {
            Level::Good
        } else {
            Level::Problem
        },
        facts.cpu.clone(),
        if facts.avx2 {
            ""
        } else {
            "It has no AVX2, which most ports need to start."
        },
    ));

    let ram = facts.ram_gb;
    out.push(check(
        "Memory",
        match ram {
            1..12 => Level::Problem,
            12..16 => Level::Note,
            _ => Level::Good,
        },
        if ram > 0 {
            format!("{ram} GB")
        } else {
            "Could not be read".to_owned()
        },
        if (1..16).contains(&ram) {
            "Most ports ask for 16 GB. Close browsers and other games before you play."
        } else {
            ""
        },
    ));

    // Ports ask for far more memory than they use at once, and end when nobody can promise it.
    let short = !facts.swap_managed && ram > 0 && f64::from(ram) + facts.swap_gb < 40.0;
    let name = if facts.windows { "Page file" } else { "Swap" };
    out.push(check(
        name,
        match (short, facts.swap_gb < 1.0) {
            (true, true) => Level::Problem,
            (true, false) => Level::Note,
            _ => Level::Good,
        },
        if facts.swap_managed {
            "Windows chooses its size".to_owned()
        } else if facts.swap_gb < 1.0 {
            "Turned off".to_owned()
        } else {
            format!("{:.0} GB", facts.swap_gb)
        },
        match (short, facts.windows) {
            (false, _) => "",
            (_, true) => "Ports can close without a word when memory runs out. Search Windows for \"advanced system settings\", open Performance, Advanced, Virtual memory, and let Windows manage the size.",
            (_, false) => "Ports can close without a word when memory runs out. Add a swap file or zram, so that memory and swap are 40 GB together.",
        },
    ));

    if let Some(free) = facts.free_gb {
        out.push(check(
            "Free space for ports",
            match free {
                ..10.0 => Level::Problem,
                ..70.0 => Level::Note,
                _ => Level::Good,
            },
            format!("{free:.0} GB"),
            match free {
                ..10.0 => "Ports and their shaders need more. Free some space, or put ports on another drive in Settings.",
                ..70.0 => "Enough for most ports. larp-more-better and Coroq prepare the game once, which needs about 65 GB.",
                _ => "",
            },
        ));
    }
    out.extend(hard_disk(facts));
    out
}

/// Cards from before ray tracing and mesh shaders, by what their makers call them.
fn before_ray_tracing(gpu: &str) -> bool {
    let name = gpu.to_ascii_uppercase();
    let number = |after: &str| {
        let rest = name.split(after).nth(1)?.trim_start();
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    };
    name.contains("GTX")
        || name.contains(" GT ")
        || name.contains("VEGA")
        || (name.contains("RADEON") && number("RX ").is_some_and(|model| model < 6000))
}

/// The parts ports need, one line for all that are there.
fn parts(items: Vec<DepItem>) -> Vec<Check> {
    let (there, missing): (Vec<DepItem>, Vec<DepItem>) = items.into_iter().partition(|dep| dep.ok);
    let mut out: Vec<Check> = missing
        .into_iter()
        .map(|dep| Check {
            name: dep.name,
            level: Level::Note,
            found: if dep.id == crate::deps::FRAMES {
                "Not installed, optional".to_owned()
            } else {
                "Missing".to_owned()
            },
            // The Settings page says that it is optional in the same words.
            advice: dep.detail.trim_start_matches("Optional. ").to_owned(),
            install: dep.installable.then_some(dep.id),
        })
        .collect();
    if !there.is_empty() {
        let names: Vec<String> = there.into_iter().map(|dep| dep.name).collect();
        out.push(Check {
            name: "What ports need to run".to_owned(),
            level: Level::Good,
            found: names.join(", "),
            advice: String::new(),
            install: None,
        });
    }
    out
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub(crate) fn registry_text(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW,
    };
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let mut text = [0u16; 512];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the names end with a zero, and Windows writes at most `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ | RRF_RT_REG_MULTI_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = text.iter().position(|unit| *unit == 0)?;
    (status == 0).then(|| String::from_utf16_lossy(&text[..end]))
}

/// The driver's version as its maker writes it, and its age in days.
#[cfg(target_os = "windows")]
fn driver_of(gpu: &str) -> (String, Option<i64>) {
    let found = (0..32).find_map(|index| {
        let key = format!(
            "SYSTEM\\CurrentControlSet\\Control\\Class\\{{4d36e968-e325-11ce-bfc1-08002be10318}}\\{index:04}"
        );
        (registry_text(&key, "DriverDesc")?.trim() == gpu).then_some(key)
    });
    let Some(key) = found else {
        return Default::default();
    };
    let version = registry_text(&key, "DriverVersion").unwrap_or_default();
    let date = registry_text(&key, "DriverDate").unwrap_or_default();
    (
        driver_name(gpu, &version),
        driver_time(&date).map(|time| ((crate::store::now_unix() as f64 - time) / 86_400.0) as i64),
    )
}

#[cfg(not(target_os = "windows"))]
fn driver_of(_gpu: &str) -> (String, Option<i64>) {
    Default::default()
}

/// Windows says 32.0.15.6192 where NVIDIA says 561.92.
#[cfg(any(target_os = "windows", test))]
fn driver_name(gpu: &str, version: &str) -> String {
    let digits: String = version.chars().filter(char::is_ascii_digit).collect();
    if !gpu.to_ascii_uppercase().contains("NVIDIA") || digits.len() < 6 {
        return version.to_owned();
    }
    let last = &digits[digits.len() - 5..];
    format!("{}.{}", &last[..3], &last[3..])
}

/// A date the way drivers carry it, month first: 9-24-2026.
#[cfg(any(target_os = "windows", test))]
fn driver_time(date: &str) -> Option<f64> {
    let parts: Vec<u32> = date
        .split('-')
        .filter_map(|part| part.parse().ok())
        .collect();
    let &[month, day, year] = parts.as_slice() else {
        return None;
    };
    crate::store::parse_iso_unix(&format!("{year:04}-{month:02}-{day:02}T00:00:00Z"))
        .map(|time| time as f64)
}

#[cfg(target_os = "windows")]
fn swap_managed() -> bool {
    registry_text(
        "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Memory Management",
        "PagingFiles",
    )
    .is_some_and(|files| managed(&files))
}

#[cfg(not(target_os = "windows"))]
fn swap_managed() -> bool {
    false
}

/// `?:\pagefile.sys`, or a drive with the sizes 0 and 0.
#[cfg(any(target_os = "windows", test))]
fn managed(files: &str) -> bool {
    files.starts_with('?') || files.trim_end().ends_with(" 0 0")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Facts {
        Facts {
            windows: true,
            system: "Windows 11".to_owned(),
            build: Some(26_100),
            gpu: "NVIDIA GeForce RTX 4070".to_owned(),
            vram_gb: 12,
            driver: "616.92".to_owned(),
            driver_days: Some(20),
            cpu: "Ryzen 7".to_owned(),
            avx2: true,
            ram_gb: 32,
            swap_gb: 4.0,
            swap_managed: true,
            free_gb: Some(500.0),
            hard_disk: false,
        }
    }

    fn level(facts: &Facts, name: &str) -> Level {
        let checks = judge(facts);
        checks
            .iter()
            .find(|check| check.name == name)
            .unwrap()
            .level
    }

    #[test]
    fn a_good_pc_has_nothing_to_do() {
        for check in judge(&good()) {
            assert_eq!(
                (check.level, check.advice.as_str()),
                (Level::Good, ""),
                "{check:?}"
            );
        }
    }

    #[test]
    fn what_ports_would_fail_on_is_named_with_a_way_out() {
        let bad = Facts {
            build: Some(19_045),
            gpu: "NVIDIA GeForce GTX 1060".to_owned(),
            vram_gb: 6,
            driver_days: Some(400),
            avx2: false,
            ram_gb: 8,
            swap_gb: 0.0,
            swap_managed: false,
            free_gb: Some(4.0),
            hard_disk: true,
            ..good()
        };
        for check in judge(&bad) {
            assert!(
                check.level > Level::Good && !check.advice.is_empty(),
                "{check:?}"
            );
        }
        assert_eq!(level(&bad, "Page file"), Level::Problem);
        // Plenty of memory does without.
        let plenty = Facts { ram_gb: 64, ..bad };
        assert_eq!(level(&plenty, "Page file"), Level::Good);
        assert_eq!(level(&plenty, "Memory"), Level::Good);
    }

    #[test]
    fn a_mac_is_judged_by_its_ports() {
        let ports: Vec<Recipe> =
            vl_core::runner::parse_runners(include_str!("../../../../runners-macos.json"))
                .unwrap()
                .into_iter()
                .map(|runner| runner.recipe)
                .collect();
        let mac = |chip, macos, ram_gb| Mac {
            chip,
            macos,
            ram_gb,
        };
        let levels = |mac: &Mac| -> Vec<Level> {
            let checks = judge_mac(&good(), mac, &ports);
            // Nothing about a graphics driver, a page file or Windows.
            assert_eq!(checks.len(), 3 + ports.len() + 1, "{checks:?}");
            checks[3..6].iter().map(|check| check.level).collect()
        };
        use Level::{Good, Note, Problem};
        assert_eq!(levels(&mac(5, 27, 48)), [Good, Good, Good]);
        assert_eq!(levels(&mac(5, 27, 16)), [Good, Note, Good]);
        assert_eq!(levels(&mac(1, 15, 16)), [Good, Note, Good]);
        assert_eq!(levels(&mac(1, 14, 16)), [Problem, Problem, Problem]);
    }

    #[test]
    fn older_cards_are_known_by_name() {
        for old in [
            "NVIDIA GeForce GTX 1660",
            "AMD Radeon RX 580",
            "AMD Radeon RX 5700 XT",
            "Radeon RX Vega 56",
        ] {
            assert!(before_ray_tracing(old), "{old}");
        }
        for new in [
            "NVIDIA GeForce RTX 2060",
            "AMD Radeon RX 6600",
            "AMD Radeon RX 9070 XT",
            "Intel Arc A750",
            "AMD Radeon 780M Graphics",
        ] {
            assert!(!before_ray_tracing(new), "{new}");
        }
    }

    #[test]
    fn windows_words_are_read_right() {
        assert_eq!(
            driver_name("NVIDIA GeForce RTX 5070", "32.0.16.1692"),
            "616.92"
        );
        assert_eq!(
            driver_name("AMD Radeon RX 7800", "32.0.12033.1030"),
            "32.0.12033.1030"
        );
        assert_eq!(driver_time("1-2-1970"), Some(86_400.0));
        assert_eq!(driver_time(""), None);
        assert!(managed("?:\\pagefile.sys") && managed("C:\\pagefile.sys 0 0"));
        assert!(!managed("C:\\pagefile.sys 1024 2048") && !managed(""));
    }

    #[test]
    fn missing_parts_come_with_their_button() {
        let dep = |id: &str, ok: bool| DepItem {
            id: id.to_owned(),
            name: id.to_owned(),
            ok,
            detail: "Optional. Why".to_owned(),
            installable: true,
        };
        let checks = parts(vec![dep("git", true), dep("rust", false)]);
        assert_eq!(checks[0].install.as_deref(), Some("rust"));
        assert_eq!(checks[0].advice, "Why");
        assert_eq!(
            (checks[1].level, checks[1].found.as_str()),
            (Level::Good, "git")
        );
    }
}
