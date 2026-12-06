using System;

namespace ViceLauncher.Services;

/// <summary>
/// The link the "Suggest" button opens: GitHub's new-issue form with the title, the description and
/// the enhancement label already filled in. Nothing is posted from here; the user submits it.
/// </summary>
public static class Suggestions
{
    public const string Repo = "LuckyHead11/ViceLauncher";

    /// <summary>GitHub's own label for a feature request, so it lands in the same list as the rest.</summary>
    public const string Label = "enhancement";

    /// <summary>Marks the issue as a feature request before a reader opens it.</summary>
    public const string TitlePrefix = "[Suggestion] ";

    /// <summary>Browsers and GitHub both get unhappy with very long query strings.</summary>
    public const int BodyLimit = 4000;

    public static string Url(string title, string body, string version, string os)
    {
        var text = (body ?? "").Trim();
        if (text.Length > BodyLimit) text = text[..BodyLimit].TrimEnd() + "...";
        var footer = $"\n\n---\nViceLauncher {version} on {os}";
        var cleaned = (title ?? "").Trim();
        if (cleaned.StartsWith(TitlePrefix, StringComparison.OrdinalIgnoreCase))
            cleaned = cleaned[TitlePrefix.Length..].TrimStart();
        return $"https://github.com/{Repo}/issues/new?labels={Label}" +
               "&title=" + Uri.EscapeDataString(TitlePrefix + cleaned) +
               "&body=" + Uri.EscapeDataString(text + footer);
    }
}
