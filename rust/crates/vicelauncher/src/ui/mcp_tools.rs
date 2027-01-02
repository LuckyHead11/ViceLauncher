//! The launcher's side of the MCP tools: what an assistant may read and do. Requests come from the
//! server's threads and are answered here, on the UI thread.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use gpui::Context;
use serde_json::{Value, json};
use vl_services::mcp::{self, McpServer};
use vl_services::ports::PortRow;
use vl_services::store;

use super::actions::PrimaryDoes;
use super::app::LauncherApp;
use super::state::Tab;

pub(super) struct Call {
    name: String,
    arguments: Value,
    answer: Sender<Result<String, String>>,
}

/// The server and the line its calls arrive on.
#[derive(Default)]
pub(super) struct Mcp {
    server: Option<(McpServer, Receiver<Call>)>,
    /// The settings the server was last started or refused with.
    applied: Option<(bool, u16)>,
    error: String,
}

fn text_arg(arguments: &Value, key: &str) -> String {
    match arguments.get(key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(value @ (Value::Bool(_) | Value::Number(_))) => value.to_string(),
        _ => String::new(),
    }
}

fn parse_bool(text: &str) -> Result<bool, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" | "" => Ok(false),
        _ => Err("Expected a boolean value.".to_owned()),
    }
}

fn bool_arg(arguments: &Value, key: &str, fallback: bool) -> Result<bool, String> {
    if arguments.get(key).is_none_or(Value::is_null) {
        return Ok(fallback);
    }
    parse_bool(&text_arg(arguments, key))
}

fn lines_arg(arguments: &Value, most: usize) -> Result<usize, String> {
    let text = text_arg(arguments, "lines");
    if text.is_empty() {
        return Ok(120);
    }
    text.parse::<i64>()
        .map(|lines| lines.clamp(1, most as i64) as usize)
        .map_err(|_| "lines must be a whole number.".to_owned())
}

fn tail<'a>(lines: impl Iterator<Item = &'a str>, count: usize, contains: &str) -> String {
    let needle = contains.to_lowercase();
    let kept: Vec<&str> = lines
        .filter(|line| needle.is_empty() || line.to_lowercase().contains(&needle))
        .collect();
    kept[kept.len().saturating_sub(count)..].join("\n")
}

fn tail_file(path: &Path, count: usize, contains: &str) -> String {
    match std::fs::read(path) {
        Ok(bytes) => tail(String::from_utf8_lossy(&bytes).lines(), count, contains),
        Err(error) => format!("Could not read {}: {error}", path.display()),
    }
}

/// Files under `folder`, newest first.
fn files_by_age(folder: &Path, depth: usize) -> Vec<PathBuf> {
    fn walk(folder: &Path, depth: usize, out: &mut Vec<(std::time::SystemTime, PathBuf)>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    walk(&path, depth - 1, out);
                }
            } else if let Ok(time) = entry.metadata().and_then(|meta| meta.modified()) {
                out.push((time, path));
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, depth, &mut found);
    found.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    found.into_iter().map(|(_, path)| path).collect()
}

fn dump(value: &Value) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|error| error.to_string())
}

