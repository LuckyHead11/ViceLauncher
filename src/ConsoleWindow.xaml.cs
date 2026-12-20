using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using ViceLauncher.Controls;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>
/// A detached session console: the running port's output on the left and a live performance
/// dashboard on the right (frame rate, frame-time bands, CPU, GPU, memory and session details).
/// </summary>
public partial class ConsoleWindow : Window
{
    private static readonly Regex Ansi = new(@"\x1B\[[0-9;?]*[A-Za-z]", RegexOptions.Compiled);
    private static readonly Regex ErrorLine = new(@"\b(error|failed|fatal|exception|panic)\b",
        RegexOptions.IgnoreCase | RegexOptions.Compiled);
    private static readonly Regex WarnLine = new(@"\bwarn(ing)?\b",
        RegexOptions.IgnoreCase | RegexOptions.Compiled);

    private sealed class SystemCard
    {
        public ChartSurface Chart = null!;
        public TextBlock Value = null!;
        public TextBlock Detail = null!;
    }

    private readonly Action _stop;
    private readonly SessionRecorder? _recorder;
    private readonly SystemMonitor _monitor;
    private readonly DispatcherTimer _metricsTimer;
    private readonly DispatcherTimer _flushTimer;
    private readonly StringBuilder _pending = new();
    private readonly DateTime _started = DateTime.UtcNow;
    private readonly DateTime _startedWall = DateTime.Now;
    private readonly List<FrameSample> _fallbackSamples = new();
    private readonly string _build;
    private readonly string _rigText;

    private double _ramTotalGb;
    private double _vramTotalGb;

    private ChartSurface _fpsChart = null!;
    private TextBlock _fpsMaxText = null!, _fpsValue = null!, _frameMsText = null!, _fpsMetaText = null!;
    private TextBlock _fpsAvg = null!, _fpsMedian = null!, _fpsLow1 = null!, _fpsLow5 = null!;
    private Border _bandBox = null!;
    private Grid _bandGrid = null!;
    private WrapPanel _bandLegend = null!;
    private TextBlock _bandEmpty = null!;
    private string _bandsSignature = "";
    private IReadOnlyList<SessionBand> _lastBands = Array.Empty<SessionBand>();
    private SystemCard _cpuCard = null!, _gpuCard = null!, _ramCard = null!, _vramCard = null!;
    private TextBlock _sessionStartedText = null!, _sessionBuildText = null!, _sessionRigText = null!;
    private TextBlock _memoryValue = null!;

    private double _cpuSum, _cpuPeak, _gpuSum, _gpuPeak;
    private double _ramPctSum, _ramPctPeak, _ramUsedPeak;
    private double _vramPctSum, _vramPctPeak, _vramUsedPeak;
    private int _cpuN, _gpuN, _ramN, _vramN;
    private double _lastFps;
    private int _lineCount, _warnCount, _errorCount;

    private bool _finished;
    private bool _prompting;
    private DateTime? _ended;
    private bool _graphsVisible = true;
    private double _sidebarWidth = 452;

    /// <summary>True while the game runs: Back/View must not close the console. Stop is the way out.</summary>
    public bool PadCloseGuard => !_finished;

