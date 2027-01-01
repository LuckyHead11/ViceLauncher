//! Live port console + session metrics recorder.
//!
//! Mirrors the WPF client's ConsoleWindow + SessionRecorder + Sessions (parser, stats, store):
//! every output line is kept (bounded) with warning/error counts, frame-rate lines and the game
//! window title are parsed into samples, CPU/RAM/GPU/VRAM and the process tree memory are sampled
//! once a second, and on exit a session report is written to `<local_root>/sessions/<port>/`.

use regex::Regex;
use serde::Serialize;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessesToUpdate, System};
use vl_core::settings::Settings;

const MAX_LINES: usize = 1000;
const HISTORY: usize = 120;
const MAX_TRACKED_FPS: f64 = 500.0;
/// Minutes at the start of a session that no figure counts: loading, menus and shaders.
pub const SKIP_MINUTES: i64 = 10;
/// The setting that changes it.
pub const SKIP_SETTING: &str = "sessionSkipMinutes";
const KEEP_REPORTS_PER_PORT: usize = 20;
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const BAND_LABELS: [&str; 7] = ["<15", "15-20", "20-25", "25-30", "30-40", "40-60", "60+"];
const NOTE_SUBJECTS: [&str; 12] = [
    "dlss",
    "fsr",
    "xess",
    "frame generation",
    "settings",
    "resolution",
    "swap chain",
    "adapter",
    "upscaler",
    "hdr",
    "frame interval",
    "present budget",
];

#[derive(Clone, Debug, Default)]
pub struct ConsoleSnapshot {
    pub port_id: String,
    pub port_name: String,
    pub running: bool,
    pub finished: bool,
    pub stopped: bool,
    pub exit_code: i32,
    pub status: String,
    pub elapsed_seconds: f64,
    pub started_iso: String,
    pub started_clock: String,
    pub build: String,
    pub gpu: String,
    pub cpu: String,
    pub lines: Vec<String>,
    pub fps_samples: Vec<f64>,
    /// Generated frames a second beside each of `fps_samples`.
    pub generated_samples: Vec<f64>,
    pub generated_current: f64,
    pub generated_avg: f64,
    pub fps_current: f64,
    pub fps_max: f64,
    pub fps_avg: f64,
    pub fps_median: f64,
    pub fps_low1: f64,
    pub fps_low5: f64,
    pub frames: i64,
    pub measured_seconds: f64,
    pub bands: Vec<(String, f64)>,
    pub cpu_percent: f64,
    pub cpu_avg: f64,
    pub cpu_peak: f64,
    pub gpu_percent: f64,
    pub gpu_avg: f64,
    pub gpu_peak: f64,
    /// False when the OS has no way to read the GPU (Linux without a supported vendor).
    pub gpu_measured: bool,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_percent_avg: f64,
    pub ram_percent_peak: f64,
    pub ram_used_peak_gb: f64,
    pub vram_used_gb: f64,
    pub vram_total_gb: f64,
    pub vram_percent_avg: f64,
    pub vram_percent_peak: f64,
    pub vram_used_peak_gb: f64,
    pub game_memory_bytes: u64,
    pub game_memory_peak_bytes: u64,
    pub line_count: usize,
    pub warn_count: usize,
    pub error_count: usize,
    pub cpu_history: Vec<f64>,
    pub gpu_history: Vec<f64>,
    pub ram_history: Vec<f64>,
    pub vram_history: Vec<f64>,
}

#[derive(Clone, Debug)]
struct FrameSample {
    at: f64,
    fps: f64,
    low5: Option<f64>,
    low1: Option<f64>,
    /// Frames a second that frame generation adds to `fps`.
    generated: f64,
    frames: i64,
}

#[derive(Clone, Debug)]
struct SystemSample {
    at: f64,
    cpu: f64,
    ram: f64,
    vram: f64,
}

#[derive(Clone, Debug, Default)]
struct BandRow {
    label: String,
    seconds: f64,
    percent: f64,
}

