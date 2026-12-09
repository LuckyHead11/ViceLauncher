using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using System.Xml.Linq;

namespace ViceLauncher.Services;

/// <summary>One ViceLauncher release, as the Play screen shows it.</summary>
public sealed record ReleaseNote(string Tag, string Name, DateTime? Published, string Body, string Url)
{
    /// <summary>The notes as readable text: headings lose their hashes, bullets keep a dot.</summary>
    public string BodyText
    {
        get
        {
            var lines = new List<string>();
            foreach (var raw in (Body ?? "").Split('\n'))
            {
                var line = Plain(raw.Trim());
                if (line.Length == 0)
                {
                    if (lines.Count > 0 && lines[^1].Length > 0) lines.Add("");
                    continue;
                }
                if (line.StartsWith("![") || line.StartsWith('|')) continue;
                line = line.Replace("**", "").Replace("__", "").Replace("`", "");
                if (line.StartsWith('#')) line = line.TrimStart('#', ' ');
                if (line.Equals("Downloads", StringComparison.OrdinalIgnoreCase)) break;
                if (line.StartsWith("- ") || line.StartsWith("* ")) line = "• " + line[2..];
                lines.Add(line);
            }
            var text = string.Join("\n", lines).Trim();
            return text.Length <= 1100 ? text : text[..1097].TrimEnd() + "…";
        }
    }

    /// <summary>The first meaningful line of the notes, with the markdown decoration removed.</summary>
    public string Summary
    {
        get
        {
            foreach (var line in (Body ?? "").Split('\n'))
            {
                var text = Plain(line.Trim().TrimStart('#', '-', '*', '>', ' '));
                if (text.Length == 0 || text.StartsWith('|') || text.StartsWith('!')) continue;
                text = text.Replace("**", "").Replace("`", "");
                return text.Length <= 180 ? text : text[..177] + "…";
            }
            return Name;
        }
    }

    /// <summary>The release notes carry a small HTML header (logo, links); show its text, not tags.</summary>
    private static string Plain(string line)
    {
        line = Regex.Replace(line, "<a\\s+[^>]*href=\"[^\"]*\"[^>]*>(.*?)</a>", "$1",
                             RegexOptions.IgnoreCase);
        line = Regex.Replace(line, "<[^>]+>", "", RegexOptions.IgnoreCase);
        return WebUtility.HtmlDecode(line).Trim();
    }
}

/// <summary>
/// The project's own release notes, newest first. GitHub is asked once, then the answer is kept on
/// disk for half a day, so the Play screen still has something to show on a bad network.
/// </summary>
public static class ReleaseNotes
{
    private const string Repo = "LuckyHead11/ViceLauncher";
    private const string Url = "https://api.github.com/repos/" + Repo + "/releases?per_page=6";
    private const string AtomUrl = "https://github.com/" + Repo + "/releases.atom";

    private static readonly string CacheFile =
        Path.Combine(PathService.LocalRoot, "cache", "releases.json");

    private static readonly object Gate = new();
    private static IReadOnlyList<ReleaseNote>? _memory;
    private static DateTime _memoryAt;

    public static string AllUrl => "https://github.com/" + Repo + "/releases";

    public static async Task<IReadOnlyList<ReleaseNote>> GetAsync(CancellationToken ct)
    {
        lock (Gate)
        {
            if (_memory is not null && DateTime.UtcNow - _memoryAt < TimeSpan.FromHours(6)) return _memory;
        }

        var json = await GitHubApi.GetAsync(Url, ct);
        if (!string.IsNullOrWhiteSpace(json))
        {
            var parsed = Parse(json);
            if (parsed.Count > 0)
            {
                Save(json);
                lock (Gate)
                {
                    _memory = parsed;
                    _memoryAt = DateTime.UtcNow;
                }
                return parsed;
            }
        }

        lock (Gate)
        {
            if (_memory is not null) return _memory;
        }

        // GitHub's API limit is 60 an hour per address; the release feed has no such limit.
        var atom = await GetAtomAsync(ct);
        if (atom.Count > 0)
        {
            lock (Gate)
            {
                _memory = atom;
                _memoryAt = DateTime.UtcNow;
            }
            return atom;
        }

        var cached = Load();
        if (cached.Count > 0)
        {
            lock (Gate)
            {
                _memory = cached;
                _memoryAt = DateTime.UtcNow;
            }
            return cached;
        }

        return Array.Empty<ReleaseNote>();
    }

