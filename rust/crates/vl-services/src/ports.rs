//! Read-only port catalogue and local install-state view.

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use crate::score::{self, Rig};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use vl_core::recipe::Recipe;
use vl_core::runner::Runner;
use vl_core::settings::Settings;

/// The notice kind WPF passes to `BuildRecipeNotice` (`BuildNotice(..., kind: "recipe")`).
pub const RECIPE_NOTICE_KIND: &str = "recipe";

/// PortWatch Lab's README-backed GPU claims (`portwatch-claims.json`).
pub type IntelClaims = HashMap<String, Vec<String>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notice {
    /// PortStore.NoticeKey's kind; recipe notices use [`RECIPE_NOTICE_KIND`].
    pub kind: String,
    pub title: String,
    pub text: String,
    pub url: String,
    pub link: String,
}

/// `PortStore.NoticeKey`: lowercase hex of the first 16 chars of SHA256(kind\ntitle\ndetail).
pub fn notice_key(kind: &str, title: &str, detail: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update(b"\n");
    hasher.update(title.as_bytes());
    hasher.update(b"\n");
    hasher.update(detail.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn notice_dismissed(settings: &Settings, port_id: &str, notice: &Notice) -> bool {
    let kind = if notice.kind.trim().is_empty() {
        RECIPE_NOTICE_KIND
    } else {
        notice.kind.trim()
    };
    let key = notice_key(kind, &notice.title, &notice.text);
    let Some(dismissed) = settings.raw("dismissedNotices").and_then(Value::as_object) else {
        return false;
    };
    let entry = dismissed.get(port_id).or_else(|| {
        dismissed
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(port_id))
            .map(|(_, value)| value)
    });
    entry.and_then(Value::as_array).is_some_and(|keys| {
        keys.iter()
            .any(|value| value.as_str() == Some(key.as_str()))
    })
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
        let cache = read_watch_cache(local_root);
        let claims = read_claims(local_root);

        // PortWatch is the primary catalogue: cached tracker/community first, then the shipped
        // fallback snapshot. board/ports.json is legacy-only (see below).
        let mut rows = match (&cache.tracker, &cache.community) {
            (Some(tracker), Some(community)) => {
                parse_portwatch(tracker, community, &claims, catalog)
            }
            _ => Vec::new(),
        };
        if rows.is_empty() {
            rows = fallback_portwatch(assets, &claims, catalog);
        }
        let mut seen_ids: HashSet<String> = rows
            .iter()
            .map(|row| row.id.trim().to_lowercase())
            .collect();
        let mut seen_repos: HashSet<String> = rows
            .iter()
            .map(|row| repo_key(&row.repo))
            .filter(|key| !key.is_empty())
            .collect();

        // WPF RunnerCatalog.MergeInto: shipped and user runners stay first-class ports, merged
        // by id or repository.
        for runner in &catalog.runners {
            let id = runner.id.trim().to_lowercase();
            if id.is_empty() || seen_ids.contains(&id) {
                continue;
            }
            let row = row_from_runner(runner);
            let key = repo_key(&row.repo);
            if !key.is_empty() && seen_repos.contains(&key) {
                continue;
            }
            seen_ids.insert(id);
            if !key.is_empty() {
                seen_repos.insert(key);
            }
            rows.push(row);
        }

        // Legacy board/ports.json rows only appear with legacyPortsEnabled, when installed, or
        // when already represented by a live PortWatch row (which wins by id/repo above).
        let legacy_enabled = settings.boolean("legacyPortsEnabled", false);
        let hide_buildwatch = settings.boolean("hideBuildwatchPorts", false);
        let mut legacy_only: HashSet<String> = HashSet::new();
        for board_row in read_board_ports(assets, catalog) {
            let id = board_row.id.trim().to_lowercase();
            let key = repo_key(&board_row.repo);
            if id.is_empty()
                || seen_ids.contains(&id)
                || (!key.is_empty() && seen_repos.contains(&key))
            {
                continue;
            }
            let installed = port_installed(&workspace, &board_row.id);
            if !(legacy_enabled || installed) || (hide_buildwatch && !installed) {
                continue;
            }
            seen_ids.insert(id.clone());
            if !key.is_empty() {
                seen_repos.insert(key);
            }
            legacy_only.insert(id);
            rows.push(board_row);
        }

        // Port folders already on disk always stay visible, even when no catalogue still lists
        // them and even if an install was interrupted (WPF LegacyPorts treats any port folder as
        // installed for listing).
        for id in installed_port_ids(&workspace) {
            let key = id.trim().to_lowercase();
            if key.is_empty() || !seen_ids.insert(key.clone()) {
                continue;
            }
            rows.push(row_for_installed(catalog, &id));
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
                if recipe.linux_badge {
                    row.platform = "linux".to_owned();
                }
                row.notice = notice_from_recipe(recipe)
                    .filter(|notice| !notice_dismissed(settings, &row.id, notice));
                row.recipe = Some(recipe.clone());
            }
        }

        apply_repo_overrides(settings, &mut rows);

        for row in &mut rows {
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
                .then_with(|| {
                    b.percent
                        .partial_cmp(&a.percent)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        if hide_buildwatch {
            rows.retain(|row| row.installed || !legacy_only.contains(&row.id.to_lowercase()));
        }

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
        // Prefix alone ("J:") is drive-relative; keep the root separator so scripts and
        // CreateProcess get an absolute path ("J:\\ViceLauncher\\ports").
        let mut root = prefix.as_os_str().to_os_string();
        root.push(std::path::MAIN_SEPARATOR_STR);
        return PathBuf::from(root).join("ViceLauncher").join("ports");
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

pub(crate) struct WatchCache {
    pub(crate) tracker: Option<Value>,
    pub(crate) community: Option<Value>,
}

pub(crate) fn read_watch_cache(local_root: &Path) -> WatchCache {
    let dir = local_root.join("cache");
    WatchCache {
        tracker: crate::store::read_json(&dir.join("portwatch-tracker.json")),
        community: crate::store::read_json(&dir.join("portwatch-community.json")),
    }
}

fn claims_from_value(value: &Value) -> Option<IntelClaims> {
    let map = value.as_object()?;
    let mut loaded = IntelClaims::new();
    for (key, value) in map {
        let Some(items) = value.as_array() else {
            continue;
        };
        let values: Vec<String> = items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect();
        if !values.is_empty() {
            loaded.insert(key.trim().to_lowercase(), values);
        }
    }
    (!loaded.is_empty()).then_some(loaded)
}

pub(crate) fn read_claims(local_root: &Path) -> IntelClaims {
    let fallback = default_intel_claims();
    let path = local_root.join("cache").join("portwatch-claims.json");
    let Some(value) = crate::store::read_json(&path) else {
        return fallback;
    };
    claims_from_value(&value).unwrap_or(fallback)
}

/// PortWatch's built-in README-backed Intel claims table (the fallback when lab-engine.js cannot be read).
pub fn default_intel_claims() -> IntelClaims {
    let mut claims = IntelClaims::new();
    for id in [
        "victory-intel",
        "clancy-larp",
        "larp-amd",
        "larp-amd-rdna1",
        "port-live",
        "projectmattia",
        "leila",
        "longroad",
        "victory-lite",
        "jlvi",
        "miamivice",
        "palmline",
    ] {
        claims.insert(id.to_owned(), vec!["Intel".to_owned()]);
    }
    claims
}

/// Pulls `LAB_GPU_CLAIMS = { ... };` out of PortWatch's `lab-engine.js`.
pub fn parse_intel_claims(text: &str) -> IntelClaims {
    let mut result = default_intel_claims();
    let Some(start) = text.find("LAB_GPU_CLAIMS") else {
        return result;
    };
    let Some(open_rel) = text[start..].find('{') else {
        return result;
    };
    let open = start + open_rel;
    let Some(close_rel) = text[open..].find("};") else {
        return result;
    };
    let close = open + close_rel;
    for line in text[open + 1..close].lines() {
        let Some(colon) = line.find(':') else {
            continue;
        };
        let Some(brace_rel) = line[colon..].find('[') else {
            continue;
        };
        let brace = colon + brace_rel;
        let Some(end_rel) = line[brace..].find(']') else {
            continue;
        };
        let end = brace + end_rel;
        if colon == 0 || brace <= colon || end <= brace {
            continue;
        }
        let key = line[..colon]
            .trim()
            .trim_matches(|c| c == '\'' || c == '"' || c == ',' || c == ' ')
            .to_lowercase();
        if key.is_empty() {
            continue;
        }
        let values: Vec<String> = line[brace + 1..end]
            .split(',')
            .map(|value| value.trim().trim_matches(|c| c == '\'' || c == '"'))
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect();
        if !values.is_empty() {
            result.insert(key, values);
        }
    }
    result
}

/// PortWatchClient.RepoKey: canonical owner/name across GitHub, Gitea mirrors and rad: URLs.
fn repo_key(raw: &str) -> String {
    let mut text = raw.trim().to_lowercase();
    if text.is_empty() {
        return text;
    }
    if let Some(at) = text.find("://") {
        text = text[at + 3..].to_owned();
    }
    text = text.trim_end_matches('/').to_owned();
    if let Some(stripped) = text.strip_suffix(".git") {
        text = stripped.to_owned();
    }
    if let Some(stripped) = text.strip_prefix("www.") {
        text = stripped.to_owned();
    }
    if text.starts_with("rad:") {
        return text;
    }
    let parts: Vec<&str> = text.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [owner, name] => format!("{owner}/{name}"),
        [host, owner, name, ..]
            if *host == "git.gtahub.st"
                && owner.eq_ignore_ascii_case("github")
                && name.contains("--") =>
        {
            let (left, right) = name.split_once("--").unwrap_or((name, ""));
            format!("{left}/{right}")
        }
        [.., owner, name] => format!("{owner}/{name}"),
    }
}

fn repo_aliases(raw: &str) -> Vec<String> {
    let key = repo_key(raw);
    if key.is_empty() {
        return Vec::new();
    }
    if key.starts_with("rad:") {
        return vec![key];
    }
    vec![key.clone(), format!("github.com/{key}")]
}

fn is_safe_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id != "."
        && id != ".."
        && !id.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
        })
}

