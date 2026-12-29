//! Read-only loader and pure formatting/aggregation for locally kept play-session reports.
//!
//! Reports on this PC are written by the Windows client (camelCase keys, ISO `started`) and the
//! Linux client (snake_case keys, epoch `started`). The loader accepts both and never writes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Initial hint before any report has been kept, and the empty-state wording.
pub const DEFAULT_HINT: &str = "Every play is kept here: frame times, the time in each band, memory and what the build reported.";
pub const EMPTY_HINT: &str = "Nothing kept yet. Play a port and its report lands here.";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionBand {
    pub label: String,
    pub seconds: f64,
    pub percent: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameSample {
    pub at: f64,
    pub fps: f64,
    pub low5: Option<f64>,
    pub low1: Option<f64>,
    /// Frames a second that frame generation adds to `fps`.
    pub generated: f64,
    pub frames: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemSample {
    pub at: f64,
    pub cpu: f64,
    pub ram: f64,
    pub vram: f64,
}

/// One parsed session report, with the formatted display fields the Statistics views show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionReport {
    /// Unique key for opening the report: `portId/id`, or folder/file-stem if missing.
    pub key: String,
    pub id: String,
    pub port_id: String,
    pub port_name: String,
    pub build: String,
    pub gpu: String,
    pub machine: String,
    /// Sort timestamp: epoch seconds (ISO strings are read as written, without timezone shifts).
    pub started: f64,
    pub started_text: String,
    pub started_short: String,
    pub seconds: f64,
    pub measured_seconds: f64,
    pub skip_seconds: f64,
    pub avg_fps: f64,
    pub median_fps: f64,
    pub low5_fps: f64,
    pub low1_fps: f64,
    pub generated_fps: f64,
    pub frames: i64,
    pub peak_working_set: i64,
    pub peak_paged: i64,
    pub peak_ram_percent: f64,
    pub peak_vram_gb: f64,
    pub avg_cpu_percent: f64,
    pub exit_code: i64,
    pub bands: Vec<SessionBand>,
    pub samples: Vec<FrameSample>,
    pub system_samples: Vec<SystemSample>,
    pub frame_source: String,
    pub whole_session: bool,
    pub build_notes: Vec<String>,
    pub shots: Vec<String>,
    pub shot_seconds: Vec<f64>,
    pub duration_text: String,
    pub peak_memory_text: String,
}

impl SessionReport {
    pub fn has_frames(&self) -> bool {
        !self.samples.is_empty() || self.frames > 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct SessionsSnapshot {
    pub reports: Vec<SessionReport>,
}

impl SessionsSnapshot {
    /// Reads `<local_root>/sessions/<portId>/*.json`, skipping unreadable/corrupt files.
    pub fn load(local_root: &Path) -> Self {
        let base = local_root.join("sessions");
        let mut folders = Vec::new();
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.flatten() {
                if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                    folders.push(entry.path());
                }
            }
        }
        folders.sort();

        let mut seen_keys = BTreeSet::new();
        let mut reports = Vec::new();
        for folder in folders {
            let folder_name = folder
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_owned();
            let mut files = Vec::new();
            if let Ok(entries) = fs::read_dir(&folder) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let is_json = path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("json"))
                        .unwrap_or(false);
                    if is_json {
                        files.push(path);
                    }
                }
            }
            files.sort();

            for path in files {
                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
                else {
                    continue;
                };
                let stem = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("");
                let Some(mut report) = parse_report(&value, &folder_name, stem) else {
                    continue;
                };
                let base_key = report.key.clone();
                let mut key = base_key.clone();
                let mut duplicate = 2usize;
                while !seen_keys.insert(key.clone()) {
                    key = format!("{base_key}#{duplicate}");
                    duplicate += 1;
                }
                report.key = key;
                reports.push(report);
            }
        }

        reports.sort_by(|a, b| {
            b.started
                .total_cmp(&a.started)
                .then_with(|| a.key.cmp(&b.key))
        });
        Self { reports }
    }
}

// ------------------------------------------------------------------------------------ parsing

fn lookup<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| obj.get(*key))
}

fn as_number(value: &Value) -> Option<f64> {
    let parsed = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    parsed.filter(|number| number.is_finite())
}

fn num(obj: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    lookup(obj, keys).and_then(as_number)
}

fn num_or(obj: &Map<String, Value>, keys: &[&str], default: f64) -> f64 {
    num(obj, keys).unwrap_or(default)
}

fn text_of(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    lookup(obj, keys).and_then(Value::as_str).map(str::to_owned)
}

fn clean_text(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn bool_of(obj: &Map<String, Value>, keys: &[&str]) -> bool {
    lookup(obj, keys)
        .map(|value| match value {
            Value::Bool(flag) => *flag,
            Value::Number(number) => number.as_f64().map(|n| n != 0.0).unwrap_or(false),
            Value::String(text) => matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes"
            ),
            _ => false,
        })
        .unwrap_or(false)
}