#[derive(Clone, Debug, Default)]
struct StatsResult {
    avg_fps: f64,
    median_fps: f64,
    low5_fps: f64,
    low1_fps: f64,
    generated_fps: f64,
    measured_seconds: f64,
    frames: i64,
    whole_session: bool,
    bands: Vec<BandRow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SampleOut {
    at: f64,
    fps: f64,
    low5: Option<f64>,
    low1: Option<f64>,
    generated: f64,
    frames: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemOut {
    at: f64,
    cpu: f64,
    ram: f64,
    vram: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BandOut {
    label: String,
    seconds: f64,
    percent: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportOut<'a> {
    id: &'a str,
    port_id: &'a str,
    port_name: &'a str,
    build: &'a str,
    gpu: &'a str,
    machine: String,
    started: &'a str,
    seconds: f64,
    measured_seconds: f64,
    skip_seconds: f64,
    avg_fps: f64,
    median_fps: f64,
    low5_fps: f64,
    low1_fps: f64,
    generated_fps: f64,
    frames: i64,
    peak_working_set: i64,
    peak_paged: i64,
    peak_ram_percent: f64,
    peak_vram_gb: f64,
    avg_cpu_percent: f64,
    exit_code: i32,
    bands: Vec<BandOut>,
    samples: Vec<SampleOut>,
    system_samples: Vec<SystemOut>,
    frame_source: &'a str,
    whole_session: bool,
    build_notes: &'a [String],
    shots: Vec<String>,
    shot_seconds: Vec<f64>,
}

/// Where a port that writes its figures to a file instead of its log puts them, in the port's
/// log folder.
pub(crate) const LIVE_FILE: &str = "live.json";

struct Recorder {
    local_root: PathBuf,
    port_id: String,
    port_name: String,
    build: String,
    gpu: String,
    report_gpu: String,
    cpu: String,
    skip_seconds: f64,
    session_reports: bool,
    session_system: bool,
    started: Instant,
    started_iso: String,
    started_clock: String,
    report_id: String,
    running: bool,
    finished: bool,
    stopped: bool,
    stopping: bool,
    exit_code: i32,
    status: String,
    pid: Option<u32>,
    elapsed_at_finish: Option<f64>,
    lines: VecDeque<String>,
    line_count: usize,
    warn_count: usize,
    error_count: usize,
    samples: Vec<FrameSample>,
    fps_current: f64,
    fps_max: f64,
    fps_history: VecDeque<f64>,
    generated_history: VecDeque<f64>,
    measure_frames: bool,
    /// When the launcher last read frames itself.
    measured_at: Option<f64>,
    /// The last frame rate the port gave, and when.
    said: Option<(f64, f64)>,
    build_notes: Vec<String>,
    cpu_percent: f64,
    cpu_sum: f64,
    cpu_n: u32,
    cpu_peak: f64,
    gpu_percent: f64,
    gpu_sum: f64,
    gpu_n: u32,
    gpu_peak: f64,
    /// False while this OS cannot read the card; the console says so instead of showing 0%.
    gpu_measured: bool,
    ram_used_gb: f64,
    ram_total_gb: f64,
    ram_percent: f64,
    ram_percent_sum: f64,
    ram_n: u32,
    ram_percent_peak: f64,
    ram_used_peak_gb: f64,
    vram_used_gb: f64,
    vram_total_gb: f64,
    vram_percent: f64,
    vram_percent_sum: f64,
    vram_n: u32,
    vram_percent_peak: f64,
    vram_used_peak_gb: f64,
    game_memory_bytes: u64,
    peak_working_set: u64,
    cpu_history: VecDeque<f64>,
    gpu_history: VecDeque<f64>,
    ram_history: VecDeque<f64>,
    vram_history: VecDeque<f64>,
    system_samples: Vec<SystemSample>,
    report_peak_ram_percent: f64,
    report_peak_vram_gb: f64,
    report_cpu_total: f64,
    report_cpu_n: u32,
    /// Seconds between screenshots; `None` when they are off.
    shot_interval: Option<f64>,
    shot_width: u32,
    last_shot_at: f64,
    shots: Vec<String>,
    shot_seconds: Vec<f64>,
    alive: Arc<AtomicBool>,
    live_file: PathBuf,
    /// When the figures last read were written.
    live_at: u64,
}

fn global() -> &'static Mutex<Option<Recorder>> {
    static GLOBAL: OnceLock<Mutex<Option<Recorder>>> = OnceLock::new();
    GLOBAL.get_or_init(|| Mutex::new(None))
}

// ------------------------------------------------------------------------------------- public API

pub fn snapshot() -> Option<ConsoleSnapshot> {
    let guard = global().lock().ok()?;
    let state = guard.as_ref()?;
    let elapsed = state.elapsed_seconds();
    let live = compute_stats(&state.samples, elapsed, 0.0);
    let bands = if state.samples.is_empty() {
        Vec::new()
    } else {
        live.bands
            .iter()
            .map(|band| (band.label.clone(), band.percent))
            .collect()
    };
    Some(ConsoleSnapshot {
        port_id: state.port_id.clone(),
        port_name: state.port_name.clone(),
        running: state.running,
        finished: state.finished,
        stopped: state.stopped,
        exit_code: state.exit_code,
        status: state.status.clone(),
        elapsed_seconds: elapsed,
        started_iso: state.started_iso.clone(),
        started_clock: state.started_clock.clone(),
        build: state.build.clone(),
        gpu: state.gpu.clone(),
        cpu: state.cpu.clone(),
        lines: state.lines.iter().cloned().collect(),
        fps_samples: state.fps_history.iter().copied().collect(),
        generated_samples: state.generated_history.iter().copied().collect(),
        generated_current: state.samples.last().map_or(0.0, |sample| sample.generated),
        generated_avg: live.generated_fps,
        fps_current: state.fps_current,
        fps_max: state.fps_max,
        fps_avg: live.avg_fps,
        fps_median: live.median_fps,
        fps_low1: live.low1_fps,
        fps_low5: live.low5_fps,
        frames: live.frames,
        measured_seconds: live.measured_seconds,
        bands,
        cpu_percent: state.cpu_percent,
        cpu_avg: average(state.cpu_sum, state.cpu_n),
        cpu_peak: state.cpu_peak,
        gpu_percent: state.gpu_percent,
        gpu_avg: average(state.gpu_sum, state.gpu_n),
        gpu_peak: state.gpu_peak,
        gpu_measured: state.gpu_measured,
        ram_used_gb: state.ram_used_gb,
        ram_total_gb: state.ram_total_gb,
        ram_percent_avg: average(state.ram_percent_sum, state.ram_n),
        ram_percent_peak: state.ram_percent_peak,
        ram_used_peak_gb: state.ram_used_peak_gb,
        vram_used_gb: state.vram_used_gb,
        vram_total_gb: state.vram_total_gb,
        vram_percent_avg: average(state.vram_percent_sum, state.vram_n),
        vram_percent_peak: state.vram_percent_peak,
        vram_used_peak_gb: state.vram_used_peak_gb,
        game_memory_bytes: state.game_memory_bytes,
        game_memory_peak_bytes: state.peak_working_set,
        line_count: state.line_count,
        warn_count: state.warn_count,
        error_count: state.error_count,
        cpu_history: state.cpu_history.iter().copied().collect(),
        gpu_history: state.gpu_history.iter().copied().collect(),
        ram_history: state.ram_history.iter().copied().collect(),
        vram_history: state.vram_history.iter().copied().collect(),
    })
}

/// Stops the running port through the installer's stop path and records that the player stopped it.
pub fn stop() -> Result<String, String> {
    let port_id = {
        let guard = global()
            .lock()
            .map_err(|_| "console session unavailable".to_owned())?;
        match guard.as_ref() {
            Some(state) if state.running && !state.finished => state.port_id.clone(),
            _ => return Err("no console session".to_owned()),
        }
    };
    crate::install::stop(&port_id)
}

/// True while a port is running and its console session is live.
pub fn active() -> bool {
    global()
        .lock()
        .map(|guard| {
            guard
                .as_ref()
                .is_some_and(|state| state.running && !state.finished)
        })
        .unwrap_or(false)
}

// ----------------------------------------------------------------------------- launch lifecycle

/// Starts a fresh session for a port launch. A previous finished/failed session is dropped.
#[allow(clippy::too_many_arguments)]
pub(crate) fn begin(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    port_name: &str,
    build: &str,
    gpu: &str,
    report_gpu: &str,
    cpu: &str,
    ram_total_gb: f64,
    vram_total_gb: f64,
) {
    let alive = Arc::new(AtomicBool::new(true));
    let started_iso = crate::store::now_iso();
    let digits: String = started_iso.chars().filter(char::is_ascii_digit).collect();
    // Report ids use the UTC clock (store::now_iso); switch to local time if the
    // report list must match the Windows client's local-time ids exactly.
    let report_id = if digits.len() >= 14 {
        format!("{}-{}", &digits[0..8], &digits[8..14])
    } else {
        crate::store::now_unix().to_string()
    };
    let started_clock = crate::store::local_iso(crate::store::now_unix())
        .get(11..19)
        .unwrap_or("")
        .to_owned();
    let recorder = Recorder {
        local_root: local_root.to_path_buf(),
        port_id: port_id.trim().to_owned(),
        port_name: port_name.to_owned(),
        build: build.trim().to_owned(),
        gpu: gpu.trim().to_owned(),
        report_gpu: report_gpu.trim().to_owned(),
        cpu: cpu.trim().to_owned(),
        skip_seconds: settings.integer(SKIP_SETTING, SKIP_MINUTES).max(0) as f64 * 60.0,
        session_reports: settings.boolean("sessionReports", true),
        session_system: settings.boolean("sessionSystem", true),
        started: Instant::now(),
        started_iso,
        started_clock,
        report_id,
        running: true,
        finished: false,
        stopped: false,
        stopping: false,
        exit_code: 0,
        status: "Starting…".to_owned(),
        pid: None,
        elapsed_at_finish: None,
        lines: VecDeque::new(),
        line_count: 0,
        warn_count: 0,
        error_count: 0,
        samples: Vec::new(),
        fps_current: 0.0,
        fps_max: 60.0,
        fps_history: VecDeque::new(),
        generated_history: VecDeque::new(),
        measure_frames: settings.boolean(crate::frames::SETTING, true),
        measured_at: None,
        said: None,
        build_notes: Vec::new(),
        cpu_percent: 0.0,
        cpu_sum: 0.0,
        cpu_n: 0,
        cpu_peak: 0.0,
        gpu_percent: 0.0,
        gpu_sum: 0.0,
        gpu_n: 0,
        gpu_peak: 0.0,
        gpu_measured: false,
        ram_used_gb: 0.0,
        ram_total_gb: ram_total_gb.max(0.0),
        ram_percent: 0.0,
        ram_percent_sum: 0.0,
        ram_n: 0,
        ram_percent_peak: 0.0,
        ram_used_peak_gb: 0.0,
        vram_used_gb: 0.0,
        vram_total_gb: vram_total_gb.max(0.0),
        vram_percent: 0.0,
        vram_percent_sum: 0.0,
        vram_n: 0,
        vram_percent_peak: 0.0,
        vram_used_peak_gb: 0.0,
        game_memory_bytes: 0,
        peak_working_set: 0,
        cpu_history: VecDeque::new(),
        gpu_history: VecDeque::new(),
        ram_history: VecDeque::new(),
        vram_history: VecDeque::new(),
        system_samples: Vec::new(),
        report_peak_ram_percent: 0.0,
        report_peak_vram_gb: 0.0,
        report_cpu_total: 0.0,
        report_cpu_n: 0,
        shot_interval: (settings.boolean("sessionReports", true)
            && settings.boolean("sessionScreenshots", true))
        .then(|| crate::session_shots::interval_minutes(settings) * 60.0),
        shot_width: crate::session_shots::kept_width(settings),
        last_shot_at: 0.0,
        shots: Vec::new(),
        shot_seconds: Vec::new(),
        alive: alive.clone(),
        live_file: crate::store::logs_dir(local_root, settings, port_id.trim()).join(LIVE_FILE),
        live_at: 0,
    };
    if let Ok(mut guard) = global().lock() {
        if let Some(previous) = guard.as_mut() {
            previous.alive.store(false, Ordering::SeqCst);
        }
        *guard = Some(recorder);
    }
    spawn_sampler(alive);
}

/// Records the launched process id; its process tree is what the sampler follows.
pub(crate) fn attach(pid: u32) {
    if let Ok(mut guard) = global().lock()
        && let Some(state) = guard.as_mut()
        && !state.finished
    {
        state.pid = Some(pid);
        if !state.stopping {
            state.status = "Running.".to_owned();
        }
    }
}

/// Feeds one output line into the console buffer, counters and frame parser.
pub(crate) fn feed_line(raw: &str) {
    let clean = strip_ansi(raw).trim_end().to_owned();
    let Ok(mut guard) = global().lock() else {
        return;
    };
    let Some(state) = guard.as_mut() else {
        return;
    };
    state.line_count += 1;
    if error_regex().is_match(&clean) {
        state.error_count += 1;
    } else if warn_regex().is_match(&clean) {
        state.warn_count += 1;
    }
    if state.lines.len() >= MAX_LINES {
        state.lines.pop_front();
    }
    state.lines.push_back(clean.clone());
    if let Some(status) = hold_status(&clean)
        && !state.stopping
    {
        state.status = status.to_owned();
    }
    let at = state.started.elapsed().as_secs_f64();
    if let Some(sample) = parse_line(&clean, at) {
        state.push_said(sample);
    } else if let Some(note) = build_note(&clean)
        && state.build_notes.len() < 12
        && !state
            .build_notes
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&note))
    {
        state.build_notes.push(note);
    }
}

