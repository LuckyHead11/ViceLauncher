using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using ViceLauncher.Model;
using ViceLauncher.Services;
using Forms = System.Windows.Forms;

namespace ViceLauncher;

public partial class SettingsWindow : Window
{
    private static readonly (string Label, int Minutes)[] Intervals =
    {
        ("Never", 0), ("15 min", 15), ("30 min", 30), ("1 h", 60), ("3 h", 180), ("6 h", 360)
    };

    private readonly Settings _settings;
    private Rig _rig;
    private readonly Action<string> _setGameFolder;
    private readonly Action<string> _setPortsFolder;
    private GameFolderScan? _scan;
    private bool _ready;

    public Action<string>? ThemeChanged { get; set; }
    public Action? DecorationsChanged { get; set; }
    public Action? MotionChanged { get; set; }
    private (string Pref, string Name)[] _themeOptions = App.ThemeOptions;
    private bool _themeSyncing;
    public Func<Task>? CheckNow { get; set; }

    /// <summary>Raised when the card chosen for the fit score changes, so the board can re-score.</summary>
    public Action? GpuChanged { get; set; }

    /// <summary>Raised when the saved Build Watch snapshot switch changes, so the list is read again.</summary>
    public Action? SourcesChanged { get; set; }

    /// <summary>Raised when the MCP switch is flipped, so the loopback server starts or stops.</summary>
    public Action? McpChanged { get; set; }

    public SettingsWindow(Settings settings, Rig rig, GameFolderScan? scan,
                          Action<string> setGameFolder, Action<string> setPortsFolder)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        _settings = settings;
        _rig = rig;
        _scan = scan;
        _setGameFolder = setGameFolder;
        _setPortsFolder = setPortsFolder;

        RefreshThemePick(settings.Theme);
        FestiveCheck.IsChecked = settings.ChristmasDecorations;
        ReduceMotionCheck.IsChecked = settings.ReduceMotion;
        RefreshFestiveSeason();
        BuildIntervals();
        StartCheck.IsChecked = settings.CheckOnStart;
        ShareCheck.IsChecked = settings.ShareData == true;
        LegacyPortsCheck.IsChecked = settings.LegacyPortsEnabled;
        HideBuildwatchCheck.IsChecked = settings.HideBuildwatchPorts;
        AutoPorts.IsChecked = settings.AutoUpdatePorts;
        AutoApp.IsChecked = settings.AutoUpdateApp;
        MinimiseCheck.IsChecked = settings.MinimiseOnLaunch;
        if (string.Equals(settings.StartTab, "ports", StringComparison.OrdinalIgnoreCase)) StartPorts.IsChecked = true;
        else StartPlay.IsChecked = true;
        ConsoleCheck.IsChecked = settings.ShowConsole;
        NotifyCheck.IsChecked = settings.NotifyNewPorts;
        TrayCheck.IsChecked = settings.KeepInTray;
        SessionCheck.IsChecked = settings.SessionReports;
        SessionSystemCheck.IsChecked = settings.SessionSystem;
        SessionScreenshotsCheck.IsChecked = settings.SessionScreenshots;
        SessionShotMinutesBox.Text = SessionShots.IntervalMinutes(settings.SessionShotMinutes)
            .ToString("0.##", CultureInfo.InvariantCulture);
        SessionShotMinutesBox.IsEnabled = settings.SessionScreenshots;
        UpdateShotHint();

        ProxyCheck.IsChecked = settings.ProxyEnabled;
        ProxyBox.Text = settings.ProxyUrl ?? "";
        ProxyBox.IsEnabled = settings.ProxyEnabled;
        ShowProxyHint();
        McpCheck.IsChecked = settings.McpEnabled;
        AutoBackupCheck.IsChecked = settings.AutoSaveBackups;
        AutoBeforeCheck.IsChecked = settings.AutoSaveBefore;
        AutoAfterCheck.IsChecked = settings.AutoSaveAfter;
        AutoKeepPick.SelectedIndex = 1;
        foreach (var item in AutoKeepPick.Items.OfType<ComboBoxItem>())
            if (int.TryParse(item.Content?.ToString(), out var keep) && keep == settings.AutoSaveKeep)
                AutoKeepPick.SelectedItem = item;

