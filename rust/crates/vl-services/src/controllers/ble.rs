//! Switch 2 Bluetooth LE pairing and input for Windows and Linux.
//!
//! Uses the GATT protocol ported from `CareyScott/switch2controllerpc` (MIT): discover the
//! Nintendo manufacturer advertisement (0x0553), connect, read stick calibration, pair when
//! needed, subscribe to input reports and publish parsed input to the engine. Windows uses
//! btleplug's GATT layer; Linux connects over a raw L2CAP ATT socket (see `linux_ble`).

use super::engine::{PairState, PolledPad};
use super::pairing::{PairLink, Tries};
use super::reports;
#[cfg(target_os = "windows")]
use super::reports::{
    CALIBRATION_JOYSTICK_1, CALIBRATION_JOYSTICK_2, CALIBRATION_USER_JOYSTICK_1,
    CALIBRATION_USER_JOYSTICK_2, COMMAND_FEATURE, COMMAND_MEMORY, COMMAND_PAIR,
    COMMAND_RESPONSE_UUID, COMMAND_WRITE_UUID, FEATURE_MOTION, FEATURE_MOUSE, INPUT_REPORT_UUID,
    SUBCOMMAND_FEATURE_ENABLE, SUBCOMMAND_FEATURE_INIT, SUBCOMMAND_MEMORY_READ, StickCalibration,
    Switch2Calibration,
};
use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter};
#[cfg(target_os = "windows")]
use btleplug::api::{ValueNotification, WriteType};
use btleplug::platform::{Manager, Peripheral};
#[cfg(target_os = "windows")]
use futures_util::StreamExt;
use std::collections::{HashMap, HashSet};
#[cfg(target_os = "windows")]
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;
#[cfg(target_os = "windows")]
use tokio::time::timeout;
#[cfg(target_os = "windows")]
use uuid::Uuid;
use vl_core::controller::ControllerKind;
#[cfg(target_os = "windows")]
use vl_core::controller::PadState;

pub(super) struct SharedBle {
    /// The switch for pairing without being asked, and what is being paired.
    link: Arc<PairLink>,
    pub(super) pads: Vec<PolledPad>,
    pub(super) ignored: HashSet<String>,
    pub(super) note: String,
    /// Commands for the controllers, by pad id. Each session sends its own.
    outbox: Vec<(String, Vec<u8>)>,
    /// Until when a controller in pairing mode may be claimed for this PC.
    pair_until: Option<Instant>,
    /// When a controller in pairing mode was last seen while nobody asked to pair.
    ready_seen: Option<Instant>,
}

/// How long "Pair" waits for a controller.
const PAIR_WINDOW: Duration = Duration::from_secs(60);

/// What to do about a Switch 2 controller that is calling out over Bluetooth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Advert {
    /// Paired with this PC: connect.
    Ours,
    /// In pairing mode, and pairing is on or was asked for: claim it.
    Claim,
    /// In pairing mode while automatic pairing is off, so it may be meant for a console.
    /// Pairing replaces the console the controller remembers, so this only offers it.
    Offer,
    /// Belongs to a console or another PC.
    Elsewhere,
}

fn judge(reconnect_mac: u64, host_mac: u64, pairing: bool) -> Advert {
    match (reconnect_mac, pairing) {
        (0, true) => Advert::Claim,
        (0, false) => Advert::Offer,
        (mac, _) if mac == host_mac => Advert::Ours,
        _ => Advert::Elsewhere,
    }
}

pub(super) fn log(text: &str) {
    crate::debug_log::write("controllers", text);
}

impl SharedBle {
    /// A controller is in: nothing left to wait for or complain about.
    pub(super) fn connected(&mut self, kind: ControllerKind) {
        self.note.clear();
        // Asking to pair one Joy-Con means the other one as well.
        let alone = kind
            .other_half()
            .is_some_and(|other| self.pads.iter().all(|pad| pad.kind != other));
        self.pair_until = self
            .pair_until
            .filter(|_| alone)
            .map(|_| Instant::now() + PAIR_WINDOW);
        self.ready_seen = None;
        self.link.done();
        log("Switch 2: connected");
    }

