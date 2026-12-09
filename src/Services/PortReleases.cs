using System;
using System.Collections.Generic;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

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

        var json = await GitHubApi.GetAsync(
            $"https://api.github.com/repos/{repo}/releases?per_page=40", ct);
        var items = Parse(json);
        if (items.Count > 0)
            lock (Gate) Cache[repo] = (DateTime.UtcNow, items);
        return items;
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
