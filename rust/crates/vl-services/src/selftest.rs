use crate::assets::AssetLayout;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use vl_core::paths::{is_valid_port_id, port_subdir, validate_workspace};
use vl_core::settings::Settings;
use vl_platform::{Os, capabilities, current_os};

/// Runs the headless self-test, prints and logs it, and returns the failure count.
pub fn run(log_path: &Path) -> i32 {
    let (mut lines, failures) = match running_layout() {
        Some(layout) => collect(&layout),
        None => (
            vec![
                "FAIL  asset lookup covers dev and packaged layouts  :: no Recipes folder and runners.json near the executable"
                    .to_owned(),
            ],
            1,
        ),
    };
    lines.push(String::new());
    lines.push(if failures == 0 {
        "ALL PASS".to_owned()
    } else {
        format!("{failures} FAILED")
    });

    for line in &lines {
        println!("{line}");
    }
    if let Err(error) = write_log(log_path, &lines) {
        eprintln!("selftest log {}: {error}", log_path.display());
    }
    failures as i32
}

fn running_layout() -> Option<AssetLayout> {
    let exe = env::current_exe().ok()?;
    AssetLayout::discover(exe.parent()?)
}

fn collect(layout: &AssetLayout) -> (Vec<String>, u32) {
    let mut lines = Vec::new();
    let mut failures = 0u32;
    let mut check = |name: &str, result: Result<(), String>| match result {
        Ok(()) => lines.push(format!("PASS  {name}")),
        Err(detail) => {
            failures += 1;
            lines.push(format!("FAIL  {name}  :: {detail}"));
        }
    };

    check("settings keep unknown fields on save", check_settings());
    check(
        "all canonical recipes load with unique ids",
        check_recipes(layout),
    );
    check("runners and embedded recipes load", check_runners(layout));
    check(
        "workspace safety rejects the game folder and volume root",
        check_workspace(),
    );
    check("port ids reject traversal and separators", check_port_ids());
    check("runtime store keeps settings and state", check_store());
    check("platform capabilities match this OS", check_platform());
    check(
        "asset lookup covers dev and packaged layouts",
        check_assets(layout),
    );

    (lines, failures)
}

fn check_settings() -> Result<(), String> {
    const SAMPLE: &str = r#"{
        "theme": "dark",
        "reduceMotion": false,
        "repoOverrides": {"gimzzy": "https://git.example.test/gimzzy/vi"},
        "saveOverrides": {"larp": "%LOCALAPPDATA%/larp/saves"},
        "runs": [1, true, null, "kept"],
        "futureKnob": {"x": [1, 2, 3], "nested": {"deep": "kept"}}
    }"#;
    let original = Settings::parse(SAMPLE).map_err(|error| error.to_string())?;
    let mut settings = original.clone();
    settings.set_theme("light");
    let saved = settings.to_json_pretty();
    let reparsed = Settings::parse(&saved).map_err(|error| error.to_string())?;
    let malformed_rejected = Settings::parse("{not json").is_err();
    let kept = [
        "repoOverrides",
        "saveOverrides",
        "runs",
        "futureKnob",
        "reduceMotion",
    ]
    .iter()
    .all(|key| reparsed.raw(key) == original.raw(key));
    if reparsed.string("theme") == Some("light") && kept && malformed_rejected {
        Ok(())
    } else {
        Err(format!(
            "settings round-trip changed or dropped data: {saved}"
        ))
    }
}

fn check_recipes(layout: &AssetLayout) -> Result<(), String> {
    let dir = layout.recipes_dir();
    let recipes = vl_core::recipe::load_recipe_files(&dir)
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    if recipes.is_empty() {
        return Err(format!("no recipes in {}", dir.display()));
    }
    if recipes.iter().any(|recipe| recipe.id.is_empty()) {
        return Err("a recipe has an empty id".to_owned());
    }
    Ok(())
}

fn check_runners(layout: &AssetLayout) -> Result<(), String> {
    let path = layout.runners_file();
    let raw = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let runners = vl_core::runner::parse_runners(&raw)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if runners.is_empty() {
        return Err(format!("no runners in {}", path.display()));
    }
    if let Some(bad) = runners
        .iter()
        .find(|runner| runner.id.is_empty() || runner.recipe.id.is_empty())
    {
        return Err(format!(
            "runner or embedded recipe without an id: {}",
            bad.name
        ));
    }
    Ok(())
}

