using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Threading;
using ViceLauncher.Model;
using Drawing = System.Drawing;
using Drawing2D = System.Drawing.Imaging;

namespace ViceLauncher.Services;

/// <summary>
/// Collects one play session while it runs: the frame times the port prints, the machine's peaks,
/// and a handful of screenshots, then keeps the report in the local library.
/// </summary>
public sealed class SessionRecorder : IDisposable
{
    private readonly Settings _settings;
    private readonly SessionReport _report;
    private readonly Stopwatch _clock = Stopwatch.StartNew();
    private readonly List<FrameSample> _samples = new();
    private readonly HashSet<string> _notes = new(StringComparer.OrdinalIgnoreCase);
    private readonly object _gate = new();
    private long _currentWorkingSet;

    private DispatcherTimer? _systemTimer;
    private DispatcherTimer? _shotTimer;
    private DispatcherTimer? _titleTimer;
    private SystemMonitor? _monitor;
    private Process? _process;
    private double _cpuTotal;
    private int _cpuSamples;
    private long _peakWorkingSet;
    private double _shotInterval = 12 * 60;
    private double _lastShotAt;

    public SessionRecorder(Settings settings, Effort effort, string build, Rig rig)
    {
        _settings = settings;
        _shotInterval = SessionShots.IntervalSeconds(settings.SessionShotMinutes);
        _report = new SessionReport
        {
            Id = DateTimeOffset.Now.ToString("yyyyMMdd-HHmmss"),
            PortId = effort.Id,
            PortName = effort.Name,
            Build = string.IsNullOrWhiteSpace(build) ? "unknown" : build,
            Gpu = string.Join("/", effort.Gpu),
            Machine = $"{rig.GpuName} · {rig.Cpu} · {rig.RamGb} GB",
            Started = DateTimeOffset.Now
        };
    }

    public SessionReport Report => _report;

    /// <summary>Each frame-rate reading as it arrives, so the console can show it live too.</summary>
    public event Action<double>? FpsSample;

    /// <summary>Every line the port prints, with the moment it arrived.</summary>
    public void Line(string raw)
    {
        var at = _clock.Elapsed.TotalSeconds;
        var sample = SessionParser.Parse(raw, at);
        if (sample is not null)
        {
            lock (_gate) _samples.Add(sample.Value);
            FpsSample?.Invoke(sample.Value.Fps);
            return;
        }
        var note = SessionParser.BuildNote(raw);
        if (note is not null && _notes.Count < 12 && _notes.Add(note))
            _report.BuildNotes.Add(note);
    }

    /// <summary>The port's process, once it is up. Timers need the window's thread, so marshal to it.</summary>
    public void Attach(Process process)
    {
        var dispatcher = System.Windows.Application.Current?.Dispatcher;
        if (dispatcher is not null && !dispatcher.CheckAccess())
        {
            dispatcher.BeginInvoke(new Action(() => Attach(process)));
            return;
        }

        _process = process;
        // The ports that start through their own script send the renderer's output to their log,
        // not to the launcher, but every one of them keeps the frame rate in the game window's
        // title (`75 fps 13.3 ms/frame`). Read it once a second; the printed lines, where a port
        // sends them to us directly, still count too.
        if (_titleTimer is null)
        {
            _titleTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            _titleTimer.Tick += (_, _) => SampleTitle();
            _titleTimer.Start();
        }
        if (_settings.SessionReports && _settings.SessionSystem && _monitor is null)
        {
            _monitor = new SystemMonitor(0);
            _systemTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
            _systemTimer.Tick += (_, _) => SampleSystem();
            _systemTimer.Start();
        }
        if (_settings.SessionReports && _settings.SessionScreenshots && _shotTimer is null)
        {
            // Once a second so the interval the player typed is the interval they get, not the next
            // ten-second beat after it.
            _shotTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            _shotTimer.Tick += (_, _) => MaybeShot();
            _shotTimer.Start();
        }
    }

