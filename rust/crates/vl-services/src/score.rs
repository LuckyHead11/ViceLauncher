//! PortWatch's scoring model (assets/js/scoring.js via src/Services/Score.cs):
//! build progress percent, the rig-fit score, labels and the sentence under the band.

use crate::ports::PortRow;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rig {
    pub gpu_name: String,
    pub gpu_vendor: String,
    pub vram_gb: i32,
    pub ram_gb: i32,
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        min
    }
}

fn vendor_family(raw: &str) -> String {
    let text = raw.trim().to_ascii_uppercase();
    if text.is_empty() {
        return String::new();
    }
    if text.contains("UNKNOWN") {
        return "UNKNOWN".to_owned();
    }
    if text.contains("NVIDIA")
        || text.contains("GEFORCE")
        || text.contains("RTX")
        || text.contains("GTX")
    {
        "NVIDIA".to_owned()
    } else if text.contains("AMD") || text.contains("RADEON") {
        "AMD".to_owned()
    } else if text.contains("INTEL") || text.contains("ARC") {
        "INTEL".to_owned()
    } else if text.starts_with("APPLE") {
        "APPLE".to_owned()
    } else {
        text
    }
}

/// Progress toward a finished port, 0..100, using the tracker's own model.
pub fn percent(row: &PortRow) -> f64 {
    if let Some(manual) = row.manual_score {
        return clamp(manual, 0.0, 100.0);
    }
    // groundwork is worth at most the first 10%. Most public entries report it as null.
    let gw = row.groundwork.map_or(0.0, |g| {
        0.2 * clamp(g.loader, 0.0, 1.0)
            + 0.28 * clamp(g.shaders, 0.0, 1.0)
            + 0.32 * clamp(g.graphics, 0.0, 1.0)
            + 0.2 * clamp(g.proven, 0.0, 1.0)
    });
    let mut score = 10.0 * gw;
    let mut reached = "groundwork";
    for (key, at) in [
        ("loads", 10.0),
        ("boots", 20.0),
        ("menu", 30.0),
        ("world", 40.0),
        ("playable", 50.0),
    ] {
        let value = match key {
            "loads" => row.loads,
            "boots" => row.boots,
            "menu" => row.menu,
            "world" => row.world,
            "playable" => row.playable,
            _ => 0.0,
        };
        let value = clamp(value, 0.0, 1.0);
        let prev = score;
        if value >= 1.0 {
            score = at;
            reached = key;
            continue;
        }
        if value > 0.0 {
            score = score.max(prev + value * (at - prev));
        }
        break;
    }
    let quality = 0.35 * clamp(row.story, 0.0, 1.0)
        + 0.25 * clamp(row.render, 0.0, 1.0)
        + 0.2 * clamp(row.fps / 30.0, 0.0, 1.0)
        + 0.2 * clamp(row.stability, 0.0, 1.0);
    if reached == "playable" {
        score = 50.0 + quality * 50.0;
    }
    (score * 10.0).round() / 10.0
}

pub fn wrong_vendor(row: &PortRow, rig: &Rig) -> bool {
    let mut targets: Vec<String> = row
        .gpu_labels
        .iter()
        .map(|label| vendor_family(label))
        .filter(|label| !label.is_empty())
        .collect();
    if row.id.eq_ignore_ascii_case("vodka") {
        targets.push("AMD".to_owned());
    }
    let vendor = vendor_family(&rig.gpu_vendor);
    !targets.is_empty()
        && !vendor.is_empty()
        && vendor != "UNKNOWN"
        && !targets.iter().any(|target| target == &vendor)
}

/// Why a Mac port cannot run on this Mac.
pub fn mac_block(row: &PortRow) -> Option<String> {
    let recipe = row.recipe.as_ref().filter(|_| crate::mac::ON_MAC)?;
    crate::mac::blocked(recipe, &crate::mac::this_mac())
}

/// On a Mac, the systems a port is made for instead. Nothing on Windows and Linux.
pub fn other_system(row: &PortRow) -> Option<&'static str> {
    row.not_for_mac().filter(|_| crate::mac::ON_MAC)
}

/// Whether this build can run on this PC (Score.SupportedHere).
pub fn supported_here(row: &PortRow, rig: &Rig, windows: bool) -> bool {
    if windows && row.platform.eq_ignore_ascii_case("linux") {
        return false;
    }
    if other_system(row).is_some() || mac_block(row).is_some() {
        return false;
    }
    !wrong_vendor(row, rig)
}