/// Some ports ignore every button until their shaders are made, which looks like a broken
/// controller. Says so while it lasts.
fn hold_status(line: &str) -> Option<&'static str> {
    if line.contains("the player is held until") && line.ends_with("on=true") {
        Some("The port is building shaders. Its buttons do nothing until it is done.")
    } else if line.contains("the player gets control") {
        Some("Shaders are ready. The controller works now.")
    } else {
        None
    }
}

/// Marks the session as being stopped by the player (before the process is killed).
pub(crate) fn mark_stopping(port_id: &str) {
    if let Ok(mut guard) = global().lock()
        && let Some(state) = guard.as_mut()
        && state.running
        && !state.finished
        && state.port_id.eq_ignore_ascii_case(port_id.trim())
    {
        state.stopping = true;
        state.status = "Stopping…".to_owned();
    }
}

/// Undoes [`mark_stopping`] when the stop request failed.
pub(crate) fn clear_stopping(port_id: &str) {
    if let Ok(mut guard) = global().lock()
        && let Some(state) = guard.as_mut()
        && state.stopping
        && state.running
        && !state.finished
        && state.port_id.eq_ignore_ascii_case(port_id.trim())
    {
        state.stopping = false;
        state.status = "Running.".to_owned();
    }
}

/// Finalizes the session: computes the stats, writes the report and freezes the snapshot.
pub(crate) fn finish(exit_code: i32) {
    let Ok(mut guard) = global().lock() else {
        return;
    };
    let Some(state) = guard.as_mut() else {
        return;
    };
    if state.finished {
        return;
    }
    state.alive.store(false, Ordering::SeqCst);
    state.running = false;
    state.finished = true;
    let elapsed = state.started.elapsed().as_secs_f64();
    state.elapsed_at_finish = Some(elapsed);
    let code = if state.stopping { -1 } else { exit_code };
    state.exit_code = code;
    state.stopped = state.stopping;
    state.status = if state.stopping {
        "Stopped.".to_owned()
    } else if code == 0 {
        "Process exited.".to_owned()
    } else {
        format!("Process exited with code {code}.")
    };
    state.write_report(elapsed, code);
    drop(guard);
    #[cfg(target_os = "windows")]
    crate::frames::stop();
}

// -------------------------------------------------------------------------------------- recorder

impl Recorder {
    fn elapsed_seconds(&self) -> f64 {
        self.elapsed_at_finish
            .unwrap_or_else(|| self.started.elapsed().as_secs_f64())
    }

    /// What the port says about itself. It counts only while the launcher reads no frames.
    fn push_said(&mut self, sample: FrameSample) {
        self.said = Some((sample.at, sample.fps));
        if self.measured_at.is_none_or(|at| sample.at - at > 5.0) {
            self.push_sample(sample);
        }
    }

    fn push_measured(&mut self, reading: crate::frames::Reading, at: f64) {
        if reading.fps + reading.generated > MAX_TRACKED_FPS {
            return;
        }
        self.measured_at = Some(at);
        self.push_sample(FrameSample {
            at,
            fps: reading.fps,
            low5: reading.low5,
            low1: reading.low1,
            generated: reading.generated,
            frames: reading.frames,
        });
    }

    fn push_sample(&mut self, sample: FrameSample) {
        let fps = sample.fps;
        self.fps_current = fps;
        push_history(&mut self.fps_history, fps);
        push_history(&mut self.generated_history, sample.generated);
        // Let the scale grow with the build: 30, 60, 120 and above all use their own ceiling.
        let ceiling = (((fps + sample.generated) * 1.2 / 30.0).ceil() * 30.0).max(60.0);
        if ceiling > self.fps_max {
            self.fps_max = ceiling;
        }
        self.samples.push(sample);
    }

