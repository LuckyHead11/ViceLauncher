using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record SetupItem(string Name, bool Ok, string Detail);

/// <summary>Checks the assumptions an install depends on, before the first install has to.</summary>
public static class SetupCheck
{
    public static List<SetupItem> Run(Settings s)
    {
        var items = new List<SetupItem>();
        var game = (s.GameFolder ?? "").Trim();
        var gameOk = game.Length > 0 && Directory.Exists(game);
        var exe = gameOk ? InstallEngine.FindGameExe(game) : null;

        items.Add(new("Game folder", gameOk && exe is not null,
            !gameOk ? "Not set, or the folder is missing."
                    : exe is null ? "No GTA VI executable in it."
                    : Path.GetFileName(exe) + " found"));

        var readable = false;
        var readWhy = "";
        if (gameOk)
        {
            try
            {
                readable = Directory.EnumerateFiles(game, "*", SearchOption.TopDirectoryOnly).Take(1).Any();
                if (!readable) readWhy = "The folder is empty.";
            }
            catch (Exception ex)
            {
                readWhy = ex.Message;
            }
        }
        items.Add(new("Game folder readable", gameOk && readable,
            !gameOk ? "Needs the folder above." : readable ? "Readable, and never written to." : readWhy));

        var ws = PathService.Workspace(s);
        string? gameRoot = null;
        try { gameRoot = gameOk ? Path.GetPathRoot(Path.GetFullPath(game)) : null; } catch { }
        var wsRoot = Path.GetPathRoot(ws);
        var sameDrive = gameRoot is not null &&
                        string.Equals(wsRoot, gameRoot, StringComparison.OrdinalIgnoreCase);
        items.Add(new("Ports on the game's drive", sameDrive,
            sameDrive ? ws : $"{wsRoot} is not {gameRoot}, so game files would be copied instead of linked."));

        var writable = false;
        var writeWhy = "";
        try
        {
            Directory.CreateDirectory(ws);
            var probe = Path.Combine(ws, ".vl-write-" + Guid.NewGuid().ToString("N")[..6] + ".tmp");
            File.WriteAllText(probe, "x");
            File.Delete(probe);
            writable = true;
        }
        catch (Exception ex)
        {
            writeWhy = ex.Message;
        }
        items.Add(new("Ports folder writable", writable, writable ? ws : writeWhy));

        var free = -1.0;
        try
        {
            if (!string.IsNullOrEmpty(wsRoot)) free = new DriveInfo(wsRoot).AvailableFreeSpace / (1024.0 * 1024 * 1024);
        }
        catch
        {
            // An unplugged or network drive: the check above already says the folder is unusable.
        }
        items.Add(new("Free space for a source build", free < 0 || free >= 15,
            free < 0 ? "Unknown" : $"{free:0.0} GB free; a source build needs about 15 GB."));

        var git = Toolchain.FindGit();
        items.Add(new("git", git, git ? "Found" : "Not found yet: needed by source builds, and the launcher installs it on first use."));

        var cargo = Toolchain.HasCargo;
        items.Add(new("Rust", cargo, cargo
            ? "Found"
            : "Not installed yet: the launcher installs it when a port is built from source."));

        items.Add(new("VC++ runtime", Toolchain.HasVcRuntime, Toolchain.HasVcRuntime
            ? "Found"
            : "Not installed yet: ports that ship a prebuilt binary need it."));

        return items;
    }

    /// <summary>Title and body for the dialog: ticks for what is right, crosses for what is not.</summary>
    public static (string Title, string Body) Describe(List<SetupItem> items)
    {
        var bad = items.Count(i => !i.Ok);
        var title = bad == 0
            ? "Your setup is ready"
            : bad == 1 ? "One thing needs attention" : $"{bad} things need attention";

        var body = string.Join("\n", items.Select(i => (i.Ok ? "✓ " : "✗ ") + i.Name + "\n     " + i.Detail));
        return (title, body);
    }
}
