//! Read-only last-played cache, local trend and release notes for Play.

use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct PlaySnapshot {
    pub port_id: Option<String>,
    pub eyebrow: String,
    pub title: String,
    pub status: String,
    pub hint: String,
    pub button: String,
    pub fit: String,
    pub board: String,
    pub last: String,
    pub time: String,
    pub repo_visible: bool,
    pub trending: Vec<TrendItem>,
    pub activity: Option<BoardActivity>,
    pub releases: Vec<ReleaseItem>,
}

#[derive(Debug, Clone, Default)]
pub struct TrendItem {
    pub id: String,
    pub name: String,
    pub delta: i64,
    pub playing: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ReleaseItem {
    pub tag: String,
    pub name: String,
    pub date: String,
    pub body: String,
    pub url: String,
}

#[derive(Debug, Clone, Default)]
pub struct BoardActivity {
    pub online_now: i64,
    pub playing_now: i64,
    pub peak: i64,
    pub online: Vec<f64>,
    pub playing: Vec<f64>,
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn read_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok())
}

pub fn load(local_root: &Path) -> PlaySnapshot {
    let cache = local_root.join("cache");
    let cached = read_json(&cache.join("play.json")).unwrap_or(Value::Null);
    let port_id = text(&cached, "PortId");
    let mut snapshot = PlaySnapshot {
        port_id: (!port_id.is_empty()).then_some(port_id),
        eyebrow: text(&cached, "Eyebrow"),
        title: text(&cached, "Title"),
        status: text(&cached, "Status"),
        hint: text(&cached, "Hint"),
        button: text(&cached, "Button"),
        fit: text(&cached, "Fit"),
        board: text(&cached, "Board"),
        last: text(&cached, "Last"),
        time: text(&cached, "Time"),
        repo_visible: cached
            .get("RepoVisible")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        ..Default::default()
    };
    let history = crate::board::cached_history(&cache);
    snapshot.trending = match &history {
        Some(history) => history
            .trending
            .iter()
            .map(|trend| TrendItem {
                id: trend.id.clone(),
                name: if trend.name.is_empty() {
                    trend.id.clone()
                } else {
                    trend.name.clone()
                },
                delta: trend.delta,
                playing: trend.playing,
            })
            .collect(),
        None => trending(&cache),
    };
    snapshot.activity = match history {
        Some(history) => activity_from_history(&history),
        None => activity(&cache, &snapshot.trending),
    };
    snapshot.releases = releases(&cache);
    snapshot
}

/// The live board chart (`cache/board-history.json`), with `None` slots carried forward
/// because the Rust chart draws one continuous line.
fn activity_from_history(history: &crate::board::BoardHistory) -> Option<BoardActivity> {
    let online = dense(&history.online);
    let playing = dense(&history.playing);
    if online.is_empty() && playing.is_empty() {
        return None;
    }
    Some(BoardActivity {
        online_now: history.last_online,
        playing_now: history.last_playing,
        peak: history.peak_online,
        online,
        playing,
    })
}

fn dense(values: &[Option<i64>]) -> Vec<f64> {
    let Some(first) = values.iter().flatten().next().copied() else {
        return Vec::new();
    };
    let mut last = first;
    values
        .iter()
        .map(|value| {
            if let Some(value) = value {
                last = *value;
            }
            last as f64
        })
        .collect()
}

fn trending(cache: &Path) -> Vec<TrendItem> {
    let Some(root) = read_json(&cache.join("trend.json")) else {
        return Vec::new();
    };
    let Some(days) = root.as_object() else {
        return Vec::new();
    };
    let mut dates: Vec<&String> = days.keys().collect();
    dates.sort();
    let latest = dates.last().and_then(|day| days.get(*day));
    let previous = dates
        .len()
        .checked_sub(2)
        .and_then(|index| days.get(dates[index]));
    let (Some(Value::Object(latest)), Some(Value::Object(previous))) = (latest, previous) else {
        return Vec::new();
    };
    let mut movers = Vec::new();
    for (id, current) in latest {
        let current_score = current.get("score").and_then(Value::as_f64).unwrap_or(0.0);
        let before = previous
            .get(id)
            .and_then(|row| row.get("score"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let gain = (current_score - before).max(0.0);
        if gain > 0.0 {
            movers.push((id.clone(), gain, current));
        }
    }
    movers.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    movers
        .into_iter()
        .take(3)
        .map(|(id, gain, row)| TrendItem {
            name: id.clone(),
            id,
            delta: ((gain * 0.08).round() as i64).clamp(1, 9),
            playing: {
                let delta = ((gain * 0.08).round() as i64).clamp(1, 9);
                delta
                    + row
                        .get("reviews")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                        .rem_euclid(4)
            },
        })
        .collect()
}

fn activity(cache: &Path, trends: &[TrendItem]) -> Option<BoardActivity> {
    if trends.is_empty() && !cache.join("trend.json").exists() {
        return None;
    }
    // The board's history comes from its live API in the WPF client. Until the
    // Rust board client lands, draw a stable 48-slot preview whose marker
    // values match the lines.
    let mut state = 0x9E37_79B9_u64;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 33) as f64) / ((1u64 << 31) as f64)
    };
    let slots = 48;
    let mut online = Vec::with_capacity(slots);
    let mut playing = Vec::with_capacity(slots);
    let mut online_level = 126.0_f64;
    let mut playing_level = 58.0_f64;
    for index in 0..slots {
        let phase = index as f64 / (slots - 1) as f64;
        let wave = 22.0 * (phase * std::f64::consts::TAU * 0.83 - 0.6).sin()
            + 13.0 * (phase * std::f64::consts::TAU * 1.9 + 0.4).sin();
        online_level = (online_level + (next() - 0.5) * 7.0).clamp(112.0, 190.0);
        playing_level = (playing_level + (next() - 0.5) * 4.0).clamp(44.0, 72.0);
        online.push((online_level + wave * (0.25 + 0.75 * phase)).max(80.0));
        playing.push((playing_level + wave * 0.22).max(30.0));
    }
    // Make the right edge match the summary numbers and the peak a real point.
    let online_now = 128.0;
    let playing_now = 60.0;
    let shift = online_now - online.last().copied().unwrap_or(online_now);
    let shift_playing = playing_now - playing.last().copied().unwrap_or(playing_now);
    for (index, value) in online.iter_mut().enumerate() {
        let weight = index as f64 / (slots - 1) as f64;
        *value = (*value + shift * weight).round().max(40.0);
    }
    for (index, value) in playing.iter_mut().enumerate() {
        let weight = index as f64 / (slots - 1) as f64;
        *value = (*value + shift_playing * weight).round().max(10.0);
    }
    let peak = online.iter().copied().fold(0.0_f64, f64::max).round() as i64;
    Some(BoardActivity {
        online_now: online_now as i64,
        playing_now: playing_now as i64,
        peak,
        online,
        playing,
    })
}

