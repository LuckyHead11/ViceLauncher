using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record UpdateStatus(
    bool Available,
    string? InstalledRef,
    string? LatestRef,
    string Url,
    string VersionLine,
    string VersionDetail);

/// <summary>
/// Small GitHub reader shared by the update checks. It sends If-None-Match with the last ETag,
/// and GitHub does not count a 304 against the 60-requests-an-hour anonymous limit, so pressing
/// Refresh repeatedly costs almost nothing.
/// </summary>
public static class GitHubApi
{
    private static readonly HttpClient Http = CreateClient();
    private static readonly Dictionary<string, (string ETag, string Body)> Cache =
        new(StringComparer.OrdinalIgnoreCase);
    private static readonly object Gate = new();

    public static bool RateLimited { get; private set; }
    public static DateTime? ResetAt { get; private set; }

    public static async Task<string?> GetAsync(string url, CancellationToken ct)
    {
        string? etag = null;
        string? cached = null;
        lock (Gate)
        {
            if (Cache.TryGetValue(url, out var hit))
            {
                etag = hit.ETag;
                cached = hit.Body;
            }
        }

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, url);
            if (!string.IsNullOrEmpty(etag))
                request.Headers.TryAddWithoutValidation("If-None-Match", etag);

            using var response = await Http.SendAsync(request, ct);

            if (response.StatusCode == HttpStatusCode.NotModified && cached is not null)
            {
                RateLimited = false;
                return cached;
            }

            if (!response.IsSuccessStatusCode)
            {
                RateLimited = response.StatusCode is HttpStatusCode.Forbidden or HttpStatusCode.TooManyRequests or HttpStatusCode.Unauthorized;
                if (RateLimited &&
                    response.Headers.TryGetValues("X-RateLimit-Reset", out var values) &&
                    long.TryParse(values.FirstOrDefault(), out var unix))
                {
                    ResetAt = DateTimeOffset.FromUnixTimeSeconds(unix).ToLocalTime().DateTime;
                }
                return null;
            }

            var body = await response.Content.ReadAsStringAsync(ct);
            var newEtag = response.Headers.ETag?.Tag;
            lock (Gate)
            {
                if (!string.IsNullOrEmpty(newEtag)) Cache[url] = (newEtag, body);
            }

            RateLimited = false;
            return body;
        }
        catch
        {
            return null;
        }
    }

    public static string UnavailableMessage() =>
        RateLimited && ResetAt is not null
            ? $"Could not check · GitHub allows 60 an hour, resets at {ResetAt:HH:mm}"
            : RateLimited
                ? "Could not check · GitHub rate limit reached"
                : "Could not check just now";

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromSeconds(20) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/1.5");
        client.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");
        return client;
    }
}

/// <summary>Asks the project's own repository whether the installed copy is behind.</summary>
public static class UpdateChecker
{
    /// <summary>Whether a release carries the file the recipe installs. A build that renamed its
    /// zip leaves the recipe's pattern matching nothing; one zip in the release is still the build
    /// (#211), which is what the install falls back to as well.</summary>
    public static bool CarriesBuild(PortRelease release, Recipe recipe) =>
        release.Assets.Any(a => Hardlinker.GlobMatch(a, recipe.Source.Asset))
        || release.Assets.Count(a => a.EndsWith(".zip", StringComparison.OrdinalIgnoreCase)) == 1;

    /// <summary>The newest release on a recipe's channel that carries a file it can install.</summary>
    public static PortRelease? ChannelRelease(IEnumerable<PortRelease> releases, Recipe recipe)
    {
        var list = releases.ToList();
        var exact = list.FirstOrDefault(r =>
            Hardlinker.GlobMatch(r.Tag, recipe.Source.Tag)
            && r.Assets.Any(a => Hardlinker.GlobMatch(a, recipe.Source.Asset)));
        if (exact is not null) return exact;
        // A renamed single zip only counts when nothing matches by name, so a test package with
        // one zip cannot win over the real channel build (#211).
        return list.FirstOrDefault(r =>
            Hardlinker.GlobMatch(r.Tag, recipe.Source.Tag)
            && r.Assets.Count(a => a.EndsWith(".zip", StringComparison.OrdinalIgnoreCase)) == 1);
    }

    private static string ReleasePageUrl(string repo)
    {
        repo = (repo ?? "").Trim().TrimEnd('/');
        if (repo.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) repo = repo[..^4];
        if (repo.Length == 0) return "";
        if (repo.Contains("://")) return repo + "/releases";
        return (repo.Split('/').Length >= 3 ? "https://" + repo : "https://github.com/" + repo) + "/releases";
    }

