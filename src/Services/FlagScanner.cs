using System;
using System.Collections.Generic;
using System.Linq;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// Finds the options a build documents. It reads the recipe and the project's README only:
/// running the executable with --help would start a GUI build for real (DexNom answers with a
/// modal "executable is missing" dialog), so the probe is deliberately not done.
/// </summary>
public static class FlagScanner
{
    private static readonly HashSet<string> Ignored = new(StringComparer.OrdinalIgnoreCase)
    {
        "--release", "--locked", "--features", "--workspace", "--bins", "--all",
        "--profile", "--manifest-path", "--target", "--jobs", "--verbose", "--quiet",
        "--version", "--help", "--no-default-features", "--color", "--offline", "--frozen"
    };

    private static readonly Regex FlagRx = new(@"(?<![\w-])--[A-Za-z][A-Za-z0-9_-]*", RegexOptions.Compiled);

    // A README documents its build tooling next to its runtime flags. These lines are the tooling.
    private static readonly string[] DevTooling =
    {
        "python", "cargo ", "npm ", "scripts/", "build_native", ".venv", "target\\release",
        "inspect ", " boot ", "pip "
    };

    public static List<FlagOption> FromReadme(string text)
    {
        var found = new List<FlagOption>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        foreach (var raw in text.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0) continue;
            if (DevTooling.Any(w => line.Contains(w, StringComparison.OrdinalIgnoreCase))) continue;

            foreach (Match m in FlagRx.Matches(line))
            {
                var key = m.Value;
                if (Ignored.Contains(key) || !seen.Add(key)) continue;
                if (found.Count >= 16) break;

                // Only a flag that leads the line or a table cell reads as "this is an option", not "this
                // is how you spell a developer command". The recipe carries the rest.
                var prefix = line[..m.Index];
                if (!Regex.IsMatch(prefix, @"^[\s\|\-\*`#>\(\[]*$")) continue;

                var after = line[(m.Index + m.Length)..];

                found.Add(new FlagOption
                {
                    Key = key,
                    Label = key,
                    Desc = Clean(after),
                    Kind = TakesValue(after) ? FlagKind.Value : FlagKind.Switch
                });
            }
        }
        return found;
    }

    public static List<FlagOption> Merge(params IEnumerable<FlagOption>[] sets)
    {
        var merged = new List<FlagOption>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var set in sets)
        {
            foreach (var flag in set)
            {
                if (string.IsNullOrWhiteSpace(flag.Key) || !seen.Add(flag.Key)) continue;
                merged.Add(flag);
            }
        }
        return merged;
    }

    public static async Task<string?> FetchReadmeAsync(Recipe recipe, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(recipe.Repo)) return null;
        var url = recipe.ReadmeUrl;
        if (string.IsNullOrWhiteSpace(url)) return null;
        try
        {
            using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(15) };
            http.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/1.5");
            var text = await http.GetStringAsync(url, ct);
            return text.Length > 200_000 ? text[..200_000] : text;
        }
        catch
        {
            return null;
        }
    }

    public static List<FlagOption> Scan(Recipe recipe, string? readmeText)
    {
        var sets = new List<IEnumerable<FlagOption>> { recipe.Flags };
        if (!string.IsNullOrWhiteSpace(readmeText)) sets.Add(FromReadme(readmeText!));
        return Merge(sets.ToArray());
    }

    private static bool TakesValue(string after)
    {
        var trimmed = after.TrimStart();
        return trimmed.StartsWith("<") || trimmed.StartsWith("(") ||
               Regex.IsMatch(after, @"^\s+[A-Z][A-Z_]{2,}");
    }

    private static string Clean(string line)
    {
        var s = line;
        s = Regex.Replace(s, @"\[([^\]]*)\]\([^)]*\)", "$1");
        s = Regex.Replace(s, @"!\[[^\]]*\]\([^)]*\)", "");
        s = s.Replace("**", "").Replace("__", "").Replace("`", "").Replace("|", " ");
        s = Regex.Replace(s, @"^[\-\*\d\.\)>\s]+", "");
        s = Regex.Replace(s, @"\s+", " ").Trim();
        return Truncate(s, 130);
    }

    private static string Truncate(string s, int max) => s.Length <= max ? s : s[..(max - 1)].TrimEnd() + "…";
}
