using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public static class SystemInfo
{
    private const string DisplayClassGuid = "{4d36e968-e325-11ce-bfc1-08002be10318}";
    private const string DisplayClass = @"SYSTEM\CurrentControlSet\Control\Class\" + DisplayClassGuid;

    /// <summary>An adapter Windows has loaded, as the picker and the fit score need it.</summary>
    public sealed record Adapter(string Name, int VramGb, bool Discrete);

    /// <summary>Every loaded adapter, best first, so Settings can offer the real choice.</summary>
    public static List<Adapter> Adapters()
    {
        var list = new List<Adapter>();
        foreach (var a in ActiveAdapters())
        {
            if (string.IsNullOrWhiteSpace(a.Name)) continue;
            var gb = a.Bytes > 1 ? (int)Math.Round(a.Bytes / 1024.0 / 1024 / 1024) : 0;
            if (list.Any(x => string.Equals(x.Name, a.Name, StringComparison.OrdinalIgnoreCase))) continue;
            list.Add(new Adapter(a.Name!, gb, a.Discrete));
        }

        // Discrete cards first, then the largest, which is the order the picker should read in.
        list.Sort((x, y) => y.Discrete != x.Discrete
            ? (y.Discrete ? 1 : -1)
            : y.VramGb.CompareTo(x.VramGb));
        return list;
    }

    /// <summary>The rig the fit score is worked out for: the chosen card, or the best one here.</summary>
    public static Rig Detect(string? preferredAdapter = null)
    {
        var rig = new Rig();
        var (name, vram) = BestGpu(preferredAdapter);
        rig.GpuName = name;
        rig.VramGb = vram;
        rig.GpuVendor = Vendor(name);
        rig.Cpu = ReadString(@"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")?.Trim()
                  ?? Environment.GetEnvironmentVariable("PROCESSOR_IDENTIFIER")
                  ?? "Unknown CPU";
        rig.RamGb = (int)Math.Round(TotalRamGb());
        rig.Os = ReadString(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName") ?? "Windows";
        if (rig.Os.StartsWith("Windows 10", StringComparison.OrdinalIgnoreCase) &&
            Environment.OSVersion.Version.Build >= 22000)
            rig.Os = rig.Os.Replace("Windows 10", "Windows 11");
        return rig;
    }

    public static GameFolderScan Scan(string folder)
    {
        var scan = new GameFolderScan { Folder = folder };
        if (string.IsNullOrWhiteSpace(folder) || !Directory.Exists(folder)) return scan;

        // One unreadable subfolder must not throw out of here: callers treat this as a summary.
        try
        {
            scan.HasConfig = File.Exists(Path.Combine(folder, "MicrosoftGame.config"))
                             || Directory.EnumerateFiles(folder, "MicrosoftGame.config", SearchOption.AllDirectories).Any();

            var known = new[] { "game_scarlett_master.exe", "GTA6.exe", "Default.exe" };
            scan.Exe = known
                .Select(n => Directory.EnumerateFiles(folder, n, SearchOption.AllDirectories).FirstOrDefault())
                .FirstOrDefault(p => p is not null);

            scan.Exe ??= Directory.EnumerateFiles(folder, "*.exe", SearchOption.AllDirectories)
                .Select(f => new FileInfo(f))
                .OrderByDescending(f => f.Length)
                .FirstOrDefault()?.FullName;
        }
        catch
        {
            // keep whatever was found; the exe/config probes are only a hint
        }

        try
        {
            foreach (var file in Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories))
            {
                scan.FileCount++;
                try
                {
                    var info = new FileInfo(file);
                    scan.TotalBytes += info.Length;
                    if (info.Extension.Equals(".rpf", StringComparison.OrdinalIgnoreCase)) scan.RpfCount++;
                }
                catch
                {
                    // a file changing under us is not a reason to fail the scan
                }
            }
        }
        catch
        {
            // a locked subfolder leaves the count partial, which is fine for a summary line
        }

        return scan;
    }

    private static (string Name, int VramGb) BestGpu(string? preferredAdapter = null)
    {
        if (!string.IsNullOrWhiteSpace(preferredAdapter))
        {
            var adaptersForPick = ActiveAdapters();
            var chosen = adaptersForPick.FirstOrDefault(a =>
                             string.Equals(a.Name, preferredAdapter, StringComparison.OrdinalIgnoreCase));
            if (chosen.Name is null)
                chosen = adaptersForPick.FirstOrDefault(a => a.Name is not null &&
                             a.Name.Contains(preferredAdapter!, StringComparison.OrdinalIgnoreCase));
            if (chosen.Name is not null)
                return (chosen.Name, chosen.Bytes > 1 ? (int)Math.Round(chosen.Bytes / 1024.0 / 1024 / 1024) : 0);
            // A card that is no longer installed: fall back to the best one rather than "Unknown".
        }

        // Prefer a discrete card among the adapters Windows has loaded, not simply Video0: on a
        // laptop Video0 is the integrated GPU, which would make every NVIDIA/AMD port look like a
        // "poor match" and report 0 GB of VRAM. The class key keeps cards that were replaced, so it
        // is only the fallback.
        var adapters = ActiveAdapters();
        if (adapters.Count > 0)
        {
            var pick = adapters.Where(a => a.Discrete).OrderByDescending(a => a.Bytes).FirstOrDefault();
            if (pick.Name is null) pick = adapters.OrderByDescending(a => a.Bytes).FirstOrDefault();
            if (pick.Name is not null)
                return (pick.Name, pick.Bytes > 1 ? (int)Math.Round(pick.Bytes / 1024.0 / 1024 / 1024) : 0);
        }

        var bestName = "Unknown GPU";
        long bestBytes = 0;

        try
        {
            using var key = Registry.LocalMachine.OpenSubKey(DisplayClass);
            if (key is null) return (bestName, 0);

            foreach (var sub in key.GetSubKeyNames())
            {
                if (!sub.All(char.IsDigit)) continue;

                try
                {
                    using var gpu = key.OpenSubKey(sub);
                    if (gpu is null) continue;

                    var name = (gpu.GetValue("DriverDesc") as string)?.Trim();
                    if (string.IsNullOrWhiteSpace(name) || name.Contains("Basic Display", StringComparison.OrdinalIgnoreCase))
                        continue;

                    long bytes = 0;
                    if (gpu.GetValue("HardwareInformation.qwMemorySize") is long qw) bytes = qw;
                    else if (gpu.GetValue("HardwareInformation.MemorySize") is byte[] raw && raw.Length >= 8)
                        bytes = BitConverter.ToInt64(raw, 0);

                    var weight = bytes > 0 ? bytes : 1;
                    if (weight <= bestBytes) continue;

                    bestBytes = weight;
                    bestName = name;
                }
                catch
                {
                    // one unreadable subkey should not cost us the whole scan
                }
            }
        }
        catch
        {
            // fall through with what we have
        }

        return (bestName, bestBytes > 1 ? (int)Math.Round(bestBytes / 1024.0 / 1024 / 1024) : 0);
    }

    /// <summary>Every adapter Windows has actually loaded, with its dedicated memory and kind.</summary>
    private static List<(string? Name, long Bytes, bool Discrete)> ActiveAdapters()
    {
        var found = new List<(string? Name, long Bytes, bool Discrete)>();
        void Add(RegistryKey? key)
        {
            if (key is null) return;
            var name = (key.GetValue("DriverDesc") as string)?.Trim();
            if (string.IsNullOrWhiteSpace(name) ||
                name.Contains("Basic Display", StringComparison.OrdinalIgnoreCase))
                return;
            if (found.Any(a => string.Equals(a.Name, name, StringComparison.OrdinalIgnoreCase))) return;

            long bytes = 0;
            if (key.GetValue("HardwareInformation.qwMemorySize") is long qw) bytes = qw;
            else if (key.GetValue("HardwareInformation.MemorySize") is byte[] raw && raw.Length >= 8)
                bytes = BitConverter.ToInt64(raw, 0);
            found.Add((name, bytes, IsDiscrete(name)));
        }

        const string prefix = @"\Registry\Machine\";
        try
        {
            using var map = Registry.LocalMachine.OpenSubKey(@"HARDWARE\DEVICEMAP\VIDEO");
            if (map is not null)
            {
                for (var i = 0; i < 10; i++)
                {
                    if (map.GetValue(@"\Device\Video" + i) is not string path) continue;
                    if (!path.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
                    try
                    {
                        using var key = Registry.LocalMachine.OpenSubKey(path.Substring(prefix.Length));
                        Add(key);
                    }
                    catch
                    {
                        // one unreadable adapter should not cost us the others
                    }
                }
            }
        }
        catch
        {
            // the whole map can be missing on a remote desktop session
        }

        // A render-only laptop GPU (NVIDIA Optimus / AMD Enduro without a MUX switch) never owns a
        // \Device\VideoN entry, so DEVICEMAP only lists the integrated GPU that drives the panel.
        // Present PCI display devices are in the device tree, so enumerate those too (#282).
        try
        {
            using var pci = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\PCI");
            if (pci is not null)
            {
                foreach (var ven in pci.GetSubKeyNames())
                {
                    using var venKey = pci.OpenSubKey(ven);
                    if (venKey is null) continue;
                    foreach (var instance in venKey.GetSubKeyNames())
                    {
                        using var devKey = venKey.OpenSubKey(instance);
                        if (devKey is null) continue;
                        if (!string.Equals(devKey.GetValue("ClassGUID") as string, DisplayClassGuid,
                                           StringComparison.OrdinalIgnoreCase))
                            continue;
                        if (devKey.GetValue("ConfigFlags") is int flags && (flags & 1) != 0)
                            continue; // disabled in Device Manager
                        if (!PresentPnpDevice($@"PCI\{ven}\{instance}")) continue;
                        var driver = (devKey.GetValue("Driver") as string)?.Trim();
                        if (string.IsNullOrWhiteSpace(driver)) continue;
                        try
                        {
                            using var classKey = Registry.LocalMachine.OpenSubKey(
                                @"SYSTEM\CurrentControlSet\Control\Class\" + driver.TrimStart('\\'));
                            Add(classKey);
                        }
                        catch
                        {
                            // one unreadable adapter should not cost us the others
                        }
                    }
                }
            }
        }
        catch
        {
            // the PCI enum is not readable: keep what DEVICEMAP gave us
        }
        return found;
    }

    [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode)]
    private static extern int CM_Locate_DevNodeW(out uint devNode, string deviceId, uint flags);

    /// <summary>True when Windows still has the device in the tree (not a removed/phantom record).</summary>
    private static bool PresentPnpDevice(string instanceId)
    {
        try { return CM_Locate_DevNodeW(out _, instanceId, 0) == 0; }
        catch
        {
            // cfgmgr32 cannot answer: let the caller decide from the registry record
            return true;
        }
    }

    /// <summary>A card with its own memory, as opposed to an Intel/AMD integrated GPU.</summary>
    private static bool IsDiscrete(string name)
    {
        if (name.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase)) return true;
        if (name.Contains("Intel", StringComparison.OrdinalIgnoreCase)) return false;
        if (name.Contains("Radeon", StringComparison.OrdinalIgnoreCase) ||
            name.Contains("AMD", StringComparison.OrdinalIgnoreCase))
        {
            // "AMD Radeon(TM) Graphics" and "Radeon Vega 8" are APUs; "Radeon RX 9060 XT" is a card.
            return !(name.Contains("Graphics", StringComparison.OrdinalIgnoreCase) ||
                     name.Contains("Vega", StringComparison.OrdinalIgnoreCase) ||
                     name.Contains("APU", StringComparison.OrdinalIgnoreCase));
        }
        return false;
    }

    private static string Vendor(string gpu)
    {
        if (gpu.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase)) return "NVIDIA";
        if (gpu.Contains("Radeon", StringComparison.OrdinalIgnoreCase) || gpu.Contains("AMD", StringComparison.OrdinalIgnoreCase)) return "AMD";
        if (gpu.Contains("Intel", StringComparison.OrdinalIgnoreCase)) return "Intel";
        return "Unknown";
    }

    private static string? ReadString(string path, string name)
    {
        try
        {
            using var key = Registry.LocalMachine.OpenSubKey(path);
            return key?.GetValue(name) as string;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>True on a Steam Deck running Windows: Valve's BIOS names Jupiter or Galileo.</summary>
    public static bool IsSteamDeck()
    {
        var maker = ReadString(@"HARDWARE\DESCRIPTION\System\BIOS", "SystemManufacturer") ?? "";
        var product = ReadString(@"HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName") ?? "";
        var board = ReadString(@"HARDWARE\DESCRIPTION\System\BIOS", "BaseBoardProduct") ?? "";
        return maker.Contains("Valve", StringComparison.OrdinalIgnoreCase)
               || product is "Jupiter" or "Galileo"
               || board is "Jupiter" or "Galileo";
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatusEx
    {
        public uint Length;
        public uint MemoryLoad;
        public ulong TotalPhys;
        public ulong AvailPhys;
        public ulong TotalPageFile;
        public ulong AvailPageFile;
        public ulong TotalVirtual;
        public ulong AvailVirtual;
        public ulong AvailExtendedVirtual;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatusEx buffer);

    /// <summary>Free physical memory right now, or -1 when it cannot be read.</summary>
    public static double FreeRamGb()
    {
        var status = new MemoryStatusEx { Length = (uint)Marshal.SizeOf<MemoryStatusEx>() };
        return GlobalMemoryStatusEx(ref status) ? status.AvailPhys / 1024.0 / 1024 / 1024 : -1;
    }

    private static double TotalRamGb()
    {
        var status = new MemoryStatusEx { Length = (uint)Marshal.SizeOf<MemoryStatusEx>() };
        return GlobalMemoryStatusEx(ref status) ? status.TotalPhys / 1024.0 / 1024 / 1024 : 0;
    }
}
