using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

namespace ViceLauncher.Services;

/// <summary>A tray icon whose balloons are the desktop notification: no extra dependency, no toast package.</summary>
public sealed class Notifier : IDisposable
{
    private readonly NotifyIcon _icon;

    public Notifier(Action? open = null, Action? check = null, Action? update = null, Action? exit = null)
    {
        _icon = new NotifyIcon
        {
            Text = "ViceLauncher",
            Visible = true,
            Icon = LoadIcon()
        };

        if (open is null && check is null && exit is null) return;

        var menu = new ContextMenuStrip();
        if (open is not null) menu.Items.Add("Open ViceLauncher", null, (_, _) => open());
        if (check is not null) menu.Items.Add("Check for updates", null, (_, _) => check());
        if (update is not null) menu.Items.Add("Update all ports", null, (_, _) => update());
        menu.Items.Add(new ToolStripSeparator());
        if (exit is not null) menu.Items.Add("Exit", null, (_, _) => exit());
        _icon.ContextMenuStrip = menu;
        if (open is not null) _icon.DoubleClick += (_, _) => open();
    }

    public void Notify(string title, string body)
    {
        try
        {
            _icon.ShowBalloonTip(6000, title, body, ToolTipIcon.None);
        }
        catch
        {
            // a notification is not worth crashing a scan for
        }
    }

    private static Icon LoadIcon()
    {
        try
        {
            var path = Path.Combine(AppContext.BaseDirectory, "app.ico");
            if (File.Exists(path)) return new Icon(path);
        }
        catch { }
        try
        {
            var exe = Environment.ProcessPath;
            if (!string.IsNullOrEmpty(exe)) return Icon.ExtractAssociatedIcon(exe) ?? SystemIcons.Application;
        }
        catch { }
        return SystemIcons.Application;
    }

    public void Dispose()
    {
        _icon.Visible = false;
        _icon.Dispose();
    }
}
