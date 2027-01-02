//! Linux controller backends: evdev input, Switch 2 BLE and uinput virtual output.

use super::ble::Switch2Source;
use super::engine::{PadSource, PairState, PolledPad, VirtualSink};
use super::generic;
use super::pairing::AutoPair;
use super::steam::{self, SteamSource};
use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, Device, EventSummary, EventType, FFEffect,
    FFEffectCode, FFEffectData, FFEffectKind, FFReplay, FFTrigger, InputEvent, KeyCode,
    RelativeAxisCode, UinputAbsSetup,
};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use vl_core::controller::{
    ControllerKind, InputId, Key, MouseMotion, OutputState, PAD_TARGETS, PadState,
};
use vl_core::count_text;

const VIRTUAL_PREFIX: &str = "ViceLauncher Virtual";

/// Engine note shown when the user cannot open any `/dev/input/event*` node.
pub const PERMISSION_NOTE: &str = "No permission to read controllers. Add your user to the input group (or a udev rule), then reconnect the pad.";

const INPUT_RULE_PATH: &str = "/etc/udev/rules.d/60-vicelauncher-input.rules";
/// Only controllers: a rule for every event node would let any program read the keyboard.
/// Steam Controllers are read from their HID node, whose parent is named after maker and product.
const INPUT_RULE: &str = "SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_JOYSTICK}==\"1\", TAG+=\"uaccess\", MODE=\"0660\", GROUP=\"input\"\nSUBSYSTEM==\"hidraw\", KERNELS==\"*:28DE:*\", TAG+=\"uaccess\", MODE=\"0660\", GROUP=\"input\"\nSUBSYSTEM==\"hidraw\", KERNELS==\"*:054C:*\", TAG+=\"uaccess\", MODE=\"0660\", GROUP=\"input\"\n";
const UINPUT_RULE_PATH: &str = "/etc/udev/rules.d/60-vicelauncher-uinput.rules";
const UINPUT_RULE: &str =
    "KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"\n";
const UINPUT_MODULE_PATH: &str = "/etc/modules-load.d/vicelauncher-uinput.conf";

/// True when a kernel key bitmap (`capabilities/key`, highest word first) has any joystick or
/// gamepad button. It can be read without access to the event node itself.
fn has_pad_buttons(capabilities: &str) -> bool {
    const FIRST: usize = 0x120;
    const LAST: usize = 0x13e;
    let words: Vec<u64> = capabilities
        .split_whitespace()
        .rev()
        .map(|word| u64::from_str_radix(word, 16).unwrap_or(0))
        .collect();
    let bits = usize::BITS as usize;
    (FIRST..=LAST).any(|key| {
        words
            .get(key / bits)
            .is_some_and(|word| word >> (key % bits) & 1 == 1)
    })
}

fn is_pad_node(name: &str) -> bool {
    std::fs::read_to_string(format!("/sys/class/input/{name}/device/capabilities/key"))
        .is_ok_and(|text| has_pad_buttons(&text))
}

/// Controllers present on this PC and how many of them can be opened.
fn event_access() -> (usize, usize) {
    let mut nodes = 0usize;
    let mut readable = 0usize;
    if let Ok(entries) = std::fs::read_dir("/dev/input") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("event") && is_pad_node(&name) {
                nodes += 1;
                if std::fs::File::open(entry.path()).is_ok() {
                    readable += 1;
                }
            }
        }
    }
    (nodes, readable)
}

fn permission_blocked(nodes: usize, readable: usize) -> bool {
    nodes > 0 && readable == 0
}

fn usb_console_devices() -> usize {
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            std::fs::read_to_string(entry.path().join("idVendor"))
                .map(|vendor| {
                    matches!(
                        vendor.trim().to_ascii_lowercase().as_str(),
                        "045e" | "054c" | "057e" | "2dc8" | "28de"
                    )
                })
                .unwrap_or(false)
        })
        .count()
}

/// Short Linux input scan summary shown in the empty Input tab.
pub(super) fn input_summary() -> String {
    use std::sync::Mutex;
    use std::time::Instant;
    static CACHE: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    if let Ok(guard) = CACHE.lock()
        && let Some((at, text)) = &*guard
        && at.elapsed() < Duration::from_secs(2)
    {
        return text.clone();
    }
    let (nodes, readable) = event_access();
    let mut text = if nodes == 0 {
        "Linux input: no controller found yet.".to_owned()
    } else if permission_blocked(nodes, readable) {
        format!(
            "Linux input: {} found, permission setup needed.",
            count_text(nodes, "controller")
        )
    } else {
        format!(
            "Linux input: {readable} of {} readable.",
            count_text(nodes, "controller")
        )
    };
    let usb = usb_console_devices();
    if usb > 0 {
        text.push_str(&format!(
            " {} present.",
            count_text(usb, "console USB device")
        ));
    }
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((Instant::now(), text.clone()));
    }
    text
}

/// One pkexec step that makes input/uinput readable/writable now and installs the
/// kernel modules, udev rules and Bluetooth service state controllers need on Linux.
fn setup_script() -> String {
    format!(
        "export PATH=/usr/sbin:/usr/bin:/sbin:/bin; \
         user=$(id -nu \"${{PKEXEC_UID:-${{SUDO_UID:-$(id -u)}}}}\"); \
         if [ -n \"$user\" ] && [ \"$user\" != root ]; then groupadd -f input 2>/dev/null; usermod -aG input \"$user\" >/dev/null 2>&1 || gpasswd -a \"$user\" input >/dev/null 2>&1; fi; \
         modprobe uinput 2>/dev/null; \
         modprobe xpad 2>/dev/null; \
         modprobe hid_microsoft 2>/dev/null; \
         modprobe xpadneo 2>/dev/null; \
         modprobe xone 2>/dev/null; \
         printf 'uinput\\n' > {UINPUT_MODULE_PATH}; \
         printf '%s' '{UINPUT_RULE}' > {UINPUT_RULE_PATH}; \
         printf '%s' '{INPUT_RULE}' > {INPUT_RULE_PATH}; \
         systemctl start bluetooth >/dev/null 2>&1; \
         rfkill unblock bluetooth >/dev/null 2>&1; \
         udevadm control --reload-rules; \
         udevadm trigger --name-match=uinput >/dev/null 2>&1; \
         udevadm trigger --subsystem-match=input >/dev/null 2>&1; \
         udevadm trigger --subsystem-match=hidraw >/dev/null 2>&1; \
         udevadm settle; \
         if [ -n \"$user\" ] && [ \"$user\" != root ]; then \
         chown \"$user\" /dev/uinput 2>/dev/null; \
         for node in /dev/input/event*; do \
         udevadm info -q property -n \"$node\" 2>/dev/null | grep -q '^ID_INPUT_JOYSTICK=1' && chown \"$user\" \"$node\" 2>/dev/null; \
         done; \
         for node in /dev/hidraw*; do \
         udevadm info -q path -n \"$node\" 2>/dev/null | grep -Eq ':(28DE|054C):' && chown \"$user\" \"$node\" 2>/dev/null; \
         done; fi; true"
    )
}

/// What to type when the administrator prompt cannot be shown. The script goes to a file, since
/// its quotes would not survive being pasted into another command.
fn manual_command(script: &str) -> String {
    let path = vl_platform::app_local_root().join("controller-setup.sh");
    let written = path
        .parent()
        .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
        && std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).is_ok();
    if written {
        format!("Run this in a terminal:\nsudo sh '{}'", path.display())
    } else {
        "Install polkit, then try again.".to_owned()
    }
}

