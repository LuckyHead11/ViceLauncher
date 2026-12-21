//! Blocking HTTP helpers shared by the catalogue, install, mods and board clients.

use crate::store;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use vl_core::settings::Settings;

pub const USER_AGENT: &str = concat!("ViceLauncher/", env!("CARGO_PKG_VERSION"));

/// One agent (and its connection pool) per proxy configuration.
static AGENTS: OnceLock<Mutex<HashMap<String, ureq::Agent>>> = OnceLock::new();

/// Set when GitHub's API says the shared hourly limit is used up: (reset unix, message).
/// While active, other GitHub API calls report the same error without sending more requests.
static GITHUB_LIMIT: OnceLock<Mutex<Option<(i64, String)>>> = OnceLock::new();

fn github_limit_slot() -> &'static Mutex<Option<(i64, String)>> {
    GITHUB_LIMIT.get_or_init(|| Mutex::new(None))
}

fn github_limit_gate(url: &str) -> Option<String> {
    if !url.contains("api.github.com") {
        return None;
    }
    let now = store::now_unix();
    let mut slot = github_limit_slot().lock().ok()?;
    if let Some((until, message)) = slot.as_ref() {
        if now < *until {
            return Some(message.clone());
        }
        *slot = None;
    }
    None
}

pub fn github_rate_limit_reset_unix() -> Option<i64> {
    let now = store::now_unix();
    let slot = github_limit_slot().lock().ok()?;
    slot.as_ref()
        .filter(|(until, _)| *until > now)
        .map(|(until, _)| *until)
}

pub fn is_rate_limit_error(error: &str) -> bool {
    error.to_ascii_lowercase().contains("rate limit")
}

fn github_rate_limit_detail(
    url: &str,
    code: u16,
    remaining: Option<&str>,
    reset: Option<&str>,
    retry_after: Option<&str>,
) -> Option<(String, Option<i64>)> {
    let github = url.contains("api.github.com") || url.contains("github.com");
    let exhausted = remaining.is_some_and(|value| value.trim() == "0");
    let reset_epoch = reset
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<i64>().ok());
    let retry_seconds = retry_after
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<i64>().ok());
    let limited = code == 429
        || exhausted
        || (github && code == 403)
        || (github && code == 401 && (reset_epoch.is_some() || retry_seconds.is_some()));
    if !limited {
        return None;
    }
    let mut message = "GitHub rate limit reached (60 requests an hour per connection).".to_owned();
    if let Some(epoch) = reset_epoch {
        let rem = epoch.rem_euclid(86400);
        message.push_str(&format!(
            " It resets at {:02}:{:02} UTC.",
            rem / 3600,
            (rem % 3600) / 60
        ));
    } else if let Some(seconds) = retry_seconds {
        message.push_str(&format!(
            " Try again in {} min.",
            ((seconds + 59) / 60).max(1)
        ));
    } else {
        message.push_str(" Wait a few minutes and try again.");
    }
    Some((message, reset_epoch))
}

/// The user-facing GitHub limit message when a response is a rate-limit error.
pub fn github_rate_limit_message(
    url: &str,
    code: u16,
    remaining: Option<&str>,
    reset: Option<&str>,
    retry_after: Option<&str>,
) -> Option<String> {
    github_rate_limit_detail(url, code, remaining, reset, retry_after).map(|(message, _)| message)
}

fn status_error(url: &str, code: u16, response: &ureq::Response) -> String {
    let remaining = response.header("X-RateLimit-Remaining");
    let reset = response.header("X-RateLimit-Reset");
    let retry_after = response.header("Retry-After");
    if let Some((message, until)) =
        github_rate_limit_detail(url, code, remaining, reset, retry_after)
    {
        if url.contains("api.github.com") {
            let now = store::now_unix();
            let until = until.unwrap_or(now + 300).max(now + 30);
            if let Ok(mut slot) = github_limit_slot().lock() {
                *slot = Some((until, message.clone()));
            }
        }
        return message;
    }
    format!("{url}: HTTP {code}")
}

