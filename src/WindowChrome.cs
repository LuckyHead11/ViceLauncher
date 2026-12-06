using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace ViceLauncher;

/// <summary>Dark title bar for every window, matching the app theme.</summary>
internal static class WindowChrome
{
    public static void Apply(Window window)
    {
        var handle = new WindowInteropHelper(window).Handle;
        if (handle == IntPtr.Zero) return;

        var dark = App.DarkTheme ? 1 : 0;
        DwmSetWindowAttribute(handle, 20, ref dark, sizeof(int));
        DwmSetWindowAttribute(handle, 19, ref dark, sizeof(int));

        var caption = App.DarkTheme ? 0x00161311 : 0x00F5F7F7;
        DwmSetWindowAttribute(handle, 35, ref caption, sizeof(int));

        var border = App.DarkTheme ? 0x00362F2A : 0x00DDE2E2;
        DwmSetWindowAttribute(handle, 34, ref border, sizeof(int));

        var text = App.DarkTheme ? 0x00EAE8E6 : 0x001A1614;
        DwmSetWindowAttribute(handle, 36, ref text, sizeof(int));
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);
}
