using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>One build a PortWatch tester said a mod worked (or did not work) on.</summary>
public sealed class ModAnswer
{
    public string Build { get; set; } = "";
    public string Name { get; set; } = "";
    public int Yes { get; set; }
    public int N { get; set; }
    public bool Dev { get; set; }

    public double Share => N > 0 ? (double)Yes / N : 0;
    public bool Works => N > 0 && Share >= 0.75;
    public bool Broken => N > 0 && Share <= 0.5;
    /// <summary>Three answers make the site's verdict; one is a developer's word.</summary>
    public bool Confirmed => N >= 3;
}

/// <summary>A mod in PortWatch's catalogue, with the builds testers ran it on.</summary>
public sealed class ModEntry
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Repo { get; set; } = "";
    public string Category { get; set; } = "";
    public string Summary { get; set; } = "";
    public string Lead { get; set; } = "";
    public string Image { get; set; } = "";
    public string Licence { get; set; } = "";
    public string Language { get; set; } = "";
    public int Stars { get; set; }
    public string ReleaseTag { get; set; } = "";
    public DateTime ListedAt { get; set; }
    public List<ModAnswer> Ports { get; set; } = new();

    public string Blurb => string.IsNullOrWhiteSpace(Summary) ? Lead : Summary;

    public ModAnswer? ForBuild(string build) =>
        Ports.FirstOrDefault(p => string.Equals(p.Build, build, StringComparison.OrdinalIgnoreCase));

    /// <summary>Whether this is a mod that can be dropped in, or a launcher/tool/hosted server.</summary>
    public bool IsInstallable => Category is "menus" or "fun" or "hooks" or "graphics" or "fixes" or "multiplayer" or "other";
}

public sealed record ModsResult(List<ModEntry> Mods, DateTime? Updated, bool Offline, string? Error);

/// <summary>
/// PortWatch's mods catalogue (portwatch-vi.xyz/data/mods.json), cached for half an hour and
/// backed by the copy shipped with this build. It carries tester answers per build, which is what
/// decides where a mod may be installed.
/// </summary>
public static class ModsCatalog
{
    private const string Url = "https://portwatch-vi.xyz/data/mods.json";
    private static readonly TimeSpan Fresh = TimeSpan.FromMinutes(30);
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(25) };

    private static string CachePath => Path.Combine(PathService.LocalRoot, "cache", "mods.json");
    private static string FallbackPath => Path.Combine(PathService.Assets, "mods-fallback.json");

    private static ModsResult? _memory;
    private static DateTime _memoryAt;

    public static async Task<ModsResult> LoadAsync(bool force, CancellationToken ct = default)
    {
        if (!force && _memory is not null && DateTime.UtcNow - _memoryAt < Fresh) return _memory;

        PathService.EnsureLocal();
        var cache = CachePath;
        var fresh = File.Exists(cache) && File.GetLastWriteTimeUtc(cache) > DateTime.UtcNow - Fresh;
        if (!force && fresh)
        {
            var cached = ParseSafe(File.ReadAllText(cache), File.GetLastWriteTimeUtc(cache));
            if (cached.Mods.Count > 0) return Remember(cached);
        }

        try
        {
            using var res = await Http.GetAsync(Url, ct);
            res.EnsureSuccessStatusCode();
            var text = await res.Content.ReadAsStringAsync(ct);
            var parsed = ParseSafe(text, DateTime.UtcNow);
            if (parsed.Mods.Count == 0) throw new InvalidOperationException("the catalogue carried no mods");
            Directory.CreateDirectory(Path.GetDirectoryName(cache)!);
            await File.WriteAllTextAsync(cache, text, ct);
            return Remember(parsed);
        }
        catch (Exception ex)
        {
            if (File.Exists(cache))
            {
                var cached = ParseSafe(File.ReadAllText(cache), File.GetLastWriteTimeUtc(cache));
                if (cached.Mods.Count > 0) return Remember(cached with { Offline = true, Error = ex.Message });
            }
            if (File.Exists(FallbackPath))
            {
                var shipped = ParseSafe(File.ReadAllText(FallbackPath), null);
                if (shipped.Mods.Count > 0) return Remember(shipped with { Offline = true, Error = ex.Message });
            }
            return new ModsResult(new List<ModEntry>(), null, true, ex.Message);
        }
    }

    /// <summary>Keep the parsed catalogue for the next tab switch; an offline copy is not kept.</summary>
    private static ModsResult Remember(ModsResult result)
    {
        if (result.Mods.Count > 0 && !result.Offline)
        {
            _memory = result;
            _memoryAt = DateTime.UtcNow;
        }
        return result;
    }

    private static ModsResult ParseSafe(string text, DateTime? updated)
    {
        try { return Parse(text, updated); }
        catch { return new ModsResult(new List<ModEntry>(), updated, false, null); }
    }

    public static ModsResult Parse(string text, DateTime? updated)
    {
        using var doc = JsonDocument.Parse(text.TrimStart('\uFEFF'));
        var root = doc.RootElement;
        if (root.ValueKind != JsonValueKind.Object
            || !root.TryGetProperty("mods", out var mods)
            || mods.ValueKind != JsonValueKind.Array)
            return new ModsResult(new List<ModEntry>(), updated, false, null);

        var list = new List<ModEntry>();
        foreach (var item in mods.EnumerateArray())
        {
            try
            {
                if (item.TryGetProperty("hidden", out _)) continue;
                var id = Str(item, "id");
                if (id.Length == 0) continue;

                var entry = new ModEntry
                {
                    Id = id,
                    Name = Str(item, "name"),
                    Repo = Str(item, "repo"),
                    Category = Str(item, "category"),
                    Lead = "",
                    Summary = ""
                };
                if (item.TryGetProperty("listedAt", out var listed)
                    && listed.ValueKind == JsonValueKind.String
                    && DateTime.TryParse(listed.GetString(), out var listedAt))
                    entry.ListedAt = listedAt;
                if (item.TryGetProperty("gh", out var gh) && gh.ValueKind == JsonValueKind.Object)
                {
                    entry.Summary = Str(gh, "description");
                    entry.Lead = Str(gh, "lead");
                    entry.Image = Str(gh, "image");
                    entry.Licence = Str(gh, "licence");
                    entry.Language = Str(gh, "language");
                    entry.Stars = gh.TryGetProperty("stars", out var stars) && stars.TryGetInt32(out var s) ? s : 0;
                    if (gh.TryGetProperty("release", out var release) && release.ValueKind == JsonValueKind.Object)
                        entry.ReleaseTag = Str(release, "tag");
                }
                if (item.TryGetProperty("releases", out var rels) && rels.ValueKind == JsonValueKind.Array)
                {
                    var first = rels.EnumerateArray().FirstOrDefault();
                    if (first.ValueKind == JsonValueKind.Object && entry.ReleaseTag.Length == 0)
                        entry.ReleaseTag = Str(first, "version");
                }
                if (item.TryGetProperty("works", out var works) && works.ValueKind == JsonValueKind.Array)
                {
                    foreach (var work in works.EnumerateArray())
                    {
                        var build = Str(work, "build");
                        if (build.Length == 0) continue;
                        entry.Ports.Add(new ModAnswer
                        {
                            Build = build,
                            Name = Str(work, "name"),
                            Yes = work.TryGetProperty("yes", out var yes) && yes.TryGetInt32(out var y) ? y : 0,
                            N = work.TryGetProperty("n", out var n) && n.TryGetInt32(out var c) ? c : 0,
                            Dev = work.TryGetProperty("dev", out var dev) && dev.ValueKind == JsonValueKind.True
                        });
                    }
                }
                list.Add(entry);
            }
            catch { }
        }
        return new ModsResult(list, updated, false, null);
    }

    private static string Str(JsonElement element, string key) =>
        element.TryGetProperty(key, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString() ?? ""
            : "";
}

/// <summary>Matching a local port to the build names PortWatch testers answered on.</summary>
public static class ModMatch
{
    public static string[] Builds(string portId) => portId switch
    {
        // LarpCity's AMD release is its own tag; testers also answer on the main cnf build.
        "cnf-amd" => new[] { "larp-amd", "cnf" },
        "gimzzy" => new[] { "gimmzy" },
        _ => new[] { portId }
    };

    public static ModAnswer? AnswerFor(ModEntry mod, string portId, string portName)
    {
        foreach (var build in Builds(portId))
            if (mod.ForBuild(build) is { } hit) return hit;
        var name = (portName ?? "").Trim().ToLowerInvariant();
        return mod.Ports.FirstOrDefault(p => p.Name.Trim().ToLowerInvariant() == name);
    }
}

public sealed class InstalledMod
{
    public string ModId { get; set; } = "";
    public string Name { get; set; } = "";
    public string Version { get; set; } = "";
    public string PortId { get; set; } = "";
    public string Source { get; set; } = "";
    public DateTime InstalledAt { get; set; } = DateTime.UtcNow;
    public List<string> Files { get; set; } = new();

    /// <summary>2 = files are grouped by destination (mods, loader, plugins, scripts, vise) in FileMap.</summary>
    public int LayoutVersion { get; set; } = 1;

    /// <summary>Destination kind -> relative paths under the directory that kind resolves to.</summary>
    public Dictionary<string, List<string>> FileMap { get; set; } = new();
}

public sealed class ModCopyRule
{
    public string Src { get; set; } = "";
    public string Dest { get; set; } = "mods";
    public string? To { get; set; }
}