    fn apply_metrics(&mut self, metrics: &Metrics) {
        self.cpu_percent = metrics.cpu;
        self.cpu_sum += metrics.cpu;
        self.cpu_n += 1;
        self.cpu_peak = self.cpu_peak.max(metrics.cpu);
        push_history(&mut self.cpu_history, metrics.cpu);

        self.gpu_percent = metrics.gpu_percent;
        self.gpu_measured = metrics.gpu_supported;
        self.gpu_sum += metrics.gpu_percent;
        self.gpu_n += 1;
        self.gpu_peak = self.gpu_peak.max(metrics.gpu_percent);
        push_history(&mut self.gpu_history, metrics.gpu_percent);

        if metrics.ram_total_gb > 0.0 {
            self.ram_total_gb = metrics.ram_total_gb;
        }
        self.ram_used_gb = metrics.ram_used_gb;
        let ram_pct = if self.ram_total_gb > 0.0 {
            metrics.ram_used_gb * 100.0 / self.ram_total_gb
        } else {
            0.0
        };
        self.ram_percent = ram_pct;
        self.ram_percent_sum += ram_pct;
        self.ram_n += 1;
        self.ram_percent_peak = self.ram_percent_peak.max(ram_pct);
        self.ram_used_peak_gb = self.ram_used_peak_gb.max(metrics.ram_used_gb);
        push_history(&mut self.ram_history, ram_pct);

        self.vram_used_gb = metrics.vram_used_gb;
        let vram_pct = if self.vram_total_gb > 0.0 {
            metrics.vram_used_gb * 100.0 / self.vram_total_gb
        } else {
            0.0
        };
        self.vram_percent = vram_pct;
        self.vram_percent_sum += vram_pct;
        self.vram_n += 1;
        self.vram_percent_peak = self.vram_percent_peak.max(vram_pct);
        self.vram_used_peak_gb = self.vram_used_peak_gb.max(metrics.vram_used_gb);
        push_history(&mut self.vram_history, vram_pct);

        self.game_memory_bytes = metrics.tree_memory;
        self.peak_working_set = self.peak_working_set.max(metrics.tree_memory);
    }

    /// The recorder's own five-second system sample stream (the report's graphs and peaks).
    fn record_system_sample(&mut self, at: f64) {
        self.system_samples.push(SystemSample {
            at: round_to(at, 1),
            cpu: round_to(self.cpu_percent, 1),
            ram: round_to(self.ram_percent, 1),
            vram: round_to(self.vram_used_gb, 2),
        });
        self.report_peak_ram_percent = self.report_peak_ram_percent.max(self.ram_percent);
        self.report_peak_vram_gb = self.report_peak_vram_gb.max(self.vram_used_gb);
        self.report_cpu_total += self.cpu_percent;
        self.report_cpu_n += 1;
    }

    /// The next screenshot's file when one is due.
    fn due_shot(&mut self, at: f64) -> Option<PathBuf> {
        let interval = self.shot_interval?;
        if at - self.last_shot_at < interval
            || self.shots.len() >= crate::session_shots::SESSION_MAX
        {
            return None;
        }
        // Counted as taken even if it fails, so a failing capture is not retried every second.
        self.last_shot_at = at;
        Some(
            crate::session_shots::folder(&self.local_root, &self.port_id).join(format!(
                "{}-{}.{}",
                self.report_id,
                self.shots.len() + 1,
                crate::session_shots::extension(self.shot_width)
            )),
        )
    }

    fn write_report(&self, seconds: f64, exit_code: i32) {
        let dir = crate::session_shots::folder(&self.local_root, &self.port_id);
        let stats = compute_stats(&self.samples, seconds, self.skip_seconds);
        let step = (self.samples.len() / 600).max(1);
        let samples_out: Vec<SampleOut> = self
            .samples
            .iter()
            .step_by(step)
            .map(|sample| SampleOut {
                at: sample.at,
                fps: sample.fps,
                low5: sample.low5,
                low1: sample.low1,
                generated: round_to(sample.generated, 1),
                frames: sample.frames,
            })
            .collect();
        let system_step = (self.system_samples.len() / 600).max(1);
        let system_out: Vec<SystemOut> = self
            .system_samples
            .iter()
            .step_by(system_step)
            .map(|sample| SystemOut {
                at: sample.at,
                cpu: sample.cpu,
                ram: sample.ram,
                vram: sample.vram,
            })
            .collect();
        // A launch that failed in three seconds is not a session; keep the library meaningful.
        if !self.session_reports || (seconds < 20.0 && samples_out.is_empty()) {
            remove_shots(&dir, &self.report_id);
            return;
        }
        let build = if self.build.trim().is_empty() {
            "unknown".to_owned()
        } else {
            self.build.trim().to_owned()
        };
        let machine = format!(
            "{} · {} · {} GB",
            self.gpu.trim(),
            self.cpu.trim(),
            self.ram_total_gb.round() as i64
        );
        let avg_cpu = average(self.report_cpu_total, self.report_cpu_n);
        let report = ReportOut {
            id: &self.report_id,
            port_id: &self.port_id,
            port_name: &self.port_name,
            build: &build,
            gpu: self.report_gpu.trim(),
            machine,
            started: &self.started_iso,
            seconds,
            measured_seconds: round_to(stats.measured_seconds, 3),
            skip_seconds: self.skip_seconds,
            avg_fps: round_to(stats.avg_fps, 1),
            median_fps: round_to(stats.median_fps, 1),
            low5_fps: round_to(stats.low5_fps, 1),
            low1_fps: round_to(stats.low1_fps, 1),
            generated_fps: round_to(stats.generated_fps, 1),
            frames: stats.frames,
            // shortcut: peak paged memory is not sampled (sysinfo exposes working set); 0 until needed.
            peak_working_set: self.peak_working_set.min(i64::MAX as u64) as i64,
            peak_paged: 0,
            peak_ram_percent: round_to(self.report_peak_ram_percent, 2),
            peak_vram_gb: round_to(self.report_peak_vram_gb, 2),
            avg_cpu_percent: round_to(avg_cpu, 1),
            exit_code,
            bands: stats
                .bands
                .iter()
                .map(|band| BandOut {
                    label: band.label.clone(),
                    seconds: band.seconds,
                    percent: band.percent,
                })
                .collect(),
            samples: samples_out,
            system_samples: system_out,
            frame_source: match self.measured_at {
                Some(_) => "measured",
                None if self.samples.is_empty() => "",
                None => "build",
            },
            whole_session: stats.whole_session,
            build_notes: &self.build_notes,
            shots: self.shots.clone(),
            shot_seconds: self.shot_seconds.clone(),
        };
        let Ok(text) = serde_json::to_string(&report) else {
            return;
        };
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        let path = dir.join(format!("{}.json", self.report_id));
        if crate::store::atomic_write(&path, text.as_bytes()).is_err() {
            return;
        }
        prune_reports(&dir);
    }
}

fn average(sum: f64, count: u32) -> f64 {
    if count > 0 {
        sum / f64::from(count)
    } else {
        0.0
    }
}