/// The stored key and value of one `set_setting` call, checked.
fn parse_setting(key: &str, text: &str) -> Result<(&'static str, Value), String> {
    let flag = |key| parse_bool(text).map(|on| (key, Value::Bool(on)));
    let number = |stored, low: i64, high: i64| match text.parse::<i64>() {
        Ok(number) if (low..=high).contains(&number) => Ok((stored, json!(number))),
        Ok(_) => Err(format!("{key} must be between {low} and {high}.")),
        Err(_) => Err(format!("{key} must be a whole number.")),
    };
    let folder = |stored| {
        if text.is_empty() {
            Ok((stored, Value::Null))
        } else if Path::new(text).is_absolute() {
            Ok((stored, json!(text)))
        } else {
            Err(format!("{key} must be a full folder path."))
        }
    };
    match key {
        "show_console" => flag("showConsole"),
        "auto_update_ports" => flag("autoUpdatePorts"),
        "check_on_start" => flag("checkOnStart"),
        "minimise_on_launch" => flag("minimiseOnLaunch"),
        "session_reports" => flag("sessionReports"),
        "session_screenshots" => flag("sessionScreenshots"),
        "proxy_enabled" => flag("proxyEnabled"),
        "mcp_enabled" => flag("mcpEnabled"),
        "check_interval_minutes" => number("checkIntervalMinutes", 0, 1440),
        "mcp_port" => number("mcpPort", 1024, 65535),
        "cache_folder" => folder("cacheFolder"),
        "output_folder" => folder("outputFolder"),
        "proxy_url" => {
            if text.is_empty() || text.starts_with("http://") && text.len() > 7 {
                Ok(("proxyUrl", json!(text)))
            } else if text.starts_with("https://") {
                Err("A https:// proxy address is not supported. Use http://host:port.".to_owned())
            } else {
                Err("That is not a proxy address. Use http://host:port.".to_owned())
            }
        }
        "github_token" => {
            if text.is_empty() || !text.chars().any(char::is_whitespace) && text.len() <= 512 {
                Ok(("githubToken", json!(text)))
            } else {
                Err(
                    "That does not look like a GitHub token. Send the token text with no spaces."
                        .to_owned(),
                )
            }
        }
        "log_level" => match text.to_ascii_lowercase().as_str() {
            level @ ("normal" | "debug" | "trace") => Ok(("logLevel", json!(level))),
            _ => Err("log_level must be normal, debug or trace.".to_owned()),
        },
        "theme" => {
            let wanted = text.to_ascii_lowercase();
            let themes = super::palette::THEME_OPTIONS;
            if themes.iter().any(|(id, _)| *id == wanted) {
                Ok(("theme", json!(wanted)))
            } else {
                Err(format!(
                    "theme must be one of: {}.",
                    themes.map(|(id, _)| id).join(", ")
                ))
            }
        }
        _ => Err(format!("Unknown setting key: {key}")),
    }
}

impl LauncherApp {
    /// Keeps the server in step with Settings and answers what has arrived.
    pub(super) fn pump_mcp(&mut self, cx: &mut Context<Self>) {
        let settings = &self.snapshot.settings;
        let wanted = (
            settings.boolean("mcpEnabled", false),
            mcp::configured_port(settings),
        );
        if self.mcp.applied != Some(wanted) {
            self.mcp.applied = Some(wanted);
            self.apply_mcp(wanted);
            cx.notify();
        }
        let calls: Vec<Call> = self
            .mcp
            .server
            .iter()
            .flat_map(|(_, calls)| calls.try_iter())
            .collect();
        for call in calls {
            let answer = self.call_tool(&call.name, &call.arguments, cx);
            let _ = call.answer.send(answer);
        }
    }

    fn apply_mcp(&mut self, (enabled, port): (bool, u16)) {
        self.mcp.server = None;
        self.mcp.error.clear();
        if !enabled {
            return;
        }
        let (tx, rx) = channel::<Call>();
        let server = McpServer::start(port, move |name, arguments| {
            let (answer, reply) = channel();
            tx.send(Call {
                name: name.to_owned(),
                arguments: arguments.clone(),
                answer,
            })
            .map_err(|_| "The launcher is closing.".to_owned())?;
            reply
                .recv_timeout(Duration::from_secs(30))
                .map_err(|_| "The launcher did not answer within 30 seconds.".to_owned())?
        });
        match server {
            Ok(server) => {
                vl_services::debug_log::write("mcp", &format!("listening on {}", mcp::url(port)));
                self.mcp.server = Some((server, rx));
            }
            Err(error) => {
                vl_services::debug_log::write("mcp", &format!("could not start: {error}"));
                self.mcp.error = error;
            }
        }
    }

    /// The line under the switch in Settings.
    pub(super) fn mcp_status(&self) -> String {
        match (&self.mcp.server, self.mcp.applied) {
            (Some((server, _)), _) => format!("On. Listening on 127.0.0.1:{}.", server.port()),
            (None, Some((true, _))) => format!(
                "On, but not listening. {}. Close the other program that uses it, then switch this off and on.",
                self.mcp.error
            ),
            _ => "Off. Nothing is listening.".to_owned(),
        }
    }