public sealed class ModVariantRule
{
    public string Src { get; set; } = "";
    public string Dest { get; set; } = "mods";
    public string? To { get; set; }
}

public sealed class ModExtraAssetRule
{
    public string Asset { get; set; } = "";
    public string Dest { get; set; } = "mods";
    public string? To { get; set; }
}

/// <summary>One catalogue mod's install recipe, read from Data/mod-rules.json.</summary>
public sealed class ModRule
{
    public string Kind { get; set; } = "auto";
    public string? Requires { get; set; }
    public List<string>? Families { get; set; }
    public string? Asset { get; set; }
    public Dictionary<string, string>? Assets { get; set; }
    public List<ModCopyRule>? Copy { get; set; }
    public Dictionary<string, ModVariantRule>? Variants { get; set; }
    public List<ModExtraAssetRule>? ExtraAssets { get; set; }
    public List<string>? Replaces { get; set; }
    public bool Overwrite { get; set; }
    public string? Note { get; set; }

    public bool Blocked => Kind is "manual" or "external" or "no-release";
}

/// <summary>
/// Install rules derived from each mod's own README and release layout. They decide the release
/// asset to pick and where its files go per port layout (larp root mods, Vodka mods, MiniXS in
/// LocalAppData, VIctory/darner in LocalAppData, VISE plugins/scripts, and so on).
/// </summary>
public static class ModRules
{
    private static Dictionary<string, ModRule>? _rules;

    private static Dictionary<string, ModRule> Load()
    {
        if (_rules is not null) return _rules;
        var map = new Dictionary<string, ModRule>(StringComparer.OrdinalIgnoreCase);
        try
        {
            var path = Path.Combine(PathService.Assets, "mod-rules.json");
            if (File.Exists(path))
            {
                using var doc = JsonDocument.Parse(File.ReadAllText(path));
                if (doc.RootElement.TryGetProperty("mods", out var mods) && mods.ValueKind == JsonValueKind.Object)
                {
                    var opts = new JsonSerializerOptions
                    {
                        PropertyNameCaseInsensitive = true,
                        PropertyNamingPolicy = JsonNamingPolicy.CamelCase
                    };
                    foreach (var prop in mods.EnumerateObject())
                    {
                        var rule = prop.Value.Deserialize<ModRule>(opts);
                        if (rule is not null) map[prop.Name] = rule;
                    }
                }
            }
        }
        catch { }
        _rules = map;
        return map;
    }

    public static ModRule? For(string modId) => Load().TryGetValue(modId ?? "", out var rule) ? rule : null;

    public static string FamilyLabel(string family) => family switch
    {
        "larp" => "larp / LarpCity",
        "dilih" => "DILIH",
        "vodka" => "Vodka",
        "whiskey" => "Whiskey",
        "minixs" => "MiniXS",
        "shadder" => "SHADDER",
        "victory" => "VIctory",
        "darner" => "Darner",
        "pengvin" => "PengVIn",
        _ => "this port"
    };

    public static bool FamilyAllowed(ModRule? rule, string family) =>
        rule?.Families is null || rule.Families.Count == 0 || rule.Families.Contains(family, StringComparer.OrdinalIgnoreCase);

    public static string BlockedReason(ModRule rule) => rule.Note ?? rule.Kind switch
    {
        "no-release" => "No GitHub release file to download; see the repository.",
        "external" => "This is a separate program or installer, not a mod for a port's mods folder.",
        _ => "This mod has to be installed following its own instructions on GitHub."
    };
}

/// <summary>Where one installed port loads mods from, and where the loaders and VISE live.</summary>
public sealed class ModLayout
{
    public string PortId { get; set; } = "";
    public string Family { get; set; } = "unknown";
    public string PortDir { get; set; } = "";
    public string AppDir { get; set; } = "";
    public string ExeDir { get; set; } = "";
    public string ModsDir { get; set; } = "";
    public string? LoaderDir { get; set; }
    public string ViseDir { get; set; } = "";
    public string VisePluginsDir { get; set; } = "";
    public string ViseScriptsDir { get; set; } = "";
    public bool Dilih { get; set; }

    public bool HasVise => File.Exists(Path.Combine(ViseDir, "vise_core.dll"));
    public bool HasViceHook => File.Exists(Path.Combine(ModsDir, "ViceHook.dll"));
    public bool HasKerosene => File.Exists(Path.Combine(ModsDir, "Kerosene.asi"));

    /// <summary>The directory a <c>dest</c> name from the rules resolves to. Null when not available.</summary>
    public string? DirFor(string dest)
    {
        switch ((dest ?? "").ToLowerInvariant())
        {
            case "mods": return ModsDir;
            case "exemods": return LoaderDir is null ? ModsDir : Path.Combine(LoaderDir, "mods");
            case "loader": return LoaderDir;
            case "plugins": return VisePluginsDir;
            case "scripts": return ViseScriptsDir;
            case "vise": return ViseDir;
            default: return null;
        }
    }

    /// <summary>Directories the pre-2.4.7 installer used for this port's mods.</summary>
    public IEnumerable<string> LegacyModsDirs()
    {
        yield return Path.Combine(AppDir, "bin", "mods");
        yield return Path.Combine(AppDir, "mods");
        yield return Path.Combine(AppDir, "game", "mods");
    }

    public static ModLayout For(Settings settings, string portId)
    {
        var app = PathService.AppDir(settings, portId);
        var portDir = PathService.PortDir(settings, portId);
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var layout = new ModLayout
        {
            PortId = portId, AppDir = app, PortDir = portDir, Family = "unknown",
            ExeDir = app, ModsDir = Path.Combine(app, "mods")
        };
        var id = (portId ?? "").ToLowerInvariant();
        var gameDir = Path.Combine(portDir, "game");
        string? exeDir = null;
        string? modsDir = null;
        string? loaderDir = null;
        var family = "unknown";

        if (id == "pengvin")
        {
            // PengVIn has its own native .so mod loader and builds its mods from source.
            var data = Environment.GetEnvironmentVariable("XDG_DATA_HOME");
            if (string.IsNullOrWhiteSpace(data))
                data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".local", "share");
            exeDir = app;
            family = "pengvin";
            modsDir = Path.Combine(data, "PengVIn", "mods");
        }
        else if (File.Exists(Path.Combine(app, "bin", "larp.exe")))
        {
            exeDir = Path.Combine(app, "bin");
            family = id == "larp-dilih" || File.Exists(Path.Combine(app, "dilih-stable.exe")) ? "dilih" : "larp";
            modsDir = Path.Combine(app, "mods");
            loaderDir = exeDir;
        }
        else if (File.Exists(Path.Combine(app, "vodka.exe")))
        {
            exeDir = app; family = "vodka"; modsDir = Path.Combine(app, "mods"); loaderDir = app;
        }
        else if (File.Exists(Path.Combine(app, "whiskey.exe")))
        {
            exeDir = app; family = "whiskey"; modsDir = Path.Combine(app, "mods"); loaderDir = app;
        }
        else if (File.Exists(Path.Combine(app, "MiniXS.exe")))
        {
            exeDir = app; family = "minixs"; modsDir = Path.Combine(local, "larp", "mods");
        }
        else if (Directory.Exists(Path.Combine(app, "engine")) &&
                 Directory.EnumerateFiles(Path.Combine(app, "engine"), "*.exe", SearchOption.TopDirectoryOnly).Any())
        {
            exeDir = Path.Combine(app, "engine"); family = "shadder";
            modsDir = Path.Combine(exeDir, "mods"); loaderDir = exeDir;
        }
        else if (File.Exists(Path.Combine(gameDir, "darner.exe")))
        {
            exeDir = gameDir; family = "darner"; modsDir = Path.Combine(local, "darner", "mods");
        }
        else if (FindVictoryExe(portDir, app) is { } victoryExe)
        {
            exeDir = Path.GetDirectoryName(victoryExe); family = "victory";
            modsDir = Path.Combine(local, "victory", "mods");
        }
        else if (id.Contains("darner"))
        {
            exeDir = Directory.Exists(gameDir) ? gameDir : app; family = "darner";
            modsDir = Path.Combine(local, "darner", "mods");
        }
        else if (id.Contains("victory") || id.Contains("foxhound") || id.Contains("dexnom") ||
                 id.Contains("oceandrive") || id.Contains("revictory"))
        {
            exeDir = Directory.Exists(gameDir) ? gameDir : app; family = "victory";
            modsDir = Path.Combine(local, "victory", "mods");
        }
        else if (id == "minixs" || id.StartsWith("minixs"))
        {
            exeDir = app; family = "minixs"; modsDir = Path.Combine(local, "larp", "mods");
        }
        else if (File.Exists(Path.Combine(app, "larp.exe")))
        {
            exeDir = app; family = "larp"; modsDir = Path.Combine(app, "mods"); loaderDir = app;
        }
        else if (id == "cnf" || id.StartsWith("cnf") || id.Contains("gimzzy") || id.Contains("larp") ||
                 id == "bandaid" || id.Contains("justcity"))
        {
            exeDir = Directory.Exists(Path.Combine(app, "bin")) ? Path.Combine(app, "bin") : app;
            family = id == "larp-dilih" ? "dilih" : "larp";
            modsDir = Path.Combine(app, "mods");
            if (family == "larp") loaderDir = exeDir;
        }
        else
        {
            exeDir = Directory.Exists(Path.Combine(app, "bin")) ? Path.Combine(app, "bin") : app;
            modsDir = Path.Combine(app, "mods");
        }

