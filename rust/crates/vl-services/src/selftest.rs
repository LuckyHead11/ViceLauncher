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
    check(
        "first-run onboarding validates folders, consent and settings",
        check_onboarding(),
    );
    check("runtime store keeps settings and state", check_store());
    check("platform capabilities match this OS", check_platform());
    check(
        "controllers: profiles, remapping and demo pad work",
        check_controllers(),
    );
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
            Os::MacOs => {
                !caps.xinput
                    && !caps.proton_launch
                    && !caps.steam_shortcuts
                    && !caps.appimage_update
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
    let runners = if crate::mac::ON_MAC {
        "runners-macos.json"
    } else {
        "runners.json"
    };
    let fallback_ok = fallback.recipes_dir() == absent.join("Data").join("Recipes")
        && fallback.runners_file() == absent.join("Data").join(runners)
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

fn check_onboarding() -> Result<(), String> {
    use crate::onboarding::{
        PrivacyAnswer, SetupKind, check_game_folder, check_ports_folder, keep_folders,
        record_privacy, save_folders, setup_due,
    };
    let root = env::temp_dir().join(format!(
        "vl-selftest-onboarding-{}-{}",
        std::process::id(),
        crate::store::now_unix()
    ));
    let _ = fs::remove_dir_all(&root);
    let result = (|| -> Result<(), String> {
        let game = root.join("game");
        let local = root.join("local");
        let ports = root.join("ports");
        fs::create_dir_all(&game).map_err(|error| error.to_string())?;
        fs::create_dir_all(&local).map_err(|error| error.to_string())?;
        fs::write(game.join("game_scarlett_master.exe"), b"exe")
            .map_err(|error| error.to_string())?;
        fs::write(
            local.join("settings.json"),
            r#"{"theme":"nord","futureKnob":{"keep":[1,2,3]}}"#,
        )
        .map_err(|error| error.to_string())?;
        let game_text = game.to_string_lossy().into_owned();
        let ports_text = ports.to_string_lossy().into_owned();
        let check = check_game_folder(&game_text);
        let scan = check
            .scan()
            .ok_or_else(|| "valid game folder was not ready".to_owned())?;
        if !check.ready()
            || !scan.looks_like_game()
            || !scan.summary().contains("game_scarlett_master.exe")
        {
            return Err("game folder scan missed its executable".to_owned());
        }
        let inside = game.join("inside");
        if check_ports_folder(&game_text, &inside.to_string_lossy()).is_ok() {
            return Err("ports folder inside the game was accepted".to_owned());
        }
        let refused = record_privacy(&local, PrivacyAnswer::Refuse)?;
        if refused.raw("shareData").and_then(|value| value.as_bool()) != Some(false)
            || refused.string("shareAskedVersion") != Some(env!("CARGO_PKG_VERSION"))
        {
            return Err("privacy refusal was not saved".to_owned());
        }
        let saved = save_folders(&local, &game_text, &ports_text)?;
        if saved.game_folder().is_none()
            || saved.workspace_root().is_none()
            || saved.raw("futureKnob").is_none()
            || saved.string("theme") != Some("nord")
            || !ports.is_dir()
        {
            return Err("folder save lost settings or did not create ports".to_owned());
        }
        if setup_due(&saved).is_some() {
            return Err("setup asked again after it was finished".to_owned());
        }
        let old = root.join("old");
        fs::create_dir_all(&old).map_err(|error| error.to_string())?;
        fs::write(
            old.join("settings.json"),
            r#"{"gameFolder":"Z:\\gone","workspaceRoot":"Y:\\ports","reducedMotion":true}"#,
        )
        .map_err(|error| error.to_string())?;
        if setup_due(&crate::store::load_settings(&old)) != Some(SetupKind::Updated) {
            return Err("an older version was not walked through the update".to_owned());
        }
        let last = crate::store::set_setting(&old, "setupVersion", 1.into())
            .map_err(|error| error.to_string())?;
        if setup_due(&last) != Some(SetupKind::News) {
            return Err("an update did not show what is new".to_owned());
        }
        let kept = keep_folders(&old)?;
        if setup_due(&kept).is_some()
            || kept.game_folder() != Some("Z:\\gone")
            || kept.workspace_root() != Some("Y:\\ports")
            || !kept.reduce_motion()
        {
            return Err("the update changed folders or settings it should keep".to_owned());
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&root);
    result
}

fn check_controllers() -> Result<(), String> {
    use vl_core::controller::{
        ControllerProfile, InputId, Key, PadState, Target, apply_profile, identity_target,
    };
    let root = env::temp_dir().join(format!("vl-selftest-controllers-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;

    let mut swap = ControllerProfile::new("GTA 6 swap");
    swap.set_target(
        InputId::South,
        Target::Pad {
            button: InputId::East,
        },
    );
    swap.set_target(
        InputId::East,
        Target::Pad {
            button: InputId::South,
        },
    );
    swap.set_target(InputId::North, Target::Key { key: Key::E });
    let saved = crate::controllers::profiles::save_profile(&root, swap.clone())
        .map_err(|error| format!("save profile: {error}"))?;
    let settings = crate::controllers::profiles::set_active(&root, &saved.name)
        .map_err(|error| format!("set active: {error}"))?;
    let loaded = crate::controllers::profiles::load_active(&root, &settings);
    if !loaded.same_mappings(&swap) || loaded.remap_count() != 3 {
        return Err("saved profile did not load back with its mappings".to_owned());
    }
    if crate::controllers::profiles::list_profiles(&root).len() != 2 {
        return Err("profile list should hold Default plus the saved profile".to_owned());
    }

    let demo = crate::controllers::demo::demo_state(0.2);
    let out = apply_profile(&demo, &loaded);
    if !out.is_down(InputId::East) || out.is_down(InputId::South) {
        return Err("A→B swap did not replace the virtual pad output".to_owned());
    }
    let identity = apply_profile(
        &PadState::default().press(InputId::South),
        &ControllerProfile::default_profile(),
    );
    if !identity.is_down(InputId::South) || identity_target(InputId::Mute) != Target::Disabled {
        return Err("Default profile is not the identity layout".to_owned());
    }
    let keyed = apply_profile(&PadState::default().press(InputId::North), &loaded);
    if keyed.keys != vec![Key::E] {
        return Err("button→key mapping was not emitted".to_owned());
    }

    let mut mouse = ControllerProfile::new("Mouse");
    mouse.mouse = Some(vl_core::controller::MouseControl {
        source: vl_core::controller::MouseSource::Gyro,
        button: Some(InputId::GL),
        sensitivity: 1.0,
        flip_tilt: false,
        toggle: false,
    });
    crate::controllers::profiles::save_profile(&root, mouse.clone())
        .map_err(|error| format!("save mouse profile: {error}"))?;
    let stored_mouse = crate::controllers::profiles::find_profile(&root, "Mouse")
        .ok_or_else(|| "mouse profile did not load back".to_owned())?;
    if stored_mouse.mouse != mouse.mouse {
        return Err("mouse control settings did not survive saving".to_owned());
    }
    let mut mouse_state = PadState::default().press(InputId::GL);
    mouse_state.set_trigger(InputId::L2, 1.0);
    mouse_state.set_trigger(InputId::R2, 1.0);
    let mouse_held = apply_profile(&mouse_state, &stored_mouse);
    if mouse_held.is_down(InputId::L2) || mouse_held.is_down(InputId::R2) {
        return Err("mouse control did not take over the triggers".to_owned());
    }

    let drivers = crate::controllers::drivers::statuses();
    if drivers.is_empty() || drivers.iter().any(|driver| driver.title.is_empty()) {
        return Err("driver report is empty".to_owned());
    }
    if cfg!(target_os = "windows") && !drivers.iter().any(|driver| driver.id == "vigem") {
        return Err("Windows driver report is missing ViGEmBus".to_owned());
    }
    if cfg!(target_os = "linux") && !drivers.iter().any(|driver| driver.id == "uinput") {
        return Err("Linux driver report is missing uinput".to_owned());
    }
    let _ = fs::remove_dir_all(&root);
    Ok(())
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