    private void SampleTitle()
    {
        if (_process is null) return;
        try
        {
            var window = GameWindow.ForegroundInTree(_process.Id);
            if (window == IntPtr.Zero) return;
            var sample = SessionParser.ParseTitle(GameWindow.Title(window), _clock.Elapsed.TotalSeconds);
            if (sample is not null)
            {
                lock (_gate) _samples.Add(sample.Value);
                FpsSample?.Invoke(sample.Value.Fps);
            }
        }
        catch
        {
            // A window that closed between the two calls is not a reason to lose the session.
        }
    }

    private void SampleSystem()
    {
        if (_monitor is null) return;
        try
        {
            var metrics = _monitor.Sample();
            if (metrics.RamTotalGb > 0)
                _report.PeakRamPercent = Math.Max(_report.PeakRamPercent,
                    metrics.RamUsedGb * 100 / metrics.RamTotalGb);
            _report.PeakVramGb = Math.Max(_report.PeakVramGb, metrics.VramUsedGb);
            _cpuTotal += metrics.CpuPercent;
            _cpuSamples++;
            if (_settings.SessionReports)
            {
                _report.SystemSamples.Add(new SystemSample
                {
                    At = Math.Round(_clock.Elapsed.TotalSeconds, 1),
                    Cpu = Math.Round(metrics.CpuPercent, 1),
                    Ram = metrics.RamTotalGb > 0
                        ? Math.Round(metrics.RamUsedGb * 100 / metrics.RamTotalGb, 1)
                        : 0,
                    Vram = Math.Round(metrics.VramUsedGb, 2)
                });
            }
        }
        catch
        {
            // A counter that is unavailable this second is not a reason to lose the session.
        }
        if (_process is not null)
        {
            try
            {
                if (!_process.HasExited)
                {
                    // The wrapper's own working set is a few MB; the game it starts is the rest.
                    var tree = GameWindow.TreeWorkingSet(_process.Id);
                    var current = tree > 0 ? tree : _process.WorkingSet64;
                    lock (_gate)
                    {
                        _currentWorkingSet = current;
                        _peakWorkingSet = Math.Max(_peakWorkingSet, current);
                    }
                }
            }
            catch { }
        }
    }

    /// <summary>Live readings for the console's dashboard, without waiting for Finish.</summary>
    public (double Seconds, List<FrameSample> Samples) LiveFrameData()
    {
        lock (_gate) return (_clock.Elapsed.TotalSeconds, _samples.ToList());
    }

    /// <summary>Current and peak working set of the port's process tree, in bytes.</summary>
    public (long Current, long Peak) LiveWorkingSet()
    {
        lock (_gate) return (_currentWorkingSet, _peakWorkingSet);
    }

    private void MaybeShot()
    {
        var at = _clock.Elapsed.TotalSeconds;
        if (at < _shotInterval || at - _lastShotAt < _shotInterval) return;
        if (_report.Shots.Count >= SessionShots.SessionMax) return;
        if (Capture() is { } name)
        {
            _report.Shots.Add(name);
            _report.ShotSeconds.Add(Math.Round(at, 1));
            _lastShotAt = at;
        }
    }

