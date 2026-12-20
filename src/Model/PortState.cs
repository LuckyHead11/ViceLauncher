using System;
using System.Collections.Generic;

namespace ViceLauncher.Model;

public sealed class Settings
{
    public string? GameFolder { get; set; }
    public string? WorkspaceRoot { get; set; }
    public string Theme { get; set; } = "dark";
    /// <summary>Subtle Christmas ornaments; the user can switch them off and they auto-hide from Jan 2.</summary>
    public bool ChristmasDecorations { get; set; } = true;
    /// <summary>Turn off tab, hover and page transition animations.</summary>
    public bool ReduceMotion { get; set; }

    public string? SelectedPort { get; set; }

    /// <summary>The one port pinned to the Play screen; null when the user has not starred one.</summary>
    public string? FavoritePort { get; set; }

    /// <summary>Port ids, newest first. The Play screen shows the first one and its caret the next two.</summary>
    public List<string> RecentPorts { get; set; } = new();

    /// <summary>play, ports or settings: the tab shown when the window opens.</summary>
    public string LastTab { get; set; } = "play";

    /// <summary>play or ports: the tab the launcher opens on, whatever was open last.</summary>
    public string StartTab { get; set; } = "play";

    /// <summary>Minutes between automatic checks; 0 means only when you press Refresh.</summary>
    public int CheckIntervalMinutes { get; set; } = 60;

    /// <summary>Check the tracker and installed ports when the launcher opens.</summary>
    public bool CheckOnStart { get; set; } = true;

    /// <summary>Install a newer build of an installed port as soon as a check finds one.</summary>
    public bool AutoUpdatePorts { get; set; }

    /// <summary>Download and install a newer ViceLauncher without asking.</summary>
    public bool AutoUpdateApp { get; set; }

    /// <summary>Hide the launcher when a port starts.</summary>
    public bool MinimiseOnLaunch { get; set; }

    /// <summary>Open the detached console window with live CPU/RAM/GPU graphs while a port runs.</summary>
    public bool ShowConsole { get; set; } = true;

    /// <summary>Keep a report of every play session: frame times, bands, memory and what the build said.</summary>
    public bool SessionReports { get; set; } = true;

    /// <summary>Take screenshots while a port runs, for the session report.</summary>
    public bool SessionScreenshots { get; set; } = true;

    /// <summary>How often one is taken, in minutes. Fractions work: 0.5 is every 30 seconds.</summary>
    public double SessionShotMinutes { get; set; } = 12;

    /// <summary>Sample CPU, RAM and VRAM during a session and keep their peaks in the report.</summary>
    public bool SessionSystem { get; set; } = true;

    /// <summary>Zip each port's save folder automatically, before a play and/or after it.</summary>
    public bool AutoSaveBackups { get; set; } = true;

    /// <summary>Take an automatic save backup before each play.</summary>
    public bool AutoSaveBefore { get; set; } = true;

    /// <summary>Take an automatic save backup after each session.</summary>
    public bool AutoSaveAfter { get; set; }

    /// <summary>How many automatic backups per port stay in the library.</summary>
    public int AutoSaveKeep { get; set; } = 5;

    /// <summary>Desktop notification when a newly listed port looks strong on this machine.</summary>
    public bool NotifyNewPorts { get; set; } = true;

    /// <summary>Closing the window hides it to the tray; checks and updates keep running.</summary>
    public bool KeepInTray { get; set; }

    /// <summary>One-time Build Watch shutdown migration prompt state.</summary>
    public bool PortwatchMigrationDone { get; set; }
    public bool LegacyPortsEnabled { get; set; }
    public bool HideBuildwatchPorts { get; set; }
    public bool OldPortsResetDone { get; set; }

    /// <summary>Show the saved 2026-12-17 Build Watch ports, deduplicated against PortWatch.</summary>
    public bool ShowBuildwatchPorts { get; set; }

    /// <summary>The disk-space note shown before the first run was read.</summary>
    public bool SeenHardlinkNotice { get; set; }

    /// <summary>Where reports, save exports and other generated files go. Empty means %LOCALAPPDATA%\ViceLauncher\output.</summary>
    public string? OutputFolder { get; set; }

    /// <summary>Where ports keep their cache (LARP_CACHE_DIR). Empty keeps the port's own default.</summary>
    public string? CacheFolder { get; set; }

    /// <summary>Keep one save folder for every port instead of one per port.</summary>
    public bool SharedSaves { get; set; }

    /// <summary>RUST_LOG level handed to Rust ports: normal, debug or trace.</summary>
    public string LogLevel { get; set; } = "normal";

    /// <summary>The graphics card the fit score is worked out for, and the one a port that can pick its own
    /// adapter is told to use. Empty means the best card this PC has loaded.</summary>
    public string? GpuAdapter { get; set; }

    /// <summary>The one-time "leave a star" question was asked, either way.</summary>
    public bool StarAsked { get; set; }

