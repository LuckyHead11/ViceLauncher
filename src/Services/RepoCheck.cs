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

/// <summary>
/// Checks whether a port's repository still exists. A gone repository is not a broken install: the
/// port is marked NUKED, its download is refused, and an install already on disk keeps working.
/// Results are cached for a day so a refresh does not hammer GitHub.
/// </summary>
public static class RepoCheck
{
    private sealed class Entry
    {
        public long At { get; set; }
        public bool Gone { get; set; }
    }

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(10) };
    private static readonly object Gate = new();
    private static Dictionary<string, Entry>? _cache;
    private const long Ttl = 24 * 3600;

    private static string CacheFile => Path.Combine(PathService.LocalRoot, "cache", "repos.json");

    public static async Task CheckAsync(IEnumerable<Effort> efforts, Action<Effort> changed,
                                        CancellationToken ct = default)
    {
        var store = Load();
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var pending = new List<(Effort Effort, string Url)>();

        foreach (var effort in efforts)
        {
            var url = RepoUrl(effort.Repo);
            if (url is null) continue;

            if (store.TryGetValue(effort.Repo, out var known) && now - known.At < Ttl)
            {
                if (known.Gone && !effort.RepoGone)
                {
                    effort.RepoGone = true;
                    changed(effort);
                }
                continue;
            }
            pending.Add((effort, url));
        }

        foreach (var (effort, url) in pending)
        {
            if (ct.IsCancellationRequested) break;
            var gone = await ProbeAsync(url, ct);
            if (gone is null) continue;  // unknown, not evidence: keep the port usable
            store[effort.Repo] = new Entry { At = now, Gone = gone.Value };
            if (gone.Value && !effort.RepoGone)
            {
                effort.RepoGone = true;
                changed(effort);
            }
        }
        Save(store);
    }

    /// <summary>The page to ask about, or null for a port that has no repository to check.</summary>
    internal static string? RepoUrl(string repo)
    {
        repo = (repo ?? "").Trim();
        if (repo.Length == 0) return null;
        if (repo.Contains("://")) return repo;              // a mirror: ask it directly
        var parts = repo.Split('/');
        if (parts.Length >= 3 && parts[0].Contains('.')) return "https://" + repo;
        if (parts.Length != 2) return null;                 // not owner/name
        return "https://github.com/" + repo;
    }

    private static async Task<bool?> ProbeAsync(string url, CancellationToken ct)
    {
        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Head, url);
            using var response = await Http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, ct);
            var code = (int)response.StatusCode;
            if (code is 404 or 410 or 451) return true;      // gone, DMCA'd or blocked
            if (code is >= 200 and < 400) return false;      // there
            if (code is 403 or 429) return null;             // rate limited: not a verdict
            return null;
        }
        catch
        {
            return null;                                     // offline is not "gone"
        }
    }

    private static Dictionary<string, Entry> Load()
    {
        lock (Gate)
        {
            if (_cache is not null) return _cache;
            try
            {
                if (File.Exists(CacheFile))
                    _cache = JsonSerializer.Deserialize<Dictionary<string, Entry>>(File.ReadAllText(CacheFile));
            }
            catch
            {
                // a damaged cache is simply a cache that starts empty
            }
            return _cache ??= new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
        }
    }

    private static void Save(Dictionary<string, Entry> store)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(CacheFile)!);
            lock (Gate)
                File.WriteAllText(CacheFile, JsonSerializer.Serialize(store));
        }
        catch
        {
            // remembering is a nicety
        }
    }
}