/// The fit floor for a native Linux build on Linux (`Score.NativeLinuxFit`). Not while PortWatch
/// finds that the version of today does not get far.
pub fn native_linux_fit(row: &PortRow, rig: &Rig) -> Option<i32> {
    if !row.is_native_linux() || row.fps <= 0.0 || row.percent < 50.0 || wrong_vendor(row, rig) {
        return None;
    }
    Some(if row.linux_fit > 0 { row.linux_fit } else { 92 })
}

/// 0..100: how well this build is likely to behave on the machine it runs on.
pub fn fit(row: &PortRow, rig: &Rig) -> i32 {
    if row.fps <= 0.0 && row.playable < 1.0 {
        return 0;
    }
    if cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
        return 0;
    }
    // On a Mac only the ports it can install get a score.
    if crate::mac::ON_MAC
        && (mac_block(row).is_some() || !row.recipe.as_ref().is_some_and(crate::mac::is_mac_port))
    {
        return 0;
    }
    let gpu = if row.gpu_labels.is_empty() {
        82.0
    } else if wrong_vendor(row, rig) {
        18.0
    } else {
        100.0
    };
    let stability = if row.stability > 0.0 {
        clamp(row.stability, 0.0, 1.0)
    } else {
        0.6
    };
    let story = if row.story > 0.0 {
        clamp(row.story, 0.0, 1.0)
    } else {
        0.4
    };
    let mut value = 0.35 * gpu
        + 0.20 * clamp(row.fps / 30.0, 0.0, 1.0) * 100.0
        + 0.30 * clamp(row.percent / 100.0, 0.0, 1.0) * 100.0
        + 0.10 * stability * 100.0
        + 0.05 * story * 100.0;
    if cfg!(target_os = "linux") && row.platform.eq_ignore_ascii_case("linux") {
        value += 4.0;
    }
    let vram = row
        .recipe
        .as_ref()
        .and_then(|recipe| recipe.extra.get("vram"))
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0);
    if vram > 0.0 && rig.vram_gb > 0 {
        if (rig.vram_gb as f64) < vram {
            value -= 10.0;
        } else if (rig.vram_gb as f64) <= vram + 3.0 {
            value += 10.0;
        }
    }
    if row.id.eq_ignore_ascii_case("minixs") {
        value -= 10.0;
    }
    (value.round() as i32).clamp(0, 100)
}

pub fn fit_label(fit: i32) -> &'static str {
    match fit {
        f if f >= 75 => "Strong match",
        f if f >= 55 => "Should run",
        f if f >= 35 => "Borderline",
        f if f >= 1 => "Poor match",
        _ => "Not running yet",
    }
}

pub fn render_label(render: f64) -> &'static str {
    if render >= 0.99 {
        "Matches the console"
    } else if render >= 0.75 {
        "Close to the console"
    } else if render >= 0.5 {
        "Lit, major effects missing"
    } else if render >= 0.25 {
        "Shapes drawn, mostly unlit"
    } else {
        "Black or broken"
    }
}

/// The sentence under the metric band. Mirrors Score.FitReason without the hardware note.
pub fn fit_reason(row: &PortRow, rig: &Rig, fit: i32) -> String {
    if other_system(row).is_some() {
        return "It has no Mac version, so its fit score is 0.".to_owned();
    }
    if let Some(reason) = mac_block(row) {
        return reason;
    }
    if row.fps <= 0.0 {
        return "No playable build yet, so there is nothing to rate.".to_owned();
    }
    let vendor = if row.gpu_labels.is_empty() {
        "no GPU target listed".to_owned()
    } else if wrong_vendor(row, rig) {
        format!(
            "{}-only build on your {} card",
            row.gpu_labels.join("/"),
            rig.gpu_vendor
        )
    } else {
        format!("built for {}", row.gpu_labels.join("/"))
    };
    let mut vendor = vendor;
    if !cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
        vendor.push_str(" · native Linux build");
    }
    let pace = if row.fps >= 25.0 {
        format!("{:.0} fps, close to the console's 30", row.fps)
    } else if row.fps >= 12.0 {
        format!("{:.0} fps, playable but slow", row.fps)
    } else {
        format!("{:.0} fps, far from playable speed", row.fps)
    };
    let mut reason = format!("{vendor} · {pace}");
    if row.percent > 0.0 {
        reason.push_str(&format!(" · {:.0}% of the way", row.percent));
    }
    let vram = row
        .recipe
        .as_ref()
        .and_then(|recipe| recipe.extra.get("vram"))
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0);
    if vram > 0.0 && rig.vram_gb > 0 {
        if (rig.vram_gb as f64) + 1.0 < vram {
            reason.push_str(&format!(
                " · tuned for a {vram:.0} GB card, this PC has {} GB",
                rig.vram_gb
            ));
        } else if (rig.vram_gb as f64) <= vram + 3.0 {
            reason.push_str(&format!(" · tuned for a {vram:.0} GB card"));
        }
    }
    if let Some(note) = hardware_note(rig) {
        reason.push_str(" · ");
        reason.push_str(&note);
    }
    let _ = fit;
    reason
}

