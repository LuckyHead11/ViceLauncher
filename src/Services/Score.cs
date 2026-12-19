using System;
using System.Collections.Generic;
using System.Linq;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

// The tracker's own scoring model (assets/js/scoring.js), reimplemented so the launcher shows the
// same percentage the site does, plus a rig-fit score that is ours.
public static class Score
{
    private static readonly (string Key, int At)[] Ladder =
    {
        ("loads", 10), ("boots", 20), ("menu", 30), ("world", 40), ("playable", 50)
    };

    /// <summary>Whether this build can run on this PC: its OS and GPU vendor are supported here.</summary>
    public static bool SupportedHere(Effort e, Rig rig, bool windows = false)
    {
        if (windows && string.Equals(e.Platform, "linux", StringComparison.OrdinalIgnoreCase)) return false;
        return !WrongVendor(e, rig);
    }

    /// <summary>The gold outline's port: the furthest along that runs on this PC and has a repository.
    /// Without a rig, only the repository requirement applies.</summary>
    public static Effort? FurthestAlong(IEnumerable<Effort> rows, Rig? rig = null, bool windows = false) =>
        rows.Where(e => e.Percent > 0 && !string.IsNullOrWhiteSpace(e.Repo)
                        && (rig is null || SupportedHere(e, rig, windows)))
            .OrderByDescending(e => e.Percent)
            .FirstOrDefault();

    public static double Percent(Effort e)
    {
        if (e.ManualScore is not null) return Clamp(e.ManualScore.Value, 0, 100);

        // groundwork is worth at most the first 10%. Most public entries report it as null.
        var gw = e.Groundwork is null ? 0 :
            0.2 * Clamp(e.Groundwork.Loader, 0, 1) +
            0.28 * Clamp(e.Groundwork.Shaders, 0, 1) +
            0.32 * Clamp(e.Groundwork.Graphics, 0, 1) +
            0.2 * Clamp(e.Groundwork.Proven, 0, 1);

        var score = 10 * gw;
        var prev = score;
        var reached = "groundwork";

        foreach (var (key, at) in Ladder)
        {
            var v = key switch
            {
                "loads" => e.Loads,
                "boots" => e.Boots,
                "menu" => e.Menu,
                "world" => e.World,
                "playable" => e.Playable,
                _ => 0
            };
            v = Clamp(v, 0, 1);

            if (v >= 1)
            {
                score = at;
                prev = score;
                reached = key;
                continue;
            }
            if (v > 0) score = Math.Max(score, prev + v * (at - prev));
            break;
        }

        var quality =
            0.35 * Clamp(e.Story, 0, 1) +
            0.25 * Clamp(e.Render, 0, 1) +
            0.2 * Clamp(e.Fps / 30.0, 0, 1) +
            0.2 * Clamp(e.Stability, 0, 1);

        if (reached == "playable") score = 50 + quality * 50;

        return Math.Round(score * 10) / 10;
    }

    public static string RenderLabel(double v) => v switch
    {
        >= 0.99 => "Matches the console",
        >= 0.75 => "Close to the console",
        >= 0.5 => "Lit, major effects missing",
        >= 0.25 => "Shapes drawn, mostly unlit",
        _ => "Black or broken"
    };

    public static string StoryLabel(double v) => v switch
    {
        >= 0.99 => "100% completion",
        >= 0.85 => "Main story to the credits",
        >= 0.6 => "Half the story",
        >= 0.4 => "First act",
        >= 0.25 => "First missions",
        >= 0.1 => "Prologue cleared",
        _ => "Stuck in the opening"
    };

    public static string StabilityLabel(double v) => v switch
    {
        >= 0.99 => "Stable",
        >= 0.75 => "Rarely crashes",
        >= 0.5 => "Crashes sometimes",
        >= 0.2 => "Crashes often",
        _ => "Crashes constantly"
    };

    private static readonly HashSet<string> WidenedVendors = new(StringComparer.OrdinalIgnoreCase) { "vodka" };

    public static bool WrongVendor(Effort e, Rig rig)
    {
        static string Family(string? value)
        {
            var text = (value ?? "").Trim().ToUpperInvariant();
            if (text.Length == 0) return "";
            if (text.Contains("NVIDIA") || text.Contains("GEFORCE") || text.Contains("RTX") || text.Contains("GTX"))
                return "NVIDIA";
            if (text.Contains("AMD") || text.Contains("RADEON")) return "AMD";
            if (text.Contains("INTEL") || text.Contains("ARC")) return "INTEL";
            return text;
        }

        var targets = (e.Gpu ?? Array.Empty<string>()).Select(Family).Where(x => x.Length > 0).ToHashSet();
        if (WidenedVendors.Contains(e.Id ?? "")) targets.Add("AMD");
        var vendor = Family(rig.GpuVendor);
        return targets.Count > 0 && vendor.Length > 0 && vendor != "UNKNOWN" && !targets.Contains(vendor);
    }

