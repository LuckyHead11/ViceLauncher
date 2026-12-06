using System;
using System.Collections.Generic;

namespace ViceLauncher.Model;

public sealed class Rig
{
    public string GpuName { get; set; } = "Unknown GPU";
    public string GpuVendor { get; set; } = "Unknown";
    public int VramGb { get; set; }
    public string Cpu { get; set; } = "Unknown CPU";
    public int RamGb { get; set; }
    public string Os { get; set; } = "Windows";

    public string Summary =>
        $"{GpuName} · {VramGb} GB · {Cpu} · {RamGb} GB RAM";

    public static readonly Rig Unknown = new();
}

public sealed class GameFolderScan
{
    public string Folder { get; set; } = "";
    public string? Exe { get; set; }
    public bool HasConfig { get; set; }
    public int FileCount { get; set; }
    public long TotalBytes { get; set; }
    public int RpfCount { get; set; }

    public bool LooksLikeGame => Exe is not null || HasConfig || RpfCount > 0;

    public string Summary
    {
        get
        {
            if (!LooksLikeGame) return "No GTA VI files found in this folder.";
            var parts = new List<string>();
            if (Exe is not null) parts.Add(System.IO.Path.GetFileName(Exe));
            if (RpfCount > 0) parts.Add($"{RpfCount} .rpf");
            parts.Add($"{FileCount} files");
            parts.Add($"{TotalBytes / 1024.0 / 1024 / 1024:0.0} GB");
            return string.Join(" · ", parts);
        }
    }
}

