using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace ViceLauncher.Services;

/// <summary>Pause a child process without killing it, to stop work under memory pressure.</summary>
public static class ProcessSuspender
{
    [DllImport("ntdll.dll")]
    private static extern int NtSuspendProcess(IntPtr handle);

    [DllImport("ntdll.dll")]
    private static extern int NtResumeProcess(IntPtr handle);

    public static bool Suspend(Process process)
    {
        try { return NtSuspendProcess(process.Handle) == 0; }
        catch { return false; }
    }

    public static bool Resume(Process process)
    {
        try { return NtResumeProcess(process.Handle) == 0; }
        catch { return false; }
    }
}