pub fn agent(settings: Option<&Settings>) -> ureq::Agent {
    // Settings → proxy: http://[user:pass@]host:port.
    let enabled = settings.is_some_and(|s| {
        s.boolean("proxyEnabled", false)
            || !s.string("proxyUrl").map(str::trim).unwrap_or("").is_empty()
    });
    let proxy_url = if enabled {
        settings
            .and_then(|s| s.string("proxyUrl"))
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned)
    } else {
        None
    };
    let key = proxy_url.clone().unwrap_or_default();
    let cache = AGENTS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(agent) = guard.get(&key)
    {
        return agent.clone();
    }
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT);
    if let Some(raw) = proxy_url
        && let Ok(proxy) = parse_proxy(&raw)
    {
        builder = builder.proxy(proxy);
    }
    let agent = builder.build();
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, agent.clone());
    }
    agent
}

fn parse_proxy(raw: &str) -> Result<ureq::Proxy, String> {
    let raw = raw.trim();
    let without = raw
        .strip_prefix("http://")
        .or_else(|| raw.strip_prefix("https://"))
        .unwrap_or(raw);
    // shortcut: ureq 2 Proxy has no credential support, user:pass@ proxies authenticate anonymously; upgrade when ureq 3 is adopted
    let host = without.rsplit_once('@').map_or(without, |(_, host)| host);
    ureq::Proxy::new(host.trim_end_matches('/')).map_err(|error| error.to_string())
}

enum Fetched {
    Body(String, Option<String>),
    NotModified(Option<String>),
}

fn fetch_text(
    url: &str,
    settings: Option<&Settings>,
    etag: Option<&str>,
) -> Result<Fetched, String> {
    if let Some(error) = github_limit_gate(url) {
        return Err(error);
    }
    let agent = agent(settings);
    let mut request = agent
        .get(url)
        .set("Accept", "application/json, text/plain, */*");
    if let Some(etag) = etag {
        request = request.set("If-None-Match", etag);
    }
    match request.call() {
        Ok(response) => {
            let etag = response.header("etag").map(str::to_owned);
            let text = response
                .into_string()
                .map_err(|error| format!("reading {url}: {error}"))?;
            Ok(Fetched::Body(text, etag))
        }
        Err(ureq::Error::Status(304, _)) => Ok(Fetched::NotModified(etag.map(str::to_owned))),
        Err(ureq::Error::Status(code, response)) => Err(status_error(url, code, &response)),
        Err(error) => Err(format!("{url}: {error}")),
    }
}

pub fn get_text(url: &str, settings: Option<&Settings>) -> Result<String, String> {
    get_text_with_etag(url, settings, None).map(|(text, _)| text)
}

/// Returns the body and the new ETag. A 304 Not Modified yields an empty body.
pub fn get_text_with_etag(
    url: &str,
    settings: Option<&Settings>,
    etag: Option<&str>,
) -> Result<(String, Option<String>), String> {
    match fetch_text(url, settings, etag)? {
        Fetched::Body(text, new_etag) => Ok((text, new_etag)),
        Fetched::NotModified(_) => Ok((String::new(), etag.map(str::to_owned))),
    }
}

pub fn get_json(url: &str, settings: Option<&Settings>) -> Result<Value, String> {
    let text = get_text(url, settings)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("{url}: invalid JSON: {error}"))
}

/// Short-timeout GET for optional metadata lookups that must not hold up a refresh.
pub fn get_text_short(
    url: &str,
    settings: Option<&Settings>,
    timeout: Duration,
) -> Result<String, String> {
    if let Some(error) = github_limit_gate(url) {
        return Err(error);
    }
    let agent = agent(settings);
    let request = agent
        .get(url)
        .timeout(timeout)
        .set("Accept", "application/json, text/plain, */*")
        .set("User-Agent", USER_AGENT);
    match request.call() {
        Ok(response) => response
            .into_string()
            .map_err(|error| format!("reading {url}: {error}")),
        Err(ureq::Error::Status(code, response)) => Err(status_error(url, code, &response)),
        Err(error) => Err(format!("{url}: {error}")),
    }
}

/// What a cached read did: served from disk, revalidated with a 304, or a network failure
/// covered by the stale copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CacheInfo {
    pub from_cache: bool,
    pub not_modified: bool,
    pub etag: Option<String>,
    pub stale_error: Option<String>,
}