fn run_setup(
    progress: &crate::progress::Reporter,
    prompt: &str,
    failure: &str,
) -> Result<(), String> {
    let script = setup_script();
    progress.progress(None, prompt.to_owned());
    let status = std::process::Command::new("pkexec")
        .args(["/bin/sh", "-c", &script])
        .status()
        .map_err(|error| {
            format!(
                "pkexec is not available ({error}). {}",
                manual_command(&script)
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{failure}. {}", manual_command(&script)))
    }
}

/// Adds the invoking user to the `input` group and installs a udev rule that grants the
/// active seat user access to event devices immediately.
pub fn fix_permissions(progress: &crate::progress::Reporter) -> Result<String, String> {
    run_setup(
        progress,
        "Fixing controller permissions. Approve the administrator prompt…",
        "The permission fix was cancelled or failed",
    )?;
    Ok("Controller drivers ready. Permissions fixed. Reconnect the pad if it does not appear right away.".to_owned())
}

/// Installs uinput, input permissions, common controller modules and udev rules in one step.
pub(super) fn enable_uinput(progress: &crate::progress::Reporter) -> Result<String, String> {
    if super::drivers::installed("uinput") {
        return Ok("uinput is already ready.".to_owned());
    }
    run_setup(
        progress,
        "Enabling controller drivers. Approve the administrator prompt…",
        "The controller driver setup was cancelled or failed",
    )?;
    if super::drivers::installed("uinput") {
        Ok("Controller drivers ready: uinput enabled and input permissions fixed.".to_owned())
    } else {
        Err(
            "The udev rules were written but /dev/uinput is not writable yet. Log out and back in, or run: udevadm trigger && udevadm settle"
                .to_owned(),
        )
    }
}

pub(super) fn setup_needed() -> bool {
    let (nodes, readable) = event_access();
    !super::drivers::installed("uinput") || permission_blocked(nodes, readable) || steam::locked()
}

pub(super) fn auto_setup(progress: &crate::progress::Reporter) -> Result<String, String> {
    if !setup_needed() {
        return Ok(String::new());
    }
    run_setup(
        progress,
        "Setting up controller drivers. Approve the administrator prompt…",
        "Controller setup was cancelled or failed",
    )?;
    Ok(
        "Controller drivers ready: uinput, input permissions and Bluetooth checks finished."
            .to_owned(),
    )
}

pub fn backends(_local_root: &Path) -> (Box<dyn PadSource>, Box<dyn VirtualSink>) {
    (Box::new(LinuxSource::new()), Box::new(LinuxSink::new()))
}

struct PhysicalPad {
    path: PathBuf,
    device: Device,
    motion: Option<MotionSensors>,
    /// The vibration it plays, which ends when this is dropped.
    buzz: Option<FFEffect>,
    kind: ControllerKind,
    name: String,
    state: PadState,
    /// Raw axis range keyed by evdev axis code: (min, max).
    ranges: HashMap<u16, (i32, i32)>,
    grabbed: bool,
    xbox_layout: bool,
    /// What each button code is, where people found out for this controller.
    layout: HashMap<u16, InputId>,
    /// The right stick is on Z although there is an RX: those are triggers.
    known_on_z: bool,
    connection: &'static str,
}

impl PhysicalPad {
    fn has_axis(&self, axis: AbsoluteAxisCode) -> bool {
        self.ranges.contains_key(&axis.0)
    }

    /// Xbox pads over Bluetooth (and many DirectInput pads) put the right stick on Z/RZ.
    fn stick_on_z(&self) -> bool {
        self.known_on_z
            || !self.has_axis(AbsoluteAxisCode::ABS_RX)
                && self.has_axis(AbsoluteAxisCode::ABS_Z)
                && self.has_axis(AbsoluteAxisCode::ABS_RZ)
    }

    fn analog_triggers(&self) -> bool {
        self.has_axis(AbsoluteAxisCode::ABS_BRAKE)
            || (self.has_axis(AbsoluteAxisCode::ABS_Z) && !self.stick_on_z())
    }

    /// The kernel's Xbox drivers use BTN_X/BTN_Y, whose codes are BTN_NORTH/BTN_WEST, for the
    /// left and top buttons. PlayStation and Nintendo drivers go by position.
    fn layout_input(&self, input: InputId) -> InputId {
        match input {
            InputId::North if self.xbox_layout => InputId::West,
            InputId::West if self.xbox_layout => InputId::North,
            _ => input,
        }
    }
}

/// The motion sensors of a PlayStation controller, which Linux lists as a device of their own.
struct MotionSensors {
    device: Device,
    /// Steps for each degree a second, by axis.
    scale: [f32; 3],
    /// Steps for each g, by axis.
    pull: [f32; 3],
}

use super::tilt::GYRO_STEPS;

fn motion_of(vendor: u16, serial: Option<&str>) -> Option<MotionSensors> {
    if vendor != 0x054C {
        return None;
    }
    evdev::enumerate().find_map(|(_, device)| {
        let ours = device.input_id().vendor() == vendor
            && device
                .name()
                .is_some_and(|name| name.contains("Motion Sensors"))
            && device.unique_name() == serial;
        if !ours || device.set_nonblocking(true).is_err() {
            return None;
        }
        let mut scale = [1024.0; 3];
        let mut pull = [8192.0; 3];
        if let Ok(axes) = device.get_absinfo() {
            for (axis, info) in axes {
                let steps = match axis {
                    AbsoluteAxisCode::ABS_RX => &mut scale[0],
                    AbsoluteAxisCode::ABS_RY => &mut scale[1],
                    AbsoluteAxisCode::ABS_RZ => &mut scale[2],
                    AbsoluteAxisCode::ABS_X => &mut pull[0],
                    AbsoluteAxisCode::ABS_Y => &mut pull[1],
                    AbsoluteAxisCode::ABS_Z => &mut pull[2],
                    _ => continue,
                };
                if info.resolution() > 0 {
                    *steps = info.resolution() as f32;
                }
            }
        }
        Some(MotionSensors {
            device,
            scale,
            pull,
        })
    })
}

/// Reads how fast the controller turns. False once the sensors are gone.
fn poll_motion(motion: &mut MotionSensors, state: &mut PadState) -> bool {
    let events = match motion.device.fetch_events() {
        Ok(events) => events,
        Err(error) => {
            return matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            );
        }
    };
    for event in events {
        if let EventSummary::AbsoluteAxis(_, code, value) = event.destructure() {
            let value = value as f32;
            let turned = |axis: usize| value / motion.scale[axis] * GYRO_STEPS;
            match code {
                AbsoluteAxisCode::ABS_RX => state.gyro_x = turned(0),
                AbsoluteAxisCode::ABS_RY => state.gyro_y = turned(1),
                AbsoluteAxisCode::ABS_RZ => state.gyro_z = turned(2),
                AbsoluteAxisCode::ABS_X => state.accel[0] = value / motion.pull[0],
                AbsoluteAxisCode::ABS_Y => state.accel[1] = value / motion.pull[1],
                AbsoluteAxisCode::ABS_Z => state.accel[2] = value / motion.pull[2],
                _ => {}
            }
        }
    }
    true
}

/// The makers of the controllers the virtual pad stands in for. `None` while there is no virtual
/// pad.
static REPLACED: std::sync::Mutex<Option<Vec<u16>>> = std::sync::Mutex::new(None);

fn set_replaced(vendors: Option<Vec<u16>>) {
    if let Ok(mut guard) = REPLACED.lock() {
        *guard = vendors;
    }
}

const SKIPPED: &str = "SDL_GAMECONTROLLER_IGNORE_DEVICES";

/// What a port has to be told to only see the virtual pad.
pub(super) fn port_env() -> Vec<(&'static str, String)> {
    // The virtual pad is made as soon as a launch begins, which takes a moment.
    let begun = Instant::now();
    loop {
        let vendors = REPLACED.lock().ok().and_then(|vendors| vendors.clone());
        if let Some(vendors) = vendors {
            return env_for(&vendors);
        }
        if begun.elapsed() > Duration::from_millis(300) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // One may still join later, and Steam's own list would hide it.
    std::env::var(SKIPPED)
        .map(|list| vec![(SKIPPED, without_ours(&list))])
        .unwrap_or_default()
}

fn without_ours(list: &str) -> String {
    let ours = format!("0x{:04x}/0x{:04x}", XBOX_360.0, XBOX_360.1);
    list.split(',')
        .filter(|entry| !entry.trim().eq_ignore_ascii_case(&ours))
        .collect::<Vec<_>>()
        .join(",")
}

/// Names the one controller to use. A list of the ones to skip does not work: under Proton any
/// such list hides the virtual pad as well, and Steam starts its programs with one.
/// shortcut: a real wired Xbox 360 controller has the same numbers and still shows, change this
/// when somebody remaps one of those.
fn env_for(vendors: &[u16]) -> Vec<(&'static str, String)> {
    let (vendor, product, _) = XBOX_360;
    let mut env = vec![(
        "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT",
        format!("0x{vendor:04x}/0x{product:04x}"),
    )];
    // Proton otherwise reads PlayStation controllers past SDL, where nothing hides them.
    if vendors.contains(&0x054C) {
        env.push(("PROTON_PREFER_SDL", "1".to_owned()));
    }
    env
}

/// The controller Steam Input makes for the programs it starts.
const STEAM_PAD: (u16, u16) = (0x28DE, 0x11FF);

/// Does slow work on a thread of its own, one job at a time.
struct Background<Job, Answer> {
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    busy: bool,
}

impl<Job: Send + 'static, Answer: Send + 'static> Background<Job, Answer> {
    fn start(name: &str, mut work: impl FnMut(Job) -> Answer + Send + 'static) -> Self {
        let (jobs, todo) = channel();
        let (done, answers) = channel();
        // It ends by itself once `jobs` is dropped.
        let _ = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while let Ok(job) = todo.recv() {
                    if done.send(work(job)).is_err() {
                        break;
                    }
                }
            });
        Self {
            jobs,
            answers,
            busy: false,
        }
    }

    fn ask(&mut self, job: Job) {
        self.busy = self.jobs.send(job).is_ok();
    }

    /// The answer if it is there already; never waits for it.
    fn answer(&mut self) -> Option<Answer> {
        let answer = self.answers.try_recv().ok()?;
        self.busy = false;
        Some(answer)
    }
}

