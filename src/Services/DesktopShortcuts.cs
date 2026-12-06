using System;
using System.Collections.Generic;
using System.IO;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// A shortcut on the Desktop that starts one port through the launcher's headless command, so the
/// same flags, saves and Proton/runtime handling apply as from the Play button.
/// </summary>
public static class DesktopShortcuts
{
    public sealed record Result(bool Ok, string Message, string? Path);

    public static Result Create(Settings settings, string id, string? name = null)
    {
        var state = PortStore.LoadState(settings, id);
        var recipe = RecipeStore.HasRecipe(id) ? RecipeStore.Load(id) : null;
        var exe = (recipe is null ? null : InstallEngine.ResolvePath(settings, id, recipe.Run.Exe)) ?? state.Exe;
        if (!state.IsReady || string.IsNullOrWhiteSpace(exe) || !File.Exists(exe))
            return new Result(false, $"{id} is not installed. Install it first.", null);

        var label = string.IsNullOrWhiteSpace(name) ? "Play " + (RunnerCatalog.Find(id)?.Name ?? id) : name!;
        foreach (var bad in Path.GetInvalidFileNameChars()) label = label.Replace(bad, ' ');
        label = label.Trim();
        if (label.Length == 0) label = "ViceLauncher " + id;

        var desktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        if (string.IsNullOrWhiteSpace(desktop) || !Directory.Exists(desktop))
            return new Result(false, "No Desktop folder was found for this user.", null);

        var path = Path.Combine(desktop, label + ".lnk");
        var target = Environment.ProcessPath ?? Path.Combine(AppContext.BaseDirectory, "ViceLauncher.exe");
        // The launcher's own mark, not the port's executable: a .cmd wrapper has no icon, and a
        // port's icon (Darner's dragonfly) is not what a ViceLauncher shortcut should look like.
        var launcherIcon = Path.Combine(AppContext.BaseDirectory, "app.ico");
        var icon = File.Exists(launcherIcon) ? launcherIcon : target;
        try
        {
            var shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType is null) return new Result(false, "Windows Script Host is not available.", null);
            dynamic shell = Activator.CreateInstance(shellType)!;
            dynamic link = shell.CreateShortcut(path);
            link.TargetPath = target;
            link.Arguments = "--run \"" + id + "\"";
            link.WorkingDirectory = AppContext.BaseDirectory;
            link.Description = "Play " + (RunnerCatalog.Find(id)?.Name ?? id) + " through ViceLauncher";
            link.IconLocation = icon + ",0";
            link.Save();
            return new Result(true, "Shortcut saved to " + path, path);
        }
        catch (Exception ex)
        {
            return new Result(false, "Could not make the shortcut: " + ex.Message, null);
        }
    }

    /// <summary>
    /// Shortcuts made before the icon fix kept the port's own mark (Darner's dragonfly). Rewrite only
    /// shortcuts that point at this launcher with --run; nothing else in these folders is changed.
    /// </summary>
    public static void RepairExisting()
    {
        try
        {
            var launcher = Environment.ProcessPath ?? Path.Combine(AppContext.BaseDirectory, "ViceLauncher.exe");
            var icon = Path.Combine(AppContext.BaseDirectory, "app.ico");
            if (!File.Exists(icon)) return;
            var shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType is null) return;
            dynamic shell = Activator.CreateInstance(shellType)!;

            var folders = new List<string>
            {
                Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                    "Microsoft", "Internet Explorer", "Quick Launch", "User Pinned", "TaskBar")
            };
            foreach (var folder in folders)
            {
                if (string.IsNullOrWhiteSpace(folder) || !Directory.Exists(folder)) continue;
                foreach (var path in Directory.EnumerateFiles(folder, "*.lnk"))
                {
                    try
                    {
                        dynamic link = shell.CreateShortcut(path);
                        string target = link.TargetPath;
                        string args = link.Arguments ?? "";
                        if (!string.Equals(target, launcher, StringComparison.OrdinalIgnoreCase) ||
                            !args.TrimStart().StartsWith("--run ", StringComparison.Ordinal)) continue;
                        string current = link.IconLocation ?? "";
                        if (current.StartsWith(icon, StringComparison.OrdinalIgnoreCase)) continue;
                        link.IconLocation = icon + ",0";
                        link.Save();
                    }
                    catch
                    {
                        // one unreadable shortcut must not stop the others
                    }
                }
            }
        }
        catch
        {
            // cosmetic repair only
        }
    }
}