        layout.Family = family;
        layout.ExeDir = exeDir ?? app;
        layout.ModsDir = modsDir ?? Path.Combine(app, "mods");
        layout.LoaderDir = loaderDir;
        layout.Dilih = family == "dilih";
        var dilihVise = Path.Combine(app, "bin", "vise");
        layout.ViseDir = family == "dilih" && Directory.Exists(dilihVise) ? dilihVise : layout.ExeDir;
        layout.VisePluginsDir = Path.Combine(layout.ViseDir, "plugins");
        layout.ViseScriptsDir = Path.Combine(layout.ViseDir, "scripts");
        return layout;
    }

    private static string? FindVictoryExe(string portDir, string app)
    {
        var candidates = new[]
        {
            Path.Combine(app, "target", "foxhound-windows-x64", "Foxhound.exe"),
            Path.Combine(app, "target", "foxhound-windows-x64", "foxhound.exe"),
            Path.Combine(portDir, "runtime", "victory-play.exe"),
            Path.Combine(portDir, "runtime", "victory.exe"),
            Path.Combine(portDir, "game", "victory.exe"),
            Path.Combine(portDir, "game", "Foxhound.exe"),
            Path.Combine(portDir, "game", "foxhound.exe"),
            Path.Combine(portDir, "game", "OceanDrive.exe"),
            Path.Combine(portDir, "game", "revictory.exe"),
            Path.Combine(app, "victory.exe"),
            Path.Combine(app, "revictory.exe"),
            Path.Combine(app, "Foxhound.exe"),
            Path.Combine(app, "OceanDrive.exe")
        };
        return candidates.FirstOrDefault(File.Exists);
    }
}