/// The one-line caution shown under a port's fit score (`HardwareCheck.Note`).
fn hardware_note(rig: &Rig) -> Option<String> {
    if rig.vram_gb > 0 && rig.vram_gb < 8 {
        return Some(format!(
            "{} GB of VRAM, under the 8 GB most ports ask for",
            rig.vram_gb
        ));
    }
    if rig.ram_gb > 0 && rig.ram_gb < 16 {
        return Some(format!(
            "{} GB of RAM, under the 16 GB most ports ask for",
            rig.ram_gb
        ));
    }
    None
}

/// Pros and cons derived from the measured board data when PortWatch has no lists.
pub fn pros_cons(row: &PortRow, rig: &Rig) -> (Vec<String>, Vec<String>) {
    let mut pros = Vec::new();
    let mut cons = Vec::new();
    let fit = fit(row, rig);
    if row.verified {
        pros.push("Verified by PortWatch.".to_owned());
    } else if row.has_build() {
        cons.push("Self-reported; not yet verified by PortWatch.".to_owned());
    }
    if fit >= 55 {
        pros.push(format!("{} on this PC (fit {}/100).", fit_label(fit), fit));
    } else if fit > 0 {
        cons.push(format!("{} on this PC (fit {}/100).", fit_label(fit), fit));
    }
    if row.playable >= 1.0 {
        if row.percent > 0.0 {
            pros.push(format!(
                "Playable build, {:.0}% of the way to a finished port.",
                row.percent
            ));
        } else {
            pros.push("Playable build.".to_owned());
        }
    } else if row.percent > 0.0 {
        cons.push(format!(
            "Early build, {:.0}% of the way to a finished port.",
            row.percent
        ));
    }
    if row.fps > 0.0 {
        if row.fps >= 20.0 {
            pros.push(format!("{:.0} fps average.", row.fps));
        } else {
            cons.push(format!("Low frame rate: {:.0} fps average.", row.fps));
        }
    }
    if row.render > 0.0 {
        if row.render >= 0.75 {
            pros.push(format!("Graphics: {}.", render_label(row.render)));
        } else if row.render < 0.5 {
            cons.push(format!("Graphics: {}.", render_label(row.render)));
        }
    }
    if row.story > 0.0 && row.story < 0.5 {
        cons.push(format!(
            "Story progress limited to {:.0}%.",
            row.story * 100.0
        ));
    }
    if row.stability > 0.0 && row.stability < 0.7 {
        cons.push("Stability is still uneven.".to_owned());
    }
    if wrong_vendor(row, rig) {
        cons.push(format!(
            "Built for {}, not your {} card.",
            row.gpu_labels.join("/"),
            rig.gpu_vendor
        ));
    } else if !row.gpu_labels.is_empty() && !rig.gpu_vendor.is_empty() {
        pros.push(format!("Built for your {} card.", rig.gpu_vendor));
    }
    if cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
        cons.push("Linux-only build; cannot run on Windows.".to_owned());
    }
    if other_system(row).is_some() {
        cons.push("It has no Mac version.".to_owned());
    } else if let Some(reason) = mac_block(row) {
        cons.push(reason);
    }
    if row.recipe.is_some() {
        pros.push("Has an install recipe in the launcher.".to_owned());
    } else {
        cons.push("No install recipe yet.".to_owned());
    }
    if row.installed {
        pros.push("Already installed on this PC.".to_owned());
    }
    (pros, cons)
}

/// A text value of the signed-in user's registry.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub(crate) fn registry_text(path: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (path, name) = (wide(path), wide(name));
    let mut buffer = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: the names end in a zero and `size` is the buffer's length in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let text = String::from_utf16_lossy(&buffer[..(size as usize / 2).min(buffer.len())]);
    let text = text.trim_end_matches('\0').to_owned();
    (status == 0 && !text.is_empty()).then_some(text)
}

