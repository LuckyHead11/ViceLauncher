using System;
using System.IO;
using System.Linq;
using System.Threading;

namespace ViceLauncher.Services;

/// <summary>Looks for the game executable on the fixed drives, shallowly enough to be quick.</summary>
public static class GameFolderFinder
{
    private static readonly string[] Names = { "game_scarlett_master.exe", "GTA6.exe", "Default.exe" };

    private static readonly string[] Skip =
    {
        "Windows", "Program Files", "Program Files (x86)", "ProgramData", "$Recycle.Bin",
        "System Volume Information", "Recovery", "PerfLogs", "Users", "AppData", "$WinREAgent"
    };

    private static int _visited;

    public static string? Find(CancellationToken ct, Action<string>? progress = null)
    {
        _visited = 0;

        foreach (var drive in DriveInfo.GetDrives())
        {
            try
            {
                if (!drive.IsReady) continue;
                if (drive.DriveType is not (DriveType.Fixed or DriveType.Removable)) continue;

                var found = Walk(drive.RootDirectory.FullName, 0, ct, progress);
                if (found is not null) return found;
            }
            catch (OperationCanceledException)
            {
                throw;
            }
            catch
            {
                // an unreadable drive is skipped
            }
        }

        return null;
    }

    private static string? Walk(string dir, int depth, CancellationToken ct, Action<string>? progress)
    {
        ct.ThrowIfCancellationRequested();
        if (_visited > 20_000) return null;

        try
        {
            foreach (var name in Names)
            {
                var hit = Directory.EnumerateFiles(dir, name, SearchOption.TopDirectoryOnly).FirstOrDefault();
                if (hit is not null) return dir;
            }
        }
        catch
        {
            return null;
        }

        if (depth >= 3) return null;

        try
        {
            foreach (var sub in Directory.EnumerateDirectories(dir))
            {
                if (_visited++ > 20_000) return null;

                var name = Path.GetFileName(sub);
                if (Skip.Contains(name, StringComparer.OrdinalIgnoreCase)) continue;

                progress?.Invoke(sub);
                var hit = Walk(sub, depth + 1, ct, progress);
                if (hit is not null) return hit;
            }
        }
        catch
        {
            // permission denied inside a subtree only skips that subtree
        }

        return null;
    }
}
