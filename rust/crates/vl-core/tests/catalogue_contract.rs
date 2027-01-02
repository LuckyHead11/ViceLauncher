use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vl_core::recipe::{load_recipe_files, parse_recipe};
use vl_core::runner::parse_runners;

fn repo_file(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative)
}

fn temp_dir(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vl-core-{tag}-{}-{unique}", std::process::id()));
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
fn bare_recipe_uses_reference_defaults() {
    let recipe = parse_recipe(r#"{"id":"bare","repo":"a/b"}"#).unwrap();
    assert_eq!(recipe.id, "bare");
    assert_eq!(recipe.branch, "main");
    assert_eq!(recipe.source.kind, "git");
    assert_eq!(recipe.source.asset, "*");
    assert_eq!(recipe.source.dest, "app");
    assert_eq!(recipe.prep.kind, "none");
    assert_eq!(recipe.run.exe, "");
    assert!(recipe.flags.is_empty());
    assert!(recipe.files.is_empty());
    assert!(recipe.writable.is_empty());
    assert_eq!(recipe.saves, "");
    assert_eq!(recipe.saves_linux, "");
    assert!(!recipe.linux_badge);
    assert_eq!(recipe.linux_fit, 0);

    let value = serde_json::to_value(&recipe).unwrap();
    assert!(value.get("linuxBadge").is_none(), "{value}");
    assert!(value.get("linuxFit").is_none(), "{value}");
    assert!(value.get("futureField").is_none(), "{value}");
}

#[test]
fn real_recipes_get_reference_defaults_for_omitted_fields() {
    let dir = repo_file("Recipes");

    let jaxe = parse_recipe(&fs::read_to_string(dir.join("jaxe.json")).unwrap()).unwrap();
    assert_eq!(jaxe.branch, "main");
    assert_eq!(jaxe.prep.kind, "none");

    let larp = parse_recipe(&fs::read_to_string(dir.join("larp.json")).unwrap()).unwrap();
    assert_eq!(larp.source.kind, "git");
    assert_eq!(larp.source.asset, "*");
    assert_eq!(larp.source.dest, "app");

    let cnf = parse_recipe(&fs::read_to_string(dir.join("cnf.json")).unwrap()).unwrap();
    assert!(cnf.linux_badge);
    assert_eq!(cnf.linux_fit, 97);
    let cnf_value = serde_json::to_value(&cnf).unwrap();
    assert_eq!(cnf_value["linuxBadge"], json!(true));
    assert_eq!(cnf_value["linuxFit"], json!(97));

    let recipes = load_recipe_files(&dir).unwrap();
    let mut defaulted_section = false;
    for recipe in &recipes {
        for flag in &recipe.flags {
            assert!(!flag.kind.is_empty(), "{} flag {}", recipe.id, flag.key);
            assert!(!flag.section.is_empty(), "{} flag {}", recipe.id, flag.key);
            if flag.section == "Options" {
                defaulted_section = true;
            }
        }
    }
    assert!(
        defaulted_section,
        "no section-less flag got the Options default"
    );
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
fn cnf_v2_recipe_carries_its_ini_flags_and_linux_variant() {
    let dir = repo_file("Recipes");
    let recipe = parse_recipe(&fs::read_to_string(dir.join("cnf-v2.json")).unwrap()).unwrap();
    assert_eq!(recipe.id, "cnf-v2");
    assert_eq!(
        recipe.source.url,
        "https://vice.kirbybirdies.com/downloads/mirrors/cnf-v2-ee424ca0e9.7z"
    );
    assert_eq!(
        recipe.source.sha256,
        "300dce187989b66f324fe610236a0f3dbd07f81a77527418a548dc0d05726d62"
    );
    assert_eq!(recipe.settings_ini, "%LOCALAPPDATA%/cnf/settings.ini");
    assert!(recipe.saves.contains("GameSave/000900002C4E0001/scid-"));
    assert!(
        recipe
            .files
            .iter()
            .any(|file| file.path == "run-vicelauncher.sh")
    );
    assert_eq!(
        recipe
            .flags
            .iter()
            .filter(|flag| flag.kind.eq_ignore_ascii_case("Ini"))
            .count(),
        107
    );
    assert!(
        recipe
            .flags
            .iter()
            .filter(|flag| flag.kind.eq_ignore_ascii_case("Ini"))
            .all(|flag| flag.extra.contains_key("group"))
    );
    let mut linux = recipe.clone();
    linux.apply_linux_variant();
    assert!(linux.settings_ini.starts_with("$XDG_DATA_HOME/cnf/prefix/"));
    assert!(linux.saves.starts_with("$XDG_DATA_HOME/cnf/prefix/"));
    assert_eq!(linux.run.exe, "app/run-vicelauncher.sh");
    assert_eq!(linux.run.args, "\"{gameExe}\"");
}

#[test]
fn canonical_runners_and_embedded_recipes_load() {
    let raw = fs::read_to_string(repo_file("runners.json")).unwrap();
    let runners = parse_runners(&raw).unwrap();
    assert_eq!(runners.len(), 18);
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
    assert_eq!(runners[0].branch, "main");
    assert_eq!(runners[0].approach, "Custom runner");
    assert_eq!(runners[0].recipe.id, "");
    assert!(runners[0].gpu.is_empty());
}