struct Search {
    /// Counts up when what to look for changes, so an answer from before that is not used.
    round: u32,
    /// Nodes that are in use already or were disconnected by the user.
    skip: HashSet<PathBuf>,
    steam_input: bool,
}

struct FoundPad {
    path: PathBuf,
    device: Device,
    kind: ControllerKind,
    motion: Option<MotionSensors>,
}

struct Found {
    round: u32,
    pads: Vec<FoundPad>,
    event_nodes: usize,
    readable_events: usize,
    steam_locked: bool,
}

/// Opens every input device to find the controllers. Closing one again takes the kernel several
/// milliseconds, so with a few dozen devices this can take half a second.
fn search(job: Search) -> Found {
    let (event_nodes, readable_events) = event_access();
    let pads = evdev::enumerate()
        .filter(|(path, _)| !job.skip.contains(path))
        .filter_map(|(path, device)| {
            let name = device.name().unwrap_or("");
            let id = device.input_id();
            if name.starts_with(VIRTUAL_PREFIX)
                || job.steam_input && (id.vendor(), id.product()) != STEAM_PAD
            {
                return None;
            }
            let kind = classify(&device, name)?;
            device.set_nonblocking(true).ok()?;
            let motion = motion_of(id.vendor(), device.unique_name());
            Some(FoundPad {
                path,
                device,
                kind,
                motion,
            })
        })
        .collect();
    Found {
        round: job.round,
        pads,
        event_nodes,
        readable_events,
        steam_locked: !job.steam_input && steam::locked(),
    }
}

struct LinuxSource {
    pads: Vec<PhysicalPad>,
    ignored: HashSet<String>,
    /// Not on the polling thread: button presses would wait until the search is over.
    search: Background<Search, Found>,
    round: u32,
    /// The search of this round is done, so `pads` is complete.
    searched: bool,
    last_scan: Option<Instant>,
    last_grab_try: Option<Instant>,
    capture: bool,
    note: String,
    ble: Switch2Source,
    /// None while Steam handles its own controllers.
    steam: Option<SteamSource>,
    steam_input: bool,
    radio: AutoPair,
}

impl LinuxSource {
    fn new() -> Self {
        let radio = AutoPair::start();
        Self {
            pads: Vec::new(),
            ignored: HashSet::new(),
            search: Background::start("vl-controller-search", search),
            round: 0,
            searched: false,
            last_scan: None,
            last_grab_try: None,
            capture: false,
            note: String::new(),
            ble: Switch2Source::start(radio.link.clone()),
            steam: None,
            steam_input: false,
            radio,
        }
    }

    /// Looks again right away, and leaves out what a running search finds.
    fn search_anew(&mut self) {
        self.round = self.round.wrapping_add(1);
        self.searched = false;
        self.last_scan = None;
    }

    fn scan(&mut self, now: Instant) {
        if let Some(found) = self.search.answer()
            && found.round == self.round
        {
            self.searched = true;
            self.add_found(found);
        }
        if self.search.busy
            || self
                .last_scan
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(1500))
        {
            return;
        }
        self.last_scan = Some(now);
        let in_use = self.pads.iter().map(|pad| pad.path.clone());
        let ignored = self.ignored.iter();
        let ignored = ignored.filter_map(|id| id.strip_prefix("evdev:").map(PathBuf::from));
        self.search.ask(Search {
            round: self.round,
            skip: in_use.chain(ignored).collect(),
            steam_input: self.steam_input,
        });
    }

    fn add_found(&mut self, found: Found) {
        let mut result_note = String::new();
        let mut found_any = self.pads.len();
        for pad in found.pads {
            let FoundPad {
                path,
                mut device,
                kind,
                motion,
            } = pad;
            let name = device.name().unwrap_or("").to_owned();
            let mut ranges = HashMap::new();
            if let Ok(absinfo) = device.get_absinfo() {
                for (axis, info) in absinfo {
                    ranges.insert(axis.0, (info.minimum(), info.maximum()));
                }
            }
            let grabbed = self.capture && device.grab().is_ok();
            found_any += 1;
            let id = device.input_id();
            let connection = match id.bus_type() {
                evdev::BusType::BUS_USB => "USB",
                evdev::BusType::BUS_BLUETOOTH => "Bluetooth",
                _ => "USB / Bluetooth",
            };
            let xbox_layout =
                kind.is_steam() || matches!(kind, ControllerKind::Xbox | ControllerKind::Generic);
            self.pads.push(PhysicalPad {
                xbox_layout,
                known_on_z: kind == ControllerKind::Generic && known_on_z(&id, &ranges),
                layout: if kind == ControllerKind::Generic {
                    button_layout(&device)
                } else {
                    HashMap::new()
                },
                connection,
                path: path.clone(),
                kind,
                name: match (id.vendor(), id.product()) {
                    (0x057E, 0x2006) => "Joy-Con (Left)",
                    (0x057E, 0x2007) => "Joy-Con (Right)",
                    (0x057E, 0x2009) => "Switch Pro Controller",
                    _ if kind == ControllerKind::Generic && !name.trim().is_empty() => name.trim(),
                    _ => kind.display_name(),
                }
                .to_owned(),
                state: PadState::default(),
                buzz: None,
                motion,
                ranges,
                grabbed,
                device,
            });
        }
        if found.steam_locked
            || found_any == 0 && permission_blocked(found.event_nodes, found.readable_events)
        {
            result_note = PERMISSION_NOTE.to_owned();
        }
        self.note = result_note;
    }

    fn poll_pad(pad: &mut PhysicalPad) -> bool {
        let summaries: Vec<EventSummary> = match pad.device.fetch_events() {
            Ok(events) => events.map(InputEvent::destructure).collect(),
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    || error.kind() == io::ErrorKind::Interrupted
                    || error.raw_os_error() == Some(libc::EAGAIN) =>
            {
                return true;
            }
            // Unplugged or otherwise dead device: drop it so its state stops being emitted.
            Err(_) => return false,
        };
        for summary in summaries {
            match summary {
                EventSummary::Key(_, code, value) => {
                    let input = if pad.layout.is_empty() {
                        map_key(code).map(|input| pad.layout_input(input))
                    } else {
                        pad.layout.get(&code.0).copied()
                    };
                    match input {
                        // Pads with analog triggers report both; the axis has the travel.
                        Some(InputId::L2 | InputId::R2) if pad.analog_triggers() => {}
                        Some(input @ (InputId::L2 | InputId::R2)) => {
                            pad.state
                                .set_trigger(input, if value != 0 { 1.0 } else { 0.0 });
                        }
                        Some(input) => pad.state.set_down(input, value != 0),
                        None => {}
                    }
                }
                EventSummary::AbsoluteAxis(_, code, value) => {
                    handle_axis(pad, code, value);
                }
                _ => {}
            }
        }
        true
    }
}

