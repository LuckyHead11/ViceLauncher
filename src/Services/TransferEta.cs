using System;

namespace ViceLauncher.Services;

/// <summary>Estimated time left for a download, from the average speed so far.</summary>
public static class TransferEta
{
    /// <summary>Seconds left, or null until there is progress and at least a second of timing.</summary>
    public static double? Seconds(long done, long total, TimeSpan elapsed)
    {
        if (done <= 0 || total <= 0 || done >= total) return null;
        return Seconds((double)done / total, elapsed);
    }

    /// <summary>Seconds left from a 0..1 share; null at the ends or before a second has passed.</summary>
    public static double? Seconds(double fraction, TimeSpan elapsed)
    {
        if (fraction <= 0 || fraction >= 1 || elapsed.TotalSeconds < 1) return null;
        return elapsed.TotalSeconds * (1 - fraction) / fraction;
    }

    /// <summary>"about 2m 05s left", "about 45s left"; empty when there is no estimate yet.</summary>
    public static string Text(double? seconds)
    {
        if (seconds is null) return "";
        var total = (int)Math.Ceiling(Math.Max(0, seconds.Value));
        if (total <= 1) return "about 1s left";
        if (total < 60) return $"about {total}s left";
        if (total < 3600) return $"about {total / 60}m {total % 60:00}s left";
        return $"about {total / 3600}h {(total % 3600) / 60:00}m left";
    }

    public static string Suffix(long done, long total, TimeSpan elapsed)
    {
        var text = Text(Seconds(done, total, elapsed));
        return text.Length == 0 ? "" : " · " + text;
    }

    public static string Suffix(double fraction, TimeSpan elapsed)
    {
        var text = Text(Seconds(fraction, elapsed));
        return text.Length == 0 ? "" : " · " + text;
    }
}