fn side_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn read_meta(path: &Path) -> Option<i64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn write_meta(path: &Path, now_unix: i64) {
    let _ = store::atomic_write(path, now_unix.to_string().as_bytes());
}

fn cache_fresh(fetched_at: Option<i64>, now_unix: i64, ttl_secs: i64) -> bool {
    ttl_secs > 0 && fetched_at.is_some_and(|at| now_unix.saturating_sub(at) < ttl_secs)
}

/// File-backed GET cache (ETag + TTL). The body lives at `cache_path`, the validator at
/// `<cache_path>.etag` and the fetch time (unix seconds) at `<cache_path>.meta`.
pub fn get_text_cached(
    url: &str,
    settings: Option<&Settings>,
    cache_path: &Path,
    ttl_secs: i64,
    force: bool,
) -> Result<(String, CacheInfo), String> {
    get_text_cached_with(url, settings, cache_path, ttl_secs, force, &|_| true)
}

/// Like [`get_text_cached`], but a body is only cached when `accept` says it is usable, so a
/// captive-portal page cannot overwrite a good JSON cache.
pub fn get_text_cached_with(
    url: &str,
    settings: Option<&Settings>,
    cache_path: &Path,
    ttl_secs: i64,
    force: bool,
    accept: &dyn Fn(&str) -> bool,
) -> Result<(String, CacheInfo), String> {
    let etag_path = side_path(cache_path, ".etag");
    let meta_path = side_path(cache_path, ".meta");
    let cached = fs::read_to_string(cache_path).ok();
    let stored_etag = fs::read_to_string(&etag_path)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    if !force
        && let Some(body) = cached.as_ref()
        && cache_fresh(read_meta(&meta_path), store::now_unix(), ttl_secs)
    {
        return Ok((
            body.clone(),
            CacheInfo {
                from_cache: true,
                not_modified: false,
                etag: stored_etag,
                stale_error: None,
            },
        ));
    }
    let conditional = cached
        .as_ref()
        .and(stored_etag.as_deref())
        .map(str::to_owned);
    let result =
        fetch_text(url, settings, conditional.as_deref()).and_then(|fetched| match fetched {
            Fetched::Body(text, etag) => {
                if !accept(&text) {
                    return Err(format!("{url}: unexpected answer"));
                }
                store::atomic_write(cache_path, text.as_bytes())
                    .map_err(|error| error.to_string())?;
                match &etag {
                    Some(tag) => {
                        let _ = store::atomic_write(&etag_path, tag.as_bytes());
                    }
                    None => {
                        let _ = fs::remove_file(&etag_path);
                    }
                }
                write_meta(&meta_path, store::now_unix());
                Ok((
                    text,
                    CacheInfo {
                        from_cache: false,
                        not_modified: false,
                        etag,
                        stale_error: None,
                    },
                ))
            }
            Fetched::NotModified(etag) => {
                let Some(body) = cached.clone() else {
                    return Err(format!("{url}: HTTP 304 without a cached copy"));
                };
                write_meta(&meta_path, store::now_unix());
                Ok((
                    body,
                    CacheInfo {
                        from_cache: true,
                        not_modified: true,
                        etag: etag.or(stored_etag.clone()),
                        stale_error: None,
                    },
                ))
            }
        });
    match result {
        Ok(pair) => Ok(pair),
        Err(error) => match cached {
            Some(body) if accept(&body) => Ok((
                body,
                CacheInfo {
                    from_cache: true,
                    not_modified: false,
                    etag: stored_etag,
                    stale_error: Some(error),
                },
            )),
            _ => Err(error),
        },
    }
}

