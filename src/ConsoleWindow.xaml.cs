using System;
using System.ComponentModel;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using ViceLauncher.Controls;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>A detached console for the running port: big output on the left, live CPU/RAM/GPU graphs on the right.</summary>
public partial class ConsoleWindow : Window
{
    private static readonly Regex Ansi = new(@"\x1B\[[0-9;?]*[A-Za-z]", RegexOptions.Compiled);

    private readonly Action _stop;
    private readonly SystemMonitor _monitor;
    private readonly DispatcherTimer _metricsTimer;
    private readonly DispatcherTimer _flushTimer;
    private readonly StringBuilder _pending = new();
    private readonly DateTime _started = DateTime.UtcNow;

    private ChartSurface _fpsChart = null!, _cpuChart = null!, _ramChart = null!, _gpuChart = null!, _vramChart = null!;
    private TextBlock _fpsValue = null!, _cpuValue = null!, _ramValue = null!, _gpuValue = null!, _vramValue = null!;
    private readonly SessionRecorder? _recorder;
    private bool _finished;
    private bool _prompting;
    private DateTime? _ended;
    private bool _graphsVisible = true;

    /// <summary>True while the game runs: Back/View must not close the console. Stop is the way out.</summary>
    public bool PadCloseGuard => !_finished;

    public ConsoleWindow(string portName, double vramTotalGb, double ramTotalGb, Action stop,
                         SessionRecorder? recorder = null)
    {
        InitializeComponent();
        // The console is a spectator: it must not take the keyboard focus from the game, which is
        // what made a pad's input land in the console instead of the title.
        ShowActivated = false;
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        _stop = stop;
        _recorder = recorder;
        PortNameText.Text = portName;
        Title = portName + " · console";
        StatusText.Text = "Starting…";

        BuildCards();
        if (_recorder is not null) _recorder.FpsSample += OnFps;

        _monitor = new SystemMonitor(vramTotalGb);
        _metricsTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _metricsTimer.Tick += (_, _) => Tick(ramTotalGb);
        _metricsTimer.Start();

        _flushTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(120) };
        _flushTimer.Tick += (_, _) => Flush();
        _flushTimer.Start();

