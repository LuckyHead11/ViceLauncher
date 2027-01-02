use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vl_core::settings::Settings;
use vl_services::startup::load_startup;

fn temp_dir(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("vl-startup-{tag}-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

#[test]
fn real_repo_loads_settings_catalogue_and_assets_without_writes() {
    let local = temp_dir("real");
    let settings_path = local.join("settings.json");
    fs::write(
        &settings_path,
        r#"{"selectedPort":"larp-more-better","theme":"nord","futureKnob":{"keep":[1,2]}}"#,
    )
    .unwrap();

    let snapshot = load_startup(&local, &repo_root());

    assert_eq!(snapshot.local_root, local);
    assert_eq!(snapshot.settings.string("theme"), Some("nord"));
    assert_eq!(
        snapshot.settings.raw("futureKnob"),
        Some(&serde_json::json!({"keep": [1, 2]}))
    );
    assert!(snapshot.settings_error.is_none());
    assert!(snapshot.catalog_error.is_none());
    assert!(snapshot.assets.is_some());
    let recipe_files = fs::read_dir(repo_root().join("Recipes"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .count();
    assert_eq!(snapshot.catalog.recipes.len(), recipe_files);
    assert_eq!(
        snapshot.catalog.runners.len(),
        18 + if cfg!(target_os = "macos") { 3 } else { 0 }
    );
    assert_eq!(fs::read_dir(&local).unwrap().count(), 1);

    let _ = fs::remove_dir_all(local);
}

#[test]
fn missing_settings_is_an_empty_document_without_error() {
    let local = temp_dir("missing");
    let snapshot = load_startup(&local, &repo_root());

    assert_eq!(snapshot.settings, Settings::empty());
    assert!(snapshot.settings_error.is_none());
    assert!(snapshot.catalog_error.is_none());
    assert!(snapshot.assets.is_some());
    assert_eq!(fs::read_dir(&local).unwrap().count(), 0);

    let _ = fs::remove_dir_all(local);
}

#[test]
fn malformed_settings_reports_error_and_is_set_aside_unchanged() {
    let local = temp_dir("bad");
    let settings_path = local.join("settings.json");
    fs::write(&settings_path, "{not json").unwrap();

    let snapshot = load_startup(&local, &repo_root());

    assert_eq!(snapshot.settings, Settings::empty());
    let error = snapshot.settings_error.expect("settings error");
    assert!(error.contains("settings.json"), "{error}");
    // The next save writes a new settings.json, so the damaged one is kept under another name.
    assert_eq!(
        fs::read_to_string(local.join("settings.json.broken")).unwrap(),
        "{not json"
    );
    assert!(snapshot.catalog_error.is_none());

    let _ = fs::remove_dir_all(local);
}

#[test]
fn missing_assets_report_catalogue_error_without_panicking() {
    let local = temp_dir("no-local");
    let empty_start = temp_dir("no-assets");

    let snapshot = load_startup(&local, &empty_start);

    assert!(snapshot.assets.is_none());
    assert!(snapshot.catalog.recipes.is_empty());
    assert!(snapshot.catalog.runners.is_empty());
    let error = snapshot.catalog_error.expect("catalogue error");
    assert!(
        error.contains(&empty_start.display().to_string()),
        "{error}"
    );
    assert!(snapshot.settings_error.is_none());

    let _ = fs::remove_dir_all(local);
    let _ = fs::remove_dir_all(empty_start);
}