/// Downloads `url` to `dest` atomically, reporting (bytes, total) as it goes.
pub fn download_to(
    url: &str,
    dest: &Path,
    settings: Option<&Settings>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if let Some(error) = github_limit_gate(url) {
        return Err(error);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let tmp = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    let response = match agent(settings).get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            return Err(status_error(url, code, &response));
        }
        Err(error) => return Err(format!("{url}: {error}")),
    };
    let total = response
        .header("content-length")
        .and_then(|value| value.parse::<u64>().ok());
    let mut reader = response.into_reader();
    let mut file = fs::File::create(&tmp).map_err(|error| format!("{}: {error}", tmp.display()))?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("{url}: {error}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| format!("{}: {error}", tmp.display()))?;
        done += read as u64;
        progress(done, total);
    }
    file.sync_all().ok();
    drop(file);
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|error| format!("{}: {error}", dest.display()))?;
    if let Some(total) = total
        && total > 0
        && done != total
    {
        return Err(format!(
            "{url}: download ended early ({done} of {total} bytes)"
        ));
    }
    Ok(())
}

/// `bytes 100-199/1000` -> `Some(1000)`; `bytes 100-199/*` -> `None`.
fn content_range_total(header: &str) -> Option<u64> {
    let (_, total) = header.trim().rsplit_once('/')?;
    let total = total.trim();
    if total == "*" {
        None
    } else {
        total.parse().ok()
    }
}

fn part_path(dest: &Path) -> PathBuf {
    side_path(dest, ".part")
}

/// Downloads `url` to `dest` atomically, resuming a leftover `<dest>.part` with a Range
/// request. Progress reports (bytes so far, total) where total counts the whole file.
pub fn download_to_resume(
    url: &str,
    dest: &Path,
    settings: Option<&Settings>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    resumable_attempt(url, dest, settings, progress, true)
}

