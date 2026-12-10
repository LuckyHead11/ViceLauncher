using System;
using System.IO;
using System.Text.Json;

namespace ViceLauncher.Services;

/// <summary>The front screen as it was last drawn, so a cold start has something to show at once.</summary>
public sealed class PlaySnapshot
{
    public string PortId { get; set; } = "";
    public string Eyebrow { get; set; } = "";
    public string Title { get; set; } = "";
    public string Status { get; set; } = "";
    public string Hint { get; set; } = "";
    public string Button { get; set; } = "";
    public string Fit { get; set; } = "\u2014";
    public string Board { get; set; } = "\u2014";
    public string Last { get; set; } = "\u2014";
    public string Time { get; set; } = "\u2014";
    public bool RepoVisible { get; set; }
    public DateTime At { get; set; }
}

/// <summary>
/// Keeps the last Play screen on disk. The tracker is read in the background; until it answers the
/// window draws this, so the first screen is never a blank "reading the trackers" card.
/// </summary>
public static class PlayCache
{
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = false };

    private static string FilePath => Path.Combine(PathService.LocalRoot, "cache", "play.json");

    public static PlaySnapshot? Load()
    {
        try
        {
            if (!File.Exists(FilePath)) return null;
            return JsonSerializer.Deserialize<PlaySnapshot>(File.ReadAllText(FilePath), Json);
        }
        catch
        {
            return null;
        }
    }

    public static void Save(PlaySnapshot snapshot)
    {
        try
        {
            snapshot.At = DateTime.UtcNow;
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            var part = FilePath + ".part";
            File.WriteAllText(part, JsonSerializer.Serialize(snapshot, Json));
            File.Move(part, FilePath, true);
        }
        catch
        {
            // a cache is a convenience; failing to write it must never break the screen
        }
    }
}