fn gpu_names(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in values {
        let value = raw.trim();
        if value.is_empty() {
            continue;
        }
        let low = value.to_lowercase();
        let name = if low.contains("nvidia") {
            "NVIDIA".to_owned()
        } else if low.contains("amd") || low.contains("radeon") {
            "AMD".to_owned()
        } else if low.contains("intel") {
            "Intel".to_owned()
        } else {
            value.to_owned()
        };
        if !out.iter().any(|seen| seen.eq_ignore_ascii_case(&name)) {
            out.push(name);
        }
    }
    out
}

fn merge_gpu(row: &mut PortRow, extra: &[String]) {
    for name in gpu_names(extra.to_vec()) {
        if !row
            .gpu_labels
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(&name))
        {
            row.gpu_labels.push(name);
        }
    }
}

fn strings_field(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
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

fn num(value: &Value, key: &str) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn number_opt(value: &Value, key: &str) -> Option<f64> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}

fn val(value: &Value, key: &str) -> f64 {
    match value.get(key) {
        Some(Value::Bool(true)) => 1.0,
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn apply_gta_metrics(row: &mut PortRow, gta: &Value) {
    if !gta.is_object() {
        return;
    }
    let fps = num(gta, "fps");
    if fps > 0.0 {
        row.fps = fps;
    }
    let render = num(gta, "render");
    if render > 0.0 {
        row.render = render;
    }
    let story = num(gta, "story");
    if story > 0.0 {
        row.story = story;
    }
    let stability = num(gta, "stability");
    if stability > 0.0 {
        row.stability = stability;
    }
    let vram = num(gta, "vramGb");
    if vram > 0.0 {
        row.vram_gb = vram;
    }
    let ram = num(gta, "ramGb");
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
        let value = val(gta, key);
        if value > 0.0 {
            *slot = value;
        }
    }
}

fn fallback_portwatch(
    assets: Option<&AssetLayout>,
    claims: &IntelClaims,
    catalog: &Catalog,
) -> Vec<PortRow> {
    let Some(layout) = assets else {
        return Vec::new();
    };
    let path = layout.data_dir().join("portwatch-fallback.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(root) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let updated = root.get("updated").cloned().unwrap_or(Value::Null);
    let tracker = serde_json::json!({
        "updated": updated,
        "efforts": root.get("efforts").cloned().unwrap_or_else(|| Value::Array(Vec::new())),
    });
    let has_builds = root.get("builds").and_then(Value::as_object).is_some();
    let community = serde_json::json!({
        "updated": root.get("updated").cloned().unwrap_or(Value::Null),
        "builds": root.get("builds").cloned().unwrap_or_else(|| Value::Object(Default::default())),
    });
    let root_claims = root.get("claims").and_then(claims_from_value);
    let claims = root_claims.as_ref().unwrap_or(claims);
    // Older fallback snapshots carry only `efforts`; keep those rows instead of trimming them
    // against a race that is not there.
    parse_portwatch_inner(&tracker, &community, claims, catalog, has_builds)
}

fn read_board_ports(assets: Option<&AssetLayout>, catalog: &Catalog) -> Vec<PortRow> {
    let Some(layout) = assets else {
        return Vec::new();
    };
    let board_file = layout.root().join("board").join("ports.json");
    let Ok(raw) = fs::read_to_string(&board_file) else {
        return Vec::new();
    };
    let Ok(list) = serde_json::from_str::<Vec<Value>>(raw.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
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
    rows
}

fn row_for_installed(catalog: &Catalog, id: &str) -> PortRow {
    if let Some(runner) = catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
    {
        return row_from_runner(runner);
    }
    let Some(recipe) = catalog
        .recipes
        .iter()
        .find(|recipe| recipe.id.eq_ignore_ascii_case(id))
    else {
        return PortRow {
            id: id.to_owned(),
            name: id.to_owned(),
            ..Default::default()
        };
    };
    let display = recipe.display.trim();
    let build_watch = recipe
        .extra
        .get("buildWatch")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let name = if !display.is_empty() {
        display
    } else if !build_watch.is_empty() {
        build_watch
    } else {
        id
    };
    let repo = if !recipe.repo.trim().is_empty() {
        recipe.repo.trim()
    } else {
        recipe.homepage.trim()
    };
    PortRow {
        id: recipe.id.clone(),
        name: name.to_owned(),
        repo: repo.to_owned(),
        summary: recipe.notes.trim().to_owned(),
        platform: if recipe.linux_badge {
            "linux".to_owned()
        } else {
            String::new()
        },
        recipe: Some(recipe.clone()),
        ..Default::default()
    }
}

fn apply_repo_overrides(settings: &Settings, rows: &mut [PortRow]) {
    let Some(map) = settings.raw("repoOverrides").and_then(Value::as_object) else {
        return;
    };
    for row in rows {
        if let Some(chosen) = map
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(&row.id))
            .and_then(|(_, value)| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            row.repo = chosen.to_owned();
        }
    }
}

fn row_from_runner(runner: &Runner) -> PortRow {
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
        kind: RECIPE_NOTICE_KIND.to_owned(),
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

// ---------------------------------------------------------------- PortWatch parse

fn find_runner<'a>(catalog: &'a Catalog, id: &str) -> Option<&'a Runner> {
    catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id.trim()))
}

