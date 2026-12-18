using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>One-time old Build Watch snapshot used only by the PortWatch migration.</summary>
public static class LegacyPorts
{
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNameCaseInsensitive = true,
        IgnoreReadOnlyProperties = true
    };

    private static string SnapshotPath => Path.Combine(PathService.LocalRoot, "legacy_ports.json");
    private static string OldBuildWatchCache => Path.Combine(PathService.LocalRoot, "cache", "buildwatch.js");
    private static string BuildWatchSnapshotPath => Path.Combine(PathService.Assets, "buildwatch-2026-12-17.json");

    private static string MatchExistingId(string name, string repo, string fallbackId)
    {
        try
        {
            var ids = RecipeStore.IdsForBuildWatch(name);
            if (ids.Count > 0) return ids[0];
            var byRepo = RecipeStore.IdForRepo(repo);
            if (!string.IsNullOrWhiteSpace(byRepo) && RecipeStore.HasRecipe(byRepo!)) return byRepo!;
            if (!string.IsNullOrWhiteSpace(fallbackId)
                && (RunnerCatalog.Has(fallbackId) || RecipeStore.HasRecipe(fallbackId))) return fallbackId;
            var low = (name ?? "").Trim().ToLowerInvariant();
            if (low.Length > 0 && (RunnerCatalog.Has(low) || RecipeStore.HasRecipe(low))) return low;
        }
        catch
        {
        }
        return "";
    }

    /// <summary>The saved 2026-12-17 Build Watch list mapped onto shipped recipe/runner ids.</summary>
    public static List<Effort> BuildWatchSnapshot()
    {
        var result = new List<Effort>();
        if (!File.Exists(BuildWatchSnapshotPath)) return result;
        try
        {
            var found = new Dictionary<string, Effort>(StringComparer.OrdinalIgnoreCase);
            foreach (var raw in BuildWatchClient.Parse(File.ReadAllText(BuildWatchSnapshotPath)))
            {
                if (RecipeStore.IsBuildWatchAlias(raw.Name)) continue;
                var rid = MatchExistingId(raw.Name, raw.Repo, raw.Id);
                if (string.IsNullOrWhiteSpace(rid)) rid = raw.Id;
                if (string.IsNullOrWhiteSpace(rid) || found.ContainsKey(rid)) continue;
                var effort = raw;
                effort.Id = rid;
                effort.Legacy = true;
                effort.FromPortwatch = false;
                var runner = RunnerCatalog.Find(rid);
                if (runner is not null)
                {
                    var repo = runner.Recipe?.Repo is { Length: > 0 } rrepo ? rrepo : runner.Repo ?? "";
                    if (repo.Length > 0) effort.Repo = repo;
                    effort.Gpu = PortWatchClient.MergeGpuNames(effort.Gpu, runner.Gpu);
                    if (string.IsNullOrWhiteSpace(effort.Platform)) effort.Platform = runner.Platform ?? "";
                    if (effort.LinuxFit == 0) effort.LinuxFit = runner.LinuxFit;
                    if (!string.IsNullOrWhiteSpace(runner.Name)) effort.Name = runner.Name;
                }
                else if (RecipeStore.HasRecipe(rid))
                {
                    var recipe = RecipeStore.TryLoad(rid);
                    if (recipe is not null)
                    {
                        if (!string.IsNullOrWhiteSpace(recipe.Display)) effort.Name = recipe.Display;
                        else if (!string.IsNullOrWhiteSpace(recipe.BuildWatch)) effort.Name = recipe.BuildWatch;
                        if (string.IsNullOrWhiteSpace(effort.Repo))
                            effort.Repo = !string.IsNullOrWhiteSpace(recipe.Repo) ? recipe.Repo : recipe.Homepage;
                    }
                }
                effort.FromBuildWatch = true;
                effort.Percent = 0;
                effort.ManualScore = null;
                found[rid] = effort;
            }
            result.AddRange(found.Values);
        }
        catch
        {
        }
        return result;
    }

    public static List<Effort> BuildSnapshot(Settings settings)
    {
        var found = new Dictionary<string, Effort>(StringComparer.OrdinalIgnoreCase);

        try
        {
            if (File.Exists(OldBuildWatchCache))
            {
                foreach (var effort in BuildWatchClient.Parse(File.ReadAllText(OldBuildWatchCache)))
                {
                    var rid = RecipeStore.IdForRepo(effort.Repo);
                    if (string.IsNullOrWhiteSpace(rid))
                    {
                        var byName = RecipeStore.IdsForBuildWatch(effort.Name);
                        if (byName.Count > 0) rid = byName[0];
                    }
                    if (string.IsNullOrWhiteSpace(rid) && RunnerCatalog.Has(effort.Id)) rid = effort.Id;
                    if (!string.IsNullOrWhiteSpace(rid))
                    {
                        effort.Id = rid!;
                        var recipe = RecipeStore.TryLoad(rid!);
                        if (recipe is not null)
                        {
                            if (!string.IsNullOrWhiteSpace(recipe.Display)) effort.Name = recipe.Display;
                            else if (!string.IsNullOrWhiteSpace(recipe.BuildWatch)) effort.Name = recipe.BuildWatch;
                            if (string.IsNullOrWhiteSpace(effort.Repo))
                                effort.Repo = !string.IsNullOrWhiteSpace(recipe.Repo) ? recipe.Repo : recipe.Homepage;
                        }
                    }
                    effort.Legacy = true;
                    effort.FromPortwatch = false;
                    if (effort.FromBuildWatch)
                    {
                        effort.Percent = 0;
                        effort.ManualScore = null;
                    }
                    found[effort.Id] = effort;
                }
            }
        }
        catch
        {
            // shipped recipes/runners below still keep the old ports available
        }

        try
        {
            var dir = Path.Combine(PathService.Assets, "Recipes");
            if (Directory.Exists(dir))
            {
                foreach (var path in Directory.EnumerateFiles(dir, "*.json"))
                {
                    var name = Path.GetFileNameWithoutExtension(path);
                    if (name.StartsWith("_")) continue;
                    if (found.ContainsKey(name)) continue;
                    var recipe = RecipeStore.TryLoad(name);
                    if (recipe is null) continue;
                    var id = string.IsNullOrWhiteSpace(recipe.Id) ? name : recipe.Id;
                    if (found.ContainsKey(id)) continue;
                    var display = !string.IsNullOrWhiteSpace(recipe.Display) ? recipe.Display
                        : !string.IsNullOrWhiteSpace(recipe.BuildWatch) ? recipe.BuildWatch : id;
                    found[id] = new Effort
                    {
                        Id = id,
                        Name = display,
                        Repo = !string.IsNullOrWhiteSpace(recipe.Repo) ? recipe.Repo : recipe.Homepage,
                        Legacy = true,
                        FromPortwatch = false
                    };
                }
            }
        }
        catch
        {
        }

        try
        {
            foreach (var runner in RunnerCatalog.All())
            {
                if (string.IsNullOrWhiteSpace(runner.Id) || found.ContainsKey(runner.Id)) continue;
                found[runner.Id] = RunnerCatalog.ToEffort(runner, legacy: true, fromPortwatch: false);
            }
        }
        catch
        {
        }

        return found.Values.ToList();
    }

    private static bool Installed(Settings settings, Effort effort)
    {
        try
        {
            return PortStore.PortExists(settings, effort.Id) || PortStore.LoadState(settings, effort.Id).IsReady;
        }
        catch
        {
            return false;
        }
    }

    private static void Save(List<Effort> efforts, string? path = null)
    {
        var target = string.IsNullOrWhiteSpace(path) ? SnapshotPath : path!;
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        var part = target + ".part";
        File.WriteAllText(part, JsonSerializer.Serialize(efforts, JsonOpts));
        File.Move(part, target, overwrite: true);
    }

    public static List<Effort> ApplyChoice(Settings settings, bool keepAll)
    {
        var efforts = BuildSnapshot(settings);
        if (!keepAll) efforts = efforts.Where(e => Installed(settings, e)).ToList();
        Save(efforts);
        settings.LegacyPortsEnabled = keepAll;
        settings.PortwatchMigrationDone = true;
        PortStore.SaveSettings(settings);
        return efforts;
    }

    public static List<Effort> InstalledOnly(Settings settings, IEnumerable<Effort> efforts) =>
        efforts.Where(e => Installed(settings, e)).ToList();

    /// <summary>Optionally hides outdated Build Watch-only ports; installed ones always stay.</summary>
    public static List<Effort> FilterOutdatedBuildWatch(Settings settings, IEnumerable<Effort> efforts)
    {
        var list = efforts.ToList();
        if (!settings.HideBuildwatchPorts) return list;
        return list.Where(e => !(e.FromBuildWatch && !e.FromPortwatch) || Installed(settings, e)).ToList();
    }

    /// <summary>Hides the old lists once for existing installs; installed ports always stay listed.</summary>
    public static bool HideOldOnce(Settings settings)
    {
        if (settings.OldPortsResetDone) return false;
        settings.OldPortsResetDone = true;
        settings.LegacyPortsEnabled = false;
        settings.ShowBuildwatchPorts = false;
        return true;
    }

    public static List<Effort> Load(Settings settings, string? snapshotPath = null)
    {
        var path = string.IsNullOrWhiteSpace(snapshotPath) ? SnapshotPath : snapshotPath!;
        List<Effort> Rebuild()
        {
            var rebuilt = BuildSnapshot(settings);
            try { Save(rebuilt, path); } catch { }
            return rebuilt;
        }
        List<Effort> entries;
        try
        {
            if (!File.Exists(path))
            {
                entries = Rebuild();
            }
            else
            {
                using var doc = JsonDocument.Parse(File.ReadAllText(path));
                if (doc.RootElement.ValueKind != JsonValueKind.Array)
                {
                    entries = Rebuild();
                }
                else
                {
                    entries = new List<Effort>();
                    var broken = 0;
                    foreach (var item in doc.RootElement.EnumerateArray())
                    {
                        try
                        {
                            var effort = JsonSerializer.Deserialize<Effort>(item.GetRawText(), JsonOpts);
                            if (effort is not null && !string.IsNullOrWhiteSpace(effort.Id))
                            {
                                effort.Legacy = true;
                                entries.Add(effort);
                            }
                            else broken++;
                        }
                        catch { broken++; }
                    }
                    if (entries.Count == 0 && broken > 0) entries = Rebuild();
                }
            }
        }
        catch
        {
            entries = Rebuild();
        }
        if (!settings.LegacyPortsEnabled) return entries.Where(e => Installed(settings, e)).ToList();
        return entries;
    }

    public static bool NeedsPrompt(Settings settings)
    {
        if (settings.PortwatchMigrationDone) return false;
        if (settings.KnownPorts.Count > 0 || settings.RecentPorts.Count > 0) return true;
        try
        {
            if (File.Exists(OldBuildWatchCache)) return true;
            var workspace = PathService.Workspace(settings);
            if (Directory.Exists(workspace) && Directory.EnumerateDirectories(workspace).Any()) return true;
        }
        catch
        {
        }
        return false;
    }

    public static void MarkFresh(Settings settings)
    {
        settings.PortwatchMigrationDone = true;
        settings.LegacyPortsEnabled = false;
        PortStore.SaveSettings(settings);
    }
}
