using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>One build of a port that can be installed, pre-releases included.</summary>
public sealed record PortRelease(string Tag, string Name, bool PreRelease, DateTime? Published,
                                 List<string> Assets);

/// <summary>
/// The releases a port can be installed from. GitHub is asked once per repository and the answer
/// kept for ten minutes, so opening several ports does not spend the hourly anonymous allowance.
/// </summary>
public static class PortReleases
{
    private static readonly Dictionary<string, (DateTime At, List<PortRelease> Items)> Cache =
        new(StringComparer.OrdinalIgnoreCase);
    private static readonly object Gate = new();

    public static async Task<List<PortRelease>> ForRepoAsync(string repo, CancellationToken ct = default)
    {
        repo = (repo ?? "").Trim();
        if (repo.Length == 0) return new List<PortRelease>();

        lock (Gate)
            if (Cache.TryGetValue(repo, out var hit) && DateTime.UtcNow - hit.At < TimeSpan.FromMinutes(10))
                return hit.Items;

        var json = await GitHubApi.GetAsync(ApiUrl(repo), ct);
        var items = Parse(json);
        if (items.Count > 0)
            lock (Gate) Cache[repo] = (DateTime.UtcNow, items);
        return items;
    }

    /// <summary>A Forgejo/Gitea host (git.gtahub.st, git.larpcity.xyz, Codeberg) speaks a different API.</summary>
    public static bool IsGitea(string repo) =>
        TryParts(repo, out var host, out _, out _)
        && (host.Equals("git.gtahub.st", StringComparison.OrdinalIgnoreCase)
            || host.Equals("git.larpcity.xyz", StringComparison.OrdinalIgnoreCase)
            || host.Equals("codeberg.org", StringComparison.OrdinalIgnoreCase));

    /// <summary>The release list endpoint for a repository on GitHub or a Gitea host.</summary>
    public static string ApiUrl(string repo)
    {
        if (!TryParts(repo, out var host, out var owner, out var name)) return "";
        return IsGitea(repo)
            ? $"https://{host}/api/v1/repos/{owner}/{name}/releases?limit=50"
            : $"https://api.github.com/repos/{owner}/{name}/releases?per_page=40";
    }

    /// <summary>The release a recipe installs from a list it already has: its channel, or the
    /// newest stable that carries a file the recipe can install.</summary>
    public static PortRelease? PickRelease(IEnumerable<PortRelease> releases, Recipe recipe)
    {
        var all = releases.ToList();
        var carrying = all
            .Where(r => r.Assets.Any(a => Hardlinker.GlobMatch(a, recipe.Source.Asset)))
            .ToList();
        if (carrying.Count == 0)
        {
            // The build renamed its zip (larp-dilih's Larp-dilih-*.zip became dilih-stable-*.zip):
            // a release carrying one zip is still the build, and the install falls back to it too
            // (#211). Several zips stay ambiguous.
            carrying = all.Where(r => r.Assets.Count(a =>
                a.EndsWith(".zip", StringComparison.OrdinalIgnoreCase)) == 1).ToList();
        }
        var channel = (recipe.Source.Tag ?? "").Trim();
        if (channel.Length > 0)
            return carrying.FirstOrDefault(r => Hardlinker.GlobMatch(r.Tag, channel));
        return carrying.FirstOrDefault(r => !r.PreRelease) ?? carrying.FirstOrDefault();
    }

    /// <summary>host, owner and name of "owner/name" or "host/owner/name", with an optional scheme.</summary>
    public static bool TryParts(string repo, out string host, out string owner, out string name)
    {
        host = owner = name = "";
        var text = (repo ?? "").Trim();
        if (text.Length == 0) return false;
        var scheme = text.IndexOf("://", StringComparison.Ordinal);
        if (scheme >= 0) text = text[(scheme + 3)..];
        text = text.TrimEnd('/');
        var parts = text.Split('/');
        if (parts.Length == 2)
        {
            host = "github.com";
            owner = parts[0];
            name = parts[1];
        }
        else if (parts.Length >= 3)
        {
            host = parts[0].ToLowerInvariant();
            owner = parts[1];
            name = parts[2];
        }
        else return false;
        if (name.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) name = name[..^4];
        return host.Length > 0 && owner.Length > 0 && name.Length > 0;
    }

    internal static List<PortRelease> Parse(string? json)
    {
        var items = new List<PortRelease>();
        if (string.IsNullOrWhiteSpace(json)) return items;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Array) return items;
            foreach (var item in doc.RootElement.EnumerateArray())
            {
                if (item.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True) continue;
                var tag = item.TryGetProperty("tag_name", out var t) ? t.GetString() ?? "" : "";
                if (tag.Length == 0) continue;
                var name = item.TryGetProperty("name", out var n) ? n.GetString() ?? tag : tag;
                var pre = item.TryGetProperty("prerelease", out var p) && p.ValueKind == JsonValueKind.True;
                DateTime? at = item.TryGetProperty("published_at", out var pub) &&
                               DateTime.TryParse(pub.GetString(), out var when)
                    ? when.ToUniversalTime()
                    : null;
                var assets = new List<string>();
                if (item.TryGetProperty("assets", out var list) && list.ValueKind == JsonValueKind.Array)
                    foreach (var asset in list.EnumerateArray())
                        if (asset.TryGetProperty("name", out var an) && an.GetString() is { Length: > 0 } aname)
                            assets.Add(aname);
                items.Add(new PortRelease(tag, name, pre, at, assets));
            }
        }
        catch (JsonException)
        {
            items.Clear();
        }
        return items;
    }
}