fn resumable_attempt(
    url: &str,
    dest: &Path,
    settings: Option<&Settings>,
    progress: &mut dyn FnMut(u64, Option<u64>),
    retry_after_416: bool,
) -> Result<(), String> {
    if let Some(error) = github_limit_gate(url) {
        return Err(error);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let part = part_path(dest);
    let existing = fs::metadata(&part).map(|meta| meta.len()).unwrap_or(0);
    let mut request = agent(settings).get(url);
    if existing > 0 {
        request = request.set("Range", &format!("bytes={existing}-"));
    }
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(416, _)) if existing > 0 && retry_after_416 => {
            // The partial file no longer fits what the server has; start over once.
            let _ = fs::remove_file(&part);
            return resumable_attempt(url, dest, settings, progress, false);
        }
        Err(ureq::Error::Status(code, response)) => {
            return Err(status_error(url, code, &response));
        }
        Err(error) => return Err(format!("{url}: {error}")),
    };
    let status = response.status();
    let (start, total) = if status == 206 && existing > 0 {
        let total = response
            .header("content-range")
            .and_then(content_range_total)
            .or_else(|| {
                response
                    .header("content-length")
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(|length| length + existing)
            });
        (existing, total)
    } else if status == 200 {
        // No Range sent, or the server ignored it: write the whole file.
        let total = response
            .header("content-length")
            .and_then(|value| value.parse::<u64>().ok());
        (0, total)
    } else {
        return Err(format!("{url}: unexpected HTTP {status}"));
    };
    let mut file = if start > 0 {
        fs::OpenOptions::new().append(true).open(&part)
    } else {
        fs::File::create(&part)
    }
    .map_err(|error| format!("{}: {error}", part.display()))?;
    let mut reader = response.into_reader();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = start;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("{url}: {error}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| format!("{}: {error}", part.display()))?;
        done += read as u64;
        progress(done, total);
    }
    file.sync_all().ok();
    drop(file);
    if let Some(total) = total
        && total > 0
        && done != total
    {
        // Keep the .part so the next attempt resumes from here.
        return Err(format!(
            "{url}: download ended early ({done} of {total} bytes)"
        ));
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).map_err(|error| format!("{}: {error}", dest.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_rate_limit_message_carries_reset_or_retry_time() {
        let url = "https://api.github.com/repos/owner/name/releases/latest";
        let msg = github_rate_limit_message(url, 403, Some("0"), Some("1700000000"), None)
            .expect("403 from GitHub is a limit error");
        assert!(msg.contains("rate limit reached"));
        assert!(msg.contains("resets at"));
        assert!(msg.contains("UTC"));

        let msg = github_rate_limit_message(url, 429, None, None, Some("120"))
            .expect("429 is a limit error");
        assert!(msg.contains("Try again in 2 min"));

        let msg = github_rate_limit_message(url, 403, Some("0"), None, None)
            .expect("remaining 0 is a limit error");
        assert!(msg.contains("Wait a few minutes"));

        assert!(github_rate_limit_message(url, 404, None, None, None).is_none());
        assert!(
            github_rate_limit_message("https://example.test/x", 403, Some("0"), None, None)
                .is_some()
        );
        assert!(
            github_rate_limit_message("https://example.test/x", 403, Some("12"), None, None)
                .is_none()
        );
        assert!(is_rate_limit_error(
            "GitHub rate limit reached (60 requests an hour)."
        ));
    }

    #[test]
    fn parses_proxy_with_and_without_auth() {
        assert!(parse_proxy("http://127.0.0.1:8080").is_ok());
        assert!(parse_proxy("http://user:pass@127.0.0.1:8080").is_ok());
    }

    #[test]
    fn side_paths_and_content_range_parse_as_expected() {
        let path = Path::new("/tmp/cache/releases.json");
        assert_eq!(
            side_path(path, ".etag"),
            PathBuf::from("/tmp/cache/releases.json.etag")
        );
        assert_eq!(
            side_path(path, ".meta"),
            PathBuf::from("/tmp/cache/releases.json.meta")
        );
        assert_eq!(part_path(Path::new("a.ipa")), PathBuf::from("a.ipa.part"));
        assert_eq!(content_range_total("bytes 100-199/1000"), Some(1000));
        assert_eq!(content_range_total("bytes 100-199/*"), None);
        assert_eq!(content_range_total(""), None);
    }

    #[test]
    fn cache_freshness_honours_ttl_and_clock_skew() {
        assert!(!cache_fresh(None, 1000, 60));
        assert!(!cache_fresh(Some(1000), 1000, 0));
        assert!(cache_fresh(Some(1000), 1059, 60));
        assert!(!cache_fresh(Some(1000), 1060, 60));
        assert!(cache_fresh(Some(2000), 1000, 60));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vl-net-{tag}-{}-{}",
            std::process::id(),
            store::now_unix()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fresh_cache_is_returned_without_a_request() {
        let dir = temp_dir("fresh");
        let path = dir.join("data.json");
        fs::write(&path, r#"{"cached":true}"#).unwrap();
        fs::write(side_path(&path, ".etag"), "\"abc\"").unwrap();
        fs::write(side_path(&path, ".meta"), store::now_unix().to_string()).unwrap();
        let (text, info) =
            get_text_cached("http://127.0.0.1:1/never", None, &path, 3600, false).unwrap();
        assert_eq!(text, r#"{"cached":true}"#);
        assert!(info.from_cache);
        assert!(!info.not_modified);
        assert_eq!(info.etag.as_deref(), Some("\"abc\""));
        assert_eq!(info.stale_error, None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn network_error_falls_back_to_the_stale_copy() {
        let dir = temp_dir("stale");
        let path = dir.join("data.json");
        fs::write(&path, r#"{"old":true}"#).unwrap();
        fs::write(side_path(&path, ".meta"), "1").unwrap();
        let (text, info) =
            get_text_cached("http://127.0.0.1:1/never", None, &path, 3600, false).unwrap();
        assert_eq!(text, r#"{"old":true}"#);
        assert!(info.from_cache);
        assert!(!info.not_modified);
        assert!(info.stale_error.is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejected_body_keeps_the_cached_copy() {
        let dir = temp_dir("reject");
        let path = dir.join("data.json");
        fs::write(&path, r#"{"good":true}"#).unwrap();
        fs::write(side_path(&path, ".meta"), "1").unwrap();
        let (text, info) = get_text_cached_with(
            "http://127.0.0.1:1/never",
            None,
            &path,
            3600,
            false,
            &|body| body.starts_with('{'),
        )
        .unwrap();
        assert_eq!(text, r#"{"good":true}"#);
        assert!(info.from_cache);
        assert!(info.stale_error.is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"good":true}"#);
        let _ = fs::remove_dir_all(dir);
    }
}