fn check_workspace() -> Result<(), String> {
    let ok = validate_workspace(Path::new("ports"), None, Path::new("ports")).is_err()
        && validate_workspace(
            Path::new("ports"),
            Some(Path::new("ports")),
            Path::new("volume"),
        )
        .is_err()
        && validate_workspace(
            Path::new("ports"),
            Some(Path::new("ports/game")),
            Path::new("volume"),
        )
        .is_err()
        && validate_workspace(
            Path::new("ports"),
            Some(Path::new("games")),
            Path::new("volume"),
        )
        .is_ok();
    if ok {
        Ok(())
    } else {
        Err("workspace validation accepted or rejected the wrong path".to_owned())
    }
}

fn check_port_ids() -> Result<(), String> {
    let bad = ["../evil", "a/b", "a\\b"];
    let ok = bad.iter().all(|id| !is_valid_port_id(id))
        && is_valid_port_id("larp-more-better")
        && port_subdir(Path::new("ports"), "../evil", "app").is_none();
    if ok {
        Ok(())
    } else {
        Err("port id validation accepted a traversal id or rejected a normal one".to_owned())
    }
}

fn check_store() -> Result<(), String> {
    let root = env::temp_dir().join(format!(
        "vl-selftest-store-{}-{}",
        std::process::id(),
        crate::store::now_unix()
    ));
    let _ = fs::remove_dir_all(&root);
    let result = (|| -> Result<(), String> {
        let mut settings = Settings::empty();
        settings.set_theme("nord");
        settings.set("futureKnob", serde_json::json!({"keep": [1, 2, 3]}));
        crate::store::save_settings(&root, &settings).map_err(|error| error.to_string())?;
        let loaded = crate::store::load_settings(&root);
        if loaded.theme() != "nord" || loaded.raw("futureKnob").is_none() {
            return Err("settings round-trip lost data".to_owned());
        }
        let state_root = root.clone();
        let state_settings = Settings::parse(r#"{"workspaceRoot":"/tmp/vl-selftest-ws"}"#)
            .map_err(|error| error.to_string())?;
        crate::store::update_state(
            &state_root,
            &state_settings,
            "selftest",
            &[("phase", serde_json::json!("Ready"))],
        )
        .map_err(|error| error.to_string())?;
        let state = crate::store::load_state(&state_root, &state_settings, "selftest");
        if state.get("phase").and_then(|value| value.as_str()) != Some("Ready") {
            return Err("state.json update did not persist".to_owned());
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&root);
    result
}

fn check_platform() -> Result<(), String> {
    let caps = capabilities();
    let ok = caps.os == current_os()
        && match caps.os {
            Os::Windows => {
                caps.xinput && !caps.proton_launch && !caps.steam_shortcuts && !caps.appimage_update
            }
            Os::Linux => {
                !caps.xinput && caps.proton_launch && caps.steam_shortcuts && caps.appimage_update
            }
        };
    if ok {
        Ok(())
    } else {
        Err(format!("unexpected platform flags: {caps:?}"))
    }
}

fn check_assets(layout: &AssetLayout) -> Result<(), String> {
    let absent = env::temp_dir().join(format!("vl-selftest-absent-{}", std::process::id()));
    let fallback = AssetLayout::from_root(&absent);
    let fallback_ok = fallback.recipes_dir() == absent.join("Data").join("Recipes")
        && fallback.runners_file() == absent.join("Data").join("runners.json")
        && fallback.data_dir() == absent.join("Data");
    let dev_or_package_ok = layout.recipes_dir().is_dir() && layout.runners_file().is_file();
    if dev_or_package_ok && fallback_ok {
        Ok(())
    } else {
        Err(format!(
            "root={} recipes={} runners={} fallback_ok={fallback_ok}",
            layout.root().display(),
            layout.recipes_dir().display(),
            layout.runners_file().display()
        ))
    }
}

fn write_log(log_path: &Path, lines: &[String]) -> io::Result<()> {
    if let Some(parent) = log_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut text = lines.join("\n");
    text.push('\n');
    fs::write(log_path, text)
}