fn classify(device: &Device, name: &str) -> Option<ControllerKind> {
    let id = device.input_id();
    let lower = name.to_ascii_lowercase();
    let keys = device.supported_keys();
    let has_buttons = keys.is_some_and(|keys| {
        [
            KeyCode::BTN_SOUTH,
            KeyCode::BTN_EAST,
            KeyCode::BTN_NORTH,
            KeyCode::BTN_WEST,
            KeyCode::BTN_TL,
            KeyCode::BTN_TR,
            KeyCode::BTN_TL2,
            KeyCode::BTN_TR2,
            KeyCode::BTN_TRIGGER,
            KeyCode::BTN_START,
            KeyCode::BTN_SELECT,
            KeyCode::BTN_MODE,
            KeyCode::BTN_THUMBL,
            KeyCode::BTN_THUMBR,
        ]
        .into_iter()
        .any(|key| keys.contains(key))
    });
    // A pad's touchpad, motion sensors and headset are devices of their own with the same name.
    if !has_buttons {
        return None;
    }
    // Where its HID node cannot be read, the kernel may still list a Steam Controller here.
    if let Some(kind) = steam::kind_of(id.vendor(), id.product()) {
        return Some(kind);
    }
    let known = match (id.vendor(), id.product()) {
        (0x054C, 0x0CE6) | (0x054C, 0x0DF2) => ControllerKind::Ps5,
        (0x054C, 0x05C4 | 0x09CC | 0x0BA0) => ControllerKind::Ps4,
        (0x057E, 0x2067 | 0x2006) => ControllerKind::Switch2JoyConLeft,
        (0x057E, 0x2066 | 0x2007) => ControllerKind::Switch2JoyConRight,
        // Older Nintendo controllers have the same buttons in the same places.
        (0x057E, _) => ControllerKind::Switch2Pro,
        _ if lower.contains("dualsense") => ControllerKind::Ps5,
        _ if lower.contains("xbox") || lower.contains("x-box") => ControllerKind::Xbox,
        _ if lower.contains("pro controller 2") => ControllerKind::Switch2Pro,
        _ if id.vendor() == 0x045E => ControllerKind::Xbox,
        _ if id.vendor() == 0x054C => ControllerKind::Ps5,
        _ => ControllerKind::Generic,
    };
    Some(known)
}

/// The buttons of a controller of another maker, by their codes. Empty when its driver already
/// names them the usual way.
fn button_layout(device: &Device) -> HashMap<u16, InputId> {
    let id = device.input_id();
    let known = generic::layout_of('L', id.vendor(), id.product(), id.version());
    let Some(keys) = device.supported_keys() else {
        return HashMap::new();
    };
    if known.is_none() && keys.contains(KeyCode::BTN_SOUTH) {
        return HashMap::new();
    }
    let codes: Vec<u16> = keys.iter().map(|key| key.0).collect();
    layout_by_code(&codes, known)
}

fn known_on_z(id: &evdev::InputId, ranges: &HashMap<u16, (i32, i32)>) -> bool {
    let number = generic::layout_of('L', id.vendor(), id.product(), id.version())
        .and_then(|layout| {
            layout
                .split(',')
                .find_map(|part| part.strip_prefix("rightx:a"))
        })
        .and_then(|number| number.parse::<usize>().ok());
    let mut axes: Vec<u16> = ranges.keys().copied().collect();
    axes.sort_unstable();
    number.and_then(|number| axes.get(number)) == Some(&AbsoluteAxisCode::ABS_Z.0)
}

/// SDL counts the codes from the first joystick button on, then the ones before it.
fn layout_by_code(codes: &[u16], known: Option<&str>) -> HashMap<u16, InputId> {
    let first = KeyCode::BTN_TRIGGER.0;
    let mut codes = codes.to_vec();
    codes.sort_by_key(|code| match *code {
        code if code >= first => (0, code),
        code if code >= KeyCode::BTN_0.0 => (1, code),
        code => (2, code),
    });
    generic::buttons(known)
        .into_iter()
        .filter_map(|(number, input)| Some((*codes.get(number)?, input)))
        .collect()
}

fn map_key(code: KeyCode) -> Option<InputId> {
    use InputId::*;
    let mapped = match code {
        KeyCode::BTN_SOUTH => South,
        KeyCode::BTN_EAST => East,
        KeyCode::BTN_NORTH => North,
        KeyCode::BTN_WEST => West,
        KeyCode::BTN_DPAD_UP => DpadUp,
        KeyCode::BTN_DPAD_DOWN => DpadDown,
        KeyCode::BTN_DPAD_LEFT => DpadLeft,
        KeyCode::BTN_DPAD_RIGHT => DpadRight,
        KeyCode::BTN_TL => L1,
        KeyCode::BTN_TR => R1,
        KeyCode::BTN_TL2 => L2,
        KeyCode::BTN_TR2 => R2,
        KeyCode::BTN_SELECT => Back,
        KeyCode::BTN_START => Start,
        KeyCode::BTN_MODE => Guide,
        KeyCode::BTN_THUMBL => L3,
        KeyCode::BTN_THUMBR => R3,
        KeyCode::BTN_TRIGGER_HAPPY1 => GL,
        KeyCode::BTN_TRIGGER_HAPPY2 => GR,
        KeyCode::BTN_TRIGGER_HAPPY3 => C,
        KeyCode::BTN_TRIGGER_HAPPY4 => SlLeft,
        KeyCode::BTN_TRIGGER_HAPPY5 => SrLeft,
        KeyCode::BTN_TRIGGER_HAPPY6 => SlRight,
        KeyCode::BTN_TRIGGER_HAPPY7 => SrRight,
        KeyCode::KEY_MICMUTE => Mute,
        _ => return None,
    };
    Some(mapped)
}

fn axis_range(pad: &PhysicalPad, axis: AbsoluteAxisCode, default: (i32, i32)) -> (i32, i32) {
    pad.ranges.get(&axis.0).copied().unwrap_or(default)
}

fn normalize_stick(raw: i32, (min, max): (i32, i32), invert: bool) -> f32 {
    if max <= min {
        return 0.0;
    }
    let center = (min + max) as f32 / 2.0;
    let half = (max - min) as f32 / 2.0;
    let value = ((raw as f32 - center) / half).clamp(-1.0, 1.0);
    let value = if invert { -value } else { value };
    if value.abs() < 0.08 {
        0.0
    } else {
        value.signum() * ((value.abs() - 0.08) / 0.92).min(1.0)
    }
}

