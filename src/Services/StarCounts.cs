using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// Star counts for the repositories the ports come from. Build Watch does not publish them and the
/// tracker carries them only for the ports it lists, so they are read from GitHub once a day and
/// kept in a cache beside the other data. A failure is not an error: the row simply says nothing.
/// </summary>
public static class StarCounts
{
    private static readonly TimeSpan Fresh = TimeSpan.FromHours(24);

    /// <summary>How long a refresh may take before the card is shown without the rest.</summary>
    private static readonly TimeSpan Budget = TimeSpan.FromSeconds(4);

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(5) };

    private sealed class Entry
    {
        public int N { get; set; }
        public long At { get; set; }
    }

    private static string CachePath => Path.Combine(PathService.LocalRoot, "cache", "stars.json");

    private static Dictionary<string, Entry> Load()
    {
        try
        {
            if (!File.Exists(CachePath)) return new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
            var text = File.ReadAllText(CachePath);
            var options = new JsonSerializerOptions { PropertyNameCaseInsensitive = true };
            return JsonSerializer.Deserialize<Dictionary<string, Entry>>(text, options)
                   ?? new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
        }
        catch
        {
            return new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
        }
    }

    private static void Save(Dictionary<string, Entry> cache)
    {
        try
        {
            PathService.EnsureLocal();
            Directory.CreateDirectory(Path.GetDirectoryName(CachePath)!);
            File.WriteAllText(CachePath, JsonSerializer.Serialize(cache));
        }
        catch { }
    }

    /// <summary>
    /// "owner/name" out of whatever the port stores: a plain pair, a github.com URL, or a mirror
    /// that spells the repository as github/&lt;owner&gt;--&lt;name&gt;.git.
    /// </summary>
    internal static string ApiRepo(string repo)
    {
        var text = (repo ?? "").Trim();
        if (text.Length == 0) return "";
        var scheme = text.IndexOf("://", StringComparison.Ordinal);
        if (scheme >= 0) text = text[(scheme + 3)..];
        var parts = text.Trim('/').Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length == 0) return "";

        string owner, name;
        if (parts.Length >= 3 && parts[0].Contains('.'))
        {
            if (parts[1].Equals("github", StringComparison.OrdinalIgnoreCase) && parts[2].Contains("--"))
            {
                var sep = parts[2].IndexOf("--", StringComparison.Ordinal);
                if (sep <= 0) return "";
                owner = parts[2][..sep];
                name = parts[2][(sep + 2)..];
            }
            else
            {
                owner = parts[1];
                name = parts[2];
            }
        }
        else if (parts.Length >= 2)
        {
            owner = parts[0];
            name = parts[1];
        }
        else return "";

        if (name.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) name = name[..^4];
        return owner.Length > 0 && name.Length > 0 ? owner + "/" + name : "";
    }

    /// <summary>The GitHub API only answers for GitHub-hosted repositories (and its Gitea mirror).</summary>
    internal static string LookupRepo(string repo)
    {
        var text = (repo ?? "").Trim();
        if (text.Length == 0) return "";
        var plain = text.Contains("://") ? text[(text.IndexOf("://", StringComparison.Ordinal) + 3)..] : text;
        var parts = plain.Trim('/').Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length < 2) return "";
        if (parts.Length >= 3 && parts[0].Contains('.')
            && !parts[0].Equals("github.com", StringComparison.OrdinalIgnoreCase)
            && !parts[0].Equals("www.github.com", StringComparison.OrdinalIgnoreCase)
            && !parts[0].Equals("git.gtahub.st", StringComparison.OrdinalIgnoreCase))
            return "";
        return ApiRepo(text);
    }

    /// <summary>Fills every effort's Stars from the cache, refreshing only what has gone stale.</summary>
    public static async Task ApplyAsync(IEnumerable<Effort> efforts, CancellationToken ct = default)
    {
        var pairs = efforts
            .Select(e => (Effort: e, Api: LookupRepo(e.Repo)))
            .Where(p => p.Api.Length > 0)
            .ToList();
        if (pairs.Count == 0) return;

        var cache = Load();
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var stale = new List<string>();

        foreach (var (effort, api) in pairs)
        {
            if (cache.TryGetValue(api, out var entry))
            {
                if (entry.N > 0) effort.Stars = entry.N;
                if (now - entry.At > Fresh.TotalSeconds) stale.Add(api);
            }
            else
            {
                stale.Add(api);
            }
        }

        if (stale.Count == 0) return;

        var clock = Stopwatch.StartNew();
        var changed = false;
        foreach (var repo in stale.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            if (clock.Elapsed > Budget || ct.IsCancellationRequested) break;

            try
            {
                using var req = new HttpRequestMessage(HttpMethod.Get, "https://api.github.com/repos/" + repo);
                req.Headers.UserAgent.ParseAdd("ViceLauncher/1.2 (+desktop launcher)");
                req.Headers.Accept.ParseAdd("application/vnd.github+json");
                using var res = await Http.SendAsync(req, ct);

                // Out of quota: stop asking, keep what is cached, try again tomorrow.
                if ((int)res.StatusCode == 403 || (int)res.StatusCode == 429) break;
                if (!res.IsSuccessStatusCode)
                {
                    cache[repo] = new Entry { N = 0, At = now };
                    changed = true;
                    continue;
                }

                using var doc = JsonDocument.Parse(await res.Content.ReadAsStringAsync(ct));
                if (!doc.RootElement.TryGetProperty("stargazers_count", out var stars) ||
                    !stars.TryGetInt32(out var count))
                {
                    cache[repo] = new Entry { N = 0, At = now };
                    changed = true;
                    continue;
                }

                cache[repo] = new Entry { N = count, At = now };
                changed = true;

                foreach (var (effort, api) in pairs.Where(p => string.Equals(p.Api, repo, StringComparison.OrdinalIgnoreCase)))
                    effort.Stars = count;
            }
            catch
            {
                // Cache a failed lookup too, so a missing repository is not retried on every start.
                cache[repo] = new Entry { N = 0, At = now };
                changed = true;
            }
        }

        if (changed) Save(cache);
    }
}