        RefreshFolders();
        FillGpuPick();
        FillHardware();
        FillDeps();
        VersionText.Text = "ViceLauncher " + AppUpdater.Current.ToString(3) + " · " + AppContext.BaseDirectory;
        UpdateLastCheck();

        _ready = true;
        NavGeneral.IsChecked = true;
        ApplySection("general");
        RefreshMcpStatus(true);
    }

    /// <summary>The settings page is one section at a time; the nav only decides which is on screen.</summary>
    private void Nav_Checked(object sender, RoutedEventArgs e)
    {
        if (SecGeneral is null) return;
        ApplySection((sender as FrameworkElement)?.Tag as string ?? "general");
    }

    private void ApplySection(string key)
    {
        SecGeneral.Visibility = key == "general" ? Visibility.Visible : Visibility.Collapsed;
        SecAppearance.Visibility = key == "appearance" ? Visibility.Visible : Visibility.Collapsed;
        SecUpdates.Visibility = key == "updates" ? Visibility.Visible : Visibility.Collapsed;
        SecRuntime.Visibility = key == "runtime" ? Visibility.Visible : Visibility.Collapsed;
        SecSaves.Visibility = key == "saves" ? Visibility.Visible : Visibility.Collapsed;
        SecSessions.Visibility = key == "sessions" ? Visibility.Visible : Visibility.Collapsed;
        SecAdvanced.Visibility = key == "advanced" ? Visibility.Visible : Visibility.Collapsed;
        SettingsScroll.ScrollToTop();
    }


    /// <summary>Round-trip parse, so a Thai or Hijri default calendar cannot change the year.</summary>
    private DateTime? LastCheckUtc()
    {
        return DateTime.TryParse(_settings.LastCheckUtc, System.Globalization.CultureInfo.InvariantCulture,
            System.Globalization.DateTimeStyles.RoundtripKind, out var parsed)
            ? parsed.ToUniversalTime()
            : (DateTime?)null;
    }

    /// <summary>One row of the card picker: the label a person reads, and the name for the registry.</summary>
    private sealed record GpuItem(string Label, string Value)
    {
        public override string ToString() => Label;
    }

    private void FillGpuPick()
    {
        GpuPick.Items.Clear();
        GpuPick.Items.Add(new GpuItem("Automatic · the best card here", ""));
        foreach (var adapter in SystemInfo.Adapters())
            GpuPick.Items.Add(new GpuItem(
                adapter.Name + " · " + adapter.VramGb + " GB" + (adapter.Discrete ? "" : " · integrated"),
                adapter.Name));

        var chosen = _settings.GpuAdapter ?? "";
        var index = 0;
        for (var i = 0; i < GpuPick.Items.Count; i++)
            if (GpuPick.Items[i] is GpuItem item && string.Equals(item.Value, chosen, StringComparison.OrdinalIgnoreCase))
                index = i;
        GpuPick.SelectedIndex = index;
    }

    private void Gpu_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_ready || GpuPick.SelectedItem is not GpuItem item) return;

        _settings.GpuAdapter = string.IsNullOrWhiteSpace(item.Value) ? null : item.Value;
        PortStore.SaveSettings(_settings);
        _rig = SystemInfo.Detect(_settings.GpuAdapter);
        FillHardware();
        GpuChanged?.Invoke();
    }

    private void FillHardware()    {
        HwPanel.Children.Clear();

        foreach (var line in HardwareCheck.Run(_settings, _rig, PathService.Workspace(_settings)))
        {
            var row = new Grid { Margin = new Thickness(0, 0, 0, 3) };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(92) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var label = new TextBlock
            {
                Text = line.Label,
                FontSize = 11,
                FontWeight = FontWeights.SemiBold,
                VerticalAlignment = VerticalAlignment.Center
            };
            label.SetResourceReference(TextBlock.ForegroundProperty, "MutedBrush");
            row.Children.Add(label);

            var value = new TextBlock
            {
                Text = line.Value,
                FontSize = 11.5,
                TextWrapping = TextWrapping.Wrap,
                VerticalAlignment = VerticalAlignment.Center
            };
            value.SetResourceReference(TextBlock.ForegroundProperty, line.Warn ? "WarnBrush" : "TextBrush");
            Grid.SetColumn(value, 1);
            row.Children.Add(value);

            HwPanel.Children.Add(row);
        }
    }

    private void BuildIntervals()
    {
        foreach (var (label, minutes) in Intervals)
        {
            var button = new RadioButton
            {
                Style = (Style)FindResource("Segment"),
                Content = label,
                GroupName = "interval",
                Tag = minutes,
                Padding = new Thickness(10, 5, 10, 5),
                IsChecked = _settings.CheckIntervalMinutes == minutes
            };
            button.Checked += (_, _) =>
            {
                if (!_ready) return;
                _settings.CheckIntervalMinutes = minutes;
                PortStore.SaveSettings(_settings);
            };
            IntervalPanel.Children.Add(button);
        }
    }

    private void RefreshFolders()
    {
        GameFolderText.Text = string.IsNullOrWhiteSpace(_settings.GameFolder) ? "not set" : _settings.GameFolder;
        PortsFolderText.Text = PathService.Workspace(_settings);
        OutputFolderText.Text = PortTools.OutputRoot(_settings);
        CacheFolderText.Text = string.IsNullOrWhiteSpace(_settings.CacheFolder)
            ? "Port default"
            : _settings.CacheFolder!;
        GameFolderText.ToolTip = GameFolderText.Text;
        PortsFolderText.ToolTip = PortsFolderText.Text;
        OutputFolderText.ToolTip = OutputFolderText.Text;
        CacheFolderText.ToolTip = CacheFolderText.Text;
        LogsText.Text = DebugLog.Folder;
        LogsText.ToolTip = LogsText.Text;
        CopyPath(GameFolderText, "game");
        CopyPath(PortsFolderText, "ports");
        CopyPath(OutputFolderText, "output");
        CopyPath(CacheFolderText, "cache");

        ScanText.Text = _scan is null
            ? ""
            : _scan.LooksLikeGame ? "found " + _scan.Summary : "no game files found in that folder";
    }

    private void CopyPath(TextBlock target, string which)
    {
        target.Tag = which;
        target.Cursor = System.Windows.Input.Cursors.Hand;
        target.ToolTip = target.Text + " (click to copy)";
        target.MouseLeftButtonUp -= CopyPath_Click;
        target.MouseLeftButtonUp += CopyPath_Click;
    }

    private void CopyPath_Click(object sender, System.Windows.Input.MouseButtonEventArgs e)
    {
        if (sender is TextBlock block && !string.IsNullOrWhiteSpace(block.Text))
        {
            try { Clipboard.SetText(block.Text); } catch { }
        }
    }

    private void UpdateLastCheck()
    {
        var checkedUtc = LastCheckUtc();
        LastCheckText.Text = checkedUtc is { } when
            ? "last checked " + MainWindow.Ago(when)
            : "never checked";
    }

    private void SetupCheck_Click(object sender, RoutedEventArgs e) => FillDeps();

    private void Packs_Click(object sender, RoutedEventArgs e)
    {
        var window = new RuntimeWindow();
        var owner = Application.Current?.MainWindow;
        if (owner is { IsLoaded: true } && owner != window) window.Owner = owner;
        window.ShowDialog();
    }

    /// <summary>The dependency doctor: what an install needs, and a Fix for the parts we can install.</summary>
    private void FillDeps()
    {
        DepsPanel.Children.Clear();
        foreach (var item in SetupCheck.Run(_settings))
        {
            var row = new Grid { Margin = new Thickness(0, 0, 0, 8) };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var mark = new TextBlock
            {
                Text = item.Ok ? "\u2713" : "\u2715",
                FontSize = 12,
                Width = 20,
                Foreground = (System.Windows.Media.Brush)FindResource(item.Ok ? "SuccessBrush" : "DangerBrush"),
                VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, 1, 0, 0)
            };
            row.Children.Add(mark);

            var text = new StackPanel { Margin = new Thickness(4, 0, 12, 0) };
            text.Children.Add(new TextBlock { Text = item.Name, FontSize = 12, FontWeight = FontWeights.SemiBold });
            text.Children.Add(new TextBlock
            {
                Text = item.Detail,
                Style = (Style)FindResource("Meta"),
                FontSize = 11
            });
            Grid.SetColumn(text, 1);
            row.Children.Add(text);

            var fix = item.Name switch
            {
                "git" => "git",
                "Rust" => "Rust",
                "VC++ runtime" => "VC++ runtime",
                _ => null
            };
            if (!item.Ok && fix is not null)
            {
                var button = new Button
                {
                    Style = (Style)FindResource("Secondary"),
                    Content = "Fix",
                    Padding = new Thickness(12, 4, 12, 4),
                    MinWidth = 56,
                    VerticalAlignment = VerticalAlignment.Center
                };
                button.Click += async (_, _) =>
                {
                    button.IsEnabled = false;
                    button.Content = "Working\u2026";
                    var log = new Action<string>(_ => { });
                    try
                    {
                        if (fix == "git") await Toolchain.EnsureGitAsync(log, System.Threading.CancellationToken.None);
                        else if (fix == "Rust") await Toolchain.EnsureRustAsync(log, System.Threading.CancellationToken.None);
                        else await Toolchain.EnsureVcRuntimeAsync(log, System.Threading.CancellationToken.None);
                        Toolchain.Refresh();
                    }
                    catch (Exception ex)
                    {
                        var owner = Window.GetWindow(this) ?? Application.Current.MainWindow;
                        Dialog.Info(owner ?? this, "Could not install " + fix, ex.Message);
                    }
                    FillDeps();
                };
                Grid.SetColumn(button, 2);
                row.Children.Add(button);
            }
            DepsPanel.Children.Add(row);
        }
    }

    private void Start_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.StartTab = StartPorts.IsChecked == true ? "ports" : "play";
        PortStore.SaveSettings(_settings);
    }

    private void Sources_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.LegacyPortsEnabled = LegacyPortsCheck.IsChecked == true;
        _settings.HideBuildwatchPorts = HideBuildwatchCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
        SourcesChanged?.Invoke();
    }

    /// <summary>The Christmas toggle exists only during the season; it disappears on January 2.</summary>
    public void RefreshFestiveSeason()
    {
        WinterCard.Visibility = FestiveOverlay.SeasonActive(DateTime.Now)
            ? Visibility.Visible : Visibility.Collapsed;
    }

    private void Motion_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.ReduceMotion = ReduceMotionCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
        MotionChanged?.Invoke();
    }

    private void Festive_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.ChristmasDecorations = FestiveCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
        DecorationsChanged?.Invoke();
    }

    private void RefreshThemePick(string? selected = null)
    {
        _themeOptions = App.ThemeOptions;
        _themeSyncing = true;
        try
        {
            ThemePick.Items.Clear();
            foreach (var option in _themeOptions)
                ThemePick.Items.Add(new ComboBoxItem { Content = option.Name, Tag = option.Pref });
            var pref = App.NormalizeTheme(selected ?? _settings.Theme);
            var index = Array.FindIndex(_themeOptions, o => o.Pref == pref);
            ThemePick.SelectedIndex = index >= 0 ? index : 0;
        }
        finally { _themeSyncing = false; }
    }

    private void ThemePick_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_ready || _themeSyncing) return;
        if (ThemePick.SelectedItem is ComboBoxItem { Tag: string pref } && pref.Length > 0)
        {
            if (_settings.Theme == pref) return;
            _settings.Theme = pref;
            PortStore.SaveSettings(_settings);
            ThemeChanged?.Invoke(pref);
        }
    }


    private async void ChangeFolder_Click(object sender, RoutedEventArgs e)
    {
        var folder = PickFolder("Select the folder that holds your GTA VI install. It is only ever read.", _settings.GameFolder);
        if (folder is null) return;

        _setGameFolder(folder);
        _scan = null;
        ScanText.Text = "Counting game files…";
        _scan = await Task.Run(() => SystemInfo.Scan(folder));
        RefreshFolders();
    }

    private void ChangePorts_Click(object sender, RoutedEventArgs e)
    {
        var folder = PickFolder("Select the folder where ports should install.", PathService.Workspace(_settings));
        if (folder is null) return;

        _setPortsFolder(folder);
        RefreshFolders();
    }

    private void ChangeOutput_Click(object sender, RoutedEventArgs e)
    {
        var folder = PickFolder("Select where reports, save exports and shared saves should go.",
            PortTools.OutputRoot(_settings));
        if (folder is null) return;

        var oldRoot = PortTools.OutputRoot(_settings);
        if (!string.Equals(oldRoot, folder, StringComparison.OrdinalIgnoreCase))
            PortTools.MigrateSharedSaves(oldRoot, folder);

        _settings.OutputFolder = folder;
        PortStore.SaveSettings(_settings);
        RefreshFolders();
    }

    private void OpenOutput_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var path = PortTools.OutputRoot(_settings);
            Directory.CreateDirectory(path);
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch { }
    }

    private void ChangeCache_Click(object sender, RoutedEventArgs e)
    {
        var folder = PickFolder("Where the port cache should go (useful when the system drive is short on space).",
            _settings.CacheFolder);
        if (folder is null) return;
        _settings.CacheFolder = folder;
        PortStore.SaveSettings(_settings);
        RefreshFolders();
    }

    private void DefaultCache_Click(object sender, RoutedEventArgs e)
    {
        _settings.CacheFolder = null;
        PortStore.SaveSettings(_settings);
        RefreshFolders();
    }

    private void OpenCache_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var path = _settings.CacheFolder;
            if (string.IsNullOrWhiteSpace(path)) return;
            Directory.CreateDirectory(path);
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch { }
    }

    private void OpenPorts_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var path = PathService.Workspace(_settings);
            Directory.CreateDirectory(path);
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch { }
    }

    private void OpenLogs_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Directory.CreateDirectory(DebugLog.Folder);
            Process.Start(new ProcessStartInfo(DebugLog.Folder) { UseShellExecute = true });
        }
        catch { }
    }

    private void StartCheck_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.CheckOnStart = StartCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private void ShareCheck_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.ShareData = ShareCheck.IsChecked == true;
        if (_settings.ShareData == true) BoardClient.InstallId(_settings);
        // Always hand over this settings object: the board reads ShareData on every tick, and
        // it must be reading the one the switch just changed.
        BoardClient.Start(_settings);
        PortStore.SaveSettings(_settings);
    }

    private void AutoPorts_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.AutoUpdatePorts = AutoPorts.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private void AutoApp_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.AutoUpdateApp = AutoApp.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private void Minimise_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.MinimiseOnLaunch = MinimiseCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private void Console_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.ShowConsole = ConsoleCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private void SessionSetting_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.SessionReports = SessionCheck.IsChecked == true;
        _settings.SessionSystem = SessionSystemCheck.IsChecked == true;
        _settings.SessionScreenshots = SessionScreenshotsCheck.IsChecked == true;
        SessionShotMinutesBox.IsEnabled = _settings.SessionScreenshots;
        PortStore.SaveSettings(_settings);
    }

    private void SessionShotText_Changed(object sender, TextChangedEventArgs e)
    {
        UpdateShotHint();
        if (!_ready || !TryShotMinutes(out var minutes)) return;
        _settings.SessionShotMinutes = SessionShots.IntervalMinutes(minutes);
        PortStore.SaveSettings(_settings);
    }

    private void SessionShotText_LostFocus(object sender, RoutedEventArgs e)
    {
        var minutes = TryShotMinutes(out var typed)
            ? SessionShots.IntervalMinutes(typed)
            : SessionShots.IntervalMinutes(_settings.SessionShotMinutes);
        SessionShotMinutesBox.Text = minutes.ToString("0.##", CultureInfo.InvariantCulture);
        UpdateShotHint();
    }

    private void Mcp_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.McpEnabled = McpCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
        if (McpChanged is not null) McpChanged.Invoke();
        else RefreshMcpStatus(true);
    }

    private void CopyMcpPrompt_Click(object sender, RoutedEventArgs e)
    {
        var port = _settings.McpPort is >= 1024 and <= 65535 ? _settings.McpPort : 8765;
        try
        {
            Clipboard.SetText(McpServer.Prompt(port));
            if (sender is Button button)
            {
                var old = button.Content;
                button.Content = "Copied";
                var timer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(1.5) };
                timer.Tick += (_, _) => { timer.Stop(); button.Content = old; };
                timer.Start();
            }
        }
        catch
        {
            McpHint.Text = "Could not reach the clipboard. URL: " + McpUrl(port);
        }
    }

    private static string McpUrl(int port) => $"http://127.0.0.1:{port}/mcp";

    /// <summary>Update the URL and status line. Pass running=false for off, null to follow the server.</summary>
    public void RefreshMcpStatus(bool? running)
    {
        if (!IsInitialized) return;
        var port = _settings.McpPort is >= 1024 and <= 65535 ? _settings.McpPort : 8765;
        McpUrlText.Text = McpUrl(port);
        if (!_settings.McpEnabled)
        {
            McpHint.Text = "Off. Nothing is listening.";
            return;
        }
        var live = running ?? true;
        McpHint.Text = live
            ? "Running on 127.0.0.1 only. Copy the prompt into Claude or OpenCode."
            : "Could not start (the port may be in use). Check the debug log.";
    }

    /// <summary>Re-read the controls after a setting was changed from outside (an MCP call).</summary>
    public void ReloadFromSettings()
    {
        if (!IsInitialized) return;
        var ready = _ready;
        _ready = false;
        try
        {
            LegacyPortsCheck.IsChecked = _settings.LegacyPortsEnabled;
            HideBuildwatchCheck.IsChecked = _settings.HideBuildwatchPorts;
            StartCheck.IsChecked = _settings.CheckOnStart;
            AutoPorts.IsChecked = _settings.AutoUpdatePorts;
            AutoApp.IsChecked = _settings.AutoUpdateApp;
            MinimiseCheck.IsChecked = _settings.MinimiseOnLaunch;
            ConsoleCheck.IsChecked = _settings.ShowConsole;
            SessionCheck.IsChecked = _settings.SessionReports;
            SessionSystemCheck.IsChecked = _settings.SessionSystem;
            SessionScreenshotsCheck.IsChecked = _settings.SessionScreenshots;
            SessionShotMinutesBox.IsEnabled = _settings.SessionScreenshots;
            ProxyCheck.IsChecked = _settings.ProxyEnabled;
            ProxyBox.Text = _settings.ProxyUrl ?? "";
            ProxyBox.IsEnabled = _settings.ProxyEnabled;
            ShowProxyHint();
            McpCheck.IsChecked = _settings.McpEnabled;
            RefreshThemePick(_settings.Theme);
            RefreshFolders();
            RefreshMcpStatus(true);
        }
        finally { _ready = ready; }
    }

    private void Proxy_Changed(object sender, RoutedEventArgs e)
    {
        ProxyBox.IsEnabled = ProxyCheck.IsChecked == true;
        if (!_ready) return;
        _settings.ProxyEnabled = ProxyCheck.IsChecked == true;
        ApplyProxySetting();
    }

    private void ProxyText_Changed(object sender, TextChangedEventArgs e)
    {
        if (_ready) ApplyProxySetting();
    }

    /// <summary>Saves and switches the running launcher at once; an invalid address is left alone.</summary>
    private void ApplyProxySetting()
    {
        var text = (ProxyBox.Text ?? "").Trim();
        _settings.ProxyEnabled = ProxyCheck.IsChecked == true;
        if (text.Length > 0 && !AppProxy.IsValid(text))
        {
            PortStore.SaveSettings(_settings);
            ProxyHint.Text = text.StartsWith("https://", StringComparison.OrdinalIgnoreCase)
                ? "A https:// proxy address is not supported. Use http://host:port — that one carries HTTPS sites too."
                : "That is not a proxy address. Use http://host:port.";
            ProxyHint.Foreground = (Brush)FindResource("WarnBrush");
            return;
        }
        _settings.ProxyUrl = text;
        AppProxy.Apply(_settings);
        PortStore.SaveSettings(_settings);
        ShowProxyHint();
    }

    private void ShowProxyHint()
    {
        ProxyHint.Foreground = (Brush)FindResource(
            _settings.ProxyEnabled && !AppProxy.IsValid(_settings.ProxyUrl) ? "WarnBrush" : "MutedBrush");
        ProxyHint.Text = !_settings.ProxyEnabled
            ? "Off. The launcher uses the system proxy, if one is set."
            : AppProxy.IsValid(_settings.ProxyUrl)
                ? "On. The launcher and its install tools go through this proxy."
                : (_settings.ProxyUrl ?? "").StartsWith("https://", StringComparison.OrdinalIgnoreCase)
                    ? "A https:// proxy address is not supported. Use http://host:port — that one carries HTTPS sites too."
                    : "Enter the proxy address, for example http://127.0.0.1:8080.";
    }

    private bool TryShotMinutes(out double minutes) =>
        double.TryParse((SessionShotMinutesBox.Text ?? "").Trim().Replace(',', '.'),
            NumberStyles.Float, CultureInfo.InvariantCulture, out minutes) && minutes > 0;

    private void UpdateShotHint()
    {
        if (!TryShotMinutes(out var typed))
        {
            SessionShotHint.Text = "1 to 120 minutes";
            return;
        }
        var minutes = SessionShots.IntervalMinutes(typed);
        var perHour = Math.Min(SessionShots.SessionMax, Math.Max(1, (int)Math.Round(60 / minutes)));
        SessionShotHint.Text = $"{SessionShots.Words(minutes)} · about {perHour} in an hour";
    }

    private void SaveBackupSetting_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.AutoSaveBackups = AutoBackupCheck.IsChecked == true;
        _settings.AutoSaveBefore = AutoBeforeCheck.IsChecked == true;
        _settings.AutoSaveAfter = AutoAfterCheck.IsChecked == true;
        if (AutoKeepPick.SelectedItem is ComboBoxItem item
            && int.TryParse(item.Content?.ToString(), out var keep))
            _settings.AutoSaveKeep = keep;
        PortStore.SaveSettings(_settings);
    }

    private void Notify_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.NotifyNewPorts = NotifyCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private void Tray_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _settings.KeepInTray = TrayCheck.IsChecked == true;
        PortStore.SaveSettings(_settings);
    }

    private async void CheckNow_Click(object sender, RoutedEventArgs e)
    {
        if (CheckNow is null) return;
        CheckNowButton.IsEnabled = false;
        CheckNowButton.Content = "Checking…";
        try
        {
            await CheckNow();
            UpdateLastCheck();
        }
        finally
        {
            CheckNowButton.Content = "Check now";
            CheckNowButton.IsEnabled = true;
        }
    }

    private static string? PickFolder(string description, string? current) =>
        ModernPicker.PickFolder(Application.Current?.MainWindow, description, current);

    private void Done_Click(object sender, RoutedEventArgs e) => Close();
}
