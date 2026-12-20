using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>One frame-rate reading, taken from a line the port itself printed.</summary>
public readonly record struct FrameSample(double At, double Fps, double? Low5, double? Low1, int Frames);

/// <summary>Time spent inside one frame-rate range, after the warm-up minutes are left out.</summary>
public sealed class SessionBand
{
    public string Label { get; set; } = "";
    public double Seconds { get; set; }
    public double Percent { get; set; }
}

/// <summary>One machine reading taken during a session, for the report's graphs.</summary>
public sealed class SystemSample
{
    public double At { get; set; }
    public double Cpu { get; set; }
    public double Ram { get; set; }
    public double Vram { get; set; }
}

/// <summary>A completed play session: what the port reported and what the machine did.</summary>
public sealed class SessionReport
{
    public string Id { get; set; } = "";
    public string PortId { get; set; } = "";
    public string PortName { get; set; } = "";
    public string Build { get; set; } = "";
    public string Gpu { get; set; } = "";
    public string Machine { get; set; } = "";
    public DateTimeOffset Started { get; set; }
    public double Seconds { get; set; }
    public double MeasuredSeconds { get; set; }
    public double SkipSeconds { get; set; } = 120;
    public double AvgFps { get; set; }
    public double MedianFps { get; set; }
    public double Low5Fps { get; set; }
    public double Low1Fps { get; set; }
    public int Frames { get; set; }
    public long PeakWorkingSet { get; set; }
    public long PeakPaged { get; set; }
    public double PeakRamPercent { get; set; }
    public double PeakVramGb { get; set; }
    public double AvgCpuPercent { get; set; }
    public int ExitCode { get; set; }
    public List<SessionBand> Bands { get; set; } = new();
    public List<FrameSample> Samples { get; set; } = new();
    /// <summary>CPU, RAM and VRAM over the session, every five seconds; older reports have none.</summary>
    public List<SystemSample> SystemSamples { get; set; } = new();
    /// <summary>"build" when the port's own readings were used.</summary>
    public string FrameSource { get; set; } = "";
    /// <summary>True when the session was shorter than the warm-up, so every reading was measured.</summary>
    public bool WholeSession { get; set; }
    public List<string> BuildNotes { get; set; } = new();
    public List<string> Shots { get; set; } = new();
    /// <summary>How far into the session each shot was taken, in seconds. Older reports have none.</summary>
    public List<double> ShotSeconds { get; set; } = new();

    [JsonIgnore] public string StartedText => Started.LocalDateTime.ToString("d MMM yyyy, HH:mm");
    [JsonIgnore] public string DurationText => SessionFormat.Duration(Seconds);
    [JsonIgnore] public string PeakMemoryText => SessionFormat.Bytes(PeakWorkingSet);
    [JsonIgnore] public bool HasFrames => Samples.Count > 0 || Frames > 0;
    [JsonIgnore] public string Summary =>
        HasFrames ? $"{AvgFps:0.#} fps · {DurationText}" : DurationText;
}

public static class SessionFormat
{
    public static string Bytes(long bytes) => bytes switch
    {
        >= 1L << 30 => $"{bytes / (double)(1L << 30):0.0} GB",
        >= 1L << 20 => $"{bytes / (double)(1L << 20):0.0} MB",
        >= 1L << 10 => $"{bytes / 1024} KB",
        _ => bytes + " B"
    };

    public static string Duration(double seconds)
    {
        var span = TimeSpan.FromSeconds(Math.Max(0, seconds));
        return span.TotalHours >= 1
            ? $"{(int)span.TotalHours} h {span.Minutes:00} min"
            : span.TotalMinutes >= 1 ? $"{span.Minutes} min {span.Seconds:00} s" : $"{span.Seconds} s";
    }

    /// <summary>A clock position inside a session, for a screenshot caption: 12:34 or 1:02:03.</summary>
    public static string Clock(double seconds)
    {
        var span = TimeSpan.FromSeconds(Math.Max(0, seconds));
        return span.TotalHours >= 1
            ? $"{(int)span.TotalHours}:{span.Minutes:00}:{span.Seconds:00}"
            : $"{span.Minutes}:{span.Seconds:00}";
    }
}