    private string? Capture()
    {
        if (_process is null) return null;
        // Wrapper ports (CNF, GIMZZY, larp-dilih) start the game as a child, so the foreground
        // window in the tree is the game; MainWindowHandle is only the wrapper's console.
        var window = GameWindow.ForegroundInTree(_process.Id);
        if (window == IntPtr.Zero) window = _process.MainWindowHandle;
        if (window == IntPtr.Zero) return null;
        if (!GetWindowRect(window, out var rect)) return null;
        var width = rect.Right - rect.Left;
        var height = rect.Bottom - rect.Top;
        if (width < 200 || height < 120) return null;

        try
        {
            using var full = new Drawing.Bitmap(width, height);
            using (var graphics = Drawing.Graphics.FromImage(full))
            {
                var hdc = graphics.GetHdc();
                try { PrintWindow(window, hdc, 2); }
                finally { graphics.ReleaseHdc(hdc); }
            }

            // Keep a share-sized copy: 960 px wide is enough to see the frame and stays small.
            var scale = Math.Min(1.0, 960.0 / width);
            var small = scale < 1
                ? new Drawing.Bitmap(full, (int)(width * scale), (int)(height * scale))
                : full;
            var name = $"{_report.Id}-{_report.Shots.Count + 1}.png";
            var folder = Path.Combine(PathService.LocalRoot, "sessions", _report.PortId);
            Directory.CreateDirectory(folder);
            small.Save(Path.Combine(folder, name), Drawing2D.ImageFormat.Png);
            if (!ReferenceEquals(small, full)) small.Dispose();
            return name;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Closes the session, works out the numbers and writes the report.</summary>
    public SessionReport Finish(int exitCode)
    {
        _clock.Stop();
        _systemTimer?.Stop();
        _shotTimer?.Stop();
        _titleTimer?.Stop();
        _systemTimer = null;
        _shotTimer = null;
        _titleTimer = null;
        _monitor?.Dispose();
        _monitor = null;

        _report.Seconds = Math.Max(0, _clock.Elapsed.TotalSeconds);
        _report.ExitCode = exitCode;
        if (_process is not null)
        {
            try
            {
                _report.PeakWorkingSet = Math.Max(_peakWorkingSet, _process.PeakWorkingSet64);
                _report.PeakPaged = _process.PeakPagedMemorySize64;
            }
            catch
            {
                _report.PeakWorkingSet = _peakWorkingSet;
            }
        }
        else
        {
            _report.PeakWorkingSet = _peakWorkingSet;
        }
        if (_cpuSamples > 0) _report.AvgCpuPercent = Math.Round(_cpuTotal / _cpuSamples, 1);

        // The readings come from the port's own renderer, printed to the launcher or shown in its
        // window title (the wrapper scripts send the renderer's output to their log instead).
        List<FrameSample> samples;
        lock (_gate) samples = _samples.ToList();
        _report.FrameSource = samples.Count > 0 ? "build" : "";

        var stats = SessionStats.Compute(samples, _report.Seconds);
        _report.MeasuredSeconds = stats.MeasuredSeconds;
        _report.WholeSession = stats.WholeSession;
        _report.AvgFps = Math.Round(stats.AvgFps, 1);
        _report.MedianFps = Math.Round(stats.MedianFps, 1);
        _report.Low5Fps = Math.Round(stats.Low5Fps, 1);
        _report.Low1Fps = Math.Round(stats.Low1Fps, 1);
        _report.Frames = stats.Frames;
        _report.Bands = stats.Bands;

        // Keep the graph readable and the file small: at most 600 readings, spread evenly.
        var step = Math.Max(1, samples.Count / 600);
        _report.Samples = samples.Where((_, i) => i % step == 0).ToList();
        var systemStep = Math.Max(1, _report.SystemSamples.Count / 600);
        if (systemStep > 1)
            _report.SystemSamples = _report.SystemSamples.Where((_, i) => i % systemStep == 0).ToList();

        // A launch that failed in three seconds is not a session; keep the library meaningful.
        if (_settings.SessionReports && (_report.Seconds >= 20 || _report.Samples.Count > 0))
            SessionStore.Save(_settings, _report);
        return _report;
    }

    public void Dispose()
    {
        _titleTimer?.Stop();
        _titleTimer = null;
        _systemTimer?.Stop();
        _shotTimer?.Stop();
        _monitor?.Dispose();
        _monitor = null;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left, Top, Right, Bottom;
    }

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(IntPtr window, out Rect rect);

    [DllImport("user32.dll")]
    private static extern bool PrintWindow(IntPtr window, IntPtr hdc, uint flags);
}
