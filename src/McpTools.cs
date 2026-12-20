using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Windows;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

// The Windows side of the MCP tool set. McpServer.cs owns the loopback HTTP/JSON-RPC plumbing and
// calls into here on the UI thread. The Linux client (services/mcp_tools.py) mirrors the same tools.
public partial class MainWindow
{
    private McpServer? _mcpServer;

    private static readonly JsonSerializerOptions McpJson = new()
    {
        WriteIndented = true,
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping
    };

    /// <summary>Start, restart or stop the loopback MCP server to match the settings switch.</summary>
    public bool ApplyMcp()
    {
        if (_settings.McpEnabled)
        {
            var port = _settings.McpPort is >= 1024 and <= 65535 ? _settings.McpPort : 8765;
            _mcpServer ??= new McpServer(McpCallToolOnUi);
            var ok = _mcpServer.Start(port);
            DebugLog.Write("mcp", ok ? "listening on " + _mcpServer.Url
                                      : "could not start on " + _mcpServer.Url + ": " + _mcpServer.LastError);
            _settingsPage?.RefreshMcpStatus(ok);
            return ok;
        }
        if (_mcpServer is not null)
        {
            _mcpServer.Stop();
            _mcpServer = null;
        }
        _settingsPage?.RefreshMcpStatus(false);
        return false;
    }

    private static string Dump(object value) => JsonSerializer.Serialize(value, McpJson);