/// The marketing CPU name (`SystemInfo.Cpu`).
pub fn cpu_name() -> String {
    #[cfg(target_os = "windows")]
    {
        #[allow(unsafe_code)]
        fn registry_cpu() -> Option<String> {
            use windows_sys::Win32::System::Registry::{
                HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
            };
            fn wide(text: &str) -> Vec<u16> {
                text.encode_utf16().chain(std::iter::once(0)).collect()
            }
            let path = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
            let value_name = wide("ProcessorNameString");
            let mut key = std::ptr::null_mut();
            if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) }
                != 0
                || key.is_null()
            {
                return None;
            }
            let mut kind = 0u32;
            let mut size = 0u32;
            let status = unsafe {
                RegQueryValueExW(
                    key,
                    value_name.as_ptr(),
                    std::ptr::null(),
                    &mut kind,
                    std::ptr::null_mut(),
                    &mut size,
                )
            };
            let mut out = None;
            if status == 0 && size > 0 {
                let mut buffer = vec![0u8; size as usize + 2];
                let mut actual = size;
                let read = unsafe {
                    RegQueryValueExW(
                        key,
                        value_name.as_ptr(),
                        std::ptr::null(),
                        &mut kind,
                        buffer.as_mut_ptr(),
                        &mut actual,
                    )
                };
                if read == 0 {
                    let (pairs, _) = buffer.as_chunks::<2>();
                    let units: Vec<u16> = pairs
                        .iter()
                        .map(|pair| u16::from_le_bytes(*pair))
                        .take_while(|unit| *unit != 0)
                        .collect();
                    let text = String::from_utf16_lossy(&units).trim().to_owned();
                    if !text.is_empty() {
                        out = Some(text);
                    }
                }
            }
            unsafe { RegCloseKey(key) };
            out
        }
        if let Some(name) = registry_cpu() {
            return name;
        }
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "Unknown CPU".to_owned())
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|raw| {
                raw.lines()
                    .find(|line| line.starts_with("model name") || line.starts_with("Hardware"))
                    .and_then(|line| line.split_once(':'))
                    .map(|(_, value)| value.split_whitespace().collect::<Vec<_>>().join(" "))
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_else(|| "Unknown CPU".to_owned())
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac::chip_name()
    }
}

/// "92.4%" / "96%": the tracker's 0.# display format.
pub fn percent_text(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "—".to_owned();
    }
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 0.05 {
        format!("{rounded:.0}%")
    } else {
        format!("{rounded:.1}%")
    }
}

/// "11" / "11.6": the tracker's 0.# display format for GB values.
pub fn gb_text(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 0.05 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded:.1}")
    }
}

/// GPU/RAM the fit score is worked out for (SystemInfo.Detect in the WPF client).
pub fn detect_rig(preferred_adapter: Option<&str>) -> Rig {
    // The hardware does not change while the launcher is open, and Linux asks other programs.
    static KNOWN: std::sync::Mutex<Vec<(String, Rig)>> = std::sync::Mutex::new(Vec::new());
    let wanted = preferred_adapter.unwrap_or("").trim().to_lowercase();
    let mut known = KNOWN.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((_, rig)) = known.iter().find(|(adapter, _)| *adapter == wanted) {
        return rig.clone();
    }
    let mut rig = platform_rig(preferred_adapter);
    if rig.gpu_vendor.is_empty() {
        rig.gpu_vendor = vendor_family(&rig.gpu_name);
    }
    known.push((wanted, rig.clone()));
    rig
}

/// Every graphics card games could use, best first: `(name, VRAM in GB)`.
pub fn gpu_adapters() -> Vec<(String, i32)> {
    let mut adapters = platform_adapters();
    adapters.sort_by_key(|(_, memory)| std::cmp::Reverse(*memory));
    adapters
        .into_iter()
        .map(|(name, memory)| (name, vram_gb(memory)))
        .collect()
}