    private static List<ReleaseNote> Parse(string json)
    {
        var notes = new List<ReleaseNote>();
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Array) return notes;
            foreach (var item in doc.RootElement.EnumerateArray())
            {
                if (item.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True) continue;
                if (item.TryGetProperty("prerelease", out var pre) && pre.ValueKind == JsonValueKind.True) continue;

                var tag = item.TryGetProperty("tag_name", out var t) ? t.GetString() ?? "" : "";
                if (tag.Length == 0) continue;
                var name = item.TryGetProperty("name", out var n) ? n.GetString() ?? tag : tag;
                var body = item.TryGetProperty("body", out var b) ? b.GetString() ?? "" : "";
                var url = item.TryGetProperty("html_url", out var u) ? u.GetString() ?? "" : "";
                DateTime? at = item.TryGetProperty("published_at", out var p) &&
                               DateTime.TryParse(p.GetString(), out var when)
                    ? when.ToUniversalTime()
                    : null;
                notes.Add(new ReleaseNote(tag, name, at, body, url));
            }
        }
        catch (JsonException)
        {
            return new List<ReleaseNote>();
        }
        return notes.OrderByDescending(n => n.Published ?? DateTime.MinValue).ToList();
    }

    private static async Task<List<ReleaseNote>> GetAtomAsync(CancellationToken ct)
    {
        try
        {
            using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(15) };
            http.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/" +
                (typeof(ReleaseNotes).Assembly.GetName().Version ?? new Version(2, 2, 0)).ToString(3));
            var xml = await http.GetStringAsync(AtomUrl, ct);
            var doc = XDocument.Parse(xml);
            XNamespace atom = "http://www.w3.org/2005/Atom";
            var notes = new List<ReleaseNote>();
            foreach (var entry in doc.Root?.Elements(atom + "entry") ?? Enumerable.Empty<XElement>())
            {
                var title = entry.Element(atom + "title")?.Value ?? "";
                var link = entry.Elements(atom + "link").FirstOrDefault()?.Attribute("href")?.Value ?? "";
                if (title.Length == 0) continue;
                var tag = link.Contains("/releases/tag/")
                    ? link[(link.LastIndexOf('/') + 1)..]
                    : title;
                DateTime? at = DateTime.TryParse(entry.Element(atom + "updated")?.Value, out var when)
                    ? when.ToUniversalTime()
                    : null;
                var html = entry.Element(atom + "content")?.Value ?? "";
                html = Regex.Replace(html, "</p\\s*>", "\n\n", RegexOptions.IgnoreCase);
                html = Regex.Replace(html, "<br\\s*/?>", "\n", RegexOptions.IgnoreCase);
                html = Regex.Replace(html, "<li[^>]*>", "\n• ", RegexOptions.IgnoreCase);
                var body = Regex.Replace(WebUtility.HtmlDecode(html), "<[^>]+>", "");
                body = string.Join("\n", body.Split('\n')
                    .Select(line => Regex.Replace(line, "[ \t]+", " ").Trim())
                    .Where(line => line.Length > 0));
                notes.Add(new ReleaseNote(tag, title, at, body, link.Length > 0 ? link : AllUrl));
            }
            return notes.Take(6).ToList();
        }
        catch
        {
            return new List<ReleaseNote>();
        }
    }

    private static void Save(string json)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(CacheFile)!);
            File.WriteAllText(CacheFile, json);
        }
        catch
        {
            // the notes are not worth failing a scan for
        }
    }

    private static List<ReleaseNote> Load()
    {
        try
        {
            if (!File.Exists(CacheFile)) return new List<ReleaseNote>();
            return Parse(File.ReadAllText(CacheFile));
        }
        catch
        {
            return new List<ReleaseNote>();
        }
    }
}
