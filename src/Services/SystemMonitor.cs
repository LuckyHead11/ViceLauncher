using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace ViceLauncher.Services;

public sealed record Metrics(
    double CpuPercent,
    double RamUsedGb,
    double RamTotalGb,
    double GpuPercent,
    double VramUsedGb,
    double VramTotalGb);

/// <summary>CPU, RAM, GPU and VRAM once a second, without a package: GetSystemTimes, GlobalMemoryStatusEx and PDH.</summary>
public sealed class SystemMonitor : IDisposable
{
    private readonly PdhGpu _gpu = new();
    private readonly double _vramTotalGb;
    private ulong _prevIdle, _prevKernel, _prevUser;
    private bool _hasCpuBaseline;

    public SystemMonitor(double vramTotalGb)
    {
        _vramTotalGb = vramTotalGb;
    }

    public Metrics Sample()
    {
        var cpu = CpuPercent();

        var mem = new MemoryStatusEx { Length = (uint)Marshal.SizeOf<MemoryStatusEx>() };
        GlobalMemoryStatusEx(ref mem);
        var totalGb = mem.TotalPhys / 1024.0 / 1024 / 1024;
        var usedGb = (mem.TotalPhys - mem.AvailPhys) / 1024.0 / 1024 / 1024;

        _gpu.Sample(out var gpuPercent, out var vramBytes);
        var vramGb = vramBytes / 1024.0 / 1024 / 1024;

        return new Metrics(cpu, usedGb, totalGb, gpuPercent, vramGb, _vramTotalGb);
    }

    private double CpuPercent()
    {
        if (!GetSystemTimes(out var idle, out var kernel, out var user)) return 0;

        var idleTicks = idle.ToUInt64();
        var kernelTicks = kernel.ToUInt64();
        var userTicks = user.ToUInt64();

        if (!_hasCpuBaseline)
        {
            _prevIdle = idleTicks;
            _prevKernel = kernelTicks;
            _prevUser = userTicks;
            _hasCpuBaseline = true;
            return 0;
        }

        var idleDelta = idleTicks - _prevIdle;
        var totalDelta = (kernelTicks - _prevKernel) + (userTicks - _prevUser);

        _prevIdle = idleTicks;
        _prevKernel = kernelTicks;
        _prevUser = userTicks;

        if (totalDelta == 0) return 0;
        var busy = 100.0 * (1.0 - (double)idleDelta / totalDelta);
        return Math.Clamp(busy, 0, 100);
    }

    public void Dispose() => _gpu.Dispose();

    [StructLayout(LayoutKind.Sequential)]
    private struct FileTime
    {
        public uint Low;
        public uint High;
        public ulong ToUInt64() => ((ulong)High << 32) | Low;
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

    [DllImport("kernel32.dll")]
    private static extern bool GetSystemTimes(out FileTime idle, out FileTime kernel, out FileTime user);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatusEx buffer);
}

/// <summary>GPU utilisation and dedicated memory from the Windows performance counters.</summary>
internal sealed class PdhGpu : IDisposable
{
    private const uint PdhFmtDouble = 0x00000200;
    private const uint PdhMoreData = 0x800007D2;

    private IntPtr _query;
    private IntPtr _engineCounter;
    private IntPtr _memoryCounter;
    private bool _ready;

    public PdhGpu()
    {
        if (PdhOpenQueryW(null, IntPtr.Zero, out _query) != 0) return;

        var engine = PdhAddEnglishCounterW(_query, @"\GPU Engine(*)\Utilization Percentage", IntPtr.Zero, out _engineCounter);
        var memory = PdhAddEnglishCounterW(_query, @"\GPU Adapter Memory(*)\Dedicated Usage", IntPtr.Zero, out _memoryCounter);

        _ready = engine == 0 && memory == 0;
        PdhCollectQueryData(_query);
    }

    public void Sample(out double gpuPercent, out double vramBytes)
    {
        gpuPercent = 0;
        vramBytes = 0;
        if (!_ready) return;
        if (PdhCollectQueryData(_query) != 0) return;

        double best = 0;
        foreach (var (name, value) in Read(_engineCounter))
        {
            if (!name.Contains("engtype_3D", StringComparison.OrdinalIgnoreCase)) continue;
            if (value > best) best = value;
        }
        gpuPercent = Math.Clamp(best, 0, 100);

        foreach (var (_, value) in Read(_memoryCounter))
            if (value > vramBytes) vramBytes = value;
    }

    private static List<(string Name, double Value)> Read(IntPtr counter)
    {
        var list = new List<(string, double)>();
        if (counter == IntPtr.Zero) return list;

        uint size = 0;
        var status = PdhGetFormattedCounterArrayW(counter, PdhFmtDouble, ref size, out var count, IntPtr.Zero);
        if (status != PdhMoreData || size == 0) return list;

        var buffer = Marshal.AllocHGlobal((int)size);
        try
        {
            status = PdhGetFormattedCounterArrayW(counter, PdhFmtDouble, ref size, out count, buffer);
            if (status != 0) return list;

            var itemSize = Marshal.SizeOf<CounterItem>();
            for (uint i = 0; i < count; i++)
            {
                var item = Marshal.PtrToStructure<CounterItem>(buffer + (int)(i * itemSize));
                if (item.Value.Status != 0) continue;
                if (double.IsNaN(item.Value.DoubleValue) || double.IsInfinity(item.Value.DoubleValue)) continue;
                var name = item.Name == IntPtr.Zero ? "" : Marshal.PtrToStringUni(item.Name) ?? "";
                list.Add((name, item.Value.DoubleValue));
            }
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }

        return list;
    }

    public void Dispose()
    {
        if (_query != IntPtr.Zero) PdhCloseQuery(_query);
        _query = IntPtr.Zero;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CounterValue
    {
        public uint Status;
        public double DoubleValue;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CounterItem
    {
        public IntPtr Name;
        public CounterValue Value;
    }

    [DllImport("pdh.dll", CharSet = CharSet.Unicode)]
    private static extern uint PdhOpenQueryW(string? dataSource, IntPtr userData, out IntPtr query);

    [DllImport("pdh.dll", CharSet = CharSet.Unicode)]
    private static extern uint PdhAddEnglishCounterW(IntPtr query, string path, IntPtr userData, out IntPtr counter);

    [DllImport("pdh.dll")]
    private static extern uint PdhCollectQueryData(IntPtr query);

    [DllImport("pdh.dll", CharSet = CharSet.Unicode)]
    private static extern uint PdhGetFormattedCounterArrayW(IntPtr counter, uint format, ref uint bufferSize, out uint itemCount, IntPtr buffer);

    [DllImport("pdh.dll")]
    private static extern uint PdhCloseQuery(IntPtr query);
}