/// <summary>
/// Installs a mod into a port's mods folder (and, when its README says so, its loader folder or
/// VISE plugins/scripts folders). Rules come from Data/mod-rules.json; the files written are
/// recorded by destination so Remove can take exactly those away and an incomplete install can be
/// detected. Packages without a rule fall back to their release layout.
/// </summary>
public static class ModInstaller
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(180) };

    private static string ManifestPath => Path.Combine(PathService.LocalRoot, "mods", "installed.json");

    private static List<InstalledMod>? _installed;
    private static DateTime _installedAt;

    public static List<InstalledMod> Installed()
    {
        try
        {
            if (!File.Exists(ManifestPath))
            {
                _installed = new List<InstalledMod>();
                _installedAt = DateTime.MinValue;
                return _installed;
            }
            var stamp = File.GetLastWriteTimeUtc(ManifestPath);
            if (_installed is not null && stamp == _installedAt) return _installed;
            var text = File.ReadAllText(ManifestPath);
            _installed = JsonSerializer.Deserialize<List<InstalledMod>>(text) ?? new List<InstalledMod>();
            _installedAt = stamp;
            return _installed;
        }
        catch { return _installed ?? new List<InstalledMod>(); }
    }

    private static void Save(List<InstalledMod> mods)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(ManifestPath)!);
        // Written beside and moved over: a crash mid-write must not lose every installed record.
        var tmp = ManifestPath + ".tmp";
        File.WriteAllText(tmp, JsonSerializer.Serialize(mods, new JsonSerializerOptions { WriteIndented = true }));
        File.Move(tmp, ManifestPath, true);
        _installed = mods;
        _installedAt = File.GetLastWriteTimeUtc(ManifestPath);
    }

    public static int CountForPort(string portId)
    {
        if (string.Equals(portId, "pengvin", StringComparison.OrdinalIgnoreCase))
        {
            var dir = ModLayout.For(new Settings(), portId).ModsDir;
            try
            {
                if (!Directory.Exists(dir)) return 0;
                var count = 0;
                foreach (var file in Directory.EnumerateFiles(dir, "*.so")) count++;
                foreach (var folder in Directory.EnumerateDirectories(dir))
                {
                    if (Path.GetFileName(folder).StartsWith('.')) continue;
                    if (File.Exists(Path.Combine(folder, "mod.toml"))) count++;
                }
                return count;
            }
            catch { return 0; }
        }
        return Installed().Count(m => string.Equals(m.PortId, portId, StringComparison.OrdinalIgnoreCase));
    }

    public static bool IsInstalled(string portId, string modId) =>
        Installed().Any(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                             && m.ModId.Equals(modId, StringComparison.OrdinalIgnoreCase));

    /// <summary>The folder the port loads mods from (see ModLayout: larp root, Vodka, MiniXS, VIctory/darner LocalAppData).</summary>
    public static string ModsDir(Settings settings, string portId) => ModLayout.For(settings, portId).ModsDir;

    public static IEnumerable<string> LegacyModsDirs(Settings settings, string portId) =>
        ModLayout.For(settings, portId).LegacyModsDirs();

    public static string FamilyLabel(string family) => ModRules.FamilyLabel(family);

    public sealed record InstallResult(int Files, int Skipped, string Folder, string Version, string Note = "");

    /// <summary>Live progress for a mod install or removal: phase, optional 0-100 percent, and the UI line.</summary>
    public sealed record ModProgress(string Phase, double? Percent, string Detail);

    private sealed record PlannedFile(string SourceAbs, string Dest, string Rel);

    private sealed record ReleaseInfo(string Tag, List<(string Name, string Url, long Size)> Assets);

    private sealed class RpcException : Exception
    {
        public RpcException(string message) : base(message) { }
    }

    /// <summary>Install one catalogue mod from its release into a port. Throws with a readable reason on failure.</summary>
    public static async Task<InstallResult> InstallAsync(Settings settings, ModEntry mod, string portId,
                                                         CancellationToken ct = default,
                                                         IProgress<ModProgress>? progress = null)
    {
        void Report(string detail, double? percent = null, string phase = "Working") =>
            progress?.Report(new ModProgress(phase, percent, detail));

        Report("Preparing " + mod.Name + "…");
        var rule = ModRules.For(mod.Id);
        if (rule is not null && rule.Blocked) throw new InvalidOperationException(ModRules.BlockedReason(rule));
        var layout = ModLayout.For(settings, portId);
        if (layout.Family == "pengvin")
            throw new InvalidOperationException(
                $"PengVIn loads its own native Linux .so mods from {layout.ModsDir} (the Mods page in PengVIn). " +
                "Windows .dll/.asi mods do not work in PengVIn.");
        if (rule is not null && !ModRules.FamilyAllowed(rule, layout.Family))
        {
            var names = string.Join(", ", (rule.Families ?? new List<string>()).Select(ModRules.FamilyLabel));
            throw new InvalidOperationException(
                $"This mod is built for {names} only; {ModRules.FamilyLabel(layout.Family)} is not one of them.");
        }

        var notes = new List<string>();
        var kind = rule?.Kind ?? "auto";

        // Dependencies: install the loader the mod needs so the click actually produces a working mod.
        if (kind == "vise" || rule?.Requires == "vise")
        {
            if (!layout.HasVise)
            {
                Report("Installing the VISE mod loader…");
                await EnsureViseAsync(settings, portId, layout, ct, progress);
                notes.Add("VISE mod loader installed on this port");
            }
        }
        if (rule?.Requires == "vicehook" && !layout.HasViceHook)
        {
            Report("Installing ViceHook…");
            await EnsureViceHookAsync(settings, portId, layout, ct, progress);
            notes.Add("ViceHook installed on this port");
        }
        if (rule?.Requires == "vicehook" && layout.LoaderDir is not null && layout.Family != "minixs" &&
            !File.Exists(Path.Combine(layout.LoaderDir, "xinput1_4.dll")))
        {
            Report("Installing the ViceHook loader…");
            await EnsureViceHookLoaderAsync(layout, ct, progress);
        }
        if (rule?.Requires == "kerosene" && !layout.HasKerosene)
            throw new InvalidOperationException(
                "This is a Kerosene addon: install Kerosene on this port first (Mods > Kerosene), then add this.");
        if (layout.Family == "darner") EnsureDarnerModsSetting();

        Report("Finding the latest release of " + mod.Name + "…");
        var release = await ResolveReleaseAsync(mod, ct);
        var temp = Path.Combine(Path.GetTempPath(), "vice-mod-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            var assetName = kind == "kerosene"
                ? PickKeroseneAsset(release, layout.Family)
                : kind == "vise-bundle"
                    ? PickAsset(release, rule?.Asset ?? "VISE-Runner-Bundle-*-windows-x64.zip")
                    : PickMainAsset(release, rule, layout.Family, mod.Id);
            var asset = release.Assets.FirstOrDefault(a => a.Name.Equals(assetName, StringComparison.OrdinalIgnoreCase));
            if (asset.Name is null) throw new InvalidOperationException($"Release {release.Tag} does not carry {assetName}.");
            var file = Path.Combine(temp, asset.Name);
            Report("Downloading " + asset.Name + "…", null, "Downloading");
            await DownloadToAsync(asset.Url, file, ct, progress, asset.Name);

            var plan = new List<PlannedFile>();
            var preserveExisting = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            if (asset.Name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
            {
                Report("Extracting " + asset.Name + "…", null, "Extracting");
                var root = ExtractedRoot(file, temp);
                if (kind == "auto" && rule?.Requires is null && !layout.HasVise && HasViseShape(root))
                {
                    Report("Installing the VISE mod loader…");
                    await EnsureViseAsync(settings, portId, layout, ct, progress);
                    notes.Add("VISE mod loader installed on this port");
                }
                BuildZipPlan(mod, rule, kind, layout, root, plan, preserveExisting, notes);
            }
            else
            {
                var staged = Path.Combine(temp, "single");
                Directory.CreateDirectory(staged);
                var stagedFile = Path.Combine(staged, asset.Name);
                File.Copy(file, stagedFile, true);
                if (kind == "vise")
                    plan.Add(new PlannedFile(stagedFile, asset.Name.EndsWith(".luau", StringComparison.OrdinalIgnoreCase) ? "scripts" : "plugins", asset.Name));
                else if (kind == "mods" || kind == "auto")
                    plan.Add(new PlannedFile(stagedFile, "mods", asset.Name));
                else if (rule?.Variants is not null)
                    ApplyVariant(rule, layout, staged, plan, stagedFile);
                else throw new InvalidOperationException("That release file is not a zip or a mod file.");
            }

            // Extra release files a mod needs beside its main archive (e.g. local_achievements.pak).
            foreach (var extra in rule?.ExtraAssets ?? new List<ModExtraAssetRule>())
            {
                var extraName = PickAsset(release, extra.Asset);
                var extraInfo = release.Assets.First(a => a.Name.Equals(extraName, StringComparison.OrdinalIgnoreCase));
                var extraFile = Path.Combine(temp, "extra-" + extraName);
                Report("Downloading " + extraName + "…", null, "Downloading");
                await DownloadToAsync(extraInfo.Url, extraFile, ct, progress, extraName);
                plan.Add(new PlannedFile(extraFile, extra.Dest, extra.To ?? extraName));
            }

            if (plan.Count == 0)
                throw new InvalidOperationException("No installable files were found in that release for this port.");

            // Same mod reinstalled: its own previous files are free to replace.
            var replaceIds = new HashSet<string>((rule?.Replaces ?? new List<string>()).Append(mod.Id),
                                                 StringComparer.OrdinalIgnoreCase);
            var installed = Installed();
            var previous = installed.FirstOrDefault(m =>
                m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                && m.ModId.Equals(mod.Id, StringComparison.OrdinalIgnoreCase));
            var replaced = installed.Where(m =>
                m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                && !ReferenceEquals(m, previous) && replaceIds.Contains(m.ModId)).ToList();

            // Only files owned by OTHER mods on the SAME port are protected from overwriting.
            var claimed = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (var other in installed)
            {
                if (!other.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)) continue;
                if (ReferenceEquals(other, previous) || replaceIds.Contains(other.ModId)) continue;
                foreach (var key in KeysOf(other)) claimed[key] = other.ModId;
            }

            var map = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
            var copied = new List<PlannedFile>();
            var skipped = new List<string>();
            var planned = plan.Count;
            for (var i = 0; i < planned; i++)
            {
                var item = plan[i];
                if (i == 0 || i % 8 == 0 || i == planned - 1)
                    Report($"Copying files — {i + 1} of {planned}",
                           planned > 0 ? (i + 1) * 100.0 / planned : 100, "Copying");
                var dir = layout.DirFor(item.Dest);
                if (dir is null)
                    throw new InvalidOperationException(
                        $"This port has no {item.Dest} folder for {Path.GetFileName(item.Rel)}.");
                var rel = NormalizeRel(item.Rel);
                if (rel.Length == 0 || rel.StartsWith("..") || Path.IsPathRooted(rel))
                    throw new InvalidOperationException("The release carries an unsafe file path: " + item.Rel);
                var key = Key(item.Dest, rel);
                var target = Path.Combine(dir, rel.Replace('/', Path.DirectorySeparatorChar));
                if ((preserveExisting.Contains(key) || preserveExisting.Contains(item.Rel)) && File.Exists(target))
                {
                    skipped.Add(rel);
                    continue;
                }
                if (item.Dest == "vise" && rel.Equals("vise.ini", StringComparison.OrdinalIgnoreCase) && File.Exists(target))
                {
                    skipped.Add(rel);
                    continue;
                }
                if (claimed.TryGetValue(key, out var owner) && rule?.Overwrite != true)
                {
                    skipped.Add($"{rel} (owned by {owner})");
                    continue;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                File.Copy(item.SourceAbs, target, true);
                if (!map.TryGetValue(item.Dest, out var list)) map[item.Dest] = list = new List<string>();
                if (!list.Contains(rel, StringComparer.OrdinalIgnoreCase)) list.Add(rel);
                copied.Add(item with { Rel = rel });
            }
            if (copied.Count == 0)
                throw new InvalidOperationException(
                    "Nothing was copied: " + (skipped.Count > 0 ? string.Join("; ", skipped.Take(4)) : "the release had no files for this port."));

            // Kerosene must actually end up with its menu .asi and ViceHook.dll; say so if not.
            if (kind == "kerosene")
            {
                var modFiles = map.TryGetValue("mods", out var mf) ? mf : new List<string>();
                var hasMenu = modFiles.Any(f => f.EndsWith(".asi", StringComparison.OrdinalIgnoreCase) && !f.Contains('/'));
                var hasHook = modFiles.Any(f => f.Equals("ViceHook.dll", StringComparison.OrdinalIgnoreCase));
                if (!hasMenu || !hasHook)
                    throw new InvalidOperationException("The Kerosene package did not contain its menu and ViceHook.dll.");
                if (layout.LoaderDir is not null && layout.Family is not ("minixs" or "victory" or "darner"))
                {
                    var hasLoader = copied.Any(c => c.Dest == "loader" && Path.GetFileName(c.Rel).Equals("xinput1_4.dll", StringComparison.OrdinalIgnoreCase))
                                    || File.Exists(Path.Combine(layout.LoaderDir, "xinput1_4.dll"));
                    if (!hasLoader) throw new InvalidOperationException("The Kerosene package did not contain its xinput1_4.dll loader.");
                }
            }

            // Files dropped by the new version (or written by the old installer to the wrong folder) go away.
            var newKeys = new HashSet<string>(copied.Select(c => Key(c.Dest, c.Rel)), StringComparer.OrdinalIgnoreCase);
            if (previous is not null || replaced.Count > 0)
                Report("Removing old files…", null, "Removing");
            if (previous is not null)
            {
                DeleteFiles(settings, layout, previous, newKeys);
                installed.Remove(previous);
            }
            foreach (var old in replaced)
            {
                DeleteFiles(settings, layout, old, newKeys);
                installed.Remove(old);
            }

            var flat = map.SelectMany(kv => kv.Value.Select(rel => kv.Key + ":" + rel)).ToList();
            var entry = new InstalledMod
            {
                ModId = mod.Id, Name = mod.Name, Version = release.Tag, PortId = portId,
                Source = mod.Repo, InstalledAt = DateTime.UtcNow, LayoutVersion = 2, Files = flat, FileMap = map
            };
            installed.Add(entry);
            Save(installed);
            if (!string.IsNullOrWhiteSpace(rule?.Note)) notes.Insert(0, rule!.Note!);
            Report("Done", 100);
            return new InstallResult(copied.Count, skipped.Count, layout.ModsDir, release.Tag, string.Join(" · ", notes));
        }
        finally
        {
            try { Directory.Delete(temp, true); } catch { }
        }
    }

    public sealed record VerifyResult(bool Ok, string Detail);

    /// <summary>Whether an installed entry's files are still on disk where this port loads them.</summary>
    public static VerifyResult Verify(Settings settings, string portId, InstalledMod entry)
    {
        var layout = ModLayout.For(settings, portId);
        var rule = ModRules.For(entry.ModId);
        if (entry.LayoutVersion < 2)
        {
            // The old installer put everything into app\bin\mods and never wrote the loader or
            // VISE folders. Mods with layout rules have to be reinstalled to work.
            if (rule is not null && (rule.Kind is "kerosene" or "vise-bundle" or "vise" || rule.Requires is not null
                                      || (rule.Copy?.Count ?? 0) > 0 || (rule.Variants?.Count ?? 0) > 0))
                return new VerifyResult(false, "installed by an older version with the wrong layout — reinstall it");
            if (layout.Family is "victory" or "darner" or "minixs")
                return new VerifyResult(false, "installed by an older version into the wrong folder — reinstall it");
            var legacy = layout.LegacyModsDirs().ToList();
            var missing = entry.Files.Count(f => !legacy.Any(d => File.Exists(Path.Combine(d, f.Replace('/', Path.DirectorySeparatorChar)))));
            return missing == 0
                ? new VerifyResult(true, "")
                : new VerifyResult(false, $"{missing} file(s) missing");
        }
        var gone = new List<string>();
        foreach (var kv in entry.FileMap)
        {
            var dir = layout.DirFor(kv.Key);
            if (dir is null) { gone.AddRange(kv.Value); continue; }
            foreach (var rel in kv.Value)
            {
                var full = Path.Combine(dir, rel.Replace('/', Path.DirectorySeparatorChar));
                if (!File.Exists(full)) gone.Add(kv.Key + ":" + rel);
            }
        }
        return gone.Count == 0
            ? new VerifyResult(true, "")
            : new VerifyResult(false, $"{gone.Count} file(s) missing ({string.Join(", ", gone.Take(2))})");
    }

    private static IEnumerable<string> KeysOf(InstalledMod entry)
    {
        if (entry.LayoutVersion >= 2)
        {
            foreach (var kv in entry.FileMap)
                foreach (var rel in kv.Value)
                    yield return Key(kv.Key, rel);
        }
        else
        {
            foreach (var rel in entry.Files)
                yield return Key("mods", rel);
        }
    }

    private static string Key(string dest, string rel) => dest.ToLowerInvariant() + "|" + NormalizeRel(rel).ToLowerInvariant();

    private static string NormalizeRel(string rel) =>
        (rel ?? "").Replace('\\', '/').Trim('/');

    private static string CombineRel(string? first, string second)
    {
        var a = NormalizeRel(first ?? "");
        var b = NormalizeRel(second);
        if (a.Length == 0) return b;
        if (b.Length == 0) return a;
        return a + "/" + b;
    }

    private static void DeleteFiles(Settings settings, ModLayout layout, InstalledMod entry, HashSet<string> keep)
    {
        if (entry.LayoutVersion >= 2)
        {
            foreach (var kv in entry.FileMap)
            {
                var dir = layout.DirFor(kv.Key);
                if (dir is null) continue;
                foreach (var rel in kv.Value)
                {
                    if (keep.Contains(Key(kv.Key, rel))) continue;
                    var full = Path.Combine(dir, rel.Replace('/', Path.DirectorySeparatorChar));
                    TryDeleteFile(full, dir);
                }
            }
            return;
        }
        // Legacy entries: its recorded paths were relative to whichever mods folder the old
        // launcher guessed. Delete them from every old candidate, keeping paths the new plan uses.
        foreach (var dir in layout.LegacyModsDirs().Distinct(StringComparer.OrdinalIgnoreCase))
        {
            foreach (var rel in entry.Files)
            {
                var norm = NormalizeRel(rel);
                if (string.Equals(dir.TrimEnd('\\'), layout.ModsDir.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)
                    && keep.Contains(Key("mods", norm))) continue;
                TryDeleteFile(Path.Combine(dir, norm.Replace('/', Path.DirectorySeparatorChar)), dir);
            }
        }
    }

    private static void TryDeleteFile(string full, string stopAt)
    {
        try
        {
            if (File.Exists(full)) File.Delete(full);
            var root = Path.GetFullPath(stopAt).TrimEnd('\\', '/');
            var dir = Path.GetDirectoryName(Path.GetFullPath(full));
            while (!string.IsNullOrEmpty(dir) && dir.Length > root.Length &&
                   dir.StartsWith(root, StringComparison.OrdinalIgnoreCase))
            {
                if (Directory.Exists(dir) && !Directory.EnumerateFileSystemEntries(dir).Any()) Directory.Delete(dir);
                else break;
                dir = Path.GetDirectoryName(dir);
            }
        }
        catch { }
    }

    /// <summary>Installs a file or zip the user brought, into the port's mods folder.</summary>
    public static InstallResult InstallCustom(Settings settings, string portId, string sourcePath, string name,
                                              IProgress<ModProgress>? progress = null)
    {
        void Report(string detail, double? percent = null, string phase = "Working") =>
            progress?.Report(new ModProgress(phase, percent, detail));
        Report("Preparing the mod file…");
        var layout = ModLayout.For(settings, portId);
        if (layout.Family == "pengvin")
            throw new InvalidOperationException(
                $"PengVIn loads its own native Linux .so mods from {layout.ModsDir} (the Mods page in PengVIn). " +
                "Windows .dll/.asi mods do not work in PengVIn.");
        var folder = layout.ModsDir;
        Directory.CreateDirectory(folder);
        var id = "custom-" + Path.GetFileNameWithoutExtension(sourcePath).ToLowerInvariant();
        var installed = Installed();
        var previous = installed.FirstOrDefault(m =>
            m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
            && m.ModId.Equals(id, StringComparison.OrdinalIgnoreCase));
        var claimed = installed
            .Where(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase))
            .Where(m => !ReferenceEquals(m, previous))
            .SelectMany(KeysOf).ToHashSet(StringComparer.OrdinalIgnoreCase);

        var files = new List<string>();
        var skipped = new List<string>();
        var plan = new List<PlannedFile>();
        string? extractTemp = null;
        try
        {
            if (sourcePath.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
            {
                Report("Extracting " + Path.GetFileName(sourcePath) + "…", null, "Extracting");
                extractTemp = Path.Combine(Path.GetTempPath(), "vice-mod-c-" + Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(extractTemp);
                var root = ExtractedRoot(sourcePath, extractTemp);
                AutoModsPlan(root, plan);
            }
            else
            {
                plan.Add(new PlannedFile(sourcePath, "mods", Path.GetFileName(sourcePath)));
            }
            var total = plan.Count;
            for (var i = 0; i < total; i++)
            {
                var item = plan[i];
                if (i == 0 || i % 8 == 0 || i == total - 1)
                    Report($"Copying files — {i + 1} of {total}", total > 0 ? (i + 1) * 100.0 / total : 100, "Copying");
                var rel = NormalizeRel(item.Rel);
                if (claimed.Contains(Key("mods", rel))) { skipped.Add(rel); continue; }
                var target = Path.Combine(folder, rel.Replace('/', Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                if (!string.Equals(Path.GetFullPath(item.SourceAbs), Path.GetFullPath(target), StringComparison.OrdinalIgnoreCase))
                    File.Copy(item.SourceAbs, target, true);
                files.Add(rel);
            }
            if (files.Count == 0 && skipped.Count == 0) throw new InvalidOperationException("No files found to add.");
            if (previous is not null)
            {
                Report("Removing old files…", null, "Removing");
                DeleteFiles(settings, layout, previous, files.Select(f => Key("mods", f)).ToHashSet(StringComparer.OrdinalIgnoreCase));
                installed.Remove(previous);
            }
            var map = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase) { ["mods"] = files };
            installed.Add(new InstalledMod
            {
                ModId = id, Name = name, Version = "custom", PortId = portId, Source = sourcePath,
                InstalledAt = DateTime.UtcNow, LayoutVersion = 2,
                Files = files.Select(f => "mods:" + f).ToList(), FileMap = map
            });
            Save(installed);
            Report("Done", 100);
            return new InstallResult(files.Count, skipped.Count, folder, "custom");
        }
        finally
        {
            if (extractTemp is not null) try { Directory.Delete(extractTemp, true); } catch { }
        }
    }

    public static Task<InstallResult> InstallCustomAsync(Settings settings, string portId, string sourcePath,
                                                         string name, IProgress<ModProgress>? progress = null,
                                                         CancellationToken ct = default)
        => Task.Run(() => InstallCustom(settings, portId, sourcePath, name, progress), ct);

    public static int Remove(Settings settings, string portId, string modId) =>
        RemoveCore(settings, portId, modId, null, CancellationToken.None);

    public static Task<int> RemoveAsync(Settings settings, string portId, string modId,
                                        IProgress<ModProgress>? progress = null,
                                        CancellationToken ct = default)
        => Task.Run(() => RemoveCore(settings, portId, modId, progress, ct), ct);

    private static int RemoveCore(Settings settings, string portId, string modId,
                                  IProgress<ModProgress>? progress, CancellationToken ct)
    {
        progress?.Report(new ModProgress("Removing", null, "Finding the mod's files…"));
        var installed = Installed();
        var entry = installed.FirstOrDefault(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                                                  && m.ModId.Equals(modId, StringComparison.OrdinalIgnoreCase));
        if (entry is null) return 0;
        var layout = ModLayout.For(settings, portId);
        var targets = new List<(string Full, string Root)>();
        if (entry.LayoutVersion >= 2)
        {
            foreach (var kv in entry.FileMap)
            {
                var dir = layout.DirFor(kv.Key);
                if (dir is null) continue;
                foreach (var rel in kv.Value)
                    targets.Add((Path.Combine(dir, rel.Replace('/', Path.DirectorySeparatorChar)), dir));
            }
        }
        else
        {
            foreach (var dir in layout.LegacyModsDirs().Distinct(StringComparer.OrdinalIgnoreCase))
                foreach (var rel in entry.Files)
                    targets.Add((Path.Combine(dir, NormalizeRel(rel).Replace('/', Path.DirectorySeparatorChar)), dir));
        }

        var total = targets.Count;
        var done = 0;
        var removed = 0;
        var lastReport = DateTime.MinValue;
        void Report(bool force = false)
        {
            if (!force && (DateTime.UtcNow - lastReport).TotalMilliseconds < 90 && done % 32 != 0 && done != total)
                return;
            lastReport = DateTime.UtcNow;
            progress?.Report(new ModProgress("Removing", total > 0 ? done * 100.0 / total : null,
                                             $"Removing files — {done} of {total}"));
        }
        Report(force: true);
        foreach (var (full, stopAt) in targets)
        {
            ct.ThrowIfCancellationRequested();
            if (File.Exists(full)) { TryDeleteFile(full, stopAt); removed++; }
            done++;
            Report();
        }
        installed.Remove(entry);
        Save(installed);
        progress?.Report(new ModProgress("Removing", 100, $"Removed {removed} file(s)"));
        return removed;
    }

    /// <summary>Move the port's mods (and VISE plugin/script folders) aside for one run with no mods.</summary>
    public static List<string> ParkMods(Settings settings, string portId)
    {
        var layout = ModLayout.For(settings, portId);
        var dirs = new List<string> { layout.ModsDir };
        if (layout.HasVise)
        {
            dirs.Add(layout.VisePluginsDir);
            dirs.Add(layout.ViseScriptsDir);
        }
        var parked = new List<string>();
        foreach (var dir in dirs.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            if (!Directory.Exists(dir)) continue;
            var off = dir + ".off";
            try
            {
                if (Directory.Exists(off)) Directory.Delete(off, true);
                Directory.Move(dir, off);
                parked.Add(off);
            }
            catch { }
        }
        return parked;
    }

    /// <summary>Put parked folders back after a run started with no mods.</summary>
    public static void UnparkMods(IEnumerable<string>? parked)
    {
        foreach (var off in parked ?? Enumerable.Empty<string>())
        {
            try
            {
                var dir = off.EndsWith(".off", StringComparison.OrdinalIgnoreCase) ? off[..^4] : null;
                if (dir is not null && Directory.Exists(off) && !Directory.Exists(dir)) Directory.Move(off, dir);
            }
            catch { }
        }
    }

    /// <summary>
    /// Copy the files we installed inside the port folder (loaders, VISE, extra folders) to a
    /// temp stash before a port update deletes and re-extracts its folders. Null when there are none.
    /// </summary>
    public static string? StashPortFiles(Settings settings, string portId)
    {
        var layout = ModLayout.For(settings, portId);
        var portRoot = Path.GetFullPath(layout.PortDir).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        var stash = Path.Combine(Path.GetTempPath(), "vice-mod-stash-" + Guid.NewGuid().ToString("N"));
        var copied = 0;
        try
        {
            foreach (var (full, _) in RecordedFiles(settings, layout))
            {
                var abs = Path.GetFullPath(full);
                if (!abs.StartsWith(portRoot, StringComparison.OrdinalIgnoreCase) || !File.Exists(abs)) continue;
                var dest = Path.Combine(stash, abs[portRoot.Length..]);
                Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                File.Copy(abs, dest, true);
                copied++;
            }
        }
        catch { }
        if (copied == 0) { try { if (Directory.Exists(stash)) Directory.Delete(stash, true); } catch { } return null; }
        return stash;
    }

    public static void RestorePortFiles(Settings settings, string portId, string? stash)
    {
        if (stash is null) return;
        try
        {
            var layout = ModLayout.For(settings, portId);
            foreach (var (full, _) in RecordedFiles(settings, layout))
            {
                if (File.Exists(full)) continue;
                var rel = Path.GetRelativePath(Path.GetFullPath(layout.PortDir), Path.GetFullPath(full));
                if (rel.StartsWith("..", StringComparison.Ordinal)) continue;
                var saved = Path.Combine(stash, rel);
                if (!File.Exists(saved)) continue;
                Directory.CreateDirectory(Path.GetDirectoryName(full)!);
                File.Copy(saved, full, true);
            }
        }
        catch { }
        finally { try { Directory.Delete(stash, true); } catch { } }
    }

    private static IEnumerable<(string Full, string Root)> RecordedFiles(Settings settings, ModLayout layout)
    {
        foreach (var entry in Installed())
        {
            if (!entry.PortId.Equals(layout.PortId, StringComparison.OrdinalIgnoreCase)) continue;
            if (entry.LayoutVersion >= 2)
            {
                foreach (var kv in entry.FileMap)
                {
                    var dir = layout.DirFor(kv.Key);
                    if (dir is null) continue;
                    foreach (var rel in kv.Value)
                        yield return (Path.Combine(dir, rel.Replace('/', Path.DirectorySeparatorChar)), dir);
                }
            }
            else
            {
                foreach (var dir in layout.LegacyModsDirs())
                    foreach (var rel in entry.Files)
                        yield return (Path.Combine(dir, NormalizeRel(rel).Replace('/', Path.DirectorySeparatorChar)), dir);
            }
        }
    }

    // ---------------------------------------------------------------- dependencies

    private static async Task EnsureViseAsync(Settings settings, string portId, ModLayout layout, CancellationToken ct,
                                              IProgress<ModProgress>? progress = null)
    {
        progress?.Report(new ModProgress("Working", null, "Finding the VISE loader release…"));
        var release = await ResolveReleaseAsync(new ModEntry { Repo = "letilav0/VISE" }, ct);
        var name = PickAsset(release, "VISE-Runner-Bundle-*-windows-x64.zip");
        var info = release.Assets.First(a => a.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        var temp = Path.Combine(Path.GetTempPath(), "vice-vise-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            var file = Path.Combine(temp, info.Name);
            progress?.Report(new ModProgress("Downloading", null, "Downloading " + name + "…"));
            await DownloadToAsync(info.Url, file, ct, progress, name);
            progress?.Report(new ModProgress("Extracting", null, "Extracting " + name + "…"));
            var root = ExtractedRoot(file, temp);
            var plan = new List<PlannedFile>();
            ViseBundlePlan(root, plan);
            if (plan.Count == 0) throw new InvalidOperationException("The VISE bundle was empty.");
            Directory.CreateDirectory(layout.ViseDir);
            var map = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
            var installed = Installed();
            var previous = installed.FirstOrDefault(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                                                         && m.ModId.Equals("vise", StringComparison.OrdinalIgnoreCase));
            var claimed = installed.Where(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                                               && !ReferenceEquals(m, previous) && m.ModId != "vise")
                .SelectMany(KeysOf).ToHashSet(StringComparer.OrdinalIgnoreCase);
            var keep = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var item in plan)
            {
                var rel = NormalizeRel(item.Rel);
                var key = Key("vise", rel);
                var target = Path.Combine(layout.ViseDir, rel.Replace('/', Path.DirectorySeparatorChar));
                if (rel.Equals("vise.ini", StringComparison.OrdinalIgnoreCase) && File.Exists(target)) { keep.Add(key); continue; }
                if (claimed.Contains(key)) continue;
                Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                File.Copy(item.SourceAbs, target, true);
                if (!map.TryGetValue("vise", out var list)) map["vise"] = list = new List<string>();
                list.Add(rel);
                keep.Add(key);
            }
            if (previous is not null) { DeleteFiles(settings, layout, previous, keep); installed.Remove(previous); }
            installed.Add(new InstalledMod
            {
                ModId = "vise", Name = "VISE", Version = release.Tag, PortId = portId,
                Source = "letilav0/VISE", InstalledAt = DateTime.UtcNow, LayoutVersion = 2,
                Files = (map.TryGetValue("vise", out var v) ? v : new List<string>()).Select(f => "vise:" + f).ToList(),
                FileMap = map
            });
            Save(installed);
        }
        finally { try { Directory.Delete(temp, true); } catch { } }
    }

    private static async Task EnsureViceHookAsync(Settings settings, string portId, ModLayout layout, CancellationToken ct,
                                                  IProgress<ModProgress>? progress = null)
    {
        progress?.Report(new ModProgress("Working", null, "Finding the ViceHook release…"));
        var release = await ResolveReleaseAsync(new ModEntry { Repo = "ACDevkit/Kerosene" }, ct);
        var name = PickKeroseneAsset(release, layout.Family);
        var info = release.Assets.First(a => a.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        var temp = Path.Combine(Path.GetTempPath(), "vice-hook-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            var file = Path.Combine(temp, info.Name);
            progress?.Report(new ModProgress("Downloading", null, "Downloading " + name + "…"));
            await DownloadToAsync(info.Url, file, ct, progress, name);
            progress?.Report(new ModProgress("Extracting", null, "Extracting " + name + "…"));
            var root = ExtractedRoot(file, temp);
            var hook = Path.Combine(root, "mods", "ViceHook.dll");
            if (!File.Exists(hook)) throw new InvalidOperationException("The ViceHook download did not contain ViceHook.dll.");
            Directory.CreateDirectory(layout.ModsDir);
            File.Copy(hook, Path.Combine(layout.ModsDir, "ViceHook.dll"), true);
            if (layout.LoaderDir is not null && layout.Family is not ("minixs" or "victory" or "darner"))
            {
                var loader = Path.Combine(root, "bin", "xinput1_4.dll");
                if (File.Exists(loader))
                {
                    Directory.CreateDirectory(layout.LoaderDir);
                    File.Copy(loader, Path.Combine(layout.LoaderDir, "xinput1_4.dll"), true);
                }
            }
        }
        finally { try { Directory.Delete(temp, true); } catch { } }
    }

    private static async Task EnsureViceHookLoaderAsync(ModLayout layout, CancellationToken ct,
                                                        IProgress<ModProgress>? progress = null)
    {
        progress?.Report(new ModProgress("Working", null, "Finding the ViceHook loader release…"));
        var release = await ResolveReleaseAsync(new ModEntry { Repo = "ACDevkit/Kerosene" }, ct);
        var name = PickKeroseneAsset(release, layout.Family);
        var info = release.Assets.First(a => a.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        var temp = Path.Combine(Path.GetTempPath(), "vice-hook-l-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            var file = Path.Combine(temp, info.Name);
            progress?.Report(new ModProgress("Downloading", null, "Downloading " + name + "…"));
            await DownloadToAsync(info.Url, file, ct, progress, name);
            progress?.Report(new ModProgress("Extracting", null, "Extracting " + name + "…"));
            var root = ExtractedRoot(file, temp);
            var loader = Path.Combine(root, "bin", "xinput1_4.dll");
            if (File.Exists(loader) && layout.LoaderDir is not null)
            {
                Directory.CreateDirectory(layout.LoaderDir);
                File.Copy(loader, Path.Combine(layout.LoaderDir, "xinput1_4.dll"), true);
            }
        }
        finally { try { Directory.Delete(temp, true); } catch { } }
    }

    private static void EnsureDarnerModsSetting()
    {
        try
        {
            var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "darner");
            Directory.CreateDirectory(dir);
            var path = Path.Combine(dir, "darner-settings.txt");
            var text = File.Exists(path) ? File.ReadAllText(path) : "";
            if (text.Split('\n').Any(l => l.Trim().Equals("DARNER_MODS=1", StringComparison.OrdinalIgnoreCase))) return;
            var sep = text.Length > 0 && !text.EndsWith("\n") ? "\n" : "";
            File.WriteAllText(path, text + sep + "DARNER_MODS=1\n");
        }
        catch { }
    }

    // ---------------------------------------------------------------- plan builders

    /// <summary>Extract a release zip to a temp folder and return the folder after unwrapping one wrapper directory.</summary>
    private static string ExtractedRoot(string zip, string temp)
    {
        var x = Path.Combine(temp, "x");
        if (Directory.Exists(x)) Directory.Delete(x, true);
        Directory.CreateDirectory(x);
        ZipFile.ExtractToDirectory(zip, x, true);
        var entries = Directory.GetFileSystemEntries(x);
        if (entries.Length == 1 && Directory.Exists(entries[0]))
        {
            var name = Path.GetFileName(entries[0]).ToLowerInvariant();
            if (name is not ("mods" or "bin" or "plugins" or "scripts"))
                return entries[0];
        }
        return x;
    }

    private static IEnumerable<string> FilesUnder(string root) =>
        Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories);

    private static string RelOf(string root, string full) =>
        Path.GetRelativePath(root, full).Replace('\\', '/');

    private static string WildcardBase(string pattern)
    {
        var star = pattern.IndexOfAny(new[] { '*', '?' });
        if (star < 0) return "";
        var slash = pattern.LastIndexOf('/', star);
        return slash < 0 ? "" : pattern[..slash];
    }

    private static void AddCopyPattern(string root, ModCopyRule rule, List<PlannedFile> plan)
    {
        var src = NormalizeRel(rule.Src);
        var hasWild = src.Contains('*') || src.Contains('?');
        var files = FilesUnder(root).Select(f => (Abs: f, Rel: RelOf(root, f))).ToList();
        var matched = files.Where(f => GlobMatch(src, f.Rel)).ToList();
        if (!hasWild)
        {
            if (matched.Count == 0)
                throw new InvalidOperationException($"The release file '{src}' is missing from the archive.");
            var to = string.IsNullOrWhiteSpace(rule.To) ? Path.GetFileName(src) : NormalizeRel(rule.To);
            plan.Add(new PlannedFile(matched[0].Abs, rule.Dest, to));
            return;
        }
        if (matched.Count == 0)
            throw new InvalidOperationException($"The release carries no files matching '{src}'.");
        var baseDir = WildcardBase(src);
        foreach (var m in matched)
        {
            var rel = baseDir.Length > 0 && m.Rel.StartsWith(baseDir + "/", StringComparison.OrdinalIgnoreCase)
                ? m.Rel[(baseDir.Length + 1)..]
                : m.Rel;
            var to = string.IsNullOrWhiteSpace(rule.To) ? rel : CombineRel(rule.To, rel);
            plan.Add(new PlannedFile(m.Abs, rule.Dest, to));
        }
    }

    private static bool GlobMatch(string pattern, string text)
    {
        var rx = new System.Text.StringBuilder("^");
        for (var i = 0; i < pattern.Length; i++)
        {
            var c = pattern[i];
            if (c == '*')
            {
                if (i + 1 < pattern.Length && pattern[i + 1] == '*') { rx.Append(".*"); i++; }
                else rx.Append("[^/]*");
            }
            else if (c == '?') rx.Append("[^/]");
            else rx.Append(System.Text.RegularExpressions.Regex.Escape(c.ToString()));
        }
        rx.Append('$');
        return System.Text.RegularExpressions.Regex.IsMatch(text, rx.ToString(),
            System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.Singleline);
    }

    private static bool IsJunkFile(string name)
    {
        var lower = name.ToLowerInvariant();
        if (lower.EndsWith(".md") || lower.EndsWith(".pdb")) return true;
        if (lower.EndsWith(".txt") || lower.EndsWith(".cmd") || lower.EndsWith(".bat") || lower.EndsWith(".ps1") ||
            lower.EndsWith(".sh"))
        {
            var stem = Path.GetFileNameWithoutExtension(lower);
            return stem.StartsWith("readme") || stem.StartsWith("license") || stem.StartsWith("licence") ||
                   stem.StartsWith("changelog") || stem.StartsWith("notice") || stem.StartsWith("credits") ||
                   stem.StartsWith("third") || stem.StartsWith("contributing") || stem.StartsWith("install") ||
                   stem.StartsWith("uninstall") || stem.StartsWith("build") || stem.StartsWith("playtest") ||
                   stem.StartsWith("testing") || stem.StartsWith("security") || stem.StartsWith("support");
        }
        return lower.StartsWith("license") || lower.StartsWith("licence") || lower.StartsWith("notice") ||
               lower.StartsWith("readme") || lower.StartsWith("changelog");
    }

    private static readonly HashSet<string> JunkDirs = new(StringComparer.OrdinalIgnoreCase)
    {
        "source", "src", "tests", "test", "tools", "docs", "doc", "screenshots", "assets", "setup", "patches",
        ".github", ".git", "licenses", "licence", "license", "examples", "__pycache__", "sdk", "upstream"
    };

    private static void AutoModsPlan(string root, List<PlannedFile> plan)
    {
        var mods = Directory.GetDirectories(root).FirstOrDefault(d => Path.GetFileName(d).Equals("mods", StringComparison.OrdinalIgnoreCase));
        if (mods is not null)
        {
            foreach (var f in FilesUnder(mods))
                plan.Add(new PlannedFile(f, "mods", RelOf(mods, f)));
            return;
        }
        foreach (var entry in Directory.GetFileSystemEntries(root))
        {
            var name = Path.GetFileName(entry);
            if (Directory.Exists(entry))
            {
                if (JunkDirs.Contains(name)) continue;
                foreach (var f in FilesUnder(entry))
                    plan.Add(new PlannedFile(f, "mods", NormalizeRel(name + "/" + RelOf(entry, f))));
            }
            else
            {
                if (IsJunkFile(name)) continue;
                plan.Add(new PlannedFile(entry, "mods", name));
            }
        }
    }

    private static bool HasViseShape(string root) =>
        Directory.Exists(Path.Combine(root, "plugins")) || Directory.Exists(Path.Combine(root, "scripts"))
        || Directory.Exists(Path.Combine(root, "bin", "plugins")) || Directory.Exists(Path.Combine(root, "bin", "scripts"));

    private static void AutoVisePlan(string root, List<PlannedFile> plan)
    {
        var plugins = 0;
        var scripts = 0;
        void MapPrefix(string prefix, string dest)
        {
            var dir = Path.Combine(root, prefix.Replace('/', Path.DirectorySeparatorChar));
            if (!Directory.Exists(dir)) return;
            foreach (var f in FilesUnder(dir))
            {
                plan.Add(new PlannedFile(f, dest, RelOf(dir, f)));
                if (dest == "plugins") plugins++; else scripts++;
            }
        }
        MapPrefix("plugins", "plugins");
        MapPrefix("scripts", "scripts");
        MapPrefix("bin/plugins", "plugins");
        MapPrefix("bin/scripts", "scripts");
        var mods = Path.Combine(root, "mods");
        if (Directory.Exists(mods))
            foreach (var f in FilesUnder(mods))
                plan.Add(new PlannedFile(f, "vise", "mods/" + RelOf(mods, f)));
        var bin = Path.Combine(root, "bin");
        if (Directory.Exists(bin))
            foreach (var f in Directory.EnumerateFiles(bin, "*", SearchOption.TopDirectoryOnly))
                if (Path.GetFileName(f).Equals("vise.ini", StringComparison.OrdinalIgnoreCase))
                    plan.Add(new PlannedFile(f, "vise", "vise.ini"));
        // Loose plugins/scripts at the root (e.g. a plain .asi or .luau plugin zip).
        foreach (var f in Directory.EnumerateFiles(root, "*", SearchOption.TopDirectoryOnly))
        {
            var name = Path.GetFileName(f);
            var lower = name.ToLowerInvariant();
            if (lower.EndsWith(".asi") || lower.EndsWith(".dll"))
            {
                plan.Add(new PlannedFile(f, "plugins", name));
                plugins++;
            }
            else if (lower.EndsWith(".luau"))
            {
                plan.Add(new PlannedFile(f, "scripts", name));
                scripts++;
            }
            else if (lower.EndsWith(".ini") && plugins > 0)
            {
                plan.Add(new PlannedFile(f, "plugins", name));
            }
        }
        if (plan.Count == 0 || (plugins == 0 && scripts == 0))
            throw new InvalidOperationException(
                "This release does not contain VISE plugins or scripts in a known layout (plugins\\, scripts\\ or .asi/.luau files).");
    }

    private static void ViseBundlePlan(string root, List<PlannedFile> plan)
    {
        foreach (var f in FilesUnder(root))
        {
            var rel = RelOf(root, f);
            var lower = rel.ToLowerInvariant();
            if (lower.StartsWith("install-vise.") || lower == "readme.md" || lower == "sha256sums.txt") continue;
            if (lower.Contains("/.disabled/") || lower.EndsWith("/readme.txt")) continue;
            var top = lower.Split('/')[0];
            if (top is "xinput1_4.dll" or "vise_core.dll" or "vise.ini" or "vicehook.dll" or "vise-bundle.json"
                or "profiles" or "plugins" or "scripts" or "mods")
                plan.Add(new PlannedFile(f, "vise", rel));
        }
    }

    private static void ApplyVariant(ModRule rule, ModLayout layout, string root, List<PlannedFile> plan, string? directFile = null)
    {
        if (rule.Variants is null || !rule.Variants.TryGetValue(layout.Family, out var v))
        {
            var names = string.Join(", ", (rule.Variants ?? new Dictionary<string, ModVariantRule>()).Keys.Select(ModRules.FamilyLabel));
            throw new InvalidOperationException(
                $"This mod is built for {names} only; {ModRules.FamilyLabel(layout.Family)} is not one of them.");
        }
        var src = NormalizeRel(v.Src);
        var full = directFile is not null ? directFile : Path.Combine(root, src.Replace('/', Path.DirectorySeparatorChar));
        if (!File.Exists(full))
            throw new InvalidOperationException($"The release file '{src}' is missing from the archive.");
        plan.Add(new PlannedFile(full, v.Dest, v.To ?? Path.GetFileName(src)));
    }

    private static void BuildZipPlan(ModEntry mod, ModRule? rule, string kind, ModLayout layout, string root,
                                     List<PlannedFile> plan, HashSet<string> preserveExisting, List<string> notes)
    {
        if (kind == "kerosene")
        {
            var modsRoot = Path.Combine(root, "mods");
            if (Directory.Exists(modsRoot))
                foreach (var f in FilesUnder(modsRoot))
                    plan.Add(new PlannedFile(f, "mods", RelOf(modsRoot, f)));
            if (layout.LoaderDir is not null && layout.Family is not ("minixs" or "victory" or "darner"))
            {
                var bin = Path.Combine(root, "bin");
                if (Directory.Exists(bin))
                    foreach (var f in Directory.EnumerateFiles(bin, "*", SearchOption.TopDirectoryOnly))
                        plan.Add(new PlannedFile(f, "loader", Path.GetFileName(f)));
            }
            return;
        }
        if (kind == "vise-bundle")
        {
            ViseBundlePlan(root, plan);
            return;
        }
        if (rule?.Variants is not null && rule.Variants.Count > 0)
        {
            ApplyVariant(rule, layout, root, plan);
            return;
        }
        if (rule?.Copy is { Count: > 0 })
        {
            foreach (var c in rule.Copy) AddCopyPattern(root, c, plan);
            return;
        }
        if (kind == "vise")
        {
            AutoVisePlan(root, plan);
            return;
        }
        if (kind == "mods")
        {
            AutoModsPlan(root, plan);
            return;
        }
        // No rule: infer the layout from the archive's shape.
        if (HasViseShape(root))
        {
            AutoVisePlan(root, plan);
            return;
        }
        AutoModsPlan(root, plan);
    }

    // ---------------------------------------------------------------- releases / assets

    private static string PickKeroseneAsset(ReleaseInfo release, string family)
    {
        var suffix = family is "victory" or "darner" ? "-victory-darner.zip" : "-larp.zip";
        var hit = release.Assets.FirstOrDefault(a => a.Name.EndsWith(suffix, StringComparison.OrdinalIgnoreCase)
                                                      && a.Name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase));
        if (hit.Name is null)
            throw new InvalidOperationException(
                $"Release {release.Tag} has no {suffix.TrimStart('-')} file; it provides {string.Join(", ", release.Assets.Select(a => a.Name))}.");
        return hit.Name;
    }

    private static string PickAsset(ReleaseInfo release, string pattern)
    {
        var hit = release.Assets.FirstOrDefault(a => GlobMatch(pattern, a.Name));
        if (hit.Name is null)
            throw new InvalidOperationException(
                $"Release {release.Tag} has no file matching '{pattern}'. Files: {string.Join(", ", release.Assets.Select(a => a.Name))}.");
        return hit.Name;
    }

    private static string PickMainAsset(ReleaseInfo release, ModRule? rule, string family, string modId)
    {
        if (rule?.Assets is { Count: > 0 } map)
        {
            var key = family is "victory" or "darner" ? "victory" : "larp";
            var pattern = map.TryGetValue(key, out var p) ? p : map.Values.First();
            return PickAsset(release, pattern);
        }
        if (!string.IsNullOrWhiteSpace(rule?.Asset)) return PickAsset(release, rule!.Asset!);
        if (rule?.Variants is { Count: > 0 } && !rule.Variants.ContainsKey(family))
            ApplyVariant(rule, new ModLayout { Family = family }, "", new List<PlannedFile>());
        var zip = release.Assets.Where(a => a.Name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(a => a.Name.Contains("mod", StringComparison.OrdinalIgnoreCase))
            .ThenByDescending(a => a.Size).FirstOrDefault();
        var single = release.Assets.FirstOrDefault(a =>
            a.Name.EndsWith(".asi", StringComparison.OrdinalIgnoreCase)
            || a.Name.EndsWith(".dll", StringComparison.OrdinalIgnoreCase)
            || a.Name.EndsWith(".luau", StringComparison.OrdinalIgnoreCase));
        if (zip.Name is not null) return zip.Name;
        if (single.Name is not null) return single.Name;
        throw new InvalidOperationException("That release has no zip, dll, asi or luau file to install.");
    }

    private static async Task<ReleaseInfo> ResolveReleaseAsync(ModEntry mod, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(mod.Repo)) throw new InvalidOperationException("This mod has no repository to download from.");
        using var req = new HttpRequestMessage(HttpMethod.Get, $"https://api.github.com/repos/{mod.Repo}/releases/latest");
        req.Headers.UserAgent.ParseAdd("ViceLauncher/2.4");
        req.Headers.Accept.ParseAdd("application/vnd.github+json");
        using var res = await Http.SendAsync(req, ct);
        if (!res.IsSuccessStatusCode)
        {
            var remaining = res.Headers.TryGetValues("X-RateLimit-Remaining", out var left) ? left.FirstOrDefault() : null;
            if ((int)res.StatusCode == 429 || remaining == "0")
                throw new InvalidOperationException(RateLimitMessage(res));
            if ((int)res.StatusCode == 404)
                throw new InvalidOperationException($"{mod.Repo} has no published GitHub release.");
            throw new InvalidOperationException($"GitHub returned {(int)res.StatusCode} for {mod.Repo}'s latest release.");
        }
        using var doc = JsonDocument.Parse(await res.Content.ReadAsStringAsync(ct));
        var root = doc.RootElement;
        var tag = root.TryGetProperty("tag_name", out var t) ? t.GetString() ?? "" : "";
        var assets = new List<(string, string, long)>();
        if (root.TryGetProperty("assets", out var arr) && arr.ValueKind == JsonValueKind.Array)
        {
            foreach (var a in arr.EnumerateArray())
            {
                var name = a.TryGetProperty("name", out var n) ? n.GetString() ?? "" : "";
                var url = a.TryGetProperty("browser_download_url", out var u) ? u.GetString() ?? "" : "";
                var size = a.TryGetProperty("size", out var s) && s.TryGetInt64(out var sz) ? sz : 0;
                if (name.Length > 0 && url.Length > 0) assets.Add((name, url, size));
            }
        }
        if (assets.Count == 0) throw new InvalidOperationException("That release has no files to install.");
        return new ReleaseInfo(tag, assets);
    }

    private static async Task DownloadToAsync(string url, string path, CancellationToken ct,
                                              IProgress<ModProgress>? progress = null, string? name = null)
    {
        using var res = await Http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, ct);
        res.EnsureSuccessStatusCode();
        var total = res.Content.Headers.ContentLength ?? 0;
        var label = string.IsNullOrWhiteSpace(name) ? Path.GetFileName(path) : name!;
        await using var input = await res.Content.ReadAsStreamAsync(ct);
        await using var output = File.Create(path);
        var buffer = new byte[81920];
        long read = 0;
        var lastReport = DateTime.MinValue;
        var clock = System.Diagnostics.Stopwatch.StartNew();
        string Mb(long bytes) => (bytes / 1048576.0).ToString("0.0") + " MB";
        while (true)
        {
            var n = await input.ReadAsync(buffer.AsMemory(0, buffer.Length), ct);
            if (n <= 0) break;
            await output.WriteAsync(buffer.AsMemory(0, n), ct);
            read += n;
            if ((DateTime.UtcNow - lastReport).TotalMilliseconds >= 120 || n < buffer.Length)
            {
                lastReport = DateTime.UtcNow;
                var pct = total > 0 ? Math.Min(100, read * 100.0 / total) : (double?)null;
                var detail = total > 0
                    ? $"{label} - {Mb(read)} of {Mb(total)}{TransferEta.Suffix(read, total, clock.Elapsed)}"
                    : $"{label} - {Mb(read)}";
                progress?.Report(new ModProgress("Downloading", pct, detail));
            }
        }
        progress?.Report(new ModProgress("Downloading", 100, $"{label} — {Mb(read)}"));
    }

    private static string RateLimitMessage(HttpResponseMessage res)
    {
        string when = "";
        if (res.Headers.TryGetValues("X-RateLimit-Reset", out var values)
            && long.TryParse(values.FirstOrDefault(), out var epoch))
            when = " It resets at " + DateTimeOffset.FromUnixTimeSeconds(epoch).ToLocalTime().ToString("HH:mm") + ".";
        else if (res.Headers.RetryAfter?.Delta is { } wait)
            when = " Try again in " + Math.Max(1, (int)Math.Ceiling(wait.TotalMinutes)) + " min.";
        return "GitHub's hourly request limit is used up (60 requests an hour, shared by the whole connection)."
               + when + " Try again then.";
    }
}
