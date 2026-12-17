using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public static class PortStore
{
    private static readonly JsonSerializerOptions Opts = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        Converters = { new JsonStringEnumConverter() }
    };

    /// <summary>Writes beside the target and swaps, so a crash mid-write cannot truncate the file.</summary>
    internal static void WriteAtomic(string path, string json)
    {
        var tmp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        File.WriteAllText(tmp, json);
        if (!File.Exists(path))
        {
            File.Move(tmp, path);
            return;
        }

        try
        {
            File.Replace(tmp, path, path + ".bak");
        }
        catch (IOException)
        {
            // Some file systems refuse Replace; the copy still beats writing in place.
            File.Copy(tmp, path, true);
            File.Delete(tmp);
        }
    }

    private static T? ReadJson<T>(string path)
    {
        try
        {
            if (!File.Exists(path)) return default;
            var value = JsonSerializer.Deserialize<T>(File.ReadAllText(path), Opts);
            if (value is not null) return value;
            throw new JsonException("empty or null");
        }
        catch (Exception ex)
        {
            try
            {
                PathService.EnsureLocal();
                File.AppendAllText(Path.Combine(PathService.LocalRoot, "crash.log"),
                    DateTime.Now + " could not read " + path + ": " + ex.Message + Environment.NewLine);
            }
            catch { }
            return default;
        }
    }

    private static T WithDefaults<T>(T value) where T : class
    {
        if (value is Settings settings)
        {
            settings.KnownPorts ??= new List<string>();
            settings.DismissedNotices ??= new Dictionary<string, List<string>>();
        }
        if (value is PortState state) state.Snapshot ??= new List<FileStamp>();
        return value;
    }

    /// <summary>A warning card's identity: its kind and words, so an edited warning shows again.</summary>
    public static string NoticeKey(string kind, string title, string detail)
    {
        var bytes = System.Text.Encoding.UTF8.GetBytes(
            (kind ?? "") + "\n" + (title ?? "") + "\n" + (detail ?? ""));
        return Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes))
            .ToLowerInvariant()[..16];
    }

    public static bool NoticeDismissed(Settings s, string id, string kind, string title, string detail)
    {
        if (s.DismissedNotices is null) return false;
        return s.DismissedNotices.TryGetValue(id, out var keys) && keys is not null
               && keys.Contains(NoticeKey(kind, title, detail));
    }

    public static void DismissNotice(Settings s, string id, string kind, string title, string detail)
    {
        s.DismissedNotices ??= new Dictionary<string, List<string>>();
        if (!s.DismissedNotices.TryGetValue(id, out var keys) || keys is null)
            s.DismissedNotices[id] = keys = new List<string>();
        var key = NoticeKey(kind, title, detail);
        if (!keys.Contains(key)) keys.Add(key);
    }

    public static Settings LoadSettings()
    {
        // A bad read used to return defaults, which the next save then wrote over the real settings.
        var settings = ReadJson<Settings>(PathService.SettingsFile);
        if (settings is not null) return WithDefaults(settings);

        var backup = ReadJson<Settings>(PathService.SettingsFile + ".bak");
        if (backup is null) return new Settings();

        // Keep the corrupt file, but out of the way: the next save would move it over the good backup.
        try
        {
            if (File.Exists(PathService.SettingsFile))
                File.Move(PathService.SettingsFile, PathService.SettingsFile + ".broken", true);
        }
        catch { }

        return WithDefaults(backup);
    }

    public static void SaveSettings(Settings s)
    {
        PathService.EnsureLocal();
        WriteAtomic(PathService.SettingsFile, JsonSerializer.Serialize(s, Opts));
    }

    public static PortState LoadState(Settings s, string id)
    {
        var path = Path.Combine(PathService.PortDir(s, id), "state.json");
        var state = ReadJson<PortState>(path) ?? new PortState();
        return WithDefaults(state);
    }

    public static void SaveState(Settings s, string id, PortState state)
    {
        var dir = PathService.PortDir(s, id);
        Directory.CreateDirectory(dir);
        WriteAtomic(Path.Combine(dir, "state.json"), JsonSerializer.Serialize(state, Opts));
    }

    public static Dictionary<string, string> LoadOptions(Settings s, string id) =>
        ReadJson<Dictionary<string, string>>(Path.Combine(PathService.PortDir(s, id), "options.json"))
        ?? new Dictionary<string, string>();

    public static void SaveOptions(Settings s, string id, Dictionary<string, string> options)
    {
        var dir = PathService.PortDir(s, id);
        Directory.CreateDirectory(dir);
        WriteAtomic(Path.Combine(dir, "options.json"), JsonSerializer.Serialize(options, Opts));
    }

    public static List<FlagOption> LoadFlagCache(Settings s, string id) =>
        ReadJson<List<FlagOption>>(Path.Combine(PathService.PortDir(s, id), "flags.json"))
        ?? new List<FlagOption>();

    public static void SaveFlagCache(Settings s, string id, List<FlagOption> flags)
    {
        var dir = PathService.PortDir(s, id);
        Directory.CreateDirectory(dir);
        WriteAtomic(Path.Combine(dir, "flags.json"), JsonSerializer.Serialize(flags, Opts));
    }

    public static bool FlagCacheExists(Settings s, string id) =>
        File.Exists(Path.Combine(PathService.PortDir(s, id), "flags.json"));

    public static bool PortExists(Settings s, string id) =>
        Directory.Exists(PathService.PortDir(s, id));
}
