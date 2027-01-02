//! Controller detection, live input, remapping profiles and virtual output.

#[cfg(any(target_os = "windows", target_os = "linux"))]
mod ble;
pub mod demo;
pub mod drivers;
pub mod engine;
mod generic;
#[cfg(target_os = "windows")]
mod hidhide;
mod joycons;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_ble;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod pairing;
pub mod profiles;
pub mod reports;
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod steam;
mod tilt;
#[cfg(target_os = "windows")]
mod win;

pub use engine::{ControllersSnapshot, DeviceSnapshot, GameSight, PairState};
use engine::{Engine, PadSource, VirtualSink};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use vl_core::controller::{ControllerKind, ControllerProfile};
use vl_core::recipe::Recipe;
use vl_core::settings::Settings;

/// True when an engine note is the Linux input-permission warning that has a Fix action.
pub fn needs_input_permission_fix(note: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        note.contains(linux::PERMISSION_NOTE) || note.contains("Could not create the virtual")
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = note;
        false
    }
}

/// Resolves the Linux input-permission warning (adds the user to `input` and a udev rule).
#[cfg(target_os = "linux")]
pub fn fix_input_permissions(progress: &crate::progress::Reporter) -> Result<String, String> {
    linux::fix_permissions(progress)
}

#[cfg(not(target_os = "linux"))]
pub fn fix_input_permissions(_progress: &crate::progress::Reporter) -> Result<String, String> {
    Err("Controller permissions only need fixing on Linux.".to_owned())
}

/// True when Linux still needs controller drivers or input permissions set up.
#[cfg(target_os = "linux")]
pub fn auto_setup_needed() -> bool {
    linux::setup_needed()
}

#[cfg(not(target_os = "linux"))]
pub fn auto_setup_needed() -> bool {
    false
}

/// Sets up Linux controller drivers and input permissions in one privileged step.
#[cfg(target_os = "linux")]
pub fn auto_setup_controllers(progress: &crate::progress::Reporter) -> Result<String, String> {
    linux::auto_setup(progress)
}

#[cfg(not(target_os = "linux"))]
pub fn auto_setup_controllers(_progress: &crate::progress::Reporter) -> Result<String, String> {
    Ok(String::new())
}

/// What a port has to be told so that it uses the launcher's virtual pad, if there is one.
#[cfg(target_os = "linux")]
pub fn port_env() -> Vec<(&'static str, String)> {
    linux::port_env()
}

/// Linux input-device scan summary for the Input tab (empty on other platforms).
pub fn linux_input_summary() -> String {
    #[cfg(target_os = "linux")]
    {
        linux::input_summary()
    }
    #[cfg(not(target_os = "linux"))]
    {
        String::new()
    }
}

enum Command {
    Profile(ControllerProfile),
    Demo(bool),
    GameActive(bool),
    LauncherFront(bool),
    Paused(bool),
    Disconnect(String),
    Reconnect,
    Pair,
    AutoPair(bool),
    Level(String),
    SteamInput(bool),
    Direct(bool),
    NativeControllers(Vec<ControllerKind>),
    Stop,
}

#[cfg(target_os = "windows")]
fn platform_backends(local_root: &Path) -> (Box<dyn PadSource>, Box<dyn VirtualSink>) {
    win::backends(local_root)
}

#[cfg(target_os = "linux")]
fn platform_backends(local_root: &Path) -> (Box<dyn PadSource>, Box<dyn VirtualSink>) {
    linux::backends(local_root)
}

#[cfg(target_os = "macos")]
fn platform_backends(_local_root: &Path) -> (Box<dyn PadSource>, Box<dyn VirtualSink>) {
    (Box::new(macos::Source::new()), Box::new(macos::Sink))
}

/// The setting for who reads the controllers: `auto`, `steam`, `launcher` or `port`.
pub const READER_KEY: &str = "controllerReader";

/// Whether Steam Input handles the controllers of this program and the ports it starts.
pub fn uses_steam_input(settings: &Settings) -> bool {
    steam_input_from(
        settings,
        std::env::var("SDL_GAMECONTROLLER_IGNORE_DEVICES").ok(),
    )
}

/// Whether ports get the controllers unchanged.
pub fn passes_through(settings: &Settings) -> bool {
    settings.string(READER_KEY) == Some("port")
}

