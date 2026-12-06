using System;
using System.Collections.Generic;
using System.IO;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record HardwareLine(string Label, string Value, bool Warn);

/// <summary>What this PC has, and whether it is enough for the ports on the board.</summary>
public static class HardwareCheck
{
    public static List<HardwareLine> Run(Settings settings, Rig rig, string? portsRoot)
    {
        var lines = new List<HardwareLine>
        {
            new("GPU", string.IsNullOrWhiteSpace(rig.GpuName) ? "not detected" : rig.GpuName, false),
            new("VRAM", rig.VramGb > 0 ? rig.VramGb + " GB" : "not detected", rig.VramGb is > 0 and < 8),
            new("CPU", rig.Cpu, false),
            new("RAM", rig.RamGb + " GB", rig.RamGb is > 0 and < 16),
            new("Windows", rig.Os + " · build " + Environment.OSVersion.Version.Build, false)
        };

        var drive = FreeSpace(portsRoot ?? settings.WorkspaceRoot ?? settings.GameFolder, out var free);
        if (free >= 0)
            lines.Add(new HardwareLine("Free space", $"{free:0} GB" + (drive is null ? "" : " on " + drive), free < 10));

        lines.Add(new HardwareLine("DirectX 12", FilePresent("d3d12.dll") ? "present" : "missing", !FilePresent("d3d12.dll")));
        lines.Add(new HardwareLine("DXGI", FilePresent("dxgi.dll") ? "present" : "missing", !FilePresent("dxgi.dll")));
        lines.Add(new HardwareLine("D3D compiler", FilePresent("d3dcompiler_47.dll") ? "present" : "missing", !FilePresent("d3dcompiler_47.dll")));

        return lines;
    }

    /// <summary>The one-line caution shown under a port's fit score.</summary>
    public static string? Note(Rig rig)
    {
        if (rig.VramGb is > 0 and < 8)
            return rig.VramGb + " GB of VRAM, under the 8 GB most ports ask for";

        if (rig.RamGb is > 0 and < 16)
            return rig.RamGb + " GB of RAM, under the 16 GB most ports ask for";

        return null;
    }

    private static bool FilePresent(string name)
    {
        try
        {
            return File.Exists(Path.Combine(Environment.SystemDirectory, name));
        }
        catch
        {
            return false;
        }
    }

    private static string? FreeSpace(string? path, out double gigabytes)
    {
        gigabytes = -1;
        if (string.IsNullOrWhiteSpace(path)) return null;

        try
        {
            var root = Path.GetPathRoot(Path.GetFullPath(path));
            if (string.IsNullOrWhiteSpace(root)) return null;

            var drive = new DriveInfo(root);
            if (!drive.IsReady) return null;

            gigabytes = drive.AvailableFreeSpace / 1024.0 / 1024 / 1024;
            return drive.Name.TrimEnd('\\');
        }
        catch
        {
            return null;
        }
    }
}
