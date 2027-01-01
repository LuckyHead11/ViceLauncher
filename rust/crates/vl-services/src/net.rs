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

/// A recorded GitHub limit: reset unix, message, and the token it was recorded for.
type GithubLimit = (i64, String, Option<String>);

/// Set when GitHub's API says the hourly limit is used up.
/// While active, other GitHub API calls with the same token report the same error without
/// sending more requests. A different token has a quota of its own, so its calls go through.
static GITHUB_LIMIT: OnceLock<Mutex<Option<GithubLimit>>> = OnceLock::new();

/// The GitHub token that signs api.github.com requests, or None while they stay anonymous.
static GITHUB_TOKEN: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn github_limit_slot() -> &'static Mutex<Option<GithubLimit>> {
    GITHUB_LIMIT.get_or_init(|| Mutex::new(None))
}

fn github_token_slot() -> &'static Mutex<Option<String>> {
    GITHUB_TOKEN.get_or_init(|| Mutex::new(None))
}

/// The token saved in Settings, trimmed and opened when it is sealed; None when the field is
/// empty or the sealed value cannot be opened for this account.
pub fn github_token(settings: &Settings) -> Option<String> {
    let stored = settings
        .string("githubToken")
        .map(str::trim)
        .filter(|text| !text.is_empty())?;
    let token = vl_platform::secret::unprotect(stored)?;
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

/// The value to keep in settings.json for a token: sealed with the OS key when it can be, as
/// typed otherwise. An empty token removes the setting.
pub fn github_token_value(token: &str) -> Value {
    let token = token.trim();
    if token.is_empty() {
        return Value::Null;
    }
    match vl_platform::secret::protect(token) {
        Some(sealed) => Value::String(sealed),
        None => Value::String(token.to_owned()),
    }
}

/// Seals a token that an older build saved as plain text, once. Returns the settings as saved,
/// or None when there is nothing to do.
pub fn protect_saved_github_token(root: &Path, settings: &Settings) -> Option<Settings> {
    let stored = settings.string("githubToken")?.trim();
    if stored.is_empty() || vl_platform::secret::is_protected(stored) {
        return None;
    }
    let sealed = vl_platform::secret::protect(stored)?;
    let saved = store::set_setting(root, "githubToken", Value::String(sealed)).ok()?;
    // Saving moves the old file into settings.json.bak, which then still holds the plain token.
    seal_backup_token(root);
    Some(saved)
}

/// Seals the token in `settings.json.bak` as well, or leaves the file alone when nothing is there.
fn seal_backup_token(root: &Path) {
    let backup = store::settings_path(root).with_extension("json.bak");
    let Ok(raw) = fs::read_to_string(&backup) else {
        return;
    };
    let Ok(mut copy) = Settings::parse(&raw) else {
        return;
    };
    let Some(stored) = copy
        .string("githubToken")
        .map(str::trim)
        .filter(|text| !text.is_empty() && !vl_platform::secret::is_protected(text))
        .map(str::to_owned)
    else {
        return;
    };
    let Some(sealed) = vl_platform::secret::protect(&stored) else {
        return;
    };
    copy.set("githubToken", Value::String(sealed));
    let _ = fs::write(&backup, copy.to_json_pretty());
}

/// Keeps the saved token for requests that get no settings at hand.
pub fn remember_github_token(settings: &Settings) {
    if let Ok(mut slot) = github_token_slot().lock() {
        *slot = github_token(settings);
    }
}

/// The token requests are signed with right now.
pub fn saved_github_token() -> Option<String> {
    github_token_slot()
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
}

/// True when the launcher signs its GitHub API requests in.
pub fn github_token_configured() -> bool {
    saved_github_token().is_some()
}

/// True only for the API host itself: github.com, release asset hosts and mirrors never get the
/// token.
fn is_github_api(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or("");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = host.split(':').next().unwrap_or("");
    host.eq_ignore_ascii_case("api.github.com")
}

/// Applies the saved token to an api.github.com request, and leaves every other URL untouched.
fn github_signed(request: ureq::Request, url: &str, settings: Option<&Settings>) -> ureq::Request {
    if !is_github_api(url) {
        return request;
    }
    let token = match settings {
        Some(settings) => github_token(settings),
        None => saved_github_token(),
    };
    match token {
        Some(token) => request.set("Authorization", &format!("Bearer {token}")),
        None => request,
    }
}

/// What a saved request may still do, or the message recorded for the same token.
fn github_limit_gate(url: &str) -> Option<String> {
    if !is_github_api(url) {
        return None;
    }
    let token = saved_github_token();
    let mut slot = github_limit_slot().lock().ok()?;
    gate_state(&mut slot, &token, store::now_unix())
}

fn gate_state(slot: &mut Option<GithubLimit>, token: &Option<String>, now: i64) -> Option<String> {
    let (until, message, recorded) = slot.as_ref()?;
    if recorded != token {
        // Saved, removed or replaced: the new token (or none) has its own quota.
        *slot = None;
        return None;
    }
    if now < *until {
        return Some(message.clone());
    }
    *slot = None;
    None
}

pub fn github_rate_limit_reset_unix() -> Option<i64> {
    let now = store::now_unix();
    let token = saved_github_token();
    let slot = github_limit_slot().lock().ok()?;
    slot.as_ref()
        .filter(|(until, _, recorded)| *until > now && *recorded == token)
        .map(|(until, ..)| *until)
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
        // A 403 without an exhausted counter is a permissions/DMCA error, not a rate limit.
        || (github && code == 403 && remaining.is_none() && reset_epoch.is_some())
        || (github && code == 401 && (reset_epoch.is_some() || retry_seconds.is_some()));
    if !limited {
        return None;
    }
    let signed_in = github && github_token_configured();
    let mut message = rate_limit_opening(signed_in).to_owned();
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
    if github && !signed_in {
        message.push_str(TOKEN_HINT);
    }
    Some((message, reset_epoch))
}

/// How a GitHub limit message opens, signed in or not.
fn rate_limit_opening(signed_in: bool) -> &'static str {
    if signed_in {
        "GitHub rate limit reached (5,000 requests an hour for the saved token)."
    } else {
        "GitHub rate limit reached (60 requests an hour per connection)."
    }
}

