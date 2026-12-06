using System;
using System.IO;
using System.Linq;
using System.Text;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// One debug log per launch, newest five kept, written from the UI, the build output and any
/// background thread. Everything here is diagnostic: it must never throw into the app.
/// </summary>
public static class DebugLog
{
    private const int Keep = 5;
    private static readonly object Gate = new();
    private static StreamWriter? _writer;

    public static string Folder => Path.Combine(PathService.LocalRoot, "logs");

    public static void Start(Settings settings, string[] args)
    {
        lock (Gate)
        {
            if (_writer is not null) return;

            try
            {
                Directory.CreateDirectory(Folder);

                // Keep the newest four old files so this launch makes five.
                foreach (var old in Directory.GetFiles(Folder, "debug-*.log")
                             .Select(f => new FileInfo(f))
                             .OrderByDescending(f => f.LastWriteTimeUtc)
                             .Skip(Keep - 1))
                {
                    try { old.Delete(); } catch { }
                }

                var path = Path.Combine(Folder, "debug-" + DateTime.Now.ToString("yyyyMMdd-HHmmss") + ".log");
                _writer = new StreamWriter(
                    new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.ReadWrite),
                    new UTF8Encoding(false)) { AutoFlush = true };
            }
            catch
            {
                return;
            }
        }

        Write("app", "ViceLauncher " + (typeof(DebugLog).Assembly.GetName().Version?.ToString(3) ?? "?") + " starting");
        Write("app", "exe: " + Environment.ProcessPath);
        Write("app", "os: " + Environment.OSVersion + " · " + (Environment.Is64BitProcess ? "64-bit" : "32-bit")
                     + " · " + Environment.ProcessorCount + " cores");
        Write("app", "args: " + string.Join(" ", args));
        Write("app", "data: " + PathService.LocalRoot);
        Write("app", "game: " + (string.IsNullOrWhiteSpace(settings.GameFolder) ? "not set" : settings.GameFolder));
        Write("app", "ports: " + PathService.Workspace(settings));
        Write("app", "settings: theme=" + settings.Theme
                     + " interval=" + settings.CheckIntervalMinutes
                     + " onStart=" + settings.CheckOnStart
                     + " autoPorts=" + settings.AutoUpdatePorts
                     + " autoApp=" + settings.AutoUpdateApp
                     + " console=" + settings.ShowConsole
                     + " minimise=" + settings.MinimiseOnLaunch);
    }

    public static void Write(string source, string? line)
    {
        if (string.IsNullOrEmpty(line)) return;

        lock (Gate)
        {
            if (_writer is null) return;
            try
            {
                // Crash text carries newlines; every line keeps its own timestamp and source.
                foreach (var part in line.Replace("\r", "").Split('\n'))
                    _writer.WriteLine(DateTime.Now.ToString("HH:mm:ss.fff") + " [" + source + "] " + part);
            }
            catch { }
        }
    }

    public static void Stop()
    {
        lock (Gate)
        {
            try { _writer?.Dispose(); } catch { }
            _writer = null;
        }
    }
}