fn push_history(history: &mut VecDeque<f64>, value: f64) {
    if history.len() >= HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}

fn prune_reports(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    let excess = files.len().saturating_sub(KEEP_REPORTS_PER_PORT);
    for path in files.into_iter().take(excess) {
        if let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) {
            remove_shots(dir, id);
        }
        let _ = fs::remove_file(path);
    }
}

/// Deletes the screenshots that belong to one report (`<report id>-<n>.png` or `.jpg`).
fn remove_shots(dir: &Path, report_id: &str) {
    for number in 1..=crate::session_shots::SESSION_MAX {
        for kind in ["png", "jpg"] {
            let _ = fs::remove_file(dir.join(format!("{report_id}-{number}.{kind}")));
        }
    }
}

// -------------------------------------------------------------------------------------- sampling

struct Metrics {
    cpu: f64,
    ram_used_gb: f64,
    ram_total_gb: f64,
    gpu_percent: f64,
    /// False when this OS has no way to read the card (Linux without a supported vendor).
    gpu_supported: bool,
    vram_used_gb: f64,
    tree_memory: u64,
    title: Option<String>,
}

struct Monitor {
    sys: System,
    #[cfg(target_os = "windows")]
    gpu: gpu_monitor::PdhGpu,
    #[cfg(target_os = "linux")]
    gpu: Option<crate::gpu_monitor::GpuMonitor>,
}

impl Monitor {
    fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        #[cfg(target_os = "windows")]
        let gpu = gpu_monitor::PdhGpu::new();
        #[cfg(target_os = "linux")]
        // A card nothing can read says so, and does not sit at 0%.
        let gpu = Some(crate::gpu_monitor::GpuMonitor::detect()).filter(|gpu| gpu.is_supported());
        Self {
            sys,
            #[cfg(target_os = "windows")]
            gpu,
            #[cfg(target_os = "linux")]
            gpu,
        }
    }

    fn sample(&mut self, root_pid: Option<u32>) -> Metrics {
        self.sys.refresh_cpu_usage();
        let cpu = f64::from(self.sys.global_cpu_usage());
        let cpu = if cpu.is_finite() {
            cpu.clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.sys.refresh_memory();
        let total_bytes = self.sys.total_memory();
        let ram_total_gb = total_bytes as f64 / GIB;
        let ram_used_gb = total_bytes.saturating_sub(self.sys.available_memory()) as f64 / GIB;
        self.sys.refresh_processes(ProcessesToUpdate::All);
        let tree_memory = root_pid
            .map(|root| tree_memory(&self.sys, root))
            .unwrap_or(0);
        #[cfg(target_os = "windows")]
        let (gpu_percent, vram_used_gb, gpu_supported) = {
            let (percent, bytes) = self.gpu.sample();
            (percent, bytes.max(0.0) / GIB, true)
        };
        #[cfg(target_os = "macos")]
        let (gpu_percent, vram_used_gb, gpu_supported) = {
            let (percent, bytes) = crate::mac::graphics_use();
            (percent, bytes / GIB, true)
        };
        // A vendor backend that has not answered yet reads as idle, not as unsupported.
        #[cfg(target_os = "linux")]
        let (gpu_percent, vram_used_gb, gpu_supported) = match self.gpu.as_ref() {
            Some(monitor) => monitor.sample().map_or((0.0, 0.0, true), |reading| {
                (
                    reading.percent.clamp(0.0, 100.0),
                    reading.vram_used_bytes as f64 / GIB,
                    true,
                )
            }),
            None => (0.0, 0.0, false),
        };
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        let (gpu_percent, vram_used_gb, gpu_supported) = (0.0, 0.0, false);
        #[cfg(target_os = "windows")]
        let title = root_pid.and_then(|root| foreground_title_in_tree(root, &self.sys));
        #[cfg(not(target_os = "windows"))]
        let title = None;
        Metrics {
            cpu,
            ram_used_gb,
            ram_total_gb,
            gpu_percent,
            gpu_supported,
            vram_used_gb,
            tree_memory,
            title,
        }
    }
}

fn spawn_sampler(alive: Arc<AtomicBool>) {
    thread::spawn(move || {
        let mut monitor = Monitor::new();
        let mut next_system_at = 5.0_f64;
        let mut meter = global().lock().ok().and_then(|guard| {
            let state = guard.as_ref().filter(|state| state.measure_frames)?;
            crate::frames::Meter::start(state.live_file.parent()?)
        });
        loop {
            thread::sleep(Duration::from_secs(1));
            if !alive.load(Ordering::SeqCst) {
                break;
            }
            let (pid, said) = {
                let Ok(guard) = global().lock() else {
                    break;
                };
                let Some(state) = guard.as_ref() else {
                    break;
                };
                if !state.running || state.finished {
                    break;
                }
                // A figure from long ago is about another scene.
                let now = state.started.elapsed().as_secs_f64();
                let said = state.said.filter(|(at, _)| now - at < 10.0);
                (state.pid, said.map(|(_, fps)| fps))
            };
            let metrics = monitor.sample(pid);
            let reading = meter.as_mut().zip(pid).and_then(|(meter, root)| {
                meter.read(|pid| process_in_tree(&monitor.sys, pid, root), said)
            });
            let Ok(mut guard) = global().lock() else {
                break;
            };
            let Some(state) = guard.as_mut() else {
                break;
            };
            if !state.running || state.finished {
                break;
            }
            let at = state.started.elapsed().as_secs_f64();
            state.apply_metrics(&metrics);
            if let Some(title) = metrics.title.as_deref()
                && let Some(sample) = parse_title(title, at)
            {
                state.push_said(sample);
            }
            if let Ok(text) = std::fs::read_to_string(&state.live_file)
                && let Some((written, sample)) = parse_live(&text, at)
                && written != state.live_at
            {
                state.live_at = written;
                state.push_said(sample);
            }
            if let Some(reading) = reading {
                state.push_measured(reading, at);
            }
            if state.session_reports && state.session_system && at >= next_system_at {
                next_system_at += 5.0;
                state.record_system_sample(at);
            }
            let shot = state.due_shot(at);
            let width = state.shot_width;
            drop(guard);
            if let (Some(pid), Some(target)) = (pid, shot)
                && crate::session_shots::capture(pid, &target, width)
                && !keep_shot(&target, at)
            {
                // The session ended while the frame was being saved: nothing refers to it.
                let _ = fs::remove_file(&target);
            }
        }
    });
}

/// Records a saved screenshot on the live session it was taken for.
fn keep_shot(target: &Path, at: f64) -> bool {
    let Some(name) = target.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Ok(mut guard) = global().lock() else {
        return false;
    };
    let Some(state) = guard
        .as_mut()
        .filter(|state| !state.finished && name.starts_with(&state.report_id))
    else {
        return false;
    };
    state.shots.push(name.to_owned());
    state.shot_seconds.push(round_to(at, 1));
    true
}