fn vram_gb(bytes: u64) -> i32 {
    (bytes as f64 / (1024.0 * 1024.0 * 1024.0)).round() as i32
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn platform_adapters() -> Vec<(String, u64)> {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_SZ, RegCloseKey, RegEnumKeyExW,
        RegOpenKeyExW, RegQueryValueExW,
    };

    const DISPLAY_CLASS: &str =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn decode_utf16(bytes: &[u8]) -> String {
        let (pairs, _) = bytes.as_chunks::<2>();
        let units: Vec<u16> = pairs
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }
    fn query(hkey: HKEY, name: &str) -> Option<(u32, Vec<u8>)> {
        let name = wide(name);
        let mut kind = 0u32;
        let mut size = 0u32;
        let opened = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if opened != 0 || size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; size as usize + 2];
        let mut actual = size;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buffer.as_mut_ptr(),
                &mut actual,
            )
        };
        (status == 0).then_some((kind, buffer))
    }
    fn u64_from(bytes: &[u8]) -> u64 {
        let mut raw = [0u8; 8];
        let take = bytes.len().min(8);
        raw[..take].copy_from_slice(&bytes[..take]);
        u64::from_le_bytes(raw)
    }

    // The registry also remembers cards that were taken out.
    let present = present_cards();
    let mut adapters: Vec<(String, u64)> = Vec::new();
    let mut subkey = wide(DISPLAY_CLASS);
    let mut root: HKEY = std::ptr::null_mut();
    let status =
        unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut root) };
    if status == 0 && !root.is_null() {
        let mut index = 0u32;
        loop {
            let mut name = [0u16; 128];
            let mut len = name.len() as u32;
            let rc = unsafe {
                RegEnumKeyExW(
                    root,
                    index,
                    name.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if rc != 0 {
                break;
            }
            index += 1;
            let sub = String::from_utf16_lossy(&name[..len as usize]);
            if !sub.chars().all(|c| c.is_ascii_digit())
                || (!present.is_empty() && !present.contains(&sub))
            {
                continue;
            }
            let mut path = wide(&format!("{DISPLAY_CLASS}\\{sub}"));
            let mut card: HKEY = std::ptr::null_mut();
            if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut card) }
                != 0
                || card.is_null()
            {
                continue;
            }
            let driver = query(card, "DriverDesc").and_then(|(kind, bytes)| {
                (kind == REG_SZ).then(|| decode_utf16(&bytes).trim().to_owned())
            });
            let mut memory = 0u64;
            if let Some((_, bytes)) = query(card, "HardwareInformation.qwMemorySize") {
                memory = u64_from(&bytes);
            }
            if memory == 0
                && let Some((kind, bytes)) = query(card, "HardwareInformation.MemorySize")
                && (kind == REG_BINARY || kind == REG_SZ)
            {
                memory = u64_from(&bytes);
            }
            unsafe { RegCloseKey(card) };
            path.clear();
            subkey.clear();
            if let Some(name) = driver
                && !name.is_empty()
                && !name.to_ascii_lowercase().contains("basic display")
                && !adapters
                    .iter()
                    .any(|(existing, _)| existing.eq_ignore_ascii_case(&name))
            {
                adapters.push((name, memory));
            }
        }
        unsafe { RegCloseKey(root) };
    }
    adapters
}

/// The driver numbers ("0000") of the graphics cards that are in this PC and switched on.
///
/// Asks for devices, not for displays: the NVIDIA card of a laptop often drives no screen itself.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn present_cards() -> Vec<String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW,
        CM_Get_Device_ID_ListW, CONFIGFLAG_DISABLED,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let class = wide("{4d36e968-e325-11ce-bfc1-08002be10318}");
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    let mut size = 0u32;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, class.as_ptr(), flags) } != 0 {
        return Vec::new();
    }
    let mut list = vec![0u16; size as usize + 1];
    if unsafe { CM_Get_Device_ID_ListW(class.as_ptr(), list.as_mut_ptr(), size, flags) } != 0 {
        return Vec::new();
    }
    list.split(|unit| *unit == 0)
        .filter(|id| !id.is_empty())
        .filter_map(|id| {
            let key = wide(&format!(
                "SYSTEM\\CurrentControlSet\\Enum\\{}",
                String::from_utf16_lossy(id)
            ));
            let mut config = 0u32;
            let mut size = 4u32;
            unsafe {
                RegGetValueW(
                    HKEY_LOCAL_MACHINE,
                    key.as_ptr(),
                    wide("ConfigFlags").as_ptr(),
                    RRF_RT_REG_DWORD,
                    std::ptr::null_mut(),
                    (&raw mut config).cast(),
                    &mut size,
                )
            };
            let mut driver = [0u16; 128];
            let mut size = std::mem::size_of_val(&driver) as u32;
            let status = unsafe {
                RegGetValueW(
                    HKEY_LOCAL_MACHINE,
                    key.as_ptr(),
                    wide("Driver").as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    driver.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            if status != 0 || config & CONFIGFLAG_DISABLED != 0 {
                return None;
            }
            let end = driver.iter().position(|unit| *unit == 0)?;
            let driver = String::from_utf16_lossy(&driver[..end]);
            Some(driver.rsplit_once('\\')?.1.to_owned())
        })
        .collect()
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn platform_rig(preferred_adapter: Option<&str>) -> Rig {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let adapters = platform_adapters();
    let picked = preferred_adapter
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .and_then(|preferred| {
            adapters
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(preferred))
                .or_else(|| {
                    adapters.iter().find(|(name, _)| {
                        name.to_ascii_lowercase()
                            .contains(&preferred.to_ascii_lowercase())
                    })
                })
        })
        .or_else(|| adapters.iter().max_by_key(|(_, memory)| *memory));

    let gpu_name = picked
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| "Unknown GPU".to_owned());
    let vram_gb = picked.map(|(_, memory)| vram_gb(*memory)).unwrap_or(0);

    let mut memory_status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let ram_gb = if unsafe { GlobalMemoryStatusEx(&mut memory_status) } != 0 {
        (memory_status.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0)).round() as i32
    } else {
        0
    };
    Rig {
        gpu_name,
        gpu_vendor: String::new(),
        vram_gb,
        ram_gb,
    }
}

