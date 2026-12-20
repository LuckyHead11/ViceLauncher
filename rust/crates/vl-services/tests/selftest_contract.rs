use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_log() -> (PathBuf, PathBuf) {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vl-selftest-{}-{unique}", std::process::id()));
    let log = dir.join("nested").join("selftest.log");
    (dir, log)
}

#[test]
fn selftest_passes_and_writes_the_log() {
    let (dir, log) = temp_log();
    let failures = vl_services::selftest::run(&log);
    assert_eq!(failures, 0);

    let text = fs::read_to_string(&log).expect("selftest log should exist");
    assert!(text.contains('\n'));
    let lines: Vec<&str> = text.lines().collect();
    let last = lines
        .iter()
        .rev()
        .find(|line| !line.trim().is_empty())
        .copied();
    assert_eq!(last, Some("ALL PASS"));

    let checks: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| !line.trim().is_empty() && *line != "ALL PASS")
        .collect();
    assert!(checks.len() >= 6, "too few checks: {checks:?}");
    for line in checks {
        assert!(line.starts_with("PASS  "), "unexpected line: {line}");
    }
    let _ = fs::remove_dir_all(&dir);
}
