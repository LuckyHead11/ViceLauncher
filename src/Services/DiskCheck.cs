using System;
using System.IO;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>What an install will take, and whether the ports drive can hold it.</summary>
public static class DiskCheck
{
    /// <summary>Rough size of one installed port. Game files are linked, so this is only the port itself.</summary>
    public static double NeedGb(Recipe recipe)
    {
        var type = recipe.Source.Type ?? "";
        return type.Contains("git", StringComparison.OrdinalIgnoreCase)
               || type.Contains("local", StringComparison.OrdinalIgnoreCase)
            ? 15
            : 12;
    }

    public static (bool Ok, double FreeGb, double NeedGb, string Message) Check(Settings s, Recipe recipe)
    {
        var need = NeedGb(recipe);
        var free = FreeGb(PathService.Workspace(s));
        var ok = free < 0 || free >= need;
        var message = ok
            ? $"{free:0.#} GB free; about {need:0} GB needed."
            : $"Not enough space on the ports drive: about {need:0} GB is needed and {free:0.#} GB is free. "
              + "Free some space or move the ports folder in Settings.";
        return (ok, free, need, message);
    }

    public static double FreeGb(string path)
    {
        try
        {
            var root = Path.GetPathRoot(Path.GetFullPath(path));
            return string.IsNullOrEmpty(root) ? -1 : new DriveInfo(root).AvailableFreeSpace / (1024.0 * 1024 * 1024);
        }
        catch
        {
            return -1;
        }
    }
}
