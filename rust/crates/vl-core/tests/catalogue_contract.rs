use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vl_core::recipe::{load_recipe_files, parse_recipe};
use vl_core::runner::parse_runners;

fn repo_file(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").join(relative)
}

fn temp_dir(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "vl-core-{tag}-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn every_canonical_recipe_loads() {
    let dir = repo_file("Recipes");
    let expected = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .count();
    let recipes = load_recipe_files(&dir).unwrap();

    assert_eq!(recipes.len(), expected);
    assert!(recipes.iter().any(|recipe| recipe.id == "_generic"));
    assert!(recipes.iter().all(|recipe| !recipe.id.is_empty()));
}

#[test]
fn recipe_fields_and_unknown_data_survive_round_trip() {
    let fixture = r#"{
      "id": "fixture",
      "repo": "a/b",
      "branch": "main",
      "display": "Fixture",
      "source": {"type": "release", "asset": "x.zip", "dest": "app", "futureSource": true},
      "prep": {"type": "files", "dxc": true, "futurePrep": 1,
               "files": [{"path": "a.dll", "url": "https://example.test/a", "sha256": "abc"}]},
      "run": {"exe": "game.exe", "args": "--windowed", "workingDir": "app"},
      "flags": [
        {"key": "PROFILE", "label": "Profile", "desc": "Which profile", "kind": "Env",
         "default": true, "value": 5, "offValue": "off", "section": "Profile", "futureFlag": 2}
      ],
      "files": [{"path": "run.cmd", "text": "@echo off", "futureFile": 3}],
      "writable": ["*.log"],
      "saves": "%LOCALAPPDATA%/fixture/saves",
      "notes": "Notes",
      "homepage": "https://example.test",
      "futureField": {"x": [1, 2, 3]}
    }"#;
    let recipe = parse_recipe(fixture).unwrap();

    assert_eq!(recipe.id, "fixture");
    assert_eq!(recipe.source.kind, "release");
    assert_eq!(recipe.prep.kind, "files");
    assert!(recipe.prep.dxc);
    assert_eq!(recipe.run.working_dir, "app");
    assert_eq!(recipe.flags[0].default, json!(true));
    assert_eq!(recipe.flags[0].value, json!(5));
    assert_eq!(recipe.flags[0].off_value, json!("off"));
    assert_eq!(recipe.files[0].text, "@echo off");

    let value: Value = serde_json::to_value(&recipe).unwrap();
    assert_eq!(value["futureField"], json!({"x": [1, 2, 3]}));
    assert_eq!(value["source"]["futureSource"], json!(true));
    assert_eq!(value["flags"][0]["futureFlag"], json!(2));
    assert_eq!(value["run"]["workingDir"], json!("app"));
    assert_eq!(value["files"][0]["futureFile"], json!(3));
}

#[test]
fn bare_recipe_uses_empty_defaults() {
    let recipe = parse_recipe(r#"{"id":"bare","repo":"a/b"}"#).unwrap();
    assert_eq!(recipe.id, "bare");
    assert_eq!(recipe.source.kind, "");
    assert_eq!(recipe.prep.kind, "");
    assert_eq!(recipe.run.exe, "");
    assert!(recipe.flags.is_empty());
    assert!(recipe.files.is_empty());
    assert!(recipe.writable.is_empty());
    assert_eq!(recipe.saves, "");
    assert_eq!(recipe.saves_linux, "");
    assert_eq!(recipe.linux_fit, None);
}

#[test]
fn bad_recipe_json_is_reported_with_context() {
    assert!(parse_recipe("{not json").is_err());

    let dir = temp_dir("bad");
    fs::write(dir.join("bad.json"), "{not json").unwrap();
    let error = load_recipe_files(&dir).unwrap_err().to_string();
    assert!(error.contains("bad.json"), "{error}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn duplicate_recipe_ids_are_rejected() {
    let dir = temp_dir("dupe");
    fs::write(dir.join("a.json"), r#"{"id":"same","repo":"a/b"}"#).unwrap();
    fs::write(dir.join("b.json"), r#"{"id":"same","repo":"c/d"}"#).unwrap();
    let error = load_recipe_files(&dir).unwrap_err().to_string();
    assert!(error.contains("same"), "{error}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn canonical_runners_and_embedded_recipes_load() {
    let raw = fs::read_to_string(repo_file("runners.json")).unwrap();
    let runners = parse_runners(&raw).unwrap();
    assert_eq!(runners.len(), 12);
    assert!(runners.iter().any(|runner| runner.id == "pengvin"));
    assert!(runners.iter().any(|runner| runner.id == "minixs"));
    assert!(
        runners
            .iter()
            .all(|runner| !runner.id.is_empty() && !runner.name.is_empty())
    );
    for runner in &runners {
        assert!(!runner.recipe.id.is_empty(), "runner {}", runner.id);
    }
}

#[test]
fn runner_without_recipe_still_loads() {
    let runners = parse_runners(r#"[{"id":"only","name":"Only"}]"#).unwrap();
    assert_eq!(runners.len(), 1);
    assert_eq!(runners[0].id, "only");
    assert_eq!(runners[0].recipe.id, "");
    assert!(runners[0].gpu.is_empty());
}