fn normalize_trigger(raw: i32, (min, max): (i32, i32)) -> f32 {
    if max <= min {
        return 0.0;
    }
    ((raw - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
}

fn handle_axis(pad: &mut PhysicalPad, code: AbsoluteAxisCode, value: i32) {
    match code {
        AbsoluteAxisCode::ABS_X => {
            let range = axis_range(pad, code, (-32768, 32767));
            pad.state.left_x = normalize_stick(value, range, false);
        }
        AbsoluteAxisCode::ABS_Y => {
            let range = axis_range(pad, code, (-32768, 32767));
            pad.state.left_y = normalize_stick(value, range, true);
        }
        AbsoluteAxisCode::ABS_RX if !pad.known_on_z => {
            let range = axis_range(pad, code, (-32768, 32767));
            pad.state.right_x = normalize_stick(value, range, false);
        }
        AbsoluteAxisCode::ABS_RY if !pad.known_on_z => {
            let range = axis_range(pad, code, (-32768, 32767));
            pad.state.right_y = normalize_stick(value, range, true);
        }
        AbsoluteAxisCode::ABS_Z if pad.stick_on_z() => {
            let range = axis_range(pad, code, (0, 65535));
            pad.state.right_x = normalize_stick(value, range, false);
        }
        AbsoluteAxisCode::ABS_RZ if pad.stick_on_z() => {
            let range = axis_range(pad, code, (0, 65535));
            pad.state.right_y = normalize_stick(value, range, true);
        }
        AbsoluteAxisCode::ABS_BRAKE => {
            let range = axis_range(pad, code, (0, 1023));
            pad.state
                .set_trigger(InputId::L2, normalize_trigger(value, range));
        }
        AbsoluteAxisCode::ABS_GAS => {
            let range = axis_range(pad, code, (0, 1023));
            pad.state
                .set_trigger(InputId::R2, normalize_trigger(value, range));
        }
        AbsoluteAxisCode::ABS_Z => {
            let range = axis_range(pad, code, (0, 255));
            pad.state
                .set_trigger(InputId::L2, normalize_trigger(value, range));
        }
        AbsoluteAxisCode::ABS_RZ => {
            let range = axis_range(pad, code, (0, 255));
            pad.state
                .set_trigger(InputId::R2, normalize_trigger(value, range));
        }
        AbsoluteAxisCode::ABS_HAT0X => {
            pad.state.set_down(InputId::DpadLeft, value < 0);
            pad.state.set_down(InputId::DpadRight, value > 0);
        }
        AbsoluteAxisCode::ABS_HAT0Y => {
            pad.state.set_down(InputId::DpadUp, value < 0);
            pad.state.set_down(InputId::DpadDown, value > 0);
        }
        _ => {}
    }
}

impl PadSource for LinuxSource {
    fn poll(&mut self) -> Vec<PolledPad> {
        let now = Instant::now();
        if !self.steam_input {
            self.steam.get_or_insert_with(SteamSource::start);
        }
        self.scan(now);
        let mut alive = Vec::with_capacity(self.pads.len());
        for mut pad in self.pads.drain(..) {
            if Self::poll_pad(&mut pad) {
                if let Some(motion) = pad.motion.as_mut()
                    && !poll_motion(motion, &mut pad.state)
                {
                    pad.motion = None;
                }
                alive.push(pad);
            }
        }
        self.pads = alive;
        if self.capture && !self.pads.is_empty() {
            let any_ungrabbed = self.pads.iter().any(|pad| !pad.grabbed);
            if any_ungrabbed
                && self
                    .last_grab_try
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
            {
                self.last_grab_try = Some(now);
                for pad in &mut self.pads {
                    if !pad.grabbed && pad.device.grab().is_ok() {
                        pad.grabbed = true;
                    }
                }
            }
            if self.pads.iter().any(|pad| !pad.grabbed) {
                self.note = "Could not take exclusive control of the controller. Close apps like Steam Input that grabbed it, then reconnect.".to_owned();
            } else if !self.pads.is_empty() {
                self.note.clear();
            }
        }
        if self.capture && self.searched {
            let vendors = self.pads.iter().map(|pad| pad.device.input_id().vendor());
            set_replaced(Some(vendors.collect()));
        }
        let mut pads: Vec<PolledPad> = self
            .pads
            .iter()
            .map(|pad| PolledPad {
                id: format!("evdev:{}", pad.path.display()),
                kind: pad.kind,
                name: pad.name.clone(),
                connection: pad.connection.to_owned(),
                state: pad.state.clone(),
                requires_virtual: false,
            })
            .collect();
        pads.extend(self.ble.poll());
        let steam: Vec<PolledPad> = self.steam.iter().flat_map(SteamSource::poll).collect();
        if !steam.is_empty() {
            pads.retain(|pad| !pad.kind.is_steam());
            pads.extend(steam);
        }
        pads.retain(|pad| !self.ignored.contains(&pad.id));
        pads
    }

    fn light(&mut self, id: &str, player: usize) {
        self.ble.light(id, player);
    }

    fn buzz(&mut self, id: &str, on: bool) {
        // Tests must not touch a controller somebody is holding.
        if cfg!(test) {
            return;
        }
        if on {
            self.ble.click(id);
        }
        if let Some(steam) = &self.steam {
            steam.buzz(id, on);
        }
        let Some(pad) = self
            .pads
            .iter_mut()
            .find(|pad| format!("evdev:{}", pad.path.display()) == id)
        else {
            return;
        };
        pad.buzz = None;
        let rumbles = pad
            .device
            .supported_ff()
            .is_some_and(|kinds| kinds.contains(FFEffectCode::FF_RUMBLE));
        if on && rumbles {
            let effect = FFEffectData {
                direction: 0,
                trigger: FFTrigger::default(),
                replay: FFReplay {
                    length: 200,
                    delay: 0,
                },
                kind: FFEffectKind::Rumble {
                    strong_magnitude: 0x8000,
                    weak_magnitude: 0x8000,
                },
            };
            if let Ok(mut effect) = pad.device.upload_ff_effect(effect)
                && effect.play(1).is_ok()
            {
                pad.buzz = Some(effect);
            }
        }
    }

    fn disconnect(&mut self, id: &str) {
        self.ignored.insert(id.to_owned());
        self.search_anew();
        if id.starts_with("switch2:") {
            self.ble.disconnect(id);
        }
        if let Some(steam) = &self.steam {
            steam.disconnect(id);
        }
        let mut kept = Vec::with_capacity(self.pads.len());
        for mut pad in self.pads.drain(..) {
            if format!("evdev:{}", pad.path.display()) == id {
                if pad.grabbed {
                    let _ = pad.device.ungrab();
                }
            } else {
                kept.push(pad);
            }
        }
        self.pads = kept;
    }

    fn pair(&mut self) {
        self.ble.pair();
    }

    fn set_auto_pair(&mut self, on: bool) {
        self.radio.set_enabled(on);
    }

    fn pause_pairing(&mut self, on: bool) {
        self.radio.set_paused(on);
    }

    fn pairing(&self) -> PairState {
        self.radio.state(self.ble.pairing())
    }

    fn reconnect(&mut self) {
        self.ignored.clear();
        self.search_anew();
        self.ble.reconnect();
        if let Some(steam) = &self.steam {
            steam.reconnect();
        }
    }

    fn set_steam_input(&mut self, on: bool) {
        self.steam_input = on;
        if on {
            // Letting go of them first puts Steam Controllers back the way Steam expects them.
            self.steam = None;
        }
        // Closing a device also gives it back to everybody else.
        self.pads.clear();
        self.search_anew();
    }

    fn note(&self) -> String {
        let ble_note = self
            .ble
            .note()
            .or_else(|| self.radio.note())
            .unwrap_or_default();
        match (self.note.trim(), ble_note.trim()) {
            ("", "") => String::new(),
            (a, "") | ("", a) => a.to_owned(),
            (a, b) => format!("{a} · {b}"),
        }
    }

    fn set_capture(&mut self, capture: bool) {
        if self.capture == capture {
            return;
        }
        self.capture = capture;
        if !capture {
            self.note.clear();
            set_replaced(None);
        }
        for pad in &mut self.pads {
            if capture {
                if !pad.grabbed && pad.device.grab().is_ok() {
                    pad.grabbed = true;
                }
            } else if pad.grabbed {
                let _ = pad.device.ungrab();
                pad.grabbed = false;
            }
        }
    }
}

// ---------------------------------------------------------------- virtual output

fn output_key(button: InputId) -> Option<KeyCode> {
    use InputId::*;
    let code = match button {
        South => KeyCode::BTN_SOUTH,
        East => KeyCode::BTN_EAST,
        // The Xbox names BTN_Y and BTN_X, whose codes are BTN_WEST and BTN_NORTH.
        North => KeyCode::BTN_WEST,
        West => KeyCode::BTN_NORTH,
        // The d-pad and the triggers are axes, as on a real Xbox 360 controller.
        L1 => KeyCode::BTN_TL,
        R1 => KeyCode::BTN_TR,
        L3 => KeyCode::BTN_THUMBL,
        R3 => KeyCode::BTN_THUMBR,
        Back => KeyCode::BTN_SELECT,
        Start => KeyCode::BTN_START,
        Guide => KeyCode::BTN_MODE,
        _ => return None,
    };
    Some(code)
}

fn key_evdev_code(key: Key) -> u16 {
    use Key::*;
    match key {
        A => 30,
        B => 48,
        C => 46,
        D => 32,
        E => 18,
        F => 33,
        G => 34,
        H => 35,
        I => 23,
        J => 36,
        K => 37,
        L => 38,
        M => 50,
        N => 49,
        O => 24,
        P => 25,
        Q => 16,
        R => 19,
        S => 31,
        T => 20,
        U => 22,
        V => 47,
        W => 17,
        X => 45,
        Y => 21,
        Z => 44,
        Digit1 => 2,
        Digit2 => 3,
        Digit3 => 4,
        Digit4 => 5,
        Digit5 => 6,
        Digit6 => 7,
        Digit7 => 8,
        Digit8 => 9,
        Digit9 => 10,
        Digit0 => 11,
        F1 => 59,
        F2 => 60,
        F3 => 61,
        F4 => 62,
        F5 => 63,
        F6 => 64,
        F7 => 65,
        F8 => 66,
        F9 => 67,
        F10 => 68,
        F11 => 87,
        F12 => 88,
        Space => 57,
        Enter => 28,
        Escape => 1,
        Tab => 15,
        Backspace => 14,
        Shift => 42,
        Ctrl => 29,
        Alt => 56,
        Up => 103,
        Down => 108,
        Left => 105,
        Right => 106,
        Home => 102,
        End => 107,
        PageUp => 104,
        PageDown => 109,
        Insert => 110,
        Delete => 111,
    }
}

/// The wired Xbox 360 controller. SDL, Steam and Proton know it by these numbers and take its
/// buttons in the order the kernel driver lists them, so the pad below has exactly those.
const XBOX_360: (u16, u16, u16) = (0x045E, 0x028E, 0x0114);

fn build_virtual_pad(slot: usize) -> io::Result<(VirtualDevice, PadEmitter)> {
    let mut keys = AttributeSet::<KeyCode>::new();
    for button in PAD_TARGETS {
        if let Some(code) = output_key(button) {
            keys.insert(code);
        }
    }
    let stick = AbsInfo::new(0, -32768, 32767, 16, 128, 0);
    let trigger = AbsInfo::new(0, 0, 255, 0, 0, 0);
    let name = format!("{VIRTUAL_PREFIX} Pad {}", slot + 1);
    let (vendor, product, version) = XBOX_360;
    let mut builder = VirtualDevice::builder()?
        .name(&name)
        .input_id(evdev::InputId::new(
            evdev::BusType::BUS_USB,
            vendor,
            product,
            version,
        ))
        .with_keys(&keys)?;
    for axis in [
        AbsoluteAxisCode::ABS_X,
        AbsoluteAxisCode::ABS_Y,
        AbsoluteAxisCode::ABS_RX,
        AbsoluteAxisCode::ABS_RY,
    ] {
        builder = builder.with_absolute_axis(&UinputAbsSetup::new(axis, stick))?;
    }
    for axis in [AbsoluteAxisCode::ABS_Z, AbsoluteAxisCode::ABS_RZ] {
        builder = builder.with_absolute_axis(&UinputAbsSetup::new(axis, trigger))?;
    }
    let hat = AbsInfo::new(0, -1, 1, 0, 0, 0);
    for axis in [AbsoluteAxisCode::ABS_HAT0X, AbsoluteAxisCode::ABS_HAT0Y] {
        builder = builder.with_absolute_axis(&UinputAbsSetup::new(axis, hat))?;
    }
    let device = builder.build()?;
    let mut emitter = PadEmitter {
        buttons: 0,
        left_x: 0,
        left_y: 0,
        right_x: 0,
        right_y: 0,
        l2: 0,
        r2: 0,
        hat_x: 0,
        hat_y: 0,
    };
    // Start from an explicitly neutral state so the kernel does not report sticks at 0,0.
    emitter.force_reset();
    Ok((device, emitter))
}

struct PadEmitter {
    buttons: u32,
    left_x: i32,
    left_y: i32,
    right_x: i32,
    right_y: i32,
    l2: u8,
    r2: u8,
    hat_x: i32,
    hat_y: i32,
}

/// The d-pad as the two axes of a hat: left and up are -1.
fn hat_of(output: &OutputState) -> (i32, i32) {
    let held = |button| i32::from(output.is_down(button));
    (
        held(InputId::DpadRight) - held(InputId::DpadLeft),
        held(InputId::DpadDown) - held(InputId::DpadUp),
    )
}

impl PadEmitter {
    fn force_reset(&mut self) {
        // Kernel keys start released; only the sticks need a first centered event.
        self.buttons = 0;
        self.left_x = i32::MIN;
        self.left_y = i32::MIN;
        self.right_x = i32::MIN;
        self.right_y = i32::MIN;
        self.l2 = 0;
        self.r2 = 0;
        self.hat_x = 0;
        self.hat_y = 0;
    }

    fn update(&mut self, device: &mut VirtualDevice, output: &OutputState) -> io::Result<()> {
        let mut events: Vec<InputEvent> = Vec::new();
        for button in PAD_TARGETS {
            let Some(code) = output_key(button) else {
                continue;
            };
            let now = output.is_down(button);
            let was = self.buttons & button.bit() != 0;
            if now != was {
                events.push(InputEvent::new(
                    EventType::KEY.0,
                    code.0,
                    if now { 1 } else { 0 },
                ));
                if now {
                    self.buttons |= button.bit();
                } else {
                    self.buttons &= !button.bit();
                }
            }
        }
        let axis = |value: f32| -> i32 { (value.clamp(-1.0, 1.0) * 32767.0).round() as i32 };
        let mut abs_event = |code: AbsoluteAxisCode, value: i32, current: &mut i32| {
            if *current != value {
                events.push(InputEvent::new(EventType::ABSOLUTE.0, code.0, value));
                *current = value;
            }
        };
        abs_event(
            AbsoluteAxisCode::ABS_X,
            axis(output.left_x),
            &mut self.left_x,
        );
        abs_event(
            AbsoluteAxisCode::ABS_Y,
            axis(-output.left_y),
            &mut self.left_y,
        );
        abs_event(
            AbsoluteAxisCode::ABS_RX,
            axis(output.right_x),
            &mut self.right_x,
        );
        abs_event(
            AbsoluteAxisCode::ABS_RY,
            axis(-output.right_y),
            &mut self.right_y,
        );
        let (hat_x, hat_y) = hat_of(output);
        abs_event(AbsoluteAxisCode::ABS_HAT0X, hat_x, &mut self.hat_x);
        abs_event(AbsoluteAxisCode::ABS_HAT0Y, hat_y, &mut self.hat_y);
        let (lt, rt) = output.trigger_bytes();
        if self.l2 != lt {
            events.push(InputEvent::new(
                EventType::ABSOLUTE.0,
                AbsoluteAxisCode::ABS_Z.0,
                lt as i32,
            ));
            self.l2 = lt;
        }
        if self.r2 != rt {
            events.push(InputEvent::new(
                EventType::ABSOLUTE.0,
                AbsoluteAxisCode::ABS_RZ.0,
                rt as i32,
            ));
            self.r2 = rt;
        }
        if events.is_empty() {
            Ok(())
        } else {
            device.emit(&events)
        }
    }
}

struct VirtualKeyboard {
    device: VirtualDevice,
    held: Vec<Key>,
}

struct VirtualMouse {
    device: VirtualDevice,
    accum_x: f32,
    accum_y: f32,
    left: bool,
    right: bool,
}

impl VirtualMouse {
    fn build() -> io::Result<Self> {
        let name = format!("{VIRTUAL_PREFIX} Mouse");
        let mut keys = AttributeSet::<KeyCode>::new();
        keys.insert(KeyCode::BTN_LEFT);
        keys.insert(KeyCode::BTN_RIGHT);
        let mut axes = AttributeSet::<RelativeAxisCode>::new();
        axes.insert(RelativeAxisCode::REL_X);
        axes.insert(RelativeAxisCode::REL_Y);
        let device = VirtualDevice::builder()?
            .name(&name)
            .with_keys(&keys)?
            .with_relative_axes(&axes)?
            .build()?;
        Ok(Self {
            device,
            accum_x: 0.0,
            accum_y: 0.0,
            left: false,
            right: false,
        })
    }

    fn apply(&mut self, motion: &MouseMotion) {
        self.accum_x += motion.dx;
        self.accum_y += motion.dy;
        let dx = self.accum_x.trunc() as i32;
        let dy = self.accum_y.trunc() as i32;
        if dx != 0 {
            self.accum_x -= dx as f32;
        }
        if dy != 0 {
            self.accum_y -= dy as f32;
        }
        let mut events = Vec::new();
        if dx != 0 {
            events.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_X.0,
                dx,
            ));
        }
        if dy != 0 {
            events.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_Y.0,
                dy,
            ));
        }
        if motion.left != self.left {
            events.push(InputEvent::new(
                EventType::KEY.0,
                KeyCode::BTN_LEFT.0,
                i32::from(motion.left),
            ));
            self.left = motion.left;
        }
        if motion.right != self.right {
            events.push(InputEvent::new(
                EventType::KEY.0,
                KeyCode::BTN_RIGHT.0,
                i32::from(motion.right),
            ));
            self.right = motion.right;
        }
        if !events.is_empty() {
            let _ = self.device.emit(&events);
        }
    }
}