/// <summary>How often a session keeps a screenshot, and how many can go with one share.</summary>
public static class SessionShots
{
    /// <summary>The board stores at most this many with one session.</summary>
    public const int UploadMax = 5;

    /// <summary>A very short interval must not fill the disk in a long session.</summary>
    public const int SessionMax = 60;

    public const double MinMinutes = 0.25;
    public const double MaxMinutes = 120;

    /// <summary>A usable interval: 15 seconds to two hours, rounded to a hundredth of a minute.</summary>
    public static double IntervalMinutes(double minutes) =>
        double.IsFinite(minutes) && minutes > 0
            ? Math.Clamp(Math.Round(minutes, 2), MinMinutes, MaxMinutes)
            : 12;

    public static double IntervalSeconds(double minutes) => IntervalMinutes(minutes) * 60;

    /// <summary>The interval in words, for a hint or a caption.</summary>
    public static string Words(double minutes)
    {
        minutes = IntervalMinutes(minutes);
        if (minutes < 1) return $"{Math.Round(minutes * 60):0} seconds";
        return minutes == 1 ? "1 minute" : $"{minutes:0.##} minutes";
    }
}

/// <summary>The statistics a session report shows, worked out from the port's own frame times.</summary>
public static class SessionStats
{
    public static readonly string[] BandLabels = { "<15", "15-20", "20-25", "25-30", "30-40", "40-60", "60+" };

    public static SessionStatsResult Compute(IReadOnlyList<FrameSample> samples, double seconds,
        double skipSeconds = 120)
    {
        var measured = Math.Max(0, seconds - skipSeconds);
        var kept = samples.Where(s => s.At >= skipSeconds && s.Fps >= 0 && s.Fps <= SessionParser.MaxTrackedFps
                                      && double.IsFinite(s.Fps))
                          .OrderBy(s => s.At).ToList();
        var result = new SessionStatsResult { MeasuredSeconds = measured };
        if (kept.Count == 0 && samples.Count > 0)
        {
            // A session shorter than the warm-up still has readings worth reporting: keep every
            // one and say the whole session was measured (VILauncher's reports do the same).
            kept = samples.Where(s => s.Fps >= 0 && s.Fps <= SessionParser.MaxTrackedFps && double.IsFinite(s.Fps))
                          .OrderBy(s => s.At).ToList();
            if (kept.Count > 0)
            {
                result.WholeSession = true;
                result.MeasuredSeconds = Math.Max(0, seconds);
            }
        }
        if (kept.Count == 0) return result;

        // Each reading stands for the time until the next one (the last: until the run ended).
        var weights = new List<double>(kept.Count);
        for (var i = 0; i < kept.Count; i++)
        {
            var end = i + 1 < kept.Count ? kept[i + 1].At : Math.Max(seconds, kept[i].At);
            weights.Add(Math.Max(0.1, end - kept[i].At));
        }
        var total = weights.Sum();

        result.AvgFps = kept.Select((s, i) => s.Fps * weights[i]).Sum() / total;
        result.MedianFps = WeightedPercentile(kept, weights, 0.5);
        var withLows = kept.Where(s => s.Low5 is > 0 && s.Low1 is > 0).ToList();
        if (withLows.Count > 0)
        {
            var lowWeights = withLows.Select(s => Math.Max(0.1,
                (kept.IndexOf(s) + 1 < kept.Count ? kept[kept.IndexOf(s) + 1].At : Math.Max(seconds, s.At)) - s.At)).ToList();
            var lowTotal = lowWeights.Sum();
            result.Low5Fps = withLows.Select((s, i) => s.Low5!.Value * lowWeights[i]).Sum() / lowTotal;
            result.Low1Fps = withLows.Select((s, i) => s.Low1!.Value * lowWeights[i]).Sum() / lowTotal;
        }
        else
        {
            result.Low5Fps = WeightedPercentile(kept, weights, 0.05);
            result.Low1Fps = WeightedPercentile(kept, weights, 0.01);
        }

        result.Frames = kept.Sum(s => s.Frames);
        if (result.Frames == 0) result.Frames = (int)Math.Max(0, result.AvgFps * measured);

        var bands = BandLabels.ToDictionary(label => label, _ => 0.0);
        for (var i = 0; i < kept.Count; i++)
            bands[BandOf(kept[i].Fps)] += weights[i];
        result.Bands = BandLabels.Select(label => new SessionBand
        {
            Label = label,
            Seconds = Math.Round(bands[label], 1),
            Percent = total > 0 ? Math.Round(bands[label] * 100 / total, 1) : 0
        }).ToList();
        return result;
    }