/// Added to an anonymous limit message: the fix the user can act on.
const TOKEN_HINT: &str =
    " A GitHub token in Settings, Advanced raises the limit to 5,000 requests an hour.";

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

/// What GitHub says about a token: its hourly limit and what is left of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubTokenInfo {
    pub limit: i64,
    pub remaining: i64,
}

/// Checks a token against GitHub without saving it. `/rate_limit` costs no quota.
pub fn check_github_token(token: &str, settings: &Settings) -> Result<GithubTokenInfo, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Paste a GitHub token first.".to_owned());
    }
    if token.chars().any(char::is_whitespace) {
        return Err("That does not look like a GitHub token: it has no spaces.".to_owned());
    }
    let url = "https://api.github.com/rate_limit";
    let response = agent(Some(settings))
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("Authorization", &format!("Bearer {token}"))
        .timeout(Duration::from_secs(15))
        .call();
    let response = match response {
        Ok(response) => response,
        Err(ureq::Error::Status(401, _)) => {
            return Err(
                "GitHub rejected the token (401 Bad credentials). Check that it was copied whole and has not expired."
                    .to_owned(),
            );
        }
        Err(ureq::Error::Status(code, response)) => return Err(status_error(url, code, &response)),
        Err(error) => return Err(format!("{url}: {error}")),
    };
    let text = response
        .into_string()
        .map_err(|error| format!("reading {url}: {error}"))?;
    parse_rate_limit(&text).ok_or_else(|| format!("{url}: unexpected answer"))
}

/// Reads `resources.core` (or the older `rate`) out of GitHub's `/rate_limit` answer.
fn parse_rate_limit(text: &str) -> Option<GithubTokenInfo> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let core = value
        .pointer("/resources/core")
        .or_else(|| value.pointer("/rate"))?;
    let limit = core.get("limit")?.as_i64()?;
    let remaining = core.get("remaining").and_then(Value::as_i64).unwrap_or(0);
    Some(GithubTokenInfo { limit, remaining })
}

/// Hides GitHub tokens in text that leaves the app: logs, copied logs and issue reports.
pub fn redact_secrets(text: &str) -> String {
    let text = match saved_github_token() {
        Some(token) if !token.is_empty() => text.replace(&token, "[github-token]"),
        _ => text.to_owned(),
    };
    redact_token_shapes(&text)
}

