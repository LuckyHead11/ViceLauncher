//! Read-only port catalogue and local install-state view.

use crate::assets::AssetLayout;
use crate::catalog::Catalog;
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
    pub score: Option<i32>,
    pub graphics: i32,
    pub fps: f64,
    pub progress: f32,
    pub verified: bool,
    pub installed: bool,
    pub installed_ref: String,
    pub runs: i64,
    pub playtime_seconds: f64,
    pub shaders_prepared: bool,
    pub recipe: Option<Recipe>,
    pub notice: Option<Notice>,
}

impl PortRow {
    pub fn fit(&self) -> f32 {
        self.score.unwrap_or(0) as f32
    }

    pub fn is_native_linux(&self) -> bool {
        self.recipe.as_ref().is_some_and(|r| r.linux_badge)
    }
}

#[derive(Debug, Clone, Default)]
pub struct PortsSnapshot {
    pub rows: Vec<PortRow>,
    pub workspace: PathBuf,
    pub game_folder: Option<String>,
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
                rows.push(row_from_runner(runner, catalog));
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
                row.notice = notice_from_recipe(recipe);
                row.recipe = Some(recipe.clone());
            }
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
                approach: String::new(),
                summary: String::new(),
                gpu_labels: parse_gpu(&text(item, "gpu")),
                score: item.get("score").and_then(Value::as_i64).map(|s| s as i32),
                graphics: 0,
                fps: 0.0,
                progress: 0.0,
                verified: item
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                installed: false,
                installed_ref: String::new(),
                runs: 0,
                playtime_seconds: 0.0,
                shaders_prepared: false,
                recipe: None,
                notice: None,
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
                row.graphics = (runner.render * 100.0).round() as i32;
                if row.score.is_none() {
                    row.score = runner_score(runner);
                    row.progress = row.score.unwrap_or(0) as f32;
                }
                if row.gpu_labels.is_empty() {
                    row.gpu_labels = runner.gpu.clone();
                }
            }
            if row.name.is_empty() {
                row.name = row.id.clone();
            }
            row.progress = row.score.unwrap_or(0).clamp(0, 100) as f32;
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
                    score: None,
                    graphics: 0,
                    fps: 0.0,
                    progress: 0.0,
                    verified: false,
                    installed: false,
                    installed_ref: String::new(),
                    runs: 0,
                    playtime_seconds: 0.0,
                    shaders_prepared: false,
                    recipe: None,
                    notice: None,
                });
            }
        }
    }
    rows
}

fn runners_as_rows(catalog: &Catalog) -> Vec<PortRow> {
    catalog
        .runners
        .iter()
        .map(|runner| row_from_runner(runner, catalog))
        .collect()
}

fn runner_score(runner: &vl_core::runner::Runner) -> Option<i32> {
    let score = ((runner.render * 0.45 + runner.story * 0.35 + runner.stability * 0.2) * 100.0)
        .round()
        .clamp(0.0, 100.0) as i32;
    (runner.fps > 0.0).then_some(score)
}

fn row_from_runner(runner: &vl_core::runner::Runner, _catalog: &Catalog) -> PortRow {
    let score = runner_score(runner);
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
        score,
        graphics: (runner.render * 100.0).round() as i32,
        fps: runner.fps,
        progress: score.unwrap_or(0) as f32,
        verified: runner.verified,
        installed: false,
        installed_ref: String::new(),
        runs: 0,
        playtime_seconds: 0.0,
        shaders_prepared: false,
        recipe: Some(runner.recipe.clone()),
        notice: None,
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
    row.shaders_prepared = !get_text(&value, "shadersPreparedFor").is_empty();
    if row.installed {
        row.progress = 100.0;
    }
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
}