    public static async Task<UpdateStatus?> CheckAsync(Effort effort, Recipe recipe, PortState state, string portDir, CancellationToken ct)
    {
        if (!state.IsReady && !state.CanLaunch) return null;

        // A port the launcher downloads from a fixed address has no repository to compare: the
        // installed build is behind when the file the recipe names is not the one on disk. Checking
        // the repo's commit here is what made "update now" come back for ever.
        if (string.Equals(recipe.Source.Type, "url", StringComparison.OrdinalIgnoreCase))
            return UrlStatus(recipe, portDir, state);

        if (string.IsNullOrWhiteSpace(recipe.Repo)) return null;

        try
        {
            if (recipe.Source.Type == "release")
            {
                string tag;
                DateTime? published;

                if (!string.IsNullOrWhiteSpace(recipe.Source.Tag) || PortReleases.IsGitea(recipe.Repo))
                {
                    var releases = await PortReleases.ForRepoAsync(recipe.Repo, ct);
                    var hit = PortReleases.PickRelease(releases, recipe);
                    if (hit is null) return null;
                    tag = hit.Tag;
                    published = hit.Published;
                }
                else
                {
                    var json = await GitHubApi.GetAsync(
                        $"https://api.github.com/repos/{recipe.Repo}/releases/latest", ct);
                    if (json is null) return null;

                    using var doc = JsonDocument.Parse(json);
                    var root = doc.RootElement;
                    tag = root.TryGetProperty("tag_name", out var t) ? t.GetString() ?? "" : "";
                    if (tag.Length == 0) return null;
                    published = root.TryGetProperty("published_at", out var p) &&
                                DateTime.TryParse(p.GetString(), out var when)
                        ? when
                        : (DateTime?)null;
                }

                var installed = state.InstalledRef;
                bool behind;
                if (installed is null)
                {
                    behind = state.InstalledAt is null ||
                             (published is not null && published.Value.ToUniversalTime() > state.InstalledAt.Value.ToUniversalTime().AddMinutes(-5));
                }
                else
                {
                    behind = !string.Equals(tag, installed, StringComparison.OrdinalIgnoreCase);
                }

                var installedLabel = installed ?? "an older release";
                var latestLabel = published is null ? tag : $"{tag} · {Relative(published)}";

                return new UpdateStatus(behind, installed, tag,
                    ReleasePageUrl(recipe.Repo),
                    behind ? $"{installedLabel} → {tag}" : $"{tag} · up to date",
                    behind
                        ? $"installed {installedLabel} · latest {latestLabel} · update available"
                        : $"installed {installedLabel} · latest {latestLabel} · up to date");
            }

            if (recipe.IsUrl)
            {
                // A mirror on another host has no GitHub API, but git itself answers the same question.
                var remote = await Task.Run(() =>
                    Runner.RunCapture("git", portDir, $"ls-remote {recipe.CloneUrl} {recipe.Branch}"), ct);
                var mirrorSha = remote?.Split('\n')
                    .Select(l => l.Split('\t')[0].Trim())
                    .FirstOrDefault(s => s.Length > 0);
                if (string.IsNullOrWhiteSpace(mirrorSha)) return null;

                var currentRef = state.InstalledRef;
                if (string.IsNullOrWhiteSpace(currentRef))
                {
                    var appDir = System.IO.Path.Combine(portDir, "app");
                    currentRef = await Task.Run(() => Runner.RunCapture("git", appDir, "rev-parse HEAD"), ct);
                }
                if (string.IsNullOrWhiteSpace(currentRef)) return null;

                var behindMirror = !mirrorSha.StartsWith(currentRef, StringComparison.OrdinalIgnoreCase) &&
                                   !currentRef.StartsWith(mirrorSha, StringComparison.OrdinalIgnoreCase);
                var mirrorInstalled = Short(currentRef);
                var mirrorLatest = Short(mirrorSha);
                return new UpdateStatus(behindMirror, currentRef, mirrorSha, recipe.WebUrl,
                    behindMirror ? $"{mirrorInstalled} → {mirrorLatest}" : $"{mirrorInstalled} · up to date",
                    behindMirror
                        ? $"installed {mirrorInstalled} · latest {mirrorLatest} · update available"
                        : $"installed {mirrorInstalled} · latest {mirrorLatest} · up to date");
            }

            var commitJson = await GitHubApi.GetAsync(
                $"https://api.github.com/repos/{recipe.Repo}/commits/{recipe.Branch}", ct);
            if (commitJson is null) return null;

            using var commit = JsonDocument.Parse(commitJson);
            var root2 = commit.RootElement;
            var sha = root2.TryGetProperty("sha", out var s) ? s.GetString() ?? "" : "";
            if (sha.Length == 0) return null;

            DateTime? committed = null;
            string message = "";
            if (root2.TryGetProperty("commit", out var commitInfo))
            {
                if (commitInfo.TryGetProperty("committer", out var committer) &&
                    committer.TryGetProperty("date", out var date) &&
                    DateTime.TryParse(date.GetString(), out var at))
                    committed = at;
                if (commitInfo.TryGetProperty("message", out var msg))
                    message = (msg.GetString() ?? "").Split('\n')[0];
            }

            var current = state.InstalledRef;
            if (string.IsNullOrWhiteSpace(current))
            {
                // Spawning git takes up to seconds; do not block the UI thread for it.
                var appDir = System.IO.Path.Combine(portDir, "app");
                current = await Task.Run(() => Runner.RunCapture("git", appDir, "rev-parse HEAD"), ct);
            }

            if (string.IsNullOrWhiteSpace(current)) return null;

            var isBehind = !sha.StartsWith(current, StringComparison.OrdinalIgnoreCase) &&
                           !current.StartsWith(sha, StringComparison.OrdinalIgnoreCase);

            var installedShort = Short(current);
            var latestShort = Short(sha);
            var latestLabel2 = committed is null ? latestShort : $"{latestShort} · {Relative(committed)}";

            return new UpdateStatus(isBehind, current, sha,
                $"https://github.com/{recipe.Repo}/commits/{recipe.Branch}",
                isBehind ? $"{installedShort} → {latestShort}" : $"{installedShort} · up to date",
                isBehind
                    ? $"installed {installedShort} · latest {latestLabel2} · update available"
                    : $"installed {installedShort} · latest {latestLabel2} · up to date");
        }
        catch
        {
            return null;
        }
    }

