using System;
using System.IO;
using System.Text.Json;

namespace ViceLauncher.Services;

/// <summary>What an automatic update installed, kept across the restart it triggers.</summary>
public sealed record PendingNotes(string Tag, string Name, string Notes, string Url);

/// <summary>
/// The notes of the release an automatic update just installed. The file is written before the
/// installer restarts the app and read once by the new version, which is when they are shown.
/// </summary>
public static class PendingNotesStore
{
    private static string FilePath => Path.Combine(PathService.LocalRoot, "update-notes.json");

    public static void Save(AppRelease release)
    {
        try
        {
            Directory.CreateDirectory(PathService.LocalRoot);
            var pending = new PendingNotes(release.Tag, release.Name, release.Notes, release.HtmlUrl);
            File.WriteAllText(FilePath, JsonSerializer.Serialize(pending));
        }
        catch
        {
            // A missing popup is not a reason to keep the update from installing.
        }
    }

    /// <summary>The notes, when the update actually landed; otherwise the marker is discarded.</summary>
    public static PendingNotes? Take(Version current)
    {
        try
        {
            if (!File.Exists(FilePath)) return null;
            var json = File.ReadAllText(FilePath);
            File.Delete(FilePath);
            var pending = JsonSerializer.Deserialize<PendingNotes>(json);
            if (pending is null) return null;
            if (!Version.TryParse(pending.Tag.TrimStart('v', 'V'), out var tag)) return null;
            // "v2.3" parses with Build -1 while the assembly is 2.3.0.0; the notes belong to the
            // version that replaced this one, so an unspecified build is the same release.
            var same = tag.Major == current.Major && tag.Minor == current.Minor
                       && (tag.Build < 0 || tag.Build == current.Build);
            return same ? pending : null;
        }
        catch
        {
            return null;
        }
    }
}