    fn mcp_row(&self, arguments: &Value) -> Result<PortRow, String> {
        let wanted = text_arg(arguments, "port_id").to_lowercase();
        if wanted.is_empty() {
            return Err("port_id is required.".to_owned());
        }
        let rows = &self.ports.rows;
        rows.iter()
            .find(|row| row.id.to_lowercase() == wanted)
            .or_else(|| rows.iter().find(|row| row.name.to_lowercase() == wanted))
            .or_else(|| {
                rows.iter()
                    .find(|row| row.id.to_lowercase().starts_with(&wanted))
            })
            .cloned()
            .ok_or_else(|| format!("Unknown port '{wanted}'. Use list_ports to see the ids."))
    }

    fn mcp_show(&mut self, id: &str, cx: &mut Context<Self>) {
        self.select_app_tab(Tab::Ports, cx);
        self.shell.select_port(id);
        self.remember_selected_port(id, cx);
        cx.notify();
    }

    fn mcp_port_doc(&self, row: &PortRow) -> Value {
        let (root, settings) = (&self.snapshot.local_root, &self.snapshot.settings);
        let state = store::load_state(root, settings, &row.id);
        let exe = state["exe"].as_str().unwrap_or_default();
        let logs = store::logs_dir(root, settings, &row.id);
        let log_files: Vec<String> = files_by_age(&logs, 3)
            .iter()
            .take(10)
            .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .collect();
        let update = self.port_updates.get(&row.id);
        json!({
            "id": row.id,
            "name": row.name,
            "repo": row.repo,
            "source_type": row.recipe.as_ref().map_or("", |recipe| recipe.source.kind.as_str()),
            "recipe": row.recipe.is_some(),
            "installed": row.installed,
            "running": vl_services::install::is_running(&row.id),
            "phase": row.phase,
            "installed_ref": row.installed_ref,
            "last_error": state["lastError"].as_str().unwrap_or_default(),
            "exe": exe,
            "exe_exists": !exe.is_empty() && Path::new(exe).is_file(),
            "port_dir": store::port_dir(root, settings, &row.id),
            "app_dir": store::app_dir(root, settings, &row.id),
            "game_dir": store::game_dir(root, settings, &row.id),
            "logs_dir": logs,
            "log_files": log_files,
            "game_folder": settings.game_folder().unwrap_or_default(),
            "runs": row.runs,
            "playtime_seconds": row.playtime_seconds,
            "last_run_utc": row.last_run_utc,
            "installed_at": row.installed_at,
            "update_available": update.is_some_and(|info| info.update_available),
            "latest_ref": update.map_or("", |info| info.latest.as_str()),
            "version_line": update.map_or("", |info| info.version_detail.as_str()),
        })
    }

