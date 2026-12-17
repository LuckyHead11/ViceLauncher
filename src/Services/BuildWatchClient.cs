using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record BuildWatchResult(List<Effort> Ports, DateTime? Updated, bool Offline, string? Error);

/// <summary>
/// buildwatch.online's own build list, read from the data file its page loads (builds.js). It is
/// the launcher's primary source: every build it carries comes from here with the site's measured
/// score, and a port that also appears in the tracker keeps these numbers, not the tracker's.
///
/// The file is a JS assignment around one JSON object; the object is what we parse.
/// </summary>
public static class BuildWatchClient
{
    private const string Url = "https://buildwatch.online/builds.js";
    private const string Source = "https://buildwatch.online/";

    private static readonly TimeSpan Fresh = TimeSpan.FromMinutes(10);
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(20) };

    private static string CachePath => Path.Combine(PathService.LocalRoot, "cache", "buildwatch.js");

    public static bool HasCache => File.Exists(CachePath);

    public static async Task<BuildWatchResult> LoadAsync(bool force, CancellationToken ct = default,
                                                          bool cacheOnly = false)
    {
        PathService.EnsureLocal();
        var cache = CachePath;
        if (cacheOnly && File.Exists(cache))
        {
            var only = ParseSafe(File.ReadAllText(cache));
            if (only.Count > 0) return new BuildWatchResult(only, File.GetLastWriteTimeUtc(cache), false, null);
        }
        var fresh = File.Exists(cache) && File.GetLastWriteTimeUtc(cache) > DateTime.UtcNow - Fresh;

        if (!force && fresh)
        {
            var cached = ParseSafe(File.ReadAllText(cache));
            if (cached.Count > 0) return new BuildWatchResult(cached, File.GetLastWriteTimeUtc(cache), false, null);
        }

        try
        {
            using var req = new HttpRequestMessage(HttpMethod.Get, Url);
            req.Headers.UserAgent.ParseAdd("ViceLauncher/1.2 (+desktop launcher)");
            using var res = await Http.SendAsync(req, HttpCompletionOption.ResponseContentRead, ct);
            res.EnsureSuccessStatusCode();

            var text = await res.Content.ReadAsStringAsync(ct);
            var ports = Parse(text);
            if (ports.Count == 0) throw new InvalidOperationException("the list carried no usable builds");

            Directory.CreateDirectory(Path.GetDirectoryName(cache)!);
            await File.WriteAllTextAsync(cache, text, ct);
            return new BuildWatchResult(ports, DateTime.UtcNow, false, null);
        }
        catch (Exception ex)
        {
            var cached = ParseSafe(File.Exists(cache) ? File.ReadAllText(cache) : "");
            return new BuildWatchResult(cached, null, cached.Count == 0, ex.Message);
        }
    }

    private static List<Effort> ParseSafe(string text)
    {
        try
        {
            return Parse(text);
        }
        catch
        {
            return new List<Effort>();
        }
    }

    public static List<Effort> Parse(string text)
    {
        var start = text.IndexOf('{');
        var end = text.LastIndexOf('}');
        if (start < 0 || end <= start) return new List<Effort>();

        using var doc = JsonDocument.Parse(text[start..(end + 1)]);
        var root = doc.RootElement;
        if (!root.TryGetProperty("projects", out var projects) || projects.ValueKind != JsonValueKind.Array)
            return new List<Effort>();

        var list = new List<Effort>();
        foreach (var project in projects.EnumerateArray())
        {
            try
            {
            var name = Str(project, "name");
            if (string.IsNullOrWhiteSpace(name)) continue;

            // A build with no repository is kept: the merge looks for a recipe that
            // installs it from somewhere else (Whiplash is hosted by the board itself).
            var repo = RepoOf(Str(project, "url"));
            var vendors = VendorList(project, "vendor").Select(v => v.ToLowerInvariant()).ToHashSet();
            var score = Num(project, "score");

            var effort = new Effort
            {
                Id = Slug(name),
                Name = name,
                Repo = repo,
                Summary = Str(project, "desc"),
                Approach = Str(project, "status"),
                Gpu = vendors.Contains("amd") && vendors.Contains("nvidia")
                    ? new[] { "AMD", "NVIDIA" }
                    : vendors.Contains("amd") ? new[] { "AMD" }
                    : vendors.Contains("nvidia") ? new[] { "NVIDIA" }
                    : Array.Empty<string>(),
                FromBuildWatch = true,
                Verified = project.TryGetProperty("verified", out var verified) && verified.ValueKind == JsonValueKind.True,
                ManualScore = score > 0 ? score : null,
                Percent = score,
                // A build that is listed here runs: the site only tracks builds it has driven.
                Loads = 1,
                Boots = 1,
                Menu = 1,
                World = 1,
                Playable = 1
            };

            if (project.TryGetProperty("metrics", out var metrics) && metrics.ValueKind == JsonValueKind.Object)
            {
                effort.Fps = Percent(Str(metrics, "fps"));
                effort.Story = Percent(Str(metrics, "story")) / 100.0;
                effort.Render = Percent(Str(metrics, "graphics")) / 100.0;
                effort.Stability = Percent(Str(metrics, "stability")) / 100.0;
            }

            effort.Highlights = Strings(project, "pros");
            effort.Blockers = Strings(project, "cons");
            if (effort.Percent <= 0) effort.Percent = Score.Percent(effort);
            list.Add(effort);
            }
            catch
            {
                // One entry the site changed shape of must not hide every other build.
            }
        }

        list.Sort((a, b) => b.Percent.CompareTo(a.Percent));
        return list;
    }

    /// <summary>
    /// "https://github.com/owner/name" becomes "owner/name"; any other host keeps its host, so a
    /// build on Gitea or GitLab (JAXE is on git.gtahub.st) is listed and its link still works.
    /// </summary>
    private static string RepoOf(string url)
    {
        url = (url ?? "").Trim();
        if (url.Length == 0) return "";
        if (!url.Contains("://")) url = "https://" + url.TrimStart('/');
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri)) return "";

        var host = uri.Host.ToLowerInvariant();
        if (host is not ("github.com" or "www.github.com" or "git.gtahub.st" or "git.larpcity.xyz" or "gitlab.com" or "codeberg.org"))
            return "";      // a forum thread or a profile page is not a repository

        var parts = uri.AbsolutePath.Trim('/').Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length < 2) return "";
        var name = parts[0] + "/" + parts[1];
        return host is "github.com" or "www.github.com" ? name : host + "/" + name;
    }

    /// <summary>The id a port gets when no recipe claims it: the name, lowercased and hyphenated.</summary>
    public static string Slug(string name)
    {
        var chars = name.Trim().ToLowerInvariant()
            .Select(c => char.IsLetterOrDigit(c) ? c : '-')
            .ToArray();
        var slug = string.Join('-', new string(chars).Split('-', StringSplitOptions.RemoveEmptyEntries));
        return slug.Length > 0 ? slug : "buildwatch-port";
    }

    private static string Str(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    /// <summary>A field that may be one string or an array of them (Build Watch uses both).</summary>
    private static IEnumerable<string> VendorList(JsonElement e, string name)
    {
        if (!e.TryGetProperty(name, out var value)) yield break;
        if (value.ValueKind == JsonValueKind.String)
        {
            var text = value.GetString();
            if (!string.IsNullOrWhiteSpace(text)) yield return text;
            yield break;
        }
        if (value.ValueKind != JsonValueKind.Array) yield break;
        foreach (var item in value.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.String) continue;
            var text = item.GetString();
            if (!string.IsNullOrWhiteSpace(text)) yield return text;
        }
    }

    private static double Num(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetDouble(out var d) ? d : 0;

    /// <summary>"85%" or "27" or "19 fps" becomes 85, 27, 19.</summary>
    private static double Percent(string text)
    {
        var digits = new string(text.Where(c => char.IsDigit(c) || c == '.').ToArray());
        return double.TryParse(digits, NumberStyles.Float, CultureInfo.InvariantCulture, out var value) ? value : 0;
    }

    private static string[] Strings(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Array
            ? v.EnumerateArray().Where(x => x.ValueKind == JsonValueKind.String)
                .Select(x => Tidy(x.GetString() ?? "")).Where(x => x.Length > 0).ToArray()
            : Array.Empty<string>();

    private static readonly Regex Swearing = new(
        @"\b(?:bull)?shit\b|\bfuck\w*|\bcrap\b|\bdamn\b|\bbitch\w*",
        RegexOptions.IgnoreCase | RegexOptions.Compiled | RegexOptions.CultureInvariant);

    /// <summary>Build Watch's pros and cons are written by other people; the wording is cleaned
    /// before it reaches this launcher, so nobody's profanity ends up on the board.</summary>
    private static string Tidy(string line) => Swearing.Replace(line, match =>
    {
        var word = match.Value.ToLowerInvariant();
        return word == "bullshit" ? "nonsense"
            : word.StartsWith("fuck", StringComparison.Ordinal) ? "mess"
            : word == "crap" ? "rubbish"
            : word == "damn" ? "very"
            : "poor";
    });
}
