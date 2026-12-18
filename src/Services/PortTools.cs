using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>Per-port launch presets and free-form environment variables.</summary>
public sealed class PortPrefs
{
    public string ActivePreset { get; set; } = "";
    public List<LaunchPreset> Presets { get; set; } = new();
    public Dictionary<string, string> Env { get; set; } = new();

    /// <summary>Extra arguments for launches without a preset.</summary>
    public string Args { get; set; } = "";

    /// <summary>Warm-up command the user supplied for a port that does not document one.</summary>
    public string ShaderExe { get; set; } = "";
    public string ShaderArgs { get; set; } = "";
}

/// <summary>Everything that is not the install itself: presets, saves, reports, shader warm-up.</summary>
public static class PortTools
{
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        Converters = { new System.Text.Json.Serialization.JsonStringEnumConverter() },
        WriteIndented = true
    };

    public static string OutputRoot(Settings s) =>
        string.IsNullOrWhiteSpace(s.OutputFolder)
            ? Path.Combine(PathService.LocalRoot, "output")
            : s.OutputFolder!;

    public static string ReportsDir(Settings s) => Path.Combine(OutputRoot(s), "reports");
    public static string SaveExportsDir(Settings s) => Path.Combine(OutputRoot(s), "saves");
    public static string SharedSavesDir(Settings s) => Path.Combine(OutputRoot(s), "shared-saves");

    private static string PrefsFile(Settings s, string id) =>
        Path.Combine(PathService.PortDir(s, id), "prefs.json");

    public static PortPrefs LoadPrefs(Settings s, string id)
    {
        try
        {
            var path = PrefsFile(s, id);
            if (File.Exists(path))
            {
                var prefs = JsonSerializer.Deserialize<PortPrefs>(File.ReadAllText(path), Json);
                if (prefs is not null) return prefs;
            }
        }
        catch
        {
            // Keep the broken file instead of overwriting it with defaults on close.
            try
            {
                var path = PrefsFile(s, id);
                if (File.Exists(path)) File.Move(path, path + ".bak", true);
            }
            catch { }
        }

        return new PortPrefs();
    }

    public static void SavePrefs(Settings s, string id, PortPrefs prefs)
    {
        var dir = PathService.PortDir(s, id);
        Directory.CreateDirectory(dir);

        var path = PrefsFile(s, id);
        PortStore.WriteAtomic(path, JsonSerializer.Serialize(prefs, Json));
    }

    /// <summary>Carries the shared save folder across when the output folder is changed.</summary>
    public static void MigrateSharedSaves(string oldRoot, string newRoot)
    {
        try
        {
            var from = Path.Combine(oldRoot, "shared-saves");
            var to = Path.Combine(newRoot, "shared-saves");
            if (!Directory.Exists(from) || Directory.Exists(to)) return;

            Directory.CreateDirectory(Path.GetDirectoryName(to)!);
            Directory.Move(from, to);
        }
        catch
        {
            // a failed move leaves the old folder in place; saves are never lost
        }
    }

    public static LaunchPreset? ActivePreset(Settings s, Recipe recipe, string id)
    {
        var prefs = LoadPrefs(s, id);
        if (!string.IsNullOrWhiteSpace(prefs.ActivePreset))
        {
            var own = prefs.Presets.FirstOrDefault(p =>
                p.Name.Equals(prefs.ActivePreset, StringComparison.OrdinalIgnoreCase));
            if (own is not null) return own;
        }

        return recipe.Presets.FirstOrDefault(p =>
            p.Name.Equals(prefs.ActivePreset, StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>Environment for a launch: documented flags, preset, user variables, log level.</summary>
    public static Dictionary<string, string> LaunchEnv(Settings s, string id, Recipe recipe)
    {
        var env = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        foreach (var flag in recipe.Flags)
        {
            if (flag.Kind != FlagKind.Env || !flag.IsChecked) continue;
            if (string.IsNullOrWhiteSpace(flag.Key)) continue;
            env[flag.Key] = string.IsNullOrWhiteSpace(flag.Value) ? "1" : flag.Value!;
        }

        var preset = ActivePreset(s, recipe, id);

        foreach (var pair in LoadPrefs(s, id).Env) env[pair.Key] = pair.Value;
        if (preset is not null)
            foreach (var pair in preset.Env) env[pair.Key] = pair.Value;

        // The card chosen in Settings, for a port that can pick its own adapter. A value the user set
        // by hand, or a preset's, wins over this.
        if (!string.IsNullOrWhiteSpace(recipe.GpuEnv) && !string.IsNullOrWhiteSpace(s.GpuAdapter)
            && !env.ContainsKey(recipe.GpuEnv))
            env[recipe.GpuEnv] = s.GpuAdapter!;

        if (!s.LogLevel.Equals("normal", StringComparison.OrdinalIgnoreCase) && !env.ContainsKey("RUST_LOG"))
            env["RUST_LOG"] = s.LogLevel;

        // Settings → Cache folder: where the Larp core keeps its shaders and pipelines.
        if (!string.IsNullOrWhiteSpace(s.CacheFolder))
        {
            try { Directory.CreateDirectory(s.CacheFolder!); } catch { }
            env["LARP_CACHE_DIR"] = s.CacheFolder!;
        }

        return env;
    }

    public static string LaunchArgs(Settings s, Recipe recipe, string id)
    {
        var preset = ActivePreset(s, recipe, id);
        var args = preset?.Args;
        if (string.IsNullOrWhiteSpace(args)) args = LoadPrefs(s, id).Args;
        return string.IsNullOrWhiteSpace(args) ? "" : args.Trim();
    }

    /// <summary>The port's own save folder. Shared saves are copied in and out of here, never
    /// written over it directly, so an import for one port cannot wipe another's progress.</summary>
    public static string SaveDir(Settings s, string id, Recipe recipe)
    {
        // A folder the user picked wins over the recipe, so a port that keeps saves somewhere
        // the recipe guessed wrong still works.
        if (s.SaveOverrides is not null && s.SaveOverrides.TryGetValue(id, out var custom)
            && !string.IsNullOrWhiteSpace(custom))
            return Path.GetFullPath(Environment.ExpandEnvironmentVariables(custom.Trim()));

        var relative = string.IsNullOrWhiteSpace(recipe.Saves)
            ? Path.Combine("game", "Saves")
            : recipe.Saves.Trim();

        // %LOCALAPPDATA%\darner\data and friends: many ports keep saves in the user profile,
        // which is outside the port folder. Only commands the recipe names are expanded.
        if (relative.Contains('%'))
            return Path.GetFullPath(ExpandSaveFolder(relative));

        var port = PathService.PortDir(s, id);
        var full = Path.GetFullPath(Path.Combine(port, relative));
        var root = Path.GetFullPath(port).TrimEnd('\\') + "\\";

        // A recipe (or a remote runner) must not point saves outside the port's own folder.
        return full.StartsWith(root, StringComparison.OrdinalIgnoreCase)
            ? full
            : Path.Combine(port, "game", "Saves");
    }

    /// <summary>Resolves the environment tokens a save folder can name, including Documents.</summary>
    public static string ExpandSaveFolder(string pattern)
    {
        var expanded = pattern
            .Replace("%DOCUMENTS%", Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
                StringComparison.OrdinalIgnoreCase)
            .Replace("%USERPROFILE%", Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
                StringComparison.OrdinalIgnoreCase);
        return Environment.ExpandEnvironmentVariables(expanded);
    }

    /// <summary>Other port ids whose save folder resolves to the same absolute path as this one.</summary>
    public static List<string> SaveRootOwners(Settings s, string id, Recipe recipe)
    {
        var owners = new List<string>();
        try
        {
            var target = Path.GetFullPath(SaveDir(s, id, recipe)).TrimEnd('\\', '/').ToLowerInvariant();
            foreach (var other in RecipeStore.AllIds())
            {
                if (other.Equals(id, StringComparison.OrdinalIgnoreCase)) continue;
                var otherRecipe = RecipeStore.TryLoad(other);
                if (otherRecipe is null) continue;
                var root = Path.GetFullPath(SaveDir(s, other, otherRecipe)).TrimEnd('\\', '/').ToLowerInvariant();
                if (root == target) owners.Add(other);
            }
        }
        catch
        {
            // an unresolvable recipe cannot be judged shared
        }
        return owners.Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(x => x, StringComparer.OrdinalIgnoreCase).ToList();
    }

    /// <summary>Copies shared saves into the port before it starts, newest file wins.</summary>
    public static void PullSharedSaves(Settings s, string id, Recipe recipe, Action<string> log)
    {
        if (!s.SharedSaves) return;

        try
        {
            var shared = SharedSavesDir(s);
            var local = SaveDir(s, id, recipe);

            if (!Directory.Exists(shared)) return;
            CopyNewer(shared, local);
            log("Shared saves copied in.");
        }
        catch (Exception ex)
        {
            log("Could not copy shared saves in: " + ex.Message);
        }
    }

    /// <summary>Copies the port's saves back into the shared folder after it exits.</summary>
    public static void PushSharedSaves(Settings s, string id, Recipe recipe, Action<string> log)
    {
        if (!s.SharedSaves) return;

        try
        {
            var shared = SharedSavesDir(s);
            var local = SaveDir(s, id, recipe);

            if (!Directory.Exists(local)) return;
            CopyNewer(local, shared);
            log("Shared saves updated.");
        }
        catch (Exception ex)
        {
            log("Could not copy shared saves back: " + ex.Message);
        }
    }

    private static void CopyNewer(string from, string to)
    {
        Directory.CreateDirectory(to);
        foreach (var file in Directory.EnumerateFiles(from, "*", SearchOption.AllDirectories))
        {
            var rel = Path.GetRelativePath(from, file);
            var target = Path.Combine(to, rel);
            var info = new FileInfo(file);
            var existing = new FileInfo(target);

            if (existing.Exists && existing.LastWriteTimeUtc >= info.LastWriteTimeUtc) continue;

            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            File.Copy(file, target, true);
            File.SetLastWriteTimeUtc(target, info.LastWriteTimeUtc);
        }
    }

    public static string WriteRunReport(Settings s, string id, string name, int exitCode,
                                        TimeSpan elapsed, string command, IDictionary<string, string> env,
                                        string classification, string tail)
    {
        try
        {
            var dir = ReportsDir(s);
            Directory.CreateDirectory(dir);
            var safe = new string(id.Select(c => Path.GetInvalidFileNameChars().Contains(c) ? '_' : c).ToArray());
            var path = Path.Combine(dir, $"{safe}-{DateTime.Now:yyyyMMdd-HHmmss}.txt");

            var text = new StringBuilder();
            text.AppendLine(name + " — run report");
            text.AppendLine("when:       " + DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss"));
            text.AppendLine("exit code:  " + exitCode);
            text.AppendLine("ran for:    " + elapsed.TotalSeconds.ToString("0") + " s");
            text.AppendLine("result:     " + classification);
            text.AppendLine("command:    " + command);
            if (env.Count > 0)
            {
                text.AppendLine("environment (may contain values you typed into a preset):");
                foreach (var pair in env.OrderBy(p => p.Key, StringComparer.OrdinalIgnoreCase))
                    text.AppendLine("  " + pair.Key + "=" + pair.Value);
            }

            text.AppendLine();
            text.AppendLine("last output:");
            text.AppendLine(tail);
            File.WriteAllText(path, text.ToString());
            return path;
        }
        catch
        {
            return "";
        }
    }

    public static string ExportSaves(Settings s, string id, Recipe recipe)
    {
        var dir = SaveDir(s, id, recipe);
        if (!Directory.Exists(dir)) throw new InvalidOperationException("There are no saves to export yet.");

        var target = SaveExportsDir(s);
        Directory.CreateDirectory(target);
        var zip = Path.Combine(target, $"{id}-{DateTime.Now:yyyyMMdd-HHmmss-fff}.zip");

        if (File.Exists(zip)) File.Delete(zip);
        ZipFile.CreateFromDirectory(dir, zip, CompressionLevel.Optimal, false);
        return zip;
    }

    /// <summary>Replaces the port's saves with a zip or folder. Returns the backup it made first.</summary>
    public static string ImportSaves(Settings s, string id, Recipe recipe, string source, Action<string> log)
    {
        var dir = SaveDir(s, id, recipe);
        var backup = "";

        if (Directory.Exists(dir) && Directory.EnumerateFileSystemEntries(dir).Any())
            backup = ExportSaves(s, id, recipe);

        if (Path.GetFullPath(source).TrimEnd('\\').Equals(Path.GetFullPath(dir).TrimEnd('\\'),
                StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("That is the save folder itself.");

        Directory.CreateDirectory(dir);

        // An import replaces the slot, it does not merge into it.
        foreach (var entry in Directory.GetFileSystemEntries(dir))
        {
            try { FsUtil.DeleteTree(entry); } catch { }
        }

        if (Directory.Exists(source))
        {
            foreach (var file in Directory.EnumerateFiles(source, "*", SearchOption.AllDirectories))
            {
                var rel = Path.GetRelativePath(source, file);
                var target = Path.Combine(dir, rel);
                Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                File.Copy(file, target, true);
            }
        }
        else if (File.Exists(source))
        {
            // An archive may wrap everything in one "saves" folder (the pre-made saves do); drop
            // that level so the game finds its save files at the top. Any other single folder is
            // part of the save and is kept, or a save with one profile would be flattened away.
            var temp = Path.Combine(Path.GetTempPath(), "vl-saves-" + Guid.NewGuid().ToString("N"));
            try
            {
                Directory.CreateDirectory(temp);
                using (var archive = ZipFile.OpenRead(source))
                    archive.ExtractToDirectory(temp, true);

                var top = Directory.GetFileSystemEntries(temp);
                // A pre-made archive wraps its files in one "saves" folder. Strip that level only
                // when the save folder is itself named saves; a profile folder keeps it, or a
                // restore would put the save files beside the profile instead of inside it.
                var destIsSaves = Path.GetFileName(dir.TrimEnd('\\'))
                    .Equals("saves", StringComparison.OrdinalIgnoreCase);
                var from = destIsSaves && top.Length == 1 && Directory.Exists(top[0])
                           && Path.GetFileName(top[0]).Equals("saves", StringComparison.OrdinalIgnoreCase)
                    ? top[0]
                    : temp;
                CopyTree(from, dir);
            }
            finally
            {
                try { if (Directory.Exists(temp)) Directory.Delete(temp, true); } catch { }
            }
        }
        else
        {
            throw new InvalidOperationException("That file or folder does not exist.");
        }

        log("Saves imported into " + dir + (backup.Length > 0 ? "; previous saves saved to " + backup : "."));
        return backup;
    }

    public static (string Exe, string Args) ShaderCommand(Settings s, string id, Recipe recipe)
    {
        if (recipe.ShaderPrep.IsConfigured)
            return (recipe.ShaderPrep.Exe, recipe.ShaderPrep.Args);

        var prefs = LoadPrefs(s, id);
        return (prefs.ShaderExe, prefs.ShaderArgs);
    }

    /// <summary>Re-links game files that went missing, without touching the port's own files.</summary>
    public static async Task<LinkResult> RepairAsync(Settings s, string id, Recipe recipe,
                                                     PortState state, Action<string> log, CancellationToken ct)
    {
        var gameRoot = s.GameFolder;
        if (string.IsNullOrWhiteSpace(gameRoot) || !Directory.Exists(gameRoot))
            throw new InvalidOperationException("Set the game folder first.");

        var gameDir = PathService.GameDir(s, id);
        Directory.CreateDirectory(gameDir);

        var result = await Task.Run(() => Hardlinker.Link(gameRoot!, gameDir, recipe.Writable, null, ct), ct);
        state.Snapshot = Hardlinker.Snapshot(gameRoot!);
        PortStore.SaveState(s, id, state);

        log($"Repair: linked {result.Linked} missing file(s), copied {result.Copied}, skipped {result.Skipped}.");
        return result;
    }

    private static void CopyTree(string from, string to)
    {
        foreach (var file in Directory.EnumerateFiles(from, "*", SearchOption.AllDirectories))
        {
            var rel = Path.GetRelativePath(from, file);
            var target = Path.Combine(to, rel);
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            File.Copy(file, target, true);
        }
    }

    public static async Task<int> PrepareShadersAsync(Settings s, string id, Recipe recipe,
                                                      Action<string> log, CancellationToken ct,
                                                      Action<System.Diagnostics.Process>? started = null)
    {
        var (exePath, args) = ShaderCommand(s, id, recipe);
        if (string.IsNullOrWhiteSpace(exePath))
            throw new InvalidOperationException(
                "No warm-up command is known for this port. Set one under Shaders if the port documents it.");

        var exe = InstallEngine.ResolvePath(s, id, exePath);
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe))
            throw new InvalidOperationException("The shader warm-up program is missing from this install.");

        var env = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        if (recipe.ShaderPrep.IsConfigured)
        {
            foreach (var line in recipe.ShaderPrep.Env.Split('\n', StringSplitOptions.RemoveEmptyEntries))
            {
                var at = line.IndexOf('=');
                if (at > 0) env[line[..at].Trim()] = line[(at + 1)..].Trim();
            }
        }

        args = args.Replace("{game}", s.GameFolder ?? "", StringComparison.OrdinalIgnoreCase)
                   .Replace("{port}", PathService.PortDir(s, id), StringComparison.OrdinalIgnoreCase);

        var code = await Runner.RunAsync(exe, PathService.PortDir(s, id), args, env, log, ct, started);

        // The warm-up leaves its caches beside the installed build, so remember which build they
        // belong to: an update makes them stale and the card can say so.
        if (code == 0)
        {
            var state = PortStore.LoadState(s, id);
            state.ShadersPreparedFor = state.InstalledRef ?? "";
            state.ShadersPreparedAt = DateTime.UtcNow;
            PortStore.SaveState(s, id, state);
        }

        return code;
    }
}