    public static string BandOf(double fps) => fps switch
    {
        < 15 => "<15",
        < 20 => "15-20",
        < 25 => "20-25",
        < 30 => "25-30",
        < 40 => "30-40",
        < 60 => "40-60",
        _ => "60+"
    };

    private static double WeightedPercentile(List<FrameSample> samples, List<double> weights, double percentile)
    {
        var total = weights.Sum();
        var target = total * percentile;
        var accumulated = 0.0;
        foreach (var pair in samples.Select((s, i) => (s.Fps, Weight: weights[i])).OrderBy(p => p.Fps))
        {
            accumulated += pair.Weight;
            if (accumulated >= target) return pair.Fps;
        }
        return samples.Max(s => s.Fps);
    }
}

public sealed class SessionStatsResult
{
    public double AvgFps { get; set; }
    public double MedianFps { get; set; }
    public double Low5Fps { get; set; }
    public double Low1Fps { get; set; }
    public double MeasuredSeconds { get; set; }
    public int Frames { get; set; }
    /// <summary>True when the session was shorter than the warm-up, so every reading was measured.</summary>
    public bool WholeSession { get; set; }
    public List<SessionBand> Bands { get; set; } = new();
}

/// <summary>Reads the frame-time lines the two engine families print.</summary>
public static class SessionParser
{
    /// <summary>Frame rates above this are bogus (loading screens, unfocused counters) and are not tracked.</summary>
    public const double MaxTrackedFps = 500;

    private static readonly Regex Victory = new(
        @"frame times:\s*(?<frames>\d+)\s*frames,\s*median\s*(?<median>[\d.]+)\s*ms(?:,\s*p95\s*(?<p95>[\d.]+))?(?:,\s*p99\s*(?<p99>[\d.]+))?",
        RegexOptions.IgnoreCase | RegexOptions.Compiled);

    private static readonly Regex Larp = new(
        @"(?<fps>[\d.]+)\s*fps,\s*(?<ms>[\d.]+)\s*ms/frame",
        RegexOptions.IgnoreCase | RegexOptions.Compiled);

    /// <summary>A frame-sample line, if the line is one.</summary>
    public static FrameSample? Parse(string raw, double at)
    {
        var line = Strip(raw);
        var victory = Victory.Match(line);
        if (victory.Success && Number(victory, "median") is { } median && median > 0)
        {
            var fps = 1000 / median;
            if (!double.IsFinite(fps) || fps <= 0 || fps > MaxTrackedFps) return null;
            var frames = int.TryParse(victory.Groups["frames"].Value, out var f) ? f : 0;
            var p95 = Number(victory, "p95");
            var p99 = Number(victory, "p99");
            var low5 = p95 is > 0 && 1000 / p95.Value <= MaxTrackedFps ? 1000 / p95.Value : (double?)null;
            var low1 = p99 is > 0 && 1000 / p99.Value <= MaxTrackedFps ? 1000 / p99.Value : (double?)null;
            return new FrameSample(at, fps, low5, low1, frames);
        }
        var larp = Larp.Match(line);
        if (larp.Success && Number(larp, "fps") is { } fpsLarp && fpsLarp > 0 && fpsLarp <= MaxTrackedFps)
            return new FrameSample(at, fpsLarp, null, null, 0);
        return null;
    }

    private static readonly Regex Title = new(
        @"(?<fps>\d+(?:[.,]\d+)?)\s*fps[\s,]+(?<ms>\d+(?:[.,]\d+)?)\s*ms/frame",
        RegexOptions.IgnoreCase | RegexOptions.Compiled);