    public ConsoleWindow(string portName, double vramTotalGb, double ramTotalGb, Action stop,
                         SessionRecorder? recorder = null, string gpuName = "", string cpuName = "",
                         string build = "")
    {
        InitializeComponent();
        // Start inside the work area, but leave the window free to be resized or maximised after.
        var area = SystemParameters.WorkArea;
        if (Width > area.Width - 40) Width = Math.Max(MinWidth, area.Width - 40);
        if (Height > area.Height - 40) Height = Math.Max(MinHeight, area.Height - 40);
        // The console is a spectator: it must not take the keyboard focus from the game, which is
        // what made a pad's input land in the console instead of the title.
        ShowActivated = false;
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        _stop = stop;
        _recorder = recorder;
        _ramTotalGb = ramTotalGb;
        _vramTotalGb = vramTotalGb;
        _build = (build ?? "").Trim();
        _rigText = string.Join("  ·  ", new[] { gpuName, cpuName }
            .Where(part => !string.IsNullOrWhiteSpace(part)).Select(part => part.Trim()));

        PortNameText.Text = portName;
        Title = portName + " · console";
        BuildText.Text = _build.Length > 0 ? "build " + _build : "";
        BuildText.Visibility = _build.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        RigText.Text = _rigText;
        RigText.Visibility = _rigText.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        SetHeaderStatus("LIVE", "SuccessBrush", "Starting…");

        BuildDashboard();
        _sessionStartedText.Text = _startedWall.ToString("HH:mm:ss");
        _sessionBuildText.Text = _build.Length > 0 ? _build : "—";
        _sessionRigText.Text = _rigText.Length > 0 ? _rigText : "—";
        UpdateOutputStats();
        UpdateElapsed();

        if (_recorder is not null) _recorder.FpsSample += OnFps;

        _monitor = new SystemMonitor(vramTotalGb);
        _monitor.Sample(); // baseline for the CPU delta and GPU counters
        _metricsTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _metricsTimer.Tick += (_, _) => Tick();
        _metricsTimer.Start();

        _flushTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(120) };
        _flushTimer.Tick += (_, _) => Flush();
        _flushTimer.Start();

