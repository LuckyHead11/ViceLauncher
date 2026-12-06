using System;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace ViceLauncher.Services;

/// <summary>Remembers recent failures so a repeat one says so instead of looking new.</summary>
public static class FailureHistory
{
    private static readonly object Gate = new();

    private sealed class Entry
    {
        public string Signature { get; set; } = "";
        public DateTime At { get; set; }
    }

    private static string FilePath => Path.Combine(PathService.LocalRoot, "failures.json");

    /// <summary>Returns a sentence when the same failure happened in the last day.</summary>
    public static string? Note(int exitCode, string output)
    {
        var signature = Signature(exitCode, output);

        lock (Gate)
        {
            var list = Read();
            var previous = list.Where(e => e.Signature == signature)
                               .OrderByDescending(e => e.At)
                               .FirstOrDefault();

            list.RemoveAll(e => (DateTime.UtcNow - e.At).TotalDays > 7);
            list.Add(new Entry { Signature = signature, At = DateTime.UtcNow });

            try
            {
                PathService.EnsureLocal();
                System.IO.File.WriteAllText(FilePath, JsonSerializer.Serialize(list));
            }
            catch { }

            if (previous is null) return null;

            var minutes = (DateTime.UtcNow - previous.At).TotalMinutes;
            return minutes < 90
                ? "The same failure happened " + Math.Max(1, (int)minutes) + " minutes ago."
                : "The same failure happened earlier today.";
        }
    }

    private static string Signature(int code, string output)
    {
        var line = FailureClassifier.Strip(output ?? "")
            .Split('\n')
            .Select(l => l.Trim())
            .LastOrDefault(l => l.Length > 0) ?? "";

        if (line.Length > 80) line = line[..80];
        return code + "|" + line;
    }

    private static System.Collections.Generic.List<Entry> Read()
    {
        try
        {
            if (System.IO.File.Exists(FilePath))
                return JsonSerializer.Deserialize<System.Collections.Generic.List<Entry>>(
                           System.IO.File.ReadAllText(FilePath))
                       ?? new System.Collections.Generic.List<Entry>();
        }
        catch { }

        return new System.Collections.Generic.List<Entry>();
    }
}
