using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>Whether the shaders were warmed for the build that is installed now.</summary>
public static class ShaderStatus
{
    public static bool Prepared(PortState state) => state.ShadersPreparedAt is not null;

    /// <summary>
    /// Prepared, but for a different build than the one installed now: the warm-up's caches belong
    /// to the previous version, so they have to be made again.
    /// </summary>
    public static bool Stale(PortState state) =>
        Prepared(state) &&
        !string.Equals(state.ShadersPreparedFor ?? "", state.InstalledRef ?? "", System.StringComparison.OrdinalIgnoreCase);
}