        Loaded += (_, _) => { SetHeaderStatus("LIVE", "SuccessBrush", "Running."); UpdateElapsed(); };
        Closed += (_, _) =>
        {
            _metricsTimer.Stop();
            _flushTimer.Stop();
            _monitor.Dispose();
            if (_recorder is not null) _recorder.FpsSample -= OnFps;
        };
    }

    public void Append(string line)
    {
        var clean = Ansi.Replace(line, "").TrimEnd();
        DebugLog.Write("console", clean);
        _lineCount++;
        if (ErrorLine.IsMatch(clean)) _errorCount++;
        else if (WarnLine.IsMatch(clean)) _warnCount++;
        _pending.Append(clean).Append('\n');
        if (_pending.Length > 200_000) Flush();
    }

    public void MarkFinished(int exitCode)
    {
        _finished = true;
        _ended = DateTime.UtcNow;
        _metricsTimer.Stop();
        StopButton.IsEnabled = false;
        if (exitCode == 0) SetHeaderStatus("FINISHED", "MutedBrush", "Process exited.");
        else SetHeaderStatus("EXITED", "DangerBrush", $"Process exited with code {exitCode}.");
        Flush();
        UpdateFpsStats();
        UpdateMemory();
        UpdateElapsed();
    }

    public void MarkStopped()
    {
        _finished = true;
        _ended = DateTime.UtcNow;
        _metricsTimer.Stop();
        StopButton.IsEnabled = false;
        SetHeaderStatus("STOPPED", "WarnBrush", "Stopped.");
        Flush();
        UpdateFpsStats();
        UpdateMemory();
        UpdateElapsed();
    }

    public void CloseWithoutPrompt()
    {
        _finished = true;
        Close();
    }

    /// <summary>Last lines of console output, optionally filtered, for MCP tools.</summary>
    public string TailText(int lines, string contains = "")
    {
        var rows = (ConsoleBox.Text ?? "").Split('\n');
        var needle = (contains ?? "").Trim();
        if (needle.Length > 0)
            rows = rows.Where(r => r.Contains(needle, StringComparison.OrdinalIgnoreCase)).ToArray();
        return string.Join("\n", rows.Skip(Math.Max(0, rows.Length - Math.Max(1, lines))));
    }

    /// <summary>Structured live stats for the get_console_stats MCP tool.</summary>
    public Dictionary<string, object?> Snapshot()
    {
        UpdateFpsStats();
        return new Dictionary<string, object?>
        {
            ["port"] = PortNameText.Text,
            ["status"] = StatusBadge.Text,
            ["elapsed"] = ElapsedText.Text,
            ["finished"] = _finished,
            ["fps"] = _fpsValue.Text,
            ["frame_ms"] = _frameMsText.Text,
            ["avg_fps"] = _fpsAvg.Text,
            ["median_fps"] = _fpsMedian.Text,
            ["low_1pct_fps"] = _fpsLow1.Text,
            ["low_5pct_fps"] = _fpsLow5.Text,
            ["fps_meta"] = _fpsMetaText.Text,
            ["bands"] = _lastBands.Select(b => new Dictionary<string, object?>
            {
                ["label"] = b.Label, ["percent"] = b.Percent
            }).ToList(),
            ["cpu"] = _cpuCard.Value.Text,
            ["cpu_detail"] = _cpuCard.Detail.Text,
            ["gpu"] = _gpuCard.Value.Text,
            ["gpu_detail"] = _gpuCard.Detail.Text,
            ["memory"] = _ramCard.Value.Text,
            ["memory_detail"] = _ramCard.Detail.Text,
            ["vram"] = _vramCard.Value.Text,
            ["vram_detail"] = _vramCard.Detail.Text,
            ["game_memory"] = _memoryValue.Text,
            ["output_lines"] = _lineCount,
            ["output_warnings"] = _warnCount,
            ["output_errors"] = _errorCount
        };
    }

    private void SetHeaderStatus(string badge, string colorKey, string footer)
    {
        StatusBadge.Text = badge;
        StatusDot.Fill = Brush(colorKey);
        StatusText.Text = footer;
    }

    private void Flush()
    {
        if (_pending.Length == 0) return;

        var text = _pending.ToString();
        _pending.Clear();

        // A long game session produces megabytes of output; keeping all of it makes every append
        // re-lay-out the whole document.
        if (ConsoleBox.Text.Length > 60_000)
            ConsoleBox.Text = ConsoleBox.Text[^40_000..];

        ConsoleBox.AppendText(text);
        if (WindowState != WindowState.Minimized) ConsoleBox.ScrollToEnd();
        UpdateOutputStats();
    }

    // ------------------------------------------------------------------------------ dashboard

    private void BuildDashboard()
    {
        var root = new StackPanel { Margin = new Thickness(20, 16, 20, 22) };

        // ---- frame-rate hero card ----
        var fpsCard = MakeCard();
        var fpsBody = new StackPanel();
        var fpsHead = new Grid();
        fpsHead.Children.Add(new TextBlock
        {
            Text = "FRAME RATE", FontSize = 11, FontWeight = FontWeights.SemiBold,
            Foreground = Brush("MutedBrush")
        });
        fpsHead.Children.Add(new TextBlock
        {
            Text = "LIVE", FontSize = 11, FontWeight = FontWeights.SemiBold,
            Foreground = Brush("MutedBrush"), HorizontalAlignment = HorizontalAlignment.Right
        });
        fpsBody.Children.Add(fpsHead);

        var big = new Grid { Margin = new Thickness(0, 3, 0, 0) };
        big.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        big.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        big.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _fpsValue = new TextBlock
        {
            Text = "—", FontSize = 42, FontWeight = FontWeights.SemiBold,
            Foreground = Brush("AccentBrush"),
            FontFamily = new FontFamily("Cascadia Mono, Consolas"),
            VerticalAlignment = VerticalAlignment.Bottom
        };
        big.Children.Add(_fpsValue);
        var unit = new TextBlock
        {
            Text = "fps", Style = (Style)FindResource("Meta"), FontSize = 12,
            Margin = new Thickness(6, 0, 0, 9), VerticalAlignment = VerticalAlignment.Bottom
        };
        Grid.SetColumn(unit, 1);
        big.Children.Add(unit);
        _frameMsText = new TextBlock
        {
            Text = "— ms / frame", Style = (Style)FindResource("Mono"), FontSize = 11,
            Foreground = Brush("MutedBrush"), HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, 0, 8)
        };
        Grid.SetColumn(_frameMsText, 2);
        big.Children.Add(_frameMsText);
        fpsBody.Children.Add(big);

        _fpsChart = new ChartSurface
        {
            Height = 108,
            Max = 60,
            Capacity = 120,
            Stroke = ((SolidColorBrush)FindResource("AccentBrush")).Color,
            Grid = ((SolidColorBrush)FindResource("LineBrush")).Color
        };
        AddPlot(fpsBody, _fpsChart, "0", out _fpsMaxText);
        _fpsMaxText.Text = "60";

        var fpsStats = new Grid { Margin = new Thickness(0, 12, 0, 0) };
        _fpsAvg = AddStatCell(fpsStats, 0, "AVG FPS");
        _fpsMedian = AddStatCell(fpsStats, 1, "MEDIAN");
        _fpsLow1 = AddStatCell(fpsStats, 2, "1% LOW");
        _fpsLow5 = AddStatCell(fpsStats, 3, "5% LOW");
        fpsBody.Children.Add(fpsStats);

        _fpsMetaText = new TextBlock
        {
            Text = "Waiting for the port's frame-rate line.",
            Style = (Style)FindResource("Meta"), FontSize = 11, Margin = new Thickness(0, 8, 0, 0)
        };
        fpsBody.Children.Add(_fpsMetaText);

        fpsBody.Children.Add(new TextBlock
        {
            Text = "TIME IN BANDS", FontSize = 11, FontWeight = FontWeights.SemiBold,
            Foreground = Brush("MutedBrush"), Margin = new Thickness(0, 14, 0, 0)
        });
        _bandEmpty = new TextBlock
        {
            Text = "Frame-rate readings will fill this in.",
            Style = (Style)FindResource("Meta"), FontSize = 11, Margin = new Thickness(0, 5, 0, 0)
        };
        fpsBody.Children.Add(_bandEmpty);
        _bandBox = new Border
        {
            Background = Brush("Panel2Brush"),
            CornerRadius = new CornerRadius(4),
            Height = 10,
            Margin = new Thickness(0, 6, 0, 0),
            ClipToBounds = true,
            Visibility = Visibility.Collapsed
        };
        _bandGrid = new Grid();
        _bandBox.Child = _bandGrid;
        fpsBody.Children.Add(_bandBox);
        _bandLegend = new WrapPanel { Margin = new Thickness(0, 7, 0, 0), Visibility = Visibility.Collapsed };
        fpsBody.Children.Add(_bandLegend);

        fpsCard.Child = fpsBody;
        root.Children.Add(fpsCard);

        // ---- live system cards, two by two ----
        var sysGrid = new Grid();
        sysGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        sysGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        sysGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        sysGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _cpuCard = AddSystemCard(sysGrid, 0, 0, "CPU", "Chart1");
        _gpuCard = AddSystemCard(sysGrid, 0, 1, "GPU", "Chart3");
        _ramCard = AddSystemCard(sysGrid, 1, 0, "MEMORY", "Chart2");
        _vramCard = AddSystemCard(sysGrid, 1, 1, "GPU MEMORY", "Chart4");
        root.Children.Add(sysGrid);

        // ---- session facts ----
        var session = MakeCard();
        session.Margin = new Thickness(0);
        var sessionBody = new StackPanel();
        sessionBody.Children.Add(new TextBlock
        {
            Text = "SESSION", FontSize = 11, FontWeight = FontWeights.SemiBold,
            Foreground = Brush("MutedBrush")
        });
        _sessionStartedText = AddInfoRow(sessionBody, "Started");
        _sessionBuildText = AddInfoRow(sessionBody, "Build");
        _sessionRigText = AddInfoRow(sessionBody, "Hardware");
        _memoryValue = AddInfoRow(sessionBody, "Game memory");
        session.Child = sessionBody;
        root.Children.Add(session);

        GraphsHost.Content = root;
    }

    private Border MakeCard()
    {
        return new Border
        {
            Background = Brush("PanelBrush"),
            BorderBrush = Brush("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(16, 14, 16, 14),
            Margin = new Thickness(0, 0, 0, 12)
        };
    }

    private void AddPlot(Panel parent, ChartSurface chart, string bottomLabel, out TextBlock maxLabel)
    {
        var grid = new Grid { Margin = new Thickness(0, 9, 0, 0) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var scale = new Grid { Width = 34, Margin = new Thickness(0, 0, 6, 0) };
        scale.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        scale.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        maxLabel = new TextBlock
        {
            Text = "", FontSize = 11, Foreground = Brush("MutedBrush"),
            HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top
        };
        var bottom = new TextBlock
        {
            Text = bottomLabel, FontSize = 11, Foreground = Brush("MutedBrush"),
            HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom
        };
        Grid.SetRow(bottom, 1);
        scale.Children.Add(maxLabel);
        scale.Children.Add(bottom);
        grid.Children.Add(scale);
        Grid.SetColumn(chart, 1);
        grid.Children.Add(chart);
        parent.Children.Add(grid);
    }

    private TextBlock AddStatCell(Grid grid, int column, string caption)
    {
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var cell = new StackPanel();
        cell.Children.Add(new TextBlock
        {
            Text = caption, FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = Brush("MutedBrush")
        });
        var value = new TextBlock
        {
            Text = "—", Style = (Style)FindResource("Mono"), FontSize = 13.5, Margin = new Thickness(0, 2, 0, 0)
        };
        cell.Children.Add(value);
        Grid.SetColumn(cell, column);
        grid.Children.Add(cell);
        return value;
    }

    private SystemCard AddSystemCard(Grid host, int row, int column, string title, string colorKey)
    {
        var card = MakeCard();
        card.Padding = new Thickness(14, 12, 14, 12);
        card.Margin = new Thickness(column == 0 ? 0 : 5, 0, column == 0 ? 5 : 0, 10);
        var body = new StackPanel();
        body.Children.Add(new TextBlock
        {
            Text = title, FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = Brush("MutedBrush")
        });
        var value = new TextBlock
        {
            Text = "—", Style = (Style)FindResource("Mono"), FontSize = 13.5, Margin = new Thickness(0, 2, 0, 0)
        };
        body.Children.Add(value);

        var chart = new ChartSurface
        {
            Height = 48,
            Max = 100,
            Capacity = 120,
            Stroke = ((SolidColorBrush)FindResource(colorKey)).Color,
            Grid = ((SolidColorBrush)FindResource("LineBrush")).Color
        };
        AddPlot(body, chart, "0", out var maxLabel);
        maxLabel.Text = "100%";

        var detail = new TextBlock
        {
            Text = "avg —  ·  peak —", Style = (Style)FindResource("Meta"), FontSize = 11,
            Foreground = Brush("MutedBrush"), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 6, 0, 0)
        };
        body.Children.Add(detail);
        card.Child = body;
        Grid.SetRow(card, row);
        Grid.SetColumn(card, column);
        host.Children.Add(card);
        return new SystemCard { Chart = chart, Value = value, Detail = detail };
    }

    private TextBlock AddInfoRow(Panel panel, string label)
    {
        var row = new Grid { Margin = new Thickness(0, 6, 0, 0) };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(88) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.Children.Add(new TextBlock
        {
            Text = label, Style = (Style)FindResource("Meta"), FontSize = 11, Foreground = Brush("MutedBrush")
        });
        var value = new TextBlock
        {
            Text = "—", Style = (Style)FindResource("Mono"), FontSize = 11, TextWrapping = TextWrapping.Wrap
        };
        Grid.SetColumn(value, 1);
        row.Children.Add(value);
        panel.Children.Add(row);
        return value;
    }

    // ------------------------------------------------------------------------------ frame rate

    /// <summary>A live frame rate from the recorder: the port's lines or its window title.</summary>
    private void OnFps(double fps)
    {
        if (!Dispatcher.CheckAccess())
        {
            Dispatcher.BeginInvoke(new Action<double>(OnFps), fps);
            return;
        }
        if (!double.IsFinite(fps) || fps <= 0 || fps > SessionParser.MaxTrackedFps) return;
        _lastFps = fps;
        _fallbackSamples.Add(new FrameSample(Math.Max(0, (DateTime.UtcNow - _started).TotalSeconds), fps, null, null, 0));
        // Let the scale grow with the build: 30, 60, 120 and above all use their own ceiling.
        var ceiling = Math.Max(60, Math.Ceiling(fps * 1.2 / 30) * 30);
        if (ceiling > _fpsChart.Max)
        {
            _fpsChart.Max = ceiling;
            _fpsMaxText.Text = ceiling.ToString("0");
        }
        _fpsChart.Add(fps);
        _fpsValue.Text = $"{fps:0}";
        _frameMsText.Text = $"{1000.0 / fps:0.0} ms / frame";
    }

    private void UpdateFpsStats()
    {
        List<FrameSample> samples = _fallbackSamples;
        var seconds = ((_ended ?? DateTime.UtcNow) - _started).TotalSeconds;
        if (_recorder is not null)
        {
            var live = _recorder.LiveFrameData();
            if (live.Samples.Count > 0)
            {
                samples = live.Samples;
                seconds = live.Seconds;
            }
        }

        SessionStatsResult? stats = samples.Count > 0 ? SessionStats.Compute(samples, seconds, 0) : null;
        if (stats is null || stats.AvgFps <= 0)
        {
            _fpsAvg.Text = _fpsMedian.Text = _fpsLow1.Text = _fpsLow5.Text = "—";
            _fpsMetaText.Text = "Waiting for the port's frame-rate line.";
            UpdateBands(null);
            return;
        }

        _fpsAvg.Text = $"{stats.AvgFps:0.#}";
        _fpsMedian.Text = $"{stats.MedianFps:0.#}";
        _fpsLow1.Text = $"{stats.Low1Fps:0.#}";
        _fpsLow5.Text = $"{stats.Low5Fps:0.#}";
        _fpsMetaText.Text = $"{stats.Frames:N0} frames  ·  {SessionFormat.Duration(stats.MeasuredSeconds)} measured";
        UpdateBands(stats.Bands);
    }

    private void UpdateBands(IReadOnlyList<SessionBand>? bands)
    {
        _lastBands = bands ?? Array.Empty<SessionBand>();
        if (bands is null || bands.Count == 0 || bands.All(b => b.Percent <= 0))
        {
            _bandEmpty.Visibility = Visibility.Visible;
            _bandBox.Visibility = Visibility.Collapsed;
            _bandLegend.Visibility = Visibility.Collapsed;
            _bandsSignature = "";
            return;
        }
        var signature = string.Join("|", bands.Select(b => b.Percent));
        if (signature == _bandsSignature) return;
        _bandsSignature = signature;

        _bandEmpty.Visibility = Visibility.Collapsed;
        _bandBox.Visibility = Visibility.Visible;
        _bandLegend.Visibility = Visibility.Visible;
        _bandGrid.Children.Clear();
        _bandGrid.ColumnDefinitions.Clear();
        _bandLegend.Children.Clear();

        var colors = new[] { "DangerBrush", "DangerBrush", "WarnBrush", "WarnBrush", "Chart2", "AccentBrush", "SuccessBrush" };
        for (var i = 0; i < bands.Count; i++)
        {
            var band = bands[i];
            if (band.Percent <= 0) continue;
            _bandGrid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = new GridLength(Math.Max(band.Percent, 0.5), GridUnitType.Star)
            });
            var colorKey = colors[Math.Min(i, colors.Length - 1)];
            var segment = new Border { Background = Brush(colorKey), Margin = new Thickness(0, 0, 1, 0) };
            Grid.SetColumn(segment, _bandGrid.ColumnDefinitions.Count - 1);
            _bandGrid.Children.Add(segment);

            var legend = new StackPanel
            {
                Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 10, 4),
                VerticalAlignment = VerticalAlignment.Center
            };
            legend.Children.Add(new Border
            {
                Width = 8, Height = 8, CornerRadius = new CornerRadius(2), Background = Brush(colorKey),
                VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 5, 0)
            });
            legend.Children.Add(new TextBlock
            {
                Text = band.Label, Style = (Style)FindResource("Meta"), FontSize = 11,
                VerticalAlignment = VerticalAlignment.Center
            });
            legend.Children.Add(new TextBlock
            {
                Text = $" {band.Percent:0}%", Style = (Style)FindResource("Mono"), FontSize = 11,
                Foreground = Brush("MutedBrush"), VerticalAlignment = VerticalAlignment.Center
            });
            _bandLegend.Children.Add(legend);
        }
    }

    // ------------------------------------------------------------------------------- system

    private void Tick()
    {
        if (WindowState == WindowState.Minimized) return;

        var m = _monitor.Sample();
        var ramTotal = m.RamTotalGb > 0 ? m.RamTotalGb : _ramTotalGb;
        if (m.RamTotalGb > 0) _ramTotalGb = m.RamTotalGb;
        var vramTotal = m.VramTotalGb > 0 ? m.VramTotalGb : _vramTotalGb;

        _cpuSum += m.CpuPercent;
        _cpuN++;
        _cpuPeak = Math.Max(_cpuPeak, m.CpuPercent);
        _cpuCard.Value.Text = $"{m.CpuPercent:0}%";
        _cpuCard.Detail.Text = $"avg {_cpuSum / _cpuN:0}%  ·  peak {_cpuPeak:0}%";
        _cpuCard.Chart.Add(m.CpuPercent);

        _gpuSum += m.GpuPercent;
        _gpuN++;
        _gpuPeak = Math.Max(_gpuPeak, m.GpuPercent);
        _gpuCard.Value.Text = $"{m.GpuPercent:0}%";
        _gpuCard.Detail.Text = $"avg {_gpuSum / _gpuN:0}%  ·  peak {_gpuPeak:0}%";
        _gpuCard.Chart.Add(m.GpuPercent);

        var ramPct = ramTotal > 0 ? m.RamUsedGb * 100 / ramTotal : 0;
        _ramPctSum += ramPct;
        _ramN++;
        _ramPctPeak = Math.Max(_ramPctPeak, ramPct);
        _ramUsedPeak = Math.Max(_ramUsedPeak, m.RamUsedGb);
        _ramCard.Value.Text = ramTotal > 0
            ? $"{m.RamUsedGb:0.0} / {ramTotal:0.#} GB · {ramPct:0}%"
            : $"{m.RamUsedGb:0.0} GB";
        _ramCard.Detail.Text = $"avg {_ramPctSum / _ramN:0}%  ·  peak {_ramPctPeak:0}% ({_ramUsedPeak:0.0} GB)";
        _ramCard.Chart.Add(ramPct);

        var vramPct = vramTotal > 0 ? m.VramUsedGb * 100 / vramTotal : 0;
        _vramPctSum += vramPct;
        _vramN++;
        _vramPctPeak = Math.Max(_vramPctPeak, vramPct);
        _vramUsedPeak = Math.Max(_vramUsedPeak, m.VramUsedGb);
        _vramCard.Value.Text = vramTotal > 0
            ? $"{m.VramUsedGb:0.0} / {vramTotal:0.#} GB · {vramPct:0}%"
            : $"{m.VramUsedGb:0.0} GB";
        _vramCard.Detail.Text = $"avg {_vramPctSum / _vramN:0}%  ·  peak {_vramPctPeak:0}% ({_vramUsedPeak:0.0} GB)";
        _vramCard.Chart.Add(vramPct);

        UpdateFpsStats();
        UpdateMemory();
        UpdateElapsed();
        UpdateOutputStats();
    }

    private void UpdateMemory()
    {
        if (_recorder is null)
        {
            _memoryValue.Text = "—";
            return;
        }
        var (current, peak) = _recorder.LiveWorkingSet();
        _memoryValue.Text = peak > 0
            ? $"{Bytes(current)} current  ·  {Bytes(peak)} peak"
            : "—";
    }

    private static string Bytes(long bytes) => bytes <= 0
        ? "—"
        : bytes >= 1L << 30 ? $"{bytes / (double)(1L << 30):0.0} GB" : $"{bytes / (double)(1L << 20):0} MB";

    private void UpdateElapsed()
    {
        var span = (_ended ?? DateTime.UtcNow) - _started;
        ElapsedText.Text = $"{(int)span.TotalHours:00}:{span:mm\\:ss} elapsed";
    }

    private void UpdateOutputStats()
    {
        var parts = new List<string> { _lineCount == 1 ? "1 line" : $"{_lineCount:N0} lines" };
        if (_warnCount > 0) parts.Add(_warnCount == 1 ? "1 warning" : $"{_warnCount:N0} warnings");
        if (_errorCount > 0) parts.Add(_errorCount == 1 ? "1 error" : $"{_errorCount:N0} errors");
        OutputStatsText.Text = string.Join("  ·  ", parts);
    }

    // ------------------------------------------------------------------------------ controls

    private void Copy_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Clipboard.SetText(ConsoleBox.Text);
            CopyButton.Content = "Copied";
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1.2) };
            timer.Tick += (_, _) => { timer.Stop(); CopyButton.Content = "Copy output"; };
            timer.Start();
        }
        catch
        {
            // The clipboard can be locked by another program; leave the button as it was.
        }
    }

    private void Graphs_Click(object sender, RoutedEventArgs e)
    {
        if (_graphsVisible)
        {
            if (GraphsColumn.ActualWidth > 120) _sidebarWidth = GraphsColumn.ActualWidth;
            GraphsColumn.Width = new GridLength(0);
            GraphsDivider.Visibility = Visibility.Collapsed;
            _graphsVisible = false;
            GraphsButton.Content = "Show sidebar";
        }
        else
        {
            GraphsColumn.Width = new GridLength(Math.Max(260, _sidebarWidth));
            GraphsDivider.Visibility = Visibility.Visible;
            _graphsVisible = true;
            GraphsButton.Content = "Hide sidebar";
        }
    }

    private void Stop_Click(object sender, RoutedEventArgs e)
    {
        SetHeaderStatus("STOPPING", "WarnBrush", "Stopping…");
        StopButton.IsEnabled = false;
        _stop();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        if (_finished)
        {
            base.OnClosing(e);
            return;
        }
        // A second close request while the confirm is open must not stack another prompt.
        if (_prompting)
        {
            e.Cancel = true;
            return;
        }
        // A pad's Back/Escape must not open a native confirm the pad cannot answer. The Stop button
        // is the pad's way out; the mouse can still close this window.
        if (GamePad.InUse)
        {
            e.Cancel = true;
            StatusText.Text = "Use Stop, or the mouse, to close the console.";
            return;
        }

        _prompting = true;
        try
        {
            var exit = Dialog.Confirm(this, "Exit the game?",
                "Are you sure you want to exit?\n\nThe game will be closed.", "Exit", destructive: true);

            if (!exit)
            {
                e.Cancel = true;
                return;
            }

            _stop();
            _finished = true;
            base.OnClosing(e);
        }
        finally
        {
            _prompting = false;
        }
    }

    private static SolidColorBrush Brush(string key) =>
        (SolidColorBrush)Application.Current.FindResource(key);
}