impl VirtualKeyboard {
    fn build() -> io::Result<Self> {
        let mut keys = AttributeSet::<KeyCode>::new();
        for key in Key::ALL {
            keys.insert(KeyCode(key_evdev_code(key)));
        }
        let name = format!("{VIRTUAL_PREFIX} Keyboard");
        let device = VirtualDevice::builder()?
            .name(&name)
            .with_keys(&keys)?
            .build()?;
        Ok(Self {
            device,
            held: Vec::new(),
        })
    }

    fn update(&mut self, keys: &[Key]) {
        let mut events = Vec::new();
        for key in &self.held {
            if !keys.contains(key) {
                events.push(InputEvent::new(EventType::KEY.0, key_evdev_code(*key), 0));
            }
        }
        for key in keys {
            if !self.held.contains(key) {
                events.push(InputEvent::new(EventType::KEY.0, key_evdev_code(*key), 1));
            }
        }
        if !events.is_empty() {
            let _ = self.device.emit(&events);
        }
        self.held = keys.to_vec();
    }
}

struct LinuxPad {
    device: VirtualDevice,
    emitter: PadEmitter,
}

struct LinuxSink {
    pads: Vec<LinuxPad>,
    keyboard: Option<VirtualKeyboard>,
    mouse: Option<VirtualMouse>,
    mouse_failed_at: Option<Instant>,
    note: String,
    /// Only set after a failed attempt so successful setups never throttle a second pad.
    failed_at: Option<Instant>,
}

