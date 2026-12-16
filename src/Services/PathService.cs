using System;
using System.Collections.Generic;
using System.IO;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public static class PathService
{
    private const string ProductFolder = "ViceLauncher";
    private static readonly string[] LegacyFolders = { "GTAVI Port Launcher", "VIPorts" };
    private static readonly HashSet<string> MigratedVolumes = new(StringComparer.OrdinalIgnoreCase);

    private static string _localRoot =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), ProductFolder);

    public static bool IsPortable { get; private set; }

    public static string LocalRoot => _localRoot;

    /// <summary>The shipped resources beside the exe: the Data folder (Recipes, Redist, Saves, fallbacks).</summary>
    public static string Assets => Path.Combine(AppContext.BaseDirectory, "Data");

    /// <summary>A portable copy keeps its data beside the exe; the published zip ships portable.txt.</summary>
    public static void InitPortable(string baseDirectory)
    {
        try
        {
            if (!File.Exists(Path.Combine(baseDirectory, "portable.txt"))) return;

            IsPortable = true;
            _localRoot = Path.Combine(baseDirectory, "data");
        }
        catch
        {
            IsPortable = false;
        }
    }

    /// <summary>Renames the old data folder once, so an existing install keeps its settings and ports.</summary>
    public static void MigrateLocal()
    {
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        foreach (var legacy in LegacyFolders)
        {
            try
            {
                var old = Path.Combine(local, legacy);
                if (Directory.Exists(old) && !Directory.Exists(LocalRoot)) Directory.Move(old, LocalRoot);
            }
            catch
            {
                // if it cannot move, a fresh folder is created and the old one is left alone
            }
        }
    }

    public static string TrackerCache => Path.Combine(LocalRoot, "cache", "tracker.json");
    public static string SettingsFile => Path.Combine(LocalRoot, "settings.json");
    public static string SelfTestLog => Path.Combine(LocalRoot, "selftest.log");

    // The workspace has to live on the game's volume: hardlinks cannot cross volumes.
    public static string Workspace(Settings s)
    {
        if (!string.IsNullOrWhiteSpace(s.WorkspaceRoot)) return s.WorkspaceRoot!;
        var root = GameVolume(s.GameFolder);
        if (root is null) return Path.Combine(LocalRoot, "ports");

        var productRoot = Path.Combine(root, ProductFolder);
        MigrateWorkspace(root, productRoot);
        return Path.Combine(productRoot, "ports");
    }

    /// <summary>False when the workspace would be the game folder, contain it, or be a drive root.</summary>
    public static bool IsWorkspaceSafe(Settings s, out string reason)
    {
        reason = "";
        string ws;
        try { ws = Path.GetFullPath(Workspace(s)).TrimEnd('\\'); }
        catch { reason = "That ports folder path is not valid."; return false; }

        var root = (Path.GetPathRoot(ws) ?? "").TrimEnd('\\');
        if (root.Length > 0 && string.Equals(ws, root, StringComparison.OrdinalIgnoreCase))
        {
            reason = "Pick a folder for ports, not a whole drive.";
            return false;
        }

        if (!string.IsNullOrWhiteSpace(s.GameFolder))
        {
            string game;
            try { game = Path.GetFullPath(s.GameFolder!).TrimEnd('\\'); }
            catch { return true; }

            if (string.Equals(ws, game, StringComparison.OrdinalIgnoreCase))
            {
                reason = "The ports folder cannot be the game folder.";
                return false;
            }

            if (game.StartsWith(ws + "\\", StringComparison.OrdinalIgnoreCase))
            {
                reason = "The ports folder cannot contain the game folder.";
                return false;
            }
        }

        return true;
    }

    private static void MigrateWorkspace(string volumeRoot, string productRoot)
    {
        if (!MigratedVolumes.Add(volumeRoot)) return;

        foreach (var legacy in LegacyFolders)
        {
            try
            {
                var old = Path.Combine(volumeRoot, legacy);
                if (Directory.Exists(old) && !Directory.Exists(productRoot)) Directory.Move(old, productRoot);
            }
            catch
            {
                // a failed rename leaves the old workspace in place; installs re-link when they run
            }
        }
    }

    public static string? GameVolume(string? gameFolder)
    {
        if (string.IsNullOrWhiteSpace(gameFolder)) return null;
        try { return Path.GetPathRoot(Path.GetFullPath(gameFolder)); }
        catch { return null; }
    }

    public static string PortDir(Settings s, string id) => Path.Combine(Workspace(s), id);

    public static string AppDir(Settings s, string id) => Path.Combine(PortDir(s, id), "app");
    public static string GameDir(Settings s, string id) => Path.Combine(PortDir(s, id), "game");
    public static string ArchiveDir(Settings s, string id) => Path.Combine(PortDir(s, id), "archive");
    public static string LogsDir(Settings s, string id) => Path.Combine(PortDir(s, id), "logs");

    public static string[] EnsurePortDirs(Settings s, string id)
    {
        var dirs = new[] { AppDir(s, id), GameDir(s, id), ArchiveDir(s, id), LogsDir(s, id) };
        foreach (var d in dirs) Directory.CreateDirectory(d);
        return dirs;
    }

    public static string EnsureLocal()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(SettingsFile)!);
        Directory.CreateDirectory(Path.GetDirectoryName(TrackerCache)!);
        return LocalRoot;
    }
}
