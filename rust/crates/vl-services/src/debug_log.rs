//! One debug log per launch in `logs/`, newest five kept (`Services/DebugLog.cs`).
//! Everything here is diagnostic: it never fails into the app.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use vl_core::settings::Settings;

const KEEP: usize = 5;

static WRITER: Mutex<Option<fs::File>> = Mutex::new(None);

pub fn folder(local_root: &Path) -> PathBuf {
    local_root.join("logs")
}

/// Opens this launch's log and drops the oldest ones. Nothing is written before this.
pub fn start(local_root: &Path, settings: &Settings) {
    let mut writer = WRITER.lock().unwrap_or_else(|error| error.into_inner());
    if writer.is_some() {
        return;
    }
    *writer = open(&folder(local_root));
    drop(writer);

    let or_unset = |key: &str| {
        settings
            .string(key)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("not set")
            .to_owned()
    };
    write(
        "app",
        &format!("ViceLauncher {} starting", env!("CARGO_PKG_VERSION")),
    );
    write(
        "app",
        &format!(
            "os: {} · {} · {} cores",
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::thread::available_parallelism().map_or(0, usize::from)
        ),
    );
    write("app", &format!("data: {}", local_root.display()));
    write("app", &format!("game: {}", or_unset("gameFolder")));
    write(
        "app",
        &format!(
            "ports: {}",
            crate::ports::workspace_path(local_root, settings).display()
        ),
    );
    write(
        "app",
        &format!(
            "settings: theme={} interval={} onStart={} autoPorts={} autoApp={} console={} minimise={}",
            settings.theme(),
            settings.integer("checkIntervalMinutes", 60),
            settings.boolean("checkOnStart", true),
            settings.boolean("autoUpdatePorts", false),
            settings.boolean("autoUpdateApp", false),
            settings.boolean("showConsole", true),
            settings.boolean("minimiseOnLaunch", true),
        ),
    );
}

fn open(folder: &Path) -> Option<fs::File> {
    fs::create_dir_all(folder).ok()?;
    let mut old: Vec<_> = fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("debug-") && name.ends_with(".log")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    old.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, path) in old.iter().skip(KEEP - 1) {
        let _ = fs::remove_file(path);
    }
    let stamp: String = crate::store::local_iso(crate::store::now_unix())
        .chars()
        .take(19)
        .filter(char::is_ascii_digit)
        .collect();
    let (day, time) = stamp.split_at_checked(8)?;
    fs::File::create(folder.join(format!("debug-{day}-{time}.log"))).ok()
}

pub fn write(source: &str, line: &str) {
    if line.trim().is_empty() {
        return;
    }
    let mut writer = WRITER.lock().unwrap_or_else(|error| error.into_inner());
    let Some(file) = writer.as_mut() else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let clock = crate::store::local_iso(now.as_secs() as i64);
    let clock = clock.get(11..19).unwrap_or("");
    // Debug logs travel with issue reports, so a GitHub token never lands in them.
    let line = crate::net::redact_secrets(line);
    // Crash text has several lines; each keeps its own time and source.
    let text: String = line
        .lines()
        .map(|part| format!("{clock}.{:03} [{source}] {part}\n", now.subsec_millis()))
        .collect();
    let _ = file.write_all(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_logs_are_kept() {
        let dir = std::env::temp_dir().join(format!("vl-debug-log-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for index in 0..8 {
            fs::write(dir.join(format!("debug-2020010{index}-000000.log")), "x").unwrap();
        }
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        assert!(open(&dir).is_some());
        let logs = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("debug-"))
            .count();
        assert_eq!(logs, KEEP);
        assert!(dir.join("notes.txt").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