fn string_list(obj: &Map<String, Value>, keys: &[&str]) -> Vec<String> {
    lookup(obj, keys)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_bands(obj: &Map<String, Value>) -> Vec<SessionBand> {
    lookup(obj, &["bands"])
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|band| {
                    let label = band.get("label").and_then(Value::as_str)?.trim();
                    if label.is_empty() {
                        return None;
                    }
                    Some(SessionBand {
                        label: label.to_owned(),
                        seconds: num_or(band, &["seconds"], 0.0),
                        percent: num_or(band, &["percent"], 0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_samples(obj: &Map<String, Value>) -> Vec<FrameSample> {
    let mut samples: Vec<FrameSample> = lookup(obj, &["samples"])
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|sample| {
                    let fps = num(sample, &["fps"])?;
                    let at = num(sample, &["at", "t"]).unwrap_or(0.0);
                    if !at.is_finite() || !fps.is_finite() {
                        return None;
                    }
                    Some(FrameSample {
                        at,
                        fps,
                        low5: num(sample, &["low5", "low5_fps", "low5Fps"]),
                        low1: num(sample, &["low1", "low1_fps", "low1Fps"]),
                        generated: num_or(sample, &["generated"], 0.0).max(0.0),
                        frames: num(sample, &["frames"])
                            .map(|value| value.max(0.0) as i64)
                            .unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    samples.sort_by(|a, b| a.at.total_cmp(&b.at));
    samples
}

fn parse_system_samples(obj: &Map<String, Value>) -> Vec<SystemSample> {
    let mut samples: Vec<SystemSample> = lookup(obj, &["systemSamples", "system_samples"])
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|sample| {
                    let at = num(sample, &["at", "t"]).unwrap_or(0.0);
                    if !at.is_finite() {
                        return None;
                    }
                    Some(SystemSample {
                        at,
                        cpu: num_or(sample, &["cpu"], 0.0),
                        ram: num_or(sample, &["ram"], 0.0),
                        vram: num_or(sample, &["vram"], 0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    samples.sort_by(|a, b| a.at.total_cmp(&b.at));
    samples
}

fn parse_shot_seconds(obj: &Map<String, Value>) -> Vec<f64> {
    lookup(obj, &["shotSeconds", "shot_seconds"])
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(as_number).collect())
        .unwrap_or_default()
}

fn parse_report(value: &Value, folder: &str, file_stem: &str) -> Option<SessionReport> {
    let obj = value.as_object()?;
    if obj.is_empty() {
        return None;
    }

    let id = clean_text(text_of(obj, &["id"])).unwrap_or_else(|| file_stem.trim().to_owned());
    let port_id = clean_text(text_of(obj, &["portId", "port_id"]))
        .unwrap_or_else(|| folder.trim().to_owned());
    if id.is_empty() && port_id.is_empty() {
        return None;
    }
    let port_name =
        clean_text(text_of(obj, &["portName", "port_name"])).unwrap_or_else(|| port_id.clone());
    let build = clean_text(text_of(obj, &["build"])).unwrap_or_else(|| "unknown".to_owned());
    let whole_session = bool_of(obj, &["wholeSession", "whole_session"]);
    let seconds = num_or(obj, &["seconds"], 0.0).max(0.0);
    let skip_seconds = num_or(obj, &["skipSeconds", "skip_seconds"], 120.0).max(0.0);
    let mut measured_seconds = num_or(obj, &["measuredSeconds", "measured_seconds"], 0.0).max(0.0);
    if whole_session && measured_seconds <= 0.0 {
        measured_seconds = seconds;
    }
    let (started, started_text, started_short) = parse_started(lookup(obj, &["started"]));
    let frames = num(obj, &["frames"])
        .map(|value| value.max(0.0) as i64)
        .unwrap_or(0);
    let peak_working_set =
        num_or(obj, &["peakWorkingSet", "peak_working_set"], 0.0).max(0.0) as i64;
    let peak_paged = num_or(obj, &["peakPaged", "peak_paged"], 0.0).max(0.0) as i64;

    Some(SessionReport {
        key: format!("{port_id}/{id}"),
        id,
        port_id,
        port_name,
        build,
        gpu: text_of(obj, &["gpu"]).unwrap_or_default(),
        machine: text_of(obj, &["machine"]).unwrap_or_default(),
        started,
        started_text,
        started_short,
        seconds,
        measured_seconds,
        skip_seconds,
        avg_fps: num_or(obj, &["avgFps", "avg_fps"], 0.0),
        median_fps: num_or(obj, &["medianFps", "median_fps"], 0.0),
        low5_fps: num_or(obj, &["low5Fps", "low5_fps"], 0.0),
        low1_fps: num_or(obj, &["low1Fps", "low1_fps"], 0.0),
        generated_fps: num_or(obj, &["generatedFps", "generated_fps"], 0.0),
        frames,
        peak_working_set,
        peak_paged,
        peak_ram_percent: num_or(obj, &["peakRamPercent", "peak_ram_percent"], 0.0),
        peak_vram_gb: num_or(obj, &["peakVramGb", "peak_vram_gb"], 0.0),
        avg_cpu_percent: num_or(obj, &["avgCpuPercent", "avg_cpu_percent"], 0.0),
        exit_code: num(obj, &["exitCode", "exit_code"])
            .map(|value| value as i64)
            .unwrap_or(0),
        bands: parse_bands(obj),
        samples: parse_samples(obj),
        system_samples: parse_system_samples(obj),
        frame_source: text_of(obj, &["frameSource", "frame_source"]).unwrap_or_default(),
        whole_session,
        build_notes: string_list(obj, &["buildNotes", "build_notes"]),
        shots: string_list(obj, &["shots"]),
        shot_seconds: parse_shot_seconds(obj),
        duration_text: duration_text(seconds),
        peak_memory_text: bytes_text(peak_working_set),
    })
}

// ------------------------------------------------------------------------------------ dates

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = ((month + 9) % 12) as i64;
    let day_of_year = (153 * month_from_march + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn parse_iso_prefix(text: &str) -> Option<(i64, u32, u32, u32, u32)> {
    let bytes = text.as_bytes();
    let separator = bytes.get(10).copied()?;
    if bytes.len() < 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(separator, b'T' | b't' | b' ')
        || bytes[13] != b':'
    {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: u32 = text.get(5..7)?.parse().ok()?;
    let day: u32 = text.get(8..10)?.parse().ok()?;
    let hour: u32 = text.get(11..13)?.parse().ok()?;
    let minute: u32 = text.get(14..16)?.parse().ok()?;
    if year < 1
        || !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
    {
        return None;
    }
    Some((year, month, day, hour, minute))
}

fn format_started(year: i64, month: u32, day: u32, hour: u32, minute: u32) -> String {
    format!(
        "{day} {} {year}, {hour:02}:{minute:02}",
        MONTHS[(month.saturating_sub(1) as usize).min(11)]
    )
}

fn format_short(month: u32, day: u32) -> String {
    format!(
        "{day} {}",
        MONTHS[(month.saturating_sub(1) as usize).min(11)]
    )
}

fn fallback_started() -> (f64, String, String) {
    (0.0, "—".to_owned(), "—".to_owned())
}

fn started_from_epoch(epoch: f64) -> (f64, String, String) {
    if !epoch.is_finite() {
        return fallback_started();
    }
    let whole = epoch.floor();
    if whole < i64::MIN as f64 || whole > i64::MAX as f64 {
        return fallback_started();
    }
    let seconds = whole as i64;
    let local = seconds.saturating_add(vl_platform::clock::local_offset_seconds(seconds));
    let days = local.div_euclid(86_400);
    let time_of_day = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    if !(1..=9999).contains(&year) {
        let text = format!("{epoch:.0}");
        return (epoch, text.clone(), text);
    }
    let hour = (time_of_day / 3600) as u32;
    let minute = ((time_of_day % 3600) / 60) as u32;
    (
        epoch,
        format_started(year, month, day, hour, minute),
        format_short(month, day),
    )
}

fn started_from_string(raw: &str) -> (f64, String, String) {
    let text = raw.trim();
    if text.is_empty() {
        return fallback_started();
    }
    if let Some((year, month, day, hour, minute)) = parse_iso_prefix(text) {
        let days = days_from_civil(year, month, day);
        let written = days * 86_400 + i64::from(hour * 3600 + minute * 60);
        let epoch = match crate::store::iso_offset_seconds(text) {
            // Rust writes UTC: show it on this PC's clock.
            Some(0) => return started_from_epoch(written as f64),
            // C# wrote the wall clock with its offset: show it as written.
            Some(offset) => written - offset,
            None => written - vl_platform::clock::local_offset_seconds(written),
        } as f64;
        return (
            epoch,
            format_started(year, month, day, hour, minute),
            format_short(month, day),
        );
    }
    if let Ok(epoch) = text.parse::<f64>()
        && epoch.is_finite()
    {
        return started_from_epoch(epoch);
    }
    (0.0, text.to_owned(), text.to_owned())
}

fn parse_started(value: Option<&Value>) -> (f64, String, String) {
    match value {
        Some(Value::Number(number)) => started_from_epoch(number.as_f64().unwrap_or(0.0)),
        Some(Value::String(text)) => started_from_string(text),
        _ => fallback_started(),
    }
}

// ------------------------------------------------------------------------------------- formatting

/// `55 s`, `1 min 08 s`, `2 h 05 min`.
pub fn duration_text(seconds: f64) -> String {
    let span = if seconds.is_finite() {
        seconds.max(0.0).floor() as i64
    } else {
        0
    };
    if span >= 3600 {
        format!("{} h {:02} min", span / 3600, (span % 3600) / 60)
    } else if span >= 60 {
        format!("{} min {:02} s", span / 60, span % 60)
    } else {
        format!("{span} s")
    }
}

/// A clock position inside a session: `12:34` or `1:02:03`.
pub fn clock_text(seconds: f64) -> String {
    let span = if seconds.is_finite() {
        seconds.max(0.0).floor() as i64
    } else {
        0
    };
    if span >= 3600 {
        format!("{}:{:02}:{:02}", span / 3600, (span % 3600) / 60, span % 60)
    } else {
        format!("{}:{:02}", span / 60, span % 60)
    }
}

/// `9.0 GB`, `12.5 MB`, `512 KB`, `40 B`.
pub fn bytes_text(bytes: i64) -> String {
    let value = bytes.max(0) as f64;
    if bytes >= 1 << 30 {
        format!("{:.1} GB", value / (1u64 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{:.1} MB", value / (1u64 << 20) as f64)
    } else if bytes >= 1 << 10 {
        format!("{:.0} KB", value / 1024.0)
    } else {
        format!("{} B", bytes.max(0))
    }
}

/// `36,076` for frame counts in the report band.
pub fn count_text(value: i64) -> String {
    let digits = value.max(0).to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// One decimal place, dropping a trailing `.0` (`60.0` → `60`, like WPF's `0.#`).
pub fn optional_decimal_text(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_owned()
}

/// `+44.8 fps` / `-673.6 fps`.
pub fn delta_text(delta: f64) -> String {
    if !delta.is_finite() {
        return "—".to_owned();
    }
    let value = if delta.abs() < 0.05 { 0.0 } else { delta };
    format!("{value:+.1} fps")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandTone {
    Danger,
    Warn,
    Accent,
    Success,
}

pub fn band_tone(label: &str) -> BandTone {
    match label {
        "<15" => BandTone::Danger,
        "15-20" => BandTone::Warn,
        "20-25" | "25-30" => BandTone::Accent,
        _ => BandTone::Success,
    }
}

// ------------------------------------------------------------------------------------ aggregation

/// The length-weighted average of one figure over the runs that measured it.
pub fn weighted_fps<'a, I, F>(rows: I, pick: F) -> f64
where
    I: IntoIterator<Item = &'a SessionReport>,
    F: Fn(&SessionReport) -> f64,
{
    let mut total = 0.0;
    let mut weight = 0.0;
    for row in rows {
        let value = pick(row);
        if !value.is_finite() || value <= 0.0 {
            continue;
        }
        let w = if row.measured_seconds > 0.0 {
            row.measured_seconds
        } else {
            row.seconds
        };
        if !w.is_finite() || w <= 0.0 {
            continue;
        }
        total += value * w;
        weight += w;
    }
    if weight > 0.0 { total / weight } else { 0.0 }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Summary {
    pub runs: usize,
    pub total_seconds: f64,
    pub avg_fps: f64,
    pub low1_fps: f64,
    pub ports: usize,
    pub framed_runs: usize,
}

/// The figures on the Statistics strip, across all shown rows.
pub fn summary(rows: &[SessionReport]) -> Summary {
    let framed: Vec<&SessionReport> = rows.iter().filter(|row| row.has_frames()).collect();
    let total_seconds = rows.iter().map(|row| row.seconds.max(0.0)).sum();
    let ports = rows
        .iter()
        .map(|row| row.port_id.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    Summary {
        runs: rows.len(),
        total_seconds,
        avg_fps: weighted_fps(framed.iter().copied(), |row| row.avg_fps),
        low1_fps: weighted_fps(framed.iter().copied(), |row| row.low1_fps),
        ports,
        framed_runs: framed.len(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PortGroup {
    pub port_id: String,
    pub name: String,
    pub runs: usize,
    pub avg_fps: f64,
    pub low1_fps: f64,
    pub played_seconds: f64,
    pub last_started: f64,
    pub last_short: String,
    /// Share of the measured time with a stutter in it, 0..1.
    pub stutter: Option<f64>,
    /// How well it runs on this PC, 0..100, from the three figures above.
    pub score: Option<u32>,
}

/// Share of a session's moments whose slowest frames took more than twice as long as usual.
pub fn stutter_share(report: &SessionReport) -> Option<f64> {
    let counted: Vec<&FrameSample> = report
        .samples
        .iter()
        .filter(|sample| report.whole_session || sample.at >= report.skip_seconds)
        .collect();
    if counted.len() < 10 || report.median_fps <= 0.0 {
        return None;
    }
    let stutters = counted
        .iter()
        .filter(|sample| {
            sample.low1.filter(|low| *low > 0.0).unwrap_or(sample.fps) < report.median_fps / 2.0
        })
        .count();
    Some(stutters as f64 / counted.len() as f64)
}

/// Half of the score is the average (60 fps is full marks), 30 points are the slowest 1% (45 fps),
/// and 20 are for stutters (none is full marks, a tenth of the time is zero).
fn port_score(avg: f64, low1: f64, stutter: Option<f64>) -> Option<u32> {
    if avg <= 0.0 || low1 <= 0.0 {
        return None;
    }
    let part = |value: f64, full: f64| (value / full).clamp(0.0, 1.0);
    let smooth = 1.0 - part(stutter.unwrap_or(0.0), 0.1);
    Some((50.0 * part(avg, 60.0) + 30.0 * part(low1, 45.0) + 20.0 * smooth).round() as u32)
}

/// Runs per port, ordered by weighted average from best to worst.
pub fn port_groups(rows: &[SessionReport]) -> Vec<PortGroup> {
    let mut grouped: BTreeMap<String, Vec<&SessionReport>> = BTreeMap::new();
    for row in rows {
        grouped.entry(row.port_id.clone()).or_default().push(row);
    }

    let mut groups: Vec<PortGroup> = grouped
        .into_iter()
        .map(|(port_id, runs)| {
            let framed: Vec<&SessionReport> = runs
                .iter()
                .copied()
                .filter(|row| row.has_frames())
                .collect();
            let last = runs
                .iter()
                .copied()
                .max_by(|a, b| a.started.total_cmp(&b.started))
                .expect("group is non-empty");
            let avg_fps = weighted_fps(framed.iter().copied(), |row| row.avg_fps);
            let low1_fps = weighted_fps(framed.iter().copied(), |row| row.low1_fps);
            let (mut stuttered, mut measured) = (0.0, 0.0);
            for run in &framed {
                if let Some(share) = stutter_share(run) {
                    let weight = run.seconds.max(1.0);
                    stuttered += share * weight;
                    measured += weight;
                }
            }
            let stutter = (measured > 0.0).then(|| stuttered / measured);
            PortGroup {
                port_id,
                // A port that was renamed is still one port.
                name: last.port_name.clone(),
                runs: runs.len(),
                avg_fps,
                low1_fps,
                stutter,
                score: port_score(avg_fps, low1_fps, stutter),
                played_seconds: runs.iter().map(|row| row.seconds.max(0.0)).sum(),
                last_started: last.started,
                last_short: last.started_short.clone(),
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.avg_fps
            .total_cmp(&a.avg_fps)
            .then_with(|| a.port_id.cmp(&b.port_id))
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompareBand {
    pub runs: usize,
    pub avg_fps: f64,
    pub low1_fps: f64,
    pub median_fps: f64,
    pub avg_delta: f64,
    pub low1_delta: f64,
    pub median_delta: f64,
}

/// This run against the port's own other runs, or `None` when there is nothing to compare.
pub fn compare_band(all: &[SessionReport], report: &SessionReport) -> Option<CompareBand> {
    if !report.has_frames() {
        return None;
    }
    let runs: Vec<&SessionReport> = all
        .iter()
        .filter(|row| row.port_id == report.port_id && row.has_frames())
        .collect();
    if runs.len() < 2 {
        return None;
    }
    let avg_fps = weighted_fps(runs.iter().copied(), |row| row.avg_fps);
    let low1_fps = weighted_fps(runs.iter().copied(), |row| row.low1_fps);
    let median_fps = weighted_fps(runs.iter().copied(), |row| row.median_fps);
    Some(CompareBand {
        runs: runs.len(),
        avg_fps,
        low1_fps,
        median_fps,
        avg_delta: report.avg_fps - avg_fps,
        low1_delta: report.low1_fps - low1_fps,
        median_delta: report.median_fps - median_fps,
    })
}

/// The calendar day of a moment on this PC's clock, counted from 1970.
pub fn local_day(epoch: f64) -> i64 {
    let seconds = epoch.floor() as i64;
    (seconds + vl_platform::clock::local_offset_seconds(seconds)).div_euclid(86_400)
}

fn day_text(day: i64) -> String {
    let (_, month, day) = civil_from_days(day);
    format_short(month, day)
}

/// Play time in one bar of the activity chart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayBucket {
    pub label: String,
    pub seconds: f64,
    pub runs: usize,
}

/// Play time over the last `days` days up to today, `step` days to a bar, oldest first.
pub fn play_buckets(rows: &[SessionReport], now: i64, days: i64, step: i64) -> Vec<PlayBucket> {
    let step = step.max(1);
    let count = (days.max(1) + step - 1) / step;
    let today = local_day(now as f64);
    let mut buckets: Vec<PlayBucket> = (0..count)
        .map(|index| {
            let last = today - (count - 1 - index) * step;
            PlayBucket {
                label: if step == 1 {
                    day_text(last)
                } else {
                    format!("{} to {}", day_text(last - step + 1), day_text(last))
                },
                ..PlayBucket::default()
            }
        })
        .collect();
    for row in rows.iter().filter(|row| row.started > 0.0) {
        // A clock that was ahead counts as today.
        let age = (today - local_day(row.started)).max(0);
        if let Some(bucket) = usize::try_from(count - 1 - age / step)
            .ok()
            .and_then(|index| buckets.get_mut(index))
        {
            bucket.seconds += row.seconds.max(0.0);
            bucket.runs += 1;
        }
    }
    buckets
}

/// Days in a row with a session, ending today or yesterday.
pub fn streak_days(rows: &[SessionReport], now: i64) -> usize {
    let days: BTreeSet<i64> = rows
        .iter()
        .filter(|row| row.started > 0.0)
        .map(|row| local_day(row.started))
        .collect();
    let today = local_day(now as f64);
    let mut day = if days.contains(&today) {
        today
    } else {
        today - 1
    };
    let mut count = 0;
    while days.contains(&day) {
        count += 1;
        day -= 1;
    }
    count
}

/// How even a run felt, from how far its slowest moments fall below its average.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Steadiness {
    Smooth,
    Dips,
    Stutters,
}

impl Steadiness {
    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth",
            Self::Dips => "Some dips",
            Self::Stutters => "Stutters",
        }
    }
}

pub fn steadiness(report: &SessionReport) -> Option<Steadiness> {
    if !report.has_frames() || report.avg_fps <= 0.0 || report.low1_fps <= 0.0 {
        return None;
    }
    Some(match report.low1_fps / report.avg_fps {
        ratio if ratio >= 0.65 => Steadiness::Smooth,
        ratio if ratio >= 0.4 => Steadiness::Dips,
        _ => Steadiness::Stutters,
    })
}

/// The Statistics hint line under the title.
pub fn home_hint(rows: &[SessionReport]) -> String {
    if rows.is_empty() {
        return EMPTY_HINT.to_owned();
    }
    let total_seconds: f64 = rows.iter().map(|row| row.seconds.max(0.0)).sum();
    let framed = rows.iter().filter(|row| row.has_frames()).count();
    format!(
        "{} {} · {} played · {} with frame times · the last 20 per port. Open a card for the full report.",
        rows.len(),
        if rows.len() == 1 {
            "session"
        } else {
            "sessions"
        },
        duration_text(total_seconds),
        framed
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("vl-sessions-{tag}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(root: &Path, relative: &str, contents: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn report(
        port_id: &str,
        port_name: &str,
        seconds: f64,
        measured_seconds: f64,
        avg: f64,
        median: f64,
        low1: f64,
        frames: i64,
        started: f64,
    ) -> SessionReport {
        SessionReport {
            key: format!("{port_id}/test"),
            id: "test".to_owned(),
            port_id: port_id.to_owned(),
            port_name: port_name.to_owned(),
            build: "v1".to_owned(),
            started,
            started_text: "1 Jan 2026, 00:00".to_owned(),
            started_short: "1 Jan".to_owned(),
            seconds,
            measured_seconds,
            skip_seconds: 120.0,
            avg_fps: avg,
            median_fps: median,
            low1_fps: low1,
            frames,
            duration_text: duration_text(seconds),
            ..SessionReport::default()
        }
    }

    #[test]
    fn play_time_lands_on_the_right_day_and_streaks_count_back() {
        let now = 1_766_500_000_i64;
        let run = |days_ago: i64, seconds: f64| SessionReport {
            started: (now - days_ago * 86_400) as f64,
            seconds,
            ..SessionReport::default()
        };
        let rows = [
            run(0, 60.0),
            run(0, 30.0),
            run(1, 10.0),
            run(3, 5.0),
            run(40, 9.0),
        ];
        let week = play_buckets(&rows, now, 7, 1);
        assert_eq!(week.len(), 7);
        assert_eq!((week[6].seconds, week[6].runs), (90.0, 2));
        assert_eq!((week[5].seconds, week[4].runs, week[3].runs), (10.0, 0, 1));
        assert_eq!(week.iter().map(|day| day.runs).sum::<usize>(), 4);
        let quarter = play_buckets(&rows, now, 91, 7);
        assert_eq!(quarter.len(), 13);
        assert_eq!(quarter.iter().map(|week| week.runs).sum::<usize>(), 5);
        assert_eq!(streak_days(&rows, now), 2);
        assert_eq!(streak_days(&rows[2..], now), 1);
        assert_eq!(streak_days(&rows[3..], now), 0);
    }

    #[test]
    fn steadiness_compares_the_slowest_moments_with_the_average() {
        let run = |avg_fps: f64, low1_fps: f64| SessionReport {
            avg_fps,
            low1_fps,
            frames: 100,
            ..SessionReport::default()
        };
        assert_eq!(steadiness(&run(60.0, 45.0)), Some(Steadiness::Smooth));
        assert_eq!(steadiness(&run(60.0, 30.0)), Some(Steadiness::Dips));
        assert_eq!(steadiness(&run(60.0, 10.0)), Some(Steadiness::Stutters));
        assert_eq!(steadiness(&run(60.0, 0.0)), None);
    }

    #[test]
    fn loader_accepts_both_schemas_and_skips_corrupt_or_empty_json() {
        let root = temp_root("load");
        write_file(
            &root,
            "sessions/alpha/20261219-210000.json",
            r#"{
                "id":"20261219-210000","portId":"alpha","portName":"Alpha Port","build":"v1.3.1",
                "gpu":"AMD/NVIDIA","machine":"RTX 5070 · Ryzen 5 · 31 GB",
                "started":"2026-12-19T21:00:00.123-06:00",
                "seconds":705.6747922,"measuredSeconds":585.6747922,"skipSeconds":120,
                "avgFps":61.6,"medianFps":62,"low5Fps":61,"low1Fps":60.5,"frames":36076,
                "peakWorkingSet":9663676416,"peakPaged":0,"peakRamPercent":90.035,
                "peakVramGb":8.2032,"avgCpuPercent":98.4,"exitCode":0,
                "bands":[{"label":"<15","seconds":2.5,"percent":0.4},{"label":"60+","seconds":703,"percent":99.6}],
                "samples":[{"at":3.0,"fps":60,"low5":null,"low1":null,"frames":0},{"at":1.0,"fps":58,"low5":55,"low1":50,"frames":120}],
                "systemSamples":[{"at":5.0,"cpu":45,"ram":71.2,"vram":6.56},{"at":0.0,"cpu":20,"ram":50,"vram":2.0}],
                "frameSource":"build","wholeSession":false,
                "buildNotes":["DLSS enabled"],"shots":["shot-1.png"],"shotSeconds":[12.5]
            }"#,
        );
        write_file(
            &root,
            "sessions/beta/snake.json",
            r#"{
                "id":"snake","port_id":"beta","port_name":"Beta","build":"v0.6.3",
                "gpu":"Intel","machine":"Arc · i5 · 16 GB","started":0,
                "seconds":55,"measured_seconds":55,"skip_seconds":120,
                "avg_fps":59.3,"median_fps":60,"low5_fps":50,"low1_fps":50,"frames":0,
                "peak_working_set":1572864,"peak_ram_percent":50.5,"peak_vram_gb":1.25,
                "avg_cpu_percent":22,"bands":[{"label":"30-40","seconds":55,"percent":100}],
                "samples":[{"t":0,"fps":59},{"t":12.5,"fps":60.5}],
                "system_samples":[{"t":0,"cpu":10,"ram":20,"vram":1.0}],
                "frame_source":"build","whole_session":true,
                "build_notes":["FSR 2.1"],"shots":["a.png","b.png"],"shot_seconds":[5,20]
            }"#,
        );
        write_file(
            &root,
            "sessions/bare/minimal.json",
            r#"{"id":"minimal","port_id":"bare","started":1766084400}"#,
        );
        write_file(&root, "sessions/beta/empty.json", "");
        write_file(&root, "sessions/beta/broken.json", "{not json");
        write_file(&root, "sessions/beta/object.json", "{}");
        write_file(&root, "sessions/beta/array.json", "[]");
        write_file(&root, "sessions/beta/ignored.txt", "{\"id\":\"x\"}");

        let snapshot = SessionsSnapshot::load(&root);
        assert_eq!(snapshot.reports.len(), 3);

        let camel = snapshot
            .reports
            .iter()
            .find(|r| r.key == "alpha/20261219-210000")
            .expect("camel report");
        assert_eq!(camel.port_name, "Alpha Port");
        assert_eq!(camel.build, "v1.3.1");
        assert_eq!(camel.started_text, "19 Dec 2026, 21:00");
        assert_eq!(camel.started_short, "19 Dec");
        assert_eq!(camel.duration_text, "11 min 45 s");
        assert_eq!(camel.peak_memory_text, "9.0 GB");
        assert_eq!(camel.avg_fps, 61.6);
        assert_eq!(camel.median_fps, 62.0);
        assert_eq!(camel.low1_fps, 60.5);
        assert_eq!(camel.frames, 36076);
        assert!(camel.has_frames());
        assert_eq!(camel.samples.len(), 2);
        assert_eq!(camel.samples[0].at, 1.0, "samples are sorted by time");
        assert_eq!(camel.samples[0].low1, Some(50.0));
        assert_eq!(camel.samples[1].low1, None);
        assert_eq!(camel.system_samples[0].at, 0.0);
        assert_eq!(camel.system_samples[1].vram, 6.56);
        assert_eq!(camel.bands[1].label, "60+");
        assert_eq!(camel.build_notes, vec!["DLSS enabled"]);
        assert_eq!(camel.shots, vec!["shot-1.png"]);
        assert_eq!(camel.shot_seconds, vec![12.5]);
        assert_eq!(camel.machine, "RTX 5070 · Ryzen 5 · 31 GB");
        assert!(!camel.whole_session);

        let snake = snapshot
            .reports
            .iter()
            .find(|r| r.key == "beta/snake")
            .expect("snake report");
        assert_eq!(snake.port_name, "Beta");
        assert_eq!(snake.started_text, started_from_epoch(0.0).1);
        assert_eq!(snake.duration_text, "55 s");
        assert_eq!(snake.peak_memory_text, "1.5 MB");
        assert_eq!(snake.avg_fps, 59.3);
        assert_eq!(snake.frames, 0);
        assert!(snake.has_frames(), "samples alone count as frame data");
        assert_eq!(snake.samples[1].fps, 60.5);
        assert_eq!(snake.system_samples[0].ram, 20.0);
        assert_eq!(snake.bands[0].seconds, 55.0);
        assert_eq!(snake.build_notes, vec!["FSR 2.1"]);
        assert_eq!(snake.shots, vec!["a.png", "b.png"]);
        assert_eq!(snake.shot_seconds, vec![5.0, 20.0]);
        assert!(snake.whole_session);

        let bare = snapshot
            .reports
            .iter()
            .find(|r| r.key == "bare/minimal")
            .expect("minimal report");
        assert_eq!(bare.port_name, "bare");
        assert_eq!(bare.build, "unknown");
        assert_eq!(bare.skip_seconds, 120.0);
        assert_eq!(bare.started_text, started_from_epoch(1_766_084_400.0).1);
        assert!(!bare.has_frames());
        assert_eq!(bare.duration_text, "0 s");

        let ordered: Vec<&str> = snapshot.reports.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(
            ordered,
            vec!["alpha/20261219-210000", "bare/minimal", "beta/snake"]
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn date_cycle_and_epoch_conversion() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        let leap = days_from_civil(2000, 2, 29);
        assert_eq!(civil_from_days(leap), (2000, 2, 29));
        let end = days_from_civil(2026, 12, 31);
        assert_eq!(civil_from_days(end), (2026, 12, 31));

        let (sort, text, short) = started_from_string("2026-12-05T09:07:59.123+00:00");
        // Reports carry UTC or an offset and are shown on this PC's own clock.
        let local = crate::store::local_iso(sort as i64);
        assert_eq!(sort as i64, 1_796_461_620);
        assert_eq!(
            text,
            format!(
                "{} Dec 2026, {}",
                local[8..10].trim_start_matches('0'),
                &local[11..16]
            )
        );
        assert!(short.ends_with(" Dec"));
        assert_eq!(started_from_string("").1, "—");
        assert_eq!(
            started_from_string("2026-02-31T10:00").1,
            "2026-02-31T10:00"
        );
    }

    #[test]
    fn duration_bytes_clock_count_and_delta_formatting() {
        assert_eq!(duration_text(55.0), "55 s");
        assert_eq!(duration_text(59.9), "59 s");
        assert_eq!(duration_text(68.0), "1 min 08 s");
        assert_eq!(duration_text(119.0), "1 min 59 s");
        assert_eq!(duration_text(3600.0), "1 h 00 min");
        assert_eq!(duration_text(7500.0), "2 h 05 min");
        assert_eq!(duration_text(-4.0), "0 s");
        assert_eq!(duration_text(f64::NAN), "0 s");

        assert_eq!(clock_text(59.0), "0:59");
        assert_eq!(clock_text(68.0), "1:08");
        assert_eq!(clock_text(3601.0), "1:00:01");

        assert_eq!(bytes_text(9_663_676_416), "9.0 GB");
        assert_eq!(bytes_text(1_572_864), "1.5 MB");
        assert_eq!(bytes_text(2048), "2 KB");
        assert_eq!(bytes_text(512), "512 B");
        assert_eq!(bytes_text(-10), "0 B");

        assert_eq!(count_text(36_076), "36,076");
        assert_eq!(count_text(999), "999");
        assert_eq!(count_text(1_234_567), "1,234,567");

        assert_eq!(delta_text(44.84), "+44.8 fps");
        assert_eq!(delta_text(-673.61), "-673.6 fps");
        assert_eq!(delta_text(-0.01), "+0.0 fps");
        assert_eq!(delta_text(f64::NAN), "—");

        assert_eq!(optional_decimal_text(60.0), "60");
        assert_eq!(optional_decimal_text(60.5), "60.5");
        assert_eq!(optional_decimal_text(0.0), "0");
    }

    #[test]
    fn weighting_summary_groups_and_compare_deltas() {
        let first = report("alpha", "Alpha", 100.0, 100.0, 60.0, 50.0, 40.0, 500, 300.0);
        let second = report("alpha", "Alpha", 50.0, 0.0, 90.0, 80.0, 20.0, 200, 200.0);
        let unrelated = report("beta", "Beta", 30.0, 30.0, 50.0, 45.0, 30.0, 100, 100.0);
        let no_frames = report(
            "alpha", "Alpha", 1000.0, 1000.0, 999.0, 999.0, 999.0, 0, 400.0,
        );
        let rows = vec![
            first.clone(),
            second.clone(),
            unrelated.clone(),
            no_frames.clone(),
        ];

        let avg = weighted_fps(rows.iter().take(2), |row| row.avg_fps);
        assert_close(avg, (60.0 * 100.0 + 90.0 * 50.0) / 150.0);

        let summary = summary(&rows);
        assert_eq!(summary.runs, 4);
        assert_eq!(summary.framed_runs, 3);
        assert_eq!(summary.ports, 2);
        assert_close(summary.total_seconds, 1180.0);
        assert_close(
            summary.avg_fps,
            (60.0 * 100.0 + 90.0 * 50.0 + 50.0 * 30.0) / 180.0,
        );
        assert_close(
            summary.low1_fps,
            (40.0 * 100.0 + 20.0 * 50.0 + 30.0 * 30.0) / 180.0,
        );

        let groups = port_groups(&rows);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].port_id, "alpha");
        assert_eq!(groups[0].name, "Alpha");
        assert_eq!(groups[0].runs, 3);
        assert_close(groups[0].avg_fps, (60.0 * 100.0 + 90.0 * 50.0) / 150.0);
        assert_close(groups[0].low1_fps, (40.0 * 100.0 + 20.0 * 50.0) / 150.0);
        assert_close(groups[0].played_seconds, 1150.0);
        assert_eq!(groups[0].last_short, "1 Jan");
        assert_eq!(groups[1].port_id, "beta");
        assert_eq!(groups[1].name, "Beta");
        assert_eq!(groups[1].runs, 1);
        assert_eq!(groups[1].avg_fps, 50.0);

        let compare = compare_band(&rows, &first).expect("two framed alpha runs");
        assert_eq!(compare.runs, 2);
        assert_close(compare.avg_fps, 70.0);
        assert_close(compare.low1_fps, (40.0 * 100.0 + 20.0 * 50.0) / 150.0);
        assert_close(compare.median_fps, (50.0 * 100.0 + 80.0 * 50.0) / 150.0);
        assert_close(compare.avg_delta, -10.0);
        assert_close(
            compare.low1_delta,
            40.0 - (40.0 * 100.0 + 20.0 * 50.0) / 150.0,
        );
        assert_close(compare.median_delta, -10.0);

        assert!(
            compare_band(&rows, &unrelated).is_none(),
            "one framed beta run"
        );
        assert!(compare_band(&rows, &no_frames).is_none());

        assert_eq!(band_tone("<15"), BandTone::Danger);
        assert_eq!(band_tone("15-20"), BandTone::Warn);
        assert_eq!(band_tone("20-25"), BandTone::Accent);
        assert_eq!(band_tone("25-30"), BandTone::Accent);
        assert_eq!(band_tone("30-40"), BandTone::Success);
        assert_eq!(band_tone("60+"), BandTone::Success);
    }

    #[test]
    fn home_hint_singular_and_empty() {
        assert_eq!(home_hint(&[]), EMPTY_HINT);
        let one = report("a", "A", 55.0, 55.0, 60.0, 60.0, 50.0, 100, 1.0);
        assert_eq!(
            home_hint(std::slice::from_ref(&one)),
            "1 session · 55 s played · 1 with frame times · the last 20 per port. Open a card for the full report."
        );
        let no_frames = report("b", "B", 65.0, 0.0, 0.0, 0.0, 0.0, 0, 0.0);
        assert_eq!(
            home_hint(&[one, no_frames]),
            "2 sessions · 2 min 00 s played · 1 with frame times · the last 20 per port. Open a card for the full report."
        );
    }
}
