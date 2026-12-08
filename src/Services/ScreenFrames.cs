using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace ViceLauncher.Services;

/// <summary>
/// Counts the frames the display actually shows for a port's window, using the Desktop Duplication
/// API: no administrator rights, no service, no injection and no yellow capture border. What it
/// reports is what reached the screen, so it never exceeds the monitor's refresh rate and reads
/// nothing while the game is paused or in the background. The port's own frame lines stay the
/// fallback for the cases duplication cannot see (no window yet, a switched desktop, a protected
/// surface).
/// </summary>
public sealed class ScreenFrames : IDisposable
{
    private readonly int _rootPid;
    private readonly Func<IntPtr> _window;
    private readonly Func<double> _clock;
    private readonly Action<FrameSample> _onSample;
    private Thread? _thread;
    private volatile bool _stop;

    public ScreenFrames(int rootPid, Func<IntPtr> window, Func<double> clock, Action<FrameSample> onSample)
    {
        _rootPid = rootPid;
        _window = window;
        _clock = clock;
        _onSample = onSample;
    }

    public void Start()
    {
        if (_thread is not null) return;
        _thread = new Thread(Run) { IsBackground = true, Name = "screen frames" };
        _thread.Start();
    }

    private void Run()
    {
        var waited = 0;
        while (!_stop)
        {
            var window = _window();
            if (window == IntPtr.Zero) window = ForegroundInTree();
            if (window == IntPtr.Zero)
            {
                Thread.Sleep(500);
                continue;
            }
            using var dup = Duplication.Open(window);
            if (dup is null)
            {
                // The window exists but its monitor cannot be duplicated (yet). Try again, but do
                // not spin forever: a build that never draws is not worth a thread.
                if (++waited > 60) return;
                Thread.Sleep(1000);
                continue;
            }
            Count(dup, window);
            return;
        }
    }

    private void Count(Duplication dup, IntPtr window)
    {
        var info = Marshal.AllocHGlobal(128);
        var seconds = 0.0;
        var frames = 0;
        try
        {
            while (!_stop)
            {
                if (!ForegroundIsGame())
                {
                    // Alt-tabbed: other windows would be counted too. Stop the current second.
                    frames = 0;
                    seconds = _clock();
                    Thread.Sleep(200);
                    continue;
                }

                var hr = dup.Acquire(100, info, out var resource);
                if (hr == 0)
                {
                    frames += (int)Marshal.ReadInt32(info, 16); // DXGI_OUTDUPL_FRAME_INFO.AccumulatedFrames
                    if (resource != IntPtr.Zero) Marshal.Release(resource);
                    dup.Release();
                }
                else if (hr != DxgiWaitTimeout)
                {
                    return; // DXGI_ERROR_ACCESS_LOST: a display change ended this duplication.
                }

                var now = _clock();
                var span = now - seconds;
                if (span < 1.0) continue;
                _onSample(new FrameSample(now, frames / span, null, null, frames));
                frames = 0;
                seconds = now;
            }
        }
        finally
        {
            Marshal.FreeHGlobal(info);
        }
    }

    /// <summary>The foreground window, when it belongs to the port's process tree (a port often
    /// starts the engine from a wrapper, so the spawned process owns no window of its own).</summary>
    private IntPtr ForegroundInTree()
    {
        var front = GetForegroundWindow();
        if (front == IntPtr.Zero) return IntPtr.Zero;
        GetWindowThreadProcessId(front, out var pid);
        return InTree((int)pid) ? front : IntPtr.Zero;
    }

    private bool ForegroundIsGame()
    {
        var front = GetForegroundWindow();
        if (front == IntPtr.Zero) return false;
        GetWindowThreadProcessId(front, out var pid);
        return InTree((int)pid);
    }