    /// <summary>A repository link that replaces the shipped one, per port: an owner/name pair or a full
    /// URL. Empty means the shipped link.</summary>
    public Dictionary<string, string> RepoOverrides { get; set; } = new();

    /// <summary>A save folder the user chose for a port, replacing the one its recipe names.</summary>
    public Dictionary<string, string> SaveOverrides { get; set; } = new();

    /// <summary>Warning cards dismissed per port, keyed by warning kind and text. A changed warning shows again.</summary>
    public Dictionary<string, List<string>> DismissedNotices { get; set; } = new();

    /// <summary>A release tag the user chose for a port, replacing the recipe's newest/stable rule.
    /// Empty means follow the recipe.</summary>
    public Dictionary<string, string> PortVersions { get; set; } = new();

    /// <summary>The asset the user chose for a port (AMD/NVIDIA, Windows/Linux), by file name. A
    /// release can carry several builds; installs and updates keep picking this one. Empty means the
    /// recipe's own asset rule.</summary>
    public Dictionary<string, string> PortAssets { get; set; } = new();

    /// <summary>Share anonymous counts and reviews with the public board. Null means nobody has asked yet.</summary>
    public bool? ShareData { get; set; }

    /// <summary>The launcher version that last showed the question, so it is asked once per update.</summary>
    public string? ShareAskedVersion { get; set; }

    /// <summary>The random id this install is counted by. Not derived from anything.</summary>
    public string? InstallId { get; set; }

    /// <summary>Where the board answers. Empty means the real one; a test build points it elsewhere.</summary>
    public string? BoardUrl { get; set; }

    /// <summary>Expose the launcher's control surface as a local MCP server for Claude / OpenCode.</summary>
    public bool McpEnabled { get; set; }

    /// <summary>Loopback port for the local MCP server.</summary>
    public int McpPort { get; set; } = 8765;

    /// <summary>Send the launcher's own traffic and its downloads through a proxy.</summary>
    public bool ProxyEnabled { get; set; }

    /// <summary>http://host:port or https://host:port, optionally user:pass@. Empty means none.</summary>
    public string? ProxyUrl { get; set; }

    /// <summary>Height of the port list in pixels; 0 keeps the default. The grip between the two writes it.</summary>
    public double TableHeight { get; set; }

    /// <summary>Ids seen at the last check, so a "new port" really is new.</summary>
    public System.Collections.Generic.List<string> KnownPorts { get; set; } = new();

    public string LastCheckUtc { get; set; } = "";
}

public sealed class FileStamp
{
    public string Rel { get; set; } = "";
    public long Size { get; set; }
    public long Mtime { get; set; }
}

public sealed class PortState
{
    public string Phase { get; set; } = "NotInstalled";
    public string? LastError { get; set; }
    public DateTime? InstalledAt { get; set; }
    public string? GameRoot { get; set; }
    public string? Exe { get; set; }
    public string? WorkDir { get; set; }

    /// <summary>What was installed: a git commit sha, or a release tag.</summary>
    public string? InstalledRef { get; set; }
    public string RefKind { get; set; } = "";

    /// <summary>The installed build whose shaders were last warmed, and when.</summary>
    public string? ShadersPreparedFor { get; set; }
    public DateTime? ShadersPreparedAt { get; set; }

    public List<FileStamp> Snapshot { get; set; } = new();

    /// <summary>How many times this port has been started from the launcher.</summary>
    public int Runs { get; set; }

    /// <summary>Total time this port has run from the launcher, in seconds.</summary>
    public long PlaytimeSeconds { get; set; }

    /// <summary>e.g. "12.4 h", "48 min", or an en dash before the first run.</summary>
    public string PlaytimeText => FormatPlaytime(PlaytimeSeconds);

    public static string FormatPlaytime(long seconds)
    {
        if (seconds < 60) return "\u2013";
        if (seconds < 3600) return $"{seconds / 60} min";
        var hours = seconds / 3600.0;
        return hours < 10 ? $"{hours:0.0} h" : $"{hours:0} h";
    }

    /// <summary>When the launcher last started this port; null when it never has.</summary>
    public DateTime? LastRunUtc { get; set; }

    /// <summary>The "you have run this three times, review it?" question was asked, either way.</summary>
    public bool ReviewAsked { get; set; }

    public bool IsReady => Phase is "Ready" or "Running" or "Stopped";
    public bool CanLaunch => IsReady && !string.IsNullOrEmpty(Exe) && System.IO.File.Exists(Exe);

    /// <summary>
    /// A failed install or update of a port that already works must not take Play away: the old build
    /// is still on disk, and its downloads and checksums fail before anything is written. Only a
    /// failure with nothing runnable behind it is a failed install.
    /// </summary>
    public void FailInstall(string error, string previousPhase)
    {
        LastError = error;
        Phase = previousPhase;
        if (CanLaunch) return;
        Phase = "Failed";
    }
}
