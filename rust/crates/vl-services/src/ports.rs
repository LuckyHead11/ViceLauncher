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

#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Groundwork {
    pub loader: f64,
    pub shaders: f64,
    pub graphics: f64,
    pub proven: f64,
}

/// What PortWatch counted and its testers reported, beyond the figures every port has.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Watch {
    pub testers: i64,
    pub reports: i64,
    /// Reports that came with a picture or a log.
    pub proven: i64,
    /// Share of the reports in which it worked, 0..1.
    pub works: Option<f64>,
    pub crashes_per_hour: Option<f64>,
    /// Frame rate on PortWatch's reference PC, lowest and highest.
    pub fps_range: Option<(f64, f64)>,
    /// Graphics card maker or system, its frame rate and how many reports that is from.
    pub speeds: Vec<(String, f64, i64)>,
    /// Part of the picture, such as `water`, and how right it looks, 0..1.
    pub features: Vec<(String, f64)>,
    pub stars: i64,
    pub forks: i64,
    pub pushed_at: String,
    /// `portwatch` when PortWatch saw it run itself.
    pub verification: String,
    pub proven_on: String,
}

impl Watch {
    fn read_build(&mut self, build: &Value) {
        let count = |key: &str| val(build, key) as i64;
        self.testers = count("testers");
        self.reports = count("reports");
        self.proven = count("withEvidence");
        self.works = number_opt(build, "worksShare");
        self.crashes_per_hour = number_opt(build, "crashesPerHour");
        self.fps_range = build
            .get("refFpsRange")
            .and_then(|range| Some((range.get(0)?.as_f64()?, range.get(1)?.as_f64()?)));
        let object = |key: &str| build.get(key).and_then(Value::as_object);
        self.speeds = ["byVendor", "byOs"]
            .iter()
            .filter_map(|key| object(key))
            .flatten()
            .map(|(name, at)| (name.clone(), val(at, "fps"), val(at, "reports") as i64))
            .filter(|(_, fps, reports)| *fps > 0.0 && *reports > 0)
            .collect();
        self.features = object("features")
            .into_iter()
            .flatten()
            .filter_map(|(name, share)| Some((name.clone(), share.as_f64()?)))
            .collect();
    }

    fn read_project(&mut self, item: &Value) {
        if let Some(stats) = item.get("stats") {
            self.stars = val(stats, "stars") as i64;
            self.forks = val(stats, "forks") as i64;
            self.pushed_at = text(stats, "pushedAt");
        }
        self.verification = text(item, "verification");
        self.proven_on = text(item, "provenOn");
    }
}

/// Saved as it stands while PortWatch lists it, so it can be shown after it left.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PortRow {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub approach: String,
    pub summary: String,
    /// PortWatch "highlights" (or Build Watch "pros"): the pros list in About this build.
    pub highlights: Vec<String>,
    /// PortWatch "blockers" (or Build Watch "cons"): the cons list in About this build.
    pub blockers: Vec<String>,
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
    pub groundwork: Option<Groundwork>,
    pub manual_score: Option<f64>,
    pub watch: Watch,
    pub vram_gb: f64,
    pub ram_gb: f64,
    pub platform: String,
    /// A port with its own Linux build beside its Windows one: shows the NATIVE LINUX
    /// badge and takes the Linux fit floor, but is still installed from here on Windows.
    pub linux_badge: bool,
    pub verified: bool,
    /// PortWatch community reports show Linux runs (`byOs.Linux`).
    pub linux_good: bool,
    /// Fit floor on Linux for a native Linux port; 0 uses the platform default.
    pub linux_fit: i32,
    pub installed: bool,
    pub installed_ref: String,
    pub phase: String,
    pub installed_at: Option<String>,
    pub runs: i64,
    pub playtime_seconds: f64,
    /// Story progress of its saves, such as "37.9%", and the newest save's title.
    pub save_story: Option<(String, f64, String)>,
    pub last_run_utc: Option<String>,
    pub shaders_prepared: bool,
    /// Whether it plays its Native version. `None` for a port that has only one.
    pub native: Option<bool>,
    /// Why the last install could not be checked for viruses.
    pub scan_note: String,
    /// When the virus check last found this build clean.
    pub scanned_at: Option<String>,
    #[serde(skip)]
    pub recipe: Option<Recipe>,
    #[serde(skip)]
    pub notice: Option<Notice>,
    /// Days until it leaves this list, for a port PortWatch dropped in the last week.
    #[serde(skip)]
    pub leaves_in: Option<i64>,
    /// PortWatch took it down, and it is only here because the player asked for those ports.
    #[serde(skip)]
    pub taken_down: bool,
    /// The version an update replaced, kept to go back to.
    #[serde(skip)]
    pub previous: Option<String>,
}

impl PortRow {
    pub fn fit(&self) -> f32 {
        self.score.unwrap_or(0) as f32
    }

    pub fn has_build(&self) -> bool {
        self.fps > 0.0 || self.playable >= 1.0
    }

    /// It has no build for Windows.
    pub fn linux_only(&self) -> bool {
        self.platform.eq_ignore_ascii_case("linux")
    }

    /// It has a build for Macs and nothing else.
    pub fn mac_only(&self) -> bool {
        ["macos", "mac"]
            .iter()
            .any(|name| self.platform.eq_ignore_ascii_case(name))
    }

