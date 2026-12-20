use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vicelauncher"))
        .args(args)
        .output()
        .unwrap()
}

fn temp_data(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vl-cli-{tag}-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_with_data(args: &[&str], data: &Path) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_vicelauncher"));
    command.args(args);
    #[cfg(target_os = "windows")]
    command.env("LOCALAPPDATA", data);
    #[cfg(target_os = "linux")]
    command
        .env("XDG_DATA_HOME", data)
        .env("HOME", data.join("home"));
    command.output().unwrap()
}

#[test]
fn version_prints_package_version() {
    let out = run(&["--version"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("ViceLauncher {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_lists_headless_flags() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for flag in ["--version", "--help", "--selftest"] {
        assert!(text.contains(flag), "missing {flag}");
    }
}

#[test]
fn unknown_flag_is_usage_error() {
    let out = run(&["--definitely-not-a-flag"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Try --help"));
}

#[test]
fn selftest_is_headless_and_writes_log() {
    let data = temp_data("selftest");
    let out = run_with_data(&["--selftest"], &data);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(stdout.ends_with("ALL PASS\n"), "{stdout}");

    let log = data.join("ViceLauncher").join("selftest.log");
    assert!(log.is_file(), "missing {}", log.display());
    let saved = fs::read_to_string(&log).unwrap();
    assert!(saved.trim_end().ends_with("ALL PASS"), "{saved}");

    let _ = fs::remove_dir_all(&data);
}

#[test]
fn help_and_version_do_not_create_data_files() {
    let data = temp_data("readonly");
    for args in [&["--version"][..], &["--help"][..]] {
        let out = run_with_data(args, &data);
        assert!(out.status.success());
        assert!(
            !data.join("ViceLauncher").exists(),
            "{} created data files",
            args[0]
        );
    }
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn selftest_outside_assets_fails_and_still_writes_log() {
    let app_dir = temp_data("no-assets");
    let exe_name = if cfg!(windows) {
        "vicelauncher.exe"
    } else {
        "vicelauncher"
    };
    let exe = app_dir.join(exe_name);
    fs::copy(env!("CARGO_BIN_EXE_vicelauncher"), &exe).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let data = temp_data("no-assets-data");

    let mut command = Command::new(&exe);
    command.arg("--selftest");
    #[cfg(target_os = "windows")]
    command.env("LOCALAPPDATA", &data);
    #[cfg(target_os = "linux")]
    command
        .env("XDG_DATA_HOME", &data)
        .env("HOME", data.join("home"));
    let out = command.output().unwrap();

    assert_eq!(
        out.status.code(),
        Some(1),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(stdout.contains("FAIL  "), "{stdout}");
    assert!(stdout.ends_with("1 FAILED\n"), "{stdout}");
    let log = data.join("ViceLauncher").join("selftest.log");
    let saved = fs::read_to_string(&log).expect("failure should still write the log");
    assert!(saved.contains("FAIL  "), "{saved}");
    assert!(saved.trim_end().ends_with("1 FAILED"), "{saved}");

    let _ = fs::remove_dir_all(&app_dir);
    let _ = fs::remove_dir_all(&data);
}