/// The output of a small query tool, or `None` when it is missing, fails or hangs.
#[cfg(target_os = "linux")]
pub(crate) fn query(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read as _;
    use std::time::{Duration, Instant};
    let mut child = std::process::Command::new(program)
        .args(args)
        // lspci lives in sbin on Fedora, which a desktop-started program does not have on its PATH.
        .env("PATH", crate::proton::tool_path(None))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stdout.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = reader.join().ok()?;
                return status.success().then_some(text);
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// `lspci -vmm` names a card "Navi 33 [Radeon RX 7600]"; the part in brackets is the product.
#[cfg(any(target_os = "linux", test))]
fn lspci_name(text: &str) -> Option<String> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let device = field("Device:")?;
    let vendor = field("Vendor:").unwrap_or("");
    let name = device
        .split_once('[')
        .and_then(|(_, rest)| rest.rsplit_once(']'))
        .map_or(device, |(name, _)| name)
        .trim();
    let lower = name.to_ascii_lowercase();
    let maker = if vendor.contains("AMD") || vendor.contains("ATI") {
        (!lower.starts_with("amd") && !lower.starts_with("radeon")).then_some("AMD")
    } else if vendor.contains("Intel") {
        (!lower.starts_with("intel")).then_some("Intel")
    } else if vendor.contains("NVIDIA") {
        (!lower.starts_with("nvidia")).then_some("NVIDIA")
    } else {
        None
    };
    Some(maker.map_or_else(|| name.to_owned(), |maker| format!("{maker} {name}")))
}

/// `nvidia-smi --query-gpu=name,memory.total --format=csv,noheader,nounits`
#[cfg(any(target_os = "linux", test))]
fn nvidia_adapters(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|line| line.rsplit_once(','))
        .map(|(name, mib)| {
            (
                name.trim().to_owned(),
                mib.trim().parse::<u64>().unwrap_or(0) * 1024 * 1024,
            )
        })
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

#[cfg(target_os = "linux")]
fn platform_adapters() -> Vec<(String, u64)> {
    let mut adapters = query(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ],
    )
    .map(|text| nvidia_adapters(&text))
    .unwrap_or_default();
    let nvidia_known = !adapters.is_empty();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return adapters;
    };
    for entry in entries.filter_map(Result::ok) {
        let file_name = entry.file_name();
        let card = file_name.to_string_lossy();
        if !card
            .strip_prefix("card")
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
        {
            continue;
        }
        let device = entry.path().join("device");
        let read = |name: &str| std::fs::read_to_string(device.join(name)).unwrap_or_default();
        let vendor = match read("vendor").trim().to_ascii_lowercase().as_str() {
            "0x10de" if nvidia_known => continue,
            "0x10de" => "NVIDIA",
            "0x1002" | "0x1022" => "AMD",
            "0x8086" => "Intel",
            _ => continue,
        };
        let vram: u64 = read("mem_info_vram_total").trim().parse().unwrap_or(0);
        let name = read("uevent")
            .lines()
            .find_map(|line| line.strip_prefix("PCI_SLOT_NAME="))
            .and_then(|slot| query("lspci", &["-vmm", "-s", slot.trim()]))
            .and_then(|text| lspci_name(&text))
            .unwrap_or_else(|| format!("{vendor} GPU"));
        adapters.push((name, vram));
    }
    adapters
}

/// A Mac has one chip and one pool of memory for everything.
#[cfg(target_os = "macos")]
fn platform_adapters() -> Vec<(String, u64)> {
    vec![(
        crate::mac::chip_name(),
        u64::from(crate::mac::this_mac().ram_gb) << 30,
    )]
}

