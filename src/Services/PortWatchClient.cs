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

/// <summary>PortWatch-only source: tracker.json + community.json + README-backed Intel claims.</summary>
public static class PortWatchClient
{
    private const string TrackerUrl = "https://portwatch-vi.xyz/data/tracker.json";
    private const string CommunityUrl = "https://portwatch-vi.xyz/data/community.json";
    private const string ClaimsUrl = "https://portwatch-vi.xyz/assets/js/lab-engine.js";
    private static readonly TimeSpan Fresh = TimeSpan.FromHours(3);
    private const int RaceMax = 10;

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(25) };

    // A proxy, VPN or antivirus that breaks the TLS 1.3 handshake leaves 1.2 working.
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
    private static readonly Dictionary<string, string> IdAliases = new(StringComparer.OrdinalIgnoreCase)
    {
        ["larpcity"] = "cnf",
        ["larp-amd"] = "cnf-amd",
        ["gimmzy"] = "gimzzy",
    };

    private static readonly Dictionary<string, string[]> ClaimsFallback = new(StringComparer.OrdinalIgnoreCase)
    {
        ["victory-intel"] = new[] { "Intel" },
        ["clancy-larp"] = new[] { "Intel" },
        ["larp-amd"] = new[] { "Intel" },
        ["larp-amd-rdna1"] = new[] { "Intel" },
        ["port-live"] = new[] { "Intel" },
        ["projectmattia"] = new[] { "Intel" },
        ["leila"] = new[] { "Intel" },
        ["longroad"] = new[] { "Intel" },
        ["victory-lite"] = new[] { "Intel" },
        ["jlvi"] = new[] { "Intel" },
        ["miamivice"] = new[] { "Intel" },
        ["palmline"] = new[] { "Intel" },
    };

    private static string TrackerCache => Path.Combine(PathService.LocalRoot, "cache", "portwatch-tracker.json");
    private static string CommunityCache => Path.Combine(PathService.LocalRoot, "cache", "portwatch-community.json");
    private static string ClaimsCache => Path.Combine(PathService.LocalRoot, "cache", "portwatch-claims.json");
    private static string FallbackPath => Path.Combine(PathService.Assets, "portwatch-fallback.json");
    public static bool HasCache => File.Exists(TrackerCache) && File.Exists(CommunityCache);

    public static async Task<TrackerResult> LoadAsync(bool force, CancellationToken ct = default,
                                                      bool cacheOnly = false)
    {
        PathService.EnsureLocal();
        if (!force)
        {
            var cached = LoadCached(force: cacheOnly);
            if (cached is not null) return cached;
        }

        try
        {
            var tracker = await FetchAsync(TrackerUrl, ct);
            var community = await FetchAsync(CommunityUrl, ct);
            var claims = ClaimsFallback;
            try
            {
                claims = ParseIntelClaims(await FetchAsync(ClaimsUrl, ct));
            }
            catch
            {
                // keep the fallback claim table
            }
            var parsed = Parse(tracker, community, claims);
            if (parsed.Count == 0) throw new InvalidOperationException("PortWatch returned no usable ports");
            Directory.CreateDirectory(Path.GetDirectoryName(TrackerCache)!);
            await WriteAtomicAsync(TrackerCache, tracker, ct);
            await WriteAtomicAsync(CommunityCache, community, ct);
            await WriteAtomicAsync(ClaimsCache, JsonSerializer.Serialize(claims), ct);
            return new TrackerResult(parsed, DateTime.UtcNow, false, null);
        }
        catch (Exception ex)
        {
            DebugLog.Write("portwatch", "read failed: " + ex.Message);
            var cached = LoadCached(force: true);
            if (cached is not null)
                return cached with { Offline = true, Error = ex.Message };
            var builtIn = LoadFallback();
            if (builtIn is not null)
                return new TrackerResult(builtIn, null, true, ex.Message, true);
            return new TrackerResult(new List<Effort>(), null, true, ex.Message);
        }
    }

    private static async Task<string> FetchAsync(string url, CancellationToken ct)
    {
        try
        {
            return await FetchAsync(Http, url, ct);
        }
        catch (Exception first) when (IsTlsFailure(first))
        {
            DebugLog.Write("portwatch", "TLS handshake failed, retrying with TLS 1.2 - " + first.Message);
            return await FetchAsync(HttpTls12, url, ct);
        }
    }

    private static async Task<string> FetchAsync(HttpClient client, string url, CancellationToken ct)
    {
        using var req = new HttpRequestMessage(HttpMethod.Get, url);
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

    private static async Task WriteAtomicAsync(string path, string text, CancellationToken ct)
    {
        var part = path + ".part";
        await File.WriteAllTextAsync(part, text, ct);
        File.Move(part, path, overwrite: true);
    }

    private static TrackerResult? LoadCached(bool force)
    {
        if (!File.Exists(TrackerCache) || !File.Exists(CommunityCache)) return null;
        if (!force && File.GetLastWriteTimeUtc(TrackerCache) < DateTime.UtcNow - Fresh) return null;
        try
        {
            var claims = ClaimsFallback;
            if (File.Exists(ClaimsCache))
            {
                try
                {
                    claims = JsonSerializer.Deserialize<Dictionary<string, string[]>>(File.ReadAllText(ClaimsCache))
                             ?? ClaimsFallback;
                }
                catch
                {
                    claims = ClaimsFallback;
                }
            }
            var parsed = Parse(File.ReadAllText(TrackerCache), File.ReadAllText(CommunityCache), claims);
            if (parsed.Count == 0) return null;
            return new TrackerResult(parsed, File.GetLastWriteTimeUtc(TrackerCache), false, null);
        }
        catch
        {
            return null;
        }
    }

    private static List<Effort>? LoadFallback()
    {
        try
        {
            if (!File.Exists(FallbackPath)) return null;
            using var doc = JsonDocument.Parse(File.ReadAllText(FallbackPath));
            var root = doc.RootElement;
            var updated = root.TryGetProperty("updated", out var u) ? u.GetString() : "";
            var tracker = JsonSerializer.Serialize(new
            {
                updated,
                efforts = root.TryGetProperty("efforts", out var e) ? e : default
            });
            var community = JsonSerializer.Serialize(new
            {
                updated,
                builds = root.TryGetProperty("builds", out var b) ? b : default
            });
            var claims = root.TryGetProperty("claims", out var c)
                ? JsonSerializer.Deserialize<Dictionary<string, string[]>>(c.GetRawText()) ?? ClaimsFallback
                : ClaimsFallback;
            var list = Parse(tracker, community, claims);
            return list.Count > 0 ? list : null;
        }
        catch
        {
            return null;
        }
    }

    public static Dictionary<string, string[]> ParseIntelClaims(string text)
    {
        var result = new Dictionary<string, string[]>(ClaimsFallback, StringComparer.OrdinalIgnoreCase);
        var start = text.IndexOf("LAB_GPU_CLAIMS", StringComparison.Ordinal);
        if (start < 0) return result;
        var open = text.IndexOf('{', start);
        var close = open > 0 ? text.IndexOf("};", open, StringComparison.Ordinal) : -1;
        if (open < 0 || close < 0) return result;
        var body = text.Substring(open + 1, close - open - 1);
        foreach (var line in body.Split('\n'))
        {
            var colon = line.IndexOf(':');
            var brace = line.IndexOf('[');
            var end = line.IndexOf(']', brace < 0 ? 0 : brace);
            if (colon <= 0 || brace < colon || end <= brace) continue;
            var key = line[..colon].Trim().Trim('\'', '"', ',', ' ');
            if (key.Length == 0) continue;
            var values = line[(brace + 1)..end]
                .Split(',', StringSplitOptions.RemoveEmptyEntries)
                .Select(v => v.Trim().Trim('\'', '"'))
                .Where(v => v.Length > 0)
                .ToArray();
            if (values.Length > 0) result[key] = values;
        }
        return result;
    }

    public static string RepoKey(string repo)
    {
        var text = (repo ?? "").Trim().ToLowerInvariant();
        if (text.Length == 0) return "";
        var scheme = text.IndexOf("://", StringComparison.Ordinal);
        if (scheme >= 0) text = text[(scheme + 3)..];
        text = text.TrimEnd('/');
        if (text.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) text = text[..^4];
        if (text.StartsWith("www.", StringComparison.Ordinal)) text = text[4..];
        if (text.StartsWith("rad:", StringComparison.Ordinal)) return text;
        var parts = text.Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length == 0) return "";
        if (parts.Length == 1) return parts[0];
        if (parts.Length == 2) return parts[0] + "/" + parts[1];
        if (parts[0].Equals("git.gtahub.st", StringComparison.OrdinalIgnoreCase)
            && parts[1].Equals("github", StringComparison.OrdinalIgnoreCase) && parts[2].Contains("--"))
        {
            var sep = parts[2].IndexOf("--", StringComparison.Ordinal);
            return parts[2][..sep] + "/" + parts[2][(sep + 2)..];
        }
        return parts[^2] + "/" + parts[^1];
    }

    private static string CanonicalId(string rawId, string repo)
    {
        var byRepo = RecipeStore.IdForRepo(repo);
        if (!string.IsNullOrWhiteSpace(byRepo)) return byRepo!.ToLowerInvariant();
        var low = (rawId ?? "").Trim().ToLowerInvariant();
        if (IdAliases.TryGetValue(low, out var alias)) low = alias;
        if (RunnerCatalog.Has(low) || RecipeStore.HasRecipe(low)) return low;
        return low;
    }

    private static string RepoForExisting(string id)
    {
        var runner = RunnerCatalog.Find(id);
        if (runner is not null)
        {
            var repo = runner.Recipe?.Repo ?? "";
            if (repo.Length == 0) repo = runner.Repo ?? "";
            if (repo.Length > 0) return repo;
        }
        try
        {
            var recipe = RecipeStore.TryLoad(id);
            if (recipe is not null)
            {
                if (!string.IsNullOrWhiteSpace(recipe.Repo)) return recipe.Repo;
                if (!string.IsNullOrWhiteSpace(recipe.Homepage)) return recipe.Homepage;
            }
        }
        catch
        {
        }
        return "";
    }

    private static string[] GpuNames(IEnumerable<string> values)
    {
        var outList = new List<string>();
        foreach (var value in values ?? Array.Empty<string>())
        {
            var v = (value ?? "").Trim();
            if (v.Length == 0) continue;
            var low = v.ToLowerInvariant();
            var name = low.Contains("nvidia") ? "NVIDIA"
                : low.Contains("amd") || low.Contains("radeon") ? "AMD"
                : low.Contains("intel") ? "Intel" : v;
            if (!outList.Contains(name, StringComparer.OrdinalIgnoreCase)) outList.Add(name);
        }
        return outList.ToArray();
    }

    public static string[] NormalizeGpuNames(IEnumerable<string>? values) =>
        GpuNames(values ?? Array.Empty<string>());

    public static string[] MergeGpuNames(IEnumerable<string>? current, IEnumerable<string>? extra)
    {
        var merged = (current ?? Array.Empty<string>()).ToList();
        foreach (var g in GpuNames((extra ?? Array.Empty<string>()).Concat(current ?? Array.Empty<string>())))
            if (!merged.Contains(g, StringComparer.OrdinalIgnoreCase)) merged.Add(g);
        return merged.ToArray();
    }

    private static void MergeGpu(Effort effort, IEnumerable<string> gpus)
    {
        effort.Gpu = MergeGpuNames(effort.Gpu, gpus);
    }

    private static bool TryNumber(JsonElement e, string name, out double value)
    {
        value = 0;
        if (e.ValueKind != JsonValueKind.Object || !e.TryGetProperty(name, out var v)
            || v.ValueKind != JsonValueKind.Number) return false;
        value = v.GetDouble();
        return double.IsFinite(value);
    }

    private static bool HasNumberField(JsonElement e, string name) =>
        TryNumber(e, name, out _);

    private static bool ModeMisses(JsonElement mode, bool syntheticGta, JsonElement gta)
    {
        var need = mode.ValueKind == JsonValueKind.Object
                   && mode.TryGetProperty("need", out var n) && n.ValueKind == JsonValueKind.Object ? n : default;
        foreach (var (part, fields) in new[]
                 {
                     ("perf", new[] { "fps" }),
                     ("render", new[] { "render" }),
                     ("memory", new[] { "vramGb", "ramGb" })
                 })
        {
            var has = fields.Any(f => HasNumberField(gta, f)
                                      || (syntheticGta && (f == "fps" || f == "render") && HasNumberField(mode, f)));
            if (!has && !(need.ValueKind == JsonValueKind.Object
                          && need.TryGetProperty(part, out var nv) && nv.ValueKind == JsonValueKind.Number
                          && nv.GetDouble() == 0))
                return true;
        }
        return false;
    }

    /// <summary>The front-page race's first ten build ids (score, testers), mirroring app.js/lab-engine.js.</summary>
    private static List<string> RaceTopBuildIds(JsonElement communityRoot, JsonElement trackerRoot)
    {
        var ranked = new List<(double Score, double Testers, string Id)>();
        var builds = communityRoot.TryGetProperty("builds", out var b) && b.ValueKind == JsonValueKind.Object
            ? b : default;
        if (builds.ValueKind != JsonValueKind.Object) return new List<string>();
        var nuked = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (trackerRoot.TryGetProperty("nukedBuilds", out var nk) && nk.ValueKind == JsonValueKind.Array)
            foreach (var n in nk.EnumerateArray())
                if (n.ValueKind == JsonValueKind.Object && Str(n, "lab") is { Length: > 0 } lab)
                    nuked.Add(lab);

        foreach (var prop in builds.EnumerateObject())
        {
            var build = prop.Value;
            if (build.ValueKind != JsonValueKind.Object) continue;
            var bid = prop.Name.Trim().ToLowerInvariant();
            var status = Str(build, "status");
            if (status.Length > 0 && !status.Equals("testing", StringComparison.OrdinalIgnoreCase)) continue;
            if (nuked.Contains(bid)) continue;
            var modes = build.TryGetProperty("modes", out var md) && md.ValueKind == JsonValueKind.Object ? md : default;
            var m = modes.ValueKind == JsonValueKind.Object
                    && modes.TryGetProperty("on", out var mo) && mo.ValueKind == JsonValueKind.Object ? mo : default;
            var rtOn = Str(build, "rt").Equals("on", StringComparison.OrdinalIgnoreCase);
            var hasTesters = false;
            var testers = 0.0;
            if (rtOn)
            {
                hasTesters = TryNumber(m, "testers", out testers) || TryNumber(build, "testers", out testers);
            }
            else hasTesters = TryNumber(m, "testers", out testers);
            if (!hasTesters || testers < 25) continue;
            var underReview = m.ValueKind == JsonValueKind.Object ? Bool(m, "burst") : rtOn && Bool(build, "burst");
            if (underReview) continue;

            var playable = false;
            var syntheticGta = false;
            var gta = default(JsonElement);
            if (m.ValueKind == JsonValueKind.Object
                && m.TryGetProperty("lab", out var ml) && ml.ValueKind == JsonValueKind.Object)
            {
                playable = Bool(ml, "playable");
                if (m.TryGetProperty("gta", out var mg) && mg.ValueKind == JsonValueKind.Object) gta = mg;
            }
            else if (rtOn && build.TryGetProperty("lab", out var bl) && bl.ValueKind == JsonValueKind.Object)
            {
                playable = Bool(bl, "playable");
                if (build.TryGetProperty("gta", out var bg) && bg.ValueKind == JsonValueKind.Object) gta = bg;
            }
            else
            {
                syntheticGta = true;
                if (TryNumber(m, "score", out var sm)) playable = sm >= 30;
            }
            if (playable && ModeMisses(m, syntheticGta, gta)) continue;

            double scoreView;
            var testersView = 0.0;
            if (rtOn)
            {
                var lab = build.TryGetProperty("lab", out var bl2) && bl2.ValueKind == JsonValueKind.Object ? bl2 : default;
                if (!TryNumber(lab, "score", out scoreView)) continue;
                testersView = testers;
            }
            else if (m.ValueKind == JsonValueKind.Object
                     && m.TryGetProperty("lab", out var ml2) && ml2.ValueKind == JsonValueKind.Object)
            {
                if (!TryNumber(ml2, "score", out scoreView)) continue;
                TryNumber(m, "testers", out testersView);
            }
            else
            {
                if (!TryNumber(m, "score", out scoreView)) continue;
                TryNumber(m, "testers", out testersView);
            }
            ranked.Add((scoreView, testersView, bid));
        }
        return ranked.OrderByDescending(r => r.Score).ThenByDescending(r => r.Testers)
            .Take(RaceMax).Select(r => r.Id).ToList();
    }

    private static void ApplyMetrics(Effort effort, JsonElement gta)
    {
        if (gta.ValueKind != JsonValueKind.Object) return;
        var fps = Num(gta, "fps");
        var render = Num(gta, "render");
        var story = Num(gta, "story");
        var stability = Num(gta, "stability");
        if (fps > 0) effort.Fps = fps;
        if (render > 0) effort.Render = render;
        if (story > 0) effort.Story = story;
        if (stability > 0) effort.Stability = stability;
        if (Num(gta, "vramGb") > 0) effort.VramGb = Num(gta, "vramGb");
        if (Num(gta, "ramGb") > 0) effort.RamGb = Num(gta, "ramGb");
        if (Val(gta, "loads") > 0) effort.Loads = Val(gta, "loads");
        if (Val(gta, "boots") > 0) effort.Boots = Val(gta, "boots");
        if (Val(gta, "menu") > 0) effort.Menu = Val(gta, "menu");
        if (Val(gta, "world") > 0) effort.World = Val(gta, "world");
        if (Val(gta, "playable") > 0) effort.Playable = Val(gta, "playable");
    }

    public static List<Effort> Parse(string trackerJson, string communityJson, Dictionary<string, string[]>? claims = null)
    {
        claims ??= ClaimsFallback;
        using var trackerDoc = JsonDocument.Parse(trackerJson);
        using var communityDoc = JsonDocument.Parse(communityJson);
        var trackerRoot = trackerDoc.RootElement;
        var communityRoot = communityDoc.RootElement;
        var builds = communityRoot.TryGetProperty("builds", out var b) && b.ValueKind == JsonValueKind.Object
            ? b : default;
        var trackerIndex = new Dictionary<string, JsonElement>(StringComparer.OrdinalIgnoreCase);
        var trackerRepoIndex = new Dictionary<string, JsonElement>(StringComparer.OrdinalIgnoreCase);
        if (trackerRoot.TryGetProperty("efforts", out var effortsList) && effortsList.ValueKind == JsonValueKind.Array)
        {
            foreach (var item in effortsList.EnumerateArray())
            {
                if (item.ValueKind != JsonValueKind.Object) continue;
                var tier = Str(item, "tier");
                if (!tier.Equals("tracked", StringComparison.OrdinalIgnoreCase)
                    && !tier.Equals("watchlist", StringComparison.OrdinalIgnoreCase)) continue;
                var stats = item.TryGetProperty("stats", out var st) && st.ValueKind == JsonValueKind.Object ? st : default;
                var missing = stats.ValueKind == JsonValueKind.Object && Bool(stats, "missing");
                var nuked = item.TryGetProperty("nuked", out var nk) && nk.ValueKind == JsonValueKind.Object;
                var repo = Str(item, "repo");
                if (missing || nuked || string.IsNullOrWhiteSpace(repo)) continue;
                var pid = Str(item, "id");
                if (string.IsNullOrWhiteSpace(pid)) pid = Str(item, "name").ToLowerInvariant().Replace(' ', '-');
                if (!IsSafeId(pid)) continue;
                trackerIndex[pid] = item;
                var key = RepoKey(repo);
                if (key.Length > 0) trackerRepoIndex[key] = item;
            }
        }

        var ordered = new List<Effort>();
        var byId = new Dictionary<string, Effort>(StringComparer.OrdinalIgnoreCase);
        var byRepo = new Dictionary<string, Effort>(StringComparer.OrdinalIgnoreCase);

        void Combine(Effort old, Effort fresh)
        {
            if ((fresh.Percent > old.Percent) && fresh.Fps > 0)
            {
                old.Fps = fresh.Fps;
                old.Render = fresh.Render;
                old.Story = fresh.Story;
                old.Stability = fresh.Stability;
                old.Percent = fresh.Percent;
                old.ManualScore = fresh.ManualScore;
                old.VramGb = fresh.VramGb;
                old.RamGb = fresh.RamGb;
                old.MemoryScore = fresh.MemoryScore;
                old.Name = fresh.Name;
            }
            if (old.Repo.Length == 0 && fresh.Repo.Length > 0) old.Repo = fresh.Repo;
            if (old.Summary.Length == 0) old.Summary = fresh.Summary;
            if (old.Highlights.Length == 0) old.Highlights = fresh.Highlights;
            if (old.Blockers.Length == 0) old.Blockers = fresh.Blockers;
            MergeGpu(old, fresh.Gpu);
            old.Verified = old.Verified || fresh.Verified;
            if (old.Platform.Length == 0 && fresh.Platform.Length > 0) old.Platform = fresh.Platform;
            if (old.LinuxFit == 0 && fresh.LinuxFit > 0) old.LinuxFit = fresh.LinuxFit;
        }

        void Add(Effort effort)
        {
            if (string.IsNullOrWhiteSpace(effort.Id) || !IsSafeId(effort.Id)) return;
            var key = RepoKey(effort.Repo);
            if (key.Length > 0 && byRepo.TryGetValue(key, out var existingRepo))
            {
                Combine(existingRepo, effort);
                return;
            }
            if (byId.TryGetValue(effort.Id, out var existingId))
            {
                Combine(existingId, effort);
                return;
            }
            byId[effort.Id] = effort;
            if (key.Length > 0) byRepo[key] = effort;
            ordered.Add(effort);
        }

        void ApplyTrackerMeta(Effort effort, JsonElement item, bool metrics)
        {
            var tid = Str(item, "id").ToLowerInvariant();
            var name = Str(item, "name");
            if (name.Length > 0 && (effort.Name.Length == 0 || effort.Legacy)) effort.Name = name;
            if (effort.Summary.Length == 0) effort.Summary = Str(item, "summary");
            if (effort.Approach.Length == 0) effort.Approach = Str(item, "approach");
            if (effort.Target.Length == 0) effort.Target = Str(item, "target");
            if (effort.Highlights.Length == 0) effort.Highlights = Strings(item, "highlights");
            if (effort.Blockers.Length == 0) effort.Blockers = Strings(item, "blockers");
            if (effort.BasedOn.Length == 0) effort.BasedOn = Strings(item, "basedOn");
            var stats = item.TryGetProperty("stats", out var st) && st.ValueKind == JsonValueKind.Object ? st : default;
            if (stats.ValueKind == JsonValueKind.Object && effort.Stars == 0)
                effort.Stars = (int)Num(stats, "stars");
            if (effort.ManualScore is null && item.TryGetProperty("manualScore", out var manual)
                && manual.ValueKind == JsonValueKind.Number)
                effort.ManualScore = manual.GetDouble();
            if (effort.Groundwork is null && item.TryGetProperty("groundwork", out var gw)
                && gw.ValueKind == JsonValueKind.Object)
                effort.Groundwork = new GroundworkInfo
                {
                    Loader = Num(gw, "loader"), Shaders = Num(gw, "shaders"),
                    Graphics = Num(gw, "graphics"), Proven = Num(gw, "proven")
                };
            if (metrics && item.TryGetProperty("gta", out var gta)) ApplyMetrics(effort, gta);
            MergeGpu(effort, Strings(item, "gpu"));
            if (claims.TryGetValue(tid, out var claimed)) MergeGpu(effort, claimed);
            if (effort.Platform.Length == 0)
            {
                var runner = RunnerCatalog.Find(effort.Id);
                if (runner is not null)
                {
                    effort.Platform = runner.Platform ?? "";
                    if (effort.LinuxFit == 0) effort.LinuxFit = runner.LinuxFit;
                }
            }
            var repo = RepoForExisting(effort.Id);
            if (effort.Repo.Length == 0 && repo.Length > 0) effort.Repo = repo;
            if (!string.IsNullOrWhiteSpace(Str(item, "verified"))) effort.Verified = true;
        }

        Effort MakeTracker(JsonElement item)
        {
            var effort = new Effort
            {
                Id = Str(item, "id"),
                Name = Str(item, "name"),
                Repo = Str(item, "repo"),
                Approach = Str(item, "approach"),
                Target = Str(item, "target"),
                Summary = Str(item, "summary"),
                Gpu = GpuNames(Strings(item, "gpu")),
                Highlights = Strings(item, "highlights"),
                Blockers = Strings(item, "blockers"),
                BasedOn = Strings(item, "basedOn"),
                FromPortwatch = true
            };
            var stats = item.TryGetProperty("stats", out var st) && st.ValueKind == JsonValueKind.Object ? st : default;
            if (stats.ValueKind == JsonValueKind.Object) effort.Stars = (int)Num(stats, "stars");
            if (item.TryGetProperty("manualScore", out var manual) && manual.ValueKind == JsonValueKind.Number)
                effort.ManualScore = manual.GetDouble();
            if (item.TryGetProperty("groundwork", out var gw) && gw.ValueKind == JsonValueKind.Object)
                effort.Groundwork = new GroundworkInfo
                {
                    Loader = Num(gw, "loader"), Shaders = Num(gw, "shaders"),
                    Graphics = Num(gw, "graphics"), Proven = Num(gw, "proven")
                };
            if (item.TryGetProperty("gta", out var gta)) ApplyMetrics(effort, gta);
            if (item.TryGetProperty("proof", out var proof)) effort.ProofUrl = Str(proof, "url");
            return effort;
        }

        if (builds.ValueKind == JsonValueKind.Object)
        {
            foreach (var prop in builds.EnumerateObject())
            {
                var build = prop.Value;
                if (build.ValueKind != JsonValueKind.Object) continue;
                var status = Str(build, "status");
                if (status.Length > 0 && !status.Equals("testing", StringComparison.OrdinalIgnoreCase)) continue;
                var bid = prop.Name.Trim().ToLowerInvariant();
                var repo = Str(build, "repo");
                var canon = CanonicalId(bid, repo);
                if (repo.Length == 0) repo = RepoForExisting(canon);
                if (repo.Length == 0 || !IsSafeId(canon)) continue;
                var effort = new Effort
                {
                    Id = canon,
                    Name = Str(build, "name").Length > 0 ? Str(build, "name") : canon,
                    Repo = repo,
                    FromPortwatch = true
                };
                var gpuList = new List<string>();
                if (build.TryGetProperty("byVendor", out var vendors) && vendors.ValueKind == JsonValueKind.Object)
                    foreach (var v in vendors.EnumerateObject()) gpuList.Add(v.Name);
                if (claims.TryGetValue(bid, out var claimed)) gpuList.AddRange(claimed);
                effort.Gpu = GpuNames(gpuList);
                var key = RepoKey(repo);
                JsonElement fallback = default;
                var hasFallback = trackerIndex.TryGetValue(bid, out fallback)
                                  || (key.Length > 0 && trackerRepoIndex.TryGetValue(key, out fallback));
                if (hasFallback) ApplyTrackerMeta(effort, fallback, metrics: true);
                if (build.TryGetProperty("gta", out var gta))
                {
                    var fps = Num(gta, "fps");
                    var render = Num(gta, "render");
                    var story = Num(gta, "story");
                    var stability = Num(gta, "stability");
                    if (fps > 0) effort.Fps = fps;
                    if (render > 0) effort.Render = render;
                    if (story > 0) effort.Story = story;
                    if (stability > 0) effort.Stability = stability;
                    if (Num(gta, "vramGb") > 0) effort.VramGb = Num(gta, "vramGb");
                    if (Num(gta, "ramGb") > 0) effort.RamGb = Num(gta, "ramGb");
                    if (Val(gta, "loads") > 0) effort.Loads = Val(gta, "loads");
                    if (Val(gta, "boots") > 0) effort.Boots = Val(gta, "boots");
                    if (Val(gta, "menu") > 0) effort.Menu = Val(gta, "menu");
                    if (Val(gta, "world") > 0) effort.World = Val(gta, "world");
                    if (Val(gta, "playable") > 0) effort.Playable = Val(gta, "playable");
                }
                if (build.TryGetProperty("lab", out var lab) && lab.ValueKind == JsonValueKind.Object)
                {
                    if (lab.TryGetProperty("tracks", out var tracks) && tracks.ValueKind == JsonValueKind.Object)
                        effort.MemoryScore = Num(tracks, "memory");
                    if (lab.TryGetProperty("score", out var scoreEl) && scoreEl.ValueKind == JsonValueKind.Number)
                        effort.ManualScore = scoreEl.GetDouble();
                }
                var runner = RunnerCatalog.Find(canon);
                if (runner is not null)
                {
                    if (effort.Platform.Length == 0) effort.Platform = runner.Platform ?? "";
                    if (effort.LinuxFit == 0) effort.LinuxFit = runner.LinuxFit;
                }
                effort.Percent = Score.Percent(effort);
                Add(effort);
            }
        }

        if (trackerRoot.TryGetProperty("efforts", out var trackerEfforts) && trackerEfforts.ValueKind == JsonValueKind.Array)
        {
            foreach (var item in trackerEfforts.EnumerateArray())
            {
                if (item.ValueKind != JsonValueKind.Object) continue;
                var tier = Str(item, "tier");
                if (!tier.Equals("tracked", StringComparison.OrdinalIgnoreCase)
                    && !tier.Equals("watchlist", StringComparison.OrdinalIgnoreCase)) continue;
                var stats = item.TryGetProperty("stats", out var st) && st.ValueKind == JsonValueKind.Object ? st : default;
                var missing = stats.ValueKind == JsonValueKind.Object && Bool(stats, "missing");
                var nuked = item.TryGetProperty("nuked", out var nk) && nk.ValueKind == JsonValueKind.Object;
                var repo = Str(item, "repo");
                if (missing || nuked || string.IsNullOrWhiteSpace(repo)) continue;
                var tid = Str(item, "id");
                if (string.IsNullOrWhiteSpace(tid)) tid = Str(item, "name").ToLowerInvariant().Replace(' ', '-');
                var canon = CanonicalId(tid, repo);
                if (!IsSafeId(canon)) continue;
                var key = RepoKey(repo);
                if (byId.TryGetValue(canon, out var existing) || (key.Length > 0 && byRepo.TryGetValue(key, out existing)))
                {
                    if (existing is not null) ApplyTrackerMeta(existing, item, metrics: false);
                    continue;
                }
                var effort = MakeTracker(item);
                effort.Id = canon;
                effort.FromPortwatch = true;
                ApplyTrackerMeta(effort, item, metrics: true);
                effort.Percent = Score.Percent(effort);
                Add(effort);
            }
        }

        var xm = byId.TryGetValue("victory-xmem", out var xmFound) ? xmFound
            : byRepo.TryGetValue(RepoKey("lobomfz/VIctory-xmem"), out var xmRepo) ? xmRepo : null;
        var xmRunner = RunnerCatalog.Find("victory-xmem");
        if (xm is null && xmRunner is not null)
        {
            xm = new Effort
            {
                Id = "victory-xmem",
                Name = xmRunner.Name ?? "VIctory xmem",
                Platform = xmRunner.Platform ?? "linux",
                LinuxFit = xmRunner.LinuxFit > 0 ? xmRunner.LinuxFit : 96,
                Repo = xmRunner.Recipe?.Repo ?? xmRunner.Repo ?? "",
                Gpu = GpuNames(xmRunner.Gpu ?? new[] { "AMD" }),
                Verified = xmRunner.Verified,
                Approach = xmRunner.Approach ?? "Native Linux runtime",
                Summary = xmRunner.Notes ?? "",
                Fps = xmRunner.Fps,
                Render = xmRunner.Render,
                Story = xmRunner.Story,
                Stability = xmRunner.Stability,
                Loads = xmRunner.Fps > 0 ? 1 : 0,
                Boots = xmRunner.Fps > 0 ? 1 : 0,
                Menu = xmRunner.Fps > 0 ? 1 : 0,
                World = xmRunner.Fps > 0 ? 1 : 0,
                Playable = xmRunner.Fps > 0 ? 1 : 0,
                FromPortwatch = true
            };
            xm.Percent = xmRunner.Percent > 0 ? xmRunner.Percent : Score.Percent(xm);
            Add(xm);
        }
        if (xm is not null)
        {
            if (xm.Platform.Length == 0)
                xm.Platform = xmRunner?.Platform is { Length: > 0 } p ? p : "linux";
            if (xm.LinuxFit == 0) xm.LinuxFit = xmRunner?.LinuxFit > 0 ? xmRunner.LinuxFit : 96;
            if (xmRunner is not null)
            {
                MergeGpu(xm, xmRunner.Gpu is { Length: > 0 } rg ? rg : new[] { "AMD" });
                if (xm.Fps <= 0 && xmRunner.Fps > 0)
                {
                    xm.Fps = xmRunner.Fps;
                    xm.Render = xmRunner.Render;
                    xm.Story = xmRunner.Story;
                    xm.Stability = xmRunner.Stability;
                    xm.Loads = xm.Boots = xm.Menu = xm.World = xm.Playable = 1;
                    if (xm.Percent <= 0) xm.Percent = xmRunner.Percent > 0 ? xmRunner.Percent : Score.Percent(xm);
                }
            }
        }

        // Runner metadata is authoritative for GPU targets and available measurements when the
        // tracker/community data does not carry them (larp-more-better on AMD, for example).
        foreach (var effort in byId.Values.ToList())
        {
            var runner = RunnerCatalog.Find(effort.Id);
            if (runner is null) continue;
            // A shipped runner that targets one vendor and only runs natively on Linux is authoritative
            // for the GPU list: community reports from other vendors or Windows do not widen its targets.
            if (string.Equals(runner.Platform, "linux", StringComparison.OrdinalIgnoreCase)
                && runner.Gpu is { Length: > 0 })
                effort.Gpu = NormalizeGpuNames(runner.Gpu);
            else
                MergeGpu(effort, runner.Gpu ?? Array.Empty<string>());
            if (effort.Repo.Length == 0)
                effort.Repo = runner.Recipe?.Repo is { Length: > 0 } rr ? rr : runner.Repo ?? "";
            if (effort.Platform.Length == 0) effort.Platform = runner.Platform ?? "";
            if (effort.LinuxFit == 0) effort.LinuxFit = runner.LinuxFit;
            if (effort.Summary.Length == 0) effort.Summary = runner.Notes ?? "";
            if (effort.Fps <= 0 && runner.Fps > 0)
            {
                effort.Fps = runner.Fps;
                if (effort.Render <= 0) effort.Render = runner.Render;
                if (effort.Story <= 0) effort.Story = runner.Story;
                if (effort.Stability <= 0) effort.Stability = runner.Stability;
                if (effort.Playable <= 0) effort.Loads = effort.Boots = effort.Menu = effort.World = effort.Playable = 1;
                if (effort.Percent <= 0)
                    effort.Percent = runner.Percent > 0 ? runner.Percent : Score.Percent(effort);
            }
        }

        // Trim PortWatch to the front-page race's top ten, always keeping victory-xmem.
        var topIds = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var raw in RaceTopBuildIds(communityRoot, trackerRoot))
        {
            var buildRepo = "";
            if (builds.ValueKind == JsonValueKind.Object)
            {
                foreach (var prop in builds.EnumerateObject())
                    if (prop.Name.Equals(raw, StringComparison.OrdinalIgnoreCase))
                    {
                        buildRepo = Str(prop.Value, "repo");
                        break;
                    }
            }
            var canon = CanonicalId(raw, buildRepo);
            if (!string.IsNullOrWhiteSpace(canon)) topIds.Add(canon);
        }
        var result = ordered
            .Where(e => topIds.Contains(e.Id) || string.Equals(e.Id, "victory-xmem", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(e => e.Percent)
            .ThenByDescending(e => e.Stars)
            .ThenBy(e => e.Name, StringComparer.OrdinalIgnoreCase)
            .ToList();
        for (var i = 0; i < result.Count; i++) result[i].Rank = i + 1;
        return result;
    }

    private static double Val(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object || !e.TryGetProperty(name, out var v)) return 0;
        return v.ValueKind switch { JsonValueKind.True => 1, JsonValueKind.Number => v.GetDouble(), _ => 0 };
    }

    private static string Str(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object) return "";
        return e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
    }

    private static bool Bool(JsonElement e, string name) =>
        e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.True;

    private static double Num(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object) return 0;
        return e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number ? v.GetDouble() : 0;
    }

    private static string[] Strings(JsonElement e, string name)
    {
        if (e.ValueKind != JsonValueKind.Object || !e.TryGetProperty(name, out var v)
            || v.ValueKind != JsonValueKind.Array) return Array.Empty<string>();
        return v.EnumerateArray().Where(x => x.ValueKind == JsonValueKind.String)
            .Select(x => x.GetString() ?? "").Where(x => x.Length > 0).ToArray();
    }

    private static bool IsSafeId(string id) =>
        !string.IsNullOrWhiteSpace(id) && id != "." && id != ".."
        && id.IndexOfAny(Path.GetInvalidFileNameChars()) < 0
        && !id.Contains('\\') && !id.Contains('/');
}
