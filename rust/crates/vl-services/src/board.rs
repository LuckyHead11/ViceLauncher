//! Vice Board client: live Play data, reviews and session sharing.
//!
//! Mirrors the Windows client (`src/Services/BoardClient.cs`, `BoardView.cs` and
//! `ReleaseNotes.cs`). Reading the public board and the release notes never needs sharing
//! consent; sending a review is an explicit action and a session report needs `shareData`.

use crate::net;
use crate::progress::Reporter;
use crate::score::{self, Rig};
use crate::sessions::SessionReport;
use crate::store;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vl_core::settings::Settings;

pub const DEFAULT_URL: &str = "https://vice.kirbybirdies.com";
pub const WEBSITE: &str = "https://luckyhead11.github.io/ViceLauncher/";
const ALL_RELEASES_URL: &str = "https://github.com/LuckyHead11/ViceLauncher/releases";
const RELEASES_URL: &str =
    "https://api.github.com/repos/LuckyHead11/ViceLauncher/releases?per_page=6";
const ATOM_URL: &str = "https://github.com/LuckyHead11/ViceLauncher/releases.atom";
const HISTORY_HOURS: i64 = 48;
const HISTORY_CACHE: &str = "board-history.json";
const BOARD_CACHE: &str = "board.json";
const RELEASES_CACHE: &str = "releases.json";
/// Board counts and history refresh quickly; release notes can stay an hour.
const BOARD_TTL_SECS: i64 = 60;
const RELEASES_TTL_SECS: i64 = 3600;
/// At most five screenshots go with one share (`SessionShots.UploadMax`).
pub const UPLOAD_MAX: usize = 5;
/// The board refuses a decoded screenshot over 3 MB (`_decode_session_shot`).
const SHOT_MAX_BYTES: usize = 3 * 1024 * 1024;

// --------------------------------------------------------------------------------- board data

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardTrend {
    pub id: String,
    pub name: String,
    pub playing: i64,
    pub delta: i64,
}

/// The board's last hours as a dense grid: `None` is a slot nobody recorded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardHistory {
    pub online: Vec<Option<i64>>,
    pub playing: Vec<Option<i64>>,
    pub peak_online: i64,
    pub peak_playing: i64,
    pub last_online: i64,
    pub last_playing: i64,
    pub trending: Vec<BoardTrend>,
}

/// What the board says about one port (`BoardView.cs` `BoardPort`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardPort {
    pub id: String,
    pub name: String,
    pub gpu: String,
    pub playing: i64,
    pub online: i64,
    pub reviews: i64,
    pub verdict: Option<f64>,
    pub score: Option<i64>,
    pub verified: bool,
}

/// The whole `/api/board` answer (`BoardView.cs` `BoardSnapshot`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardSnapshot {
    pub online: i64,
    pub playing: i64,
    pub installs: i64,
    pub reviews: i64,
    pub mean_verdict: Option<f64>,
    pub ports: Vec<BoardPort>,
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn int(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn num(value: &Value, key: &str) -> Option<f64> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn read_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| parse_json(&raw))
}

fn series(value: &Value, key: &str) -> Vec<Option<i64>> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().map(Value::as_i64).collect())
        .unwrap_or_default()
}

/// `/api/history` -> the chart lines and the rising ports over the last day.
pub fn parse_history(root: &Value) -> BoardHistory {
    let online = series(root, "online");
    let playing = series(root, "playing");
    let step = int(root, "step");
    let step = if step > 0 { step } else { 900 };
    let back = (24 * 3600 / step).max(1) as usize;
    BoardHistory {
        peak_online: online.iter().flatten().copied().max().unwrap_or(0),
        peak_playing: playing.iter().flatten().copied().max().unwrap_or(0),
        last_online: online.iter().rev().flatten().next().copied().unwrap_or(0),
        last_playing: playing.iter().rev().flatten().next().copied().unwrap_or(0),
        trending: rising_ports(root, back),
        online,
        playing,
    }
}

/// Rising ports over the last day: latest players minus the count a day earlier.
fn rising_ports(root: &Value, back: usize) -> Vec<BoardTrend> {
    let mut rising = Vec::new();
    let Some(ports) = root.get("ports").and_then(Value::as_array) else {
        return rising;
    };
    for port in ports {
        let values = series(port, "playing");
        let Some(last_index) = values.iter().rposition(Option::is_some) else {
            continue;
        };
        let mut prior_index = last_index.saturating_sub(back);
        while prior_index > 0 && values[prior_index].is_none() {
            prior_index -= 1;
        }
        let now = values[last_index].unwrap_or(0);
        let before = values[prior_index].unwrap_or(now);
        if now <= 0 && before <= 0 {
            continue;
        }
        let id = str_of(port, "id");
        if id.is_empty() {
            continue;
        }
        rising.push(BoardTrend {
            id: id.to_owned(),
            name: str_of(port, "name").to_owned(),
            playing: now,
            delta: now - before,
        });
    }
    rising.retain(|trend| trend.delta > 0);
    rising.sort_by(|a, b| {
        b.delta
            .cmp(&a.delta)
            .then_with(|| b.playing.cmp(&a.playing))
    });
    rising.truncate(3);
    rising
}

