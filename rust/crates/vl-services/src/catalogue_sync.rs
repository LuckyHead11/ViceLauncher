//! Live PortWatch/tracker catalogue refresh and notice dismissal.

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::net;
use crate::ports::{
    IntelClaims, Notice, PortsSnapshot, RECIPE_NOTICE_KIND, default_intel_claims, notice_key,
    parse_intel_claims, parse_portwatch,
};
use crate::progress::Reporter;
use crate::store;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};
use vl_core::settings::Settings;

const TRACKER_URL: &str = "https://portwatch-vi.xyz/data/tracker.json";
const COMMUNITY_URL: &str = "https://portwatch-vi.xyz/data/community.json";
const CLAIMS_URL: &str = "https://portwatch-vi.xyz/assets/js/lab-engine.js";

/// WPF PortWatchClient.Fresh: cached tracker/community stay fresh for three hours.
const FRESH_SECONDS: u64 = 3 * 3600;

/// Fetches one PortWatch file. WPF retries with TLS 1.2 when the handshake breaks; ureq's
/// rustls client cannot pin a version, so a TLS-looking failure falls back to plain HTTP.
fn fetch_text(url: &str, settings: &Settings) -> Result<String, String> {
    match net::get_text(url, Some(settings)) {
        Ok(text) => Ok(text),
        Err(first) => {
            let lower = first.to_lowercase();
            let tls = ["tls", "ssl", "handshake", "certificate", "protocol"]
                .iter()
                .any(|needle| lower.contains(needle));
            if tls && let Some(rest) = url.strip_prefix("https://") {
                let http_url = format!("http://{rest}");
                if let Ok(text) = net::get_text(&http_url, Some(settings)) {
                    return Ok(text);
                }
            }
            Err(first)
        }
    }
}

fn parse_json(label: &str, text: &str) -> Result<Value, String> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("PortWatch {label} is not valid JSON: {error}"))
}

fn cache_fresh(local_root: &Path) -> bool {
    let dir = local_root.join("cache");
    let now = SystemTime::now();
    ["portwatch-tracker.json", "portwatch-community.json"]
        .iter()
        .all(|name| {
            let Ok(modified) = fs::metadata(dir.join(name)).and_then(|meta| meta.modified()) else {
                return false;
            };
            match now.duration_since(modified) {
                Ok(age) => age < Duration::from_secs(FRESH_SECONDS),
                // A future timestamp is not stale.
                Err(_) => true,
            }
        })
}

fn load_catalog(assets: Option<&AssetLayout>) -> Catalog {
    assets
        .and_then(|layout| crate::catalog::load_catalog(layout).ok())
        .unwrap_or_default()
}

fn finish_refresh(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    catalog: &Catalog,
    progress: &Reporter,
    detail: &str,
    verb: &str,
) -> Result<String, String> {
    let snapshot = PortsSnapshot::load(local_root, settings, catalog, assets);
    crate::repo_info::refresh_missing(local_root, settings, &snapshot.rows);
    let mut updated = store::load_settings(local_root);
    let mut known: Vec<String> = updated
        .raw("knownPorts")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if known.is_empty() {
        known = snapshot.rows.iter().map(|row| row.id.clone()).collect();
    } else {
        for row in &snapshot.rows {
            if !known.iter().any(|id| id.eq_ignore_ascii_case(&row.id)) {
                known.push(row.id.clone());
            }
        }
    }
    updated.set("knownPorts", serde_json::json!(known));
    updated.set("lastCheckUtc", Value::String(store::now_iso()));
    store::save_settings(local_root, &updated).map_err(|error| error.to_string())?;
    progress.progress(Some(100.0), detail);
    Ok(format!("{} ports {}", snapshot.rows.len(), verb))
}

/// Always fetches PortWatch and rewrites the cache files.
pub fn refresh_ports(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    progress: &Reporter,
) -> Result<String, String> {
    refresh_ports_cached(local_root, settings, assets, progress, true)
}

/// Refreshes PortWatch, reusing cache files younger than three hours unless `force` is set.
pub fn refresh_ports_cached(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    progress: &Reporter,
    force: bool,
) -> Result<String, String> {
    let catalog = load_catalog(assets);
    if !force && cache_fresh(local_root) {
        let cache = crate::ports::read_watch_cache(local_root);
        if let (Some(tracker), Some(community)) = (cache.tracker, cache.community) {
            let claims = crate::ports::read_claims(local_root);
            if !parse_portwatch(&tracker, &community, &claims, &catalog).is_empty() {
                return finish_refresh(
                    local_root,
                    settings,
                    assets,
                    &catalog,
                    progress,
                    "Ports loaded from cache",
                    "loaded from cache",
                );
            }
        }
    }

    progress.progress(None, "Checking PortWatch\u{2026}");
    progress.progress(None, "Reading the tracker\u{2026}");
    let tracker_text = fetch_text(TRACKER_URL, settings)
        .map_err(|error| format!("Could not reach PortWatch: {error}"))?;
    progress.progress(None, "Reading the community list\u{2026}");
    let community_text = fetch_text(COMMUNITY_URL, settings)
        .map_err(|error| format!("Could not reach PortWatch: {error}"))?;
    progress.progress(None, "Reading Intel claims\u{2026}");
    let claims: IntelClaims = match fetch_text(CLAIMS_URL, settings) {
        Ok(text) => parse_intel_claims(&text),
        // Claims are an enhancement; the fallback table still labels Intel builds.
        Err(_) => default_intel_claims(),
    };
    let tracker = parse_json("tracker", &tracker_text)?;
    let community = parse_json("community data", &community_text)?;
    if parse_portwatch(&tracker, &community, &claims, &catalog).is_empty() {
        return Err("PortWatch returned no usable ports".to_owned());
    }

    // Only touch the caches after every fetch and the parse succeeded.
    let cache_dir = local_root.join("cache");
    let claims_text = serde_json::to_string(&claims).unwrap_or_else(|_| "{}".to_owned());
    for (name, text) in [
        ("portwatch-tracker.json", tracker_text.as_str()),
        ("portwatch-community.json", community_text.as_str()),
        ("portwatch-claims.json", claims_text.as_str()),
    ] {
        let path = cache_dir.join(name);
        store::atomic_write(&path, text.as_bytes())
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }

    finish_refresh(
        local_root,
        settings,
        assets,
        &catalog,
        progress,
        "Ports refreshed",
        "refreshed",
    )
}

