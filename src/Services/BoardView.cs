using System;
using System.Collections.Generic;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>What the board says about one port, for the view inside the launcher.</summary>
public sealed record BoardPort(
    string Id, string Name, string Gpu, int Playing, int Online,
    int Reviews, double? Verdict, int? Score, bool Verified);

public sealed record BoardTrend(string Id, string Name, int Playing, int Delta);

public sealed record BoardHistory(
    IReadOnlyList<int?> Online, IReadOnlyList<int?> Playing,
    int PeakOnline, int PeakPlaying, int LastOnline, int LastPlaying,
    IReadOnlyList<BoardTrend> Trending);

public sealed record BoardSnapshot(
    int Online, int Playing, int Installs, int Reviews, double? MeanVerdict,
    IReadOnlyList<BoardPort> Ports);

public static partial class BoardClient
{
    /// <summary>The whole board in one call, as the page reads it.</summary>
    public static async Task<BoardSnapshot?> BoardAsync(Settings s, CancellationToken ct = default)
    {
        try
        {
            using var res = await Http.GetAsync(BaseUrl(s) + "/api/board", ct);
            if (!res.IsSuccessStatusCode) return null;

            using var doc = JsonDocument.Parse(await res.Content.ReadAsStringAsync(ct));
            var root = doc.RootElement;

            var ports = new List<BoardPort>();
            if (root.TryGetProperty("ports", out var list) && list.ValueKind == JsonValueKind.Array)
            {
                foreach (var port in list.EnumerateArray())
                {
                    ports.Add(new BoardPort(
                        Str(port, "id"),
                        Str(port, "name"),
                        Str(port, "gpu"),
                        Int(port, "playing"),
                        Int(port, "online"),
                        Int(port, "reviews"),
                        Num(port, "verdict"),
                        IntOrNull(port, "score"),
                        port.TryGetProperty("verified", out var v) && v.ValueKind == JsonValueKind.True));
                }
            }

            var reviews = root.TryGetProperty("reviews", out var summary) ? summary : default;
            var total = reviews.ValueKind == JsonValueKind.Object ? Int(reviews, "total") : 0;

            double? mean = null;
            if (total > 0 && reviews.TryGetProperty("verdict", out var spread) && spread.ValueKind == JsonValueKind.Object)
            {
                double sum = 0;
                foreach (var entry in spread.EnumerateObject())
                    if (int.TryParse(entry.Name, out var score))
                        sum += score * entry.Value.GetInt32();
                mean = Math.Round(sum / total, 1);
            }

            return new BoardSnapshot(
                Int(root, "online"), Int(root, "playing"), Int(root, "installs"), total, mean, ports);
        }
        catch (Exception ex)
        {
            DebugLog.Write("board", "board view failed: " + ex.Message);
            return null;
        }
    }

    /// <summary>The board's last hours, one value per quarter-hour slot; null is a slot nobody recorded.</summary>
    public static async Task<BoardHistory?> HistoryAsync(Settings s, int hours, CancellationToken ct = default)
    {
        try
        {
            using var res = await Http.GetAsync(BaseUrl(s) + "/api/history?hours=" + hours, ct);
            if (!res.IsSuccessStatusCode) return null;

            using var doc = JsonDocument.Parse(await res.Content.ReadAsStringAsync(ct));
            var root = doc.RootElement;
            var online = Series(root, "online");
            var playing = Series(root, "playing");
            var step = Int(root, "step");
            if (step <= 0) step = 900;
            var back = Math.Max(1, 24 * 3600 / step);
            return new BoardHistory(
                online, playing,
                online.Where(v => v is not null).Select(v => v!.Value).DefaultIfEmpty(0).Max(),
                playing.Where(v => v is not null).Select(v => v!.Value).DefaultIfEmpty(0).Max(),
                online.LastOrDefault(v => v is not null) ?? 0,
                playing.LastOrDefault(v => v is not null) ?? 0,
                Trending(root, back));
        }
        catch (Exception ex)
        {
            DebugLog.Write("board", "history failed: " + ex.Message);
            return null;
        }
    }

    /// <summary>Rising ports over the last day: latest players minus the count a day earlier.</summary>
    private static List<BoardTrend> Trending(JsonElement root, int back)
    {
        var rising = new List<BoardTrend>();
        if (!root.TryGetProperty("ports", out var ports) || ports.ValueKind != JsonValueKind.Array) return rising;
        foreach (var port in ports.EnumerateArray())
        {
            if (!port.TryGetProperty("playing", out var arr) || arr.ValueKind != JsonValueKind.Array) continue;
            var values = Series(port, "playing");
            var lastIndex = -1;
            for (var i = values.Count - 1; i >= 0; i--)
                if (values[i] is not null) { lastIndex = i; break; }
            if (lastIndex < 0) continue;

            var priorIndex = Math.Max(0, lastIndex - back);
            while (priorIndex > 0 && values[priorIndex] is null) priorIndex--;
            var now = values[lastIndex]!.Value;
            var before = values[priorIndex] ?? now;
            if (now <= 0 && before <= 0) continue;
            rising.Add(new BoardTrend(
                Str(port, "id"), Str(port, "name"), now, now - before));
        }
        return rising
            .Where(r => r.Delta > 0)
            .OrderByDescending(r => r.Delta)
            .ThenByDescending(r => r.Playing)
            .Take(3)
            .ToList();
    }

    private static List<int?> Series(JsonElement root, string name)
    {
        var values = new List<int?>();
        if (!root.TryGetProperty(name, out var arr) || arr.ValueKind != JsonValueKind.Array) return values;
        foreach (var item in arr.EnumerateArray())
            values.Add(item.ValueKind == JsonValueKind.Number && item.TryGetInt32(out var n) ? n : null);
        return values;
    }

    private static string Str(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    private static int Int(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var n) ? n : 0;

    private static int? IntOrNull(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var n) ? n : null;

    private static double? Num(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetDouble(out var n) ? n : null;
}