/// `/api/board` -> totals, the mean verdict and each port's counts.
pub fn parse_board(root: &Value) -> BoardSnapshot {
    let ports = root
        .get("ports")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|port| BoardPort {
                    id: str_of(port, "id").to_owned(),
                    name: str_of(port, "name").to_owned(),
                    gpu: str_of(port, "gpu").to_owned(),
                    playing: int(port, "playing"),
                    online: int(port, "online"),
                    reviews: int(port, "reviews"),
                    verdict: num(port, "verdict"),
                    score: port.get("score").and_then(Value::as_i64),
                    verified: port
                        .get("verified")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();
    let summary = root.get("reviews");
    let total = summary.map(|reviews| int(reviews, "total")).unwrap_or(0);
    let mean_verdict = if total > 0 {
        summary
            .and_then(|reviews| reviews.get("verdict"))
            .and_then(Value::as_object)
            .map(|spread| {
                let sum: f64 = spread
                    .iter()
                    .filter_map(|(score, count)| {
                        let score: i32 = score.parse().ok()?;
                        Some(score as f64 * count.as_i64()? as f64)
                    })
                    .sum();
                (sum / total as f64 * 10.0).round() / 10.0
            })
    } else {
        None
    };
    BoardSnapshot {
        online: int(root, "online"),
        playing: int(root, "playing"),
        installs: int(root, "installs"),
        reviews: total,
        mean_verdict,
        ports,
    }
}

/// The cached history in `<cache>/board-history.json`, when it holds at least one point.
pub fn cached_history(cache: &Path) -> Option<BoardHistory> {
    let history = parse_history(&read_json(&cache.join(HISTORY_CACHE))?);
    let has_points =
        history.online.iter().any(Option::is_some) || history.playing.iter().any(Option::is_some);
    has_points.then_some(history)
}

/// The cached board counts in `<cache>/board.json`.
pub fn cached_board(cache: &Path) -> Option<BoardSnapshot> {
    Some(parse_board(&read_json(&cache.join(BOARD_CACHE))?))
}

// -------------------------------------------------------------------------------- public reads

/// Where the board answers: the custom `boardUrl` setting, or the real one.
pub fn base_url(settings: &Settings) -> String {
    let custom = settings.string("boardUrl").map(str::trim).unwrap_or("");
    if custom.is_empty() {
        DEFAULT_URL.to_owned()
    } else {
        custom.trim_end_matches('/').to_owned()
    }
}

/// Refresh the Play tab's public board data and release notes into `<local_root>/cache`.
pub fn refresh_play(
    local_root: &Path,
    settings: &Settings,
    progress: &Reporter,
) -> Result<String, String> {
    let cache = local_root.join("cache");
    let base = base_url(settings);
    let mut refreshed: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    let mut history_note = None;
    let mut release_note = None;
    let mut board_readable = false;

    progress.progress(Some(10.0), "Reading the Vice Board\u{2026}");
    match net::get_text_cached_with(
        &format!("{base}/api/history?hours={HISTORY_HOURS}"),
        Some(settings),
        &cache.join(HISTORY_CACHE),
        BOARD_TTL_SECS,
        false,
        &|body| parse_json(body).is_some(),
    ) {
        Ok((body, info)) => match parse_json(&body) {
            Some(value) => {
                let history = parse_history(&value);
                board_readable = true;
                let mut note = format!(
                    "{} online \u{b7} {} playing \u{b7} peak {}",
                    history.last_online, history.last_playing, history.peak_online
                );
                if !history.trending.is_empty() {
                    note.push_str(&format!(" \u{b7} {} trending", history.trending.len()));
                }
                history_note = Some(note);
                if let Some(error) = info.stale_error {
                    failed.push(format!("board chart refresh ({error})"));
                }
                refreshed.push(if info.from_cache {
                    "board chart (cached)".to_owned()
                } else {
                    "board chart".to_owned()
                });
            }
            None => failed.push("board chart (unreadable answer)".to_owned()),
        },
        Err(error) => failed.push(format!("board chart ({error})")),
    }

    if board_readable {
        progress.progress(Some(45.0), "Reading the board counts\u{2026}");
        match net::get_text_cached_with(
            &format!("{base}/api/board"),
            Some(settings),
            &cache.join(BOARD_CACHE),
            BOARD_TTL_SECS,
            false,
            &|body| parse_json(body).is_some(),
        ) {
            Ok((body, info)) if parse_json(&body).is_some() => {
                if let Some(error) = info.stale_error {
                    failed.push(format!("board counts refresh ({error})"));
                }
                refreshed.push(if info.from_cache {
                    "board counts (cached)".to_owned()
                } else {
                    "board counts".to_owned()
                });
            }
            Ok(_) => failed.push("board counts (unreadable answer)".to_owned()),
            Err(error) => failed.push(format!("board counts ({error})")),
        }
    }

    if board_readable {
        progress.progress(Some(60.0), "Reading the reviews\u{2026}");
        match crate::community::refresh(&cache, &base, settings) {
            Ok(()) => refreshed.push("reviews".to_owned()),
            Err(error) => failed.push(format!("reviews ({error})")),
        }
    }

    progress.progress(Some(75.0), "Reading the release notes\u{2026}");
    match fetch_releases(settings, &cache) {
        Ok((body, count, cached)) => match save_cache(&cache.join(RELEASES_CACHE), &body) {
            Ok(()) => {
                let mut note = format!("{count} release note{}", if count == 1 { "" } else { "s" });
                if cached {
                    note.push_str(" (cached)");
                }
                release_note = Some(note);
                refreshed.push(if cached {
                    "release notes (cached)".to_owned()
                } else {
                    "release notes".to_owned()
                });
            }
            Err(error) => failed.push(format!("release notes cache ({error})")),
        },
        Err(error) => failed.push(format!("release notes ({error})")),
    }
    progress.progress(Some(100.0), "Play data refreshed");

    if refreshed.is_empty() {
        return Err(format!(
            "The board could not be refreshed: {}. Check your connection, then try again.",
            failed.join("; ")
        ));
    }
    let mut summary = Vec::new();
    if let Some(note) = history_note {
        summary.push(note);
    }
    if let Some(note) = release_note {
        summary.push(note);
    }
    let mut message = if summary.is_empty() {
        format!("Refreshed {}.", refreshed.join(" and "))
    } else {
        format!("Play refreshed: {}.", summary.join(" \u{b7} "))
    };
    if !failed.is_empty() {
        message.push_str(&format!(" Kept the old cache for: {}.", failed.join("; ")));
    }
    Ok(message)
}

/// GitHub releases (raw API JSON, so `play.rs` can read them), or the Atom feed when the
/// API is rate-limited or down (`ReleaseNotes.cs` `GetAsync`).
fn fetch_releases(settings: &Settings, cache: &Path) -> Result<(String, usize, bool), String> {
    let api = net::get_text_cached_with(
        RELEASES_URL,
        Some(settings),
        &cache.join(RELEASES_CACHE),
        RELEASES_TTL_SECS,
        false,
        &|body| parse_json(body).is_some_and(|value| !stable_releases(&value).is_empty()),
    );
    let api_error = match api {
        Ok((body, info)) => {
            if let Some(value) = parse_json(&body) {
                let count = stable_releases(&value).len();
                if count > 0 {
                    return Ok((body, count, info.from_cache || info.stale_error.is_some()));
                }
            }
            "the GitHub API returned no stable releases".to_owned()
        }
        Err(error) => error,
    };
    // GitHub's API limit is 60 an hour per address; the release feed has no such limit.
    match net::get_text(ATOM_URL, Some(settings)) {
        Ok(xml) => {
            let notes = atom_releases(&xml);
            if notes.is_empty() {
                return Err(format!("{api_error}; the release feed was empty"));
            }
            let count = notes.len();
            Ok((Value::Array(notes).to_string(), count, false))
        }
        Err(error) => Err(format!("{api_error}; {error}")),
    }
}

fn save_cache(path: &Path, text: &str) -> Result<(), String> {
    store::atomic_write(path, text.as_bytes()).map_err(|error| error.to_string())
}

// --------------------------------------------------------------------------------- releases

pub(crate) struct GithubRelease {
    pub tag: String,
    pub name: String,
    pub published_at: String,
    pub body: String,
    pub url: String,
}

/// Stable releases with a tag, newest first (`ReleaseNotes.Parse`).
pub(crate) fn stable_releases(value: &Value) -> Vec<GithubRelease> {
    let mut notes: Vec<GithubRelease> = value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    if item.get("draft").and_then(Value::as_bool) == Some(true)
                        || item.get("prerelease").and_then(Value::as_bool) == Some(true)
                    {
                        return None;
                    }
                    let tag = str_of(item, "tag_name").trim();
                    if tag.is_empty() {
                        return None;
                    }
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(tag);
                    let url = str_of(item, "html_url").trim();
                    Some(GithubRelease {
                        tag: tag.to_owned(),
                        name: name.to_owned(),
                        published_at: str_of(item, "published_at").to_owned(),
                        body: str_of(item, "body").to_owned(),
                        url: if url.is_empty() {
                            ALL_RELEASES_URL.to_owned()
                        } else {
                            url.to_owned()
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    notes.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    notes
}

/// The `releases.atom` feed as GitHub-API-shaped release objects.
fn atom_releases(xml: &str) -> Vec<Value> {
    let mut notes = Vec::new();
    for entry in xml.split("<entry").skip(1) {
        let entry = entry.split("</entry>").next().unwrap_or(entry);
        let title = collapse_ws(&decode_entities(&tag_text(entry, "title")));
        if title.is_empty() {
            continue;
        }
        let link = atom_link(entry);
        let tag = if link.contains("/releases/tag/") {
            link.rsplit('/').next().unwrap_or("").to_owned()
        } else {
            title.clone()
        };
        let body = atom_body(&tag_text(entry, "content"));
        notes.push(json!({
            "tag_name": tag,
            "name": title,
            "published_at": tag_text(entry, "updated").trim(),
            "body": body,
            "html_url": if link.is_empty() { ALL_RELEASES_URL.to_owned() } else { link },
        }));
        if notes.len() >= 6 {
            break;
        }
    }
    notes
}

fn tag_text(xml: &str, name: &str) -> String {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut search = 0;
    while let Some(found) = xml[search..].find(&open) {
        let start = search + found;
        let after = start + open.len();
        if matches!(
            xml[after..].chars().next(),
            Some('>' | ' ' | '\t' | '\n' | '\r')
        ) {
            let Some(tag_close) = xml[after..].find('>').map(|at| after + at + 1) else {
                return String::new();
            };
            let Some(end) = xml[tag_close..].find(&close).map(|at| tag_close + at) else {
                return String::new();
            };
            return xml[tag_close..end].to_owned();
        }
        search = after;
    }
    String::new()
}

fn atom_link(entry: &str) -> String {
    let mut search = 0;
    while let Some(found) = entry[search..].find("<link") {
        let start = search + found;
        let end = entry[start..]
            .find('>')
            .map(|at| start + at)
            .unwrap_or(entry.len());
        let tag = &entry[start..end];
        if let Some(at) = tag.find("href=\"") {
            let rest = &tag[at + 6..];
            if let Some(quote) = rest.find('"') {
                return decode_entities(&rest[..quote]);
            }
        }
        search = end.max(start + 1);
        if search >= entry.len() {
            break;
        }
    }
    String::new()
}

/// The Atom entry's escaped HTML content as plain text lines.
fn atom_body(raw: &str) -> String {
    let html = decode_entities(raw);
    let mut text = String::new();
    let mut rest = html.as_str();
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = rest[1..end].trim().to_ascii_lowercase();
        if tag.starts_with("/p") {
            text.push_str("\n\n");
        } else if tag.starts_with("br") {
            text.push('\n');
        } else if tag.starts_with("li") {
            text.push_str("\n\u{2022} ");
        }
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
    decode_entities(&text)
        .lines()
        .map(collapse_ws)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find(';').filter(|end| *end <= 12) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            "rsquo" => Some('\u{2019}'),
            "lsquo" => Some('\u{2018}'),
            "ldquo" => Some('\u{201c}'),
            "rdquo" => Some('\u{201d}'),
            "mdash" => Some('\u{2014}'),
            "ndash" => Some('\u{2013}'),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// --------------------------------------------------------------------------------- install id

/// The random id this install is counted by; made once and saved to settings
/// (`BoardClient.InstallId`). Never derived from the machine.
pub fn install_id(local_root: &Path, settings: &Settings) -> String {
    let known = |settings: &Settings| {
        settings
            .string("installId")
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    // The caller's copy can be older than the id another task just saved.
    if let Some(id) = known(settings).or_else(|| known(&store::load_settings(local_root))) {
        return id;
    }
    let id = new_install_id();
    let _ = store::set_setting(local_root, "installId", json!(id));
    id
}

fn new_install_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_nanos())
        .unwrap_or(0);
    let mut bytes = [0u8; 16];
    for (index, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(now);
        hasher.write_u32(std::process::id());
        hasher.write_u8(index as u8);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    // UUID v4 nibbles.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut hex = String::with_capacity(32);
    for byte in bytes {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

// ------------------------------------------------------------------------------------ reviews

/// One review, the fields `BoardClient.ReviewRequest` carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReviewRequest {
    pub port: String,
    /// 1 (Broken) to 5 (Great).
    pub verdict: i64,
    /// menu, prologue, ingame or mission.
    pub reached: Option<String>,
    pub fps: Option<i64>,
    pub resolution: Option<String>,
    pub issues: Vec<String>,
    pub build: Option<String>,
}

/// Sends one review (`BoardClient.ReviewAsync`); a review is an explicit action and public.
pub fn submit_review(
    local_root: &Path,
    settings: &Settings,
    request: &ReviewRequest,
) -> Result<String, String> {
    if request.port.trim().is_empty() {
        return Err("Pick a port to review first.".to_owned());
    }
    if !(1..=5).contains(&request.verdict) {
        return Err("Pick how it ran first.".to_owned());
    }
    if let Some(fps) = request.fps
        && !(1..=2000).contains(&fps)
    {
        return Err(
            "Frames per second should be a number between 1 and 2000, or left empty.".to_owned(),
        );
    }
    let install = install_id(local_root, settings);
    let rig = score::detect_rig(settings.string("gpuAdapter"));
    let body = review_body(&install, &cpu_name(), &rig, request);
    let url = format!("{}/api/review", base_url(settings));
    match post_json(settings, &url, &body) {
        Ok((status, text)) => review_result(status, &text),
        Err(_) => Err("The board could not be reached, so nothing was sent.".to_owned()),
    }
}

fn review_body(install: &str, cpu: &str, rig: &Rig, request: &ReviewRequest) -> Value {
    json!({
        "install": install,
        "port": request.port,
        "verdict": request.verdict,
        "reached": request.reached,
        "fps": request.fps,
        "resolution": request.resolution,
        "issues": request.issues.join(","),
        "cpu": cpu,
        "ram_gb": rig.ram_gb,
        "gpu": rig.gpu_name,
        "os": os_name(),
        "version": env!("CARGO_PKG_VERSION"),
        "build": request.build,
    })
}

fn review_result(status: u16, text: &str) -> Result<String, String> {
    if (200..300).contains(&status) {
        return Ok("Sent. It is on the board.".to_owned());
    }
    if status == 409 {
        return Err(match next_allowed(text) {
            Some(epoch) => format!(
                "This port was already reviewed today. The next one opens {}.",
                utc_clock(epoch)
            ),
            None => "This port was already reviewed today.".to_owned(),
        });
    }
    if status == 422 {
        return Err(server_says(text).unwrap_or_else(|| {
            "The board has not seen this port yet. Run it once, then try again.".to_owned()
        }));
    }
    Err(format!("The board refused the review ({status})."))
}

fn next_allowed(text: &str) -> Option<i64> {
    parse_json(text)?.get("next_allowed")?.as_i64()
}

/// `Tue 00:00 UTC` for an epoch; the board's review gate resets at UTC midnight.
fn utc_clock(epoch: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let day = DAYS[epoch.div_euclid(86400).rem_euclid(7) as usize];
    let rem = epoch.rem_euclid(86400);
    format!("{day} {:02}:{:02} UTC", rem / 3600, (rem % 3600) / 60)
}

// ------------------------------------------------------------------------------ session share

/// One screenshot chosen for a share and how far into the session it was taken.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionShot {
    pub path: String,
    pub at: f64,
}

/// A port report is anonymous only: the anonymous share switch has to be on
/// (`BoardClient.CanShare`).
pub fn can_share(settings: &Settings) -> bool {
    settings.boolean("shareData", false)
}

fn launcher_ping_body(install: &str) -> Value {
    json!({
        "install": install,
        "version": env!("CARGO_PKG_VERSION"),
        "os": os_name(),
    })
}

/// One minimal board heartbeat so launch installs are counted once. It runs on the
/// first launch before any sharing choice, and carries only the random install id,
/// version and OS: no hardware, port, session or settings data.
pub fn record_launcher_ping(local_root: &Path, settings: &Settings) -> bool {
    let install = install_id(local_root, settings);
    let body = launcher_ping_body(&install);
    let url = format!("{}/api/heartbeat", base_url(settings));
    matches!(
        post_json(settings, &url, &body),
        Ok((status, _)) if (200..300).contains(&status)
    )
}

/// The port the board shows as being played on this PC.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Playing {
    pub id: String,
    pub name: String,
    pub gpu: String,
    /// Seconds played in all sessions together.
    pub playtime: i64,
    /// Played with the port's Native engine.
    pub native: bool,
}

/// Marks a session that was played with the Native engine, in its `build`.
pub(crate) const NATIVE_BUILD: &str = " (Native)";

/// The id and name a port has on the board, which lists both engines of these apart.
pub fn board_port(id: &str, name: &str, native: bool) -> (String, String) {
    let label = match id {
        "suspect" => "Suspect",
        "recompdev-tequila" => "Tequila",
        _ => return (id.to_owned(), name.to_owned()),
    };
    if native {
        (format!("{id}-native"), format!("{label} (Native)"))
    } else {
        (id.to_owned(), format!("{label} (Classic)"))
    }
}

const PRESENCE_TICK: Duration = Duration::from_secs(15);
const PRESENCE_IDLE: Duration = Duration::from_secs(5 * 60);
const PRESENCE_PLAYING: Duration = Duration::from_secs(60);

static NOW_PLAYING: Mutex<Option<Playing>> = Mutex::new(None);
/// Reports on their way to the board, so a headless run can let the last one out.
static SENDING: AtomicUsize = AtomicUsize::new(0);

/// Names the running port, or none; the next presence beat reports it.
pub fn set_playing(playing: Option<Playing>) {
    *NOW_PLAYING
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = playing;
}

/// Keeps this launcher counted as open while sharing is on (`BoardClient.Start`): every five
/// minutes, or every minute with a port running. Settings are read again for each beat, so
/// turning sharing off stops it at once.
pub fn start_presence(local_root: PathBuf) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let mut last: Option<(Instant, Option<String>)> = None;
            loop {
                let playing = NOW_PLAYING
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone();
                let id = playing.as_ref().map(|playing| playing.id.clone());
                if presence_due(last.as_ref().map(|(at, id)| (at.elapsed(), id)), &id) {
                    let settings = store::load_settings(&local_root);
                    if can_share(&settings) {
                        last = Some((Instant::now(), id));
                        send_presence(&local_root, &settings, playing.as_ref(), 0);
                    }
                }
                std::thread::sleep(PRESENCE_TICK);
            }
        });
    });
}

