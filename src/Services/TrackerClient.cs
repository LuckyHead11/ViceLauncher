using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Net.Security;
using System.Security.Authentication;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record TrackerResult(List<Effort> Top, DateTime? FetchedAt, bool Offline, string? Error,
    bool BuiltIn = false);

public static class TrackerClient
{
    private const string Url = "https://portwatch-vi.xyz/data/tracker.json";

    private static readonly HttpClient Http = new()
    {
        Timeout = TimeSpan.FromSeconds(25)
    };

    // A proxy, a VPN or an antivirus that breaks the TLS 1.3 handshake leaves 1.2 working, and the
    // failure looks only like "The SSL connection could not be established".
    private static readonly HttpClient HttpTls12 = new(new SocketsHttpHandler
    {
        SslOptions = new SslClientAuthenticationOptions
        {
            EnabledSslProtocols = SslProtocols.Tls12
        }
    })
    {
        Timeout = TimeSpan.FromSeconds(25)
    };

    /// A snapshot shipped inside the app. Without it, a first start on a network that cannot reach
    /// the tracker shows one bundled runner and nothing else.
    private static string FallbackPath => Path.Combine(AppContext.BaseDirectory, "Data", "tracker-fallback.json");

    public static async Task<TrackerResult> LoadAsync(bool force, CancellationToken ct = default,
                                                       bool cacheOnly = false)
    {
        PathService.EnsureLocal();
        var cache = PathService.TrackerCache;
        if (cacheOnly && File.Exists(cache))
        {
            var only = TryParseFile(cache);
            if (only is not null) return Success(cache, only, false, null);
        }
        var fresh = File.Exists(cache) && File.GetLastWriteTimeUtc(cache) > DateTime.UtcNow.AddHours(-3);

        if (!force && fresh)
        {
            var cached = TryParseFile(cache);
            if (cached is not null) return Success(cache, cached, false, null);
        }

        try
        {
            string text;
            try
            {
                text = await FetchAsync(Http, ct);
            }
            catch (Exception first) when (IsTlsFailure(first))
            {
                DebugLog.Write("tracker", "TLS handshake failed, retrying with TLS 1.2 · " + first.Message);
                text = await FetchAsync(HttpTls12, ct);
            }

            var parsed = Parse(text);
            if (parsed.Count == 0) throw new InvalidOperationException("tracker returned no usable ports");
            Directory.CreateDirectory(Path.GetDirectoryName(cache)!);
            await File.WriteAllTextAsync(cache, text, ct);
            return Success(cache, parsed, false, null);
        }
        catch (Exception ex)
        {
            return Offline(ex);
        }
    }

    private static async Task<string> FetchAsync(HttpClient client, CancellationToken ct)
    {
        using var req = new HttpRequestMessage(HttpMethod.Get, Url);
        req.Headers.UserAgent.ParseAdd("ViceLauncher/1.5 (+desktop launcher)");
        using var res = await client.SendAsync(req, HttpCompletionOption.ResponseContentRead, ct);
        res.EnsureSuccessStatusCode();
        return await res.Content.ReadAsStringAsync(ct);
    }

    private static bool IsTlsFailure(Exception ex)
    {
        for (Exception? e = ex; e is not null; e = e.InnerException)
        {
            if (e is AuthenticationException) return true;
            if (e.Message.Contains("SSL", StringComparison.OrdinalIgnoreCase)
                || e.Message.Contains("TLS", StringComparison.OrdinalIgnoreCase)) return true;
        }
        return false;
    }

    /// Cache first (it is at most as old as the last good fetch), then the snapshot we ship.
    private static TrackerResult Offline(Exception ex)
    {
        var cache = PathService.TrackerCache;
        var cached = File.Exists(cache) ? TryParseFile(cache) : null;
        if (cached is not null) return Success(cache, cached, true, ex.Message);

        var builtIn = File.Exists(FallbackPath) ? TryParseFile(FallbackPath) : null;
        if (builtIn is not null)
            return new TrackerResult(builtIn, File.GetLastWriteTimeUtc(FallbackPath), true,
                ex.Message + " — showing the list that shipped with this version", true);

        return new TrackerResult(new List<Effort>(), null, true, ex.Message);
    }

    private static TrackerResult Success(string cache, List<Effort> list, bool offline, string? error)
    {
        var stamp = File.Exists(cache) ? File.GetLastWriteTimeUtc(cache) : (DateTime?)null;
        return new TrackerResult(list, stamp, offline, error);
    }

    private static List<Effort>? TryParseFile(string path)
    {
        try
        {
            var list = Parse(File.ReadAllText(path));
            return list.Count == 0 ? null : list;
        }
        catch
        {
            return null;
        }
    }