    public static int? NativeLinuxFit(Effort e, Rig rig)
    {
        var native = string.Equals(e.Platform, "linux", StringComparison.OrdinalIgnoreCase) || e.LinuxBadge;
        if (!native || e.Fps <= 0 || WrongVendor(e, rig)) return null;
        return e.LinuxFit > 0 ? e.LinuxFit : 92;
    }

    // 0-100: how well this build is likely to behave on the machine we are running on.
    public static int Fit(Effort e, Rig rig)
    {
        // A build that does not run cannot be "fitting": report zero rather than a flattering guess.
        if (e.Fps <= 0 && e.Playable < 1) return 0;

        // A native Linux build has no Windows path here.
        if (OperatingSystem.IsWindows()
            && string.Equals(e.Platform, "linux", StringComparison.OrdinalIgnoreCase)) return 0;

        // The card the build was made for decides most of it: an NVIDIA-only build on a Radeon is
        // the one mistake this score exists to prevent. A build with no target runs anywhere.
        var gpu = e.Gpu.Length == 0 ? 82 : WrongVendor(e, rig) ? 18 : 100;

        // PortWatch does not publish stability or story for every row. Missing values get a neutral
        // middle instead of zero, or a row with fewer published fields would lose for that alone.
        var stability = e.Stability > 0 ? Clamp(e.Stability, 0, 1) : 0.6;
        var story = e.Story > 0 ? Clamp(e.Story, 0, 1) : 0.4;

        // Progress is the biggest signal after the GPU and speed: a port further along is a better
        // pick on this PC, and a Build Watch-only port with no progress score scores zero here.
        var fit = 0.35 * gpu
                + 0.20 * Clamp(e.Fps / 30.0, 0, 1) * 100
                + 0.30 * Clamp(e.Percent / 100.0, 0, 1) * 100
                + 0.10 * stability * 100
                + 0.05 * story * 100;

        // A native Linux build skips Proton entirely, which is worth a few points on Linux.
        if (!OperatingSystem.IsWindows()
            && string.Equals(e.Platform, "linux", StringComparison.OrdinalIgnoreCase)) fit += 4;

        // A build tuned for a small card fits that card best; a card far above it gains nothing,
        // and a card below the tuning is penalised.
        if (e.Vram > 0 && rig.VramGb > 0)
        {
            if (rig.VramGb < e.Vram) fit -= 10;
            else if (rig.VramGb <= e.Vram + 3) fit += 10;
        }

        // MiniXS reports a city-only low-memory figure and drops to about 19 fps in heavy draws;
        // its raw 30 fps claim otherwise puts it level with the full builds.
        if (string.Equals(e.Id, "minixs", StringComparison.OrdinalIgnoreCase)) fit -= 10;

        return Math.Clamp((int)Math.Round(fit), 0, 100);
    }

    public static string FitLabel(int fit) => fit switch
    {
        >= 75 => "Strong match",
        >= 55 => "Should run",
        >= 35 => "Borderline",
        >= 1 => "Poor match",
        _ => "Not running yet"
    };

    public static string FitReason(Effort e, Rig rig, int fit)
    {
        if (e.Fps <= 0) return "No playable build yet, so there is nothing to rate.";

        var vendor = e.Gpu.Length == 0
            ? "no GPU target listed"
            : WrongVendor(e, rig)
                ? $"{string.Join("/", e.Gpu)}-only build on your {rig.GpuVendor} card"
                : $"built for {string.Join("/", e.Gpu)}";

        if (!OperatingSystem.IsWindows()
            && string.Equals(e.Platform, "linux", StringComparison.OrdinalIgnoreCase))
            vendor += " \u00b7 native Linux build";

        var pace = e.Fps >= 25 ? $"{e.Fps:0} fps, close to the console's 30"
            : e.Fps >= 12 ? $"{e.Fps:0} fps, playable but slow"
            : $"{e.Fps:0} fps, far from playable speed";

        var reason = $"{vendor} · {pace}";
        if (e.Percent > 0) reason += $" · {e.Percent:0}% of the way";
        if (e.Vram > 0 && rig.VramGb > 0)
        {
            if (rig.VramGb + 1 < e.Vram)
                reason += $" · tuned for a {e.Vram} GB card, this PC has {rig.VramGb} GB";
            else if (rig.VramGb <= e.Vram + 3)
                reason += $" · tuned for a {e.Vram} GB card";
        }
        var note = HardwareCheck.Note(rig);
        return note is null ? reason : reason + " · " + note;
    }

    private static double Clamp(double v, double min, double max) =>
        double.IsFinite(v) ? Math.Min(max, Math.Max(min, v)) : min;
}