    /// The next command for one controller.
    pub(super) fn outgoing(&mut self, id: &str) -> Option<Vec<u8>> {
        let next = self.outbox.iter().position(|(to, _)| to == id)?;
        Some(self.outbox.remove(next).1)
    }
}

pub struct Switch2Source {
    shared: Arc<Mutex<SharedBle>>,
    stop: Arc<AtomicBool>,
}

fn ble_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
}

impl Switch2Source {
    pub(super) fn start(link: Arc<PairLink>) -> Self {
        let shared = Arc::new(Mutex::new(SharedBle {
            link: link.clone(),
            pads: Vec::new(),
            ignored: HashSet::new(),
            note: String::new(),
            outbox: Vec::new(),
            pair_until: None,
            ready_seen: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_shared = shared.clone();
        let thread_stop = stop.clone();
        let _ = std::thread::Builder::new()
            .name("vl-switch2-ble".to_owned())
            .spawn(move || match ble_runtime() {
                Ok(runtime) => runtime.block_on(async {
                    // One for every try. On Linux each manager opens a connection to the system
                    // bus that btleplug does not close again, and a user only gets so many.
                    let manager = OnceCell::new();
                    // Bluetooth may be off or still starting: keep trying until it answers.
                    while !thread_stop.load(Ordering::SeqCst) {
                        run_ble(
                            &manager,
                            thread_shared.clone(),
                            link.clone(),
                            thread_stop.clone(),
                        )
                        .await;
                        for _ in 0..10 {
                            if thread_stop.load(Ordering::SeqCst) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                    }
                }),
                Err(error) => set_note(
                    &thread_shared,
                    format!("Bluetooth LE is unavailable: {error}"),
                ),
            });
        Self { shared, stop }
    }

    pub fn poll(&mut self) -> Vec<PolledPad> {
        self.shared
            .lock()
            .map(|guard| {
                guard
                    .pads
                    .iter()
                    .filter(|pad| !guard.ignored.contains(&pad.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn send(&self, id: &str, command: Vec<u8>) {
        if let Ok(mut guard) = self.shared.lock()
            && guard.pads.iter().any(|pad| pad.id == id)
        {
            guard.outbox.push((id.to_owned(), command));
        }
    }

    pub fn light(&self, id: &str, player: usize) {
        self.send(id, reports::switch2_light(player));
    }

    pub fn click(&self, id: &str) {
        self.send(id, reports::switch2_click());
    }

    /// Stops a Bluetooth Switch 2 session and keeps the pad from reconnecting until `reconnect`.
    pub fn disconnect(&self, id: &str) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.ignored.insert(id.to_owned());
            guard.pads.retain(|pad| pad.id != id);
        }
    }

    pub fn reconnect(&self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.ignored.clear();
        }
    }

    /// Claims the next controller in pairing mode for this PC.
    pub fn pair(&self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.ignored.clear();
            guard.note.clear();
            guard.ready_seen = None;
            guard.pair_until = Some(Instant::now() + PAIR_WINDOW);
        }
        log("Switch 2: waiting for a controller to pair");
    }

    pub fn pairing(&self) -> PairState {
        let Ok(guard) = self.shared.lock() else {
            return PairState::Idle;
        };
        if guard.pair_until.is_some_and(|until| Instant::now() < until) {
            PairState::Searching
        } else if guard
            .ready_seen
            .is_some_and(|seen| seen.elapsed() < Duration::from_secs(5))
        {
            PairState::Ready
        } else {
            PairState::Idle
        }
    }

    pub fn note(&self) -> Option<String> {
        self.shared
            .lock()
            .ok()
            .map(|guard| guard.note.clone())
            .filter(|note| !note.trim().is_empty())
    }
}

impl Drop for Switch2Source {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn set_note(shared: &Arc<Mutex<SharedBle>>, note: impl Into<String>) {
    if let Ok(mut guard) = shared.lock() {
        guard.note = note.into();
    }
}

#[cfg(target_os = "windows")]
async fn host_bluetooth_address() -> Option<u64> {
    use std::future::IntoFuture;
    use windows::Devices::Bluetooth::BluetoothAdapter;
    let operation = BluetoothAdapter::GetDefaultAsync().ok()?;
    let adapter = tokio::time::timeout(Duration::from_secs(2), operation.into_future())
        .await
        .ok()?
        .ok()?;
    adapter.BluetoothAddress().ok()
}

#[cfg(target_os = "linux")]
async fn linux_host_bluetooth_address(adapter: &btleplug::platform::Adapter) -> Option<u64> {
    if let Ok(Some(address)) = adapter.adapter_address().await {
        let value = u64::from(address);
        if value != 0 {
            return Some(value);
        }
    }
    // BlueZ's adapter info can be missing on some setups; sysfs always has it.
    if let Ok(entries) = std::fs::read_dir("/sys/class/bluetooth") {
        for entry in entries.flatten() {
            let Ok(text) = std::fs::read_to_string(entry.path().join("address")) else {
                continue;
            };
            let hex: String = text
                .trim()
                .chars()
                .filter(|ch| ch.is_ascii_hexdigit())
                .collect();
            if hex.len() == 12
                && let Ok(value) = u64::from_str_radix(&hex, 16)
                && value != 0
            {
                return Some(value);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
type NotificationStream = Pin<Box<dyn futures_util::Stream<Item = ValueNotification> + Send>>;

/// Linux switches Bluetooth on by itself once. After that, off is the user's choice.
fn may_power_on() -> bool {
    static ASKED: AtomicBool = AtomicBool::new(false);
    cfg!(target_os = "linux") && !ASKED.swap(true, Ordering::SeqCst)
}

async fn run_ble(
    manager: &OnceCell<Manager>,
    shared: Arc<Mutex<SharedBle>>,
    link: Arc<PairLink>,
    stop: Arc<AtomicBool>,
) {
    let manager = match manager.get_or_try_init(Manager::new).await {
        Ok(manager) => manager,
        Err(error) => {
            set_note(&shared, format!("Bluetooth LE is unavailable: {error}"));
            return;
        }
    };
    let adapters = match manager.adapters().await {
        Ok(adapters) => adapters,
        Err(error) => {
            set_note(&shared, format!("Bluetooth LE is unavailable: {error}"));
            return;
        }
    };
    // A laptop with a USB dongle has two: use the one that is switched on.
    let mut chosen = None;
    for adapter in adapters {
        let on = adapter.adapter_state().await.ok() == Some(btleplug::api::CentralState::PoweredOn);
        if on || chosen.is_none() {
            chosen = Some(adapter);
        }
        if on {
            break;
        }
    }
    // Switched off: wait quietly, the caller looks again every few seconds.
    if let Some(adapter) = &chosen
        && adapter.adapter_state().await.ok() == Some(btleplug::api::CentralState::PoweredOff)
        && !may_power_on()
    {
        set_note(&shared, String::new());
        return;
    }
    let Some(adapter) = chosen else {
        // Wired and HID pads still work; the driver card explains the Bluetooth requirement.
        set_note(&shared, String::new());
        return;
    };
    #[cfg(target_os = "windows")]
    let host_mac = host_bluetooth_address().await.unwrap_or(0);
    #[cfg(target_os = "linux")]
    let host_mac = linux_host_bluetooth_address(&adapter).await.unwrap_or(0);
    if host_mac == 0 {
        set_note(
            &shared,
            "Could not read this PC's Bluetooth adapter address. Switch 2 controllers cannot be paired or reconnected.",
        );
        return;
    }
    #[cfg(target_os = "linux")]
    {
        use btleplug::api::CentralState;
        if adapter.adapter_state().await.ok() != Some(CentralState::PoweredOn) {
            use std::process::Stdio;
            let _ = std::process::Command::new("bluetoothctl")
                .args(["power", "on"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    #[cfg(target_os = "windows")]
    if let Err(error) = adapter.start_scan(ScanFilter::default()).await {
        set_note(
            &shared,
            format!("Bluetooth LE scan could not start: {error}"),
        );
        return;
    }
    #[cfg(target_os = "linux")]
    let mut scan_active = false;
    let in_flight: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    // The last call of each controller that has connected. The system keeps repeating it after
    // the controller is switched off, so the same bytes again are not a new pairing mode.
    let mut handled: HashMap<String, Vec<u8>> = HashMap::new();
    // Such a repeated call is still tried now and then, in case it is a new pairing mode.
    let tries: Arc<Mutex<Tries>> = Arc::default();
    let mut checked = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        // A scan does not survive Bluetooth being switched off, so start over once it is back.
        if checked.elapsed() > Duration::from_secs(5) {
            checked = Instant::now();
            if adapter.adapter_state().await.ok() == Some(btleplug::api::CentralState::PoweredOff) {
                return;
            }
        }
        #[cfg(target_os = "linux")]
        {
            let addresses: Vec<String> = in_flight
                .lock()
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            let connecting = addresses.iter().any(|address| {
                let pad_id = format!("switch2:{address}");
                shared
                    .lock()
                    .map(|guard| {
                        !guard.ignored.contains(&pad_id)
                            && !guard.pads.iter().any(|pad| pad.id == pad_id)
                    })
                    .unwrap_or(true)
            });
            link.radio_busy.store(connecting, Ordering::SeqCst);
            if connecting {
                if scan_active {
                    let _ = adapter.stop_scan().await;
                    scan_active = false;
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
                continue;
            }
            if !scan_active {
                if let Err(error) = adapter.start_scan(ScanFilter::default()).await {
                    set_note(
                        &shared,
                        format!("Bluetooth LE scan could not start: {error}"),
                    );
                    return;
                }
                scan_active = true;
            }
        }
        if let Ok(peripherals) = adapter.peripherals().await {
            for peripheral in peripherals {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(Some(properties)) = peripheral.properties().await else {
                    continue;
                };
                let Some(manufacturer) = properties
                    .manufacturer_data
                    .get(&reports::NINTENDO_BLUETOOTH_MANUFACTURER_ID)
                else {
                    continue;
                };
                let Some(advertisement) = reports::parse_nintendo_advertisement(manufacturer)
                else {
                    continue;
                };
                if advertisement.vendor_id != reports::NINTENDO_VENDOR_ID {
                    continue;
                }
                let Some(kind) = reports::switch2_kind(advertisement.product_id) else {
                    continue;
                };
                let asked = shared
                    .lock()
                    .ok()
                    .and_then(|guard| guard.pair_until)
                    .is_some_and(|until| Instant::now() < until);
                let pairing = asked || link.enabled();
                let advert = judge(advertisement.reconnect_mac, host_mac, pairing);
                let address = format!("{:?}", peripheral.id());
                let pad_id = format!("switch2:{address}");
                if shared
                    .lock()
                    .map(|guard| guard.ignored.contains(&pad_id))
                    .unwrap_or(false)
                {
                    continue;
                }
                let busy = in_flight
                    .lock()
                    .map(|set| set.contains(&address))
                    .unwrap_or(false);
                let known = shared
                    .lock()
                    .map(|guard| guard.pads.iter().any(|pad| pad.id == pad_id))
                    .unwrap_or(false);
                if busy || known || advert == Advert::Elsewhere {
                    continue;
                }
                if advert == Advert::Offer {
                    if handled.get(&address) != Some(manufacturer)
                        && let Ok(mut guard) = shared.lock()
                    {
                        guard.ready_seen = Some(Instant::now());
                    }
                    continue;
                }
                // Asking for it by hand never waits.
                let repeated = handled
                    .insert(address.clone(), manufacturer.clone())
                    .as_ref()
                    == Some(manufacturer);
                if advert == Advert::Claim && !asked && repeated {
                    let now = Instant::now();
                    let wait = tries.lock().is_ok_and(|tries| !tries.may(&address, now));
                    if wait {
                        continue;
                    }
                }
                if advert == Advert::Claim && (asked || !repeated) {
                    link.begin(kind.display_name());
                }
                log(&format!(
                    "Switch 2: found {}, {}",
                    kind.display_name(),
                    if advert == Advert::Claim {
                        "pairing it with this PC"
                    } else {
                        "already paired with this PC, connecting"
                    }
                ));
                if let Ok(mut set) = in_flight.lock() {
                    set.insert(address.clone());
                }
                // Raw L2CAP ATT cannot initiate a connection while BlueZ is scanning.
                #[cfg(target_os = "linux")]
                {
                    link.radio_busy.store(true, Ordering::SeqCst);
                    let _ = adapter.stop_scan().await;
                    scan_active = false;
                    // The other search needs a moment to stop as well.
                    tokio::time::sleep(Duration::from_millis(900)).await;
                }
                let task_shared = shared.clone();
                let task_stop = stop.clone();
                let task_flight = in_flight.clone();
                let task_address = address.clone();
                let needs_pair = advert == Advert::Claim;
                let quiet = needs_pair && !asked && repeated;
                let task_link = link.clone();
                let task_tries = tries.clone();
                tokio::spawn(async move {
                    #[cfg(target_os = "windows")]
                    let held = peripheral.clone();
                    #[cfg(target_os = "windows")]
                    let result = connect_and_run(
                        peripheral,
                        kind,
                        needs_pair,
                        host_mac,
                        &task_address,
                        task_shared.clone(),
                        task_stop,
                    )
                    .await;
                    // A half-made connection keeps the controller from being found again.
                    #[cfg(target_os = "windows")]
                    if result.is_err() {
                        let _ = held.disconnect().await;
                    }
                    #[cfg(target_os = "linux")]
                    let result = connect_and_run_linux(
                        peripheral,
                        kind,
                        needs_pair,
                        host_mac,
                        &task_address,
                        task_shared.clone(),
                        task_stop,
                    )
                    .await;
                    match &result {
                        Ok(()) => log(&format!("Switch 2: {} left", kind.display_name())),
                        Err(error) => {
                            log(&format!(
                                "Switch 2: {} failed: {error}",
                                kind.display_name()
                            ));
                        }
                    }
                    if let Ok(mut tries) = task_tries.lock() {
                        // Counts a session that ended too: its last call keeps being heard.
                        tries.failed(&task_address, Instant::now());
                    }
                    if result.is_err() {
                        task_link.fail("it did not answer");
                    }
                    if let Err(error) = result
                        && !quiet
                    {
                        set_note(
                            &task_shared,
                            format!("Switch 2 {}: {error}", kind.display_name()),
                        );
                        // A pad that refuses is not asked again on every scan.
                        tokio::time::sleep(Duration::from_secs(4)).await;
                    }
                    if let Ok(mut guard) = task_shared.lock() {
                        let gone = format!("switch2:{task_address}");
                        guard.pads.retain(|pad| pad.id != gone);
                        guard.outbox.retain(|(to, _)| *to != gone);
                    }
                    if let Ok(mut set) = task_flight.lock() {
                        set.remove(&task_address);
                    }
                });
                #[cfg(target_os = "linux")]
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
    let _ = adapter.stop_scan().await;
}

#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
async fn connect_and_run_linux(
    peripheral: Peripheral,
    kind: ControllerKind,
    needs_pair: bool,
    host_mac: u64,
    address: &str,
    shared: Arc<Mutex<SharedBle>>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let remote = peripheral.address().into_inner();
    // Clear any stale BlueZ connection attempt before taking the raw L2CAP link.
    let _ = tokio::time::timeout(Duration::from_secs(2), peripheral.disconnect()).await;
    let address = address.to_owned();
    tokio::task::spawn_blocking(move || {
        super::linux_ble::run_session(remote, host_mac, kind, needs_pair, address, shared, stop)
    })
    .await
    .map_err(|error| format!("Bluetooth worker failed ({error})"))?
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
async fn connect_and_run(
    peripheral: Peripheral,
    kind: ControllerKind,
    needs_pair: bool,
    host_mac: u64,
    address: &str,
    shared: Arc<Mutex<SharedBle>>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    timeout(Duration::from_secs(20), peripheral.connect())
        .await
        .map_err(|_| "connection timed out".to_owned())?
        .map_err(|error| format!("could not connect ({error})"))?;
    peripheral
        .discover_services_with_timeout(Duration::from_secs(15))
        .await
        .map_err(|error| format!("service discovery failed ({error})"))?;
    let characteristics = peripheral.characteristics();
    let find = |uuid: u128| {
        characteristics
            .iter()
            .find(|characteristic| characteristic.uuid == Uuid::from_u128(uuid))
            .cloned()
    };
    let command_write =
        find(COMMAND_WRITE_UUID).ok_or_else(|| "command channel missing".to_owned())?;
    let command_response =
        find(COMMAND_RESPONSE_UUID).ok_or_else(|| "response channel missing".to_owned())?;
    let input_report = find(INPUT_REPORT_UUID).ok_or_else(|| "input channel missing".to_owned())?;
    peripheral
        .subscribe(&command_response)
        .await
        .map_err(|error| format!("could not listen for responses ({error})"))?;
    let mut notifications: NotificationStream = peripheral
        .notifications()
        .await
        .map_err(|error| format!("could not open notifications ({error})"))?;

    let calibration = read_calibration(&peripheral, &command_write, &mut notifications, kind)
        .await
        .unwrap_or_default();
    if needs_pair {
        for (subcommand, data) in reports::switch2_pair_commands(host_mac) {
            write_command(
                &peripheral,
                &command_write,
                &mut notifications,
                COMMAND_PAIR,
                subcommand,
                &data,
            )
            .await
            .map_err(|error| format!("pairing failed ({error})"))?;
        }
    }
    write_command(
        &peripheral,
        &command_write,
        &mut notifications,
        COMMAND_FEATURE,
        SUBCOMMAND_FEATURE_INIT,
        &[FEATURE_MOTION | FEATURE_MOUSE, 0, 0, 0],
    )
    .await
    .map_err(|error| format!("feature setup failed ({error})"))?;
    write_command(
        &peripheral,
        &command_write,
        &mut notifications,
        COMMAND_FEATURE,
        SUBCOMMAND_FEATURE_ENABLE,
        &[FEATURE_MOTION | FEATURE_MOUSE, 0, 0, 0],
    )
    .await
    .map_err(|error| format!("feature enable failed ({error})"))?;
    peripheral
        .subscribe(&input_report)
        .await
        .map_err(|error| format!("could not subscribe to input reports ({error})"))?;

    let pad_id = format!("switch2:{address}");
    if let Ok(mut guard) = shared.lock() {
        guard.connected(kind);
        guard.pads.push(PolledPad {
            id: pad_id.clone(),
            kind,
            name: kind.display_name().to_owned(),
            connection: "Bluetooth LE".to_owned(),
            state: PadState::default(),
            requires_virtual: true,
        });
    }

    let input_uuid = Uuid::from_u128(INPUT_REPORT_UUID);
    loop {
        if stop.load(Ordering::SeqCst)
            || shared
                .lock()
                .map(|guard| guard.ignored.contains(&pad_id))
                .unwrap_or(false)
        {
            break;
        }
        // One each round, so the controller can keep up. The answer is skipped below.
        let command = shared
            .lock()
            .ok()
            .and_then(|mut guard| guard.outgoing(&pad_id));
        if let Some(command) = command {
            let _ = peripheral
                .write(&command_write, &command, WriteType::WithoutResponse)
                .await;
        }
        let next = tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {
                if !peripheral.is_connected().await.unwrap_or(false) {
                    break;
                }
                continue;
            }
            item = notifications.next() => item,
        };
        let Some(notification) = next else {
            break;
        };
        if notification.uuid != input_uuid {
            continue;
        }
        if let Some(state) = reports::parse_switch2_report(&notification.value, kind, &calibration)
            && let Ok(mut guard) = shared.lock()
            && let Some(pad) = guard.pads.iter_mut().find(|pad| pad.id == pad_id)
        {
            pad.state = state;
        }
    }
    let _ = peripheral.disconnect().await;
    Ok(())
}

#[cfg(target_os = "windows")]
async fn write_command(
    peripheral: &Peripheral,
    write_characteristic: &btleplug::api::Characteristic,
    notifications: &mut NotificationStream,
    command_id: u8,
    subcommand_id: u8,
    data: &[u8],
) -> Result<Vec<u8>, String> {
    let frame = reports::switch2_command(command_id, subcommand_id, data);
    if peripheral
        .write(write_characteristic, &frame, WriteType::WithoutResponse)
        .await
        .is_err()
    {
        peripheral
            .write(write_characteristic, &frame, WriteType::WithResponse)
            .await
            .map_err(|error| format!("Bluetooth write failed ({error})"))?;
    }
    let response_uuid = Uuid::from_u128(COMMAND_RESPONSE_UUID);
    loop {
        let next = timeout(Duration::from_secs(2), notifications.next())
            .await
            .map_err(|_| "the controller did not answer in time".to_owned())?
            .ok_or_else(|| "the Bluetooth connection closed".to_owned())?;
        if next.uuid != response_uuid {
            continue;
        }
        if next.value.len() >= 8 && next.value[0] == command_id && next.value[1] == 0x01 {
            return Ok(next.value[8..].to_vec());
        }
        // A stale response for another command can arrive late; ignore it and wait for ours.
    }
}

#[cfg(target_os = "windows")]
async fn read_memory(
    peripheral: &Peripheral,
    write_characteristic: &btleplug::api::Characteristic,
    notifications: &mut NotificationStream,
    length: u8,
    address: u32,
) -> Result<Vec<u8>, String> {
    let payload = reports::switch2_memory_read_data(length, address);
    let data = write_command(
        peripheral,
        write_characteristic,
        notifications,
        COMMAND_MEMORY,
        SUBCOMMAND_MEMORY_READ,
        &payload,
    )
    .await?;
    if data.len() < 8 + length as usize
        || data[0] != length
        || u32::from_le_bytes([data[4], data[5], data[6], data[7]]) != address
    {
        return Err("unexpected memory read response".to_owned());
    }
    Ok(data[8..8 + length as usize].to_vec())
}

#[cfg(target_os = "windows")]
async fn read_stick_calibration(
    peripheral: &Peripheral,
    write_characteristic: &btleplug::api::Characteristic,
    notifications: &mut NotificationStream,
    user_address: u32,
    factory_address: u32,
) -> Result<StickCalibration, String> {
    let mut data = read_memory(
        peripheral,
        write_characteristic,
        notifications,
        0x0b,
        user_address,
    )
    .await?;
    if data.len() >= 3 && data[0] == 0xFF && data[1] == 0xFF && data[2] == 0xFF {
        data = read_memory(
            peripheral,
            write_characteristic,
            notifications,
            0x0b,
            factory_address,
        )
        .await?;
    }
    StickCalibration::from_bytes(&data).ok_or_else(|| "invalid stick calibration".to_owned())
}

#[cfg(target_os = "windows")]
async fn read_calibration(
    peripheral: &Peripheral,
    write_characteristic: &btleplug::api::Characteristic,
    notifications: &mut NotificationStream,
    kind: ControllerKind,
) -> Result<Switch2Calibration, String> {
    let first = read_stick_calibration(
        peripheral,
        write_characteristic,
        notifications,
        CALIBRATION_USER_JOYSTICK_1,
        CALIBRATION_JOYSTICK_1,
    )
    .await;
    let second = read_stick_calibration(
        peripheral,
        write_characteristic,
        notifications,
        CALIBRATION_USER_JOYSTICK_2,
        CALIBRATION_JOYSTICK_2,
    )
    .await;
    let first = first.ok();
    let second = second.ok();
    Ok(match kind {
        ControllerKind::Switch2JoyConLeft => Switch2Calibration {
            left: first,
            right: None,
        },
        ControllerKind::Switch2JoyConRight => Switch2Calibration {
            left: None,
            right: first,
        },
        _ => Switch2Calibration {
            left: first,
            right: second,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controller_is_only_claimed_while_pairing_is_on() {
        const PC: u64 = 0x1122_3344_5566;
        const CONSOLE: u64 = 0x6655_4433_2211;
        // Syncing it with a console next to an open launcher must not take it away.
        assert_eq!(judge(0, PC, false), Advert::Offer);
        assert_eq!(judge(0, PC, true), Advert::Claim);
        assert_eq!(judge(PC, PC, false), Advert::Ours);
        assert_eq!(judge(CONSOLE, PC, false), Advert::Elsewhere);
        assert_eq!(judge(CONSOLE, PC, true), Advert::Elsewhere);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ble_runtime_has_the_io_driver_bluez_needs() {
        let runtime = super::ble_runtime().expect("BLE runtime should build");
        runtime.block_on(async {
            tokio::net::UnixStream::pair().expect("IO driver must be enabled");
        });
    }
}
