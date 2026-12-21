use serde_json::{Value, json};
use vl_core::CoreError;
use vl_core::settings::Settings;
use vl_core::theme::{THEME_IDS, normalize_theme, resolve_theme};

const SAMPLE: &str = r#"{
  "gameFolder": "D:/Games/GTAVI",
  "workspaceRoot": null,
  "theme": "dark",
  "reduceMotion": false,
  "christmasDecorations": true,
  "repoOverrides": {"gimzzy": "https://git.example.test/gimzzy/vi"},
  "recentPorts": ["larp-more-better", "vodka"],
  "saveOverrides": {"larp": "%LOCALAPPDATA%/larp/saves"},
  "lastTab": "play",
  "shareData": false,
  "knownIds": [1, 2.5, true, null],
  "futureKnob": {"x": [1, 2, 3], "nested": {"deep": "kept"}}
}"#;

#[test]
fn unknown_values_survive_edit_and_save() {
    let original: Value = serde_json::from_str(SAMPLE).unwrap();
    let mut settings = Settings::parse(SAMPLE).unwrap();
    settings.set("theme", json!("light"));
    let saved = settings.to_json_pretty();
    let reparsed = Settings::parse(&saved).unwrap();
    let saved_json: Value = serde_json::from_str(&saved).unwrap();

    assert_eq!(reparsed.string("theme"), Some("light"));
    for key in [
        "gameFolder",
        "workspaceRoot",
        "reduceMotion",
        "christmasDecorations",
        "repoOverrides",
        "recentPorts",
        "saveOverrides",
        "shareData",
        "knownIds",
        "futureKnob",
    ] {
        assert_eq!(saved_json[key], original[key], "changed {key}");
    }
    assert_eq!(saved_json["futureKnob"]["nested"]["deep"], "kept");
}

#[test]
fn bom_and_empty_object_parse_and_bad_json_is_rejected() {
    let settings = Settings::parse("\u{feff}{}").expect("BOM should be accepted");
    assert_eq!(settings.to_json_pretty().trim(), "{}");

    assert!(matches!(
        Settings::parse("{not json"),
        Err(CoreError::Json { .. })
    ));
    assert!(matches!(Settings::parse("[]"), Err(CoreError::Json { .. })));
    assert!(matches!(
        Settings::parse("null"),
        Err(CoreError::Json { .. })
    ));
}

#[test]
fn typed_getters_use_defaults_for_missing_or_wrong_types() {
    let settings = Settings::parse(
        r#"{"reduceMotion":"yes","notAString":true,"autoSaveKeep":2.5,"sessionShotMinutes":7,"theme":42}"#,
    )
    .unwrap();

    assert_eq!(settings.string("missing"), None);
    assert_eq!(settings.string("notAString"), None);
    assert!(settings.boolean("missing", true));
    assert!(!settings.boolean("missing", false));
    assert!(settings.boolean("reduceMotion", true));
    assert_eq!(settings.integer("autoSaveKeep", 5), 5);
    assert_eq!(settings.integer("missing", 9), 9);
    assert_eq!(settings.float("autoSaveKeep", 1.5), 2.5);
    assert_eq!(settings.float("sessionShotMinutes", 0.0), 7.0);
    assert_eq!(settings.theme(), "dark");
}

#[test]
fn blank_or_missing_folders_are_none() {
    let missing = Settings::empty();
    assert_eq!(missing.game_folder(), None);
    assert_eq!(missing.workspace_root(), None);

    let blank = Settings::parse(r#"{"gameFolder":"   ","workspaceRoot":""}"#).unwrap();
    assert_eq!(blank.game_folder(), None);
    assert_eq!(blank.workspace_root(), None);

    let set = Settings::parse(r#"{"gameFolder":" /games/vi ","workspaceRoot":"/ports"}"#).unwrap();
    assert_eq!(set.game_folder(), Some(" /games/vi "));
    assert_eq!(set.workspace_root(), Some("/ports"));
}

#[test]
fn settings_defaults_match_existing_behavior() {
    let settings =
        Settings::parse(r#"{"reduceMotion":true,"christmasDecorations":false,"theme":"nord"}"#)
            .unwrap();
    assert_eq!(settings.theme(), "nord");
    assert!(settings.reduce_motion());
    assert!(!settings.christmas_decorations());

    let defaults = Settings::empty();
    assert!(!defaults.reduce_motion());
    assert!(defaults.christmas_decorations());
}

#[test]
fn theme_normalization_and_system_resolution() {
    for id in THEME_IDS {
        assert_eq!(normalize_theme(id), id);
    }
    assert_eq!(
        THEME_IDS,
        [
            "dark",
            "light",
            "system",
            "nord",
            "tokyo",
            "catppuccin",
            "gruvbox",
            "rosepine",
            "dracula",
            "onedark",
            "monokai",
            "solarized",
            "everforest",
            "kanagawa"
        ]
    );
    assert_eq!(normalize_theme("  Rose Pine  "), "rosepine");
    assert_eq!(normalize_theme("ROSEPINE"), "rosepine");
    assert_eq!(normalize_theme("  TOKYO  "), "tokyo");
    assert_eq!(normalize_theme("not-a-theme"), "dark");
    assert_eq!(resolve_theme("system", false), "light");
    assert_eq!(resolve_theme("system", true), "dark");
    assert_eq!(resolve_theme("nord", false), "nord");
    assert_eq!(resolve_theme("unknown", true), "dark");
}

#[test]
fn port_and_tab_selection_accessors_read_existing_keys() {
    let settings = Settings::parse(
        r#"{"selectedPort":"larp-more-better","favoritePort":"gimzzy","recentPorts":["vodka",7,"cnf","  "," nope "],"lastTab":"ports"}"#,
    )
    .unwrap();
    assert_eq!(settings.selected_port(), Some("larp-more-better"));
    assert_eq!(settings.favorite_port(), Some("gimzzy"));
    assert_eq!(settings.recent_ports(), vec!["vodka", "cnf", "nope"]);
    assert_eq!(settings.last_tab(), Some("ports"));

    let empty = Settings::empty();
    assert_eq!(empty.selected_port(), None);
    assert_eq!(empty.favorite_port(), None);
    assert!(empty.recent_ports().is_empty());
    assert_eq!(empty.last_tab(), None);

    let wrong = Settings::parse(
        r#"{"selectedPort":"  ","favoritePort":42,"recentPorts":"vodka","lastTab":""}"#,
    )
    .unwrap();
    assert_eq!(wrong.selected_port(), None);
    assert_eq!(wrong.favorite_port(), None);
    assert!(wrong.recent_ports().is_empty());
    assert_eq!(wrong.last_tab(), None);
}

#[test]
fn set_theme_stores_normalized_id() {
    let mut settings = Settings::empty();
    settings.set_theme("  Rose Pine ");
    assert_eq!(settings.string("theme"), Some("rosepine"));
    settings.set_theme("unknown");
    assert_eq!(settings.string("theme"), Some("dark"));
}
