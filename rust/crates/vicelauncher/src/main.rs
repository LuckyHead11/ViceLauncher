// A release build is a window program: no console flashes up behind it.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::env;
use std::process::ExitCode;

use vl_services::ports::PortsSnapshot;
use vl_services::progress::{AppEvent, Reporter};
use vl_services::startup::StartupSnapshot;

const HELP: &str = "\
ViceLauncher, headless

  --version          Print the version
  --help             This text
  --selftest         Run the headless self-test
  --list             List the ports and what is installed
  --install <id>     Install a port and print its progress
  --update <id>      Update an installed port
  --run <id>         Start an installed port and wait for it to exit
  --shortcut <id>    Put a shortcut to an installed port on the desktop
  --steam            Open the desktop app from Steam: full screen in Game Mode
  --demo-controller  Open the desktop app with a simulated PS5 controller

Exit codes: 0 ok, 1 failed, 2 usage.";

/// Steam starts programs with its own old libraries in front of the system's, which breaks git and
/// other tools a port needs. X11 has no larger interface of its own either. Both are read when a
/// program starts, so the launcher starts itself once more with them set right.
#[cfg(target_os = "linux")]
fn settle_environment() {
    use std::os::unix::process::CommandExt;
    const DONE: &str = "VICELAUNCHER_SETTLED";
    const SCALE: &str = "GPUI_X11_SCALE_FACTOR";
    if env::var_os(DONE).is_some() {
        return;
    }
    let libraries = env::var("LD_LIBRARY_PATH").unwrap_or_default();
    let kept: Vec<&str> = libraries
        .split(':')
        .filter(|path| {
            !["/ubuntu12_32", "/ubuntu12_64", "/steam-runtime"]
                .iter()
                .any(|part| path.contains(part))
        })
        .collect();
    let kept = kept.join(":");
    let window = !matches!(
        env::args().nth(1).as_deref(),
        Some(flag) if flag != "--steam" && flag != "--demo-controller"
    );
    let enlarge = window
        && env::var_os(SCALE).is_none()
        && vl_services::device::big_screen(&vl_services::store::load_settings(
            &vl_platform::app_local_root(),
        ));
    if kept == libraries && !enlarge {
        return;
    }
    let Ok(program) = env::current_exe() else {
        return;
    };
    let mut again = std::process::Command::new(program);
    again.args(env::args_os().skip(1)).env(DONE, "1");
    if kept.is_empty() {
        again.env_remove("LD_LIBRARY_PATH");
    } else {
        again.env("LD_LIBRARY_PATH", kept);
    }
    if enlarge {
        again.env(SCALE, "1.2");
    }
    // Comes back only when it failed; then the launcher runs as it was started.
    let _ = again.exec();
}

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    settle_environment();
    let first = env::args().nth(1);
    let Some(flag) = first else {
        vicelauncher_app::ui::run();
        return ExitCode::SUCCESS;
    };

    vl_platform::desktop::attach_parent_console();
    let flag = flag.to_ascii_lowercase();
    match flag.as_str() {
        "--version" => {
            println!("ViceLauncher {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        "--selftest" => {
            let log_path = vl_platform::app_local_root().join("selftest.log");
            let failures = vl_services::selftest::run(&log_path).clamp(0, 255);
            ExitCode::from(failures as u8)
        }
        "--list" => list_ports(),
        // The launcher starts itself with this and administrator rights, so it is not in the help.
        vl_services::deps::NV_HEAP_FLAG => finish(vl_services::deps::raise_nv_heap()),
        "--run" | "--install" | "--update" | "--shortcut" => {
            let Some(port_id) = env::args().nth(2) else {
                eprintln!("{flag} needs a port id. Try --help.");
                return ExitCode::from(2);
            };
            match flag.as_str() {
                "--run" => run_port(&port_id),
                "--shortcut" => finish(make_shortcut(&port_id)),
                _ => finish(install_port(&port_id, flag == "--update")),
            }
        }
        "--steam" => {
            vicelauncher_app::ui::run();
            ExitCode::SUCCESS
        }
        "--demo-controller" => {
            vicelauncher_app::ui::run_with_demo(true);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("Unknown command. Try --help.");
            ExitCode::from(2)
        }
    }
}

fn startup() -> StartupSnapshot {
    let local_root = vl_platform::app_local_root();
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::PathBuf::from))
        .unwrap_or_else(|| local_root.clone());
    vl_services::startup::load_startup(&local_root, &exe_dir)
}

fn ports(snapshot: &StartupSnapshot) -> PortsSnapshot {
    PortsSnapshot::load(
        &snapshot.local_root,
        &snapshot.settings,
        &snapshot.catalog,
        snapshot.assets.as_ref(),
    )
}

