using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Serialization;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public static class RecipeStore
{
    private static readonly JsonSerializerOptions Opts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        Converters = { new JsonStringEnumConverter() }
    };

    private static string Dir => Path.Combine(PathService.Assets, "Recipes");

    /// <summary>True only when this build ships a recipe of its own, not the generic fallback.</summary>
    public static bool HasRecipe(string id) =>
        RunnerCatalog.Has(id) || ShippedExists(id);

    public static bool ShippedExists(string id) => File.Exists(Path.Combine(Dir, id + ".json"));

    /// <summary>Every shipped recipe id plus every runner id.</summary>
    public static IEnumerable<string> AllIds()
    {
        foreach (var id in ShippedIds()) yield return id;
        foreach (var runner in RunnerCatalog.All())
            if (!string.IsNullOrWhiteSpace(runner.Id) && !ShippedExists(runner.Id)) yield return runner.Id;
    }

    /// <summary>The recipe, or null when this port has none or it cannot be read.</summary>
    public static Recipe? TryLoad(string id)
    {
        try { return Load(id); }
        catch { return null; }
    }

    /// <summary>The card size a build was tuned for, in GB; 0 when its recipe does not say.</summary>
    public static int TunedVram(string id)
    {
        try { return Load(id).Vram; }
        catch { return 0; }
    }

    private static System.Collections.Generic.Dictionary<string, string>? _byRepo;
    private static System.Collections.Generic.Dictionary<string, System.Collections.Generic.List<string>>? _byBuildWatch;
    private static System.Collections.Generic.HashSet<string>? _buildWatchAliases;

    /// <summary>An old Build Watch name for a build that is listed under its new name now.</summary>
    public static bool IsBuildWatchAlias(string name)
    {
        if (string.IsNullOrWhiteSpace(name)) return false;
        if (_buildWatchAliases is null)
        {
            var aliases = new System.Collections.Generic.HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var live = new System.Collections.Generic.HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var id in ShippedIds())
            {
                try
                {
                    var recipe = Load(id);
                    if (!string.IsNullOrWhiteSpace(recipe.BuildWatch)) live.Add(recipe.BuildWatch.Trim());
                    foreach (var alias in recipe.BuildWatchAlias)
                        if (!string.IsNullOrWhiteSpace(alias)) aliases.Add(alias.Trim());
                }
                catch { }
            }
            aliases.ExceptWith(live);
            _buildWatchAliases = aliases;
        }
        return _buildWatchAliases.Contains(name.Trim());
    }

    /// <summary>Recipes that install one of Build Watch's builds, matched by the name it uses.</summary>
    public static System.Collections.Generic.List<string> IdsForBuildWatch(string name)
    {
        if (string.IsNullOrWhiteSpace(name)) return new System.Collections.Generic.List<string>();
        if (_byBuildWatch is null)
        {
            _byBuildWatch = new System.Collections.Generic.Dictionary<string, System.Collections.Generic.List<string>>(
                StringComparer.OrdinalIgnoreCase);
            foreach (var id in ShippedIds())
            {
                try
                {
                    var recipe = Load(id);
                    if (string.IsNullOrWhiteSpace(recipe.BuildWatch)) continue;
                    if (!_byBuildWatch.TryGetValue(recipe.BuildWatch, out var list))
                        _byBuildWatch[recipe.BuildWatch] = list = new System.Collections.Generic.List<string>();
                    list.Add(id);
                }
                catch { }
            }
        }
        return _byBuildWatch.TryGetValue(name.Trim(), out var found)
            ? found
            : new System.Collections.Generic.List<string>();
    }

    private static System.Collections.Generic.IEnumerable<string> ShippedIds()
    {
        if (!Directory.Exists(Dir)) yield break;
        foreach (var path in Directory.EnumerateFiles(Dir, "*.json"))
        {
            var name = Path.GetFileNameWithoutExtension(path);
            if (!name.StartsWith("_")) yield return name;
        }
    }

    /// <summary>The recipe id that installs this repository, when the build ships one.</summary>
    public static string? IdForRepo(string repo)
    {
        if (string.IsNullOrWhiteSpace(repo)) return null;
        if (_byRepo is null) _byRepo = BuildRepoMap();

        foreach (var alias in RepoAliases(repo))
            if (_byRepo.TryGetValue(alias, out var id)) return id;
        return null;
    }

    /// <summary>
    /// Every key a repository URL can be matched by: its canonical form, the original GitHub pair
    /// for mirrors named github/&lt;owner&gt;--&lt;name&gt;, and a bare owner/name so a tracker still
    /// linking the old GitHub URL finds a recipe that moved to git.larpcity.xyz or git.gtahub.st.
    /// </summary>
    private static IEnumerable<string> RepoAliases(string raw)
    {
        var key = Key(raw);
        if (key.Length == 0) yield break;
        yield return key;
        if (key.EndsWith(".git", StringComparison.OrdinalIgnoreCase))
        {
            key = key[..^4];
            yield return key;
        }
        var parts = key.Split('/');
        if (parts.Length == 2)
        {
            yield return "github.com/" + key;
            yield break;
        }
        if (parts.Length != 3) yield break;
        var host = parts[0].ToLowerInvariant();
        var owner = parts[1];
        var name = parts[2];
        if (host == "git.gtahub.st" && owner.Equals("github", StringComparison.OrdinalIgnoreCase))
        {
            var sep = name.IndexOf("--", StringComparison.Ordinal);
            if (sep > 0)
            {
                var bare = name[..sep] + "/" + name[(sep + 2)..];
                yield return bare;
                yield return "github.com/" + bare;
            }
        }
        if (host is "github.com" or "www.github.com" or "git.gtahub.st" or "gitlab.com" or "codeberg.org"
            or "git.larpcity.xyz")
        {
            yield return owner + "/" + name;
            if (host is not ("github.com" or "www.github.com")) yield return "github.com/" + owner + "/" + name;
        }
    }

    private static void AddRepoAliases(Dictionary<string, string> map, string url, string id)
    {
        if (string.IsNullOrWhiteSpace(url) || string.IsNullOrWhiteSpace(id)) return;
        foreach (var alias in RepoAliases(url)) map[alias] = id;
    }

    /// <summary>One key for a repository or homepage: no scheme, no www, no trailing slash.</summary>
    private static string Key(string url)
    {
        var key = (url ?? "").Trim().ToLowerInvariant();
        key = key.Replace("https://", "").Replace("http://", "");
        if (key.StartsWith("www.")) key = key[4..];
        return key.TrimEnd('/');
    }

    private static System.Collections.Generic.Dictionary<string, string> BuildRepoMap()
    {
        var map = new System.Collections.Generic.Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        try
        {
            foreach (var runner in RunnerCatalog.All())
            {
                AddRepoAliases(map, runner.Recipe.Repo, runner.Id);
                // A tracker can name a project's website instead of its repository: that is the
                // handle SHADDER is listed under, so match the homepage too.
                AddRepoAliases(map, runner.Recipe.Homepage, runner.Id);
            }
        }
        catch { }

        try
        {
            if (Directory.Exists(Dir))
            {
                foreach (var path in Directory.EnumerateFiles(Dir, "*.json"))
                {
                    var name = Path.GetFileNameWithoutExtension(path);
                    if (name.StartsWith("_")) continue;
                    try
                    {
                        var recipe = Read(path);
                        var id = recipe.Id.Length > 0 ? recipe.Id : name;
                        AddRepoAliases(map, recipe.Repo, id);
                        AddRepoAliases(map, recipe.Homepage, id);
                    }
                    catch { }
                }
            }
        }
        catch { }

        return map;
    }

    public static Recipe Load(string id)
    {
        var runner = RunnerCatalog.TryRecipe(id);
        if (runner is not null) return runner;

        var path = Path.Combine(Dir, id + ".json");
        if (!File.Exists(path))
        {
            var generic = Path.Combine(Dir, "_generic.json");
            if (File.Exists(generic))
            {
                var g = Read(generic);
                g.Id = id;
                return g;
            }
            return new Recipe { Id = id, Source = { Type = "manual" } };
        }
        return Read(path);
    }

    private static Recipe Read(string path)
    {
        var recipe = JsonSerializer.Deserialize<Recipe>(File.ReadAllText(path), Opts) ?? new Recipe();
        foreach (var f in recipe.Flags)
        {
            f.IsChecked = string.Equals(f.Default, "1", StringComparison.Ordinal) ||
                          string.Equals(f.Default, "true", StringComparison.OrdinalIgnoreCase);
            f.Value = f.Kind == FlagKind.Switch
                ? null
                : string.IsNullOrWhiteSpace(f.Value) ? f.Default : f.Value;
            // An environment option that documents a starting value is applied from the first run;
            // anything else starts off, waiting for the user to set it.
            if (f.Kind == FlagKind.Env && !string.IsNullOrWhiteSpace(f.Default)) f.IsChecked = true;
        }
        return recipe;
    }
}
