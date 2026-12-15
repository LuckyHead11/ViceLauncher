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
    private static string FallbackPath => Path.Combine(AppContext.BaseDirectory, "Data", "mods-fallback.json");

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
}

/// <summary>
/// Installs a mod into one port's mods folder. A mod's release is downloaded from its repository and
/// a zip is unpacked with its leading "mods" folder stripped; a single dll/asi/luau is copied in.
/// The files it wrote are recorded so Remove can take exactly those away.
/// </summary>
public static class ModInstaller
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(120) };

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

    public static int CountForPort(string portId) =>
        Installed().Count(m => string.Equals(m.PortId, portId, StringComparison.OrdinalIgnoreCase));

    public static bool IsInstalled(string portId, string modId) =>
        Installed().Any(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                             && m.ModId.Equals(modId, StringComparison.OrdinalIgnoreCase));

    /// <summary>The folder the port loads mods from: beside larp.exe/vodka.exe, else app\mods.</summary>
    public static string ModsDir(Settings settings, string portId)
    {
        var app = PathService.AppDir(settings, portId);
        var exeDirs = new[]
        {
            Path.Combine(app, "bin"),
            app,
            Path.Combine(app, "game")
        };
        foreach (var dir in exeDirs)
        {
            if (!Directory.Exists(dir)) continue;
            var exe = Directory.EnumerateFiles(dir, "*.exe", SearchOption.TopDirectoryOnly)
                .FirstOrDefault(f =>
                {
                    var name = Path.GetFileName(f).ToLowerInvariant();
                    return name is "larp.exe" or "vodka.exe" or "victory.exe" or "dilih-stable.exe"
                        || name.StartsWith("larp") || name.StartsWith("vise");
                });
            if (exe is not null) return Path.Combine(dir, "mods");
        }
        // An installed mods folder wins wherever it is, so a port that already has one keeps it.
        foreach (var dir in exeDirs)
        {
            var existing = Path.Combine(dir, "mods");
            if (Directory.Exists(existing)) return existing;
        }
        return Path.Combine(app, "mods");
    }

    public sealed record InstallResult(int Files, int Skipped, string Folder, string Version);

    /// <summary>Move the port's mods folder aside for one run. Null when there is nothing to move.</summary>
    public static string? ParkMods(Settings settings, string portId)
    {
        var dir = ModsDir(settings, portId);
        if (!Directory.Exists(dir)) return null;
        var parked = dir + ".off";
        try
        {
            if (Directory.Exists(parked)) Directory.Delete(parked, true);
            Directory.Move(dir, parked);
            return parked;
        }
        catch { return null; }
    }

    /// <summary>Put the folder back after a run started with no mods.</summary>
    public static void UnparkMods(string? parked)
    {
        if (parked is null) return;
        try
        {
            var dir = parked[..^4];
            if (Directory.Exists(parked) && !Directory.Exists(dir))
                Directory.Move(parked, dir);
        }
        catch { }
    }

    private static void DeleteFiles(string folder, IEnumerable<string> rels)
    {
        var root = Path.GetFullPath(folder);
        foreach (var rel in rels)
        {
            try
            {
                var full = Path.GetFullPath(Path.Combine(folder, rel));
                if (!full.StartsWith(root, StringComparison.OrdinalIgnoreCase)) continue;
                if (File.Exists(full)) File.Delete(full);
            }
            catch { }
        }
    }

    public static async Task<InstallResult> InstallAsync(Settings settings, ModEntry mod, string portId,
                                                         CancellationToken ct = default)
    {
        var folder = ModsDir(settings, portId);
        Directory.CreateDirectory(folder);
        var asset = await ResolveAssetAsync(mod, ct);
        var temp = Path.Combine(Path.GetTempPath(), "vice-mod-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            var file = Path.Combine(temp, asset.Name);
            using (var res = await Http.GetAsync(asset.Url, HttpCompletionOption.ResponseHeadersRead, ct))
            {
                res.EnsureSuccessStatusCode();
                await using var input = await res.Content.ReadAsStreamAsync(ct);
                await using var output = File.Create(file);
                await input.CopyToAsync(output, ct);
            }

            var installed = Installed();
            var previous = installed.FirstOrDefault(m =>
                m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                && m.ModId.Equals(mod.Id, StringComparison.OrdinalIgnoreCase));
            // A file another mod already owns is not overwritten: removing one mod must not gut the other.
            var claimed = installed
                .Where(m => !ReferenceEquals(m, previous))
                .SelectMany(m => m.Files)
                .ToHashSet(StringComparer.OrdinalIgnoreCase);

            var files = new List<string>();
            var skipped = new List<string>();
            if (file.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
            {
                // Unpacking a large mod off the UI thread keeps the window responsive.
                var unpacked = await Task.Run(() => ExtractInto(file, folder, claimed), ct);
                files.AddRange(unpacked.Files);
                skipped.AddRange(unpacked.Skipped);
            }
            else
            {
                var name = Path.GetFileName(file);
                if (claimed.Contains(name)) skipped.Add(name);
                else
                {
                    File.Copy(file, Path.Combine(folder, name), true);
                    files.Add(name);
                }
            }

            // A new version may not ship every file the old one did; those would otherwise be orphaned.
            if (previous is not null)
                DeleteFiles(folder, previous.Files.Where(rel => !files.Contains(rel, StringComparer.OrdinalIgnoreCase)));
            if (previous is not null) installed.Remove(previous);

            installed.Add(new InstalledMod
            {
                ModId = mod.Id,
                Name = mod.Name,
                Version = asset.Tag,
                PortId = portId,
                Source = mod.Repo,
                Files = files
            });
            Save(installed);
            return new InstallResult(files.Count, skipped.Count, folder, asset.Tag);
        }
        finally
        {
            try { Directory.Delete(temp, true); } catch { }
        }
    }

    /// <summary>Installs a file or zip the user brought, with no catalogue entry behind it.</summary>
    public static InstallResult InstallCustom(Settings settings, string portId, string sourcePath, string name)
    {
        var folder = ModsDir(settings, portId);
        Directory.CreateDirectory(folder);
        var id = "custom-" + Path.GetFileNameWithoutExtension(sourcePath).ToLowerInvariant();
        var installed = Installed();
        var previous = installed.FirstOrDefault(m =>
            m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
            && m.ModId.Equals(id, StringComparison.OrdinalIgnoreCase));
        var claimed = installed
            .Where(m => !ReferenceEquals(m, previous))
            .SelectMany(m => m.Files)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);

        var files = new List<string>();
        var skipped = new List<string>();
        if (sourcePath.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
        {
            var unpacked = ExtractInto(sourcePath, folder, claimed);
            files.AddRange(unpacked.Files);
            skipped.AddRange(unpacked.Skipped);
        }
        else
        {
            var fileName = Path.GetFileName(sourcePath);
            if (claimed.Contains(fileName)) skipped.Add(fileName);
            else
            {
                var target = Path.Combine(folder, fileName);
                if (!Path.GetFullPath(sourcePath).Equals(Path.GetFullPath(target), StringComparison.OrdinalIgnoreCase))
                    File.Copy(sourcePath, target, true);
                files.Add(fileName);
            }
        }

        if (previous is not null)
            DeleteFiles(folder, previous.Files.Where(rel => !files.Contains(rel, StringComparer.OrdinalIgnoreCase)));
        if (previous is not null) installed.Remove(previous);
        installed.Add(new InstalledMod
        {
            ModId = id,
            Name = name,
            Version = "custom",
            PortId = portId,
            Source = sourcePath,
            Files = files
        });
        Save(installed);
        return new InstallResult(files.Count, skipped.Count, folder, "custom");
    }

    public static int Remove(Settings settings, string portId, string modId)
    {
        var installed = Installed();
        var entry = installed.FirstOrDefault(m => m.PortId.Equals(portId, StringComparison.OrdinalIgnoreCase)
                                                  && m.ModId.Equals(modId, StringComparison.OrdinalIgnoreCase));
        if (entry is null) return 0;
        var folder = ModsDir(settings, portId);
        var removed = 0;
        foreach (var rel in entry.Files)
        {
            try
            {
                var full = Path.GetFullPath(Path.Combine(folder, rel));
                if (!full.StartsWith(Path.GetFullPath(folder), StringComparison.OrdinalIgnoreCase)) continue;
                if (File.Exists(full)) { File.Delete(full); removed++; }
            }
            catch { }
        }
        installed.Remove(entry);
        Save(installed);
        return removed;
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

    private sealed record Asset(string Name, string Url, string Tag);

    private static async Task<Asset> ResolveAssetAsync(ModEntry mod, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(mod.Repo)) throw new InvalidOperationException("This mod has no repository to download from.");
        using var req = new HttpRequestMessage(HttpMethod.Get,
            $"https://api.github.com/repos/{mod.Repo}/releases/latest");
        req.Headers.UserAgent.ParseAdd("ViceLauncher/2.4");
        req.Headers.Accept.ParseAdd("application/vnd.github+json");
        using var res = await Http.SendAsync(req, ct);
        if (!res.IsSuccessStatusCode)
        {
            var remaining = res.Headers.TryGetValues("X-RateLimit-Remaining", out var left)
                ? left.FirstOrDefault() : null;
            if ((int)res.StatusCode == 429 || remaining == "0")
                throw new InvalidOperationException(RateLimitMessage(res));
            throw new InvalidOperationException($"GitHub returned {(int)res.StatusCode} for {mod.Repo}'s latest release.");
        }
        using var doc = JsonDocument.Parse(await res.Content.ReadAsStringAsync(ct));
        var root = doc.RootElement;
        var tag = root.TryGetProperty("tag_name", out var t) ? t.GetString() ?? "" : "";
        if (!root.TryGetProperty("assets", out var assets) || assets.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException("That release has no files to install.");
        var candidates = assets.EnumerateArray()
            .Select(a => new
            {
                Name = a.TryGetProperty("name", out var n) ? n.GetString() ?? "" : "",
                Url = a.TryGetProperty("browser_download_url", out var u) ? u.GetString() ?? "" : "",
                Size = a.TryGetProperty("size", out var s) ? s.GetInt64() : 0
            })
            .Where(a => a.Name.Length > 0 && a.Url.Length > 0)
            .ToList();
        var zip = candidates.Where(a => a.Name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(a => a.Name.Contains("mod", StringComparison.OrdinalIgnoreCase))
            .ThenByDescending(a => a.Size)
            .FirstOrDefault();
        var single = candidates.FirstOrDefault(a =>
            a.Name.EndsWith(".dll", StringComparison.OrdinalIgnoreCase)
            || a.Name.EndsWith(".asi", StringComparison.OrdinalIgnoreCase)
            || a.Name.EndsWith(".luau", StringComparison.OrdinalIgnoreCase));
        var pick = zip ?? single ?? throw new InvalidOperationException("That release has no zip, dll, asi or luau file.");
        return new Asset(pick.Name, pick.Url, tag);
    }

    /// <summary>Unpacks a zip into the port's mods folder, stripping a leading "mods/" or one wrapper folder.</summary>
    private static (List<string> Files, List<string> Skipped) ExtractInto(string zip, string folder,
                                                                          HashSet<string> claimed)
    {
        var temp = Path.Combine(Path.GetTempPath(), "vice-mod-x-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            ZipFile.ExtractToDirectory(zip, temp, true);
            var root = temp;
            var entries = Directory.GetFileSystemEntries(temp);
            if (entries.Length == 1 && Directory.Exists(entries[0]))
            {
                root = entries[0];
                var inner = Directory.GetFileSystemEntries(root);
                if (inner.Length == 1 && Directory.Exists(inner[0])
                    && Path.GetFileName(inner[0]).Equals("mods", StringComparison.OrdinalIgnoreCase))
                    root = inner[0];
            }
            else
            {
                var mods = entries.FirstOrDefault(e => Directory.Exists(e)
                    && Path.GetFileName(e).Equals("mods", StringComparison.OrdinalIgnoreCase));
                if (mods is not null) root = mods;
            }

            var saved = new List<string>();
            var skipped = new List<string>();
            foreach (var source in Directory.EnumerateFileSystemEntries(root))
                CopyEntry(source, folder, saved, skipped, claimed, "", root);
            return (saved, skipped);
        }
        finally
        {
            try { Directory.Delete(temp, true); } catch { }
        }
    }

    private static void CopyEntry(string source, string folder, List<string> saved, List<string> skipped,
                                  HashSet<string> claimed, string prefix, string root)
    {
        var name = Path.GetFileName(source);
        if (Directory.Exists(source))
        {
            foreach (var child in Directory.EnumerateFileSystemEntries(source))
                CopyEntry(child, folder, saved, skipped, claimed, Path.Combine(prefix, name), root);
            return;
        }
        var rel = Path.Combine(prefix, name);
        if (claimed.Contains(rel))
        {
            skipped.Add(rel);
            return;
        }
        var target = Path.Combine(folder, rel);
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        File.Copy(source, target, true);
        saved.Add(rel);
    }
}