impl LinuxSink {
    fn new() -> Self {
        Self {
            pads: Vec::new(),
            keyboard: None,
            mouse: None,
            mouse_failed_at: None,
            note: String::new(),
            failed_at: None,
        }
    }

    fn ensure_ready(&mut self, pad_count: usize) -> Result<(), String> {
        if self.pads.len() >= pad_count && self.keyboard.is_some() {
            return Ok(());
        }
        if self
            .failed_at
            .is_some_and(|last| last.elapsed() < Duration::from_secs(3))
        {
            return Err(self.note.clone());
        }
        while self.pads.len() < pad_count {
            match build_virtual_pad(self.pads.len()) {
                Ok((device, emitter)) => {
                    crate::debug_log::write("controllers", "virtual Xbox 360 pad created");
                    self.pads.push(LinuxPad { device, emitter });
                }
                Err(error) => {
                    let message = format!(
                        "Could not create the virtual gamepad ({error}). Enable uinput from the driver card. Remapped buttons cannot reach games."
                    );
                    self.note = message.clone();
                    self.failed_at = Some(Instant::now());
                    return Err(message);
                }
            }
        }
        if self.keyboard.is_none() {
            match VirtualKeyboard::build() {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(error) => {
                    let message = format!(
                        "Could not create the virtual keyboard ({error}). Enable uinput from the driver card. Keyboard mappings cannot reach games."
                    );
                    self.note = message.clone();
                    self.failed_at = Some(Instant::now());
                    return Err(message);
                }
            }
        }
        Ok(())
    }
}

impl VirtualSink for LinuxSink {
    fn apply(&mut self, outputs: &[OutputState], keys: &[Key]) {
        if outputs.is_empty() {
            if (self.keyboard.is_some() || !keys.is_empty())
                && let Some(keyboard) = self.keyboard.as_mut()
            {
                keyboard.update(&[]);
            }
            self.pads.clear();
            return;
        }
        if let Err(error) = self.ensure_ready(outputs.len()) {
            self.note = error;
            if let Some(keyboard) = self.keyboard.as_mut() {
                keyboard.update(&[]);
            }
            return;
        }
        while self.pads.len() > outputs.len() {
            self.pads.pop();
        }
        let sent: io::Result<()> = self
            .pads
            .iter_mut()
            .zip(outputs)
            .try_for_each(|(pad, output)| pad.emitter.update(&mut pad.device, output));
        if let Err(error) = sent {
            // The system took the pad away, for example after sleep: make a new one.
            crate::debug_log::write("controllers", &format!("virtual pad: {error}"));
            self.pads.clear();
            return;
        }
        if let Some(keyboard) = self.keyboard.as_mut() {
            keyboard.update(keys);
        }
        self.note.clear();
    }

    fn active(&self) -> bool {
        !self.pads.is_empty()
    }

    fn apply_mouse(&mut self, motion: &MouseMotion) {
        if *motion != MouseMotion::default() {
            self.expect_mouse();
        }
        if let Some(mouse) = self.mouse.as_mut() {
            mouse.apply(motion);
        }
    }

    /// The desktop takes a moment to notice a new mouse and misses what it does until then.
    fn expect_mouse(&mut self) {
        if self.mouse.is_none() {
            if self
                .mouse_failed_at
                .is_some_and(|at| at.elapsed() < Duration::from_secs(3))
            {
                return;
            }
            match VirtualMouse::build() {
                Ok(mouse) => {
                    self.mouse = Some(mouse);
                    self.mouse_failed_at = None;
                }
                Err(error) => {
                    self.mouse_failed_at = Some(Instant::now());
                    self.note = format!(
                        "Could not create the virtual mouse ({error}). Enable uinput from the driver card. Mouse control cannot reach games."
                    );
                }
            }
        }
    }

