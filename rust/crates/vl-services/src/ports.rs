//! Read-only port catalogue and local install-state view.

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::score::{self, Rig};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use vl_core::recipe::Recipe;
use vl_core::settings::Settings;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub text: String,
    pub url: String,
    pub link: String,
}

#[derive(Debug, Clone)]
pub struct PortRow {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub approach: String,
    pub summary: String,
    pub gpu_labels: Vec<String>,
    /// Rig-fit score, 0..100 once the measurements are known.
    pub score: Option<i32>,
    /// +1 moved up since yesterday, -1 down, 0 unchanged (DailyTrend).
    pub trend: i32,
    /// Graphics quality as a whole percent (for the rail/options preview).
    pub graphics: i32,
    pub fps: f64,
    /// Progress toward a finished port, 0..100 (PortWatch's scoring model).
    pub percent: f64,
    pub render: f64,
    pub story: f64,
    pub stability: f64,
    pub loads: f64,
    pub boots: f64,
    pub menu: f64,
    pub world: f64,
    pub playable: f64,
    pub manual_score: Option<f64>,
    pub vram_gb: f64,
    pub ram_gb: f64,
    pub platform: String,
    pub verified: bool,
    pub installed: bool,
    pub installed_ref: String,
    pub phase: String,
    pub installed_at: Option<String>,
    pub runs: i64,
    pub playtime_seconds: f64,
    pub last_run_utc: Option<String>,
    pub shaders_prepared: bool,
    pub recipe: Option<Recipe>,
    pub notice: Option<Notice>,
}

impl PortRow {
    pub fn fit(&self) -> f32 {
        self.score.unwrap_or(0) as f32
    }

    pub fn has_build(&self) -> bool {
        self.fps > 0.0 || self.playable >= 1.0
    }

    pub fn is_native_linux(&self) -> bool {
        self.recipe.as_ref().is_some_and(|r| r.linux_badge)
    }
}

