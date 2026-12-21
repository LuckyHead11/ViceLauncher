//! Blocking HTTP helpers shared by the catalogue, install, mods and board clients.

use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;
use vl_core::settings::Settings;

pub const USER_AGENT: &str = concat!("ViceLauncher/", env!("CARGO_PKG_VERSION"));

pub fn agent(settings: Option<&Settings>) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT);
    // Settings → proxy: http://[user:pass@]host:port.
    let enabled = settings.is_some_and(|s| {
        s.boolean("proxyEnabled", false)
            || !s.string("proxyUrl").map(str::trim).unwrap_or("").is_empty()
    });
    if enabled
        && let Some(raw) = settings.and_then(|s| s.string("proxyUrl"))
        && let Ok(proxy) = parse_proxy(raw.trim())
    {
        builder = builder.proxy(proxy);
    }
    builder.build()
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

pub fn get_text(url: &str, settings: Option<&Settings>) -> Result<String, String> {
    get_text_with_etag(url, settings, None).map(|(text, _)| text)
}

/// Returns the body and the new ETag. A 304 Not Modified yields an empty body.
pub fn get_text_with_etag(
    url: &str,
    settings: Option<&Settings>,
    etag: Option<&str>,
) -> Result<(String, Option<String>), String> {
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
            Ok((text, etag))
        }
        Err(ureq::Error::Status(304, _)) => Ok((String::new(), etag.map(str::to_owned))),
        Err(ureq::Error::Status(code, _)) => Err(format!("{url}: HTTP {code}")),
        Err(error) => Err(format!("{url}: {error}")),
    }
}

pub fn get_json(url: &str, settings: Option<&Settings>) -> Result<Value, String> {
    let text = get_text(url, settings)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("{url}: invalid JSON: {error}"))
}

/// Downloads `url` to `dest` atomically, reporting (bytes, total) as it goes.
pub fn download_to(
    url: &str,
    dest: &Path,
    settings: Option<&Settings>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let tmp = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    let response = match agent(settings).get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => return Err(format!("{url}: HTTP {code}")),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proxy_with_and_without_auth() {
        assert!(parse_proxy("http://127.0.0.1:8080").is_ok());
        assert!(parse_proxy("http://user:pass@127.0.0.1:8080").is_ok());
    }
}