/// Controller kinds a port reads natively (recipe `nativeControllers`), so they do not need to
/// be replaced by the virtual Xbox pad while it runs.
pub fn native_controllers(recipe: &Recipe) -> Vec<ControllerKind> {
    let Some(list) = recipe
        .extra
        .get("nativeControllers")
        .and_then(|value| value.as_array())
    else {
        return Vec::new();
    };
    let mut kinds = Vec::new();
    for name in list.iter().filter_map(|value| value.as_str()) {
        let kind = match name.trim().to_ascii_lowercase().as_str() {
            "xbox" => ControllerKind::Xbox,
            "ps4" | "dualshock4" | "dualshock_4" => ControllerKind::Ps4,
            "ps5" | "dualsense" => ControllerKind::Ps5,
            _ => continue,
        };
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

/// Steam hands a program it runs with Steam Input the list of real controllers to skip.
/// shortcut: a kind of controller that is switched off in Steam is not told apart, so its owner
/// has to choose the launcher by hand; read the list per controller when that comes up.
fn steam_input_from(settings: &Settings, skipped: Option<String>) -> bool {
    match settings.string(READER_KEY) {
        Some("steam") => true,
        Some("launcher" | "port") => false,
        _ => skipped.is_some_and(|list| !list.trim().is_empty()),
    }
}

/// A port that Steam started tells an open launcher to let go of the controllers. The lock ends
/// with the program, also when it crashes.
struct SteamLock {
    path: PathBuf,
    held: Option<std::fs::File>,
}

impl SteamLock {
    fn new(dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(dir);
        Self {
            path: dir.join("steam-input.lock"),
            held: None,
        }
    }

    /// Whether Steam handles the controllers, here or for another ViceLauncher.
    fn check(&mut self, here: bool) -> bool {
        if !here {
            self.held = None;
            return std::fs::File::open(&self.path).is_ok_and(|file| {
                matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
            });
        }
        if self.held.is_none() {
            self.held = std::fs::File::create(&self.path)
                .ok()
                .filter(|file| file.lock_shared().is_ok());
        }
        true
    }
}

/// Waits until no other ViceLauncher uses the controllers, such as a port started from its shortcut
/// while the launcher is open: two would fight over them. `None` when told to stop meanwhile.
/// Commands that came in are left in `waiting`.
/// shortcut: the one that has them does not know about the other's port, so keys and mouse control
/// stay off there; share the running port between them when somebody misses that.
fn claim(
    dir: &Path,
    rx: &Receiver<Command>,
    waiting: &mut Vec<Command>,
) -> Option<Option<std::fs::File>> {
    let _ = std::fs::create_dir_all(dir);
    let Ok(file) = std::fs::File::create(dir.join("in-use.lock")) else {
        return Some(None);
    };
    while let Err(std::fs::TryLockError::WouldBlock) = file.try_lock() {
        for command in rx.try_iter() {
            if matches!(command, Command::Stop) {
                return None;
            }
            waiting.push(command);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Some(Some(file))
}

/// Owns the background controller engine thread and its latest snapshot.
pub struct ControllerService {
    shared: Arc<Mutex<ControllersSnapshot>>,
    commands: Sender<Command>,
    join: Option<JoinHandle<()>>,
}

impl ControllerService {
    pub fn start(
        local_root: PathBuf,
        profile: ControllerProfile,
        mut steam_input: bool,
        demo: bool,
    ) -> Self {
        let shared = Arc::new(Mutex::new(ControllersSnapshot::default()));
        let (commands, rx) = channel();
        let thread_shared = shared.clone();
        let join = std::thread::Builder::new()
            .name("vl-controllers".to_owned())
            .spawn(move || {
                let mut waiting = Vec::new();
                // Before waiting for the controllers: the launcher that has them has to know.
                let mut steam_lock = SteamLock::new(&local_root.join("controllers"));
                steam_lock.check(steam_input);
                let Some(_claim) = claim(&local_root.join("controllers"), &rx, &mut waiting) else {
                    return;
                };
                let (source, sink) = platform_backends(&local_root);
                let mut engine = Engine::new(source, sink, profile, demo);
                engine.set_game_active(false);
                let levels = local_root.join("controllers").join("level.json");
                if let Some(known) = std::fs::read(&levels)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                {
                    engine.set_levels(known);
                }
                engine.set_steam_input(steam_lock.check(steam_input));
                let start = std::time::Instant::now();
                let mut checked = start;
                loop {
                    let mut stop = false;
                    for command in waiting.drain(..).chain(rx.try_iter()) {
                        match command {
                            Command::Profile(profile) => engine.set_profile(profile),
                            Command::Demo(on) => engine.set_demo(on),
                            Command::GameActive(on) => engine.set_game_active(on),
                            Command::LauncherFront(on) => engine.set_launcher_front(on),
                            Command::Paused(on) => engine.set_paused(on),
                            Command::Disconnect(id) => engine.disconnect(&id),
                            Command::Reconnect => engine.reconnect(),
                            Command::Pair => engine.pair(),
                            Command::AutoPair(on) => engine.set_auto_pair(on),
                            Command::Level(id) => engine.set_level(&id),
                            Command::SteamInput(on) => {
                                steam_input = on;
                                engine.set_steam_input(steam_lock.check(on));
                            }
                            Command::Direct(on) => engine.set_direct(on),
                            Command::NativeControllers(kinds) => {
                                engine.set_native_controllers(kinds)
                            }
                            Command::Stop => {
                                stop = true;
                                break;
                            }
                        }
                    }
                    if stop {
                        engine.hush(f32::INFINITY);
                        break;
                    }
                    if checked.elapsed() > std::time::Duration::from_millis(500) {
                        checked = std::time::Instant::now();
                        engine.set_steam_input(steam_lock.check(steam_input));
                    }
                    let now = start.elapsed().as_secs_f32();
                    let changed = engine.tick(now);
                    if let Some(bytes) = engine
                        .new_levels()
                        .and_then(|levels| serde_json::to_vec_pretty(levels).ok())
                    {
                        // Not saved only means doing it again after a restart.
                        let _ = crate::store::atomic_write(&levels, &bytes);
                    }
                    if let Some(snapshot) = changed
                        && let Ok(mut guard) = thread_shared.lock()
                    {
                        *guard = snapshot;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
            })
            .ok();
        Self {
            shared,
            commands,
            join,
        }
    }

    pub fn snapshot(&self) -> ControllersSnapshot {
        self.shared
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn set_profile(&self, profile: ControllerProfile) {
        let _ = self.commands.send(Command::Profile(profile));
    }

    pub fn set_demo(&self, on: bool) {
        let _ = self.commands.send(Command::Demo(on));
    }

    /// Mapped keys and mouse control are only sent while a port runs.
    pub fn set_game_active(&self, active: bool) {
        let _ = self.commands.send(Command::GameActive(active));
    }

    /// Mouse control also works while the launcher itself is in front.
    pub fn set_launcher_front(&self, front: bool) {
        let _ = self.commands.send(Command::LauncherFront(front));
    }

    /// Keeps the input from a port that waits behind the launcher.
    pub fn set_paused(&self, paused: bool) {
        let _ = self.commands.send(Command::Paused(paused));
    }

    /// Stops using a controller (and drops a Switch 2 Bluetooth link if it has one).
    pub fn disconnect(&self, id: &str) {
        let _ = self.commands.send(Command::Disconnect(id.to_owned()));
    }

    /// Claims the next Switch 2 controller in pairing mode for this PC.
    pub fn pair(&self) {
        let _ = self.commands.send(Command::Pair);
    }

    /// Keeps pairing every controller in pairing mode, or stops doing so.
    pub fn set_auto_pair(&self, on: bool) {
        let _ = self.commands.send(Command::AutoPair(on));
    }

    pub fn set_steam_input(&self, on: bool) {
        let _ = self.commands.send(Command::SteamInput(on));
    }

    pub fn set_direct(&self, on: bool) {
        let _ = self.commands.send(Command::Direct(on));
    }

    /// Controllers the running port reads natively.
    pub fn set_native_controllers(&self, kinds: Vec<ControllerKind>) {
        let _ = self.commands.send(Command::NativeControllers(kinds));
    }

    /// Takes how a controller lies on a flat surface as level.
    pub fn set_level(&self, id: &str) {
        let _ = self.commands.send(Command::Level(id.to_owned()));
    }

    /// Lets disconnected controllers connect or be picked up again.
    pub fn reconnect(&self) {
        let _ = self.commands.send(Command::Reconnect);
    }
}

impl Drop for ControllerService {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vl_core::controller::{ControllerKind, Key};

    #[test]
    fn native_controller_names_come_from_the_recipe() {
        let mut recipe = Recipe::default();
        recipe.extra.insert(
            "nativeControllers".to_owned(),
            serde_json::json!(["xbox", "dualshock4", "DualSense", "switch2", 4]),
        );
        assert_eq!(
            native_controllers(&recipe),
            vec![
                ControllerKind::Xbox,
                ControllerKind::Ps4,
                ControllerKind::Ps5
            ]
        );
        assert!(native_controllers(&Recipe::default()).is_empty());
    }

    #[test]
    fn permission_note_is_detected_only_when_present() {
        assert!(!needs_input_permission_fix(
            "Could not take exclusive control"
        ));
        #[cfg(target_os = "linux")]
        assert!(needs_input_permission_fix(linux::PERMISSION_NOTE));
    }

    #[test]
    fn a_second_launcher_waits_for_the_controllers() {
        let root = std::env::temp_dir().join(format!("vl-controller-claim-{}", std::process::id()));
        let (commands, rx) = channel();
        let mut waiting = Vec::new();
        let first = claim(&root, &rx, &mut waiting).flatten();
        assert!(first.is_some());
        commands.send(Command::GameActive(true)).unwrap();
        commands.send(Command::Stop).unwrap();
        assert!(claim(&root, &rx, &mut waiting).is_none(), "taken");
        assert!(matches!(waiting[..], [Command::GameActive(true)]));
        drop(first);
        assert!(claim(&root, &rx, &mut waiting).flatten().is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn steam_input_is_noticed_and_can_be_chosen() {
        let mut settings = Settings::empty();
        let list = |text: &str| Some(text.to_owned());
        assert!(!steam_input_from(&settings, None));
        assert!(!steam_input_from(&settings, list("")));
        assert!(steam_input_from(&settings, list("0x28de/0x1302")));
        settings.set(READER_KEY, serde_json::json!("launcher"));
        assert!(!steam_input_from(&settings, list("0x28de/0x1302")));
        settings.set(READER_KEY, serde_json::json!("steam"));
        assert!(steam_input_from(&settings, None));
    }

    #[test]
    fn an_open_launcher_lets_go_while_a_port_from_steam_runs() {
        let dir = std::env::temp_dir().join(format!("vl-steam-lock-{}", std::process::id()));
        let (mut launcher, mut port) = (SteamLock::new(&dir), SteamLock::new(&dir));
        let mut second = SteamLock::new(&dir);
        assert!(!launcher.check(false));
        assert!(port.check(true) && second.check(true));
        assert!(launcher.check(false));
        drop(port);
        assert!(launcher.check(false), "one is still running");
        drop(second);
        assert!(!launcher.check(false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn service_runs_demo_pad_and_applies_profile_swaps() {
        let root =
            std::env::temp_dir().join(format!("vl-controller-service-{}", std::process::id()));
        let service =
            ControllerService::start(root, ControllerProfile::default_profile(), false, true);
        let mut snapshot = ControllersSnapshot::default();
        for _ in 0..100 {
            snapshot = service.snapshot();
            if snapshot.devices.iter().any(|d| d.id == demo::DEMO_ID) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Real pads attached to the machine are listed beside the simulated one.
        let demo = snapshot
            .devices
            .iter()
            .find(|d| d.id == demo::DEMO_ID)
            .unwrap_or_else(|| panic!("demo pad missing: {snapshot:?}"));
        assert_eq!(demo.kind, ControllerKind::Ps5);

        let mut profile = ControllerProfile::new("Demo keys");
        profile.set_target(
            vl_core::controller::InputId::South,
            vl_core::controller::Target::Key { key: Key::X },
        );
        service.set_profile(profile);
        let mut applied = false;
        for _ in 0..100 {
            snapshot = service.snapshot();
            // The engine updates the active profile on every platform; the virtual device itself
            // only appears where the OS driver (ViGEmBus/uinput) is available.
            if snapshot.active_profile == "Demo keys" && snapshot.active_mappings == 1 {
                applied = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(applied, "profile did not reach the engine: {snapshot:?}");
        assert!(snapshot.devices.iter().any(|d| d.id == demo::DEMO_ID));
        drop(service);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}