impl Default for PortRow {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            repo: String::new(),
            approach: String::new(),
            summary: String::new(),
            gpu_labels: Vec::new(),
            score: None,
            trend: 0,
            graphics: 0,
            fps: 0.0,
            percent: 0.0,
            render: 0.0,
            story: 0.0,
            stability: 0.0,
            loads: 0.0,
            boots: 0.0,
            menu: 0.0,
            world: 0.0,
            playable: 0.0,
            manual_score: None,
            vram_gb: 0.0,
            ram_gb: 0.0,
            platform: String::new(),
            verified: false,
            installed: false,
            installed_ref: String::new(),
            phase: String::new(),
            installed_at: None,
            runs: 0,
            playtime_seconds: 0.0,
            last_run_utc: None,
            shaders_prepared: false,
            recipe: None,
            notice: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PortsSnapshot {
    pub rows: Vec<PortRow>,
    pub workspace: PathBuf,
    pub game_folder: Option<String>,
    pub rig: Rig,
    pub error: Option<String>,
}

impl PortsSnapshot {
    pub fn load(
        local_root: &Path,
        settings: &Settings,
        catalog: &Catalog,
        assets: Option<&AssetLayout>,
    ) -> Self {
        let workspace = workspace_path(local_root, settings);
        let mut rows = read_catalogue(assets, catalog);
        if rows.is_empty() && !catalog.runners.is_empty() {
            rows = runners_as_rows(catalog);
        }
        let mut seen: HashSet<String> = rows.iter().map(|row| row.id.to_lowercase()).collect();
        for runner in &catalog.runners {
            if seen.insert(runner.id.to_lowercase()) {
                rows.push(row_from_runner(runner));
            }
        }
        for row in &mut rows {
            let recipe = catalog
                .runners
                .iter()
                .find(|runner| runner.id.eq_ignore_ascii_case(&row.id))
                .map(|runner| &runner.recipe)
                .filter(|recipe| !recipe.id.is_empty())
                .or_else(|| {
                    catalog
                        .recipes
                        .iter()
                        .find(|recipe| recipe.id.eq_ignore_ascii_case(&row.id))
                });
            if let Some(recipe) = recipe {
                if row.summary.is_empty() {
                    row.summary = catalog
                        .runners
                        .iter()
                        .find(|runner| runner.id.eq_ignore_ascii_case(&row.id))
                        .map(|runner| runner.notes.trim().to_owned())
                        .unwrap_or_default();
                }
                row.platform = if recipe.linux_badge {
                    "linux".to_owned()
                } else {
                    String::new()
                };
                row.notice = notice_from_recipe(recipe);
                row.recipe = Some(recipe.clone());
            }
        }

        let community = read_community(local_root);
        for row in &mut rows {
            if let Some(build) = find_build(&community, row) {
                apply_build(row, build);
            }
            if row.percent <= 0.0 {
                row.percent = score::percent(row);
            }
        }

        let trend_store = read_trend(local_root);
        let yesterday = utc_date_label(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
                - 86400,
        );
        let rig = score::detect_rig(settings.string("gpuAdapter"));
        for row in &mut rows {
            row.trend = trend_for(&trend_store, &yesterday, &row.id, row.percent);
            let fit = score::fit(row, &rig);
            row.score = Some(fit);
            row.graphics = (row.render * 100.0).round() as i32;
            apply_state(row, &workspace);
        }
        rows.sort_by(|a, b| {
            b.score
                .unwrap_or(-1)
                .cmp(&a.score.unwrap_or(-1))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        Self {
            rows,
            workspace,
            game_folder: settings.game_folder().map(str::to_owned),
            rig,
            error: None,
        }
    }

    pub fn find(&self, id: &str) -> Option<&PortRow> {
        self.rows
            .iter()
            .find(|row| row.id.eq_ignore_ascii_case(id.trim()))
    }

    pub fn installed_count(&self) -> usize {
        self.rows.iter().filter(|row| row.installed).count()
    }
}

pub fn workspace_path(local_root: &Path, settings: &Settings) -> PathBuf {
    if let Some(root) = settings.workspace_root() {
        return PathBuf::from(root);
    }
    #[cfg(target_os = "windows")]
    if let Some(game) = settings.game_folder()
        && let Some(std::path::Component::Prefix(prefix)) = Path::new(game).components().next()
    {
        return PathBuf::from(prefix.as_os_str())
            .join("ViceLauncher")
            .join("ports");
    }
    local_root.join("ports")
}

fn read_trend(local_root: &Path) -> Value {
    fs::read_to_string(local_root.join("cache").join("trend.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null)
}

fn trend_for(store: &Value, yesterday: &str, id: &str, percent: f64) -> i32 {
    let Some(day) = store.get(yesterday) else {
        return 0;
    };
    let Some(entry) = day.get(id).or_else(|| {
        day.as_object().and_then(|map| {
            map.iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(id))
                .map(|(_, value)| value)
        })
    }) else {
        return 0;
    };
    let Some(was) = entry.get("score").and_then(Value::as_f64) else {
        return 0;
    };
    if percent > was {
        1
    } else if percent < was {
        -1
    } else {
        0
    }
}

fn utc_date_label(seconds: i64) -> String {
    let days = seconds.div_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}

fn read_community(local_root: &Path) -> Value {
    fs::read_to_string(local_root.join("cache").join("portwatch-community.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok())
        .and_then(|root: Value| root.get("builds").cloned())
        .unwrap_or(Value::Null)
}

fn normalize_repo(raw: &str) -> String {
    raw.trim()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .to_lowercase()
}

fn find_build<'a>(builds: &'a Value, row: &PortRow) -> Option<&'a Value> {
    let builds = builds.as_object()?;
    if let Some(build) = builds.get(&row.id) {
        return Some(build);
    }
    let repo_key = normalize_repo(&row.repo);
    builds.iter().find_map(|(key, build)| {
        let effort = text(build, "effortId");
        let repo = normalize_repo(&text(build, "repo"));
        let name_id = key.trim().to_lowercase().replace(' ', "-");
        (key.eq_ignore_ascii_case(&row.id)
            || name_id.eq_ignore_ascii_case(&row.id)
            || (!effort.is_empty() && effort.eq_ignore_ascii_case(&row.id))
            || (!repo_key.is_empty() && repo == repo_key))
            .then_some(build)
    })
}

fn number(value: &Value, key: &str) -> f64 {
    match value.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::Bool(true)) => 1.0,
        _ => 0.0,
    }
}

fn apply_build(row: &mut PortRow, build: &Value) {
    if let Some(gta) = build.get("gta") {
        let fps = number(gta, "fps");
        let render = number(gta, "render");
        let story = number(gta, "story");
        let stability = number(gta, "stability");
        let vram = number(gta, "vramGb");
        let ram = number(gta, "ramGb");
        if fps > 0.0 {
            row.fps = fps;
        }
        if render > 0.0 {
            row.render = render;
        }
        if story > 0.0 {
            row.story = story;
        }
        if stability > 0.0 {
            row.stability = stability;
        }
        if vram > 0.0 {
            row.vram_gb = vram;
        }
        if ram > 0.0 {
            row.ram_gb = ram;
        }
        for (key, slot) in [
            ("loads", &mut row.loads),
            ("boots", &mut row.boots),
            ("menu", &mut row.menu),
            ("world", &mut row.world),
            ("playable", &mut row.playable),
        ] {
            let value = number(gta, key);
            if value > 0.0 {
                *slot = value;
            }
        }
    }
    if let Some(lab) = build.get("lab")
        && let Some(score) = lab.get("score").and_then(Value::as_f64)
    {
        row.manual_score = Some(score);
        row.percent = score;
    }
}

fn read_catalogue(assets: Option<&AssetLayout>, catalog: &Catalog) -> Vec<PortRow> {
    let Some(layout) = assets else {
        return Vec::new();
    };
    let board_file = layout.root().join("board").join("ports.json");
    let mut rows = Vec::new();
    if let Ok(raw) = fs::read_to_string(&board_file)
        && let Ok(list) = serde_json::from_str::<Vec<Value>>(raw.trim_start_matches('\u{feff}'))
    {
        for item in &list {
            let id = text(item, "id");
            if id.is_empty() {
                continue;
            }
            let mut row = PortRow {
                id,
                name: text(item, "name"),
                repo: text(item, "repo"),
                summary: String::new(),
                gpu_labels: parse_gpu(&text(item, "gpu")),
                score: item.get("score").and_then(Value::as_i64).map(|s| s as i32),
                verified: item
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                ..Default::default()
            };
            let runner = catalog
                .runners
                .iter()
                .find(|r| r.id.eq_ignore_ascii_case(&row.id));
            if let Some(runner) = runner {
                if row.name.is_empty() {
                    row.name = runner.name.clone();
                }
                if row.repo.is_empty() {
                    row.repo = runner.repo.clone();
                }
                row.approach = runner.approach.clone();
                row.summary = runner.notes.trim().to_owned();
                row.fps = runner.fps;
                row.render = runner.render;
                row.story = runner.story;
                row.stability = runner.stability;
                if runner.percent > 0.0 {
                    row.manual_score = Some(runner.percent);
                    row.percent = runner.percent;
                }
                if row.gpu_labels.is_empty() {
                    row.gpu_labels = runner.gpu.clone();
                }
            }
            if row.name.is_empty() {
                row.name = row.id.clone();
            }
            rows.push(row);
        }
    }
    if rows.is_empty() {
        let fallback = layout.data_dir().join("portwatch-fallback.json");
        if let Ok(raw) = fs::read_to_string(&fallback)
            && let Ok(root) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
            && let Some(list) = root.get("efforts").and_then(Value::as_array)
        {
            for item in list {
                let id = text(item, "id");
                if id.is_empty() {
                    continue;
                }
                let gpu: Vec<String> = item
                    .get("gpu")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                rows.push(PortRow {
                    id,
                    name: text(item, "name"),
                    repo: text(item, "repo"),
                    approach: text(item, "approach"),
                    summary: text(item, "summary"),
                    gpu_labels: gpu,
                    ..Default::default()
                });
            }
        }
    }
    rows
}

fn runners_as_rows(catalog: &Catalog) -> Vec<PortRow> {
    catalog.runners.iter().map(row_from_runner).collect()
}

fn row_from_runner(runner: &vl_core::runner::Runner) -> PortRow {
    let platform = runner
        .extra
        .get("platform")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let manual = (runner.percent > 0.0).then_some(runner.percent);
    PortRow {
        id: runner.id.clone(),
        name: if runner.name.trim().is_empty() {
            runner.id.clone()
        } else {
            runner.name.clone()
        },
        repo: runner.repo.clone(),
        approach: runner.approach.clone(),
        summary: runner.notes.trim().to_owned(),
        gpu_labels: runner.gpu.clone(),
        fps: runner.fps,
        render: runner.render,
        story: runner.story,
        stability: runner.stability,
        manual_score: manual,
        percent: runner.percent.max(0.0),
        verified: runner.verified,
        platform,
        recipe: Some(runner.recipe.clone()),
        ..Default::default()
    }
}

fn notice_from_recipe(recipe: &Recipe) -> Option<Notice> {
    let notice = recipe.extra.get("notice")?.as_object()?;
    let title = notice
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let text = notice
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if title.is_empty() && text.is_empty() {
        return None;
    }
    Some(Notice {
        title,
        text,
        url: notice
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        link: notice
            .get("link")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

fn apply_state(row: &mut PortRow, workspace: &Path) {
    let state_path = workspace.join(&row.id).join("state.json");
    let Ok(raw) = fs::read_to_string(state_path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return;
    };
    let phase = get_text(&value, "phase");
    row.installed = matches!(
        phase.to_ascii_lowercase().as_str(),
        "ready" | "running" | "stopped" | "installed"
    );
    row.installed_ref = get_text(&value, "installedRef");
    row.phase = phase;
    let installed_at = get_text(&value, "installedAt");
    row.installed_at = (!installed_at.is_empty()).then_some(installed_at);
    row.runs = value
        .get("runs")
        .or_else(|| value.get("Runs"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    row.playtime_seconds = value
        .get("playtimeSeconds")
        .or_else(|| value.get("PlaytimeSeconds"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let last_run = get_text(&value, "lastRunUtc");
    row.last_run_utc = (!last_run.is_empty()).then_some(last_run);
    row.shaders_prepared = !get_text(&value, "shadersPreparedFor").is_empty();
}

/// "just now", "12 min ago", "5 h ago" or "2 d ago" from an ISO-8601 UTC timestamp.
pub fn ago_text(raw: &str) -> String {
    let Some(at) = parse_utc_seconds(raw) else {
        return String::new();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let span = (now - at).max(0);
    if span < 45 {
        "just now".to_owned()
    } else if span < 3600 {
        format!("{} min ago", span / 60)
    } else if span < 86400 {
        format!("{} h ago", span / 3600)
    } else {
        format!("{} d ago", span / 86400)
    }
}

fn parse_utc_seconds(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if raw.len() < 19 {
        return None;
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: i64 = raw.get(5..7)?.parse().ok()?;
    let day: i64 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    // Days since 1970-01-01 (Howard Hinnant's civil calendar algorithm).
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hour * 3600 + minute * 60 + second)
}

fn get_text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub fn parse_gpu(raw: &str) -> Vec<String> {
    let upper = raw.to_ascii_uppercase();
    let mut out = Vec::new();
    for (key, label) in [
        ("NVIDIA", "NVIDIA"),
        ("AMD", "AMD"),
        ("INTEL", "INTEL"),
        ("NATIVE LINUX", "NATIVE LINUX"),
    ] {
        if upper.contains(key) {
            out.push(label.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetLayout;
    use crate::catalog::load_catalog;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn gpu_labels_are_deduplicated_and_ordered() {
        assert_eq!(parse_gpu("NVIDIA/AMD/Intel"), ["NVIDIA", "AMD", "INTEL"]);
        assert_eq!(parse_gpu("AMD"), ["AMD"]);
        assert_eq!(parse_gpu("NATIVE LINUX"), ["NATIVE LINUX"]);
        assert!(parse_gpu("").is_empty());
    }

    #[test]
    fn canonical_ports_merge_runners_and_read_workspace_state() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let layout = AssetLayout::from_root(repo);
        let catalog = load_catalog(&layout).unwrap();
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = std::env::temp_dir().join(format!("vl-ports-{}-{unique}", std::process::id()));
        let ports_dir = temp.join("ports");
        fs::create_dir_all(ports_dir.join("cnf")).unwrap();
        fs::write(
            ports_dir.join("cnf").join("state.json"),
            r#"{"phase":"Ready","installedRef":"v1.3.1","runs":4,"playtimeSeconds":3600}"#,
        )
        .unwrap();
        let settings = Settings::parse(&format!(
            r#"{{"workspaceRoot":{}}}"#,
            serde_json::to_string(&ports_dir).unwrap()
        ))
        .unwrap();

        let snapshot = PortsSnapshot::load(&temp, &settings, &catalog, Some(&layout));
        assert!(snapshot.rows.iter().any(|row| row.id == "pengvin"));
        assert!(snapshot.rows.iter().any(|row| row.id == "gimzzy"));
        let cnf = snapshot.find("cnf").unwrap();
        assert!(cnf.installed);
        assert_eq!(cnf.installed_ref, "v1.3.1");
        assert_eq!(cnf.runs, 4);
        assert_eq!(snapshot.installed_count(), 1);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn community_build_enriches_fit_and_progress() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp =
            std::env::temp_dir().join(format!("vl-ports-cc-{}-{unique}", std::process::id()));
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("portwatch-community.json"),
            r#"{"builds":{"larp-more-better":{"repo":"larp-more-better/larp-more-better","gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"render":0.87,"fps":28.5,"vramGb":11,"ramGb":14},"lab":{"score":92.4}}}}"#,
        )
        .unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let layout = AssetLayout::from_root(repo);
        let catalog = load_catalog(&layout).unwrap();
        let settings = Settings::empty();
        let snapshot = PortsSnapshot::load(&temp, &settings, &catalog, Some(&layout));
        let larp = snapshot.find("larp-more-better").unwrap();
        assert_eq!(larp.percent, 92.4);
        assert_eq!(larp.fps, 28.5);
        assert_eq!(larp.vram_gb, 11.0);
        assert_eq!(larp.ram_gb, 14.0);
        assert_eq!(larp.score, Some(score::fit(larp, &snapshot.rig)));
        let _ = fs::remove_dir_all(temp);
    }
}