    /// <summary>
    /// A download the recipe points at: the archive kept beside the port is compared with the
    /// checksum the recipe carries. Null when that cannot be told (no checksum), so the launcher
    /// never invents an update.
    /// </summary>
    public static UpdateStatus? UrlStatus(Recipe recipe, string portDir, PortState state)
    {
        if (!string.Equals(recipe.Source.Type, "url", StringComparison.OrdinalIgnoreCase)) return null;

        var address = recipe.Source.Url;
        if (string.IsNullOrWhiteSpace(address) || !Uri.TryCreate(address, UriKind.Absolute, out var uri))
            return null;

        var name = Path.GetFileName(uri.AbsolutePath);
        if (string.IsNullOrWhiteSpace(name))
            name = (string.IsNullOrWhiteSpace(recipe.Id) ? "download" : recipe.Id) + ".zip";

        var digest = string.IsNullOrWhiteSpace(recipe.Source.Sha256)
            ? null
            : "sha256:" + recipe.Source.Sha256.Trim().ToLowerInvariant();
        if (digest is null) return null;

        // Not kept (a cleaned folder, or an install from a different recipe): an update is the only
        // way to put the current download back on disk.
        var archive = Path.Combine(portDir, "archive", name);
        var behind = !File.Exists(archive) || !Checksums.Matches(archive, digest);

        var installed = string.IsNullOrWhiteSpace(state.InstalledRef) ? "an older download" : state.InstalledRef!;
        return new UpdateStatus(behind, installed, name, recipe.WebUrl,
            behind ? "a newer download is ready" : "downloaded build · up to date",
            behind
                ? "this build comes from a file the launcher downloads; the recipe now names a different one"
                : "matches the file the recipe downloads");
    }

    public static string Short(string? value)
    {
        if (string.IsNullOrEmpty(value)) return "unknown";
        if (value.StartsWith("board:", StringComparison.OrdinalIgnoreCase)) value = value[6..];
        return value.Length <= 7 ? value : value[..7];
    }

    private static string Relative(DateTime? when)
    {
        if (when is null) return "";
        var utc = when.Value.ToUniversalTime();
        var span = DateTime.UtcNow - utc;

        if (span.TotalMinutes < 60) return $"{(int)Math.Max(1, span.TotalMinutes)} min ago";
        if (span.TotalHours < 24) return $"{(int)span.TotalHours} h ago";
        if (span.TotalDays < 7) return $"{(int)span.TotalDays} d ago";
        return when.Value.ToLocalTime().ToString("d MMM");
    }
}
