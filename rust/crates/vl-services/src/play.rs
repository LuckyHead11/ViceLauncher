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
    /// What the board says about each port; `None` until it has answered once.
    pub board_ports: Option<Vec<crate::board::BoardPort>>,
    /// Reviews and shared sessions.
    pub community: std::sync::Arc<crate::community::Community>,
}

impl PlaySnapshot {
    pub fn board_port(&self, id: &str) -> Option<&crate::board::BoardPort> {
        self.board_ports
            .as_ref()?
            .iter()
            .find(|port| port.id.eq_ignore_ascii_case(id.trim()))
    }

    /// Who is in this port and how it is rated (`MainWindow.LoadLiveAsync`).
    pub fn live_line(&self, id: &str) -> String {
        if self.board_ports.is_none() {
            return "the board could not be reached".to_owned();
        }
        let port = self.board_port(id).cloned().unwrap_or_default();
        let playing = match port.playing {
            ..=0 => "nobody in this port right now".to_owned(),
            1 => "1 person in this port".to_owned(),
            count => format!("{count} people in this port"),
        };
        let reviews = match self.community.week(id, crate::store::now_unix()) {
            Some(week) if week.count == 1 => {
                format!("1 review this week · {:.1}/5", week.verdict)
            }
            Some(week) => format!("{} reviews this week · {:.1}/5", week.count, week.verdict),
            None => "no reviews this week".to_owned(),
        };
        format!("{playing}   ·   {reviews}")
    }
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
        None => Vec::new(),
    };
    // Without the board's own history the page says so; it never shows numbers of its own.
    snapshot.activity = history.as_ref().and_then(activity_from_history);
    snapshot.releases = releases(&cache);
    snapshot.community = crate::community::cached(&cache).into();
    snapshot.board_ports = crate::board::cached_board(&cache).map(|board| board.ports);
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
    if raw.len() < 10 || !raw.is_ascii() {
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
    fn live_line_reads_the_board() {
        let mut snapshot = PlaySnapshot::default();
        assert_eq!(snapshot.live_line("larp"), "the board could not be reached");
        snapshot.board_ports = Some(vec![crate::board::BoardPort {
            id: "larp".to_owned(),
            playing: 3,
            reviews: 1,
            verdict: Some(4.0),
            ..Default::default()
        }]);
        assert_eq!(
            snapshot.live_line("LARP"),
            "3 people in this port   ·   no reviews this week"
        );
        assert_eq!(
            snapshot.live_line("other"),
            "nobody in this port right now   ·   no reviews this week"
        );
    }

    #[test]
    fn no_board_history_means_no_board_numbers() {
        let root = std::env::temp_dir().join(format!("vl-play-offline-{}", std::process::id()));
        let cache = root.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("trend.json"),
            r#"{"2026-12-19":{"vodka":{"score":80}},"2026-12-20":{"vodka":{"score":90}}}"#,
        )
        .unwrap();
        let snapshot = load(&root);
        assert!(snapshot.activity.is_none());
        assert!(snapshot.trending.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