fn runner_platform(runner: &Runner) -> String {
    runner
        .extra
        .get("platform")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn catalog_repo_index(catalog: &Catalog) -> HashMap<String, String> {
    let mut index = HashMap::new();
    for runner in &catalog.runners {
        let id = runner.id.trim().to_lowercase();
        if id.is_empty() {
            continue;
        }
        for raw in [
            runner.recipe.repo.as_str(),
            runner.recipe.homepage.as_str(),
            runner.repo.as_str(),
        ] {
            for alias in repo_aliases(raw) {
                index.insert(alias, id.clone());
            }
        }
    }
    for recipe in &catalog.recipes {
        let id = recipe.id.trim().to_lowercase();
        if id.is_empty() {
            continue;
        }
        for raw in [recipe.repo.as_str(), recipe.homepage.as_str()] {
            for alias in repo_aliases(raw) {
                index.insert(alias, id.clone());
            }
        }
    }
    index
}

fn canonical_id(repo_index: &HashMap<String, String>, raw_id: &str, repo: &str) -> String {
    let key = repo_key(repo);
    if !key.is_empty()
        && let Some(id) = repo_index.get(&key)
    {
        return id.clone();
    }
    let low = raw_id.trim().to_lowercase();
    match low.as_str() {
        "larpcity" => "cnf".to_owned(),
        "larp-amd" => "cnf-amd".to_owned(),
        "gimmzy" => "gimzzy".to_owned(),
        _ => low,
    }
}

fn repo_for_existing(catalog: &Catalog, id: &str) -> String {
    if let Some(runner) = find_runner(catalog, id) {
        let repo = if !runner.recipe.repo.trim().is_empty() {
            runner.recipe.repo.trim()
        } else {
            runner.repo.trim()
        };
        if !repo.is_empty() {
            return repo.to_owned();
        }
    }
    if let Some(recipe) = catalog
        .recipes
        .iter()
        .find(|recipe| recipe.id.eq_ignore_ascii_case(id.trim()))
    {
        let repo = if !recipe.repo.trim().is_empty() {
            recipe.repo.trim()
        } else {
            recipe.homepage.trim()
        };
        if !repo.is_empty() {
            return repo.to_owned();
        }
    }
    String::new()
}

fn tracker_id(item: &Value) -> String {
    let id = text(item, "id");
    if !id.is_empty() {
        return id;
    }
    text(item, "name").to_lowercase().replace(' ', "-")
}

fn valid_tracker_efforts(tracker: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    let Some(list) = tracker.get("efforts").and_then(Value::as_array) else {
        return out;
    };
    for item in list {
        if !item.is_object() {
            continue;
        }
        let tier = text(item, "tier");
        if !tier.eq_ignore_ascii_case("tracked") && !tier.eq_ignore_ascii_case("watchlist") {
            continue;
        }
        let missing = item
            .get("stats")
            .filter(|stats| stats.is_object())
            .and_then(|stats| stats.get("missing"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let nuked = item.get("nuked").is_some_and(Value::is_object);
        let repo = text(item, "repo");
        if missing || nuked || repo.is_empty() {
            continue;
        }
        if !is_safe_id(&tracker_id(item)) {
            continue;
        }
        out.push(item);
    }
    out
}

fn tracker_index(tracker: &Value) -> (HashMap<String, &Value>, HashMap<String, &Value>) {
    let mut by_id = HashMap::new();
    let mut by_repo = HashMap::new();
    for item in valid_tracker_efforts(tracker) {
        by_id.insert(tracker_id(item).to_lowercase(), item);
        let key = repo_key(&text(item, "repo"));
        if !key.is_empty() {
            by_repo.insert(key, item);
        }
    }
    (by_id, by_repo)
}

fn tracker_effort(item: &Value) -> PortRow {
    let mut row = PortRow {
        id: text(item, "id"),
        name: text(item, "name"),
        repo: text(item, "repo"),
        approach: text(item, "approach"),
        summary: text(item, "summary"),
        gpu_labels: gpu_names(strings_field(item, "gpu")),
        ..Default::default()
    };
    if let Some(manual) = item.get("manualScore").and_then(Value::as_f64) {
        row.manual_score = Some(manual);
    }
    if let Some(gta) = item.get("gta") {
        apply_gta_metrics(&mut row, gta);
    }
    row
}

fn apply_tracker_meta(row: &mut PortRow, item: &Value, claims: &IntelClaims, metrics: bool) {
    let tid = text(item, "id").to_lowercase();
    let name = text(item, "name");
    if !name.is_empty() && row.name.is_empty() {
        row.name = name;
    }
    if row.summary.is_empty() {
        row.summary = text(item, "summary");
    }
    if row.approach.is_empty() {
        row.approach = text(item, "approach");
    }
    if row.manual_score.is_none()
        && let Some(manual) = item.get("manualScore").and_then(Value::as_f64)
    {
        row.manual_score = Some(manual);
    }
    if metrics && let Some(gta) = item.get("gta") {
        apply_gta_metrics(row, gta);
    }
    merge_gpu(row, &strings_field(item, "gpu"));
    if let Some(claimed) = claims.get(&tid) {
        merge_gpu(row, claimed);
    }
    if !text(item, "verified").is_empty() {
        row.verified = true;
    }
}

/// WPF PortWatchClient.Combine: the stronger listing wins its metrics; gaps fill from the duplicate.
fn combine_rows(old: &mut PortRow, fresh: &PortRow) {
    if fresh.percent > old.percent && fresh.fps > 0.0 {
        old.fps = fresh.fps;
        old.render = fresh.render;
        old.story = fresh.story;
        old.stability = fresh.stability;
        old.percent = fresh.percent;
        old.manual_score = fresh.manual_score;
        old.vram_gb = fresh.vram_gb;
        old.ram_gb = fresh.ram_gb;
        old.name = fresh.name.clone();
    }
    if old.repo.is_empty() && !fresh.repo.is_empty() {
        old.repo = fresh.repo.clone();
    }
    if old.summary.is_empty() {
        old.summary = fresh.summary.clone();
    }
    if old.approach.is_empty() {
        old.approach = fresh.approach.clone();
    }
    merge_gpu(old, &fresh.gpu_labels);
    old.verified = old.verified || fresh.verified;
    if old.platform.is_empty() && !fresh.platform.is_empty() {
        old.platform = fresh.platform.clone();
    }
}

#[derive(Default)]
struct WatchRows {
    rows: Vec<PortRow>,
    by_id: HashMap<String, usize>,
    by_repo: HashMap<String, usize>,
}

impl WatchRows {
    fn add(&mut self, row: PortRow) {
        if row.id.trim().is_empty() || !is_safe_id(&row.id) {
            return;
        }
        let key = repo_key(&row.repo);
        if !key.is_empty()
            && let Some(&index) = self.by_repo.get(&key)
        {
            combine_rows(&mut self.rows[index], &row);
            return;
        }
        let id = row.id.trim().to_lowercase();
        if let Some(&index) = self.by_id.get(&id) {
            combine_rows(&mut self.rows[index], &row);
            return;
        }
        let index = self.rows.len();
        self.by_id.insert(id, index);
        if !key.is_empty() {
            self.by_repo.insert(key, index);
        }
        self.rows.push(row);
    }

    fn position(&self, id: &str, repo: &str) -> Option<usize> {
        if let Some(index) = self.by_id.get(&id.trim().to_lowercase()) {
            return Some(*index);
        }
        let key = repo_key(repo);
        if key.is_empty() {
            None
        } else {
            self.by_repo.get(&key).copied()
        }
    }
}

fn has_number_field(value: &Value, key: &str) -> bool {
    number_opt(value, key).is_some()
}

fn mode_misses(mode: &Value, synthetic_gta: bool, gta: &Value) -> bool {
    let need = mode.get("need").filter(|value| value.is_object());
    for (part, fields) in [
        ("perf", &["fps"][..]),
        ("render", &["render"][..]),
        ("memory", &["vramGb", "ramGb"][..]),
    ] {
        let has = fields.iter().any(|field| {
            has_number_field(gta, field)
                || (synthetic_gta
                    && (*field == "fps" || *field == "render")
                    && has_number_field(mode, field))
        });
        let need_zero = need
            .and_then(|need| need.get(part))
            .and_then(Value::as_f64)
            .is_some_and(|value| value == 0.0);
        if !has && !need_zero {
            return true;
        }
    }
    false
}

/// The front-page race's first ten build ids (score, testers), mirroring app.js/lab-engine.js.
fn race_top_build_ids(community: &Value, tracker: &Value) -> Vec<String> {
    let Some(builds) = community.get("builds").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut nuked = HashSet::new();
    if let Some(list) = tracker.get("nukedBuilds").and_then(Value::as_array) {
        for item in list {
            if item.is_object() {
                let lab = text(item, "lab");
                if !lab.is_empty() {
                    nuked.insert(lab.to_lowercase());
                }
            }
        }
    }
    let null = Value::Null;
    let mut ranked: Vec<(f64, f64, String)> = Vec::new();
    for (key, build) in builds {
        if !build.is_object() {
            continue;
        }
        let bid = key.trim().to_lowercase();
        let status = text(build, "status");
        if !status.is_empty() && !status.eq_ignore_ascii_case("testing") {
            continue;
        }
        if nuked.contains(&bid) {
            continue;
        }
        let modes = build.get("modes").filter(|value| value.is_object());
        let m = modes
            .and_then(|modes| modes.get("on"))
            .filter(|value| value.is_object())
            .unwrap_or(&null);
        let rt_on = text(build, "rt").eq_ignore_ascii_case("on");
        let testers = if rt_on {
            number_opt(m, "testers").or_else(|| number_opt(build, "testers"))
        } else {
            number_opt(m, "testers")
        };
        let Some(testers) = testers else {
            continue;
        };
        if testers < 25.0 {
            continue;
        }
        let under_review = if m.is_object() {
            m.get("burst").and_then(Value::as_bool).unwrap_or(false)
        } else {
            rt_on && build.get("burst").and_then(Value::as_bool).unwrap_or(false)
        };
        if under_review {
            continue;
        }

        let mut playable = false;
        let mut synthetic_gta = false;
        let mut gta = &null;
        if m.is_object() && m.get("lab").is_some_and(Value::is_object) {
            let lab = m.get("lab").unwrap_or(&null);
            playable = lab
                .get("playable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if let Some(value) = m.get("gta").filter(|value| value.is_object()) {
                gta = value;
            }
        } else if rt_on && build.get("lab").is_some_and(Value::is_object) {
            let lab = build.get("lab").unwrap_or(&null);
            playable = lab
                .get("playable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if let Some(value) = build.get("gta").filter(|value| value.is_object()) {
                gta = value;
            }
        } else {
            synthetic_gta = true;
            if let Some(score) = number_opt(m, "score") {
                playable = score >= 30.0;
            }
        }
        if playable && mode_misses(m, synthetic_gta, gta) {
            continue;
        }

        let (score_view, testers_view) = if rt_on {
            let lab = build
                .get("lab")
                .filter(|value| value.is_object())
                .unwrap_or(&null);
            let Some(score) = number_opt(lab, "score") else {
                continue;
            };
            (score, testers)
        } else if m.is_object() && m.get("lab").is_some_and(Value::is_object) {
            let lab = m.get("lab").unwrap_or(&null);
            let Some(score) = number_opt(lab, "score") else {
                continue;
            };
            (score, number_opt(m, "testers").unwrap_or(0.0))
        } else {
            let Some(score) = number_opt(m, "score") else {
                continue;
            };
            (score, number_opt(m, "testers").unwrap_or(0.0))
        };
        ranked.push((score_view, testers_view, bid));
    }
    ranked.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    ranked.into_iter().take(10).map(|(_, _, id)| id).collect()
}

/// Merges PortWatch's tracker, community and claims JSON the way `PortWatchClient.Parse` does.
pub fn parse_portwatch(
    tracker: &Value,
    community: &Value,
    claims: &IntelClaims,
    catalog: &Catalog,
) -> Vec<PortRow> {
    parse_portwatch_inner(tracker, community, claims, catalog, true)
}

fn parse_portwatch_inner(
    tracker: &Value,
    community: &Value,
    claims: &IntelClaims,
    catalog: &Catalog,
    trim_to_race: bool,
) -> Vec<PortRow> {
    let repo_index = catalog_repo_index(catalog);
    let (tracker_by_id, tracker_by_repo) = tracker_index(tracker);
    let builds = community.get("builds").and_then(Value::as_object);
    let mut watch = WatchRows::default();

    if let Some(builds) = builds {
        for (key, build) in builds {
            if !build.is_object() {
                continue;
            }
            let status = text(build, "status");
            if !status.is_empty() && !status.eq_ignore_ascii_case("testing") {
                continue;
            }
            let bid = key.trim().to_lowercase();
            let mut repo = text(build, "repo");
            let canon = canonical_id(&repo_index, &bid, &repo);
            if repo.is_empty() {
                repo = repo_for_existing(catalog, &canon);
            }
            if repo.is_empty() || !is_safe_id(&canon) {
                continue;
            }
            let name = text(build, "name");
            let mut row = PortRow {
                id: canon.clone(),
                name: if name.is_empty() { canon.clone() } else { name },
                repo: repo.clone(),
                ..Default::default()
            };
            let mut gpus: Vec<String> = Vec::new();
            if let Some(vendors) = build.get("byVendor").and_then(Value::as_object) {
                gpus.extend(vendors.keys().cloned());
            }
            if let Some(claimed) = claims.get(&bid) {
                gpus.extend(claimed.iter().cloned());
            }
            row.gpu_labels = gpu_names(gpus);
            let fallback = tracker_by_id.get(&bid).copied().or_else(|| {
                let key = repo_key(&repo);
                if key.is_empty() {
                    None
                } else {
                    tracker_by_repo.get(&key).copied()
                }
            });
            if let Some(item) = fallback {
                apply_tracker_meta(&mut row, item, claims, true);
            }
            if let Some(gta) = build.get("gta").filter(|value| value.is_object()) {
                apply_gta_metrics(&mut row, gta);
            }
            if let Some(lab) = build.get("lab").filter(|value| value.is_object())
                && let Some(score) = lab.get("score").and_then(Value::as_f64)
            {
                row.manual_score = Some(score);
            }
            if row.platform.is_empty()
                && let Some(runner) = find_runner(catalog, &canon)
            {
                row.platform = runner_platform(runner);
            }
            row.percent = score::percent(&row);
            watch.add(row);
        }
    }

    for item in valid_tracker_efforts(tracker) {
        let raw_id = tracker_id(item);
        let repo = text(item, "repo");
        let canon = canonical_id(&repo_index, &raw_id, &repo);
        if canon.is_empty() || !is_safe_id(&canon) {
            continue;
        }
        if let Some(index) = watch.position(&canon, &repo) {
            apply_tracker_meta(&mut watch.rows[index], item, claims, false);
            continue;
        }
        let mut row = tracker_effort(item);
        row.id = canon;
        apply_tracker_meta(&mut row, item, claims, true);
        if row.platform.is_empty()
            && let Some(runner) = find_runner(catalog, &row.id)
        {
            row.platform = runner_platform(runner);
        }
        row.percent = score::percent(&row);
        watch.add(row);
    }

    // Keep VIctory xmem always present, even when PortWatch drops its tracker row.
    let xm_key = repo_key("lobomfz/VIctory-xmem");
    let xm_runner = find_runner(catalog, "victory-xmem");
    let mut xm_index = watch.by_id.get("victory-xmem").copied().or_else(|| {
        if xm_key.is_empty() {
            None
        } else {
            watch.by_repo.get(&xm_key).copied()
        }
    });
    if xm_index.is_none()
        && let Some(runner) = xm_runner
    {
        let ladder = if runner.fps > 0.0 { 1.0 } else { 0.0 };
        let platform = runner_platform(runner);
        let repo = if !runner.recipe.repo.trim().is_empty() {
            runner.recipe.repo.clone()
        } else {
            runner.repo.clone()
        };
        let approach = if runner.approach.trim().is_empty() {
            "Native Linux runtime".to_owned()
        } else {
            runner.approach.trim().to_owned()
        };
        let mut row = PortRow {
            id: "victory-xmem".to_owned(),
            name: if runner.name.trim().is_empty() {
                "VIctory xmem".to_owned()
            } else {
                runner.name.clone()
            },
            platform: if platform.is_empty() {
                "linux".to_owned()
            } else {
                platform
            },
            repo,
            gpu_labels: gpu_names(if runner.gpu.is_empty() {
                vec!["AMD".to_owned()]
            } else {
                runner.gpu.clone()
            }),
            verified: runner.verified,
            approach,
            summary: runner.notes.trim().to_owned(),
            fps: runner.fps,
            render: runner.render,
            story: runner.story,
            stability: runner.stability,
            loads: ladder,
            boots: ladder,
            menu: ladder,
            world: ladder,
            playable: ladder,
            ..Default::default()
        };
        row.percent = if runner.percent > 0.0 {
            runner.percent
        } else {
            score::percent(&row)
        };
        watch.add(row);
        xm_index = watch.by_id.get("victory-xmem").copied().or_else(|| {
            if xm_key.is_empty() {
                None
            } else {
                watch.by_repo.get(&xm_key).copied()
            }
        });
    }
    if let Some(index) = xm_index {
        let row = &mut watch.rows[index];
        if row.platform.is_empty() {
            row.platform = xm_runner
                .map(|runner| {
                    let platform = runner_platform(runner);
                    if platform.is_empty() {
                        "linux".to_owned()
                    } else {
                        platform
                    }
                })
                .unwrap_or_else(|| "linux".to_owned());
        }
        if let Some(runner) = xm_runner {
            let gpus = if runner.gpu.is_empty() {
                vec!["AMD".to_owned()]
            } else {
                runner.gpu.clone()
            };
            merge_gpu(row, &gpus);
            if row.fps <= 0.0 && runner.fps > 0.0 {
                row.fps = runner.fps;
                row.render = runner.render;
                row.story = runner.story;
                row.stability = runner.stability;
                row.loads = 1.0;
                row.boots = 1.0;
                row.menu = 1.0;
                row.world = 1.0;
                row.playable = 1.0;
                if row.percent <= 0.0 {
                    row.percent = if runner.percent > 0.0 {
                        runner.percent
                    } else {
                        score::percent(row)
                    };
                }
            }
        }
    }

    // Runner metadata is authoritative for GPU targets and measurements the live data lacks.
    for index in 0..watch.rows.len() {
        let id = watch.rows[index].id.clone();
        let Some(runner) = find_runner(catalog, &id) else {
            continue;
        };
        let platform = runner_platform(runner);
        let native_linux_target = platform.eq_ignore_ascii_case("linux") && !runner.gpu.is_empty();
        let row = &mut watch.rows[index];
        if native_linux_target {
            row.gpu_labels = gpu_names(runner.gpu.clone());
        } else {
            merge_gpu(row, &runner.gpu);
        }
        if row.repo.is_empty() {
            let recipe_repo = runner.recipe.repo.trim();
            row.repo = if !recipe_repo.is_empty() {
                recipe_repo.to_owned()
            } else {
                runner.repo.clone()
            };
        }
        if row.platform.is_empty() {
            row.platform = platform;
        }
        if row.summary.is_empty() {
            row.summary = runner.notes.trim().to_owned();
        }
        if row.fps <= 0.0 && runner.fps > 0.0 {
            row.fps = runner.fps;
            if row.render <= 0.0 {
                row.render = runner.render;
            }
            if row.story <= 0.0 {
                row.story = runner.story;
            }
            if row.stability <= 0.0 {
                row.stability = runner.stability;
            }
            if row.playable <= 0.0 {
                row.loads = 1.0;
                row.boots = 1.0;
                row.menu = 1.0;
                row.world = 1.0;
                row.playable = 1.0;
            }
            if row.percent <= 0.0 {
                row.percent = if runner.percent > 0.0 {
                    runner.percent
                } else {
                    score::percent(row)
                };
            }
        }
    }

    // Trim PortWatch to the front-page race's top ten, always keeping victory-xmem.
    let mut result: Vec<PortRow> = if trim_to_race {
        let mut top_ids: HashSet<String> = HashSet::new();
        for raw in race_top_build_ids(community, tracker) {
            let build_repo = builds
                .and_then(|builds| {
                    builds
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(&raw))
                        .map(|(_, value)| value)
                })
                .map(|build| text(build, "repo"))
                .unwrap_or_default();
            let canon = canonical_id(&repo_index, &raw, &build_repo);
            if !canon.is_empty() {
                top_ids.insert(canon.to_lowercase());
            }
        }
        watch
            .rows
            .into_iter()
            .filter(|row| {
                top_ids.contains(&row.id.to_lowercase())
                    || row.id.eq_ignore_ascii_case("victory-xmem")
            })
            .collect()
    } else {
        watch.rows
    };
    result.sort_by(|a, b| {
        b.percent
            .partial_cmp(&a.percent)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    result
}

fn state_installed(value: &Value) -> bool {
    matches!(
        get_text(value, "phase").to_ascii_lowercase().as_str(),
        "ready" | "running" | "stopped" | "installed"
    )
}

fn port_installed(workspace: &Path, id: &str) -> bool {
    let id = id.trim();
    if !is_safe_id(id) {
        return false;
    }
    let Ok(raw) = fs::read_to_string(workspace.join(id).join("state.json")) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return false;
    };
    state_installed(&value)
}

fn installed_port_ids(workspace: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(workspace) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|id| is_safe_id(id))
        .collect();
    ids.sort();
    ids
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
    row.installed = state_installed(&value);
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

    fn temp_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("vl-ports-{tag}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn repo_layout() -> (AssetLayout, Catalog) {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let layout = AssetLayout::from_root(repo);
        let catalog = load_catalog(&layout).unwrap();
        (layout, catalog)
    }

    #[test]
    fn gpu_labels_are_deduplicated_and_ordered() {
        assert_eq!(parse_gpu("NVIDIA/AMD/Intel"), ["NVIDIA", "AMD", "INTEL"]);
        assert_eq!(parse_gpu("AMD"), ["AMD"]);
        assert_eq!(parse_gpu("NATIVE LINUX"), ["NATIVE LINUX"]);
        assert!(parse_gpu("").is_empty());
    }

    #[test]
    fn canonical_ports_merge_runners_and_read_workspace_state() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("canon");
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
        assert!(snapshot.rows.iter().any(|row| row.id == "minixs"));
        let cnf = snapshot.find("cnf").unwrap();
        assert!(cnf.installed);
        assert_eq!(cnf.installed_ref, "v1.3.1");
        assert_eq!(cnf.runs, 4);
        assert_eq!(snapshot.installed_count(), 1);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn community_build_enriches_fit_and_progress() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("cc");
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("portwatch-tracker.json"), r#"{"efforts":[]}"#).unwrap();
        fs::write(
            cache.join("portwatch-community.json"),
            r#"{"builds":{"larp-more-better":{"name":"larp-more-better","repo":"larp-more-better/larp-more-better","status":"testing","rt":"on","testers":40,"lab":{"score":92.4,"playable":true},"byVendor":{"NVIDIA":{}},"gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"render":0.87,"fps":28.5,"vramGb":11,"ramGb":14},"modes":{"on":{"testers":40,"lab":{"score":92.4,"playable":true},"gta":{"loads":1,"boots":1,"menu":1,"world":1,"playable":1,"render":0.87,"fps":28.5,"vramGb":11,"ramGb":14}}}}}}"#,
        )
        .unwrap();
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

    #[test]
    fn notice_key_matches_port_store_sha256_prefix() {
        let key = notice_key("recipe", "Title", "Detail");
        assert_eq!(key, "6f6ab2f717ea016e");
        assert_eq!(key.len(), 16);
        assert!(
            key.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(key, notice_key("recipe", "Title", "Detail"));
        assert_ne!(key, notice_key("recipe", "Title", "Other"));
        assert_ne!(key, notice_key("other", "Title", "Detail"));
    }

    #[test]
    fn parse_intel_claims_keeps_fallback_and_reads_the_js_table() {
        let js = "var LAB_GPU_CLAIMS = {\n  'new-port': ['Intel', 'AMD'],\n  another: [\"NVIDIA\"],\n};\n";
        let claims = parse_intel_claims(js);
        assert_eq!(claims.get("new-port").unwrap(), &["Intel", "AMD"]);
        assert_eq!(claims.get("another").unwrap(), &["NVIDIA"]);
        assert_eq!(claims.get("victory-intel").unwrap(), &["Intel"]);
    }

    #[test]
    fn live_tracker_and_community_merge_catalogue_rows_and_fields() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("live");
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("portwatch-tracker.json"),
            serde_json::json!({
                "efforts": [
                    {
                        "id": "larpcity",
                        "name": "Larpcity",
                        "repo": "larpcity/larp",
                        "tier": "tracked",
                        "approach": "Compatibility layer",
                        "summary": "Live tracker summary.",
                        "verified": "portwatch",
                        "gpu": ["NVIDIA"],
                        "gta": {"loads": 1, "boots": 1, "menu": 1, "world": 1, "playable": 1, "fps": 28.5, "render": 0.87, "story": 0.5, "stability": 0.9, "vramGb": 11.0, "ramGb": 14.0}
                    },
                    {"id": "nuked-one", "name": "Nuked", "repo": "x/nuked", "tier": "tracked", "nuked": {"at": "2026-12-01"}}
                ]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            cache.join("portwatch-community.json"),
            serde_json::json!({
                "builds": {
                    "larpcity": {
                        "name": "Larpcity",
                        "repo": "larpcity/larp",
                        "status": "testing",
                        "rt": "on",
                        "lab": {"score": 95.0, "playable": true},
                        "gta": {"fps": 31.0, "render": 0.92, "story": 0.6, "stability": 0.95, "loads": 1, "boots": 1, "menu": 1, "world": 1, "playable": 1, "vramGb": 12.5, "ramGb": 15.0},
                        "testers": 40,
                        "byVendor": {"NVIDIA": {"reports": 20}, "AMD": {"reports": 5}},
                        "modes": {"on": {"testers": 40, "gta": {"fps": 31.0, "render": 0.92, "vramGb": 12.5, "ramGb": 15.0}, "lab": {"score": 95.0, "playable": true}}}
                    },
                    "ghost-build": {
                        "name": "Kelvaroq",
                        "repo": "larpcity/larp",
                        "status": "testing",
                        "lab": {"score": 60.0, "playable": false},
                        "testers": 30,
                        "modes": {"on": {"testers": 30}}
                    }
                }
            })
            .to_string(),
        )
        .unwrap();

        let snapshot = PortsSnapshot::load(&temp, &Settings::empty(), &catalog, Some(&layout));
        let cnf = snapshot.find("cnf").unwrap();
        assert_eq!(cnf.percent, 95.0);
        assert_eq!(cnf.fps, 31.0);
        assert_eq!(cnf.render, 0.92);
        assert_eq!(cnf.vram_gb, 12.5);
        assert_eq!(cnf.ram_gb, 15.0);
        assert_eq!(cnf.approach, "Compatibility layer");
        assert_eq!(cnf.summary, "Live tracker summary.");
        assert!(cnf.verified);
        assert!(cnf.gpu_labels.iter().any(|gpu| gpu == "AMD"));
        assert!(snapshot.find("nuked-one").is_none());
        // ghost-build points at the same repository as larpcity, so Combine keeps it out of the list.
        assert!(snapshot.find("ghost-build").is_none());
        assert_eq!(
            snapshot
                .rows
                .iter()
                .filter(|row| row.id.eq_ignore_ascii_case("cnf"))
                .count(),
            1
        );
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn parse_portwatch_trims_to_race_top_ten_and_keeps_xmem() {
        let (_layout, catalog) = repo_layout();
        let mut builds = serde_json::Map::new();
        for index in 0..12 {
            builds.insert(
                format!("b{index}"),
                serde_json::json!({
                    "name": format!("B{index}"),
                    "repo": format!("o/b{index}"),
                    "status": "testing",
                    "rt": "on",
                    "testers": 30,
                    "lab": {"score": 90 - index},
                    "modes": {"on": {"testers": 30, "lab": {"score": 90 - index, "playable": false}}}
                }),
            );
        }
        let community = serde_json::json!({"builds": builds});
        let tracker = serde_json::json!({"efforts": []});
        let parsed = parse_portwatch(&tracker, &community, &default_intel_claims(), &catalog);
        assert_eq!(parsed.len(), 11);
        assert!(parsed.iter().any(|row| row.id == "victory-xmem"));
        assert!(parsed.iter().any(|row| row.id == "b0"));
        assert!(parsed.iter().any(|row| row.id == "b9"));
        assert!(!parsed.iter().any(|row| row.id == "b10"));
        assert!(!parsed.iter().any(|row| row.id == "b11"));
        let xm = parsed.iter().find(|row| row.id == "victory-xmem").unwrap();
        assert!(!xm.gpu_labels.is_empty());
    }

    #[test]
    fn dismissed_recipe_notice_is_hidden_from_the_snapshot() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("dismiss");
        let settings = Settings::empty();
        let initial = PortsSnapshot::load(&temp, &settings, &catalog, Some(&layout));
        let cnf = initial.find("cnf").unwrap();
        let notice = cnf.notice.clone().expect("cnf recipe carries a notice");
        assert_eq!(notice.kind, RECIPE_NOTICE_KIND);
        let key = notice_key(&notice.kind, &notice.title, &notice.text);
        let settings =
            Settings::parse(&format!(r#"{{"dismissedNotices":{{"cnf":["{key}"]}}}}"#)).unwrap();
        let snapshot = PortsSnapshot::load(&temp, &settings, &catalog, Some(&layout));
        assert!(snapshot.find("cnf").unwrap().notice.is_none());
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn live_top_ten_parse_rows_are_the_primary_catalogue() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("topten");
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("portwatch-tracker.json"), r#"{"efforts":[]}"#).unwrap();
        let mut builds = serde_json::Map::new();
        for index in 0..12 {
            builds.insert(
                format!("b{index}"),
                serde_json::json!({
                    "name": format!("B{index}"),
                    "repo": format!("o/b{index}"),
                    "status": "testing",
                    "rt": "on",
                    "testers": 30,
                    "lab": {"score": 90 - index},
                    "modes": {"on": {"testers": 30, "lab": {"score": 90 - index, "playable": false}}}
                }),
            );
        }
        fs::write(
            cache.join("portwatch-community.json"),
            serde_json::json!({"builds": builds}).to_string(),
        )
        .unwrap();

        let snapshot = PortsSnapshot::load(&temp, &Settings::empty(), &catalog, Some(&layout));
        for index in 0..10 {
            assert!(
                snapshot.find(&format!("b{index}")).is_some(),
                "top-10 live row b{index} is present"
            );
        }
        assert!(snapshot.find("b10").is_none());
        assert!(snapshot.find("b11").is_none());
        assert!(snapshot.find("victory-xmem").is_some());
        // Legacy board/ports.json rows are hidden by default even alongside live rows.
        assert!(snapshot.find("vesper").is_none());
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn legacy_board_ports_are_hidden_by_default_and_shown_when_enabled_or_installed() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("legacy");
        let default = PortsSnapshot::load(&temp, &Settings::empty(), &catalog, Some(&layout));
        assert!(default.find("vesper").is_none());
        assert!(default.find("jaxe").is_none());

        let enabled = Settings::parse(r#"{"legacyPortsEnabled":true}"#).unwrap();
        let shown = PortsSnapshot::load(&temp, &enabled, &catalog, Some(&layout));
        assert!(shown.find("vesper").is_some());
        assert!(shown.find("jaxe").is_some());

        let hidden =
            Settings::parse(r#"{"legacyPortsEnabled":true,"hideBuildwatchPorts":true}"#).unwrap();
        let filtered = PortsSnapshot::load(&temp, &hidden, &catalog, Some(&layout));
        assert!(filtered.find("vesper").is_none());

        let workspace = temp.join("ports");
        fs::create_dir_all(workspace.join("vesper")).unwrap();
        fs::write(
            workspace.join("vesper").join("state.json"),
            r#"{"phase":"Ready"}"#,
        )
        .unwrap();
        let installed = PortsSnapshot::load(&temp, &hidden, &catalog, Some(&layout));
        let vesper = installed
            .find("vesper")
            .expect("installed legacy port stays");
        assert!(vesper.installed);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn port_folders_on_disk_stay_listed_even_without_ready_state() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("portfolders");
        let workspace = temp.join("ports");
        fs::create_dir_all(workspace.join("whiplash-amd")).unwrap();
        let hidden =
            Settings::parse(r#"{"legacyPortsEnabled":false,"hideBuildwatchPorts":true}"#).unwrap();
        let snapshot = PortsSnapshot::load(&temp, &hidden, &catalog, Some(&layout));
        assert!(snapshot.find("whiplash-amd").is_some());
        let _ = fs::remove_dir_all(temp);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn workspace_path_keeps_the_drive_root_separator() {
        let settings = Settings::parse(r#"{"gameFolder":"J:\\GTAVI\\game"}"#).unwrap();
        let path = workspace_path(Path::new(r"C:\local"), &settings);
        assert_eq!(path, PathBuf::from(r"J:\ViceLauncher\ports"));
    }
}
