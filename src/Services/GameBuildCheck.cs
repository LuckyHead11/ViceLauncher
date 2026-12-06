using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record KnownGameBuild(string Name, string Exe, long ExeSize, int RpfCount, long TotalBytes,
                                    double TolerancePercent);

/// <summary>Compares the game folder with the builds this launcher knows about.</summary>
public static class GameBuildCheck
{
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true
    };

    private sealed class FileShape
    {
        public List<KnownGameBuild> Builds { get; set; } = new();
    }

    public static List<KnownGameBuild> Known()
    {
        try
        {
            var path = Path.Combine(AppContext.BaseDirectory, "game-builds.json");
            if (!File.Exists(path)) return new List<KnownGameBuild>();

            return JsonSerializer.Deserialize<FileShape>(File.ReadAllText(path), Json)?.Builds
                   ?? new List<KnownGameBuild>();
        }
        catch
        {
            return new List<KnownGameBuild>();
        }
    }

    /// <summary>Returns plain-language mismatches; an empty list means the folder matches a known build.</summary>
    public static List<string> Check(GameFolderScan scan)
    {
        var warnings = new List<string>();
        var builds = Known();

        if (builds.Count == 0)
        {
            warnings.Add("No known game build is packaged with this version, so the files could not be compared.");
            return warnings;
        }

        if (string.IsNullOrWhiteSpace(scan.Folder) || !Directory.Exists(scan.Folder))
        {
            warnings.Add("The game folder does not exist.");
            return warnings;
        }

        foreach (var build in builds)
        {
            var exe = Path.Combine(scan.Folder, build.Exe);
            if (!File.Exists(exe))
            {
                warnings.Add("This does not look like the " + build.Name + " build: " + build.Exe + " is missing.");
                continue;
            }

            var exeSize = new FileInfo(exe).Length;
            if (build.ExeSize > 0 && exeSize != build.ExeSize)
            {
                warnings.Add("Your " + build.Exe + " is " + exeSize.ToString("N0") + " bytes; the " + build.Name +
                             " build is " + build.ExeSize.ToString("N0") + ". A different game version will not run with these ports.");
                continue;
            }

            if (build.RpfCount > 0 && scan.RpfCount != build.RpfCount)
            {
                warnings.Add("Your folder has " + scan.RpfCount + " .rpf archives; the " + build.Name +
                             " build has " + build.RpfCount + ". Files may be missing or from another version.");
            }

            if (build.TotalBytes > 0)
            {
                var allowed = build.TotalBytes * build.TolerancePercent / 100.0;
                if (Math.Abs(scan.TotalBytes - build.TotalBytes) > allowed)
                {
                    warnings.Add("The folder totals " + (scan.TotalBytes / 1024.0 / 1024 / 1024).ToString("N0") +
                                 " GB; the " + build.Name + " build should be about " +
                                 (build.TotalBytes / 1024.0 / 1024 / 1024).ToString("N0") + " GB.");
                }
            }

            // The exe matched, so this is the build being used; stop comparing.
            return warnings;
        }

        return warnings;
    }
}
