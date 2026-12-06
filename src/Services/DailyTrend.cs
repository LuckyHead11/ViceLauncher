using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// Yesterday's numbers, so a port can say whether it moved. One entry per day: the build's
/// progress and how many reviews it had. Everything is local — this is a memory, not a report.
/// </summary>
public static class DailyTrend
{
    /// <summary>+1 when the port moved up since yesterday, -1 down, 0 unchanged or unknown.</summary>
    public static void Apply(IEnumerable<Effort> efforts)
    {
        var today = DateTime.UtcNow.ToString("yyyy-MM-dd");
        var yesterday = DateTime.UtcNow.AddDays(-1).ToString("yyyy-MM-dd");

        Dictionary<string, Dictionary<string, Dictionary<string, double>>> store;
        try
        {
            store = Load();
        }
        catch
        {
            store = new Dictionary<string, Dictionary<string, Dictionary<string, double>>>();
        }

        store.TryGetValue(yesterday, out var before);
        var now = new Dictionary<string, Dictionary<string, double>>();
        foreach (var effort in efforts)
        {
            if (string.IsNullOrWhiteSpace(effort.Id)) continue;
            now[effort.Id] = new Dictionary<string, double>
            {
                ["score"] = effort.Percent,
                ["reviews"] = effort.BoardReviews
            };

            if (before is null || !before.TryGetValue(effort.Id, out var was)) continue;
            var scoreMoved = effort.Percent.CompareTo(was.GetValueOrDefault("score"));
            var reviewsMoved = effort.BoardReviews.CompareTo((int)was.GetValueOrDefault("reviews"));
            effort.Trend = scoreMoved != 0 ? Math.Sign(scoreMoved) : Math.Sign(reviewsMoved);
        }

        // Keep a fortnight: enough to notice, small enough to read by eye.
        store[today] = now;
        foreach (var old in store.Keys.Where(key => string.CompareOrdinal(key, today) < 0).OrderByDescending(k => k).Skip(14).ToList())
            store.Remove(old);

        try
        {
            Save(store);
        }
        catch
        {
            // A trend that cannot be remembered is not worth failing a load over.
        }
    }

    private static string PathFile => Path.Combine(PathService.LocalRoot, "cache", "trend.json");

    private static Dictionary<string, Dictionary<string, Dictionary<string, double>>> Load()
    {
        if (!File.Exists(PathFile))
            return new Dictionary<string, Dictionary<string, Dictionary<string, double>>>();
        return JsonSerializer.Deserialize<Dictionary<string, Dictionary<string, Dictionary<string, double>>>>(
                   File.ReadAllText(PathFile))
               ?? new Dictionary<string, Dictionary<string, Dictionary<string, double>>>();
    }

    private static void Save(Dictionary<string, Dictionary<string, Dictionary<string, double>>> store)
    {
        PathService.EnsureLocal();
        Directory.CreateDirectory(Path.GetDirectoryName(PathFile)!);
        File.WriteAllText(PathFile, JsonSerializer.Serialize(store));
    }
}