        Loaded += (_, _) => { StatusText.Text = "Running."; UpdateElapsed(); };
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
        _pending.Append(clean).Append('\n');
        if (_pending.Length > 200_000) Flush();
    }

    public void MarkFinished(int exitCode)
    {
        _finished = true;
        _ended = DateTime.UtcNow;
        StopButton.IsEnabled = false;
        StatusText.Text = exitCode == 0 ? "Process exited." : $"Process exited with code {exitCode}.";
        Flush();
        UpdateElapsed();
    }

    public void MarkStopped()
    {
        _finished = true;
        _ended = DateTime.UtcNow;
        StopButton.IsEnabled = false;
        StatusText.Text = "Stopped.";
        Flush();
        UpdateElapsed();
    }

    public void CloseWithoutPrompt()
    {
        _finished = true;
        Close();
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
    }

    private void Tick(double initialRamGb)
    {
        if (WindowState == WindowState.Minimized) return;

        var m = _monitor.Sample();
        var ramTotal = m.RamTotalGb > 0 ? m.RamTotalGb : initialRamGb;

        _cpuValue.Text = $"{m.CpuPercent:0}%";
        _cpuChart.Add(m.CpuPercent);

        _ramValue.Text = ramTotal > 0
            ? $"{m.RamUsedGb:0.0} / {ramTotal:0.0} GB · {m.RamUsedGb * 100 / ramTotal:0}%"
            : $"{m.RamUsedGb:0.0} GB";
        _ramChart.Add(ramTotal > 0 ? m.RamUsedGb * 100 / ramTotal : 0);

        _gpuValue.Text = $"{m.GpuPercent:0}%";
        _gpuChart.Add(m.GpuPercent);

        var vramTotal = m.VramTotalGb > 0 ? m.VramTotalGb : 0;
        _vramValue.Text = vramTotal > 0
            ? $"{m.VramUsedGb:0.0} / {vramTotal:0} GB · {m.VramUsedGb * 100 / vramTotal:0}%"
            : $"{m.VramUsedGb:0.0} GB";
        _vramChart.Add(vramTotal > 0 ? m.VramUsedGb * 100 / vramTotal : m.VramUsedGb);

        UpdateElapsed();
    }

    private void UpdateElapsed()
    {
        var span = (_ended ?? DateTime.UtcNow) - _started;
        ElapsedText.Text = $"console · {(int)span.TotalHours:00}:{span:mm\\:ss} elapsed" + (_finished ? " · finished" : " · live");
    }

    private void BuildCards()
    {
        var host = new StackPanel();
        _fpsChart = AddCard(host, "FRAME RATE", out _fpsValue, "AccentBrush", 120);
        // The frame rate is the card people watch: its reading wears the accent, like the report's median.
        _fpsValue.Foreground = Brush("AccentBrush");
        _fpsValue.FontSize = 13.5;
        _cpuChart = AddCard(host, "CPU", out _cpuValue, "Chart1");
        _ramChart = AddCard(host, "MEMORY", out _ramValue, "Chart2");
        _gpuChart = AddCard(host, "GPU", out _gpuValue, "Chart3");
        _vramChart = AddCard(host, "GPU MEMORY", out _vramValue, "Chart4");
        GraphsHost.Content = host;
    }

    /// <summary>A live frame rate from the recorder: the port's lines or its window title.</summary>
    private void OnFps(double fps)
    {
        if (!Dispatcher.CheckAccess())
        {
            Dispatcher.BeginInvoke(new Action<double>(OnFps), fps);
            return;
        }
        if (!double.IsFinite(fps) || fps <= 0) return;
        // Let the scale grow with the build: 30, 60, 120 and above all use their own ceiling.
        var ceiling = Math.Max(60, Math.Ceiling(fps * 1.2 / 30) * 30);
        if (ceiling > _fpsChart.Max) _fpsChart.Max = ceiling;
        _fpsChart.Add(fps);
        _fpsValue.Text = $"{fps:0} fps";
    }

    private ChartSurface AddCard(Panel host, string title, out TextBlock valueText, string color,
                                 double max = 100)
    {
        var border = new Border
        {
            BorderBrush = Brush("LineBrush"),
            BorderThickness = new Thickness(0, 0, 0, 1),
            Padding = new Thickness(16, 12, 16, 14)
        };

        var stack = new StackPanel();

        var header = new Grid();
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        header.Children.Add(new TextBlock
        {
            Text = title,
            FontSize = 10.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = Brush("MutedBrush"),
            VerticalAlignment = VerticalAlignment.Center
        });

        valueText = new TextBlock
        {
            Text = "—",
            Style = (Style)FindResource("Mono"),
            FontSize = 12,
            Foreground = Brush("TextBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Right
        };
        Grid.SetColumn(valueText, 1);
        header.Children.Add(valueText);

        var chart = new ChartSurface
        {
            Height = 56,
            Max = max,
            Stroke = ((SolidColorBrush)FindResource(color)).Color,
            Grid = ((SolidColorBrush)Brush("LineBrush")).Color,
            Margin = new Thickness(0, 9, 0, 0)
        };

        var toggle = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "▾",
            FontSize = 11,
            Padding = new Thickness(6, 3, 6, 3),
            Margin = new Thickness(4, 0, 0, 0),
            VerticalAlignment = VerticalAlignment.Center
        };
        toggle.Click += (_, _) =>
        {
            chart.Visibility = chart.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;
            toggle.Content = chart.Visibility == Visibility.Visible ? "▾" : "▸";
        };
        Grid.SetColumn(toggle, 2);
        header.Children.Add(toggle);

        stack.Children.Add(header);
        stack.Children.Add(chart);
        border.Child = stack;
        host.Children.Add(border);

        return chart;
    }

    private void Graphs_Click(object sender, RoutedEventArgs e)
    {
        _graphsVisible = !_graphsVisible;
        GraphsColumn.Width = _graphsVisible ? new GridLength(330) : new GridLength(0);
        GraphsDivider.Visibility = _graphsVisible ? Visibility.Visible : Visibility.Collapsed;
        GraphsButton.Content = _graphsVisible ? "Hide graphs" : "Show graphs";
    }

    private void Stop_Click(object sender, RoutedEventArgs e)
    {
        StatusText.Text = "Stopping…";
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
            var answer = MessageBox.Show(this,
                "Are you sure you want to exit?\n\nThe game will be closed.",
                "ViceLauncher", MessageBoxButton.OKCancel, MessageBoxImage.Question);

            if (answer != MessageBoxResult.OK)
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