    public static List<Effort> Parse(string json)
    {
        var result = new List<Effort>();
        using var doc = JsonDocument.Parse(json);
        if (!doc.RootElement.TryGetProperty("efforts", out var efforts) || efforts.ValueKind != JsonValueKind.Array)
            return result;

        foreach (var e in efforts.EnumerateArray())
        {
            if (e.ValueKind != JsonValueKind.Object) continue;

            var repo = Str(e, "repo");
            var tier = Str(e, "tier");
            var missing = e.TryGetProperty("stats", out var stats) && Bool(stats, "missing");
            var nuked = e.TryGetProperty("nuked", out var nk) && nk.ValueKind == JsonValueKind.Object;
            if (string.IsNullOrWhiteSpace(repo)) continue;
            if (!string.Equals(tier, "tracked", StringComparison.OrdinalIgnoreCase) &&
                !string.Equals(tier, "watchlist", StringComparison.OrdinalIgnoreCase)) continue;
            if (missing || nuked) continue;

            var id = Str(e, "id");
            if (string.IsNullOrWhiteSpace(id))
                id = Str(e, "name").ToLowerInvariant().Replace(' ', '-');
            if (!IsSafeId(id)) continue;

            var effort = new Effort
            {
                Id = id,
                Name = Str(e, "name"),
                Repo = repo,
                Approach = Str(e, "approach"),
                Target = Str(e, "target"),
                Summary = Str(e, "summary"),
                Gpu = Strings(e, "gpu"),
                Highlights = Strings(e, "highlights"),
                Blockers = Strings(e, "blockers"),
                BasedOn = Strings(e, "basedOn"),
                Stars = (int)Num(stats, "stars"),
                Missing = missing,
                Nuked = nuked
            };

            if (e.TryGetProperty("manualScore", out var manual) && manual.ValueKind == JsonValueKind.Number)
                effort.ManualScore = manual.GetDouble();

            if (e.TryGetProperty("groundwork", out var gw) && gw.ValueKind == JsonValueKind.Object)
            {
                effort.Groundwork = new GroundworkInfo
                {
                    Loader = Num(gw, "loader"),
                    Shaders = Num(gw, "shaders"),
                    Graphics = Num(gw, "graphics"),
                    Proven = Num(gw, "proven")
                };
            }

            if (e.TryGetProperty("gta", out var gta))
            {
                effort.Fps = Num(gta, "fps");
                effort.Story = Num(gta, "story");
                effort.Render = Num(gta, "render");
                effort.Stability = Num(gta, "stability");
                effort.Loads = Val(gta, "loads");
                effort.Boots = Val(gta, "boots");
                effort.Menu = Val(gta, "menu");
                effort.World = Val(gta, "world");
                effort.Playable = Val(gta, "playable");
            }

            if (e.TryGetProperty("proof", out var proof))
                effort.ProofUrl = Str(proof, "url");

            effort.Percent = Score.Percent(effort);
            result.Add(effort);
        }

        // The site ranks by score; equal scores go to the project with more stars.
        result = result
            .OrderByDescending(x => x.Percent)
            .ThenByDescending(x => x.Stars)
            .ToList();

        for (var i = 0; i < result.Count; i++) result[i].Rank = i + 1;
        return result;
    }

    /// <summary>The ladder values are 0, 0.5, 1, true or false depending on the entry.</summary>
    private static double Val(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object || !e.TryGetProperty(name, out var v)) return 0;
        return v.ValueKind switch
        {
            JsonValueKind.True => 1,
            JsonValueKind.Number => v.GetDouble(),
            _ => 0
        };
    }

    private static string Str(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object) return "";
        return e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
    }

    private static bool Bool(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object) return false;
        return e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.True;
    }

    private static double Num(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object) return 0;
        return e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number ? v.GetDouble() : 0;
    }

    private static string[] Strings(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object) return Array.Empty<string>();
        if (!e.TryGetProperty(name, out var v) || v.ValueKind != JsonValueKind.Array) return Array.Empty<string>();
        return v.EnumerateArray()
            .Where(x => x.ValueKind == JsonValueKind.String)
            .Select(x => x.GetString() ?? "")
            .Where(x => x.Length > 0)
            .ToArray();
    }

    // The id becomes a folder name under the workspace.
    private static bool IsSafeId(string id) =>
        !string.IsNullOrWhiteSpace(id) && id != "." && id != ".." &&
        id.IndexOfAny(Path.GetInvalidFileNameChars()) < 0 &&
        !id.Contains('\\') && !id.Contains('/');
}