    fn note(&self) -> String {
        self.note.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_work_never_holds_up_the_one_who_asked() {
        let (finish, wait) = channel();
        let mut slow = Background::start("vl-test-slow", move |job: u32| {
            wait.recv().unwrap();
            job + 1
        });
        assert!(!slow.busy);
        slow.ask(1);
        // Would hang here if it waited: nothing has let the work finish yet.
        assert!(slow.answer().is_none() && slow.busy);
        finish.send(()).unwrap();
        let answer = (0..500).find_map(|_| {
            std::thread::sleep(Duration::from_millis(10));
            slow.answer()
        });
        assert_eq!(answer, Some(2));
        assert!(!slow.busy);
    }

    /// Run it with the usual keyboard, mouse and headset plugged in: each of them is opened.
    #[test]
    #[ignore = "opens the real input devices"]
    fn looking_for_controllers_does_not_delay_the_ones_in_use() {
        let mut source = LinuxSource::new();
        let mut slowest = Duration::ZERO;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let poll = Instant::now();
            source.poll();
            slowest = slowest.max(poll.elapsed());
            std::thread::sleep(Duration::from_millis(8));
        }
        println!("slowest poll: {slowest:?}");
        assert!(slowest < Duration::from_millis(30), "{slowest:?}");
    }

    #[test]
    fn every_keyboard_key_has_an_evdev_code() {
        let mut codes: HashSet<u16> = HashSet::new();
        for key in Key::ALL {
            let code = key_evdev_code(key);
            assert_ne!(code, 0, "{key:?} has no code");
            assert!(codes.insert(code), "duplicate code for {key:?}");
        }
        assert_eq!(key_evdev_code(Key::A), 30);
        assert_eq!(key_evdev_code(Key::Space), 57);
    }

    #[test]
    fn axes_are_normalized_with_deadzone_and_inversion() {
        assert_eq!(normalize_stick(0, (-32768, 32767), false), 0.0);
        assert_eq!(normalize_stick(100, (-32768, 32767), false), 0.0);
        assert!(normalize_stick(32767, (-32768, 32767), false) > 0.99);
        assert!(normalize_stick(-32768, (-32768, 32767), false) < -0.99);
        assert!(normalize_stick(-32768, (-32768, 32767), true) > 0.99);
        assert_eq!(normalize_trigger(0, (0, 255)), 0.0);
        assert_eq!(normalize_trigger(255, (0, 255)), 1.0);
        assert!((normalize_trigger(128, (0, 255)) - 0.502).abs() < 0.01);
    }

    #[test]
    fn output_covers_all_pad_targets() {
        for button in PAD_TARGETS {
            let mut output = OutputState::default();
            output.buttons |= button.bit();
            let trigger = output.trigger_bytes() != (0, 0);
            assert!(
                output_key(button).is_some() || trigger || hat_of(&output) != (0, 0),
                "{button:?} missing on Linux output"
            );
        }
    }

    /// SDL's mapping for this controller counts buttons in code order: A B X Y LB RB back start
    /// guide and the two sticks. One more or less would shift the rest.
    #[test]
    fn the_virtual_pad_has_the_buttons_of_an_xbox_360_pad() {
        let mut codes: Vec<u16> = PAD_TARGETS
            .into_iter()
            .filter_map(output_key)
            .map(|key| key.0)
            .collect();
        codes.sort_unstable();
        assert_eq!(
            codes,
            [
                0x130, 0x131, 0x133, 0x134, 0x136, 0x137, 0x13a, 0x13b, 0x13c, 0x13d, 0x13e
            ]
        );
    }

    /// Presses every button and pushes every axis in turn, for a game on another screen to read.
    /// Needs /dev/uinput, so it only runs when asked for by name.
    #[test]
    #[ignore = "makes a real virtual controller"]
    fn press_everything_in_turn() {
        let mut sink = LinuxSink::new();
        let rest = OutputState::default();
        sink.apply(std::slice::from_ref(&rest), &[]);
        assert!(sink.active(), "{}", sink.note());
        let wait = std::env::var("VL_PAD_WAIT").map_or(1, |secs| secs.parse().unwrap());
        std::thread::sleep(Duration::from_secs(wait));
        let mut steps: Vec<OutputState> = PAD_TARGETS
            .into_iter()
            .map(|button| {
                let mut output = OutputState::default();
                output.set_button(button);
                output
            })
            .collect();
        steps.push(OutputState {
            left_x: 1.0,
            left_y: 1.0,
            ..rest.clone()
        });
        steps.push(OutputState {
            right_x: -1.0,
            right_y: -1.0,
            ..rest.clone()
        });
        for step in steps {
            for output in [&step, &rest] {
                sink.apply(std::slice::from_ref(output), &[]);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        assert!(sink.active(), "{}", sink.note());
    }

    #[test]
    fn a_port_is_told_which_controller_to_use() {
        let only = (
            "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT",
            "0x045e/0x028e".to_owned(),
        );
        assert_eq!(env_for(&[]), std::slice::from_ref(&only));
        assert_eq!(env_for(&[0x045E]), std::slice::from_ref(&only));
        assert_eq!(
            env_for(&[0x045E, 0x054C]),
            [only, ("PROTON_PREFER_SDL", "1".to_owned())]
        );
        assert_eq!(without_ours("0x045E/0x028E,0x045e/0x0b13"), "0x045e/0x0b13");
    }

    #[test]
    fn key_codes_map_to_inputs() {
        assert_eq!(map_key(KeyCode::BTN_SOUTH), Some(InputId::South));
        assert_eq!(map_key(KeyCode::BTN_WEST), Some(InputId::West));
        assert_eq!(map_key(KeyCode::BTN_MODE), Some(InputId::Guide));
        assert_eq!(map_key(KeyCode::KEY_A), None);
    }

    #[test]
    fn buttons_of_other_makers_are_found_by_their_number() {
        // The first button of a joystick is 0x120; a volume key does not shift the others.
        let codes = [0x73, 0x120, 0x121, 0x122, 0x123];
        let plain = layout_by_code(&codes, None);
        assert_eq!(plain[&0x121], InputId::South);
        let known = layout_by_code(&codes, Some("a:b0,b:b1,lefttrigger:a2"));
        assert_eq!((known.len(), known[&0x120]), (2, InputId::South));
    }

    #[test]
    fn only_controllers_count_as_pad_nodes() {
        // A keyboard, then an Xbox pad (BTN_SOUTH and friends in word 4).
        assert!(!has_pad_buttons(
            "1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe"
        ));
        assert!(has_pad_buttons("7cdb000000000000 0 0 0 0"));
        assert!(!has_pad_buttons(""));
    }

    #[test]
    fn permission_blocking_requires_nodes_without_readable_access() {
        assert!(!permission_blocked(0, 0));
        assert!(permission_blocked(2, 0));
        assert!(!permission_blocked(2, 1));
    }

    #[test]
    fn setup_script_installs_rules_modules_and_bluetooth() {
        let script = setup_script();
        for needle in [
            "export PATH=",
            "groupadd -f input",
            "usermod -aG input",
            UINPUT_RULE_PATH,
            INPUT_RULE_PATH,
            "modprobe uinput",
            "modprobe xpad",
            "start bluetooth",
            "udevadm trigger",
            "SUDO_UID",
            "ID_INPUT_JOYSTICK=1",
            "KERNELS==\"*:28DE:*\"",
            "KERNELS==\"*:054C:*\"",
            ":(28DE|054C):",
        ] {
            assert!(script.contains(needle), "setup script misses {needle}");
        }
    }
}