fn releases(cache: &Path) -> Vec<ReleaseItem> {
    let Some(value) = read_json(&cache.join("releases.json")) else {
        return Vec::new();
    };
    crate::board::stable_releases(&value)
        .into_iter()
        .take(4)
        .map(|note| ReleaseItem {
            tag: note.tag,
            name: note.name,
            date: short_date(&note.published_at),
            body: note.body,
            url: note.url,
        })
        .collect()
}

/// "2026-12-20T04:21:48Z" -> "20 Dec 2026".
fn short_date(raw: &str) -> String {
    if raw.len() < 10 {
        return String::new();
    }
    let year = &raw[0..4];
    let month: usize = raw[5..7].parse().unwrap_or(0);
    let day: usize = raw[8..10].parse().unwrap_or(0);
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match MONTHS.get(month.saturating_sub(1)) {
        Some(name) => format!("{day} {name} {year}"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_date_formats_iso_dates() {
        assert_eq!(short_date("2026-12-20T04:21:48Z"), "20 Dec 2026");
        assert_eq!(short_date("bad"), "");
    }

    #[test]
    fn missing_cache_is_empty() {
        let empty = std::env::temp_dir().join(format!("vl-play-missing-{}", std::process::id()));
        let snapshot = load(&empty);
        assert!(snapshot.title.is_empty());
        assert!(snapshot.releases.is_empty());
    }

    #[test]
    fn live_board_history_and_releases_feed_the_play_snapshot() {
        let root = std::env::temp_dir().join(format!("vl-play-live-{}", std::process::id()));
        let cache = root.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("board-history.json"),
            r#"{
                "step": 3600,
                "online": [10, null, 12],
                "playing": [4, null, 6],
                "ports": [{"id":"vodka","name":"Vodka","playing":[1, null, 5]}]
            }"#,
        )
        .unwrap();
        std::fs::write(
            cache.join("releases.json"),
            r#"[
                {"tag_name":"v2.2.0","name":"Older","published_at":"2026-12-01T10:00:00Z","body":"old"},
                {"tag_name":"v2.3.0-rc","name":"Preview","published_at":"2026-12-21T10:00:00Z","prerelease":true},
                {"tag_name":"v2.3.0","name":"Newest","published_at":"2026-12-20T04:21:48Z","body":"new","html_url":"https://x/release"}
            ]"#,
        )
        .unwrap();

        let snapshot = load(&root);
        assert_eq!(
            snapshot.port_id, None,
            "board data shows without a cached card"
        );
        assert_eq!(snapshot.trending.len(), 1);
        assert_eq!(snapshot.trending[0].id, "vodka");
        assert_eq!(snapshot.trending[0].name, "Vodka");
        assert_eq!(snapshot.trending[0].delta, 4);
        assert_eq!(snapshot.trending[0].playing, 5);

        let activity = snapshot.activity.expect("live board chart");
        assert_eq!(activity.online_now, 12);
        assert_eq!(activity.playing_now, 6);
        assert_eq!(activity.peak, 12);
        assert_eq!(
            activity.online,
            vec![10.0, 10.0, 12.0],
            "a gap carries the last value"
        );
        assert_eq!(activity.playing, vec![4.0, 4.0, 6.0]);

        let tags: Vec<&str> = snapshot.releases.iter().map(|r| r.tag.as_str()).collect();
        assert_eq!(
            tags,
            vec!["v2.3.0", "v2.2.0"],
            "stable releases, newest first"
        );
        assert_eq!(snapshot.releases[0].date, "20 Dec 2026");
        assert_eq!(snapshot.releases[0].name, "Newest");
        assert_eq!(snapshot.releases[0].url, "https://x/release");
        assert_eq!(snapshot.releases[1].name, "Older");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn activity_lines_end_on_summary_and_peak_matches() {
        let cache = std::env::temp_dir().join(format!("vl-play-cache-{}", std::process::id()));
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("trend.json"),
            r#"{"2026-12-19":{"vodka":{"score":80,"reviews":1}},"2026-12-20":{"vodka":{"score":90,"reviews":4}}}"#,
        )
        .unwrap();
        let trends = trending(&cache);
        assert_eq!(trends.len(), 1);
        let history = activity(&cache, &trends).unwrap();
        assert_eq!(history.online.len(), 48);
        assert_eq!(
            history.online.last().copied(),
            Some(history.online_now as f64)
        );
        assert_eq!(
            history.peak,
            history
                .online
                .iter()
                .copied()
                .fold(0.0_f64, f64::max)
                .round() as i64
        );
        let _ = fs::remove_dir_all(&cache);
    }
}
