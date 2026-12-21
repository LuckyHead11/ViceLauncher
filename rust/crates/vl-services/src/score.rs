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
    } else {
        text
    }
}

/// Progress toward a finished port, 0..100, using the tracker's own model.
pub fn percent(row: &PortRow) -> f64 {
    if let Some(manual) = row.manual_score {
        return clamp(manual, 0.0, 100.0);
    }
    let mut score = 0.0_f64;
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

/// Whether this build can run on this PC (Score.SupportedHere).
pub fn supported_here(row: &PortRow, rig: &Rig, windows: bool) -> bool {
    if windows && row.platform.eq_ignore_ascii_case("linux") {
        return false;
    }
    !wrong_vendor(row, rig)
}

/// 0..100: how well this build is likely to behave on the machine it runs on.
pub fn fit(row: &PortRow, rig: &Rig) -> i32 {
    if row.fps <= 0.0 && row.playable < 1.0 {
        return 0;
    }
    if cfg!(target_os = "windows") && row.platform.eq_ignore_ascii_case("linux") {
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
    let _ = fit;
    reason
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
    let mut rig = platform_rig(preferred_adapter);
    if rig.gpu_vendor.is_empty() {
        rig.gpu_vendor = vendor_family(&rig.gpu_name);
    }
    rig
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn platform_rig(preferred_adapter: Option<&str>) -> Rig {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_SZ, RegCloseKey, RegEnumKeyExW,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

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
            if !sub.chars().all(|c| c.is_ascii_digit()) {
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
    let vram_gb = picked
        .map(|(_, memory)| (*memory as f64 / (1024.0 * 1024.0 * 1024.0)).round() as i32)
        .unwrap_or(0);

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

#[cfg(target_os = "linux")]
fn platform_rig(_preferred_adapter: Option<&str>) -> Rig {
    let mut gpu_name = String::new();
    let mut gpu_vendor = String::new();
    let mut vram_gb = 0;
    let mut candidates = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.filter_map(Result::ok) {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy().into_owned();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let device = entry.path().join("device");
            let vendor_raw = std::fs::read_to_string(device.join("vendor")).unwrap_or_default();
            let vendor = match vendor_raw.trim().to_ascii_lowercase().as_str() {
                "0x10de" => "NVIDIA",
                "0x1002" => "AMD",
                "0x8086" => "INTEL",
                _ => continue,
            };
            let vram_bytes: u64 = std::fs::read_to_string(device.join("mem_info_vram_total"))
                .ok()
                .and_then(|raw| raw.trim().parse().ok())
                .unwrap_or(0);
            candidates.push((vendor, vram_bytes));
        }
    }
    if let Some((vendor, vram)) = candidates.iter().max_by_key(|(_, bytes)| *bytes) {
        gpu_vendor = (*vendor).to_owned();
        gpu_name = gpu_vendor.clone();
        vram_gb = (*vram as f64 / (1024.0 * 1024.0 * 1024.0)).round() as i32;
    }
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
}