fn process_in_tree(sys: &System, pid: u32, root: u32) -> bool {
    let mut current = pid;
    for _ in 0..16 {
        if current == root {
            return true;
        }
        if current == 0 {
            return false;
        }
        let Some(process) = sys.process(Pid::from_u32(current)) else {
            return false;
        };
        match process.parent() {
            Some(parent) => current = parent.as_u32(),
            None => return false,
        }
    }
    false
}

/// Working set of the process and everything it started, like `GameWindow.TreeWorkingSet`.
fn tree_memory(sys: &System, root: u32) -> u64 {
    let mut total = 0u64;
    for (pid, process) in sys.processes() {
        let pid = pid.as_u32();
        // Linux lists every thread as a process that reports the whole program's memory again.
        if process.thread_kind().is_some() {
            continue;
        }
        if pid == root || process_in_tree(sys, pid, root) {
            total = total.saturating_add(process.memory());
        }
    }
    total
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn foreground_title_in_tree(root: u32, sys: &System) -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };
    // SAFETY: read-only user32 queries on the foreground window; the buffer is sized for the call.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 || !process_in_tree(sys, pid, root) {
            return None;
        }
        let mut buffer = [0u16; 512];
        let len = GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32);
        if len <= 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// GPU utilisation and dedicated memory from the Windows performance counters (`PdhGpu` in C#).
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod gpu_monitor {
    use windows_sys::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW,
    };

    pub struct PdhGpu {
        query: PDH_HQUERY,
        engine: PDH_HCOUNTER,
        memory: PDH_HCOUNTER,
        ready: bool,
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl PdhGpu {
        pub fn new() -> Self {
            let mut query: PDH_HQUERY = std::ptr::null_mut();
            let mut engine: PDH_HCOUNTER = std::ptr::null_mut();
            let mut memory: PDH_HCOUNTER = std::ptr::null_mut();
            // SAFETY: valid out pointers, null data source and counter paths live for the call.
            if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
                return Self {
                    query,
                    engine,
                    memory,
                    ready: false,
                };
            }
            let engine_path = wide(r"\GPU Engine(*)\Utilization Percentage");
            let memory_path = wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
            // SAFETY: query was opened above and the paths are NUL-terminated.
            let engine_status =
                unsafe { PdhAddEnglishCounterW(query, engine_path.as_ptr(), 0, &mut engine) };
            // SAFETY: same as above.
            let memory_status =
                unsafe { PdhAddEnglishCounterW(query, memory_path.as_ptr(), 0, &mut memory) };
            let ready = engine_status == 0 && memory_status == 0;
            // SAFETY: query is live.
            unsafe { PdhCollectQueryData(query) };
            Self {
                query,
                engine,
                memory,
                ready,
            }
        }

        pub fn sample(&mut self) -> (f64, f64) {
            if !self.ready || self.query.is_null() {
                return (0.0, 0.0);
            }
            // SAFETY: query is live for the lifetime of this struct.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return (0.0, 0.0);
            }
            let mut best = 0.0_f64;
            for (name, value) in read_array(self.engine) {
                if !name.to_ascii_lowercase().contains("engtype_3d") {
                    continue;
                }
                if value > best {
                    best = value;
                }
            }
            let mut vram_bytes = 0.0_f64;
            for (_, value) in read_array(self.memory) {
                if value > vram_bytes {
                    vram_bytes = value;
                }
            }
            (best.clamp(0.0, 100.0), vram_bytes.max(0.0))
        }
    }

    impl Drop for PdhGpu {
        fn drop(&mut self) {
            if !self.query.is_null() {
                // SAFETY: owned query handle, closed exactly once.
                unsafe { PdhCloseQuery(self.query) };
                self.query = std::ptr::null_mut();
            }
        }
    }

    fn read_array(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
        if counter.is_null() {
            return Vec::new();
        }
        let mut size = 0u32;
        let mut count = 0u32;
        // SAFETY: a null buffer asks PDH for the required byte size and item count.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if status != PDH_MORE_DATA || size == 0 || count == 0 {
            return Vec::new();
        }
        let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let slots = (size as usize).div_ceil(item_size);
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); slots];
        let mut buffer_size = size;
        let mut item_count = count;
        // SAFETY: the buffer holds `size` bytes of item slots.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buffer_size,
                &mut item_count,
                buffer.as_mut_ptr(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for item in buffer.iter().take(item_count as usize) {
            if item.FmtValue.CStatus != 0 {
                continue;
            }
            // SAFETY: doubleValue is the union member filled for PDH_FMT_DOUBLE.
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            if !value.is_finite() {
                continue;
            }
            let name = if item.szName.is_null() {
                String::new()
            } else {
                // SAFETY: szName points at a NUL-terminated UTF-16 string inside the buffer.
                unsafe {
                    let mut len = 0usize;
                    while *item.szName.add(len) != 0 {
                        len += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len))
                }
            };
            out.push((name, value));
        }
        out
    }
}

// ---------------------------------------------------------------------------------------- parser

static STRIP_ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1B\[[0-9;?]*[A-Za-z]").expect("ansi regex"));
static VICTORY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)frame times:\s*(?P<frames>\d+)\s*frames,\s*median\s*(?P<median>[\d.]+)\s*ms(?:,\s*p95\s*(?P<p95>[\d.]+))?(?:,\s*p99\s*(?P<p99>[\d.]+))?")
        .expect("victory regex")
});
static LARP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?P<fps>[\d.]+)\s*fps,\s*(?P<ms>[\d.]+)\s*ms/frame").expect("larp regex")
});
static WINGVIN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"speed: (?P<fps>[\d.]+) fps, 1% low (?P<low1>[\d.]+)").expect("wingvin regex")
});
static TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?P<fps>\d+(?:[.,]\d+)?)\s*fps[\s,]+(?P<ms>\d+(?:[.,]\d+)?)\s*ms/frame")
        .expect("title regex")
});
static ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(error|failed|fatal|exception|panic)\b").expect("error regex")
});
static WARN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bwarn(ing)?\b").expect("warn regex"));

fn strip_ansi(raw: &str) -> String {
    STRIP_ANSI.replace_all(raw, "").into_owned()
}

fn error_regex() -> &'static Regex {
    &ERROR_RE
}

fn warn_regex() -> &'static Regex {
    &WARN_RE
}

