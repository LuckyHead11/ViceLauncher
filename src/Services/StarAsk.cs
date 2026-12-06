using System;

namespace ViceLauncher.Services;

/// <summary>The one-time "leave a star" ask, and where it goes.</summary>
public static class StarAsk
{
    public const string Url = "https://github.com/LuckyHead11/ViceLauncher";

    /// <summary>A run that lasted this long counts as the program having done its job.</summary>
    public static readonly TimeSpan Enough = TimeSpan.FromMinutes(10);

    /// <summary>Asked once, and only after a real session, never on a first look at the window.</summary>
    public static bool Due(TimeSpan ran, bool asked) => !asked && ran >= Enough;
}