/// Starting or stopping a port shows up at the next tick, not at the next idle beat.
fn presence_due(last: Option<(Duration, &Option<String>)>, port: &Option<String>) -> bool {
    let wait = if port.is_some() {
        PRESENCE_PLAYING
    } else {
        PRESENCE_IDLE
    };
    last.is_none_or(|(ago, before)| before != port || ago >= wait)
}

/// Sends the length of a finished run in the background, when sharing is on.
pub fn report_playtime(local_root: &Path, settings: &Settings, playing: Playing, run_seconds: i64) {
    if !can_share(settings) || playing.playtime <= 0 {
        return;
    }
    let local_root = local_root.to_path_buf();
    let settings = settings.clone();
    SENDING.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        send_presence(&local_root, &settings, Some(&playing), run_seconds);
        SENDING.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Waits for reports that are still being sent, at most `wait`.
pub fn flush(wait: Duration) {
    let deadline = Instant::now() + wait;
    while SENDING.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn send_presence(
    local_root: &Path,
    settings: &Settings,
    playing: Option<&Playing>,
    run_seconds: i64,
) {
    let custom = playing.is_some_and(|playing| is_user_runner(local_root, &playing.id));
    let mods = playing
        .filter(|_| !custom)
        .map(|playing| crate::mods::listed_on_port(local_root, &playing.id))
        .unwrap_or_default();
    let mut body = presence_body(
        &install_id(local_root, settings),
        &cpu_name(),
        &score::detect_rig(settings.string("gpuAdapter")),
        playing,
        run_seconds,
        custom,
    );
    if let Some(map) = body.as_object_mut()
        && !mods.is_empty()
    {
        map.insert("mods".to_owned(), json!(mods));
    }
    let url = format!("{}/api/heartbeat", base_url(settings));
    match post_json(settings, &url, &body) {
        Ok((status, _)) if (200..300).contains(&status) => {}
        Ok((status, _)) => {
            crate::debug_log::write("board", &format!("heartbeat answered {status}"));
        }
        Err(error) => crate::debug_log::write("board", &format!("heartbeat failed: {error}")),
    }
}

fn presence_body(
    install: &str,
    cpu: &str,
    rig: &Rig,
    playing: Option<&Playing>,
    run_seconds: i64,
    custom: bool,
) -> Value {
    let listed = playing.map(|playing| board_port(&playing.id, &playing.name, playing.native));
    let port = playing
        .zip(listed.as_ref())
        .map(|(playing, (id, name))| (id.as_str(), name.as_str(), playing.gpu.as_str()));
    let mut body = heartbeat_body(install, cpu, rig, port);
    if let (Some(playing), Some(map)) = (playing, body.as_object_mut()) {
        map.insert("playtime".to_owned(), json!(playing.playtime.max(0)));
        if run_seconds > 0 {
            map.insert("run_seconds".to_owned(), json!(run_seconds.min(86400)));
        }
        // A runner the launcher does not ship: counted, never listed with the real ports.
        if custom {
            map.insert("custom".to_owned(), Value::Bool(true));
        }
    }
    body
}

pub(crate) fn is_user_runner(local_root: &Path, id: &str) -> bool {
    let dir = local_root.join("runners");
    dir.join(format!("{id}.json")).is_file()
        || read_json(&dir.join("index.json"))
            .and_then(|list| list.as_array().cloned())
            .is_some_and(|list| {
                list.iter()
                    .any(|item| str_of(item, "id").eq_ignore_ascii_case(id))
            })
}

/// Sends one session report with up to five chosen screenshots
/// (`BoardClient.ShareSessionAsync`).
pub fn share_session(
    local_root: &Path,
    settings: &Settings,
    report: &SessionReport,
    shots: &[SessionShot],
) -> Result<String, String> {
    if !can_share(settings) {
        return Err(
            "Port reports are anonymous only. Turn on anonymous sharing in Settings, then share again."
                .to_owned(),
        );
    }
    let install = install_id(local_root, settings);
    let chosen: Vec<Value> = shots
        .iter()
        .take(UPLOAD_MAX)
        .filter_map(|shot| {
            let image = encode_shot(&shot.path)?;
            Some(json!({ "at": round_to(shot.at.max(0.0), 1), "image": image }))
        })
        .collect();
    let base = base_url(settings);
    let rig = score::detect_rig(settings.string("gpuAdapter"));
    let (id, name) = listed_as(report);
    // A launcher that just turned sharing on has not checked in yet; the board needs that
    // row before it accepts a report from it. The port row too, if the periodic beat has
    // not run since the port was last played.
    let mut beat = heartbeat_body(&install, &cpu_name(), &rig, Some((&id, &name, &report.gpu)));
    if is_user_runner(local_root, &report.port_id) {
        beat["custom"] = Value::Bool(true);
    }
    let _ = post_json(settings, &format!("{base}/api/heartbeat"), &beat);
    let body = share_body(&install, report, &chosen);
    match post_json(settings, &format!("{base}/api/session"), &body) {
        Ok((status, text)) => share_result(status, &text, chosen.len()),
        Err(_) => Err("The board could not be reached, so nothing was sent.".to_owned()),
    }
}

fn listed_as(report: &SessionReport) -> (String, String) {
    let native = report.build.ends_with(NATIVE_BUILD);
    board_port(&report.port_id, &report.port_name, native)
}

fn share_body(install: &str, report: &SessionReport, screenshots: &[Value]) -> Value {
    let bands: Vec<Value> = report
        .bands
        .iter()
        .map(|band| {
            json!({
                "label": band.label,
                "seconds": band.seconds,
                "percent": band.percent,
            })
        })
        .collect();
    let samples: Vec<Value> = report
        .samples
        .iter()
        .map(|sample| {
            json!({
                "t": round_to(sample.at, 1),
                "fps": round_to(sample.fps, 1),
            })
        })
        .collect();
    let (port, name) = listed_as(report);
    json!({
        "install": install,
        "id": report.id,
        "port": port,
        "name": name,
        "build": report.build,
        "gpu": report.gpu,
        "machine": report.machine,
        "os": os_name(),
        "started": unix_seconds(report.started),
        "seconds": round_to(report.seconds, 1),
        "measured": round_to(report.measured_seconds, 1),
        "whole": report.whole_session,
        "avg": report.avg_fps,
        "median": report.median_fps,
        "low5": report.low5_fps,
        "low1": report.low1_fps,
        "frames": report.frames,
        "peak_working_set": report.peak_working_set,
        "peak_ram": round_to(report.peak_ram_percent, 1),
        "peak_vram": round_to(report.peak_vram_gb, 2),
        "avg_cpu": round_to(report.avg_cpu_percent, 1),
        "bands": bands,
        "samples": samples,
        "notes": report.build_notes,
        "version": env!("CARGO_PKG_VERSION"),
        "screenshots": screenshots,
    })
}

fn share_result(status: u16, text: &str, shots: usize) -> Result<String, String> {
    if (200..300).contains(&status) {
        return Ok(if shots == 0 {
            "Shared. It is on the Vice Board's Sessions page.".to_owned()
        } else {
            format!(
                "Shared with {shots} screenshot{}. It is on the Vice Board's Sessions page.",
                if shots == 1 { "" } else { "s" }
            )
        });
    }
    if status == 413 {
        return Err(if shots == 0 {
            "The board refused the report as too large. Try again in a moment, or update ViceLauncher."
                .to_owned()
        } else {
            "The board refused the report as too large. Try sharing fewer screenshots.".to_owned()
        });
    }
    Err(server_says(text).unwrap_or_else(|| format!("The board refused the report ({status}).")))
}

fn heartbeat_body(install: &str, cpu: &str, rig: &Rig, port: Option<(&str, &str, &str)>) -> Value {
    let mut body = json!({
        "install": install,
        "version": env!("CARGO_PKG_VERSION"),
        "os": os_name(),
        "deck": crate::device::is_steam_deck(),
        "cpu": cpu,
        "pc_gpu": rig.gpu_name,
    });
    if let Some(map) = body.as_object_mut() {
        // The board rejects a zero ram_gb on a heartbeat; omit it until detection knows.
        if rig.ram_gb > 0 {
            map.insert("ram_gb".to_owned(), json!(rig.ram_gb));
        }
        if let Some((id, name, gpu)) = port {
            map.insert("port".to_owned(), json!(id));
            map.insert("name".to_owned(), json!(name));
            map.insert("gpu".to_owned(), json!(gpu));
            map.insert("playtime".to_owned(), json!(0));
        }
    }
    body
}

// ----------------------------------------------------------------------------------- transport

pub(crate) fn post_json(
    settings: &Settings,
    url: &str,
    body: &Value,
) -> Result<(u16, String), String> {
    let payload = body.to_string();
    let result = net::agent(Some(settings))
        .post(url)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .send_string(&payload);
    match result {
        Ok(response) => {
            let status = response.status();
            let text = response.into_string().unwrap_or_default();
            Ok((status, text))
        }
        Err(ureq::Error::Status(status, response)) => {
            let text = response.into_string().unwrap_or_default();
            Ok((status, text))
        }
        Err(error) => Err(error.to_string()),
    }
}

/// The server's own sentence for a refusal, when it sent one.
pub(crate) fn server_says(text: &str) -> Option<String> {
    let value = parse_json(text)?;
    value
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .map(str::to_owned)
}

/// A screenshot as base64, PNG or JPEG under 3 MB; a larger one is made smaller first.
fn encode_shot(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() > SHOT_MAX_BYTES {
        return crate::session_shots::for_sharing(&bytes, SHOT_MAX_BYTES)
            .map(|small| base64(&small));
    }
    let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let jpeg = bytes.starts_with(b"\xff\xd8\xff");
    if !png && !jpeg {
        return None;
    }
    Some(base64(&bytes))
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// "CPU · RAM GB RAM · GPU" for the public review notice.
pub fn review_machine_line(settings: &Settings) -> String {
    let rig = score::detect_rig(settings.string("gpuAdapter"));
    let gpu = if rig.gpu_name.trim().is_empty() {
        "Unknown GPU"
    } else {
        rig.gpu_name.trim()
    };
    format!("{} · {} GB RAM · {}", cpu_name(), rig.ram_gb, gpu)
}

pub fn cpu_name() -> String {
    crate::score::cpu_name()
}

fn round_to(value: f64, digits: i32) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

fn unix_seconds(started: f64) -> i64 {
    if started.is_finite() {
        started.floor() as i64
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{FrameSample, SessionBand};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("vl-board-{tag}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn settings(raw: &str) -> Settings {
        Settings::parse(raw).unwrap()
    }

    fn rig() -> Rig {
        Rig {
            gpu_name: "NVIDIA RTX 5070".to_owned(),
            gpu_vendor: "NVIDIA".to_owned(),
            vram_gb: 12,
            ram_gb: 32,
        }
    }

    fn report() -> SessionReport {
        SessionReport {
            key: "vodka/20261220-120000".to_owned(),
            id: "20261220-120000".to_owned(),
            port_id: "vodka".to_owned(),
            port_name: "Vodka".to_owned(),
            build: "v0.6.3".to_owned(),
            gpu: "NVIDIA".to_owned(),
            machine: "RTX 5070 \u{b7} Ryzen 5 \u{b7} 32 GB".to_owned(),
            started: 1_766_000_000.9,
            seconds: 705.674_792_2,
            measured_seconds: 585.674_792_2,
            whole_session: false,
            avg_fps: 61.64,
            median_fps: 62.0,
            low5_fps: 61.0,
            low1_fps: 60.5,
            frames: 36076,
            peak_working_set: 9_663_676_416,
            peak_ram_percent: 90.035,
            peak_vram_gb: 8.2032,
            avg_cpu_percent: 98.44,
            bands: vec![SessionBand {
                label: "60+".to_owned(),
                seconds: 703.0,
                percent: 99.6,
            }],
            samples: vec![FrameSample {
                at: 3.04,
                fps: 60.06,
                ..Default::default()
            }],
            build_notes: vec!["DLSS enabled".to_owned()],
            ..Default::default()
        }
    }

    #[test]
    fn base_url_prefers_the_setting_and_trims_slashes() {
        assert_eq!(base_url(&settings("{}")), DEFAULT_URL);
        assert_eq!(base_url(&settings(r#"{"boardUrl":"  "}"#)), DEFAULT_URL);
        assert_eq!(
            base_url(&settings(r#"{"boardUrl":"https://board.test/"}"#)),
            "https://board.test"
        );
    }

    #[test]
    fn sharing_consent_follows_share_data() {
        assert!(!can_share(&settings("{}")));
        assert!(!can_share(&settings(r#"{"shareData":false}"#)));
        assert!(!can_share(&settings(r#"{"shareData":"yes"}"#)));
        assert!(can_share(&settings(r#"{"shareData":true}"#)));
    }

    #[test]
    fn install_id_is_a_stable_uuid_and_saves_once() {
        let root = temp_dir("install");
        let first = install_id(&root, &settings("{}"));
        assert_eq!(first.len(), 36);
        let bytes = first.as_bytes();
        assert_eq!(bytes[8], b'-');
        assert_eq!(bytes[13], b'-');
        assert_eq!(bytes[18], b'-');
        assert_eq!(bytes[23], b'-');
        assert_eq!(bytes[14], b'4', "UUID v4");
        assert!(matches!(bytes[19], b'8' | b'9' | b'a' | b'b'));
        let saved = store::load_settings(&root);
        assert_eq!(saved.string("installId"), Some(first.as_str()));
        assert_eq!(install_id(&root, &saved), first, "an existing id is reused");
        let other = new_install_id();
        assert_ne!(first, other);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parse_history_produces_peaks_last_values_and_top_trending() {
        let root: Value = serde_json::from_str(
            r#"{
                "step": 3600,
                "online": [5, null, 7],
                "playing": [2, 3, null],
                "ports": [
                    {"id":"vodka","name":"Vodka","playing":[1, null, 4]},
                    {"id":"flat","name":"Flat","playing":[5, 5, 5]},
                    {"id":"larp","name":"Larp","playing":[null, 1, 5]},
                    {"id":"empty","name":"Empty","playing":[null, null, null]},
                    {"id":"rise","name":"Rise","playing":[2, 2, 7]}
                ]
            }"#,
        )
        .unwrap();
        let history = parse_history(&root);
        assert_eq!(history.online, vec![Some(5), None, Some(7)]);
        assert_eq!(history.playing, vec![Some(2), Some(3), None]);
        assert_eq!(history.peak_online, 7);
        assert_eq!(history.peak_playing, 3);
        assert_eq!(history.last_online, 7);
        assert_eq!(history.last_playing, 3);
        // rising by delta then players: rise (+5, 7) before vodka (+3, 4).
        let trends: Vec<(&str, i64, i64)> = history
            .trending
            .iter()
            .map(|t| (t.id.as_str(), t.delta, t.playing))
            .collect();
        assert_eq!(trends, vec![("rise", 5, 7), ("vodka", 3, 4)]);

        let empty = parse_history(&json!({}));
        assert_eq!(empty, BoardHistory::default());
    }

    #[test]
    fn parse_board_reads_totals_ports_and_mean_verdict() {
        let root: Value = serde_json::from_str(
            r#"{
                "online": 128, "playing": 60, "installs": 410,
                "reviews": {"total": 4, "verdict": {"4": 2, "5": 2}},
                "ports": [
                    {"id":"vodka","name":"Vodka","gpu":"NVIDIA","playing":12,"online":40,
                     "reviews":3,"verdict":4.666,"score":72,"verified":true},
                    {"id":"larp","name":"Larp","gpu":"AMD","playing":0,"online":2,
                     "reviews":0,"verdict":null}
                ]
            }"#,
        )
        .unwrap();
        let board = parse_board(&root);
        assert_eq!(board.online, 128);
        assert_eq!(board.playing, 60);
        assert_eq!(board.installs, 410);
        assert_eq!(board.reviews, 4);
        assert_eq!(board.mean_verdict, Some(4.5));
        assert_eq!(board.ports.len(), 2);
        assert_eq!(board.ports[0].reviews, 3);
        assert_eq!(board.ports[0].verdict, Some(4.666));
        assert_eq!(board.ports[0].score, Some(72));
        assert!(board.ports[0].verified);
        assert_eq!(board.ports[1].verdict, None);
        assert_eq!(board.ports[1].score, None);
        assert!(!board.ports[1].verified);

        let bare = parse_board(&json!({}));
        assert_eq!(bare.mean_verdict, None);
        assert!(bare.ports.is_empty());
    }

    #[test]
    fn cached_history_needs_at_least_one_point() {
        let root = temp_dir("cache");
        assert!(cached_history(&root).is_none());
        fs::write(root.join(HISTORY_CACHE), "{not json").unwrap();
        assert!(cached_history(&root).is_none());
        fs::write(
            root.join(HISTORY_CACHE),
            r#"{"online":[null,null],"playing":[null,null],"ports":[]}"#,
        )
        .unwrap();
        assert!(cached_history(&root).is_none());
        fs::write(
            root.join(HISTORY_CACHE),
            r#"{"online":[3,4],"playing":[1,2]}"#,
        )
        .unwrap();
        let history = cached_history(&root).unwrap();
        assert_eq!(history.last_online, 4);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn review_body_matches_the_board_fields() {
        let request = ReviewRequest {
            port: "vodka".to_owned(),
            verdict: 4,
            reached: Some("ingame".to_owned()),
            fps: Some(55),
            resolution: Some("1920x1080".to_owned()),
            issues: vec!["stutter".to_owned(), "audio".to_owned()],
            build: Some("v0.6.3".to_owned()),
        };
        let body = review_body("install-1", "Ryzen 5", &rig(), &request);
        assert_eq!(body["install"], "install-1");
        assert_eq!(body["port"], "vodka");
        assert_eq!(body["verdict"], 4);
        assert_eq!(body["reached"], "ingame");
        assert_eq!(body["fps"], 55);
        assert_eq!(body["resolution"], "1920x1080");
        assert_eq!(body["issues"], "stutter,audio");
        assert_eq!(body["cpu"], "Ryzen 5");
        assert_eq!(body["ram_gb"], 32);
        assert_eq!(body["gpu"], "NVIDIA RTX 5070");
        assert_eq!(body["os"], os_name());
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(body["build"], "v0.6.3");

        let bare = review_body(
            "i",
            "",
            &rig(),
            &ReviewRequest {
                port: "larp".to_owned(),
                verdict: 1,
                ..Default::default()
            },
        );
        assert!(bare["reached"].is_null());
        assert!(bare["fps"].is_null());
        assert!(bare["resolution"].is_null());
        assert_eq!(bare["issues"], "");
        assert!(bare["build"].is_null());
    }

    #[test]
    fn review_results_match_the_windows_messages() {
        assert_eq!(
            review_result(201, r#"{"next_allowed":1766275200}"#),
            Ok("Sent. It is on the board.".to_owned())
        );
        assert_eq!(
            review_result(409, r#"{"next_allowed":0}"#),
            Err(
                "This port was already reviewed today. The next one opens Thu 00:00 UTC."
                    .to_owned()
            )
        );
        assert_eq!(
            review_result(409, "not json"),
            Err("This port was already reviewed today.".to_owned())
        );
        assert_eq!(
            review_result(
                422,
                r#"{"error":"the board has not seen this launcher yet"}"#
            ),
            Err("the board has not seen this launcher yet".to_owned())
        );
        assert_eq!(
            review_result(422, "{}"),
            Err("The board has not seen this port yet. Run it once, then try again.".to_owned())
        );
        assert_eq!(
            review_result(500, r#"{"error":""}"#),
            Err("The board refused the review (500).".to_owned())
        );
    }

    #[test]
    fn share_body_matches_the_board_fields() {
        let shots = vec![json!({"at": 12.5, "image": "iVBORw0KGgo="})];
        let body = share_body("install-1", &report(), &shots);
        assert_eq!(body["install"], "install-1");
        assert_eq!(body["id"], "20261220-120000");
        assert_eq!(body["port"], "vodka");
        assert_eq!(body["name"], "Vodka");
        assert_eq!(body["build"], "v0.6.3");
        assert_eq!(body["gpu"], "NVIDIA");
        assert_eq!(body["machine"], "RTX 5070 \u{b7} Ryzen 5 \u{b7} 32 GB");
        assert_eq!(body["os"], os_name());
        assert_eq!(body["started"], 1_766_000_000);
        assert_eq!(body["seconds"], 705.7);
        assert_eq!(body["measured"], 585.7);
        assert_eq!(body["whole"], false);
        assert_eq!(body["avg"], 61.64);
        assert_eq!(body["median"], 62.0);
        assert_eq!(body["low5"], 61.0);
        assert_eq!(body["low1"], 60.5);
        assert_eq!(body["frames"], 36076);
        assert_eq!(body["peak_working_set"], 9_663_676_416i64);
        assert_eq!(body["peak_ram"], 90.0);
        assert_eq!(body["peak_vram"], 8.2);
        assert_eq!(body["avg_cpu"], 98.4);
        assert_eq!(body["bands"][0]["label"], "60+");
        assert_eq!(body["bands"][0]["percent"], 99.6);
        assert_eq!(body["samples"][0]["t"], 3.0);
        assert_eq!(body["samples"][0]["fps"], 60.1);
        assert_eq!(body["notes"][0], "DLSS enabled");
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(body["screenshots"][0]["at"], 12.5);
        assert_eq!(body["screenshots"][0]["image"], "iVBORw0KGgo=");
    }

    #[test]
    fn share_results_match_the_windows_messages() {
        assert_eq!(
            share_result(201, "{}", 0),
            Ok("Shared. It is on the Vice Board's Sessions page.".to_owned())
        );
        assert_eq!(
            share_result(201, "{}", 1),
            Ok("Shared with 1 screenshot. It is on the Vice Board's Sessions page.".to_owned())
        );
        assert_eq!(
            share_result(201, "{}", 3),
            Ok("Shared with 3 screenshots. It is on the Vice Board's Sessions page.".to_owned())
        );
        assert_eq!(
            share_result(413, "{}", 0),
            Err(
                "The board refused the report as too large. Try again in a moment, or update ViceLauncher."
                    .to_owned()
            )
        );
        assert_eq!(
            share_result(413, "{}", 2),
            Err(
                "The board refused the report as too large. Try sharing fewer screenshots."
                    .to_owned()
            )
        );
        assert_eq!(
            share_result(
                422,
                r#"{"error":"this launcher has not checked in yet"}"#,
                0
            ),
            Err("this launcher has not checked in yet".to_owned())
        );
        assert_eq!(
            share_result(500, "{}", 0),
            Err("The board refused the report (500).".to_owned())
        );
    }

    #[test]
    fn launcher_ping_sends_only_the_count_fields() {
        let body = launcher_ping_body("install-1");
        assert_eq!(body["install"], "install-1");
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(body["os"], os_name());
        for omitted in ["cpu", "pc_gpu", "ram_gb", "port", "playtime", "deck"] {
            assert!(
                body.get(omitted).is_none(),
                "startup count ping must not send {omitted}"
            );
        }
    }

    #[test]
    fn presence_reports_the_port_and_beats_when_it_changes() {
        let playing = Playing {
            id: "mine".to_owned(),
            name: "Mine".to_owned(),
            gpu: "AMD".to_owned(),
            playtime: 120,
            native: false,
        };
        let suspect = |native| Playing {
            id: "suspect".to_owned(),
            native,
            ..Default::default()
        };
        for (native, id) in [(false, "suspect"), (true, "suspect-native")] {
            let body = presence_body("i", "", &rig(), Some(&suspect(native)), 0, false);
            assert_eq!(body["port"], id);
        }
        let body = presence_body("i", "", &rig(), Some(&playing), 90_000, true);
        assert_eq!(body["playtime"], 120);
        assert_eq!(body["run_seconds"], 86_400);
        assert_eq!(body["custom"], true);
        let idle = presence_body("i", "", &rig(), None, 0, false);
        assert!(idle.get("port").is_none() && idle.get("playtime").is_none());

        let port = Some("mine".to_owned());
        assert!(presence_due(None, &None));
        assert!(!presence_due(Some((Duration::from_secs(60), &None)), &None));
        assert!(presence_due(Some((Duration::from_secs(1), &None)), &port));
        assert!(presence_due(Some((Duration::from_secs(60), &port)), &port));
        assert!(presence_due(Some((Duration::from_secs(1), &port)), &None));
    }

    #[test]
    fn heartbeat_omits_zero_ram_and_adds_the_running_port() {
        let beat = heartbeat_body("install-1", "Ryzen 5", &rig(), None);
        assert_eq!(beat["install"], "install-1");
        assert_eq!(beat["os"], os_name());
        assert_eq!(beat["ram_gb"], 32);
        assert_eq!(beat["pc_gpu"], "NVIDIA RTX 5070");
        assert!(beat.get("port").is_none());

        let zero_ram = Rig {
            gpu_name: String::new(),
            ram_gb: 0,
            ..Default::default()
        };
        let beat = heartbeat_body("i", "", &zero_ram, Some(("vodka", "Vodka", "NVIDIA")));
        assert!(beat.get("ram_gb").is_none(), "the board rejects ram_gb 0");
        assert_eq!(beat["port"], "vodka");
        assert_eq!(beat["name"], "Vodka");
        assert_eq!(beat["gpu"], "NVIDIA");
        assert_eq!(beat["playtime"], 0);
    }

    #[test]
    fn base64_matches_the_rfc_vectors() {
        for (raw, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), encoded, "{raw}");
        }
    }

    #[test]
    fn encode_shot_takes_png_and_jpeg_under_the_limit_only() {
        let root = temp_dir("shots");
        let png = root.join("shot.png");
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(b"rest");
        fs::write(&png, &bytes).unwrap();
        assert_eq!(encode_shot(png.to_str().unwrap()), Some(base64(&bytes)));

        let jpeg = root.join("shot.jpg");
        fs::write(&jpeg, b"\xff\xd8\xff\xe0data").unwrap();
        assert!(encode_shot(jpeg.to_str().unwrap()).is_some());

        let text = root.join("notes.txt");
        fs::write(&text, b"hello").unwrap();
        assert_eq!(encode_shot(text.to_str().unwrap()), None);

        let empty = root.join("empty.png");
        fs::write(&empty, b"").unwrap();
        assert_eq!(encode_shot(empty.to_str().unwrap()), None);

        let huge = root.join("huge.png");
        let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
        big.resize(SHOT_MAX_BYTES + 1, 0);
        fs::write(&huge, &big).unwrap();
        assert_eq!(encode_shot(huge.to_str().unwrap()), None);

        assert_eq!(encode_shot(""), None);
        assert_eq!(
            encode_shot(root.join("missing.png").to_str().unwrap()),
            None
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn stable_releases_skip_drafts_and_prereleases_and_sort_newest_first() {
        let value: Value = serde_json::from_str(
            r#"[
                {"tag_name":"v1.0.0","name":"Older","published_at":"2026-12-01T10:00:00Z","body":"old","html_url":"https://x/1"},
                {"tag_name":"v1.1.0-rc","name":"RC","published_at":"2026-12-18T10:00:00Z","prerelease":true},
                {"tag_name":"v1.2.0","name":"","published_at":"2026-12-20T10:00:00Z","body":"new"},
                {"tag_name":"","name":"No tag","published_at":"2026-12-21T10:00:00Z"},
                {"tag_name":"v1.1.0","name":"Draft","draft":true,"published_at":"2026-12-19T10:00:00Z"}
            ]"#,
        )
        .unwrap();
        let notes = stable_releases(&value);
        let tags: Vec<&str> = notes.iter().map(|n| n.tag.as_str()).collect();
        assert_eq!(tags, vec!["v1.2.0", "v1.0.0"]);
        assert_eq!(
            notes[0].name, "v1.2.0",
            "an empty name falls back to the tag"
        );
        assert_eq!(notes[0].url, ALL_RELEASES_URL);
        assert_eq!(notes[1].url, "https://x/1");
        assert!(stable_releases(&json!({})).is_empty());
    }

    #[test]
    fn atom_releases_become_api_shaped_releases() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Repository/1</id>
    <updated>2026-12-20T04:21:48Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/LuckyHead11/ViceLauncher/releases/tag/v2.3.0"/>
    <title>ViceLauncher 2.3.0</title>
    <content type="html">&lt;p&gt;Faster &amp;amp; smoother.&lt;/p&gt;&lt;ul&gt;&lt;li&gt;Snow&lt;/li&gt;&lt;li&gt;Fixes&lt;/li&gt;&lt;/ul&gt;</content>
  </entry>
  <entry>
    <title>No link</title>
    <updated>2026-12-19T00:00:00Z</updated>
    <content type="html">Plain body</content>
  </entry>
</feed>"#;
        let notes = atom_releases(xml);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0]["tag_name"], "v2.3.0");
        assert_eq!(notes[0]["name"], "ViceLauncher 2.3.0");
        assert_eq!(notes[0]["published_at"], "2026-12-20T04:21:48Z");
        assert_eq!(
            notes[0]["html_url"],
            "https://github.com/LuckyHead11/ViceLauncher/releases/tag/v2.3.0"
        );
        let body = notes[0]["body"].as_str().unwrap();
        assert!(body.contains("Faster & smoother."), "{body}");
        assert!(body.contains("\u{2022} Snow"), "{body}");
        assert!(body.contains("\u{2022} Fixes"), "{body}");
        assert_eq!(notes[1]["tag_name"], "No link");
        assert_eq!(notes[1]["html_url"], ALL_RELEASES_URL);
        assert!(atom_releases("<feed></feed>").is_empty());
    }

    #[test]
    fn entities_decode_named_and_numeric_forms() {
        assert_eq!(
            decode_entities("a &amp; b &lt;c&gt; &#39;d&#x27; &nbsp;e &bogus;"),
            "a & b <c> 'd'  e &bogus;"
        );
    }
}