/// Replaces anything shaped like a GitHub token, whether it was saved here or not.
fn redact_token_shapes(text: &str) -> String {
    const PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        if let Some(prefix) = PREFIXES.iter().find(|prefix| rest.starts_with(**prefix)) {
            let tail = &rest[prefix.len()..];
            let run = tail
                .bytes()
                .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                .count();
            if run >= 20 {
                out.push_str(&text[copied..index]);
                out.push_str("[github-token]");
                index += prefix.len() + run;
                copied = index;
                continue;
            }
        }
        index += rest.chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[copied..]);
    out
}

fn status_error(url: &str, code: u16, response: &ureq::Response) -> String {
    let remaining = response.header("X-RateLimit-Remaining");
    let reset = response.header("X-RateLimit-Reset");
    let retry_after = response.header("Retry-After");
    if let Some((message, until)) =
        github_rate_limit_detail(url, code, remaining, reset, retry_after)
    {
        if is_github_api(url) {
            let now = store::now_unix();
            let until = until.unwrap_or(now + 300).max(now + 30);
            if let Ok(mut slot) = github_limit_slot().lock() {
                *slot = Some((until, message.clone(), saved_github_token()));
            }
        }
        return message;
    }
    if code == 401 && is_github_api(url) && saved_github_token().is_some() {
        // GitHub sends a 401 without rate-limit headers when a token is expired or revoked.
        return "GitHub rejected the saved token (401 Bad credentials). Save a new token in Settings, Advanced, or clear it to go back to anonymous requests.".to_owned();
    }
    format!("{url}: HTTP {code}")
}

fn known_proxy() -> &'static Mutex<Option<String>> {
    static PROXY: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    PROXY.get_or_init(|| Mutex::new(None))
}

/// Remembers the chosen proxy for downloads and install tools that have no settings at hand.
pub fn remember_proxy(settings: &Settings) {
    if let Ok(mut slot) = known_proxy().lock() {
        *slot = proxy_address(settings);
    }
}

fn proxy_address(settings: &Settings) -> Option<String> {
    settings
        .boolean("proxyEnabled", false)
        .then(|| settings.string("proxyUrl"))
        .flatten()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
}

/// The proxy variables git, cargo and setup scripts read, or nothing when the proxy is off.
pub(crate) fn proxy_env() -> Vec<(&'static str, String)> {
    let Some(address) = known_proxy().lock().ok().and_then(|slot| slot.clone()) else {
        return Vec::new();
    };
    let address = if address.contains("://") {
        address
    } else {
        format!("http://{address}")
    };
    ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"]
        .map(|key| (key, address.clone()))
        .to_vec()
}

pub fn agent(settings: Option<&Settings>) -> ureq::Agent {
    // Settings → proxy: http://[user:pass@]host:port.
    if let Some(settings) = settings {
        remember_proxy(settings);
        remember_github_token(settings);
    }
    let proxy_url = known_proxy().lock().ok().and_then(|slot| slot.clone());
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
    let mut request = github_signed(
        agent
            .get(url)
            .set("Accept", "application/json, text/plain, */*"),
        url,
        settings,
    );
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
    let request = github_signed(
        agent
            .get(url)
            .timeout(timeout)
            .set("Accept", "application/json, text/plain, */*")
            .set("User-Agent", USER_AGENT),
        url,
        settings,
    );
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
    download_to_with_cancel(url, dest, settings, progress, &|| false)
}

/// Like [`download_to`], checking `cancelled` between chunks and cleaning up the partial file.
pub fn download_to_with_cancel(
    url: &str,
    dest: &Path,
    settings: Option<&Settings>,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    if cancelled() {
        return Err("cancelled".to_owned());
    }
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
    let response = match github_signed(agent(settings).get(url), url, settings).call() {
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
        if cancelled() {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err("cancelled".to_owned());
        }
        let step = reader
            .read(&mut buffer)
            .map_err(|error| format!("{url}: {error}"))
            .and_then(|read| {
                file.write_all(&buffer[..read])
                    .map(|()| read)
                    .map_err(|error| format!("{}: {error}", tmp.display()))
            });
        let read = match step {
            Ok(read) => read,
            Err(error) => {
                // A full disk must get its space back.
                drop(file);
                let _ = fs::remove_file(&tmp);
                return Err(error);
            }
        };
        if read == 0 {
            break;
        }
        done += read as u64;
        progress(done, total);
    }
    file.sync_all().ok();
    drop(file);
    if let Some(total) = total
        && total > 0
        && done != total
    {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "{url}: download ended early ({done} of {total} bytes)"
        ));
    }
    fs::rename(&tmp, dest).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {error}", dest.display())
    })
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

