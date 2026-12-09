using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

namespace ViceLauncher.Services;

/// <summary>
/// The game window's title, when the foreground window belongs to the port's process tree. The
/// wrapper-based ports (CNF, GIMZZY, larp-dilih) start the engine from a script and send its output
/// to a log, but the engine keeps its frame rate in the title: `Americas | larp 75 fps 13.3 ms/frame`.
/// </summary>
public static class GameWindow
{
    public static IntPtr ForegroundInTree(int rootPid)
    {
        var front = GetForegroundWindow();
        if (front == IntPtr.Zero) return IntPtr.Zero;
        GetWindowThreadProcessId(front, out var pid);
        return InTree((int)pid, rootPid) ? front : IntPtr.Zero;
    }

    public static string Title(IntPtr window)
    {
        var text = new StringBuilder(512);
        GetWindowText(window, text, text.Capacity);
        return text.ToString();
    }

    /// <summary>
    /// Working set of the port's process and everything it started, in bytes. A wrapper-based port
    /// (CNF, GIMZZY, larp-dilih) runs the game as a child, so the wrapper alone reads a few MB.
    /// </summary>
    public static long TreeWorkingSet(int rootPid)
    {
        var snapshot = CreateToolhelp32Snapshot(0x2, 0); // TH32CS_SNAPPROCESS
        if (snapshot == IntPtr.Zero || snapshot == new IntPtr(-1)) return 0;
        try
        {
            var parents = new Dictionary<int, int>();
            var entry = new ProcessEntry { Size = (uint)Marshal.SizeOf<ProcessEntry>() };
            if (!Process32First(snapshot, ref entry)) return 0;
            do
            {
                parents[(int)entry.ProcessId] = (int)entry.ParentProcessId;
                entry.Size = (uint)Marshal.SizeOf<ProcessEntry>();
            } while (Process32Next(snapshot, ref entry));

            long total = 0;
            foreach (var pid in parents.Keys)
            {
                var hopPid = pid;
                var inside = false;
                for (var hop = 0; hop < 16 && hopPid != 0; hop++)
                {
                    if (hopPid == rootPid) { inside = true; break; }
                    if (!parents.TryGetValue(hopPid, out var parent)) break;
                    hopPid = parent;
                }
                if (!inside) continue;
                try
                {
                    using var process = Process.GetProcessById(pid);
                    total += process.WorkingSet64;
                }
                catch
                {
                    // The process ended between the snapshot and the read.
                }
            }
            return total;
        }
        finally
        {
            CloseHandle(snapshot);
        }
    }

    private static bool InTree(int pid, int rootPid)
    {
        if (pid == rootPid) return true;
        var snapshot = CreateToolhelp32Snapshot(0x2, 0); // TH32CS_SNAPPROCESS
        if (snapshot == IntPtr.Zero || snapshot == new IntPtr(-1)) return false;
        try
        {
            var parents = new Dictionary<int, int>();
            var entry = new ProcessEntry { Size = (uint)Marshal.SizeOf<ProcessEntry>() };
            if (!Process32First(snapshot, ref entry)) return false;
            do
            {
                parents[(int)entry.ProcessId] = (int)entry.ParentProcessId;
                entry.Size = (uint)Marshal.SizeOf<ProcessEntry>();
            } while (Process32Next(snapshot, ref entry));

            for (var hop = 0; hop < 16 && parents.TryGetValue(pid, out var parent) && parent != 0; hop++)
            {
                if (parent == rootPid) return true;
                pid = parent;
            }
            return false;
        }
        finally
        {
            CloseHandle(snapshot);
        }
    }

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr window, StringBuilder text, int count);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint processId);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern bool Process32First(IntPtr snapshot, ref ProcessEntry entry);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern bool Process32Next(IntPtr snapshot, ref ProcessEntry entry);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct ProcessEntry
    {
        public uint Size;
        public uint Usage;
        public uint ProcessId;
        public IntPtr Heap;
        public uint ModuleId;
        public uint Threads;
        public uint ParentProcessId;
        public int Priority;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        public string Name;
    }
}
