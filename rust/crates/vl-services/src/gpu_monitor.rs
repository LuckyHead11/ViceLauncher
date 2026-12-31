//! Per-vendor GPU readings on Linux for the live console: how busy the card is and how much
//! VRAM it uses. Windows reads its numbers from performance counters and macOS from its own
//! helper; on Linux every manufacturer exposes its numbers somewhere else, so each one gets a
//! backend of its own.
//!
//! * NVIDIA — `nvidia-smi`, which can take a few hundred milliseconds, polled on its own thread
//!   so a slow driver call never delays the console sampler. `sample()` hands out the latest
//!   finished reading.
//! * AMD — the amdgpu sysfs files (`gpu_busy_percent`, `mem_info_vram_used`,
//!   `mem_info_vram_total`), read straight from the card with the most VRAM.
//!
//! Adding a manufacturer (Intel, for example) means one new `Backend` variant plus the code that
//! reads its numbers, and one arm in `detect()`. Nothing in the console changes.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const MIB: u64 = 1024 * 1024;
const DRM_ROOT: &str = "/sys/class/drm";
/// PCI vendor ids, as the `vendor` file next to a drm card writes them.
const VENDOR_AMD: [&str; 2] = ["0x1002", "0x1022"];

/// One reading of the card: utilisation in percent, VRAM used and total in bytes.
#[derive(Clone, Copy, Debug)]
pub struct GpuReading {
    pub percent: f64,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
}

/// The manufacturer whose card this PC reports through. One variant per vendor.
enum Backend {
    Nvidia(Nvidia),
    Amd(Amd),
    None,
}

/// The console sampler's view of the GPU: `detect()` once at session start, `sample()` every
/// second afterwards.
pub struct GpuMonitor {
    backend: Backend,
    stop: Arc<AtomicBool>,
}

impl GpuMonitor {
    /// NVIDIA first: its driver names the card the game will really render on, which the sysfs
    /// scan cannot tell from an integrated chip. AMD second. Otherwise no readings.
    pub fn detect() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let backend = Nvidia::start(Arc::clone(&stop))
            .map(Backend::Nvidia)
            .or_else(|| Amd::find().map(Backend::Amd))
            .unwrap_or(Backend::None);
        Self { backend, stop }
    }

    /// Whether this PC's card can be read at all. The console says so when it cannot.
    pub fn is_supported(&self) -> bool {
        !matches!(self.backend, Backend::None)
    }

    /// The latest reading, or `None` when no vendor answers (or has not answered yet).
    pub fn sample(&self) -> Option<GpuReading> {
        match &self.backend {
            Backend::Nvidia(nvidia) => nvidia.latest(),
            Backend::Amd(amd) => amd.sample(),
            Backend::None => None,
        }
    }
}

impl Drop for GpuMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

// -------------------------------------------------------------------------------------- nvidia

struct Nvidia {
    latest: Arc<Mutex<Option<GpuReading>>>,
}

impl Nvidia {
    /// Proves the driver answers with one query, then keeps a thread refreshing every second.
    fn start(stop: Arc<AtomicBool>) -> Option<Self> {
        let first = query()?;
        let latest = Arc::new(Mutex::new(Some(first)));
        let shared = Arc::clone(&latest);
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_secs(1));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                if let Some(reading) = query()
                    && let Ok(mut guard) = shared.lock()
                {
                    *guard = Some(reading);
                }
            }
        });
        Some(Self { latest })
    }

    fn latest(&self) -> Option<GpuReading> {
        self.latest.lock().ok().and_then(|guard| *guard)
    }
}