#[cfg(target_os = "macos")]
fn platform_rig(_preferred_adapter: Option<&str>) -> Rig {
    let memory = crate::mac::this_mac().ram_gb as i32;
    Rig {
        gpu_name: crate::mac::chip_name(),
        gpu_vendor: "APPLE".to_owned(),
        vram_gb: memory,
        ram_gb: memory,
    }
}

#[cfg(target_os = "linux")]
fn platform_rig(preferred_adapter: Option<&str>) -> Rig {
    let adapters = platform_adapters();
    let wanted = preferred_adapter.unwrap_or("").trim();
    let picked = adapters
        .iter()
        .find(|(name, _)| !wanted.is_empty() && name.eq_ignore_ascii_case(wanted))
        // Without a choice: the card with the most memory, a dedicated one before an Intel chip.
        .or_else(|| {
            adapters
                .iter()
                .max_by_key(|(name, memory)| (*memory, !name.starts_with("Intel")))
        });
    let gpu_name = picked.map_or_else(|| "Unknown GPU".to_owned(), |(name, _)| name.clone());
    let gpu_vendor = vendor_family(&gpu_name);
    let vram_gb = picked.map_or(0, |(_, memory)| vram_gb(*memory));
    let ram_kb: i64 = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|raw| {
            raw.lines()
                .find(|line| line.starts_with("MemTotal:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
        })
        .unwrap_or(0);
    Rig {
        gpu_name,
        gpu_vendor,
        vram_gb,
        ram_gb: (ram_kb as f64 / (1024.0 * 1024.0)).round() as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn only_mac_ports_get_a_score_on_a_mac() {
        let rig = platform_rig(None);
        let windows = row("larp-more-better");
        assert_eq!(fit(&windows, &rig), 0);
        assert_eq!(other_system(&windows), Some("Windows only"));
        let mut mac = row("some-mac-port");
        mac.gpu_labels = vec!["Apple".to_owned()];
        mac.platform = "macos".to_owned();
        mac.recipe = Some(
            serde_json::from_str(r#"{"id":"some-mac-port","run":{"exe":"app/X.app"},"macNeeds":{"chip":1,"macos":15}}"#)
                .unwrap(),
        );
        assert!(fit(&mac, &rig) > 0);
        assert_eq!(other_system(&mac), None);
    }

    #[test]
    fn linux_card_names_come_out_as_products() {
        let amd = "Slot:\t03:00.0\nVendor:\tAdvanced Micro Devices, Inc. [AMD/ATI]\nDevice:\tNavi 33 [Radeon RX 7600]\n";
        assert_eq!(lspci_name(amd).as_deref(), Some("Radeon RX 7600"));
        let nvidia = "Vendor:\tNVIDIA Corporation\nDevice:\tAD104 [GeForce RTX 4070]\n";
        assert_eq!(
            lspci_name(nvidia).as_deref(),
            Some("NVIDIA GeForce RTX 4070")
        );
        assert_eq!(lspci_name(""), None);
        let smi = nvidia_adapters("NVIDIA GeForce RTX 2060, 6144\n");
        assert_eq!(smi, vec![("NVIDIA GeForce RTX 2060".to_owned(), 6 << 30)]);
    }

    fn row(id: &str) -> PortRow {
        PortRow {
            id: id.to_owned(),
            name: id.to_owned(),
            gpu_labels: vec!["NVIDIA".to_owned(), "AMD".to_owned()],
            fps: 28.5,
            render: 0.87,
            story: 0.0,
            stability: 0.0,
            percent: 92.4,
            manual_score: Some(92.4),
            ..Default::default()
        }
    }

    #[cfg(not(target_os = "macos"))] // There, only Mac ports get a score.
    #[test]
    fn larp_more_better_matches_the_wpf_fit() {
        let rig = Rig {
            gpu_name: "RTX 4070".to_owned(),
            gpu_vendor: "NVIDIA".to_owned(),
            vram_gb: 12,
            ram_gb: 32,
        };
        let mut item = row("larp-more-better");
        item.loads = 1.0;
        item.boots = 1.0;
        item.menu = 1.0;
        item.world = 1.0;
        item.playable = 1.0;
        assert_eq!(percent(&item), 92.4);
        assert_eq!(fit(&item, &rig), 90);
        assert_eq!(fit_label(90), "Strong match");
        assert_eq!(percent_text(92.4), "92.4%");
        assert_eq!(percent_text(92.0), "92%");
        assert_eq!(gb_text(11.0), "11");
        assert_eq!(gb_text(11.6), "11.6");
    }

    #[test]
    fn pros_cons_falls_back_to_the_measurements() {
        let rig = Rig {
            gpu_vendor: "NVIDIA".to_owned(),
            ..Default::default()
        };
        let mut item = row("slow-build");
        item.gpu_labels = vec!["AMD".to_owned()];
        item.fps = 10.0;
        item.render = 0.3;
        item.story = 0.2;
        item.stability = 0.4;
        item.percent = 40.0;
        item.playable = 0.0;
        let (_pros, cons) = pros_cons(&item, &rig);
        assert!(cons.iter().any(|line| line.contains("Low frame rate")));
        assert!(cons.iter().any(|line| line.contains("Built for AMD")));
        assert!(cons.iter().any(|line| line.contains("No install recipe")));
    }

    #[test]
    fn native_linux_port_gets_its_fit_floor_on_linux() {
        let rig = Rig {
            gpu_vendor: "AMD".to_owned(),
            ..Default::default()
        };
        let mut pengvin = row("pengvin");
        pengvin.platform = "linux".to_owned();
        pengvin.gpu_labels = vec!["AMD".to_owned()];
        pengvin.fps = 33.7;
        pengvin.linux_fit = 98;
        assert_eq!(native_linux_fit(&pengvin, &rig), Some(98));

        let mut nvidia = rig.clone();
        nvidia.gpu_vendor = "NVIDIA".to_owned();
        assert_eq!(native_linux_fit(&pengvin, &nvidia), None);

        let mut proton = row("vodka");
        proton.platform.clear();
        proton.linux_fit = 97;
        assert_eq!(native_linux_fit(&proton, &rig), None);
    }

    #[cfg(not(target_os = "macos"))] // There, only Mac ports get a score.
    #[test]
    fn wrong_vendor_drops_the_fit() {
        let rig = Rig {
            gpu_vendor: "NVIDIA".to_owned(),
            ..Default::default()
        };
        let mut item = row("amd-only");
        item.gpu_labels = vec!["AMD".to_owned()];
        assert_eq!(fit(&item, &rig), 61);
        assert!(fit_reason(&item, &rig, 61).contains("AMD-only build on your NVIDIA card"));
    }

    #[test]
    fn groundwork_counts_for_the_progress_percent() {
        let mut item = row("groundwork-only");
        item.manual_score = None;
        item.percent = 0.0;
        item.fps = 0.0;
        item.groundwork = Some(crate::ports::Groundwork {
            loader: 1.0,
            shaders: 1.0,
            graphics: 1.0,
            proven: 1.0,
        });
        assert_eq!(percent(&item), 10.0);
        item.groundwork = Some(crate::ports::Groundwork {
            loader: 0.5,
            shaders: 0.0,
            graphics: 0.0,
            proven: 0.0,
        });
        assert_eq!(percent(&item), 1.0);
    }

    #[test]
    fn unknown_gpu_is_not_treated_as_a_wrong_vendor() {
        let rig = Rig {
            gpu_name: "Unknown GPU".to_owned(),
            gpu_vendor: vendor_family("Unknown GPU"),
            ..Default::default()
        };
        assert_eq!(rig.gpu_vendor, "UNKNOWN");
        let mut item = row("nvidia-only");
        item.gpu_labels = vec!["NVIDIA".to_owned()];
        assert!(!wrong_vendor(&item, &rig));
    }

    #[cfg(not(target_os = "macos"))] // There, only Mac ports get a score.
    #[test]
    fn fit_reason_adds_hardware_note_and_linux_suffix() {
        let rig = Rig {
            gpu_vendor: "NVIDIA".to_owned(),
            vram_gb: 6,
            ram_gb: 32,
            ..Default::default()
        };
        let mut item = row("slow");
        item.gpu_labels = vec!["NVIDIA".to_owned()];
        let reason = fit_reason(&item, &rig, 50);
        assert!(reason.contains("under the 8 GB"), "{reason}");
        if cfg!(target_os = "linux") {
            item.platform = "linux".to_owned();
            assert!(fit_reason(&item, &rig, 50).contains("native Linux build"));
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod card_tests {
    /// A card that is switched on is found by its device, also when no screen hangs on it.
    #[test]
    fn cards_are_found_by_device() {
        for driver in super::present_cards() {
            assert!(driver.len() == 4 && driver.chars().all(|c| c.is_ascii_digit()));
        }
        println!("{:?} {:?}", super::present_cards(), super::gpu_adapters());
    }
}