fn parse_num(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// A frame-sample line, if the line is one (`SessionParser.Parse`).
fn parse_line(raw: &str, at: f64) -> Option<FrameSample> {
    let line = strip_ansi(raw);
    if let Some(caps) = VICTORY_RE.captures(&line)
        && let Some(median) = caps.name("median").and_then(|m| parse_num(m.as_str()))
        && median > 0.0
    {
        let fps = 1000.0 / median;
        if !fps.is_finite() || fps <= 0.0 || fps > MAX_TRACKED_FPS {
            return None;
        }
        let frames = caps
            .name("frames")
            .and_then(|m| m.as_str().parse::<i64>().ok())
            .unwrap_or(0);
        let low5 = caps
            .name("p95")
            .and_then(|m| parse_num(m.as_str()))
            .filter(|p95| *p95 > 0.0)
            .map(|p95| 1000.0 / p95)
            .filter(|fps| *fps <= MAX_TRACKED_FPS);
        let low1 = caps
            .name("p99")
            .and_then(|m| parse_num(m.as_str()))
            .filter(|p99| *p99 > 0.0)
            .map(|p99| 1000.0 / p99)
            .filter(|fps| *fps <= MAX_TRACKED_FPS);
        return Some(FrameSample {
            at,
            fps,
            low5,
            low1,
            generated: 0.0,
            frames,
        });
    }
    if let Some(caps) = WINGVIN_RE.captures(&line) {
        let real = |key: &str| {
            caps.name(key)
                .and_then(|m| parse_num(m.as_str()))
                .filter(|fps| *fps > 0.0 && *fps <= MAX_TRACKED_FPS)
        };
        return Some(FrameSample {
            at,
            fps: real("fps")?,
            low5: None,
            low1: real("low1"),
            generated: 0.0,
            frames: 0,
        });
    }
    let caps = LARP_RE.captures(&line)?;
    let fps = caps.name("fps").and_then(|m| parse_num(m.as_str()))?;
    if fps > 0.0 && fps <= MAX_TRACKED_FPS {
        Some(FrameSample {
            at,
            fps,
            low5: None,
            low1: None,
            generated: 0.0,
            frames: 0,
        })
    } else {
        None
    }
}

/// Coroq's figures and when it wrote them: the frames the game draws, without generated ones.
fn parse_live(text: &str, at: f64) -> Option<(u64, FrameSample)> {
    let live: serde_json::Value = serde_json::from_str(text).ok()?;
    let real = |key: &str| {
        live.get(key)
            .and_then(serde_json::Value::as_f64)
            .filter(|fps| *fps > 0.0 && *fps <= MAX_TRACKED_FPS)
    };
    let fps = real("rendered_fps").or_else(|| real("fps"))?;
    // The low goes with `fps`, which counts generated frames too when there are any.
    let low1 = real("low1_fps").filter(|_| real("fps").is_none_or(|shown| shown <= fps * 1.05));
    Some((
        live.get("at_ms")?.as_u64()?,
        FrameSample {
            at,
            fps,
            low5: None,
            low1,
            generated: 0.0,
            frames: 0,
        },
    ))
}

/// The renderer's counter in the game window's title (`SessionParser.ParseTitle`).
fn parse_title(title: &str, at: f64) -> Option<FrameSample> {
    let clean = strip_ansi(title);
    let caps = TITLE_RE.captures(&clean)?;
    let text = caps.name("fps")?.as_str().replace(',', ".");
    let fps = parse_num(&text)?;
    if !fps.is_finite() || fps <= 0.0 || fps > MAX_TRACKED_FPS {
        return None;
    }
    Some(FrameSample {
        at,
        fps,
        low5: None,
        low1: None,
        generated: 0.0,
        frames: 0,
    })
}

/// A line that says something about how the build is set up (`SessionParser.BuildNote`).
fn build_note(raw: &str) -> Option<String> {
    let clean = strip_ansi(raw);
    let line = clean.trim();
    let length = line.chars().count();
    if !(12..=240).contains(&length) {
        return None;
    }
    let lower = line.to_ascii_lowercase();
    NOTE_SUBJECTS
        .iter()
        .any(|subject| lower.contains(subject))
        .then(|| line.to_owned())
}

// ----------------------------------------------------------------------------------------- stats

fn round_to(value: f64, digits: i32) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

fn band_index(fps: f64) -> usize {
    if fps < 15.0 {
        0
    } else if fps < 20.0 {
        1
    } else if fps < 25.0 {
        2
    } else if fps < 30.0 {
        3
    } else if fps < 40.0 {
        4
    } else if fps < 60.0 {
        5
    } else {
        6
    }
}

fn weighted_percentile(samples: &[FrameSample], weights: &[f64], percentile: f64) -> f64 {
    let total: f64 = weights.iter().sum();
    let target = total * percentile;
    let mut pairs: Vec<(f64, f64)> = samples
        .iter()
        .zip(weights)
        .map(|(sample, weight)| (sample.fps, *weight))
        .collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut accumulated = 0.0;
    for (fps, weight) in &pairs {
        accumulated += weight;
        if accumulated >= target {
            return *fps;
        }
    }
    samples
        .iter()
        .map(|sample| sample.fps)
        .fold(f64::NEG_INFINITY, f64::max)
}

/// `SessionStats.Compute`: length-weighted averages, lows and time in each frame-rate band.
fn compute_stats(samples: &[FrameSample], seconds: f64, skip_seconds: f64) -> StatsResult {
    let seconds = seconds.max(0.0);
    let measured = (seconds - skip_seconds).max(0.0);
    let valid = |sample: &&FrameSample| {
        sample.fps >= 0.0 && sample.fps <= MAX_TRACKED_FPS && sample.fps.is_finite()
    };
    let mut kept: Vec<FrameSample> = samples
        .iter()
        .filter(|sample| sample.at >= skip_seconds)
        .filter(valid)
        .cloned()
        .collect();
    kept.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut result = StatsResult {
        measured_seconds: measured,
        ..StatsResult::default()
    };
    if kept.is_empty() && !samples.is_empty() {
        // A session shorter than the warm-up still has readings worth reporting.
        kept = samples.iter().filter(valid).cloned().collect();
        kept.sort_by(|a, b| a.at.total_cmp(&b.at));
        if !kept.is_empty() {
            result.whole_session = true;
            result.measured_seconds = seconds;
        }
    }
    if kept.is_empty() {
        return result;
    }

    // Each reading stands for the time until the next one (the last: until the run ended).
    let weights: Vec<f64> = (0..kept.len())
        .map(|index| {
            let end = if index + 1 < kept.len() {
                kept[index + 1].at
            } else {
                seconds.max(kept[index].at)
            };
            (end - kept[index].at).max(0.1)
        })
        .collect();
    let total: f64 = weights.iter().sum();
    result.avg_fps = kept
        .iter()
        .zip(&weights)
        .map(|(sample, weight)| sample.fps * weight)
        .sum::<f64>()
        / total;
    result.generated_fps = kept
        .iter()
        .zip(&weights)
        .map(|(sample, weight)| sample.generated * weight)
        .sum::<f64>()
        / total;
    result.median_fps = weighted_percentile(&kept, &weights, 0.5);

    let with_lows: Vec<usize> = kept
        .iter()
        .enumerate()
        .filter(|(_, sample)| {
            sample.low5.is_some_and(|value| value > 0.0)
                && sample.low1.is_some_and(|value| value > 0.0)
        })
        .map(|(index, _)| index)
        .collect();
    if with_lows.is_empty() {
        result.low5_fps = weighted_percentile(&kept, &weights, 0.05);
        result.low1_fps = weighted_percentile(&kept, &weights, 0.01);
    } else {
        let low_weights: Vec<f64> = with_lows
            .iter()
            .map(|&index| {
                let end = if index + 1 < kept.len() {
                    kept[index + 1].at
                } else {
                    seconds.max(kept[index].at)
                };
                (end - kept[index].at).max(0.1)
            })
            .collect();
        let low_total: f64 = low_weights.iter().sum();
        result.low5_fps = with_lows
            .iter()
            .zip(&low_weights)
            .map(|(&index, weight)| kept[index].low5.unwrap_or(0.0) * weight)
            .sum::<f64>()
            / low_total;
        result.low1_fps = with_lows
            .iter()
            .zip(&low_weights)
            .map(|(&index, weight)| kept[index].low1.unwrap_or(0.0) * weight)
            .sum::<f64>()
            / low_total;
    }

    result.frames = kept.iter().map(|sample| sample.frames).sum();
    if result.frames == 0 {
        result.frames = (result.avg_fps * result.measured_seconds).max(0.0) as i64;
    }

    let mut band_seconds = [0.0_f64; 7];
    for (sample, weight) in kept.iter().zip(&weights) {
        band_seconds[band_index(sample.fps)] += weight;
    }
    result.bands = BAND_LABELS
        .iter()
        .enumerate()
        .map(|(index, label)| BandRow {
            label: (*label).to_owned(),
            seconds: round_to(band_seconds[index], 1),
            percent: if total > 0.0 {
                round_to(band_seconds[index] * 100.0 / total, 1)
            } else {
                0.0
            },
        })
        .collect();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wingvin_speed_line_gives_the_frame_rate_and_the_low() {
        let line = "INFO speed: 39.4 fps, 1% low 30.1, frames 25.0 ms (slowest 1% 33.2)";
        let sample = parse_line(line, 0.0).unwrap();
        assert_eq!((sample.fps, sample.low1), (39.4, Some(30.1)));
    }

    fn sample(at: f64, fps: f64) -> FrameSample {
        FrameSample {
            at,
            fps,
            low5: None,
            low1: None,
            generated: 0.0,
            frames: 0,
        }
    }

    #[test]
    fn a_port_that_holds_the_player_says_so() {
        let held = "INFO bogdy_gpu::pipeline: pipelines: the player is held until every listed pipeline is made (BOGDY_PRELOAD_HOLD) on=true";
        assert!(hold_status(held).is_some_and(|text| text.contains("building")));
        assert_eq!(hold_status(&held.replace("on=true", "on=false")), None);
        for free in [
            "pipelines: every listed pipeline is made, the player gets control (BOGDY_PRELOAD_HOLD)",
            "pipelines: preload hold reached BOGDY_PRELOAD_HOLD_MAX_S, the player gets control with pipelines left limit=900",
        ] {
            assert!(hold_status(free).is_some_and(|text| text.contains("ready")));
        }
        assert_eq!(hold_status("75 fps, 13.3 ms/frame"), None);
    }

    #[test]
    fn frame_lines_and_titles_parse_like_the_reference() {
        let victory = parse_line(
            "\u{1b}[32mframe times: 36000 frames, median 16.667 ms, p95 20, p99 33.3\u{1b}[0m",
            2.0,
        )
        .expect("victory line");
        assert!((victory.fps - 59.9988).abs() < 0.01, "fps {}", victory.fps);
        assert_eq!(victory.frames, 36000);
        assert!((victory.low5.unwrap() - 50.0).abs() < 0.001);
        assert!((victory.low1.unwrap() - 30.03).abs() < 0.01);

        let larp = parse_line("75 fps, 13.3 ms/frame", 1.0).expect("larp line");
        assert_eq!(larp.fps, 75.0);
        assert!(larp.low5.is_none() && larp.low1.is_none());
        assert_eq!(larp.frames, 0);
        assert!(parse_line("900 fps, 1.1 ms/frame", 1.0).is_none());
        assert!(parse_line("loading world", 1.0).is_none());
        let (written, live) = parse_live(
            r#"{"format":"coroq-live","at_ms":1797688927412,"fps":61.2,"rendered_fps":30.6,"low1_fps":44.0}"#,
            1.0,
        )
        .expect("live figures");
        assert_eq!(
            (written, live.fps, live.low1),
            (1_797_688_927_412, 30.6, None)
        );
        assert!(parse_live(r#"{"at_ms":5,"fps":null}"#, 1.0).is_none());
        assert!(parse_live(r#"{"at_ms":5,"fps":3"#, 1.0).is_none());

        let title = parse_title("Americas | larp 75 fps 13.3 ms/frame", 3.0).expect("title");
        assert_eq!(title.fps, 75.0);
        let comma = parse_title("59,94 fps 16.7 ms/frame", 4.0).expect("comma title");
        assert!((comma.fps - 59.94).abs() < 0.001);
        assert!(parse_title("ViceLauncher", 4.0).is_none());

        assert_eq!(
            build_note("DLSS enabled at 1440p").as_deref(),
            Some("DLSS enabled at 1440p")
        );
        assert!(build_note("dlss").is_none());
        assert!(build_note("loading textures into memory").is_none());
        assert_eq!(strip_ansi("\u{1b}[31mred\u{1b}[0m"), "red");
    }

    #[test]
    fn stats_match_reference_skip_bands_and_whole_session() {
        let short = compute_stats(&[sample(0.0, 75.0), sample(2.0, 75.0)], 2.5, 600.0);
        assert!(short.whole_session);
        assert_eq!(short.measured_seconds, 2.5);
        assert_eq!(short.avg_fps, 75.0);
        assert_eq!(short.median_fps, 75.0);
        assert_eq!(short.low5_fps, 75.0);
        assert_eq!(short.low1_fps, 75.0);
        assert_eq!(short.frames, 187);
        assert_eq!(short.bands.len(), 7);
        assert_eq!(short.bands[6].label, "60+");
        assert_eq!(short.bands[6].percent, 100.0);

        let bands = compute_stats(
            &[
                sample(0.0, 10.0),
                sample(1.0, 17.0),
                sample(2.0, 22.0),
                sample(3.0, 27.0),
                sample(4.0, 35.0),
                sample(5.0, 50.0),
                sample(6.0, 70.0),
            ],
            7.0,
            0.0,
        );
        assert!(!bands.whole_session);
        assert!((bands.avg_fps - 33.0).abs() < 1e-9);
        assert_eq!(bands.median_fps, 27.0);
        assert_eq!(bands.low5_fps, 10.0);
        assert_eq!(bands.low1_fps, 10.0);
        assert_eq!(bands.frames, 231);
        assert_eq!(bands.bands[0].percent, 14.3);
        assert_eq!(bands.bands[6].percent, 14.3);

        // Samples before the two-minute warm-up are left out; the measured span is seconds - 120.
        let skipped = compute_stats(&[sample(5.0, 100.0), sample(125.0, 50.0)], 130.0, 120.0);
        assert!(!skipped.whole_session);
        assert_eq!(skipped.measured_seconds, 10.0);
        assert_eq!(skipped.avg_fps, 50.0);
        assert_eq!(skipped.frames, 500);

        // Lines carrying p95/p99 lows are averaged from those lows.
        let with_lows = compute_stats(
            &[
                FrameSample {
                    at: 1.0,
                    fps: 60.0,
                    low5: Some(50.0),
                    low1: Some(30.0),
                    generated: 0.0,
                    frames: 100,
                },
                sample(2.0, 100.0),
            ],
            3.0,
            0.0,
        );
        assert_eq!(with_lows.low5_fps, 50.0);
        assert_eq!(with_lows.low1_fps, 30.0);
    }
}