pub(crate) fn part_path(dest: &Path) -> PathBuf {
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
    let mut request = github_signed(agent(settings).get(url), url, settings);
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
            github_rate_limit_message(url, 403, Some("12"), None, None).is_none(),
            "a normal 403 with quota left is not a rate limit"
        );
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
    fn github_token_is_trimmed_and_blank_means_anonymous() {
        let with = Settings::parse(r#"{"githubToken": "  ghp_example  "}"#).unwrap();
        assert_eq!(github_token(&with).as_deref(), Some("ghp_example"));
        let blank = Settings::parse(r#"{"githubToken": "   "}"#).unwrap();
        assert_eq!(github_token(&blank), None);
        assert_eq!(github_token(&Settings::empty()), None);
    }

    #[test]
    fn saved_token_is_sealed_when_the_os_can() {
        let root = temp_dir("token-seal");
        let plain = "ghp_plainToken123";
        let legacy = Settings::parse(r#"{"githubToken": "ghp_plainToken123"}"#).unwrap();
        // Plain text from older builds still reads as the token itself.
        assert_eq!(github_token(&legacy).as_deref(), Some(plain));

        let value = github_token_value(plain);
        let raw = value.as_str().unwrap_or_default().to_owned();
        if !vl_platform::secret::PROTECTS_AT_REST {
            assert_eq!(raw, plain);
            assert!(protect_saved_github_token(&root, &legacy).is_none());
            let _ = fs::remove_dir_all(root);
            return;
        }
        assert!(raw.starts_with(vl_platform::secret::PREFIX), "{raw}");
        assert!(!raw.contains("plainToken"), "{raw}");
        assert!(!raw.contains(plain), "{raw}");
        let mut sealed = Settings::parse("{}").unwrap();
        sealed.set("githubToken", value);
        assert_eq!(github_token(&sealed).as_deref(), Some(plain));

        // A plain token left by an older build is sealed once, and still reads.
        store::set_setting(&root, "githubToken", serde_json::json!(plain)).unwrap();
        let loaded = store::load_settings(&root);
        let migrated = protect_saved_github_token(&root, &loaded).expect("plain text is sealed");
        let stored = migrated.string("githubToken").unwrap().to_owned();
        assert!(vl_platform::secret::is_protected(&stored), "{stored}");
        assert!(!stored.contains(plain), "{stored}");
        assert_eq!(github_token(&migrated).as_deref(), Some(plain));
        let from_disk = store::load_settings(&root);
        assert_eq!(github_token(&from_disk).as_deref(), Some(plain));
        // The backup that saving left behind is sealed too, not still plain text.
        let backup = store::settings_path(&root).with_extension("json.bak");
        let backup_text = fs::read_to_string(&backup).unwrap_or_default();
        assert!(!backup_text.contains(plain), "{backup_text}");
        assert!(
            backup_text.contains(vl_platform::secret::PREFIX),
            "{backup_text}"
        );
        assert!(
            protect_saved_github_token(&root, &from_disk).is_none(),
            "already sealed"
        );

        // A sealed value that cannot be opened here (another account or PC) is no token.
        let foreign = Settings::parse(r#"{"githubToken": "v1:00112233"}"#).unwrap();
        assert_eq!(github_token(&foreign), None);
        // An empty token removes the setting.
        assert_eq!(github_token_value("   "), Value::Null);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn only_the_api_host_gets_the_token() {
        for api in [
            "https://api.github.com/repos/owner/name/releases/latest",
            "https://api.github.com/rate_limit",
            "https://user@api.github.com/x",
            "https://API.GITHUB.COM/x",
        ] {
            assert!(is_github_api(api), "{api}");
        }
        for other in [
            "https://github.com/owner/name/releases/download/v1/a.zip",
            "https://api.github.com.evil.test/x",
            "https://api.github.com@evil.test/x",
            "https://release-assets.githubusercontent.com/x",
            "https://git.gtahub.st/github/owner/name",
            "https://api.github.coming.test/x",
            "not a url",
        ] {
            assert!(!is_github_api(other), "{other}");
        }

        let settings = Settings::parse(r#"{"githubToken": "ghp_secret"}"#).unwrap();
        let signed = github_signed(
            ureq::agent().get("https://api.github.com/rate_limit"),
            "https://api.github.com/rate_limit",
            Some(&settings),
        );
        assert_eq!(signed.header("Authorization"), Some("Bearer ghp_secret"));
        for other in [
            "https://github.com/owner/name",
            "https://release-assets.githubusercontent.com/x",
            "https://git.gtahub.st/github/owner/name",
        ] {
            let untouched = github_signed(ureq::agent().get(other), other, Some(&settings));
            assert_eq!(untouched.header("Authorization"), None, "{other}");
        }
        let anonymous = github_signed(
            ureq::agent().get("https://api.github.com/rate_limit"),
            "https://api.github.com/rate_limit",
            Some(&Settings::empty()),
        );
        assert_eq!(anonymous.header("Authorization"), None);
    }

    #[test]
    fn a_limit_recorded_for_one_token_does_not_block_another() {
        let now = 1_000;
        let mut slot = Some((2_000, "limited".to_owned(), None));
        assert!(gate_state(&mut slot, &None, now).is_some());
        // Saving a token lifts the gate at once.
        assert_eq!(gate_state(&mut slot, &Some("ghp_a".to_owned()), now), None);
        assert_eq!(slot, None);

        let mut slot = Some((2_000, "limited".to_owned(), Some("ghp_a".to_owned())));
        assert!(gate_state(&mut slot, &Some("ghp_a".to_owned()), now).is_some());
        // Another token has a quota of its own.
        assert_eq!(gate_state(&mut slot, &Some("ghp_b".to_owned()), now), None);
        // Removing it goes back to the anonymous quota, also not the old gate.
        let mut slot = Some((2_000, "limited".to_owned(), Some("ghp_a".to_owned())));
        assert_eq!(gate_state(&mut slot, &None, now), None);

        // The same token is blocked again only until the reset time.
        let mut slot = Some((2_000, "limited".to_owned(), Some("ghp_a".to_owned())));
        assert!(gate_state(&mut slot, &Some("ghp_a".to_owned()), 1_999).is_some());
        assert_eq!(
            gate_state(&mut slot, &Some("ghp_a".to_owned()), 2_000),
            None
        );
        assert_eq!(slot, None);
    }

    #[test]
    fn limit_messages_say_which_quota_ran_out() {
        assert!(rate_limit_opening(false).contains("60 requests an hour"));
        assert!(rate_limit_opening(true).contains("5,000 requests an hour"));
        assert!(rate_limit_opening(true).contains("saved token"));
        assert!(TOKEN_HINT.contains("GitHub token"));
        assert!(TOKEN_HINT.contains("5,000"));
    }

    #[test]
    fn rate_limit_endpoint_answer_is_read() {
        let body = r#"{"resources":{"core":{"limit":5000,"remaining":4997,"reset":1,"used":3}},"rate":{"limit":5000,"remaining":4997}}"#;
        assert_eq!(
            parse_rate_limit(body),
            Some(GithubTokenInfo {
                limit: 5000,
                remaining: 4997
            })
        );
        let older = r#"{"rate":{"limit":60,"remaining":12}}"#;
        assert_eq!(
            parse_rate_limit(older),
            Some(GithubTokenInfo {
                limit: 60,
                remaining: 12
            })
        );
        assert_eq!(parse_rate_limit("{\"message\":\"Bad credentials\"}"), None);
        assert_eq!(parse_rate_limit("not json"), None);
    }

    #[test]
    fn token_shaped_secrets_are_redacted_from_text() {
        let classic = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
        let fine = format!("github_pat_{}", "x".repeat(30));
        let text = format!("url ok, token={classic} and {fine} trailing");
        let hidden = redact_token_shapes(&text);
        assert!(!hidden.contains(&classic), "{hidden}");
        assert!(!hidden.contains(&fine), "{hidden}");
        assert_eq!(hidden.matches("[github-token]").count(), 2);
        assert!(hidden.ends_with("trailing"));
        // Ordinary text, short prefix-looking names and words stay as they are.
        for kept in [
            "ghp_short",
            "github_pat_",
            "larp-more-better",
            "https://api.github.com/repos/owner/name",
            "令牌 ghp_",
        ] {
            assert_eq!(redact_token_shapes(kept), kept, "{kept}");
        }
        assert_eq!(
            redact_token_shapes("前 ghp_aaaaaaaaaaaaaaaaaaaaaaaa 后"),
            "前 [github-token] 后"
        );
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
