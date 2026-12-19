using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>A runner the tracker does not list: shipped remotely or added by the user.</summary>
public sealed class RunnerEntry
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Repo { get; set; } = "";
    public string Branch { get; set; } = "main";
    public string Approach { get; set; } = "Custom runner";
    public string[] Gpu { get; set; } = Array.Empty<string>();
    public string Notes { get; set; } = "";

    /// <summary>"linux" when this runner is a native Linux build: listed only there, and rated high.</summary>
    public string Platform { get; set; } = "";

    /// <summary>Carried by a build this launcher's maintainers have checked themselves.</summary>
    public bool Verified { get; set; }

    /// <summary>The fit floor on Linux for a native build; 0 uses the platform default.</summary>
    public int LinuxFit { get; set; }

    // Measured numbers for a runner the tracker does not score, so the row is not blank.
    // Fps is absolute; Render, Story and Stability are 0-1; Percent is the board's 0-100.
    public double Fps { get; set; }
    public double Render { get; set; }
    public double Story { get; set; }
    public double Stability { get; set; }
    public double Percent { get; set; }

    public Recipe Recipe { get; set; } = new();
}

/// <summary>
/// Runners come from three places, later ones winning: the copy shipped next to the exe, the
/// cached remote list, and the user's own additions. A refresh only replaces the remote layer.
/// </summary>
public static class RunnerCatalog
{
    private const string RemoteUrl =
        "https://raw.githubusercontent.com/LuckyHead11/ViceLauncher/main/runners.json";

    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        Converters = { new System.Text.Json.Serialization.JsonStringEnumConverter() }
    };

    private static readonly List<RunnerEntry> Entries = new();
    private static readonly object Gate = new();

    public static string Dir => Path.Combine(PathService.LocalRoot, "runners");
    public static string IndexFile => Path.Combine(Dir, "index.json");
    public static string CacheFile => Path.Combine(PathService.LocalRoot, "cache", "runners.json");

    public static List<RunnerEntry> All()
    {
        lock (Gate) return Entries.ToList();
    }

    public static RunnerEntry? Find(string id)
    {
        lock (Gate) return Entries.FirstOrDefault(e => Id(e).Equals(id, StringComparison.OrdinalIgnoreCase));
    }

    public static bool Has(string id) => Find(id) is not null;

    /// <summary>Rebuilds the merged list from disk. Cheap; call at startup and after edits.</summary>
    public static void Load()
    {
        lock (Gate)
        {
            Entries.Clear();
            Merge(Path.Combine(PathService.Assets, "runners.json"));
            // The save folder ships with this build's recipes: a cached list (often a few minutes
            // behind the repository) must not put a port back on an older one.
            Merge(CacheFile, keepSaveFolder: true, freshCache: CacheIsFresh());
            Merge(IndexFile);
        }
    }

    /// <summary>A list, or one entry written without the list around it (older and hand-made files).</summary>
    internal static List<RunnerEntry> ParseList(string text)
    {
        try
        {
            var list = JsonSerializer.Deserialize<List<RunnerEntry>>(text, Json);
            if (list is not null) return list;
        }
        catch (JsonException)
        {
            // not a list: try the single-entry form below
        }
        var one = JsonSerializer.Deserialize<RunnerEntry>(text, Json);
        return one is null ? new List<RunnerEntry>() : new List<RunnerEntry> { one };
    }

    /// <summary>A cache downloaded after this build's shipped list may carry newer repository links.</summary>
    private static bool CacheIsFresh()
    {
        try
        {
            var shipped = Path.Combine(PathService.Assets, "runners.json");
            return File.Exists(CacheFile) && File.Exists(shipped)
                && File.GetLastWriteTimeUtc(CacheFile) > File.GetLastWriteTimeUtc(shipped);
        }
        catch
        {
            return false;
        }
    }

    private static void Merge(string path, bool keepSaveFolder = false, bool freshCache = false)
    {
        try
        {
            if (!File.Exists(path)) return;
            var list = ParseList(File.ReadAllText(path));
            if (list.Count == 0) return;

            foreach (var entry in list)
            {
                if (entry is null || string.IsNullOrWhiteSpace(entry.Id)) continue;
                if (!SafeId(entry.Id)) continue;

                entry.Name ??= "";
                entry.Repo ??= "";
                entry.Notes ??= "";
                entry.Gpu ??= Array.Empty<string>();
                entry.Recipe ??= new Recipe();
                entry.Recipe.Id = entry.Id;
                entry.Recipe.Flags ??= new List<FlagOption>();
                entry.Recipe.Writable ??= new List<string>();
                entry.Recipe.Run ??= new RunSpec();
                entry.Recipe.Presets ??= new List<LaunchPreset>();
                entry.Recipe.Links ??= new List<RecipeLink>();
                entry.Recipe.Repo ??= "";
                if (string.IsNullOrWhiteSpace(entry.Recipe.Repo)) entry.Recipe.Repo = entry.Repo;
                if (string.IsNullOrWhiteSpace(entry.Recipe.Branch)) entry.Recipe.Branch = entry.Branch;

                var existing = Entries.FindIndex(e => Id(e).Equals(entry.Id, StringComparison.OrdinalIgnoreCase));
                if (existing >= 0)
                {
                    // The save folder is a property of this build's recipe: a remote list that does
                    // not name one must not put the port back on the default guess.
                    var previous = Entries[existing];
                    if (!string.IsNullOrWhiteSpace(previous.Recipe.Saves)
                        && (keepSaveFolder || string.IsNullOrWhiteSpace(entry.Recipe.Saves)))
                        entry.Recipe.Saves = previous.Recipe.Saves;
                    if (keepSaveFolder)
                    {
                        // A cached list is often behind the release, so it must not rename a port
                        // this build ships (CNF-AMD became Larpcity AMD); its numbers and notes
                        // still come through. The install recipe is the one this build was tested
                        // with. A cached remote list (often behind the release) must not put a port
                        // back on an old source: that is how Darner kept its pinned download and
                        // never offered an update.
                        if (!string.IsNullOrWhiteSpace(previous.Name)) entry.Name = previous.Name;
                        // Repository links move (Larpcity to git.larpcity.xyz, Vodka and Larp-AMD to
                        // git.gtahub.st): a stale cached list must not put the old link back, while
                        // a cache downloaded after this build can bring a newer link in.
                        if (freshCache)
                        {
                            if (string.IsNullOrWhiteSpace(entry.Repo)) entry.Repo = previous.Repo;
                            if (string.IsNullOrWhiteSpace(entry.Recipe.Repo)) entry.Recipe.Repo = previous.Recipe.Repo;
                            if (string.IsNullOrWhiteSpace(entry.Recipe.Homepage)) entry.Recipe.Homepage = previous.Recipe.Homepage;
                        }
                        else
                        {
                            if (!string.IsNullOrWhiteSpace(previous.Repo)) entry.Repo = previous.Repo;
                            if (!string.IsNullOrWhiteSpace(previous.Recipe.Repo)) entry.Recipe.Repo = previous.Recipe.Repo;
                            if (!string.IsNullOrWhiteSpace(previous.Recipe.Homepage)) entry.Recipe.Homepage = previous.Recipe.Homepage;
                        }
                        if (previous.Recipe.Links.Count > 0) entry.Recipe.Links = previous.Recipe.Links;
                        if (!string.IsNullOrWhiteSpace(previous.Recipe.Notice.Title) ||
                            !string.IsNullOrWhiteSpace(previous.Recipe.Notice.Text) ||
                            !string.IsNullOrWhiteSpace(previous.Recipe.Notice.Url))
                            entry.Recipe.Notice = previous.Recipe.Notice;
                        entry.Recipe.Source = previous.Recipe.Source;
                        entry.Recipe.Prep = previous.Recipe.Prep;
                        entry.Recipe.Run = previous.Recipe.Run;
                        if (previous.Recipe.Files.Count > 0) entry.Recipe.Files = previous.Recipe.Files;
                        if (previous.Recipe.SetupTools.Count > 0)
                            entry.Recipe.SetupTools = previous.Recipe.SetupTools;
                        if (previous.Recipe.SetupPkgConfig.Count > 0)
                            entry.Recipe.SetupPkgConfig = previous.Recipe.SetupPkgConfig;
                        if (previous.Recipe.Writable.Count > 0)
                            entry.Recipe.Writable = previous.Recipe.Writable;
                        if (previous.Recipe.ShaderPrep.IsConfigured)
                            entry.Recipe.ShaderPrep = previous.Recipe.ShaderPrep;
                        if (previous.Recipe.Flags.Count > 0)
                            entry.Recipe.Flags = previous.Recipe.Flags;
                        if (string.IsNullOrWhiteSpace(entry.Platform))
                            entry.Platform = previous.Platform;
                        if (entry.LinuxFit == 0) entry.LinuxFit = previous.LinuxFit;
                        if (entry.Gpu.Length == 0 && previous.Gpu.Length > 0)
                            entry.Gpu = previous.Gpu;
                    }
                    Entries[existing] = entry;
                }
                else Entries.Add(entry);
            }
        }
        catch
        {
            // a broken list is skipped; the other layers still load
        }
    }

    /// <summary>An id becomes a folder name, so it has to be a plain name.</summary>
    private static bool SafeId(string id) =>
        id.Length is > 0 and <= 64 &&
        id.IndexOfAny(Path.GetInvalidFileNameChars()) < 0 &&
        !id.Contains('\\') && !id.Contains('/') &&
        id is not "." and not ".." &&
        id == id.Trim().TrimEnd('.') &&
        !Reserved.Contains(id.Trim(), StringComparer.OrdinalIgnoreCase);

    private static readonly string[] Reserved =
    {
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"
    };

    private static string Id(RunnerEntry entry) => entry.Id ?? "";

    public static Recipe? TryRecipe(string id)
    {
        var entry = Find(id);
        if (entry is null) return null;

        var recipe = entry.Recipe;
        recipe.Id = entry.Id;
        if (string.IsNullOrWhiteSpace(recipe.Repo)) recipe.Repo = entry.Repo;
        if (string.IsNullOrWhiteSpace(recipe.Branch)) recipe.Branch = entry.Branch;
        return recipe;
    }

    /// <summary>Downloads the maintained list. Failure keeps whatever is cached or shipped.</summary>
    public static async Task<bool> RefreshAsync(CancellationToken ct)
    {
        try
        {
            using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(20) };
            http.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/" + SelfVersion());

            // A timestamp keeps a stale CDN copy from hiding a fresh list.
        var text = await http.GetStringAsync(
            RemoteUrl + "?v=" + DateTimeOffset.UtcNow.ToUnixTimeSeconds(), ct);
            var list = JsonSerializer.Deserialize<List<RunnerEntry>>(text, Json);
            if (list is null) return false;

            Directory.CreateDirectory(Path.GetDirectoryName(CacheFile)!);
            File.WriteAllText(CacheFile, text);
            Load();
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static string SelfVersion() =>
        typeof(RunnerCatalog).Assembly.GetName().Version?.ToString(3) ?? "1.1";

    public static void SaveUserEntry(RunnerEntry entry)
    {
        if (!SafeId(entry.Id)) throw new InvalidOperationException("That name cannot be used as a runner id.");
        var list = ReadUserList();
        var index = list.FindIndex(e => Id(e).Equals(entry.Id, StringComparison.OrdinalIgnoreCase));
        if (index >= 0) list[index] = entry;
        else list.Add(entry);

        Directory.CreateDirectory(Dir);
        WriteAtomic(IndexFile, JsonSerializer.Serialize(list, Json));
        Load();
    }

    public static void RemoveUserEntry(string id)
    {
        var list = ReadUserList();
        list.RemoveAll(e => Id(e).Equals(id, StringComparison.OrdinalIgnoreCase));
        Directory.CreateDirectory(Dir);
        WriteAtomic(IndexFile, JsonSerializer.Serialize(list, Json));
        Load();
    }

    /// <summary>Appends every shipped/user runner not already represented by id or repository.</summary>
    public static void MergeInto(List<Effort> candidates)
    {
        var ids = new HashSet<string>(candidates.Select(e => e.Id), StringComparer.OrdinalIgnoreCase);
        var repos = new HashSet<string>(
            candidates.Select(e => PortWatchClient.RepoKey(e.Repo)).Where(k => k.Length > 0),
            StringComparer.OrdinalIgnoreCase);
        foreach (var runner in All())
        {
            if (string.IsNullOrWhiteSpace(runner.Id) || ids.Contains(runner.Id)) continue;
            var effort = ToEffort(runner);
            var key = PortWatchClient.RepoKey(effort.Repo);
            if (key.Length > 0 && repos.Contains(key)) continue;
            candidates.Add(effort);
            ids.Add(effort.Id);
            if (key.Length > 0) repos.Add(key);
        }
    }

    public static bool IsUserEntry(string id) =>
        ReadUserList().Any(e => Id(e).Equals(id, StringComparison.OrdinalIgnoreCase));

    /// <summary>A runner row: shipped and user runners stay first-class ports beside PortWatch.</summary>
    public static Effort ToEffort(RunnerEntry runner, bool legacy = false, bool fromPortwatch = false)
    {
        var effort = new Effort
        {
            Id = runner.Id,
            Name = string.IsNullOrWhiteSpace(runner.Name) ? runner.Id : runner.Name!,
            Repo = runner.Recipe?.Repo is { Length: > 0 } repo ? repo : runner.Repo ?? "",
            Platform = runner.Platform ?? "",
            LinuxFit = runner.LinuxFit,
            Approach = runner.Approach ?? "",
            Summary = runner.Notes ?? "",
            Gpu = PortWatchClient.NormalizeGpuNames(runner.Gpu),
            Verified = runner.Verified,
            Fps = runner.Fps,
            Render = runner.Render,
            Story = runner.Story,
            Stability = runner.Stability,
            Loads = runner.Fps > 0 ? 1 : 0,
            Boots = runner.Fps > 0 ? 1 : 0,
            Menu = runner.Fps > 0 ? 1 : 0,
            World = runner.Fps > 0 ? 1 : 0,
            Playable = runner.Fps > 0 ? 1 : 0,
            Legacy = legacy,
            FromPortwatch = fromPortwatch
        };
        effort.Percent = runner.Percent > 0 ? runner.Percent : effort.Fps > 0 ? Score.Percent(effort) : 0;
        return effort;
    }

    private static List<RunnerEntry> ReadUserList()
    {
        try
        {
            if (!File.Exists(IndexFile)) return new List<RunnerEntry>();
            return ParseList(File.ReadAllText(IndexFile));
        }
        catch
        {
            return new List<RunnerEntry>();
        }
    }

    private static void WriteAtomic(string path, string text)
    {
        PortStore.WriteAtomic(path, text);
    }
}