    private static bool McpOnPath(string exe)
    {
        var path = Environment.GetEnvironmentVariable("PATH") ?? "";
        foreach (var dir in path.Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries))
        {
            try
            {
                if (File.Exists(Path.Combine(dir.Trim().Trim('"'), exe))) return true;
            }
            catch { }
        }
        return false;
    }

    private static string ArgString(JsonElement args, string key, string fallback = "")
    {
        if (args.ValueKind != JsonValueKind.Object || !args.TryGetProperty(key, out var el)) return fallback;
        if (el.ValueKind == JsonValueKind.String) return el.GetString() ?? fallback;
        if (el.ValueKind is JsonValueKind.Number or JsonValueKind.True or JsonValueKind.False) return el.ToString();
        return fallback;
    }

    private static bool ArgBool(JsonElement args, string key, bool fallback)
    {
        if (args.ValueKind != JsonValueKind.Object || !args.TryGetProperty(key, out var el)) return fallback;
        if (el.ValueKind == JsonValueKind.True) return true;
        if (el.ValueKind == JsonValueKind.False) return false;
        if (el.ValueKind == JsonValueKind.String)
        {
            var text = (el.GetString() ?? "").Trim().ToLowerInvariant();
            if (text is "true" or "1" or "yes" or "on") return true;
            if (text is "false" or "0" or "no" or "off" or "") return false;
        }
        throw new ArgumentException("Expected a boolean value.");
    }

    private static int ArgInt(JsonElement args, string key, int fallback)
    {
        if (args.ValueKind != JsonValueKind.Object || !args.TryGetProperty(key, out var el)) return fallback;
        var text = el.ValueKind == JsonValueKind.String ? el.GetString() : el.ToString();
        if (!int.TryParse((text ?? "").Trim(), out var value))
            throw new ArgumentException($"{key} must be a whole number.");
        return value;
    }

    private static string ArgRaw(JsonElement args, string key)
    {
        if (args.ValueKind != JsonValueKind.Object || !args.TryGetProperty(key, out var el)) return "";
        return el.ValueKind == JsonValueKind.String ? el.GetString() ?? "" : el.ToString();
    }

    private PortRow McpFindRow(string portId)
    {
        var wanted = (portId ?? "").Trim().ToLowerInvariant();
        if (wanted.Length == 0) throw new ArgumentException("port_id is required.");
        var row = _rows.FirstOrDefault(r => r.Effort.Id.ToLowerInvariant() == wanted)
                  ?? _rows.FirstOrDefault(r => r.Name.ToLowerInvariant() == wanted)
                  ?? _rows.FirstOrDefault(r => r.Effort.Id.ToLowerInvariant().StartsWith(wanted));
        return row ?? throw new ArgumentException($"Unknown port '{portId}'. Use list_ports to see the ids.");
    }

    private void McpSelectRow(PortRow row)
    {
        if (!_visible.Contains(row))
        {
            SearchBox.Text = "";
            RefreshVisible();
        }
        _restoring = true;
        try { PortList.SelectedItem = row; }
        finally { _restoring = false; }
        LoadPort(row);
    }

    private Dictionary<string, object?> McpStateDoc(string pid)
    {
        var state = PortStore.LoadState(_settings, pid);
        var recipe = RecipeStore.TryLoad(pid);
        var exe = state.Exe ?? "";
        var logsDir = PathService.LogsDir(_settings, pid);
        var logFiles = new List<string>();
        try
        {
            if (Directory.Exists(logsDir))
                logFiles = Directory.GetFiles(logsDir, "*", SearchOption.AllDirectories)
                    .OrderByDescending(File.GetLastWriteTimeUtc).Take(10)
                    .Select(Path.GetFileName).Where(n => n is not null).Select(n => n!).ToList();
        }
        catch { }
        var gameDir = PathService.GameDir(_settings, pid);
        var gameExe = Directory.Exists(gameDir) ? InstallEngine.FindGameExe(gameDir) ?? "" : "";
        return new Dictionary<string, object?>
        {
            ["id"] = pid,
            ["name"] = recipe?.Display ?? "",
            ["repo"] = recipe?.Repo ?? "",
            ["source_type"] = recipe?.Source?.Type ?? "",
            ["asset"] = recipe?.Source?.Asset ?? "",
            ["recipe"] = recipe is not null,
            ["installed"] = state.IsReady,
            ["can_launch"] = state.CanLaunch,
            ["phase"] = state.Phase,
            ["installed_ref"] = state.InstalledRef ?? "",
            ["last_error"] = state.LastError ?? "",
            ["exe"] = exe,
            ["exe_exists"] = exe.Length > 0 && File.Exists(exe),
            ["port_dir"] = PathService.PortDir(_settings, pid),
            ["app_dir"] = PathService.AppDir(_settings, pid),
            ["game_dir"] = gameDir,
            ["logs_dir"] = logsDir,
            ["log_files"] = logFiles,
            ["game_folder"] = _settings.GameFolder ?? "",
            ["game_exe_found"] = gameExe,
            ["runs"] = state.Runs,
            ["playtime_seconds"] = state.PlaytimeSeconds,
            ["last_run_utc"] = state.LastRunUtc?.ToString("o") ?? "",
            ["installed_at"] = state.InstalledAt?.ToString("o") ?? ""
        };
    }

    private List<Dictionary<string, object?>> McpPortRows(string which)
    {
        var list = new List<Dictionary<string, object?>>();
        foreach (var row in _rows)
        {
            var pid = row.Effort.Id;
            var state = PortStore.LoadState(_settings, pid);
            if (which == "installed" && !state.IsReady) continue;
            if (which == "available" && state.IsReady) continue;
            list.Add(new Dictionary<string, object?>
            {
                ["id"] = pid,
                ["name"] = row.Name,
                ["repo"] = row.Effort.Repo,
                ["platform"] = string.IsNullOrEmpty(row.Effort.Platform) ? "windows" : row.Effort.Platform,
                ["installed"] = state.IsReady,
                ["phase"] = state.Phase,
                ["version"] = state.InstalledRef ?? "",
                ["update_available"] = row.NeedsUpdate,
                ["latest_ref"] = row.LatestRef ?? "",
                ["version_line"] = row.VersionLine,
                ["error"] = state.LastError ?? "",
                ["fit"] = row.Effort.Fit,
                ["fps"] = row.Effort.Fps
            });
        }
        return list;
    }

    private Dictionary<string, object?> McpVerify(string pid)
    {
        var state = PortStore.LoadState(_settings, pid);
        var doc = McpStateDoc(pid);
        var recipe = RecipeStore.TryLoad(pid);
        var issues = new List<string>();
        if (recipe is null) issues.Add("No install recipe for this port in this build.");
        var portDir = PathService.PortDir(_settings, pid);
        if (!Directory.Exists(portDir)) issues.Add("The port folder does not exist yet (not installed).");
        if (!string.IsNullOrEmpty(state.LastError)) issues.Add("Last error: " + state.LastError);
        if (state.IsReady && (bool)doc["exe_exists"]! == false)
            issues.Add("Port state is ready but the executable is missing: " + (state.Exe ?? "(empty)"));
        var game = (_settings.GameFolder ?? "").Trim();
        if (game.Length == 0) issues.Add("Game folder is not set in Settings.");
        else if (!Directory.Exists(game)) issues.Add("Game folder does not exist: " + game);
        else if (string.IsNullOrEmpty(doc["game_exe_found"] as string))
            issues.Add("game_scarlett_master.exe was not found in the port's game folder.");
        var changed = new List<string>();
        if (!string.IsNullOrEmpty(state.GameRoot) && state.Snapshot.Count > 0)
        {
            try
            {
                changed = Hardlinker.Verify(state.GameRoot!, state.Snapshot);
                if (changed.Count > 0)
                    issues.Add((changed.Count == 1 ? "1 game file" : $"{changed.Count} game files")
                   + " changed since install: " + string.Join(", ", changed.Take(5)));
            }
            catch (Exception ex)
            {
                issues.Add("Could not verify the game snapshot: " + ex.Message);
            }
        }
        double? freeGb = null;
        try { freeGb = Math.Round(DiskCheck.FreeGb(portDir), 1); }
        catch
        {
            try { freeGb = Math.Round(DiskCheck.FreeGb(Path.GetDirectoryName(portDir) ?? portDir), 1); }
            catch { }
        }
        if (freeGb is not null and < 5)
            issues.Add($"Only {freeGb} GB free on the ports drive; installs need about 12-15 GB.");
        if (freeGb is < 0) freeGb = null;
        return new Dictionary<string, object?>
        {
            ["ok"] = issues.Count == 0,
            ["issues"] = issues,
            ["changed_game_files"] = changed,
            ["free_gb"] = freeGb,
            ["tools"] = new Dictionary<string, object?>
            {
                ["git"] = McpOnPath("git.exe"),
                ["cargo"] = McpOnPath("cargo.exe") || Toolchain.HasCargo
            },
            ["port"] = doc
        };
    }

    private Dictionary<string, object?> McpSettingsDoc()
    {
        var s = _settings;
        var mcp = _mcpServer;
        return new Dictionary<string, object?>
        {
            ["version"] = AppUpdater.Current.ToString(3),
            ["theme"] = s.Theme,
            ["game_folder"] = s.GameFolder ?? "",
            ["workspace_root"] = PathService.Workspace(s),
            ["selected_port"] = s.SelectedPort ?? "",
            ["check_on_start"] = s.CheckOnStart,
            ["check_interval_minutes"] = s.CheckIntervalMinutes,
            ["auto_update_ports"] = s.AutoUpdatePorts,
            ["auto_update_app"] = s.AutoUpdateApp,
            ["show_console"] = s.ShowConsole,
            ["minimise_on_launch"] = s.MinimiseOnLaunch,
            ["session_reports"] = s.SessionReports,
            ["session_screenshots"] = s.SessionScreenshots,
            ["proxy_enabled"] = s.ProxyEnabled,
            ["proxy_url"] = s.ProxyUrl ?? "",
            ["cache_folder"] = s.CacheFolder ?? "",
            ["output_folder"] = s.OutputFolder ?? "",
            ["log_level"] = s.LogLevel,
            ["share_data"] = s.ShareData,
            ["portwatch_migration_done"] = s.PortwatchMigrationDone,
            ["legacy_ports_enabled"] = s.LegacyPortsEnabled,
            ["show_buildwatch_ports"] = s.ShowBuildwatchPorts,
            ["mcp_enabled"] = s.McpEnabled,
            ["mcp_port"] = s.McpPort,
            ["mcp_running"] = mcp?.Running == true,
            ["mcp_url"] = mcp?.Url ?? $"http://127.0.0.1:{(s.McpPort is >= 1024 and <= 65535 ? s.McpPort : 8765)}/mcp"
        };
    }

    private Dictionary<string, object?> McpSetSetting(string key, string raw)
    {
        var s = _settings;
        key = (key ?? "").Trim();
        var text = (raw ?? "").Trim();
        bool Bool() => text.ToLowerInvariant() switch
        {
            "true" or "1" or "yes" or "on" => true,
            "false" or "0" or "no" or "off" or "" => false,
            _ => throw new ArgumentException("Expected a boolean value.")
        };
        int Int()
        {
            if (!int.TryParse(text, out var n)) throw new ArgumentException($"{key} must be a whole number.");
            return n;
        }
        object? value;
        switch (key)
        {
            case "show_console": s.ShowConsole = Bool(); value = s.ShowConsole; break;
            case "auto_update_ports": s.AutoUpdatePorts = Bool(); value = s.AutoUpdatePorts; break;
            case "check_on_start": s.CheckOnStart = Bool(); value = s.CheckOnStart; break;
            case "check_interval_minutes":
                s.CheckIntervalMinutes = Int();
                if (s.CheckIntervalMinutes is < 0 or > 1440)
                    throw new ArgumentException("check_interval_minutes must be between 0 and 1440.");
                value = s.CheckIntervalMinutes;
                break;
            case "minimise_on_launch": s.MinimiseOnLaunch = Bool(); value = s.MinimiseOnLaunch; break;
            case "session_reports": s.SessionReports = Bool(); value = s.SessionReports; break;
            case "session_screenshots": s.SessionScreenshots = Bool(); value = s.SessionScreenshots; break;
            case "proxy_enabled": s.ProxyEnabled = Bool(); value = s.ProxyEnabled; break;
            case "proxy_url":
                if (text.Length > 0 && !AppProxy.IsValid(text))
                    throw new ArgumentException(text.StartsWith("https://", StringComparison.OrdinalIgnoreCase)
                        ? "A https:// proxy address is not supported. Use http://host:port."
                        : "That is not a proxy address. Use http://host:port.");
                s.ProxyUrl = text; value = s.ProxyUrl; break;
            case "cache_folder": s.CacheFolder = text.Length == 0 ? null : text; value = s.CacheFolder ?? ""; break;
            case "output_folder": s.OutputFolder = text.Length == 0 ? null : text; value = s.OutputFolder ?? ""; break;
            case "log_level":
                var level = text.ToLowerInvariant();
                if (level is not ("normal" or "debug" or "trace"))
                    throw new ArgumentException("log_level must be normal, debug or trace.");
                s.LogLevel = level; value = level; break;
            case "theme":
                var theme = text.ToLowerInvariant();
                if (!App.ThemeOptions.Any(o => o.Pref == theme))
                    throw new ArgumentException("theme must be one of: " +
                        string.Join(", ", App.ThemeOptions.Select(o => o.Pref)) + ".");
                s.Theme = theme; value = theme;
                ApplyTheme(theme);
                ApplyWindowTheme();
                if (_effort is not null) BuildDetail();
                break;
            case "mcp_enabled": s.McpEnabled = Bool(); value = s.McpEnabled; break;
            case "mcp_port":
                s.McpPort = Int();
                if (s.McpPort is < 1024 or > 65535)
                    throw new ArgumentException("mcp_port must be between 1024 and 65535.");
                value = s.McpPort;
                break;
            default:
                throw new ArgumentException("Unknown setting key: " + key);
        }
        PortStore.SaveSettings(s);
        if (key is "proxy_enabled" or "proxy_url") AppProxy.Apply(s);
        _settingsPage?.ReloadFromSettings();
        if (key is "mcp_enabled" or "mcp_port") ApplyMcp();
        return new Dictionary<string, object?>
        {
            ["ok"] = true,
            ["key"] = key,
            ["value"] = value,
            ["mcp_running"] = _mcpServer?.Running == true
        };
    }

    private static string? McpNewestLog(string folder, string pattern)
    {
        try
        {
            if (!Directory.Exists(folder)) return null;
            var files = Directory.GetFiles(folder, pattern).Where(File.Exists).ToList();
            return files.Count == 0 ? null : files.OrderByDescending(File.GetLastWriteTimeUtc).First();
        }
        catch { return null; }
    }

    private static string McpTailFile(string path, int lines, string contains)
    {
        string[] all;
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(fs);
            all = reader.ReadToEnd().Replace("\r\n", "\n").Split('\n');
        }
        catch (Exception ex)
        {
            return $"Could not read {path}: {ex.Message}";
        }
        var needle = (contains ?? "").Trim();
        if (needle.Length > 0)
            all = all.Where(l => l.Contains(needle, StringComparison.OrdinalIgnoreCase)).ToArray();
        return string.Join("\n", all.Skip(Math.Max(0, all.Length - Math.Max(1, lines))));
    }

    /// <summary>Run a tool on the UI thread (the MCP HTTP thread calls this) with a 30 s bound.</summary>
    private string McpCallToolOnUi(string name, JsonElement args)
    {
        if (Dispatcher.CheckAccess()) return McpCallTool(name, args);
        var operation = Dispatcher.InvokeAsync(() => McpCallTool(name, args));
        if (!operation.Task.Wait(TimeSpan.FromSeconds(30)))
            throw new TimeoutException("The launcher UI did not answer within 30 seconds.");
        return operation.Task.GetAwaiter().GetResult();
    }

    private string McpCallTool(string name, JsonElement args)
    {
        switch (name)
        {
            case "get_app_state":
                return Dump(new Dictionary<string, object?>
                {
                    ["version"] = AppUpdater.Current.ToString(3),
                    ["os"] = "windows",
                    ["selected_port"] = _effort?.Id ?? "",
                    ["selected_name"] = _effort?.Name ?? "",
                    ["busy"] = _busy,
                    ["running"] = _running,
                    ["installing_id"] = _installingId ?? "",
                    ["console_open"] = _console is not null,
                    ["ports_count"] = _rows.Count,
                    ["game_folder"] = _settings.GameFolder ?? "",
                    ["ports_folder"] = PathService.Workspace(_settings),
                    ["data_folder"] = PathService.LocalRoot,
                    ["mcp_enabled"] = _settings.McpEnabled,
                    ["mcp_url"] = _mcpServer?.Url ?? "",
                    ["mcp_running"] = _mcpServer?.Running == true
                });

            case "list_ports":
            {
                var which = ArgString(args, "filter", "all").ToLowerInvariant();
                if (which is not ("all" or "installed" or "available"))
                    throw new ArgumentException("filter must be all, installed or available.");
                return Dump(new Dictionary<string, object?> { ["ports"] = McpPortRows(which) });
            }

            case "get_port":
            {
                var row = McpFindRow(ArgString(args, "port_id"));
                var doc = McpStateDoc(row.Effort.Id);
                doc["update_available"] = row.NeedsUpdate;
                doc["version_line"] = row.VersionLine;
                doc["latest_ref"] = row.LatestRef ?? "";
                return Dump(doc);
            }

            case "select_port":
            {
                var row = McpFindRow(ArgString(args, "port_id"));
                McpSelectRow(row);
                return Dump(new Dictionary<string, object?>
                {
                    ["selected"] = true,
                    ["port"] = row.Effort.Id,
                    ["message"] = $"Selected {row.Name} in the launcher."
                });
            }

            case "install_port":
            {
                if (_busy) throw new InvalidOperationException("An install or update is already running.");
                if (_running) throw new InvalidOperationException("A port is running; stop it before installing.");
                var row = McpFindRow(ArgString(args, "port_id"));
                var mode = ArgString(args, "mode", "install");
                if (mode is not ("install" or "update" or "reinstall"))
                    throw new ArgumentException("mode must be install, update or reinstall.");
                if (string.IsNullOrWhiteSpace(_settings.GameFolder) || !Directory.Exists(_settings.GameFolder))
                    throw new InvalidOperationException("Set the GTA VI game folder in Settings first.");
                McpSelectRow(row);
                if (_recipe is null) throw new InvalidOperationException($"{row.Name} has no install recipe in this build.");
                if (LinuxOnlyHere(row.Effort))
                    throw new InvalidOperationException("This build is native to Linux; install it with ViceLauncher on Linux.");
                var disk = DiskCheck.Check(_settings, _recipe);
                if (!disk.Ok) throw new InvalidOperationException(disk.Message);
                _ = InstallAsync();
                return Dump(new Dictionary<string, object?>
                {
                    ["started"] = true,
                    ["port"] = row.Effort.Id,
                    ["mode"] = mode,
                    ["message"] = $"Install started in the launcher for {row.Name}."
                });
            }

            case "fix_port":
            {
                if (_busy) throw new InvalidOperationException("An install or update is already running.");
                if (_running) throw new InvalidOperationException("A port is running; stop it before repairing.");
                var row = McpFindRow(ArgString(args, "port_id"));
                if (string.IsNullOrWhiteSpace(_settings.GameFolder) || !Directory.Exists(_settings.GameFolder))
                    throw new InvalidOperationException("Set the GTA VI game folder in Settings first.");
                var state = PortStore.LoadState(_settings, row.Effort.Id);
                if (state.Phase is "Failed" or "Cancelled") state.Phase = "NotInstalled";
                state.LastError = null;
                PortStore.SaveState(_settings, row.Effort.Id, state);
                McpSelectRow(row);
                if (_recipe is null) throw new InvalidOperationException($"{row.Name} has no install recipe in this build.");
                if (LinuxOnlyHere(row.Effort))
                    throw new InvalidOperationException("This build is native to Linux; install it with ViceLauncher on Linux.");
                var disk = DiskCheck.Check(_settings, _recipe);
                if (!disk.Ok) throw new InvalidOperationException(disk.Message);
                _ = InstallAsync();
                return Dump(new Dictionary<string, object?>
                {
                    ["started"] = true,
                    ["port"] = row.Effort.Id,
                    ["action"] = "repair",
                    ["message"] = $"Repair/reinstall started for {row.Name}."
                });
            }

            case "verify_port":
                return Dump(McpVerify(McpFindRow(ArgString(args, "port_id")).Effort.Id));

            case "launch_port":
            {
                if (_busy) throw new InvalidOperationException("An install or update is running; wait for it to finish.");
                if (_running) throw new InvalidOperationException("A port is already running.");
                var row = McpFindRow(ArgString(args, "port_id"));
                var noMods = ArgBool(args, "no_mods", false);
                McpSelectRow(row);
                var state = PortStore.LoadState(_settings, row.Effort.Id);
                if (!state.IsReady || !state.CanLaunch)
                    throw new InvalidOperationException($"{row.Name} is not ready to launch (phase {state.Phase}).");
                if (_recipe is null) throw new InvalidOperationException($"{row.Name} has no launch recipe in this build.");
                if (LinuxOnlyHere(row.Effort))
                    throw new InvalidOperationException("This build is native to Linux; launch it with ViceLauncher on Linux.");
                _ = LaunchAsync(noMods);
                return Dump(new Dictionary<string, object?>
                {
                    ["started"] = true,
                    ["port"] = row.Effort.Id,
                    ["no_mods"] = noMods,
                    ["message"] = $"Launch started for {row.Name}."
                });
            }

            case "stop_port":
                if (!_running)
                    return Dump(new Dictionary<string, object?> { ["stopped"] = false, ["message"] = "No port is running." });
                StopCurrentProcess();
                return Dump(new Dictionary<string, object?>
                {
                    ["stopped"] = true,
                    ["message"] = "Stop requested for the running port."
                });

            case "cancel_task":
            {
                var cancelled = false;
                try { if (_installCts is not null) { _installCts.Cancel(); cancelled = true; } } catch { }
                try { if (_runCts is not null) { _runCts.Cancel(); cancelled = true; } } catch { }
                return Dump(new Dictionary<string, object?>
                {
                    ["cancelled"] = cancelled,
                    ["message"] = cancelled ? "Cancellation requested." : "Nothing is in progress."
                });
            }

            case "read_console":
            {
                var lines = Math.Clamp(ArgInt(args, "lines", 120), 1, 2000);
                var contains = ArgString(args, "contains");
                if (_console is not null)
                    return Dump(new Dictionary<string, object?>
                    {
                        ["console_open"] = true, ["lines"] = lines, ["text"] = _console.TailText(lines, contains)
                    });
                var path = McpNewestLog(DebugLog.Folder, "debug-*.log");
                var text = path is null ? "" : McpTailFile(path, lines, contains);
                if (path is not null && contains.Trim().Length == 0)
                {
                    var filtered = text.Split('\n').Where(l => l.Contains("[console]", StringComparison.Ordinal)).ToList();
                    text = string.Join("\n", filtered.Skip(Math.Max(0, filtered.Count - lines)));
                }
                return Dump(new Dictionary<string, object?>
                {
                    ["console_open"] = false,
                    ["text"] = text,
                    ["note"] = "The console window is not open; showing console lines from the newest debug log."
                });
            }

            case "read_logs":
            {
                var source = ArgString(args, "source", "debug").ToLowerInvariant();
                var lines = Math.Clamp(ArgInt(args, "lines", 120), 1, 5000);
                var contains = ArgString(args, "contains");
                if (source == "port")
                {
                    var row = McpFindRow(ArgString(args, "port_id"));
                    var folder = PathService.LogsDir(_settings, row.Effort.Id);
                    var candidates = new List<string>();
                    try
                    {
                        if (Directory.Exists(folder))
                            candidates = Directory.GetFiles(folder, "*", SearchOption.AllDirectories)
                                .OrderBy(File.GetLastWriteTimeUtc).ToList();
                    }
                    catch { }
                    if (candidates.Count == 0)
                        return Dump(new Dictionary<string, object?>
                        {
                            ["source"] = "port", ["port"] = row.Effort.Id, ["file"] = null, ["text"] = "",
                            ["note"] = "No log file exists for this port yet."
                        });
                    var latest = candidates[^1];
                    return Dump(new Dictionary<string, object?>
                    {
                        ["source"] = "port",
                        ["port"] = row.Effort.Id,
                        ["file"] = latest,
                        ["files"] = candidates.Skip(Math.Max(0, candidates.Count - 10))
                            .Select(Path.GetFileName).Where(n => n is not null).ToList(),
                        ["text"] = McpTailFile(latest, lines, contains)
                    });
                }
                if (source != "debug") throw new ArgumentException("source must be debug or port.");
                var path = McpNewestLog(DebugLog.Folder, "debug-*.log");
                if (path is null)
                    return Dump(new Dictionary<string, object?>
                    {
                        ["source"] = "debug", ["file"] = null, ["text"] = "", ["note"] = "No debug log exists yet."
                    });
                return Dump(new Dictionary<string, object?>
                {
                    ["source"] = "debug", ["file"] = path, ["text"] = McpTailFile(path, lines, contains)
                });
            }

            case "get_console_stats":
                if (_console is null)
                    return Dump(new Dictionary<string, object?>
                        { ["console_open"] = false, ["note"] = "No console window is open." });
                return Dump(new Dictionary<string, object?> { ["console_open"] = true, ["stats"] = _console.Snapshot() });

            case "refresh_ports":
                _ = LoadPortsAsync(true, true);
                if (ArgBool(args, "check_updates", true)) _ = CheckPortUpdatesAsync();
                return Dump(new Dictionary<string, object?>
                    { ["started"] = true, ["message"] = "Port list refresh started." });

            case "get_settings":
                return Dump(McpSettingsDoc());

            case "set_setting":
                return Dump(McpSetSetting(ArgString(args, "key"), ArgRaw(args, "value")));

            default:
                throw new ArgumentException("Unknown tool: " + name);
        }
    }
}