pub fn dismiss_notice(
    local_root: &Path,
    port_id: &str,
    notice: &Notice,
) -> Result<Settings, String> {
    let port_id = port_id.trim();
    if port_id.is_empty() {
        return Err("missing port id".to_owned());
    }
    let kind = if notice.kind.trim().is_empty() {
        RECIPE_NOTICE_KIND
    } else {
        notice.kind.trim()
    };
    let key = notice_key(kind, &notice.title, &notice.text);
    let mut settings = store::load_settings(local_root);
    let mut dismissed = settings
        .raw("dismissedNotices")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let entry_key = dismissed
        .keys()
        .find(|id| id.eq_ignore_ascii_case(port_id))
        .cloned()
        .unwrap_or_else(|| port_id.to_owned());
    let entry = dismissed
        .entry(entry_key)
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    let keys = entry.as_array_mut().expect("array just ensured");
    if !keys
        .iter()
        .any(|value| value.as_str() == Some(key.as_str()))
    {
        keys.push(Value::String(key));
    }
    settings.set("dismissedNotices", Value::Object(dismissed));
    store::save_settings(local_root, &settings).map_err(|error| error.to_string())?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("vl-sync-{tag}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn notice(kind: &str, title: &str, text: &str) -> Notice {
        Notice {
            kind: kind.to_owned(),
            title: title.to_owned(),
            text: text.to_owned(),
            url: String::new(),
            link: String::new(),
        }
    }

    #[test]
    fn dismiss_notice_persists_keys_alongside_existing_settings() {
        let temp = temp_dir("dismiss");
        fs::write(
            temp.join("settings.json"),
            r#"{"theme":"nord","future":{"keep":[1,2]}}"#,
        )
        .unwrap();
        let item = notice(RECIPE_NOTICE_KIND, "Heads up", "Details");
        let expected = notice_key(RECIPE_NOTICE_KIND, "Heads up", "Details");

        let updated = dismiss_notice(&temp, "cnf", &item).unwrap();
        assert_eq!(
            updated.raw("dismissedNotices").unwrap()["cnf"][0],
            json!(expected)
        );

        let again = dismiss_notice(&temp, "cnf", &item).unwrap();
        let keys = again.raw("dismissedNotices").unwrap()["cnf"]
            .as_array()
            .unwrap();
        assert_eq!(keys.len(), 1, "same notice key is not stored twice");

        let third =
            dismiss_notice(&temp, "cnf", &notice(RECIPE_NOTICE_KIND, "Two", "More")).unwrap();
        let keys = third.raw("dismissedNotices").unwrap()["cnf"]
            .as_array()
            .unwrap();
        assert_eq!(keys.len(), 2);

        let reloaded = store::load_settings(&temp);
        assert_eq!(reloaded.string("theme"), Some("nord"));
        assert_eq!(reloaded.raw("future"), Some(&json!({"keep": [1, 2]})));
        assert_eq!(
            reloaded.raw("dismissedNotices"),
            third.raw("dismissedNotices")
        );

        assert!(dismiss_notice(&temp, "  ", &item).is_err());
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn dismiss_notice_defaults_a_blank_kind_to_recipe() {
        let temp = temp_dir("kind");
        let updated = dismiss_notice(&temp, "cnf", &notice("", "Title", "Text")).unwrap();
        assert_eq!(
            updated.raw("dismissedNotices").unwrap()["cnf"][0],
            json!(notice_key(RECIPE_NOTICE_KIND, "Title", "Text"))
        );
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn refresh_ports_cached_uses_fresh_cache_without_network() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let layout = AssetLayout::from_root(repo);
        let temp = temp_dir("cached");
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("portwatch-tracker.json"), r#"{"efforts":[]}"#).unwrap();
        fs::write(
            cache.join("portwatch-community.json"),
            r#"{"builds":{"larp-more-better":{"name":"larp-more-better","repo":"larp-more-better/larp-more-better","status":"testing","rt":"on","testers":40,"lab":{"score":92.4,"playable":true},"byVendor":{"NVIDIA":{}},"gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"render":0.87,"fps":28.5,"vramGb":11,"ramGb":14},"modes":{"on":{"testers":40,"lab":{"score":92.4,"playable":true},"gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"render":0.87,"fps":28.5,"vramGb":11,"ramGb":14}}}}}}"#,
        )
        .unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let reporter = Reporter::new(tx, "refresh", None);
        let message =
            refresh_ports_cached(&temp, &Settings::empty(), Some(&layout), &reporter, false)
                .unwrap();
        assert!(message.ends_with(" ports loaded from cache"), "{message}");
        let saved = store::load_settings(&temp);
        let known = saved.raw("knownPorts").unwrap().as_array().unwrap();
        assert!(known.iter().any(|id| id == "larp-more-better"));
        assert!(
            saved
                .string("lastCheckUtc")
                .is_some_and(|text| !text.trim().is_empty())
        );
        let _ = fs::remove_dir_all(temp);
    }
}
