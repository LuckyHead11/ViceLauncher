using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record HailsResult(List<Effort> Ports, bool Offline, string? Error);

/// <summary>
/// The top of vi.hails.app's port ladder, read from the plain-text rendition the site publishes for
/// tools (llms.txt). That is the site's own document, not its JSON API; the page itself needs scripts
/// to render the table, which is why the site asks tools to read this file instead.
///
/// The site asks for at most one fetch every ten minutes, so a fresh cached copy is reused and the
/// file is only downloaded when it is older than that.
/// </summary>
public static class HailsClient
{
    private const string Url = "https://vi.hails.app/llms.txt";
    private const string Source = "https://vi.hails.app/#overview";

    /// <summary>How many of the ladder's ports this launcher adds.</summary>
    public const int Take = 15;

    private static readonly TimeSpan Fresh = TimeSpan.FromMinutes(10);

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(20) };

    // "| 4 | [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | 63% | 9 of 25 | ... |"
    private static readonly Regex Row = new(
        @"^\|\s*(\d+)\s*\|\s*\[(.+?)\]\((https?://[^)\s]+)\)\s*\|\s*(\d+(?:\.\d+)?)%\s*\|\s*(\d+)\s+of\s+(\d+)\s*\|",
        RegexOptions.Compiled);

    private static string CachePath => Path.Combine(PathService.LocalRoot, "cache", "hails.txt");

    public static async Task<HailsResult> LoadAsync(bool force, CancellationToken ct = default)
    {
        PathService.EnsureLocal();
        var cache = CachePath;
        var fresh = File.Exists(cache) && File.GetLastWriteTimeUtc(cache) > DateTime.UtcNow - Fresh;

        if (!force && fresh)
        {
            var cached = ParseSafe(File.ReadAllText(cache));
            if (cached.Count > 0) return new HailsResult(cached, false, null);
        }

        try
        {
            using var req = new HttpRequestMessage(HttpMethod.Get, Url);
            req.Headers.UserAgent.ParseAdd("ViceLauncher/1.1 (+desktop launcher)");
            using var res = await Http.SendAsync(req, HttpCompletionOption.ResponseContentRead, ct);
            res.EnsureSuccessStatusCode();

            var text = await res.Content.ReadAsStringAsync(ct);
            var ports = Parse(text);
            if (ports.Count == 0) throw new InvalidOperationException("the ladder carried no usable ports");

            Directory.CreateDirectory(Path.GetDirectoryName(cache)!);
            await File.WriteAllTextAsync(cache, text, ct);
            return new HailsResult(ports, false, null);
        }
        catch (Exception ex)
        {
            // A stale copy is better than dropping the rows on every offline start.
            var fallback = File.Exists(cache) ? ParseSafe(File.ReadAllText(cache)) : new List<Effort>();
            return new HailsResult(fallback, true, ex.Message);
        }
    }

    /// <summary>The ladder's table as efforts, best first, capped at <see cref="Take"/>.</summary>
    public static List<Effort> Parse(string text)
    {
        var found = new List<Effort>();
        foreach (var line in (text ?? "").Split('\n'))
        {
            var m = Row.Match(line.Trim());
            if (!m.Success) continue;

            var repo = RepoFromUrl(m.Groups[3].Value);
            if (repo.Length == 0) continue;

            var percent = double.Parse(m.Groups[4].Value, System.Globalization.CultureInfo.InvariantCulture);
            var milestones = int.Parse(m.Groups[5].Value);
            var total = int.Parse(m.Groups[6].Value);

            found.Add(new Effort
            {
                Id = IdFromRepo(repo),
                Name = m.Groups[2].Value.Trim(),
                Repo = repo,
                // The site's ladder is reported on NVIDIA cards; that is the card a reader should assume.
                Gpu = new[] { "NVIDIA" },
                Percent = percent,
                // The milestones the site counts are the only completeness figure it publishes, so
                // they stand in for the graphics column and say so in the tooltip.
                Render = total > 0 ? (double)milestones / total : 0,
                Rank = int.Parse(m.Groups[1].Value),
                Summary = $"Listed by vi.hails.app at {percent:0}% ({milestones} of {total} milestones).",
                FromHails = true
            });
        }

        return found.OrderBy(e => e.Rank).Take(Take).ToList();
    }

    /// <summary>A stable folder-safe id from the repository, e.g. taynan-gt-vice-tay.</summary>
    public static string IdFromRepo(string repo)
    {
        var slug = new string((repo ?? "").ToLowerInvariant()
            .Select(c => char.IsLetterOrDigit(c) ? c : '-')
            .ToArray());
        slug = Regex.Replace(slug, "-{2,}", "-").Trim('-');
        return slug.Length > 0 ? slug : "hails-port";
    }

    /// <summary>"https://github.com/Owner/Repo.git" as "Owner/Repo"; Gitea mirrors named
    /// github/Owner--Repo keep the GitHub pair, and a host-only URL loses its host.</summary>
    public static string RepoFromUrl(string url)
    {
        var text = (url ?? "").Trim();
        var at = text.IndexOf("://", StringComparison.Ordinal);
        if (at >= 0)
        {
            var slash = text.IndexOf('/', at + 3);
            if (slash < 0) return "";
            text = text[(slash + 1)..];
        }
        else
        {
            var slash = text.IndexOf('/');
            var first = slash > 0 ? text[..slash] : text;
            if (first.Contains('.') || first.Contains(':')) text = slash < 0 ? "" : text[(slash + 1)..];
        }
        text = text.Trim('/');
        if (text.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) text = text[..^4];
        var parts = text.Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length < 2) return "";
        if (parts[0].Equals("github", StringComparison.OrdinalIgnoreCase) && parts[1].Contains("--"))
        {
            var sep = parts[1].IndexOf("--", StringComparison.Ordinal);
            if (sep > 0) return parts[1][..sep] + "/" + parts[1][(sep + 2)..];
        }
        return parts[0] + "/" + parts[1];
    }

    /// <summary>"Owner/Repo" in one case, for deciding whether two lists carry the same port.</summary>
    public static string RepoKey(string repo) => RepoFromUrl(repo).ToLowerInvariant();

    /// <summary>Where these rows come from, for the warning a reader sees on hover.</summary>
    public static string Warning =>
        $"From {Source} — listed there, not tested to work by this launcher.";

    private static List<Effort> ParseSafe(string text)
    {
        try { return Parse(text); }
        catch { return new List<Effort>(); }
    }
}