    /// <summary>The renderer's counter in the game window's title (a wrapper port sends its output
    /// to a log, but the engine keeps `75 fps 13.3 ms/frame` in the title).</summary>
    public static FrameSample? ParseTitle(string title, double at)
    {
        var match = Title.Match(Strip(title));
        if (!match.Success) return null;
        var text = match.Groups["fps"].Value.Replace(',', '.');
        if (!double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var fps)
            || !double.IsFinite(fps) || fps <= 0 || fps > MaxTrackedFps)
            return null;
        return new FrameSample(at, fps, null, null, 0);
    }

    /// <summary>A line that says something about how the build is set up, worth keeping in the report.</summary>
    public static string? BuildNote(string raw)
    {
        var line = Strip(raw).Trim();
        if (line.Length < 12 || line.Length > 240) return null;
        var lower = line.ToLowerInvariant();
        string[] subjects =
        {
            "dlss", "fsr", "xess", "frame generation", "settings", "resolution", "swap chain",
            "adapter", "upscaler", "hdr", "frame interval", "present budget"
        };
        return subjects.Any(lower.Contains) ? line : null;
    }

    public static string Strip(string raw) =>
        Regex.Replace(raw, @"\x1B\[[0-9;?]*[A-Za-z]", "");

    private static double? Number(Match match, string group) =>
        match.Groups[group].Success && double.TryParse(match.Groups[group].Value,
            NumberStyles.Float, CultureInfo.InvariantCulture, out var value)
            ? value
            : null;
}

/// <summary>The last 20 sessions per port, kept with the launcher, not in the port folder.</summary>
public static class SessionStore
{
    public const int KeepPerPort = 20;

    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = false
    };

    public static string Root(Settings s, string portId) =>
        Path.Combine(PathService.LocalRoot, "sessions", portId);

    public static List<SessionReport> List(Settings s, string? portId = null)
    {
        var root = Path.Combine(PathService.LocalRoot, "sessions");
        if (!Directory.Exists(root)) return new List<SessionReport>();
        var dirs = portId is not null ? new[] { Path.Combine(root, portId) } : Directory.GetDirectories(root);
        var reports = new List<SessionReport>();
        foreach (var dir in dirs)
        {
            if (!Directory.Exists(dir)) continue;
            foreach (var file in Directory.GetFiles(dir, "*.json"))
            {
                try
                {
                    var report = JsonSerializer.Deserialize<SessionReport>(File.ReadAllText(file), Json);
                    if (report is not null) reports.Add(report);
                }
                catch
                {
                    // A half-written report is not worth breaking the tab for.
                }
            }
        }
        return reports.OrderByDescending(r => r.Started).ToList();
    }

    public static SessionReport? Load(Settings s, string portId, string id)
    {
        var path = Path.Combine(Root(s, portId), id + ".json");
        try
        {
            return File.Exists(path)
                ? JsonSerializer.Deserialize<SessionReport>(File.ReadAllText(path), Json)
                : null;
        }
        catch
        {
            return null;
        }
    }

    public static string Save(Settings s, SessionReport report)
    {
        var dir = Root(s, report.PortId);
        Directory.CreateDirectory(dir);
        var path = Path.Combine(dir, report.Id + ".json");
        File.WriteAllText(path, JsonSerializer.Serialize(report, Json));
        Prune(s, report.PortId);
        return path;
    }

    public static string ShotPath(Settings s, string portId, string name) =>
        Path.Combine(Root(s, portId), name);

    public static void Delete(Settings s, string portId, string id)
    {
        var report = Load(s, portId, id);
        var dir = Root(s, portId);
        try { File.Delete(Path.Combine(dir, id + ".json")); } catch { }
        if (report is null) return;
        foreach (var shot in report.Shots)
        {
            try { File.Delete(Path.Combine(dir, shot)); } catch { }
        }
    }

    private static void Prune(Settings s, string portId)
    {
        var dir = Root(s, portId);
        var reports = List(s, portId);
        foreach (var old in reports.Skip(KeepPerPort))
            Delete(s, portId, old.Id);
    }
}