fn finish(result: Result<String, String>) -> ExitCode {
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn list_ports() -> ExitCode {
    let ports = ports(&startup());
    let width = ports.rows.iter().map(|row| row.id.len()).max().unwrap_or(0);
    for row in &ports.rows {
        let state = if row.installed {
            format!(
                "installed {}",
                vl_services::updater::short(&row.installed_ref)
            )
        } else {
            "-".to_owned()
        };
        println!("{:width$}  {:<24}  {}", row.id, state.trim_end(), row.name);
    }
    ExitCode::SUCCESS
}

fn install_port(port_id: &str, update: bool) -> Result<String, String> {
    let snapshot = startup();
    let ports = ports(&snapshot);
    let row = ports
        .find(port_id)
        .ok_or_else(|| format!("Unknown port '{port_id}'. Try --list."))?;
    if update && !row.installed {
        return Err(format!("{} is not installed. Use --install.", row.name));
    }
    if cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
        return Err(format!("{} runs on Linux only.", row.name));
    }
    if vl_services::score::other_system(row).is_some() {
        return Err(format!("{} has no Mac version.", row.name));
    }
    let recipe = row
        .recipe
        .as_ref()
        .filter(|recipe| !recipe.source.kind.eq_ignore_ascii_case("manual"))
        .ok_or_else(|| format!("{} has no automatic install.", row.name))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let printer = std::thread::spawn(move || {
        let mut last = String::new();
        for event in rx {
            match event {
                AppEvent::Log { line, .. } => println!("{line}"),
                AppEvent::Progress { detail, .. } if detail != last => {
                    println!("{detail}");
                    last = detail;
                }
                _ => {}
            }
        }
    });
    let reporter = Reporter::new(tx, format!("install:{}", row.id), Some(row.id.clone()));
    let result = vl_services::install::install(
        &snapshot.local_root,
        snapshot.assets.as_ref(),
        &snapshot.settings,
        &row.id,
        recipe,
        &reporter,
    );
    drop(reporter);
    let _ = printer.join();
    result
}

fn make_shortcut(port_id: &str) -> Result<String, String> {
    let ports = ports(&startup());
    let row = ports
        .find(port_id)
        .filter(|row| row.installed)
        .ok_or_else(|| format!("'{port_id}' is not installed. Try --list."))?;
    vl_services::ports::create_shortcut(&row.id, &row.name)
        .map(|path| format!("Shortcut saved to {}", path.display()))
}

fn run_port(port_id: &str) -> ExitCode {
    let snapshot = startup();
    let (tx, _rx) = std::sync::mpsc::channel();
    let reporter = Reporter::new(tx, format!("run:{port_id}"), None);
    // Without the launcher's window, this is what passes controllers on to the port.
    let _controllers = ports(&snapshot)
        .find(port_id)
        .is_some_and(|row| row.installed)
        .then(|| {
            use vl_services::controllers::{ControllerService, profiles};
            let (root, settings) = (&snapshot.local_root, &snapshot.settings);
            let profile = profiles::for_port(root, settings, port_id)
                .unwrap_or_else(|| profiles::load_active(root, settings));
            let service = ControllerService::start(
                root.clone(),
                profile,
                vl_services::controllers::uses_steam_input(settings),
                false,
            );
            service.set_auto_pair(settings.boolean("controllerAutoPair", true));
            service.set_direct(vl_services::controllers::passes_through(settings));
            if let Some(recipe) = vl_services::store::recipe_for_id(&snapshot.catalog, port_id) {
                service
                    .set_native_controllers(vl_services::controllers::native_controllers(&recipe));
            }
            service.set_game_active(true);
            service
        });
    if let Err(error) = vl_services::install::launch(
        &snapshot.local_root,
        &snapshot.settings,
        &snapshot.catalog,
        port_id,
        false,
        &reporter,
    ) {
        eprintln!("{error}");
        notify_failure(&error);
        return ExitCode::from(1);
    }
    // A launch returns once the process is spawned; a desktop shortcut lives until the game exits.
    // The session stays open until its state, report and save backup are written.
    while vl_services::install::is_running(port_id) || vl_services::install::session_open() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    vl_services::board::flush(std::time::Duration::from_secs(5));
    let state = vl_services::store::load_state(&snapshot.local_root, &snapshot.settings, port_id);
    let exit_code = state
        .get("lastExitCode")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(1);
    if exit_code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// A desktop shortcut runs without a terminal, so a failed launch still needs to say something.
fn notify_failure(text: &str) {
    if !vl_platform::desktop::stderr_is_read() {
        vl_platform::desktop::show_failure("ViceLauncher", text);
    }
}