    /// The systems this port is made for, when a Mac is not one of them.
    pub fn not_for_mac(&self) -> Option<&'static str> {
        if self.mac_only() {
            None
        } else if self.linux_only() {
            Some("Linux only")
        } else if self.linux_good || self.linux_badge {
            Some("Windows and Linux only")
        } else {
            Some("Windows only")
        }
    }

    /// It has a build made for Linux, maybe next to one for Windows.
    pub fn is_native_linux(&self) -> bool {
        self.linux_only()
            || self.linux_badge
            || self
                .recipe
                .as_ref()
                .is_some_and(|recipe| recipe.linux_badge)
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
            highlights: Vec::new(),
            blockers: Vec::new(),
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
            groundwork: None,
            manual_score: None,
            watch: Watch::default(),
            vram_gb: 0.0,
            ram_gb: 0.0,
            platform: String::new(),
            linux_badge: false,
            verified: false,
            linux_good: false,
            linux_fit: 0,
            installed: false,
            installed_ref: String::new(),
            scan_note: String::new(),
            phase: String::new(),
            installed_at: None,
            runs: 0,
            playtime_seconds: 0.0,
            save_story: None,
            last_run_utc: None,
            shaders_prepared: false,
            native: None,
            scanned_at: None,
            recipe: None,
            notice: None,
            leaves_in: None,
            taken_down: false,
            previous: None,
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
    /// Lowercase ids that are only listed because they are installed (not on PortWatch).
    pub installed_only: HashSet<String>,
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

        // The list is exactly the PortWatch front-page list (top ten builds, with runners/
        // recipes only enriching rows that PortWatch already lists), falling back to the shipped
        // snapshot when the live cache is unavailable.
        let mut rows = match (&cache.tracker, &cache.community) {
            (Some(tracker), Some(community)) => {
                parse_portwatch(tracker, community, &claims, catalog)
            }
            _ => Vec::new(),
        };
        let live = !rows.is_empty();
        if !live {
            rows = fallback_portwatch(assets, &claims, catalog);
        }
        let installed = installed_port_ids(&workspace);
        let all_removed = settings.boolean(REMOVED_PORTS, false);
        let mut gone = gone_ports(local_root, &rows, live, |id| {
            all_removed
                || is_kept(settings, id)
                || installed.iter().any(|known| known.eq_ignore_ascii_case(id))
        });
        let mut removed = match (&cache.tracker, &cache.community) {
            (Some(tracker), Some(community)) => removed_ports(tracker, community, &claims, catalog),
            _ => Vec::new(),
        };
        if catalog
            .runners
            .iter()
            .any(|runner| runner.id == BACK_FOR_A_WEEK)
            && !rows.iter().any(|row| row.id == BACK_FOR_A_WEEK)
            && let Some(days) = back_for(local_root, crate::store::now_unix())
        {
            match gone.iter_mut().find(|row| row.id == BACK_FOR_A_WEEK) {
                Some(row) => row.leaves_in = row.leaves_in.max(Some(days)),
                None => {
                    let known = removed.iter().find(|row| row.id == BACK_FOR_A_WEEK);
                    gone.push(PortRow {
                        leaves_in: Some(days),
                        ..known
                            .cloned()
                            .unwrap_or_else(|| row_for_installed(catalog, BACK_FOR_A_WEEK))
                    });
                }
            }
        }

        // Installed ports, the player's own runners and the ones we ship as `listed` are shown even
        // when PortWatch does not list them.
        let mut installed_only: HashSet<String> = HashSet::new();
        for mut row in gone {
            // PortWatch can still measure a port it no longer lists.
            if let (Some(tracker), Some(community)) = (&cache.tracker, &cache.community)
                && let Some(mut found) =
                    parse_portwatch_inner(tracker, community, &claims, catalog, false)
                        .into_iter()
                        .find(|found| found.id.eq_ignore_ascii_case(&row.id) && found.has_build())
            {
                found.leaves_in = row.leaves_in;
                row = found;
            }
            // Its week is over, and only the setting still lists it.
            row.taken_down = all_removed && row.leaves_in.is_none() && !is_kept(settings, &row.id);
            installed_only.insert(row.id.trim().to_lowercase());
            rows.push(row);
        }
        let own = crate::catalog::user_runners(local_root);
        // Kept before it was ever seen on PortWatch: only a port we know has something to show.
        let kept = kept_ports(settings).into_iter().filter(|id| {
            let same = |known: &str| known.eq_ignore_ascii_case(id);
            catalog.runners.iter().any(|runner| same(&runner.id))
                || catalog.recipes.iter().any(|recipe| same(&recipe.id))
        });
        for id in installed
            .into_iter()
            .chain(kept)
            .chain(own.into_iter().map(|runner| runner.id))
            .chain(
                catalog
                    .runners
                    .iter()
                    .filter(|runner| always_listed(&runner.recipe))
                    .map(|runner| runner.id.clone()),
            )
        {
            let key = id.trim().to_lowercase();
            if key.is_empty() || rows.iter().any(|row| row.id.eq_ignore_ascii_case(&id)) {
                continue;
            }
            installed_only.insert(key);
            let mut row = row_for_installed(catalog, &id);
            // PortWatch can have results for it without listing it among its best ten.
            if !row.has_build()
                && let (Some(tracker), Some(community)) = (&cache.tracker, &cache.community)
                && let Some(found) =
                    parse_portwatch_inner(tracker, community, &claims, catalog, false)
                        .into_iter()
                        .find(|found| found.id.eq_ignore_ascii_case(&id))
            {
                row = found;
            } else if let Some(at) = removed.iter().position(|old| old.id == row.id) {
                // The last results before PortWatch took it down.
                row = removed.swap_remove(at);
            }
            rows.push(row);
        }
        if all_removed {
            for mut row in removed {
                if !rows
                    .iter()
                    .any(|known| known.id.eq_ignore_ascii_case(&row.id))
                {
                    row.taken_down = true;
                    installed_only.insert(row.id.trim().to_lowercase());
                    rows.push(row);
                }
            }
        }

        for row in &mut rows {
            let runner = catalog
                .runners
                .iter()
                .find(|runner| runner.id.eq_ignore_ascii_case(&row.id));
            let recipe = runner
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
                    row.summary = runner
                        .map(|runner| runner.notes.trim().to_owned())
                        .unwrap_or_default();
                }
                if recipe.linux_badge {
                    row.linux_badge = true;
                }
                let runner_fit = runner
                    .and_then(|runner| runner.extra.get("linuxFit"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                row.linux_fit = if runner_fit > 0 {
                    runner_fit as i32
                } else {
                    recipe.linux_fit as i32
                };
                row.notice = notice_from_recipe(recipe)
                    .filter(|notice| !notice_dismissed(settings, &row.id, notice));
                // Whatever PortWatch tested it on, it is a Mac app.
                if crate::mac::is_mac_port(recipe) {
                    row.platform = "macos".to_owned();
                    row.gpu_labels = vec!["Apple".to_owned()];
                }
                row.recipe = Some(recipe.clone());
            }
        }

        apply_buildwatch_lists(assets, &mut rows);
        apply_repo_overrides(settings, &mut rows);
        let repo_about = crate::repo_info::about_map(local_root);
        if !repo_about.is_empty() {
            for row in &mut rows {
                let summary = row.summary.trim();
                let recipe_notes = row
                    .recipe
                    .as_ref()
                    .map(|recipe| recipe.notes.trim())
                    .unwrap_or("");
                let has_about = (!summary.is_empty() && !is_placeholder_notes(summary))
                    || (!recipe_notes.is_empty() && !is_placeholder_notes(recipe_notes));
                if !has_about {
                    let key = repo_key(&row.repo);
                    if let Some(about) = repo_about.get(&key)
                        && !about.trim().is_empty()
                    {
                        row.summary = about.trim().to_owned();
                    }
                }
            }
        }

        for row in &mut rows {
            if row.percent <= 0.0 {
                row.percent = score::percent(row);
            }
        }

        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let today = utc_date_label(now_secs);
        let yesterday = utc_date_label(now_secs - 86400);
        let trend_store = record_trend(local_root, &rows, &today);
        let rig = score::detect_rig(settings.string("gpuAdapter"));
        crate::own_ports::read_versions(local_root, settings);
        for row in &mut rows {
            row.trend = trend_for(&trend_store, &yesterday, &row.id, row.percent);
            let mut fit = score::fit(row, &rig);
            if cfg!(target_os = "linux")
                && let Some(floor) = score::native_linux_fit(row, &rig)
            {
                fit = fit.max(floor);
            }
            row.score = Some(fit);
            row.graphics = (row.render * 100.0).round() as i32;
            apply_state(row, &workspace);
            row.native = row.recipe.as_ref().and_then(|recipe| {
                crate::install::plays_native(local_root, settings, &row.id, recipe)
            });
            if row.installed {
                let saves = crate::saves_ops::save_dir(local_root, settings, catalog, &row.id);
                let story = crate::save_progress::story(&saves);
                row.save_story = story
                    .progress_text()
                    .map(|text| (text, story.progress, story.title));
            }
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

        Self {
            rows,
            workspace,
            game_folder: settings.game_folder().map(str::to_owned),
            rig,
            error: None,
            installed_only,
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

/// The setting with the ids of the ports that stay in the list for good.
pub const KEPT_PORTS: &str = "keptPorts";
/// How long a port that left PortWatch's list is still shown.
const GONE_DAYS: i64 = 7;
/// The setting that lists every port PortWatch took down.
pub const REMOVED_PORTS: &str = "showRemovedPorts";
/// Tequila left PortWatch before most copies of the launcher kept removed ports for a week, so
/// each one shows it for a week from the first start of a version that knows this.
const BACK_FOR_A_WEEK: &str = "recompdev-tequila";

/// The days [`BACK_FOR_A_WEEK`] still has on this PC. `None` once its week is over.
fn back_for(local_root: &Path, now: i64) -> Option<i64> {
    let file = local_root.join("portwatch-back.json");
    let since = crate::store::read_json(&file).and_then(|value| value[BACK_FOR_A_WEEK].as_i64());
    if since.is_none() {
        let raw = serde_json::json!({ BACK_FOR_A_WEEK: now }).to_string();
        let _ = crate::store::atomic_write(&file, raw.as_bytes());
    }
    let days = (now - since.unwrap_or(now)).max(0) / 86_400;
    (days < GONE_DAYS).then_some(GONE_DAYS - days)
}

/// Every port PortWatch retired or saw taken down, with its last results. Copies it warns about
/// as malware stay out.
fn removed_ports(
    tracker: &Value,
    community: &Value,
    claims: &IntelClaims,
    catalog: &Catalog,
) -> Vec<PortRow> {
    let list = |value: &Value, key: &str| -> Vec<Value> {
        value[key].as_array().cloned().unwrap_or_default()
    };
    let flagged: HashSet<String> = list(tracker, "flagged")
        .iter()
        .flat_map(|entry| list(entry, "members"))
        .filter_map(|repo| Some(repo_key(repo.as_str()?)))
        .collect();
    let repo_index = catalog_repo_index(catalog);
    let mut builds = serde_json::Map::new();
    let mut ids = HashSet::new();
    for (key, build) in community["builds"].as_object().into_iter().flatten() {
        if text(build, "status").eq_ignore_ascii_case("retired") {
            ids.insert(canonical_id(&repo_index, key, &text(build, "repo")));
            let mut build = build.clone();
            build["status"] = Value::Null;
            builds.insert(key.clone(), build);
        }
    }
    let builds = serde_json::json!({ "builds": builds });
    let mut rows = parse_portwatch_inner(tracker, &builds, claims, catalog, false);
    rows.retain(|row| ids.contains(&row.id));
    for item in list(tracker, "efforts") {
        let id = canonical_id(&repo_index, &tracker_id(&item), &text(&item, "repo"));
        if !item["nuked"].is_object() || !is_safe_id(&id) || rows.iter().any(|row| row.id == id) {
            continue;
        }
        let mut row = tracker_effort(&item);
        row.id = id;
        apply_tracker_meta(&mut row, &item, claims, true);
        row.percent = score::percent(&row);
        rows.push(row);
    }
    rows.retain(|row| !flagged.contains(&repo_key(&row.repo)));
    rows
}

pub fn kept_ports(settings: &Settings) -> Vec<String> {
    settings
        .raw(KEPT_PORTS)
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(|id| Some(id.as_str()?.to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn is_kept(settings: &Settings, id: &str) -> bool {
    kept_ports(settings)
        .iter()
        .any(|kept| kept.eq_ignore_ascii_case(id.trim()))
}

/// The ports that left PortWatch's list and still have a place in ours. `live` says that `rows`
/// come from PortWatch itself, not from the list we ship.
fn gone_ports(
    local_root: &Path,
    rows: &[PortRow],
    live: bool,
    stays: impl Fn(&str) -> bool,
) -> Vec<PortRow> {
    let file = local_root.join("portwatch-seen.json");
    let before = crate::store::read_json(&file)
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    let mut seen = before.clone();
    let gone = remember_listed(&mut seen, rows, live, crate::store::now_unix(), stays);
    if live
        && seen != before
        && let Ok(raw) = serde_json::to_vec(&seen)
    {
        let _ = crate::store::atomic_write(&file, &raw);
    }
    gone
}

fn remember_listed(
    seen: &mut serde_json::Map<String, Value>,
    rows: &[PortRow],
    live: bool,
    now: i64,
    stays: impl Fn(&str) -> bool,
) -> Vec<PortRow> {
    if live {
        for row in rows {
            seen.insert(
                row.id.trim().to_lowercase(),
                serde_json::json!({ "row": row }),
            );
        }
    }
    let mut gone = Vec::new();
    seen.retain(|id, entry| {
        if rows
            .iter()
            .any(|row| row.id.trim().eq_ignore_ascii_case(id))
        {
            return true;
        }
        if live && entry.get("gone").is_none() {
            entry["gone"] = now.into();
        }
        let Some(since) = entry.get("gone").and_then(Value::as_i64) else {
            return true;
        };
        let days = (now - since).max(0) / 86_400;
        if days >= GONE_DAYS && !stays(id) {
            return false;
        }
        if let Ok(mut row) = serde_json::from_value::<PortRow>(entry["row"].clone()) {
            row.leaves_in = (days < GONE_DAYS).then_some(GONE_DAYS - days);
            gone.push(row);
        }
        true
    });
    gone
}

/// The file that starts this launcher.
pub(crate) fn launcher_file() -> Result<PathBuf, String> {
    // Packaged AppImages run from a read-only mount; the $APPIMAGE path is the real file.
    std::env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| "ViceLauncher could not find its own executable.".to_owned())
}

/// Puts "Play <name>" on the desktop; it starts the port through this launcher.
pub fn create_shortcut(port_id: &str, name: &str) -> Result<PathBuf, String> {
    let launcher = launcher_file()?;
    let work_dir = launcher.parent().unwrap_or(Path::new("."));
    let name = Some(name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(port_id);
    vl_platform::create_desktop_shortcut(
        &format!("Play {name}"),
        &launcher,
        &format!("--run \"{port_id}\""),
        work_dir,
    )
}

pub fn workspace_path(local_root: &Path, settings: &Settings) -> PathBuf {
    if let Some(root) = settings.workspace_root() {
        return PathBuf::from(root);
    }
    // The build tools of some Mac ports stop at the space in "Application Support".
    #[cfg(target_os = "macos")]
    if local_root == vl_platform::app_local_root()
        && let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty())
    {
        return PathBuf::from(home).join("ViceLauncher").join("ports");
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

/// Keeps today's PortWatch progress on disk so tomorrow can say whether a port moved.
/// The file is shared with the other clients and keeps the same per-day shape.
fn record_trend(local_root: &Path, rows: &[PortRow], today: &str) -> Value {
    let mut store = read_trend(local_root);
    if !store.is_object() {
        store = Value::Object(serde_json::Map::new());
    }
    if let Some(days) = store.as_object_mut() {
        let today_entry = days
            .entry(today.to_owned())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !today_entry.is_object() {
            *today_entry = Value::Object(serde_json::Map::new());
        }
        if let Some(today_map) = today_entry.as_object_mut() {
            for row in rows {
                let id = row.id.trim();
                if id.is_empty() {
                    continue;
                }
                let entry = today_map
                    .entry(id.to_owned())
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if !entry.is_object() {
                    *entry = Value::Object(serde_json::Map::new());
                }
                if let Some(fields) = entry.as_object_mut() {
                    let score = serde_json::Number::from_f64(row.percent)
                        .map(Value::Number)
                        .unwrap_or(Value::from(0));
                    fields.insert("score".to_owned(), score);
                }
            }
        }
        let mut older: Vec<String> = days
            .keys()
            .filter(|key| key.as_str() < today)
            .cloned()
            .collect();
        older.sort_by(|a, b| b.cmp(a));
        for key in older.into_iter().skip(14) {
            days.remove(&key);
        }
    }
    let path = local_root.join("cache").join("trend.json");
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(raw) = serde_json::to_string(&store) {
        let _ = fs::write(path, raw);
    }
    store
}

fn trend_for(store: &Value, yesterday: &str, id: &str, percent: f64) -> i32 {
    if percent <= 0.0 {
        return 0;
    }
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

/// The generic recipe note generated for ports whose README had no summary.
pub fn is_placeholder_notes(text: &str) -> bool {
    text.trim()
        .starts_with("PortWatch port. Recipe assembled from the project README")
}

/// PortWatchClient.RepoKey: canonical owner/name across GitHub, Gitea mirrors and rad: URLs.
pub(crate) fn repo_key(raw: &str) -> String {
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
            "INTEL".to_owned()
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
    strings(value.get(key))
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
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

fn parse_groundwork(item: &Value) -> Option<Groundwork> {
    let gw = item.get("groundwork")?;
    if !gw.is_object() {
        return None;
    }
    Some(Groundwork {
        loader: num(gw, "loader"),
        shaders: num(gw, "shaders"),
        graphics: num(gw, "graphics"),
        proven: num(gw, "proven"),
    })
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
        .get("buildwatch")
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
        platform: String::new(),
        linux_badge: recipe.linux_badge,
        linux_fit: recipe.linux_fit as i32,
        recipe: Some(recipe.clone()),
        ..Default::default()
    }
}

/// Whether we list this port ourselves, whatever PortWatch says.
pub fn always_listed(recipe: &Recipe) -> bool {
    recipe.extra.get("listed").and_then(Value::as_bool) == Some(true)
}

/// Whether the makers of this port stopped working on it.
pub fn unmaintained(row: &PortRow) -> bool {
    row.recipe
        .as_ref()
        .is_some_and(|recipe| recipe.extra.get("unmaintained") == Some(&Value::Bool(true)))
}

fn row_from_runner(runner: &Runner) -> PortRow {
    let platform = runner
        .extra
        .get("platform")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let manual = (runner.percent > 0.0).then_some(runner.percent);
    let runner_fit = runner
        .extra
        .get("linuxFit")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let linux_fit = if runner_fit > 0 {
        runner_fit as i32
    } else {
        runner.recipe.linux_fit as i32
    };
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
        highlights: strings(runner.extra.get("pros")),
        blockers: strings(runner.extra.get("cons")),
        manual_score: manual,
        percent: runner.percent.max(0.0),
        verified: runner.verified,
        platform,
        linux_badge: runner.recipe.linux_badge,
        linux_fit,
        recipe: Some(runner.recipe.clone()),
        ..Default::default()
    }
}

fn normalize_label(text: &str) -> String {
    text.chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() {
                Some(c.to_ascii_lowercase())
            } else {
                None
            }
        })
        .collect()
}

/// Build Watch's pros/cons filled in when PortWatch has no highlights/blockers for a row.
fn apply_buildwatch_lists(assets: Option<&AssetLayout>, rows: &mut [PortRow]) {
    let Some(layout) = assets else {
        return;
    };
    let Ok(entries) = fs::read_dir(layout.data_dir()) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("buildwatch-") && name.ends_with(".json"))
        })
        .collect();
    paths.sort();
    let Some(path) = paths.last() else {
        return;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(root) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return;
    };
    let mut map: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    for project in root
        .get("projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = normalize_label(&text(project, "name"));
        if key.is_empty() {
            continue;
        }
        let pros = strings_field(project, "pros");
        let cons = strings_field(project, "cons");
        if !pros.is_empty() || !cons.is_empty() {
            map.insert(key, (pros, cons));
        }
    }
    if map.is_empty() {
        return;
    }
    for row in rows {
        if !row.highlights.is_empty() && !row.blockers.is_empty() {
            continue;
        }
        let mut keys: Vec<String> = Vec::new();
        if let Some(recipe) = &row.recipe {
            if let Some(buildwatch) = recipe.extra.get("buildwatch").and_then(Value::as_str) {
                keys.push(normalize_label(buildwatch));
            }
            keys.push(normalize_label(&recipe.display));
        }
        keys.push(normalize_label(&row.name));
        keys.push(normalize_label(&row.id));
        for key in keys {
            if key.is_empty() {
                continue;
            }
            if let Some((pros, cons)) = map.get(&key) {
                if row.highlights.is_empty() {
                    row.highlights = pros.clone();
                }
                if row.blockers.is_empty() {
                    row.blockers = cons.clone();
                }
                break;
            }
        }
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

/// The frame rate people reported for a build: on this system when enough did, else on all.
fn reported_fps(build: &Value, os: &str) -> Option<f64> {
    const ENOUGH: f64 = 5.0;
    let systems: Vec<(bool, f64, f64)> = build
        .get("byOs")?
        .as_object()?
        .iter()
        .map(|(name, value)| {
            let ours = name.eq_ignore_ascii_case(os);
            (ours, num(value, "reports"), num(value, "fps"))
        })
        .filter(|(_, reports, fps)| *reports > 0.0 && *fps > 0.0)
        .collect();
    if let Some((.., fps)) = systems
        .iter()
        .find(|(ours, reports, _)| *ours && *reports >= ENOUGH)
    {
        return Some(*fps);
    }
    let reports: f64 = systems.iter().map(|(_, reports, _)| reports).sum();
    let frames: f64 = systems.iter().map(|(_, reports, fps)| reports * fps).sum();
    (reports >= ENOUGH).then(|| frames / reports)
}

/// True when PortWatch's community data lists Linux test reports for this build.
fn build_has_linux_reports(build: &Value) -> bool {
    fn has_linux(by_os: Option<&Value>) -> bool {
        let Some(map) = by_os.and_then(Value::as_object) else {
            return false;
        };
        map.iter().any(|(os, value)| {
            os.eq_ignore_ascii_case("linux") && number_opt(value, "reports").unwrap_or(0.0) > 0.0
        })
    }
    if has_linux(build.get("byOs")) {
        return true;
    }
    build
        .get("modes")
        .and_then(|modes| modes.get("on"))
        .and_then(|on| on.get("byOs"))
        .is_some_and(|by_os| has_linux(Some(by_os)))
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
        highlights: strings_field(item, "highlights"),
        blockers: strings_field(item, "blockers"),
        gpu_labels: gpu_names(strings_field(item, "gpu")),
        groundwork: parse_groundwork(item),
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
    if row.highlights.is_empty() {
        row.highlights = strings_field(item, "highlights");
    }
    if row.blockers.is_empty() {
        row.blockers = strings_field(item, "blockers");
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
    if row.groundwork.is_none() {
        row.groundwork = parse_groundwork(item);
    }
    merge_gpu(row, &strings_field(item, "gpu"));
    if let Some(claimed) = claims.get(&tid) {
        merge_gpu(row, claimed);
    }
    if !text(item, "verified").is_empty() {
        row.verified = true;
    }
    row.watch.read_project(item);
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
    if old.highlights.is_empty() {
        old.highlights = fresh.highlights.clone();
    }
    if old.blockers.is_empty() {
        old.blockers = fresh.blockers.clone();
    }
    if old.approach.is_empty() {
        old.approach = fresh.approach.clone();
    }
    if fresh.watch.reports > old.watch.reports {
        old.watch = fresh.watch.clone();
    }
    merge_gpu(old, &fresh.gpu_labels);
    old.verified = old.verified || fresh.verified;
    old.linux_good = old.linux_good || fresh.linux_good;
    old.linux_fit = old.linux_fit.max(fresh.linux_fit);
    old.linux_badge = old.linux_badge || fresh.linux_badge;
    if old.groundwork.is_none() {
        old.groundwork = fresh.groundwork;
    }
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
            // A Radicle address opens in no browser: our own link to the same project does.
            if repo.is_empty() || repo.starts_with("rad:") {
                let ours = repo_for_existing(catalog, &canon);
                if !ours.is_empty() {
                    repo = ours;
                }
            }
            if repo.is_empty() || !is_safe_id(&canon) {
                continue;
            }
            let name = text(build, "name");
            let mut row = PortRow {
                id: canon.clone(),
                name: if name.is_empty() { canon.clone() } else { name },
                repo: repo.clone(),
                linux_good: build_has_linux_reports(build),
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
            row.watch.read_build(build);
            if let Some(gta) = build.get("gta").filter(|value| value.is_object()) {
                apply_gta_metrics(&mut row, gta);
            }
            // A new version starts without an average of its own until enough people tested it.
            if row.fps <= 0.0 && find_runner(catalog, &canon).is_none_or(|runner| runner.fps <= 0.0)
            {
                row.fps = reported_fps(build, std::env::consts::OS).unwrap_or(0.0);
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

    // Trim PortWatch to exactly the front-page race's top ten builds.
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
            .filter(|row| top_ids.contains(&row.id.to_lowercase()))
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

pub(crate) fn port_installed(workspace: &Path, id: &str) -> bool {
    let state_path = workspace.join(id).join("state.json");
    let Ok(raw) = fs::read_to_string(state_path) else {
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
        .filter(|id| is_safe_id(id) && port_installed(workspace, id))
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
    let mut phase = get_text(&value, "phase");
    // A "Running" state written by a launcher that has since exited is stale unless that very
    // process still lives (a desktop shortcut runs the game from a process of its own).
    if phase == "Running"
        && !crate::install::is_running(&row.id)
        && crate::install::live_saved_pid(&value, &workspace.join(&row.id)).is_none()
    {
        phase = "Stopped".to_owned();
    }
    row.installed = state_installed(&value);
    row.installed_ref = get_text(&value, "installedRef");
    // A Mac port that was put back can update itself to the kept version again.
    row.previous = crate::previous::kept_version(&workspace.join(&row.id))
        .filter(|kept| *kept != row.installed_ref);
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
    row.scan_note = get_text(&value, "scanNote");
    let scanned = get_text(&value, "scannedUtc");
    // A scan from before this install says nothing about the files it put here.
    let after_install = match (
        crate::store::parse_iso_unix(&scanned),
        row.installed_at
            .as_deref()
            .and_then(crate::store::parse_iso_unix),
    ) {
        (Some(scan), Some(install)) => scan >= install,
        (scan, None) => scan.is_some(),
        _ => false,
    };
    row.scanned_at = after_install.then_some(scanned);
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
    if span < 60 {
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

    /// A Mac lists its own ports on top of all the others.
    const MAC_PORTS: usize = if crate::mac::ON_MAC { 3 } else { 0 };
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

    fn write_top_ten_cache(temp: &Path) {
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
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
                    "lab": {"score": 90 - index, "playable": false},
                    "modes": {"on": {"testers": 30, "lab": {"score": 90 - index, "playable": false}}}
                }),
            );
        }
        fs::write(cache.join("portwatch-tracker.json"), r#"{"efforts":[]}"#).unwrap();
        fs::write(
            cache.join("portwatch-community.json"),
            serde_json::json!({"builds": builds}).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn a_port_that_leaves_portwatch_stays_a_week_or_for_good() {
        let row = |id: &str| PortRow {
            id: id.to_owned(),
            name: id.to_uppercase(),
            percent: 40.0,
            ..Default::default()
        };
        const DAY: i64 = 86_400;
        let mut seen = serde_json::Map::new();
        let all = [row("one"), row("two"), row("three")];
        assert!(remember_listed(&mut seen, &all, true, 0, |_| false).is_empty());
        // The list we ship says nothing about what PortWatch dropped.
        assert!(remember_listed(&mut seen, &all[..1], false, DAY, |_| false).is_empty());

        let kept = |id: &str| id == "three";
        let mut at = |rows: &[PortRow], day: i64| -> Vec<(String, Option<i64>)> {
            let mut left: Vec<_> = remember_listed(&mut seen, rows, true, day * DAY, kept)
                .into_iter()
                .map(|row| {
                    assert_eq!(row.percent, 40.0);
                    (row.name, row.leaves_in)
                })
                .collect();
            left.sort();
            left
        };
        let left = |name: &str, days| (name.to_owned(), days);
        assert_eq!(
            at(&all[..1], 2),
            [left("THREE", Some(7)), left("TWO", Some(7))]
        );
        assert_eq!(
            at(&all[..1], 8),
            [left("THREE", Some(1)), left("TWO", Some(1))]
        );
        assert_eq!(at(&all[..1], 9), [left("THREE", None)]);
        // Back on PortWatch, and gone again later: the week starts over.
        assert!(at(&all, 10).is_empty());
        assert_eq!(at(&all[..1], 20)[1], left("TWO", Some(7)));
    }

    /// PortWatch starts over with each new version. LarpCity then had no score at all.
    #[cfg(not(target_os = "macos"))] // There, only Mac ports get a score.
    #[test]
    fn a_port_that_is_tested_again_keeps_a_fit() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap();
        let catalog = crate::catalog::load_catalog(&AssetLayout::from_root(repo)).unwrap();
        let build = serde_json::json!({
            "name": "LarpCity", "repo": null, "status": "testing", "rt": "on", "testers": 65,
            "gta": {"loads": 0.5, "boots": 0, "menu": 0, "world": 0, "playable": 0},
            "lab": {"score": 3, "playable": false},
            "byVendor": {"NVIDIA": {"reports": 32}, "AMD": {"reports": 25}},
            "byOs": {"Windows": {"reports": 52, "fps": 15.8}, "Linux": {"reports": 11, "fps": 30.2}},
        });
        assert_eq!(reported_fps(&build, "linux"), Some(30.2));
        let all = reported_fps(&build, "other").unwrap();
        assert!((18.0..19.0).contains(&all), "{all}");
        let few = serde_json::json!({"byOs": {"Linux": {"reports": 2, "fps": 1236.7}}});
        assert_eq!(reported_fps(&few, "linux"), None);

        let rows = parse_portwatch_inner(
            &serde_json::json!({}),
            &serde_json::json!({"builds": {"cnf": build}}),
            &IntelClaims::default(),
            &catalog,
            false,
        );
        let row = rows.iter().find(|row| row.id == "cnf").unwrap();
        let rig = Rig {
            gpu_vendor: "NVIDIA".to_owned(),
            ..Rig::default()
        };
        assert!(row.has_build());
        let fit = score::fit(row, &rig);
        assert!((40..75).contains(&fit), "{fit}");
        // It has a Windows build too, and its Linux bonus waits until it plays again.
        let badge = PortRow {
            linux_badge: true,
            linux_fit: 97,
            ..row.clone()
        };
        assert!(badge.is_native_linux() && !badge.linux_only());
        assert_eq!(score::native_linux_fit(&badge, &rig), None);
    }

    #[test]
    fn recipe_linux_badge_does_not_make_a_linux_only_row() {
        let (_layout, catalog) = repo_layout();
        let row = row_for_installed(&catalog, "cnf");
        assert!(row.linux_badge);
        assert!(
            row.platform.is_empty(),
            "platform must stay empty: {}",
            row.platform
        );
        assert!(row.is_native_linux());
    }

    #[test]
    fn tracker_groundwork_is_parsed() {
        let item = serde_json::json!({
            "id": "x",
            "tier": "tracked",
            "repo": "o/r",
            "groundwork": {"loader": 0.5, "shaders": 1.0, "graphics": 0.25, "proven": 1.0}
        });
        let row = tracker_effort(&item);
        let gw = row.groundwork.expect("groundwork");
        assert_eq!(gw.loader, 0.5);
        assert_eq!(gw.shaders, 1.0);
        assert_eq!(gw.graphics, 0.25);
        assert_eq!(gw.proven, 1.0);
    }

    #[test]
    fn user_runners_load_from_index_json_and_single_files() {
        let (layout, _catalog) = repo_layout();
        let temp = temp_dir("runner-index");
        fs::create_dir_all(temp.join("runners")).unwrap();
        fs::write(
            temp.join("runners").join("index.json"),
            r#"[{"id":"my-runner","name":"My Runner","repo":"owner/repo","recipe":{"id":"my-runner","repo":"owner/repo"}}]"#,
        )
        .unwrap();
        fs::write(
            temp.join("runners").join("legacy.json"),
            r#"{"id":"legacy","name":"Legacy","repo":"owner/legacy","recipe":{"id":"legacy","repo":"owner/legacy"}}"#,
        )
        .unwrap();
        let catalog = crate::catalog::load_catalog_with_local(&layout, &temp).unwrap();
        assert!(catalog.runners.iter().any(|row| row.id == "my-runner"));
        assert!(catalog.runners.iter().any(|row| row.id == "legacy"));
        // Added by the player, so it can be found in the list and installed.
        let ports = PortsSnapshot::load(&temp, &Settings::empty(), &catalog, None);
        assert!(ports.find("my-runner").is_some());
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn gpu_labels_are_deduplicated_and_ordered() {
        assert_eq!(parse_gpu("NVIDIA/AMD/Intel"), ["NVIDIA", "AMD", "INTEL"]);
        assert_eq!(parse_gpu("AMD"), ["AMD"]);
        assert_eq!(parse_gpu("NATIVE LINUX"), ["NATIVE LINUX"]);
        assert!(parse_gpu("").is_empty());
    }

    #[test]
    fn tequila_is_back_for_seven_days_from_the_first_start() {
        let temp = temp_dir("back");
        let start = 1_800_000_000;
        assert_eq!(back_for(&temp, start), Some(7));
        assert_eq!(back_for(&temp, start + 6 * 86_400 + 10), Some(1));
        assert_eq!(back_for(&temp, start + 7 * 86_400), None);
        assert_eq!(back_for(&temp, start + 90 * 86_400), None);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn taken_down_ports_are_found_and_malware_stays_out() {
        let (_, catalog) = repo_layout();
        let tracker = serde_json::json!({
            "efforts": [
                { "id": "gone", "name": "Gone", "repo": "someone/gone", "nuked": { "at": "2026-12-20" } },
                { "id": "here", "name": "Here", "repo": "someone/here" },
                { "id": "trap", "name": "Trap", "repo": "bad/trap", "nuked": { "at": "2026-12-20" } },
            ],
            "flagged": [{ "members": ["bad/trap"] }],
        });
        let community = serde_json::json!({ "builds": {} });
        let rows = removed_ports(&tracker, &community, &IntelClaims::default(), &catalog);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["gone"]);
    }

    #[test]
    fn portwatch_rows_read_workspace_state_and_ignore_extra_runners() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("canon");
        write_top_ten_cache(&temp);
        let ports_dir = temp.join("ports");
        fs::create_dir_all(ports_dir.join("b0")).unwrap();
        fs::write(
            ports_dir.join("b0").join("state.json"),
            r#"{"phase":"Ready","installedRef":"v1.3.1","runs":4,"playtimeSeconds":3600}"#,
        )
        .unwrap();
        let settings = Settings::parse(&format!(
            r#"{{"workspaceRoot":{}}}"#,
            serde_json::to_string(&ports_dir).unwrap()
        ))
        .unwrap();

        let snapshot = PortsSnapshot::load(&temp, &settings, &catalog, Some(&layout));
        assert_eq!(snapshot.rows.len(), 14 + MAC_PORTS);
        assert!(!snapshot.rows.iter().any(|row| row.id == "minixs"));
        assert!(!snapshot.rows.iter().any(|row| row.id == "whiskey"));
        let installed = snapshot.find("b0").unwrap();
        assert!(installed.installed);
        assert_eq!(installed.installed_ref, "v1.3.1");
        assert_eq!(installed.runs, 4);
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
                        "stats": {"stars": 423, "forks": 61, "pushedAt": "2026-12-03T01:05:21Z"},
                        "verification": "portwatch",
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
                        "reports": 52,
                        "worksShare": 0.97,
                        "refFpsRange": [29.5, 33],
                        "byVendor": {"NVIDIA": {"reports": 20, "fps": 32.3}, "AMD": {"reports": 5}},
                        "features": {"water": 0.96, "sky": null},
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
        let watch = &cnf.watch;
        assert_eq!(
            (watch.testers, watch.reports, watch.stars, watch.works),
            (40, 52, 423, Some(0.97))
        );
        assert_eq!(watch.verification, "portwatch");
        assert_eq!(watch.fps_range, Some((29.5, 33.0)));
        // Only what somebody measured: AMD has no frame rate, the sky no rating.
        assert_eq!(watch.speeds, [("NVIDIA".to_owned(), 32.3, 20)]);
        assert_eq!(watch.features, [("water".to_owned(), 0.96)]);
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

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_catalog_swaps_in_declared_linux_packages_and_commands() {
        let (_layout, catalog) = repo_layout();
        let cnf = catalog
            .recipes
            .iter()
            .find(|recipe| recipe.id == "cnf")
            .expect("cnf recipe");
        assert_eq!(cnf.source.asset, "larp-*-linux-FULL.zip");
        assert_eq!(
            cnf.source.extra.get("tag").and_then(Value::as_str),
            Some("*")
        );
        assert_eq!(cnf.run.exe, "app/linux/run.sh");
        assert_eq!(cnf.saves, "~/.local/share/larp/data/7952987A/saves");
        let larp_more_better = catalog
            .runners
            .iter()
            .find(|runner| runner.id == "larp-more-better")
            .expect("larp-more-better runner");
        assert_eq!(larp_more_better.recipe.run.exe, "app/larp-launcher.exe");

        let pengvin = catalog
            .runners
            .iter()
            .find(|runner| runner.id == "pengvin")
            .expect("pengvin runner");
        let row = row_from_runner(pengvin);
        assert!(row.is_native_linux());
        assert_eq!(row.linux_fit, 98);
    }

    #[test]
    fn portwatch_linux_reports_mark_the_linux_badge_flag() {
        let (_layout, catalog) = repo_layout();
        let tracker = serde_json::json!({"efforts": []});
        let community = serde_json::json!({
            "builds": {
                "vodka": {
                    "name": "vodka",
                    "repo": "skuza-oss/vodka",
                    "status": "testing",
                    "rt": "on",
                    "testers": 30,
                    "lab": {"score": 90, "playable": true},
                    "gta": {"fps": 28.8, "loads": 1, "boots": 1, "menu": 1, "world": 1, "playable": 1},
                    "byOs": {"Windows": {"reports": 20, "fps": 28}, "Linux": {"reports": 3, "fps": 30}},
                    "modes": {"on": {"testers": 30, "lab": {"score": 90, "playable": true}, "gta": {"fps": 28.8}, "byOs": {"Windows": {"reports": 20}}}}
                },
                "windows-only-probe": {
                    "name": "Windows Only",
                    "repo": "owner/windows-only",
                    "status": "testing",
                    "rt": "on",
                    "testers": 30,
                    "lab": {"score": 70, "playable": true},
                    "gta": {"fps": 25, "loads": 1, "boots": 1, "menu": 1, "world": 1, "playable": 1},
                    "byOs": {"Windows": {"reports": 10, "fps": 25}},
                    "modes": {"on": {"testers": 30, "lab": {"score": 70, "playable": true}, "gta": {"fps": 25}}}
                }
            }
        });
        let rows = parse_portwatch_inner(
            &tracker,
            &community,
            &default_intel_claims(),
            &catalog,
            false,
        );
        let vodka = rows.iter().find(|row| row.id == "vodka").unwrap();
        assert!(vodka.linux_good);
        let windows_only = rows
            .iter()
            .find(|row| row.id == "windows-only-probe")
            .unwrap();
        assert!(!windows_only.linux_good);
    }

    #[test]
    fn parse_portwatch_trims_to_race_top_ten() {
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
        assert_eq!(parsed.len(), 10);
        assert!(!parsed.iter().any(|row| row.id == "victory-xmem"));
        assert!(parsed.iter().any(|row| row.id == "b0"));
        assert!(parsed.iter().any(|row| row.id == "b9"));
        assert!(!parsed.iter().any(|row| row.id == "b10"));
        assert!(!parsed.iter().any(|row| row.id == "b11"));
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
        assert!(snapshot.find("victory-xmem").is_none());
        assert_eq!(snapshot.rows.len(), 14 + MAC_PORTS);
        assert!(snapshot.find("whiskey").is_none());
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn a_radicle_build_gets_our_link_and_shows_once() {
        let (_, catalog) = repo_layout();
        let community = serde_json::json!({"builds": {"coroq": {
            "name": "coroq", "repo": "rad:z4UZ@seed.radicle.garden", "status": "testing",
            "gta": {"fps": 27.8, "render": 0.93, "playable": 1}, "lab": {"score": 93.5}
        }}});
        let rows = parse_portwatch_inner(
            &serde_json::json!({}),
            &community,
            &default_intel_claims(),
            &catalog,
            false,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "coroq");
        assert_eq!(rows[0].repo, "https://git.gtahub.st/InternalEXE/coroq");
        assert!((rows[0].percent - 93.5).abs() < 1.0);
    }

    #[test]
    fn installed_ports_are_listed_but_uninstalled_extra_runners_are_not() {
        let (layout, catalog) = repo_layout();
        let temp = temp_dir("onlywatch");
        write_top_ten_cache(&temp);
        let workspace = temp.join("ports");
        for id in ["whiplash-amd", "vesper", "whiskey"] {
            fs::create_dir_all(workspace.join(id)).unwrap();
            fs::write(
                workspace.join(id).join("state.json"),
                r#"{"phase":"Ready"}"#,
            )
            .unwrap();
        }
        fs::create_dir_all(workspace.join("jaxe")).unwrap();
        let settings = Settings::parse(&format!(
            r#"{{"workspaceRoot":{}}}"#,
            serde_json::to_string(&workspace).unwrap()
        ))
        .unwrap();
        let snapshot = PortsSnapshot::load(&temp, &settings, &catalog, Some(&layout));
        for id in ["whiplash-amd", "vesper", "whiskey"] {
            assert!(
                snapshot.find(id).is_some(),
                "{id} is installed and must stay"
            );
            assert!(snapshot.installed_only.contains(&id.to_lowercase()));
        }
        for id in ["shadder", "minixs", "jaxe"] {
            assert!(snapshot.find(id).is_none(), "{id} must not be listed");
        }
        let ours = snapshot.find("vodka-continued").expect("we list it");
        assert!(!ours.highlights.is_empty() && !ours.blockers.is_empty());
        assert_eq!(ours.percent, 90.0);
        assert!(!unmaintained(ours));
        let vodka = snapshot.find("vodka").expect("we list it");
        assert!(unmaintained(vodka) && vodka.notice.is_some());
        assert_eq!(snapshot.rows.len(), 17 + MAC_PORTS);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn daily_trend_marks_progress_improvement_since_yesterday() {
        let temp = temp_dir("trend");
        let cache = temp.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("trend.json"),
            r#"{"2026-01-01":{"p":{"score":40.0,"reviews":2}}}"#,
        )
        .unwrap();
        let rows = vec![PortRow {
            id: "p".to_owned(),
            percent: 55.0,
            ..PortRow::default()
        }];
        let saved = record_trend(&temp, &rows, "2026-01-02");
        let today = saved.get("2026-01-02").and_then(Value::as_object).unwrap();
        assert_eq!(
            today
                .get("p")
                .and_then(|entry| entry.get("score"))
                .and_then(Value::as_f64),
            Some(55.0)
        );
        assert_eq!(trend_for(&saved, "2026-01-01", "p", 55.0), 1);
        assert_eq!(trend_for(&saved, "2026-01-01", "p", 40.0), 0);
        assert_eq!(trend_for(&saved, "2026-01-01", "p", 30.0), -1);
        assert_eq!(trend_for(&saved, "2026-01-01", "p", 0.0), 0);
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
