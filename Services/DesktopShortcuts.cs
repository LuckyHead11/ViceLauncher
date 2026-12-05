using System;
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
        var icon = !string.IsNullOrWhiteSpace(state.Exe) && File.Exists(state.Exe) ? state.Exe : target;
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
}