    /// <summary>The process itself, or one of its children and their children.</summary>
    private bool InTree(int pid)
    {
        if (pid == _rootPid) return true;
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
                if (parent == _rootPid) return true;
                pid = parent;
            }
            return false;
        }
        finally
        {
            CloseHandle(snapshot);
        }
    }

    public void Dispose()
    {
        _stop = true;
        try { _thread?.Join(1500); } catch { }
        _thread = null;
    }

    private const int DxgiWaitTimeout = unchecked((int)0x887A0027);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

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

    /// <summary>One live duplication of the monitor that holds the window, and the things it needs.</summary>
    private sealed class Duplication : IDisposable
    {
        private readonly IntPtr _device;
        private readonly IDXGIOutputDuplication _dup;

        private Duplication(IntPtr device, IDXGIOutputDuplication dup)
        {
            _device = device;
            _dup = dup;
        }

        public int Acquire(uint timeout, IntPtr info, out IntPtr resource) =>
            _dup.AcquireNextFrame(timeout, info, out resource);

        public void Release()
        {
            try { _dup.ReleaseFrame(); } catch { }
        }

        public static Duplication? Open(IntPtr window)
        {
            IntPtr device = IntPtr.Zero;
            IntPtr context = IntPtr.Zero;
            var keep = false;
            try
            {
                if (D3D11CreateDevice(IntPtr.Zero, 1, IntPtr.Zero, 0, IntPtr.Zero, 0, 7,
                        out device, out _, out context) != 0)
                    return null;

                var iid = typeof(IDXGIDevice).GUID;
                if (Marshal.QueryInterface(device, ref iid, out var dxgiPtr) != 0) return null;
                try
                {
                    var dxgi = (IDXGIDevice)Marshal.GetObjectForIUnknown(dxgiPtr);
                    if (dxgi.GetAdapter(out var adapter) != 0 || adapter is null) return null;

                    var monitor = MonitorFromWindow(window, 2);
                    for (uint i = 0; ; i++)
                    {
                        var hr = adapter.EnumOutputs(i, out var output);
                        if (hr != 0 || output is null) break;
                        if (output.GetDesc(out var desc) == 0 && desc.Attached != 0
                            && desc.Monitor == monitor)
                        {
                            var outputPtr = Marshal.GetIUnknownForObject(output);
                            try
                            {
                                var iid1 = typeof(IDXGIOutput1).GUID;
                                if (Marshal.QueryInterface(outputPtr, ref iid1, out var out1Ptr) != 0)
                                    return null;
                                try
                                {
                                    var out1 = (IDXGIOutput1)Marshal.GetObjectForIUnknown(out1Ptr);
                                    if (out1.DuplicateOutput(device, out var dup) == 0 && dup is not null)
                                    {
                                        keep = true;
                                        return new Duplication(device, dup);
                                    }
                                }
                                finally { Marshal.Release(out1Ptr); }
                            }
                            finally
                            {
                                Marshal.Release(outputPtr);
                                Marshal.ReleaseComObject(output);
                            }
                            return null;
                        }
                        Marshal.ReleaseComObject(output);
                    }
                }
                finally { Marshal.Release(dxgiPtr); }
            }
            catch
            {
                return null;
            }
            finally
            {
                if (context != IntPtr.Zero) Marshal.Release(context);
                if (!keep && device != IntPtr.Zero) Marshal.Release(device);
            }
            return null;
        }

        public void Dispose()
        {
            try { Marshal.ReleaseComObject(_dup); } catch { }
            if (_device != IntPtr.Zero) Marshal.Release(_device);
        }
    }

    [DllImport("d3d11.dll")]
    private static extern int D3D11CreateDevice(IntPtr adapter, int driverType, IntPtr software,
        uint flags, IntPtr featureLevels, uint featureLevelsCount, uint sdkVersion,
        out IntPtr device, out int featureLevel, out IntPtr context);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct OutputDesc
    {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string Name;
        public int Left, Top, Right, Bottom;
        public int Attached;
        public int Rotation;
        public IntPtr Monitor;
    }

    [ComImport, Guid("54ec77fa-1377-44e6-8c32-88fd5f44c84c"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDXGIDevice
    {
        void _0(); void _1(); void _2(); void _3();
        int GetAdapter(out IDXGIAdapter adapter);
    }

    [ComImport, Guid("2411e7e1-12ac-4ccf-bd14-9798e8534dc0"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDXGIAdapter
    {
        void _0(); void _1(); void _2(); void _3();
        int EnumOutputs(uint index, out IDXGIOutput output);
    }

    [ComImport, Guid("ae02eedb-c735-4690-8d52-5a8dc20213aa"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDXGIOutput
    {
        void _0(); void _1(); void _2(); void _3();
        int GetDesc(out OutputDesc desc);
    }

    [ComImport, Guid("00cddea8-939b-4b83-a340-a685226666cc"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDXGIOutput1
    {
        void _0(); void _1(); void _2(); void _3(); void _4(); void _5(); void _6(); void _7();
        void _8(); void _9(); void _10(); void _11(); void _12(); void _13(); void _14(); void _15();
        int DuplicateOutput(IntPtr device, out IDXGIOutputDuplication duplication);
    }

    [ComImport, Guid("191cfac3-a341-470d-b26e-a864f428319c"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDXGIOutputDuplication
    {
        void GetDesc(IntPtr desc);
        int AcquireNextFrame(uint timeout, IntPtr frameInfo, out IntPtr resource);
        int ReleaseFrame();
    }
}