    fn mcp_verify(&self, row: &PortRow) -> Value {
        let (root, settings) = (&self.snapshot.local_root, &self.snapshot.settings);
        let doc = self.mcp_port_doc(row);
        let mut issues = Vec::new();
        if row.recipe.is_none() {
            issues.push("No install recipe for this port in this build.".to_owned());
        }
        let port_dir = store::port_dir(root, settings, &row.id);
        if !port_dir.is_dir() {
            issues.push("The port folder does not exist yet (not installed).".to_owned());
        }
        let last_error = doc["last_error"].as_str().unwrap_or_default();
        if !last_error.is_empty() {
            issues.push(format!("Last error: {last_error}"));
        }
        if row.installed && doc["exe_exists"] == false {
            issues.push(format!("The executable is missing: {}", doc["exe"]));
        }
        match settings.game_folder() {
            None => issues.push("Game folder is not set in Settings.".to_owned()),
            Some(folder) if !Path::new(folder).is_dir() => {
                issues.push(format!("Game folder does not exist: {folder}"));
            }
            Some(_) => {}
        }
        let changed = vl_services::install::changed_game_files(root, settings, &row.id);
        if !changed.is_empty() {
            issues.push(format!(
                "{} changed since install: {}",
                vl_core::count_text(changed.len(), "game file"),
                changed
                    .iter()
                    .take(5)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let free_gb = vl_services::install::free_gb(&port_dir);
        if let Some(free) = free_gb.filter(|free| *free < 5.0) {
            issues.push(format!(
                "Only {free:.1} GB free on the ports drive; installs need about 12-15 GB."
            ));
        }
        json!({
            "ok": issues.is_empty(),
            "issues": issues,
            "changed_game_files": changed,
            "free_gb": free_gb.map(|free| (free * 10.0).round() / 10.0),
            "port": doc,
        })
    }

    fn mcp_settings_doc(&self) -> Value {
        let settings = &self.snapshot.settings;
        let text = |key| settings.string(key).unwrap_or_default();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "theme": settings.theme(),
            "game_folder": settings.game_folder().unwrap_or_default(),
            "workspace_root": vl_services::ports::workspace_path(&self.snapshot.local_root, settings),
            "selected_port": settings.selected_port().unwrap_or_default(),
            "check_on_start": settings.boolean("checkOnStart", true),
            "check_interval_minutes": settings.integer("checkIntervalMinutes", 60),
            "auto_update_ports": settings.boolean("autoUpdatePorts", false),
            "show_console": settings.boolean("showConsole", true),
            "minimise_on_launch": settings.boolean("minimiseOnLaunch", true),
            "session_reports": settings.boolean("sessionReports", true),
            "session_screenshots": settings.boolean("sessionScreenshots", true),
            "proxy_enabled": settings.boolean("proxyEnabled", false),
            "proxy_url": text("proxyUrl"),
            "github_token_set": vl_services::net::github_token(settings).is_some(),
            "cache_folder": text("cacheFolder"),
            "output_folder": text("outputFolder"),
            "log_level": text("logLevel"),
            "mcp_enabled": settings.boolean("mcpEnabled", false),
            "mcp_url": mcp::url(mcp::configured_port(settings)),
            "mcp_running": self.mcp.server.is_some(),
        })
    }

    /// Starts an install the way its button would, or says why it cannot.
    fn mcp_install(
        &mut self,
        row: &PortRow,
        word: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if self.is_install_busy() {
            return Err("An install or update is already running.".to_owned());
        }
        if self.running_port_id().is_some() {
            return Err("A port is running; stop it first.".to_owned());
        }
        if self
            .snapshot
            .settings
            .game_folder()
            .is_none_or(|folder| !Path::new(folder).is_dir())
        {
            return Err("Set the GTA VI game folder in Settings first.".to_owned());
        }
        let state = self.port_primary_state(row);
        if !row.installed && state.does != PrimaryDoes::Install || !state.enabled {
            return Err(format!("{} cannot be installed. {}", row.name, state.tip));
        }
        let recipe = row
            .recipe
            .clone()
            .ok_or_else(|| format!("{} has no install recipe in this build.", row.name))?;
        self.mcp_show(&row.id, cx);
        self.install_port(&row.id, &recipe, cx);
        dump(&json!({
            "started": true,
            "port": row.id,
            "message": format!("{word} started in the launcher for {}.", row.name),
        }))
    }

    fn call_tool(
        &mut self,
        name: &str,
        arguments: &Value,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        vl_services::debug_log::write("mcp", &format!("tool {name}"));
        match name {
            "get_app_state" => {
                let selected = self.shell.selected_port.clone().unwrap_or_default();
                dump(&json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "os": std::env::consts::OS,
                    "selected_port": selected,
                    "selected_name": self.ports.find(&selected).map_or("", |row| row.name.as_str()),
                    "busy": self.is_install_busy(),
                    "running": self.running_port_id().unwrap_or_default(),
                    "tasks": self.tasks.values().map(|task| task.label.clone()).collect::<Vec<_>>(),
                    "ports_count": self.ports.rows.len(),
                    "game_folder": self.snapshot.settings.game_folder().unwrap_or_default(),
                    "ports_folder": vl_services::ports::workspace_path(&self.snapshot.local_root, &self.snapshot.settings),
                    "data_folder": self.snapshot.local_root,
                    "mcp_url": mcp::url(mcp::configured_port(&self.snapshot.settings)),
                }))
            }
            "list_ports" => {
                let filter = text_arg(arguments, "filter").to_ascii_lowercase();
                if !matches!(filter.as_str(), "" | "all" | "installed" | "available") {
                    return Err("filter must be all, installed or available.".to_owned());
                }
                let rows: Vec<Value> = self
                    .ports
                    .rows
                    .iter()
                    .filter(|row| match filter.as_str() {
                        "installed" => row.installed,
                        "available" => !row.installed,
                        _ => true,
                    })
                    .map(|row| {
                        let update = self.port_updates.get(&row.id);
                        json!({
                            "id": row.id,
                            "name": row.name,
                            "repo": row.repo,
                            "platform": if row.platform.is_empty() { "windows" } else { &row.platform },
                            "installed": row.installed,
                            "phase": row.phase,
                            "version": row.installed_ref,
                            "update_available": row.installed && update.is_some_and(|info| info.update_available),
                            "latest_ref": update.map_or("", |info| info.latest.as_str()),
                            "fit": row.score,
                            "fps": row.fps,
                        })
                    })
                    .collect();
                dump(&json!({ "ports": rows }))
            }
            "get_port" => dump(&self.mcp_port_doc(&self.mcp_row(arguments)?)),
            "verify_port" => dump(&self.mcp_verify(&self.mcp_row(arguments)?)),
            "select_port" => {
                let row = self.mcp_row(arguments)?;
                self.mcp_show(&row.id, cx);
                dump(
                    &json!({"selected": true, "port": row.id, "message": format!("Selected {} in the launcher.", row.name)}),
                )
            }
            "install_port" => {
                let mode = text_arg(arguments, "mode");
                if !matches!(mode.as_str(), "" | "install" | "update" | "reinstall") {
                    return Err("mode must be install, update or reinstall.".to_owned());
                }
                let row = self.mcp_row(arguments)?;
                self.mcp_install(&row, "Install", cx)
            }
            "fix_port" => {
                let row = self.mcp_row(arguments)?;
                self.mcp_install(&row, "Repair", cx)
            }
            "launch_port" => {
                let row = self.mcp_row(arguments)?;
                let no_mods = bool_arg(arguments, "no_mods", false)?;
                if self.is_install_busy() {
                    return Err(
                        "An install or update is running; wait for it to finish.".to_owned()
                    );
                }
                if vl_services::install::session_open() || self.running_port_id().is_some() {
                    return Err("A port is already running.".to_owned());
                }
                if !row.installed {
                    return Err(format!("{} is not installed.", row.name));
                }
                self.mcp_show(&row.id, cx);
                self.launch_port(&row.id, no_mods, cx);
                if !self.tasks.contains_key(&format!("launch:{}", row.id)) {
                    return Err(
                        "Not started: ViceLauncher is asking the player something first."
                            .to_owned(),
                    );
                }
                dump(
                    &json!({"started": true, "port": row.id, "no_mods": no_mods, "message": format!("Launch started for {}.", row.name)}),
                )
            }
            "stop_port" => match self.running_port_id() {
                Some(id) => {
                    self.stop_port(&id, cx);
                    dump(
                        &json!({"stopped": true, "message": "Stop requested for the running port."}),
                    )
                }
                None => dump(&json!({"stopped": false, "message": "No port is running."})),
            },
            "cancel_task" => {
                let installing: Vec<String> = self
                    .ports
                    .rows
                    .iter()
                    .filter(|row| self.is_installing_port(&row.id))
                    .map(|row| row.id.clone())
                    .collect();
                for id in &installing {
                    self.cancel_install_port(id, cx);
                }
                let cancelled = !installing.is_empty();
                dump(
                    &json!({"cancelled": cancelled, "message": if cancelled { "Cancellation requested." } else { "Nothing is in progress." }}),
                )
            }
            "read_console" => {
                let lines = lines_arg(arguments, 2000)?;
                let contains = text_arg(arguments, "contains");
                match vl_services::console::snapshot() {
                    Some(console) => dump(&json!({
                        "running": console.running,
                        "port": console.port_id,
                        "text": tail(console.lines.iter().map(String::as_str), lines, &contains),
                    })),
                    None => dump(
                        &json!({"running": false, "text": "", "note": "No port has run since the launcher opened. Use read_logs."}),
                    ),
                }
            }
            "read_logs" => {
                let lines = lines_arg(arguments, 5000)?;
                let contains = text_arg(arguments, "contains");
                let source = text_arg(arguments, "source").to_ascii_lowercase();
                let (folder, port) = match source.as_str() {
                    "port" => {
                        let row = self.mcp_row(arguments)?;
                        let folder = store::logs_dir(
                            &self.snapshot.local_root,
                            &self.snapshot.settings,
                            &row.id,
                        );
                        (folder, row.id)
                    }
                    "" | "debug" => (
                        vl_services::debug_log::folder(&self.snapshot.local_root),
                        String::new(),
                    ),
                    _ => return Err("source must be debug or port.".to_owned()),
                };
                let files = files_by_age(&folder, if port.is_empty() { 0 } else { 3 });
                match files.first() {
                    Some(file) => dump(
                        &json!({"port": port, "file": file, "files": files.iter().take(10).collect::<Vec<_>>(), "text": tail_file(file, lines, &contains)}),
                    ),
                    None => dump(
                        &json!({"port": port, "file": null, "text": "", "note": "No log file exists yet."}),
                    ),
                }
            }
            "get_console_stats" => match vl_services::console::snapshot() {
                Some(stats) => dump(&json!({
                    "running": stats.running,
                    "port": stats.port_id,
                    "elapsed_seconds": stats.elapsed_seconds,
                    "fps": {"current": stats.fps_current, "average": stats.fps_avg, "median": stats.fps_median, "max": stats.fps_max, "low_1_percent": stats.fps_low1, "low_5_percent": stats.fps_low5, "generated": stats.generated_current, "generated_average": stats.generated_avg},
                    "bands": stats.bands.iter().map(|(label, share)| json!({"band": label, "share": share})).collect::<Vec<_>>(),
                    "cpu_percent": stats.cpu_percent,
                    "gpu_percent": stats.gpu_percent,
                    "ram_used_gb": stats.ram_used_gb,
                    "ram_total_gb": stats.ram_total_gb,
                    "vram_used_gb": stats.vram_used_gb,
                    "vram_total_gb": stats.vram_total_gb,
                    "game_memory_bytes": stats.game_memory_bytes,
                    "warnings": stats.warn_count,
                    "errors": stats.error_count,
                })),
                None => dump(
                    &json!({"running": false, "note": "No port has run since the launcher opened."}),
                ),
            },
            "refresh_ports" => {
                let updates = bool_arg(arguments, "check_updates", true)?;
                self.refresh_ports_live(true, cx);
                if updates {
                    self.spawn_port_update_checks(cx);
                }
                dump(&json!({"started": true, "message": "Port list refresh started."}))
            }
            "get_settings" => dump(&self.mcp_settings_doc()),
            "set_setting" => {
                let key = text_arg(arguments, "key");
                let (stored, mut value) = parse_setting(&key, &text_arg(arguments, "value"))?;
                let secret = stored == "githubToken";
                if secret {
                    // The token is sealed before it reaches settings.json, and never echoed back.
                    value =
                        vl_services::net::github_token_value(value.as_str().unwrap_or_default());
                }
                self.set_setting(stored, value.clone(), cx);
                if self.snapshot.settings.raw(stored).unwrap_or(&Value::Null) != &value {
                    return Err("The setting could not be saved.".to_owned());
                }
                let shown = if secret && !value.is_null() {
                    json!("(saved)")
                } else {
                    value
                };
                dump(&json!({"ok": true, "key": key, "value": shown}))
            }
            other => Err(format!("Unknown tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_checked_before_they_are_saved() {
        assert_eq!(
            parse_setting("show_console", "off"),
            Ok(("showConsole", json!(false)))
        );
        assert_eq!(
            parse_setting("mcp_port", "9000"),
            Ok(("mcpPort", json!(9000)))
        );
        assert_eq!(parse_setting("theme", "Nord"), Ok(("theme", json!("nord"))));
        assert!(parse_setting("theme", "Nord").is_ok());
        assert_eq!(
            parse_setting("github_token", ""),
            Ok(("githubToken", json!("")))
        );
        assert_eq!(
            parse_setting("github_token", "ghp_example123"),
            Ok(("githubToken", json!("ghp_example123")))
        );
        assert!(parse_setting("github_token", "ghp_has a space").is_err());
        for (key, value) in [
            ("show_console", "maybe"),
            ("mcp_port", "80"),
            ("check_interval_minutes", "soon"),
            ("proxy_url", "https://proxy:1"),
            ("cache_folder", "relative"),
            ("theme", "neon"),
            ("gameFolder", "C:\\"),
        ] {
            assert!(parse_setting(key, value).is_err(), "{key}={value}");
        }
    }

    #[test]
    fn tail_filters_before_it_counts() {
        let text = "one\nTwo\nthree\ntwo again";
        assert_eq!(tail(text.lines(), 1, "two"), "two again");
        assert_eq!(tail(text.lines(), 9, "two"), "Two\ntwo again");
        assert_eq!(tail(text.lines(), 2, ""), "three\ntwo again");
    }
}
