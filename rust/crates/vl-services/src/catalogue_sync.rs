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

/// Fetches one PortWatch file. Never downgrades HTTPS to plain HTTP.
fn fetch_text(url: &str, settings: &Settings) -> Result<String, String> {
    net::get_text(url, Some(settings))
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

/// The tray message for ports that were not in the list before: only good fits, best three.
fn new_ports_notice(fresh: &[&crate::ports::PortRow]) -> Option<(String, String)> {
    let mut fits: Vec<_> = fresh
        .iter()
        .filter(|row| row.score.is_some_and(|fit| fit >= 70))
        .collect();
    fits.sort_by_key(|row| std::cmp::Reverse(row.score));
    fits.truncate(3);
    let title = match fits.len() {
        0 => return None,
        1 => "New GTA VI port".to_owned(),
        count => format!("{count} new GTA VI ports"),
    };
    let body = fits
        .iter()
        .map(|row| {
            let gpu = if row.gpu_labels.is_empty() {
                "any GPU".to_owned()
            } else {
                row.gpu_labels.join("/")
            };
            let support = if row.recipe.is_none() {
                ", not fully supported yet"
            } else {
                ""
            };
            format!(
                "{}: fit {}/100, {:.0} fps ({gpu}){support}",
                row.name,
                row.score.unwrap_or(0),
                row.fps
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some((title, body))
}

/// The card in the corner: every new port, whatever its score.
fn new_ports_card(fresh: &[&crate::ports::PortRow]) -> Option<(String, String)> {
    match fresh {
        [] => None,
        [row] => {
            let mut facts = Vec::new();
            if row.fps > 0.0 {
                facts.push(format!("About {:.0} fps", row.fps));
            }
            if !row.gpu_labels.is_empty() {
                facts.push(row.gpu_labels.join(", "));
            }
            if row.recipe.is_none() {
                facts.push("Not fully supported yet".to_owned());
            }
            if facts.is_empty() {
                facts.push("Just added to the ports list".to_owned());
            }
            Some((format!("New port: {}", row.name), facts.join(" \u{b7} ")))
        }
        many => {
            let mut names: Vec<_> = many.iter().take(4).map(|row| row.name.clone()).collect();
            if many.len() > names.len() {
                names.push(format!("{} more", many.len() - names.len()));
            }
            Some((format!("{} new ports", many.len()), names.join(", ")))
        }
    }
}

fn finish_refresh(
    local_root: &Path,
    settings: &Settings,
    assets: Option<&AssetLayout>,
    catalog: &Catalog,
    progress: &Reporter,
    cached: bool,
) -> Result<String, String> {
    progress.progress(Some(85.0), "Sorting the ports\u{2026}");
    let snapshot = PortsSnapshot::load(local_root, settings, catalog, assets);
    crate::repo_info::refresh_missing(local_root, settings, &snapshot.rows);
    let updated = store::load_settings(local_root);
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
    let first_list = known.is_empty();
    let mut fresh: Vec<String> = Vec::new();
    if first_list {
        known = snapshot.rows.iter().map(|row| row.id.clone()).collect();
    } else {
        for row in &snapshot.rows {
            if !known.iter().any(|id| id.eq_ignore_ascii_case(&row.id)) {
                known.push(row.id.clone());
                fresh.push(row.id.clone());
            }
        }
    }
    // The first list is not news; after that every id seen for the first time is.
    if !first_list {
        let fresh: Vec<_> = snapshot
            .rows
            .iter()
            .filter(|row| fresh.contains(&row.id))
            .collect();
        if let Some((title, text)) = new_ports_card(&fresh) {
            let port = (fresh.len() == 1).then(|| fresh[0].id.clone());
            progress.new_ports(title, text, port, new_ports_notice(&fresh));
        }
    }
    store::update_settings(local_root, |settings| {
        settings.set("knownPorts", serde_json::json!(known));
        // Reading the saved list again is not a check.
        if !cached {
            settings.set("lastCheckUtc", Value::String(store::now_iso()));
        }
    })
    .map_err(|error| error.to_string())?;
    let verb = if cached {
        "loaded from cache"
    } else {
        "refreshed"
    };
    progress.progress(Some(100.0), format!("Ports {verb}"));
    Ok(format!("{} ports {verb}", snapshot.rows.len()))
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
    // The Mac ports come with the launcher; there is no list to fetch.
    if crate::mac::ON_MAC {
        return finish_refresh(local_root, settings, assets, &catalog, progress, false);
    }
    if !force && cache_fresh(local_root) {
        let cache = crate::ports::read_watch_cache(local_root);
        if let (Some(tracker), Some(community)) = (cache.tracker, cache.community) {
            let claims = crate::ports::read_claims(local_root);
            if !parse_portwatch(&tracker, &community, &claims, &catalog).is_empty() {
                return finish_refresh(local_root, settings, assets, &catalog, progress, true);
            }
        }
    }

    progress.progress(Some(5.0), "Reading the tracker\u{2026}");
    let tracker_text = fetch_text(TRACKER_URL, settings)
        .map_err(|error| format!("Could not reach PortWatch: {error}"))?;
    progress.progress(Some(35.0), "Reading the community list\u{2026}");
    let community_text = fetch_text(COMMUNITY_URL, settings)
        .map_err(|error| format!("Could not reach PortWatch: {error}"))?;
    progress.progress(Some(65.0), "Reading Intel claims\u{2026}");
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

    finish_refresh(local_root, settings, assets, &catalog, progress, false)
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
    let settings = store::load_settings(local_root);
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
    store::set_setting(local_root, "dismissedNotices", Value::Object(dismissed))
        .map_err(|error| error.to_string())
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
    fn every_new_port_gets_a_card_even_a_weak_one() {
        let row = |name: &str, fps: f64| crate::ports::PortRow {
            id: name.to_lowercase(),
            name: name.to_owned(),
            fps,
            ..Default::default()
        };
        assert!(new_ports_card(&[]).is_none());
        let weak = row("Weak", 0.0);
        assert!(new_ports_notice(&[&weak]).is_none());
        let (title, text) = new_ports_card(&[&weak]).unwrap();
        assert_eq!(title, "New port: Weak");
        assert_eq!(text, "Not fully supported yet");
        let rows: Vec<_> = (0..6).map(|n| row(&format!("P{n}"), 30.0)).collect();
        let (title, text) = new_ports_card(&rows.iter().collect::<Vec<_>>()).unwrap();
        assert_eq!(title, "6 new ports");
        assert_eq!(text, "P0, P1, P2, P3, 2 more");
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
            saved.string("lastCheckUtc").is_none(),
            "reading the saved list again is not a check"
        );
        let _ = fs::remove_dir_all(temp);
    }
}