fn query() -> Option<GpuReading> {
    let text = crate::score::query(
        "nvidia-smi",
        &[
            "--query-gpu=utilization.gpu,memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ],
    )?;
    parse_nvidia(&text)
}

/// One card per line: `utilization, used MiB, total MiB`. With several cards the one with the
/// most memory is the one games render on, the same pick the fit score makes. Lines the driver
/// could not fill ("[N/A]") are skipped.
fn parse_nvidia(text: &str) -> Option<GpuReading> {
    let mut best: Option<GpuReading> = None;
    for line in text.lines() {
        let mut cells = line.split(',').map(str::trim);
        let (Some(util), Some(used), Some(total)) = (cells.next(), cells.next(), cells.next())
        else {
            continue;
        };
        let (Ok(util), Ok(used), Ok(total)) = (
            util.parse::<f64>(),
            used.parse::<u64>(),
            total.parse::<u64>(),
        ) else {
            continue;
        };
        let reading = GpuReading {
            percent: util.clamp(0.0, 100.0),
            vram_used_bytes: used.saturating_mul(MIB),
            vram_total_bytes: total.saturating_mul(MIB),
        };
        if best.is_none_or(|current| reading.vram_total_bytes > current.vram_total_bytes) {
            best = Some(reading);
        }
    }
    best
}

// ----------------------------------------------------------------------------------------- amd

struct Amd {
    device: PathBuf,
}

impl Amd {
    /// The amdgpu card with the most VRAM: the one games render on.
    fn find() -> Option<Self> {
        let mut best: Option<(u64, PathBuf)> = None;
        for entry in fs::read_dir(DRM_ROOT).ok()?.filter_map(Result::ok) {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Some(card) = name.strip_prefix("card") else {
                continue;
            };
            if card.is_empty() || !card.bytes().all(|byte| byte.is_ascii_digit()) {
                continue;
            }
            let device = entry.path().join("device");
            if !is_amd(&device) {
                continue;
            }
            let vram: u64 = read_file(&device.join("mem_info_vram_total"))
                .trim()
                .parse()
                .unwrap_or(0);
            if best.as_ref().is_none_or(|(best_vram, _)| vram > *best_vram) {
                best = Some((vram, device));
            }
        }
        best.map(|(_, device)| Self { device })
    }

    fn sample(&self) -> Option<GpuReading> {
        read_amd(&self.device)
    }
}

fn is_amd(device: &Path) -> bool {
    let vendor = read_file(&device.join("vendor"));
    VENDOR_AMD.contains(&vendor.trim().to_ascii_lowercase().as_str())
}

/// The card's numbers, zero where a file is missing or unreadable: a stale kernel file shows as
/// idle rather than breaking the whole card.
fn read_amd(device: &Path) -> Option<GpuReading> {
    let number = |name: &str| {
        read_file(&device.join(name))
            .trim()
            .parse::<u64>()
            .unwrap_or(0)
    };
    Some(GpuReading {
        percent: (number("gpu_busy_percent") as f64).clamp(0.0, 100.0),
        vram_used_bytes: number("mem_info_vram_used"),
        vram_total_bytes: number("mem_info_vram_total"),
    })
}

fn read_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_lines_parse_and_the_biggest_card_wins() {
        let text = "42, 1024, 8192\nN/A, [N/A], [N/A]\n13, 2048, 24576\n";
        let reading = parse_nvidia(text).expect("a card answered");
        assert!((reading.percent - 13.0).abs() < 1e-9);
        assert_eq!(reading.vram_used_bytes, 2048 * MIB);
        assert_eq!(reading.vram_total_bytes, 24576 * MIB);
        assert!(parse_nvidia("").is_none());
        assert!(parse_nvidia("garbage\n").is_none());
        assert!(parse_nvidia("[N/A], [N/A], [N/A]\n").is_none());
    }

    #[test]
    fn amd_files_read_straight_from_sysfs() {
        let dir = std::env::temp_dir().join(format!("vl-gpu-monitor-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        fs::write(dir.join("gpu_busy_percent"), "42\n").expect("busy file");
        fs::write(dir.join("mem_info_vram_used"), "1073741824\n").expect("used file");
        fs::write(dir.join("mem_info_vram_total"), "8589934592\n").expect("total file");
        fs::write(dir.join("vendor"), "0x1002\n").expect("vendor file");
        assert!(is_amd(&dir));
        fs::write(dir.join("vendor"), "0x8086\n").expect("vendor file");
        assert!(!is_amd(&dir));
        let reading = read_amd(&dir).expect("an amdgpu card");
        assert!((reading.percent - 42.0).abs() < 1e-9);
        assert_eq!(reading.vram_used_bytes, 1_073_741_824);
        assert_eq!(reading.vram_total_bytes, 8_589_934_592);
        fs::remove_dir_all(&dir).ok();
    }

    /// On a machine with a real card, detection finds the vendor and the backend answers with
    /// a live reading. Skipped in CI; run locally with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn detect_finds_a_real_card_when_one_is_present() {
        let monitor = GpuMonitor::detect();
        if !monitor.is_supported() {
            return; // No NVIDIA driver and no amdgpu card on this machine.
        }
        let reading = monitor.sample().expect("the backend answers");
        assert!(
            (0.0..=100.0).contains(&reading.percent),
            "{}",
            reading.percent
        );
        assert!(
            reading.vram_total_bytes > 0,
            "total VRAM {}",
            reading.vram_total_bytes
        );
    }
}
